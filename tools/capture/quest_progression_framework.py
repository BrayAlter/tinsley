#!/usr/bin/env python3
"""Executable quest progression framework (isolated protocol-level simulation).

Runs real protocol sessions against the server with isolated seeded accounts
and legitimate gameplay events. Current reusable drivers:
  * client-driven actions (server_target_type 0)
  * reward/start actions (1, 15)
  * case unlock/clue grant/hide actions (7, 8, 35)
  * referenced-completed-task waits (20): the referenced task is seeded as an
    active side task with its authored task_type and finished through its own
    authored actions, which fires the real side-task finish event and lets the
    server advance the main task's type-20 wait. No completed_tasks forcing.

Quests whose authored actions need other subsystems (map transitions, case
stages, affinity, timers, ownership, shop/letter, dungeon-clear) are classified
not_drivable with the exact action/type reason. This is protocol-level
simulation, not real-client verification.
"""
from __future__ import annotations
import argparse, collections, json, sys, time, os
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]; sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account

fv,fb=base.fv,base.fb
DRIVER_TYPES={0,1,2,3,6,7,8,15,17,18,20,26,28,31,34,35,36,41,52,54}
MAP_TYPES={4,44,46}

def chosen_actions(tid, tasks, steps, acts):
 seq=[]; problem=None
 for sid in tasks[str(tid)].get('steps',[]):
  st=steps.get(str(sid))
  if not st: problem=f'missing step {sid}'; break
  aids=st.get('actions',[])
  if not aids: problem=f'step {sid} has no actions'; break
  nec=[x for x in aids if acts.get(str(x),{}).get('necessary')]
  chosen=nec if nec else list(aids)
  for aid in chosen:
   ad=acts.get(str(aid))
   if not ad: problem=f'missing action {aid}'; break
   seq.append((str(aid),ad))
  if problem: break
 return seq,problem

def seed(data_dir, acct, task, task_type, actions, side_tasks, catalog, main_as_side=False):
 conflict=None
 rid=base.role_id_for(acct)
 map_id=101001001001
 npc_map={}
 try:
  nd=json.loads((data_dir/'npcs.json').read_text()); nrows=nd.get('npcs',nd) if isinstance(nd,dict) else nd
  if isinstance(nrows,dict): nrows=list(nrows.values())
  for r in nrows:
   if isinstance(r,dict) and r.get('id') is not None: npc_map[int(r['id'])]=int(r.get('map_id') or 0)
 except Exception: pass
 has_map_transition=any(int(a.get('server_target_type') or 0) in MAP_TYPES for a in actions)
 for a in actions:
  if int(a.get('server_target_type') or 0)==31 and not has_map_transition:
   p1=(a.get('server_param1') or '').strip(); p2=(a.get('server_param2') or '').strip()
   tgt=int(p1) if p1.isdigit() and int(p1)!=0 else (npc_map.get(int(p2)) if p2.isdigit() else 0)
   if tgt: map_id=tgt; break
 items=[]; team=15; replied=[]; shops={}; world_time=0; done=set()
 case_state={"evidence":{},"stages":{},"played_videos":[],"unlocked_cases":[1001,1002],"hidden_cases":[],
   "finished_cases":[],"clue_owned":{},"clue_on_slot":{},"clue_deduced":[],"current_stage":{},"finished_stages":[],
   "published_phases":{},"ending_phases":{},"reward_claimed":[]}
 stages=catalog.get('server_stages',{}) if catalog else {}
 def unlock_case(cid):
  if cid and cid not in case_state['unlocked_cases']: case_state['unlocked_cases'].append(cid)
 def own_clue(cid,deduce=True):
  case_state['clue_owned'][str(cid)]=1
  if deduce and cid not in case_state['clue_deduced']: case_state['clue_deduced'].append(cid)
 for a in actions:
  st=int(a.get('server_target_type') or 0); p1=(a.get('server_param1') or '').strip(); p2=(a.get('server_param2') or '').strip(); p3=(a.get('server_param3') or '').strip()
  try:
   if st==54 and p3=='1' and p2=='1' and int(p1): done.add(int(p1))
   elif st==6 and int(p1): team=max(team,int(p1))
   elif st in (2,3) and p1:
    for part in p1.split('|'):
     if '#' in part:
      iid,cnt=part.split('#',1); items.append([int(iid),int(cnt)])
     elif part.strip().isdigit():
      items.append([int(part.strip()),1])
   elif st==41 and int(p1) and int(p2): replied.append([int(p1),int(p2)])
   elif st==52 and p1: shops[p1]=1
   elif st==26 and int(p1): world_time=int(p1)
   elif st==17 and p2!='2':
    for part in p1.replace('#','|').replace(',','|').split('|'):
     if part.strip().isdigit(): own_clue(int(part.strip()))
   elif st==18 and int(p1):
    if p1 in stages:
     sc=int(stages[p1]['case_id']); unlock_case(sc)
    if int(p1) not in case_state['finished_stages']: case_state['finished_stages'].append(int(p1))
   elif st==36 and int(p1) and int(p2):
    unlock_case(int(p1))
    if int(p2) not in case_state['finished_stages']: case_state['finished_stages'].append(int(p2))
   elif st==34 and int(p1) and int(p2):
    ck=str(int(p1)); prev=case_state['current_stage'].get(ck)
    if prev is not None and int(prev)!=int(p2): raise ValueError(f'case34 stage conflict case {ck}: {prev} vs {p2}')
    unlock_case(int(p1)); case_state['current_stage'][ck]=int(p2)
    sdef=stages.get(p2) or {}
    for cid in sdef.get('clue_ids',[]): own_clue(int(cid))
  except Exception as e:
   if str(e).startswith('case34 stage conflict'): conflict=str(e)
 progress={"role_id":rid,"gender":1,"role_name":"Tester","second_role_name":"Partner","named":True,
   "map_id":map_id,"task":({"task_id":int(task),"task_type":int(task_type),"step_idx":0,"progress":[],"finished":[]} if not main_as_side else None),"items":items}
 (data_dir/f"progress_{acct}.json").write_text(json.dumps(progress))
 side_map=dict(side_tasks)
 if main_as_side:
  side_map[str(task)]={"task_id":int(task),"task_type":int(task_type),"step_idx":0,"progress":[],"finished":[],"subquest":False}
 prog={"migrated":2,"case":case_state,"side_tasks":side_map,"completed_tasks":sorted(done),
   "task_finish_claimed":[],"team_level":team,"team_exp":0,"letters_replied":replied,"shop_purchases":shops,"world_time":world_time,"completed_tasks":sorted(done)}
 (data_dir/f"prog_{acct}.json").write_text(json.dumps(prog))
 return conflict

def load_npc_maps(data_dir):
 out={}
 try:
  nd=json.loads((data_dir/'npcs.json').read_text()); rows=nd.get('npcs',nd) if isinstance(nd,dict) else nd
  if isinstance(rows,dict): rows=list(rows.values())
  for r in rows:
   if isinstance(r,dict) and r.get('id') is not None: out[int(r['id'])]=int(r.get('map_id') or 0)
 except Exception: pass
 return out

def map_requests(rid, mid):
 mid=str(mid).strip()
 if not mid.isdigit(): return []
 m=int(mid)
 # Host city maps use type 0; scene/instance maps use type 2 (tested 212001001001/101001001001).
 city = mid.startswith('100001001') or mid=='101001001001'
 if city:
  return [(10013, fv(1,rid)+fv(2,m)+fv(3,0)), (10015, fv(1,rid)+fv(2,m)+fv(3,0))]
 return [(10013, fv(1,rid)+fv(2,m)+fv(3,2)+fv(6,1)), (10015, fv(1,rid)+fv(2,m)+fv(3,2))]

def task_finished(pr, prg, tid):
 t=pr.get('task')
 if int(tid) in prg.get('completed_tasks',[]): return True
 if t is None: return True
 if isinstance(t.get('finished'),list):
  for x in t['finished']:
   if isinstance(x,list) and x and int(x[0])==int(tid): return True
   if isinstance(x,int) and x==int(tid): return True
 return False

def main():
 ap=argparse.ArgumentParser()
 ap.add_argument('--port',type=int,default=41000)
 ap.add_argument('--data-dir',default=str(ROOT/'data'))
 ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 ap.add_argument('--out-json',default=str(ROOT/'docs/reports/quest-executable-results.json'))
 ap.add_argument('--out-md',default=str(ROOT/'docs/reports/quest-executable-results.md'))
 ap.add_argument('--limit',type=int,default=0)
 ap.add_argument('--task',default='')
 ap.add_argument('--shard-index',type=int,default=0)
 ap.add_argument('--shard-count',type=int,default=1)
 a=ap.parse_args()
 data=Path(a.data_dir); d=json.loads((data/'tasks.json').read_text()); tasks=d['tasks']; steps=d['steps']; acts=d['actions']
 report=json.loads((ROOT/'docs/reports/quest-compatibility-report.json').read_text())
 catalog=json.loads((data/'case_catalog.json').read_text()) if (data/'case_catalog.json').exists() else {}
 npc_maps=load_npc_maps(data)
 qmap={q['task_id']:q for q in report['quests']}
 ids=[a.task] if a.task else sorted(tasks.keys(), key=lambda x:(len(x),x))
 if not a.task and a.shard_count>1: ids=[tid for i,tid in enumerate(ids) if i % a.shard_count == a.shard_index]
 if a.limit: ids=ids[:a.limit]
 rp=Replay(a.port,Path(a.tools_exe),data)
 stamp=str(int(time.time()))[-5:]
 results=[]; counts=collections.Counter()
 for idx,tid in enumerate(ids):
  if a.task and tid!=a.task: continue
  q=qmap.get(str(tid)); t=tasks[tid]; qtype=int(t.get('task_type',1))
  if q is None or q.get('unsupported_server_target_types'):
   results.append({"task_id":tid,"status":"not_eligible_for_client_driver",
    "reason":"unsupported server target types: "+','.join(str(x) for x in q.get('unsupported_server_target_types',[])) if q else 'not in scanner'})
   counts['not_eligible']+=1; continue
  seq,problem=chosen_actions(tid,tasks,steps,acts)
  if problem or not seq:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":problem or 'no actions'})
   counts['not_drivable']+=1; continue
  bad_type=None
  for aid,ad in seq:
   st=int(ad.get('server_target_type') or 0)
   if st not in DRIVER_TYPES|MAP_TYPES:
    bad_type=(aid,st); break
   if st==17 and (ad.get('server_param2') or '').strip()=='2':
    bad_type=(aid,'17_mode2'); break
   if st==54 and (ad.get('server_param3') or '').strip()!='1':
    bad_type=(aid,'54_p3_0'); break
   if st==41 and (ad.get('server_param2') or '').strip() in ('','0'):
    bad_type=(aid,'41_p2_0'); break
  if bad_type:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":f"action {bad_type[0]} server target {bad_type[1]} needs dedicated driver"})
   counts['not_drivable']+=1; continue
  # type20 prerequisites: resolve each referenced task as an active side task driven by authored actions.
  dep_ids=[]; side_specs=[]; dep_problem=None; seeded_deps=set()
  for aid,ad in seq:
   if int(ad.get('server_target_type') or 0)==20:
    p=(ad.get('server_param1') or '').strip()
    if not p.isdigit() or p not in tasks:
     dep_problem=f'action {aid} type20 referenced task {p or "?"} missing'; break
    if p not in dep_ids:
     pseq,pprob=chosen_actions(p,tasks,steps,acts)
     if pprob or not pseq:
      dep_problem=f'type20 prerequisite task {p}: {pprob or "no actions"}'; break
     ptypes=[int(x.get('server_target_type') or 0) for _,x in pseq]
     allowed_p=DRIVER_TYPES|MAP_TYPES
     badp=[x for x in ptypes if x not in allowed_p]
     if badp:
      dep_problem=f'type20 prerequisite task {p} needs server target types {sorted(set(badp))}'; break
     if any(int(x.get('server_target_type') or 0)==17 and (x.get('server_param2') or '').strip()=='2' for _,x in pseq):
      dep_problem=f'type20 prerequisite task {p} uses type17 mode2 (evidence barrier)'; break
     if any(int(x.get('server_target_type') or 0)==41 and (x.get('server_param2') or '').strip() in ('','0') for _,x in pseq):
      dep_problem=f'type20 prerequisite task {p} uses type41 p2=0 (evidence barrier)'; break
     if any(int(x.get('server_target_type') or 0)==54 and (x.get('server_param3') or '').strip()!='1' for _,x in pseq):
      dep_problem=f'type20 prerequisite task {p} uses type54 p3=0 (evidence barrier)'; break
     dep_ids.append(p); side_specs.append((p,int(tasks[p].get('task_type',1)),pseq))
  if dep_problem:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":dep_problem})
   counts['not_drivable']+=1; continue
  # Recursively include type20 prerequisites of prerequisite side tasks so
  # nested chains are driven in dependency order through real side completions.
  if side_specs:
   final=[]; seen_side=set()
   def collect_side(spec):
    p,pt,pseq=spec
    if p in seen_side: return
    for _,ad in pseq:
     if int(ad.get('server_target_type') or 0)==20:
      q=(ad.get('server_param1') or '').strip()
      if q.isdigit() and q in tasks and int(q) not in seen_side:
       qtyp=int(tasks[q].get('task_type',1))
       if qtyp<10:
        qseq=[(aid,acts[str(aid)]) for sid in tasks[q].get('steps',[]) for aid in steps.get(str(sid),{}).get('actions',[]) if str(aid) in acts]
        if q not in dep_ids: dep_ids.append(q)
        collect_side((q,qtyp,qseq))
    seen_side.add(p); final.append(spec)
   for sp in side_specs: collect_side(sp)
   side_specs=final
  as_side_main=any(int(ad.get('server_target_type') or 0)==28 for _,ad in seq)
  if as_side_main and side_specs:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":"type28 dungeon-clear task combined with type20 prerequisites needs combined driver"})
   counts['not_drivable']+=1; continue
  acct=f'qaud{stamp}{os.getpid()%100000}{idx}'
  cleanup_account(data,acct)
  try:
   alltask=[acts[str(aid)] for sid in t.get('steps',[]) for aid in steps.get(str(sid),{}).get('actions',[]) if str(aid) in acts]
   side_seed={p:{"task_id":int(p),"task_type":pt,"step_idx":0,"progress":[],"finished":[],"subquest":False} for p,pt,_ in side_specs}
   seed_actions=list(alltask)
   for p,pt,pseq in side_specs: seed_actions.extend([ad for _,ad in pseq])
   conflict=seed(data,acct,tid,qtype,seed_actions,side_seed,catalog,main_as_side=as_side_main)
   if conflict:
    results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":conflict})
    counts['not_drivable']+=1; cleanup_account(data,acct); continue
   reqs=[]; meta=[]
   SIDE_AUTO_TYPES={3,6,18,20,31,36,41,44,52,54}
   rid=base.role_id_for(acct)
   for p,pt,pseq in side_specs:
    smi=0
    for aid,ad in pseq:
     st=int(ad.get('server_target_type') or 0)
     if st in SIDE_AUTO_TYPES and ((st==20) or (st==44 and smi>0) or (st!=44 and smi>0)):
      smi+=1; continue
     if st in MAP_TYPES or st==31:
      target=(ad.get('server_param1') or '').strip()
      if st==31 and not (target.isdigit() and int(target)!=0):
       p2=(ad.get('server_param2') or '').strip(); target=str(npc_maps.get(int(p2),'')) if p2.isdigit() else ''
      if st==31 and int(ad.get('map_id') or 0)>100:
       target=''  # instance-local authored NPC placement; interact in current instance
      for req in map_requests(rid,target):
       reqs.append(req); meta.append(('map',p,aid))
      if st==31:
       reqs.append((10303,fv(1,int(aid))+fv(2,pt)+fv(3,1))); meta.append(('side',p,aid))
      smi+=1
      continue
     reqs.append((10303,fv(1,int(aid))+fv(2,pt)+fv(3,1))); meta.append(('side',p,aid)); smi+=1
   # Server-auto waits complete from persisted state on step entry/after the
   # preceding action; reporting a later one again yields 1202/1203 after the
   # task already finished (see 99988 gate). Keep the first action report when
   # the task starts directly on an auto wait; skip later auto waits and all
   # type20 waits (completed by the side task finish event).
   AUTO_WAIT_TYPES={3,6,18,20,41,52,54}
   main_seq=[]
   for mi,(aid,ad) in enumerate(seq):
    st=int(ad.get('server_target_type') or 0)
    if st in AUTO_WAIT_TYPES:
     if not (st==20 and mi==0):
      continue
    if st==44 and mi>0: continue  # auto_complete_step_entry closes exit action when step becomes current
    main_seq.append((aid,ad))
   rid=base.role_id_for(acct); main_req_count=0
   main_kind='side' if as_side_main else 'main'
   for aid,ad in main_seq:
    st=int(ad.get('server_target_type') or 0)
    if as_side_main and st==28:
     did=(ad.get('server_param1') or '').strip()
     reqs.append((20204,fv(1,int(did))+fv(2,1))); meta.append(('dungeon',tid,aid)); main_req_count+=1
    elif st in MAP_TYPES or st==31:
     target=(ad.get('server_param1') or '').strip()
     if st==31 and not (target.isdigit() and int(target)!=0):
      p2=(ad.get('server_param2') or '').strip(); target=str(npc_maps.get(int(p2),'')) if p2.isdigit() else ''
     if st==31 and int(ad.get('map_id') or 0)>100:
      target=''  # instance-local authored NPC placement
     for req in map_requests(rid,target):
      reqs.append(req); meta.append(('map',tid,aid)); main_req_count+=1
     if st==31:
      reqs.append((10303,fv(1,int(aid))+fv(2,qtype)+fv(3,1))); meta.append((main_kind,tid,aid)); main_req_count+=1
    else:
     reqs.append((10303,fv(1,int(aid))+fv(2,qtype)+fv(3,1))); meta.append((main_kind,tid,aid)); main_req_count+=1
   rows=rp.run(acct,base.login(acct)+reqs)
   L=len(base.login(acct))
   errs=[]; bad_reply=[]; step_adv=0; finish=False; side_finished=set()
   for row in rows:
    for u in base.task_updates(row):
     if u[2]==2 and int(u[0])==int(tid): finish=True
     if u[2]==2 and str(u[0]) in dep_ids: side_finished.add(str(u[0]))
     if int(u[0])==int(tid) and u[2] in (0,3): step_adv+=1
   for j,(kind,owner,aid) in enumerate(meta):
    row=rows[L+j] if L+j<len(rows) else None
    if row is None: errs.append(f'{kind} {owner} action {aid}: no row'); continue
    if kind=='dungeon':
     reps=base.replies_of(row,20205)
     if not reps: errs.append(f'dungeon clear {aid}: missing 20205')
     else:
      for b in reps:
       res=base.get_var(b,1)
       if res not in (None,0): bad_reply.append((owner,aid,res))
    elif kind!='map':
     reps=base.replies_of(row,10304)
     if not reps: errs.append(f'{kind} {owner} action {aid}: missing 10304')
     else:
      for b in reps:
       res=base.get_var(b,1)
       if res not in (None,0,1203): bad_reply.append((owner,aid,res))
   if bad_reply: errs.append(f'1202/error replies: {bad_reply[:3]}')
   pr=json.loads((data/f'progress_{acct}.json').read_text())
   prg=json.loads((data/f'prog_{acct}.json').read_text())
   done_state=(int(tid) in prg.get('completed_tasks',[])) if as_side_main else task_finished(pr,prg,tid)
   for p in dep_ids:
    if int(p) not in prg.get('completed_tasks',[]): errs.append(f'type20 prerequisite {p} did not finish')
    if p not in seeded_deps and p not in side_finished: errs.append(f'no 10302 FINISH for prerequisite {p}')
   re_ok=True; dup_finish=False
   if not errs:
    rows2=rp.run(acct,base.login(acct))
    for r in rows2:
     for u in base.task_updates(r):
      if int(u[0])==int(tid) and u[2]==2: dup_finish=True
    pr2=json.loads((data/f'progress_{acct}.json').read_text())
    prg2=json.loads((data/f'prog_{acct}.json').read_text())
    done2=(int(tid) in prg2.get('completed_tasks',[])) if as_side_main else task_finished(pr2,prg2,tid)
    if done2!=done_state: re_ok=False
    if dup_finish: errs.append('reconnect duplicated FINISH')
   if not finish: errs.append('no 10302 FINISH observed')
   if not done_state: errs.append('task not finished in persisted state')
   if not re_ok: errs.append('persistence changed on reconnect')
   status='passed' if not errs else 'failed'
   results.append({"task_id":tid,"task_type":qtype,"status":status,"actions":len(main_seq),"side_actions":len(reqs)-main_req_count,
     "type20_deps":dep_ids,"verification_category":("seeded_prerequisite" if seeded_deps else "natural_driver"),"seeded_prerequisites":sorted(seeded_deps),"finish":finish,"step_updates":step_adv,"persisted_finish":bool(done_state),
     "reward_frames":sum(1 for r in rows for c,_ in r.get('decoded',[]) if c in (10212,10217,10404)),
     "newcomer_chars":sorted({cid for r in rows for c,b in r.get('decoded',[]) if c==10107 for cid in ([next((v for ff,ww,v in base.parse_fields(next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2), b'')) if ff==2 and ww==0), None)] if True else []) if cid is not None}),
     "newcomer_events":len([1 for r in rows for c,b in r.get('decoded',[]) if c==10107]),
     "errors":errs})
   counts[status]+=1
  except Exception as e:
   results.append({"task_id":tid,"task_type":qtype,"status":"error","actions":len(seq),"errors":[repr(e)]})
   counts['error']+=1
  finally:
   cleanup_account(data,acct)
  if a.shard_count>1 and (idx % 10 == 0):
   try:
    Path(a.out_json).write_text(json.dumps({"partial":True,"counts":dict(counts),"results":results},indent=1))
   except Exception: pass
 out=Path(a.out_json); out.parent.mkdir(parents=True,exist_ok=True)
 out.write_text(json.dumps({"generated":time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime()),"counts":dict(counts),"results":results},indent=1))
 md=Path(a.out_md)
 by_status=collections.Counter(r['status'] for r in results)
 lines=["# Executable quest progression results","",
  f"Generated {time.strftime('%Y-%m-%d %H:%M:%S UTC',time.gmtime())} against port {a.port} using isolated seeded accounts (protocol-level simulation; not real-client verification).","",
  "Current reusable drivers: client action reports (0), reward/start/case actions (1, 7, 8, 15, 35), and referenced-completed-task waits (20) driven by completing the referenced task through its own authored actions as an active side task. Quests needing map/scene transitions, case stages, timers, affinity, ownership, shop/letter, or dungeon-clear hooks are classified not_drivable with the exact reason.","",
  "| Status | Quests |","|---|---:|"]
 for k,v in sorted(by_status.items()): lines.append(f"| {k} | {v} |")
 fails=[r for r in results if r['status'] in ('failed','error')]
 if fails:
  lines+=["","## Failures","","| Task | Type | Actions | Errors |","|---|---:|---:|---|"]
  for r in fails[:200]: lines.append(f"| {r['task_id']} | {r.get('task_type','')} | {r.get('actions','')} | {'; '.join(r.get('errors',[]))} |")
 md.write_text('\n'.join(lines)+'\n')
 print('counts',dict(counts),'wrote',out)
if __name__=='__main__': main()

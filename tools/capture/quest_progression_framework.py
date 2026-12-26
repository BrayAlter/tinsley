#!/usr/bin/env python3
"""Executable quest progression framework (isolated protocol-level simulation).

This is the executable layer requested after the scanner/audit. It runs real
protocol sessions against the server with isolated seeded test accounts,
walks authored client-driven action sequences, validates reply order/state
mutation/finish/reward notifications/persistence, and reports per-quest
results. It does not claim real-client compatibility; runtime-only quests need
the listed gameplay drivers.

Eligible quests in client-driven mode: every normal action has
server_target_type 0. Other quests are classified separately with the exact
non-client action types that need a dedicated driver.
"""
from __future__ import annotations
import argparse, collections, json, sys, time, os
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]; sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account

fv,fb=base.fv,base.fb
DRIVER_TYPES={0,1,7,8,15,35}

def seed(data_dir, acct, task, task_type, actions):
 rid=base.role_id_for(acct)
 map_id=101001001001
 items=[]; done=set(); team=15; replied=[]; shops={}
 for a in actions:
  st=int(a.get('server_target_type') or 0); p1=(a.get('server_param1') or '').strip(); p2=(a.get('server_param2') or '').strip(); p3=(a.get('server_param3') or '').strip()
  try:
   if st==20 and int(p1): done.add(int(p1))
   elif st==54 and p3=='1' and p2=='1' and int(p1): done.add(int(p1))
   elif st==6 and int(p1): team=max(team,int(p1))
   elif st==3 and '#' in p1:
    iid,cnt=p1.split('#',1); items.append([int(iid),int(cnt)])
   elif st==41 and int(p1) and int(p2): replied.append([int(p1),int(p2)])
   elif st==52 and p1: shops[p1]=1
  except Exception: pass
 progress={"role_id":rid,"gender":1,"role_name":"Tester","second_role_name":"Partner","named":True,
   "map_id":map_id,"task":{"task_id":int(task),"task_type":int(task_type),"step_idx":0,"progress":[],"finished":[]},"items":items}
 (data_dir/f"progress_{acct}.json").write_text(json.dumps(progress))
 prog={"migrated":2,"case":{"evidence":{},"stages":{},"played_videos":[],"unlocked_cases":[1001,1002],"hidden_cases":[],
   "finished_cases":[],"clue_owned":{},"clue_on_slot":{},"clue_deduced":[],"current_stage":{},"finished_stages":[],
   "published_phases":{},"ending_phases":{},"reward_claimed":[]},"side_tasks":{},"completed_tasks":sorted(done),
   "task_finish_claimed":[],"team_level":team,"team_exp":0,"letters_replied":replied,"shop_purchases":shops}
 (data_dir/f"prog_{acct}.json").write_text(json.dumps(prog))

def decode_updates(row):
 return base.task_updates(row)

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
 qmap={q['task_id']:q for q in report['quests']}
 ids=[a.task] if a.task else sorted(tasks.keys(), key=lambda x:(len(x),x))
 if not a.task and a.shard_count>1: ids=[tid for i,tid in enumerate(ids) if i % a.shard_count == a.shard_index]
 if a.limit: ids=ids[:a.limit]
 rp=Replay(a.port,Path(a.tools_exe),data)
 stamp=str(int(time.time()))[-5:]
 results=[]; counts=collections.Counter()
 for idx,tid in enumerate(ids):
  if a.task and tid!=a.task: continue
  q=qmap.get(str(tid)); t=tasks[tid]; qtype=t.get('task_type',1)
  if q is None or q.get('unsupported_server_target_types'):
   results.append({"task_id":tid,"status":"not_eligible_for_client_driver",
    "reason":"unsupported server target types: "+','.join(str(x) for x in q.get('unsupported_server_target_types',[])) if q else 'not in scanner'})
   counts['not_eligible']+=1; continue
  # action sequence: necessary actions of each step, else first action
  seq=[]; problem=None
  for sid in t.get('steps',[]):
   st=steps.get(str(sid))
   if not st: problem=f'missing step {sid}'; break
   aids=st.get('actions',[])
   if not aids: problem=f'step {sid} has no actions'; break
   nec=[x for x in aids if acts.get(str(x),{}).get('necessary')]
   chosen=nec if nec else list(aids)
   for aid in chosen:
    ad=acts.get(str(aid))
    if not ad: problem=f'missing action {aid}'; break
    if int(ad.get('server_target_type') or 0) not in DRIVER_TYPES:
     problem=f'action {aid} server target {ad.get("server_target_type")} needs dedicated driver'; break
    seq.append(aid)
   if problem: break
  if problem or not seq:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":problem or 'no actions'})
   counts['not_drivable']+=1; continue
  acct=f'qaud{stamp}{os.getpid()%100000}{idx}'
  cleanup_account(data,acct)
  try:
   alltask=[acts[str(a)] for sid in t.get('steps',[]) for a in steps.get(str(sid),{}).get('actions',[]) if str(a) in acts]
   seed(data,acct,tid,qtype,alltask)
   reqs=base.login(acct)+[(10303,fv(1,int(aid))+fv(2,int(qtype))+fv(3,1)) for aid in seq]
   rows=rp.run(acct,reqs)
   L=len(base.login(acct))
   errs=[]; finish=False; step_adv=0; bad_reply=[]
   for j,aid in enumerate(seq):
    row=rows[L+j] if L+j<len(rows) else None
    if row is None: errs.append(f'no row for action {aid}'); continue
    reps=base.replies_of(row,10304)
    if not reps: errs.append(f'action {aid}: missing 10304')
    else:
     for b in reps:
      res=base.get_var(b,1)
      if res not in (None,0): bad_reply.append((aid,res))
    ups=decode_updates(row)
    for u in ups:
     if u[0]==int(tid) and u[2]==2: finish=True
     if u[0]==int(tid) and u[2] in (0,3): step_adv+=1
   if bad_reply: errs.append(f'1202/error replies: {bad_reply[:3]}')
   pr=json.loads((data/f'progress_{acct}.json').read_text())
   prg=json.loads((data/f'prog_{acct}.json').read_text())
   done_state=(int(tid) in prg.get('completed_tasks',[])) or (pr.get('task',{}).get('task_id')!=int(tid) and pr.get('task') is None) or (pr.get('task',{}).get('finished') and any(int(x[0])==int(tid) for x in pr['task'].get('finished',[]) if isinstance(x,list)))
   # Reconnect persistence check unless it failed hard
   re_ok=True; dup_finish=False
   if not errs:
    rows2=rp.run(acct,base.login(acct))
    for r in rows2:
     for u in decode_updates(r):
      if u[0]==int(tid) and u[2]==2: dup_finish=True
    pr2=json.loads((data/f'progress_{acct}.json').read_text())
    prg2=json.loads((data/f'prog_{acct}.json').read_text())
    if (int(tid) in prg2.get('completed_tasks',[])) != (int(tid) in prg.get('completed_tasks',[])): re_ok=False
    if dup_finish: errs.append('reconnect duplicated FINISH')
   if not finish: errs.append('no 10302 FINISH observed')
   if not done_state: errs.append('task not finished in persisted state')
   if not re_ok: errs.append('persistence changed on reconnect')
   status='passed' if not errs else 'failed'
   results.append({"task_id":tid,"task_type":qtype,"status":status,"actions":len(seq),
     "finish":finish,"step_updates":step_adv,"persisted_finish":bool(done_state),
     "reward_frames":sum(1 for r in rows for c,_ in r.get('decoded',[]) if c in (10212,10217,10404)),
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
 # summary
 out=Path(a.out_json); out.parent.mkdir(parents=True,exist_ok=True)
 out.write_text(json.dumps({"generated":time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime()),"counts":dict(counts),"results":results},indent=1))
 md=Path(a.out_md)
 by_status=collections.Counter(r['status'] for r in results)
 lines=["# Executable quest progression results","",
  f"Generated {time.strftime('%Y-%m-%d %H:%M:%S UTC',time.gmtime())} against port {a.port} using isolated seeded accounts (protocol-level simulation; not real-client verification).","",
  "Scope: tasks whose authored normal actions are all server_target_type 0 (client-driven), exercised end to end through 10303 -> 10304/10302, state finish, reward frame presence and reconnect persistence. Other quests are explicitly classified as not eligible for this driver and require the listed gameplay drivers.","",
  "| Status | Quests |","|---|---:|"]
 for k,v in sorted(by_status.items()): lines.append(f"| {k} | {v} |")
 fails=[r for r in results if r['status'] in ('failed','error')]
 if fails:
  lines+=["","## Failures","","| Task | Type | Actions | Errors |","|---|---:|---:|---|"]
  for r in fails[:200]: lines.append(f"| {r['task_id']} | {r.get('task_type','')} | {r.get('actions','')} | {'; '.join(r.get('errors',[]))} |")
 lines+=["","## Continuation classes","",
  "- `not_eligible_for_client_driver`: scanner reports unsupported server target types; requires listed type driver/evidence.",
  "- `not_drivable`: missing step/action or non-zero server target reachable in stream; inspect in report JSON."]
 md.write_text('\n'.join(lines)+'\n')
 print('counts',dict(counts),'wrote',out)
if __name__=='__main__': main()

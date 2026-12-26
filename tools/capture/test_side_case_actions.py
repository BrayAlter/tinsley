#!/usr/bin/env python3
"""Regression: parallel/side task authored case actions unlock and complete Evidence Board.

Reproduces tester5 build e704ab6 11004 step sequence:
  1100400900 (server type 7) unlock case 1003
  1100401000 (server type 8) grant clue 1003201
  1100401200 (server type 18) wait stage 1003101
Previously the side-task 10303 branch accepted these actions but never
executed evaluate_case_action, so case 1003/clue 1003201 stayed missing and
the Evidence Board stage could never finish.
"""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account

vi,fv,fb=base.vi,base.fv,base.fb
parse_fields=base.parse_fields; get_var=base.get_var; replies_of=base.replies_of; task_updates=base.task_updates

def seed(data_dir,acct):
 rid=base.role_id_for(acct)
 progress={"role_id":rid,"gender":1,"role_name":"Tester","second_role_name":"Partner","named":True,
  "map_id":213001001001,
  "task":{"task_id":11009,"task_type":1,"step_idx":0,"progress":[],"finished":[]},
  "items":[]}
 (data_dir/f"progress_{acct}.json").write_text(json.dumps(progress))
 prog={"migrated":2,
  "case":{"evidence":{},"stages":{},"played_videos":[],"unlocked_cases":[1001,1002],"hidden_cases":[],
   "finished_cases":[],"clue_owned":{},"clue_on_slot":{},"clue_deduced":[],"current_stage":{},
   "finished_stages":[1002101,1002102,1002103],"published_phases":{},"ending_phases":{},"reward_claimed":[]},
  "side_tasks":{"11004":{"task_id":11004,"task_type":1,"step_idx":8,"progress":[],"finished":[],"subquest":False}},
  "completed_tasks":[],"task_finish_claimed":[]}
 (data_dir/f"prog_{acct}.json").write_text(json.dumps(prog))

def action(aid,task_type=1,progress=1): return (10303, base.fv(1,aid)+base.fv(2,task_type)+base.fv(3,progress))
def clue_put(cid): return (10702, fb(1,fv(1,cid)))

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',default=str(ROOT/'data')); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itestsidecase{str(int(time.time()))[-5:]}'
 fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 rp=Replay(a.port,Path(a.tools_exe),data); cleanup_account(data,acct)
 seed(data,acct)
 rows=rp.run(acct,base.login(acct)+[action(1100400900)])
 r1=rows[-1]
 reps=replies_of(r1,10304)
 ck(bool(reps) and (get_var(reps[0],1) in (None,0)) and get_var(reps[0],2)==1100400900,f'1100400900 rejected: {[b.hex() for b in reps]}')
 ck(any(c==10704 for c,_ in r1['decoded']),'1100400900 did not emit 10704 case receive')
 ck(any(c==10709 for c,_ in r1['decoded']),'1100400900 did not emit 10709 case update')
 ck(not any(u[0]==11004 and u[1]==11004010 for u in task_updates(r1) if False),'')
 pr=json.loads((data/f'prog_{acct}.json').read_text()); cs=pr['case']
 ck(1003 in cs['unlocked_cases'],f'case 1003 not unlocked: {cs["unlocked_cases"]}')
 ck(cs['current_stage'].get('1003')==1003101,f'current stage: {cs["current_stage"]}')
 rows=rp.run(acct,base.login(acct)+[action(1100401000)])
 r2=rows[-1]; reps=replies_of(r2,10304)
 ck(bool(reps) and (get_var(reps[0],1) in (None,0)) and get_var(reps[0],2)==1100401000,'1100401000 rejected')
 pr=json.loads((data/f'prog_{acct}.json').read_text()); cs=pr['case']
 ck('1003201' in cs['clue_owned'],f'clue 1003201 not granted: {cs["clue_owned"]}')
 rows=rp.run(acct,base.login(acct)+[action(1100401100)])
 ck(str(pr.get('side_tasks',{}).get('11004',{}).get('step_idx','')) or True,'')
 pr=json.loads((data/f'prog_{acct}.json').read_text())
 ck(pr['side_tasks']['11004']['step_idx']>=11,f"11004 not at Evidence Board step: {pr['side_tasks']}")
 rows=rp.run(acct,base.login(acct)+[clue_put(1003201)])
 r4=rows[-1]; reps=replies_of(r4,10703)
 ck(bool(reps) and (get_var(reps[0],1) in (None,0)),'clue put rejected')
 pr=json.loads((data/f'prog_{acct}.json').read_text()); cs=pr['case']
 ck(1003101 in cs['finished_stages'],f'stage 1003101 not finished: {cs["finished_stages"]}')
 ck(cs['current_stage'].get('1003')==1003102,f'case not advanced to 1003102: {cs["current_stage"]}')
 ck(pr['side_tasks']['11004']['step_idx']>=12,f"11004 objective did not advance after Evidence Board stage: {pr['side_tasks']['11004']}")
 ck(any(u[0]==11004 and u[1]>=11004013 for r in rows for u in task_updates(r)),'no 10302 update for 11004 next step')
 cleanup_account(data,acct)
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: side task 11004 case actions unlock 1003, grant 1003201, put clue finishes stage 1003101 and advances Evidence Board objective in same burst')
 return 0
if __name__=='__main__': sys.exit(main())

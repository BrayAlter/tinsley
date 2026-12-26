#!/usr/bin/env python3
"""Regression: server_target_type 54 (p3=1) waits for referenced task completion.

Official publish capture 1798202407: after CS_CASE_PUBLISH_REQ for case 3001,
70100 finishes and newly published 70107 is sent at step 70107002 with action
7010700200 (type 54, p1=70100, p2=1, p3=1) already progressed, then advances to
step 70107003 in the same burst. This test verifies the wait is not satisfied
without 70100 in completed_tasks and auto-completes once it is present.
"""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account

def seed(data_dir,acct,done):
 rid=base.role_id_for(acct)
 progress={"role_id":rid,"gender":1,"role_name":"Tester","second_role_name":"Partner","named":True,
  "map_id":101001001001,"task":None,"items":[]}
 (data_dir/f"progress_{acct}.json").write_text(json.dumps(progress))
 prog={"migrated":2,
  "case":{"evidence":{},"stages":{},"played_videos":[],"unlocked_cases":[1001,1002],"hidden_cases":[],
   "finished_cases":[],"clue_owned":{},"clue_on_slot":{},"clue_deduced":[],"current_stage":{},
   "finished_stages":[],"published_phases":{},"ending_phases":{},"reward_claimed":[]},
  "side_tasks":{"70107":{"task_id":70107,"task_type":1,"step_idx":0,"progress":[],"finished":[],"subquest":False}},
  "completed_tasks":[70100] if done else [],"task_finish_claimed":[]}
 (data_dir/f"prog_{acct}.json").write_text(json.dumps(prog))

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41000); ap.add_argument('--data-dir',default=str(ROOT/'data')); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); fail=[]; stamp=str(int(time.time()))[-5:]
 def ck(c,m):
  if not c: fail.append(m)
 rp=Replay(a.port,Path(a.tools_exe),data)
 for done in (False,True):
  acct=f'itest54{stamp}{int(done)}'; cleanup_account(data,acct); seed(data,acct,done)
  reqs=base.login(acct)+[(10303,base.fv(1,7010700200)+base.fv(2,1)+base.fv(3,1))]
  rows=rp.run(acct,reqs)
  ups=[u for r in rows for u in base.task_updates(r)]
  rep=base.replies_of(rows[-1],10304)
  pr=json.loads((data/f'prog_{acct}.json').read_text())
  step=pr.get('side_tasks',{}).get('70107',{}).get('step_idx')
  if done:
   ck(bool(rep) and base.get_var(rep[0],1) in (None,0),f'10303 type54 report rejected: {[b.hex() for b in rep]}')
   ck(any(u[0]==70107 and u[1]>=70107003 for u in ups),f'no 10302 step update to 70107003: {ups}')
   ck(step==1,f'side task 70107 step_idx {step}, expected 1')
  else:
   ck(any(base.get_var(b,1) not in (None,0) for b in rep),f'type54 p3=1 report was not rejected without referenced task finished: {[b.hex() for b in rep]}')
   ck(not any(u[0]==70107 and u[1]>=70107003 for u in ups),f'type54 p3=1 advanced without referenced task finished: {ups}')
   ck(step==0,f'side task 70107 advanced without 70100 completed (step {step})')
  cleanup_account(data,acct)
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: type54 p3=1 task wait is gated on referenced task completion and auto-advances 70107 step 70107002->70107003')
 return 0
if __name__=='__main__': sys.exit(main())

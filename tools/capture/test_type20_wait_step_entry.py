#!/usr/bin/env python3
"""Regression: type20 referenced-task wait completed on step entry.

Task 60001 steps: 600010101/600010201 client actions, then 600010301 waits
(server_target_type 20) for task 9034. When 9034 finishes before the main task
reaches that step, the wait must still auto-complete once the preceding action
advances onto it; previously progress_server_waits omitted type 20, leaving the
main task stuck at the wait step despite completed_tasks containing 9034.
"""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account, seed_progress, seed_prog, read_prog

SIDE_ACTIONS=[90340000,90340100,90340200,90340300,90340400]
MAIN_ACTIONS=[600010101,600010201]

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41000); ap.add_argument('--data-dir',default=str(ROOT/'data')); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); stamp=str(int(time.time()))[-5:]; fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 rp=Replay(a.port,Path(a.tools_exe),data)
 # Positive: side 9034 finishes first, then main reaches type20 wait and finishes naturally.
 acct=f'itest20a{stamp}'; cleanup_account(data,acct)
 seed_progress(data,acct,60001,0)
 seed_prog(data,acct,side_tasks={"9034":{"task_id":9034,"task_type":2,"step_idx":0,"progress":[],"finished":[],"subquest":False}},completed_tasks=[],team_level=15)
 reqs=base.login(acct)+[(10303,base.fv(1,a)+base.fv(2,2)+base.fv(3,1)) for a in SIDE_ACTIONS]+[(10303,base.fv(1,a)+base.fv(2,1)+base.fv(3,1)) for a in MAIN_ACTIONS]
 rows=rp.run(acct,reqs)
 ups=[u for r in rows for u in base.task_updates(r)]
 ck(any(u[0]==9034 and u[2]==2 for u in ups),'no FINISH for side prerequisite 9034')
 ck(any(u[0]==60001 and u[2]==2 for u in ups),f'no FINISH for main 60001 after type20 wait: {ups}')
 prg=read_prog(data,acct)
 ck(9034 in prg.get('completed_tasks',[]),f'9034 missing from completed_tasks: {prg.get("completed_tasks")}')
 pr=json.loads((data/f'progress_{acct}.json').read_text()); t=pr.get('task') or {}
 ck(any(isinstance(x,list) and x and x[0]==60001 for x in t.get('finished',[])),f'60001 not in persisted finished: {t}')
 cleanup_account(data,acct)
 # Negative: side prerequisite missing; main must stop at the wait step and not finish.
 acct=f'itest20b{stamp}'; cleanup_account(data,acct)
 seed_progress(data,acct,60001,0)
 seed_prog(data,acct,side_tasks={},completed_tasks=[],team_level=15)
 rows=rp.run(acct,base.login(acct)+[(10303,base.fv(1,a)+base.fv(2,1)+base.fv(3,1)) for a in MAIN_ACTIONS])
 ups=[u for r in rows for u in base.task_updates(r)]
 ck(not any(u[0]==60001 and u[2]==2 for u in ups),f'main 60001 finished without side task 9034: {ups}')
 pr=json.loads((data/f'progress_{acct}.json').read_text()); t=pr.get('task') or {}
 ck(t.get('step_idx')==2,f'expected main at wait step 2, got {t}')
 cleanup_account(data,acct)
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: type20 wait auto-completes on step entry when referenced side task already finished; pending without it')
 return 0
if __name__=='__main__': sys.exit(main())

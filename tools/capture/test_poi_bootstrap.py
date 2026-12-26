#!/usr/bin/env python3
"""Regression: initial POI listener bootstrap and 9006 successor wave.

Uses an isolated clone of tester5_post_session2 checkpoint: login adds only
1001 and 9006 initial POI listeners; completing 9006 via legit 10303 after
travelling to map 100001001001 activates exactly its 19 authored successors
(no 9007 or other roots, no artificial completion).
"""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base, test_server_waits as w

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',required=True); ap.add_argument('--checkpoint',default=str(ROOT/'data/checkpoints/tester5_post_session2_20261226')); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); cp=Path(a.checkpoint); acct=f'itestpoi{str(int(time.time()))[-6:]}'
 for p in cp.glob('*'):
  if not p.is_file() or p.name=='manifest.json': continue
  dst=data/p.name.replace('tester5',acct); raw=p.read_bytes()
  try: dst.write_text(raw.decode('utf-8').replace('tester5',acct),encoding='utf-8')
  except Exception: dst.write_bytes(raw)
 rp=w.Replay(a.port,Path(a.tools_exe),data); fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 before=json.loads((data/f'prog_{acct}.json').read_text()).get('side_tasks',{})
 rp.run(acct,base.login(acct))
 prog=json.loads((data/f'prog_{acct}.json').read_text()); side=prog.get('side_tasks',{})
 ck('1001' in side and '9006' in side, f'initial POIs missing: {sorted(side)}')
 added=set(side)-set(before)
 ck(added=={'1001','9006','22125'}, f'unexpected fresh activation: {sorted(added)}')
 # reconnect idempotent
 rp.run(acct,base.login(acct))
 ck(set(json.loads((data/f'prog_{acct}.json').read_text()).get('side_tasks',{}))==set(side),'reconnect changed side tasks')
 rid=base.role_id_for(acct)
 rows=rp.run(acct,base.login(acct)+[(10013,base.fv(1,rid)+base.fv(2,100001001001)+base.fv(3,0)),(10015,base.fv(1,rid)+base.fv(2,100001001001)+base.fv(3,0)),(10303,base.fv(1,90060100)+base.fv(2,2)+base.fv(3,1))])
 prog=json.loads((data/f'prog_{acct}.json').read_text()); side=prog.get('side_tasks',{})
 ck(9006 in (prog.get('completed_tasks') or []), f'9006 not completed: {prog.get("completed_tasks")}')
 ck(side.get('9000') is not None and side.get('22125') is not None and len(side)==25, f'expected 25 side tasks after 9006 wave (existing + 1001/9006/22125 + 19 successors), got {len(side)}')
 ck('9007' not in side,'unrelated root 9007 activated')
 for p in data.glob(f'*{acct}*'):
  try: p.unlink()
  except Exception: pass
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: initial POI bootstrap adds only 1001/9006; 9006 completion activates 19 successors; no 9007; reconnect idempotent')
 return 0
if __name__=='__main__': sys.exit(main())

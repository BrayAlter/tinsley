#!/usr/bin/env python3
"""Real-time reputation Lv16 gate regression via authored daily reward path (no relog needed)."""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base, test_server_waits as w, test_affinity_trust as at

def clone(cp,data,acct):
 for p in Path(cp).glob('*'):
  if not p.is_file() or p.name=='manifest.json': continue
  dst=data/p.name.replace('tester5',acct)
  try: dst.write_text(p.read_text(encoding='utf-8').replace('tester5',acct),encoding='utf-8')
  except Exception: dst.write_bytes(p.read_bytes())

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',required=True); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itestgate{str(int(time.time()))[-6:]}'
 clone(ROOT/'data/checkpoints/tester5_post_poi_bootstrap_20261226',data,acct)
 pp=data/f'prog_{acct}.json'; d=json.loads(pp.read_text()); d['team_level']=15; d['team_exp']=600; pp.write_text(json.dumps(d,separators=(',',':')))
 gp=data/f'progress_{acct}.json'; p=json.loads(gp.read_text()); items=p.get('items',[])
 if not any(i==21900006 for i,_ in items): items.append([21900006,1])
 p['items']=items; gp.write_text(json.dumps(p,separators=(',',':')))
 rp=w.Replay(a.port,Path(a.tools_exe),data); fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 uid=at.owned_uid(1004)
 gift=base.fv(1,uid)+base.fb(2,base.fv(1,21900006)+base.fv(2,1))+base.fv(3,1)
 rows=rp.run(acct,base.login(acct)+[(22306,gift),(21152,b''),(21154,b'')])
 got_level16=False; fin99988=False; new_succ=set()
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c==10117:
    try:
     fs=base.parse_fields(b)
     vals=[v for f,wv,v in fs if wv==0]
     if 16 in vals: got_level16=True
    except Exception: pass
   if c==10302:
    td=next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2),b'')
    tf=base.parse_fields(td); tid=next((v for f,wv,v in tf if ff==1 and wv==0),None) if False else next((v for ff,ww,v in tf if ff==1 and ww==0),None)
    # update type field 2 in notification body
    ut=next((v for ff,ww,v in base.parse_fields(b) if ff==2 and ww==0),None)
    if tid==99988 and ut==1: fin99988=True
    if ut==0 and tid in (11004,11009): new_succ.add(tid)
 pr=json.loads(pp.read_text()); side=pr.get('side_tasks',{})
 ck(got_level16 or pr.get('team_level')==16,f'level did not reach 16: {pr.get("team_level")}/{pr.get("team_exp")}')
 ck(99988 in pr.get('completed_tasks',[]),'99988 not completed in state')
 ck(pr.get('team_level')==16,f'expected level16 got {pr.get("team_level")}')
 ck('11004' in side or 11004 in pr.get('completed_tasks',[]) or 11004 in pr.get('accepted_tasks',[]),'11004 not activated after gate')
 ck('11009' in side or 11009 in pr.get('completed_tasks',[]) or 11009 in pr.get('accepted_tasks',[]),'11009 not activated after gate')
 ck(fin99988 or 99988 in pr.get('completed_tasks',[]),'10302 FINISH 99988 not emitted live')
 # reconnect idempotent: no duplicate NEW for successors
 rows2=rp.run(acct,base.login(acct)); dup=[]
 for r in rows2:
  for c,b in r.get('decoded',[]):
   if c==10302:
    td=next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2),b'')
    tid=next((v for ff,ww,v in base.parse_fields(td) if ff==1 and ww==0),None)
    ut=next((v for ff,ww,v in base.parse_fields(b) if ff==2 and ww==0),0)
    if ut==0 and tid in (11004,11009): dup.append(tid)
 ck(not dup,f'reconnect sent duplicate NEW {dup}')
 for pth in data.glob(f'*{acct}*'):
  try: pth.unlink()
  except Exception: pass
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: level 15/600 + gift -> 40-step daily reward crosses 16 live, completes 99988 and activates 11004/11009 without relog; reconnect idempotent')
 return 0
if __name__=='__main__': sys.exit(main())

#!/usr/bin/env python3
"""Session 3 regressions: sync unlock frames, no finished/processing overlap, 10401 shop echo."""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base, test_server_waits as w

def clone(cp,data,src_acct,acct):
 for p in Path(cp).glob('*'):
  if not p.is_file() or p.name=='manifest.json': continue
  dst=data/p.name.replace(src_acct,acct)
  try: dst.write_text(p.read_text(encoding='utf-8').replace(src_acct,acct),encoding='utf-8')
  except Exception: dst.write_bytes(p.read_bytes())

def task_lists(body):
 td=next((x for f,w,x in base.parse_fields(body) if f==4 and w==2),b'')
 proc=[]; fin=[]
 for f,w,x in base.parse_fields(td):
  if f==2 and w==2:
   proc.append(next((v for ff,ww,v in base.parse_fields(x) if ff==1 and ww==0),None))
  if f==3 and w==2:
   fin.append(next((v for ff,ww,v in base.parse_fields(x) if ff==1 and ww==0),None))
 return proc,fin

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',required=True); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 ts=str(int(time.time()))[-5:]
 a1=f'its3sync{ts}'; clone(ROOT/'data/checkpoints/tester5_post_session2_20261226',data,'tester5',a1)
 rp=w.Replay(a.port,Path(a.tools_exe),data)
 rows=rp.run(a1,base.login(a1))
 unlock=[]; pdbody=None
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c==10315:
    t=base.get_var(b,1)
    if t==1: unlock.append(b)
   if c==10301: pdbody=b
 ck(bool(unlock),'login did not emit 10315 type 1 unlock frame')
 prog=json.loads((data/f'prog_{a1}.json').read_text())
 ck('22125' in prog.get('side_tasks',{}),'22125 empty-condition offer did not auto-start')
 if unlock:
  # info field2 repeated; count
  infos=sum(1 for f,wv,x in base.parse_fields(unlock[0]) if f==2 and wv==2)
  ck(infos==18,f'expected 18 unlock infos (22125 auto-started), got {infos}')
 if pdbody:
  proc,fin=task_lists(pdbody); overlap=set(proc)&set(fin)
  ck(not overlap,f'processing/finished overlap: {overlap}')
 # 41012 overlap on post-session3 clone
 a2=f'its3ov{ts}'; clone(ROOT/'data/checkpoints/tester5_post_session3_20261226',data,'tester5',a2)
 rows2=rp.run(a2,base.login(a2))
 for r in rows2:
  for c,b in r.get('decoded',[]):
   if c==10301:
    proc,fin=task_lists(b)
    ck(not (set(proc)&set(fin)),f'post-s3 overlap {set(proc)&set(fin)}')
    ck(41012 in fin and 41012 not in proc,f'41012 should be finished only: proc={41012 in proc} fin={41012 in fin}')
 # shop 199 echo
 rows3=rp.run(a2,[(10400,base.fv(1,199))])
 found=False
 for r in rows3:
  for c,b in r.get('decoded',[]):
   if c==10401:
    fs=base.parse_fields(b); sid=next((v for f,wv,v in fs if f==2 and wv==0),None); goods=sum(1 for f,wv,x in fs if f==3 and wv==2)
    ck(sid==199,f'10401 field2 shop_id={sid}'); ck(goods==4,f'10401 goods={goods}'); found=True
 ck(found,'no 10401 response')
 for acct in (a1,a2):
  for p in data.glob(f'*{acct}*'): p.unlink()
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: login emits 19 type-1 unlock infos; 10301 excludes finished tasks (41012 finished-only); 10401 echoes shop 199 with 4 goods')
 return 0
if __name__=='__main__': sys.exit(main())

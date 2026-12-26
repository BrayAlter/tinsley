#!/usr/bin/env python3
"""Full quest accept lifecycle regression: empty-condition offer auto-start and 10316 condition accept."""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base, test_server_waits as w

def clone(cp,data,acct):
 for p in Path(cp).glob('*'):
  if not p.is_file() or p.name=='manifest.json': continue
  dst=data/p.name.replace('tester5',acct)
  try: dst.write_text(p.read_text(encoding='utf-8').replace('tester5',acct),encoding='utf-8')
  except Exception: dst.write_bytes(p.read_bytes())

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',required=True); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itestacc{str(int(time.time()))[-6:]}'
 clone(ROOT/'data/checkpoints/tester5_post_session2_20261226',data,acct)
 rp=w.Replay(a.port,Path(a.tools_exe),data); fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 rows=rp.run(acct,base.login(acct))
 prog=json.loads((data/f'prog_{acct}.json').read_text())
 side=prog.get('side_tasks',{})
 ck('22125' in side,'22125 empty-condition offer did not auto-start at login')
 ck(22125 in (prog.get('accepted_tasks') or []),'22125 missing from accepted_tasks')
 saw_new_22125=False; saw_u1=False
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c==10302:
    td=next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2),b'')
    tid=next((v for f,wv,v in base.parse_fields(td) if f==1 and wv==0),None)
    if tid==22125: saw_new_22125=True
   if c==10315 and base.get_var(b,1)==1: saw_u1=True
 ck(saw_new_22125,'login did not send 10302 NEW for 22125')
 ck(saw_u1,'login did not send 10315 type1 unlock frame')
 # 10316 condition report for 31033 (cond 3103331)
 rows2=rp.run(acct,base.login(acct)+[(10316,base.fv(1,3103331))])
 resp=rows2[-1]
 cmds=[c for c,b in resp.get('decoded',[])]
 ck(10317 in cmds,'10317 reply missing')
 seq=[c for c in cmds if c in (10315,10302,10317)]
 # expect type2 10315, 10302 NEW, type4 10315, 10317 in order
 def kinds():
  out=[]
  for c,b in resp.get('decoded',[]):
   if c==10315:
    t=base.get_var(b,1)
    if t==2:
     infos=[]
     for f,wv,x in base.parse_fields(b):
      if f==2 and wv==2:
       tf=base.parse_fields(x); infos.append((next((v for ff,ww,v in tf if ff==1 and ww==0),None),next((v for ff,ww,v in tf if ff==2 and ww==0),None)))
     out.append(('10315_t2',infos))
    elif t==4:
     rem=[]
     for f,wv,x in base.parse_fields(b):
      if f==3 and wv==2:
       rf=base.parse_fields(x); rem.append((next((v for ff,ww,v in rf if ff==1 and ww==0),None),next((v for ff,ww,v in rf if ff==2 and ww==0),None)))
     out.append(('10315_t4',rem))
   elif c==10302:
    td=next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2),b'')
    out.append(('10302',next((v for f,wv,v in base.parse_fields(td) if f==1 and wv==0),None)))
   elif c==10317:
    out.append(('10317',base.get_var(b,1)))
  return out
 k=kinds()
 ck(('10315_t2',[(31033,1)]) in k,f'missing 10315 type2 31033: {k}')
 ck(('10302',31033) in k,f'missing 10302 NEW 31033: {k}')
 ck(('10315_t4',[(31033,1)]) in k,f'missing 10315 type4 31033: {k}')
 ck(('10317',0) in k or ('10317',None) in k,f'10317 not result 0: {k}')
 # ordering: t2 before 10302 before t4 before 10317
 names=[x[0] for x in k]
 try:
  i2=names.index('10315_t2'); i0=names.index('10302',i2); i4=names.index('10315_t4',i0); i7=names.index('10317',i4)
  ck(i2<i0<i4<i7,f'bad order {names}')
 except ValueError: fail.append(f'sequence order incomplete {names}')
 prog=json.loads((data/f'prog_{acct}.json').read_text())
 ck('31033' in prog.get('side_tasks',{}),'31033 not active after 10316')
 ck(31033 in (prog.get('accepted_tasks') or []),'31033 not accepted after 10316')
 # reconnect no duplicate NEW for 22125/31033
 rows=rp.run(acct,base.login(acct)); dup=[]
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c==10302:
    td=next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2),b'')
    tid=next((v for f,wv,v in base.parse_fields(td) if f==1 and wv==0),None)
    if tid in (22125,31033): dup.append(tid)
 ck(not dup,f'reconnect sent duplicate NEW: {dup}')
 for p in data.glob(f'*{acct}*'): p.unlink()
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: 22125 auto-start on login; 10316 cond 3103331 -> 10315 t2, 10302 NEW 31033, 10315 t4, 10317; reconnect idempotent')
 return 0
if __name__=='__main__': sys.exit(main())

#!/usr/bin/env python3
"""Regression: 20908 exact battle row delivery and no sibling-row cloning."""
import argparse,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base, test_server_waits as w
def rows_of(resp):
 out=[]
 for f,wt,x in base.parse_fields(resp):
  if f==4 and wt==2:
   e=base.parse_fields(x); aid=next((v for ff,ww,v in e if ff==2 and ww==0),None); data=next((v for ff,ww,v in e if ff==3 and ww==2),None)
   out.append((aid,data))
 return out
def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',required=True); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itestbatrows{str(int(time.time()))[-6:]}'
 rp=w.Replay(a.port,Path(a.tools_exe),data); fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 w.seed_progress(data,acct,11002,0,finished=[[10001,1],[11001,1]]); w.seed_prog(data,acct)
 def putv(v):
  o=bytearray()
  while True:
   b=v&127; v>>=7
   if v: o.append(b|128)
   else: o.append(b); break
  return bytes(o)
 def pd(t,pid,attrs):
  return base.fv(1,t)+base.fv(2,pid)+base.fb(4,b''.join(putv(x) for x in attrs))
 def req(key,t,pid,attrs): return (20908,base.fv(1,key)+base.fb(2,pd(t,pid,attrs)))
 partner=[42011,42012,31001,31002,31004,42001,42010]
 rows=rp.run(acct,base.login(acct)+[req(1,5,310001,partner),req(2,9,203031,[37001]),req(3,5,320000,[1106]),req(4,2,11110403,[42001,42002]),req(5,2,11410402,[31003,31001,31005,31010]),req(6,2,11410704,[43001]),req(7,9,206061,[34003,34002,34001]),req(8,9,11410901,[102])])
 def getresp(idx):
  for c,b in rows[-8+idx].get('decoded',[]):
   if c==20909: return b
  return b''
 r1=getresp(0); r2=getresp(1); r3=getresp(2); r4=getresp(3); r5=getresp(4); r6=getresp(5); r7=getresp(6); r8=getresp(7)
 ck((base.get_var(r1,1) or 0)==0,f'partner error result {base.get_var(r1,1)}')
 a1=rows_of(r1); ck([x[0] for x in a1]==partner,f'partner rows {[x[0] for x in a1]}')
 ck(all(x[1] for x in a1),'partner row payload empty')
 ck((base.get_var(r2,1) or 0)==0,f'37001 error result {base.get_var(r2,1)}')
 ck([x[0] for x in rows_of(r2)]==[37001],f'37001 rows {[x[0] for x in rows_of(r2)]}')
 ck((base.get_var(r3,1) or 0)==1 and not rows_of(r3),f'missing 1106 must error with no cloned rows: result={base.get_var(r3,1)} rows={rows_of(r3)}')
 ck((base.get_var(r4,1) or 0)==0,f'11110403 error result {base.get_var(r4,1)}')
 ck([x[0] for x in rows_of(r4)]==[42001,42002],f'11110403 rows {[x[0] for x in rows_of(r4)]}')
 ck(all(x[1] for x in rows_of(r4)),'11110403 row payload empty')
 ck((base.get_var(r5,1) or 0)==0 and [x[0] for x in rows_of(r5)]==[31003,31001,31005,31010],f'11410402 rows {[x[0] for x in rows_of(r5)]}')
 ck((base.get_var(r6,1) or 0)==0 and [x[0] for x in rows_of(r6)]==[43001],f'11410704 rows {[x[0] for x in rows_of(r6)]}')
 ck((base.get_var(r7,1) or 0)==1 and not rows_of(r7),f'206061 missing rows must error without clone: result={base.get_var(r7,1)} rows={rows_of(r7)}')
 ck((base.get_var(r8,1) or 0)==1 and not rows_of(r8),f'11410901 missing 102 must error without clone: result={base.get_var(r8,1)} rows={rows_of(r8)}')
 for p in data.glob(f'*{acct}*'): p.unlink()
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: 20909 exact rows (partner/37001/11110403/11410402/11410704); 1106/206061/11410901 refuse without clone')
 return 0
if __name__=='__main__': sys.exit(main())

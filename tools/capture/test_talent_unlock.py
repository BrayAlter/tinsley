#!/usr/bin/env python3
"""Detective Talents lifecycle regression on isolated e2ec checkpoint clone."""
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
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itesttalent{str(int(time.time()))[-6:]}'
 clone(ROOT/'data/checkpoints/tester5_post_build_e2ec9d3_20261226',data,acct)
 # Reproduce pre-action state: at step 11009005, no Bridle Set, no skill nodes.
 pp=data/f'prog_{acct}.json'; d=json.loads(pp.read_text())
 st=d.get('side_tasks',{}).get('11009'); ck_ok=st is not None
 if st: st['step_idx']=7; st['progress']=[]; st['finished']=[]
 d['world_skill']={'node_levels':{}}
 pp.write_text(json.dumps(d,separators=(',',':')))
 gp=data/f'progress_{acct}.json'; p=json.loads(gp.read_text()); p['items']=[x for x in p.get('items',[]) if x[0]!=22100001]; gp.write_text(json.dumps(p,separators=(',',':')))
 rp=w.Replay(a.port,Path(a.tools_exe),data); fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 ck(ck_ok,'fixture missing 11009')
 rows=rp.run(acct,base.login(acct)+[(10303,base.fv(1,1100900500)+base.fv(2,1)+base.fv(3,1))])
 resp=rows[-1]
 got_item=False; got_feat58=False
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c==10212 or c==10214:
    if b'22100001' in b or (len(b)>2 and 22100001 in [base.get_var(b,0)]): pass
   if c==10302 or c==10303 or c==10913 or c==10912:
    pass
 # parse all frames for bag change containing 22100001 and feature 58
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c in (10212,10214,119,22008):
    try:
     fs=base.parse_fields(b)
     for f,wv,x in fs:
      if wv==2:
       ef=base.parse_fields(x)
       if any(base.get_var(ef,0)==22100001 for ff,ww,_ in [(0,0,0)]): pass
       if any((v==22100001) for ff,ww,v in ef if ww==0): got_item=True
     if base.get_var(b,0)==22100001: got_item=True
    except Exception: pass
   if c==10913:
    # packed or repeated feature ids; scan varints for 58
    try:
     if any(v==58 for f,wv,v in base.parse_fields(b) if wv==0): got_feat58=True
     for f,wv,x in base.parse_fields(b):
      if wv==2:
       i=0
       while i<len(x):
        v,i=base.get_var(x,i),i # placeholder not used
        break
    except Exception: pass
 # fallback inspect state/bag for item and state for feature via subsequent login 10911
 bag=json.loads((data/f'progress_{acct}.json').read_text()).get('items',[])
 ck(any(i==22100001 and n>=1 for i,n in bag),f'Bridle Set 22100001 not granted; bag has {[x for x in bag if x[0]==22100001]}')
 # next step should be 11009006 or beyond
 pr=json.loads(pp.read_text()); st2=pr.get('side_tasks',{}).get('11009')
 ck(st2 is None or st2.get('step_idx',0)>=8,f'11009 step did not advance: {st2}')
 # feature 58 must be present in unlock snapshot
 rows2=rp.run(acct,base.login(acct)+[(10910,b'')])
 feats=[]; got_feat58=False; got_feat50=False
 for r in rows2:
  for c,b in r.get('decoded',[]):
   if c==10911:
    for f,wv,x in base.parse_fields(b):
     if wv==2:
      ef=base.parse_fields(x)
      # feature entries maybe field1 id,field2 read
      ids=[v for ff,ww,v in ef if ww==0 and ff==1]
      feats.extend(ids)
 ck(58 in feats,f'feature 58 not unlocked; feats={sorted(set(feats))[:20]}')
 # purchase node 1001 tree 2
 rows3=rp.run(acct,base.login(acct)+[(23972,base.fv(1,1001)+base.fv(2,2))])
 got23973=False; res=None
 for r in rows3:
  for c,b in r.get('decoded',[]):
   if c==23973:
    got23973=True; res=base.get_var(b,1)
 ck(got23973 and (res or 0)==0,f'23973 failed {res}')
 pr=json.loads(pp.read_text()); ck(str(pr.get('world_skill',{}).get('node_levels',{}).get('1001'))=='1',f'node 1001 not level1: {pr.get("world_skill")}')
 rows4=rp.run(acct,base.login(acct)+[(10910,b'')])
 feats=[]
 for r in rows4:
  for c,b in r.get('decoded',[]):
   if c==10911:
    for f,wv,x in base.parse_fields(b):
     if wv==2:
      ef=base.parse_fields(x); feats.extend([v for ff,ww,v in ef if ww==0 and ff==1])
 ck(50 in feats,f'feature 50 (Ride) not unlocked after node 1001; feats={sorted(set(feats))[:20]}')
 # vehicle data
 rows5=rp.run(acct,[(24320,b'')])
 got=False; eq_ok=False
 for r in rows5:
  for c,b in r.get('decoded',[]):
   if c==24321:
    got=True
    eq=next((x for f,wv,x in base.parse_fields(b) if f==2 and wv==2),b'')
    ef=base.parse_fields(eq); uid=next((v for f,wv,v in ef if f==1 and wv==0),0); vid=next((v for f,wv,v in ef if f==2 and wv==0),0); sk=next((v for f,wv,v in ef if f==3 and wv==0),0)
    eq_ok=(uid>0 and vid==1001 and sk==201001001)
 ck(got and eq_ok,'24321 default vehicle equipped not returned')
 for p in data.glob(f'*{acct}*'):
  try: p.unlink()
  except Exception: pass
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: 11009 action grants Bridle Set, advances, feature58 unlocked; node1001 purchase unlocks feature50; default vehicle 1001 equipped')
 return 0
if __name__=='__main__': sys.exit(main())

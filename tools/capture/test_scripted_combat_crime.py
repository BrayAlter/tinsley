#!/usr/bin/env python3
"""Crime scripted combat regression: exact fight row 6 + map-team override team 8.

Evidence: tester5 build b7ac4bd recording mitm-1798288272-1:
- 20908 request play_data attr_ids [6] got 20909 result=1 -> enemies never spawned.
- 10132 team_type 7 src=213001001001 ext=11004029 resolved default map team 10
  (one member 1004001) instead of P_MapTeamTable field-4 override team 8
  (three members 1008001, 1008002, 1008003).
"""
import argparse,json,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account
fv,fb=base.fv,base.fb

def seed(data_dir,acct):
 rid=base.role_id_for(acct)
 progress={"role_id":rid,"gender":1,"role_name":"Tester","second_role_name":"Partner","named":True,
  "map_id":213001001001,
  "task":{"task_id":11009,"task_type":1,"step_idx":0,"progress":[],"finished":[]},"items":[]}
 (data_dir/f"progress_{acct}.json").write_text(json.dumps(progress))
 prog={"migrated":2,"case":{"evidence":{},"stages":{},"played_videos":[],"unlocked_cases":[1001,1002,1003],
   "hidden_cases":[],"finished_cases":[],"clue_owned":{},"clue_on_slot":{},"clue_deduced":[],"current_stage":{},
   "finished_stages":[1002101,1002102,1002103,1003101],"published_phases":{},"ending_phases":{},"reward_claimed":[]},
  "side_tasks":{"11004":{"task_id":11004,"task_type":1,"step_idx":38,"progress":[],"finished":[],"subquest":False}},
  "completed_tasks":[],"task_finish_claimed":[]}
 (data_dir/f"prog_{acct}.json").write_text(json.dumps(prog))

def varint(b,i):
 v=0;s=0
 while i<len(b):
  x=b[i];i+=1;v|=(x&127)<<s
  if x<128:return v,i
  s+=7
 return v,i

def parse_fields2(b):
 out=[];i=0
 while i<len(b):
  tag,i=varint(b,i);f=tag>>3;w=tag&7
  if w==0: v,i=varint(b,i);out.append((f,w,v))
  elif w==2:
   l,i=varint(b,i);out.append((f,w,b[i:i+l]));i+=l
  else: break
 return out

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41200); ap.add_argument('--data-dir',default=str(ROOT/'data')); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itestcrimecombat{str(int(time.time()))[-5:]}'
 fail=[]
 def ck(c,m):
  if not c: fail.append(m)
 rows_file=json.loads((Path(str(data))/'battle_attributes.json').read_text())['rows']
 ck(any(r.get('AttributeID')==6 for r in rows_file),'exact battle row AttributeID 6 missing from data/battle_attributes.json')
 cleanup_account(data,acct); seed(data,acct)
 rp=Replay(a.port,Path(a.tools_exe),data)
 play_data=fv(1,2)+fv(2,21300301)+fb(4,b'\x06')
 req20908=(20908,fv(1,1)+fb(2,play_data))
 team_src=fv(1,213001001001)+fv(2,11004029)
 req10132=(10132,fv(1,7)+fb(2,team_src))
 rows=rp.run(acct,base.login(acct)+[req20908,req10132])
 r_battle=rows[-2]; r_team=rows[-1]
 resp=[b for c,b in r_battle['decoded'] if c==20909]
 ck(bool(resp),'no 20909 response')
 if resp:
  f=parse_fields2(resp[0]); res=next((v for ff,w,v in f if ff==1 and w==0),0)
  ck(res==0,f'20909 result={res}, expected 0 for exact row 6')
  dat=[x for ff,w,x in f if ff==4 and w==2]
  ck(bool(dat),'20909 has no data row')
  if dat:
   df=parse_fields2(dat[0]); aid=next((v for ff,w,v in df if ff==2 and w==0),None); payload=next((x for ff,w,x in df if ff==3 and w==2),b'')
   ck(aid==6 and len(payload)>0 and next((v for ff,w,v in parse_fields2(dat[0]) if ff==1 and w==0),0)==0,f'20909 row attr={aid} payloadlen={len(payload)}')
 # team frames: expect 23302 pushes before 10133 with three tmp ids
 dec=r_team['decoded']
 cmds=[c for c,_ in dec]
 ck(10133 in cmds,'no 10133 team reply')
 adds=[b for c,b in dec if c==23302]
 ck(len(adds)>=3,f'expected 3 temp character pushes, got {len(adds)}')
 ids=set()
 for b in adds:
  f=parse_fields2(b); one=next((x for ff,w,x in f if ff==1 and w==2),b'')
  of=parse_fields2(one); tid=next((v for ff,w,v in of if ff==2 and w==0),None)
  if tid: ids.add(tid)
 ck({1008001,1008002,1008003}.issubset(ids),f'temp push ids incomplete: {sorted(ids)}')
 rsp=[b for c,b in dec if c==10133]
 if rsp:
  body=rsp[0]
  # cur_team carries resolved member character ids (male main 1002 + 1004 + 1006)
  for cid in (1002,1004,1006):
   ck(parse_present(body,cid),f'10133 cur_team missing resolved character {cid}')
 pr=json.loads((data/f'prog_{acct}.json').read_text()); tt=pr.get('temp_team',{})
 act=tt.get('active') or tt.get('sources') or []
 # active persisted source members should be three with tmp ids
 txt=json.dumps(tt)
 for tid in (1008001,1008002,1008003): ck(str(tid) in txt,f'persisted temp team missing {tid}')
 cleanup_account(data,acct)
 if fail:
  print('FAILURES:'); [print(' -',x) for x in fail]; return 1
 print('PASS: 20909 exact row 6 succeeds; 10132 step 11004029 resolves override team 8 with three temp characters (1008001/2/3)')
 return 0

def parse_present(body,target):
 # Search raw varint encodings inside protobuf bytes (tmp id field is varint).
 t=target
 head=b''
 while True:
  head+=bytes([(t&0x7f)|0x80]); t>>=7
  if t==0:
   head+=b'\x00' # overwritten below
   break
 # build proper varint
 out=bytearray(); v=target
 while True:
  b=v&0x7f; v>>=7
  if v: out.append(b|0x80)
  else: out.append(b); break
 return bytes(out) in body

if __name__=='__main__': sys.exit(main())

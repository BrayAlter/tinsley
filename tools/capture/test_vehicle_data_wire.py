#!/usr/bin/env python3
"""Wire-schema regression for SC_Vehicle_Data_Rsp (cmd 24321).

The 8f4f972 regression double-wrapped VehicleData.owned entries as
field 1 bytes containing another field 1 bytes; the client pb decoder
reported: type mismatch for field 'uid' at offset 22, varint expected
for type uint64, got bytes, and world entry stalled at 90%.
"""
import argparse,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]
sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base, test_server_waits as w, test_affinity_trust as at

def field_map(b):
 out={}
 for f,w,v in base.parse_fields(b):
  out.setdefault(f,[]).append((w,v))
 return out

def read_varint(b,i):
 v=0;s=0
 while i<len(b):
  x=b[i];i+=1;v|=(x&127)<<s
  if x<128: return v,i
  s+=7
 return v,i

def validate_24321(body):
 errs=[]
 top=field_map(body)
 if 1 in top:
  v=top[1][0][1]
  if v!=0: errs.append(f'result={v}')
 eq=None; vd=None
 for w,v in top.get(2,[]):
  if w==2: eq=field_map(v)
  else: errs.append('equipped not length-delimited')
 eq_vals={}
 if eq:
  for f in (1,2,3):
   if f not in eq or eq[f][0][0]!=0: errs.append(f'equipped field{f} missing/non-varint')
   else: eq_vals[f]=eq[f][0][1]
  if eq_vals.get(2)!=1001: errs.append(f'equipped id={eq_vals.get(2)}')
  if eq_vals.get(3)!=201001001: errs.append(f'equipped skin={eq_vals.get(3)}')
  if eq_vals.get(1,0)<=0: errs.append('equipped uid<=0')
 else: errs.append('equipped field missing')
 for w,v in top.get(3,[]):
  if w==2: vd=field_map(v)
  else: errs.append('vehicle_data not length-delimited')
 if not vd or not vd.get(1): errs.append('vehicle_data.owned empty')
 else:
  for w,v in vd.get(1,[]):
   if w!=2: errs.append('owned entry not message'); continue
   ef=field_map(v)
   # Critical: OneVehicleData.uid must be a direct varint field 1, not bytes.
   if 1 not in ef: errs.append('owned entry missing uid')
   else:
    ww,val=ef[1][0]
    if ww!=0: errs.append(f"owned entry uid wire type {ww} (double wrapper regression)")
    elif val!=eq_vals.get(1): errs.append('owned uid != equipped uid')
   for f,exp in ((2,1001),(3,201001001)):
    if f not in ef or ef[f][0][0]!=0 or ef[f][0][1]!=exp:
     errs.append(f'owned entry field{f} invalid: {ef.get(f)}')
 return errs

def main():
 ap=argparse.ArgumentParser(); ap.add_argument('--port',type=int,default=41000); ap.add_argument('--data-dir',required=True); ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 a=ap.parse_args(); data=Path(a.data_dir); acct=f'itestvehwire{str(int(time.time()))[-5:]}'
 rp=w.Replay(a.port,Path(a.tools_exe),data)
 rows=rp.run(acct,[(24320,b'')])
 bodies=[]
 for r in rows:
  for c,b in r.get('decoded',[]):
   if c==24321: bodies.append(b)
 errs=['missing 24321'] if not bodies else []
 for b in bodies: errs.extend(validate_24321(b))
 # Negative check: the old malformed body must be detected by the validator.
 bad=bytes.fromhex('120e08e99bebdc0310e90718a990ec5f1a140a100a0e08e99bebdc0310e90718a990ec5f1200')
 if not validate_24321(bad): errs.append('validator failed to detect double-wrapped owned entry')
 for p in data.glob(f'*{acct}*'):
  try: p.unlink()
  except Exception: pass
 if errs:
  print('FAILURES:'); [print(' -',e) for e in errs]; return 1
 print('PASS: 24321 SC_Vehicle_Data_Rsp wire schema valid (equipped uid/id/skin + direct OneVehicleData owned entry); double-wrapper rejected')
 return 0
if __name__=='__main__': sys.exit(main())

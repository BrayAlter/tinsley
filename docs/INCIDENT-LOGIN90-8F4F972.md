# Login 90% stall incident on 8f4f972

## Summary
`8f4f972` broke world entry for every account: the `24321 SC_Vehicle_Data_Rsp` login burst reply introduced in that build double-wrapped each `VehicleData.owned` entry. The client protobuf decoder rejected the frame, leaving world loading at 90%.

## Preserved evidence (captured before any restart)
- `recordings/backups/incidents/20261226-login90-8f4f972/` (148 files, SHA-256 manifest): tester5 state files, server log excerpt, recorder log `mitm-1798286960-1.log`, client `SilverPalace.log` (12:09:21–12:10:19).
- No account reset, reward rollback, or unrelated progression change. Recordings untouched.

## Exact failure
Client log `12.09.29:156`, `ConnectInfo.lua:631`:
`decode msg failed ... 包ID :24321, error: type mismatch for field 'uid' at offset 22, varint expected for type uint64, got bytes`

Frame sent by server (38 bytes body, 76 app bytes in recorder):
`120e08e99bebdc0310e90718a990ec5f1a140a100a0e08e99bebdc0310e90718a990ec5f1200`

Schema (`cs_vehicle.proto`): `SC_Vehicle_Data_Rsp { result=1; VehicleEquipped equipped=2; VehicleData vehicle_data=3; }`, `VehicleData.owned` is `repeated OneVehicleData` where `OneVehicleData { uid=1; id=2; skin_ids=3; }`.
The handler wrapped `OneVehicleData` once in a field-1 submessage (`owned`) and again as `VehicleData.owned[0]` (`0a10 0a0e ...`), so the client saw `OneVehicleData.uid` as wire type 2 bytes. It is now emitted directly as `VehicleData.owned[0] = 0a0e 08...10e90718a990ec5f` with no extra layer.

## Comparison against last successful e2ec9d3 login
- `24321` old body: 8 bytes `12001a040a001200`; new body: 38 bytes double-wrapped.
- Received command sequence matches e2ec9d3 (same 10001..24501 burst, including 10911/10301/20163/23971/24327).
- Recorder frame bodies for `20163`, `23971`, `24327` are byte-identical to e2ec9d3; `10301` differs only in task progress content valid on the wire; `10911` differs only by full unlock condition/feature entries; `24321` is the only frame with a wire-type schema mismatch.
- Client remained in `SP_OW_Main` for 48 seconds waiting for initialization, then tore down (`s_Common_PuzzleLoadingSystem.lua:668` nil `PuzzleManager` occurred during teardown, not as the cause). The Lua decode error is the only protocol error before the stall.
- Global regression, not tester5-specific: 24320 is requested during every login burst, so any account would receive the malformed 24321.

## Fix and regression test
- `crates/tinsley-server/src/gateway.rs` CMD_CS_24320: removed the extra wrapper; emit `VehicleData.owned[0]` directly as OneVehicleData; equipped remains uid/id/skin; stable uid `1000001001`, vehicle 1001, skin 201001001.
- New `tools/capture/test_vehicle_data_wire.py`: parses 24321 per `SC_Vehicle_Data_Rsp` and rejects wire-type-2 uid on owned entries; includes negative check on the old malformed body.
- Existing `test_talent_unlock.py` (feature58, node1001, feature50, vehicle state), `test_live_rep_gate.py` pass on the deployed build.
- `cargo test -p tinsley-server`: 112 passed.
- Deployed CONFIG PASS, RESOURCE CHECK PASS, PRESTART PASS on 41000/40000/8080/18080.

## Verification status
- Automated wire validation and protocol regressions pass.
- Real-client world entry has NOT been re-verified in this session; live client retest is required. tester5 state is unchanged from the post-reconcile checkpoint.

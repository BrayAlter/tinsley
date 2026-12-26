# Incident 2026-12-26 02:39 local: real-client login stuck at 90%

## Evidence preserved

Failed session preserved read-only under `recordings/backups/incidents/20261226-0241-login90/` (29 files, manifest.json with SHA-256):
- Real client install folder is `D:\Game\SilverPalaceLauncherGlobal\Silver Palace PS\SilverPalace\Saved\Logs\`; first-session log is `PS_SilverPalace-backup-2026.12.26-02.41.06.log` (15,404 lines), second launch log `PS_SilverPalace.log` (9,362 lines), plus netsilver/SDK logs.
- Recorder backend capture `mitm-1798252787-1.log` (98,799 B, 233 lines, connection 02:39:47-02:41:01) and `app.log`/`data.log`/`gate.bin`.
- Server `recon/server_ps.log` and recorder `data/recorder.log`.
- Tester4 state files copied from `data/` to the backup folder; originals untouched.

The recorder successfully captured the failed login and world-entry sequence.

## Reconstructed sequence

- 02:39:47 handshake and login/auth complete; 10001/10002/10031/10007/10035/10101/10100/10300/... requests proceed.
- 10015 enters world; 02:39:56 server sends 10301 task snapshot, 21501 empty patrol kill list and 21504 patrol-monster position response (8,687 B, 314 entries).
- Client emits 21802 and receives 21803 empty; no further client requests. Client stays at 90% loading until closed at 02:41:01, then relaunched at 02:41:37 and closed at 02:41:56.
- Client first-session log at 02:39:58 records: `LogUnLua: Warning: Error: ... Module/MainModule_BigWorld/SM_BW_NPCMonster/ModuleSystem/s_BW_NPCM_NPCMonster_ServerData.lua:98: attempt to index a nil value (field 'rot')`.

## Root cause

`patrol::patrol_monster_pos_res` emitted the official leading placeholder in 21504 as a completely empty `MonsterPos` entry (`put_empty_msg_field`). The official recording decodes that placeholder as `{pos:{}, rot:{}}`: both sub-messages are present but empty. With the wholly empty entry, the client Lua reads `rot` as nil and throws while building NPC monster server data during world entry, blocking loading at 90%.

This is a regression from Batch B patrol monster support added between the last real-client verified baseline `4baf83c` and deployed `ab75466`; unrelated overnight systems (side tasks, affinity, talents, equipment rarity, validation) are not implicated by the client log.

## Fix

- `proto.rs`: added `put_pos_rot_placeholder` which writes `pos` and `rot` as present empty sub-messages.
- `patrol.rs`: 21504 uses the presence-preserving placeholder; regression test now asserts placeholder has both `pos` and `rot` sub-messages present and empty (old code fails this test).
- Preserved gateway stale-validation, side-task closure, and all other overnight gameplay systems.

## Verification pending

Rust patrol tests pass (3/3); full tests and deployment verification recorded in `docs/OVERNIGHT-2026-12-25-REPORT.md`. Real-client world entry has NOT yet been confirmed; user must retry login. Do not mark resolved until world entry succeeds.


## Deployment status (2026-12-26)

- Fix commit and deployed commit: `8780e00` (`feature/official-gameplay-systems`).
- Release build verified: `cargo test -p tinsley-server` 112 passed / 0 failed, including patrol placeholder regression test.
- Deployment: PS PID 18184 on 41000/8080, recorder PID 14864 on 40000/18080; `recording_preflight.py --mode prestart` -> `PRESTART PASS`; `validate_gameplay_data.py` -> 16 datasets pass; `test_patrol_monsters.py` -> PASS (313 clusters across 22 blocks; leading placeholder now carries present-empty pos/rot).
- Tester4 state after incident preserved in backup: 18 tester4 files unchanged versus backup manifest; no reset or forced progression.
- Real-client verification: **pending user retry**. World entry is not claimed resolved until the client actually enters the world.

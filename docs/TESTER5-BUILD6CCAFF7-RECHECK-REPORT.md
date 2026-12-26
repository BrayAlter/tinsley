# Tester5 build 6ccaff7 recheck — P0 natural side-quest lifecycle repair

## Root cause
The client journal lists accepted/active tasks (processing_tasks), while `10314` only carries task-accept markers (TaskAcceptInfo). Our server had two missing accept transitions:
1. Offers with no accept conditions (`22125`, unlock 500006) were only offered in `10314`/`10315` and never started. Official initial `10301` has `22125` in processing_tasks.
2. Conditional offers (`31033`, `31109`, etc.) require the client's `10316 CS_Task_Accept_Cond_Update_Req` when the player satisfies the world/condition trigger. `progression_net.rs::task_accept_cond_update` only stored the condition and replied `10317`; it never started the quest or emitted the official sequence. Official recording (`mitm-1798202407-1.timeline.json`) shows: `10316 cond_id=3103331` at t=74829 -> `10315` type 2 CondUpdate with finished_cond_ids -> `10302 NEW` -> `10315` type 4 AcceptSuccess -> `10317`; same for cond `300001` -> task `31109`.

Therefore the previous 19-info unlock frame was valid and sent, but it only created unaccepted map offers; no side quest entered processing/visible journal state. The 19 vs 21 explanation: 21 offers total, two (`21135`, `21136`) were already notified before the repair, so the repaired frame carried the 19 newly notified infos. Session 3's 267 side tasks are POI listeners plus four type-1 tasks, not accepted side quests; the only accepted/visible type-1 tasks were system tasks including 99988 "Raise Reputation".

## Raise Reputation (task 99988)
- `data/tasks.json`: task 99988 has step `9998800` (target_type 27), then step `9998801`:
  - necessary action `999880100`: server_target_type 6, server_param1 `16` -> Raise Reputation to Lv.16. This is the only necessary completion condition.
  - three non-necessary actions `999880101/02/03`: target_type 32, client_param1 `999880199`, client_param2 `1`.
- Localization (`recon/tables/c_en.data`, decoded): `1510001043` Raise Reputation; `1510001025` Complete City Roaming; `1510001026` Complete Phase Plan; `1510001028` Complete Detective's Gauntlet; `1862003620` City Roaming grants Steps, rewards and Reputation; `1862003111` Agenda includes City Roaming, Detective's Gauntlets and Simulation; `1862003612` Detective's Gauntlets give material rewards.
- Conclusion: the other three objectives are non-necessary recommendation activities that can contribute Reputation, not mandatory gates for 99988. Only Reputation Lv.16 is enforced. Local extraction has no City Roaming/Phase Plan/Gauntlet tables or handlers; they are not implemented by this server beyond generic task/progression, so 99988's gate is currently reputation EXP.

## Implemented changes
- `gateway.rs::ensure_root_side_tasks`: auto-start unlocked offers whose authored `accept_conds` are empty (officially verified by 22125 active at initial login), emitting `10302 NEW` + `10315` type 4 AcceptSuccess. Live tester5 login after deployment activated exactly `22125` (accepted_tasks + side_tasks 267 -> 268), wallet/team/completed ledger unchanged.
- `progression_net.rs::task_accept_cond_update`: stores reported client condition, evaluates authored accept defs using the reported condition, activates eligible offers, and emits official order `10315 type2 CondUpdate`, `10302 NEW`, `10315 type4 AcceptSuccess`, then `10317 result 0`. No quest-ID-specific patches; all authored offers with matching conditions are handled.
- Previous fixes retained: login propagation of 10315 type1 unlock frames; 10301 excludes finished ids from processing (41012 finished-only); 10401 echoes shop id; 42002 exact battle row; collection reset flags.

## Verification (synthetic/protocol/checkpoint-clone; real-client pending)
- Rust tests: 112 passed, 0 failed.
- New `test_accept_lifecycle.py` PASS on tester5_post_session2 clone: 22125 auto-starts on login with 10302 NEW; 10316 cond `3103331` produces exact sequence `10315 t2 [31033]`, `10302 NEW 31033`, `10315 t4 [31033]`, `10317 result 0`; 31033 active/accepted; reconnect idempotent.
- `test_poi_bootstrap.py` PASS (adds 1001/9006/22125; 9006 wave still 19 successors; no 9007).
- `test_side_tasks.py` PASS (27 side tasks expected, 22125 included).
- `test_s3_regressions.py` PASS (18 new unlock infos, 22125 auto-start, no finished/processing overlap, 10401 shop id echo).
- `test_dungeon_enemy_rows.py` PASS.
- Deployed regression run: `test_accept_lifecycle`, `test_s3_regressions`, `test_poi_bootstrap`, `test_dungeon_enemy_rows`, `test_side_tasks`, `test_partner_debut`, `test_wallborne_maze`, `test_revelation_lifecycle` all PASS.
- Deployment: `CONFIG PASS` (manifest 1.0.1.16, 1881/1881 files, 16 datasets); `RESOURCE CHECK PASS` (`cache_removed=true`, `missing_probe=404`); `PRESTART PASS`; listeners `41000,40000,8080,18080`.
- Evidence preserved at `recordings/backups/qa/tester5_build6ccaff7_recheck_20261226/` and checkpoint `tester5_post_build6ccaff7_recheck_20261226`; post-auto-start live state checkpoint created after login.

## Remaining gaps
- Client must still send `10316` as the player approaches/interacts with an offered task marker; no 10316 occurred in the recheck recording before this fix. Real-client verification must confirm offerings appear on the map/accept UI and that 10316 then starts visible journal quests.
- City Roaming, Phase Plan and Detective's Gauntlets have authored names/roles but their tables/handlers are not in local extraction; they remain unimplemented progression activities.
- Most POI listener tasks have authored reward 0; reaching Reputation Lv.16 depends on real accepted side-quest rewards and activities. No EXP was granted artificially.
- Vitality, Free Time, P-reset/re-entry and remaining secondary systems remain as documented in `docs/TESTER5-SESSION3-CONSOLIDATED-REPORT.md`.

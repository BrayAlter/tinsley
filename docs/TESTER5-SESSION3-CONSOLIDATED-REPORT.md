# Tester5 Session 3 QA — consolidated development report

Deployed code commit: final commit on `feature/official-gameplay-systems` (see git log immediately following docs commit; code changes are gateway login sync, 10301 finished/processing filter, 10401 shop_id echo; runtime data adds exact row 42002). Documentation commit: this report commit. Branch pushed to `origin`. Official client untouched; two-process recorder architecture preserved.

## Evidence preservation
- Session 3 report saved at `docs/TESTER5-QA-SESSION3.md`; bundle `recordings/backups/qa/tester5_session3_20261226/` (113 files, SHA-256 manifest, logs/client_logs/state/attachment). Protected checkpoint `data/checkpoints/tester5_post_session3_20261226/`; post-repair checkpoint `tester5_post_s3_notification_repair_20261226/`. Tester1–4 and earlier checkpoints preserved; tester5 not reset.
- Tested build `e9abcce` (docs tip `416f4d4`); exe SHA-256 `b9bbad509e26fb404242cce1aeb117dbd6bfc341b829bb81688a070159822bd5`.
- Capture integrity: two tester5 connections: `mitm-1798267495-1.log` from 2026-12-26 06:44:55 UTC, 1,031 app events (318 c2s/713 s2c); `mitm-1798267956-2.log` from 06:52:36 UTC, 1,589 app events (757 c2s/832 s2c); 2,620 total; no malformed JSON app records; both attributed to tester5 by state continuity.
- Reconstructed timeline: login 10301 at t=8439 had 7 processing + 10 finished (41012 in both); 10314 offered 21 tasks; `90060100` at t=11467 finished 9006 and emitted 19 NEW type-2 successors; client then completed 18 more POI tasks; connection 1 emitted 280 NEW / 19 FINISH / 9 NORMAL frames, matching 263 active + 19 completed = 282 type-2 tasks. Client registered `2_9006`, `2_90061..3`. Collection/chest persistence stayed correct; reconnect stable; café lifecycle ran; shop 199 requested with four goods; dungeon `11110403` requested `[42001, 42002]`.

## Natural progression
- Tester5 state: 267 side tasks (263 POIQuest + 4 type-1), 23 completed, level 14 EXP 80; 1001 and 9006 were active at login, then 9006 completed naturally by the client's 10303 after High Peers visit.
- Authored 9006 requires action `90060100` (target type 1006 POI arrival); its 19 direct successors are POIQuest listeners, not the 21 side-quest offers. Offers unlock from accept conditions on main tasks `10001/11001/11002` and already existed; they never gained unlock notifications because login discarded `sync_team_world_frames` frames (`gateway.rs:4743`). Fix: propagate those 10315 type-1 unlock frames into login extras; live tester5 notification ledger repaired (`unlock_notified` reset from 21 to the two previously sent ids then login re-emitted one 10315 type-1 with 19 infos and restored 21); no tasks/rewards changed.
- Automated regression `test_s3_regressions.py` PASS: clone with pre-unlock ledger emits 19 unlock infos; no finished/processing overlap. `test_poi_bootstrap.py` still PASS.
- 41012: stale duplicate in finished and processing; fixed encoding to exclude finished ids from processing; login snapshot now finished-only. No force-completion or progression change. Authored `41012.next=[]`, reward `601020` already claimed; reputation level 16 (`99988`) still requires natural EXP.
- Why previous test passed while gameplay seemed stuck: the test forced 9006 and checked successor activation, not unlock notifications or offer visibility; most completed POI tasks have authored `reward=0`, so reputation barely moved (+40 from `11111201`/`11120403`, +40 collection).
- Open: offer 22125 (no accept conditions) never auto-starts; 10316 condition report path only stores conditions and does not start quests (no 10311/10316 in Session 3 logs); future natural offer acceptance may still block. Do not fabricate rewards or lower thresholds.

## Ordinary dungeon
- Actual failing encounter in Session 3: `play_data` type 2 id `11110403` requested fight rows `[42001, 42002]`; server returned error result 1 because `42002` was absent. Partner Debut passed with 7 rows.
- Extracted exact official row `42002` from `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json` t=6264663, role <ROLE_ID_REDACTED>/world 976, ID 42002001, decrypted and validated AttributeID 42002; appended to `data/battle_attributes.json` (24 rows incl. prior 37001 and Partner rows). No sibling cloning; incomplete rows still refuse (1106 remains missing for 320000).
- Regression `test_dungeon_enemy_rows.py` PASS: partner 7 rows, 203031 37001, 11110403 rows 42001+42002, missing 1106 errors without fabricated rows.
- Battle attribute scalability: exact recovered snapshots cover all currently encountered requests; reusable derivation from authored tables remains unproven; no generated formulas implemented.

## Grab and puzzles
- Working Grab and Maze are preserved; no code changed Grab. No evidence establishes that the earlier collection reset correction caused Grab to work.
- Session 3 packets: static root `205001001001` snapshot state 20501; only client interact-state update `11121007 state=1` at t=402159; delete `111112010201` result 4703 (POI interact state, not verified puzzle root). `11121007` persisted across reconnect and maps. P-key reset is client-local (`s_Common_PuzzleManager.lua:296-312`), no network request. Missing movable object would follow if a static puzzle initializes as Finish (`lt_Common_Puzzle_Instance.lua:336-344`) and skips non-permanent objects, but the affected unfinished puzzle ID is not proven from this captured interval. No server reset command fabricated; targeted capture needed (video + 22502-22507/20100-20104/client ResetPuzzleInstance logs for one known unfinished puzzle and one known completed control).
- Collection reconnect remains fixed; no new persistence failure established; `22506` result 4703 open.

## Mind Shard Exchange — Reactor Crystal
- Shop 199 catalog is authored (`19901001..004`, Reactor Crystal 770002 ×360, outputs Simulation/Judgment/Deduction shots); client requested only shop 199 and server returned four goods. Official 10401 echoes `shop_id#2`; our response omitted field 2. Implemented echo; regression verifies shop 199 + 4 goods. Authored shop 197 Mind Shard remains separate; multi-shop 10405/10406 schema and other shop ids remain open. Real-client verification pending.

## Vitality / Free Time / shared architecture
- Vitality identity verified: item 770003 / PlayerDataType.Stamina; spent to claim dungeon rewards, recovers over time, replenishable with Reactor Crystals. Exact capacity/regen/cost values not present in inspected local tables; Session 3 has zero 10205 packets; official has 18. Not implemented (no invented caps/rates/costs).
- Free Time identity verified by localization for café claims; numeric resource id not found. `coffee_claim` currently checks score/reward and increments claims without Free Time consumption. Café tables exist but cost/reset fields undecoded; no values invented; reward improvement pending evidence.
- Shared architecture: resources are distinct authored concepts; reuse wallet/reward transaction helpers only after auth data; no speculative infrastructure added.

## Secondary systems
- Exploration/Expose/Urban Recollections/open-world battle reward eligibility/Craft/gacha history/achievement timing/constellation red dot/Reconciliation crash safety remain as previous report; no new evidence in Session 3 changes their disposition. Collection EXP drops (`500005/500001`) are working and contribute +40 team EXP in Session 3.

## QA disposition
- QA-001/002 real-client verified; QA-005 Partner Debut real-client verified and automated regression PASS; QA-006 basic Grab real-client verified; QA-007 Maze playable real-client, reset/re-entry open; QA-008 chest persistence real-client verified + wallborne regression PASS; QA-003 side-quest/reputation: bootstrap/9006 wave real-client verified, unlock notification and 41012 overlap fixed, offer auto-start/10316 and reputation economy still open; QA-004 ordinary dungeon: 42002 exact row added/auto-tested, 1106/320000 and broader lifecycle open; QA-019 disappearing object: evidence-gated client/static-Finish mechanism; QA-020 P reset: client-local path, no server handler added; QA-021 Reactor Crystal: 10401 shop_id echo implemented/auto-tested, awaiting real client; QA-022 Vitality: identity only, values evidence-gated; QA-023 Free Time: identity only, values evidence-gated; QA-009–018 unchanged/open or evidence-gated.

## Verification and delivery
- Rust tests: 112 passed / 0 failed. Deployed tests PASS on 41000: `test_s3_regressions`, `test_dungeon_enemy_rows`, `test_partner_debut`, `test_wallborne_maze`, `test_side_tasks`, `test_revelation_lifecycle`.
- Deployment `deploy_private.py --start`: `CONFIG PASS: manifest ver=1.0.1.16 files=1881 local=1881 backup=1881 datasets=16`; `RUNTIME PASS: RESOURCE CHECK PASS ... cache_removed=true missing_probe=404; PRESTART PASS; listeners=41000,40000,8080,18080`.
- Live tester5 login replay after deployment verified: unlock frames sent 1, no finished/processing overlap, wallet/team/completed ledger unchanged, 267 side tasks, task 41012 still step 6/finished-only, unlock ledger restored to 21.
- DeepSeek usage: 2 workers (`deleg_3ff4ee96`), both hit iteration cap before writing files but findings were verified and saved as `docs/DEEPSEEK-S3-ECONOMY.md` and `docs/DEEPSEEK-S3-PUZZLE-PROGRESSION.md`; Astra usage this session: zero.

## Player continuation checklist
1. Log in tester5 and open the task/side-quest journal; unlock notifications for the 21 available side-quest offers should now appear. Accept and complete an offered side quest; report which offer becomes available/completable and whether reputation EXP increases.
2. Visit the city dungeon / ordinary dungeon that previously had no enemies (encounter 11110403); confirm enemies appear and the battle can start/complete. Do not test 320000/1106 yet (known missing row).
3. Re-open Store > Mind Shard Exchange > Reactor Crystal; confirm the exchange goods are now visible and a valid exchange consumes Reactor Crystals and delivers the material; report if the tab is still empty.
4. For unfinished puzzles: test one known moving-block puzzle, leave the area and return, then press P; report puzzle/object names and whether the object disappears or P resets it. Do not retest completed chests unless a regression appears.
5. Café: play a stage and report whether a Free Time balance is shown and whether claiming rewards consumes it; we have not yet implemented Free Time deductions without authored values.

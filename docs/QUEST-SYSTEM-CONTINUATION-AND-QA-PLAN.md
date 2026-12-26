# Quest system continuation, evidence requests, and consolidated player QA plan

Date: 2026-12-26. Branch `feature/official-gameplay-systems`. Model: DeepSeek V4.1 Flash only; no Astra or other OpenAI models/subagents were invoked.

## Current verification layers

| Layer | Result | Meaning |
|---|---|---|
| Static scanner (`docs/reports/quest-compatibility-report.json`) | 910 tasks; 814 system-level handler status; 96 unverified/partial | Handler/data matrix only, not execution |
| Executable progression (`docs/reports/quest-executable-results.json`) | 742 passed / 72 not_drivable / 96 not_eligible / 0 failed | Protocol-level isolated execution across all eligible action/map/case/side-chain quests; drivers listed in report |
| Targeted protocol tests | `test_type54_task_wait`, `test_side_case_actions`, `test_scripted_combat_crime`, plus deployed suite | Specific mechanisms, boundaries, and regressions |
| Real-client verification | Pending consolidated QA session | Only a real client confirms UI, scene, combat, and cutscene behavior |

Executable framework (`tools/capture/quest_progression_framework.py`) seeds an isolated account at step 0 with authored prerequisites (completed referenced tasks for type 20, level/item/letter/shop where the driver owns those state inputs), walks authored necessary actions (or all actions for optional-only steps), sends legitimate 10303 reports, validates 10304 result/order, 10302 state updates, task finish, reward-related frames, and reconnect idempotence. Quests containing map/scene exit, case stage waits, affinity, timers, or dungeon-clear hooks are explicitly listed as `not_drivable` with the exact action/type reason; they are not marked passed.

## Batch 2 completed work

1. **Action step routing defect fixed (`tasks.rs`)**: `action_step_index` trusted `Action.step_id`, but authored rows `111321010200` and `112237010200` are listed in step `1113210102` / `1122370102` while their `step_id` says `1113210101` / `1122370101`. Client reports were treated as late and final steps never finished. The index now prefers the task step action list, with metadata fallback. Rust regression test added; executable framework tasks 11132101 and 11223701 now finish.
2. **Type 54 p3=1 implemented (`gateway.rs`)**: Official recovered publish capture `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json` events 22134-22145 show `10712 CS_CASE_PUBLISH_REQ(case 3001)` -> 70100 FINISH -> 70107 NEW at step 70107002 with action 7010700200 (type 54, p1=70100, p2=1, p3=1) already progressed -> immediate step 70107003 update. Server now satisfies p3=1 when referenced task is in `completed_tasks`, rejects report 1202 otherwise, and auto-progresses via `progress_server_waits`. p3=0 rows remain a pending barrier because their meaning was not observed in any capture.
3. **Unsupported investigation matrix updated**: added explicit `partially_implemented` entry for 54 and `insufficient_evidence` entries for 49, 50, 23, 27, 51, 33, 37, 43 with inspected sources and missing evidence. Type 50 investigation confirmed `P_Letters` Event=3 delivers 23002 for trigger tasks and `story_letters.rs` tracks delivered/read/replied letters, but delivered-vs-read condition for type 50 is not disambiguated by any capture; left unguessed.
4. **Executable framework added** (`tools/capture/quest_progression_framework.py`) and results published under `docs/reports/`.

## Remaining unsupported mechanisms and exact missing evidence

| Mechanism | Affected | Investigation completed | Exact missing evidence |
|---|---|---|---|
| Type 54 p3=0 | 86 actions / 32 quests total, p3=1 subset done | Official p3=1 capture proves referenced-task completion; p3=0 target tasks inspected (806xx/807xx/910xxx) | One official decoded `10302` for a p3=0 action showing target task state |
| Type 49 | 10 actions | Tasks 80101-05 wait 80107; 80201-05 wait 80210; 41007 waits 1030401; p2=1; no capture | Official capture of 80101/80201/41007 completion; start vs accept semantics |
| Type 50 | 4 actions | P_Letters Event=3 + delivered/read/replied state inspected; no capture | Official capture showing letter objective completes on received, opened, or replied |
| Type 23 | 2 normal actions + 219 dormant fail_action rows | Normal rows reference map param same as map id; fail_action not executed | Official capture for normal 2112001800/7010006200 or fail_action trigger |
| Type 27 | 13 actions | Parameters and collection tables inspected; no state mapping confirmed | Official capture and authoritative collection-state key |
| Type 51 | 3 actions (61004) | Own task id p1; p2 61005xxx/6100600x; no capture | Official capture |
| Types 33 / 37 / 43 | 1 action each (4100600100 / 2112003000 / 4100800200) | Neighboring task steps inspected; no enum definition or capture | Official capture or client enum/definition |
| Type 17 mode 2 | 8 actions | Default ownership implemented; mode 2 unresolved | Official capture of mode-2 clue condition |
| Case stage advance_type 4 | stage 1006108 (task 11028) | Catalog stage graph inspected; enum meaning unconfirmed | Official capture of stage 1006108 completion event |
| Missing exact battle rows | 102, 1106, 34001, 34002, 34003, other dungeon candidates | Row 6 recovered exactly from official 1797997335; missing rows refuse partial 20909 | Official capture at the specific encounter with same role/world context |
| Vitality / Free Time | Global resource rules | Prior audits; no exact numeric capacity/cost/regen authority | Official capture of normal consume/regen/cost transactions |

## Consolidated official-recording request (only if authorized local evidence remains insufficient)

1. **Type 49/54 p3=0**: run official account until an 801/802/806/807/910 side/publish task waits; record login through the `10302` update where the wait completes. Include the task list/update after accepting or finishing the referenced task.
2. **Type 50**: deliver one letter objective (21001/61001/910001/111017) and record whether objective advances on letter delivery `23002`, open/read, or reply.
3. **Type 27/51/17-mode2/33/37/43**: one official completion each; for type 23 one map-arrival/fail-action sample.
4. **Case stage advance_type 4**: official capture of stage 1006108 (task 11028 step 1102801300) changing stage state, with `10709`/`10712` frames.
5. **Dungeon rows**: first official encounter requesting each missing AttributeID (102, 1106, 34001, 34002, 34003); preserve raw mitm recording and role/world context so encrypted row decode is possible.
6. **Vitality/Free Time**: normal play capture of consuming, regenerating, and being blocked by insufficient Vitality/Free Time, plus any reward-cost transaction.

Do not record new official captures solely to demonstrate already automated behavior; use existing authorized recordings first.

## Prioritized player QA plan (single session when ready)

1. Use tester5 current checkpoint; do not reset. Confirm login reaches world and quest list; no 90% loader regression.
2. Verify Crime/11004 combat: three temporary party members, enemies spawn, battle starts and ends, quest objective advances (already automated exact row 6 + team 8 override).
3. Continue Crime through next objectives; report exact objective text and whether immediate relog changes it (distinguishes persistence vs live notification gaps).
4. Open City Roaming daily missions; perform one normal consume/gift/reward action and verify daily mission counter (system-level hook coverage already automated).
5. Complete one side quest affected by type 54 p3=1 (e.g. case publish branch 70107 if reachable) and one type 49/50 objective if reachable; capture client log if it stalls.
6. Run one scripted combat and one dungeon row from the targeted list; record raw mitm if 20909 refuses due missing exact row.
7. Verify Evidence Board clue flow once more (regression test flaked once under parallel load; single run passed).

## Batch 3 update

Executable coverage expanded from 581 to 742 passed (0 failed). New drivers cover type20 side-task prerequisite chains, map transitions (4/44/46), NPC map/interaction (31), dungeon-clear (28), case prerequisites (17 mode 0/18/34/36), hand-in/gates/letters/shop/world-time (2/3/6/26/41/52) and case effects (7/8/35). New server fixes: type20 waits auto-complete on step entry from completed_tasks; side tasks finishing via progress_side_waits now trigger main on_server_task_finished + progress_main_with_finalize (80729 fixed); stale action step routing; type54 p3=1. Remaining 72 not_drivable are prerequisite-chain evidence/driver limits (mostly prerequisite task requiring 54/51/map-side), 3 case34 multi-ending stage conflicts, 1 affinity type53, 1 type41 p2=0 barrier.

## Continuation backlog (next actionable batches)

1. Extend executable framework drivers for map/scene actions (4/31/44/46), case stage waits (17/18/34/36), timers (26), affinity (42/53), and shop/letter (41/52) so coverage approaches the 814 scanner-supported quests; classification already separates blockers.
2. Add login-time sweep so active side tasks with satisfied type 54 p3=1 waits progress without waiting for a publish/action event; verify same-burst publish ordering against official events 22134-22145.
3. Resolve type 49/50 from official evidence if recordings become available; implement generic evaluator and update matrix.
4. Recover remaining exact battle rows only from authorized captures; never synthesize partial rows.
5. Re-audit case stage advance_type 4 and Vitality/Free Time once evidence is available.

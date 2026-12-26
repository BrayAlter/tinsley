# Quest and gameplay compatibility audit: implementation progress

Date: 2026-12-26. Branch `feature/official-gameplay-systems`. Model: DeepSeek V4.1 Flash only; no Astra or OpenAI subagents were invoked.

## 1. Evidence preserved
- `recordings/backups/qa/tester5_comprehensive_audit_20261226/` (38 files + manifest): tester5 state, server log, mitm recordings `mitm-1798287561-1.log`, `mitm-1798288272-1.log`, client log.
- Prior evidence bundles and checkpoints remain untouched. Tester5 was not reset or rolled back.

## 2. Authored inventory scanned
Source: `data/tasks.json`, `data/case_catalog.json`, `data/unlock.json`, `data/tmp_teams.json`, `data/map_teams.json`, `data/progression.json`, `data/npcs.json`, `data/battle_attributes.json`, generated reports under `docs/reports/`, and prior specialist audits.

| Item | Count |
|---|---:|
| Tasks | 910 |
| Steps | 5,963 |
| Actions | 8,705 |
| Accept conditions | 73 |
| Unlock conditions / features | 420 / 91 |
| Distinct `target_type` values | 71 |
| Distinct `server_target_type` values | 35 |
| Temporary character profiles defined / referenced by story teams | 221 / 28 (0 missing) |
| Map temporary-team entries | 39 maps (context overrides now included) |
| Story temporary-team rows | 25 |

Machine-readable per-quest matrix: `docs/reports/quest-compatibility-report.json` (910 quest records with step/action counts, target types, unsupported types, Mind Palace flag, status). Human summary: `docs/reports/quest-compatibility-report.md`. Support vocabulary: `tools/capture/quest_support_matrix.json`.

Current scanner statuses: 814 `implemented_auto_tested_system_level`, 96 `not_implemented_or_unverified`. These are **system-level matrix statuses, not proof of real-client completion**; a quest using only client-driven type 0 actions is not independently verified by this count.

## 3. Server action type coverage
Implemented/evaluated in server: `0, 1, 2, 3, 4, 6, 7, 8, 15, 17 (default ownership; mode 2 pending), 18, 20, 26, 28, 31, 34, 35, 36, 41, 42, 44, 46, 52, 53`.

Unsupported/server-missing types from current 910-task data:
- `54` (86 normal actions, 32 side quests): `server_param1` = existing task id, `p2=1`, `p3=0/1`; no official capture; semantics unrecovered. Evidence gap.
- `23` (219 actions: 175 fail_action targets, 10 orphans, 2 normal): fail actions are dormant because fail_action execution is not implemented; normal rows reference map ids. Evidence gap / deferred.
- `49` (10): existing task id, p2=1; child-task namespace semantics unrecovered. Evidence gap.
- `50` (4): letter id; received vs read condition unconfirmed. Evidence gap.
- `27` (13) and `51` (3): collection-table ids not yet mapped to persisted world collection state. Evidence gap.
- `33` (1), `37` (1), `43` (1): insufficient evidence. Evidence gap.
- `17` mode 2 (8 rows): explicit non-ownership clue condition unrecovered. Evidence gap.
- Case stage `advance_type=4` (`1006108`, used by main quest 11028 step 1102801300): enum meaning unrecovered. Evidence gap.

All client-side target types (71 distinct values in the action inventory) are carried to the client; server support is measured by `server_target_type`. Unsupported server types remain at the 1202 pending barrier or are not reachable, not silently marked complete.

## 4. Implemented fixes in this sweep

### 4.1 Parallel/side task case actions (commit b7ac4bd, retained)
`evaluate_case_action` case mutations (types 7, 8, 17, 18, 34, 35, 36) now run in the side/parallel 10303 branch before step advancement, emit `10704/10705/10709` before the task reply, save case state in the same transaction, and reject with 1202 on an unsatisfied authored prerequisite. Idempotent login recovery applies missed case mutations (7, 8, 34) for side actions accepted before the fix. Test: `test_side_case_actions.py` (11004 unlocks case 1003, grants clue 1003201, clue put finishes stage 1003101, advances objective in same burst).

### 4.2 Crime scripted combat: exact enemy row and complete temporary party (this batch)
Evidence from `mitm-1798288272-1.log`:
- Step `11004040` action `1100404000` (target_type 1020, param 21300301) starts scripted battle field 1000105. Client sent `20900 -> 20901`, `20906 -> 20907`, then `20908` play_data attr_ids `[6]`. Server replied `20909 result=1, battle_key=1` because `AttributeID 6` was missing, so `IsBattleCoreDataPrepared_CPP` never started the battle field and no enemies spawned. After relocation/relog the client retried the same 20908 at t=176032 and got the same error.
- `20909` on the official capture `mitm-1797997335-1.log` t=2222516 contained exact row AttributeID 6 ciphertext. Decrypted with that capture's role id 3657479466 / world 976; decoded row ID 6101, growth 101, MAXHP 625, ATK 15, DEF 400, DEF_Tenacity 20, MaxStun 600, Stagger_Max 999999999, Stagger_RecoveryDelay 5, Stagger_RecoveryRate 12, Counterattack_Multiplier 1, DEF_AbnElem_Threshold 2000, Stagger_TriggerCount 2. Appended to `data/battle_attributes.json` (now 29 rows; backup `.bak_attr6`). No sibling cloning, no fabricated stats.
- Temporary party: at t=94952 client sent `10132 team_type=7 team_src{src=213001001001, ext=11004029}`. `P_MapTeamTable` row 7 has field 4 overrides `11004029=8` and `11004048=10`; default `InitTmpTeam` is 10. Our extractor ignored field 4, so the server resolved team 10 (one member 1004001) instead of team 8 (members 1008001, 1008002, 1008003; character ids 1001/1004/1006 with gender-adaptive main). Extractor now exports `overrides` for every map team row, and `MapTmpTeams::resolve(map_id, context, gender)` selects the matching context override. Gateway passes the 10132 `src_ext` context. All three profiles exist in `data/temporary_characters.json`.
- Test: `tools/capture/test_scripted_combat_crime.py` PASS: exact 20909 row 6 succeeds; 10132 step 11004029 resolves override team 8 with three temp character pushes (1008001/2/3) and resolved character ids (1002/1004/1006) in 10133.

### 4.3 System audit status by domain
- Progression engine: main/side/parallel action evaluation, option/necessary step rules, server waits for supported types, rewards/claim ledger, finalization/successors, unlock conditions, reconnect recovery. Partial gaps: unsupported server types listed above; optional-only step policy audits; fail_action execution; some tutorial/guide callbacks.
- Scripted combat: battle open/start/data/leave protocol, exact fight-row lookup with encrypted rows, missing rows reject rather than fabricate; scripted 20900/20906 flow works with exact rows; temp party resolution now covers map-team context overrides. Gaps: missing exact rows 102, 1106, 34001, 34002, 34003 (and other dungeon candidates); battle scripts that depend on server-side combat events are client-authoritative and only battle-end reporting is server-recorded.
- World/scene: map enter/exit, temp investigation maps, temp team map sources, chase position/battle triggers, teleport/position actions. Gaps: type 54/49/50/27/51/33/37/43 semantics; full scene restoration audit.
- Investigation: Evidence Board clue put/unput/deduce, case unlock/grant/wait/stage complete/hide, world-skill tree/feature unlocks. Gaps: case stage advance_type 4, full case-relation conditions, later detective talent nodes.
- Economy/resources: task reward drops, item/wallet/roster grants, claim-once ledgers, item-spend type 2, shop type 52, affinity type 42/53, daily mission hooks, Vitality/Free Time partially unknown. Gaps: Vitality capacity/regen/cost enforcement, Free Time numeric identity and costs, double-pay business reward semantics pending authored resource rules.

## 5. Automated verification
- Rust: `cargo test -p tinsley-server` 113 passed, 0 failed (includes new map-team context override unit test).
- Deployed server tests PASS: `test_scripted_combat_crime`, `test_side_case_actions`, `test_vehicle_data_wire`, `test_talent_unlock`, `test_live_rep_gate`, `test_accept_lifecycle`, `test_s3_regressions`, `test_dungeon_enemy_rows`, `test_evidence_board` (rerun after transient parallel run).
- Scanner: `python tools/capture/quest_compatibility_scan.py` regenerated `docs/reports/quest-compatibility-report.{json,md}`.
- Deployment: CONFIG PASS (manifest 1.0.1.16, files 1881/1881, datasets 16), RESOURCE CHECK PASS (`cache_removed=true`, `missing_probe=404`), PRESTART PASS, listeners 41000/40000/8080/18080.
- Real-client verification: pending for this batch. Live client retest is required; automated tests alone are not proof of client compatibility.

## 6. Consolidated official recording / evidence requests (priority order)
1. Type 54 and type 49 quest actions: one official capture showing the target child task id, p2/p3 fields, and the exact `10302` transition that completes the wait (Crime or side family).
2. Type 50 letter objective: capture of letter receipt/read and the resulting `10302` for a type-50 action.
3. Type 27 / 51 collection-table objectives and type 17 mode 2: one official completion each.
4. Case stage `advance_type=4` (stage 1006108) and any later detective talent nodes/costs.
5. Missing exact battle rows: AttributeID 102, 1106, 34001, 34002, 34003; capture from a fresh official account at the corresponding scripted/dungeon encounter (encrypted row requires same role context).
6. Vitality/Free Time resource rules: normal consumption, regeneration/cap, overflow and reward cost data.

## 7. Continuation checklist
1. Use the cloned-state scripts and `deploy_private.py`; never modify official install or tester5 progression without checkpoint.
2. Run `tools/capture/quest_compatibility_scan.py`; inspect the 96 `not_implemented_or_unverified` quests grouped by unsupported server type.
3. For each new evidence-backed type, add an entry to `quest_support_matrix.json`, implement a shared evaluator (not per-quest), add isolated clone/protocol test, then rerun deployed tests.
4. Keep `docs/reports/` regenerated after any data extraction; rebuild map teams with `tools/capture/gen_map_teams.py` and battle rows with the exact-row extractor only.
5. Real-client QA route: log in tester5 at the saved Crime combat step; confirm all three temporary characters appear, enemies spawn, combat starts, and victory returns to the quest; then continue Crime and report only new concrete blockers.

## 8. Batch 2 (after dd54af0)

- Added executable quest progression framework `tools/capture/quest_progression_framework.py`, with results in `docs/reports/quest-executable-results.json` / `.md`. Final run across 910 tasks: **581 passed**, 0 failed, **233 not_drivable** by the current action-report driver (map/scene, case-stage, affinity, timer, ownership, shop/letter, dungeon hooks listed per task), **96 not_eligible** because scanner reports unsupported server types. Passed means protocol-level simulation with isolated seeded accounts verified 10304 success, 10302 step/finish update, persisted finish and reconnect idempotence; it is not real-client verification.
- Fixed `tasks.rs action_step_index` to prefer the task step action list over stale `Action.step_id` metadata. Authored anomaly tasks `11132101` and `11223701` previously looked "late" on their final action and never finished; new Rust regression test added, framework now passes both.
- Implemented `server_target_type 54` with `p2=1,p3=1` using exact official evidence: recovered capture `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json` events 22134-22145 show case 3001 publish -> 70100 FINISH -> 70107 NEW step 70107002 action 7010700200 already progressed -> immediate step 70107003. `test_type54_task_wait.py` passes: unsatisfied reference is rejected 1202 and does not advance; completed task 70100 auto-advances 70107 to step index 1. p3=0 rows remain a barrier with documented evidence gap.
- Investigated remaining unsupported mechanisms (54 p3=0, 49, 50, 23, 27, 51, 33, 37, 43, 17 mode 2, case stage advance_type 4) and recorded sources/missing evidence in `tools/capture/quest_support_matrix.json`, `docs/reports/quest-compatibility-report.md`, and `docs/QUEST-SYSTEM-CONTINUATION-AND-QA-PLAN.md`.
- Rust: `cargo test -p tinsley-server` 114 passed, 0 failed. Deployment: CONFIG PASS, RESOURCE CHECK PASS, PRESTART PASS on 41000/40000/8080/18080.
- Continuation document includes consolidated official-recording request and single-session player QA plan; tester5 and prior checkpoints/evidence untouched.

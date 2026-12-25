# Progression integrity review — side tasks and business rewards

## Side-task root reconciliation

Evidence inspected:
- `data/tasks.json` (910 tasks, 5963 steps, 8705 actions; authored side tasks have `task_type` 2).
- Extracted `recon/tables_side/` side task lists (`p_taskslist_poiquest`, `dailytask`, `wanted`) and extracted `recon/tables_extra/p_taskaccepttable.data`, `p_taskacceptcond.data`, `p_taskacceptcondtype.data`.
- Recovered official first `10301` processing list at `t_ms=9469`: 240 processing tasks, 228 with `task_type=2`.
- Isolated tester4 clone (`itestt4clone`) in the scratch data copy only.

Findings:
- Authored root set computed from `data/tasks.json` (type 2, active, has steps, no predecessor in any authored `next` list): **69 tasks**.
- Tester4 clone active side tasks: **73**. The extra four (`99971`, `99972`, `99988`, `111002`) were already present in tester4's pre-overnight progress and are untouched by root reconciliation. All 69 computed roots are active; there were no roots missing and no non-root authored tasks added. `test_side_tasks.py` reported 75 active root side tasks on its fresh synthetic scenario because that scenario seeds additional accepted tasks.
- No active side root has an authored predecessor, and none is started by the side-task next-chain filter before its predecessor completes.
- `p_taskaccepttable` contains 57 rows, all `TaskType=1` main-story acceptances; it does not add side-task eligibility conditions. `p_taskacceptcond` has 73 condition rows keyed by condition id, not side-task ids. The local extraction does not include `p_taskslist_poiquest` under `recon/tables_extra` (the older `recon/tables_side` extraction was outside this checkout path when re-checked), so the 228 official initial type-2 ids could not be reproduced one-for-one; those official rows use ids such as `25200604` that are absent from the local 910-task extraction (older client table layer). Root reconciliation is therefore limited to authored local rows and does not invent any new task ids.
- Conclusion: activation is limited to authored root rows and is idempotent. Future/prerequisite-locked tasks are not exposed by the root reconciliation. The official 228-versus-local-69 gap is a client-table revision gap, not an activation bug; re-extracting the 1.0.1.21 task tables is required for exact initial-set parity.

Reward transaction and persistence checks:
- Side completion uses the shared `finalize_finished_tasks` reward path; `9007` grants its authored drop `500001` team EXP +20 and emits `10117`; duplicate action reports do not double-grant (`test_side_tasks.py`).
- `10304` action update and deferred award frames are flushed in the same reply burst on the side branch.
- Case 3001 task ids in `data/case_catalog.json` are `70107/70113/70118/70123/70125` in the 701 family; `70118/70123/70125` are absent from the catalog entry though observed starting officially at publish. `start_case_tasks` expands only when all catalog task ids share one three-digit family prefix, starting authored 701xx tasks and sorting/deduplicating. This is documented as an assumption; excess visible 701xx tasks should be checked in client.
- Persistence is atomic via `State::save` at each accepted action; reconnect tests pass.

## Business rewards 22600/22601

Evidence inspected:
- `recon/project_extract/.../cs/cs_reward.proto` (`EnmRewardBusinessType.DUNGEONS=1`, request `method` 1, `id` 2 with `business_type`/`business_param`, response `result` 1, `method` 2, `id` 3, `items` 4, `extra_items` 5).
- Official decoded pairs: `203061` and `204051` (3 pairs).
- `data/progression.json` `repeatable_dungeons` rows `203061` (`reward_drop [331601]`) and `204051` (`reward_drop [337051]`).
- `data/drops.json`: `331601` show `[770004=150, 1=1600]`, `337051` show `[770004=150, 1=500]`; neither contains the observed equipment/extra item.
- Local table layer `BaseSpecial-1.0.0.17` has no `business` reward table (`pakchunk1-BaseTable` list searched); no business table exists in `data/gameplay.json`.

Implemented:
- `progression_net::business_reward`: validates `business_type=1` dungeon id, requires an unclaimed dungeon finish (`dungeon.finish_counts > dungeon.rewards_claimed`), grants authored drop fixed+show items, appends evidence-only supplemental items from `data/business_rewards.json` for observed params, consumes one claim, persists `dungeon.rewards_claimed`.
- `method=1` returns and grants the same item list as `extra_items` in addition to `items`, matching the observed multi-claim envelope shape.
- `data/business_rewards.json` records provenance (official 22601 response) and supplies only the observed extras missing from the older local drop table: `203061` `11406001 x17`; `204051` equipment `71201032 x1`, `71201163 x2`, `71201162 x1`, `71202162 x1`, `71202031 x1`.
- Remaining evidence gap: a live 1.0.1.21 reward table could not be extracted, so extra items are evidence-pinned to these two observed dungeon ids rather than generically derived. Claim error result codes are inferred (official only observed success).

## Side-task and case notes
- Official initial type2 count mismatch remains a table-revision gap.
- Case 3001 family expansion assumption remains for client verification.
- Tester4 protected files were not modified; tester4 clone login left team level/exp and existing task progress unchanged.


## Correction after worker evidence review (2026-12-26)

The earlier conclusion that activating all authored roots was legitimate was incorrect. DeepSeek worker review of the full timeline established:
- Official initial `10301` at `t_ms=9469` has 240 processing tasks (12 main, 228 type 2) and 31 finished tasks. All 228 active type-2 tasks are exactly `next` successors of finished tasks; none of the 69 authored roots is in the initial snapshot. Roots were never observed starting in `10302/10303/10304/10315` frames during the session.
- `p_taskaccepttable` has only type-1 main tasks; `p_taskacceptcond` never references POI roots; no type-15 action targets a root. Authored POI roots have no observed accept trigger.
- Therefore `ensure_root_side_tasks` was wrong to auto-start all roots. It now reconciles only `next` successors of finished tasks (`main.finished` and persisted `completed_tasks`); existing type-15-started and existing `side_tasks` are preserved. It never auto-starts roots. This matches the official successor-closure model and is idempotent on reconnect.

Also corrected:
- `test_side_tasks.py` now verifies successor closure (seed finished 9006 -> 25 activated successors including main-successor union; no root 9007), successor wave after finishing 11241124, reward +20 EXP on successor 11241201, and exact case 3001 publish list.
- Case 3001 family expansion over-started ~26 unobserved 701xx tasks. `start_case_tasks` now uses `data/case_publish_tasks.json`, evidence-pinned to official publish NEW frames: `[70107, 70113, 70118, 70123, 70125]` (70113 was NEW via type-15 before publish; included for parity). Other cases fall back to `case_catalog.json` `task_ids` without family expansion.
- Business reward table `p_businessrewardtable` remains unavailable/0-byte in the local extraction; the implemented authored mapping plus evidence-pinned `data/business_rewards.json` extras remains the supported approach.
- Natural tester4 reputation requires successor-closure activation, side reward finalisation and business rewards; direct EXP patching remains prohibited. The earlier statement that roots were safe is superseded by this correction.


## Tester4 clone verification after successor-closure fix (2026-12-26 continuation)

Fresh isolated clone created from `data/checkpoints/tester4_pre_overnight_20261225` in the scratch data copy only; protected tester4 files untouched.

Original / after correct-reconciliation login:
- Reputation: team level 13, team exp 530 (unchanged).
- Main task: 41012, step index 6, step 41012006, progress `[[4101200600, 1]]`, finished list includes `[10001, 11001, 11002, 11003, 41005, 41012]` with task_type 1.
- Completed task ledger: `[91001, 91003, 41014]` (unchanged).
- Active side tasks before and after: `['111002', '99971', '99972', '99988']` (4); newly activated legitimate successors: none; roots activated: none.
- The four existing side tasks are pre-existing dev/utility tasks, not authored EXP-yielding POI roots; 99988 has a server wait `team_level >= 16`, and 99971/99972/111002 use test-style client params. No new EXP path was fabricated.
- Submitting the current main action `4101200600` through the normal 10303 path on an isolated clone returned 10304 result 1203 and did not advance; this suggests tester4's main state is already recorded as finished in its finished list while still persisted at step 6. The blocker is now documented as an existing checkpoint state anomaly, not caused by root reconciliation.
- Remaining blocker: tester4 has no currently active authored EXP-yielding side task under the correct successor-closure model; reaching the `99988` team-level-16 wait requires EXP from sources such as main story tasks or business rewards, which cannot be forced. Do not inject EXP or complete quests artificially.

# Predicate local triage (standalone note)

Date: 2026-12-27. Baseline: `d364368` on `feature/official-gameplay-systems`.
Scope: local, plaintext repository evidence only (`data/tasks.json`,
`data/case_catalog.json`, `data/gameplay.json`, `tools/capture/quest_support_matrix.json`,
`recon/scripts_src`, existing captured timelines). No official network, no fresh
protected extraction, no crypto/auth bypass, no server changes, no commits.
Only this file is added by this triage; unrelated working-tree edits
(`crates/tinsley-server/src/systems_gacha.rs`,
`docs/QUEST-IMPLEMENTATION-CHECKLIST.md`,
`tools/capture/test_revelation_lifecycle.py`) are not part of it.

## Bottom line

Four concrete predicate blockers remain. All are evidence gaps, not implementation
tasks: do not replace any of them with a guessed predicate or count a seeded stage
as proof.

| Predicate | Disposition | Exact evidence still needed |
|---|---|---|
| Case 1006 `advance_type=4`, stages 1006104-1006108 | Blocked. All five stages carry only Auto-put clues, but no value-4 symbol/rule exists locally and it must not be equated with Auto. | Official capture of a 1006104-1006108 stage transition (especially 1006108 / action 1102801300), or a recovered client/server rule for StageAdvanceType 4. |
| Type 17 mode 2 on task 81607 (`8160700200`, `2018205#2018206`) | Blocked. Both clues are already granted before the wait; ownership alone cannot explain mode 2. | Official Evidence Board capture showing `deduced` vs `on_slot`+`deduced`, or client Lua proof for mode 2; plus group semantics evidence (`#` and multi-action steps). |
| Types 47/48 character-story vehicle buffs 160001#160002 | Blocked. All 12 tasks use the identical vehicle buff pair; apply/check/remove/expiry semantics are unobserved. | One official character-story capture (e.g. 11233701) showing the triggering action, buff apply/remove frames, and 10302 for the 47/48 waits. |
| Type 54 p3=0 | Disposition already precise in docs: p3=1 implemented; p3=0 stays an explicit 1202 pending barrier. Unresolved semantic divergence remains (what task state p3=0 checks). | One official decoded capture of a p3=0 action evaluating, with the referenced task's state (e.g. 8060800801 -> 80602, or 8070200101 -> 80713). |

## 1. Case 1006 `advance_type=4` (stages 1006104-1006108)

`data/case_catalog.json` has five server stages with `advance_type=4` and no
`advance_type_name`; the catalog gap is recorded as
`unknown_stage_advance_type: {"4": 5}`. `data/case_catalog.json.sources` is the
recovered `P_CaseStageTable`; `CaseStageAdvanceType` in
`recon/scripts_src/DataEnumTypeConfig.lua` defines only `Auto=1, Task=2,
Publish=3`. No Lua branch or table row was found that names or handles value 4.

| Stage | advance_type | Clue IDs (all `put_type=2 Auto`) | Grant actions | Next |
|---|---:|---|---|---|
| 1006104 | 4 | 1006204 | 1102800501 | 1006105 |
| 1006105 | 4 | 1006205 | 1102301300 | 1006106 |
| 1006106 | 4 | 1006206, 1006207 | 1102507600, 1102301800 | 1006107 |
| 1006107 | 4 | 1006208, 1006209, 1006210 | 1102507700, 1102505501, 1102507600 | 1006108 |
| 1006108 | 4 | 1006211, 1006212 | 1102800501, 1102301800 | none |

- The only structural commonality is that every clue in these stages has
  `put_type_name=Auto`. `put_type` is `CaseCluePutType` (clue placement), not
  `CaseStageAdvanceType`; equating `advance_type=4` with `Auto` because the clues
  are Auto-put is an unproven inference.
- Adjacent client code handles only the recovered values: `s_BW_C_Case.lua:772`
  treats a stage as fake-data-finished only when every clue has `ClueState==2`
  and `Deduced` **and** `StageAdvanceType == Auto`; `s_BW_C_CaseFakeData.lua:254,278`,
  `lt_BW_C_Case.lua:38-45` and `g_GMSystem.lua:13634` also branch only on
  Auto/Task/Publish. None recognizes 4.
- Task 11028 step 11028013 action `1102801300` is server type 18
  (`server_param1=1006108`, map 222). In the same task, step 11028005 action
  `1102800501` grants clues `1006204#1006211` via type 8, and step 11028012
  action `1102801200` (type 34) completes stage 10061030. The current framework
  passes 11028 by seeding finished stage 1006108; that is fixture assistance,
  not natural evidence for the stage transition.
- Required evidence: one official capture during *Cinderellas Case* showing
  `10709 SC_Case_Update_Ntf` / `finished_phase` progressing through
  1006104-1006108 and the `10302`/`10304` completion for `1102801300`, or a
  recovered client/server definition that names StageAdvanceType 4.

## 2. Type 17 mode 2 on 81607

Task 81607 step `81607002` contains the single necessary server wait:
`8160700200`, `server_target_type=17`, `server_param1=2018205#2018206`,
`server_param2=2`, `server_param3=""`, map 100, case 2018.

- Clues `2018205` and `2018206` are both `put_type=1 Manual`, with
  `condition_action_ids=["8160700200"]` and `required_by_stage_ids` of 20181041
  and 20181031 respectively.
- Both clues are granted **before** step 81607002 in the authored task order:
  2018205 by `8160702100` (step 81607021) and also by `8160600600` (task 81606
  step 81606006); 2018206 by `8160702700` (step 81607027) and also by
  `8161000400`. Thus an ordinary "clue ownership" predicate is already true at
  the mode-2 step and cannot distinguish mode 2 from mode 0.
- Current server behavior (`cases.rs clues_owned_for_wait`) handles mode 0/empty
  as ownership and leaves mode 2 pending with 1202; matrix type 17
  `parameter_modes["2"]` is `insufficient_evidence`.
- Adjacent local code is suggestive but not dispositive:
  `s_BW_C_Case.lua:770-772` (`_IsCaseStageFinishedFakeDataOnly`) requires each
  stage clue to have `ClueState==2` and `Deduced`, but that is a client
  fake-data stage helper, not the server wait predicate for mode 2.
- Open questions requiring named evidence: whether mode 2 checks (a) each listed
  clue is `deduced`, (b) each clue is on the board (`on_slot`) **and** deduced,
  (c) any/group association or conclusion state; and how a `#`-joined group is
  combined. Group semantics can be probed against 80431 step 80431008, which has
  two necessary mode-2 actions in one step (`2013201#2013202` and
  `2013204#2013205#2013206`), whereas 81607 has one two-clue group; five further
  mode-2 rows are optional (`8070101805`, `8081401908`, `8120100906`,
  `8140100603`, `8150100709`).
- Required evidence: an official Evidence Board capture that completes
  `8160700200` (and ideally `8043100800`/`8043100801` for grouping), showing the
  `ClueStatus` fields (`clue_id`, `on_slot`, `node_id`, `gain_time`, `deduced`)
  before and after the 10302 update, or recovered client Lua implementing mode 2.

## 3. Types 47/48 character-story vehicle buffs

All 12 character-story tasks carry both waits with the identical parameters:
`server_target_type=47` in step 2 and `48` in step 4, `server_param1=160001#160002`,
`server_param2=""`, `server_param3=""`. Tasks: 11113701, 11123701, 11133701,
11143701, 11213701, 11223702, 11233701, 11243701, 11253701, 11263701, 11413701,
11423701.

- Step template (example 11233701): `1123370100` target 49; `0101` target 49;
  `0102` target 55 + `112337010201` server 47; `0105` target 66; `0103` target 33;
  `0104` `112337010400` server 48. 47 follows client target 55; 48 follows 33.
- Both buff IDs live in `P_OutsideBuffTable` (`data/gameplay.json`) with
  `TargetType=8` = `BuffTargetType.Vehicle` in
  `recon/scripts_src/DataEnumTypeConfig.lua`:
  - `160001`: `EffectType=1` (Time), `EffectModuleType=[1]`, `DurationTime=1`,
    `DurationBattle=18446744073709551615`, `RefreshOnReuse=true`,
    `TempAttributeType1=StaminaRecoverSpeed_ADD` = 1000000 and
    `TempAttributeType2=FlyStaminaRecoverSpeed_ADD` = 1000000.
  - `160002`: `EffectType=1` (Time), `EffectModuleType=[1]`, `DurationTime=9999`,
    `DurationBattle=18446744073709551615`, `RefreshOnReuse=true`,
    `TempAttributeType1=StaminaCostModifier_MUL` = 2000.
- Client-side vehicle buff code exists (`s_CSM_V_VehicleBuff.lua`,
  `s_CSM_RM_VehicleManager.lua`) and applies/cancels outside buffs on the
  equipped vehicle, confirming the vehicle target; it does not show the server
  wait predicate or any captured 47/48 protocol exchange.
- Open questions: does 47 apply both buffs, check both are active, or enter a
  vehicle/stamina state; does 48 remove them, require removal, or observe
  expiry; whether `DurationTime`/`RefreshOnReuse`/battle expiry is enforced
  server-side; what client action at target 55/66/33 normally triggers the buff.
  No official capture contains a 47 or 48 action.
- Required evidence: one complete official character-story step (e.g. 11233701)
  showing the player/vehicle action, the buff state change/removal (or outside
  buff update frames), and `10302`/`10304` for `112337010201` and
  `112337010400`.

## 4. Type 54 p3=0: disposition already documented; semantic divergence open

The precise disposition is already in the repository; nothing new was invented
here and there is no disagreement between current sources:

- `tools/capture/quest_support_matrix.json` type 54 `parameter_modes`:
  `p3=1` is `implemented_auto_tested` ("referenced task completed; official
  capture 1798202407"); `p3=0` is `insufficient_evidence` ("unresolved
  task-state variant").
- `docs/reports/quest-compatibility-report.md`: 86 actions / 32 quests; p2=1,p3=1
  rows complete when `p1` is in `completed_tasks`; p3=0 rows remain a 1202
  pending barrier; p3=0 condition unresolved. (The report table itself predates
  later matrix edits for types 41/50; the type 54 disposition is still current.)
- `docs/QUEST-EVIDENCE-BLOCKER-REPORT.md` section 1A and
  `docs/EVIDENCE-BLOCKER-REGISTRY.md` P0: `p3=0` blocks 17 direct + 30 indirect
  quests; exact meaning unknown (not started, started/accepted, failed, or
  optional-ignored); whether `p2=1` is a state value or count is also unknown;
  official capture of a p3=0 action clearing or remaining pending is required.
- `docs/QUEST-SYSTEM-CONTINUATION-AND-QA-PLAN.md`: asks for one official decoded
  `10302` for a p3=0 action showing the target task state.
- Verified from `data/tasks.json`: 86 type-54 actions = 32 `p3=1` (28 quests) +
  54 `p3=0` (17 quests). All 54 p3=0 actions are `necessary=true`; 11 steps mix
  p3=1 and p3=0 conditions and 16 steps are p3=0-only.

Unresolved divergence that still needs named evidence: the competing p3=0
hypotheses above (and p2 semantics). The resolving artifact must name the
referenced task state at the moment the wait clears (or stays pending). Useful
named targets: `8060800801` (p1=80602), `8060800802` (p1=80613),
`8060800803` (p1=80611), `8060800804` (p1=80612) in the mixed step `80608008`,
or `8070200101` (p1=80713). A capture of a mixed step should also show whether
the p3=1 and p3=0 conditions are conjunctive.

Stale statements to ignore for type 54: `docs/UNSUPPORTED-TYPES-PRIORITY.md`
(snapshot `ff1496f`) row 9 still lists type 54 official capture as "None" and
does not split p3; that predates capture 1798202407 and the p3=1 implementation.
`docs/QUEST-EVIDENCE-BLOCKER-REPORT.md` section 1B's sentence that the framework
"currently skips all type54 quests" is also superseded by the granular
parameter-mode scanner and p3=1 seeding/auto-skip recorded in
`docs/QUEST-SYSTEM-AUDIT-AND-IMPLEMENTATION-PROGRESS.md`; p3=0 stays an
explicit barrier.

## 5. Corrections to misleading stale checklist evidence

`docs/QUEST-IMPLEMENTATION-CHECKLIST.md` is historical narrative, not current
per-item status. Its top resume checkpoint itself says historical entries are
not current status overrides. Do not use the following as current predicate
evidence:

| Stale checklist/report claim | Current disposition to use instead |
|---|---|
| `Checkpoint: 17f1373` (line 3) | Not current. HEAD is `d364368`; later integrations and resume entries exist in the file. |
| Item 4 "Phase 2 local predicate research - NOT STARTED" | Blanket "not started" is false. Since then: type 17 mode 0 implemented; type 41 (including p2=0 single-option) and type 50 read waits implemented in `451fb1c` / matrix; type 54 p3=1 implemented; type 42/53 chain tested in `772ec2a`; type17 mode2, case1006 advance_type4, 47/48, type54 p3=0 remain blocked as above. |
| "Remaining: 48 not_drivable (... type41 p2=0 ... type53 41012 driver ...), 62 not eligible" and the 800/48/62/0 sweep | Tied to `tested_commit 16b55b2` (`docs/reports/quest-executable-results.json`, generated 2026-12-26T17:06:20Z), predating `451fb1c`, `772ec2a`, `d364368`. The old report still lists 111001/111002 as blocked on type41 p2=0 and 41012 as needing a type53 driver; the matrix now marks type41 p2=0 and type50 implemented, and `test_type53_natural.py` exists (explicitly fixture-assisted: it seeds start cursor, side tasks 91001/91003 and stage 1002103, so it is not natural-driver completion). Do not quote old totals as current; rerun the sweep for current counts. |
| `docs/reports/quest-compatibility-report.md` rows for type 41 p2=0 and type 50 | Report file was last committed at `222f807`; matrix was updated later by `451fb1c`. Matrix says type 41 p2=0 (`11100100101`, single option 46001) and type 50 (letter read) are `implemented_auto_tested`. Regenerate the report rather than following its stale rows. |

Other checklist status lines are likewise historical rather than current:
item 2 (case34 sequential endings) is superseded by the later closure marking it
EVIDENCE BLOCKED on `CS_Case_Back` 10710/10711 rollback semantics; item 5
(battle candidate promotion) is no longer "NOT STARTED" after 12 rows were
promoted (41 total, 5 still missing). The checklist itself is not edited by this
triage because only this note is owned.

Other item-4 types not re-triaged here remain as the matrix records them:
type 49, 27, 51, 23, 33, 37 and 43 are `insufficient_evidence`; this note only
refines the four blockers above and corrects the stale status claims.

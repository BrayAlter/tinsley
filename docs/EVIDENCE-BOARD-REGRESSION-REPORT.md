# Evidence Board objective regression on build e704ab6

## Evidence
- Preserved `recordings/backups/qa/tester5_build_e704ab6_evidenceboard_20261226/` (44 files, manifest): tester5 state, server log, `mitm-1798287561-1.log`, client log.
- Recording: active task 11004 "Crime", side-task cursor `step_idx=11` (step `11004012`, action `1100401200`), `server_target_type=18`, `server_param1=1003101` (case 1003 stage 1003101).
- Preceding accepted actions: `1100400900` (type 7, param 1003, unlock case 1003) at t=69077 and `1100401000` (type 8, param 1003201, grant clue) at t=69178; server returned acceptance 10304 + 10302 for both, but sent no 10704 case receive, no 10705 new clue, and persisted `unlocked_cases=[1001,1002]` without case 1003 or clue 1003201.
- Client opened the Evidence Board (ClueBoardNew) at 12:20:52; server received no new case command because it never sent case 1003/clue 1003201. Stage 1003101 never completed, so wait action 1100401200 stayed pending.

## Root cause
The shared `evaluate_case_action` mutation path (types 7/8/17/18/34/35/36) existed only in the main-task 10303 branch. Parallel/side tasks such as 11004 accepted these actions in the side branch without applying their case effects, emitting case notifications, or saving case state.

## Fix
- Applied `evaluate_case_action` in the parallel/side task action branch before step advancement, with the same 1202 pending-barrier rejection and case frames inserted before the task 10304/10302 reply.
- Emits 10704 case receive / 10705 new clue / 10709 case update and saves case state in the same transaction.
- Added idempotent login recovery for case mutating side actions (types 7, 8, 34) that were previously accepted without effect. This repaired tester5's already-earned case 1003/unlock and clue 1003201 without completing the objective or force-advancing task 11004.
- Existing 10702 clue-put handler re-evaluates main and side waits in the same burst, so placing/deducing clue 1003201 finishes stage 1003101 and advances step 11004012 to 11004013.

## Reusable coverage
All parallel/side tasks using authored case actions are covered: case unlock (7), clue grant (8), clue wait (17), stage wait (18), task stage completion (34), hide (35), stage gate (36), including later 11004 type-18/17 waits and any other side task case objective. Main task branch behavior unchanged.

## Verification
- New `tools/capture/test_side_case_actions.py` PASS: side task 11004 action 1100400900 unlocks case 1003 with 10704/10709; 1100401000 grants 1003201; clue put finishes stage 1003101; objective advances to 11004013 in same burst.
- Clone validation of tester5 state: login recovered case 1003 + clue 1003201; clue put advanced step 11 -> 12 and emitted 10302 11004013.
- Live tester5 normal login applied the same idempotent recovery: unlocked_cases [1001,1002,1003], clue 1003201 owned, step_idx still 11 (objective pending). Checkpoint `tester5_post_evidenceboard_case_reconcile_20261226`.
- Deployed tests PASS: `test_side_case_actions`, `test_evidence_board`, `test_vehicle_data_wire`, `test_talent_unlock`, `test_live_rep_gate`; cargo 112 passed; CONFIG/RESOURCE/PRESTART PASS.
- Live client retest is required; automated tests do not replace real-client verification.

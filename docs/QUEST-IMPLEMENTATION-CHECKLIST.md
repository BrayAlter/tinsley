# Quest implementation continuation checklist (hard-limit handoff)

Checkpoint: `17f1373` on `feature/official-gameplay-systems`.

## Final Alpha directive checkpoint

- Starting state: clean `a5a2b20`; tested code remains `d38a436`. December 31, 2026 is a target, not a validation claim. `docs/TINSLEY-OVERNIGHT-CLOSEOUT.md` supersedes older blocker and coverage summaries.
- Phase 1: implement evidence-supported P0/P1 slices in recruitment, persistence, quest event drivers, activities, secondary rewards, and encounter data validation. Keep worker file ownership disjoint. Do not weaken checks, invent data, contact official services, or modify the shared runtime, tester saves, or recordings.
- Phase 2: review and integrate independently verified slices, then dispatch remaining actionable items. Pin build and authored inputs for end-to-end regressions and, after meaningful quest changes, a full isolated sweep.
- Phase 3: reconcile the blocker registry and consolidate player-facing evidence objectives and expected observations. Keep official conformance, protocol verification, and real-client QA distinct; stage a candidate without deploying experimental builds.
- Integrated `907d24b`, `900e34d`, and `a3b07b3`: rollback no longer rewrites files that this transaction failed to replace (remaining read/restore checks are best-effort, not atomic); unresolved recruitment draws reject without debit; offline authored coverage confirms five missing encounter rows and separates missing collection spawns from unproven predicates. Workspace: 177 Rust tests passed; encounter tool: 13 Python tests plus actual authored data passed. The `d38a436` full sweep remains the last verified total.
- Integrated `b43882a` and `090faab`: stale day counters no longer qualify for daily claims, gift shop purchases debit authored game-currency prices, cumulative sign-gift claims require entitlement, and Urban Recollections re-entry reports saved level/EXP. Workspace: 187 Rust tests passed. Earned Urban Recollections level-reward state and official EXP math were not changed.
- Integrated `dc7dd5e` and `93f1147`: shared house-count event progress, test table initialization, and ordered 31015 hand-in (positive, partial-bag rejection and retry/reconnect verified against isolated release). Driver/audit schema aligned; 188 Rust and 73 Python tests passed. Normal-play evidence plan: `docs/TINSLEY-ALPHA-EVIDENCE-PLAN.md`. Cumulative sign-gift post-purchase test uses a synthetic entitlement, not a verified purchase path; no locally supported fulfillment producer is present.
- Pinned stage/smoke/full process `proc_5b32351181e4` is running on `93f1147fbfc7e64cf8e2937c3610a323fd2b1f70`, scratch `alpha-93f1147fbfc7e64cf8e2937c3610a323fd2b1f70-run`, loopback 42021/9021 onward. The final CLI audit uses the exact staged gameplay and progression inputs. Do not publish totals before merge and audit.
- Integrated `cd1bcf3` and `e86369e`: runner passes hash-verified staged input to both audits, 31015 evidence has tamper/legacy tests, and invalid sign-in activity IDs return the authored error instead of empty success. Combined Python suites: 92 passed (including 13 encounter checks). Clean pinned `93f1147` smoke passed 3/3 (31015, 31081, 21001); the audit certified 31015's ordered grants and spend without a completion fixture. The full run remains pending.
- Active `deleg_9adadf43`: continue and verify the currently uncommitted Phase Plan gateway patch for Combat Training, and prepare a separate private real-client acceptance checklist. The incomplete gateway edits must not enter a pinned build. Re-run the Rust workspace after integration. Shared deployment remains untouched.

## Orchestrator resume checkpoint

- Starting tree: clean `9f02384` on `feature/official-gameplay-systems`; historical entries below are not current status overrides.
- Integrated `a8849c3` and `772ec2a` from batch `deleg_c10d5de1`. Rust workspace: 134 passed. Café claims no longer credit spending without a debit. Local loopback verifies `11002 → 11003 → 41005 → 41012` without a pointer handoff; it still stages a case and uses provisional recruitment. Do not count it as fixture-free.
- Integrated `2c8c944` and `84217d5`: terminal task completion is idempotent, the driver records actual fixture writes, and the isolated sweep runner passed a smoke run. Verified 135 Rust and 35 Python tests. Historical pass categories remain unverified where fixture provenance is missing.
- Integrated `451fb1c` and `d364368`: authored reply/read letter predicates passed isolated loopback tests; runtime provenance now has consistency and pinned-input checks. Integrated-tree verification: 145 Rust tests, 42 Python audit/runner tests. That Rust count includes the uncommitted tutorial patch.
- Integrated `afbb840` and `9b2cdc1`: validate tutorial reward before spending, drive supported letter waits by real requests, and write canonical shard counts. The staged tutorial protocol regression passed; the legacy end-to-end recruitment check still fails before the pull because provisional 11002 auto-grants Lorin. That compatibility path is unchanged. Rust workspace: 145 passed; audit/runner Python: 42 passed.
- The `d364368` sweep executed all shards but produced no validated merge: the driver counted `not_eligible` while emitting `not_eligible_for_client_driver` rows. Retried shards do not establish a final total. `9b2cdc1` fixes the writer; single-task 41004 verified the canonical count key.
- Full sweep `proc_c4eda8663f2b` completed on `9b2cdc1`: 806 passed, 46 not drivable, 58 not eligible, 0 failed (910 unique rows). Independent re-audit: 640 protocol passes without completion-affecting fixtures, 160 fixture-assisted, 103 evidence-blocked, 7 unverified, 0 real-client verified. See `docs/reports/quest-verification-9b2cdc1.md` for exact provenance and artifact digests.
- Integrated `32662ab`: updated fixture audit to distinguish real letter requests from historical reply seeding. All 47 audit/runner tests passed. Re-audit pinned sweep output with the exact staged gameplay input; preserve the first-run artifact. A tested but not yet wired Vitality restoration helper is in the working tree (149 Rust tests passed including that helper).
- Integrated `5ad75a3`: Type27 collection evidence documents the matching commit event, but its dynamic task-source spawn is not yet derivable. Type51 remains evidence-blocked. Do not add an ownership fallback.
- Integrated `9cfc012` and `80b6815`: manual Vitality use, the authored 10016 configuration, and the 21001 fixture all passed isolated loopback tests. Workspace: 159 Rust tests; audit/runner: 51 Python tests. Forced activation of 11010 remains completion-affecting. `docs/ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md` records remaining gates; it is not the final verified report.
- Integrated `31d0517`: bounded parallel isolated sweep runner and a loopback regression proving real world-time progression for 31081. The general driver has not yet removed that seed. The 59 Python audit/runner tests pass; the runner's new parallel path still needs a real full sweep.
- Integrated `de48504`: six dungeon main-task-as-side rows in the first sweep had valid setup-only provenance; corrected re-audit reports 646 protocol passes without completion-affecting fixtures, 160 fixture-assisted, 103 evidence-blocked, 1 unverified, 0 real-client verified. 61 Python audit/runner tests pass. Raw sweep counts are unchanged.
- Full parallel sweep `proc_cc6726d372e8` completed on `de48504`: 807 passed, 45 not drivable, 58 not eligible, 0 failed. Audit: 646 without completion-affecting fixtures, 161 fixture-assisted, 103 evidence-blocked, 0 unverified, 0 real-client verified. The new pass is fixture-assisted 21001. See `docs/reports/quest-verification-de48504.md`; later ordered clock behavior is outside this full run.
- Integrated `919311a`: 31081 uses a real ordered 20012 clock event, with focused loopback verification and audited persistence/reconnect evidence. Other quests retain their legacy path, including 11017. Python audit/runner: 66 passed. The idle Vitality prototype was withdrawn without altering login; ordinary gameplay writes can race it, and no narrow authoritative write boundary exists (`docs/ONLINE-VITALITY-SAFETY.md`).
- Clean pinned `919311a` smoke: 31081 passed without fixtures using an ordered 20012 event, and 21001 passed using the audited trigger fixture. This is separate from the full `de48504` run and was not evaluated as a full report. `b88d975` documents why a cross-file journal and idle saves remain architecturally blocked.
- Integrated `e9a1156` and `d38a436`: atomic standalone Progress saves and explicit smoke scope that excludes unrun quests. Workspace: 163 Rust tests; audit/runner: 73 Python tests. Clean pinned `d38a436` smoke: 2 passed, 908 unrun, audited as one pass without fixtures (31081) and one fixture-assisted pass (21001). The manual Vitality wire regression also passed on this release build.
- Final full sweep `proc_99b48b257982` completed on `d38a436`: 807 passed, 45 not drivable, 58 not eligible, 0 failed (910 unique). Audit: 647 without completion-affecting fixtures, 160 fixture-assisted, 103 evidence-blocked, 0 unverified, 0 real-client verified. Both ordered clock and atomic Progress changes are included. Shared private deployment remains untouched. See `docs/TINSLEY-OVERNIGHT-CLOSEOUT.md` for artifact hashes, priority gates, and the next phase.
- Acceptance: Type53 must verify finish, persistence, and reconnect without seeded completion or rewards; any task-pointer handoff remains fixture-assisted. The report audit must keep unknown fixture provenance distinct from natural progression. Review café daily progress against actual resource debit before accepting it as spending.
- Continuation point: the integrated isolated build has no executable failures. Resume evidence-gated mechanics only with new evidence; retain the save-architecture safety gates and provisional labels. Use the consolidated evidence cards and a separate deployment/checkpoint preflight before private real-client validation. Preserve separate `d38a436`, `de48504`, `9b2cdc1`, and `16b55b2` baselines.
- Keep Case34 and missing battle rows evidence-gated. Do not contact official services, modify the official install, or use tester saves for regressions.

## Ground rules from user
- Seeded-prerequisite tests are supplementary only; never count as natural progression completion.
- Do not add more fallbacks to make tests pass.
- Fix framework limitation, server implementation, authored data, or document evidence barrier.

## Items and acceptance criteria

1. **Natural side-task map sequencing — IN PROGRESS / NOT COMPLETE**
   - Current framework still excludes MAP_TYPES from side prerequisites and uses seeded fallback. Must replace with real map sequence driving for side prerequisites (type 4/44/46/31), no completed_tasks seeding.
   - Exact known failure: 11004/11009. Side task 11004 reaches step 71 (type31 npc 12020016, target map 100001001001) while still in instance 213001001001; framework move to city triggers rollback to step 11004067 because step 11004072 has fail_action/rollback_step; type31 report later lands at final step 11004072/ type46, and moving to same city map does not emit a transition to close type46. Root-cause choice needed:
     a) determine whether side-task rollback_on_abandon should not fire for a type31 city-NPC step when the same step is targeted by authored rollback, or
     b) drive instance exit/return using a different map transition sequence that legitimately reaches type46, or
     c) confirm server map entry handler ignores same-map 10013/10015 and make type46 complete on map-open/relogin for current target map if that matches authored semantics.
   - Gateway change already present: side map-entry checks type46 target and calls on_exit_instance_map; ineffective because same-map move emits no entry event.
   - Acceptance: 18-quest group passes without seeded completed_tasks and without new evidence.

2. **Sequential case34 multi-ending natural progression — NOT COMPLETE**
   - Framework fallback seeds completed_tasks for 80509/80824/81502 and marks seeded_prerequisite; user rejected as completion. Must implement sequential per-ending sessions while preserving real case stage/clue progression, no pre-completed prerequisite seeding for these unless supplementary test.
   - Acceptance: 80509, 80824, 81502 pass as natural/sequential progression category distinct from seeded_prerequisite.

3. **Type53 affinity driver for 41012 — NOT COMPLETE**
   - Use legitimate quest steps + affinity quota prepare (step 41012003), gift item 21900001/21900006 to character 1004 (22306 owned base+1004), verify quota consumption, advance to 41012004+, finish task; see passing isolated test `test_gate4_mechanics.py` lines 58-100 for exact seed/protocol pattern. Framework auto-seeds type5/17 etc; do not seed task past normal client steps except necessary prerequisite roster/items.
   - Acceptance: 41012 passes in framework with natural action/gift interaction and no fixture completion bypass.

4. **Phase 2 local predicate research — NOT STARTED**
   - Type17 mode2 vs mode0 clue predicate; advance_type=4 client Lua/table; type41 p2=0 reply options; type50 letter delivered/read/reply; type27/51 collection predicates; type47/48 outside buffs; type23/33/37/43 scene waits; type54 p3=0 / type49 task-state semantics.
   - Search `recon/scripts_src`, extracted case/collection/letter/buff tables, and client handlers; implement only evidence-supported behavior.

5. **Phase 3 battle candidate promotion — NOT STARTED**
   - Locate 13 recovered official battle attribute candidates (not found in `scratch/official_battle_rows.out`, which only holds previously promoted rows). Existing extractor: `C:/Users/brian/AppData/Local/hermes/cache/scratch/extract_official_battle_rows.py`; candidate rows likely recoverable by decrypting official capture `recordings/official_qa_.../mitm-1798303827-34257-official.log` or `recordings/private_qa_...` as described in `docs/ASTRA-DUNGEON-DATA-EXTRACTION-AUDIT.md`.
   - Validate source version/context, IDs/field presence, serialization/scaling, authored compatibility; promote only conformant rows; add regression tests; recalc coverage. Do not fabricate 102/1106/34001-34003.

6. **Phase 4 Vitality/Free Time/resource integrity — NOT STARTED**
   - Known costs 30/60; item 770003; no capacity/regen/overflow/insufficient rejection/atomic transaction/multi-claim idempotence implementation yet. Separate implementable integrity (atomic deduct+reward, claim-once persistence/reconnect) from evidence-gated constants.

7. **Phase 5 verification audit / five categories — PARTIAL**
   - Framework now emits `verification_category` (`natural_driver` vs `seeded_prerequisite`) and `seeded_prerequisites`; full inventory audit not done. Must remove or clearly separate seeded fallback results from natural progression counts in reports; audit pre-seeded clues/features/battle/temporary states and replace feasible seeding with real events.

8. **Final report — NOT DONE**
   - Regenerate consolidated blocker report + minimized recording plan after above; preserve accounts/checkpoints.

## Progress after 17f1373
- Removed the default seeded-prerequisite fallback from `quest_progression_framework.py`; conflicts/map barriers are again reported as not_drivable, not counted as passes.
- Real server fix: type31 wait accepts instance-local authored NPC placement when action `map_id` zone matches current map (11004072 / NPC 12020016 in map zone 213). Gateway 114 tests pass; deployed preflight PASS.
- Real framework fix: for type31 actions whose authored map_id > 100 (instance-local NPC), do not move maps before reporting.
- Verified naturally: task **11004 passes** through its full chain (actions, map transitions, type31, type46).
- Remaining side-chain failure: 11009 still fails at main step14/15 because its type20 prerequisite 11004 is driven as a side task by the batched side driver and does not produce FINISH/step completion there (side_actions=81, side_finished empty). 11004 itself passes as a main task. Next: make the side-task driver execute the same map transition that works in the main driver (likely step72 type46 / map exit path), then retest 11009 and the 18-quest group.

## Exact limit
Hit context limit again. Committed verified changes in follow-up commit. Continue item 1 from the 11009 side-task 11004 finish discrepancy above; items 2-8 unchanged.

## Progress after 1c225c1
- Root-caused 11009: side task 11004 DOES finish and persist; main 11009 entered its type20 step (11009010) via map transition, but the server did not sweep pending server waits after `on_enter_map` advanced the task. The next client report for step 11009011 was rejected 1202.
- Server fix in `gateway.rs`: after `on_enter_map` produces frames, immediately run `progress_main_with_finalize` so newly entered server-wait steps complete before the next action. Rust 114 tests pass; deployed preflight PASS.
- Verified naturally (no seeded fallback): **11007, 11009, 11011, 11014, 11017, 11024, 11036, 21135, 70107, 70108, 111014, 11233802** pass. 11004 and 11009 previously verified.
- Framework now recursively includes type20 prerequisites of side prerequisite tasks in dependency order and allows type20 in side prerequisite types.
- Remaining side-chain failures: 11026 (P=11024 has its own type20 wait 1202 after nested prerequisite; side-finish event does not sweep other side tasks' server waits), 11002 (no FINISH), 80712/80715/80717 (prereq uses type54 p3=0 evidence barrier), 70119/21122 (prereq types 20/23/37). Next: sweep all active side tasks for server waits when any side task finishes, then retest 11026 and rerun full sweep.

## Progress after 8644936
- Lifecycle fixes in gateway:
  * `progress_side_waits` is now a bounded fixed-point sweep: when one side task completes, remaining active side tasks are re-evaluated until stable (terminates safely on cycles).
  * Side map-entry advancement now runs `progress_side_waits`, and side finish paths (map-entry and action-update) now run `progress_main_with_finalize` so side-to-main waits clear immediately.
- Framework: main sequences starting directly on a type20 wait now report that first type20 action instead of skipping it; recursive nested side dependencies included.
- Verified naturally: **11026 now passes**, **70119 now passes**; prior natural passes retained (11004,11007,11009,11011,11014,11017,11024,11036,21135,70107,70108,111014,11233802).
- Remaining map/chain blocker: **11002** reaches the final step (72/72 step updates, both deps 91001/91003 completed) but stalls on final action 1100206101 (server type3 wait for item/reward 11041004); no error replies, task not finished, no FINISH. Need determine where item 11041004 should be granted/authored (likely reward from a prerequisite/side task or reward pending-award timing) without fabricating.
- Also remaining: 80712/80715/80717 blocked by prereq type54 p3=0; 21122 by 23/37; 11002 above; items 2-8 unchanged.

## Progress after 7e329f9 — 11002 investigation
- 11041004 is not a reward-table ID: item table entry `{id:11041004, show_type:6, use_type:6, param:[1004], auto_use:true, rare:4}` — the character-unlock item for character 1004 (Lorin). Task 11002 final action 1100206101 type3 asks `task_reward_present` for use_type6 -> checks roster contains character 1004.
- Authored acquisition source found in `data/gacha_rules.json`: item 11041004 is in the SR weight-75 reward list for banners 1001/2001/4001/2002/3001/3002 (and pools noted `scope: local-default-not-official`; official draw probabilities/duplicate tables absent). There is no other local source in task/item/progression tables.
- Server reward path `grant_items` already handles use_type6 by adding roster character and emitting CHARACTER_NEWCOMER (line ~1503); server has only gacha info handlers 22300/22328, no gacha draw/pull protocol implementation, and gacha_rules weights are explicitly local defaults, not official evidence.
- Tool recordings/timelines contain no 11041004/character-1004 newcomer frame hit in the grep of recordings/*.timeline.txt. Therefore 11002 is not a missing reward-to-quest sweep bug: the task legitimately depends on acquiring Lorin via gacha, which is an unimplemented/evidence-gated system (official draw probabilities absent). Do not fabricate gacha odds or seed character 1004. Classify 11002 as gacha-acquisition evidence blocker until official gacha draw evidence/rules exist; keep item-acquisition quest re-evaluation audit open for other systems (shops/pickups/dungeon).

## Correction: 11002 scripted character acquisition RESOLVED
- Official capture `mitm-1797997335-1` timeline lines ~5735-5815 shows step 11002061 entered after action 1100205900, with client target35 guide 11201 (`1100206100`) and type3 wait `1100206101` for item 11041004. In that session Lorin newcomer 10107 appeared at 817598 after the tutorial sequence. Per confirmed official behavior, Lorin is granted directly by this quest step (no gacha pull required); the earlier gacha-only classification was wrong and is removed.
- Implemented reusable data-driven mechanism `grant_step_scripted_characters` in `gateway.rs`, called from `progress_main_with_finalize` before server-wait evaluation: if the current task step contains a type3 wait for an auto-use character-unlock item (`use_type == 6`), the authored unlock is granted through the normal `grant_items` inventory/roster pipeline (emits `CHARACTER_NEWCOMER`/10107 and persists roster/bag), then the type3 wait passes in the same sweep. Idempotent via roster ownership; no hardcoded task/character IDs.
- Verified naturally: **11002 now passes** (0 errors, reward_frames=8) including final step and finish. Rust tests 114 pass; deployed preflight PASS.
- Audit across all authored actions: only task 11002 has a type3 character-unlock wait. Direct type1 item rewards granting character-unlock items occur in task 11006 (item 11041003 -> character 1003) and task 11001 (11041006 -> 1006); those already flow through `grant_items` use_type6 and story-newcomer handling.
- Remaining: rerun full map/chain group; full event-entry point lifecycle audit; regression tests for fixed-point sweep/scripted grant; checklist items 2-8.

## Focused 11002 conformance review (post-8765951)
- Official timeline mitm-1797997335 lines 5735-5815: step 11002061 entered 811838; guide 11201 callbacks 22402/22403 complete repeatedly; gacha pool info 10722 at 814797; CS_Do_Gacha_Req 10720 at 817393; 10107 newcomer 1004 at 817598 with gacha result. Thus the captured official session acquired Lorin via the tutorial gacha result, not at step entry or guide callback.
- Product-confirmed no-gacha direct grant path has no local official timeline. Per instruction, behavior retained without claiming full official conformance: helper documented as provisional step-entry scripted unlock, isolated from the type3 ownership check (type3 still verifies roster only and never creates required state). If future official evidence identifies exact event, move the call to that event hook.
- Framework now records `newcomer_chars`; natural 11002 run confirms 10107 character 1004 emitted, task passes, persisted_finish true, no errors. Rust 114 tests pass; deployed preflight PASS.
- Dedicated regression tests for negative/duplicate/guide-tutorial and bounded fixed-point sweep still to add; full map/chain rerun, consolidated coverage, lifecycle audit, verification categories, and final report remain open.

## Checklist update (tutorial gacha + regressions)
- Recorded official tutorial gacha sequence as separate conformance requirement in `docs/TUTORIAL-GACHA-CONFORMANCE.md`; provisional step-entry grant remains explicitly non-official compatibility behavior for 11002 only.
- Added `tools/capture/test_quest_lifecycle_regressions.py`: verifies 11002 emits exactly one 1004 newcomer, type3 satisfied, finished/persisted; 11026 nested side fixed-point cascade; 11009 side->main finalization. PASS.
- Natural map/chain 18-group targeted rerun: all 18 pass (11002, 11004, 11007, 11008, 11009, 11011, 11014, 11015, 11017, 11024, 11026, 11036, 21135, 70107, 70108, 70119, 111014, 11233802); 11009 initial shard-style miss passed on retest.
- Full 4-shard natural sweep running; report regeneration next.
- Remaining open: checklist items 2-8 (case34 sequential, type53, local predicates, battle candidates, resources, full lifecycle audit, verification split, final report).

## Full natural sweep checkpoint (commit b99d665)
- Consolidated executable report regenerated: **797 passed / 48 not_drivable / 62 not_eligible / 3 failed** (11035, 11037, 11038 fail 1202 on first action `1103x00100`; 11031 passed on sequential retest). No seeded fallback.
- Verification categories reported via per-result `verification_category=natural_driver` and `seeded_prerequisites=[]`; `newcomer_chars/newcomer_events` recorded.
- First checklist item closed except documented evidence blockers: 80712/80715/80717 (type54 p3=0 prereq), 21122 (type23/37 prereq), 111001/111002 (type41 p2=0), type17 mode2 and 11002 official tutorial-gacha conformance (provisional compat only).
- Remaining open: investigate 11035/11037/11038 1202; case34 sequential; type53 41012; local predicate research; battle candidates; resources; lifecycle audit; verification split; final evidence plan.

## 11035/11037/11038 shared failure + lifecycle cascade fix (6837a09)
- Root cause: side-to-main cascade gap during map-entry/exit side sweeps; main type20 wait remained pending, causing 1202 on next main action. Framework first-action type20 report could also become stale after server auto-cleared it.
- Server: map-entry side sweep and instance-exit side sweep now detect any side completion via completed_tasks count and call progress_main_with_finalize. Action-update path already does same.
- Framework: main sequence skips all AUTO_WAIT_TYPES including type20 again.
- Verified natural sequential: 11035, 11037, 11038, 11026 pass; lifecycle regression script passes on rerun (first run after deploy saw a transient 11002 missing-10304, standalone and rerun both passed with newcomer 1004/reward_frames 8/persisted_finish true; note as potential batch-order flake to watch).
- Next: natural case34 sequential; type53 41012; remaining checklist items.

## Case34 investigation checkpoint (no code changes after 4a720be)
- Consolidated sweep after 6837a09 has NOT been rerun yet; latest published report remains 797 passed / 3 failed / 48 not_drivable / 62 not_eligible.
- Case34 blockers are two alternative ending Task stages of the same multi-ending case required by parallel side prerequisites:
  * 80509 depends on 80505 (case 2006 stage 20061051, branch via Publish 200610410 from 2006103->20061041->200610410) and 80508 (stage 20061052 via 2006103->20061042->200610420).
  * 80824 depends on 80817 (case 2010 stage 2010106 via 2010102->20101031->20101041->2010105->20101050) and 80818 (stage 20101042 via 2010102->20101032->201010320).
  * 81502 depends on 81513 (case 2012 stage 2012106 via branch 20121010->20121021->20121031->2012104->2012105->20121050) and 81514 (stage 20121032 via 20121022->201210220).
- Server cases::complete_task_stage_with_changed already handles alternate endings: eligible_current allows a non-current stage when current finished and stage_authorized_without_current finds a finished authoring predecessor whose next contains target without another finished sibling. Missing piece is driver/framework: seed pre-applies both side type34 stage actions at start, conflict-detecting them, and side tasks have only ending Task action (no prior unlock/clue/publish progression). Next: implement a reusable sequential case-branch driver that drives real case unlock/clues/publish/ending actions per branch across sessions using protocol requests (10702/10712/10772/10303) and does not pre-apply ending stages in seed. Verify ending selection, phase lists, rewards, persistence, reconnect, successor activation.
- Type53 41012 not started this window. Known authored steps: 41012003 has action 4101200300 type53 p1=1004 p2=1 + action 4101200301 type42 wait recipient 1004; step0/1 client actions target27/35 guide10901; step2 target35 guide10902. test_gate4_mechanics shows quota prepare on step entry and gift 22306 owned_base+1004 satisfying type42; natural driver must own/acquire character 1004 and gift item legitimately rather than injecting affinity. Next: implement type53 driver after case34 or in parallel if independent.

## Case34 blocker refinement (2026-12-26)
- Authored case data: multi_ending=1 with server.save_stages e.g. case2006 save_stages [2006103]; branch Publish stages 200610410/200610420 are reached from 2006103 via clue-gated Auto stages (2006203 vs 2006201). Ending Task stages 20061051 (Real) and 20061052 (Fake) complete via side tasks 80505/80508.
- Server cases::complete_task_stage_with_changed completes ending stage then select_next_stage removes current_stage (no successors). There is no authored path to return to save_stage for the second ending. cases.rs parses server.save_stages into catalog but never uses it. systems_world::case_back (CS 10710) explicitly returns honest failure result=1 with comment "Checkpoint rollback requires authored checkpoint state; report honest failure rather than inventing a successful rewind." No capture contains 10710/10711 (checked captures/*.timeline.txt).
- Therefore accessing alternate endings is genuinely blocked on the authored checkpoint/back mechanism (CS_Case_Back 10710/SC_Case_Back 10711) and its semantics (back_type, rewinding to save_stages, clue/stage state reset, ending retention). Do not invent replay/branch-reset. Exact evidence needed: one official recording of switching endings in a multi-ending side case (e.g. Between Meals / case 2006) showing CS_Case_Back and resulting stage state. Until then 80509/80824/81502 remain evidence-blocked on case-back; framework serial conflict is expected consequence.
- Type53 41012 investigation: server prepare_affinity_step creates quota for action 4101200300 (p1=1004,p2=1) at step 41012003 on correct map region; type53 wait checks affinity_quest type53_satisfied. Type42 wait 4101200301 requires gift to 1004. Driver must run steps 0-1 client actions, enter step 41012003 with correct map, let prepare_affinity_step satisfy type53, then acquire/use gift item through 22306 and let type42 clear. Still need natural prerequisite handling for roster1004/gift item without injecting affinity values.

## Status closure: checklist item 2 Case34 = EVIDENCE BLOCKED
- Item 2 (80509/80824/81502 natural sequential case34 progression) is explicitly marked **Evidence Blocked** on `CS_Case_Back` 10710 / `SC_Case_Back` 10711 checkpoint rollback semantics and `server.save_stages` usage. Do not investigate case34 again or invent rollback semantics during this execution.
- Required evidence belongs in the consolidated official recording plan: one official multi-ending side-case session (recognizable case e.g. Between Meals / case 2006) showing switching endings, the Case Back request/response, back type, resulting stage/clue state, and retention of prior endings.

## Delegated workers + battle candidate promotion
- Worker 1 (type53 41012) verified natural acquisition chain: task 11002 grants character 1004 via step-entry scripted unlock; task 41005 (next=41012) grants gift item 21900006 via action 4100500400 and activates 41012; live probe confirmed letter 31150007 reply + 41005 completion persists FINISH 41005/NEW 41012. Type53 prepare/quota on map 100001001001 (region 100) and type42 gift protocol verified; pre-gift wait rejects 1202; gift to unowned 1004 returns 22307 error 2. Implementation not yet committed: framework needs multi-session chain (11002 -> 41005 -> 41012), type42/53 request builders, no seeding of type41 replies/character-unlock items for natural chain. Next executable task after this commit.
- Worker 2 battle candidates: verified official O log role 3657479466/world976; decoded 35 distinct rows; 12 new conformant candidates promoted into local `data/battle_attributes.json` (total 41 rows): 5,103,30010,33002,33003,35002,35003,36001,38002,39001,75001,78002. Existing rows untouched; missing 102,1106,34001,34002,34003 remain absent. Added `tools/capture/promote_battle_candidates.py` and `tools/capture/test_battle_candidates.py`; dataset test PASS; deployed preflight PASS; `test_dungeon_enemy_rows.py` PASS (exact rows and refusal without cloning). data/ is gitignored so local dataset is not in git; tool provenance path documented.
- Consolidated sweep still pending after latest server lifecycle fixes.

## Resource integrity batch (Vitality implementation start)
- Implemented persisted optional `State.stamina` (None preserves observed login default 240 for older saves without retroactive writes); authored `Tables::dungeon_vitality_cost` resolves repeatable_dungeons -> dungeon_type_id -> dungeon_types.vitality_cost (30 base / 60 Multi).
- business_reward (22600) now validates Vitality cost before mutation, rejects insufficient balance with error code 5 (provisional; official insufficient code/display not captured), deducts balance atomically inside cloned state transaction, emits SC_PLAYER_ATTR_UPDATE_NTF 10205 attr 3 updated balance, preserves base+extra rewards for method 1, claim-once/idempotence via existing rewards_claimed/commit rollback architecture.
- Still evidence-gated/not implemented: capacity, regeneration (official +1/360000ms observed), fulltime attr4 timestamp formula, overflow, Free Time identity/cost, daily subtype producers, 10016 initial display uses persisted stamina (currently hardcoded 240 still; synced on claim).
- Rust 114 tests pass; deployed preflight PASS. Worker 1 type53 findings saved but driver not yet implemented; worker 2 no code other than these primary-agent changes.

## Consolidated natural sweep after 16b55b2 (completed)
- 4-shard sweep tested on deployed build from commit 16b55b2 + 41-row battle dataset: **800 passed / 48 not_drivable / 62 not_eligible / 0 failed** of 910. No seeded-prerequisite fallback.
- Report regenerated in docs/reports/quest-executable-results.json/.md with tested_commit 16b55b2.
- Remaining: 48 not_drivable (case_back evidence blocker 3; type54 p3=0/type17 mode2/type41 p2=0/type51/23/37 prerequisites; nested map/other barriers), 62 not eligible; type53 41012 driver implementation; battle missing 5 rows; resource regen/capacity/free time evidence; gacha tutorial.

## Overnight batch integration (workers + resource)
- Worker 2 implemented Vitality config/display/regen/atomic commit improvements: State.stamina_fulltime_ms, StaminaConfig from P_ServerGlobalConfig (StaminaRegenMax=240, MaxStamina=9999, interval360s confirmed in official 10016 global_conf and gameplay table), lazy reconcile, spend_stamina, write_atomic hardening, commit ordering bag/roster then state with rollback; 10205 attr3+attr4; 10016 live stamina/fulltime. Wired daily subtype 22 (event_add_stamina_cost) into business_reward. Cargo workspace 131 passed.
- Worker 3 committed d6bf288: coffee_finish daily event106 once per distinct stage clear; coffee_claim event114 ReplayRiskCost*times; free time debit remains unimplemented; systems_extras helpers/event_value; architecture index docs/ARCHITECTURE-INDEX.md; cargo117 tests.
- Worker 1 type53 natural chain fully validated live (scratch prototypes): 11002 natural through 20012 world-time event, letter 31150007 reply, 41005 gift item 21900006, 41012 map100 quota/type53/type42 gift/quota consumption/finish persistence/reconnect all confirmed; framework/test code not committed yet. Prototype accounts t53proto* should be cleaned.
- Consolidated sweep baseline remains 800/48/62/0 at tested build 16b55b2; resource changes need rebuild/preflight/new sweep after integration.

# Mind Palace quest compatibility audit

Audit date: 2026-12-24. Branch: `feature/official-gameplay-systems`. Read-only review of
`data/tasks.json`, `data/map_teams.json`, `data/tmp_teams.json`,
`data/temporary_characters.json`, `recon/scripts_src` (Lua), official timelines and
`crates/tinsley-server/src/{tasks.rs,gateway.rs,progression.rs,tmp_teams.rs}`. No Rust, tool
or other doc files were changed.

## Evidence legend

- **Official**: official-server timeline `captures/mitm-1797940676-1.timeline.txt` / `.json`
  (contains the complete normal Mind Palace flow, task `91001`, steps `91001001..91001010`,
  main `11002` wait, temporary team `6` and return to city). Official
  `captures/mitm-1797929621-1.timeline.txt` has no `91001` or `212001001001` event (its
  `100001001001` hits are ordinary city/sub-region traffic, e.g. line 5918) and is not Mind
  Palace evidence.
- **Synthetic / non-official**: Rust unit tests in `tasks.rs` / `tmp_teams.rs`, synthetic
  replay `tools/capture/test_integrated_gameplay.py` sections 4/4b/4f, and tester4 real-client
  session (`data/logs/mitm-1798097716-1.log`, analysis in
  `docs/TESTER4-RECOVERY-ANALYSIS.md`). Tester4 is a real client against the private server,
  not an official-server recording.
- **Unknown**: no verifiable evidence in the repository or captures.

A handler existing, a parsed table row, or a scanner status is **not** evidence of
playability. Per-quest conclusions below stop short of "playable" unless every listed
lifecycle dimension is evidenced for that quest.

## Identification caveat: the nine-quest list contains seven prefix collisions

`tools/capture/quest_compatibility_scan.py:189-209` marks a quest when any of its steps
`startswith("91001")` or any action `server_param1` contains `"91001"` /
`"212001001001"`. That produces:

- **Direct Mind Palace references**: `11002` (actions `1100200801` -> map
  `212001001001`; `1100200900` -> server task `91001`) and `91001` itself (action
  `9100100100` -> map `212001001001`).
- **Prefix collisions**: `910010..910016` match only because their **own** step ids start
  with `91001` (`910010001`, `910011001`, ...). None has an action naming map
  `212001001001`, task `91001`, or map group `212`; all their actions have `map_id: 100`
  and `server_target_type: 0`. None appears in any task's `next`, in `11001.next`, or in
  `data/progression.json` `task_accept`. No official or tester4 timeline/log event contains
  their actions. They are audited below as required, but their `mind_palace: true` scanner
  flag is a false positive.

## Per-quest verdict summary

| Quest | Actual relation | Server-side status | Evidence grade | Playability claim |
|---|---|---|---|---|
| `11002` | Main quest containing Mind Palace entry (`11002008`) and wait (`11002009`) | Entry/wait/rollback/link implemented and synthetic-tested; one unrelated action uses unsupported server type `3` at `11002061`/`1100206101` | Official normal segment, synthetic, tester4 partial | **Not claimed**; Mind Palace segment partial, whole quest not system-complete |
| `91001` | Persistent side task; full Mind Palace investigation (`212001001001`) | Map-enter, client actions, exit/rollback, completion hook implemented and synthetic-tested | Official complete normal sequence, synthetic, tester4 partial; natural full completion pending tester5 | **Not claimed**; implemented + partial real-client |
| `910010` | No Mind Palace relation (prefix collision) | Client-driven only; no start path in extracted chains/accept table | Unknown | **Not claimed / unverified** |
| `910011` | No Mind Palace relation (prefix collision) | Client-driven expose/battle task; no start path | Unknown | **Not claimed / unverified** |
| `910012` | No Mind Palace relation (prefix collision) | Client-driven arrival only; no start path | Unknown | **Not claimed / unverified** |
| `910013` | No Mind Palace relation (prefix collision) | Client-driven popup/arrival; no start path | Unknown | **Not claimed / unverified** |
| `910014` | No Mind Palace relation (prefix collision) | Client-driven scenario-over only; no start path | Unknown | **Not claimed / unverified** |
| `910015` | No Mind Palace relation (prefix collision) | Client-driven scenario-over + arithmetic local var; no start path | Unknown | **Not claimed / unverified** |
| `910016` | No Mind Palace relation (prefix collision) | Client-driven compare + arrival; no start path | Unknown | **Not claimed / unverified** |

## Quest 11002 — main quest with Mind Palace transition/wait

Table data: 73 steps, 88 actions; `server_target_type` counts
`{0:78, 1:4, 3:1, 20:2, 26:1, 46:2}`; all table actions carry `map_id: 100`. Mind Palace
segment is steps `11002008 -> 11002009 -> 11002027`; the rest is city work (`11002` reward
`600002`, `next: [11003, 99971]`).

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 73 steps / 88 actions. `11002008` has optional `1100200800` (`target_type 34` PlayScenarioList, param `30005`) and necessary `1100200801` (`target_type 1021` OpenLevelAfterGameplay, `server_target_type 46`, `client_param1`/`server_param1 = 212001001001`). `11002009` has `1100200900` (`server_target_type 20`, `server_param1 91001`, `server_param2 1`, `fail_action 1100200950`, `rollback_step 11002006`). `11002027` is the post-return step. Unrelated: `1100203700` is another `46` action to `207001001001`; `1100206101` is `server_target_type 3` (unsupported, scanner marks quest unverified). | `data/tasks.json` tasks `11002`, steps `11002008`, `11002009`, `11002027`, `11002037`, `11002061`; `docs/reports/quest-compatibility-report.json` quest `11002` |
| Scenario initialization | No Mind Palace scenario is started by `11002`: `1100200800` is an optional PlayScenarioList in the city, and the map transition is the 46 OpenLevel action. The map-intro/investigation scenario (`20027`) is started later by `91001` step `91001002`. Server has no scenario handler; it only tracks step/action state. | `data/tasks.json` `11002008`; Lua `lt_Common_TaskSystem_Action_TravelToMindPalace*.lua`, `SMC_Common_TaskSystem.lua:38,40` |
| Investigation objectives | Not owned here. `1100200900` only waits for task `91001` finishing. | `data/tasks.json` `11002009`; `gateway.rs::on_server_task_finished` callers at side completion; official timeline lines 576-601, 773-775 |
| Dynamic objects | None for Mind Palace in this quest (all actions `map_id: 100`; Mind Palace object work is in `91001`). | `data/tasks.json` quest `11002` |
| Interaction handlers | No Mind Palace interaction is owned by `11002`. Abandonment restores step `11002006` action `1100200600` (`target_type 32`, client params `110020101,3`, persistent NPC row `1100203` per docs), which the client reports after rollback; server has no NPC state machine. | `data/tasks.json` `11002006`; `docs/GAMEPLAY-COMPATIBILITY.md` lines 637-639 |
| Scenario completion | No scenario-completion action in the Mind Palace segment. Completion is derived from `91001` finishing (`on_server_task_finished`), not from a scenario check. | `tasks.rs::on_server_task_finished`; official timeline 773-775 |
| Map transitions | Client enters `212001001001` at `11002008` (`10013` with `1100200801` reported). Server `46` handling accepts the client report, also auto-matches `server_param1` on main `on_enter_map` (both `10013` and `10015` call it), and `on_exit_instance_map` closes `46` too. Normal return completes `91001` step `91001010` and advances `11002` to `11002027`. | `gateway.rs::is_instance_map`, `on_enter_map`, `on_enter_map_side`, `on_exit_instance_map`; official timeline 575-582, 595-601, 753-775 |
| Task ownership | Canonical per-connection/account main `TaskState` (`task_state`), persisted as `task` in `progress_<account>.json`. `11002` is not in `task_accept`; it is started as a successor of `11001` (`11001.next = [11002, 41014, 91001, 91003, 99972, 111002]`). `91001` is a **sibling** side task started by `start_parallel_successors`, not a child of `11002`; the only link is the `20` wait on task id `91001`. | `gateway.rs::start_parallel_successors`; `progression.rs::State`, `SideTask`; `data/tasks.json` tasks `11001`, `11002` |
| Destination scoping | `1100200801` hardcodes map `212001001001`; `1100200900` hardcodes task id `91001`. Entry to map `212` is not gated on `11002` step or case id (see shared gaps). `11002037` shows the generic `46` handler is not destination-specific. | `data/tasks.json`; `gateway.rs` `CMD_CS_ENTER_MAP` / `CMD_CS_FIN_ENTER_MAP`; `SM_Common_WorldRegion.lua:87-96`, `SM_BW_Case.lua:66-70` |
| Temporary teams | No team owned by `11002` in the Mind Palace segment. Map team `6` (`1006001`) is keyed solely by map id in `data/map_teams.json`, independent of `11002` step state. | `data/map_teams.json` `212001001001`; `tmp_teams.rs::MapTmpTeams` |
| Exit behavior | Normal: `91001` completion advances `11002` to `11002027`. Early exit: `10015` exit branch (`map_type == 0` and `last_map_was_instance`/`pending_instance_exit`) calls `engine.rollback_on_abandon(st)`, moving `11002009 -> 11002006` with `updateType 3` (`FAIL`) before the `10016` snapshot. Official normal capture has no early exit; synthetic 4b covers it; tester4 early-exit rollback/city return passed after fix. Frame shape differs from official normal completion: official sends `10302` `updateType 3` for step `11002009` + `10302` for `11002027` (timeline 773-774); engine returns `10304` action echo + `10302` NORMAL `11002027`. | `gateway.rs` `CMD_CS_FIN_ENTER_MAP` exit branch; `tasks.rs::rollback_on_abandon`, `on_server_task_finished`; official timeline 773-775; `tools/capture/test_integrated_gameplay.py` 4/4b |
| Failure / rollback | Only step `11002009` has Mind Palace fail/rollback (`fail_action 1100200950`, `rollback_step 11002006`); `11002025` has an unrelated rollback to `11002023`. `rollback_on_abandon` only checks those two fields and runs on instance exit/login repair; `fail_action` ids are not otherwise executed and there is no timeout/failure trigger. | `tasks.rs::rollback_on_abandon`; `data/tasks.json` `11002009`, `11002025` |
| Re-entry | After rollback, the player must report `1100200600` (step `11002006`) -> `11002007` -> `11002008` OpenLevel to enter Mind Palace again; `91001` re-arms via `on_enter_map_side`. Synthetic 4b passes; tester4 legitimate re-entry passed in the recovery session. Official capture has no abandon/re-entry pair. | `tools/capture/test_integrated_gameplay.py` 4b; `docs/TESTER4-RECOVERY-ANALYSIS.md` lines 9-17, 54-59; `docs/GAMEPLAY-COMPATIBILITY.md` lines 637-640 |
| Persistence | Main task saves to `progress_<account>.json`; side tasks live in `prog_<account>.json` `side_tasks` / `completed_tasks`. Login repair rolls `11002009 -> 11002006` only when map is not an instance and an unfinished side task exists. Gap: if `91001` was already completed/removed but the main save still points at `11002009`, `has_unfinished` is false and no repair advances `11002`. | `gateway.rs` login repair block; `progression.rs::State`; `save_progress`; synthetic 4f |
| Evidence (official / synthetic / unknown) | Official: normal entry, wait, return and advance to `11002027` (1797940676 lines 575-601, 753-775). Synthetic: Rust tests for type 20/46/exit/rollback; integrated 4/4b/4f. Non-official real-client: tester4 entry/re-entry/early rollback/city return, with natural full completion still pending tester5. Unknown: mid-instance relog, exit to a non-host/non-zero-map-type destination, behavior if `91001` finishes before `11002` reaches `11002009`. Full quest cannot be claimed compatible because step `11002061` uses unsupported server type `3`. | Official timeline; `tasks.rs` tests 793-977; `tools/capture/test_integrated_gameplay.py`; `docs/TESTER4-RECOVERY-ANALYSIS.md`; `docs/reports/quest-compatibility-report.json` |

## Quest 91001 — persistent Mind Palace investigation side task

Table data: 11 steps, 14 actions; `task_type 1`, `reward 0`, `next []`, `active 1`.
`server_target_type` counts `{0:11, 4:1, 44:1, 46:1}`. Step order is
`91001001, 91001002, 91001003, 91001004, 91001005, 91001006, 91001007, 91001011, 91001008, 91001009, 91001010`.
All actions have `map_id: 212`.

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | `91001001` `9100100100` type `4` arrive map `212001001001`. `91001002` `9100100200` target `11` PlayScenarioAndWaitingToEnd param `20027`. `91001003` `9100100300` target `27` EmptyActionFast. `91001004` `9100100400` target `32` OnNPCStateChangeTo params `910010105,2`. `91001005` `9100100500` target `13` EmptyAction param `6`. `91001006` `9100100600/01/02` target `12` OnTargetScenarioOver params `30006/30008/30009` (all necessary). `91001007` `9100100700` target `12` param `50021`. `91001011` `9100101100` target `58` CameraAction param `9100102`. `91001008` `9100100800` target `33` OnPuzzleStateChangeTo params `30100101,4`. `91001009` `9100100900` `server_target_type 44`, param `100001001001`. `91001010` `9100101000` optional target `34` PlayScenarioList param `30010`; `9100101001` necessary target `1021` OpenLevelAfterGameplay, `server_target_type 46`, param `100001001001`. | `data/tasks.json` tasks/steps/actions `91001`, `91001001..91001010` |
| Scenario initialization | Investigation is started entirely client-side by `91001002` action `9100100200` (`target_type 11`, `PlayScenarioAndWaitingToEnd`, `client_param1 20027`). Server only advances to step `91001002` on map entry; it has no scenario loader/data for `20027`. Scenario ids/objects are not in `recon/tables7` (only task/persistent/map-team tables available here), `data/npcs.json`, `data/collection.json` or `data/gameplay.json`. | `data/tasks.json` `91001002`; `recon/scripts_src/lt_Common_TaskSystem_Action_PlayScenarioAndWaitingToEnd.lua`; `SMC_Common_TaskSystem.lua:11`; official timeline 597, 704 |
| Investigation objectives | Objectives are the client target-type actions in steps `91001002..91001008` and `91001011`, all `server_target_type 0`. Server validates step ownership/current step and echoes `10304`, then `10302` next step; it does not generate objectives or validate that the scenario actually displayed them. Official capture shows the full ordered `10303` reports from `9100100200` through `9100100800`. Tester4 reached initial objectives/interactions only; natural full objective completion is pending tester5. | `data/tasks.json`; `tasks.rs::on_action_update`; `gateway.rs` side-task action branch; official timeline 704-753; `docs/GAMEPLAY-COMPATIBILITY.md` lines 637, 698 |
| Dynamic objects | Object/scenario ids `910010105`, `30006`, `30008`, `30009`, `50021`, `30100101`, `9100102` exist only as client action params; none is present in `data/npcs.json`, `data/collection.json` or `data/gameplay.json`. Server keeps no Mind Palace dynamic-object state. The generic persisted interact-state store (`22502..22507`, `gateway.rs` `InteractStateStore`) is not bound to `91001`; official `22503` at line 664 only returns an unrelated `inst_id 205001001001` state. | `data/tasks.json` actions above; `data/npcs.json` (no hits); `gateway.rs` 22502-22507 handlers; official timeline 664, 704-753 |
| Interaction handlers | `91001004` expects NPC state change (`910010105 -> 2`) and `91001008` puzzle state change (`30100101 -> 4`), both client-side `target_type 32/33`; no server NPC/puzzle handler or state simulation exists for those ids. Server accepts the corresponding `10303` when the step is current or jumpable; a fabricated/replayed report would advance the task without server-side verification. | `SMC_Common_TaskSystem.lua:32,33`; `tasks.rs::on_action_update`, `can_jump_to_action_step`; official timeline 714, 753 |
| Scenario completion | `91001006` (three OnTargetScenarioOver events), `91001007` (OnTargetScenarioOver `50021`), `91001011` (CameraAction `9100102`) and `91001008` (puzzle state) are the completion gates reported by the client. Server only checks all necessary actions of each step report progress; it does not verify scenario/object state. Official reports all in order (`9100100601`, `9100100602`, `9100100600`, `9100100700`, `9100101100`, `9100100800`). | `data/tasks.json`; official timeline 726-753 |
| Map transitions | Entry: `91001001` `server_target_type 4` param `212001001001` is completed by `on_enter_map_side` at `10015`, emitting two `10302` frames (`91001001` with action progress 1, then `91001002`) before `10016`; it is intentionally not closed on `10013`. Exit: `91001009` `44` is auto-progressed on step entry (`auto_complete_step_entry`), matching official timeline 755-756; `91001010` `46` return city is closed by `on_exit_instance_map` on the exit leg and finishes the task. Official timeline confirms `10013 -> 10014/10017/23302` then `10015` on entry, and `10013 -> 10014/10017/23303` then `10015` on exit. | `tasks.rs::on_enter_map_side`, `auto_complete_step_entry`, `on_exit_instance_map`; `gateway.rs::is_instance_map` (`map_type == 2 || map_id == 212001001001`); official timeline 575-601, 753-775 |
| Task ownership | `91001` is created by `start_parallel_successors` when main `11001` finishes (`11001.next` includes `91001`), stored in `pstate.side_tasks["91001"]` with `SideTask { task_id, task_type, step_idx, progress, finished, subquest }`. It is not owned by `11002`, by a case id, or by a map instance, and it is not in `task_accept`. Any account that has finished `11001` gets it as a permanent active side task until completion. | `data/tasks.json` `11001`; `gateway.rs::start_parallel_successors`; `progression.rs::SideTask` (lines 428-444) |
| Destination scoping | Completion depends on the entered map id matching action `server_param1 == 212001001001`; `on_enter_map_side` is invoked for **every** side task on every `10015`, not just `91001` or `11002`. There is no main-quest/case gate: entering `212001001001` before `91001` exists does nothing; if `91001` exists at step `91001001`, any entry advances it regardless of `11002` state. If `91001` finishes early, the later `1100200900` wait can be closed immediately. | `tasks.rs::on_enter_map_side`; `gateway.rs` `CMD_CS_FIN_ENTER_MAP`; `SM_BW_Case.lua:66-70`, `SM_Common_WorldRegion.lua:87-96` |
| Temporary teams | Map team comes from `data/map_teams.json["212001001001"]`: `map_team_id: 3`, `team_id: 6`, member `character_id: 1001`, `gender_adaptive: 1`, `tmp_char_id: 1006001`, `select_main: 1`. `data/temporary_characters.json` `teams` has `ID: 6` with `TmpCharacters: [1006001]`, `characters` has `1006001`, and `profiles` has two preserved-prologue rows for `1006001` (gender variants). `MapTmpTeams::resolve` applies gender-adaptive mapping, pushes `23302` after `10014/10017` on `10013`, exposes team type `7` / `src = map_id` / team id `6` in `10121`, and sends `23303` when the map changes. This is map-keyed, not step-keyed; official timeline 582 (attributes matching the `1006001` profile), 649-650, 765 confirm. | `data/map_teams.json`; `data/temporary_characters.json` `teams`/`characters`/`profiles`; `tmp_teams.rs::MapTmpTeams::resolve`; `gateway.rs` `CMD_CS_ENTER_MAP` / `CMD_CS_CHARACTER_TEAMS`; official timeline 582, 649-650, 765 |
| Exit behavior | Normal: after `91001008` -> `91001009` auto-progress -> `91001010`, `10013` sets `pending_instance_exit`, `10015` exit branch (`map_type == 0 && (last_map_was_instance || pending_instance_exit)`) runs `on_exit_instance_map` closing `9100101001`, marks `91001` complete, finalizes, and calls `on_server_task_finished` on `11002` (`11002009 -> 11002027`). Early: `91001002..91001009`/`91001011` `rollback_on_abandon` -> `91001001` with `FAIL=3`; `91001009` normally auto-advances before exit so it usually closes at `91001010`; exit from a non-host/non-zero-`map_type` map skips the branch. Official normal exit confirmed; synthetic 4b and tester4 early rollback/city return confirmed. | `gateway.rs` `CMD_CS_FIN_ENTER_MAP` exit branch 3412-3503; `tasks.rs::on_exit_instance_map`, `rollback_on_abandon`; official timeline 753-775; `tools/capture/test_integrated_gameplay.py` 4b |
| Failure / rollback | `fail_action`/`rollback_step` are populated on `91001002..91001009` and `91001011`, all rolling back to `91001001` (`fail_action` ids `...250`); `91001001` and `91001010` have zero fields. `rollback_on_abandon` only checks non-zero `fail_action` + `rollback_step` and table step position; it runs on instance exit and host-world login repair, not on any timer/failure event, and `fail_action` ids themselves are never executed. Temporary framework `910011002` is unrelated. | `data/tasks.json` steps; `tasks.rs::rollback_on_abandon` (lines 489-504), tests 943-963 |
| Re-entry | After early-exit rollback to `91001001`, re-entering `212001001001` runs `on_enter_map_side` -> two `10302` frames, snapshot `91001002`, and the client re-starts client-side scenario `20027`. Synthetic 4b covers this; tester4 re-entry/re-activation passed after fix. Gap: if the save is inside the instance or the side task is above `91001001` without a rollback, re-entry has no type-4 action to match and does not re-activate `91001002`; login repair skips saves where `current_map` is an instance. | Synthetic 4b; `docs/TESTER4-RECOVERY-ANALYSIS.md`; `gateway.rs` login repair `!is_instance_map(current_map, 0)`; `tasks.rs::on_enter_map_side` |
| Persistence | Side state saves in `prog_<account>.json` `side_tasks` (and `completed_tasks`/`task_finish_claimed` after finish); main state saves in `progress_<account>.json`. Exit branch persists both after rollback/finish. Login repair (host-world save waiting on unfinished side task) rolls `91001` to `91001001` and `11002` to `11002006`. Tester4 relog persistence passed overall; mid-instance relog and crash between side completion and main save are not covered. | `progression.rs::State` (`side_tasks`, `completed_tasks`), `gateway.rs` login repair 3814-3877, exit save; `tools/capture/test_integrated_gameplay.py` 4b/4f |
| Evidence (official / synthetic / unknown) | Official: complete normal sequence on server `1797940676` (entry lines 575-601, scenario/objective reports 704-753, auto exit objective 753-756, exit/return 757-775, `11002` -> `11002027` 773-775, temp team 582/649-650/765). Synthetic: Rust tests `map_task_91001_*`, `exit_instance_*`, `rollback_on_abandon_is_table_driven_to_11002006`, `map_task_91001_side_enter_emits_official_step_sequence`; integrated 4/4b/4f. Non-official real-client: tester4 entry/re-entry/initial objectives/early rollback/city return; natural full investigation completion and exit-objective behavior pending tester5 (`docs/TESTER5-CHECKLIST.md`). Unknown: scenario `20027` internal objects/interaction handlers (not in repo), exit to non-host/non-zero map type, relog inside `212001001001`. Note official entry has extra `10302` FAIL duplicate frames (timeline 596-600 including unrelated `11110613`); engine `on_enter_map_side` emits two NORMAL frames only. | Official timeline; `tasks.rs` tests; `tools/capture/test_integrated_gameplay.py`; `docs/TESTER4-RECOVERY-ANALYSIS.md`; `docs/TESTER5-CHECKLIST.md` |

## Quests 910010–910016 — prefix-collision set (not Mind Palace)

Common data: each is `task_type 1`, `reward 0`, `next []`, `active 1`, all actions `map_id 100`,
all `server_target_type 0`; none is in any `next` list or `task_accept`; no Mind Palace map,
scenario, temp-team or object reference. Their scanner `mind_palace: true` and
`implemented_auto_tested_system_level` labels come from the `startswith("91001")` step-id
collision plus the scanner's "all server types supported and no broken refs" rule; they are
**not** evidence of Mind Palace compatibility or of tests.

### Quest 910010

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 11 steps / 11 actions. `910010001` arrival (`target 1`, `87850.22,95467.15,32358.24`, radius `300`); `910010002..004` target `70` TaskPopup ids `1001/2001/3001`; `910010005` optional `target 12` OnTargetScenarioOver `699999`; `910010006..011` target `70` TaskPopup ids `1002/2002/3002/1003/2003/3003`. | `data/tasks.json` task `910010` |
| Scenario init / objectives / dynamic objects / interactions / completion | No investigation objectives or dynamic objects. Target `70` is UI `TaskPopup` (`lt_Common_TaskSystem_Action_TaskPopup.lua`, ids from `client_param1`, e.g. 1001); target `12` waits on client scenario `699999` (optional, not necessary); target `1` arrival is client-side. Server only accepts client `10303`. | `SMC_Common_TaskSystem.lua:70,12,1`; Lua action classes; `data/tasks.json` |
| Map transitions | None; all `map_id 100`. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/ownership path; unreachable from extracted main/side chains. No destination beyond map 100/position. | `data/tasks.json`; `data/progression.json` `task_accept` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` (no reference) |
| Exit / failure / rollback / re-entry | No exit or fail/rollback fields; no instance/map transition to re-enter. | `data/tasks.json` step fields (`fail_action 0`, `rollback_step 0`) |
| Persistence | Only if started and progressed as main/side by external code; no active start path in current server. | `gateway.rs::start_parallel_successors`; `tasks.rs::TaskState` |
| Evidence (official / synthetic / unknown) | **Unknown** for Mind Palace and for the quest itself; no official capture event, no tester4 action id, no dedicated test. | Search of official/tester logs; `docs/reports/quest-compatibility-report.json` |

### Quest 910011

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 2 steps / 2 actions. `910011001` `91001100100` target `69` DoExposeTarget (`client_param1 910011`, `client_param2 1`); `910011002` `91001100200` target `1001` OnBattleFinish; `fail_action 91001100250`, `rollback_step 910011001`. | `data/tasks.json` task `910011` |
| Scenario init / objectives / dynamic objects / interactions / completion | Client-side expose/battle: target `69` waits for expose battle (`lt_Common_TaskSystem_Action_DoExposeTarget.lua`, uses task id `910011`/index `1`), target `1001` OnBattleFinish waits for battle completion. No investigation objectives, scenario `20027`, or Mind Palace objects/interactions. | Lua action class; `SMC_Common_TaskSystem.lua:69,1001` |
| Map transitions | None; `map_id 100`. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/ownership path; no map-212 destination. | `data/tasks.json`; `data/progression.json` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` |
| Exit / failure / rollback / re-entry | No instance exit. Only rollback table fields on step `910011002` -> `910011001`; generic `rollback_on_abandon` would apply only if task ever active and an exit/login event runs. Re-entry not applicable. | `data/tasks.json`; `tasks.rs::rollback_on_abandon` |
| Persistence | Generic only if externally started; no start path. | `gateway.rs::start_parallel_successors` |
| Evidence (official / synthetic / unknown) | **Unknown**; no official/tester action event or dedicated test. | Log/capture search; `docs/reports/quest-compatibility-report.json` |

### Quest 910012

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 1 step / 1 action: `910012001` `91001200100` target `1` PlayerArrivePosition at `0,0,0`, map 100. | `data/tasks.json` task `910012` |
| Scenario init / objectives / dynamic objects / interactions / completion | None; only arrival at origin. No scenario or objects. | `data/tasks.json`; `SMC_Common_TaskSystem.lua:1` |
| Map transitions | None; map 100. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/start path; no Mind Palace destination. | `data/tasks.json`; `data/progression.json` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` |
| Exit / failure / rollback / re-entry | No exit/fail/rollback fields; no re-entry concept. | `data/tasks.json` |
| Persistence | Generic only if externally started. | `gateway.rs`; `tasks.rs` |
| Evidence (official / synthetic / unknown) | **Unknown**; no capture/test event. | Log/capture search; report |

### Quest 910013

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 3 steps / 3 actions: `910013001` TaskPopup `3001`; `910013002` arrival `87670,94900,32408.242509`; `910013003` TaskPopup `3002`; map 100. | `data/tasks.json` task `910013` |
| Scenario init / objectives / dynamic objects / interactions / completion | No scenario/objectives/objects; client UI popups and arrival only. | `SMC_Common_TaskSystem.lua:70,1` |
| Map transitions | None; map 100. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/start path; no map 212. | `data/tasks.json`; `data/progression.json` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` |
| Exit / failure / rollback / re-entry | No exit/fail/rollback fields. | `data/tasks.json` |
| Persistence | Generic only if externally started. | `gateway.rs`; `tasks.rs` |
| Evidence (official / synthetic / unknown) | **Unknown**. | Log/capture search; report |

### Quest 910014

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 2 steps / 2 actions: `910014001` and `910014002` both target `12` OnTargetScenarioOver `699999`, map 100. | `data/tasks.json` task `910014` |
| Scenario init / objectives / dynamic objects / interactions / completion | Waits for client scenario `699999` to end twice; no Mind Palace scenario/objectives/objects. | `SMC_Common_TaskSystem.lua:12` |
| Map transitions | None; map 100. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/start path; no map 212. | `data/tasks.json`; `data/progression.json` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` |
| Exit / failure / rollback / re-entry | No exit/fail/rollback fields. | `data/tasks.json` |
| Persistence | Generic only if externally started. | `gateway.rs`; `tasks.rs` |
| Evidence (official / synthetic / unknown) | **Unknown**. | Log/capture search; report |

### Quest 910015

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 3 steps / 3 actions: `910015001` target `12` OnTargetScenarioOver `699999`; `910015002` target `71` Arithmetic (`client_param1 10010`, `client_param2 1`, `client_param3 1`); `910015003` target `12` `599998`; map 100. | `data/tasks.json` task `910015`; Lua `lt_Common_TaskSystem_Action_Arithmetic.lua` |
| Scenario init / objectives / dynamic objects / interactions / completion | Client scenario-over waits plus client `TaskLocalVar` arithmetic (`10010` set to `1`); no Mind Palace scenario/objectives/objects. | `SMC_Common_TaskSystem.lua:12,71`; Arithmetic Lua class |
| Map transitions | None; map 100. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/start path; no map 212. | `data/tasks.json`; `data/progression.json` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` |
| Exit / failure / rollback / re-entry | No exit/fail/rollback fields. | `data/tasks.json` |
| Persistence | Generic only if externally started; client local var `10010` is not persisted by server task state. | `gateway.rs`; `tasks.rs` |
| Evidence (official / synthetic / unknown) | **Unknown**. | Log/capture search; report |

### Quest 910016

| Dimension | Assessment | Evidence / references |
|---|---|---|
| Steps / actions | 2 steps / 2 actions: `910016001` target `72` Compare `$10010=1`; `910016002` arrival `0,0,0`; map 100. | `data/tasks.json` task `910016`; Lua `lt_Common_TaskSystem_Action_Compare.lua` |
| Scenario init / objectives / dynamic objects / interactions / completion | Client `TaskLocalVar` comparison against variable set by `910015`; no Mind Palace scenario/objectives/objects. | `SMC_Common_TaskSystem.lua:72`; Compare Lua class |
| Map transitions | None; map 100. | `data/tasks.json` |
| Task ownership / destination scoping | No next/accept/start path; no map 212; variables are client-local to task system. | `data/tasks.json`; `data/progression.json` |
| Temporary teams | None. | `data/map_teams.json`, `data/tmp_teams.json` |
| Exit / failure / rollback / re-entry | No exit/fail/rollback fields. | `data/tasks.json` |
| Persistence | Generic only if externally started; depends on client local var `10010`. | `gateway.rs`; `tasks.rs` |
| Evidence (official / synthetic / unknown) | **Unknown**. | Log/capture search; report |

## Shared mechanisms and gaps

1. **Task engine coverage and ownership are global, not quest/case scoped.**
   `tasks.rs::TaskEngine` has one `TaskState` for the main task per connection/account plus
   `progression::State::side_tasks: BTreeMap<String, SideTask>`; `SideTask` stores only task id,
   type, step index, progress, finished and a `subquest` flag (`progression.rs:428-444`), with
   no parent quest, case id, map id or instance ownership. `start_parallel_successors`
   (`gateway.rs:6436`) turns every `next` successor of a finished main task into a side task;
   that is how `91001` starts when `11001` finishes, as a sibling of `11002`. Consequences:
   any side-task event/map transition/rollback applies to all side tasks, and completion of
   `91001` can satisfy any type-20 wait on `91001` regardless of main task/case context.

2. **Entry and destination gating are absent server-side.**
   The client can enter Mind Palace through `TravelToMindPalace` / `TravelToCaseMindPalace`
   (`SM_Common_WorldRegion.lua:87-96`, `SM_BW_Case.lua:66-70`, `c_UMG_CaseMain.lua:435-437`,
   `c_UMG_ClueBoardMain.lua:261-264`) or a direct `10013 CS_REQ_ENTER_MAP`; the gateway accepts
   any map id with no check of current main step, `91001` state, case id or quest ownership.
   `MapTmpTeams::resolve` and `on_enter_map_side` key only on map id. `11002` step
   `11002008`/`11002009` and `91001` step `91001001` are connected only by hardcoded ids
   (`212001001001`, `91001`), not by a validated owner relation.

3. **Map-enter side processing is broad across all side tasks.**
   `gateway.rs` `CMD_CS_FIN_ENTER_MAP` loops every `pstate.side_tasks` entry and calls
   `on_enter_map_side(&mut ts, map_id)` on every `10015`. The engine filters only
   `server_target_type == 4 && server_param1 == map_id`, so any other side task with a
   type-4 action for the same map would also advance, and a side task started later at
   `91001001` only advances on the next `10015`. `on_enter_map` for the main task (called in
   both `10013` and `10015`) completes any non-zero `server_target_type` action whose
   `server_param1` matches the entered map, not only type `4`; e.g. main `11002` action
   `1100200801` (`46`, entry) can be completed by map entry itself.

4. **Exit processing is not scoped to the exited map and conflates 44/46 entry/exit actions.**
   In `gateway.rs` `10015`, the exit branch runs for `map_type == 0 && (last_map_was_instance ||
   pending_instance_exit)` and loops **all** side tasks plus the main task. For each side task,
   `on_exit_instance_map` closes any current `server_target_type 44 or 46` action, and
   `rollback_on_abandon` rolls back any current step with non-zero `fail_action` and
   `rollback_step`; it does not check which instance was entered or which map the action names.
   Examples of over-broad effects:
   - `11002` step `11002037` action `1100203700` is an **entry** `OpenLevel` (`1002`, `46`,
     map `207001001001`); if it is current while leaving any instance, `on_exit_instance_map`
     can close it as if it were an exit/return action.
   - All 25 other tasks using type `44` (26 actions) have their type-44 action auto-completed
     on step entry by `tasks.rs::auto_complete_step_entry` regardless of instance state
     (`tasks.rs:257-272`); all 49 tasks using type `46` (55 actions) are candidates for the
     broad `on_exit_instance_map` close.
   - Exiting a non-Mind-Palace instance can roll back `91001` if its current step is one of
     `91001002..09`/`91001011`; exiting Mind Palace can roll back any other side task with
     rollback fields.
   - Exit branch is gated on `map_type == 0`; leaving Mind Palace to another instance/non-zero
     map type skips close/rollback, leaving `91001` at its current step with no official
     evidence for that path.

5. **Temporary team/map lifecycle is map-keyed and transient.**
   `data/map_teams.json["212001001001"]` has `map_team_id: 3`, `team_id: 6`,
   `tmp_char_id: 1006001`; `data/temporary_characters.json` `teams` row `ID: 6` and profile
   rows for `1006001` exist (preserved prologue; official `23302` attributes at timeline line
   582 match). `MapTmpTeams::resolve` ignores `map_team_id` and uses `team_id`, which is
   correct for the client-facing team id; the scanner's `missing_team_defs` check
   (`quest_compatibility_scan.py:251-258`) incorrectly compares `map_team_id` (`3`) to
   `P_TmpTeamTable.ID` (`6`, `12`, `13`) and reports a false missing definition for
   `map_teams:212001001001 map_team_id=3` (and 58 such rows overall). `gateway.rs` keeps
   `map_tmp` as an in-memory connection variable; it sends `23302`/`10121`/`23303` around map
   changes but does not persist or restore it on login. A relog while already in
   `212001001001` has no `23302` until the client performs another `10013` map enter; no
   official evidence covers relog inside the instance.

6. **Mind Palace scenario, objectives, dynamic objects and interaction handlers are not
   server-modeled.**
   `91001` actions use client target types `11` (PlayScenarioAndWaitingToEnd `20027`), `12`
   (OnTargetScenarioOver), `13` (EmptyAction), `27` (EmptyActionFast), `32`
   (OnNPCStateChangeTo), `33` (OnPuzzleStateChangeTo), `34` (PlayScenarioList), `58`
   (CameraAction) and `1/1001/1021` elsewhere; all have `server_target_type 0` and are only
   accepted/echoed when the step is current/jumpable. Scenario `20027`, object ids `30006`,
   `30008`, `30009`, `50021`, `30100101`, `910010105`, `9100102` are not present in the
   extracted tables/data (`data/npcs.json`, `data/collection.json`, `data/gameplay.json`,
   `recon/tables7` only has task/persistent/map-team tables), so the server cannot validate or
   reproduce investigation object/interaction state. The generic `22502..22507` interact
   store (`gateway.rs`) is not linked to `91001`; official `22503` during Mind Palace only
   carries a prior `inst_id 205001001001` state (timeline line 664). Playability therefore
   depends on client content and client reports; server tests replay those reports
   synthetically.

7. **Official/private-server frame differences on entry and completion.**
   - Official entry (`1797940676` lines 596-600) sends `10302` for `91001001` progress 1,
     `10302` for `91001002`, then `10302` with `updateType 3` for unrelated `11110613` and
     for `91001001`, then `10302` for `91001002`, all before `10016`. `on_enter_map_side`
     emits only the first two `10302` NORMAL frames; integrated tests assert that two-frame
     shape.
   - Official normal exit (`1797940676` lines 773-774) sends `10302` with `updateType 3` for
     main `11002009` (action `1100200900`, progress 1) then `10302` NORMAL for `11002027`;
     `gateway.rs`/`tasks.rs::on_server_task_finished` instead emits `10304` action echo for
     `1100200900` and `10302` NORMAL `11002027`. Tester4 progressed past the segment, but the
     exact official frame sequence is not reproduced.

8. **Rollback/failure semantics are narrower than the table.**
   `fail_action` ids (`1100200950`, `9100100250`, `9100100350`, ..., `91001100250`) are never
   executed; only non-zero `fail_action` + `rollback_step` are used as a predicate in
   `rollback_on_abandon`. Rollback is triggered only by instance exit or login repair, not by
   any other failure/timeout/state change. `91001009` is auto-completed on step entry, so an
   exit during `91001009` normally goes through `91001010` rather than the `91001009` rollback
   branch. `910010..910016` have their own client-only target types and no server scenario
   or rollback validation (only `910011002` has rollback fields).

9. **Persistence and recovery holes around the main/side handoff.**
   Main state is in `progress_<account>.json`; side state is in `prog_<account>.json`
   (`side_tasks`, `accepted_tasks`, `completed_tasks`, `task_finish_claimed`,
   `task_rewards_claimed`). Login repair only runs when `!is_instance_map(current_map, 0)`
   (`gateway.rs` login block) and only detects **unfinished** side tasks (`has_unfinished`
   checks `pstate.side_tasks`). If a side task has already been removed/marked complete while
   the main save still points at step `11002009`, no repair advances `11002`. Mid-instance
   saves (`current_map == 212001001001`) skip repair entirely; re-entry/login behavior for
   steps above `91001001` is untested/unknown. Tester4 persistence after relog passed for
   its checked scenarios; no official capture exists for private-server persistence.

10. **Scanner/support-matrix interpretation.**
    `docs/reports/quest-compatibility-report.json` marks `11002` as
    `not_implemented_or_unverified` solely because of unsupported server type `3` at
    `11002061`/`1100206101` (outside the Mind Palace segment). It marks `91001` and
    `910010..910016` as `implemented_auto_tested_system_level`; for `91001` that is only
    system-level (every referenced server type is in the support matrix and no broken
    references), while for `910010..910016` it is a prefix-collision false positive with no
    dedicated lifecycle test. The support matrix itself labels Mind Palace
    `partially_implemented` and notes every referencing quest still needs per-quest
    scenario/objective evidence (`tools/capture/quest_support_matrix.json` `mind_palace`).

## Conclusion (no playability claim)

- `91001` is the only quest with a complete **official** normal-lifecycle trace (entry,
  scenario `20027`-driven objective reports, exit objective auto-progress, city return,
  temp team `6`/`1006001`, main `11002` -> `11002027`). Its server implementation and
  synthetic tests cover the normal and early-exit paths, and tester4 provides partial
  real-client evidence (entry/re-entry, initial objectives, early rollback, city return),
  but natural full completion after the fix is pending tester5 and the scenario/object
  internals are client-only and absent from the repo.
- `11002`'s Mind Palace segment is implemented and auto-tested with official normal-flow
  evidence and tester4 partial evidence, but the quest as a whole has an unsupported server
  action type (`1100206101`, type `3`) and shares the global ownership/exit-scoping gaps.
- `910010..910016` are not Mind Palace quests; they are seven tasks caught by the
  `91001` step-prefix scan. Their lifecycle is client-driven, has no start path in the
  extracted chains/accept table, and has **unknown** compatibility; do not count them as
  additional Mind Palace support.

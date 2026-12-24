# Independent review evidence package - mandatory gates (2026-12-24)

Review target: commit `f0b2919192600a9665aabeb218c650b1d676c8e0` on
`feature/official-gameplay-systems` (main untouched). Read-only review requested;
no code changes required from the reviewer.

## Scope reviewed

1. Temporary-team lifecycle
   - `crates/tinsley-server/src/temp_team_state.rs` (new)
   - `crates/tinsley-server/src/tmp_teams.rs`
   - gateway temporary-team regions (10121/10132/10133, 20800/20801/20802,
     23300-23303, map sync, cleanup), persisted `State.temp_team`
   - 14 Rust `temp_team` regression tests: overlapping sources, multi-member
     restore, opaque source-scoped IDs, reconnect persistence, cleanup matching,
     map entry/leave/map switch, 20800/20801/20802 wire consistency
   - Known inferred edges: overlap stack ordering (no simultaneous-source
     capture), map src_ext refresh, no nonzero liquid restoration source;
     reconnect serves queries but does not proactively re-push 23302

2. World clock lifecycle
   - `progression.rs`: `world_time_anchor_ms`, `world_now`, `world_stamp`,
     `world_sync_now`; anchored rate 15 game s per real s (captured ~0.249 game
     min/s); lock freeze/resume; modulo midnight; legacy anchor 0 safe
   - `tasks.rs`: `on_world_time_advance(prev, new)` crossing-aware type-26 waits;
     unit tests `world_time_anchor_lock_and_wrap`,
     `world_time_advance_crossing_is_interval_aware`
   - `gateway.rs`: 20012 setup handling, 20014 align sync + wait evaluation,
     login anchor sync + crossing evaluation, map enter effective time, 20007
     slip builder `proto::sc_gametime_slip_ntf`
   - Existing integrated 4g time adjustment test passes unchanged
   - Evidence blockers: 20007 automatic trigger source unrecovered (builder only);
     weather derivation tables `P_GameTimeTable` / `P_GameTimeParamConfig` not
     extracted (request weather=0 keeps persisted weather); rate inferred

3. Case/stage and server-wait mechanics
   - `cases.rs` types 7/8/17(default)/18/34/35/36; type 17 mode 2 stays pending
   - `gateway.rs` `server_wait_satisfied` / `progress_server_waits` types
     3 (ownership incl. auto-use character unlock), 6 (team level), 31 (map/NPC
     via `npcs.json`), 41 (exact letter reply option; p2=0 row stays pending),
     52 (shop purchase), 42/53 affinity quota
   - `server_action_type_supported` now includes 2/42/53; unsupported server
     action reports still return 1202 barriers rather than fake success
   - Dedicated integration test `tools/capture/test_server_waits.py` PASS for
     types 3/6/31/41/52: unsatisfied no-advance, satisfied progression,
     reconnect persistence, duplicate report dedupe, across 7 synthetic
     `itestwait` accounts

4. Mind Palace scoping
   - `task_concerns_map`, `step_wait_tasks`, exit rollback scoped, login repair
     for completed side wait, existing unit/integrated 4/4b/4f tests

5. Gate 4 mechanics
   - `affinity_quest.rs`: persisted account-scoped quota; type 53 prepared once
     on authored map region step entry; type 42 satisfied only by real 22306
     gift consuming quest allowance from active task; Rust tests and
     `test_gate4_mechanics.py` PASS (advance to 41012004, quota consumed once,
     items consumed, relog no duplicate)
   - `story_letters.rs`: cached `p_letters` Event=3 trigger map; 23002 delivered
     once per active trigger task; letter list includes delivered unread; Rust
     tests + `test_gate4_mechanics.py` PASS (31150007 on 41005, no relog dup)
   - `item_spend.rs`: type 2 atomic authored item-pair deduction on client 10303
     hand-in; 1202 barrier and no mutation when missing; no login auto-spend;
     Rust tests + `test_gate4_mechanics.py` PASS
   - Gateway 23005/22306 reply hook evaluates server waits in same reply burst
   - Persistence: quota/letter files account-scoped atomic rename; task finish
     journal retained; reward ordering preserved

## Tests executed at this commit

- `cargo test --workspace`: 62 passed, 0 failed (verify target dir)
- `tools/capture/test_integrated_gameplay.py --port 41002`: PASS across 30
  synthetic accounts (includes case 4n/4o, Mind Palace 4/4b/4f, finalize 4k/4l,
  clock 4g)
- `tools/capture/test_server_waits.py`: PASS server-wait types 3/6/31/41/52
  across 7 `itestwait` accounts
- `tools/capture/test_gate4_mechanics.py`: PASS affinity 42/53, Event=3 letters,
  type 2 hand-in
- `tools/capture/checkpoint_manager.py selftest`: previously PASS, unchanged
- Release binary deployed public PS/recorder + recording preflight PASS
- Scanner reports 10 unsupported server target types: 17(mode2), 23, 27, 33, 37,
  43, 49, 50, 51, 54

## Known remaining blockers (evidence, not skipped implementation)

- 20007 scripted slip trigger source (no captured server rule; builder present)
- Weather derivation table/import absent
- Type 17 mode 2 clue semantics
- Type 41 p2=0 row 111001 meaning
- Type 50 letter received-vs-read
- Type 54/49 task-state semantics and type 40? none; 27/51 collection mapping
- Scenario 20027 interactions remain client-driven

## Review focus requested

Read-only independent review of:
- remaining game-breaking progression risks
- temporary-team lifecycle correctness and regression risk
- world clock consistency and persistence
- case/stage mechanics and server-wait predicates/barriers
- Mind Palace scoping
- persistence and transaction/recovery ordering
- validity of the automated tests (false positives, premature-success paths,
  missing negative cases)
- Playable Alpha readiness for December 31, 2026

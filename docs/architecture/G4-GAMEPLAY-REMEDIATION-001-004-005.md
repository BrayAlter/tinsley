# G4 Gameplay Remediation 001, 004, 005 - Revelation, Live Progression, Scripted Exits

Status: implemented and verified by server tests (`cargo test -p tinsley-server`:
381 passed, 0 failed at implementation time; DB-env rerun recorded in the
candidate engineering report). Owner account was not modified; disposable test
logic only.

Evidence sources: manual session 01 bundle `g4-fresh-play-01`, official
capture `captures/mitm-1797997335-1.timeline.txt`, `docs/architecture/
G4-SESSION-01-ANALYSIS.md`, contract docs under `docs/qa/`.

## GAME-001 - First Revelation tutorial skipped

Root cause: `gateway::grant_step_scripted_characters` granted character 1004 at
task 11002 step `11002061` before any Revelation pull. `systems_gacha::
tutorial_recruitment` then saw the target character already owned and fell
through to ordinary gacha, returning a random character (1007) instead of the
authored first pool-1001 reward `11041004` plus extra `21100003 x3`.

Fix:
- Removed the scripted step grant and its call; no character is granted merely
  to satisfy a quest ownership wait.
- Kept the deterministic tutorial pool-1001 single-pull branch (cost
  `21100001 x1`, reward `11041004`, extra `21100003 x3`) intact and verified
  banner unlock state remains driven by real draws.
- Type-3 ownership wait (task 11002) is now satisfied by the actual pull in the
  same command sweep.

Test: `fresh_tutorial_pull_grants_11041004_and_extra_and_advances_ownership_wait`
verifies no early 1004/ownership advance, pull grants 1004 and extra x3 with
`10107/10206/10217` frames, and the same-burst sweep finishes 11002 and starts
11003.

## GAME-004 - Reputation milestone required relog / duplicate successor NEW

Root cause: live progression evaluation was gated by a hardcoded command
allowlist. `10855` (`CS_NEWBIE_CLAIM_NEWBIE_REWARD_REQUEST`) crosses team level
to 16, but was absent from the allowlist, so task `99988` and successors
`11004/11009` were not evaluated until login. A second issue caused duplicate
NEW `11004` on relog: throwaway side-task cursors could start main successors.

Fix (general, not quest-specific):
- Replaced the command allowlist with a general post-command change digest
  over pstate/items/roster/wallet/char state/task state. The digest baseline is
  captured before the command; a single sweep runs after the reply match arm,
  so mutations made inside any match arm (including 10855) are visible.
- The sweep runs main wait/finalize, side waits (including type-36/temp-team
  waits) and affinity step preparation once; no-op/read-only commands produce
  no write and no revision bump. Frames are appended to `post_reply`, keeping
  G3 commit-before-notification ordering.
- Added `TaskEngine::on_server_wait`/`on_server_wait_side` and side-cursor
  variants with `start_next=false`; side cursors finish/emit progress without
  starting main successors. `finalize_finished_tasks` remains the single owner
  for parallel successor activation.

Test: `progression_sweep_after_10855_crosses_lv16_finalizes_99988_starts_successors_once`
asserts exact official order `10302 progress 999880100 -> FINISH 99988 -> NEW
11004 -> NEW 11009`, only 10302 frames (no extra 10304 echo), one NEW 11004,
no duplicates on repeat sweeps, and no-op sweep writes nothing. Official
capture lines 14299-14304 show the same same-burst ordering.

## GAME-005 - Crime to Constabulary scripted exit

Root causes:
1. Step-entry server waits type 31 (NPC in host map) and type 46 (scripted map
   exit) were not evaluated on instance/host entry, so `11004072` stayed
   unprogressed (client 10303 received 10304 result 1202) and `11004073` was
   not announced.
2. On exiting instance map `213001001001`, `10017/10016` restored the instance
   savepoint (`17020017`) and instance coordinates instead of the host
   savepoint `12020016` and host return position; temp-team teardown `23303`
   was not reliably emitted when `10013` was skipped.
3. Instance map recognition depended on incoming map_type and could miss the
   saved instance id after login repair.

Fix (general transition mechanism):
- `WorldState` persists `host_current_savepoint` and `active_instance_map`.
  `apply_map_transition_world` preserves the host savepoint on entering an
  instance, restores it when returning to the host, and keeps UDP host
  map/position updates from overwriting the host return position while an
  instance is active. `is_instance_savepoint_id` protects the 17xxxxxx
  namespace, and `20005` savepoint sync no longer overwrites the host
  savepoint. Known instance map `213001001001` is recognized even if save id
  repair lost map_type.
- Type-46 server-wait evaluation requires the authored target map match and is
  included in `progress_server_waits`; type-31 zone fallback resolves NPC host
  map waits. `10013` and `10015` main/side paths now run the wait sweep
  unconditionally after map entry; `10015` side loop runs `progress_side_waits`
  (including type36) unconditionally. Server-wait completion emits only
  `10302` progress/advance (no duplicate 10304).
- Temp-team `sync_map_entry_ctx` teardown/restore runs on `10015` too and emits
  `23303` before `10016` with departed temp ids.

Tests:
- `side_task_11004072_and_11004073_progress_without_10304_on_instance_and_host_entry`
- `instance_exit_restores_host_savepoint_and_temp_team_teardown_emits_23303`
- (with GAME-001/004 tests above) 5/5 `gameplay_remediation_tests` pass.

## Remaining limits

- No fresh disposable live client protocol run was executed in this pass
  (isolated stage data is large); verification is through focused protocol/
  engine tests plus full workspace suites. Real-client manual acceptance must
  reconfirm GAME-001/004/005 visibly.
- Official evidence for type-31/46 waits and host savepoint restoration is
  anchored to Crime -> Constabulary; other scripted exits (207/212/209) use
  the same general transition/wait mechanism and were audited in code, but
  have not each been replayed in a fresh live session.
- Randomized gacha probabilities/duplicate conversion remain local defaults;
  only the deterministic first pool-1001 tutorial single pull is evidenced.
- Legacy 10304 echo paths outside `on_server_wait` were not rewritten; the new
  server-wait method is shared by all server-target wait progressions.
- Follow-up sweep regression fix: client-initiated letter/gift wait types
  (41 letter reply, 42 affinity gift, 50 letter read) still emit the expected
  10304 action echo via `on_action_update`/`on_action_update_side`, while
  passive/auto-completed waits (3,6,18,20,31,36,46,52,53,54) emit 10302 only.
  Focused tests cover both paths; `cargo test -p tinsley-server` is 386 passed,
  0 failed.
- The 910-task sweep driver now performs the real first-Revelation pool-1001
  `10720` single pull for task 11002 after the authored cost-grant action
  `1100205900` awards item 21100001 x1; it no longer relies on the removed
  early 1004 grant or a seeded 11041004 item. 11002/41012 smoke passes; fixture
  provenance records the real pull/cost path.

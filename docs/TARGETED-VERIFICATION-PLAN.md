# Targeted real-client verification plan (after batches 3-5)

Do not start a fresh tester5 prologue playthrough just to validate systemic
changes. Use tester4 only for natural progression/recovery and separate
checkpoint accounts for targeted milestones.

## Prepared verification groups

1. Shared finalization and task lifecycle
   - Use a checkpoint at the step before a known terminal reward/parallel
     successor boundary (task 11020 is the automated reference case in tests,
     not a hardcoded implementation).
   - Confirm one completion notification, reward popup/bag state and all
     configured successor quests; repeat request and relog must not duplicate.
   - Verify normal client action, map transition, time completion and rollback
     all behave consistently.
2. Clue/case and task stages (once implemented and evidence-backed)
   - Seed checkpoint accounts at the first affected steps; verify clue
     acquisition, ownership waits, stage advancement and no skipped barrier.
3. Mind Palace nine-quest audit
   - Per-quest checks for scenario initialization, investigation objectives,
     dynamic objects, interactions, completion versus early exit, map
     transitions, rollback/re-entry, temporary teams and persistence.
4. First Motive and Lorin newcomer
   - Checkpoint before step 11001001 for the Lorin notification burst.
   - Checkpoint before step 11002018 for Motive grant, equip/unequip and relog.
5. Temporary team combat attributes
   - Checkpoint immediately before temporary team source activation; compare
     attributes against official capture where available; do not assert all
     derived profiles are official.
6. Time adjustment and shared clock
   - Checkpoint at step 11002033; verify unlock, time 1140 advance chain,
     map-enter clock, relog persistence and weather behavior (remaining weather
     derivation uncertainty requires official evidence).
7. Temporary-team lifecycle gates
   - Source activation/deactivation overlap, opaque source-scoped instance IDs
     and relog stability; original multi-member team restored on cleanup;
     10121/10132/10133/20800/20801/20802/23300-23303 consistency.
8. World clock lifecycle gates
   - Wall-clock progression rate, lock freeze/unlock resume, midnight wrap,
     crossing-aware type-26 wait, 20014 align and relog persistence; weather
     derivation and 20007 scripted trigger require additional official evidence.
9. Server-wait dedicated matrix
   - Types 3/6/31/41/52 satisfied/unsatisfied/persistence/duplicate checks
     (automated in test_server_waits.py; real-client spot check at one step each).
10. Gate 4 mechanics
   - Affinity 41012 step 41012003 quota preparation and gift consumption;
     Event=3 story letter 23002 on task receive; type 2 hand-in barrier/spend.
11. Remaining evidence-gated rows
   - Type 17 mode 2, 41 p2=0 (111001), 50 received-vs-read, 54/49 task-state,
     27/51 collection mapping: keep pending barriers until captured evidence.
12. Existing regression spot checks
   - Prologue, chests, red dots, guides, achievements, collection, shops and
     teleport flows only as targeted spot checks, not a full replay.

## Rules

- Use `tools/capture/checkpoint_manager.py` for complete snapshots and cloning.
- Never restore or clone over tester4 unless the owner explicitly asks.
- Classify each result as automated only, real-client verified or failed;
  never convert derived approximations into official verification.

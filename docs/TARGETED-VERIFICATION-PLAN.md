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
7. Persistence and reconnect
   - Interrupt during reward/finalization where feasible; login should replay
     the journal safely without duplicates or loss.
8. Existing regression spot checks
   - Prologue, chests, red dots, guides, achievements, collection, shops and
     teleport flows only as targeted spot checks, not a full replay.

## Rules

- Use `tools/capture/checkpoint_manager.py` for complete snapshots and cloning.
- Never restore or clone over tester4 unless the owner explicitly asks.
- Classify each result as automated only, real-client verified or failed;
  never convert derived approximations into official verification.

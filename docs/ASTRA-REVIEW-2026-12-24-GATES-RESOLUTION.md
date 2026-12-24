# Astra mandatory-gates review: resolution status (2026-12-24)

Reviewed commit: `f0b2919`. Follow-up fixes applied on
`feature/official-gameplay-systems` (branch only; main untouched). The review's
NO-GO verdict is respected: remaining evidence gaps and unverified real-client
items stay documented in `docs/ALPHA-READINESS.md`; this file records what was
implemented and automatically tested from the findings.

## P0 findings

1. **Client reports bypassing server predicates** - FIXED (core).
   `gateway.rs` now has `server_authoritative_action` + `action_authorized`.
   Main 10303 premature reports for types 3/6/18/20/26/31/41/42/52/53 are
   rejected with 1202 before mutation; side-task discovery also refuses
   unauthorized authoritative actions. Type 2 reports must be exactly 0->1 and
   spend atomically (strict parser, checked bag save with rollback).
   Remaining: dedicated premature-report tests for every wait type and side
   task path (new automated coverage not yet exhaustive).

2. **Parallel progression side tasks not evaluated** - FIXED.
   `progress_side_waits` evaluates persisted side tasks (e.g. 99988 parallel to
   41005) on login, main actions, shop/reply hooks and clock align events, with
   completion notifications and finalization. Dedicated natural chain replay
   through 11003 -> 41005 + 99988 -> 11004/11009 still needs the checkpoint-based
   replay recommended by the reviewer.

3. **Server-wait completions omitting rewards** - FIXED.
   `progress_main_with_finalize` wraps every main wait evaluation with the
   shared `finalize_finished_tasks` pipeline; side wait completions call it too.
   Login, action, shop, letter/gift and clock paths now finalize new finishes
   with rewards, ledger, successors and achievements. Exact reward-delta tests
   for 11002/600002 are still a verification gap.

4. **Finalization journal crash safety** - HARDENED.
   Journal creation now fails closed (returns 0, no grants); journal is retained
   unless bag, roster and progression saves all succeed; recovery reconciles
   drops even for already-claimed entries, does not duplicate successors, passes
   the main task to successor reconstruction, and keeps the journal on any save
   failure. Remaining: fault-injection coverage at every persistence boundary
   and fully checked returns from the legacy non-atomic save path.

5. **Temporary-team cleanup/source corruption** - FIXED.
   Cleanup derives from the accepted 0->1 action transition before progress
   reset and requires target type 6; stale 10132 clears only the exact requested
   owned story source after task/interval validation; expired map entries are
   removed at any stack depth without resurrection after story clear; 10108
   owned-team edits reject temporary/mismatched instances, duplicate members or
   slots, invalid slots and unowned characters. Five new Rust regression tests
   cover the reviewer's replay sequences (85 total Rust tests pass).

## P1 findings

6. **Clock alignment/time corrections** - PARTIAL.
   `world_sync_now` preserves fractional game-minute progress across polling;
   backward natural alignments do not trigger false wait completion; explicit
   20012 slip/lock remains server-directed and can complete a newly set time.
   Remaining: monotonic duration/wait activation boundaries, offline >12h
   crossings, lock-only reevaluation, and persisting anchor+side waits together.

7. **Type-2 replay/atomicity** - FIXED (within single-file guarantees).
   Strict cost parser rejects malformed/zero components, duplicate ids are
   aggregated, reports require progress exactly 1, bag save failure rolls back
   in-memory items and returns 1202. Remaining: true single-transaction commit
   across bag and task files.

8. **Gift quota and letter durability** - FIXED (main cases).
   Duplicate gift ids aggregate before validation; unknown gift rows rejected;
   quota uses persisted step index with `prepare_step_at`; letter delivery save
   happens before 23002 frames; replies require delivered letter and valid
   option and are immutable; letter list no fallback exposure. Remaining:
   cross-file quota/inventory transaction and a few pre-existing letter rows
   may need delivered-history fixtures.

9. **Case/map predicate scoping** - PARTIAL.
   `cases.rs` now blocks empty-successor terminal authorization, retains pending
   branch state, resolves ambiguous branches deterministically, and exposes
   `_with_changed` / `_with_frames` helpers for wait reevaluation. Remaining:
   gateway call sites for publish/deduce completion helpers and map/exit
   action-type/destination scoping need to be switched to those helpers.

## Verification run after fixes

- `cargo test --workspace`: **85 passed, 0 failed** (verify target dir).
- `tools/capture/test_integrated_gameplay.py --port 41002`: PASS across 30
  synthetic accounts.
- `tools/capture/test_server_waits.py`: PASS types 3/6/31/41/52 across 7
  `itestwait` accounts (wrong-letter undelivered reply now asserted rejected).
- `tools/capture/test_gate4_mechanics.py`: PASS affinity 42/53, Event=3 letter,
  type 2 atomic hand-in.

## Remaining before declaring Playable Alpha

- Run a checkpoint-based natural replay through 11002/11003/99988 branches with
  real client/recorded verification; keep the honest list of evidence-gated
  mechanics (type 17 mode 2, 41 p2=0, 50, 54/49, 27/51, weather, 20007 trigger).
- Add failure-injection tests for the finalize journal and cross-file quota
  save failure handling.

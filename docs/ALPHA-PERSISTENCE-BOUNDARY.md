# Alpha persistence boundary — account commit transaction

Status: decision, 2026-12-27, HEAD `919311a`. Documentation only; no code or
session behavior changes in this round.

Scope: the three-file transaction performed by `progression_net::commit` over
`prog_<account>.json`, `progress_<account>.json` (bag), and
`progress_<account>_chars.json` (roster). Out of scope: Vitality ticking (see
`docs/ONLINE-VITALITY-SAFETY.md`), session lifecycle, and unrelated account
side files.

## Decision

- **No local cross-file change is independently safe at this HEAD.** A
  commit-scoped journal or automatic recovery would need a shared account
  writer boundary that does not exist; adding it alone would let recovery erase
  another live session's acknowledged write. Treat this as a genuine
  architectural blocker, not an evidence gap.
- **Overlapping sessions stay allowed and unchanged.** Do not add account
  ownership, login rejection, a per-account session lock, or stale-snapshot
  rebase. Those are separate semantics and were not authorized by the
  Vitality deferral.
- **Two local hardenings are independently safe, but neither is cross-file
  atomicity:** (A) narrow `commit`'s error rollback to files this commit
  actually wrote and whose bytes have not changed since; (B) route
  `Progress::save_for` / `Progress::save` through `write_atomic`. Contract and
  tests below.
- The smallest sound cross-file unit is not local: an account-scoped writer
  gate over every writer of the three files, a redo journal for `commit`, and
  single-owner data directory enforcement, introduced together. Until then,
  do not add a journal, startup recovery, or login recovery for `commit`.

## Boundary at HEAD

- `progression_net::commit` (`progression_net.rs:376-436`) snapshots the three
  files, writes bag (only if `bag_changed`), then roster, then state last;
  restores snapshots on an `Err`; updates `ctx` and appends frames only after
  all writes succeed.
- `write_atomic` (`progression.rs:1198-1236`) gives per-file rename atomicity
  and a `.bak`, not isolation between snapshots or across files.
  `State::save` (`progression.rs:1447-1451`), `save_roster_file`
  (`progression.rs:1778-1782`), and `save_bag` (`progression.rs:1785-1790`)
  use it. `Progress::save_for` / `Progress::save` (`progress.rs:69-94`) still
  use raw `std::fs::write`.
- The three files have writers outside `commit`:
  - state: 43 `pstate.save` sites in `gateway.rs`, `systems_net.rs:263`, and
    the finalize paths at `gateway.rs:8329-8345` / `8367-8450`;
  - progress/bag: 23 `save_progress` call sites in `gateway.rs` plus `save_bag`
    calls from gateway/finalize;
  - roster: `save_roster_file` plus gateway `save_roster`
    (`gateway.rs:9315-9319`, raw `std::fs::write`).
  The existing `txn_<account>_finalize.json` journal
  (`gateway.rs:8184-8191`) writes a fixed `.json.tmp` without fsync and is
  recovered on login (`gateway.rs:4978`); it is not a safe template to
  generalize.
- Concurrency is real: `#[tokio::main]` is multi-threaded (`main.rs:34`) and
  each TCP connection is a separate `tokio::spawn(session)`
  (`gateway.rs:2795-2800`). There is no shared per-account lock, revision, or
  generation; connections mutate and save private `State` snapshots.
- Other account files (`ach_*`, `chars_*`, `wallet_*`, `team_*`, mail,
  collect, unlock) are outside this three-file boundary and use independent
  saves, many non-atomic. This document does not make them transactional.

## Failure classes

| Class | Current guarantee | Local step |
| --- | --- | --- |
| Ordinary I/O error during `commit` | In-process rollback of the three files, best effort (`restore` ignores errors); may rewrite files whose save failed or that another connection changed. | Contract A below. Still not safe against interleaving. |
| Process crash mid-`commit` | Each file is whole; the set can be partial. State last keeps the claim ledger from being lost, but bag/roster can contain grants for an unclaimed reward; a retry can duplicate them. | Blocked: needs the shared writer boundary. |
| Overlapping sessions | Last full snapshot wins; stale fields, claims, and rewards can be lost. Not fixed by any persistence-only change. | Explicit non-goal; no session changes. |
| Two server processes on one data dir | Unguarded today; shared `.bak` paths, the finalize journal's fixed temp, and full-file saves already race. | Startup recovery would be unsafe; requires exclusive data-dir ownership first. |

## Why a commit-scoped journal is blocked

Concrete interleaving that a journal around `commit` alone does not survive:

1. Connection A enters `commit`, writes a durable journal containing either
   its before-set (undo) or after-set (redo), then writes bag.
2. Connection B, still connected for the same account, takes a gateway path
   (for example `pstate.save` at one of the 43 sites, `save_progress`, or
   `finalize_finished_tasks`) and writes the same state/progress file; B
   returns success to its client.
3. The process crashes.
4. Recovery rolls forward A's after-set (or back to A's before-set). Either
   direction replaces B's acknowledged bytes with bytes chosen before B's
   write. The same happens if recovery runs at login while another session is
   live or has its own commit in flight.

Other blockers:

- Two concurrent `commit` calls are possible on the multi-threaded runtime.
  One journal path per account races; unique journal files have no ordering,
  and both cannot be recovered to a consistent serial outcome without a
  revision/generation.
- A content-hash "file unchanged since journal" guard is not a sound
  replacement: a foreign write with identical bytes passes it (ABA), and under
  ordinary overlap it degrades to no recovery rather than cross-file
  atomicity.
- Recovery before the listener starts still assumes one server owns the data
  dir. No such enforcement exists; the existing finalize journal shows the
  in-process/login-recovery race rather than solving it.

## Unblock contract (must land together; not authorized now)

A redo journal for `commit` is reviewable only when all of these hold:

1. **One account-scoped writer gate** covers every writer of the three files
   for its whole read-modify-write: `State::save`, `Progress::save_for` /
   `save`, `save_bag`, `save_roster_file`, gateway `save_roster`,
   `save_progress`, `systems_net`'s save, and finalize/recovery paths. `commit`
   holds the gate across snapshot → journal write/fsync → all three writes →
   journal removal. Internal unlocked variants avoid recursive locking.
2. **Recovery runs only at process startup**, under the same gate, before the
   gateway listener accepts connections; it must not run per login or per
   request. If a journal is present for another reason, fail closed and retain
   it.
3. **Single-owner data directory** for the server lifetime, enforced before
   recovery (exclusive lock or fail startup). Two processes sharing a data dir
   are not supported by this contract.
4. **Journal semantics:** version + account + per-file before/after bytes (or
   hashes); created atomically and fsynced before the first payload write;
   removed only after all three writes return `Ok`. Recovery re-applies the
   complete after-set idempotently, including unchanged progress when
   `bag_changed = false`. A mismatch is retained and logged, never overwritten
   or deleted.

Acceptance tests before any implementation is accepted (Rust, no live ports):

- Inject a stop after journal creation, after bag, after roster, and after
  state (before journal removal). Recovery yields exactly the old set or the
  new set for all three files; a second recovery is a no-op.
- Crash during recovery; recovery still converges and leaves one clean journal
  outcome.
- Pause A inside `commit` after its journal is durable; let B persist through
  the gateway path; simulate the crash. Recovery must not replace B's
  acknowledged bytes, and the test must fail for naive redo/undo journals.
- Two threads call `commit` for the same account concurrently; final files are
  one complete transaction, never a mix; gate is held across the whole
  transaction.
- Finalize-journal interleaving: `finalize_finished_tasks` / recovery during an
  in-flight `commit` cannot interleave the three file writes.
- Starting a second process on the same data dir fails before recovery.
- Existing `commit_failure_*` and Vitality rollback tests remain green.

## Allowed local contract (independently safe; not cross-file)

### A. Rollback guard in `commit`

Change: remember which writes returned `Ok`. Restore only those files. Before
restoring a file, read its current bytes; restore only if they equal the bytes
this commit wrote (if that is unavailable or differs, skip and log). Never
restore a file whose save failed: `write_atomic` returns `Err` only before a
successful rename, so the target was not changed by this attempt. Keep
`commit` returning `false`, leaving `ctx`/frames untouched, and keep existing
success ordering.

Tests:

- Existing `commit_failure_rolls_back_bag_and_state_without_emitting_frames`,
  `commit_failure_on_state_save_restores_bag_and_skips_daily_progress`, and
  `item_use_vitality_commit_failure_rolls_back_bag_and_state` pass unchanged.
- Bag failure leaves the progress file untouched (no pointlessly rewriting its
  snapshot; use a test failpoint around `save_bag`).
- After a successful bag write, inject a foreign progress write, then fail
  roster; rollback leaves the foreign bytes and logs the skip.
- State failure does not write the state path during rollback; only previously
  successful, unchanged files are restored.

Limits: this narrows ordinary-error collateral damage and a rollback race. It
does not make rollback atomic or solve crash consistency, stale snapshots, or
overlapping sessions; say so in the commit message and tests.

### B. Atomic single-file `Progress` saves

Change: serialize first, then call `progression::write_atomic` in
`Progress::save_for` and `Progress::save`, preserving the existing warn-on-error
behavior. Do not add a journal or recovery.

Tests:

- `save_for` then `save_for`: current file parses as the second value, `.bak`
  parses as the first, and no `*.tmp*` remains (same for `Progress::save`).
- Concurrent `save_for` calls from multiple threads always leave parseable
  JSON, with unique temp names (the process-unique counter in `write_atomic`).
- Existing `Progress::load_for` callers (bag, progress, tests) round-trip
  unchanged; `save_bag` still preserves non-`items` fields.

Optional, same single-file class: route `gateway::write_finalize_journal`'s
fixed `path.with_extension("json.tmp")` through `write_atomic` so two
concurrent finalizes cannot share one temp file and the journal is actually
synced. This improves that journal's durability only; its login-time recovery
and concurrent-session overwrite behavior remain as documented above and must
not be cited as closing this boundary.

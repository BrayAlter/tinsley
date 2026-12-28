# Checkpoint safety (file backend)

Scope: file-backend account checkpoints in the Blueprint backend
(`crates/tinsley-blueprint/src/api_archive.rs`) and the development CLI
`tools/capture/checkpoint_manager.py`. Checkpoints are directories under
`data/checkpoints/<name>/` (manifest + `SHA256SUMS.txt` + `files/`). Historical
captures and protected evidence remain private, are excluded from distribution,
and are never modified or deleted by these paths.

This document describes what the offline/quiescence gate, the cross-process
lock, and restore rollback actually guarantee — and what they do **not**
guarantee. Do not read it as crash-atomicity or multi-file transaction claims.

## 1. Offline / quiescence gate

Checkpoint **create, clone and restore** are offline-only operations in both
implementations. The gate probes the configured loopback TCP ports for the game
gateway (default `41000`) and recorder gateway (default `40000`):

- **Blueprint**: `gateways_off` in `api_archive.rs` runs for
  `POST /api/archive/checkpoints`, `POST /api/archive/clone` and
  `POST /api/archive/restore` (create is gated as of Phase III G2; previously
  only clone/restore were). If either port accepts a TCP connection the request
  fails with `409 CONFLICT` and `game gateway must not be listening
  (game_gate:<bool>, recorder_gate:<bool>)`.
- **Python CLI**: `gateways_off(args)` in `checkpoint_manager.py` probes the
  same ports (`--game-gate-port` / `--recorder-gate-port`, defaults from
  `TINSLEY_BLUEPRINT_GATE_PORT` / `TINSLEY_BLUEPRINT_RECORDER_GATE_PORT`, else
  `41000` / `40000`; `0` disables the probe). It refuses `create`, `clone` and
  `restore` with a non-zero `SystemExit` before any checkpoint directory or
  backup artifact is created. `--allow-online` is the only override; it prints
  a `WARNING: --allow-online ...` line to stderr and is unsafe with an active
  server. `delete` is not port-gated (it only removes checkpoint directories,
  never account saves) but does take the cross-process lock.

### Why the gate is required

A port check only proves that nothing was listening at probe time. It does not
freeze the filesystem: a game server or recorder process can be started between
the probe and the writes, can still be flushing save files after its listener
closed, or can be writing `.json`/`.json.bak` files concurrently. The lock in
§2 only excludes other Blueprint/Python checkpoint tooling — it does **not**
exclude the game server. Manual quiescence is therefore required:

1. Stop the game server and recorder (`/api/services/{id}/stop` with typed
   confirmation, or the normal process shutdown) and wait for the processes to
   exit — do not kill a server mid-save.
2. Confirm both gateway ports are closed (the gate does this) and that no
   save/flush is still in progress.
3. Run the checkpoint operation while services stay stopped.

### Check ordering

Both implementations order checks so deterministic local refusals happen before
network probes, and the network probe happens before any artifact:

1. Name/account/confirm validation, role and protection checks.
2. Pending finalize journal (`txn_<account>_finalize.json`) refusal, existing
   checkpoint name refusal, source checkpoint/manifest/SHA256SUMS/JSON
   validation (for clone/restore).
3. Gateway port probe (`gateways_off`).
4. Cross-process lock acquisition (§2). If busy, refuse (Blueprint 409, Python
   `SystemExit`) — no waiting, so the two never interleave and cannot deadlock.
5. Under the lock: re-check the pending journal, re-validate the source
   checkpoint (clone/restore), read/validate captured JSON, refuse an existing
   target directory, then create the pre-restore/pre-clone checkpoint (if the
   target already has saves) and write targets.
6. Post-write verification / source-unchanged verification, then release locks
   and append the audit entry (Blueprint).

Refusals at steps 1–2 create nothing. A port refusal (step 3) does not create
the checkpoints directory. Failures after step 4 may leave an *empty*
`data/checkpoints/` directory and a partially written `pre_restore_*` /
`auto_pre_clone_*` checkpoint only in the documented interruption cases (§3);
Blueprint removes the partial checkpoint directory when checkpoint creation
itself fails.

## 2. Cross-process advisory lock

`create`, `clone` and `restore` in Blueprint and `create`, `clone`, `restore`
and `delete` in `checkpoint_manager.py` take the same cross-process advisory
lock:

- **Location**: `<data>/checkpoints/.checkpoint.lock/` (a directory; hidden
  from Blueprint list/inspect/verify and Python list/validate).
- **Owner metadata**: `<lock>/.checkpoint.lock/owner.json`:
  `{"pid": <os pid>, "host": "<lowercased hostname>", "acquired_ms": <epoch ms>,
  "token": "<random hex>", "tool": "tinsley-blueprint" | "checkpoint_manager"}`.
- **Acquire**: atomic `mkdir`/`create_dir` of the lock directory, then write
  `owner.json`. This is non-blocking: if another live operation holds the lock,
  Blueprint returns `409 CONFLICT` (`checkpoint lock busy: another checkpoint
  operation is in progress (pid ... on host ... since ...); retry after it
  finishes, or remove the stale lock directory data/checkpoints/.checkpoint.lock
  manually if no such process exists`) and Python exits with the same message.
  There is no spin-wait, so there is no deadlock between Blueprint and Python.
- **Release**: Rust `CheckpointLock` releases in `Drop`; Python releases in a
  `finally` block. Both run on success, ordinary errors, Rust panic/unwinding
  and Python `KeyboardInterrupt`. Release reads `owner.json` and only removes
  the lock if its `token` matches, so a process whose lock was reclaimed as
  stale never deletes a newer holder's lock.
- **Stale handling**:
  - owner is a live same-host PID → lock is respected (never stolen early);
  - owner is a dead same-host PID → stale, reclaimed immediately;
  - `owner.json` missing/unreadable → treated as busy for a 60 s grace period
    (measured from the owner file mtime, else the lock directory mtime), then
    reclaimed;
  - readable owner older than 12 h → reclaimed as a last resort (covers PID
    reuse/reboot where the dead-PID check cannot identify the holder);
  - fresh unreadable/corrupt metadata fails closed ("busy").
  Reclaim is an atomic rename to `.checkpoint.lock.stale.<pid>.<hex>` followed
  by deletion; only one contender can rename the stale lock, so a fresh lock is
  not deleted by a loser.

### What the lock does not cover

- It is advisory: only these two tools take it. Manual edits, other scripts,
  older binaries, or filesystem tools can still write concurrently.
- It is a same-host, local-filesystem lock. It is not a distributed lock and
  network shares are not supported.
- **Active game server / recorder writes and flushes are not blocked by the
  lock.** Only the offline gate (§1) addresses those; with an active gateway or
  a server mid-flush, mixed/old-new target files are possible even while the
  lock is held.
- Developer Mode player-state edits (`api_players.rs`) create their own
  `auto_pre_dev_edit` checkpoint under the in-process store lock and their own
  gateway check; they do not take this cross-process lock.
- A live operation taking longer than 12 h can have its lock reclaimed. A PID
  reused by an unrelated process after a crash can make a dead lock look live;
  remove the stale lock manually only after confirming no checkpoint operation
  is running.
- A crash between lock directory creation and `owner.json` write leaves an
  unreadable lock that blocks other operations for up to 60 s.

## 3. Restore interruption, guarantees, and recovery

Both implementations stage and validate every source file and its JSON before
touching a target. Blueprint also verifies the source checkpoint before and
after the writes and re-verifies it under the lock. Blueprint restore creates
an automatic `pre_restore_<account>_<ms>` checkpoint (clone creates
`auto_pre_clone_<target>_<ms>`) when the target already has save files; Python
copies existing target files into
`data/checkpoints/_rollback/<account>_<stamp>/` before writing and refuses to
restore/clone when `--replace` is absent and files exist. Neither creates a
named `pre_restore` checkpoint in Python.

### Interruption signatures

| Interruption point | On-disk signature | What is guaranteed | What is not guaranteed |
|---|---|---|---|
| Before pre-restore/pre-clone checkpoint (during validation/planning) | No `pre_restore_*`/`auto_pre_clone_*` directory, no `_rollback` entry (Python), target saves unchanged | Target bytes unchanged; source checkpoint unchanged; refusal names the reason | Nothing; simply fix the cause and retry |
| During pre-restore/pre-clone checkpoint creation | Partial `pre_restore_*`/`auto_pre_clone_*` directory without valid manifest/verification, or (Python) partial `_rollback/<account>_<stamp>/`; target saves unchanged | Target bytes unchanged. Blueprint removes a checkpoint directory it failed to build on an in-process error (Python leaves the partial `_rollback` backup directory) | A hard kill may leave an unverifiable `pre_restore_*` checkpoint or partial `_rollback` directory; verify before using it and treat as unusable if verification fails |
| After pre-checkpoint/backup, before target writes | Complete verified `pre_restore_*` checkpoint and/or `_rollback/<account>_<stamp>/` exists; targets byte-identical to before | Previous state is fully recoverable from the pre-restore checkpoint (Blueprint) or `_rollback` directory (Python) | Nothing was written yet; retry or use the pre-restore artifact |
| Mid multi-file write (error, `KeyboardInterrupt`, hard kill, power loss) | Some targets have new bytes, some old (hard kill); `pre_restore_*` checkpoint and/or `_rollback` backup present; leftover `.*.tmp.<pid>.<seq>` (Blueprint) or `*.tmp` (Python) files possible; stale lock possible | Each individual file is replaced atomically (temp in the same directory + fsync + rename in Blueprint; write + `replace` in Python), so a single file is not left half-written by these paths. On an in-process error/abort both implementations attempt rollback (Rust on any write/verify error; Python also on `KeyboardInterrupt`). The pre-restore state survives in the pre-restore checkpoint or `_rollback` backup | Multi-file atomicity: a hard kill/power loss can leave a mixed old/new target set; rollback may fail; temp files may remain; no crash journal or automatic recovery runs |
| After writes, before/during audit | Targets contain checkpoint state; `pre_restore_*` checkpoint and `_rollback` backup exist; Blueprint audit may have no `archive.restore` entry (audit is appended after locks are released) | Target bytes match the checkpoint (post-write byte verification and source-unchanged verification passed before audit in Blueprint; Python verified written bytes before returning) | Audit log may be missing the successful action; reconcile from the API response / checkpoint list |
| During rollback | Error/`SystemExit` message contains `rollback failed` (Rust) or `ROLLBACK FAILED` (Python); some targets restored, some removed/new; pre-restore checkpoint / `_rollback` backup still present | Rollback attempts every already-written target in reverse order and reports failures instead of hiding them | Rollback is best-effort: disk errors, permission failures, or path conflicts during rollback leave targets missing or partially restored; manual recovery is required |
| Stale lock after crash | `.checkpoint.lock/` remains with a dead PID or unreadable metadata | Dead same-host PID, aged unreadable metadata (>60 s), or >12 h locks are reclaimed automatically | PID reuse, host mismatch, or fresh corrupt metadata can require manual removal after confirming no operation is running |

### Guarantees (summary)

- Per-file atomic replacement (temp file in the target directory, `sync_all`
  + rename in Rust; temp + replace in Python). This is **not** a multi-file
  transaction and the parent directory is not fsynced.
- Source checkpoint verification before planning, under the lock, and after
  writes (manifest, SHA256SUMS, per-file SHA-256/size, JSON validity, unlisted
  files); a source changed or deleted by a concurrent tool causes refusal or
  rollback.
- Pre-restore state capture before any target write (Blueprint `pre_restore_*`
  checkpoint; Python `_rollback/<account>_<stamp>/` backup).
- Best-effort rollback of already-written targets on in-process errors/abort;
  clear error text when rollback fails.
- Cross-process exclusion of Blueprint/Python checkpoint operations while the
  lock is held; busy refusals create no artifacts and cannot deadlock.
- Offline gate refusal before any artifact while game/recorder gateway ports
  are open.

### Not guaranteed

- Power-loss/crash durability between per-file fsync/rename and directory
  metadata (no directory fsync, no write-ahead journal, no multi-file commit).
- Whole-restore atomicity: a hard kill or power loss during the write loop can
  leave some files at the new state and others at the old state.
- Successful rollback: if rollback itself fails (disk error, permission change,
  target replaced by a directory, temp-file creation failure), targets can be
  left missing or partially updated.
- Safety against a concurrent writer, active game server/recorder, or delayed
  save flush — the lock does not block these; only manual offline quiescence
  does.
- Automatic stale-lock recovery in every case (PID reuse, host mismatch, fresh
  corrupt metadata).
- Preservation of audit entries for interrupted operations (audit is written
  last and may be absent).
- Cleanup of `.tmp` / partial files after a hard kill.

### Manual recovery procedure

1. **Stop writers.** Stop the game server and recorder and confirm both gateway
   ports are closed (the offline gate reports them). Confirm no Blueprint or
   `checkpoint_manager.py` operation is running.
2. **Clear a stale lock if present.** Inspect
   `data/checkpoints/.checkpoint.lock/owner.json`. If its PID is not running
   (and not the current operation), remove the directory
   `data/checkpoints/.checkpoint.lock/`. Never remove it while a live process
   holds it.
3. **Validate sources before using them.**
   - Blueprint: `POST /api/archive/checkpoints/{name}/verify` (or
     `GET /api/archive/checkpoints/{name}` / list).
   - Python: `checkpoint_manager.py --checkpoints-dir <dir> validate <name>`.
   - Do not restore from a checkpoint whose verification fails.
4. **Recover Blueprint state from the pre-restore checkpoint.** Restore
   responses name `pre_restore_checkpoint` (`pre_restore_<account>_<ms>`); clone
   responses name `pre_checkpoint` (`auto_pre_clone_<target>_<ms>`). After
   confirming it verifies clean, restore it back onto the original account:
   `POST /api/archive/restore {"checkpoint":"<pre_restore_name>","account":"<account>","confirm":"RESTORE"}`
   or `checkpoint_manager.py restore <pre_restore_name> --account <account>`.
   That restore creates its own pre-restore checkpoint of the current partial
   state before writing, so the partial state is not lost.
5. **Recover Python state from `_rollback` or by re-running restore.**
   - Option A (manual bytes): list `data/checkpoints/_rollback/<account>_<stamp>/`
     (created before the failed restore) and copy its files back over the
     target account files. `_rollback` is ignored by `list`/`validate`.
   - Option B (idempotent convergence): after step 3 validates the source
     checkpoint, re-run `checkpoint_manager.py restore <checkpoint> --account
     <account>`; it stages/validates everything, backs up the current partial
     state into a new `_rollback/<account>_<stamp>/`, and writes the checkpoint
     state.
6. **Clean up ignored leftovers.** Remove leftover `*.tmp` /
   `.*.tmp.<pid>.<seq>` files only after confirming no operation is running;
   they are excluded from account selectors and checkpoint listings. Treat a
   partial `pre_restore_*` / `auto_pre_clone_*` directory that fails
   verification as unusable (quarantine, do not restore).
7. **Re-verify.** Run checkpoint validation/verify and re-inspect the desired
   account save JSON (and the other account files) to confirm the recovered
   state. Remember that a successful restore that was interrupted before audit
   may not appear in the audit log.

## 4. Tests covering these properties

- Rust (`crates/tinsley-blueprint/tests/archive_safety.rs`): create/clone/restore
  gateway refusal without artifacts; pending-journal ordering; lock busy refusal
  without artifacts and release on drop; stale dead-PID/live-owner/unreadable
  grace handling; race with eight threads (one holder); panic/unwind release;
  partial-write rollback and pre-restore checkpoint recovery procedure.
- Python (`tools/capture/test_checkpoint_manager.py`): gateway/recorder port
  refusal before artifacts; `--allow-online` warned override; lock busy refusal
  for create/clone/restore/delete and release on normal/exception paths; stale
  dead-PID reclaim; fresh unreadable metadata respected; `KeyboardInterrupt`
  abort between writes rolling back and releasing the lock; hard-kill partial
  state recovery via `_rollback` and via re-validated re-restore; rollback
  failure leaving partial state with `ROLLBACK FAILED` and lock release.

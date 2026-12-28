# G4 Live Concurrency and Crash Verification

Status: **executed, all checks passing** (run `ba72c929`, 2026-12-28, 88.7 s)
Harness: `tools/livecheck/g4_live_concurrency.py`
Evidence: `$HOME/tinsley-dev/g4-evidence/live/` (outside the repo, sanitized)

This verifies G4 concurrency and crash behavior against a **real live gated DB-mode
`tinsley-server`** (PostgreSQL schema version 5) rather than store-only tests. One
disposable database, `tinsley_g4_live`, is used; no other database is touched and
the harness refuses reserved database names (`tinsley_dev`, `postgres`,
`template0`, `template1`).

## What the harness does

Per run (`python3 tools/livecheck/g4_live_concurrency.py`):

1. Verifies `tinsley_g4_live` exists/owned by the migrator role (or creates it),
   runs `tinsley-db migrate` twice (second run must report `already_current`),
   `tinsley-db health`, and `tinsley-db schema-version` (must be schema 5).
2. Sets registration policy to `operator_only` via `tinsley-tools account policy-set`.
3. Copies `data/` into a fresh isolated stage under
   `<evidence>/stage/g4-live-<run_id>/data` (never serves `data/` directly).
4. Starts debug `tinsley-server.exe` with
   `TINSLEY_STORAGE_MODE=postgres`, `TINSLEY_ENABLE_G2_ACCOUNT_DB=1`,
   gate/http/account-api ports on loopback, `TINSLEY_SECOND_LOGIN_POLICY=takeover`
   (tests 1, 3-9) or `reject` (test 2).
5. Creates disposable accounts (`g4live<hex>`), seeds state through
   `tinsley-db g3-import-state`, and drives real protocol traffic through
   `tinsley-tools g4-session` (XOR/encrypted handshake, login, scripted app
   commands, coordination barrier files).
6. Inspects `game.*` / `ops.*` tables with `psql` and the DB state envelope via
   `tinsley-tools account state`; inspects server logs for rejection reasons.

Temporary `BEFORE UPDATE` triggers on `game.accounts` (scoped to the disposable
account UUID) are installed only in tests 6, 7a, 8a and 8b to inject failure or
latency, and are always dropped in `finally`. None remain after the run.

## Binaries used (and why)

Execution used the **debug** binaries from `target/debug`:

| binary | built (local) | notes |
| --- | --- | --- |
| `tinsley-server.exe` | 22:45:31 | newer than all server/store sources (gateway 22:43, g3 22:44) |
| `tinsley-db.exe` | 22:45:38 | newer than all store sources |
| `tinsley-tools.exe` | 22:59:49 | newer than `crates/tinsley-tools/src/main.rs` (22:59:44 stack-overflow fix) |

The harness previously defaulted to `target/release`. `cargo build --release -p
tinsley-server -p tinsley-tools -p tinsley-store` was attempted; the release server
rebuilt, but replacing `target/release/tinsley-tools.exe` failed with
`Access is denied (os error 5)` because two leftover processes from earlier work
hold the release binaries (`tinsley-server.exe` PID 34748, `tinsley-tools.exe`
PID 36972; both predate this run and were deliberately left alone). The existing
release `tinsley-tools.exe` (22:58:29) predates the `main.rs` fix, so it was not
trusted. The harness now defaults to `target/debug`; override with
`G4_LIVE_BIN_DIR=<dir>` (or set `G4_LIVE_USE_RELEASE=1` after killing the stale
processes and rebuilding release).

## Commands

```bash
cd <USER_HOME>/silver-palace-ps

# rebuild current debug binaries if needed
cargo build -p tinsley-server -p tinsley-tools -p tinsley-store

# full suite (writes report, per-run report, pass/fail matrix, logs, sessions)
python3 tools/livecheck/g4_live_concurrency.py

# subset (setup still runs; tests 1,3-9 share a takeover server, 2 gets a reject server)
python3 tools/livecheck/g4_live_concurrency.py --only 1,3
```

Exit code 0 means every check in every executed test passed. Secrets are read
from `$HOME/tinsley-dev/secrets/dev-secrets.json` inside Python only,
passed to children via environment variables (`TINSLEY_DATABASE_URL`,
`TINSLEY_MIGRATOR_DATABASE_URL`, `PGPASSWORD`, `TINSLEY_ACCOUNT_PASSWORD`,
`TINSLEY_G4_PASSWORD`) and never printed, logged, or written to evidence.

## Results (run `ba72c929`, DB `tinsley_g4_live`)

`overall_pass: true`; 9 tests (15 matrix rows including group rows 4/7/8), 75
checks, 0 failed.

| # | Scenario | Result | Key evidence |
| --- | --- | --- | --- |
| 1 | Takeover: two authenticated connections | PASS (8/8) | A and B both login-accepted (result 0); at B login session row `active` owned by conn 3/session B; A stays connected until its hold ends; A's disconnect logs `lease release: owned=false` and the row stays `active`; B's 20450 still answered `20451` |
| 2 | Reject: second connection | PASS (8/8) | B login refused with result `1805`, no `state_rev` bump, session owner stays A (same session id), A's claim succeeds afterwards (`20453`), claimed once, wallet3 = 5 |
| 3 | Forced stale mutation after takeover | PASS (7/7) | Old connection A sends 20452, gets no reply frame, connection closed; `state_rev` unchanged (2), not claimed, wallet3 0, `account_operations` 0; log shows `reason=session_superseded`; new session B unaffected |
| 4a | Concurrent achievement claim race | PASS (6/6) | A (old) pre-command rejected, B wins; one `20453` with `claimed_ids=[10101]`; wallet3 = 5; `state_rev` 2→3; repeat claim returns `20453` with no claimed ids, no reward, no rev bump |
| 4b | Concurrent welcome-mail claim race | PASS (6/6) | one `20605` (result 0, mail_id echo); row `claimed=true`; wallet3 = 7; repeat returns `20605` result 0, no reward, `state_rev` unchanged |
| 5 | Concurrent currency spend (shop 10402, price 1200) | PASS (6/6) | one `10403` (result 0, shop 1); wallet1 100000→98800 exactly once; bag 21206001 ×1; `shop_purchases["1"]=1`; `state_rev` 2→3 |
| 6 | Transaction failure before commit (BEFORE UPDATE trigger raises) | PASS (7/7) | no success frame, connection closed; `state_rev` unchanged; no partial rows (not claimed, wallet3 0, bag/ops unchanged); log `G3 gameplay commit rejected cmd=20452 reason=database_error`; lease released; after trigger dropped the retry claim commits once (rev 2→3, wallet3 5) |
| 7a | Process kill before commit | PASS (6/6) | server killed while backend in `pg_sleep` trigger; client closed without `20453`; kill left no durable mutation (`state_rev` 2, unclaimed, wallet3 0, no ops); lease row remained `active` after hard kill until restart takeover; restarted server accepted login and claim committed once (rev 2→3) |
| 7b | Process kill after commit | PASS (5/5) | `20453` returned and row committed; abrupt kill; state (claimed `[10101]`, wallet3 5, rev 3) readable from DB with no server; restart login + query + retry claim `20453` with no double reward (rev 3→3) |
| 8a | Commit succeeds, client killed before response (claim) | PASS (5/5) | client killed mid-commit, never received a frame; commit still landed (claimed, wallet3 5, rev 2→3); server logged `app reply write failed ... 10054`; retry claim idempotent, no double pay |
| 8b | Commit succeeds, client killed before response (shop buy) | PASS (5/5) | purchase committed once (wallet1 98800, bag ×1, rev 2→3); **retry after reconnect applied again**: wallet1 97600, bag ×2, `shop_purchases["1"]=2`, rev 3→4; `account_operations` 0 |
| 9 | Restart / recovery / reload | PASS (6/6) | claim + mail claim + shop buy in one session (`state_rev` 2→5, wallet1 98800, wallet3 12, bag ×1); abrupt kill; state persisted without server; restart login `20451`, retries `[10744,20453]` and `[20605]` idempotent (rev 5→5, wallet3 still 12); `ops.server_instances` grew to 10; new session `active` while connected, `released` after exit |

Filesystem audit: 0 account save files (`prog_*`, `achievement*`, `mail_*`, ...)
created under the stage — all account state stayed in PostgreSQL.

## Defects and limitations

### D1. No operation key / idempotency token on the gameplay protocol (open limitation)

The wire protocol carries no request/operation id, and the gateway commits with
`G3WriteOptions::default()`; `game.account_operations` received **0 rows in every
test**. Consequences observed live:

- Naturally idempotent operations are safe on retry: achievement claim (4a, 8a, 9)
  and welcome-mail claim (4b, 9) re-check their own state and do not double-pay.
- A retried **non-idempotent** request double-applies. In 8b, after a committed
  shop purchase whose response was lost with the client connection, the client's
  retry charged 1200 again and granted the item again (100000 → 98800 → 97600,
  bag 1 → 2, `shop_purchases` 1 → 2, `state_rev` 3 → 4).

Until an operation key is added to the protocol/store boundary, a client that
loses the connection after commit cannot safely retry non-idempotent commands.

### D2. Same-account concurrent mutations are serialized by the session lease (by design, limits test coverage)

Under `takeover` only the newest login owns `ops.account_sessions`. Two live
connections for the same account therefore do not both reach the store: the older
connection's next request is rejected at pre-command `verify_session` and the
connection is closed with no reply frame (tests 3, 4a, 4b, 5). The resulting
outcome is correct (one winner, one commit, no loss), but these live tests exercise
the **pre-command fence**, not two simultaneous commits racing inside PostgreSQL.
The store-level row-lock/session-revision fence remains covered by the store
concurrency tests.

### D3. Hard kill leaves the lease row `active` until takeover/expiry (observation, not a data defect)

`taskkill /F` on the server (7a) leaves `ops.account_sessions` in state `active`
for that account because no disconnect handler runs. There is no data loss: the
uncommitted transaction rolled back (backend terminated), the restarted server's
login took over the lease, and the claim then committed exactly once. Leases also
carry `lease_expires_at` for expiry-based recovery.

### D4. Reply "result" field is omitted on success (proto3), which affects scripted checks

`20605` and `10403` use `put_varint_field` (proto3 semantics): a zero result is
not encoded, so field 1 is absent on success and non-zero on failure. The harness
treats an absent field 1 as result 0 for those replies; any consumer inspecting
these bodies must do the same.

### Harness fixes made during this verification (no server/store changes)

1. Binary selection defaulted to the stale/locked release build; now defaults to
   current debug binaries (`G4_LIVE_BIN_DIR` / `G4_LIVE_USE_RELEASE` overrides).
2. Test 1 read the session row *after* B had already exited, so B's own release
   was misread as A releasing B's lease. Now read right after A exits and before
   releasing B's script; added a check that A's disconnect logs `owned=false`.
3. Tests 4b, 5, 8b, 9 parsed result field 1 with no proto3 default and compared
   raw reply-cmd lists exactly (extra push frames 10744/10404/10212/10217 made
   exact-list equality fail). Now result defaults to 0 and checks test membership
   of the success command.
4. Test 9 sampled the session row after the post-restart client had exited
   (`released`); now sampled while connected (`active`).
5. Test 8's commit poll allowed only 10 s. The G3 commit issues three `UPDATE
   game.accounts` statements (`next_motive_id`, `next_equip_id`, `state_rev`), so
   the injected `BEFORE UPDATE` trigger slept 3 × 4 s = 12 s and the commit landed
   just after the poll ended. Poll now allows 30 s and the per-statement sleep is
   2 s.
6. `main()` wraps each test so a harness exception is recorded as a failed test
   with sanitized detail instead of aborting the report.

## Evidence layout

All under `$HOME/tinsley-dev/g4-evidence/live/`:

- `g4-live-concurrency-report.json` (latest full report) and
  `g4-live-concurrency-report-ba72c929.json` (this run; `b0885beb` and `5c953a42`
  are the earlier smoke/partial runs)
- `g4-live-pass-fail-matrix.json` — per-test pass/fail, failed check names,
  limitations
- `harness-stdout.txt` — harness stdout for the run
- `logs/server-*.log` — sanitized server logs (login payloads redacted by the
  server; no secrets)
- `sessions/*.jsonl`, `sessions/*.script.json` — per-connection g4-session events
  and step scripts
- `stage/g4-live-ba72c929/` — isolated data stage with `provenance.json` (file
  hashes, source commit)
- `barriers/`, `tmp/` — coordination files and transient fixture envelopes (the
  importer deletes envelopes after import)

Secret safety: the harness redacts known secret values from all evidence files
before writing the report (`secret_occurrences_redacted_in_evidence: 0`, 291 files
scanned). Independent scan of 292 evidence text files found 0 occurrences of DB
role passwords and 0 `postgresql://` URLs. Report fields hold only account ids,
usernames, state summaries, and check details.

## Residual notes

- `target/release/tinsley-tools.exe` is still the pre-fix binary and is locked by
  leftover processes (PIDs 34748/36972). Kill them and rebuild release before
  using `G4_LIVE_USE_RELEASE=1`.
- `tinsley_g4_live` now contains disposable accounts from these runs; it is a
  dedicated throwaway database and can be dropped/recreated by the harness logic
  when needed.
- No commit was created; only `tools/livecheck/g4_live_concurrency.py` and this
  document were written by this task.

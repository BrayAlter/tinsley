# Phase III G2 Database and Account Foundation

Status: G2 implementation verified locally against an isolated PostgreSQL 17.12
development instance. This is not a public deployment, production cutover or
player-save migration. G1 remains the accepted baseline and the 415-test
baseline remains green; new tests were added rather than rebaselined.

Branch: `feature/phase-iii-persistence`
G1 baseline: `f94c48a43e5533e54e5c11c4de873e72314f7921`

## 1. Local PostgreSQL foundation

- Existing PostgreSQL installations were checked before installing: no
  binaries on `PATH`, no Windows service, no running postgres process, no
  listener on 5432/5433/5434/5435/55432 and no WSL distribution.
- PostgreSQL 17.12 portable Windows binaries were installed outside the
  repository at the local development root (`tinsley-dev`): archive SHA-256
  `a8cc32b7b87f849fe02f53a07a08f5f3fea1941bd607d347f1454e0502806a08`.
- Fresh cluster with `--data-checksums`, UTF8, locale C, SCRAM-SHA-256,
  `listen_addresses = '127.0.0.1'`, port `55432`, TLS off for loopback
  development only. No Windows service was registered.
- Secrets are generated random values stored outside the repository under
  `tinsley-dev/secrets/`; no credentials, URLs or tokens are committed.
- `tools/db/provision_dev.py` was created and refused-overwrite behavior was
  used; roles: `tinsley_migrator`, `tinsley_server`, `tinsley_blueprint`,
  `tinsley_backup`; database: `tinsley_dev`.
- `tools/db/detect_postgres.py` provides the documented read-only
  existing-instance detection baseline for future Launcher packaging.
- `tools/db/backup_restore.py` was exercised live against `tinsley_dev`:
  custom-format backup contained 258 TOC objects and 35 tables (34 migrated
  tables plus `public._sqlx_migrations`), 4 views and 4 sequences. The restore
  drill restored into a new `tinsley_g2_restore_*` scratch database, compared
  all 35 table row counts and the migration ledger, reported
  `verification_diffs: []`, and dropped the scratch database. No database was
  overwritten.

## 2. Shared `tinsley-store` crate

- New workspace crate using SQLx 0.8, Tokio, UUIDv7, Argon2id and rustls.
- Embedded forward-only migrations:
  1. `0001_schema.sql`: `game`, `access`, `admin`, `ops` tables, constraints,
     indexes, updated-at triggers, sequences and singleton seeds.
  2. `0002_views.sql`: security-invoker game views, online-session view,
     schema-version function and hash-chained audit append function.
  3. `0003_grants.sql`: least-privilege role grants and PUBLIC revokes.
- Applied to actual `tinsley_dev` as `tinsley_migrator`: schema version 3
  (34 schema tables, 4 views). Second migration run returned
  `already_current:true, applied_versions:[]`. Health check: `ok:true`,
  `schema_version:3`, `server_version:17.12`.
- Role enforcement verified against the real database: `tinsley_blueprint`
  can read game views and administer `admin` tables but is denied writes to
  game base tables and DDL; `tinsley_server` cannot run DDL; `tinsley_migrator`
  owns and migrates schema; `tinsley_backup` is read-only.
- Connection pool limits: configurable max connections (default 8), acquire
  timeout 2s, statement timeout 5s, lock timeout 1s, idle-in-transaction
  timeout 10s, application name `tinsley-store`.
- `tinsley-db migrate|health|schema-version` operational binary implemented;
  health checks never print URLs or passwords.
- Full contract: `docs/architecture/PHASE-III-G2-STORE-CONTRACT.md`.

## 3. Accounts, credentials and registration

Verified in the live database by `crates/tinsley-store/tests/` (31 tests):

- Immutable UUIDv7 `account_id`; protocol-compatible FNV-1a `role_id`;
  normalized ASCII usernames with case-insensitive uniqueness; reserved-name
  rejection.
- Argon2id PHC storage and verification (m=65536 KiB, t=3, p=1, 16-byte salt,
  32-byte output) off the async runtime; dummy-hash verification for unknown
  users; generic invalid-credential response; failed-attempt lockout/reset.
- Explicit registration only, never at login. Policies: `operator_only`,
  `invite_only`, `open`, `closed`; invite codes are random, hash-stored,
  single-use or bounded-use, expiring, and consumed atomically.
- Registration transaction covers account, credential, initial progress row,
  optional Welcome snapshot, audit row and idempotency record. Duplicate
  username, invalid/expired/exhausted invite, and idempotency conflict rolled
  back with no partial account, credential or entitlement. Same idempotency
  key and request returned the original response; concurrent retries created
  one account and one Welcome delivery.
- Welcome entitlement snapshots immutable template revision, sender, subject,
  body and attachments into `game.welcome_deliveries` with mail ids from
  `game.welcome_mail_id_seq` (start 900000001). Disabled template and
  `existing_account=true` create no automatic Welcome. One automatic
  entitlement per account is enforced by a partial unique index.
- Service clients use random `tsvc_` tokens stored only as hashes with scopes.
- Enrollment tickets (`tenr_`) are random, hash-stored, expiring, single-use
  and operator-issued; redemption sets a caller-chosen Argon2id credential,
  activates invited accounts and revokes existing sessions. No shared,
  default or derived password exists.
- Account status lifecycle (`invited`, `active`, `suspended`, `disabled`,
  `deleted`) implemented; suspend/disable/delete revoke active sessions.

## 4. Sessions and server database-mode authentication

- `tinsley-store` session commands implement server-instance registration and
  heartbeat, startup stale cleanup, leases, takeover or reject second-login
  policy, heartbeat/release and revision-fenced mutation
  (`fence_session_and_bump_revision`). Superseded, expired or stale-revision
  sessions fail with typed errors and cannot bump state or mutate.
- Server integration is explicitly gated behind all three flags:
  `TINSLEY_STORAGE_MODE=postgres`, `TINSLEY_ENABLE_G2_ACCOUNT_DB=1` and
  `TINSLEY_DATABASE_URL`; missing gate or unavailable/schema-mismatched
  database fails startup (exit 2/3) with no file-mode fallback. Default file
  mode is unchanged.
- `CS_Account_Login` verifies field-1 username and field-2 password against
  the store before any account state, mail push, UDP session, progress load or
  file side effect. Refusals return generic result 1805 and leave no side
  effects. Successful login uses canonical normalized account identity and the
  stored `role_id`, skips legacy file Welcome entitlement, and stores the
  session lease.
- Every subsequent authenticated app command verifies the session and
  throttles lease heartbeat before any handler runs. Superseded, expired,
  stale or inactive sessions are logged safely and closed before mutation.
  Reconnect command 10029 or any pre-login account command receives no state
  and requires fresh password login. Disconnect releases only the lease owned
  by that session id.
- Loopback-only account HTTP API (`/account-api/v1/...`) with service-token
  scopes covers invites, registration (DB policy driven, idempotency key),
  account read, credential reset/enrollment ticket redemption, status changes
  with confirmation token, and session revocation. Errors are generic; no
  hashes, tokens, passwords or database internals are returned or logged.
- Operator CLI `tinsley-tools account ...` provides service-client, invite,
  registration, status, credential reset/redemption, session revoke, policy
  and Welcome template commands, plus protocol-level `auth-smoke` using the
  stock gate handshake and encrypted envelope.
- Live isolated DB-mode smoke results (disposable account
  `<smoke-account-uuid>`, role id `<smoke-role-id>`): correct
  password accepted with `result=0, world_id=976` and matching role id;
  wrong password `result=1805`; unknown user `result=1805`; takeover allowed
  the second login and the old connection released nothing (owned=false);
  reject mode refused the second login with safe reason `session_active`.
  Startup gate failures exited 2/3 without leaking URLs or passwords; server
  logs contained none of the tested passwords. Both test servers were stopped.
- Server and account API tests: 317 server tests pass with and without
  database environment (database router test runs with live PostgreSQL when
  environment is set and skips with a clear message otherwise).

## 5. Track A file-backend safety gaps

- Blueprint checkpoint create now refuses while game or recorder gateway ports
  are open, before creating any directory or artifact; clone and restore also
  re-check the offline gate. Python checkpoint manager applies the same
  offline port gate by default with an explicit warned override.
- Cross-process advisory lock (atomic lock directory with owner metadata,
  token, PID/host, stale reclamation and RAII release) serializes both Rust
  Blueprint and Python checkpoint create/clone/restore/delete; busy attempts
  fail with conflict instead of interleaving writes.
- Restore interruption and recovery limitations are documented and tested:
  pre-restore checkpoint, per-file atomic writes, best-effort rollback,
  hard-kill/rollback-failure limits and manual recovery procedure.
- Historical captures with potential credential/key material remain excluded
  from distribution; G1 redaction remains in place; protected evidence was
  not modified or deleted.
- Verification: `cargo test -p tinsley-blueprint` 102 passed; Python
  `test_checkpoint_manager.py` 36 tests OK; `checkpoint_manager.py selftest`
  PASS.

## 6. Legacy migration foundation

- `tools/migration/legacy_migrate.py` provides read-only inventory, dry-run,
  reconcile and inspect commands with deterministic SHA-256 manifests,
  quarantine records and allowlists. It never writes inside `data/`, never
  imports into the database and generates no credentials.
- Observed read-only corpus at G2 baseline (28,767 examined files,
  774,911,761 bytes; source digest unchanged after rescan): 4,157 top-level
  files including 2,135 `.json`, 1,801 `.json.bak` and 221 other files.
- The 2,135 top-level JSON entries are explicitly NOT all player saves:
  91 account-owned canonical saves, 1,997 fixture saves, 38 authored
  datasets, 5 top-level QA artifacts, 4 unowned empty-token records,
  0 pending journals and 0 unknown JSON.
- Account union 884 (13 non-synthetic, 871 synthetic, 5 protected); candidate
  manifest 879 ready, 5 protected hold, 0 blocked; 773 shell/orphan accounts
  and 120 mail-only accounts reported separately.
- Quarantine 3,346 records: 4 blocking unowned records (`prog_.json`,
  `progress.json`, `ach_.json`, `newbie_.json`) plus 3,342 nonblocking backup
  or orphan side files. Reconciliation checks 11/11 passed. Default commands
  exit 0 with the four unowned records flagged for owner disposition;
  `--strict` exits 1 until disposition. No protected account or production
  data was migrated.
- Tests: 21 unittest tests OK. Details:
  `docs/operations/LEGACY-MIGRATION-FOUNDATION.md`.

## 7. Snapshot v2 and recovery foundation

- `tools/snapshots/snapshot_v2.py` implements versioned snapshot v2 with
  explicit account identity, schema version, kind/source/revision metadata,
  content-addressed payload files, exact sizes and SHA-256 checksums,
  complete manifest coverage written last and atomically, documented
  offline/quiescent single-account boundary, fail-closed validation, protected
  account handling, restore with pre-restore backup/rollback and post-write
  verification, and reconciliation.
- Tests: 50 unittest tests OK and `snapshot_v2.py selftest` PASS. Live
  isolated fixture cycle: created 6-file/7,939-byte snapshot, validated,
  inspected, reconciled, restored 6 verified files and reconciled again with
  all matches.
- PostgreSQL backup/restore is kept distinct from account snapshots. Full
  logical backup and restore drill live evidence is recorded in section 1;
  RPO/RTO remain unmeasured and provisional. No scheduling, retention,
  off-host/WAL/PITR claims are made.
- Details: `docs/operations/SNAPSHOT-V2-AND-RECOVERY.md`.

## 8. Workspace and protected-state verification

- `cargo test --workspace` with live database environment: 462 passed,
  0 failed (server 317; store 31; blueprint 102; policy 12; tools 0).
- `cargo test --workspace` without database environment: 462 passed,
  0 failed (database-dependent tests skip or use file mode); baseline 415
  preserved and exceeded by new tests.
- Python unittest suites: checkpoint 36, migration 21, snapshot 50,
  backup/restore 24, total 131 tests OK; checkpoint and snapshot selftests
  PASS.
- Secret scan over 492 working files against local generated secret values:
  0 hits. Protected data: 2,135 protected saves with 0 missing and 0 changed;
  1,734 durable evidence entries with 0 bad; fsck clean; bundle verify rc 0;
  remote backup refs empty; protected deployment binary hashes unchanged
  (`de527f7a...`, `7d807c18...`); protected tag `7779935...` intact.
- Repository remains public; no push, merge or deploy was performed.

## 9. Isolated G1 Alpha candidate and 910-task sweep

Candidate: release build from a clean detached worktree at G1 commit
`f94c48a43e5533e54e5c11c4de873e72314f7921`; server binary SHA-256
`2f810e38d042f1d39b4e5b5376e46c87d0f414807a3e6bd6e5c36d06ca79aa22`;
tools binary SHA-256
`9ecd3d31a9f0f5b7c39ad9c4ffae8393e53f8a17404de7c9a11704d62e9cf742`.
Dry-run preflight passed with dataset set SHA-256
`fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`.
A first full run under concurrent development load returned 805 passed,
45 not drivable, 58 not eligible and 2 failed (tasks 11001 and 11002 with
`missing 10304` replay-wait errors). A quiet pinned-binary smoke rerun of
exactly those two tasks passed both. The full rerun result is recorded below.

Final quiet full sweep (same pinned candidate binaries, same source data and
dataset set SHA-256):
`807 passed / 45 not drivable / 58 not eligible for client driver / 0 failed`
of 910 tasks, matching the preserved Phase II baseline counts. Report and
JSON evidence: `tinsley-dev/g2-evidence/alpha-g1-sweep-report-2.md` and
`alpha-g1-sweep-result-2.json` (work directory `alpha-g1-sweep-full-2`).
The earlier 2 failures were replay-wait timing misses under concurrent build
and agent load, confirmed by the both-passed smoke rerun and the clean full
rerun; no baseline task was reclassified or rebaselined.

Real-client login/refusal UI smoke requires the game client and manual owner
interaction; protocol-level stock handshake/envelope login and refusal smoke
was performed against the isolated database-mode server with disposable
credentials. No protected account, save, deployment or production service was
used.

## 10. Remaining limitations and unresolved items

- Transport security: the stock gate handshake is not an authenticated
  transport; loopback/isolated Alpha only. Account HTTP API is loopback-only
  and not TLS-terminated. Do not expose publicly.
- Stock client credential caching/logging was investigated at Phase III-A
  (documented Lua cache/log paths); password verification success alone is
  not public authentication readiness. Use disposable credentials and
  operator/invite policies until transport and client-storage gates pass.
- Exact official refusal result codes for bad password, inactive account and
  active-session rejection remain unresolved; G2 uses generic 1805 for all
  database-mode login refusals.
- No stock-client password change, registration, recovery or MFA UI exists;
  account management is operator/service API and CLI.
- Gameplay persistence remains file-backed in the gated G2 database account
  mode. Database gameplay persistence is G3 scope; no cross-backend
  transactional claim is made.
- Optional credential pepper is not implemented (`pepper_id` placeholder).
- Legacy migration has four blocking unowned records and five protected-hold
  accounts awaiting owner disposition; no production migration or credential
  enrollment was performed.
- Account snapshot v2 is single-account offline/quiescent only; PostgreSQL
  backup lacks scheduling, retention, off-host copies, WAL/PITR and measured
  RPO/RTO.
- Track A lock stale reclamation still has PID-reuse and crash-window limits;
  active server writers require the offline/quiescent gate.
- Full Launcher installer, account portal, Discord bot and Directory remain
  outside G2.

## 11. Evidence locations

- Local development root: `tinsley-dev` (outside repository) containing
  PostgreSQL binaries, `pgdata`, secrets, backups and G2 evidence reports.
- Legacy dry-run reports: `tinsley-dev/g2-evidence/legacy/`.
- Snapshot live fixture: `tinsley-dev/g2-evidence/snapshot-live-1/`.
- Backup/restore drill artifacts: `tinsley-dev/backups/g2-live-20261228/`.
- Sweep evidence: `tinsley-dev/g2-evidence/alpha-g1-sweep-*.json` and
  work directories `alpha-g1-sweep-full`, `alpha-g1-sweep-full-2`.
- Database schema contract: `docs/architecture/PHASE-III-G2-STORE-CONTRACT.md`.

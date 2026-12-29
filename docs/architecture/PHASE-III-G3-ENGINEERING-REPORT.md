# Phase III G3 Engineering Report

Status: G3 transactional gameplay persistence implementation and isolated
development verification complete. Local engineering milestone only: this
report does not authorize public deployment, production migration, production
cutover, push or merge.

- Branch: `feature/phase-iii-persistence`
- G2 accepted baseline: `47c5ad7237b7ea75719f723782be942f6cf40d84`
- G3 implementation commit: `d4ea50575cbe9c3aed10eee82afc3805c3bb49f0`
- PostgreSQL: 17.12 isolated local development instance, loopback `127.0.0.1:55432`, database `tinsley_dev`
- Schema version: 5 (migrations `0001` through `0005`)
- G3 evidence root: `$HOME/tinsley-dev/g3-evidence` and legacy tooling under `$HOME/tinsley-dev/g2-evidence/legacy-g3`

## 1. Scope delivered

- PostgreSQL is now the authoritative store for migrated mutable gameplay state
  in explicitly gated database mode: bag items, wallets, characters/roster,
  unique motives/equipment, team/gems, quest states/completions/claims,
  achievements, mail/Welcome state, operation identity and all named helper
  documents. No dual write and no per-account JSON fallback occur in DB mode.
- Migration `0004_g3_gameplay.sql` adds the relational G3 tables, constraints,
  indexes, triggers, named versioned `game.account_documents` domains,
  `game.account_operations` and least-privilege grants (schema version 4).
  Migration `0005_server_policy_reads.sql` adds read-only server SELECT on the
  active Blueprint reward-policy and economy configuration tables (schema
  version 5).
- `tinsley-store` exposes the contract API (`load_account_state`,
  `commit_account_state`, `load_welcome_notices`, `deliver_welcome_notices`,
  `load_admin_mail_for_account`, `import_account_state`, plus active
  reward-policy/economy document reads) and `tinsley-db g3-import-state`.
- Server DB mode implements the task-local G3 session context, helper-file
  redirection, pre-reply transactional commit with session lease/revision
  fencing, DB-backed Welcome/admin mail and DB-backed reward-policy/economy
  configuration reads. File mode behavior is unchanged.
- Blueprint database mode is explicitly gated and implemented for account read
  models/admin actions through the loopback server API, Welcome configuration,
  reward-policy/economy admin configuration and fail-closed unsupported file
  mutations.
- Legacy G3 migration tooling builds deterministic schema-version-1 envelopes,
  emits dry-run import plans matching the Rust importer CLI and reconciles
  source envelopes; protected and unowned records are excluded.

Detailed domain mapping: `docs/architecture/PHASE-III-G3-COVERAGE-MATRIX.md`.
Runtime operations: `docs/operations/SERVER-G3-DATABASE-MODE.md`,
`BLUEPRINT-DATABASE-MODE.md`, `LEGACY-MIGRATION-G3.md`.

## 2. G2 closure clarifications

- Table counts reconciled: G2 34 application tables plus
  `public._sqlx_migrations` = 35 backup inventory tables; at G3 closure the live
  database has 43 application tables plus migration metadata = 44 tables, with
  backup/restore matching 44/44 and `verification_diffs: []`.
- Executed versus skipped database tests are distinguished: env-enabled runs
  execute real PostgreSQL work (`tinsley-store` DB suites take seconds), while
  no-env runs return early with `SKIP:` and near-zero time. Both counts are
  recorded below.
- Replay-wait failure provenance and quiet rerun evidence remain preserved in
  `docs/operations/G2-CLOSURE-CLARIFICATIONS.md` and the G2 evidence directory;
  no status was reclassified.
- Session fencing at mutation boundaries: store commit validates lease,
  session id and `state_rev == lease.revision_seen` in the same transaction as
  gameplay writes; gateway commits before success frames and closes without a
  success frame on rejection. Evidence is recorded in section 3.
- The five protected-hold accounts (`<protected-hash-prefix-P01>`, `<protected-hash-prefix-P02>`, `<protected-hash-prefix-P03>`,
  `<protected-hash-prefix-P04>`, `<protected-hash-prefix-P05>`) and four blocking unowned records (`ach_.json`,
  `newbie_.json`, `prog_.json`, `progress.json`) remain protected/quarantined
  with sanitized inventory and recommended operator disposition in
  `docs/operations/G2-CLOSURE-CLARIFICATIONS.md`; none was deleted, repaired,
  reinterpreted, migrated or assigned credentials.

## 3. Verification evidence

### Schema, migration and recovery

- `tinsley-db migrate` as `tinsley_migrator`: migration 0004 applied 3 -> 4,
  migration 0005 applied 4 -> 5; second run `already_current:true`,
  `applied_versions:[]`; health `ok:true`, `schema_version:5`,
  `expected_schema_version:5`, PostgreSQL `17.12`.
- Backup at schema 5 with checksum/meta: 429,060-byte custom dump, SHA-256
  `e6bbd0e6cdfea25441bec699797028f50a6ce6c07b3d0e8700e883af4c26ee80`;
  restore drill into a new scratch database `status: PASS`, 44/44 tables,
  migration ledger 1..5 restored, `verification_diffs: []`, scratch database
  dropped. Evidence: `$HOME/tinsley-dev/g3-evidence/reports/`.

### Rust tests

- `cargo test --workspace` with real PostgreSQL env
  (`TINSLEY_TEST_MIGRATOR_URL`/`TINSLEY_TEST_SERVER_URL`/`TINSLEY_TEST_BLUEPRINT_URL`):
  490 passed, 0 failed. Breakdown: `tinsley-blueprint` 112 (including 7
  database-mode tests executed in 6.5 s), `tinsley-policy` 12,
  `tinsley-server` 323 (including the real-DB G3 commit/reload/superseded test),
  `tinsley-store` 43 (13 unit, 9 accounts, 12 G3 state, 4 schema/roles,
  5 sessions; DB suites 16+ s).
- `cargo test --workspace` without DB env: also 490 passed, 0 failed, but
  `tinsley-store` accounts/g3_state/schema_roles/sessions elapsed 0.00 s and
  blueprints database-mode elapsed 2.0 s (skip paths); these are not counted as
  database proof.
- Store G3 live tests cover migration/no-op/schema 5, role enforcement on new
  tables, fresh defaults, full domain/document round trip and `doc_rev`,
  constraint/validation rejections, injected-failure transaction rollback with
  zero partial changes, stale/superseded/expired/inactive fencing, concurrent
  commit serialization with loser fence conflict, idempotent operation replay
  and hash conflict, Welcome delivery/claim and admin mail read, and legacy
  import idempotency/account target requirement.
- Server G3 unit tests cover helper module redirection without files,
  boundary envelope shape, mail snapshot, process/config/account save path
  classification; the real-DB test initializes a live lease/session, commits
  through `g3::commit_boundary`, reloads after takeover and rejects the old
  superseded lease without changes.

### Python tests

146 passed, 0 failed:
- `tools/capture` checkpoint safety 36;
- `tools/migration` legacy foundation + G3 envelope tests 36;
- `tools/snapshots` snapshot v2 50;
- `tools/db` backup/restore 24.

### G3 legacy migration tooling evidence

Read-only build on the actual legacy corpus copy wrote envelopes and manifests
to `$HOME/tinsley-dev/g2-evidence/legacy-g3`: 28,767 source files /
774,911,761 bytes had unchanged source hashes after rescan; 884 accounts, 879
envelopes, 0 G3-quarantined envelopes, 5 protected holds and 4 unowned records
excluded. Plan listed 879 import commands, 0 protected accounts included;
reconciliation matched 879/879 with 6/6 checks passed. Quarantine inventory has
3,351 records (9 blocking), including the preserved unowned/protected records.
No credentials were generated and no database import was executed.

### Live DB-mode protocol smoke

Isolated stage copy `$HOME/tinsley-dev/g3-evidence/stage-smoke-1` with a
disposable DB account (never printed password), server in gated PostgreSQL mode:

- operator registration succeeded; `account auth-smoke` login accepted with
  matching role id before and after full server stop/restart;
- `tinsley-tools probe-battle` gameplay flow succeeded; PostgreSQL
  `game.accounts.state_rev` advanced 0 -> 8 and `game.account_progress` reported
  progress/progression present (`true|true`);
- restart login succeeded and advanced `state_rev` to 9, confirming committed
  state reload from PostgreSQL in a new server process/session;
- filesystem audit found 0 account save files before and after (no new account
  files in stage data); logs contained neither the disposable password nor the
  database password.
- Evidence: `$HOME/tinsley-dev/g3-evidence/live-smoke-report.json`,
  `live-smoke-server-a.log`, `live-smoke-server-b.log`.

### Protected-data integrity

- Protected top-level saves baseline: 2,135 checked, 0 missing, 0 changed.
- Durable historical evidence manifest: 1,734 entries checked, 0 bad.
- Protected deployment binaries `tinsley-server-7779935.exe` and
  `tinsley-tools-7779935.exe`: hash pins intact
  (`de527f7a...`, `7d807c18...`).
- `git fsck`: 0 errors; no Tinsley server/Blueprint/tools processes left
  running; protected tag `pre-blueprint-verified-7779935` and deployment
  references untouched.

## 4. Security and operational properties

- Database gates remain explicit (`TINSLEY_STORAGE_MODE=postgres`,
  `TINSLEY_ENABLE_G2_ACCOUNT_DB=1`, `TINSLEY_DATABASE_URL`); Blueprint DB mode
  requires `TINSLEY_BLUEPRINT_DB_MODE=1` and the least-privilege role URL.
  Misconfiguration fails startup/fails closed; no silent file fallback.
- Runtime roles retain least privilege: `tinsley_server` gets G3 game DML,
  operations/access/session rights and only read-only admin configuration/mail
  grants; `tinsley_blueprint` gets admin CRUD and read-only game views, no game
  writes; no PUBLIC grants; no runtime DDL.
- Passwords, tokens, connection URLs and raw request bodies are not logged;
  development secrets remain outside the repository under
  `$HOME/tinsley-dev/secrets`.
- Auth/session rules unchanged: Argon2id password verification, lockout,
  explicit registration/enrollment, second-login takeover/reject policy,
  one active lease and revision fencing.
- No push, merge, deployment, production migration, protected save migration
  or service restart was performed.

## 5. Limitations and remaining gates

- The 910-task isolated quest sweep and most file-mode capture suites are
  pinned to file-mode account login and were not rewritten for database
  credentials in G3. Representative protocol gameplay was verified live with
  `probe-battle`; full quest/gameplay regression parity in DB mode and real
  client testing remain required before any public cutover.
- A live-socket forced stale-session mutation was not separately injected; the
  same-transaction fence is verified by real-DB store stale/concurrent tests
  and the server real-DB commit test, and the gateway commit-before-reply path
  is wired before every success frame.
- Blueprint database mode still has process-local Welcome drafts until
  activation, file-backed local admin auth/audit, and fail-closed unsupported
  operations (`503 DB_MODE_UNAVAILABLE`) for local checkpoint/dev edits/bulk
  mail send. Blueprint account mutations require loopback server account API
  URL plus scoped service token.
- Actual legacy data import has not been executed against `tinsley_dev`; the
  migration tool is read-only/dry-run proven and the Rust importer is verified
  with synthetic/repeatable envelopes. The four unowned records and five
  protected-hold accounts require explicit owner disposition before any import.
- A database with new committed gameplay writes cannot be safely rolled back to
  an older JSON snapshot without reconciliation; this remains a documented
  cutover limitation, not a dual-write promise.
- G4-G7 work (full gameplay migration/cutover verification, real-client
  acceptance, operational hardening and eventual production gate) remains
  future work. G3 stops at the G3 acceptance gate.

## 6. Next sequence

1. Owner review and acceptance of G3 commit `d4ea50575cbe9c3aed10eee82afc3805c3bb49f0`.
2. Extend quest/gameplay regression and real-client test harnesses to the
   gated database mode with disposable accounts, preserving accepted file-mode
   behavior and evidence.
3. Perform operator disposition of the four unowned records and five
   protected-hold accounts before any migration plan includes them.
4. Proceed to G4 only on explicit owner authorization; do not push, deploy,
   migrate protected saves or cut over production without authorization.

# Server G3 Database Gameplay Mode

Status: G3 transactional gameplay persistence in the isolated development
environment (schema version 5). This document describes the server runtime
behavior when the PostgreSQL gate is enabled; file mode remains the default and
is unchanged.

## 1. Configuration gates

Database gameplay mode requires all G2 database gates plus the normal data
directory:

| Variable | Value | Purpose |
|---|---|---|
| `TINSLEY_STORAGE_MODE` | `postgres` | Explicit backend choice (no silent fallback) |
| `TINSLEY_ENABLE_G2_ACCOUNT_DB` | `1` | Explicit account/database enable flag |
| `TINSLEY_DATABASE_URL` | PostgreSQL URL using `tinsley_server` | Least-privilege runtime connection |
| `TINSLEY_DATA_DIR` | Isolated stage data directory | Static authored datasets only |
| `TINSLEY_SECOND_LOGIN_POLICY` | `takeover` (default) or `reject` | Second-session policy |
| `TINSLEY_LEASE_SECS` | `1..=86400`, default `300` | Session lease length |
| `TINSLEY_ACCOUNT_API_PORT` | optional loopback port | Server-owned admin/account API |

Startup validates the gate and schema version before listening. Gate
misconfiguration exits with status 2; PostgreSQL/schema/startup failure exits
with status 3. URLs, tokens and passwords are never logged. Runtime role
`tinsley_server` has game DML, session/ops/access rights and read-only
`admin` access limited to Welcome configuration, mail delivery rows and the
active reward-policy/economy configuration tables.

## 2. Session context and login lifecycle

Each connection future is wrapped in a task-local `g3::SessionHandle`
(`crates/tinsley-server/src/g3.rs`). The handle is inactive until a database
login succeeds:

1. Existing G2 password verification/lease acquisition runs
   (`Store::login_with_password` with Argon2id, lockout and second-login
   policy).
2. `g3::init_session` loads one G3 envelope through
   `Store::load_account_state(account_id)`, loads active reward-policy and
   economy configuration documents, reads Welcome/admin mail rows,
   delivers due automatic Welcome notices and loads helper/mail cache data.
3. Runtime structs (`Progress`, `progression::State`, achievements, mail state,
   roster, team/gems, chars/wallet and helper documents) are populated from the
   cache. No per-account JSON save is read or written.
4. If state/config/mail loading fails, login fails closed with no lease left
   owned and no success frame.

The G3 envelope (`schema_version` 1) is decomposed by `tinsley-store` into the
G3 relational tables and named versioned documents from migration `0004`; it
is not a single JSONB copy of the legacy progression file.

## 3. Helper redirection and file-write boundary

While database mode is active all account-save helper functions redirect reads
and writes to the task-local cache instead of the filesystem:

- `progress.rs` (`Progress::load_for` / `save_for`), `progression.rs`
  (`State::load` / `save` / `write_atomic`), `achievements.rs`,
  `affinity_quest.rs`, `story_letters.rs`;
- gateway helpers for unlock-read, collect, interact, NPC interact, guide,
  world state, login-day events, newbie, act-task, mail state, claimed-mail
  side list, roster, team/gems, achievement sets, chars and wallet;
- `progress::progression_net` commit and `systems_extras` roster read.

Calls outside a logged-in DB connection while the process is in DB mode fail
closed or no-op rather than falling back to account files. Static datasets
(tasks, items, drops, tables, locale, authored mail payloads) remain read-only
file datasets. Logs/captures are not account save state.

DB-mode mail reads use the cached Welcome delivery rows and
`Store::load_admin_mail_for_account` (joined admin mail/recipient rows) instead
of local welcome ledger/admin mail files; claims update `mail_state` and the
rewards in the same commit, and `tinsley-store` updates
`game.welcome_deliveries.claimed_at`/`delivered_at`. File welcome helper writes
are skipped in DB mode.

## 4. Transaction and revision-fence lifecycle

Before any success frame for an authenticated app command is emitted, the
gateway builds the current envelope from runtime state plus the cache and calls
`g3::commit_boundary`, which invokes
`Store::commit_account_state(lease, envelope, options)` in one PostgreSQL
transaction:

- locks the account and session rows; requires active unexpired lease, matching
  session id, active account and `accounts.state_rev == lease.revision_seen`;
- validates the envelope, synchronizes relational tables and named documents,
  records operation idempotency when supplied, bumps `accounts.state_rev` and
  updates the lease revision;
- returns the new revision. The server updates its cached lease revision.

On `SessionSuperseded`, `SessionExpired`, `StaleRevision`, `AccountInactive`,
schema/database errors the store rolls back every change; the gateway logs only
a safe reason, sends no success frame, releases its owned lease and closes the
connection so the next connection reloads committed state. Special early
branches (`CMD_CS_ENTER_MAP`, `CMD_CS_FIN_ENTER_MAP`, task-action update side/main
paths) were refactored to commit before their reply frames; other authenticated
app commands commit at the common boundary before pushes/reply/post-reply.

Reward-policy evaluation (`reward_policy.rs`: quest, achievement and collection
rewards) and Vitality economy overrides (`progression.rs`) read the active
Blueprint admin rows loaded at session start via
`Store::load_active_reward_policy_doc` / `load_active_economy_doc`; file mode
keeps the existing file loaders/caches.

## 5. Verification evidence (isolated development environment)

- Live protocol smoke (`g3_live_smoke.py`, disposable account, stage copy
  `g3-evidence/stage-smoke-1`):
  - operator registration succeeded; `account auth-smoke` login accepted with
    matching role id before and after a full server stop/restart;
  - `probe-battle` protocol gameplay flow succeeded; PostgreSQL
    `game.accounts.state_rev` advanced 0 -> 8 with
    `game.account_progress` progress/progression rows present (true|true);
  - restart login succeeded and advanced `state_rev` to 9, proving committed
    state reload through a new connection/session;
  - filesystem audit before/after: zero per-account save files (0 -> 0, no new
    files in stage data);
  - logs contained neither the disposable password nor the database password.
- Rust tests (with real PostgreSQL environment): `tinsley-server` 323 passed,
  0 failed (no-environment run also 323 passed with DB test skipped);
  `tinsley-store` 43 passed, 0 failed (13 unit + 9 accounts + 12 G3 state +
  4 schema/roles + 5 sessions); `tinsley-blueprint` 112 passed, 0 failed
  (database-mode tests execute with env; skip cleanly without).
- Database schema: migration 0004 applied (v3 -> v4), migration 0005 applied
  (v4 -> v5); second `tinsley-db migrate` was a no-op; health reports
  `schema_version:5`, `expected_schema_version:5`, `ok:true`, PostgreSQL 17.12.

## 6. Limitations and remaining work

- The existing 910-task quest sweep runner and most Python capture tests are
  pinned to file-mode account login; they were not rewritten for database
  credentials in G3. Representative protocol gameplay was exercised live with
  `probe-battle` plus live-DB server tests; full quest/gameplay regression
  parity in DB mode remains a verification gap before any public cutover.
- A live-socket forced stale-session mutation was not separately injected;
  transaction-boundary fencing is covered by live-DB store concurrency/stale
  tests and the server real-DB commit test.
- Blueprint database mode (`TINSLEY_BLUEPRINT_DB_MODE=1`) is documented in
  `docs/operations/BLUEPRINT-DATABASE-MODE.md`. Unsupported file-oriented
  mutations fail closed with `503 DB_MODE_UNAVAILABLE`; Blueprint local admin
  auth/audit remains file-backed; Welcome drafts are process-local until
  activated.
- Legacy import (`tools/migration/legacy_migrate.py` + `tinsley-db
  g3-import-state`) is file/CLI based and repeatable by source hash; the four
  unowned records and five protected-hold accounts remain quarantined and are
  excluded from import plans.
- No credentials were added to the repository; all development secrets remain
  outside the repository under `$HOME/tinsley-dev/secrets`.

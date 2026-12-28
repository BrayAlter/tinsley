# Phase III G2 store contract (`tinsley-store`)

Status: G2 implementation contract, extended by G3 gameplay persistence.
Implemented by `crates/tinsley-store` (crate `tinsley-store`, binary `tinsley-db`).
Schema version **4** after G3 migration `0004_g3_gameplay.sql` (the G2 baseline
shipped schema version 3). This document is the interface contract for the later
server integration (G3+); it does not wire the server or Blueprint to the database.

Related design: `PHASE-III-DATABASE-DESIGN.md`, `PHASE-III-ACCOUNT-AND-AUTH-DESIGN.md`.

## 1. Migrations

Embedded forward-only SQL under `crates/tinsley-store/migrations/` (`sqlx::migrate!`),
applied by the migration role only, verified at startup with
`Store::check_schema_version()`.

| Version | File | Contents |
|---|---|---|
| 1 | `0001_schema.sql` | schemas `game`, `access`, `admin`, `ops`; all G2 tables, constraints, indexes, `updated_at` triggers, `game.welcome_mail_id_seq` (START 900000001), `admin.admin_mail_id_seq` (START 1000), singleton seed rows |
| 2 | `0002_views.sql` | `game.v_account_summary`, `game.v_player_list`, `game.v_mail_claims` (`security_invoker = true`), `ops.v_online_sessions`, `ops.schema_version()`, `admin.audit_append(...)` |
| 3 | `0003_grants.sql` | least-privilege grants and PUBLIC revokes |
| 4 | `0004_g3_gameplay.sql` | G3 relational gameplay tables/columns (`wallet_legacy`, `character_levels`, `team_state`/`team_members`, `quest_states`/`quest_accepted`/`quest_completions`, `achievement_state`, `account_operations`), constraints/indexes/triggers, `tinsley_server` DML grants, `ops.legacy_import_log` INSERT for operator import, server read-only `admin.mail_messages`/`mail_recipients` |

`_sqlx_migrations` lives in `public` (owned by `tinsley_migrator`; runtime roles have
no USAGE on `public`). Re-running `migrate` is a no-op (checked by tests). Migrations
contain no credentials. `tinsley-db migrate` prints the applied/expected version and
fails if they differ.

No triggers/functions bypass row security: views over `game` base tables use
`security_invoker = true` so they run with the caller's privileges.

## 2. Schema summary

### `game` (owned by `tinsley_migrator`)

- `accounts`: `account_id uuid pk` (UUIDv7), `username_norm` unique (ASCII shape CHECK),
  `username_display`, `role_id bigint` unique in `1_000_000_000..3_999_999_999`,
  `status` CHECK `invited|active|suspended|disabled|deleted`, `state_rev` (fencing),
  `next_motive_id` (8e18), `next_equip_id` (9e18), `legacy_source`,
  `existing_account`, timestamps.
- `account_credentials`: `account_id pk/fk`, `algorithm = 'argon2id'` (CHECK),
  `phc` CHECK `$argon2id$%`, `pepper_id`, `failed_attempts`, `locked_until`,
  `must_change`, timestamps.
- `account_identities`, `account_progress` (initial row per account), `bag_items`,
  `wallets`, `characters`, `account_roster`, `unique_items`, `account_claims`,
  `account_mail`, `account_documents`.
- `welcome_deliveries`: `mail_id` default `nextval(game.welcome_mail_id_seq)`,
  `entitlement_key` unique, partial unique index
  `(account_id) WHERE mode = 'automatic'`, `template_revision`, snapshot columns
  `sender/subject/body/attachments`, `created_at/delivered_at/claimed_at/expires_at`,
  `test_batch_id`, `legacy_account_key` provenance.
- `account_snapshots`: `snapshot_id uuid pk`, `account_id`, `name` unique, `source`,
  `source_revision`, `sha256` (64 hex), `payload_ref`/`payload` with
  `CHECK (payload IS NOT NULL OR payload_ref IS NOT NULL)`.

### `access`

- `service_clients(client_id pk, name, token_hash unique 64-hex, scopes text[], created_at, disabled_at)`
- `invite_codes(invite_id uuid pk, code_hash unique 64-hex, max_uses, uses, expires_at, created_by, created_at, disabled_at, note, CHECK uses <= max_uses)`
- `registration_settings(singleton pk, policy CHECK operator_only|invite_only|open|closed, updated_by, updated_at)`; seeded `invite_only`
- `enrollment_tickets(ticket_id uuid pk, account_id fk, ticket_hash unique 64-hex, expires_at NOT NULL, used_at, created_by, created_at, must_change default true)`

### `admin`

`admins`, `admin_sessions` (`session_id_hash`, `csrf_token_hash`), `audit_log`
(`prev_hash`, `row_hash` CHECK 64-hex, indexes by `(ts DESC, id DESC)` and
`(action, ts DESC)`), `mail_batches`, `mail_messages`,
`mail_recipients` (partial unique indexes for account-id and legacy-label rows),
`welcome_template_revisions` (immutable by convention; `revision` pk, `template`
jsonb object, `doc_schema`), `welcome_active` (singleton: `enabled`,
`active_revision` fk), `reward_policy_versions`/`reward_policy_active`,
`economy_profiles`/`economy_active`.

### `ops`

`server_instances`, `account_sessions` (`account_id pk`, `session_id` unique,
`instance_id` fk, `conn_id`, `revision_seen`, `lease_expires_at`,
`state CHECK active|revoked|released`), `idempotency_keys(scope, idem_key pk,
request_hash, response jsonb, expires_at)`, `legacy_import_log`.

## 3. Role privilege matrix

All tables/views/functions are owned by `tinsley_migrator`; `PUBLIC` has no schema or
table privileges. Roles are provisioned outside migrations (`tools/db/provision_dev.py`).

| Object | `tinsley_server` | `tinsley_blueprint` | `tinsley_backup` |
|---|---|---|---|
| schema `game`, `ops`, `access`, `admin` | USAGE all four (admin usage only to resolve the audit function) | USAGE `admin`, `game`, `ops` | USAGE all four |
| all `game` tables/views | SELECT/INSERT/UPDATE/DELETE + sequences | none (see below) | SELECT |
| `game.accounts` | CRUD | column SELECT only: `account_id, username_display, status, role_id, state_rev, existing_account, created_at, updated_at` | SELECT |
| `game.account_mail` | CRUD | column SELECT only: `account_id, mail_id, delivered_at, read_at, claimed_at, deleted_at` | SELECT |
| `game.welcome_deliveries` | CRUD | column SELECT only: `mail_id, account_id, entitlement_key, mode, expires_at` | SELECT |
| `game.v_*` views | SELECT (via ALL TABLES) | SELECT | SELECT |
| `ops.server_instances`, `ops.account_sessions`, `ops.idempotency_keys` | CRUD | none | SELECT |
| `ops.v_online_sessions` | SELECT | SELECT | SELECT |
| `ops.legacy_import_log` | SELECT | none | SELECT |
| `access.*` tables | CRUD | none | SELECT |
| `admin.*` tables | SELECT only `welcome_template_revisions`, `welcome_active` | CRUD except `audit_log` = SELECT+INSERT only | SELECT |
| `admin.audit_log` direct | none | SELECT, INSERT | SELECT |
| `admin.audit_append(...)` | EXECUTE | EXECUTE | – |
| `ops.schema_version()` | EXECUTE | EXECUTE | EXECUTE |

Consequences verified by `tests/schema_roles.rs`:

- Blueprint can read all game views and `ops.v_online_sessions`, write admin tables,
  and is denied INSERT/UPDATE/DELETE on every `game` base table, `access.*`, raw
  `ops.*`, and DDL. The `game` views are `security_invoker`, so Blueprint holds only
  column-level SELECT on the columns those views expose (no credential column, no
  write). `ops.v_online_sessions` is intentionally security-definer so Blueprint never
  reads raw `ops.account_sessions`/`ops.server_instances`.
- Server cannot run DDL (`CREATE TABLE`, `DROP SCHEMA`, `ALTER TABLE`, `TRUNCATE`) and
  cannot read/write `admin.audit_log` or write `admin.welcome_template_revisions`
  directly; it appends audit only through the `SECURITY DEFINER` `admin.audit_append`
  function and reads the welcome pointer/template read-only.
- Backup is read-only (`SELECT` on tables/views/sequences), granted directly because the
  provisioned role is `NOINHERIT` (its `pg_read_all_data` membership is only usable via
  `SET ROLE`).

## 4. `Store` API

```rust
Store::connect(url, StoreConfig) -> Store        // pool; clone-able handle
Store::from_pool(pg_pool) -> Store
Store::begin() -> Transaction                    // drop = rollback
Store::health() -> HealthReport
Store::schema_version() / check_schema_version()
Store::pool() / Store::config()
run_migrations(url) -> MigrationReport           // migration role only
migrator() / expected_schema_version()
```

`StoreConfig` defaults: `max_connections = 8` (configurable), `acquire_timeout = 2s`,
`idle_timeout = 300s`, `max_lifetime = 1800s`, `test_before_acquire = true`,
`statement_timeout = 5s`, `lock_timeout = 1s`,
`idle_in_transaction_session_timeout = 10s`, `application_name = "tinsley-store"`.

`StoreError` variants: `NotFound`, `InvalidUsername`, `WeakPassword`,
`InvalidCredentials`, `UsernameTaken`, `AccountInactive`, `SessionActive`,
`SessionSuperseded`, `SessionExpired`, `StaleRevision { expected, actual }`,
`InvalidInvite`, `InviteExpired`, `InviteExhausted`, `EnrollmentInvalid`,
`EnrollmentExpired`, `EnrollmentUsed`, `Unauthorized(String)`, `Conflict(String)`,
`Config(String)`, `Database(sqlx::Error)`. SQLSTATE mapping: `23505` →
`UsernameTaken` for `accounts_username_norm_key`, otherwise `Conflict`; `23503`/`23514`/
`23502`/`40001`/`40P01`/`55P03` → `Conflict`; `RowNotFound` → `NotFound`.

### 4.1 Identity, usernames, credentials

- `AccountId(Uuid)` (UUIDv7, `AccountId::new_v7()`), `Revision(i64)`.
- `normalize_username(raw)`, `validate_username_norm`, `display_name_for(raw, display)`:
  trim + ASCII lowercase only; length 3..=32; `^[a-z0-9][a-z0-9._-]{2,31}$`; no trailing
  dot; no `..`; reserved names/prefixes `admin, administrator, gm, mod, moderator,
  official, support, server, system`; non-ASCII rejected; display form must normalize to
  the same handle.
- `role_id_for(legacy_key)` — FNV-1a 64-bit of the key, `1e9 + h % 3e9`; identical to
  the legacy server formula (vectors in unit tests). Registration uses
  `username_norm`; imports pass the legacy key.
- Argon2id PHC: `m=65536 KiB, t=3, p=1`, 16-byte salt, 32-byte output, PHC
  `$argon2id$v=19$m=65536,t=3,p=1$...`. `hash_password`, `verify_password` run in
  `spawn_blocking`. `validate_password`: 10..=128 chars/bytes, no NUL, must not contain
  the username, small common-password deny list.
- `verify_dummy_password` checks a per-process random-secret dummy hash with the same
  cost; used for unknown users, invalid usernames, missing credentials and lockout, so
  all return `InvalidCredentials` with comparable timing.
- Lockout: `failed_attempts` increments on wrong password; the 5th consecutive failure
  sets `locked_until = now() + min(60s, 2^n)`; locked logins return `InvalidCredentials`;
  success resets counters. `LOGIN_MAX_FREE_ATTEMPTS = 5`.

### 4.2 Registration (`register_account(RegisterAccountRequest)`)

`RegisterAccountRequest { username, password, display_name?, invite_code?, policy:
OperatorOnly|InviteOnly|Open|Closed, actor, idempotency_key?, existing_account }`.

- Validation and Argon2id hashing happen before the transaction.
- Policy: `Closed` rejected; server setting `closed` rejects everything; `OperatorOnly`
  requires non-empty `actor`; `InviteOnly` requires a valid, enabled, unexpired invite
  with remaining uses and bumps `uses` in the same transaction; `Open` only when the
  configured setting is `open`.
- One transaction: idempotency claim (`ops.idempotency_keys`, scope `account.register`)
  → policy/invite → account + credential + `account_progress` → conditional Welcome →
  audit → idempotency response. Any failure returns via `?`/rollback: no account,
  credential, progress row, Welcome row, invite use or idempotency key is left behind.
- Idempotency: same key + same request hash returns the stored response with
  `idempotent_replay = true`; same key + different request → `Conflict`; concurrent same
  key waits on the row lock and returns the committed response (one account created).
  Request hash = SHA-256 of canonical fields including a SHA-256 digest of the password
  (never the plaintext). Key expires after 24h.
- Welcome: if `existing_account == false` and `admin.welcome_active` is enabled with an
  existing valid template revision, one `game.welcome_deliveries` row is inserted with
  `mode='automatic'`, `entitlement_key='welcome:automatic:<account_id>'`, the active
  `template_revision`, snapshot `sender/subject/body/attachments`, `mail_id` from
  `game.welcome_mail_id_seq`. Disabled/absent/invalid template or `existing_account =
  true` → no entitlement. Registration never fails because of Welcome content.
- `create_invited_account(username, display_name?, existing_account, actor)` — operator
  path creating an `invited` account with no credential (login impossible until
  enrollment).
- Reads: `get_account(AccountId)`, `get_account_by_username`, `list_accounts(limit,
  offset)` (server/migrator role, includes `active_session` via `ops.v_online_sessions`).

### 4.3 Invites, service clients, enrollment, status

- `issue_invite(actor, max_uses, expires_at?, note?) -> IssuedInvite { invite_id, code, ... }`
  (raw `tinv_<64 hex>` returned once; SHA-256 stored), `disable_invite`.
- `create_service_client(client_id, name, scopes) -> CreatedServiceClient { token:
  "tsvc_<64 hex>", ... }` (hash stored once), `verify_service_token(token,
  required_scope) -> ServicePrincipal` (generic `Unauthorized` on unknown/disabled/
  missing scope), `disable_service_client`.
- `issue_enrollment_ticket(actor, account_id, ttl, must_change) -> IssuedEnrollmentTicket
  { ticket_id, token: "tenr_<64 hex>", expires_at, must_change }` (hash stored; 1s..=7d
  TTL; rejected for disabled/deleted accounts).
- `redeem_enrollment_ticket(raw_token, password) -> RedeemEnrollmentResponse` — one
  transaction: lock ticket+account, reject unknown (`EnrollmentInvalid`), used
  (`EnrollmentUsed`), expired (`EnrollmentExpired`), inactive account
  (`AccountInactive`); validate/hash the caller-chosen password (weak password leaves
  the ticket unused); mark ticket used once; upsert Argon2id credential
  (`must_change` from ticket, counters reset); activate `invited` → `active`; bump
  `state_rev`; revoke active sessions; audit. No default or generated password exists.
- `set_account_status(account_id, Suspend|Restore|Disable|Delete, actor, reason?)` —
  validates transition (`suspend` only from active; `restore` only from suspended;
  `disable` from non-disabled/non-deleted; `delete` from non-deleted), bumps
  `state_rev`, revokes active sessions for suspend/disable/delete, audits.
- `revoke_account_sessions(account_id, actor) -> u64` — revokes active lease and bumps
  `state_rev`.

### 4.4 Session ownership, leases, fencing

- `register_server_instance(kind, pid, binary_sha256, listen_ports) -> Uuid`,
  `heartbeat_instance(id)`, `get_server_instance(id)`,
  `cleanup_stale_sessions(stale_after) -> CleanupReport { revoked_sessions,
  removed_instances }` (revokes expired leases and leases of stale instances; removes
  leftover non-active session rows and stale instances with no remaining lease).
- `login_with_password(username, password, instance_id, conn_id, policy, lease_secs) ->
  LoginOutcome { lease: SessionLease { account_id, session_id, instance_id, conn_id,
  revision_seen, lease_expires_at, role_id, username_norm, username_display }, status,
  must_change }`.
  - Never creates an account. Unknown username / invalid syntax / wrong password /
    lockout → `InvalidCredentials` (dummy-hash timing). Suspended/disabled/deleted or
    invited-without-credential → `AccountInactive` only after a correct password;
    wrong password for those stays `InvalidCredentials`.
  - Locks `game.accounts FOR UPDATE`; one lease row per account. `Reject` →
    `SessionActive` while the existing lease is active and unexpired; `Takeover`
    replaces `session_id`/instance/conn/lease immediately (old lease invalid).
    Expired/revoked/released leases are replaced under either policy.
  - `lease_secs` 0..=86400; `0` creates an immediately expired lease (test hook).
- `heartbeat_session(lease, lease_secs)` — extends only an active, matching,
  unexpired lease on an active account; otherwise `SessionSuperseded`,
  `SessionExpired` or `AccountInactive`.
- `release_session(lease) -> bool` — releases only when the lease's `session_id` still
  owns the active row.
- `verify_session(lease) -> SessionLease` — `SessionSuperseded` if no row / different
  `session_id` / state not `active`; `SessionExpired` if lease expired;
  `AccountInactive` if account not active; `StaleRevision` if the caller's
  `revision_seen` differs from the session's recorded revision.
- `fence_session_and_bump_revision(lease, expected_revision: Option<Revision>) ->
  Revision` — one transaction: lock account + session row, require matching active
  unexpired session for an active account, require `lease.revision_seen` == session
  `revision_seen`, require `expected_revision` == `state_rev` when given (else
  `StaleRevision { expected, actual }`), increment `state_rev`, record it in the
  session, commit. Superseded/stale leases cannot mutate.

### 4.5 Welcome templates, policy, audit

- `get_registration_policy` / `set_registration_policy(policy, actor)` (server role).
- `publish_welcome_template(&WelcomeTemplate { sender, subject, body, attachments },
  actor)` → immutable revision (`max + 1` under the singleton row lock);
  `set_welcome_active(Option<revision>, enabled, actor)` (enabling requires revision;
  unknown revision → `NotFound`), `disable_welcome(actor)` (keeps pointer),
  `get_welcome_active`, `get_welcome_template(revision)` (Blueprint/admin role).
- `admin.audit_append(actor, actor_kind, role, action, target, result, detail,
  correlation_id)`: `SECURITY DEFINER`; takes `pg_advisory_xact_lock`, chains
  `prev_hash` from the last row, stores
  `row_hash = sha256(concat_ws('|', prev_hash, ts_utc_us, actor, actor_kind, role,
  action, target, result, detail::text, correlation_id))`. Registration, status,
  invite, template, policy, enrollment and service-client commands append audit rows;
  detail never contains passwords or hashes. `verify_audit_chain(&Store) ->
  AuditChainStatus { rows, linked, recomputed, first_broken_id }` recomputes the chain
  (requires SELECT on `admin.audit_log`: Blueprint or migrator).

## 4.6 G3 gameplay persistence API (added in schema version 4; policy reads in 5)

Re-exported from `tinsley_store` (`src/g3.rs`):

```rust
pub const G3_STATE_SCHEMA_VERSION: u32 = 1;
pub struct G3WriteOptions { operation_kind, operation_key, request_hash, expected_revision }
pub struct G3CommitResult { revision, operation_id, idempotent_replay, welcome_delivered, welcome_claimed }
Store::load_account_state(account_id) -> Value
Store::commit_account_state(lease, state, options) -> G3CommitResult
Store::load_welcome_notices(account_id) -> Vec<Value>
Store::deliver_welcome_notices(account_id) -> Vec<Value>
Store::load_admin_mail_for_account(account_id) -> Vec<Value>
Store::import_account_state(account_id, state, import_run_uuid, source_sha256, source_file)
    -> Revision
Store::load_active_reward_policy_doc() -> Option<Value>   // {version, policy}
Store::load_active_economy_doc() -> Option<Value>         // active profile doc
```

`tinsley-db g3-import-state --account-id UUID --file envelope.json --import-run UUID
--source-sha256 HEX [--source-file NAME]` prints a JSON summary (no secrets).
Named progression documents in `game.account_documents` use domains
`progression.profile`, `progression.activity`, `progression.gacha`,
`progression.store`, `progression.shop`, `progression.house`, `progression.affinity`,
`progression.constellation`, `progression.world_skill`, `progression.talents`,
`progression.observe`, `progression.coffee`, `progression.intel`, `progression.case`,
`progression.world_clock`, `progression.vitality`, `progression.buffs`,
`progression.team_temp`, `progression.social`, `progression.quest_aux`,
`progression.misc`, `progression.overflow`, `progression.meta`; helper documents use
the eleven fixed keys from the G3 contract. See
`PHASE-III-G3-PERSISTENCE-CONTRACT.md`.

## 5. CLI

```
tinsley-db migrate        [--url URL] [--max-connections N]   # TINSLEY_MIGRATOR_DATABASE_URL or TINSLEY_DATABASE_URL
tinsley-db health         [--url URL] [--max-connections N]   # TINSLEY_DATABASE_URL
tinsley-db schema-version [--url URL]                         # TINSLEY_DATABASE_URL
tinsley-db g3-import-state --account-id UUID --file envelope.json --import-run UUID \
    --source-sha256 HEX [--source-file NAME]                  # TINSLEY_MIGRATOR_DATABASE_URL or TINSLEY_DATABASE_URL
```

Each command prints one JSON line (`schema_version`, `expected_version`/`expected_schema_version`,
`applied_versions`, `ok`, `server_version`, ...). URLs and passwords are never printed.
Exit code 0 on success/current schema, 1 on mismatch/failure, 2 on usage errors.

## 6. Tests

Integration tests (`tests/accounts.rs`, `tests/schema_roles.rs`, `tests/sessions.rs`)
read `TINSLEY_TEST_MIGRATOR_URL`, `TINSLEY_TEST_SERVER_URL`,
`TINSLEY_TEST_BLUEPRINT_URL` and skip with a `SKIP:` message when any is unset. When
set they run migrations, serialize across test binaries with a PostgreSQL advisory
lock, and reset global singletons (`access.registration_settings`,
`admin.welcome_active`) to the baseline (`invite_only`, Welcome disabled) per test
using unique usernames per run.

Coverage: idempotent migrations/schema version/health; pool settings and transaction
rollback on drop; role grants (views, admin CRUD, denied game writes/DDL, PUBLIC
privileges, table ownership, security_invoker views, backup read-only); Argon2id
hash/verify/quarantine of malformed PHC; username/password validation; registration
policies (operator/invite/open/closed); invite single-use/multi-use/expired/disabled;
idempotent retry and concurrent registration (one account); rollback on invalid/expired
invite, duplicate username, invite-use rollback, idempotency conflict; Welcome snapshot
immutability, revision/mail_id, disabled and existing-account exclusion, one-automatic
entitlement index; enrollment ticket single-use/expiry/replacement/no default password;
service token hashing/scopes/disable; status transitions and session revocation;
login unknown/wrong/disabled/suspended/deleted, lockout, reset; takeover vs reject;
heartbeat/release; stale/superseded lease fence failures; revision match/mismatch;
startup cleanup; audit chain link verification and tamper detection.

## 7. Known gaps / unresolved

- `dev-secrets.json` contains `service_tokens.*`; G2 does not seed
  `access.service_clients` from them. Provisioning those hashed tokens (operator,
  blueprint, invite_consumer scopes) is a deployment/G3 step; the store provides
  `create_service_client`/`verify_service_token` for it.
- `tinsley_backup` is provisioned `NOINHERIT`; G2 grants SELECT directly instead of
  altering role membership.
- `register_account` hashes the password into the idempotency request hash
  (SHA-256, domain-separated) so a reused key with a different password conflicts;
  the idempotency table must remain server-only (it already is).
- `pepper_id` is stored but peppering is not implemented (per design, optional).
- Welcome `expires_at`/test batches and admin mail/template/policy/economy write
  helpers beyond Welcome templates are not exposed as Store commands yet; base tables
  exist for Blueprint (G4).
- Restore from `disabled` is intentionally rejected (`disabled` is permanent); a
  separate audited re-enable command would be required if policy changes.
- Server integration (gateway login wiring, timing measurement, client result codes)
  is out of G2 scope.

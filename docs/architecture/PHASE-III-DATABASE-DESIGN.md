# Phase III database design

Status: Phase III-A planning deliverable. Preliminary design only. No SQL migration, database
installation, schema creation or data migration is authorized or included.

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`, accepted source tree
`0771f1d1cb78bc445339fc9c91ebaea271e1e058`. Historical mapping: accepted `8a7bf93` ->
`cb86fa49b35c161b0aa53820e2fb37bc5e1a9cf4`; closure `94cfa45` ->
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`; docs `b038605` ->
`1e0cbcbbb1aa1f57ced9f7f15891603c14dbb10f`.

Labels: `[Verified]` source/document fact at baseline; `[Proposal]` recommended schema or
operation; `[Assumption]` planning condition; `[Unresolved]` owner/engineering decision.

## 1. Purpose and non-goals

`[Verified]` Current persistence is a flat data directory with about 20 per-account JSON
filename families, shared admin JSON files, per-file atomic replacement at best, no
per-account writer gate, no single data-directory owner, no cross-file transaction, and
several silent default-on-corrupt loaders. `docs/architecture/PHASE-III-HANDOVER.md:82-132`,
`:136-185`, `:189-276`, `:368-412`; `PHASE-III-ARCHITECTURE-AUDIT.md`.

This document defines the target database model for the owner-approved modular monolith:
Rust/Tokio, PostgreSQL/SQLx, shared persistence crate, independent game server and Blueprint
processes, server-local accounts, Local/Private/Public deployment profiles, no microservices,
Kubernetes, Redis or distributed infrastructure without demonstrated requirement.

Out of scope: account protocol/credential rules (`PHASE-III-ACCOUNT-AND-AUTH-DESIGN.md`),
gameplay behavior changes, protocol changes, data import execution, production provisioning
and capacity claims (`PHASE-III-MIGRATION-AND-VERIFICATION.md`).

## 2. Persistence inventory and state classification

### 2.1 Current writer map

`[Verified]` Detailed tables are in `PHASE-III-HANDOVER.md:87-119` and audit section 2.
Four writers currently exist:

| Writer | Current write surface |
|---|---|
| `tinsley-server` | Per-account `prog_*`, `progress_*`, roster, team, mail, finalize journal, achievements, collection, interact, guide, world, events, newbie, acttask, unlock reads, story letters, affinity; Welcome ledger; sessions mirror; notify token |
| `tinsley-blueprint` | `blueprint/mail.json`, mail deliveries, welcome template/test history, reward policy/versions, economy profiles/active, admins/audit/backups, service lifecycle, metrics; direct Developer Mode and archive writes to game files |
| Python tooling | Checkpoint create/restore/clone under `data/checkpoints`, rollback copies, acceptance-stage copies |
| Migration tool (new) | Import only, one transaction per account, no runtime role in server request path |

Read-only baseline (`data/` top level): 2,135 JSON files, 1,801 `.json.bak`, 884 account
tokens, 86 `prog_*` files vs 110 `progress_*` and 795 roster files (fixture-heavy);
2,092 save-family JSON including four empty-token files; no `.tmp` or `txn_*` at baseline.
`[Verified]` measured read-only at baseline; this is a QA/fixture corpus, not a
production player-save corpus.

### 2.2 Classification

| Class | Domains | Database treatment |
|---|---|---|
| Authoritative game state | Account identity/credentials, progression/wallet/bag/characters/roster/unique items, task and side task state, claim/reward ledgers, mail state, Welcome deliveries/claimed timestamps, achievements, world/collection/interact/guide/events/newbie/acttask/unlock/story letters/affinity, snapshots | Relational tables plus selective versioned JSONB documents |
| Authoritative admin state | Admin identities/sessions, audit log, admin mail batches/messages/recipient snapshots, Welcome template revisions/active pointer, reward policy versions/active pointer, economy profiles/active pointer | `admin` tables with immutable version + active pointer where applicable |
| Access/identity support | Service clients/tokens, invite codes, external identity provenance, idempotency keys, registration records | `access`/`ops` tables owned by server account API |
| Derived/read-model state | Blueprint player list/detail, mail claim joins, online count, overview counts, heartbeat, checkpoint index | SQL views/queries; no independent authority |
| Runtime/ephemeral state | Per-connection handshake keys, pending frames, mail push sender handles, UDP maps, `SESSION` counter, recorder buffers | Memory only; session ownership/heartbeat mirrored in `ops` |
| Static authored content | `data/*.json` datasets, localization, `metadata.json`, `entities.json`, `catalog_enrichment.json`, assets, manifest/paks | Files on disk, read-only; never imported into game state tables |
| Append-only operational | Logs, captures, recordings, Blueprint metrics | Files or optional operational tables later; not account transaction contents |

## 3. Target schema boundaries and roles

### 3.1 Schemas

`[Proposal]` One PostgreSQL database per installation; schema names illustrative and confirmed
by the first migration.

| Schema | Owner process | Main contents |
|---|---|---|
| `game` | `tinsley-server` | accounts, credentials, player sessions/leases, progress, bag, wallets, characters, roster, unique items, claims, mail state, Welcome deliveries, side-domain documents, snapshots |
| `admin` | `tinsley-blueprint` | admins, admin sessions, audit log, mail batches/messages/recipients, Welcome template revisions/active pointer, reward policy versions/active pointer, economy profiles/active pointer |
| `access` | `tinsley-server` account API | service clients/tokens, invite codes, external identity provenance |
| `ops` | shared operational, migration-managed | schema migration ledger, server instances/heartbeats, account session leases, idempotency keys, legacy import log, backup runs, integrity check results |

### 3.2 Roles and grants

`[Proposal]` Roles and grants, not conventions, enforce the boundaries:

| Role | Privileges |
|---|---|
| `tinsley_migrator` | DDL and migration execution; no runtime login from app processes |
| `tinsley_server_rw` | DML on `game` and `access`; narrow runtime DML on `ops` (heartbeat, leases, idempotency, import/integrity read); `SELECT` on named `admin` views/tables; append audit through a narrow granted function if server executes an admin command |
| `tinsley_blueprint_rw` | DML on `admin`; `SELECT` only on named `game` and `ops` views; **no** `INSERT`, `UPDATE` or `DELETE` on `game` base tables, no DDL, no delete on audit rows |
| `tinsley_backup` | Read-only export/backup privileges; no domain DML |
| `tinsley_import` (optional deployment role) | Write only via migration commands/owned tables; cannot run in server request path |

Runtime roles are not superusers and do not own the database. Each binary verifies the
applied migration version at startup and fails closed on mismatch. Application connection
strings come from environment variables (`TINSLEY_DATABASE_URL`,
`TINSLEY_BLUEPRINT_DATABASE_URL`, names illustrative) and must not be logged.

## 4. Relational versus selective JSONB

`[Verified]` Today `prog_<account>.json` mixes roughly 40 fields, maps and vectors in one
document (`progression.rs:1110-1253`); every write rewrites the whole document. JSONB columns
store numbers as `numeric`, and large u64 ids (motive/equipment ids start at 8e18/9e18,
`progression.rs:1260`) require care when mapping to signed `bigint` (maximum 9.22e18).

`[Proposal]` Decision rules:

| Data shape | Storage | Reason |
|---|---|---|
| Unique/counted/compared/locked values: account username, bag counts, wallet per money type, roster positions, character instances, claims, mail state, session leases, Welcome entitlement, idempotency keys | Relational rows with PK/unique/check constraints | Enforce invariants in the database; enable point updates, joins and locks |
| Monotonic allocators and counters (`next_motive_id`, `next_equip_id`, mail ids, template revision, policy version) | Columns or PostgreSQL sequences updated in owning transaction | Prevent duplicate ids across concurrent sessions/processes |
| Immutable/revisioned documents validated as a whole: Welcome template revision, reward policy version, economy profile, admin mail body/attachments | JSONB plus relational key/version columns | Preserves existing all-or-nothing validation and immutable revisions (ADR-005, ADR-013) |
| Whole-document side domains with churning/nested shapes and no cross-row invariants: world, collection, interact, npc_interact, guide, events, newbie, acttask, unlock_read, story_letters, affinity_quest, team (initially), achievement progress/finish times, unextracted State fields | Versioned JSONB document row per `(account_id, domain)` with `doc_schema`, `doc_rev` | Avoids dozens of low-value tables before transaction seams are proven; keeps serde round-trip fidelity |
| Append-only history: audit log, mail send history, snapshots metadata | Relational rows plus JSONB detail payload | Index by time/actor/action/account; keep heterogeneous details opaque |
| Authored datasets/assets | Files, not database | Content is repository-versioned and loaded read-only; avoids migration churn for data updates |

Guard rails `[Proposal]`: every JSONB document has `doc_schema integer not null`; readers
fail closed on unknown schema instead of loading defaults; only `tinsley-store` writes JSONB
documents by replacing the whole document in an account transaction; add `CHECK
(jsonb_typeof(doc)='object'/'array')` and a measured size bound; preserve exact serde
round-trip for timestamps, ids and unknown fields.

## 5. Preliminary schema

The following DDL sketch is illustrative and not a migration file. Column names, limits,
indexes and identity choices require review before implementation. `account_id` uses UUIDv7
as proposed in the account/auth design; the alternative `bigint identity` remains
`[Unresolved]` and only affects key representation, not table boundaries.

### 5.1 `game` schema

```sql
CREATE SCHEMA IF NOT EXISTS game;

CREATE TABLE game.accounts (
    account_id      uuid PRIMARY KEY,                 -- opaque immutable id (UUIDv7 proposal)
    username_norm   text NOT NULL,                    -- shared normalized login handle
    username_display text NOT NULL,
    role_id         bigint NOT NULL,                  -- stored client role id, preserved from legacy mapping
    status          text NOT NULL DEFAULT 'active'
                    CHECK (status IN ('invited','active','suspended','disabled','deleted')),
    state_rev       bigint NOT NULL DEFAULT 0,        -- fencing token
    next_motive_id  bigint NOT NULL DEFAULT 8000000000000000000,
    next_equip_id   bigint NOT NULL DEFAULT 9000000000000000000,
    legacy_source   text,                             -- import provenance
    existing_account boolean NOT NULL DEFAULT false, -- excludes automatic Welcome retroactively
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT accounts_username_norm_key UNIQUE (username_norm),
    CONSTRAINT accounts_role_id_key UNIQUE (role_id),
    CONSTRAINT accounts_username_len CHECK (char_length(username_norm) BETWEEN 3 AND 32),
    CONSTRAINT accounts_ids_positive CHECK (next_motive_id > 0 AND next_equip_id > 0)
);

CREATE TABLE game.account_credentials (
    account_id    uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    algorithm     text NOT NULL DEFAULT 'argon2id',
    phc           text NOT NULL,                      -- Argon2 PHC string includes params/salt/hash
    pepper_id     text,
    failed_attempts integer NOT NULL DEFAULT 0,
    locked_until  timestamptz,
    must_change   boolean NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE game.account_identities (
    provider   text NOT NULL,
    external_id text NOT NULL,
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, external_id),
    UNIQUE (account_id, provider)
);

CREATE TABLE game.account_progress (
    account_id   uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    gender       smallint,
    role_name    text,
    second_role_name text,
    named        boolean NOT NULL DEFAULT false,
    map_id       bigint,
    main_task_id bigint,
    main_task_doc jsonb NOT NULL DEFAULT '{}'::jsonb, -- task_id, step_idx, progress, finished
    doc_schema   integer NOT NULL DEFAULT 1,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT account_progress_task_object CHECK (jsonb_typeof(main_task_doc) = 'object')
);

CREATE TABLE game.bag_items (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    item_id    bigint NOT NULL,
    count      integer NOT NULL CHECK (count > 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, item_id)
);

CREATE TABLE game.wallets (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    money_type integer NOT NULL,
    amount     bigint NOT NULL CHECK (amount >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, money_type)
);

CREATE TABLE game.characters (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    inst_id    bigint NOT NULL,
    char_id    bigint NOT NULL,
    level      integer NOT NULL DEFAULT 1 CHECK (level >= 1),
    exp        bigint NOT NULL DEFAULT 0 CHECK (exp >= 0),
    break_level integer NOT NULL DEFAULT 0,
    claimed_break_levels jsonb NOT NULL DEFAULT '[]'::jsonb,
    motive_uniq_id bigint NOT NULL DEFAULT 0,
    skin_id    bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, inst_id),
    CONSTRAINT characters_account_char_key UNIQUE (account_id, char_id),
    CONSTRAINT characters_claimed_break_array CHECK (jsonb_typeof(claimed_break_levels) = 'array')
);

CREATE TABLE game.account_roster (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    position   integer NOT NULL CHECK (position >= 0),
    char_id    bigint NOT NULL,
    PRIMARY KEY (account_id, position),
    CONSTRAINT account_roster_char_key UNIQUE (account_id, char_id)
);

CREATE TABLE game.unique_items (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    kind       text NOT NULL CHECK (kind IN ('motive','equipment')),
    uniq_id    bigint NOT NULL,
    item_id    bigint NOT NULL,
    data       jsonb NOT NULL DEFAULT '{}'::jsonb,
    PRIMARY KEY (account_id, kind, uniq_id)
);

CREATE TABLE game.account_claims (
    account_id  uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    claim_domain text NOT NULL, -- task_finish, task_reward, level, achievement, ...
    claim_key   text NOT NULL,
    claimed_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, claim_domain, claim_key)
);

CREATE TABLE game.account_mail (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    mail_id    bigint NOT NULL,
    delivered_at timestamptz,
    read_at    timestamptz,
    claimed_at timestamptz,
    deleted_at timestamptz,
    PRIMARY KEY (account_id, mail_id)
);
CREATE INDEX account_mail_claimable ON game.account_mail (account_id)
    WHERE claimed_at IS NULL AND deleted_at IS NULL;

CREATE TABLE game.account_documents (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    domain     text NOT NULL, -- world, collection, interact, guide, events, newbie, ...
    doc_schema integer NOT NULL DEFAULT 1,
    doc_rev    bigint NOT NULL DEFAULT 1,
    doc        jsonb NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, domain),
    CONSTRAINT account_documents_object CHECK (jsonb_typeof(doc) = 'object')
);

CREATE TABLE game.welcome_deliveries (
    mail_id           bigint PRIMARY KEY,
    account_id        uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    mode              text NOT NULL DEFAULT 'automatic'
                      CHECK (mode IN ('automatic','test')),
    entitlement_key   text NOT NULL,
    template_revision bigint NOT NULL,
    sender            text NOT NULL,
    subject           text NOT NULL,
    body              text NOT NULL,
    attachments       jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at        timestamptz NOT NULL DEFAULT now(),
    delivered_at      timestamptz,
    claimed_at        timestamptz,
    expires_at        timestamptz,
    test_batch_id     text,
    CONSTRAINT welcome_deliveries_key UNIQUE (entitlement_key)
);
CREATE UNIQUE INDEX welcome_deliveries_one_automatic
    ON game.welcome_deliveries (account_id)
    WHERE mode = 'automatic';
CREATE SEQUENCE game.welcome_mail_id_seq START WITH 900000001;

CREATE TABLE game.account_snapshots (
    snapshot_id   uuid PRIMARY KEY,
    account_id    uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    name          text NOT NULL,
    source        text NOT NULL,
    source_revision bigint,
    created_at    timestamptz NOT NULL DEFAULT now(),
    payload       jsonb NOT NULL,              -- or external snapshot body; [Unresolved]
    sha256        text NOT NULL,
    constraint snapshot_name_key UNIQUE (name)
);
```

Transitional note `[Proposal]`: `game.account_state` (JSONB for State fields not yet
extracted) may exist only during staged migration; the final schema removes it once every
field has a typed table or named document domain. Unknown fields from legacy saves must be
preserved in an overflow document rather than dropped (handover risk R9).

### 5.2 `admin`, `access`, `ops` sketches

```sql
CREATE SCHEMA IF NOT EXISTS admin;

CREATE TABLE admin.admins (
    admin_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    username text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    role text NOT NULL CHECK (role IN ('owner','admin','gm','readonly')),
    created_at timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz
);

CREATE TABLE admin.admin_sessions (
    session_id_hash text PRIMARY KEY,          -- store hash, not raw token
    admin_id bigint NOT NULL REFERENCES admin.admins(admin_id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    last_seen_at timestamptz,
    ip inet,
    csrf_token text NOT NULL
);
CREATE INDEX admin_sessions_expiry ON admin.admin_sessions (expires_at);

CREATE TABLE admin.audit_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    ts timestamptz NOT NULL DEFAULT now(),
    actor text NOT NULL,
    actor_kind text NOT NULL,
    role text NOT NULL,
    action text NOT NULL,
    target text,
    result text NOT NULL,
    detail jsonb NOT NULL DEFAULT '{}'::jsonb,
    correlation_id text,
    prev_hash text,
    row_hash text NOT NULL
);
CREATE INDEX audit_log_ts_desc ON admin.audit_log (ts DESC, id DESC);
CREATE INDEX audit_log_action_ts ON admin.audit_log (action, ts DESC);

CREATE SEQUENCE admin.admin_mail_id_seq START WITH 1000;
CREATE TABLE admin.mail_batches (
    batch_id text PRIMARY KEY,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    mode text NOT NULL,
    note text
);
CREATE TABLE admin.mail_messages (
    mail_id bigint PRIMARY KEY,
    batch_id text REFERENCES admin.mail_batches(batch_id),
    sender text NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    attachments jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at_ms bigint NOT NULL,
    expires_at bigint NOT NULL,
    created_by text NOT NULL
);
CREATE TABLE admin.mail_recipients (
    mail_id bigint NOT NULL REFERENCES admin.mail_messages(mail_id) ON DELETE CASCADE,
    account_id uuid,                     -- null for legacy schema-1 rows until resolved
    account_label text,
    PRIMARY KEY (mail_id, account_id)
);
CREATE INDEX mail_recipients_account ON admin.mail_recipients (account_id, mail_id);

CREATE TABLE admin.welcome_template_revisions (
    revision bigint PRIMARY KEY,
    template jsonb NOT NULL,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    doc_schema integer NOT NULL DEFAULT 1
);
CREATE TABLE admin.welcome_active (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled boolean NOT NULL DEFAULT false,
    active_revision bigint REFERENCES admin.welcome_template_revisions(revision)
);

CREATE TABLE admin.reward_policy_versions (
    version bigint PRIMARY KEY,
    policy jsonb NOT NULL,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE admin.reward_policy_active (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    active_version bigint REFERENCES admin.reward_policy_versions(version)
);

CREATE TABLE admin.economy_profiles (
    profile_id text PRIMARY KEY,
    profile jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE admin.economy_active (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    profile_id text REFERENCES admin.economy_profiles(profile_id),
    active_version bigint
);

CREATE SCHEMA IF NOT EXISTS access;
CREATE TABLE access.service_clients (
    client_id text PRIMARY KEY,
    name text NOT NULL,
    token_hash text NOT NULL,
    scopes text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz
);
CREATE TABLE access.invite_codes (
    invite_id uuid PRIMARY KEY,
    code_hash text NOT NULL UNIQUE,
    max_uses integer NOT NULL DEFAULT 1,
    uses integer NOT NULL DEFAULT 0,
    expires_at timestamptz,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE SCHEMA IF NOT EXISTS ops;
CREATE TABLE ops.server_instances (
    instance_id uuid PRIMARY KEY,
    process_kind text NOT NULL CHECK (process_kind IN ('server','blueprint','tools')),
    pid integer,
    binary_sha256 text,
    started_at timestamptz NOT NULL DEFAULT now(),
    beat_at timestamptz NOT NULL DEFAULT now(),
    listen_ports jsonb NOT NULL DEFAULT '{}'::jsonb
);
CREATE TABLE ops.account_sessions (
    account_id uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    session_id uuid NOT NULL UNIQUE,
    instance_id uuid NOT NULL REFERENCES ops.server_instances(instance_id),
    conn_id bigint,
    revision_seen bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    lease_expires_at timestamptz NOT NULL,
    state text NOT NULL DEFAULT 'active' CHECK (state IN ('active','revoked','released'))
);
CREATE INDEX account_sessions_instance ON ops.account_sessions (instance_id, lease_expires_at);

CREATE TABLE ops.idempotency_keys (
    scope text NOT NULL,
    idem_key text NOT NULL,
    request_hash text NOT NULL,
    response jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz,
    PRIMARY KEY (scope, idem_key)
);

CREATE TABLE ops.legacy_import_log (
    import_run uuid NOT NULL,
    domain text NOT NULL,
    legacy_key text NOT NULL,
    account_id uuid,
    source_file text,
    source_sha256 text NOT NULL,
    source_record_hash text NOT NULL,
    outcome text NOT NULL,
    detail jsonb NOT NULL DEFAULT '{}'::jsonb,
    imported_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (import_run, domain, legacy_key)
);
```

Exact `audit_log` hash-chain semantics, `mail_recipients` account resolution for schema-1
historical rows, and `ops`/`admin` schema ownership split are `[Unresolved]` and must be
fixed by the schema review before implementation. SQLx migration bookkeeping uses SQLx's
`_sqlx_migrations` ledger in a configured schema; it is never edited by application roles.

## 6. Indexes and constraint intent

- `game.accounts(username_norm)` unique; `role_id` unique; status check.
- `game.bag_items(account_id, item_id)` PK; item count check `>0`; delete row on zero.
- `game.wallets(account_id, money_type)` PK; amount `>=0`.
- `game.characters(account_id, inst_id)` PK; `(account_id, char_id)` unique; roster
  `(account_id, position)` PK and `(account_id, char_id)` unique; main character position 0
  rule enforced by import/normalizer and transaction command.
- `game.account_claims` PK enforces one claim per domain/key; indexes by account/domain.
- `game.account_mail` PK `(account_id, mail_id)`; partial index on unclaimed/undeleted.
- `game.welcome_deliveries`: partial unique automatic entitlement per account; `mail_id`
  sequence from 900000001; entitlement key unique.
- `game.account_documents` PK `(account_id, domain)`; one row per domain; `doc_rev` bumped on
  replace.
- `admin.audit_log` ordered by `(ts DESC, id DESC)`, action index; hash-chain fields for
  tamper evidence proposal.
- `admin.mail_messages(mail_id)`; recipients joined by `(account_id, mail_id)`; mail id
  sequence from 1000; Welcome test batch ids preserved.
- `ops.account_sessions` primary by account for one-session policy; lease expiry index for
  cleanup; `ops.idempotency_keys` cleanup index on expiry.

Identity id caveat `[Proposal]`: existing `next_equip_id` starts at 9e18 and motive ids at
8e18; signed `bigint` max is 9.223372036854775807e18. Use `bigint` only with an explicit
range check and migration audit; switch to `numeric(20,0)` if values or counters can exceed
`i64::MAX`. Wallet/bag/item ids are u32/u64 from protocol/table data; validate ranges during
import rather than silently truncating.

## 7. Shared persistence crate, SQLx and pooling

### 7.1 `tinsley-store` API

`[Proposal]` Add `crates/tinsley-store` depending on no server or Blueprint module:

- Embedded `migrations/` SQL files and a migrator; schema types `AccountId`, `Revision`,
  `AccountTx`, `StoreError`.
- Typed row/document structs plus high-level command functions for every former multi-file
  operation: `create_account_with_welcome`, `claim_mail`, `finalize_tasks`,
  `claim_achievement`, `commit_progression_change`, `send_admin_mail`,
  `restore_account_snapshot`, `dev_adjust_wallet`, and related operations.
- Read functions/views for Blueprint (`v_account_index`, `v_player_list`, `v_player_detail`,
  `v_mail_state`, `v_online_sessions`, `v_mail_claims`).
- Internal locked row helpers used only by command functions; callers never compose two
  commands expecting atomicity.

Sketch:

```rust
pub struct AccountId(pub uuid::Uuid);
pub struct Revision(pub i64);

pub enum StoreError {
    NotFound,
    StaleRevision { expected: Revision, actual: Revision },
    SessionSuperseded,
    AlreadyClaimed,
    Conflict(&'static str),
    Database(sqlx::Error),
}

impl Store {
    pub async fn begin_account(&self, id: AccountId, expect: Option<Revision>)
        -> Result<AccountTx<'_>, StoreError>;
    pub async fn claim_mail(&self, id: AccountId, mail_ids: &[i64], lease: &Lease)
        -> Result<ClaimOutcome, StoreError>;
}
```

### 7.2 SQLx and pool configuration

`[Proposal]` Use `sqlx` with Tokio and PostgreSQL, explicit runtime queries by default so
developers can compile without a live database; compile-time `query!` macros may be adopted
where a prepared offline cache is supported. No ORM; SQL stays reviewable. Map SQLSTATE
`23505` to `Conflict`, `40001` to retryable serialization, and `40P01` deadlock to a bounded
retry only for pure commands. Use explicit `pool.begin()` and rollback-on-drop guards;
never commit implicitly on drop.

Pool settings (provisional): one `PgPool` per process, `acquire_timeout=2s`,
`idle_timeout=300s`, `max_lifetime=1800s`, `test_before_acquire=true`, per-connection
`application_name`, `statement_timeout=5s`, `lock_timeout=1s`,
`idle_in_transaction_session_timeout=10s`. Proposed sizes: Local server 8, Private 16,
Public 16 to 32; Blueprint 4; tools 2; migration 1; PostgreSQL `max_connections` 100 to 200.
These are assumptions pending measurement; do not add PgBouncer unless measured connection
limits require it. Database work replaces synchronous file I/O on Tokio workers; store
operations are `.await` and must not hold `std::sync::MutexGuard` across awaits.

## 8. Transactions, ownership and concurrency

### 8.1 Per-account writer gate

`[Proposal]` The gate is a row lock on `game.accounts`:

```sql
BEGIN;
SELECT state_rev FROM game.accounts WHERE account_id = $1 FOR UPDATE;
-- verify revision if expected; verify session lease if this is a player command
UPDATE game.accounts SET state_rev = state_rev + 1, updated_at = now()
 WHERE account_id = $1;
-- apply typed rows/claim inserts/documents; insert audit/idempotency as applicable
COMMIT;
```

- Every writer of account-owned rows takes the gate first: game handlers, login/registration,
  finalization, Blueprint Developer Mode commands, checkpoint restore/clone and reconciliation
  writes.
- One account per game transaction. Batch admin mail writes `admin` rows without locking
  accounts; account mail claim locks one account. Multi-account tools process accounts in
  ascending `account_id` order in separate transactions unless a single atomic batch is
  required (none is proposed for game state).
- `READ COMMITTED` with explicit row locks is the default. Use `REPEATABLE READ READ ONLY`
  for consistent snapshot exports/Blueprint detail queries. Do not default to `SERIALIZABLE`;
  use unique constraints and locks as the primary correctness mechanism.

### 8.2 Transaction ownership for former multi-file operations

| Operation today | Target transaction owner and contents |
|---|---|
| `progression_net::commit` (bag, roster, state) | `commit_progression_change` locks account, validates revision/lease, writes bag/wallet/characters/roster/claims/documents, bumps `state_rev` |
| `claim_mail_items` (mail state, Welcome ledger, state, bag, roster) | `claim_mail` locks account, inserts claim row `ON CONFLICT DO NOTHING`, updates Welcome `claimed_at`, grants wallet/bag/character, records claims, bump revision; idempotent repeat returns no rewards |
| `finalize_finished_tasks` / journal | `finalize_tasks` locks account, inserts task/step claim rows, applies drops, activates successors, bumps revision in one transaction; no journal in DB mode |
| Achievement claim | `claim_achievement` locks account, inserts claim rows, applies grants, updates achievement document, bumps revision |
| Registration + Welcome entitlement | `create_account_with_welcome` inserts account/credential/initial rows, snapshots active template revision if enabled, inserts unique automatic delivery, audit/idempotency, one commit |
| Admin mail send | Blueprint `send_admin_mail` transaction inserts batch/messages/recipients, allocates ids, audit; post-commit notify hint only |
| Welcome template activation/policy/economy change | Blueprint transaction inserts immutable version, updates singleton active pointer, audit |
| Developer Mode edit / archive restore / clone | Server command under account lock, revision check, optional pre-snapshot, audit; Blueprint calls command via scoped service credential |
| Side-domain write (world/collection/guide/etc.) | One command updates document row, bumps account revision, commits |
| Checkpoint create | Consistent `REPEATABLE READ READ ONLY` export of account rows, hash/manifest, insert snapshot metadata/audit |
| Policy pointer change observed by server | Server reads active version/pointer (cache keyed by version), never mtime/fsize |

### 8.3 Session ownership and stale session prevention

`[Verified]` Today overlapping connections for one account both save and last writer wins;
no ownership/revision exists (`PHASE-III-HANDOVER.md:318-335`).

`[Proposal]` Default policy: one active gateway session per account with explicit takeover.
`ops.account_sessions` primary key `account_id`; login transaction takes account lock,
supersedes/expires old lease, inserts new `session_id`/`instance_id`/`conn_id`/
`revision_seen=state_rev`. Old connection's next command verifies the lease and generation
inside the transaction and receives `SessionSuperseded`, then is closed. Disconnect releases
lease; startup clears stale leases owned by dead instances; lease expiry is a cleanup aid,
not the correctness fence. Keep a config switch for reject-second-login, decision pending.
Blueprint/tools must either find no active session or explicitly force/supersede through the
server command and audit it. The existing port probe becomes a UI hint, not the safety check.

### 8.4 Idempotency and unique constraints

1. **State-based idempotency** `[Proposal]`: `INSERT ... ON CONFLICT DO NOTHING RETURNING 1`
   for mail claim, task finish/reward claims, achievement claims, level claims, Welcome
   entitlement. No row returned means already claimed; grant nothing; return protocol's
   idempotent outcome (for mail repeat `20604` result 0, no frames).
2. **Request idempotency** `[Proposal]`: `ops.idempotency_keys(scope, idem_key)` stores
   request hash/response for Blueprint mail send, registration API, reset/restore commands.
   Do not add idempotency to game protocol requests unless a stable client request id exists.
3. **Uniqueness table:** accounts username/role; Welcome automatic per account; mail state
   per account/mail; claim rows per domain/key; characters/roster; store limits; gacha batch
   rows; activity/day; dungeon rewards; savepoints/subregions; admin operation id/audit
   correlation.

### 8.5 Failure and deadlock behavior

- Storage error: roll back; leave in-memory session state unchanged; send the handler's
  existing failure response; emit no state-dependent frames.
- Contention/lock timeout: bounded retry only for pure transactions/read-mostly commands;
  never re-run a transaction that had external side effects; fail with retryable protocol
  error where protocol requires.
- Database unavailable: fail closed; never silently fall back to files in DB mode; sessions
  may still handle read-only in-memory actions per chosen policy, but no mutation is
  acknowledged.
- Lost connection mid-transaction: PostgreSQL rolls back; log; close session if connection is
  unusable; client relogs and reloads committed state.
- Corrupt document/unknown schema: fail command and log incident; never default to empty.
- Startup order: connect with bounded retry, verify schema version, register instance/heartbeat,
  clear stale leases, then bind listeners; no per-login journal recovery in DB mode.

## 9. Migrations, backups and health

### 9.1 Migrations and versioning

- SQL migrations live in `crates/tinsley-store/migrations/`, numbered forward-only; one
  migration runner (`tinsley-tools db migrate`) under a migration role/advisory lock.
  Application roles never run DDL; server/Blueprint verify expected schema version at startup.
- `_sqlx_migrations` records version/checksum/time; never edit an applied migration.
- Expand/backfill/contract for rolling upgrades; `CREATE INDEX CONCURRENTLY` in separate
  non-transactional files; data backfills in batches; schema changes have owner review.
- Every JSONB document has `doc_schema`; unknown schema fails closed. Document upgrades are
  explicit data migrations with reports, not lazy silent rewrites unless approved.

### 9.2 Backup, restore and health

- `[Proposal]` Pre-cutover logical/base backup plus verified restore drill into a scratch
  instance; production target RPO at most 5 minutes and RTO at most 30 minutes measured in a
  drill, not asserted. Enable data checksums; test page corruption detection.
- Keep legacy data directory read-only during Alpha; no automatic `.bak` or file fallback in
  DB mode. Export/snapshot operations are explicit commands; backup files live outside the
  database data directory when possible.
- Blueprint database health panel reports nullable, source-labelled values: connection status,
  schema version match, pool activity, heartbeat freshness, backup recency, audit chain status,
  integrity finding counts. Unknown is null, not healthy (ADR-006). No connection strings,
  row contents or absolute host paths in health responses.
- Integrity checks are read-only queries recorded with timestamps/results: orphan rows,
  negative wallets, duplicate claims, roster/character mismatches, ledger-vs-payload disputes,
  account without profile, Welcome entitlement anomalies. They never auto-repair without an
  explicit audited command.

## 10. Incremental adoption path

`[Proposal]` The database path is introduced behind an explicit storage mode; no dual writer:

- **C0 decisions and safety fixes (no DB wiring):** account identity/name rule, schema
  review, P0 Blueprint/archive/recorder fixes, baseline freeze, inventory manifest.
- **C1 store crate/schema/importer, no live consumer:** `tinsley-store`, schema v1, parser/
  normalizer/golden vectors, importer dry-run and reconciliation on copies.
- **C2 account/auth/registration/Welcome/session foundation:** account and credential tables,
  account API, login verification, session leases, registration transaction; still on
  disposable/closed stages only.
- **C3 server account persistence and core gameplay transactions:** mail claims, quest
  finalization, achievements, progression commit, bag/wallet/characters/store/gacha behind
  commands; lift-and-shift documents only where typed tables are not ready, then normalize.
- **C4 Blueprint and administrative integration:** admin tables, auth sessions/audit,
  mail/template/policy/economy transactions, read views, server command surface, checkpoint
  v2, backup/health.
- **C5 dual-mode verification and cutover:** extend sweep runner to DB mode; run G2-G7 gates;
  rehearsals H1-H3; switch a closed stage; keep file-mode fallback only for stages explicitly
  configured and never concurrently authoritative.
- **C6 decommission file seams and optional scaling:** remove per-login journals/recovery and
  legacy file writers after no-file-write release and retention decision; measure performance
  before claiming capacity; add PgBouncer or replication only on measured need.

## 11. Risks and unresolved items

| Item | Classification | Decision/impact |
|---|---|---|
| Account id type UUIDv7 vs bigint | Unresolved | Affects DDL, APIs, future launcher/directory references; UUIDv7 proposed |
| Username normalization | Unresolved | Blocks account/import/path rules; must be shared before import |
| Single-session default takeover vs reject | Unresolved | Affects `ops.account_sessions` and client result mapping |
| Audit chain/logic ownership | Unresolved | `admin.audit_log` append from server command needs narrow grant/function or ops table |
| Local PostgreSQL packaging | Unresolved | Deployment complexity for self-hosters; exact minimum version not selected |
| Snapshot payload storage | Unresolved | JSONB vs files vs normalized rows; restore transaction boundary |
| Legacy schema-1 mail recipient mapping | Unresolved | Historical rows without account_id need resolution/quarantine |
| u64/integer range | Risk | Validate bag/wallet/motive/equipment ids at import; avoid truncation |
| Performance/connection limits | Assumption | Proposed pool sizes and latency thresholds are unmeasured |
| Blueprint direct write removal | Risk | Must land with server command surface; no game write grants in any mode |
| Cutover timing | Risk | Full verified PostgreSQL cutover not feasible by 31 Dec 2026; see migration plan |
| Silent document corruption | Risk | `doc_schema` fail-closed policy differs from current loaders; requires tests |

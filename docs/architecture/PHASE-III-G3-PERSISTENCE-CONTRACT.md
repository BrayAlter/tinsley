# Phase III G3 Persistence and Transaction Contract

Status: G3 implementation contract (database-mode gameplay persistence).
Baseline: G2 commit `47c5ad7237b7ea75719f723782be942f6cf40d84`,
PostgreSQL 17.12, schema version 3. Migration `0004` adds the G3 gameplay
schema (version 4); migration `0005` adds read-only server SELECT grants on the
active Blueprint reward-policy/economy configuration tables (schema version 5).

This document fixes the shared schema, runtime envelope, store API and
transaction rules before parallel G3 implementation. Parallel workstreams
must not introduce a second persistence interface or a conflicting commit
path.

## 1. Authority and boundaries

- In gated database mode PostgreSQL is the single authoritative store for all
  migrated mutable gameplay state. There is no dual write to JSON files.
- Legacy JSON files are read only by explicit migration/import tooling on
  isolated read-only copies. Server DB mode must not read account save files
  and must not write account save files.
- Static authored datasets (`tasks.json`, `items.json`, drops, catalogs,
  locale tables, recordings, artwork) remain file-based.
- Every gameplay mutation in DB mode runs inside one account transaction:
  validate lease and revision, apply all related changes, record operation
  identity when applicable, bump `state_rev`, commit, then emit the successful
  protocol response. Database errors roll back and fail closed.
- A stale, superseded, expired or revoked session cannot commit. The revision
  fence is enforced inside the same transaction that writes gameplay state,
  not only in a separate lease helper.
- Database-mode handlers do not fall back to a file writer on error.

## 2. G3 schema (migration 0004)

`crates/tinsley-store/migrations/0004_g3_gameplay.sql` (forward-only, owned by
`tinsley_migrator`) adds or extends:

Core relational tables (identity, ownership, quantities and uniqueness are
constrained in SQL):

- `game.wallet_legacy` (`account_id` PK/FK, `amount bigint >= 0`) or an
  equivalent single-currency column/table so the legacy scalar wallet is not
  lost; multi-currency balances remain in `game.wallets` (`money_type`,
  `amount >= 0`).
- `game.characters` extended as needed for character progression from
  `progression.chars` plus a constrained legacy level table (for example
  `game.character_levels(account_id, inst_id, level >= 1, exp >= 0)`) for the
  separate `chars_<account>.json` level map so neither legacy view is lost.
- `game.unique_items` for motives and equipment, with relational identity
  (`account_id`, `kind`, `uniq_id`, `item_id`) and typed/versioned JSONB only
  for nested attributes/refinement data.
- `game.team_state(account_id PK, slot >= 0)` and
  `game.team_members(account_id, position >= 0, inst_id, char_id, gems jsonb
  array, PK(account_id, position), UNIQUE(account_id, inst_id))`.
- `game.account_roster` (ordered roster) and `game.bag_items` (`count > 0`) are
  authoritative.
- `game.achievement_state(account_id, achievement_id, progress >= 0,
  completed bool, claimed bool, claimed_group bool, finish_time_ms, PK)`.
- `game.account_mail` is authoritative for per-account read/claimed/deleted/
  delivered state; `game.welcome_deliveries` keeps immutable template snapshot
  and `delivered_at`/`claimed_at`.
- Quest tables: relational `game.quest_states` for active main/map/side tasks
  (task id, task type, slot, step index, progress/finished arrays, subquest
  flag), relational completion/finish-claim tracking, and `game.account_claims`
  with domain `quest_reward` for once-per-account action reward claims.
- `game.account_operations(operation_id uuid PK, account_id FK, session_id,
  operation_kind, operation_key, request_hash, result_revision, details jsonb,
  created_at, UNIQUE(account_id, operation_kind, operation_key) WHERE
  operation_key IS NOT NULL)` for grounded operation identity and replay
  checks.

Complex domains that remain nested legacy structures are stored as explicit,
named, versioned domain documents in `game.account_documents` (`domain`,
`doc_schema`, `doc_rev`, `doc`) rather than one copy of `prog_<account>.json`.
Examples: `progression.profile`, `progression.activity`, `progression.gacha`,
`progression.store`, `progression.house`, `progression.affinity`,
`progression.constellation`, `progression.world_skill`, `progression.talents`,
`progression.observe`, `progression.coffee`, `progression.intel`,
`progression.case`, `progression.world_clock`, `progression.vitality`,
`progression.buffs`, `progression.team_temp`, `progression.social`,
`progression.misc`. Identity, ownership, quantities, roster, bag, wallet,
characters, equipment/motives, quests, achievements, mail and claims must be
projected into their relational tables, not left only in documents.

Helper-owned legacy domains stay explicit documents: `unlock_read`, `collect`,
`interact`, `npc_interact`, `guide`, `world`, `events` (login day),
`newbie`, `acttask`, `affinity_quest`, `story_letters`, plus a constrained
mail/welcome projection. Every document write increments `doc_rev`.

Grants: `tinsley_server` gets the required DML on new G3 tables and keeps
existing privileges plus read-only SELECT on the active Blueprint reward policy
and economy configuration tables (migration `0005`); `tinsley_blueprint` keeps
read-only game views and admin CRUD; no PUBLIC grants; no runtime role gets DDL.

## 3. Runtime state envelope (schema_version 1)

`Store` exchanges one explicit JSON envelope with the server. It is a runtime
aggregate, not a database storage format: the store decomposes it into the
relational tables and domain documents above and reconstructs it on load.

```json
{
  "schema_version": 1,
  "progress": {
    "role_id": 0,
    "gender": 1,
    "role_name": "",
    "second_role_name": "",
    "named": false,
    "map_id": 0,
    "task": null,
    "items": [[1001, 2]]
  },
  "progression": { "...": "legacy progression::State JSON including explicit wallet, chars, motives, equipment, side_tasks, activity, gacha, store, house, affinity, case, world clock, temp_team, task claims, patrol kills" },
  "achievements": {
    "progress": {}, "completed": [], "claimed": [],
    "claimed_groups": [], "finish_time": {}
  },
  "mail_state": { "claimed": [], "deleted": [], "delivered": [], "read": [] },
  "roster": [1001, 1002],
  "team": { "slot": 1, "members": [[1001, 1001, [[slot, item, state]]]] },
  "chars": { "1001": [1, 0] },
  "wallet": 0,
  "documents": {
    "unlock_read": [],
    "collect": {},
    "interact": {},
    "npc_interact": {},
    "guide": {},
    "world": {},
    "events": 0,
    "newbie": {},
    "acttask": {},
    "affinity_quest": {},
    "story_letters": {}
  }
}
```

Rules:

- Missing `progress` or `progression` means a fresh account with no saved
  legacy row; the store returns explicit defaults/null where applicable, never
  a fabricated legacy file.
- All arrays/maps are validated for duplicate ids, negative counts, invalid
  numeric shapes and invalid types. `bag_items` requires positive counts;
  wallets require non-negative amounts; characters require level >= 1 and
  exp >= 0; roster requires unique positive character ids; team members
  require unique instance ids.
- `wallet` is the legacy scalar mirror of currency 1; `progression.wallet`
  is authoritative for `game.wallets`.
- `chars`/`progress.chars` are synchronized into character tables; both legacy
  views must survive load/commit round trips.
- `mail_state` arrays are projected into `game.account_mail` timestamps, and
  welcome mail ids also update `game.welcome_deliveries.claimed_at` in the
  same transaction. Welcome claim rewards are therefore committed with the
  bag/wallet/roster changes.
- `documents` keys are fixed; unknown keys fail closed or are rejected.

## 4. Store API (re-exported from `tinsley_store`)

```rust
pub const G3_STATE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Default)]
pub struct G3WriteOptions {
    pub operation_kind: Option<String>,
    pub operation_key: Option<String>,
    pub request_hash: Option<String>,
    pub expected_revision: Option<Revision>,
}

#[derive(Debug, Clone)]
pub struct G3CommitResult {
    pub revision: Revision,
    pub operation_id: Option<uuid::Uuid>,
    pub idempotent_replay: bool,
    pub welcome_delivered: u64,
    pub welcome_claimed: u64,
}

impl Store {
    /// Reconstruct the runtime envelope for an account. Missing rows return
    /// explicit defaults/null; never reads or writes files.
    pub async fn load_account_state(&self, account_id: AccountId)
        -> Result<serde_json::Value, StoreError>;

    /// One transaction: lock account and session, enforce active lease and
    /// revision fence, validate envelope, synchronize all relational tables
    /// and documents, update mail/welcome timestamps, record operation
    /// metadata, bump state_rev and session revision, commit.
    pub async fn commit_account_state(
        &self,
        lease: &SessionLease,
        state: &serde_json::Value,
        options: &G3WriteOptions,
    ) -> Result<G3CommitResult, StoreError>;

    /// Read-only list of Welcome entitlement rows for an account (no file
    /// fallback). Existing accounts without a row get an empty list.
    pub async fn load_welcome_notices(&self, account_id: AccountId)
        -> Result<Vec<serde_json::Value>, StoreError>;

    /// Mark undelivered Welcome rows delivered exactly once and return them.
    /// Idempotent; no new entitlement is created here.
    pub async fn deliver_welcome_notices(&self, account_id: AccountId)
        -> Result<Vec<serde_json::Value>, StoreError>;

    /// Admin/static recipient mail from DB for an account.
    pub async fn load_admin_mail_for_account(&self, account_id: AccountId)
        -> Result<Vec<serde_json::Value>, StoreError>;
}
```

Commit error semantics:

- `SessionSuperseded`, `SessionExpired`, `AccountInactive`, `StaleRevision`
  and plain database errors roll back every table/document change.
- The session revision fence is checked in the same transaction as the state
  writes, including `game.accounts.state_rev` vs `lease.revision_seen`.
- `operation_key` is optional and is used only where operation semantics
  justify it. Same key + same request hash returns the committed revision with
  `idempotent_replay=true` without writing again; different hash conflicts.
  Ordinary player actions that are legitimately repeatable do not pass an
  operation key.
- A failure closes or discards the server connection state; no partial
  in-memory save succeeds and no success response is emitted.

## 5. Server database-mode integration

- A task-local G3 session context stores the loaded envelope, helper-domain
  documents, dirty markers, account id and store handle.
- At successful DB login (after password verification and lease acquisition)
  the server calls `load_account_state` and populates existing runtime structs
  (`Progress`, `progression::State`, achievement state, mail state, roster,
  team, chars, wallet and helper documents). No account file is read.
- Account-file helper load/save functions in DB mode read/write the task-local
  cache instead of the filesystem. File writers remain unchanged for file
  mode and tests. Filesystem write audit in DB mode must report zero account
  save-file writes.
- At the end of each authenticated app command that produced a protocol
  mutation, before any success frame is written, the server serializes the
  current local state plus helper documents into the envelope and calls
  `commit_account_state` with the current lease and the session's operation
  metadata.
- On success the server updates its local `SessionLease.revision_seen` to the
  returned revision and emits the accepted frame ordering. On commit failure
  it sends no success reply, logs only a safe error category and closes the
  connection so the next connection reloads committed state.
- Login/reconnect never reads account files in DB mode. Disconnect releases
  only the owned lease.
- Mail/Welcome DB mode uses `load_welcome_notices`/
  `deliver_welcome_notices`/`load_admin_mail_for_account`; immutable template
  snapshot and entitlement creation stay in registration. Static authored
  mail remains a file-based dataset.
- Reward-policy and economy database mode uses
  `load_active_reward_policy_doc`/`load_active_economy_doc` at session
  initialization; the server evaluates quest/achievement/collection policy and
  Vitality overrides from the active DB configuration rather than local JSON.

## 6. Blueprint database-mode integration

- Blueprint database mode is explicitly gated (no silent fallback to local
  JSON). It connects with the least-privilege `tinsley_blueprint` role for
  read models and admin configuration tables.
- Game-state mutations and account status changes are server-owned: Blueprint
  calls the loopback server account API or the server admin command interface
  with a scoped service token. Blueprint must not write `game` tables directly.
- Unsupported database-mode operations fail closed with a clear unavailable
  response instead of performing a local file mutation.
- Account list/detail, status changes and Welcome configuration are the
  minimum isolated database-mode management integration.

## 7. Legacy import and verification

- The migration tool imports an explicit envelope per account from read-only
  legacy copies through validated transformations, using the same schema
  decomposition, with content hashes, repeatability, quarantine and full
  reconciliation.
- Failure-injection tests must show rollback leaves no partial bag, wallet,
  character, quest, achievement, mail or Welcome claim changes.
- Concurrent commits on one account serialize through the account row lock;
  stale second sessions cannot pass the revision fence.
- A database with new committed gameplay writes cannot be rolled back to an
  older JSON snapshot without reconciliation; this is a documented cutover
  limitation, not a dual-write recovery promise.

## 8. Baseline closure checks (G2 clarifications)

- Backup/restore reported 35 tables at G2 closure: 34 schema tables created by
  migrations 0001-0003 plus `public._sqlx_migrations` (migration metadata).
  At G3 closure (schema version 5) migrations 0001-0005 create 43 application
  tables plus the migration metadata table (migration 0005 only adds grants,
  no tables).
- Database integration tests execute real PostgreSQL queries only when the
  documented environment URLs are set; without them they skip with an
  explicit message and still count as passed in the Rust test harness.
- The G1 Alpha sweep replay-wait failures and quiet rerun evidence remain
  preserved in the G2 report and local evidence files.

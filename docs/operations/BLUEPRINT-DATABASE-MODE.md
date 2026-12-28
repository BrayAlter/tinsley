# Blueprint database mode (G3/G4 isolated development integration)

Status: **G3/G4 isolated development mode only**. Blueprint can optionally
connect to PostgreSQL as the least-privilege `tinsley_blueprint` role for
database read models, account management through the server-owned account API,
Sparrow Post admin mail on `admin.mail_*`, Welcome / reward policy / economy
admin configuration, merged audit and database health posture. Default Blueprint
behavior is unchanged: with no database-mode variables set, Blueprint runs file
mode exactly as before. This is not a production cutover and must not be exposed
beyond the isolated development host.

G4 adds the full endpoint/view compatibility matrix in
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` (feature, file mode,
DB mode status, authorization, persistence, tests, required work).

Related: `docs/architecture/PHASE-III-G3-PERSISTENCE-CONTRACT.md`,
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md`,
`docs/operations/SERVER-DATABASE-AUTH-MODE.md`,
`docs/operations/LOCAL-POSTGRESQL-DEV.md`,
`docs/blueprint/API-CONTRACT.md`, `docs/blueprint/SECURITY-MODEL.md`.

## 1. Explicit database-mode gate and startup

Default/file mode is selected when none of the variables below are present.

Database mode requires **all** of:

| Variable | Required value | Notes |
|---|---|---|
| `TINSLEY_BLUEPRINT_DB_MODE` | `1` | Any other non-empty value fails startup. Setting any other DB-mode variable without `TINSLEY_BLUEPRINT_DB_MODE=1` also fails startup (no silent fallback to file mode). |
| `TINSLEY_BLUEPRINT_DATABASE_URL` | `postgresql://tinsley_blueprint:<password>@host:port/db...` | Must use the `tinsley_blueprint` role. Missing/empty/wrong-role/malformed URL fails startup. Never logged; redacted in `Debug` output. |

Optional account-management settings:

| Variable | Default | Notes |
|---|---|---|
| `TINSLEY_SERVER_ACCOUNT_API_URL` | unset (account mutations unavailable) | Must be loopback `http://` (also accepts `https://`/`localhost`/`[::1]` validation; Blueprint's built-in client currently uses loopback HTTP). Non-loopback or credentials in the URL fail startup. |
| `TINSLEY_SERVER_SERVICE_TOKEN` | unset (account mutations unavailable) | Scoped service bearer token for the server account API. Providing a token without an account API URL fails startup. Never logged or audited. |

Database mode is isolated-development only: `TINSLEY_BLUEPRINT_ENVIRONMENT=live`
with database mode enabled fails startup.

Startup sequence in database mode (`AppState::new`):

1. Validate the explicit gate (`Config::try_from_env` / `DbModeConfig::from_raw`).
2. Connect through `tinsley-store` (`Store::connect`) with the
   `tinsley_blueprint` role and `application_name=tinsley-blueprint`.
3. `Store::check_schema_version()` — fail closed if the database schema version
   differs from the version embedded in `tinsley-store` (currently schema
   version 7, the highest of migrations `0001`–`0007`; `0006` adds the G4
   Blueprint read views and `0007` adds the column-only mail delivery grant).
4. Only after a successful connection/schema check, initialize Blueprint's local
   private state. In database mode Blueprint **skips** local `mail.json`
   migration and does **not** create `welcome_mail.json`, `reward_policy.json`,
   `economy_profiles.json` or `economy_active.json`.
5. Connection or schema-check failures abort startup; there is no fallback to
   local file mode.

Stored error messages never include database URLs or tokens.

## 2. Role and privilege boundary

- Blueprint connects only as `tinsley_blueprint`.
- Reads use `game.v_account_summary`, `ops.v_online_sessions`,
  `game.v_mail_claims`, readable columns of `game.welcome_deliveries` /
  `game.account_mail`, the G4 read views granted by migration `0006`
  (`game.v_player_progress`, `game.v_player_characters`, `game.v_player_roster`,
  `game.v_player_inventory`, `game.v_player_wallets`,
  `game.v_player_wallet_legacy`, `game.v_player_unique_items`,
  `game.v_player_quest_states`, `game.v_player_quest_completions`,
  `game.v_player_quest_accepted`, `game.v_player_team_state`,
  `game.v_player_team_members`, `game.v_account_snapshots`,
  `access.v_invite_codes`, `access.v_registration_settings`),
  `admin.audit_log`, admin mail tables
  (`admin.mail_batches`, `admin.mail_messages`, `admin.mail_recipients`) and the
  admin configuration tables (`admin.welcome_template_revisions`,
  `admin.welcome_active`, `admin.reward_policy_versions`,
  `admin.reward_policy_active`, `admin.economy_profiles`,
  `admin.economy_active`). `GET /api/database/health` asserts SELECT on all
  required read relations (including `game.v_player_*`, `game.v_account_snapshots`
  and the `access.v_*` views).
- Blueprint's G4 read views are `security_invoker`; Blueprint holds only column
  `SELECT` on the base `game`/`access` columns those views expose and **no write
  privilege (INSERT/UPDATE/DELETE) on any `game` or `access` table**. Snapshot
  payloads (`game.account_snapshots.payload`), invite code hashes
  (`access.invite_codes.code_hash`) and credential material are never granted.
  Gameplay progression/inventory/characters/quests, snapshot metadata and
  invite/registration-policy reads are available read-only through these views;
  every gameplay/snapshot/access mutation remains server-owned and fails closed.
- Blueprint `admin` writes are limited to admin mail rows (Sparrow dispatch/test
  mail), immutable Welcome/policy/economy configuration rows and append-only
  `admin.audit_log` via `admin.audit_append`. Migration `0007` adds no Blueprint
  grant; it grants `tinsley_server` only column-level
  `UPDATE (delivered_at)` on `admin.mail_recipients` (server delivery
  projection; no other `admin.mail_recipients` write grant, the server keeps
  `SELECT` from `0004`). Blueprint keeps its own `admin.mail_*` DML from `0003`
  and never updates delivery timestamps on behalf of the server.
- Account status/session/credential/invite mutations are server-owned: Blueprint
  calls the loopback server account API with the scoped service token.
- Blueprint local admin authentication (`admins.json`, `audit.jsonl`) remains in
  the Blueprint private state directory (`bp_dir`) and is unchanged.

## 3. Endpoints and behavior in database mode

### 3.1 Read models (existing Blueprint shapes preserved)

- `GET /api/players?q=&limit=&offset=&class=` — in database mode reads accounts
  from `game.v_account_summary` with online flags from `ops.v_online_sessions`
  and gameplay summaries from the `game.v_player_*` read views
  (`v_player_progress`, `v_player_team_state`, `v_player_roster`,
  `v_player_quest_states`, `v_player_quest_completions`). Preserves the
  `{total, players:[...], class_counts, ...}` shape and adds explicit database
  fields (`account_id`, `status`, `role_id`, `state_rev`, `existing_account`,
  `created_at_ms`, `updated_at_ms`, `online_sessions`, `database_mode:true`,
  `source`). Level (`team_level`), team exp, map/location, current task,
  roster count, active quests and completed-task counts come from those views;
  world-level/current-task-objective placeholders remain explicit and local save
  JSON is never read.
- `GET /api/players/{account}` — database mode resolves by display name or
  account UUID and returns the same top-level keys plus `account_id`, `status`,
  `role_id`, `state_rev`, `online_sessions_detail` (from
  `ops.v_online_sessions`), `recent_admin_audit` (from `admin.audit_log`),
  `database_mode:true` and `persistence`. G4 returns a `mail` dossier
  (`claimed_ids`, `deleted_ids`, `admin_mails`, `claims`, `welcome_deliveries`)
  from readable views/admin mail tables, read-only gameplay data
  (`characters`, `roster`, `wallet`, `wallet_legacy`, `inventory`,
  `unique_items`, `quests`, `team`) from the `game.v_player_*`
  views granted by `0006`, and a `gameplay` block (`available:true`,
  `status:"available"`, `read_only:true`, `unavailable_surfaces:
  ["developer_edits","gameplay_mutations","snapshot_create_restore"]`, view
  rows). `account_snapshots` is `available:true` with
  `status:"metadata_only"` and `items` from `game.v_account_snapshots`
  (payload excluded; create/restore server-owned). Local save JSON is never read.
- `GET /api/overview` — database mode reports `database_mode:true` and a
  `database` source block; `registered_accounts`, account class counts and
  `online_players`/`online_source` come from `game.v_account_summary` and
  `ops.v_online_sessions` instead of local saves/sessions.json.
- `GET /api/audit` — database mode merges durable `admin.audit_log` rows with
  local `audit.jsonl` (filters actor/action/q/limit preserved), labels each entry
  with `source` (`admin.audit_log` or `blueprint_local_audit`), redacts detail
  values and drops near-duplicate mirrored rows. File mode shape is unchanged.
- `GET /api/database/health` — database mode only (503 `DB_MODE_UNAVAILABLE` in
  file mode). Returns `mode`, `status` (`ok`/`degraded`/`unavailable`),
  `connected`, `schema_version`/`expected_schema_version`/`schema_ok`, `role`,
  `database`, `latency_ms`, pool size/idle, `account_api_configured`,
  `game_write_privilege` (must be false), `checks` (including `read_grants`),
  `readable` relation grants, `recommended_grants` (granted status per required
  read view, all granted by `0006`) and `missing_grants`. Health is `ok` only
  when schema, role, all required read relations, all required read-view grants
  and the no-write assertion pass. Never includes URLs, passwords or tokens.
- `GET /api/archive/checkpoints` — database mode keeps read-only listing of
  legacy local checkpoint directories (`inspect`/`verify` also remain local
  read-only reads) and adds `database_mode:true`,
  `legacy_mode:"local_checkpoint_directory"` plus a `database_snapshots` block
  (`available:true`, `status:"metadata_only"`, `read_only:true`,
  `metadata_only:true`, `source:"game.v_account_snapshots"`, bounded `items`
  metadata without payload, `mutations:"unavailable: server-owned"`).
  `POST /api/archive/checkpoints`, `/clone` and `/restore` fail closed (§4).
- `GET /api/capabilities` adds `database_mode`, `database_health` (implemented),
  `gameplay_read_models` (implemented), `account_snapshots` (partial) in DB
  mode; `players` is implemented in DB mode; `sparrow_post_mail` remains
  `partial`; `archive_checkpoints` remains `partial`; `quest_inspector` is
  implemented in DB mode (authored task metadata stays local). Capability
  notes describe the `game.v_player_*`/`game.v_account_snapshots`/`access.v_*` read
  views and server-owned mutation boundaries. Catalog, metadata, monitor and
  other read-only local views keep working.

### 3.2 New database-mode account endpoints

All account endpoints return `503` with `{"error":{"code":"DB_MODE_UNAVAILABLE",...}}`
in default file mode. In database mode reads come from the read views; mutations
require owner/admin plus a configured loopback account API and service token
(otherwise fail closed with `503 DB_MODE_UNAVAILABLE`).

| Method & path | Behavior |
|---|---|
| `GET /api/accounts?q=&status=&limit=&offset=` | Search/list accounts from `game.v_account_summary` with online session counts. `q` matches display name, account id, status or role id; `status` filters `invited|active|suspended|disabled|deleted`. |
| `GET /api/accounts/{id}` | Account detail by UUID or display name, online sessions from `ops.v_online_sessions`, recent admin audit from `admin.audit_log`. |
| `POST /api/accounts/{id}/status` | Owner/admin. Body `{action:"suspend"|"restore"|"disable"|"delete", reason?, confirm:"<account id>"}`. Confirm must echo the account id (case-insensitive). Proxies `POST /account-api/v1/accounts/{id}/status`. |
| `POST /api/accounts/{id}/sessions/revoke` | Owner/admin. Body `{confirm:"REVOKE SESSIONS"}`. Proxies `POST /account-api/v1/sessions/revoke`. |
| `POST /api/accounts/{id}/credential-reset` | Owner/admin. Body `{confirm:"RESET CREDENTIAL", expires_in_seconds?, must_change?}`. Proxies `POST /account-api/v1/accounts/{id}/credential-reset`; the one-time `tenr_...` enrollment ticket is returned once and never logged/audited. |
| `POST /api/accounts/invites` | Owner/admin. Body `{confirm:"CREATE INVITE CODE", max_uses?, expires_in_seconds?, note?}`. Proxies `POST /account-api/v1/invites`; the one-time `tinv_...` code is returned once and never logged/audited. |
| `GET /api/accounts/invites` | Any authenticated read. Invite history from `access.v_invite_codes` (metadata only; `code_hash` is never exposed). Returns `count`, `invites`, `database_mode:true`, `source`. |
| `GET /api/accounts/registration-policy` | Any authenticated read. Current registration policy from `access.v_registration_settings`; read-only (policy changes remain server-owned). |

Successful responses include `{"ok":true,"database_mode":true,"via":"server_account_api","result":<server API JSON>}`.
Server error statuses are preserved with code `ACCOUNT_API_REJECTED`; connection
failures map to `502 ACCOUNT_API_UNAVAILABLE`. Raw URLs/tokens are never
returned in errors or audit details.

### 3.3 Welcome Mail in database mode

Existing endpoints keep their paths, confirm tokens and response shape:

- `GET /api/mail/welcome` — active/enabled state from `admin.welcome_active`,
  immutable revision history from `admin.welcome_template_revisions`, process-local
  draft (see limitation), delivery/test statistics from `game.welcome_deliveries`
  joined with `game.account_mail` (counts + latest 500 entries per list), local
  audit entries, and a `persistence` block describing the database boundary.
- `PUT /api/mail/welcome/draft` — validates sender/subject/body/attachments
  through the same Blueprint validation path (including protected items from the
  active `admin.reward_policy_*` version) and stores the draft **in memory only**
  for this Blueprint process. No local `welcome_mail.json` is written.
- `POST /api/mail/welcome/activate` (`confirm:"ACTIVATE WELCOME MAIL"`) — validates
  the in-memory draft, then calls `tinsley-store` `publish_welcome_template`
  (immutable revision insert + admin audit) followed by `set_welcome_active`
  (active pointer + enabled). Admin audit rows are written by the store helpers;
  Blueprint also appends local audit `mail.welcome_activate`.
- `POST /api/mail/welcome/disable` (`confirm:"DISABLE WELCOME MAIL"`) — calls
  `tinsley-store` `disable_welcome`; previously delivered mail is preserved.
- `POST /api/mail/welcome/enable` (`confirm:"ENABLE WELCOME MAIL"`) — validates the
  active revision and calls `set_welcome_active(Some(rev), true)`.
- `POST /api/mail/welcome/test` (`confirm:"SEND TEST WELCOME MAIL"`,
  `source:"draft"|"active"`) — validates the tester account against
  `game.v_account_summary` and writes one `admin.mail_batches` row,
  `admin.mail_messages` row (`[Test] ` subject prefix, `welcome_test_*` batch id)
  and `admin.mail_recipients` row in one transaction, plus admin/local audit. It
  never creates an automatic Welcome entitlement. `admin.mail_messages.expires_at`
  is `NOT NULL`; database-mode test mail uses `i64::MAX` as the documented
  "no expiry" sentinel. Character-acquisition attachments validate ownership
  against `game.v_player_roster` and refuse a duplicate-owned character.

Delivery/claim boundary: Blueprint owns template configuration and test-mail
rows. Automatic entitlement snapshot creation (registration) and mailbox
read/claim/delete timestamps (`game.welcome_deliveries`,
`game.account_mail`) are server-owned. Blueprint has no write grant on those
`game` tables and cannot create/claim automatic Welcome mail.

### 3.4 Reward policy in database mode

- `GET /api/rewards/policy` — reads the active version from
  `admin.reward_policy_active` joined to `admin.reward_policy_versions`. If no
  active row exists, returns an implicit default identity policy version 1
  (`updated_at_ms:0`) without writing to the database.
- `PUT /api/rewards/policy` (`confirm:"APPLY POLICY"`, `reason` required) — same
  normalize/validate/evaluate path as file mode, then one transaction inserts
  the immutable `admin.reward_policy_versions` row (version 2 for the first
  persisted change, preserving file-mode version numbering after the implicit
  default version 1), updates `admin.reward_policy_active`, and appends
  `admin.audit_log` (`rewards.policy_update`, reason captured in audit detail).
  The `policy` JSONB column stores a full `RewardPolicy` (`global`, `categories`,
  `sources`, `protected_item_ids`, `limits`).
- `POST /api/rewards/reset` (`confirm:"RESET POLICY"`) — publishes a new default
  identity policy version and activates it in one transaction (`rewards.policy_reset`).
- `POST /api/rewards/preview` — evaluates the active saved policy from the
  database (or the optional draft policy) with the shared `tinsley-policy` engine;
  never mutates state.

### 3.5 Economy profiles in database mode

- `GET /api/economy/profiles` — reads `admin.economy_profiles` (ordered by
  creation) and `admin.economy_active.profile_id`. A virtual default profile is
  shown when no default row exists. Response shape (`active_profile_id`,
  `profiles`, `applied_fields`, `unsupported_fields`) is preserved.
- `POST /api/economy/profiles` — owner/admin; inserts one `admin.economy_profiles`
  row (`profile_id` + `profile` JSONB matching `EconomyProfile`) and appends
  `admin.audit_log` (`economy.profile_create`). Duplicate names conflict.
- `PUT /api/economy/profiles/{id}` — updates the stored profile JSON, increments
  `version`; if active, updates `admin.economy_active.active_version` in the same
  transaction (`economy.profile_update`).
- `POST /api/economy/profiles/{id}/activate` (`confirm:"ACTIVATE PROFILE"`) —
  updates the profile `activated_at_ms` and `admin.economy_active`
  (`economy.profile_activate`). Activating `default` when no DB row exists clears
  the active pointer.
- `POST /api/economy/profiles/{id}/deactivate` — sets the active pointer back to
  the default profile (or NULL for the virtual default) in one transaction
  (`economy.profile_deactivate`).
- Unsupported fields are still reported honestly in `unsupported_fields`; v1
  server field application remains limited to the supported Vitality fields.

### 3.6 Sparrow Post mail in database mode (G4)

- `GET /api/mail/options` — database mode lists `all` plus non-deleted accounts
  from `game.v_account_summary` (no local save discovery) and returns
  `database_mode:true`, `source`.
- `POST /api/mail/preview` — resolves recipients from the database (display name
  or account UUID), reads protected item ids from the active
  `admin.reward_policy_*` version and validates attachments through the shared
  catalog path. Character-acquisition ownership is validated against
  `game.v_player_roster` (migration `0006`): if every selected recipient already
  owns the character the preview is rejected (duplicate dispatch refused); if
  only some own it a warning is returned; an acquisition without a canonical
  character id fails closed. Local save JSON is never read. Response shape is
  preserved with `database_mode:true`, `source`.
- `POST /api/mail/send` (`confirm:"SEND"`) — validates through the same DB
  preview (including roster-based duplicate-character refusal), then in one
  transaction inserts `admin.mail_batches` (`mode`
  `broadcast`/`targeted`, optional `note`), `admin.mail_messages` (sender
  `Sparrow Post`, `expires_at = i64::MAX` sentinel when no expiry) and
  `admin.mail_recipients` (resolved account UUID + display label; broadcast
  materializes one recipient row per existing non-deleted account), then appends
  `admin.audit_log` (`mail.send`) and local Blueprint audit. No local
  `mail.json`/`mail_deliveries.json` is read or written. Response preserves
  `batch_id`, `sent_to`, `mail_ids`, `sent_at_ms` plus `database_mode:true`,
  `via:"admin_mail_tables"`.
- `GET /api/mail` — database mode builds delivery/claim history from
  `admin.mail_batches/mail_messages/mail_recipients` joined against readable
  `game.v_mail_claims` columns, returning the same `{deliveries,
  migration_warnings}` shape plus `database_mode:true`, `source`, `note`.
  Delivery/claim timestamps beyond projected rows remain server-owned.
- The server reads `admin.mail_*` rows for an account at login/session
  initialization (`load_admin_mail_for_account`) and stamps
  `admin.mail_recipients.delivered_at` once through the delivery projection
  using the column-only grant from migration `0007`; Blueprint does not push
  live in-session refreshes in database mode.

### 3.7 Database health and read-only failure surfacing (G4)

`GET /api/database/health` reports the runtime least-privilege posture described
in §3.1. All required read views are granted by forward-only migration `0006`
(`recommended_grants` all `granted:true`, `missing_grants:[]`); if a view ever
disappears health drops to `degraded` and lists it. Blueprint never requests
elevated privileges at runtime. See
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` §4 for the remaining
server-owned gaps (snapshot mutations, live mail refresh/claim projection).

### 3.8 Legacy local views remain file-backed

Blueprint admin authentication and local audit stay on `admins.json` and
`audit.jsonl` under `bp_dir` (unchanged in database mode; local audit entries
are merged into `GET /api/audit` with `source:"blueprint_local_audit"`). Static
authoring and diagnostic surfaces remain file-backed by design:

- `api_auth` (login/session/CSRF/admin CRUD) and `api_brand` artwork;
- `api_catalog`/`api_entities`/`api_metadata` authored datasets and assets;
- `api_builds` local binary scan and `api_monitor` local logs/metrics/history;
- `api_foundry` local diagnostics/recordings and `api_services` local process
  control (gateway/services only; never game-state JSON);
- legacy local checkpoint `list`/`inspect`/`verify` (read-only).

None of these surfaces fall back to reading local save files for
database-backed data, and database mode still never creates `mail.json`,
`mail_deliveries.json`, `welcome_mail.json`, `welcome_deliveries.json`,
`welcome_test_history.json`, `reward_policy.json`, `economy_profiles.json` or
`economy_active.json`.

## 4. Fail-closed unsupported operations in database mode

These operations return HTTP `503` with `code:"DB_MODE_UNAVAILABLE"` and write
nothing locally:

- `POST /api/archive/checkpoints`, `POST /api/archive/clone` and
  `POST /api/archive/restore` — local file checkpoint mutations; database
  snapshot create/clone/restore mutations are not implemented in Blueprint
  (metadata reads come from `game.v_account_snapshots`). Existing read-only
  archive `list`/`inspect`/`verify` remain available for legacy checkpoint
  directories.
- `GET /api/quests/inspect` and `GET /api/quests/export` — **no longer fail
  closed in database mode**: they read authored local task metadata plus player
  quest state from the read-only `game.v_player_quest_states`,
  `game.v_player_quest_completions`, `game.v_player_quest_accepted` and
  `game.v_player_progress` views (migration `0006`); local save files are never
  read or written. Unknown accounts return `404`.
- `POST /api/players/{account}/dev/items`, `POST /api/players/{account}/dev/wallet`
  — direct local save edits are rejected; gameplay mutations are server-owned in
  DB mode.
- Account status/session/credential/invite mutations when
  `TINSLEY_SERVER_ACCOUNT_API_URL` or `TINSLEY_SERVER_SERVICE_TOKEN` is absent.

Sparrow Post `POST /api/mail/send` is **not** fail-closed in database mode: it
validates through the DB preview and writes `admin.mail_*` transactionally
(§3.6) without reading or writing local `mail.json`/`mail_deliveries.json`.
Character-acquisition attachments validate ownership against
`game.v_player_roster`: a duplicate-owned-character acquisition is rejected
(HTTP 400) before any `admin.mail_*` write, and an acquisition without a
canonical character id fails closed for the same reason. Only a missing account
API configuration fails account mutations closed.

Other local-only read views (catalog/metadata/monitor/foundry) continue to read
static authored datasets and local diagnostics as before; they do not write
game-state JSON.

## 5. Tests

Both commands were run after the final G4 changes (schema version 7,
migrations `0001`–`0007`):

```bash
# Default/file mode (no database env; real-PostgreSQL tests early-return)
cargo test -p tinsley-blueprint

# With local PostgreSQL credentials injected without printing them
python $HOME/AppData/Local/hermes/cache/scratch/g2_run_with_db.py cargo test -p tinsley-blueprint

# Store schema/role/grant tests against the real migrated database
python $HOME/AppData/Local/hermes/cache/scratch/g2_run_with_db.py cargo test -p tinsley-store --test schema_roles
```

Result of both Blueprint runs: **114 passed, 0 failed** (14 library unit tests,
0 binary tests, 100 integration tests across 12 test binaries, 0 doc-tests).
`schema_roles` against real PostgreSQL: **6 passed, 0 failed** (including the
`0007` column-only grant assertion and the `0006` Blueprint read-view/denial
test). Migration `0007` was applied by the migrator (`from_version 6`,
`to_version 7`, `applied_versions [7]`), confirming `0006` was already applied
and not modified.

- `cargo test -p tinsley-blueprint` without database env runs all existing
  file-mode/UI/API suites plus config-gate, startup fail-closed, file-mode
  regression and fail-closed tests. The real-PostgreSQL tests in
  `tests/database_mode.rs` emit an explicit `SKIP:` message (visible with
  `--nocapture`) when `TINSLEY_TEST_BLUEPRINT_URL` (fallback
  `TINSLEY_BLUEPRINT_DATABASE_URL`) is unset and still pass by early return.
- With the `tinsley_blueprint` role URL set, `tests/database_mode.rs` (9 tests,
  7 of them real-PostgreSQL) exercises: explicit gate/schema-check startup; real
  read models (`game.v_account_summary`, `ops.v_online_sessions`,
  `admin.audit_log`); account list/detail and mock server-API account management
  (bearer token/scope header, confirm tokens, audit redaction); invite history
  and registration-policy read views (`GET /api/accounts/invites`,
  `/api/accounts/registration-policy`; no `code_hash` leakage); account
  mutations fail-closed without the server API; Welcome draft/activate/disable/
  enable/test against `admin.welcome_*` and `admin.mail_*`; reward policy and
  economy version tables; `GET /api/database/health` (schema/role/pool/readable
  relations, all `recommended_grants` granted, `missing_grants=[]`,
  `game_write_privilege=false`, no URL/token/password leakage); merged audit with
  `sources`/`source` labels; database-mode overview
  (`game.v_account_summary`/`ops.v_online_sessions`); Sparrow
  options/preview/send/list on `admin.mail_*` (bad confirm and unknown recipient
  rejected before writes; roster-based character ownership validation);
  player dossier gameplay/mail/welcome/snapshot-metadata and read-only
  `gameplay` block; quest inspector/export on read-only gameplay views; archive
  read-only legacy list plus `database_snapshots` metadata-only inventory and
  fail-closed create/clone/restore; developer-edit 503; capabilities DB posture
  (`players`/`gameplay_read_models`/`quest_inspector` implemented,
  `account_snapshots` partial); role authorization (health/account reads for any
  authenticated role, audit owner/admin-only, Sparrow preview/send/list GM+,
  account mutations owner/admin-only); and assertions that no shared local JSON
  or checkpoint files are created in database mode. Tests restore/clean only
  their own disposable rows and never print URLs or tokens.
- Frontend: `cd crates/tinsley-blueprint/web && npx tsc --noEmit && npm run build`
  (`npm run build` runs `tsc --noEmit && vite build`; 93 modules transformed).
  The committed `web/dist` matches the fresh build: `dist/index.html`,
  `dist/assets/index-yCZfqZ3C.css` and `dist/assets/index-DHl_jSZv.js` with no
  stale assets.

## 6. Limitations and security notes

- **Draft is process-local**: `admin` has immutable Welcome revisions and an
  active pointer but no draft table. In database mode the Welcome draft lives in
  Blueprint memory until activation; a Blueprint restart discards an unactivated
  draft. No local JSON draft file is written.
- **Account API optional**: without a loopback account API URL + scoped service
  token, account reads work and all account mutations fail closed. Blueprint does
  not write `game` tables or `ops.account_sessions` itself. Account creation is
  not exposed by Blueprint in either mode (`account_creation` stays
  `unavailable`); invite history and registration-policy reads use the
  read-only `access.v_invite_codes` / `access.v_registration_settings` views
  granted by `0006` (never `code_hash`).
- **Read views granted, mutations server-owned**: migration `0006` grants
  `tinsley_blueprint` SELECT on the `security_invoker` gameplay/roster/team,
  snapshot-metadata and access read views plus the narrow base-column SELECT
  needed by those views. No `game`/`access` write privilege exists; snapshot
  payloads, invite code hashes and credential material stay ungranted. All
  gameplay, snapshot-mutation and access-policy changes remain server-owned.
  Blueprint never requests elevated privileges at runtime.
- **Snapshot metadata vs recovery**: `game.v_account_snapshots` exposes snapshot
  metadata (`snapshot_id`, `account_id`, `name`, `source`, `source_revision`,
  `created_at`, `sha256`, `payload_ref`) read-only and never `payload`;
  create/clone/restore remain server-owned and fail closed in Blueprint, so
  `account_snapshots` capability stays `partial`.
- **Server-owned gameplay**: Blueprint account detail now shows read-only
  gameplay progression/inventory/characters/quests/team and snapshot metadata
  from `game.v_player_*` / `game.v_account_snapshots`; local save files are
  never read, and gameplay mutations/Developer Mode edits remain server-owned
  and fail closed (`503 DB_MODE_UNAVAILABLE`).
- **Character acquisition ownership**: database-mode Sparrow Post preview/send
  validates character ownership against `game.v_player_roster`. A
  character-acquisition attachment when every selected recipient already owns the
  character is refused (HTTP 400, no `admin.mail_*` write); partial ownership
  produces a warning; an acquisition without a canonical character id fails
  closed.
- **Sparrow Post delivery/claims**: the server reads `admin.mail_*` rows at
  login/session initialization and stamps `admin.mail_recipients.delivered_at`
  once via the column-only `UPDATE (delivered_at)` grant added for
  `tinsley_server` by migration `0007` (no other `admin.mail_recipients` write
  grant; Blueprint grants unchanged). Blueprint does not push live in-session
  refreshes in database mode. Broadcast recipients are materialized as
  `admin.mail_recipients` rows at send time (future accounts are not included).
  Mailbox read/delete/claim state beyond the readable `game.v_mail_claims`
  projection is server-owned.
- **Welcome delivery/claim**: automatic delivery snapshots, mailbox claim/read/
  delete state and reward grants remain server-owned; Blueprint test mail is a
  distinguishable `admin.mail_*` row (`[Test] ` prefix, `welcome_test_*` batch
  id) and does not create an automatic entitlement.
- **Policy reason/actor metadata**: `admin.reward_policy_versions` stores policy
  JSON, version and `created_by`; the change reason is captured in
  `admin.audit_log` detail (not a separate version column). Economy profile
  activation has no server-side field application beyond the existing supported
  Vitality fields.
- **Merged audit**: local Blueprint admin-auth/audit entries remain in
  `admins.json`/`audit.jsonl` by design and are merged with `admin.audit_log`
  (with `blueprint_local_audit`/`admin.audit_log` source labels). There is no
  asynchronous mirror of local-only actions into `admin.audit_log`.
- **UI representation of partial/unavailable items**: database-mode UI shows
  honest read-only/partial states: `Players` switches to the DB account page,
  shows read-only gameplay/inventory/character/quest tables from the migration
  `0006` views, snapshot metadata from `game.v_account_snapshots`, and an
  access card with registration policy and invite history (mutations disabled
  without the account API; snapshot create/restore and gameplay mutations remain
  unavailable); `Quests` issues read-only DB inspection requests and notes that
  authored task metadata stays local; `Archive` disables create/clone/restore
  with a 503 notice, states snapshot metadata is read-only/server-owned restore,
  and keeps legacy reads; `Sparrow` documents the `admin.mail_*` boundary and
  roster-based duplicate-character refusal; `Audit` labels merged
  `admin.audit_log` + local audit with per-entry `source`; `Settings` shows the
  Database Health card (checks, readable relations, all required read-view
  grants from `0006`) and the capability grid marks `sparrow_post_mail`/
  `archive_checkpoints`/`account_snapshots` partial while
  `players`/`gameplay_read_models`/`quest_inspector` are implemented in DB mode.
- **Local transcript/catalog**: static authored datasets, catalog assets,
  metadata and local Blueprint admin auth/audit remain file-backed by design.
- **Isolation**: loopback PostgreSQL (`sslmode=disable` for local dev only),
  loopback account API, no TLS termination in Blueprint, no production exposure.

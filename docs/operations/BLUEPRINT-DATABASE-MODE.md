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
   version 5, the highest of migrations `0001`–`0005`).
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
  `game.account_mail`, `admin.audit_log`, admin mail tables
  (`admin.mail_batches`, `admin.mail_messages`, `admin.mail_recipients`) and the
  admin configuration tables (`admin.welcome_template_revisions`,
  `admin.welcome_active`, `admin.reward_policy_versions`,
  `admin.reward_policy_active`, `admin.economy_profiles`,
  `admin.economy_active`). `GET /api/database/health` additionally asserts
  SELECT on `game.v_player_list` (a required read relation that no Blueprint
  endpoint currently queries).
- Blueprint has **no write privilege on any `game` table** and never writes
  `game.accounts`, `game.account_sessions` or gameplay rows directly. G4 does
  not add any grant; gameplay progression/inventory/characters/quests and
  `game.account_snapshots` remain unavailable read models and fail closed.
- Blueprint `admin` writes are limited to admin mail rows (Sparrow dispatch/test
  mail), immutable Welcome/policy/economy configuration rows and append-only
  `admin.audit_log` via `admin.audit_append`.
- Account status/session/credential/invite mutations are server-owned: Blueprint
  calls the loopback server account API with the scoped service token.
- Blueprint local admin authentication (`admins.json`, `audit.jsonl`) remains in
  the Blueprint private state directory (`bp_dir`) and is unchanged.

## 3. Endpoints and behavior in database mode

### 3.1 Read models (existing Blueprint shapes preserved)

- `GET /api/players?q=&limit=&offset=&class=` — in database mode reads accounts
  from `game.v_account_summary` with online flags from `ops.v_online_sessions`.
  Preserves the `{total, players:[...], class_counts, ...}` shape and adds
  explicit database fields (`account_id`, `status`, `role_id`, `state_rev`,
  `existing_account`, `created_at_ms`, `updated_at_ms`, `online_sessions`,
  `database_mode:true`, `source`). File-backed gameplay fields (level, quests,
  wallet, roster, inventory) are returned as explicit empty/zero placeholders
  with a `note`; local save JSON is never read.
- `GET /api/players/{account}` — database mode resolves by display name or
  account UUID and returns the same top-level keys plus `account_id`, `status`,
  `role_id`, `state_rev`, `online_sessions_detail` (from
  `ops.v_online_sessions`), `recent_admin_audit` (from `admin.audit_log`),
  `database_mode:true` and `persistence`. G4 also returns a `mail` dossier
  (`claimed_ids`, `deleted_ids`, `admin_mails`, `claims`, `welcome_deliveries`)
  from readable views/admin mail tables, plus explicit `gameplay`
  (`available:false`, reason, unavailable surfaces, required migration work) and
  `account_snapshots` (`available:false`) blocks. Local save JSON is never read.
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
  `game_write_privilege` (must be false), `checks`, `readable` relation grants
  and `recommended_grants` not yet present. Never includes URLs, passwords or
  tokens.
- `GET /api/archive/checkpoints` — database mode keeps read-only listing of
  legacy local checkpoint directories (`inspect`/`verify` also remain local
  read-only reads) and adds `database_mode:true`,
  `legacy_mode:"local_checkpoint_directory"` plus a `database_snapshots` block
  (`available:false`, reason, required work) because Blueprint has no
  `game.account_snapshots` grant. `POST /api/archive/checkpoints`, `/clone` and
  `/restore` fail closed (§4).
- `GET /api/capabilities` adds `database_mode`, `database_health` (implemented),
  `gameplay_read_models` (unavailable) and `account_snapshots` (unavailable) in
  DB mode; `players` and `sparrow_post_mail` are reported `partial` in DB mode
  with honest notes; `audit_log`/`archive_checkpoints` notes describe their DB
  boundaries. `archive_checkpoints` is `partial`, and `quest_inspector` remains
  `partial` because static authored task metadata stays local while account
  inspection/export fail closed. Catalog, metadata, monitor and other read-only
  local views keep working.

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
  "no expiry" sentinel.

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
  catalog path. **Character-acquisition attachments fail closed** because
  Blueprint has no SELECT grant on `game.account_roster` (ownership cannot be
  verified); local save JSON is never read. Response shape is preserved with
  `database_mode:true`, `source`.
- `POST /api/mail/send` (`confirm:"SEND"`) — validates through the same DB
  preview, then in one transaction inserts `admin.mail_batches` (`mode`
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
  initialization (`load_admin_mail_for_account`); Blueprint does not push live
  in-session refreshes in database mode.

### 3.7 Database health and read-only failure surfacing (G4)

`GET /api/database/health` reports the runtime least-privilege posture described
in §3.1. Missing gameplay/snapshot/access read grants are listed as
`recommended_grants` with `granted:false`; Blueprint does not request elevated
privileges at runtime. See
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` §4 for the exact
recommended forward-only view migration and server-owned snapshot/admin command
work.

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

- `POST /api/archive/checkpoints`, `POST /api/archive/clone`,
  `POST /api/archive/restore` — local file checkpoint mutations; database-mode
  snapshots are not implemented in Blueprint. Existing read-only archive
  `list`/`inspect`/`verify` remain available for legacy checkpoint directories.
- `GET /api/quests/inspect` and `GET /api/quests/export` — quest inspection
  reads local save files and Blueprint has no SELECT grant on
  `game.quest_states` / `game.quest_completions`; account inspection/export fail
  closed instead of reading local saves.
- `POST /api/players/{account}/dev/items`, `POST /api/players/{account}/dev/wallet`
  — direct local save edits are rejected; gameplay mutations are server-owned in
  DB mode.
- Account status/session/credential/invite mutations when
  `TINSLEY_SERVER_ACCOUNT_API_URL` or `TINSLEY_SERVER_SERVICE_TOKEN` is absent.

Sparrow Post `POST /api/mail/send` is **not** fail-closed in database mode: it
validates through the DB preview and writes `admin.mail_*` transactionally
(§3.6) without reading or writing local `mail.json`/`mail_deliveries.json`. A
character-acquisition attachment produces a validation error and rejects the
send (HTTP 400) before any `admin.mail_*` write because character ownership
cannot be verified. Only a missing account API configuration fails account
mutations closed.

Other local-only read views (catalog/metadata/monitor/foundry) continue to read
static authored datasets and local diagnostics as before; they do not write
game-state JSON.

## 5. Tests

Both commands were run after the final G4 changes:

```bash
# Default/file mode (no database env; real-PostgreSQL tests early-return)
cargo test -p tinsley-blueprint

# With local PostgreSQL credentials injected without printing them
python $HOME/AppData/Local/hermes/cache/scratch/g2_run_with_db.py cargo test -p tinsley-blueprint
```

Result of both runs: **114 passed, 0 failed** (14 library unit tests, 0 binary
tests, 100 integration tests across 12 test binaries, 0 doc-tests).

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
  (bearer token/scope header, confirm tokens, audit redaction); account mutations
  fail-closed without the server API; Welcome draft/activate/disable/enable/test
  against `admin.welcome_*` and `admin.mail_*`; reward policy and economy version
  tables; `GET /api/database/health` (schema/role/pool/readable relations,
  `recommended_grants`, `game_write_privilege=false`, no URL/token/password
  leakage); merged audit with `sources`/`source` labels; database-mode overview
  (`game.v_account_summary`/`ops.v_online_sessions`); Sparrow
  options/preview/send/list on `admin.mail_*` (bad confirm and unknown recipient
  rejected before writes); player dossier mail/welcome dossier and fail-closed
  `gameplay`/`account_snapshots` blocks; quest inspector/export 503; archive
  read-only `database_snapshots.available=false` and fail-closed
  create/clone/restore; developer-edit 503; capabilities DB posture; role
  authorization (health/account reads for any authenticated role, audit
  owner/admin-only, Sparrow preview/send/list GM+, account mutations
  owner/admin-only); and assertions that no shared local JSON or checkpoint files
  are created in database mode. Tests restore/clean only their own disposable rows
  and never print URLs or tokens.
- Frontend: `cd crates/tinsley-blueprint/web && npx tsc --noEmit && npm run build`
  (`npm run build` runs `tsc --noEmit && vite build`; 93 modules transformed).
  The committed `web/dist` was refreshed and compared against the fresh build:
  `dist/index.html`, `dist/assets/index-yCZfqZ3C.css` and
  `dist/assets/index--3VfkLJy.js` are the build output with no stale assets.

## 6. Limitations and security notes

- **Draft is process-local**: `admin` has immutable Welcome revisions and an
  active pointer but no draft table. In database mode the Welcome draft lives in
  Blueprint memory until activation; a Blueprint restart discards an unactivated
  draft. No local JSON draft file is written.
- **Account API optional**: without a loopback account API URL + scoped service
  token, account reads work and all account mutations fail closed. Blueprint does
  not write `game` tables or `ops.account_sessions` itself. Account creation is
  not exposed by Blueprint in either mode (`account_creation` stays
  `unavailable`), and invite listing/registration policy reads have no grant
  (`access.invite_codes` / `access.registration_settings`).
- **Missing read views/grants**: Blueprint has no SELECT grant on the gameplay
  tables (`game.account_progress`, `game.bag_items`, `game.wallets`,
  `game.characters`, `game.account_roster`, `game.unique_items`,
  `game.quest_states`, `game.quest_completions`), `game.account_snapshots`,
  `access.invite_codes` or `access.registration_settings`. Gameplay, snapshots
  and quest inspection therefore fail closed; `GET /api/database/health` lists
  these as `recommended_grants` with `granted:false` and the forward-only
  view/service work is in
  `docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` §4. Blueprint
  never requests elevated privileges at runtime and has no `game` write
  privilege.
- **Server-owned gameplay**: Blueprint account detail does not show gameplay
  progression/inventory/characters/quests/snapshots in DB mode because those
  local files are not read and Blueprint has no gameplay read grant; it returns
  account identity/status, online sessions, admin audit and the readable
  mail/welcome dossier, plus explicit `gameplay` (`available:false`) and
  `account_snapshots` (`available:false`) blocks.
- **Character acquisition ownership**: Blueprint has no SELECT grant on
  `game.account_roster`, so database-mode Welcome test validation and Sparrow
  Post preview/send refuse character-acquisition attachments (validation error,
  no `admin.mail_*` write) instead of silently skipping duplicate-ownership
  checks.
- **Sparrow Post delivery/claims**: the server reads `admin.mail_*` rows at
  login/session initialization; Blueprint does not push live in-session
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
- **UI representation of unavailable items**: database-mode UI shows explicit
  fail-closed panels/notices: `Players` switches to the DB account page and
  renders gameplay/snapshot unavailability blocks (mutations disabled without
  the account API); `Quests` shows a database-mode fail-closed notice and issues
  no inspection requests; `Archive` disables create/clone/restore with a 503
  notice while legacy reads remain; `Sparrow` documents the `admin.mail_*`
  boundary and character-acquisition refusal; `Audit` labels merged
  `admin.audit_log` + local audit with per-entry `source`; `Settings` shows the
  Database Health card (checks, readable relations, `recommended_grants` not
  yet granted) and the capability grid marks `players`/`sparrow_post_mail`/
  `archive_checkpoints`/`quest_inspector` partial and
  `gameplay_read_models`/`account_snapshots` unavailable.
- **Local transcript/catalog**: static authored datasets, catalog assets,
  metadata and local Blueprint admin auth/audit remain file-backed by design.
- **Isolation**: loopback PostgreSQL (`sslmode=disable` for local dev only),
  loopback account API, no TLS termination in Blueprint, no production exposure.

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
DB mode status, authorization, persistence, tests, required work) and the
route-by-route functional parity record in
`docs/architecture/G4-BLUEPRINT-FUNCTIONAL-PARITY.md` (14 G4 routes, protected
owner safeguard, account API/service client/token provisioning, capabilities
metadata, fail-closed blockers and closure evidence).

Related: `docs/architecture/PHASE-III-G3-PERSISTENCE-CONTRACT.md`,
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md`,
`docs/architecture/G4-BLUEPRINT-FUNCTIONAL-PARITY.md`,
`docs/operations/SERVER-DATABASE-AUTH-MODE.md`,
`docs/operations/LOCAL-POSTGRESQL-DEV.md`,
`docs/operations/G4-REAL-CLIENT-TESTING.md`,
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
| `TINSLEY_SERVER_SERVICE_TOKEN` | unset (account mutations unavailable) | Scoped service bearer token for the server account API. Providing a token without an account API URL fails startup; token ≤ 512 chars with no whitespace/control chars. Never logged or audited. |
| `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS` | **required in database mode; no hardcoded default** | Installation-specific, non-empty comma-separated list of canonical UUIDs (8-4-4-4-12 lowercase/uppercase hex; trimmed and normalized to lowercase; duplicates, empty entries and malformed entries are rejected). This is the only source of protected-account identity: source, tests and docs contain no real owner UUID. Missing, empty or malformed configuration fails closed — Blueprint still starts so diagnostics are visible, but every account mutation (`POST /api/accounts`, `/api/accounts/invites`, `/status`, `/sessions/revoke`, `/credential-reset`) is refused with `503 PROTECTED_ACCOUNT_CONFIG_INVALID`, and capabilities/health report the configuration error. There is no silent unprotection. |

`account_api_configured` is true only when both the account API URL and service
token are configured. With only the URL present, mutations fail closed with a
`TINSLEY_SERVER_SERVICE_TOKEN is not configured` `503`.

**Protected-account runtime configuration.** `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS`
must be supplied by the trusted local runtime/launcher configuration outside
the repository (for example the restricted runtime config/secrets directory
used for the service token), never committed to the repository and never
derived from account listings or untrusted input. Each installation supplies
its own owner account UUID(s); tests use synthetic UUIDs only. The real-client
tooling (`tools/realclient/prepare_g4_realclient.py` / `g4_realclient.py
blueprint`) must pass this variable from trusted local runtime configuration
outside the repo so the protected owner is configured in the same way as the
account API URL/token. If the variable is absent or malformed, `GET
/api/capabilities` and `GET /api/database/health` expose
`protected_account_config: {valid:false, error:"..."}`, health degrades, the
account mutation capabilities become `unavailable`, and all account mutations
fail closed with `503 PROTECTED_ACCOUNT_CONFIG_INVALID`. Ordinary configured
or disposable accounts remain administrable when the list is valid; only the
configured protected UUIDs return `409 PROTECTED_ACCOUNT`.

Least-privilege service client configuration (G4 real-client tooling):
`tools/realclient/prepare_g4_realclient.py --prepare` provisions service client
`blueprint-g4-admin` with exact scopes `accounts:create`, `accounts:invite`,
`accounts:moderate`, `accounts:reset`, `sessions:revoke` (no `accounts:read` —
directory reads use database views) and writes the `tsvc_...` token only to the
restricted runtime secrets file
`<runtime-root>/secrets/g4-blueprint-service-token.json` outside the repository.
The token is never printed or placed in `runtime.json`; re-running `--prepare`
reuses the token only when the database hash, enabled state and exact scope set
match, otherwise it disables the old client row and creates a new timestamped
client with the same scopes. `tools/realclient/g4_realclient.py blueprint`
injects `TINSLEY_SERVER_ACCOUNT_API_URL=http://127.0.0.1:<account_api_port>` and
`TINSLEY_SERVER_SERVICE_TOKEN` from that file, adds the token to log redaction
and warns (with the prepare command) when the token file is missing. Blueprint's
loopback client sends `Authorization: Bearer <token>`, supports an optional
`Idempotency-Key` header for account creation, rejects header injection and
never returns URLs/tokens/raw database errors.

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
- Account status/session/credential/account-creation/invite mutations are
  server-owned: Blueprint calls the loopback server account API with the scoped
  service token and never writes `game`/`access` tables. Protected account IDs
  come only from the installation-specific
  `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS` list and are refused with `409
  PROTECTED_ACCOUNT` before any server API request, audit write or state
  change; when that configuration is missing or malformed every account
  mutation fails closed with `503 PROTECTED_ACCOUNT_CONFIG_INVALID`. The 14 G4
  account/gameplay/archive routes are enumerated in
  `docs/architecture/G4-BLUEPRINT-FUNCTIONAL-PARITY.md`.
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
- `GET /api/capabilities` returns `capability_schema:2` with top-level `features`,
  `mode`, `database_mode`, `account_api_configured`, `product`,
  `phase:"Phase III"`, `stage:"G4"`, `expected_schema_version` (`7` in database
  mode, `null` in file mode) and a `technical` block (`metadata_only:true`,
  `notes_are_user_facing:true`, `implementation_details_field:"technical"`,
  `failure_blockers_field:"diagnostics.blockers"`). Every feature carries
  `{id,label,status,note,mode,technical:{mode,endpoints,storage,migrations,
  implementation},diagnostics:{blockers,failure_mode}}`; user-facing `note`
  fields contain no table/view/migration names (tested) while implementation
  detail and exact blockers live under `technical`/`diagnostics`. File mode has
  26 features; database mode adds `database_mode`, `database_health`,
  `gameplay_read_models`, `account_snapshots` and `admin_gameplay_commands` (31
  total). In database mode `account_creation`, `password_reset`, `kick_player`,
  `invite_creation` and `account_status_management` are `implemented` only when
  `account_api_configured` is true (otherwise `unavailable` with the API-config
  blocker); `account_directory` is `implemented`; `developer_mode` and
  `admin_gameplay_commands` are `unavailable` with the exact server-command-API
  and no-write-grant blockers; `archive_checkpoints` and `account_snapshots`
  stay `partial`; `players`/`gameplay_read_models`/`quest_inspector`/
  `database_health` are `implemented`; `sparrow_post_mail` stays `partial`.
  All 14 G4 route strings appear in feature `technical.endpoints`. Catalog,
  metadata, monitor and other read-only local views keep working.
- `GET /api/auth/status` includes `phase:"Phase III"`, `stage:"G4"`, `version`
  and a `release` block (`mode`, `commit_short`, `commit_source`, `branch`,
  `working_tree_dirty`, `build_time_ms`, `verified_tag`). `GET /api/overview`
  and `GET /api/builds` expose `verified_tag_is_baseline` /
  `verified_baseline_tag` (`pre-blueprint-verified-7779935`; `verified_tag` is
  `none` unless the baseline tag exists), overview adds
  `repo_head_matches_build` and phase/stage, and builds adds `current_build`
  provenance (`commit`, `branch`, `repo_head`, dirty flag, build time, client
  and dataset versions, binary SHA-256) while keeping
  `deployment_supported:false`.

### 3.2 New database-mode account endpoints

All account endpoints return `503` with `{"error":{"code":"DB_MODE_UNAVAILABLE",...}}`
(HTTP status 503) in default file mode after authentication. In database mode
reads come from the read views; mutations require owner/admin plus a valid
installation-specific protected-account configuration
(`TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS`) and a configured loopback account
API and service token. If protection configuration is missing, empty or
malformed, every account mutation fails closed with `503
PROTECTED_ACCOUNT_CONFIG_INVALID` before validation, server API calls, audit or
state changes (no silent unprotection); otherwise account API configuration
errors fail closed with `503 DB_MODE_UNAVAILABLE`. Configured protected account
IDs are refused with `409 PROTECTED_ACCOUNT` before confirm validation, server
API calls, audit or state changes; list rows carry
`protected`/`mutation_gate`, list response carries `protected_accounts` and
`protected_account_config`, and detail carries `protected` plus `mutation_gate`
when protected and `protected_account_config`.

| Method & path | Role / behavior |
|---|---|
| `GET /api/accounts?q=&status=&limit=&offset=` | Any authenticated read. Accounts from `game.v_account_summary` with online counts from `ops.v_online_sessions`; `q` matches display name, account id, status or role id; `status` filters `invited|active|suspended|disabled|deleted` (invalid -> 400); `limit` default 100 clamped 1–500; `offset` ≥ 0. Returns `{total,limit,offset,accounts,database_mode:true,source:"game.v_account_summary",account_api_configured,protected_accounts}`; each row includes account id/display/status/role/state_rev/timestamps/online/session count/class fields, `source`, `protected` (and `mutation_gate` if protected). |
| `POST /api/accounts` | Owner/admin. Body `{username, password, display_name?, invite_code?, idempotency_key?, confirm:"CREATE ACCOUNT"}`. Proxies `POST /account-api/v1/accounts` (scope `accounts:create`) with optional `Idempotency-Key` header; password goes only to the server and is never logged/audited. Returns `{ok:true,database_mode:true,via:"server_account_api",result:<server RegisterAccountResponse>}`; local audit `accounts.create` records username/idempotent-replay only. Bad confirm/field validation returns 400 before any server call. |
| `GET /api/accounts/{id}` | Any authenticated read. Detail by UUID or display name (case-insensitive; empty/>128 chars -> 400; unknown -> 404): base summary plus `online_sessions_detail` from `ops.v_online_sessions`, `online`, `recent_admin_audit` from `admin.audit_log` (latest 25), `database_mode:true`, `persistence` and protected annotation. |
| `POST /api/accounts/{id}/status` | Owner/admin. UUID path (`400` otherwise). Body `{action:"suspend"|"restore"|"disable"|"delete", reason? ≤500 chars, confirm:"<account id>"}` (confirm echoes UUID case-insensitively). Protected check first -> `409`; proxies `POST /account-api/v1/accounts/{id}/status` (scope `accounts:moderate`). Server transaction updates status, bumps `state_rev`, revokes active leases on suspend/disable/delete and writes `admin.audit_log` `account.status.<action>`; Blueprint appends local audit `accounts.status.<action>` on success. |
| `POST /api/accounts/{id}/sessions/revoke` | Owner/admin. UUID path; protected check first -> `409`. Optional body `{confirm:"REVOKE SESSIONS"}`. Proxies `POST /account-api/v1/sessions/revoke` (scope `sessions:revoke`) with `{account_id}`. Server revokes active leases, bumps `state_rev` and writes admin audit `account.sessions.revoke`; Blueprint local audit `accounts.sessions.revoke`. A fresh login after revoke is allowed (new lease). |
| `POST /api/accounts/{id}/credential-reset` | Owner/admin. UUID path; protected check first -> `409`. Optional body `{confirm:"RESET CREDENTIAL", expires_in_seconds? 1..604800, must_change?}`. Proxies `POST /account-api/v1/accounts/{id}/credential-reset` (scope `accounts:reset`). Server revokes active sessions first, issues one-time `tenr_...` enrollment ticket (stored in `access.enrollment_tickets`) and writes admin audit `account.enrollment_ticket.issue`. Blueprint returns the ticket once; local audit records only `ticket_id` and `sessions_revoked`, never the ticket. |
| `POST /api/accounts/invites` | Owner/admin. Body `{confirm:"CREATE INVITE CODE", max_uses? 1..10000, expires_in_seconds? 1..31536000, note? ≤500}`. Proxies `POST /account-api/v1/invites` (scope `accounts:invite`). One-time `tinv_...` code is returned once and never logged/audited; local audit `accounts.invite_create` targets only `invite_id`; server writes `access.invite.issue`. |
| `GET /api/accounts/invites` | Any authenticated read. Invite history from `access.v_invite_codes` latest 500 (`code_hash` never exposed). Returns `{count,invites,database_mode:true,source:"access.v_invite_codes",note}` with `invite_id,max_uses,uses,expires_at_ms,created_by,created_at_ms,disabled_at_ms,note`. |
| `GET /api/accounts/registration-policy` | Any authenticated read. Current registration policy from `access.v_registration_settings`; read-only (policy changes remain server-owned). Returns `{policy,database_mode:true,source:"access.v_registration_settings",note}`. |

Successful mutation responses include
`{"ok":true,"database_mode":true,"via":"server_account_api","result":<server API JSON>}`.
Server error statuses are preserved with code `ACCOUNT_API_REJECTED` (a 401
never echoes the token); connection failures map to `502
ACCOUNT_API_UNAVAILABLE`; invalid account ids/confirm values return `400
BAD_REQUEST`; `gm`/`readonly` mutations return `403 FORBIDDEN`. Raw URLs/tokens
are never returned in errors or audit details. Local audit action names are
`accounts.create`, `accounts.status.<action>`, `accounts.sessions.revoke`,
`accounts.credential_reset`, `accounts.invite_create`; `GET /api/audit` merges
them with `admin.audit_log` (`account.register`,
`account.status.<action>`, `account.sessions.revoke`,
`account.enrollment_ticket.issue`, `access.invite.issue`) using source labels
and near-duplicate suppression.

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

Every Welcome state response includes `delivery_semantics` (registration-time
immutable snapshot, active changes affect only future registrations, empty
snapshot no-backfill, claim-once, test delivery and server-owned authority
boundary), per-revision `attachment_count`, and stats
`active_template_revision`/`active_attachment_count`. In database mode
`stats.snapshot_metadata_available` is false and per-delivery
`template_revision`/`attachment_count` are returned as null because the
least-privilege `game.welcome_deliveries` column grant does not expose those
snapshot columns (the immutable values remain authoritative in the table; active
revision/attachment count come from `admin.welcome_template_revisions`). A
future forward-only view/grant migration could expose per-delivery snapshot
metadata without widening writes. File-mode ledger entries are enriched with
computed `template_revision`/`attachment_count` and `snapshot_metadata_available:true`.

Delivery/claim boundary: Blueprint owns template configuration and test-mail
rows. Automatic entitlement snapshot creation (registration) and mailbox
read/claim/delete timestamps (`game.welcome_deliveries`,
`game.account_mail`) are server-owned. Blueprint has no write grant on those
`game` tables and cannot create/claim automatic Welcome mail. Claiming a Welcome
mail grants its snapshotted attachments exactly once; repeat claims are
idempotent no-ops.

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
  using the column-only grant from migration `0007`. After a durable Blueprint
  DB-mode send, Blueprint performs a best-effort `live_notify` to the server so
  connected sessions wake and push new mail without relog; the server also keeps
  a 2-second admin-mail poll fallback when no listener/token is available. The
  send response includes `live_notify` boolean and `claim_semantics`
  (delivery snapshot, delivery projection, claim-once, read/delete no grants,
  Blueprint boundary). Mailbox read/delete/claim state beyond the readable
  `game.v_mail_claims` projection and all attachment grants remain server-owned.
  Failed server commits roll back projection, leave `delivered_at` null and
  send no push.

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
nothing locally or in the database:

- `POST /api/archive/checkpoints`, `POST /api/archive/clone` and
  `POST /api/archive/restore` — local file checkpoint mutations; database
  snapshot create/clone/restore mutations are not implemented in Blueprint
  because the server/store exposes no snapshot command API and `tinsley_blueprint`
  has no write grant on `game.account_snapshots`. Exact response messages name
  the missing `snapshot create|clone|restore command API` and the no-write-grant
  boundary and state that no local or database write was attempted. Existing
  read-only archive `list`/`inspect`/`verify` remain available for legacy
  checkpoint directories.
- `GET /api/quests/inspect` and `GET /api/quests/export` — **no longer fail
  closed in database mode**: they read authored local task metadata plus player
  quest state from the read-only `game.v_player_quest_states`,
  `game.v_player_quest_completions`, `game.v_player_quest_accepted` and
  `game.v_player_progress` views (migration `0006`); local save files are never
  read or written. Unknown accounts return `404`.
- `POST /api/players/{account}/dev/items`, `POST /api/players/{account}/dev/wallet`
  — require owner/admin **and** session Developer Mode first (`403` otherwise);
  with Developer Mode enabled they return `503 DB_MODE_UNAVAILABLE` naming the
  exact blockers: (1) the server exposes no admin gameplay command API (the
  loopback account API routes cover account administration only — invites,
  account create/status/credential-reset/sessions-revoke), and (2)
  `tinsley_blueprint` holds no INSERT/UPDATE/DELETE grant on `game`/`access`
  tables; no local or database write was attempted. `POST
  /api/auth/developer-mode` still toggles the Blueprint session flag for local
  operations (owner/admin + password re-check + audit), but it never unlocks
  database gameplay edits or snapshot writes.
- Account status/session/credential/account-creation/invite mutations when
  `TINSLEY_SERVER_ACCOUNT_API_URL` or `TINSLEY_SERVER_SERVICE_TOKEN` is absent
  (or the token is missing for an otherwise configured URL). Protected account
  IDs are refused with `409 PROTECTED_ACCOUNT` before any API call, audit or
  state change; this check applies even when the account API is unconfigured.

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

Both commands were run in the G4 backend closure pass (schema version 7,
migrations `0001`–`0007`):

```bash
# Default/file mode (no database env; real-PostgreSQL tests early-return)
cargo test -p tinsley-blueprint

# database_mode.rs against a fresh disposable schema-7 database
# (tinsley_g4_blueprint_closure; credentials injected without printing them).
# The protected-account list must come from trusted local runtime config
# outside the repo; use synthetic UUIDs for disposable tests, never a real owner.
python $HOME/AppData/Local/hermes/cache/scratch/db_env.py setup tinsley_g4_blueprint_closure
TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS=<synthetic-or-installation-owner-uuid-list> \
python $HOME/AppData/Local/hermes/cache/scratch/db_env.py test tinsley_g4_blueprint_closure \
  test -p tinsley-blueprint --test database_mode

# G4 real-client tooling unit tests
python -m unittest discover -s tools/realclient -p "test_*.py" -v
```

Result of the no-env Blueprint run: **116 passed, 0 failed** (14 library unit
tests, 0 binary tests, 102 integration tests across 12 test binaries, 0
doc-tests). Per binary: `archive_safety` 18, `auth_security` 9,
`blueprint_safety` 10, `corrections_api` 2, `data_api` 9, `database_mode` 11,
`final_polish` 4, `mail_recipient_snapshot` 13, `ops_api` 6, `refinements_api`
7, `selector_and_sets` 10, `semantic_metadata` 3.

Fresh disposable DB `tinsley_g4_blueprint_closure` migrated to schema version 7
(`to_version:7`, `schema-version: {schema_version:7, expected_schema_version:7,
match:true}`). `database_mode.rs` result: **10 passed, 1 failed**. The single
failure is `db_welcome_rev2_five_attachments_fresh_account_claim_once_and_semantics`
at `tests/database_mode.rs:1246` (stored Welcome snapshot attachments include
explicit `null` selector fields `entity_id`/`rarity`/`equipment_level`/
`variant_label`, so the equality assertion against the raw request attachments
fails). It belongs to the `database_mode.rs`/Welcome workstream and is recorded
as the remaining blocker in
`docs/architecture/G4-BLUEPRINT-FUNCTIONAL-PARITY.md` §7.3. All account
creation/protected-owner/capability/health/mail/policy/economy/fail-closed
tests passed; the three real-PostgreSQL-only tests that early-return without a
DB URL still pass.

- `cargo test -p tinsley-blueprint` without database env runs all existing
  file-mode/UI/API suites plus config-gate, startup fail-closed, file-mode
  regression and fail-closed tests. The real-PostgreSQL tests in
  `tests/database_mode.rs` emit an explicit `SKIP:` message (visible with
  `--nocapture`) when `TINSLEY_TEST_BLUEPRINT_URL` (fallback
  `TINSLEY_BLUEPRINT_DATABASE_URL`) is unset and still pass by early return.
- With the `tinsley_blueprint` role URL set, `tests/database_mode.rs` (11 tests)
  exercises: explicit gate/schema-check startup; real read models
  (`game.v_account_summary`, `ops.v_online_sessions`, `admin.audit_log`);
  account list/detail and mock server-API account management (bearer token,
  confirm tokens, audit redaction); configured protected-account refusal across
  status/sessions-revoke/credential-reset with `409 PROTECTED_ACCOUNT` and no
  API call/audit/state change; fail-closed `503
  PROTECTED_ACCOUNT_CONFIG_INVALID` behavior for missing/empty/malformed
  protected-account configuration with capability/health diagnostics; account
  creation proxy with `CREATE ACCOUNT`
  confirmation, `Idempotency-Key` forwarding, password never audited and GM
  forbidden (`POST /api/accounts`); invite history and creation and
  registration-policy read views (`access.v_invite_codes` /
  `access.v_registration_settings`; no `code_hash` leakage); account mutations
  fail-closed without the server API; Welcome draft/activate/disable/enable/test
  against `admin.welcome_*` and `admin.mail_*` (the rev2 attachment assertion is
  the known failure above); reward policy and economy version tables;
  `GET /api/database/health` (schema/role/pool/readable relations, all
  `recommended_grants` granted, `missing_grants=[]`,
  `game_write_privilege=false`, no URL/token/password leakage); merged audit
  with `sources`/`source` labels; database-mode overview; Sparrow
  options/preview/send/list on `admin.mail_*` (bad confirm and unknown recipient
  rejected before writes; roster-based character ownership validation); player
  dossier gameplay/mail/welcome/snapshot-metadata and read-only `gameplay` block
  with exact blockers; quest inspector/export on read-only gameplay views;
  archive read-only legacy list plus `database_snapshots` metadata-only
  inventory and fail-closed create/clone/restore; developer-edit 503; capability
  metadata (`technical`/`diagnostics`, user-facing notes without table/view/
  migration names, all 14 G4 route strings present, `account_creation` /
  `account_status_management` / `password_reset` / `kick_player` /
  `invite_creation` / `account_directory` implemented with the API configured,
  `developer_mode` / `admin_gameplay_commands` unavailable with blockers,
  `archive_checkpoints` / `account_snapshots` partial); role authorization
  (health/account reads any authenticated role, audit owner/admin-only, Sparrow
  preview/send/list GM+, account mutations owner/admin-only); and assertions
  that no shared local JSON or checkpoint files are created in database mode.
  Tests restore/clean only their own disposable rows and never print URLs or
  tokens.
- G4 real-client tooling unit tests: **52 tests, OK** (`tools/realclient`,
  including restricted Blueprint service-token file validation/redaction and
  prepare-script behavior).
- Live disposable-database verification (`g4_bp_live_verify.py` against
  `tinsley_g4_blueprint_live`, schema 7, source `tinsley_g4_client` read-only):
  **`ok:true`**. Account creation 3/3 active with idempotent replay same
  account id and `account.register` audit delta 3; protected owner 4/4 `409
  PROTECTED_ACCOUNT` with owner unchanged (`status=active, state_rev=1195`);
  bad confirm 400 no state change; suspend/disable/delete bumped `state_rev`,
  revoked active leases, wrote admin audit and rejected login; restore active;
  sessions revoke revoked active lease (`sessions_revoked=1`, all `revoked`,
  `state_rev` bumped, admin audit) and fresh login accepted; credential reset
  `tenr_` ticket shown once with one `access.enrollment_tickets` row and one
  admin audit row; invite creation `tinv_` code with one `access.invite_codes`
  row, admin audit, history present and no code/`code_hash` exposure; Developer
  Mode enabled then dev items/wallet/archive create/clone/restore all `503
  DB_MODE_UNAVAILABLE` with exact blockers and no state/checkpoint changes;
  merged audit sources/actions complete with zero secret leaks; only
  `admins.json` in Blueprint state; health `ok:true`, `game_write_privilege:false`,
  `missing_grants:[]`, role `tinsley_blueprint`, schema 7/7 and zero writable
  `game`/`access` tables by direct SQL. Details are in
  `docs/architecture/G4-BLUEPRINT-FUNCTIONAL-PARITY.md` §7.2.
- Frontend build/verification is tracked by the UI workstream and was not re-run
  in this backend closure pass.

## 6. Limitations and security notes

- **Draft is process-local**: `admin` has immutable Welcome revisions and an
  active pointer but no draft table. In database mode the Welcome draft lives in
  Blueprint memory until activation; a Blueprint restart discards an unactivated
  draft. No local JSON draft file is written.
- **Account API optional**: without a loopback account API URL + scoped service
  token, account reads work and all account mutations (create account, create
  invite, status, session revoke, credential reset) fail closed. Blueprint does
  not write `game` tables or `ops.account_sessions` itself. Account creation is
  exposed only in database mode with the account API configured (`POST
  /api/accounts`, confirm `CREATE ACCOUNT`, optional `Idempotency-Key`);
  invite history and registration-policy reads use the read-only
  `access.v_invite_codes` / `access.v_registration_settings` views granted by
  `0006` (never `code_hash`).
- **Protected accounts (installation-specific)**: `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS`
  is the sole source of protected UUIDs and has no hardcoded default. Missing,
  empty or malformed configuration fails closed: all account mutations return
  `503 PROTECTED_ACCOUNT_CONFIG_INVALID`, capabilities/health report
  `protected_account_config.valid=false` with the configuration error, and
  health status degrades. With a valid list, status, session-revoke and
  credential-reset return `409 PROTECTED_ACCOUNT` before confirm/API/audit/state
  changes; list/detail expose `protected` (and `mutation_gate`). Ordinary
  configured/disposable accounts remain administrable. Tests use synthetic
  UUIDs only and the real-client launcher must pass the installation's owner
  UUID from trusted local runtime configuration outside the repository.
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
  and fail closed (`503 DB_MODE_UNAVAILABLE`). Developer Mode item/wallet edits
  return `503` only after owner/admin + Developer Mode are satisfied (`403`
  otherwise) and their messages name both blockers: no server admin gameplay
  command API and no INSERT/UPDATE/DELETE grant on `game`/`access` tables.
  `POST /api/auth/developer-mode` still toggles the local session flag but never
  unlocks database gameplay or snapshot mutations.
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
  grant; Blueprint grants unchanged). Blueprint DB-mode sends perform a
  best-effort `live_notify` so online sessions receive new mail immediately via
  the server push; the server's 2-second admin-mail poll fallback covers the
  case where no live listener/token is available. Responses include
  `live_notify` and `claim_semantics`; failed server commits roll back the
  projection, leave `delivered_at` null and send no push. Broadcast recipients
  are materialized as `admin.mail_recipients` rows at send time (future accounts
  are not included). Mailbox read/delete/claim state beyond the readable
  `game.v_mail_claims` projection is server-owned, and claiming grants
  attachments exactly once (repeat claims are idempotent no-ops).
- **Welcome delivery/claim**: automatic delivery snapshots, mailbox claim/read/
  delete state and reward grants remain server-owned; Blueprint test mail is a
  distinguishable `admin.mail_*` row (`[Test] ` prefix, `welcome_test_*` batch
  id) and does not create an automatic entitlement. Welcome state exposes
  `delivery_semantics`, per-revision `attachment_count` and active
  revision/attachment counts; per-delivery `template_revision`/`attachment_count`
  are `null` in database mode because the least-privilege column grant does not
  include those snapshot columns (see §3.3).
- **Capability metadata**: `capability_schema:2` separates user-facing `note`
  from `technical` (endpoints/storage/migrations/implementation) and
  `diagnostics` (blockers/failure_mode); notes are tested to contain no
  table/view/migration names. File mode reports 26 features, database mode 31,
  and all 14 G4 route strings are present in `technical.endpoints`. Feature
  statuses reflect `account_api_configured` and exact fail-closed blockers.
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
  honest read-only/partial states driven by the capability `status` and
  `diagnostics.blockers` metadata: `Players` switches to the DB account page,
  shows read-only gameplay/inventory/character/quest tables from the migration
  `0006` views, snapshot metadata from `game.v_account_snapshots`, protected
  pills/mutation gates, and an access card with registration policy, invite
  history and account-creation/invite-capture actions (account mutations remain
  disabled/error-surfaced without the account API; snapshot create/restore and
  gameplay mutations remain unavailable with exact blocker details);
  `Quests` issues read-only DB inspection requests and notes that authored task
  metadata stays local; `Archive` disables create/clone/restore
  with a 503 notice, states snapshot metadata is read-only/server-owned restore,
  and keeps legacy reads; `Sparrow` documents the `admin.mail_*` boundary and
  roster-based duplicate-character refusal; `Audit` labels merged
  `admin.audit_log` + local audit with per-entry `source`; `Settings` shows the
  Database Health card (checks, readable relations, all required read-view
  grants from `0006`) and the capability grid reflects `sparrow_post_mail`/
  `archive_checkpoints`/`account_snapshots` partial, `developer_mode`/
  `admin_gameplay_commands` unavailable, account capabilities implemented only
  with the account API, and `players`/`gameplay_read_models`/`quest_inspector`/
  `database_health` implemented in DB mode. The capability payload separates
  user-facing `note` text from `technical`/`diagnostics` details.
- **Local transcript/catalog**: static authored datasets, catalog assets,
  metadata and local Blueprint admin auth/audit remain file-backed by design.
- **Isolation**: loopback PostgreSQL (`sslmode=disable` for local dev only),
  loopback account API, no TLS termination in Blueprint, no production exposure.

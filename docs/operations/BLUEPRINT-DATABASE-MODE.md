# Blueprint database mode (G3 isolated development integration)

Status: **G3 isolated development mode only**. Blueprint can optionally connect
to PostgreSQL as the least-privilege `tinsley_blueprint` role for database read
models, account management through the server-owned account API, and Welcome /
reward policy / economy admin configuration. Default Blueprint behavior is
unchanged: with no database-mode variables set, Blueprint runs file mode exactly
as before. This is not a production cutover and must not be exposed beyond the
isolated development host.

Related: `docs/architecture/PHASE-III-G3-PERSISTENCE-CONTRACT.md`,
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
   differs from the version embedded in `tinsley-store` (G3 raises the expected
   schema to version 4 once migration `0004` is applied).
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
  `game.v_mail_claims`, `admin.audit_log`, and the admin configuration tables
  (`admin.welcome_template_revisions`, `admin.welcome_active`,
  `admin.reward_policy_versions`, `admin.reward_policy_active`,
  `admin.economy_profiles`, `admin.economy_active`).
- Blueprint has **no write privilege on any `game` table** and never writes
  `game.accounts`, `game.account_sessions` or gameplay rows directly.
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
  `database_mode:true` and `persistence`.
- `GET /api/overview`, `/api/capabilities`, catalog, metadata, monitor, archive
  read endpoints and other read-only local views keep working. `/api/capabilities`
  adds a `database_mode` feature in DB mode and reports database-specific status
  for account moderation, credential reset and session revoke.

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

Server reads later: the server can read `admin.welcome_active` /
`admin.welcome_template_revisions`, `admin.reward_policy_active` /
`admin.reward_policy_versions` and `admin.economy_active` /
`admin.economy_profiles` from committed rows. Existing `tinsley_server` grants
already allow SELECT on the Welcome pointer/revision tables; later server DB-mode
policy/economy read integration should consume the same active pointers and
`doc_schema = 1` JSONB documents documented above.

## 4. Fail-closed unsupported operations in database mode

These operations return HTTP `503` with `code:"DB_MODE_UNAVAILABLE"` and write
nothing locally:

- `POST /api/archive/checkpoints`, `POST /api/archive/clone`,
  `POST /api/archive/restore` — local file checkpoint mutations; database-mode
  snapshots are not implemented in Blueprint. Existing read-only archive
  `list`/`inspect`/`verify` remain available for legacy checkpoint directories.
- `POST /api/mail/send` — Sparrow Post bulk send writes local `mail.json`.
- `POST /api/players/{account}/dev/items`, `POST /api/players/{account}/dev/wallet`
  — direct local save edits are rejected; gameplay mutations are server-owned in
  DB mode.
- Account status/session/credential/invite mutations when
  `TINSLEY_SERVER_ACCOUNT_API_URL` or `TINSLEY_SERVER_SERVICE_TOKEN` is absent.

Other local-only read views (catalog/metadata/monitor/foundry/quest inspector)
continue to read static authored datasets and local diagnostics as before; they
do not write game-state JSON.

## 5. Tests

- `cargo test -p tinsley-blueprint` — runs all existing file-mode/UI/API tests
  plus config-gate, file-mode regression and fail-closed tests. Real-PostgreSQL
  tests print an explicit `SKIP:` message when the env var is unset and still
  pass in the Rust harness.
- Real database tests read `TINSLEY_TEST_BLUEPRINT_URL` (fallback
  `TINSLEY_BLUEPRINT_DATABASE_URL`) using the `tinsley_blueprint` role. Inject it
  without printing credentials, for example:

```bash
python <scratch>/run_bp_db_tests.py cargo test -p tinsley-blueprint
```

  With the URL set, `tests/database_mode.rs` exercises real read models
  (`game.v_account_summary`, `ops.v_online_sessions`, `admin.audit_log`), mock
  server-API account management (bearer token/scope header, confirm tokens,
  audit redaction), Welcome draft/activate/disable/enable/test against
  `admin.welcome_*` and `admin.mail_*`, reward policy and economy version tables,
  and fail-closed unsupported operations. Tests restore/clean only their own
  disposable rows and never print URLs or tokens.

## 6. Limitations and security notes

- **Draft is process-local**: `admin` has immutable Welcome revisions and an
  active pointer but no draft table. In database mode the Welcome draft lives in
  Blueprint memory until activation; a Blueprint restart discards an unactivated
  draft. No local JSON draft file is written.
- **Account API optional**: without a loopback account API URL + scoped service
  token, account reads work and all account mutations fail closed. Blueprint does
  not write `game` tables or `ops.account_sessions` itself.
- **Server-owned gameplay**: Blueprint account detail does not show gameplay
  progression/inventory/quests in DB mode because those local files are not read
  and Blueprint has no broad game read grant; it shows account identity/status,
  online sessions and admin audit.
- **Character acquisition ownership**: Blueprint has no SELECT grant on
  `game.account_roster`, so database-mode Welcome validation refuses character
  acquisition attachments for a specific test recipient instead of silently
  skipping duplicate-ownership checks.
- **Welcome delivery/claim**: automatic delivery snapshots, mailbox claim/read/
  delete state and reward grants remain server-owned; Blueprint test mail is a
  distinguishable `admin.mail_*` row (`[Test] ` prefix, `welcome_test_*` batch
  id) and does not create an automatic entitlement.
- **Policy reason/actor metadata**: `admin.reward_policy_versions` stores policy
  JSON, version and `created_by`; the change reason is captured in
  `admin.audit_log` detail (not a separate version column). Economy profile
  activation has no server-side field application beyond the existing supported
  Vitality fields.
- **Local transcript/catalog**: static authored datasets, catalog assets,
  metadata and local Blueprint admin auth/audit remain file-backed by design.
- **Isolation**: loopback PostgreSQL (`sslmode=disable` for local dev only),
  loopback account API, no TLS termination in Blueprint, no production exposure.

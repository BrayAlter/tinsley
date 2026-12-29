# G4 Blueprint functional parity (database mode)

Status: **Phase III G4 isolated development integration**. This document is the
route-by-route functional parity record for the Blueprint backend in explicit
database mode. It covers the 14 G4 account/gameplay/archive routes, the
protected owner safeguard, server-owned account mutations through the loopback
account API, capability metadata (`technical`/`diagnostics`), fail-closed
Developer Mode/server-owned gameplay operations, and the verification evidence
collected for this closure pass.

Related documents:

- `docs/operations/BLUEPRINT-DATABASE-MODE.md` — database-mode operations,
  schema/role/grant boundary and configuration.
- `docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` — G4 endpoint/view
  compatibility matrix.
- `docs/operations/SERVER-DATABASE-AUTH-MODE.md` — server-side account API and
  scoped service clients.
- `docs/operations/G4-REAL-CLIENT-TESTING.md` — real-client preparation and
  runtime tooling.

No production cutover, protected-save migration, web/UI change, store migration
or `tinsley_g4_client` owner-account change is part of this deliverable.

## 1. Scope and parity summary

The 14 G4 Blueprint routes tracked by the backend capability contract and live
verification are:

| # | Route | Database mode outcome |
|---|---|---|
| 1 | `GET /api/accounts` | Implemented read model from `game.v_account_summary` + `ops.v_online_sessions` |
| 2 | `POST /api/accounts` | Implemented proxy to `POST /account-api/v1/accounts` (`accounts:create`) |
| 3 | `GET /api/accounts/invites` | Implemented read model from `access.v_invite_codes` (no code hash) |
| 4 | `POST /api/accounts/invites` | Implemented proxy to `POST /account-api/v1/invites` (`accounts:invite`) |
| 5 | `GET /api/accounts/registration-policy` | Implemented read-only view `access.v_registration_settings` |
| 6 | `GET /api/accounts/{id}` | Implemented detail read model + sessions + recent admin audit |
| 7 | `POST /api/accounts/{id}/status` | Implemented proxy (`accounts:moderate`), configured protected accounts refused |
| 8 | `POST /api/accounts/{id}/sessions/revoke` | Implemented proxy (`sessions:revoke`), configured protected accounts refused |
| 9 | `POST /api/accounts/{id}/credential-reset` | Implemented proxy (`accounts:reset`), configured protected accounts refused |
| 10 | `POST /api/players/{account}/dev/items` | Fail closed `503 DB_MODE_UNAVAILABLE` (server-owned gameplay) |
| 11 | `POST /api/players/{account}/dev/wallet` | Fail closed `503 DB_MODE_UNAVAILABLE` (server-owned gameplay) |
| 12 | `POST /api/archive/checkpoints` | Fail closed `503 DB_MODE_UNAVAILABLE` (snapshot create server-owned) |
| 13 | `POST /api/archive/clone` | Fail closed `503 DB_MODE_UNAVAILABLE` (snapshot clone server-owned) |
| 14 | `POST /api/archive/restore` | Fail closed `503 DB_MODE_UNAVAILABLE` (snapshot restore server-owned) |

All 14 route strings appear in `GET /api/capabilities` under the relevant
feature `technical.endpoints` arrays. In database mode every route is either a
working server-owned account operation (1–9) or an explicit fail-closed
operation with exact blockers (10–14); none silently writes local save JSON or
`game`/`access` tables.

Parity boundary:

- **Implemented read models:** account directory/detail, online sessions, recent
  account audit, invite history (metadata only), registration policy, player
  dossier gameplay/quest/team/mail/snapshot metadata from migration `0006`
  views, merged audit, database health and archive snapshot metadata.
- **Implemented account mutations (proxied):** account creation, invite
  creation, status suspend/restore/disable/delete, active session revoke and
  credential-reset enrollment ticket. Blueprint holds no `game`/`access` write
  grant; the server API performs the transaction, bumps `state_rev`, invalidates
  leases and writes `admin.audit_log`. Blueprint also writes its local
  `audit.jsonl` entry after a successful proxy response.
- **Unavailable by design:** Developer Mode item/wallet edits, snapshot
  create/clone/restore, legacy file-mode ban/unban, economy scheduling and
  deployment/rollback. See §6 for exact blockers.

## 2. Authority, protected accounts and audit boundary

Blueprint local admin authentication is unchanged (`admins.json`/`audit.jsonl`
under the Blueprint private state directory). Roles: `owner`, `admin`, `gm`,
`readonly`.

| Operation class | Required role |
|---|---|
| Account list/detail/invites history/registration policy, capabilities, health | Any authenticated Blueprint admin session |
| Account creation, invite creation, status, session revoke, credential reset | `owner` or `admin` (`403` for `gm`/`readonly`) |
| `GET /api/audit` | `owner` or `admin` |
| Archive list/inspect/verify | `owner`, `admin` or `gm` |
| Archive create/clone/restore | `owner` or `admin` |
| Developer Mode item/wallet edits | `owner` or `admin` **and** session Developer Mode enabled; in DB mode still `503` |
| `POST /api/auth/developer-mode` | `owner` or `admin` plus password re-check |

**Protected accounts (installation-specific).** Protected-account identity is
never hardcoded in source, tests or docs. The sole source is
`TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS`, a non-empty comma-separated list of
canonical UUIDs (8-4-4-4-12 hex, trimmed and lower-cased; empty entries,
duplicates and malformed values are rejected). Each installation supplies its
own owner account UUID(s) from trusted local runtime/launcher configuration
outside the repository; tests use synthetic UUIDs only. The real-client tooling
(`prepare_g4_realclient.py` / `g4_realclient.py blueprint`) must pass this
variable from trusted local runtime configuration outside the repo alongside
the account API URL/token.

- **Fail closed when misconfigured:** missing, empty or malformed
  `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS` does not silently unprotect
  accounts. Blueprint still starts for diagnostics, but every account mutation
  (`POST /api/accounts`, `POST /api/accounts/invites`, `status`,
  `sessions/revoke`, `credential-reset`) returns `503` with code
  `PROTECTED_ACCOUNT_CONFIG_INVALID` before input validation, server API calls,
  audit writes or state changes. `GET /api/capabilities` exposes
  `protected_account_config: {valid:false, configured:true|false, count:0,
  env_var, error}` and marks account mutation capabilities `unavailable`;
  `GET /api/database/health` adds a failing `protected_account_config` check,
  reports the same block and degrades (`ok:false`).
- Account mutations (`status`, `sessions/revoke`, `credential-reset`) check the
  protected list **before** confirm validation, server API calls, audit writes
  or any state change, returning `409` with code `PROTECTED_ACCOUNT` and
  message `account '<id>' is protected and cannot be modified by Blueprint; no
  state change was attempted`. Ordinary configured/disposable accounts remain
  administrable.
- `GET /api/accounts` returns `protected_accounts` plus
  `protected_account_config` and annotates each account with
  `protected: true|false`; protected rows also include
  `mutation_gate: "protected_account: Blueprint refuses status/session/credential mutations"`.
- `GET /api/accounts/{id}` annotates `protected` (and `mutation_gate` when
  protected) and includes `protected_account_config`.
- Refused protected mutations never reach the server account API and never
  append a success audit row. Tests cover synthetic protected IDs, ordinary
  account administration, and the missing/empty/malformed fail-closed paths.

**Audit.**

- The server account API writes `admin.audit_log` rows (`account.register`,
  `account.status.suspend|restore|disable|delete`, `account.sessions.revoke`,
  `account.enrollment_ticket.issue`, `access.invite.issue`) inside its own
  transaction.
- Blueprint appends `audit.jsonl` after successful proxy responses only:
  `accounts.create`, `accounts.status.<action>`, `accounts.sessions.revoke`,
  `accounts.credential_reset`, `accounts.invite_create`.
- `GET /api/audit` merges `admin.audit_log` (`source:"admin.audit_log"`) with
  local `audit.jsonl` (`source:"blueprint_local_audit"`), redacts detail values
  and suppresses near-duplicate mirrored rows within 3 seconds.
- Passwords, one-time credential-reset tickets (`tenr_...`) and invite codes
  (`tinv_...`) are never written to audit details or logs. Credential-reset
  audit records only `ticket_id` and `sessions_revoked`; invite creation records
  only the invite id; account creation records username and idempotent replay
  flag.

## 3. Route-by-route behavior

All account routes return `503 DB_MODE_UNAVAILABLE` in default file mode after
authentication. Mutations additionally require the loopback account API URL and
scoped service token; without them they fail closed with `503
DB_MODE_UNAVAILABLE` and perform no audit write or state change. Server API
non-2xx statuses are preserved with code `ACCOUNT_API_REJECTED`; connection
failures/timeouts map to `502 ACCOUNT_API_UNAVAILABLE`; a server `401` never
echoes the token.

### 3.1 `GET /api/accounts` — account directory

- Auth: any authenticated admin session.
- Query: `q` (case-insensitive substring over display name, account UUID,
  status or role id), `status` (`invited|active|suspended|disabled|deleted`;
  other values `400 BAD_REQUEST`), `limit` (default 100, clamped 1–500), `offset`
  (default 0, minimum 0).
- Source: `game.v_account_summary` with online count correlated from
  `ops.v_online_sessions`; ordered by `created_at ASC, account_id ASC`.
- Response: `{total, limit, offset, accounts, database_mode:true,
  source:"game.v_account_summary", account_api_configured, protected_accounts,
  protected_account_config}`.
  Each account row: `account_id`, `account`, `username_display`, `status`,
  `role_id`, `state_rev`, `existing_account`, `created_at_ms`,
  `updated_at_ms`, `online`, `online_sessions`, `account_class`,
  `account_class_basis`, `account_class_confidence:"heuristic"`,
  `account_class_authoritative:false`, `source:"game.v_account_summary"`,
  plus `protected` (and `mutation_gate` when protected).
- File mode: `503 DB_MODE_UNAVAILABLE`.

### 3.2 `POST /api/accounts` — account creation proxy

- Auth: `owner`/`admin`.
- Body: `{username, password, display_name?, invite_code?, idempotency_key?,
  confirm}`. `confirm` must equal `CREATE ACCOUNT` exactly.
- Validation: username trimmed 1–128 chars; password 1–512 chars;
  `display_name` ≤ 128; `invite_code` ≤ 512; `idempotency_key` trimmed ≤ 128.
  Blank optional values are omitted.
- Proxy: `POST /account-api/v1/accounts` (scope `accounts:create`), bearer
  service token, optional `Idempotency-Key` header added when provided. Password
  is forwarded only to the server and is never logged or audited.
- Success: `{ok:true, database_mode:true, via:"server_account_api",
  result:<server RegisterAccountResponse>}`. On idempotent replay the server
  returns the original account id with `idempotent_replay:true` and creates no
  new row (live verification: 3 creates, replay status 200, same account id,
  `admin.audit_log` `account.register` delta 3 for 4 requests).
- Audit: local `accounts.create` with target `account_id` (or `unknown`),
  username and `idempotent_replay`; no password. Server writes `account.register`.
- Preconditions: database mode + configured account API; otherwise `503`. Bad
  confirm or invalid field returns `400` before any server API call.
- File mode: `503 DB_MODE_UNAVAILABLE`.

### 3.3 `GET /api/accounts/invites` — invite history

- Auth: any authenticated admin session.
- Source: `access.v_invite_codes` (`code_hash` is never selected or exposed),
  latest 500 ordered by `created_at DESC, invite_id`.
- Response: `{count, invites, database_mode:true,
  source:"access.v_invite_codes", note}`. Each invite: `invite_id`, `max_uses`,
  `uses`, `expires_at_ms`, `created_by`, `created_at_ms`, `disabled_at_ms`,
  `note`.
- File mode: `503 DB_MODE_UNAVAILABLE`.

### 3.4 `POST /api/accounts/invites` — invite creation proxy

- Auth: `owner`/`admin`.
- Body: `{max_uses?, expires_in_seconds?, note?, confirm}`. `confirm` must
  equal `CREATE INVITE CODE` exactly. `max_uses` 1–10000; `expires_in_seconds`
  1–31536000; `note` ≤ 500 chars.
- Proxy: `POST /account-api/v1/invites` (scope `accounts:invite`).
- Success: `{ok:true, database_mode:true, via:"server_account_api",
  result:<server response>}`; the one-time `tinv_...` code is returned once in
  `result.code` and is never logged or audited.
- Audit: local `accounts.invite_create` with target `invite_id`; server writes
  `access.invite.issue`.
- File mode / missing API: `503 DB_MODE_UNAVAILABLE`.

### 3.5 `GET /api/accounts/registration-policy` — registration policy read

- Auth: any authenticated admin session.
- Source: `access.v_registration_settings` singleton row.
- Response: `{policy, database_mode:true,
  source:"access.v_registration_settings", note}` where `policy` is
  `{singleton, policy, updated_by, updated_at_ms}` or `null` if absent.
- Read-only; policy changes remain server-owned. File mode: `503`.

### 3.6 `GET /api/accounts/{id}` — account detail

- Auth: any authenticated admin session.
- Lookup: UUID or display name, case-insensitive display match; empty or
  > 128 chars returns `400`; unknown returns `404 NOT_FOUND`.
- Response: base account summary (same fields as list rows, `source` included)
  plus `online_sessions_detail` (from `ops.v_online_sessions`),
  `online` boolean, `recent_admin_audit` (latest 25 `admin.audit_log` rows for
  the account UUID), `database_mode:true`, `persistence:{mode:"database",
  read_views:["game.v_account_summary","ops.v_online_sessions","admin.audit_log"],
  game_state_mutations:"server-owned; Blueprint has no write grant on game tables"}`,
  and protected annotation.
- File mode: `503 DB_MODE_UNAVAILABLE`.

### 3.7 `POST /api/accounts/{id}/status` — status moderation proxy

- Auth: `owner`/`admin`. Path must be an account UUID (`400` otherwise).
- Body: `{action, reason?, confirm}`. `action` must be one of `suspend`,
  `restore`, `disable`, `delete`; `reason` ≤ 500 chars; `confirm` must echo the
  account UUID case-insensitively.
- Order: role → DB mode → UUID parse → action check → **protected check
  (`409`)** → confirm echo (`400`) → reason length (`400`) → account API
  readiness (`503`).
- Proxy: `POST /account-api/v1/accounts/{id}/status` (scope
  `accounts:moderate`) with `{action, confirm, reason?}`.
- Server transaction: updates account status, bumps `state_rev`, revokes active
  `ops.account_sessions` leases on `suspend`/`disable`/`delete`, writes
  `admin.audit_log` `account.status.<action>`.
- Blueprint: writes local audit `accounts.status.<action>` only after success;
  returns `{ok:true, database_mode:true, via:"server_account_api", result}`.
- Live evidence: bad confirm `400` with no state change; suspend bumped
  `state_rev`, revoked the active lease and rejected login; restore returned
  active; disable/delete bumped `state_rev`, wrote admin audit and rejected login.
- File mode / missing API: `503 DB_MODE_UNAVAILABLE`.

### 3.8 `POST /api/accounts/{id}/sessions/revoke` — active session revoke proxy

- Auth: `owner`/`admin`. Path UUID; **protected check first (`409`)**.
- Body optional: `{confirm}` must equal `REVOKE SESSIONS` exactly (`400`
  otherwise).
- Proxy: `POST /account-api/v1/sessions/revoke` (scope `sessions:revoke`) with
  `{account_id}`.
- Server transaction: revokes active session leases, bumps `state_rev`, writes
  `admin.audit_log` `account.sessions.revoke`.
- Blueprint: local audit `accounts.sessions.revoke`; response
  `{ok:true, database_mode:true, via:"server_account_api", result}`.
- Live evidence: one active lease revoked (`sessions_revoked=1`, all session
  states `revoked`, `state_rev` bumped, admin audit row written); a fresh login
  after revoke was accepted (new lease).
- File mode / missing API: `503`.

### 3.9 `POST /api/accounts/{id}/credential-reset` — credential reset proxy

- Auth: `owner`/`admin`. Path UUID; **protected check first (`409`)**.
- Body optional: `{confirm, expires_in_seconds?, must_change?}`. `confirm` must
  equal `RESET CREDENTIAL`; `expires_in_seconds` 1–604800; `must_change`
  optional boolean.
- Proxy: `POST /account-api/v1/accounts/{id}/credential-reset` (scope
  `accounts:reset`) with `{expires_in_seconds?, must_change?}`.
- Server: revokes active sessions first, inserts `access.enrollment_tickets`
  row and `admin.audit_log` `account.enrollment_ticket.issue`, returns a
  one-time `tenr_...` enrollment ticket with `ticket_shown_once:true`.
- Blueprint: returns the server result once; never logs/audits the ticket.
  Local audit `accounts.credential_reset` records only `ticket_id` and
  `sessions_revoked`.
- Live evidence: `tenr_` ticket returned once, one `access.enrollment_tickets`
  row, one admin audit row.
- File mode / missing API: `503`.

### 3.10–3.11 Developer Mode item/wallet edits — fail closed

Routes: `POST /api/players/{account}/dev/items`,
`POST /api/players/{account}/dev/wallet`.

- Auth: `owner`/`admin` **and** session Developer Mode must be enabled
  (`require_dev`), otherwise `403 FORBIDDEN` ("Developer Mode is required for
  this operation") even in database mode. `POST /api/auth/developer-mode`
  toggles the session flag (password re-check required, audited as
  `auth.developer_mode`) but does **not** unlock database gameplay edits.
- Database mode: returns `503 DB_MODE_UNAVAILABLE` immediately after the DB
  check, before confirm/body validation, gateway probes, save writes or audit:
  - items: `direct player save edits are disabled in database mode; exact
    blockers: (1) the server exposes no admin gameplay command API (account API
    routes cover account administration only), and (2) tinsley_blueprint holds
    no INSERT/UPDATE/DELETE grant on game/access tables; no local or database
    write was attempted`
  - wallet: `direct player wallet edits are disabled in database mode; exact
    blockers: ...` (same two blockers).
- Live evidence: after enabling Developer Mode, both routes returned `503
  DB_MODE_UNAVAILABLE` with both blocker phrases; account `state_rev` stayed
  unchanged; no local checkpoint files were created.
- File mode keeps the existing offline edits path (confirm `EDIT PLAYER`,
  gateways stopped, pre-edit checkpoint, owner/admin + Developer Mode).

### 3.12–3.14 Archive snapshot mutations — fail closed

Routes: `POST /api/archive/checkpoints`, `POST /api/archive/clone`,
`POST /api/archive/restore`.

- Auth: `owner`/`admin`.
- Database mode: each route returns `503 DB_MODE_UNAVAILABLE` immediately after
  role check and before body validation or local/database writes, with exact
  blocker messages:
  - create: `local file checkpoint creation is unavailable in database mode;
    exact blockers: server/store snapshot create command API is not exposed and
    tinsley_blueprint has no write grant on game.account_snapshots; no local or
    database write was attempted`
  - clone: same with `cloning` and `snapshot clone command API`
  - restore: same with `restore` and `snapshot restore command API`.
- Live evidence: all three returned `503 DB_MODE_UNAVAILABLE` with the snapshot
  blocker wording; no local checkpoint directory was created; account state
  unchanged.
- Read-only archive routes remain available in database mode: `GET
  /api/archive/checkpoints` returns legacy local checkpoints plus
  `database_snapshots` (`available:true`, `status:"metadata_only"`,
  `read_only:true`, `source:"game.v_account_snapshots"`, metadata items without
  payload); inspect/verify remain local read-only reads.
- File mode keeps existing file checkpoint behavior (offline gateway gate,
  protected names/accounts refused, cross-process lock, confirm tokens
  `CLONE`/`RESTORE`).

## 4. Account API configuration, service client and restricted token

| Setting | Requirement |
|---|---|
| `TINSLEY_BLUEPRINT_DB_MODE` | Must be `1`; any other value or any DB-mode variable without it fails startup. |
| `TINSLEY_BLUEPRINT_DATABASE_URL` | `postgresql://tinsley_blueprint:...@host:port/db...`; wrong role/malformed/empty fails startup; never logged. |
| `TINSLEY_SERVER_ACCOUNT_API_URL` | Optional; loopback `http://` or `https://` (`127.0.0.1`, `localhost`, `[::1]`), no credentials, valid port. The built-in client uses loopback HTTP. |
| `TINSLEY_SERVER_SERVICE_TOKEN` | Optional, but a token without the URL fails startup; token ≤ 512 chars with no whitespace/control chars. Auth header `Authorization: Bearer <token>`. Never logged, echoed in errors or audited. |
| `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS` | Required in database mode; installation-specific non-empty comma-separated canonical UUIDs from trusted local runtime config outside the repo. Missing/empty/malformed fails closed with `503 PROTECTED_ACCOUNT_CONFIG_INVALID`; no hardcoded default owner UUID. |

`account_api_configured` is true only when both the account API URL and service
token are configured. With only the URL set, mutations fail closed with a
`TINSLEY_SERVER_SERVICE_TOKEN is not configured` `503`.

**Least-privilege service client and real-client provisioning.**

- `tools/realclient/g4_common.py` defines the restricted token contract:
  client id `blueprint-g4-admin`, scopes `accounts:create`, `accounts:invite`,
  `accounts:moderate`, `accounts:reset`, `sessions:revoke`. Blueprint does not
  use `accounts:read` on the account API (directory/detail reads come from
  database views) and does not get enrollment-redeem scope.
- `tools/realclient/prepare_g4_realclient.py --prepare` provisions the service
  client through `tinsley-tools account service-client-create` and writes the
  raw `tsvc_...` token only to the restricted runtime secrets file
  `<runtime-root>/secrets/g4-blueprint-service-token.json` (restricted ACL,
  outside the repository; token is never printed or placed in the readiness
  report). It reuses the existing token only when the database hash, client id,
  enabled state and exact scope set match; otherwise it disables the old
  `blueprint-g4-admin` row and creates a timestamped client with the same
  exact scopes. `runtime.json` records `account_api` metadata (client id,
  scopes, token file path, URL template) without the token.
- `tools/realclient/g4_realclient.py blueprint` injects
  `TINSLEY_SERVER_ACCOUNT_API_URL=http://127.0.0.1:<account_api_port>` and
  `TINSLEY_SERVER_SERVICE_TOKEN=<token from restricted file>` into the
  Blueprint process environment, adds the token to log redaction, and prints a
  warning (with the prepare command) when the token file is missing so account
  mutations fail closed visibly.
- The loopback client validates custom headers (`Idempotency-Key`), rejects
  control/CR/LF/colon injection, omits `Host`/`Authorization` overrides, and
  never includes the token or raw database errors in responses.

## 5. Capability metadata (`GET /api/capabilities`)

Response schema is `capability_schema: 2` with top-level `features`, `mode`
(`file`/`database`), `database_mode`, `account_api_configured`, `product`,
`phase:"Phase III"`, `stage:"G4"`, `expected_schema_version` (`7` in database
mode, `null` in file mode) and a `technical` block documenting
`metadata_only:true`, `notes_are_user_facing:true`,
`implementation_details_field:"technical"` and
`failure_blockers_field:"diagnostics.blockers"`.

Each feature is built by the shared `capability(...)` helper:

```json
{
  "id": "...", "label": "...", "status": "implemented|partial|unavailable",
  "note": "user-facing summary without table/view/migration names",
  "mode": "file|database",
  "technical": {"mode": "...", "endpoints": ["METHOD /api/..."],
                "storage": ["..."], "migrations": ["..."],
                "implementation": "..."},
  "diagnostics": {"blockers": ["..."], "failure_mode": "..."}
}
```

`note` fields are user-facing and are tested to contain no `game.v_`/`ops.v_`/
`access.v_`/`admin.`/`migration 000x` internals; implementation detail lives in
`technical` and exact failure reasons in `diagnostics.blockers`.

Feature counts: **26** features in file mode; database mode adds **5**
database-mode features (`database_mode`, `database_health`,
`gameplay_read_models`, `account_snapshots`, `admin_gameplay_commands`) for
**31** total.

Key statuses in database mode (all implemented when the account API is
configured unless noted):

| Feature id | Status | Notes |
|---|---|---|
| `account_directory` | `implemented` | Reads list/detail/invites/registration policy; endpoints all four GET routes |
| `account_creation` | `implemented` / `unavailable` | Implemented only with DB mode + configured API; otherwise unavailable with API-config blocker |
| `password_reset` | `implemented` / `unavailable` | Credential reset proxy; configured protected accounts refused |
| `kick_player` | `implemented` / `unavailable` | Session revoke proxy; configured protected accounts refused |
| `invite_creation` | `implemented` / `unavailable` | Invite creation proxy; one-time code |
| `account_status_management` | `implemented` / `unavailable` | Suspend/restore/disable/delete proxy; configured protected accounts refused |
| `developer_mode` | `unavailable` | Fail-closed with exact server-API and no-write-grant blockers |
| `admin_gameplay_commands` | `unavailable` | DB-only feature; lists account API routes and no-write blocker |
| `archive_checkpoints` | `partial` | Legacy reads + snapshot metadata; create/clone/restore 503 |
| `account_snapshots` | `partial` | Metadata-only `game.v_account_snapshots`; mutations server-owned |
| `gameplay_read_models` | `implemented` | Migration `0006` read views; mutations server-owned |
| `database_health` | `implemented` | Health/privilege posture endpoint |
| `players` | `implemented` | Read-only DB dossier |
| `quest_inspector` | `implemented` | Authored task metadata + read-only DB quest views |
| `sparrow_post_mail` | `partial` | Mailbox claim state/server delivery boundary remains server-owned |
| `welcome_mail` | `implemented` | DB revisions/active + admin mail test rows; draft process-local |
| `ban_player` / `unban_player` | `unavailable` | Use account status management in DB mode |
| `economy_profiles` | `partial` | Supported Vitality fields only |
| `economy_scheduling`, `deployment_rollback` | `unavailable` | Deferred P2/P3 |
| `builds` | `partial` | Read-only binary/provenance report |

`developer_mode` diagnostics blockers (database mode):

1. `Server admin gameplay command API is not exposed: the loopback server
   account API provides only account administration (invites, account
   create/status/credential-reset/sessions-revoke); no item, wallet or snapshot
   command route exists.`
2. `tinsley_blueprint holds no INSERT/UPDATE/DELETE grant on game or access
   tables (health reports game_write_privilege=false).`

`admin_gameplay_commands` diagnostics blockers list the seven server account API
routes (`POST /account-api/v1/invites`, `POST /account-api/v1/accounts`,
`GET /account-api/v1/accounts/{id}`,
`POST /account-api/v1/accounts/{id}/credential-reset`,
`POST /account-api/v1/accounts/{id}/status`,
`POST /account-api/v1/sessions/revoke`, `POST /account-api/v1/enrollment/redeem`)
and the no-write-grant boundary. `archive_checkpoints` and
`account_snapshots` carry the missing snapshot create/clone/restore command API
blocker.

Related status/provenance fields added alongside capabilities:

- `GET /api/auth/status` returns `phase:"Phase III"`, `stage:"G4"`,
  `version`, and a `release` block with `mode` (`database`/`file`),
  `commit_short`, `commit_source`, `branch`, `working_tree_dirty`,
  `build_time_ms` and `verified_tag` (in addition to existing `environment`).
- `GET /api/overview` and `GET /api/builds` expose
  `verified_tag_is_baseline` and `verified_baseline_tag`
  (`pre-blueprint-verified-7779935`); `verified_tag` is `none` unless the
  baseline tag actually exists in the repository. Overview adds
  `repo_head_matches_build` and build phase/stage; builds adds `current_build`
  provenance (`commit`, `branch`, `repo_head`, dirty flag, build time, client
  and dataset versions, binary SHA-256) and keeps `deployment_supported:false`.

## 6. Fail-closed behavior and server-owned operations

| Operation | Database-mode response | Exact blocker |
|---|---|---|
| `POST /api/players/{account}/dev/items` | `503 DB_MODE_UNAVAILABLE` | No server admin gameplay command API; Blueprint has no INSERT/UPDATE/DELETE grant on game/access tables |
| `POST /api/players/{account}/dev/wallet` | `503 DB_MODE_UNAVAILABLE` | Same |
| `POST /api/archive/checkpoints` | `503 DB_MODE_UNAVAILABLE` | Server/store snapshot create command API not exposed; no write grant on `game.account_snapshots` |
| `POST /api/archive/clone` | `503 DB_MODE_UNAVAILABLE` | Snapshot clone command API not exposed; no write grant on `game.account_snapshots` |
| `POST /api/archive/restore` | `503 DB_MODE_UNAVAILABLE` | Snapshot restore command API not exposed; no write grant on `game.account_snapshots` |
| Account mutation with missing URL/token | `503 DB_MODE_UNAVAILABLE` | Server account API not configured |
| Legacy file-mode ban/unban | `unavailable` capability | Use account status management in database mode |
| Snapshot create/clone/restore capability | `partial` | Metadata reads only |

`POST /api/auth/developer-mode` itself remains available (owner/admin + password
re-check + audit) because Blueprint local Developer Mode also gates file-mode
operations and service control; in database mode it does not make gameplay
mutations available. Service control (`/api/services/*`) remains separately
available under owner/admin + Developer Mode with configured-binary and
tracked-child ownership verification and never writes game-state JSON.

Required server-side work to close the remaining gap: a scoped loopback admin
gameplay command API covering item grant/remove, wallet adjustment and snapshot
create/clone/restore with confirmation, transaction, audit, checkpoint and lease
protections, plus least-privilege grants if Blueprint were ever to call it.
Blueprint would proxy only; it must not receive direct `game`/`access` write
privileges.

## 7. Verification evidence

### 7.1 Unit/integration tests

- `cargo test -p tinsley-blueprint` with **no database environment** (fresh run
  in this closure pass): **116 passed, 0 failed, 0 ignored** — 14 library unit
  tests, 0 main binary tests, 102 integration tests across 12 test binaries
  (`archive_safety` 18, `auth_security` 9, `blueprint_safety` 10,
  `corrections_api` 2, `data_api` 9, `database_mode` 11, `final_polish` 4,
  `mail_recipient_snapshot` 13, `ops_api` 6, `refinements_api` 7,
  `selector_and_sets` 10, `semantic_metadata` 3), 0 doc-tests. The
  real-PostgreSQL tests in `database_mode.rs` early-return with an explicit
  `SKIP:` note when no DB URL is set.
- `cargo test -p tinsley-blueprint --test database_mode` against fresh
  disposable database `tinsley_g4_blueprint_closure` migrated to schema 7
  (`migrate to_version:7`, `schema-version match:true`): **10 passed, 1 failed**
  (`db_welcome_rev2_five_attachments_fresh_account_claim_once_and_semantics`
  fails at `tests/database_mode.rs:1246` comparing stored normalized Welcome
  snapshot attachments, which include explicit `null` selector fields, with the
  raw request attachments). This is a Welcome attachment serialization
  assertion owned by the `database_mode.rs`/welcome workstream, not an account
  route failure; all protected-owner, account creation, capability metadata,
  health, mail, policy/economy and fail-closed tests passed. No other test in
  the binary failed.
- `python -m unittest discover -s tools/realclient -p "test_*.py" -v`: **52
  tests, OK** (including the restricted Blueprint service-token file
  validation/redaction helpers and prepare-script behavior).

### 7.2 Live disposable-database verification

Script `g4_bp_live_verify.py` ran against disposable database
`tinsley_g4_blueprint_live` (source `tinsley_g4_client` read-only for the
protected owner comparison; owner never mutated), schema 7, with Blueprint DB
mode, loopback account API, and the restricted service token provisioned by
`prepare_g4_realclient.py`. Result: **`ok: true`** (`verify-results.json`).

Verified in that run:

- Blueprint startup/readiness: health `status:"ok"`, `ok:true`, role
  `tinsley_blueprint`, schema 7/7, `account_api_configured:true`,
  `game_write_privilege:false`, `missing_grants:[]`; direct SQL confirmed
  **0** `game`/`access` tables with INSERT/UPDATE/DELETE for the Blueprint role.
- Capabilities: `database_mode:true`, `account_api_configured:true`,
  phase/stage `Phase III`/`G4`, schema 2, `missing_g4_routes:[]`; expected
  statuses (`account_creation`, `account_status_management`, `password_reset`,
  `kick_player`, `account_directory`, `invite_creation` implemented;
  `developer_mode`, `admin_gameplay_commands` unavailable;
  `archive_checkpoints`, `account_snapshots` partial; `players`,
  `gameplay_read_models`, `database_health` implemented) and blocker strings.
- Account creation: 3 disposable accounts created (`statuses all active`),
  idempotent replay returned 200 with same `account_id` and
  `idempotent_replay:true`; `admin.audit_log` `account.register` delta 3.
- Reads: list returned the created accounts with `protected` flags and
  `protected_accounts` containing the owner UUID; detail by UUID returned 200;
  owner detail had `protected:true` and `mutation_gate`; registration policy
  `operator_only` from `access.v_registration_settings`.
- Protected owner: suspend, disable, sessions/revoke and credential-reset all
  returned `409 PROTECTED_ACCOUNT` (4/4); owner `status=active, state_rev=1195`
  unchanged before/after and at final check; source `tinsley_g4_client` owner
  unchanged.
- Bad confirm: status `400`, account `status=active, state_rev=0` unchanged.
- Suspend: active lease revoked, `state_rev` bumped 1→2, admin audit row,
  login rejected while suspended. Restore: status active, admin audit row.
- Session revoke: active lease revoked, `sessions_revoked=1`, all session states
  `revoked`, `state_rev` bumped, admin audit row; fresh login after revoke
  accepted.
- Credential reset: ticket format `tenr_...`, `ticket_shown_once:true`, one
  `access.enrollment_tickets` row, one admin audit row.
- Disable/delete: statuses `disabled`/`deleted`, `state_rev` bumped, admin audit
  rows, login rejected while disabled/deleted.
- Invite creation: `tinv_...` code format, one `access.invite_codes` row, admin
  audit row, invite present in history from `access.v_invite_codes`; history
  exposed neither the code nor `code_hash`.
- Developer Mode: enabled for owner; `dev/items`, `dev/wallet`, archive
  create/clone/restore all returned `503 DB_MODE_UNAVAILABLE` with exact blocker
  text; account state unchanged; no local checkpoint created.
- Audit: `/api/audit` returned `sources:["admin.audit_log",
  "blueprint_local_audit"]`; all required local actions (`accounts.create`,
  `accounts.status.suspend|restore|disable|delete`,
  `accounts.sessions.revoke`, `accounts.credential_reset`,
  `accounts.invite_create`) and DB actions (`account.register`,
  `account.status.suspend|restore|disable|delete`,
  `account.sessions.revoke`, `account.enrollment_ticket.issue`,
  `access.invite.issue`) present; no secret values in audit response, server
  log, Blueprint log or local audit (leaks=0).
- Local state: only `admins.json` in the Blueprint state directory; no
  forbidden `mail.json`/`welcome_*`/`reward_policy.json`/`economy_*.json`
  created.

### 7.3 Known remaining items

1. **Welcome attachment serialization test failure** (see §7.1): the DB-mode
   test `db_welcome_rev2_five_attachments_fresh_account_claim_once_and_semantics`
   currently fails its attachment equality assertion because stored expanded
   attachments include explicit `null` selector fields. This is outside the
   account-route/backend files and is tracked with the `database_mode.rs` /
   Welcome workstream.
2. **Snapshot command API**: server/store snapshot create/clone/restore is not
   exposed; Blueprint remains metadata-read-only and fail-closed on mutations.
3. **Gameplay command API**: no server admin command route exists for item or
   wallet edits; Blueprint holds no game/access write grant.
4. **Welcome read projection**: per-delivery `template_revision` and
   `attachment_count` are returned as `null` in database mode because the
   least-privilege columns granted on `game.welcome_deliveries` do not include
   them; active revision/attachment count are shown from
   `admin.welcome_template_revisions`. A future forward-only view/grant
   migration could expose them without widening table writes.
5. **Mailbox claims**: Sparrow Post reads `game.v_mail_claims`; claim/read/
   delete state beyond that projection and attachment grants remain
   server-owned.

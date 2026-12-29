# Server database authentication mode (G2 isolated account foundation)

Status: **G2 isolated development mode only**. It wires server account
authentication and session leases to PostgreSQL (`tinsley-store`, schema
version 3) behind explicit environment gates while gameplay persistence stays
file-backed. It is not a public/production cutover and must not be exposed
beyond loopback/the isolated development environment.

Related documents: `docs/architecture/PHASE-III-G2-STORE-CONTRACT.md`,
`docs/operations/LOCAL-POSTGRESQL-DEV.md`,
`docs/architecture/PHASE-III-ACCOUNT-AND-AUTH-DESIGN.md`.

## 1. Environment gates and startup

Default mode is unchanged: with no database variables set, `tinsley-server`
runs `StorageMode::File` exactly as before.

To start the isolated G2 database account-foundation mode, **all three** gates
are required:

| Variable | Required value | Notes |
|---|---|---|
| `TINSLEY_STORAGE_MODE` | `postgres` | Default `file`. Any other value fails startup. |
| `TINSLEY_ENABLE_G2_ACCOUNT_DB` | `1` | Explicit isolation gate. `1` without `postgres` mode fails startup. |
| `TINSLEY_DATABASE_URL` | PostgreSQL URL for the `tinsley_server` role | Never logged, never printed, redacted in `Debug` output. Missing/empty fails startup with **no file-mode fallback**. |

Optional runtime settings:

| Variable | Default | Bounds / values |
|---|---|---|
| `TINSLEY_SECOND_LOGIN_POLICY` | `takeover` | `takeover` or `reject`; anything else fails startup. |
| `TINSLEY_LEASE_SECS` | `300` | Integer `1..=86400`. |
| `TINSLEY_ACCOUNT_API_PORT` | unset (API disabled) | `1..=65535`. Requires `TINSLEY_STORAGE_MODE=postgres`; setting it in file mode fails startup. |
| `TINSLEY_ACCOUNT_API_HOST` | `127.0.0.1` | Must be loopback (`127.0.0.1`, `::1` or `localhost`; `localhost` binds `127.0.0.1`). Non-loopback fails startup. |
| `TINSLEY_BINARY_SHA256` | unset | Optional ASCII `<= 128` bytes recorded on the server instance row. |

Startup sequence in database mode:

1. Parse configuration and validate the gate (exit code 2 on gate errors).
2. `Store::connect` with `StoreConfig` using the `tinsley_server` role.
3. `Store::check_schema_version()` — fail closed if the schema version differs
   from the binary's embedded migrations (exit code 3).
4. `Store::register_server_instance("server", pid, binary_sha256,
   listen_ports)` with a JSON object of gate/HTTP/account-API ports.
5. `Store::cleanup_stale_sessions(stale_after)` (stale threshold is
   `max(3 * lease_secs, 600s)`).
6. Spawn the gateway with the DB handle (`GatewayDb { store, instance_id,
   second_login_policy, lease_secs }`) and, if configured, the loopback-only
   account HTTP API.
7. Database unavailable, schema mismatch, registration failure or cleanup
   failure aborts startup (exit code 3); there is no silent fallback.

## 2. Gateway login and session leases

In database mode `CS_Account_Login` (10001) is authenticated by
`Store::login_with_password` (Argon2id + lockout + policy inside
`tinsley-store`; accounts are never created at login):

- Field 1 must pass the existing safe username check
  (`[A-Za-z0-9_-]{1,96}` at the protocol boundary; the store applies its own
  username rules).
- Field 2 is the password bytes: non-empty, valid UTF-8, capped at 256 bytes.
  The password and raw login body are never logged (the existing login log
  redaction stays in place); only a safe reason code is logged on failure.
- On `InvalidCredentials`, `AccountInactive`, `SessionActive`, a database
  error or any other refusal, the gateway performs **no** account state
  assignment, mail-push registration, UDP session update, progress load/save,
  welcome mail or other file side effects and answers `SC_Account_Login`
  (10002) with a non-zero result. G2 reuses the verified generic refusal
  result `1805` (`LOGIN_RESULT_REFUSED`) for every database-mode refusal; the
  exact official result-code mapping for invalid credentials / inactive
  account / active second session is **unresolved** and must not be inferred
  from 1805. `proto::LOGIN_RESULT_DB_REFUSAL_GENERIC` documents this.
- On success the gateway sets the account to the lease's `username_norm`,
  sets `role_id` from `lease.role_id` (never overwritten by the legacy
  `role_id_for` formula) and keeps the `SessionLease` locally. The legacy
  file-backed `welcome_mail` entitlement creation is skipped because DB
  registration owns the Welcome entitlement.
- Gameplay state is still loaded/saved through the existing file-backed flow
  for now; this is an explicitly gated G2 account foundation until G3.

### Session verification, reconnect and disconnect

- Every subsequent app command on a leased connection first calls
  `Store::verify_session`; a throttled `Store::heartbeat_session` (interval
  `lease_secs / 3`, clamped to 1..=60 seconds) extends the lease. Verification
  happens **before** any command handler can read or mutate state.
- `SessionSuperseded`, `SessionExpired`, `StaleRevision`, `AccountInactive`
  or a database error while verifying logs only the safe reason code and
  closes the connection before any command write. A session replaced by a
  takeover cannot mutate player files or account state.
- Any app command other than `CS_Account_Login` received before a successful
  login is rejected: no account state is returned and no files are loaded.
  `CS_Account_Info_Query_Req` (10029) receives an explicit empty
  `SC_Account_Info_Query_Rsp` (10030); other commands receive an empty
  `cmd + 1` refusal. This applies to reconnect attempts as well — a reconnect
  must authenticate with `CS_Account_Login` first.
- A connection that already holds a lease cannot re-authenticate in place
  (`CS_Account_Login` while authenticated is refused).
- On disconnect, `Store::release_session(lease)` is called before the local
  session registry entry is removed. The store only releases the lease if the
  lease's `session_id` still owns the active row, so a superseded connection
  can never release the newer session.

### Second-login policy

- `TINSLEY_SECOND_LOGIN_POLICY=takeover` (default): a second successful login
  immediately replaces the active lease/session id; the old connection fails
  its next verification and is closed.
- `TINSLEY_SECOND_LOGIN_POLICY=reject`: a second login while the existing
  lease is active and unexpired fails with `SessionActive`, mapped to the
  generic 1805 refusal with no side effects.

Expired/revoked/released leases are replaced under either policy.

## 3. Account HTTP API (loopback only)

Enabled by `TINSLEY_ACCOUNT_API_PORT` in database mode. It listens only on a
loopback address (default `127.0.0.1`), never on a public interface.
Authentication is a service bearer token:

```
Authorization: Bearer tsvc_...
```

Each request calls `Store::verify_service_token(token, required_scope)`. Any
missing/invalid/disabled token or missing scope returns a generic `401
{"error":"unauthorized"}` with `WWW-Authenticate: Bearer` (the store
deliberately does not distinguish unknown token from missing scope). Request
bodies are limited to 64 KiB and validated as JSON.

| Method & path | Required scope | Request body | Response |
|---|---|---|---|
| `POST /account-api/v1/invites` | `accounts:invite` | `{ "max_uses"?: 1..10000 (default 1), "expires_in_seconds"?: 1..31536000, "note"?: <=500 chars }` | `201` `{ invite_id, code (tinv_..., shown once), max_uses, expires_at, created_by, code_shown_once }` |
| `POST /account-api/v1/accounts` | `accounts:create` | `{ "username", "password", "display_name"?, "invite_code"? }`; optional `Idempotency-Key` header (1..128 bytes) | `201` `RegisterAccountResponse` (`account_id`, `role_id`, `username_norm`, `username_display`, `status`, `state_rev`, `existing_account`, `welcome`, `idempotent_replay`) |
| `GET /account-api/v1/accounts/{id}` | `accounts:read` | — | `200` account summary (`account_id`, usernames, `role_id`, `status`, `state_rev`, `existing_account`, timestamps, `active_session`) |
| `POST /account-api/v1/accounts/{id}/credential-reset` | `accounts:reset` | `{ "expires_in_seconds"?: 1..604800 (default 3600), "must_change"?: bool (default true) }` | `200` `{ account_id, ticket_id, ticket (tenr_..., shown once), expires_at, must_change, sessions_revoked, ticket_shown_once }`; revokes active sessions first |
| `POST /account-api/v1/accounts/{id}/status` | `accounts:moderate` | `{ "action": "suspend"\|"restore"\|"disable"\|"delete", "reason"?: <=500 chars, "confirm": "<account id>" }` | `200` updated account summary |
| `POST /account-api/v1/sessions/revoke` | `sessions:revoke` | `{ "account_id": "<uuid>" }` | `200` `{ account_id, sessions_revoked }` |
| `POST /account-api/v1/enrollment/redeem` | `accounts:reset` **or** `accounts:create` | `{ "ticket": "tenr_...", "password": "<caller-chosen>" }` | `200` `{ account_id, username_norm, status, must_change, state_rev }` |

Registration policy is read from `access.registration_settings` at request
time:

- `operator_only`: allowed for the scoped `accounts:create` service client
  (`actor` = `client_id`); no invite code needed.
- `invite_only`: requires a non-empty `invite_code` (missing → `400
  invalid_invite`; expired/exhausted/unknown mapped below).
- `open`: no invite code required.
- `closed`: rejected with `403 {"error":"registration_closed"}`.

`credential-reset` revokes active sessions and issues a single-use enrollment
ticket; no password is generated. `enrollment/redeem` stores the caller's
chosen Argon2id credential, marks the ticket used, activates an `invited`
account and revokes sessions inside one store transaction.

Status transition confirmation: the `confirm` field must echo the account id
(case-insensitive UUID) or the request is rejected with `400
invalid_confirmation`.

Generic error mapping (never leaks hashes, database errors or internal
messages):

| Store error | HTTP | `error` code |
|---|---|---|
| `NotFound` | 404 | `not_found` |
| `InvalidUsername` / `WeakPassword` / `Config` | 400 | `invalid_username` / `weak_password` / `bad_request` |
| `InvalidInvite` / `InviteExpired` | 400 | `invalid_invite` / `invite_expired` |
| `InviteExhausted` / `UsernameTaken` / `Conflict` / `SessionActive` / `StaleRevision` / `EnrollmentUsed` | 409 | `invite_exhausted` / `username_taken` / `conflict` / ... |
| `EnrollmentInvalid` / `EnrollmentExpired` | 400 | `enrollment_invalid` / `enrollment_expired` |
| `Unauthorized` (operation-level, e.g. closed policy) | 403 | `forbidden` |
| `AccountInactive` | 403 | `account_inactive` |
| `Database` | 500 | `internal_error` |

Handlers log only client ids, account ids, action names and safe result codes;
passwords, bearer tokens, invitation codes, enrollment tickets, raw request
bodies and database errors are never logged. Audit rows are written by the
store commands themselves.

## 4. Operator/service CLI (`tinsley-tools account`)

All account DB commands connect with `TINSLEY_DATABASE_URL` (server role) and
verify the schema version first. Output is JSON on stdout; passwords are never
printed. Raw tokens/codes are printed once only where explicitly returned
(service token `tsvc_...`, invite code `tinv_...`, enrollment ticket
`tenr_...`). Passwords can be supplied with `--password` or the environment
variables `TINSLEY_ACCOUNT_PASSWORD` / `TINSLEY_PROBE_PASS` (prefer the
environment/secret helper so passwords do not appear in process arguments or
shell history).

```bash
# Service client (token shown once)
tinsley-tools account service-client-create \
  --client-id operator-dev --name "Operator dev" \
  --scopes accounts:invite,accounts:create,accounts:read,accounts:reset,accounts:moderate,sessions:revoke

# Invite (code shown once)
tinsley-tools account invite-create --max-uses 1 --expires-in-seconds 3600 --note "dev invite"

# Registration (policy must be allowed by server settings; optional Idempotency-Key)
TINSLEY_ACCOUNT_PASSWORD=... tinsley-tools account register \
  --username player01 --policy operator_only --actor operator:dev --idempotency-key reg-001

tinsley-tools account get --account-id <uuid>
tinsley-tools account get --username player01
tinsley-tools account list --limit 50 --offset 0

tinsley-tools account status --account-id <uuid> --action suspend --reason "maintenance"

# Revoke sessions + issue enrollment ticket (ticket shown once)
tinsley-tools account credential-reset --account-id <uuid> --expires-in-seconds 3600

# Redeem enrollment ticket with the account owner's chosen password
TINSLEY_ACCOUNT_PASSWORD=... tinsley-tools account redeem-ticket --ticket tenr_...

tinsley-tools account session-revoke --account-id <uuid>
tinsley-tools account policy-get
tinsley-tools account policy-set --policy invite_only

tinsley-tools account welcome-template-publish \
  --sender "Tinsley Team" --subject "Welcome" --body "Welcome to Tinsley" --activate
```

### Protocol-level auth smoke

```bash
TINSLEY_PROBE_PASS=... tinsley-tools account auth-smoke \
  --host 127.0.0.1 --port 40000 --username player01 [--hold-ms 3000]
```

`auth-smoke` performs the stock gate handshake and encrypted app envelope and
sends `CS_Account_Login` (10001) with field 1 = username and field 2 =
password, then reads `SC_Account_Login` (10002) and prints one JSON line:

```json
{"ok":true,"command":10002,"accepted":true,"result":0,"world_id":976,"role_id":<auth-smoke-role-id>,"username_echo_matches":true,"response_bytes":34}
```

It never prints the password, hashes or raw login body. A refusal reports
`accepted:false` with `result:1805` (or an error field if no reply was
received). `--hold-ms` keeps the connection (and its lease) open after the
reply so two concurrent invocations can exercise takeover vs reject behavior.

## 5. Running tests and a local isolated smoke

Secrets/URLs live outside the repository (`$HOME/tinsley-dev/secrets/dev-secrets.json`)
and must be injected via environment without printing them (for example with
the scratch helper `g2_run_with_db.py`):

```bash
cargo test -p tinsley-server                 # file mode + unit tests; DB router test SKIPs
python <scratch>/g2_run_with_db.py cargo test -p tinsley-server   # runs the real-DB router test
python <scratch>/g2_run_with_db.py cargo test --workspace
```

The account API router test skips with a `SKIP:` message when neither
`TINSLEY_TEST_SERVER_URL` nor `TINSLEY_DATABASE_URL` is set. With a database
it uses the shared PostgreSQL advisory test lock, creates disposable service
clients/accounts, and restores the baseline registration policy.

For an isolated server smoke, copy only the required datasets from `data/` to
a scratch data directory (never write into repository data), then start:

```bash
TINSLEY_STORAGE_MODE=postgres TINSLEY_ENABLE_G2_ACCOUNT_DB=1 \
TINSLEY_DATABASE_URL="<server role url from secret helper>" \
TINSLEY_DATA_DIR="<scratch data dir>" TINSLEY_GATE_PORT=41000 \
TINSLEY_HTTP_PORT=18080 TINSLEY_ACCOUNT_API_PORT=18081 \
TINSLEY_SECOND_LOGIN_POLICY=takeover TINSLEY_LEASE_SECS=120 \
target/debug/tinsley-server
```

Then use `tinsley-tools account register ...` and
`tinsley-tools account auth-smoke ...` against the gate port. Clean up the
disposable account/service clients through the CLI/API or the isolated dev
database tooling afterwards.

## 6. Limitations and security notes

- **Unauthenticated transport**: neither the gate TCP protocol nor the account
  HTTP API provides TLS/transport encryption beyond the gate's existing
  handshake; both are intended for loopback/isolated development only. Do not
  expose the account API or database outside the isolated host.
- **Stock client password handling**: the unmodified stock client caches or
  logs login credentials in its own settings/logs depending on its build; the
  server-side work here cannot prevent that. Use disposable dev credentials
  only.
- **No password-change client UI**: the store tracks `must_change` and
  supports operator credential reset + enrollment ticket redemption, but there
  is no client-side password-change flow or UI enforcement yet. Result codes
  for forced password change are unresolved (generic 1805 refusal).
- **Gameplay still file-backed**: only account authentication, session
  leases/ownership and the account HTTP API use PostgreSQL in G2. Progress,
  inventory, mail, etc. remain file-backed; this is an explicitly gated
  isolated G2 account foundation until G3, not a production or public cutover.
- **Unresolved result-code mapping**: all database-mode login refusals reuse
  the generic non-zero 1805 value; distinct codes for invalid credentials,
  inactive account or second-login rejection are not verified.
- **No public exposure / no production deployment**: the dev database uses
  loopback-only PostgreSQL (`sslmode=disable` for local dev only), portable
  local configuration and no service registration.
- **Single active lease per account**: takeover invalidates the previous
  session immediately; reject refuses the second login. Both rely on the
  client reconnecting and authenticating through `CS_Account_Login`.
- **Lockout**: failed-password throttling is the store's per-account
  `failed_attempts`/`locked_until` backoff (5 free attempts); there is no
  additional per-IP/connection rate limiter in the gateway or account API.
- **Startup cleanup threshold**: stale leases/instances are cleaned on startup
  after `max(3 * lease_secs, 600s)`; expired leases are still rejected by
  `verify_session` immediately.

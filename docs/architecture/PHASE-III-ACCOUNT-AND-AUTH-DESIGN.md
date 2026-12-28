# Phase III account and authentication design

Status: Phase III-A planning deliverable. No implementation, credential migration, account
creation or service change is authorized by this document.

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`, accepted source tree
`0771f1d1cb78bc445339fc9c91ebaea271e1e058`. Historical mapping: accepted `8a7bf93` ->
`cb86fa49b35c161b0aa53820e2fb37bc5e1a9cf4`; closure `94cfa45` ->
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`; docs `b038605` ->
`1e0cbcbbb1aa1f57ced9f7f15891603c14dbb10f`.

Labels: `[Verified]` read from baseline code/docs/client Lua; `[Proposal]` recommended design,
not implemented/accepted; `[Assumption]` planning condition; `[Unresolved]` fact or owner
decision needing confirmation.

## 1. Executive answer

- `[Verified]` The stock client has two login modes selected by `IsAuth` in the client
  configuration. With auth disabled it shows account/password fields and sends
  `CS_Account_Login` (10001) with `userid` field 1 and `passwd` field 2
  (`docs/PROTOCOL.md:18-20`; client Lua `s_Login_Login_SystemV1.lua:477-543`). The project
  already patches `IsAuth=False` and generates `enableAuth: false`
  (`crates/tinsley-tools/src/main.rs:440-443,692-697`; `docs/EXPERIMENT-HYBRID.md:29-30`).
- `[Verified]` The current server reads only field 1 as the account string and ignores field 2
  completely (`crates/tinsley-server/src/gateway.rs:5864-5867`). Any non-empty username is
  accepted as an account; any password is accepted. Today's login authenticates nobody.
- **Launcher question:** `[Verified]` server-side password verification needs **no launcher
  integration**: the stock password dialog already sends field 2. `[Proposal]` Alpha uses
  Argon2id-verified passwords on the stock client. A launcher or patched client is needed only
  for a strong authenticated channel: the gate handshake is ephemeral unauthenticated X25519
  (`docs/PROTOCOL.md:53-66`; `handshake.rs:141-178`), and the stock client stores the password
  in plaintext local settings and logs it (`MainModule_LoginV1.lua:11-12,105-107`;
  `s_Login_Login_SystemV1.lua:478-486`). Closing those limits needs an authenticated transport
  and/or launcher-issued short-lived token later.
- `[Verified]` Login success/failure is driven by the numeric `SC_Account_Login` result; unknown
  codes render `errorcode not find : N` (`MainModule_LoginV1.lua:69-103`). The exact result code
  for bad credentials/suspended/already-active is `[Unresolved]` and needs a real-client
  experiment.
- `[Verified]` Transport reconnect in the Lua reconnect flow sends `CS_Account_Info_Query_Req`
  (10029), not `CS_Account_Login` (`SMC_Common_Reconnect.lua:10-18`,
  `s_CSM_R_Reconnect.lua:47-63`). The server has no 10029 handler (generic empty reply,
  `gateway.rs:8787-8792`). A reconnected socket is not authenticated; whether native code
  replays 10001 is `[Unresolved]`.

## 2. Verified client and server baseline

### 2.1 Login modes and available credentials

| Mode | What client sends | Can private server verify it? |
|---|---|---|
| `IsAuth=False` | Field 1 username and field 2 password typed by player, plus client/device metadata (`s_Login_Login_SystemV1.lua:511-543`) | Yes, if server stores and verifies a credential for that account. Field is already on the wire and ignored today. |
| `IsAuth=True` | Platform `channel_token` (field 8), `hei_token` (field 9), `channel_uid` (field 10); empty username/password | No. Tokens are minted by external platform service; official gate refuses probes without a valid token (result 1805, `docs/EXPERIMENT-HYBRID.md:28`). Private server must not depend on that service. |
| Reconnect | 10029 with empty body in Lua reconnect path; no 10001 | No credential or account binding. Server has no 10029 handler. |

`[Verified]` The client exposes no registration, password change, logout, recovery or MFA
RPC; the login dialog only reads account/password and connects (`c_UMG_UserLogin_login.lua:326-384`).
Blueprint reports account creation/password reset/kick/ban/unban as unavailable
(`docs/blueprint/SECURITY-MODEL.md:34-35`; `API-CONTRACT.md:156`).

### 2.2 Current server path and hazards

- `[Verified]` On `CS_Account_Login`, server sets `account` from field 1, registers mail push,
  loads `progress_<account>.json` (or treats as fresh), loads roster/team/progression/
  achievements, runs login repair, computes `role_id = role_id_for(account)` and replies
  (`gateway.rs:5864-5961,6355-6364`).
- `[Verified]` If `Progress::load_for` returns `None`, login calls
  `welcome_mail::ensure_entitlement_for_new_account` (`gateway.rs:5904-5923`). Parse failure
  also returns `None` (`progress.rs:64-67`), so corrupt save is indistinguishable from a new
  account at that boundary.
- `[Verified]` No account string validation: empty username maps to shared legacy
  `progress.json`/`prog_.json` (`progress.rs:55-62`; `progression.rs:1332-1339`); raw names
  reach some file writers; filtered names reach others (`PHASE-III-HANDOVER.md:345-357`).
  Blueprint `is_safe_account` allows 1 to 96 chars `[A-Za-z0-9_-]`
  (`tinsley-blueprint/src/util.rs:52-57`). Whether the stock client UI can emit unsafe names
  is `[Unresolved]`.
- `[Verified]` `role_id_for` is an FNV-1a hash of raw account string mapped to
  `1_000_000_000..4_000_000_000`; it is recomputed every login and stored `Progress.role_id`
  is not read back (`gateway.rs:157-166,6355-6363`; `progress.rs:25`). Renaming or raw-string
  changes would change the client role id unless stored/migrated.
- `[Verified]` Every connection is an independent `session` task with local state; two
  connections for one account are allowed, no per-account lock, lease, revision or rejection
  (`gateway.rs:3875-3889,3915-3962`; handover 5.3). Last writer wins. `SessionRegistry` is
  only a Blueprint status mirror, not ownership (`gateway.rs:2745-2933,8862-8866`).
- `[Verified]` Welcome Mail entitlement is created at login when no progress file exists,
  keyed by raw account string in global ledger `welcome_deliveries.json`, with immutable
  snapshot (`welcome_mail.rs:271-354`; ADR-013). Ledger loads empty if corrupt/wrong schema
  (`welcome_mail.rs:235-249`), which could duplicate Welcome Mail for all accounts.
- `[Verified]` Recorder/MITM logs decrypted app bodies (`mitm.rs:316-331,586-587,629-630`).
  Once real passwords travel in field 2, captures/logs would contain them unless redacted
  before writing. `[Proposal]` redact/drop field 2 of cmd 10001 in `mitm.rs` before any
  deployment that accepts passwords; test capture bytes contain no password.

## 3. Threat model and boundaries

`[Proposal]` Protect against:

- Account takeover by knowing/guessing a username.
- Path traversal or cross-account collision through file keys (closed by canonical IDs and
  DB tables; legacy files still need normalization/quarantine).
- Concurrent-session lost updates and stale-session reward duplication (closed by lease and
  revision fences).
- Credential disclosure through logs/captures, database read-only dump, or client local
  cache. Password hashing protects server storage; local client cache/logging is outside
  server control.
- Privilege escalation between player sessions, Blueprint admin sessions and service
  consumers. Three separate identity domains and token formats.
- Public exposure without transport authentication. Stock handshake has no server certificate
  or pinned key; an active on-path attacker can MITM. Alpha must not claim transport security;
  Public deployment requires TLS/pinned transport or launcher token before exposure.

Residual limitations `[Verified]`: stock client password cache/log; active MITM on bare
handshake; no client registration/recovery UI; no second-factor support. `[Proposal]` Warn
players not to reuse important passwords; use invite-only/operator-created accounts for Alpha;
keep Blueprint loopback-only and database private.

## 4. Identity and username model

`[Proposal]` (not implemented):

- **Immutable internal `account_id`**: UUIDv7 (128-bit time-ordered random) stored as
  PostgreSQL `uuid`, generated once at account creation. Never derived from username, email,
  platform id, Discord id, invite code or game data; never reused after tombstone; never
  changes. Used as foreign key for credentials, sessions, entitlements, mail, characters,
  audit and future launcher/directory references. `bigint` identity is the alternative
  `[Unresolved]`; this design recommends UUIDv7.
- **Login handle**: separate normalized username, unique per server under normal form;
  display form preserves operator/player capitalization. `SC_Account_Login` field 8 (`userid`)
  may return the opaque account id while field 1 remains login handle; whether returning a
  non-username value breaks any client feature is `[Unresolved]` and must be verified with a
  real client. Keep echo-username fallback until verified.
- **Stored `role_id`**: assign once (preserve `role_id_for(legacy_key)` for existing accounts
  so client sees no change); never recompute from typed username.
- **External identities**: separate `account_identities` table recording creator/provenance
  (Discord id, website user id, invite issuer). Not a password credential; login never
  depends on external service availability.
- **Username normal form**: Unicode NFKC, trim leading/trailing whitespace, Unicode case-fold,
  require ASCII `^[a-z0-9][a-z0-9._-]{2,31}$`; letters/digits/`_`/`-`/`.` only, no leading or
  trailing dot, no consecutive dots, no path separators/control chars/reserved device names;
  length 3 to 32 code points. Reject names mapping to legacy-reserved file keys or empty
  sanitizer output. `username_norm` unique index; `username_display` stored separately;
  login compares normal form only. Keep `username_history` for renames, audited and
  hold-period controlled. Reserve `admin`, `administrator`, `gm`, `mod`, `moderator`,
  `official`, `support`, `server`, `system` prefixes/names for display clarity (not security).
- Characters keep their own role names (`role_name`, `second_role_name`); usernames must not
  be used as character names or vice versa.

## 5. Credential storage and verification

`[Proposal]`:

- Credential record: `account_id`, algorithm `argon2id`, PHC string containing parameters/
  salt/hash, optional `pepper_id`, `must_change`, failed-attempt counter, lockout timestamp,
  created/updated.
- Parameters: Argon2id v0x13, memory 64 MiB (65,536 KiB), iterations 3, parallelism 1,
  16-byte random salt, 32-byte output. Store parameters per PHC so they can be raised later
  with rehash-on-successful-login. Verify in `tokio::task::spawn_blocking` so login hashing
  never stalls heartbeats. Blueprint already uses Rust `argon2` (`tinsley-blueprint/src/auth.rs:100-116`);
  reuse dependency family, not Blueprint's default params blindly.
- Optional server-side pepper: `HMAC-SHA-256(pepper_key, password_bytes)` as Argon2 input;
  key kept in environment/restricted secret file, versioned `pepper_id`; protects read-only
  DB exfiltration only, not server compromise. If Alpha rejects pepper, keep PHC params so
  later migration is possible.
- Constant-time PHC verify; unknown username verifies a fixed dummy hash with same parameters;
  generic failure response/log wording/timing must not reveal account existence.
- Input handling: read field 2 raw bytes; cap at 128 bytes (or 1024 absolute max before hash);
  never log, format, trace or include password in error; zeroize buffer after verify.
- Password policy at registration/reset: minimum 10 characters, maximum server cap, allow
  passphrases, no composition rules, reject username/common passwords; document client cache
  caveat. Blueprint/admin passwords stay separate Argon2 credentials and admin identity space.
- Rate limiting: persist per-account failure counters with exponential backoff (proposal: 5
  free attempts, then 1s doubling to 60s cap, reset on success or 15 min idle); per-source
  address limit at gateway/edge. TCP peer is trusted source; client-sent device fields never
  trusted. Behind recorder/relay, apply limit at relay or trusted proxy header.
- Recorder redaction mandatory before password-enabled deployment; existing post-change
  captures treated as credentials; test raw capture file contains no password bytes.

## 6. Account lifecycle, registration policy and API

### 6.1 Lifecycle

`[Proposal]` States on `game.accounts`: `invited` (ticket exists, no credential), `active`,
`suspended` (login refused, saves kept), `disabled` (permanent login refused, saves retained),
`deleted` (tombstone, no login, username reuse per policy, `account_id` never reused). Every
transition audited with actor, reason, time. Credential reset sets `must_change` optionally;
suspension/disable/deletion/reset revokes active session lease and closes old connection;
old connection fails next mutation via generation/revision fence.

### 6.2 Registration modes

`[Proposal]` Explicit server-local registration; never inferred from first login:

1. `invite_only` (Alpha default): operator or authorized consumer issues single-use,
   expiring invitation code bound to server; player/consumer presents code with username and
   password through account API.
2. `operator_only`: Blueprint/operator creates account and temporary credential for testers
   and migration.
3. `open` (off by default): self-registration via authorized consumer/public endpoint behind
   throttling and optional proof-of-work/captcha; only with explicit operator decision.

`CS_Account_Login` no longer creates accounts; unknown username/bad password returns generic
failure and logs a counter, never creates files/rows.

### 6.3 API surface

`[Proposal]` Server-owned account API on a local/admin listener, JSON, per-consumer bearer
tokens with scopes, audited, idempotency keys:

- `POST /account-api/v1/invites` (`accounts:invite`) issue invite code, expiry, max uses,
  optional note; return code once, store only keyed hash (>=128 bits randomness).
- `POST /account-api/v1/accounts` (`accounts:create`) `{username, password, invite_code?,
  display_name?}` creates account, credential, role id, initial rows and Welcome entitlement
  atomically; returns opaque `account_id`/public handle.
- `GET /account-api/v1/accounts/{account_id}` (`accounts:read`) status/username only, never
  hash material.
- `POST /account-api/v1/accounts/{account_id}/credential-reset` (`accounts:reset`) issue
  one-time reset ticket or temporary credential with `must_change`; revoke sessions.
- `POST /account-api/v1/accounts/{account_id}/status` (`accounts:moderate`) suspend/restore/
  disable/delete with typed confirmation and reason.
- `POST /account-api/v1/sessions/revoke` (`sessions:revoke`) disconnect active session.
- Rate limits/idempotency on create/reset; consumers Blueprint, website, Discord bot/invite
  flow each hold own scoped token. No consumer is required for login/gameplay after
  registration. Alpha with no website: operator uses Blueprint/CLI to issue invite or create
  account; player receives credentials out of band and types into stock dialog.

## 7. Login flow and session ownership

### 7.1 Proposed gateway login

1. Parse field 1 username bytes and field 2 password bytes without lossy conversion; reject
   empty/oversized/non-normalizable input with generic failure.
2. Normalize username, look up account by `username_norm`; if absent verify dummy hash and
   return generic failure.
3. Check account status/lockout; suspended/disabled/deleted return non-zero result per
   verified client code or generic failure per policy.
4. Verify Argon2id PHC off async runtime; on failure increment throttles; on success clear
   counters and rehash if parameters changed.
5. In one transaction lock account row, acquire session lease (takeover by default or reject
   per config), load typed state; missing save for a registered account is initialized by an
   explicit safe rule, never by creating an account; corrupt save fails closed/quarantines,
   never "fresh role".
6. Build reply result 0 with stored `role_id`; return opaque id in field 8 only after client
   verification; login push/mail sequence renders committed state.

### 7.2 Single active session, reconnect and takeover

`[Verified]` Two connections today both save; last writer wins. `[Proposal]` One lease per
account in `ops.account_sessions` (`account_id` PK, `session_id`, `instance_id`, `conn_id`,
`revision_seen`, `state`, expiry). Login transaction takes account lock, expires/revokes old
lease, inserts new lease. Default policy: takeover (new login wins) because old socket can
remain alive up to heartbeat timeout (~20s) and client reconnect window is 30s
(`docs/PROTOCOL.md:68-71`; `g_NetWorkBaseManager.lua:203-209`); old connection signalled and
closed; every mutating command verifies lease + `revision_seen` in the same transaction as
account lock, so old session cannot write stale state. Config can switch to reject-second-login
while lease fresh; client refusal code `[Unresolved]`.

Disconnect releases lease immediately (`gateway.rs:8862-8866` cleanup hook); startup clears
stale leases; lease expiry is cleanup, revision/lease check is correctness fence. Blueprint
online view joins `ops.account_sessions`/heartbeat, not `sessions.json`.

Reconnect: Lua reconnect sends 10029 and no credential; a fresh socket sending only 10029 is
not authenticated and must receive no account state; client falls back to login dialog. This
is a deliberate behavior change from official server and needs Alpha player notes. Native
layer replay behavior is `[Unresolved]`; do not implement resumption token until a real
client token path is confirmed; future token must be account-bound, single-use, short-lived.

## 8. Welcome Mail entitlement semantics

`[Verified]` Today entitlement is created at login when no progress file exists, keyed by raw
account in ledger (`welcome_mail.rs:288-354`), snapshotted immutable, claim-once in
`mail_<account>.json`; relog/restart do not duplicate; existing accounts excluded
(`welcome_mail.rs:271-283,293-295`; ADR-013).

`[Proposal]` Preserve every semantic; change key and trigger:

1. `game.welcome_deliveries` row keyed by `account_id`; partial unique index
   `(account_id) WHERE mode='automatic'`; keep `legacy_account_key` provenance; `mail_id`
   sequence starts 900000001.
2. Creation inside registration transaction that inserts account/credential/initial state;
   read active Welcome template revision and enabled flag in that transaction; if disabled/
   invalid, no entitlement is created and login does not retroactively create one.
3. Snapshot sender/subject/body/attachments/revision immutable; template edits never mutate
   delivered mail.
4. Claim-once in `game.account_mail` and ledger `claimed_at` updated together with reward
   grants in one transaction.
5. Username rename does not touch entitlement; deleting/recreating same username yields new
   `account_id` (policy decides fresh entitlement); tombstoned `account_id` never re-entitled.
6. Existing/imported accounts carry existing-account marker and never receive automatic
   Welcome Mail. Migration must import legacy ledger rows by `legacy_account_key` to imported
   `account_id` in the same step as account import, or every existing account is at risk of a
   second Welcome Mail. Missing/corrupt ledger blocks cutover; no empty-default fallback.

## 9. Migration path for existing username-based accounts

`[Proposal]` Seven steps, read-only source copies under the migration runbook:

1. **Inventory:** enumerate legacy account tokens across save families; classify conforming,
   non-conforming, unowned empty-token, alias collisions, shell accounts (mail-only/side-only),
   and Welcome ledger rows; hash every file; owner disposition for anomalies.
2. **Account import:** create `game.accounts` rows with new UUIDv7 `account_id`, normalized
   username only if conforming; assign stored `role_id = role_id_for(legacy_key)`; preserve
   legacy key in provenance; do not rename existing save files in the legacy directory.
3. **Ledger/entitlement import:** map `blueprint/welcome_deliveries.json` rows by legacy
   account key to imported `account_id`; mark every imported account existing-account; verify
   no automatic entitlement is created on first login; report unmatched rows as quarantine.
4. **Credential bootstrap:** existing usernames were never secrets. Do not set a default
   password. Alpha options: operator issues credential reset/invite ticket per account, or
   controlled claim-ticket flow bound to existing account; require password change; record
   audit; until then legacy file-mode remains available for the protected baseline. Decide
   owner policy for tester/protected accounts and whether an explicit migration window is
   allowed.
5. **Close implicit registration:** gateway login no longer creates accounts; unknown/bad
   password returns generic failure; Blueprint cannot create accounts directly and uses the
   account API/service credential.
6. **Cutover:** after schema/import/reconciliation and auth/session gates, switch a closed
   stage to database mode; smoke real client login/relog/mail/Welcome; verify all imported
   accounts map; keep protected `7779935` deployment untouched.
7. **Rollback/retention:** before first accepted database-mode write, revert mode flag and
   keep legacy files byte-identical; after first write, rollback requires pre-cutover backup
   or explicitly labelled reverse export; never dual-write authority.

Migration rules: no credentials in logs/captures; no default passwords; no automatic Welcome
for existing; preserve `role_id`; canonical username conflicts quarantined; operator/owner
must approve collision/disposition table.

## 10. Work packages, acceptance tests and unresolved items

### 10.1 Work packages (proposal; implementation after approval)

- **B-01 account schema/id/name rule** (`game.accounts`, credentials, identities) with golden
  normalization tests, collision round-trip through every file writer in file mode.
- **B-02 credential hashing/verification/throttling** Argon2id PHC tests, dummy hash timing,
  lockout, rehash, no secret in logs/captures; recorder redaction test.
- **B-03 registration/invite/service API** idempotency, scopes, single-use invites, atomic
  account+credential+Welcome transaction; Blueprint/website/Discord consumer tests.
- **B-04 gateway login** field 1/2 parsing, Argon2 off runtime, account status/result-code
  experiment, no implicit registration, corrupt save fail-closed.
- **B-05 session lease/takeover** concurrent login tests, superseded session cannot commit,
  disconnect cleanup, startup stale cleanup, reconnect 10029 gets no state.
- **B-06 migration bootstrap** all legacy accounts mapped with no duplicate/missing Welcome,
  operator ticket/reset flow, rollback rehearsal, protected accounts unchanged.
- **B-07 future boundaries** launcher token/authenticated transport ADR only, not
  implementation; Directory contract requires server-local accounts and optional discovery.

### 10.2 Acceptance tests

- Unknown username and wrong password both return same protocol failure and comparable timing;
  login never creates an account.
- Correct password logs in with stored `role_id`; disabled/suspended/deleted refused; reset/
  status change revokes active lease.
- Two concurrent logins follow selected policy; old session's next mutation fails and is
  closed; no stale overwrite or duplicate reward.
- Recorder capture of login contains no password bytes; app logs/audit contain no password or
  hash material.
- New account + Welcome entitlement + initial state commit all-or-none; template disabled
  produces no entitlement; retry/idempotency key creates one account/Welcome.
- Imported existing accounts get no automatic Welcome; relog/restart does not duplicate;
  rename does not re-entitle; claim once updates mail state and ledger atomically.
- Username normalization round-trips safely through all file-mode writers and DB keys;
  unsafe strings rejected/quarantined.

### 10.3 Unresolved items

- `[Unresolved]` Exact stock client result codes for bad password, unknown user, suspended,
  disabled, deleted, active-session rejection, and any maximum username/password length; needs
  real-client experiment before implementation.
- `[Unresolved]` Whether `SC_Account_Login` field 8 can safely return opaque `account_id`;
  fallback is echo username.
- `[Unresolved]` Whether native net layer replays 10001 on reconnect; Lua path sends 10029.
- `[Unresolved]` Account id UUIDv7 vs bigint; takeover vs reject-second-login default; legacy
  credential migration policy (operator reset vs claim tickets); whether existing username
  characters are constrained by client UI.
- `[Unresolved]` Blueprint service actor/role assertion trust boundary; where admin command
  audit is authoritative.
- `[Assumption]` Argon2id 64 MiB/3 iterations meets host login latency with off-runtime
  verification; measure on Alpha hardware and tune parameters if needed.

### 10.4 Source index

- Client behavior reference: `recon/scripts_src/s_Login_Login_SystemV1.lua`,
  `c_UMG_UserLogin_login.lua`, `MainModule_LoginV1.lua`, `SMC_Common_Reconnect.lua`,
  `s_CSM_R_Reconnect.lua`, `g_NetWorkBaseManager.lua`, `ProtoMsgId.lua` (read-only local
  reference; not copied into repo).
- Protocol/docs: `docs/PROTOCOL.md`, `docs/EXPERIMENT-HYBRID.md`,
  `docs/architecture/PHASE-III-HANDOVER.md`, `docs/architecture/ARCHITECTURE-DECISIONS.md`
  (ADR-001, ADR-007, ADR-013, ADR-014), `docs/blueprint/SECURITY-MODEL.md`,
  `docs/blueprint/FINAL-REAL-CLIENT-CORRECTIONS.md`.
- Server: `crates/tinsley-server/src/gateway.rs`, `handshake.rs`, `proto.rs`, `progress.rs`,
  `progression.rs`, `welcome_mail.rs`, `mitm.rs`, `http_dir.rs`, `config.rs`, `main.rs`.
- Tools/tests: `crates/tinsley-tools/src/main.rs`, `crates/tinsley-blueprint/src/auth.rs`,
  `crates/tinsley-blueprint/src/util.rs`, `tools/capture/acceptance_env.py`.

# Blueprint security model

This document records the security properties implemented in `crates/tinsley-blueprint`
and the server-side integration points. It describes actual behavior, not aspirations.

## Authentication and sessions

- Accounts are stored in `<bp_dir>/admins.json` with per-account random salt and a password
  hash (no plaintext passwords). Password minimum length is 8.
- Roles: `owner`, `admin`, `gm`, `readonly`. Endpoint handlers call `AuthUser::require_*`
  helpers so authorization is enforced server-side, independent of UI hiding.
- Login creates a random session token stored in the session map; the browser receives an
  `HttpOnly` cookie with `SameSite=Strict` and path scope. Cookie `Secure` is not forced
  because Blueprint is designed for loopback HTTP; terminate TLS in front if exposed.
- All state-changing requests require the `X-CSRF-Token` header matching the session's
  random CSRF token. Missing or mismatched tokens are rejected before handlers run.
- Login attempts are rate-limited per client key. Failed and successful logins are audited.
- Usernames are restricted to `[A-Za-z0-9_-]{1,64}`. Demoting, deleting or changing the last
  owner is rejected with HTTP 409.
- First-run bootstrap: `TINSLEY_BLUEPRINT_OWNER_PASSWORD` if present, otherwise a random
  24-character password written to `<bp_dir>/bootstrap-owner-password.txt`. The operator
  must change it and remove the bootstrap file.

Authorization matrix (summary, as enforced by `AuthUser::require_*` in handlers):

| Capability | Minimum role |
|---|---|
| Overview, catalog, players read, quest inspect, archive list/inspect/verify, monitoring read, foundry read, metadata/capabilities/builds | `readonly` (any authenticated role) |
| Sparrow Post options/preview/send/history, Welcome Mail state/draft/activate/disable/enable/test | `gm` (`owner`, `admin`, `gm`) |
| Audit log (`GET /api/audit`), reward policy edit/reset, economy profile create/update/activate/deactivate, admins list/create/update/delete, archive create/clone/restore | `owner` or `admin` (least privilege; `gm` and `readonly` are denied) |
| Developer Mode toggle (`POST /api/auth/developer-mode`), services start/stop/restart | `owner` or `admin` (services mutations also require Developer Mode enabled) |
| Dev item/wallet edits | `owner` or `admin` (and Developer Mode enabled) |

Unavailable moderation capabilities (account creation, password reset, kick, ban, unban)
are reported in `/api/capabilities` with `status: "unavailable"` and have no routes.

## CSRF, headers, static serving

- `X-CSRF-Token` is required for all non-GET route handlers after authentication.
- All JSON responses are `Cache-Control: no-store`; API error bodies have the uniform shape
  `{"error":{"code","message"}}`.
- Static SPA responses include `Content-Security-Policy` (`default-src 'self'`,
  `script-src 'self'`, `style-src 'self' 'unsafe-inline'`, `img-src 'self' data:`,
  `connect-src 'self'`, `frame-ancestors 'none'`, `base-uri 'self'`, `form-action 'self'`),
  `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`,
  `Referrer-Policy: no-referrer`, and `Permissions-Policy` restrictions.
- SPA fallback serves `index.html` only for non-`/api` routes. Unknown `/api/*` paths
  return JSON 404.
- The frontend uses no external runtime resources; icons are inline SVG and catalog images
  are limited to same-origin `/api/catalog/assets/...` or `data:image/` URLs.

## Safe administrative mutations

- **Owner/admin destructive state operations are offline-gated.** Developer Mode item/wallet
  edits, archive clone/restore/create, which rewrite account saves, require the game
  gateway and recorder gateway to be stopped. The backend verifies this itself with a
  loopback TCP port probe before any checkpoint directory/artifact is created (create
  now runs the same gate as clone/restore), not only the UI.
- **Checkpoint cross-process lock:** Blueprint archive create/clone/restore and
  `tools/capture/checkpoint_manager.py` create/clone/restore/delete take a shared
  advisory lock directory `data/checkpoints/.checkpoint.lock/` (atomic directory
  creation plus `owner.json` with pid, host, acquired_ms, token, tool). Contention
  fails closed (HTTP 409 `checkpoint lock busy` in Blueprint, non-zero `SystemExit` in
  Python) with no artifacts instead of interleaving checkpoint/target writes. Stale
  locks from a dead same-host PID, unreadable metadata older than 60 s, or locks older
  than 12 h are reclaimed atomically; live same-host owners are respected. The lock is
  advisory: it does not block active game-server/recorder writes or flushes, so the
  offline gate and manual service quiescence remain mandatory. Full guarantees,
  non-guarantees and manual recovery (pre-restore checkpoint / `_rollback`) are in
  `docs/operations/CHECKPOINT-SAFETY.md`.
- **Auto-checkpoint:** destructive state operations create a checkpoint under
  `data/checkpoints/blueprint-auto-*/` before writing, and audit the action.
- **Atomic writes:** Blueprint state JSON files are written to a temp file in the same
  directory and atomically renamed; the previous file is preserved as a `.bak` copy.
  This is per-file atomic replacement, not a multi-file ACID transaction; the server's
  existing commit/journal mechanisms remain the authority for gameplay saves.
- **Typed confirmations:** privileged operations require explicit tokens
  (`EDIT PLAYER`, `SEND`, `APPLY POLICY`, `RESET POLICY`, `ACTIVATE PROFILE`, `CLONE`,
  `RESTORE`, `START`/`STOP`/`RESTART`). Rejected requests do not mutate state.
- **Archive restore** always snapshots current state before overwriting and verifies
  checkpoint manifest/SHA-256 hashes, SHA256SUMS (when present), complete file coverage and
  JSON validity before restore; failures roll back partial target writes. Protected
  checkpoints/accounts use the unified naming+manifest rule (`pre_blueprint`, `tester5`,
  `protected`, `tester1..tester4` tokens, or manifest `protected: true`; manifest
  `protected: false` cannot clear name protection). Clone targets are validated account
  names without path separators; pending finalize journals refuse create/clone/restore.
- **Checkpoint selectors** are exact per known save family and exclude hidden, temp
  (`.json.tmp`/`.tmp`) and `.pre_*` files; only `.json`/`.json.bak` are captured.
- **Developer Mode** is a per-admin persisted flag, off by default, toggled through an
  authenticated, CSRF-protected, audited endpoint.

## Service control safeguards

- Service health probes only configured ports on loopback host defaults. Process and
  listening-port ownership are read natively through Win32 APIs (`GetExtendedTcpTable`,
  `Toolhelp32`, `OpenProcess`/`QueryFullProcessImageNameW`); no PowerShell, netstat or
  taskkill subprocess is used. Start/stop/restart verifies the PID owns the exact
  configured executable path and, when Blueprint started it, the recorded creation time
  before terminating it. No arbitrary process killing or shell interpolation of
  user-supplied data exists.
- Status/telemetry collection uses native Win32 probes with a short cache; endpoint probes
  run concurrently with bounded timeouts (200 ms TCP, 450 ms HTTP `/server_info`).
  Remaining subprocesses (`git` build metadata, owned service children) use
  `CREATE_NO_WINDOW`; isolated children are terminated on graceful shutdown and service
  control is serialized with duplicate-start refusal.
- Service mutations require admin/owner role, Developer Mode, CSRF token and typed
  confirmation, are audited, and only apply to the supported controlled services
  (`game_gateway`, `recorder_gateway`); `game_directory`/`recorder_http` are observed
  endpoints. Blueprint remains accessible while supervised services are stopped.

## Secrets, paths, logs, and fail-closed state

- Log tails and diagnostic exports redact likely secret values (password/passwd/pwd/token/auth/secret keys)
  before returning; audit entries exclude secrets and password material, and audit detail redaction
  covers `passwd`, `password`, `token`, `auth`, `authorization`/`Bearer`, CSRF/cookie/session and
  internal-token patterns. `GET /api/audit` requires `owner` or `admin` (least privilege).
- Shared Blueprint files read or written by the game server resolve from one canonical directory,
  `<data_dir>/blueprint` (`mail.json`, `mail_deliveries.json`, `welcome_mail.json`,
  `welcome_deliveries.json`, `welcome_test_history.json`, `reward_policy.json`,
  `economy_profiles.json`, `economy_active.json`, `sessions.json`, and shared enrichment/metadata/assets).
  Blueprint private state (`admins.json`, `audit.jsonl`, `backups/`, `service_lifecycle.json`, logs)
  stays under `bp_dir`. At startup `bp_dir` defaults to `<data_dir>/blueprint`; an explicit
  `TINSLEY_BLUEPRINT_DATA_DIR` pointing elsewhere is rejected so shared and private paths cannot diverge.
- Blueprint-mutated shared/admin state fails closed: missing files retain first-run bootstrap defaults,
  but present files with invalid JSON, unsupported schema, or structurally corrupt target saves are
  rejected without overwriting or re-bootstrapping them. This covers welcome template/ledger/history,
  reward policy, economy profiles/active file, mail delivery history, `admins.json`, and Developer Mode
  player-save edits.
- The API does not return absolute local filesystem paths in overview/catalog responses;
  dataset/catalog sources are reported as relative labels (`data`, `data/progression.json`,
  etc.). Foundry/archive views report checkpoint names and repository-relative artifacts.
- Backend logs never print passwords, session tokens, CSRF tokens, or policy file content.
  The bootstrap password file is runtime state under `data/` (gitignored).
- Exports and diagnostic bundles are generated on demand; nothing is uploaded externally.

## Known constraints

- Blueprint binds loopback by default and uses HTTP. Exposing it to a network requires a
  TLS reverse proxy and enabling `Secure` cookies; this build does not implement TLS.
- The session map is in-process; restarting Blueprint logs administrators out.
- File-store auditing is append-only JSONL with no tamper-evidence chain.
- Checkpoint restore/clone is per-file atomic with a pre-restore checkpoint or
  `_rollback` backup and best-effort rollback, not crash-atomic across multiple files:
  a hard kill/power loss mid-write can leave a mixed target state, rollback itself can
  fail, and an active game server write/flush is only excluded by the offline port gate
  and manual quiescence. Interruption signatures, guarantees and manual recovery are in
  `docs/operations/CHECKPOINT-SAFETY.md`.
- Server persistence outside the core commit path remains as audited in
  `docs/architecture/PHASE-II-AUDIT.md`; Blueprint does not claim multi-file ACID
  transactions across game save files.
- Capability gaps are explicit: no account creation/password reset/kick/ban/unban routes,
  no build deployment/rollback automation, no economy scheduler.
- Mail state (`mail_<account>.json`) is serialized by the server's process-wide
  `mail_state_lock()` across list, read, claim, delete, delete-all-read, claim-all, and live
  push building. An already-claimed repeat claim returns idempotent success result `0`
  with no reward frames; duplicate grant protection stays in `claim_mail_items`, which
  never processes an id already in `MailState.claimed`. This is a protocol compatibility
  choice required by the stock client's error mapping, not cosmetic suppression.
- Isolation boundary: the Phase II acceptance environment used isolated loopback ports,
  independent read-only data copies, and disposable accounts. Blueprint was not deployed
  against the live protected server in Phase II.

## Phase II closure security notes

- Final acceptance evidence contains account state, capture logs, client logs, and
  runtime bootstrap files and must stay local and gitignored. It is preserved under the
  gitignored durable path documented in `FINAL-ACCEPTANCE-RECORD.md`; no credentials are
  reproduced in tracked documentation.
- Git history still contains 22 earlier local `.webp` screenshots between `2d4320a` and
  `04a837b`. This remains an owner decision before any public distribution or history
  rewrite; Phase II closure did not rewrite history.
- The protected rollback baseline remains tag `pre-blueprint-verified-7779935` and the
  verified server binary `7779935`; Phase II code was tested on isolated stages only.


## Final acceptance corrections — security notes

- Canonical catalog endpoints and raw record inspection are authenticated read-only; no player-save writes occur during metadata enrichment.
- Mail and Welcome Mail treat all frontend IDs, entity/rarity/level selections and quantities as untrusted: preview, send and test delivery independently resolve the exact variant, reject unresolved/non-grantable records, enforce quantity/hold limits, lock character acquisition quantity to 1 and refuse all-recipient duplicate character ownership. Send/test re-run validation without trusting prior preview.
- Welcome Mail state changes require GM-or-higher and exact typed confirmations (`ACTIVATE WELCOME MAIL`, `DISABLE WELCOME MAIL`, `ENABLE WELCOME MAIL`, `SEND TEST WELCOME MAIL`); every change is audit-logged as `mail.welcome_*`.
- Welcome Mail template lives under `<data_dir>/blueprint/welcome_mail.json`; the server-owned entitlement ledger is `<data_dir>/blueprint/welcome_deliveries.json`; Blueprint's test-delivery history is `<data_dir>/blueprint/welcome_test_history.json`. Delivery snapshots are immutable, once per account, and never auto-granted to existing save-bearing accounts.
- File persistence is atomic per file, not a multi-file database transaction. Phase III must wrap registration+entitlement, delivery+mailbox and claim+grant progression in shared transactions. See FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md §12 and §17.
- Service lifecycle intent is persisted in `bp/service_lifecycle.json`; a missing listener alone is never classified as an intentional stop or a failure.
- Build provenance is embedded at compile time by `crates/tinsley-blueprint/build.rs`; runtime repository HEAD is exposed only as comparison data.
- Git hygiene audit: current HEAD tracks no saves, credentials, recordings, captures or screenshots. Earlier `.webp` screenshots remain recoverable from history (commits between 2d4320a and 04a837b) and must be handled before public distribution; no history rewrite was performed.

# Phase III G4 — Blueprint database-mode compatibility matrix

Status: **G4 compatibility implementation (isolated development only)**.
This document audits every Blueprint `api_*.rs` endpoint group, every frontend
view, and the accepted Phase II feature set against Blueprint database mode
(`TINSLEY_BLUEPRINT_DB_MODE=1`, role `tinsley_blueprint`, schema 7 =
migrations `0001`–`0007`). It is the
feature-by-feature G4 companion to `docs/operations/BLUEPRINT-DATABASE-MODE.md`.

Status vocabulary:

- **full** — accepted file-mode behavior is preserved in database mode using
  least-privilege reads / admin tables / the server account API.
- **partial** — core behavior works in database mode but a documented limitation
  or read model is missing; UI/capabilities state the limitation honestly.
- **unavailable** — fails closed with HTTP `503` (`DB_MODE_UNAVAILABLE`) in
  database mode and is clearly represented in the UI.
- **legacy-backed** — intentionally stays local/static file-backed in database
  mode (auth state, authored datasets, diagnostics, process control); no shared
  game-state JSON is written.

## 1. Endpoint compatibility matrix

| Feature (endpoint group) | File mode | DB mode status | Authorization | Persistence | Tests | Required work |
|---|---|---|---|---|---|---|
| Auth status/login/me/logout/password/developer-mode (`api_auth`) | full | **legacy-backed** | Cookie session, CSRF on mutations, `require_admin`/`require_dev` unchanged | Local `admins.json`, `audit.jsonl` under `bp_dir` (unchanged) | `auth_security.rs`, `database_mode.rs` file-mode regression | None for G4; DB `admin.admins` tables intentionally unused by Blueprint in G3/G4 |
| Blueprint admins CRUD (`api_auth`: `/api/admins*`) | full | **legacy-backed** | Owner/admin; owner protection rules unchanged | Local `admins.json` | `auth_security.rs` | None |
| Brand status/login art (`api_brand`) | full | **legacy-backed** | Public allowlisted artwork only | Local private asset files | `refinements_api.rs` | None |
| Capabilities (`GET /api/capabilities`) | full | **full** | Any authenticated user | Mode-aware response; no writes | `ops_api.rs`, `database_mode.rs` | None; in DB mode `players`/`gameplay_read_models`/`quest_inspector` report `implemented`, `account_snapshots`/`sparrow_post_mail`/`archive_checkpoints` report `partial` |
| Metadata summary (`GET /api/metadata`) | full | **legacy-backed** | Any authenticated user | Local `data/` authored metadata | `semantic_metadata.rs` | None |
| Overview (`GET /api/overview`) | full | **full** | Any authenticated user | DB mode reads `game.v_account_summary` counts/classes and `ops.v_online_sessions` online count; adds `database_mode`/`database` source block; never reads local saves | `ops_api.rs`, `database_mode.rs` (`db_g4...`) | None; local telemetry/service/dataset fields remain local by design |
| Build information (`GET /api/builds`) | full | **legacy-backed** | Any authenticated | Local binary scan + embedded build metadata | `ops_api.rs` | None |
| Audit (`GET /api/audit`) | full | **full** (merged read model) | Owner/admin | G4 DB mode merges `admin.audit_log` (durable) with local `audit.jsonl`; filters actor/action/q/limit; near-duplicate mirrored rows deduped; detail values redacted; labels `source` | `corrections_api.rs`, `ops_api.rs`, `database_mode.rs` (`db_g4...`) | Optional: mirror local Blueprint admin-auth audit into `admin.audit_log` if a single DB-only trail is ever required |
| Database health (`GET /api/database/health`) | 503 unavailable | **full** | Any authenticated user | Read-only probes: `store.health()`, schema version, role, pool, `has_table_privilege` over required/recommended relations, game/access write-privilege assertion, `read_grants` check and `missing_grants`; all 15 required read views granted by migration `0006`; never returns URLs/tokens | `database_mode.rs` file-mode 503 + real-PG health assertions | None; if a read view disappears health degrades and reports it |
| Players list (`GET /api/players`) | full | **full** (read-only views) | Any authenticated | DB mode reads `game.v_account_summary`, `ops.v_online_sessions` and `game.v_player_*` read views (progress, team, roster, quest states/completions) for level/map/current task/roster/quest counts; no local save read; developer edits remain fail-closed | `data_api.rs`, `refinements_api.rs`, `database_mode.rs` | None (world-level placeholder stays 0; mutations server-owned) |
| Player dossier (`GET /api/players/{account}`) | full | **full** (read-only views; snapshot metadata only) | Any authenticated | DB mode: identity/status/sessions/admin audit, mail dossier (`game.v_mail_claims`, `game.welcome_deliveries` readable columns, `admin.mail_messages/recipients`), read-only gameplay (`characters`, `roster`, `wallet`, `wallet_legacy`, `inventory`, `unique_items`, `quests`, `team` from `game.v_player_*`), snapshot metadata (`game.v_account_snapshots`, payload excluded) and `gameplay` (`available:true`, `read_only:true`) / `account_snapshots` (`metadata_only:true`) blocks; `files: []`; never reads local saves | `data_api.rs`, `database_mode.rs` (`db_read_models...`, `db_g4...`) | Mutations (gameplay, snapshot create/restore) require server admin command API, out of Blueprint scope |
| Developer player edits (`POST /api/players/{account}/dev/items`, `/dev/wallet`) | full | **unavailable** (`503 DB_MODE_UNAVAILABLE`) | Owner/admin + Developer Mode | Writes local saves in file mode only; DB mode writes nothing | `data_api.rs`, `database_mode.rs` fail-closed | Server-owned gameplay admin command API; Blueprint proxy only, never direct `game` writes |
| Account list/detail (`GET /api/accounts`, `/api/accounts/{id}`) | 503 unavailable | **full** | Any authenticated read | `game.v_account_summary`, `ops.v_online_sessions`, `admin.audit_log`; search/status filter; bounded pagination | `database_mode.rs` | None; invite history and registration policy are separate read endpoints below |
| Account status mutations (`POST /api/accounts/{id}/status`) | 503 unavailable | **full** when account API configured; **unavailable** otherwise (fail closed 503) | Owner/admin; typed confirm must echo account UUID | Proxied to loopback server account API (`POST /account-api/v1/accounts/{id}/status`); Blueprint never writes `game.accounts`; local audit + server audit | `database_mode.rs` (mock API + fail-closed) | None; account creation proxy remains a documented gap |
| Session revoke (`POST /api/accounts/{id}/sessions/revoke`) | 503 unavailable | **full** when configured; fail closed otherwise | Owner/admin; confirm `REVOKE SESSIONS` | Proxied to server account API; never writes `ops.account_sessions` | `database_mode.rs` | None |
| Credential reset (`POST /api/accounts/{id}/credential-reset`) | 503 unavailable | **full** when configured; fail closed otherwise | Owner/admin; confirm `RESET CREDENTIAL`; one-time `tenr_` ticket returned once, never logged/audited | Proxied to server account API | `database_mode.rs` | None |
| Invite create (`POST /api/accounts/invites`) | 503 unavailable | **full** when configured; fail closed otherwise | Owner/admin; confirm `CREATE INVITE CODE`; one-time `tinv_` code returned once | Proxied to server account API | `database_mode.rs` | None; account create proxy optional |
| Invite history & registration policy (`GET /api/accounts/invites`, `/api/accounts/registration-policy`) | 503 unavailable | **full** (read-only) | Any authenticated read | `access.v_invite_codes` (metadata only; `code_hash` never exposed) and `access.v_registration_settings` from migration `0006`; no writes (server-owned policy/invites) | `database_mode.rs` (`db_g4...`), `schema_roles.rs` | None |
| Catalog/entities (`api_catalog`, `api_entities`) | full | **legacy-backed** | Any authenticated; set resolution validation | Authored local datasets/assets; no game-state JSON writes | `data_api.rs`, `selector_and_sets.rs`, `refinements_api.rs` | None |
| Sparrow options (`GET /api/mail/options`) | full | **full** | Any authenticated read (Sparrow composer UI is GM/staff; preview/send/list require GM) | DB mode reads non-deleted `game.v_account_summary` display names + `all`; no local save discovery | `data_api.rs`, `database_mode.rs` (`db_g4...`) | None |
| Sparrow preview (`POST /api/mail/preview`) | full | **partial** | GM/staff | DB mode resolves recipients from DB, active protected items from `admin.reward_policy_*`, validates attachments; character-acquisition ownership is validated against `game.v_player_roster` (duplicate ownership refused, partial ownership warns, missing canonical id fails closed); no local save read | `mail_recipient_snapshot.rs`, `database_mode.rs` (`db_g4...`) | None for ownership; live delivery/claim gaps below |
| Sparrow send (`POST /api/mail/send`) | full | **partial** | GM/staff; confirm `SEND` | G4 DB mode writes `admin.mail_batches`, `admin.mail_messages`, `admin.mail_recipients` + `admin.audit_log` in one transaction; `expires_at = i64::MAX` sentinel for no expiry; roster-based duplicate-character refusal; no local `mail.json`/`mail_deliveries.json`; server reads rows at login/session and stamps `admin.mail_recipients.delivered_at` via the column-only `UPDATE (delivered_at)` grant from migration `0007` | `mail_recipient_snapshot.rs`, `data_api.rs`, `database_mode.rs` (`db_g4...`) | Live push to an already-online session and richer claim projection require server change; broadcast snapshot is materialized as recipient rows at dispatch time |
| Sparrow history (`GET /api/mail`) | full | **partial** | GM/staff | DB mode reads `admin.mail_batches/messages/recipients` + readable claim columns in `game.v_mail_claims`; returns same delivery/claim shape; local legacy files never read | `data_api.rs`, `mail_recipient_snapshot.rs`, `database_mode.rs` (`db_g4...`) | Mailbox read/delete claim timestamps for admin mail are server-owned/projected; richer live claim state needs server view/projection |
| Welcome config (`GET/PUT /api/mail/welcome*`, activate/disable/enable/test) | full | **full** (draft process-local) | GM/staff; exact confirm tokens; protected item validation | `admin.welcome_template_revisions` (immutable), `admin.welcome_active` pointer, `admin.mail_*` test rows; draft process-local; no local welcome JSON; auto delivery/claim server-owned | `database_mode.rs` (`db_welcome...`) | Optional persistent draft table (`admin.welcome_drafts`) if drafts must survive Blueprint restart |
| Reward policy (`GET/PUT /api/rewards/policy`, reset, preview) | full | **full** | Read: any; write/reset owner/admin + confirm tokens + reason | `admin.reward_policy_versions` (immutable) + `admin.reward_policy_active` + `admin.audit_log` in transaction; implicit default v1 not persisted; preview read-only | `data_api.rs`, `refinements_api.rs`, `database_mode.rs` (`db_reward...`) | None |
| Economy profiles (`GET/POST /api/economy/profiles`, PUT, activate/deactivate) | full | **full** (feature partial overall) | Read: any; mutations owner/admin + confirm on activate | `admin.economy_profiles` JSONB + `admin.economy_active`; unsupported fields reported honestly | `data_api.rs`, `database_mode.rs` (`db_reward...`) | Server-side application of only Vitality fields remains v1 scope |
| Quest inspector (`GET /api/quests/inspect`, `/export`) | full (capability `partial` in file mode) | **full** in DB mode (capability `quest_inspector` reports `implemented` in DB mode) | Any authenticated (read) | DB mode reads authored local task metadata plus player quest state from `game.v_player_quest_states`/`game.v_player_quest_completions`/`game.v_player_quest_accepted`/`game.v_player_progress` (migration `0006`); unknown account -> 404; local save files never read or written | `data_api.rs`, `database_mode.rs` (`db_g4...`, `db_g4_authorization...`) | None; authored task tables remain local/static by design |
| Monitoring (`api_monitor`) | full | **legacy-backed** | Any authenticated read; export | Local logs/metrics/history under `bp_dir`/`data_dir`; redaction unchanged | `ops_api.rs`, `refinements_api.rs` | None |
| Archive list/inspect/verify (`GET /api/archive/checkpoints*`, verify) | full | **legacy-backed** (read-only legacy local; capability `archive_checkpoints` is `partial`) | GM/staff read; verify GM/staff | DB mode still lists/inspects/verifies legacy local checkpoint directories and returns `database_mode`, `database_snapshots` (`available:true`, `status:"metadata_only"`, `read_only:true`, bounded `items` from `game.v_account_snapshots`, payload excluded; mutations server-owned); local legacy data only | `ops_api.rs`, `archive_safety.rs`, `database_mode.rs` (`db_g4...`) | Server-owned snapshot create/restore API for real DB snapshot mutations |
| Archive create/clone/restore (`POST /api/archive/checkpoints`, `/clone`, `/restore`) | full | **unavailable** (`503 DB_MODE_UNAVAILABLE`) | Owner/admin + Developer Mode/confirm/gateway gates | DB mode writes nothing locally; no `game.account_snapshots` write grant | `archive_safety.rs`, `database_mode.rs` fail-closed | Server/store snapshot create/restore API with scoped service token; Blueprint proxy only |
| Foundry diagnostics (`api_foundry`) | full | **legacy-backed** | Any authenticated; diagnostic bundle POST read-only | Local dataset hashes, recordings, blockers, redacted bundle; no game-state writes | `ops_api.rs` | None |
| Services control (`api_services`) | full | **legacy-backed** | Owner/admin + Developer Mode; tracked-child ownership verification | Local process supervision; no game-state JSON in DB mode | `ops_api.rs` | None |

## 2. Frontend view compatibility matrix

| View (`web/src/pages`) | File mode | DB mode status | Representation / behavior | Tests / build | Required work |
|---|---|---|---|---|---|
| `Overview.tsx` | full | **full** | G4 shows database-mode alert; account/online instruments use DB stats; registered-account subtext names `game.v_account_summary` | `npm run build` (`tsc --noEmit && vite build`) | None |
| `Players.tsx` | full | **full** (read-only views; mutations server-owned) | G4 detects `database_mode` capability and renders `DatabaseAccounts.tsx`: account search/filter/pagination, dossier (identity, sessions, mail/welcome dossier, admin audit), read-only gameplay tables (characters, roster, wallets, inventory, quest state, level/map/current task) from `game.v_player_*`, snapshot metadata list from `game.v_account_snapshots`, and an access card with registration policy + invite history from `access.v_*`; owner/admin status/revoke/credential-reset/invite actions with typed confirms and one-time secret display; gameplay/snapshot mutations remain disabled/fail-closed; file-mode Players view unchanged when DB mode is off | `npm run build`; backend file-mode/DB API tests | Snapshot create/restore and gameplay mutations await a server admin command API |
| `Sparrow.tsx` | full | **partial** | Existing composer/history work against DB-mode backend options/preview/send/list; G4 adds explicit database-mode `admin.mail_*` notice and roster-based duplicate-character refusal is surfaced as preview/send errors; `CapabilityNotice` shows partial note | Backend `db_g4...`; `npm run build` | Live in-session mail refresh notice after server change; claim projection richness |
| `WelcomeMail.tsx` | full | **full** (draft process-local) | Existing workflow works against `admin.welcome_*`; G4 persistence boundary text switches to DB tables when `database_mode` is true | Backend `db_welcome...`; `npm run build` | Optional persistent draft |
| `Rewards.tsx` | full | **full** | Existing policy editor/preview/reset works against `admin.reward_policy_*`; capability note reflects DB persistence | Backend `db_reward...`; `npm run build` | None |
| `EconomyPanel.tsx` / `Settings.tsx` economy sections | full | **full** (feature partial) | Existing profile editor/activation works against `admin.economy_*`; unsupported fields unchanged | Backend `db_reward...`; `npm run build` | Server application beyond Vitality fields |
| `Audit.tsx` | full | **full** | G4 renders merged DB/local audit, shows per-entry `source` and DB-mode context line | `npm run build`; backend audit test | None |
| `Quests.tsx` | full | **full** (read-only DB inspection) | G4 issues `/api/quests/inspect` for DB accounts and shows a read-only notice naming the `game.v_player_quest_*` views; authored task metadata remains local; capability note reflects DB `implemented` | `npm run build`; backend quest/DB test | None; authored task tables stay local by design |
| `Archive.tsx` | full | **partial** | G4 disables create/clone/restore in DB mode, explains 503 fail-closed behavior and notes snapshot metadata is read-only from `game.v_account_snapshots` with restore server-owned; legacy read-only list/inspect/verify remain | `npm run build`; backend archive/DB tests | Server snapshot mutation API |
| `Settings.tsx` | full | **full** | Capability grid shows new DB capability statuses; G4 adds Database Health card (status, schema version, role, latency, pool, checks incl. `read_grants`, readable relations, required read-view grants from `0006` with `missing_grants`, account API flag) | `npm run build`; backend health test | None |
| `Catalog.tsx`, `Foundry.tsx`, `Clockwork.tsx`, `Services.tsx`, `Login.tsx` | full | **legacy-backed** | Unchanged local/static/diagnostic/process views; no shared game-state JSON writes | `npm run build`; existing API suites | None |
| `DatabaseAccounts.tsx` (new) | n/a (hidden) | **full** (with backend limits) | Renders only when `database_mode` capability is present; server API actions disabled with clear note when account API is not configured | `npm run build`; backend account tests | None |

### 2.1 Partial, read-only and unavailable items and how the UI represents them

- **Gameplay read views (`gameplay_read_models`: implemented in DB mode)** —
  migration `0006` grants least-privilege `security_invoker` views; `Players`
  (`DatabaseAccounts.tsx`) renders read-only level/team/map/task pills plus
  character, roster, wallet, inventory and quest-state tables and shows the
  `gameplay` `available:true`/`read_only:true` note; `Quests` issues read-only
  DB inspection requests; `Settings` lists `gameplay_read_models` as
  `implemented`. Developer Mode edits/normal gameplay mutations remain fail
  closed (`503 DB_MODE_UNAVAILABLE`).
- **Account snapshots/recovery (`account_snapshots`: partial)** — `Players`
  renders a metadata-only snapshot list from `game.v_account_snapshots`
  (payload excluded); `Archive` disables create/clone/restore, explains the 503
  fail-closed mutation behavior, and reports `database_snapshots`
  `available:true` / `metadata_only` with a read-only notice; `Settings`
  capability grid lists `account_snapshots` as `partial`.
- **Sparrow Post limitations (`sparrow_post_mail`: partial)** — `Sparrow`
  shows the `admin.mail_*` notice and surfaces backend validation errors
  (including roster-based duplicate-character refusal) in preview/send;
  `CapabilityNotice` shows the partial note; `Players`/`DatabaseAccounts`
  dossier shows the readable mail/welcome block.
- **Players list/detail (`players`: implemented in DB mode)** — the DB account
  page shows account identity/status/sessions, read-only gameplay, snapshot
  metadata, access policy/invite history, mail/welcome dossier and admin audit;
  local saves are never read.
- **Quest inspector (`quest_inspector`: implemented in DB mode)** — `Quests`
  reads authored task metadata plus `game.v_player_quest_*` views; local save
  files are never read.
- **Archive legacy/partial (`archive_checkpoints`: partial)** — `Archive`
  shows the database-mode metadata-only notice and keeps legacy local
  checkpoint reads; mutations fail closed pending a server snapshot API.
- **Account mutation/API limits** — `Players` shows "Account API unavailable"
  and disables invite/status/revoke/credential-reset actions when the server
  account API is not configured; invite history/registration policy are
  read-only from `access.v_*`; account creation is absent from the UI
  (`account_creation`: unavailable).
- **Database health grants** — `Settings` Database Health card lists required
  read relations and `recommended_grants` from migration `0006` (all granted);
  `missing_grants` is shown if a view is missing and health degrades.

## 3. G4 changes delivered

- Migration `0006_blueprint_read_models.sql` (store-owned, `tinsley_migrator`):
  15 `security_invoker` read views (12 `game.v_player_*`, snapshot metadata
  `game.v_account_snapshots`, `access.v_invite_codes` without `code_hash`,
  `access.v_registration_settings`), Blueprint SELECT grants plus narrow base
  column SELECT only (no writes; payload/code_hash/credentials excluded), and
  backup SELECT. Migration `0007_mail_recipient_delivered_at_grant.sql`:
  `GRANT UPDATE (delivered_at) ON admin.mail_recipients TO tinsley_server;`
  (column-only least privilege; Blueprint grants unchanged).
- `GET /api/database/health` (`api_database.rs`): safe health/privilege posture,
  schema/role/pool checks, readable relation verification including all 15 read
  views, `read_grants`/`missing_grants`, and game/access write-privilege
  assertion.
- `GET /api/audit`: database-mode merged read of `admin.audit_log` and local
  Blueprint audit with source labels, secret redaction and mirrored-row dedupe.
- `GET /api/overview`: database-mode account counts/classes and online session
  counts from `game.v_account_summary` / `ops.v_online_sessions`.
- `GET /api/players`: gameplay summary from `game.v_player_*` views.
- `GET /api/players/{account}`: read-only gameplay (`game.v_player_*`),
  mail/Welcome dossier, snapshot metadata (`game.v_account_snapshots`),
  `gameplay` (`available:true`, `read_only:true`) and `account_snapshots`
  (`metadata_only:true`) blocks; mutations remain server-owned.
- `GET /api/mail/options`, `POST /api/mail/preview`, `POST /api/mail/send`,
  `GET /api/mail`: database-mode Sparrow Post on `game.v_account_summary` and
  `admin.mail_batches/mail_messages/mail_recipients` + `admin.audit_log` in one
  transaction; no local `mail.json` reads/writes; character-acquisition
  ownership validated against `game.v_player_roster` (duplicates refused).
- `GET /api/archive/checkpoints`: DB-mode metadata exposes
  `database_snapshots` (`available:true`, `status:"metadata_only"`, bounded
  `items` from `game.v_account_snapshots`) while keeping legacy read-only local
  listing and fail-closed create/clone/restore.
- `GET /api/quests/inspect` / `/export`: read-only DB inspection from
  `game.v_player_quest_*`/`game.v_player_progress` views (authored metadata
  stays local; unknown account -> 404).
- `GET /api/accounts/invites` and `GET /api/accounts/registration-policy`:
  read-only access views (`access.v_invite_codes` without `code_hash`,
  `access.v_registration_settings`).
- Capabilities: `players`/`gameplay_read_models`/`quest_inspector` implemented
  in DB mode; `account_snapshots`/`sparrow_post_mail`/`archive_checkpoints`
  partial; `database_health` implemented; notes updated.
- Frontend: `DatabaseAccounts.tsx` account management/dossier with read-only
  gameplay/snapshot/access cards wired into `Players.tsx`; Database Health card
  in `Settings.tsx`; DB-mode notices in Overview/Sparrow/Welcome/Audit/Quests/
  Archive; built `web/dist` refreshed.

## 4. Remaining gaps and exact recommendations (store/server/tools owned elsewhere)

Migrations `0006` and `0007` are applied; all previously recommended Blueprint
read views and the server mail delivery column grant are in place. Remaining
gaps are not Blueprint-owned:

1. **Snapshot mutations/recovery** — metadata reads come from
   `game.v_account_snapshots`, but snapshot create/clone/restore still fail
   closed in Blueprint. Add `tinsley_store`/`tinsley_server` snapshot
   create/list/inspect/restore commands exposed through the existing scoped
   loopback account/admin API; Blueprint should only proxy with confirm tokens
   and must never write `game.account_snapshots`.
2. **Live admin-mail delivery/claim projection** — the server reads
   `admin.mail_*` at login/session initialization and now stamps
   `admin.mail_recipients.delivered_at` once via the `0007` column-only grant.
   Add a server admin-mail refresh/live-notify path for already-online sessions
   if immediate delivery without relog is required, and a server claim
   projection/view if Blueprint should display read/delete timestamps beyond
   projected `game.v_mail_claims` rows.
3. **Account management extensions (optional)** — add Blueprint client
   methods/scopes for `POST /account-api/v1/accounts` (account creation) and
   `GET /account-api/v1/accounts/{id}` if Blueprint should expose
   creation/status history. `account_creation` remains unavailable today;
   invite history and registration policy are read-only from `0006` views.
4. **Welcome draft persistence (optional)** — if unactivated drafts must survive
   Blueprint restart, add an `admin.welcome_drafts` singleton table owned by
   admin tables (Blueprint already has admin DML) via a forward-only migration;
   G3/G4 keep the draft process-local until activation.
5. **Single audit trail (optional)** — local Blueprint admin-auth/audit entries
   (`admins.json`, `audit.jsonl`) remain local by design; if a DB-only audit
   trail is required, add an explicit mirror writer (async queue/outbox) rather
   than coupling sync local audit calls to the pool.
6. **Server delivery projection rollback** — `g3.rs` checks for the
   `delivered_at` column/table privilege before stamping and skips safely if
   absent; `0007` makes that path active in tinsley_dev without granting any
   other `admin.mail_recipients` write privilege.

## 5. Verification performed

- `cargo test -p tinsley-blueprint` without database env: **114 passed, 0
  failed** (14 unit, 0 binary, 100 integration across 12 binaries, 0 doc-tests).
  Real-PostgreSQL tests in `tests/database_mode.rs` early-return when
  `TINSLEY_TEST_BLUEPRINT_URL` is unset.
- Real PostgreSQL: `python
  $HOME/AppData/Local/hermes/cache/scratch/g2_run_with_db.py cargo test
  -p tinsley-blueprint` (uses `TINSLEY_TEST_BLUEPRINT_URL`, `tinsley_blueprint`
  role; never prints credentials): **114 passed, 0 failed**, including 7
  real-PostgreSQL tests in `tests/database_mode.rs` (the remaining 2 file-mode
  regression/startup tests also pass without a database) covering health read
  grants, merged audit, Sparrow/dossier/quest/archive/capability posture,
  invite/registration read views, and the
  `db_g4_authorization_and_fail_closed_posture` role test.
- Store schema/role test with real PostgreSQL: `python
  $HOME/AppData/Local/hermes/cache/scratch/g2_run_with_db.py cargo test
  -p tinsley-store --test schema_roles`: **6 passed, 0 failed**, including the
  new `g4_mail_recipient_delivered_at_grant_is_column_only_least_privilege`
  assertion and the 18-view `security_invoker`/Blueprint read-view/denial test.
- Migration ledger: `0007_mail_recipient_delivered_at_grant.sql` applied by
  `tinsley-db migrate` to isolated `tinsley_dev` (`from_version 6`,
  `to_version 7`, `applied_versions [7]`); `0006` was not modified.
- Database-mode test assertions confirm no shared local JSON/checkpoint files
  are written in DB mode and health/merged-audit/Sparrow/dossier/overview/
  quest-inspector/archive/capability/authorization postures.
- Frontend: `cd crates/tinsley-blueprint/web && npx tsc --noEmit && npm run
  build` (`tsc --noEmit && vite build`, 93 modules transformed) succeeded and
  committed `web/dist` matches the fresh build (`index.html`,
  `assets/index-yCZfqZ3C.css`, `assets/index-DHl_jSZv.js`; no stale assets).

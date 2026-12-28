# Phase III G4 — Blueprint database-mode compatibility matrix

Status: **G4 compatibility implementation (isolated development only)**.
This document audits every Blueprint `api_*.rs` endpoint group, every frontend
view, and the accepted Phase II feature set against Blueprint database mode
(`TINSLEY_BLUEPRINT_DB_MODE=1`, role `tinsley_blueprint`, schema 5). It is the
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
| Capabilities (`GET /api/capabilities`) | full | **full** | Any authenticated user | Mode-aware response; no writes | `ops_api.rs`, `database_mode.rs` | None; G4 adds `database_mode`, `database_health`, `gameplay_read_models`, `account_snapshots` statuses |
| Metadata summary (`GET /api/metadata`) | full | **legacy-backed** | Any authenticated user | Local `data/` authored metadata | `semantic_metadata.rs` | None |
| Overview (`GET /api/overview`) | full | **full** | Any authenticated user | DB mode reads `game.v_account_summary` counts/classes and `ops.v_online_sessions` online count; adds `database_mode`/`database` source block; never reads local saves | `ops_api.rs`, `database_mode.rs` (`db_g4...`) | None; local telemetry/service/dataset fields remain local by design |
| Build information (`GET /api/builds`) | full | **legacy-backed** | Any authenticated | Local binary scan + embedded build metadata | `ops_api.rs` | None |
| Audit (`GET /api/audit`) | full | **full** (merged read model) | Owner/admin | G4 DB mode merges `admin.audit_log` (durable) with local `audit.jsonl`; filters actor/action/q/limit; near-duplicate mirrored rows deduped; detail values redacted; labels `source` | `corrections_api.rs`, `ops_api.rs`, `database_mode.rs` (`db_g4...`) | Optional: mirror local Blueprint admin-auth audit into `admin.audit_log` if a single DB-only trail is ever required |
| Database health (`GET /api/database/health`) | 503 unavailable | **full** | Any authenticated user | Read-only probes: `store.health()`, schema version, role, pool, `has_table_privilege` over readable/recommended relations, game write-privilege assertion; never returns URLs/tokens | `database_mode.rs` file-mode 503 + real-PG health assertions | None; recommended absent grants list drives the migration recommendation in §4 |
| Players list (`GET /api/players`) | full | **partial** | Any authenticated | DB mode reads `game.v_account_summary` + `ops.v_online_sessions`; gameplay placeholders with explicit note; no local save read | `data_api.rs`, `refinements_api.rs`, `database_mode.rs` | Gameplay read models require read-only view migration (§4) |
| Player dossier (`GET /api/players/{account}`) | full | **partial** | Any authenticated | DB mode: identity/status/sessions/admin audit plus G4 mail dossier (`game.v_mail_claims`, `game.welcome_deliveries` readable columns, `admin.mail_messages/recipients`); gameplay/characters/inventory/quests/snapshots explicitly unavailable with `gameplay`/`account_snapshots` blocks; `files: []`; never reads local saves | `data_api.rs`, `database_mode.rs` (`db_read_models...`, `db_g4...`) | Gameplay read models + snapshot view migration; character/inventory administration requires server admin command API |
| Developer player edits (`POST /api/players/{account}/dev/items`, `/dev/wallet`) | full | **unavailable** (`503 DB_MODE_UNAVAILABLE`) | Owner/admin + Developer Mode | Writes local saves in file mode only; DB mode writes nothing | `data_api.rs`, `database_mode.rs` fail-closed | Server-owned gameplay admin command API; Blueprint proxy only, never direct `game` writes |
| Account list/detail (`GET /api/accounts`, `/api/accounts/{id}`) | 503 unavailable | **full** | Any authenticated read | `game.v_account_summary`, `ops.v_online_sessions`, `admin.audit_log`; search/status filter; bounded pagination | `database_mode.rs` | Optional invite-list/registration-policy reads need `access.*` read view grants (§4) |
| Account status mutations (`POST /api/accounts/{id}/status`) | 503 unavailable | **full** when account API configured; **unavailable** otherwise (fail closed 503) | Owner/admin; typed confirm must echo account UUID | Proxied to loopback server account API (`POST /account-api/v1/accounts/{id}/status`); Blueprint never writes `game.accounts`; local audit + server audit | `database_mode.rs` (mock API + fail-closed) | None; account creation proxy remains a documented gap |
| Session revoke (`POST /api/accounts/{id}/sessions/revoke`) | 503 unavailable | **full** when configured; fail closed otherwise | Owner/admin; confirm `REVOKE SESSIONS` | Proxied to server account API; never writes `ops.account_sessions` | `database_mode.rs` | None |
| Credential reset (`POST /api/accounts/{id}/credential-reset`) | 503 unavailable | **full** when configured; fail closed otherwise | Owner/admin; confirm `RESET CREDENTIAL`; one-time `tenr_` ticket returned once, never logged/audited | Proxied to server account API | `database_mode.rs` | None |
| Invite create (`POST /api/accounts/invites`) | 503 unavailable | **full** when configured; fail closed otherwise | Owner/admin; confirm `CREATE INVITE CODE`; one-time `tinv_` code returned once | Proxied to server account API | `database_mode.rs` | Invite list/history requires `access.invite_codes` read view; account create proxy optional |
| Catalog/entities (`api_catalog`, `api_entities`) | full | **legacy-backed** | Any authenticated; set resolution validation | Authored local datasets/assets; no game-state JSON writes | `data_api.rs`, `selector_and_sets.rs`, `refinements_api.rs` | None |
| Sparrow options (`GET /api/mail/options`) | full | **full** | Any authenticated read (Sparrow composer UI is GM/staff; preview/send/list require GM) | DB mode reads non-deleted `game.v_account_summary` display names + `all`; no local save discovery | `data_api.rs`, `database_mode.rs` (`db_g4...`) | None |
| Sparrow preview (`POST /api/mail/preview`) | full | **partial** | GM/staff | DB mode resolves recipients from DB, active protected items from `admin.reward_policy_*`, validates attachments; character-acquisition attachments fail closed because ownership cannot be verified; no local save/roster read | `mail_recipient_snapshot.rs`, `database_mode.rs` (`db_g4...`) | `game.account_roster` read model to re-enable duplicate-character ownership validation |
| Sparrow send (`POST /api/mail/send`) | full | **partial** | GM/staff; confirm `SEND` | G4 DB mode writes `admin.mail_batches`, `admin.mail_messages`, `admin.mail_recipients` + `admin.audit_log` in one transaction; `expires_at = i64::MAX` sentinel for no expiry; no local `mail.json`/`mail_deliveries.json`; server reads rows at login/session | `mail_recipient_snapshot.rs`, `data_api.rs`, `database_mode.rs` (`db_g4...`) | Character acquisition refusal remains; live push to an already-online session requires server change; broadcast snapshot is materialized as recipient rows at dispatch time |
| Sparrow history (`GET /api/mail`) | full | **partial** | GM/staff | DB mode reads `admin.mail_batches/messages/recipients` + readable claim columns in `game.v_mail_claims`; returns same delivery/claim shape; local legacy files never read | `data_api.rs`, `mail_recipient_snapshot.rs`, `database_mode.rs` (`db_g4...`) | Mailbox read/delete claim timestamps for admin mail are server-owned/projected; richer live claim state needs server view/projection |
| Welcome config (`GET/PUT /api/mail/welcome*`, activate/disable/enable/test) | full | **full** (draft process-local) | GM/staff; exact confirm tokens; protected item validation | `admin.welcome_template_revisions` (immutable), `admin.welcome_active` pointer, `admin.mail_*` test rows; draft process-local; no local welcome JSON; auto delivery/claim server-owned | `database_mode.rs` (`db_welcome...`) | Optional persistent draft table (`admin.welcome_drafts`) if drafts must survive Blueprint restart |
| Reward policy (`GET/PUT /api/rewards/policy`, reset, preview) | full | **full** | Read: any; write/reset owner/admin + confirm tokens + reason | `admin.reward_policy_versions` (immutable) + `admin.reward_policy_active` + `admin.audit_log` in transaction; implicit default v1 not persisted; preview read-only | `data_api.rs`, `refinements_api.rs`, `database_mode.rs` (`db_reward...`) | None |
| Economy profiles (`GET/POST /api/economy/profiles`, PUT, activate/deactivate) | full | **full** (feature partial overall) | Read: any; mutations owner/admin + confirm on activate | `admin.economy_profiles` JSONB + `admin.economy_active`; unsupported fields reported honestly | `data_api.rs`, `database_mode.rs` (`db_reward...`) | Server-side application of only Vitality fields remains v1 scope |
| Quest inspector (`GET /api/quests/inspect`, `/export`) | full | **unavailable** (`503 DB_MODE_UNAVAILABLE` on both endpoints; capability `quest_inspector` stays `partial` because static authored task metadata remains local) | Any authenticated (read) | File mode reads local saves; G4 DB mode fails closed instead of reading local saves; static authored tables remain local | `data_api.rs`, `database_mode.rs` (`db_g4...`, `db_g4_authorization...`) | `game.quest_states`/`game.quest_completions` read-only view migration, then wire DB quest state into inspector |
| Monitoring (`api_monitor`) | full | **legacy-backed** | Any authenticated read; export | Local logs/metrics/history under `bp_dir`/`data_dir`; redaction unchanged | `ops_api.rs`, `refinements_api.rs` | None |
| Archive list/inspect/verify (`GET /api/archive/checkpoints*`, verify) | full | **legacy-backed** (read-only legacy local; capability `archive_checkpoints` is `partial`) | GM/staff read; verify GM/staff | DB mode still lists/inspects/verifies legacy local checkpoint directories and returns `database_mode`, `database_snapshots.available=false`; local legacy data only | `ops_api.rs`, `archive_safety.rs`, `database_mode.rs` (`db_g4...`) | `game.v_account_snapshots` read-only view + server-owned snapshot API for real DB snapshots |
| Archive create/clone/restore (`POST /api/archive/checkpoints`, `/clone`, `/restore`) | full | **unavailable** (`503 DB_MODE_UNAVAILABLE`) | Owner/admin + Developer Mode/confirm/gateway gates | DB mode writes nothing locally; no `game.account_snapshots` write grant | `archive_safety.rs`, `database_mode.rs` fail-closed | Server/store snapshot create/restore API with scoped service token; Blueprint proxy only |
| Foundry diagnostics (`api_foundry`) | full | **legacy-backed** | Any authenticated; diagnostic bundle POST read-only | Local dataset hashes, recordings, blockers, redacted bundle; no game-state writes | `ops_api.rs` | None |
| Services control (`api_services`) | full | **legacy-backed** | Owner/admin + Developer Mode; tracked-child ownership verification | Local process supervision; no game-state JSON in DB mode | `ops_api.rs` | None |

## 2. Frontend view compatibility matrix

| View (`web/src/pages`) | File mode | DB mode status | Representation / behavior | Tests / build | Required work |
|---|---|---|---|---|---|
| `Overview.tsx` | full | **full** | G4 shows database-mode alert; account/online instruments use DB stats; registered-account subtext names `game.v_account_summary` | `npm run build` (`tsc --noEmit && vite build`) | None |
| `Players.tsx` | full | **partial** | G4 detects `database_mode` capability and renders new `DatabaseAccounts.tsx`: account search/filter/pagination, dossier (identity, sessions, mail/welcome dossier, admin audit), owner/admin status/revoke/credential-reset/invite actions with typed confirms and one-time secret display; gameplay/characters/inventory/quests and snapshots shown as explicit fail-closed panels; file-mode Players view unchanged when DB mode is off | `npm run build`; backend file-mode/DB API tests | Gameplay/snapshot read cards once migration grants views |
| `Sparrow.tsx` | full | **partial** | Existing composer/history work against DB-mode backend options/preview/send/list; G4 adds explicit database-mode `admin.mail_*` notice and character-acquisition refusal is surfaced as preview/send errors; `CapabilityNotice` shows partial note | Backend `db_g4...`; `npm run build` | Live in-session mail refresh notice after server change |
| `WelcomeMail.tsx` | full | **full** (draft process-local) | Existing workflow works against `admin.welcome_*`; G4 persistence boundary text switches to DB tables when `database_mode` is true | Backend `db_welcome...`; `npm run build` | Optional persistent draft |
| `Rewards.tsx` | full | **full** | Existing policy editor/preview/reset works against `admin.reward_policy_*`; capability note reflects DB persistence | Backend `db_reward...`; `npm run build` | None |
| `EconomyPanel.tsx` / `Settings.tsx` economy sections | full | **full** (feature partial) | Existing profile editor/activation works against `admin.economy_*`; unsupported fields unchanged | Backend `db_reward...`; `npm run build` | Server application beyond Vitality fields |
| `Audit.tsx` | full | **full** | G4 renders merged DB/local audit, shows per-entry `source` and DB-mode context line | `npm run build`; backend audit test | None |
| `Quests.tsx` | full | **unavailable** | G4 shows fail-closed database-mode notice before account inspection; inspection requests are not issued in DB mode (account picker still lists DB accounts); capability notice shows the `partial` note | `npm run build`; backend 503 test | Quest read model migration |
| `Archive.tsx` | full | **partial** | G4 disables create/clone/restore in DB mode, explains 503 fail-closed behavior and unavailable `game.account_snapshots`; legacy read-only list/inspect/verify remain | `npm run build`; backend archive/DB tests | Snapshot view + server snapshot API |
| `Settings.tsx` | full | **full** | Capability grid shows new DB capability statuses; G4 adds Database Health card (status, schema version, role, latency, pool, checks, readable relations, missing recommended grants, account API flag) | `npm run build`; backend health test | None |
| `Catalog.tsx`, `Foundry.tsx`, `Clockwork.tsx`, `Services.tsx`, `Login.tsx` | full | **legacy-backed** | Unchanged local/static/diagnostic/process views; no shared game-state JSON writes | `npm run build`; existing API suites | None |
| `DatabaseAccounts.tsx` (new) | n/a (hidden) | **full** (with backend limits) | Renders only when `database_mode` capability is present; server API actions disabled with clear note when account API is not configured | `npm run build`; backend account tests | None |

### 2.1 Remaining unavailable items and how the UI represents them

- **Gameplay read models (`gameplay_read_models`: unavailable)** — `Players`
  (DB `DatabaseAccounts.tsx`) renders a "Gameplay read models are unavailable"
  warning with the backend `reason`, `unavailable_surfaces` and
  `required_work` from the dossier; `Quests` renders a fail-closed warning and
  skips inspection requests; `Settings` capability grid lists
  `gameplay_read_models` as `unavailable`.
- **Account snapshots/recovery (`account_snapshots`: unavailable)** — dossier
  renders an account-snapshots info block; `Archive` disables create/clone/
  restore, explains the 503 fail-closed mutation behavior, and lists
  `database_snapshots.available=false`; `Settings` capability grid lists
  `account_snapshots` as `unavailable`.
- **Sparrow Post limitations (`sparrow_post_mail`: partial)** — `Sparrow`
  shows the `admin.mail_*` notice and surfaces backend validation errors
  (including character-acquisition refusal) in preview/send; `CapabilityNotice`
  shows the partial note; `Players`/`DatabaseAccounts` dossier shows the
  readable mail/welcome block.
- **Players list/detail limitations (`players`: partial)** — the DB account
  page replaces local-save cards with account identity/status/sessions,
  mail/welcome dossier, admin audit and explicit unavailable gameplay/snapshot
  panels; local saves are never read.
- **Quest inspector (`quest_inspector`: partial)** — `Quests` shows the
  database-mode fail-closed alert plus `CapabilityNotice` partial note.
- **Archive legacy/partial (`archive_checkpoints`: partial)** — `Archive`
  shows the database-mode warning and keeps legacy local checkpoint reads.
- **Account mutation/API limits** — `Players` shows "Account API unavailable"
  and disables invite/status/revoke/credential-reset actions when the server
  account API is not configured; account creation is absent from the UI
  (`account_creation`: unavailable).
- **Database health missing grants** — `Settings` Database Health card lists
  required read relations with granted/missing status and tables of
  `recommended_grants` with `granted:false` ("not granted").

## 3. G4 changes delivered

- `GET /api/database/health` (`api_database.rs`): safe health/privilege posture,
  schema/role/pool checks, readable relation verification, game write-privilege
  assertion, and explicit list of recommended-but-absent read grants.
- `GET /api/audit`: database-mode merged read of `admin.audit_log` and local
  Blueprint audit with source labels, secret redaction and mirrored-row dedupe.
- `GET /api/overview`: database-mode account counts/classes and online session
  counts from `game.v_account_summary` / `ops.v_online_sessions`.
- `GET /api/mail/options`, `POST /api/mail/preview`, `POST /api/mail/send`,
  `GET /api/mail`: database-mode Sparrow Post on `game.v_account_summary` and
  `admin.mail_batches/mail_messages/mail_recipients` + `admin.audit_log` in one
  transaction; no local `mail.json` reads/writes; character acquisition fails
  closed.
- `GET /api/players/{account}`: mail/Welcome dossier from readable views/admin
  mail tables; explicit fail-closed `gameplay` and `account_snapshots` blocks.
- `GET /api/archive/checkpoints`: DB-mode metadata exposes
  `database_snapshots.available=false` with reason/recommendation while keeping
  legacy read-only local listing.
- `GET /api/quests/inspect` / `/export`: fail closed `503 DB_MODE_UNAVAILABLE`
  in database mode instead of reading local saves.
- Capabilities: new `database_health`, `gameplay_read_models`,
  `account_snapshots`; `players`/`sparrow_post_mail` partial in DB mode;
  `audit_log` and `archive_checkpoints` notes updated.
- Frontend: new `DatabaseAccounts.tsx` account management/dossier view wired
  into `Players.tsx` under the DB-mode capability; Database Health card in
  `Settings.tsx`; DB-mode notices in Overview/Sparrow/Welcome/Audit/Quests/
  Archive; built `web/dist` refreshed.

## 4. Remaining gaps and exact recommendations (store/server/tools owned elsewhere)

No Blueprint-owned code can add grants. Recommended forward-only migration
(`crates/tinsley-store/migrations/0006_g4_blueprint_read_models.sql`, owned by
`tinsley_migrator`, applied with the existing migration command) plus
server/store work:

1. **Gameplay read views (player dossier, quest inspector)** — grant
   `tinsley_blueprint` only `SELECT` on security-invoker read views (and the
   underlying columns they expose; no INSERT/UPDATE/DELETE):
   - `game.v_player_progress` (`account_id`, `gender`, `role_name`,
     `second_role_name`, `named`, `map_id`, `main_task_id`, `main_task_doc`,
     `role_id`, `progress_present`, `progression_present`, `updated_at`)
   - `game.v_player_characters` (`account_id`, `inst_id`, `char_id`, `level`,
     `exp`, `break_level`, `claimed_break_levels`, `motive_uniq_id`, `skin_id`,
     `updated_at`)
   - `game.v_player_roster` (`account_id`, `position`, `char_id`, `updated_at`)
   - `game.v_player_inventory` (`account_id`, `position`, `item_id`, `count`,
     `updated_at`)
   - `game.v_player_wallets` (`account_id`, `money_type`, `amount`,
     `updated_at`) and `game.v_player_wallet_legacy`
   - `game.v_player_unique_items` (`account_id`, `kind`, `uniq_id`, `item_id`,
     `data`, `updated_at`)
   - `game.v_player_quest_states` and `game.v_player_quest_completions`
   Add schema-role tests asserting `tinsley_blueprint` has no write privilege on
   any `game` table; then wire these views into the dossier and quest inspector
   and update capability `gameplay_read_models`.
2. **Account snapshots/recovery** — add a metadata-only read view
   `game.v_account_snapshots` (`snapshot_id`, `account_id`, `name`, `source`,
   `source_revision`, `created_at`, `sha256`, `payload_ref`; do **not** expose
   `payload` by default) granted SELECT to `tinsley_blueprint`, and add
   `tinsley_store`/`tinsley_server` snapshot create/list/inspect/restore commands
   exposed through the existing scoped loopback account/admin API. Blueprint
   should only proxy with confirm tokens and must never write
   `game.account_snapshots`.
3. **Sparrow ownership and live delivery** — with `game.v_player_roster`
   available, re-enable duplicate-character ownership validation in DB-mode
   preview/send. Add a server admin-mail refresh/live-notify path for already
   online sessions if immediate delivery without relog is required; current
   server reads `admin.mail_*` at login/session init. Add a server claim
   projection/view if Blueprint should display read/delete timestamps for admin
   mail rather than only projected `game.v_mail_claims` rows.
4. **Account management extensions** — add read views
   `access.v_invite_codes` (all columns except `code_hash`) and
   `access.v_registration_settings` for invite listing/registration policy UI;
   add Blueprint client methods/scopes for `POST /account-api/v1/accounts`
   (account creation) and `GET /account-api/v1/accounts/{id}` if Blueprint should
   expose creation/status history. `account_creation` remains unavailable today.
5. **Welcome draft persistence (optional)** — if unactivated drafts must survive
   Blueprint restart, add an `admin.welcome_drafts` singleton table owned by
   admin tables (Blueprint already has admin DML) via a migration; G3/G4 keep the
   draft process-local until activation.
6. **Single audit trail (optional)** — local Blueprint admin-auth/audit entries
   (`admins.json`, `audit.jsonl`) remain local by design; if a DB-only audit
   trail is required, add an explicit mirror writer (async queue/outbox) rather
   than coupling sync local audit calls to the pool.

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
  regression/startup tests also pass without a database) and the new
  `db_g4_authorization_and_fail_closed_posture` role/fail-closed test plus
  `db_g4_health_audit_mail_dossier_and_overview`.
- Database-mode test assertions confirm no shared local JSON/checkpoint files
  are written in DB mode and health/merged-audit/Sparrow/dossier/overview/
  quest-inspector/archive/capability/authorization postures.
- Frontend: `cd crates/tinsley-blueprint/web && npx tsc --noEmit && npm run
  build` (`tsc --noEmit && vite build`, 93 modules transformed) succeeded and
  refreshed committed `web/dist` (`index.html`,
  `assets/index-yCZfqZ3C.css`, `assets/index--3VfkLJy.js`; stale
  `index-DObmJdqQ.js` removed). Rebuild produced identical asset names with no
  extra files.

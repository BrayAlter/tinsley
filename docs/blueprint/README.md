# BLUEPRINT - Tinsley Administration Suite

> Engineer your own world.

BLUEPRINT is the Phase II administration suite for the Tinsley private server: a separate
Rust backend (`crates/tinsley-blueprint`), a React/TypeScript web interface served from the
same process, and a shared pure-Rust policy crate (`crates/tinsley-policy`). It gives the
owner server administration, Game Master operations, reward/economy balancing, and
development diagnostics in one authenticated application.

Status: implemented and accepted on branch `feature/phase-ii-blueprint` on 2026-12-28.
Owner acceptance followed final real-client verification of implementation commit `8a7bf93`
(server claim-state correction) on the isolated stage; documentation closure is on top of
`b038605`. The verified pre-Blueprint server (`7779935`, server sha `de527f7a...`) remains
the binary serving the private gameplay server; Blueprint was verified on isolated ports
against independent data stages and is not deployed as a live service. Nothing was pushed,
merged, deployed, or tagged. See `PHASE-II-CLOSURE.md`, `FINAL-ACCEPTANCE-RECORD.md`, and
`VERIFICATION.md`, and `docs/architecture/PHASE-III-HANDOVER.md` for Phase III.

## Workspace layout

| Crate | Role |
|---|---|
| `crates/tinsley-server` | Game gateway/HTTP server; now also reads Blueprint admin mail, writes `blueprint/sessions.json`, applies the shared reward policy, and reads supported Vitality economy overrides. |
| `crates/tinsley-blueprint` | Independent admin backend + static frontend host (Axum 0.8). Own lifecycle and port. |
| `crates/tinsley-blueprint/web` | React 19 + TypeScript + Vite source; built output is committed under `web/dist`. |
| `crates/tinsley-policy` | Pure reward-policy and economy-validation engine shared by Blueprint and the server (serde + serde_json only). |
| `crates/tinsley-tools` | Replay/utility binaries used by capture tests and the integration check. |

## Product modules

| Area | Capabilities |
|---|---|
| Overview | Real service health from native Win32 TCP/port probes with parallel bounded timeouts, 15 s persisted metrics history with real SVG charts (nulls shown as gaps and offline values marked `Unavailable now` with last-valid time), heuristic account-class breakdown, build/dataset posture, recorder stats, recent audit activity. Game server, Blueprint process and host metrics are separate labelled groups; unavailable values stay null, never estimated. |
| Players | Real saves discovered from `prog_<account>.json` / `progress_<account>.json`: progression summary, resolved active-team-leader portrait/name, owned roster, team, bag, mail state, resolved quests (names, categories, objectives, completed/tracked state), resolved wallet currency names/icons, location, and account dossier. Account classes (`player`, `tester`, `synthetic`, `unknown`) are explicit heuristics with a readable basis. |
| Developer Mode | Elevated owner/admin only; requires both game and recorder gateways stopped; typed confirmation; automatic checkpoint; audit entry. Operations: edit bag items and wallet via `/api/players/{account}/dev/items` and `/dev/wallet`. |
| Game Catalog | All 3,486 authored items plus 25 character entries (3,511 total) with names/descriptions/rarity/category from local enrichment and real local artwork on 3,019 entries (86.0%: 826 local PNGs + 224 private exact-path WebP fills); wrapping category rail, rarity tiers, optional variant grouping, grid/list views, server-side search/filters/sort/numbered pagination; explicit fallback tile for the remaining 492 entries (8 unresolved atlas paths + 484 with no authored icon path). |
| Sparrow Post | Admin mail composer with recipient selector, canonical catalog attachments, continued-scroll selector, full equipment set selection, preview, typed confirmation, audit, delivery history and per-recipient claim status. Sends land in `blueprint/mail.json` and are delivered by the real in-game mailbox protocol. Claim state persists across refresh, live delivery and relog; repeat claims are idempotent with no duplicate grant or misleading inventory toast (`8a7bf93`). |
| Quest Inspector | Read-only inspection of an account's resolved quests: main quest title/category/completion, current/final objective, location, active/tracked/accepted quests, steps, actions with authored descriptions, conditions/blockers and evidence; technical IDs remain visible as secondary metadata; JSON copy/export. |
| Rewards & Economy | Versioned reward policy editor with explicit active-vs-draft state, non-mutating draft preview, danger-zone reset, plus economy profiles for supported Vitality overrides; see `REWARD-POLICY-AND-ECONOMY.md`. |
| Clockwork | Service status and ownership, real historical game-server/Blueprint/host CPU and memory, online players and gateway TCP probe charts with explicit current vs last-valid state, bounded secret-redacted log tails per service (`blueprint`, `gateway`, `recorder`, `server`), diagnostic export. Native Win32 probes; no PowerShell/netstat/taskkill subprocesses. |
| Archive | Checkpoint list/inspect/verify/create/clone/restore under `data/checkpoints`; mutations require both gateways stopped and typed confirmation. Protected checkpoints are read-only immutable clone sources; restore always creates a pre-restore checkpoint. |
| Foundry | Build posture, dataset integrity, compatibility report summary, blocker registry, recordings inventory, diagnostic bundle export. |
| Services & Builds | Start/stop/restart owned game services (Developer Mode, typed confirmation, audited, serialized, PID/port scoped); ownership is verified against the exact configured binary and, for Blueprint children, recorded creation time. Native Win32 termination; no arbitrary command execution. |
| Audit Log | Append-only `blueprint/audit.jsonl`, filterable, secret fields excluded server-side. |
| Settings & Admins | Owner/admin management, password change, own password, capability matrix. |

Capabilities marked unavailable by the backend (`/api/capabilities`) are never rendered as
working controls: account creation, password reset, kick, ban, unban, build deployment and
rollback, economy scheduling. Blueprint roles: `owner`, `admin`, `gm`, `readonly`.

## Semantic metadata layer

`tools/blueprint/extract_metadata.py` deterministically builds `data/blueprint/metadata.json`
(schema 1) from local authored tables (`recon/tables_meta/*.data`: task/task-UI, step,
action, task-type, task-set, task-POI, money, region/subregion, map/map-config and related
tables) plus `recon/tables/c_en.data` localization. The backend loads it read-only through
`metadata.rs`; `semantic.rs` resolves quests, objectives, wallet currencies, locations and
terminology for every API surface and the UI falls back to explicit technical identifiers
when authored text is absent. Provenance (source file, row count, SHA-256) and coverage
counts are stored in the artifact. Authored `name` fields in `tasks.json`/`map_teams.json`
remain a secondary fallback. `metadata.json` contains no artwork; it is committed explicitly
like `catalog_enrichment.json` because `data/` is otherwise gitignored runtime state.

## Architecture

```
Browser (web/dist SPA)
   |  session cookie + X-CSRF-Token on mutations
   v
tinsley-blueprint (Axum, default 127.0.0.1:8787)
   |-- auth.rs / api_auth.rs      bootstrap owner, sessions, RBAC, CSRF, rate limiting
   |-- store.rs / audit          atomic writes, *.bak backups, JSONL audit
   |-- catalog.rs / api_catalog   enrichment merge, safe asset serving
   |-- data.rs / api_players      save discovery and read models
   |-- api_mail.rs                mail.json writer (shared with server gateway)
   |-- api_rewards.rs             -> tinsley-policy (same evaluator as server)
   |-- api_economy.rs             -> economy_profiles.json / economy_active.json
   |-- api_archive.rs / services.rs / winprobe.rs / api_monitor.rs / api_foundry.rs / api_quests.rs
   |-- metadata.rs / semantic.rs (read-only authored-name, objective, currency, location resolution)
   |-- static serving of web/dist with SPA fallback and security headers
   |
   +-- reads/writes <data_dir> and <data_dir>/blueprint (same data dir as server)
                         |
tinsley-server (game gateway, default 41000/8080)
   |-- gateway.rs: admin mail reader/claim pipeline, session registry writer
   |-- reward_policy.rs: shared policy evaluator on quest/collection rewards
   |-- progression.rs: stamina_config() applies supported economy overrides
```

Blueprint is an independent process: it does not share the game gateway's lifecycle,
and the game gateway does not depend on Blueprint being running (missing policy, mail,
economy files fall back safely to authored behavior).

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `TINSLEY_DATA_DIR` | `./data` | Shared data directory (authored datasets, saves, `blueprint/`). |
| `TINSLEY_BLUEPRINT_DATA_DIR` | `<data>/blueprint` | Blueprint state directory (admins, audit, policy, economy, sessions). |
| `TINSLEY_BLUEPRINT_HOST` / `TINSLEY_BLUEPRINT_PORT` | `127.0.0.1` / `8787` | Listen address. Loopback by default. |
| `TINSLEY_BLUEPRINT_REPO_ROOT` | inferred from manifest | Repo root used by Foundry/build/archive views. |
| `TINSLEY_BLUEPRINT_WEB_DIR` | `crates/tinsley-blueprint/web/dist` | Built SPA directory. |
| `TINSLEY_BLUEPRINT_OWNER_PASSWORD` | unset | Optional bootstrap password for the `owner` account when no `admins.json` exists. Do not commit or log it. |
| `TINSLEY_BLUEPRINT_GATE_PORT` / `HTTP_PORT` | `41000` / `8080` | Game service ports probed and supervised. |
| `TINSLEY_BLUEPRINT_RECORDER_GATE_PORT` / `RECORDER_HTTP_PORT` | `40000` / `18080` | Recorder ports. |
| `TINSLEY_BLUEPRINT_GATEWAY_BIN` / `RECORDER_BIN` | `target/release/tinsley-server.exe` | Binaries used by service control. |
| `TINSLEY_BLUEPRINT_DISABLE_SYS_PROBE` | unset | Set to skip native system metrics sampling (metrics stay unavailable rather than estimated). |
| `TINSLEY_BLUEPRINT_ENVIRONMENT` | `isolated` | Environment indicator: `isolated`, `staging` or `live` (case-insensitive; invalid values warn and fall back to `isolated`). |

The server reads Blueprint files from `<TINSLEY_DATA_DIR>/blueprint/`. In production the
Blueprint backend and game server should point at the same data directory.

## State files under `<data_dir>/blueprint/`

| File | Writer | Notes |
|---|---|---|
| `admins.json`, `.bak` | Blueprint | Account records (password hash), roles, Developer Mode flag. Atomic writes + backup. |
| `audit.jsonl` | Blueprint | Append-only audit entries. Secrets excluded before write. |
| `mail.json` | Blueprint | Admin mail batches and per-account/broadcast entries (schema 1 or 2 with recipient snapshots); read by gateway at login/list/claim. |
| `mail_deliveries.json` | Blueprint | Mail batch history and send metadata; claim status in the API is derived from per-account server mail state. |
| `welcome_mail.json` | Blueprint | Welcome Mail enabled flag, active immutable template snapshot, drafts, revisions and activation audit metadata. |
| `welcome_deliveries.json` | tinsley-server | Welcome entitlement and delivery ledger (schema 1); immutable snapshot per delivery with `claimed_at_ms`; once per account. |
| `sessions.json` | tinsley-server | Live session registry (`schema:1`, gateway pid, entries with account/role/map/timestamps), throttled updates, removed on disconnect. |
| `reward_policy.json` | Blueprint | Policy store (`schema:1`, `current`, `history`) read by server reward hooks. |
| `economy_profiles.json`, `economy_active.json` | Blueprint | Versioned profiles and active supported overrides read by server `stamina_config()`. |
| `service_lifecycle.json` | Blueprint | Observed/desired service state used by Overview and Services. |
| `catalog_enrichment.json`, `metadata.json`, `assets/` | tools/operator | Enrichment data (`tools/blueprint/extract_catalog.py`), resolved authored names/objectives/currencies/locations (`tools/blueprint/extract_metadata.py`), canonical entities `entities.json` (`tools/blueprint/extract_catalog.py`) and local icons/portraits (`tools/blueprint/extract_icons.py`; 826 PNG + 224 private WebP fills, gitignored runtime assets). |
| `metrics_history.jsonl` | Blueprint | Bounded 15-second telemetry samples (CPU, memory, online players, gateway latency); 12 h retention. |

Per-account server files outside `blueprint/` include authoritative mail state
`mail_<account>.json` (`claimed`, `deleted`, `delivered`, `read`), plus account progression,
bag, roster, achievements, collections, guide/world state and mail/Welcome read models.
Blueprint reads these for dossiers and derives mail claim status from them; it does not
write `mail_<account>.json` or `welcome_deliveries.json`.

`catalog_enrichment.json` and `metadata.json` are committed explicitly
(`git add -f data/blueprint/catalog_enrichment.json data/blueprint/metadata.json`) because
the rest of `data/` is gitignored runtime state. Artwork under `data/blueprint/assets/` and
`data/blueprint/brand/` remains local-only and is never committed.

## Startup and operations

Build and run (local, isolated example):

```bash
# 1. Build workspace binaries (or use release target)
cargo build --release --workspace

# 2. Start the game server as usual (private test server). Blueprint is optional.

# 3. Start Blueprint against the same data directory
TINSLEY_DATA_DIR=data \
TINSLEY_BLUEPRINT_DATA_DIR=data/blueprint \
TINSLEY_BLUEPRINT_PORT=8787 \
TINSLEY_BLUEPRINT_OWNER_PASSWORD='<set-in-environment>' \
  target/release/tinsley-blueprint.exe
```

Open `http://127.0.0.1:8787/`. On a fresh state directory Blueprint creates the `owner`
account using `TINSLEY_BLUEPRINT_OWNER_PASSWORD` when set. Without that variable a random
24-character password is generated and written once to
`<bp_dir>/bootstrap-owner-password.txt`. Sign in, change the password in Settings, and
delete the bootstrap file afterwards. The bootstrap file is runtime state under `data/`
and must never be committed.

Rules for safe operation:

- Developer Mode edits, archive clone/restore, and checkpoint creation require the game
  gateway and recorder gateway to be stopped; Blueprint shows which process blocks the
  action. Always stop services through the Services page or the existing deploy script.
- Restore always creates a pre-restore checkpoint first. Clone targets must be valid
  account names.
- Reward policy and economy changes apply only to future grants; already-claimed rewards
  and drop probabilities/gacha rates are never touched.
- Service control only targets PIDs listening on the configured repository ports and
  verifies executable ownership (exact configured binary plus creation time for tracked
  children) before stopping. Port/process/telemetry reads use native Win32 APIs; remaining
  subprocesses (`git` build metadata, service children) use `CREATE_NO_WINDOW` and bounded
  timeouts.
- `data/` and `blueprint/` state are gitignored; never commit operator state, checkpoints
  or passwords.

## Related documents

- `docs/blueprint/API-CONTRACT.md`: endpoint and payload contract.
- `docs/blueprint/SECURITY-MODEL.md`: auth, CSRF, RBAC, safe mutations, service control,
  secret handling, known constraints.
- `docs/blueprint/REWARD-POLICY-AND-ECONOMY.md`: shared policy semantics, applied versus
  preview-only reward sources, Vitality economy override scope.
- `docs/blueprint/ASSET-PROVENANCE.md`: catalog enrichment methods, coverage, icon status.
- `docs/blueprint/VERIFICATION.md`: exact test, build, browser, sweep and cross-process evidence.
- `docs/blueprint/FINAL-HARDENING-AND-ACCEPTANCE.md`: final hardening, semantic enrichment,
  Impeccable polish, sustained runtime verification and acceptance handover.
- `docs/blueprint/FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md`: canonical entities, Welcome Mail,
  reward validation, lifecycle and provenance.
- `docs/blueprint/VISUAL-REGRESSION-AND-UX-RESTORATION.md`: Gilded Workshop restoration,
  Epiphany overlay, Implements Sets and unified selector.
- `docs/blueprint/FINAL-BUG-FIX-AND-POLISH.md`: metadata accuracy, set artwork, selector
  and Welcome Mail polish.
- `docs/blueprint/FINAL-REAL-CLIENT-CORRECTIONS.md`: SP-001 to SP-010 real-client
  corrections, reward pipeline, recipient snapshots and hardening.
- `docs/blueprint/FINAL-CLAIM-STATE-CORRECTION.md`: mail pagination and claim-state root
  cause, `8a7bf93` server correction and owner verification addendum.
- `docs/blueprint/ACCEPTANCE-ENVIRONMENT-HARDENING.md`: isolated stage preparation,
  preflight, pak-key failure record and stage hygiene.
- `docs/blueprint/FINAL-ACCEPTANCE-RECORD.md`: final acceptance session evidence,
  capture reconstruction and chain of custody.
- `docs/blueprint/PHASE-II-CLOSURE.md`: owner acceptance, verification taxonomy, final
  sweep, limitations, technical debt and release/tag recommendation.
- `docs/architecture/PHASE-III-HANDOVER.md`: persistence architecture, transactions,
  concurrency, recovery, account/inventory/currency/character/mail/reward state and
  migration requirements for Phase III.
- `docs/blueprint/PHASE-II-CHECKLIST.md`: scope and closure checklist.
- `docs/blueprint/GILDED-WORKSHOP-DESIGN.md`, `GILDED-WORKSHOP-VERIFICATION.md`,
  `UI-REFINEMENT-BRIEF.md`, `catalog-description-audit.md`: design and content audits.
- Local-only visual evidence: `docs/blueprint/screenshots/` (gitignored, excluded from
  distribution because captures include private catalog/character artwork).
- `docs/architecture/PHASE-II-AUDIT.md` and `ARCHITECTURE-DECISIONS.md`: baseline audit and
  ADRs (`docs/ARCHITECTURE-INDEX.md` is the current module map).


## Final acceptance corrections (Phase II closure)

See `FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md` for the complete record of the
final owner review milestone: canonical entity catalog (1,922 entities from
3,511 raw records), unified selector, backend reward validation, Welcome Mail
automatic onboarding, rarity/status tokens, Quest Inspector prioritization,
service lifecycle states, embedded build provenance and patch-aware metadata
drift tooling. Key new endpoints and fields are listed in `API-CONTRACT.md`;
new verification evidence is in `VERIFICATION.md`.

Phase II was accepted by the owner on 2026-12-28 after final real-client verification;
Phase III (persistence and core architecture) has not been started. Blueprint remains an
isolated operator tool on the accepted stages and has not been deployed against the live
protected server.


## Visual regression restoration and unified workflows

See `VISUAL-REGRESSION-AND-UX-RESTORATION.md` for the corrective pass after
owner rejection of the canonical catalog frontend: restored Gilded Workshop
art-first cards, Epiphany hover/focus/touch overlay, Implements Sets explorer
with combined statistics and full-set handoff, unified canonical Sparrow Post
attachment workspace and shared selector integration across Catalog, Sparrow,
Welcome Mail, Rewards & Economy, Developer Mode and Implement Set Explorer.
The approved Gilded Workshop identity and all Phase II backend behaviour are
preserved.


## Final bugfix, metadata accuracy and UI polish

See `FINAL-BUG-FIX-AND-POLISH.md` and `catalog-description-audit.json` for the
final correction pass: Epiphany overlay interaction fixes, verified equipment
member artwork with restrained set-card rotation and 2x2 set headers, set
rarity ranges, centralized description resolver with unit/plural validation,
explicit authored set-effect conflicts, collapsed selector technical details,
simplified character configuration, themed Welcome Mail controls and shared
postcard preview.


## Phase II closure status

- Phase II is accepted by the owner on 2026-12-28.
- Accepted implementation commit: `8a7bf93` (server claim-state correction on top of
  `b574497` with docs `246a161`); documentation before this closure: `b038605`.
- Closure documentation: `FINAL-ACCEPTANCE-RECORD.md`, `PHASE-II-CLOSURE.md`,
  `FINAL-CLAIM-STATE-CORRECTION.md` addendum, `VERIFICATION.md` closure section,
  `PROTOCOL.md` mail contract, ADR-011 to ADR-014 in
  `docs/architecture/ARCHITECTURE-DECISIONS.md`.
- Phase III foundation: `docs/architecture/PHASE-III-HANDOVER.md`. Phase III has not
  started.
- Nothing has been pushed, merged, deployed, or tagged; recommended tag
  `phase-ii-accepted-8a7bf93` is recorded in `PHASE-II-CLOSURE.md`.
- Approved Gilded Workshop visual implementation, continued-scroll attachment selector,
  Service Ledger layout, and all previously accepted behaviors are preserved.

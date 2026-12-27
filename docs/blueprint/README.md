# BLUEPRINT - Tinsley Administration Suite

> Engineer your own world.

BLUEPRINT is the Phase II administration suite for the Tinsley private server: a separate
Rust backend (`crates/tinsley-blueprint`), a React/TypeScript web interface served from the
same process, and a shared pure-Rust policy crate (`crates/tinsley-policy`). It gives the
owner server administration, Game Master operations, reward/economy balancing, and
development diagnostics in one authenticated application.

Status: implemented on branch `feature/phase-ii-blueprint`. The verified pre-Blueprint
server (`7779935`, server sha `de527f7a...`) remains the binary serving the private gameplay
server. Blueprint itself reads the same `data/` directory and was verified on isolated
ports against isolated data stages. See `VERIFICATION.md` for evidence.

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
| Overview | Real service health (netstat + TCP/HTTP probes), 15 s persisted metrics history with real SVG charts (nulls shown as gaps), account count, build/dataset posture, recorder stats, recent audit activity. Unavailable metrics are reported as null, never estimated. |
| Players | Real saves discovered from `prog_<account>.json` / `progress_<account>.json`: progression summary, roster, team, bag, mail state, quest summary, account dossier. |
| Developer Mode | Elevated owner/admin only; requires both game and recorder gateways stopped; typed confirmation; automatic checkpoint; audit entry. Operations: edit bag items and wallet via `/api/players/{account}/dev/items` and `/dev/wallet`. |
| Game Catalog | All 3,486 authored items plus 25 character entries (3,511 total) with names/descriptions/rarity/category from local enrichment and real extracted icons/portraits on 2,278 entries (824 validated PNGs from UE5 Zen textures; 64.9% coverage); wrapping category rail, rarity tiers, optional variant grouping, grid/list views, server-side search/filters/sort/numbered pagination; explicit fallback tile when no extracted icon exists. |
| Sparrow Post | Admin mail composer with recipient selector, catalog attachments, preview, typed confirmation, audit, delivery history and per-recipient claim status. Sends land in `blueprint/mail.json` and are delivered by the real in-game mailbox protocol. |
| Quest Inspector | Read-only inspection of an account's current main task, steps, actions, conditions and compatibility evidence; JSON copy/export. |
| Rewards & Economy | Versioned reward policy editor with explicit active-vs-draft state, non-mutating draft preview, danger-zone reset, plus economy profiles for supported Vitality overrides; see `REWARD-POLICY-AND-ECONOMY.md`. |
| Clockwork | Service status, real historical CPU/memory/online/latency charts, bounded secret-redacted log tails per service (`blueprint`, `gateway`, `recorder`, `server`), diagnostic export. |
| Archive | Checkpoint list/inspect/verify/create/clone/restore under `data/checkpoints`; mutations require both gateways stopped and typed confirmation. Protected checkpoints are read-only immutable clone sources; restore always creates a pre-restore checkpoint. |
| Foundry | Build posture, dataset integrity, compatibility report summary, blocker registry, recordings inventory, diagnostic bundle export. |
| Services & Builds | Start/stop/restart owned game services (confirmed, audited, PID/port scoped), recorded build posture. |
| Audit Log | Append-only `blueprint/audit.jsonl`, filterable, secret fields excluded server-side. |
| Settings & Admins | Owner/admin management, password change, own password, capability matrix. |

Capabilities marked unavailable by the backend (`/api/capabilities`) are never rendered as
working controls: account creation, password reset, kick, ban, unban, build deployment and
rollback, economy scheduling. Blueprint roles: `owner`, `admin`, `gm`, `readonly`.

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
   |-- api_archive.rs / services.rs / api_monitor.rs / api_foundry.rs / api_quests.rs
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
| `TINSLEY_BLUEPRINT_DISABLE_SYS_PROBE` | unset | Set to skip the PowerShell CPU/memory sample. |
| `TINSLEY_BLUEPRINT_ENVIRONMENT` | `isolated` | Environment indicator: `isolated`, `staging` or `live` (case-insensitive; invalid values warn and fall back to `isolated`). |

The server reads Blueprint files from `<TINSLEY_DATA_DIR>/blueprint/`. In production the
Blueprint backend and game server should point at the same data directory.

## State files under `<data_dir>/blueprint/`

| File | Writer | Notes |
|---|---|---|
| `admins.json`, `.bak` | Blueprint | Account records (password hash), roles, Developer Mode flag. Atomic writes + backup. |
| `audit.jsonl` | Blueprint | Append-only audit entries. Secrets excluded before write. |
| `mail.json` | Blueprint | Admin mail batches and per-account/broadcast entries; read by gateway at login/list/claim. |
| `sessions.json` | tinsley-server | Live session registry (`schema:1`, gateway pid, entries with account/role/map/timestamps), throttled updates, removed on disconnect. |
| `reward_policy.json` | Blueprint | Policy store (`schema:1`, `current`, `history`) read by server reward hooks. |
| `economy_profiles.json`, `economy_active.json` | Blueprint | Versioned profiles and active supported overrides read by server `stamina_config()`. |
| `catalog_enrichment.json`, `assets/` | tools/operator | Enrichment data (`tools/blueprint/extract_catalog.py`) and extracted icons/portraits (`tools/blueprint/extract_icons.py`, 824 PNGs / 119.2 MiB, local gitignored runtime assets). |
| `metrics_history.jsonl` | Blueprint | Bounded 15-second telemetry samples (CPU, memory, online players, gateway latency); 12 h retention. |

`catalog_enrichment.json` is committed explicitly (`git add -f data/blueprint/catalog_enrichment.json`)
because the rest of `data/` is gitignored runtime state.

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
  verifies executable ownership before stopping.
- `data/` and `blueprint/` state are gitignored; never commit operator state, checkpoints
  or passwords.

## Related documents

- `docs/blueprint/API-CONTRACT.md`: endpoint and payload contract.
- `docs/blueprint/SECURITY-MODEL.md`: auth, CSRF, RBAC, safe mutations, service control,
  secret handling, known constraints.
- `docs/blueprint/REWARD-POLICY-AND-ECONOMY.md`: shared policy semantics, applied versus
  preview-only reward sources, Vitality economy override scope.
- `docs/blueprint/ASSET-PROVENANCE.md`: catalog enrichment methods, coverage, icon status.
- `docs/blueprint/VERIFICATION.md`: exact test, build, browser and cross-process evidence.
- `docs/architecture/PHASE-II-AUDIT.md` and `ARCHITECTURE-DECISIONS.md`: baseline audit and
  ADRs.

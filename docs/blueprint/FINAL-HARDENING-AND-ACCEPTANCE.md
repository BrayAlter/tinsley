# BLUEPRINT — Final Hardening, Semantic Enrichment & Acceptance

Date: 2026-12-27
Branch: `feature/phase-ii-blueprint`
Implementation commit: `04a837b` (`04a837b0609392727208981b021c3cc4ad73ee9f`)
Base approved redesign commit: `2d4320a`
Protected pre-Blueprint baseline (untouched): tag `pre-blueprint-verified-7779935`, code `a115068`, live binary serving `7779935`.

> TINSLEY — The World. / BLUEPRINT — The Architect. / Engineer your own world.

## 1. Executive summary

This pass finalized BLUEPRINT for owner acceptance without widening its scope: recurring
Windows console windows were removed at the root cause, game identifiers were replaced by
resolved Silver Palace terminology built from local authored tables, telemetry ownership and
offline states were made explicit, service lifecycle control was hardened and exercised
against an isolated owned game server, the sidebar branding overflow was corrected, and the
whole suite was audited at element level across 104 route/viewport combinations.

- Rust workspace: **312 passed, 0 failed** in both debug and release profiles.
- Frontend: `npx tsc --noEmit` exit 0; `npm run build` exit 0.
- Layout/runtime audit: **104 checks (13 routes × 8 widths), 0 overflow leaks, 0 clipped
  text, 0 runtime JS errors**.
- Sustained isolated runtime test: **106.7 s**, **0 visible console windows**, **0
  PowerShell/netstat/taskkill processes**, **1 sampler worker**, accurate telemetry across
  start/restart/stop transitions, clean shutdown with **0 remaining children**.
- Semantic metadata: 661/910 quest names, 822/910 categories, 3,516/5,940 step objectives,
  3,701/6,915 action descriptions, 9/14 currencies named (14/14 item-mapped), 12/186 maps
  named, from a deterministic SHA-256-pinned local artifact.
- Gameplay compatibility: full isolated **910-quest sweep passed with 807 passed,
  45 not drivable, 58 not eligible, 0 failed**, matching the protected pre-Blueprint
  baseline; audit 648 natural, 159 fixture-assisted, 103 evidence-blocked, 0 unverified.
- Asset coverage preserved: **3,019 / 3,511 (86.0%)** with verified local artwork; 492
  explicit fallbacks; no fabricated art.
- Nothing was deployed to the shared private server; tester checkpoints and the live
  `7779935` binary were not touched.

## 2. Windows runtime investigation — recurring CMD windows

### 2.1 Root cause (code evidence)

Before this pass Blueprint's monitoring path spawned console-subsystem programs without
creation flags on a short cadence:

- `services.rs::run_ps()` launched `powershell -NoProfile -NonInteractive -Command …` for
  CPU/memory sampling; `ports_pids()` launched `netstat -ano`; `process_info` and
  `stop_service` used PowerShell/`taskkill /PID /F`.
- `lib.rs::compute_build()` launched `git` at startup.
- `system_metrics()` sat behind a process-wide 5 s cache; `spawn_sampler` ticked every
  `SAMPLE_INTERVAL_SECONDS = 15`; the UI polls overview/status/services/clockwork. Every
  probe therefore created visible console children every few seconds while any Blueprint
  process lived.
- The isolated QA Blueprint instance was detached from Hermes and survived Hermes restarts,
  so the console windows continued after restarting Hermes until the PC was restarted. No
  duplicate sampler worker was found in the code, but the sampler had no cancellation path
  and no idempotent start guard.

This matched the observation: short-lived `powershell.exe`/`netstat.exe`/`taskkill.exe`
children owned by a detached Blueprint process, recurring at the polling/sampling cadence.

### 2.2 Implementation

- **Native Windows probes** — new `crates/tinsley-blueprint/src/winprobe.rs` uses
  `windows-sys` (0.61.2) directly: Toolhelp32 process enumeration, `OpenProcess` +
  `QueryFullProcessImageNameW` + `GetProcessTimes` + `GetProcessMemoryInfo` for process
  info/metrics, `GetExtendedTcpTable` for port → PID ownership, `GetSystemTimes` +
  `GlobalMemoryStatusEx` for host CPU/memory, and `TerminateProcess` for owned service
  control. No PowerShell, netstat or taskkill invocation remains.
- **Parallel, bounded service probes** — `collect_services` probes all four endpoints with
  `tokio::join!`; TCP probe timeout 200 ms, HTTP `/server_info` probe 450 ms. Offline
  Overview/Status/Services latency dropped from ~1.8 s / ~1.5 s to ~0.4–0.5 s (measured
  below). Overview derives gateway reachability from the collected service list instead
  of an extra sequential probe.
- **Remaining subprocesses** — `git` build metadata (`lib.rs::git_out`) and owned service
  start (`services.rs::start_service`) use `CREATE_NO_WINDOW`; service start writes bounded
  logs under `<bp_dir>/logs/` and has no interactive console.
- **Sampler lifecycle** — `spawn_sampler(state, shutdown: watch::Receiver<bool>)` guards
  single-worker creation with `sampler_running.compare_exchange(false, true, …)` and exits
  via `tokio::select!` on the shutdown channel; `main.rs` signals shutdown inside
  `with_graceful_shutdown` and waits up to 3 s for the sampler before cleaning up.
- **Owned-child cleanup** — `cleanup_on_shutdown` terminates only children started by this
  Blueprint process in the isolated environment; live/staging services stay up. Service
  control is serialized, refuses duplicate starts, and verifies the exact configured
  binary; tracked children are additionally checked by PID + creation time.
- **Runtime test defect fixed** — `winprobe::terminate` opened the process without
  `SYNCHRONIZE`, so `WaitForSingleObject` returned failure even after `TerminateProcess`
  succeeded, making every restart report a false 10 s timeout. The handle now requests
  `PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE`; restart/stop
  complete cleanly. Termination wait is bounded at 10 s and port release polling at 5 s.
- QA launchers use `DETACHED_PROCESS` and stop the exact process tree; no QA server is left
  running after this pass.

## 3. Semantic metadata architecture

### 3.1 Design

A single read-only resolution layer serves every module; labels are not hardcoded in
components:

- `tools/blueprint/extract_metadata.py` deterministically builds
  `data/blueprint/metadata.json` (schema 1, 1,042,628 bytes, SHA-256
  `73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`) from local authored
  tables only. Re-running to a separate output reproduced the same SHA-256 byte-for-byte.
- `metadata.rs` loads it once at startup from `<data_dir>/blueprint/metadata.json` (or the
  repo data path); values missing from authored data remain `None`/`null`. Authored `name`
  fields in `tasks.json`/`map_teams.json` are a secondary fallback only.
- `semantic.rs` provides quest/step/objective/currency/location/terminology resolution and
  accounting helpers; no writes to player progression.
- `GET /api/metadata` exposes coverage, terminology, categories, currencies and source
  provenance. Players, Player Dossier, Quest Inspector, Overview, Rewards & Economy,
  Clockwork and Developer surfaces consume the resolved fields; technical IDs remain
  visible as secondary labels/mono metadata.

### 3.2 Sources and method

13 source groups with per-file row count and SHA-256 are recorded inside the artifact:
22 tables extracted into gitignored `recon/tables_meta/` from the local client paks using
the project's own repak tooling (`c_tasktaskuitable`, `c_tasktaskuitable_poi`,
`c_tasktypeuitable`, `c_tasksetuitable`, `c_taskstepuitable`, `c_taskstepuitable_poi`,
`c_taskactionsuitable`, `c_moneytable`, `p_moneytable`, `c_regiontable`, `p_regiontable`,
`p_subregiontable`, `c_maptable`, `c_mapconfigtable`, `p_mapconfigtable` and related
task/collection tables) plus `recon/tables/c_en.data` (28,429 localization rows,
SHA-256 `844c7f07…`). Generic protobuf wire decoding was used; missing, empty,
markup-bearing or placeholder text is discarded, never invented. Money types map through
`c_moneytable + p_moneytable` (not by guessing that money type = item id). Maps resolve
through `p_mapdatatable` to region/subregion names and explicit kind labels.

### 3.3 Before and after coverage

| Domain | Before | After |
|---|---|---|
| Quest titles | Technical `Task #41012` / IDs only | 661/910 named, 822/910 categorized (10 categories), 647 descriptions, 410 with area; unresolved keep `Quest #<id>` |
| Objectives | Raw step/action IDs | 3,516/5,940 referenced steps with authored objective text (actions first, then step operation text; de-duplicated) |
| Actions | Numeric action IDs/target codes | 3,701/6,915 referenced actions with authored descriptions; action IDs remain secondary |
| Currencies | `Money Type 1/3/7/16/17` | 9/14 named (`Ounce`, `Philosopher's Stone`, `Reactor Crystal`, `Stock`, `Mind Shard`, `Mind Grain`, `Antique Coin`, `Glory Coin`, `Cognito Sand`); 14/14 item-mapped with verified catalog icons; types 8–12 keep explicit `Money type N` fallback |
| Maps / locations | `#100001001001` | 12/186 named (kinds: 96 world, 63 dungeon, 25 instance, 1 quest, 1 character creation); map `100001001001` → `Riverside, Morgue Street` (world map) |
| Character identity | Shared id, catalog lookup missing portrait | Active team leader resolved from team data and labelled separately from owned roster; verifies portrait URL from the character record (`character_1001.png` for Munin `#1001`), roster/team distinguished |
| Terminology | `Level`, `Stamina`, `basis prefix` | `Reputation Level` (c_en verified), `Vitality` (c_en verified), `World Level` kept with explicit unverified note, `Reputation EXP` derived; heuristic classes `tester` / `synthetic` / `unknown` / `player` with readable bases and non-authoritative disclosure |

Worked tester5 examples now rendered: main cursor `41012` → **The First Step to Becoming an
Acquaintance** (`Business Expansion`, Completed, description resolved); completed cursor no
longer labelled Active; tracked `31017` → **Doctor's Orders** (Anecdote Quest) objective
**Go to The Corner Clinic**; tracked `99991` → **Raise Reputation** (Major Cases) with
authored objectives; active POI `11111803` → **Lighting Recalibration**; wallet type 1 →
**Ounce** 389,510, type 3 → **Reactor Crystal** 1,503, type 7 → **Mind Shard** 21,
type 16 → **Mind Grain** 225, type 17 → **Antique Coin** 17,480; map →
**Riverside, Morgue Street**.

### 3.4 Remaining unresolved mappings

- 249/910 task ids have no authored title in the local UI task tables; 2,424/5,940
  referenced steps and 3,214/6,915 actions have no authored objective/description text in
  the available tables; these keep explicit technical fallbacks.
- Currency types 8–12 have no `c_en` name (keep `Money type N`).
- 174/186 map ids have no authored display name (kinds remain known where table data
  exists; unresolved keep `Location #<id>` / `Map #<id>` technically labelled).
- Some authored descriptions retain raw `[0]%`/`{0}` placeholders. They are shown verbatim
  and not substituted because parameter values are not verified.
- No mapping was inferred from superficial name similarity or fabricated.

## 4. Telemetry accuracy, account classification, reward preview, service lifecycle

- **Telemetry ownership:** `MetricSample`/history now distinguishes `game_server_process`
  (`tinsley-server.exe`; legacy `cpu_percent`/`memory_mb` remain this group),
  `blueprint_process` (`tinsley-blueprint.exe`), and `host` (host-wide CPU/memory).
  Overview has eight instruments (4×2): Online players, Registered accounts, Services
  healthy, Blueprint uptime, Blueprint process, Game server process, Last sample, Host.
- **Current vs historical:** each chart shows only the latest sample as current; when the
  latest sample is null it displays `Unavailable now` in amber and a separate
  `Last valid measurement: … at …` line; history keeps real gaps, never back-filled.
  Gateway latency is labelled **Gateway TCP probe** and documented as a loopback TCP
  connect probe, not player network latency. Offline services show null, not stale values.
- **Account classification:** heuristic classes and counts are explicit and filterable:
  in the isolated staged copy of the save registry (111 accounts) 5 tester, 97 synthetic,
  9 unclassified/unknown, 0 regular player (the registry copy includes many automated-test
  accounts; heuristics are labelled non-authoritative and `account_class_basis` is a
  readable explanation). No account was modified, deleted or reset.
- **Reward preview safety:** draft preview is non-mutating and uses the shared engine.
  Browser verification with unsaved draft `item_multiplier = 1.5`, source `quest`, base
  reward `Bronze Key of Acquaintance #11500003`: preview showed `Evaluated with unsaved
  draft`, `Active saved: v1`, original 1 item → effective ×1.5 → calculated 2 items, final
  `×2`, read-only footer; after the test `/api/rewards/policy` still reported version 1
  with `item_multiplier 1.0`. Protected items stayed held/×1 in an earlier preview run.
- **Service lifecycle (isolated):** enabled Developer Mode on QA, started `game_gateway`
  (owned child `tinsley-server.exe`), observed `ownership: blueprint_child`, `owned: true`,
  matching PID; duplicate start refused with HTTP 409; restart succeeded with a new PID and
  ownership retained; stop freed port 49100 and removed the child. Blueprint stayed
  accessible while the game server was stopped (overview/status/polling continued 200).
  Game-server CPU/memory and gateway listening state transitioned from null/false to
  measured/true and back to null/false; history retained last-valid timestamps.

## 5. Sidebar branding layout defect

**Root cause:** the expanded sidebar is 252 px wide with 1 px border and 20 px horizontal
padding, a 42 px emblem and 14 px gap, leaving only ~154 px for a non-wrapping text lockup.
`BLUEPRINT` at 26 px/0.12em tracking was ~162 px and the 27-character single-line subtitle
at 9.5 px/0.16em tracking needed ~200 px; overflow was painted into the adjacent top bar
because there was no wrapping or containment. A document-level horizontal-overflow check
did not catch it because the sidebar itself clips/page width was unchanged.

**Resolution:** shared branding component sizing changed proportionally — 36 px emblem,
16 px horizontal padding, 11 px gap, 24 px/0.12em wordmark, 9.5 px/0.065em subtitle with
balanced wrapping allowed and `max-width: 100%`; no `overflow: hidden` masking and no
sidebar widening. Measured at 1440×1000: sidebar 0–252 px; emblem 16–52 px; text lockup
63–228.45 px (165.45 px wide); subtitle scrollWidth = clientWidth = 165 px, single line,
no clipping/truncation; right breathing room ~23.5 px to the sidebar edge. Collapsed
sidebar keeps the emblem-only variant; mobile drawer keeps the complete lockup (measured
drawer nav fits, see §7). During the mobile drawer audit an unrelated root cause was also
fixed: `--w-rail` was undefined, making the intended dark rail background transparent and
letting content bleed through the drawer; an opaque Deep Navy background is now set.

Before/after crops (local-only, excluded from Git):
`docs/blueprint/screenshots/sidebar-branding-before.png` (old `after-overview.webp` from
`2d4320a` cropped to the same region; subtitle suffix “TE” visibly crosses the boundary)
and `docs/blueprint/screenshots/sidebar-branding-after.png` (new capture; all text inside
the rail). Expanded: `overview.png`; collapsed: `sidebar-collapsed.png`.

## 6. Impeccable design audit and UI/UX improvements

The installed Impeccable skill was used with rendered screenshots/vision review plus DOM
measurement. Improvements implemented this pass (no major redesign, palette/identity
preserved):

- Readability: currency names promoted to 12.5 px sans primary labels with 40 px verified
  icons; resolved long quest names moved from condensed display type at card size to
  readable 14 px sans; active quest strip stacked (label/title/objective/technical IDs)
  instead of one cramped line; secondary metadata contrast and label sizes raised; tiny
  heuristic bases rewritten as readable sentences; `basis prefix` removed from the UI.
- Quest truthfulness: completed main cursor shows `Final objective` and `Last recorded`
  step instead of `Current`; completed vs active/tracked/accepted are separate lists;
  location chip no longer duplicated when area equals resolved location; technical IDs
  remain under `Technical quest identifiers`/mono secondary labels.
- Character identity: dossier portrait now loads (`character_1001.png`, 256×256) and
  caption/label read `Active team leader`; owned roster cards use the character record's
  verified portrait and name; the portrait is eager-loaded for above-the-fold clarity.
- Overview/Clockwork: 8-card 4×2 instrument grid, explicit unavailable amber state,
  `Last sample` instrument, chart status no longer wraps awkwardly, last-valid detail line,
  host/game/Blueprint process labels, ownership shown in service ledger/topology.
- Rewards: preview flow summary counts total units (1 → 2) and final header shows units +
  reward lines, matching the per-item ×1.5→×2 calculation; draft/saved/read-only states
  remain distinct.
- Mobile: opaque drawer background, footer clearance/padding so `Settings & Admins` is
  fully reachable, page scroll lock while drawer open, wrapped dossier tabs so all five
  tabs are visible, portrait caption wrapping, touch-target min-height on dossier actions.
- Sidebar: proportional lockup sizing and wrapping described in §5.

## 7. Responsive and element-level overflow verification

Isolated QA instance served the built frontend on `127.0.0.1:18798` with staged data
(copy of authored JSONs, QA state directory, isolated ports 49100–49103; live 41000/8080
and recorder 40000/18080 untouched). CSS transitions/animations were disabled for
deterministic geometry in the backgrounded browser session; this is a QA harness setting,
not an application change.

- Routes: Overview, Players, Player dossier `tester5`, Game Catalog, Sparrow Post,
  Rewards & Economy, Quest Inspector `tester5`, Clockwork, Archive, Foundry, Services &
  Builds, Audit Log, Settings & Admins (13 routes).
- Widths: 1920×1080, 1440×1000, 1280×900, 1024×768, 768×1024, 390×844, plus 1152×900 and
  960×800 as effective widths for 125%/150% zoom at 1440.
- Result: **104 route/viewport checks — 0 document horizontal overflow, 0 elements leaking
  outside viewport or non-scrollable containers, 0 clipped text nodes, 0 captured runtime
  JS errors.**
- Mobile specifics: dossier tab strip scrollWidth = clientWidth = 348 px (5 tabs, last
  right edge 364 px < 390); drawer nav content 682 px within 681 px scroll area, last item
  bottom 711.9 px < footer top 768.7 px (fully reachable), body overflow hidden while open,
  opaque sidebar background confirmed; no horizontal page overflow at 390 px.

Local-only screenshots (gitignored; restricted artwork never committed):
`login.png`, `overview.png`, `sidebar-branding-before.png`, `sidebar-branding-after.png`,
`sidebar-collapsed.png`, `players-list.png`, `player-dossier.png`, `catalog.png`,
`quests.png`, `sparrow.png`, `rewards-draft-preview.png`, `clockwork.png`, `services.png`,
`mobile-player-dossier.png`, `mobile-navigation.png`.

## 8. Security and data-integrity verification

- Existing auth/RBAC/CSRF/Developer Mode/confirmation/offline-gating/checkpoint/audit
  tests remain green (auth_security 9, ops_api 6, data_api 9, refinements_api 7).
- Metadata layer is read-only: no player progression files are written by
  `metadata.rs`/`semantic.rs`; semantic tests run against a read-only reading of the
  tester5 fixture.
- Draft preview created no policy version, no audit mutation and no player-state change;
  saved version verified unchanged after the browser preview session.
- Service control requires owner/admin + Developer Mode + exact confirm token; only exact
  configured-binary PIDs (and tracked creation-time matches) can be terminated; no
  arbitrary command execution was added.
- Public branding endpoints remain allowlisted; catalog assets remain authenticated.
- Screenshots containing restricted artwork were removed from tracked docs and excluded
  via `.gitignore`; external provenance manifest remains local-only.
- Diagnostic/log export redaction and bounded log behavior were not weakened.
- Protected baseline binaries, tester checkpoints and shared server state were not
  accessed, reset or modified.

## 9. Regression results

### 9.1 Backend and frontend

- `cargo test --workspace` (debug): exit 0 — **312 passed, 0 failed**: Blueprint 9 unit +
  9 auth_security + 9 data_api + 6 ops_api + 7 refinements_api + 3 semantic_metadata;
  tinsley-policy 12; tinsley-server 257; tinsley-tools 0.
- `cargo test --workspace --release`: exit 0 — same **312 passed, 0 failed**.
- `cargo build --workspace --release --bins`: exit 0. Release binaries:
  `tinsley-blueprint.exe` SHA-256
  `6fe58d7afe56a78eb0b37868de12984b790e01c757d641cc96a3fe77b3ec2e34`, `tinsley-server.exe`
  SHA-256 `2466bf72485a9903a2ee355b78a042ce4f32294cd1f9c9649008e28a77b4340b`,
  `tinsley-tools.exe` (3 binaries present).
- `npx tsc --noEmit` in `crates/tinsley-blueprint/web`: exit 0.
- `npm run build`: exit 0; only Vite's >500 kB chunk advisory. Dist updated and committed.
- Cross-process integration `python tools/blueprint/test_blueprint_integration.py`:
  exit 0; all checks true — pinned stage digest
  `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`, SPA 200,
  login 200, player discovered, mail preview errors `[]`, mail send batch with id 1000,
  `SC_MAIL_RECV_ALL` reply `120901020304050607e807`, claim recorded once, attachment
  granted once and not duplicated, session registry seen then cleared (online count 1),
  policy PUT version 2 schema 1.
- Metadata regeneration: deterministic, SHA-256 identical
  `73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`.

### 9.2 Sustained Windows runtime test

Environment: isolated QA Blueprint on `127.0.0.1:18798`, gateways 49100–49103, staged
data, `DETACHED_PROCESS` launcher; own native Python Win32 tracker (Toolhelp32 + EnumWindows)
sampling every 0.5 s, API polling throughout.

- Duration: **106.7 s** (≈7 sampler intervals); QA stayed alive throughout; login/API
  healthy while game server was stopped.
- Visible console windows created: **0** (no `ConsoleWindowClass` /
  `CASCADIA_HOSTING_WINDOW_CLASS` visible windows). Unrelated desktop windows were ignored.
- PowerShell/pwsh/netstat/taskkill/cmd/wscript/cscript: **0 new processes**.
- Owned children observed: only the two expected `tinsley-server.exe` PIDs started by
  service control (initial start + restart); each produced one hidden `conhost.exe` under
  `CREATE_NO_WINDOW` (invisible; no window). No unexpected children.
- Remaining children after stop: **0**. Sampler start log lines: **1**. WARN/ERROR log
  lines: **0**. Metrics history: monotonic unique timestamps; 89+ samples accumulated.
- Transitions: offline (game_process null, gateway false) → game up (game_process CPU
  ~0.05%, memory ~34.4 MB; Blueprint process ~12–14 MB; host ~22–31% CPU / ~21 GB used);
  restart with new PID; stop (game_process null, gateway false, port free).
- API latencies across run: overview avg ≈ 412 ms (max 524), status avg ≈ 355 ms (max
  468), services avg ≈ 336 ms, players avg ≈ 174 ms, quests avg ≈ 26 ms. Earlier before
  parallel probes the same offline endpoints measured ~1.5–1.8 s.
- Restart continuity check: stopped QA, restarted against the same state directory —
  one `blueprint.exe`, one sampler start line, history 94 → 95 samples, all unique and
  monotonic, one new sample in 17 s; stopped cleanly.
- Automated verification caveat: this proves no console-class window was visible to
  `EnumWindows` and no console-subsystem subprocess was spawned by Blueprint's code paths;
  it is automated verification, not a manual visual desktop check. No QA process remains
  running at handover.

### 9.3 Gameplay compatibility

The full isolated 910-quest compatibility sweep was executed against implementation commit
`04a837b0609392727208981b021c3cc4ad73ee9f` (clean source, release binaries pinned by
SHA-256) using the established `tools/capture/run_isolated_quest_sweep.py --full` runner
and the dry-run dataset lock from the same source state:

- Source clean, test commit `04a837b`; server SHA-256
  `2466bf72485a9903a2ee355b78a042ce4f32294cd1f9c9649008e28a77b4340b`; tools SHA-256
  `bac7c6559aa2e302b36ab6e66452db0ccbf7d7d11cab785374c39caedd1c07ef`.
- Dataset set SHA-256 `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`
  (25 staged authored datasets; 910 tasks exact unique coverage, `tasks.json` equals the
  compatibility report). Isolated loopback stage, 2 parallel shards, 7200 s budget,
  default 80 ms initial replay wait; initial pass produced 13 timing failures
  (`41012, 70113, 80353, 80355, 80401, 80461, 80902, 80907, 81313, 81517, 11141107,
  11141802, 25200502`) which all passed isolated retry at 350 ms. Originals are preserved
  in `provenance.override_attempts`; nothing was discarded. Result counts: **807 passed,
  45 not drivable, 58 not eligible, 0 failed/error**.
- Independent audit (`tools/capture/quest_verification_audit.py`, same staged data tables
  and compatibility report): **real-client-verified 0; evidence-blocked 103; protocol
  natural pass 648; protocol fixture-assisted 159; protocol unknown/unverified 0**;
  integrity **PASS (0 errors, 2 warnings: expected fixture-model commit mismatch note and
  provisional 11002)**. Setup-only fixtures were reported separately; no fixture-assisted
  or evidence-blocked row was promoted to a natural pass.
- Artifact hashes: results JSON SHA-256
  `16932e50604477e535d44a2ada21c5de0f4f8348a56ca98de764c99ffec2300a`; provenance JSON
  `e77d106034cc27907a14739a377cf6870221c92b7e41336d6492ad2d15f77c84`; audit JSON
  `9f8ddfe5d73a63e7e5103d165379911c4d281eb012fe32b974805440208a06e2`; audit Markdown
  `c030dc2954b155adb6286b2446b8c43f9ba86d97a53cdea1517e66cadb3eef8f`.
- Protected baseline comparison: baseline (code `a115068`, binary `7779935`) was 807
  passed / 45 not drivable / 58 not eligible / 0 failed, audit 648 natural / 159
  fixture-assisted / 103 evidence-blocked. The integrated candidate reproduces these
  counts exactly; no baseline provenance or evidence-blocked classification changed.

## 10. Gameplay compatibility sweep result

| Metric | Protected baseline (`a115068` / `7779935`) | Integrated candidate (`04a837b`) |
|---|---:|---:|
| Tasks in universe | 910 | 910 |
| Passed | 807 | **807** |
| Not drivable | 45 | 45 |
| Not eligible for client driver | 58 | 58 |
| Failed / error | 0 | 0 |
| Audit: natural protocol pass | 648 | 648 |
| Audit: fixture-assisted protocol pass | 159 | 159 |
| Audit: evidence-blocked | 103 | 103 |
| Audit: unverified / real-client verified | 0 / 0 | 0 / 0 |
| Audit integrity | PASS (0 errors, 2 warnings) | PASS (0 errors, 2 warnings) |
| Initial timing retries | 40 | 13 (all passed at 350 ms; originals in provenance) |

Protocol-level isolated simulation, not proof of official behavior or real-client
verification. Full command, hashes and retry IDs are recorded in §9.3. Protected baseline
provenance and acceptance criteria were not modified; the shared private server was not
restarted during this sweep.

## 11. Asset coverage and provenance

- Catalog entries: 3,511. Entries with a real local icon: **3,019 (86.0%)**.
- Local asset files: 826 PNGs (804 item + 22 character portraits), 224 private exact-path
  WebP fills, 2 JSON manifests.
- Fallback entries: 492 = 8 rows with unresolved authored atlas paths + 484 entries with
  no authored icon path. No item/character artwork was fabricated or hotlinked.
- External provenance manifest: `data/blueprint/assets/external_provenance.json`
  (224 records, 2 sources, 8 unmatched, brand assets 2, character portraits 2); all
  external-style fill files remain private, local-only and excluded from commits.
- Metadata reuse: currency icons resolve through verified money→item mapping and the
  catalog; character icons come from exact character records; metadata carries no new art.
- Screenshots with restricted art were removed from Git (`docs/blueprint/screenshots/`
  ignored); local acceptance captures remain for owner review only.

## 12. Deployment readiness and remaining limitations

**Readiness:** BLUEPRINT is ready for owner acceptance on the isolated preview path.
Backend, frontend, cross-process and full 910-quest gameplay compatibility checks are all
green and match the protected pre-Blueprint baseline (807 passed, 45 not drivable, 58 not
eligible, 0 failed; 648 natural, 159 fixture-assisted, 103 evidence-blocked). It has not
been deployed to the shared private server, the branch has not been pushed, the protected
pre-Blueprint baseline and tester checkpoints are intact, and no QA listener remains active
after verification.

**Remaining limitations / evidence blockers (unchanged or explicit):**
- Metadata gaps listed in §3.4 (unnamed quests/steps/actions/maps/currencies).
- Catalog fallback art: 492 entries (86.0% coverage; no 100% pursuit at Alpha cost).
- Pre-existing quest evidence blockers QA-003 (`11421104` no authored reward), QA-004
  (attribute `102` missing for `11210901`), QA-005 (lock-picking `23962/23963`,
  `P_LockInstanceTable`), QA-006 residuals, duplicate `31001` `UPDATE_NEW`, missing
  authored combat rows and Free Time economy rows. No values were invented.
- Reward sources beyond applied ones remain preview-only; unsupported economy fields
  reported unsupported; gateway capabilities (kick/ban/password reset/account creation,
  build deploy/rollback, economy scheduling) remain explicitly unavailable.
- Selected protagonist vs active team leader: the dossier now derives the active team
  leader from the team record and labels it as such; any distinct "selected protagonist"
  appearance marker in official client data remains unverified and was not guessed.
- Local screenshots contain private artwork and must not be distributed; they are
  intentionally ignored by Git.

**Controlled deployment procedure (proposed, not executed):**
1. Owner acceptance of commit `04a837b` and this report.
2. Stop the live game services only at an agreed window; record a pre-deploy checkpoint.
3. Build release binaries from the accepted commit; verify SHA-256 against the tested
   build (`tinsley-blueprint.exe 6fe58d7a…`, `tinsley-server.exe 2466bf72…`).
4. Place `data/blueprint/metadata.json` (and existing `catalog_enrichment.json`) in the
   target data directory if absent; keep local artwork/provenance local-only.
5. Start Blueprint on a loopback port with the shared data directory; verify `/api/auth/status`,
   `/api/metadata` coverage, and `/api/overview` before enabling administrator access.
6. Confirm no console windows appear over a sustained polling window; keep the verified
   `7779935` rollback binary and pre-deploy checkpoint available.
7. Only then restart the game server via the verified procedure; never deploy without
   explicit owner approval.

## 13. Isolated preview instructions and commit state

- No preview process is left running (verified: no `tinsley-blueprint.exe` or
  `tinsley-server.exe` processes; QA listeners 18798 and 49100–49103 released).
- To recreate an isolated preview, use the staged QA data directory and ports
  18798/49100–49103 with `TINSLEY_BLUEPRINT_ENVIRONMENT=isolated`; an example launcher
  and evidence scripts live in local scratch
  `C:/Users/brian/AppData/Local/hermes/cache/scratch/blueprint-final/`
  (`start_qa.py` builds the staged copy and starts with `DETACHED_PROCESS`; `stop_qa.py`
  terminates only the recorded QA PID/tree).
- Branch: `feature/phase-ii-blueprint`. Implementation commit: `04a837b`
  (`04a837b0609392727208981b021c3cc4ad73ee9f`). Final documentation commit is the branch
  head reported in the acceptance handover; branch is not pushed.
- Local acceptance screenshots: `docs/blueprint/screenshots/` (15 files, gitignored).

Awaiting owner acceptance and deployment authorization.

# The Gilded Workshop — Implementation Verification

Date: 2026-12-27
Branch: `feature/phase-ii-blueprint`
Scope: BLUEPRINT — Tinsley Administration Suite full visual redesign across all modules, using the approved Gilded Workshop direction, the owner-commissioned emblem geometry, Tinsley login artwork, and the approved private exact-path catalog fill.

## 1. Delivered scope

- **Design system**: `web/src/styles-workshop.css` token layer plus eight module stylesheets (`catalog`, `players`, `sparrow`, `rewards`, `quests`, `ops`, `records`, `admin`). Approved palette pinned: Midnight `#101824`, Steel Navy `#1A2737`, Antique Gold `#C6AE7D`, Ivory `#E4EAF2`, Slate `#91A1B6`.
- **Typography**: self-hosted Manrope (UI), Cormorant Garamond (brand lockup), IBM Plex Mono (data), and Barlow Condensed (selective display). Barlow Condensed OFL notice added.
- **Brand identity**: `components/Brand.tsx` implements the owner-commissioned emblem geometry supplied in `logoblueprint.svg` as reusable `BrandEmblem`, `BrandLogo`, and `BrandWordmark` components. Used by the full sidebar lockup, collapsed sidebar emblem, login hero lockup, boot screen, and favicon (`public/favicon.svg`, copied to `dist`). No generic boxed letter B remains.
- **Login**: cinematic split-screen with verified local Tinsley artwork served through the public allowlisted `/api/brand/login-art` route (`src/api_brand.rs`), fallback portrait support, environment status, responsive mobile composition.
- **Overview command center**: posture headline and radial health instrument, five-cell instrument strip, live telemetry charts, service endpoint ledger, topology, archive/audit summaries, technical disclosure. No simulated production values; unavailable samples stay null/Unavailable.
- **Game Catalog**: art-first compact grid, category rail, search/rarity/sort/group-variants (with explicit On/Off state), cards/list views, detail drawer with variant list, selection tray, send/grant gates preserved.
- **Players**: dossier hero with real lead-character portrait (`character_1001.png` for tester5), identity and active task, tabbed roster/inventory/mail/technical views, visual inventory, wallet grid, Developer Mode gating preserved. Mobile layout places portrait beside identity with a full-width active-task bar.
- **Sparrow Post**: postcard preview, staged visual catalog attachment browser with icons and selection state, delivery checks and history preserved.
- **Rewards & Economy**: Gilded Workshop calibration workshop and live deterministic preview; verified real preview output for source `quest` and base reward Golden Topaz (`#21501028`) under active policy v1.
- **Quests, Clockwork, Archive, Foundry, Services & Builds, Audit Log, Settings & Admins**: all page components restyled on the shared token layer while preserving existing API calls, permissions, confirmations, audit behavior, and capability gates.

## 2. Asset coverage and provenance

| Metric | Result |
| --- | --- |
| Catalog entries | 3,511 |
| Entries with a real local icon | **3,019 (86.0%)** |
| Local extracted PNGs | 824 (804 item icons + 20 character portraits) |
| Approved private exact-path atlas fill | 224 WebP files covering 739 catalog rows |
| Character portraits filled from exact `CharacterBust` paths | 2 (`1001` Munin, `1505`), 256×256 PNG, decoded and re-encoded to local naming |
| Remaining fallback entries | 492 (8 rows with an unresolved icon path + 484 entries with no authored icon path) |
| External files committed? | No — `data/blueprint/assets/` and brand art are gitignored, private, local-only, non-redistributable |

Provenance manifest: `data/blueprint/assets/external_provenance.json` (source URL, canonical atlas path, item mapping, SHA-256, dimensions, format, retrieval time, verification method, usage restriction; includes `character_portraits`). Documentation updated in `docs/blueprint/ASSET-PROVENANCE.md`. No item or character artwork was fabricated. The login hero lives only under `data/blueprint/brand/` and is served by a fixed allowlist route.

## 3. Browser QA and visual review

Headless Edge via Playwright at `1440×1000` and `390×844` against an isolated QA instance on `127.0.0.1:18798` (separate QA data directory and ports `49100–49103`; live shared server on `41000/8080` and recorder on `40000/18080` untouched).

- **Routes exercised**: Overview, Players list, player dossier `tester5`, Game Catalog + detail drawer, Sparrow Post + attachment browser + staged attachment add, Rewards & Economy + live preview, Quest Inspector, Clockwork, Archive + checkpoint inspect, Foundry, Services & Builds, Audit Log + row expand, Settings & Admins + capability filter; desktop and mobile.
- **Zero page errors and zero console errors** across desktop and mobile runs. No horizontal overflow on any of the 13 routes at either viewport (`scrollWidth == viewport width`).
- **Interaction checks passed**:
  - Catalog cards load (`48/48` after scroll), detail drawer opens with `Send via Sparrow Post` and grant action, Group variants toggles `OFF → ON` with card count changing `48 → 3`, search for `Tinsley` returns 9 items across 7 groups.
  - Players dossier displays the real character portrait (`/api/catalog/assets/character_1001.png`, 256×256), no `NO ASSET` fallback, inventory tab renders 32 loaded item images.
  - Sparrow attachment picker opens, searches `21501028`, stages Golden Topaz, and after `Add 1 item` the composer row and preview both show Golden Topaz (`#21501028`) with one attachment row.
  - Rewards preview evaluates against saved v1 and returns the full deterministic ledger (original 1 → effective ×1 → calculated 1, unchanged).
  - Archive Inspect loads manifest/verification content; Audit expands a row with locale-stable timestamps (no raw ISO leakage); Settings capability filter works and the capability register expands on mobile.
- **State coverage reviewed**: loading skeletons, empty states, locked Developer Mode gates, capability-unavailable notices, zero-service/outage posture on the isolated QA instance, filter-empty catalog state, preview-not-yet-run state.

### Screenshots

Stored under `docs/blueprint/screenshots/` (compressed WebP, 1.5 MB total).

Before (previous refined UI) vs after (Gilded Workshop):

| Module | Before | After |
| --- | --- | --- |
| Login | `before-login.webp` | `after-login.webp`, `after-mobile-login.webp` |
| Overview | `before-overview.webp` | `after-overview.webp` |
| Players | `before-player.webp` | `after-player.webp`, `after-mobile-player.webp` |
| Game Catalog | `before-catalog.webp` | `after-catalog.webp`, `after-catalog-drawer.webp`, `after-mobile-catalog.webp` |
| Sparrow Post | `before-sparrow.webp` | `after-sparrow-attachment.webp` |
| Rewards | — | `after-rewards-preview.webp` |
| Clockwork / Archive / Foundry / Services / Audit / Settings | `before-settings.webp` | `after-clockwork.webp`, `after-archive.webp`, `after-foundry.webp`, `after-services.webp`, `after-audit.webp`, `after-settings.webp` |

QA run logs and full-resolution captures remain in the local scratch directory `C:/Users/brian/AppData/Local/hermes/cache/scratch/blueprint-refinement/` (`workshop-final`, `workshop-final2`, `workshop-final3`, `workshop-final4`) and `scratch/blueprint-qa/`.

## 4. Automated verification

- `npx tsc --noEmit` in `crates/tinsley-blueprint/web`: clean (exit 0).
- `npm run build` in `crates/tinsley-blueprint/web`: succeeded; only Vite's chunk-size advisory warning.
- `cargo test -p tinsley-blueprint` (isolated target dir): **37 passed, 0 failed** — 6 unit tests, 9 auth security tests, 9 data API tests, 6 ops API tests, 7 refinements API tests (including `brand_login_art_is_public_allowlisted_and_falls_back_gracefully`).
- Cross-process isolated integration (`tools/blueprint/test_blueprint_integration.py` with freshly built release binaries in scratch, staged data, isolated ports): **ok: true**. Verified SPA served, login, mail preview/send, in-game delivery and one-time claim, one-time attachment grant, session registry seen/cleared with overview online count 1, and shared policy schema save.

## 5. Remaining limitations

- **Catalog fallback art**: 492 entries remain on the explicit fallback tile (8 unresolved authored paths, 484 without an authored icon path). Coverage is **86.0%**, above the approved 85.9% projection; the remaining entries are not guessed or fabricated.
- **Raw authored data**: some authored descriptions retain `[0]%`, `[1]%`, `{0}` tokens, some currency names show `Type N`, and some account metadata shows `basis prefix`. These come verbatim from authored tables/API data and were not invented or rewritten.
- **Approved catalog grouping default**: variants are ungrouped by default (retained prior owner decision); the Group variants toggle now shows explicit `OFF`/`ON`.
- **Services & Builds screenshot state**: isolated QA mock gateway/recorder processes were not running during final capture, so the page truthfully reports `0 of 4 services running` and `PID not reported`. No production metric was simulated. The shared live server was not touched.
- **Small microcopy**: some secondary labels remain compact; visual review flagged low-contrast microtext as a polish opportunity rather than a functional failure.
- **External asset usage**: permitted private local fill; external art is non-redistributable and excluded from the commit. If redistribution rights are later established, review terms before publishing assets.
- **Deployment**: not deployed to the shared private server, pending owner acceptance. Pre-existing evidence blockers (QA-003/004/005/006 and missing authored combat/economy rows) remain unchanged; no gameplay values were invented.

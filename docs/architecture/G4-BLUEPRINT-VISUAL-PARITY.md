# G4 — BLUEPRINT Frontend Visual Parity

Scope: `crates/tinsley-blueprint/web/**` (plus this document). No backend, server,
store, tools or other docs were touched. Changes are uncommitted working-tree
edits; nothing was committed.

Verified on 2026-12-28 (UTC) with Node v22.17.1, TypeScript 5.7.3, Vite 6.4.6.

## 1. Build & type verification

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `npx tsc --noEmit` (in `crates/tinsley-blueprint/web`) | exit `0`, no diagnostics |
| Production build | `npm run build` (`tsc --noEmit && vite build`) | exit `0`, 95 modules transformed, built in 2.04 s |
| Preview smoke | `vite preview --port 4173` | `/` → `200`, both hashed assets → `200` |

Exact build output:

```
dist/index.html                   0.74 kB │ gzip:   0.41 kB
dist/assets/index-DJCkJGgD.css  590.03 kB │ gzip:  92.88 kB
dist/assets/index-NzVymSbI.js   904.46 kB │ gzip: 240.45 kB
✓ built in 2.04s
```

Warnings: only the standard Vite note that the JS chunk is larger than 500 kB
after minification (single bundle, no code-splitting; unchanged from before).

### `dist/` freshness

- `dist/index.html` references exactly `assets/index-NzVymSbI.js` and
  `assets/index-DJCkJGgD.css`, plus `/favicon.svg`.
- `dist/assets/` contains only those two files. `vite build` runs with
  `emptyOutDir: true`, and `git status` shows the previous bundle
  (`index-DHl_jSZv.js`, `index-yCZfqZ3C.css`) deleted — no stale assets remain.
- `dist/favicon.svg` and `dist/fonts/*` (Barlow Condensed, Cormorant Garamond,
  IBM Plex Mono, Manrope, `OFL-NOTICES.md`) are copied verbatim from `public/`.
- The compiled CSS contains the new rules (`cap-notice-details`, `cap-row-tech`,
  `sp-enclosed-qty`, `roster-tag`) — confirmed by grepping the built CSS.

No TypeScript, build or runtime-shape fixes were required in this pass: the
final edits type-checked and built cleanly on the first run.

## 2. Route / component checklist

Router is hash-based (`src/router.ts`, `PAGE_IDS`); `src/pages/routes.tsx`
dispatches, `src/components/nav.ts` defines the sidebar groups, `Commands`
palette reads the same `NAV_ITEMS`.

| Route | Component(s) | State | Visual / UX notes |
| --- | --- | --- | --- |
| `#/overview` | `pages/Overview.tsx` | edited | Database-mode banner and account-count caption no longer expose raw view names (`game.v_account_summary`, `ops.v_online_sessions`); they read "read from PostgreSQL" and point to Settings. Health strips, charts, activity unchanged. |
| `#/players` (file mode) | `pages/Players.tsx` | unchanged | Accepted Phase II index/dossier reference; not modified. |
| `#/players` (database mode) list | `pages/DatabaseAccounts.tsx` → `DatabaseAccountList` | rewritten | Mirrors the Phase II list: `players-page pl-index` head (eyebrow, title, sub, action row), flush `pl-panel` card, search + status filter + count, `players-table` rows with `pl-avatar`/`pl-id`/`pl-account` cells, status pill, Protected pill with `mutation_gate` tooltip, pagination. Account API readiness falls back to capability metadata when the list payload omits it. Extra: `protected_accounts` count pill, "Create account" / "Create invite" dialogs, read-only registration policy + invite history card, technical-details disclosure. |
| `#/players/<account>` (database mode) | `pages/DatabaseCasefile.tsx` → `DatabaseAccountDetail` | new file | Gilded Workshop casefile: `dossier-head` with crumb line (UID, "Database mode", loaded stamp) and Refresh / Inspect quest / Send via Sparrow Post; `dossier-file` hero with portrait art (active team leader) or brand-emblem fallback, status/online/protected pills, id row (leader, character ID, heuristic account class + basis), active/main quest block, and the 8 `Vital` instruments. Five tabs (Overview, Roster & Team, Inventory, Mail & Progress, Technical) with counts, arrow-key roving tabindex, `dossier-panel`. Protected accounts disable every status/session/credential control and show `mutation_gate` copy. |
| `#/catalog`, `#/catalog/item/<id>` | `pages/Catalog.tsx` | unchanged | Reviewed; shares `components/CatalogBits.tsx` (`ItemIcon`, `safeIconUrl`, rarity tones) that the database casefile reuses, so artwork treatment is identical. |
| `#/sparrow` | `pages/Sparrow.tsx` | edited | Unimplemented capability → `CapabilityNotice` (now lists `diagnostics.blockers` under "Why this is limited"); implemented + database mode → short informative banner ("mailbox-backed Sparrow Post"), no schema dumps. Send confirmation now shows the resolved-enclosure count plus `MailItemTiles` artwork tiles instead of a plain text list. |
| `#/sparrow/welcome` | `pages/WelcomeMail.tsx` | unchanged | Reached from the Sparrow header button; shares `MailPostcard`/`MailItemTiles`. |
| `#/quests` | `pages/Quests.tsx` | unchanged | Deep-link `?account=<name>` used from the casefile. |
| `#/rewards`, `#/rewards?tab=economy` | `pages/Rewards.tsx`, `pages/EconomyPanel.tsx` | unchanged | Protected-item policy set continues to render from `protected_item_ids`. |
| `#/clockwork` | `pages/Clockwork.tsx` | unchanged | — |
| `#/archive` | `pages/Archive.tsx` | unchanged | Protected/unprotected checkpoint tagging already present. |
| `#/foundry` | `pages/Foundry.tsx` | unchanged | — |
| `#/services` | `pages/Services.tsx` | unchanged | — |
| `#/audit` | `pages/Audit.tsx` | unchanged | — |
| `#/settings` (Admins, Password, Capabilities) | `pages/Settings.tsx` | edited | Capabilities section now renders the top-level report metadata (`phase · stage`, `mode`, Account API configured/unavailable, `capability_schema`) as pills, and each capability row gains a collapsed "Technical details" disclosure (mode, endpoints, storage, migrations, implementation, failure mode, blockers). Sidebar footer reads "Phase III · Database mode" / "Local control plane". Developer Mode stays in the shell (`DevModeModal`), unchanged. |
| Login (pre-session) | `pages/Login.tsx` | edited | Stage footer now shows the backend-reported `phase · stage` and `release.mode` ("Database mode" / "Local control plane"); falls back to the old "Local control plane" copy when release metadata is absent. Login artwork `/api/brand/login-art` (with emblem fallback) and footer links unchanged. |

## 3. Visual-parity changes carried in the working tree

**Capability metadata**
- `types.ts`: `Feature.technical` / `Feature.diagnostics`, `CapabilitiesMeta`
  (`mode`, `database_mode`, `account_api_configured`, `phase`, `stage`,
  `capability_schema`), `CapabilitiesResponse extends CapabilitiesMeta`,
  `AuthStatus.phase/stage/version/release`.
- `normalize.ts`: `normalizeCapabilities` keeps `technical` and `diagnostics`
  (`blockers`, `failure_mode`); new `normalizeCapabilitiesMeta` and
  `normalizeCapabilitiesResponse`; `normalizeAuthStatus` reads `phase`, `stage`,
  `version` and the `release` block.
- `App.tsx` / `session.ts`: capability metadata is stored separately from the
  feature list and exposed as `SessionValue.capabilityMeta`, cleared on logout
  and session reset.
- `Settings.tsx`: metadata pills + per-capability technical disclosure.
- `ui.tsx`: `CapabilityNotice` adds a "Why this is limited" `<details>` listing
  `diagnostics.blockers` (styles in `styles-workshop-admin.css`).
- Wire shapes were checked against `crates/tinsley-blueprint/src/api_misc.rs`
  (`capabilities_value_for_mode`) and `api_auth.rs` — key names match exactly.

**Protected fields**
- `types.ts`: `DbAccountSummary` and `DbAccountDetail` gain `protected` and
  `mutation_gate`; `DbAccountListResponse` gains `protected_accounts`.
- `DatabaseAccounts.tsx`: Protected pill per row, protected-count pill in the
  header, create/invite buttons gated on the account API + capability.
- `DatabaseCasefile.tsx`: Protected pill in the hero, "Mutation gate" row in
  Technical, inline warning replacing the action note, and all six account
  actions plus their confirm dialogs disabled with the server's
  `mutation_gate` text.
- Matches `annotate_protected` / `protected_accounts` in `api_accounts.rs`.

**Casefile tabs**
- `components/CasefileBits.tsx` (new): `DOSSIER_TABS`, `DossierTab`,
  `useCatalogItems`, `gemLabel`, `Vital`, `Section` — shared presentation
  primitives mirroring the Phase II casefile.
- `DatabaseCasefile.tsx`: all five tabs implemented; tab counts for Roster
  (`owned`), Inventory (`stacks`), Mail & Progress (`done`); keyboard navigation
  matches `Players.tsx`.
- Class audit: 202 class names used by the three casefile files; the only ones
  without CSS rules (`dossier-tab-label`, `players-dossier-page`, `pl-index`)
  are the same unstyled marker classes the accepted Phase II Players page uses.

**Artwork**
- `ItemIcon` (`CatalogBits.tsx`) is used for the casefile hero portrait
  (`size="xl"` `portrait`), roster cards, roster chips, team members, bag grid
  and Sparrow tiles; `safeIconUrl` restricts sources to `/api/...` or inline
  data images.
- Wallet tiles, roster cards and bag cells fall back to an emblem/icon/monogram
  when no art is mapping — no broken images.
- New styles: `.players-page .roster-tags/.roster-tag` variants
  (`styles-workshop-players.css`), `.sp-confirm .sp-enclosed-*` attachment tiles
  (`styles-workshop-sparrow.css`).

**Sparrow**
- Confirmation dialog shows resolved item tiles (`MailItemTiles`) with quantity
  badges under "N items enclosed"; banner logic only shows the capability notice
  when the capability is not `implemented`, otherwise the concise database-mode
  note.

**Login / footer**
- Login stage footer and sidebar footer both derive mode/phase from the actual
  `/api/auth/status` and `/api/capabilities` payloads rather than hardcoding
  "Local control plane".

## 4. Remaining gaps

**Backend-reported fields (not frontend defects)**
- `GET /api/players/{account}` returns `world_level: 0` and `stamina: null` for
  accounts without persisted progression rows (`api_players.rs`). The casefile
  renders `World Level 0` with the sub-label `not reported`, and `Vitality —`
  with `not reported`, rather than hiding them. Fixing the values requires the
  server/store to persist and expose them; the frontend should not invent them.

**Known minor items left as-is**
- Tab buttons set `aria-controls` to `db-dossier-panel-<tabId>` while only the
  active panel exists with that id; this mirrors the accepted Phase II
  `Players.tsx` pattern (`dossier-panel-<tabId>`).
- The database account list header has no "Updated x ago" meta-stamp (the Phase
  II list has one); it relies on the Refresh button, per-casefile crumb stamp
  and pagination busy state.
- Wallet artwork renders `<img src={icon_url}>` directly (same as Phase II
  Players); CSP `img-src 'self' data:` already limits sources.
- JS bundle is 904 kB minified / 240 kB gzipped in one chunk (Vite warns at
  500 kB). Code-splitting was not introduced in this pass.

**Verification limits**
- No Blueprint backend, PostgreSQL instance or server account API was running in
  this session, and the browser driver is unavailable to unattended subagents, so
  pages could not be exercised live against real data. Verification was static:
  typecheck, production build, preview HTTP 200s, compiled-CSS inspection and
  wire-shape comparison against the Rust handlers.

## 5. Files in scope

Modified: `src/App.tsx`, `src/session.ts`, `src/types.ts`, `src/normalize.ts`,
`src/components/Sidebar.tsx`, `src/components/ui.tsx`,
`src/pages/DatabaseAccounts.tsx`, `src/pages/Login.tsx`,
`src/pages/Overview.tsx`, `src/pages/Settings.tsx`, `src/pages/Sparrow.tsx`,
`src/styles-workshop-admin.css`, `src/styles-workshop-players.css`,
`src/styles-workshop-sparrow.css`, `dist/index.html`.
Added: `src/components/CasefileBits.tsx`, `src/pages/DatabaseCasefile.tsx`,
`dist/assets/index-NzVymSbI.js`, `dist/assets/index-DJCkJGgD.css`.
Removed from `dist/assets/`: `index-DHl_jSZv.js`, `index-yCZfqZ3C.css`.

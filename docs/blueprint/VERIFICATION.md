# Phase II verification record

Date: 2026-12-27. Branch: `feature/phase-ii-blueprint` (from verified baseline `ab2392a`,
code `a115068`, tag `pre-blueprint-verified-7779935`).

All checks below were executed by the primary agent after integrating worker changes, not
copied from worker self-reports. Isolated cargo target directories and staged data copies
were used; the live private gameplay server was not modified or restarted.

## 1. Rust workspace tests

Command: `cargo test --workspace` and `cargo test --workspace --release` (debug and release
both exit 0).

| Package / test binary | Passed | Failed |
|---|---|---|
| `tinsley-policy` unit tests | 12 | 0 |
| `tinsley-blueprint` unit tests | 4 | 0 |
| `tinsley-blueprint` auth integration | 9 | 0 |
| `tinsley-blueprint` data API integration | 9 | 0 |
| `tinsley-blueprint` ops integration | 6 | 0 |
| `tinsley-server` unit/integration tests | 257 | 0 |
| `tinsley-tools` | 0 | 0 |

Total: 297 passed, 0 failed in both debug and release profiles.

Notable new server tests: admin mail targeting/expiry/deletion, claim-once persistence and
`SC_MAIL_RECV_ALL` listing, corrupt-file static fallback, Blueprint JSON string item id
parsing, session registry JSON contract/throttle/remove, reward policy identity/multiplier/
protection/precedence/corrupt fallback/ledger exactly-once, Vitality economy override and
fallback.

## 2. Release builds

Command: `cargo build --workspace --release --bins` (exit 0). Release binaries produced in
the isolated target: `tinsley-server.exe`, `tinsley-tools.exe`, `tinsley-blueprint.exe`.
The existing live deployment remains the verified `7779935` binary; Phase II binaries were
not deployed to the live private server.

## 3. Frontend build and browser verification

- `npx tsc --noEmit`: exit 0 in `crates/tinsley-blueprint/web`.
- `npm run build`: exit 0. Built assets committed:
  - `web/dist/index.html` (717 B)
  - `web/dist/favicon.svg` (483 B)
  - `web/dist/assets/index-DGkyjLKi.css` (92,927 B)
  - `web/dist/assets/index-n2EUqP10.js` (555,638 B)
  - Vite reports only the informational >500 kB chunk-size warning.
- Built output has no runtime external URLs (only SVG namespace strings and React internal
  error URL text).

Browser verification used a headless Edge instance driven through `playwright-core` from
scratch tooling (no browser test framework is vendored into the repo), against the
Blueprint backend on isolated loopback ports with the live data directory read-only for
catalog/overview/players screens.
- Routes exercised: Login, Overview, Players, Player dossier (`tester5`), Game Catalog,
  Catalog item drawer (`21501037`), Quest Inspector (`tester5`), Sparrow Post, Rewards &
  Economy, Clockwork, Archive, Foundry, Services & Builds, Audit Log, Settings & Admins.
- Result on final pass: all routes loaded populated content; browser console and page
  error lists were empty apart from the expected pre-login `/api/auth/me` 401.
- Desktop viewport 1440x1000 and mobile viewport 390x844 were inspected visually. Catalog
  numbered pagination was exercised: page 1 showed `Showing 1-48 of 3511 | Page 1 of 74`,
  clicking next produced `Showing 49-96 of 3511 | Page 2 of 74`.
- Visual-review fixes applied during QA: brand monogram corrected from an R-like glyph to
  a crossed-B mark; muted text contrast raised; raw local filesystem paths removed from
  overview/catalog API copy; overview uptime labels clarified; catalog switched from
  Load More to numbered pagination; fallback item monograms use item name initials instead
  of one repeated category code; catalog card title tooltips added; Sparrow permission
  badge and preview copy clarified; mobile table horizontal scrolling and larger icon
  hit targets added; verified-tag pill allowed to wrap fully.
- Impeccable skill is not installed in this environment; equivalent design review practice
  and direct screenshot inspection were used instead.
- Performance finding: initial overview/status calls took about 5.5 s because each port
  probe spawned PowerShell. Fixed by parsing `netstat -ano` once and caching the PowerShell
  CPU/memory sample for 5 s. Measured after fix: first overview 1.00 s (host probe), cached
  overview 0.15 s, monitor status 0.03 s, catalog requests 0.12-0.13 s.

## 4. Cross-process Blueprint and game server integration

Script: `tools/blueprint/test_blueprint_integration.py` (release binaries, isolated staged
data copy, isolated ports). Exit code 0, `"ok": true`.

Observed results:

- Stage dataset digest `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`
  matches the pinned authored dataset set (no live data used).
- Blueprint served the built SPA (`GET /` 200 with root mount) and owner login succeeded.
- Synthetic account `bpe2email01` was discovered by Blueprint after first isolated login.
- Mail preview returned `errors: []`; mail send returned batch id with `mail_ids: [1000]`.
- Gateway `20601` list reply contained the admin subject; claim reply `20611` was
  `120901020304050607e807` (static ids 1..7 plus admin id 1000).
- `mail_bpe2email01.json` recorded id 1000 in `claimed`; bag `progress_bpe2email01.json`
  gained `[21501028, 1]` exactly once. A second login plus claim did not duplicate it.
- While a gateway session was held open, `blueprint/sessions.json` contained that account
  and Blueprint `/api/overview` returned `online_players: 1` with a fresh registry source
  message; after disconnect the entry was removed.
- Blueprint policy PUT returned version 2 and wrote a schema-1 store with
  `current.policy.global.item_multiplier: 2.0`, matching the shared `PolicyStore` schema
  the server reads.

Integration defect found and fixed during this check: Blueprint serializes attachment
`item_id` as a JSON string (because ids may exceed portable JS integer range), while the
gateway `parse_admin_mail_json` initially accepted only a JSON number and silently dropped
the attachment. The parser now accepts both numeric and string ids and has a regression
test (`admin_mail_accepts_blueprint_string_item_ids`).

## 5. Catalog enrichment verification

- `python tools/blueprint/extract_catalog.py` regenerated
  `data/blueprint/catalog_enrichment.json`: 3,486 item entries plus 25 character-only ids
  (3,511 entries), 3,026 item names, 2,706 item descriptions, 3,127 ItemUI rarities,
  0 icons. Category counts: implements 1442, other 837, consumables 631, materials 199,
  epiphanies 180, motives 74, characters 51 (26 item rows + 25 character rows), catalysts
  50, currencies 29, quest_items 18, equipment 0.
- Sample API checks: `21501037` = Asphaltnium (catalysts, rarity 4), `1509` = Tinsley
  (characters), `1` = Ounce (currencies, rarity 3).
- Backend catalog meta reported 3,511 total with the category counts above.
- Icon extraction was investigated with a bounded attempt and not completed: client UE5
  Zen/IoStore texture assets unpack to `.uasset` with `retoc`, but legacy conversion fails
  on every sampled asset. All icons remain explicit fallback tiles; see
  `ASSET-PROVENANCE.md`.

## 6. Verified baseline preservation

- The live private server was not restarted or replaced during Phase II; its verified
  `7779935` processes remained healthy and were observed by Blueprint's service probe
  during UI testing (game gateway/directory PID 72620, recorder PID 75140, 4 of 4 healthy).
- Tester checkpoints from the pre-Blueprint milestone (`tester5_phase2_start_20261227` and
  earlier) and rollback binaries under `target/verified-pre-blueprint/` were left intact;
  all integration and UI tests used isolated ports and staged data copies.
- No official services, accounts, client files or live save data were accessed.

## 7. Known gaps at the end of this implementation pass

- Reward policy sources not listed as applied in `REWARD-POLICY-AND-ECONOMY.md` remain
  preview-only.
- Economy scheduling and build deployment/rollback are unavailable capabilities.
- Item icons are not extracted; catalog uses explicit fallback tiles.
- Blueprint has not been run as a live service on the private gameplay server from this
  branch; operators start it manually as described in `README.md`.
- Impeccable skill was unavailable; visual quality was verified by direct browser
  screenshots and critique rather than that skill.

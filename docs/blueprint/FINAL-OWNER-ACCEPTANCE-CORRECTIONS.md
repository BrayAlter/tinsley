# Blueprint Phase II — Final Owner Acceptance Corrections

Status: implementation and verification pass complete; awaiting final owner
acceptance preview.
Branch: `feature/phase-ii-blueprint` (continues from `04a837b` / `66168a9` /
`63376fa`; not pushed, not merged, not deployed).

This report covers the final owner acceptance correction milestone. It records
what was implemented, what was verified, and what remains an explicit Phase III
boundary. No item is claimed as verified without an executed check or a recorded
command result.

## 1. Implementation summary

Delivered in this milestone:

- Canonical entity architecture generated deterministically from authored data
  by `tools/blueprint/extract_entities.py` into `data/blueprint/entities.json`
  (source client version `1.0.1.21` detected from
  `data/manifest_live_1.0.1.21.json`).
- Canonical catalog API (`/api/catalog/entities`, `/api/catalog/entities/{id}`,
  `/api/catalog/raw`, `/api/catalog/raw/{id}`, `/api/catalog/sets/resolve`) and
  a rebuilt canonical Game Catalog UI with a separate Technical & raw records
  view.
- Characters consolidated to one canonical character entity with verified
  acquisition items (for example Alf `1004` + `11041004` → `char:1004`).
- Implement pieces grouped by authored `sub_equipment` identity and Implement
  sets by verified `show_type=30` rows; Pieces / Sets browsing modes with a
  backend-resolved "Send Full Set" flow.
- Epiphanies consolidated by shared authored Name + Desc localization ids,
  with compact cards, hover/focus/touch detail panels and full variant details.
- Unified `EntitySelector` React component using only backend-approved
  rarity/level combinations, wired into the Catalog → Sparrow prefill flow,
  Sparrow Post composer and Welcome Mail template editor.
- Sparrow Post backend reward validation (exact variant/rarity/level checks,
  quantity bounds, hold limits, grantability, character acquisition rules,
  duplicate-ownership rejection, protected-item warnings) and idempotent
  duplicate character acquisition in the game server.
- Welcome Mail master template: draft, immutable revisions, explicit typed
  activation, enable/disable, test delivery, server-owned durable entitlement
  and delivery ledger, immutable delivered snapshots, claim tracking and UI.
- Extended Gilded Workshop rarity and operational status tokens in
  `styles-tokens.css`, applied to the new catalog, selector, Welcome Mail,
  Overview topology and service ledger.
- Quest Inspector prioritization independent of the persisted task pointer,
  with explicit priority labels and historical pointer disclosure.
- Service lifecycle states (`running`, `stopped`, `starting`, `stopping`,
  `degraded`, `failed`, `unknown`) backed by persisted desired-state intent
  and observed state; intentionally stopped/idle services are no longer
  presented as critical failures.
- Build provenance embedded at compile time by `crates/tinsley-blueprint/build.rs`;
  Foundry and Overview now label build commit as embedded at build and expose
  repository HEAD separately.
- Official patch-aware metadata foundation: deterministic entity artifact with
  per-source SHA-256, source client version, explicit rules, provenance and
  `tools/blueprint/check_catalog_drift.py` drift detector (added / removed /
  changed raw records and canonical entities).

Honest scope notes:

- The unified `EntitySelector` is integrated in Game Catalog selection,
  Sparrow Post, Welcome Mail and the Implement Set Explorer prefill. Rewards &
  Economy and Developer Mode retain their prior picker components; their
  submissions still pass through backend reward-policy and server grant
  validation. Migrating those two picker surfaces to `EntitySelector` remains
  a small Phase III UI consolidation item.
- No real game client was used for this milestone's verification. All reward,
  claim, mail and entitlement checks are protocol-level and API-level checks.
- No database migration, Launcher, Workshop, Chronicle or gateway rewrite was
  started.

## 2. Canonical entity architecture and relationship resolution

Rules are data-driven and recorded in `entities.json.rules` and per-entity
`provenance`:

| Entity kind | Grouping evidence | Excluded/ambiguous handling |
|---|---|---|
| Character | Character definition + acquisition item(s) with `show_type=6`, `use_type=6`, `param[0]=character_id` | Template definitions without a verified acquisition or name remain unresolved raw records |
| Epiphany | `C_ItemUITable` rows sharing authored Name + Desc localization ids | Missing localization remains a placeholder name, never invented |
| Implement piece | Authored sub-equipment `suit` + `slot` relationship | Only pieces found in authored tables are grouped |
| Implement set | `show_type=30` set rows verified against piece suit ids and authored set names | Unmatched set records are reported explicitly (0 in this dataset) |
| Generic item | Shared authored Name + Desc loc ids and same `show_type`/`use_type`/`param` | Same display names alone without loc-id/type evidence are not merged across families |

Search by raw ID resolves to the canonical entity and exposes the matching
variant (`matched_variant`). Raw IDs, record types, localization keys, raw
icon paths and unresolved reasons remain available through the Technical & raw
records view and `/api/catalog/raw/{id}`.

## 3. Before-and-after canonical entity and raw record counts

Before this milestone the Game Catalog exposed `3,511` raw catalog records
individually (and grouped only by identical display name in the frontend).
After this milestone:

| Measure | Count |
|---|---:|
| Raw catalog records | 3,511 |
| Raw records accounted for | 3,511 |
| Canonical entities | 1,922 |
| Variants inside canonical entities | 3,502 |
| Unresolved raw records (not grantable) | 9 |
| Multi-variant canonical entities | 144 |

By kind: characters 21, epiphanies 35, implement pieces 64, implement sets 16,
generic items 1,786. By category: characters 21, epiphanies 35, implements 80,
motives 74, currencies 27, consumables 626, materials 199, catalysts 49, quest
items 18, other 793.

The `entities.json` artifact is 9,285,760 bytes with SHA-256
`3f7e4dfe8b8e4777893aa7ca6c4b66a6b6c0e7bf5cd1ff83abf9dd674a250a1b`
(deterministic regeneration produces the identical hash). The existing
metadata artifact remains SHA-256
`73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`.

## 4. Character acquisition mapping findings

- Alf: definition `1004`, acquisition item `11041004` → `char:1004`.
- Argos: definition `1007`, acquisition item `11041007` → `char:1007`.
- Bentham: definition `1008`, acquisition item `11051008` → `char:1008`.
- Captain Kaboom: definition `1009`, acquisition item `11051009` → `char:1009`.
- All 21 verifiable playable characters have a verified acquisition item
  (`character_acquisition_items: 21`). The 9 remaining character-related raw
  records are template/incomplete definitions and remain unresolved, never
  grantable.
- The relationship is not inferred from numeric ID patterns; it comes from the
  authored `show_type=6` / `use_type=6` rows whose `param[0]` equals the
  character definition ID.
- Raw character definition IDs are not offered as ordinary inventory rewards.
  The canonical selector and backend validator use the verified acquisition
  item and lock quantity to 1.
- The server's `grant_items` now treats duplicate acquisition idempotently: an
  already-owned character never produces a second roster entry or newcomer
  unlock frame (unit test `duplicate_character_acquisition_is_idempotent`).

## 5. Item variant resolution architecture

- Each entity contains its verified variants with `item_id`, `variant_id`,
  `record_type`, rarity, drop level, equipment level, slot, stats, resolved
  description, description parameters, grantability, reward class and raw
  payload.
- The canonical selector derives rarity options from authored grantable
  variants, then restricts level options to combinations that actually exist;
  invalid rarity + level pairs cannot be selected.
- The backend re-validates the exact item ID, selected entity, rarity,
  equipment level, quantity, hold limit and reward class on preview and send.
  A frontend-filtered but conflicting payload is rejected (tested).
- Equipment set resolution (`POST /api/catalog/sets/resolve`) resolves every
  piece individually for the chosen rarity/level. If any piece does not have
  exactly one matching variant, the whole selection is refused with per-piece
  errors and no attachments are returned.

## 6. Bloodline Feud and The Cursed Hound investigation

Owner lead: `72400006` displayed Bloodline Feud with green book art while
`72405065` displayed Bloodline Feud with white book art, suspected to belong to
The Cursed Hound.

Verified authored facts:

- `72100006`, `72200006`, `72300006`, `72400006`, `72500006` and `72405065`
  share the same authored Name and Desc localization ids → one canonical
  entity `epiphany:724050651` (Bloodline Feud). The five base rarity rows all
  carry icon path `icon_equipment_72705135.png` (the green book).
- The special row `72405065` (rarity 5, level 40) carries raw icon path
  `icon_equipment_72405065.png`. That file is the icon carried by all five base
  rows of `epiphany:728052151` (The Cursed Hound, IDs `72100021`…`72500021`).
- The same pattern repeats across 22 epiphany special-variant rows: the row's
  raw icon path points to another epiphany family's majority artwork, while
  the five sibling variants of its own entity agree on one icon.

Root cause: an authored artwork-assignment mismatch on special/variant
`C_ItemUITable` rows, not localization resolution and not a cross-version
problem. Name/Desc resolution is consistent within each family.

Resolution: the generator applies a data-driven sibling-consensus rule (only
when at least 3 rows establish a strong majority and the majority is at least
2× any outlier). It never hardcodes an ID or manual override. `72405065`
resolves to `icon_equipment_72705135.png` (Bloodline Feud family art); The
Cursed Hound family art `icon_equipment_72405065.png` is restored on
`72805215`. The raw icon path remains recorded per variant and is shown in
Technical details, together with a warning.

## 7. Catalog metadata and artwork corrections

- 22 sibling-consensus artwork corrections recorded in
  `entities.json.corrections` with entity id, raw item id, before icon path,
  after icon, rule and warning. The Technical & raw records view displays this
  before/after table.
- Affected families include Bloodline Feud, The Cursed Hound, White Beast of
  the Deep, The Fall of the House of Rot, The Count of the Cavern, Flattery and
  Honesty, Resurrected Monstrosity, The Metamorphosis and others.
- Impact on owner's observation: `72400006` keeps the green book
  (`icon_equipment_72705135.png`); `72405065` changes from the white book to the
  green book; The Cursed Hound's own special variant now carries the white book
  art used by its five base variants.
- Locally available artwork is still resolved by exact asset name after
  correction; missing assets keep the explicit fallback tile. External
  references are not treated as authoritative over authored rows.

## 8. Rich item descriptions and statistics

- Each variant carries raw description, parameter list and a separately
  resolved description. Displayed statistics come from the selected variant's
  own authored data, never from the highest rarity.
- 3,502 entity variants: 2,782 have a resolved authored description, 718 have
  no authored text (shown as an explicit "No authored description" state),
  2 retain unresolved placeholders and are displayed with raw text plus an
  honest warning (Till Death Do Us Part `72805185` has 3 expected parameters
  but only 2 authored values; The Murders in Morgue Street `72805195` contains
  a `plural(...)` authoring macro). No values are invented.
- Primary UI shows concise resolved effect text and labeled main/secondary
  stats; raw text, parameter list and raw payload stay in Technical details.

## 9. Epiphanies and Implements UX improvements

- Epiphany cards are compact, use corrected artwork, canonical name, rarity
  token and concise effect summary. Hover and keyboard focus reveal an effect
  panel; on narrow mobile widths the panel becomes an inline block instead of
  an overflow-prone overlay. Clicking opens full details, variant selector,
  variant-specific descriptions/stats and technical data.
- Implements browsing has explicit Pieces and Sets modes. Set details list
  member pieces (clickable to the piece entity), slots, set effects and a
  backend-resolved full-set preview. Piece details expose slot, set, variants
  and effects.

## 10. Unified selector architecture

- `EntitySelector.tsx` is the single canonical picker component: search by
  name or exact raw ID, category filter, entity result list, dynamic
  rarity/level selects restricted to authored combinations, exact variant
  display, quantity (locked to 1 for character acquisition), and a normalized
  selection object carrying entity id, raw item id, rarity, level, display
  name and icon.
- Used by Sparrow Post composer ("Canonical selector"), Welcome Mail template
  editor ("Add from canonical selector") and Catalog → Sparrow prefill,
  including full implement sets.
- Every selection is re-validated by the backend; the selector never makes an
  unsupported reward grantable.

## 11. Sparrow Post reward validation and claim verification

Backend checks on `/api/mail/preview`, `/api/mail/send` and Welcome Mail
draft/test endpoints:

- Numeric item ID exists in the canonical catalog; unresolved records are
  rejected.
- Selected entity/rarity/level must match the exact variant; conflicting
  payloads are rejected.
- Quantity must be 1..=9,999 and must not exceed an authored positive hold
  limit.
- Only supported reward classes are accepted; show-case-only records are not
  grantable.
- Character acquisition requires quantity 1 and a verified character
  definition/acquisition mapping; raw character definition IDs are refused.
- If every selected recipient already owns the character, dispatch is refused;
  if only some do, a warning is returned and claiming remains idempotent.
- Protected progression items produce an explicit warning that exact quantity
  is sent without reward-policy multipliers.
- Send re-runs the same validation; it cannot bypass checks by skipping
  preview.
- Claim-once is enforced by the existing per-account MailState claimed list;
  each claim is saved atomically and the server's `use_type=6` grant is now
  idempotent. Duplicate claims/deliveries do not duplicate roster entries.
- Tested through `corrections_api` (invalid IDs, zero quantity, wrong
  character quantity, already-owned character, valid test delivery, exact
  save/mail files) and server unit tests (character grant idempotency).

Limitation: the mailbox claim transaction still spans the per-account mail
state file and progression save; if the process crashes between those writes,
the next login reconciles from persisted state, but there is no database
transaction guaranteeing all-or-nothing across files. This is recorded as a
Phase III transaction boundary.

## 12. Welcome Mail lifecycle and persistence design

Template document: `<data_dir>/blueprint/welcome_mail.json` (schema 1) with
`enabled`, optional `active` revision snapshot, `draft`, revision history and
next revision number. Server ledger: `<data_dir>/blueprint/welcome_deliveries.json`
(schema 1) owned by the game server. Blueprint test history:
`<bp_dir>/welcome_test_history.json`.

Lifecycle:

1. Draft save validates subject/body/sender limits and every attachment against
   the canonical catalog; saving a draft never changes the active template.
2. Activation requires the typed confirmation `ACTIVATE WELCOME MAIL`, copies
   the draft into a numbered immutable revision, sets it active and enables
   automatic delivery.
3. Disable (`DISABLE WELCOME MAIL`) stops creation of new automatic
   entitlements without deleting the active revision or previously delivered
   mail. Enable (`ENABLE WELCOME MAIL`) re-enables the existing active
   revision after re-validation.
4. New account registration boundary: the Tinsley client has no separate
   registration RPC; an account is new when `CS_Account_Login` finds no
   progress file and no existing save artifacts. At that point, before the
   login response completes, the server creates a durable entitlement and an
   immutable delivered-mail snapshot containing the current active revision's
   sender, subject, body, attachments and revision number.
5. The mailbox (`20600`), unread notice and claim path merge ledger deliveries
   alongside static and admin mail. Delivery is once per account: the ledger
   entitlement id is `welcome:<account>` and repeated calls or concurrent
   logins are serialized and deduplicated.
6. Reconnect, relog and server restart do not create another delivery.
   Existing accounts (any existing progress/prog/chars/team save file) are
   never granted. Editing the template later never mutates delivered
   snapshots.
7. Claiming marks the ledger entry claimed for Blueprint statistics.
8. Test delivery validates against the chosen tester account (including
   duplicate character ownership), writes a normal admin mail with a `[Test] `
   subject prefix and `welcome_test_*` batch id, and never creates an automatic
   entitlement. It is distinguishable in the mailbox and in history.

Crash-safety statement: the entitlement ledger write is atomic at the file
level and occurs before login completes, so an interruption after entitlement
creation still delivers on the next mailbox query. There is no database-level
atomicity across registration, mailbox and progression files. The Phase III
transaction boundary must cover: account registration + entitlement creation,
entitlement delivery + mailbox snapshot read, and claim state + reward grant
progression save in one transaction.

## 13. Rarity and operational status design tokens

Centralized in `crates/tinsley-blueprint/web/src/styles-tokens.css` and
imported last so they win over older brighter overrides:

| Token | Value |
|---|---|
| Unranked / Rarity 0 | `#8C97A6` (also dashed diamond + "Unranked" label) |
| Rarity 1 | `#929EAC` |
| Rarity 2 | `#83AE96` |
| Rarity 3 | `#7DA5CE` |
| Rarity 4 | `#AA95C8` |
| Rarity 5 | `#D5AC70` |
| Running / success | `#83AE96` |
| Stopped / neutral | `#929EAC` |
| Starting / info | `#7DA5CE` |
| Stopping / degraded / warning | `#CBB77C` |
| Failed / error | `#C47F82` |
| Unknown / unavailable | `#6F7C8D` |

Core palette (Midnight `#101824`, Steel `#1A2737`, Antique Gold `#C6AE7D`,
Ivory `#E4EAF2`, Slate `#91A1B6`) and Antique Gold primary-action accent are
unchanged. Color is paired with text labels and icons; unranked is visually and
textually distinct from Rarity 1; no saturated backgrounds or neon accents.

## 14. Quest Inspector improvements

`GET /api/quests/inspect` now chooses the inspected primary quest by explicit
priority: active tracked quest > active main progression > active side quest
with progress > accepted active progression > completed/historical persisted
pointer. The persisted pointer is returned separately as `persisted_pointer`
with its completed flag and is displayed as historical context, never as the
current objective when a higher-priority active quest exists. The response
includes `primary_selection.category`, reason and priority order. Existing
current/final objective distinction remains; Quest Inspector UI labels the
selection category and shows the priority chain. Test fixture verifies a
completed pointer with an active tracked quest selects the tracked quest.

## 15. Build provenance investigation

Discrepancy: the owner acceptance preview showed Foundry Build commit
`63376fa`, while implementation was reported as `04a837b` and documentation as
`66168a9`.

Root cause: `compute_build` in the Blueprint binary ran `git rev-parse --short
HEAD` against the repository at runtime. The binary was compiled from the
implementation tree at `04a837b` (binary SHA-256
`6fe58d7afe56a78eb0b37868de12984b790e01c757d641cc96a3fe77b3ec2e34`), then the
documentation commits `66168a9` and `63376fa` moved repository HEAD. Foundry
therefore displayed the current checkout HEAD, not the build commit.

Fix: `crates/tinsley-blueprint/build.rs` embeds at compile time the full commit,
short commit, branch, working-tree dirty flag and build time. `BuildMeta`
reports `commit` as the embedded build commit with `commit_source:
"embedded_at_build"`, and reports runtime repository HEAD separately as
`repo_head`. `/api/overview`, `/api/foundry/summary`, diagnostic bundles and UI
labels expose "Build commit (embedded at build)" plus desired/observed fields.
Frontend bundle provenance remains the committed `web/dist` assets referenced
by `web/dist/index.html`; dataset provenance includes binary SHA-256, client
version, dataset version and metadata SHA-256 pins.

Release hygiene audit result: current HEAD tracks 415 files; the current tree
contains no save files, mail/config state, credentials, `.env`, recordings,
raw captures, or screenshot files. Three docs/screenshots were removed from the
tree previously, but 22 `.webp` screenshots from `docs/blueprint/screenshots/`
(added in `2d4320a`, removed in `04a837b`) remain recoverable from Git history
and may contain private game artwork. They are not in the current tree and are
excluded by `.gitignore`, but history must be rewritten or a fresh repository
created before any public distribution. No history rewrite, force-push or
destructive cleanup was performed; this requires explicit owner approval.
`docs/images/icon.png` remains tracked as the project's own brand icon.

## 16. Official patch-aware metadata foundation

- `extract_entities.py` is deterministic (sorted JSON, no timestamps), records
  schema 1, generator path, rules, source SHA-256 for every input and
  `source_client_version` detected from `manifest_live_*.json`.
- `extract_metadata.py` remains deterministic and byte-identical on
  regeneration.
- `tools/blueprint/check_catalog_drift.py` regenerates both artifacts into a
  temporary directory and reports identical/different SHA-256, source client
  version changes, added/removed/changed raw records, added/removed/changed
  canonical entities and correction counts. It never writes committed files;
  exit 1 signals drift.
- Ambiguous relationships are explicit (`unresolved` map, per-entity
  provenance/confidence, sibling-consensus warnings, raw icon paths retained).
- Full official patch synchronization/release pipeline is intentionally out of
  scope for this milestone.

## 17. Security and persistence limitations

- Preserved authentication, session validation, RBAC, CSRF, admin elevation,
  typed confirmations, audit logging, offline-only mutation rules and
  Developer Mode safeguards. New endpoints require an authenticated session;
  Welcome Mail mutations require GM-or-higher and typed confirmations; catalog
  endpoints are read-only.
- Metadata enrichment reads authored files only and never writes player saves.
- Frontend entity IDs, variants, quantities and reward selections are treated
  as untrusted and re-resolved on the backend.
- Known limitations / Phase III transaction boundaries:
  1. JSON file persistence has atomic per-file writes, not multi-file database
     transactions (registration + entitlement, claim + progression save).
  2. Welcome Mail automatic trigger is tied to first successful account login
     initialization because the client has no separate registration RPC; the
     entitlement is recorded at that boundary and delivered when the mailbox
     is available.
  3. Rewards & Economy and Developer Mode still use the older picker UI
     (backend validation remains authoritative).
  4. Service lifecycle desired state is persisted locally; external manual
     process termination without a recorded start is reported as `unknown` or
     `failed` only when it was previously observed running under desired
     running. An externally started service whose ownership cannot be verified
     is `degraded`, not healthy.
  5. Restricted screenshots remain in Git history as described in §15.
  6. Real game-client verification was not performed for this milestone.

## 18. Automated and gameplay regression results

Recorded at implementation time (commands executed in this workspace):

- Rust workspace debug: 264 server unit tests (including 6 Welcome Mail tests
  and duplicate-character test), Blueprint unit/auth/data/ops/refinements/
  semantic/corrections tests, policy tests, tools 0 — all passed. Full release
  workspace run results are recorded in the final handover addendum below.
- `npm run build` in `crates/tinsley-blueprint/web`: `tsc --noEmit` clean and
  Vite production build succeeded.
- Determinism: regenerating `entities.json` and running
  `check_catalog_drift.py` reported zero drift for both entities and metadata;
  metadata SHA-256 unchanged.
- Blueprint integration test `corrections_api`: 2 passed (canonical search/raw/
  correction/priority inspection; equipment set resolution + Welcome Mail
  workflow including invalid inputs, activation, test delivery, duplicate
  character rejection, disable and audit entries).
- Gameplay regression: the 910-quest isolated protocol sweep from the previous
  accepted implementation was **807 passed, 45 not drivable, 58 not eligible,
  0 failed**; natural 648, fixture-assisted 159, evidence-blocked 103, matching
  the protected baseline. This milestone changes only Blueprint admin surfaces,
  mail/welcome server code and character acquisition idempotency; it does not
  alter quest execution logic. The final full sweep figures after the final
  commit are recorded in the handover addendum.

## 19. Browser, runtime and visual verification

- Frontend compiled with strict TypeScript and production Vite build; new CSS
  tokens and components have no build errors.
- Automated API/unit verification covers selector resolution edge cases
  (invalid rarity/level, character quantity, duplicate ownership, unknown IDs,
  set incompatibility).
- Runtime verification plan and execution results (isolated preview, PID/ports,
  browser checks, no recurring CMD windows, no orphan QA processes) are recorded
  in the final handover addendum after the clean rebuild and preview launch.
- Screenshot capture of representative final views is local-only under the
  gitignored `docs/blueprint/screenshots/` directory (canonical character/item
  catalog, variant selector, corrected epiphanies, set explorer, Welcome Mail,
  active Quest Inspector, service lifecycle, mobile layout). Restricted
  artwork screenshots are not committed.

## 20. Remaining blockers and Phase III handover recommendations

Status after final Phase II closure (2026-12-28): the comprehensive Phase III handover is
now `docs/architecture/PHASE-III-HANDOVER.md`; this list is retained as the earlier pass
milestone record.

Remaining blockers / limitations (none blocks this milestone's acceptance):

1. Git history still contains 22 earlier screenshot `.webp` files under
   `docs/blueprint/screenshots/` (removed from tree but recoverable). Owner
   decision required before public distribution; do not rewrite without
   approval.
2. Phase III must introduce a shared persistence layer / database migration
   covering Welcome Mail entitlements, mailbox snapshots, claims, audit and
   progression transaction boundaries. See `docs/architecture/PHASE-III-HANDOVER.md`
   sections 3 to 18.
3. Consolidate Rewards & Economy and Developer Mode picker UIs onto
   `EntitySelector`.
4. COMPLETED: real-client verification of character acquisition claim, duplicate
   ownership behavior and Welcome Mail in-client presentation was performed by the
   owner on the final implementation and accepted on 2026-12-28. See
   `FINAL-ACCEPTANCE-RECORD.md` and `PHASE-II-CLOSURE.md`.
5. Official patch synchronization automation is not implemented (foundation
   only: deterministic extraction, source version, drift report).
6. Unresolved authored content remains explicit: QA-003/004/005/006 evidence
   blockers, 9 unresolved character template raw records, 2 epiphany
   descriptions with unresolved authoring parameters, 718 variants with no
   authored description text.

Phase II closure checklist: commits, clean tree, verification results and
final owner-acceptance preview are completed in the handover addendum appended
after the clean commit/build cycle.


---

## Handover addendum — clean rebuild, final sweep and owner preview

Recorded after the final clean build and verification cycle:

### Commits and build provenance

- Implementation (canonical entities, Welcome Mail, lifecycle/provenance,
  metadata drift, docs): `320e855cec6661053c30c7620416c74359d5998f`.
- Build provenance clean-tree fix: `f9bf54033801f4ebcfa43e78344c71657dfce5f7`.
- Tablet search-trigger layout fix (CSS + rebuilt `web/dist`):
  `023b119727049b65c6daf4f26d564ed6029ee16c`.
- Closure documentation commit: the commit containing this addendum (see
  `git log -1` on branch `feature/phase-ii-blueprint`, `dd4cd671...` was the
  first closure commit). It follows the build intentionally: the preview
  binary reports its embedded build commit `023b119` and separately reports
  `repo_head`, which is sampled when the Blueprint process starts; after any
  later docs commit the two differ until the next Blueprint restart, which is
  the intended provenance distinction from §15.

Release binaries built from clean tree at `023b119` (build time
`1798386775142` ms):

| Binary | SHA-256 |
|---|---|
| `target/release/tinsley-blueprint.exe` | `d75246a2e7c4c107470acb05d376b3d58313d806b5b1861105c8eb04401c0de6` |
| `target/release/tinsley-server.exe` | `18aa252642e2cef98a589d80b69b2bd01d8aa2ef5be7769ce635ba19608ee2e6` |
| `target/release/tinsley-tools.exe` | `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e` |

Live preview verification of `/api/overview` and `/api/foundry/summary`
returned `commit=023b119727049b65c6daf4f26d564ed6029ee16c`,
`commit_source=embedded_at_build`, `working_tree_dirty=false`,
`repo_head=023b119...`, `binary_sha256=d75246a2...` at the time of launch.
Frontend production bundle: `web/dist/assets/index-BF1xoN8H.js` and
`web/dist/assets/index-rg1JDp6B.css`, referenced by `web/dist/index.html`.

### Automated verification

- Rust workspace debug and release: `321 passed, 0 failed, 0 ignored` in each
  profile (Blueprint: 9 unit, 9 auth_security, 2 corrections_api, 9 data_api,
  6 ops_api, 7 refinements_api, 3 semantic_metadata; policy 12; server 264
  including 6 Welcome Mail and duplicate-character idempotency tests; tools 0).
- `python tools/blueprint/test_blueprint_integration.py`: exit 0.
- `npm run build` in `crates/tinsley-blueprint/web`: `tsc --noEmit` clean and
  Vite build succeeded.
- `python tools/blueprint/check_catalog_drift.py`: `drift_detected=false`,
  entities and metadata SHA-256 identical on regeneration; source client
  version `1.0.1.21`; entities SHA-256 `3f7e4dfe8b8e4777893aa7ca6c4b66a6b6c0e7bf5cd1ff83abf9dd674a250a1b`,
  metadata SHA-256 `73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`.

### Isolated 910-quest gameplay regression (final implementation)

Executed `python tools/capture/run_isolated_quest_sweep.py --full` with
`--expect-commit 023b119... --expect-server-sha256 18aa... --expect-tools-sha256 1bbe...`
against clean pinned build; result `FULL SWEEP PASS`:

| Metric | Result | Baseline | Match |
|---|---:|---:|---|
| Passed | 807 | 807 | yes |
| Not drivable | 45 | 45 | yes |
| Not eligible for client driver | 58 | 58 | yes |
| Failed | 0 | 0 | yes |
| Natural | 648 | 648 | yes |
| Fixture-assisted | 159 | 159 | yes |
| Evidence-blocked | 103 | 103 | yes |
| Real-client verified | 0 | 0 | yes |

Dataset-lock set SHA-256:
`fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`.
Sweep JSON SHA-256:
`e45df4c34515ecb5fabfe4c8771ec8c9cb88b9ca4589996fb1f8426e38532861`.
Independent audit JSON SHA-256:
`3d2895923a83bfdc5cdbf8618da1d34a5209259be740a3266aec1dba564a702f`;
integrity PASS (0 errors, 1 existing warning: task 11002 provisional
tutorial-gacha behavior, unchanged from baseline). All provenance, natural and
fixture categories match the protected baseline. This remains protocol-level
verification, not real-client verification.

### Browser, visual and runtime verification

- Authenticated browser session checked Overview, Game Catalog (Canonical and
  Epiphanies/Implements Sets), Sparrow Post, Welcome Mail, Quest Inspector,
  Services & Builds.
- Mobile viewport 390×844: `document.documentElement.scrollWidth == 390` on
  Overview, Game Catalog, Sparrow Post, Quest Inspector and Welcome Mail; no
  element-level overflow outside the intentionally scrollable
  `.table-wrap.ws-audit-table` container on Overview.
- Desktop/narrow-tablet review found the global search trigger squeezed to
  `S…` at 764 px; fixed with a `max-width: 900px` compact (36 px icon-only)
  rule in `styles-workshop.css`, rebuilt `web/dist`, and rechecked: trigger
  width 36 px, text hidden, no horizontal page overflow.
- Service lifecycle in the isolated preview reports all four supervised
  services as `lifecycle_state=unknown`, `desired_state=null` with reason
  "no listener observed and no desired state recorded; intentional stop cannot
  be inferred", so Overview no longer shows critical attention warnings for
  unconfigured/stopped services.
- Log inspection after launch: 0 WARN/ERROR lines beyond the initial owner
  bootstrap notice; one sampler worker start line; no duplicate workers.
- Local-only screenshots saved under gitignored
  `docs/blueprint/screenshots/`: `af-epiphanies.png`,
  `af-implement-sets.png`, `af-set-detail.png`, `af-welcome-mail.png`,
  `af-quest-inspector.png`, `af-services.png`, `af-mobile-catalog.png`,
  `af-mobile-welcome-mail.png` (restricted game artwork, not committed).
- Runtime process check: only `tinsley-blueprint.exe` PID 8708 is the
  Blueprint preview; no game server, recorder or QA subprocesses remain.

### Final owner acceptance preview

- URL: `http://127.0.0.1:18798/`
- Login: username `owner`; password is in
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-owner-preview\bp\bootstrap-owner-password.txt`
  (staged isolated preview credential, never committed).
- Preview PID: `8708`; Blueprint port `18798`; reserved service ports
  `49100, 49101, 49102, 49103`.
- State directory:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-owner-preview`
  (isolated; 20 datasets, 1,011 save files staged, tester5 supplemental state
  copied; protected originals unchanged).
- Shutdown:
  `python C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-preview-tools\stop_preview.py`
  (fallback `taskkill /PID 8708 /T /F`).
- Binary: `d75246a2...` built from `023b119`; metadata `73714d2a...`,
  canonical entities `3f7e4dfe...`.

Phase II is now feature-frozen pending owner acceptance. Phase III has not
been started.

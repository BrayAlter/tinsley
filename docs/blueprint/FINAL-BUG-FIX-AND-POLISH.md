# Blueprint — Final Bug Fix, Metadata Accuracy & UI Polish

Status: implementation and browser verification complete; final isolated
regression sweep in progress; awaiting owner acceptance.
Branch: `feature/phase-ii-blueprint`.
Baseline reviewed: `ea391fd` (implementation) / `128d5a3` (documentation),
approved Gilded Workshop visual baseline.
Implementation pass: targeted corrections only; no redesign, no Phase III work.
Backend grant/reward validation, RBAC, audit logging, Welcome Mail persistence
boundaries and metadata architecture preserved.

## 1. Root causes and corrections

### 1.1 Epiphany effect controls and persistent overlay

Root causes:

1. `EntityCard` kept the revealed Epiphany ID in parent state through
   `onMouseEnter` / `onMouseLeave`. Opening the detail modal did not clear the
   state, and closing the modal does not produce a `mouseleave` when the cursor
   is elsewhere, so the overlay remained visible after the modal closed.
2. The overlay used `.ce-card:focus-within .eph-overlay`. After the modal closed
   and focus was restored to the card trigger, `:focus-within` continued to
   match even when the pointer was no longer over the card.
3. The visible `ⓘ Effect` button was ambiguous on desktop: hover already
   revealed the overlay, clicking the button toggled state against the CSS
   hover rule, and it looked like a no-op.
4. The hover rule was not restricted to hover-capable pointers; touch sticky
   hover could compete with the explicit toggle.

Corrections:

- `Catalog.tsx` now clears `revealedEpiphany` when opening or closing a modal,
  when search/category/mode/rarity/sort changes, and when the current entity
  disappears from the result list. Component unmount removes the state with
  the page.
- `EntityCard` uses an ID-safe toggle wrapper (`null` only clears the matching
  card; clicking toggles the current card) and no longer persists focus state
  through `:focus-within`.
- CSS overlay visibility now uses:
  - desktop only `@media (hover: hover) and (pointer: fine)` hover on
    `.ce-card:hover`;
  - keyboard focus via `.ce-card:has(.gw-card-art-btn:focus-visible)` and
    `.ce-card:has(.ce-info-btn:focus-visible)`;
  - explicit state `.eph-overlay.is-visible` for touch/click.
- The info control is hidden on fine-pointer desktop and shown as a compact
  28 px icon-only control on coarse/touch devices. It stops propagation and
  never opens the detail modal. Clicking card artwork or name opens details.
- Keyboard users retain the same overlay through focus-visible on the artwork
  trigger; screen-reader labels remain in the overlay group and button.
- Reduced-motion media rules disable overlay/card transforms.

Browser reproduction verified (desktop and mobile emulation): desktop info
button `display: none`; forced `:hover` on the card made the overlay visible
(`opacity 1`, `visibility visible`); keyboard focus-visible made it visible;
opening the detail modal then closing it and dispatching `mouseout`/blur
returned `class="eph-overlay"`, `opacity 0`, `visibility hidden`, no `.is-visible`
state, active element body; touch tap opened (`is-visible`, text populated, no
modal), a second tap closed, and category navigation left zero visible
overlays.

### 1.2 Equipment set artwork and rotation

Root cause: set entities took their visual icon from `show_type=30` set
showcase records. Those records carry unrelated Epiphany book icons
(`icon_equipment_72605125.png` etc.); the set entity copied one of those
records' icon. This was an authored showcase-icon relationship, not verified
equipment artwork.

Corrections in `tools/blueprint/extract_entities.py`:

- Set entity `icon` is now selected from the verified member equipment
  entities (first authored slot order with a local asset), never from the
  `show_type=30` showcase icon.
- Every set entity now carries `member_artwork` (entity ID, name, slot/slot
  label, verified icon, resolution, member rarity range) for all four members.
- `set_artwork_corrections` records all 16 before/after replacements
  (showcase book icon -> member equipment icon); the original showcase icon is
  retained in `technical.showcase_icon`, and raw records keep their raw icon.
- `crates/tinsley-blueprint/src/entities.rs` enriches each `member_artwork`
  entry with a local `icon_url`; the raw index exposes
  `set_artwork_corrections` and its count for the Technical & raw records
  view.

Catalog card presentation:

- `RotatingSetArt` in `EntityCards.tsx` rotates the verified four member
  artworks with a restrained opacity crossfade (0.55 s), one artwork per
  ~3.6 s, consistent contain dimensions and fixed card aspect ratio (no layout
  shift).
- Each card gets a deterministic stagger from a hash of the canonical entity
  ID (initial delay 420 ms + `hash % 9 * 170 ms`; period 3.6 s + hash-derived
  offset), so all cards do not change simultaneously.
- Interaction pause: mouse enter / focus capture pause the timer and show
  `.is-paused`; mouse leave / blur resume.
- Offscreen pause: `IntersectionObserver` (threshold 0.05) plus a passive
  document scroll/resize capture fallback maintains `inView`; timers are cleared
  while offscreen, and an additional tick guard checks the bounding rect before
  advancing. The `.is-offscreen` class was observed when scrolled below the
  viewport and the active slide stayed fixed across a 4.5 s wait; after
  scrolling back the next tick resumed.
- Reduced motion: `prefers-reduced-motion: reduce` or compact cards render a
  static 2×2 member montage (`canon-art-montage`, four verified member images)
  instead of rotating and do not start timers. Browser emulation verified
  16 cards, 0 rotators and 16 four-image montages under reduced motion.
- Timer cleanup cancels timeout/interval, animation frame, listeners and
  observer on unmount or dependency change.

Set detail header:

- `SetArtworkComposition` renders a compact 2×2 composition of the four
  verified member artworks in the 168 px detail header plate. Verified live:
  Séance Whispers header images were the four
  `T_ItemLarge_Equipment_71201121–124.png` files; Cogs of the City header
  showed four `T_ItemLarge_Equipment_71201061–64` members, not book art.
- Detailed member cards, stats, rarity/level controls and full-set attachment
  workflow are unchanged.

Set rarity presentation:

- `rarityRangeText` now falls back to the canonical `rarity_range` derived
  from member variants. All 16 set cards show `Rarity 1–5`, never `Rarity 5`.
- The set detail header badge follows the currently selected set rarity:
  R5 initial -> `Rarity 5`; choosing R1 changed the badge to `Rarity 1` while
  the secondary badge shows `Rarity 1–5 available`.

### 1.3 Centralized description resolver

Investigation of the complete pipeline:

- Raw `C_ItemUITable` rows (`c_itemuitable.data` + `c_itemuitable_10117.data`)
  supply ID, rare, Name loc ID, Desc loc ID, DescParams, BackgroundDesc,
  Icon/HudIcon and access paths.
- `data/blueprint/catalog_enrichment.json` supplies name/description fallback
  and icon file references; `data/progression.json` supplies item, equipment
  and set variant data.
- `recon/tables/c_en.data` supplies localization templates keyed by Desc loc
  ID; `recon/tables7/c_mainequipmenttable.data` supplies
  `Backstory`, `AffixDesc` and `AffixDescParams`.
- `tools/blueprint/extract_entities.py` previously substituted `{n}` literally
  with no unit/shape validation and did not parse `plural(...)`.
  `C_MainEquipmentTable` was used whenever ItemUI DescParams were empty and
  the AffixDesc ID matched the Desc loc ID, with no compatibility check.

Corrections in the centralized generator (`extract_entities.py`):

- Structured `resolve_description(text, params)` parses `{n}` and
  `{n}|plural(one=...,other=...)`.
- Unit compatibility validation: a template that directly supplies `%` after
  a placeholder rejects a parameter already carrying `%` (prevents `%%`); a
  template that supplies seconds (`s`) requires a plain numeric duration
  (prevents `80%s`); placeholders inside plural forms require numeric counts.
  Missing parameters return `unresolved_params`; incompatible units/arity
  return `invalid_params`. Post-render checks reject residual placeholders,
  literal plural syntax or `%s`/`%%`.
- C_MainEquipmentTable fallback is attempted only when ItemUI DescParams are
  empty, then validated. Incompatible fallbacks are rejected and retained as
  `description_fallback_rejected` evidence rather than substituted.
- Epiphany variants sharing a canonical entity and the exact same Desc
  localization template can inherit the unambiguous ItemUI DescParams of
  compatible siblings only when at least two compatible ItemUI variants agree
  on one parameter list. The inheritance is recorded with
  `description_resolution` (`agreeing_variant_ids`, `consensus_params`,
  original/rejected parameters). A structurally compatible but disagreeing
  C_MainEquipmentTable fallback is also superseded by sibling ItemUI
  consensus. This is a generic rule, not a Cinderella special case.
- Entity and variant `summary` values are only populated from resolved text;
  unresolved effects display an explicit resolution note instead of raw
  template prose. Raw templates and params remain in technical details.
- Frontend helpers `variantEffectInfo` and `setEffectInfo` in
  `EntityCards.tsx` are the single effect presentation path used by Catalog,
  Epiphany overlays, item details, Set Explorer and the shared selector used
  by Sparrow Post, Welcome Mail, Rewards & Economy and Developer Mode.
  `EntityCards.cleanText` no longer silently strips `%%`, so a future resolver
  failure cannot be hidden by presentation.

## 2. Cinderella regression findings (verified units and values)

Source evidence (`recon/tables/c_en.data` Desc 702000017):

`Ultimate DMG dealt to an enemy applies Miracle Fade to the target for {0}s.
CRITs landed on enemies affected by Miracle Fade increase Ignis DMG by {1}%.`

- Level 1, Rarity 5 item `72500017`: ItemUI `DescParams = ["15", "24"]`.
  Resolved: Miracle Fade lasts **15 seconds** ({0}s) and Ignis DMG increases
  by **24%** ({1}%). The same `["15", "24"]` params appear on the compatible
  ItemUI siblings `72100017`–`72500017`.
- Level 60, Rarity 5 item `72805175`: ItemUI `DescParams` is empty.
  C_MainEquipmentTable row `72805175` supplies
  `AffixDescParams = ["80%", "100%", "1%", "0.8%", "40%", "4"]`. This list
  has six values for a two-placeholder template; `80%` cannot fill a seconds
  slot and `100%` conflicts with the `%` suffix already supplied by the template. It is therefore not a valid
  resolution of this template and is rejected; the displayed `80%s` and
  `100%%` were resolver artifacts, not an 80-second duration or valid units.
- Since all five compatible ItemUI siblings (Rarity 1–5) agree on `["15","24"]`
  for the same canonical entity and exact Desc template, item `72805175`
  resolves from sibling consensus to the same authored effect:
  **15s / 24%**. The rejected fallback remains visible in
  `description_resolution.fallback_rejected` and Technical details, and if
  future game data supplies valid ItemUI params for that record the resolver
  will use them directly.
- The duplicate static header description was removed from the detail modal
  header. The single effect section is driven by the selected variant; browser
  verification switched Rarity 5 Lv 1 -> Lv 60 and the badge changed
  `Lv 1` -> `Lv 60` while the effect remained the consistent resolved
  15s/24% text. Raw template `{0}s/{1}%` and the rejected 80%/100% candidate
  remain in Technical details.

## 3. Séance Whispers effect consistency findings

All authored values were compared before choosing a resolver policy:

- Set entity `implement-set:12` (`Séance Whispers`) has 162 set records in
  the artifact; the selected showcase records split into two authored
  parameter families:
  - `72010012`–`72050012` and `72060012` (Lv 20–70 `Set of 4:` records):
    `["125", "20.2", "50"]` -> 125% UCE requirement, **20.2%** Resonance CRIT
    Multiplier increase, 50s.
  - `72000012` (un-suffixed), `72600012` (Lv 60), `72700012` (Lv 70),
    `72800012` (Lv 80): `["125", "28.8", "50"]` -> **28.8%**.
- All four equipped equipment pieces across all 20 authored rarity/level
  variants each (80 piece-variant records total) carry the same conditional
  text prefix and **`["125", "20.2", "50"]`**. The Sparrow Post piece
  `Forgive Me...` Rarity 5 Lv 70 item `71705124` specifically resolves
  `125% / 20.2% / 50s`.
- Therefore the equipped 4-piece bonus is derived from the four verified
  member equipment variants, which agree on 20.2%. Set Explorer and Sparrow
  Post now both display 20.2%, with the same authoritative helper path.
- The 28.8% value is not silently forced to 20.2% and not hidden: it remains
  in the set's raw variants and is recorded as explicit
  `set_effect.conflicts` (4 entries for Séance: `72000012`, `72600012`,
  `72700012`, `72800012`) plus a visible conflict note in the Set Explorer and
  in Technical details. Across all sets, five sets (4, 6, 7, 10, 12) have 20
  such numeric conflicts; other wording-only differences (e.g. set 15 phrase
  "unleashes" vs "uses") are retained as `wording_only_variants` without being
  mislabelled as value conflicts.
- Distinction in the UI: equipment pieces label this text **Conditional
  4-piece set bonus** (or Individual equipment effect if no set prefix is
  present); set cards/details label **4-piece set bonus** and keep it separate
  from individual base stats; Epiphany effects label **Epiphany effect**.

## 4. Localization pluralization

- Catalog scan found one parameterized localization construct in item
  descriptions: `{n}|plural(one=...,other=...)` (220 source templates; 238
  uses). No other pipe construct was found in the catalog description text.
- The resolver selects `one` when the numeric parameter is exactly 1 and
  `other` otherwise (including 0), validates the count is numeric, and leaves
  the source template untouched in `description` and `description_template`.
- Before: 219 resolved descriptions displayed literal `|plural(...)` prose
  (examples: `Elitism`, `Centuries of Wisdom`, `Thunderous Strike`). After:
  0. `1 stack of Lightning` is produced for singular counts; counts > 1
  produce `stacks`.
- Raw templates remain available in Technical details and the technical raw
  record JSON; ordinary administrator-facing text contains no unresolved
  `plural(...)` syntax.

## 5. Catalog-wide metadata audit (before / after)

Artifact comparison (`docs/blueprint/catalog-description-audit.json` and
summary `docs/blueprint/catalog-description-audit.md`):

- Before artifact SHA-256: `3f7e4dfe8b8e4777893aa7ca6c4b66a6b6c0e7bf5cd1ff83abf9dd674a250a1b` (`ea391fd` artifact).
- After artifact SHA-256: `229793986ff1fcbfdf42bf600e2615ecfcba2198836d05ba702daf186f8e0be5`.
- Audit JSON SHA-256: `751bbc4607f1735befbf1aa770d73c2d5e3c1690c737d236fa00a29976bded63`.

| Metric | Before | After |
|---|---:|---:|
| Raw records / canonical entities | 3,511 / 1,922 | 3,511 / 1,922 |
| Descriptions inspected (raw; every record accounted once) | 2,784 | 2,784 |
| Malformed resolved units/placeholders | 258 | 0 |
| - double percent `%%` | 22 | 0 |
| - percent-seconds `%s` | 17 | 0 |
| - literal `|plural(...)` | 219 | 0 |
| - residual `{n}` placeholders | 0 | 0 |
| Raw localized `plural(...)` source templates (retained) | 220 | 220 |
| Status resolved (raw) | 2,782 | 2,783 |
| Status unresolved_params | 2 | 0 |
| Status invalid_params (explicit) | 0 | 1 |
| Variant-inconsistent entities | 32 | 5 (all explicit set conflicts) |
| Sibling consensus corrections | 0 | 29 |
| Set effect numeric conflicts retained | 0 | 20 |
| Set artwork corrections (showcase -> member) | 0 | 16 |

Remaining explicitly unresolved value:

- `21501011` **Sulfonate** — ItemUI `DescParams = ["16","000","11%","12"]`
  against template `For {0}s ... {1} ATK for {2}s ...`. Parameter 2 is `11%`
  in a seconds slot; resolver returns `invalid_params`, no resolved prose, raw
  template/params retained. It is displayed with an explicit unresolved-effect
  note rather than malformed `11%s` text. Other unusual authored values
  (`000`) are not invented or normalized.

No parameter values were fabricated. Corrected parameter provenance for all 29
sibling-consensus records (including Cinderella `72805175`) and all 16 set
artwork corrections is recorded in the audit JSON under
`after.sibling_consensus_resolved`, `after.set_effect_sources` and
`after.set_artwork_corrections`.

## 6. Unified selector polish

- Ordinary technical provenance removed from the visible configuration:
  raw item ID line, icon filenames, `sibling_consensus` mapping text and
  inheritance notes are now inside a collapsed `Technical details` disclosure.
  Browser check for Bloodline Feud raw ID search `72405065`: visible
  configuration text contained no `sibling_consensus`, no `Item ID`, no
  `icon_equipment_` filename; `details.open` was false. Opening it revealed
  canonical entity ID, raw item ID `72405065`, variant ID, record/reward class,
  artwork used `icon_equipment_72705135.png`, original artwork path
  `.../icon_equipment_72405065...`, mapping provenance `sibling_consensus`,
  description params/source, raw template, technical warning text, provenance
  JSON and technical raw record.
- Warnings affecting reward validity, grant safety or identity (not classified
  as technical provenance) remain in the visible warning list with `role="alert"`.
- Character configuration (verified with `Alf`, character `1004`): fixed
  rarity shown read-only as `Rarity 4` with `Fixed for this character · no
  rarity selector applies`; no rarity chip group, no drop/equipment level
  field, no quantity input; explicit `Grants one character. Quantity is fixed
  to 1; duplicate ownership resolves idempotently.`; verified identity block
  showing character definition `1004`, grant mechanism `Character acquisition`,
  ownership idempotency, and verified character attribute/identity text
  (`Character Reactor Attribute: Ignis, Identity: Hero`); raw acquisition item
  `11041004` remains in collapsed Technical details. Backend quantity
  validation and character grant mechanism unchanged.
- Multi-variant selector variant list uses readable rarity/level labels rather
  than raw item IDs in the ordinary list. Set-specific effect conflicts are
  available in the selector Technical details as well.

## 7. Welcome Mail polish and verification

- Test Delivery selects now use the themed Blueprint `.select` control
  (`class="select wm-select"`, dark navy background `rgba(7,13,20,0.68)`,
  ivory text) with the same language as other administrative selects.
- New shared `components/MailPostcard.tsx` reuses the approved Sparrow Post
  postcard markup/classes (`sp-postcard`) and `MailItemTiles` for both Sparrow
  Post and Welcome Mail. Welcome Mail passes automatic semantics overrides:
  recipient `To · Newly registered accounts (automatic, once per account)`,
  sender from the draft, time line `Draft preview · not sent`, footer
  `Automatic delivery on successful registration · once per account ...`,
  seal `Draft preview / NOT SENT`, and explanatory note. The postcard never
  says `Delivered on send` or `Sealed on send` for Welcome Mail; verified
  absent from rendered text.
- Preserved structure and functionality: draft template, sender, subject,
  message, attachments via canonical selector, explicit activation, revision
  history, activation/disable/enable confirmations, test delivery, immutable
  snapshots, once-per-account onboarding entitlement, audit history.
- Isolated-account lifecycle verification (temporary directories only;
  no protected saves touched):
  - `welcome_mail::tests::disabled_or_missing_template_creates_no_entitlement`
  - `welcome_mail::tests::entitlement_is_once_per_account_even_concurrently`
  - `welcome_mail::tests::template_edit_does_not_change_delivered_snapshot`
  - `welcome_mail::tests::existing_account_is_not_granted_and_deleted_is_filtered`
  - `welcome_mail::tests::invalid_template_is_rejected`
  - `welcome_mail::tests::claimed_state_survives_ledger_reload`
  - `welcome_mail::tests::restart_reconnect_and_repeated_claims_do_not_duplicate`
  - `corrections_api::equipment_set_resolution_and_welcome_mail_workflow`
    (draft does not activate, activation requires exact confirmation, creates
    revision 1, test delivery uses `[Test] ` subject and `welcome_test_` batch,
    test delivery leaves no `welcome_deliveries.json` automatic ledger,
    character ownership/quantity rejection, disable preserves active config and
    blocks new automatic entitlements, audit entries written).

## 8. Browser interaction verification evidence

All checks performed against the isolated preview build with local staged
data; screenshots are local-only and gitignored under
`docs/blueprint/screenshots/` (`polish-*.png`):

- Epiphany hover (forced `:hover` pseudo-state with transition disabled only
  for deterministic style readback): overlay `opacity 1`, `visibility visible`;
  desktop Effect button `display none`; keyboard focus-visible also
  `opacity 1, visibility visible`; detail modal opens and closes cleanly;
  after close + mouseout/blur overlay `opacity 0`, `visibility hidden`, class
  no `.is-visible`; touch tap toggles on/off without opening modal; category
  navigation leaves 0 visible overlays. Screenshots:
  `polish-epiphany-hover.png`, `polish-epiphany-keyboard-focus.png`,
  `polish-epiphany-detail.png`, `polish-epiphany-after-close.png`,
  `polish-mobile-epiphany-overlay.png`.
- Set catalog: 16 set cards, 16 rotators, four slides each; deterministic
  stagger produced initial active indices `[3,0,2,1,3,1]`; after ~4.8 s
  `[0,1,3,2,0,2]`; hover pause held active index 3 for 4.2 s; offscreen below
  viewport class included `is-offscreen`, active stayed 3 for 4.5 s, then
  resumed after scroll back; reduced motion showed 16 static 4-image montages
  and 0 rotators. Rarity labels all `Rarity 1–5`.
  Screenshot: `polish-sets-catalog.png`.
- Set detail: Séance Whispers header 2×2 images were the four verified member
  equipment assets; header badge Rarity 5 changed to Rarity 1 when R1 was
  clicked; members resolved to item IDs `71701121`–`71701124` at R1 Lv 70;
  effect 20.2%; visible conflict note names `72000012, 72600012, 72700012,
  72800012`; Technical details include the conflict; Cogs of the City header
  shows its four member assets. Screenshot: `polish-set-seance-detail.png`.
- Cinderella: default Rarity 5 Lv 60 shows effect 15s/24% and no conflicting
  static header summary; switching Lv 1 -> Lv 60 updates the selected badge
  while effect remains resolved 15s/24%; no `%s`/`%%`/literal plural visible.
  Screenshots: `polish-cinderella-default.png`, `polish-cinderella-lv1.png`,
  `polish-cinderella-lv60.png`.
- Selector: Bloodline Feud raw ID search resolved variant `72405065`; visible
  config contained no technical strings; collapsed Technical details opened
  to show raw ID, original and corrected artwork paths, mapping provenance,
  raw template and technical warnings. Character Alf shows fixed rarity, no
  rarity chips, no level field, no quantity input, identity `1004`, one-character
  grant statement, and raw item `11041004` only in technical details.
  Screenshots: `polish-selector-technical-collapsed.png`,
  `polish-selector-technical-open.png`, `polish-selector-character.png`.
- Welcome Mail: both selects `select wm-select` with themed computed dark
  background and ivory text; shared postcard present; time line
  `Draft preview · not sent`; seal `Draft preview / NOT SENT`; footer automatic
  delivery text; rendered postcard did not contain `Delivered on send` or
  `Sealed on send`. Screenshots: `polish-welcome-mail.png`,
  `polish-welcome-test-controls.png`, `polish-mobile-welcome.png`.
- Mobile (390×844): selector modal 374×776 with footer bottom 792, document
  width 390 and no page overflow; Welcome Mail document width 390, postcard
  328 px within 358 px card. Screenshot: `polish-mobile-selector.png`.
- No console exception observed during the checks; TypeScript and production
  Vite build clean.

## 9. Automated regression results

- `npx tsc --noEmit`: clean.
- `npm run build`: succeeded (`✓ built in 1.31s`).
- Python resolver/artifact regression tests:
  `python tools/blueprint/test_description_resolver.py` — **9 passed**
  (plural singular/plural/zero, unit validation, missing params, artifact
  Cinderella, Séance consistency, set artwork, no malformed resolved text).
- Rust workspace debug: **326 passed, 0 failed** (last debug run includes
  9+9+2+9+4+6+7+3+12 blueprint/integration suites and 265 server tests).
- Rust workspace release: recorded in handover addendum after final clean
  build.
- Catalog drift check: zero drift; regenerating `entities.json`/`metadata.json`
  into a temporary directory matched committed artifacts; metadata unchanged
  (`entities` artifact `22979398...`, metadata `73714d2a...`).
- Gameplay regression sweep: final isolated 910-quest sweep after metadata
  and resolver changes is launched from the clean implementation commit; exact
  results and hashes are in the handover addendum below.
- Existing backend/API suites remain green: reward validation, set resolution,
  entity raw search, canonical entities, welcome mail, security, data API,
  ops API, semantic metadata and refinements tests all passed.

## 10. Remaining limitations

1. Real game-client verification was not performed; browser, API and
   protocol-level evidence only.
2. `21501011` Sulfonate effect values are explicitly unresolved due to
   incompatible authored parameters; no replacement values were invented.
3. Five equipment sets (4, 6, 7, 10, 12) retain explicit numeric conflicts
   between authored set showcase records and equipped member consensus; the
   equipped member consensus is displayed and every conflict is preserved in
   the artifact, technical details and audit JSON.
4. Refinement-dependent stat increases remain unmodeled; combined and member
   stats are labeled as unrefined authored base values.
5. Rotation is a presentation aid over verified member artwork; art is
   restricted/local-only and remains gitignored.
6. Welcome Mail verification uses disposable isolated accounts/unit/integration
   fixtures; no live shared-server registration was performed.

## 11. Build provenance and handover

Exact final commit, binary hashes, sweep results, preview PID/ports, URL,
login instructions, shutdown procedure and clean-tree status follow in the
handover addendum appended after the final build, release tests, sweep and
isolated preview launch. The approved visual baseline (Gilded Workshop palette
and rarity tokens) is unchanged; no Phase III work was started.


---

## Handover addendum — final build, sweep, preview and provenance

### Commits and exact hashes

- Implementation commit: `2869f1909c5f0d6b0558b66bc5907086c4324cda`
  (`blueprint: final bugfix, metadata resolver accuracy and UI polish`).
- Documentation handover commit: the commit containing this addendum
  (`git log -1` on `feature/phase-ii-blueprint`). The preview binary was built
  from the clean tree at `2869f19`; live `/api/overview` reports
  `commit=2869f1909c5f0d6b0558b66bc5907086c4324cda`,
  `commit_source=embedded_at_build`, `working_tree_dirty=false`,
  `binary_sha256=8f92c2a47975b1498244741a43531908cf10e49377b330e9c13ab9e669c423a6`.
- Release binaries rebuilt from clean `2869f19`:
  - `target/release/tinsley-blueprint.exe`:
    `8f92c2a47975b1498244741a43531908cf10e49377b330e9c13ab9e669c423a6`
  - `target/release/tinsley-server.exe`:
    `9c98da937f066432b9cb370d427883afd4ef79a4eb1415a38942d1dec6065603`
  - `target/release/tinsley-tools.exe`:
    `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`
- Artifact / audit hashes:
  - `data/blueprint/entities.json`:
    `229793986ff1fcbfdf42bf600e2615ecfcba2198836d05ba702daf186f8e0be5`
  - `data/blueprint/metadata.json` (unchanged):
    `73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`
  - `docs/blueprint/catalog-description-audit.json`:
    `751bbc4607f1735befbf1aa770d73c2d5e3c1690c737d236fa00a29976bded63`
  - Frontend production bundle in preview: `web/dist/assets/index-CzFlInGh.js`
    and `web/dist/assets/index-5Uvf5AUW.css` referenced by `web/dist/index.html`.

### Automated regression results

- TypeScript `npx tsc --noEmit`: clean.
- Vite production build: succeeded (`✓ built in 1.31s`).
- Python resolver/artifact tests: **9 passed**.
- Rust workspace debug: **326 passed, 0 failed**.
- Rust workspace release: **326 passed, 0 failed**.
- Blueprint/server cross-process integration check
  (`tools/blueprint/test_blueprint_integration.py --target-dir target/release`):
  **passed** — isolated login/save, SPA served, mail preview/send persisted,
  gateway delivered and claimed attachment once without duplication, session
  registry visible in Overview and cleared, reward policy schema v2 persisted.
- Catalog drift check: **zero drift**; regenerated `entities.json`/`metadata.json`
  match committed files (metadata unchanged).
- Final isolated 910-quest sweep at clean `2869f19`
  (`--expect-commit 2869f19... --expect-server-sha256 9c98... --expect-tools-sha256 1bbe...`):
  **FULL SWEEP PASS**:

| Metric | Result | Protected baseline | Match |
|---|---:|---:|---|
| Passed | 807 | 807 | yes |
| Not drivable | 45 | 45 | yes |
| Not eligible | 58 | 58 | yes |
| Failed | 0 | 0 | yes |
| Natural protocol passes | 648 | 648 | yes |
| Fixture-assisted | 159 | 159 | yes |
| Evidence-blocked | 103 | 103 | yes |
| Real-client verified | 0 | 0 | yes |

Dataset-lock SHA-256:
`fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`.
Sweep JSON SHA-256:
`56c8e97d3d0a1cb89e7bf91b6f04a991ad4566f9285083a816ef17ab9d7c7d39`.
Independent audit JSON SHA-256:
`8fde555a6917be237fdf08a16a8dc0948c2d841e4127e9c3b68d4a6a3b6296ac`;
integrity PASS (0 errors, existing task 11002 provisional warning only).

### Final owner preview

- URL: `http://127.0.0.1:18798/`
- Login: username `owner`; staged password file:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-owner-preview\bp\bootstrap-owner-password.txt`
- Preview PID: `44688`; Blueprint port `18798`; reserved service ports
  `49100, 49101, 49102, 49103`.
- Running build: `tinsley-blueprint.exe` SHA-256 `8f92c2a4...`, embedded commit
  `2869f19`, clean tree at build time. `/api/methods` health verified 200,
  repository branch `feature/phase-ii-blueprint`, log WARN/ERROR lines `0`;
  protected originals unchanged; 20 datasets and 1,011 save files staged;
  tester5 supplemental state preserved; one sampler worker.
- Shutdown procedure:
  `python C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-preview-tools\stop_preview.py`
  (fallback `taskkill /PID 44688 /T /F`).
- Only `tinsley-blueprint.exe` PID 44688 remains running from Tinsley; no
  sweeper/tester/recorder processes remain.

### Screenshot locations (local-only, gitignored)

`docs/blueprint/screenshots/polish-*.png`:
`polish-epiphany-hover.png`, `polish-epiphany-keyboard-focus.png`,
`polish-epiphany-detail.png`, `polish-epiphany-after-close.png`,
`polish-mobile-epiphany-overlay.png`, `polish-sets-catalog.png`,
`polish-set-seance-detail.png`, `polish-cinderella-default.png`,
`polish-cinderella-lv1.png`, `polish-cinderella-lv60.png`,
`polish-selector-technical-collapsed.png`,
`polish-selector-technical-open.png`, `polish-selector-character.png`,
`polish-welcome-mail.png`, `polish-welcome-test-controls.png`,
`polish-mobile-selector.png`, `polish-mobile-welcome.png`.
Earlier approved screenshots (`new-*.png`, `af-*.png`) remain local for
comparison.

### Remaining blockers / notes

- No blocking defect found for the requested items.
- Explicit unresolved authored value remains `21501011` Sulfonate (invalid
  params; displayed as unresolved with raw template/params in technical
  details). Five sets retain explicit authored numeric conflicts (20 records)
  between showcase records and member consensus; these are surfaced in UI and
  audit, not silently normalized.
- Real game-client verification was not performed; all verification is
  browser/API/protocol/unit/integration evidence.
- Working tree is clean after the documentation handover commit. The preview
  process records its build commit `2869f19` while `git HEAD` advances to the
  documentation commit, by design; the embedded build commit is authoritative
  for the running binary.

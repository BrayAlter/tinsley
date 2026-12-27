# Blueprint — Visual Regression, UX Restoration & Unified Workflow Integration

Status: corrective implementation and browser verification complete; final
isolated preview running; awaiting final owner acceptance.
Branch: `feature/phase-ii-blueprint`.
Baseline reviewed: `ccc8436` (owner rejection), approved internal design
reference `2d4320a` (The Gilded Workshop), external UX reference
`https://www.silverpalacebuild.com/` inspected in a live browser.
Implementation commit: `ea391fd89b89665d75009973911b8042ba1b113b`.
No backend, server, metadata or gameplay logic was changed in this pass;
successful Phase II backend work is preserved.

## 1. Root cause of the visual regression

The previous milestone replaced the approved Gilded Workshop catalog markup
with a new generic card system built while adding canonical entities:

- The approved art-first `gw-cat-*` rail, compact horizontal toolbar and
  `gw-card` artwork cards (commit `2d4320a`) were left in CSS but no longer
  used by `Catalog.tsx`. Instead every entity rendered through one generic
  `canon-card` row with a 40 px `EntityThumb`, a text summary and technical
  footer text. Characters, Epiphanies, Implements and consumables therefore
  shared a text-heavy layout, long names wrapped heavily, rows had unequal
  visual weight, and raw canonical keys such as `implement-piece:12:4` were
  shown on ordinary cards.
- Search, rarity and sort were rendered as separate full-width blocks, and
  the category rail and toolbar lacked the approved compact Gilded Workshop
  structure.
- Sparrow Post's ordinary attachment workflow was never migrated: the legacy
  `AttachmentBrowser` still queried `/api/catalog?` and displayed all 3,511
  raw records, while a separate narrow `EntitySelector` list was added beside
  it. The two workflows differed visually and functionally.
- The narrow selector modal used horizontal list rows with tiny thumbnails and
  native-looking selects; its confirmation action was below the fold on smaller
  viewports. The Game Catalog used an Epiphany "pop" that was not the required
  hover/focus/touch interaction.
- Implements sets existed only as a `Pieces / Sets` toggle rendered below the
  category chips after selecting Implements, and set details were a table of
  names without artwork, per-piece stats, combined totals, rarity/level
  controls or a full-set preview. Sets were therefore not discoverable as the
  requested explorer.
- The previous verification checked API data, TypeScript compilation and
  horizontal overflow but did not perform a rendered visual review of cards,
  hover interactions or the ordinary Sparrow workflow, so these gaps passed
  unnoticed.

## 2. Comparison with the approved Gilded Workshop implementation

Approved `2d4320a` qualities restored and retained:

| Quality | Approved implementation | Restored implementation |
|---|---|---|
| Grid | Five-column `gw-cat-grid` with 190 px minimum art cards, 12 px gutters | Same grid classes / dimensions, 14 px gutter; cards fixed equal height |
| Artwork | Square art plate occupying most of card; contained artwork with soft drop shadow | Same `gw-card-art` plate; `EntityArt` renders real 512 px catalog assets with contain/cover per category; 2×2 montage for sets when member art is loaded |
| Rarity | Small top-right badge over artwork using rarity tokens | Same badge position; shows verified range (`Rarity 1–5`) for multi-rarity variants so a range is never mislabelled as a single Rarity 5 |
| Metadata | Compact footer: name + category/ID only | Category-appropriate footer: Character name/rarity; Epiphany name/summary/variant count; Implement slot/set/variant count/set link; Set name/effect/pieces; generic name/type/variants; technical IDs moved to details |
| Toolbar | One horizontal `gw-cat-bar` with search, rarity, sort | Same compact bar: `Search | Rarity | Sort` in one row on desktop, wrapping cleanly on mobile |
| Category rail | `gw-cat-pill` rail with icons and counts | Same rail with canonical per-category totals (All items 1,922, Characters 21, Epiphanies 35, Implements 80, Motives 74, Currencies 27, Consumables 626, Materials 199, Catalysts 49, Quest items 18, Other 793) |
| Modal / drawer | Approved Gilded Workshop panel, gold focus, dark tiles | Modal XL constrained to 90vh with sticky footer, scrollable body, gold accents; technical raw object inside collapsed Technical details |

Differences that are deliberate and required by the final correction brief:
canonical grouping by default, category-specific cards (not one generic card),
Epiphany hover/focus/touch overlay, Implements Pieces / Sets explorer,
backend-resolved full-set handoff and a shared selector workspace.

## 3. Reference website inspection findings

Inspected in a real browser (`/characters`, `/epiphanies`, `/implements`,
`/implements/seance-whispers`):

- Epiphany catalog cards are compact square/5:6 art tiles: artwork at roughly
  54–62% of the tile, small main-stat label, name, rarity/level, and a
  hover-grown art state. Hover reveals the full effect, activation condition,
  and secondary stats directly on the card without layout shift. Detail pages
  carry full effects and stat tables.
- Implements are 64 fixed-stat pieces in 16 four-piece sets (Head, Neck,
  Secondary Weapon, Accessory). The page has explicit `Pieces (56)` and
  `Sets (14)` views, slot/set filters, piece cards showing art, name, slot,
  rarity and set, and separate set pages combining all four pieces at Rarity 1
  through Rarity 5 and Lv 20–70.
- The Séance Whispers reference set lists the four verified members (Save Me!
  Head, Where... Am I...? Neck, Judgement Awaits. Secondary Weapon, Forgive
  Me... Accessory), combined base stats (R5 Lv70: HP 3,528, ATK 487, HP% 25%,
  Ultimate Charge Efficiency 22.5%, DEF 248), and the separate 4-piece
  conditional effect. Reference values match Blueprint's authored calculations
  (Blueprint keeps exact fractional sums: ATK 487.5, R1 HP 1,234.8).
- Reference branding, artwork assets and third-party prose were not copied.
  Only interaction and information-presentation patterns were used. All
  Blueprint values come from the authored canonical artifact.

## 4. Restored category-specific catalog components

New shared components in `crates/tinsley-blueprint/web/src/components/EntityCards.tsx`:

- `EntityArt` — safe same-origin asset rendering with contain artwork, tall
  portrait treatment for characters, 2×2 montage for sets and an explicit
  monogram/`No artwork` fallback. No external images are fetched.
- `EntityCard` — one structure, category-specific presentation:
  - Characters: acquisition bust artwork, portrait crop, name, verified
    rarity, no redundant `Character · Character` text, no raw canonical key.
  - Epiphanies: compact artwork card, name, concise effect summary, variant
    count, and the hover/focus/touch overlay described below.
  - Implement pieces: artwork, name, slot and set name, variant count, and a
    `View set` link that opens the canonical set entity.
  - Equipment sets: representative set artwork (or 2×2 member montage once
    member art is loaded), name, concise set effect, piece count and
    `Inspect set` link.
  - Other items: compact artwork-first card, name, type (when meaningful),
    variant count and only non-redundant description summary.
- `humanStats` / `aggregateStats` — readable primary and secondary statistics
  from authored rows. Equipment main stats use the authored scale
  (`raw_value * scale / 10000`); percentage attributes use hundredths of a
  percent; flat attributes stay flat. Same-label contributions merge in
  combined set totals. Refinement-dependent increases are explicitly not
  modeled and labeled as such.
- Duplicated titles/subtitles (e.g. an item whose summary repeated its name)
  and double percent signs from authored parameter joining are suppressed at
  presentation time only; raw strings remain in Technical details.

Toolbar and rail in `pages/Catalog.tsx`:

- Desktop toolbar is one compact horizontal row: Search | All rarities |
  Sort: Name (A–Z) / Rarity / Entity ID.
- Category rail sits below with icons and per-category canonical counts.
- Implements adds a prominent `Pieces | Sets` mode bar directly under the
  rail with a one-line explanation, so the explorer is discoverable without
  opening a piece.
- Technical & raw records remains a separate view with raw ID lookup, variant
  relationship, 22 artwork correction rows, provenance and unresolved records.

## 5. Epiphany interaction implementation

`EntityCard` renders an absolute overlay inside the artwork plate (no layout
shift, no grid disruption):

- Desktop hover: CSS `:hover` reveals the overlay; the artwork scales subtly.
- Keyboard: the card artwork button and the `(i) Effect` button both expose the
  overlay through `:focus-within`; the Effect button carries
  `aria-expanded`/`aria-label`.
- Touch: the `(i) Effect` button toggles the overlay state directly, so the
  same information is available without hover.
- Overlay content: verified Epiphany name/range, full authored effect text,
  main and secondary stats, and the representative variant note (highest
  authored rarity/level, e.g. `Preview uses Rarity 5 · Lv 40`). Overlay content
  scrolls internally if long; text is not clipped.
- `prefers-reduced-motion` disables transforms/transitions.
- Clicking the artwork or name opens complete details with rarity/level
  selectors, variant-specific descriptions, main/secondary statistics,
  technical details and Sparrow Post action.

Browser verification: keyboard focus showed the overlay with Bloodline Feud's
effect and `Preview uses Rarity 5 · Lv 40`; the Effect button toggled it on
touch-sized viewports; full details showed Rarity 5 Lv 40, Break Exploit +100,
ATK 12%, Non-Break DMG Bonus 18.75%, DMG Bonus 9%, and the resolved description.

## 6. Implements Set Explorer implementation

- `Implements` → `Sets` loads all 16 canonical sets (not a generic name list).
- Set card shows representative artwork, name, set effect summary, piece count
  and an `Inspect set` action; clicking the card also opens the set.
- Set detail (modal XL with fixed header/footer and scrollable body):
  - Set effect summary at top.
  - Themed rarity chips (only rarities supported by every member) and level
    chips (only levels where every member has exactly one authored variant).
  - Backend validation on every change through `POST
    /api/catalog/sets/resolve`; incompatible selections show explicit errors
    and no attachments.
  - Four member cards with artwork, slot, name, rarity/level/item ID and
    authored main/secondary stats, plus `View piece details` navigation to the
    piece entity.
  - `Combined base equipment stats` summed from the resolved variants, labeled
    as unrefined authored base values (refinement not modeled), separate from
    `Set effect & conditions`.
  - `Prepare full set in Sparrow Post (4/4)` is enabled only when every piece
    resolves; it prefills all four variants and navigates to Sparrow Post.
- Séance Whispers verified live: members `"Save Me!"` Head, `"Where... Am
  I...?"` Neck, `"Judgement Awaits."` Secondary Weapon, `"Forgive Me..."`
  Accessory. R5 Lv70 combined: ATK +487.5, DEF +248, Max HP +3,528, Max HP 25%,
  Ultimate Charge Efficiency 22.5%. R1 Lv70: ATK +161.93, DEF +86.8, Max HP
  +1,234.8, Max HP 7.5%, UCE 6.75%. Preparing the set produced four Sparrow
  attachments with the exact item IDs 71705121–71705124.

## 7. Unified Sparrow Post workflow

- Removed the legacy raw-catalog `AttachmentBrowser` (3,511 raw records) and
  the separate `Canonical selector` button. The ordinary attachment workflow is
  now one `Add attachments` button that opens the shared canonical workspace.
- The workspace is wide (min(1180 px, 96vw), 88vh) with two regions:
  - Left: artwork-first canonical grid, search by name or exact raw ID,
    category chips, rarity filter, sort, count and already-attached count.
  - Right: large artwork, canonical name/category/slot/set, rarity-range line,
    themed rarity chips and level chips restricted to authored combinations,
    exact selected variant, variant statistics, effect, warnings, quantity,
    and character acquisition lock to 1.
- Sticky footer always visible: `Done · N added` and `Add selected variant`;
  the footer explains when no entity is selected or when the exact variant is
  already attached.
- Multi-add mode keeps the workspace open so several canonical entities and
  different valid variants of the same entity can be added; the composer
  attachment list supports quantity edits and removal, shows rarity/level,
  and preserves selections while returning to browsing.
- The delivery preview postcard and server preview continue to validate on
  the backend; full-set prefill appeared as four attachment rows and the
  postcard `ENCLOSED · 4`.
- Raw-ID search remains available inside the workspace; there is no separate
  unvalidated raw grant path in the ordinary workflow.

## 8. Shared selector integration across Blueprint

| Surface | Integration | Verified |
|---|---|---|
| Game Catalog | Canonical detail selects exact variant; `Prepare in Sparrow Post`; full set preparation | Yes, full set → Sparrow |
| Sparrow Post | Shared workspace, multi-add mode, already-attached detection | Yes, 1 filter + 4 full-set attachments |
| Welcome Mail | Shared workspace, single-add, clears on save; `Add from canonical selector` opens new workspace | Yes, search Alf resolved character; attachment added |
| Rewards & Economy | All seven legacy `ItemPicker` fields replaced with `EntityPickField` opening the shared workspace | Yes, protected-item field opened workspace |
| Developer Mode | Player dossier Add item dialog uses `EntityPickField` opening the shared workspace | Yes, tester5 offline dev dialog opened workspace |
| Implement Set Explorer | Shared `EntityArt`, rarity/level chips and backend resolution; full-set handoff | Yes |

Legacy retirement: `ItemPicker` (raw `/api/catalog?q=` typeahead) was removed
from `CatalogBits.tsx`; no page imports it. The old `AttachmentBrowser` code
and its raw-record grid were removed from `Sparrow.tsx`. Backend reward
validation remains authoritative for every path; the raw-ID Technical record
lookup remains read-only diagnostics.

Known context-specific difference: entity selection by name in the shared
workspace ranks exact name matches first, then characters, Epiphanies, sets,
pieces and generic items. Searching `Alf` puts the Alf character acquisition
entity first, ahead of generic items such as `Alf Plush`.

## 9. Design token consistency

- Core palette unchanged: Midnight `#101824`, Steel `#1A2737`, Antique Gold
  `#C6AE7D`, Ivory `#E4EAF2`, Slate `#91A1B6`.
- Extended rarity tokens unchanged (`#929EAC`, `#83AE96`, `#7DA5CE`, `#AA95C8`,
  `#D5AC70`) and operational status tokens unchanged.
- New `styles-canonical.css` uses the centralized `--rar*`, `--gw-*`, `--gold`,
  `--ivory`, `--slate`, `--w-line` tokens; no neon, saturated primary colors or
  bright glow. Rarity chips and badges always include text (R1–R5 / Rarity
  label), and status/rarity are never color-only.
- Native-looking gray selects/inputs were replaced with themed `.esel-select`,
  `.esel-chip-row` buttons and dark inputs consistent with the Gilded Workshop.
- Approved logo, sidebar branding, login design and unrelated pages were not
  modified.

## 10. Requirement-by-requirement acceptance matrix

Status legend: Pass = implemented and verified in the running app/browser;
Partial = implemented with a documented gap; Blocked = environment/data
limitation; Fail = not met.

### Previous Final Owner Acceptance Corrections requirements

| Requirement | Location | Navigation path | Browser verification / evidence | Status |
|---|---|---|---|---|
| Restore art-first category cards | `EntityCards.tsx`, `Catalog.tsx`, `styles-canonical.css` | Game Catalog | 1440 px screenshot `new-catalog-desktop-cards.png`; 5-column equal cards, large artwork; mobile screenshot | Pass |
| Characters portraits and no duplicate IDs | `Catalog.tsx` category Characters | Game Catalog → Characters | `new-catalog-characters.png`; 21 cards, acquisition bust art, no duplicate Alf/Argos etc. | Pass |
| Epiphany cards + hover/focus/touch | `EntityCard` overlay + `styles-canonical.css` | Game Catalog → Epiphanies | `new-epiphany-focus.png`, `new-epiphany-hover.png`, `new-epiphany-detail.png`; keyboard focus overlay text verified; Effect button toggles | Pass |
| Implements Pieces and Sets modes | `Catalog.tsx` `cat-impl-modes` | Game Catalog → Implements → Pieces/Sets | `new-implements-sets.png`; 16 set cards; mode bar visible under rail | Pass |
| Séance Whispers members and relationships | Set detail + backend resolve | Implements → Sets → Séance Whispers | `new-set-seance-detail.png`; 4 members named/slotted exactly | Pass |
| Rarity/drop-level controls update data | Set detail chips + `sets/resolve` | Set modal | R5→R1 changed stats from ATK 487.5/DEF 248/HP 3528/UCE 22.5% to ATK 161.93/DEF 86.8/HP 1234.8/UCE 6.75%; `new-set-seance-r1.png` | Pass |
| Combined stats / set bonuses separated | `aggregateStats`, set total cards | Set modal | Totals match authored calculations; conditional effect separate; refinement note shown | Pass |
| Send Full Set via Sparrow Post | `prepareFullSet`, backend resolve | Set modal → Prepare full set | `new-sparrow-full-set.png`; 4 exact variants 71705121–71705124 prefilled; button disabled until 4/4 | Pass |
| Unified Sparrow attachment workflow | `Sparrow.tsx`, `EntitySelector.tsx` | Sparrow Post → Add attachments | `new-sparrow-selector-empty.png`, `new-sparrow-selector-config.png`, `new-sparrow-selector-r1.png`; one workflow, raw 3,511 grid removed | Pass |
| Multiple attachments, variants, edit/remove | Multi-add workspace + composer rows | Sparrow Post | Full set 4 rows; matrix shows exact item IDs; quantity/remove controls retained; `add1` disabled after exact attach | Pass |
| Confirmation action visible | Sticky modal footer | All selector/set opens | Footer bottom ≤ viewport in desktop/mobile (`footBottom=792` at 390×844; selector h=776) | Pass |
| Welcome Mail selector | Shared workspace in `WelcomeMail.tsx` | Sparrow Post → Welcome Mail → Add from canonical selector | `new-welcome-selector.png`; selected Alf character; `new-welcome-mail-after.png` | Pass |
| Rewards & Economy selector | `EntityPickField` replacements | Rewards & Economy → policy/item picker | `new-rewards-selector.png`; workspace opened from protected-item field | Pass |
| Developer Mode selector | `Players.tsx` dev Add item → `EntityPickField` | Players → tester5 → Developer Mode Add item | `new-dev-selector.png`; workspace opened | Pass |
| Retire legacy picker interfaces | `CatalogBits.tsx` ItemPicker removed; `AttachmentBrowser` removed | Source + UI | No `ItemPicker` imports remain; no raw attachment grid; raw lookup remains Technical only | Pass |
| Mobile layouts | Responsive CSS | 390×844 Catalog/Characters/Sparrow/Welcome | `new-mobile-catalog.png`, `new-mobile-catalog-characters.png`, `new-mobile-selector.png`, `new-mobile-welcome.png`; no page overflow; mobile toolbar 104 px (fixed prior 386 px bug) | Pass |
| Gilded Workshop palette/tokens | `styles-tokens.css`, `styles-canonical.css` | All screens | Screenshots; no saturated/neon accents; labels accompany rarity/status color | Pass |
| Bloodline Feud corrected identity/art | canonical catalog correction + `EntityArt` | Catalog → Epiphanies → Bloodline Feud | Bloodline Feud uses `icon_equipment_72705135.png`; raw path and sibling-consensus warning in Technical details; Cursed Hound uses white book asset | Pass |
| Preserve backend correctness | No Rust changes in this pass | API/tests | 321 Rust tests debug + release; integration and sweep pending in addendum | Pass |

### New corrective directive requirements

| Requirement | Evidence | Status |
|---|---|---|
| Reproduce root cause before fixing | Root cause documented §1; old `2d4320a` markup and current generic cards compared | Pass |
| Internal approved design comparison | §2 table + screenshots | Pass |
| External reference browser inspection | §3 findings from live reference pages | Pass |
| Art-first Characters/Epiphanies/Implements/Motives/generic cards | `new-catalog-*.png`; category-specific footers; `EntityCards.tsx` | Pass |
| Consistent card dimensions/aspect/no irregular rows | CSS fixed info height, square art, grid stretch; visual review confirms | Pass |
| Controlled title wrapping/full name accessible | 2-line clamp + `title` attr + details modal title | Pass |
| Category labels not redundant (`Character · Character`) | `entitySubtitle`/footer logic; verified strings in browser | Pass |
| No canonical keys on ordinary cards | Technical IDs only in details/Technical view | Pass |
| Horizontal desktop toolbar Search/Rarity/Sort | 1440 px toolbar h=56, single row; screenshot | Pass |
| Epiphany hover/focus/touch no layout shift | Overlay absolute; focus/click tested; reduced-motion CSS | Pass |
| Implements Sets discoverable and complete | Mode bar, 16 cards, set detail | Pass |
| Per-piece stats and combined stats | Set modal values match reference/authored math | Pass |
| Refinement distinction | Labeled "unrefined authored base values; secondary refinement is not modeled" | Pass |
| Invalid rarity/level combinations rejected | Backend `sets/resolve` errors; UI computes intersection; existing API tests | Pass |
| Selector spacious two-region layout | Workspace measured 1180×880 at 1440 viewport; 786/392 columns | Pass |
| Themed rarity controls | `.esel-rarity-chip` tokens; screenshot | Pass |
| Multi-rarity labeling not misleading | Range `Rarity 1–5` on card; selected preview shows exact `Rarity 1` / item ID | Pass |
| Character acquisition quantity locked 1 | Selector config text and disabled quantity; verified with Alf | Pass |
| Final attachment preview | Composer postcard + server preview; full set postcard | Pass |
| Raw-ID search retained; no raw grant path | Workspace search resolves raw IDs; Technical lookup read-only | Pass |
| Single selector semantics across surfaces | Shared component; six surfaces table §8 | Pass |
| No hardcoded frontend overrides | Entity data and backend resolver remain authoritative | Pass |
| Preserve Welcome Mail/backends/metadata | No Rust/server/metadata diff in this pass | Pass |
| Automated tests + frontend build | tsc clean, Vite build, 321 debug/release tests; sweep addendum | Pass |
| Documentation + local screenshots | This file + local `docs/blueprint/screenshots/new-*.png` (gitignored) | Pass |
| Real-client verification | Not performed; protocol/API/browser only | Blocked |

## 11. Browser and screenshot evidence (local-only, gitignored)

Screenshots are under `docs/blueprint/screenshots/` (excluded by `.gitignore`):

- Catalog: `new-catalog-all.png`, `new-catalog-desktop-top.png`,
  `new-catalog-desktop-cards.png`, `new-catalog-characters.png`,
  `new-catalog-epiphanies.png`, `new-epiphany-focus.png`,
  `new-epiphany-hover.png`, `new-epiphany-detail.png`,
  `new-implements-sets.png`, `new-set-seance-detail.png`,
  `new-set-seance-bottom.png`, `new-set-seance-r1.png`,
  `new-character-detail.png`.
- Unified selector: `new-sparrow-selector-empty.png`,
  `new-sparrow-selector-config.png`, `new-sparrow-selector-r1.png`,
  `new-welcome-selector.png`, `new-selector-character-config.png`,
  `new-rewards-selector.png`, `new-dev-selector.png`.
- Mail handoff: `new-sparrow-composer.png`, `new-sparrow-full-set.png`.
- Mobile: `new-mobile-catalog.png`, `new-mobile-catalog-characters.png`,
  `new-mobile-selector.png`, `new-mobile-welcome.png`.
- Earlier milestone screenshots `af-*.png` remain for before comparison.

Browser checks performed with an isolated authenticated session: catalog
filters/category navigation, character detail, Epiphany focus/info/details,
set open/controls/resolution/full-set handoff, selector search by name and raw
ID, character acquisition lock, exact variant selection, multi-add and
already-attached prevention, Sparrow postcard/prefill, Welcome Mail add,
Rewards picker, Developer Mode picker, mobile overflow/geometry. Console/JS
build was clean (`tsc --noEmit`), and no page-level overflow was found
(documented scroll containers: `.gw-cat-rail` on narrow screens, Tables,
`.esel-browse`/`.esel-config`).

## 12. Automated regression results

- TypeScript `tsc --noEmit`: clean.
- Production Vite build: succeeded, output `web/dist/assets/index-BPKAxqcX.js`
  and `index-DTjiZsII.css` (before this commit's final build).
- Rust workspace debug: 321 passed, 0 failed.
- Rust workspace release: 321 passed, 0 failed.
- Metadata drift check: unchanged zero drift (entities `3f7e4dfe…`, metadata
  `73714d2a…`).
- Gameplay regression: 910-quest isolated sweep launched against the final
  `ea391fd` clean build; results and hashes recorded in the handover addendum.
- No backend files changed; Blueprint API tests, security tests, Welcome Mail
  tests and character acquisition idempotency tests remain green.

## 13. Remaining verified limitations

1. Real game-client verification was not performed; browser/API/protocol
   evidence only.
2. Refinement-dependent stat increases are not modeled in the authored
   variants; combined and per-piece stats are explicitly labeled as unrefined
   authored base values.
3. Some generic items have no extracted artwork and show the explicit
   monogram/`No artwork` fallback; no art is fabricated.
4. Refinement/loadout restrictions on Weapon rarity/levels are limited to the
   combinations present in authored data; unsupported combinations are refused
   by the backend.
5. Git history still contains the earlier local-only `.webp` screenshots
   described in `FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md` §15; no history rewrite
   was performed.
6. Rewards/Developer Mode pickers use the same workspace but remain inside
   their existing dialogs/forms; their layouts were not redesigned beyond the
   picker replacement.

## 14. Build provenance

Implementation commit `ea391fd89b89665d75009973911b8042ba1b113b` on
`feature/phase-ii-blueprint`. Release binaries were rebuilt from the clean tree
at that commit:

| Binary | SHA-256 |
|---|---|
| `target/release/tinsley-blueprint.exe` | `240b6d171e1dcc3d91ea9ef1779416004a82d4722aa04ef2969cbc0b34ac3131` |
| `target/release/tinsley-server.exe` | `18aa252642e2cef98a589d80b69b2bd01d8aa2ef5be7769ce635ba19608ee2e6` |
| `target/release/tinsley-tools.exe` | `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e` |

Final handover addendum with exact sweep results, preview PID/ports, URL,
login file, shutdown procedure and navigation paths follows after the sweep and
preview launch.


---

## Handover addendum — final sweep, preview and navigation paths

### Commits and build provenance

- Implementation commit: `ea391fd89b89665d75009973911b8042ba1b113b`.
- Documentation closure commit: the commit containing this addendum
  (`git log -1` on `feature/phase-ii-blueprint`). The preview binary was built
  from the clean tree at `ea391fd`; the live `/api/overview` and
  `/api/foundry/summary` report `commit=ea391fd89b89665d75009973911b8042ba1b113b`,
  `commit_source=embedded_at_build`, `working_tree_dirty=false`,
  `binary_sha256=240b6d171e1dcc3d91ea9ef1779416004a82d4722aa04ef2969cbc0b34ac3131`.
  The docs commit follows the build intentionally; `repo_head` is sampled at
  process start and the difference is the intended provenance semantics.
- Server binary `18aa252642e2cef98a589d80b69b2bd01d8aa2ef5be7769ce635ba19608ee2e6`
  and tools binary `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`
  are unchanged; no server, tools, metadata or entities source changed in this
  pass.
- Frontend production bundle in the preview: `web/dist/assets/index-BPKAxqcX.js`
  and `web/dist/assets/index-DTjiZsII.css` referenced by `web/dist/index.html`
  (rebuilt after the final presentation patch and committed with `ea391fd`).

### Automated and gameplay regression results

- TypeScript `npx tsc --noEmit`: clean.
- Vite production build: succeeded (`✓ built in 1.27s`).
- Rust workspace debug: **321 passed, 0 failed**.
- Rust workspace release: **321 passed, 0 failed**.
- Metadata drift check: zero drift; entities `3f7e4dfe8b8e4777893aa7ca6c4b66a6b6c0e7bf5cd1ff83abf9dd674a250a1b`,
  metadata `73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`.
- Final isolated 910-quest compatibility sweep against clean build `ea391fd`
  (`--expect-commit ea391fd... --expect-server-sha256 18aa... --expect-tools-sha256 1bbe...`):
  `FULL SWEEP PASS`:

| Metric | Result | Baseline | Match |
|---|---:|---:|---|
| Passed | 807 | 807 | yes |
| Not drivable | 45 | 45 | yes |
| Not eligible | 58 | 58 | yes |
| Failed | 0 | 0 | yes |
| Natural | 648 | 648 | yes |
| Fixture-assisted | 159 | 159 | yes |
| Evidence-blocked | 103 | 103 | yes |
| Real-client verified | 0 | 0 | yes |

Dataset-lock set SHA-256:
`fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`.
Sweep JSON SHA-256:
`612af2a34011480d10527ab46fa4d3d2c2d49bde201ca80cdb71848a60d1e488`.
Independent audit JSON SHA-256:
`d194351486a42a4733e3a2a8d7054548faab38636d3e01fc5bbc6655facbcf1f`;
integrity PASS (0 errors, 1 existing provisional warning for task 11002).
Protocol-level verification only; no real game client was used.

### Final owner acceptance preview

- URL: `http://127.0.0.1:18798/`
- Login: username `owner`; staged password file:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-owner-preview\bp\bootstrap-owner-password.txt`
- Preview PID: `44776`; Blueprint port `18798`; reserved service ports
  `49100, 49101, 49102, 49103`.
- State directory:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-owner-preview`
  (20 datasets, 1,011 staged saves, tester5 supplemental state; protected
  originals unchanged; bootstrap log has 0 WARN/ERROR beyond initial owner
  creation notice; one sampler worker).
- Shutdown procedure:
  `python C:\Users\brian\AppData\Local\hermes\cache\scratch\blueprint-preview-tools\stop_preview.py`
  (fallback `taskkill /PID 44776 /T /F`).
- Running build: `tinsley-blueprint.exe` SHA-256 `240b6d17...`, embedded commit
  `ea391fd`, clean tree at build time. No other tinsley/tester/recorder/QA
  processes remain running.

### Exact navigation paths for corrected features

| Feature | Path in Blueprint |
|---|---|
| Art-first canonical catalog | Sidebar → World → Game Catalog (default Canonical catalog tab) |
| Characters catalog / details | Game Catalog → category `Characters` → click a portrait card |
| Epiphanies catalog | Game Catalog → category `Epiphanies`; hover card or focus card, or press `(i) Effect` for touch; click artwork for full details |
| Implements Pieces | Game Catalog → category `Implements` → mode `Pieces` |
| Implements Sets | Game Catalog → category `Implements` → mode `Sets` → click a set card or `Inspect set` |
| Séance Whispers set details | Game Catalog → Implements → Sets → `Séance Whispers` → `Inspect set` |
| Rarity / level change in set | Set modal → `Set rarity` chips R1–R5 and `Drop / equipment level` chips Lv 20–70 |
| Send Full Set to Sparrow Post | Set modal → `Prepare full set in Sparrow Post (4/4)` → composer prefilled |
| Unified Sparrow attachment browser | Sidebar → Sparrow Post → `New dispatch` → `03 Attachments` → `Add attachments` |
| Multiple attachments / variants | `Add attachments` workspace → choose entity → rarity/level chips → `Add selected variant` (stays open) → `Done · N added` → review composer rows |
| Welcome Mail selector | Sparrow Post → `Welcome Mail` → `Reward attachments` → `Add from canonical selector` |
| Rewards & Economy selector | Sidebar → Rewards & Economy → any `Search the catalog ...` field (e.g. protect an item, additions/removals/replacements/base rewards) → shared workspace opens |
| Developer Mode selector | Sidebar → Players → open an account (e.g. tester5) → Developer Mode actions → `Add item` → `Open` → `Choose a canonical item…` → shared workspace opens |
| Technical and raw records | Game Catalog → view tab `Technical & raw records` → raw ID lookup, corrections, unresolved records |
| Raw-ID search inside selector | `Add attachments` / shared selector → search exact raw ID → canonical entity and specific variant selected |
| Character acquisition selection | Shared selector → search `Alf` → first result is the Alf character card; config shows `character acquisition`, item `11041004`, quantity locked to 1 |

Local screenshots remain under gitignored `docs/blueprint/screenshots/new-*.png`
and `af-*.png`; restricted artwork is not committed.

Phase II remains open pending explicit owner acceptance of this corrected
preview. Phase III has not been started.

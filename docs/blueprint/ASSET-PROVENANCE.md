# Asset Provenance — Blueprint Catalog Enrichment

Provenance for `data/blueprint/catalog_enrichment.json`, produced by
`tools/blueprint/extract_catalog.py` (Python stdlib only, no network, no client
launch). The script reads table dumps and repo data that were recorded earlier
from the private client's packages, and never invents names, categories,
rarities or icons.

- Output: `data/blueprint/catalog_enrichment.json`
  (`{"items": {...}, "assets_dir": "assets", "generated_at_ms": <ms>, "notes": [...]}`)
- Assets directory: `data/blueprint/assets/` (generated local runtime assets, gitignored)
- Extraction scripts: `tools/blueprint/extract_icons.py` (UE5 Zen texture decoder to PNG), `tools/blueprint/extract_catalog.py` (name/description/category enrichment and icon mapping), and `tools/blueprint/extract_metadata.py` (semantic quest/objective/currency/location/terminology metadata)
- Reproduce: run `extract_icons.py` against the recorded unpacked UI asset dump, then `python3 tools/blueprint/extract_catalog.py`; enrichment reruns are deterministic except for `generated_at_ms`

## 1. Sources

| Source | Location | Size | Use |
| --- | --- | --- | --- |
| ItemUI table (newest capture) | `data/blueprint/cache/c_itemuitable_10117.data` | 3,177 rows | names, descriptions, rarity, icon paths |
| ItemUI table (earlier capture) | `data/blueprint/cache/c_itemuitable.data` | 3,176 rows | union fallback (older fills gaps) |
| Other captured tables | `data/blueprint/cache/` (`c_itemtypedesctable.data`, `p_bagtable.data`, `c_equipmenttypetable.data`, `p_equipmenttable.data`, `c_mainequipmenttable.data`, `p_charactertable.data`) | — | retained for cross-reference; not needed by this script |
| Localization table | `recon/tables/c_en.data` | 28,431 rows (`id -> text`) | resolve name/description loc ids |
| Item table (fallback show_type) | `recon/tables8/p_itemtable.data` | 3,485 rows | fallback `show_type` per item id |
| Item type table | `recon/tables7/p_itemtypetable.data` | 47 rows | authored `show_type` evidence for categories |
| Progression data | `data/progression.json` | 3,486 items, 30 characters, 72 motives | catalog union, `show_type`, character ids |
| Item summary | `data/items.json` | 3,485 entries | catalog union (strict subset of `progression.items`) |

All table bytes originate from the private client's packages and were captured
into `data/blueprint/cache/` and `recon/tables*/` earlier; the capture tooling and
its records in this repository are the authoritative provenance for those
packages. Local textures are extracted from the unpacked dump (see §7) and
missing atlas paths can be filled from an optional private local cache (§7.1).

## 2. Table format and extraction method

Each `.data` dump is a proto2 envelope:

- field 1: schema text (UTF-8, proto2 message definitions);
- field 2: a wrapper message whose repeated field-1 entries are the table rows.

The script decodes the envelope and rows with a generic protobuf wire decoder
(varint fields 0, length-delimited fields 2, fixed32/64 fields 5/1). No generated
schema code is required.

`C_ItemUITable` fields used (from the recorded schema text):

| Field | Name | Meaning | Use |
| --- | --- | --- | --- |
| 1 | `ID` | item id | join key |
| 2 | `Rare` | rarity | emitted as `rarity` when 1–5 |
| 3 | `Name` | localization id | resolved through `c_en` |
| 4 | `Desc` | localization id | resolved through `c_en` |
| 5 | `DescParams` | repeated description parameters | recorded only; **not** substituted |
| 6 | `BackgroundDesc` | packing description loc id | not used |
| 7 | `Icon` | object path to large icon texture | safe-basename PNG check only |
| 8 | `HudIcon` | object path to HUD icon texture | not used |

`c_en.data` rows are `field 1 = id`, `field 2 = text bytes`. Rows without an id
or without text are treated as missing.

**Union map.** ItemUI rows are merged oldest-first so the newest dump wins on
every field it carries, while the older dump fills fields the newest row omits.
The newest capture adds id `60200012`; the union contains 3,177 rows.

**Scope.** Catalog items are the union of `data/items.json` + `progression.items`
(3,486 ids). `data/items.json` covers 3,485 of them; the remaining id exists only
in `progression.items`. In addition, 25 character-only ids from
`progression.characters` (ids not already in the item union) are emitted with
category `characters`, so the backend can merge their names when it appends
character entries. Total emitted entries: 3,511.

## 3. Counts (current run)

| Metric | Count |
| --- | --- |
| Catalog union ids / emitted item entries | 3,486 / 3,486 |
| Character-only ids appended / total entries | 25 / 3,511 |
| ItemUI rows: newest / older / union | 3,177 / 3,176 / 3,177 |
| Items with an ItemUI row | 3,127 (89.7%) |
| Items without an ItemUI row (category only) | 359 |
| Names resolved | 3,026 |
| Names skipped (markup / `None` / placeholder, loc id present) | 101 |
| Descriptions resolved | 2,706 (of which 1,667 keep raw `DescParams` tokens) |
| Descriptions skipped (markup / `None` / placeholder) | 338 |
| Items with an ItemUI row but no description loc id | 83 (3,127 − 2,706 − 338) |
| Rarity taken from ItemUI (all within 1–5) | 3,127 |
| Rarity omitted (no ItemUI row, backend uses table rare) | 359 |
| ItemUI rows with an icon path | 3,055 |
| Extracted item icon PNGs / ItemUI rows covered | 804 / 2,272 |
| Extracted character portrait PNGs | 20 of 30 character ids |
| Total PNG files / bytes in `data/blueprint/assets/` | 824 / 119.2 MiB |
| Catalog entries emitted with a real `icon`, local extraction only | 2,278 (2,258 item union + 20 character-only) |
| Unresolved ItemUI rows (missing unpacked asset, all ItemUI rows) | 783 rows across 236 distinct paths |
| Unresolved rows inside the current catalog union | 747 rows across 232 distinct paths |
| Exact-path external fill from private local atlas mirrors (allowed by owner) | 224 unique WebP files covering 739 rows, 739 entries added; 2 character portraits converted from exact CharacterBust paths (1001, 1505) |
| Catalog entries with a real local `icon` after exact-path fill | 3,019 (86.0% of 3,511) |
| Remaining unmatched rows after exact-path fill | 8 rows (with an unresolved path) + 484 entries with no path = 492 fallback entries |
| `show_type` from `progression.items` | 3,486 (fallback `p_itemtable`: 0, missing: 0) |
| Character collision items (ids 101–105) | 5 |

## 4. Categories

Categories are authored evidence: `p_itemtypetable` maps `show_type` to an item
type, and the mapping below was recorded from that table (not inferred from
item ids or names). `show_type` is read from `progression.items` (fallback:
`p_itemtable.ShowType`; neither was needed for any id in this run).

| show_type | Category |
| --- | --- |
| 1, 15 | `currencies` |
| 2, 8, 9, 16, 17, 25 | `consumables` |
| 4, 5 | `materials` |
| 6 | `characters` |
| 7, 33 | `motives` |
| 13 | `catalysts` |
| 14 | `quest_items` |
| 20, 30 | `implements` |
| 26, 36 | `epiphanies` |
| 11, 12, 18, 19, 21, 22, 23, 24, 28, 29, 31, 32, 34, 35, 37–45, 47 | `other` |
| any other value, or no value | `other` (fallback) |
| ids 101–105 (any `show_type`) | `characters` (collision override, see §5) |

Resulting distribution over the 3,511 emitted entries:

| Category | Items |
| --- | --- |
| `implements` | 1,442 |
| `other` | 837 |
| `consumables` | 631 |
| `materials` | 199 |
| `epiphanies` | 180 |
| `motives` | 74 |
| `catalysts` | 50 |
| `currencies` | 29 |
| `characters` | 51 (21 `show_type` 6 items + 5 collision items 101–105 + 25 character-only ids) |
| `quest_items` | 18 |
| `equipment` | 0 |
| **Total** | **3,511** |

`equipment` is a backend category with no authored `show_type` mapping in the
recorded table, so it stays empty.

## 5. Collision policy (items vs. characters)

- Ids **101–105** exist in both `progression.items` and `progression.characters`.
  They are emitted in the enrichment as catalog items, forced to category
  `characters`, with rarity from ItemUI (1–5). Their ItemUI name/description loc
  id (`1100000000`) is absent from `c_en`, so no name or description is emitted.
- Ids **106–108** are character-only and emitted with category `characters` and no
  name (their localization ids are not in the recorded `c_en` table).
- Character-only ids (`1001–1011`, `1013`, `1014`, `1016`, `1501–1505`, `1507`,
  `1509`, `15011`) are emitted with category `characters`. The 21 ids in the
  1001–1509 formula range carry their resolved name; `15011` omits the name
  because the formula is unverified for 5-digit ids.
- The backend (`crates/tinsley-blueprint/src/catalog.rs`) appends ids from
  `progression.characters` that are not already item rows and merges enrichment
  by id, so the resolved names appear in the catalog with provenance
  `progression.characters+catalog_enrichment.json`. Unresolved ids fall back to
  the explicit `Character <id>` placeholder, never an invented name.
- Ids 101–105 keep their item-union row (category `characters`) and any future
  enrichment for them would be merged through the same lookup.

## 6. Character name formula

Localization id = `1601000000 + (cid - 1000) * 1000 + 1`, for
`1001 <= cid <= 1509`. Verified on the recorded `c_en` dump:

- `1001 -> 1601001001` = `Munin`
- `1016 -> 1601016001` = `Gucia`
- `1509 -> 1601509001` (resolves to a plain name)

If the primary entry is rejected (e.g. it is a rich-text mask), the script falls
back to `loc + 3`:

- `1501 -> 1601501001` is a `<TextMask ...>` markup fragment, rejected;
- fallback `1501 -> 1601501004` = `Ashley | Cinderella`.

Ids `101–108` and `15011` have no formula entry and resolve to no name; they are
omitted rather than guessed.

## 7. Icon and portrait extraction

- The ItemUI table carries an icon object path for **3,055** rows (for example
  `Gem/icon_gem_009`, `Item_L/icon_item_11401001`, `Team/CharacterHead/icon_character_card_1002`).
  These are UE object references inside the private client's packages, not image
  data on their own.
- **Textures are now extracted cleanly.** The earlier `retoc to-legacy` path
  failed on UE5 Zen packages, so `tools/blueprint/extract_icons.py` parses the
  already-unpacked `.uasset` files directly, read-only, without touching the
  client installation:
  - parses the UE5.4 `FZenPackageHeader` (name map, imports, exports, export
    bundle, bulk-data map) and `FPropertyTag` stream (`ImportedSize` gives the
    texture dimensions);
  - locates the `PF_DXT5` (BC3) bulk payload at `header_size + serial_offset`
    for `serial_size` bytes;
  - builds a DDS header in memory and decodes BC3 to RGBA PNG with Pillow;
  - writes safe filenames plus `assets/manifest.json` into
    `data/blueprint/assets/` and removes stale files it previously wrote.
- Results (current run): **804 item icon PNGs covering 2,272 ItemUI rows** and
  **20 character portrait PNGs** (character ids 1002–1016, 1501–1504, 1507,
  1509, 15011). Total: **824 PNGs, 124,972,774 bytes (119.2 MiB)**. Dimensions
  are native texture sizes (512 square in 721 files, 256 square in 57, 256x364
  in 18, 128 square in 18, 1024 square in 4, 272 square in 4, 800 square in 2);
  all 824 files were reopened and validated as non-empty RGBA images.
- `catalog_enrichment.json` maps **2,278 of 3,511 catalog entries** to a real
  icon (2,258 item-union entries plus 20 character entries). Character portraits
  prefer `Team/CharacterHead/icon_character_card_<cid>` then `_large_` then
  `Character/CharacterHead/icon_character_head_<cid>`; `_skin_N` variants are
  skipped. Nine character-category entries also inherit ItemUI `CharacterBust`
  icons, so 29 of 51 character-category entries have real icons.
- Unresolved: 783 ItemUI rows (236 distinct paths, such as `Item_L/icon_item_1`
  for item `1` Ounce) reference textures not present in the unpacked dump. They
  emit no `icon` field; the UI renders an explicit fallback tile. No asset is
  guessed or substituted; the optional private exact-path fill in §7.1 is the
  only external path and runs only when explicitly invoked with a local source
  configuration.
- `extract_icons.py --max-size 272` can produce a smaller set (824 PNGs, about
  58 MiB) when deployment size matters; default output keeps native dimensions.

### 7.1 Exact-path external atlas fill (private local cache)

- The owner approved, in principle, a private local-only exact-path fill for
  missing catalog icons. This fill is optional and lives outside tracked source:
  the downloader is `tools/blueprint/import_external_icons.py`, and its source
  configuration, local files, and provenance manifest are all under the
  gitignored `data/` directory. The tool contains no third-party names or URLs.
- Matching rule: only rows with an explicit unresolved ItemUI icon path under
  the atlas icon prefix are eligible. The path is matched exactly to a mirrored
  atlas path. No fuzzy item-name match, ID guess, or skin-variant substitution is
  used. A shared icon path is stored once and linked to every verified variant.
- Verification: every download must return HTTP 200 with an image content type,
  decode through Pillow, have plausible dimensions, and be stored under a
  content-addressed unique name. File SHA-256, dimensions, format, source URL,
  retrieval time, canonical atlas path, verification method, and usage note are
  recorded in `data/blueprint/assets/external_provenance.json`.
- Result (current private cache): 224 WebP files covering 739 of 747 unresolved
  catalog-union rows across 232 unique paths (224 unique paths resolved), plus
  two character-only portraits (character ids 1001 and 1505) converted from
  their exact `CharacterBust` atlas paths and re-encoded to the local
  `character_<id>.png` convention (256x256 PNG; hashes recorded under
  `character_portraits` in `external_provenance.json`). Catalog coverage rises
  from 2,278/3,511 (64.9%) to 3,019/3,511 (86.0%).
- Remaining 8 rows with an unresolved path (Phase EXP plus seven
  social/avatar/title/box/skin entries) and 484 entries with no authored atlas
  icon path stay on the explicit fallback tile (492 total). They are not filled
  by guesswork.
- Brand artwork for the login hero is cached privately under
  `data/blueprint/brand/`. The local extracted character portrait is kept as the
  fallback. The public `/api/brand/login-art` route serves only a fixed
  allowlist from that directory and never serves catalog assets unauthenticated.
- Usage restriction: external artwork remains the property of its rights holders.
  The cache is private, local, non-redistributable, excluded from commits and
  public distribution, and never loaded from a third-party host at runtime. If a
  local extracted asset exists for an entry, it is never replaced.
- Backend behavior: `assets_dir: "assets"` resolves to `data/blueprint/assets`
  (candidates: `<data>/assets`, `<repo>/assets`, `<data>/blueprint/assets`). The
  backend serves only files that actually exist under `/api/catalog/assets/<name>`
  and also checks `<item_id>.png` by convention; missing or failed images always
  fall back to the explicit fallback tile, never an internet-sourced image.
- Asset bytes are local generated runtime data and are gitignored. The
  extraction/import scripts, provenance schema and regenerated enrichment JSON
  are committed so the local set can be reproduced from the recorded unpacked
  dump and, where permitted, the private cache.

## 8. Localization filter and description limitations

Names (ItemUI field 3) and descriptions (field 4) are resolved as loc id ->
`c_en` text. A value is omitted when it is:

- absent from `c_en` (missing row or empty text);
- not valid UTF-8, empty, or contains NUL;
- containing `<` or `>` (rich-text markup such as `<TextMask>`, `<Text>`,
  `<Highlight>`, `<img .../>`), or the literal `None`;
- a standalone pending-style placeholder (`pending`, `missing`, `todo`, `tbd`,
  `null`, `n/a`, `none`).

Markup-bearing values are skipped whole; they are not stripped or partially
rendered. In this run 101 names and 338 descriptions were skipped for those
reasons.

`DescParams` (ItemUI field 5) are **not** substituted. Descriptions are the raw
authored text after the filter above, so `{0}`, `{1}` and constructs such as
`{1}|plural(one=stack,other=stacks)` remain verbatim (1,667 of 2,706 descriptions
carry such tokens). Rendering placeholder values is left to the client/UI or a
future enrichment pass; the backend stores the string as-is.

## 9. Fallback policy

Nothing is fabricated. When evidence is missing the field is simply absent and
the backend falls back:

| Field | Emitted when | Fallback when absent |
| --- | --- | --- |
| `name` | resolvable via `c_en` (or character formula for a union character id) | backend shows `Item <id>` placeholder |
| `description` | resolvable via `c_en` and passes filter | no description |
| `category` | always (mapped `show_type`, default `other`, collision override) | — (`other` in file; backend would infer if absent) |
| `rarity` | ItemUI `Rare` present and 1–5 | backend uses table `rare` (`progression.items`/`items.json`) |
| `icon` | matching PNG exists in `data/blueprint/assets/` | UI renders explicit fallback tile |

`generated_at_ms` and `notes` are informational metadata for humans and the UI;
the backend's enrichment struct reads only `items` and `assets_dir` and ignores
unknown top-level keys.


## 10. Semantic metadata provenance (`data/blueprint/metadata.json`)

`tools/blueprint/extract_metadata.py` deterministically builds schema-1
`data/blueprint/metadata.json` (1,042,628 bytes, SHA-256
`73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`) with Python stdlib
only, no network and no client launch. Re-running to another output path reproduced the
same SHA-256 byte-for-byte.

- Sources: 22 authored tables extracted into the gitignored `recon/tables_meta/`
  (`c_tasktaskuitable`, `c_tasktaskuitable_poi`, `c_tasktypeuitable`, `c_tasksetuitable`,
  `c_taskstepuitable`, `c_taskstepuitable_poi`, `c_taskactionsuitable`, `c_moneytable`,
  `p_moneytable`, `c_regiontable`, `p_regiontable`, `p_subregiontable`, `c_maptable`,
  `c_mapconfigtable`, `p_mapconfigtable`, and related task/collection tables; 13 source
  groups recorded with file path, row count and SHA-256) plus `recon/tables/c_en.data`
  (28,429 localization rows, SHA-256 `844c7f07...`).
- Method: generic protobuf wire decode of the recorded `.data` dumps; localization ids
  resolved through `c_en`; missing, empty, markup-bearing or placeholder text stays
  `null` (never invented). Money types resolve through `c_moneytable + p_moneytable`
  (14 types, all mapped to item ids); maps resolve through `p_mapdatatable` to
  region/subregion names and kinds (`world`, `dungeon`, `instance`, `quest`,
  `character_creation`). Authored `name` fields in `tasks.json`/`map_teams.json` are a
  secondary fallback.
- Coverage: 661/910 task ids named, 822/910 categorized, 410 with area; 3,516/5,940
  referenced steps with objective text; 3,701/6,915 referenced actions with descriptions;
  9/14 currencies named (types 8–12 have no authored `c_en` text and keep
  `Money type N`); 12/186 maps named (96 world, 63 dungeon, 25 instance, 1 quest,
  1 character creation); 10 quest categories (Major Cases, Anecdote Quest, Private
  Requests, Business Expansion, Advancement Test, Incident, Curious Deduction,
  Rendezvous Invitation, Silvernian Holiday, Special Investigation).
- Character artwork: the metadata layer carries no images. It reuses the verified local
  catalog artwork already covered above via currency `item_id` -> catalog icon mappings
  and character `icon_url` (exact `CharacterBust` records for 1001 Munin and 1505).
  No new images are fetched, and no artwork is fabricated.
- Usage: read-only at runtime (`metadata.rs`, `semantic.rs`); never mutates player
  progression. `data/blueprint/metadata.json` is committed explicitly
  (`git add -f data/blueprint/metadata.json`) like `catalog_enrichment.json`; the raw
  `recon/tables_meta/` tables and all artwork remain local/gitignored.

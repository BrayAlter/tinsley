# G4-S02-007: Blueprint Equipped Motive Display and 64-bit ID Integrity

Status: implementation complete in the working tree; verification is recorded
in the Session 02 hardening report and must be treated as automated verification
until confirmed in the next real-client session.

## Reported issue

The Blueprint Players dossier showed the raw `motive_uniq_id` value under
"Motive Stone" instead of a readable equipped item. Identifier fields were also
emitted as JSON numbers even though instance and unique-item IDs exceed
JavaScript's `Number.MAX_SAFE_INTEGER` (9007199254740991), causing distinct
64-bit IDs to collapse to the same number in the browser.

## Implementation

- Added read-only equipment resolution (`crates/tinsley-blueprint/src/equipment.rs`)
  joining character `motive_uniq_id` and equipment `owner_uid` references against
  `game.unique_items` / file-mode `prog.motives` and `prog.equipment`, then
  resolving catalog item names, artwork URLs, level, rarity, verification state,
  and metadata provenance. No persisted ownership or equipment assignment is
  modified.
- Empty or zero motive references resolve to `status: not_equipped` and the
  Players dossier displays "Not equipped". Unresolved non-empty references are
  reported explicitly as `unresolved` with a reason.
- The Players API returns `motive` metadata and an `equipment` array for each
  character. The UI renders readable name, artwork, level, rarity, verified
  state, and source provenance while preserving raw IDs in collapsible
  "Technical IDs" details.
- 64-bit identifier boundary: Blueprint backend serializers convert opaque
  64-bit identifiers to exact decimal strings for character instance IDs,
  motive/equipment unique IDs, inventory unique/item IDs, roster and team
  references, role/UID/map IDs, gem references, and nested JSONB ID fields
  (`util::json_value_id_string`, `stringify_id_fields`, and related helpers).
  Frontend TypeScript types and normalizers treat these values as strings
  end-to-end, with no `Number` conversion for comparisons or selection.
- Preserved the accepted Gilded Workshop visual design tokens and added only
  local component styling for equipment chips and technical details.

## Regression coverage

- `crates/tinsley-blueprint/tests/precision_and_motive.rs` covers:
  - resolution of equipped motive and equipment to catalog name, artwork URL,
    level, rarity, and verified provenance;
  - empty motive reference rendering `not_equipped` / "Not equipped";
  - distinct identifiers above `Number.MAX_SAFE_INTEGER`
    (`9007199254740993` versus `9007199254740995`, plus nested IDs) remaining
    exact decimal strings across `/api/players/<account>` and helper
    serialization without collision;
  - roster, inventory, team, and gem references remaining exact strings.
- Existing Blueprint unit and integration suites continue to pass, including
  database-mode tests against isolated PostgreSQL.
- Verification provenance is maintained in the Session 02 closeout report.

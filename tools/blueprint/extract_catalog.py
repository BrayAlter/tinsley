#!/usr/bin/env python3
"""Extract catalog enrichment for the Blueprint catalog.

Reads the recorded private-client table dumps (proto2 envelope: field 1 is the
schema text, field 2 wraps repeated field-1 rows) and the repo's progression /
localization data, then writes data/blueprint/catalog_enrichment.json:

    {"items": {"<id>": {"name"?, "description"?, "category", "rarity"?, "icon"?}},
     "assets_dir": "assets",
     "generated_at_ms": <unix ms>,
     "notes": [...]}

Only stdlib is used. No network, no game client. Icons are only referenced when a
matching PNG actually exists under data/blueprint/assets; nothing is invented.
See docs/blueprint/ASSET-PROVENANCE.md for methods, counts and policies.
"""
from __future__ import annotations

import json
import re
import sys
import time
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data"
CACHE = DATA / "blueprint" / "cache"
ASSETS = DATA / "blueprint" / "assets"
OUT = DATA / "blueprint" / "catalog_enrichment.json"

EN_PATH = ROOT / "recon" / "tables" / "c_en.data"
P_ITEMTABLE_PATH = ROOT / "recon" / "tables8" / "p_itemtable.data"
PROGRESSION_PATH = DATA / "progression.json"
ITEMS_PATH = DATA / "items.json"

# C_ItemUITable field numbers (from the recorded schema text).
UI_ID, UI_RARE, UI_NAME, UI_DESC, UI_DESC_PARAMS = 1, 2, 3, 4, 5
UI_BG_DESC, UI_ICON, UI_HUD_ICON = 6, 7, 8

# Authored category mapping keyed by show_type (see docs/blueprint/ASSET-PROVENANCE.md).
CATEGORY_BY_SHOW_TYPE = {
    1: "currencies", 2: "consumables", 4: "materials", 5: "materials",
    6: "characters", 7: "motives", 8: "consumables", 9: "consumables",
    11: "other", 12: "other", 13: "catalysts", 14: "quest_items",
    15: "currencies", 16: "consumables", 17: "consumables", 18: "other",
    19: "other", 20: "implements", 21: "other", 22: "other", 23: "other",
    24: "other", 25: "consumables", 26: "epiphanies", 28: "other",
    29: "other", 30: "implements", 31: "other", 32: "other", 33: "motives",
    34: "other", 35: "other", 36: "epiphanies", 37: "other", 38: "other",
    39: "other", 40: "other", 41: "other", 42: "other", 43: "other",
    44: "other", 45: "other", 47: "other",
}
DEFAULT_CATEGORY = "other"
# Character collision items share ids with character entries.
CHARACTER_COLLISION_IDS = frozenset(range(101, 106))

PLACEHOLDER_VALUES = frozenset({"pending", "missing", "todo", "tbd", "null", "none", "n/a"})
ICON_NAME_RE = re.compile(r"^[A-Za-z0-9_-]{1,64}$")
CHAR_NAME_BASE = 1_601_000_000


# --------------------------------------------------------------------------- proto
def read_varint(buf, i):
    result = 0
    shift = 0
    while True:
        if i >= len(buf):
            raise ValueError("truncated varint")
        b = buf[i]
        i += 1
        result |= (b & 0x7F) << shift
        if not (b & 0x80):
            return result, i
        shift += 7
        if shift > 70:
            raise ValueError("varint too long")


def parse_fields(buf):
    """Generic protobuf wire decoder -> [(field_number, wire_type, value)]."""
    out = []
    i = 0
    n = len(buf)
    while i < n:
        key, i = read_varint(buf, i)
        fn, wt = key >> 3, key & 7
        if wt == 0:
            val, i = read_varint(buf, i)
        elif wt == 2:
            length, i = read_varint(buf, i)
            if i + length > n:
                raise ValueError("truncated length-delimited field")
            val = buf[i:i + length]
            i += length
        elif wt == 5:
            val = buf[i:i + 4]
            i += 4
        elif wt == 1:
            val = buf[i:i + 8]
            i += 8
        else:
            raise ValueError(f"unsupported wire type {wt}")
        out.append((fn, wt, val))
    return out


def load_table(path):
    """Return (schema_text, rows) for a recorded .data table dump."""
    raw = Path(path).read_bytes()
    schema = ""
    containers = []
    for fn, wt, val in parse_fields(raw):
        if fn == 1 and wt == 2 and not schema:
            schema = val.decode("utf-8", "replace")
        elif fn == 2 and wt == 2:
            containers.append(val)
    rows = []
    for container in containers:
        for fn, wt, val in parse_fields(container):
            if fn == 1 and wt == 2:
                row = {}
                for rf, _rw, rv in parse_fields(val):
                    row.setdefault(rf, rv)
                rows.append(row)
    return schema, rows


# --------------------------------------------------------------------------- text
def clean_text(raw):
    """Decode a localization value; return None when unusable.

    Rejects missing/empty values, non-UTF-8 bytes, values containing '<' / '>'
    rich-text markup, the literal 'None', and pending-style placeholders.
    Placeholder tokens such as {0} are kept as-is (no parameter substitution).
    """
    if raw is None:
        return None
    if isinstance(raw, (bytes, bytearray)):
        try:
            s = bytes(raw).decode("utf-8")
        except UnicodeDecodeError:
            return None
    else:
        s = str(raw)
    s = s.replace("\r\n", "\n").replace("\r", "\n").strip()
    if not s or "\x00" in s:
        return None
    if "<" in s or ">" in s:
        return None
    if "None" in s:
        return None
    if s.lower() in PLACEHOLDER_VALUES:
        return None
    return s


def load_localization():
    en = {}
    if not EN_PATH.is_file():
        return en
    _schema, rows = load_table(EN_PATH)
    for row in rows:
        loc_id = row.get(1)
        text = row.get(2)
        if loc_id is None:
            continue
        en[loc_id] = text if text is not None else b""
    return en


# --------------------------------------------------------------------------- tables
def load_item_ui():
    """Union of ItemUI rows, newest dump overriding the older dump."""
    merged = {}
    counts = {}
    for name in ("c_itemuitable.data", "c_itemuitable_10117.data"):
        path = CACHE / name
        if not path.is_file():
            counts[name] = None
            continue
        _schema, rows = load_table(path)
        counts[name] = len(rows)
        for row in rows:
            rid = row.get(UI_ID)
            if rid is None:
                continue
            if rid not in merged:
                merged[rid] = dict(row)
            else:
                # newer row wins on fields it carries; older fills gaps
                base = dict(merged[rid])
                base.update(row)
                merged[rid] = base
    return merged, counts


def load_item_table_show_types():
    """Fallback show_type per item id from p_itemtable (field named ShowType)."""
    if not P_ITEMTABLE_PATH.is_file():
        return {}
    schema, rows = load_table(P_ITEMTABLE_PATH)
    m = re.search(r"\bShowType\b\s*=\s*(\d+)", schema)
    field = int(m.group(1)) if m else 2
    out = {}
    for row in rows:
        rid = row.get(1)
        if rid is not None and field in row and isinstance(row[field], int):
            out[rid] = row[field]
    return out


def icon_basename(raw):
    """Safe PNG stem derived from a recorded icon object path, or None."""
    if raw is None:
        return None
    try:
        s = raw.decode("utf-8") if isinstance(raw, (bytes, bytearray)) else str(raw)
    except UnicodeDecodeError:
        return None
    leaf = s.replace("\\", "/").rstrip("/").rsplit("/", 1)[-1]
    stem = leaf.split(".", 1)[0]
    if not ICON_NAME_RE.match(stem):
        return None
    return stem


def load_icon_manifest():
    """Read data/blueprint/assets/manifest.json (written by extract_icons.py).

    Returns (item_icons, character_icons, info): id(str) -> PNG file name,
    restricted to files that actually exist in data/blueprint/assets.
    """
    path = ASSETS / "manifest.json"
    empty = ({}, {}, None)
    if not path.is_file():
        return empty
    try:
        manifest = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return empty
    item_icons = {}
    character_icons = {}
    for rec in (manifest.get("files") or {}).values():
        if not isinstance(rec, dict):
            continue
        fname = rec.get("file")
        if not isinstance(fname, str) or not (ASSETS / fname).is_file():
            continue
        kind = rec.get("kind")
        if kind == "item_icon":
            for iid in rec.get("item_ids") or []:
                item_icons.setdefault(str(iid), fname)
        elif kind == "character_portrait" and rec.get("character_id") is not None:
            character_icons.setdefault(str(rec["character_id"]), fname)
    return item_icons, character_icons, manifest


def character_name(cid, en):
    """Resolve a character name via the verified localization formula."""
    if not (1001 <= cid <= 1509):
        return None
    primary = CHAR_NAME_BASE + (cid - 1000) * 1000 + 1
    # Some primary entries are rich-text masks (e.g. 1501); the +3 sibling holds the plain title.
    for loc in (primary, primary + 3):
        name = clean_text(en.get(loc))
        if name:
            return name
    return None


# --------------------------------------------------------------------------- main
def main():
    progression = json.loads(PROGRESSION_PATH.read_text(encoding="utf-8"))
    items_json = json.loads(ITEMS_PATH.read_text(encoding="utf-8"))
    prog_items = progression.get("items") or {}
    prog_chars = progression.get("characters") or {}

    union_ids = sorted({int(k) for k in prog_items} | {int(k) for k in items_json})
    character_ids = {int(k) for k in prog_chars}

    en = load_localization()
    item_ui, ui_counts = load_item_ui()
    show_types_fallback = load_item_table_show_types()

    stats = Counter()
    categories = Counter()
    categories_by_item = {}
    items_out = {}
    icon_candidates = 0
    item_icons, character_icons, icon_manifest = load_icon_manifest()
    samples = (21501037, 21501022, 21501028, 1, 72205015, 1002, 1003)

    for iid in union_ids:
        rec = prog_items.get(str(iid)) if isinstance(prog_items.get(str(iid)), dict) else {}
        fallback = items_json.get(str(iid)) if isinstance(items_json.get(str(iid)), dict) else {}
        show_type = rec.get("show_type")
        if not isinstance(show_type, int):
            show_type = fallback.get("show_type")
        if not isinstance(show_type, int):
            show_type = show_types_fallback.get(iid)
            if show_type is not None:
                stats["show_type_from_p_itemtable"] += 1
        if not isinstance(show_type, int):
            stats["show_type_missing"] += 1
            show_type = None

        category = CATEGORY_BY_SHOW_TYPE.get(show_type, DEFAULT_CATEGORY)
        if iid in CHARACTER_COLLISION_IDS:
            category = "characters"
            stats["character_collision_items"] += 1

        row = item_ui.get(iid)
        entry = {}

        name = None
        name_loc = row.get(UI_NAME) if row else None
        if row is not None:
            stats["items_with_itemui_row"] += 1
            name = clean_text(en.get(name_loc)) if name_loc is not None else None
            if name is not None:
                stats["names_resolved"] += 1
            elif name_loc is not None:
                stats["names_skipped_markup_or_placeholder"] += 1
            else:
                stats["names_missing_loc_field"] += 1
        else:
            stats["items_without_itemui_row"] += 1

        if name is None and iid in character_ids:
            name = character_name(iid, en)
            if name is not None:
                stats["character_names_resolved"] += 1

        if name is not None:
            entry["name"] = name

        desc = None
        if row is not None:
            desc_loc = row.get(UI_DESC)
            desc = clean_text(en.get(desc_loc)) if desc_loc is not None else None
            if desc is not None:
                stats["descriptions_resolved"] += 1
                if UI_DESC_PARAMS in row:
                    stats["descriptions_with_raw_descparams"] += 1
            elif desc_loc is not None:
                stats["descriptions_skipped_markup_or_placeholder"] += 1
            else:
                stats["descriptions_no_loc_field"] += 1
        if desc is not None:
            entry["description"] = desc

        entry["category"] = category

        if row is not None and isinstance(row.get(UI_RARE), int):
            rare = row[UI_RARE]
            if 1 <= rare <= 5:
                entry["rarity"] = rare
                stats["rarity_from_itemui"] += 1
            else:
                stats["rarity_out_of_range_omitted"] += 1
        else:
            stats["rarity_absent_omitted"] += 1

        if row is not None and row.get(UI_ICON):
            icon_candidates += 1
            stem = icon_basename(row.get(UI_ICON))
            icon = item_icons.get(str(iid))
            if icon is None and stem and (ASSETS / f"{stem}.png").is_file():
                icon = f"{stem}.png"
            if icon:
                entry["icon"] = icon
                stats["icons_emitted"] += 1
            elif stem:
                stats["icons_missing_png"] += 1
        elif iid in character_ids:
            # Character collision ids without an icon path: use the portrait.
            icon = character_icons.get(str(iid))
            if icon is None and (ASSETS / f"character_{iid}.png").is_file():
                icon = f"character_{iid}.png"
            if icon:
                entry["icon"] = icon
                stats["icons_emitted"] += 1

        items_out[str(iid)] = entry
        categories[category] += 1
        categories_by_item[iid] = category

    # Character-only rows (ids not in the item catalog union) are emitted too:
    # the backend appends progression.characters entries and merges enrichment
    # by id. Names use the verified localization formula; unresolved ids keep
    # only the category marker (no invented name).
    char_only_emitted = 0
    char_name_available = 0
    char_name_missing = 0
    for cid in sorted(character_ids):
        if str(cid) in items_out:
            continue
        char_only_emitted += 1
        entry = {}
        name = character_name(cid, en)
        if name:
            entry["name"] = name
            char_name_available += 1
            stats["character_names_resolved"] += 1
        else:
            char_name_missing += 1
        entry["category"] = "characters"
        icon = character_icons.get(str(cid))
        if icon is None and (ASSETS / f"character_{cid}.png").is_file():
            icon = f"character_{cid}.png"
        if icon:
            entry["icon"] = icon
            stats["character_portraits_emitted"] += 1
        items_out[str(cid)] = entry
        categories["characters"] += 1
        categories_by_item[cid] = "characters"

    generated_at_ms = int(time.time() * 1000)
    icon_pngs = sorted(p for p in ASSETS.glob("*.png")) if ASSETS.is_dir() else []
    icon_png_bytes = sum(p.stat().st_size for p in icon_pngs)
    notes = [
        "Generated by tools/blueprint/extract_catalog.py from recorded private-client table dumps "
        "(data/blueprint/cache/, recon/tables/, recon/tables8/) plus data/progression.json and "
        "data/items.json; see docs/blueprint/ASSET-PROVENANCE.md.",
        f"Catalog item union = data/items.json + progression.items ({len(union_ids)} ids); {char_only_emitted} "
        "additional progression.characters ids are appended by the backend and enriched here by id.",
        f"Names/descriptions resolved through the recorded c_en localization table; {stats['names_resolved']} names "
        f"and {stats['descriptions_resolved']} descriptions kept. Values that are missing, pending, or contain "
        "'<' / '>' markup or the literal 'None' are omitted; descriptions stay raw authored text.",
        "DescParams placeholders are NOT substituted: descriptions keep {0}/{1}-style tokens as authored.",
        "Categories come from show_type via the authored p_itemtypetable mapping; unmapped show_types and missing "
        "rows fall back to 'other'. Ids 101-105 are character collision items and classified as 'characters'.",
        "Rarity is emitted only when C_ItemUITable.Rare is present and within 1-5; otherwise it is omitted so the "
        "backend keeps the table rare value.",
        "Icons are real PNGs extracted by tools/blueprint/extract_icons.py from unpacked UE5.4 Zen Texture2D "
        "assets (PF_DXT5 payloads decoded from the client's paks, read-only; no network, nothing invented). "
        "An 'icon' field is written only when the mapped PNG actually exists in data/blueprint/assets: "
        f"{stats['icons_emitted']} catalog-union entries and {stats['character_portraits_emitted']} character-only entries "
        "carry one; items whose texture is absent from the unpacked dump keep no 'icon' and fall back to the UI tile.",
        "Character names for ids 1001-1509 are resolvable via the localization formula (1601000000+(cid-1000)*1000+1, "
        "with +3 fallback). Character-only ids are emitted under the same 'items' map with category 'characters'; "
        "ids without a resolvable name (101-108, 15011) omit 'name' and fall back to the backend placeholder.",
    ]

    payload = {
        "items": items_out,
        "assets_dir": "assets",
        "generated_at_ms": generated_at_ms,
        "notes": notes,
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(payload, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

    # ------------------------------------------------------------------ report
    print(f"wrote {OUT.relative_to(ROOT).as_posix()} ({OUT.stat().st_size} bytes)")
    print(f"ItemUI rows: {ui_counts} -> union {len(item_ui)}")
    print(f"c_en rows: {len(en)}")
    print(f"catalog union ids: {len(union_ids)}  emitted items: {len(items_out) - char_only_emitted}  "
          f"character-only ids appended: {char_only_emitted}  total entries: {len(items_out)}")
    print(f"items with ItemUI row: {stats['items_with_itemui_row']}  without: {stats['items_without_itemui_row']}")
    print(f"names resolved: {stats['names_resolved']}  "
          f"skipped(markup/None/placeholder): {stats['names_skipped_markup_or_placeholder']}  "
          f"no name loc: {stats['names_missing_loc_field']}")
    print(f"descriptions resolved: {stats['descriptions_resolved']}  "
          f"(raw DescParams kept: {stats['descriptions_with_raw_descparams']})  "
          f"skipped(markup/None/placeholder): {stats['descriptions_skipped_markup_or_placeholder']}")
    print(f"rarity from ItemUI: {stats['rarity_from_itemui']}  omitted: {len(items_out) - stats['rarity_from_itemui']} "
          f"(out of range: {stats['rarity_out_of_range_omitted']})")
    print(f"icon path present in ItemUI: {icon_candidates}  item icons emitted: {stats['icons_emitted']}  "
          f"(icon path but no PNG: {stats['icons_missing_png']})")
    print(f"character portraits emitted: {stats['character_portraits_emitted']}  "
          f"(assets manifest loaded: {icon_manifest is not None})")
    print(f"assets dir PNG files: {len(icon_pngs)}  total {icon_png_bytes} bytes ({icon_png_bytes / (1024 * 1024):.1f} MiB)  "
          f"manifest present: {(ASSETS / 'manifest.json').is_file()}")
    print(f"show_type from p_itemtable fallback: {stats['show_type_from_p_itemtable']}  missing: {stats['show_type_missing']}")
    print(f"character collision items (101-105): {stats['character_collision_items']}  "
          f"character names resolved via formula: {stats['character_names_resolved']}")
    print(f"character-only rows emitted: {char_only_emitted}  "
          f"(formula name available: {char_name_available}, unresolved: {char_name_missing})")
    print("category counts:")
    for cat, count in sorted(categories.items(), key=lambda kv: (-kv[1], kv[0])):
        print(f"  {cat:12s} {count}")
    print("samples:")
    for iid in sorted(set(samples)):
        print(f"  {iid}: {json.dumps(items_out.get(str(iid)), ensure_ascii=False)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

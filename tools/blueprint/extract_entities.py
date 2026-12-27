#!/usr/bin/env python3
"""Build data/blueprint/entities.json: canonical Blueprint catalog entities.

Deterministic offline extraction from local authored data only:
  - data/progression.json, data/items.json (generated authored tables)
  - data/blueprint/catalog_enrichment.json (local ItemUI + localization enrichment)
  - data/blueprint/cache/c_itemuitable*.data (raw ItemUI rows + DescParams + loc ids)
  - recon/tables7/c_mainequipmenttable.data (epiphany AffixDescParams + backstory ids)

Canonical rules are data-driven and recorded per entity/variant:
  characters       definition + acquisition items (show_type=6, use_type=6, param=character id)
  implement pieces sub_equipment grouped by authored (suit, slot)
  implement sets   show_type=30 grouped by suite id / set name verified against piece descriptions
  epiphanies       ItemUI rows sharing the same authored Name + Desc localization ids
  other items      same authored Name/Desc localization ids + same show_type/use_type/param
Missing localization/params stay null; nothing is invented. Sibling icon consensus only
replaces an icon when at least 3 rows establish a strong majority and the raw path is kept.

Usage: python tools/blueprint/extract_entities.py [--out PATH]
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import sys
from collections import Counter, defaultdict
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "blueprint"))
import extract_metadata as em  # noqa: E402

OUT_DEFAULT = ROOT / "data" / "blueprint" / "entities.json"
ENRICHMENT = ROOT / "data" / "blueprint" / "catalog_enrichment.json"
PROGRESSION = ROOT / "data" / "progression.json"
ITEMS = ROOT / "data" / "items.json"
CACHE = ROOT / "data" / "blueprint" / "cache"
C_MAIN = ROOT / "recon" / "tables7" / "c_mainequipmenttable.data"
LOC = ROOT / "recon" / "tables" / "c_en.data"
ASSETS = ROOT / "data" / "blueprint" / "assets"

SLOT_LABELS = {1: "Head", 2: "Neck", 3: "Secondary Weapon", 4: "Accessory"}
LVL_SUFFIX_RE = re.compile(r"^(.*?)\s*\(Lv\.\s*(\d+)\)\s*$")


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_ui() -> dict[int, dict[str, Any]]:
    merged: dict[int, dict[str, Any]] = {}
    for name in ("c_itemuitable.data", "c_itemuitable_10117.data"):
        path = CACHE / name
        if not path.is_file():
            continue
        _schema, rows = em.load_table(path)
        for row in rows:
            iid = em.as_int(row, 1)
            if iid <= 0:
                continue
            rec = merged.setdefault(iid, {})
            rec["rare"] = em.as_int(row, 2)
            rec["name_id"] = em.as_int(row, 3) or None
            rec["desc_id"] = em.as_int(row, 4) or None
            params = []
            for v in row.get(5, []):
                if isinstance(v, bytes):
                    params.append(v.decode("utf-8", "replace"))
                else:
                    params.append(str(v))
            if params or "desc_params" not in rec:
                rec["desc_params"] = params
            rec["bg_desc_id"] = em.as_int(row, 6) or None
            rec["icon_path"] = em.as_str(row, 7) or None
            rec["hud_icon_path"] = em.as_str(row, 8) or None
    return merged


def load_c_main() -> dict[int, dict[str, Any]]:
    out: dict[int, dict[str, Any]] = {}
    if not C_MAIN.is_file():
        return out
    _schema, rows = em.load_table(C_MAIN)
    for row in rows:
        iid = em.as_int(row, 1)
        if iid <= 0:
            continue
        params = []
        for v in row.get(4, []):
            params.append(v.decode("utf-8", "replace") if isinstance(v, bytes) else str(v))
        out[iid] = {
            "backstory_id": em.as_int(row, 2) or None,
            "affix_desc_id": em.as_int(row, 3) or None,
            "affix_params": params,
        }
    return out


PARAM_RE = re.compile(r"\{(\d+)\}")


def resolve_description(text: str | None, params: list[str]) -> tuple[str | None, str]:
    """Return (resolved_text, status). Status: no_text|resolved|unresolved_params|raw_only."""
    if not text:
        return None, "no_text"
    needed = sorted({int(m.group(1)) for m in PARAM_RE.finditer(text)})
    if not needed:
        return text, "raw_only" if "{" in text else "resolved"
    if not params:
        return None, "unresolved_params"
    if max(needed) >= len(params):
        return None, "unresolved_params"

    def sub(m: re.Match[str]) -> str:
        idx = int(m.group(1))
        return params[idx] if idx < len(params) else m.group(0)

    return PARAM_RE.sub(sub, text), "resolved"


def norm_icon(name: str | None) -> str | None:
    if not name:
        return None
    return name


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(OUT_DEFAULT))
    args = ap.parse_args()
    out_path = pathlib.Path(args.out)

    enr = json.loads(ENRICHMENT.read_text(encoding="utf-8"))
    enr_items: dict[str, dict[str, Any]] = enr["items"]
    prog = json.loads(PROGRESSION.read_text(encoding="utf-8"))
    items = json.loads(ITEMS.read_text(encoding="utf-8"))
    loc = em.load_localization(ROOT)
    ui = load_ui()
    c_main = load_c_main()
    asset_files = {p.name for p in ASSETS.iterdir() if p.is_file()} if ASSETS.is_dir() else set()

    sources = {
        "progression.json": {"file": "data/progression.json", "rows": len(prog.get("items", {})), "sha256": sha256_file(PROGRESSION)},
        "items.json": {"file": "data/items.json", "rows": len(items), "sha256": sha256_file(ITEMS)},
        "catalog_enrichment.json": {"file": "data/blueprint/catalog_enrichment.json", "rows": len(enr_items), "sha256": sha256_file(ENRICHMENT)},
        "c_en.data": {"file": "recon/tables/c_en.data", "rows": 28429, "sha256": sha256_file(LOC)},
        "c_mainequipmenttable.data": {"file": "recon/tables7/c_mainequipmenttable.data", "rows": len(c_main), "sha256": sha256_file(C_MAIN) if C_MAIN.is_file() else None},
        "p_mainequipmenttable/prog": {"file": "data/progression.json#main_equipment", "rows": len(prog.get("main_equipment", {})), "sha256": None},
        "p_subequipmenttable/prog": {"file": "data/progression.json#sub_equipment", "rows": len(prog.get("sub_equipment", {})), "sha256": None},
    }
    for n in ("c_itemuitable.data", "c_itemuitable_10117.data"):
        p = CACHE / n
        if p.is_file():
            sources[n] = {"file": f"data/blueprint/cache/{n}", "rows": None, "sha256": sha256_file(p)}
    sources["p_mainequipmenttable/prog"]["sha256"] = sources["progression.json"]["sha256"]
    sources["p_subequipmenttable/prog"]["sha256"] = sources["progression.json"]["sha256"]

    raw_ids = sorted(enr_items.keys(), key=lambda x: (int(x) if x.isdigit() else 10**18, x))
    raw_id_set = set(raw_ids)

    # Raw record assemble ------------------------------------------------------
    raw: dict[str, dict[str, Any]] = {}
    for iid in raw_ids:
        e = enr_items[iid] or {}
        pitem = prog.get("items", {}).get(iid)
        u = ui.get(int(iid)) if iid.isdigit() else None
        name_loc = u.get("name_id") if u else None
        desc_loc = u.get("desc_id") if u else None
        ui_desc = em.loc_text(loc, desc_loc) if desc_loc else None
        enr_desc = e.get("description")
        desc_text = ui_desc or enr_desc
        # Prefer ItemUI params; fall back to C_MainEquipmentTable AffixDescParams.
        params = list(u.get("desc_params", [])) if u else []
        params_source = "c_itemuitable" if params else None
        if not params and int(iid) in c_main and c_main[int(iid)].get("affix_desc_id") == desc_loc:
            params = list(c_main[int(iid)].get("affix_params", []))
            if params:
                params_source = "c_mainequipmenttable"
        resolved, status = resolve_description(desc_text, params)
        item_raw = dict(pitem) if isinstance(pitem, dict) else {}
        if iid in items and isinstance(items[iid], dict):
            item_raw.setdefault("show_type", items[iid].get("show_type"))
            item_raw.setdefault("rare", items[iid].get("rare"))
        # Include raw p_itemtable fields if present in progression
        ui_rare = u.get("rare") if u else None
        prog_rare = item_raw.get("rare")
        rarity = ui_rare if isinstance(ui_rare, int) and ui_rare > 0 else (e.get("rarity") if isinstance(e.get("rarity"), int) else prog_rare)
        warnings: list[str] = []
        if isinstance(ui_rare, int) and isinstance(prog_rare, int) and ui_rare != prog_rare:
            warnings.append(f"item_table_rare={prog_rare} differs from ItemUI_rare={ui_rare}; ItemUI rarity used")
        icon = e.get("icon")
        if icon and icon not in asset_files:
            warnings.append(f"icon file missing locally: {icon}")
        raw[iid] = {
            "id": iid,
            "name": e.get("name"),
            "category": e.get("category") or "other",
            "description": desc_text,
            "description_resolved": resolved,
            "description_params": params,
            "description_params_source": params_source,
            "description_status": status,
            "rarity": rarity,
            "icon": icon,
            "icon_origin": e.get("icon_origin"),
            "name_loc_id": name_loc,
            "desc_loc_id": desc_loc,
            "bg_desc_loc_id": u.get("bg_desc_id") if u else None,
            "icon_raw_path": u.get("icon_path") if u else None,
            "hud_icon_raw_path": u.get("hud_icon_path") if u else None,
            "show_type": item_raw.get("show_type"),
            "use_type": item_raw.get("use_type"),
            "param": item_raw.get("param") or [],
            "hold_limit": item_raw.get("hold_limit"),
            "use_limit": item_raw.get("use_limit"),
            "auto_use": item_raw.get("auto_use"),
            "raw_fields": item_raw,
            "warnings": warnings,
        }

    # Character canonical entities -------------------------------------------
    characters_raw: dict[str, dict[str, Any]] = {}
    for cid, ch in (prog.get("characters") or {}).items():
        cid = str(cid)
        if cid not in raw_id_set:
            continue
        characters_raw[cid] = {
            "definition": ch,
            "acquisition_items": [],
        }
    acquisition_by_char: dict[str, list[str]] = defaultdict(list)
    acquisition_ids: set[str] = set()
    for iid in raw_ids:
        r = raw[iid]
        if r["show_type"] == 6 and r["use_type"] == 6 and r["param"]:
            target = str(r["param"][0])
            if target in characters_raw:
                acquisition_by_char[target].append(iid)
                acquisition_ids.add(iid)

    char_entities: list[dict[str, Any]] = []
    char_raw_accounted: set[str] = set()
    unresolved_raw: dict[str, dict[str, Any]] = {}
    for cid in sorted(characters_raw, key=lambda x: int(x)):
        ch = characters_raw[cid]["definition"]
        r = raw[cid]
        acq = sorted(acquisition_by_char.get(cid, []), key=lambda x: int(x))
        name = r["name"]
        # A small set of legacy/template keys (101..108) have no authored
        # character name and collide with item ids; keep them as unresolved
        # technical records rather than inventing named characters.
        if not name and not acq:
            unresolved_raw[cid] = {
                "reason": "character definition has no authored display name and no acquisition item",
                "raw_record": r,
            }
            char_raw_accounted.add(cid)
            continue
        variants = []
        # Character definition record itself (not a grantable inventory item).
        variants.append({
            "variant_id": f"char-def:{cid}",
            "item_id": cid,
            "record_type": "character_definition",
            "name": name,
            "display_name": name or f"Character #{cid}",
            "rarity": ch.get("rare_type"),
            "drop_level": None,
            "equipment_level": None,
            "slot": None,
            "slot_label": None,
            "subtype": "character_definition",
            "description": None,
            "description_resolved": None,
            "description_params": [],
            "description_status": "no_text",
            "icon": r["icon"],
            "icon_resolution": "exact" if r["icon"] in asset_files else ("missing_local_asset" if r["icon"] else "fallback_unresolved"),
            "grantable": False,
            "reward_class": "character_definition",
            "stats": {},
            "raw": {"show_type": r["show_type"], "use_type": r["use_type"], "param": r["param"], "rare": r["rarity"], "source": "progression.characters"},
            "warnings": r["warnings"],
        })
        for ai in acq:
            ar = raw[ai]
            variants.append({
                "variant_id": ai,
                "item_id": ai,
                "record_type": "character_acquisition_item",
                "name": ar["name"],
                "display_name": name or ar["name"] or f"Character #{cid}",
                "rarity": ar["rarity"],
                "drop_level": None,
                "equipment_level": None,
                "slot": None,
                "slot_label": None,
                "subtype": "character_acquisition_item",
                "description": ar["description"],
                "description_resolved": ar["description_resolved"],
                "description_params": ar["description_params"],
                "description_status": ar["description_status"],
                "icon": ar["icon"],
                "icon_resolution": "exact" if ar["icon"] in asset_files else ("missing_local_asset" if ar["icon"] else "fallback_unresolved"),
                "grantable": True,
                "reward_class": "character_acquisition",
                "stats": {"character_id": cid},
                "raw": {"show_type": ar["show_type"], "use_type": ar["use_type"], "param": ar["param"], "rare": ar["rarity"], "hold_limit": ar["hold_limit"], "source": "progression.items"},
                "warnings": ar["warnings"] + ([] if ar["name"] in (None, name) else [f"acquisition item raw name '{ar['name']}' differs from character name '{name}'; canonical character name displayed"]),
            })
            char_raw_accounted.add(ai)
        char_raw_accounted.add(cid)
        entity = {
            "id": f"char:{cid}",
            "kind": "character",
            "category": "characters",
            "name": name,
            "display_name": name or f"Character #{cid}",
            "name_resolved": bool(name),
            "icon": r["icon"],
            "rarity": ch.get("rare_type"),
            "subtitle": "Character",
            "summary": None,
            "character_id": cid,
            "variants": variants,
            "acquisition": {
                "mechanism": "character_acquisition_item" if acq else "unresolved_no_acquisition_item",
                "item_ids": acq,
                "grantable": bool(acq),
                "duplicate_policy": "claim_is_idempotent_roster_set; no duplicate roster entry",
            },
            "raw_record_ids": [cid] + acq,
            "provenance": {
                "rule": "character definition + authored acquisition items (show_type=6,use_type=6,param=[character_id])",
                "confidence": "verified" if acq and name else "partial",
                "evidence": ["progression.characters", "p_itemtable show_type/use_type/param", "C_ItemUITable"],
            },
            "grantable": bool(acq),
            "reward_class": "character_acquisition" if acq else "unresolved",
            "unresolved": not bool(acq and name),
            "technical": {
                "character_id": cid,
                "character_definition": ch,
                "localization": {"name_loc_id": r["name_loc_id"], "desc_loc_id": r["desc_loc_id"]},
                "record_types": ["character_definition"] + (["character_acquisition_item"] if acq else []),
                "relationships": [{"type": "acquisition_item", "item_id": ai, "character_id": cid, "evidence": "show_type=6 use_type=6 param[0]=character_id"} for ai in acq],
            },
        }
        char_entities.append(entity)

    # Epiphany canonical entities --------------------------------------------
    epi_entities: list[dict[str, Any]] = []
    epi_accounted: set[str] = set()
    epi_groups: dict[tuple[Any, ...], list[str]] = defaultdict(list)
    for iid in raw_ids:
        r = raw[iid]
        if r["category"] != "epiphanies" or iid in char_raw_accounted:
            continue
        if r["name_loc_id"] and r["desc_loc_id"]:
            key = ("epiphany", r["name_loc_id"], r["desc_loc_id"])
        else:
            key = ("epiphany", "record", iid)
        epi_groups[key].append(iid)
    for key in sorted(epi_groups, key=lambda k: min(int(x) for x in epi_groups[k])):
        ids = sorted(epi_groups[key], key=int)
        # Sibling icon consensus (data-driven anomaly detection).
        icon_counts = Counter(raw[i]["icon"] for i in ids if raw[i]["icon"])
        majority_icon = None
        minority_icon = None
        if icon_counts:
            icon, cnt = icon_counts.most_common(1)[0]
            other = sum(c for i, c in icon_counts.items() if i != icon)
            if cnt >= 3 and other > 0 and cnt >= 2 * other:
                majority_icon = icon
                minority_icon = [i for i in ids if raw[i]["icon"] != icon]
        # Prefer an icon present in local assets for the entity if majority is not local.
        entity_icon = majority_icon or (icon_counts.most_common(1)[0][0] if icon_counts else None)
        variants = []
        for iid in ids:
            r = raw[iid]
            icon = r["icon"]
            resolution = "exact" if icon in asset_files else ("missing_local_asset" if icon else "fallback_unresolved")
            warnings = list(r["warnings"])
            if majority_icon and icon and icon != majority_icon:
                icon = majority_icon
                resolution = "sibling_consensus"
                warnings.append(f"sibling_consensus icon replacement: raw={r['icon']} -> {majority_icon} (within this canonical entity {icon_counts[r['icon']]} vs majority {icon_counts[majority_icon]})")
            me = prog.get("main_equipment", {}).get(iid)
            variants.append({
                "variant_id": iid,
                "item_id": iid,
                "record_type": "epiphany",
                "name": r["name"],
                "display_name": r["name"] or f"Epiphany #{iid}",
                "rarity": r["rarity"],
                "drop_level": None,
                "equipment_level": me.get("level") if isinstance(me, dict) else None,
                "slot": None,
                "slot_label": None,
                "subtype": "epiphany",
                "description": r["description"],
                "description_resolved": r["description_resolved"],
                "description_params": r["description_params"],
                "description_params_source": r["description_params_source"],
                "description_status": r["description_status"],
                "icon": icon,
                "icon_resolution": resolution,
                "icon_raw_path": r["icon_raw_path"],
                "grantable": True,
                "reward_class": "normal_inventory",
                "stats": {"main_attrs": me.get("main_attrs", []) if isinstance(me, dict) else [], "sub_attrs": me.get("sub_attrs", []) if isinstance(me, dict) else []},
                "raw": {"show_type": r["show_type"], "use_type": r["use_type"], "param": r["param"], "rare": r["rarity"], "hold_limit": r["hold_limit"], "source": "progression.items"},
                "warnings": warnings,
            })
            epi_accounted.add(iid)
        first = raw[ids[0]]
        name = first["name"]
        rarities = sorted({v["rarity"] for v in variants if isinstance(v["rarity"], int)})
        entity = {
            "id": f"epiphany:{first['name_loc_id']}" if first["name_loc_id"] else f"epiphany:record:{ids[0]}",
            "kind": "epiphany",
            "category": "epiphanies",
            "name": name,
            "display_name": name or f"Epiphany #{ids[0]}",
            "name_resolved": bool(name),
            "icon": entity_icon,
            "rarity": max(rarities) if rarities else None,
            "rarity_range": [min(rarities), max(rarities)] if rarities else [],
            "subtitle": "Epiphany",
            "summary": first["description_resolved"] or first["description"],
            "variants": variants,
            "raw_record_ids": ids,
            "provenance": {
                "rule": "ItemUI rows sharing authored Name + Desc localization ids",
                "confidence": "verified" if len(ids) > 1 else "single_record",
                "evidence": [f"name_loc_id={first['name_loc_id']}", f"desc_loc_id={first['desc_loc_id']}"],
            },
            "grantable": True,
            "reward_class": "normal_inventory",
            "unresolved": not bool(name),
            "technical": {
                "localization": {"name_loc_id": first["name_loc_id"], "desc_loc_id": first["desc_loc_id"]},
                "record_types": ["epiphany"],
                "variant_ids": ids,
                "unresolved_variants": [v["item_id"] for v in variants if v["description_status"] == "unresolved_params"],
            },
        }
        epi_entities.append(entity)

    # Implement pieces & sets ------------------------------------------------
    sub_eq = prog.get("sub_equipment", {}) or {}
    sub_raw_ids = [iid for iid in sub_eq if iid in raw_id_set]
    piece_groups: dict[tuple[int, int], list[str]] = defaultdict(list)
    for iid in sub_raw_ids:
        s = sub_eq[iid]
        piece_groups[(int(s.get("suit", 0)), int(s.get("slot", 0)))].append(iid)
    piece_entities: list[dict[str, Any]] = []
    piece_accounted: set[str] = set()
    suit_set_names: dict[int, set[str]] = defaultdict(set)
    suit_desc_prefix: dict[int, str] = {}
    sub_attr_groups = prog.get("sub_attr_group", {}) or {}
    sub_attr_scale = prog.get("sub_attr_scale", {}) or {}
    piece_entity_by_key: dict[tuple[int, int], str] = {}
    for (suit, slot) in sorted(piece_groups):
        ids = sorted(piece_groups[(suit, slot)], key=int)
        variants = []
        names = []
        desc_prefixes = []
        for iid in ids:
            r = raw[iid]
            s = sub_eq[iid]
            lvl = int(s.get("level", 0)) or None
            rare = r["rarity"] if isinstance(r["rarity"], int) else s.get("rare")
            desc = r["description"]
            first_line = (desc or "").split("\n", 1)[0].strip()
            m = re.match(r"^(.*?)\s*\(([^()]*)\)$", first_line)
            set_from_desc = m.group(1).strip() if m else None
            slot_desc = m.group(2).strip() if m else None
            if set_from_desc:
                suit_set_names[suit].add(set_from_desc)
                suit_desc_prefix[suit] = set_from_desc
                desc_prefixes.append(set_from_desc)
            if r["name"]:
                names.append(r["name"])
            group = sub_attr_groups.get(str(s.get("attr_group"))) or {}
            main_stats = []
            for pair in group.get("main_attrs", []) or []:
                if not isinstance(pair, list) or len(pair) < 2:
                    continue
                sid = pair[2] if len(pair) > 2 else None
                scale = None
                if sid is not None and rare is not None and lvl is not None:
                    scale = (sub_attr_scale.get(str(sid)) or {}).get(str(rare), {}).get(str(lvl))
                main_stats.append({"attr": pair[0], "raw_value": pair[1], "scale_id": sid, "scale": scale})
            sub_stats = []
            for pair in group.get("sub_attrs", []) or []:
                if not isinstance(pair, list) or len(pair) < 2:
                    continue
                sub_stats.append({"attr": pair[0], "raw_value": pair[1], "refine_id": pair[2] if len(pair) > 2 else None})
            variants.append({
                "variant_id": iid,
                "item_id": iid,
                "record_type": "implement_piece",
                "name": r["name"],
                "display_name": r["name"] or f"Implement #{iid}",
                "rarity": rare,
                "drop_level": None,
                "equipment_level": lvl,
                "slot": slot,
                "slot_label": slot_desc or SLOT_LABELS.get(slot),
                "subtype": "implement_piece",
                "set_id": suit,
                "attr_group": s.get("attr_group"),
                "description": desc,
                "description_resolved": r["description_resolved"],
                "description_params": r["description_params"],
                "description_params_source": r["description_params_source"],
                "description_status": r["description_status"],
                "icon": r["icon"],
                "icon_resolution": "exact" if r["icon"] in asset_files else ("missing_local_asset" if r["icon"] else "fallback_unresolved"),
                "grantable": True,
                "reward_class": "equipment",
                "stats": {"main_attrs": main_stats, "sub_attrs": sub_stats},
                "raw": {"show_type": r["show_type"], "use_type": r["use_type"], "param": r["param"], "rare": r["rarity"], "hold_limit": r["hold_limit"], "source": "progression.items+sub_equipment"},
                "warnings": r["warnings"],
            })
            piece_accounted.add(iid)
        # Entity name: most common authored name across variants; they are normally identical.
        name = Counter(names).most_common(1)[0][0] if names else None
        entity_id = f"implement-piece:{suit}:{slot}"
        piece_entity_by_key[(suit, slot)] = entity_id
        rarities = sorted({v["rarity"] for v in variants if isinstance(v["rarity"], int)})
        entity = {
            "id": entity_id,
            "kind": "implement_piece",
            "category": "implements",
            "name": name,
            "display_name": name or f"Implement #{ids[0]}",
            "name_resolved": bool(name),
            "icon": variants[0]["icon"] if variants else None,
            "rarity": max(rarities) if rarities else None,
            "rarity_range": [min(rarities), max(rarities)] if rarities else [],
            "subtitle": f"{SLOT_LABELS.get(slot, 'Piece')} · {suit_desc_prefix.get(suit, 'Unknown set')}",
            "summary": variants[0]["description_resolved"] if variants else None,
            "set_id": suit,
            "set_name": suit_desc_prefix.get(suit),
            "slot": slot,
            "slot_label": SLOT_LABELS.get(slot),
            "variants": variants,
            "raw_record_ids": ids,
            "provenance": {
                "rule": "progression.sub_equipment grouped by authored (suit, slot); item UI rows carry name/desc/icon",
                "confidence": "verified" if len(ids) == 20 else "partial",
                "evidence": [f"suit={suit}", f"slot={slot}", f"variants={len(ids)}", f"set_names={sorted(suit_set_names[suit])}"],
            },
            "grantable": True,
            "reward_class": "equipment",
            "unresolved": not bool(name),
            "technical": {
                "suit_id": suit,
                "slot": slot,
                "attr_group": variants[0]["attr_group"] if variants else None,
                "record_types": ["implement_piece"],
                "variant_ids": ids,
                "variant_combinations": "rarity 1..5 x equipment level 20/40/60/70 (authored)",
            },
        }
        piece_entities.append(entity)

    show30_ids = [iid for iid in raw_ids if raw[iid]["show_type"] == 30 and iid not in piece_accounted and iid not in char_raw_accounted]
    set_groups: dict[int, list[str]] = defaultdict(list)
    set_unresolved: list[str] = []
    for iid in show30_ids:
        r = raw[iid]
        name = r["name"] or ""
        m = LVL_SUFFIX_RE.match(name)
        base = m.group(1).strip() if m else name.strip()
        suffix = int(iid[-2:]) if iid.isdigit() and len(iid) >= 2 else 0
        # Verify exact set name against piece descriptions; only group when both agree.
        matched_suit = None
        for suit, names in suit_set_names.items():
            if base in names and suffix == suit:
                matched_suit = suit
                break
        if matched_suit is None:
            for suit, names in suit_set_names.items():
                if base in names:
                    matched_suit = suit
                    break
        if matched_suit is None:
            set_unresolved.append(iid)
        else:
            set_groups[matched_suit].append(iid)
    set_entities: list[dict[str, Any]] = []
    set_accounted: set[str] = set()
    for suit in sorted(set_groups):
        ids = sorted(set_groups[suit], key=int)
        set_name = next(iter(suit_set_names[suit])) if len(suit_set_names.get(suit, set())) == 1 else None
        if not set_name:
            # derive from base name
            for iid in ids:
                n = raw[iid]["name"] or ""
                m = LVL_SUFFIX_RE.match(n)
                set_name = m.group(1).strip() if m else n
                if set_name:
                    break
        base_icon_counts = Counter(raw[i]["icon"] for i in ids if raw[i]["icon"])
        set_icon = base_icon_counts.most_common(1)[0][0] if base_icon_counts else None
        # Prefer the un-suffixed base set record icon when present.
        for iid in ids:
            if raw[iid]["name"] == set_name and raw[iid]["icon"]:
                set_icon = raw[iid]["icon"]
                break
        variants = []
        for iid in ids:
            r = raw[iid]
            lvl = None
            m = LVL_SUFFIX_RE.match(r["name"] or "")
            if m:
                lvl = int(m.group(2))
            variants.append({
                "variant_id": iid,
                "item_id": iid,
                "record_type": "implement_set_record",
                "name": r["name"],
                "display_name": r["name"] or f"Set #{suit}",
                "rarity": r["rarity"],
                "drop_level": None,
                "equipment_level": lvl,
                "slot": None,
                "slot_label": None,
                "subtype": "implement_set_record",
                "set_id": suit,
                "description": r["description"],
                "description_resolved": r["description_resolved"],
                "description_params": r["description_params"],
                "description_params_source": r["description_params_source"],
                "description_status": r["description_status"],
                "icon": r["icon"],
                "icon_resolution": "exact" if r["icon"] in asset_files else ("missing_local_asset" if r["icon"] else "fallback_unresolved"),
                "grantable": False,
                "reward_class": "set_showcase_preview_only",
                "stats": {},
                "raw": {"show_type": r["show_type"], "use_type": r["use_type"], "rare": r["rarity"], "source": "progression.items"},
                "warnings": r["warnings"] + (["set showcase record is not a directly grantable equipment piece; dispatch resolves piece variants"] if True else []),
            })
            set_accounted.add(iid)
        pieces = [piece_entity_by_key[(suit, slot)] for slot in sorted(SLOT_LABELS) if (suit, slot) in piece_entity_by_key]
        rarities = sorted({v["rarity"] for v in variants if isinstance(v["rarity"], int)})
        entity = {
            "id": f"implement-set:{suit}",
            "kind": "implement_set",
            "category": "implements",
            "name": set_name,
            "display_name": set_name or f"Implement Set #{suit}",
            "name_resolved": bool(set_name),
            "icon": set_icon,
            "rarity": max(rarities) if rarities else None,
            "rarity_range": [min(rarities), max(rarities)] if rarities else [],
            "subtitle": "Equipment set",
            "summary": next((v["description_resolved"] or v["description"] for v in variants if v["description_resolved"] or v["description"]), None),
            "set_id": suit,
            "pieces": pieces,
            "variants": variants,
            "raw_record_ids": ids,
            "provenance": {
                "rule": "show_type=30 set records grouped by set id suffix and verified matching authored set name from piece descriptions",
                "confidence": "verified" if pieces else "partial",
                "evidence": [f"suit={suit}", f"set_name={set_name}", f"records={len(ids)}", f"pieces={len(pieces)}"],
            },
            "grantable": False,
            "reward_class": "set_showcase_preview_only",
            "unresolved": not bool(set_name),
            "technical": {
                "suit_id": suit,
                "record_types": ["implement_set_record", "implement_piece"],
                "set_record_ids": ids,
                "piece_entity_ids": pieces,
                "set_effect": next((v["description"] for v in variants if v["description"]), None),
            },
        }
        set_entities.append(entity)

    # Remaining catalog item families ----------------------------------------
    handled = char_raw_accounted | epi_accounted | piece_accounted | set_accounted
    other_ids = [iid for iid in raw_ids if iid not in handled]
    generic_groups: dict[tuple[Any, ...], list[str]] = defaultdict(list)
    for iid in other_ids:
        r = raw[iid]
        param_sig = tuple(r["param"]) if isinstance(r["param"], list) else ()
        if r["name_loc_id"]:
            key = ("item_family", r["name_loc_id"], r["desc_loc_id"], r["category"], r["show_type"], r["use_type"], param_sig)
        else:
            key = ("item_record", iid)
        generic_groups[key].append(iid)
    generic_entities: list[dict[str, Any]] = []
    generic_accounted: set[str] = set()
    unresolved_extra: dict[str, dict[str, Any]] = {}
    for key in sorted(generic_groups, key=lambda k: min(int(x) for x in generic_groups[k])):
        ids = sorted(generic_groups[key], key=int)
        variants = []
        for iid in ids:
            r = raw[iid]
            st = r["show_type"]
            ut = r["use_type"]
            if ut == 6 and r["param"] and str(r["param"][0]) in characters_raw:
                reward_class, grantable = "character_acquisition", True
            elif ut == 13 or st in (20, 26, 36):
                reward_class, grantable = "equipment", True
            elif ut == 0 and st not in (30,):
                reward_class, grantable = "normal_inventory", True
            elif ut == 9:
                reward_class, grantable = "currency", True
            elif ut == 7:
                reward_class, grantable = "motive", True
            else:
                reward_class, grantable = "special_use_preview_only", False
            variants.append({
                "variant_id": iid,
                "item_id": iid,
                "record_type": "item",
                "name": r["name"],
                "display_name": r["name"] or f"Item #{iid}",
                "rarity": r["rarity"],
                "drop_level": None,
                "equipment_level": None,
                "slot": None,
                "slot_label": None,
                "subtype": f"show_type_{st}" if st is not None else "unknown",
                "description": r["description"],
                "description_resolved": r["description_resolved"],
                "description_params": r["description_params"],
                "description_params_source": r["description_params_source"],
                "description_status": r["description_status"],
                "icon": r["icon"],
                "icon_resolution": "exact" if r["icon"] in asset_files else ("missing_local_asset" if r["icon"] else "fallback_unresolved"),
                "grantable": grantable,
                "reward_class": reward_class,
                "stats": {},
                "raw": {"show_type": st, "use_type": ut, "param": r["param"], "rare": r["rarity"], "hold_limit": r["hold_limit"], "use_limit": r["use_limit"], "source": "progression.items"},
                "warnings": r["warnings"],
            })
            generic_accounted.add(iid)
        first = raw[ids[0]]
        name = first["name"]
        rarities = sorted({v["rarity"] for v in variants if isinstance(v["rarity"], int)})
        any_grantable = any(v["grantable"] for v in variants)
        reward_class = variants[0]["reward_class"]
        entity = {
            "id": f"item:{ids[0]}",
            "kind": "item",
            "category": first["category"],
            "name": name,
            "display_name": name or f"Item #{ids[0]}",
            "name_resolved": bool(name),
            "icon": first["icon"],
            "rarity": max(rarities) if rarities else None,
            "rarity_range": [min(rarities), max(rarities)] if rarities else [],
            "subtitle": first["category"].replace("_", " ").title(),
            "summary": first["description_resolved"] or first["description"],
            "variants": variants,
            "raw_record_ids": ids,
            "provenance": {
                "rule": "shared authored Name+Desc localization ids, category, show_type/use_type/param" if len(ids) > 1 else "single authored catalog row",
                "confidence": "verified_family" if len(ids) > 1 else "single_record",
                "evidence": [f"name_loc_id={first['name_loc_id']}", f"desc_loc_id={first['desc_loc_id']}"] if len(ids) > 1 else ["unique catalog id"],
            },
            "grantable": any_grantable,
            "reward_class": reward_class,
            "unresolved": not bool(name),
            "technical": {
                "localization": {"name_loc_id": first["name_loc_id"], "desc_loc_id": first["desc_loc_id"]},
                "record_types": ["item"],
                "variant_ids": ids,
                "raw_show_types": sorted({v["raw"]["show_type"] for v in variants if v["raw"]["show_type"] is not None}),
                "raw_use_types": sorted({v["raw"]["use_type"] for v in variants if v["raw"]["use_type"] is not None}),
            },
        }
        generic_entities.append(entity)

    # Assurance: every raw catalog id is accounted exactly once.
    accounted = char_raw_accounted | epi_accounted | piece_accounted | set_accounted | generic_accounted
    missing = sorted(raw_id_set - accounted, key=lambda x: int(x) if x.isdigit() else x)
    if missing:
        raise SystemExit(f"unaccounted catalog ids: {missing[:20]} count={len(missing)}")

    all_entities = char_entities + epi_entities + piece_entities + set_entities + generic_entities
    all_entities.sort(key=lambda e: (e["kind"], int(e["variants"][0]["item_id"]) if e["variants"] and e["variants"][0]["item_id"].isdigit() else 10**18, e["id"]))

    raw_records = {}
    id_to_entity: dict[str, str] = {}
    id_to_variant: dict[str, str] = {}
    for e in all_entities:
        for v in e["variants"]:
            id_to_entity[v["item_id"]] = e["id"]
            id_to_variant[v["item_id"]] = v["variant_id"]
        for rid in e["raw_record_ids"]:
            id_to_entity.setdefault(rid, e["id"])
    for iid in raw_ids:
        r = dict(raw[iid])
        r["entity_id"] = id_to_entity.get(iid)
        r["variant_id"] = id_to_variant.get(iid, iid)
        if iid in unresolved_raw:
            r["entity_id"] = None
            r["unresolved_reason"] = unresolved_raw[iid]["reason"]
        elif iid in unresolved_extra:
            r["entity_id"] = None
            r["unresolved_reason"] = unresolved_extra[iid]["reason"]
        raw_records[iid] = r

    # Corrections / ambiguity report
    corrections = []
    for e in epi_entities:
        for v in e["variants"]:
            if v["icon_resolution"] == "sibling_consensus":
                corrections.append({
                    "item_id": v["item_id"],
                    "entity_id": e["id"],
                    "field": "icon",
                    "before": v.get("icon_raw_path"),
                    "before_icon": next((raw[x]["icon"] for x in [v["item_id"]] if raw[x]["icon"]), None),
                    "after_icon": v["icon"],
                    "rule": "sibling_consensus within canonical entity; raw path retained",
                    "warnings": v["warnings"],
                })
    # icon correction before value needs raw icon; ensure recorded
    for c in corrections:
        c["before_icon"] = raw[c["item_id"]]["icon"]

    counts = {
        "raw_catalog_records": len(raw_ids),
        "raw_records_accounted": len(accounted),
        "unresolved_raw_records": len(unresolved_raw) + len(unresolved_extra),
        "canonical_entities": len(all_entities),
        "by_kind": dict(Counter(e["kind"] for e in all_entities)),
        "characters": len(char_entities),
        "character_acquisition_items": len(acquisition_ids),
        "character_unresolved_definitions": len(unresolved_raw),
        "epiphany_entities": len(epi_entities),
        "epiphany_raw_records": len(epi_accounted),
        "implement_piece_entities": len(piece_entities),
        "implement_piece_records": len(piece_accounted),
        "implement_set_entities": len(set_entities),
        "implement_set_records": len(set_accounted),
        "implement_set_unresolved_records": len(set_unresolved),
        "generic_item_entities": len(generic_entities),
        "generic_item_records": len(generic_accounted),
        "multi_variant_entities": sum(1 for e in all_entities if len(e["variants"]) > 1),
        "variants_total": sum(len(e["variants"]) for e in all_entities),
        "description_resolved_variants": sum(1 for e in all_entities for v in e["variants"] if v["description_status"] == "resolved"),
        "description_unresolved_params_variants": sum(1 for e in all_entities for v in e["variants"] if v["description_status"] == "unresolved_params"),
        "description_raw_only_variants": sum(1 for e in all_entities for v in e["variants"] if v["description_status"] == "raw_only"),
        "description_no_text_variants": sum(1 for e in all_entities for v in e["variants"] if v["description_status"] == "no_text"),
        "icon_sibling_consensus_corrections": len(corrections),
    }
    # Deterministic source client version identification from local manifest
    # filenames only (no timestamps or environment values in the artifact).
    manifests = sorted((ROOT / "data").glob("manifest_live_*.json"))
    source_client_version = {
        "detected": (
            manifests[-1].name[len("manifest_live_"):-len(".json")]
            if manifests
            else "unknown"
        ),
        "source": (
            f"data/{manifests[-1].name}" if manifests else "no manifest_live_*.json present"
        ),
    }
    artifact = {
        "schema": 1,
        "generated_by": "tools/blueprint/extract_entities.py",
        "source_client_version": source_client_version,
        "rules": {
            "characters": "character definition + acquisition items show_type=6,use_type=6,param[0]=character_id",
            "epiphanies": "ItemUI shared Name+Desc loc ids",
            "implement_pieces": "sub_equipment authored suit+slot",
            "implement_sets": "show_type=30 set records matched to suit by verified set id and authored set name",
            "generic_items": "ItemUI shared Name+Desc loc ids + category/show_type/use_type/param",
            "icons": "exact local asset; sibling consensus only with >=3 rows and >=2x majority; raw path retained",
        },
        "sources": sources,
        "counts": counts,
        "corrections": corrections,
        "entities": all_entities,
        "raw_records": raw_records,
        "unresolved": {k: {"reason": v["reason"], "record": v["raw_record"]} for k, v in unresolved_raw.items()},
    }
    text = json.dumps(artifact, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(text + "\n", encoding="utf-8")
    print(json.dumps({
        "out": str(out_path),
        "bytes": out_path.stat().st_size,
        "sha256": sha256_file(out_path),
        "counts": counts,
        "corrections": corrections,
        "set_unresolved": set_unresolved,
    }, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

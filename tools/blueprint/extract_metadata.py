#!/usr/bin/env python3
"""Build data/blueprint/metadata.json from local authored Silver Palace tables.

Sources are the locally extracted table dumps (recon/tables*, gitignored) and
the extracted English localization table. The output is deterministic and
contains only authored names/descriptions plus recorded derivations. Nothing
is fetched at runtime and no name is invented: missing localization stays null
and the backend keeps its technical-ID fallback.

Usage:
    python tools/blueprint/extract_metadata.py [--root PATH]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parents[2]


def read_varint(buf: bytes, i: int) -> tuple[int, int]:
    result = 0
    shift = 0
    while True:
        b = buf[i]
        i += 1
        result |= (b & 0x7F) << shift
        if not (b & 0x80):
            return result, i
        shift += 7
        if shift > 70:
            raise ValueError("varint too long")


def parse_fields(buf: bytes) -> list[tuple[int, int, Any]]:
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


def load_table(path: pathlib.Path) -> tuple[str, list[dict[int, Any]]]:
    raw = path.read_bytes()
    schema = ""
    containers = []
    for fn, wt, val in parse_fields(raw):
        if fn == 1 and wt == 2 and not schema:
            schema = val.decode("utf-8", "replace")
        elif fn == 2 and wt == 2:
            containers.append(val)
    rows: list[dict[int, Any]] = []
    for container in containers:
        for fn, wt, val in parse_fields(container):
            if fn == 1 and wt == 2:
                row: dict[int, Any] = {}
                for rf, _rw, rv in parse_fields(val):
                    row.setdefault(rf, []).append(rv)
                rows.append(row)
    return schema, rows


def first(row: dict[int, Any], field: int, default: Any = None) -> Any:
    vals = row.get(field)
    if not vals:
        return default
    return vals[-1]


def as_int(row: dict[int, Any], field: int, default: int = 0) -> int:
    v = first(row, field, default)
    return int(v) if isinstance(v, (int, float)) else default


def as_str(row: dict[int, Any], field: int, default: str = "") -> str:
    v = first(row, field, default)
    if isinstance(v, bytes):
        return v.decode("utf-8", "replace")
    return str(v) if isinstance(v, str) else default


def load_localization(root: pathlib.Path) -> dict[int, str]:
    _schema, rows = load_table(root / "recon" / "tables" / "c_en.data")
    out: dict[int, str] = {}
    for row in rows:
        key = first(row, 1)
        # c_en stores the value on field 2 as length-delimited UTF-8.
        vals = row.get(2)
        if isinstance(key, int) and vals:
            for v in vals:
                if isinstance(v, bytes):
                    try:
                        out[key] = v.decode("utf-8")
                    except UnicodeDecodeError:
                        pass
                    break
    return out


TAG_RE = re.compile(r"<[^<>]{1,48}>")


def clean_text(raw: str | None) -> str | None:
    if not raw:
        return None
    s = raw.replace("\r\n", "\n").replace("\r", "\n")
    s = TAG_RE.sub("", s).strip()
    if not s or "\x00" in s or s.lower() == "none":
        return None
    return s


def loc_text(loc: dict[int, str], key: Any) -> str | None:
    if not isinstance(key, int) or key <= 0:
        return None
    return clean_text(loc.get(key))


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_tasks(root: pathlib.Path) -> dict[str, Any]:
    path = root / "data" / "tasks.json"
    if not path.is_file():
        return {"tasks": {}, "steps": {}, "actions": {}}
    return json.loads(path.read_text(encoding="utf-8"))


def build_metadata(root: pathlib.Path) -> dict[str, Any]:
    meta_dir = root / "recon" / "tables_meta"
    base_dir = root / "recon" / "tables"
    loc = load_localization(root)

    sources: dict[str, Any] = {}
    def record_source(table: str, path: pathlib.Path, rows: int) -> None:
        sources[table] = {
            "file": str(path.relative_to(root)).replace("\\", "/"),
            "rows": rows,
            "sha256": sha256_file(path),
        }

    # ---- Quest / task UI tables -------------------------------------------------
    _, task_rows = load_table(meta_dir / "c_tasktaskuitable.data")
    record_source("c_tasktaskuitable", meta_dir / "c_tasktaskuitable.data", len(task_rows))
    _, poi_task_rows = load_table(meta_dir / "c_tasktaskuitable_poi.data")
    record_source("c_tasktaskuitable_poi", meta_dir / "c_tasktaskuitable_poi.data", len(poi_task_rows))
    _, type_rows = load_table(meta_dir / "c_tasktypeuitable.data")
    record_source("c_tasktypeuitable", meta_dir / "c_tasktypeuitable.data", len(type_rows))
    _, set_rows = load_table(meta_dir / "c_tasksetuitable.data")
    record_source("c_tasksetuitable", meta_dir / "c_tasksetuitable.data", len(set_rows))
    _, step_rows = load_table(meta_dir / "c_taskstepuitable.data")
    record_source("c_taskstepuitable", meta_dir / "c_taskstepuitable.data", len(step_rows))
    _, step_poi_rows = load_table(meta_dir / "c_taskstepuitable_poi.data")
    record_source("c_taskstepuitable_poi", meta_dir / "c_taskstepuitable_poi.data", len(step_poi_rows))
    _, action_rows = load_table(meta_dir / "c_taskactionsuitable.data")
    record_source("c_taskactionsuitable", meta_dir / "c_taskactionsuitable.data", len(action_rows))
    _, action_poi_rows = load_table(meta_dir / "c_taskactionuitable_poi.data")
    record_source("c_taskactionuitable_poi", meta_dir / "c_taskactionuitable_poi.data", len(action_poi_rows))

    categories: dict[str, Any] = {}
    for row in type_rows:
        cid = as_int(row, 1)
        name = loc_text(loc, as_int(row, 2))
        categories[str(cid)] = {
            "id": cid,
            "name": name,
            "icon": clean_text(as_str(row, 3)) or None,
        }

    sets: dict[str, Any] = {}
    for row in set_rows:
        sid = as_int(row, 1)
        sets[str(sid)] = {
            "name": loc_text(loc, as_int(row, 2)),
            "title": loc_text(loc, as_int(row, 3)),
            "description": loc_text(loc, as_int(row, 4)),
        }

    quests: dict[str, Any] = {}
    for row in task_rows:
        qid = as_int(row, 1)
        if qid <= 0:
            continue
        category_id = as_int(row, 6)
        set_id = as_int(row, 14) or None
        quests[str(qid)] = {
            "id": qid,
            "source": "c_tasktaskuitable",
            "kind": "quest",
            "name": loc_text(loc, as_int(row, 2)),
            "subtitle": loc_text(loc, as_int(row, 3)),
            "description": loc_text(loc, as_int(row, 4)),
            "area": loc_text(loc, as_int(row, 5)),
            "category_id": category_id or None,
            "category": categories.get(str(category_id), {}).get("name") if category_id else None,
            "set_id": set_id,
            "set_name": sets.get(str(set_id), {}).get("name") if set_id else None,
            "set_title": sets.get(str(set_id), {}).get("title") if set_id else None,
            "hidden": bool(as_int(row, 7)),
            "name_id": as_int(row, 2) or None,
            "description_id": as_int(row, 4) or None,
        }
    for row in poi_task_rows:
        qid = as_int(row, 1)
        if qid <= 0:
            continue
        # POI table uses field 4 for the title and field 5 for the description.
        set_id = as_int(row, 9) or None
        quests[str(qid)] = {
            "id": qid,
            "source": "c_tasktaskuitable_poi",
            "kind": "poi",
            "name": loc_text(loc, as_int(row, 4)),
            "subtitle": loc_text(loc, as_int(row, 6)),
            "description": loc_text(loc, as_int(row, 5)),
            "area": loc_text(loc, as_int(row, 7)),
            "category_id": None,
            "category": "Point of Interest",
            "set_id": set_id,
            "set_name": sets.get(str(set_id), {}).get("name") if set_id else None,
            "set_title": sets.get(str(set_id), {}).get("title") if set_id else None,
            "hidden": bool(as_int(row, 3)),
            "name_id": as_int(row, 4) or None,
            "description_id": as_int(row, 5) or None,
            "poi_task_type": as_int(row, 2) or None,
            "world_id": as_int(row, 10) or None,
            "subregion_id": str(as_int(row, 11)) if as_int(row, 11) else None,
        }

    steps: dict[str, Any] = {}
    for row in step_rows:
        sid = as_int(row, 1)
        if sid <= 0:
            continue
        op = loc_text(loc, as_int(row, 3))
        jump = as_int(row, 4) or None
        if op or jump:
            steps[str(sid)] = {"text": op, "jump_id": jump}
    # POI step UI has no authored text; include IDs that exist so coverage is explicit.
    for row in step_poi_rows:
        sid = as_int(row, 1)
        if sid > 0 and str(sid) not in steps:
            steps[str(sid)] = {"text": None, "jump_id": None}

    actions: dict[str, Any] = {}
    for row in action_rows:
        aid = as_int(row, 1)
        if aid <= 0:
            continue
        desc = loc_text(loc, as_int(row, 2))
        if desc:
            actions[str(aid)] = {"description": desc}
    for row in action_poi_rows:
        aid = as_int(row, 1)
        if aid <= 0:
            continue
        desc = loc_text(loc, as_int(row, 2))
        if desc:
            actions[str(aid)] = {"description": desc}

    # ---- Currencies -------------------------------------------------------------
    _, money_rows = load_table(meta_dir / "c_moneytable.data")
    record_source("c_moneytable", meta_dir / "c_moneytable.data", len(money_rows))
    _, money_item_rows = load_table(meta_dir / "p_moneytable.data")
    record_source("p_moneytable", meta_dir / "p_moneytable.data", len(money_item_rows))
    item_by_type: dict[int, dict[int, Any]] = {}
    for row in money_item_rows:
        mid = as_int(row, 1)
        item_by_type[mid] = row
    currencies: dict[str, Any] = {}
    for row in money_rows:
        mid = as_int(row, 1)
        if mid <= 0:
            continue
        name_id = as_int(row, 2) or None
        name = loc_text(loc, name_id)
        item_row = item_by_type.get(mid)
        item_id = as_int(item_row, 3) if item_row else None
        atlas = clean_text(as_str(row, 3)) or None
        currencies[str(mid)] = {
            "money_type": mid,
            "name": name,
            "name_id": name_id,
            "item_id": item_id,
            "premium": bool(as_int(item_row, 4)) if item_row else False,
            "icon_atlas_path": atlas,
            "source": "c_moneytable+p_moneytable",
        }

    # ---- Maps / regions ---------------------------------------------------------
    map_path = base_dir / "p_mapdatatable.data"
    _, map_rows = load_table(map_path)
    record_source("p_mapdatatable", map_path, len(map_rows))
    reg_path = meta_dir / "p_regiontable.data"
    _, reg_rows = load_table(reg_path)
    record_source("p_regiontable", reg_path, len(reg_rows))
    sub_path = meta_dir / "p_subregiontable.data"
    _, sub_rows = load_table(sub_path)
    record_source("p_subregiontable", sub_path, len(sub_rows))

    regions = {
        str(as_int(r, 1)): {
            "id": as_int(r, 1),
            "name": loc_text(loc, as_int(r, 2)),
            "subregion_ids": [str(x) for x in r.get(4, []) if isinstance(x, int)],
        }
        for r in reg_rows if as_int(r, 1) > 0
    }
    subregions = {
        str(as_int(r, 1)): {
            "id": as_int(r, 1),
            "name": loc_text(loc, as_int(r, 2)),
        }
        for r in sub_rows if as_int(r, 1) > 0
    }

    maps: dict[str, Any] = {}
    for row in map_rows:
        mid = as_int(row, 1)
        if mid <= 0:
            continue
        world_id = as_int(row, 2) or None
        zone_id = as_int(row, 3) or None
        region_local = as_int(row, 4) or None
        sub_local = as_int(row, 5) or None
        level_path = as_str(row, 6)
        module_type = as_int(row, 7) or None
        bsubregion = bool(as_int(row, 10))
        region_key = str(mid // 1000) if bsubregion else None
        sub_key = str(mid) if bsubregion else None
        region = regions.get(region_key or "")
        sub = subregions.get(sub_key or "")
        region_name = region["name"] if region else None
        subregion_name = sub["name"] if sub else None
        level_hint = ""
        for token, kind in (
            ("SP_OW_Main", "world"),
            ("QuestMain", "quest"),
            ("RepeatableDungeon", "dungeon"),
            ("Dungeon", "dungeon"),
            ("CreateRole", "character_creation"),
        ):
            if token.lower() in level_path.lower():
                level_hint = kind
                break
        if module_type == 2 or level_hint == "world":
            kind = "world"
        elif level_hint:
            kind = level_hint
        else:
            kind = "instance"
        parts = [p for p in (subregion_name, region_name) if p]
        name = ", ".join(parts) if parts else None
        maps[str(mid)] = {
            "id": mid,
            "name": name,
            "world_id": world_id,
            "zone_id": zone_id,
            "region_id": region_local,
            "subregion_id": sub_local,
            "region_key": region_key,
            "subregion_key": sub_key,
            "region_name": region_name,
            "subregion_name": subregion_name,
            "module_type": module_type,
            "bsubregion": bsubregion,
            "kind": kind,
            "level_hint": level_hint or None,
            "level_path": level_path or None,
            "source": "p_mapdatatable+p_regiontable+p_subregiontable",
        }

    # ---- Terminology and derived labels ----------------------------------------
    terminology = {
        "team_level": {
            "label": "Reputation Level",
            "source": "c_en 1030000296 'Current Reputation Level' and objective text 'Reach Reputation Level {0}.'",
            "verified": True,
        },
        "team_exp": {
            "label": "Reputation EXP",
            "source": "derived from team_level/team_exp; no standalone authored English label was found",
            "verified": False,
        },
        "stamina": {
            "label": "Vitality",
            "source": "c_en 1890000132 'Vitality' and 1010500003 'Vitality Cost:'",
            "verified": True,
        },
        "world_level": {
            "label": "World Level",
            "source": "kept as server field label; no authored English localization string was found",
            "verified": False,
        },
        "character_level": {
            "label": "Character Level",
            "source": "character record level field",
            "verified": True,
        },
        "currency": {
            "label": "Wallet",
            "source": "resolved per money type through c_moneytable + p_moneytable",
            "verified": True,
        },
    }

    # ---- Coverage summary against locally authored tasks.json ------------------
    tasks_json = load_tasks(root)
    task_ids = set(int(k) for k in tasks_json.get("tasks", {}).keys() if str(k).isdigit())
    step_ids = set(int(k) for k in tasks_json.get("steps", {}).keys() if str(k).isdigit())
    action_ids = set(int(k) for k in tasks_json.get("actions", {}).keys() if str(k).isdigit())

    def objective_for_step(sid: str) -> tuple[bool, list[str]]:
        step_def = tasks_json.get("steps", {}).get(sid) or {}
        texts: list[str] = []
        if sid in steps and steps[sid].get("text"):
            texts.append(steps[sid]["text"])
        for aid in step_def.get("actions", []) or []:
            a = actions.get(str(aid))
            if a and a.get("description") and a["description"] not in texts:
                texts.append(a["description"])
        return (bool(texts), texts)

    quest_with_name = 0
    quest_with_category = 0
    quest_with_desc = 0
    quest_with_area = 0
    step_with_text = 0
    step_total = 0
    action_with_text = 0
    action_total = 0
    for qid in task_ids:
        q = quests.get(str(qid))
        if q:
            if q.get("name"):
                quest_with_name += 1
            if q.get("category"):
                quest_with_category += 1
            if q.get("description"):
                quest_with_desc += 1
            if q.get("area"):
                quest_with_area += 1
        for sid in (tasks_json.get("tasks", {}).get(str(qid), {}) or {}).get("steps", []) or []:
            step_total += 1
            has, _ = objective_for_step(str(sid))
            if has:
                step_with_text += 1
            step_def = tasks_json.get("steps", {}).get(str(sid)) or {}
            for aid in step_def.get("actions", []) or []:
                action_total += 1
                if str(aid) in actions:
                    action_with_text += 1

    coverage = {
        "tasks_json_total": len(task_ids),
        "quests_with_name": quest_with_name,
        "quests_with_category": quest_with_category,
        "quests_with_description": quest_with_desc,
        "quests_with_area": quest_with_area,
        "steps_referenced_total": step_total,
        "steps_with_objective_text": step_with_text,
        "actions_referenced_total": action_total,
        "actions_with_description": action_with_text,
        "currencies_total": len(currencies),
        "currencies_with_name": sum(1 for c in currencies.values() if c.get("name")),
        "currencies_with_mapped_item": sum(1 for c in currencies.values() if c.get("item_id")),
        "maps_total": len(maps),
        "maps_with_name": sum(1 for m in maps.values() if m.get("name")),
        "maps_by_kind": {
            kind: sum(1 for m in maps.values() if m.get("kind") == kind)
            for kind in sorted({m.get("kind") for m in maps.values()})
        },
        "quests_ui_rows_total": len(quests),
        "quests_ui_rows_with_name": sum(1 for q in quests.values() if q.get("name")),
    }

    return {
        "schema": 1,
        "description": "Resolved Silver Palace terminology from local authored tables and c_en localization.",
        "generated_by": "tools/blueprint/extract_metadata.py",
        "sources": sources,
        "localization": {
            "table": "c_en",
            "file": "recon/tables/c_en.data",
            "rows": len(loc),
            "sha256": sha256_file(base_dir / "c_en.data"),
        },
        "categories": categories,
        "task_sets": sets,
        "quests": dict(sorted(quests.items(), key=lambda kv: int(kv[0]))),
        "steps": dict(sorted(steps.items(), key=lambda kv: int(kv[0]))),
        "actions": dict(sorted(actions.items(), key=lambda kv: int(kv[0]))),
        "currencies": dict(sorted(currencies.items(), key=lambda kv: int(kv[0]))),
        "regions": regions,
        "subregions": subregions,
        "maps": dict(sorted(maps.items(), key=lambda kv: int(kv[0]))),
        "terminology": terminology,
        "coverage": coverage,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(ROOT))
    ap.add_argument("--out", default=None)
    args = ap.parse_args()
    root = pathlib.Path(args.root).resolve()
    out = pathlib.Path(args.out) if args.out else root / "data" / "blueprint" / "metadata.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    meta = build_metadata(root)
    out.write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    cov = meta["coverage"]
    print(f"wrote {out} ({out.stat().st_size} bytes)")
    print(f"quests: {cov['quests_with_name']}/{cov['tasks_json_total']} named, "
          f"{cov['quests_with_category']} categorized, {cov['quests_with_area']} with area")
    print(f"steps: {cov['steps_with_objective_text']}/{cov['steps_referenced_total']} with objective text; "
          f"actions: {cov['actions_with_description']}/{cov['actions_referenced_total']} with description")
    print(f"currencies: {cov['currencies_with_name']}/{cov['currencies_total']} named, "
          f"{cov['currencies_with_mapped_item']} item-mapped")
    print(f"maps: {cov['maps_with_name']}/{cov['maps_total']} named; kinds={cov['maps_by_kind']}")


if __name__ == "__main__":
    main()

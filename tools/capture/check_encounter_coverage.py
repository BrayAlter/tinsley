#!/usr/bin/env python3
"""Authored encounter and collection coverage check (offline, read-only).

What this checks
----------------
Encounter (battle attribute row) coverage:
  * installed rows in data/battle_attributes.json match the prior validated row
    disposition (41 exact rows, 12 promoted candidates, 13th candidate attr 6,
    7 legacy rows without ID, five missing rows absent, no fabrication);
  * the missing rows are enumerated independently from the validated named
    encounter -> requested AttributeID associations, not from a hardcoded
    "missing" list:
        206061 (Experimentum Albi I) -> 34001, 34002, 34003
        11410901 (scripted / custom-world battle) -> 102
        320000 (monster instance 4200109 override) -> 1106
  * each named encounter's authored anchor is verified against local plaintext
    tables (stage rows / task action), and each requested id is attributed to
    exactly one named encounter;
  * a positive control (sanitized play 100017601 attrs in data/battle_data.json)
    must resolve to already-installed rows;
  * candidate-stage inventory gap 33004 (documented, touches 14 authored stage
    candidates) is kept separate from the five named-encounter refusal rows.

Collection coverage (type 27 / type 51 task waits):
  * independently enumerates all normal type 27 / type 51 actions in
    data/tasks.json and classifies them using docs/WORLD-PREDICATE-EVIDENCE.md
    and the authored collection/drop tables:
        3  fixed-drop rows (p1 + p2): 3112201600, 4100400700, 8020500100
        4  p2-empty rows:              90360200, 90360201, 90370100, 90390200
        6  p1=0 world-placement rows:  610399000100..610399000105
        3  type 51 rows:               8030500200, 8070103100, 8070700500
  * verifies the actual placement templates (3002, 40057, 40076, 20002,
    20003, 202, 40007..40010): whether static placements exist, whether their
    template/drop/unlock data is currently supported (unlock_type 0/1/2 with
    authored unlock parameter), and which rows are therefore blocked by a
    reason other than the missing task-source spawn producer.

Evidence boundary
-----------------
Only local plaintext datasets are read:
  data/battle_attributes.json (+ .bak* legacy backups), data/gameplay.json,
  data/progression.json, data/collection.json, data/drops.json,
  data/tasks.json, data/items.json, data/patrol_monsters.json,
  data/battle_data.json.
No raw captures, no decryption/codec/key material, no package extraction, no
network, no credentials, no writes. Missing rows are never reconstructed.
Sanitized gameplay facts are the documented values in
docs/WORLD-PREDICATE-EVIDENCE.md, docs/ASTRA-DUNGEON-DATA-EXTRACTION-AUDIT.md,
docs/DEEPSEEK-DUNGEON-ENCOUNTER-ARCHITECTURE-AUDIT.md,
docs/QUEST-EVIDENCE-BLOCKER-REPORT.md and
docs/ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md.  data/battle_data.json is used only for
its sanitized play_data.attr_ids positive control; row hex/envelopes are ignored.
"""
from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DATA = ROOT / "data"

# --- prior validated battle-attribute row disposition -----------------------
EXPECTED_INSTALLED_COUNT = 41
EXPECTED_INSTALLED_IDS = {
    4, 5, 6, 7, 15, 17, 103,
    30001, 30003, 30010,
    31001, 31002, 31003, 31004, 31005, 31010,
    32001, 32003, 32004,
    33002, 33003,
    35001, 35002, 35003, 35007,
    36001, 36004, 36007, 36008,
    37001,
    38002, 39001,
    42001, 42002, 42010, 42011, 42012, 43001,
    75001, 78002, 100011,
}
PROMOTED_ROWS = {
    5, 103, 30010, 33002, 33003,
    35002, 35003, 36001, 38002, 39001, 75001, 78002,
}
LEGACY_ROWS_WITHOUT_ID = {
    30001, 30003, 32003, 32004, 35007, 36004, 100011,
}
PROMOTED_ROW_KEYS = 40
MISSING_ROWS_EXPECTED = {102, 1106, 34001, 34002, 34003}

# Named encounters: sanitized gameplay facts (see module docstring).
NAMED_ENCOUNTERS = (
    {
        "id": "206061",
        "label": "Experimentum Albi I",
        "kind": "repeatable_dungeon",
        "required_attrs": (34001, 34002, 34003),
        "stage": {
            "DungeonTypeID": 14,
            "DungeonGroupID": 20606,
            "BattleID": [91213902],
            "MapID": 100001004001,
            "MonsterLevel": 10,
        },
        "wave_note": "field 200101006 / wave 1 device 204006001 -> 34003,34002,34001",
    },
    {
        "id": "11410901",
        "label": "scripted / custom-world battle",
        "kind": "custom_world_battle",
        "required_attrs": (102,),
        "task_id": 11410901,
        "action_id": "114109010000",
        "step_id": "1141090100",
        "client_param1": "11410901",
        "target_type": 49,
        "wave_note": "c_customworldbattle[11410901] field 108114101 / device 31006011 -> 102",
    },
    {
        "id": "320000",
        "label": "monster instance 4200109 override",
        "kind": "repeatable_dungeon",
        "required_attrs": (1106,),
        "stage": {
            "DungeonTypeID": 18,
            "DungeonGroupID": 30002,
            "BattleID": [25001013, 25001014],
            "MapID": 203001001001,
            "MonsterLevel": 35,
        },
        "override_note": "monster instance 4200109 overrides FightAttribute 1106, level 80",
    },
)
POSITIVE_CONTROL_PLAY = 100017601
POSITIVE_CONTROL_ATTRS = (42011, 42012, 17, 15)
# Documented candidate-stage inventory gap, not a named-encounter refusal row.
CANDIDATE_INVENTORY_ONLY = {33004: 14}

# --- collection row disposition (docs/WORLD-PREDICATE-EVIDENCE.md) ---------
TYPE27_FIXED_DROP = {
    "3112201600": {"task": 31122, "step": 31122016, "p1": 21700063, "p2": 40057, "drop": 414057},
    "4100400700": {"task": 41004, "step": 41004007, "p1": 21800001, "p2": 3002, "drop": 413010},
    "8020500100": {"task": 80205, "step": 80205001, "p1": 21700083, "p2": 40076, "drop": 414076},
}
TYPE27_EMPTY_P2 = {
    "90360200": {"task": 9036, "step": 903602, "p1": 21700014, "template": 40007, "drop": 414008},
    "90360201": {"task": 9036, "step": 903602, "p1": 21700015, "template": 40008, "drop": 414009},
    "90370100": {"task": 9037, "step": 903701, "p1": 21700016, "template": 40009, "drop": 414010},
    "90390200": {"task": 9039, "step": 903902, "p1": 21700017, "template": 40010, "drop": 414011},
}
TYPE27_WORLD_PLACEMENT = {
    "610399000100": {"task": 61039900, "step": 6103990001, "p2": 111661, "unlock_param": 61260502},
    "610399000101": {"task": 61039900, "step": 6103990001, "p2": 111662, "unlock_param": 61260502},
    "610399000102": {"task": 61039900, "step": 6103990001, "p2": 111663, "unlock_param": 61260502},
    "610399000103": {"task": 61039900, "step": 6103990001, "p2": 111664, "unlock_param": 61260501},
    "610399000104": {"task": 61039900, "step": 6103990001, "p2": 111665, "unlock_param": 61260501},
    "610399000105": {"task": 61039900, "step": 6103990001, "p2": 111666, "unlock_param": 61260501},
}
TYPE51_ROWS = {
    "8030500200": {"task": 80305, "step": 80305002, "p1": 20002},
    "8070103100": {"task": 80701, "step": 80701031, "p1": 20003},
    "8070700500": {"task": 80707, "step": 80707005, "p1": 20003},
}
EXPECTED_PLACEMENT_COUNTS = {
    3002: 148,
    40057: 0,
    40076: 0,
    20002: 2,
    20003: 38,
    202: 36,
    40007: 0,
    40008: 0,
    40009: 0,
    40010: 0,
}
RELATED_TEMPLATES = tuple(EXPECTED_PLACEMENT_COUNTS)
WANTED_POSTER_DROP = 311001
WANTED_POSTER_FIXED = [[770013, 15]]


def load_json(path: Path):
    with path.open("r", encoding="utf-8") as f:
        return json.load(f)


def _require(errors: list[str], cond: bool, msg: str) -> bool:
    if not cond:
        errors.append(msg)
    return cond


def enumerate_missing(installed_ids: set[int], requested_by_encounter: dict[str, tuple[int, ...]]) -> list[int]:
    """Pure independent enumeration: requested union minus installed rows."""
    requested = {a for attrs in requested_by_encounter.values() for a in attrs}
    return sorted(requested - set(installed_ids))


def check_encounters(data: dict, errors: list[str]) -> dict:
    ba = data["battle_attributes.json"]
    rows = ba.get("rows")
    if not _require(errors, isinstance(rows, list), "battle_attributes.json: rows must be a list"):
        return {}
    for i, r in enumerate(rows):
        _require(errors, isinstance(r, dict), f"battle_attributes row {i}: not an object")
        if not isinstance(r, dict):
            continue
        _require(errors, isinstance(r.get("AttributeID"), int), f"battle_attributes row {i}: AttributeID missing/not int")
        _require(errors, len(r) in (PROMOTED_ROW_KEYS - 1, PROMOTED_ROW_KEYS),
                 f"battle_attributes row {i}: unexpected key count {len(r)}")

    ids = [r.get("AttributeID") for r in rows if isinstance(r, dict)]
    _require(errors, len(ids) == len(set(ids)), "battle_attributes.json: duplicate AttributeID")
    installed_set = {i for i in ids if isinstance(i, int)}
    _require(errors, len(rows) == EXPECTED_INSTALLED_COUNT,
             f"battle_attributes.json: expected {EXPECTED_INSTALLED_COUNT} rows, got {len(rows)}")
    _require(errors, installed_set == EXPECTED_INSTALLED_IDS,
             "battle_attributes.json: installed ID set differs from validated 41-row disposition")

    by_id = {r["AttributeID"]: r for r in rows if isinstance(r, dict) and isinstance(r.get("AttributeID"), int)}
    _require(errors, 6 in installed_set, "battle_attributes.json: 13th validated candidate attr 6 missing")
    for aid in sorted(PROMOTED_ROWS):
        r = by_id.get(aid)
        ok = bool(
            r is not None
            and len(r) == PROMOTED_ROW_KEYS
            and r.get("AttributeGrowthID") == 101
            and r.get("ID")
        )
        _require(errors, ok, f"battle_attributes.json: promoted row {aid} not conformant (40 keys/growth 101/ID)")
    no_id = {aid for aid, r in by_id.items() if not r.get("ID")}
    _require(errors, no_id == LEGACY_ROWS_WITHOUT_ID,
             f"battle_attributes.json: rows without ID {sorted(no_id)} != legacy set {sorted(LEGACY_ROWS_WITHOUT_ID)}")

    for aid in sorted(MISSING_ROWS_EXPECTED):
        _require(errors, aid not in installed_set,
                 f"battle_attributes.json: missing row {aid} was fabricated/present")

    # Every missing row must also stay absent from legacy backup datasets.
    backups_checked = 0
    data_dir: Path = data["_data_dir"]
    for p in sorted(data_dir.glob("battle_attributes.json.bak*")):
        try:
            b = load_json(p)
        except Exception as exc:  # malformed backup is itself a finding
            errors.append(f"{p.name}: unreadable backup: {exc}")
            continue
        backups_checked += 1
        bids = {r.get("AttributeID") for r in b.get("rows", []) if isinstance(r, dict)}
        clash = sorted(MISSING_ROWS_EXPECTED & bids)
        _require(errors, not clash, f"{p.name}: missing row(s) {clash} present in legacy backup")

    # Named encounter associations + exact authored anchors.
    requested_by_encounter: dict[str, tuple[int, ...]] = {}
    encounter_rows = []
    for enc in NAMED_ENCOUNTERS:
        eid = enc["id"]
        attrs = tuple(int(a) for a in enc["required_attrs"])
        requested_by_encounter[eid] = attrs
        anchor_ok = True
        anchor_detail = ""

        if enc["kind"] == "repeatable_dungeon":
            g_row = data["gameplay.json"].get("p_repeatabledungeonstable", {}).get("rows", {}).get(eid)
            if not _require(errors, isinstance(g_row, dict), f"encounter {eid}: missing p_repeatabledungeonstable row"):
                anchor_ok = False
            else:
                for k, v in enc["stage"].items():
                    good = g_row.get(k) == v
                    if not good:
                        errors.append(f"encounter {eid}: authored {k}={g_row.get(k)!r} != expected {v!r}")
                    anchor_ok = anchor_ok and good
                # progression.json mirrors the same P table; cross-check when present.
                p_row = data["progression.json"].get("repeatable_dungeons", {}).get(eid)
                if _require(errors, isinstance(p_row, dict), f"encounter {eid}: missing progression repeatable_dungeons row"):
                    mirror = {
                        "dungeon_type_id": enc["stage"]["DungeonTypeID"],
                        "dungeon_group_id": enc["stage"]["DungeonGroupID"],
                        "battle_ids": enc["stage"]["BattleID"],
                        "map_id": enc["stage"]["MapID"],
                        "monster_level": enc["stage"]["MonsterLevel"],
                    }
                    for k, v in mirror.items():
                        if p_row.get(k) != v:
                            errors.append(f"encounter {eid}: progression {k}={p_row.get(k)!r} != {v!r}")
                            anchor_ok = False
                _require(errors, bool(g_row.get("BattleID")),
                         f"encounter {eid}: empty BattleID (must not pass by vacuous coverage)")
                grp = data["gameplay.json"].get("p_repeatabledungeonsgrouptable", {}).get("rows", {}).get(
                    str(enc["stage"]["DungeonGroupID"]))
                _require(errors, isinstance(grp, dict),
                         f"encounter {eid}: missing dungeon group {enc['stage']['DungeonGroupID']}")
                anchor_detail = "stage_row+progression_mirror"
        elif enc["kind"] == "custom_world_battle":
            tid = str(enc["task_id"])
            task = data["tasks.json"].get("tasks", {}).get(tid)
            if not _require(errors, isinstance(task, dict), f"encounter {eid}: missing task {tid} in tasks.json"):
                anchor_ok = False
            else:
                step = data["tasks.json"].get("steps", {}).get(enc["step_id"])
                act = data["tasks.json"].get("actions", {}).get(enc["action_id"])
                checks = [
                    (isinstance(step, dict) and step.get("task_id") == enc["task_id"]
                     and enc["action_id"] in (step.get("actions") or []), "step/action linkage"),
                    (enc["step_id"] in (task.get("steps") or []), "task step list"),
                    (isinstance(act, dict) and act.get("client_param1") == enc["client_param1"]
                     and act.get("target_type") == enc["target_type"], "action client_param1/target_type"),
                    (eid not in data["gameplay.json"].get("p_repeatabledungeonstable", {}).get("rows", {}),
                     "not a P repeatable dungeon stage"),
                ]
                for good, what in checks:
                    if not _require(errors, bool(good), f"encounter {eid}: authored anchor failed ({what})"):
                        anchor_ok = False
                anchor_detail = "task_action_client_param1"
        else:
            errors.append(f"encounter {eid}: unknown kind {enc['kind']}")
            anchor_ok = False

        # Ensure the sanitized constant itself stays aligned with the disposition.
        if enc.get("override_note"):
            _require(errors, attrs == (1106,), f"encounter {eid}: override attr mismatch")
        encounter_rows.append({
            "id": eid,
            "label": enc["label"],
            "kind": enc["kind"],
            "required_attrs": list(attrs),
            "missing_attrs": sorted(set(attrs) - installed_set),
            "covered_attrs": sorted(set(attrs) & installed_set),
            "status": "covered" if set(attrs) <= installed_set else "blocked_missing_rows",
            "anchor_ok": bool(anchor_ok),
            "anchor": anchor_detail,
            "note": enc.get("wave_note") or enc.get("override_note") or "",
        })

    # Exact attribution: one named encounter per requested attr, union == 5 rows.
    attribution: dict[int, list[str]] = {}
    for eid, attrs in requested_by_encounter.items():
        for a in attrs:
            attribution.setdefault(a, []).append(eid)
    multi = {str(a): v for a, v in attribution.items() if len(v) != 1}
    _require(errors, not multi, f"named encounter attr attribution not exact/unique: {multi}")
    requested_union = set(attribution)
    _require(errors, requested_union == MISSING_ROWS_EXPECTED,
             f"named encounter requested union {sorted(requested_union)} != expected {sorted(MISSING_ROWS_EXPECTED)}")

    missing_enum = enumerate_missing(installed_set, requested_by_encounter)
    _require(errors, set(missing_enum) == MISSING_ROWS_EXPECTED,
             f"independent missing enumeration {missing_enum} != {sorted(MISSING_ROWS_EXPECTED)}")
    for enc_row in encounter_rows:
        _require(errors, enc_row["status"] == "blocked_missing_rows",
                 f"named encounter {enc_row['id']} unexpectedly covered/partial: {enc_row['status']}")
        _require(errors, enc_row["anchor_ok"], f"named encounter {enc_row['id']} authored anchor not verified")

    # Positive control: sanitized battle_data.json attrs must be covered.
    bd = data["battle_data.json"]
    play = bd.get("play_data") or {}
    play_attrs = [int(x) for x in (play.get("attr_ids") or [])]
    _require(errors, play.get("id") == POSITIVE_CONTROL_PLAY,
             f"battle_data.json: play id {play.get('id')} != {POSITIVE_CONTROL_PLAY}")
    _require(errors, tuple(play_attrs) == POSITIVE_CONTROL_ATTRS,
             f"battle_data.json: attr_ids {play_attrs} != {list(POSITIVE_CONTROL_ATTRS)}")
    control_missing = sorted(set(play_attrs) - installed_set)
    _require(errors, not control_missing,
             f"battle_data.json positive control attrs unexpectedly uncovered: {control_missing}")

    # Documented candidate-stage inventory gap: separate from named blockers.
    inventory_gap = {}
    for aid, touches in sorted(CANDIDATE_INVENTORY_ONLY.items()):
        present = aid in installed_set
        _require(errors, not present, f"candidate inventory row {aid} unexpectedly installed")
        inventory_gap[str(aid)] = {"documented_stage_touches": touches, "installed": present}

    # Cross-namespace collisions: ids that also occur in unrelated plaintext
    # tables must not be confused with missing battle-attribute rows.
    prog = data["progression.json"]
    coll = data["collection.json"]
    collisions = {}
    for aid in sorted(MISSING_ROWS_EXPECTED):
        namespaces = []
        # attr_enum contains stat enum IDs (e.g. 102 = ATK, 1106 = DEF_BloodElement_Ice)
        if any(v == aid for v in (prog.get("attr_enum") or {}).values()):
            namespaces.append("progression.attr_enum")
        if str(aid) in (prog.get("items") or {}):
            namespaces.append("progression.items")
        if str(aid) in (coll.get("world") or {}):
            namespaces.append("collection.world_uid")
        collisions[str(aid)] = namespaces

    return {
        "installed_rows": len(rows),
        "installed_unique": len(installed_set),
        "installed_matches_validated_set": installed_set == EXPECTED_INSTALLED_IDS,
        "promoted_rows_present": sorted(PROMOTED_ROWS & installed_set),
        "legacy_no_id_rows": sorted(no_id),
        "missing_rows_absent": sorted(MISSING_ROWS_EXPECTED - installed_set),
        "backups_checked": backups_checked,
        "named_encounters": encounter_rows,
        "requested_union": sorted(requested_union),
        "missing_enumeration": missing_enum,
        "attr_to_encounter": {str(k): v for k, v in sorted(attribution.items())},
        "positive_control": {
            "play_id": play.get("id"),
            "attr_ids": play_attrs,
            "missing": control_missing,
        },
        "candidate_inventory_only": inventory_gap,
        "cross_namespace_collisions": collisions,
    }


def _fixed_drop_ids_for_template(ct_row: dict, drops: dict, p1: int):
    hits = []
    for did in (ct_row.get("DropID") or []):
        for item, cnt in ((drops.get(str(did), {}) or {}).get("fixed") or []):
            if int(item) == p1:
                hits.append((int(did), int(cnt)))
    return hits


def _placements_for_template(coll: dict, template: int):
    return sorted(
        ((int(uniq), w) for uniq, w in (coll.get("world") or {}).items()
         if int(w.get("template", 0)) == template),
        key=lambda kv: kv[0],
    )


def _static_placement_status(coll: dict, drops: dict, steps: dict, patrol_ids: set[int], template: int) -> dict:
    """Classify authored static placements without inventing runtime rules.

    Supported iff template/meta exist, the placement's drops resolve (direct
    drop row or container drop group with authored child cfgs), block is set,
    and unlock is one the server implements: 0 always, 1 battle-win play_id
    (verified here to resolve to an authored patrol cluster), 2 step unlock
    (verified here against authored step ids). unlock_type >= 3 is unsupported.
    """
    meta = (coll.get("collection_meta") or {}).get(str(template))
    entry = (coll.get("collection") or {}).get(str(template))
    meta_ok = isinstance(meta, dict) and isinstance(entry, dict)
    template_drops = list((entry or {}).get("drops") or [])
    placements = _placements_for_template(coll, template)
    supported, blocked = [], []
    unlock_types = Counter()
    for uniq, w in placements:
        reasons = []
        if not meta_ok:
            reasons.append("missing collection template/meta")
        for d in (w.get("drops") or template_drops):
            if str(d) in drops:
                row = drops[str(d)] or {}
                if not (row.get("fixed") or row.get("subdrops") or row.get("groups")):
                    reasons.append(f"drop {d} empty")
            elif str(d) in (coll.get("drop_groups") or {}):
                grp = coll["drop_groups"][str(d)]
                if not grp or any(str(it.get("cfg")) not in (coll.get("collection_meta") or {}) for it in grp):
                    reasons.append(f"drop group {d} invalid/missing child cfg")
            else:
                reasons.append(f"drop {d} unresolved")
        if not int(w.get("block", 0)):
            reasons.append("missing block")
        ut = int(w.get("unlock_type", 0))
        up = int(w.get("unlock_param", 0))
        unlock_types[ut] += 1
        if ut == 0:
            pass
        elif ut == 1:
            if up not in patrol_ids:
                reasons.append(f"unlock_type=1 param {up} not an authored patrol cluster")
        elif ut == 2:
            if str(up) not in steps:
                reasons.append(f"unlock_type=2 step {up} not an authored step")
        else:
            reasons.append(f"unsupported unlock_type={ut}")
        if reasons:
            blocked.append({"uniq": uniq, "template": template, "reasons": reasons})
        else:
            supported.append(uniq)
    return {
        "template": template,
        "total": len(placements),
        "supported": supported,
        "blocked": blocked,
        "unlock_types": dict(sorted(unlock_types.items())),
    }


def check_collection(data: dict, errors: list[str]) -> dict:
    tasks = data["tasks.json"]
    actions = tasks.get("actions") or {}
    steps = tasks.get("steps") or {}
    task_rows = tasks.get("tasks") or {}
    ct_rows = data["gameplay.json"].get("p_collectiontable", {}).get("rows", {})
    drops = data["drops.json"]
    coll = data["collection.json"]
    items = data["items.json"]
    patrol_ids = {int(c["id"]) for c in (data["patrol_monsters.json"].get("clusters") or [])}

    normal, fail = set(), set()
    for st in steps.values():
        normal.update(st.get("actions") or [])
        if st.get("fail_action"):
            fail.add(str(st.get("fail_action")))
    orphans = set(actions) - normal - fail

    found27 = sorted(aid for aid, a in actions.items() if a.get("server_target_type") == 27)
    found51 = sorted(aid for aid, a in actions.items() if a.get("server_target_type") == 51)
    expected27 = sorted(list(TYPE27_FIXED_DROP) + list(TYPE27_EMPTY_P2) + list(TYPE27_WORLD_PLACEMENT))
    expected51 = sorted(TYPE51_ROWS)
    _require(errors, found27 == expected27,
             f"tasks.json: type27 actions {found27} != validated list {expected27}")
    _require(errors, found51 == expected51,
             f"tasks.json: type51 actions {found51} != validated list {expected51}")
    for aid in found27 + found51:
        a = actions[aid]
        _require(errors, aid in normal, f"{aid}: not a normal step action")
        _require(errors, aid not in fail and aid not in orphans, f"{aid}: fail/orphan action")
        _require(errors, a.get("necessary") is True, f"{aid}: unexpected necessary flag {a.get('necessary')!r}")
        _require(errors, a.get("target_type") == 0, f"{aid}: unexpected target_type {a.get('target_type')!r}")
        _require(errors, (a.get("server_param3") or "") == "", f"{aid}: unexpected server_param3")
        sid = a.get("step_id")
        st = steps.get(str(sid))
        if _require(errors, isinstance(st, dict), f"{aid}: step {sid} missing"):
            _require(errors, aid in (st.get("actions") or []), f"{aid}: not listed in its step")
            tid = str(st.get("task_id"))
            tk = task_rows.get(tid)
            if _require(errors, isinstance(tk, dict), f"{aid}: task {tid} missing"):
                _require(errors, str(sid) in (tk.get("steps") or []), f"{aid}: step {sid} not in task {tid}")

    # ---- classify type 27 ----
    classes = {"p1_p2_fixed_drop": [], "p2_empty": [], "p1_zero_world_placement": []}
    fixed_details, empty_details, placement_details = [], [], []

    for aid in found27:
        a = actions[aid]
        p1s = (a.get("server_param1") or "").strip()
        p2s = (a.get("server_param2") or "").strip()
        p1 = int(p1s) if p1s else 0
        _require(errors, p1s.isdigit(), f"{aid}: p1 not integer: {p1s!r}")
        step_id = a.get("step_id")
        st = steps.get(str(step_id)) or {}
        task_id = st.get("task_id")
        rec = {"action": aid, "task": task_id, "step": step_id, "p1": p1, "p2": p2s}

        if p2s and p1 != 0:
            classes["p1_p2_fixed_drop"].append(aid)
            p2 = int(p2s)
            ct_row = ct_rows.get(p2s) or {}
            _require(errors, bool(ct_row), f"{aid}: p2 template {p2s} missing from P_CollectionTable")
            hits = _fixed_drop_ids_for_template(ct_row, drops, p1)
            _require(errors, len(hits) == 1 and hits[0][1] >= 1,
                     f"{aid}: p1 {p1} is not a single authored fixed drop of template {p2s}: {hits}")
            _require(errors, str(p1) in items, f"{aid}: p1 item {p1} missing from items.json")
            _require(errors, ct_row.get("AutoDestroy") is True, f"{aid}: template {p2s} AutoDestroy is not true")
            exp = TYPE27_FIXED_DROP.get(aid)
            if _require(errors, exp is not None, f"{aid}: p1+p2 row not in validated disposition"):
                _require(errors, (task_id, int(step_id), p1, p2) ==
                         (exp["task"], exp["step"], exp["p1"], exp["p2"]),
                         f"{aid}: task/step/p1/p2 mismatch vs validated disposition")
                _require(errors, hits and hits[0][0] == exp["drop"],
                         f"{aid}: fixed drop {hits} != expected {exp['drop']}")
            if p2 == 3002:
                _require(errors, (ct_row.get("DropCoreCollectionID") == p1),
                         f"{aid}: template 3002 DropCoreCollectionID != p1 {p1}")
            pst = _static_placement_status(coll, drops, steps, patrol_ids, p2)
            rec.update({
                "drop": hits[0][0] if hits else None,
                "fixed_count": hits[0][1] if hits else None,
                "static_placements": pst["total"],
                "static_supported": len(pst["supported"]),
                "static_blocked": len(pst["blocked"]),
                "collection_type": ct_row.get("CollectionType"),
                "auto_destroy": ct_row.get("AutoDestroy"),
            })
            fixed_details.append(rec)
        elif not p2s and p1 != 0:
            classes["p2_empty"].append(aid)
            hits = []
            for tid, row in ct_rows.items():
                for did, cnt in _fixed_drop_ids_for_template(row, drops, p1):
                    if cnt >= 1:
                        hits.append((int(tid), did))
            _require(errors, len(hits) == 1,
                     f"{aid}: p1 {p1} maps to {len(hits)} collection templates, expected 1: {hits}")
            _require(errors, str(p1) in items, f"{aid}: p1 item {p1} missing from items.json")
            exp = TYPE27_EMPTY_P2.get(aid)
            if _require(errors, exp is not None, f"{aid}: p2-empty row not in validated disposition"):
                _require(errors, (task_id, int(step_id), p1) == (exp["task"], exp["step"], exp["p1"]),
                         f"{aid}: task/step/p1 mismatch vs validated disposition")
                if hits:
                    _require(errors, hits[0] == (exp["template"], exp["drop"]),
                             f"{aid}: fixed-drop template {hits[0]} != expected {(exp['template'], exp['drop'])}")
                pst = _static_placement_status(coll, drops, steps, patrol_ids, exp["template"])
                rec.update({
                    "template": hits[0][0] if hits else None,
                    "drop": hits[0][1] if hits else None,
                    "static_placements": pst["total"],
                })
                _require(errors, pst["total"] == 0,
                         f"{aid}: expected zero static placements for template {exp['template']}, got {pst['total']}")
            empty_details.append(rec)
        elif p1 == 0 and p2s:
            classes["p1_zero_world_placement"].append(aid)
            p2 = int(p2s)
            w = (coll.get("world") or {}).get(p2s)
            if _require(errors, isinstance(w, dict), f"{aid}: world placement {p2s} missing"):
                exp = TYPE27_WORLD_PLACEMENT.get(aid)
                if _require(errors, exp is not None, f"{aid}: p1=0 row not in validated disposition"):
                    _require(errors, (task_id, int(step_id), p2) == (exp["task"], exp["step"], exp["p2"]),
                             f"{aid}: task/step/p2 mismatch vs validated disposition")
                    _require(errors, w.get("template") == 202 and w.get("collect_type") == 1,
                             f"{aid}: placement {p2s} template/collect_type not 202/1: {w.get('template')}/{w.get('collect_type')}")
                    _require(errors, w.get("drops") == [9002],
                             f"{aid}: placement {p2s} drops {w.get('drops')} != [9002]")
                    _require(errors, w.get("block") == 100001002006,
                             f"{aid}: placement {p2s} block {w.get('block')} != 100001002006")
                    _require(errors, w.get("unlock_type") == 1 and w.get("unlock_param") == exp["unlock_param"],
                             f"{aid}: placement {p2s} unlock {w.get('unlock_type')}/{w.get('unlock_param')} "
                             f"!= 1/{exp['unlock_param']}")
                    _require(errors, int(w.get("unlock_param", 0)) in patrol_ids,
                             f"{aid}: placement unlock_param {w.get('unlock_param')} not an authored patrol cluster")
            pst = _static_placement_status(coll, drops, steps, patrol_ids, 202)
            _require(errors, not pst["blocked"],
                     f"{aid}: template 202 has blocked static placements: {pst['blocked'][:3]}")
            rec.update({
                "placement": p2,
                "template": w.get("template") if isinstance(w, dict) else None,
                "unlock_type": w.get("unlock_type") if isinstance(w, dict) else None,
                "unlock_param": w.get("unlock_param") if isinstance(w, dict) else None,
                "template_supported": len(pst["supported"]),
                "template_blocked": len(pst["blocked"]),
            })
            placement_details.append(rec)
        else:
            errors.append(f"{aid}: unexpected type27 parameter class p1={p1s!r} p2={p2s!r}")

    # template 202's six placement uniques specifically must be the supported ones.
    st202 = _static_placement_status(coll, drops, steps, patrol_ids, 202)
    for uid in (111661, 111662, 111663, 111664, 111665, 111666):
        _require(errors, uid in st202["supported"],
                 f"61039900 placement {uid} is not a currently supported static placement")

    # ---- classify type 51 ----
    type51_details = []
    for aid in found51:
        a = actions[aid]
        p1s = (a.get("server_param1") or "").strip()
        p2s = (a.get("server_param2") or "").strip()
        step_id = a.get("step_id")
        st = steps.get(str(step_id)) or {}
        task_id = st.get("task_id")
        exp = TYPE51_ROWS.get(aid)
        rec = {"action": aid, "task": task_id, "step": step_id, "p1": int(p1s) if p1s.isdigit() else None,
               "p2": p2s}
        if _require(errors, exp is not None, f"{aid}: type51 row not in validated disposition"):
            _require(errors, (task_id, int(step_id), int(p1s)) == (exp["task"], exp["step"], exp["p1"]),
                     f"{aid}: task/step/p1 mismatch vs validated disposition ({task_id},{step_id},{p1s})")
            _require(errors, p2s == "", f"{aid}: type51 p2 expected empty, got {p2s!r}")
            p1 = exp["p1"]
            ct_row = ct_rows.get(str(p1)) or {}
            _require(errors, bool(ct_row), f"{aid}: p1 template {p1} missing from P_CollectionTable")
            _require(errors, ct_row.get("WantedPosterUsed") is True,
                     f"{aid}: template {p1} WantedPosterUsed not true")
            _require(errors, ct_row.get("AutoDestroy") is True, f"{aid}: template {p1} AutoDestroy not true")
            _require(errors, ct_row.get("DropID") == [WANTED_POSTER_DROP],
                     f"{aid}: template {p1} DropID {ct_row.get('DropID')} != [{WANTED_POSTER_DROP}]")
            fixed = (drops.get(str(WANTED_POSTER_DROP)) or {}).get("fixed")
            _require(errors, fixed == WANTED_POSTER_FIXED,
                     f"{aid}: drops[{WANTED_POSTER_DROP}].fixed {fixed} != {WANTED_POSTER_FIXED}")
            pst = _static_placement_status(coll, drops, steps, patrol_ids, p1)
            _require(errors, pst["total"] == EXPECTED_PLACEMENT_COUNTS[p1],
                     f"{aid}: template {p1} placement count {pst['total']} != {EXPECTED_PLACEMENT_COUNTS[p1]}")
            _require(errors, not pst["blocked"],
                     f"{aid}: template {p1} has blocked static placements: {pst['blocked'][:3]}")
            _require(errors, set(pst["unlock_types"]) == {0},
                     f"{aid}: template {p1} unlock types {pst['unlock_types']} != always-unlocked")
            rec.update({
                "template": p1,
                "wanted_poster_used": ct_row.get("WantedPosterUsed"),
                "static_placements": pst["total"],
                "static_supported": len(pst["supported"]),
                "static_blocked": len(pst["blocked"]),
                "unlock_types": pst["unlock_types"],
            })
        type51_details.append(rec)

    # ---- all referenced collection templates / static placement support ----
    placement_summary = {}
    for tpl in RELATED_TEMPLATES:
        pst = _static_placement_status(coll, drops, steps, patrol_ids, tpl)
        _require(errors, pst["total"] == EXPECTED_PLACEMENT_COUNTS[tpl],
                 f"template {tpl}: placement count {pst['total']} != {EXPECTED_PLACEMENT_COUNTS[tpl]}")
        _require(errors, not pst["blocked"],
                 f"template {tpl}: {len(pst['blocked'])} static placement(s) blocked by data/unlock: {pst['blocked'][:3]}")
        placement_summary[str(tpl)] = {
            "total": pst["total"],
            "supported": len(pst["supported"]),
            "blocked": pst["blocked"],
            "unlock_types": pst["unlock_types"],
        }

    # Disposition of the blocked rows: which are blocked by something other
    # than the missing task-source spawn producer?
    static_placements_by_other_reason = {
        "4100400700": {
            "supported_static_template": "3002",
            "supported_static_placements": placement_summary["3002"]["supported"],
            "blocker": "type27 wait predicate not implemented/proven for a supported static placement "
                       "(static-source discrimination unproven; server has no type27 arm)",
        },
        "610399000100..610399000105": {
            "supported_static_template": "202",
            "supported_static_placement_ids": [111661, 111662, 111663, 111664, 111665, 111666],
            "blocker": "type27 p1=0 world-placement predicate unproven (per-uniq mapping / one-or-all / "
                       "unlock gating); placements and patrol-cluster unlock params are authored/supported",
        },
        "8030500200": {
            "supported_static_template": "20002",
            "supported_static_placements": placement_summary["20002"]["supported"],
            "blocker": "type51 wanted-poster completion predicate unproven; WantedPosterUsed is only a client UI filter",
        },
        "8070103100,8070700500": {
            "supported_static_template": "20003",
            "supported_static_placements": placement_summary["20003"]["supported"],
            "blocker": "type51 wanted-poster completion predicate unproven; WantedPosterUsed is only a client UI filter",
        },
    }
    spawn_only_rows = {
        "3112201600": "template 40057 has 0 static world placements; only a task-source spawn can create the target",
        "8020500100": "template 40076 has 0 static world placements; only a task-source spawn can create the target",
        "4100400700": "template 3002 has 148 supported static placements, but the captured completion used the task-source "
                      "spawn (from_type=4); spawn producer + from_id 4100401 derivation still missing",
    }

    return {
        "type27_actions": found27,
        "type51_actions": found51,
        "type27_classes": classes,
        "type51_details": type51_details,
        "type27_fixed_drop_details": fixed_details,
        "type27_p2_empty_details": empty_details,
        "type27_world_placement_details": placement_details,
        "placement_summary": placement_summary,
        "static_placements_blocked_by_other_reason": static_placements_by_other_reason,
        "blocked_on_task_spawn": spawn_only_rows,
        "evidence_disposition": {
            "4100400700": "one official capture; post-commit collection event; spawn producer missing",
            "3112201600/8020500100": "same authored fixed-drop relation, no spawn capture",
            "90360200/90360201/90370100/90390200": "p2 empty; predicate unknown; templates 40007..40010 have 0 placements",
            "610399000100..610399000105": "p1=0 static placement ids; predicate unknown (do not implement)",
            "8030500200/8070103100/8070700500": "type51 WantedPosterUsed UI filter only; predicate unknown",
        },
    }


def build_report(data_dir: Path = DEFAULT_DATA) -> tuple[dict, list[str]]:
    errors: list[str] = []
    data_dir = Path(data_dir)
    names = (
        "battle_attributes.json",
        "gameplay.json",
        "progression.json",
        "collection.json",
        "drops.json",
        "tasks.json",
        "items.json",
        "patrol_monsters.json",
        "battle_data.json",
    )
    data: dict = {"_data_dir": data_dir}
    for name in names:
        p = data_dir / name
        if not p.is_file():
            errors.append(f"missing input: {p}")
            continue
        try:
            data[name] = load_json(p)
        except Exception as exc:
            errors.append(f"{name}: parse error: {exc}")
    if errors:
        return {}, errors

    report = {
        "encounters": check_encounters(data, errors),
        "collection": check_collection(data, errors),
    }
    report["ok"] = not errors
    return report, errors


def format_text(report: dict, errors: list[str]) -> str:
    lines: list[str] = []
    if not report:
        lines.append("NO REPORT")
        for e in errors:
            lines.append(f"ERROR: {e}")
        return "\n".join(lines)

    enc = report["encounters"]
    lines.append("ENCOUNTER COVERAGE (authored battle_attributes vs sanitized encounter facts)")
    lines.append(
        f"  installed_rows={enc['installed_rows']} unique={enc['installed_unique']} "
        f"validated_set_match={enc['installed_matches_validated_set']} "
        f"promoted12_present={len(enc['promoted_rows_present']) == 12} "
        f"missing_absent={len(enc['missing_rows_absent']) == 5} backups_checked={enc['backups_checked']}"
    )
    for e in enc["named_encounters"]:
        lines.append(
            f"  - {e['id']} {e['label']}: anchor_ok={e['anchor_ok']} required={e['required_attrs']} "
            f"missing={e['missing_attrs']} status={e['status']}"
        )
    lines.append(f"  requested_union={enc['requested_union']}")
    lines.append(f"  missing_enumeration={enc['missing_enumeration']} (requested - installed)")
    lines.append(
        f"  positive_control play={enc['positive_control']['play_id']} "
        f"attrs={enc['positive_control']['attr_ids']} missing={enc['positive_control']['missing']}"
    )
    inv = enc["candidate_inventory_only"]
    lines.append(
        "  candidate_inventory_only="
        + ", ".join(f"{k}(stage_touches={v['documented_stage_touches']},installed={v['installed']})"
                    for k, v in inv.items())
    )
    lines.append(
        "  cross_namespace_collisions="
        + ", ".join(f"{k}:{v or 'none'}" for k, v in enc["cross_namespace_collisions"].items())
    )

    col = report["collection"]
    lines.append("COLLECTION COVERAGE (tasks.json + collection.json; docs/WORLD-PREDICATE-EVIDENCE.md disposition)")
    lines.append(f"  type27_actions={len(col['type27_actions'])} type51_actions={len(col['type51_actions'])}")
    c = col["type27_classes"]
    lines.append(
        f"  type27_p1_p2_fixed_drop={len(c['p1_p2_fixed_drop'])} {c['p1_p2_fixed_drop']}"
    )
    lines.append(
        f"  type27_p2_empty={len(c['p2_empty'])} {c['p2_empty']}"
    )
    p1_zero_line = (
        f"  type27_p1_zero_world_placement={len(c['p1_zero_world_placement'])} "
        f"{c['p1_zero_world_placement'][0]}..{c['p1_zero_world_placement'][-1]}"
        if c["p1_zero_world_placement"]
        else "  type27_p1_zero_world_placement=0"
    )
    lines.append(p1_zero_line)
    for d in col["type27_fixed_drop_details"]:
        lines.append(
            f"    {d['action']} task={d['task']} step={d['step']} p1={d['p1']} p2={d['p2']} "
            f"fixed_drop={d['drop']} count={d['fixed_count']} static_placements={d['static_placements']} "
            f"supported={d['static_supported']}"
        )
    for d in col["type27_p2_empty_details"]:
        lines.append(
            f"    {d['action']} task={d['task']} step={d['step']} p1={d['p1']} "
            f"template={d['template']} drop={d['drop']} static_placements={d['static_placements']}"
        )
    for d in col["type27_world_placement_details"]:
        lines.append(
            f"    {d['action']} task={d['task']} placement={d['placement']} template={d['template']} "
            f"unlock={d['unlock_type']}/{d['unlock_param']} template_supported={d['template_supported']}"
        )
    lines.append(f"  type51_actions={len(col['type51_details'])}")
    for d in col["type51_details"]:
        lines.append(
            f"    {d['action']} task={d['task']} step={d['step']} p1={d['p1']} "
            f"wanted_poster={d.get('wanted_poster_used')} static_placements={d.get('static_placements')} "
            f"supported={d.get('static_supported')} unlock_types={d.get('unlock_types')}"
        )

    lines.append("STATIC PLACEMENTS (referenced templates)")
    lines.append("  supported = authored template/drop/unlock data resolves for the current static-collection/unlock paths (data check, not live runtime test)")
    for tpl, s in col["placement_summary"].items():
        note = " (no static placement)" if s["total"] == 0 else ""
        lines.append(
            f"  template {tpl}: placements={s['total']} supported={s['supported']} "
            f"blocked={len(s['blocked'])} unlock_types={s['unlock_types']}{note}"
        )
    lines.append("  currently-supported static placement blocked by a different reason than task spawn:")
    for key, v in col["static_placements_blocked_by_other_reason"].items():
        extra = (f" placements={v['supported_static_placements']}"
                 if "supported_static_placements" in v else
                 f" ids={v['supported_static_placement_ids']}" if "supported_static_placement_ids" in v else "")
        lines.append(f"    - {key}: template={v['supported_static_template']}{extra}; {v['blocker']}")
    lines.append("  blocked on missing task-source spawn producer:")
    for key, v in col["blocked_on_task_spawn"].items():
        lines.append(f"    - {key}: {v}")
    lines.append("EVIDENCE BOUNDARY")
    lines.append("  read: data/{battle_attributes.json(+bak*),gameplay.json,progression.json,collection.json,"
                 "drops.json,tasks.json,items.json,patrol_monsters.json,battle_data.json}")
    lines.append("  sanitized facts: docs/WORLD-PREDICATE-EVIDENCE.md, ASTRA-DUNGEON-DATA-EXTRACTION-AUDIT.md, "
                 "DEEPSEEK-DUNGEON-ENCOUNTER-ARCHITECTURE-AUDIT.md, QUEST-EVIDENCE-BLOCKER-REPORT.md, "
                 "ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md")
    lines.append("  not used: raw captures, decryption/codec/keys, protected extraction, network, credentials, writes")
    if errors:
        lines.append(f"FAIL: {len(errors)} coverage invariant error(s)")
        for e in errors:
            lines.append(f"  - {e}")
    else:
        lines.append(
            "PASS: encounter/collection coverage matches validated disposition "
            "(41 installed / 5 missing rows across 3 named encounters; "
            "13 type27 + 3 type51 rows classified; referenced static placements supported)"
        )
    return "\n".join(lines)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Authored encounter/collection coverage check (read-only).")
    ap.add_argument("--data-dir", default=str(DEFAULT_DATA), help="directory containing the plaintext datasets")
    ap.add_argument("--json", action="store_true", help="emit the structured report as JSON")
    args = ap.parse_args(argv)

    report, errors = build_report(Path(args.data_dir))
    if args.json:
        payload = {"report": report, "errors": errors}
        print(json.dumps(payload, indent=2, sort_keys=True))
    else:
        print(format_text(report, errors))
    return 0 if not errors else 1


if __name__ == "__main__":
    sys.exit(main())

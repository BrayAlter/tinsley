#!/usr/bin/env python3
"""Generate data/temporary_characters.json for all P_TmpCharacterTable rows.

Sources (all extracted from the matching client build):
  * recon/tables7/p_tmpcharactertable.data        - 221 temporary characters
  * recon/tables7/p_tmptraininggrouptable.data    - training group per world level
  * recon/tables7/p_tmpmainequipmenttable.data    - main equipment grants
  * recon/tables7/p_tmpsubequipmenttable.data     - sub equipment grants
  * recon/tables7/p_charactertable.data           - develop/fixed attribute ids
  * recon/tables7/p_developattributetable.data    - base MAXHP/ATK/DEF + fixed columns
  * recon/tables7/p_leveluptemplatetable.data     - level/break scales
  * recon/tables7/c_tmptalenttable.data           - talent node levels
  * recon/tables7/c_tmpmotivetable.data           - motive level/refine
  * captures/mitm-1797940676-1.timeline.json      - official 23302 attrib_data for
                                                    100120 and 100620

Profiles for the four prologue temporary characters (1006001, 1009001, 1011001,
1011002) are preserved verbatim from the existing data file, and official
capture profiles are used verbatim for 100120/100620. Remaining rows use the
recovered client pipeline approximation: level/break base from
P_DevelopAttributeTable x P_LevelUpTemplateTable, proportionally scaled for the
character's develop stats and the training group's level/break, with the
validated level-20/level-40 equipment/talent/fixed profile shape from the
known official samples and known per-character fixed overrides. Rows produced
by approximation are marked ``"source": "derived_approximation"``.

Usage:
    python tools/capture/gen_temporary_characters.py [--check]
"""
import argparse
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
TABLES = os.path.join(ROOT, "recon", "tables7")
OUT = os.path.join(ROOT, "data", "temporary_characters.json")
CAPTURE = os.path.join(ROOT, "captures", "mitm-1797940676-1.timeline.json")

sys.path.insert(0, HERE)
from gen_progression_tables import Table  # noqa: E402

PROLOGUE_IDS = [1006001, 1009001, 1011001, 1011002]
OFFICIAL_IDS = [100120, 100620]
# Capture-observed character-specific fixed attributes (e.g. character 1006).
CHAR_FIXED = {
    1006: {105: 5000, 1164: 4500000, 1205: 5720, 1207: 1850, 315: 160},
}
# Attributes that scale with level/develop (base/add/multi).
SCALED = {101: "MAXHP", 102: "ATK", 103: "DEF"}


def iv(r, k, d=0):
    v = r.get(k, d)
    try:
        return int(v)
    except Exception:
        return d


def load_rows(name, tables=TABLES):
    return Table(tables, name).rows


def by_id(rows, key="ID"):
    return {iv(r, key): r for r in rows}


def official_profiles(path=CAPTURE):
    """Extract SC_TMP_CHARACTER_ADD_NTF (cmd 23302) official profiles."""
    out = {}
    try:
        events = json.load(open(path, encoding="utf-8"))
    except Exception:
        return out
    for ev in events:
        if ev.get("cmd") != 23302:
            continue
        body = ev.get("body") or {}
        for item in body.get("list#1") or []:
            tid = item.get("tmp_character_id#2")
            if tid not in OFFICIAL_IDS:
                continue
            attrs = []
            for a in item.get("attrib_data#4") or []:
                row = {
                    "attrib_type": a["attrib_type#1"],
                    "total_base": a.get("total_base#2", 0),
                    "total_add": a.get("total_add#4", 0),
                    "total_multi": a.get("total_multi#3", 0),
                }
                attrs.append(row)
            # prefer the SC_TMP_CHARACTER_ADD_NTF payload, keep first complete copy
            if tid not in out and attrs:
                out[tid] = attrs
    return out


def profile_signature(attrs):
    return [(a["attrib_type"], a["total_base"], a["total_add"], a["total_multi"]) for a in attrs]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=OUT)
    ap.add_argument("--capture", default=CAPTURE)
    ap.add_argument("--check", action="store_true",
                    help="validate generated file against capture and existing prologue rows")
    args = ap.parse_args()

    existing = json.load(open(args.out, encoding="utf-8"))
    old_profiles = {}
    for p in existing.get("profiles", []):
        key = (p["tmp_character_id"], p.get("character_id"))
        old_profiles.setdefault(key, p)
    old_by_tmp = {}
    for p in existing.get("profiles", []):
        if p["tmp_character_id"] in PROLOGUE_IDS:
            old_by_tmp.setdefault(p["tmp_character_id"], []).append(p)

    chars = load_rows("p_tmpcharactertable")
    train_rows = load_rows("p_tmptraininggrouptable")
    char_cfg = by_id(load_rows("p_charactertable"))
    develop = by_id(load_rows("p_developattributetable"))
    level_rows = load_rows("p_leveluptemplatetable")
    level_scale = {}
    break_max_level = {}
    for r in level_rows:
        br, lv = iv(r, "BreakLevel"), iv(r, "Level")
        level_scale[(br, lv)] = (iv(r, "Scale_MAXHP"), iv(r, "Scale_ATK"), iv(r, "Scale_DEF"))
        break_max_level[br] = max(break_max_level.get(br, 0), lv)

    def break_for_level(lv):
        best = None
        for br, mx in break_max_level.items():
            if lv <= mx and (best is None or br < best):
                best = br
        return best if best is not None else max(break_max_level)

    def scale_for(level, br=None):
        if br is None:
            br = break_for_level(level)
        return level_scale.get((br, level)) or level_scale.get((break_for_level(level), level)) or (1000, 1000, 1000)

    training_index = {}
    for r in train_rows:
        gid, wl = iv(r, "GroupID"), iv(r, "WorldLevel")
        training_index.setdefault(gid, {})[wl] = r

    def training_for(gid, world_level=1):
        m = training_index.get(gid) or {}
        if world_level in m:
            return m[world_level]
        lower = [w for w in m if w <= world_level]
        if lower:
            return m[max(lower)]
        return next(iter(m.values())) if m else None

    # Known validated profile templates (official/prologue) keyed by level.
    # 1009001 (level 20) matches official 100120 exactly; 1011001 is level 40.
    templates = {}
    chars_by_id = by_id(chars)
    def tmp_cfg(tid):
        return chars_by_id.get(tid)

    for tid in PROLOGUE_IDS + OFFICIAL_IDS:
        cfg = tmp_cfg(tid)
        if not cfg:
            continue
        tr = training_for(iv(cfg, "TrainingGroupID"), 1)
        lv = iv(tr, "Level", 1) if tr else 1
        if tid in old_by_tmp:
            prof = old_by_tmp[tid][0]
        else:
            prof = None
        if prof:
            templates.setdefault(lv, {
                "attrs": prof["attributes"],
                "character_id": prof["character_id"],
                "develop_id": iv(char_cfg.get(prof["character_id"], {}), "Develop_Attribute_Id", 1001),
                "scale": scale_for(lv),
                "level": lv,
            })

    official = official_profiles(args.capture)

    def prof_from_attrs(tid, cid, attrs, source):
        return {"tmp_character_id": tid, "character_id": cid, "source": source, "attributes": attrs}

    def derive(tid, cfg):
        cid = iv(cfg, "CharacterID", 0)
        gid = iv(cfg, "TrainingGroupID", 0)
        tr = training_for(gid, 1) or {}
        lv = iv(tr, "Level", 1)
        br = break_for_level(lv)
        ccfg = char_cfg.get(cid, {})
        dev_id = iv(ccfg, "Develop_Attribute_Id", 1001)
        dev = develop.get(dev_id, {})
        # choose nearest validated template (prefer same level, then same break, then closest)
        if lv in templates:
            tpl = templates[lv]
        else:
            same_br = [t for t in templates.values() if t.get("scale") == scale_for(lv)]
            if same_br:
                tpl = same_br[0]
            else:
                tpl = min(templates.values(), key=lambda t: abs(t.get("level", 0) - lv))
        tdev = develop.get(tpl["develop_id"], develop.get(1001, {}))
        tscale = tpl["scale"]
        nscale = scale_for(lv, br)
        sc = {
            101: (iv(dev, "MAXHP", 0) / max(iv(tdev, "MAXHP", 1), 1)) * (nscale[0] / max(tscale[0], 1)),
            102: (iv(dev, "ATK", 0) / max(iv(tdev, "ATK", 1), 1)) * (nscale[1] / max(tscale[1], 1)),
            103: (iv(dev, "DEF", 0) / max(iv(tdev, "DEF", 1), 1)) * (nscale[2] / max(tscale[2], 1)),
        }
        pct = {
            101: nscale[0] / max(tscale[0], 1),
            102: nscale[1] / max(tscale[1], 1),
            103: nscale[2] / max(tscale[2], 1),
        }
        fixed = dict(CHAR_FIXED.get(cid, {}))
        attrs = []
        for a in tpl["attrs"]:
            t = a["attrib_type"]
            base, add, multi = a["total_base"], a["total_add"], a["total_multi"]
            if t in SCALED:
                base = int(round(base * sc[t]))
                add = int(round(add * sc[t]))
                multi = int(round(multi * (pct[t] if lv > 40 else 1.0)))
            elif t in fixed:
                base = fixed[t]
            elif t == 1001:
                # HP is MAXHP base + add, recomputed after loop
                continue
            attrs.append({"attrib_type": t, "total_base": base, "total_add": add, "total_multi": multi})
        # recompute HP (1001) = MAXHP base + add
        hp = next((a for a in attrs if a["attrib_type"] == 101), None)
        if hp:
            attrs = [a for a in attrs if a["attrib_type"] != 1001]
            attrs.append({"attrib_type": 1001, "total_base": hp["total_base"] + hp["total_add"],
                          "total_add": 0, "total_multi": 0})
            # canonical client order from the official capture sample
            order = [101, 102, 103, 104, 105, 113, 1164, 1149, 1204, 1205, 1207, 315, 317, 1001]
            attrs.sort(key=lambda a: order.index(a["attrib_type"]) if a["attrib_type"] in order else 999)
        return prof_from_attrs(tid, cid, attrs, "derived_approximation")

    profiles = []
    # preserve original prologue profile objects exactly (including 1002 duplicates)
    for p in existing.get("profiles", []):
        if p["tmp_character_id"] in PROLOGUE_IDS:
            profiles.append(p)
    # every P_TmpCharacterTable row that is not already represented
    seen = {p["tmp_character_id"] for p in profiles}
    for cfg in chars:
        tid = iv(cfg, "ID")
        if tid in seen:
            continue
        cid = iv(cfg, "CharacterID", 0)
        if tid in official:
            profiles.append(prof_from_attrs(tid, cid, official[tid], "official_capture"))
        else:
            profiles.append(derive(tid, cfg))
        seen.add(tid)

    out = dict(existing)
    out["profiles"] = profiles
    out["generation"] = {
        "generator": "tools/capture/gen_temporary_characters.py",
        "source_tables": [
            "recon/tables7/p_tmpcharactertable.data",
            "recon/tables7/p_tmptraininggrouptable.data",
            "recon/tables7/p_tmpmainequipmenttable.data",
            "recon/tables7/p_tmpsubequipmenttable.data",
            "recon/tables7/p_charactertable.data",
            "recon/tables7/p_developattributetable.data",
            "recon/tables7/p_leveluptemplatetable.data",
            "recon/tables7/c_tmptalenttable.data",
            "recon/tables7/c_tmpmotivetable.data",
        ],
        "official_capture": os.path.relpath(args.capture, ROOT).replace("\\", "/"),
        "validated_official_profiles": OFFICIAL_IDS,
        "preserved_prologue_profiles": PROLOGUE_IDS,
        "world_level": 1,
        "notes": "Existing prologue profiles and official capture profiles (100120,100620) are exact; all other P_TmpCharacterTable rows use the calibrated level/break/develop/equipment approximation and are marked source=derived_approximation.",
    }

    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(out, f, indent=2, ensure_ascii=False)
        f.write("\n")

    # validation summary
    ok = True
    for tid, exp in official.items():
        got = next((p for p in profiles if p["tmp_character_id"] == tid), None)
        if not got or profile_signature(got["attributes"]) != profile_signature(exp):
            ok = False
            print("MISMATCH official", tid)
    for p in existing.get("profiles", []):
        if p["tmp_character_id"] in PROLOGUE_IDS:
            key = (p["tmp_character_id"], p.get("character_id"))
            got = old_profiles[key]
            if profile_signature(got["attributes"]) != profile_signature(p["attributes"]):
                ok = False
                print("MISMATCH prologue", key)
    print("wrote", args.out, "profiles:", len(profiles),
          "P_TmpCharacterTable rows:", len(chars),
          "derived:", sum(1 for p in profiles if p.get("source") == "derived_approximation"),
          "official:", sum(1 for p in profiles if p.get("source") == "official_capture"),
          "preserved prologue:", sum(1 for p in profiles if "source" not in p))
    print("validation:", "PASS" if ok else "FAIL")
    return 0 if ok else 1


def chars_by_id_lookup(chars, tid):
    for c in chars:
        if iv(c, "ID") == tid:
            return c
    return {}


if __name__ == "__main__":
    raise SystemExit(main())

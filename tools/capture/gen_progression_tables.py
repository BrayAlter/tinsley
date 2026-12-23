#!/usr/bin/env python3
"""Build data/progression.json for the Progression and Economy slice.

Reads the client's binary Client/TableData tables from TINSLEY_TABLES_DIR
(or PS_TABLE_DIR) and writes a normalized JSON file. The tables are game data
and stay out of git; this generator is the repeatable pipeline.

Usage:
    set TINSLEY_TABLES_DIR=C:/path/to/extracted/tables
    python tools/capture/gen_progression_tables.py [--out data/progression.json]
"""
import argparse
import json
import os
import re
import struct
import sys


def vi(b, i):
    r = 0
    s = 0
    while i < len(b):
        c = b[i]
        i += 1
        r |= (c & 127) << s
        if not c & 128:
            return r, i
        s += 7
        if s > 70:
            return None, i
    return None, i


def parse_raw(b):
    out = []
    i = 0
    while i < len(b):
        t, i = vi(b, i)
        if t is None:
            break
        f, w = t >> 3, t & 7
        if w == 0:
            v, i = vi(b, i)
            out.append((f, 0, v))
        elif w == 2:
            n, i = vi(b, i)
            out.append((f, 2, b[i:i + n]))
            i += n
        elif w == 1:
            out.append((f, 1, b[i:i + 8]))
            i += 8
        elif w == 5:
            out.append((f, 5, b[i:i + 4]))
            i += 4
        else:
            break
    return out


SCALARS = {
    "uint32": "varint", "int32": "varint", "uint64": "varint", "int64": "varint",
    "bool": "varint", "sint32": "varint", "sint64": "varint",
    "float": "fixed32", "double": "fixed64", "fixed32": "fixed32", "fixed64": "fixed64",
}


def parse_schema(text):
    msgs = {}
    enums = {}
    clean = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    for m in re.finditer(r"message\s+(\w+)\s*\{([^{}]*)\}", clean):
        name, body = m.group(1), m.group(2)
        fields = {}
        for fm in re.finditer(
            r"(repeated\s+)?(optional\s+)?([\w\.]+)\s+(\w+)\s*=\s*(\d+)\s*;", body
        ):
            rep, _opt, typ, fname, num = fm.groups()
            fields[int(num)] = (fname, typ, bool(rep))
        msgs[name] = fields
    for m in re.finditer(r"enum\s+(\w+)\s*\{([^{}]*)\}", clean):
        name, body = m.group(1), m.group(2)
        vals = {}
        for em in re.finditer(r"(\w+)\s*=\s*(-?\d+)\s*;", body):
            vals[int(em.group(2))] = em.group(1)
        enums[name] = vals
    return msgs, enums


def decode_msg(b, fields, msgs, enums):
    out = {}
    for f, w, v in parse_raw(b):
        if f not in fields:
            continue
        fname, typ, rep = fields[f]
        if typ in SCALARS:
            val = v if isinstance(v, int) else int.from_bytes(v, "little")
            if typ == "bool":
                val = bool(val)
        elif typ in msgs:
            val = decode_msg(v, msgs[typ], msgs, enums) if isinstance(v, bytes) else v
        elif typ == "bytes":
            if isinstance(v, bytes):
                try:
                    s = v.decode("utf-8")
                    val = s if s.isprintable() else v.hex()
                except Exception:
                    val = v.hex()
            else:
                val = v
        elif typ in enums:
            val = enums[typ].get(v, v) if isinstance(v, int) else v
        else:
            val = v if isinstance(v, int) else (v.hex() if isinstance(v, bytes) else v)
        if rep:
            out.setdefault(fname, []).append(val)
        else:
            out[fname] = val
    return out


class Table:
    def __init__(self, tdir, name):
        raw = open(os.path.join(tdir, name + ".data"), "rb").read()
        top = parse_raw(raw)
        sc = [v for f, _w, v in top if f == 1][0].decode("utf-8", "replace")
        self.msgs, self.enums = parse_schema(sc)
        arr = [v for f, _w, v in top if f == 2][-1]
        main = [k for k in self.msgs if not k.endswith("_ARRAY")][0]
        self.fields = self.msgs[main]
        self.rows = []
        for _f, _w, v in parse_raw(arr):
            if isinstance(v, bytes):
                self.rows.append(decode_msg(v, self.fields, self.msgs, self.enums))

    def by_id(self):
        return {int(r.get("ID", r.get("id", 0))): r for r in self.rows}


def int_val(v, default=0):
    try:
        if isinstance(v, bool):
            return int(v)
        if isinstance(v, (int, float)):
            return int(v)
        return int(str(v).strip())
    except Exception:
        return default


def int_list(v):
    if isinstance(v, list):
        return [int_val(x) for x in v]
    return []


def norm_buff_effect(row):
    return {
        "type_id": int_val(row.get("TypeID")),
        "satiety": int_val(row.get("Satiety")),
        "buff_list": int_list(row.get("BuffList")),
    }


def load_attr_enum(path):
    """Parse DataEnumTypeConfig.Attr_Enum from the extracted client Lua."""
    out = {}
    try:
        text = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return out
    m = re.search(r"DataEnumTypeConfig\.Attr_Enum\s*=\s*\{(.*?)\}", text, re.S)
    if not m:
        return out
    for em in re.finditer(r"(\w+)\s*=\s*(\d+)", m.group(1)):
        out[em.group(1)] = int(em.group(2))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables", default=os.environ.get("TINSLEY_TABLES_DIR") or os.environ.get("PS_TABLE_DIR") or ".")
    ap.add_argument("--out", default=os.path.join(os.path.dirname(__file__), "..", "..", "data", "progression.json"))
    ap.add_argument("--attr-enum", default=os.path.join(os.path.dirname(__file__), "..", "..", "recon", "scripts_src", "DataEnumTypeConfig.lua"))
    ap.add_argument("--allow-missing", action="store_true")
    a = ap.parse_args()
    tdir = a.tables
    required = [
        "p_itemtable", "p_moneytable", "p_characterconstconfig", "p_charactertable",
        "p_developattributetable", "p_levelupcosttable", "p_leveluptemplatetable",
        "p_breaklimittable", "p_breaktemplatetable", "p_teamleveltable", "p_worldleveltable",
        "p_motivetable", "p_motivelevelcosttable", "p_motiveleveltemplatetable",
        "p_motivebreaklimittable", "p_motivebreaktemplatetable", "p_motiverefinetemplatetable",
        "p_motiveconstconfig", "p_mainequipmenttable", "p_subequipmenttable",
        "p_subequipmentattrgrouptable", "p_subequipmentattrscaletable",
        "p_mainequipmentrefinetable", "p_equipmentconstconfig",
        "p_shoptable", "p_shopgoodstable", "p_shopgoodspreconditiontable",
        "p_itemeffecttable", "p_outsidebufftable",
        "p_taskaccepttable", "p_taskacceptcond",
        "p_repeatabledungeonstable", "p_dungeonstypetable",
    ]
    missing = [n for n in required if not os.path.exists(os.path.join(tdir, n + ".data"))]
    if missing:
        print("missing tables:", ", ".join(missing), file=sys.stderr)
        if not a.allow_missing:
            return 2
    T = {n: Table(tdir, n).by_id() for n in required if os.path.exists(os.path.join(tdir, n + ".data"))}

    def rows(n):
        return T.get(n, {}).values()

    items = {}
    for iid, r in T.get("p_itemtable", {}).items():
        items[str(iid)] = {
            "id": iid,
            "show_type": int_val(r.get("ShowType")),
            "use_type": int_val(r.get("UseType")),
            "param": int_list(r.get("Param")),
            "auto_use": bool(int_val(r.get("AutoUse"))),
            "rare": int_val(r.get("Rare")),
            "hold_limit": int_val(r.get("HoldLimit")),
            "use_limit": int_val(r.get("UseLimit")),
            "time_limit_type": int_val(r.get("TimeLimitType")),
            "expire_cd": int_val(r.get("ExpireCDSecond")),
        }

    money = {}
    for r in rows("p_moneytable"):
        money[str(int_val(r.get("MoneyType")))] = {
            "money_type": int_val(r.get("MoneyType")),
            "item_id": int_val(r.get("ItemID")),
            "premium": int_val(r.get("PremiumCurrency")),
        }

    def config_rows(n):
        out = {}
        for r in rows(n):
            k = r.get("Key")
            if isinstance(k, bytes):
                k = k.decode("utf-8", "replace")
            if k:
                out[str(k)] = r.get("Value")
        return out

    characters = {}
    for cid, r in T.get("p_charactertable", {}).items():
        characters[str(cid)] = {
            "id": cid,
            "rare_type": int_val(r.get("Rare_Type")),
            "identity": int_val(r.get("Identity_Type")),
            "develop_id": int_val(r.get("Develop_Attribute_Id")),
            "break_template": int_val(r.get("Break_Up_TemplateID")),
            "awaken_item": int_val(r.get("Awaken_Item_Id")),
            "gender": int_val(r.get("Gender_Type")),
            "default_skin": int_val(r.get("DefaultSkinID")),
        }

    develop = {}
    for did, r in T.get("p_developattributetable", {}).items():
        develop[str(did)] = {k: int_val(v) for k, v in r.items() if k != "ID"}

    level_cost = {}
    for r in rows("p_levelupcosttable"):
        rare = int_val(r.get("Rare"))
        lv = int_val(r.get("Level"))
        level_cost.setdefault(str(rare), {})[str(lv)] = {
            "max_exp": int_val(r.get("MaxExp")), "money": int_val(r.get("Money")),
        }
    level_template = {}
    for r in rows("p_leveluptemplatetable"):
        br = int_val(r.get("BreakLevel"))
        lv = int_val(r.get("Level"))
        level_template.setdefault(str(br), {})[str(lv)] = {
            "MAXHP": int_val(r.get("Scale_MAXHP")),
            "ATK": int_val(r.get("Scale_ATK")),
            "DEF": int_val(r.get("Scale_DEF")),
        }
    break_limit = {}
    for r in rows("p_breaklimittable"):
        break_limit[str(int_val(r.get("BreakLevel")))] = int_val(r.get("NeedWorldLevel"))
    break_template = {}
    for r in rows("p_breaktemplatetable"):
        tmpl = int_val(r.get("Template_Id"))
        br = int_val(r.get("BreakLevel"))
        ids = int_list(r.get("CostItemID"))
        cnts = int_list(r.get("CostItemCount"))
        aids = int_list(r.get("AwardItemID"))
        acnts = int_list(r.get("AwardItemCount"))
        break_template.setdefault(str(tmpl), {})[str(br)] = {
            "cost_items": [[ids[i], cnts[i] if i < len(cnts) else 0] for i in range(min(len(ids), len(cnts)))],
            "cost_currency": int_val(r.get("CostCurrency")),
            "award_items": [[aids[i], acnts[i] if i < len(acnts) else 0] for i in range(min(len(aids), len(acnts)))],
        }

    team_level = {}
    for r in rows("p_teamleveltable"):
        lv = int_val(r.get("ID"))
        team_level[str(lv)] = {
            "require_exp": int_val(r.get("require_team_exp")),
            "max_exp": int_val(r.get("maximum_exp")),
            "reward_drop": int_val(r.get("level_reward_drop")),
        }
    world_level = {}
    for r in rows("p_worldleveltable"):
        wid = int_val(r.get("ID"))
        world_level[str(wid)] = {
            "require_team_level": int_val(r.get("require_team_level")),
            "request_task_id": int_val(r.get("request_task_id")),
            "max_team_level": int_val(r.get("max_team_level")),
            "max_character_level": int_val(r.get("max_character_level")),
        }

    motives = {}
    for mid, r in T.get("p_motivetable", {}).items():
        sub_types = r.get("SubAttributeType", [])
        if isinstance(sub_types, str):
            sub_types = [sub_types]
        sub_vals = int_list(r.get("SubAttributeValue"))
        motives[str(mid)] = {
            "id": mid,
            "motive_type": int_val(r.get("MotiveType")),
            "rare": int_val(r.get("Rare")),
            "maxhp": int_val(r.get("MAXHP")),
            "atk": int_val(r.get("ATK")),
            "sub_attrs": [[str(sub_types[i]), sub_vals[i] if i < len(sub_vals) else 0] for i in range(len(sub_types))],
            "break_template": int_val(r.get("BreakTemplateID")),
            "refine_template": int_val(r.get("RefineTemplateID")),
            "break_skin": int_val(r.get("BreakSkinID")),
            "refine_cost": int_val(r.get("RefineCostID")),
        }
    motive_level_cost = {}
    for r in rows("p_motivelevelcosttable"):
        rare = str(int_val(r.get("Rare")))
        lv = str(int_val(r.get("Level")))
        motive_level_cost.setdefault(rare, {})[lv] = {
            "max_exp": int_val(r.get("MaxExp")), "money": int_val(r.get("Money")),
        }
    motive_level_template = {}
    for r in rows("p_motiveleveltemplatetable"):
        br = str(int_val(r.get("BreakLevel")))
        lv = str(int_val(r.get("Level")))
        motive_level_template.setdefault(br, {})[lv] = {
            "MAXHP": int_val(r.get("Scale_MAXHP")), "ATK": int_val(r.get("Scale_ATK")),
        }
    motive_break_limit = {str(int_val(r.get("BreakLevel"))): int_val(r.get("NeedWorldLevel")) for r in rows("p_motivebreaklimittable")}
    motive_break_template = {}
    for r in rows("p_motivebreaktemplatetable"):
        tmpl = str(int_val(r.get("TemplateID")))
        br = str(int_val(r.get("BreakLevel")))
        ids = int_list(r.get("CostItemID"))
        cnts = int_list(r.get("CostItemCount"))
        motive_break_template.setdefault(tmpl, {})[br] = {
            "cost_items": [[ids[i], cnts[i] if i < len(cnts) else 0] for i in range(min(len(ids), len(cnts)))],
            "cost_currency": int_val(r.get("CostCurrency")),
        }
    motive_refine_template = {}
    for r in rows("p_motiverefinetemplatetable"):
        tmpl = str(int_val(r.get("TemplateID")))
        ref = str(int_val(r.get("RefineLevel")))
        motive_refine_template.setdefault(tmpl, {})[ref] = int_val(r.get("SubAttributeScale"))

    buff_effect = {}
    for eid, r in T.get("p_itemeffecttable", {}).items():
        buff_effect[str(eid)] = norm_buff_effect(r)
    buff_defs = {}
    for bid, r in T.get("p_outsidebufftable", {}).items():
        buff_defs[str(bid)] = {
            "id": bid,
            "mutex_group": int_val(r.get("MutexGroup")),
            "duration": int_val(r.get("DurationTime")),
            "duration_battle": int_val(r.get("DurationBattle")),
            "refresh_on_reuse": bool(int_val(r.get("RefreshOnReuse"))),
            "effect_type": int_val(r.get("EffectType")),
        }

    main_equipment = {}
    for eid, r in T.get("p_mainequipmenttable", {}).items():
        refine_ids = int_list(r.get("SubAttributeRefineID"))
        main_attrs = []
        for k in (1, 2):
            t = r.get(f"MainAttributeType{k}")
            v = int_val(r.get(f"MainAttributeValue{k}"))
            if isinstance(t, str) and t:
                main_attrs.append([t, v])
        sub_attrs = []
        for k in (1, 2, 3):
            t = r.get(f"SubAttributeType{k}")
            v = int_val(r.get(f"SubAttributeBaseValue{k}"))
            if isinstance(t, str) and t:
                sub_attrs.append([t, v, refine_ids[k - 1] if k - 1 < len(refine_ids) else 0])
        main_equipment[str(eid)] = {
            "id": eid,
            "level": int_val(r.get("EquipmentLevel")),
            "main_attrs": main_attrs,
            "sub_attrs": sub_attrs,
            "enchant_pools": int_list(r.get("EnchantPools")),
        }
    sub_equipment = {}
    for eid, r in T.get("p_subequipmenttable", {}).items():
        sub_equipment[str(eid)] = {
            "id": eid,
            "slot": int_val(r.get("Slot")),
            "level": int_val(r.get("EquipmentLevel")),
            "attr_group": int_val(r.get("AttributeGroupID")),
            "suit": int_val(r.get("SuitID")),
        }
    sub_attr_group = {}
    for gid, r in T.get("p_subequipmentattrgrouptable", {}).items():
        main_attrs = []
        scale_ids = int_list(r.get("MainAttributeScaleID"))
        for k in (1, 2):
            t = r.get(f"MainAttributeType{k}")
            v = int_val(r.get(f"MainAttributeValue{k}"))
            if isinstance(t, str) and t:
                main_attrs.append([t, v, scale_ids[k - 1] if k - 1 < len(scale_ids) else 0])
        sub_attrs = []
        refine_ids = int_list(r.get("SubAttributeRefineID"))
        for k in (1, 2, 3):
            t = r.get(f"SubAttributeType{k}")
            v = int_val(r.get(f"SubAttributeBaseValue{k}"))
            if isinstance(t, str) and t:
                sub_attrs.append([t, v, refine_ids[k - 1] if k - 1 < len(refine_ids) else 0])
        sub_attr_group[str(gid)] = {
            "main_attrs": main_attrs, "sub_attrs": sub_attrs,
        }
    sub_attr_scale = {}
    for r in rows("p_subequipmentattrscaletable"):
        sid = str(int_val(r.get("ScaleID")))
        rare = str(int_val(r.get("Rare")))
        lv = str(int_val(r.get("EquipmentLevel")))
        sub_attr_scale.setdefault(sid, {}).setdefault(rare, {})[lv] = int_val(r.get("AttributeScale"))
    main_refine = {}
    for r in rows("p_mainequipmentrefinetable"):
        rid = str(int_val(r.get("RefineID")))
        lv = int_val(r.get("SubAttributeLevel"))
        main_refine.setdefault(rid, []).append([lv, int_val(r.get("SubAttributeScale"))])
    for v in main_refine.values():
        v.sort()

    shops = {}
    for sid, r in T.get("p_shoptable", {}).items():
        shops[str(sid)] = {
            "id": sid,
            "type": int_val(r.get("Type")),
            "groups": int_list(r.get("GoodsGroupArray")),
            "unlock_condition": int_val(r.get("UnlockCondition")),
            "show_lock": bool(int_val(r.get("ShowLockShop"))),
        }
    shop_goods = {}
    for gid, r in T.get("p_shopgoodstable", {}).items():
        shop_goods[str(gid)] = {
            "id": gid,
            "group": int_val(r.get("Group")),
            "item_id": int_val(r.get("ItemID")),
            "item_num": int_val(r.get("ItemNum")),
            "limit_type": int_val(r.get("LimitType")),
            "limit_num": int_val(r.get("LimitNum")),
            "cost_id": int_val(r.get("CostID")),
            "cost_num": int_val(r.get("CostNum")),
            "priority": int_val(r.get("Priority")),
            "time_type": int_val(r.get("TimeType")),
            "start_time": r.get("StartTime") if isinstance(r.get("StartTime"), str) else "",
            "end_time": r.get("EndTime") if isinstance(r.get("EndTime"), str) else "",
        }
    # Live balance reconciliation for shop 202.
    # The client's 1.0.0.17 shoptable still lists groups [1, 4] while its
    # goods rows use groups 20100/20200, and the live service returns a newer
    # six-row set: 20100001..003 and 20200001..003 at gold prices
    # 1000/1800/3000 and 1000/2000/3500. The official capture confirmed the
    # granted items for 20200003 (21207001) and 20100001 (21207012); the four
    # sibling item ids are inferred from the same 212070xx family and are
    # marked inferred_balance until a newer table or recording confirms them.
    if "202" in shops:
        shops["202"]["groups"] = [20100, 20200]
        live_202 = {
            20100001: (21207012, 1000, False),
            20100002: (21207013, 1800, True),
            20100003: (21207014, 3000, True),
            20200001: (21207002, 1000, True),
            20200002: (21207003, 2000, True),
            20200003: (21207001, 3500, False),
        }
        for gid in (20100004, 20100005, 20100006):
            shop_goods.pop(str(gid), None)
        for gid, (item_id, cost_num, inferred) in live_202.items():
            old = shop_goods.get(str(gid), {})
            shop_goods[str(gid)] = {
                "id": gid,
                "group": 20100 if gid < 20200000 else 20200,
                "item_id": item_id,
                "item_num": 1,
                "limit_type": old.get("limit_type", 0),
                "limit_num": old.get("limit_num", 0),
                "cost_id": 1,
                "cost_num": cost_num,
                "priority": gid % 100,
                "time_type": 0,
                "start_time": "",
                "end_time": "",
                "inferred_balance": inferred,
            }
    shop_precond = {}
    for gid, r in T.get("p_shopgoodspreconditiontable", {}).items():
        shop_precond[str(gid)] = {
            "type1": int_val(r.get("PrecondType1")),
            "params1": int_list(r.get("Params1")),
            "type2": int_val(r.get("PrecondType2")),
            "params2": int_list(r.get("Params2")),
            "show_lock": bool(int_val(r.get("ShowLockGoods"))),
        }

    task_accept = {}
    for aid, r in T.get("p_taskaccepttable", {}).items():
        task_accept[str(aid)] = {
            "id": aid,
            "task_type": int_val(r.get("TaskType")),
            "task_id": int_val(r.get("TaskID")),
            "show_map": int_val(r.get("ShowMap")),
            "unlock_condition": int_val(r.get("UnlockConditionID")),
            "accept_conds": int_list(r.get("AcceptConditionIDList")),
        }
    task_accept_cond = {}
    for cid, r in T.get("p_taskacceptcond", {}).items():
        params = r.get("ConditionParams", [])
        if isinstance(params, (str, bytes)):
            params = [params]
        norm = []
        for v in params:
            if isinstance(v, bytes):
                try:
                    norm.append(v.decode("utf-8"))
                except Exception:
                    norm.append(v.hex())
            else:
                norm.append(v)
        task_accept_cond[str(cid)] = {
            "id": cid,
            "type": int_val(r.get("ConditionType")),
            "params": norm,
        }
    repeatable_dungeons = {}
    for did, r in T.get("p_repeatabledungeonstable", {}).items():
        repeatable_dungeons[str(did)] = {
            "id": did,
            "dungeon_type_id": int_val(r.get("DungeonTypeID")),
            "dungeon_group_id": int_val(r.get("DungeonGroupID")),
            "battle_ids": int_list(r.get("BattleID")),
            "map_id": int_val(r.get("MapID")),
            "tmp_team_id": int_val(r.get("TmpTeamID")),
            "monster_level": int_val(r.get("MonsterLevel")),
            "reward_drop": int_list(r.get("RewardDrop")),
            "first_pass_reward_drop": int_val(r.get("FirstPassRewardDrop")),
            "unlock_condition": int_val(r.get("UnlockCondition")),
        }
    dungeon_types = {}
    for tid, r in T.get("p_dungeonstypetable", {}).items():
        dungeon_types[str(tid)] = {
            "id": tid,
            "type": int_val(r.get("Type")),
            "limit_type": int_val(r.get("LimitType")),
            "limit_param": int_val(r.get("LimitParam")),
            "vitality_cost": int_val(r.get("VitalityCost")),
            "unlock_condition": int_val(r.get("UnlockCondition")),
            "min_pass_time": int_val(r.get("MinPassTime")),
        }

    # Optional store table when present.
    store_items = {}
    if "p_storetable_item" in T:
        for sid, r in T.get("p_storetable_item", {}).items():
            store_items[str(sid)] = {
                "id": sid,
                "item_id": int_val(r.get("Item_Id")),
                "item_num": int_val(r.get("Item_num")),
                "currency_type": int_val(r.get("Currency_Type")),
                "currency_param": int_val(r.get("Currency_Param")),
                "price": int_val(r.get("Original_Price")),
                "limit_type": int_val(r.get("Limit_Type")),
                "limit_count": int_val(r.get("Limit_Count")),
            }

    out = {
        "schema": 1,
        "attr_enum": load_attr_enum(a.attr_enum),
        "items": items,
        "money": money,
        "character_const": config_rows("p_characterconstconfig"),
        "characters": characters,
        "develop": develop,
        "level_cost": level_cost,
        "level_template": level_template,
        "break_limit": break_limit,
        "break_template": break_template,
        "team_level": team_level,
        "world_level": world_level,
        "motives": motives,
        "motive_level_cost": motive_level_cost,
        "motive_level_template": motive_level_template,
        "motive_break_limit": motive_break_limit,
        "motive_break_template": motive_break_template,
        "motive_refine_template": motive_refine_template,
        "motive_const": config_rows("p_motiveconstconfig"),
        "buff_effect": buff_effect,
        "buff_defs": buff_defs,
        "main_equipment": main_equipment,
        "sub_equipment": sub_equipment,
        "sub_attr_group": sub_attr_group,
        "sub_attr_scale": sub_attr_scale,
        "main_refine": main_refine,
        "equipment_const": config_rows("p_equipmentconstconfig"),
        "shops": shops,
        "shop_goods": shop_goods,
        "shop_precond": shop_precond,
        "store_items": store_items,
        "task_accept": task_accept,
        "task_accept_cond": task_accept_cond,
        "repeatable_dungeons": repeatable_dungeons,
        "dungeon_types": dungeon_types,
    }
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, separators=(",", ":"))
    print("wrote", a.out, "tables:", {k: len(T[k]) if k in T else 0 for k in ("p_itemtable", "p_motivetable", "p_shopgoodstable", "p_mainequipmenttable", "p_subequipmenttable")})
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

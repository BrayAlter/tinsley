#!/usr/bin/env python3
"""Dump decoded gameplay-system tables to data/gameplay.json.

The client tables are game data and stay out of git. Every table file embeds
its proto2 schema; we decode rows as-is and key them by ID. The server reads
this normalized JSON through `systems.rs`, so new systems do not need a Rust
table parser per schema.

Usage:
    TINSLEY_TABLES_DIR=C:/path/to/tables python tools/capture/gen_gameplay_tables.py
"""
import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from gen_progression_tables import Table  # noqa: E402

# Tables used by gameplay systems. UI-only c_* tables are omitted.
TABLES = [
    "p_activitytable",
    "p_activitytasktable",
    "p_activitytaskgrouptable",
    "p_signinactivityrewardtable",
    "p_cumulativesigngifttable",
    "p_cumulativesigngiftrewardtable",
    "p_gachatable",
    "p_gacharebatetable",
    "p_dailymissiontable",
    "p_dailymissionrewardtable",
    "p_newbietable",
    "p_globaleventtable",
    "p_globaleventfinishtable",
    "p_globaleventfinish_newbie",
    "p_globaleventfinish_achievement",
    "p_globaleventfinish_unlock",
    "p_globaleventfinish_dailymisson",
    "p_storetable",
    "p_storetable_item",
    "p_storetable_gift",
    "p_substoretable",
    "p_chargemoneytable",
    "p_newchargemoneytable",
    "p_chargeawardtable",
    "p_chargeconsttable",
    "p_chargerebateconfig",
    "p_monthcardtable",
    "p_bigmonthcardconstconfig",
    "p_bigmonthcardperiodtable",
    "p_bigmonthcardleveltable_1",
    "p_bigmonthcardleveltable_2",
    "p_bigmonthcardleveltable_3",
    "p_bigmonthcardeventtable_1",
    "p_bigmonthcardeventtable_2",
    "p_bigmonthcardeventtable_3",
    "p_housetable",
    "p_houseleveltable",
    "p_housegradetable",
    "p_housefurnituretable",
    "p_houseinteriortable",
    "p_houseinteriorbutlertable",
    "p_houseinteriorbutlerskilltable",
    "p_houseinteriorchaptertable",
    "p_houseinteriortasktable",
    "p_housecharactertable",
    "p_housecommtable",
    "p_houseindustrytable",
    "p_housedispatchtable",
    "p_housedispatcheffecttable",
    "p_houseglobaleffecttable",
    "p_housegrouptable",
    "p_houseregion",
    "p_houseslottable",
    "p_housetargettable",
    "p_housev2table",
    "p_housefragment",
    "p_houseshopgoodstable",
    "p_houseshopmemberleveltable",
    "p_affinitycommon",
    "p_affinitylevel",
    "p_affinitygift",
    "p_affinityevent",
    "p_affinitymotive",
    "p_affinityassistantpos",
    "p_affinityinteractionreward",
    "p_intelcenterconfig",
    "p_intellevel",
    "p_constellationtable",
    "p_characterconstconfig",
    "p_worldskilltreenodetable",
    "p_worldskilltreenodeleveltable",
    "p_casetable",
    "p_casestagetable",
    "p_casecluetable",
    "p_caseevidencetable",
    "p_blindboxtable",
    "p_blindboxdroptable",
    "p_blindboxconsttable",
    "p_exchangetable",
    "p_exchangechargetable",
    "p_letters",
    "p_letter_replycontent",
    "p_collectiontable",
    "p_collectiondroptable",
    "p_collectionrewardlimittable",
    "p_observecollectiontable",
    "p_limitgrouptable",
    "p_serverglobalconfig",
    "p_tmpteamtable",
    "p_tmpcharactertable",
    "p_tmpmotivetable",
    "p_tmptalenttable",
    "p_tmpsubequipmenttable",
    "p_tmpmainequipmenttable",
    "p_repeatabledungeonsgrouptable",
    "p_repeatabledungeonstable",
    "c_repeatabledungeonstabtable",
    "c_repeatabledungeonsclienttable",
]


def rows_by_id(rows):
    out = {}
    for r in rows:
        rid = r.get("ID", r.get("id"))
        if rid is None:
            continue
        out[str(rid)] = r
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables", default=os.environ.get("TINSLEY_TABLES_DIR") or os.environ.get("PS_TABLE_DIR"))
    ap.add_argument("--out", default="data/gameplay.json")
    a = ap.parse_args()
    if not a.tables:
        raise SystemExit("set TINSLEY_TABLES_DIR or pass --tables")
    out = {}
    for name in TABLES:
        path = os.path.join(a.tables, name + ".data")
        if not os.path.exists(path):
            continue
        try:
            t = Table(a.tables, name)
        except Exception as e:  # noqa: BLE001
            print("skip", name, e, file=sys.stderr)
            continue
        out[name] = {
            "fields": {str(k): [v[0], v[1], v[2]] for k, v in t.fields.items()},
            "rows": rows_by_id(t.rows),
        }
        print(f"{name}: {len(t.rows)} rows")
    os.makedirs(os.path.dirname(a.out) or ".", exist_ok=True)
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, separators=(",", ":"))
    print("wrote", a.out, os.path.getsize(a.out), "bytes")


if __name__ == "__main__":
    main()

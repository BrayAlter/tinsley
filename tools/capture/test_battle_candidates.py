#!/usr/bin/env python3
"""Dataset conformance regression for the 12 promoted official battle rows."""
import json, sys
from pathlib import Path
ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data" / "battle_attributes.json"
PROMOTED = {5, 103, 30010, 33002, 33003, 35002, 35003, 36001, 38002, 39001, 75001, 78002}
MISSING = {102, 1106, 34001, 34002, 34003}


def main():
    d = json.loads(DATA.read_text(encoding="utf-8"))
    rows = d["rows"]
    ids = [r["AttributeID"] for r in rows]
    assert len(ids) == len(set(ids)), "duplicate AttributeID"
    assert len(rows) == 41, f"expected 41 rows, got {len(rows)}"
    by = {r["AttributeID"]: r for r in rows}
    for aid in PROMOTED:
        r = by.get(aid)
        assert r is not None, f"missing promoted row {aid}"
        assert len(r) == 40 and r.get("ID") and r.get("AttributeGrowthID") == 101, (aid, len(r))
    for aid in MISSING:
        assert aid not in by, f"fabricated missing row {aid}"
    print("PASS 41 battle rows; 12 promoted candidates conformant; missing IDs stay absent")


if __name__ == "__main__":
    main()

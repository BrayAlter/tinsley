#!/usr/bin/env python3
"""Promote validated official battle-attribute candidates into the local dataset.

Candidate provenance is an official decoded 20909 timeline; only rows that
decrypt to a well-formed 40-field official object with matching AttributeID
and growth 101 are eligible. Existing rows are never overwritten.
"""
import json, os, shutil, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data" / "battle_attributes.json"
EXPECTED_KEYS = 40


def main():
    default_cand = Path(
        os.environ.get("TINSLEY_CANDIDATES_FILE")
        or (Path.home() / "tinsley-dev" / "official_candidates12.json")
    ).expanduser()
    cand_path = Path(sys.argv[1]) if len(sys.argv) > 1 else default_cand
    cand = json.loads(cand_path.read_text(encoding="utf-8"))
    d = json.loads(DATA.read_text(encoding="utf-8"))
    have = {int(r["AttributeID"]) for r in d["rows"]}
    added, skipped = [], []
    for k, v in sorted(cand.items(), key=lambda kv: int(kv[0])):
        aid = int(k)
        row = v.get("row") or {}
        if aid in have:
            skipped.append(aid)
            continue
        if row.get("AttributeID") != aid or row.get("AttributeGrowthID") != 101 or len(row) != EXPECTED_KEYS or not row.get("ID"):
            skipped.append(aid)
            continue
        d["rows"].append(row)
        added.append(aid)
    if added:
        shutil.copyfile(DATA, str(DATA) + ".bak_candidates12")
        DATA.write_text(json.dumps(d, indent=1), encoding="utf-8")
    print(json.dumps({"added": added, "skipped_existing_or_invalid": skipped, "total": len(d["rows"])}))


if __name__ == "__main__":
    main()

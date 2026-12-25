#!/usr/bin/env python3
"""Append Batch D/E authored tables from recon/tables_extra into data/gameplay.json.

Local-only generation: raw proprietary tables stay in recon/ and data/ (gitignored).
Run after extracting tables from the authorized local BaseSpecial pak layers.
"""
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT / "tools" / "capture") not in sys.path:
    sys.path.insert(0, str(ROOT / "tools" / "capture"))
from gen_progression_tables import Table  # noqa: E402
from gen_gameplay_tables import rows_by_id  # noqa: E402

TABLES = [
    "p_talentnodetable",
    "p_talenttemplatetable",
    "p_talentcontenttable",
    "p_talentattributecontenttable",
    "p_talentskillcontenttable",
    "p_constellationtable",
    "p_outsidebufftable",
    "p_itembufftable",
    "p_coffeestage",
    "p_coffeeconfig",
    "p_coffeeingre",
    "p_coffeeaddins",
    "p_regiontable",
    "p_subregiontable",
    "p_regionprogresstable",
    "p_observecollectiontable",
    "p_urbanmemorytable",
    "p_urbanmemorylevelgrouptable",
    "p_urbanmemorylevelegrouptable",
    "p_taskaccepttable",
    "p_taskacceptcond",
    "p_taskacceptcondtype",
]


def main():
    out_path = ROOT / "data" / "gameplay.json"
    doc = json.loads(out_path.read_text(encoding="utf-8"))
    missing = []
    for name in TABLES:
        fp = ROOT / "recon" / "tables_extra" / f"{name}.data"
        if not fp.exists():
            fp = ROOT / "recon" / "tables" / f"{name}.data"
        if not fp.exists():
            missing.append(name)
    if missing:
        raise SystemExit(f"missing required input tables (refusing partial regeneration): {sorted(set(missing))}")
    for name in TABLES:
        fp = ROOT / "recon" / "tables_extra" / f"{name}.data"
        if not fp.exists():
            fp = ROOT / "recon" / "tables" / f"{name}.data"
        t = Table(str(fp.parent), name)
        doc[name] = {
            "fields": {str(k): [v[0], v[1], v[2]] for k, v in t.fields.items()},
            "rows": rows_by_id(t.rows),
        }
        print(name, len(t.rows))
    out_path.write_text(json.dumps(doc, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print("wrote", out_path, os.path.getsize(out_path))


if __name__ == "__main__":
    main()

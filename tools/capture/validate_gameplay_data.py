#!/usr/bin/env python3
"""Validate required generated local gameplay datasets and print SHA-256 hashes."""
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILES = [
    "gameplay.json", "progression.json", "tasks.json", "drops.json",
    "case_catalog.json", "collection.json", "expose.json", "npcs.json",
    "patrol_monsters.json", "wind_roads.json", "business_rewards.json",
    "case_publish_tasks.json", "tmp_teams.json", "temporary_characters.json",
    "battle_attributes.json", "unlock.json",
]
GAMEPLAY_KEYS = [
    "p_observecollectiontable", "p_coffeestage", "p_coffeeingre", "p_coffeeaddins",
    "p_talentnodetable", "p_talenttemplatetable", "p_talentattributecontenttable",
    "p_talentskillcontenttable", "p_constellationtable", "p_outsidebufftable",
]
TASKS_KEYS = ["tasks", "steps", "actions"]
PROG_KEYS = ["attr_enum", "items", "repeatable_dungeons"]


def main():
    data = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "data"
    errors = []
    hashes = {}
    parsed = {}
    for f in FILES:
        p = data / f
        if not p.exists():
            errors.append(f"missing {p}")
            continue
        raw = p.read_bytes()
        hashes[f] = hashlib.sha256(raw).hexdigest()
        try:
            v = json.loads(raw)
            parsed[f] = v
            if not v or not isinstance(v, (dict, list, str)):
                errors.append(f"dataset {f} is empty or wrong root type")
        except Exception as e:
            errors.append(f"invalid JSON {f}: {e}")
    g = parsed.get("gameplay.json")
    if isinstance(g, dict):
        for k in GAMEPLAY_KEYS:
            rows = g.get(k, {}).get("rows") if isinstance(g.get(k), dict) else None
            if not isinstance(rows, dict) or not rows:
                errors.append(f"gameplay.json table {k} missing or zero rows")
    else:
        errors.append("gameplay.json is not an object")
    t = parsed.get("tasks.json")
    if isinstance(t, dict):
        for k in TASKS_KEYS:
            if not isinstance(t.get(k), dict) or not t.get(k):
                errors.append(f"tasks.json key {k} missing or empty")
        if "10001" not in (t.get("tasks") or {}):
            errors.append("tasks.json missing first task 10001")
    else:
        errors.append("tasks.json is not an object")
    p = parsed.get("progression.json")
    if isinstance(p, dict):
        for k in PROG_KEYS:
            if not isinstance(p.get(k), dict) or not p.get(k):
                errors.append(f"progression.json key {k} missing or empty")
    else:
        errors.append("progression.json is not an object")
    c = parsed.get("case_publish_tasks.json")
    if not isinstance(c, dict) or not isinstance(c.get("cases"), dict) or not c.get("cases"):
        errors.append("case_publish_tasks.json missing nonempty cases")
    for f, h in sorted(hashes.items()):
        print(f"{h}  {f}")
    if errors:
        print("VALIDATION FAILED", file=sys.stderr)
        for e in errors:
            print(" -", e, file=sys.stderr)
        raise SystemExit(2)
    print(f"VALIDATION PASS: {len(FILES)} required datasets")


if __name__ == "__main__":
    main()

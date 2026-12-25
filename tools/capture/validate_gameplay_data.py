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
    "case_publish_tasks.json",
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
            parsed[f] = json.loads(raw)
        except Exception as e:
            errors.append(f"invalid JSON {f}: {e}")
    g = parsed.get("gameplay.json")
    if isinstance(g, dict):
        for k in GAMEPLAY_KEYS:
            if k not in g:
                errors.append(f"gameplay.json missing table {k}")
    t = parsed.get("tasks.json")
    if isinstance(t, dict):
        for k in TASKS_KEYS:
            if k not in t:
                errors.append(f"tasks.json missing key {k}")
    p = parsed.get("progression.json")
    if isinstance(p, dict):
        for k in PROG_KEYS:
            if k not in p:
                errors.append(f"progression.json missing key {k}")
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

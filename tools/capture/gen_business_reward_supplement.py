#!/usr/bin/env python3
"""Generate data/business_rewards.json supplemental extras from official 22601 evidence.

Only extras not present in the older local drop table are recorded, with provenance.
"""
import ast
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TIMELINE = ROOT / "recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json"


def main():
    d = json.loads(TIMELINE.read_text(encoding="utf-8"))
    drops = json.loads((ROOT / "data/drops.json").read_text(encoding="utf-8"))
    prog = json.loads((ROOT / "data/progression.json").read_text(encoding="utf-8"))
    obs = {}
    for e in d:
        if e.get("cmd") == 22601 and e.get("dir") == "s2c":
            b = e.get("body")
            if isinstance(b, str):
                b = ast.literal_eval(b)
            param = b.get("id#3", {}).get("business_param#2", 0)
            items = [(x["item_id#1"], x["item_num#2"]) for x in b.get("items#4", [])]
            obs.setdefault(param, items)
    supp = {}
    for param, items in obs.items():
        drow = prog["repeatable_dungeons"].get(str(param), {})
        authored = []
        for drop_id in drow.get("reward_drop", []):
            dr = drops.get(str(drop_id), {})
            for k in ("fixed", "show"):
                for pair in dr.get(k, []):
                    authored.append((pair[0], pair[1]))
        auth = list(authored)
        extras = []
        for pair in items:
            if pair in auth:
                auth.remove(pair)
            else:
                extras.append({"item_id": pair[0], "item_num": pair[1]})
        supp[str(param)] = {
            "dungeon_id": param,
            "drop_ids": drow.get("reward_drop", []),
            "supplemental_items": extras,
            "observed_items": [{"item_id": i, "item_num": c} for i, c in items],
            "source": "official 22601 response 2026-12-25 (sanitized)",
        }
    out = ROOT / "data/business_rewards.json"
    out.write_text(json.dumps({"supplemental": supp}, indent=2), encoding="utf-8")
    print("params", sorted(supp), out)


if __name__ == "__main__":
    main()

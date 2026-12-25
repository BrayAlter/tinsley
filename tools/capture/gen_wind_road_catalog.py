#!/usr/bin/env python3
"""Generate data/wind_roads.json from the official recovered 21207 response.

Authorized local recording only; never edits recordings.
"""
import ast
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TIMELINE = ROOT / "recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json"


def unpack_hex(h):
    b = bytes.fromhex(h)
    out = []
    i = 0
    while i < len(b):
        v = 0
        sh = 0
        while i < len(b):
            x = b[i]
            i += 1
            v |= (x & 127) << sh
            if x < 128:
                break
            sh += 7
        out.append(v)
    return out


def main():
    d = json.loads(TIMELINE.read_text(encoding="utf-8"))
    body = None
    for e in d:
        if e.get("cmd") == 21207 and e.get("dir") == "s2c":
            body = e.get("body")
            break
    if isinstance(body, str):
        body = ast.literal_eval(body)
    groups = []
    for g in body["wind_roads#2"]:
        vals = []
        for h in g.get("wind_road_id#2", []):
            vals += unpack_hex(h)
        groups.append({"sub_region_id": g["sub_region_id#1"], "wind_road_id": vals})
    data = {
        "source": "official recording 2026-12-25 21207 response (sanitized)",
        "groups": groups,
        "unlockable": [{"wind_road_id": 11112702, "sub_region_id": 100001001001}],
    }
    out = ROOT / "data/wind_roads.json"
    out.write_text(json.dumps(data, indent=2), encoding="utf-8")
    print("groups", len(groups), "roads", sum(len(g["wind_road_id"]) for g in groups), out)


if __name__ == "__main__":
    main()

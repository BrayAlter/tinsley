#!/usr/bin/env python3
"""Build data/newbie.json from p_newbietable and p_newbiestagetable.

p_newbietable row: {1 id, 2 stage, 3 text, 4 rewards "item=count", 5 GlobalEventSub,
6 need, 7 args[], 8 jump id}. p_newbiestagetable row: {1 id, 2 rewards, 3 text}.

Usage: python tools/capture/gen_newbie.py --tables recon/tables9 --out data/newbie.json
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_expose as gx  # reuse the protobuf table row reader


def parse_rewards(blobs):
    out = []
    for s in blobs:
        s = s if isinstance(s, str) else s.decode("utf-8", "replace")
        if "=" not in s:
            continue
        a, b = s.split("=", 1)
        try:
            out.append([int(a), int(b)])
        except ValueError:
            pass
    return out


def strlist(row, f):
    out = []
    for ww, vv in row.get(f, []):
        if isinstance(vv, bytes):
            try:
                out.append(vv.decode("utf-8"))
            except UnicodeDecodeError:
                out.append(str(vv))
        elif ww == 0:
            out.append(str(vv))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables", default="recon/tables9")
    ap.add_argument("--out", default="data/newbie.json")
    args = ap.parse_args()

    stages = []
    for r in gx.rows(os.path.join(args.tables, "p_newbiestagetable.data")):
        sid = gx.scalar(r, 1)
        stages.append({"id": sid, "rewards": parse_rewards(gx.blobs(r, 2))})

    newbies = []
    for r in gx.rows(os.path.join(args.tables, "p_newbietable.data")):
        nid = gx.scalar(r, 1)
        newbies.append({
            "id": nid,
            "stage": gx.scalar(r, 2),
            "sub": gx.scalar(r, 5),
            "need": gx.scalar(r, 6),
            "args": strlist(r, 7),
            "rewards": parse_rewards(gx.blobs(r, 4)),
            "jump": gx.scalar(r, 8),
        })

    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"stages": stages, "newbies": newbies}, f, separators=(",", ":"))
    print(f"newbie: {len(stages)} stages, {len(newbies)} newbie defs -> {args.out}")

    # coverage report
    from collections import Counter
    subs = Counter(n["sub"] for n in newbies)
    print("newbie subtypes:", dict(sorted(subs.items())))
    return 0


if __name__ == "__main__":
    sys.exit(main())

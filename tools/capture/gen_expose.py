#!/usr/bin/env python3
"""Build data/expose.json (subregion -> monster groups with weighted battle lists)
from the client tables p_subregionnpcgroup and p_npcgroupenterbattle.

The tables are the binary protobuf `*_p` client table files extracted from the
BaseTable pak (see docs/RECORDING.md / recon notes for the repak command).

Usage:
  python tools/capture/gen_expose.py --tables recon/tables9 --out data/expose.json
"""

import argparse
import json
import os
import re
import sys


def varint(b, i):
    shift = 0
    val = 0
    while i < len(b) and shift < 64:
        c = b[i]
        i += 1
        val |= (c & 0x7F) << shift
        if not (c & 0x80):
            return val, i
        shift += 7
    return None, i


def parse(b):
    out = []
    i = 0
    while i < len(b):
        tag, i = varint(b, i)
        if tag is None:
            break
        f, wt = tag >> 3, tag & 7
        if wt == 0:
            v, i = varint(b, i)
            out.append((f, 0, v))
        elif wt == 2:
            ln, i = varint(b, i)
            if ln is None:
                break
            out.append((f, 2, b[i:i + ln]))
            i += ln
        elif wt == 1:
            out.append((f, 1, b[i:i + 8]))
            i += 8
        elif wt == 5:
            out.append((f, 5, b[i:i + 4]))
            i += 4
        else:
            break
    return out


def rows(path):
    data = open(path, "rb").read()
    arr = [v for f, wt, v in parse(data) if f == 2]
    if not arr:
        return []
    out = []
    for f, wt, item in parse(arr[0]):
        if f != 1 or wt != 2:
            continue
        row = {}
        for ff, ww, vv in parse(item):
            row.setdefault(ff, []).append((ww, vv))
        out.append(row)


        # row is a dict field -> list of (wiretype, value)
    return out


def scalar(row, f, default=0):
    v = row.get(f)
    if not v:
        return default
    return v[-1][1]


def varints(row, f):
    return [vv for ww, vv in row.get(f, []) if ww == 0]


def blobs(row, f):
    return [vv for ww, vv in row.get(f, []) if ww == 2]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables", default="recon/tables9")
    ap.add_argument("--out", default="data/expose.json")
    args = ap.parse_args()

    sub_path = os.path.join(args.tables, "p_subregionnpcgroup.data")
    bat_path = os.path.join(args.tables, "p_npcgroupenterbattle.data")
    subg = {}
    for r in rows(sub_path):
        subg[scalar(r, 1)] = varints(r, 2)

    battles = {}
    for r in rows(bat_path):
        gid = scalar(r, 2)
        lst = battles.setdefault(gid, [])
        for blob in blobs(r, 6):
            nums = re.findall(r"\d+", blob.decode("utf-8", "replace"))
            if len(nums) >= 2:
                lst.append([int(nums[0]), int(nums[-1])])

    out = {}
    for sub, groups in subg.items():
        out[str(sub)] = [[g, battles.get(g, [])] for g in groups]

    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(out, f, separators=(",", ":"))
    total_groups = sum(len(v) for v in out.values())
    total_battles = sum(len(b) for v in out.values() for _, b in v)
    print(f"expose: {len(out)} subregions, {total_groups} groups, {total_battles} battle entries -> {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

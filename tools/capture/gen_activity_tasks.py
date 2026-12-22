#!/usr/bin/env python3
"""Build data/activity_tasks.json from p_activitytasktable and p_activitytaskgrouptable.

p_activitytasktable row: {1 activity_task_id, 2 group, 5 GlobalEventSub, 6 need,
7 args[], 8 rewards "item=count", 10 jump id}. p_activitytaskgrouptable maps
group (field 1) to activity id (field 2).

Usage: python tools/capture/gen_activity_tasks.py --tables recon/tables9 --out data/activity_tasks.json
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_expose as gx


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
    ap.add_argument("--out", default="data/activity_tasks.json")
    args = ap.parse_args()

    group_to_activity = {}
    for r in gx.rows(os.path.join(args.tables, "p_activitytaskgrouptable.data")):
        group_to_activity[gx.scalar(r, 1)] = gx.scalar(r, 2)

    activities = {}
    for r in gx.rows(os.path.join(args.tables, "p_activitytasktable.data")):
        tid = gx.scalar(r, 1)
        group = gx.scalar(r, 2)
        sub = gx.scalar(r, 5)
        if sub == 0:
            continue
        activity = group_to_activity.get(group)
        if not activity:
            continue
        need = gx.scalar(r, 6)
        arg_list = strlist(r, 7)
        jump = gx.scalar(r, 10)
        act = activities.setdefault(str(activity), {"tasks": []})
        act["tasks"].append({
            "id": tid,
            "sub": sub,
            "need": need,
            "args": arg_list,
            "rewards": parse_rewards(gx.blobs(r, 8)),
            "jump": jump,
        })

    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"activities": activities}, f, separators=(",", ":"))
    n = sum(len(a["tasks"]) for a in activities.values())
    print(f"activity tasks: {len(activities)} activities, {n} tasks -> {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

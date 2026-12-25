"""Merge the authored POI side-task tables into data/tasks.json.

The side-task rows live in the full client BaseTable pak under
`SilverPalace/Content/TableData/Binary/Client/`:

  p_taskslist_poiquest.data
  p_tasksteps_poiquest.data
  p_taskactions_poiquest.data

Extract those three files into `recon/tables_side/` with repak (key from
`recon/pak_keys_live.json`), then run this script. It preserves every existing
QuestMain row and adds the type-2 POI rows with the same schema used by the
Rust task engine. Rows are data-driven; no task or action ids are hardcoded.
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "recon"))

import extract_tasks as et  # noqa: E402


def rows_from(path):
    raw = open(path, "rb").read()
    arr = [v for f, wt, v in et.parse(raw) if f == 2][0]
    out = []
    for f, wt, it in et.parse(arr):
        if f != 1 or wt != 2:
            continue
        row = {}
        for ff, ww, vv in et.parse(it):
            row.setdefault(ff, []).append((ww, vv))
        out.append(row)
    return out


def main():
    side_dir = os.path.join(ROOT, "recon", "tables_side")
    path = os.path.join(ROOT, "data", "tasks.json")
    data = json.load(open(path, encoding="utf-8"))
    added = {"tasks": 0, "steps": 0, "actions": 0}

    for r in rows_from(os.path.join(side_dir, "p_taskslist_poiquest.data")):
        tid = str(et.scalar(r, 1))
        if tid in data["tasks"]:
            continue
        data["tasks"][tid] = {
            "task_type": et.scalar(r, 2, 2),
            "steps": [str(s) for s in et.varints(r, 5)],
            "next": et.varints(r, 6),
            "reward": et.scalar(r, 7, 0),
            "active": et.scalar(r, 9, 0),
        }
        added["tasks"] += 1

    for r in rows_from(os.path.join(side_dir, "p_tasksteps_poiquest.data")):
        sid = str(et.scalar(r, 1))
        if sid in data["steps"]:
            continue
        data["steps"][sid] = {
            "task_id": et.scalar(r, 3, 0),
            "task_type": et.scalar(r, 2, 2),
            "actions": [str(a) for a in et.varints(r, 5)],
            "fail_action": et.scalar(r, 8, 0),
            "rollback_step": et.scalar(r, 10, 0),
        }
        added["steps"] += 1

    for r in rows_from(os.path.join(side_dir, "p_taskactions_poiquest.data")):
        aid = str(et.scalar(r, 1))
        if aid in data["actions"]:
            continue
        data["actions"][aid] = {
            "task_type": et.scalar(r, 2, 2),
            "step_id": str(et.scalar(r, 3, 0)),
            "necessary": bool(et.scalar(r, 4, 0)),
            "target_type": et.scalar(r, 5, 0),
            "server_target_type": et.scalar(r, 6, 0),
            "client_param1": (et.blobs(r, 7) or [""])[0],
            "client_param2": (et.blobs(r, 8) or [""])[0],
            "client_param3": (et.blobs(r, 9) or [""])[0],
            "client_param4": (et.blobs(r, 10) or [""])[0],
            "server_param1": (et.blobs(r, 11) or [""])[0],
            "server_param2": (et.blobs(r, 12) or [""])[0],
            "server_param3": (et.blobs(r, 13) or [""])[0],
            "map_id": et.scalar(r, 15, 0),
        }
        added["actions"] += 1

    json.dump(data, open(path, "w", encoding="utf-8"), ensure_ascii=False)
    print(
        "added side tasks {tasks}, steps {steps}, actions {actions}; totals {t} {s} {a}".format(
            t=len(data["tasks"]), s=len(data["steps"]), a=len(data["actions"]), **added
        )
    )


if __name__ == "__main__":
    main()

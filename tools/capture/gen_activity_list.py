#!/usr/bin/env python3
"""Build data/activity_list.json from observed schedule configuration.

Activity list metadata (type, start/end, sort, unlock tasks) is server-side
configuration that is not present in the client tables. The 2026-12-23
official session exposed these nine entries; times are stored as absolute UNIX
seconds exactly as the server sent them. Empty start/end means permanent.
"""
import argparse
import json
import os

ACTIVITIES = [
    # UpCharacterTrial "Partner Debut: Cinderella", observed in official 21701
    # (mitm-1797807599-1 / mitm-1797807700-1): activity 1008, type 6, sort 85,
    # feature_lock 17. 1012 (Red Rose) has client table/tasks but no observed
    # official 21701 schedule row, so its times are not guessed here.
    {"activity_id": 1008, "activity_type": 6, "start_time": 1790395200, "end_time": 1799035199, "sort_id": 85, "feature_lock": 17},
    {"activity_id": 1022, "activity_type": 6, "start_time": 1797192000, "end_time": 1800827999, "sort_id": 69, "show_level": 1, "open_level": 1, "lock_display": 1},
    {"activity_id": 1019, "activity_type": 3, "start_time": 1797192000, "end_time": 1800734399, "sort_id": 88, "show_level": 1, "open_level": 1, "lock_display": 1},
    {"activity_id": 1001, "activity_type": 3, "sort_id": 89, "show_level": 1, "open_level": 1, "permanent": True, "lock_display": 1},
    {"activity_id": 1031, "activity_type": 6, "start_time": 1797192000, "end_time": 1800827999, "sort_id": 66, "show_level": 1, "open_level": 1, "lock_display": 1},
    {"activity_id": 1002, "activity_type": 6, "sort_id": 88, "show_level": 1, "open_level": 1, "permanent": True, "lock_display": 1},
    {"activity_id": 1003, "activity_type": 6, "sort_id": 87, "show_level": 1, "open_level": 1, "permanent": True, "lock_display": 1},
    {"activity_id": 1006, "activity_type": 6, "sort_id": 84, "show_level": 0, "open_level": 1, "open_required_tasks": [[11001, 1]], "permanent": True},
    {"activity_id": 1010, "activity_type": 6, "start_time": 1797192000, "end_time": 1800827999, "sort_id": 68, "show_level": 1, "open_level": 1, "lock_display": 1},
    {"activity_id": 1011, "activity_type": 6, "start_time": 1797192000, "end_time": 1800827999, "sort_id": 66, "show_level": 1, "open_level": 1, "lock_display": 1},
]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="data/activity_list.json")
    a = ap.parse_args()
    os.makedirs(os.path.dirname(a.out) or ".", exist_ok=True)
    json.dump({"source": "official 2026-12-23 activity list schedule", "activities": ACTIVITIES}, open(a.out, "w"), indent=1)
    print("wrote", a.out, len(ACTIVITIES), "activities")


if __name__ == "__main__":
    main()

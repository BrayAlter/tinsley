#!/usr/bin/env python3
"""Side-task catalog, root reconciliation, unlock waves and case-publish tasks.

Runs against an isolated local test server / data directory. Covers:
  * authored POI roots activate idempotently on login and task-list query
  * completing a root with a reward drop applies team EXP from the real drop
  * completing a task with authored `next` starts successor side tasks
  * publishing case 3001 starts its authored task_ids as side tasks
"""
import argparse
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_integrated_gameplay as base  # noqa: E402
import test_server_waits as w  # noqa: E402

fv, fb = base.fv, base.fb


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41006)
    ap.add_argument("--http-port", type=int, default=8086)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    tasks = json.loads((data_dir / "tasks.json").read_text())
    rp = w.Replay(args.port, Path(args.tools_exe), data_dir)
    stamp = str(int(time.time()))[-6:]
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def act_rows(acct, aid, ttype=2):
        body = fv(1, aid) + fv(2, ttype) + fv(3, 1)
        return rp.run(acct, base.login(acct) + [(10303, body)])

    def act(acct, aid, ttype=2):
        return act_rows(acct, aid, ttype)[-1]

    def all_frames(row):
        return list(row["decoded"])

    def any_row_frames(rows, update_type):
        out = []
        for row in rows:
            out.extend(task_frames(row, update_type))
        return out

    def task_frames(row, update_type):
        out = []
        for cmd, body in row["decoded"]:
            if cmd != 10302:
                continue
            f = base.parse_fields(body)
            td = base.get_bytes_from(f, 1)
            tf = base.parse_fields(td) if td else []
            tid = base.get_var_from(tf, 1)
            ut = base.get_var_from(f, 2) or 0
            if ut == update_type:
                out.append(tid)
        return out

    # Side task roots + reward + unlock wave.
    acct = f"itestside{stamp}"
    w.seed_progress(
        data_dir, acct, 11003, 0,
        finished=[[10001, 1], [11001, 1], [11002, 1]],
    )
    w.seed_prog(data_dir, acct, team_level=13, team_exp=530, world_level=1, world_level_max=1, wallet={"1": 0})
    rows = rp.run(acct, base.login(acct))
    prog = w.read_prog(data_dir, acct)
    side = prog.get("side_tasks", {})
    check("9006" in side, "authored root 9006 not activated")
    check("9007" in side, "authored root 9007 not activated")
    check(len(side) >= 69, f"expected at least 69 root side tasks, got {len(side)}")
    new_ids = any_row_frames(rows, 1)
    check(9006 in new_ids, "root 9006 missing from 10302 NEW burst")

    # Reconnect/task-list query is idempotent: no duplicate roots or tasks.
    before = dict(side)
    rows2 = rp.run(acct, base.login(acct))
    prog2 = w.read_prog(data_dir, acct)
    check(set(prog2.get("side_tasks", {})) == set(before), "root activation not idempotent on reconnect")

    # Complete root 9007 (three client steps, reward drop 500001 -> +20 team EXP).
    act(acct, 90070000)
    act(acct, 90070100)
    rows_last = act_rows(acct, 90070200)
    prog3 = w.read_prog(data_dir, acct)
    check("9007" not in prog3.get("side_tasks", {}), "9007 not removed after completion")
    check(9007 in prog3.get("completed_tasks", []), "9007 not recorded completed")
    check((prog3.get("team_level"), prog3.get("team_exp")) == (14, 0),
          f"side reward team exp wrong: {(prog3.get('team_level'), prog3.get('team_exp'))}")
    lvl_frames = [b for c, b in all_frames(rows_last[-1]) if c == 10117]
    for rr in rows_last:
        lvl_frames.extend(b for c, b in all_frames(rr) if c == 10117)
    check(bool(lvl_frames), "no 10117 team level update for side task reward")
    saw_lvl = False
    for b in lvl_frames:
        f = base.parse_fields(b)
        upd = base.get_bytes_from(f, 1) or b""
        uf = base.parse_fields(upd)
        if (base.get_var_from(uf, 3), base.get_var_from(uf, 4) or 0) == (14, 0):
            saw_lvl = True
            break
    check(saw_lvl, "no 10117 frame with team level 14 / exp 0")

    # Complete root 9006: authored `next` includes ~50 side tasks including the
    # recorded unlock wave roots 11241124 / 11251125.
    act(acct, 90060100)
    prog4 = w.read_prog(data_dir, acct)
    side4 = prog4.get("side_tasks", {})
    for tid in (9000, 9003, 11241124, 11251125, 11241124):
        check(str(tid) in side4, f"9006 successor {tid} not activated")
    check("9006" not in side4, "9006 still active after completion")

    # Case publish starts authored case task_ids (case 3001).
    acct2 = f"itestcase{stamp}"
    w.seed_progress(data_dir, acct2, 70100, 0, finished=[[10001, 1], [11001, 1]])
    w.seed_prog(
        data_dir, acct2,
        team_level=20, team_exp=0, world_level=1, world_level_max=1, wallet={"1": 0},
        case={
            "unlocked_cases": [3001],
            "current_stage": {"3001": 300111110},
            "finished_stages": [3001101, 3001102, 3001103, 3001104, 3001105, 3001106, 3001114],
        },
    )
    row3 = rp.run(acct2, base.login(acct2) + [(10712, fv(1, 3001))])
    prog5 = w.read_prog(data_dir, acct2)
    side5 = prog5.get("side_tasks", {})
    for tid in (70107, 70113, 70118, 70123, 70125):
        check(str(tid) in side5, f"case 3001 publish missing task {tid}")
    check("70100" not in side5, "current main case task 70100 duplicated as side task")
    new_case_tasks = any_row_frames(row3, 1)
    for tid in (70107, 70113, 70118, 70123, 70125):
        check(tid in new_case_tasks, f"case task {tid} missing from 10302 NEW burst")
    # Re-publishing must not duplicate tasks or emit new task starts.
    row4 = rp.run(acct2, base.login(acct2) + [(10712, fv(1, 3001))])
    check(not any_row_frames(row4, 1), "re-publish emitted 10302 NEW for existing case tasks")
    check(set(w.read_prog(data_dir, acct2).get("side_tasks", {})) == set(side5),
          "re-publish changed side task set")

    for name in (acct, acct2):
        w.cleanup_account(data_dir, name)
    if failures:
        print("FAIL: side tasks")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(f"PASS: {len(side)} root side tasks; 9007 reward +20 EXP; 9006 unlock wave; case 3001 publish tasks")


if __name__ == "__main__":
    main()

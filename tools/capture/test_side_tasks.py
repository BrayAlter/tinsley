#!/usr/bin/env python3
"""Side-task progression: successor closure, reward transaction, case publish."""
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

fv = base.fv
fb = base.fb
parse_fields = base.parse_fields
get_var = base.get_var
get_bytes = base.get_bytes
get_var_from = base.get_var_from
get_bytes_from = base.get_bytes_from
replies_of = base.replies_of


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41006)
    ap.add_argument("--http-port", type=int, default=8086)
    ap.add_argument("--data-dir", required=True)
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    rp = w.Replay(args.port, Path(args.tools_exe), data_dir)
    failures = []
    stamp = str(int(time.time()))[-6:]

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def all_frames(row):
        return row.get("decoded", [])

    def any_row_frames(rows, update_type):
        for row in rows:
            for cmd, body in all_frames(row):
                if cmd != 10302:
                    continue
                f = parse_fields(body)
                if (get_var_from(f, 2) or 0) == update_type:
                    return True
        return False

    def act_rows(acct, action_id):
        # Fresh connection keeps deterministic state for simple client steps.
        prog = w.read_prog(data_dir, acct)
        return rp.run(acct, base.login(acct) + [(10303, fv(1, action_id) + fv(2, 2) + fv(3, 1))])

    def act(acct, action_id):
        return act_rows(acct, action_id)

    # Successor closure: seed one finished task (9006) and verify only its
    # authored next successors activate; roots such as 9007 stay dormant.
    acct = f"itestside{stamp}"
    idx = json.loads((data_dir / "tasks.json").read_text())["tasks"]["11003"]["steps"].index("11003001")
    w.seed_progress(data_dir, acct, 11003, idx, finished=[[10001, 1], [11001, 1], [11002, 1]])
    w.seed_prog(
        data_dir, acct,
        team_level=13, team_exp=530, world_level=1, world_level_max=1,
        wallet={"1": 0}, completed_tasks=[9006],
    )
    rows = rp.run(acct, base.login(acct))
    prog = w.read_prog(data_dir, acct)
    side = prog.get("side_tasks", {})
    check("11241124" in side, "9006 successor 11241124 not activated")
    check("9000" in side and "9003" in side, "9006 successor closure missing 9000/9003")
    check("9007" not in side, "untriggered root 9007 was auto-activated")
    check("1001" in side, "initial POI listener 1001 not bootstrapped")
    check("22125" in side, "empty-condition offer 22125 not auto-started")
    check("9006" not in side, "completed 9006 should not be reactivated")
    check(len(side) == 27, f"expected 27 side tasks (1001 + 22125 + 25 successors), got {len(side)}")
    before = set(side.keys())
    rows2 = rp.run(acct, base.login(acct))
    check(set(w.read_prog(data_dir, acct).get("side_tasks", {})) == before,
          "successor activation not idempotent on reconnect")

    # Complete 11241124 (one client step): its 25 successors activate; 11241201 appears.
    act_rows(acct, 112411240100)
    prog3 = w.read_prog(data_dir, acct)
    side3 = prog3.get("side_tasks", {})
    check("11241124" not in side3, "11241124 not removed after completion")
    check(11241124 in prog3.get("completed_tasks", []), "11241124 not recorded completed")
    check("11241201" in side3, "11241124 successor 11241201 not activated")
    check(len(side3) >= 25 - 1 + 24, f"successor wave too small: {len(side3)}")

    # Complete 11241201 (three client steps) -> authored drop 500001 -> +20 EXP.
    act(acct, 112412010000)
    act(acct, 112412010100)
    rows_last = act(acct, 112412010200)
    prog4 = w.read_prog(data_dir, acct)
    check("11241201" not in prog4.get("side_tasks", {}), "11241201 still active after completion")
    check(11241201 in prog4.get("completed_tasks", []), "11241201 not recorded completed")
    check((prog4.get("team_level"), prog4.get("team_exp")) == (14, 0),
          f"side reward team exp wrong: {(prog4.get('team_level'), prog4.get('team_exp'))}")
    lvl_frames = []
    for rr in rows_last:
        lvl_frames.extend(b for c, b in all_frames(rr) if c == 10117)
    saw_lvl = False
    for b in lvl_frames:
        f = parse_fields(b)
        upd = get_bytes_from(f, 1) or b""
        uf = parse_fields(upd)
        if (get_var_from(uf, 3), get_var_from(uf, 4) or 0) == (14, 0):
            saw_lvl = True
            break
    check(saw_lvl, "no 10117 frame with team level 14 / exp 0 for side reward")

    # Case 3001 publish uses evidence-pinned publish tasks and never starts unobserved 701xx tasks.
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
    check("70101" not in side5 and "70105" not in side5 and "70127" not in side5,
          "unobserved 701xx task auto-started by case publish")
    new_case_tasks = []
    for row in row3:
        for cmd, body in all_frames(row):
            if cmd != 10302:
                continue
            f = parse_fields(body)
            if (get_var_from(f, 2) or 0) == 1:
                td = get_bytes_from(f, 1) or b""
                new_case_tasks.append(get_var_from(parse_fields(td), 1))
    for tid in (70107, 70113, 70118, 70123, 70125):
        check(tid in new_case_tasks, f"case task {tid} missing from 10302 NEW burst")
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
    print(f"PASS: successor closure 25 -> wave; 11241201 reward +20 EXP; case 3001 exact publish tasks")


if __name__ == "__main__":
    main()

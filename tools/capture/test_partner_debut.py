#!/usr/bin/env python3
"""Protocol regression for Partner Debut (UpCharacterTrial activity 1008).

Covers:
  * 21701 lists official activity 1008 with feature_lock 17 and state 3;
  * 23200/23201 returns the four authored trial tasks 10601-10604;
  * 20202 enters trial dungeon 310001 with temp team 2001501 (23302) and
    10015 entry of map 203001001001 keeps that temp team;
  * 20208/20204 finishes the trial, advancing task 10601 via SubType 10
    dungeon count; 23202 claims reward 770002=20 + 14300002=3 once;
  * leaving for host map 100001001001 emits 23303 temp cleanup and 23300/23301
    returns an empty temp list.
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
from test_server_waits import Replay, cleanup_account, seed_progress, seed_prog  # noqa: E402

fv, fb = base.fv, base.fb


def read_prog(data_dir, account):
    return json.loads((Path(data_dir) / f"prog_{account}.json").read_text())


def fields_of(resp):
    return base.parse_fields(resp)


def fvar(resp, field):
    return base.get_var(resp, field)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41006)
    ap.add_argument("--http-port", type=int, default=8086)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    rp = Replay(args.port, Path(args.tools_exe), data_dir)
    stamp = str(int(time.time()))[-6:]
    acct = f"itesttrial{stamp}"
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    rid = base.role_id_for(acct)
    seed_progress(data_dir, acct, 11003, 0, finished=[[10001, 1], [11001, 1], [11002, 1]])
    seed_prog(data_dir, acct, wallet={"1": 0})
    login = base.login(acct)
    L = len(login)
    trial_map = 203001001001
    host_map = 100001001001
    reqs = login + [
        (21700, b""),
        (21704, fv(1, 1008)),
        (23200, fv(1, 1008)),
        (20202, fv(1, 310001) + fv(3, 1)),
        (10013, fv(1, rid) + fv(2, trial_map) + fv(3, 2) + fv(6, 1)),
        (10015, fv(1, rid) + fv(2, trial_map) + fv(3, 2)),
        (20208, fb(1, fv(1, 310001) + fv(2, 250401501))),
        (20204, fv(1, 310001) + fv(2, 1)),
        (23200, fv(1, 1008)),
        (23202, fv(1, 10601)),
        (23202, fv(1, 10601)),
        (10013, fv(1, rid) + fv(2, host_map) + fv(3, 0)),
        (10015, fv(1, rid) + fv(2, host_map) + fv(3, 0)),
        (23300, b""),
    ]
    rows = rp.run(acct, reqs)

    # 21701 contains activity 1008 with observed fields.
    r = rows[L]
    a1008 = None
    for c, b in r["decoded"]:
        if c == 21701:
            for f, w, inner in base.parse_fields(b):
                if f == 2 and w == 2:
                    for ff, ww, item in base.parse_fields(inner):
                        if ff == 1 and ww == 2 and base.get_var(item, 1) == 1008:
                            a1008 = {k: val for k, wt, val in base.parse_fields(item)}
    check(a1008 is not None, "21701 missing UpCharacterTrial activity 1008")
    if a1008:
        check(a1008.get(2) == 6, f"activity 1008 type: {a1008}")
        check(a1008.get(6) == 85, f"activity 1008 sort_id: {a1008}")
        check(a1008.get(17) == 17, f"activity 1008 feature_lock 17 missing: {a1008}")
        check(a1008.get(5) in (3, 4), f"activity 1008 should be visible/running: {a1008}")

    # 23201 initial tasks: 10601-10604, none progressed.
    r = rows[L + 2]
    tasks = {}
    for c, b in r["decoded"]:
        if c == 23201:
            for f, w, v in base.parse_fields(b):
                if f == 3 and w == 2:
                    tf = base.parse_fields(v)
                    tid = next((x for ff, ww, x in tf if ff == 1), 0)
                    tasks[tid] = {ff: x for ff, ww, x in tf}
    check(set(tasks) == {10601, 10602, 10603, 10604}, f"23201 tasks wrong: {sorted(tasks)}")
    check(tasks.get(10601, {}).get(2, 0) == 0, f"10601 should start at 0: {tasks.get(10601)}")

    # 20202 trial dungeon enter: result 0 and 23302 temp team pushed.
    r = rows[L + 3]
    reps = base.replies_of(r, 20203)
    check(bool(reps) and (fvar(reps[0], 1) or 0) == 0, f"20202 enter 310001 failed: {[fvar(x,1) for x in reps]}")
    check(any(c == 23302 for c, _ in r["decoded"]), "20202 did not push 23302 temp characters")
    entered_tmp = []
    for c, entry in r["decoded"]:
        if c == 23302:
            for f, w, v in base.parse_fields(entry):
                if f == 1 and w == 2:
                    inst = base.get_var(v, 1)
                    if inst:
                        entered_tmp.append(inst)
    check(len(entered_tmp) > 0, f"23302 temp ids empty: {entered_tmp}")

    # Entering the authored trial map must NOT delete the preloaded temp team.
    for idx, label in ((L + 4, "10013 trial map"), (L + 5, "10015 trial map")):
        cmds = [c for c, _ in rows[idx]["decoded"]]
        check(23303 not in cmds, f"{label} incorrectly deleted trial temp team: {cmds}")

    # 20208 battle start and 20204 finish.
    reps = base.replies_of(rows[L + 6], 20209)
    check(bool(reps), "20208 apply battle state missing 20209")
    reps = base.replies_of(rows[L + 7], 20205)
    check(bool(reps) and (fvar(reps[0], 1) or 0) == 0, f"20204 finish failed: {[fvar(x,1) for x in reps]}")

    # 23201 after finish: 10601 finished with progress 1.
    tasks = {}
    for c, b in rows[L + 8]["decoded"]:
        if c == 23201:
            for f, w, v in base.parse_fields(b):
                if f == 3 and w == 2:
                    tf = base.parse_fields(v)
                    tid = next((x for ff, ww, x in tf if ff == 1), 0)
                    tasks[tid] = {ff: x for ff, ww, x in tf}
    check(tasks.get(10601, {}).get(2) == 1 and tasks.get(10601, {}).get(3) == 1,
          f"10601 did not complete from dungeon 310001 finish: {tasks.get(10601)}")

    # First 23202 succeeds and grants authored rewards; repeat is rejected.
    reps = base.replies_of(rows[L + 9], 23203)
    check(bool(reps) and (fvar(reps[0], 1) or 0) == 0, f"23202 claim 10601 failed: {[fvar(x,1) for x in reps]}")
    reps2 = base.replies_of(rows[L + 10], 23203)
    check(bool(reps2) and (fvar(reps2[0], 1) or 0) != 0, "23202 duplicate claim must be rejected")
    rewarded = []
    if reps:
        for f, w, v in base.parse_fields(reps[0]):
            if f == 3 and w == 2:
                rewarded.append((base.get_var(v, 1), base.get_var(v, 2)))
    check(set(rewarded) == {(770002, 20), (14300002, 3)},
          f"23203 reward list wrong: {rewarded}")
    p = read_prog(data_dir, acct)
    check((p.get("activity") or {}).get("tasks", {}).get("1008", {}).get("claimed", []).count(10601) == 1,
          f"10601 claim not persisted: {p.get('activity')}")
    check(int((p.get("wallet") or {}).get("3", 0)) == 20,
          f"reward currency 770002=20 missing in wallet: {p.get('wallet')}")
    prog_items = json.loads((data_dir / f"progress_{acct}.json").read_text())
    bag = {i: c for i, c in prog_items.get("items", [])}
    check(bag.get(14300002, 0) == 3, f"reward item 14300002=3 missing in bag: {prog_items}")

    # Leaving trial map for host city emits 23303 cleanup with the trial temp ids.
    leave_rows = [rows[L + 11], rows[L + 12]]
    def read_packed_varints(buf):
        out = []
        i = 0
        while i < len(buf):
            val = 0
            shift = 0
            while True:
                byte = buf[i]; i += 1
                val |= (byte & 0x7f) << shift
                if not (byte & 0x80):
                    break
                shift += 7
            out.append(val)
        return out

    del_ids = []
    for leave in leave_rows:
        for c, entry in leave["decoded"]:
            if c == 23303:
                for f, w, v in base.parse_fields(entry):
                    if f == 1 and w == 2:
                        del_ids.extend(read_packed_varints(v))
                    elif f == 1 and w == 0:
                        del_ids.append(v)
    check(set(del_ids) & set(entered_tmp), f"leave did not send 23303 for trial temp ids: {del_ids} vs {entered_tmp}")
    reps = base.replies_of(rows[L + 13], 23301)
    check(bool(reps), "23300 temp list reply missing")
    if reps:
        entries = [v for f, w, v in base.parse_fields(reps[0]) if f == 2 and w == 2]
        check(len(entries) == 0, f"23301 temp list not empty after leaving trial map: {len(entries)}")

    cleanup_account(data_dir, acct)
    if failures:
        print("FAIL: Partner Debut / UpCharacterTrial protocol")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: Partner Debut activity 1008, trial dungeon progress/reward, temp team entry/cleanup")


if __name__ == "__main__":
    main()

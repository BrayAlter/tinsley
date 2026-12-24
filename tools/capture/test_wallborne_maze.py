#!/usr/bin/env python3
"""Wallborne Maze collection lifecycle regression test (Issue 3)."""
import argparse, json, os, sys, time
from pathlib import Path
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import test_server_waits as w
import test_integrated_gameplay as base
fv, fb, login = base.fv, base.fb, base.login
get_var, get_bytes, replies_of, parse_fields = base.get_var, base.get_bytes, base.replies_of, base.parse_fields
get_var_from = base.get_var_from


def children_of(row):
    out = []
    for b in replies_of(row, 20104):
        for e in get_bytes(b, 2):
            out.append((get_var(e, 1), get_var(e, 2)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002)
    ap.add_argument("--http-port", type=int, default=8082)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=os.environ.get(
        "TINSLEY_TOOLS_EXE", str(ROOT / "target" / "release" / "tinsley-tools.exe")))
    args = ap.parse_args()
    data = Path(args.data_dir)
    rp = w.Replay(args.port, Path(args.tools_exe), data)
    failures = []
    stamp = str(int(time.time()))[-6:]
    acct = f"itestmaze{stamp}"
    w.seed_progress(data, acct, 11002, 0, items=[])
    w.seed_prog(data, acct)

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def rewards_in(row):
        got = []
        for b in replies_of(row, 10217):
            if get_var(b, 3) == 12:
                for x in get_bytes(b, 1):
                    got.append((get_var(x, 1), get_var(x, 2)))
        return got

    rows = rp.run(acct, login(acct) + [(20102, fv(1, 102050) + fv(3, 1))])
    row = rows[-1]
    kids = children_of(row)
    check(len(kids) == 4, f"maze: fresh board did not spawn 4 children: {kids}")
    check(any(cfg == 12010 for _, cfg in kids), f"maze: reward ball child 12010 missing: {kids}")
    # Collect all four children.
    ops = [(20102, fv(1, uniq) + fv(3, 1)) for uniq, _ in kids]
    rows = rp.run(acct, login(acct) + ops)
    reward_rows = rows[-len(ops):]
    reward_total = {}
    for r in reward_rows:
        for iid, cnt in rewards_in(r):
            reward_total[iid] = reward_total.get(iid, 0) + cnt
    check(reward_total.get(770002, 0) == 10,
          f"maze: first ball reward wrong: {reward_total}")

    # After completion + relog list, the resettable maze is purged so it can spawn again.
    rows = rp.run(acct, login(acct) + [(20100, b"")])
    lst = replies_of(rows[-1], 20101)
    uniqs = [get_var(it, 1) for it in get_bytes(lst[0], 2)] if lst else []
    check(102050 not in uniqs, "maze: completed board still persisted as completed in 20101")
    check(not any(u in uniqs for u, _ in kids), "maze: destroyed children still returned in 20101")

    # Operate again: fresh children must spawn (movable ball restored).
    rows = rp.run(acct, login(acct) + [(20102, fv(1, 102050) + fv(3, 1))])
    kids2 = children_of(rows[-1])
    check(len(kids2) == 4, f"maze: replay board did not spawn 4 fresh children: {kids2}")
    check(all(u not in [k[0] for k in kids] for u, _ in kids2),
          f"maze: replay reused old child uniqs: {kids2}")
    # Collect reward child again: no duplicate reward (already claimed).
    op2 = next(((u, cfg) for u, cfg in kids2 if cfg == 12010), None)
    check(op2 is not None, f"maze: replay missing reward child 12010: {kids2}")
    if op2:
        rows = rp.run(acct, login(acct) + [(20102, fv(1, op2[0]) + fv(3, 1))])
        dup = rewards_in(rows[-1])
        check(not dup, f"maze: replay double-paid reward: {dup}")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        return 1
    print("PASS: wallborne maze lifecycle (fresh 4 children, reward once, completed board reset, replay spawns new children, no double pay)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

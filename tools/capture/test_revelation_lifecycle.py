#!/usr/bin/env python3
"""Revelation/gacha lifecycle regression test (Issue 1).

Checks the 10206 precious-award presentation, 10217 summary, 10721 result
ordering, reward extras, single and multi pulls, and the server-owned tutorial
wait completing in the same pull burst without extra currency deduction.

Known baseline limitation (documented, not weakened): `seed_tutorial` seeds
task 11002 directly at its final step 11002061. Entering that step runs the
retained provisional step-entry scripted unlock in `gateway.rs`
(`grant_step_scripted_characters`), which grants character 1004 and finishes
11002 on login before any 10720 pull. The honest pre-pull assertion below and
its dependent same-pull 11002-finish check therefore fail on baseline d364368
independently of the deterministic tutorial recruitment slice; they are kept
intact here, and the provisional path is not retired. The isolated
deterministic tutorial regression with a staged precondition lives in
`test_tutorial_recruitment.py`.
"""
import argparse
import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_server_waits as w
import test_integrated_gameplay as base

fv = base.fv
fb = base.fb
login = base.login
get_var = base.get_var
parse_fields = base.parse_fields
get_bytes_from = base.get_bytes_from
get_var_from = base.get_var_from


def parse_precious(body):
    f = parse_fields(body)
    source = get_var_from(f, 1) or 0
    items = []
    # repeated field 2: collect all length-delimited entries
    for num, wt, val in f:
        if num == 2 and wt == 2:
            e = parse_fields(val)
            entry = {
                "item_id": get_var_from(e, 1) or 0,
                "is_new": bool(get_var_from(e, 2) or 0),
                "repeat": [],
                "extra": [],
            }
            for en, ewt, ev in e:
                if en == 3 and ewt == 2:
                    cf = parse_fields(ev)
                    entry["repeat"].append((get_var_from(cf, 1), get_var_from(cf, 2)))
                if en == 4 and ewt == 2:
                    cf = parse_fields(ev)
                    entry["extra"].append((get_var_from(cf, 1), get_var_from(cf, 2)))
            items.append(entry)
    return source, items




def pool_states(rows):
    out = None
    for r in rows:
        for c, b in r.get("decoded", []):
            if c != 10723:
                continue
            states = []
            for f, wt, x in base.parse_fields(b):
                if f == 2 and wt == 2:
                    states.append((base.get_var(x, 2), base.get_var(x, 1) or 0))
            out = (states, base.get_var(b, 3), base.get_var(b, 4))
    return out

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002)
    ap.add_argument("--http-port", type=int, default=8082)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=os.environ.get(
        "TINSLEY_TOOLS_EXE", str(ROOT / "target" / "release" / "tinsley-tools.exe")))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    tasks = json.loads((data_dir / "tasks.json").read_text())
    rp = w.Replay(args.port, Path(args.tools_exe), data_dir)
    failures = []
    stamp = str(int(time.time()))[-6:]

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def seed_tutorial(acct, items):
        idx = tasks["tasks"]["11002"]["steps"].index("11002061")
        w.seed_progress(data_dir, acct, 11002, idx, finished=[[10001, 1], [11001, 1]],
                        items=items)
        p = w.read_progress(data_dir, acct)
        p["task"]["progress"] = [[1100206100, 1]]
        (data_dir / f"progress_{acct}.json").write_text(json.dumps(p))
        w.seed_roster(data_dir, acct, [1002, 1006])
        w.seed_prog(data_dir, acct)

    # --- Single pull tutorial: 10206 + automatic type-3 wait completion ---
    acct = f"itestrev{stamp}"
    seed_tutorial(acct, [[21100001, 5000]])
    rows = rp.run(acct, login(acct) + [(10722, b"")])
    check(not any(c == 10206 for r in rows for c, _ in r["decoded"]),
          "revelation: login emitted 10206 without a pull")
    ps_before = pool_states(rows)
    check(ps_before == ([(1001, 0), (1002, 1), (2001, 1), (3001, 1), (4001, 1)], 1, 1),
          f"revelation: pre-tutorial banner states mismatch official: {ps_before}")
    st = w.read_task_progress(data_dir, acct)
    # Known baseline limitation: the seeded final step 11002061 triggers the
    # provisional step-entry scripted unlock on login, so this pre-pull
    # conformance assertion fails on baseline d364368; keep it honest.
    check(st.get("step_idx") == tasks["tasks"]["11002"]["steps"].index("11002061"),
          f"revelation: tutorial advanced before pull: step_idx={st.get('step_idx')}")

    # One single pull validates the single-pull presentation shape.
    before = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    rows = rp.run(acct, login(acct) + [(10720, fv(1, 1001) + fv(3, 1798120000000)), (10722, b"")])
    pull_row = [r for r in rows if any(c == 10721 for c, _ in r.get("decoded", []))][-1]
    ps_after = pool_states(rows)
    check(ps_after == ([(1001, 0), (1002, 0), (2001, 0), (3001, 0), (4001, 0)], None, 1),
          f"revelation: post-tutorial banner states mismatch official: {ps_after}")
    decoded = pull_row["decoded"]
    cmds = [c for c, _ in decoded]
    check(10206 in cmds, "revelation: single pull missing 10206")
    check(10721 in cmds, "revelation: single pull missing 10721")
    p06 = [b for c, b in decoded if c == 10206]
    if p06:
        src, items = parse_precious(p06[0])
        check(src == 18, f"revelation: 10206 source wrong: {src}")
        check(len(items) == 1, f"revelation: single pull 10206 entries != 1: {items}")
        check(all(e["item_id"] != 0 for e in items), "revelation: 10206 zero item")
    check(cmds.index(10206) < cmds.index(10721), "revelation: 10206 not before 10721")
    if 10217 in cmds:
        check(cmds.index(10206) < cmds.index(10217), "revelation: 10206 not before 10217")
    after = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    check(after.get(21100001, 0) == before.get(21100001, 0) - 1,
          f"revelation: single pull cost mismatch before={before.get(21100001)} after={after.get(21100001)}")
    roster_single = json.loads((data_dir / f"progress_{acct}_chars.json").read_text())
    check(1004 in roster_single,
          f"revelation: first single pull on pool 1001 did not grant tutorial character 1004: {roster_single}")
    t = w.read_task_progress(data_dir, acct)
    check(any(tid == 11002 and ut == 2 for tid, _s, ut in base.task_updates(pull_row))
          or 11002 in ((w.read_progress(data_dir, acct).get("task") or {}).get("finished") or []),
          f"revelation: first single pull 1004 did not finish tutorial 11002: {t}")
    prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check(11002 in (prog.get("task_finish_claimed") or []),
          "revelation: tutorial finish not recorded in ledger after first single pull")

    # Use discounted ten-pulls (10 chances each) until character 1004 arrives;
    # this is also the tutorial's required ownership wait (1100206101).
    hit = 1004 in json.loads((data_dir / f"progress_{acct}_chars.json").read_text())
    pulls = 0
    for _ in range(160):
        if hit:
            break
        before = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
        rows = rp.run(acct, login(acct) + [(10720, fv(1, 4001) + fv(2, 1) + fv(3, 1798120000001))])
        pulls += 1
        pull_row = rows[-1]
        decoded = pull_row["decoded"]
        cmds = [c for c, _ in decoded]
        check(10206 in cmds, f"revelation: multi pull {pulls} missing 10206")
        check(10721 in cmds, f"revelation: multi pull {pulls} missing 10721")
        p06 = [b for c, b in decoded if c == 10206]
        if p06:
            src, items = parse_precious(p06[0])
            check(len(items) == 10, f"revelation: multi 10206 entries != 10: {len(items)}")
        check(cmds.index(10206) < cmds.index(10721),
              "revelation: multi 10206 not before 10721")
        after = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
        check(after.get(21100001, 0) == before.get(21100001, 0) - 8,
              f"revelation: multi cost mismatch before={before.get(21100001)} after={after.get(21100001)}")
        roster = json.loads((data_dir / f"progress_{acct}_chars.json").read_text())
        if 1004 in roster:
            hit = True
            t = w.read_task_progress(data_dir, acct)
            check(any(tid == 11002 and ut == 2 for tid, _s, ut in base.task_updates(pull_row))
                  or 11002 in (w.read_progress(data_dir, acct).get("task", {}).get("finished") or []),
                  f"revelation: owning character 1004 did not finish tutorial 11002: {t}")
            prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
            check(11002 in (prog.get("task_finish_claimed") or []),
                  "revelation: tutorial finish not recorded in ledger")
            break
        # This test exercises the gacha presentation, not the 50-draw daily
        # cap; reset the per-account daily counter so a bad roll streak does
        # not turn the 160-pull search into a flaky failure.
        pp = data_dir / f"prog_{acct}.json"
        if pp.exists():
            pr = json.loads(pp.read_text())
            g4001 = (pr.get("gacha") or {}).get("4001")
            if isinstance(g4001, dict):
                g4001["daily_draws"] = 0
                g4001["daily_key"] = ""
                pp.write_text(json.dumps(pr))
    check(hit, f"revelation: character 1004 not obtained after {pulls} multi pulls")

    # Reconnect must not duplicate 10206 or re-deduct currency.
    bag_before = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    rows = rp.run(acct, login(acct))
    check(not any(c == 10206 for r in rows for c, _ in r["decoded"]),
          "revelation: reconnect replayed 10206")
    bag_after = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    check(bag_before == bag_after, f"revelation: reconnect changed bag: {bag_before} -> {bag_after}")

    # --- Multi pull: 10 presentation entries, extras and repeat conversion ---
    acct = f"itestrevm{stamp}"
    w.seed_progress(data_dir, acct, 11002, tasks["tasks"]["11002"]["steps"].index("11002059"),
                    finished=[[10001, 1], [11001, 1]], items=[[21100001, 9]])
    w.seed_roster(data_dir, acct, [1002, 1006])
    w.seed_prog(data_dir, acct)
    # Official gating: the tutorial first single on 1001 unlocks the other
    # repertoire pools before the 4001 multi pull below.
    rows = rp.run(acct, login(acct) + [(10720, fv(1, 1001) + fv(3, 1798120000000))])
    check(1004 in json.loads((data_dir / f"progress_{acct}_chars.json").read_text()),
          "revelation multi-account: first 1001 single did not grant 1004")
    rows = rp.run(acct, login(acct) + [(10720, fv(1, 4001) + fv(2, 1) + fv(3, 1798120000001))])
    pull_row = rows[-1]
    decoded = pull_row["decoded"]
    cmds = [c for c, _ in decoded]
    p06 = [b for c, b in decoded if c == 10206]
    check(bool(p06), "revelation multi: missing 10206")
    if p06:
        src, items = parse_precious(p06[0])
        check(src == 18, f"revelation multi: source {src}")
        check(len(items) == 10, f"revelation multi: expected 10 entries, got {len(items)}")
        check(any(e["extra"] for e in items), "revelation multi: no extra_items on any entry")
        # Character extras use 21100003x3; motive extras use 21100006x15.
        for e in items:
            if e["extra"] and e["item_id"] in (11041003, 11041004, 11041006, 11041007,
                                               11051005, 11051008, 11051009, 11051016,
                                               11051010, 11051011, 11051014, 11051013):
                check((21100003, 3) in e["extra"],
                      f"revelation multi: char entry missing extra 21100003x3: {e}")
            if e["extra"] and 12000000 <= e["item_id"] < 13000000:
                check((21100006, 15) in e["extra"],
                      f"revelation multi: motive entry missing extra 21100006x15: {e}")
    check(10721 in cmds, "revelation multi: missing 10721")
    bag = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    check(bag.get(21100001, 0) == 0, f"revelation multi: cost not 8: {bag.get(21100001)}")
    check(not any(c == 10206 for r in rp.run(acct, login(acct)) for c, _ in r["decoded"]),
          "revelation multi: reconnect replayed 10206")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        return 1
    print(f"PASS: revelation lifecycle ({pulls} singles to tutorial character, 10206/10217/10721 ordering, multi extras, reconnect dedupe)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

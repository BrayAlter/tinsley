#!/usr/bin/env python3
"""Integration tests for Gate 4 mechanics: affinity 42/53, story letters, type 2.

Run against a local test server built from the same commit using an isolated
data directory copy:

  python tools/capture/test_gate4_mechanics.py --port 41002 --http-port 8082 \
      --data-dir <isolated data dir>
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

import test_server_waits as w  # noqa: E402
import test_integrated_gameplay as base  # noqa: E402

fv = base.fv
fb = base.fb
login = base.login
replies_of = base.replies_of
get_var = base.get_var
task_updates = base.task_updates
parse_fields = base.parse_fields
get_var_from = base.get_var_from
OWNED_BASE = 7_362_406_472_674_000_000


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

    def step_idx(tid, sid):
        return tasks["tasks"][str(tid)]["steps"].index(str(sid))

    # ------------------------------------------------------------------
    # Affinity 41012: step entry prepares quota once; gift satisfies type 42.
    # ------------------------------------------------------------------
    acct = f"itestgate4aff{stamp}"
    w.seed_progress(data_dir, acct, 41012, step_idx(41012, "41012003"),
                    finished=[[10001, 1], [11001, 1], [11002, 1], [11003, 1], [11005, 1]],
                    map_id=100001001001,
                    items=[[21900006, 1], [21900001, 1]])
    w.seed_roster(data_dir, acct, [1001, 1004])
    rp.run(acct, login(acct))
    qfile = data_dir / f"affinity_quest_{acct}.json"
    check(qfile.exists(), "affinity: quota store missing after step entry")
    q = json.loads(qfile.read_text()) if qfile.exists() else {}
    entry = (q.get("quotas") or {}).get("4101200300") or {}
    check(entry.get("prepared") is True and entry.get("remaining") == 1
          and entry.get("original_count") == 1,
          f"affinity: type53 quota not prepared once: {entry}")
    task_before = w.read_task_progress(data_dir, acct)
    check(task_before.get("step_idx") == step_idx(41012, "41012003"),
          f"affinity: step advanced before gift: {task_before}")
    prog_list = {int(a): int(c) for a, c in (task_before.get("progress") or [])}
    check(prog_list.get(4101200300) == 1,
          f"affinity: type53 progress not marked after preparation: {task_before}")

    gift = (22306, fv(1, OWNED_BASE + 1004)
            + fb(2, fv(1, 21900006) + fv(2, 1))
            + fb(2, fv(1, 21900001) + fv(2, 1)))
    rows = rp.run(acct, login(acct) + [gift])
    rsp = replies_of(rows[-1], 22307)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0,
          f"affinity: gift failed: {rsp[0].hex() if rsp else None}")
    upd = [(t, s) for t, s, _ in task_updates(rows[-1]) if t == 41012]
    check(any(s == 41012004 for _, s in upd),
          f"affinity: gift did not advance 41012 to 41012004: {upd}")
    q2 = json.loads(qfile.read_text())
    e2 = (q2.get("quotas") or {}).get("4101200300") or {}
    check(e2.get("remaining") == 0 and e2.get("consumed") == 1,
          f"affinity: quota not consumed by matching gift: {e2}")
    items_after = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    check(items_after.get(21900006, 0) == 0 and items_after.get(21900001, 0) == 0,
          f"affinity: gift items not consumed: {items_after}")
    # Reconnect must not recreate quota or advance again.
    rows = rp.run(acct, login(acct))
    upd_relog = [(t, s) for t, s, _ in w.task_updates_in(rows, 41012)]
    check(not upd_relog, f"affinity: reconnect emitted duplicate updates: {upd_relog}")
    check(json.loads(qfile.read_text()) == q2,
          "affinity: reconnect changed persisted quota")

    # ------------------------------------------------------------------
    # Story letters: Event=3 letter delivered once when task is active.
    # ------------------------------------------------------------------
    acct = f"itestgate4letter{stamp}"
    w.seed_progress(data_dir, acct, 41005, step_idx(41005, "41005009"),
                    finished=[[10001, 1], [11001, 1]])
    w.seed_roster(data_dir, acct, [1001, 1002])
    rows = rp.run(acct, login(acct))
    recv = [b for r in rows for b in replies_of(r, 23002)]
    ids = []
    for b in recv:
        f = parse_fields(b)
        ld = base.get_bytes_from(f, 1)
        if ld:
            ids.append(get_var_from(parse_fields(ld), 1))
    check(31150007 in ids, f"letters: 23002 for 31150007 not delivered on task receive: {ids}")
    lfile = data_dir / f"story_letters_{acct}.json"
    delivered = json.loads(lfile.read_text()).get("delivered", []) if lfile.exists() else []
    check(delivered.count(31150007) == 1,
          f"letters: delivered store wrong after first login: {delivered}")
    rows = rp.run(acct, login(acct))
    recv2 = [b for r in rows for b in replies_of(r, 23002)]
    check(not recv2, f"letters: reconnect re-delivered 23002: {len(recv2)}")
    delivered2 = json.loads(lfile.read_text()).get("delivered", [])
    check(delivered2 == delivered, f"letters: reconnect changed delivered store: {delivered2}")

    # ------------------------------------------------------------------
    # Type 2: atomic authored item-pair spend on client report.
    # ------------------------------------------------------------------
    acct = f"itestgate4type2{stamp}"
    t2_step = None
    for sid, s in tasks["steps"].items():
        if "3101704000" in (s.get("actions") or []):
            t2_step = sid
            break
    check(t2_step is not None, "type2: fixture step for 3101704000 missing")
    if t2_step:
        w.seed_progress(data_dir, acct, 31017, step_idx(31017, t2_step),
                        finished=[[10001, 1], [11001, 1]], items=[])
        w.seed_roster(data_dir, acct, [1001, 1002])
        rows = rp.run(acct, login(acct))
        # Login reward recovery may grant the prior step's authored items;
        # clear the bag so the hand-in starts genuinely without the cost.
        w.edit_progress(data_dir, acct, items=[])
        check(w.read_task_progress(data_dir, acct).get("step_idx") == step_idx(31017, t2_step),
              "type2: login advanced without interaction")
        rows = rp.run(acct, login(acct) + [(10303, fv(1, 3101704000) + fv(2, 1) + fv(3, 1))])
        echo = replies_of(rows[-1], 10304)
        check(bool(echo) and (get_var(echo[0], 1) or 0) == 1202,
              f"type2: missing items did not produce a barrier: {echo[-1].hex() if echo else None}")
        p = w.read_progress(data_dir, acct)
        check(p.get("task", {}).get("step_idx") == step_idx(31017, t2_step),
              f"type2: missing-items report advanced task: {p.get('task')}")
        # Now provide the authored item and report again.
        w.edit_progress(data_dir, acct, items=[[21400012, 1]])
        rows = rp.run(acct, login(acct) + [(10303, fv(1, 3101704000) + fv(2, 1) + fv(3, 1))])
        echo = replies_of(rows[-1], 10304)
        check(bool(echo) and (get_var(echo[0], 1) or 0) == 0,
              f"type2: owned item report did not complete action: {echo[-1].hex() if echo else None}")
        items_after = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
        check(items_after.get(21400012, 0) == 0,
              f"type2: authored item not spent atomically: {items_after}")
        check(w.read_task_progress(data_dir, acct).get("step_idx") != step_idx(31017, t2_step),
              "type2: task did not advance after spend")
        # Duplicate report must not deduct/advance again.
        rows = rp.run(acct, login(acct) + [(10303, fv(1, 3101704000) + fv(2, 1) + fv(3, 1))])
        items_dup = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
        check(items_dup.get(21400012, 0) == 0,
              f"type2: duplicate report changed bag: {items_dup}")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: gate4 mechanics (affinity 42/53 quota/gift, story letter Event=3 delivery, type 2 atomic item spend)")


if __name__ == "__main__":
    main()

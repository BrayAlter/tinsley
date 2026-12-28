#!/usr/bin/env python3
"""Dedicated integration tests for server-wait (server_target_type) 3, 6, 31, 41, 52.

Exercises the running tinsley-server over the real gate protocol via tinsley-tools
replay harness (same wire helpers as tools/capture/test_integrated_gameplay.py).

Coverage per type:
  * unsatisfied state does not advance/finish the waiting task
  * satisfied state advances/completes with 10304/10302 task frames
  * state persists across reconnect (relogin) and does not duplicate
  * duplicate client action report (10303) does not double-advance

Types / fixtures:
  3  ownership: bag item (21206013, task 31001 step 31001028) and auto-use
     character unlock (11041004 -> roster character 1004, task 11002 step 11002061)
  6  team_level >= server_param1 (999880100 threshold 16, official capture p16)
  31 map/NPC arrival using data/npcs.json:
     - NPC-only wait 1101200500 (npc 13020005 -> map 100001002001)
     - map+NPC arrival 1100901100 (map 100001001001, npc 12020016)
  41 letter reply 23005 for letter 31150007 option 5001 (task 41005 step 41005009)
  52 shop purchase 10402 shop 202 good 20100001 (task 11003 step 11003040)

Synthetic accounts use the itestwait prefix; saved files are written to --data-dir
(point it at an isolated copy of data/, e.g. copied under the scratch directory).
Never touches tester1..tester4.

Usage:
  python tools/capture/test_server_waits.py \
      --port 41002 --http-port 8082 \
      --data-dir <USER_HOME>/AppData/Local/hermes/cache/scratch/tinsley-w2-data \
      [--tools-exe target/release/tinsley-tools.exe]
"""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_integrated_gameplay as base  # noqa: E402

vi = base.vi
fv = base.fv
fb = base.fb
role_id_for = base.role_id_for
parse_fields = base.parse_fields
get_var = base.get_var
get_bytes = base.get_bytes
get_bytes_from = base.get_bytes_from
get_var_from = base.get_var_from
replies_of = base.replies_of
task_updates = base.task_updates


class Replay:
    def __init__(self, port, tools_exe, data_dir, wait_ms=80):
        self.port = port
        self.exe = Path(tools_exe)
        self.data_dir = Path(data_dir)
        self.wait_ms = int(wait_ms)

    def run(self, account, reqs, password=None):
        req_path = self.data_dir / f"itestwait_{account}.jsonl"
        out_path = self.data_dir / f"itestwait_{account}_out.jsonl"
        with open(req_path, "w") as f:
            for cmd, body in reqs:
                f.write(json.dumps({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()}) + "\n")
        cmd = [
            str(self.exe), "replay", "--capture", str(req_path),
            "--out", str(out_path), "--account", account,
            "--host", "127.0.0.1", "--port", str(self.port),
            "--wait-ms", str(self.wait_ms),
        ]
        env = os.environ.copy()
        # DB-mode login only: the password is passed via a dedicated child
        # environment variable and read by tinsley-tools replay itself. It is
        # never placed in argv, the capture file, output, or logs.
        if password is not None:
            env["TINSLEY_REPLAY_PASSWORD"] = password
            cmd += ["--password-env", "TINSLEY_REPLAY_PASSWORD"]
        proc = subprocess.run(
            cmd,
            cwd=str(ROOT), env=env, capture_output=True, text=True,
        )
        if proc.returncode != 0:
            # Sanitise the child environment value so a password can never be
            # echoed through a failure path.
            out = (proc.stdout or "").replace(password, "***") if password else (proc.stdout or "")
            err = (proc.stderr or "").replace(password, "***") if password else (proc.stderr or "")
            print(out)
            print(err, file=sys.stderr)
            raise SystemExit(f"replay failed for {account}")
        rows = [json.loads(line) for line in open(out_path)]
        for r in rows:
            r["decoded"] = [(x["cmd"], bytes.fromhex(x["body"])) for x in r["replies"]]
        return rows


def seed_progress(data_dir, account, task_id, step_idx, task_type=1, finished=None, map_id=101001001001, items=None):
    rid = role_id_for(account)
    p = {
        "role_id": rid,
        "gender": 1,
        "role_name": "Tester",
        "second_role_name": "Partner",
        "named": True,
        "map_id": map_id,
        "task": {
            "task_id": task_id,
            "task_type": task_type,
            "step_idx": step_idx,
            "progress": [],
            "finished": finished if finished is not None else [[10001, 1], [11001, 1]],
        },
        "items": items if items is not None else [],
    }
    (data_dir / f"progress_{account}.json").write_text(json.dumps(p))


def seed_roster(data_dir, account, chars):
    (data_dir / f"progress_{account}_chars.json").write_text(json.dumps(chars))


def seed_prog(data_dir, account, **fields):
    doc = {"migrated": 2}
    doc.update(fields)
    (data_dir / f"prog_{account}.json").write_text(json.dumps(doc))


def read_progress(data_dir, account):
    return json.loads((data_dir / f"progress_{account}.json").read_text())


def read_task_progress(data_dir, account):
    p = read_progress(data_dir, account)
    return p.get("task") or {}


def read_prog(data_dir, account):
    return json.loads((data_dir / f"prog_{account}.json").read_text())


def edit_prog(data_dir, account, **fields):
    doc = read_prog(data_dir, account)
    doc.update(fields)
    (data_dir / f"prog_{account}.json").write_text(json.dumps(doc))


def edit_progress(data_dir, account, **fields):
    doc = read_progress(data_dir, account)
    doc.update(fields)
    (data_dir / f"progress_{account}.json").write_text(json.dumps(doc))


def task_updates_in(rows, task_id=None):
    out = []
    for row in rows:
        for t, s, u in task_updates(row):
            if task_id is None or t == task_id:
                out.append((t, s, u))
    return out


def action_echoes(rows, action_id):
    out = []
    for row in rows:
        for b in replies_of(row, 10303 + 1):
            if get_var(b, 2) == action_id:
                out.append((get_var(b, 1) or 0, get_var(b, 3) or 0))
    return out


def raw_action_echoes(row):
    return [(get_var(b, 2), get_var(b, 3)) for b in replies_of(row, 10304)]


def cleanup_account(data_dir, account):
    for p in list(Path(data_dir).glob(f"*{account}*")):
        try:
            p.unlink()
        except OSError:
            pass


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002, help="gateway port of the running test server")
    ap.add_argument("--http-port", type=int, default=8082, help="HTTP directory port of the test server")
    ap.add_argument("--data-dir", default=str(ROOT / "data"), help="TINSLEY_DATA_DIR of the running test server")
    ap.add_argument("--tools-exe", default=os.environ.get("TINSLEY_TOOLS_EXE", str(ROOT / "target" / "release" / "tinsley-tools.exe")))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    if not (data_dir / "tasks.json").exists():
        raise SystemExit(f"data dir missing tasks.json: {data_dir}")
    if not (data_dir / "npcs.json").exists():
        raise SystemExit(f"data dir missing npcs.json: {data_dir}")
    tools_exe = Path(args.tools_exe)
    if not tools_exe.exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {tools_exe}")

    rp = Replay(args.port, tools_exe, data_dir)
    failures = []
    accounts = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    stamp = str(int(time.time()))[-6:]
    L = len(base.login("probe"))  # number of login requests

    def new_account(tag):
        acct = f"itestwait{tag}{stamp}"
        accounts.append(acct)
        return acct

    def login_run(acct, extra=None):
        return rp.run(acct, base.login(acct) + (extra or []))

    def no_advance_login(acct, tid, seed_step, action_id, label):
        rows = login_run(acct)
        upd = task_updates_in(rows, tid)
        check(not upd, f"{label}: unsatisfied login emitted task updates for {tid}: {upd}")
        check(not action_echoes(rows, action_id), f"{label}: unsatisfied login echoed server action {action_id}")
        t = read_task_progress(data_dir, acct)
        check(t.get("task_id") == tid and t.get("step_idx") == seed_step,
              f"{label}: unsatisfied login changed persisted task: {t}")

    def duplicate_report_no_double(acct, tid, action_id, label):
        before = read_task_progress(data_dir, acct)
        rows = login_run(acct, [(10303, fv(1, action_id) + fv(2, 1) + fv(3, 1))])
        act_row = rows[L]
        upd = task_updates_in([act_row], tid)
        has_progress_ntf = any(u != 3 for _, _, u in upd)
        check(not has_progress_ntf,
              f"{label}: duplicate 10303 for completed action {action_id} double-advanced task {tid}: {upd}")
        after = read_task_progress(data_dir, acct)
        check(before == after,
              f"{label}: duplicate 10303 changed persisted task: before={before} after={after}")

    def reconnect_persists(acct, tid, expected_step_idx=None, expect_finished=None, label=""):
        before = read_task_progress(data_dir, acct)
        rows = login_run(acct)
        upd = task_updates_in(rows, tid)
        check(not upd, f"{label}: reconnect emitted duplicate task updates for {tid}: {upd}")
        after = read_task_progress(data_dir, acct)
        check(before == after,
              f"{label}: reconnect changed persisted task: before={before} after={after}")
        if expected_step_idx is not None:
            check(after.get("step_idx") == expected_step_idx,
                  f"{label}: persisted step_idx expected {expected_step_idx}: {after}")
        if expect_finished is not None:
            fin = [t for t, _ in (after.get("finished") or [])]
            check(expect_finished in fin, f"{label}: task {expect_finished} not persisted finished: {fin}")

    def load_tasks():
        return json.loads((data_dir / "tasks.json").read_text())

    doc = load_tasks()

    def step_index(tid, sid):
        return doc["tasks"][str(tid)]["steps"].index(str(sid))

    # =====================================================================
    # Type 3a: ownership via bag item 21206013 (task 31001 step 31001028)
    # =====================================================================
    label = "type3-bag"
    acct = new_account("t3bag")
    sid, aid, tid = "31001028", 3100102800, 31001
    idx = step_index(tid, sid)
    next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
    seed_progress(data_dir, acct, tid, idx)
    seed_prog(data_dir, acct)
    no_advance_login(acct, tid, idx, aid, label)
    # Satisfied: own one bag item 21206013.
    edit_progress(data_dir, acct, items=[[21206013, 1]])
    rows = login_run(acct)
    upd = task_updates_in(rows, tid)
    check(any(s == int(next_sid) for _, s, _ in upd),
          f"{label}: satisfied login did not advance {tid} to step {next_sid}: {upd}")
    check(bool(action_echoes(rows, aid)),
          f"{label}: satisfied login missing 10304 echo for action {aid}")
    t = read_task_progress(data_dir, acct)
    check(t.get("step_idx") == idx + 1, f"{label}: persisted step_idx expected {idx + 1}: {t}")
    reconnect_persists(acct, tid, expected_step_idx=idx + 1, label=label)
    duplicate_report_no_double(acct, tid, aid, label)

    # =====================================================================
    # Type 3b: auto-use character unlock item 11041004 -> roster char 1004
    #          (task 11002 last step 11002061 action 1100206101)
    # =====================================================================
    label = "type3-char"
    acct = new_account("t3char")
    sid, aid, tid = "11002061", 1100206101, 11002
    idx = step_index(tid, sid)
    seed_progress(data_dir, acct, tid, idx)
    seed_prog(data_dir, acct)
    seed_roster(data_dir, acct, [1001])  # no 1004 yet
    # Even with the auto-use item sitting in the bag, unscoped roster means unsatisfied.
    edit_progress(data_dir, acct, items=[[11041004, 1]])
    no_advance_login(acct, tid, idx, aid, label)
    # Satisfied: character 1004 is owned after auto-use unlock.
    seed_roster(data_dir, acct, [1001, 1004])
    rows = login_run(acct)
    upd = task_updates_in(rows, tid)
    check(any(u == 2 for _, _, u in upd),
          f"{label}: satisfied login did not FINISH {tid}: {upd}")
    check(bool(action_echoes(rows, aid)),
          f"{label}: satisfied login missing 10304 echo for action {aid}")
    t = read_task_progress(data_dir, acct)
    fin = [x for x, _ in (t.get("finished") or [])]
    check(tid in fin, f"{label}: task {tid} not persisted finished: {fin}")
    reconnect_persists(acct, tid, expect_finished=tid, label=label)
    duplicate_report_no_double(acct, tid, aid, label)

    # =====================================================================
    # Type 6: team level threshold 16 (task 99988 step 9998801 action 999880100)
    # =====================================================================
    label = "type6-teamlevel"
    acct = new_account("t6")
    sid, aid, tid = "9998801", 999880100, 99988
    idx = step_index(tid, sid)
    seed_progress(data_dir, acct, tid, idx)
    seed_prog(data_dir, acct, team_level=15)
    no_advance_login(acct, tid, idx, aid, label)
    edit_prog(data_dir, acct, team_level=16)
    rows = login_run(acct)
    upd = task_updates_in(rows, tid)
    check(any(u == 2 for _, _, u in upd),
          f"{label}: team_level 16 did not FINISH {tid} (threshold 16): {upd}")
    check(bool(action_echoes(rows, aid)),
          f"{label}: satisfied login missing 10304 echo for action {aid}")
    t = read_task_progress(data_dir, acct)
    fin = [x for x, _ in (t.get("finished") or [])]
    check(tid in fin, f"{label}: task {tid} not persisted finished: {fin}")
    reconnect_persists(acct, tid, expect_finished=tid, label=label)
    duplicate_report_no_double(acct, tid, aid, label)

    # =====================================================================
    # Type 31a: NPC-only arrival using npcs.json
    #           action 1101200500 p1='' p2=13020005 -> npc map 100001002001
    # =====================================================================
    label = "type31-npc"
    acct = new_account("t31npc")
    sid, aid, tid = "11012005", 1101200500, 11012
    idx = step_index(tid, sid)
    next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
    npcs = json.loads((data_dir / "npcs.json").read_text())["npcs"]
    npc_map = next(int(n["map_id"]) for n in npcs if int(n["id"]) == 13020005)
    check(npc_map == 100001002001,
          f"{label}: fixture npcs.json expected 13020005 on 100001002001, got {npc_map}")
    seed_progress(data_dir, acct, tid, idx, map_id=101001001001)
    seed_prog(data_dir, acct)
    no_advance_login(acct, tid, idx, aid, label)
    edit_progress(data_dir, acct, map_id=npc_map)
    rows = login_run(acct)
    upd = task_updates_in(rows, tid)
    check(any(s == int(next_sid) for _, s, _ in upd),
          f"{label}: login on NPC map {npc_map} did not advance {tid} to {next_sid}: {upd}")
    check(bool(action_echoes(rows, aid)),
          f"{label}: satisfied login missing 10304 echo for action {aid}")
    t = read_task_progress(data_dir, acct)
    check(t.get("step_idx") == idx + 1, f"{label}: persisted step_idx expected {idx + 1}: {t}")
    reconnect_persists(acct, tid, expected_step_idx=idx + 1, label=label)
    duplicate_report_no_double(acct, tid, aid, label)

    # =====================================================================
    # Type 31b: map+NPC arrival action 1100901100 (p1=100001001001, p2=12020016)
    #           completed by real 10013/10015 arrival on that map.
    # =====================================================================
    label = "type31-map"
    acct = new_account("t31map")
    sid, aid, tid = "11009011", 1100901100, 11009
    idx = step_index(tid, sid)
    next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
    seed_progress(data_dir, acct, tid, idx, map_id=101001001001)
    seed_prog(data_dir, acct)
    no_advance_login(acct, tid, idx, aid, label)
    rid = role_id_for(acct)
    rows = login_run(acct, [
        (10013, fv(1, rid) + fv(2, 100001001001) + fv(3, 0)),
        (10015, fv(1, rid) + fv(2, 100001001001) + fv(3, 0)),
    ])
    enter_rows = rows[L:]
    upd = task_updates_in(enter_rows, tid)
    check(any(s == int(next_sid) for _, s, _ in upd),
          f"{label}: map arrival 100001001001 did not advance {tid} to {next_sid}: {upd}")
    check(bool(action_echoes(enter_rows, aid)),
          f"{label}: map arrival missing 10304 echo for action {aid}")
    t = read_task_progress(data_dir, acct)
    check(t.get("step_idx") == idx + 1, f"{label}: persisted step_idx expected {idx + 1}: {t}")
    reconnect_persists(acct, tid, expected_step_idx=idx + 1, label=label)
    duplicate_report_no_double(acct, tid, aid, label)

    # =====================================================================
    # Type 41: letter reply (task 41005 step 41005009 action 4100500900,
    #          letter 31150007 option 5001)
    # =====================================================================
    label = "type41-letter"
    acct = new_account("t41")
    sid, aid, tid = "41005009", 4100500900, 41005
    idx = step_index(tid, sid)
    next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
    seed_progress(data_dir, acct, tid, idx)
    seed_prog(data_dir, acct)
    no_advance_login(acct, tid, idx, aid, label)
    # Wrong letter reply (valid letter 31150008/option 6001) must not satisfy.
    rows = login_run(acct, [(23005, fv(1, 31150008) + fv(2, 6001))])
    rsp = replies_of(rows[L], 23006)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) != 0,
          f"{label}: wrong-letter reply 31150008/6001 was not rejected: {rsp[0].hex() if rsp else None}")
    upd = task_updates_in([rows[L]], tid)
    check(not upd, f"{label}: unrelated letter reply advanced {tid}: {upd}")
    check(read_task_progress(data_dir, acct).get("step_idx") == idx,
          f"{label}: unrelated letter reply changed persisted step")
    # Target reply 31150007 / option 5001. Official mitm-1797997335 emits
    # 10302 41005001 (action 4100500900) in the 23005 response.
    rows = login_run(acct, [(23005, fv(1, 31150007) + fv(2, 5001))])
    rsp = replies_of(rows[L], 23006)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == 31150007,
          f"{label}: target reply 31150007/5001 failed: {rsp[0].hex() if rsp else None}")
    upd = task_updates_in([rows[L]], tid)
    echo = action_echoes([rows[L]], aid)
    check(any(s == int(next_sid) for _, s, _ in upd),
          f"{label}: 23005 reply 31150007/5001 did not emit 10302 advance {tid}->{next_sid} in same response: {upd}")
    check(bool(echo),
          f"{label}: 23005 reply 31150007/5001 did not emit 10304 echo for action {aid} in same response")
    t = read_task_progress(data_dir, acct)
    if t.get("step_idx") != idx + 1:
        # Report whether the persisted wait advances on the next login instead.
        rows_relog = login_run(acct)
        upd_relog = task_updates_in(rows_relog, tid)
        print(f"[diagnostic] {label}: relog after reply task updates: {upd_relog}; "
              f"progress task: {read_task_progress(data_dir, acct)}")
        t = read_task_progress(data_dir, acct)
        check(t.get("step_idx") == idx + 1,
              f"{label}: wait state neither advanced on reply nor on relog: {t}")
    if t.get("step_idx") == idx + 1:
        reconnect_persists(acct, tid, expected_step_idx=idx + 1, label=label)
        # Duplicate letter reply and duplicate client report must not double-advance.
        before = read_task_progress(data_dir, acct)
        rows = login_run(acct, [(23005, fv(1, 31150007) + fv(2, 5001))])
        check(not task_updates_in(rows[L:], tid),
              f"{label}: duplicate letter reply re-emitted task advance: {task_updates_in(rows[L:], tid)}")
        check(read_task_progress(data_dir, acct) == before,
              f"{label}: duplicate letter reply changed persisted task")
        duplicate_report_no_double(acct, tid, aid, label)
    else:
        # Pending wait after reply: duplicate reply must not advance and must not
        # be marked satisfied until a login/report processes it.
        before = read_task_progress(data_dir, acct)
        rows = login_run(acct, [(23005, fv(1, 31150007) + fv(2, 5001))])
        dup_upd = task_updates_in([rows[L]], tid)
        check(not dup_upd, f"{label}: duplicate reply advanced pending wait unexpectedly: {dup_upd}")
        check(read_task_progress(data_dir, acct) == before,
              f"{label}: duplicate reply changed persisted task while pending")

    # =====================================================================
    # Type 52: shop purchase 10402 shop 202 good 20100001
    #          (task 11003 step 11003040 action 1100304000)
    # =====================================================================
    label = "type52-shop"
    acct = new_account("t52")
    sid, aid, tid = "11003040", 1100304000, 11003
    idx = step_index(tid, sid)
    next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
    seed_progress(data_dir, acct, tid, idx)
    seed_prog(data_dir, acct, wallet={"1": 5000})
    no_advance_login(acct, tid, idx, aid, label)
    buy_body = fv(1, 202) + fb(2, fv(1, 20100001) + fv(2, 1))
    rows = login_run(acct, [(10402, buy_body)])
    buy_row = rows[L]
    rsp = replies_of(buy_row, 10403)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == 202,
          f"{label}: shop 202 buy 20100001 failed: {rsp[0].hex() if rsp else None}")
    upd = task_updates_in([buy_row], tid)
    check(any(s == int(next_sid) for _, s, _ in upd),
          f"{label}: shop buy did not advance {tid}->{next_sid}: {upd}")
    check(bool(action_echoes([buy_row], aid)),
          f"{label}: shop buy missing 10304 echo for action {aid}")
    t = read_task_progress(data_dir, acct)
    check(t.get("step_idx") == idx + 1, f"{label}: persisted step_idx expected {idx + 1}: {t}")
    prog = read_prog(data_dir, acct)
    check((prog.get("shop_purchases") or {}).get("202") == 1,
          f"{label}: shop_purchases not persisted: {prog.get('shop_purchases')}")
    bag = {i: c for i, c in read_progress(data_dir, acct).get("items", [])}
    check(bag.get(21207001, 0) >= 1, f"{label}: shop 202 good 20100001 item 21207001 not granted: {bag}")
    check((prog.get("wallet") or {}).get("1") == 4000,
          f"{label}: shop 202 good 20100001 price 1000 not charged: {prog.get('wallet')}")
    reconnect_persists(acct, tid, expected_step_idx=idx + 1, label=label)
    # Duplicate client report and duplicate shop buy must not double-advance.
    duplicate_report_no_double(acct, tid, aid, label)
    before = read_task_progress(data_dir, acct)
    rows = login_run(acct, [(10402, buy_body)])
    check(not task_updates_in([rows[L]], tid),
          f"{label}: duplicate shop buy re-emitted task advance: {task_updates_in([rows[L]], tid)}")
    check(read_task_progress(data_dir, acct) == before,
          f"{label}: duplicate shop buy changed progressed task")

    # cleanup only our synthetic accounts
    for a in accounts:
        cleanup_account(data_dir, a)

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(
        f"PASS: server-wait types 3,6,31,41,52 satisfied/unsatisfied/persistence/dedupe "
        f"across {len(accounts)} itestwait accounts against gate port {args.port}"
    )


if __name__ == "__main__":
    main()

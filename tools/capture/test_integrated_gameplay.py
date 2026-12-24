#!/usr/bin/env python3
"""Integrated gameplay regression tests for the official-gameplay-systems slice.

These tests run synthetic client sessions through tinsley-tools' replay harness
against the running private server (default 127.0.0.1:41000) and verify the
actual server responses and persisted account state for:

  * guide completion rewards (10217 source 34 / 1 Reactor Crystal) and dedupe
  * achievement claim rewards (10217 source 16) and duplicate claim rejection
  * feature unlock notifications (10913) at the Lorin step, plus newcomer 10206
  * map ready notifications (10017) savepoints / born type on map transitions
  * Lost-in-Thoughts map task 91001: auto map-enter step, actions, exit,
    main task 11002 action 1100200900 and advancement to step 11002027
  * collection containers (templates 200/201/301): spawn 4 group children,
    world persistence, child reward once, chest rewards, duplicate prevention
  * friend setting response 24035 is a valid submessage (no Lua decode error)

Usage:
  python tools/capture/test_integrated_gameplay.py [--port 41000]
Env: server must be running with TINSLEY_DATA_DIR=<repo>/data.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def vi(n):
    out = bytearray()
    n = int(n) & ((1 << 64) - 1)
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def fv(num, val):
    return vi(num << 3) + vi(val)


def fb(num, b):
    if isinstance(b, str):
        b = b.encode()
    return vi((num << 3) | 2) + vi(len(b)) + b


def role_id_for(account: str) -> int:
    h = 0xCBF29CE484222325
    for b in account.encode():
        h ^= b
        h = (h * 0x100000001B3) & ((1 << 64) - 1)
    return 1_000_000_000 + (h % 3_000_000_000)


def parse_fields(b):
    """Minimal protobuf field parser -> list of (field, wire, value)."""
    out = []
    i = 0
    while i < len(b):
        tag = 0
        shift = 0
        while True:
            x = b[i]
            i += 1
            tag |= (x & 0x7F) << shift
            shift += 7
            if not (x & 0x80):
                break
        f, wt = tag >> 3, tag & 7
        if wt == 0:
            v = 0
            shift = 0
            while True:
                x = b[i]
                i += 1
                v |= (x & 0x7F) << shift
                shift += 7
                if not (x & 0x80):
                    break
            out.append((f, 0, v))
        elif wt == 2:
            ln = 0
            shift = 0
            while True:
                x = b[i]
                i += 1
                ln |= (x & 0x7F) << shift
                shift += 7
                if not (x & 0x80):
                    break
            out.append((f, 2, b[i:i + ln]))
            i += ln
        elif wt == 1:
            out.append((f, 1, b[i:i + 8]))
            i += 8
        elif wt == 5:
            out.append((f, 5, b[i:i + 4]))
            i += 4
        else:
            break
    return out


def get_var(b, num, default=None):
    for f, wt, v in parse_fields(b):
        if f == num and wt == 0:
            return v
    return default


def get_bytes(b, num):
    return [v for f, wt, v in parse_fields(b) if f == num and wt == 2]


def snapshot_tasks(body):
    """Map task_id -> current step_id from a 10016 task_data snapshot."""
    out = {}
    pb = get_bytes(body, 9)
    pdata = pb[0] if pb else b""
    for raw_td in get_bytes(pdata, 2):
        st_parts = get_bytes(raw_td, 3)
        if st_parts:
            st = parse_fields(st_parts[0])
            out[get_var(raw_td, 1)] = get_var_from(st, 1)
    return out


def task_updates(row):
    """List of (task_id, step_id, update_type) from 10302 replies."""
    out = []
    for b in replies_of(row, 10302):
        f = parse_fields(b)
        td = parse_fields(get_bytes_from(f, 1))
        st = parse_fields(get_bytes_from(td, 3))
        out.append((get_var_from(td, 1), get_var_from(st, 1), get_var(b, 2) or 0))
    return out


def task_update_actions(row):
    """List of (task_id, step_id, [(action_id, progress)]) from 10302 replies."""
    out = []
    for b in replies_of(row, 10302):
        f = parse_fields(b)
        td = parse_fields(get_bytes_from(f, 1))
        st = parse_fields(get_bytes_from(td, 3))
        acts = []
        for fnum, wt, ab in st:
            if fnum != 2 or wt != 2:
                continue
            af = parse_fields(ab)
            acts.append((get_var_from(af, 1), get_var_from(af, 2) or 0))
        out.append((get_var_from(td, 1), get_var_from(st, 1), acts))
    return out


def unpack_varints(b):
    out = []
    i = 0
    while i < len(b):
        v = 0
        shift = 0
        while True:
            x = b[i]
            i += 1
            v |= (x & 0x7F) << shift
            shift += 7
            if not (x & 0x80):
                break
        out.append(v)
    return out


class Replay:
    def __init__(self, port, data_dir=None, tools_exe=None):
        self.port = port
        self.data_dir = Path(data_dir) if data_dir else ROOT / "data"
        self.exe = Path(tools_exe) if tools_exe else ROOT / "target" / "release" / "tinsley-tools.exe"

    def run(self, account, reqs):
        work = self.data_dir
        req_path = work / f"itest_{account}.jsonl"
        out_path = work / f"itest_{account}_out.jsonl"
        with open(req_path, "w") as f:
            for cmd, body in reqs:
                f.write(json.dumps({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()}) + "\n")
        proc = subprocess.run(
            [
                str(self.exe), "replay", "--capture", str(req_path),
                "--out", str(out_path), "--account", account,
                "--host", "127.0.0.1", "--port", str(self.port), "--wait-ms", "60",
            ],
            cwd=str(ROOT), capture_output=True, text=True,
        )
        if proc.returncode != 0:
            print(proc.stdout)
            print(proc.stderr, file=sys.stderr)
            raise SystemExit(f"replay failed for {account}")
        rows = [json.loads(line) for line in open(out_path)]
        for r in rows:
            r["decoded"] = [(x["cmd"], bytes.fromhex(x["body"])) for x in r["replies"]]
        return rows


def login(account):
    rid = role_id_for(account)
    return [
        (10001, fb(1, account)),
        (10007, fv(1, rid)),
        (10101, b""),
        (10300, b""),
        (10910, b""),
    ]


def replies_of(row, cmd):
    return [b for c, b in row["decoded"] if c == cmd]


def seed_progress(data_dir, account, **overrides):
    rid = role_id_for(account)
    p = {
        "role_id": rid,
        "gender": 1,
        "role_name": "Tester",
        "second_role_name": "Partner",
        "named": True,
        "map_id": 101001001001,
        "task": {
            "task_id": 11002,
            "task_type": 1,
            "step_idx": 7,
            "progress": [],
            "finished": [[10001, 1], [11001, 1]],
        },
        "items": [],
    }
    p.update(overrides)
    (data_dir / f"progress_{account}.json").write_text(json.dumps(p))


def seed_world(data_dir, account, savepoints, current, teleports):
    (data_dir / f"world_{account}.json").write_text(
        json.dumps({"savepoints": savepoints, "current_savepoint": current, "teleports": teleports})
    )


def cleanup(data_dir, account):
    for pat in [
        f"progress_{account}.json", f"prog_{account}.json", f"roster_{account}.json",
        f"guide_{account}.json", f"ach_{account}.json", f"world_{account}.json",
        f"collect_{account}.json", f"itest_{account}.jsonl", f"itest_{account}_out.jsonl",
        f"wallet_{account}.json", f"unlock_read_{account}.json",
    ]:
        try:
            (data_dir / pat).unlink()
        except FileNotFoundError:
            pass


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41000)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    stamp = str(int(time.time()))[-6:]
    rp = Replay(args.port, args.data_dir, args.tools_exe)
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    accounts = []

    # --- 1. guide reward + dedupe + relog ---------------------------------
    acct = f"itestguide{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11002, "task_type": 1, "step_idx": 8,
                                       "progress": [], "finished": [[10001, 1], [11001, 1]]})
    reqs = login(acct) + [
        (22404, b""),
        (22402, fv(1, 1002)),
        (22402, fv(1, 1002)),
        (22402, fv(1, 1001)),
    ]
    rows = rp.run(acct, reqs)
    first = rows[6]
    second = rows[7]
    third = rows[8]
    rewards = []
    for b in replies_of(first, 10217):
        if get_var(b, 3) == 34:
            for xb in get_bytes(b, 1):
                x = parse_fields(xb)
                rewards.append([(get_var_from(x, 1), get_var_from(x, 2))])
    check(any((770002, 1) in r for r in rewards), f"guide 1002 missing crystal reward: {rewards}")
    money = [(get_var(b, 2), get_var(b, 3)) for b in replies_of(first, 10404)]
    check(any(t == 3 and amt and amt >= 1 for t, amt in money), f"guide reward money update missing: {money}")
    check(not any(get_var(b, 3) == 34 for b in replies_of(second, 10217)), "guide 1002 rewarded twice")
    check(not any(get_var(b, 3) == 34 for b in replies_of(third, 10217)), "guide 1001 wrongly rewarded")
    # relog: guide remains rewarded
    rows = rp.run(acct, login(acct) + [(22402, fv(1, 1002))])
    last = rows[-1]
    check(not any(get_var(b, 3) == 34 for b in replies_of(last, 10217)), "guide reward not persisted across relog")

    # --- 2. achievement claim + duplicate rejection ----------------------
    acct = f"itestach{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    (data_dir / f"ach_{acct}.json").write_text(json.dumps({
        "claimed": [], "claimed_groups": [], "completed": [10101],
        "finish_time": {"10101": int(time.time() * 1000)}, "progress": {"10101": 1},
    }))
    claim_req = fb(1, vi(10101))
    rows = rp.run(acct, login(acct) + [(20450, b""), (20452, claim_req), (20452, claim_req)])
    check(not any(get_var(b, 3) == 16 for r in rows[:-2] for b in replies_of(r, 10217)),
          "achievement reward must be manual: 10217 source 16 sent before 20452 claim")
    first_claim = rows[len(rows) - 2]
    second_claim = rows[len(rows) - 1]
    aq = replies_of(rows[len(rows) - 3], 20451)
    check(bool(aq), "achievement query response missing")
    claim_rewards = []
    for b in replies_of(first_claim, 10217):
        if get_var(b, 3) == 16:
            for xb in get_bytes(b, 1):
                x = parse_fields(xb)
                claim_rewards.append([(get_var_from(x, 1), get_var_from(x, 2))])
    check(any((770002, 5) in r for r in claim_rewards), f"achievement 10101 reward not granted: {claim_rewards}")
    check(not any(get_var(b, 3) == 16 for b in replies_of(second_claim, 10217)), "achievement reward granted twice")

    # --- 3. feature unlock + Lorin newcomer at step 11001001 -------------
    acct = f"itestunlock{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11001, "task_type": 1, "step_idx": 21,
                                       "progress": [], "finished": [[10001, 1]]})
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 1100100100) + fv(2, 1) + fv(3, 1))])
    act = rows[-1]
    bytes_10913 = replies_of(act, 10913)
    feats = []
    for b in bytes_10913:
        for e in get_bytes(b, 1):
            feats.append(get_var(e, 1))
    check(4 in feats, f"feature 4 (Partners/menus) not unlocked at step 11001001: {feats}")
    check(44 not in feats, f"feature 44 must wait for step 1100106, not unlock at 11001001: {feats}")
    newcome = replies_of(act, 10107)
    check(bool(newcome), "newcomer 10107 for Lorin (and/or Munin) missing after step 11001001")
    nc_ids = []
    for b in newcome:
        for sub in get_bytes(b, 1):
            nc_ids.append(get_var(sub, 2))
    check(1006 in nc_ids, f"Lorin 1006 newcomer missing: {nc_ids}")
    check(bool(replies_of(act, 23916)), "Lorin head icon 23916 missing after step 11001001")
    check(bool(replies_of(act, 10206)), "Lorin precious award 10206 missing after step 11001001")
    award_ok = False
    for b in replies_of(act, 10217):
        got = []
        for ib in get_bytes(b, 1):
            it = parse_fields(ib)
            got.append((get_var_from(it, 1), get_var_from(it, 3)))
        if (11041006, 1) in got and (22210007, 1) in got:
            award_ok = True
    check(award_ok, "Lorin newcomer 10217 must carry 11041006 and 22210007 with is_new")

    # Feature 44 (team formation) unlocks at step 1100106 instead.
    acct = f"itestunlock44{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11001, "task_type": 1, "step_idx": 6,
                                       "progress": [], "finished": [[10001, 1]]})
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 110010600) + fv(2, 1) + fv(3, 1))])
    act = rows[-1]
    feats44 = []
    for b in replies_of(act, 10913):
        for e in get_bytes(b, 1):
            feats44.append(get_var(e, 1))
    check(44 in feats44, f"feature 44 not unlocked at step 1100106: {feats44}")

    # --- 4. map task 91001, map ready fields, main task completion ------
    acct = f"itestmap{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    seed_world(data_dir, acct, [1101, 12020003], 1101, [1001])
    reqs = login(acct)
    reqs += [
        (10013, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2) + fv(6, 1)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2)),
        # Official server auto-completes 91001001 on 10015; the client then
        # reports scenario 20027 action 9100100200.
        (10303, fv(1, 9100100200) + fv(2, 1) + fv(3, 1)),
    ]
    for action in [
        9100100300, 9100100400, 9100100500,
        9100100600, 9100100601, 9100100602, 9100100700,
        9100101100, 9100100800,
    ]:
        reqs.append((10303, fv(1, action) + fv(2, 1) + fv(3, 1)))
    # Real client leave sequence: 10013 to the host city, then 10015.
    reqs.append((10013, fv(1, role_id_for(acct)) + fv(2, 100001001001) + fv(3, 0)))
    reqs.append((10015, fv(1, role_id_for(acct)) + fv(2, 100001001001) + fv(3, 0)))
    rows = rp.run(acct, reqs)
    enter13 = rows[5]
    enter15 = rows[6]
    enter_action = rows[7]
    # 10017 after 10013 for the instance: born type 2, savepoints present.
    ready = replies_of(enter13, 10017)
    check(bool(ready), "10013 did not send 10017")
    if ready:
        b = ready[0]
        check(get_var(b, 5) == 2, f"instance 10017 born_pos_type expected 2, got {get_var(b, 5)}")
        sp = get_bytes(b, 6)
        check(bool(sp) and unpack_varints(sp[0]) == [1101, 12020003], f"10017 savepoints missing: {sp}")
    # 10015 auto-completes side task 91001 map-entry step: two 10302 frames
    # (91001001 progress 1, then 91001002 scenario 20027 action) before 10016.
    enter15_upd = task_updates(enter15)
    side_upd = [(s, u) for t, s, u in enter15_upd if t == 91001]
    check(side_upd == [(91001001, 0), (91001002, 0)],
          f"10015 side task 91001 map-enter frames wrong: {side_upd}")
    enter15_cmds = [c for c, _ in enter15["decoded"]]
    check(10016 in enter15_cmds, "10015 did not send 10016")
    if 10016 in enter15_cmds:
        pos10016 = enter15_cmds.index(10016)
        for idx, (c, b) in enumerate(enter15["decoded"]):
            if c == 10302:
                f = parse_fields(b)
                td = parse_fields(get_bytes_from(f, 1))
                if get_var_from(td, 1) == 91001:
                    check(idx < pos10016, "91001 10302 must precede 10016 snapshot")
    check(10017 not in enter15_cmds, f"10015 must not resend 10017: {enter15_cmds}")
    # 10016 snapshot carries step 91001002 (scenario 20027 action active).
    snap10016 = replies_of(enter15, 10016)
    mt_tasks = snapshot_tasks(snap10016[0]) if snap10016 else {}
    check(mt_tasks.get(91001) == 91001002,
          f"10016 snapshot 91001 should be 91001002: {mt_tasks}")
    # Client reports scenario 20027 completion (9100100200) -> step 91001003.
    act_steps = [s for t, s, _ in task_updates(enter_action) if t == 91001]
    act_ids = [get_var(b, 2) for b in replies_of(enter_action, 10304)]
    check(9100100200 in act_ids, f"scenario action 9100100200 not echoed: {act_ids}")
    check(91001003 in act_steps, f"91001 did not advance to step 91001003: {act_steps}")
    leave13 = rows[-2]
    leave15 = rows[-1]
    end_action = rows[-3]
    # Official 1797940676 #747-748: after the last investigation action
    # 9100100800, step 91001009 arrives with 9100100900 progress 1 and step
    # 91001010 is pushed immediately; no unfinished exit objective remains.
    end_upd = task_update_actions(end_action)
    exit_upd = [(s, acts) for t, s, acts in end_upd if t == 91001]
    check(any(s == 91001009 and (9100100900, 1) in acts for s, acts in exit_upd),
          f"9100100900 must auto-progress on entering exit step: {exit_upd}")
    check(any(s == 91001010 for s, _ in exit_upd),
          f"step 91001010 must follow 91001009: {exit_upd}")
    leave_upd = task_updates(leave15)
    leave_act = [get_var(b, 2) for b in replies_of(leave15, 10304)]
    check(9100101001 in leave_act, f"return-city map action 9100101001 not closed: {leave_act}")
    check(1100200900 in leave_act, f"main task action 1100200900 not completed by 91001: {leave_act}")
    final_task_steps = [s for t, s, _ in leave_upd if t == 11002]
    check(11002027 in final_task_steps, f"main task did not advance to 11002027: {final_task_steps}")
    # City 10017 is sent by 10013; 10015 city snapshot already has 11002027.
    city_ready = [b for c, b in leave13["decoded"] if c == 10017]
    check(bool(city_ready), "city return 10017 missing on 10013")
    if city_ready:
        b = city_ready[0]
        check(get_var(b, 4) == 1101, f"city 10017 current_savepoint missing: {get_var(b, 4)}")
        check(get_var(b, 5) in (None, 0), f"city 10017 born_pos_type should default 0, got {get_var(b, 5)}")
        sp = get_bytes(b, 6)
        check(bool(sp) and set(unpack_varints(sp[0])) >= {1101, 12020003}, f"city 10017 savepoints wrong: {sp}")
        tp = get_bytes(b, 7)
        check(bool(tp) and 1001 in unpack_varints(tp[0]), f"city 10017 teleports wrong: {tp}")
    leave15_cmds = [c for c, _ in leave15["decoded"]]
    check(10016 in leave15_cmds and 10017 not in leave15_cmds,
          f"10015 city should send 10016 only: {leave15_cmds}")
    fin_snap = replies_of(leave15, 10016)
    fin_tasks = snapshot_tasks(fin_snap[0]) if fin_snap else {}
    check(fin_tasks.get(11002) == 11002027,
          f"10016 city snapshot should carry 11002027: {fin_tasks}")
    # Frames for exit/main advance precede 10016 in the city packet.
    if 10016 in leave15_cmds:
        pos = leave15_cmds.index(10016)
        for idx, (c, _) in enumerate(leave15["decoded"]):
            if c in (10302, 10304):
                check(idx < pos, f"task frame {c} must precede 10016 on city return")

    # --- 4b. early instance abandon rolls back and restores NPC/re-entry ----
    acct = f"itestabandon{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    reqs = login(acct) + [
        (10013, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2) + fv(6, 1)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2)),
        # Real early exit: 10013 to host city, then 10015.
        (10013, fv(1, role_id_for(acct)) + fv(2, 100001001002) + fv(3, 0)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 100001001002) + fv(3, 0)),
    ]
    rows = rp.run(acct, reqs)
    enter15 = rows[6]
    leave13 = rows[7]
    leave = rows[8]
    enter_side = [(s, u) for t, s, u in task_updates(enter15) if t == 91001]
    check(enter_side == [(91001001, 0), (91001002, 0)],
          f"early exit account: 10015 map-enter side frames wrong: {enter_side}")
    rewound = task_updates(leave)
    check(any(tid == 91001 and sid == 91001001 and ut == 3 for tid, sid, ut in rewound),
          f"early leave did not FAIL-roll side 91001 to 91001001: {rewound}")
    check(not any(tid == 11002 and sid != 11002006 for tid, sid, ut in rewound),
          f"early leave fabricated a non-rollback main-task step update: {rewound}")
    # Table-driven rollback: main 11002009 (fail_action 1100200950) rolls back
    # to 11002006 with updateType FAIL=3, side 91001 rolls back to 91001001.
    check(any(tid == 11002 and sid == 11002006 and ut == 3 for tid, sid, ut in rewound),
          f"early leave did not FAIL-roll main task to 11002006: {rewound}")
    check(not any(sid == 11002027 for _, sid, _ in rewound),
          f"early leave advanced main task to 11002027: {rewound}")
    leave_cmds = [c for c, _ in leave["decoded"]]
    if 10016 in leave_cmds:
        pos = leave_cmds.index(10016)
        for idx, (c, _) in enumerate(leave["decoded"]):
            if c == 10302:
                check(idx < pos, "rollback 10302 must precede 10016 snapshot")
    leave_snap = replies_of(leave, 10016)
    leave_tasks = snapshot_tasks(leave_snap[0]) if leave_snap else {}
    check(leave_tasks.get(11002) == 11002006 and leave_tasks.get(91001) == 91001001,
          f"early leave 10016 snapshot steps wrong: {leave_tasks}")
    prog = json.loads((data_dir / f"progress_{acct}.json").read_text())
    tasks_tbl = json.loads((data_dir / "tasks.json").read_text())
    rb_idx = tasks_tbl["tasks"]["11002"]["steps"].index("11002006")
    task = prog.get("task") or {}
    check(task.get("task_id") == 11002 and task.get("step_idx") == rb_idx,
          f"early leave did not persist 11002006 rollback (idx {rb_idx}): {task}")
    prog_state = json.loads((data_dir / f"prog_{acct}.json").read_text())
    side = (prog_state.get("side_tasks") or {}).get("91001") or {}
    check(side.get("step_idx") == 0, f"early leave did not persist 91001 rollback: {side}")
    # Legitimate recovery: relog, complete the restored NPC interaction step,
    # then re-enter Mind Palace and receive the 91001002 scenario action again.
    rows = rp.run(acct, login(acct) + [
        (10303, fv(1, 1100200600) + fv(2, 1) + fv(3, 1)),
        (10013, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2) + fv(6, 1)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2)),
    ])
    npc = rows[-3]
    npc_upd = task_updates(npc)
    npc_ids = [get_var(b, 2) for b in replies_of(npc, 10304)]
    check(1100200600 in npc_ids and any(t == 11002 and s == 11002007 for t, s, _ in npc_upd),
          f"restored NPC interaction 1100200600 failed: ids={npc_ids} upd={npc_upd}")
    reenter = rows[-1]
    re_upd = [(s, u) for t, s, u in task_updates(reenter) if t == 91001]
    check(re_upd == [(91001001, 0), (91001002, 0)],
          f"re-entry did not re-activate 91001 step 91001002: {re_upd}")
    re_snap = replies_of(reenter, 10016)
    re_tasks = snapshot_tasks(re_snap[0]) if re_snap else {}
    check(re_tasks.get(91001) == 91001002,
          f"re-entry 10016 snapshot 91001 should be 91001002: {re_tasks}")
    re_cmds = [c for c, _ in reenter["decoded"]]
    if 10016 in re_cmds:
        pos = re_cmds.index(10016)
        for idx, (c, b) in enumerate(reenter["decoded"]):
            if c == 10302:
                f = parse_fields(b)
                td = parse_fields(get_bytes_from(f, 1))
                if get_var_from(td, 1) == 91001:
                    check(idx < pos, "re-entry 91001 10302 must precede 10016")

    # --- 4f. login repairs a save stranded by the old exit bug ------------
    acct = f"iteststranded{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11002, "task_type": 1, "step_idx": 8,
                                        "progress": [], "finished": [[10001, 1], [11001, 1]]})
    (data_dir / f"prog_{acct}.json").write_text(json.dumps({
        "team_level": 6, "migrated": 2,
        "side_tasks": {
            "91001": {"task_id": 91001, "task_type": 1, "step_idx": 1, "progress": [], "finished": []},
            "11001": {"task_id": 11001, "task_type": 1, "step_idx": 0, "progress": [], "finished": []},
        },
    }))
    rp.run(acct, login(acct))
    prog = json.loads((data_dir / f"progress_{acct}.json").read_text())
    prog_state = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check((prog.get("task") or {}).get("step_idx") == rb_idx,
          f"login repair did not restore stranded main task to 11002006: {prog.get('task')}")
    sides = prog_state.get("side_tasks") or {}
    check((sides.get("91001") or {}).get("step_idx") == 0,
          f"login repair did not roll 91001 back to step 0: {sides.get('91001')}")
    check("11001" not in sides,
          f"login repair did not prune stale side task 11001 already in finished: {list(sides)}")
    (data_dir / f"prog_{acct}_chars.json").unlink(missing_ok=True)

    # --- 4e. Mind Palace map temp team 6 (1006001) lifecycle ---------------
    acct = f"itestmapteam{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    rows = rp.run(acct, login(acct) + [
        (10013, fv(1, role_id_for(acct)) + fv(2, 212001001001) + fv(3, 2) + fv(6, 1)),
        (10120, b""),
        (23300, b""),
        (10013, fv(1, role_id_for(acct)) + fv(2, 100001001001) + fv(3, 0) + fv(6, 1)),
        (10120, b""),
        (23300, b""),
    ])
    enter = rows[5]
    enter_cmds = [c for c, _ in enter["decoded"]]
    check(23302 in enter_cmds, f"Mind Palace entry missing 23302 map temp team push: {enter_cmds}")
    if 23302 in enter_cmds:
        check(enter_cmds.index(10017) < enter_cmds.index(23302),
              f"23302 must follow 10017 on map entry: {enter_cmds}")
    adds = replies_of(enter, 23302)
    temp_inst = None
    if adds:
        entries = get_bytes(adds[0], 1)
        check(len(entries) == 1, f"map team 6 should add one temp character: {entries}")
        if entries:
            check(get_var(entries[0], 2) == 1006001, f"map temp char template wrong: {entries[0].hex()}")
            temp_inst = get_var(entries[0], 1)
    team_rsp = replies_of(rows[6], 10121)
    check(bool(team_rsp), "10121 missing during map temp team")
    if team_rsp:
        cur = get_bytes(team_rsp[0], 3)
        cur_f = parse_fields(cur[0]) if cur else []
        check(get_var_from(cur_f, 1) == 7, f"10121 cur team_type should be 7 (map team): {cur_f}")
        src_b = get_bytes_from(cur_f, 2)
        check(get_var(src_b, 1) == 212001001001, "10121 cur team src should be map id")
        td = parse_fields(get_bytes_from(cur_f, 4))
        check(get_var_from(td, 1) == 6, f"10121 cur temp team id should be 6: {td}")
        member_b = get_bytes_from(td, 3)
        check(bool(member_b) and (temp_inst is None or get_var(member_b, 2) == temp_inst),
              f"10121 cur team member wrong: {member_b.hex()}")
    list_rsp = replies_of(rows[7], 23301)
    check(bool(list_rsp) and any(get_var(e, 2) == 1006001 for e in get_bytes(list_rsp[0], 2)),
          "23301 list missing map temp character 1006001")
    leave = rows[8]
    leave_cmds = [c for c, _ in leave["decoded"]]
    check(23303 in leave_cmds, f"leaving Mind Palace missing 23303 cleanup: {leave_cmds}")
    check(leave_cmds.index(10017) < leave_cmds.index(23303),
          f"23303 must follow the return 10017: {leave_cmds}")
    dels = replies_of(leave, 23303)
    if dels and temp_inst is not None:
        check(temp_inst in unpack_varints(get_bytes(dels[0], 1)[0]),
              "23303 did not remove the map temp character instance")
    team2 = replies_of(rows[9], 10121)
    if team2:
        cur2 = get_bytes(team2[0], 3)
        cur2_f = parse_fields(cur2[0]) if cur2 else []
        check(get_var_from(cur2_f, 1) != 7, f"10121 still reports map temp team after leave: {cur2_f}")
    list2 = replies_of(rows[10], 23301)
    if list2:
        check(not any(get_var(e, 2) == 1006001 for e in get_bytes(list2[0], 2)),
              "23301 still lists map temp character after leave")

    # --- 4c. no spurious reputation push on map enter + no duplicate 20454
    acct = f"itestreput{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 10001, "task_type": 1, "step_idx": 3,
                                       "progress": [], "finished": []})
    (data_dir / f"ach_{acct}.json").write_text(json.dumps({
        "claimed": [], "claimed_groups": [], "completed": [40102, 40108],
        "finish_time": {"40102": int(time.time() * 1000), "40108": int(time.time() * 1000)},
        "progress": {"40102": 1, "40108": 1},
    }))
    reqs = login(acct) + [
        (10013, fv(1, role_id_for(acct)) + fv(2, 101001001001) + fv(3, 0)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 101001001001) + fv(3, 0)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 101001001001) + fv(3, 0)),
    ]
    rows = rp.run(acct, reqs)
    for idx in (5, 6, 7):
        check(not replies_of(rows[idx], 10117), f"spurious 10117 reputation push on map enter request #{idx}")
        for b in replies_of(rows[idx], 20454):
            check(get_var(b, 1) not in (40102, 40108), "already-completed achievement popup repeated on map enter")

    # --- 4d. teleport unlock 20010 -> 20011 echoes id and persists ------
    acct = f"itesttp{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    rows = rp.run(acct, login(acct) + [
        (20010, fv(1, 11112401)),
        (10013, fv(1, role_id_for(acct)) + fv(2, 101001001001) + fv(3, 0)),
        (10015, fv(1, role_id_for(acct)) + fv(2, 101001001001) + fv(3, 0)),
    ])
    tp_rsp = replies_of(rows[-3], 20011)
    check(bool(tp_rsp) and get_var(tp_rsp[0], 1) == 11112401, "20011 teleport_id echo missing")
    ready = replies_of(rows[-1], 10017)
    if ready:
        tp = get_bytes(ready[0], 7)
        check(bool(tp) and 11112401 in unpack_varints(tp[0]), f"unlocked teleport not in 10017: {tp}")

    # --- 4g. Time adjustment: unlock echo, persisted clock, target 1140 ----
    acct = f"itesttime{stamp}"
    accounts.append(acct)
    steps11002 = json.loads((data_dir / "tasks.json").read_text())["tasks"]["11002"]["steps"]
    idx_3334 = steps11002.index("11002033")
    seed_progress(data_dir, acct, task={"task_id": 11002, "task_type": 1, "step_idx": idx_3334,
                                        "progress": [], "finished": [[10001, 1], [11001, 1]]})
    rows = rp.run(acct, login(acct) + [
        (10303, fv(1, 1100203300) + fv(2, 1) + fv(3, 1)),
        (20012, fv(1, 1020) + fv(2, 3) + fv(3, 1)),
        (20014, b""),
        (20012, fv(1, 1020) + fv(2, 3) + fv(4, 1)),
        (20012, fv(1, 1140)),
        (10303, fv(1, 1100203400) + fv(2, 1) + fv(3, 1)),
        (10303, fv(1, 1100202800) + fv(2, 1) + fv(3, 1)),
        (20014, b""),
    ])
    a33 = rows[5]
    a33_upd = task_updates(a33)
    check(any(t == 11002 and s == 11002034 for t, s, _ in a33_upd),
          f"1100203300 did not advance to 11002034: {a33_upd}")
    lock_rsp = replies_of(rows[6], 20013)
    check(bool(lock_rsp), "20013 lock response missing")
    if lock_rsp:
        lf = parse_fields(lock_rsp[0])
        check(get_var_from(lf, 2) == 1020 and get_var_from(lf, 3) == 3 and get_var_from(lf, 4) == 1,
              f"20013 lock echo wrong: {[(f, v) for f, wt, v in lf]}")
    align = replies_of(rows[7], 20015)
    check(bool(align) and get_var(align[0], 1) == 1020 and get_var(align[0], 2) == 3,
          f"20014 did not return persisted 1020/3: {align[0].hex() if align else None}")
    unlock_rsp = replies_of(rows[8], 20013)
    check(bool(unlock_rsp), "20013 unlock response missing")
    if unlock_rsp:
        uf = parse_fields(unlock_rsp[0])
        check(get_var_from(uf, 2) == 1020 and get_var_from(uf, 5) == 1,
              f"20013 unlock#5 is not echoed: {[(f, v) for f, wt, v in uf]}")
        check(get_var_from(uf, 4) in (None, 0), "unlock response must not set lock#4")
    check(not any(t == 11002 and s != 11002034 for t, s, _ in task_updates(rows[8])),
          "unlock request at time 1020 must not advance time target 1140")
    set_rsp = replies_of(rows[9], 20013)
    check(bool(set_rsp), "20013 slip 1140 response missing")
    if set_rsp:
        sf = parse_fields(set_rsp[0])
        check(get_var_from(sf, 2) == 1140, f"20013 did not echo slip 1140: {[(f, v) for f, wt, v in sf]}")
    time_cmds = [c for c, _ in rows[9]["decoded"]]
    check(time_cmds and time_cmds[0] == 20013,
          f"20013 must precede task frames: {time_cmds}")
    t_upd = task_update_actions(rows[9])
    check(any(s == 11002034 and (1100203400, 1) in acts for t, s, acts in t_upd if t == 11002),
          f"time 1140 did not mark 1100203400 progress 1: {t_upd}")
    check(any(s == 11002028 for t, s, _ in task_updates(rows[9]) if t == 11002),
          f"time 1140 did not advance to 11002028: {task_updates(rows[9])}")
    late_rsp = replies_of(rows[10], 10304)
    check(bool(late_rsp) and get_var(late_rsp[0], 1) in (None, 0)
          and get_var(late_rsp[0], 2) == 1100203400,
          f"late 10303 1100203400 must be acknowledged: {late_rsp[0].hex() if late_rsp else None}")
    next_upd = task_updates(rows[11])
    check(any(t == 11002 and s == 11002035 for t, s, _ in next_upd),
          f"1100202800 did not advance to 11002035: {next_upd}")
    align2 = replies_of(rows[12], 20015)
    check(bool(align2) and get_var(align2[0], 1) == 1140,
          f"20014 did not return persisted time 1140: {align2[0].hex() if align2 else None}")
    prog_file = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check(prog_file.get("world_time") == 1140 and prog_file.get("world_weather") == 3,
          f"world time state not persisted: {prog_file.get('world_time')}/{prog_file.get('world_weather')}")
    rows = rp.run(acct, login(acct) + [(20014, b"")])
    relog_align = replies_of(rows[-1], 20015)
    check(bool(relog_align) and get_var(relog_align[0], 1) == 1140,
          "world time did not persist across relog")

    # --- 4h0. zero-progress reward report must not grant or advance -----
    acct = f"itestzero{stamp}"
    accounts.append(acct)
    idx_18 = steps11002.index("11002018")
    seed_progress(data_dir, acct, task={"task_id": 11002, "task_type": 1, "step_idx": idx_18,
                                        "progress": [], "finished": [[10001, 1], [11001, 1]]})
    rows = rp.run(acct, login(acct) + [
        (10303, fv(1, 1100201800) + fv(2, 1) + fv(3, 0)),
    ])
    zact = rows[-1]
    check(not replies_of(zact, 20166), "zero-progress report must not grant Motive")
    check(not any(t == 11002 and s == 11002019 for t, s, _ in task_updates(zact)),
          f"zero-progress report must not advance step 11002018: {task_updates(zact)}")

    # --- 4h. first Motive reward, query, equip and unequip ----------------
    acct = f"itestmotive{stamp}"
    accounts.append(acct)
    idx_18 = steps11002.index("11002018")
    seed_progress(data_dir, acct, task={"task_id": 11002, "task_type": 1, "step_idx": idx_18,
                                        "progress": [], "finished": [[10001, 1], [11001, 1]]})
    rows = rp.run(acct, login(acct) + [
        (10303, fv(1, 1100201800) + fv(2, 1) + fv(3, 1)),
        (20162, fv(1, 1)),
    ])
    act = rows[5]
    motive_add = replies_of(act, 20166)
    check(bool(motive_add), "20166 motive add missing for step 11002018")
    uniq = 0
    if motive_add:
        mf = parse_fields(motive_add[0])
        check(get_var_from(mf, 1) == 10, f"20166 reason should be 10: {get_var_from(mf, 1)}")
        me = [v for f, wt, v in mf if f == 2 and wt == 2]
        check(bool(me), "20166 motive_elems missing")
        if me:
            md = parse_fields(me[0])
            check(get_var_from(md, 8) == 12031001, f"motive_id should be 12031001: {get_var_from(md, 8)}")
            uniq = get_var_from(md, 1) or 0
    awards = replies_of(act, 10217)
    award_ok = False
    for b in awards:
        if get_var(b, 3) == 10 and get_var(b, 2) == 1:
            for ib in get_bytes(b, 1):
                it = parse_fields(ib)
                if get_var_from(it, 1) == 12031001 and get_var_from(it, 2) == 1 and get_var_from(it, 3) == 1:
                    award_ok = True
    check(award_ok, "10217 motive award item 12031001 is_new true missing")
    act_cmds = [c for c, _ in act["decoded"]]
    if 20166 in act_cmds and 10217 in act_cmds and 10304 in act_cmds:
        check(act_cmds.index(20166) < act_cmds.index(10217) < act_cmds.index(10304),
              f"reward order wrong: {act_cmds}")
    upd18 = task_updates(act)
    check(any(t == 11002 and s == 11002019 for t, s, _ in upd18),
          f"step 11002018 did not advance to 11002019: {upd18}")
    query = replies_of(rows[6], 20163)
    check(bool(query) and len(get_bytes(query[0], 4)) == 1,
          "20163 motive query should list the granted motive")
    check(uniq != 0, "motive uniq id missing for equip test")
    main_inst = 0
    for b in replies_of(rows[2], 10102):
        for cb in get_bytes(b, 2):
            cf = parse_fields(cb)
            if main_inst == 0 and get_var_from(cf, 1):
                main_inst = get_var_from(cf, 1)
    check(main_inst != 0, "main character inst id missing")
    if uniq and main_inst:
        rows = rp.run(acct, login(acct) + [
            (20150, fv(1, uniq) + fv(2, main_inst)),
            (20160, fv(1, uniq) + fv(2, main_inst)),
        ])
        eq = replies_of(rows[-2], 20151)
        check(bool(eq) and get_var(eq[0], 1) in (None, 0) and get_var(eq[0], 2) == uniq
              and get_var(eq[0], 3) == main_inst,
              f"motive equip 20151 failed: {eq[0].hex() if eq else None}")
        uq = replies_of(rows[-1], 20161)
        check(bool(uq), "motive unequip 20161 missing")
        prog_after = json.loads((data_dir / f"prog_{acct}.json").read_text())
        char_after = (prog_after.get("chars") or {}).get(str(main_inst)) or {}
        check(char_after.get("motive_uniq_id") in (None, 0),
              f"motive unequip not persisted: {char_after}")

    # --- 4i. legacy save recovery grants missed Motive once ----------------
    acct = f"itestrecover{stamp}"
    accounts.append(acct)
    idx_33 = steps11002.index("11002033")
    seed_progress(data_dir, acct, task={"task_id": 11002, "task_type": 1, "step_idx": idx_33,
                                        "progress": [], "finished": [[10001, 1], [11001, 1]]},
                  items=[[11201003, 17], [12240001, 10]])
    rows = rp.run(acct, login(acct) + [(20162, fv(1, 1))])
    q = replies_of(rows[-1], 20163)
    elems = get_bytes(q[0], 4) if q else []
    check(len(elems) == 1 and get_var_from(parse_fields(elems[0]), 8) == 12031001,
          f"login recovery did not grant missed Motive 12031001: {len(elems)}")
    prog_rec = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check("1100201800" in (prog_rec.get("task_rewards_claimed") or []),
          "login recovery did not record claimed reward action")
    prog_bag = json.loads((data_dir / f"progress_{acct}.json").read_text())
    bag = {i: c for i, c in prog_bag.get("items", [])}
    check(bag.get(11201003) == 17 and bag.get(12240001) == 10,
          f"login recovery duplicated pre-existing bag items: {bag}")
    rows = rp.run(acct, login(acct) + [(20162, fv(1, 1))])
    q2 = replies_of(rows[-1], 20163)
    elems2 = get_bytes(q2[0], 4) if q2 else []
    check(len(elems2) == 1, f"login recovery duplicated motive on relog: {len(elems2)}")

    # --- 4j. server_target_type 15 starts child subquest 11000 ----------
    acct = f"itestsubquest{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11001, "task_type": 1, "step_idx": 6,
                                        "progress": [], "finished": [[10001, 1]]})
    rows = rp.run(acct, login(acct) + [
        (10303, fv(1, 110010600) + fv(2, 1) + fv(3, 1)),
    ])
    parent_act = rows[-1]
    pu = task_updates(parent_act)
    check(any(t == 11000 and s == 1100100 and ut == 1 for t, s, ut in pu),
          f"type 15 did not emit 10302 NEW child 11000/1100100: {pu}")
    check(any(t == 11001 and s == 1100160 for t, s, _ in pu),
          f"type 15 parent did not advance to 1100160: {pu}")
    new_idx = ack_idx = None
    for i, (c, b) in enumerate(parent_act["decoded"]):
        if c == 10302:
            f = parse_fields(b)
            td = parse_fields(get_bytes_from(f, 1))
            if get_var_from(td, 1) == 11000:
                new_idx = i
        if c == 10304 and get_var(b, 2) == 110010600:
            ack_idx = i
    check(new_idx is not None and ack_idx is not None and new_idx < ack_idx,
          f"10302 NEW child must precede parent 10304: new={new_idx} ack={ack_idx}")
    prog_sq = json.loads((data_dir / f"prog_{acct}.json").read_text())
    sq_entry = (prog_sq.get("side_tasks") or {}).get("11000") or {}
    check(bool(sq_entry.get("subquest")), f"child 11000 not persisted as subquest: {sq_entry}")
    rows = rp.run(acct, login(acct) + [
        (10303, fv(1, 110010000) + fv(2, 1) + fv(3, 1)),
    ])
    child_act = rows[-1]
    cu = task_updates(child_act)
    check(any(t == 11000 and ut == 2 for t, s, ut in cu),
          f"child 11000 completion must send 10302 FINISH: {cu}")
    check(not replies_of(child_act, 10315), "subquest completion must not send 10315 accept ntf")
    prog_sq = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check(11000 in (prog_sq.get("completed_tasks") or []), "finished child 11000 not recorded")
    check("11000" not in (prog_sq.get("side_tasks") or {}), "child 11000 remained active after finish")

    # --- 4k. shared task finalization: task 11020 terminal time step ---
    tasks_doc = json.loads((data_dir / "tasks.json").read_text())
    steps11020 = tasks_doc["tasks"]["11020"]["steps"]
    idx_term = steps11020.index("11020054")
    acct = f"itestfinal{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11020, "task_type": 1, "step_idx": idx_term,
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rows = rp.run(acct, login(acct) + [(20012, fv(1, 360))])
    fin_act = rows[-1]
    fin_upd = task_updates(fin_act)
    check(any(t == 11020 and ut == 2 for t, s, ut in fin_upd),
          f"terminal task 11020 did not send 10302 FINISH: {fin_upd}")
    bag = {i: c for i, c in json.loads((data_dir / f"progress_{acct}.json").read_text()).get("items", [])}
    check(bag.get(11201003) == 5 and bag.get(12240001) == 5,
          f"terminal task 11020 reward drop 600011 not granted: {bag}")
    pfin = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check(11020 in (pfin.get("task_finish_claimed") or []),
          "task 11020 finish not recorded in task_finish_claimed")
    sides = pfin.get("side_tasks") or {}
    check(set(sides.keys()) >= {"11024", "11025"},
          f"parallel successors 11024/11025 not started: {list(sides.keys())}")
    check(not (data_dir / f"txn_{acct}_finalize.json").exists(),
          "finalize journal was not cleared after successful save")
    # Duplicate time request must not duplicate rewards or successors.
    rows = rp.run(acct, login(acct) + [(20012, fv(1, 360))])
    bag2 = {i: c for i, c in json.loads((data_dir / f"progress_{acct}.json").read_text()).get("items", [])}
    check(bag2.get(11201003) == 5 and bag2.get(12240001) == 5,
          f"duplicate completion duplicated task reward drop: {bag2}")
    pfin2 = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check((pfin2.get("task_finish_claimed") or []).count(11020) == 1,
          "task 11020 finalization ledger duplicated")

    # --- 4l. crash journal recovery grants only missing deltas ----------
    acct = f"itestjournal{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, items=[[11201003, 3]])
    journal = {"version": 1, "entries": [{
        "task_id": 11020, "reward_drop": 600011,
        "drops": [
            {"item_id": 11201003, "count": 5, "before": 0},
            {"item_id": 12240001, "count": 5, "before": 0},
        ],
        "successors": [11023, 11024, 11025],
    }]}
    (data_dir / f"txn_{acct}_finalize.json").write_text(json.dumps(journal))
    rows = rp.run(acct, login(acct))
    jbag = {i: c for i, c in json.loads((data_dir / f"progress_{acct}.json").read_text()).get("items", [])}
    check(jbag.get(11201003) == 5 and jbag.get(12240001) == 5,
          f"journal recovery did not grant exact missing delta: {jbag}")
    check(not (data_dir / f"txn_{acct}_finalize.json").exists(),
          "journal recovery did not clear journal")
    pj = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check(11020 in (pj.get("task_finish_claimed") or []),
          "journal recovery did not mark task 11020 claimed")
    rows = rp.run(acct, login(acct))
    jbag2 = {i: c for i, c in json.loads((data_dir / f"progress_{acct}.json").read_text()).get("items", [])}
    check(jbag2.get(11201003) == 5 and jbag2.get(12240001) == 5,
          f"journal replay duplicated rewards: {jbag2}")

    # --- 4m. unsupported server action is blocked with 1202 ------------
    acct = f"itestbarrier{stamp}"
    accounts.append(acct)
    bar_step = bar_act = None
    for sid in steps11020:
        for aid in tasks_doc["steps"].get(str(sid), {}).get("actions", []):
            ad = tasks_doc["actions"].get(str(aid), {})
            if ad.get("server_target_type") in (2, 3, 6, 18, 23, 54):
                bar_step, bar_act = sid, aid
                break
        if bar_step:
            break
    check(bar_step is not None and bar_act is not None, "test setup: unsupported action not found in 11020")
    seed_progress(data_dir, acct, task={"task_id": 11020, "task_type": 1,
                                        "step_idx": steps11020.index(bar_step),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rows = rp.run(acct, login(acct) + [(10303, fv(1, bar_act) + fv(2, 1) + fv(3, 1))])
    barr = replies_of(rows[-1], 10304)
    check(bool(barr) and get_var(barr[0], 1) == 1202,
          f"unsupported server action {bar_act} must return 1202 barrier: {barr[0].hex() if barr else None}")
    bar_st = json.loads((data_dir / f"progress_{acct}.json").read_text())["task"]
    check(bar_st["step_idx"] == steps11020.index(bar_step),
          "blocked server action advanced the task step")

    # --- 4n. clue/case/stage server targets 8, 17, 34, 36 ----------------
    def edit_case_state(acct, patch_fn):
        pp = data_dir / f"prog_{acct}.json"
        doc = json.loads(pp.read_text())
        case = doc.setdefault("case", {})
        patch_fn(case)
        pp.write_text(json.dumps(doc))

    # Type 8: authored clue grant, ownership persisted.
    acct = f"itestcase8{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 70100, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["70100"]["steps"].index("70100011"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    edit_case_state(acct, lambda c: c.update({"unlocked_cases": [3001], "current_stage": {"3001": 3001101}}))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7010001100) + fv(2, 1) + fv(3, 1))])
    p8 = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check("3001202" in ((p8.get("case") or {}).get("clue_owned") or {}),
          f"type 8 clue grant not persisted: {p8.get('case')}")
    check(any(c in (10705, 10709) for c, _ in rows[-1]["decoded"]),
          f"type 8 clue grant did not emit clue update frames for an unlocked case: {rows[-1]['decoded']}")

    # Type 17: pending until clue owned, then completes.
    acct = f"itestcase17{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 70105, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["70105"]["steps"].index("70105006"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7010500600) + fv(2, 1) + fv(3, 1))])
    a17 = replies_of(rows[-1], 10304)
    check(bool(a17) and get_var(a17[0], 1) == 1202,
          "type 17 clue wait succeeded before clue ownership")
    edit_case_state(acct, lambda c: c.setdefault("clue_owned", {}).update({"3001216": 1}))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7010500600) + fv(2, 1) + fv(3, 1))])
    upd17 = task_updates(rows[-1])
    check(bool(upd17), f"type 17 clue wait did not advance after ownership: {upd17}")

    # Type 34: completes authored current Task stage and records ending path.
    acct = f"itestcase34{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 70106, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["70106"]["steps"].index("70106004"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    edit_case_state(acct, lambda c: c.update({"unlocked_cases": [3001], "current_stage": {"3001": 30011121}}))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7010600400) + fv(2, 1) + fv(3, 1))])
    p34 = json.loads((data_dir / f"prog_{acct}.json").read_text()).get("case") or {}
    check(30011121 in (p34.get("finished_stages") or []),
          f"type 34 did not complete authored stage: {p34}")
    check(bool(task_updates(rows[-1])), "type 34 did not advance the task after completing stage")
    # Wrong current stage must remain a pending barrier.
    acct = f"itestcase34bad{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 70106, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["70106"]["steps"].index("70106004"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    edit_case_state(acct, lambda c: c.update({"unlocked_cases": [3001], "current_stage": {"3001": 3001101}}))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7010600400) + fv(2, 1) + fv(3, 1))])
    a34b = replies_of(rows[-1], 10304)
    check(bool(a34b) and get_var(a34b[0], 1) == 1202,
          "type 34 accepted a non-current stage")

    # Type 36: waits for actual finished stage, then advances.
    acct = f"itestcase36{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 70113, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["70113"]["steps"].index("70113006"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7011300600) + fv(2, 1) + fv(3, 1))])
    a36 = replies_of(rows[-1], 10304)
    check(bool(a36) and get_var(a36[0], 1) == 1202,
          "type 36 stage wait succeeded before stage completion")
    edit_case_state(acct, lambda c: c.update({"unlocked_cases": [3001], "finished_stages": [300111110]}))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7011300600) + fv(2, 1) + fv(3, 1))])
    a36ok = replies_of(rows[-1], 10304)
    check(bool(a36ok) and get_var(a36ok[0], 1) in (None, 0),
          f"type 36 did not accept completed stage: {a36ok[0].hex() if a36ok else None}")

    # --- 4o. type 7 unlock, type 35 hide, type 18 stage wait ------------
    acct = f"itestcase7{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 70100, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["70100"]["steps"].index("70100006"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 7010000600) + fv(2, 1) + fv(3, 1))])
    p7 = json.loads((data_dir / f"prog_{acct}.json").read_text()).get("case") or {}
    check(3001 in (p7.get("unlocked_cases") or []), f"type 7 did not unlock case 3001: {p7}")
    check(any(c == 10704 for c, _ in rows[-1]["decoded"]), "type 7 did not emit 10704 receive ntf")

    case_doc = json.loads((data_dir / "case_catalog.json").read_text())
    t35 = next(a for a in case_doc["task_actions"].values() if a["server_target_type"] == 35)
    acct = f"itestcase35{stamp}"
    accounts.append(acct)
    t35_task = str(t35["task_id"])
    seed_progress(data_dir, acct, task={"task_id": int(t35_task), "task_type": 1,
                                        "step_idx": tasks_doc["tasks"][t35_task]["steps"].index(t35["step_id"]),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, int(t35["action_id"])) + fv(2, 1) + fv(3, 1))])
    p35 = json.loads((data_dir / f"prog_{acct}.json").read_text()).get("case") or {}
    check(t35["case_id"] in (p35.get("hidden_cases") or []), f"type 35 did not hide case: {p35}")
    check(any(c == 10716 for c, _ in rows[-1]["decoded"]), "type 35 did not emit 10716 hide ntf")

    acct = f"itestcase18{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, task={"task_id": 11003, "task_type": 1,
                                        "step_idx": tasks_doc["tasks"]["11003"]["steps"].index("11003220"),
                                        "progress": [], "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]})
    rp.run(acct, login(acct))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 1100322000) + fv(2, 1) + fv(3, 1))])
    a18 = replies_of(rows[-1], 10304)
    check(bool(a18) and get_var(a18[0], 1) == 1202, "type 18 stage wait succeeded before stage completion")
    edit_case_state(acct, lambda c: c.update({"finished_stages": [1002103]}))
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 1100322000) + fv(2, 1) + fv(3, 1))])
    a18ok = replies_of(rows[-1], 10304)
    check(bool(a18ok) and get_var(a18ok[0], 1) in (None, 0), "type 18 did not accept completed stage")

    # --- 5. friend setting response is a submessage ----------------------
    acct = f"itestfriend{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    rows = rp.run(acct, login(acct) + [(24034, fv(1, 8))])
    b24035 = replies_of(rows[-1], 24035)
    check(bool(b24035), "24035 response missing")
    if b24035:
        sub = get_bytes(b24035[0], 2)
        check(bool(sub) and get_var(sub[0], 1) == 8,
              f"24035 setting_data field 2 must be a submessage with setting_type 8: {b24035[0].hex()}")

    # --- 6. collection containers, maze children, chests, persistence ----
    acct = f"itestcoll{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    reqs = login(acct) + [
        (20102, fv(1, 204004) + fv(3, 1)),   # template 301 container, group 9000
        (20100, b""),
        (20102, fv(1, 204004) + fv(3, 1)),   # re-open container: no new spawns
        (20102, fv(1, 1104045) + fv(3, 1)),  # regular fixed-drop chest
        (20102, fv(1, 1104045) + fv(3, 1)),  # re-open chest: no duplicate reward
    ]
    rows = rp.run(acct, reqs)
    init_rows = rows
    open_row = init_rows[5]
    data_ntfs = []
    for c, b in open_row["decoded"]:
        if c == 20104:
            for e in get_bytes(b, 2):
                data_ntfs.append(e)
    check(len(data_ntfs) == 4, f"container 204004 should spawn 4 children, got {len(data_ntfs)}")
    cfgs = [get_var(e, 2) for e in data_ntfs]
    check(set(cfgs) == {11010, 11020, 11030, 11040}, f"container 9000 child cfgs wrong: {cfgs}")
    locs = []
    for e in data_ntfs:
        lb = parse_fields(get_bytes(e, 6)[0])
        flb = parse_fields(get_bytes(e, 10)[0])
        locs.append((get_var_from(lb, 1), get_var_from(lb, 2), get_var_from(lb, 3)))
        check(get_var(e, 5) == 100001001002, "container child block wrong")
        check(get_var(e, 9) == 204004, "container child from_id wrong")
        check((get_var_from(flb, 1), get_var_from(flb, 2), get_var_from(flb, 3)) == (132353, 51592, 32127),
              "container child from_location wrong")
    check(locs[0] != locs[1] or locs[1] != locs[2], "container children share identical positions")
    parent = replies_of(open_row, 20103)
    parent_b = get_bytes(parent[0], 2)[0] if parent else b""
    check(bool(parent) and get_var(parent_b, 3) == 2, "template 301 parent status should be 2")
    # Re-open produced no 20104.
    reopen_ntfs = [b for c, b in init_rows[7]["decoded"] if c == 20104]
    check(not reopen_ntfs, "re-opened container spawned duplicates")
    # 20101 list returns parent + 4 children.
    list_rsp = replies_of(init_rows[6], 20101)
    check(bool(list_rsp), "20101 list missing")
    items = get_bytes(list_rsp[0], 2) if list_rsp else []
    check(len(items) == 5, f"20101 expected 5 items, got {len(items)}")
    # Collect the reward child (cfg 11010) -> fixed drop 500004 and duplicate safety.
    child = None
    for it in items:
        if get_var(it, 2) == 11010:
            child = get_var(it, 1)
    check(child is not None, "cfg 11010 child not present in 20101")
    if child:
        rows = rp.run(acct, login(acct) + [
            (20102, fv(1, child) + fv(3, 1)),
            (20102, fv(1, child) + fv(3, 1)),
        ])
        c1 = rows[-2]
        c2 = rows[-1]
        got_items = []
        for b in replies_of(c1, 10217):
            if get_var(b, 3) == 12:
                for x in get_bytes(b, 1):
                    got_items.append((get_var(x, 1), get_var(x, 2)))
        check((770002, 5) in got_items, f"child 11010 reward 500004 not granted: {got_items}")
        check(not any(get_var(b, 3) == 12 for b in replies_of(c2, 10217)), "child reward granted twice")
        # Official chest lifecycle order: 20103 full item first, then bag/reward frames.
        c1_cmds = [c for c, _ in c1["decoded"]]
        if 10217 in c1_cmds:
            pos_20103 = max(i for i, c in enumerate(c1_cmds) if c == 20103)
            pos_reward = min(i for i, c in enumerate(c1_cmds) if c in (10212, 10217))
            check(pos_20103 < pos_reward,
                  f"20103 full item must precede reward frames, got order {c1_cmds}")
        full = replies_of(c1, 20103)
        if full:
            item_b = get_bytes(full[0], 2)[0]
            check(get_var(item_b, 1) == child and get_var(item_b, 3) == 3,
                  f"child 20103 must carry full item status 3: {item_b.hex()}")
            check(bool(get_bytes(item_b, 7)), "child 20103 full item missing rotation#7")
        check(any(get_var(b, 2) == 1 for b in replies_of(c1, 10217) if get_var(b, 3) == 12),
              "reward notification 10217 missing show_type 1")
        bag_ntf = [b for b in replies_of(c1, 10212) if get_var(b, 1) == 12]
        check(bool(bag_ntf), "bag change 10212 reason 12 missing on child claim")
        rp_add = []
        for b in replies_of(c1, 10744):
            if get_var(b, 1) == 1:
                for e in get_bytes(b, 3):
                    if get_var(e, 1) == 3004:
                        rp_add += unpack_varints(get_bytes(e, 2)[0])
        check(11201001 in rp_add or 12220001 in rp_add,
              f"bag red-dot 3004 not pushed for new chest items: {rp_add}")
        bag_items = {}
        if bag_ntf:
            for e in get_bytes(bag_ntf[0], 2):
                bag_items[get_var(e, 1)] = get_var(e, 2)
            check(bag_items.get(11201001, 0) >= 2 and bag_items.get(12220001, 0) >= 2,
                  f"inventory update missing child rewards: {bag_items}")
    # Chest 1104045 fixed drop 94100001 -> 41030001 x1 (opened in initial run).
    chest_items = []
    for b in replies_of(init_rows[8], 10217):
        if get_var(b, 3) == 12:
            for x in get_bytes(b, 1):
                chest_items.append((get_var(x, 1), get_var(x, 2)))
    check((41030001, 1) in chest_items, f"chest 1104045 reward missing: {chest_items}")
    check(not any(get_var(b, 3) == 12 for b in replies_of(init_rows[9], 10217)), "chest reward granted twice")
    # Template 200 container and template 201 board spawn 4 children each.
    # 104039 is battle-gated (unlock_type=1, play id 11120701): win first.
    leave = fv(1, 123456) + fv(2, 2) + fv(3, 109100401) + fv(4, 1) + fv(8, 11120701) + fv(15, 11120701)
    rp.run(acct, login(acct) + [(20902, leave)])
    for wid, expected in [(106030, {11010, 11020, 11030, 11040}), (104039, {12010, 12020, 12031, 12032, 12041, 12042})]:
        r = rp.run(acct, login(acct) + [(20102, fv(1, wid) + fv(3, 1))])
        ntf = []
        for c, b in r[-1]["decoded"]:
            if c == 20104:
                for e in get_bytes(b, 2):
                    ntf.append(get_var(e, 2))
        check(len(ntf) == 4 and set(ntf) <= expected, f"container {wid} children wrong: {ntf}")
        p = replies_of(r[-1], 20103)
        if p:
            item_b = get_bytes(p[0], 2)[0]
            want_status = 2 if wid == 204004 else 3
            check(get_var(item_b, 3) == want_status,
                  f"container {wid} parent status should be {want_status}: {get_var(item_b, 3)}")
    # Persistence: relog 20101 returns the completed static parent 204004
    # (status 2); destroyed dynamic children are intentionally omitted.
    rows = rp.run(acct, login(acct) + [(20100, b"")])
    list_rsp = replies_of(rows[-1], 20101)
    if list_rsp:
        lst_items = get_bytes(list_rsp[0], 2)
        by_uid = {get_var(it, 1): get_var(it, 3) for it in lst_items}
        check(by_uid.get(204004) == 2, f"collection state not restored after relog: {by_uid}")
        check(child not in by_uid, f"destroyed dynamic child must not be replayed: {by_uid}")

    # --- 7. interact-state (maze/puzzle + reset point) persistence --------
    acct = f"itestinteract{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    # Puzzle type is 0 (omitted), inst_id = PuzzleInstanceUID / 100, state 1 = Finish.
    puzzle_inner = fv(2, 11211001) + fv(3, 1)
    rows = rp.run(acct, login(acct) + [
        (22502, b""),
        (22504, fb(1, puzzle_inner)),
    ])
    check(all(not get_bytes(b, 1) for b in replies_of(rows[-2], 22503)),
          "fresh account should start with no interact states")
    upd = replies_of(rows[-1], 22505)
    check(bool(upd) and get_bytes(upd[0], 2) == [puzzle_inner] if upd else False,
          f"22505 must echo the puzzle state update: {upd}")
    rows = rp.run(acct, login(acct) + [(22502, b"")])
    lst = replies_of(rows[-1], 22503)
    entries = get_bytes(lst[0], 1) if lst else []
    check(len(entries) == 1, f"persisted puzzle state missing from 22503: {entries}")
    if entries:
        e = entries[0]
        check((get_var(e, 1) or 0) == 0 and get_var(e, 2) == 11211001 and get_var(e, 3) == 1,
              f"persisted puzzle state fields wrong: {entries[0].hex()}")
    # Reset point state (type 1) uses the same table and survives relog.
    reset_inner = fv(1, 1) + fv(2, 205001001001) + fv(3, 20501)
    rows = rp.run(acct, login(acct) + [(22504, fb(1, reset_inner))])
    check(bool(replies_of(rows[-1], 22505)), "reset point 22505 response missing")
    # Delete the puzzle state (22506) and verify only the reset point remains.
    rows = rp.run(acct, login(acct) + [
        (22506, fv(2, 11211001)),
        (22502, b""),
    ])
    dele = replies_of(rows[-2], 22507)
    check(bool(dele) and get_var(dele[0], 1) == 4703, f"22507 delete result wrong: {dele}")
    lst = replies_of(rows[-1], 22503)
    rest = get_bytes(lst[0], 1) if lst else []
    check(len(rest) == 1 and get_var(rest[0], 1) == 1 and get_var(rest[0], 2) == 205001001001,
          f"22506 did not delete only the puzzle state: {rest}")

    # --- 8. red dots: active set, mark-read persistence, state updates ------
    acct = f"itestred{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct)
    (data_dir / f"prog_{acct}.json").write_text(json.dumps({
        "team_level": 2,
        "migrated": 2,
        "red_points": {"new_items": [11201003, 12240001], "new_chars": [73624064726743353]},
    }))
    rows = rp.run(acct, login(acct) + [
        (10740, b""),
        (10742, fb(1, vi(2004)) + fb(2, fv(1, 3004) + fb(2, vi(11201003)))
                + fb(2, fv(1, 28001) + fb(2, vi(1)))),
        (10740, b""),
    ])
    r41 = replies_of(rows[-3], 10741)
    check(bool(r41), "10741 red-point list missing")
    dyn = {}
    static = []
    if r41:
        sb = get_bytes(r41[0], 2)
        static = unpack_varints(sb[0]) if sb else []
        for e in get_bytes(r41[0], 3):
            dyn[get_var(e, 1)] = unpack_varints(get_bytes(e, 2)[0]) if get_bytes(e, 2) else []
    check(28001 in dyn and 1 in dyn[28001] and 2 in dyn[28001], f"28001 levels wrong: {dyn.get(28001)}")
    check(3004 in dyn and 11201003 in dyn[3004], f"3004 new items wrong: {dyn.get(3004)}")
    check(11001 in dyn and 73624064726743353 in dyn[11001], f"11001 new chars wrong: {dyn.get(11001)}")
    check(7001 in dyn and 11002 in dyn[7001], f"7001 active tasks wrong: {dyn.get(7001)}")
    check(5001 in dyn and len(dyn[5001]) >= 1, f"5001 unclaimed mail wrong: {dyn.get(5001)}")
    check(19001 in dyn or 19002 in dyn, f"activity red dots 19001/19002 missing: {dyn}")
    r43 = replies_of(rows[-2], 10743)
    check(bool(r43), "10743 mark-read response missing")
    r41b = replies_of(rows[-1], 10741)
    dyn_b = {}
    if r41b:
        for e in get_bytes(r41b[0], 3):
            dyn_b[get_var(e, 1)] = unpack_varints(get_bytes(e, 2)[0]) if get_bytes(e, 2) else []
    check(3004 in dyn_b and 11201003 not in dyn_b[3004] and 12240001 in dyn_b[3004],
          f"mark-read did not remove 3004 item: {dyn_b.get(3004)}")
    check(28001 in dyn_b and 1 not in dyn_b[28001], f"mark-read did not remove 28001 level 1: {dyn_b.get(28001)}")
    check(not any(get_var(b, 1) == 2 and get_bytes(b, 2) and 2004 in unpack_varints(get_bytes(b, 2)[0])
                  for b in replies_of(rows[-2], 10744)),
          "static 2004 read should not be pushed back to client")

    # cleanup test accounts (never touches tester1/tester2)
    for a in accounts:
        cleanup(data_dir, a)

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(
        f"PASS: integrated gameplay regressions across {len(accounts)} synthetic accounts "
        "(guide reward, achievement claim, unlock, map task, map ready, friend setting, collection)"
    )


def get_bytes_from(fields, num):
    for f, wt, v in fields:
        if f == num and wt == 2:
            return v
    return b""


def get_var_from(fields, num):
    for f, wt, v in fields:
        if f == num and wt == 0:
            return v
    return None


if __name__ == "__main__":
    main()

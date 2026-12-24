#!/usr/bin/env python3
"""Dedicated Evidence Board regression test.

Reproduces the tester4 stuck state for the main-story "Assistant" investigation
(task 11003 step 11003220, case 1002 stage 1002103): the three clues are owned
but the old server had reversed the real client's CS_Case_Clue_Put payload and
left clue_on_slot/clue_deduced empty, so the stage never completed.

The test seeds an isolated synthetic account, replays the real client request
shape (ClueStatus with only clue_id), and checks the authoritative lifecycle:
placement, deduction, stage finish, task wait advancement in the same burst,
persistence across reconnect, and atomic rejection of invalid requests.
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
from test_server_waits import Replay, cleanup_account  # noqa: E402

vi, fv, fb = base.vi, base.fv, base.fb
parse_fields = base.parse_fields
get_var = base.get_var
get_bytes = base.get_bytes
replies_of = base.replies_of
task_updates = base.task_updates


def seed_stuck_state(data_dir, account):
    rid = base.role_id_for(account)
    progress = {
        "role_id": rid,
        "gender": 1,
        "role_name": "Tester",
        "second_role_name": "Partner",
        "named": True,
        "map_id": 100001001001,
        "task": {
            "task_id": 11003,
            "task_type": 1,
            "step_idx": 31,  # 11003220
            "progress": [],
            "finished": [[10001, 1], [11001, 1], [11002, 1]],
        },
        "items": [[21100001, 4], [21100002, 8]],
    }
    (data_dir / f"progress_{account}.json").write_text(json.dumps(progress))
    prog = {
        "migrated": 2,
        "case": {
            "evidence": {},
            "stages": {"1002": 1002102},
            "played_videos": [],
            "unlocked_cases": [1001, 1002],
            "hidden_cases": [],
            "finished_cases": [],
            "clue_owned": {
                "1002201": 1798130906,
                "1002202": 1798130906,
                "1002203": 1798130906,
            },
            "clue_on_slot": {},
            "clue_deduced": [],
            "current_stage": {"1002": 1002103},
            "finished_stages": [1002101, 1002102],
            "published_phases": {},
            "ending_phases": {},
            "reward_claimed": [],
        },
        "task_finish_claimed": [11002],
        "completed_tasks": [91001, 91003],
    }
    (data_dir / f"prog_{account}.json").write_text(json.dumps(prog))


def read_case(data_dir, account):
    p = json.loads((data_dir / f"prog_{account}.json").read_text())
    return p.get("case") or {}


def read_task(data_dir, account):
    p = json.loads((data_dir / f"progress_{account}.json").read_text())
    return p.get("task") or {}


def clue_put(cid):
    """Exact real-client payload observed in captures: ClueStatus{clue_id}."""
    return (10702, fb(1, fv(1, cid)))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002)
    ap.add_argument("--http-port", type=int, default=8082)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    if not (data_dir / "case_catalog.json").exists():
        raise SystemExit(f"data dir missing case_catalog.json: {data_dir}")
    if not Path(args.tools_exe).exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {args.tools_exe}")
    rp = Replay(args.port, Path(args.tools_exe), data_dir)
    stamp = str(int(time.time()))[-6:]
    failures = []
    accounts = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def new_account(tag):
        acct = f"itesteb{tag}{stamp}"
        accounts.append(acct)
        return acct

    # ------------------------------------------------------------------
    # Stuck tester4 fixture: old server state, real client puts the clues
    # again after reconnecting. Three puts must advance the stage and the
    # waiting task step in the same reply burst.
    # ------------------------------------------------------------------
    acct = new_account("adv")
    seed_stuck_state(data_dir, acct)
    rows = rp.run(acct, base.login(acct))
    check(not any(s == 11003221 for _, s, _ in [u for r in rows for u in task_updates(r)]),
          "stuck login unexpectedly advanced task before clues were placed")
    check(not (read_case(data_dir, acct).get("clue_deduced") or []),
          "stuck state should start with no deduced clues")

    reqs = base.login(acct) + [clue_put(1002201), clue_put(1002202), clue_put(1002203)]
    rows = rp.run(acct, reqs)
    L = len(base.login(acct))
    put_rows = rows[L:L + 3]
    for i, row in enumerate(put_rows):
        reps = replies_of(row, 10703)
        check(bool(reps), f"clue put {i} missing 10703 reply")
        if not reps:
            continue
        rep = reps[0]
        check(get_var(rep, 1) in (None, 0), f"clue put {i} returned error {get_var(rep, 1)}")
        check(get_var(rep, 3) == 1002, f"clue put {i} wrong case_id {get_var(rep, 3)}")
        clues = get_bytes(rep, 2)
        check(len(clues) == 1, f"clue put {i} expected one clue echo, got {len(clues)}")
        if clues:
            cf = parse_fields(clues[0])
            cid = base.get_var_from(cf, 1)
            check(cid == 1002201 + i, f"clue put {i} echoed clue {cid}")
            check(base.get_var_from(cf, 2) == 1, f"clue put {i} on_slot not echoed")
            check(base.get_var_from(cf, 3) == cid, f"clue put {i} node {base.get_var_from(cf, 3)}")
            check(base.get_var_from(cf, 5) == 1, f"clue put {i} deduced flag not echoed")
        if i == 2:
            check(get_var(rep, 4) == 1002103,
                  f"third put finished_phase expected 1002103, got {get_var(rep, 4)}")

    last = put_rows[-1]
    check(any(cmd == 10709 for cmd, _ in last["decoded"]),
          "third clue put did not push a 10709 case update")
    upd = [u for u in task_updates(last) if u[0] == 11003]
    check(any(s == 11003221 for _, s, _ in upd),
          f"third clue put did not advance task 11003 to step 11003221: {upd}")
    echoes = []
    for b in replies_of(last, 10304):
        echoes.append((get_var(b, 2), get_var(b, 3)))
    check((1100322000, 1) in echoes,
          f"third clue put missing 10304 echo for action 1100322000 progress 1: {echoes}")

    cs = read_case(data_dir, acct)
    check(set(cs.get("clue_on_slot") or {}) == {"1002201", "1002202", "1002203"},
          f"authoritative clue_on_slot incomplete: {cs.get('clue_on_slot')}")
    check({int(x) for x in cs.get("clue_deduced") or []} == {1002201, 1002202, 1002203},
          f"authoritative clue_deduced incomplete: {cs.get('clue_deduced')}")
    check(1002103 in (cs.get("finished_stages") or []),
          f"stage 1002103 not finished: {cs.get('finished_stages')}")
    check(cs.get("stages", {}).get("1002") == 1002103,
          f"finished phase not 1002103: {cs.get('stages')}")
    check(cs.get("current_stage", {}).get("1002") == 1002104,
          f"next stage expected 1002104, got {cs.get('current_stage')}")
    t = read_task(data_dir, acct)
    check(t.get("task_id") == 11003 and t.get("step_idx") == 32,
          f"persisted task not advanced to step 32: {t}")

    # Reconnect must not duplicate the advancement or lose deduction state.
    rows = rp.run(acct, base.login(acct))
    check(not any(s == 11003221 for _, s, _ in [u for r in rows for u in task_updates(r)]),
          "reconnect emitted duplicate task advancement")
    check(read_task(data_dir, acct).get("step_idx") == 32,
          "reconnect changed persisted task step")
    check(set(read_case(data_dir, acct).get("clue_on_slot") or {}) == {"1002201", "1002202", "1002203"},
          "reconnect lost clue_on_slot state")

    # ------------------------------------------------------------------
    # Atomic rejection: put with one unknown clue must fail without mutation.
    # ------------------------------------------------------------------
    acct2 = new_account("rej")
    seed_stuck_state(data_dir, acct2)
    rows = rp.run(acct2, base.login(acct2) + [(10702, fb(1, fv(1, 1002201)) + fb(1, fv(1, 999999)))])
    L = len(base.login(acct2))
    reps = replies_of(rows[L], 10703)
    check(bool(reps) and get_var(reps[0], 1) == 1,
          f"invalid clue put must return result=1: {[get_var(b, 1) for b in reps]}")
    cs2 = read_case(data_dir, acct2)
    check(not (cs2.get("clue_on_slot") or {}), f"invalid put mutated clue_on_slot: {cs2.get('clue_on_slot')}")
    check(not (cs2.get("clue_deduced") or []), f"invalid put mutated clue_deduced: {cs2.get('clue_deduced')}")
    check(1002103 not in (cs2.get("finished_stages") or []), "invalid put finished stage")

    # ------------------------------------------------------------------
    # Conclusion stage 1002104 is Task-advanced by action 1100500301
    # (task 11005 step 11005003, server_target_type 34). Reporting that
    # action must finish 1002104 and leave the case on Auto stage 1002105.
    # ------------------------------------------------------------------
    acct3 = new_account("concl")
    rid = base.role_id_for(acct3)
    progress3 = {
        "role_id": rid, "gender": 1, "role_name": "Tester",
        "second_role_name": "Partner", "named": True, "map_id": 100001001001,
        "task": {"task_id": 11005, "task_type": 1, "step_idx": 2, "progress": [],
                 "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]},
        "items": [],
    }
    (data_dir / f"progress_{acct3}.json").write_text(json.dumps(progress3))
    prog3 = {
        "migrated": 2,
        "case": {
            "evidence": {}, "stages": {"1002": 1002103}, "played_videos": [],
            "unlocked_cases": [1001, 1002], "hidden_cases": [], "finished_cases": [],
            "clue_owned": {"1002201": 1, "1002202": 1, "1002203": 1},
            "clue_on_slot": {"1002201": 1002201, "1002202": 1002202, "1002203": 1002203},
            "clue_deduced": [1002201, 1002202, 1002203],
            "current_stage": {"1002": 1002104},
            "finished_stages": [1002101, 1002102, 1002103],
            "published_phases": {}, "ending_phases": {}, "reward_claimed": [],
        },
        "task_finish_claimed": [11002, 11003],
        "completed_tasks": [91001, 91003],
    }
    (data_dir / f"prog_{acct3}.json").write_text(json.dumps(prog3))
    rows = rp.run(acct3, base.login(acct3) + [
        (10303, fv(1, 1100500300) + fv(2, 1) + fv(3, 1)),
        (10303, fv(1, 1100500301) + fv(2, 1) + fv(3, 1)),
    ])
    L3 = len(base.login(acct3))
    echoes3 = []
    for r3 in rows[L3:L3 + 2]:
        echoes3.extend((get_var(b, 2), get_var(b, 3)) for b in replies_of(r3, 10304))
    check((1100500301, 1) in echoes3, f"conclusion action missing 10304 echo: {echoes3}")
    cs3 = read_case(data_dir, acct3)
    check(1002104 in (cs3.get("finished_stages") or []),
          f"conclusion stage 1002104 not finished: {cs3.get('finished_stages')}")
    check(cs3.get("current_stage", {}).get("1002") == 1002105,
          f"after conclusion expected Auto stage 1002105, got {cs3.get('current_stage')}")
    t3 = read_task(data_dir, acct3)
    check(t3.get("task_id") == 11005 and t3.get("step_idx") == 3,
          f"task 11005 did not advance past conclusion step 11005003: {t3}")

    for a in accounts:
        cleanup_account(data_dir, a)

    if failures:
        print("FAIL: evidence board lifecycle")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: evidence board clue-put lifecycle (real client shape, deduction, stage 1002103, task wait 1100322000, persistence, atomic rejection)")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Focused regressions for letter wait predicates (server_target_type 41 p2=0 and 50).

Evidence: docs/LETTER-PREDICATE-EVIDENCE.md (authored tables + client Lua +
captured read/reply flow; no official capture contains these rows).

Coverage (no seeded read/reply completion state; protocol actions produce it):
  * type41 p2=0 action 11100100101 (task 111001 step 111001001, letter 31150009):
    - unread/no reply pending on login and 10303 (1202 barrier)
    - 23005 option 0, wrong option 5001, invalid letter 0/missing option and
      unknown letter rejected with no task advance
    - valid reply on an unrelated delivered letter 31150008/6001 does not
      satisfy the 111001 wait
    - exact authored single option 31150009/46001 advances 10302 step + 10304
      echo in the same 23005 burst, persists letters_replied, reconnects, and
      duplicate reply/10303 does not double advance
  * type50 read gate (all four authored rows):
      11100400200 -> 31150056, 11101700101 -> 31150078,
      8080100200 -> 31150091 (side task), 2100100200 -> 31150092
    - delivered/unread (23002 state 1) does not advance; 23003 id 0 and reading
      an unrelated delivered letter 31150009 do not advance; pending 10303 is
      rejected with 1202
    - 23003 target letter produces same-burst 23004 + 10302/10304 advance,
      persists letters_read, reconnects, duplicate 23003/10303 does not
      double advance
    - 21001's letter is seeded only in the story_letters delivery store
      (trigger task 11010 is not active) and is still pending until 23003.

Fresh accounts use the itestlw prefix; saves are written under --data-dir.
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
from test_server_waits import (  # noqa: E402
    Replay,
    action_echoes,
    cleanup_account,
    read_prog,
    read_progress,
    read_task_progress,
    seed_prog,
    seed_progress,
    task_updates_in,
)

fv = base.fv
get_var = base.get_var
get_bytes = base.get_bytes
get_var_from = base.get_var_from
parse_fields = base.parse_fields
replies_of = base.replies_of


def seed_letters(data_dir, account, delivered):
    (data_dir / f"story_letters_{account}.json").write_text(
        json.dumps({"schema": 1, "delivered": list(delivered)})
    )


def letter_recvs(row):
    """(letter_id, state) from 23002 frames in one reply row."""
    out = []
    for body in replies_of(row, 23002):
        inner = get_bytes(body, 1)
        if not inner:
            continue
        lf = parse_fields(inner[0])
        out.append((get_var_from(lf, 1), get_var_from(lf, 2)))
    return out


def all_letter_recvs(rows):
    out = []
    for row in rows:
        out.extend(letter_recvs(row))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002, help="gateway port of the isolated test server")
    ap.add_argument("--http-port", type=int, default=8082, help="HTTP directory port of the isolated test server")
    ap.add_argument("--data-dir", default=str(ROOT / "data"), help="TINSLEY_DATA_DIR of the isolated test server")
    ap.add_argument(
        "--tools-exe",
        default=str(ROOT / "target" / "release" / "tinsley-tools.exe"),
    )
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    if not (data_dir / "tasks.json").exists():
        raise SystemExit(f"data dir missing tasks.json: {data_dir}")
    tools_exe = Path(args.tools_exe)
    if not tools_exe.exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {tools_exe}")

    rp = Replay(args.port, tools_exe, data_dir)
    failures = []
    accounts = []
    doc = json.loads((data_dir / "tasks.json").read_text())
    stamp = str(int(time.time()))[-6:]
    L = len(base.login("probe"))

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def new_account(tag):
        acct = f"itestlw{tag}{stamp}"
        accounts.append(acct)
        return acct

    def login_run(acct, extra=None):
        return rp.run(acct, base.login(acct) + (extra or []))

    def step_index(tid, sid):
        return doc["tasks"][str(tid)]["steps"].index(str(sid))

    def companion_client_actions(sid, aid):
        acts = ((doc.get("steps") or {}).get(str(sid), {}) or {}).get("actions", [])
        out = []
        for a in acts:
            if str(a) == str(aid):
                continue
            adef = ((doc.get("actions") or {}).get(str(a), {}) or {})
            if int(adef.get("server_target_type", 0)) == 0:
                out.append(int(a))
        return out

    def complete_companions(acct, tid, sid, aid, idx, label, side=False):
        """Drive authored client-only actions on the same step via 10303.

        The wait action alone is necessary but not sufficient to finish a
        multi-action step; the real client reports the companion OpenLetterUI
        / guide action first. The wait must stay pending until the letter
        predicate is satisfied.
        """
        for c_aid in companion_client_actions(sid, aid):
            rows = login_run(acct, [(10303, fv(1, c_aid) + fv(2, 1) + fv(3, 1))])
            row = rows[L]
            rep = replies_of(row, 10304)
            check(bool(rep) and (get_var(rep[0], 1) or 0) == 0,
                  f"{label}: companion client action {c_aid} report failed: {[b.hex() for b in rep]}")
            assert_no_updates(row, tid, f"{label}: companion client action {c_aid}")
            assert_task_pending(acct, tid, idx, side)

    def persisted_step(acct, tid, side=False):
        if side:
            return ((read_prog(data_dir, acct).get("side_tasks") or {}).get(str(tid)) or {}).get("step_idx")
        return read_task_progress(data_dir, acct).get("step_idx")

    def assert_task_pending(acct, tid, idx, side=False):
        check(persisted_step(acct, tid, side) == idx,
              f"pending step changed for task {tid}: {persisted_step(acct, tid, side)} != {idx}")

    def assert_no_updates(row, tid, msg):
        upd = task_updates_in([row], tid)
        check(not upd, f"{msg}: unexpected task updates for {tid}: {upd}")

    def check_pending_login(acct, tid, idx, aid, label, side=False):
        rows = login_run(acct)
        upd = task_updates_in(rows, tid)
        check(not upd, f"{label}: unsatisfied login emitted task updates for {tid}: {upd}")
        check(not action_echoes(rows, aid), f"{label}: unsatisfied login echoed server action {aid}")
        assert_task_pending(acct, tid, idx, side)
        return rows

    def report_pending(acct, tid, idx, aid, label, side=False):
        rows = login_run(acct, [(10303, fv(1, aid) + fv(2, 1) + fv(3, 1))])
        row = rows[L]
        rep = replies_of(row, 10304)
        check(bool(rep) and (get_var(rep[0], 1) or 0) != 0,
              f"{label}: pending 10303 report was not rejected (1202): {[b.hex() for b in rep]}")
        assert_no_updates(row, tid, f"{label}: pending 10303")
        assert_task_pending(acct, tid, idx, side)

    def reconnect_unchanged(acct, tid, idx, label, side=False):
        before_task = persisted_step(acct, tid, side)
        rows = login_run(acct)
        upd = task_updates_in(rows, tid)
        check(not upd, f"{label}: reconnect emitted duplicate task updates for {tid}: {upd}")
        after_task = persisted_step(acct, tid, side)
        check(before_task == after_task == idx,
              f"{label}: reconnect changed persisted step for {tid}: before={before_task} after={after_task} expected={idx}")

    def duplicate_report_no_double(acct, tid, idx, aid, label, side=False):
        before = persisted_step(acct, tid, side)
        rows = login_run(acct, [(10303, fv(1, aid) + fv(2, 1) + fv(3, 1))])
        row = rows[L]
        upd = task_updates_in([row], tid)
        check(not any(u != 3 for _, _, u in upd),
              f"{label}: duplicate 10303 for completed action {aid} double-advanced {tid}: {upd}")
        after = persisted_step(acct, tid, side)
        check(before == after, f"{label}: duplicate 10303 changed persisted step for {tid}: {before} -> {after}")

    # =====================================================================
    # Type 41 p2=0: task 111001 step 111001001 action 11100100101,
    # letter 31150009 ReplyTemp 46 -> unique authored option 46001.
    # =====================================================================
    label = "type41-p2zero"
    acct = new_account("l41p0")
    tid, sid, aid = 111001, "111001001", 11100100101
    idx = step_index(tid, sid)
    next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
    seed_progress(data_dir, acct, tid, idx)
    seed_prog(data_dir, acct)
    # Unrelated delivered letter 31150008 (ReplyTemp 6, option 6001) proves a
    # valid reply on another letter does not satisfy 11100100101.
    seed_letters(data_dir, acct, [31150008])

    rows = check_pending_login(acct, tid, idx, aid, label)
    recvs = all_letter_recvs(rows)
    check((31150009, 1) in recvs,
          f"{label}: login did not deliver Event=3 letter 31150009 unread state 1: {recvs}")
    prog = read_prog(data_dir, acct)
    check(not (prog.get("letters_replied") or []), f"{label}: seeded letters_replied unexpectedly: {prog.get('letters_replied')}")
    check(not (prog.get("letters_read") or []), f"{label}: seeded letters_read unexpectedly: {prog.get('letters_read')}")

    report_pending(acct, tid, idx, aid, label)

    # Invalid/wrong replies must be rejected or ignored without advancing.
    invalid_bodies = [
        ("zero option", fv(1, 31150009) + fv(2, 0)),
        ("wrong option 5001", fv(1, 31150009) + fv(2, 5001)),
        ("letter 0", fv(1, 0) + fv(2, 46001)),
        ("missing option", fv(1, 31150009)),
        ("unknown letter", fv(1, 99999999) + fv(2, 1)),
    ]
    for desc, body in invalid_bodies:
        rows = login_run(acct, [(23005, body)])
        row = rows[L]
        rsp = replies_of(row, 23006)
        check(bool(rsp) and (get_var(rsp[0], 1) or 0) != 0,
              f"{label}: {desc} reply was not rejected: {rsp[0].hex() if rsp else None}")
        assert_no_updates(row, tid, f"{label}: {desc} reply")
        assert_task_pending(acct, tid, idx)
        prod = [tuple(x) for x in (read_prog(data_dir, acct).get("letters_replied") or [])]
        check(not any(l == 31150009 for l, _ in prod),
              f"{label}: {desc} reply persisted 31150009 reply: {prod}")

    # Valid reply on unrelated delivered letter must succeed but not satisfy.
    rows = login_run(acct, [(23005, fv(1, 31150008) + fv(2, 6001))])
    row = rows[L]
    rsp = replies_of(row, 23006)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == 31150008,
          f"{label}: unrelated delivered reply 31150008/6001 failed: {rsp[0].hex() if rsp else None}")
    assert_no_updates(row, tid, f"{label}: unrelated letter reply")
    assert_task_pending(acct, tid, idx)
    prod = [tuple(x) for x in (read_prog(data_dir, acct).get("letters_replied") or [])]
    check([31150008, 6001] in [list(x) for x in prod] or (31150008, 6001) in prod,
          f"{label}: unrelated reply not persisted as expected: {prod}")

    # Real client also reports the same-step OpenLetterUI client action
    # (11100100100); the reply wait must stay pending after that report.
    complete_companions(acct, tid, sid, aid, idx, label)

    # Exact unique authored option 46001 satisfies p2=0 in the same burst.
    rows = login_run(acct, [(23005, fv(1, 31150009) + fv(2, 46001))])
    row = rows[L]
    rsp = replies_of(row, 23006)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == 31150009,
          f"{label}: target reply 31150009/46001 failed: {rsp[0].hex() if rsp else None}")
    upd = task_updates_in([row], tid)
    check(any(s == int(next_sid) for _, s, _ in upd),
          f"{label}: 23005 reply did not emit 10302 step advance {tid}->{next_sid} in same burst: {upd}")
    echoes = action_echoes([row], aid)
    check(any(ok == 0 and prog_val >= 1 for ok, prog_val in echoes),
          f"{label}: 23005 reply missing 10304 echo/progress for {aid} in same burst: {echoes}")
    check(persisted_step(acct, tid) == idx + 1,
          f"{label}: persisted step_idx expected {idx + 1}: {read_task_progress(data_dir, acct)}")
    prog = read_prog(data_dir, acct)
    replied = [tuple(x) for x in (prog.get("letters_replied") or [])]
    read_ids = prog.get("letters_read") or []
    check((31150009, 46001) in replied,
          f"{label}: persisted letters_replied missing (31150009, 46001): {replied}")
    check(31150009 in read_ids, f"{label}: persisted letters_read missing 31150009: {read_ids}")

    reconnect_unchanged(acct, tid, idx + 1, label)
    # Duplicate reply (idempotent 23006) and duplicate report must not advance.
    before = read_task_progress(data_dir, acct)
    rows = login_run(acct, [(23005, fv(1, 31150009) + fv(2, 46001))])
    row = rows[L]
    rsp = replies_of(row, 23006)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0,
          f"{label}: duplicate reply 31150009/46001 not idempotent: {rsp[0].hex() if rsp else None}")
    assert_no_updates(row, tid, f"{label}: duplicate reply")
    check(read_task_progress(data_dir, acct) == before, f"{label}: duplicate reply changed persisted task")
    duplicate_report_no_double(acct, tid, idx + 1, aid, label)

    # =====================================================================
    # Type 50: letter READ gate for all four authored rows.
    # =====================================================================
    rows_spec = [
        dict(key="111004", tid=111004, sid="111004002", aid=11100400200,
             letter=31150056, next_sid="111004003", delivers_on_login=True, side=False),
        dict(key="111017", tid=111017, sid="111017001", aid=11101700101,
             letter=31150078, next_sid="111017002", delivers_on_login=True, side=False),
        dict(key="80801", tid=80801, sid="80801002", aid=8080100200,
             letter=31150091, next_sid="80801003", delivers_on_login=True, side=True),
        dict(key="21001", tid=21001, sid="21001002", aid=2100100200,
             letter=31150092, next_sid="21001003", delivers_on_login=False, side=False),
    ]

    for spec in rows_spec:
        tid = spec["tid"]
        aid = spec["aid"]
        letter = spec["letter"]
        side = spec["side"]
        label = f"type50-{spec['key']}"
        idx = step_index(tid, spec["sid"])
        next_sid = doc["tasks"][str(tid)]["steps"][idx + 1]
        acct = new_account("l50" + spec["key"])
        if side:
            # 80801 is an active side task; seed a neutral pending main task so
            # login runs the task/side-task paths and deliver_story_letters_active.
            bg_tid = 111004
            seed_progress(data_dir, acct, bg_tid, step_index(bg_tid, "111004002"))
            seed_prog(data_dir, acct, side_tasks={
                str(tid): {
                    "task_id": tid, "task_type": 1, "step_idx": idx,
                    "progress": [], "finished": [], "subquest": False,
                }
            })
        else:
            seed_progress(data_dir, acct, tid, idx)
            seed_prog(data_dir, acct)
        # 31150009 is an unrelated delivered letter for the negative read check.
        # 21001's letter 31150092 has an Event=3 trigger on ancestor task 11010,
        # not on 21001, so seed only its delivery record (no read/reply state).
        if spec["delivers_on_login"]:
            seed_letters(data_dir, acct, [31150009])
        else:
            seed_letters(data_dir, acct, [31150009, letter])

        rows = check_pending_login(acct, tid, idx, aid, label, side=side)
        recvs = all_letter_recvs(rows)
        if spec["delivers_on_login"]:
            check((letter, 1) in recvs,
                  f"{label}: login did not deliver letter {letter} unread state 1: {recvs}")
        else:
            check((letter, 1) not in recvs,
                  f"{label}: letter {letter} unexpectedly delivered by active task {tid}: {recvs}")
            check(letter in json.loads((data_dir / f"story_letters_{acct}.json").read_text()).get("delivered", []),
                  f"{label}: delivery fixture for {letter} missing")
        before_prog = read_prog(data_dir, acct)
        check(not (before_prog.get("letters_read") or []),
              f"{label}: seeded letters_read unexpectedly: {before_prog.get('letters_read')}")
        check(not (before_prog.get("letters_replied") or []),
              f"{label}: seeded letters_replied unexpectedly: {before_prog.get('letters_replied')}")

        # Pending 10303 is rejected with 1202 and does not advance.
        report_pending(acct, tid, idx, aid, label, side=side)

        # Invalid 23003 id 0 does not record read state or advance.
        rows = login_run(acct, [(23003, fv(1, 0))])
        row = rows[L]
        rsp = replies_of(row, 23004)
        check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and (get_var(rsp[0], 2) or 0) == 0,
              f"{label}: invalid 23003 id 0 response unexpected: {rsp[0].hex() if rsp else None}")
        assert_no_updates(row, tid, f"{label}: 23003 id 0")
        assert_task_pending(acct, tid, idx, side)
        check(0 not in (read_prog(data_dir, acct).get("letters_read") or []),
              f"{label}: 23003 id 0 polluted letters_read")

        # Reading an unrelated delivered letter must not satisfy the wait.
        rows = login_run(acct, [(23003, fv(1, 31150009))])
        row = rows[L]
        rsp = replies_of(row, 23004)
        check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == 31150009,
              f"{label}: unrelated 23003 31150009 failed: {rsp[0].hex() if rsp else None}")
        assert_no_updates(row, tid, f"{label}: unrelated 23003")
        assert_task_pending(acct, tid, idx, side)
        unrel_read = read_prog(data_dir, acct).get("letters_read") or []
        check(31150009 in unrel_read, f"{label}: unrelated read not persisted: {unrel_read}")
        check(letter not in unrel_read, f"{label}: target letter {letter} marked read by unrelated 23003: {unrel_read}")

        # Drive the same-step client-only companion action where authored
        # (OpenLetterUI for 111017, guide 3001 for 111004); wait stays pending.
        complete_companions(acct, tid, spec["sid"], aid, idx, label, side=side)

        # Reading the target letter advances in the same 23004 burst.
        rows = login_run(acct, [(23003, fv(1, letter))])
        row = rows[L]
        rsp = replies_of(row, 23004)
        check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == letter,
              f"{label}: target 23003 {letter} failed: {rsp[0].hex() if rsp else None}")
        upd = task_updates_in([row], tid)
        check(any(s == int(next_sid) for _, s, _ in upd),
              f"{label}: 23003 {letter} did not emit 10302 step advance {tid}->{next_sid} in same burst: {upd}")
        echoes = action_echoes([row], aid)
        check(any(ok == 0 and prog_val >= 1 for ok, prog_val in echoes),
              f"{label}: 23003 {letter} missing 10304 echo/progress for {aid} in same burst: {echoes}")
        check(persisted_step(acct, tid, side) == idx + 1,
              f"{label}: persisted step_idx expected {idx + 1}: step={persisted_step(acct, tid, side)}")
        prog = read_prog(data_dir, acct)
        read_ids = prog.get("letters_read") or []
        check(letter in read_ids, f"{label}: persisted letters_read missing {letter}: {read_ids}")
        check(not (prog.get("letters_replied") or []),
              f"{label}: reply state unexpectedly created by read: {prog.get('letters_replied')}")

        reconnect_unchanged(acct, tid, idx + 1, label, side=side)
        # Duplicate 23003 must be accepted idempotently without task change.
        before_step = persisted_step(acct, tid, side)
        rows = login_run(acct, [(23003, fv(1, letter))])
        row = rows[L]
        rsp = replies_of(row, 23004)
        check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0 and get_var(rsp[0], 2) == letter,
              f"{label}: duplicate 23003 {letter} response unexpected: {rsp[0].hex() if rsp else None}")
        assert_no_updates(row, tid, f"{label}: duplicate 23003")
        check(persisted_step(acct, tid, side) == before_step,
              f"{label}: duplicate 23003 changed persisted task {tid}")
        duplicate_report_no_double(acct, tid, idx + 1, aid, label, side=side)

    for a in accounts:
        cleanup_account(data_dir, a)

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(
        f"PASS: letter waits type41 p2=0 (unique authored option 46001) and type50 read gate "
        f"across {len(accounts)} itestlw accounts against gate port {args.port}"
    )


if __name__ == "__main__":
    main()

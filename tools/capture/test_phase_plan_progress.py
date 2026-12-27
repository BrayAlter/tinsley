#!/usr/bin/env python3
"""Phase Plan Combat Training (newbie 105) progression regression.

Covers:
  * 20204 victory for authored Combat Training dungeon 201011 commits the
    finish count and emits 10852 with newbie 105 progress 1 + is_finish;
  * 20204 defeat (victory=0) returns a success-looking 20205 result 0 but does
    not commit a finish, does not advance newbie 105 and emits no 10852;
  * an unrelated dungeon (203011) commits its own count without advancing
    newbie 105 or emitting 10852;
  * another authored args id (201012) also satisfies need-1 row 105;
  * 10855/10856 claims row 105's authored reward once, persists it, and a
    reconnect/duplicate claim does not grant it again or re-push 10852;
  * unrelated Phase Plan rows (103 house count, 104) stay untouched.

Synthetic accounts use the itestpp prefix; saves are written under --data-dir.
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
    cleanup_account,
    read_prog,
    seed_prog,
    seed_progress,
)

fv, fb = base.fv, base.fb
parse_fields = base.parse_fields
get_var = base.get_var
replies_of = base.replies_of


def newbie_entries(body, field):
    """Map newbie id -> dict(progress, finished, reward) from a 10851/10852 body."""
    out = {}
    for f, w, v in parse_fields(body):
        if f != field or w != 2:
            continue
        inner = parse_fields(v)
        nid = next((x for ff, ww, x in inner if ff == 1 and ww == 0), None)
        if nid is None:
            continue
        vals = {ff: x for ff, ww, x in inner if ww == 0}
        out[nid] = {
            "progress": vals.get(2, 0),
            "finished": vals.get(3, 0) == 1,
            "reward": vals.get(4, 0) == 1,
        }
    return out


def newbie_from_reply(rows, cmd, field=1):
    """Merge a newbie update/query body across one or more decoded reply frames."""
    out = {}
    for row in rows:
        for body in replies_of(row, cmd):
            out.update(newbie_entries(body, field))
    return out


def newbie_state(data_dir, account):
    path = Path(data_dir) / f"newbie_{account}.json"
    if not path.exists():
        return {}
    doc = json.loads(path.read_text())
    return doc.get("newbies", {})


def prog_finishes(data_dir, account):
    return (read_prog(data_dir, account).get("dungeon") or {}).get("finish_counts", {})


def bag_count(data_dir, account, item_id):
    doc = json.loads((Path(data_dir) / f"progress_{account}.json").read_text())
    return sum(c for i, c in doc.get("items", []) if i == item_id)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41199)
    ap.add_argument("--http-port", type=int, default=8199)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    tools_exe = Path(args.tools_exe)
    if not (data_dir / "newbie.json").exists():
        raise SystemExit(f"data dir missing newbie.json: {data_dir}")
    if not tools_exe.exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {tools_exe}")

    rp = Replay(args.port, tools_exe, data_dir)
    stamp = str(int(time.time()))[-6:]
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def fresh_account(tag):
        acct = f"itestpp{tag}{stamp}"
        cleanup_account(data_dir, acct)
        rid = base.role_id_for(acct)
        seed_progress(data_dir, acct, 11003, 0, finished=[[10001, 1], [11001, 1], [11002, 1]])
        seed_prog(data_dir, acct, wallet={"1": 0})
        return acct, rid

    # --- Scenario A: defeat guard, then Combat Training 201011 victory + claim/reconnect.
    acct, rid = fresh_account("a")
    login = base.login(acct)
    L = len(login)
    rows = rp.run(acct, login + [
        (10850, b""),                                        # L+0 baseline
        (20202, fv(1, 201011) + fv(3, 1)),                   # L+1 enter 201011
        (20208, fb(1, fv(1, 201011) + fv(2, 11411101))),     # L+2 battle current
        (20204, fv(1, 201011) + fv(2, 0)),                   # L+3 defeat
    ])

    # Baseline 10851: row 105 not progressed; unrelated rows untouched.
    base_newbies = newbie_from_reply([rows[L + 0]], 10851, field=3)
    check(base_newbies.get(105, {}).get("progress", 0) == 0,
          f"baseline 105 should be 0: {base_newbies.get(105)}")
    check(not base_newbies.get(105, {}).get("finished", False),
          f"baseline 105 should not be finished: {base_newbies.get(105)}")
    check(base_newbies.get(104, {}).get("progress", 0) == 0,
          f"baseline 104 should be 0: {base_newbies.get(104)}")

    # Unrelated login/setup 10852s are allowed for stage unlock, but defeat row must not emit one.
    defeat_reps = replies_of(rows[L + 3], 20205)
    check(bool(defeat_reps), "defeat 20204 missing 20205 reply")
    check(bool(defeat_reps) and (get_var(defeat_reps[0], 1) or 0) == 0,
          f"defeat 20205 should look like result 0: {[get_var(x, 1) for x in defeat_reps]}")
    check(not replies_of(rows[L + 3], 10852),
          "defeat must not emit 10852")
    check("201011" not in prog_finishes(data_dir, acct),
          f"defeat must not increment finish count: {prog_finishes(data_dir, acct)}")
    persisted_defeat = newbie_state(data_dir, acct)
    check(persisted_defeat.get("105", {}).get("progress", 0) == 0,
          f"defeat persisted 105 progress: {persisted_defeat.get('105')}")

    # New session (reconnect after defeat): 20204 victory emits 10852 with newbie
    # 105 progress 1/finished in the same reply row, then claim once.
    login_a2 = base.login(acct)
    LA2 = len(login_a2)
    rows_a2 = rp.run(acct, login_a2 + [
        (20204, fv(1, 201011) + fv(2, 1)),   # LA2+0 victory
        (10850, b""),                        # LA2+1 query
        (10855, fv(1, 105)),                 # LA2+2 claim 105
        (10855, fv(1, 105)),                 # LA2+3 duplicate
    ])
    vict_reps = replies_of(rows_a2[LA2 + 0], 20205)
    check(bool(vict_reps) and (get_var(vict_reps[0], 1) or 0) == 0,
          f"victory 20205 result wrong: {[get_var(x, 1) for x in vict_reps]}")
    push = newbie_from_reply([rows_a2[LA2 + 0]], 10852, field=1)
    check(105 in push, f"victory did not emit 10852 for newbie 105: {push}")
    check(push.get(105, {}).get("progress") == 1,
          f"10852 newbie 105 progress wrong: {push.get(105)}")
    check(push.get(105, {}).get("finished") is True,
          f"10852 newbie 105 should be finished: {push.get(105)}")
    check(prog_finishes(data_dir, acct).get("201011") == 1,
          f"finish count for 201011 not persisted: {prog_finishes(data_dir, acct)}")
    persisted = newbie_state(data_dir, acct)
    check(persisted.get("105", {}).get("progress") == 1 and
          persisted.get("105", {}).get("finished") is True,
          f"newbie 105 not persisted finished: {persisted.get('105')}")
    check(persisted.get("103", {}).get("progress", 0) == 0,
          f"unrelated house row 103 changed: {persisted.get('103')}")
    check(persisted.get("104", {}).get("progress", 0) == 0,
          f"unrelated row 104 changed: {persisted.get('104')}")

    # 10851 query reflects finished row 105.
    q_newbies = newbie_from_reply([rows_a2[LA2 + 1]], 10851, field=3)
    check(q_newbies.get(105, {}).get("progress") == 1 and
          q_newbies.get(105, {}).get("finished") is True,
          f"10851 after victory missing 105 finished: {q_newbies.get(105)}")

    # Claim 105 once: authored rewards 770004=800 (team exp) + 14020001=3 (bag).
    claim_reps = replies_of(rows_a2[LA2 + 2], 10856)
    check(bool(claim_reps) and (get_var(claim_reps[0], 2) or 0) == 105,
          f"10856 claim reply wrong: {claim_reps}")
    check(bag_count(data_dir, acct, 14020001) == 3,
          f"claim reward item 14020001=3 missing: {bag_count(data_dir, acct, 14020001)}")
    claimed = newbie_state(data_dir, acct).get("105", {})
    check(claimed.get("claimed") is True,
          f"claim 105 not persisted: {claimed}")
    # Duplicate claim must not grant the bag reward again.
    reps2 = replies_of(rows_a2[LA2 + 3], 10856)
    check(bool(reps2), "duplicate 10855 missing 10856 reply")
    check(bag_count(data_dir, acct, 14020001) == 3,
          f"duplicate claim duplicated reward: {bag_count(data_dir, acct, 14020001)}")

    # Reconnect again: repeat victory after row 105 already finished must not
    # re-emit 10852 (metric unchanged), finish count still increments, and a
    # duplicate claim in the new session still grants nothing.
    login_a3 = base.login(acct)
    LA3 = len(login_a3)
    rows_a3 = rp.run(acct, login_a3 + [
        (20204, fv(1, 201011) + fv(2, 1)),   # LA3+0 repeat victory
        (10850, b""),                        # LA3+1 query
        (10855, fv(1, 105)),                 # LA3+2 duplicate claim
    ])
    check(not replies_of(rows_a3[LA3 + 0], 10852),
          "repeat victory must not re-emit 10852 for already finished 105")
    check(prog_finishes(data_dir, acct).get("201011") == 2,
          f"repeat victory finish count wrong: {prog_finishes(data_dir, acct)}")
    check(not replies_of(rows_a3[LA3 + 1], 10852),
          "10850 reconnect query unexpectedly pushed 10852")
    q2 = newbie_from_reply([rows_a3[LA3 + 1]], 10851, field=3)
    check(q2.get(105, {}).get("progress") == 1 and
          q2.get(105, {}).get("finished") is True,
          f"reconnect lost 105 progress: {q2.get(105)}")
    check(bag_count(data_dir, acct, 14020001) == 3,
          "reconnect/duplicate claim duplicated reward bag items")
    check(newbie_state(data_dir, acct).get("105", {}).get("claimed") is True,
          "reconnect lost 105 claimed state")

    # --- Scenario B: unrelated dungeon 203011 finish must not advance 105 or emit 10852.
    acct_b, _ = fresh_account("b")
    login_b = base.login(acct_b)
    LB = len(login_b)
    reqs_b = login_b + [
        (10850, b""),                         # LB+0
        (20204, fv(1, 203011) + fv(2, 1)),    # LB+1 unrelated victory
        (10850, b""),                         # LB+2 query
    ]
    rows_b = rp.run(acct_b, reqs_b)
    reps_b = replies_of(rows_b[LB + 1], 20205)
    check(bool(reps_b) and (get_var(reps_b[0], 1) or 0) == 0,
          f"unrelated 203011 finish failed: {[get_var(x, 1) for x in reps_b]}")
    check(prog_finishes(data_dir, acct_b).get("203011") == 1,
          f"unrelated finish count not persisted: {prog_finishes(data_dir, acct_b)}")
    check(not replies_of(rows_b[LB + 1], 10852),
          "unrelated dungeon 203011 must not emit 10852")
    check("201011" not in prog_finishes(data_dir, acct_b),
          f"unrelated dungeon changed 201011: {prog_finishes(data_dir, acct_b)}")
    qb = newbie_from_reply([rows_b[LB + 2]], 10851, field=3)
    check(qb.get(105, {}).get("progress", 0) == 0 and
          not qb.get(105, {}).get("finished", False),
          f"unrelated dungeon advanced 105: {qb.get(105)}")
    check(qb.get(104, {}).get("progress", 0) == 0,
          f"unrelated dungeon changed 104: {qb.get(104)}")
    nb_b = newbie_state(data_dir, acct_b)
    check(nb_b.get("105", {}).get("progress", 0) == 0,
          f"unrelated dungeon persisted 105 progress: {nb_b.get('105')}")

    # --- Scenario C: any listed args id (201012) satisfies need-1 row 105.
    acct_c, _ = fresh_account("c")
    login_c = base.login(acct_c)
    LC = len(login_c)
    rows_c = rp.run(acct_c, login_c + [
        (20204, fv(1, 201012) + fv(2, 1)),
        (10850, b""),
    ])
    push_c = newbie_from_reply([rows_c[LC]], 10852, field=1)
    check(push_c.get(105, {}).get("progress") == 1 and
          push_c.get(105, {}).get("finished") is True,
          f"201012 did not satisfy row 105 via args list: {push_c.get(105)}")
    check(prog_finishes(data_dir, acct_c).get("201012") == 1,
          f"201012 finish count wrong: {prog_finishes(data_dir, acct_c)}")

    cleanup_account(data_dir, acct)
    cleanup_account(data_dir, acct_b)
    cleanup_account(data_dir, acct_c)
    if failures:
        print("FAIL: Phase Plan Combat Training progress")
        for msg in failures:
            print(" -", msg)
        raise SystemExit(1)
    print("PASS: Phase Plan 105 Combat Training victory/defeat/unrelated/reconnect guards")


if __name__ == "__main__":
    main()

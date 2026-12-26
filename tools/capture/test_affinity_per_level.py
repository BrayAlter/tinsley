#!/usr/bin/env python3
"""Official per-level affinity EXP, invite/gift lifecycle and rollback shape.

Covers the recorded 1004 progression:
  * P_AffinityLevel.Exp is a per-level requirement; 810 at level 2 -> level 3
    exp 310 (level 2 Exp = 500).
  * 22333 invite grants +30 EXP, returns 22334 fields (uid2, loc3, count4,
    remaining5), decrements the daily invite allowance and persists counts.
  * 22306 invite-gift (+400 for preferred 1004) pushes 23002 letter 31150017
    and 22330 memoir event type 27, and does not invent a 22303 update_type 4.
  * 22335 rollback acknowledgement 22336 has an empty body.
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
import test_affinity_trust as at  # noqa: E402

fv = base.fv
fb = base.fb
login = base.login
replies_of = base.replies_of
parse_fields = base.parse_fields
get_var = base.get_var
get_var_from = base.get_var_from


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41006)
    ap.add_argument("--http-port", type=int, default=8086)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    tasks = json.loads((data_dir / "tasks.json").read_text())
    rp = w.Replay(args.port, Path(args.tools_exe), data_dir)
    failures = []
    stamp = str(int(time.time()))[-6:]

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def seed_account(acct, affinity, items=None):
        idx = tasks["tasks"]["11002"]["steps"].index("11002061")
        w.seed_progress(data_dir, acct, 11002, idx, finished=[[10001, 1], [11001, 1]], items=items or [])
        w.seed_roster(data_dir, acct, [1004])
        w.seed_prog(data_dir, acct, affinity=affinity)

    def call(acct, reqs):
        rows = rp.run(acct, login(acct) + reqs)
        return rows[-1], rows

    def entry(acct):
        row, _ = call(acct, [(22300, b"")])
        rep = replies_of(row, 22301)
        check(bool(rep), f"{acct}: 22301 missing")
        if not rep:
            return {}
        return at.decode_info_list(rep[0]).get(at.owned_uid(1004), {})

    uid = at.owned_uid(1004)

    # Invite EXP + persistence + daily allowance + rollback shape.
    acct = f"itestaffpl{stamp}"
    seed_account(acct, {"levels": {"1004": 2}, "exps": {"1004": 380}, "per_level": {"1004": 1}})
    inv = fv(1, uid) + fv(2, 12100002) + fv(3, 883000)
    row, _ = call(acct, [(22333, inv)])
    rep = replies_of(row, 22334)
    check(bool(rep), "invite: 22334 missing")
    if rep:
        f = parse_fields(rep[0])
        check((get_var_from(f, 2), get_var_from(f, 3), get_var_from(f, 4), get_var_from(f, 5))
              == (uid, 12100002, 1, 1),
              f"invite: 22334 fields wrong: {(get_var_from(f, 1), get_var_from(f, 2), get_var_from(f, 3), get_var_from(f, 4), get_var_from(f, 5))}")
    e = entry(acct)
    check(e.get("level") == 2 and e.get("exp") == 410, f"invite: expected L2 exp410, got {e}")
    row, _ = call(acct, [(22333, inv)])
    row, _ = call(acct, [(22333, inv)])
    rep = replies_of(row, 22334)
    check(bool(rep) and (get_var(rep[0], 1) or 0) == 1, "invite: third daily invite not rejected")
    row, _ = call(acct, [(22335, fv(1, uid) + fv(2, 1))])
    rep = replies_of(row, 22336)
    check(bool(rep) and rep[0] == b"", f"rollback: 22336 must be empty body, got {rep[0].hex() if rep else None}")
    e = entry(acct)
    check(e.get("exp") == 440, f"invite: expected two invites to 440 exp, got {e}")

    # Invite gift: +400 for preferred 1004, level up 410+400=810 -> L3 exp310.
    acct2 = f"itestaffgift{stamp}"
    seed_account(
        acct2,
        {"levels": {"1004": 2}, "exps": {"1004": 410}, "per_level": {"1004": 1}},
        items=[[21900006, 1]],
    )
    gift = fv(1, uid) + fb(2, fv(1, 21900006) + fv(2, 1)) + fv(3, 1)
    row, rows = call(acct2, [(22306, gift)])
    rep = replies_of(row, 22307)
    check(bool(rep) and (get_var(rep[0], 1) or 0) == 0, f"gift: 22307 failed {rep[0].hex() if rep else None}")
    if rep:
        info_raw = base.get_bytes_from(parse_fields(rep[0]), 2) or b""
        info = at.decode_info(info_raw)
        check((info.get("level"), info.get("exp")) == (3, 310),
              f"gift: expected per-level L3 exp310, got {info}")
    # Daily Mission 4 (gift any character, subtype 124) must advance.
    row_d, _ = call(acct2, [(21150, b"")])
    rep_d = replies_of(row_d, 21151)
    if rep_d:
        data = base.get_bytes_from(parse_fields(rep_d[0]), 2) or b""
        ml = base.get_bytes_from(parse_fields(data), 2) or b""
        dprog = {}
        for ff, ww, xx in parse_fields(ml):
            if ff == 1 and ww == 2:
                itf = parse_fields(xx)
                dprog[get_var_from(itf, 1)] = get_var_from(itf, 2) or 0
        check(dprog.get(4) == 1, f"daily gift mission 4 progress expected 1, got {dprog}")
    else:
        check(False, "daily query 21151 missing")
    all_reps = [(c, b) for r in rows for c, b in r["decoded"]]
    check(not any(c == 22303 and (get_var_from(parse_fields(b), 2) or 0) == 4 for c, b in all_reps),
          "gift: invented 22303 update_type 4 still emitted")
    letters = [b for c, b in all_reps if c == 23002]
    check(any((get_var_from(parse_fields(base.get_bytes_from(parse_fields(b), 1) or b""), 1) or 0) == 31150017
              for b in letters),
          "gift: 23002 letter 31150017 missing")
    memoirs = [b for c, b in all_reps if c == 22330]
    check(any((get_var_from(parse_fields(base.get_bytes_from(parse_fields(b), 1) or b""), 3) or 0) == 27
              for b in memoirs),
          "gift: 22330 memoir event type 27 missing")
    e = entry(acct2)
    check((e.get("level"), e.get("exp")) == (3, 310), f"gift: persisted per-level state wrong {e}")
    prog = w.read_prog(data_dir, acct2)
    check(prog.get("affinity", {}).get("per_level", {}).get("1004") == 1,
          "gift: per-level migration marker not persisted")

    for name in (acct, acct2):
        w.cleanup_account(data_dir, name)
    if failures:
        print("FAIL: affinity per-level")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: affinity per-level EXP, invite (+30/limit), invite-gift (+400, letter/memoir), rollback empty")


if __name__ == "__main__":
    main()

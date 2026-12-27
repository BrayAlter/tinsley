#!/usr/bin/env python3
"""Integration coverage for Batch D/E systems implemented on 2026-12-26.

Covers talent activation/attributes, urban memory level/EXP, coffee stage
lifecycle, expose line/region queries + victory count, wind-road unlock and
business reward 22600/22601. Synthetic account only; cleans up afterwards.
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
import test_server_waits as w  # noqa: E402
import test_affinity_trust as at  # noqa: E402

fv, fb, login = base.fv, base.fb, base.login
replies_of, parse_fields = base.replies_of, base.parse_fields
get_var, get_var_from = base.get_var, base.get_var_from


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41100)
    ap.add_argument("--http-port", type=int, default=0)
    ap.add_argument("--data-dir", required=True)
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data = Path(args.data_dir)
    rp = w.Replay(args.port, Path(args.tools_exe), data)
    fails = []
    stamp = str(int(time.time()))[-7:]

    def check(cond, msg):
        if not cond:
            fails.append(msg)

    def run(acct, reqs):
        rows = rp.run(acct, login(acct) + reqs)
        return rows

    def reps_of_cmd(rows, cmd):
        return [b for r in rows for c, b in r["decoded"] if c == cmd]

    acct = f"itestbde{stamp}"
    # Keep login off the provisional 11002 newcomer grant and task completion.
    # This suite tests activity and talent rewards, not story reward recovery.
    w.seed_progress(
        data, acct, 11002, 0,
        finished=[],
        items=[[11401001, 10]],
    )
    w.seed_roster(data, acct, [1001])
    w.seed_prog(data, acct, wallet={"1": 10000}, dungeon={"finish_counts": {"204051": 1}})
    uid = at.owned_uid(1001)

    # ---- Talent query/upgrade node 6 ----
    rows = run(acct, [(10500, b"")])
    tq = reps_of_cmd(rows, 10501)
    check(bool(tq), "talent query 10501 missing")
    uid = 0
    if tq:
        for fn, wt, v in parse_fields(tq[0]):
            if fn == 2 and wt == 2:
                uid = get_var_from(parse_fields(v), 1) or 0
                break
    check(uid != 0, "talent query did not include owned 1001 instance")
    initial_prog = w.read_prog(data, acct)
    initial_progress = w.read_progress(data, acct)
    check(initial_prog.get("wallet", {}).get("1") == 10000,
          "talent test login changed the seeded balance before upgrade")
    check([q for i, q in initial_progress.get("items", []) if i == 11401001] == [10],
          "talent test login changed the seeded ingredient count before upgrade")
    rows = run(acct, [(10502, fv(1, uid) + fv(2, 6))])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    tu = reps_of_cmd(rows, 10503)
    check(bool(tu), "talent level-up 10503 missing")
    if tu:
        f = parse_fields(tu[0])
        check((get_var_from(f, 1) or 0) == 0, f"talent upgrade rejected: {get_var_from(f, 1)}")
        check((get_var_from(f, 2) or 0) == uid, "talent upgrade inst mismatch")
        ni = parse_fields(base.get_bytes_from(f, 3) or b"")
        check((get_var_from(ni, 1), get_var_from(ni, 2)) == (6, 1), "talent node_info mismatch")
    check(any(c == 10504 for c, _ in reps), "talent 10504 ntf missing")
    check(any(c == 20802 for c, _ in reps), "talent 20802 attribute refresh missing")
    money = [parse_fields(b) for c, b in reps if c == 10404]
    check(any((get_var_from(m, 2) == 1 and get_var_from(m, 3) == 5500) for m in money),
          f"talent money 10000-4500=5500 not observed: {[(get_var_from(m,2),get_var_from(m,3)) for m in money]}")
    bag_ok = False
    for c, b in reps:
        if c != 10212:
            continue
        bf = parse_fields(b)
        reason = get_var_from(bf, 1) or 0
        if reason == 14:
            for fn, wt, v in bf:
                if fn == 2 and wt == 2:
                    it = parse_fields(v)
                    if get_var_from(it, 1) == 11401001 and get_var_from(it, 2) == 8:
                        bag_ok = True
    check(bag_ok, "talent bag change reason14 final count 8 not observed")
    prog = w.read_prog(data, acct)
    check(prog.get("talents", {}).get(str(uid), {}).get("6") == 1, "talent not persisted")
    rows = run(acct, [(10500, b"")])
    tq = reps_of_cmd(rows, 10501)
    found_talent = False
    for t in tq:
        for fn, wt, v in parse_fields(t):
            if fn != 2 or wt != 2:
                continue
            info = parse_fields(v)
            if (get_var_from(info, 1) or 0) != uid:
                continue
            for nf, nwt, nv in info:
                if nf == 2 and nwt == 2:
                    n = parse_fields(nv)
                    if (get_var_from(n, 1) or 0) == 6 and (get_var_from(n, 2) or 0) == 1:
                        found_talent = True
    check(found_talent, "talent node 6 not in 10501 after reconnect")

    # ---- Urban memory ----
    rows = run(acct, [(10810, b"")])
    um = reps_of_cmd(rows, 10811)
    check(bool(um) and base.get_bytes_from(parse_fields(um[0]), 2) is not None, "urban memory 10811 missing memory list")
    rows = run(acct, [(10812, fv(1, 1010077))])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    ob = reps_of_cmd(rows, 10813)
    check(bool(ob), "urban memory 10813 missing")
    if ob:
        f = parse_fields(ob[0])
        check((get_var_from(f, 1) or 0) == 0, "urban observe result nonzero")
        check((get_var_from(f, 2), get_var_from(f, 3), get_var_from(f, 4), get_var_from(f, 5)) == (1010077, 2, 2, 100),
              f"urban observe fields wrong {(get_var_from(f,2),get_var_from(f,3),get_var_from(f,4),get_var_from(f,5))}")
    check(any(c == 10811 for c, _ in reps), "urban observe did not push updated 10811")
    rewards = [parse_fields(b) for c, b in reps if c == 10217]
    check(any((get_var_from(r, 3) or 0) == 67 for r in rewards), "urban observe reward source 67 missing")
    prog = w.read_prog(data, acct)
    check(prog.get("observe_collection", {}).get("1010077") == 2, "urban observe not persisted")
    check(prog.get("urban_memory_exp") == 100 and prog.get("urban_memory_level") == 2, "urban memory exp/level wrong")
    rows = run(acct, [(10812, fv(1, 1010077))])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    check(not any(c == 10217 for c, _ in reps), "duplicate urban observe granted second reward")

    # ---- Coffee ----
    rows = run(acct, [(23500, b"")])
    cs = reps_of_cmd(rows, 23501)
    check(bool(cs) and len(base.get_bytes_from(parse_fields(cs[0]), 2) or b"") > 0, "coffee 23501 missing")
    rows = run(acct, [(23502, fv(1, 33671001))])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    st = reps_of_cmd(rows, 23503)
    check(bool(st) and (get_var_from(parse_fields(st[0]), 2) == 33671001), "coffee start 23503 wrong")
    rows = run(acct, [(23508, b"")])
    act = reps_of_cmd(rows, 23509)
    check(bool(act) and (get_var_from(parse_fields(act[0]), 2) == 33671001), "coffee active 23509 wrong")
    if act:
        f = parse_fields(act[0])
        check(base.get_bytes_from(f, 3) is not None and base.get_bytes_from(f, 4) is not None,
              "coffee active unlock lists missing")
    fin = fv(1, 33671001) + fv(2, 864) + fb(3, bytes([1, 2, 3]))
    rows = run(acct, [(23504, fin)])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    cf = reps_of_cmd(rows, 23505)
    check(bool(cf), "coffee finish 23505 missing")
    if cf:
        f = parse_fields(cf[0])
        check((get_var_from(f, 2), get_var_from(f, 3), get_var_from(f, 6)) == (33671001, 864, 1),
              f"coffee finish fields wrong {(get_var_from(f,2),get_var_from(f,3),get_var_from(f,6))}")
        # rank rewards field 5 entries counts 20,20,10
        vals = []
        for fn, wt, v in f:
            if fn == 5 and wt == 2:
                e = parse_fields(v)
                vals.append((get_var_from(e, 1), get_var_from(e, 2)))
        check([v[1] for v in vals] == [20, 20, 10], f"coffee rank rewards wrong {vals}")
    rows = run(acct, [(23506, fv(1, 33671001) + fv(2, 1))])
    cl = reps_of_cmd(rows, 23507)
    check(bool(cl), "coffee claim 23507 missing")
    if cl:
        f = parse_fields(cl[0])
        vals = []
        for fn, wt, v in f:
            if fn == 2 and wt == 2:
                e = parse_fields(v)
                vals.append((get_var_from(e, 1), get_var_from(e, 2)))
        check(vals == [(21100008, 4000)], f"coffee replay reward wrong {vals}")
    prog = w.read_prog(data, acct)
    check(prog.get("coffee", {}).get("best", {}).get("33671001") == 864, "coffee best not persisted")
    rows = run(acct, [(23500, b"")])
    cs = reps_of_cmd(rows, 23501)
    stages = []
    if cs:
        for fn, wt, v in parse_fields(cs[0]):
            if fn == 2 and wt == 2:
                stages.append(parse_fields(v))
    check(len(stages) == 8, f"coffee stage count expected 8, got {len(stages)}")
    if len(stages) >= 2:
        check((get_var_from(stages[0], 2), get_var_from(stages[0], 3)) == (2, 864), "coffee stage1 not completed")
        check(get_var_from(stages[1], 2) == 1, "coffee stage2 not unlocked")

    # ---- Expose queries + victory count ----
    rows = run(acct, [(20019, fb(1, bytes([0xea, 0xe8, 0x8c, 0xc4, 0xf4, 0x02])))])
    # use known packed varints 1962891082,1962891083 from official via helper pack
    def pack(vals):
        out = b""
        for v in vals:
            while True:
                b = v & 0x7f; v >>= 7
                if v: out += bytes([b | 0x80])
                else:
                    out += bytes([b]); break
        return out
    rows = run(acct, [(20019, fb(1, pack([1962891082, 1962891083])))])
    ln = reps_of_cmd(rows, 20020)
    lines = []
    if ln:
        for fn, wt, v in parse_fields(ln[0]):
            if fn == 2 and wt == 2:
                lines.append(get_var_from(parse_fields(v), 1))
    check(lines == [1962891082, 1962891083], f"expose lines wrong {lines}")
    rows = run(acct, [(20019, b"")])
    ln = reps_of_cmd(rows, 20020)
    check(bool(ln) and ln[0] == b"", "expose empty request should return empty 20020")
    rows = run(acct, [(20023, fb(1, pack([100001001002])))])
    rc = reps_of_cmd(rows, 20024)
    regs = []
    if rc:
        for fn, wt, v in parse_fields(rc[0]):
            if fn == 2 and wt == 2:
                regs.append(parse_fields(v))
    check(bool(regs) and (get_var_from(regs[0], 1) == 100001001002), "expose region echo missing")
    if regs:
        check((get_var_from(regs[0], 2) or 0) == 0, "expose count should start 0")
    battle_end = fv(2, 100001001002)
    leave = fv(1, 72583928519400303) + fv(2, 1) + fv(3, 100100201) + fv(4, 1) + fb(7, battle_end)
    rows = run(acct, [(20902, leave)])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    ntf = reps_of_cmd(rows, 20025)
    check(bool(ntf), "victory did not push 20025")
    if ntf:
        e = parse_fields(base.get_bytes_from(parse_fields(ntf[0]), 1) or b"")
        check((get_var_from(e, 1), get_var_from(e, 2)) == (100001001002, 1), "20025 region/count wrong")
    prog = w.read_prog(data, acct)
    check(prog.get("expose_counts", {}).get("100001001002") == 1, "expose count not persisted")
    rows = run(acct, [(20023, fb(1, pack([100001001002])))])
    rc = reps_of_cmd(rows, 20024)
    regs = []
    if rc:
        for fn, wt, v in parse_fields(rc[0]):
            if fn == 2 and wt == 2:
                regs.append(parse_fields(v))
    check(bool(regs) and (get_var_from(regs[0], 2) or 0) == 1, "expose count 1 not returned")

    # ---- Wind roads ----
    rows = run(acct, [(21206, b"")])
    ww = reps_of_cmd(rows, 21207)
    groups = []
    if ww:
        for fn, wt, v in parse_fields(ww[0]):
            if fn == 2 and wt == 2:
                groups.append(parse_fields(v))
    check(len(groups) == 13, f"wind road group count expected 13, got {len(groups)}")
    rows = run(acct, [(21209, fv(1, 11112702))])
    reps = [(c, b) for r in rows for c, b in r["decoded"]]
    check(any(c == 21208 for c, _ in reps), "wind unlock 21208 push missing")
    wr = reps_of_cmd(rows, 21210)
    check(bool(wr) and (get_var_from(parse_fields(wr[0]), 2) == 11112702), "wind 21210 echo wrong")
    prog = w.read_prog(data, acct)
    check(11112702 in prog.get("wind_roads", []), "wind road unlock not persisted")
    rows = run(acct, [(21206, b"")])
    ww = reps_of_cmd(rows, 21207)
    found = False
    if ww:
        for fn, wt, v in parse_fields(ww[0]):
            if fn == 2 and wt == 2:
                g = parse_fields(v)
                if get_var_from(g, 1) == 100001001001:
                    raw_ids = base.get_bytes_from(g, 2) or b""
                    # decode packed varints
                    vals = []
                    i = 0
                    while i < len(raw_ids):
                        v = 0; sh = 0
                        while i < len(raw_ids):
                            b = raw_ids[i]; i += 1; v |= (b & 127) << sh
                            if b < 128: break
                            sh += 7
                        vals.append(v)
                    found = 11112702 in vals
    check(found, "unlocked wind road not returned in 21207 after reconnect")

    # ---- Business reward 204051 ----
    bid = fv(1, 1) + fv(2, 204051)
    rows = run(acct, [(22600, fb(2, bid))])
    br = reps_of_cmd(rows, 22601)
    check(bool(br), "business reward 22601 missing")
    if br:
        f = parse_fields(br[0])
        check((get_var_from(f, 1) or 0) == 0, f"business reward rejected {get_var_from(f,1)}")
        items = {}
        for fn, wt, v in f:
            if fn == 4 and wt == 2:
                e = parse_fields(v)
                items[get_var_from(e, 1)] = get_var_from(e, 2)
        for iid, cnt in [(770004, 150), (1, 500), (71201032, 1), (71201163, 2), (71201162, 1), (71202162, 1), (71202031, 1)]:
            check(items.get(iid) == cnt, f"business 204051 item {iid} expected {cnt}, got {items.get(iid)}")
    rows = run(acct, [(22600, fb(2, bid))])
    br = reps_of_cmd(rows, 22601)
    check(bool(br) and (get_var_from(parse_fields(br[0]), 1) or 0) != 0, "second business claim without clear not rejected")
    prog = w.read_prog(data, acct)
    check(prog.get("dungeon", {}).get("rewards_claimed", {}).get("204051") == 1, "business claim not persisted")

    w.cleanup_account(data, acct)
    if fails:
        print("FAIL: batch D/E gameplay")
        for f in fails:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: talents, urban memory, coffee, expose, wind roads, business rewards")


if __name__ == "__main__":
    main()

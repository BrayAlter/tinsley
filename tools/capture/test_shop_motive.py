#!/usr/bin/env python3
"""Protocol-level regression test for shop catalog identity, prices and
first-time Motive equip.

Reproduces tester4:
  * shop 201 (P_ShopGoodsTable) goods 20100001/20100002 previously granted
    buff-shop items 21207012/21207013 at the wrong price;
  * shop 202 (P_ShopBuffTable) goods 20100001/20200003 had swapped items;
  * characters newly obtained with no prior motive slot rejected their first
    equip because identity was compared against MotiveType.

Run against an isolated tinsley-server instance (see test_server_waits.py).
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
    Replay, cleanup_account, seed_progress, seed_prog, seed_roster,
)

vi, fv, fb = base.vi, base.fv, base.fb
get_var = base.get_var
replies_of = base.replies_of


def buy_body(shop_id, goods):
    body = fv(1, shop_id)
    for gid, num in goods:
        body += fb(2, fv(1, gid) + fv(2, num))
    return body


def read_progress(data_dir, account):
    return json.loads((Path(data_dir) / f"progress_{account}.json").read_text())


def read_prog(data_dir, account):
    return json.loads((Path(data_dir) / f"prog_{account}.json").read_text())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002)
    ap.add_argument("--http-port", type=int, default=8082)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    if not Path(args.tools_exe).exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {args.tools_exe}")
    rp = Replay(args.port, Path(args.tools_exe), data_dir)
    stamp = str(int(time.time()))[-6:]
    failures = []
    accounts = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    # ------------------------------------------------------------------
    # Shop purchases: exact product identity, quantity and authored price.
    # ------------------------------------------------------------------
    acct = f"itestshop{stamp}"
    accounts.append(acct)
    seed_progress(data_dir, acct, 11003, 0, finished=[[10001, 1], [11001, 1], [11002, 1]])
    seed_prog(data_dir, acct, wallet={"1": 10000})
    reqs = base.login(acct) + [
        (10400, fv(1, 201)),
        (10402, buy_body(201, [(20100001, 2)])),
        (10402, buy_body(202, [(20100001, 1)])),
        (10402, buy_body(202, [(20200003, 1)])),
        (10400, fv(1, 202)),
    ]
    rows = rp.run(acct, reqs)
    L = len(base.login(acct))
    # 10401 shop 201 must expose the authored item-shop rows (not buff rows).
    shop201 = replies_of(rows[L], 10401)
    check(bool(shop201), "shop 201 10401 missing")
    if shop201:
        b = shop201[0]
        goods = [x for f, wt, x in base.parse_fields(b) if f == 3 and wt == 2]
        ids = []
        for g in goods:
            gf = base.parse_fields(g)
            ids.append((base.get_var_from(gf, 1), base.get_var_from(gf, 2), base.get_var_from(gf, 3)))
        check((20100001, 1, 800) in ids, f"shop 201 goods 20100001 should be cost 800 in 10401: {ids}")
        check((20100002, 1, 1600) in ids, f"shop 201 goods 20100002 should be cost 1600 in 10401: {ids}")
    for idx, label in ((1, "shop201/20100001 x2"), (2, "shop202/20100001"), (3, "shop202/20200003")):
        reps = replies_of(rows[L + idx], 10403)
        check(bool(reps) and (get_var(reps[0], 1) or 0) == 0, f"{label}: purchase failed: {reps}")
    prog = read_progress(data_dir, acct)
    bag = {i: c for c, i in []}  # placeholder shape
    bag = {i: c for i, c in prog.get("items", [])}
    check(bag.get(21207007, 0) == 2, f"shop201/20100001 must grant Tomato Pizza Slice 21207007 x2: {bag}")
    check(bag.get(21207001, 0) == 1, f"shop202/20100001 must grant 21207001 x1: {bag}")
    check(bag.get(21207012, 0) == 1, f"shop202/20200003 must grant 21207012 x1: {bag}")
    check(bag.get(21207013, 0) == 0, f"shop201 must not grant buff-shop item 21207013: {bag}")
    state_prog = read_prog(data_dir, acct)
    wallet = int((state_prog.get("wallet") or {}).get("1", -1))
    check(wallet == 10000 - 1600 - 1000 - 3500,
          f"wallet expected 3900 after authored prices 1600+1000+3500: {wallet}")
    shop202 = replies_of(rows[L + 4], 10401)
    check(bool(shop202), "shop 202 10401 missing")
    if shop202:
        goods = [x for f, wt, x in base.parse_fields(shop202[0]) if f == 3 and wt == 2]
        ids = []
        for g in goods:
            gf = base.parse_fields(g)
            ids.append((base.get_var_from(gf, 1), base.get_var_from(gf, 2), base.get_var_from(gf, 3)))
        check((20200003, 1, 3500) in ids, f"shop 202 10401 missing 20200003 cost 3500: {ids}")
        check((20100001, 1, 1000) in ids, f"shop 202 10401 missing 20100001 cost 1000: {ids}")

    # ------------------------------------------------------------------
    # First-time Motive equip on a newly obtained character (1008, identity 3).
    # ------------------------------------------------------------------
    acct2 = f"itestmotive{stamp}"
    accounts.append(acct2)
    seed_progress(data_dir, acct2, 11003, 0, finished=[[10001, 1], [11001, 1], [11002, 1]])
    seed_roster(data_dir, acct2, [1008])
    uniq = 8_000_000_000_000_000_013
    motive = {
        "uniq_id": uniq, "motive_id": 12033003, "level": 1, "exp": 0, "refine": 0,
        "break_level": 0, "lock_state": False, "claim_time": 0, "skin_id": 0, "owner": 0,
    }
    seed_prog(
        data_dir, acct2, chars={}, motives={str(uniq): motive},
        next_motive_id=uniq + 1, wallet={"1": 1000},
    )
    inst = 7362406472674001008
    rows = rp.run(acct2, base.login(acct2) + [(20150, fv(1, uniq) + fv(2, inst))])
    L2 = len(base.login(acct2))
    reps = replies_of(rows[L2], 20151)
    check(bool(reps) and (get_var(reps[0], 1) or 0) == 0,
          f"first-time motive equip on new char 1008 failed: {[get_var(b, 1) for b in reps]}")
    check(get_var(reps[0], 2) == uniq and get_var(reps[0], 3) == inst,
          f"motive equip reply ids mismatch: {reps[0].hex() if reps else None}")
    check(any(cmd == 20166 for cmd, _ in rows[L2]["decoded"]),
          "first-time motive equip missing 20166 motive update")
    p2 = read_prog(data_dir, acct2)
    check((p2.get("chars") or {}).get(str(inst), {}).get("motive_uniq_id") == uniq,
          f"char motive_uniq_id not persisted: {p2.get('chars')}")
    check((p2.get("motives") or {}).get(str(uniq), {}).get("owner") == inst,
          f"motive owner not persisted: {p2.get('motives')}")

    # Reconnect keeps ownership.
    rows = rp.run(acct2, base.login(acct2))
    p3 = read_prog(data_dir, acct2)
    check((p3.get("motives") or {}).get(str(uniq), {}).get("owner") == inst,
          "motive ownership lost after reconnect")

    for a in accounts:
        cleanup_account(data_dir, a)

    if failures:
        print("FAIL: shop/motive protocol regression")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: shop product/price identity (201/202) and first-time motive equip (new char 1008 identity 3)")


if __name__ == "__main__":
    main()

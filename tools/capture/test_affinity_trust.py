#!/usr/bin/env python3
"""Acquaintances / affinity trust-level reward regression tests.

Run against an isolated local test server built from the same commit with an
isolated data directory copy (never point this at the public data directory):

  python tools/capture/test_affinity_trust.py --port 41123 --http-port 8123 \
      --data-dir C:/Users/brian/AppData/Local/hermes/cache/scratch/tinsley-w6-data

Coverage:
  * eligible claim grants the unlocked P_AffinityLevel.Reward row and returns
    claimed_reward_level (AffinityInfo field 7)
  * ineligible / unowned / malformed / no-table-row requests grant nothing
  * repeated requests are idempotent and never duplicate items
  * multiple unlocked milestones are claimed once, then only newly unlocked
    rows on later level-ups
  * reconnect reports persisted claimed_reward_level and emits no extra grants
  * legacy tester4 state (stale cached level 3 at exp 420) reports level 2 and
    does not expose an unearned level-3 reward
  * red-point read_stage (22316/22317 and red_point_info) stays independent of
    the reward high-water key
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
parse_fields = base.parse_fields
get_var = base.get_var
get_var_from = base.get_var_from
get_bytes = base.get_bytes
get_bytes_from = base.get_bytes_from
OWNED_BASE = 7_362_406_472_674_000_000


def owned_uid(cid):
    return OWNED_BASE + cid


def reward_body(cid):
    return fv(1, owned_uid(cid))


def raw_uid_body(uid):
    return fv(1, uid)


def decode_info(b):
    f = parse_fields(b)
    out = {
        "char_uid": get_var_from(f, 1) or 0,
        "level": get_var_from(f, 2) or 0,
        "exp": get_var_from(f, 3) or 0,
        "claimed_reward_level": get_var_from(f, 7) or 0,
        "red_stage": 0,
    }
    rp = get_bytes_from(f, 12)
    if rp:
        out["red_stage"] = get_var_from(parse_fields(rp), 1) or 0
    return out


def bytes_entries(fields, num):
    return [v for n, wt, v in fields if n == num and wt == 2]


def decode_info_list(b):
    f = parse_fields(b)
    return {info["char_uid"]: info for info in (decode_info(x) for x in bytes_entries(f, 2))}


def decode_reward(b):
    f = parse_fields(b)
    info_raw = get_bytes_from(f, 2)
    items = {}
    for raw in bytes_entries(f, 3):
        ef = parse_fields(raw)
        iid = get_var_from(ef, 1) or 0
        cnt = get_var_from(ef, 2) or 0
        if iid and cnt:
            items[iid] = items.get(iid, 0) + cnt
    return {
        "result": get_var_from(f, 1) or 0,
        "info": decode_info(info_raw) if info_raw else None,
        "items": items,
    }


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

    def seed_account(acct, roster, affinity):
        idx = tasks["tasks"]["11002"]["steps"].index("11002061")
        w.seed_progress(
            data_dir, acct, 11002, idx,
            finished=[[10001, 1], [11001, 1]], items=[],
        )
        w.seed_roster(data_dir, acct, roster)
        w.seed_prog(data_dir, acct, affinity=affinity)

    def call(acct, reqs):
        rows = rp.run(acct, login(acct) + reqs)
        return rows[-1]

    def query_entry(acct, cid):
        row = call(acct, [(22300, b"")])
        replies = replies_of(row, 22301)
        check(bool(replies), f"{acct}: 22301 missing")
        if not replies:
            return {}
        infos = decode_info_list(replies[0])
        return infos.get(owned_uid(cid), {})

    def claim(acct, cid):
        row = call(acct, [(22308, reward_body(cid))])
        replies = replies_of(row, 22309)
        check(bool(replies), f"{acct}: 22309 missing for {cid}")
        return decode_reward(replies[0]) if replies else {"result": -1, "info": None, "items": {}}

    def bag(acct):
        return {int(i): int(c) for i, c in (w.read_progress(data_dir, acct).get("items") or [])}

    def edit_affinity(acct, **updates):
        prog = w.read_prog(data_dir, acct)
        aff = prog.setdefault("affinity", {})
        for key, val in updates.items():
            aff[key] = val
        (data_dir / f"prog_{acct}.json").write_text(json.dumps(prog))

    # ------------------------------------------------------------------
    # 1. Eligible single claim, repeated request, reconnect, red point.
    # ------------------------------------------------------------------
    acct = f"itestafftrust_ok{stamp}"
    seed_account(acct, [1004], {"read_stage": {"1004": 1}})
    entry = query_entry(acct, 1004)
    check(entry.get("level") == 1, f"eligible: exp 0 must be level 1, got {entry}")
    check(entry.get("claimed_reward_level", 0) == 0, f"eligible: unexpected claim {entry}")
    check(entry.get("red_stage") == 1, f"eligible: red_stage lost {entry}")

    row = call(acct, [(22316, fv(1, owned_uid(1004)) + fv(2, 1))])
    rs = replies_of(row, 22317)
    check(bool(rs) and (get_var(rs[0], 3) or 0) == 1, f"eligible: 22317 read_stage wrong")

    r1 = claim(acct, 1004)
    check(r1["result"] == 0, f"eligible: claim result {r1}")
    check(r1["info"] and r1["info"]["level"] == 1, f"eligible: level wrong {r1}")
    check(r1["info"] and r1["info"]["claimed_reward_level"] == 1,
          f"eligible: claimed_reward_level missing {r1}")
    check(r1["info"] and r1["info"]["red_stage"] == 1, f"eligible: red stage changed {r1}")
    check(r1["items"] == {11201003: 3, 1: 5000, 21900019: 1},
          f"eligible: row 100401 items wrong {r1['items']}")
    after_ok = bag(acct)
    check(after_ok.get(11201003, 0) >= 3 and after_ok.get(21900019, 0) >= 1,
          f"eligible: bag not persisted {after_ok}")

    r2 = claim(acct, 1004)
    check(r2["result"] == 0, f"repeat: result {r2}")
    check(not r2["items"], f"repeat: items granted twice {r2['items']}")
    check(r2["info"] and r2["info"]["claimed_reward_level"] == 1, f"repeat: claim state lost {r2}")
    check(bag(acct) == after_ok, "repeat: bag changed")

    entry2 = query_entry(acct, 1004)
    check(entry2.get("claimed_reward_level") == 1,
          f"reconnect: claimed_reward_level not persisted {entry2}")
    check(entry2.get("red_stage") == 1, f"reconnect: red_stage lost {entry2}")
    r3 = claim(acct, 1004)
    check(not r3["items"], f"reconnect: duplicate grant {r3['items']}")
    prog = w.read_prog(data_dir, acct)
    check(prog.get("affinity", {}).get("read_stage", {}).get("reward_1004") == 1,
          f"reconnect: persisted reward key wrong {prog.get('affinity')}")

    # ------------------------------------------------------------------
    # 2. Ineligible requests: malformed, unowned, no table rows.
    # ------------------------------------------------------------------
    acct2 = f"itestafftrust_bad{stamp}"
    seed_account(acct2, [1001], {})
    row = call(acct2, [(22308, raw_uid_body(12345))])
    rr = replies_of(row, 22309)
    check(bool(rr) and decode_reward(rr[0])["result"] == 1, "ineligible: malformed uid not rejected")
    r_unowned = claim(acct2, 1004)
    check(r_unowned["result"] != 0, f"ineligible: unowned claim succeeded {r_unowned}")
    check(not r_unowned["items"], f"ineligible: unowned granted items {r_unowned['items']}")
    r_norow = claim(acct2, 1001)
    check(r_norow["result"] == 0, f"ineligible: no-row result {r_norow}")
    check(not r_norow["items"], f"ineligible: no-row granted items {r_norow['items']}")
    bad_prog = w.read_prog(data_dir, acct2)
    check("reward_1001" not in bad_prog.get("affinity", {}).get("read_stage", {}),
          "ineligible: reward key written for no-row character")

    # ------------------------------------------------------------------
    # 3. Legacy tester4 state: stale level 3, exp 420 -> level 2.
    # ------------------------------------------------------------------
    acct3 = f"itestafftrust_legacy{stamp}"
    seed_account(acct3, [1003], {
        "levels": {"1003": 3},
        "exps": {"1003": 420},
        "read_stage": {"1003": 1, "reward_1003": 2},
    })
    e3 = query_entry(acct3, 1003)
    check(e3.get("level") == 2, f"legacy: exp 420 must derive level 2, got {e3}")
    check(e3.get("claimed_reward_level") == 2, f"legacy: claimed level not reported {e3}")
    r_legacy = claim(acct3, 1003)
    check(r_legacy["result"] == 0 and not r_legacy["items"],
          f"legacy: row 3 must stay locked {r_legacy}")
    check(r_legacy["info"] and r_legacy["info"]["claimed_reward_level"] == 2,
          f"legacy: claimed level changed {r_legacy}")

    # ------------------------------------------------------------------
    # 4. Multiple unlocked milestones then level-up to the next one.
    # ------------------------------------------------------------------
    acct4 = f"itestafftrust_multi{stamp}"
    seed_account(acct4, [1004], {
        "levels": {"1004": 4},
        "exps": {"1004": 0},
        "per_level": {"1004": 1},
    })
    e4 = query_entry(acct4, 1004)
    check(e4.get("level") == 4, f"multi: level 4 expected, got {e4}")
    m1 = claim(acct4, 1004)
    expect_1_4 = {
        11201003: 3, 1: 25000, 21900019: 1,
        770002: 20, 21900104: 1,
        12240001: 3, 21900022: 1,
        14300002: 15, 21900098: 1,
    }
    check(m1["result"] == 0, f"multi: claim result {m1}")
    check(m1["info"] and m1["info"]["claimed_reward_level"] == 4,
          f"multi: claimed_reward_level wrong {m1}")
    check(m1["items"] == expect_1_4, f"multi: rows 1-4 items wrong {m1['items']}")
    m_dup = claim(acct4, 1004)
    check(not m_dup["items"] and m_dup["info"]
          and m_dup["info"]["claimed_reward_level"] == 4,
          f"multi: duplicate claim {m_dup}")

    # Level-up to 5, then only milestone 5 rewards are new.
    edit_affinity(acct4, levels={"1004": 5}, exps={"1004": 0})
    m5 = claim(acct4, 1004)
    check(m5["result"] == 0, f"multi5: claim result {m5}")
    check(m5["info"] and m5["info"]["level"] == 5 and m5["info"]["claimed_reward_level"] == 5,
          f"multi5: level/claimed wrong {m5}")
    check(m5["items"] == {770002: 20, 1: 10000, 21900104: 1},
          f"multi5: milestone 5 items wrong {m5['items']}")
    e5 = query_entry(acct4, 1004)
    check(e5.get("claimed_reward_level") == 5, f"multi5: reconnect claimed wrong {e5}")
    m6 = claim(acct4, 1004)
    check(not m6["items"], f"multi5: repeated claim duplicated {m6['items']}")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: affinity trust rewards (eligible, ineligible, repeated, "
          "multiple milestones, legacy tester4 state, reconnect)")


if __name__ == "__main__":
    main()

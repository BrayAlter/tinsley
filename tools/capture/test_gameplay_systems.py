#!/usr/bin/env python3
"""Automated gameplay self-test for the official-gameplay-systems phase.

Runs a synthetic request script against a locally running tinsley gate, decodes
the replies with the project's own protobuf/msg-id tables and asserts that the
main gameplay loops actually change persistent state and return the right shapes.

Requirements:
  - tinsley-server is running on 127.0.0.1:40000 with the generated table JSON in
    the data directory (data/gameplay.json, data/gacha_rules.json, ...).
  - TINSLEY_PROTOS_DIR and TINSLEY_MSGID_FILE are set (same as analyze_capture).
  - A clean account name is recommended (default: sys-selftest).

This script is not a packet-parity test; it checks behaviour and state.
"""
import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "capture"))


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


def build_requests(account):
    reqs = []

    def add(cmd, body=b""):
        reqs.append({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()})

    def gm(text):
        add(104, fb(1, text))

    add(10001, fb(1, account))
    add(10101)
    add(10015, fv(2, 100001001001) + fv(3, 2))
    for g in [
        "grant 21100001 200", "grant 21100002 200", "grant 21100005 200",
        "grant 11801002 5", "grant 11801008 5", "grant 21900003 5",
        "grant 22100001 5", "grant 22210001 2", "grant 770002 300",
        "grant 1 100000", "addmoney 6 2000000", "addmoney 1 2000000",
        "addmoney 16 2000000", "addmoney 7 200000", "setteam 8",
    ]:
        gm(g)
    add(23930)
    add(23932)
    add(23930)
    add(20751, fv(1, 1001))
    add(20753, fv(1, 1001))
    add(20753, fv(1, 1001))  # duplicate claim must be rejected
    add(20751, fv(1, 1001))
    add(20850)
    add(20852, fv(1, 1001))
    add(23912, fb(1, b"hello"))
    add(23904, fv(1, 22210003))
    add(23900)
    add(10722)
    add(10720, fv(1, 1001))
    add(10720, fv(1, 2001) + fv(2, 1))
    add(10720, fv(1, 4001) + fv(2, 1))
    add(10722)
    add(21700)
    add(21150)
    add(21152)
    add(21154)
    add(23200, fv(1, 1002))
    add(23204, fv(1, 1002))
    add(10400, fv(1, 199))
    add(10400, fv(1, 202))
    add(10402, fv(1, 202) + fb(2, fv(1, 20100001) + fv(2, 1)))
    add(10400, fv(1, 202))
    add(24050, fv(1, 4))
    add(24053, fv(1, 4) + fv(2, 30010) + fv(3, 1))
    add(24100)
    add(24150, fv(1, 1))
    add(24157, fv(2, 1))
    add(20500)
    add(20502, fv(1, 100100201))
    add(20506, fv(1, 100100201))
    add(20523)
    add(20500)
    add(22300)
    add(22306, fv(1, 7362406472674001002) + fb(2, fv(1, 21900003) + fv(2, 1)))
    add(22304, fv(1, 7362406472674001002) + fv(2, 2))
    add(22802, fv(1, 7362406472674001002) + fv(2, 1))
    add(22800)
    add(23972, fv(1, 1) + fv(2, 1))
    add(23970)
    add(23408)
    add(23410)
    add(23412)
    add(23408)
    add(23000)
    add(23003, fv(1, 31150001))
    add(23005, fv(1, 31150003) + fv(2, 1001))
    add(22500, fv(1, 770002) + fv(2, 160))
    add(24480, fv(1, 1020))
    add(24482, fv(1, 1020))
    add(10700, fv(1, 1002))
    add(10702, fv(1, 1002) + fv(2, 1))
    add(20202, fv(1, 310001) + fv(3, 1))
    add(20207)
    add(20208, fb(1, fv(1, 310001) + fv(2, 250401501)))
    add(20204, fv(1, 310001) + fv(2, 1))
    add(20212, fv(1, 20101))
    add(20703)
    add(23900)
    add(21700)
    add(21150)
    add(22800)
    add(20450)
    add(24460, fb(1, vi(100001001001) + vi(100001001002)))
    return reqs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--account", default="sys-selftest")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", default="40000")
    ap.add_argument("--out", default=str(ROOT / "captures" / "sys-selftest.jsonl"))
    ap.add_argument("--keep", action="store_true", help="keep existing account state")
    args = ap.parse_args()

    acct = args.account
    data_dir = ROOT / "data"
    if not args.keep:
        for name in [
            f"prog_{acct}.json", f"prog_{acct}.json.bak",
            f"progress_{acct}.json", f"roster_{acct}.json",
        ]:
            try:
                (data_dir / name).unlink()
            except FileNotFoundError:
                pass

    req_path = data_dir / f"selftest_{acct}.jsonl"
    reqs = build_requests(acct.encode())
    with open(req_path, "w") as f:
        for r in reqs:
            f.write(json.dumps(r) + "\n")

    exe = ROOT / "target" / "release" / "tinsley-tools.exe"
    out_path = Path(args.out)
    proc = subprocess.run(
        [str(exe), "replay", "--capture", str(req_path), "--out", str(out_path),
         "--account", acct, "--wait-ms", "80"],
        cwd=str(ROOT), capture_output=True, text=True,
    )
    if proc.returncode != 0:
        print(proc.stdout)
        print(proc.stderr, file=sys.stderr)
        raise SystemExit(f"replay failed ({proc.returncode})")

    import analyze_capture as ac
    names = ac.load_cmd_names()
    sch = ac.Schema()

    def decode(cmd, hex_body):
        name = names.get(cmd, ("", ""))[1]
        if not name:
            return {}
        try:
            return ac.safe_decode(sch, name, bytes.fromhex(hex_body))
        except Exception:
            return {}

    # Map request index -> decoded replies of interest.
    rows = [json.loads(line) for line in open(out_path)]
    assert len(rows) == len(reqs), (len(rows), len(reqs))

    def replies_for(req_cmd, occurrence=0):
        n = 0
        for r in rows:
            if r["req"] == req_cmd:
                if n == occurrence:
                    return [(rep["cmd"], decode(rep["cmd"], rep["body"])) for rep in r["replies"]]
                n += 1
        return []

    def find_after(req_cmd, occurrence, reply_cmd):
        for c, d in replies_for(req_cmd, occurrence):
            if c == reply_cmd:
                return d
        return {}

    def nth_reply(cmd, n=0):
        seen = 0
        for r in rows:
            for rep in r["replies"]:
                if rep["cmd"] == cmd:
                    if seen == n:
                        return decode(cmd, rep["body"])
                    seen += 1
        return {}

    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    # Map enter (10016) PlayerAttr oneof values must be present on the wire even when zero:
    # the client Lua does arithmetic on the decoded value and crashes at ~62% loading otherwise.
    em = nth_reply(10016, 0)
    base = em.get("role_info#4", {}).get("base_info#1", {})
    attrs = base.get("player_attr#5", [])
    check(any(a.get("attr_type#1") == 2 and "value_uint32#3" in a for a in attrs), "10016 PlayerAttr type 2 missing explicit zero value")
    check(any(a.get("attr_type#1") == 4 and "value_int64#4" in a for a in attrs), "10016 PlayerAttr type 4 missing explicit zero value")

    # Level rewards: claim advances nodes to state 3 and persists after relog query.
    nodes_after = nth_reply(23931, 1).get("nodes#2", [])
    check(len(nodes_after) >= 8 and all(n.get("state#3") == 3 for n in nodes_after[:8]), "level rewards not marked claimed")
    check(23930 in [r["req"] for r in rows], "level reward query missing")

    # Sign-in: duplicate claim rejected with result 4, table reward granted.
    signin_claims = []
    for rr in rows:
        for rep in rr["replies"]:
            if rep["cmd"] == 20754:
                signin_claims.append(decode(20754, rep["body"]))
    check(any(d.get("result#1") == 4 for d in signin_claims), f"duplicate sign-in claim not rejected: {signin_claims}")

    # Profile edits persisted.
    prof = nth_reply(23901, 0).get("profile_data#2", {})
    check(prof.get("introduction#9") == "68656c6c6f", "profile introduction not persisted")
    check(prof.get("head_icon_id#5") == 22210003, "profile head icon not persisted")

    # Gacha: pool info loads, pulls return 10721 and deduct cost, state persists.
    pool_info = nth_reply(10723, 0).get("pool_info#2", [])
    check(len(pool_info) >= 7 and any(p.get("pool_id#2") == 1001 for p in pool_info), "gacha pools not loaded")
    gacha_single = nth_reply(10721, 0)
    check(gacha_single.get("cost#2", [{}])[0].get("item_id#1") == 21100001, "gacha single pull failed")
    gacha_multi = nth_reply(10721, 1)
    check(gacha_multi.get("cost#2", [{}])[0].get("count#2") == 10, "gacha multi cost wrong")
    pool_after = nth_reply(10723, 1).get("pool_info#2", [])
    p1001 = next((p for p in pool_after if p.get("pool_id#2") == 1001), {})
    check(p1001.get("accumulate_draw_count#17") == 1, "gacha draw state not persisted")

    # Activity list / daily mission state persisted.
    acts = nth_reply(21701, 1).get("activity_list#2", {}).get("activity_infos#1", [])
    check(len(acts) >= 9, f"activity list too small: {len(acts)}")

    # Shop 202 live rows and purchase.
    shop = nth_reply(10401, 1)
    goods = shop.get("goods#3", [])
    check(shop.get("shop_id#2") == 202 and any(g.get("id#1") == 20100001 for g in goods), "shop 202 rows missing")
    buy = nth_reply(10403, 0)
    check(buy.get("shop_id#2") == 202, "shop purchase failed")

    # House purchase/upgrade persisted.
    hinfo = nth_reply(20507, 0).get("house_info#2", {})
    check(hinfo.get("house_id#1") == 100100201 and hinfo.get("level#3") == 2, "house upgrade not persisted")

    # Affinity gift and assistant.
    aff = nth_reply(22307, 0).get("affinity_info#2", {})
    check(aff.get("exp#3") == 100 and aff.get("total_gift_count#9") == 1, "affinity gift not persisted")

    # Constellation activation.
    con = nth_reply(22803, 0)
    check(con.get("constellation_elem#2", {}).get("points#2") == ["01"], "constellation activation failed")

    # World tree / intel.
    tree = nth_reply(23973, 0).get("tree_info#2", {})
    check(any(n.get("node_id#1") == 1 and n.get("level#2") == 1 for n in tree.get("nodes#3", [])), "world tree node not persisted")
    intel = nth_reply(23408, 1)
    check(intel.get("intel_level#2") == 2, "intel center upgrade failed")

    # Dungeon loop: temp characters, existing dungeon query, battle data, finish, group, full data.
    temp = nth_reply(23302, 0).get("list#1", [])
    check(len(temp) > 0, "dungeon did not push temporary characters")
    already = nth_reply(20210, 0).get("dungeons_info#3", {})
    check(already.get("dungeons_id#1") == 310001, "dungeon current state missing")
    cur = nth_reply(20209, 0).get("info#2", {})
    check(cur.get("battle_id#2") == 250401501, "dungeon battle state missing")
    fin = nth_reply(20205, 0)
    check(fin.get("result#1", 0) == 0 and fin.get("team_lv_before#4") == 1, "dungeon finish failed")
    full = nth_reply(20704, 0).get("data#2", {})
    gs = full.get("group_state_data#4", {}).get("list#1", [])
    check(any(g.get("dungeons_group_id#1") == 20101 for g in gs), "dungeon group state missing")

    # Full table-driven achievement list and groups.
    aq = nth_reply(20451, 0).get("data#2", {})
    achs = aq.get("achievement_list#1", [])
    agroups = aq.get("achievement_group_list#2", [])
    check(len(achs) >= 230, f"achievement list too small: {len(achs)}")
    check(len(agroups) == 21, f"achievement groups wrong: {len(agroups)}")

    npcs = nth_reply(24461, 0).get("npcs#2", [])
    check(len(npcs) > 0, "NPC position query returned no NPCs")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(f"PASS: {len(reqs)} requests, {len(rows)} grouped replies, all gameplay checks passed")


if __name__ == "__main__":
    main()

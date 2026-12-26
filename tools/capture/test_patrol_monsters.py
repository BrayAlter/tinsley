#!/usr/bin/env python3
"""Protocol regression for 21500/21503 patrol monster positions.

The client NPCMonsterManager refused all 28 static clusters in the tester4
log with "ClusterWorldTransform is missing" because 21504 returned an empty
body. This test verifies 21504 serves the full extracted config with exact
fixed-point pos/rot for every requested block, and empty requests stay empty.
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
from test_server_waits import Replay, cleanup_account, seed_progress, seed_prog  # noqa: E402

fv, fb = base.fv, base.fb


def put_varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def packed_req(blocks):
    inner = b"".join(put_varint(b) for b in blocks)
    return b"\x0a" + put_varint(len(inner)) + inner


def sgn(v):
    return v - (1 << 64) if v >= (1 << 63) else v


def decode_pos_resp(body):
    out = {}
    for f, w, e in base.parse_fields(body):
        if f != 2 or w != 2:
            continue
        cid = base.get_var(e, 1)
        if not cid:
            continue  # official leading placeholder {pos:{}, rot:{}} has no id
        pos = [0, 0, 0]
        rot = [0, 0, 0]
        for ff, ww, v in base.parse_fields(e):
            if ff == 2 and ww == 2:
                for k, kv in [(x, y) for x, wt, y in base.parse_fields(v) if wt == 0]:
                    if 1 <= k <= 3:
                        pos[k - 1] = sgn(kv)
            elif ff == 3 and ww == 2:
                for k, kv in [(x, y) for x, wt, y in base.parse_fields(v) if wt == 0]:
                    if 1 <= k <= 3:
                        rot[k - 1] = sgn(kv)
        out[cid] = (pos, rot)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41006)
    ap.add_argument("--http-port", type=int, default=8086)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    cfg = json.loads((ROOT / "data" / "patrol_monsters.json").read_text())["clusters"]
    blocks = sorted({int(c["block_id"]) for c in cfg})
    expected = {int(c["id"]): (list(c["pos"]), list(c["rot"])) for c in cfg}
    rp = Replay(args.port, Path(args.tools_exe), data_dir)
    stamp = str(int(time.time()))[-6:]
    acct = f"itestpatrol{stamp}"
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    seed_progress(data_dir, acct, 11003, 0, finished=[[10001, 1], [11001, 1], [11002, 1]])
    seed_prog(data_dir, acct, wallet={"1": 0})
    login = base.login(acct)
    L = len(login)
    reqs = login + [
        (21500, b""),
        (21503, packed_req(blocks)),
        (21503, packed_req([blocks[0]])),
        (21503, packed_req([999999999999])),
        (21503, b""),
    ]
    rows = rp.run(acct, reqs)
    reps = base.replies_of(rows[L], 21501)
    check(bool(reps), "21500 missing 21501 reply")
    if reps:
        check((base.get_var(reps[0], 1) or 0) == 0, f"21501 result nonzero: {reps[0].hex()}")
        check(len([x for f, w, x in base.parse_fields(reps[0]) if f == 2]) == 0,
              "fresh account 21501 should have empty cd_monsters")
    reps = base.replies_of(rows[L + 1], 21504)
    check(bool(reps), "21503 missing 21504 reply")
    entries = [x for f, w, x in base.parse_fields(reps[0]) if f == 2 and w == 2] if reps else []
    check(len(entries) == len(expected) + 1, f"21504 entry count {len(entries)}, expected {len(expected) + 1} including placeholder")
    ph_fields = base.parse_fields(entries[0]) if entries else []
    ph_pos = [x for f, w, x in ph_fields if f == 2 and w == 2]
    ph_rot = [x for f, w, x in ph_fields if f == 3 and w == 2]
    check(len(ph_pos) == 1 and ph_pos[0] == b"" and len(ph_rot) == 1 and ph_rot[0] == b"",
          "21504 leading placeholder must carry present-empty pos and rot sub-messages")
    got = decode_pos_resp(reps[0]) if reps else {}
    check(set(got) == set(expected),
          f"21504 cluster set mismatch: got {len(got)} expected {len(expected)} missing={sorted(set(expected)-set(got))[:5]}")
    mismatches = [cid for cid in expected if cid in got and got[cid] != tuple(expected[cid])]
    check(not mismatches, f"21504 pos/rot mismatch for {mismatches[:5]}")
    for cid in (11120701, 11120703, 11110305, 11120301):
        check(cid in got, f"tester4 missing cluster {cid} absent from 21504")
    reps = base.replies_of(rows[L + 2], 21504)
    got1 = decode_pos_resp(reps[0]) if reps else {}
    want1 = {cid: v for cid, v in expected.items() if cid in {int(c["id"]) for c in cfg if int(c["block_id"]) == blocks[0]}}
    check(set(got1) == set(want1), f"single block filter wrong: got {len(got1)} want {len(want1)}")
    for idx, label in ((L + 3, "unknown block"), (L + 4, "empty request")):
        reps = base.replies_of(rows[idx], 21504)
        body = reps[0] if reps else b""
        check(len([x for f, w, x in base.parse_fields(body) if f == 2]) == 0,
              f"{label} should return no monsters: {body.hex()[:80]}")

    # --- victory-only patrol kill registration, persistence and catalog ---
    def battle_leave(btype, field_id, result, play_id):
        return fv(1, 72583928519412345) + fv(2, btype) + fv(3, field_id) + fv(4, result) + fv(8, play_id) + fv(15, play_id)

    def cd_monsters(reply):
        ids = []
        # packed varints: decode directly
        for f, w, b in base.parse_fields(reply):
            if f == 2 and w == 2:
                i = 0
                while i < len(b):
                    shift = val = 0
                    while True:
                        x = b[i]; i += 1
                        val |= (x & 0x7F) << shift
                        if not (x & 0x80): break
                        shift += 7
                    ids.append(val)
        return ids

    kill_req = battle_leave(2, 110100701, 1, 11210308)
    rows2 = rp.run(acct, login + [(20902, kill_req)])
    r20903 = base.replies_of(rows2[L], 20903)
    check(bool(r20903) and (base.get_var(r20903[0], 5) or 0) == 1, "20903 victory reply missing")
    r21502 = base.replies_of(rows2[L], 21502)
    check(bool(r21502) and (base.get_var(r21502[0], 1) or 0) == 11210308, "victory did not push 21502 for patrol kill")
    prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
    kills = [k.get("monster_id") for k in prog.get("patrol_kills", [])]
    check(kills == [11210308], f"patrol kill not persisted: {kills}")
    rows3 = rp.run(acct, login + [(21500, b""), (21503, packed_req(blocks))])
    r21501 = base.replies_of(rows3[L], 21501)
    check(bool(r21501) and cd_monsters(r21501[0]) == [11210308],
          f"21501 cd_monsters wrong after kill: {r21501[0].hex() if r21501 else None}")
    r21504 = base.replies_of(rows3[L + 1], 21504)
    got_after = decode_pos_resp(r21504[0]) if r21504 else {}
    check(11210308 in got_after, "killed cluster removed from 21504 catalog")
    # Defeat and non-patrol type-2 victory never register a kill.
    rows4 = rp.run(acct, login + [
        (20902, battle_leave(2, 110100702, 0, 11120703)),
        (20902, battle_leave(2, 1000106, 1, 21420101)),
    ])
    check(not base.replies_of(rows4[L], 21502), "defeat pushed 21502")
    check(not base.replies_of(rows4[L + 1], 21502), "non-patrol battle pushed 21502")
    kills2 = [k.get("monster_id") for k in json.loads((data_dir / f"prog_{acct}.json").read_text()).get("patrol_kills", [])]
    check(kills2 == [11210308], f"defeat/non-patrol changed patrol kills: {kills2}")
    cleanup_account(data_dir, acct)
    if failures:
        print("FAIL: patrol monster positions")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(f"PASS: 21504 serves {len(expected)} patrol clusters across {len(blocks)} blocks with exact transforms")


if __name__ == "__main__":
    main()

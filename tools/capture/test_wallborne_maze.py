#!/usr/bin/env python3
"""Wallborne Maze collection lifecycle regression test (Issue 3)."""
import argparse, json, os, sys, time
from pathlib import Path
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import test_server_waits as w
import test_integrated_gameplay as base
fv, fb, login = base.fv, base.fb, base.login
get_var, get_bytes, replies_of, parse_fields = base.get_var, base.get_bytes, base.replies_of, base.parse_fields
get_var_from = base.get_var_from


def children_of(row):
    out = []
    for b in replies_of(row, 20104):
        for e in get_bytes(b, 2):
            out.append((get_var(e, 1), get_var(e, 2)))
    return out


def child_entries(row):
    out = []
    for b in replies_of(row, 20104):
        for e in get_bytes(b, 2):
            out.append(e)
    return out


def enc_varint(v):
    out = bytearray()
    while True:
        c = v & 0x7f
        v >>= 7
        if v:
            out.append(c | 0x80)
        else:
            out.append(c)
            return bytes(out)


def packed_varints(raw):
    out = []
    i = 0
    while i < len(raw):
        v = 0
        s = 0
        while True:
            x = raw[i]
            i += 1
            v |= (x & 0x7f) << s
            if not x & 0x80:
                break
            s += 7
        out.append(v)
    return out


def rel_fields(fields, num):
    return [v for f, wt, v in fields if f == num]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41002)
    ap.add_argument("--http-port", type=int, default=8082)
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=os.environ.get(
        "TINSLEY_TOOLS_EXE", str(ROOT / "target" / "release" / "tinsley-tools.exe")))
    args = ap.parse_args()
    data = Path(args.data_dir)
    rp = w.Replay(args.port, Path(args.tools_exe), data)
    failures = []
    stamp = str(int(time.time()))[-6:]
    acct = f"itestmaze{stamp}"
    w.seed_progress(data, acct, 11002, 0, items=[])
    w.seed_prog(data, acct)

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def rewards_in(row):
        got = []
        for b in replies_of(row, 10217):
            if get_var(b, 3) == 12:
                for x in get_bytes(b, 1):
                    got.append((get_var(x, 1), get_var(x, 2)))
        return got

    rows = rp.run(acct, login(acct) + [(20102, fv(1, 102050) + fv(3, 1))])
    row = rows[-1]
    kids = children_of(row)
    check(len(kids) == 4, f"maze: fresh board did not spawn 4 children: {kids}")
    check(any(cfg == 12010 for _, cfg in kids), f"maze: reward ball child 12010 missing: {kids}")
    # Client-visible dynamic child fields: status=1, from_type=2, from_id=board,
    # from_location=board pos, block, and field 7 (rotation) always present.
    ents = child_entries(row)
    check(len(ents) == 4, f"maze: expected 4 full 20104 child entries, got {len(ents)}")
    child_frames = [b for b in replies_of(row, 20104) if get_bytes(b, 2)]
    check(len(child_frames) == 4, f"maze: expected 4 separate 20104 child frames, got {len(child_frames)}")
    check(len(replies_of(row, 20103)) == 1, "maze: expected exactly one 20103 board reply")
    cfgs = [get_var(e, 2) for e in ents]
    check(len(set(cfgs)) == 4 and all(c in (12010, 12020, 12031, 12032, 12041, 12042) for c in cfgs),
          f"maze: child cfg weighted choice invalid: {cfgs}")
    for e in ents:
        u = get_var(e, 1)
        check(u is not None and u >= 1_000_000_000, f"maze: dynamic child uniq invalid: {u}")
        check(get_var(e, 3) == 1, f"maze: child status not 1: {u}")
        check(get_var(e, 4, 0) > 0, f"maze: child status_time missing: {u}")
        check(get_var(e, 5) == 100001001002, f"maze: child block mismatch: {u}")
        check(get_var(e, 8) == 2, f"maze: child from_type not 2: {u}")
        check(get_var(e, 9) == 102050, f"maze: child from_id not board: {u}")
        loc = get_bytes(e, 6)
        check(bool(loc) and any((get_var(loc[0], 1), get_var(loc[0], 2), get_var(loc[0], 3))),
              f"maze: child location missing: {u}")
        fl = get_bytes(e, 10)
        check(bool(fl) and (get_var(fl[0], 1), get_var(fl[0], 2), get_var(fl[0], 3)) == (140955, 40140, 34305),
              f"maze: child from_location mismatch: {u}")
        check(any(f == 7 and wt == 2 for f, wt, _ in parse_fields(e)),
              f"maze: child rotation field 7 missing: {u}")
    order = [c for c, _ in row["decoded"]]
    if 20104 in order and 20103 in order:
        check(order.index(20104) < order.index(20103),
              "maze: 20104 children must precede 20103 board reply")
    p20103 = parse_fields(get_bytes(replies_of(row, 20103)[0], 2)[0])
    check([(f, wt) for f, wt, _ in p20103] == [(1, 0), (3, 0)],
          f"maze: 20103 board reply must be minimal uniq+status: {p20103}")

    # Block-list filtering: requested unrelated block returns an empty 20101
    # without any reset/delete push.
    rows = rp.run(acct, login(acct) + [(20100, fb(1, enc_varint(100001001001)))])
    lst0 = replies_of(rows[-1], 20101)
    check(bool(lst0) and not get_bytes(lst0[0], 2),
          "maze: 20101 did not filter by requested block_list")
    check(not replies_of(rows[-1], 20104),
          "maze: unrelated block query emitted reset pushes")
    # Positive active block query: active dynamic children are returned full,
    # state is not mutated, and no reset pushes are emitted.
    rows = rp.run(acct, login(acct) + [(20100, fb(1, enc_varint(100001001002)))])
    lst1 = replies_of(rows[-1], 20101)
    items1 = get_bytes(lst1[0], 2) if lst1 else []
    dyn1 = [e for e in items1 if get_var(e, 2) is not None]
    check(len(dyn1) == 4 and all(get_var(e, 9) == 102050 for e in dyn1),
          f"maze: positive block query missing active dynamic children: {len(dyn1)}")
    check(not replies_of(rows[-1], 20104), "maze: active board query emitted reset pushes")
    # skip_dynamic statistics query returns static rows only and never mutates.
    rows = rp.run(acct, login(acct) + [(20100, fb(1, enc_varint(100001001002)) + fv(2, 1))])
    lst2 = replies_of(rows[-1], 20101)
    items2 = get_bytes(lst2[0], 2) if lst2 else []
    check(all(get_var(e, 2) is None for e in items2),
          f"maze: skip_dynamic returned dynamic rows: {len(items2)}")
    check(not replies_of(rows[-1], 20104), "maze: skip_dynamic emitted reset pushes")
    # Collect all four children.
    ops = [(20102, fv(1, uniq) + fv(3, 1)) for uniq, _ in kids]
    rows = rp.run(acct, login(acct) + ops)
    reward_rows = rows[-len(ops):]
    reward_total = {}
    for r in reward_rows:
        for iid, cnt in rewards_in(r):
            reward_total[iid] = reward_total.get(iid, 0) + cnt
    check(reward_total.get(770002, 0) == 10,
          f"maze: first ball reward wrong: {reward_total}")

    # After completion + relog list, the resettable maze is purged so it can spawn again,
    # and the client receives official-style 20104 delete_uid + status=1 reset pushes.
    rows = rp.run(acct, login(acct) + [(20100, b"")])
    lst = replies_of(rows[-1], 20101)
    uniqs = [get_var(it, 1) for it in get_bytes(lst[0], 2)] if lst else []
    check(102050 not in uniqs, "maze: completed board still persisted as completed in 20101")
    check(not any(u in uniqs for u, _ in kids), "maze: destroyed children still returned in 20101")
    reset_rows = []
    deleted_uids = []
    for b in replies_of(rows[-1], 20104):
        f = parse_fields(b)
        for raw in rel_fields(f, 1):
            if isinstance(raw, (bytes, bytearray)):
                deleted_uids.extend(packed_varints(raw))
        for e in get_bytes(b, 2):
            if get_var(e, 1) == 102050:
                reset_rows.append(e)
    check(any(get_var(e, 3) == 1 for e in reset_rows),
          f"maze: 20100 did not push 20104 status=1 reset for board: {reset_rows}")
    check(all(get_var(e, 2) is None and get_var(e, 8) is None for e in reset_rows),
          f"maze: reset ntf must be minimal uniq+status: {reset_rows}")
    check(all(u in deleted_uids for u, _ in kids) and 102050 in deleted_uids,
          f"maze: reset did not delete static board and stale dynamic children: deleted={deleted_uids} kids={kids}")
    cmds_reset = [c for c, _ in rows[-1]["decoded"]]
    idx20104 = [i for i, c in enumerate(cmds_reset) if c == 20104]
    idx20101 = [i for i, c in enumerate(cmds_reset) if c == 20101]
    check(bool(idx20104) and bool(idx20101) and max(idx20104) < min(idx20101),
          f"maze: 20104 reset pushes must precede 20101: {cmds_reset}")

    # Operate again: fresh children must spawn (movable ball restored).
    rows = rp.run(acct, login(acct) + [(20102, fv(1, 102050) + fv(3, 1))])
    kids2 = children_of(rows[-1])
    check(len(kids2) == 4, f"maze: replay board did not spawn 4 fresh children: {kids2}")
    check(all(u not in [k[0] for k in kids] for u, _ in kids2),
          f"maze: replay reused old child uniqs: {kids2}")
    # Collect reward child again: no duplicate reward (already claimed).
    op2 = next(((u, cfg) for u, cfg in kids2 if cfg == 12010), None)
    check(op2 is not None, f"maze: replay missing reward child 12010: {kids2}")
    if op2:
        rows = rp.run(acct, login(acct) + [(20102, fv(1, op2[0]) + fv(3, 1))])
        dup = rewards_in(rows[-1])
        check(not dup, f"maze: replay double-paid reward: {dup}")
    # Re-operating an active board must not purge in-progress children.
    rows = rp.run(acct, login(acct) + [(20102, fv(1, 102050) + fv(3, 1))])
    check(not children_of(rows[-1]),
          f"maze: active board reoperate respawned children: {children_of(rows[-1])}")
    # Collect the remaining replay children, then reoperate the completed board
    # directly WITHOUT an intervening 20100 list: fresh children must spawn.
    rest = [(20102, fv(1, u) + fv(3, 1)) for u, _ in kids2 if u != (op2[0] if op2 else 0)]
    rows = rp.run(acct, login(acct) + rest)
    rows = rp.run(acct, login(acct) + [(20102, fv(1, 102050) + fv(3, 1))])
    kids3 = children_of(rows[-1])
    check(len(kids3) == 4, f"maze: direct completed reoperate did not spawn 4 children: {kids3}")
    check(all(u not in [k[0] for k in kids2] for u, _ in kids3),
          f"maze: direct reoperate reused old children: {kids3}")

    # Configured battle-win unlock fixture: 104039 (template 201, block 100001001002)
    # is locked until battle play id 11120701 is won.
    acct2 = f"itestmazeu{stamp}"
    w.seed_progress(data, acct2, 11002, 0, items=[])
    w.seed_prog(data, acct2)
    rows = rp.run(acct2, login(acct2) + [(20100, fb(1, enc_varint(100001001002)))])
    lst_lock = replies_of(rows[-1], 20101)
    lock_uniqs = [get_var(it, 1) for it in get_bytes(lst_lock[0], 2)] if lst_lock else []
    check(104039 not in lock_uniqs, "maze: locked 104039 appeared in 20101 before battle win")
    rows = rp.run(acct2, login(acct2) + [(20102, fv(1, 104039) + fv(3, 1))])
    check(not children_of(rows[-1]), "maze: locked 104039 spawned children before battle win")
    leave = fv(1, 123456) + fv(2, 2) + fv(3, 109100401) + fv(4, 1) + fv(8, 11120701) + fv(15, 11120701)
    rows = rp.run(acct2, login(acct2) + [(20902, leave)])
    unlocked = []
    for b in replies_of(rows[-1], 20104):
        for e in get_bytes(b, 2):
            if get_var(e, 1) == 104039 and get_var(e, 3) == 1:
                unlocked.append(e)
    check(bool(unlocked), "maze: battle win did not push 20104 status=1 for 104039")
    rows = rp.run(acct2, login(acct2) + [(20102, fv(1, 104039) + fv(3, 1))])
    kidsb = children_of(rows[-1])
    check(len(kidsb) == 4, f"maze: unlocked 104039 did not spawn 4 children: {kidsb}")
    rows = rp.run(acct2, login(acct2) + [(20100, fb(1, enc_varint(100001001002)) + fv(2, 1))])
    lstb = replies_of(rows[-1], 20101)
    itb = get_bytes(lstb[0], 2) if lstb else []
    check(all(get_var(e, 2) is None for e in itb),
          "maze: skip_dynamic returned 104039 dynamic children")
    check(not replies_of(rows[-1], 20104),
          "maze: skip_dynamic after unlock emitted reset pushes")

    # Config mapping must match p_collectiontable: field 12=RadarID, field
    # 23=CollectionCategory (not swapped as before).
    col = json.loads((data / "collection.json").read_text())
    meta = col.get("collection_meta", {})
    check(meta.get("201", {}).get("radar_id") == 2 and meta.get("201", {}).get("category") == 2
          and meta.get("201", {}).get("reset") is True
          and meta.get("201", {}).get("refresh_config_id") == 1001
          and meta.get("201", {}).get("reward_limit_id") == 1,
          f"maze: collection_meta 201 mapping mismatch: {meta.get('201')}")
    check(meta.get("200", {}).get("radar_id") == 0 and meta.get("200", {}).get("category") == 1
          and meta.get("200", {}).get("reset") is True,
          f"maze: collection_meta 200 mapping mismatch: {meta.get('200')}")
    check(meta.get("301", {}).get("reset") is False,
          f"maze: collection_meta 301 should not reset: {meta.get('301')}")
    w104039 = col.get("world", {}).get("104039", {})
    check(w104039.get("unlock_type") == 1 and w104039.get("unlock_param") == 11120701,
          f"maze: world 104039 unlock mapping mismatch: {w104039}")
    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        return 1
    print("PASS: wallborne maze lifecycle (official child fields, block filtering, 20104 reset/delete push, config mapping, no double pay)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""NPC lifecycle + main-story cafe ordering regression test (Issue 1)."""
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


def npc_pos_entries(body):
    out = {}
    for entry in get_bytes(body, 2):
        nid = get_var(entry, 1)
        pos_msg = next((v for n, _w, v in parse_fields(entry) if n == 2), b"")
        rot_msg = next((v for n, _w, v in parse_fields(entry) if n == 3), b"")
        pf = parse_fields(pos_msg)
        rf = parse_fields(rot_msg)
        pos = [base.get_var_from(pf, i) or 0 for i in (1, 2, 3)]
        rot = [base.get_var_from(rf, i) or 0 for i in (1, 2, 3)]
        out[nid] = (pos, rot)
    return out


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

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    # Static NPC table audit: the café NPC exists in the client server-table
    # set and carries the official position/rotation recovered from 24461.
    npcs_doc = json.loads((data / "npcs.json").read_text())
    npcs = {int(n["id"]): n for n in npcs_doc.get("npcs", [])}
    cafe = npcs.get(17010100)
    check(cafe is not None, "npc table: cafe NPC 17010100 missing from data/npcs.json")
    if cafe:
        check(cafe["map_id"] == 100001001001, f"npc table: cafe map wrong: {cafe}")
        check(cafe["type"] == 102 and cafe["template_id"] == 102038,
              f"npc table: cafe type/template wrong: {cafe}")
        check(cafe["pos"] == [13983752, 3287555, 3214152],
              f"npc table: cafe position wrong: {cafe}")
        check(cafe["rot"] == [0, 18000, 0], f"npc table: cafe rotation wrong: {cafe}")
    map_npcs = [n for n in npcs.values() if n.get("map_id") == 100001001001]
    check(len(map_npcs) >= 90, f"npc table: map 100001001001 NPC count too small: {len(map_npcs)}")
    cats = {n.get("type") for n in map_npcs}
    check({102, 105, 106, 107, 108, 109, 115}.issubset(cats),
          f"npc table: map 100001001001 missing NPC categories: {sorted(cats)}")

    stamp = str(int(time.time()))[-6:]
    acct = f"itestcafe{stamp}"
    tid = 11003
    doc = json.loads((data / "tasks.json").read_text())
    idx_cafe = doc["tasks"][str(tid)]["steps"].index("1100304")
    w.seed_progress(data, acct, tid, idx_cafe, items=[])
    w.seed_prog(data, acct, wallet={"1": 5000})

    # Login and request NPC positions exactly like the client.
    rows = rp.run(acct, login(acct) + [(24460, fv(1, 100001001001))])
    pos_rows = replies_of(rows[-1], 24461)
    check(bool(pos_rows), "npc pos: no 24461 reply")
    entries = npc_pos_entries(pos_rows[0]) if pos_rows else {}
    check(17010100 in entries, "npc pos: cafe NPC 17010100 missing from 24461")
    if 17010100 in entries:
        check(entries[17010100] == ([13983752, 3287555, 3214152], [0, 18000, 0]),
              f"npc pos: cafe transform mismatch: {entries[17010100]}")
    for nid in (10050001, 10050009, 1991006, 33010001, 52080006):
        check(nid in entries, f"npc pos: expected functional NPC {nid} missing from 24461")
    check(len(entries) >= 90, f"npc pos: map 100001001001 returned only {len(entries)} NPCs")

    # Direct NPC-by-id navigation query also resolves the café NPC.
    rows = rp.run(acct, login(acct) + [(24462, fv(1, 17010100))])
    byid = replies_of(rows[-1], 24463)
    entries_byid = npc_pos_entries(byid[0]) if byid else {}
    check(entries_byid.get(17010100) == ([13983752, 3287555, 3214152], [0, 18000, 0]),
          f"npc pos by id: cafe transform mismatch: {entries_byid.get(17010100)}")

    # NPC interact record trigger (24502/24503) must echo and persist the
    # record; the client otherwise keeps RequestingStatesMap stuck.
    trig_body = fb(1, fv(1, 17010100) + fv(2, 2))
    rows = rp.run(acct, login(acct) + [(24502, trig_body)])
    t_rsp = replies_of(rows[-1], 24503)
    check(bool(t_rsp), "npc interact trigger: no 24503 reply")
    if t_rsp:
        f = parse_fields(t_rsp[0])
        rec = next((v for n, _w, v in f if n == 2), b"")
        rf = parse_fields(rec)
        check((base.get_var_from(f, 1) or 0) == 0,
              f"npc interact trigger: result not 0: {t_rsp[0].hex()}")
        check((base.get_var_from(rf, 1) or 0) == 17010100 and (base.get_var_from(rf, 2) or 0) == 2,
              f"npc interact trigger: record echo mismatch: {t_rsp[0].hex()}")
    rows = rp.run(acct, login(acct) + [(24500, b"")])
    lst_rsp = replies_of(rows[-1], 24501)
    check(bool(lst_rsp), "npc interact list: no 24501 reply")
    if lst_rsp:
        recs = []
        for rb in get_bytes(lst_rsp[0], 2):
            rf = parse_fields(rb)
            recs.append(((base.get_var_from(rf, 1) or 0), (base.get_var_from(rf, 2) or 0)))
        check((17010100, 2) in recs,
              f"npc interact list: persisted finished record missing: {recs}")

    # Client-side NPC interaction state change reports action 110030400 and
    # advances the step legitimately (server accepts the current client action).
    rows = rp.run(acct, login(acct) + [(10303, fv(1, 110030400) + fv(2, 1) + fv(3, 1))])
    upd = [s for r in rows[-1:] for s in base.task_updates(r) if s[0] == tid]
    check(any(s == 11003040 for _, s, _ in upd), f"cafe task: 110030400 did not advance to 11003040: {upd}")
    t = w.read_task_progress(data, acct)
    check(t.get("step_idx") == idx_cafe + 1,
          f"cafe task: persisted step expected {idx_cafe + 1}: {t}")

    # Ordering at the café's shop 202 completes type-52 action 1100304000.
    buy = fv(1, 202) + fb(2, fv(1, 20100001) + fv(2, 1))
    rows = rp.run(acct, login(acct) + [(10402, buy)])
    buy_row = rows[-1]
    rsp = replies_of(buy_row, 10403)
    check(bool(rsp) and (get_var(rsp[0], 1) or 0) == 0,
          f"cafe task: shop 202 order failed: {rsp[0].hex() if rsp else None}")
    upd = base.task_updates(buy_row)
    check(any(s == 1100305 for _, s, _ in upd),
          f"cafe task: shop 202 order did not advance 11003040->1100305: {upd}")
    t = w.read_task_progress(data, acct)
    check(t.get("step_idx") == idx_cafe + 2,
          f"cafe task: persisted step expected {idx_cafe + 2}: {t}")

    # Reconnect must preserve both NPC data and progressed step.
    rows = rp.run(acct, login(acct) + [(24460, fv(1, 100001001001))])
    entries2 = npc_pos_entries(replies_of(rows[-1], 24461)[0]) if replies_of(rows[-1], 24461) else {}
    check(entries2.get(17010100) == ([13983752, 3287555, 3214152], [0, 18000, 0]),
          f"cafe task: cafe NPC missing after reconnect: {entries2.get(17010100)}")
    check(w.read_task_progress(data, acct).get("step_idx") == idx_cafe + 2,
          "cafe task: progress lost after reconnect")

    w.cleanup_account(data, acct)
    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        return 1
    print("PASS: NPC lifecycle + cafe ordering (table-derived cafe NPC, 24461 transform, NPC interaction action, shop-202 order, reconnect)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

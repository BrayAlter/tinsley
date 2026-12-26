#!/usr/bin/env python3
"""Standalone isolated regression for manual Vitality (AddStamina, use_type 3).

Scope (supplementary, staged via authored datasets only):
  * Uses disposable copies of the authored `data/` tree and a private loopback
    `tinsley-server` on auto-selected free ports. It never touches shared
    servers, real accounts, official services, or recordings.
  * Exercises manual `CS_Item_Use_Count` 10213 for the authored AddStamina
    items 770003 (`Param[1]=1`) and 21308001 (`Param[1]=60`), matching the
    client StaminaExchangeItemEntry -> UseItem -> `_toUseItemReqBody` request
    (`item_id`, `item_num=count`).

Scenarios:
  1. Exact debit/restore and total cap from `P_ServerGlobalConfig`
     (`StaminaRegenMax=240`, `MaxStamina=9999`): 9996 + 60 is rejected with no
     frames/file change; 9996 +1 then +1x2 reaches exactly 9999; another +1 is
     rejected; rejected requests leave bag/state files byte-identical.
  2. Count overflow: `item_num = 2^32 + 1` must be rejected rather than
     truncating to a valid count of 1.
  3. Reconnect: re-login 10016 carries the persisted attr3 balance / attr4
     fulltime, the config-backed `role_info.global_conf` fields, and persisted
     bag counts.
  4. Below-cap timer: 100 + 60x2 = 220 (< 240), and the manually derived attr4
     anchor moves earlier by claim * interval; reconnect preserves it. This
     derived extension is deliberately kept distinct from capture-conformance:
     the official capture only covers business-reward spends and regen ticks,
     not AddStamina item use.
  5. Authored `UseLimit`: 21308001 (`use_limit=99`) rejects 100 with no frames
     or file change and accepts exactly 99; 770003 (`use_limit=0`) has no
     per-use cap. This is authored-table validation, not a captured server
     rejection.

Fixtures use an inert seeded cursor (task 11002 step 0, no finished tasks) so
login does not claim step 0's reward action `1100200100` (11201003#1 +
11401001#3) or grant story newcomer 1006; login-only runs are also checked to
leave the three account state files byte-identical before mutation requests.
"""
import argparse
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_integrated_gameplay as base  # noqa: E402
import test_server_waits as w  # noqa: E402
import run_isolated_quest_sweep as sw  # noqa: E402

fv = base.fv
parse_fields = base.parse_fields
get_var_from = base.get_var_from


def load_authored_config(source_data: Path):
    gameplay = json.loads((source_data / "gameplay.json").read_text(encoding="utf-8"))
    rows = gameplay["p_serverglobalconfig"]["rows"]
    conf = {row.get("Key"): float(row.get("Value")) for row in rows.values() if row.get("Key")}
    progression = json.loads((source_data / "progression.json").read_text(encoding="utf-8"))
    items = progression["items"]
    return {
        "regen_cap": int(conf["StaminaRegenMax"]),
        "max_stamina": int(conf["MaxStamina"]),
        "interval_ms": int(conf["StaminaRegenInterval"] * 1000),
        "items": items,
    }


def item_use_body(item_id: int, item_num: int) -> bytes:
    return fv(1, item_id) + fv(2, item_num)


def parse_item_use_reply(body: bytes):
    f = parse_fields(body)
    return tuple(get_var_from(f, n) or 0 for n in (1, 2, 3, 4))


def parse_bag_change(body: bytes):
    f = parse_fields(body)
    reason = get_var_from(f, 1) or 0
    items = []
    for n, wt, v in f:
        if n == 2 and wt == 2:
            ef = parse_fields(v)
            items.append((get_var_from(ef, 1) or 0, get_var_from(ef, 2) or 0))
    return reason, items


def parse_attr_update(body: bytes):
    out = []
    for n, wt, v in parse_fields(body):
        if n == 1 and wt == 2:
            af = parse_fields(v)
            ty = get_var_from(af, 1)
            if ty is None:
                continue
            v3 = get_var_from(af, 3)
            v4 = get_var_from(af, 4)
            if v3 is not None:
                out.append((ty, v3, "uint32"))
            elif v4 is not None:
                out.append((ty, v4, "int64"))
    return out


def parse_enter_map_global_conf(body: bytes):
    f = parse_fields(body)
    role_info = next((v for n, wt, v in f if n == 4 and wt == 2), b"")
    rf = parse_fields(role_info)
    conf = next((v for n, wt, v in rf if n == 3 and wt == 2), b"")
    if not conf:
        return None
    out = {}
    for n, wt, v in parse_fields(conf):
        if wt == 0:
            out[n] = v
    return out


def parse_enter_map_attrs(body: bytes):
    f = parse_fields(body)
    role_info = next((v for n, wt, v in f if n == 4 and wt == 2), b"")
    rf = parse_fields(role_info)
    base_info = next((v for n, wt, v in rf if n == 1 and wt == 2), b"")
    bf = parse_fields(base_info)
    attrs = {}
    kinds = {}
    for n, wt, v in bf:
        if n == 5 and wt == 2:
            af = parse_fields(v)
            ty = get_var_from(af, 1)
            if ty is None:
                continue
            v3 = get_var_from(af, 3)
            v4 = get_var_from(af, 4)
            if v3 is not None:
                attrs[ty] = v3
                kinds[ty] = "uint32"
            elif v4 is not None:
                attrs[ty] = v4
                kinds[ty] = "int64"
    return attrs, kinds


def rows_for(rows, cmd):
    return [r for r in rows if r.get("req") == cmd]


def seed_vitality_account(data: Path, acct: str, items, stamina: int, fulltime_ms: int = 0):
    # Inert cursor: task 11002 step 0 with no finished tasks. Seeding past
    # step 0 makes login's legacy reward recovery claim action 1100200100
    # (11201003#1 + 11401001#3); seeding finished task 11001 grants story
    # newcomer 1006 and mutates the roster. Neither belongs to Vitality use.
    w.seed_progress(
        data,
        acct,
        11002,
        0,
        finished=[],
        items=items,
    )
    w.seed_roster(data, acct, [1002])
    w.seed_prog(
        data,
        acct,
        stamina=stamina,
        stamina_fulltime_ms=fulltime_ms,
    )


def enter_map_requests(acct: str):
    """Login plus CS_Finish_Enter_Map 10015, which triggers the 10016 snapshot
    (and gateway Vitality reconciliation) used for connect/reconnect display."""
    rid = base.role_id_for(acct)
    return base.login(acct) + [
        (10015, fv(1, rid) + fv(2, 101001001001) + fv(3, 0)),
    ]


def bag_items(data: Path, acct: str):
    return {int(i): int(c) for i, c in w.read_progress(data, acct).get("items", [])}


def file_snapshot(data: Path, acct: str):
    out = {}
    for name in (
        f"progress_{acct}.json",
        f"prog_{acct}.json",
        f"progress_{acct}_chars.json",
    ):
        p = data / name
        out[name] = p.read_bytes() if p.exists() else None
    return out


def cleanup(data: Path, acct: str):
    for p in data.glob(f"*{acct}*"):
        if p.is_file():
            try:
                p.unlink()
            except OSError:
                pass


def login_attrs(rows):
    bodies = []
    for row in rows:
        bodies.extend(base.replies_of(row, 10016))
    if not bodies:
        return None, None, None
    attrs, kinds = parse_enter_map_attrs(bodies[0])
    return attrs, kinds, parse_enter_map_global_conf(bodies[0])


def check_inert_cursor(data: Path, acct: str, check, label: str):
    task = (w.read_progress(data, acct) or {}).get("task") or {}
    check(
        task.get("task_id") == 11002
        and task.get("step_idx") == 0
        and not task.get("finished"),
        f"{label}: inert seed cursor changed: {task}",
    )


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument(
        "--server-exe",
        default=os.environ.get(
            "TINSLEY_SERVER_EXE", str(ROOT / "target" / "release" / "tinsley-server.exe")
        ),
    )
    ap.add_argument(
        "--tools-exe",
        default=os.environ.get(
            "TINSLEY_TOOLS_EXE", str(ROOT / "target" / "release" / "tinsley-tools.exe")
        ),
    )
    ap.add_argument("--source-data", default=str(ROOT / "data"))
    ap.add_argument("--keep-workdir", action="store_true")
    args = ap.parse_args()

    server_exe = Path(args.server_exe)
    tools_exe = Path(args.tools_exe)
    source_data = Path(args.source_data)
    if not server_exe.is_file():
        raise SystemExit(f"server binary missing: {server_exe}")
    if not tools_exe.is_file():
        raise SystemExit(f"tools binary missing: {tools_exe}")
    if not (source_data / "progression.json").is_file():
        raise SystemExit(f"source data missing progression.json: {source_data}")

    cfg = load_authored_config(source_data)
    items = cfg["items"]
    vit1, vit60 = 770003, 21308001
    amount1 = items[str(vit1)]["param"][0]
    amount60 = items[str(vit60)]["param"][0]
    regen_cap = cfg["regen_cap"]
    max_stamina = cfg["max_stamina"]
    interval = cfg["interval_ms"]
    expected_conf = {3: regen_cap, 4: max_stamina, 5: interval // 1000}

    stamp = str(int(time.time()))[-6:]
    failures = []
    work = Path(tempfile.mkdtemp(prefix="tinsley-vitality-"))

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    stage = sw.IsolatedStage(work, "manual-vitality", source_data)
    try:
        stage.prepare()
        data = stage.data_dir
        gate, http = sw.select_ports()
        stage.start(server_exe, gate, http)
        rp = w.Replay(gate, tools_exe, data)

        # -------------------------------------------------------------------
        # Scenario 1: exact per-use amount, total cap, no partial mutation,
        # reconnect persistence (9996 start, above natural 240 cap).
        # -------------------------------------------------------------------
        acct_a = f"itestvitcap{stamp}"
        try:
            start = min(max_stamina - 3, 9996)
            seed_vitality_account(
                data,
                acct_a,
                [[vit1, 5], [vit60, 2], [11201003, 1]],
                start,
            )
            rows = rp.run(acct_a, enter_map_requests(acct_a))
            attrs, kinds, conf = login_attrs(rows)
            check(attrs is not None and bool(attrs), "cap: login emitted no 10016")
            if attrs:
                check(attrs.get(3) == start, f"cap: initial attr3={attrs.get(3)} expected {start}")
                check(attrs.get(4) == 0, f"cap: initial attr4={attrs.get(4)} expected 0")
                check(kinds.get(3) == "uint32", f"cap: attr3 kind={kinds.get(3)}")
                check(kinds.get(4) == "int64", f"cap: attr4 kind={kinds.get(4)}")
            check(conf == expected_conf,
                  f"cap: 10016 global_conf={conf} expected {expected_conf}")
            check_inert_cursor(data, acct_a, check, "cap")
            check(bag_items(data, acct_a) == {vit1: 5, vit60: 2, 11201003: 1},
                  f"cap: login changed bag: {bag_items(data, acct_a)}")

            # Login after the map-enter warmup must not mutate account state.
            snap = file_snapshot(data, acct_a)
            rows = rp.run(acct_a, base.login(acct_a))
            check(file_snapshot(data, acct_a) == snap,
                  "cap: login alone changed account files")
            check(bag_items(data, acct_a) == {vit1: 5, vit60: 2, 11201003: 1},
                  f"cap: login alone changed bag: {bag_items(data, acct_a)}")

            # 9996 + 60 > 9999: rejected atomically, no frames, files untouched.
            snap = file_snapshot(data, acct_a)
            rows = rp.run(acct_a, base.login(acct_a) + [(10213, item_use_body(vit60, 1))])
            use_rows = rows_for(rows, 10213)
            check(len(use_rows) == 1, "cap: missing 10213 use row")
            if use_rows:
                u = use_rows[0]
                replies = base.replies_of(u, 10214)
                check(len(replies) == 1, "cap: missing 10214 reply")
                if replies:
                    check(parse_item_use_reply(replies[0]) == (1, vit60, 0, 1),
                          f"cap: over-cap reply={parse_item_use_reply(replies[0])}")
                cmds = [c for c, _ in u["decoded"]]
                check(10212 not in cmds and 10205 not in cmds,
                      f"cap: rejected use emitted frames: {cmds}")
            check(file_snapshot(data, acct_a) == snap,
                  "cap: rejected over-cap request changed account files")
            prog = w.read_prog(data, acct_a)
            check(prog.get("stamina") == start,
                  f"cap: rejected request changed stamina: {prog.get('stamina')}")

            # Exact boundary: +1 then +2 reaches max_stamina; bag count removed.
            rows = rp.run(
                acct_a,
                base.login(acct_a) + [
                    (10213, item_use_body(vit1, 1)),
                    (10213, item_use_body(vit1, 2)),
                ],
            )
            use_rows = rows_for(rows, 10213)
            check(len(use_rows) == 2, f"cap: expected 2 use rows, got {len(use_rows)}")
            if len(use_rows) == 2:
                r1, r2 = use_rows
                rep1 = base.replies_of(r1, 10214)
                rep2 = base.replies_of(r2, 10214)
                check(bool(rep1) and parse_item_use_reply(rep1[0]) == (0, vit1, 1, 1),
                      f"cap: +1 reply={parse_item_use_reply(rep1[0]) if rep1 else None}")
                check(bool(rep2) and parse_item_use_reply(rep2[0]) == (0, vit1, 2, 2),
                      f"cap: +2 reply={parse_item_use_reply(rep2[0]) if rep2 else None}")
                bag1 = base.replies_of(r1, 10212)
                bag2 = base.replies_of(r2, 10212)
                attr1 = base.replies_of(r1, 10205)
                attr2 = base.replies_of(r2, 10205)
                check(bool(bag1) and parse_bag_change(bag1[0]) == (3, [(vit1, 4)]),
                      f"cap: first 10212={parse_bag_change(bag1[0]) if bag1 else None}")
                check(bool(bag2) and parse_bag_change(bag2[0]) == (3, [(vit1, 2)]),
                      f"cap: second 10212={parse_bag_change(bag2[0]) if bag2 else None}")
                check(bool(attr1) and parse_attr_update(attr1[0]) ==
                      [(3, start + amount1, "uint32"), (4, 0, "int64")],
                      f"cap: first 10205={parse_attr_update(attr1[0]) if attr1 else None}")
                check(bool(attr2) and parse_attr_update(attr2[0]) ==
                      [(3, start + 3 * amount1, "uint32"), (4, 0, "int64")],
                      f"cap: second 10205={parse_attr_update(attr2[0]) if attr2 else None}")
            prog = w.read_prog(data, acct_a)
            check(prog.get("stamina") == max_stamina,
                  f"cap: stamina={prog.get('stamina')} expected {max_stamina}")
            check(prog.get("stamina_fulltime_ms") == 0,
                  f"cap: fulltime={prog.get('stamina_fulltime_ms')} expected 0")
            bag = bag_items(data, acct_a)
            check(bag == {vit1: 2, vit60: 2, 11201003: 1}, f"cap: bag after uses={bag}")
            daily = ((prog.get("activity") or {}).get("daily") or {}).get("progress") or {}
            check(daily.get("26") == 3, f"cap: subtype26={daily.get('26')} expected 3")

            # Reject at cap (bag still has 2): no mutation, no frames.
            snap = file_snapshot(data, acct_a)
            rows = rp.run(acct_a, base.login(acct_a) + [(10213, item_use_body(vit1, 1))])
            use_rows = rows_for(rows, 10213)
            if use_rows:
                replies = base.replies_of(use_rows[0], 10214)
                check(bool(replies) and parse_item_use_reply(replies[0]) == (1, vit1, 0, 1),
                      f"cap: at-cap rejection reply="
                      f"{parse_item_use_reply(replies[0]) if replies else None}")
                cmds = [c for c, _ in use_rows[0]["decoded"]]
                check(10212 not in cmds and 10205 not in cmds,
                      f"cap: at-cap rejection emitted frames: {cmds}")
            check(file_snapshot(data, acct_a) == snap,
                  "cap: at-cap rejection changed account files")

            # Count overflow: 2^32+1 must not truncate to 1.
            snap = file_snapshot(data, acct_a)
            rows = rp.run(
                acct_a,
                base.login(acct_a) + [
                    (10213, item_use_body(vit1, (1 << 32) + 1)),
                ],
            )
            use_rows = rows_for(rows, 10213)
            if use_rows:
                replies = base.replies_of(use_rows[0], 10214)
                check(bool(replies) and parse_item_use_reply(replies[0])[0] == 1,
                      f"overflow: wrong reply="
                      f"{parse_item_use_reply(replies[0]) if replies else None}")
                check(parse_item_use_reply(replies[0])[2] == 0,
                      f"overflow: success field nonzero: {parse_item_use_reply(replies[0])}")
                cmds = [c for c, _ in use_rows[0]["decoded"]]
                check(10212 not in cmds and 10205 not in cmds,
                      f"overflow: rejected request emitted frames: {cmds}")
            check(file_snapshot(data, acct_a) == snap,
                  "overflow: rejected request changed account files")

            # Reconnect: 10016 reports persisted balance/fulltime and bag intact.
            rows = rp.run(acct_a, enter_map_requests(acct_a))
            attrs, kinds, conf = login_attrs(rows)
            if attrs:
                check(attrs.get(3) == max_stamina,
                      f"reconnect: attr3={attrs.get(3)} expected {max_stamina}")
                check(attrs.get(4) == 0, f"reconnect: attr4={attrs.get(4)} expected 0")
            check(conf == expected_conf,
                  f"reconnect: 10016 global_conf={conf} expected {expected_conf}")
            check(bag_items(data, acct_a) == {vit1: 2, vit60: 2, 11201003: 1},
                  f"reconnect: bag changed: {bag_items(data, acct_a)}")
            prog = w.read_prog(data, acct_a)
            check(prog.get("stamina") == max_stamina,
                  f"reconnect: persisted stamina={prog.get('stamina')}")
        finally:
            cleanup(data, acct_a)

        # -------------------------------------------------------------------
        # Scenario 2: below-cap exact 60x2 restore and derived timer anchor;
        # reconnect preserves both balance and fulltime.
        # -------------------------------------------------------------------
        acct_b = f"itestvittime{stamp}"
        try:
            start_b = regen_cap - 140  # 100 with authored 240/360s config
            seed_vitality_account(
                data,
                acct_b,
                [[vit60, 2], [vit1, 5]],
                start_b,
            )
            t0 = int(time.time() * 1000)
            rows = rp.run(acct_b, enter_map_requests(acct_b))
            t1 = int(time.time() * 1000)
            attrs, _, conf = login_attrs(rows)
            check(attrs is not None and bool(attrs), "timer: login emitted no 10016 attrs")
            check(conf == expected_conf,
                  f"timer: 10016 global_conf={conf} expected {expected_conf}")
            check_inert_cursor(data, acct_b, check, "timer")
            check(bag_items(data, acct_b) == {vit60: 2, vit1: 5},
                  f"timer: login changed bag: {bag_items(data, acct_b)}")
            login_ft = attrs.get(4, 0) if attrs else 0
            if attrs:
                check(attrs.get(3) == start_b,
                      f"timer: initial attr3={attrs.get(3)} expected {start_b}")
                check(t0 + (regen_cap - start_b) * interval <= login_ft
                      <= t1 + (regen_cap - start_b) * interval + interval,
                      f"timer: login fulltime {login_ft} not anchored to login time")
            snap = file_snapshot(data, acct_b)
            rows = rp.run(acct_b, base.login(acct_b))
            check(file_snapshot(data, acct_b) == snap,
                  "timer: login alone changed account files")
            rows = rp.run(
                acct_b,
                base.login(acct_b) + [(10213, item_use_body(vit60, 2))],
            )
            use_rows = rows_for(rows, 10213)
            check(len(use_rows) == 1, "timer: missing 10213 use row")
            expected_balance = start_b + 2 * amount60
            check(expected_balance < regen_cap,
                  f"timer: test setup expects below-cap result, got {expected_balance}")
            if use_rows:
                u = use_rows[0]
                replies = base.replies_of(u, 10214)
                check(bool(replies) and parse_item_use_reply(replies[0]) == (0, vit60, 2, 2),
                      f"timer: reply="
                      f"{parse_item_use_reply(replies[0]) if replies else None}")
                attrs_frames = base.replies_of(u, 10205)
                check(bool(attrs_frames), "timer: missing 10205 attr update")
                if attrs_frames:
                    updates = parse_attr_update(attrs_frames[0])
                    check(updates[0] == (3, expected_balance, "uint32"),
                          f"timer: attr3 update={updates[0] if updates else None}")
                    check(len(updates) == 2 and updates[1][0] == 4 and updates[1][2] == "int64",
                          f"timer: attr4 update={updates}")
                    use_ft = updates[1][1] if len(updates) == 2 else -1
                    expected_base = login_ft
                    expected_ft = expected_base - 2 * amount60 * interval
                    # Manually derived extension, not capture conformance: no
                    # official capture covers attr4 after an AddStamina use.
                    # Between logins no whole regen tick elapses (6 min); the
                    # derived formula moves attr4 earlier by claim*interval.
                    check(use_ft == expected_ft,
                          f"timer: attr4={use_ft} expected derived {expected_ft} "
                          f"(login_ft={login_ft})")
                bag_frames = base.replies_of(u, 10212)
                check(bool(bag_frames) and parse_bag_change(bag_frames[0]) == (3, [(vit60, 0)]),
                      f"timer: 10212={parse_bag_change(bag_frames[0]) if bag_frames else None}")
            prog = w.read_prog(data, acct_b)
            check(prog.get("stamina") == expected_balance,
                  f"timer: stamina={prog.get('stamina')} expected {expected_balance}")
            persisted_ft = prog.get("stamina_fulltime_ms")
            check(isinstance(persisted_ft, int) and persisted_ft > 0,
                  f"timer: fulltime not persisted below cap: {persisted_ft}")
            check(bag_items(data, acct_b) == {vit1: 5},
                  f"timer: bag={bag_items(data, acct_b)}")

            # Reconnect 10016 must carry persisted attr3/attr4 and bag counts.
            rows = rp.run(acct_b, enter_map_requests(acct_b))
            attrs, _, conf = login_attrs(rows)
            if attrs:
                check(attrs.get(3) == expected_balance,
                      f"timer: reconnect attr3={attrs.get(3)} expected {expected_balance}")
                check(attrs.get(4) == persisted_ft,
                      f"timer: reconnect attr4={attrs.get(4)} expected {persisted_ft}")
            check(conf == expected_conf,
                  f"timer: reconnect 10016 global_conf={conf} expected {expected_conf}")
            check(bag_items(data, acct_b) == {vit1: 5},
                  f"timer: reconnect bag={bag_items(data, acct_b)}")
        finally:
            cleanup(data, acct_b)

        # -------------------------------------------------------------------
        # Scenario 3: authored UseLimit on manual AddStamina exchange.
        # 21308001 has use_limit=99 (Param[1]=60); 770003 has use_limit=0
        # (no per-use cap, exercised by scenarios 1/2). Authored-table
        # validation, not a captured official rejection.
        # -------------------------------------------------------------------
        acct_c = f"itestvitlimit{stamp}"
        try:
            limit60 = items[str(vit60)].get("use_limit")
            if limit60 != 99:
                check(False, f"limit: authored {vit60} use_limit={limit60} expected 99")
            seed_vitality_account(data, acct_c, [[vit60, 100]], start_b)
            rows = rp.run(acct_c, enter_map_requests(acct_c))
            attrs, _, conf = login_attrs(rows)
            check(attrs is not None and attrs.get(3) == start_b,
                  f"limit: initial attr3={attrs.get(3) if attrs else None} expected {start_b}")
            check(conf == expected_conf,
                  f"limit: 10016 global_conf={conf} expected {expected_conf}")
            check_inert_cursor(data, acct_c, check, "limit")
            check(bag_items(data, acct_c) == {vit60: 100},
                  f"limit: login changed bag: {bag_items(data, acct_c)}")
            snap = file_snapshot(data, acct_c)
            rows = rp.run(acct_c, base.login(acct_c))
            check(file_snapshot(data, acct_c) == snap,
                  "limit: login alone changed account files")

            # 100 > UseLimit 99: rejected atomically, no frames/file change.
            rows = rp.run(acct_c, base.login(acct_c) + [(10213, item_use_body(vit60, 100))])
            use_rows = rows_for(rows, 10213)
            check(len(use_rows) == 1, "limit: missing 10213 use row for count 100")
            if use_rows:
                replies = base.replies_of(use_rows[0], 10214)
                check(bool(replies) and parse_item_use_reply(replies[0]) == (1, vit60, 0, 100),
                      f"limit: over-limit reply="
                      f"{parse_item_use_reply(replies[0]) if replies else None}")
                cmds = [c for c, _ in use_rows[0]["decoded"]]
                check(10212 not in cmds and 10205 not in cmds,
                      f"limit: over-limit request emitted frames: {cmds}")
            check(file_snapshot(data, acct_c) == snap,
                  "limit: over-limit request changed account files")
            check(bag_items(data, acct_c) == {vit60: 100},
                  f"limit: over-limit request changed bag: {bag_items(data, acct_c)}")
            check(w.read_prog(data, acct_c).get("stamina") == start_b,
                  f"limit: over-limit request changed stamina: "
                  f"{w.read_prog(data, acct_c).get('stamina')}")

            # Exactly UseLimit 99 accepted: +5940 over natural cap -> attr4 0.
            limit_after = start_b + 99 * amount60
            check(limit_after <= max_stamina,
                  f"limit: setup total {limit_after} exceeds max_stamina {max_stamina}")
            rows = rp.run(acct_c, base.login(acct_c) + [(10213, item_use_body(vit60, 99))])
            use_rows = rows_for(rows, 10213)
            check(len(use_rows) == 1, "limit: missing 10213 use row for count 99")
            if use_rows:
                u = use_rows[0]
                replies = base.replies_of(u, 10214)
                check(bool(replies) and parse_item_use_reply(replies[0]) == (0, vit60, 99, 99),
                      f"limit: at-limit reply="
                      f"{parse_item_use_reply(replies[0]) if replies else None}")
                attrs_frames = base.replies_of(u, 10205)
                check(bool(attrs_frames)
                      and parse_attr_update(attrs_frames[0]) ==
                      [(3, limit_after, "uint32"), (4, 0, "int64")],
                      f"limit: 10205={parse_attr_update(attrs_frames[0]) if attrs_frames else None}")
                bag_frames = base.replies_of(u, 10212)
                check(bool(bag_frames)
                      and parse_bag_change(bag_frames[0]) == (3, [(vit60, 1)]),
                      f"limit: 10212={parse_bag_change(bag_frames[0]) if bag_frames else None}")
            prog = w.read_prog(data, acct_c)
            check(prog.get("stamina") == limit_after,
                  f"limit: stamina={prog.get('stamina')} expected {limit_after}")
            check(prog.get("stamina_fulltime_ms") == 0,
                  f"limit: fulltime={prog.get('stamina_fulltime_ms')} expected 0")
            check(bag_items(data, acct_c) == {vit60: 1},
                  f"limit: bag={bag_items(data, acct_c)}")
            daily = ((prog.get("activity") or {}).get("daily") or {}).get("progress") or {}
            check(daily.get("26") == 99, f"limit: subtype26={daily.get('26')} expected 99")
            rows = rp.run(acct_c, enter_map_requests(acct_c))
            attrs, _, conf = login_attrs(rows)
            if attrs:
                check(attrs.get(3) == limit_after,
                      f"limit: reconnect attr3={attrs.get(3)} expected {limit_after}")
                check(attrs.get(4) == 0,
                      f"limit: reconnect attr4={attrs.get(4)} expected 0")
            check(conf == expected_conf,
                  f"limit: reconnect global_conf={conf} expected {expected_conf}")
        finally:
            cleanup(data, acct_c)
    finally:
        stage.stop()
        if not args.keep_workdir:
            shutil.rmtree(work, ignore_errors=True)
        else:
            print(f"kept workdir: {work}")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        return 1
    print(
        "PASS: manual Vitality use_type 3 exact authored amounts, max cap, "
        "count overflow rejection, Authored UseLimit rejection, atomic "
        "no-mutation rejects, 10016 global_conf fields, reconnect "
        "attr3/attr4+bag persistence, and derived below-cap timer anchor"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())

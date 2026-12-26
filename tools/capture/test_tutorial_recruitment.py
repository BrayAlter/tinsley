#!/usr/bin/env python3
"""Focused loopback regression for the deterministic tutorial recruitment path.

Scope (staged/seeded, supplementary):
  * Uses three disposable, allowlisted copies of the authored `data/` datasets
    and private loopback `tinsley-server` instances on auto-selected free
    ports. It never touches the shared server, official install, recordings,
    or tester saves.
  * Accounts are synthetic and seed task 11002 at step `11002059` (one step
    before the final step `11002061`). This is a STAGED precondition: it keeps
    the provisional step-entry scripted unlock at `11002061` out of the way so
    the deterministic pool-1001 first-single branch can be observed on the
    wire. It is not natural progression and does not assert task 11002 finish;
    the legacy compatibility path (with its documented provisional-grant
    limitation) remains in `test_revelation_lifecycle.py`.

Scenarios:
  1. Valid narrow precondition against authored local data: first single
     `10720 {pool_id:1001}` costs `21100001 x1`, grants `11041004` (character
     1004), credits extra `21100003 x3`, emits the captured 10206/10107/10217/
     20802/10212-reason-46 shape in order, persists pool state, updates the
     recorded 10723 banner shape, and is idempotent on reconnect.
  2. Same valid precondition with a STAGED copy of `gacha_rules.json` whose
     pool-1001 reward list omits `11041004` and whose duplicate rules are
     empty: the deterministic reward/extra and frames must be unchanged. This
     is the old debit-without-reward defect regression.
  3. Same valid precondition with a STAGED copy of `progression.json` whose
     item table omits `11041004`: preflight must fail closed with a nonzero
     gacha error, no cost debit, no roster/bag/pool/task mutation, no reward
     frames, and unchanged account files.
  4. Pre-owned Lorin (staged roster already contains 1004) with a STAGED
     `gacha_rules.json` giving pool 1001 one deterministic ordinary reward:
     deterministic tutorial path must fall through to ordinary gacha only (no
     tutorial newcomer/10206 shape/extra), debiting the normal cost without
     inventing duplicate-conversion semantics.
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
get_var = base.get_var
get_var_from = base.get_var_from

CMD_BAG_CHANGE = 10212
CMD_PRECIOUS = 10206
CMD_NEWCOMER = 10107
CMD_AWARD = 10217
CMD_MONEY_UPDATE = 10404
CMD_OUTSIDE_ATTRIB = 20802
OWNED_INST_BASE = 7_362_406_472_674_000_000


def parse_precious(body):
    f = parse_fields(body)
    source = get_var_from(f, 1) or 0
    items = []
    for num, wt, val in f:
        if num == 2 and wt == 2:
            e = parse_fields(val)
            entry = {
                "item_id": get_var_from(e, 1) or 0,
                "is_new": bool(get_var_from(e, 2) or 0),
                "repeat": [],
                "extra": [],
            }
            for en, ewt, ev in e:
                if en == 3 and ewt == 2:
                    cf = parse_fields(ev)
                    entry["repeat"].append((get_var_from(cf, 1), get_var_from(cf, 2)))
                if en == 4 and ewt == 2:
                    cf = parse_fields(ev)
                    entry["extra"].append((get_var_from(cf, 1), get_var_from(cf, 2)))
            items.append(entry)
    return source, items


def parse_newcomer(body):
    inner = next((v for f, wt, v in parse_fields(body) if f == 1 and wt == 2), b"")
    nf = parse_fields(inner)
    return (get_var_from(nf, 1), get_var_from(nf, 2), get_var_from(nf, 3))


def parse_award_items(body):
    items = []
    for f, wt, v in parse_fields(body):
        if f == 1 and wt == 2:
            ef = parse_fields(v)
            items.append((
                get_var_from(ef, 1) or 0,
                get_var_from(ef, 2) or 0,
                bool(get_var_from(ef, 3) or 0),
            ))
    return items


def parse_bag_change(body):
    f = parse_fields(body)
    reason = get_var_from(f, 1) or 0
    items = []
    for num, wt, val in f:
        if num == 2 and wt == 2:
            ef = parse_fields(val)
            items.append((get_var_from(ef, 1) or 0, get_var_from(ef, 2) or 0))
    return reason, items


def parse_attrib_inst(body):
    inner = next((v for f, wt, v in parse_fields(body) if f == 1 and wt == 2), b"")
    nf = parse_fields(inner)
    return get_var_from(nf, 1)


def pool_states(rows):
    out = None
    for r in rows:
        for c, b in r.get("decoded", []):
            if c != 10723:
                continue
            states = []
            for f, wt, x in parse_fields(b):
                if f == 2 and wt == 2:
                    states.append((get_var(x, 2), get_var(x, 1) or 0))
            out = (states, get_var(b, 3), get_var(b, 4))
    return out


def cleanup_pattern(data_dir, acct):
    for p in Path(data_dir).glob(f"*{acct}*"):
        if p.is_file():
            try:
                p.unlink()
            except OSError:
                pass


def bag_counts(data_dir, acct):
    return {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}


def seed_narrow(acct, data_dir, tasks, items, roster):
    """Stage task 11002 one step before 11002061 so provisional unlock is inert."""
    idx = tasks["tasks"]["11002"]["steps"].index("11002059")
    w.seed_progress(data_dir, acct, 11002, idx, finished=[[10001, 1], [11001, 1]], items=items)
    w.seed_roster(data_dir, acct, roster)
    w.seed_prog(data_dir, acct)
    return idx


def check_clean_precondition(data_dir, acct, idx, check, label, owned=False):
    p = w.read_progress(data_dir, acct)
    roster = json.loads((data_dir / f"progress_{acct}_chars.json").read_text())
    prog = w.read_prog(data_dir, acct)
    if owned:
        check(1004 in roster, f"{label}: precondition missing staged 1004: {roster}")
    else:
        check(1004 not in roster, f"{label}: precondition already owned 1004: {roster}")
    check(not (prog.get("gacha") or {}), f"{label}: precondition gacha state not empty: {prog.get('gacha')}")
    check(int(p["task"]["step_idx"]) == idx,
          f"{label}: precondition task cursor moved: {p['task']}")


def assert_deterministic_pull(rows, data_dir, acct, check, label):
    check(any(c == 10721 for r in rows for c, _ in r.get("decoded", [])),
          f"{label}: pull reply 10721 missing")
    pull_rows = [r for r in rows if any(c == 10721 for c, _ in r.get("decoded", []))]
    if not pull_rows:
        return None
    pull_row = pull_rows[-1]
    decoded = pull_row["decoded"]
    cmds = [c for c, _ in decoded]
    replies = base.replies_of(pull_row, 10721)
    if replies:
        code = base.get_var(replies[0], 1)
        check(code in (None, 0), f"{label}: 10721 result code nonzero: {code}")
        cost = base.get_bytes(replies[0], 2)
        if cost:
            cf = parse_fields(cost[0])
            check((get_var_from(cf, 1), get_var_from(cf, 2)) == (21100001, 1),
                  f"{label}: 10721 cost wrong: {parse_fields(cost[0])}")
        else:
            check(False, f"{label}: 10721 cost field missing")
    else:
        check(False, f"{label}: 10721 reply missing")

    # 10206 exact presentation shape, one entry only.
    p06 = [b for c, b in decoded if c == CMD_PRECIOUS]
    check(len(p06) == 1, f"{label}: expected one 10206 frame, got {len(p06)}")
    if p06:
        src, entries = parse_precious(p06[0])
        check(src == 18, f"{label}: 10206 source wrong: {src}")
        check(entries == [{
            "item_id": 11041004,
            "is_new": True,
            "repeat": [],
            "extra": [(21100003, 3)],
        }], f"{label}: 10206 shape wrong: {entries}")

    # 10107 newcomer for character 1004 from the use_type 6 path.
    nc = [parse_newcomer(b) for b in base.replies_of(pull_row, CMD_NEWCOMER)]
    check((OWNED_INST_BASE + 1004, 1004, 1) in nc,
          f"{label}: 10107 newcomer for 1004 wrong/missing: {nc}")

    # 10217 summary contains is_new 11041004, and 10206 precedes it and 10721.
    p17 = [b for c, b in decoded if c == CMD_AWARD]
    check(bool(p17), f"{label}: 10217 frame missing")
    if p17:
        awards = parse_award_items(p17[0])
        check((11041004, 1, True) in awards,
              f"{label}: 10217 missing is_new 11041004: {awards}")
    if CMD_PRECIOUS in cmds and CMD_AWARD in cmds:
        check(cmds.index(CMD_PRECIOUS) < cmds.index(CMD_AWARD),
              f"{label}: 10206 must precede 10217")
    check(CMD_PRECIOUS in cmds and 10721 in cmds and cmds.index(CMD_PRECIOUS) < cmds.index(10721),
          f"{label}: 10206 must precede 10721")

    # Cost bag change reason 46 leaves currency at 0; extra money update 10404.
    bag46 = [parse_bag_change(b) for b in base.replies_of(pull_row, CMD_BAG_CHANGE)]
    check((46, [(21100001, 0)]) in bag46,
          f"{label}: reason-46 cost bag change wrong/missing: {bag46}")
    check(bool(base.replies_of(pull_row, CMD_MONEY_UPDATE)),
          f"{label}: money update 10404 for extra 21100003 missing")

    # 20802 for the owned 1004 instance; no guessed 23916 payload.
    attr = [parse_attrib_inst(b) for b in base.replies_of(pull_row, CMD_OUTSIDE_ATTRIB)]
    check((OWNED_INST_BASE + 1004) in attr, f"{label}: 20802 for owned 1004 missing: {attr}")
    check(23916 not in cmds, f"{label}: out-of-scope 23916 must not be emitted")

    # Persisted bag/roster/pool state.
    bag = {int(i): int(c) for i, c in w.read_progress(data_dir, acct).get("items", [])}
    check(bag.get(21100001, 0) == 0, f"{label}: cost not debited exactly 1: {bag}")
    roster = json.loads((data_dir / f"progress_{acct}_chars.json").read_text())
    check(roster.count(1004) == 1, f"{label}: roster 1004 wrong: {roster}")
    prog = w.read_prog(data_dir, acct)
    check((prog.get("wallet") or {}).get("7") == 3,
          f"{label}: wallet key 7 expected 3, got {prog.get('wallet')}")
    g1001 = (prog.get("gacha") or {}).get("1001") or {}
    check(g1001.get("total_draws") == 1, f"{label}: total_draws wrong: {g1001}")
    check(g1001.get("daily_draws") == 1, f"{label}: daily_draws wrong: {g1001}")
    check(g1001.get("first_single_done") is True, f"{label}: first_single_done wrong: {g1001}")
    check(g1001.get("first_mult_done") is False, f"{label}: first_mult_done wrong: {g1001}")
    check(g1001.get("sr_left") == 0 and g1001.get("ssr_left") == 0 and g1001.get("ssrup_left") == 0,
          f"{label}: pity counters should be untouched: {g1001}")
    return pull_row


def scenario_valid_deterministic(stage, rp, check, stamp, tasks):
    data = stage.data_dir
    acct = f"itesttutdet{stamp}"
    label = "deterministic"
    idx = seed_narrow(acct, data, tasks, [[21100001, 1]], [1002, 1006])
    try:
        rows = rp.run(acct, base.login(acct))
        check_clean_precondition(data, acct, idx, check, label)
        check(not any(c == CMD_PRECIOUS for r in rows for c, _ in r.get("decoded", [])),
              f"{label}: login emitted 10206 before pull")
        check(not any(c == CMD_NEWCOMER for r in rows for c, _ in r.get("decoded", [])),
              f"{label}: login emitted 10107 before pull")
        check(bag_counts(data, acct).get(21100001, 0) == 1,
              f"{label}: login changed bag before pull: {bag_counts(data, acct)}")

        rows = rp.run(acct, base.login(acct) + [
            (10720, fv(1, 1001) + fv(3, 1798120000000)),
            (10722, b""),
        ])
        assert_deterministic_pull(rows, data, acct, check, label)
        check(int(w.read_task_progress(data, acct).get("step_idx")) == idx,
              f"{label}: staged task cursor changed; staged test must not claim 11002 finish")

        # Recorded 10723 shape before/after: all five open after first single.
        ps_after = pool_states(rows)
        check(ps_after == ([(1001, 0), (1002, 0), (2001, 0), (3001, 0), (4001, 0)], None, 1),
              f"{label}: post-tutorial 10723 shape wrong: {ps_after}")

        # Reconnect must not replay rewards or change bag/roster/wallet/gacha/
        # task reward state. The pre-existing legacy reconciliation may flip
        # its one-time tutorial_gacha_reconciled marker on the first login
        # after the first single, but it must not re-grant 1004 or 21100003x3
        # because the account already owns 1004 and has the extra.
        bag_before = bag_counts(data, acct)
        roster_before = (data / f"progress_{acct}_chars.json").read_text()
        prog_before = w.read_prog(data, acct)
        prog_fields = ("wallet", "gacha", "task_finish_claimed")
        snap_before = {k: prog_before.get(k) for k in prog_fields}
        rows = rp.run(acct, base.login(acct))
        check(not any(c in (CMD_PRECIOUS, CMD_NEWCOMER, CMD_AWARD) for r in rows for c, _ in r.get("decoded", [])),
              f"{label}: reconnect replayed reward frames")
        check(bag_counts(data, acct) == bag_before, f"{label}: reconnect changed bag")
        check((data / f"progress_{acct}_chars.json").read_text() == roster_before,
              f"{label}: reconnect changed roster")
        prog_after = w.read_prog(data, acct)
        snap_after = {k: prog_after.get(k) for k in prog_fields}
        check(snap_after == snap_before, f"{label}: reconnect changed reward/gacha state: {snap_before} -> {snap_after}")
        check(prog_after.get("tutorial_gacha_reconciled") is True,
              f"{label}: legacy reconciliation marker not set on reconnect: {prog_after.get('tutorial_gacha_reconciled')}")
    finally:
        cleanup_pattern(data, acct)


def scenario_missing_reward_config(stage, rp, check, stamp, tasks):
    data = stage.data_dir
    acct = f"itesttutcfg{stamp}"
    label = "missing-reward-config"
    idx = seed_narrow(acct, data, tasks, [[21100001, 1]], [1002, 1006])
    try:
        rows = rp.run(acct, base.login(acct))
        check_clean_precondition(data, acct, idx, check, label)
        rows = rp.run(acct, base.login(acct) + [
            (10720, fv(1, 1001) + fv(3, 1798120000000)),
        ])
        assert_deterministic_pull(rows, data, acct, check, label)
    finally:
        cleanup_pattern(data, acct)


def scenario_missing_reward_table(stage, rp, check, stamp, tasks):
    data = stage.data_dir
    acct = f"itesttutmiss{stamp}"
    label = "missing-reward-table"
    idx = seed_narrow(acct, data, tasks, [[21100001, 1]], [1002, 1006])
    try:
        rows = rp.run(acct, base.login(acct))
        check_clean_precondition(data, acct, idx, check, label)
        before_files = {
            "bag": w.read_progress(data, acct),
            "roster": json.loads((data / f"progress_{acct}_chars.json").read_text()),
            "prog": w.read_prog(data, acct),
            "task": w.read_task_progress(data, acct),
        }
        rows = rp.run(acct, base.login(acct) + [
            (10720, fv(1, 1001) + fv(3, 1798120000000)),
        ])
        pull_rows = [r for r in rows if any(c == 10721 for c, _ in r.get("decoded", []))]
        check(bool(pull_rows), f"{label}: 10721 error reply missing")
        if pull_rows:
            replies = base.replies_of(pull_rows[-1], 10721)
            code = base.get_var(replies[0], 1) if replies else None
            check(code == 1, f"{label}: expected generic error code 1, got {code}")
            cmds = [c for c, _ in pull_rows[-1].get("decoded", [])]
            for bad in (CMD_PRECIOUS, CMD_NEWCOMER, CMD_AWARD, CMD_OUTSIDE_ATTRIB):
                check(bad not in cmds, f"{label}: failed preflight emitted frame {bad}: {cmds}")
        check(w.read_progress(data, acct) == before_files["bag"],
              f"{label}: failed preflight changed progress/bag")
        check(json.loads((data / f"progress_{acct}_chars.json").read_text()) == before_files["roster"],
              f"{label}: failed preflight changed roster")
        check(w.read_prog(data, acct) == before_files["prog"],
              f"{label}: failed preflight changed progression state")
        check(w.read_task_progress(data, acct) == before_files["task"],
              f"{label}: failed preflight changed task state")
    finally:
        cleanup_pattern(data, acct)


def scenario_preowned_fallthrough(stage, rp, check, stamp, tasks):
    """Already owns Lorin: tutorial path falls through to ordinary gacha only.

    Staged gacha_rules copy gives pool 1001 a single deterministic ordinary
    reward 770003 (non-character, no duplicate rules), so the wire result can
    be asserted without local-default randomness. The user-requested pull is
    debited by the ordinary engine; no tutorial extra/newcomer/10206 shape is
    emitted and no tutorial-only state is invented.
    """
    data = stage.data_dir
    acct = f"itesttutown{stamp}"
    label = "preowned-fallthrough"
    idx = seed_narrow(acct, data, tasks, [[21100001, 1]], [1002, 1006, 1004])
    try:
        rows = rp.run(acct, base.login(acct))
        check_clean_precondition(data, acct, idx, check, label, owned=True)
        check(not (w.read_prog(data, acct).get("gacha") or {}),
              f"{label}: login unexpectedly touched gacha state")
        rows = rp.run(acct, base.login(acct) + [
            (10720, fv(1, 1001) + fv(3, 1798120000000)),
        ])
        pull_rows = [r for r in rows if any(c == 10721 for c, _ in r.get("decoded", []))]
        check(bool(pull_rows), f"{label}: 10721 reply missing")
        if pull_rows:
            row = pull_rows[-1]
            replies = base.replies_of(row, 10721)
            code = base.get_var(replies[0], 1) if replies else None
            check(code in (None, 0), f"{label}: ordinary fallback pull failed: {code}")
            cost = base.get_bytes(replies[0], 2) if replies else []
            if cost:
                cf = parse_fields(cost[0])
                check((get_var_from(cf, 1), get_var_from(cf, 2)) == (21100001, 1),
                      f"{label}: ordinary cost wrong: {parse_fields(cost[0])}")
            cmds = [c for c, _ in row.get("decoded", [])]
            check(CMD_NEWCOMER not in cmds,
                  f"{label}: pre-owned fallthrough emitted 10107: {cmds}")
            check(CMD_OUTSIDE_ATTRIB not in cmds,
                  f"{label}: pre-owned fallthrough emitted 20802: {cmds}")
            for b in base.replies_of(row, CMD_PRECIOUS):
                _, entries = parse_precious(b)
                check(all(e["item_id"] != 11041004 and (21100003, 3) not in e["extra"]
                          for e in entries),
                      f"{label}: pre-owned fallthrough claimed tutorial 10206: {entries}")
        bag = bag_counts(data, acct)
        check(bag.get(21100001, 0) == 0, f"{label}: ordinary pull did not debit 1 ticket: {bag}")
        check(bag.get(770003, 0) == 1, f"{label}: ordinary reward 770003 missing: {bag}")
        roster = json.loads((data / f"progress_{acct}_chars.json").read_text())
        check(roster.count(1004) == 1, f"{label}: roster 1004 changed: {roster}")
        prog = w.read_prog(data, acct)
        check((prog.get("wallet") or {}).get("7", 0) == 0,
              f"{label}: tutorial extra unexpectedly credited: {prog.get('wallet')}")
        g1001 = (prog.get("gacha") or {}).get("1001") or {}
        check(g1001.get("total_draws") == 1 and g1001.get("first_single_done") is True,
              f"{label}: ordinary pool progression missing: {g1001}")
        check(int(w.read_task_progress(data, acct).get("step_idx")) == idx,
              f"{label}: staged task cursor changed")
    finally:
        cleanup_pattern(data, acct)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--server-exe", default=os.environ.get(
        "TINSLEY_SERVER_EXE", str(ROOT / "target" / "release" / "tinsley-server.exe")))
    ap.add_argument("--tools-exe", default=os.environ.get(
        "TINSLEY_TOOLS_EXE", str(ROOT / "target" / "release" / "tinsley-tools.exe")))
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
    if not (source_data / "tasks.json").is_file():
        raise SystemExit(f"source data missing tasks.json: {source_data}")
    tasks = json.loads((source_data / "tasks.json").read_text())
    stamp = str(int(time.time()))[-6:]
    failures = []
    work = Path(tempfile.mkdtemp(prefix="tinsley-tutorial-"))
    print(f"staged scope: seeded task 11002 at step 11002059; workdir={work}")

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    scenarios = [
        ("valid", None),
        ("missing_reward_config", "missing_reward_config"),
        ("missing_reward_table", "missing_reward_table"),
        ("preowned_fallthrough", "preowned_config"),
    ]
    for name, mutation in scenarios:
        stage = sw.IsolatedStage(work, name, source_data)
        try:
            stage.prepare()
            data = stage.data_dir
            if mutation in ("missing_reward_config", "preowned_config"):
                p = data / "gacha_rules.json"
                doc = json.loads(p.read_text())
                for pool in doc.get("pools", []):
                    if int(pool.get("id", 0)) != 1001:
                        continue
                    if mutation == "missing_reward_config":
                        pool["rewards"] = [r for r in pool.get("rewards", [])
                                           if int(r.get("item", 0)) != 11041004]
                    else:
                        pool["rewards"] = [{"item": 770003, "weight": 1, "tier": "r"}]
                    pool["duplicate"] = {"character": {}, "motive": {}}
                p.write_text(json.dumps(doc, separators=(",", ":")))
                print(f"scenario {name}: staged gacha_rules mutation ({mutation})")
            elif mutation == "missing_reward_table":
                p = data / "progression.json"
                doc = json.loads(p.read_text())
                doc.get("items", {}).pop("11041004", None)
                p.write_text(json.dumps(doc, separators=(",", ":")))
                print(f"scenario {name}: staged progression.json mutation (missing item 11041004)")
            gate, http = sw.select_ports()
            stage.start(server_exe, gate, http)
            print(f"scenario {name}: loopback {gate}/{http} data={data}")
            rp = w.Replay(gate, tools_exe, data)
            if name == "valid":
                scenario_valid_deterministic(stage, rp, check, stamp, tasks)
            elif name == "missing_reward_config":
                scenario_missing_reward_config(stage, rp, check, stamp, tasks)
            elif name == "missing_reward_table":
                scenario_missing_reward_table(stage, rp, check, stamp, tasks)
            else:
                scenario_preowned_fallthrough(stage, rp, check, stamp, tasks)
        except Exception as e:
            failures.append(f"{name}: raised {e!r}")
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
    print("PASS: tutorial recruitment focused loopback (staged precondition; deterministic reward/frames/state, "
          "missing reward-config independence, missing reward-table fail-closed no-debit, pre-owned fallthrough, reconnect idempotence)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

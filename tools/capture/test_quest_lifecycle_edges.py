#!/usr/bin/env python3
"""Dedicated lifecycle-edge regressions for bounded quest progression and duplicate rewards.

Runs real protocol sessions against the already-running private server on
loopback port 41000 (default) with unique disposable accounts. Never restarts
the server, never touches user accounts, and never edits shared data tables.
Fixtures use the same isolated progress/prog seeding helpers as
test_server_waits.py and test_integrated_gameplay.py.

Coverage:
  * negative lifecycle: unsatisfied type20 (60001 -> 9034) and type3 ownership
    (31001 needs bag item 21206013) waits reject client reports with 1202,
    do not advance/finish, and stay unchanged across replay + reconnect.
  * dependency resolution: once side 9034 is driven through its authored
    actions, main 60001 receives FINISH, persists, and replays emit no further
    FINISH or reward duplication.
  * duplicate rewards: task finalization drop (11020), crash journal delta
    recovery, server_target_type 1 action reward (1100200100), scripted
    character newcomer step (11002 final step -> 1004 once), and side-task
    finalization reward (31001 -> 99961) grant only once across replay and
    reconnect.
  * bounded fixed-point sweep: authored self-wait 80401 plus pending 60001
    alongside satisfied 99988 still terminates, finishes only 99988, and
    leaves cyclic/pending tasks active on repeat reconnect.
  * monotonic step bounds: repeated action reports advance at most one step,
    cannot jump ahead past an unsatisfied wait, and never rewind persisted state.
"""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_integrated_gameplay as base  # noqa: E402
import test_server_waits as w  # noqa: E402

fv = base.fv
FAILURES = []
PAYLOAD_REWARD_CMDS = (10212, 10217, 10404)


class TimedReplay(w.Replay):
    """Replay harness with a hard subprocess timeout so a cycle hang fails."""

    def __init__(self, port, tools_exe, data_dir, timeout=20):
        super().__init__(port, tools_exe, data_dir)
        self.timeout = timeout

    def run(self, account, reqs):
        req_path = self.data_dir / f"itestwait_{account}.jsonl"
        out_path = self.data_dir / f"itestwait_{account}_out.jsonl"
        with open(req_path, "w") as f:
            for cmd, body in reqs:
                f.write(json.dumps({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()}) + "\n")
        try:
            proc = subprocess.run(
                [
                    str(self.exe), "replay", "--capture", str(req_path),
                    "--out", str(out_path), "--account", account,
                    "--host", "127.0.0.1", "--port", str(self.port), "--wait-ms", "80",
                ],
                cwd=str(ROOT), capture_output=True, text=True, timeout=self.timeout,
            )
        except subprocess.TimeoutExpired:
            raise AssertionError(f"replay for {account} exceeded {self.timeout}s (bounded lifecycle violation)")
        if proc.returncode != 0:
            print(proc.stdout)
            print(proc.stderr, file=sys.stderr)
            raise SystemExit(f"replay failed for {account}")
        rows = [json.loads(line) for line in open(out_path)]
        for r in rows:
            r["decoded"] = [(x["cmd"], bytes.fromhex(x["body"])) for x in r["replies"]]
        return rows


def check(cond, msg):
    if not cond:
        FAILURES.append(msg)


def step_idx(data, acct, tid):
    t = w.read_task_progress(data, acct)
    return t.get("step_idx") if t.get("task_id") == tid else None


def finished_ids(task_doc):
    out = []
    for x in task_doc.get("finished") or []:
        if isinstance(x, list) and x:
            out.append(int(x[0]))
        elif isinstance(x, int):
            out.append(x)
    return out


def bag(data, acct):
    return {int(i): int(c) for i, c in w.read_progress(data, acct).get("items", [])}


def chars(data, acct):
    p = data / f"progress_{acct}_chars.json"
    if not p.exists():
        return []
    try:
        return sorted(int(x) for x in json.loads(p.read_text()))
    except Exception:
        return []


def reply_results(row, cmd, action=None):
    out = []
    for b in base.replies_of(row, cmd):
        if action is not None and base.get_var(b, 2) != action:
            continue
        out.append(base.get_var(b, 1))
    return out


def finish_updates(rows, tid):
    return [(t, s, u) for t, s, u in w.task_updates_in(rows, tid) if u == 2]


def reward_frames(rows):
    return [c for r in rows for c, _b in r.get("decoded", []) if c in PAYLOAD_REWARD_CMDS]


def newcomer_chars(rows):
    out = []
    for r in rows:
        for c, b in r.get("decoded", []):
            if c != 10107:
                continue
            inner = next((x for f, wv, x in base.parse_fields(b) if f == 1 and wv == 2), b"")
            cid = next((v for f, wv, v in base.parse_fields(inner) if f == 2 and wv == 0), None)
            if cid is not None:
                out.append(int(cid))
    return out


def entry(acct, tid, task_type, step_idx_=0, progress=None, finished=None, subquest=False):
    return {
        "task_id": tid,
        "task_type": task_type,
        "step_idx": step_idx_,
        "progress": progress or [],
        "finished": finished or [],
        "subquest": subquest,
    }


def test_negative_type20(rp, data, doc, acct):
    tid = 60001
    wait_idx = doc["tasks"]["60001"]["steps"].index("6000103")
    w.seed_progress(data, acct, tid, 0, finished=[])
    w.seed_prog(data, acct, side_tasks={}, completed_tasks=[], team_level=15)

    # Login alone must not advance or finish the waiting task.
    rows = rp.run(acct, base.login(acct))
    check(not w.task_updates_in(rows, tid), f"type20 negative: login emitted updates for {tid}")
    check(step_idx(data, acct, tid) == 0, "type20 negative: login changed seeded step")

    a1 = fv(1, 600010101) + fv(2, 1) + fv(3, 1)
    a2 = fv(1, 600010201) + fv(2, 1) + fv(3, 1)
    aw = fv(1, 600010301) + fv(2, 1) + fv(3, 1)

    # Duplicate reports of step-0 action advance at most once (monotonic).
    rows = rp.run(acct, base.login(acct) + [(10303, a1)] * 4)
    check(step_idx(data, acct, tid) == 1, f"type20: repeated a1 expected step 1, got {step_idx(data, acct, tid)}")
    upd = w.task_updates_in(rows, tid)
    check(sum(1 for _t, _s, u in upd if u != 3) == 1,
          f"type20: repeated a1 double-advanced: {upd}")

    # Second client action reaches the type20 wait step; duplicate reports don't over-advance.
    rows = rp.run(acct, base.login(acct) + [(10303, a2)] * 3)
    check(step_idx(data, acct, tid) == wait_idx,
          f"type20: expected wait step {wait_idx}, got {step_idx(data, acct, tid)}")
    upd = w.task_updates_in(rows, tid)
    check(sum(1 for _t, _s, u in upd if u != 3) == 1,
          f"type20: repeated a2 double-advanced: {upd}")

    # Unsatisfied wait report must be rejected 1202 every time and never finish.
    L = len(base.login(acct))
    rows = rp.run(acct, base.login(acct) + [(10303, aw)] * 3)
    for j in range(3):
        res = reply_results(rows[L + j], 10304, 600010301)
        check(bool(res) and all(x == 1202 for x in res),
              f"type20 negative: wait report {j} not 1202: {res}")
    check(not w.task_updates_in(rows, tid),
          f"type20 negative: wait report emitted updates: {w.task_updates_in(rows, tid)}")
    task_doc = w.read_task_progress(data, acct)
    prg = w.read_prog(data, acct)
    check(task_doc.get("step_idx") == wait_idx,
          f"type20 negative: persisted step changed: {task_doc.get('step_idx')}")
    check(tid not in finished_ids(task_doc), f"type20 negative: {tid} finished without dependency")
    check(tid not in (prg.get("task_finish_claimed") or []),
          f"type20 negative: {tid} recorded claimed without dependency")
    check(9034 not in (prg.get("completed_tasks") or []),
          f"type20 negative: dependency 9034 unexpectedly completed: {prg.get('completed_tasks')}")
    snapshot = dict(task_doc)

    # Replay completed actions plus the blocked wait: no mutation, no finish.
    rows = rp.run(acct, base.login(acct) + [(10303, a1), (10303, a2), (10303, aw)])
    check(not finish_updates(rows, tid), "type20 negative: replay emitted FINISH")
    check(w.read_task_progress(data, acct) == snapshot,
          f"type20 negative: replay mutated task: before={snapshot} after={w.read_task_progress(data, acct)}")

    # Reconnect: no FINISH, no task updates, persisted state unchanged.
    rows = rp.run(acct, base.login(acct))
    check(not finish_updates(rows, tid), "type20 negative: reconnect emitted FINISH")
    check(not w.task_updates_in(rows, tid), "type20 negative: reconnect emitted task updates")
    check(w.read_task_progress(data, acct) == snapshot,
          "type20 negative: reconnect changed persisted task")

    # Resolve dependency legitimately through authored side actions.
    w.edit_prog(data, acct, side_tasks={"9034": entry(acct, 9034, 2)})
    side_reqs = [(10303, fv(1, a) + fv(2, 2) + fv(3, 1))
                 for a in (90340000, 90340100, 90340200, 90340300, 90340400)]
    rows = rp.run(acct, base.login(acct) + side_reqs)
    ups = [u for r in rows for u in base.task_updates(r)]
    check(any(t == 9034 and u == 2 for t, _s, u in ups), "type20 resolve: no FINISH for side 9034")
    check(any(t == tid and u == 2 for t, _s, u in ups), "type20 resolve: no FINISH for main 60001")
    main_fins = finish_updates(rows, tid)
    side_fins = finish_updates(rows, 9034)
    check(len(main_fins) == 1,
          f"type20 resolve: expected exactly one FINISH for main {tid}, got {main_fins}")
    check(len(side_fins) == 1,
          f"type20 resolve: expected exactly one FINISH for side 9034, got {side_fins}")
    prg = w.read_prog(data, acct)
    task_doc = w.read_task_progress(data, acct)
    check(tid in finished_ids(task_doc), f"type20 resolve: {tid} not persisted finished: {task_doc}")
    check(finished_ids(task_doc).count(tid) == 1,
          f"type20 resolve: {tid} persisted finished count wrong: {task_doc.get('finished')}")
    check((prg.get("completed_tasks") or []).count(9034) == 1,
          f"type20 resolve: completed_tasks 9034 wrong: {prg.get('completed_tasks')}")
    ledger = prg.get("task_finish_claimed") or []
    check(ledger.count(9034) == 1 and ledger.count(tid) == 1,
          f"type20 resolve: finish ledger wrong: {ledger}")
    bag_snap = bag(data, acct)

    # Replay after resolution: no duplicate FINISH frames, ledger, or rewards.
    rows = rp.run(acct, base.login(acct) + side_reqs + [(10303, aw)])
    check(not finish_updates(rows, tid) and not finish_updates(rows, 9034),
          f"type20 replay: duplicate FINISH after resolution: {finish_updates(rows, tid)} {finish_updates(rows, 9034)}")
    prg2 = w.read_prog(data, acct)
    ledger2 = prg2.get("task_finish_claimed") or []
    check(ledger2.count(9034) == 1 and ledger2.count(tid) == 1,
          f"type20 replay: ledger duplicated: {ledger2}")
    check(bag(data, acct) == bag_snap, "type20 replay: reward bag changed")
    check(not reward_frames(rows), f"type20 replay: reward frames emitted: {reward_frames(rows)}")


def test_negative_type3_ownership(rp, data, doc, acct):
    tid = 31001
    idx = doc["tasks"]["31001"]["steps"].index("31001028")
    w.seed_progress(data, acct, tid, idx, finished=[])
    w.seed_prog(data, acct, team_level=15)

    rows = rp.run(acct, base.login(acct))
    check(not w.task_updates_in(rows, tid), "type3 negative: login emitted updates")
    check(step_idx(data, acct, tid) == idx, "type3 negative: login changed step")

    # Jumping directly to a later step action must be rejected and not advance.
    jump = fv(1, 3100102900) + fv(2, 1) + fv(3, 1)
    L = len(base.login(acct))
    rows = rp.run(acct, base.login(acct) + [(10303, jump)])
    res = reply_results(rows[L], 10304, 3100102900)
    check(bool(res) and all(x == 1202 for x in res), f"type3 jump: next step not 1202: {res}")
    check(not w.task_updates_in(rows, tid), "type3 jump: emitted updates")
    check(step_idx(data, acct, tid) == idx, "type3 jump: advanced step")

    # Missing ownership item 21206013: repeated report is 1202 and state is unchanged.
    act = fv(1, 3100102800) + fv(2, 1) + fv(3, 1)
    L = len(base.login(acct))
    rows = rp.run(acct, base.login(acct) + [(10303, act)] * 3)
    for j in range(3):
        res = reply_results(rows[L + j], 10304, 3100102800)
        check(bool(res) and all(x == 1202 for x in res),
              f"type3 negative: report {j} not 1202: {res}")
    task_doc = w.read_task_progress(data, acct)
    check(task_doc.get("step_idx") == idx, f"type3 negative: step changed: {task_doc.get('step_idx')}")
    check(tid not in finished_ids(task_doc), "type3 negative: task finished without item")
    check(not w.task_updates_in(rows, tid), "type3 negative: emitted updates")

    # Reconnect preserves the blocked state.
    snapshot = dict(task_doc)
    rows = rp.run(acct, base.login(acct))
    check(w.read_task_progress(data, acct) == snapshot, "type3 negative: reconnect changed task")
    check(not finish_updates(rows, tid), "type3 negative: reconnect emitted FINISH")

    # Satisfy ownership via the authored bag item; wait advances once.
    w.edit_progress(data, acct, items=[[21206013, 1]])
    rows = rp.run(acct, base.login(acct))
    upd = w.task_updates_in(rows, tid)
    check(any(u == 0 for _t, _s, u in upd), f"type3 positive: no step advance update: {upd}")
    check(step_idx(data, acct, tid) == idx + 1,
          f"type3 positive: expected step {idx + 1}, got {step_idx(data, acct, tid)}")
    check(bool(w.action_echoes(rows, 3100102800)), "type3 positive: missing 10304 echo")

    # Reconnect and duplicate report after satisfaction stay idempotent.
    snapshot = dict(w.read_task_progress(data, acct))
    rows = rp.run(acct, base.login(acct) + [(10303, act)])
    check(not w.task_updates_in(rows, tid), "type3 positive: duplicate report emitted updates")
    check(w.read_task_progress(data, acct) == snapshot, "type3 positive: duplicate report changed task")


def test_duplicate_finalization_rewards(rp, data, doc, acct, alloc):
    tid = 11020
    idx = doc["tasks"]["11020"]["steps"].index("11020054")
    w.seed_progress(data, acct, tid, idx,
                    finished=[[10001, 1], [11001, 1], [11002, 1], [11003, 1]])
    w.seed_prog(data, acct, team_level=15)

    rows = rp.run(acct, base.login(acct) + [(20012, fv(1, 360))])
    check(any(u == 2 for _t, _s, u in w.task_updates_in(rows, tid)),
          "finalize: 11020 FINISH not observed")
    task_doc = w.read_task_progress(data, acct)
    check(tid in finished_ids(task_doc), "finalize: 11020 not persisted finished")
    prg = w.read_prog(data, acct)
    check((prg.get("task_finish_claimed") or []).count(tid) == 1,
          f"finalize: ledger wrong: {prg.get('task_finish_claimed')}")
    b1 = bag(data, acct)
    check(b1.get(11201003) == 5 and b1.get(12240001) == 5,
          f"finalize: reward drop wrong: {b1}")
    check(not (data / f"txn_{acct}_finalize.json").exists(),
          "finalize: journal was not cleared")
    sides1 = sorted((prg.get("side_tasks") or {}).keys())
    check(all(str(x) in sides1 for x in (11024, 11025)),
          f"finalize: successors 11024/11025 not started: {sides1}")
    check(bool(reward_frames(rows)), "finalize: no reward frames on first completion")

    # Duplicate completion request and repeat occurrences must not duplicate rewards/ledger.
    rows = rp.run(acct, base.login(acct) + [(20012, fv(1, 360))])
    check(not w.task_updates_in(rows, tid), f"finalize duplicate: emitted updates: {w.task_updates_in(rows, tid)}")
    check(not reward_frames(rows), f"finalize duplicate: reward frames emitted: {reward_frames(rows)}")
    check(bag(data, acct) == b1, f"finalize duplicate: bag changed: {bag(data, acct)}")
    prg2 = w.read_prog(data, acct)
    check((prg2.get("task_finish_claimed") or []).count(tid) == 1,
          f"finalize duplicate: ledger duplicated: {prg2.get('task_finish_claimed')}")
    check(not (data / f"txn_{acct}_finalize.json").exists(), "finalize duplicate: journal appeared")

    # Reconnect alone: no duplicate FINISH or rewards.
    rows = rp.run(acct, base.login(acct))
    check(not finish_updates(rows, tid), "finalize reconnect: duplicate FINISH")
    check(not reward_frames(rows), f"finalize reconnect: reward frames emitted: {reward_frames(rows)}")
    check(bag(data, acct) == b1, "finalize reconnect: bag changed")

    # Interrupted journal recovery grants only missing deltas once.
    acct2 = alloc("jrec", data)
    try:
        w.seed_progress(data, acct2, tid, 0, items=[[11201003, 3]], finished=[])
        w.seed_prog(data, acct2, team_level=15)
        journal = {"version": 1, "entries": [{
            "task_id": tid, "reward_drop": 600011,
            "drops": [
                {"item_id": 11201003, "count": 5, "before": 0},
                {"item_id": 12240001, "count": 5, "before": 0},
            ],
            "successors": [11023, 11024, 11025],
        }]}
        (data / f"txn_{acct2}_finalize.json").write_text(json.dumps(journal))
        rows = rp.run(acct2, base.login(acct2))
        b2 = bag(data, acct2)
        check(b2.get(11201003) == 5 and b2.get(12240001) == 5,
              f"journal recovery: wrong delta bag: {b2}")
        check(not (data / f"txn_{acct2}_finalize.json").exists(),
              "journal recovery: journal not cleared")
        pj = w.read_prog(data, acct2)
        check((pj.get("task_finish_claimed") or []).count(tid) == 1,
              f"journal recovery: ledger wrong: {pj.get('task_finish_claimed')}")
        sides2 = (pj.get("side_tasks") or {})
        check(all(str(x) in sides2 for x in (11023, 11024, 11025)),
              f"journal recovery: successors missing: {list(sides2.keys())}")
        # Replaying recovery must not grant a full duplicate.
        rows = rp.run(acct2, base.login(acct2))
        check(bag(data, acct2) == b2, f"journal recovery replay: bag changed: {bag(data, acct2)}")
        check(not reward_frames(rows), f"journal recovery replay: reward frames: {reward_frames(rows)}")
        check((w.read_prog(data, acct2).get("task_finish_claimed") or []).count(tid) == 1,
              "journal recovery replay: ledger duplicated")
    finally:
        w.cleanup_account(data, acct2)


def test_duplicate_action_rewards_and_newcomer(rp, data, doc, acct, acct2):
    # --- server_target_type 1 action reward (1100200100) ---
    w.seed_progress(data, acct, 11002, 0, finished=[])
    w.seed_prog(data, acct, team_level=15)
    rp.run(acct, base.login(acct))
    b0 = bag(data, acct)
    act = fv(1, 1100200100) + fv(2, 1) + fv(3, 1)
    L = len(base.login(acct))
    rows = rp.run(acct, base.login(acct) + [(10303, act)])
    b1 = bag(data, acct)
    delta = {k: b1.get(k, 0) - b0.get(k, 0) for k in set(b1) | set(b0) if b1.get(k, 0) != b0.get(k, 0)}
    check(delta == {11201003: 1, 11401001: 3}, f"action reward: wrong delta: {delta}")
    check(step_idx(data, acct, 11002) == 1,
          f"action reward: expected step 1, got {step_idx(data, acct, 11002)}")
    claimed = w.read_prog(data, acct).get("task_rewards_claimed") or []
    check(claimed.count("1100200100") == 1, f"action reward: ledger wrong: {claimed}")
    check(10217 in reward_frames(rows), f"action reward: 10217 missing: {reward_frames(rows)}")

    # Replay the same completed action and reconnect: no second grant/ledger.
    rows = rp.run(acct, base.login(acct) + [(10303, act)] * 3)
    check(bag(data, acct) == b1, f"action reward replay: bag changed: {bag(data, acct)}")
    check((w.read_prog(data, acct).get("task_rewards_claimed") or []).count("1100200100") == 1,
          "action reward replay: ledger duplicated")
    check(not w.task_updates_in(rows, 11002), f"action reward replay: task updates: {w.task_updates_in(rows, 11002)}")
    check(not reward_frames(rows), f"action reward replay: reward frames: {reward_frames(rows)}")
    rows = rp.run(acct, base.login(acct))
    check(bag(data, acct) == b1, "action reward reconnect: bag changed")
    check(not reward_frames(rows), f"action reward reconnect: reward frames: {reward_frames(rows)}")

    # --- step-entry scripted character newcomer (11002 final step -> 1004) ---
    idx = doc["tasks"]["11002"]["steps"].index("11002061")
    w.seed_progress(data, acct2, 11002, idx, finished=[])
    w.seed_prog(data, acct2, team_level=15)
    rows = rp.run(acct2, base.login(acct2))
    check(newcomer_chars(rows) == [1004],
          f"scripted newcomer: expected [1004], got {newcomer_chars(rows)}")
    check(len(finish_updates(rows, 11002)) == 1,
          f"scripted newcomer: FINISH updates: {finish_updates(rows, 11002)}")
    task_doc = w.read_task_progress(data, acct2)
    check(11002 in finished_ids(task_doc), f"scripted newcomer: not finished: {task_doc}")
    claimed2 = w.read_prog(data, acct2).get("task_finish_claimed") or []
    check(claimed2.count(11002) == 1, f"scripted newcomer: ledger wrong: {claimed2}")
    b2 = bag(data, acct2)
    check(b2.get(11201003) == 5 and b2.get(12240001) == 5 and b2.get(11401001) == 3,
          f"scripted newcomer: reward items wrong: {b2}")
    chars_before = chars(data, acct2)
    check(chars_before == [1002, 1004], f"scripted newcomer: roster wrong: {chars_before}")
    check(not (data / f"txn_{acct2}_finalize.json").exists(),
          "scripted newcomer: journal not cleared")

    # Replay the completed final-step actions plus reconnect: no second newcomer/reward.
    replay = [(10303, fv(1, 1100206100) + fv(2, 1) + fv(3, 1)),
              (10303, fv(1, 1100206101) + fv(2, 1) + fv(3, 1))]
    rows = rp.run(acct2, base.login(acct2) + replay)
    check(not newcomer_chars(rows), f"scripted newcomer replay: duplicate newcomer: {newcomer_chars(rows)}")
    check(not w.task_updates_in(rows, 11002), "scripted newcomer replay: task updates emitted")
    check(not reward_frames(rows), f"scripted newcomer replay: reward frames: {reward_frames(rows)}")
    check(chars(data, acct2) == chars_before, "scripted newcomer replay: roster changed")
    check(bag(data, acct2) == b2, "scripted newcomer replay: bag changed")
    check((w.read_prog(data, acct2).get("task_finish_claimed") or []).count(11002) == 1,
          "scripted newcomer replay: ledger duplicated")
    rows = rp.run(acct2, base.login(acct2))
    check(not newcomer_chars(rows), "scripted newcomer reconnect: duplicate newcomer")
    check(bag(data, acct2) == b2, "scripted newcomer reconnect: bag changed")


def test_duplicate_side_finalization_reward(rp, data, doc, acct):
    tid = 31001
    step = doc["tasks"]["31001"]["steps"].index("31001042")
    w.seed_progress(data, acct, 60001, 0, finished=[])
    w.seed_prog(data, acct, side_tasks={str(tid): entry(acct, tid, 1, step)},
                completed_tasks=[], team_level=15)
    act = fv(1, 3100104200) + fv(2, 1) + fv(3, 1)
    rows = rp.run(acct, base.login(acct) + [(10303, act)])
    check(any(u == 2 for _t, _s, u in w.task_updates_in(rows, tid)),
          f"side reward: no FINISH for {tid}")
    prg = w.read_prog(data, acct)
    check((prg.get("completed_tasks") or []).count(tid) == 1,
          f"side reward: completed_tasks wrong: {prg.get('completed_tasks')}")
    check(str(tid) not in (prg.get("side_tasks") or {}),
          f"side reward: side task still active: {list((prg.get('side_tasks') or {}).keys())}")
    check((prg.get("task_finish_claimed") or []).count(tid) == 1,
          f"side reward: ledger wrong: {prg.get('task_finish_claimed')}")
    b1 = bag(data, acct)
    check(b1.get(11201002) == 3 and b1.get(12230001) == 3,
          f"side reward: drop items wrong: {b1}")
    check("99961" in (prg.get("side_tasks") or {}),
          f"side reward: successor 99961 not started: {list((prg.get('side_tasks') or {}).keys())}")
    check(not (data / f"txn_{acct}_finalize.json").exists(),
          "side reward: journal not cleared")
    check(bool(reward_frames(rows)), "side reward: no reward frames on first finish")

    # Duplicate reports and reconnect must not duplicate reward or ledger.
    L = len(base.login(acct))
    rows = rp.run(acct, base.login(acct) + [(10303, act)] * 3)
    for j in range(3):
        res = reply_results(rows[L + j], 10304, 3100104200)
        check(bool(res) and all(x in (1202, 1203) for x in res),
              f"side reward replay: reply {j} unexpected: {res}")
    check(not w.task_updates_in(rows, tid), f"side reward replay: updates: {w.task_updates_in(rows, tid)}")
    check(not reward_frames(rows), f"side reward replay: reward frames: {reward_frames(rows)}")
    check(bag(data, acct) == b1, f"side reward replay: bag changed: {bag(data, acct)}")
    prg2 = w.read_prog(data, acct)
    check((prg2.get("completed_tasks") or []).count(tid) == 1, "side reward replay: completed duplicated")
    check((prg2.get("task_finish_claimed") or []).count(tid) == 1, "side reward replay: ledger duplicated")
    rows = rp.run(acct, base.login(acct))
    check(bag(data, acct) == b1, "side reward reconnect: bag changed")
    check(not reward_frames(rows), f"side reward reconnect: reward frames: {reward_frames(rows)}")


def test_bounded_cycle_sweep(rp, data, acct):
    # Authored self-wait 80401 step 80401009 action 8040100907 type20 -> 80401,
    # plus pending 60001 type20 -> 9034, plus satisfiable 99988 team_level wait.
    w.seed_progress(data, acct, 60001, 0, finished=[])
    prog80401 = [[8040100900 + i, 1] for i in range(7)]
    sides = {
        "80401": entry(acct, 80401, 1, 8, progress=prog80401),
        "60001": entry(acct, 60001, 1, 2),
        "99988": entry(acct, 99988, 1, 1),
    }
    w.seed_prog(data, acct, side_tasks=sides, completed_tasks=[], team_level=16)

    t0 = time.monotonic()
    rows = rp.run(acct, base.login(acct))
    elapsed = time.monotonic() - t0
    check(elapsed < 10.0, f"cycle sweep: login took {elapsed:.2f}s (expected bounded)")
    check(len(finish_updates(rows, 99988)) == 1,
          f"cycle sweep: satisfiable side 99988 finish count: {finish_updates(rows, 99988)}")
    check(not w.task_updates_in(rows, 80401), "cycle sweep: cyclic 80401 emitted updates")
    check(not w.task_updates_in(rows, 60001), "cycle sweep: pending side 60001 emitted updates")
    prg = w.read_prog(data, acct)
    check((prg.get("completed_tasks") or []).count(99988) == 1,
          f"cycle sweep: completed_tasks wrong: {prg.get('completed_tasks')}")
    check(80401 not in (prg.get("completed_tasks") or []) and 60001 not in (prg.get("completed_tasks") or []),
          f"cycle sweep: cyclic/pending task completed: {prg.get('completed_tasks')}")
    sides_after = prg.get("side_tasks") or {}
    check("80401" in sides_after and "60001" in sides_after,
          f"cycle sweep: cycle/pending side tasks disappeared: {list(sides_after.keys())}")
    check("99988" not in sides_after,
          f"cycle sweep: 99988 still active after finish: {list(sides_after.keys())}")
    check((prg.get("task_finish_claimed") or []).count(99988) == 1,
          f"cycle sweep: ledger wrong: {prg.get('task_finish_claimed')}")

    # Repeated sweeps must terminate and stay stable (no drain/progress on cycle).
    for run_no in range(2):
        t0 = time.monotonic()
        rows = rp.run(acct, base.login(acct))
        elapsed = time.monotonic() - t0
        check(elapsed < 10.0, f"cycle sweep repeat {run_no}: took {elapsed:.2f}s")
        check(not w.task_updates_in(rows, 80401), f"cycle sweep repeat {run_no}: 80401 updates")
        check(not w.task_updates_in(rows, 60001), f"cycle sweep repeat {run_no}: 60001 updates")
        check(not finish_updates(rows, 99988), f"cycle sweep repeat {run_no}: duplicate FINISH 99988")
        p = w.read_prog(data, acct)
        check((p.get("completed_tasks") or []).count(99988) == 1,
              f"cycle sweep repeat {run_no}: completed duplicated: {p.get('completed_tasks')}")
        sa = p.get("side_tasks") or {}
        check("80401" in sa and "60001" in sa and "99988" not in sa,
              f"cycle sweep repeat {run_no}: side set changed: {list(sa.keys())}")
        check((p.get("task_finish_claimed") or []).count(99988) == 1,
              f"cycle sweep repeat {run_no}: ledger duplicated")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41000,
                    help="gateway port of the running private server (default 41000 loopback)")
    ap.add_argument("--data-dir", default=str(ROOT / "data"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target/release/tinsley-tools.exe"))
    ap.add_argument("--timeout", type=int, default=20, help="per-replay timeout seconds")
    args = ap.parse_args()
    data = Path(args.data_dir)
    tools_exe = Path(args.tools_exe)
    if not (data / "tasks.json").exists():
        raise SystemExit(f"data dir missing tasks.json: {data}")
    if not tools_exe.exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {tools_exe}")
    doc = json.loads((data / "tasks.json").read_text())
    rp = TimedReplay(args.port, tools_exe, data, timeout=args.timeout)

    stamp = f"{str(int(time.time()))[-4:]}{os.getpid() % 1000}"
    seq = [0]
    accounts = []

    def alloc(tag, data_dir):
        seq[0] += 1
        acct = f"qedge{stamp}{seq[0]}{tag}"
        w.cleanup_account(data_dir, acct)
        accounts.append(acct)
        return acct

    try:
        acct = alloc("t20", data)
        test_negative_type20(rp, data, doc, acct)
        w.cleanup_account(data, acct)

        acct = alloc("t3", data)
        test_negative_type3_ownership(rp, data, doc, acct)
        w.cleanup_account(data, acct)

        acct = alloc("fin", data)
        test_duplicate_finalization_rewards(rp, data, doc, acct, alloc)
        w.cleanup_account(data, acct)

        acct = alloc("act", data)
        acct2 = alloc("new", data)
        test_duplicate_action_rewards_and_newcomer(rp, data, doc, acct, acct2)
        w.cleanup_account(data, acct)
        w.cleanup_account(data, acct2)

        acct = alloc("side", data)
        test_duplicate_side_finalization_reward(rp, data, doc, acct)
        w.cleanup_account(data, acct)

        acct = alloc("cyc", data)
        test_bounded_cycle_sweep(rp, data, acct)
        w.cleanup_account(data, acct)
    finally:
        for a in accounts:
            w.cleanup_account(data, a)

    if FAILURES:
        print("FAILURES:")
        for f in FAILURES:
            print(" -", f)
        return 1
    print("PASS: bounded quest lifecycle edges: unsatisfied type20/type3 barriers + replay/persistence, "
          "dependency resolution, duplicate finalize/journal/action/newcomer/side rewards, "
          "fixed-point cycle termination, monotonic step bounds")
    return 0


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Focused regression proving the type2 item hand-in fixture retirement.

Authored task 31015 (32 steps, 33 actions) has exactly one server-authoritative
item hand-in: step 3101520, action 310152000, server_target_type 2,
cost `21400001#1|21400002#1|21400003#1|21400004#1`. The quest-progression
framework's legacy seed() satisfies it by fabricating those four bag items
(`pre_seeded_inventory_type2_3`). This test proves the hand-in can instead be
driven without a seeded bag:

  * the four earlier type1 reward actions (310150600, 310151000, 310151400,
    310151700) each grant exactly their authored item through the real server
    reward pipeline (10304 ack + 10212 reason-10 bag frame + 10217 source-10
    award frame);
  * the type2 10303 report spends all four items atomically (10212 reason-31
    zero counts), emits the 10302 step advance to 3101526, and leaves no cost
    items in the bag;
  * the remaining actions finish task 31015 with one 10302 FINISH and
    persisted completion; reconnect emits no duplicate ack/spend/task updates
    and leaves persisted state unchanged;
  * plan_item_handin_events accepts only the 31015 shape (other type2/3 rows
    and partial/malformed/incomplete grant shapes keep the legacy inventory
    fixture) and seed(..., drive_item_handin=True) writes no inventory fixture
    items;
  * a partial-cost hand-in (only three of four authored cost items) is rejected
    1202 before any persistence: no 10212/10217 frames, no 10302 update, bag,
    task cursor and progress state unchanged; reconnect and a partial retry
    stay idempotent; supplying the missing authored item lets a retry succeed
    atomically with the same completion/spend/step-advance checks; a duplicate
    report after completion is rejected without spend or state change;
  * framework `_item_handin_evidence` accepts the real positive row set and
    rejects tampered copies (pre-seeded cost item, missing grant reward frame,
    missing spend frame, missing step advance, missing ack, persisted cost).

Isolated loopback only: disposable copy of the authored datasets, private
`tinsley-server` on auto-selected free loopback ports, fresh `itestih*`
account. No shared listeners, real accounts, official services, or recordings.

Usage:
  python tools/capture/test_item_handin_retirement.py \
      [--server-exe target/release/tinsley-server.exe] \
      [--tools-exe target/release/tinsley-tools.exe]
"""
import argparse
import copy
import json
import os
import shutil
import subprocess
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
import quest_progression_framework as fw  # noqa: E402

fv = base.fv
TID = "31015"
HANDIN_STEP = "3101520"
HANDIN_ACTION = "310152000"
NEXT_STEP = "3101526"
GRANT_ACTIONS = {
    "310150600": (21400001, 1),
    "310151000": (21400002, 1),
    "310151400": (21400003, 1),
    "310151700": (21400004, 1),
}
COST = [(21400001, 1), (21400002, 1), (21400003, 1), (21400004, 1)]
STABLE_PROG_KEYS = ("world_time", "world_time_anchor_ms")


def action_report_body(action_id: int) -> bytes:
    return fv(1, int(action_id)) + fv(2, 1) + fv(3, 1)


def stable_prog(prog):
    return {k: v for k, v in (prog or {}).items() if k not in STABLE_PROG_KEYS}


class Replay(w.Replay):
    """Replay with a larger per-reply read timeout for 33-request sessions."""

    def run(self, account, reqs):
        req_path = self.data_dir / f"itestwait_{account}.jsonl"
        out_path = self.data_dir / f"itestwait_{account}_out.jsonl"
        with open(req_path, "w") as f:
            for cmd, body in reqs:
                f.write(json.dumps({"kind": "app", "dir": "c2s", "cmd": cmd,
                                    "body": body.hex()}) + "\n")
        proc = subprocess.run(
            [
                str(self.exe), "replay", "--capture", str(req_path),
                "--out", str(out_path), "--account", account,
                "--host", "127.0.0.1", "--port", str(self.port), "--wait-ms", "250",
            ],
            cwd=str(ROOT), capture_output=True, text=True,
        )
        if proc.returncode != 0:
            print(proc.stdout)
            print(proc.stderr, file=sys.stderr)
            raise SystemExit(f"replay failed for {account}")
        rows = [json.loads(line) for line in open(out_path)]
        for r in rows:
            r["decoded"] = [(x["cmd"], bytes.fromhex(x["body"])) for x in r["replies"]]
        return rows


def load_authored_sequence(data: Path):
    doc = json.loads((data / "tasks.json").read_text(encoding="utf-8"))
    tasks, steps, acts = doc["tasks"], doc["steps"], doc["actions"]
    task = tasks[TID]
    step_ids = [str(s) for s in task["steps"]]
    seq = []
    for sid in step_ids:
        sdef = steps[str(sid)]
        chosen = [aid for aid in sdef.get("actions", []) if acts[str(aid)].get("necessary")]
        if not chosen:
            chosen = list(sdef.get("actions", []))
        if not chosen:
            raise SystemExit(f"step {sid}: no authored action")
        for aid in chosen:
            seq.append((sid, str(aid), acts[str(aid)]))
    handins = [(sid, aid, ad) for sid, aid, ad in seq
               if int(ad.get("server_target_type") or 0) == 2]
    if len(handins) != 1 or handins[0][:2] != (HANDIN_STEP, HANDIN_ACTION):
        raise SystemExit(f"task 31015 expected single type2 hand-in, got {handins}")
    hstep_actions = [aid for sid, aid, _ad in seq if sid == HANDIN_STEP]
    if hstep_actions != [HANDIN_ACTION]:
        raise SystemExit(f"hand-in step {HANDIN_STEP} actions unexpected: {hstep_actions}")
    grants = {aid: ad for sid, aid, ad in seq
              if int(ad.get("server_target_type") or 0) == 1}
    if set(grants) != set(GRANT_ACTIONS):
        raise SystemExit(f"task 31015 type1 grants unexpected: {sorted(grants)}")
    for gaid, (iid, cnt) in GRANT_ACTIONS.items():
        param = (grants[gaid].get("server_param1") or "").strip()
        if param != f"{iid}#{cnt}":
            raise SystemExit(f"grant {gaid} unexpected items {param!r} != {iid}#{cnt}")
    handin_idx = next(i for i, (_s, aid, _ad) in enumerate(seq) if aid == HANDIN_ACTION)
    for gaid in GRANT_ACTIONS:
        gidx = next(i for i, (_s, aid, _ad) in enumerate(seq) if aid == gaid)
        if gidx >= handin_idx:
            raise SystemExit(f"grant {gaid} does not precede hand-in {HANDIN_ACTION}")
    if (handins[0][2].get("server_param1") or "").strip() != "|".join(
            f"{i}#{c}" for i, c in COST):
        raise SystemExit(f"unexpected hand-in cost: {handins[0][2].get('server_param1')!r}")
    if step_ids[step_ids.index(HANDIN_STEP) + 1] != NEXT_STEP:
        raise SystemExit("unexpected step after hand-in")
    if len(step_ids) - step_ids.index(HANDIN_STEP) - 1 != 2:
        raise SystemExit(f"expected 2 authored steps after hand-in, got {step_ids[step_ids.index(HANDIN_STEP) + 1:]}")
    post = [(aid, int(ad.get("server_target_type") or 0)) for _sid, aid, ad in seq[handin_idx + 1:]]
    if post != [("310152600", 0), ("3101500900", 0)]:
        raise SystemExit(f"unexpected post-hand-in authored actions: {post}")
    return doc, seq, handin_idx


def bag_counts(items):
    out = {}
    for iid, cnt in items or []:
        out[int(iid)] = out.get(int(iid), 0) + int(cnt)
    return out


def decoded_bag_frames(row, reason=None):
    out = []
    for cmd, body in row.get("decoded", []):
        if cmd != 10212:
            continue
        fields = base.parse_fields(body)
        r = base.get_var_from(fields, 1)
        if reason is not None and r != reason:
            continue
        for fn, wt, val in fields:
            if fn == 2 and wt == 2:
                inf = base.parse_fields(val)
                cnt = base.get_var_from(inf, 2)
                out.append((r, base.get_var_from(inf, 1), 0 if cnt is None else cnt))
    return out


def decoded_awards(row):
    out = []
    for cmd, body in row.get("decoded", []):
        if cmd != 10217:
            continue
        fields = base.parse_fields(body)
        show = base.get_var_from(fields, 2)
        src = base.get_var_from(fields, 3)
        for fn, wt, val in fields:
            if fn == 1 and wt == 2:
                inf = base.parse_fields(val)
                out.append((base.get_var_from(inf, 1), base.get_var_from(inf, 2), show, src))
    return out


def action_acks(row, action_id):
    return [b for b in base.replies_of(row, 10304)
            if base.get_var(b, 2) == int(action_id)]


def ack_success(body):
    # 10304: field 1 result (0 omitted), field 2 action, field 3 task_type,
    # field 4 progress (1 = completed).
    return (base.get_var(body, 1) in (None, 0)
            and base.get_var(body, 3) == 1
            and (base.get_var(body, 4) or 0) >= 1)


def ack_rejected(body, code=1202):
    return base.get_var(body, 1) == code


def row_index_with_ack(rows, action_id, start=0):
    for i in range(start, len(rows)):
        if action_acks(rows[i], action_id):
            return i
    return None


def unit_checks(work: Path, doc, seq, data: Path):
    """Planner, allowlist, and seed write-site provenance checks."""
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    tasks, steps, acts = doc["tasks"], doc["steps"], doc["actions"]
    seq_pairs = [(aid, ad) for _sid, aid, ad in seq]
    seed_actions = list(seq_pairs)
    use_types = fw.load_progression_item_use_types(data)
    plan, has_item, reason = fw.plan_item_handin_events(
        TID, seq_pairs, [], seed_actions, use_types)
    check(has_item and reason is None, f"31015 planner unexpectedly fell back: {reason}")
    check(set(plan) == {HANDIN_ACTION}, f"31015 planner keys unexpected: {sorted(plan)}")
    if HANDIN_ACTION in plan:
        info = plan[HANDIN_ACTION]
        check(info["owner"] == TID and info["role"] == "main", f"planner owner/role: {info}")
        check(info["cost"] == [[i, c] for i, c in COST], f"planner cost: {info['cost']}")
        check({g["action_id"] for g in info["grants"]} == set(GRANT_ACTIONS),
              f"planner grants: {info['grants']}")
        for g in info["grants"]:
            want = GRANT_ACTIONS.get(g["action_id"])
            check(want is not None and g["items"] == [[want[0], want[1]]],
                  f"planner grant {g['action_id']} items {g['items']} != {want}")

    # Negative planner coverage: partial/malformed/incomplete shapes must fail
    # closed to the legacy seeded inventory fixture, never order-drive 31015.
    def clone_pairs():
        return copy.deepcopy(seq_pairs)

    def aid_index(pairs, aid):
        return next(i for i, (a, _d) in enumerate(pairs) if a == aid)

    def expect_fallback(label, tid_arg, pairs, seed_pairs, use_map, needle=None):
        p, h, r = fw.plan_item_handin_events(tid_arg, pairs, [], seed_pairs, use_map)
        check(not p and h is True and bool(r),
              f"planner negative '{label}' did not fall back: plan={p} has={h} reason={r}")
        if needle is not None:
            check(isinstance(r, str) and needle in r,
                  f"planner negative '{label}' reason {r!r} missing {needle!r}")

    # Missing the last authored earlier type1 grant (partial grant coverage).
    partial_seq = [(a, d) for a, d in clone_pairs() if a != "310151700"]
    expect_fallback("partial earlier grants", TID, partial_seq, partial_seq,
                    use_types, "21400004")
    # No earlier grants at all.
    no_grants = [(a, d) for a, d in clone_pairs()
                 if int(d.get("server_target_type") or 0) != 1]
    expect_fallback("no earlier type1 grants", TID, no_grants, no_grants,
                    use_types, "no earlier type1 grant actions")
    # Over-granted count (2 provided vs 1 needed).
    over = clone_pairs()
    over[aid_index(over, "310150600")][1]["server_param1"] = "21400001#2"
    expect_fallback("grant count mismatch", TID, over, over, use_types, "provide 2")
    # Unrelated item granted by a type1 action.
    extra_item = clone_pairs()
    extra_item[aid_index(extra_item, "310151700")][1]["server_param1"] = "21400004#1|21400005#1"
    expect_fallback("grant unrelated item", TID, extra_item, extra_item,
                    use_types, "grants item 21400005")
    # Malformed hand-in cost.
    bad_cost = clone_pairs()
    bad_cost[aid_index(bad_cost, HANDIN_ACTION)][1]["server_param1"] = "21400001#1|21400002#x"
    expect_fallback("malformed hand-in cost", TID, bad_cost, bad_cost,
                    use_types, "malformed item pair")
    # Type3 ownership wait keeps the legacy path.
    type3 = clone_pairs()
    type3[aid_index(type3, HANDIN_ACTION)][1]["server_target_type"] = 3
    expect_fallback("type3 ownership wait", TID, type3, type3, use_types, "type3")
    # Non-bag item use_type (6/7/9/10/13) rejected.
    ut_nonbag = dict(use_types)
    ut_nonbag[21400004] = 6
    expect_fallback("non-bag use_type", TID, clone_pairs(), clone_pairs(),
                    ut_nonbag, "not bag-owned")
    # Cost item missing from progression item data.
    ut_missing = dict(use_types)
    ut_missing.pop(21400004, None)
    expect_fallback("missing progression item", TID, clone_pairs(), clone_pairs(),
                    ut_missing, "missing from progression items")
    # Progression item table unavailable.
    expect_fallback("missing item table", TID, clone_pairs(), clone_pairs(),
                    None, "progression item table unavailable")
    # Extra non-driven type2 action in seed actions.
    extra_seed = clone_pairs()
    extra_action = copy.deepcopy(extra_seed[aid_index(extra_seed, HANDIN_ACTION)][1])
    extra_seed_pairs = list(extra_seed) + [("310159999", extra_action)]
    expect_fallback("non-driven extra type2", TID, extra_seed, extra_seed_pairs,
                    use_types, "non-driven/extra")
    # Second driven type2 hand-in.
    two_handins = clone_pairs()
    extra_action2 = copy.deepcopy(two_handins[aid_index(two_handins, HANDIN_ACTION)][1])
    two_handins.append(("310152001", extra_action2))
    expect_fallback("two driven type2 hand-ins", TID, two_handins, two_handins,
                    use_types, "expected exactly one type2 hand-in")
    # Non-allowlisted owner task keeps the legacy path.
    expect_fallback("non-allowlisted owner", "31014", clone_pairs(), clone_pairs(),
                    use_types, "not an explicitly verified ordered")
    # No type2/3 actions at all: no item hand-in plan and no fallback reason.
    no_item = [(a, d) for a, d in clone_pairs()
               if int(d.get("server_target_type") or 0) not in (2, 3)]
    p0, h0, r0 = fw.plan_item_handin_events(TID, no_item, [], no_item, use_types)
    check(not p0 and h0 is False and r0 is None,
          f"planner no-item case unexpected: plan={p0} has={h0} reason={r0}")
    # A grant moved after the hand-in cannot satisfy the cost.
    late_grant = clone_pairs()
    gi = aid_index(late_grant, "310151700")
    g = late_grant.pop(gi)
    hi = aid_index(late_grant, HANDIN_ACTION)
    late_grant.insert(hi + 1, g)
    expect_fallback("grant after hand-in", TID, late_grant, late_grant,
                    use_types, "21400004")

    # A different task with a type2/3 action must keep the legacy seeded path.
    other = next((tid for tid, tdef in sorted(tasks.items())
                  if tid != TID and any(
                      int(acts.get(str(aid), {}).get("server_target_type") or 0) in (2, 3)
                      for sid in tdef.get("steps", [])
                      for aid in steps.get(str(sid), {}).get("actions", []))), None)
    check(other is not None, "no other type2/3 task found for fallback check")
    if other:
        oseq, oprob = fw.chosen_actions(other, tasks, steps, acts)
        check(not oprob and bool(oseq), f"fallback task {other} not drivable: {oprob}")
        oplan, ohas, oreason = fw.plan_item_handin_events(
            other, oseq, [], oseq, use_types)
        check(not oplan and ohas and bool(oreason),
              f"task {other} unexpectedly planned item hand-in: plan={oplan} reason={oreason}")

    # Seed write sites: retired path writes no inventory fixture; legacy path does.
    seed_dir = work / "seedcheck"
    seed_dir.mkdir(parents=True, exist_ok=True)
    acct_retired = "itestihseedretired"
    conflict, prov = fw.seed(seed_dir, acct_retired, TID, 1, seed_actions, {}, {},
                             drive_item_handin=bool(plan))
    check(conflict is None, f"retired seed conflict: {conflict}")
    check(not (seed_dir / f"progress_{acct_retired}.json").read_text() or
          json.loads((seed_dir / f"progress_{acct_retired}.json").read_text()).get("items") == [],
          "retired seed wrote bag items")
    check(not any(wr["kind"] == "pre_seeded_inventory_type2_3"
                  for wr in prov["fixture_writes"]),
          f"retired seed emitted inventory fixture: {prov['fixture_writes']}")
    check(prov["baseline_defaults"].get("inventory_handin_seed", "").startswith("absent"),
          f"retired seed missing baseline marker: {prov['baseline_defaults']}")
    acct_legacy = "itestihseedlegacy"
    conflict2, prov2 = fw.seed(seed_dir, acct_legacy, TID, 1, seed_actions, {}, {},
                               drive_item_handin=False)
    check(conflict2 is None, f"legacy seed conflict: {conflict2}")
    inv_writes = [wr for wr in prov2["fixture_writes"]
                  if wr["kind"] == "pre_seeded_inventory_type2_3"]
    check(len(inv_writes) == 4, f"legacy seed inventory fixture writes {len(inv_writes)} != 4")
    legacy_items = json.loads((seed_dir / f"progress_{acct_legacy}.json").read_text()).get("items")
    check(sorted(map(tuple, legacy_items or [])) == sorted(COST),
          f"legacy seed items {legacy_items} != {COST}")
    # Partial-grant fallback still uses the legacy seeded fixture path, never
    # ordered mode: provenance remains seeded_prerequisite with all 4 writes.
    seed_dir_partial = work / "seedcheck_partial"
    seed_dir_partial.mkdir(parents=True, exist_ok=True)
    pplan, phas, preason = fw.plan_item_handin_events(
        TID, partial_seq, [], partial_seq, use_types)
    check(not pplan and phas and bool(preason),
          f"partial-grant fallback unexpectedly planned: {pplan} {preason}")
    acct_partial = "itestihseedpartial"
    conflict3, prov3 = fw.seed(seed_dir_partial, acct_partial, TID, 1, partial_seq, {}, {},
                               drive_item_handin=bool(pplan))
    check(conflict3 is None, f"partial fallback seed conflict: {conflict3}")
    part_inv = [wr for wr in prov3["fixture_writes"]
                if wr["kind"] == "pre_seeded_inventory_type2_3"]
    check(len(part_inv) == 4,
          f"partial-grant fallback seed inventory writes {len(part_inv)} != 4")
    part_items = json.loads(
        (seed_dir_partial / f"progress_{acct_partial}.json").read_text()).get("items")
    check(sorted(map(tuple, part_items or [])) == sorted(COST),
          f"partial-grant fallback seed items {part_items} != {COST}")
    return failures


def provenance_checks(plan_info, rows, L, tasks, steps, acts, pr, prg, seq_pairs, check):
    """Positive evidence passes strict checks; tampered copies are rejected."""
    ev, probs = fw._item_handin_evidence(plan_info, rows, L, tasks, steps, acts,
                                         pr, prg, [])
    check(not probs, f"real 31015 item hand-in evidence rejected: {probs}")
    check(ev.get("ack_result") == 0, f"hand-in evidence ack_result: {ev.get('ack_result')}")
    check((ev.get("ack_progress") or 0) >= 1,
          f"hand-in evidence ack_progress: {ev.get('ack_progress')}")
    # Confirm ack_progress reflects the 10304 progress field (4), not task_type.
    hrow_idx = row_index_with_ack(rows, HANDIN_ACTION, L)
    real_progress = None
    if hrow_idx is not None:
        for b in action_acks(rows[hrow_idx], HANDIN_ACTION):
            if base.get_var(b, 1) in (None, 0):
                real_progress = base.get_var(b, 4)
                break
    check(real_progress is not None and ev.get("ack_progress") == real_progress,
          f"hand-in ack_progress {ev.get('ack_progress')} != 10304 field4 {real_progress}")
    for g in ev.get("grant_events", []):
        check(g.get("ack_result") == 0 and (g.get("ack_progress") or 0) >= 1,
              f"grant evidence ack unexpected: {g.get('action_id')} "
              f"result={g.get('ack_result')} progress={g.get('ack_progress')}")
    check(ev.get("step_advanced_in_row") is True, "hand-in evidence step advance false")
    check(ev.get("persisted_cost_items_zero") is True, "hand-in evidence persisted cost nonzero")
    check(ev.get("spend_frame_10212") is True, "hand-in evidence spend frame false")

    # Pre-seeded cost item must fail provenance.
    ev_s, probs_s = fw._item_handin_evidence(
        plan_info, rows, L, tasks, steps, acts, pr, prg, [[COST[0][0], COST[0][1]]])
    check(probs_s and ev_s.get("cost_items_pre_seeded") is True
          and bool(ev_s.get("seeded_cost_items")),
          f"evidence accepted pre-seeded cost item: {probs_s}")

    # Grant reward frames removed.
    grant_ids = [aid for aid, ad in seq_pairs
                 if int(ad.get("server_target_type") or 0) == 1]
    gidx = row_index_with_ack(rows, grant_ids[0], L) if grant_ids else None
    if gidx is None:
        check(False, "positive rows missing grant ack row for tamper check")
    else:
        trows = copy.deepcopy(rows)
        trows[gidx]["decoded"] = [(c, b) for c, b in trows[gidx]["decoded"]
                                  if c not in (10212, 10217)]
        _ev_g, probs_g = fw._item_handin_evidence(
            plan_info, trows, L, tasks, steps, acts, pr, prg, [])
        check(any("grant action" in p and ("10212" in p or "10217" in p) for p in probs_g),
              f"evidence accepted grant without reward frames: {probs_g}")

    if hrow_idx is None:
        check(False, "positive rows missing hand-in ack row for tamper check")
    else:
        # Missing 10212 reason-31 spend frame.
        trows = copy.deepcopy(rows)
        trows[hrow_idx]["decoded"] = [(c, b) for c, b in trows[hrow_idx]["decoded"]
                                      if c != 10212]
        ev_h, probs_h = fw._item_handin_evidence(
            plan_info, trows, L, tasks, steps, acts, pr, prg, [])
        check(ev_h.get("spend_frame_10212") is False
              and any("reason-31" in p for p in probs_h),
              f"evidence accepted hand-in without spend frame: {probs_h}")
        # Missing 10302 step advance.
        trows2 = copy.deepcopy(rows)
        trows2[hrow_idx]["decoded"] = [(c, b) for c, b in trows2[hrow_idx]["decoded"]
                                       if c != 10302]
        ev_a, probs_a = fw._item_handin_evidence(
            plan_info, trows2, L, tasks, steps, acts, pr, prg, [])
        check(ev_a.get("step_advanced_in_row") is False
              and any("step advance" in p for p in probs_a),
              f"evidence accepted hand-in without step advance: {probs_a}")
        # Missing 10304 ack.
        trows3 = copy.deepcopy(rows)
        trows3[hrow_idx]["decoded"] = [(c, b) for c, b in trows3[hrow_idx]["decoded"]
                                       if c != 10304]
        ev_k, probs_k = fw._item_handin_evidence(
            plan_info, trows3, L, tasks, steps, acts, pr, prg, [])
        check(ev_k.get("ack_10304") is False
              and any("missing 10304 ack" in p for p in probs_k),
              f"evidence accepted hand-in without ack: {probs_k}")

    # Persisted bag still carrying a cost item must fail provenance.
    pr_bad = copy.deepcopy(pr)
    pr_bad["items"] = list(pr_bad.get("items") or []) + [[COST[0][0], COST[0][1]]]
    ev_p, probs_p = fw._item_handin_evidence(
        plan_info, rows, L, tasks, steps, acts, pr_bad, prg, [])
    check(ev_p.get("persisted_cost_items_zero") is False
          and any("persisted cost items not consumed" in p for p in probs_p),
          f"evidence accepted persisted cost item: {probs_p}")


def partial_handin_checks(data, rp, acct, doc, seq, handin_idx, L, check):
    """Negative partial-cost hand-in rejection and retry coverage for 31015."""
    tasks = doc["tasks"]
    step_ids = [str(s) for s in tasks[TID]["steps"]]
    hs_idx = step_ids.index(HANDIN_STEP)
    partial = [[i, c] for i, c in COST[:-1]]
    missing = [COST[-1][0], COST[-1][1]]
    grant_ids = [aid for _sid, aid, ad in seq
                 if int(ad.get("server_target_type") or 0) == 1]
    check(set(grant_ids) == set(GRANT_ACTIONS),
          f"negative account authored grant ids unexpected: {grant_ids}")
    # Negative fixture only: seed the hand-in cursor with only three of the four
    # authored cost items. Claim the authored earlier type1 rewards in prog so
    # login reward recovery cannot re-grant the missing item; this mirrors a
    # post-grant persisted bag that is genuinely short of the full cost. The
    # positive account above separately proves the real grant pipeline.
    w.seed_progress(data, acct, 31015, hs_idx, finished=[], items=partial)
    w.seed_prog(data, acct, task_rewards_claimed=list(grant_ids))
    seed = w.read_progress(data, acct)
    check(seed.get("items") == partial,
          f"negative seed bag not partial: {seed.get('items')} != {partial}")
    check(seed.get("task", {}).get("task_id") == 31015
          and seed["task"].get("step_idx") == hs_idx
          and not seed["task"].get("progress")
          and not seed["task"].get("finished"),
          f"negative seed cursor unexpected: {seed.get('task')}")

    # Login warmup creates server defaults without touching the partial bag.
    rows_w = rp.run(acct, base.login(acct))
    check(len(rows_w) == L, f"negative warmup row count {len(rows_w)} != {L}")
    check(not [u for r in rows_w for u in base.task_updates(r) if int(u[0]) == 31015],
          "negative warmup emitted 31015 task updates")
    before_progress = w.read_progress(data, acct)
    before_prog = stable_prog(w.read_prog(data, acct))
    check(bag_counts(before_progress.get("items")) == bag_counts(partial),
          f"negative warmup changed partial bag: {before_progress.get('items')}")
    check(before_progress.get("task", {}).get("step_idx") == hs_idx,
          f"negative warmup advanced hand-in step: {before_progress.get('task')}")

    def assert_rejected_partial(label, row):
        acks = action_acks(row, HANDIN_ACTION)
        check(any(ack_rejected(b) for b in acks),
              f"{label}: partial hand-in not rejected 1202 for {HANDIN_ACTION}: "
              f"{[b.hex() for b in acks]}")
        check(not any(base.get_var(b, 1) in (None, 0) for b in acks),
              f"{label}: partial hand-in had a success ack: {[b.hex() for b in acks]}")
        check(not decoded_bag_frames(row),
              f"{label}: rejected partial hand-in emitted 10212 frames: "
              f"{decoded_bag_frames(row)}")
        check(not decoded_awards(row),
              f"{label}: rejected partial hand-in emitted 10217 frames: "
              f"{decoded_awards(row)}")
        check(not base.task_updates(row),
              f"{label}: rejected partial hand-in emitted 10302 updates: "
              f"{base.task_updates(row)}")
        cmds = [c for c, _ in row.get("decoded", [])]
        check(10212 not in cmds and 10217 not in cmds and 10302 not in cmds,
              f"{label}: rejected partial hand-in decoded forbidden frames: {cmds}")
        check(w.read_progress(data, acct) == before_progress,
              f"{label}: rejected partial hand-in changed persisted progress")
        check(stable_prog(w.read_prog(data, acct)) == before_prog,
              f"{label}: rejected partial hand-in changed persisted prog state")
        check(bag_counts(w.read_progress(data, acct).get("items")) == bag_counts(partial),
              f"{label}: rejected partial hand-in mutated partial bag: "
              f"{w.read_progress(data, acct).get('items')}")
        task = w.read_task_progress(data, acct)
        check(task.get("step_idx") == hs_idx and not task.get("progress")
              and not task.get("finished"),
              f"{label}: rejected partial hand-in changed persisted task: {task}")
        prg_now = w.read_prog(data, acct)
        check(31015 not in [int(x) for x in (prg_now.get("completed_tasks") or [])]
              and 31015 not in [int(x) for x in (prg_now.get("task_finish_claimed") or [])],
              f"{label}: rejected partial hand-in persisted completion: {prg_now}")

    # Partial hand-in report must reject before any persistence.
    rows = rp.run(acct, base.login(acct) + [(10303, action_report_body(HANDIN_ACTION))])
    check(len(rows) == L + 1, f"partial hand-in row count {len(rows)} != {L + 1}")
    if len(rows) > L:
        assert_rejected_partial("partial hand-in", rows[L])
    else:
        check(False, "partial hand-in produced no reply row")

    # Reconnect after rejection must not replay, advance, spend or mutate.
    rows_r = rp.run(acct, base.login(acct))
    check(len(rows_r) == L, f"post-reject reconnect row count {len(rows_r)} != {L}")
    check(not [u for r in rows_r for u in base.task_updates(r) if int(u[0]) == 31015],
          "post-reject reconnect emitted 31015 task updates")
    check(not [b for r in rows_r for b in action_acks(r, HANDIN_ACTION)],
          "post-reject reconnect re-acknowledged hand-in action")
    check(not [f for r in rows_r for f in decoded_bag_frames(r)],
          "post-reject reconnect emitted 10212 bag frames")
    check(not [a for r in rows_r for a in decoded_awards(r)],
          "post-reject reconnect emitted 10217 award frames")
    check(w.read_progress(data, acct) == before_progress,
          "post-reject reconnect changed persisted progress")
    check(stable_prog(w.read_prog(data, acct)) == before_prog,
          "post-reject reconnect changed persisted prog state")

    # Retry with the same partial bag rejects again without mutation.
    rows_t = rp.run(acct, base.login(acct) + [(10303, action_report_body(HANDIN_ACTION))])
    check(len(rows_t) == L + 1, f"partial retry row count {len(rows_t)} != {L + 1}")
    if len(rows_t) > L:
        assert_rejected_partial("partial retry", rows_t[L])
    else:
        check(False, "partial retry produced no reply row")

    # Retry coverage: supply the missing authored cost item, then the same
    # report must succeed, spend all four atomically and advance the step.
    w.edit_progress(data, acct, items=partial + [missing])
    full_bag = w.read_progress(data, acct)
    check(bag_counts(full_bag.get("items")) == bag_counts(COST),
          f"retry top-up bag unexpected: {full_bag.get('items')} != {COST}")
    rows_f = rp.run(acct, base.login(acct) + [(10303, action_report_body(HANDIN_ACTION))])
    check(len(rows_f) == L + 1, f"full retry row count {len(rows_f)} != {L + 1}")
    frow = rows_f[L] if len(rows_f) > L else None
    if frow is None:
        check(False, "full retry produced no reply row")
    else:
        acks = action_acks(frow, HANDIN_ACTION)
        check(any(ack_success(b) for b in acks),
              f"full retry hand-in not acknowledged success/progress: "
              f"{[b.hex() for b in acks]}")
        check(not any(ack_rejected(b) for b in acks),
              f"full retry hand-in still rejected: {[b.hex() for b in acks]}")
        spends = decoded_bag_frames(frow, reason=31)
        for iid, _cnt in COST:
            check(any(s[1] == iid and s[2] == 0 for s in spends),
                  f"full retry missing 10212 reason-31 zero count for {iid}: {spends}")
        upd = [u for u in base.task_updates(frow) if int(u[0]) == 31015]
        check(any(int(t[1]) == int(NEXT_STEP) and t[2] == 0 for t in upd),
              f"full retry missing 10302 step advance to {NEXT_STEP}: {upd}")
        p_after = w.read_progress(data, acct)
        task_after = p_after.get("task") or {}
        check(task_after.get("step_idx") == hs_idx + 1,
              f"full retry persisted step_idx {task_after.get('step_idx')} != {hs_idx + 1}: "
              f"{task_after}")
        check(bag_counts(p_after.get("items")) == {},
              f"full retry left items in bag: {p_after.get('items')}")
        check(not any(iid in bag_counts(p_after.get("items")) for iid, _c in COST),
              f"full retry persisted cost items: {p_after.get('items')}")

    # Finish the two remaining authored steps after the hand-in step.
    post_actions = [(sid, aid, ad) for sid, aid, ad in seq[handin_idx + 1:]]
    check(len(post_actions) == 2,
          f"expected 2 authored actions after hand-in, got {post_actions}")
    rows_post = rp.run(acct, base.login(acct) + [
        (10303, action_report_body(aid)) for _sid, aid, _ad in post_actions
    ])
    check(len(rows_post) == L + len(post_actions),
          f"post-hand-in finish row count {len(rows_post)} != {L + len(post_actions)}")
    finish_count = 0
    for j, (_sid, aid, _ad) in enumerate(post_actions):
        if L + j >= len(rows_post):
            check(False, f"missing post-hand-in reply row for action {aid}")
            continue
        row = rows_post[L + j]
        acks = action_acks(row, aid)
        check(any(ack_success(b) for b in acks),
              f"post-hand-in action {aid} missing 10304 success/progress ack: "
              f"{[b.hex() for b in acks]}")
        upd = [u for u in base.task_updates(row) if u[0] == 31015]
        finish_count += sum(1 for _t, _s, ut in upd if ut == 2)
    check(finish_count == 1,
          f"retry path expected exactly one 10302 FINISH, got {finish_count}")
    task_end = w.read_task_progress(data, acct)
    prg_end = w.read_prog(data, acct)
    fin_ids = [int(t) for t, _ in (task_end.get("finished") or [])]
    done = (31015 in fin_ids
            or 31015 in [int(x) for x in (prg_end.get("completed_tasks") or [])])
    check(done, f"retry path task 31015 not persisted finished: task={task_end} "
                f"completed={prg_end.get('completed_tasks')}")
    end_bag = bag_counts(w.read_progress(data, acct).get("items"))
    check(not any(iid in end_bag for iid, _c in COST),
          f"retry path cost items remained after finish: {end_bag}")

    # Reconnect after retry-path completion stays idempotent.
    before_progress = w.read_progress(data, acct)
    before_prog = stable_prog(w.read_prog(data, acct))
    rows_rc = rp.run(acct, base.login(acct))
    check(len(rows_rc) == L, f"retry reconnect row count {len(rows_rc)} != {L}")
    upds = [u for r in rows_rc for u in base.task_updates(r) if int(u[0]) == 31015]
    check(not upds, f"retry reconnect emitted 31015 task updates: {upds}")
    check(not [b for r in rows_rc for b in action_acks(r, HANDIN_ACTION)],
          "retry reconnect re-acknowledged hand-in action")
    check(not [f for r in rows_rc for f in decoded_bag_frames(r, reason=31)],
          "retry reconnect re-emitted reason-31 spend frames")
    check(w.read_progress(data, acct) == before_progress,
          "retry reconnect changed persisted progress")
    check(stable_prog(w.read_prog(data, acct)) == before_prog,
          "retry reconnect changed persisted prog state")

    # Retry after completion: duplicate report is rejected and inert.
    rows_dup = rp.run(acct, base.login(acct) + [(10303, action_report_body(HANDIN_ACTION))])
    check(len(rows_dup) == L + 1, f"post-finish retry row count {len(rows_dup)} != {L + 1}")
    if len(rows_dup) > L:
        drow = rows_dup[L]
        acks = action_acks(drow, HANDIN_ACTION)
        check(acks, "post-finish hand-in retry produced no 10304 reply")
        check(not any(ack_success(b) for b in acks),
              f"post-finish hand-in retry unexpectedly succeeded: "
              f"{[b.hex() for b in acks]}")
        check(not decoded_bag_frames(drow),
              f"post-finish hand-in retry emitted 10212 frames: "
              f"{decoded_bag_frames(drow)}")
        check(not decoded_awards(drow),
              "post-finish hand-in retry emitted 10217 frames")
        check(not base.task_updates(drow),
              f"post-finish hand-in retry emitted 10302 updates: "
              f"{base.task_updates(drow)}")
        check(w.read_progress(data, acct) == before_progress,
              "post-finish hand-in retry changed persisted progress")
        check(stable_prog(w.read_prog(data, acct)) == before_prog,
              "post-finish hand-in retry changed persisted prog state")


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
    if not (source_data / "tasks.json").is_file():
        raise SystemExit(f"source data missing tasks.json: {source_data}")

    doc, seq, handin_idx = load_authored_sequence(source_data)
    if len(seq) != 33:
        raise SystemExit(f"task 31015 expected 33 authored actions, got {len(seq)}")

    failures = []
    work = Path(tempfile.mkdtemp(prefix="tinsley-itemhandin-"))

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    stage = sw.IsolatedStage(work, "item-handin-retirement", source_data)
    stage.prepare()
    failures.extend(unit_checks(work, doc, seq, stage.data_dir))

    stamp = str(int(time.time()))[-6:]
    acct = f"itestih{stamp}"
    acct_neg = f"itestihn{stamp}"
    try:
        data = stage.data_dir
        gate, http = sw.select_ports()
        stage.start(server_exe, gate, http)
        rp = Replay(gate, tools_exe, data)
        L = len(base.login("probe"))

        try:
            # Baseline seed: start cursor only, explicitly empty bag.
            w.seed_progress(data, acct, 31015, 0, finished=[], items=[])
            w.seed_prog(data, acct)
            seed_progress = w.read_progress(data, acct)
            check(seed_progress.get("items") == [],
                  f"seed bag not empty: {seed_progress.get('items')}")
            check("task" in seed_progress and seed_progress["task"].get("task_id") == 31015
                  and seed_progress["task"].get("step_idx") == 0,
                  f"unexpected seed cursor: {seed_progress.get('task')}")

            # Login-only warmup: server-authored default bag is not a cost item.
            rows0 = rp.run(acct, base.login(acct))
            baseline_bag = bag_counts(w.read_progress(data, acct).get("items"))
            check(not any(iid in baseline_bag for iid, _c in COST),
                  f"server baseline bag already contains cost items: {baseline_bag}")
            check(not [u for r in rows0 for u in base.task_updates(r) if int(u[0]) == 31015],
                  "login-only warmup emitted task updates")

            # ---- Drive all 33 authored actions in order with real 10303 reports ----
            rows = rp.run(acct, base.login(acct) + [
                (10303, action_report_body(aid)) for _sid, aid, _ad in seq
            ])
            check(len(rows) == L + len(seq), f"row count {len(rows)} != {L + len(seq)}")

            finish_count = 0
            grants_seen = set()
            for j, (sid, aid, ad) in enumerate(seq):
                row = rows[L + j] if L + j < len(rows) else None
                if row is None:
                    failures.append(f"missing reply row for action {aid}")
                    continue
                echoes = action_acks(row, aid)
                echo_ok = any(ack_success(b) for b in echoes)
                check(echo_ok, f"action {aid} missing 10304 success/progress ack: "
                               f"{[b.hex() for b in echoes]}")
                upd = [u for u in base.task_updates(row) if u[0] == 31015]
                finish_count += sum(1 for _t, _s, ut in upd if ut == 2)
                if aid in GRANT_ACTIONS:
                    iid, cnt = GRANT_ACTIONS[aid]
                    bags = decoded_bag_frames(row, reason=10)
                    awards = decoded_awards(row)
                    check(any(b[1] == iid and b[2] >= cnt for b in bags),
                          f"grant {aid} missing 10212 reason-10 item {iid}: {bags}")
                    check(any(a[0] == iid and (a[1] or 0) >= cnt and a[3] == 10
                              for a in awards),
                          f"grant {aid} missing 10217 source-10 item {iid}: {awards}")
                    cmds = [c for c, _ in row.get("decoded", [])]
                    if 10212 in cmds and 10304 in cmds:
                        check(cmds.index(10212) < cmds.index(10304),
                              f"grant {aid} reward frames after 10304: {cmds}")
                    check(not any(x[0] == 31 for x in decoded_bag_frames(row)),
                          f"grant {aid} unexpectedly emitted reason-31 spend")
                    grants_seen.add(aid)
                elif aid == HANDIN_ACTION:
                    check(grants_seen == set(GRANT_ACTIONS),
                          f"hand-in reached with incomplete earlier grants: {sorted(grants_seen)}")
                    spends = decoded_bag_frames(row, reason=31)
                    for iid, _cnt in COST:
                        check(any(s[1] == iid and s[2] == 0 for s in spends),
                              f"hand-in missing 10212 reason-31 zero count for {iid}: {spends}")
                    check(any(int(t[1]) == int(NEXT_STEP) and t[2] == 0 for t in upd),
                          f"hand-in row missing 10302 step advance to {NEXT_STEP}: {upd}")
                else:
                    if int(ad.get("server_target_type") or 0) == 0:
                        check(not any(x[0] in (10, 31) for x in decoded_bag_frames(row)),
                              f"client action {aid} emitted unexpected bag frame")

            check(finish_count == 1, f"expected exactly one 10302 FINISH, got {finish_count}")
            task_end = w.read_task_progress(data, acct)
            fin_ids = [int(t) for t, _ in (task_end.get("finished") or [])]
            prg_end = w.read_prog(data, acct)
            done = (31015 in fin_ids
                    or 31015 in [int(x) for x in (prg_end.get("completed_tasks") or [])])
            check(done, f"task 31015 not persisted finished: task={task_end} "
                        f"completed={prg_end.get('completed_tasks')}")
            end_bag = bag_counts(w.read_progress(data, acct).get("items"))
            check(not any(iid in end_bag for iid, _c in COST),
                  f"cost items not fully consumed, still in bag: {end_bag}")

            # ---- Provenance evidence: real rows strict-pass, tampered copies fail ----
            seq_pairs = [(aid, ad) for _sid, aid, ad in seq]
            use_types = fw.load_progression_item_use_types(data)
            plan_info, ih_has, ih_reason = fw.plan_item_handin_events(
                TID, seq_pairs, [], list(seq_pairs), use_types)
            check(ih_has and ih_reason is None and set(plan_info) == {HANDIN_ACTION},
                  f"positive provenance plan unexpected: has={ih_has} reason={ih_reason} "
                  f"plan={plan_info}")
            if HANDIN_ACTION in plan_info:
                provenance_checks(
                    plan_info[HANDIN_ACTION], rows, L, doc["tasks"], doc["steps"],
                    doc["actions"], w.read_progress(data, acct), prg_end, seq_pairs, check)

            # ---- Reconnect: no duplicate ack/spend/updates, state unchanged ----
            before_progress = w.read_progress(data, acct)
            before_prog = w.read_prog(data, acct)
            rows = rp.run(acct, base.login(acct))
            upds = [u for r in rows for u in base.task_updates(r) if int(u[0]) == 31015]
            check(not upds, f"reconnect emitted duplicate task updates for 31015: {upds}")
            acks = [b for r in rows for b in action_acks(r, HANDIN_ACTION)]
            check(not acks, f"reconnect re-acknowledged hand-in {HANDIN_ACTION}")
            reconnect_spends = [f for r in rows for f in decoded_bag_frames(r, reason=31)]
            check(not reconnect_spends,
                  f"reconnect re-emitted reason-31 spend frames: {reconnect_spends}")
            check(w.read_progress(data, acct) == before_progress,
                  "reconnect changed persisted progress")
            before_stable = stable_prog(before_prog)
            after_stable = stable_prog(w.read_prog(data, acct))
            check(after_stable == before_stable,
                  "reconnect changed persisted prog state")
            check(not any(iid in bag_counts(w.read_progress(data, acct).get("items"))
                          for iid, _c in COST),
                  "reconnect reintroduced cost items")
        finally:
            w.cleanup_account(data, acct)

        # ---- Negative partial hand-in rejection + retry path ----
        try:
            partial_handin_checks(data, rp, acct_neg, doc, seq, handin_idx, L, check)
        finally:
            w.cleanup_account(data, acct_neg)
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
        "PASS: task 31015 type2 hand-in 310152000 retired without a seeded bag: "
        "four ordered type1 grants emit 10212 reason-10 + 10217 source-10, hand-in "
        "spends all four via 10212 reason-31 zero counts and advances 3101520->3101526, "
        "bag stays empty, task finishes with one FINISH, reconnect is idempotent, "
        "partial-cost hand-in rejects 1202 without persistence and stays stable "
        "across reconnect/retry, full-cost retry succeeds atomically, duplicate "
        "post-finish retry is inert, planner/seed keep the legacy inventory fixture "
        "for other type2/3 rows and partial/malformed grant shapes, and strict "
        "evidence rejects tampered rows"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())

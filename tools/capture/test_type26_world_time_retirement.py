#!/usr/bin/env python3
"""Focused regression proving the type26 world-time fixture retirement.

Authored task 31081 (42 steps) has exactly one server-authoritative wait:
step 31081020, action 3108102000, server_target_type 26, target minute 1140.
The quest-progression framework's seed() satisfies it by fabricating
prog.world_time=1140 (`pre_seeded_world_time_type26`). This test proves the
wait can instead be driven by the real gameplay clock request:

  * normal 10303 client reports drive steps 0..22 and park the task at
    31081020 with the default clock (no seeded world_time);
  * 20012 slip=1020 (wrong target) echoes 20013 but emits no task frames;
    reporting 3108102000 by 10303 is then rejected with 1202 and changes
    nothing;
  * 20012 slip=1140 (authored target) emits 20013 before exactly two 10302
    frames: current step 31081020 with action 3108102000 progress 1, then
    next step 31081021; persisted clock=1140 with an anchor;
  * remaining steps 24..41 finish the task with one 10302 FINISH and
    persisted completion; reconnect emits no duplicate task updates.

Isolated loopback only: disposable copy of the authored datasets, private
`tinsley-server` on auto-selected free loopback ports, fresh `itestt26*`
account. No shared listeners, real accounts, official services, or recordings.

Usage:
  python tools/capture/test_type26_world_time_retirement.py \
      [--server-exe target/release/tinsley-server.exe] \
      [--tools-exe target/release/tinsley-tools.exe]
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


def action_report_body(action_id: int) -> bytes:
    """Client 10303 report for one authored action (progress 1)."""
    return fv(1, int(action_id)) + fv(2, 1) + fv(3, 1)


def world_time_setup_body(slip: int) -> bytes:
    """CS_GameTime_Setup 20012 with only slip_to_time (field 1)."""
    return fv(1, int(slip))


def load_authored_sequence(data: Path):
    """Return [(step_id, [(action_id, action)])] and validate task 31081 shape."""
    doc = json.loads((data / "tasks.json").read_text(encoding="utf-8"))
    tasks, steps, acts = doc["tasks"], doc["steps"], doc["actions"]
    task = tasks["31081"]
    steps_seq = []
    for sid in task["steps"]:
        sdef = steps[str(sid)]
        chosen = [aid for aid in sdef.get("actions", []) if acts[str(aid)].get("necessary")]
        if not chosen:
            chosen = list(sdef.get("actions", []))
        if not chosen:
            raise SystemExit(f"step {sid}: no authored action")
        steps_seq.append((str(sid), [(str(aid), acts[str(aid)]) for aid in chosen]))
    waits = [(i, sid, aid, ad)
             for i, (sid, action_list) in enumerate(steps_seq)
             for aid, ad in action_list
             if int(ad.get("server_target_type") or 0) == 26]
    if len(waits) != 1:
        raise SystemExit(f"task 31081 expected exactly one type26 wait, got {waits}")
    idx, sid, aid, ad = waits[0]
    if (sid, aid) != ("31081020", "3108102000") or (ad.get("server_param1") or "").strip() != "1140":
        raise SystemExit(f"unexpected type26 wait shape: step={sid} action={aid} param1={ad.get('server_param1')!r}")
    if len(steps_seq[idx][1]) != 1:
        raise SystemExit(f"type26 wait step must contain only its wait action: {steps_seq[idx]}")
    other = [(i, sid, aid, ad.get("server_target_type"))
             for i, (sid, action_list) in enumerate(steps_seq)
             for aid, ad in action_list
             if i != idx and int(ad.get("server_target_type") or 0) != 0]
    if other:
        raise SystemExit(f"task 31081 has non-client actions besides the type26 wait: {other}")
    if task.get("next"):
        raise SystemExit(f"task 31081 unexpectedly has successors: {task.get('next')}")
    return steps_seq, idx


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

    steps_seq, wait_idx = load_authored_sequence(source_data)
    wait_step, wait_actions = steps_seq[wait_idx]
    wait_action = wait_actions[0][0]
    pre = [(sid, aid) for sid, action_list in steps_seq[:wait_idx] for aid, _ in action_list]
    post = [(sid, aid) for sid, action_list in steps_seq[wait_idx + 1:] for aid, _ in action_list]
    if len(steps_seq) - wait_idx - 1 != 18 or not post:
        raise SystemExit(f"task 31081 expected 18 authored steps after the wait, got {len(steps_seq) - wait_idx - 1}")

    stamp = str(int(time.time()))[-6:]
    failures = []
    work = Path(tempfile.mkdtemp(prefix="tinsley-type26-"))

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    def step_id_of(task):
        if not task:
            return None
        try:
            return str(steps_seq[task.get("step_idx", -1)][0])
        except Exception:
            return None

    stage = sw.IsolatedStage(work, "type26-world-time-retirement", source_data)
    acct = f"itestt26{stamp}"
    try:
        stage.prepare()
        data = stage.data_dir
        gate, http = sw.select_ports()
        stage.start(server_exe, gate, http)
        rp = w.Replay(gate, tools_exe, data)
        L = len(base.login("probe"))

        try:
            # Baseline seed only: authored start cursor (task 31081 step 0), no
            # world_time field and no finished/completed tasks.
            w.seed_progress(data, acct, 31081, 0, finished=[])
            w.seed_prog(data, acct)
            seed_prg = w.read_prog(data, acct)
            seed_progress = w.read_progress(data, acct)
            check("world_time" not in seed_prg,
                  f"seed unexpectedly wrote world_time fixture: {seed_prg.get('world_time')}")
            check(seed_prg.get("world_time", 401) == 401,
                  f"seed clock expected default 401, got {seed_prg.get('world_time')}")
            check(seed_progress.get("task", {}).get("task_id") == 31081
                  and seed_progress.get("task", {}).get("step_idx") == 0
                  and not seed_progress.get("task", {}).get("finished"),
                  f"unexpected baseline seed cursor: {seed_progress.get('task')}")

            # ---- Session A: steps before the wait via real 10303 reports ----
            rows = rp.run(acct, base.login(acct) + [
                (10303, action_report_body(aid)) for _, aid in pre
            ])
            check(len(rows) == L + len(pre), f"pre-wait session row count {len(rows)} != {L + len(pre)}")
            for j, (sid, aid) in enumerate(pre):
                if L + j >= len(rows):
                    break
                row = rows[L + j]
                echoes = base.replies_of(row, 10304)
                ok = any(base.get_var(b, 1) in (None, 0)
                         and base.get_var(b, 2) == int(aid)
                         and (base.get_var(b, 3) or 0) >= 1 for b in echoes)
                check(ok, f"step {sid}: 10303 action {aid} not acknowledged: {[b.hex() for b in echoes]}")
                bad_updates = [(t, s, u) for t, s, u in base.task_updates(row) if t != 31081]
                check(not bad_updates, f"step {sid}: unexpected task updates: {bad_updates}")
            task_a = w.read_task_progress(data, acct)
            check(task_a.get("task_id") == 31081, f"pre-wait task id changed: {task_a}")
            check(task_a.get("step_idx") == wait_idx,
                  f"pre-wait expected step_idx={wait_idx} ({wait_step}), got {task_a.get('step_idx')}")
            check(step_id_of(task_a) == wait_step,
                  f"pre-wait expected step {wait_step}, got {step_id_of(task_a)}")
            check(not any(int(t) == 31081 for t, _ in (task_a.get("finished") or [])),
                  f"pre-wait task unexpectedly finished: {task_a.get('finished')}")
            prg_a = w.read_prog(data, acct)
            check(prg_a.get("world_time", 401) % 1440 == 401,
                  f"pre-wait clock changed from default without 20012: {prg_a.get('world_time')}")
            check(prg_a.get("world_time", 401) % 1440 != 1140,
                  "pre-wait persisted clock equals the seeded fixture value 1140")

            # ---- Session B: wrong 20012 target then premature 10303 ----
            before_task = w.read_task_progress(data, acct)
            rows = rp.run(acct, base.login(acct) + [
                (20012, world_time_setup_body(1020)),
                (10303, action_report_body(wait_action)),
            ])
            check(len(rows) == L + 2, f"wrong-time session row count {len(rows)} != {L + 2}")
            wrong_row = rows[L]
            wrong_reps = base.replies_of(wrong_row, 20013)
            check(len(wrong_reps) == 1, f"wrong-time 20012 missing 20013: {len(wrong_reps)}")
            if wrong_reps:
                wf = parse_fields(wrong_reps[0])
                check(get_var_from(wf, 2) == 1020,
                      f"wrong-time 20013 slip echo {get_var_from(wf, 2)} != 1020")
            wrong_updates = base.task_updates(wrong_row)
            check(not wrong_updates,
                  f"wrong-time 20012 emitted task frames for 31081: {wrong_updates}")
            task_b = w.read_task_progress(data, acct)
            check(task_b == before_task,
                  f"wrong-time 20012 changed task state: {before_task} -> {task_b}")
            prg_b = w.read_prog(data, acct)
            check(prg_b.get("world_time", 0) % 1440 == 1020,
                  f"wrong-time 20012 did not persist clock 1020: {prg_b.get('world_time')}")

            report_row = rows[L + 1]
            report_reps = base.replies_of(report_row, 10304)
            rejected = any(base.get_var(b, 1) == 1202 and base.get_var(b, 2) == int(wait_action)
                           for b in report_reps)
            check(rejected,
                  f"premature 10303 for unsatisfied type26 action was not rejected 1202: "
                  f"{[b.hex() for b in report_reps]}")
            report_updates = base.task_updates(report_row)
            check(not report_updates,
                  f"rejected premature 10303 emitted task frames: {report_updates}")
            task_b2 = w.read_task_progress(data, acct)
            check(task_b2 == before_task,
                  f"rejected premature 10303 changed task state: {before_task} -> {task_b2}")

            # ---- Session C: real 20012 at authored target 1140 ----
            rows = rp.run(acct, base.login(acct) + [
                (20012, world_time_setup_body(1140)),
            ])
            check(len(rows) == L + 1, f"target-time session row count {len(rows)} != {L + 1}")
            time_row = rows[L]
            cmds = [c for c, _ in time_row["decoded"]]
            time_reps = base.replies_of(time_row, 20013)
            check(len(time_reps) == 1, f"target 20012 missing 20013: {cmds}")
            if time_reps:
                tf = parse_fields(time_reps[0])
                check(get_var_from(tf, 2) == 1140,
                      f"target 20013 slip echo {get_var_from(tf, 2)} != 1140")
                check(get_var_from(tf, 4) in (None, 0) and get_var_from(tf, 5) in (None, 0),
                      f"target 20013 unexpectedly echoed lock/unlock: {parse_fields(time_reps[0])}")
            check(cmds.count(10302) == 2,
                  f"target 20012 expected exactly two 10302 frames, got {cmds}")
            if 20013 in cmds and 10302 in cmds:
                check(cmds.index(20013) < cmds.index(10302),
                      f"20013 must precede post-reply 10302 frames: {cmds}")
            tupd = base.task_updates(time_row)
            check(tupd == [(31081, 31081020, 0), (31081, 31081021, 0)],
                  f"target 20012 task update sequence unexpected: {tupd}")
            tact = base.task_update_actions(time_row)
            check(len(tact) == 2, f"target 20012 expected two task-action frames: {tact}")
            if len(tact) == 2:
                check(tact[0][:2] == (31081, 31081020)
                      and (3108102000, 1) in tact[0][2],
                      f"first 10302 must complete 3108102000 on step 31081020: {tact[0]}")
                check(tact[1][:2] == (31081, 31081021),
                      f"second 10302 must advance to step 31081021: {tact[1]}")
            task_c = w.read_task_progress(data, acct)
            check(task_c.get("task_id") == 31081 and task_c.get("step_idx") == wait_idx + 1,
                  f"target 20012 did not persist next step {wait_idx + 1}: {task_c}")
            check(step_id_of(task_c) == "31081021",
                  f"target 20012 persisted step {step_id_of(task_c)} != 31081021")
            check(not task_c.get("progress"),
                  f"target 20012 left stale action progress: {task_c.get('progress')}")
            prg_c = w.read_prog(data, acct)
            check(prg_c.get("world_time") == 1140,
                  f"target 20012 did not persist clock 1140: {prg_c.get('world_time')}")
            check(isinstance(prg_c.get("world_time_anchor_ms"), int)
                  and prg_c.get("world_time_anchor_ms", 0) > 0,
                  f"target 20012 did not persist clock anchor: {prg_c.get('world_time_anchor_ms')}")
            check(not prg_c.get("world_time_locked", False),
                  f"target 20012 unexpectedly locked clock: {prg_c.get('world_time_locked')}")

            # ---- Session D: finish remaining authored steps ----
            rows = rp.run(acct, base.login(acct) + [
                (10303, action_report_body(aid)) for _, aid in post
            ])
            check(len(rows) == L + len(post), f"post-wait session row count {len(rows)} != {L + len(post)}")
            finish_count = 0
            for j, (sid, aid) in enumerate(post):
                if L + j >= len(rows):
                    break
                row = rows[L + j]
                echoes = base.replies_of(row, 10304)
                if not echoes:
                    # Later action-complete rows may still carry 10302 FINISH.
                    echoes_ok = False
                else:
                    echoes_ok = any(base.get_var(b, 1) in (None, 0)
                                    and base.get_var(b, 2) == int(aid)
                                    for b in echoes)
                check(echoes_ok, f"step {sid}: 10303 action {aid} not acknowledged: "
                                 f"{[b.hex() for b in echoes]}")
                upd = [u for u in base.task_updates(row) if u[0] == 31081]
                finish_count += sum(1 for _, _, ut in upd if ut == 2)
            check(finish_count == 1, f"expected exactly one 10302 FINISH, got {finish_count}")
            task_d = w.read_task_progress(data, acct)
            fin_ids = [int(t) for t, _ in (task_d.get("finished") or [])]
            prg_d = w.read_prog(data, acct)
            done = (31081 in fin_ids) or (31081 in [int(x) for x in (prg_d.get("completed_tasks") or [])])
            check(done, f"task 31081 not persisted finished: progress={task_d} prog_completed={prg_d.get('completed_tasks')}")
            check(task_d.get("step_idx") == len(steps_seq) - 1,
                  f"finished task step_idx {task_d.get('step_idx')} != {len(steps_seq) - 1}")

            # ---- Session E: reconnect readback stays idempotent ----
            before_task = w.read_task_progress(data, acct)
            before_prg = w.read_prog(data, acct)
            stable_keys = ("world_time", "world_time_anchor_ms")
            before_stable = {k: v for k, v in before_prg.items() if k not in stable_keys}
            rows = rp.run(acct, base.login(acct))
            upds = [u for r in rows for u in base.task_updates(r) if u[0] == 31081]
            check(not upds, f"reconnect emitted duplicate task updates for 31081: {upds}")
            task_e = w.read_task_progress(data, acct)
            prg_e = w.read_prog(data, acct)
            after_stable = {k: v for k, v in prg_e.items() if k not in stable_keys}
            check(task_e == before_task,
                  f"reconnect changed task state: {before_task} -> {task_e}")
            check(after_stable == before_stable,
                  f"reconnect changed persisted prog state: {before_stable} -> {after_stable}")
            check(prg_e.get("world_time", 0) % 1440 >= 1140 or prg_e.get("world_time", 0) % 1440 < 60,
                  f"reconnect lost persisted clock ~1140: {prg_e.get('world_time')}")
        finally:
            w.cleanup_account(data, acct)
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
        "PASS: task 31081 type26 wait 3108102000 retired without seeded "
        "world_time: default clock until real 20012, wrong target emits no "
        "task frames, premature 10303 rejected 1202, target 1140 emits "
        "20013 then 10302 step/action progress and next step, clock/state "
        "persist, task finishes with one FINISH, reconnect is idempotent"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())

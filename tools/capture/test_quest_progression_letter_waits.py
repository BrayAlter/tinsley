#!/usr/bin/env python3
"""Focused regressions for real letter reply/read waits in the general driver.

Runs the general quest progression framework one task at a time against the
running isolated server and verifies that authored type41 (23005) and type50
(23003) waits are driven through real gameplay messages when the Event=3
letter is delivered by an active task and the exact reply option is derivable
from the authored p_letters / p_letter_replycontent tables.

Coverage:
  * 111001 (type41 p2=0, letter 31150009, unique option 46001): passed via
    23005, no completion fixtures.
  * 111002 (type20 prerequisite 111001): passes through the side task's real
    23005 reply and side FINISH; setup-only side-task provenance preserved.
  * 111005 / 41002 / 41005 / 111014 (type41 explicit p2): passed via 23005
    with the exact authored option.
  * 111008 (type41 explicit p2 + type26): 23005 reply while the unrelated
    pre_seeded_world_time_type26 completion fixture provenance is preserved.
  * 111004 / 111017 (type50 read): passed via 23003; the existing type26
    completion fixture provenance remains intact.
  * 80801 (type50 read + side prerequisite 80802): passed via 23003; existing
    clue/case-stage completion fixtures and side-task setup provenance remain.
  * 21001 (type50 letter 31150092, Event=3 trigger task 11010 is an authored
    predecessor outside 21001's active set): passes as a clearly labeled
    fixture-assisted row. The explicit completion-affecting fixture
    `pre_activated_event3_trigger_task` activates 11010 at step 0; it is never
    reported as setup-only or natural. Automatic activation is limited to the
    explicit proved mapping 21001/31150092/11010 (unique authored playable
    trigger; planning never picks first-of-many or activates unproved pairs).
    The server still produces the real 23002 delivery and the 23003 read is
    required, with finish/persist/reconnect checks. Negative guard:
    --no-letter-trigger-activation keeps the exact undelivered deferral reason
    and sends no letter message.
  * 21001 negative read guard: a real 23003 for a different delivered letter
    (31150009 via active 111001) does not satisfy the 2100100200 wait.
  * 41004 remains not_eligible_for_client_driver for unsupported type27.
  * Synthetic guards: p2=0 multi-option and undelivered rows return an exact
    deferral reason instead of inventing completion.

Usage:
  python tools/capture/test_quest_progression_letter_waits.py \\
      --port 41510 --data-dir <staged data> --tools-exe <staged tools>
"""

import argparse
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

import quest_progression_framework as fw  # noqa: E402


def run_task(framework, port, data_dir, tools_exe, task, out_dir, extra_args=None):
    out_json = out_dir / f"task-{task}.json"
    out_md = out_dir / f"task-{task}.md"
    cmd = [
        sys.executable, str(framework),
        "--port", str(port),
        "--data-dir", str(data_dir),
        "--tools-exe", str(tools_exe),
        "--task", str(task),
        "--out-json", str(out_json),
        "--out-md", str(out_md),
    ]
    cmd.extend(extra_args or [])
    proc = subprocess.run(cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=180)
    if proc.returncode != 0:
        raise AssertionError(
            f"framework task {task} exited rc={proc.returncode}\n"
            f"stdout={proc.stdout[-2000:]}\nstderr={proc.stderr[-2000:]}"
        )
    doc = json.loads(out_json.read_text())
    rows = doc.get("results") or []
    if len(rows) != 1 or str(rows[0].get("task_id")) != str(task):
        raise AssertionError(f"task {task}: unexpected result rows: {rows}")
    return rows[0]


def wait_for(row, action_id):
    for w in row.get("letter_waits") or []:
        if str(w.get("action_id")) == str(action_id):
            return w
    raise AssertionError(f"task {row.get('task_id')}: no letter_wait for {action_id}: {row.get('letter_waits')}")


def assert_no_injected_letter_reply(row):
    kinds = row.get("completion_fixture_kinds") or []
    if "pre_seeded_letter_reply_type41" in kinds:
        raise AssertionError(f"task {row.get('task_id')}: injected letter reply fixture present: {kinds}")
    for w in row.get("fixture_writes") or []:
        if w.get("kind") == "pre_seeded_letter_reply_type41":
            raise AssertionError(f"task {row.get('task_id')}: injected reply fixture write: {w}")
    baseline = (row.get("fixture_provenance") or {}).get("baseline_defaults") or {}
    if baseline.get("letters_replied_default") != []:
        raise AssertionError(f"task {row.get('task_id')}: letters_replied not clean baseline: {baseline}")


def assert_passed(row, task, action, wait_type, letter, option, cmd):
    if row.get("status") != "passed":
        raise AssertionError(f"task {task}: expected passed, got {row.get('status')}: {row.get('errors')} / {row.get('reason')}")
    if not (row.get("finish") and row.get("persisted_finish")):
        raise AssertionError(f"task {task}: finish not observed/persisted: {row}")
    w = wait_for(row, action)
    if w.get("wait_type") != wait_type or w.get("letter_id") != letter:
        raise AssertionError(f"task {task}: wrong letter wait identity: {w}")
    if option is not None and w.get("option_id") != option:
        raise AssertionError(f"task {task}: wrong reply option: {w}")
    if w.get("request_cmd") != cmd:
        raise AssertionError(f"task {task}: wait was not driven by {cmd}: {w}")
    if w.get("delivered_23002") is not True:
        raise AssertionError(f"task {task}: target letter not delivered (23002): {w}")
    assert_no_injected_letter_reply(row)


def synthetic_guards():
    letters = {
        "100": {"ID": 100, "Event": 3, "TriggerIntArgs": [1, 999], "ReplyTemp": 14},
    }
    replies = {
        "1": {"TempId": 14, "OptionId": 14001},
        "2": {"TempId": 14, "OptionId": 14002},
    }
    plan, problem = fw._resolve_letter_wait_action(
        "a_multi", {"server_target_type": 41, "server_param1": "100", "server_param2": "0"},
        letters, replies, {"999"},
    )
    assert plan is None and "p2=0 exact option not derivable" in problem and "14001" in problem, (plan, problem)
    plan, problem = fw._resolve_letter_wait_action(
        "a_undelivered", {"server_target_type": 41, "server_param1": "100", "server_param2": "14001"},
        letters, replies, {"888"},
    )
    assert plan is None and "not delivered" in problem and "999" in problem, (plan, problem)
    plan, problem = fw._resolve_letter_wait_action(
        "a_read_undelivered", {"server_target_type": 50, "server_param1": "100"},
        letters, replies, {"888"},
    )
    assert plan is None and "type50" in problem and "not delivered" in problem, (plan, problem)
    plan, problem = fw._resolve_letter_wait_action(
        "a_missing_option", {"server_target_type": 41, "server_param1": "100", "server_param2": "0"},
        {}, {}, {"999"},
    )
    assert plan is None and "missing from p_letters" in problem, (plan, problem)

    # Event=3 trigger fixture planning is limited to an explicit proved mapping.
    # An unproved (target, letter) pair must fail closed to the exact deferral
    # even when the authored trigger row is playable; no first-of-many guess.
    tasks_ok = {"999": {"task_type": 1, "steps": ["s1"]}}
    seq = [("w50", {"server_target_type": 50, "server_param1": "100"})]
    plans, problem = fw.plan_letter_waits("target", seq, [], letters, replies, tasks=tasks_ok)
    assert plans == {} and "type50" in problem and "not delivered" in problem, (plans, problem)
    # Explicit mapping attaches the mapped trigger and labels the fixture.
    plans, problem = fw.plan_letter_waits(
        "target", seq, [], letters, replies, tasks=tasks_ok,
        event3_fixture_map={("target", 100): "999"},
    )
    assert problem is None and plans["w50"]["delivery_trigger_task"] == 999, (plans, problem)
    assert plans["w50"]["delivery_trigger_fixture"] == fw.EVENT3_TRIGGER_FIXTURE_KIND, plans
    # Disabled activation never attaches a trigger, mapped or not.
    plans, problem = fw.plan_letter_waits(
        "target", seq, [], letters, replies, tasks=tasks_ok,
        activate_event3_triggers=False, event3_fixture_map={("target", 100): "999"},
    )
    assert plans == {} and "type50" in problem and "not delivered" in problem, (plans, problem)
    # Mapping to a non-playable or non-authored trigger fails closed.
    plans, problem = fw.plan_letter_waits(
        "target", seq, [], letters, replies, tasks={"999": {"task_type": 5, "steps": ["s1"]}},
        event3_fixture_map={("target", 100): "999"},
    )
    assert plans == {} and "type50" in problem and "not delivered" in problem, (plans, problem)
    plans, problem = fw.plan_letter_waits(
        "target", seq, [], letters, replies, tasks={"999": {"task_type": 1, "steps": []}},
        event3_fixture_map={("target", 100): "999"},
    )
    assert plans == {} and "type50" in problem and "not delivered" in problem, (plans, problem)
    plans, problem = fw.plan_letter_waits(
        "target", seq, [], letters, replies, tasks=tasks_ok,
        event3_fixture_map={("target", 100): "998"},
    )
    assert plans == {} and "type50" in problem and "not delivered" in problem, (plans, problem)
    # Multiple playable authored trigger candidates are ambiguous: never guess
    # the first of many, even with a mapping naming one of them.
    letters_multi = {
        "100": {"ID": 100, "Event": 3, "TriggerIntArgs": [1, 999, 998], "ReplyTemp": 14},
    }
    tasks_multi = {
        "999": {"task_type": 1, "steps": ["s1"]},
        "998": {"task_type": 2, "steps": ["s2"]},
    }
    plans, problem = fw.plan_letter_waits(
        "target", seq, [], letters_multi, replies, tasks=tasks_multi,
        event3_fixture_map={("target", 100): "999"},
    )
    assert plans == {} and "type50" in problem and "not delivered" in problem, (plans, problem)
    # The default production mapping is exactly the proved 21001/31150092/11010 triple.
    assert fw.PROVED_EVENT3_TRIGGER_FIXTURES == {("21001", 31150092): "11010"}, fw.PROVED_EVENT3_TRIGGER_FIXTURES


def static_data_guards(data_dir):
    gameplay = json.loads((data_dir / "gameplay.json").read_text())
    doc = json.loads((data_dir / "tasks.json").read_text())
    tasks, steps, acts = doc["tasks"], doc["steps"], doc["actions"]
    letter = ((gameplay.get("p_letters") or {}).get("rows") or {}).get("31150092")
    assert isinstance(letter, dict), f"31150092 missing from p_letters: {letter}"
    assert int(letter.get("Event") or 0) == 3, letter
    assert [int(x) for x in (letter.get("TriggerIntArgs") or [])] == [1, 11010], letter
    action_ids = [
        str(aid) for sid in tasks["21001"]["steps"]
        for aid in (steps.get(str(sid)) or {}).get("actions", [])
    ]
    assert "2100100200" in action_ids and "2100100100" in action_ids, action_ids[:5]
    ad = acts["2100100200"]
    assert int(ad.get("server_target_type") or 0) == 50 and str(ad.get("server_param1")) == "31150092", ad
    assert int(acts["2100100100"].get("server_target_type") or 0) == 0, acts["2100100100"]
    assert len(tasks["21001"]["steps"]) == 84 and tasks["21001"]["steps"][:3] == [
        "21001001", "21001002", "21001003"
    ], tasks["21001"]["steps"][:4]
    # 11010 is not reachable through 21001's authored type20 prerequisites.
    seen = set()
    stack = ["21001"]
    while stack:
        cur = stack.pop()
        for sid in (tasks.get(cur) or {}).get("steps", []):
            for aid in (steps.get(str(sid)) or {}).get("actions", []):
                x = acts.get(str(aid)) or {}
                if int(x.get("server_target_type") or 0) == 20:
                    p = str(x.get("server_param1") or "").strip()
                    if p and p not in seen:
                        seen.add(p)
                        stack.append(p)
    assert "11010" not in seen, seen
    assert "11010" in [str(x) for x in tasks["99991"].get("next") or []], tasks["99991"].get("next")
    assert "21001" in [str(x) for x in tasks["11017"].get("next") or []], tasks["11017"].get("next")
    successors = [str(x) for x in tasks["11017"].get("next") or []]
    assert successors[0] == "99993" and successors.index("21001") > 0, successors
    trigger_task = tasks["11010"]
    assert int(trigger_task.get("task_type", 1)) in (1, 2) and trigger_task.get("steps"), trigger_task.keys()
    assert int(tasks["99993"].get("task_type", 1)) == 1 and tasks["99993"].get("steps"), tasks["99993"].keys()
    assert int(tasks["21001"].get("task_type", 1)) == 1 and tasks["21001"].get("steps"), tasks["21001"].keys()
    # The proved automatic trigger mapping is exactly 21001/31150092/11010 and
    # 11010 is the unique authored playable trigger in 31150092's TriggerIntArgs.
    playable_triggers = []
    for x in letter.get("TriggerIntArgs") or []:
        row = tasks.get(str(x))
        if isinstance(row, dict) and int(row.get("task_type", 1)) in (1, 2) and row.get("steps"):
            playable_triggers.append(int(x))
    assert playable_triggers == [11010], playable_triggers
    assert fw.PROVED_EVENT3_TRIGGER_FIXTURES == {("21001", 31150092): "11010"}, (
        fw.PROVED_EVENT3_TRIGGER_FIXTURES
    )
    letters_rows, reply_rows = fw.load_letter_tables(data_dir)
    seq = [
        (str(aid), acts[str(aid)]) for sid in tasks["21001"]["steps"]
        for aid in (steps.get(str(sid)) or {}).get("actions", []) if str(aid) in acts
    ]
    plans, problem = fw.plan_letter_waits(
        "21001", seq, [], letters_rows, reply_rows, tasks=tasks
    )
    assert problem is None and plans["2100100200"]["delivery_trigger_task"] == 11010, (plans, problem)
    # Unproved synthetic pair (same letter, different target task) must defer,
    # proving the mapping is scoped to target 21001 rather than the letter alone.
    plans, problem = fw.plan_letter_waits(
        "99993", [("w50", {"server_target_type": 50, "server_param1": "31150092"})],
        [], letters_rows, reply_rows, tasks=tasks,
    )
    assert plans == {} and "not delivered" in problem, (plans, problem)


def seed_contract_guard():
    with tempfile.TemporaryDirectory(prefix="qdriver-21001-seed-") as td:
        data_dir = Path(td)
        acct = "qaudseed21001"
        specs = [{
            "task_id": "11010", "task_type": 1, "step_idx": 0,
            "letter_id": 31150092, "action_id": "2100100200",
        }]
        conflict, prov = fw.seed(data_dir, acct, "21001", 1, [], {}, {}, trigger_tasks=specs)
        assert conflict is None, conflict
        files = sorted(p.name for p in data_dir.iterdir())
        assert files == sorted([f"progress_{acct}.json", f"prog_{acct}.json"]), files
        assert not any(name.startswith("story_letters_") for name in files), files
        prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
        assert prog.get("letters_replied") == [], prog.get("letters_replied")
        assert not (prog.get("letters_read") or []), prog.get("letters_read")
        assert prog.get("completed_tasks") == [], prog.get("completed_tasks")
        side = (prog.get("side_tasks") or {}).get("11010") or {}
        assert int(side.get("step_idx", -1)) == 0 and side.get("finished") == [] and side.get("progress") == [], side
        progress = json.loads((data_dir / f"progress_{acct}.json").read_text())
        task = progress.get("task") or {}
        assert task.get("task_id") == 21001 and task.get("step_idx") == 0, task
        writes = prov.get("fixture_writes") or []
        assert len(writes) == 1, writes
        w = writes[0]
        assert w.get("kind") == fw.EVENT3_TRIGGER_FIXTURE_KIND and w.get("completion_affecting") is True, w
        detail = w.get("detail") or {}
        assert str(detail.get("task_id")) == "11010" and detail.get("letter_id") == 31150092, w
        assert str(detail.get("action_id")) == "2100100200", w
        assert w.get("file") == f"prog_{acct}.json", w
        cls = fw._fixture_classification(prov)
        assert cls["verification_category"] == "seeded_prerequisite" and cls["fixture_assisted"] is True, cls
        assert cls["completion_fixture_kinds"] == [fw.EVENT3_TRIGGER_FIXTURE_KIND], cls
        assert cls["setup_fixture_kinds"] == [], cls
        assert cls["seeded_prerequisites"] == ["event3_trigger_task:11010"], cls
        baseline = prov.get("baseline_defaults") or {}
        assert baseline.get("letters_replied_default") == [], baseline
        assert baseline.get("letters_read_default") == [], baseline
        assert baseline.get("completed_tasks_default") == [], baseline
        assert baseline.get("trigger_tasks_activated") == ["11010"], baseline
        assert "11010" in (baseline.get("side_tasks_activated") or []), baseline
        assert prov.get("completion_affecting") is True and prov.get("setup_only") is False, prov
        assert [str(a) for a in (prov.get("isolation") or {}).get("files_written") or []] == [
            f"progress_{acct}.json", f"prog_{acct}.json"
        ], prov.get("isolation")


def negative_unrelated_read_guard(port, data_dir, tools_exe):
    """23003 for another real delivered letter must not satisfy 2100100200."""
    acct = f"qaudunrel{os.getpid() % 100000}{int(time.time()) % 100000}"
    rp = fw.Replay(port, tools_exe, data_dir)
    trigger_specs = [{
        "task_id": "11010", "task_type": 1, "step_idx": 0,
        "letter_id": 31150092, "action_id": "2100100200",
    }]
    side_seed = {
        "111001": {
            "task_id": 111001, "task_type": 1, "step_idx": 0,
            "progress": [], "finished": [], "subquest": False,
        }
    }
    try:
        conflict, prov = fw.seed(
            data_dir, acct, "21001", 1, [], side_seed, {}, trigger_tasks=trigger_specs
        )
        assert conflict is None, conflict
        login = fw.base.login(acct)
        rows = rp.run(acct, login)
        delivered = fw._letter_23002_ids(rows)
        assert 31150092 in delivered and 31150009 in delivered, (
            f"expected real 23002 for both 31150092 and 31150009, got {delivered}"
        )
        action_req = (10303, fw.fv(1, 2100100100) + fw.fv(2, 1) + fw.fv(3, 1))
        rows = rp.run(acct, login + [action_req])
        task = json.loads((data_dir / f"progress_{acct}.json").read_text()).get("task") or {}
        assert task.get("task_id") == 21001 and task.get("step_idx") == 1, task
        before = task
        rows = rp.run(acct, login + [(23003, fw.fv(1, 31150009))])
        row = rows[len(login)] if len(rows) > len(login) else None
        reps = fw.base.replies_of(row, 23004) if row else []
        assert reps and (fw.base.get_var(reps[0], 1) or 0) == 0, [b.hex() for b in reps]
        assert fw.base.get_var(reps[0], 2) == 31150009, [b.hex() for b in reps]
        upds = [u for r in rows for u in fw.base.task_updates(r)]
        assert not any(int(t) == 21001 and u != 3 for t, s, u in upds if t is not None), upds
        after = json.loads((data_dir / f"progress_{acct}.json").read_text()).get("task") or {}
        assert after == before, (before, after)
        prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
        assert 31150009 in (prog.get("letters_read") or []), prog.get("letters_read")
        assert 31150092 not in (prog.get("letters_read") or []), prog.get("letters_read")
    finally:
        fw.cleanup_account(data_dir, acct)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41510, help="gateway port of the isolated test server")
    ap.add_argument("--http-port", type=int, default=8510, help="HTTP directory port of the isolated test server")
    ap.add_argument("--data-dir", default=str(ROOT / "data"), help="TINSLEY_DATA_DIR of the isolated test server")
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    ap.add_argument("--framework", default=str(HERE / "quest_progression_framework.py"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    if not (data_dir / "tasks.json").exists():
        raise SystemExit(f"data dir missing tasks.json: {data_dir}")
    tools_exe = Path(args.tools_exe)
    if not tools_exe.exists():
        raise SystemExit(f"tinsley-tools replay binary missing: {tools_exe}")

    synthetic_guards()
    static_data_guards(data_dir)
    seed_contract_guard()

    out_dir = Path(tempfile.mkdtemp(prefix="qdriver-letter-"))
    failures = []
    try:
        def expect(task, wait_type, action, letter, option, cmd, completion_kinds=None,
                   setup_contains=None, type20_contains=None):
            try:
                row = run_task(args.framework, args.port, data_dir, tools_exe, task, out_dir)
                assert_passed(row, task, action, wait_type, letter, option, cmd)
                w = wait_for(row, action)
                if completion_kinds is not None:
                    actual = row.get("completion_fixture_kinds") or []
                    for kind in completion_kinds:
                        if kind not in actual:
                            raise AssertionError(f"task {task}: preserved completion fixture kind missing: {kind} not in {actual}")
                if setup_contains is not None:
                    actual = row.get("setup_fixture_kinds") or []
                    if setup_contains not in actual:
                        raise AssertionError(f"task {task}: setup fixture kind {setup_contains} missing: {actual}")
                if type20_contains is not None:
                    if type20_contains not in (row.get("type20_deps") or []):
                        raise AssertionError(f"task {task}: type20 dependency {type20_contains} missing: {row.get('type20_deps')}")
                return row, w
            except Exception as e:
                failures.append(f"{task}: {e}")
                return None, None

        # Type41 p2=0 unique authored option 46001, no completion fixtures.
        row, w = expect("111001", 41, "11100100101", 31150009, 46001, 23005)
        if row is not None:
            if row.get("completion_fixture_kinds") != [] or row.get("fixture_writes") != []:
                failures.append(f"111001: unexpected seed fixture writes: {row.get('fixture_writes')}")
            if row.get("verification_category") != "natural_driver":
                failures.append(f"111001: expected natural_driver, got {row.get('verification_category')}")

        # Type20 prerequisite 111001 must finish through its own real 23005 reply.
        row, w = expect("111002", 41, "11100100101", 31150009, 46001, 23005,
                        setup_contains="active_side_task_activation", type20_contains="111001")
        if row is not None:
            if row.get("completion_fixture_kinds") != []:
                failures.append(f"111002: unexpected completion fixtures: {row.get('completion_fixture_kinds')}")
            if (row.get("side_actions") or 0) < 1:
                failures.append(f"111002: side letter reply was not counted as a side action: {row.get('side_actions')}")

        # Type41 explicit authored options.
        expect("111005", 41, "11100500101", 31150058, 20001, 23005)
        expect("41002", 41, "4100200900", 31150008, 6001, 23005)
        expect("41005", 41, "4100500900", 31150007, 5001, 23005)
        expect("111014", 41, "11101400101", 31150074, 28001, 23005,
               setup_contains="active_side_task_activation", type20_contains="111019")

        # Type41 plus preserved unrelated type26 completion fixture provenance.
        row, _ = expect("111008", 41, "11100800200", 31150066, 24001, 23005,
                        completion_kinds=["pre_seeded_world_time_type26"])
        if row is not None and row.get("completion_fixture_kinds") != ["pre_seeded_world_time_type26"]:
            failures.append(f"111008: unexpected completion fixture kinds: {row.get('completion_fixture_kinds')}")

        # Type50 reads via 23003; existing type26 completion fixture stays recorded.
        row, _ = expect("111004", 50, "11100400200", 31150056, None, 23003,
                        completion_kinds=["pre_seeded_world_time_type26"])
        if row is not None and row.get("completion_fixture_kinds") != ["pre_seeded_world_time_type26"]:
            failures.append(f"111004: unexpected completion fixture kinds: {row.get('completion_fixture_kinds')}")
        row, _ = expect("111017", 50, "11101700101", 31150078, None, 23003,
                        completion_kinds=["pre_seeded_world_time_type26"])
        if row is not None and row.get("completion_fixture_kinds") != ["pre_seeded_world_time_type26"]:
            failures.append(f"111017: unexpected completion fixture kinds: {row.get('completion_fixture_kinds')}")

        # Type50 side task 80801 with side prerequisite 80802; preserve existing fixtures.
        expect("80801", 50, "8080100200", 31150091, None, 23003,
               completion_kinds=["pre_owned_clue_type17", "pre_finished_case_stage_type18"],
               setup_contains="active_side_task_activation", type20_contains="80802")

        # 21001: Event=3 trigger task 11010 is an authored predecessor outside the
        # active set. It is activated at step 0 as an explicit completion-affecting
        # fixture (never setup-only/natural); the real 23002 delivery and 23003
        # read still drive the wait and the task finishes/persists/reconnects.
        try:
            row = run_task(args.framework, args.port, data_dir, tools_exe, "21001", out_dir)
            if row.get("status") != "passed":
                raise AssertionError(
                    f"21001: expected passed, got {row.get('status')}: {row.get('errors')} / {row.get('reason')}"
                )
            if not (row.get("finish") and row.get("persisted_finish")):
                raise AssertionError(f"21001: finish not observed/persisted: {row}")
            if row.get("reconnect_checked") is not True or row.get("reconnect_unchanged") is not True:
                raise AssertionError(
                    f"21001: reconnect check missing/failed: checked={row.get('reconnect_checked')} "
                    f"unchanged={row.get('reconnect_unchanged')}"
                )
            if row.get("reconnect_duplicate_finish") is not False:
                raise AssertionError(f"21001: reconnect duplicated finish: {row.get('reconnect_duplicate_finish')}")
            w = wait_for(row, "2100100200")
            if (w.get("wait_type"), w.get("letter_id"), w.get("option_id"), w.get("request_cmd")) != (
                50, 31150092, None, 23003
            ):
                raise AssertionError(f"21001: wrong letter wait identity: {w}")
            if w.get("delivered_23002") is not True:
                raise AssertionError(f"21001: target letter not delivered (23002): {w}")
            if 31150092 not in (row.get("letter_23002_login_ids") or []):
                raise AssertionError(
                    f"21001: login 23002 for 31150092 not observed: {row.get('letter_23002_login_ids')}"
                )
            if str(w.get("delivery_trigger_task")) != "11010":
                raise AssertionError(f"21001: trigger bridge task missing on wait: {w}")
            if w.get("delivery_trigger_fixture") != fw.EVENT3_TRIGGER_FIXTURE_KIND:
                raise AssertionError(f"21001: trigger bridge fixture kind missing on wait: {w}")
            ev = w.get("evidence") or {}
            if ev.get("reply_cmd") != 23004 or ev.get("reply_result") != 0 or ev.get("reply_letter_id") != 31150092:
                raise AssertionError(f"21001: 23003/23004 reply evidence wrong: {ev}")
            if ev.get("progress_echo_for_action") is not True:
                raise AssertionError(f"21001: missing 10304 progress echo for 2100100200: {ev}")
            if ev.get("next_step_id") != "21001003" or ev.get("stepped_to_next") is not True:
                raise AssertionError(f"21001: 10302 step advance to 21001003 missing: {ev}")
            if row.get("delivery_trigger_tasks") != ["11010"] or row.get("delivery_trigger_fixture_kind") != fw.EVENT3_TRIGGER_FIXTURE_KIND:
                raise AssertionError(f"21001: trigger bridge result fields wrong: {row.get('delivery_trigger_tasks')}")
            # Explicitly completion-affecting fixture: never natural/setup-only.
            if row.get("verification_category") != "seeded_prerequisite" or row.get("fixture_assisted") is not True:
                raise AssertionError(
                    f"21001: not labeled fixture-assisted: category={row.get('verification_category')} "
                    f"fixture_assisted={row.get('fixture_assisted')}"
                )
            if row.get("completion_fixture_kinds") != [fw.EVENT3_TRIGGER_FIXTURE_KIND]:
                raise AssertionError(f"21001: unexpected completion kinds: {row.get('completion_fixture_kinds')}")
            if row.get("seeded_prerequisites") != ["event3_trigger_task:11010"]:
                raise AssertionError(f"21001: unexpected seeded prerequisites: {row.get('seeded_prerequisites')}")
            if row.get("setup_fixture_kinds") != []:
                raise AssertionError(f"21001: trigger activation must not be setup-only: {row.get('setup_fixture_kinds')}")
            writes = row.get("fixture_writes") or []
            if len(writes) != 1:
                raise AssertionError(f"21001: expected exactly one trigger fixture write: {writes}")
            tw = writes[0]
            if tw.get("kind") != fw.EVENT3_TRIGGER_FIXTURE_KIND or tw.get("completion_affecting") is not True:
                raise AssertionError(f"21001: trigger fixture write not completion-affecting: {tw}")
            detail = tw.get("detail") or {}
            if (str(detail.get("task_id")) != "11010" or detail.get("letter_id") != 31150092
                    or str(detail.get("action_id")) != "2100100200"):
                raise AssertionError(f"21001: trigger fixture detail mismatch: {tw}")
            for forbidden in ("pre_seeded_letter_reply_type41", "pre_seeded_completed_task_type54"):
                if forbidden in (row.get("completion_fixture_kinds") or []):
                    raise AssertionError(f"21001: forbidden fixture kind {forbidden}")
            prov = row.get("fixture_provenance") or {}
            isolates = (prov.get("isolation") or {}).get("files_written") or []
            if len(isolates) != 2 or any("story_letters" in str(x) for x in isolates):
                raise AssertionError(f"21001: seed touched unexpected files: {isolates}")
            baseline = prov.get("baseline_defaults") or {}
            if baseline.get("letters_replied_default") != [] or baseline.get("letters_read_default") != []:
                raise AssertionError(f"21001: letter state baseline not clean: {baseline}")
            if baseline.get("completed_tasks_default") != []:
                raise AssertionError(f"21001: completed_tasks baseline not clean: {baseline}")
            if ("11010" not in (baseline.get("side_tasks_activated") or [])
                    or (baseline.get("trigger_tasks_activated") or []) != ["11010"]):
                raise AssertionError(f"21001: side-task activation baseline missing trigger: {baseline}")
            if prov.get("completion_affecting") is not True or prov.get("setup_only") is not False:
                raise AssertionError(f"21001: provenance flags contradict trigger fixture: {prov}")
        except Exception as e:
            failures.append(f"21001: {e}")

        # Negative guard: without activation, 21001 still defers with exact reason.
        try:
            row = run_task(
                args.framework, args.port, data_dir, tools_exe, "21001", out_dir,
                extra_args=["--no-letter-trigger-activation"],
            )
            expected_reason = ("action 2100100200 type50 letter 31150092 not delivered: "
                               "Event=3 TriggerIntArgs [1, 11010] matches no active task ['21001']")
            if row.get("status") != "not_drivable":
                failures.append(f"21001-no-trigger: expected not_drivable, got {row.get('status')}: {row}")
            elif row.get("reason") != expected_reason:
                failures.append(
                    f"21001-no-trigger: exact deferral reason mismatch: {row.get('reason')!r} != {expected_reason!r}"
                )
            elif row.get("letter_waits"):
                failures.append(
                    f"21001-no-trigger: undelivered read must not emit letter messages: {row.get('letter_waits')}"
                )
        except Exception as e:
            failures.append(f"21001-no-trigger: {e}")

        # Negative server guard: reading another delivered letter cannot satisfy 2100100200.
        try:
            negative_unrelated_read_guard(args.port, data_dir, tools_exe)
        except Exception as e:
            failures.append(f"21001-unrelated-read: {e}")

        # Unrelated compatibility gate unchanged for type27.
        try:
            row = run_task(args.framework, args.port, data_dir, tools_exe, "41004", out_dir)
            if row.get("status") != "not_eligible_for_client_driver" or "27" not in str(row.get("reason")):
                failures.append(f"41004: type27 gate changed: {row}")
        except Exception as e:
            failures.append(f"41004: {e}")
    finally:
        shutil.rmtree(out_dir, ignore_errors=True)

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print("PASS: general driver letter waits via real 23005 replies and 23003 reads with preserved fixture provenance and exact deferral reasons; 21001 passes only as labeled fixture-assisted with explicit completion-affecting 11010 trigger activation")


if __name__ == "__main__":
    main()

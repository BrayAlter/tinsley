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
  * 21001 (type50 letter 31150092, Event=3 trigger task 11010 not active):
    deferred not_drivable with the exact undelivered reason; no 23003 sent.
  * 41004 remains not_eligible_for_client_driver for unsupported type27.
  * Synthetic guards: p2=0 multi-option and undelivered rows return an exact
    deferral reason instead of inventing completion.

Usage:
  python tools/capture/test_quest_progression_letter_waits.py \\
      --port 41510 --data-dir <staged data> --tools-exe <staged tools>
"""

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import quest_progression_framework as fw  # noqa: E402


def run_task(framework, port, data_dir, tools_exe, task, out_dir):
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

        # 21001 letter is Event=3 triggered by ancestor 11010, not active task 21001.
        try:
            row = run_task(args.framework, args.port, data_dir, tools_exe, "21001", out_dir)
            expected_reason = ("action 2100100200 type50 letter 31150092 not delivered: "
                               "Event=3 TriggerIntArgs [1, 11010] matches no active task ['21001']")
            if row.get("status") != "not_drivable":
                failures.append(f"21001: expected not_drivable, got {row.get('status')}: {row}")
            elif row.get("reason") != expected_reason:
                failures.append(f"21001: exact deferral reason mismatch: {row.get('reason')!r} != {expected_reason!r}")
            elif row.get("letter_waits"):
                failures.append(f"21001: undelivered read must not emit letter messages: {row.get('letter_waits')}")
        except Exception as e:
            failures.append(f"21001: {e}")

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
    print("PASS: general driver letter waits via real 23005 replies and 23003 reads with preserved fixture provenance and exact deferral reasons")


if __name__ == "__main__":
    main()

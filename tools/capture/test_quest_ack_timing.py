#!/usr/bin/env python3
"""Focused regressions for bounded replay wait and action-specific 10304 matching.

Covers:
  * Replay keeps the historical 80 ms default for existing callers, accepts an
    explicit wait_ms, and passes it to tinsley-tools replay per request.
  * quest_progression_framework CLI defaults --replay-wait-ms to 80, accepts
    isolated-retest values in 300-350 ms, validates the bounded range, and
    threads the selected wait into Replay construction.
  * Generic and affinity 10304 checks match field-2 action identity to the
    requested action: a 10304 for another action (including a late frame that
    arrived on the next request's row) neither satisfies nor poisons the
    requested action, and special non-10304 flows keep their behavior.
  * Optional --live launches a private isolated loopback server from an
    allowlisted data stage and reruns the prior missing-ack rows with the
    bounded wait (default 350 ms). No shared listeners or real accounts.

Usage:
  python tools/capture/test_quest_ack_timing.py            # unit checks only
  python tools/capture/test_quest_ack_timing.py --live     # + isolated rerun
"""
import argparse
import contextlib
import io
import json
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_integrated_gameplay as base  # noqa: E402
import test_server_waits as sw  # noqa: E402
import quest_progression_framework as fw  # noqa: E402

fv = base.fv
PRIOR_MISSING_ACK_TASKS = ("21135", "31093", "41012", "80823", "80901", "80905")


def ack_body(action_id, result=None, task_type=1, progress=1):
    body = b""
    if result is not None:
        body += fv(1, result)
    body += fv(2, action_id) + fv(3, task_type) + fv(4, progress)
    return body


def row(*frames):
    return {"decoded": list(frames)}


def check_replay_wait_threading():
    with tempfile.TemporaryDirectory(prefix="ackwait-replay-") as td:
        data_dir = Path(td)
        seen = []

        def fake_run(cmd, **kwargs):
            seen.append(list(cmd))
            out = Path(cmd[cmd.index("--out") + 1])
            out.write_text(json.dumps({"i": 0, "req": 1, "replies": []}) + "\n")
            return subprocess.CompletedProcess(cmd, 0, "", "")

        with mock.patch.object(sw.subprocess, "run", side_effect=fake_run):
            default_rp = sw.Replay(40123, data_dir / "tools.exe", data_dir)
            assert default_rp.wait_ms == 80, default_rp.wait_ms
            rows = default_rp.run("acct-default", [(1, b"")])
            assert len(rows) == 1 and rows[0]["decoded"] == [], rows
            custom_rp = sw.Replay(40123, data_dir / "tools.exe", data_dir, wait_ms=350)
            custom_rp.run("acct-custom", [(1, b"")])
        waits = [cmd[cmd.index("--wait-ms") + 1] for cmd in seen]
        if waits != ["80", "350"]:
            raise AssertionError(f"replay --wait-ms values unexpected: {waits}")


def check_framework_cli_and_threading():
    parser = fw.build_arg_parser()
    assert parser.parse_args([]).replay_wait_ms == 80
    for value in ("20", "80", "300", "325", "350", "1000"):
        assert parser.parse_args(["--replay-wait-ms", value]).replay_wait_ms == int(value)
    for bad in ("19", "1001", "0", "-1", "abc"):
        try:
            with contextlib.redirect_stderr(io.StringIO()):
                parser.parse_args([f"--replay-wait-ms={bad}"])
        except SystemExit as e:
            if e.code != 2:
                raise AssertionError(f"--replay-wait-ms={bad} exited {e.code}, expected 2")
        else:
            raise AssertionError(f"--replay-wait-ms={bad} was accepted")

    for extra, expected_wait in (([], 80), (["--replay-wait-ms", "350"], 350)):
        with tempfile.TemporaryDirectory(prefix="ackwait-cli-") as td:
            captured = {}

            class FakeReplay:
                def __init__(self, port, tools_exe, data_dir, wait_ms=80):
                    captured["port"] = port
                    captured["tools_exe"] = Path(tools_exe)
                    captured["data_dir"] = Path(data_dir)
                    captured["wait_ms"] = wait_ms

            out_json = Path(td) / "out.json"
            out_md = Path(td) / "out.md"
            argv = [
                "quest_progression_framework.py",
                "--task", "41004",  # known not_eligible row; avoids any replay run
                "--out-json", str(out_json),
                "--out-md", str(out_md),
            ] + extra
            with mock.patch.object(fw, "Replay", FakeReplay), mock.patch.object(sys, "argv", argv):
                fw.main()
            if captured.get("wait_ms") != expected_wait:
                raise AssertionError(
                    f"framework did not thread replay wait {expected_wait}: {captured}")
            doc = json.loads(out_json.read_text())
            if not doc.get("results") or doc["results"][0].get("task_id") != "41004":
                raise AssertionError(f"unexpected framework result document: {doc}")


def check_action_identity_matching():
    # Field-2 action identity is authoritative, even if another action's 10304
    # appears first or on the same row.
    mixed = row(
        (10304, ack_body(222, result=1)),
        (10304, ack_body(111, result=0)),
    )
    assert len(fw._action_ack_replies(mixed, 111)) == 1
    assert fw._action_ack_replies(mixed, 999) == []
    assert fw._action_ack_result(mixed, 111) == 0
    assert fw._action_ack_result(mixed, 999) is None
    assert fw._action_ack_replies(None, 111) == []
    assert fw._action_ack_result(None, 111) is None

    # 10304 for a different action must not satisfy the requested action.
    errors, bad = [], []
    fw._check_meta_replies([row((10304, ack_body(222)))], 0, [("main", "t", 111)], errors, bad)
    if not any("action 111: missing 10304" in e for e in errors) or bad:
        raise AssertionError(f"wrong-action 10304 was accepted: errors={errors} bad={bad}")

    # Unrelated failing 10304 on the same row must not poison a matching success.
    errors, bad = [], []
    fw._check_meta_replies([mixed], 0, [("main", "t", 111)], errors, bad)
    if errors or bad:
        raise AssertionError(f"matching 10304 was poisoned by other action: errors={errors} bad={bad}")

    # Matching action with an error result is still reported.
    errors, bad = [], []
    fw._check_meta_replies(
        [row((10304, ack_body(111, result=1202)))], 0, [("main", "t", 111)], errors, bad)
    if errors != [] or bad != [("t", 111, 1202)]:
        raise AssertionError(f"matching error ack not reported: errors={errors} bad={bad}")

    # A late ack for action 111 landing on action 222's row satisfies neither
    # request: no silent reassignment and no manufactured success.
    rows = [row(), row((10304, ack_body(111)))]
    errors, bad = [], []
    fw._check_meta_replies(
        rows, 0, [("main", "t", 111), ("main", "t", 222)], errors, bad)
    if (not any("action 111: missing 10304" in e for e in errors)
            or not any("action 222: missing 10304" in e for e in errors)
            or bad):
        raise AssertionError(f"late frame was reassigned or accepted: {errors} {bad}")

    # Special no-ack / non-10304 flows retain their existing checks.
    errors, bad = [], []
    special_rows = [
        row((20013, fv(2, 420))),
        row((10403, fv(1, 0) + fv(2, 202))),
        row((23006, fv(1, 0) + fv(2, 31150007))),
        row((10304, ack_body(111))),
    ]
    fw._check_meta_replies(
        special_rows, 0,
        [("time", "t", 420), ("shop", "t", 202),
         ("reply", "t", 31150007), ("main", "t", 111)],
        errors, bad,
    )
    if errors or bad:
        raise AssertionError(f"special reply flows changed: {errors} {bad}")

    # Affinity session-D2 pre-gift/duplicate checks use the same action identity.
    pregift_wrong_only = row((10304, ack_body(4101200300, result=1)))
    if fw._action_ack_replies(pregift_wrong_only, 4101200301):
        raise AssertionError("pre-gift check accepted another action's 10304")
    if fw._action_ack_result(pregift_wrong_only, 4101200301) is not None:
        raise AssertionError("pre-gift result picked another action's 10304")
    blocked_row = row((10304, ack_body(4101200301, result=1202)))
    blocked_res = fw._action_ack_result(blocked_row, 4101200301)
    if not (fw._action_ack_replies(blocked_row, 4101200301)
            and blocked_res not in (None, 0, 1203)):
        raise AssertionError(f"pre-gift blocked result not detected: {blocked_res}")

    # Shared ack finder must locate the requested action's ack, not an earlier
    # other-action ack on the same or a previous row.
    find_rows = [row((10304, ack_body(222))), row((10304, ack_body(222, result=1)),
                                                   (10304, ack_body(111)))]
    frow, fack = fw._find_ack_row(find_rows, 0, 111)
    if frow is not find_rows[1] or fack != ack_body(111):
        raise AssertionError("_find_ack_row did not match requested action identity")


def check_live(args):
    import run_isolated_quest_sweep as sw
    server_exe = Path(args.server_exe)
    tools_exe = Path(args.tools_exe)
    source_data = Path(args.source_data)
    tasks = [t.strip() for t in args.tasks.split(",") if t.strip()]
    if not server_exe.is_file():
        raise SystemExit(f"server binary missing: {server_exe}")
    if not tools_exe.is_file():
        raise SystemExit(f"tools binary missing: {tools_exe}")
    work = Path(tempfile.mkdtemp(prefix="tinsley-acktiming-"))
    stage = sw.IsolatedStage(work, "ack-timing", source_data)
    failures = []
    try:
        stage.prepare()
        gate, http = sw.select_ports()
        stage.start(server_exe, gate, http)
        for tid in tasks:
            out_json = work / f"task-{tid}.json"
            out_md = work / f"task-{tid}.md"
            cmd = [
                sys.executable, str(HERE / "quest_progression_framework.py"),
                "--port", str(gate),
                "--data-dir", str(stage.data_dir),
                "--tools-exe", str(tools_exe),
                "--task", tid,
                "--replay-wait-ms", str(args.wait_ms),
                "--out-json", str(out_json),
                "--out-md", str(out_md),
            ]
            proc = subprocess.run(cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=900)
            if proc.returncode != 0:
                failures.append(
                    f"{tid}: framework rc={proc.returncode} "
                    f"stdout={proc.stdout[-500:]} stderr={proc.stderr[-500:]}")
                continue
            doc = json.loads(out_json.read_text())
            row0 = (doc.get("results") or [{}])[0]
            if row0.get("status") != "passed":
                failures.append(
                    f"{tid}: status={row0.get('status')} errors={row0.get('errors')} "
                    f"reason={row0.get('reason')}")
            else:
                print(f"live PASS {tid} wait_ms={args.wait_ms}")
    finally:
        stage.stop()
        if getattr(args, "keep_workdir", False):
            print(f"kept workdir: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)
    if failures:
        raise AssertionError("live prior missing-ack regressions failed:\n - " + "\n - ".join(failures))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--live", action="store_true", help="run isolated loopback prior missing-ack rows")
    ap.add_argument("--tasks", default=",".join(PRIOR_MISSING_ACK_TASKS))
    ap.add_argument("--wait-ms", type=int, default=350)
    ap.add_argument("--server-exe", default=str(ROOT / "target" / "release" / "tinsley-server.exe"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    ap.add_argument("--source-data", default=str(ROOT / "data"))
    ap.add_argument("--keep-workdir", action="store_true")
    args = ap.parse_args()
    if args.wait_ms < 300 or args.wait_ms > 350:
        raise SystemExit("focused live test uses bounded isolated wait 300-350 ms")

    check_replay_wait_threading()
    check_framework_cli_and_threading()
    check_action_identity_matching()
    print("PASS: replay wait threading, CLI bounds/default, and action-specific 10304 matching")
    if args.live:
        check_live(args)
        print(f"PASS: isolated prior missing-ack rows passed at --replay-wait-ms {args.wait_ms}: {args.tasks}")


if __name__ == "__main__":
    main()

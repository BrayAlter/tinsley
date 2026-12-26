#!/usr/bin/env python3
"""Regression: legacy tutorial first-single reconciliation on an isolated clone.

Seeds a clone of a protected checkpoint into the test data dir (never edits the
checkpoint), logs in through the normal 10015 path, and verifies that the
missing guaranteed first-pull character 1004 is reconciled once, task 11002
finishes with authored reward 600002 exactly once, successor 11003 activates,
and reconnect is idempotent.
"""
import argparse
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import test_integrated_gameplay as base  # noqa: E402
import test_server_waits as w  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=41100)
    ap.add_argument("--data-dir", required=True)
    ap.add_argument("--checkpoint", default=str(ROOT / "data/checkpoints/tester5_post_qa_20261226"))
    ap.add_argument("--tools-exe", default=str(ROOT / "target/release/tinsley-tools.exe"))
    args = ap.parse_args()
    data_dir = Path(args.data_dir)
    cp = Path(args.checkpoint)
    acct = f"itestt5rec{str(int(time.time()))[-6:]}"
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    for p in cp.glob("*"):
        if not p.is_file() or p.name == "manifest.json":
            continue
        dst = data_dir / p.name.replace("tester5", acct)
        raw = p.read_bytes()
        try:
            dst.write_text(raw.decode("utf-8").replace("tester5", acct), encoding="utf-8")
        except Exception:
            dst.write_bytes(raw)
    before_prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
    rp = w.Replay(args.port, Path(args.tools_exe), data_dir)
    rows = rp.run(acct, base.login(acct))
    task = json.loads((data_dir / f"progress_{acct}.json").read_text())["task"]
    prog = json.loads((data_dir / f"prog_{acct}.json").read_text())
    roster = json.loads((data_dir / f"progress_{acct}_chars.json").read_text())
    check(1004 in roster, f"reconciliation did not grant character 1004: {roster}")
    check(prog.get("tutorial_gacha_reconciled") is True, "reconciliation flag not persisted")
    check(task.get("task_id") == 11003, f"task 11002 did not finish to 11003: {task}")
    check(11002 in (prog.get("task_finish_claimed") or []), "11002 finish not recorded")
    check(prog.get("wallet", {}).get("1", 0) == before_prog.get("wallet", {}).get("1", 0) + 40000,
          f"11002 authored money reward mismatch: before={before_prog.get('wallet')} after={prog.get('wallet')}")
    check(any(tid == 11002 and ut == 2 for r in rows for tid, _s, ut in base.task_updates(r)),
          "no 11002 FINISH update in login frames")
    check("11003" in (prog.get("side_tasks") or {}) or task.get("task_id") == 11003,
          "successor 11003 not activated")
    # Reconnect must not grant the character or reward again.
    rp.run(acct, base.login(acct))
    prog2 = json.loads((data_dir / f"prog_{acct}.json").read_text())
    check(prog2.get("wallet") == prog.get("wallet"), "reconnect changed wallet")
    check(prog2.get("task_finish_claimed") == prog.get("task_finish_claimed"), "reconnect changed finish ledger")
    for p in data_dir.glob(f"*{acct}*"):
        try:
            p.unlink()
        except Exception:
            pass
    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        return 1
    print("PASS: tester5 clone first login reconciles 1004 once, finishes 11002 with +40000 money, activates 11003, reconnect idempotent")
    return 0


if __name__ == "__main__":
    sys.exit(main())

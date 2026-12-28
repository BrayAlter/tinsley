#!/usr/bin/env python3
"""Focused protocol regressions for quest lifecycle and tutorial gacha unlock.

Runs isolated accounts through the public progression framework:
- 11002: authored type1 action 1100205900 grants the 21100001 x1 pull cost via
  the live reward path; the driver sends a real 10720 pool 1001 single pull at
  the type3 ownership wait, emitting exactly one 1004 newcomer, finishing and
  persisting 11002 and starting 11003 naturally.
- 11026: nested side dependencies cascade through the bounded fixed-point sweep.
- 11009: side->main type20 dependency finalization across map transitions.
"""
import json, subprocess, sys, tempfile, pathlib
ROOT = pathlib.Path(__file__).resolve().parents[2]
FW = ROOT / "tools/capture/quest_progression_framework.py"

def run(port, task, out):
    subprocess.run([sys.executable, str(FW), "--port", str(port), "--task", str(task),
                    "--out-json", str(out), "--out-md", str(out) + ".md"], check=True, capture_output=True)
    return json.loads(out.read_text())["results"][0]

def main():
    port = 41000
    out = pathlib.Path(tempfile.gettempdir()) / "lifecycle_regressions"
    out.mkdir(exist_ok=True)
    r = run(port, 11002, out / "11002.json")
    assert r["status"] == "passed", r
    assert r["newcomer_chars"] == [1004] and r["newcomer_events"] == 1, r
    assert r["persisted_finish"] and r["finish"], r
    tp = r.get("tutorial_pull") or {}
    assert tp.get("driver") == "real_10720_pool1001_single", tp
    assert tp.get("grant_action") == "1100205900" and tp.get("wait_action") == "1100206101", tp
    assert (tp.get("pull_event") or {}).get("newcomer_1004") is True, tp
    assert tp.get("persisted_roster_1004_count") == 1, tp
    r = run(port, 11026, out / "11026.json")
    assert r["status"] == "passed" and "11024" in r.get("type20_deps", []), r
    r = run(port, 11009, out / "11009.json")
    assert r["status"] == "passed" and "11004" in r.get("type20_deps", []), r
    print("PASS tutorial 10720 pull newcomer/type3/persistence and nested side->main lifecycle regressions")
if __name__ == "__main__":
    main()

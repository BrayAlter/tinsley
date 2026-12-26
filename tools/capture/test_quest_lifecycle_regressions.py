#!/usr/bin/env python3
"""Focused protocol regressions for quest lifecycle and scripted character unlock.

Runs isolated accounts through the public progression framework:
- 11002: authored step-entry unlock emits exactly one 1004 newcomer, satisfies
  the type3 ownership wait, finishes and persists.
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
    r = run(port, 11026, out / "11026.json")
    assert r["status"] == "passed" and "11024" in r.get("type20_deps", []), r
    r = run(port, 11009, out / "11009.json")
    assert r["status"] == "passed" and "11004" in r.get("type20_deps", []), r
    print("PASS scripted character unlock newcomer/type3/persistence and nested side->main lifecycle regressions")
if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Recorder soak test with synthetic replay traffic.

Runs authorized local synthetic login traffic through a recorder -> PS pair,
verifies every new capture file parses as JSONL, and samples process memory,
CPU and handle counts. Never touches protected accounts or live data when
pointed at an isolated data directory and alternate ports.
"""
import argparse
import glob
import json
import os
import re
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


def listener_pid(port):
    try:
        out = subprocess.run(["netstat", "-ano"], capture_output=True, text=True, timeout=15).stdout
    except Exception:
        return None
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 5 and parts[0].upper().startswith("TCP") and parts[3] == "LISTENING":
            if parts[1].endswith(f":{port}"):
                try:
                    return int(parts[4])
                except ValueError:
                    pass
    return None


def proc_metrics(pid):
    if not pid:
        return None
    ps = (
        f"$p=Get-Process -Id {pid} -ErrorAction SilentlyContinue;"
        "if($p){[pscustomobject]@{ws=$p.WorkingSet64;pm=$p.PrivateMemorySize64;"
        "cpu=$p.CPU;handles=$p.HandleCount;threads=$p.Threads.Count}|ConvertTo-Json -Compress}"
    )
    try:
        r = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True, timeout=20)
        t = r.stdout.strip()
        if t:
            return json.loads(t)
    except Exception:
        pass
    return None


def scan_capture(path):
    app = nonapp = bad = 0
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                if not line.startswith("{"):
                    if line.startswith("mitm #") or line.startswith("["):
                        continue
                    bad += 1
                    continue
                try:
                    e = json.loads(line)
                except Exception:
                    bad += 1
                    continue
                if e.get("kind") == "app":
                    app += 1
                else:
                    nonapp += 1
    except FileNotFoundError:
        return {"app": 0, "nonapp": 0, "bad": 0, "size": 0}
    return {"app": app, "nonapp": nonapp, "bad": bad, "size": os.path.getsize(path)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--duration", type=int, default=600)
    ap.add_argument("--recorder-port", type=int, default=40100)
    ap.add_argument("--ps-port", type=int, default=41100)
    ap.add_argument("--data-dir", required=True)
    ap.add_argument("--tools-exe", default=str(ROOT / "target" / "release" / "tinsley-tools.exe"))
    ap.add_argument("--out", default=str(ROOT / "docs" / "recorder-soak-results.json"))
    ap.add_argument("--interval", type=float, default=2.0)
    args = ap.parse_args()
    data = Path(args.data_dir)
    logs = data / "logs"
    logs.mkdir(parents=True, exist_ok=True)
    start = time.time()
    end = start + args.duration
    rec_pid = listener_pid(args.recorder_port)
    ps_pid = listener_pid(args.ps_port)
    print(f"start recorder_pid={rec_pid} ps_pid={ps_pid} duration={args.duration}s", flush=True)
    existing = set(str(p) for p in logs.glob("mitm-*.log"))
    baseline = {}
    for p in existing:
        try:
            baseline[p] = os.path.getsize(p)
        except OSError:
            pass
    samples = []
    cycles = 0
    failures = []
    stamp = str(int(time.time()))[-6:]
    last_sample = 0.0
    idx = 0
    rp = w.Replay(args.recorder_port, Path(args.tools_exe), data)
    while time.time() < end:
        idx += 1
        acct = f"itestsoak{stamp}{idx}"
        t0 = time.time()
        try:
            rows = rp.run(acct, base.login(acct))
            replies = sum(len(r.get("decoded") or []) for r in rows)
            if replies < 2:
                failures.append(f"cycle {idx}: only {replies} replies")
            cycles += 1
        except Exception as e:
            failures.append(f"cycle {idx}: {type(e).__name__}: {e}")
        finally:
            try:
                w.cleanup_account(data, acct)
            except Exception:
                pass
        now = time.time()
        if now - last_sample >= 10 or not samples:
            last_sample = now
            rec_pid = listener_pid(args.recorder_port) or rec_pid
            ps_pid = listener_pid(args.ps_port) or ps_pid
            samples.append({
                "t": round(now - start, 1),
                "cycles": cycles,
                "recorder": proc_metrics(rec_pid),
                "ps": proc_metrics(ps_pid),
            })
            print(json.dumps(samples[-1]), flush=True)
        sleep = args.interval - (time.time() - t0)
        if sleep > 0:
            time.sleep(sleep)
    # Capture integrity of all files touched during the soak.
    captures = []
    new_files = [p for p in logs.glob("mitm-*.log") if str(p) not in existing or p.stat().st_size != baseline.get(str(p), -1)]
    for p in sorted(new_files):
        st = scan_capture(p)
        st["file"] = p.name
        captures.append(st)
    rec_log = data / "recorder.log"
    rec_errors = 0
    if rec_log.exists():
        txt = rec_log.read_text(encoding="utf-8", errors="replace")
        rec_errors = len(re.findall(r"\bERROR\b|\bWARN\b", txt))
    rec_pid = listener_pid(args.recorder_port) or rec_pid
    ps_pid = listener_pid(args.ps_port) or ps_pid
    result = {
        "started_epoch": start,
        "duration_seconds": round(time.time() - start, 1),
        "cycles": cycles,
        "failures": failures[:50],
        "failure_count": len(failures),
        "captures_touched": len(captures),
        "captures_with_bad_json": sum(1 for c in captures if c["bad"]),
        "total_app_events": sum(c["app"] for c in captures),
        "captures": captures[:20],
        "samples": samples,
        "recorder_log_error_warn_lines": rec_errors,
        "final_recorder_pid": rec_pid,
        "final_ps_pid": ps_pid,
    }
    Path(args.out).write_text(json.dumps(result, indent=2), encoding="utf-8")
    print("SOAK_RESULT", json.dumps({k: result[k] for k in (
        "duration_seconds", "cycles", "failure_count", "captures_touched",
        "captures_with_bad_json", "total_app_events", "recorder_log_error_warn_lines")}), flush=True)


if __name__ == "__main__":
    main()

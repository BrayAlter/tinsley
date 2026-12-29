#!/usr/bin/env python3
"""Standard private-server deployment workflow.

Verifies required configuration, 16 gameplay datasets, resource manifest/local
package integrity, path backup, two-process ports, recorder preflight and
resource service before/after starting. Refuses to start on missing config.

Usage:
  python tools/capture/deploy_private.py --check
  python tools/capture/deploy_private.py --start
"""
import argparse
import ctypes
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def _ps_saved_dir() -> Path:
    raw = os.environ.get("TINSLEY_PS_SAVED_DIR")
    if not raw:
        print(
            "TINSLEY_PS_SAVED_DIR is required: set it to the patched private client Saved directory",
            file=sys.stderr,
        )
        raise SystemExit(2)
    return Path(raw).expanduser()


def _official_saved_dir() -> Path | None:
    raw = os.environ.get("TINSLEY_OFFICIAL_SAVED_DIR")
    return Path(raw).expanduser() if raw else None


MANIFEST = ROOT / "data/manifest.json"
SERVER_EXE = ROOT / "target/release/tinsley-server.exe"
DATA_DIR = ROOT / "data"
PORTS = {"ps_gate": 41000, "public_gate": 40000, "ps_http": 8080, "recorder_http": 18080}


def run(cmd, timeout=90):
    r = subprocess.run(cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=timeout)
    return r.returncode, (r.stdout + r.stderr).strip()


def listening(port):
    out = subprocess.run(["netstat", "-ano"], capture_output=True, text=True).stdout
    return any(line.split()[3] == "LISTENING" and line.split()[1].endswith(f":{port}")
               for line in out.splitlines() if len(line.split()) >= 5 and line.split()[0].upper().startswith("TCP"))


def kill_port(port):
    out = subprocess.run(["netstat", "-ano"], capture_output=True, text=True).stdout
    pids = set()
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 5 and parts[0].upper().startswith("TCP") and parts[3] == "LISTENING" and parts[1].endswith(f":{port}"):
            try:
                pids.add(int(parts[4]))
            except ValueError:
                pass
    for pid in pids:
        h = ctypes.windll.kernel32.OpenProcess(1, False, pid)
        if h:
            ctypes.windll.kernel32.TerminateProcess(h, 1)
            ctypes.windll.kernel32.CloseHandle(h)


def check_config():
    errs = []
    ps_saved = _ps_saved_dir()
    official_saved = _official_saved_dir()
    if not ps_saved.exists():
        errs.append(f"private Saved dir missing: {ps_saved}")
    if not MANIFEST.is_file():
        errs.append(f"manifest missing: {MANIFEST}")
    if not SERVER_EXE.is_file():
        errs.append(f"release binary missing: {SERVER_EXE} (run cargo build --release -p tinsley-server -p tinsley-tools)")
    if not (ps_saved / "_tinsley_backup/PersistentDownloadDir/Paks").is_dir():
        errs.append("private client package backup mirror missing; preserve _tinsley_backup")
    if official_saved is not None and official_saved.exists() and ps_saved.resolve() == official_saved.resolve():
        errs.append("refusing to use the official client Saved directory")
    if errs:
        print("DEPLOY CHECK FAILED:\n - " + "\n - ".join(errs), file=sys.stderr)
        raise SystemExit(2)
    rc, out = run([sys.executable, "tools/capture/validate_gameplay_data.py", str(DATA_DIR)])
    if rc != 0:
        print("DEPLOY CHECK FAILED: gameplay datasets invalid\n" + out, file=sys.stderr)
        raise SystemExit(2)
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))["Data"][0]
    fi = {x["filename"]: x["size"] for x in manifest.get("fileinfo", [])}
    paks = ps_saved / "PersistentDownloadDir/Paks"
    local = {f.name: f.stat().st_size for d in paks.iterdir() if d.is_dir() for f in d.iterdir() if f.is_file()} if paks.is_dir() else {}
    missing = sorted(set(fi) - set(local))
    extra = sorted(set(local) - set(fi))
    bad = sorted(k for k in fi if k in local and local[k] != fi[k])
    if missing or extra or bad:
        print(f"DEPLOY CHECK FAILED: resource files mismatch manifest (missing={len(missing)} extra={len(extra)} bad_size={len(bad)})", file=sys.stderr)
        raise SystemExit(2)
    backup = ps_saved / "_tinsley_backup/PersistentDownloadDir/Paks"
    backup_count = sum(1 for d in backup.iterdir() if d.is_dir() for f in d.iterdir() if f.is_file())
    if backup_count < len(fi):
        print(f"DEPLOY CHECK FAILED: package backup incomplete ({backup_count}/{len(fi)})", file=sys.stderr)
        raise SystemExit(2)
    print(f"CONFIG PASS: manifest ver={manifest.get('ver')} files={len(fi)} local={len(local)} backup={backup_count} datasets=16")


def check_runtime():
    errs = []
    for name, port in PORTS.items():
        if not listening(port):
            errs.append(f"{name} port {port} not listening")
    rc, out = run([sys.executable, "tools/capture/recording_preflight.py", "--mode", "prestart"])
    if rc != 0 or "PRESTART PASS" not in out:
        errs.append("recording preflight failed: " + out.splitlines()[-1] if out else "recording preflight failed")
    rc, out = run([sys.executable, "tools/capture/check_resource_service.py", "--http-port", str(PORTS["ps_http"])])
    if rc != 0 or "RESOURCE CHECK PASS" not in out:
        errs.append("resource check failed: " + (out.splitlines()[-1] if out else ""))
    if errs:
        print("DEPLOY RUNTIME CHECK FAILED:\n - " + "\n - ".join(errs), file=sys.stderr)
        raise SystemExit(2)
    print("RUNTIME PASS: " + out.splitlines()[-1] + "; PRESTART PASS; listeners=" + ",".join(str(p) for p in PORTS.values()))


def start():
    check_config()
    ps_saved = _ps_saved_dir()
    for port in PORTS.values():
        kill_port(port)
    time.sleep(1)
    base_env = os.environ.copy()
    base_env.update({
        "TINSLEY_DATA_DIR": str(DATA_DIR),
        "TINSLEY_MANIFEST": str(MANIFEST),
        "TINSLEY_SAVED_DIR": str(ps_saved),
        "TINSLEY_GATE_HOST": "127.0.0.1",
        "TINSLEY_PUBLIC_HOST": "127.0.0.1",
        "TINSLEY_HTTP_HOST": "127.0.0.1",
        "RUST_LOG": "info",
    })
    ps_env = dict(base_env, TINSLEY_GATE_PORT=str(PORTS["ps_gate"]), TINSLEY_PUBLIC_GATE_PORT=str(PORTS["public_gate"]), TINSLEY_HTTP_PORT=str(PORTS["ps_http"]))
    rec_env = dict(base_env, TINSLEY_GATE_FORWARD=f"127.0.0.1:{PORTS['ps_gate']}", TINSLEY_GATE_PORT=str(PORTS["public_gate"]), TINSLEY_HTTP_PORT=str(PORTS["recorder_http"]))
    ps_log = open(ROOT / "recon/server_ps.log", "wb")
    rec_log = open(ROOT / "data/recorder.log", "wb")
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    subprocess.Popen([str(SERVER_EXE)], cwd=str(ROOT), env=ps_env, stdout=ps_log, stderr=subprocess.STDOUT, creationflags=flags)
    time.sleep(1)
    subprocess.Popen([str(SERVER_EXE)], cwd=str(ROOT), env=rec_env, stdout=rec_log, stderr=subprocess.STDOUT, creationflags=flags)
    time.sleep(2.5)
    check_runtime()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--start", action="store_true")
    args = ap.parse_args()
    if args.start:
        start()
    else:
        check_config()
        check_runtime()


if __name__ == "__main__":
    main()

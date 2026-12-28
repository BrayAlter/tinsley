#!/usr/bin/env python3
"""Read-only PostgreSQL installation detection for guided local setup.

Used by the G2 development procedure and intended as the detection basis for
future Launcher packaging. It never starts, installs, connects to or modifies
a database, and never prints credentials.
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import shutil
import socket
import subprocess
import sys


def _run(args: list[str], timeout: float = 8.0) -> tuple[int, str]:
    try:
        p = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
        return p.returncode, (p.stdout + p.stderr).strip()
    except (OSError, subprocess.TimeoutExpired) as exc:
        return 127, str(exc)


def _port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.25):
            return True
    except OSError:
        return False


def detect() -> dict:
    checks: dict[str, object] = {}
    binaries = {name: shutil.which(name) for name in ("psql", "postgres", "pg_ctl", "initdb")}
    checks["path_binaries"] = {k: v for k, v in binaries.items() if v}
    checks["path_binary_names"] = sorted(k for k, v in binaries.items() if v)

    common_dirs = [
        pathlib.Path("C:/Program Files/PostgreSQL"),
        pathlib.Path("C:/Program Files (x86)/PostgreSQL"),
        pathlib.Path(os.environ.get("LOCALAPPDATA", "C:/Users/Default")) / "Programs/PostgreSQL",
    ]
    installs = []
    for base in common_dirs:
        if base.is_dir():
            for child in sorted(base.iterdir()):
                if child.is_dir():
                    installs.append(str(child))
    checks["common_install_dirs"] = installs

    services = []
    if os.name == "nt":
        rc, out = _run(["sc", "query", "state=", "all"], timeout=10.0)
        if rc == 0:
            for line in out.splitlines():
                line = line.strip()
                if line.upper().startswith("SERVICE_NAME:") and "postgres" in line.lower():
                    services.append(line.split(":", 1)[1].strip())
    checks["windows_services_matching_postgres"] = services

    processes = []
    if os.name == "nt":
        rc, out = _run(["tasklist", "/FO", "CSV", "/NH"], timeout=10.0)
        if rc == 0:
            for line in out.splitlines():
                low = line.lower()
                if "postgres" in low:
                    processes.append(line.split(",")[0].strip().strip('"'))
    checks["running_processes_matching_postgres"] = sorted(set(processes))

    ports = [5432, 5433, 5434, 5435, 55432]
    checks["loopback_ports_open"] = {
        str(p): True for p in ports if _port_open("127.0.0.1", p)
    }

    wsl = []
    if shutil.which("wsl"):
        rc, out = _run(["wsl", "-l", "-q"], timeout=8.0)
        if rc == 0:
            wsl = [line.strip("\x00 ").strip() for line in out.splitlines() if line.strip("\x00 ").strip()]
    checks["wsl_distributions"] = wsl

    detected = bool(
        checks["path_binaries"]
        or installs
        or services
        or processes
        or checks["loopback_ports_open"]
        or wsl
    )
    return {
        "schema_version": 1,
        "tool": "detect_postgres.py",
        "detected_existing_postgres": detected,
        "guidance": (
            "Existing PostgreSQL indicators found: inspect and connect to the existing instance; "
            "do not overwrite data directories, roles or databases."
            if detected
            else "No existing PostgreSQL detected: a user-local portable cluster may be initialized "
            "outside the repository with an explicit development data directory and loopback port."
        ),
        "checks": checks,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--json", action="store_true", help="emit JSON (default)")
    ap.parse_args()
    print(json.dumps(detect(), indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

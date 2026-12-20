"""Generate the client patch pak that points the client at the local server.

Reads the client's own Config/BaseVersion.ini and LogVerbosity.ini out of the
main project pak (needs the pak AES key), rewrites the URL/auth/log settings,
and packs the result as a legacy V11 pak that mounts last.

Environment (see tools/tinsley_env.py):
    TINSLEY_PROJECT_DIR   folder that contains Content/, Binaries/ and Saved/
    TINSLEY_PAK_PREFIX    prefix of the project's entries inside the paks
    TINSLEY_PAK_KEY       AES key of the main project pak (hex)

Usage:
    python tools/build_patch.py [--base-url http://127.0.0.1:8080]
"""
from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile

import tinsley_env as env

HERE = os.path.dirname(os.path.abspath(__file__))
REPAK = os.path.join(HERE, "bin", "repak.exe")
ROOT = os.path.join(HERE, "..")


def extract_file(pak: str, key: str, entry: str) -> bytes:
    r = subprocess.run([REPAK, "-a", key, "get", pak, entry], capture_output=True)
    if r.returncode != 0:
        raise SystemExit(f"repak get {entry} failed: {r.stderr.decode(errors='replace')[:300]}")
    return r.stdout


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base-url", default="http://127.0.0.1:8080")
    ap.add_argument("--out", default=os.path.join(ROOT, "clientpatch", "out", "tinsley-patch_P.pak"))
    args = ap.parse_args()

    if not env.PROJECT_DIR or not env.PAK_KEY:
        raise SystemExit("set TINSLEY_PROJECT_DIR and TINSLEY_PAK_KEY")
    pak = os.path.join(env.CONTENT_DIR, "Paks", "pakchunk0-Project-WindowsClient.pak")

    base = extract_file(pak, env.PAK_KEY, env.pak_entry("Content/Config/BaseVersion.ini")).decode("utf-8")
    logv = extract_file(pak, env.PAK_KEY, env.pak_entry("Content/Config/LogVerbosity.ini")).decode("utf-8")

    base = base.replace("IsAuth=True", "IsAuth=False")
    url = args.base_url.rstrip("/") + "/query_client_url"
    base = re.sub(r'ClientUrlQueryUrl(Test|Stable|Beta|Release|TestEA|StableEA|BetaEA|ReleaseEA)="[^"]*"',
                  rf'ClientUrlQueryUrl\1="{url}"', base)
    base = re.sub(r'(HotUpdateUrlTest|ServerUrlTest|AnnouncementUrlTest|GachaRecordUrlTest)="[^"]*"',
                  rf'\1="{args.base_url.rstrip("/")}"', base)
    logv = logv.replace("BlockSavedLogFile=True", "BlockSavedLogFile=False")

    with tempfile.TemporaryDirectory() as tmp:
        cfg = os.path.join(tmp, env.PAK_PREFIX, "Config") if env.PAK_PREFIX else os.path.join(tmp, "Config")
        os.makedirs(cfg, exist_ok=True)
        with open(os.path.join(cfg, "BaseVersion.ini"), "w", encoding="utf-8", newline="") as f:
            f.write(base)
        with open(os.path.join(cfg, "LogVerbosity.ini"), "w", encoding="utf-8", newline="") as f:
            f.write(logv)
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        r = subprocess.call([REPAK, "pack", tmp, args.out, "--version", "V11",
                             "--mount-point", "../../../", "--path-hash-seed", "12345678"])
    return r


if __name__ == "__main__":
    sys.exit(main())

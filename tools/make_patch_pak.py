"""Build a client patch pak (legacy V11 pak, mount point ../../../).

Usage:
    python tools/make_patch_pak.py <src_dir> <out.pak> [--seed HEX]

<src_dir> mirrors the client install root, e.g.:
    clientpatch/src/<project>/Config/BaseVersion.ini
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys

REPAK = os.path.join(os.path.dirname(__file__), "bin", "repak.exe")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("src_dir")
    ap.add_argument("out_pak")
    ap.add_argument("--seed", default="12345678")
    ap.add_argument("--version", default="V11")
    ap.add_argument("--mount-point", default="../../../")
    args = ap.parse_args()

    os.makedirs(os.path.dirname(os.path.abspath(args.out_pak)), exist_ok=True)
    cmd = [
        REPAK, "pack", args.src_dir, args.out_pak,
        "--version", args.version,
        "--mount-point", args.mount_point,
        "--path-hash-seed", args.seed,
    ]
    print(" ".join(cmd))
    return subprocess.call(cmd)


if __name__ == "__main__":
    sys.exit(main())

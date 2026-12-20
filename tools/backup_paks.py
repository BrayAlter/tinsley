"""Hardlink backup / restore for the downloaded package directory.

The client deletes any local package that does not match its hot-update
manifest before re-downloading it.  A hardlink mirror on the same volume costs
no extra disk space: if the client unlinks the original name, the data stays
alive under the backup name and can be restored instantly (no re-download).

Requires TINSLEY_PROJECT_DIR (or TINSLEY_SAVED_DIR), see tools/tinsley_env.py.

Usage:
    python tools/backup_paks.py backup     # mirror Paks/ into the backup dir
    python tools/backup_paks.py restore    # put missing files back
    python tools/backup_paks.py status
"""
from __future__ import annotations

import filecmp
import os
import shutil
import sys

import tinsley_env as env

SOURCES = {
    "PersistentDownloadDir/Paks": env.PAKS_DIR,
    "Paks/BaseResource": env.BASE_RESOURCE_DIR,
}
BACKUP = os.path.join(env.SAVED_DIR, "_tinsley_backup") if env.SAVED_DIR else ""


def iter_files(root: str):
    for dp, _dn, fn in os.walk(root):
        for f in fn:
            full = os.path.join(dp, f)
            yield os.path.relpath(full, root).replace("\\", "/"), full


def backup() -> int:
    if not env.SAVED_DIR:
        raise SystemExit("set TINSLEY_PROJECT_DIR or TINSLEY_SAVED_DIR")
    total = linked = skipped = 0
    for name, src in SOURCES.items():
        if not os.path.isdir(src):
            continue
        dst_root = os.path.join(BACKUP, name)
        for rel, full in iter_files(src):
            total += 1
            dst = os.path.join(dst_root, rel)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.exists(dst):
                try:
                    if os.path.samefile(full, dst) or filecmp.cmp(full, dst, shallow=True):
                        skipped += 1
                        continue
                except OSError:
                    pass
                os.remove(dst)
            try:
                os.link(full, dst)
            except OSError:
                shutil.copy2(full, dst)
            linked += 1
        print(f"{name}: mirrored into {dst_root}")
    print(f"backup: total={total} linked={linked} already={skipped}")
    return 0


def restore() -> int:
    if not env.SAVED_DIR:
        raise SystemExit("set TINSLEY_PROJECT_DIR or TINSLEY_SAVED_DIR")
    restored = present = 0
    for name, src in SOURCES.items():
        bak_root = os.path.join(BACKUP, name)
        if not os.path.isdir(bak_root):
            continue
        for rel, bak in iter_files(bak_root):
            dst = os.path.join(src, rel)
            if os.path.exists(dst):
                present += 1
                continue
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            try:
                os.link(bak, dst)
            except OSError:
                shutil.copy2(bak, dst)
            restored += 1
            print("restored", name, rel)
    print(f"restore: restored={restored} present={present}")
    return 0


def status() -> int:
    for name, src in SOURCES.items():
        bak_root = os.path.join(BACKUP, name) if BACKUP else ""
        have = sum(1 for _ in iter_files(src)) if src and os.path.isdir(src) else 0
        have_bak = sum(1 for _ in iter_files(bak_root)) if bak_root and os.path.isdir(bak_root) else 0
        print(f"{name}: live={have} backup={have_bak}")
    return 0


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "status"
    sys.exit({"backup": backup, "restore": restore, "status": status}.get(cmd, status)())

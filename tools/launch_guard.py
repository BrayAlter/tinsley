"""Safety guard for running the client against the private server.

Two things must hold whenever the client is launched with our config override:

1. ``Saved/FastCheckCache/fast_check_cache.json`` must not exist, otherwise the
   client validates local packages with a *sampled* xxh3-64 hash (whose
   algorithm we have not replicated) and deletes every large package that
   mismatches before re-downloading it.  Without the cache it falls back to a
   full MD5 check against the manifest we generated from the same files.
2. The manifest served by the HTTP directory server must list every file that
   is currently in ``PersistentDownloadDir/Paks`` (same names, same sizes);
   otherwise the client deletes the unlisted files as "extra".

Requires TINSLEY_PROJECT_DIR (or TINSLEY_SAVED_DIR), see tools/tinsley_env.py.
"""
from __future__ import annotations

import json
import os

import tinsley_env as env

ROOT = os.path.join(os.path.dirname(__file__), "..")
MANIFEST = os.path.join(ROOT, "data", "manifest.json")


def local_files() -> dict[str, int]:
    out = {}
    if not env.PAKS_DIR or not os.path.isdir(env.PAKS_DIR):
        return out
    for d in os.listdir(env.PAKS_DIR):
        dp = os.path.join(env.PAKS_DIR, d)
        if os.path.isdir(dp):
            for f in os.listdir(dp):
                fp = os.path.join(dp, f)
                if os.path.isfile(fp):
                    out[d + "/" + f] = os.path.getsize(fp)
    return out


def check_manifest() -> tuple[bool, str]:
    if not os.path.exists(MANIFEST):
        return False, "manifest.json missing (run tools/build_manifest.py)"
    data = json.load(open(MANIFEST))
    entry = data["Data"][0]
    listed = {e["filename"]: e["size"] for e in entry["fileinfo"]}
    zips = {}
    for z in entry["zipinfo"]:
        for p in z["paks"]:
            zips[p] = z["zip_name"]
    files = local_files()
    if len(files) != len(listed):
        return False, f"file count mismatch: local={len(files)} manifest={len(listed)}"
    for path, size in files.items():
        name = path.split("/", 1)[1]
        if name not in listed:
            return False, f"local file not in manifest: {path}"
        if listed[name] != size:
            return False, f"size mismatch: {path} local={size} manifest={listed[name]}"
        if name not in zips:
            return False, f"file not in any zipinfo: {name}"
    return True, f"ok ({len(files)} files)"


def guard_before_launch() -> tuple[bool, str]:
    if env.FAST_CACHE and os.path.exists(env.FAST_CACHE):
        os.remove(env.FAST_CACHE)
    ok, msg = check_manifest()
    return ok, msg


if __name__ == "__main__":
    print(guard_before_launch())

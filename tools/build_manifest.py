"""Build a hot-update manifest matching the local downloaded packages.

The client verifies every file in Saved/PersistentDownloadDir/Paks against the
manifest (and deletes files that are not listed), so the manifest is generated
from the files actually on disk: md5, size and xxh3-64 per file.

Output: data/manifest.json  (served at /1.0/Release/queryversionres)

Requires TINSLEY_PROJECT_DIR (or TINSLEY_SAVED_DIR), see tools/tinsley_env.py.
"""
from __future__ import annotations

import concurrent.futures
import hashlib
import json
import os
import sys
import time

import xxhash

import tinsley_env as env

PAKS = env.PAKS_DIR
ROOT = os.path.join(os.path.dirname(__file__), "..")
OUT = os.path.join(ROOT, "data", "manifest.json")
CACHE = os.path.join(ROOT, "recon", "file_hashes.json")
TARGET_VERSION = "1.0.1.16"


def hash_file(path: str):
    st = os.stat(path)
    md5 = hashlib.md5()
    x3 = xxhash.xxh3_64()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(8 << 20)
            if not chunk:
                break
            md5.update(chunk)
            x3.update(chunk)
    return path, st.st_size, md5.hexdigest(), x3.hexdigest(), int(st.st_mtime)


def main() -> int:
    if not PAKS or not os.path.isdir(PAKS):
        raise SystemExit("set TINSLEY_PROJECT_DIR or TINSLEY_SAVED_DIR")
    cache = {}
    if os.path.exists(CACHE):
        try:
            cache = json.load(open(CACHE))
        except Exception:
            cache = {}

    files = []
    for d in sorted(os.listdir(PAKS)):
        dp = os.path.join(PAKS, d)
        if not os.path.isdir(dp):
            continue
        for fn in sorted(os.listdir(dp)):
            fp = os.path.join(dp, fn)
            if os.path.isfile(fp):
                files.append((d, fn, fp))
    print(f"{len(files)} files in {len(set(f[0] for f in files))} package dirs", flush=True)

    todo = []
    for d, fn, fp in files:
        key = d + "/" + fn
        c = cache.get(key)
        st = os.stat(fp)
        if c and c[1] == st.st_size and c[4] == int(st.st_mtime):
            continue
        todo.append(fp)
    print(f"hashing {len(todo)} files ({sum(os.path.getsize(p) for p in todo)/1e9:.1f} GB)", flush=True)

    t0 = time.time()
    done = 0
    if todo:
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
            for path, size, md5, x3, mtime in ex.map(hash_file, todo):
                rel = os.path.relpath(path, PAKS).replace("\\", "/")
                cache[rel] = [os.path.basename(path), size, md5, x3, mtime]
                done += 1
                if done % 250 == 0:
                    print(f"  {done}/{len(todo)} {time.time()-t0:.0f}s", flush=True)
    os.makedirs(os.path.dirname(CACHE), exist_ok=True)
    json.dump(cache, open(CACHE, "w"))

    by_dir = {}
    n = 0
    for d, fn, fp in files:
        key = d + "/" + fn
        c = cache[key]
        entry = {
            "filename": fn,
            "path": "",
            "MD5": c[2],
            "full_md5": c[2],
            "size": c[1],
            "language": "",
            "hash": c[3],
            "id": n,
        }
        n += 1
        if "-base-" in fn.lower():
            entry["tag"] = "BaseResource"
        by_dir.setdefault(d, {"fileinfo": [], "paks": []})
        by_dir[d]["fileinfo"].append(entry)
        by_dir[d]["paks"].append(fn)

    fileinfo = []
    zipinfo = []
    for d in sorted(by_dir):
        info = by_dir[d]
        fileinfo.extend(info["fileinfo"])
        size = sum(e["size"] for e in info["fileinfo"])
        seed = "".join(e["full_md5"] for e in info["fileinfo"]).encode()
        zipinfo.append({
            "zip_name": d + ".zip",
            "path": f"private/{d}/{d}.zip",
            "version": TARGET_VERSION,
            "size": size,
            "full_md5": hashlib.md5(seed).hexdigest(),
            "paks": info["paks"],
        })

    data = {
        "ver": TARGET_VERSION,
        "addr": env.CDN_ADDR,
        "addrs": [env.CDN_ADDR],
        "enableAuth": False,
        "hot_update": True,
        "audit": False,
        "hasPreDownload": False,
        "totalsize": sum(e["size"] for e in fileinfo),
        "fileinfo": fileinfo,
        "zipinfo": zipinfo,
    }
    rsp = {"ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": [data]}
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    json.dump(rsp, open(OUT, "w"), separators=(",", ":"))
    print("wrote", OUT, "fileinfo", len(fileinfo), "zipinfo", len(zipinfo), flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())

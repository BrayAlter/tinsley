#!/usr/bin/env python3
"""Resource-service regression check for the private client's hot-update manifest.

Verifies:
- account-scoped queryversionres returns the configured manifest (HTTP 200, Data[0]);
- the server with TINSLEY_SAVED_DIR removes FastCheckCache/fast_check_cache.json
  before serving, preventing the sampled xxHash3 local check that deleted packages;
- every manifest file exists locally under PersistentDownloadDir/Paks with the
  declared size and every local file is covered by manifest zipinfo;
- a missing /private/*.zip still returns 404 (never a fabricated success).
"""
import argparse
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--http-port", type=int, default=8080)
    ap.add_argument("--saved-dir", default=os.environ.get("TINSLEY_PS_SAVED_DIR"))
    ap.add_argument("--manifest", default=str(ROOT / "data/manifest.json"))
    args = ap.parse_args()
    if not args.saved_dir:
        print(
            "--saved-dir or TINSLEY_PS_SAVED_DIR is required (patched private client Saved directory)",
            file=sys.stderr,
        )
        raise SystemExit(2)
    saved = Path(args.saved_dir).expanduser()
    manifest_path = Path(args.manifest)
    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    # Put a sentinel fast-check cache in place; the server must remove it while
    # serving the manifest when TINSLEY_SAVED_DIR is configured.
    cache_dir = saved / "FastCheckCache"
    cache = cache_dir / "fast_check_cache.json"
    cache_dir.mkdir(parents=True, exist_ok=True)
    cache.write_text('{"completed_version":"__tinsley_resource_check__"}', encoding="utf-8")

    q = urllib.parse.urlencode({
        "ver": "1.0.1.0", "env": "Release", "plat": "Win64", "region": "glb_release",
        "platform": "windows_oversea_release", "udid": "tinsley-check", "uuid": "HotUpdate_User",
    })
    url = f"http://127.0.0.1:{args.http_port}/1.0/Release/queryversionres?{q}"
    try:
        with urllib.request.urlopen(url, timeout=10) as r:
            code = r.status
            body = json.loads(r.read().decode("utf-8"))
    except Exception as e:
        print(f"FAIL: queryversionres request failed: {e}", file=sys.stderr)
        raise SystemExit(1)
    check(code == 200, f"queryversionres HTTP {code}")
    check(isinstance(body.get("Data"), list) and len(body["Data"]) >= 1,
          "queryversionres returned empty Data; saved-dir manifest guard may have refused it")
    check(not cache.exists(), "fast_check_cache.json was not removed by the server (TINSLEY_SAVED_DIR missing?)")
    entry = (body.get("Data") or [{}])[0]
    expected = json.loads(manifest_path.read_text(encoding="utf-8"))["Data"][0]
    check(entry.get("ver") == expected.get("ver"), f"served ver {entry.get('ver')} != manifest {expected.get('ver')}")
    fi = {x["filename"]: x["size"] for x in entry.get("fileinfo", [])}
    local = {}
    paks = saved / "PersistentDownloadDir" / "Paks"
    for d in paks.iterdir() if paks.is_dir() else []:
        if d.is_dir():
            for f in d.iterdir():
                if f.is_file():
                    local[f.name] = f.stat().st_size
    missing = sorted(set(fi) - set(local))
    extra = sorted(set(local) - set(fi))
    bad_size = sorted(k for k in fi if k in local and local[k] != fi[k])
    zipped = set()
    for z in entry.get("zipinfo", []):
        zipped.update(z.get("paks", []))
    unzipped = sorted(set(local) - zipped)
    check(not missing, f"{len(missing)} manifest files missing locally e.g. {missing[:3]}")
    check(not extra, f"{len(extra)} local files not in manifest e.g. {extra[:3]}")
    check(not bad_size, f"{len(bad_size)} size mismatches e.g. {bad_size[:3]}")
    check(not unzipped, f"{len(unzipped)} local files not covered by zipinfo e.g. {unzipped[:3]}")

    missing_url = f"http://127.0.0.1:{args.http_port}/private/__tinsley_missing_probe__.zip"
    try:
        with urllib.request.urlopen(missing_url, timeout=10) as r:
            miss_code = r.status
    except urllib.error.HTTPError as e:
        miss_code = e.code
    except Exception as e:
        miss_code = 0
        failures.append(f"missing-resource probe request error: {e}")
    check(miss_code == 404, f"missing resource must return 404, got {miss_code}")

    if failures:
        print("RESOURCE CHECK FAILED", file=sys.stderr)
        for f in failures:
            print(" -", f, file=sys.stderr)
        raise SystemExit(1)
    print(f"RESOURCE CHECK PASS: manifest ver={entry.get('ver')} files={len(fi)} local={len(local)} cache_removed=true missing_probe=404")


if __name__ == "__main__":
    main()

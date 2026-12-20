"""List every .utoc under the downloaded packages and report proto/text entries.

Requires TINSLEY_PROJECT_DIR (or TINSLEY_SAVED_DIR), see tools/tinsley_env.py.
"""
import concurrent.futures
import glob
import os
import subprocess

import tinsley_env as env

ROOT = os.path.dirname(os.path.abspath(__file__))
RETOC = os.path.join(ROOT, "bin", "retoc.exe")


def main():
    utocs = glob.glob(os.path.join(env.PAKS_DIR, "**", "*.utoc"), recursive=True)
    print("utocs:", len(utocs), flush=True)

    def chk(u):
        try:
            r = subprocess.run([RETOC, "list", "--path", u], capture_output=True, timeout=120)
            txt = r.stdout.decode("utf-8", "replace")
            hits = [l for l in txt.splitlines() if "proto" in l.lower() and (".proto" in l.lower() or "Proto/" in l)]
            return (u, len(txt), hits)
        except Exception as e:
            return (u, -1, [str(e)])

    with concurrent.futures.ThreadPoolExecutor(max_workers=12) as ex:
        for u, n, hits in ex.map(chk, utocs):
            if hits:
                print("HIT", u, n, flush=True)
                for h in hits[:20]:
                    print("   ", h, flush=True)
    print("done")


if __name__ == "__main__":
    main()

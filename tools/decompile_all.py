"""Decompile the extracted Lua 5.4 bytecode with unluac (parallel).

Input : recon/scripts_base/.../<prefix>/Content/ScriptBytecode/PC/*.luac
Output: recon/scripts_src/*.lua

Requires TINSLEY_PAK_PREFIX (the project folder name used in the pak entries),
see tools/tinsley_env.py.
"""
import concurrent.futures
import os
import pathlib
import subprocess
import time

import tinsley_env as env

ROOT = pathlib.Path(__file__).resolve().parent.parent
prefix = env.PAK_PREFIX
base = ROOT / "recon" / "scripts_base"
if prefix:
    base = base / prefix
root = base / "Content" / "ScriptBytecode" / "PC"
out = ROOT / "recon" / "scripts_src"
out.mkdir(parents=True, exist_ok=True)
jar = str(ROOT / "tools" / "bin" / "unluac.jar")
files = sorted(root.glob("*.luac"))
todo = [f for f in files if not (out / (f.stem + ".lua")).exists() or (out / (f.stem + ".lua")).stat().st_size == 0]
print("total", len(files), "todo", len(todo), flush=True)


def work(f):
    o = out / (f.stem + ".lua")
    try:
        r = subprocess.run(["java", "-jar", jar, str(f)], capture_output=True, timeout=120)
        if r.returncode == 0 and r.stdout.strip():
            o.write_bytes(r.stdout)
            return (f.stem, "ok", len(r.stdout))
        return (f.stem, "fail", (r.stderr[-300:]).decode("utf-8", "replace"))
    except Exception as e:
        return (f.stem, "err", str(e))


t0 = time.time()
fails = []
n = 0
with concurrent.futures.ThreadPoolExecutor(max_workers=10) as ex:
    for stem, st, info in ex.map(work, todo):
        n += 1
        if st != "ok":
            fails.append((stem, st, info))
        if n % 500 == 0:
            print(f"{n}/{len(todo)} elapsed {time.time()-t0:.0f}s fails={len(fails)}", flush=True)
print("done", time.time() - t0, "fails", len(fails))
for x in fails[:50]:
    print("FAIL", x[0], x[1], x[2][:200])
(ROOT / "recon" / "decompile_fails.txt").write_text("\n".join(f"{a}\t{b}\t{c[:300]}" for a, b, c in fails))

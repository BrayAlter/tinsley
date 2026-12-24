#!/usr/bin/env python3
"""Build data/npcs.json from the current client functional-NPC tables.

Source:
  * pakchunk0-BaseTableData-WindowsClient.pak (Content/Paks) carrying the
    split client tables used by s_Common_FunctionalNPC:
      p_functionalnpc_com, p_functionalnpc_com_qd,
      p_functionalnpctable_main, p_functionalnpctable_qd
  * Table rows include static Position/Rotation; the newer _Com tables omit
    those fields because their NormalConversationNPC templates attach to an
    InteractingEntityID and the official server supplies the placement in
    SC_NPC_POS_RES (24461). Positions for those rows are recovered from the
    recorded official SC_NPC_POS_RES responses in captures/*.timeline.json.

The output keeps only rows with a known position and rotation; unresolved
positionless rows are reported, never fabricated.
"""
import argparse
import glob
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TABLE_SUBDIR = "Content/TableData/Binary/Client"
TABLE_NAMES = [
    "p_functionalnpc_com",
    "p_functionalnpc_com_qd",
    "p_functionalnpctable_main",
    "p_functionalnpctable_qd",
]


def rv(b, i):
    r = 0
    s = 0
    while True:
        x = b[i]
        i += 1
        r |= (x & 0x7F) << s
        s += 7
        if not x & 0x80:
            break
    return r, i


def parse(b):
    i = 0
    out = []
    while i < len(b):
        tag, i = rv(b, i)
        f, wt = tag >> 3, tag & 7
        if wt == 0:
            v, i = rv(b, i)
        elif wt == 2:
            l, i = rv(b, i)
            v = b[i:i + l]
            i += l
        elif wt == 1:
            v = b[i:i + 8]
            i += 8
        elif wt == 5:
            v = b[i:i + 4]
            i += 4
        else:
            break
        out.append((f, wt, v))
    return out


def slist(b):
    out = []
    for f, wt, v in parse(b):
        if f == 1 and wt == 2:
            out.append(v.decode("utf-8", "replace"))
    return out


def fixed3(items):
    vals = []
    for s in items[1:4]:
        try:
            vals.append(int(round(float(s) * 100.0)))
        except ValueError:
            vals.append(0)
    while len(vals) < 3:
        vals.append(0)
    return vals


def load_pak_key(explicit):
    if explicit:
        return explicit
    env = os.environ.get("TINSLEY_PAK_KEY")
    if env:
        return env
    for rel in ("recon/pak_keys_live.json", "data/pak_keys.json"):
        p = ROOT / rel
        if p.exists():
            d = json.loads(p.read_text(encoding="utf-8"))
            if isinstance(d, dict):
                for k in ("mainKey", "main_key", "key"):
                    if isinstance(d.get(k), str):
                        return d[k]
    return None


def find_pak(explicit):
    if explicit:
        return explicit
    env = os.environ.get("TINSLEY_BASETABLE_PAK")
    if env and Path(env).exists():
        return env
    # Machine-specific locations come from env vars, never tracked defaults.
    root = os.environ.get("TINSLEY_PROJECT_DIR", "")
    if root:
        p = Path(root) / "Content" / "Paks" / "pakchunk0-BaseTableData-WindowsClient.pak"
        if p.exists():
            return str(p).replace("\\", "/")
    return None


def extract_tables(tables_dir, pak, key, repak):
    tables_dir.mkdir(parents=True, exist_ok=True)
    prefix = os.environ.get("TINSLEY_PAK_PREFIX", "").strip("/")
    for name in TABLE_NAMES:
        dst = tables_dir / (name + ".data")
        if dst.exists():
            continue
        if not pak or not key or not prefix:
            raise SystemExit(
                f"missing {dst} and no pak/key/prefix available "
                "(set TINSLEY_PROJECT_DIR/TINSLEY_BASETABLE_PAK, TINSLEY_PAK_KEY, TINSLEY_PAK_PREFIX)"
            )
        entry = f"{prefix}/{TABLE_SUBDIR}/{name}.data"
        r = subprocess.run([repak, "-a", key, "get", pak, entry], capture_output=True)
        if r.returncode != 0 or not r.stdout:
            raise SystemExit(f"repak get failed for {entry}: {r.stderr[:200]!r}")
        dst.write_bytes(r.stdout)


def load_table_rows(path):
    top = parse(path.read_bytes())
    arr = next((v for f, wt, v in top if f == 2 and isinstance(v, bytes)), b"")
    rows = []
    for f, wt, it in parse(arr):
        if wt != 2:
            continue
        row = {}
        for ff, ww, vv in parse(it):
            row.setdefault(ff, []).append((ww, vv))
        rows.append(row)
    return rows


def clean(o):
    if isinstance(o, dict):
        return {(k.split("#")[0] if isinstance(k, str) else k): clean(v) for k, v in o.items()}
    if isinstance(o, list):
        return [clean(x) for x in o]
    return o


def captured_positions(captures_dir):
    out = {}
    for p in sorted(captures_dir.glob("*.timeline.json")):
        try:
            tl = json.loads(p.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        for e in tl:
            if e.get("cmd") != 24461 or e.get("dir") != "s2c":
                continue
            body = clean(e.get("body") or {})
            for n in body.get("npcs", []):
                nid = n.get("id")
                pos = n.get("pos")
                if not nid or not pos:
                    continue
                nid = int(nid)
                rot = n.get("rot") or {}
                if nid not in out:
                    out[nid] = {
                        "pos": [int(pos.get("x", 0)), int(pos.get("y", 0)), int(pos.get("z", 0))],
                        "rot": [0, int(rot.get("y", 0)), 0],
                    }
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables-dir", default=str(ROOT / "recon" / "tables_npc"))
    ap.add_argument("--captures-dir", default=str(ROOT / "captures"))
    ap.add_argument("--out", default=str(ROOT / "data" / "npcs.json"))
    ap.add_argument("--pak", default=None)
    ap.add_argument("--pak-key", default=None)
    ap.add_argument("--repak", default=str(ROOT / "tools" / "bin" / "repak.exe"))
    ap.add_argument("--no-extract", action="store_true")
    args = ap.parse_args()
    tables_dir = Path(args.tables_dir)
    if not args.no_extract:
        extract_tables(tables_dir, find_pak(args.pak), load_pak_key(args.pak_key), args.repak)

    meta = {}
    for name in TABLE_NAMES:
        for r in load_table_rows(tables_dir / (name + ".data")):
            def get(f, default=0):
                return r[f][-1][1] if f in r else default
            nid = int(get(1))
            if not nid:
                continue
            pos = None
            rot = None
            if 3 in r and isinstance(r[3][0][1], bytes):
                cand = fixed3(slist(r[3][0][1]))
                if any(cand):
                    pos = cand
            if 4 in r and isinstance(r[4][0][1], bytes):
                rot = fixed3(slist(r[4][0][1]))
            e = {
                "id": nid,
                "map_id": int(get(2)),
                "pos": pos,
                "rot": rot or [0, 0, 0],
                "type": int(get(5)),
                "template_id": int(get(6)),
                "npc_info_id": int(get(7)),
            }
            if nid not in meta or (meta[nid]["pos"] is None and pos is not None):
                meta[nid] = e

    captures = Path(args.captures_dir)
    official = captured_positions(captures) if captures.exists() else {}
    npcs = []
    missing = []
    filled = 0
    for nid in sorted(meta):
        e = meta[nid]
        pos = e["pos"]
        rot = e["rot"]
        if pos is None:
            if nid in official:
                pos = official[nid]["pos"]
                rot = official[nid]["rot"]
                filled += 1
            else:
                missing.append(e)
                continue
        npcs.append({
            "id": e["id"],
            "map_id": e["map_id"],
            "npc_info_id": e["npc_info_id"],
            "pos": pos,
            "rot": rot,
            "template_id": e["template_id"],
            "type": e["type"],
        })

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps({"npcs": npcs}, separators=(",", ":")), encoding="utf-8")
    maps = len({n["map_id"] for n in npcs})
    types = {}
    for n in npcs:
        types[n["type"]] = types.get(n["type"], 0) + 1
    print(
        f"wrote {out}: {len(npcs)} NPCs across {maps} maps; table rows {len(meta)}; "
        f"filled {filled} positionless rows from official 24461 captures; "
        f"unresolved positionless rows {len(missing)}; types {dict(sorted(types.items()))}"
    )
    if missing:
        sample = [f"{m['id']}@{m['map_id']} type={m['type']}" for m in missing[:12]]
        print("unresolved sample:", ", ".join(sample))
    return 0


if __name__ == "__main__":
    sys.exit(main())

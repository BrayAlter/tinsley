#!/usr/bin/env python3
"""Build data/patrol_monsters.json from the extracted client table and the
official server 21504 patrol monster positions.

p_patrolmonsterclustertable supplies the authoritative cluster id and BlockID
(313 rows, matching the 313 unique ids returned by the official server in
mitm-1797807700-1). The client table stores patrol-centre/box editor vectors,
not world transforms; the exact fixed-point world pos/rot transmitted by the
official server is preserved here verbatim so 21504 can serve the transforms
the client's NPCMonsterManager requires. Unpacked from:
  repak -a <key> get <pakchunk1-BaseTable-WindowsClient_7_P.pak> \
    SilverPalace/Content/TableData/Binary/Client/p_patrolmonsterclustertable.data
"""
import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from gen_npcs import parse  # noqa: E402


def read_table_ids(tables_dir):
    path = Path(tables_dir) / "p_patrolmonsterclustertable.data"
    b = path.read_bytes()
    arr = next(v for f, w, v in parse(b) if f == 2 and isinstance(v, bytes))
    out = {}
    for f, w, it in parse(arr):
        if w != 2:
            continue
        cid = 0
        block_id = 0
        for ff, ww, vv in parse(it):
            if ff == 1 and ww == 0:
                cid = int(vv)
            elif ff == 2 and ww == 0:
                block_id = int(vv)
        if cid:
            out[cid] = block_id
    return out


def read_official_transforms(captures_dir):
    out = {}
    for p in sorted(Path(captures_dir).glob("*.timeline.json")):
        try:
            tl = json.loads(p.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        for e in tl:
            if e.get("cmd") != 21504 or e.get("dir") != "s2c":
                continue
            body = e.get("body") or {}
            for m in body.get("monsters#2") or []:
                cid = m.get("id#1")
                if not cid:
                    continue
                pos = m.get("pos#2") or {}
                rot = m.get("rot#3") or {}
                pos3 = [int(pos.get("x#1", 0)), int(pos.get("y#2", 0)), int(pos.get("z#3", 0))]
                rot3 = [int(rot.get("x#1", 0)), int(rot.get("y#2", 0)), int(rot.get("z#3", 0))]
                if cid not in out:
                    out[int(cid)] = {"pos": pos3, "rot": rot3, "capture": p.name}
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables-dir", default=str(ROOT / "recon" / "tables_monster"))
    ap.add_argument("--captures-dir", default=str(ROOT / "captures"))
    ap.add_argument("--out", default=str(ROOT / "data" / "patrol_monsters.json"))
    args = ap.parse_args()
    ids = read_table_ids(args.tables_dir)
    if not ids:
        raise SystemExit("no cluster ids in p_patrolmonsterclustertable.data")
    transforms = read_official_transforms(args.captures_dir)
    missing = sorted(set(ids) - set(transforms))
    extra = sorted(set(transforms) - set(ids))
    if missing or extra:
        raise SystemExit(f"id mismatch: table={len(ids)} official={len(transforms)} missing={missing[:8]} extra={extra[:8]}")
    clusters = []
    for cid in sorted(ids):
        t = transforms[cid]
        clusters.append({"id": cid, "block_id": ids[cid], "pos": t["pos"], "rot": t["rot"]})
    out = {
        "source": "p_patrolmonsterclustertable ids/blocks + official 21504 transforms (mitm-1797807700-1)",
        "fixed_point_scale": 100,
        "clusters": clusters,
    }
    Path(args.out).write_text(json.dumps(out, indent=1), encoding="utf-8")
    by_block = {}
    for c in clusters:
        by_block.setdefault(str(c["block_id"]), 0)
        by_block[str(c["block_id"])] += 1
    print(f"wrote {args.out}: {len(clusters)} clusters across {len(by_block)} blocks")


if __name__ == "__main__":
    main()

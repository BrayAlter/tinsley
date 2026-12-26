"""Merge world collectible positions and collection drop groups into data/collection.json.

Sources (client BaseTable artifacts under recon/tables7):
  p_worldcollectobjtable : uniq world object id -> block, template, x/y/z, yaw
  p_collectiontable      : collection cfg -> scatter range
  p_collectiondroptable  : drop group -> weighted child collection cfgs

The existing data/collection.json keeps the template/type/drop mapping; this
script adds the spatial and child-spawn data the server needs for playable
collection containers (maze boards and reward chests).
"""

import json
import os
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "recon"))
import extract_unlock as eu  # noqa: E402

OUT = os.path.join(ROOT, "data", "collection.json")


def num(v, default=0):
    if not v:
        return default
    x = v[0]
    if isinstance(x, bytes) and len(x) == 8:
        return struct.unpack("<d", x)[0]
    try:
        return int(x)
    except Exception:  # noqa: BLE001
        return default


def main():
    col = json.load(open(OUT, encoding="utf-8"))
    world = col.setdefault("world", {})
    pos = {}
    for r in eu.load_rows("p_worldcollectobjtable"):
        wid = eu.one(r, 1)
        if wid is None:
            continue
        pos[str(wid)] = {
            "pos": [num(r.get(5)), num(r.get(6)), num(r.get(7))],
            "dir": num(r.get(8)),
            "unlock_type": num(r.get(11), 0),
            "unlock_param": num(r.get(12), 0),
        }
    col["world_pos"] = pos
    for wid, rec in world.items():
        p = pos.get(wid)
        if p:
            rec["pos"] = p["pos"]
            rec["dir"] = p["dir"]
            rec["unlock_type"] = p["unlock_type"]
            rec["unlock_param"] = p["unlock_param"]

    groups = {}
    for r in eu.load_rows("p_collectiondroptable"):
        gid = eu.one(r, 2)
        if gid is None:
            continue
        groups.setdefault(str(gid), []).append({
            "group": num(r.get(3)),
            "cfg": num(r.get(4)),
            "weight": num(r.get(5), 100),
        })
    col["drop_groups"] = groups

    scatter = {}
    for r in eu.load_rows("p_collectiontable"):
        cid = eu.one(r, 1)
        if cid is None:
            continue
        scatter[str(cid)] = {
            "scatter": num(r.get(10), 45),
            "radius": num(r.get(11), 200),
            "uuid": num(r.get(3)),
            "auto_destroy": num(r.get(8), 0),
            "radar_id": num(r.get(12), 0),
            "category": num(r.get(23), 0),
            # Field 23 is CollectionCategory (LowBox/MidBox/HighBox), not a
            # refresh flag. Only the observed refresh config 1003 marks
            # legitimately resettable board entries; ordinary chests (1001)
            # must keep their completed state after reconnect.
            "reset": num(r.get(5), 0) == 1003,
            "refresh_config_id": num(r.get(5), 0),
            "reward_limit_id": num(r.get(6), 0),
        }
    col["collection_meta"] = scatter

    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(col, f, ensure_ascii=False, separators=(",", ":"))
    print("wrote", OUT, "world", len(world), "positions", len(pos), "groups", len(groups))


if __name__ == "__main__":
    main()

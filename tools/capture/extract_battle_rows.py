#!/usr/bin/env python3
"""Recover P_SyncBattleDataSystem rows from a recorded official session.

Official 20909 (SC_Get_Battle_Data_Rsp) responses carry rows encrypted for the
official account context (role_id, world_id, attribute_id). This tool decrypts
those rows with the same codec tinsley-server uses (see
crates/tinsley-server/src/battle_codec.rs) and appends them to a battle rows
file (data/battle_attributes.json).

Usage:
  python tools/capture/extract_battle_rows.py \
      --capture data/logs/mitm-XXXX-1.log --role-id 0 --world-id 976 \
      --dest data/battle_attributes.json
If --role-id is 0 the role id is taken from the first 10016 SC_Fin_Enter_Map
response in the capture (field 2).
"""

import argparse
import json
import os
import struct
import sys

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

MASK = (1 << 64) - 1

FIELDS = [
    (2, "AttributeID"), (3, "AttributeGrowthID"), (4, "MAXHP"), (5, "ATK"),
    (6, "Def"), (7, "DEF_ElementDamage_Res"), (8, "DEF_Tenacity"), (9, "MaxStun"),
    (10, "ATK_Slash_Spec"), (11, "ATK_Strike_Spec"), (12, "ATK_Pierce_Spec"),
    (13, "ATK_Fire_Spec"), (14, "ATK_Ice_Spec"), (15, "ATK_Thunder_Spec"),
    (16, "ATK_Gravity_Spec"), (17, "ATK_Radiation_Spec"), (18, "ATK_Burst_Spec"),
    (20, "DEF_BloodElement_Silver"), (21, "DEF_BloodElement_BlackIron"),
    (22, "DEF_BloodElement_Fire"), (23, "DEF_BloodElement_Ice"),
    (24, "DEF_BloodElement_Thunder"), (25, "DEF_BloodElement_Gravity"),
    (26, "DEF_BloodElement_Radiation"), (27, "Stagger_Max"),
    (28, "Stagger_RecoveryDelay"), (29, "Stagger_RecoveryRate"),
    (30, "Stagger_ProtectionTime"), (31, "Counterattack_Max"),
    (32, "Counterattack_RecoveryDelay"), (33, "Counterattack_RecoveryRate"),
    (34, "Counterattack_ProtectionTime"), (35, "Counterattack_Multiplier"),
    (36, "DEF_AbnElem_Threshold"), (37, "ATK_PursueScale_Damage"),
    (38, "DEF_PursueScale_Damage_Sub"), (39, "ATK_Pursue_Damage"),
    (40, "DEF_Pursue_Damage_Sub"), (41, "Stagger_TriggerCount"),
]


def mix(v):
    v &= MASK
    v = ((v ^ (v >> 33)) * 0xFF51AFD7ED558CCD) & MASK
    v = ((v ^ (v >> 33)) * 0xC4CEB9FE1A85EC53) & MASK
    return v ^ (v >> 33)


def context(role, world, attr):
    v = mix((role + 0x9E3779B97F4A7C15) & MASK)
    v = mix(v ^ ((world - 0x40A7B892E31B1A47) & MASK))
    v = mix(v ^ ((attr + 0x94D049BB133111EB) & MASK))
    mode = mix(v ^ 0x3C79AC492BA7B653) % 3
    k1 = mix(v ^ 0xA24BAED4963EE407)
    k2 = mix(v ^ 0x9FB21C651E98DF25)
    key = struct.pack("<Q", k1) + struct.pack("<Q", k2)
    return mode, key


def xxtea_decrypt(data, key):
    v = list(struct.unpack("<%dI" % (len(data) // 4), data))
    k = list(struct.unpack("<4I", key))
    n = len(v)
    rounds = 6 + 52 // n
    delta = 0x9E3779B9

    def mx(z, y, s, p, e):
        return ((((z >> 5) ^ ((y << 2) & 0xFFFFFFFF)) + ((y >> 3) ^ ((z << 4) & 0xFFFFFFFF))) & 0xFFFFFFFF) ^ ((((s ^ y) + (k[(p & 3) ^ e] ^ z)) & 0xFFFFFFFF))

    s = (rounds * delta) & 0xFFFFFFFF
    y = v[0]
    while s != 0:
        e = (s >> 2) & 3
        for p in range(n - 1, 0, -1):
            v[p] = (v[p] - mx(v[p - 1], y, s, p, e)) & 0xFFFFFFFF
            y = v[p]
        v[0] = (v[0] - mx(v[n - 1], y, s, 0, e)) & 0xFFFFFFFF
        y = v[0]
        s = (s - delta) & 0xFFFFFFFF
    return b"".join(struct.pack("<I", x) for x in v)


def rc4(data, key):
    s = list(range(256))
    j = 0
    for i in range(256):
        j = (j + s[i] + key[i & 15]) & 255
        s[i], s[j] = s[j], s[i]
    i = j = 0
    out = bytearray()
    for b in data:
        i = (i + 1) & 255
        j = (j + s[i]) & 255
        s[i], s[j] = s[j], s[i]
        out.append(b ^ s[(s[i] + s[j]) & 255])
    return bytes(out)


def decrypt(role, world, attr, ct):
    mode, key = context(role, world, attr)
    if mode == 0:
        if len(ct) % 16:
            return None
        dec = Cipher(algorithms.AES(key), modes.ECB()).decryptor()
        plain = dec.update(ct) + dec.finalize()
    elif mode == 1:
        plain = xxtea_decrypt(ct, key)
    else:
        plain = rc4(ct, key)
    if len(plain) < 4:
        return None
    n = struct.unpack("<I", plain[:4])[0]
    if n == 0 or n > 65536 or n > len(plain) - 4:
        return None
    return plain[4:4 + n]


def varint(b, i):
    shift = 0
    val = 0
    while i < len(b) and shift < 64:
        c = b[i]
        i += 1
        val |= (c & 0x7F) << shift
        if not (c & 0x80):
            return val, i
        shift += 7
    return None, i


def parse_msg(b):
    out = {}
    i = 0
    while i < len(b):
        tag, i = varint(b, i)
        if tag is None:
            break
        f, wt = tag >> 3, tag & 7
        if wt == 0:
            v, i = varint(b, i)
            if v is None:
                break
            out[f] = v
        elif wt == 1:
            i += 8
        elif wt == 2:
            ln, i = varint(b, i)
            if ln is None:
                break
            i += ln
        elif wt == 5:
            i += 4
        else:
            break
    return out


def fields(b):
    """Generic field walker returning (field, wiretype, value) tuples."""
    out = []
    i = 0
    while i < len(b):
        tag, i = varint(b, i)
        if tag is None:
            break
        f, wt = tag >> 3, tag & 7
        if wt == 0:
            v, i = varint(b, i)
            if v is None:
                break
            out.append((f, 0, v))
        elif wt == 2:
            ln, i = varint(b, i)
            if ln is None:
                break
            out.append((f, 2, b[i:i + ln]))
            i += ln
        elif wt == 1:
            out.append((f, 1, b[i:i + 8]))
            i += 8
        elif wt == 5:
            out.append((f, 5, b[i:i + 4]))
            i += 4
        else:
            break
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--capture", required=True)
    ap.add_argument("--role-id", type=int, default=0)
    ap.add_argument("--world-id", type=int, default=976)
    ap.add_argument("--attr-ids", default="")
    ap.add_argument("--dest", default="data/battle_attributes.json")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()

    want = set(int(x) for x in args.attr_ids.split(",") if x.strip())
    steps = []
    cur = None
    for line in open(args.capture, encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        try:
            v = json.loads(line)
        except ValueError:
            continue
        if v.get("kind") != "app":
            continue
        if v.get("dir") == "c2s":
            cur = [v.get("cmd"), v.get("body", ""), []]
            steps.append(cur)
        elif cur is not None:
            cur[2].append((v.get("cmd"), v.get("body", "")))

    role = args.role_id
    if role == 0:
        for req, _b, replies in steps:
            for c, body in replies:
                if c == 10016:
                    fs = fields(bytes.fromhex(body))
                    for f, wt, val in fs:
                        if f == 2 and wt == 0:
                            role = val
                            break
                    if role:
                        break
            if role:
                break
    if role == 0:
        print("role id not found; pass --role-id", file=sys.stderr)
        return 1

    found = {}
    for req, _rb, replies in steps:
        if req != 20908:
            continue
        for c, body in replies:
            if c != 20909:
                continue
            top = {f: val for f, wt, val in fields(bytes.fromhex(body)) if wt == 0}
            if top.get(1, 0) != 0:
                continue
            for f, wt, val in fields(bytes.fromhex(body)):
                if f != 4 or wt != 2:
                    continue
                # PBBattleData { attr_id = 2, data = 3 }
                inner = fields(val)
                attr = None
                data = None
                for ff, ww, vv in inner:
                    if ff == 2 and ww == 0:
                        attr = vv
                    elif ff == 3 and ww == 2:
                        data = vv
                if attr is None or data is None:
                    continue
                if want and attr not in want:
                    continue
                pt = decrypt(role, args.world_id, attr, data)
                if pt is None:
                    continue
                msg = parse_msg(pt)
                if msg.get(2) != attr:
                    continue
                row = {}
                for field, key in FIELDS:
                    v = msg.get(field, 0)
                    # protobuf varints are unsigned; the row columns are i64.
                    if v >= (1 << 63):
                        v -= 1 << 64
                    row[key] = v
                found[attr] = row

    print(f"role={role} world={args.world_id} recovered {len(found)} rows: {sorted(found)}")
    for attr, row in sorted(found.items()):
        print(f"  {attr}: MAXHP={row['MAXHP']} ATK={row['ATK']} Def={row['Def']}")

    if args.dry_run or not found:
        return 0

    dest = args.dest
    if os.path.exists(dest):
        with open(dest, encoding="utf-8") as f:
            doc = json.load(f)
        rows = doc.get("rows", []) if isinstance(doc, dict) else doc
    else:
        doc = {"rows": []}
        rows = doc["rows"]
    existing = {int(r.get("AttributeID", 0)) for r in rows}
    added = 0
    for attr, row in sorted(found.items()):
        if attr in existing:
            continue
        rows.append(row)
        added += 1
    if isinstance(doc, dict):
        doc["rows"] = rows
    with open(dest, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=1)
    print(f"added {added} rows -> {dest}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

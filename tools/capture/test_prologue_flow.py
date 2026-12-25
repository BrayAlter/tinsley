#!/usr/bin/env python3
"""Prologue flow regression test: new account -> Hugin/Munin selection ->
story temp teams -> initial boss battle data.

Runs a clean synthetic client session through tinsley-tools' replay harness
against the running gate, decodes every reply with the project's protobuf
schemas and asserts the protocol/state invariants that the official prologue
capture shows:

  * 10002 carries brief_role.role_id (client battle crypto context)
  * 10020/10021 gender selection sets the main character (1=Hugin/1002,
    2=Munin/1001) and the roster/team
  * 10132 story team 12/13 resolves from data/tmp_teams.json with gender
    adaptive roles, real team ids (12/13), unique temp instance ids that are
    NOT the P_TmpCharacterTable template ids, source=1, profile attributes
  * 23303 deletes the previous team's temp instances before the new 23302
  * 20802 attribute refresh arrives after 10133 for each temp character and
    the main character
  * 20908/20909 initial boss rows decrypt with the account role id and
    world id; 20900/20906 enter/start battle round-trip

Usage:
  python tools/capture/test_prologue_flow.py
Env:
  TINSLEY_PROTOS_DIR, TINSLEY_MSGID_FILE (same as analyze_capture)
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "capture"))


def vi(n):
    out = bytearray()
    n = int(n) & ((1 << 64) - 1)
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def fv(num, val):
    return vi(num << 3) + vi(val)


def fb(num, b):
    if isinstance(b, str):
        b = b.encode()
    return vi((num << 3) | 2) + vi(len(b)) + b


def role_id_for(account: str) -> int:
    h = 0xCBF29CE484222325
    for b in account.encode():
        h ^= b
        h = (h * 0x100000001B3) & ((1 << 64) - 1)
    return 1_000_000_000 + (h % 3_000_000_000)




def task_step_actions(start_step: str, stop_step: str):
    """10303 updates for task 10001 steps from start_step up to stop_step (exclusive).

    The official client only requests story temp teams when the current task step
    is inside the authored [step_start, step_end] interval; advancing through the
    real task actions keeps the fixture authentic instead of relaxing gateway
    stale-interval validation.
    """
    tasks = json.loads((ROOT / "data/tasks.json").read_text(encoding="utf-8"))
    steps = tasks["tasks"]["10001"]["steps"]
    i0 = steps.index(start_step)
    i1 = steps.index(stop_step)
    out = []
    for sid in steps[i0:i1]:
        for aid in tasks["steps"][sid].get("actions", []):
            # Send only necessary actions; optional client reports (e.g. 1000116)
            # are intentionally left out of this deterministic fixture.
            if tasks["actions"].get(str(aid), {}).get("necessary", True) is False:
                continue
            body = fv(1, int(aid)) + fv(2, 1) + fv(3, 1)
            out.append({"kind": "app", "dir": "c2s", "cmd": 10303, "body": body.hex()})
    return out

def build_requests(account: str, gender: int):
    reqs = []

    def add(cmd, body=b""):
        reqs.append({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()})

    # Login and role login. The role id is the deterministic private-server
    # allocation (same hash as gateway::role_id_for); 10002 must echo it.
    add(10001, fb(1, account))
    add(10007, fv(1, role_id_for(account)))
    # Character naming + gender selection (1=Hugin/male, 2=Munin/female)
    add(10020, fv(1, gender) + fb(2, b"Saki") + fb(3, b"Ultima") + fv(4, 3))
    add(10101)
    add(10015, fv(2, 100001001001) + fv(3, 2))
    # Story temp teams: opening partner team (team 12), then prologue pair
    # (team 13) with the selected detective in slot 1.
    reqs.extend(task_step_actions("1000107", "1000139"))
    add(10132, fv(1, 6) + fb(2, fv(1, 100010146) + fv(2, 1)))
    reqs.extend(task_step_actions("1000139", "1000177"))
    add(10132, fv(1, 6) + fb(2, fv(1, 100010135) + fv(2, 1)))
    # Initial boss: play_data from the official prologue battle request
    # (type 4, play id 100017601, attr ids 42011,42012,17,15 and 7 monsters).
    play_data = (
        fv(1, 4)
        + fv(2, 100017601)
        + fb(3, bytes.fromhex("90b58002f2b580028fb58002f1b580028db58002f3b58002b5eeab03"))
        + fb(4, bytes.fromhex("9bc8029cc802110f"))
    )
    add(20908, fv(1, 1) + fb(2, play_data))
    add(20900, fv(1, 4) + fv(2, 1000001) + fv(6, 100017601))
    add(20906, fv(1, 0) + fv(2, 4) + fv(3, 1000001))
    return reqs


def run_one(account: str, gender: int, wait_ms: int = 80, port: int = 40000):
    import extract_battle_rows as eb

    data_dir = ROOT / "data"
    for p in list(data_dir.glob(f"*_{account}.json*")) + list(data_dir.glob(f"*_{account}")):
        if p.is_dir():
            for q in p.iterdir():
                q.unlink()
            p.rmdir()
        else:
            p.unlink()
    req_path = data_dir / f"prologue_{account}.jsonl"
    reqs = build_requests(account, gender)
    with open(req_path, "w") as f:
        for r in reqs:
            f.write(json.dumps(r) + "\n")
    out_path = ROOT / "captures" / f"prologue-{account}.jsonl"
    exe = ROOT / "target" / "release" / "tinsley-tools.exe"
    proc = subprocess.run(
        [str(exe), "replay", "--capture", str(req_path), "--out", str(out_path),
         "--account", account, "--wait-ms", str(wait_ms), "--host", "127.0.0.1", "--port", str(port)],
        cwd=str(ROOT), capture_output=True, text=True,
    )
    if proc.returncode != 0:
        print(proc.stdout)
        print(proc.stderr, file=sys.stderr)
        raise SystemExit(f"replay failed ({proc.returncode})")

    import analyze_capture as ac
    names = ac.load_cmd_names()
    sch = ac.Schema()

    def decode(cmd, hex_body):
        name = names.get(cmd, ("", ""))[1]
        if not name:
            return {}
        try:
            return ac.safe_decode(sch, name, bytes.fromhex(hex_body))
        except Exception:
            return {}

    rows = [json.loads(line) for line in open(out_path)]
    assert len(rows) == len(reqs), (len(rows), len(reqs))

    def group(req_cmd, occurrence=0):
        n = 0
        for r in rows:
            if r["req"] == req_cmd:
                if n == occurrence:
                    return [(rep["cmd"], decode(rep["cmd"], rep["body"])) for rep in r["replies"]]
                n += 1
        return []

    failures = []

    def check(cond, msg):
        if not cond:
            failures.append(f"{account}: {msg}")

    rid = role_id_for(account)
    # 1. Login response carries the role id used by battle data encryption.
    login = group(10001)[0][1] if group(10001) else {}
    check(login.get("brief_role#6", {}).get("role_id#1") == rid,
          f"10002 brief_role.role_id missing/wrong: {login.get('brief_role#6')} expected {rid}")

    # 2. Gender selection echoed and persisted into the owned roster/team.
    naming = {}
    for r in rows:
        for rep in r["replies"]:
            if rep["cmd"] == 10021:
                naming = decode(10021, rep["body"])
    check(naming.get("gender#1") == gender, f"10021 gender echo wrong: {naming}")
    want_main = 1002 if gender == 1 else 1001
    want_sibling = 1001 if gender == 1 else 1002
    team_list = group(10015)
    # 10101 is handled before/with 10015; character list reply is cmd 10102.
    chars = []
    for r in rows:
        for rep in r["replies"]:
            if rep["cmd"] == 10102:
                chars = decode(10102, rep["body"]).get("list#2", [])
                break
    main_inst = 7_362_406_472_674_000_000 + want_main
    check(any(c.get("character_id#2") == want_main for c in chars),
          f"selected main {want_main} missing from 10102 roster: {[c.get('character_id#2') for c in chars]}")

    # 3. First 10132: opening partner team 12.
    g12 = group(10132, 0)
    del12 = [d for c, d in g12 if c == 23303]
    add12 = [d for c, d in g12 if c == 23302]
    team12 = [d for c, d in g12 if c == 10133]
    check(not del12, "fresh account should not receive a temp delete before team 12")
    e12 = [e for m in add12 for e in m.get("list#1", [])]
    check(len(e12) == 1, f"team 12 should push one temp character: {add12}")
    t12 = e12[0] if e12 else {}
    check(t12.get("tmp_character_id#2") == 1009001, f"team12 tmp id: {t12}")
    check(t12.get("source#3") == 1, f"team12 temp source must be 1: {t12}")
    check(t12.get("inst_id#1") != 1009001, f"team12 temp inst id reused template id: {t12}")
    check(len(t12.get("attrib_data#4", [])) == 13, f"team12 temp attrs wrong: {len(t12.get('attrib_data#4', []))}")
    r12 = team12[0] if team12 else {}
    check((r12.get("result#1") or 0) == 0, f"team12 10133 rejected: {r12.get('result#1')}")
    cur12 = r12.get("cur_team#4", {})
    td12 = cur12.get("team_data#4", {})
    check(r12.get("team_type#2") == 6, f"team12 team_type: {r12.get('team_type#2')}")
    check(r12.get("team_src#3", {}).get("src#1") == 100010146, f"team12 src: {r12.get('team_src#3')}")
    check(td12.get("team_id#1") == 12, f"team12 team_id must be 12: {td12.get('team_id#1')}")
    md12 = td12.get("member_data#3", [])
    check(len(md12) == 1 and md12[0].get("member_slot_id#1") == 1
          and md12[0].get("character_id#3") == want_sibling,
          f"team12 members wrong: {md12}")
    check(md12 and md12[0].get("inst_id#2") == t12.get("inst_id#1"),
          "team12 10133 inst id must match 23302 inst id")
    # 20802 after 10133: one temp + main.
    attr12 = [d for c, d in g12 if c == 20802]
    insts12 = [a.get("data#1", {}).get("inst_id#1") for a in attr12]
    check(t12.get("inst_id#1") in insts12, f"team12 20802 missing temp inst {t12.get('inst_id#1')}: {insts12}")
    check(main_inst in insts12, f"team12 20802 missing main inst {main_inst}: {insts12}")

    # 4. Second 10132: team 13, old team deleted, Hugin/Munin slots correct.
    g13 = group(10132, 1)
    del13 = [d for c, d in g13 if c == 23303]
    add13 = [d for c, d in g13 if c == 23302]
    team13 = [d for c, d in g13 if c == 10133]
    check(team13 and (team13[0].get("result#1") or 0) == 0,
          f"team13 10133 rejected: {team13[0].get('result#1') if team13 else None}")
    def unpack_hex_varints(hex_s):
        raw = bytes.fromhex(hex_s)
        out = []
        i = 0
        while i < len(raw):
            shift = 0
            v = 0
            while True:
                b = raw[i]
                i += 1
                v |= (b & 0x7F) << shift
                if not (b & 0x80):
                    break
                shift += 7
            out.append(v)
        return out
    deleted13 = []
    for d in del13:
        for hx in d.get("list#1", []):
            deleted13.extend(unpack_hex_varints(hx))
    check(deleted13 == [t12.get("inst_id#1")],
          f"team13 must delete team12 inst {t12.get('inst_id#1')} via packed 23303: {deleted13} from {del13}")
    entries13 = [e for m in add13 for e in m.get("list#1", [])]
    check(len(add13) == 2, f"team13 should send one 23302 per temp character: {len(add13)}")
    check(len(entries13) == 2, f"team13 should push two temp characters: {len(entries13)}")
    tmps13 = [e.get("tmp_character_id#2") for e in entries13]
    check(tmps13 == [1011001, 1011002], f"team13 tmp ids wrong: {tmps13}")
    for e in entries13:
        check(e.get("source#3") == 1, f"team13 temp source must be 1: {e.get('source#3')}")
        check(e.get("inst_id#1") != e.get("tmp_character_id#2"),
              f"team13 inst id equals template id: {e.get('inst_id#1')}")
        check(len(e.get("attrib_data#4", [])) == 13,
              f"team13 temp attrs wrong for {e.get('tmp_character_id#2')}: {len(e.get('attrib_data#4', []))}")
    i13 = [e.get("inst_id#1") for e in entries13]
    check(len(set(i13)) == 2 and all(i not in (t12.get("inst_id#1"), 1011001, 1011002) for i in i13),
          f"team13 inst ids not unique/new: {i13}")
    r13 = team13[0] if team13 else {}
    cur13 = r13.get("cur_team#4", {})
    td13 = cur13.get("team_data#4", {})
    check(r13.get("team_type#2") == 6, f"team13 team_type: {r13.get('team_type#2')}")
    check(r13.get("team_src#3", {}).get("src#1") == 100010135, f"team13 src: {r13.get('team_src#3')}")
    check(cur13.get("using_member_slot#3") == 1, f"team13 using slot: {cur13.get('using_member_slot#3')}")
    check(td13.get("team_id#1") == 13, f"team13 team_id must be 13: {td13.get('team_id#1')}")
    md13 = td13.get("member_data#3", [])
    check([(m.get("member_slot_id#1"), m.get("inst_id#2"), m.get("character_id#3")) for m in md13]
          == [(1, i13[0] if i13 else 0, want_main), (2, i13[1] if len(i13) > 1 else 0, want_sibling)],
          f"team13 members wrong (selected main must be slot1): {md13}")
    ad13 = cur13.get("attrib_data#6", [])
    check([a.get("inst_id#1") for a in ad13] == i13,
          f"team13 10133 attrib_data inst ids mismatch: {[a.get('inst_id#1') for a in ad13]} vs {i13}")
    check(all(len(a.get("attrib_data#2", [])) == 13 for a in ad13),
          "team13 10133 attrib_data rows wrong")
    attr13 = [d for c, d in g13 if c == 20802]
    insts13 = [a.get("data#1", {}).get("inst_id#1") for a in attr13]
    check(insts13[:2] == i13, f"team13 20802 temp rows order/ids wrong: {insts13} vs {i13}")
    check(main_inst in insts13, f"team13 20802 missing main inst {main_inst}: {insts13}")
    check(all(len(a.get("data#1", {}).get("attrib_data#2", [])) >= 10 for a in attr13 if a.get("data#1", {}).get("inst_id#1") in i13),
          "team13 20802 temp attrs missing")

    # 5. Initial boss battle data decrypts with this account's role id.
    gb = group(20908)
    bresp = [d for c, d in gb if c == 20909]
    check(len(bresp) == 1, f"20909 missing: {[c for c, _ in gb]}")
    if bresp:
        b = bresp[0]
        check(b.get("battle_key#2") == 1, f"20909 battle_key: {b.get('battle_key#2')}")
        check(b.get("play_data#3", {}).get("id#2") == 100017601, f"20909 play_data echo wrong: {b.get('play_data#3')}")
        data = b.get("data#4", [])
        ids = [d.get("attr_id#2") for d in data]
        check(ids == [42011, 42012, 17, 15], f"20909 battle rows wrong attr ids: {ids}")
        for d in data:
            aid = d.get("attr_id#2")
            ct = bytes.fromhex(d.get("data#3", ""))
            plain = eb.decrypt(rid, 976, aid, ct)
            check(plain is not None and len(plain) >= 30,
                  f"20909 row {aid} failed to decrypt with role {rid} (ct len {len(ct)})")
    # 6. Enter/start battle round-trips.
    enter = [d for c, d in group(20900) if c == 20901]
    check(enter and enter[0].get("battle_type#3") == 4 and enter[0].get("battle_field_id#4") == 1000001,
          f"20901 enter battle response wrong: {enter}")
    started = [d for c, d in group(20906) if c == 20907]
    check(started and started[0].get("battle_type#3") == 4 and started[0].get("battle_field_id#4") == 1000001,
          f"20907 start battle response wrong: {started}")

    if failures:
        print("FAILURES:")
        for f in failures:
            print(" -", f)
        raise SystemExit(1)
    print(f"PASS {account}: gender={gender} main={want_main} temp insts={i13} rows={len(bresp[0].get('data#4', [])) if bresp else 0}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--suffix", default="", help="append a suffix to the test account names")
    ap.add_argument("--port", type=int, default=40000)
    args = ap.parse_args()
    for name, gender in [("prologue-hugin", 1), ("prologue-munin", 2)]:
        run_one(name + args.suffix, gender, port=args.port)


if __name__ == "__main__":
    main()

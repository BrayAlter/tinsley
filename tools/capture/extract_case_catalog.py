#!/usr/bin/env python3
"""Extract the case / clue / task-stage catalog into data/case_catalog.json.

The client ships the case configuration in the BaseTable pak layer
(pakchunk1-BaseTable-WindowsClient_7_P.pak). Every `.data` file is a
length-delimited protobuf TableData wrapper:

    field 1 = proto2 schema text (field names, numbers and types)
    field 2 = ARRAY message with repeated field 1 = one row

The script decodes those rows from their embedded schema, joins them with the
quest task/action parameters in data/tasks.json, validates every authored
reference that the tables can resolve, and lists what cannot be resolved.

Sources, in order of preference:
  * --tables-dir (default recon/tables_case) if it already holds the tables.
  * otherwise, if --pak (or the installed client's BaseTable layer) is found
    and repak + the pak key are available, the tables are fetched with
    `repak get` into --tables-dir before decoding.

No repository tool is imported or modified; the decoder is self-contained.

Usage:
    python tools/capture/extract_case_catalog.py
    python tools/capture/extract_case_catalog.py --tables-dir recon/tables_case \
        --out data/case_catalog.json
"""
import argparse
import glob
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

TABLE_SUBDIR = "SilverPalace/Content/TableData/Binary/Client"

# Core tables: all are required for the catalog.
CORE_TABLES = [
    "p_casetable",
    "p_casestagetable",
    "p_casecluetable",
    "p_caseevidencetable",
    "c_caseuitable",
    "c_casestagetable",
    "c_casestageclueplacement",
    "c_caseclueuitable",
    "c_caseevidenceuitable",
    "c_caseconclusionuitable",
    "c_caseconclusionaddbutton",
    "c_caseperform",
    "c_caseconfig",
    "c_caseconsttable",
]

# Auxiliary case tables: decoded when present, reported missing otherwise.
AUX_TABLES = [
    "c_caseinspecttable",
    "c_caseinspectcluetable",
    "c_caseinspectobjectuitable",
    "c_caseinspectconfig",
    "c_caseinspectcameratracktable",
    "c_caseinspectfovzoomtable",
]

ALL_TABLES = CORE_TABLES + AUX_TABLES

# server_target_type values whose parameters are authored case / clue / stage
# references (see recon/qyokala/docs/CASES.md and the validation below).
CASE_ACTION_TYPES = {
    7: "unlock_case",
    8: "grant_clues",
    17: "clue_condition",
    34: "complete_task_stage",
    35: "hide_case",
    36: "wait_publish_stage",
}
# Discovered in the table data, not documented in CASES.md: all 31 rows carry a
# P_CaseStageTable ID in server_param1.
STAGE_WAIT_TYPE = 18


# --------------------------------------------------------------------------
# protobuf table decoding
# --------------------------------------------------------------------------

def vi(b, i):
    """Read a varint from bytes b at offset i."""
    r = 0
    s = 0
    while i < len(b):
        c = b[i]
        i += 1
        r |= (c & 0x7F) << s
        if not c & 0x80:
            return r, i
        s += 7
        if s > 70:
            raise ValueError("varint too long")
    raise ValueError("truncated varint")


def parse_raw(b):
    """Parse a protobuf message into [(field, wire_type, value)]."""
    out = []
    i = 0
    while i < len(b):
        tag, i = vi(b, i)
        f, w = tag >> 3, tag & 7
        if w == 0:
            v, i = vi(b, i)
            out.append((f, 0, v))
        elif w == 2:
            n, i = vi(b, i)
            if i + n > len(b):
                raise ValueError("truncated length-delimited field")
            out.append((f, 2, b[i:i + n]))
            i += n
        elif w == 1:
            out.append((f, 1, b[i:i + 8]))
            i += 8
        elif w == 5:
            out.append((f, 5, b[i:i + 4]))
            i += 4
        else:
            raise ValueError("unsupported wire type %d" % w)
    return out


VARINT_TYPES = {
    "uint32", "uint64", "int32", "int64", "sint32", "sint64",
    "bool", "fixed32", "fixed64", "sfixed32", "sfixed64",
}
FIXED_TYPES = {"float": "<f", "double": "<d"}


def parse_schema(text):
    """Return {message_name: {field_number: (name, type, repeated)}}."""
    msgs = {}
    clean = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    clean = re.sub(r"//[^\n]*", "", clean)
    for m in re.finditer(r"message\s+(\w+)\s*\{([^{}]*)\}", clean):
        name, body = m.group(1), m.group(2)
        fields = {}
        for fm in re.finditer(
            r"(repeated\s+)?(optional\s+|required\s+)?([\w.]+)\s+(\w+)\s*=\s*(\d+)\s*(?:\[[^\]]*\])?\s*;",
            body,
        ):
            rep, _label, typ, fname, num = fm.groups()
            fields[int(num)] = (fname, typ, bool(rep))
        msgs[name] = fields
    return msgs


def _signed(v, bits):
    mask = (1 << bits) - 1
    v &= mask
    if v >= 1 << (bits - 1):
        v -= 1 << bits
    return v


def _scalar(typ, w, v):
    if typ in ("float", "double"):
        if isinstance(v, bytes):
            return struct.unpack(FIXED_TYPES[typ], v[:struct.calcsize(FIXED_TYPES[typ])])[0]
        return float(v)
    if typ == "bool":
        return bool(v)
    if isinstance(v, bytes):
        v = int.from_bytes(v, "little")
    if typ == "uint32":
        return v & 0xFFFFFFFF
    if typ == "uint64":
        return v & 0xFFFFFFFFFFFFFFFF
    if typ == "int32":
        return _signed(v, 32)
    if typ == "int64":
        return _signed(v, 64)
    if typ == "sint32":
        v &= 0xFFFFFFFF
        return (v >> 1) ^ -(v & 1)
    if typ == "sint64":
        v &= 0xFFFFFFFFFFFFFFFF
        return (v >> 1) ^ -(v & 1)
    return v


def _bytes_value(v):
    if not isinstance(v, bytes):
        return v
    v = v.rstrip(b"\x00")
    try:
        s = v.decode("utf-8")
    except UnicodeDecodeError:
        return v.hex()
    if all(ch.isprintable() or ch in "\t\n\r" for ch in s):
        return s
    return v.hex()


def decode_row(raw, fields):
    out = {}
    for f, w, v in parse_raw(raw):
        if f not in fields:
            continue
        fname, typ, rep = fields[f]
        if rep and w == 2 and typ in ("uint32", "uint64", "int32", "int64",
                                      "sint32", "sint64", "bool"):
            vals, j = [], 0
            while j < len(v):
                x, j = vi(v, j)
                vals.append(_scalar(typ, 0, x))
            out.setdefault(fname, []).extend(vals)
            continue
        if typ in VARINT_TYPES:
            val = _scalar(typ, w, v)
        elif typ in FIXED_TYPES:
            val = _scalar(typ, w, v)
        elif typ == "bytes" or typ == "string":
            val = _bytes_value(v)
        else:
            # Unknown/enum scalar: keep the raw integer.
            val = _scalar("uint64", w, v) if isinstance(v, int) else _bytes_value(v)
        if rep:
            out.setdefault(fname, []).append(val)
        else:
            out[fname] = val
    return out


class Table:
    """One .data TableData file: schema in field 1, rows in field 2."""

    def __init__(self, path):
        self.path = path
        raw = open(path, "rb").read()
        top = parse_raw(raw)
        schemas = [v for f, _w, v in top if f == 1]
        arrays = [v for f, _w, v in top if f == 2]
        if not schemas or not arrays:
            raise ValueError("not a TableData file: %s" % path)
        self.schema_text = schemas[0].decode("utf-8", "replace")
        self.msgs = parse_schema(self.schema_text)
        main = [k for k in self.msgs if not k.endswith("_ARRAY")]
        if not main:
            raise ValueError("no row message in schema: %s" % path)
        self.message = main[0]
        self.fields = self.msgs[self.message]
        self.rows = []
        for _f, _w, v in parse_raw(arrays[-1]):
            if isinstance(v, bytes) and v:
                self.rows.append(decode_row(v, self.fields))
        self.sha256 = hashlib.sha256(raw).hexdigest()
        self.size = len(raw)


def by_id(table):
    out = {}
    for r in table.rows:
        rid = r.get("ID", r.get("id"))
        if rid is None:
            continue
        out[int(rid)] = r
    return out


# --------------------------------------------------------------------------
# source discovery / pak extraction
# --------------------------------------------------------------------------

def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_json(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def pak_key_candidates(explicit):
    if explicit:
        return explicit
    env = os.environ.get("TINSLEY_PAK_KEY") or os.environ.get("SP_PAK_KEY")
    if env:
        return env
    for rel in ("recon/pak_keys_live.json", "data/pak_keys.json"):
        d = load_json(os.path.join(ROOT, rel))
        if isinstance(d, dict):
            for k in ("mainKey", "main_key", "key"):
                if isinstance(d.get(k), str):
                    return d[k]
    return None


def candidate_paks(explicit):
    if explicit:
        return [explicit]
    env = os.environ.get("SP_BASETABLE_PAK")
    if env:
        return [env]
    out = []
    roots = [
        os.environ.get("SP_GAME_DIR", ""),
        os.environ.get("SILVER_PALACE_DIR", ""),
        "D:/Game/SilverPalaceLauncherGlobal",
    ]
    patterns = [
        "*/SilverPalace/Saved/PersistentDownloadDir/Paks/BaseSpecial-*/pakchunk1-BaseTable-WindowsClient_*_P.pak",
        "Silver Palace/SilverPalace/Saved/PersistentDownloadDir/Paks/BaseSpecial-*/pakchunk1-BaseTable-WindowsClient_*_P.pak",
        "Silver Palace PS/SilverPalace/Saved/PersistentDownloadDir/Paks/BaseSpecial-*/pakchunk1-BaseTable-WindowsClient_*_P.pak",
        "*/SilverPalace/Saved/_tinsley_backup/PersistentDownloadDir/Paks/BaseSpecial-*/pakchunk1-BaseTable-WindowsClient_*_P.pak",
    ]
    for root in roots:
        if not root or not os.path.isdir(root):
            continue
        for pat in patterns:
            for p in sorted(glob.glob(os.path.join(root, pat))):
                p = p.replace("\\", "/")
                if p not in out:
                    out.append(p)
    return out


def repak_path_shim(path):
    """Native Windows tools need a native path (MSYS paths are not translated)."""
    return os.path.abspath(path).replace("\\", "/")


def repak_list(repak, key, pak):
    cmd = [repak]
    if key:
        cmd += ["-a", key]
    cmd += ["list", pak]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        return None
    return [line.strip() for line in r.stdout.splitlines() if line.strip()]


def find_case_pak(repak, key, explicit_pak):
    for pak in candidate_paks(explicit_pak):
        if not os.path.exists(pak):
            continue
        entries = repak_list(repak, key, pak)
        if entries and any(e.endswith("/c_caseconfig.data") for e in entries):
            return pak, entries
    return None, None


def extract_tables(tdir, names, pak, key, repak, entries):
    os.makedirs(tdir, exist_ok=True)
    missing = [n for n in names if not os.path.exists(os.path.join(tdir, n + ".data"))]
    if not missing:
        return []
    if not pak or not entries:
        raise RuntimeError(
            "missing tables %s and no readable BaseTable pak was found" % ", ".join(missing)
        )
    if not key:
        raise RuntimeError("pak is encrypted: pass --pak-key or set TINSLEY_PAK_KEY")
    if not os.path.exists(repak):
        raise RuntimeError("repak not found at %s" % repak)
    got = []
    for n in missing:
        entry = "%s/%s.data" % (TABLE_SUBDIR, n)
        if entry not in entries:
            continue
        cmd = [repak, "-a", key, "get", pak, entry]
        r = subprocess.run(cmd, capture_output=True)
        if r.returncode != 0 or not r.stdout:
            raise RuntimeError("repak get failed for %s: %s" % (entry, r.stderr.decode("utf-8", "replace")[:200]))
        dst = os.path.join(tdir, n + ".data")
        with open(dst, "wb") as f:
            f.write(r.stdout)
        got.append(n)
    return got


# --------------------------------------------------------------------------
# enum / protocol helpers
# --------------------------------------------------------------------------

ENUM_NAMES = [
    "CaseType",
    "CaseStageAdvanceType",
    "CaseEndingType",
    "CaseClueSourceType",
    "CaseCluePutType",
    "CaseInspectCameraType",
    "CaseInspectType",
    "CaseInspectClueShowType",
    "CaseInspectClueUIType",
]


def load_lua_enums(path):
    out = {}
    try:
        text = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return out
    for name in ENUM_NAMES:
        m = re.search(r"DataEnumTypeConfig\.%s\s*=\s*\{(.*?)\}" % re.escape(name), text, re.S)
        if not m:
            continue
        vals = {}
        for em in re.finditer(r"(\w+)\s*=\s*(-?\d+)", m.group(1)):
            vals[int(em.group(2))] = em.group(1)
        if vals:
            out[name] = {str(k): vals[k] for k in sorted(vals)}
    return out


def enum_name(enums, enum, value):
    return enums.get(enum, {}).get(str(value))


def load_protocol(cmd_id_path, proto_src):
    out = {}
    try:
        text = open(cmd_id_path, encoding="utf-8", errors="replace").read()
        cmds = []
        for line in text.splitlines():
            m = re.match(r"\s*([A-Za-z0-9_]*CASE[A-Za-z0-9_]*)\s*=\s*(\d+)\s*;\s*(?://\s*(.*))?$", line)
            if m and ("CASE" in m.group(1) or "CLUE" in m.group(1)):
                cmds.append({
                    "name": m.group(1),
                    "cmd": int(m.group(2)),
                    "comment": (m.group(3) or "").strip(),
                })
        if cmds:
            out["commands"] = cmds
    except OSError:
        pass
    for key, p in (("proto", proto_src),):
        p = os.path.normpath(p)
        if os.path.exists(p):
            out[key] = {
                "path": p.replace("\\", "/"),
                "sha256": sha256_file(p),
                "bytes": os.path.getsize(p),
            }
            try:
                txt = open(p, encoding="utf-8", errors="replace").read()
                out["messages"] = re.findall(r"message\s+(\w+)", txt)
            except OSError:
                pass
    return out


def scan_lua_handlers(scripts_dir):
    """List Lua sources that reference the case protocol or case tables."""
    if not os.path.isdir(scripts_dir):
        return None
    proto_re = re.compile(r"\b(?:CS|SC)_CASE_[A-Z0-9_]+\b")
    table_re = re.compile(
        r"\b(?:C_CaseStageTable|P_CaseStageTable|C_CaseStageCluePlacement|"
        r"C_CaseUITable|C_CaseClueUITable|C_CaseConclusionUITable|"
        r"C_CaseConclusionAddButton|P_CaseTable|P_CaseClueTable|"
        r"P_CaseEvidenceTable|C_CasePerform)\b"
    )
    handler_re = re.compile(r"function\s+[A-Za-z0-9_]+:(OnCase[A-Za-z0-9_]*|OnClue[A-Za-z0-9_]*)\s*\(")
    proto_files, table_files, handlers = {}, {}, {}
    for dirpath, _dirs, files in os.walk(scripts_dir):
        for fn in sorted(files):
            if not fn.endswith(".lua"):
                continue
            p = os.path.join(dirpath, fn)
            try:
                text = open(p, encoding="utf-8", errors="replace").read()
            except OSError:
                continue
            rel = os.path.relpath(p, scripts_dir).replace("\\", "/")
            pm = sorted(set(proto_re.findall(text)))
            tm = sorted(set(table_re.findall(text)))
            if pm:
                proto_files[rel] = pm
            if tm:
                table_files[rel] = tm
            if rel in ("s_BW_C_Case.lua", "s_BW_C_NetWork.lua"):
                handlers[rel] = sorted(set(handler_re.findall(text)))
    return {
        "protocol_reference_files": proto_files,
        "table_reference_files": table_files,
        "handler_methods": handlers,
    }


def pak_hashes(repak, key, pak):
    cmd = [repak]
    if key:
        cmd += ["-a", key]
    cmd += ["hash-list", pak]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        return {}
    out = {}
    for line in r.stdout.splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) == 2 and len(parts[0]) == 64:
            out[parts[1].strip()] = parts[0].lower()
    return out


def audit_layers(repak, key, explicit_pak):
    """Report every BaseTable layer pak found, and whether it carries case tables."""
    out = []
    seen = set()
    for pak in candidate_paks(explicit_pak):
        name = os.path.basename(pak)
        if name in seen or not os.path.exists(pak):
            continue
        seen.add(name)
        entries = repak_list(repak, key, pak)
        if entries is None:
            continue
        case = [e for e in entries if "/c_case" in e or "/p_case" in e]
        m = re.search(r"_(\d+)_P\.pak$", name)
        out.append({
            "pak": name,
            "path": pak,
            "bytes": os.path.getsize(pak),
            "suffix": int(m.group(1)) if m else None,
            "entries": len(entries),
            "case_table_entries": len(case),
        })
    out.sort(key=lambda x: (x["suffix"] if x["suffix"] is not None else -1, x["pak"]))
    return out


def rel_or_abs(path):
    p = os.path.abspath(path)
    try:
        rel = os.path.relpath(p, ROOT)
    except ValueError:
        return p.replace("\\", "/")
    if rel.startswith(".."):
        return p.replace("\\", "/")
    return rel.replace("\\", "/")


# --------------------------------------------------------------------------
# small helpers
# --------------------------------------------------------------------------

def as_list(v):
    if v is None:
        return []
    return v if isinstance(v, list) else [v]


def ids_list(row, field):
    return [int(x) for x in as_list(row.get(field))]


def one(row, field, default=0):
    v = row.get(field, default)
    if isinstance(v, list):
        return v[-1] if v else default
    return v


def split_hash_ids(text):
    out = []
    for tok in str(text or "").split("#"):
        tok = tok.strip()
        if tok and re.fullmatch(r"-?\d+", tok):
            out.append(int(tok))
    return out


def task_link(action_id, action, steps):
    step_id = action.get("step_id") or ""
    step = steps.get(str(step_id))
    return {
        "action_id": str(action_id),
        "step_id": str(step_id),
        "task_id": int(step["task_id"]) if step and "task_id" in step else None,
        "task_type": action.get("task_type"),
    }


# --------------------------------------------------------------------------
# main build
# --------------------------------------------------------------------------

def build_catalog(tdir, tables, tasks, enums, protocol, lua_handlers, sources_meta):
    p_cases = by_id(tables["p_casetable"])
    c_cases = by_id(tables["c_caseuitable"])
    p_stages = by_id(tables["p_casestagetable"])
    c_stages = by_id(tables["c_casestagetable"])
    p_clues = by_id(tables["p_casecluetable"])
    p_evidence = by_id(tables["p_caseevidencetable"])
    c_clue_ui = by_id(tables["c_caseclueuitable"])
    conclusions = by_id(tables["c_caseconclusionuitable"])
    add_buttons = by_id(tables["c_caseconclusionaddbutton"])
    performances = by_id(tables["c_caseperform"])
    placements = tables["c_casestageclueplacement"].rows
    cfg = {str(r.get("Key", "")): r.get("Value", "") for r in tables["c_caseconfig"].rows if r.get("Key")}
    const = {str(r.get("Key", "")): r.get("Value", "") for r in tables["c_caseconsttable"].rows if r.get("Key")}

    cases_t = tasks.get("tasks", {}) if isinstance(tasks, dict) else {}
    steps_t = tasks.get("steps", {}) if isinstance(tasks, dict) else {}
    actions_t = tasks.get("actions", {}) if isinstance(tasks, dict) else {}

    problems = []

    def check(name, ok, detail=None, gap=False):
        rec = {
            "name": name,
            "ok": bool(ok),
            "kind": "authored_gap" if gap else "invariant",
        }
        if detail is not None:
            rec["detail"] = detail
        problems.append(rec)
        return rec

    # ---- task action indexing -------------------------------------------
    task_actions = {}
    t18_actions = []
    case_unlock = {}       # case_id -> [entry]
    case_hide = {}
    case_complete = {}     # case_id -> [{action_id, task_id, stage_id}]
    case_wait_pub = {}
    stage_complete = {}    # stage_id -> [entry]
    stage_wait_pub = {}
    clue_grant_actions = {}   # clue_id -> [entry]
    clue_cond_actions = {}

    def add(d, key, val):
        d.setdefault(int(key), []).append(val)

    for aid, a in actions_t.items():
        typ = a.get("server_target_type")
        if typ not in CASE_ACTION_TYPES and typ != STAGE_WAIT_TYPE:
            continue
        link = task_link(aid, a, steps_t)
        rec = {
            "action_id": str(aid),
            "task_id": link["task_id"],
            "step_id": link["step_id"],
            "task_type": link["task_type"],
            "target_type": a.get("target_type"),
            "server_target_type": typ,
            "map_id": a.get("map_id"),
            "server_param1": a.get("server_param1", ""),
            "server_param2": a.get("server_param2", ""),
            "server_param3": a.get("server_param3", ""),
        }
        sp1 = a.get("server_param1", "")
        sp2 = a.get("server_param2", "")
        if typ == 7:
            rec["case_id"] = int(sp1)
            task_actions[str(aid)] = rec
            add(case_unlock, rec["case_id"], link)
        elif typ == 8:
            cids = split_hash_ids(sp1)
            rec["clue_ids"] = cids
            rec["case_ids"] = sorted({one(p_clues[c], "CaseID") for c in cids if c in p_clues})
            task_actions[str(aid)] = rec
            for c in cids:
                add(clue_grant_actions, c, link)
        elif typ == 17:
            cids = split_hash_ids(sp1)
            rec["clue_ids"] = cids
            rec["case_ids"] = sorted({one(p_clues[c], "CaseID") for c in cids if c in p_clues})
            if str(sp2).strip():
                rec["mode"] = int(sp2)
            task_actions[str(aid)] = rec
            for c in cids:
                add(clue_cond_actions, c, link)
        elif typ == 34:
            rec["case_id"] = int(sp1)
            rec["stage_id"] = int(sp2)
            task_actions[str(aid)] = rec
            add(case_complete, rec["case_id"], {"action_id": str(aid), "task_id": link["task_id"], "stage_id": rec["stage_id"]})
            add(stage_complete, rec["stage_id"], link)
        elif typ == 35:
            rec["case_id"] = int(sp1)
            task_actions[str(aid)] = rec
            add(case_hide, rec["case_id"], link)
        elif typ == 36:
            rec["case_id"] = int(sp1)
            rec["stage_id"] = int(sp2)
            task_actions[str(aid)] = rec
            add(case_wait_pub, rec["case_id"], {"action_id": str(aid), "task_id": link["task_id"], "stage_id": rec["stage_id"]})
            add(stage_wait_pub, rec["stage_id"], link)
        elif typ == STAGE_WAIT_TYPE:
            rec["stage_id"] = int(sp1)
            rec["note"] = "server_param1 resolves to P_CaseStageTable; semantics not in CASES.md"
            t18_actions.append(rec)

    # ---- validation of task actions -------------------------------------
    bad7 = [r["action_id"] for r in task_actions.values() if r["server_target_type"] == 7 and r["case_id"] not in p_cases]
    bad8 = [(r["action_id"], c) for r in task_actions.values() if r["server_target_type"] == 8 for c in r["clue_ids"] if c not in p_clues]
    bad17 = [(r["action_id"], c) for r in task_actions.values() if r["server_target_type"] == 17 for c in r["clue_ids"] if c not in p_clues]
    bad34 = []
    for r in task_actions.values():
        if r["server_target_type"] != 34:
            continue
        st = p_stages.get(r["stage_id"])
        if r["case_id"] not in p_cases:
            bad34.append((r["action_id"], "case", r["case_id"]))
        elif st is None:
            bad34.append((r["action_id"], "stage", r["stage_id"]))
        elif one(st, "CaseID") != r["case_id"]:
            bad34.append((r["action_id"], "case-stage-mismatch", r["stage_id"]))
    bad35 = [r["action_id"] for r in task_actions.values() if r["server_target_type"] == 35 and r["case_id"] not in p_cases]
    bad36 = []
    for r in task_actions.values():
        if r["server_target_type"] != 36:
            continue
        st = p_stages.get(r["stage_id"])
        if r["case_id"] not in p_cases:
            bad36.append((r["action_id"], "case", r["case_id"]))
        elif st is None:
            bad36.append((r["action_id"], "stage", r["stage_id"]))
        elif one(st, "CaseID") != r["case_id"]:
            bad36.append((r["action_id"], "case-stage-mismatch", r["stage_id"]))
    bad18 = [(r["action_id"], r["stage_id"]) for r in t18_actions if r["stage_id"] not in p_stages]

    check("task_actions.type7_case_refs_exist", not bad7, {"count": sum(1 for r in task_actions.values() if r["server_target_type"] == 7), "missing": bad7})
    check("task_actions.type8_clue_refs_exist", not bad8, {"count": sum(1 for r in task_actions.values() if r["server_target_type"] == 8), "missing": bad8})
    check("task_actions.type17_clue_refs_exist", not bad17, {"count": sum(1 for r in task_actions.values() if r["server_target_type"] == 17), "missing": bad17})
    check("task_actions.type34_case_and_stage_refs_exist", not bad34, {"count": sum(1 for r in task_actions.values() if r["server_target_type"] == 34), "bad": bad34})
    check("task_actions.type35_case_refs_exist", not bad35, {"count": sum(1 for r in task_actions.values() if r["server_target_type"] == 35), "missing": bad35})
    check("task_actions.type36_case_and_stage_refs_exist", not bad36, {"count": sum(1 for r in task_actions.values() if r["server_target_type"] == 36), "bad": bad36})
    check("task_actions.type18_stage_refs_exist", not bad18, {"count": len(t18_actions), "missing": bad18})

    # Type 34 must reference Task-advance stages, type 36 Publish-advance stages.
    t34_adv = sorted({one(p_stages[r["stage_id"]], "StageAdvanceType") for r in task_actions.values() if r["server_target_type"] == 34 and r["stage_id"] in p_stages})
    t36_adv = sorted({one(p_stages[r["stage_id"]], "StageAdvanceType") for r in task_actions.values() if r["server_target_type"] == 36 and r["stage_id"] in p_stages})
    check("type34_targets_are_Task_advance_stages", t34_adv == [2], {"observed_advance_types": t34_adv, "task_advance_enum": enum_name(enums, "CaseStageAdvanceType", 2)})
    check("type36_targets_are_Publish_advance_stages", t36_adv == [3], {"observed_advance_types": t36_adv, "publish_advance_enum": enum_name(enums, "CaseStageAdvanceType", 3)})

    # ---- structural validation ------------------------------------------
    p_case_ids = set(p_cases)
    c_case_ids = set(c_cases)
    check("case_ids_match_p_and_c", p_case_ids == c_case_ids, {"p_only": sorted(p_case_ids - c_case_ids), "c_only": sorted(c_case_ids - p_case_ids)})
    check("clue_ids_match_p_and_c", set(p_clues) == set(c_clue_ui), {"p_only": sorted(set(p_clues) - set(c_clue_ui)), "c_only": sorted(set(c_clue_ui) - set(p_clues))})

    # client stage -> server stage
    missing_server_for_client = []
    for sid, r in c_stages.items():
        ss = one(r, "ServerStageID")
        if ss not in p_stages:
            missing_server_for_client.append({"client_stage_id": sid, "server_stage_id": ss})
    check("client_stage_server_stage_refs_exist", not missing_server_for_client, {"missing": missing_server_for_client}, gap=True)

    referenced_server = {one(r, "ServerStageID") for r in c_stages.values()}
    server_without_client = sorted(set(p_stages) - referenced_server)
    with_client = {sid: sorted(cid for cid, r in c_stages.items() if one(r, "ServerStageID") == sid) for sid in p_stages}

    # c_caseuitable StageIDList coverage
    listed_client_stages = set()
    for cid, r in c_cases.items():
        listed_client_stages |= set(ids_list(r, "StageIDList"))
    bad_case_stage = [(cid, sid) for cid, r in c_cases.items() for sid in ids_list(r, "StageIDList") if sid not in c_stages]
    check("client_case_StageIDList_refs_exist", not bad_case_stage, {"missing": bad_case_stage})
    client_stages_not_listed = sorted(set(c_stages) - listed_client_stages)
    check("all_client_stages_listed_in_case_ui", not client_stages_not_listed, {"unlisted": client_stages_not_listed}, gap=True)

    # server stage graph and clue refs
    bad_stage_refs = []
    for sid, r in p_stages.items():
        for nxt in ids_list(r, "NextStageList"):
            if nxt not in p_stages:
                bad_stage_refs.append({"stage_id": sid, "kind": "next_missing", "ref": nxt})
            elif one(p_stages[nxt], "CaseID") != one(r, "CaseID"):
                bad_stage_refs.append({"stage_id": sid, "kind": "next_other_case", "ref": nxt})
        for c in ids_list(r, "ClueIDList"):
            if c not in p_clues:
                bad_stage_refs.append({"stage_id": sid, "kind": "clue_missing", "ref": c})
        for c in ids_list(r, "GiveClueIDList"):
            if c not in p_clues:
                bad_stage_refs.append({"stage_id": sid, "kind": "give_clue_missing", "ref": c})
    check("server_stage_refs_exist", not bad_stage_refs, {"bad": bad_stage_refs})

    bad_starts = []
    unreachable = {}
    for cid, r in p_cases.items():
        start = one(r, "StartStage", 0)
        if not start:
            continue
        if start not in p_stages:
            bad_starts.append({"case_id": cid, "start_stage": start})
            continue
        seen, stack = set(), [start]
        while stack:
            cur = stack.pop()
            if cur in seen or cur not in p_stages:
                continue
            seen.add(cur)
            stack.extend(ids_list(p_stages[cur], "NextStageList"))
        own = {sid for sid, sr in p_stages.items() if one(sr, "CaseID") == cid}
        miss = sorted(own - seen)
        if miss:
            unreachable[str(cid)] = miss
    check("case_start_stage_refs_exist", not bad_starts, {"bad": bad_starts})
    check("all_server_stages_reachable_from_start", not unreachable, {"unreachable": unreachable})

    # places where p_case stage has no StartStage / no stages
    cases_without_start = sorted(cid for cid, r in p_cases.items() if not one(r, "StartStage", 0))
    cases_without_stages = sorted(cid for cid in p_cases if not any(one(r, "CaseID") == cid for r in p_stages.values()))

    # client stage form refs
    bad_client_refs = []
    for sid, r in c_stages.items():
        for b in ids_list(r, "AddButtonIDList"):
            if b not in add_buttons:
                bad_client_refs.append({"stage_id": sid, "kind": "add_button", "ref": b})
        for c in ids_list(r, "ClueIDList") + ids_list(r, "UnlockClueID"):
            if c not in p_clues:
                bad_client_refs.append({"stage_id": sid, "kind": "clue", "ref": c})
        for c in ids_list(r, "ConclusionIDList"):
            if c not in conclusions:
                bad_client_refs.append({"stage_id": sid, "kind": "conclusion", "ref": c})
        perf = one(r, "StagePerformID", 0)
        if perf and perf not in performances:
            bad_client_refs.append({"stage_id": sid, "kind": "perform", "ref": perf})
    for cid, r in c_cases.items():
        for field in ("InitialPerformID", "AcceptPerformID"):
            v = one(r, field, 0)
            if v and v not in performances:
                bad_client_refs.append({"case_id": cid, "kind": field, "ref": v})
    check("client_stage_and_case_ui_refs_exist", not bad_client_refs, {"bad": bad_client_refs})

    # placement overrides
    bad_place = []
    for r in placements:
        pid = one(r, "ID")
        cid, sid, clue = one(r, "CaseID"), one(r, "StageID"), one(r, "ClueID")
        if cid not in p_cases:
            bad_place.append({"placement_id": pid, "kind": "case", "ref": cid})
        if sid not in c_stages:
            bad_place.append({"placement_id": pid, "kind": "client_stage", "ref": sid})
        if clue not in p_clues:
            bad_place.append({"placement_id": pid, "kind": "clue", "ref": clue})
        if sid in c_stages and cid in p_cases:
            # owning case via server stage
            ss = one(c_stages[sid], "ServerStageID")
            owner = one(p_stages[ss], "CaseID") if ss in p_stages else None
            if owner != cid:
                bad_place.append({"placement_id": pid, "kind": "case_stage_owner_mismatch", "case": cid, "stage_owner": owner})
        if clue in p_clues and cid in p_cases and one(p_clues[clue], "CaseID") != cid:
            bad_place.append({"placement_id": pid, "kind": "case_clue_owner_mismatch", "case": cid, "clue_owner": one(p_clues[clue], "CaseID")})
    check("placement_override_refs_exist", not bad_place, {"count": len(placements), "bad": bad_place})

    # evidence rows
    bad_evidence = []
    for eid, r in p_evidence.items():
        cid = one(r, "CaseID")
        if cid not in p_cases:
            bad_evidence.append({"evidence_id": eid, "case_id": cid})
        if eid not in by_id(tables["c_caseevidenceuitable"]):
            bad_evidence.append({"evidence_id": eid, "kind": "missing_client_ui"})
    check("evidence_rows_resolve", not bad_evidence, {"count": len(p_evidence), "bad": bad_evidence})

    # clue coverage by acquisition mechanisms
    clue_granted_by_action = set(clue_grant_actions)
    clue_give_stages = {}
    for sid, r in p_stages.items():
        for c in ids_list(r, "GiveClueIDList"):
            clue_give_stages.setdefault(c, []).append(sid)
    clue_required_stages = {}
    for sid, r in p_stages.items():
        for c in ids_list(r, "ClueIDList"):
            clue_required_stages.setdefault(c, []).append(sid)
    clues_without_grant = sorted(set(p_clues) - clue_granted_by_action - set(clue_give_stages))
    clues_granted_by_stage_only = sorted(set(clue_give_stages) - clue_granted_by_action)
    check("all_clues_have_grant_source", not clues_without_grant, {"without_grant": clues_without_grant, "granted_by_stage_only": clues_granted_by_stage_only}, gap=True)
    dup_grant_clues = {str(c): sorted({e["action_id"] for e in v}) for c, v in clue_grant_actions.items() if len({e["action_id"] for e in v}) > 1}
    check("no_clue_granted_by_multiple_actions", not dup_grant_clues, {"clues": dup_grant_clues}, gap=True)

    # stage coverage by action types 34/36 vs authored advance types
    task_adv_stages = sorted(sid for sid, r in p_stages.items() if one(r, "StageAdvanceType") == 2)
    pub_adv_stages = sorted(sid for sid, r in p_stages.items() if one(r, "StageAdvanceType") == 3)
    cov34 = sorted(set(stage_complete) & set(p_stages))
    cov36 = sorted(set(stage_wait_pub) & set(p_stages))
    check("type34_covers_all_Task_advance_stages", set(task_adv_stages) <= set(cov34), {"authored": len(task_adv_stages), "referenced": len(cov34), "unreferenced": sorted(set(task_adv_stages) - set(cov34))})
    check("type36_covers_all_Publish_advance_stages", set(pub_adv_stages) <= set(cov36), {"authored": len(pub_adv_stages), "referenced": len(cov36), "unreferenced": sorted(set(pub_adv_stages) - set(cov36))})

    # advance/ending/clue enum coverage
    known_adv = {int(k) for k in enums.get("CaseStageAdvanceType", {})}
    adv_unknown = {}
    for sid, r in p_stages.items():
        v = one(r, "StageAdvanceType")
        if v not in known_adv:
            adv_unknown.setdefault(str(v), []).append(sid)
    check("stage_advance_types_known", not adv_unknown, {"unknown": adv_unknown}, gap=True)
    known_end = {int(k) for k in enums.get("CaseEndingType", {})} | {0}
    end_unknown = {}
    for sid, r in p_stages.items():
        v = one(r, "EndingType", 0)
        if v not in known_end:
            end_unknown.setdefault(str(v), []).append(sid)
    check("ending_types_known", not end_unknown, {"unknown": end_unknown})
    known_case_type = {int(k) for k in enums.get("CaseType", {})}
    case_type_unknown = sorted({one(r, "CaseType") for r in p_cases.values()} - known_case_type) if known_case_type else []
    if known_case_type:
        check("case_types_known", not case_type_unknown, {"unknown": case_type_unknown})
    known_src = {int(k) for k in enums.get("CaseClueSourceType", {})}
    known_put = {int(k) for k in enums.get("CaseCluePutType", {})}
    clue_enum_unknown = sorted({one(r, "ClueSourceType") for r in p_clues.values()} - known_src) + sorted({one(r, "CluePutType") for r in p_clues.values()} - known_put) if known_src and known_put else []

    # AfterTaskID populated?
    after_task_rows = {str(sid): ids_list(r, "AfterTaskID") for sid, r in p_stages.items() if ids_list(r, "AfterTaskID")}
    check("after_task_ids_present", bool(after_task_rows), {"rows": len(after_task_rows), "detail": "P_CaseStageTable field 9 (AfterTaskID) has no populated row in this table layer" if not after_task_rows else "populated"}, gap=True)

    # task links complete?
    orphan_action_steps = sorted({r["action_id"] for r in task_actions.values() if r["task_id"] is None})

    # ---- assemble stage / clue / case records ----------------------------
    server_stages = {}
    for sid in sorted(p_stages):
        r = p_stages[sid]
        adv = one(r, "StageAdvanceType")
        ending = one(r, "EndingType", 0)
        server_stages[str(sid)] = {
            "id": sid,
            "case_id": one(r, "CaseID"),
            "clue_ids": ids_list(r, "ClueIDList"),
            "next_stage_ids": ids_list(r, "NextStageList"),
            "advance_type": adv,
            "advance_type_name": enum_name(enums, "CaseStageAdvanceType", adv),
            "reminder": one(r, "Reminder", 0),
            "ending_type": ending,
            "ending_type_name": enum_name(enums, "CaseEndingType", ending) if ending else None,
            "give_clue_ids": ids_list(r, "GiveClueIDList"),
            "after_task_ids": ids_list(r, "AfterTaskID"),
            "client_stage_ids": with_client.get(sid, []),
            "quest_complete_stage_actions": [
                {"action_id": a["action_id"], "task_id": a["task_id"]}
                for a in stage_complete.get(sid, [])
            ],
            "quest_wait_publish_actions": [
                {"action_id": a["action_id"], "task_id": a["task_id"]}
                for a in stage_wait_pub.get(sid, [])
            ],
            "quest_wait_stage_type18_actions": [
                {"action_id": a["action_id"], "task_id": a["task_id"]}
                for a in t18_actions if a["stage_id"] == sid
            ],
        }

    client_stages = {}
    for sid in sorted(c_stages):
        r = c_stages[sid]
        ss = one(r, "ServerStageID")
        owner = one(p_stages[ss], "CaseID") if ss in p_stages else None
        if owner is None:
            for cid, cr in c_cases.items():
                if sid in ids_list(cr, "StageIDList"):
                    owner = cid
                    break
        client_stages[str(sid)] = {
            "id": sid,
            "server_stage_id": ss,
            "server_stage_exists": ss in p_stages,
            "case_id": owner,
            "listed_in_case_ui": sid in listed_client_stages,
            "add_button_ids": ids_list(r, "AddButtonIDList"),
            "pre_line_ids": ids_list(r, "PreLineIDList"),
            "post_line_ids": ids_list(r, "PostLineIDList"),
            "clue_ids": ids_list(r, "ClueIDList"),
            "conclusion_ids": ids_list(r, "ConclusionIDList"),
            "unlock_clue_ids": ids_list(r, "UnlockClueID"),
            "scenario_id": one(r, "ScenarioID", 0),
            "stage_perform_id": one(r, "StagePerformID", 0),
            "case_board_is_lock": bool(one(r, "CaseBoardIsLock", 0)),
            "error_scenario_ids": [str(x) for x in as_list(r.get("ErrorScenarioID"))],
        }

    # add-button / conclusion reverse indexes
    addbtn_by_clue = {}
    for bid, r in add_buttons.items():
        for c in ids_list(r, "ClueIDList") + ids_list(r, "UnlockClueID"):
            addbtn_by_clue.setdefault(c, []).append(bid)
    place_by_clue = {}
    for r in placements:
        place_by_clue.setdefault(one(r, "ClueID"), []).append(one(r, "ID"))

    clues = {}
    for cid in sorted(p_clues):
        r = p_clues[cid]
        ui = c_clue_ui.get(cid, {})
        src = one(r, "ClueSourceType")
        put = one(r, "CluePutType")
        clues[str(cid)] = {
            "id": cid,
            "case_id": one(r, "CaseID"),
            "source_type": src,
            "source_type_name": enum_name(enums, "CaseClueSourceType", src),
            "put_type": put,
            "put_type_name": enum_name(enums, "CaseCluePutType", put),
            "auto_unlock_case": one(r, "AutoUnlockCase", 0),
            "client": {
                "node_ids": ids_list(ui, "NodeID"),
                "card_name_id": one(ui, "CardNameID", 0),
                "detail_desc_id": one(ui, "DetailDescID", 0),
                "scenario_id": one(ui, "ScenarioID", 0),
                "conflict_scenario_id": one(ui, "ConflictScenarioID", 0),
                "error_add_btn_scenario_id": one(ui, "ErrorAddbtnScenarioID", 0),
                "show_reminder": bool(one(ui, "ShowReminder", 0)),
                "card_image_path": ui.get("CardImagePath"),
            },
            "grant_action_ids": sorted({e["action_id"] for e in clue_grant_actions.get(cid, [])}),
            "condition_action_ids": sorted({e["action_id"] for e in clue_cond_actions.get(cid, [])}),
            "give_clue_stage_ids": sorted(clue_give_stages.get(cid, [])),
            "required_by_stage_ids": sorted(clue_required_stages.get(cid, [])),
            "client_stage_clue_ids": sorted(sid for sid, sr in c_stages.items() if cid in ids_list(sr, "ClueIDList")),
            "client_stage_unlock_clue_ids": sorted(sid for sid, sr in c_stages.items() if cid in ids_list(sr, "UnlockClueID")),
            "add_button_ids": sorted(addbtn_by_clue.get(cid, [])),
            "placement_override_ids": sorted(place_by_clue.get(cid, [])),
        }

    cases = {}
    for cid in sorted(p_cases):
        r = p_cases[cid]
        cr = c_cases.get(cid, {})
        ct = one(r, "CaseType")
        client_stage_ids = ids_list(cr, "StageIDList")
        server_stage_ids = sorted(sid for sid, sr in p_stages.items() if one(sr, "CaseID") == cid)
        clue_ids = sorted(c for c, cl in p_clues.items() if one(cl, "CaseID") == cid)
        ev_ids = sorted(e for e, ev in p_evidence.items() if one(ev, "CaseID") == cid)
        grant_entries = []
        for c in clue_ids:
            for e in clue_grant_actions.get(c, []):
                grant_entries.append(e)
        grant_ids = sorted({e["action_id"] for e in grant_entries})
        cond_ids = sorted({e["action_id"] for c in clue_ids for e in clue_cond_actions.get(c, [])})
        all_tasks = set()
        for e in case_unlock.get(cid, []) + case_hide.get(cid, []):
            if e.get("task_id") is not None:
                all_tasks.add(e["task_id"])
        for e in case_complete.get(cid, []) + case_wait_pub.get(cid, []):
            if e.get("task_id") is not None:
                all_tasks.add(e["task_id"])
        for aid in grant_ids + cond_ids:
            tid = task_actions[aid]["task_id"]
            if tid is not None:
                all_tasks.add(tid)
        cases[str(cid)] = {
            "id": cid,
            "case_type": ct,
            "case_type_name": enum_name(enums, "CaseType", ct),
            "server": {
                "start_stage": one(r, "StartStage", 0) or None,
                "multi_ending": one(r, "MultiEnding", 0),
                "save_stages": ids_list(r, "SaveStage"),
                "reward": one(r, "Reward", 0),
            },
            "client": {k: v for k, v in cr.items() if k != "ID"},
            "start_stage_id": one(r, "StartStage", 0) or None,
            "server_stage_ids": server_stage_ids,
            "client_stage_ids": client_stage_ids,
            "clue_ids": clue_ids,
            "evidence_ids": ev_ids,
            "task_ids": sorted(all_tasks),
            "actions": {
                "unlock_case": [{"action_id": e["action_id"], "task_id": e["task_id"], "step_id": e["step_id"]} for e in case_unlock.get(cid, [])],
                "hide_case": [{"action_id": e["action_id"], "task_id": e["task_id"], "step_id": e["step_id"]} for e in case_hide.get(cid, [])],
                "grant_clue_action_ids": grant_ids,
                "clue_condition_action_ids": cond_ids,
                "complete_task_stage": sorted(case_complete.get(cid, []), key=lambda e: e["action_id"]),
                "wait_publish_stage": sorted(case_wait_pub.get(cid, []), key=lambda e: e["action_id"]),
            },
        }

    evidence = {}
    ev_ui = by_id(tables["c_caseevidenceuitable"]) if "c_caseevidenceuitable" in tables else {}
    for eid in sorted(p_evidence):
        r = p_evidence[eid]
        evidence[str(eid)] = {
            "id": eid,
            "case_id": one(r, "CaseID"),
            "client": {k: v for k, v in ev_ui.get(eid, {}).items() if k != "ID"},
        }

    placement_rows = []
    for r in placements:
        sid = one(r, "StageID")
        ss = one(c_stages[sid], "ServerStageID") if sid in c_stages else None
        owner = one(p_stages[ss], "CaseID") if ss in p_stages else None
        placement_rows.append({
            "id": one(r, "ID"),
            "case_id": one(r, "CaseID"),
            "client_stage_id": sid,
            "stage_exists": sid in c_stages,
            "stage_case_id": owner,
            "clue_id": one(r, "ClueID"),
            "node_id": one(r, "NodeID"),
            "order": one(r, "Order", 0),
        })
    placement_rows.sort(key=lambda x: x["id"])

    perf = {
        str(p): {
            "id": p,
            "path": r.get("Path"),
            "audio_ids": [str(x) for x in as_list(r.get("AudioIdList"))],
            "name_id": one(r, "NameID", 0),
            "skip_delay": one(r, "SkipDelay", 0),
        }
        for p, r in sorted(performances.items())
    }
    conc = {str(c): {k: v for k, v in r.items() if k != "ID"} for c, r in sorted(conclusions.items())}
    addb = {str(b): {k: v for k, v in r.items() if k != "ID"} for b, r in sorted(add_buttons.items())}

    inspection = {}
    if "c_caseinspecttable" in tables:
        inspection["scene_table"] = {str(i): {k: v for k, v in r.items() if k != "ID"} for i, r in sorted(by_id(tables["c_caseinspecttable"]).items())}
    if "c_caseinspectcluetable" in tables:
        inspection["clue_table"] = {str(i): {k: v for k, v in r.items() if k != "ID"} for i, r in sorted(by_id(tables["c_caseinspectcluetable"]).items())}
    if "c_caseinspectobjectuitable" in tables:
        inspection["object_ui"] = {str(i): {k: v for k, v in r.items() if k != "ID"} for i, r in sorted(by_id(tables["c_caseinspectobjectuitable"]).items())}
    if "c_caseinspectconfig" in tables:
        inspection["config"] = {str(r.get("Key", "")): r.get("Value", "") for r in tables["c_caseinspectconfig"].rows if r.get("Key")}
    if "c_caseinspectcameratracktable" in tables:
        inspection["camera_tracks"] = {str(i): {k: v for k, v in r.items() if k != "ID"} for i, r in sorted(by_id(tables["c_caseinspectcameratracktable"]).items())}
    if "c_caseinspectfovzoomtable" in tables:
        inspection["fov_zooms"] = {str(i): {k: v for k, v in r.items() if k != "ID"} for i, r in sorted(by_id(tables["c_caseinspectfovzoomtable"]).items())}
    if "c_caseinspectcluetable" in tables:
        insp_ids = {one(r, "ID") for r in tables["c_caseinspectcluetable"].rows}
        if not (insp_ids & set(p_clues)):
            inspection["note"] = "C_CaseInspectClueTable IDs (1..%d) do not overlap P_CaseClueTable clue IDs; they are inspect-scene clue rows, not board clues" % len(insp_ids)

    # ---- gaps computed from the data -------------------------------------
    gaps = []
    if adv_unknown:
        gaps.append({"kind": "unknown_stage_advance_type", "values": {k: len(v) for k, v in adv_unknown.items()}, "stage_ids": sorted(s for v in adv_unknown.values() for s in v), "note": "StageAdvanceType value not present in DataEnumTypeConfig.CaseStageAdvanceType (Auto=1, Task=2, Publish=3)"})
    if missing_server_for_client:
        gaps.append({"kind": "client_stage_without_server_stage", "items": missing_server_for_client, "note": "C_CaseStageTable.ServerStageID has no P_CaseStageTable row"})
    if server_without_client:
        gaps.append({"kind": "server_stage_without_client_stage", "stage_ids": server_without_client, "note": "no C_CaseStageTable row points at this ServerStageID"})
    if cases_without_start:
        gaps.append({"kind": "case_without_start_stage", "case_ids": cases_without_start, "no_stage_cases": cases_without_stages, "note": "P_CaseTable.StartStage is absent/0; no root stage can be derived"})
    if unreachable:
        gaps.append({"kind": "unreachable_server_stages", "by_case": unreachable})
    if clues_without_grant:
        gaps.append({"kind": "clue_without_grant_source", "clue_ids": clues_without_grant, "note": "no server_target_type 8 action and no P_CaseStageTable.GiveClueIDList entry grants these clues"})
    if dup_grant_clues:
        gaps.append({"kind": "clue_granted_by_multiple_actions", "clues": dup_grant_clues})
    t17_mode2 = sorted(r["action_id"] for r in task_actions.values() if r["server_target_type"] == 17 and r.get("mode") == 2)
    if t17_mode2:
        gaps.append({"kind": "type17_condition_mode_2", "action_ids": t17_mode2, "note": "explicit mode 2 semantics unrecovered (see CASES.md)"})
    if not after_task_rows:
        gaps.append({"kind": "after_task_ids_unpopulated", "table": "p_casestagetable", "field": "AfterTaskID (9)", "rows": 0, "note": "no stage row carries follow-up task IDs; task links below are derived only from task action parameters and P_CaseStageTable.ClueIDList/GiveClueIDList"})
    if t18_actions:
        gaps.append({"kind": "undocumented_stage_wait_action_type", "server_target_type": STAGE_WAIT_TYPE, "action_ids": sorted(r["action_id"] for r in t18_actions), "stage_ids": sorted({r["stage_id"] for r in t18_actions}), "note": "server_param1 is a P_CaseStageTable ID in every row; not listed among the documented case action types"})
    no_unlock = sorted(cid for cid in p_cases if cid not in case_unlock)
    if no_unlock:
        gaps.append({"kind": "case_without_type7_unlock_action", "case_ids": no_unlock, "auto_unlock_clues": {str(c): one(p_clues[c], "AutoUnlockCase") for c in p_clues if one(p_clues[c], "CaseID") in no_unlock and one(p_clues[c], "AutoUnlockCase")}, "note": "no server_target_type 7 action references these cases; AutoUnlockCase flags on their clues are the only authored unlock path found"})
    if client_stages_not_listed:
        gaps.append({"kind": "client_stage_not_in_case_ui_stage_list", "client_stage_ids": client_stages_not_listed})
    gaps.append({"kind": "case_route_tables_unavailable", "fields": ["C_CaseStageTable.PreLineIDList", "C_CaseStageTable.PostLineIDList"], "note": "line-group IDs index CaseRoute_<CaseID> tables; no such table is present in the extracted table set or the BaseTable pak listing"})
    if "c_caseinspectcluetable" in tables and "note" in inspection:
        gaps.append({"kind": "inspect_clue_ids_separate_namespace", "note": inspection["note"]})
    if clue_enum_unknown:
        gaps.append({"kind": "unknown_clue_enum_values", "values": clue_enum_unknown})
    if end_unknown:
        gaps.append({"kind": "unknown_ending_type", "values": {k: len(v) for k, v in end_unknown.items()}})
    if case_type_unknown:
        gaps.append({"kind": "unknown_case_type", "values": case_type_unknown})

    counts = {
        "cases": len(cases),
        "clues": len(clues),
        "server_stages": len(server_stages),
        "client_stages": len(client_stages),
        "evidence": len(evidence),
        "placement_overrides": len(placement_rows),
        "performances": len(perf),
        "conclusions": len(conc),
        "add_buttons": len(addb),
        "task_actions_indexed": len(task_actions),
        "task_actions_type18": len(t18_actions),
        "tasks_referenced": len({t for c in cases.values() for t in c["task_ids"]}),
    }

    failed_invariants = [p for p in problems if not p["ok"] and p["kind"] == "invariant"]
    observed_gaps = [p for p in problems if not p["ok"] and p["kind"] == "authored_gap"]

    return {
        "schema_version": 1,
        "generator": "tools/capture/extract_case_catalog.py",
        "sources": sources_meta,
        "enums": enums,
        "protocol": protocol,
        "client_lua_handlers": lua_handlers,
        "summary": counts,
        "validation": {
            "invariants_passed": not failed_invariants,
            "invariant_failures": len(failed_invariants),
            "observed_gap_checks": len(observed_gaps),
            "checks": problems,
        },
        "cases": cases,
        "clues": clues,
        "server_stages": server_stages,
        "client_stages": client_stages,
        "evidence": evidence,
        "placements": placement_rows,
        "performances": perf,
        "conclusions": conc,
        "add_buttons": addb,
        "case_config": cfg,
        "case_const": const,
        "inspection": inspection,
        "task_actions": task_actions,
        "type18_stage_actions": sorted(t18_actions, key=lambda r: r["action_id"]),
        "gaps": gaps,
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--tables-dir", default=os.path.join(ROOT, "recon", "tables_case"),
                    help="directory holding the extracted *.data case tables")
    ap.add_argument("--pak", default=None, help="BaseTable pak used for provenance (and to fetch missing tables)")
    ap.add_argument("--pak-key", default=None, help="AES key for the pak (default: env / recon/pak_keys_live.json mainKey)")
    ap.add_argument("--repak", default=os.path.join(ROOT, "tools", "bin", "repak.exe"))
    ap.add_argument("--no-extract", action="store_true",
                    help="never call repak; fail if a core table is missing and skip pak provenance")
    ap.add_argument("--no-layer-audit", action="store_true",
                    help="skip listing the other BaseTable layer paks for provenance")
    ap.add_argument("--tasks", default=os.path.join(ROOT, "data", "tasks.json"))
    ap.add_argument("--enum-lua", default=os.path.join(ROOT, "recon", "scripts_src", "DataEnumTypeConfig.lua"))
    ap.add_argument("--cmd-id-proto", default=os.path.join(
        ROOT, "recon", "project_extract", "SilverPalace", "Content", "Proto", "comm", "cmd_id.proto"))
    ap.add_argument("--case-proto", default=os.path.join(
        ROOT, "recon", "project_extract", "SilverPalace", "Content", "Proto", "cs", "cs_case.proto"))
    ap.add_argument("--scripts-dir", default=os.path.join(ROOT, "recon", "scripts_src"))
    ap.add_argument("--no-scan-lua", action="store_true")
    ap.add_argument("--out", default=os.path.join(ROOT, "data", "case_catalog.json"))
    a = ap.parse_args()

    tdir = repak_path_shim(a.tables_dir)
    os.makedirs(tdir, exist_ok=True)

    need = [n for n in ALL_TABLES if not os.path.exists(os.path.join(tdir, n + ".data"))]
    pak_used = None
    pak_entries = None
    pak_hashes_map = {}
    key = None
    repak = repak_path_shim(a.repak)

    # 1. make sure the tables exist, fetching from the BaseTable pak if needed
    if (need or not a.no_extract) and not a.no_extract:
        key = pak_key_candidates(a.pak_key)
        if os.path.exists(repak):
            pak_used, pak_entries = find_case_pak(repak, key, a.pak)
            if pak_used:
                if need:
                    got = extract_tables(tdir, need, pak_used, key, repak, set(pak_entries))
                    print("extracted %d table(s) from %s" % (len(got), pak_used), file=sys.stderr)
                pak_hashes_map = pak_hashes(repak, key, pak_used)

    missing_core = [n for n in CORE_TABLES if not os.path.exists(os.path.join(tdir, n + ".data"))]
    if missing_core:
        print("missing core case tables in %s: %s" % (tdir, ", ".join(missing_core)), file=sys.stderr)
        print("supply --pak/--pak-key or extract them with repak first", file=sys.stderr)
        return 2

    tables = {}
    table_meta = {}
    missing_aux = []
    pak_match = {}
    for n in ALL_TABLES:
        p = os.path.join(tdir, n + ".data")
        if not os.path.exists(p):
            if n in AUX_TABLES:
                missing_aux.append(n)
                continue
            print("missing required table:", n, file=sys.stderr)
            return 2
        t = Table(p)
        tables[n] = t
        table_meta[n] = {
            "path": rel_or_abs(p),
            "bytes": t.size,
            "sha256": t.sha256,
            "rows": len(t.rows),
            "schema_message": t.message,
            "fields": len(t.fields),
        }
        if pak_hashes_map:
            entry = "%s/%s.data" % (TABLE_SUBDIR, n)
            ph = pak_hashes_map.get(entry)
            if ph is not None:
                pak_match[n] = (ph == t.sha256)

    tasks = load_json(a.tasks)
    if not isinstance(tasks, dict) or not all(k in tasks for k in ("tasks", "steps", "actions")):
        print("warning: %s missing or invalid; task action links omitted" % a.tasks, file=sys.stderr)
        tasks = {"tasks": {}, "steps": {}, "actions": {}}

    enums = load_lua_enums(a.enum_lua)
    if not enums:
        print("warning: no case enums parsed from %s" % a.enum_lua, file=sys.stderr)
    protocol = load_protocol(a.cmd_id_proto, a.case_proto)
    lua_handlers = None if a.no_scan_lua else scan_lua_handlers(a.scripts_dir)

    pak_meta = None
    layer_audit = None
    if pak_used:
        m = re.search(r"_(\d+)_P\.pak$", os.path.basename(pak_used))
        pak_meta = {
            "path": pak_used,
            "name": os.path.basename(pak_used),
            "sha256": sha256_file(pak_used),
            "bytes": os.path.getsize(pak_used),
            "patch_suffix": int(m.group(1)) if m else None,
            "entries": len(pak_entries or []),
            "table_subdir": TABLE_SUBDIR,
            "entry_hash_matches_extracted": pak_match,
            "all_entry_hashes_match": bool(pak_match) and all(pak_match.values()),
        }
        if not a.no_layer_audit:
            layer_audit = audit_layers(repak, key, a.pak)

    sources_meta = {
        "tables": table_meta,
        "missing_auxiliary_tables": missing_aux,
        "base_table_pak": pak_meta,
        "base_table_layer_audit": layer_audit,
        "tasks_json": {
            "path": rel_or_abs(a.tasks) if os.path.exists(a.tasks) else a.tasks,
            "sha256": sha256_file(a.tasks) if os.path.exists(a.tasks) else None,
            "tasks": len(tasks.get("tasks", {})),
            "steps": len(tasks.get("steps", {})),
            "actions": len(tasks.get("actions", {})),
        },
        "enum_lua": {
            "path": rel_or_abs(a.enum_lua) if os.path.exists(a.enum_lua) else a.enum_lua,
            "sha256": sha256_file(a.enum_lua) if os.path.exists(a.enum_lua) else None,
        },
    }

    catalog = build_catalog(tdir, tables, tasks, enums, protocol, lua_handlers, sources_meta)

    out = os.path.abspath(a.out)
    os.makedirs(os.path.dirname(out), exist_ok=True)
    tmp = out + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(catalog, f, ensure_ascii=False, indent=1)
        f.write("\n")
    os.replace(tmp, out)

    s = catalog["summary"]
    print("wrote %s (%d bytes)" % (out, os.path.getsize(out)))
    print("cases %d  clues %d  server_stages %d  client_stages %d  evidence %d  placements %d"
          % (s["cases"], s["clues"], s["server_stages"], s["client_stages"], s["evidence"], s["placement_overrides"]))
    print("task actions indexed %d  type18 stage actions %d  tasks referenced %d"
          % (s["task_actions_indexed"], s["task_actions_type18"], s["tasks_referenced"]))
    if pak_meta:
        print("pak provenance: %s (suffix %s), table hashes match pak: %s"
              % (pak_meta["name"], pak_meta["patch_suffix"], pak_meta["all_entry_hashes_match"]))
    if layer_audit:
        layers = [str(x["suffix"]) for x in layer_audit if x["case_table_entries"]]
        print("layer audit: %d BaseTable paks, case tables present only in suffix(es): %s"
              % (len(layer_audit), ",".join(layers) or "none"))
    v = catalog["validation"]
    print("validation: %d checks, %d invariant failures, %d authored-gap observations"
          % (len(v["checks"]), v["invariant_failures"], v["observed_gap_checks"]))
    for c in v["checks"]:
        if not c["ok"]:
            label = "GAP" if c["kind"] == "authored_gap" else "FAILED"
            print("  %s: %s %s" % (label, c["name"], json.dumps(c.get("detail"), ensure_ascii=False)[:260]))
    print("gaps: %d" % len(catalog["gaps"]))
    for g in catalog["gaps"]:
        print("  -", g["kind"])
    return 0 if v["invariant_failures"] == 0 else 1


if __name__ == "__main__":
    sys.exit(main())

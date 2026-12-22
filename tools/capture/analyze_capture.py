"""Decode a recorded gate session into a readable, chronological timeline.

Input:  data/logs/mitm-*.log  (JSONL produced by the recorder; older plain-text
        sessions are still accepted)
Output: captures/<name>.timeline.json  (every event, decoded)
        captures/<name>.timeline.txt   (compact reading copy)

Command ids are named from the client's ProtoMsgId table, and bodies are decoded
against the extracted .proto files, so a capture reads as message names with
their fields instead of hex.

Local tooling: reads game-derived tables, never commit its output.
"""

import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

# The message-id table and the proto schemas come from the local client
# extraction; they are game data and are never part of this repository.
PROTO_DIR = os.environ.get("TINSLEY_PROTOS_DIR", "")
MSGID = os.environ.get("TINSLEY_MSGID_FILE", "")
OUT_DIR = os.environ.get("TINSLEY_CAPTURES_DIR", os.path.join(ROOT, "captures"))


# ---------------------------------------------------------------------------
# command names
# ---------------------------------------------------------------------------

def load_cmd_names():
    names = {}
    if not MSGID or not os.path.exists(MSGID):
        print(
            "warning: message-id table not set (TINSLEY_MSGID_FILE); commands stay numeric",
            file=sys.stderr,
        )
        return names
    text = open(MSGID, encoding="utf-8", errors="replace").read()
    for block in re.finditer(r"(\w+)\s*=\s*\{([^}]*)\}", text):
        name, body = block.group(1), block.group(2)
        cmd = re.search(r"cmd\s*=\s*(\d+)", body)
        msg = re.search(r'message\s*=\s*"([^"]+)"', body)
        if cmd and msg:
            names[int(cmd.group(1))] = (name, msg.group(1).split(".")[-1])
    return names


# ---------------------------------------------------------------------------
# proto schema
# ---------------------------------------------------------------------------

SCALARS = {
    "uint32": "u", "uint64": "u", "int32": "i", "int64": "i", "sint32": "i",
    "sint64": "i", "bool": "b", "float": "f", "double": "d", "bytes": "s",
    "string": "s", "fixed32": "u", "fixed64": "u", "sfixed32": "i",
    "sfixed64": "i",
}


class Schema:
    """Flattened message schemas: name -> {field_no: (name, type, repeated)}."""

    def __init__(self):
        self.messages = {}
        self.enums = {}
        self._load_all()

    def _load_all(self):
        if not PROTO_DIR or not os.path.isdir(PROTO_DIR):
            print(
                "warning: proto directory not set (TINSLEY_PROTOS_DIR); bodies stay hex",
                file=sys.stderr,
            )
            return
        for base, _, files in os.walk(PROTO_DIR):
            for f in files:
                if not f.endswith(".proto"):
                    continue
                try:
                    text = open(os.path.join(base, f), encoding="utf-8", errors="replace").read()
                except OSError:
                    continue
                self._parse(text)

    def _parse(self, text):
        text = re.sub(r"//[^\n]*", "", text)
        # enums
        for m in re.finditer(r"enum\s+(\w+)\s*\{(.*?)\}", text, re.S):
            name, body = m.group(1), m.group(2)
            values = {int(v): k for k, v in re.findall(r"(\w+)\s*=\s*(-?\d+)", body)}
            self.enums[name] = values
        # messages (non nested first; nested are flattened by their own name)
        for m in re.finditer(r"message\s+(\w+)\s*\{", text):
            name = m.group(1)
            body = self._block(text, m.end() - 1)
            fields = {}
            for fm in re.finditer(
                r"(repeated\s+|optional\s+|required\s+)?([\w.]+)\s+(\w+)\s*=\s*(\d+)",
                body,
            ):
                if fm.group(2) in ("message", "enum"):
                    continue
                repeated = bool(fm.group(1) and "repeated" in fm.group(1))
                fields[int(fm.group(4))] = (fm.group(3), fm.group(2).split(".")[-1], repeated)
            if fields:
                self.messages[name] = fields

    @staticmethod
    def _block(text, start):
        depth = 0
        for i in range(start, len(text)):
            if text[i] == "{":
                depth += 1
            elif text[i] == "}":
                depth -= 1
                if depth == 0:
                    return text[start + 1:i]
        return text[start + 1:]


def read_varint(buf, i):
    shift = 0
    val = 0
    while True:
        if i >= len(buf):
            raise ValueError("truncated varint")
        b = buf[i]
        i += 1
        val |= (b & 0x7F) << shift
        if not b & 0x80:
            return val, i
        shift += 7
        if shift > 63:
            raise ValueError("varint too long")


def safe_decode(schema, msg_name, buf):
    """Decode with the schema, falling back to raw hex when the body does not
    match the message (unknown command, changed schema, non-protobuf payload)."""
    try:
        return decode_message(schema, msg_name, buf)
    except (ValueError, IndexError):
        return {"_raw": buf.hex(), "_error": "decode failed"}


def decode_message(schema, msg_name, buf, depth=0):
    """Decode a protobuf body using the schema when the message is known,
    otherwise fall back to a generic field walk."""
    fields = schema.messages.get(msg_name)
    out = {}
    i = 0
    while i < len(buf):
        tag, i = read_varint(buf, i)
        field, wire = tag >> 3, tag & 7
        spec = fields.get(field) if fields else None
        if wire == 0:
            val, i = read_varint(buf, i)
            out[_key(spec, field)] = _scalar(spec, val)
        elif wire == 2:
            ln, i = read_varint(buf, i)
            raw = buf[i:i + ln]
            i += ln
            value = None
            if spec and spec[1] not in SCALARS and depth < 6:
                value = decode_message(schema, spec[1], raw, depth + 1)
            elif spec and spec[1] in ("string", "bytes"):
                value = raw.decode("utf-8", "replace") if spec[1] == "string" else raw.hex()
            else:
                value = raw.hex()
            k = _key(spec, field)
            if spec and spec[2]:
                out.setdefault(k, []).append(value)
            else:
                out[k] = value
        elif wire == 1:
            out[_key(spec, field)] = buf[i:i + 8].hex()
            i += 8
        elif wire == 5:
            out[_key(spec, field)] = buf[i:i + 4].hex()
            i += 4
        else:
            break
    return out


def _key(spec, field):
    return f"{spec[0]}#{field}" if spec else f"f{field}"


def _scalar(spec, val):
    if not spec:
        return val
    kind = SCALARS.get(spec[1], "u")
    if kind == "b":
        return bool(val)
    if kind == "i" and val >= (1 << 63):
        val -= 1 << 64
    return val


# ---------------------------------------------------------------------------
# capture reading
# ---------------------------------------------------------------------------

def read_events(path):
    """Yield (t_ms, dir, kind, cmd, body_bytes) from a capture file."""
    t_ms = 0
    for line in open(path, encoding="utf-8", errors="replace"):
        line = line.strip()
        if not line:
            continue
        if line.startswith("{"):
            ev = json.loads(line)
            body_text = ev.get("body") or ""
            try:
                body = bytes.fromhex(body_text)
            except ValueError:
                # non-payload events (udp notes, plain-text bodies) carry no hex
                body = b""
            yield (
                ev.get("t_ms", 0),
                ev.get("dir", "?"),
                ev.get("kind", "app"),
                ev.get("cmd", 0),
                body,
            )
            continue
        # older plain-text sessions
        m = re.match(r"(c->u|u->c) app seq=(\d+) cmd=(\d+) bodyLen=(\d+) body=([0-9a-f]*)", line)
        if m:
            t_ms += 1000  # unknown timing: one tick per line keeps the order
            yield (
                t_ms,
                "c2s" if m.group(1) == "c->u" else "s2c",
                "app",
                int(m.group(3)),
                bytes.fromhex(m.group(5)),
            )
            continue
        if line.startswith("mitm") or line.startswith("client handshake") or line.startswith("upstream handshake"):
            t_ms += 1000
            yield (t_ms, "sys", "state", 0, line.encode())


STATE_CMDS = {
    10008: "role login",
    10014: "enter map",
    10016: "enter map finished",
    10017: "map ready",
    10021: "role name set",
    10023: "name check",
    10104: "character level up",
    10107: "newcomer character",
    10117: "player level data",
    10133: "temp team",
    10134: "temp team reply",
    10206: "precious award",
    10211: "bag list",
    10212: "bag changed",
    10217: "award shown",
    10302: "task progress",
    10304: "task action reply",
    10315: "task accept info",
    10317: "task accept cond",
    10319: "task get",
    10910: "unlock data",
    10912: "unlock condition",
    10913: "unlock feature",
    20001: "savepoint unlock",
    20025: "expose region count",
    20103: "collection operate",
    20104: "collection data",
    20453: "achievement claim",
    20454: "achievement complete",
    20601: "mail list",
    20603: "mail read",
    20611: "mail recv all",
    20612: "mail add/del",
    20752: "sign-in data",
    20754: "sign-in reward",
    20755: "sign-in pop",
    20801: "outside attrib",
    20901: "enter battle",
    20907: "start battle",
    21150: "recharge/currency",
    21200: "region progress",
    21204: "sub region unlock",
    21205: "sub region update",
    21304: "guide read",
    22403: "rookie guide step",
    22409: "rookie guide event",
    23302: "temp characters added",
    23303: "temp characters removed",
    23401: "intel risk",
    23402: "intel risk ntf",
    23409: "intel coin earned",
    23801: "battle log ack",
    23901: "profile full",
    23903: "profile query",
    23915: "profile display",
    23916: "head icon unlock",
    23931: "level reward data",
    23933: "level reward claim",
}


def state_changes(decoded):
    """Compact list of state transitions worth reading first."""
    out = []
    for ev in decoded:
        if ev["kind"] != "app":
            continue
        cmd = ev["cmd"]
        what = STATE_CMDS.get(cmd)
        if not what:
            continue
        body = ev["body"]
        detail = body if isinstance(body, str) else json.dumps(body, ensure_ascii=False, sort_keys=True)
        if len(detail) > 220:
            detail = detail[:220] + "…"
        out.append(f"{ev['t_ms']:>8} {ev['dir']:<4} {what:<22} {detail}")
    return out


def summarize(cmd_names, name, events, schema, limit=50000):
    lines = [f"# {name}", ""]
    t0 = 0
    shown = 0
    for t_ms, direction, kind, cmd, body in events:
        if shown >= limit:
            lines.append("… (truncated)")
            break
        shown += 1
        t = f"{t_ms:>8}"
        if kind != "app":
            text = body.decode("utf-8", "replace")[:160]
            lines.append(f"{t} {direction:<4} {kind:<14} {text}")
            continue
        msg_name = cmd_names.get(cmd, ("", ""))[1] or f"cmd{cmd}"
        label = cmd_names.get(cmd, ("", ""))[0] or "?"
        decoded = safe_decode(schema, msg_name, body)
        text = json.dumps(decoded, ensure_ascii=False, sort_keys=True)
        if len(text) > 400:
            text = text[:400] + "…"
        lines.append(f"{t} {direction:<4} {cmd:>6} {label:<38} {text}")
    lines.append("")
    lines.append(f"events: {shown}")
    return "\n".join(lines)


def main():
    if len(sys.argv) < 2:
        print("usage: analyze_capture.py <mitm log> [more logs...]")
        print("   or: analyze_capture.py --dir data/logs")
        return 2
    paths = sys.argv[1:]
    if not paths:
        paths = ["--dir", os.path.join(ROOT, "data", "logs")]
    if paths[0] == "--dir":
        d = paths[1] if len(paths) > 1 else os.path.join(ROOT, "data", "logs")
        paths = sorted(
            os.path.join(d, f) for f in os.listdir(d) if f.startswith("mitm-") and f.endswith(".log")
        )
    cmd_names = load_cmd_names()
    schema = Schema()
    os.makedirs(OUT_DIR, exist_ok=True)
    for path in paths:
        events = list(read_events(path))
        name = os.path.splitext(os.path.basename(path))[0]
        text = summarize(cmd_names, name, events, schema)
        # machine-readable copy
        decoded = []
        for t_ms, direction, kind, cmd, body in events:
            msg_name = cmd_names.get(cmd, ("", ""))[1]
            entry = {
                "t_ms": t_ms,
                "dir": direction,
                "kind": kind,
                "cmd": cmd,
                "name": cmd_names.get(cmd, ("", ""))[0],
                "body": safe_decode(schema, msg_name, body) if kind == "app" and msg_name else body.hex(),
            }
            decoded.append(entry)
        with open(os.path.join(OUT_DIR, name + ".timeline.json"), "w", encoding="utf-8") as f:
            json.dump(decoded, f, indent=1, ensure_ascii=False)
        state = state_changes(decoded)
        review = [text, "", "## state changes", ""] + state + [""]
        with open(os.path.join(OUT_DIR, name + ".timeline.txt"), "w", encoding="utf-8") as f:
            f.write("\n".join(review))
        cmds = sorted({e["cmd"] for e in decoded if e["cmd"]})
        print(f"{name}: {len(decoded)} events, {len(cmds)} distinct cmds -> captures/{name}.timeline.txt")
        unknown = [c for c in cmds if c not in cmd_names]
        if unknown:
            print(f"  unnamed cmds: {unknown[:12]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
#!/usr/bin/env python3
"""Turn a recorded session into a readable reference document.

The timeline produced by `analyze_capture.py` is for reading one event at a time.
This walks the same capture and produces the reference shape: which commands a
session actually used, how often, in which direction, and what a representative
payload looks like for each state-changing one.

Schemas are game data and are not in this repository. Point the tool at your own
extraction and it decodes bodies; without one it still produces the command index
and keeps bodies as hex.

Usage:
    python tools/capture/session_report.py data/logs/mitm-<stamp>-<n>.log \\
        --out docs/SESSION-PROLOGUE.md
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import analyze_capture as ac

# Commands worth showing in full: the ones that move state.
SIGNIFICANT = {
    10001, 10002, 10007, 10008, 10013, 10014, 10015, 10016, 10017,
    10102, 10120, 10121, 10132, 10133, 10205, 10210, 10211, 10212, 10217,
    10300, 10301, 10302, 10303, 10304, 10314, 10320, 10321, 10322, 10323,
    10404, 10501, 10600, 10601, 10701, 10741, 10744,
    10900, 10901, 10911, 10912, 10913,
    20000, 20001, 20005, 20006,
    20450, 20451, 20452, 20453, 20454,
    20800, 20801, 20802,
    20900, 20901, 20902, 20903, 20906, 20907, 20910, 20911,
    21200, 21201, 21500, 21501, 22502, 22503, 22504, 22505,
    23300, 23301, 23302, 23303,
    23800, 23801, 23802, 23803,
    23900, 23901, 23902, 23903, 23930, 23931, 23932, 23933,
    24460, 24461, 24520, 24521,
}

# Fields that carry credentials, tokens or personal identifiers.
REDACT = ("token", "secret", "pass", "key", "appid", "channel_uid", "userid", "udid",
          "login_id", "role_id", "connect_identify_id", "session", "name", "device")


def scrub(value):
    """Blank out credential and identifier fields, keep the shape."""
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            low = k.lower()
            # Only values that can carry a credential: strings, and numbers that
            # are identifiers. Booleans and counters keep their meaning.
            scalar_id = isinstance(v, (str, int)) and not isinstance(v, bool)
            if any(r in low for r in REDACT) and scalar_id:
                out[k] = "<redacted>"
            else:
                out[k] = scrub(v)
        return out
    if isinstance(value, list):
        return [scrub(v) for v in value]
    return value


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("capture")
    ap.add_argument("--out", default="")
    ap.add_argument("--payload-chars", type=int, default=700)
    args = ap.parse_args()

    cmd_names = ac.load_cmd_names()
    schema = ac.Schema()
    events = list(ac.read_events(args.capture))

    app = [e for e in events if e[2] == "app"]
    counts = {}
    first = {}
    for t_ms, direction, _kind, cmd, _body in app:
        counts[(cmd, direction)] = counts.get((cmd, direction), 0) + 1
        first.setdefault(cmd, t_ms)

    lines = []
    lines.append("# Recorded session reference")
    lines.append("")
    lines.append("Generated from one recorded live session. Nothing here is game data:")
    lines.append("bodies are decoded against your own schema extraction, and credential or")
    lines.append("identifier fields are redacted. Regenerate it with")
    lines.append("`python tools/capture/session_report.py <capture>`.")
    lines.append("")
    lines.append("| | |")
    lines.append("| --- | --- |")
    lines.append(f"| capture | `{os.path.basename(args.capture)}` |")
    lines.append(f"| duration | {app[-1][0] / 1000:.0f} s |")
    lines.append(f"| application messages | {len(app)} |")
    lines.append(f"| distinct commands | {len(first)} |")
    lines.append("")

    # 1. command index
    lines.append("## Command index")
    lines.append("")
    lines.append("Every application command the client and the server exchanged in this")
    lines.append("session, in order of first appearance.")
    lines.append("")
    lines.append("| first | cmd | name | dir | count |")
    lines.append("| --- | --- | --- | --- | --- |")
    for cmd in sorted(first, key=lambda c: first[c]):
        label = cmd_names.get(cmd, ("?", "?"))[1] or "?"
        dirs = []
        for d in ("c2s", "s2c"):
            n = counts.get((cmd, d), 0)
            if n:
                dirs.append(f"{d} {n}")
        lines.append(
            f"| {first[cmd] / 1000:.1f}s | {cmd} | `{label}` | {' / '.join(dirs)} | "
            f"{sum(counts.get((cmd, d), 0) for d in ('c2s', 's2c'))} |"
        )
    lines.append("")

    # 2. state spine
    lines.append("## State spine")
    lines.append("")
    lines.append("Only the commands that move state, in order, one line each:")
    lines.append("")
    lines.append("```")
    for t_ms, direction, _kind, cmd, body in app:
        if cmd not in SIGNIFICANT:
            continue
        label = cmd_names.get(cmd, ("?", "?"))[1] or "?"
        decoded = ac.safe_decode(schema, label, body) if body else None
        text = json.dumps(scrub(decoded), ensure_ascii=False, sort_keys=True) if decoded is not None else ""
        if len(text) > 200:
            text = text[:200] + "…"
        lines.append(f"{t_ms / 1000:>8.1f}s {direction:<4} {cmd:>6} {label:<38} {text}")
    lines.append("```")
    lines.append("")

    # 3. payload reference
    lines.append("## Payload reference")
    lines.append("")
    lines.append("One representative payload per state-changing server message, taken from")
    lines.append("its first appearance.")
    lines.append("")
    shown = set()
    for t_ms, direction, _kind, cmd, body in app:
        if direction != "s2c" or cmd not in SIGNIFICANT or cmd in shown:
            continue
        shown.add(cmd)
        label = cmd_names.get(cmd, ("?", "?"))[1] or "?"
        decoded = ac.safe_decode(schema, label, body) if body else None
        text = json.dumps(scrub(decoded), ensure_ascii=False, sort_keys=True) if decoded is not None else body.hex()
        if len(text) > args.payload_chars:
            text = text[: args.payload_chars] + "…"
        lines.append(f"### {cmd} `{label}`")
        lines.append("")
        lines.append(f"first seen at {t_ms / 1000:.1f}s, {counts.get((cmd, 's2c'), 0)} times")
        lines.append("")
        lines.append("```json")
        lines.append(text)
        lines.append("```")
        lines.append("")

    out = "\n".join(lines) + "\n"
    if args.out:
        os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
        with open(args.out, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(out)
        print(f"wrote {args.out} ({len(out.splitlines())} lines)")
    else:
        sys.stdout.write(out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
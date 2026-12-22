#!/usr/bin/env python3
"""Compare a recorded official session with a tinsley replay of the same client requests.

The recorder (crates/tinsley-server/src/mitm.rs) writes every app frame as JSONL.
`tinsley-tools replay` replays the c2s frames of a capture against a local gate and
writes, per request, the reply frames it got back. This tool aligns the two streams by
request order and reports, per request command:

- requests whose reply command set differs between official and tinsley
- replies present in one stream but missing in the other
- top-level protobuf field differences in replies that share the same command

Usage:
  python tools/capture/compare_replay.py --capture data/logs/mitm-XXXX-1.log \
      --replay data/replay_prologue.jsonl [--out data/replay_report.json]
"""

import argparse
import collections
import json
import sys


def load_capture(path):
    """Returns a list of (req_cmd, req_body_hex, [(reply_cmd, reply_body_hex), ...])."""
    steps = []
    cur = None
    with open(path, encoding="utf-8") as f:
        for line in f:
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
            else:
                if cur is not None:
                    cur[2].append((v.get("cmd"), v.get("body", "")))
    return steps


def load_replay(path):
    steps = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            v = json.loads(line)
            replies = [(r.get("cmd"), r.get("body", "")) for r in v.get("replies", [])]
            steps.append([v.get("req"), v.get("body", ""), replies])
    return steps


def field_numbers(hex_body):
    """Top level protobuf field numbers of a message encoded as hex."""
    if not hex_body:
        return []
    b = bytes.fromhex(hex_body)
    i = 0
    out = []
    while i < len(b):
        tag, i = varint(b, i)
        if tag is None:
            break
        field, wt = tag >> 3, tag & 7
        out.append(field)
        if wt == 0:
            _, i = varint(b, i)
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
    return sorted(set(out))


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


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--capture", required=True)
    ap.add_argument("--replay", required=True)
    ap.add_argument("--out", default="")
    ap.add_argument("--quiet", action="store_true")
    args = ap.parse_args()

    cap = load_capture(args.capture)
    rep = load_replay(args.replay)
    n = min(len(cap), len(rep))
    by_req = collections.defaultdict(lambda: collections.defaultdict(lambda: [0, 0]))
    # by_req[req][reply_cmd] -> [official_count, replay_count]
    missing_reply = collections.Counter()
    extra_reply = collections.Counter()
    field_mismatch = collections.defaultdict(collections.Counter)
    examples = collections.defaultdict(list)

    for i in range(n):
        rcmd, _rbody, creplies = cap[i]
        rcmd2, _rbody2, rreplies = rep[i]
        cset = collections.Counter(c for c, _ in creplies)
        rset = collections.Counter(c for c, _ in rreplies)
        for c, cnt in cset.items():
            by_req[rcmd][c][0] += cnt
        for c, cnt in rset.items():
            by_req[rcmd][c][1] += cnt
        # reply cmd presence differences (by presence, not count)
        for c in cset:
            if c not in rset:
                missing_reply[rcmd] += 1
                if len(examples[("missing", rcmd, c)]) < 3:
                    examples[("missing", rcmd, c)].append(i)
        for c in rset:
            if c not in cset:
                extra_reply[rcmd] += 1
                if len(examples[("extra", rcmd, c)]) < 3:
                    examples[("extra", rcmd, c)].append(i)
        # field skeleton for replies whose cmd matches on both sides
        cfirst = {}
        for c, b in creplies:
            cfirst.setdefault(c, b)
        for c, b in rreplies:
            if c in cfirst:
                fo = field_numbers(cfirst[c])
                fr = field_numbers(b)
                if fo != fr:
                    field_mismatch[c][(tuple(fo), tuple(fr))] += 1

    report = {
        "capture_steps": len(cap),
        "replay_steps": len(rep),
        "compared_steps": n,
        "requests_with_missing_reply": dict(missing_reply.most_common()),
        "requests_with_extra_reply": dict(extra_reply.most_common()),
        "field_mismatches": {str(c): [{"official": a, "replay": b, "count": k} for (a, b), k in v.most_common(5)] for c, v in field_mismatch.items()},
        "by_request": {},
    }
    for rcmd, counter in by_req.items():
        report["by_request"][str(rcmd)] = {str(c): v for c, v in counter.items()}

    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(report, f, indent=1)
    if not args.quiet:
        print(f"steps: official={len(cap)} replay={len(rep)} compared={n}")
        print("\nrequests whose replies differ from official (missing official reply cmd):")
        for rcmd, cnt in missing_reply.most_common(30):
            total = sum(1 for s in cap[:n] if s[0] == rcmd)
            print(f"  req {rcmd}: {cnt}/{total} requests")
        print("\nrequests with extra reply cmd not seen officially:")
        for rcmd, cnt in extra_reply.most_common(30):
            print(f"  req {rcmd}: {cnt}")
        print("\nreply body top-level field differences:")
        for c, v in sorted(field_mismatch.items(), key=lambda kv: -sum(kv[1].values())):
            (fo, fr), k = v.most_common(1)[0]
            print(f"  reply {c}: x{k} official fields={list(fo)} replay fields={list(fr)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

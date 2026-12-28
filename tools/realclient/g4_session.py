#!/usr/bin/env python3
"""Session reconstruction and segmentation helpers for G4 real-client captures.

Pure, deterministic helpers used by ``g4_realclient.py analyze`` and by the
recording collector. They read already-redacted capture/timeline files in the
evidence bundle (or raw JSONL in unit tests), pair client requests with server
responses, extract state transitions / quest progression / reward and resource
changes, and split a recording into restart / reconnect / relogin segments.

No secrets, network, database or game client access happen here.
"""
from __future__ import annotations

import json
import os
import sys
from datetime import datetime, timezone
from pathlib import Path

# ---------------------------------------------------------------------------
# protocol knowledge (kept local; bodies stay hex when protos are unavailable)
# ---------------------------------------------------------------------------

# request cmd -> (response cmd, category, label)
REQUEST_RESPONSE = {
    10001: (10002, "session", "login"),
    10402: (10403, "shop", "buy shop goods"),
    10400: (10401, "shop", "open shop goods"),
    10405: (10406, "shop", "open multiple shops"),
    10213: (10214, "item", "use item"),
    10103: (10104, "character", "level up character"),
    10105: (10106, "character", "break character"),
    10143: (10144, "character", "claim break reward"),
    10101: (10102, "character", "open character roster"),
    10118: (10119, "world", "change world level"),
    10311: (10312, "task", "accept task"),
    10313: (10314, "task", "open task accept list"),
    10316: (10317, "task", "report client accept condition"),
    20202: (20203, "dungeon", "enter dungeon"),
    20204: (20205, "dungeon", "finish dungeon"),
    20150: (20151, "motive", "equip motive"),
    20152: (20153, "motive", "level up motive"),
    20154: (20155, "motive", "refine motive"),
    20156: (20157, "motive", "decompose motive"),
    20158: (20159, "motive", "lock motive"),
    20160: (20161, "motive", "unequip motive"),
    20162: (20163, "motive", "query motive"),
    20164: (20165, "motive", "break motive"),
    22000: (22001, "equipment", "open equipment list"),
    22002: (22003, "equipment", "wear equipment"),
    22004: (22005, "equipment", "unwear equipment"),
    22006: (22007, "equipment", "lock equipment"),
    22012: (22013, "equipment", "refine equipment"),
    20801: (20802, "attributes", "query attributes"),
    10600: (10601, "buff", "sync buffs"),
    104: (105, "gm", "GM command"),
}

# state / notification commands (compact subset from analyze_capture)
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

QUEST_CMDS = {
    10302: "task progress",
    10304: "task action reply",
    10311: "accept task request",
    10312: "accept task response",
    10313: "open task accept list",
    10314: "task accept list reply",
    10315: "task accept info",
    10316: "report accept condition",
    10317: "task accept cond",
    10319: "task get",
    20453: "achievement claim",
    20454: "achievement complete",
}

REWARD_CMDS = {
    10206: "precious award",
    10212: "bag changed",
    10214: "item use result",
    10217: "award shown",
    10404: "money update",
    20166: "motive added/updated",
    20167: "motive removed",
    20205: "dungeon finish result",
    20453: "achievement claim",
    20454: "achievement complete",
    20603: "mail read",
    20611: "mail recv all",
    20612: "mail add/del",
    21150: "recharge/currency",
    22008: "equipment added",
    22009: "equipment removed",
}

ID_KEYS = ("id", "item_id", "itemid", "goods_id", "config_id", "tid", "drop_id", "reward_id")
COUNT_KEYS = ("num", "count", "item_num", "item_count", "value", "amount", "add_num", "delta")
MONEY_KEYS = ("money_type", "type", "money_id")
VALUE_KEYS = ("value", "num", "count", "amount", "money", "delta")
QUEST_KEYS = (
    "task_id", "taskid", "task_key", "task", "step_idx", "step", "progress",
    "finished", "state", "status", "op", "task_type", "subquest", "sub_task",
    "result", "accept", "finish", "slot",
)

MAX_LIST = 200


def _now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _base(k) -> str:
    return str(k).split("#", 1)[0].lower()


def _norm(v):
    if isinstance(v, dict):
        return {_base(k): _norm(x) for k, x in v.items()}
    if isinstance(v, list):
        return [_norm(x) for x in v]
    return v


def _compact(v, limit=260):
    """JSON-safe compact value with strings/containers truncated."""
    if isinstance(v, (dict, list)):
        try:
            s = json.dumps(_norm(v), ensure_ascii=False, sort_keys=True, default=str)
        except Exception:
            s = str(v)
        if len(s) <= limit:
            return _norm(v)
        return {"_truncated": s[:limit] + "…"}
    if isinstance(v, str) and len(v) > limit:
        return v[:limit] + "…"
    return v


def _body(obj, limit=260):
    if obj is None:
        return None
    if isinstance(obj, str):
        # raw hex or plain text
        return _compact(obj, limit)
    return _compact(obj, limit)


def load_raw_capture(path) -> list:
    """Parse a recorder JSONL capture (or legacy plain text) into event dicts."""
    events = []
    try:
        lines = Path(path).read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return events
    for line in lines:
        line = line.strip()
        if not line:
            continue
        if line.startswith("{"):
            try:
                ev = json.loads(line)
            except Exception:
                continue
            if not isinstance(ev, dict):
                continue
            body = ev.get("body")
            events.append({
                "t_ms": int(ev.get("t_ms") or 0),
                "dir": str(ev.get("dir") or "?"),
                "kind": str(ev.get("kind") or "app"),
                "cmd": int(ev.get("cmd") or 0),
                "body": body if isinstance(body, (dict, list)) else (body if isinstance(body, str) else ""),
                "name": str(ev.get("name") or ""),
            })
            continue
        # legacy plain-text session line
        import re
        m = re.match(r"(c->u|u->c) app seq=(\d+) cmd=(\d+) bodyLen=(\d+) body=([0-9a-f]*)", line)
        if m:
            events.append({
                "t_ms": (events[-1]["t_ms"] + 1000) if events else 0,
                "dir": "c2s" if m.group(1) == "c->u" else "s2c",
                "kind": "app",
                "cmd": int(m.group(3)),
                "body": m.group(5),
                "name": "",
            })
            continue
        # handshake / header / note lines carry no app payload
        events.append({
            "t_ms": (events[-1]["t_ms"]) if events else 0,
            "dir": "sys", "kind": "state", "cmd": 0, "body": line, "name": "",
        })
    return events


def events_from_capture(capture_path, timeline_path=None) -> list:
    """Load raw capture events, upgrading body to decoded dict when a matching
    timeline JSON (from tools/capture/analyze_capture.py) is present."""
    raw = load_raw_capture(capture_path)
    if not timeline_path:
        return raw
    tp = Path(timeline_path)
    if not tp.is_file():
        return raw
    try:
        tl = json.loads(tp.read_text(encoding="utf-8"))
    except Exception:
        return raw
    if not isinstance(tl, list):
        return raw
    raw_app = [i for i, e in enumerate(raw) if e.get("kind") == "app"]
    tl_app = [e for e in tl if isinstance(e, dict) and (e.get("kind") or "app") == "app"]
    if len(raw_app) != len(tl_app):
        return raw
    out = [dict(e) for e in raw]
    for ri, te in zip(raw_app, tl_app):
        out[ri]["body"] = te.get("body")
        if te.get("name"):
            out[ri]["name"] = str(te.get("name"))
        if te.get("cmd"):
            out[ri]["cmd"] = int(te.get("cmd"))
        if te.get("t_ms") is not None:
            out[ri]["t_ms"] = int(te.get("t_ms"))
    return out


# ---------------------------------------------------------------------------
# extraction helpers
# ---------------------------------------------------------------------------

def find_result(body):
    if isinstance(body, dict):
        for k, val in body.items():
            if _base(k) in ("result", "ret", "code", "err", "error", "result_code") and isinstance(val, (int, bool)):
                return int(val)
        for v in body.values():
            r = find_result(v)
            if r is not None:
                return r
    elif isinstance(body, list):
        for v in body:
            r = find_result(v)
            if r is not None:
                return r
    return None


def collect_entries(decoded, id_keys=ID_KEYS, count_keys=COUNT_KEYS):
    """Find id/count records anywhere in a decoded message."""
    out = []

    def walk(v):
        if isinstance(v, dict):
            lower = {_base(k): k for k in v}
            ik = next((lower[k] for k in id_keys if k in lower), None)
            ck = next((lower[k] for k in count_keys if k in lower), None)
            if ik is not None and ck is not None:
                iv, cv = v[ik], v[ck]
                if isinstance(iv, (int, str)) and isinstance(cv, (int, str)) and not isinstance(iv, bool) and not isinstance(cv, bool):
                    try:
                        out.append((int(iv), int(cv)))
                    except (TypeError, ValueError):
                        pass
            for x in v.values():
                walk(x)
        elif isinstance(v, list):
            for x in v:
                walk(x)

    walk(decoded)
    return out


def extract_money(decoded):
    out = []

    def walk(v):
        if isinstance(v, dict):
            lower = {_base(k): k for k in v}
            mk = next((lower[k] for k in MONEY_KEYS if k in lower), None)
            vk = next((lower[k] for k in VALUE_KEYS if k in lower), None)
            if mk is not None and vk is not None:
                try:
                    out.append((int(v[mk]), int(v[vk])))
                except (TypeError, ValueError):
                    pass
            for x in v.values():
                walk(x)
        elif isinstance(v, list):
            for x in v:
                walk(x)

    walk(decoded)
    return out


def collect_fields(decoded, wanted=QUEST_KEYS, limit=12):
    """Collect selected field values (by base key) for quest/reward evidence."""
    found = {}

    def add(k, val):
        if len(found.setdefault(k, [])) >= limit:
            return
        cv = _compact(val, 120)
        if cv not in found[k]:
            found[k].append(cv)

    def walk(v):
        if isinstance(v, dict):
            for k, x in v.items():
                b = _base(k)
                if b in wanted and not isinstance(x, (dict, list)):
                    add(b, x)
                elif b in wanted and isinstance(x, list) and all(not isinstance(y, (dict, list)) for y in x):
                    add(b, x)
                walk(x)
        elif isinstance(v, list):
            for x in v:
                walk(x)

    walk(decoded)
    return found


# ---------------------------------------------------------------------------
# segment analysis
# ---------------------------------------------------------------------------

def _event_name(ev, cmd_names=None):
    if ev.get("name"):
        return ev["name"]
    if cmd_names and ev.get("cmd") in cmd_names:
        n = cmd_names[ev["cmd"]]
        if isinstance(n, (tuple, list)):
            return n[-1]
        return str(n)
    if ev.get("cmd") in QUEST_CMDS:
        return QUEST_CMDS[ev["cmd"]]
    if ev.get("cmd") in REWARD_CMDS:
        return REWARD_CMDS[ev["cmd"]]
    if ev.get("cmd") in STATE_CMDS:
        return STATE_CMDS[ev["cmd"]]
    rr = REQUEST_RESPONSE.get(ev.get("cmd"))
    if rr:
        return rr[2]
    return f"cmd{ev.get('cmd', 0)}"


def analyze_segment_events(events, cmd_names=None) -> dict:
    """Extract request/response pairs, transitions, quest and reward evidence."""
    app = [e for e in events if e.get("kind", "app") == "app"]
    s2c_by_cmd = {}
    for idx, e in enumerate(app):
        if e.get("dir") == "s2c":
            s2c_by_cmd.setdefault(e.get("cmd", 0), []).append(idx)
    used_rsp = set()
    pairs = []
    anomalies = []
    transitions = []
    quests = []
    items = []
    money = []
    reward_events = []

    # pair requests with responses
    for i, ev in enumerate(app):
        if ev.get("dir") != "c2s":
            continue
        cmd = ev.get("cmd", 0)
        rcmd = None
        label = None
        if cmd in REQUEST_RESPONSE:
            rcmd, _cat, label = REQUEST_RESPONSE[cmd]
        rsp = None
        rsp_idx = None
        candidates = []
        if rcmd is not None:
            candidates = s2c_by_cmd.get(rcmd, [])
        else:
            # generic FIFO heuristic: protocol replies usually use request + 1
            candidates = s2c_by_cmd.get(cmd + 1, [])
            if candidates:
                rcmd = cmd + 1
        for cand in candidates:
            if cand > i and cand not in used_rsp:
                rsp = app[cand]
                rsp_idx = cand
                used_rsp.add(cand)
                break
        if cmd in REQUEST_RESPONSE:
            # only log requests we know are state-changing / session relevant
            body_req = _body(ev.get("body"))
            body_rsp = _body(rsp.get("body")) if rsp is not None else None
            result = find_result(rsp.get("body")) if rsp is not None else None
            name = label or _event_name(ev, cmd_names)
            rec = {
                "t_ms": ev.get("t_ms", 0),
                "cmd": cmd,
                "name": name,
                "response_cmd": rcmd,
                "response_t_ms": rsp.get("t_ms") if rsp is not None else None,
                "latency_ms": (rsp.get("t_ms", 0) - ev.get("t_ms", 0)) if rsp is not None else None,
                "matched": rsp is not None,
                "result": result,
                "request": body_req,
                "response": body_rsp,
            }
            pairs.append(rec)
            if rsp is None and cmd not in (10001,):
                anomalies.append({"severity": "warn", "t_ms": ev.get("t_ms", 0),
                                  "message": f"{name} (cmd {cmd}) has no response (expected {rcmd})"})
            if result not in (None, 0):
                anomalies.append({"severity": "error", "t_ms": ev.get("t_ms", 0),
                                  "message": f"{name} rejected with result={result}"})

    # state transitions / notifications
    for ev in app:
        cmd = ev.get("cmd", 0)
        if ev.get("dir") == "s2c" and cmd in STATE_CMDS:
            transitions.append({
                "t_ms": ev.get("t_ms", 0), "dir": "s2c", "cmd": cmd,
                "event": STATE_CMDS[cmd], "body": _body(ev.get("body")),
            })
        elif ev.get("dir") == "c2s" and cmd in STATE_CMDS and cmd in (20453, 10302):
            transitions.append({
                "t_ms": ev.get("t_ms", 0), "dir": "c2s", "cmd": cmd,
                "event": STATE_CMDS[cmd], "body": _body(ev.get("body")),
            })

    # quest progression
    for ev in app:
        cmd = ev.get("cmd", 0)
        if cmd not in QUEST_CMDS:
            continue
        body = ev.get("body")
        fields = collect_fields(body) if body is not None else {}
        quests.append({
            "t_ms": ev.get("t_ms", 0), "dir": ev.get("dir"), "cmd": cmd,
            "event": QUEST_CMDS[cmd], "fields": fields,
            "body": _body(body, 180) if not fields else None,
        })

    # rewards / resource consumption
    for ev in app:
        cmd = ev.get("cmd", 0)
        if cmd not in REWARD_CMDS:
            continue
        body = ev.get("body")
        reward_events.append({
            "t_ms": ev.get("t_ms", 0), "dir": ev.get("dir"), "cmd": cmd,
            "event": REWARD_CMDS[cmd],
            "fields": collect_fields(body, wanted=("item_id", "id", "money_type", "num", "count", "value", "amount", "task_id", "mail_id", "achievement_id", "result")) if body is not None else {},
        })
        if body is not None:
            if cmd == 10212:  # signed bag change
                for iid, num in collect_entries(body):
                    if num == 0:
                        continue
                    items.append({"t_ms": ev.get("t_ms", 0), "cmd": cmd, "event": REWARD_CMDS[cmd],
                                  "item_id": iid, "delta": num, "count": abs(num),
                                  "kind": "grant" if num > 0 else "consume"})
            elif cmd in (10206, 10217, 20205, 22008, 20166, 20453, 20454):
                for iid, num in collect_entries(body):
                    if num > 0:
                        items.append({"t_ms": ev.get("t_ms", 0), "cmd": cmd, "event": REWARD_CMDS[cmd],
                                      "item_id": iid, "delta": num, "count": num, "kind": "grant"})
            elif cmd in (10214, 22009, 20167):
                for iid, num in collect_entries(body):
                    if num != 0:
                        n = abs(num)
                        items.append({"t_ms": ev.get("t_ms", 0), "cmd": cmd, "event": REWARD_CMDS[cmd],
                                      "item_id": iid, "delta": -n, "count": n, "kind": "consume"})
            for mt, val in extract_money(body):
                money.append({"t_ms": ev.get("t_ms", 0), "cmd": cmd, "event": REWARD_CMDS[cmd],
                              "money_type": mt, "value": val,
                              "kind": "consume" if val < 0 else "change"})

    # summarize net item deltas for compact reading
    net = {}
    for it in items:
        net[it["item_id"]] = net.get(it["item_id"], 0) + it["delta"]

    return {
        "counts": {
            "events": len(events),
            "app_events": len(app),
            "c2s": sum(1 for e in app if e.get("dir") == "c2s"),
            "s2c": sum(1 for e in app if e.get("dir") == "s2c"),
            "requests": len(pairs),
            "responses_matched": sum(1 for p in pairs if p["matched"]),
            "state_transitions": len(transitions),
            "quest_events": len(quests),
            "reward_events": len(reward_events),
            "item_events": len(items),
            "money_events": len(money),
            "anomalies": len(anomalies),
        },
        "requests": pairs[:MAX_LIST],
        "state_transitions": transitions[:MAX_LIST],
        "quest_progression": quests[:MAX_LIST],
        "rewards": {
            "events": reward_events[:MAX_LIST],
            "items": items[:MAX_LIST],
            "items_granted": [i for i in items if i["kind"] == "grant"][:MAX_LIST],
            "items_consumed": [i for i in items if i["kind"] == "consume"][:MAX_LIST],
            "money_changes": money[:MAX_LIST],
            "net_item_delta": net,
        },
        "anomalies": anomalies[:MAX_LIST],
        "truncated": {
            "requests": max(0, len(pairs) - MAX_LIST),
            "state_transitions": max(0, len(transitions) - MAX_LIST),
            "quest_progression": max(0, len(quests) - MAX_LIST),
            "rewards": max(0, len(reward_events) - MAX_LIST),
        },
    }


# ---------------------------------------------------------------------------
# restart / reconnect / relogin segmentation
# ---------------------------------------------------------------------------

def _split_indices(events, gap_seconds):
    login_positions = [
        i for i, e in enumerate(events)
        if e.get("kind", "app") == "app" and e.get("dir") == "c2s" and e.get("cmd") == 10001
    ]
    starts = [0]
    if len(login_positions) >= 2:
        # each subsequent login starts a relogin sub-segment
        starts = [0] + [p for p in login_positions[1:] if p > 0]
    elif not login_positions and gap_seconds and gap_seconds > 0:
        gap_ms = float(gap_seconds) * 1000.0
        for i in range(1, len(events)):
            if events[i].get("t_ms", 0) - events[i - 1].get("t_ms", 0) >= gap_ms:
                starts.append(i)
    return sorted(set(starts))


def build_reconstruction(run_captures, gap_seconds=300, cmd_names=None) -> dict:
    """Build a reconstructable summary from captures across one or more runs.

    ``run_captures`` is an ordered list of
    ``{"run_id": str, "captures": [{"name": str, "events": [event, ...]}]}``.
    First connection of the first run is ``initial``; later connections are
    ``reconnect``; connections in later runs are ``restart``; additional login
    frames inside one capture are ``relogin``; large idle gaps without a login
    marker are ``idle_gap``.
    """
    segments = []
    n = 0
    for run_index, run in enumerate(run_captures or []):
        run_id = str(run.get("run_id") or "run")
        for cap_index, cap in enumerate(run.get("captures") or []):
            events = cap.get("events") or []
            name = str(cap.get("name") or "capture")
            starts = _split_indices(events, gap_seconds) if events else [0]
            for si, start in enumerate(starts):
                end = starts[si + 1] if si + 1 < len(starts) else len(events)
                chunk = events[start:end]
                if not chunk and n > 0:
                    continue
                n += 1
                if si > 0:
                    has_login = any(e.get("kind", "app") == "app" and e.get("dir") == "c2s" and e.get("cmd") == 10001 for e in chunk)
                    phase = "relogin" if has_login else "idle_gap"
                elif run_index > 0 and cap_index == 0:
                    phase = "restart"
                elif cap_index > 0:
                    phase = "reconnect"
                else:
                    phase = "initial"
                detail = analyze_segment_events(chunk, cmd_names=cmd_names)
                seg = {
                    "segment_id": f"seg-{n:03d}",
                    "phase": phase,
                    "run_id": run_id,
                    "run_index": run_index,
                    "capture": name,
                    "capture_index": cap_index,
                    "start_t_ms": chunk[0].get("t_ms", 0) if chunk else 0,
                    "end_t_ms": chunk[-1].get("t_ms", 0) if chunk else 0,
                    "duration_ms": (chunk[-1].get("t_ms", 0) - chunk[0].get("t_ms", 0)) if chunk else 0,
                }
                seg.update(detail)
                segments.append(seg)

    totals = {
        "segments": len(segments),
        "runs": len({s["run_id"] for s in segments}),
        "phases": {},
        "events": 0, "app_events": 0, "requests": 0, "responses_matched": 0,
        "state_transitions": 0, "quest_events": 0, "reward_events": 0,
        "item_events": 0, "money_events": 0, "anomalies": 0,
    }
    for s in segments:
        totals["phases"][s["phase"]] = totals["phases"].get(s["phase"], 0) + 1
        for k in ("events", "app_events", "requests", "responses_matched", "state_transitions",
                  "quest_events", "reward_events", "item_events", "money_events", "anomalies"):
            totals[k] += s["counts"].get(k, 0)
    return {
        "schema_version": 1,
        "kind": "g4-realclient-reconstruction-summary",
        "generated_utc": _now(),
        "gap_seconds": gap_seconds,
        "totals": totals,
        "segments": segments,
    }


# ---------------------------------------------------------------------------
# markdown report
# ---------------------------------------------------------------------------

def _short(v, limit=180):
    if v is None:
        return ""
    s = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False, sort_keys=True, default=str)
    s = s.replace("\n", " ").replace("|", "\\|")
    return s if len(s) <= limit else s[:limit] + "…"


def _line_list(items, fmt, limit=60):
    lines = [fmt(x) for x in items[:limit]]
    if len(items) > limit:
        lines.append(f"- … {len(items) - limit} more")
    return lines


def render_reconstruction_markdown(summary, db_diff=None, blueprint_audit=None,
                                   server_logs=None, collector=None) -> str:
    L = []
    L.append("# G4 real-client reconstruction report")
    L.append("")
    L.append(f"Generated: {summary.get('generated_utc')}  ")
    L.append(f"Segmentation idle gap: {summary.get('gap_seconds')} s")
    L.append("")
    tot = summary.get("totals") or {}
    L.append("## Overview")
    L.append("")
    L.append(f"- segments: {tot.get('segments', 0)}  runs: {tot.get('runs', 0)}  phases: {_short(tot.get('phases') or {})}")
    L.append(f"- events: {tot.get('events', 0)} (app {tot.get('app_events', 0)})  "
             f"requests: {tot.get('requests', 0)} (matched {tot.get('responses_matched', 0)})")
    L.append(f"- state transitions: {tot.get('state_transitions', 0)}  "
             f"quest events: {tot.get('quest_events', 0)}  reward events: {tot.get('reward_events', 0)}  "
             f"item events: {tot.get('item_events', 0)}  money events: {tot.get('money_events', 0)}  "
             f"anomalies: {tot.get('anomalies', 0)}")
    L.append("")

    L.append("## Segments (initial / reconnect / relogin / restart)")
    L.append("")
    if not summary.get("segments"):
        L.append("No capture segments were present in the bundle.")
    else:
        L.append("| segment | phase | run | capture | window (ms) | events | requests (matched) | state | quest | rewards | anomalies |")
        L.append("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")
        for s in summary["segments"]:
            c = s.get("counts") or {}
            L.append(f"| {s['segment_id']} | {s['phase']} | `{s['run_id']}` | `{s['capture']}` | "
                     f"{s['start_t_ms']}–{s['end_t_ms']} | {c.get('events', 0)} | "
                     f"{c.get('requests', 0)} ({c.get('responses_matched', 0)}) | "
                     f"{c.get('state_transitions', 0)} | {c.get('quest_events', 0)} | "
                     f"{c.get('reward_events', 0)} | {c.get('anomalies', 0)} |")
    L.append("")

    # requests / responses
    L.append("## Requests and responses")
    L.append("")
    any_pairs = False
    for s in summary.get("segments") or []:
        pairs = s.get("requests") or []
        if not pairs:
            continue
        any_pairs = True
        L.append(f"### {s['segment_id']} · {s['phase']} · `{s['capture']}`")
        L.append("")
        L.append("| t_ms | request (cmd) | response (cmd) | result | request body | response body |")
        L.append("| --- | --- | --- | --- | --- | --- |")
        for p in pairs[:40]:
            L.append(f"| {p['t_ms']} | {p['name']} ({p['cmd']}) | "
                     f"{'cmd' + str(p['response_cmd']) if p.get('response_cmd') else '—'} "
                     f"{'(no response)' if not p.get('matched') else ''} | "
                     f"{'' if p.get('result') is None else p.get('result')} | "
                     f"`{_short(p.get('request'), 140)}` | `{_short(p.get('response'), 140)}` |")
        if len(pairs) > 40:
            L.append(f"| … | {len(pairs) - 40} more requests | | | | |")
        L.append("")
    if not any_pairs:
        L.append("No recognized request/response pairs were extracted (no decoded gameplay requests in these captures).")
        L.append("")

    # state transitions
    L.append("## State transitions")
    L.append("")
    any_tr = False
    for s in summary.get("segments") or []:
        trs = s.get("state_transitions") or []
        if not trs:
            continue
        any_tr = True
        L.append(f"### {s['segment_id']} · {s['phase']}")
        L.append("")
        for t in trs[:30]:
            L.append(f"- {t['t_ms']} ms `{t['dir']}` {t['cmd']} {t['event']}: `{_short(t.get('body'), 160)}`")
        if len(trs) > 30:
            L.append(f"- … {len(trs) - 30} more")
        L.append("")
    if not any_tr:
        L.append("No recognized state transitions.")
        L.append("")

    # quest progression
    L.append("## Quest progression")
    L.append("")
    any_q = False
    for s in summary.get("segments") or []:
        qs = s.get("quest_progression") or []
        if not qs:
            continue
        any_q = True
        L.append(f"### {s['segment_id']} · {s['phase']}")
        L.append("")
        for q in qs[:30]:
            L.append(f"- {q['t_ms']} ms `{q['dir']}` {q['cmd']} {q['event']}: "
                     f"fields={_short(q.get('fields') or {}, 180)} body={_short(q.get('body'), 120)}")
        if len(qs) > 30:
            L.append(f"- … {len(qs) - 30} more")
        L.append("")
    if not any_q:
        L.append("No quest/achievement events were observed in the captures.")
        L.append("")

    # rewards / resources
    L.append("## Rewards and resource consumption")
    L.append("")
    any_r = False
    for s in summary.get("segments") or []:
        rw = s.get("rewards") or {}
        if not (rw.get("items") or rw.get("money_changes") or rw.get("events")):
            continue
        any_r = True
        L.append(f"### {s['segment_id']} · {s['phase']}")
        L.append("")
        if rw.get("net_item_delta"):
            L.append(f"- net item delta: {_short(rw['net_item_delta'], 300)}")
        if rw.get("items_granted"):
            L.append("- granted: " + ", ".join(
                f"item {x['item_id']} +{x['count']} ({x['event']} @ {x['t_ms']}ms)" for x in rw["items_granted"][:20]))
        if rw.get("items_consumed"):
            L.append("- consumed: " + ", ".join(
                f"item {x['item_id']} -{x['count']} ({x['event']} @ {x['t_ms']}ms)" for x in rw["items_consumed"][:20]))
        if rw.get("money_changes"):
            L.append("- money: " + ", ".join(
                f"type {x['money_type']} {x['value']:+d} ({x['event']} @ {x['t_ms']}ms)" for x in rw["money_changes"][:20]))
        if not (rw.get("items") or rw.get("money_changes")):
            L.append("- reward/resource notification events: " + ", ".join(
                sorted({f"{x['cmd']} {x['event']}" for x in rw.get("events") or []}))[:400])
        L.append("")
    if not any_r:
        L.append("No reward or resource-change events were observed.")
        L.append("")

    # anomalies
    L.append("## Anomalies and unmatched activity")
    L.append("")
    anomalies = []
    for s in summary.get("segments") or []:
        for a in s.get("anomalies") or []:
            anomalies.append({**a, "segment_id": s["segment_id"]})
    if anomalies:
        for a in anomalies[:60]:
            L.append(f"- [{a.get('severity')}] {a['segment_id']} t={a.get('t_ms')} ms: {a.get('message')}")
        if len(anomalies) > 60:
            L.append(f"- … {len(anomalies) - 60} more")
    else:
        L.append("No request rejections, missing responses or unmatched recognized actions.")
    L.append("")

    if db_diff:
        L.append("## Database state transitions (committed snapshots)")
        L.append("")
        L.append(f"Snapshots: `{db_diff.get('before')}` ({db_diff.get('snapshot_before_utc')}) → "
                 f"`{db_diff.get('after')}` ({db_diff.get('snapshot_after_utc')})")
        L.append("")
        for label, d in (db_diff.get("accounts") or {}).items():
            sr = d.get("state_rev") or {}
            L.append(f"### {label}")
            L.append("")
            L.append(f"- state_rev: {sr.get('before')} → {sr.get('after')} (delta {sr.get('delta')})")
            docs = d.get("documents_changed") or []
            L.append("- documents changed: " + (", ".join(
                f"{x['domain']}({x['change']}"
                + (f", rev {x.get('before', {}).get('doc_rev')}→{x.get('after', {}).get('doc_rev')}" if x['change'] == 'changed' else "")
                + ")" for x in docs) or "none"))
            ops = d.get("operations_added") or []
            L.append(f"- account_operations committed: +{len(ops)}" + (
                ": " + "; ".join(f"{o.get('operation_kind')} rev={o.get('result_revision')} {_short(o.get('details'), 100)}" for o in ops[:12]) if ops else ""))
            qc = d.get("quest_changes") or {}
            qs = qc.get("states") or {}
            qa = qc.get("accepted") or {}
            qco = qc.get("completions") or {}
            L.append(f"- quest changes: states +{len(qs.get('added') or [])}/~{len(qs.get('changed') or [])}/-{len(qs.get('removed') or [])}, "
                     f"accepted +{len(qa.get('added') or [])}/~{len(qa.get('changed') or [])}/-{len(qa.get('removed') or [])}, "
                     f"completions +{len(qco.get('added') or [])}/~{len(qco.get('changed') or [])}/-{len(qco.get('removed') or [])}")
            ac = d.get("achievement_changes") or []
            L.append(f"- achievement changes: {len(ac)}" + (": " + ", ".join(f"achievement_id {x.get('achievement_id')}" for x in ac[:20]) if ac else ""))
            bc = d.get("bag_changes") or []
            L.append("- bag changes: " + (", ".join(f"item {x['item_id']} {x['before']}→{x['after']}" for x in bc[:20]) or "none"))
            wc = d.get("wallet_changes") or {}
            L.append(f"- wallet changes: {_short(wc, 240) if wc else 'none'}")
            mc = d.get("mail_changes") or {}
            L.append(f"- mail changes: account_mail +{len(mc.get('account_mail_added') or [])} "
                     f"welcome {len(d.get('welcome_before') or [])}→{len(d.get('welcome_after') or [])} "
                     f"admin {len(d.get('admin_mail_before') or [])}→{len(d.get('admin_mail_after') or [])}")
            rev = d.get("account_revisions") or {}
            if rev:
                L.append(f"- account_revisions: {_short(rev, 200)}")
            L.append("")

    if blueprint_audit:
        L.append("## Blueprint admin audit snapshot")
        L.append("")
        new_admin = blueprint_audit.get("admin_audit_new") or []
        L.append(f"- admin.audit_log rows: {blueprint_audit.get('total_rows_before')} → {blueprint_audit.get('total_rows_after')}, "
                 f"new during session: {len(new_admin)}")
        if blueprint_audit.get("admin_audit_before_available") is False:
            L.append("- note: the baseline snapshot has no blueprint_audit data; listed rows may predate the session.")
        L.append(f"- Blueprint local audit new entries: {blueprint_audit.get('local_audit_new_count', 0)}")
        for a in new_admin[:30]:
            L.append(f"- admin audit #{a.get('id')} {a.get('ts_utc')} {a.get('actor')} {a.get('action')} "
                     f"target={a.get('target')} result={a.get('result')} detail={_short(a.get('detail'), 160)}")
        for a in (blueprint_audit.get("local_audit_new") or [])[:20]:
            L.append(f"- local audit: {_short(a, 180)}")
        L.append("")

    if server_logs:
        L.append("## Server / DB-mode logs")
        L.append("")
        for name, info in (server_logs or {}).items():
            L.append(f"- `{name}`: {info.get('lines')} lines, db_mode_marker={info.get('db_mode_marker')}, "
                     f"errors={info.get('error_lines')}, warnings={info.get('warn_lines')}, bytes={info.get('bytes')}")
        L.append("")

    if collector:
        L.append("## Automated collection checkpoints")
        L.append("")
        cps = collector.get("checkpoints") or []
        if cps:
            for cp in cps[:40]:
                L.append(f"- `{cp.get('label')}` {cp.get('captured_utc')} state_rev={_short(cp.get('state_rev') or {})} "
                         f"captures={cp.get('captures_seen')}")
            if len(cps) > 40:
                L.append(f"- … {len(cps) - 40} more checkpoints")
        else:
            L.append("No periodic checkpoints were recorded.")
        if collector.get("errors"):
            L.append(f"- collector errors: {_short(collector.get('errors'), 240)}")
        L.append("")

    L.append("## Reconstructing independently")
    L.append("")
    L.append("- Use `captures/*.timeline.json` / `.timeline.txt` and the scrubbed raw captures in `captures/` for message order and bodies.")
    L.append("- Use `snapshot-diff.json` for committed DB state (documents, operations, quests, achievements, bag, wallet, mail) between the labelled snapshots.")
    L.append("- Use `logs/` for DB-mode server/recorder logs and `blueprint-audit-*.json` for Blueprint admin actions.")
    L.append("- Every bundle file hash is listed in `bundle.json`; re-scan for secrets before sharing.")
    L.append("")
    return "\n".join(L) + "\n"

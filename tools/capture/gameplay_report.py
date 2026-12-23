#!/usr/bin/env python3
"""Summarize gameplay actions from a recorded session, without hand labelling.

Reads the JSONL produced by the recorder (either the private server or an
official session), decodes app frames with the local proto extraction, groups
requests with the notifications they triggered, and reports:

  * which gameplay actions happened
  * whether the server accepted or rejected each one
  * what was consumed, granted and changed
  * team/world level and bag/money transitions
  * anomalies worth checking by hand (rejections with side effects, broken
    before/after chains, missing effects, requests with no response)

Usage:
    python tools/capture/gameplay_report.py data/logs/mitm-xxxx.log
    python tools/capture/gameplay_report.py capture.log --out report.md --json report.json
"""

import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import analyze_capture as ac

# request cmd -> (response cmd, category, action label)
ACTIONS = {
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

NOTIFY_NAMES = {
    10104: "character update",
    10106: "character break result",
    10117: "team/world level change",
    10144: "break reward result",
    10212: "bag change",
    10214: "item use result",
    10217: "items granted",
    10302: "task progress",
    10304: "task action reply",
    10315: "task accept notification",
    10404: "money update",
    105: "GM reply",
    10601: "buff sync",
    10602: "buff added",
    10603: "buff removed",
    20151: "motive equip result",
    20153: "motive level up result",
    20155: "motive refine result",
    20157: "motive decompose result",
    20159: "motive lock result",
    20161: "motive unequip result",
    20163: "motive query result",
    20165: "motive break result",
    20166: "motive added/updated",
    20167: "motive removed",
    20802: "attributes",
    22001: "equipment list",
    22003: "equipment wear result",
    22005: "equipment unwear result",
    22007: "equipment lock result",
    22008: "equipment added",
    22009: "equipment removed",
    22013: "equipment refine result",
    20203: "dungeon enter result",
    20205: "dungeon finish result",
    20454: "character attribute/exp update",
}

ID_KEYS = ("id", "item_id", "itemid", "goods_id", "config_id", "tid", "drop_id")
COUNT_KEYS = ("num", "count", "item_num", "item_count", "value", "amount", "add_num")
MONEY_KEYS = ("money_type", "type", "money_id")
VALUE_KEYS = ("value", "num", "count", "amount", "money")


def _base(k):
    return str(k).split("#", 1)[0].lower()


def _norm(v):
    if isinstance(v, dict):
        return {_base(k): _norm(x) for k, x in v.items()}
    if isinstance(v, list):
        return [_norm(x) for x in v]
    return v


def compact(v, limit=340):
    s = json.dumps(v, ensure_ascii=False, sort_keys=True, default=str)
    return s if len(s) <= limit else s[:limit] + "…"


def numbers_in(obj):
    if isinstance(obj, bool):
        return []
    if isinstance(obj, (int, float)):
        return [obj]
    if isinstance(obj, dict):
        out = []
        for v in obj.values():
            out += numbers_in(v)
        return out
    if isinstance(obj, list):
        out = []
        for v in obj:
            out += numbers_in(v)
        return out
    return []


def find_result(decoded):
    """Return the first server result/error code, or None."""
    if isinstance(decoded, dict):
        for k, val in decoded.items():
            if _base(k) in ("result", "ret", "code", "err", "error", "result_code") and isinstance(val, (int, bool)):
                return int(val)
        for v in decoded.values():
            r = find_result(v)
            if r is not None:
                return r
    elif isinstance(decoded, list):
        for v in decoded:
            r = find_result(v)
            if r is not None:
                return r
    return None


def collect_entries(decoded, id_keys=ID_KEYS, count_keys=COUNT_KEYS):
    """Find repeated id/count records anywhere in a decoded message."""
    out = []

    def walk(v):
        if isinstance(v, dict):
            lower = {_base(k): k for k in v}
            ik = next((lower[k] for k in id_keys if k in lower), None)
            ck = next((lower[k] for k in count_keys if k in lower), None)
            if ik is not None and ck is not None:
                iv, cv = v[ik], v[ck]
                if isinstance(iv, (int, str)) and isinstance(cv, (int, str)):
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


def level_state(decoded):
    """Extract PlayerLevelData blocks from a 10117 message if possible."""
    if not isinstance(decoded, dict):
        return {}
    decoded = _norm(decoded)

    def pick(v):
        if not isinstance(v, dict):
            return None
        v = _norm(v)
        keys = {str(k).lower(): k for k in v}
        need = ("team_level", "team_exp", "world_level_max", "world_level_cur")
        if all(k in keys for k in need):
            return {k: int(v[keys[k]]) for k in need}
        return None

    out = {}
    for field in ("update_list", "before_list", "level_data"):
        val = decoded.get(field)
        if isinstance(val, dict):
            p = pick(val)
            if p:
                out[field] = p
        elif isinstance(val, list) and val:
            p = pick(val[0])
            if p:
                out[field] = p
    for k, v in decoded.items():
        p = pick(v)
        if p and k not in out:
            out[k] = p
    return out


def decode_events(path):
    cmd_names = ac.load_cmd_names()
    schema = ac.Schema()
    events = []
    header = ""
    with open(path, encoding="utf-8", errors="replace") as f:
        first = f.readline()
        if first and not first.lstrip().startswith("{"):
            header = first.strip()
    for t_ms, direction, kind, cmd, body in ac.read_events(path):
        name = cmd_names.get(cmd, ("", ""))[0]
        msg = cmd_names.get(cmd, ("", ""))[1]
        decoded = None
        if kind == "app":
            if msg:
                try:
                    decoded = ac.safe_decode(schema, msg, body)
                except Exception:
                    decoded = None
            if decoded is None:
                decoded = {"_hex": body.hex()}
        events.append({
            "t_ms": t_ms,
            "dir": direction,
            "kind": kind,
            "cmd": cmd,
            "name": name,
            "msg": msg,
            "decoded": decoded,
        })
    return header, events


def analyze(path):
    header, events = decode_events(path)
    findings = []
    warnings = []
    actions = []
    level_frames = []
    gm_cmds = []
    unknown_c2s = {}
    initial_level = None
    current_level = None
    bag_delta = {}
    money_delta = {}
    login_times = []
    item_grants = []

    # Index s2c events between each c2s request. Responses are paired FIFO per
    # command id so pipelined/batched requests still find their own reply.
    import bisect
    app_events = [e for e in events if e["kind"] == "app"]
    s2c_by_cmd = {}
    for idx, e in enumerate(app_events):
        if e["dir"] == "s2c":
            s2c_by_cmd.setdefault(e["cmd"], []).append(idx)
    used_rsp = set()
    action_meta = []
    c2s_indices = [i for i, e in enumerate(app_events) if e["dir"] == "c2s"]
    for i, ev in enumerate(app_events):
        cmd = ev["cmd"]
        if ev["dir"] == "c2s" and cmd not in ACTIONS and cmd not in (10001, 10015, 10303, 10301, 10210, 10212, 10217, 10404, 10601):
            unknown_c2s[cmd] = unknown_c2s.get(cmd, 0) + 1
        if ev["dir"] != "c2s":
            continue
        if cmd == 10001:
            login_times.append(ev["t_ms"])
        if cmd not in ACTIONS:
            # Track notifications even outside action windows for the state model.
            continue
        rcmd, category, label = ACTIONS[cmd]
        response = None
        rsp_idx = None
        for cand in s2c_by_cmd.get(rcmd, []):
            if cand > i and cand not in used_rsp:
                response = app_events[cand]
                rsp_idx = cand
                used_rsp.add(cand)
                break
        action_meta.append({"ev": ev, "i": i, "response": response, "rsp_idx": rsp_idx, "rcmd": rcmd, "category": category, "label": label})

    # Attach notification frames to the closest preceding response/request in
    # the same burst so batched replies do not duplicate notifications.
    note_owner = {}
    action_anchors = []
    for ai, m in enumerate(action_meta):
        anchor = m["rsp_idx"] if m["rsp_idx"] is not None else m["i"]
        action_anchors.append((anchor, ai))
    for idx, e in enumerate(app_events):
        if e["dir"] != "s2c" or e["cmd"] not in NOTIFY_NAMES:
            continue
        if any(m["rsp_idx"] == idx for m in action_meta):
            continue
        best = None
        for anchor, ai in action_anchors:
            if anchor < idx and (best is None or anchor > best[0]):
                if e["t_ms"] - app_events[anchor]["t_ms"] <= 3000:
                    best = (anchor, ai)
        if best is not None:
            note_owner.setdefault(best[1], []).append(e)

    for ai, m in enumerate(action_meta):
        ev = m["ev"]
        cmd = ev["cmd"]
        i = m["i"]
        response = m["response"]
        rcmd = m["rcmd"]
        category = m["category"]
        label = m["label"]
        decoded_req = ev["decoded"] if isinstance(ev["decoded"], dict) else {}
        decoded_rsp = response["decoded"] if response and isinstance(response["decoded"], dict) else {}
        result = find_result(response["decoded"]) if response else -999
        # Notification evidence
        notes = []
        spent_items = []
        gained_items = []
        spent_money = []
        gained_money = []
        level_changes = []
        attrs = []
        for n in note_owner.get(ai, []):
            if n is response:
                continue
            if n["cmd"] not in NOTIFY_NAMES and n["cmd"] not in (10102, 10211, 10315, 10312):
                continue
            d = n["decoded"]
            notes.append({"cmd": n["cmd"], "name": NOTIFY_NAMES.get(n["cmd"], n["name"]) or str(n["cmd"]), "data": d})
            if n["cmd"] == 10212:
                for iid, num in collect_entries(d):
                    if num < 0:
                        spent_items.append((iid, -num))
                        bag_delta[iid] = bag_delta.get(iid, 0) - num * -1
                    else:
                        gained_items.append((iid, num))
                    bag_delta[iid] = bag_delta.get(iid, 0) + num
            elif n["cmd"] == 10217:
                for iid, num in collect_entries(d):
                    gained_items.append((iid, num))
                    item_grants.append((ev["t_ms"], iid, num))
                    bag_delta[iid] = bag_delta.get(iid, 0) + num
            elif n["cmd"] == 10404:
                for mt, val in extract_money(d):
                    money_delta[mt] = val
            elif n["cmd"] == 10117:
                ls = level_state(d)
                if ls:
                    level_changes.append(ls)
            elif n["cmd"] == 20802:
                attrs.append(d)
        if response and response["cmd"] == 20205:
            # reward_list is authoritative for dungeon rewards
            for iid, num in collect_entries(response["decoded"]):
                if (iid, num) not in gained_items:
                    gained_items.append((iid, num))
        if category == "gm":
            text = ""
            if isinstance(decoded_req, dict):
                for k, v in decoded_req.items():
                    if isinstance(v, str):
                        text = v
                        break
            gm_cmds.append(text)
        # Heuristic flags
        if result not in (None, 0, -999):
            msg = f"{label} rejected at t={ev['t_ms']} with result={result}"
            if gained_items or gained_money or (category == "shop" and spent_money):
                msg += " but side-effect notifications were also present"
                warnings.append(msg)
            findings.append({"severity": "error", "t_ms": ev["t_ms"], "action": label, "message": msg})
        if response is None:
            msg = f"{label} at t={ev['t_ms']} has no response frame matching cmd {rcmd}"
            warnings.append(msg)
            findings.append({"severity": "warn", "t_ms": ev["t_ms"], "action": label, "message": msg})
        is_query = any(w in label for w in ("open", "query", "list"))
        if result == 0 and not is_query and category in ("shop", "item", "character", "motive", "equipment", "dungeon", "world"):
            if not notes and not gained_items and not attrs and not level_changes:
                msg = f"{label} at t={ev['t_ms']} succeeded with no observable state notification"
                warnings.append(msg)
                findings.append({"severity": "warn", "t_ms": ev["t_ms"], "action": label, "message": msg})
        actions.append({
            "t_ms": ev["t_ms"],
            "category": category,
            "action": label,
            "req_cmd": cmd,
            "req_name": ev["name"] or ev["msg"],
            "rsp_cmd": rcmd,
            "rsp_name": response["name"] if response else "",
            "result": result,
            "request": decoded_req,
            "response": decoded_rsp,
            "notifications": notes,
            "spent_items": spent_items,
            "gained_items": gained_items,
            "spent_money": spent_money,
            "gained_money": gained_money,
            "level_changes": level_changes,
            "attrs": attrs,
        })

    # State model from all events (not just action windows)
    for ev in app_events:
        if ev["dir"] != "s2c":
            continue
        d = ev["decoded"]
        if ev["cmd"] == 10016:
            # RoleInfo inside map enter
            def find_level(obj):
                if isinstance(obj, dict):
                    for k, v in obj.items():
                        if _base(k) == "level_data" and isinstance(v, dict):
                            keys = {str(x).lower(): x for x in _norm(v)}
                            if "team_level" in keys:
                                nv = _norm(v)
                                return {k2: int(nv[k2]) for k2 in ("team_level", "team_exp", "world_level_max", "world_level_cur") if k2 in nv}
                        r = find_level(v)
                        if r:
                            return r
                elif isinstance(obj, list):
                    for v in obj:
                        r = find_level(v)
                        if r:
                            return r
                return None
            lv = find_level(d)
            if lv:
                if initial_level is None:
                    initial_level = lv
                current_level = lv
        elif ev["cmd"] == 10117:
            ls = level_state(d)
            if ls:
                level_frames.append((ev["t_ms"], ls))
            upd = ls.get("update_list")
            bef = ls.get("before_list")
            if upd:
                if current_level is not None and bef:
                    mismatch = [k for k in bef if k in current_level and current_level.get(k) != bef.get(k)]
                    if mismatch:
                        warnings.append(
                            f"10117 before_list does not match last known state at t={ev['t_ms']}: {mismatch}"
                        )
                current_level = upd
        elif ev["cmd"] == 10210 or ev["cmd"] == 10211:
            # bag list snapshots, helpful after relog
            pass

    # Level chain analysis
    for idx, (t, ls) in enumerate(level_frames):
        upd = ls.get("update_list")
        if upd:
            if upd.get("world_level_cur", 0) > upd.get("world_level_max", 0):
                findings.append({"severity": "error", "t_ms": t, "action": "level state", "message": "world_level_cur > world_level_max"})
            if upd.get("team_level", 0) < 1:
                findings.append({"severity": "error", "t_ms": t, "action": "level state", "message": "team_level is zero"})
            if upd.get("world_level_max", 0) > max((x[1].get("update_list", {}).get("world_level_max", 0) for x in level_frames[:idx] if x[1].get("update_list")), default=upd.get("world_level_max", 0)):
                pass
    # Monotonic team level / world max
    last_team = 0
    last_wmax = 0
    for t, ls in level_frames:
        upd = ls.get("update_list") or {}
        if upd:
            if upd.get("team_level", 0) < last_team:
                warnings.append(f"team_level decreased at t={t}: {last_team} -> {upd.get('team_level')}")
            if upd.get("world_level_max", 0) < last_wmax:
                warnings.append(f"world_level_max decreased at t={t}: {last_wmax} -> {upd.get('world_level_max')}")
            last_team = max(last_team, upd.get("team_level", 0))
            last_wmax = max(last_wmax, upd.get("world_level_max", 0))

    if gm_cmds:
        findings.append({
            "severity": "warn",
            "t_ms": actions[0]["t_ms"] if actions else 0,
            "action": "GM commands",
            "message": f"{len(gm_cmds)} GM command(s) used; those grants are not natural acquisition: {gm_cmds}",
        })

    categories = {}
    for a in actions:
        categories[a["category"]] = categories.get(a["category"], 0) + 1

    return {
        "capture": os.path.basename(path),
        "header": header,
        "total_events": len(events),
        "app_events": len(app_events),
        "logins": len(login_times),
        "login_times": login_times,
        "actions": actions,
        "action_categories": categories,
        "level_frames": level_frames,
        "initial_level": initial_level,
        "final_level": current_level,
        "bag_delta": bag_delta,
        "item_grants": item_grants,
        "gm_commands": gm_cmds,
        "findings": findings,
        "warnings": warnings,
        "unknown_c2s": unknown_c2s,
    }


def render_markdown(rep):
    L = []
    L.append(f"# Gameplay report: {rep['capture']}")
    L.append("")
    if rep["header"]:
        L.append(f"Session header: `{rep['header']}`")
        L.append("")
    L.append(f"- app frames: {rep['app_events']} / total events: {rep['total_events']}")
    L.append(f"- logins observed: {rep['logins']}")
    L.append(f"- recognized gameplay actions: {len(rep['actions'])}")
    if rep["action_categories"]:
        L.append("- action categories: " + ", ".join(f"{k}={v}" for k, v in sorted(rep["action_categories"].items())))
    if rep["initial_level"]:
        L.append(f"- level at start: {rep['initial_level']}")
    if rep["final_level"]:
        L.append(f"- level at end: {rep['final_level']}")
    if rep["gm_commands"]:
        L.append(f"- GM commands used: {rep['gm_commands']}")
    L.append("")
    L.append("## Findings")
    L.append("")
    if not rep["findings"]:
        L.append("No objective failures or suspicious sequences were detected by the automatic checks.")
    else:
        for f in rep["findings"]:
            L.append(f"- [{f['severity']}] {f['message']}")
    if rep["warnings"] and not rep["findings"]:
        for w in rep["warnings"]:
            L.append(f"- [warn] {w}")
    L.append("")
    L.append("## Actions")
    L.append("")
    if not rep["actions"]:
        L.append("No recognized gameplay actions in this recording.")
    for a in rep["actions"]:
        if a["result"] == -999:
            status = "no response"
        elif a["result"] in (0, None):
            status = "ok" if a["result"] == 0 else "ok (no result field)"
        else:
            status = f"FAILED result={a['result']}"
        L.append(f"### {a['t_ms']} ms · {a['action']} · {status}")
        L.append("")
        L.append(f"- request: `{a['req_cmd']} {a['req_name']}` {compact(a['request'])}")
        L.append(f"- response: `{a['rsp_cmd']} {a['rsp_name']}` {compact(a['response'])}")
        if a["spent_items"]:
            L.append(f"- spent items: {a['spent_items']}")
        if a["gained_items"]:
            L.append(f"- gained items: {a['gained_items']}")
        if a["level_changes"]:
            L.append(f"- level changes: {compact(a['level_changes'])}")
        if a["notifications"]:
            for n in a["notifications"]:
                if n["cmd"] in (10117, 10212, 10217, 10404, 22008, 20166, 10602, 10603, 10302, 20205):
                    L.append(f"- notification `{n['cmd']} {n['name']}`: {compact(n['data'])}")
            extra = [n for n in a["notifications"] if n["cmd"] not in (10117, 10212, 10217, 10404, 22008, 20166, 10602, 10603, 10302, 20205)]
            if extra:
                L.append(f"- other notifications: {[(n['cmd'], n['name']) for n in extra]}")
        L.append("")
    L.append("## Level progression timeline")
    L.append("")
    if not rep["level_frames"]:
        L.append("No 10117 team/world level frames in this recording.")
    for t, ls in rep["level_frames"]:
        L.append(f"- {t} ms: {compact(ls)}")
    L.append("")
    if rep["bag_delta"]:
        L.append("## Net item delta observed")
        L.append("")
        for k in sorted(rep["bag_delta"]):
            v = rep["bag_delta"][k]
            if v:
                L.append(f"- {k}: {v:+d}")
        L.append("")
    if rep["unknown_c2s"]:
        L.append("## Commands not yet mapped to a gameplay action")
        L.append("")
        for c, n in sorted(rep["unknown_c2s"].items(), key=lambda x: -x[1]):
            L.append(f"- {c}: {n} request(s)")
        L.append("")
    return "\n".join(L)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("capture", help="recorded mitm JSONL log")
    ap.add_argument("--out", default="", help="write markdown report here")
    ap.add_argument("--json", default="", help="write machine-readable JSON here")
    args = ap.parse_args()
    rep = analyze(args.capture)
    md = render_markdown(rep)
    if args.out:
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        open(args.out, "w", encoding="utf-8").write(md)
        print(f"wrote {args.out}")
    else:
        print(md)
    if args.json:
        os.makedirs(os.path.dirname(os.path.abspath(args.json)), exist_ok=True)
        json.dump(rep, open(args.json, "w", encoding="utf-8"), indent=1, ensure_ascii=False)
        print(f"wrote {args.json}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

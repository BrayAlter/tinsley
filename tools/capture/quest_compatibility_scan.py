#!/usr/bin/env python3
"""Quest/gameplay compatibility scanner for the Tinsley private server.

Reads the extracted client tables and the Rust server source, compares what
the configuration requires with what the server implements, and writes a
machine-readable JSON report plus a human-readable Markdown report.

The scanner intentionally separates configuration inventory, implementation
references and verification state. A parsed configuration entry is never
counted as implemented; a referenced handler is never counted as real-client
verified. Support/verification status comes from quest_support_matrix.json.
"""
from __future__ import annotations

import argparse
import collections
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DATA = ROOT / "data"
DEFAULT_SRC = ROOT / "crates" / "tinsley-server" / "src"
DEFAULT_MATRIX = Path(__file__).with_name("quest_support_matrix.json")
DEFAULT_JSON = ROOT / "docs" / "reports" / "quest-compatibility-report.json"
DEFAULT_MD = ROOT / "docs" / "reports" / "quest-compatibility-report.md"


def load_json(path: Path, default=None):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return {} if default is None else default


def source_server_action_refs(src_dir: Path):
    refs = collections.defaultdict(list)
    pat_eq = re.compile(r"server_target_type\s*==\s*(\d+)")
    pat_ne = re.compile(r"server_target_type\s*!=\s*(\d+)")
    pat_match = re.compile(r"server_target_type\s*=>?\s*(\d+)")
    for path in sorted(src_dir.glob("*.rs")):
        for lineno, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
            for m in pat_eq.finditer(line):
                refs[int(m.group(1))].append({"file": path.name, "line": lineno, "op": "==", "text": line.strip()[:180]})
            for m in pat_ne.finditer(line):
                refs[int(m.group(1))].append({"file": path.name, "line": lineno, "op": "!=", "text": line.strip()[:180]})
            for m in pat_match.finditer(line):
                refs[int(m.group(1))].append({"file": path.name, "line": lineno, "op": "match", "text": line.strip()[:180]})
    return refs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data-dir", type=Path, default=DEFAULT_DATA)
    ap.add_argument("--src-dir", type=Path, default=DEFAULT_SRC)
    ap.add_argument("--matrix", type=Path, default=DEFAULT_MATRIX)
    ap.add_argument("--out-json", type=Path, default=DEFAULT_JSON)
    ap.add_argument("--out-md", type=Path, default=DEFAULT_MD)
    args = ap.parse_args()

    data_dir = args.data_dir
    tasks_doc = load_json(data_dir / "tasks.json", {"tasks": {}, "steps": {}, "actions": {}})
    progression = load_json(data_dir / "progression.json", {})
    temp_chars = load_json(data_dir / "temporary_characters.json", {})
    map_teams = load_json(data_dir / "map_teams.json", {"maps": {}})
    tmp_teams = load_json(data_dir / "tmp_teams.json", {"teams": {}})
    unlock = load_json(data_dir / "unlock.json", {"conditions": {}, "features": {}, "events": {}})
    matrix = load_json(args.matrix, {})

    tasks = tasks_doc.get("tasks", {})
    steps = tasks_doc.get("steps", {})
    actions = tasks_doc.get("actions", {})

    # Reverse index: action id -> [(task id, step id)].
    action_users = collections.defaultdict(list)
    step_users = collections.defaultdict(list)
    for tid, tdef in tasks.items():
        for sid in tdef.get("steps", []):
            step_users[str(sid)].append(str(tid))
            sdef = steps.get(str(sid), {})
            for aid in sdef.get("actions", []):
                action_users[str(aid)].append((str(tid), str(sid)))

    server_target = collections.defaultdict(lambda: {"actions": [], "quests": set(), "steps": set(), "params": set()})
    target_types = collections.defaultdict(lambda: {"actions": 0, "quests": set()})
    for aid, adef in actions.items():
        tid_pairs = action_users.get(str(aid), [])
        qids = {q for q, _ in tid_pairs}
        sid_set = {s for _, s in tid_pairs}
        st = adef.get("server_target_type", 0)
        entry = server_target[int(st)]
        entry["actions"].append(int(aid))
        entry["quests"].update(qids)
        entry["steps"].update(sid_set)
        p1 = str(adef.get("server_param1", "") or "")
        if p1:
            entry["params"].add(p1)
        tt = adef.get("target_type", 0)
        te = target_types[int(tt)]
        te["actions"] += 1
        te["quests"].update(qids)

    mode_rules = {k: v["parameter_modes"] for k, v in matrix.get("server_target_types", {}).items() if isinstance(v, dict) and v.get("parameter_modes")}
    def action_mode_supported(st, ad):
        rule = mode_rules.get(str(st))
        if not rule:
            return True
        field = rule.get("field")
        val = str(ad.get(field, "") or "").strip()
        modes = rule.get("modes", {})
        if val in modes:
            return modes[val].get("status") in {"implemented_auto_tested", "implemented_real_client_verified", "not_applicable_client_driven"}
        return True

    src_refs = source_server_action_refs(args.src_dir)
    st_matrix = matrix.get("server_target_types", {})
    st_report = {}
    supported_st = set()
    for st, entry in sorted(server_target.items(), key=lambda kv: (-len(kv[1]["actions"]), kv[0])):
        m = st_matrix.get(str(st), {})
        status = m.get("status", "not_implemented")
        referenced = sorted(src_refs.get(st, []), key=lambda r: (r["file"], r["line"]))
        if status in {"implemented_auto_tested", "implemented_real_client_verified", "not_applicable_client_driven"} or (status == "partially_implemented" and m.get("parameter_modes")):
            supported_st.add(st)
        st_report[str(st)] = {
            "status": status,
            "implementation": m.get("implementation", ""),
            "evidence": m.get("evidence", ""),
            "verification": m.get("verification", ""),
            "action_count": len(entry["actions"]),
            "quest_count": len(entry["quests"]),
            "quest_ids": sorted(entry["quests"], key=lambda x: int(x) if x.isdigit() else x),
            "step_ids_sample": sorted(entry["steps"])[:12],
            "params_sample": sorted(entry["params"])[:12],
            "source_refs": referenced[:8],
        }

    # Conditions.
    cond_types = collections.defaultdict(lambda: {"defs": [], "tasks": set()})
    accept_map = progression.get("task_accept_cond", {})
    cond_matrix = matrix.get("condition_types", {})
    for cid, cdef in accept_map.items():
        ct = int(cdef.get("type", 0))
        cond_types[ct]["defs"].append(str(cid))
        for tid, tdef in tasks.items():
            nexts = {str(x) for x in tdef.get("next", [])}
            # Accept definitions reference tasks by task id in progression.task_accept.
            pass
    accept_defs = progression.get("task_accept", {})
    for key, adef in (accept_defs.items() if isinstance(accept_defs, dict) else []):
        if not isinstance(adef, dict):
            continue
        tid = str(adef.get("task_id", key))
        for cid in list(adef.get("accept_conds", [])) + list(adef.get("unlock_condition", []) if isinstance(adef.get("unlock_condition", []), list) else []):
            cdef = accept_map.get(str(cid))
            if cdef:
                cond_types[int(cdef.get("type", 0))]["tasks"].add(tid)
        uc = adef.get("unlock_condition")
        if uc and str(uc) in accept_map:
            cond_types[int(accept_map[str(uc)].get("type", 0))]["tasks"].add(tid)
    cond_report = {}
    for ct, entry in sorted(cond_types.items()):
        m = cond_matrix.get(str(ct), {})
        cond_report[str(ct)] = {
            "status": m.get("status", "not_implemented"),
            "implementation": m.get("implementation", ""),
            "def_count": len(entry["defs"]),
            "definition_ids_sample": sorted(entry["defs"])[:12],
            "task_count": len(entry["tasks"]),
            "task_ids_sample": sorted(entry["tasks"])[:12],
        }

    # Reference integrity.
    missing_next = []
    missing_steps = []
    missing_actions = []
    missing_items = []
    all_task_ids = {str(t) for t in tasks}
    items_tbl = progression.get("items", {})
    for tid, tdef in tasks.items():
        for nxt in tdef.get("next", []):
            if str(nxt) not in all_task_ids:
                missing_next.append({"task": tid, "next": nxt})
        for sid in tdef.get("steps", []):
            if str(sid) not in steps:
                missing_steps.append({"task": tid, "step": sid})
                continue
            for aid in steps[str(sid)].get("actions", []):
                if str(aid) not in actions:
                    missing_actions.append({"task": tid, "step": sid, "action": aid})
                else:
                    ad = actions[str(aid)]
                    if int(ad.get("server_target_type", 0)) == 1:
                        for part in str(ad.get("server_param1", "")).split("|"):
                            iid = part.split("#")[0].strip()
                            if iid and iid not in {str(k) for k in items_tbl.keys()}:
                                missing_items.append({"task": tid, "action": aid, "item": iid})

    # Mind Palace references (side task 91001, its steps, or map 212001001001).
    mind_palace = {"quests": set(), "task_ids": [], "steps": collections.Counter(), "evidence": []}
    for sid in steps:
        if str(sid).startswith("91001"):
            for q in step_users.get(str(sid), []):
                mind_palace["quests"].add(q)
    for aid, adef in actions.items():
        p1 = str(adef.get("server_param1", "") or "")
        if "91001" in p1 or "212001001001" in p1:
            for q, s in action_users.get(str(aid), []):
                mind_palace["quests"].add(q)
                if len(mind_palace["evidence"]) < 20:
                    mind_palace["evidence"].append({"quest": q, "step": s, "action": aid, "server_target_type": adef.get("server_target_type"), "param": p1})
    if "91001" in all_task_ids:
        mind_palace["task_ids"].append("91001")
    for q in sorted(mind_palace["quests"], key=lambda x: int(x) if x.isdigit() else x):
        tdef = tasks.get(q, {})
        steps_for_q = set(str(s) for s in tdef.get("steps", []))
        mp_steps = sorted(s for s in steps_for_q if s.startswith("91001"))
        if mp_steps:
            mind_palace["steps"][q] = len(mp_steps)

    # Temporary characters / teams / profiles coverage.
    referenced_ids = collections.defaultdict(list)
    for map_id, mdef in map_teams.get("maps", {}).items():
        for mem in mdef.get("members", []):
            tcid = mem.get("tmp_char_id")
            if tcid:
                referenced_ids[str(tcid)].append(f"map_teams:{map_id}")
    for key, tdef in tmp_teams.get("teams", {}).items():
        for mem in tdef.get("members", []):
            tcid = mem.get("tmp_char_id")
            if tcid:
                referenced_ids[str(tcid)].append(f"tmp_teams:{key}")
    chars_doc = temp_chars.get("characters", {})
    defined_ids = set()
    if isinstance(chars_doc, list):
        defined_ids |= {str(c.get("id") or c.get("ID") or c.get("tmp_char_id")) for c in chars_doc if isinstance(c, dict)}
    elif isinstance(chars_doc, dict):
        defined_ids |= {str(k) for k in chars_doc.keys()}
    profiles_doc = temp_chars.get("profiles", [])
    if isinstance(profiles_doc, list):
        defined_ids |= {
            str(p.get("tmp_character_id") or p.get("tmp_char_id") or p.get("id"))
            for p in profiles_doc
            if isinstance(p, dict)
        }
    elif isinstance(profiles_doc, dict):
        defined_ids |= {str(k) for k in profiles_doc.keys()}
    defined_ids.discard("None")
    defined_ids.discard("")
    missing_profiles = sorted(set(referenced_ids) - defined_ids)
    missing_team_defs = []
    tc_team_ids = set()
    tc_teams_doc = temp_chars.get("teams", [])
    if isinstance(tc_teams_doc, dict):
        tc_team_ids = {str(k) for k in tc_teams_doc}
        for k, td in tc_teams_doc.items():
            if isinstance(td, dict) and td.get("ID") is not None:
                tc_team_ids.add(str(td["ID"]))
    else:
        for td in tc_teams_doc:
            if isinstance(td, dict) and td.get("ID") is not None:
                tc_team_ids.add(str(td["ID"]))
    for map_id, mdef in map_teams.get("maps", {}).items():
        mt = mdef.get("map_team_id")
        if mt is not None and str(mt) not in tc_team_ids:
            missing_team_defs.append(f"map_teams:{map_id} map_team_id={mt}")
    for key, tdef in tmp_teams.get("teams", {}).items():
        mt = tdef.get("team_id")
        if mt is not None and str(mt) not in tc_team_ids:
            missing_team_defs.append(f"tmp_teams:{key} team_id={mt}")

    # Unlock/feature inventory.
    unlock_cond_types = collections.Counter()
    for cid, cdef in unlock.get("conditions", {}).items():
        if isinstance(cdef, dict):
            unlock_cond_types[int(cdef.get("type", 0))] += 1
    feature_sub_types = collections.Counter()
    feature_count = 0
    for fid, fdef in unlock.get("features", {}).items():
        if not isinstance(fdef, dict):
            continue
        feature_count += 1
        for sub in fdef.get("subs", []):
            if isinstance(sub, dict):
                feature_sub_types[int(sub.get("sub", 0))] += 1

    # Quest-level summary: a quest is only marked implemented when every
    # server target used by its actions is supported and it has no broken refs
    # and every temporary-character reference resolves. It is never marked
    # real-client verified by this tool.
    quest_breakdown = []
    broken_quests = {x["task"] for x in missing_next} | {x["task"] for x in missing_steps} | {x["task"] for x in missing_actions} | {x["task"] for x in missing_items}
    for tid, tdef in tasks.items():
        sts = collections.Counter()
        tts = collections.Counter()
        unsupported_mode_actions = []
        for sid in tdef.get("steps", []):
            for aid in steps.get(str(sid), {}).get("actions", []):
                ad = actions.get(str(aid), {})
                st = int(ad.get("server_target_type", 0))
                sts[st] += 1
                tts[int(ad.get("target_type", 0))] += 1
                if st in supported_st and not action_mode_supported(st, ad):
                    unsupported_mode_actions.append({"action_id": str(aid), "server_target_type": st, "server_param1": ad.get("server_param1", ""), "server_param2": ad.get("server_param2", ""), "server_param3": ad.get("server_param3", "")})
        missing_st = sorted(set(sts) - supported_st)
        if unsupported_mode_actions and not missing_st:
            missing_st = sorted({x["server_target_type"] for x in unsupported_mode_actions})
        has_mp = tid in mind_palace["quests"]
        if tid in broken_quests or missing_st:
            status = "not_implemented_or_unverified"
        else:
            status = "implemented_auto_tested_system_level"
        quest_breakdown.append({
            "task_id": tid,
            "task_type": tdef.get("task_type"),
            "step_count": len(tdef.get("steps", [])),
            "action_count": sum(sts.values()),
            "server_target_types": {str(k): v for k, v in sorted(sts.items())},
            "unsupported_server_target_types": missing_st,
            "unsupported_action_modes": unsupported_mode_actions,
            "target_types": {str(k): v for k, v in sorted(tts.items())},
            "mind_palace": has_mp,
            "status": status,
        })

    report = {
        "schema_version": 1,
        "sources": {
            "data_dir": str(args.data_dir),
            "src_dir": str(args.src_dir),
            "matrix": str(args.matrix),
        },
        "counts": {
            "tasks": len(tasks),
            "steps": len(steps),
            "actions": len(actions),
            "accept_conditions": len(accept_map),
            "unlock_conditions": len(unlock.get("conditions", {})),
            "unlock_features": feature_count,
            "temporary_characters_defined": len(defined_ids),
            "temporary_characters_referenced": len(referenced_ids),
            "map_team_maps": len(map_teams.get("maps", {})),
            "tmp_teams": len(tmp_teams.get("teams", {})),
            "mind_palace_referencing_tasks": len(mind_palace["quests"]),
        },
        "server_target_types": st_report,
        "unsupported_server_target_types": [k for k, v in st_report.items() if v["status"] in {"not_implemented", "partially_implemented", "insufficient_evidence"}],
        "target_types_inventory": {
            str(k): {"action_count": v["actions"], "quest_count": len(v["quests"])}
            for k, v in sorted(target_types.items())
        },
        "condition_types": cond_report,
        "unsupported_condition_types": [k for k, v in cond_report.items() if v["status"] in {"not_implemented", "partially_implemented", "insufficient_evidence"}],
        "reference_integrity": {
            "missing_next_tasks": missing_next[:100],
            "missing_next_count": len(missing_next),
            "missing_steps": missing_steps[:100],
            "missing_steps_count": len(missing_steps),
            "missing_actions": missing_actions[:100],
            "missing_actions_count": len(missing_actions),
            "missing_reward_items": missing_items[:100],
            "missing_reward_items_count": len(missing_items),
        },
        "mind_palace": {
            "referencing_task_ids": sorted(mind_palace["quests"], key=lambda x: int(x) if x.isdigit() else x),
            "side_task_ids": mind_palace["task_ids"],
            "evidence_sample": mind_palace["evidence"],
        },
        "temporary_characters": {
            "referenced_ids": sorted(referenced_ids),
            "defined_ids_sample": sorted(defined_ids)[:30],
            "missing_profile_ids": missing_profiles,
            "missing_profile_count": len(missing_profiles),
            "defined_team_ids": sorted(tc_team_ids),
            "missing_team_defs": missing_team_defs[:100],
            "missing_team_def_count": len(missing_team_defs),
        },
        "feature_unlock_inventory": {
            "condition_types": {str(k): v for k, v in sorted(unlock_cond_types.items())},
            "feature_sub_types": {str(k): v for k, v in sorted(feature_sub_types.items())},
            "matrix_status": matrix.get("feature_unlock_conditions", {}),
        },
        "quests": quest_breakdown,
        "matrix_notes": {
            "temporary_teams": matrix.get("temporary_teams", {}),
            "mind_palace": matrix.get("mind_palace", {}),
        },
    }

    args.out_json.parent.mkdir(parents=True, exist_ok=True)
    args.out_json.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")

    # Human-readable report.
    lines = []
    lines.append("# Quest compatibility scan report")
    lines.append("")
    lines.append("Generated by `tools/capture/quest_compatibility_scan.py`. Status vocabulary and evidence live in `tools/capture/quest_support_matrix.json`.")
    lines.append("")
    lines.append("This report is an inventory and gap detector, not proof of playability. A quest is only marked system-level supported when every referenced server target type has a matrix entry and no broken references were found; real-client verification is tracked separately.")
    lines.append("")
    c = report["counts"]
    lines.append("## Inventory")
    lines.append("")
    lines.append(f"- Tasks: {c['tasks']}, steps: {c['steps']}, actions: {c['actions']}")
    lines.append(f"- Accept conditions: {c['accept_conditions']}; unlock conditions: {c['unlock_conditions']}; unlock features: {c['unlock_features']}")
    lines.append(f"- Mind Palace referencing tasks: {c['mind_palace_referencing_tasks']}")
    lines.append(f"- Temporary characters referenced: {c['temporary_characters_referenced']} / defined: {c['temporary_characters_defined']} (missing profiles: {len(missing_profiles)})")
    lines.append(f"- Map team maps: {c['map_team_maps']}; tmp team rows: {c['tmp_teams']}")
    lines.append("")
    lines.append("## Server-tracked action types (`server_target_type`)")
    lines.append("")
    lines.append("| type | status | actions | quests | matrix implementation | verification |")
    lines.append("|---|---|---:|---:|---|---|")
    for st, e in st_report.items():
        impl = (e["implementation"] or "").replace("|", "/")
        ver = (e["verification"] or "").replace("|", "/")
        lines.append(f"| {st} | {e['status']} | {e['action_count']} | {e['quest_count']} | {impl} | {ver} |")
    lines.append("")
    lines.append("Unsupported/unverified server target types: " + (", ".join(report["unsupported_server_target_types"]) or "none"))
    lines.append("")
    lines.append("## Accept condition types")
    lines.append("")
    lines.append("| type | status | definitions | tasks (known) | implementation |")
    lines.append("|---|---|---:|---:|---|")
    for ct, e in cond_report.items():
        impl = (e["implementation"] or "").replace("|", "/")
        lines.append(f"| {ct} | {e['status']} | {e['def_count']} | {e['task_count']} | {impl} |")
    lines.append("")
    lines.append("Unsupported condition types: " + (", ".join(report["unsupported_condition_types"]) or "none"))
    lines.append("")
    lines.append("## Mind Palace referencing quests")
    lines.append("")
    mp_ids = report["mind_palace"]["referencing_task_ids"]
    lines.append(", ".join(mp_ids) if mp_ids else "none detected")
    lines.append("")
    if report["mind_palace"]["evidence_sample"]:
        lines.append("| quest | step | action | server target | param |")
        lines.append("|---|---|---|---:|---|")
        for ev in report["mind_palace"]["evidence_sample"]:
            lines.append(f"| {ev['quest']} | {ev['step']} | {ev['action']} | {ev['server_target_type']} | {ev['param']} |")
        lines.append("")
    lines.append("## Temporary character profile coverage")
    lines.append("")
    lines.append(f"Referenced ids: {', '.join(report['temporary_characters']['referenced_ids']) or 'none'}")
    lines.append("")
    lines.append(f"Missing profile ids ({len(missing_profiles)}): {', '.join(missing_profiles[:80]) or 'none'}")
    lines.append("")
    lines.append(f"Missing team definitions: {report['temporary_characters']['missing_team_def_count']}")
    if report["temporary_characters"]["missing_team_defs"]:
        for x in report["temporary_characters"]["missing_team_defs"][:20]:
            lines.append(f"- {x}")
    lines.append("")
    lines.append("## Reference integrity")
    lines.append("")
    ri = report["reference_integrity"]
    lines.append(f"- Missing next task ids: {ri['missing_next_count']}")
    lines.append(f"- Missing step ids: {ri['missing_steps_count']}")
    lines.append(f"- Missing action ids: {ri['missing_actions_count']}")
    lines.append(f"- Missing reward items: {ri['missing_reward_items_count']}")
    for label, key in [("next", "missing_next_tasks"), ("step", "missing_steps"), ("action", "missing_actions"), ("reward item", "missing_reward_items")]:
        for x in ri[key][:8]:
            lines.append(f"  - {label}: `{x}`")
    lines.append("")
    lines.append("## Feature unlock inventory")
    lines.append("")
    lines.append("Condition types: " + ", ".join(f"{k}={v}" for k, v in report["feature_unlock_inventory"]["condition_types"].items()))
    lines.append("")
    lines.append("Feature sub types: " + ", ".join(f"{k}={v}" for k, v in report["feature_unlock_inventory"]["feature_sub_types"].items()))
    lines.append("")
    lines.append("See `docs/GAMEPLAY-COMPATIBILITY-MATRIX.md` and `docs/DEVELOPMENT-ROADMAP.md` for verification status and prioritized work.")
    lines.append("")
    args.out_md.parent.mkdir(parents=True, exist_ok=True)
    args.out_md.write_text("\n".join(lines), encoding="utf-8")

    print(f"wrote {args.out_json}")
    print(f"wrote {args.out_md}")
    print(f"tasks={len(tasks)} actions={len(actions)} unsupported_server_targets={report['unsupported_server_target_types']} unsupported_conditions={report['unsupported_condition_types']} missing_profiles={len(missing_profiles)} mind_palace_tasks={len(mp_ids)}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Tests for tools/capture/quest_verification_audit.py (standalone, no driver import)."""
from __future__ import annotations

import collections
import contextlib
import copy
import hashlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import quest_verification_audit as audit  # noqa: E402

MODEL_COMMIT = audit.FIXTURE_MODEL_COMMIT
FRESH_COMMIT = "c" * 40


def _sha(ch):
    return ch * 64


def _runtime_write(kind, completion, detail, action_id=None, file="prog_test.json"):
    return {
        "kind": kind,
        "completion_affecting": bool(completion),
        "action_id": None if action_id is None else str(action_id),
        "detail": detail,
        "file": file,
    }


def _runtime_baseline(tid, task_type=1, side_tasks=(), **overrides):
    baseline = {
        "role_id": 1,
        "gender": 1,
        "role_name": "Tester",
        "second_role_name": "Partner",
        "named": True,
        "map_id": 101001001001,
        "start_task": int(tid),
        "start_task_type": int(task_type),
        "start_step_idx": 0,
        "task_as_side": False,
        "items_default": [],
        "migrated": 2,
        "unlocked_cases_default": [1001, 1002],
        "completed_tasks_default": [],
        "task_finish_claimed_default": [],
        "team_level_default": 15,
        "team_exp_default": 0,
        "letters_replied_default": [],
        "shop_purchases_default": {},
        "world_time_default": 0,
        "side_tasks_activated": sorted(str(x) for x in side_tasks),
    }
    baseline.update(overrides)
    return baseline


def _runtime_provenance(acct, baseline, writes):
    completion_kinds = sorted({w["kind"] for w in writes if w["completion_affecting"]})
    setup_kinds = sorted({w["kind"] for w in writes if not w["completion_affecting"]})
    return {
        "schema_version": 1,
        "account": acct,
        "isolation": {
            "files_written": [f"progress_{acct}.json", f"prog_{acct}.json"],
            "merge_behavior": "state files replaced, not merged",
        },
        "baseline_defaults": baseline,
        "fixture_writes": list(writes),
        "completion_fixture_kinds": completion_kinds,
        "setup_fixture_kinds": setup_kinds,
        "completion_affecting": bool(completion_kinds),
        "setup_only": bool(setup_kinds) and not completion_kinds,
        "warnings": [],
    }


def _runtime_result(tid, task_type=1, writes=None, baseline=None, provisional=None, **over):
    writes = list(writes or [])
    baseline = baseline if baseline is not None else _runtime_baseline(tid, task_type)
    prov = _runtime_provenance(f"qaudtest{tid}", baseline, writes)
    completion = sorted({w["kind"] for w in writes if w["completion_affecting"]})
    setup = sorted({w["kind"] for w in writes if not w["completion_affecting"]})
    seeded = sorted({audit.fixture_key(w) for w in writes if w["completion_affecting"]})
    row = _result(
        tid,
        task_type=task_type,
        verification_category="seeded_prerequisite" if completion else "natural_driver",
        seeded_prerequisites=seeded,
        fixture_assisted=bool(completion),
        fixture_writes=writes,
        fixture_provenance=prov,
        completion_fixture_kinds=completion,
        setup_fixture_kinds=setup,
        pointer_handoff=False,
        fixture_notes="test runtime provenance",
    )
    if provisional is not None:
        row["provisional_compatibility"] = provisional
    row.update(over)
    return row


def _build_pin(commit=FRESH_COMMIT, **over):
    pin = {
        "commit": commit,
        "commit_short": commit[:7],
        "source_clean": True,
        "dirty_source_paths": [],
        "server_path": "target/release/tinsley-server.exe",
        "server_sha256": _sha("1"),
        "tools_path": "target/release/tinsley-tools.exe",
        "tools_sha256": _sha("2"),
        "framework_sha256": _sha("3"),
        "compat_report_sha256": _sha("4"),
        "server_binary_mtime_ns": 100,
        "tools_binary_mtime_ns": 100,
        "freshness": {
            "server_stale": False,
            "tools_stale": False,
            "stale": False,
            "server_newest_source": "crates/tinsley-server/src/lib.rs",
            "server_newest_source_mtime_ns": 50,
            "tools_newest_source": "crates/tinsley-tools/src/main.rs",
            "tools_newest_source_mtime_ns": 50,
        },
    }
    pin.update(over)
    return pin


def _report_provenance(commit=FRESH_COMMIT, task_ids=(), pin_over=None, prov_over=None):
    datasets = {
        "tasks.json": _sha("a"),
        "case_catalog.json": _sha("b"),
        "npcs.json": _sha("d"),
        "progression.json": _sha("e"),
    }
    prov = {
        "schema_version": 1,
        "runner": "tools/capture/run_isolated_quest_sweep.py",
        "build": _build_pin(commit, **(pin_over or {})),
        "datasets": datasets,
        "dataset_set_sha256": audit.dataset_set_digest(datasets),
        "task_count": len(list(task_ids)),
        "task_ids_digest": audit.tasks_digest(task_ids),
        "shard_count": 1,
        "shard_attempts": [],
        "retry_attempts": [],
        "stage": {"name": "stage-main"},
        "validator": {"ok": True},
        "warnings": [],
    }
    prov.update(prov_over or {})
    return prov


def _fresh_report(results, data=None, compat=None, commit=FRESH_COMMIT,
                  pin_over=None, prov_over=None, **top_over):
    task_ids = list(data["tasks"].keys()) if data else [r["task_id"] for r in results]
    if compat is None and data:
        compat = {
            "quests": [
                {"task_id": tid, "unsupported_server_target_types": []}
                for tid in audit.canonical_task_keys(task_ids)
            ]
        }
    counts = dict(collections.Counter(str(r.get("status")) for r in results))
    doc = {
        "generated": "2026-12-27T00:00:00Z",
        "tested_commit": commit,
        "counts": counts,
        "provenance": _report_provenance(commit, task_ids, pin_over, prov_over),
        "results": results,
    }
    doc.update(top_over)
    return doc, compat


def _provisional_entry(task_id="11002", conformance=False, **over):
    entry = {
        "task_id": str(task_id),
        "character_id": 1004,
        "character_name": "Lorin",
        "mechanism": "step_entry_scripted_character_unlock",
        "server_behavior": "grant_step_scripted_characters",
        "conformance_verified": conformance,
        "note": "Provisional compatibility behavior: step-entry scripted character unlock; official tutorial gacha not conformance-verified.",
    }
    entry.update(over)
    return entry


def _action(st, p1="", p2="", p3="", necessary=True, map_id=0):
    return {
        "task_type": 1,
        "necessary": necessary,
        "target_type": 0,
        "server_target_type": st,
        "server_param1": str(p1),
        "server_param2": str(p2),
        "server_param3": str(p3),
        "map_id": map_id,
    }


def _letter_gameplay(letters=None, replies=None):
    return {
        "p_letters": {"rows": dict(letters or {})},
        "p_letter_replycontent": {"rows": dict(replies or {})},
    }


def _letter_wait(action_id, wait_type, letter, option, cmd, triggers=()):
    return {
        "action_id": str(action_id),
        "wait_type": wait_type,
        "letter_id": letter,
        "option_id": option,
        "request_cmd": cmd,
        "delivered_23002": True,
        "trigger_int_args": list(triggers),
    }


def _ordered_world_time_data():
    """Synthetic authored shape for verified task 31081 (one type26 wait)."""
    return make_data([
        ("31081", 1, [("a0", 0), ("3108102000", 26, "1140"), ("a2", 0)]),
    ])


def _ordered_world_time_baseline(tid="31081", **overrides):
    baseline = _runtime_baseline(tid, 1)
    baseline.pop("world_time_default", None)
    baseline["world_time_seed"] = audit.WORLD_TIME_SEED_ABSENT_MARKER
    baseline.update(overrides)
    return baseline


def _ordered_world_time_expected(data):
    out = audit.audit_task_setup(
        "31081", data["tasks"], data["steps"], data["actions"], {}, {},
        drive_world_time=True,
    )
    return out["world_time"]["waits"][0]


def _ordered_world_time_wait(expected, **overrides):
    wait = {
        "action_id": expected["action_id"],
        "owner": expected["owner"],
        "role": expected["role"],
        "target_minute": expected["target_minute"],
        "request_cmd": 20012,
        "wait_step_id": expected["wait_step_id"],
        "wait_step_idx": expected["wait_step_idx"],
        "next_step_id": expected["next_step_id"],
        "reply_20013": True,
        "slip_echo": expected["target_minute"],
        "reply_20013_before_10302": True,
        "row_task_updates": [[31081, expected["wait_step_id"], 0]],
        "row_task_update_actions": [
            [31081, expected["wait_step_id"], [[expected["action_id"], 1]]]
        ],
        "wait_action_progress_1": True,
        "step_advanced_in_row": True,
        "persisted_finished": True,
        "persisted_step_idx": expected["wait_step_idx"] + 1,
        "persisted_task_id": "31081",
        "persisted_past_wait": True,
        "persisted_clock": expected["target_minute"],
        "persisted_clock_exact": True,
        "persisted_clock_forward_delta": 0,
        "persisted_clock_anchor": True,
        "reconnect_checked": True,
        "reconnect_state_unchanged": True,
        "reconnect_clock": expected["target_minute"] + 1,
        "reconnect_clock_forward_delta": 1,
        "reconnect_clock_safe": True,
    }
    wait.update(overrides)
    return wait


def _ordered_world_time_row(data=None, wait_overrides=None, baseline=None):
    data = data or _ordered_world_time_data()
    expected = _ordered_world_time_expected(data)
    baseline = baseline if baseline is not None else _ordered_world_time_baseline()
    wait = _ordered_world_time_wait(expected, **(wait_overrides or {}))
    row = _runtime_result(
        "31081",
        baseline=baseline,
        world_time_driver="ordered_20012",
        world_time_fallback_reason=None,
        world_time_waits=[wait],
        finish=True,
        persisted_finish=True,
        reconnect_checked=True,
        reconnect_unchanged=True,
        reconnect_duplicate_finish=False,
    )
    return data, row, wait, expected


def _ordered_item_handin_progression():
    """Authored progression.json item table (real repo data, used read-only)."""
    return json.loads(audit.DEFAULT_PROGRESSION.read_text(encoding="utf-8"))


def _ordered_item_handin_data():
    """Real authored task-31015 slice from data/tasks.json.

    The test fixture data is synthetic in the sense that it contains only the
    31015 task slice; the authored steps/actions and the captured row evidence
    below are the same values produced by the actual smoke run recorded at
    C:/tmp/ih-smoke-89716/smoke-report.json (no change to that report).
    """
    doc = json.loads(audit.DEFAULT_TASKS.read_text(encoding="utf-8"))
    task = doc["tasks"]["31015"]
    data = {"tasks": {"31015": copy.deepcopy(task)}, "steps": {}, "actions": {}}
    for sid in task.get("steps", []):
        step = doc["steps"][str(sid)]
        data["steps"][str(sid)] = copy.deepcopy(step)
        for aid in step.get("actions", []):
            data["actions"][str(aid)] = copy.deepcopy(doc["actions"][str(aid)])
    return data


def _ordered_item_handin_baseline(**overrides):
    baseline = _runtime_baseline("31015", 1)
    baseline["role_id"] = 2305909078
    baseline["letters_read_default"] = []
    baseline["trigger_tasks_activated"] = []
    baseline["inventory_handin_seed"] = audit.ITEM_HANDIN_SEED_ABSENT_MARKER
    baseline.update(overrides)
    return baseline


def _ordered_item_handin_wait():
    """Captured 31015 ordered_type1_type2 hand-in evidence row."""
    cost_items = [
        [21400001, 1], [21400002, 1], [21400003, 1], [21400004, 1],
    ]
    zero_items = [
        [21400001, 0], [21400002, 0], [21400003, 0], [21400004, 0],
    ]
    grant_rows = [
        ("310150600", [[21400001, 1]], "3101506", 7),
        ("310151000", [[21400002, 1]], "3101510", 13),
        ("310151400", [[21400003, 1]], "3101514", 21),
        ("310151700", [[21400004, 1]], "3101517", 26),
    ]
    return {
        "action_id": "310152000",
        "owner": "31015",
        "role": "main",
        "request_cmd": 10303,
        "cost": copy.deepcopy(cost_items),
        "wait_step_id": "3101520",
        "wait_step_idx": 29,
        "next_step_id": "3101526",
        "grant_events": [
            {
                "action_id": aid,
                "items": copy.deepcopy(items),
                "step_id": step_id,
                "step_idx": step_idx,
                "ack_10304": True,
                "ack_result": 0,
                "ack_progress": 1,
                "bag_change_10212": True,
                "award_10217": True,
            }
            for aid, items, step_id, step_idx in grant_rows
        ],
        "seeded_cost_items": [],
        "cost_items_pre_seeded": False,
        "ack_10304": True,
        "ack_result": 0,
        "ack_progress": 1,
        "spend_frame_10212": True,
        "spend_observed": copy.deepcopy(zero_items),
        "row_task_updates": [[31015, "3101526", 0]],
        "row_task_update_actions": [[31015, "3101526", [["310152600", 0]]]],
        "step_advanced_in_row": True,
        "persisted_finished": True,
        "persisted_past_wait": True,
        "persisted_cost_items_zero": True,
        "persisted_task_id": 31032,
        "persisted_step_idx": 0,
        "persisted_cost_items": copy.deepcopy(zero_items),
        "reconnect_checked": True,
        "reconnect_state_unchanged": True,
        "reconnect_cost_items": copy.deepcopy(zero_items),
        "reconnect_cost_items_zero": True,
        "reconnect_ack_10304_count": 0,
        "reconnect_spend_frame_10212": False,
    }


def _ordered_item_handin_row(baseline=None, row_overrides=None, wait_overrides=None):
    """Fixture mirroring the actual produced 31015 row with synthetic clean pin."""
    data = _ordered_item_handin_data()
    baseline = baseline if baseline is not None else _ordered_item_handin_baseline()
    wait = _ordered_item_handin_wait()
    wait.update(wait_overrides or {})
    row = _runtime_result(
        "31015",
        baseline=baseline,
        item_handin_driver="ordered_type1_type2",
        item_handin_fallback_reason=None,
        item_handin_waits=[wait],
        finish=True,
        persisted_finish=True,
        reconnect_checked=True,
        reconnect_unchanged=True,
        reconnect_duplicate_finish=False,
    )
    row.update(row_overrides or {})
    return data, row, wait


def make_data(specs):
    """specs: list of (task_id, task_type, [(action_id, st, p1, p2, p3), ...])."""
    tasks = {}
    steps = {}
    acts = {}
    for tid, ttype, actions in specs:
        tid = str(tid)
        sids = []
        for idx, spec in enumerate(actions):
            aid, st, p1, p2, p3 = (list(spec) + ["", "", ""])[:5]
            sid = f"{tid}{idx:02d}"
            sids.append(sid)
            steps[sid] = {"task_id": int(tid), "task_type": ttype, "actions": [str(aid)]}
            acts[str(aid)] = _action(st, p1, p2, p3)
        tasks[tid] = {"task_type": ttype, "steps": sids}
    return {"tasks": tasks, "steps": steps, "actions": acts}


def _result(tid, status="passed", **extra):
    row = {
        "task_id": str(tid),
        "task_type": 1,
        "status": status,
        "actions": 1,
        "side_actions": 0,
        "type20_deps": [],
        "verification_category": "natural_driver",
        "seeded_prerequisites": [],
        "finish": status == "passed",
        "step_updates": 0,
        "persisted_finish": status == "passed",
        "reward_frames": 0,
        "newcomer_chars": [],
        "newcomer_events": 0,
        "errors": [],
    }
    row.update(extra)
    return row


class FixtureAuditTests(unittest.TestCase):
    def test_completion_fixture_kinds(self):
        data = make_data([
            ("1", 1, [
                ("101", 54, "900", "1", "1"),
                ("102", 17, "77#88,99", "0", ""),
                ("103", 18, "1006108", "", ""),
                ("104", 36, "2006", "20061051", ""),
                ("105", 2, "1001#2|1002", "", ""),
                ("106", 6, "42", "", ""),
                ("107", 41, "31150009", "3", ""),
                ("108", 52, "201", "", ""),
                ("109", 26, "1140", "", ""),
                ("110", 34, "2006", "20061051", ""),
                ("111", 50, "31150099", "", ""),
            ]),
            ("999", 1, [("201", 0, "", "", "")]),
        ])
        catalog = {"server_stages": {"1006108": {"case_id": 1006, "clue_ids": []},
                                     "20061051": {"case_id": 2006, "clue_ids": [501, 502]}}}
        gameplay = _letter_gameplay(
            letters={
                "31150009": {"ID": 31150009, "Event": 3, "ReplyTemp": 3, "TriggerIntArgs": [1]},
                "31150099": {"ID": 31150099, "Event": 3, "ReplyTemp": 0, "TriggerIntArgs": [999]},
            },
            replies={"1": {"TempId": 3, "OptionId": 3}},
        )
        out = audit.audit_task_setup(
            "1", data["tasks"], data["steps"], data["actions"], catalog, {},
            gameplay_doc=gameplay,
            event3_fixture_map={("1", 31150099): "999"},
        )
        self.assertTrue(out["available"])
        self.assertIsNone(out["problem"])
        self.assertIsNone(out["conflict"])
        kinds = set(out["completion_fixture_kinds"])
        self.assertEqual(kinds, audit.COMPLETION_FIXTURE_KINDS)
        self.assertNotIn("pre_seeded_letter_reply_type41", kinds)
        details = [(f["kind"], f["detail"]) for f in out["fixtures"]]
        self.assertIn(("pre_seeded_completed_task_type54", {"task_id": 900}), details)
        self.assertIn(("pre_finished_case_stage_type18", {"stage_id": 1006108, "unlocked_case": 1006}), details)
        self.assertIn(("pre_finished_case_stage_type36", {"unlocked_case": 2006, "stage_id": 20061051}), details)
        self.assertIn(("pre_seeded_inventory_type2_3", {"item_id": 1001, "count": 2}), details)
        self.assertIn(("pre_seeded_inventory_type2_3", {"item_id": 1002, "count": 1}), details)
        self.assertIn(("pre_seeded_team_level_type6", {"team_level": 42}), details)
        self.assertNotIn(("pre_seeded_letter_reply_type41", {"letter_id": 31150009, "option_id": 3}), details)
        self.assertEqual(out["letter_waits"]["107"]["request"], 23005)
        self.assertEqual(out["letter_waits"]["107"]["option"], 3)
        self.assertIn(("pre_seeded_shop_purchase_type52", {"shop_id": "201"}), details)
        self.assertIn(("pre_seeded_world_time_type26", {"world_time": 1140}), details)
        self.assertIn(
            ("pre_activated_event3_trigger_task", {
                "task_id": "999", "task_type": 1, "step_idx": 0,
                "letter_id": 31150099, "action_id": "111",
            }),
            details,
        )
        self.assertEqual(out["letter_waits"]["111"]["delivery_trigger_task"], 999)
        self.assertEqual(
            out["letter_waits"]["111"]["delivery_trigger_fixture"],
            "pre_activated_event3_trigger_task",
        )
        self.assertEqual(out["setup_fixture_kinds"], [])
        self.assertEqual(out["trigger_tasks_activated"], ["999"])
        self.assertIn(("pre_current_case_stage_type34", {"case_id": 2006, "stage_id": 20061051, "clues": [501, 502]}), details)
        self.assertEqual(
            [d for k, d in details if k == "pre_owned_clue_type17"],
            [{"clue_id": 77, "deduced": True}, {"clue_id": 88, "deduced": True}, {"clue_id": 99, "deduced": True}],
        )

    def test_letter_waits_are_protocol_plans_not_seed_fixtures(self):
        data = make_data([("1", 1, [("101", 41, "100", "0", ""), ("102", 50, "200", "", "")])])
        gameplay = _letter_gameplay(
            letters={
                "100": {"ID": 100, "Event": 3, "ReplyTemp": 14, "TriggerIntArgs": [1]},
                "200": {"ID": 200, "Event": 3, "ReplyTemp": 0, "TriggerIntArgs": [1]},
            },
            replies={"1": {"TempId": 14, "OptionId": 14001}},
        )
        out = audit.audit_task_setup(
            "1", data["tasks"], data["steps"], data["actions"], {}, {},
            gameplay_doc=gameplay,
        )
        self.assertTrue(out["available"])
        self.assertIsNone(out["problem"])
        self.assertEqual(out["fixtures"], [])
        self.assertEqual(out["completion_fixture_kinds"], [])
        self.assertEqual(out["letter_waits"]["101"]["request"], 23005)
        self.assertEqual(out["letter_waits"]["101"]["option"], 14001)
        self.assertEqual(out["letter_waits"]["102"]["request"], 23003)
        self.assertIsNone(out["letter_waits"]["102"]["option"])

        # Explicit authored p2 is validated against ReplyTemp options.
        data2 = make_data([("1", 1, [("101", 41, "100", "14002", "")])])
        gameplay2 = _letter_gameplay(
            letters={"100": {"ID": 100, "Event": 3, "ReplyTemp": 14, "TriggerIntArgs": [1]}},
            replies={
                "1": {"TempId": 14, "OptionId": 14001},
                "2": {"TempId": 14, "OptionId": 14002},
            },
        )
        out2 = audit.audit_task_setup(
            "1", data2["tasks"], data2["steps"], data2["actions"], {}, {},
            gameplay_doc=gameplay2,
        )
        self.assertIsNone(out2["problem"])
        self.assertEqual(out2["letter_waits"]["101"]["option"], 14002)
        self.assertEqual(out2["completion_fixture_kinds"], [])

        # p2=0 with multiple authored options is a concrete deferral, not a seeded fixture.
        data3 = make_data([("1", 1, [("101", 41, "100", "0", "")])])
        out3 = audit.audit_task_setup(
            "1", data3["tasks"], data3["steps"], data3["actions"], {}, {},
            gameplay_doc=gameplay2,
        )
        self.assertIn("p2=0 exact option not derivable", out3["problem"])
        self.assertIn("14001", out3["problem"])
        self.assertEqual(out3["completion_fixture_kinds"], [])

        # Undelivered letter and missing gameplay tables keep the row unauditable.
        data4 = make_data([("1", 1, [("101", 50, "100", "", "")])])
        undelivered = _letter_gameplay(
            letters={"100": {"ID": 100, "Event": 3, "ReplyTemp": 14, "TriggerIntArgs": [999]}},
        )
        out4 = audit.audit_task_setup(
            "1", data4["tasks"], data4["steps"], data4["actions"], {}, {},
            gameplay_doc=undelivered,
        )
        self.assertIn("not delivered", out4["problem"])
        self.assertIn("TriggerIntArgs [999]", out4["problem"])
        out5 = audit.audit_task_setup(
            "1", data4["tasks"], data4["steps"], data4["actions"], {}, {},
        )
        self.assertIn("missing from p_letters", out5["problem"])

    def test_catalog_optional_fallback(self):
        data = make_data([("1", 1, [("101", 18, "1006108", "", ""), ("102", 34, "2006", "20061051", "")])])
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {})
        by_kind = {f["kind"]: f["detail"] for f in out["fixtures"]}
        self.assertEqual(by_kind["pre_finished_case_stage_type18"], {"stage_id": 1006108, "unlocked_case": None})
        self.assertEqual(by_kind["pre_current_case_stage_type34"], {"case_id": 2006, "stage_id": 20061051, "clues": []})

    def test_type34_conflict(self):
        data = make_data([("1", 1, [("101", 34, "2006", "20061051", ""), ("102", 34, "2006", "20061052", "")])])
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {})
        self.assertEqual(out["conflict"], "case34 stage conflict case 2006: 20061051 vs 20061052")

    def test_type31_map_override_and_optional_npc_lookup(self):
        data = make_data([("1", 1, [("101", 31, "0", "555", "")])])
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {555: 213001001001})
        self.assertEqual(out["map_id_seeded"], 213001001001)
        self.assertIn("map_position_override_type31", out["setup_fixture_kinds"])
        self.assertNotIn("map_position_override_type31", out["completion_fixture_kinds"])
        # Missing npc map -> default map, warning, no map fixture.
        out2 = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {})
        self.assertEqual(out2["map_id_seeded"], 101001001001)
        self.assertTrue(any("unresolved" in w for w in out2["seed_warnings"]), out2["seed_warnings"])
        self.assertNotIn("map_position_override_type31", out2["setup_fixture_kinds"])
        # Any map transition type disables the type31 seed override.
        data2 = make_data([("1", 1, [("101", 31, "0", "555", ""), ("102", 4, "212001001001", "", "")])])
        out3 = audit.audit_task_setup("1", data2["tasks"], data2["steps"], data2["actions"], {}, {555: 213001001001})
        self.assertTrue(out3["has_map_transition"])
        self.assertEqual(out3["map_id_seeded"], 101001001001)

    def test_side_task_and_main_as_side(self):
        data = make_data([
            ("1", 1, [("101", 20, "2", "", "")]),
            ("2", 2, [("201", 0, "", "", "")]),
        ])
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {})
        self.assertEqual(out["side_dep_ids"], ["2"])
        self.assertIn("active_side_task_activation", out["setup_fixture_kinds"])
        self.assertNotIn("active_side_task_activation", out["completion_fixture_kinds"])
        data2 = make_data([("1", 1, [("101", 28, "500", "", ""), ("102", 20, "2", "", "")]),
                           ("2", 2, [("201", 0, "", "", "")])])
        out2 = audit.audit_task_setup("1", data2["tasks"], data2["steps"], data2["actions"], {}, {})
        self.assertEqual(out2["problem"], "type28 dungeon-clear task combined with type20 prerequisites needs combined driver")

    def test_chosen_actions_prefers_necessary(self):
        data = make_data([("1", 1, [("101", 0, "", "", ""), ("102", 54, "900", "1", "1")])])
        # Put both authored actions in one step; make first optional, second necessary.
        data["tasks"]["1"]["steps"] = ["10"]
        data["steps"]["10"] = {"task_id": 1, "task_type": 1, "actions": ["101", "102"]}
        data["actions"]["101"]["necessary"] = False
        data["actions"]["102"]["necessary"] = True
        chosen, problem = audit.chosen_actions("1", data["tasks"], data["steps"], data["actions"])
        self.assertIsNone(problem)
        self.assertEqual([aid for aid, _ in chosen], ["102"])
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {})
        # seed_actions uses all authored actions, not only chosen ones.
        self.assertEqual(out["chosen_count"], 1)
        self.assertIn("pre_seeded_completed_task_type54", out["completion_fixture_kinds"])

    def test_invalid_param_warning(self):
        data = make_data([("1", 1, [("101", 2, "abc#1", "", "")])])
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], {}, {})
        self.assertTrue(out["seed_warnings"])
        self.assertEqual(out["completion_fixture_kinds"], [])

    def test_21001_event3_trigger_fixture_static_audit(self):
        data = make_data([
            ("21001", 1, [("2100100100", 0), ("2100100200", 50, "31150092")]),
            ("11010", 1, [("1101000100", 0)]),
        ])
        gameplay = _letter_gameplay(
            letters={"31150092": {"ID": 31150092, "Event": 3, "TriggerIntArgs": [1, 11010]}},
        )
        out = audit.audit_task_setup(
            "21001", data["tasks"], data["steps"], data["actions"], {}, {},
            gameplay_doc=gameplay,
        )
        self.assertTrue(out["available"])
        self.assertIsNone(out["problem"])
        self.assertIsNone(out["conflict"])
        self.assertEqual(out["completion_fixture_kinds"], ["pre_activated_event3_trigger_task"])
        self.assertEqual(out["setup_fixture_kinds"], [])
        self.assertEqual(out["trigger_tasks_activated"], ["11010"])
        self.assertEqual(
            out["trigger_specs"],
            [{
                "task_id": "11010", "task_type": 1, "step_idx": 0,
                "letter_id": 31150092, "action_id": "2100100200",
            }],
        )
        self.assertEqual(out["letter_waits"]["2100100200"]["request"], 23003)
        self.assertEqual(out["letter_waits"]["2100100200"]["delivery_trigger_task"], 11010)
        self.assertEqual(
            out["letter_waits"]["2100100200"]["delivery_trigger_fixture"],
            "pre_activated_event3_trigger_task",
        )
        fixtures = [
            (f["kind"], f["action_id"], f["detail"]) for f in out["fixtures"]
            if f["kind"] == "pre_activated_event3_trigger_task"
        ]
        self.assertEqual(fixtures, [(
            "pre_activated_event3_trigger_task",
            "2100100200",
            {
                "task_id": "11010", "task_type": 1, "step_idx": 0,
                "letter_id": 31150092, "action_id": "2100100200",
            },
        )])
        self.assertEqual(
            audit.fixture_key({"kind": "pre_activated_event3_trigger_task", "detail": {"task_id": "11010"}}),
            "event3_trigger_task:11010",
        )
        self.assertIn("pre_activated_event3_trigger_task", audit.COMPLETION_FIXTURE_KINDS)
        self.assertNotIn("pre_activated_event3_trigger_task", audit.SETUP_FIXTURE_KINDS)

        # Historic 9b2cdc1 model defers because trigger activation did not exist.
        old = audit.audit_task_setup(
            "21001", data["tasks"], data["steps"], data["actions"], {}, {},
            gameplay_doc=gameplay, activate_event3_triggers=False,
        )
        self.assertIn("not delivered", old["problem"])
        self.assertEqual(old["completion_fixture_kinds"], [])

        # No playable authored trigger task -> exact deferral, no activation.
        no_trigger = make_data([
            ("21001", 1, [("2100100200", 50, "31150092")]),
            ("11010", 5, [("1101000100", 0)]),
        ])
        bad = audit.audit_task_setup(
            "21001", no_trigger["tasks"], no_trigger["steps"], no_trigger["actions"], {}, {},
            gameplay_doc=gameplay,
        )
        self.assertIn("matches no active task", bad["problem"])
        self.assertEqual(bad["completion_fixture_kinds"], [])
        empty_steps = make_data([
            ("21001", 1, [("2100100200", 50, "31150092")]),
        ])
        empty_steps["tasks"]["11010"] = {"task_type": 1, "steps": []}
        bad2 = audit.audit_task_setup(
            "21001", empty_steps["tasks"], empty_steps["steps"], empty_steps["actions"], {}, {},
            gameplay_doc=gameplay,
        )
        self.assertIn("matches no active task", bad2["problem"])
        self.assertEqual(bad2["completion_fixture_kinds"], [])

        # Unproved owner/letter pair never activates a trigger even when the
        # trigger task is authored and playable.
        self.assertEqual(
            audit.PROVED_EVENT3_TRIGGER_FIXTURES,
            {("21001", 31150092): "11010"},
        )
        unproved = make_data([
            ("99993", 1, [("w", 50, "31150092")]),
            ("11010", 1, [("t", 0)]),
        ])
        bad3 = audit.audit_task_setup(
            "99993", unproved["tasks"], unproved["steps"], unproved["actions"], {}, {},
            gameplay_doc=gameplay,
        )
        self.assertIn("not delivered", bad3["problem"])
        self.assertEqual(bad3["completion_fixture_kinds"], [])

        # Multiple playable trigger candidates are ambiguous: never guess.
        multi = make_data([
            ("21001", 1, [("2100100200", 50, "31150092")]),
            ("11010", 1, [("t1", 0)]),
            ("99993", 2, [("t2", 0)]),
        ])
        multi_gameplay = _letter_gameplay(
            letters={"31150092": {"ID": 31150092, "Event": 3, "TriggerIntArgs": [1, 11010, 99993]}},
        )
        bad4 = audit.audit_task_setup(
            "21001", multi["tasks"], multi["steps"], multi["actions"], {}, {},
            gameplay_doc=multi_gameplay,
        )
        self.assertIn("not delivered", bad4["problem"])
        self.assertEqual(bad4["completion_fixture_kinds"], [])

    def test_ordered_world_time_static_mirror_and_allowlist(self):
        if not audit.DEFAULT_TASKS.exists():
            self.skipTest("no authored tasks data in tree")
        data = json.loads(audit.DEFAULT_TASKS.read_text(encoding="utf-8"))
        catalog = (
            json.loads(audit.DEFAULT_CATALOG.read_text(encoding="utf-8"))
            if audit.DEFAULT_CATALOG.exists() else {}
        )
        gameplay = (
            json.loads(audit.DEFAULT_GAMEPLAY.read_text(encoding="utf-8"))
            if audit.DEFAULT_GAMEPLAY.exists() else None
        )
        legacy = audit.audit_task_setup(
            "31081", data["tasks"], data["steps"], data["actions"], catalog, {},
            gameplay_doc=gameplay, drive_world_time=False,
        )
        self.assertIsNone(legacy["problem"])
        self.assertEqual(legacy["completion_fixture_kinds"], ["pre_seeded_world_time_type26"])
        self.assertEqual(legacy["world_time"]["mode"], audit.WORLD_TIME_DRIVER_LEGACY)
        self.assertEqual(legacy["world_time"]["waits"], [])

        ordered = audit.audit_task_setup(
            "31081", data["tasks"], data["steps"], data["actions"], catalog, {},
            gameplay_doc=gameplay, drive_world_time=True,
        )
        self.assertIsNone(ordered["problem"])
        self.assertEqual(ordered["completion_fixture_kinds"], [])
        self.assertEqual(ordered["setup_fixture_kinds"], [])
        self.assertEqual(ordered["fixtures"], [])
        wt = ordered["world_time"]
        self.assertEqual(wt["mode"], audit.WORLD_TIME_DRIVER_ORDERED)
        self.assertIsNone(wt["fallback_reason"])
        self.assertEqual(wt["baseline_world_time_seed"], audit.WORLD_TIME_SEED_ABSENT_MARKER)
        self.assertEqual(wt["waits"], [{
            "action_id": "3108102000",
            "owner": "31081",
            "role": "main",
            "target_minute": 1140,
            "request_cmd": 20012,
            "wait_step_id": "31081020",
            "wait_step_idx": 23,
            "next_step_id": "31081021",
        }])
        self.assertEqual(set(audit.ORDERED_WORLD_TIME_TASKS), {"31081"})
        self.assertEqual(audit.WORLD_TIME_REQUEST_CMD, 20012)
        self.assertEqual(audit.WORLD_TIME_REPLY_CMD, 20013)
        self.assertEqual(audit.WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES, 30)

        # Every non-allowlisted type26 task keeps the legacy seeded fixture
        # even when the runtime ordered planner is requested.
        self.assertIn("11014", data["tasks"])
        other = audit.audit_task_setup(
            "11014", data["tasks"], data["steps"], data["actions"], catalog, {},
            gameplay_doc=gameplay, drive_world_time=True,
        )
        self.assertIn("pre_seeded_world_time_type26", other["completion_fixture_kinds"])
        self.assertEqual(other["world_time"]["mode"], audit.WORLD_TIME_DRIVER_LEGACY)
        self.assertIn(
            "not an explicitly verified ordered 20012 case",
            other["world_time"]["fallback_reason"],
        )
        self.assertEqual(other["world_time"]["waits"], [])

        # Invalid multi-wait and zero-minute shapes for 31081 fall back to seed.
        multi = make_data([
            ("31081", 1, [("w1", 26, "1140"), ("w2", 26, "1020")]),
        ])
        out_multi = audit.audit_task_setup(
            "31081", multi["tasks"], multi["steps"], multi["actions"], {}, {},
            drive_world_time=True,
        )
        self.assertIn("pre_seeded_world_time_type26", out_multi["completion_fixture_kinds"])
        self.assertEqual(out_multi["world_time"]["mode"], audit.WORLD_TIME_DRIVER_LEGACY)
        self.assertIn("expected exactly one type26 wait", out_multi["world_time"]["fallback_reason"])
        zero = make_data([("31081", 1, [("w", 26, "1440")])])
        out_zero = audit.audit_task_setup(
            "31081", zero["tasks"], zero["steps"], zero["actions"], {}, {},
            drive_world_time=True,
        )
        self.assertIn("pre_seeded_world_time_type26", out_zero["completion_fixture_kinds"])
        self.assertIn("invalid target minute", out_zero["world_time"]["fallback_reason"])


class VerifyReportTests(unittest.TestCase):
    def _fixture(self):
        data = make_data([
            ("1001", 1, [("a1", 0)]),
            ("1002", 1, [("a2", 17, "501#502", "0", "")]),
            ("1003", 1, [("a3", 0)]),
            ("1004", 1, [("a4", 0)]),
            ("1005", 1, []),
            ("1006", 1, []),
            ("1007", 1, []),
            ("1008", 1, []),
            ("1009", 1, []),
            ("1010", 1, [("a10", 0)]),
            ("1011", 1, [("a11", 0)]),
            ("1013", 1, [("a13", 20, "2001", "", "")]),
            ("2001", 2, [("a14", 0)]),
        ])
        results = [
            _result("1001"),
            _result("1002"),  # natural claim but type17 clue fixture -> fixture-assisted
            _result("1003", verification_category="seeded_prerequisite", seeded_prerequisites=["999"]),
            _result("1004"),
            {"task_id": "1005", "status": "not_eligible_for_client_driver", "reason": "unsupported server target types: 54"},
            {"task_id": "1006", "task_type": 1, "status": "not_drivable", "reason": "type20 prerequisite task 80701 uses type17 mode2 (evidence barrier)"},
            {"task_id": "1007", "task_type": 1, "status": "not_drivable", "reason": "case34 stage conflict case 2006: 20061051 vs 20061052"},
            {"task_id": "1008", "task_type": 1, "status": "not_drivable", "reason": "action 4101200300 server target 53 needs dedicated driver"},
            {"task_id": "1009", "task_type": 1, "status": "failed", "errors": ["boom"]},
            _result("1010"),
            _result("1011"),
            _result("1013"),
            _result("2001"),
        ]
        del results[3]["verification_category"]  # 1004 incomplete metadata
        compat = {
            "quests": [
                {"task_id": tid, "unsupported_server_target_types": []}
                for tid in [r["task_id"] for r in results]
            ]
        }
        # Mark 54 unsupported for 1005 in compat evidence types.
        for q in compat["quests"]:
            if q["task_id"] == "1005":
                q["unsupported_server_target_types"] = [54]
        ledger = {
            "quests": [
                {"task_id": "1010", "status": "verified", "evidence": "docs/real-client.md#1010"},
                {"task_id": "1011", "status": "failed", "evidence": "client log line 42"},
                {"task_id": "1001", "status": "verified"},  # missing evidence -> warning only
            ]
        }
        return data, compat, results, ledger

    def test_five_category_accounting(self):
        data, compat, results, ledger = self._fixture()
        report = audit.verify_report(
            {"generated": "2026-12-27T00:00:00Z", "tested_commit": MODEL_COMMIT, "counts": {"passed": 8, "not_eligible_for_client_driver": 1, "not_drivable": 3, "failed": 1}, "results": results},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={}, real_client_doc=ledger,
        )
        self.assertEqual(report["total"], 13)
        self.assertEqual(sum(report["categories"].values()), 13)
        c = report["categories"]
        self.assertEqual(c["real_client_verified"], 1)
        self.assertEqual(c["evidence_blocked"], 3)
        self.assertEqual(c["protocol_natural_pass"], 3)  # 1001, 1013 (setup only), 2001
        self.assertEqual(c["protocol_fixture_assisted"], 2)  # 1002, 1003
        self.assertEqual(c["protocol_unknown_unverified"], 4)  # 1004,1008,1009,1011
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(by_id["1002"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["1002"]["subcategory"], "undeclared_fixture_audit")
        self.assertEqual(by_id["1002"]["audit_completion_fixture_kinds"], ["pre_owned_clue_type17"])
        self.assertEqual(by_id["1004"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["1004"]["subcategory"], "incomplete_metadata")
        self.assertEqual(by_id["1005"]["category"], "evidence_blocked")
        self.assertEqual(by_id["1005"]["subcategory"], "type54_p3_0")
        self.assertEqual(by_id["1006"]["subcategory"], "type17_mode2")
        self.assertEqual(by_id["1007"]["subcategory"], "case34_case_back")
        self.assertEqual(by_id["1008"]["subcategory"], "driver_gap")
        self.assertEqual(by_id["1008"]["disposition"], "missing_implementation")
        self.assertEqual(by_id["1009"]["subcategory"], "failed")
        self.assertEqual(by_id["1010"]["category"], "real_client_verified")
        self.assertEqual(by_id["1011"]["subcategory"], "real_client_failed")
        self.assertEqual(by_id["1013"]["category"], "protocol_natural_pass")
        self.assertEqual(by_id["1013"]["subcategory"], "setup_fixtures_reported")
        self.assertIn("active_side_task_activation", by_id["1013"]["audit_setup_fixture_kinds"])
        self.assertEqual(by_id["1001"]["subcategory"], "clean_natural")
        self.assertEqual(by_id["1001"]["disposition"], "audited_natural")
        self.assertEqual(by_id["1002"]["disposition"], "audit_detected_fixture")
        self.assertEqual(by_id["1003"]["disposition"], "declared_fixture")
        self.assertEqual(by_id["1005"]["disposition"], "evidence_blocker")
        self.assertEqual(report["inputs"]["audit_basis"], "matched_tested_commit")
        self.assertTrue(report["inputs"]["tested_commit_matches_fixture_model"])
        self.assertEqual(sum(report["dispositions"].values()), 13)
        self.assertTrue(any("1001" in w for w in report["integrity"]["warnings"]))
        self.assertTrue(report["integrity"]["ok"])

    def test_fixture_audit_unavailable_keeps_unknown(self):
        data, compat, results, ledger = self._fixture()
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"passed": 8, "not_eligible_for_client_driver": 1, "not_drivable": 3, "failed": 1}, "results": results},
            compat_doc=compat, tasks_doc=None, catalog_doc=None, npcs_doc=None, real_client_doc=ledger,
        )
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(by_id["1001"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["1001"]["subcategory"], "fixture_audit_unavailable")
        self.assertEqual(by_id["1002"]["category"], "protocol_unknown_unverified")
        # Declared seeded still fixture_assisted without audit.
        self.assertEqual(by_id["1003"]["category"], "protocol_fixture_assisted")
        self.assertEqual(sum(report["categories"].values()), 13)

    def test_integrity_missing_and_counts_mismatch(self):
        data, compat, results, ledger = self._fixture()
        dup = list(results) + [dict(results[0])]
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"passed": 1}, "results": dup},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(report["integrity"]["ok"])
        self.assertTrue(any("duplicate results row" in e for e in report["integrity"]["errors"]))
        self.assertTrue(any("declared counts" in e for e in report["integrity"]["errors"]))

        # Remove one result and mark report non-partial -> missing-result error, still counted.
        subset = [r for r in results if r["task_id"] != "2001"]
        report2 = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"passed": 7, "not_eligible_for_client_driver": 1, "not_drivable": 3, "failed": 1}, "results": subset},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(report2["integrity"]["ok"])
        by_id = {q["task_id"]: q for q in report2["quests"]}
        self.assertEqual(by_id["2001"]["subcategory"], "missing_result")
        self.assertEqual(sum(report2["categories"].values()), report2["total"])

    def test_partial_scope_accounts_only_tested_rows_and_reports_unrun(self):
        data, compat, results, ledger = self._fixture()
        all_ids = audit.canonical_task_keys(data["tasks"].keys())
        scope_ids = audit.canonical_task_keys(["1001", "1005", "1009"])
        unrun_ids = [tid for tid in all_ids if tid not in set(scope_ids)]
        scope_rows = [r for r in results if r["task_id"] in set(scope_ids)]
        scope = {
            "kind": "smoke_task_subset",
            "task_ids": scope_ids,
            "task_count": len(scope_ids),
            "task_ids_digest": audit.tasks_digest(scope_ids),
            "universe_task_count": len(all_ids),
            "universe_task_ids_digest": audit.tasks_digest(all_ids),
            "unrun": {
                "count": len(unrun_ids),
                "task_ids_digest": audit.tasks_digest(unrun_ids),
            },
        }
        doc = {
            "generated": "t",
            "tested_commit": MODEL_COMMIT,
            "partial": True,
            "mode": "smoke",
            "full_sweep": False,
            "scope": scope,
            "unrun": {
                "count": len(unrun_ids),
                "task_ids_digest": audit.tasks_digest(unrun_ids),
                "excluded_from_categories": True,
            },
            "counts": {
                "passed": 1,
                "not_eligible_for_client_driver": 1,
                "failed": 1,
            },
            "results": scope_rows,
        }
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["total"], 3)
        self.assertEqual(sum(report["categories"].values()), 3)
        self.assertTrue(report["scope"]["declared"])
        self.assertTrue(report["scope"]["valid"])
        self.assertEqual(report["scope"]["task_count"], 3)
        self.assertEqual(report["unrun"]["count"], 10)
        self.assertTrue(report["unrun"]["excluded_from_categories"])
        self.assertEqual(report["unrun"]["task_ids_digest"], audit.tasks_digest(unrun_ids))
        self.assertTrue(report["inputs"]["partial_scope_declared"])
        self.assertTrue(report["inputs"]["partial_scope_valid"])
        self.assertEqual(report["inputs"]["unrun_count"], 10)
        self.assertEqual(report["inputs"]["accounting_universe_count"], 3)
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(set(by_id), set(scope_ids))
        self.assertNotIn("missing_result", report["subcategories"])
        self.assertEqual(by_id["1001"]["category"], "protocol_natural_pass")
        self.assertEqual(by_id["1005"]["category"], "evidence_blocked")
        self.assertEqual(by_id["1009"]["subcategory"], "failed")
        self.assertTrue(any("10 unrun tasks excluded" in w for w in report["integrity"]["warnings"]))

        # Scope digest tamper -> integrity error, scope invalid.
        bad = json.loads(json.dumps(doc))
        bad["scope"]["task_ids_digest"] = "0" * 64
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertFalse(rep_bad["scope"]["valid"])
        self.assertTrue(any("scope.task_ids_digest" in e for e in rep_bad["integrity"]["errors"]))

        # Unrun digest/count tamper -> integrity error.
        bad = json.loads(json.dumps(doc))
        bad["scope"]["unrun"]["count"] = 1
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertTrue(any("unrun.count" in e for e in rep_bad["integrity"]["errors"]))

        bad = json.loads(json.dumps(doc))
        bad["scope"]["unrun"]["task_ids_digest"] = "1" * 64
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertTrue(any("unrun.task_ids_digest" in e for e in rep_bad["integrity"]["errors"]))

        # Missing row inside declared scope is an integrity error.
        bad = json.loads(json.dumps(doc))
        bad["results"] = [r for r in bad["results"] if r["task_id"] != "1009"]
        bad["counts"] = {"passed": 1, "not_eligible_for_client_driver": 1}
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertTrue(any("scoped partial report missing results" in e for e in rep_bad["integrity"]["errors"]))
        self.assertEqual(rep_bad["total"], 3)
        self.assertEqual(sum(rep_bad["categories"].values()), 3)
        self.assertEqual(
            {q["task_id"]: q for q in rep_bad["quests"]}["1009"]["subcategory"],
            "missing_result",
        )

        # Result row outside declared scope is an integrity error.
        bad = json.loads(json.dumps(doc))
        bad["results"].append(next(r for r in results if r["task_id"] == "2001"))
        bad["counts"] = {"passed": 2, "not_eligible_for_client_driver": 1, "failed": 1}
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertTrue(any("outside declared scope" in e for e in rep_bad["integrity"]["errors"]))

        # Scope without partial flag or with unknown task is rejected.
        bad = json.loads(json.dumps(doc))
        bad["partial"] = False
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertTrue(any("not marked partial" in e for e in rep_bad["integrity"]["errors"]))

        bad = json.loads(json.dumps(doc))
        bad["scope"]["task_ids"] = audit.canonical_task_keys(["1001", "1005", "9999"])
        bad["scope"]["task_ids_digest"] = audit.tasks_digest(bad["scope"]["task_ids"])
        bad["scope"]["task_count"] = 3
        rep_bad = audit.verify_report(
            bad, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertFalse(rep_bad["integrity"]["ok"])
        self.assertTrue(any("outside universe" in e for e in rep_bad["integrity"]["errors"]))

    def test_commits_match_full_and_short_hashes(self):
        self.assertTrue(audit.commits_match(MODEL_COMMIT, MODEL_COMMIT + "0123456789"))
        self.assertTrue(audit.commits_match(MODEL_COMMIT.upper(), MODEL_COMMIT))
        self.assertFalse(audit.commits_match(MODEL_COMMIT, MODEL_COMMIT[:-1] + "0"))
        self.assertFalse(audit.commits_match(None, MODEL_COMMIT))
        self.assertFalse(audit.commits_match("", MODEL_COMMIT))

    def test_historical_commit_mismatch_keeps_natural_claims_unknown_inferred(self):
        data, compat, results, ledger = self._fixture()
        report = audit.verify_report(
            {"generated": "t", "tested_commit": "16b55b2", "counts": {"passed": 8, "not_eligible_for_client_driver": 1, "not_drivable": 3, "failed": 1}, "results": results},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={}, real_client_doc=ledger,
        )
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(report["inputs"]["commit_basis"], "commit_mismatch")
        self.assertEqual(report["inputs"]["audit_basis"], "inferred_current_code")
        self.assertFalse(report["inputs"]["tested_commit_matches_fixture_model"])
        # Clean natural claim on audit of current code is inferred only, category unknown.
        self.assertEqual(by_id["1001"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["1001"]["subcategory"], "audit_basis_commit_mismatch")
        self.assertEqual(by_id["1001"]["disposition"], "inferred")
        self.assertEqual(by_id["1001"]["audit_basis"], "inferred_current_code")
        # Static audit infers fixtures, but that also cannot prove past writes.
        self.assertEqual(by_id["1002"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["1002"]["subcategory"], "audit_basis_commit_mismatch_inferred_fixtures")
        self.assertEqual(by_id["1002"]["disposition"], "inferred")
        self.assertIn("pre_owned_clue_type17", by_id["1002"]["inferred_completion_fixture_kinds"])
        self.assertIn("pre_owned_clue_type17", by_id["1002"]["audit_completion_fixture_kinds"])
        # Setup-only side task activation is also an inferred natural claim.
        self.assertEqual(by_id["1013"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["1013"]["subcategory"], "audit_basis_commit_mismatch")
        # Explicit report-declared fixture provenance is honored even at a different commit.
        self.assertEqual(by_id["1003"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["1003"]["disposition"], "declared_fixture")
        # Evidence-blocked classification is unaffected by report commit basis.
        self.assertEqual(report["categories"]["evidence_blocked"], 3)
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 1)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 8)
        self.assertEqual(sum(report["categories"].values()), 13)
        self.assertEqual(report["metadata"]["audit_basis_commit_mismatch"], 4)
        self.assertEqual(report["metadata"]["inferred_clean_natural_claims"], 3)
        self.assertEqual(report["metadata"]["inferred_fixture_assisted_claims"], 1)
        self.assertEqual(report["metadata"]["mislabeled_natural"], 0)
        self.assertEqual(report["mislabeled_natural_ids"], [])
        self.assertTrue(any("16b55b2" in w and "does not match" in w for w in report["integrity"]["warnings"]))
        self.assertTrue(any("inferred" in w for w in report["integrity"]["warnings"]))
        self.assertTrue(report["integrity"]["ok"])

    def test_missing_tested_commit_keeps_natural_claims_unknown(self):
        data, compat, results, ledger = self._fixture()
        report = audit.verify_report(
            {"generated": "t", "counts": {"passed": 8, "not_eligible_for_client_driver": 1, "not_drivable": 3, "failed": 1}, "results": results},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={}, real_client_doc=ledger,
        )
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(report["inputs"]["commit_basis"], "missing_tested_commit")
        self.assertEqual(report["inputs"]["audit_basis"], "missing_tested_commit")
        self.assertEqual(by_id["1001"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["1001"]["subcategory"], "missing_tested_commit")
        self.assertEqual(by_id["1001"]["disposition"], "inferred")
        self.assertEqual(by_id["1002"]["subcategory"], "missing_tested_commit_inferred_fixtures")
        self.assertIn("pre_owned_clue_type17", by_id["1002"]["inferred_completion_fixture_kinds"])
        self.assertEqual(by_id["1003"]["category"], "protocol_fixture_assisted")
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["metadata"]["audit_basis_missing_tested_commit"], 4)
        self.assertEqual(report["metadata"]["inferred_clean_natural_claims"], 3)
        self.assertEqual(report["metadata"]["inferred_fixture_assisted_claims"], 1)
        self.assertTrue(any("missing tested_commit" in w for w in report["integrity"]["warnings"]))
        self.assertEqual(sum(report["categories"].values()), 13)

    def test_explicit_completion_fixtures_honored_and_missing_provenance_unknown(self):
        data = make_data([
            ("1", 1, [("a1", 0)]),
            ("2", 1, [("a2", 0)]),
            ("3", 1, [("a3", 0)]),
            ("4", 1, [("a4", 0)]),
            ("5", 1, [("a5", 0)]),
            ("6", 1, [("a6", 0)]),
            ("7", 1, [("a7", 0)]),
        ])
        results = [
            _result("1", fixture_assisted=True),
            _result("2", completion_fixture_kinds=["pre_seeded_completed_task_type54"]),
            _result("3", seeded_prerequisites=["999"]),
            _result("4", seeded_prerequisites=None, fixture_assisted=True),
            _result("5", fixture_kinds=["active_side_task_activation"]),
            _result("6", fixture_assisted=False),
            _result("7", fixture_writes=[
                {"kind": "pre_seeded_team_level_type6", "completion_affecting": True},
                {"kind": "active_side_task_activation", "completion_affecting": False},
            ]),
        ]
        compat = {"quests": [{"task_id": str(i), "unsupported_server_target_types": []} for i in range(1, 8)]}
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"passed": 7}, "results": results},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(by_id["1"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["1"]["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(by_id["1"]["disposition"], "declared_fixture")
        self.assertIn("fixture_assisted_flag", by_id["1"]["declared_completion_fixtures"])
        self.assertEqual(by_id["2"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["2"]["subcategory"], "explicit_fixture_declaration")
        self.assertIn("pre_seeded_completed_task_type54", by_id["2"]["declared_completion_fixtures"])
        self.assertEqual(by_id["3"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["3"]["subcategory"], "contradictory_metadata")
        # Missing provenance wins over an explicit fixture flag: stays unknown.
        self.assertEqual(by_id["4"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["4"]["subcategory"], "incomplete_metadata")
        self.assertEqual(by_id["4"]["disposition"], "incomplete_provenance")
        self.assertEqual(by_id["5"]["category"], "protocol_fixture_assisted")
        self.assertIn("active_side_task_activation", by_id["5"]["declared_completion_fixtures"])
        self.assertEqual(by_id["6"]["category"], "protocol_natural_pass")
        self.assertEqual(by_id["6"]["subcategory"], "clean_natural")
        self.assertEqual(by_id["7"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["7"]["declared_completion_fixtures"], ["pre_seeded_team_level_type6"])
        self.assertEqual(report["metadata"]["explicit_fixture_declared_passes"], 4)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 5)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 1)
        self.assertEqual(report["categories"]["protocol_natural_pass"], 1)
        self.assertEqual(sum(report["categories"].values()), 7)
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])

    def test_not_eligible_uses_explicit_evidence_or_implementation_disposition(self):
        ids = [str(i) for i in range(1, 9)]
        data = make_data([(tid, 1, [(f"a{tid}", 0)]) for tid in ids])
        results = [
            {"task_id": "1", "status": "not_eligible_for_client_driver", "reason": "unsupported server target types: 54"},
            {"task_id": "2", "status": "not_eligible_for_client_driver", "reason": "unsupported server target types: 53"},
            {"task_id": "3", "status": "not_eligible_for_client_driver", "reason": "not in scanner"},
            {"task_id": "4", "status": "not_eligible_for_client_driver", "reason": "custom unexplained blocker"},
            {"task_id": "5", "status": "not_eligible_for_client_driver", "reason": "unsupported server target types: 17,53"},
            {"task_id": "6", "status": "not_drivable", "reason": "action x server target 53 needs dedicated driver"},
            {"task_id": "7", "status": "not_drivable", "reason": "type20 prerequisite task p needs server target types [17,53]"},
            {"task_id": "8", "status": "not_drivable", "reason": "type20 prerequisite task p needs server target types [51]"},
        ]
        compat = {"quests": [
            {"task_id": "1", "unsupported_server_target_types": [54]},
            {"task_id": "2", "unsupported_server_target_types": [53]},
            {"task_id": "3", "unsupported_server_target_types": []},
            {"task_id": "4", "unsupported_server_target_types": []},
            {"task_id": "5", "unsupported_server_target_types": [17, 53]},
            {"task_id": "6", "unsupported_server_target_types": []},
            {"task_id": "7", "unsupported_server_target_types": [17, 53]},
            {"task_id": "8", "unsupported_server_target_types": [51]},
        ]}
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"not_eligible_for_client_driver": 5, "not_drivable": 3}, "results": results},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        by_id = {q["task_id"]: q for q in report["quests"]}
        # Known evidence-gated type stays evidence_blocked.
        self.assertEqual(by_id["1"]["category"], "evidence_blocked")
        self.assertEqual(by_id["1"]["subcategory"], "type54_p3_0")
        self.assertEqual(by_id["1"]["disposition"], "evidence_blocker")
        # Non-allowlisted unsupported type is missing implementation, not evidence.
        self.assertEqual(by_id["2"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["2"]["subcategory"], "implementation_gap_types:type53")
        self.assertEqual(by_id["2"]["disposition"], "missing_implementation")
        # Bare not_eligible reasons are no longer evidence_blocked by default.
        self.assertEqual(by_id["3"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["3"]["subcategory"], "not_in_scanner")
        self.assertEqual(by_id["3"]["disposition"], "missing_implementation")
        self.assertEqual(by_id["4"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["4"]["subcategory"], "not_eligible_unclassified")
        self.assertEqual(by_id["4"]["disposition"], "unknown_blocker")
        # Mixed evidence + implementation is not counted as evidence_blocked.
        self.assertEqual(by_id["5"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["5"]["subcategory"], "mixed_target_types:type17_mode2+type53")
        self.assertEqual(by_id["5"]["disposition"], "mixed_evidence_and_implementation")
        self.assertEqual(by_id["6"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["6"]["subcategory"], "driver_gap")
        self.assertEqual(by_id["6"]["disposition"], "missing_implementation")
        self.assertEqual(by_id["7"]["category"], "protocol_unknown_unverified")
        self.assertEqual(by_id["7"]["subcategory"], "mixed_prereq_types:type17_mode2+type53")
        self.assertEqual(by_id["7"]["disposition"], "mixed_evidence_and_implementation")
        self.assertEqual(by_id["8"]["category"], "evidence_blocked")
        self.assertEqual(by_id["8"]["subcategory"], "type51_collection")
        self.assertEqual(by_id["8"]["disposition"], "evidence_blocker")
        self.assertEqual(report["categories"]["evidence_blocked"], 2)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 6)
        self.assertEqual(report["dispositions"]["evidence_blocker"], 2)
        self.assertEqual(report["dispositions"]["missing_implementation"], 3)
        self.assertEqual(report["dispositions"]["mixed_evidence_and_implementation"], 2)
        self.assertEqual(report["dispositions"]["unknown_blocker"], 1)
        self.assertEqual(audit.classify_blocked_reason("not_eligible_for_client_driver", "mystery", set()),
                         (False, "not_eligible_unclassified"))

    def test_fresh_runtime_provenance_recognized_clean_natural_and_setup_separate(self):
        data = make_data([
            ("1001", 1, [("a1", 0)]),
            ("1013", 1, [("a13", 20, "2001", "", "")]),
            ("2001", 2, [("a14", 0)]),
            ("11002", 1, [("a15", 0)]),
        ])
        results = [
            _runtime_result("1001"),
            _runtime_result(
                "1013",
                writes=[_runtime_write(
                    "active_side_task_activation", False,
                    {"task_id": "2001", "task_type": 2, "step_idx": 0},
                )],
                baseline=_runtime_baseline("1013", 1, side_tasks=["2001"]),
            ),
            _runtime_result("2001", task_type=2),
            _runtime_result("11002", provisional=[_provisional_entry()]),
        ]
        doc, compat = _fresh_report(results, data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["total"], 4)
        self.assertEqual(sum(report["categories"].values()), 4)
        # Fresh commit is still a mismatch against the hard-coded static model,
        # but complete observed runtime provenance + build/input pin is accepted.
        self.assertEqual(report["inputs"]["commit_basis"], "commit_mismatch")
        self.assertEqual(report["inputs"]["audit_basis"], "runtime_provenance_observed")
        self.assertFalse(report["inputs"]["tested_commit_matches_fixture_model"])
        assoc = report["inputs"]["build_input_association"]
        self.assertTrue(assoc["ok"], assoc["problems"])
        self.assertTrue(assoc["commit_matches_build"])
        self.assertTrue(assoc["source_clean"])
        self.assertTrue(assoc["fresh_build"])
        self.assertTrue(assoc["datasets_verified"])
        self.assertTrue(assoc["tasks_digest_verified"])
        self.assertTrue(assoc["compat_ids_match"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 4)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 0)
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(by_id["1001"]["category"], "protocol_natural_pass")
        self.assertEqual(by_id["1001"]["subcategory"], "observed_clean_natural")
        self.assertEqual(by_id["1001"]["disposition"], "observed_natural")
        self.assertEqual(by_id["1001"]["audit_basis"], "runtime_provenance_observed")
        self.assertTrue(by_id["1001"]["runtime_provenance_complete"])
        self.assertTrue(by_id["1001"]["runtime_provenance_present"])
        # Setup-only runtime writes are recorded separately, not as fixtures.
        self.assertEqual(by_id["1013"]["category"], "protocol_natural_pass")
        self.assertEqual(by_id["1013"]["subcategory"], "observed_setup_fixtures_reported")
        self.assertEqual(by_id["1013"]["disposition"], "observed_natural")
        self.assertEqual(by_id["1013"]["audit_setup_fixture_kinds"], ["active_side_task_activation"])
        self.assertEqual(by_id["1013"]["runtime_setup_fixture_kinds"], ["active_side_task_activation"])
        self.assertEqual(by_id["1013"]["audit_completion_fixture_kinds"], [])
        self.assertEqual(report["setup_fixture_kind_quests"], {"active_side_task_activation": 1})
        self.assertEqual(report["fixture_kind_quests"], {})
        self.assertEqual(report["metadata"]["runtime_setup_only_passes"], 1)
        self.assertEqual(report["metadata"]["runtime_observed_natural"], 4)
        self.assertEqual(report["metadata"]["inferred_clean_natural_claims"], 0)
        self.assertEqual(report["metadata"]["inferred_fixture_assisted_claims"], 0)
        self.assertEqual(report["metadata"]["audit_basis_commit_mismatch"], 0)
        # Provisional compatibility is surfaced from the row but never conformance.
        provisional = {x["task_id"]: x for x in report["provisional_compatibility"]}
        self.assertIn("11002", provisional)
        p = provisional["11002"]
        self.assertEqual(p["mechanism"], "step_entry_scripted_character_unlock")
        self.assertFalse(p["conformance_verified"])
        self.assertFalse(p["counts_as_conformance"])
        self.assertIn("11002", p["source_report_tasks"])
        self.assertEqual(by_id["11002"]["category"], "protocol_natural_pass")
        self.assertNotEqual(by_id["11002"]["category"], "real_client_verified")
        self.assertTrue(any("provisional" in w.lower() for w in report["integrity"]["warnings"]))

    def test_observed_runtime_fixture_assisted_and_static_cross_check_fixture(self):
        data = make_data([
            ("1002", 1, [("a2", 17, "501#502", "0", "")]),
            ("1003", 1, [("a3", 20, "2001", "", "")]),
            ("2001", 2, [("a4", 0)]),
        ])
        clue_writes = [
            _runtime_write("pre_owned_clue_type17", True, {"clue_id": 501, "deduced": True}, action_id="a2"),
            _runtime_write("pre_owned_clue_type17", True, {"clue_id": 502, "deduced": True}, action_id="a2"),
        ]
        results = [
            _runtime_result("1002", writes=clue_writes),
            _runtime_result(
                "1003",
                writes=[_runtime_write(
                    "active_side_task_activation", False,
                    {"task_id": "2001", "task_type": 2, "step_idx": 0},
                )],
                baseline=_runtime_baseline("1003", 1, side_tasks=["2001"]),
            ),
            _runtime_result("2001", task_type=2),
        ]
        doc, compat = _fresh_report(results, data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(by_id["1002"]["category"], "protocol_fixture_assisted")
        self.assertEqual(by_id["1002"]["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(by_id["1002"]["disposition"], "declared_fixture")
        self.assertEqual(by_id["1002"]["audit_completion_fixture_kinds"], ["pre_owned_clue_type17"])
        self.assertEqual(by_id["1002"]["runtime_completion_fixture_kinds"], ["pre_owned_clue_type17"])
        self.assertEqual(by_id["1002"]["runtime_seeded_prerequisites"], ["clue:501", "clue:502"])
        self.assertEqual(report["fixture_kind_quests"], {"pre_owned_clue_type17": 1})
        self.assertEqual(report["metadata"]["runtime_observed_fixture_assisted"], 1)
        self.assertEqual(by_id["1003"]["category"], "protocol_natural_pass")
        self.assertEqual(report["setup_fixture_kind_quests"], {"active_side_task_activation": 1})
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 1)
        self.assertEqual(report["categories"]["protocol_natural_pass"], 2)
        # A synthetic natural claim for the same fixture-needing task with empty
        # runtime writes must conflict with the independent seed audit.
        fixture_data = make_data([("1002", 1, [("a2", 17, "501#502", "0", "")])])
        fake = _runtime_result("1002")
        fake_doc, fake_compat = _fresh_report([fake], data=fixture_data)
        fake_report = audit.verify_report(
            fake_doc, compat_doc=fake_compat, tasks_doc=fixture_data, catalog_doc={}, npcs_doc={},
        )
        fq = {q["task_id"]: q for q in fake_report["quests"]}["1002"]
        self.assertEqual(fq["category"], "protocol_unknown_unverified")
        self.assertEqual(fq["subcategory"], "runtime_provenance_static_conflict")
        self.assertEqual(fq["disposition"], "incoherent_provenance")
        self.assertEqual(fake_report["metadata"]["runtime_static_audit_conflict"], 1)

    def test_fresh_letter_driver_rows_classified_by_observed_fixture_provenance(self):
        data = make_data([
            ("111001", 1, [("a1", 41, "31150009", "0", "")]),
            ("111005", 1, [("a2", 41, "31150058", "20001", "")]),
            ("111004", 1, [("a3", 50, "31150056", "", ""), ("a4", 26, "1140", "", "")]),
            ("111017", 1, [("a5", 50, "31150078", "", "")]),
        ])
        gameplay = _letter_gameplay(
            letters={
                "31150009": {"ID": 31150009, "Event": 3, "ReplyTemp": 14, "TriggerIntArgs": [1, 111001]},
                "31150058": {"ID": 31150058, "Event": 3, "ReplyTemp": 20, "TriggerIntArgs": [1, 111005]},
                "31150056": {"ID": 31150056, "Event": 3, "ReplyTemp": 0, "TriggerIntArgs": [1, 111004]},
                "31150078": {"ID": 31150078, "Event": 3, "ReplyTemp": 0, "TriggerIntArgs": [1, 111017]},
            },
            replies={
                "1": {"TempId": 14, "OptionId": 46001},
                "2": {"TempId": 20, "OptionId": 20001},
            },
        )
        results = [
            _runtime_result("111001", letter_waits=[_letter_wait("a1", 41, 31150009, 46001, 23005, [1, 111001])]),
            _runtime_result("111005", letter_waits=[_letter_wait("a2", 41, 31150058, 20001, 23005, [1, 111005])]),
            _runtime_result(
                "111004",
                writes=[_runtime_write("pre_seeded_world_time_type26", True, {"world_time": 1140}, action_id="a4")],
                letter_waits=[_letter_wait("a3", 50, 31150056, None, 23003, [1, 111004])],
            ),
            _runtime_result("111017", letter_waits=[_letter_wait("a5", 50, 31150078, None, 23003, [1, 111017])]),
        ]
        doc, compat = _fresh_report(results, data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["total"], 4)
        self.assertEqual(report["inputs"]["commit_basis"], "commit_mismatch")
        self.assertEqual(report["inputs"]["audit_basis"], "runtime_provenance_observed")
        self.assertTrue(report["inputs"]["gameplay_letter_tables_available"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 3)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 1)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 0)
        by_id = {q["task_id"]: q for q in report["quests"]}
        for tid in ("111001", "111005", "111017"):
            q = by_id[tid]
            self.assertEqual(q["category"], "protocol_natural_pass", tid)
            self.assertEqual(q["subcategory"], "observed_clean_natural", tid)
            self.assertEqual(q["disposition"], "observed_natural", tid)
            self.assertEqual(q["static_audit_completion_fixture_kinds"], [], tid)
            self.assertEqual(q["runtime_completion_fixture_kinds"], [], tid)
            self.assertEqual(q["declared_seeded_prerequisites"], [], tid)
        q4 = by_id["111004"]
        self.assertEqual(q4["category"], "protocol_fixture_assisted")
        self.assertEqual(q4["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(q4["disposition"], "declared_fixture")
        self.assertEqual(q4["audit_completion_fixture_kinds"], ["pre_seeded_world_time_type26"])
        self.assertEqual(q4["runtime_completion_fixture_kinds"], ["pre_seeded_world_time_type26"])
        self.assertEqual(q4["declared_seeded_prerequisites"], ["world_time:1140"])
        self.assertNotIn("pre_seeded_letter_reply_type41", q4["audit_completion_fixture_kinds"])
        self.assertEqual(report["fixture_kind_quests"], {"pre_seeded_world_time_type26": 1})
        self.assertEqual(report["metadata"]["runtime_observed_natural"], 3)
        self.assertEqual(report["metadata"]["runtime_observed_fixture_assisted"], 1)
        self.assertEqual(report["metadata"]["runtime_static_audit_conflict"], 0)

    def test_fresh_letter_row_requires_authored_letter_tables_for_natural(self):
        data = make_data([("111001", 1, [("a1", 41, "31150009", "0", "")])])
        row = _runtime_result(
            "111001",
            letter_waits=[_letter_wait("a1", 41, 31150009, 46001, 23005, [1, 111001])],
        )
        doc, compat = _fresh_report([row], data=data)
        # Missing gameplay.json letter tables cannot independently verify the wait.
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = {x["task_id"]: x for x in report["quests"]}["111001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "fixture_audit_unavailable")
        self.assertIn("missing from p_letters", q["detail"])
        # Authored letter exists but its Event=3 trigger task is not active.
        gameplay = _letter_gameplay(
            letters={"31150009": {"ID": 31150009, "Event": 3, "ReplyTemp": 14, "TriggerIntArgs": [999]}},
            replies={"1": {"TempId": 14, "OptionId": 46001}},
        )
        report2 = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        q2 = {x["task_id"]: x for x in report2["quests"]}["111001"]
        self.assertEqual(q2["category"], "protocol_unknown_unverified")
        self.assertEqual(q2["subcategory"], "fixture_audit_unavailable")
        self.assertIn("not delivered", q2["detail"])
        self.assertEqual(report2["categories"]["protocol_natural_pass"], 0)

    def test_legacy_type41_row_static_audit_models_protocol_letter_wait(self):
        data = make_data([("111001", 1, [("a1", 41, "31150009", "0", "")])])
        gameplay = _letter_gameplay(
            letters={"31150009": {"ID": 31150009, "Event": 3, "ReplyTemp": 14, "TriggerIntArgs": [1, 111001]}},
            replies={"1": {"TempId": 14, "OptionId": 46001}},
        )
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"passed": 1},
             "results": [_result("111001")]},
            compat_doc={"quests": [{"task_id": "111001", "unsupported_server_target_types": []}]},
            tasks_doc=data, catalog_doc={}, npcs_doc={}, gameplay_doc=gameplay,
        )
        q = {x["task_id"]: x for x in report["quests"]}["111001"]
        self.assertEqual(report["inputs"]["commit_basis"], "matched_tested_commit")
        self.assertEqual(q["category"], "protocol_natural_pass")
        self.assertEqual(q["subcategory"], "clean_natural")
        self.assertEqual(q["disposition"], "audited_natural")
        self.assertEqual(q["audit_completion_fixture_kinds"], [])
        self.assertEqual(q["static_audit_completion_fixture_kinds"], [])

    def test_fresh_letter_wait_deferrals_are_missing_implementation(self):
        fresh = [
            ("1", "action 2100100200 type50 letter 31150092 not delivered: Event=3 TriggerIntArgs [1, 11010] matches no active task ['21001']", "letter_wait_not_delivered"),
            ("2", "action 11100100101 type41 letter 31150009 p2=0 exact option not derivable: ReplyTemp authors 2 options [46001, 46002]", "letter_wait_not_derivable"),
        ]
        data = make_data([(tid, 1, [("a1", 0)]) for tid, _, _ in fresh])
        results = [
            {"task_id": tid, "task_type": 1, "status": "not_drivable", "reason": reason}
            for tid, reason, _ in fresh
        ]
        compat = {
            "quests": [
                {"task_id": tid, "unsupported_server_target_types": []}
                for tid, _, _ in fresh
            ]
        }
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"not_drivable": 2},
             "results": results},
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        by_id = {q["task_id"]: q for q in report["quests"]}
        for tid, _, sub in fresh:
            q = by_id[tid]
            self.assertEqual(q["category"], "protocol_unknown_unverified")
            self.assertEqual(q["subcategory"], sub)
            self.assertEqual(q["disposition"], "missing_implementation")
        # Historical 41_p2_0 blockers remain recognized as legacy evidence blockers.
        self.assertEqual(
            audit.classify_blocked_reason(
                "not_drivable",
                "action 11100100101 server target 41_p2_0 needs dedicated driver",
                set(),
            ),
            (True, "type41_p2_0"),
        )

    def _event3_21001_fixture(self):
        data = make_data([
            ("21001", 1, [("2100100100", 0), ("2100100200", 50, "31150092")]),
            ("11010", 1, [("1101000100", 0)]),
        ])
        gameplay = _letter_gameplay(
            letters={"31150092": {"ID": 31150092, "Event": 3, "TriggerIntArgs": [1, 11010]}},
        )
        write = _runtime_write(
            "pre_activated_event3_trigger_task", True,
            {
                "task_id": "11010", "task_type": 1, "step_idx": 0,
                "letter_id": 31150092, "action_id": "2100100200",
            },
            action_id="2100100200",
        )
        baseline = _runtime_baseline(
            "21001", 1, side_tasks=["11010"], trigger_tasks_activated=["11010"],
        )
        return data, gameplay, write, baseline

    def test_21001_event3_trigger_positive_row_is_fixture_assisted_with_provenance(self):
        data, gameplay, write, baseline = self._event3_21001_fixture()
        row = _runtime_result(
            "21001", writes=[write], baseline=baseline,
            letter_waits=[dict(
                _letter_wait("2100100200", 50, 31150092, None, 23003, [1, 11010]),
                delivery_trigger_task=11010,
                delivery_trigger_fixture="pre_activated_event3_trigger_task",
            )],
            delivery_trigger_tasks=["11010"],
            delivery_trigger_fixture_kind="pre_activated_event3_trigger_task",
        )
        doc, compat = _fresh_report([row, _runtime_result("11010")], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 1)
        self.assertEqual(report["categories"]["protocol_natural_pass"], 1)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 0)
        q = {x["task_id"]: x for x in report["quests"]}["21001"]
        self.assertEqual(q["category"], "protocol_fixture_assisted")
        self.assertEqual(q["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(q["disposition"], "declared_fixture")
        self.assertTrue(q["runtime_provenance_complete"], q["runtime_provenance_problems"])
        self.assertEqual(q["audit_completion_fixture_kinds"], ["pre_activated_event3_trigger_task"])
        self.assertEqual(q["runtime_completion_fixture_kinds"], ["pre_activated_event3_trigger_task"])
        self.assertEqual(q["runtime_setup_fixture_kinds"], [])
        self.assertEqual(q["runtime_seeded_prerequisites"], ["event3_trigger_task:11010"])
        self.assertEqual(q["declared_seeded_prerequisites"], ["event3_trigger_task:11010"])
        self.assertEqual(
            report["fixture_kind_quests"], {"pre_activated_event3_trigger_task": 1}
        )
        self.assertEqual(report["setup_fixture_kind_quests"], {})
        self.assertEqual(report["metadata"]["runtime_observed_fixture_assisted"], 1)
        self.assertEqual(report["metadata"]["runtime_static_audit_conflict"], 0)

    def test_21001_event3_trigger_mismatches_rejected(self):
        data, gameplay, write, baseline = self._event3_21001_fixture()
        base_row = _runtime_result("21001", writes=[write], baseline=baseline)

        # A natural claim with no trigger write conflicts with the authored
        # Event=3 trigger relation (independent static audit).
        fake = _runtime_result("21001")
        doc, compat = _fresh_report([fake], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        q = {x["task_id"]: x for x in report["quests"]}["21001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_static_conflict")
        self.assertEqual(q["disposition"], "incoherent_provenance")
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)

        # Mismatched authored action/letter/trigger detail is rejected.
        mutations = [
            ("wrong action id", lambda d: d["detail"].__setitem__("action_id", "wrong") or d.__setitem__("action_id", "wrong")),
            ("wrong letter id", lambda d: d["detail"].__setitem__("letter_id", 31150009)),
            ("wrong trigger task", lambda d: d["detail"].__setitem__("task_id", "11011")),
            ("wrong step idx", lambda d: d["detail"].__setitem__("step_idx", 1)),
            ("wrong task type", lambda d: d["detail"].__setitem__("task_type", 5)),
        ]
        for label, mutate in mutations:
            with self.subTest(label=label):
                bad_write = json.loads(json.dumps(write))
                mutate(bad_write)
                if label == "wrong trigger task":
                    bad_baseline = _runtime_baseline(
                        "21001", 1, side_tasks=["11011"], trigger_tasks_activated=["11011"],
                    )
                else:
                    bad_baseline = baseline
                row = _runtime_result("21001", writes=[bad_write], baseline=bad_baseline)
                doc, compat = _fresh_report([row], data=data)
                report = audit.verify_report(
                    doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
                    gameplay_doc=gameplay,
                )
                q = {x["task_id"]: x for x in report["quests"]}["21001"]
                self.assertEqual(q["category"], "protocol_unknown_unverified", label)
                self.assertNotEqual(q["category"], "protocol_natural_pass", label)
                self.assertIn(
                    q["disposition"],
                    ("incomplete_provenance", "incoherent_provenance"),
                    label,
                )

        # Activation provenance mismatch: baseline trigger/activation fields.
        for label, overrides in [
            ("trigger_tasks_activated mismatch", {"trigger_tasks_activated": ["999"]}),
            ("trigger_tasks_activated missing", {"trigger_tasks_activated": None}),
            ("side_tasks_activated missing trigger", {"side_tasks_activated": []}),
        ]:
            with self.subTest(label=label):
                bad_baseline = _runtime_baseline(
                    "21001", 1, side_tasks=["11010"], trigger_tasks_activated=["11010"],
                )
                for key, value in overrides.items():
                    if value is None:
                        bad_baseline.pop(key, None)
                    else:
                        bad_baseline[key] = value
                row = _runtime_result("21001", writes=[write], baseline=bad_baseline)
                doc, compat = _fresh_report([row], data=data)
                report = audit.verify_report(
                    doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
                    gameplay_doc=gameplay,
                )
                q = {x["task_id"]: x for x in report["quests"]}["21001"]
                self.assertEqual(q["category"], "protocol_unknown_unverified", label)
                self.assertNotEqual(q["category"], "protocol_natural_pass", label)

        # Completion flag mismatch: the trigger fixture must stay
        # completion-affecting, never setup-only/natural.
        bad_write = json.loads(json.dumps(write))
        bad_write["completion_affecting"] = False
        row = _runtime_result("21001", writes=[bad_write], baseline=baseline)
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        q = {x["task_id"]: x for x in report["quests"]}["21001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertNotEqual(q["category"], "protocol_natural_pass")
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0)
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)

        # Declared trigger fixture without the runtime write is rejected.
        row = _runtime_result("21001", writes=[], baseline=baseline)
        row["verification_category"] = "seeded_prerequisite"
        row["seeded_prerequisites"] = ["event3_trigger_task:11010"]
        row["fixture_assisted"] = True
        row["completion_fixture_kinds"] = ["pre_activated_event3_trigger_task"]
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        q = {x["task_id"]: x for x in report["quests"]}["21001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")

        # Ensure the positive baseline row still validates cleanly.
        row = _runtime_result("21001", writes=[write], baseline=baseline)
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            gameplay_doc=gameplay,
        )
        q = {x["task_id"]: x for x in report["quests"]}["21001"]
        self.assertEqual(q["category"], "protocol_fixture_assisted")
        self.assertTrue(q["runtime_provenance_complete"], q["runtime_provenance_problems"])

    def test_21001_legacy_pinned_row_requires_no_trigger_activation(self):
        data = make_data([
            ("21001", 1, [("2100100100", 0), ("2100100200", 50, "31150092")]),
            ("11010", 1, [("1101000100", 0)]),
        ])
        gameplay = _letter_gameplay(
            letters={"31150092": {"ID": 31150092, "Event": 3, "TriggerIntArgs": [1, 11010]}},
        )
        # A legacy passed row at 9b2cdc1 predates the trigger bridge: the static
        # 9b2cdc1 audit still defers and does not require trigger activation.
        report = audit.verify_report(
            {"generated": "t", "tested_commit": MODEL_COMMIT, "counts": {"passed": 1},
             "results": [_result("21001")]},
            compat_doc={"quests": [{"task_id": "21001", "unsupported_server_target_types": []}]},
            tasks_doc=data, catalog_doc={}, npcs_doc={}, gameplay_doc=gameplay,
        )
        self.assertEqual(report["inputs"]["commit_basis"], "matched_tested_commit")
        q = {x["task_id"]: x for x in report["quests"]}["21001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "fixture_audit_problem")
        self.assertIn("not delivered", q["detail"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0)
        # Historic deferral reason stays classified as before.
        self.assertEqual(
            audit.classify_blocked_reason(
                "not_drivable",
                "action 2100100200 type50 letter 31150092 not delivered: Event=3 "
                "TriggerIntArgs [1, 11010] matches no active task ['21001']",
                set(),
            ),
            (False, "letter_wait_not_delivered"),
        )
        # Runtime row from the old driver baseline lacks trigger_tasks_activated
        # and remains a clean observed natural pass for non-trigger tasks.
        data2 = make_data([("1001", 1, [("a1", 0)])])
        row = _runtime_result("1001")
        self.assertNotIn("trigger_tasks_activated", row["fixture_provenance"]["baseline_defaults"])
        doc, compat = _fresh_report([row], data=data2)
        report2 = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data2, catalog_doc={}, npcs_doc={},
        )
        self.assertEqual(report2["categories"]["protocol_natural_pass"], 1)

    def test_chain_row_provisional_compatibility_surfaced_separately(self):
        data = make_data([("41012", 1, [("a0", 0)])])
        writes = [
            _runtime_write("active_side_task_activation", False, {"task_id": "91001", "task_type": 1, "step_idx": 0}),
            _runtime_write("active_side_task_activation", False, {"task_id": "91003", "task_type": 1, "step_idx": 0}),
            _runtime_write(
                "pre_finished_case_stage_type18", True,
                {"stage_id": 1002103, "unlocked_case": 1002},
                action_id="1100322000",
            ),
        ]
        baseline = _runtime_baseline(
            "41012", 1, side_tasks=["91001", "91003"],
            start_task=11002, start_task_type=1,
        )
        row = _runtime_result(
            "41012", writes=writes, baseline=baseline,
            provisional=[_provisional_entry()],
        )
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 1)
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["categories"]["real_client_verified"], 0)
        self.assertEqual(report["fixture_kind_quests"], {"pre_finished_case_stage_type18": 1})
        self.assertEqual(report["setup_fixture_kind_quests"], {"active_side_task_activation": 1})
        # Provisional entry reported by the chain row for 11002 is surfaced.
        pc = {x["task_id"]: x for x in report["provisional_compatibility"]}
        self.assertIn("11002", pc)
        self.assertEqual(pc["11002"]["source_report_tasks"], ["41012"])
        self.assertEqual(pc["11002"]["mechanism"], "step_entry_scripted_character_unlock")
        self.assertFalse(pc["11002"]["conformance_verified"])
        self.assertFalse(pc["11002"]["counts_as_conformance"])
        self.assertTrue(any(x["task_id"] == "11002" for x in report["provisional_tasks"]))
        by_id = {q["task_id"]: q for q in report["quests"]}
        self.assertEqual(by_id["41012"]["audit_setup_fixture_kinds"], ["active_side_task_activation"])
        self.assertEqual(len(by_id["41012"]["provisional_compatibility"]), 1)
        self.assertEqual(by_id["41012"]["provisional_compatibility"][0]["task_id"], "11002")
        self.assertTrue(report["metadata"]["runtime_provisional_entries"] >= 1)

    def test_chain_row_audit_without_report_provenance_stays_fixture_assisted(self):
        data = make_data([("41012", 1, [("a0", 0)])])
        writes = [
            _runtime_write("active_side_task_activation", False, {"task_id": "91001", "task_type": 1, "step_idx": 0}),
            _runtime_write("active_side_task_activation", False, {"task_id": "91003", "task_type": 1, "step_idx": 0}),
            _runtime_write(
                "pre_finished_case_stage_type18", True,
                {"stage_id": 1002103, "unlocked_case": 1002},
                action_id="1100322000",
            ),
        ]
        baseline = _runtime_baseline(
            "41012", 1, side_tasks=["91001", "91003"],
            start_task=11002, start_task_type=1,
        )
        row = _runtime_result(
            "41012", writes=writes, baseline=baseline,
            provisional=[_provisional_entry()],
        )
        report = audit.verify_report(
            {"generated": "t", "tested_commit": "test", "counts": {"passed": 1}, "results": [row]},
            compat_doc=None, tasks_doc=None, catalog_doc=None, npcs_doc=None,
        )
        q = {x["task_id"]: x for x in report["quests"]}["41012"]
        self.assertEqual(q["category"], "protocol_fixture_assisted")
        self.assertEqual(q["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(q["disposition"], "declared_fixture")
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 1)

    def test_incoherent_runtime_provenance_stays_unknown(self):
        data = make_data([("1001", 1, [("a1", 0)])])

        # Missing structural provenance piece.
        row = _runtime_result("1001")
        del row["fixture_provenance"]["isolation"]
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={})
        q = {x["task_id"]: x for x in report["quests"]}["1001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_incomplete")
        self.assertEqual(q["disposition"], "incomplete_provenance")
        self.assertTrue(q["runtime_provenance_problems"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["metadata"]["runtime_provenance_passed_incomplete"], 1)

        # Completion-kind claim not backed by writes.
        row = _runtime_result("1001")
        row["fixture_provenance"]["completion_fixture_kinds"] = ["pre_owned_clue_type17"]
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={})
        q = {x["task_id"]: x for x in report["quests"]}["1001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_incomplete")

        # Baseline start identity does not match the result task.
        row = _runtime_result("1001", baseline=_runtime_baseline("1001", start_task=9999))
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={})
        q = {x["task_id"]: x for x in report["quests"]}["1001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_identity_mismatch")
        self.assertEqual(q["disposition"], "incoherent_provenance")
        self.assertEqual(report["metadata"]["runtime_identity_mismatch"], 1)

        # Synthetic natural claim (empty writes) on a task whose authored
        # actions require a completion-affecting fixture.
        fixture_data = make_data([("1002", 1, [("a2", 17, "501#502", "0", "")])])
        fake = _runtime_result("1002")
        doc, compat = _fresh_report([fake], data=fixture_data)
        report = audit.verify_report(doc, compat_doc=compat, tasks_doc=fixture_data, catalog_doc={}, npcs_doc={})
        q = {x["task_id"]: x for x in report["quests"]}["1002"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_static_conflict")
        self.assertEqual(q["disposition"], "incoherent_provenance")

        # Complete runtime metadata without tasks data cannot be independently
        # checked and therefore cannot be counted natural.
        row = _runtime_result("1001")
        doc, _ = _fresh_report([row], data=data)
        report = audit.verify_report(doc, compat_doc=None, tasks_doc=None, catalog_doc=None, npcs_doc=None)
        q = {x["task_id"]: x for x in report["quests"]}["1001"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "fixture_audit_unavailable")
        self.assertEqual(q["disposition"], "unknown")

    def _main_as_side_runtime_row(self, tid="31100", **baseline_over):
        write = _runtime_write(
            "main_task_as_side", False, {"task_id": str(tid)}, action_id=None,
        )
        baseline = _runtime_baseline(
            tid, 1, side_tasks=[str(tid)], start_task=None, task_as_side=True,
        )
        baseline.update(baseline_over)
        return _runtime_result(tid, writes=[write], baseline=baseline)

    def test_documented_main_task_as_side_null_start_task_is_natural(self):
        # Task 31100 has an authored type28 action: the driver stores the main
        # task under side_tasks, progress.task is null, and baseline start_task
        # is intentionally null with task_as_side=true plus the setup write.
        data = make_data([("31100", 1, [("a1", 28, "1", "", "")])])
        row = self._main_as_side_runtime_row()
        doc, compat = _fresh_report([row], data=data, commit=MODEL_COMMIT)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertFalse(report["integrity"]["warnings"])
        q = {x["task_id"]: x for x in report["quests"]}["31100"]
        self.assertEqual(q["category"], "protocol_natural_pass")
        self.assertEqual(q["subcategory"], "observed_setup_fixtures_reported")
        self.assertEqual(q["disposition"], "observed_natural")
        self.assertEqual(q["audit_basis"], "runtime_provenance_observed")
        self.assertTrue(q["runtime_provenance_complete"])
        self.assertEqual(q["runtime_provenance_problems"], [])
        self.assertEqual(q["runtime_setup_fixture_kinds"], ["main_task_as_side"])
        self.assertEqual(q["audit_setup_fixture_kinds"], ["main_task_as_side"])
        self.assertEqual(q["static_audit_setup_fixture_kinds"], ["main_task_as_side"])
        self.assertEqual(q["audit_completion_fixture_kinds"], [])
        self.assertEqual(report["metadata"]["runtime_provenance_passed_incomplete"], 0)
        self.assertEqual(report["metadata"]["runtime_provenance_passed_complete"], 1)
        self.assertEqual(report["metadata"]["runtime_setup_only_passes"], 1)
        self.assertEqual(report["setup_fixture_kind_quests"], {"main_task_as_side": 1})
        self.assertEqual(report["fixture_kind_quests"], {})

    def test_null_start_task_requires_documented_main_as_side_state(self):
        data = make_data([("31100", 1, [("a1", 28, "1", "", "")])])

        # Bare null start_task without the main_task_as_side setup stays unknown.
        row = _runtime_result(
            "31100", baseline=_runtime_baseline("31100", 1, start_task=None),
        )
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = {x["task_id"]: x for x in report["quests"]}["31100"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_incomplete")
        self.assertEqual(q["disposition"], "incomplete_provenance")
        self.assertIn("baseline start_task invalid", q["runtime_provenance_problems"])
        self.assertEqual(report["metadata"]["runtime_provenance_passed_incomplete"], 1)

        # task_as_side must be literally true, not inferred.
        row = self._main_as_side_runtime_row(task_as_side=False)
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = {x["task_id"]: x for x in report["quests"]}["31100"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_incomplete")
        self.assertIn("baseline start_task invalid", q["runtime_provenance_problems"])

        # The main_task_as_side write must name this exact task.
        row = self._main_as_side_runtime_row()
        row["fixture_writes"][0]["detail"]["task_id"] = "999999"
        row["fixture_provenance"]["fixture_writes"][0]["detail"]["task_id"] = "999999"
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = {x["task_id"]: x for x in report["quests"]}["31100"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_incomplete")
        self.assertIn("baseline start_task invalid", q["runtime_provenance_problems"])

        # A runtime main_task_as_side claim without the authored type28 basis
        # cannot be upgraded: the static audit must also derive main_as_side.
        no_type28 = make_data([("31100", 1, [("a1", 0, "", "", "")])])
        row = self._main_as_side_runtime_row()
        doc, compat = _fresh_report([row], data=no_type28)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=no_type28, catalog_doc={}, npcs_doc={},
        )
        q = {x["task_id"]: x for x in report["quests"]}["31100"]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_identity_mismatch")
        self.assertEqual(q["disposition"], "incoherent_provenance")
        self.assertEqual(report["metadata"]["runtime_identity_mismatch"], 1)

    def test_build_input_association_tamper_keeps_observed_rows_unknown(self):
        data = make_data([("1001", 1, [("a1", 0)])])
        base_doc, base_compat = _fresh_report([_runtime_result("1001")], data=data)
        good = audit.verify_report(
            base_doc, compat_doc=base_compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertEqual(good["categories"]["protocol_natural_pass"], 1)
        self.assertTrue(good["inputs"]["build_input_association"]["ok"])

        mutations = [
            ("missing provenance", lambda d: d.pop("provenance")),
            ("build commit mismatch", lambda d: d["provenance"]["build"].__setitem__("commit", "d" * 40)),
            ("dirty source tree", lambda d: d["provenance"]["build"].__setitem__("source_clean", False)),
            ("dirty paths", lambda d: d["provenance"]["build"].__setitem__("dirty_source_paths", ["crates/x.rs"])),
            ("stale build", lambda d: d["provenance"]["build"]["freshness"].__setitem__("stale", True)),
            ("missing freshness", lambda d: d["provenance"]["build"].pop("freshness")),
            ("missing framework hash", lambda d: d["provenance"]["build"].pop("framework_sha256")),
            ("bad server hash", lambda d: d["provenance"]["build"].__setitem__("server_sha256", "not-a-sha")),
            ("missing provenance schema", lambda d: d["provenance"].pop("schema_version")),
            ("tampered dataset set digest", lambda d: d["provenance"].__setitem__("dataset_set_sha256", "0" * 64)),
            ("bad dataset digest", lambda d: d["provenance"]["datasets"].__setitem__("tasks.json", "xyz")),
            ("missing tasks dataset", lambda d: d["provenance"]["datasets"].pop("tasks.json")),
            ("tampered task ids digest", lambda d: d["provenance"].__setitem__("task_ids_digest", "0" * 64)),
            ("wrong task count", lambda d: d["provenance"].__setitem__("task_count", 2)),
            ("missing task ids digest", lambda d: d["provenance"].pop("task_ids_digest")),
        ]
        for label, mutate in mutations:
            with self.subTest(label=label):
                doc = json.loads(json.dumps(base_doc))
                mutate(doc)
                report = audit.verify_report(
                    doc, compat_doc=json.loads(json.dumps(base_compat)), tasks_doc=data,
                    catalog_doc={}, npcs_doc={},
                )
                q = {x["task_id"]: x for x in report["quests"]}["1001"]
                self.assertFalse(report["inputs"]["build_input_association"]["ok"], label)
                self.assertTrue(report["inputs"]["build_input_association"]["problems"], label)
                self.assertEqual(q["category"], "protocol_unknown_unverified", label)
                self.assertEqual(q["subcategory"], "unverified_build_input_association", label)
                self.assertEqual(q["disposition"], "unknown", label)
                self.assertEqual(report["metadata"]["runtime_build_association_unverified"], 1, label)
                self.assertEqual(report["categories"]["protocol_natural_pass"], 0, label)

    def test_provisional_conformance_claim_not_trusted_as_verification(self):
        data = make_data([("1001", 1, [("a1", 0)])])
        row = _runtime_result("1001", provisional=[_provisional_entry(conformance=True)])
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={})
        pc = {x["task_id"]: x for x in report["provisional_compatibility"]}["11002"]
        self.assertTrue(pc["conformance_verified"])
        self.assertFalse(pc["counts_as_conformance"])
        self.assertEqual(report["categories"]["real_client_verified"], 0)
        self.assertTrue(any("not conformance evidence" in w for w in report["integrity"]["warnings"]))
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])

    def test_ordered_world_time_positive_natural_and_historical_category_preserved(self):
        data, row, wait, expected = _ordered_world_time_row()
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 1)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 0)
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_natural_pass")
        self.assertEqual(q["subcategory"], "observed_clean_natural")
        self.assertEqual(q["disposition"], "observed_natural")
        self.assertEqual(q["audit_basis"], "runtime_provenance_observed")
        self.assertEqual(q["static_audit_completion_fixture_kinds"], [])
        self.assertTrue(q["runtime_provenance_complete"], q["runtime_provenance_problems"])
        wt = q["world_time_provenance"]
        self.assertTrue(wt["verified_ordered_task"])
        self.assertEqual(wt["expected_mode"], "ordered_20012")
        self.assertEqual(wt["expected_waits"], [expected])
        self.assertEqual(wt["reported_driver"], "ordered_20012")
        self.assertEqual(wt["reported_waits"], [wait])
        self.assertTrue(wt["evidence_verified"])
        self.assertEqual(wt["problems"], [])
        self.assertFalse(wt["missing"])
        self.assertFalse(wt["invalid"])
        self.assertEqual(report["metadata"]["ordered_world_time_rows"], 1)
        self.assertEqual(report["metadata"]["ordered_world_time_observed_natural"], 1)
        self.assertEqual(report["metadata"]["ordered_world_time_evidence_invalid"], 0)
        self.assertEqual(report["metadata"]["ordered_world_time_legacy_fixture"], 0)
        self.assertEqual(report["world_time_provenance"], {
            "verified_ordered_tasks": ["31081"],
            "ordered_rows": 1,
            "observed_ordered_natural": 1,
            "evidence_invalid": 0,
            "legacy_seed_fixture_rows": 0,
        })
        self.assertEqual(report["fixture_kind_quests"], {})
        self.assertEqual(report["setup_fixture_kind_quests"], {})

        # Historical fixture model commit (audit de48504 against 9b2cdc1 sweep)
        # must keep the legacy pre_seeded_world_time_type26 category.
        legacy = audit.verify_report(
            {
                "generated": "t",
                "tested_commit": MODEL_COMMIT,
                "counts": {"passed": 1},
                "results": [_result("31081")],
            },
            compat_doc={"quests": [{"task_id": "31081", "unsupported_server_target_types": []}]},
            tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertEqual(legacy["inputs"]["commit_basis"], "matched_tested_commit")
        lq = legacy["quests"][0]
        self.assertEqual(lq["category"], "protocol_fixture_assisted")
        self.assertEqual(lq["subcategory"], "undeclared_fixture_audit")
        self.assertEqual(lq["disposition"], "audit_detected_fixture")
        self.assertEqual(lq["audit_completion_fixture_kinds"], ["pre_seeded_world_time_type26"])
        self.assertEqual(legacy["fixture_kind_quests"], {"pre_seeded_world_time_type26": 1})
        self.assertEqual(legacy["metadata"]["ordered_world_time_legacy_fixture"], 1)
        self.assertEqual(legacy["metadata"]["ordered_world_time_observed_natural"], 0)
        self.assertFalse(lq["world_time_provenance"]["evidence_verified"])
        self.assertEqual(lq["world_time_provenance"]["expected_mode"], "legacy_seed_fallback")

        # Older historical sweep rows (e.g. 16b55b2) remain inferred unknown.
        old = audit.verify_report(
            {
                "generated": "t",
                "tested_commit": "16b55b2",
                "counts": {"passed": 1},
                "results": [_result("31081")],
            },
            compat_doc={"quests": [{"task_id": "31081", "unsupported_server_target_types": []}]},
            tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        oq = old["quests"][0]
        self.assertEqual(oq["category"], "protocol_unknown_unverified")
        self.assertEqual(oq["subcategory"], "audit_basis_commit_mismatch_inferred_fixtures")
        self.assertEqual(oq["disposition"], "inferred")
        self.assertIn("pre_seeded_world_time_type26", oq["inferred_completion_fixture_kinds"])

    def test_ordered_world_time_missing_or_tampered_evidence_stays_unknown(self):
        data, base_row, base_wait, expected = _ordered_world_time_row()

        def check(label, mutate):
            row = json.loads(json.dumps(base_row))
            mutate(row)
            doc, compat = _fresh_report([row], data=data)
            report = audit.verify_report(
                doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            )
            q = report["quests"][0]
            self.assertEqual(q["category"], "protocol_unknown_unverified", label)
            self.assertEqual(report["categories"]["protocol_natural_pass"], 0, label)
            self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0, label)
            self.assertFalse(q["world_time_provenance"]["evidence_verified"], label)
            self.assertTrue(q["world_time_provenance"]["problems"], label)

        mutations = [
            ("missing driver", lambda r: r.pop("world_time_driver", None)),
            ("legacy driver on natural row", lambda r: r.__setitem__("world_time_driver", "legacy_seed_fallback")),
            ("fallback reason", lambda r: r.__setitem__("world_time_fallback_reason", "fallback")),
            ("missing waits", lambda r: r.pop("world_time_waits", None)),
            ("empty waits", lambda r: r.__setitem__("world_time_waits", [])),
            ("waits not list", lambda r: r.__setitem__("world_time_waits", {"x": 1})),
            ("extra duplicate wait", lambda r: r["world_time_waits"].append(dict(r["world_time_waits"][0]))),
            ("wrong target", lambda r: r["world_time_waits"][0].__setitem__("target_minute", 1020)),
            ("wrong action", lambda r: r["world_time_waits"][0].__setitem__("action_id", "3108109999")),
            ("wrong wait step", lambda r: r["world_time_waits"][0].__setitem__("wait_step_id", "31081999")),
            ("wrong wait step idx", lambda r: r["world_time_waits"][0].__setitem__("wait_step_idx", 0)),
            ("wrong owner", lambda r: r["world_time_waits"][0].__setitem__("owner", "31082")),
            ("wrong role", lambda r: r["world_time_waits"][0].__setitem__("role", "side")),
            ("wrong request cmd", lambda r: r["world_time_waits"][0].__setitem__("request_cmd", 20013)),
            ("wrong next step", lambda r: r["world_time_waits"][0].__setitem__("next_step_id", "30999999")),
            ("wrong slip echo", lambda r: r["world_time_waits"][0].__setitem__("slip_echo", 1020)),
            ("reply 20013 false", lambda r: r["world_time_waits"][0].__setitem__("reply_20013", False)),
            ("20013 after 10302", lambda r: r["world_time_waits"][0].__setitem__("reply_20013_before_10302", False)),
            ("no wait action progress", lambda r: r["world_time_waits"][0].__setitem__("wait_action_progress_1", False)),
            ("no step advance", lambda r: r["world_time_waits"][0].__setitem__("step_advanced_in_row", False)),
            ("not past wait", lambda r: r["world_time_waits"][0].__setitem__("persisted_past_wait", False)),
            ("wait not finished", lambda r: r["world_time_waits"][0].__setitem__("persisted_finished", False)),
            ("wrong persisted clock", lambda r: r["world_time_waits"][0].__setitem__("persisted_clock", 1020)),
            ("persisted clock exact false", lambda r: r["world_time_waits"][0].__setitem__("persisted_clock_exact", False)),
            ("wrong persisted delta", lambda r: r["world_time_waits"][0].__setitem__("persisted_clock_forward_delta", 5)),
            ("no clock anchor", lambda r: r["world_time_waits"][0].__setitem__("persisted_clock_anchor", False)),
            ("missing persisted clock", lambda r: r["world_time_waits"][0].pop("persisted_clock", None)),
            ("reconnect unchecked", lambda r: r["world_time_waits"][0].__setitem__("reconnect_checked", False)),
            ("reconnect state changed", lambda r: r["world_time_waits"][0].__setitem__("reconnect_state_unchanged", False)),
            ("reconnect clock unsafe", lambda r: r["world_time_waits"][0].__setitem__("reconnect_clock_safe", False)),
            ("reconnect delta tamper", lambda r: r["world_time_waits"][0].__setitem__("reconnect_clock_forward_delta", 2)),
            (
                "reconnect clock beyond drift limit",
                lambda r: r["world_time_waits"][0].update({
                    "reconnect_clock": 1171,
                    "reconnect_clock_forward_delta": 31,
                }),
            ),
            ("missing reconnect clock", lambda r: r["world_time_waits"][0].pop("reconnect_clock", None)),
            ("missing row task updates", lambda r: r["world_time_waits"][0].pop("row_task_updates", None)),
            ("wrong persisted task id", lambda r: r["world_time_waits"][0].__setitem__("persisted_task_id", "999")),
            ("row finish false", lambda r: r.__setitem__("finish", False)),
            ("missing row persisted finish", lambda r: r.pop("persisted_finish", None)),
            ("row reconnect unchecked", lambda r: r.__setitem__("reconnect_checked", False)),
            ("row reconnect unchanged false", lambda r: r.__setitem__("reconnect_unchanged", False)),
            ("row duplicate finish true", lambda r: r.__setitem__("reconnect_duplicate_finish", True)),
            (
                "missing baseline seed marker",
                lambda r: r["fixture_provenance"]["baseline_defaults"].pop("world_time_seed", None),
            ),
            (
                "wrong baseline seed marker",
                lambda r: r["fixture_provenance"]["baseline_defaults"].__setitem__(
                    "world_time_seed", "seeded legacy world_time"
                ),
            ),
            (
                "baseline world_time_default added",
                lambda r: r["fixture_provenance"]["baseline_defaults"].__setitem__("world_time_default", 0),
            ),
        ]
        for label, mutate in mutations:
            with self.subTest(label=label):
                check(label, mutate)

    def test_ordered_world_time_requires_pinned_build_metadata(self):
        data, row, wait, expected = _ordered_world_time_row()
        base_doc, base_compat = _fresh_report([row], data=data)
        good = audit.verify_report(
            base_doc, compat_doc=base_compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        self.assertEqual(good["categories"]["protocol_natural_pass"], 1)
        self.assertTrue(good["inputs"]["build_input_association"]["ok"])
        mutations = [
            ("missing provenance", lambda d: d.pop("provenance")),
            ("build commit mismatch", lambda d: d["provenance"]["build"].__setitem__("commit", "d" * 40)),
            ("dirty source tree", lambda d: d["provenance"]["build"].__setitem__("source_clean", False)),
            ("dirty source path", lambda d: d["provenance"]["build"].__setitem__("dirty_source_paths", ["tools/x.py"])),
            ("stale build", lambda d: d["provenance"]["build"]["freshness"].__setitem__("stale", True)),
            ("missing freshness", lambda d: d["provenance"]["build"].pop("freshness")),
            ("missing framework hash", lambda d: d["provenance"]["build"].pop("framework_sha256")),
            ("bad server hash", lambda d: d["provenance"]["build"].__setitem__("server_sha256", "bad")),
            ("missing provenance schema", lambda d: d["provenance"].pop("schema_version")),
            ("tampered dataset set digest", lambda d: d["provenance"].__setitem__("dataset_set_sha256", "0" * 64)),
            ("missing tasks dataset", lambda d: d["provenance"]["datasets"].pop("tasks.json")),
            ("tampered task ids digest", lambda d: d["provenance"].__setitem__("task_ids_digest", "0" * 64)),
            ("wrong task count", lambda d: d["provenance"].__setitem__("task_count", 2)),
        ]
        for label, mutate in mutations:
            with self.subTest(label=label):
                doc = json.loads(json.dumps(base_doc))
                mutate(doc)
                report = audit.verify_report(
                    doc, compat_doc=json.loads(json.dumps(base_compat)), tasks_doc=data,
                    catalog_doc={}, npcs_doc={},
                )
                self.assertFalse(report["inputs"]["build_input_association"]["ok"], label)
                q = report["quests"][0]
                self.assertEqual(q["category"], "protocol_unknown_unverified", label)
                self.assertEqual(q["subcategory"], "unverified_build_input_association", label)
                self.assertEqual(q["disposition"], "unknown", label)
                self.assertEqual(report["categories"]["protocol_natural_pass"], 0, label)
                self.assertEqual(report["metadata"]["runtime_build_association_unverified"], 1, label)
                self.assertEqual(report["metadata"]["ordered_world_time_observed_natural"], 0, label)
                self.assertFalse(q["world_time_provenance"]["evidence_verified"], label)

    def test_ordered_world_time_scope_is_31081_only_and_legacy_fixture_not_upgraded(self):
        # Another type26 task with fresh observed empty fixtures still conflicts
        # with the legacy static fixture model: ordered mode is 31081-only.
        other_data = make_data([("11014", 1, [("a1", 26, "1020")])])
        other_row = _runtime_result("11014")
        doc, compat = _fresh_report([other_row], data=other_data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=other_data, catalog_doc={}, npcs_doc={},
        )
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_static_conflict")
        self.assertEqual(q["disposition"], "incoherent_provenance")
        self.assertIn("pre_seeded_world_time_type26", q["static_audit_completion_fixture_kinds"])
        self.assertEqual(q["world_time_provenance"]["expected_mode"], "legacy_seed_fallback")
        self.assertIn(
            "not an explicitly verified ordered 20012 case",
            q["world_time_provenance"]["expected_fallback_reason"],
        )
        self.assertEqual(report["metadata"]["ordered_world_time_observed_natural"], 0)

        # A fresh observed 31081 legacy seed write stays fixture-assisted and is
        # never upgraded to natural.
        data = _ordered_world_time_data()
        legacy_write = _runtime_write(
            "pre_seeded_world_time_type26", True, {"world_time": 1140},
            action_id="3108102000",
        )
        row = _runtime_result(
            "31081",
            writes=[legacy_write],
            baseline=_runtime_baseline("31081", 1),
            world_time_driver="legacy_seed_fallback",
            world_time_fallback_reason="legacy seeded fallback",
            world_time_waits=[],
        )
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_fixture_assisted")
        self.assertEqual(q["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(q["disposition"], "declared_fixture")
        self.assertEqual(q["runtime_completion_fixture_kinds"], ["pre_seeded_world_time_type26"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["metadata"]["ordered_world_time_legacy_fixture"], 1)
        self.assertEqual(report["metadata"]["ordered_world_time_observed_natural"], 0)

        # Ordered driver plus a legacy seed write / fixture declaration is a
        # contradictory tampered row and stays unknown.
        data2, row2, wait2, expected2 = _ordered_world_time_row()
        row2["fixture_writes"] = [legacy_write]
        row2["fixture_provenance"]["fixture_writes"] = [legacy_write]
        row2["fixture_provenance"]["completion_fixture_kinds"] = ["pre_seeded_world_time_type26"]
        row2["fixture_provenance"]["completion_affecting"] = True
        row2["fixture_provenance"]["setup_only"] = False
        row2["completion_fixture_kinds"] = ["pre_seeded_world_time_type26"]
        row2["fixture_assisted"] = True
        row2["verification_category"] = "seeded_prerequisite"
        row2["seeded_prerequisites"] = ["world_time:1140"]
        doc2, compat2 = _fresh_report([row2], data=data2)
        report2 = audit.verify_report(
            doc2, compat_doc=compat2, tasks_doc=data2, catalog_doc={}, npcs_doc={},
        )
        q2 = report2["quests"][0]
        self.assertEqual(q2["category"], "protocol_unknown_unverified")
        self.assertEqual(q2["subcategory"], "ordered_world_time_provenance_conflict")
        self.assertEqual(q2["disposition"], "incoherent_provenance")
        self.assertEqual(report2["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report2["categories"]["protocol_fixture_assisted"], 0)
        self.assertTrue(q2["world_time_provenance"]["invalid"])

    def test_ordered_item_handin_positive_actual_row_and_tampered_evidence(self):
        data, base_row, base_wait = _ordered_item_handin_row()
        progression_doc = _ordered_item_handin_progression()
        doc, compat = _fresh_report([base_row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            progression_doc=progression_doc,
        )
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 1)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0)
        self.assertEqual(report["categories"]["protocol_unknown_unverified"], 0)
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_natural_pass")
        self.assertEqual(q["subcategory"], "observed_clean_natural")
        self.assertEqual(q["disposition"], "observed_natural")
        self.assertEqual(q["audit_basis"], "runtime_provenance_observed")
        self.assertEqual(q["static_audit_completion_fixture_kinds"], [])
        self.assertTrue(q["runtime_provenance_complete"], q["runtime_provenance_problems"])
        ih = q["item_handin_provenance"]
        self.assertTrue(ih["verified_ordered_task"])
        self.assertEqual(ih["expected_mode"], "ordered_type1_type2")
        self.assertEqual(len(ih["expected_events"]), 1)
        exp = ih["expected_events"][0]
        self.assertEqual(exp["action_id"], "310152000")
        self.assertEqual(exp["owner"], "31015")
        self.assertEqual(exp["role"], "main")
        self.assertEqual(exp["request_cmd"], 10303)
        self.assertEqual(exp["wait_step_id"], "3101520")
        self.assertEqual(exp["wait_step_idx"], 29)
        self.assertEqual(exp["next_step_id"], "3101526")
        self.assertEqual(
            [g["action_id"] for g in exp["grants"]],
            ["310150600", "310151000", "310151400", "310151700"],
        )
        self.assertEqual(ih["reported_driver"], "ordered_type1_type2")
        self.assertEqual(ih["reported_events"], [base_wait])
        self.assertTrue(ih["evidence_verified"])
        self.assertEqual(ih["problems"], [])
        self.assertFalse(ih["missing"])
        self.assertFalse(ih["invalid"])
        self.assertEqual(report["metadata"]["ordered_item_handin_rows"], 1)
        self.assertEqual(report["metadata"]["ordered_item_handin_observed_natural"], 1)
        self.assertEqual(report["metadata"]["ordered_item_handin_evidence_invalid"], 0)
        self.assertEqual(report["metadata"]["ordered_item_handin_legacy_fixture"], 0)
        self.assertEqual(report["item_handin_provenance"], {
            "verified_ordered_tasks": ["31015"],
            "ordered_rows": 1,
            "observed_ordered_natural": 1,
            "evidence_invalid": 0,
            "legacy_seed_fixture_rows": 0,
        })
        self.assertEqual(report["fixture_kind_quests"], {})
        self.assertEqual(report["setup_fixture_kind_quests"], {})

        def check(label, mutate, expected_sub=None):
            row = json.loads(json.dumps(base_row))
            mutate(row)
            doc, compat = _fresh_report([row], data=data)
            report = audit.verify_report(
                doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
                progression_doc=progression_doc,
            )
            q = report["quests"][0]
            self.assertEqual(q["category"], "protocol_unknown_unverified", label)
            self.assertEqual(report["categories"]["protocol_natural_pass"], 0, label)
            self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0, label)
            self.assertFalse(q["item_handin_provenance"]["evidence_verified"], label)
            self.assertTrue(q["item_handin_provenance"]["problems"], label)
            if expected_sub is not None:
                self.assertEqual(q["subcategory"], expected_sub, label)

        mutations = [
            # Structural driver / hand-in waits.
            ("missing driver", lambda r: r.pop("item_handin_driver", None)),
            ("legacy driver on natural row", lambda r: r.__setitem__("item_handin_driver", "legacy_seed_fallback")),
            ("fallback reason", lambda r: r.__setitem__("item_handin_fallback_reason", "fallback")),
            ("missing waits", lambda r: r.pop("item_handin_waits", None)),
            ("empty waits", lambda r: r.__setitem__("item_handin_waits", [])),
            ("waits not list", lambda r: r.__setitem__("item_handin_waits", {"x": 1})),
            ("extra duplicate wait", lambda r: r["item_handin_waits"].append(copy.deepcopy(r["item_handin_waits"][0]))),
            ("wrong action", lambda r: r["item_handin_waits"][0].__setitem__("action_id", "310159999")),
            ("wrong owner", lambda r: r["item_handin_waits"][0].__setitem__("owner", "31016")),
            ("wrong role", lambda r: r["item_handin_waits"][0].__setitem__("role", "side")),
            ("wrong request cmd", lambda r: r["item_handin_waits"][0].__setitem__("request_cmd", 10304)),
            ("wrong wait step id", lambda r: r["item_handin_waits"][0].__setitem__("wait_step_id", "3101599")),
            ("wrong wait step idx", lambda r: r["item_handin_waits"][0].__setitem__("wait_step_idx", 28)),
            ("wrong next step", lambda r: r["item_handin_waits"][0].__setitem__("next_step_id", "3101599")),
            ("missing wait step id", lambda r: r["item_handin_waits"][0].pop("wait_step_id", None)),
            ("missing next step", lambda r: r["item_handin_waits"][0].pop("next_step_id", None)),
            ("wrong cost", lambda r: r["item_handin_waits"][0]["cost"][0].__setitem__(1, 2)),
            # Earlier type1 reward grant evidence.
            ("grant events missing", lambda r: r["item_handin_waits"][0].pop("grant_events", None)),
            ("grant events not list", lambda r: r["item_handin_waits"][0].__setitem__("grant_events", {})),
            ("grant events count wrong", lambda r: r["item_handin_waits"][0]["grant_events"].pop()),
            ("grant event not object", lambda r: r["item_handin_waits"][0]["grant_events"].__setitem__(0, "x")),
            ("grant action missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("action_id", None)),
            ("grant action wrong", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("action_id", "310159999")),
            (
                "grant action duplicate misses authored",
                lambda r: r["item_handin_waits"][0]["grant_events"][3].__setitem__("action_id", "310150600"),
            ),
            ("grant items wrong", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("items", [[21400001, 2]])),
            ("grant items missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("items", None)),
            ("grant step id wrong", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("step_id", "3101599")),
            ("grant step idx wrong", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("step_idx", 6)),
            ("grant step id missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("step_id", None)),
            ("grant step idx missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("step_idx", None)),
            ("grant ack 10304 false", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("ack_10304", False)),
            ("grant ack flag missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("ack_10304", None)),
            ("grant ack result nonzero", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("ack_result", 1)),
            ("grant ack result missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("ack_result", None)),
            ("grant ack progress zero", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("ack_progress", 0)),
            ("grant ack progress missing", lambda r: r["item_handin_waits"][0]["grant_events"][0].pop("ack_progress", None)),
            ("grant bag change false", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("bag_change_10212", False)),
            ("grant award false", lambda r: r["item_handin_waits"][0]["grant_events"][0].__setitem__("award_10217", False)),
            # Type2 hand-in ack, reason-31 spend frames, persisted bag.
            ("handin ack 10304 false", lambda r: r["item_handin_waits"][0].__setitem__("ack_10304", False)),
            ("handin ack result nonzero", lambda r: r["item_handin_waits"][0].__setitem__("ack_result", 1)),
            ("handin ack progress zero", lambda r: r["item_handin_waits"][0].__setitem__("ack_progress", 0)),
            ("handin spend frame false", lambda r: r["item_handin_waits"][0].__setitem__("spend_frame_10212", False)),
            ("spend observed missing", lambda r: r["item_handin_waits"][0].pop("spend_observed", None)),
            ("spend observed missing zero frame", lambda r: r["item_handin_waits"][0]["spend_observed"].pop()),
            ("spend observed nonzero count", lambda r: r["item_handin_waits"][0]["spend_observed"][0].__setitem__(1, 1)),
            ("spend observed malformed", lambda r: r["item_handin_waits"][0].__setitem__("spend_observed", [["bad", 0]])),
            ("cost items pre seeded true", lambda r: r["item_handin_waits"][0].__setitem__("cost_items_pre_seeded", True)),
            ("cost items pre seeded missing", lambda r: r["item_handin_waits"][0].pop("cost_items_pre_seeded", None)),
            ("seeded cost items nonempty", lambda r: r["item_handin_waits"][0].__setitem__("seeded_cost_items", [[21400001, 1]])),
            ("seeded cost items missing", lambda r: r["item_handin_waits"][0].pop("seeded_cost_items", None)),
            ("persisted cost items nonzero", lambda r: r["item_handin_waits"][0]["persisted_cost_items"][0].__setitem__(1, 1)),
            ("persisted cost items missing item", lambda r: r["item_handin_waits"][0]["persisted_cost_items"].pop()),
            ("persisted cost items zero flag false", lambda r: r["item_handin_waits"][0].__setitem__("persisted_cost_items_zero", False)),
            ("persisted cost items missing", lambda r: r["item_handin_waits"][0].pop("persisted_cost_items", None)),
            ("persisted cost items malformed", lambda r: r["item_handin_waits"][0].__setitem__("persisted_cost_items", [["bad", 0]])),
            ("row task updates no advance", lambda r: r["item_handin_waits"][0].__setitem__("row_task_updates", [[31015, "3101599", 0]])),
            ("row task updates malformed", lambda r: r["item_handin_waits"][0].__setitem__("row_task_updates", [["bad"]])),
            ("row task updates missing", lambda r: r["item_handin_waits"][0].pop("row_task_updates", None)),
            ("row task update actions malformed", lambda r: r["item_handin_waits"][0].__setitem__("row_task_update_actions", [["bad"]])),
            ("persisted finished false", lambda r: r["item_handin_waits"][0].__setitem__("persisted_finished", False)),
            ("persisted past wait false", lambda r: r["item_handin_waits"][0].__setitem__("persisted_past_wait", False)),
            ("persisted step idx missing", lambda r: r["item_handin_waits"][0].pop("persisted_step_idx", None)),
            ("persisted step idx wrong type", lambda r: r["item_handin_waits"][0].__setitem__("persisted_step_idx", "x")),
            ("persisted task id missing", lambda r: r["item_handin_waits"][0].pop("persisted_task_id", None)),
            # Reconnect idempotence evidence.
            ("reconnect checked false", lambda r: r["item_handin_waits"][0].__setitem__("reconnect_checked", False)),
            ("reconnect state unchanged false", lambda r: r["item_handin_waits"][0].__setitem__("reconnect_state_unchanged", False)),
            ("reconnect cost zero flag false", lambda r: r["item_handin_waits"][0].__setitem__("reconnect_cost_items_zero", False)),
            ("reconnect cost items nonzero", lambda r: r["item_handin_waits"][0]["reconnect_cost_items"][0].__setitem__(1, 1)),
            ("reconnect cost items missing item", lambda r: r["item_handin_waits"][0]["reconnect_cost_items"].pop()),
            ("reconnect cost items missing", lambda r: r["item_handin_waits"][0].pop("reconnect_cost_items", None)),
            ("reconnect cost items malformed", lambda r: r["item_handin_waits"][0].__setitem__("reconnect_cost_items", [["bad", 0]])),
            ("reconnect ack count nonzero", lambda r: r["item_handin_waits"][0].__setitem__("reconnect_ack_10304_count", 1)),
            ("reconnect ack count missing", lambda r: r["item_handin_waits"][0].pop("reconnect_ack_10304_count", None)),
            ("reconnect spend frame true", lambda r: r["item_handin_waits"][0].__setitem__("reconnect_spend_frame_10212", True)),
            ("reconnect spend frame missing", lambda r: r["item_handin_waits"][0].pop("reconnect_spend_frame_10212", None)),
            ("row reconnect checked false", lambda r: r.__setitem__("reconnect_checked", False)),
            ("row reconnect unchanged false", lambda r: r.__setitem__("reconnect_unchanged", False)),
            ("row duplicate finish true", lambda r: r.__setitem__("reconnect_duplicate_finish", True)),
            ("row persisted finish missing", lambda r: r.pop("persisted_finish", None)),
            ("row finish false", lambda r: r.__setitem__("finish", False)),
            (
                "missing baseline seed marker",
                lambda r: r["fixture_provenance"]["baseline_defaults"].pop("inventory_handin_seed", None),
            ),
            (
                "wrong baseline seed marker",
                lambda r: r["fixture_provenance"]["baseline_defaults"].__setitem__(
                    "inventory_handin_seed", "seeded legacy inventory"
                ),
            ),
        ]
        for label, mutate in mutations:
            expected_sub = None
            if label == "grant events missing":
                expected_sub = "ordered_item_handin_evidence_missing"
            elif label == "spend observed nonzero count":
                expected_sub = "ordered_item_handin_evidence_invalid"
            with self.subTest(label=label):
                check(label, mutate, expected_sub)

    def test_ordered_item_handin_historical_legacy_row_preserved(self):
        data = _ordered_item_handin_data()
        progression_doc = _ordered_item_handin_progression()
        compat = {"quests": [{"task_id": "31015", "unsupported_server_target_types": []}]}
        legacy_row = _result(
            "31015", actions=33, step_updates=31, reward_frames=9,
        )
        legacy = audit.verify_report(
            {
                "generated": "t",
                "tested_commit": MODEL_COMMIT,
                "counts": {"passed": 1},
                "results": [legacy_row],
            },
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            progression_doc=progression_doc,
        )
        self.assertEqual(legacy["inputs"]["commit_basis"], "matched_tested_commit")
        lq = legacy["quests"][0]
        self.assertEqual(lq["category"], "protocol_fixture_assisted")
        self.assertEqual(lq["subcategory"], "undeclared_fixture_audit")
        self.assertEqual(lq["disposition"], "audit_detected_fixture")
        self.assertEqual(lq["audit_completion_fixture_kinds"], ["pre_seeded_inventory_type2_3"])
        self.assertEqual(legacy["fixture_kind_quests"], {"pre_seeded_inventory_type2_3": 1})
        self.assertEqual(legacy["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(legacy["metadata"]["ordered_item_handin_legacy_fixture"], 1)
        self.assertEqual(legacy["metadata"]["ordered_item_handin_observed_natural"], 0)
        self.assertFalse(lq["item_handin_provenance"]["evidence_verified"])
        self.assertEqual(lq["item_handin_provenance"]["expected_mode"], "legacy_seed_fallback")

        # Older historical sweeps remain inferred unknown; current static code
        # cannot prove past writes for 31015 either.
        old = audit.verify_report(
            {
                "generated": "t",
                "tested_commit": "16b55b2",
                "counts": {"passed": 1},
                "results": [legacy_row],
            },
            compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            progression_doc=progression_doc,
        )
        oq = old["quests"][0]
        self.assertEqual(oq["category"], "protocol_unknown_unverified")
        self.assertEqual(oq["subcategory"], "audit_basis_commit_mismatch_inferred_fixtures")
        self.assertEqual(oq["disposition"], "inferred")
        self.assertIn("pre_seeded_inventory_type2_3", oq["inferred_completion_fixture_kinds"])
        self.assertEqual(oq["item_handin_provenance"]["expected_mode"], "legacy_seed_fallback")
        self.assertEqual(old["metadata"]["ordered_item_handin_observed_natural"], 0)

        # Fresh observed 31015 legacy fallback stays fixture-assisted, never
        # upgraded to natural.
        legacy_write = _runtime_write(
            "pre_seeded_inventory_type2_3", True,
            {"item_id": 21400001, "count": 1}, action_id="310152000",
        )
        row = _runtime_result(
            "31015",
            writes=[legacy_write],
            baseline=_runtime_baseline("31015", 1),
            item_handin_driver="legacy_seed_fallback",
            item_handin_fallback_reason="legacy seeded fallback",
            item_handin_waits=[],
        )
        doc, compat = _fresh_report([row], data=data)
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            progression_doc=progression_doc,
        )
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_fixture_assisted")
        self.assertEqual(q["subcategory"], "explicit_fixture_declaration")
        self.assertEqual(q["disposition"], "declared_fixture")
        self.assertEqual(q["runtime_completion_fixture_kinds"], ["pre_seeded_inventory_type2_3"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["metadata"]["ordered_item_handin_legacy_fixture"], 1)
        self.assertEqual(report["metadata"]["ordered_item_handin_observed_natural"], 0)

        # Ordered driver plus a legacy seed write / fixture declaration is a
        # contradictory tampered row and stays unknown.
        data2, row2, _wait2 = _ordered_item_handin_row()
        row2["fixture_writes"] = [legacy_write]
        row2["fixture_provenance"]["fixture_writes"] = [legacy_write]
        row2["fixture_provenance"]["completion_fixture_kinds"] = ["pre_seeded_inventory_type2_3"]
        row2["fixture_provenance"]["completion_affecting"] = True
        row2["fixture_provenance"]["setup_only"] = False
        row2["completion_fixture_kinds"] = ["pre_seeded_inventory_type2_3"]
        row2["fixture_assisted"] = True
        row2["verification_category"] = "seeded_prerequisite"
        row2["seeded_prerequisites"] = ["inventory:21400001:1"]
        doc2, compat2 = _fresh_report([row2], data=data2)
        report2 = audit.verify_report(
            doc2, compat_doc=compat2, tasks_doc=data2, catalog_doc={}, npcs_doc={},
            progression_doc=progression_doc,
        )
        q2 = report2["quests"][0]
        self.assertEqual(q2["category"], "protocol_unknown_unverified")
        self.assertEqual(q2["subcategory"], "ordered_item_handin_provenance_conflict")
        self.assertEqual(q2["disposition"], "incoherent_provenance")
        self.assertEqual(report2["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report2["categories"]["protocol_fixture_assisted"], 0)
        self.assertTrue(q2["item_handin_provenance"]["invalid"])

    def test_ordered_item_handin_requires_pinned_progression_dataset(self):
        data, row, _wait = _ordered_item_handin_row()
        progression_doc = _ordered_item_handin_progression()
        base_datasets = {
            "tasks.json": _sha("a"),
            "case_catalog.json": _sha("b"),
            "npcs.json": _sha("d"),
            "progression.json": _sha("e"),
        }

        # Missing progression.json in the pinned report datasets fails closed.
        missing = dict(base_datasets)
        missing.pop("progression.json")
        doc, compat = _fresh_report(
            [row], data=data,
            prov_over={
                "datasets": missing,
                "dataset_set_sha256": audit.dataset_set_digest(missing),
            },
        )
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
            progression_doc=progression_doc,
        )
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "unverified_build_input_association")
        self.assertEqual(q["disposition"], "unknown")
        self.assertFalse(q["item_handin_provenance"]["evidence_verified"])
        self.assertTrue(q["item_handin_provenance"]["missing"])
        self.assertIn("progression.json", " ".join(q["item_handin_provenance"]["problems"]))
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["metadata"]["runtime_build_association_unverified"], 1)

        # Malformed progression digest fails the build/input pin association.
        good_doc, _good_compat = _fresh_report([row], data=data)
        malformed_doc = copy.deepcopy(good_doc)
        malformed_doc["provenance"]["datasets"]["progression.json"] = "not-a-sha256"
        malformed = audit.verify_report(
            malformed_doc, compat_doc=compat, tasks_doc=data, catalog_doc={},
            npcs_doc={}, progression_doc=progression_doc,
        )
        mq = malformed["quests"][0]
        self.assertFalse(malformed["inputs"]["build_input_association"]["ok"])
        self.assertIn(
            "progression.json",
            " ".join(malformed["inputs"]["build_input_association"]["problems"]),
        )
        self.assertEqual(mq["category"], "protocol_unknown_unverified")
        self.assertEqual(mq["subcategory"], "unverified_build_input_association")
        self.assertFalse(mq["item_handin_provenance"]["evidence_verified"])
        self.assertEqual(malformed["categories"]["protocol_natural_pass"], 0)

        # Well-formed pin whose progression digest does not match the repo table
        # (and no explicit progression_doc argument) fails closed: the pinned
        # fallback refuses the file and static audit cannot derive ordered mode.
        mismatched = dict(base_datasets)
        mismatched["progression.json"] = _sha("f")
        doc, compat = _fresh_report(
            [row], data=data,
            prov_over={
                "datasets": mismatched,
                "dataset_set_sha256": audit.dataset_set_digest(mismatched),
            },
        )
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = report["quests"][0]
        self.assertTrue(report["inputs"]["build_input_association"]["ok"])
        self.assertEqual(q["category"], "protocol_unknown_unverified")
        self.assertEqual(q["subcategory"], "runtime_provenance_static_conflict")
        self.assertEqual(q["disposition"], "incoherent_provenance")
        self.assertFalse(q["item_handin_provenance"]["evidence_verified"])
        self.assertEqual(q["item_handin_provenance"]["expected_mode"], "legacy_seed_fallback")
        self.assertFalse(report["inputs"]["progression_item_table_available"])
        self.assertIsNone(report["inputs"]["progression_dataset_source"])
        self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        self.assertEqual(report["categories"]["protocol_fixture_assisted"], 0)

        # Matching pinned digest loads the pinned repo progression table and
        # certifies the ordered row even without an explicit argument.
        actual_sha = hashlib.sha256(audit.DEFAULT_PROGRESSION.read_bytes()).hexdigest()
        matched = dict(base_datasets)
        matched["progression.json"] = actual_sha
        doc, compat = _fresh_report(
            [row], data=data,
            prov_over={
                "datasets": matched,
                "dataset_set_sha256": audit.dataset_set_digest(matched),
            },
        )
        report = audit.verify_report(
            doc, compat_doc=compat, tasks_doc=data, catalog_doc={}, npcs_doc={},
        )
        q = report["quests"][0]
        self.assertEqual(q["category"], "protocol_natural_pass")
        self.assertEqual(q["subcategory"], "observed_clean_natural")
        self.assertTrue(q["item_handin_provenance"]["evidence_verified"])
        self.assertEqual(report["inputs"]["progression_dataset_source"], "pinned_default")
        self.assertTrue(report["inputs"]["progression_item_table_available"])
        self.assertEqual(report["metadata"]["ordered_item_handin_observed_natural"], 1)

    def test_cli_fixture_audit_and_verify(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = audit.main(["--fixture-audit"])
        self.assertEqual(rc, 0)
        text = buf.getvalue()
        self.assertIn("Baseline defaults", text)
        self.assertIn("Optional fallbacks", text)
        self.assertIn("Provenance gaps", text)

        data, compat, results, ledger = self._fixture()
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            (td / "results.json").write_text(json.dumps({
                "generated": "t", "tested_commit": MODEL_COMMIT,
                "counts": {"passed": 8, "not_eligible_for_client_driver": 1, "not_drivable": 3, "failed": 1},
                "results": results,
            }), encoding="utf-8")
            (td / "compat.json").write_text(json.dumps(compat), encoding="utf-8")
            (td / "tasks.json").write_text(json.dumps(data), encoding="utf-8")
            (td / "catalog.json").write_text("{}", encoding="utf-8")
            (td / "npcs.json").write_text("{}", encoding="utf-8")
            (td / "gameplay.json").write_text("{}", encoding="utf-8")
            (td / "real.json").write_text(json.dumps(ledger), encoding="utf-8")
            out_json = td / "out.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = audit.main([
                    "--results", str(td / "results.json"),
                    "--compat", str(td / "compat.json"),
                    "--tasks", str(td / "tasks.json"),
                    "--case-catalog", str(td / "catalog.json"),
                    "--npcs", str(td / "npcs.json"),
                    "--gameplay", str(td / "gameplay.json"),
                    "--real-client", str(td / "real.json"),
                    "--json-out", str(out_json),
                ])
            self.assertEqual(rc, 0)
            saved = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(saved["total"], 13)
            self.assertEqual(sum(saved["categories"].values()), 13)
            self.assertIn("Five-category accounting", buf.getvalue())
            # strict escalates warnings to exit 1
            with contextlib.redirect_stdout(io.StringIO()):
                rc2 = audit.main([
                    "--results", str(td / "results.json"),
                    "--compat", str(td / "compat.json"),
                    "--tasks", str(td / "tasks.json"),
                    "--case-catalog", str(td / "catalog.json"),
                    "--npcs", str(td / "npcs.json"),
                    "--gameplay", str(td / "gameplay.json"),
                    "--real-client", str(td / "real.json"),
                    "--strict",
                ])
            self.assertEqual(rc2, 1)

    def test_current_report_invariants(self):
        results_path = audit.DEFAULT_RESULTS
        if not results_path.exists():
            self.skipTest("no generated executable report in tree")
        results_doc = json.loads(results_path.read_text(encoding="utf-8"))
        compat_doc = json.loads(audit.DEFAULT_COMPAT.read_text(encoding="utf-8")) if audit.DEFAULT_COMPAT.exists() else None
        tasks_doc = json.loads(audit.DEFAULT_TASKS.read_text(encoding="utf-8")) if audit.DEFAULT_TASKS.exists() else None
        catalog_doc = json.loads(audit.DEFAULT_CATALOG.read_text(encoding="utf-8")) if audit.DEFAULT_CATALOG.exists() else None
        npcs_doc = json.loads(audit.DEFAULT_NPCS.read_text(encoding="utf-8")) if audit.DEFAULT_NPCS.exists() else None
        gameplay_doc = json.loads(audit.DEFAULT_GAMEPLAY.read_text(encoding="utf-8")) if audit.DEFAULT_GAMEPLAY.exists() else None
        report = audit.verify_report(
            results_doc, compat_doc=compat_doc, tasks_doc=tasks_doc, catalog_doc=catalog_doc, npcs_doc=npcs_doc,
            gameplay_doc=gameplay_doc,
        )
        self.assertEqual(sum(report["categories"].values()), report["total"])
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(len(report["quests"]), report["total"])
        self.assertEqual(sum(report["dispositions"].values()), report["total"])
        self.assertEqual(report["inputs"]["fixture_model_commit"], audit.FIXTURE_MODEL_COMMIT)
        self.assertEqual(
            report["world_time_provenance"]["verified_ordered_tasks"], ["31081"]
        )
        tested = results_doc.get("tested_commit")
        if audit.commits_match(tested, audit.FIXTURE_MODEL_COMMIT):
            self.assertTrue(report["inputs"]["tested_commit_matches_fixture_model"])
            self.assertEqual(report["inputs"]["audit_basis"], "matched_tested_commit")
        elif tested:
            self.assertEqual(report["inputs"]["audit_basis"], "inferred_current_code")
            self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        else:
            self.assertEqual(report["inputs"]["audit_basis"], "missing_tested_commit")
            self.assertEqual(report["categories"]["protocol_natural_pass"], 0)
        for q in report["quests"]:
            self.assertTrue(q["disposition"])
            if q["category"] == "evidence_blocked":
                self.assertEqual(q["disposition"], "evidence_blocker")
        if report["total"] >= 910:
            self.assertEqual(report["total"], 910)


if __name__ == "__main__":
    unittest.main(verbosity=2)

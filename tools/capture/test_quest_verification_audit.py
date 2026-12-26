#!/usr/bin/env python3
"""Tests for tools/capture/quest_verification_audit.py (standalone, no driver import)."""
from __future__ import annotations

import contextlib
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
            ]),
        ])
        catalog = {"server_stages": {"1006108": {"case_id": 1006, "clue_ids": []},
                                     "20061051": {"case_id": 2006, "clue_ids": [501, 502]}}}
        out = audit.audit_task_setup("1", data["tasks"], data["steps"], data["actions"], catalog, {})
        self.assertTrue(out["available"])
        self.assertIsNone(out["problem"])
        self.assertIsNone(out["conflict"])
        kinds = set(out["completion_fixture_kinds"])
        self.assertEqual(kinds, audit.COMPLETION_FIXTURE_KINDS)
        details = [(f["kind"], f["detail"]) for f in out["fixtures"]]
        self.assertIn(("pre_seeded_completed_task_type54", {"task_id": 900}), details)
        self.assertIn(("pre_finished_case_stage_type18", {"stage_id": 1006108, "unlocked_case": 1006}), details)
        self.assertIn(("pre_finished_case_stage_type36", {"unlocked_case": 2006, "stage_id": 20061051}), details)
        self.assertIn(("pre_seeded_inventory_type2_3", {"item_id": 1001, "count": 2}), details)
        self.assertIn(("pre_seeded_inventory_type2_3", {"item_id": 1002, "count": 1}), details)
        self.assertIn(("pre_seeded_team_level_type6", {"team_level": 42}), details)
        self.assertIn(("pre_seeded_letter_reply_type41", {"letter_id": 31150009, "option_id": 3}), details)
        self.assertIn(("pre_seeded_shop_purchase_type52", {"shop_id": "201"}), details)
        self.assertIn(("pre_seeded_world_time_type26", {"world_time": 1140}), details)
        self.assertIn(("pre_current_case_stage_type34", {"case_id": 2006, "stage_id": 20061051, "clues": [501, 502]}), details)
        self.assertEqual(
            [d for k, d in details if k == "pre_owned_clue_type17"],
            [{"clue_id": 77, "deduced": True}, {"clue_id": 88, "deduced": True}, {"clue_id": 99, "deduced": True}],
        )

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
        report = audit.verify_report(
            results_doc, compat_doc=compat_doc, tasks_doc=tasks_doc, catalog_doc=catalog_doc, npcs_doc=npcs_doc,
        )
        self.assertEqual(sum(report["categories"].values()), report["total"])
        self.assertTrue(report["integrity"]["ok"], report["integrity"]["errors"])
        self.assertEqual(len(report["quests"]), report["total"])
        self.assertEqual(sum(report["dispositions"].values()), report["total"])
        self.assertEqual(report["inputs"]["fixture_model_commit"], audit.FIXTURE_MODEL_COMMIT)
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

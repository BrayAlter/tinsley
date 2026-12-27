#!/usr/bin/env python3
"""Tests for tools/capture/check_encounter_coverage.py (offline, read-only)."""
import hashlib
import json
import subprocess
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SCRIPT = HERE / "check_encounter_coverage.py"
sys.path.insert(0, str(HERE))

import check_encounter_coverage as cov  # noqa: E402

DATA = ROOT / "data"


class EncounterCoverageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report, cls.errors = cov.build_report(DATA)
        cls.data = {p.name: cov.load_json(p) for p in (
            DATA / "battle_attributes.json",
            DATA / "tasks.json",
            DATA / "collection.json",
            DATA / "gameplay.json",
        )}

    def test_report_passes_without_errors(self):
        self.assertEqual(self.errors, [])
        self.assertTrue(self.report["ok"])

    def test_independent_missing_enumeration_uses_requested_minus_installed(self):
        req = {
            "206061": (34001, 34002, 34003),
            "11410901": (102,),
            "320000": (1106,),
        }
        self.assertEqual(cov.enumerate_missing(set(), req), [102, 1106, 34001, 34002, 34003])
        all_installed = {102, 1106, 34001, 34002, 34003, 42011}
        self.assertEqual(cov.enumerate_missing(all_installed, req), [])
        partial = all_installed - {1106}
        self.assertEqual(cov.enumerate_missing(partial, req), [1106])
        self.assertEqual(cov.enumerate_missing({102, 34001, 34002, 34003, 1106, 7}, req), [])

    def test_installed_rows_and_missing_rows_match_validated_disposition(self):
        enc = self.report["encounters"]
        self.assertEqual(enc["installed_rows"], 41)
        self.assertEqual(enc["installed_unique"], 41)
        self.assertTrue(enc["installed_matches_validated_set"])
        self.assertEqual(len(enc["promoted_rows_present"]), 12)
        self.assertEqual(enc["missing_rows_absent"], [102, 1106, 34001, 34002, 34003])
        self.assertEqual(enc["requested_union"], [102, 1106, 34001, 34002, 34003])
        self.assertEqual(enc["missing_enumeration"], [102, 1106, 34001, 34002, 34003])
        rows = self.data["battle_attributes.json"]["rows"]
        ids = {r["AttributeID"] for r in rows}
        self.assertEqual(len(rows), 41)
        self.assertEqual(len(ids), 41)
        for aid in (102, 1106, 34001, 34002, 34003):
            self.assertNotIn(aid, ids)
        self.assertIn(6, ids)  # 13th validated candidate already installed

    def test_exact_named_encounter_associations(self):
        enc = self.report["encounters"]
        self.assertEqual(
            enc["attr_to_encounter"],
            {
                "102": ["11410901"],
                "1106": ["320000"],
                "34001": ["206061"],
                "34002": ["206061"],
                "34003": ["206061"],
            },
        )
        by_id = {e["id"]: e for e in enc["named_encounters"]}
        self.assertEqual(set(by_id), {"206061", "11410901", "320000"})
        self.assertEqual(by_id["206061"]["required_attrs"], [34001, 34002, 34003])
        self.assertEqual(by_id["11410901"]["required_attrs"], [102])
        self.assertEqual(by_id["320000"]["required_attrs"], [1106])
        for e in by_id.values():
            self.assertTrue(e["anchor_ok"], e["id"])
            self.assertEqual(e["status"], "blocked_missing_rows")
            self.assertEqual(e["missing_attrs"], e["required_attrs"])
            self.assertEqual(e["covered_attrs"], [])

    def test_named_encounter_authored_anchors(self):
        g = self.data["gameplay.json"]["p_repeatabledungeonstable"]["rows"]
        row = g["206061"]
        self.assertEqual(row["DungeonTypeID"], 14)
        self.assertEqual(row["DungeonGroupID"], 20606)
        self.assertEqual(row["BattleID"], [91213902])
        self.assertEqual(row["MapID"], 100001004001)
        self.assertEqual(row["MonsterLevel"], 10)
        row = g["320000"]
        self.assertEqual(row["DungeonTypeID"], 18)
        self.assertEqual(row["DungeonGroupID"], 30002)
        self.assertEqual(row["BattleID"], [25001013, 25001014])
        self.assertEqual(row["MapID"], 203001001001)
        self.assertEqual(row["MonsterLevel"], 35)
        # 11410901 is a task-play custom-world battle, not a P stage row.
        self.assertNotIn("11410901", g)
        t = self.data["tasks.json"]
        act = t["actions"]["114109010000"]
        self.assertEqual(act["client_param1"], "11410901")
        self.assertEqual(act["target_type"], 49)
        self.assertIn("1141090100", t["tasks"]["11410901"]["steps"])

    def test_positive_control_and_inventory_only_gap(self):
        enc = self.report["encounters"]
        self.assertEqual(enc["positive_control"]["play_id"], 100017601)
        self.assertEqual(enc["positive_control"]["attr_ids"], [42011, 42012, 17, 15])
        self.assertEqual(enc["positive_control"]["missing"], [])
        inv = enc["candidate_inventory_only"]
        self.assertEqual(list(inv), ["33004"])
        self.assertFalse(inv["33004"]["installed"])
        self.assertEqual(inv["33004"]["documented_stage_touches"], 14)
        self.assertNotIn("33004", enc["attr_to_encounter"])

    def test_collection_exact_row_disposition(self):
        col = self.report["collection"]
        self.assertEqual(len(col["type27_actions"]), 13)
        self.assertEqual(len(col["type51_actions"]), 3)
        classes = col["type27_classes"]
        self.assertEqual(classes["p1_p2_fixed_drop"], ["3112201600", "4100400700", "8020500100"])
        self.assertEqual(classes["p2_empty"], ["90360200", "90360201", "90370100", "90390200"])
        self.assertEqual(
            classes["p1_zero_world_placement"],
            [f"6103990001{i:02d}" for i in range(6)],
        )
        self.assertEqual(
            [d["action"] for d in col["type51_details"]],
            ["8030500200", "8070103100", "8070700500"],
        )

    def test_collection_relations_and_static_placements(self):
        col = self.report["collection"]
        fixed = {d["action"]: d for d in col["type27_fixed_drop_details"]}
        self.assertEqual((int(fixed["3112201600"]["p2"]), fixed["3112201600"]["drop"]), (40057, 414057))
        self.assertEqual((int(fixed["4100400700"]["p2"]), fixed["4100400700"]["drop"]), (3002, 413010))
        self.assertEqual((int(fixed["8020500100"]["p2"]), fixed["8020500100"]["drop"]), (40076, 414076))
        self.assertEqual(fixed["4100400700"]["static_supported"], 148)
        self.assertEqual(fixed["3112201600"]["static_placements"], 0)
        self.assertEqual(fixed["8020500100"]["static_placements"], 0)

        empty = {d["action"]: d for d in col["type27_p2_empty_details"]}
        self.assertEqual((empty["90360200"]["template"], empty["90360200"]["drop"]), (40007, 414008))
        self.assertEqual((empty["90360201"]["template"], empty["90360201"]["drop"]), (40008, 414009))
        self.assertEqual((empty["90370100"]["template"], empty["90370100"]["drop"]), (40009, 414010))
        self.assertEqual((empty["90390200"]["template"], empty["90390200"]["drop"]), (40010, 414011))
        for d in empty.values():
            self.assertEqual(d["static_placements"], 0)

        placements = {d["placement"]: d for d in col["type27_world_placement_details"]}
        self.assertEqual(
            {k: v["unlock_param"] for k, v in placements.items()},
            {111661: 61260502, 111662: 61260502, 111663: 61260502,
             111664: 61260501, 111665: 61260501, 111666: 61260501},
        )
        for d in placements.values():
            self.assertEqual(d["template"], 202)
            self.assertEqual(d["template_supported"], 36)
            self.assertEqual(d["template_blocked"], 0)

        summary = col["placement_summary"]
        self.assertEqual({k: v["total"] for k, v in summary.items()},
                         {str(k): v for k, v in cov.EXPECTED_PLACEMENT_COUNTS.items()})
        for s in summary.values():
            self.assertEqual(s["blocked"], [])
        self.assertEqual(summary["202"]["unlock_types"], {0: 28, 1: 8})

    def test_static_placements_blocked_by_other_reason_than_task_spawn(self):
        col = self.report["collection"]
        other = col["static_placements_blocked_by_other_reason"]
        self.assertIn("4100400700", other)
        self.assertIn("610399000100..610399000105", other)
        self.assertIn("8030500200", other)
        self.assertIn("8070103100,8070700500", other)
        spawn = col["blocked_on_task_spawn"]
        self.assertIn("3112201600", spawn)
        self.assertIn("8020500100", spawn)
        self.assertIn("4100400700", spawn)

    def test_collection_authored_mapping_details(self):
        t = self.data["tasks.json"]
        w = self.data["collection.json"]["world"]
        for i, uid in enumerate(range(111661, 111667)):
            a = t["actions"][f"6103990001{i:02d}"]
            self.assertEqual(a["server_target_type"], 27)
            self.assertEqual(a["server_param1"], "0")
            self.assertEqual(int(a["server_param2"]), uid)
            self.assertEqual(w[str(uid)]["template"], 202)
            self.assertEqual(w[str(uid)]["unlock_type"], 1)
        for aid, p1 in (("8030500200", 20002), ("8070103100", 20003), ("8070700500", 20003)):
            a = t["actions"][aid]
            self.assertEqual(a["server_target_type"], 51)
            self.assertEqual(int(a["server_param1"]), p1)
            self.assertEqual(a["server_param2"], "")


class CliTests(unittest.TestCase):
    def test_cli_runs_clean_and_leaves_data_unchanged(self):
        watched = [
            DATA / "battle_attributes.json",
            DATA / "tasks.json",
            DATA / "collection.json",
            DATA / "gameplay.json",
            DATA / "drops.json",
            DATA / "patrol_monsters.json",
        ]
        before = {p: hashlib.sha256(p.read_bytes()).hexdigest() for p in watched}
        proc = subprocess.run(
            [sys.executable, str(SCRIPT)],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        self.assertIn("PASS: encounter/collection coverage matches validated disposition", proc.stdout)
        self.assertIn("missing_enumeration=[102, 1106, 34001, 34002, 34003]", proc.stdout)
        self.assertIn("currently-supported static placement blocked by a different reason than task spawn:", proc.stdout)
        after = {p: hashlib.sha256(p.read_bytes()).hexdigest() for p in watched}
        self.assertEqual(before, after)

    def test_cli_json_mode(self):
        proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--json"],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        payload = json.loads(proc.stdout)
        self.assertEqual(payload["errors"], [])
        self.assertTrue(payload["report"]["ok"])
        self.assertEqual(
            payload["report"]["encounters"]["missing_enumeration"],
            [102, 1106, 34001, 34002, 34003],
        )

    def test_missing_data_dir_fails(self):
        proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--data-dir", str(DATA / "__does_not_exist__")],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing input", proc.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)

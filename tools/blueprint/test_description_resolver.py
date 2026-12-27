#!/usr/bin/env python3
"""Unit and artifact regression tests for the centralized description resolver."""
from __future__ import annotations

import json
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "blueprint"))
import extract_entities as ee  # noqa: E402

ENTITIES = ROOT / "data" / "blueprint" / "entities.json"


class ResolverTests(unittest.TestCase):
    def test_plural_singular_and_plural(self):
        tpl = "Grants {0} {0}|plural(one=stack,other=stacks) of Focus."
        self.assertEqual(ee.resolve_description(tpl, ["1"])[:2], ("Grants 1 stack of Focus.", "resolved"))
        self.assertEqual(ee.resolve_description(tpl, ["3"])[:2], ("Grants 3 stacks of Focus.", "resolved"))
        self.assertEqual(ee.resolve_description(tpl, ["0"])[:2], ("Grants 0 stacks of Focus.", "resolved"))

    def test_rejects_percent_param_for_seconds_and_double_percent(self):
        tpl = "Lasts {0}s and increases Ignis DMG by {1}%."
        self.assertEqual(ee.resolve_description(tpl, ["15", "24"])[:2], ("Lasts 15s and increases Ignis DMG by 24%.", "resolved"))
        res, status, issues = ee.resolve_description(tpl, ["80%", "100%"])
        self.assertIsNone(res)
        self.assertEqual(status, "invalid_params")
        self.assertTrue(any("duration_unit_conflict" in i for i in issues))
        self.assertTrue(any("percent_unit_conflict" in i for i in issues))

    def test_missing_params_stay_unresolved(self):
        res, status, issues = ee.resolve_description("Lasts {0}s for {1} stacks.", ["10"])
        self.assertIsNone(res)
        self.assertEqual(status, "unresolved_params")
        self.assertIn("missing_param:1", issues)

    def test_non_numeric_plural_count_is_invalid(self):
        res, status, _ = ee.resolve_description("{0} {0}|plural(one=stack,other=stacks)", ["10%"])
        self.assertIsNone(res)
        self.assertEqual(status, "invalid_params")


class ArtifactRegressionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads(ENTITIES.read_text(encoding="utf-8"))
        cls.raw = cls.data["raw_records"]
        cls.entities = {e["id"]: e for e in cls.data["entities"]}

    def test_cinderella_lv60_uses_sibling_consensus_not_malformed_fallback(self):
        lv1 = self.raw["72500017"]
        lv60 = self.raw["72805175"]
        self.assertEqual(lv1["description_status"], "resolved")
        self.assertEqual(lv60["description_status"], "resolved")
        self.assertEqual(lv60["description_params_source"], "sibling_consensus")
        self.assertEqual(lv60["description_params"], ["15", "24"])
        self.assertEqual(lv60["description_resolved"], lv1["description_resolved"])
        self.assertIn("15s", lv60["description_resolved"])
        self.assertIn("24%", lv60["description_resolved"])
        self.assertNotIn("80%s", lv60["description_resolved"])
        self.assertNotIn("%%", lv60["description_resolved"])
        rejected = lv60["description_resolution"]["fallback_rejected"]
        self.assertEqual(rejected["params"], ["80%", "100%", "1%", "0.8%", "40%", "4"])
        self.assertIn("duration_unit_conflict", " ".join(rejected["issues"]))

    def test_seance_whispers_set_piece_effect_consistency(self):
        s = self.entities["implement-set:12"]
        self.assertEqual(s["set_effect"]["status"], "resolved")
        self.assertEqual(s["set_effect"]["params"], ["125", "20.2", "50"])
        self.assertIn("20.2%", s["summary"])
        self.assertNotIn("28.8", s["summary"])
        conflict_ids = {c["item_id"] for c in s["set_effect"]["conflicts"]}
        self.assertEqual(conflict_ids, {"72000012", "72600012", "72700012", "72800012"})
        self.assertIn("20.2%", self.raw["71705124"]["description_resolved"])
        self.assertNotIn("28.8", self.raw["71705124"]["description_resolved"])

    def test_seance_set_artwork_uses_member_equipment(self):
        s = self.entities["implement-set:12"]
        self.assertEqual(s["icon"], "T_ItemLarge_Equipment_71201121.png")
        self.assertNotEqual(s["icon"], "icon_equipment_72605125.png")
        names = [m["name"] for m in s["member_artwork"]]
        self.assertEqual(names, ['"Save Me!"', '"Where... Am I...?"', '"Judgement Awaits."', '"Forgive Me..."'])
        self.assertEqual(s["rarity_range"], [1, 5])

    def test_catalog_has_no_raw_localization_or_malformed_units_in_resolved_text(self):
        malformed = []
        for iid, r in self.raw.items():
            t = r.get("description_resolved") or ""
            if "|plural(" in t or "%%" in t or "%s" in t or "{" in t and any(ch.isdigit() for ch in t):
                if t and ("|plural(" in t or "%%" in t or "%s" in t):
                    malformed.append((iid, t))
        self.assertEqual(malformed, [])
        for iid in ("21501011", "72705165", "72805175", "72805225", "71201081"):
            r = self.raw[iid]
            self.assertIn(r["description_status"], ("resolved", "invalid_params", "unresolved_params"))
            if r["description_status"] != "resolved":
                self.assertIsNone(r["description_resolved"])

    def test_plural_resolution_examples(self):
        self.assertIn("1 stack of Lightning", self.raw["71201081"]["description_resolved"])
        self.assertNotIn("plural(", self.raw["71201081"]["description_resolved"])
        self.assertNotIn("|", self.raw["72000009"]["description_resolved"])


if __name__ == "__main__":
    unittest.main()

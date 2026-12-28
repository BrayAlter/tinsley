#!/usr/bin/env python3
"""Deterministic unit tests for tools/migration/rehearse_g4_import.py.

These tests never read repository data/, the local secrets file or any
database.  Synthetic fixtures are built under temporary directories only.
"""
from __future__ import annotations

import copy
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

MIGRATION_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(MIGRATION_DIR))

import g3_envelope as g3  # noqa: E402
import rehearse_g4_import as r  # noqa: E402


RUNTIME_PROGRESSION_KEYS = frozenset(
    {
        "migrated", "recovered_creation_reward", "tutorial_gacha_reconciled",
        "wallet", "chars", "team_level", "team_exp", "pending_team_exp",
        "claimed_levels", "side_tasks", "accepted_tasks", "completed_tasks",
        "task_finish_claimed", "task_rewards_claimed", "motives", "equipment",
        "next_motive_id", "next_equip_id", "profile", "activity", "shop_counts",
        "shop_purchases", "observe_collection", "expose_counts",
        "urban_memory_exp", "urban_memory_level", "wind_roads", "world_time",
        "world_weather", "world_time_locked", "world_time_anchor_ms", "stamina",
        "stamina_fulltime_ms", "buffs", "letters_read", "letters_replied",
        "letters_rewarded", "exchanges_done", "blind_draws", "red_points",
        "client_accept_conds", "unlock_notified", "tracked_tasks", "world_level",
        "world_level_max", "dungeon", "guide_reads", "gm_seq", "patrol_kills",
    }
)


class DatabaseTargetPolicyTests(unittest.TestCase):
    def test_accepts_safe_disposable_names(self):
        r.validate_database_target("tinsley_g4_rehearsal")
        r.validate_database_target("tinsley_g4_rehearsal_extra", recreate_existing=True)
        r.validate_database_target("tinsley_g4_rehearsal", recreate_existing=True)
        r.validate_database_target("some_new_db", recreate_existing=False)

    def test_rejects_invalid_and_reserved_names(self):
        for bad in ("", "bad-name", "x;drop", "a" * 64):
            with self.assertRaises(r.Refusal):
                r.validate_database_target(bad)
        for reserved in ("tinsley_dev", "postgres", "template0", "template1"):
            with self.assertRaises(r.Refusal):
                r.validate_database_target(reserved)
            with self.assertRaises(r.Refusal):
                r.validate_database_target(reserved, recreate_existing=True)

    def test_recreate_existing_only_for_rehearsal_prefix(self):
        with self.assertRaises(r.Refusal):
            r.validate_database_target("tinsley_g4_other", recreate_existing=True)
        with self.assertRaises(r.Refusal):
            r.validate_database_target("tinsley_dev", recreate_existing=True)
        r.validate_database_target("tinsley_g4_other", recreate_existing=False)

    def test_drop_sql_guard_and_force_clause(self):
        self.assertEqual(
            r.drop_database_force_sql("tinsley_g4_rehearsal"),
            'DROP DATABASE IF EXISTS "tinsley_g4_rehearsal" WITH (FORCE);',
        )
        self.assertEqual(
            r.drop_database_force_sql("tinsley_g4_rehearsal_2"),
            'DROP DATABASE IF EXISTS "tinsley_g4_rehearsal_2" WITH (FORCE);',
        )
        for bad in (
            "tinsley_dev", "postgres", "tinsley_g4_other",
            'tinsley_g4_rehearsal"; DROP TABLE x; --',
        ):
            with self.assertRaises(r.Refusal):
                r.drop_database_force_sql(bad)

    def test_parser_recreate_flag(self):
        ap = r.build_parser()
        self.assertFalse(ap.parse_args([]).recreate_existing)
        args = ap.parse_args(["--recreate-existing", "--database", "tinsley_g4_rehearsal"])
        self.assertTrue(args.recreate_existing)
        self.assertEqual(args.database, "tinsley_g4_rehearsal")


class ScratchNameTests(unittest.TestCase):
    def test_scratch_names_unique_per_run_and_policy_shaped(self):
        drill, restore = r.scratch_names("deadbeef")
        self.assertEqual(drill, "tinsley_g2_restore_g4_deadbeef")
        self.assertEqual(restore, "tinsley_g4_restore_deadbeef")
        self.assertRegex(drill, r"^tinsley_g2_restore_[a-z0-9_]{1,40}$")
        self.assertRegex(restore, r"^[A-Za-z0-9_]{1,63}$")
        self.assertNotEqual((drill, restore), r.scratch_names("feedface"))

    def test_scratch_names_reject_bad_tokens(self):
        for bad in ("", "abc", "UPPER123", "deadbeefx", "deadbeef!", "g" * 8):
            with self.assertRaises(r.RehearsalError):
                r.scratch_names(bad)


class LoginLogMarkerTests(unittest.TestCase):
    def test_requires_runtime_prepended_roster_and_runtime_fields(self):
        log = (
            "2026 INFO gateway: #2 account 'synth_alpha' progress loaded: "
            "named=true gender=1 map=11001 task=Some((1001, 1))\n"
            "2026 INFO gateway: #2 account 'synth_alpha' progression loaded: "
            "wallet1=500 chars=3 motives=1 equipment=1 roster=[1002, 1001, 1006]\n"
        )
        markers = r.login_log_markers(log)
        self.assertTrue(all(markers.values()), markers)

        stale = log.replace("roster=[1002, 1001, 1006]", "roster=[1001, 1006]")
        stale_markers = r.login_log_markers(stale)
        self.assertFalse(stale_markers["progression_roster_match"])
        self.assertFalse(stale_markers["progression_loaded_values_roster_match"])
        self.assertFalse(all(stale_markers.values()))

    def test_old_fixture_shape_markers_fail(self):
        log = (
            "progress loaded: named=true gender=1 map=11001\n"
            "progression loaded: wallet1=500 chars=3 motives=0 equipment=0 "
            "roster=[1002, 1001, 1006]\n"
        )
        markers = r.login_log_markers(log)
        self.assertTrue(markers["progression_roster_match"])
        self.assertFalse(markers["progression_motives_equipment_match"])
        self.assertFalse(markers["progression_loaded_values_roster_match"])


class SyntheticFixtureTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="g4-rehearse-test-")
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)

    def test_fixtures_are_runtime_shaped(self):
        fixtures = r.synthetic_fixture_files()
        prog = fixtures["prog_synth_alpha.json"]
        self.assertEqual(
            set(prog) - RUNTIME_PROGRESSION_KEYS,
            {"side_extension"},
            "only the deliberate unknown key should be outside runtime State",
        )
        self.assertEqual(prog["side_extension"], {"x": 1})
        self.assertEqual(
            prog["profile"],
            {"head_icon_id": 7, "introduction": "Alpha", "display_chars": [7362406472674001001]},
        )
        self.assertEqual(prog["activity"], {"claimed": [1]})
        self.assertEqual(prog["shop_counts"], {"1": {"period": "daily", "count": 2}})
        self.assertEqual(
            prog["red_points"],
            {
                "read": [1], "static_read": [2], "dynamic_read": [[1, 2]],
                "new_items": [3], "new_chars": [7362406472674001001],
            },
        )
        self.assertEqual(
            prog["patrol_kills"],
            [{"monster_id": 4201104, "killed_at_ms": 1000}],
        )
        self.assertEqual(fixtures["progress_synth_alpha_chars.json"], [1001, 1006])
        for inst, char in prog["chars"].items():
            self.assertRegex(inst, r"^7362406472674\d{6}$")
            self.assertEqual(
                set(char),
                {"level", "exp", "break_level", "claimed_break_lvs", "motive_uniq_id", "skin_id"},
            )
        team = fixtures["progress_synth_alpha_team.json"]
        self.assertEqual(team["slot"], 1)
        self.assertEqual(len(team["members"]), 2)
        self.assertEqual(len(team["members"][0]), 3)
        self.assertEqual(len(team["members"][1]), 2)
        for motive in prog["motives"].values():
            self.assertEqual(
                set(motive),
                {"uniq_id", "motive_id", "level", "exp", "refine", "break_level", "lock_state"},
            )
        for equip in prog["equipment"].values():
            self.assertEqual(
                set(equip),
                {"uid", "tid", "owner_uid", "refine", "enchant_slots", "is_lock"},
            )

    def test_build_synthetic_envelopes_projection_and_overflow_doc(self):
        syn = r.build_synthetic_envelopes(self.root / "evidence")
        counts = syn["manifest"]["counts"]
        self.assertEqual(counts["accounts_total"], 3)
        self.assertEqual(counts["envelopes_written"], 2)
        self.assertEqual(counts["protected_holds"], 1)
        self.assertEqual(counts["unowned_records"], 4)
        alpha = json.loads(
            (syn["build_dir"] / "envelopes" / "synth_alpha.json").read_text(encoding="utf-8")
        )
        self.assertEqual(alpha["roster"], [1001, 1006])
        self.assertEqual(alpha["progression"]["side_extension"], {"x": 1})
        self.assertEqual(alpha["progression"]["profile"], {"head_icon_id": 7, "introduction": "Alpha", "display_chars": [7362406472674001001]})
        self.assertEqual(alpha["documents"]["events"], 7)

        signed = r.project_envelope(alpha)
        docs = {d["domain"]: d for d in signed["account_documents"]}
        self.assertIn("progression.overflow", docs)
        self.assertEqual(docs["progression.overflow"]["doc"], {"fields": {"side_extension": {"x": 1}}})
        self.assertEqual(docs["progression.meta"]["doc"]["present_keys"], sorted(alpha["progression"].keys()))
        self.assertEqual(docs["progression.profile"]["doc"], alpha["progression"]["profile"])
        self.assertEqual(
            signed["account_roster"],
            [{"position": 0, "char_id": 1001}, {"position": 1, "char_id": 1006}],
        )
        self.assertEqual(
            signed["wallets"],
            [{"money_type": 1, "amount": 500}, {"money_type": 2, "amount": 12}],
        )
        self.assertEqual(len(signed["unique_items"]), 2)
        self.assertEqual(signed["_doc_split"], {"progression_documents": 12, "helper_documents": 11})

    def test_reconcile_accepts_exact_projection_and_detects_mutation(self):
        syn = r.build_synthetic_envelopes(self.root / "evidence")
        alpha = json.loads(
            (syn["build_dir"] / "envelopes" / "synth_alpha.json").read_text(encoding="utf-8")
        )
        env_sha = g3.envelope_sha256(alpha)
        run_id = g3._deterministic_run_id("synth_alpha", env_sha)
        signed = r.project_envelope(alpha)
        actual = {table: copy.deepcopy(signed[table]) for table in r.STATE_QUERY_TABLES}
        actual["accounts"] = {
            **copy.deepcopy(signed["accounts"]),
            "state_rev": 1,
            "status": "active",
            "existing_account": True,
            "username_norm": "synth_alpha",
            "role_id": <ROLE_ID_REDACTED>,
        }
        actual["legacy_import_log"] = [
            {
                "domain": "account_state",
                "legacy_key": "envelope",
                "source_file": "envelopes/synth_alpha.json",
                "source_sha256": env_sha,
                "source_record_hash": env_sha,
                "outcome": "imported",
                "detail": None,
                "import_run": run_id,
            }
        ]
        recon = r.reconcile_account(
            alpha, actual, import_run=run_id, envelope_sha256=env_sha
        )
        self.assertTrue(recon["ok"], [t for t, v in recon["tables"].items() if not v["match"]])
        self.assertTrue(recon["domains"]["documents"]["match"])
        self.assertEqual(recon["domains"]["documents"]["progression_documents"], 12)
        self.assertEqual(recon["domains"]["documents"]["helper_documents"], 11)
        self.assertTrue(recon["provenance"]["source_record_hash_matches_canonical_envelope_sha256"])

        mutated = copy.deepcopy(actual)
        mutated["wallets"][0]["amount"] = 499
        bad = r.reconcile_account(
            alpha, mutated, import_run=run_id, envelope_sha256=env_sha
        )
        self.assertFalse(bad["ok"])
        self.assertFalse(bad["domains"]["progression"]["match"])

        missing_overflow = copy.deepcopy(actual)
        missing_overflow["account_documents"] = [
            d for d in missing_overflow["account_documents"]
            if d["domain"] != "progression.overflow"
        ]
        bad_doc = r.reconcile_account(
            alpha, missing_overflow, import_run=run_id, envelope_sha256=env_sha
        )
        self.assertFalse(bad_doc["ok"])
        self.assertFalse(bad_doc["domains"]["documents"]["match"])


class StateChangeSummaryTests(unittest.TestCase):
    @staticmethod
    def _doc(domain: str, doc, rev: int = 1):
        return {"domain": domain, "doc_schema": 1, "doc_rev": rev, "doc": doc}

    def _state(self):
        state = {
            "accounts": {
                "state_rev": 1, "next_motive_id": 8100000000000000010,
                "next_equip_id": 9100000000000000010, "role_id": <ROLE_ID_REDACTED>,
                "status": "active", "existing_account": True, "username_norm": "synth_alpha",
            },
            "account_documents": [
                self._doc("progression.overflow", {"fields": {"side_extension": {"x": 1}}}),
                self._doc("progression.profile", {"head_icon_id": 7}),
                self._doc("progression.meta", {"present_keys": ["profile", "side_extension"]}),
            ],
            "legacy_import_log": [],
        }
        for table in r.STATE_QUERY_TABLES:
            state.setdefault(table, None)
        return state

    def test_overflow_loss_and_document_rewrites_are_captured(self):
        before = self._state()
        after = copy.deepcopy(before)
        after["accounts"]["state_rev"] = 2
        after["accounts"]["next_motive_id"] = 5
        after["account_documents"] = [
            self._doc("progression.profile", {"head_icon_id": 7, "title_id": 0}, rev=2),
            self._doc("progression.meta", {"present_keys": ["profile"]}, rev=2),
            self._doc("progression.gacha", {}, rev=1),
        ]
        diff = r.summarize_state_changes(before, after)
        self.assertFalse(diff["state_equal"])
        self.assertFalse(diff["progression_overflow_retained"])
        self.assertTrue(diff["progression_overflow_loss_observed"])
        self.assertEqual(diff["progression_overflow_fields_lost"], ["side_extension"])
        self.assertEqual(diff["progression_overflow_preserved_fields"], [])
        self.assertFalse(diff["progression_overflow_side_extension_present"])
        self.assertEqual(diff["progression_overflow_before"], {"fields": {"side_extension": {"x": 1}}})
        self.assertIsNone(diff["progression_overflow_after"])
        self.assertEqual(diff["documents_removed"], ["progression.overflow"])
        self.assertEqual(diff["documents_added"], ["progression.gacha"])
        self.assertEqual(diff["documents_changed"], ["progression.meta", "progression.profile"])
        self.assertIn("accounts", diff["tables_changed"])
        self.assertTrue(any("state_rev" in d for d in diff["tables_changed"]["accounts"]))

    def test_preserved_overflow_fields_are_not_reported_as_loss(self):
        before = self._state()
        after = copy.deepcopy(before)
        after["accounts"]["state_rev"] = 2
        for doc in after["account_documents"]:
            if doc["domain"] == "progression.overflow":
                doc["doc_rev"] = 2
            elif doc["domain"] == "progression.profile":
                doc["doc"]["head_icon_id"] = 9
                doc["doc_rev"] = 2
        diff = r.summarize_state_changes(before, after)
        self.assertTrue(diff["progression_overflow_retained"])
        self.assertFalse(diff["progression_overflow_loss_observed"])
        self.assertEqual(diff["progression_overflow_fields_lost"], [])
        self.assertEqual(diff["progression_overflow_preserved_fields"], ["side_extension"])
        self.assertTrue(diff["progression_overflow_side_extension_present"])
        self.assertEqual(
            diff["progression_overflow_after"],
            {"fields": {"side_extension": {"x": 1}}},
        )
        self.assertEqual(diff["documents_removed"], [])
        self.assertEqual(diff["documents_added"], [])
        self.assertEqual(diff["documents_changed"], ["progression.profile"])
        self.assertEqual(diff["documents_doc_rev_changed_only"], ["progression.overflow"])

    def test_changed_overflow_value_is_not_reported_as_preserved(self):
        before = self._state()
        after = copy.deepcopy(before)
        for doc in after["account_documents"]:
            if doc["domain"] == "progression.overflow":
                doc["doc"] = {"fields": {"side_extension": {"x": 2}}}
        diff = r.summarize_state_changes(before, after)
        self.assertFalse(diff["progression_overflow_retained"])
        self.assertTrue(diff["progression_overflow_loss_observed"])
        self.assertEqual(diff["progression_overflow_fields_lost"], [])
        self.assertEqual(diff["progression_overflow_preserved_fields"], ["side_extension"])
        self.assertTrue(diff["progression_overflow_side_extension_present"])

    def test_progression_meta_present_keys_extracted(self):
        state = self._state()
        self.assertEqual(
            r.progression_meta_present_keys(state),
            ["profile", "side_extension"],
        )
        state["account_documents"] = [
            d for d in state["account_documents"] if d["domain"] != "progression.meta"
        ]
        self.assertIsNone(r.progression_meta_present_keys(state))

    def test_noop_and_doc_rev_only_changes(self):
        before = self._state()
        noop = r.summarize_state_changes(before, copy.deepcopy(before))
        self.assertTrue(noop["state_equal"])
        self.assertFalse(noop["progression_overflow_loss_observed"])
        self.assertEqual(noop["documents_removed"], [])
        self.assertEqual(noop["documents_added"], [])
        self.assertEqual(noop["documents_changed"], [])

        after = copy.deepcopy(before)
        after["account_documents"][1]["doc_rev"] = 2
        rev_only = r.summarize_state_changes(before, after)
        self.assertEqual(rev_only["documents_doc_rev_changed_only"], ["progression.profile"])
        self.assertEqual(rev_only["documents_changed"], [])
        self.assertFalse(rev_only["progression_overflow_loss_observed"])


class EvidenceAndIdsTests(unittest.TestCase):
    def test_clean_evidence_outputs_removes_only_owned_outputs(self):
        with tempfile.TemporaryDirectory(prefix="g4-evidence-test-") as tmp:
            root = Path(tmp)
            for rel in ("logs/a.log", "synthetic/x.json", "restore/r.json"):
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("x", encoding="utf-8")
            (root / "rehearsal-report.json").write_text("{}", encoding="utf-8")
            (root / "rehearsal-summary.txt").write_text("x", encoding="utf-8")
            (root / "keep.txt").write_text("keep", encoding="utf-8")
            r.clean_evidence_outputs(root)
            self.assertFalse((root / "logs").exists())
            self.assertFalse((root / "synthetic").exists())
            self.assertFalse((root / "restore").exists())
            self.assertFalse((root / "rehearsal-report.json").exists())
            self.assertFalse((root / "rehearsal-summary.txt").exists())
            self.assertEqual((root / "keep.txt").read_text(encoding="utf-8"), "keep")

    def test_deterministic_ids_are_stable_uuids(self):
        uuid_re = r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
        a1 = r.deterministic_account_id("synth_alpha")
        a2 = r.deterministic_account_id("synth_alpha")
        b = r.deterministic_account_id("synth_beta")
        self.assertRegex(a1, uuid_re)
        self.assertEqual(a1, a2)
        self.assertNotEqual(a1, b)
        r1 = r.deterministic_injected_run_id("synth_beta", "0" * 64)
        r2 = r.deterministic_injected_run_id("synth_beta", "0" * 64)
        self.assertRegex(r1, uuid_re)
        self.assertEqual(r1, r2)
        self.assertNotEqual(r1, a1)

    def test_deep_diff_bool_and_list_handling(self):
        self.assertEqual(r.deep_diff({"a": True}, {"a": True}), [])
        self.assertTrue(r.deep_diff({"a": True}, {"a": 1}))
        self.assertTrue(r.deep_diff([1, 2], [1, 2, 3]))


if __name__ == "__main__":
    unittest.main()

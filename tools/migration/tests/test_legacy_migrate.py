#!/usr/bin/env python3
"""Synthetic-fixture tests for tools/migration/legacy_migrate.py.

No test reads or writes the repository data/ directory.  Every fixture is
created under a temporary directory and every output directory is a sibling of
the fixture data directory.
"""
from __future__ import annotations

import contextlib
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

MIGRATION_DIR = Path(__file__).resolve().parents[1]
WORKSPACE = MIGRATION_DIR.parents[1]
sys.path.insert(0, str(MIGRATION_DIR))

import legacy_migrate as lm  # noqa: E402


def _sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot_tree(root: Path) -> dict[str, tuple[str, int]]:
    out: dict[str, tuple[str, int]] = {}
    for p in sorted(root.rglob("*")):
        if p.is_file():
            st = p.stat()
            out[p.relative_to(root).as_posix()] = (_sha(p), st.st_mtime_ns)
    return out


def prog_doc(**overrides):
    d = {
        "migrated": 2,
        "recovered_creation_reward": False,
        "tutorial_gacha_reconciled": False,
        "wallet": {"1": 100},
        "team_level": 1,
        "world_level": 1,
    }
    d.update(overrides)
    return d


def progress_doc(account: str, **overrides):
    d = {
        "role_id": lm.role_id_for(account),
        "gender": 1,
        "role_name": "Role",
        "second_role_name": "Second",
        "named": True,
        "map_id": 100001001001,
        "task": None,
        "items": [[1, 2]],
    }
    d.update(overrides)
    return d


def mail_doc(**overrides):
    d = {"claimed": [], "deleted": [], "delivered": [1, 2]}
    d.update(overrides)
    return d


def ach_doc(**overrides):
    d = {
        "claimed": [],
        "claimed_groups": [],
        "completed": [],
        "finish_time": {},
        "progress": {},
    }
    d.update(overrides)
    return d


def team_doc(inst: int, char: int = 1001, **overrides):
    d = {"members": [[inst, char]], "slot": 1}
    d.update(overrides)
    return d


class FixtureCase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.data = self.root / "data"
        self.data.mkdir()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def write_text(self, rel: str, text: str) -> Path:
        p = self.data / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8", newline="\n")
        return p

    def write_json(self, rel: str, obj) -> Path:
        return self.write_text(rel, json.dumps(obj, sort_keys=True))

    def scan(self, **kwargs):
        return lm.scan_data(self.data, **kwargs)

    def report(self, **kwargs):
        scan = self.scan(**kwargs)
        return lm.build_report(scan, "dry-run", self.data), scan

    def entry(self, report, path):
        return next(e for e in report["files"] if e["path"] == path)

    def account(self, report, token):
        return next(a for a in report["accounts"] if a["account_key"] == token)

    def run_main(self, argv: list[str]) -> tuple[int, str]:
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = lm.main(argv)
        return rc, buf.getvalue()


class FullCorpusCase(FixtureCase):
    def setUp(self) -> None:
        super().setUp()
        self.write_json("prog_alice.json", prog_doc())
        self.write_json("progress_alice.json", progress_doc("alice"))
        self.write_json("progress_alice_chars.json", [1001, 1006])
        self.write_json("progress_alice_team.json", team_doc(73624064726741249))
        self.write_json("mail_alice.json", mail_doc())
        self.write_json("ach_alice.json", ach_doc(claimed_groups=[], finish_time={}))
        self.write_text("prog_alice.json.bak", json.dumps(prog_doc()))
        self.write_text("prog_tester5.json", json.dumps(prog_doc()))
        self.write_text("prog_tester5.json.pre_talent_reconcile", json.dumps(prog_doc()))
        self.write_json("prog_qa_bob.json", prog_doc())
        self.write_json("progress_qa_bob.json", progress_doc("qa_bob"))
        self.write_json("mail_qa_bob.json", mail_doc())
        # Authored datasets, including a file whose name is also a save-family
        # prefix (newbie.json) and a sensitive pak key file.
        for name in (
            "tasks.json",
            "gameplay.json",
            "progression.json",
            "items.json",
            "drops.json",
            "gacha_rules.json",
            "collection.json",
            "newbie.json",
            "pak_keys.json",
        ):
            self.write_text(name, "{}")
        self.write_text("replay_report.json", "{}")
        # Empty-token unowned records (real progress in the actual corpus).
        self.write_json("prog_.json", prog_doc(migrated=0))
        self.write_json("progress.json", progress_doc(""))
        self.write_json("ach_.json", ach_doc())
        self.write_json("newbie_.json", {"newbies": {}, "stages": {}})
        self.write_text("unknown_new.json", "{}")
        self.write_text("txn_dave_finalize.json", "{}")
        self.write_text("battle_attributes.json.bak", "{}")
        self.write_text("battle_attributes.json.bak_rows", "{}")
        self.write_text("root.jsonl", "{}\n")
        self.write_text("logs/run.log", "log\n")
        self.write_text("blueprint/state.json", "{}")
        self.write_text("blueprint/mail.json", "{}")
        self.write_text("checkpoints/cp1/manifest.json", "{}")


class TestClassification(FullCorpusCase):
    def test_all_top_level_classes(self):
        report, _ = self.report()
        expected = {
            "prog_alice.json": "account_save",
            "progress_alice.json": "account_save",
            "progress_alice_chars.json": "account_save",
            "progress_alice_team.json": "account_save",
            "mail_alice.json": "account_save",
            "ach_alice.json": "account_save",
            "prog_qa_bob.json": "fixture_save",
            "progress_qa_bob.json": "fixture_save",
            "mail_qa_bob.json": "fixture_save",
            "tasks.json": "static_authored_dataset",
            "newbie.json": "static_authored_dataset",
            "pak_keys.json": "static_authored_dataset",
            "replay_report.json": "logs_captures_artifacts",
            "prog_.json": "unowned_record",
            "progress.json": "unowned_record",
            "ach_.json": "unowned_record",
            "newbie_.json": "unowned_record",
            "unknown_new.json": "unknown_json",
            "txn_dave_finalize.json": "journal_pending",
            "prog_alice.json.bak": "backup",
            "prog_tester5.json.pre_talent_reconcile": "backup",
            "battle_attributes.json.bak": "backup",
            "battle_attributes.json.bak_rows": "backup",
            "root.jsonl": "logs_captures_artifacts",
            "logs/run.log": "logs_captures_artifacts",
            "blueprint/state.json": "blueprint_admin_state",
            "checkpoints/cp1/manifest.json": "logs_captures_artifacts",
        }
        for path, cls in expected.items():
            e = self.entry(report, path)
            self.assertEqual(e["class"], cls, path)
        self.assertEqual(self.entry(report, "replay_report.json")["subtype"], "replay_report_artifact")
        self.assertEqual(self.entry(report, "prog_tester5.json.pre_talent_reconcile")["subtype"], "pre_edit_backup")
        self.assertEqual(self.entry(report, "prog_alice.json.bak")["subtype"], "save_backup")
        self.assertEqual(self.entry(report, "battle_attributes.json.bak")["subtype"], "dataset_backup")
        self.assertEqual(self.entry(report, "battle_attributes.json.bak_rows")["subtype"], "dataset_backup")
        self.assertEqual(self.entry(report, "prog_alice.json")["sha256"], _sha(self.data / "prog_alice.json"))
        self.assertTrue(self.entry(report, "pak_keys.json")["sensitive_path"])

    def test_not_all_top_level_json_are_player_saves(self):
        report, _ = self.report()
        mem = report["counts"]["top_level_json_membership"]
        self.assertTrue(mem["sum_equals_total"])
        self.assertFalse(mem["is_all_top_level_json_player_saves"])
        self.assertEqual(mem["total_json"], report["counts"]["top_level"]["json"])
        self.assertGreater(mem["static_authored_dataset_json"], 0)
        self.assertGreater(mem["unowned_empty_token_json"], 0)
        self.assertEqual(mem["unknown_json"], 1)
        self.assertEqual(mem["account_owned_save_json"], 7)  # alice 6 + protected tester5
        self.assertEqual(mem["fixture_synthetic_save_json"], 3)
        self.assertEqual(mem["artifact_json"], 1)
        # Backups are not counted as saves and not part of top-level *.json.
        self.assertEqual(report["counts"]["top_level"]["json_bak"], 2)
        self.assertEqual(report["counts"]["backups"]["top_level"], 4)
        self.assertEqual(report["counts"]["by_class"]["backup"], 4)
        self.assertTrue(report["reconciliation"]["ok"])

    def test_authored_allowlist_extra_and_reject(self):
        self.write_text("custom_catalog.json", "{}")
        scan = self.scan()
        e = next(x for x in scan["entries"] if x["path"] == "custom_catalog.json")
        self.assertEqual(e["class"], "unknown_json")
        self.assertTrue(e["blocking"])
        scan2 = self.scan(
            extra_allowlist=frozenset({"custom_catalog.json"}),
            reject_names=frozenset({"tasks.json"}),
        )
        e2 = next(x for x in scan2["entries"] if x["path"] == "custom_catalog.json")
        self.assertEqual(e2["class"], "static_authored_dataset")
        self.assertFalse(e2["blocking"])
        tasks = next(x for x in scan2["entries"] if x["path"] == "tasks.json")
        self.assertEqual(tasks["class"], "unknown_json")
        self.assertIn("rejected_by_operator", [q["class"] for q in tasks["quarantine_classes"]])

    def test_empty_token_records_block_and_create_no_account(self):
        report, _ = self.report()
        tokens = [a["account_key"] for a in report["accounts"]]
        self.assertNotIn("", tokens)
        self.assertEqual(report["counts"]["top_level_json_membership"]["unowned_empty_token_json"], 4)
        for name in ("prog_.json", "progress.json", "ach_.json", "newbie_.json"):
            e = self.entry(report, name)
            self.assertEqual(e["class"], "unowned_record")
            self.assertTrue(e["blocking"])
            qs = [q for q in report["quarantine"] if q["file"] == name and q["class"] == "unowned_record"]
            self.assertEqual(len(qs), 1)
            self.assertTrue(qs[0]["blocking"])
            self.assertEqual(qs[0]["disposition"], "blocked_pending_owner")
            self.assertEqual(qs[0]["sha256"], e["sha256"])
        # prog_.json had migrated=0; it is still parsed for markers but never an account.
        self.assertIn("migrated_lt_2", self.entry(report, "prog_.json")["parse"]["tags"])
        self.assertGreater(report["quarantine_summary"]["blocking"], 0)
        self.assertFalse(report["reconciliation"]["strict_ok"])

    def test_fixture_synthetic_prefixes(self):
        for name in (
            "prog_itest1.json",
            "prog_cp_1.json",
            "prog_checkpoint_1.json",
            "prog_auto_1.json",
            "prog_qa1.json",
            "prog_test1.json",
            "mail_conformance-7.json",
        ):
            self.write_json(name, mail_doc() if name.startswith("mail_") else prog_doc())
        report, _ = self.report()
        for name in (
            "prog_itest1.json",
            "prog_cp_1.json",
            "prog_checkpoint_1.json",
            "prog_auto_1.json",
            "prog_qa1.json",
            "prog_test1.json",
            "mail_conformance-7.json",
        ):
            e = self.entry(report, name)
            self.assertEqual(e["class"], "fixture_save", name)
            self.assertTrue(e["synthetic"], name)
        self.assertTrue(self.account(report, "qa_bob")["synthetic"])
        self.assertEqual(self.account(report, "alice")["candidate_status"], "ready")
        self.assertFalse(self.account(report, "alice")["synthetic"])
        self.assertEqual(self.account(report, "alice")["cohort"], "legacy_owner")

    def test_shell_account_and_existing_marker(self):
        self.write_json("mail_mailonly.json", mail_doc())
        report, _ = self.report()
        a = self.account(report, "mailonly")
        self.assertTrue(a["existing_account"])
        self.assertTrue(a["shell_account"])
        self.assertFalse(a["has_character_save"])
        self.assertEqual(a["candidate_status"], "ready")
        self.assertTrue(a["welcome"]["existing_account_marker"])
        self.assertFalse(a["welcome"]["automatic_welcome_allowed"])
        orphan = [q for q in report["quarantine"] if q["class"] == "orphan_side_file" and q["account_token"] == "mailonly"]
        self.assertEqual(len(orphan), 1)
        self.assertFalse(orphan[0]["blocking"])
        self.assertEqual(orphan[0]["disposition"], "reported_nonblocking")


class TestLarge2135Regression(FixtureCase):
    def test_2135_top_level_json_not_reported_as_player_saves(self):
        # Mirror the protected baseline shape: 2,135 top-level *.json plus
        # 1,801 *.json.bak.  2,000 JSON files are authored manifest catalogs
        # and only 135 are account-owned saves.
        for i in range(2000):
            self.write_text(f"manifest_fixture_{i}.json", "{}")
        for i in range(135):
            self.write_text(f"prog_acct{i:03d}.json", json.dumps({"migrated": 2}))
        for i in range(1801):
            self.write_text(f"manifest_fixture_{i}.json.bak", "{}")
        scan = self.scan()
        report = lm.build_report(scan, "dry-run", self.data)
        c = report["counts"]
        mem = c["top_level_json_membership"]
        self.assertEqual(c["top_level"]["files"], 3936)
        self.assertEqual(c["top_level"]["json"], 2135)
        self.assertEqual(c["top_level"]["json_bak"], 1801)
        self.assertEqual(mem["total_json"], 2135)
        self.assertEqual(mem["static_authored_dataset_json"], 2000)
        self.assertEqual(mem["account_owned_save_json"], 135)
        self.assertEqual(mem["fixture_synthetic_save_json"], 0)
        self.assertEqual(mem["account_owned_save_json"] + mem["fixture_synthetic_save_json"], 135)
        self.assertTrue(mem["sum_equals_total"])
        self.assertFalse(mem["is_all_top_level_json_player_saves"])
        self.assertFalse(mem["literal_2135_is_pure_player_saves"])
        self.assertEqual(c["backups"]["total"], 1801)
        self.assertEqual(c["backups"]["by_subtype"].get("save_backup", 0), 0)
        self.assertTrue(report["reconciliation"]["ok"])
        self.assertTrue(report["reconciliation"]["strict_ok"])


class TestParserAndQuarantine(FixtureCase):
    def test_legacy_variants_markers_and_unknown_keys(self):
        self.write_json(
            "progress_noitems.json",
            progress_doc("noitems", items=None),
        )
        # Remove items to exercise legacy variant (not a silent default).
        p = self.data / "progress_noitems.json"
        d = json.loads(p.read_text(encoding="utf-8"))
        d.pop("items")
        p.write_text(json.dumps(d), encoding="utf-8")
        self.write_json("mail_noread.json", mail_doc())
        self.write_json(
            "ach_short.json",
            {"claimed": [], "completed": [], "progress": {}},
        )
        self.write_json("progress_t17_team.json", team_doc(73624064726741249))
        self.write_json("progress_t19_team.json", team_doc(7362406472674001001))
        self.write_json(
            "progress_ext_team.json",
            {"members": [[7362406472674001001, 1001, [[1, 21501037, 1]]]], "slot": 1},
        )
        self.write_json(
            "prog_markers.json",
            prog_doc(
                migrated=0,
                recovered_creation_reward=True,
                tutorial_gacha_reconciled=True,
                future_field={"x": 1},
            ),
        )
        self.write_json("progress_mismatch.json", progress_doc("mismatch", role_id=1))
        self.write_json("progress_mailslist_mails.json", [1, 2, 3])
        self.write_json("progress_mailsobj_mails.json", mail_doc())
        self.write_json("chars_list.json", [1001, 1006])
        self.write_json("chars_map.json", {"7362406472674001001": [1, 0]})
        self.write_json("wallet_scalar.json", 42)
        self.write_json("story_letters_ok.json", {"schema": 1, "delivered": [1]})
        self.write_json("affinity_quest_ok.json", {"schema": 1, "quotas": {}})
        self.write_json("unlock_read_list.json", [1, 2])

        report, _ = self.report()
        e = self.entry(report, "progress_noitems.json")
        self.assertEqual(e["parse"]["status"], "ok_legacy_variant")
        self.assertIn("progress_missing_items", e["parse"]["tags"])
        self.assertFalse(e["parse"]["markers"]["items_present"])
        self.assertEqual(self.entry(report, "mail_noread.json")["parse"]["tags"], ["mail_missing_read"])
        ach = self.entry(report, "ach_short.json")["parse"]
        self.assertIn("ach_missing_claimed_groups", ach["tags"])
        self.assertIn("ach_missing_finish_time", ach["tags"])
        t17 = self.entry(report, "progress_t17_team.json")["parse"]
        self.assertEqual(t17["markers"]["instance_id_convention"], "legacy_17_digit")
        self.assertIn("team_instance_ids_17_digit", t17["tags"])
        t19 = self.entry(report, "progress_t19_team.json")["parse"]
        self.assertEqual(t19["markers"]["instance_id_convention"], "canonical_19_digit")
        self.assertIn("team_instance_ids_canonical", t19["tags"])
        ext = self.entry(report, "progress_ext_team.json")["parse"]
        self.assertEqual(ext["status"], "ok_legacy_variant")
        self.assertIn("team_member_extended_form", ext["tags"])
        prog = self.entry(report, "prog_markers.json")["parse"]
        self.assertEqual(prog["status"], "ok_legacy_variant")
        self.assertEqual(prog["markers"]["migrated"], 0)
        self.assertIs(prog["markers"]["recovered_creation_reward"], True)
        self.assertIs(prog["markers"]["tutorial_gacha_reconciled"], True)
        self.assertIn("migrated_lt_2", prog["tags"])
        self.assertIn("unknown_document_keys", prog["tags"])
        self.assertEqual(prog["unknown_keys"], ["future_field"])
        self.assertEqual(self.entry(report, "progress_mismatch.json")["parse"]["tags"][0], "progress_stored_role_id_differs_from_formula")
        self.assertIn("progress_mails_list_form", self.entry(report, "progress_mailslist_mails.json")["parse"]["tags"])
        self.assertIn("progress_mails_object_form", self.entry(report, "progress_mailsobj_mails.json")["parse"]["tags"])
        self.assertIn("chars_list_form", self.entry(report, "chars_list.json")["parse"]["tags"])
        self.assertIn("chars_map_form", self.entry(report, "chars_map.json")["parse"]["tags"])
        self.assertIn("wallet_scalar_form", self.entry(report, "wallet_scalar.json")["parse"]["tags"])
        self.assertEqual(self.entry(report, "story_letters_ok.json")["parse"]["status"], "ok")
        self.assertEqual(self.entry(report, "affinity_quest_ok.json")["parse"]["status"], "ok")
        self.assertEqual(self.entry(report, "unlock_read_list.json")["parse"]["status"], "ok")
        self.assertTrue(report["variants"]["tags"]["progress_missing_items"] >= 1)
        for path in ("progress_noitems.json", "mail_noread.json", "ach_short.json"):
            self.assertNotIn(self.entry(report, path)["parse"]["status"], ("quarantine",))

    def test_malformed_json_and_domain_quarantine(self):
        self.write_text("prog_bad.json", "{not json")
        self.write_text("prog_dup.json", '{"a": 1, "a": 2}')
        self.write_text("progress_missing.json", json.dumps({"role_id": 1}))
        self.write_text("progress_wrongtype.json", "[]")
        self.write_text(
            "progress_negative.json",
            json.dumps(progress_doc("negative", role_id=-1)),
        )
        self.write_text(
            "story_letters_schema2.json",
            json.dumps({"schema": 2, "delivered": []}),
        )
        self.write_text(
            "progress_baditems.json",
            json.dumps(progress_doc("baditems", items=[[1, -2]])),
        )
        self.write_text("mail_missing.json", json.dumps({"claimed": []}))
        report, _ = self.report()
        expected = {
            "prog_bad.json": "invalid_json",
            "prog_dup.json": "duplicate_key_in_document",
            "progress_missing.json": "missing_required_field",
            "progress_wrongtype.json": "wrong_top_level_type",
            "progress_negative.json": "numeric_domain",
            "story_letters_schema2.json": "unsupported_schema",
            "progress_baditems.json": "numeric_domain",
            "mail_missing.json": "missing_required_field",
        }
        for path, qclass in expected.items():
            e = self.entry(report, path)
            self.assertEqual(e["parse"]["status"], "quarantine", path)
            self.assertTrue(e["blocking"], path)
            self.assertIn(qclass, [q["class"] for q in e["quarantine_classes"]], path)
            recs = [r for r in report["quarantine"] if r["file"] == path and r["class"] == qclass]
            self.assertGreaterEqual(len(recs), 1, (path, qclass))
            self.assertTrue(all(r["blocking"] for r in recs), (path, qclass))
        # No account with only malformed files is ready for import.
        for token in ("bad", "dup", "missing", "wrongtype", "negative", "schema2", "baditems"):
            if any(a["account_key"] == token for a in report["accounts"]):
                self.assertEqual(self.account(report, token)["candidate_status"], "blocked")
        self.assertTrue(report["reconciliation"]["ok"])
        self.assertFalse(report["reconciliation"]["strict_ok"])

    def test_protected_flags_and_hold(self):
        for token in ("tester1", "tester5", "tester10", "pre_blueprint_x", "protected_one"):
            self.write_json(f"prog_{token}.json", prog_doc())
        self.write_json("prog_alice.json", prog_doc())
        report, _ = self.report()
        for token in ("tester1", "tester5", "pre_blueprint_x", "protected_one"):
            a = self.account(report, token)
            self.assertTrue(a["protected"], token)
            self.assertEqual(a["candidate_status"], "protected_hold", token)
            self.assertFalse(a["eligible_for_import"], token)
        self.assertFalse(self.account(report, "tester10")["protected"])
        self.assertEqual(self.account(report, "tester10")["candidate_status"], "ready")
        self.assertEqual(self.account(report, "alice")["candidate_status"], "ready")
        self.assertTrue(lm.protected_name("tester1_snap"))
        self.assertFalse(lm.protected_name("tester10_snap"))
        self.assertEqual(report["counts"]["accounts"]["protected"], 4)
        self.assertEqual(report["counts"]["accounts"]["protected_hold"], 4)
        self.assertEqual(report["reconciliation"]["checks_passed"], report["reconciliation"]["check_count"])

    def test_selector_collisions_and_exact_ownership(self):
        self.write_json("prog_bob.json", prog_doc())
        self.write_json("progress_bob.json", progress_doc("bob"))
        self.write_json("progress_bob_chars.json", [1001])
        self.write_json("prog_qa_bob.json", prog_doc())
        self.write_json("progress_qa_bob.json", progress_doc("qa_bob"))
        self.write_json("mail_qa_bob.json", mail_doc())
        # Ambiguous: progress_alice_chars.json is a subfile of alice, but
        # alice_chars also exists as an account token via prog_alice_chars.json.
        self.write_json("prog_alice.json", prog_doc())
        self.write_json("prog_alice_chars.json", prog_doc())
        self.write_json("progress_alice_chars.json", [1001])
        report, _ = self.report()
        bob = self.account(report, "bob")
        qa_bob = self.account(report, "qa_bob")
        self.assertEqual(sorted(bob["families"]), ["prog", "progress", "progress_chars"])
        self.assertNotIn("mail", bob["families"])
        self.assertEqual(sorted(qa_bob["families"]), ["mail", "prog", "progress"])
        for f in bob["files"]:
            self.assertNotIn("qa_bob", f["path"])
        coll = self.entry(report, "progress_alice_chars.json")
        self.assertIn("selector_collision", [q["class"] for q in coll["quarantine_classes"]])
        self.assertTrue(coll["blocking"])
        recs = [r for r in report["quarantine"] if r["class"] == "selector_collision"]
        self.assertEqual(len(recs), 1)
        self.assertEqual(recs[0]["file"], "progress_alice_chars.json")
        self.assertTrue(recs[0]["blocking"])
        self.assertEqual(self.account(report, "alice")["candidate_status"], "blocked")
        self.assertEqual(self.account(report, "alice_chars")["candidate_status"], "blocked")
        self.assertIn(
            "selector_collision:progress_alice_chars.json",
            self.account(report, "alice")["blocking_reasons"],
        )
        self.assertIn(
            "selector_collision:progress_alice_chars.json",
            self.account(report, "alice_chars")["blocking_reasons"],
        )
        self.assertFalse(self.entry(report, "progress_bob_chars.json")["blocking"])

    def test_alias_and_role_collision_quarantine(self):
        # Build entries directly because Windows filesystems are case-insensitive
        # and cannot hold prog_Alice.json and prog_alice.json at the same time.
        def fake_entry(token: str) -> dict:
            return {
                "path": f"prog_{token}.json",
                "scope": "top_level",
                "class": "account_save",
                "subtype": "canonical_save",
                "family": "prog",
                "subfile": None,
                "account_token": token,
                "synthetic": False,
                "protected": False,
                "parse": {"status": "ok", "tags": [], "markers": {}, "quarantines": [], "unknown_keys": []},
                "quarantine_classes": [],
                "blocking": False,
                "review_required": False,
                "sensitive_path": False,
                "related_canonical": None,
                "flags": [],
                "is_regular_file": True,
                "size": 2,
                "sha256": hashlib.sha256(token.encode()).hexdigest(),
            }

        entries = [fake_entry("Alice"), fake_entry("alice"), fake_entry("bob")]
        accounts, _, alias_records = lm.build_accounts(entries)
        quarantine = lm.build_quarantine(entries, accounts, alias_records)
        by_token = {a["account_key"]: a for a in accounts}
        for token in ("Alice", "alice"):
            a = by_token[token]
            self.assertTrue(a["alias_collision"])
            self.assertEqual(a["candidate_status"], "blocked")
            self.assertIn("account_alias_collision", a["quarantine_classes"])
        self.assertFalse(by_token["bob"]["alias_collision"])
        recs = [r for r in quarantine if r["class"] == "account_alias_collision"]
        self.assertEqual(len(recs), 2)
        self.assertTrue(all(r["blocking"] for r in recs))
        self.assertTrue(all(r["account_level"] for r in recs))
        self.assertTrue(all(r["disposition"] == "blocked_pending_owner" for r in recs))
        # role_id_for collisions block both accounts even when names differ.
        with mock.patch.object(lm, "role_id_for", return_value=1234567890):
            role_entries = [fake_entry("bob"), fake_entry("carol")]
            role_accounts, _, role_alias = lm.build_accounts(role_entries)
            role_quarantine = lm.build_quarantine(role_entries, role_accounts, role_alias)
        for token in ("bob", "carol"):
            acct = next(a for a in role_accounts if a["account_key"] == token)
            self.assertTrue(acct["role_id_collision"])
            self.assertEqual(acct["candidate_status"], "blocked")
            self.assertIn("account_alias_collision", acct["quarantine_classes"])
        role_recs = [r for r in role_quarantine if r["class"] == "account_alias_collision"]
        self.assertEqual(len(role_recs), 2)
        self.assertTrue(all("role_id_for" in r["reason"] for r in role_recs))

    def test_role_id_formula_vectors(self):
        self.assertEqual(lm.role_id_for("a"), 3555641996)
        self.assertEqual(lm.role_id_for("bob"), 2695211092)
        self.assertEqual(lm.role_id_for("tester1"), 3058528677)
        self.assertEqual(lm.role_id_for("alice"), 2149266183)
        self.assertGreaterEqual(lm.role_id_for("x"), 1_000_000_000)
        self.assertLess(lm.role_id_for("x"), 4_000_000_000)


class TestCliDeterminismAndSafety(FixtureCase):
    def setUp(self) -> None:
        super().setUp()
        # Clean synthetic corpus: no blocking records.
        self.write_json("prog_alice.json", prog_doc())
        self.write_json("progress_alice.json", progress_doc("alice"))
        self.write_json("progress_alice_chars.json", [1001])
        self.write_json("mail_alice.json", mail_doc())
        self.write_json("prog_qa_bob.json", prog_doc())
        self.write_json("progress_qa_bob.json", progress_doc("qa_bob"))
        self.write_text("tasks.json", "{}")
        self.write_text("manifest_record.json", "{}")
        self.write_text("prog_alice.json.bak", json.dumps(prog_doc()))
        self.write_text("logs/run.log", "x\n")
        self.write_text("blueprint/state.json", "{}")

    def test_dry_run_cli_deterministic_idempotent_and_immutable(self):
        before = snapshot_tree(self.data)
        out1 = self.root / "out1"
        out2 = self.root / "out2"
        rc1, stdout1 = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out1)]
        )
        rc2, stdout2 = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out2)]
        )
        self.assertEqual(rc1, 0)
        self.assertEqual(rc2, 0)
        self.assertEqual(stdout1, stdout2)
        self.assertIn("NOT a pure player-save count", stdout1)
        for name in (
            "dry-run-report.json",
            "candidate-manifest.json",
            "quarantine.json",
            "dry-run-summary.txt",
        ):
            self.assertEqual((out1 / name).read_bytes(), (out2 / name).read_bytes(), name)
        # Source bytes and mtimes are unchanged.
        self.assertEqual(snapshot_tree(self.data), before)
        report = json.loads((out1 / "dry-run-report.json").read_text(encoding="utf-8"))
        self.assertTrue(report["source_digest"]["source_unchanged"])
        self.assertEqual(report["command"], "dry-run")
        manifest = json.loads((out1 / "candidate-manifest.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["schema"], lm.CANDIDATE_SCHEMA)
        self.assertFalse(manifest["credentials"]["created"])
        self.assertFalse(manifest["credentials"]["password_generated"])
        for a in manifest["accounts"]:
            self.assertTrue(a["existing_account"])
            self.assertEqual(a["enrollment"]["credential_state"], "none")
            self.assertTrue(a["enrollment"]["requires_operator_enrollment_ticket"])
            self.assertFalse(a["enrollment"]["password_generated"])
            self.assertEqual(a["role_id"], lm.role_id_for(a["account_key"]))
        text = (out1 / "candidate-manifest.json").read_text(encoding="utf-8")
        self.assertNotIn("password_hash", text)
        self.assertNotIn("password\":", text)
        self.assertTrue(report["reconciliation"]["ok"])
        self.assertTrue(report["reconciliation"]["strict_ok"])

    def test_out_dir_inside_data_is_refused(self):
        before = snapshot_tree(self.data)
        for out in (self.data, self.data / "out", self.data / "logs" / "out"):
            rc, _ = self.run_main(
                ["inventory", "--data-dir", str(self.data), "--out-dir", str(out)]
            )
            self.assertEqual(rc, 2)
            self.assertFalse(out.exists() and out != self.data)
        self.assertEqual(snapshot_tree(self.data), before)

    def test_subprocess_dry_run_on_synthetic_copy(self):
        copy_data = self.root / "copy_data"
        shutil.copytree(self.data, copy_data)
        before = snapshot_tree(copy_data)
        out = self.root / "sub_out"
        proc = subprocess.run(
            [
                sys.executable,
                str(MIGRATION_DIR / "legacy_migrate.py"),
                "dry-run",
                "--data-dir",
                str(copy_data),
                "--out-dir",
                str(out),
                "--strict",
            ],
            cwd=str(WORKSPACE),
            capture_output=True,
            text=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("Legacy migration dry-run summary", proc.stdout)
        self.assertTrue((out / "dry-run-report.json").is_file())
        self.assertTrue((out / "candidate-manifest.json").is_file())
        self.assertEqual(snapshot_tree(copy_data), before)

    def test_strict_exit_codes(self):
        out_clean = self.root / "out_clean"
        rc, _ = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out_clean), "--strict"]
        )
        self.assertEqual(rc, 0)
        self.write_json("prog_.json", prog_doc())
        out_default = self.root / "out_default"
        rc, _ = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out_default)]
        )
        self.assertEqual(rc, 0)
        out_strict = self.root / "out_strict"
        rc, _ = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out_strict), "--strict"]
        )
        self.assertEqual(rc, 1)
        report = json.loads((out_strict / "dry-run-report.json").read_text(encoding="utf-8"))
        self.assertTrue(report["reconciliation"]["ok"])
        self.assertFalse(report["reconciliation"]["strict_ok"])

    def test_reconcile_hash_equality_and_drift(self):
        out = self.root / "out_dry"
        rc, _ = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out)]
        )
        self.assertEqual(rc, 0)
        rec_out = self.root / "out_rec"
        rc, _ = self.run_main(
            [
                "reconcile",
                "--data-dir",
                str(self.data),
                "--out-dir",
                str(rec_out),
                "--report",
                str(out / "dry-run-report.json"),
            ]
        )
        self.assertEqual(rc, 0)
        rec = json.loads((rec_out / "reconcile-report.json").read_text(encoding="utf-8"))
        hash_check = next(c for c in rec["reconciliation"]["checks"] if c["name"] == "hash_equality")
        self.assertTrue(hash_check["ok"])
        self.assertEqual(hash_check["details"]["basis"], "prior_report")
        self.assertEqual(hash_check["details"]["hash_changed"], [])
        # Deterministic reconcile output too.
        rec_out2 = self.root / "out_rec2"
        rc2, _ = self.run_main(
            [
                "reconcile",
                "--data-dir",
                str(self.data),
                "--out-dir",
                str(rec_out2),
                "--report",
                str(out / "dry-run-report.json"),
            ]
        )
        self.assertEqual(rc2, 0)
        self.assertEqual(
            (rec_out / "reconcile-report.json").read_bytes(),
            (rec_out2 / "reconcile-report.json").read_bytes(),
        )
        # Mutate only the synthetic test copy; reconcile must detect hash drift.
        self.write_text("prog_alice.json", json.dumps(prog_doc(team_level=7)))
        rec_out3 = self.root / "out_rec3"
        rc3, _ = self.run_main(
            [
                "reconcile",
                "--data-dir",
                str(self.data),
                "--out-dir",
                str(rec_out3),
                "--report",
                str(out / "dry-run-report.json"),
            ]
        )
        self.assertEqual(rc3, 1)
        rec3 = json.loads((rec_out3 / "reconcile-report.json").read_text(encoding="utf-8"))
        hash3 = next(c for c in rec3["reconciliation"]["checks"] if c["name"] == "hash_equality")
        self.assertFalse(hash3["ok"])
        self.assertIn("prog_alice.json", hash3["details"]["hash_changed"])
        self.assertFalse(rec3["reconciliation"]["ok"])

    def test_reconcile_defaults_to_prior_in_out_dir(self):
        out = self.root / "out"
        rc, _ = self.run_main(
            ["dry-run", "--data-dir", str(self.data), "--out-dir", str(out)]
        )
        self.assertEqual(rc, 0)
        rc, _ = self.run_main(
            ["reconcile", "--data-dir", str(self.data), "--out-dir", str(out)]
        )
        self.assertEqual(rc, 0)
        rec = json.loads((out / "reconcile-report.json").read_text(encoding="utf-8"))
        hash_check = next(c for c in rec["reconciliation"]["checks"] if c["name"] == "hash_equality")
        self.assertEqual(hash_check["details"]["basis"], "prior_report")

    def test_inspect_read_only(self):
        before = snapshot_tree(self.data)
        rc, out = self.run_main(
            ["inspect", "--data-dir", str(self.data), "--account", "alice"]
        )
        self.assertEqual(rc, 0)
        payload = json.loads(out)
        self.assertEqual(payload["account"]["account_key"], "alice")
        rc, out = self.run_main(
            ["inspect", "--data-dir", str(self.data), "--name", "prog_alice.json"]
        )
        self.assertEqual(rc, 0)
        payload = json.loads(out)
        self.assertEqual(payload["entry"]["class"], "account_save")
        self.assertEqual(snapshot_tree(self.data), before)

    def test_allowlist_and_reject_files_via_cli(self):
        self.write_text("custom_catalog.json", "{}")
        allow = self.root / "allow.json"
        allow.write_text(json.dumps(["custom_catalog.json"]), encoding="utf-8")
        reject = self.root / "reject.json"
        reject.write_text(json.dumps({"files": ["tasks.json"]}), encoding="utf-8")
        out = self.root / "out"
        rc, _ = self.run_main(
            [
                "dry-run",
                "--data-dir",
                str(self.data),
                "--out-dir",
                str(out),
                "--allowlist",
                str(allow),
                "--reject",
                str(reject),
            ]
        )
        self.assertEqual(rc, 0)
        report = json.loads((out / "dry-run-report.json").read_text(encoding="utf-8"))
        self.assertIn("custom_catalog.json", report["allowlist"]["extra_files"])
        self.assertEqual(report["allowlist"]["reject_files"], ["tasks.json"])
        custom = self.entry(report, "custom_catalog.json")
        self.assertEqual(custom["class"], "static_authored_dataset")
        tasks = self.entry(report, "tasks.json")
        self.assertEqual(tasks["class"], "unknown_json")
        self.assertIn("rejected_by_operator", [q["class"] for q in tasks["quarantine_classes"]])


if __name__ == "__main__":
    unittest.main()

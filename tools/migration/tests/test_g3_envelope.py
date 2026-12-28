#!/usr/bin/env python3
"""Synthetic-fixture tests for tools/migration/g3_envelope.py.

No test reads or writes repository data/.  Every fixture is created under a
temporary directory and outputs are written outside the fixture data
directory.  No database is contacted.
"""
from __future__ import annotations

import contextlib
import hashlib
import io
import json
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

import g3_envelope as g3  # noqa: E402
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
        "wallet": {"1": 100, "3": 5},
        "team_level": 1,
        "world_level": 1,
        "chars": {
            "7362406472674001001": {
                "level": 1,
                "exp": 0,
                "break_level": 0,
                "claimed_break_lvs": [],
                "motive_uniq_id": 0,
                "skin_id": 0,
            }
        },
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
        "items": [[1001, 2]],
    }
    d.update(overrides)
    return d


def mail_doc(**overrides):
    d = {"claimed": [1], "deleted": [], "delivered": [1, 2], "read": [1]}
    d.update(overrides)
    return d


def ach_doc(**overrides):
    d = {
        "claimed": [10101],
        "claimed_groups": [],
        "completed": [10101],
        "finish_time": {"10101": 1700000000000},
        "progress": {"10101": 1},
    }
    d.update(overrides)
    return d


class G3FixtureCase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.data = self.root / "data"
        self.data.mkdir()
        self.out = self.root / "out"

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def write_json(self, rel: str, obj) -> Path:
        p = self.data / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(json.dumps(obj, sort_keys=True), encoding="utf-8", newline="\n")
        return p

    def write_text(self, rel: str, text: str) -> Path:
        p = self.data / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8", newline="\n")
        return p

    def add_account(self, account: str, *, helper_docs: bool = True) -> None:
        self.write_json(f"prog_{account}.json", prog_doc())
        self.write_json(f"progress_{account}.json", progress_doc(account))
        self.write_json(f"progress_{account}_chars.json", [1001, 1006])
        self.write_json(
            f"progress_{account}_team.json",
            {"members": [[7362406472674001001, 1001], [7362406472674001006, 1006]], "slot": 1},
        )
        self.write_json(f"mail_{account}.json", mail_doc())
        self.write_json(f"ach_{account}.json", ach_doc())
        self.write_json(f"chars_{account}.json", {"7362406472674001001": [6, 1000]})
        self.write_json(f"wallet_{account}.json", {"money": 42})
        if helper_docs:
            self.write_json(f"unlock_read_{account}.json", [11, 12])
            self.write_json(
                f"collect_{account}.json",
                {"next_id": 1000000001, "items": [], "maze_claimed": {}, "unlocked_world": []},
            )
            self.write_json(f"interact_{account}.json", {"items": [{"ty": 1, "inst_id": 501, "state": 1}]})
            self.write_json(f"npc_interact_{account}.json", {"items": [{"npc": 7}]})
            self.write_json(
                f"guide_{account}.json",
                {"events": {"1001": "01"}, "guides": {"1001": {"complete": True, "step": 0}}, "rewarded": []},
            )
            self.write_json(
                f"world_{account}.json",
                {"current_savepoint": 17020018, "savepoints": [20500004], "teleports": [9005]},
            )
            self.write_json(f"events_{account}.json", {"day": 20809, "login_days": 3})
            self.write_json(
                f"newbie_{account}.json",
                {"newbies": {"101": {"claimed": False, "finished": False, "progress": 0}}, "stages": {"1": {"unlocked": True}}},
            )
            self.write_json(f"acttask_{account}.json", {"tasks": {"10101": {"claimed": False, "finished": False, "progress": 0}}})
            self.write_json(f"affinity_quest_{account}.json", {"schema": 1, "quotas": {}})
            self.write_json(f"story_letters_{account}.json", {"schema": 1, "delivered": [31150007]})

    def build(self, out: Path | None = None, **kwargs):
        return g3.build_envelopes(self.data, out or self.out, **kwargs)

    def account_entry(self, manifest, key: str):
        return next(a for a in manifest["accounts"] if a["account_key"] == key)

    def envelope(self, out: Path, key: str):
        return json.loads((out / "envelopes" / f"{key}.json").read_text(encoding="utf-8"))

    def run_main(self, argv: list[str]) -> tuple[int, str, str]:
        out_buf = io.StringIO()
        err_buf = io.StringIO()
        with contextlib.redirect_stdout(out_buf), contextlib.redirect_stderr(err_buf):
            try:
                rc = lm.main(argv)
            except SystemExit as e:  # argparse usage error
                rc = int(e.code) if isinstance(e.code, int) else 2
        return rc, out_buf.getvalue(), err_buf.getvalue()


class TestEnvelopeSchemaAndRoundTrip(G3FixtureCase):
    def test_envelope_schema_round_trip_all_families_and_helper_docs(self):
        self.add_account("alice")
        # Preserve an unknown progression key that must survive verbatim.
        p = self.data / "prog_alice.json"
        d = json.loads(p.read_text(encoding="utf-8"))
        d["future_field"] = {"x": 1}
        p.write_text(json.dumps(d, sort_keys=True), encoding="utf-8")
        before = snapshot_tree(self.data)

        manifest = self.build()
        self.assertEqual(manifest["schema"], g3.G3_MANIFEST_SCHEMA)
        self.assertEqual(manifest["transformation_version"], g3.G3_TRANSFORMATION_VERSION)
        self.assertEqual(manifest["envelope_schema_version"], 1)
        self.assertEqual(manifest["counts"]["envelopes_written"], 1)
        self.assertTrue(manifest["source_digest"]["source_unchanged"])
        self.assertEqual(snapshot_tree(self.data), before)

        entry = self.account_entry(manifest, "alice")
        self.assertEqual(entry["g3_status"], "envelope_built")
        self.assertTrue(entry["eligible_for_import"])
        self.assertTrue(entry["existing_account"])
        self.assertFalse(entry["protected"])
        self.assertIsNone(entry["account_uuid"])
        self.assertEqual(entry["account_uuid_placeholder"], g3.ACCOUNT_UUID_PLACEHOLDER)
        self.assertEqual(entry["ownership"]["mapping_source"], "unmapped")
        self.assertEqual(entry["envelope_file"], "envelopes/alice.json")
        self.assertIn("transformation_version", entry)
        self.assertEqual(entry["transformation_version"], g3.G3_TRANSFORMATION_VERSION)
        # Source hashes are recorded for every canonical file.
        files = {s["family_key"]: s for s in entry["source_files"]}
        self.assertEqual(set(files), {
            "ach", "affinity_quest", "acttask", "chars", "collect", "events",
            "guide", "interact", "mail", "newbie", "npc_interact", "prog",
            "progress", "progress_chars", "progress_team", "story_letters",
            "unlock_read", "wallet", "world",
        })
        for s in entry["source_files"]:
            self.assertEqual(s["sha256"], _sha(self.data / s["path"]))
            self.assertTrue(s["transformation"].startswith("g3-"))
            self.assertEqual(s["source_role"], "primary")

        env_path = self.out / "envelopes" / "alice.json"
        env = json.loads(env_path.read_text(encoding="utf-8"))
        self.assertEqual(
            set(env),
            {"schema_version", "progress", "progression", "achievements", "mail_state",
             "roster", "team", "chars", "wallet", "documents"},
        )
        self.assertEqual(env["schema_version"], 1)
        self.assertEqual(env["progress"]["role_id"], lm.role_id_for("alice"))
        self.assertEqual(env["progress"]["items"], [[1001, 2]])
        self.assertEqual(env["progression"]["future_field"], {"x": 1})
        self.assertEqual(env["progression"]["wallet"], {"1": 100, "3": 5})
        self.assertEqual(env["progression"]["chars"]["7362406472674001001"]["level"], 1)
        self.assertEqual(env["achievements"]["completed"], [10101])
        self.assertEqual(env["achievements"]["finish_time"], {"10101": 1700000000000})
        self.assertEqual(env["mail_state"], {"claimed": [1], "deleted": [], "delivered": [1, 2], "read": [1]})
        self.assertEqual(env["roster"], [1001, 1006])
        self.assertEqual(env["team"]["slot"], 1)
        self.assertEqual(env["team"]["members"], [[7362406472674001001, 1001, []], [7362406472674001006, 1006, []]])
        self.assertEqual(env["chars"], {"7362406472674001001": [6, 1000]})
        self.assertEqual(env["wallet"], 42)
        self.assertEqual(set(env["documents"]), set(g3.DOCUMENT_KEYS))
        self.assertEqual(env["documents"]["unlock_read"], [11, 12])
        self.assertEqual(env["documents"]["collect"]["next_id"], 1000000001)
        self.assertEqual(env["documents"]["interact"]["items"][0]["inst_id"], 501)
        self.assertEqual(env["documents"]["npc_interact"], {"items": [{"npc": 7}]})
        self.assertEqual(env["documents"]["guide"]["events"], {"1001": "01"})
        self.assertEqual(env["documents"]["world"]["current_savepoint"], 17020018)
        self.assertEqual(env["documents"]["events"], 3)
        self.assertEqual(env["documents"]["newbie"]["stages"], {"1": {"unlocked": True}})
        self.assertEqual(env["documents"]["acttask"]["tasks"]["10101"]["progress"], 0)
        self.assertEqual(env["documents"]["affinity_quest"], {"schema": 1, "quotas": {}})
        self.assertEqual(env["documents"]["story_letters"], {"schema": 1, "delivered": [31150007]})

        # Schema validation and canonical round-trip.
        self.assertEqual(g3.validate_envelope(env), [])
        decoded = g3.decode_envelope_bytes(env_path.read_bytes())
        self.assertEqual(decoded, env)
        self.assertEqual(g3.envelope_sha256(decoded), entry["envelope_sha256"])
        self.assertEqual(g3.envelope_sha256(env), g3.envelope_sha256(decoded))
        self.assertEqual(g3.legacy_projection_from_envelope(env), {
            k: env[k]
            for k in ("progress", "progression", "achievements", "mail_state", "roster", "team", "chars", "wallet", "documents")
        })
        # Events legacy day is preserved in manifest provenance, not lost.
        self.assertEqual(entry["preserved_extra"]["events_source"], {"day": 20809, "login_days": 3})
        self.assertIn("events_login_day_projection", entry["tags"])
        self.assertIn("unknown_document_keys", entry["tags"])
        # No credentials.
        self.assertFalse(manifest["credentials"]["created"])
        self.assertFalse(manifest["credentials"]["password_generated"])
        manifest_text = (self.out / "manifest.json").read_text(encoding="utf-8")
        self.assertNotIn('"password":', manifest_text)
        self.assertNotIn("password_hash", manifest_text)
        self.assertNotIn('"secret":', manifest_text)

    def test_absent_families_use_explicit_defaults(self):
        # Shell-like account with only a mail file and no character save.
        self.write_json("mail_shell.json", mail_doc())
        manifest = self.build()
        entry = self.account_entry(manifest, "shell")
        self.assertTrue(entry["eligible_for_import"])
        env = self.envelope(self.out, "shell")
        self.assertIsNone(env["progress"])
        self.assertIsNone(env["progression"])
        self.assertEqual(env["achievements"], {
            "progress": {}, "completed": [], "claimed": [], "claimed_groups": [], "finish_time": {},
        })
        self.assertEqual(env["mail_state"], {"claimed": [1], "deleted": [], "delivered": [1, 2], "read": [1]})
        self.assertEqual(env["roster"], [])
        self.assertEqual(env["team"], {"slot": 0, "members": []})
        self.assertEqual(env["chars"], {})
        self.assertEqual(env["wallet"], 0)
        self.assertEqual(env["documents"], g3.DOCUMENT_DEFAULTS)
        self.assertEqual(g3.validate_envelope(env), [])


class TestVariants(G3FixtureCase):
    def test_progress_missing_items_mail_missing_read_ach_missing_fields(self):
        self.write_json("prog_var1.json", prog_doc())
        self.write_json(
            "progress_var1.json",
            {
                "role_id": lm.role_id_for("var1"),
                "gender": 1,
                "role_name": "R",
                "second_role_name": "S",
                "named": True,
                "map_id": 5,
            },
        )
        self.write_json("mail_var1.json", {"claimed": [], "deleted": [], "delivered": [5]})
        self.write_json("ach_var1.json", {"claimed": [], "completed": [], "progress": {}})
        self.write_json("wallet_var1.json", 77)
        self.build()
        env = self.envelope(self.out, "var1")
        self.assertIsNone(env["progress"]["task"])
        self.assertEqual(env["progress"]["items"], [])
        self.assertEqual(env["mail_state"]["read"], [])
        self.assertEqual(env["achievements"]["claimed_groups"], [])
        self.assertEqual(env["achievements"]["finish_time"], {})
        self.assertEqual(env["wallet"], 77)
        manifest = json.loads((self.out / "manifest.json").read_text(encoding="utf-8"))
        tags = self.account_entry(manifest, "var1")["tags"]
        for tag in (
            "progress_missing_task",
            "progress_missing_items",
            "progress_defaulted_items",
            "mail_missing_read",
            "ach_missing_claimed_groups",
            "ach_missing_finish_time",
            "wallet_scalar_form",
        ):
            self.assertIn(tag, tags)
        self.assertEqual(g3.validate_envelope(env), [])

    def test_team_17_vs_canonical_and_extended_gems_preserved(self):
        self.write_json("prog_t17.json", prog_doc())
        self.write_json(
            "progress_t17_team.json",
            {"members": [[73624064726741249, 1001]], "slot": 1},
        )
        self.write_json("prog_t19.json", prog_doc())
        self.write_json(
            "progress_t19_team.json",
            {
                "members": [
                    [7362406472674001001, 1001],
                    [7362406472674001503, 1503, [[1, 21501037, 1]]],
                ],
                "slot": 1,
            },
        )
        self.build()
        env17 = self.envelope(self.out, "t17")
        env19 = self.envelope(self.out, "t19")
        self.assertEqual(env17["team"]["members"], [[73624064726741249, 1001, []]])
        self.assertEqual(env19["team"]["members"][0], [7362406472674001001, 1001, []])
        self.assertEqual(env19["team"]["members"][1], [7362406472674001503, 1503, [[1, 21501037, 1]]])
        manifest = json.loads((self.out / "manifest.json").read_text(encoding="utf-8"))
        t17 = self.account_entry(manifest, "t17")["tags"]
        t19 = self.account_entry(manifest, "t19")["tags"]
        self.assertIn("team_instance_ids_17_digit", t17)
        self.assertNotIn("team_instance_ids_canonical", t17)
        self.assertIn("team_instance_ids_canonical", t19)
        self.assertIn("team_members_gems_defaulted_empty", t17)
        self.assertIn("team_member_extended_form", t19)
        # Mixed convention is tagged and not rewritten.
        self.write_json("prog_tmix.json", prog_doc())
        self.write_json(
            "progress_tmix_team.json",
            {"members": [[73624064726741249, 1001], [7362406472674001006, 1006]], "slot": 1},
        )
        out2 = self.root / "out2"
        self.build(out2)
        mix = self.envelope(out2, "tmix")
        self.assertEqual(mix["team"]["members"][0][0], 73624064726741249)
        self.assertEqual(mix["team"]["members"][1][0], 7362406472674001006)

    def test_chars_map_and_list_forms(self):
        self.write_json("prog_cmap.json", prog_doc())
        self.write_json("chars_cmap.json", {"73624064726741249": [6, 1000]})
        self.write_json("prog_clist.json", prog_doc())
        self.write_json("chars_clist.json", [1001, 1006])
        self.write_json("progress_clist_chars.json", [1001, 1006])
        self.build()
        cmap = self.envelope(self.out, "cmap")
        clist = self.envelope(self.out, "clist")
        self.assertEqual(cmap["chars"], {"73624064726741249": [6, 1000]})
        self.assertEqual(
            clist["chars"],
            {
                str(g3.OWNED_INST_ID_BASE + 1001): [1, 0],
                str(g3.OWNED_INST_ID_BASE + 1006): [1, 0],
            },
        )
        self.assertEqual(clist["roster"], [1001, 1006])
        manifest = json.loads((self.out / "manifest.json").read_text(encoding="utf-8"))
        entry = self.account_entry(manifest, "clist")
        self.assertIn("chars_list_form_normalized", entry["tags"])
        self.assertEqual(entry["preserved_extra"]["chars_legacy_list"], [1001, 1006])
        self.assertEqual(g3.validate_envelope(clist), [])

    def test_mail_fallback_from_progress_mails_list(self):
        self.write_json("prog_fb.json", prog_doc())
        self.write_json("progress_fb_mails.json", [1, 2, 3])
        self.build()
        env = self.envelope(self.out, "fb")
        self.assertEqual(env["mail_state"], {"claimed": [1, 2, 3], "deleted": [], "delivered": [], "read": []})
        manifest = json.loads((self.out / "manifest.json").read_text(encoding="utf-8"))
        entry = self.account_entry(manifest, "fb")
        self.assertIn("mail_claimed_from_progress_mails", entry["tags"])
        sources = {s["family_key"]: s for s in entry["source_files"]}
        self.assertEqual(sources["progress_mails"]["source_role"], "fallback")


class TestQuarantine(G3FixtureCase):
    def test_malformed_duplicate_ambiguous_quarantine_and_unowned(self):
        self.add_account("good")
        # Malformed JSON / duplicate key.
        self.write_text("prog_badjson.json", "{not json")
        self.write_text("progress_dupkey.json", '{"role_id": 1, "role_id": 2}')
        # Duplicate roster ids.
        self.write_json("prog_duproster.json", prog_doc())
        self.write_json("progress_duproster_chars.json", [1001, 1001])
        # Duplicate team instance ids.
        self.write_json("prog_dupteam.json", prog_doc())
        self.write_json(
            "progress_dupteam_team.json",
            {"members": [[7362406472674001001, 1001], [7362406472674001001, 1006]], "slot": 1},
        )
        # Duplicate mail ids.
        self.write_json("prog_dupmail.json", prog_doc())
        self.write_json("mail_dupmail.json", {"claimed": [1, 1], "deleted": [], "delivered": []})
        # Conflicting mail sources (ambiguous).
        self.write_json("prog_ambmail.json", prog_doc())
        self.write_json("mail_ambmail.json", mail_doc(claimed=[1]))
        self.write_json("progress_ambmail_mails.json", [2])
        # Invalid chars level.
        self.write_json("prog_badchars.json", prog_doc())
        self.write_json("chars_badchars.json", {"7362406472674001001": [0, 0]})
        # Unsupported schema.
        self.write_json("story_letters_badstory.json", {"schema": 2, "delivered": []})
        # Non-positive bag count and duplicate item id.
        self.write_json(
            "progress_badprogress.json",
            progress_doc("badprogress", items=[[1, 0]]),
        )
        self.write_json(
            "progress_dupitems.json",
            progress_doc("dupitems", items=[[1, 2], [1, 3]]),
        )
        # Events extra key cannot project to scalar login day -> ambiguous.
        self.write_json("events_badevents.json", {"day": 1, "login_days": 2, "extra": 1})
        # Four unowned empty-token records (never accounts).
        self.write_json("prog_.json", prog_doc())
        self.write_json("progress.json", progress_doc(""))
        self.write_json("ach_.json", ach_doc())
        self.write_json("newbie_.json", {"newbies": {}, "stages": {}})

        manifest = self.build()
        expected_classes = {
            "badjson": "invalid_json",
            "dupkey": "duplicate_key_in_document",
            "duproster": "duplicate_value_in_field",
            "dupteam": "duplicate_value_in_field",
            "dupmail": "duplicate_value_in_field",
            "ambmail": "ambiguous_legacy_mapping",
            "badchars": "numeric_domain",
            "badprogress": "numeric_domain",
            "dupitems": "duplicate_value_in_field",
            "badevents": "ambiguous_legacy_mapping",
        }
        for key, qclass in expected_classes.items():
            entry = self.account_entry(manifest, key)
            self.assertFalse(entry["eligible_for_import"], key)
            self.assertIsNone(entry["envelope_file"], key)
            self.assertEqual(entry["g3_status"], "blocked", key)
            self.assertFalse((self.out / "envelopes" / f"{key}.json").exists(), key)
            recs = [
                r
                for r in manifest["quarantine"]
                if r.get("account_token") == key and r["class"] == qclass
            ]
            self.assertGreaterEqual(len(recs), 1, (key, qclass))
            self.assertTrue(all(r["blocking"] for r in recs), key)
            self.assertIn(qclass, ";".join(entry["exclusion_reasons"]), key)
        # badstory is scan-blocked (unsupported schema) and still excluded.
        badstory = self.account_entry(manifest, "badstory")
        self.assertFalse(badstory["eligible_for_import"])
        self.assertIsNone(badstory["envelope_file"])
        self.assertTrue(any(r["class"] == "unsupported_schema" and r["account_token"] == "badstory" for r in manifest["quarantine"]))
        # good is still built.
        self.assertTrue(self.account_entry(manifest, "good")["eligible_for_import"])
        self.assertTrue((self.out / "envelopes" / "good.json").is_file())
        # Four unowned records remain quarantined and are never accounts.
        self.assertEqual(len(manifest["unowned_records"]), 4)
        self.assertEqual(
            sorted(u["file"] for u in manifest["unowned_records"]),
            ["ach_.json", "newbie_.json", "prog_.json", "progress.json"],
        )
        keys = {a["account_key"] for a in manifest["accounts"]}
        self.assertNotIn("", keys)
        for name in ("prog_.json", "progress.json", "ach_.json", "newbie_.json"):
            recs = [r for r in manifest["quarantine"] if r["file"] == name and r["class"] == "unowned_record"]
            self.assertTrue(recs, name)
            self.assertTrue(all(r["blocking"] for r in recs), name)
        self.assertFalse(manifest["strict_ok"])
        self.assertEqual(manifest["counts"]["unowned_records"], 4)
        # 8 accounts pass the G2 scan and are quarantined by the G3 transform;
        # 3 (badjson, dupkey, badstory) are already scan-blocked.
        self.assertEqual(manifest["counts"]["g3_quarantined_accounts"], 8)
        self.assertGreaterEqual(manifest["counts"]["accounts_blocked"], 3)


class TestProtectedAndUnowned(G3FixtureCase):
    def test_five_protected_holds_and_unowned_quarantined_excluded_from_plan(self):
        for i in range(1, 6):
            self.add_account(f"tester{i}")
        self.add_account("alice")
        self.write_json("prog_.json", prog_doc())
        self.write_json("progress.json", progress_doc(""))
        self.write_json("ach_.json", ach_doc())
        self.write_json("newbie_.json", {"newbies": {}, "stages": {}})

        manifest = self.build()
        self.assertEqual(manifest["counts"]["protected_holds"], 5)
        self.assertEqual(manifest["counts"]["unowned_records"], 4)
        self.assertEqual(manifest["counts"]["envelopes_written"], 1)
        self.assertEqual(len(manifest["protected_holds"]), 5)
        for i in range(1, 6):
            key = f"tester{i}"
            entry = self.account_entry(manifest, key)
            self.assertTrue(entry["protected"])
            self.assertEqual(entry["candidate_status"], "protected_hold")
            self.assertFalse(entry["eligible_for_import"])
            self.assertIsNone(entry["envelope_file"])
            self.assertFalse((self.out / "envelopes" / f"{key}.json").exists())
            self.assertIn("protected_hold", entry["exclusion_reasons"])
            recs = [
                r for r in manifest["quarantine"]
                if r.get("account_token") == key and r["class"] == "protected_account_hold"
            ]
            self.assertEqual(len(recs), 1)
            self.assertTrue(recs[0]["blocking"])
            self.assertEqual(recs[0]["disposition"], "protected_hold")
        self.assertTrue((self.out / "envelopes" / "alice.json").is_file())
        self.assertFalse(manifest["strict_ok"])

        plan = g3.build_import_plan(self.out / "manifest.json", self.root / "plan")
        self.assertTrue(plan["dry_run_only"])
        self.assertFalse(plan["executed"])
        self.assertEqual(plan["database_commands_executed"], 0)
        self.assertEqual(plan["counts"]["commands"], 1)
        self.assertEqual([c["account_key"] for c in plan["commands"]], ["alice"])
        self.assertEqual(plan["counts"]["protected_hold_excluded"], 5)
        self.assertEqual(plan["counts"]["protected_included"], 0)
        self.assertEqual(plan["counts"]["unowned_records_excluded"], 4)
        self.assertEqual(len(plan["protected_holds"]), 5)
        self.assertFalse(plan["strict_ok"])
        planned_keys = {c["account_key"] for c in plan["commands"]}
        for i in range(1, 6):
            self.assertNotIn(f"tester{i}", planned_keys)
        for cmd in plan["commands"]:
            self.assertNotIn("tester", cmd["command"])

        rc, _, _ = self.run_main([
            "build-envelopes", "--data-dir", str(self.data), "--out-dir", str(self.root / "out_cli"), "--strict"
        ])
        self.assertEqual(rc, 1)
        rc, _, _ = self.run_main([
            "plan-import", "--manifest", str(self.out / "manifest.json"),
            "--out-dir", str(self.root / "plan_cli"), "--strict"
        ])
        self.assertEqual(rc, 1)

    def test_account_map_uuid_mapping_and_plan_command(self):
        self.add_account("alice")
        self.add_account("qa_bob")  # synthetic account
        mapping = {"alice": "12345678-1234-5678-1234-567812345678"}
        map_path = self.root / "map.json"
        map_path.write_text(json.dumps(mapping), encoding="utf-8")
        manifest = self.build(account_map=g3.load_account_map(map_path))
        alice = self.account_entry(manifest, "alice")
        self.assertEqual(alice["account_uuid"], mapping["alice"])
        self.assertEqual(alice["account_uuid_source"], "account_map")
        self.assertIsNone(alice["account_uuid_placeholder"])
        self.assertEqual(alice["ownership"]["mapping_source"], "account_map")
        bob = self.account_entry(manifest, "qa_bob")
        self.assertIsNone(bob["account_uuid"])
        self.assertTrue(bob["synthetic"])
        self.assertEqual(manifest["counts"]["account_uuid_mapped"], 1)
        self.assertEqual(manifest["counts"]["account_uuid_unmapped"], 1)

        plan = g3.build_import_plan(self.out / "manifest.json", self.root / "plan1")
        self.assertEqual(plan["counts"]["commands"], 2)
        by_key = {c["account_key"]: c for c in plan["commands"]}
        self.assertEqual(by_key["alice"]["account_uuid"], mapping["alice"])
        self.assertEqual(by_key["alice"]["requires"], [])
        self.assertEqual(
            by_key["alice"]["command_argv"][:5],
            ["tinsley-db", "g3-import-state", "--account-id", mapping["alice"], "--file"],
        )
        argv = by_key["alice"]["command_argv"]
        self.assertIn("--import-run", argv)
        run_uuid = argv[argv.index("--import-run") + 1]
        import uuid as _uuid
        self.assertEqual(str(_uuid.UUID(run_uuid)), run_uuid)
        self.assertEqual(run_uuid, by_key["alice"]["run_id"])
        self.assertIn("--source-sha256", argv)
        self.assertEqual(argv[argv.index("--source-sha256") + 1], alice["envelope_sha256"])
        self.assertEqual(argv[argv.index("--file") + 1], "envelopes/alice.json")
        self.assertIn("--source-file", argv)
        self.assertEqual(by_key["alice"]["import_run"], run_uuid)
        self.assertEqual(by_key["alice"]["source_sha256"], alice["envelope_sha256"])
        self.assertEqual(
            by_key["alice"]["repeatable_by"], ["account_id", "source_sha256", "import_run"]
        )
        self.assertEqual(by_key["alice"]["envelope_sha256"], alice["envelope_sha256"])
        self.assertEqual(by_key["xia" if False else "qa_bob"]["account_uuid_placeholder"], g3.ACCOUNT_UUID_PLACEHOLDER)
        self.assertEqual(by_key["qa_bob"]["requires"], ["account_uuid_mapping"])
        self.assertTrue(by_key["alice"]["repeatable_by"])
        # Deterministic run id and plan bytes.
        plan2 = g3.build_import_plan(self.out / "manifest.json", self.root / "plan2")
        self.assertEqual(by_key["alice"]["run_id"], {c["account_key"]: c for c in plan2["commands"]}["alice"]["run_id"])
        self.assertEqual(
            (self.root / "plan1" / "g3-import-plan.json").read_bytes(),
            (self.root / "plan2" / "g3-import-plan.json").read_bytes(),
        )


class TestDeterminismAndSafety(G3FixtureCase):
    def test_deterministic_repeatable_and_source_immutable(self):
        self.add_account("alice")
        self.add_account("qa_bob")
        self.write_text("tasks.json", "{}")
        before = snapshot_tree(self.data)
        out1 = self.root / "out1"
        out2 = self.root / "out2"
        m1 = self.build(out1)
        m2 = self.build(out2)
        self.assertEqual(snapshot_tree(self.data), before)
        for name in ("manifest.json", "build-envelopes-summary.txt", "envelopes/alice.json", "envelopes/qa_bob.json"):
            self.assertEqual((out1 / name).read_bytes(), (out2 / name).read_bytes(), name)
        self.assertEqual(m1, m2)
        # Rebuilding into the same directory is stable (stale envelope files removed).
        self.build(out1)
        self.assertEqual((out1 / "manifest.json").read_bytes(), (out2 / "manifest.json").read_bytes())

        p1 = g3.build_import_plan(out1 / "manifest.json", self.root / "plan1")
        p2 = g3.build_import_plan(out1 / "manifest.json", self.root / "plan2")
        self.assertEqual(p1, p2)
        self.assertEqual(
            (self.root / "plan1" / "g3-import-plan.json").read_bytes(),
            (self.root / "plan2" / "g3-import-plan.json").read_bytes(),
        )
        r1 = g3.reconcile_state(out1 / "manifest.json", state_dir=out1, out_dir=self.root / "rec1")
        r2 = g3.reconcile_state(out1 / "manifest.json", state_dir=out1, out_dir=self.root / "rec2")
        self.assertTrue(r1["ok"])
        self.assertEqual(r1, r2)
        self.assertEqual(
            (self.root / "rec1" / "g3-reconcile-report.json").read_bytes(),
            (self.root / "rec2" / "g3-reconcile-report.json").read_bytes(),
        )
        self.assertEqual(snapshot_tree(self.data), before)

    def test_cli_end_to_end_and_out_dir_inside_data_refused(self):
        self.add_account("alice")
        before = snapshot_tree(self.data)
        rc, stdout, stderr = self.run_main([
            "build-envelopes", "--data-dir", str(self.data), "--out-dir", str(self.out), "--strict"
        ])
        self.assertEqual(rc, 0, stderr)
        self.assertIn("Legacy G3 build-envelopes summary", stdout)
        self.assertTrue((self.out / "manifest.json").is_file())
        plan_out = self.root / "plan"
        rc, stdout, stderr = self.run_main([
            "plan-import", "--manifest", str(self.out / "manifest.json"), "--out-dir", str(plan_out), "--strict"
        ])
        self.assertEqual(rc, 0, stderr)
        self.assertIn("Legacy G3 import plan summary", stdout)
        self.assertFalse((plan_out / "g3-import-plan.json").read_text(encoding="utf-8").count('"executed": true'))
        rec_out = self.root / "rec"
        rc, stdout, stderr = self.run_main([
            "reconcile-state", "--manifest", str(self.out / "manifest.json"),
            "--state-dir", str(self.out), "--out-dir", str(rec_out)
        ])
        self.assertEqual(rc, 0, stderr)
        self.assertIn("result: ok", stdout)
        self.assertTrue((rec_out / "g3-reconcile-report.json").is_file())
        self.assertEqual(snapshot_tree(self.data), before)

        # Output directory inside data/ is refused for all G3 writing commands.
        for out in (self.data, self.data / "out", self.data / "logs" / "out"):
            rc, _, _ = self.run_main([
                "build-envelopes", "--data-dir", str(self.data), "--out-dir", str(out)
            ])
            self.assertEqual(rc, 2)
            rc, _, _ = self.run_main([
                "plan-import", "--manifest", str(self.out / "manifest.json"), "--out-dir", str(out)
            ])
            self.assertEqual(rc, 2)
            rc, _, _ = self.run_main([
                "reconcile-state", "--manifest", str(self.out / "manifest.json"),
                "--state-dir", str(self.out), "--out-dir", str(out)
            ])
            self.assertEqual(rc, 2)
        self.assertEqual(snapshot_tree(self.data), before)

    def test_subprocess_cli_synthetic_copy(self):
        self.add_account("alice")
        copy_data = self.root / "copy_data"
        shutil.copytree(self.data, copy_data)
        before = snapshot_tree(copy_data)
        out = self.root / "sub_out"
        proc = subprocess.run(
            [
                sys.executable,
                str(MIGRATION_DIR / "legacy_migrate.py"),
                "build-envelopes",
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
        self.assertIn("envelopes written: 1", proc.stdout)
        self.assertTrue((out / "manifest.json").is_file())
        self.assertTrue((out / "envelopes" / "alice.json").is_file())
        self.assertEqual(snapshot_tree(copy_data), before)


class TestReconcileState(G3FixtureCase):
    def test_reconcile_match_and_mismatch_detection(self):
        self.add_account("alice")
        self.add_account("bob")
        manifest = self.build()
        self.assertEqual(manifest["counts"]["envelopes_written"], 2)

        r_ok = g3.reconcile_state(self.out / "manifest.json", state_dir=self.out, out_dir=self.root / "rec_ok")
        self.assertTrue(r_ok["ok"])
        self.assertEqual(r_ok["counts"]["matched"], 2)
        self.assertEqual(r_ok["checks_passed"], r_ok["checks_total"])
        self.assertEqual(r_ok["counts"]["protected_in_destination"], 0)

        # Copy destination state examples and mutate one envelope.
        state_dir = self.root / "state"
        shutil.copytree(self.out / "envelopes", state_dir)
        alice_path = state_dir / "alice.json"
        alice = json.loads(alice_path.read_text(encoding="utf-8"))
        alice["wallet"] = 999
        alice_path.write_text(json.dumps(alice, sort_keys=True), encoding="utf-8")
        r_bad = g3.reconcile_state(self.out / "manifest.json", state_dir=state_dir, out_dir=self.root / "rec_bad")
        self.assertFalse(r_bad["ok"])
        self.assertEqual(r_bad["counts"]["matched"], 1)
        self.assertEqual(r_bad["counts"]["mismatched"], 1)
        by_key = {a["account_key"]: a for a in r_bad["accounts"]}
        self.assertFalse(by_key["alice"]["hash_equal"])
        self.assertFalse(by_key["alice"]["semantic_equal"])
        self.assertEqual(by_key["alice"]["status"], "mismatch")
        self.assertTrue(any(d.get("path") == "wallet" for d in by_key["alice"]["diffs"]))
        self.assertTrue(by_key["bob"]["hash_equal"])
        equality_check = next(c for c in r_bad["checks"] if c["name"] == "semantic_and_hash_equality")
        self.assertFalse(equality_check["ok"])

        # State-file account map format matches.
        state_file = self.root / "state_map.json"
        state_file.write_text(
            json.dumps(
                {
                    "alice": json.loads((self.out / "envelopes" / "alice.json").read_text(encoding="utf-8")),
                    "bob": json.loads((self.out / "envelopes" / "bob.json").read_text(encoding="utf-8")),
                },
                sort_keys=True,
            ),
            encoding="utf-8",
        )
        r_map = g3.reconcile_state(self.out / "manifest.json", state_file=state_file)
        self.assertTrue(r_map["ok"])

        # DB-export style accounts list with wrappers and declared hashes.
        alice_env = json.loads((self.out / "envelopes" / "alice.json").read_text(encoding="utf-8"))
        bob_env = json.loads((self.out / "envelopes" / "bob.json").read_text(encoding="utf-8"))
        export_file = self.root / "db_export.json"
        export_file.write_text(
            json.dumps(
                {
                    "accounts": [
                        {
                            "account_key": "alice",
                            "envelope": alice_env,
                            "envelope_sha256": g3.envelope_sha256(alice_env),
                        },
                        {
                            "account_key": "bob",
                            "envelope": bob_env,
                            "envelope_sha256": "0" * 64,
                        },
                    ]
                },
                sort_keys=True,
            ),
            encoding="utf-8",
        )
        r_export = g3.reconcile_state(self.out / "manifest.json", state_file=export_file)
        self.assertFalse(r_export["ok"])
        eq = next(c for c in r_export["checks"] if c["name"] == "semantic_and_hash_equality")
        self.assertFalse(eq["ok"])
        self.assertEqual(eq["details"]["declared_hash_mismatches"][0]["account_key"], "bob")

        # Missing destination account.
        (state_dir / "bob.json").unlink()
        r_missing = g3.reconcile_state(self.out / "manifest.json", state_dir=state_dir)
        self.assertFalse(r_missing["ok"])
        self.assertEqual(r_missing["missing_accounts"], ["bob"])

        # Source envelope tampering is detected.
        alice_src = self.out / "envelopes" / "alice.json"
        original = alice_src.read_bytes()
        tampered = json.loads(original.decode("utf-8"))
        tampered["wallet"] = 12345
        alice_src.write_text(json.dumps(tampered, sort_keys=True), encoding="utf-8")
        r_src = g3.reconcile_state(self.out / "manifest.json", state_dir=self.out)
        self.assertFalse(r_src["ok"])
        src_check = next(c for c in r_src["checks"] if c["name"] == "source_envelope_integrity")
        self.assertFalse(src_check["ok"])
        alice_src.write_bytes(original)

    def test_single_envelope_state_file_and_protected_in_destination(self):
        self.add_account("alice")
        self.add_account("tester1")
        self.build()
        alice_env = json.loads((self.out / "envelopes" / "alice.json").read_text(encoding="utf-8"))
        single = self.root / "single.json"
        single.write_text(json.dumps(alice_env, sort_keys=True), encoding="utf-8")
        r_single = g3.reconcile_state(self.out / "manifest.json", state_file=single)
        self.assertTrue(r_single["ok"])
        self.assertEqual(r_single["counts"]["matched"], 1)

        # Destination containing a protected-hold account fails the exclusion check.
        bad_dest = self.root / "bad_dest.json"
        bad_dest.write_text(json.dumps({"alice": alice_env, "tester1": alice_env}, sort_keys=True), encoding="utf-8")
        r_bad = g3.reconcile_state(self.out / "manifest.json", state_file=bad_dest)
        self.assertFalse(r_bad["ok"])
        chk = next(c for c in r_bad["checks"] if c["name"] == "no_excluded_or_protected_accounts_in_destination")
        self.assertFalse(chk["ok"])
        self.assertEqual(chk["details"]["protected_in_destination"][0]["account_key"], "tester1")
        self.assertEqual(r_bad["counts"]["protected_in_destination"], 1)

    def test_db_url_engine_is_read_only_mocked_and_never_prints_secret(self):
        self.add_account("alice")
        self.build()
        alice_env = json.loads((self.out / "envelopes" / "alice.json").read_text(encoding="utf-8"))
        export_payload = json.dumps(
            {
                "accounts": [
                    {
                        "account_key": "alice",
                        "account_uuid": "12345678-1234-5678-1234-567812345678",
                        "envelope": alice_env,
                    }
                ]
            }
        )
        fake_proc = mock.Mock(returncode=0, stdout=export_payload + "\n", stderr="")
        secret_url = "postgresql://tinsley:supersecret@127.0.0.1:5432/tinsley"
        with mock.patch.object(g3.shutil, "which", return_value="/usr/bin/psql"), mock.patch.object(
            g3.subprocess, "run", return_value=fake_proc
        ) as run_mock:
            report = g3.reconcile_state(
                self.out / "manifest.json",
                db_url=secret_url,
                out_dir=self.root / "rec_db",
            )
        self.assertTrue(report["ok"])
        self.assertEqual(report["state_source"]["kind"], "db_url_read_only")
        self.assertFalse(report["state_source"]["db_url_printed"])
        args, kwargs = run_mock.call_args
        cmd = args[0]
        self.assertEqual(cmd[0], "/usr/bin/psql")
        self.assertIn("default_transaction_read_only = on", cmd[-1])
        self.assertIn("SELECT", cmd[-1])
        self.assertNotIn("supersecret", json.dumps(report))
        self.assertNotIn("supersecret", (self.root / "rec_db" / "g3-reconcile-report.json").read_text(encoding="utf-8"))
        self.assertIn("default_transaction_read_only=on", kwargs["env"]["PGOPTIONS"])

        # SQL guard rejects mutating/multi-statement input.
        self.assertEqual(g3.validate_read_only_sql("SELECT 1"), "SELECT 1")
        self.assertEqual(g3.validate_read_only_sql("WITH x AS (SELECT 1) SELECT * FROM x;"), "WITH x AS (SELECT 1) SELECT * FROM x")
        for bad in (
            "DELETE FROM game.accounts",
            "SELECT 1; DROP TABLE game.accounts",
            "UPDATE game.accounts SET state_rev = 1",
            "SELECT 1; SELECT 2",
            "",
        ):
            with self.assertRaises(g3.EnvelopeError, msg=bad):
                g3.validate_read_only_sql(bad)


if __name__ == "__main__":
    unittest.main()

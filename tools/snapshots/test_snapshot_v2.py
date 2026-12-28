#!/usr/bin/env python3
"""Unit tests for tools/snapshots/snapshot_v2.py.

All fixtures are synthetic and live in temporary directories; no real data/,
data/checkpoints or database state is touched.

Run:
    python -m unittest discover -s tools/snapshots -p "test_*.py" -v
    python tools/snapshots/test_snapshot_v2.py
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import snapshot_v2 as sv2  # noqa: E402

SCRIPT = HERE / "snapshot_v2.py"
ACCOUNT = "testacct"
ACCOUNT_ID = "11111111-2222-4333-8444-555555555555"
CREATED_MS = 1700000000123


def write_files(base: Path, mapping: dict[str, bytes | str]) -> None:
    base.mkdir(parents=True, exist_ok=True)
    for name, content in mapping.items():
        p = base / name
        if isinstance(content, str):
            content = content.encode("utf-8")
        p.write_bytes(content)


def make_fixture(base: Path, account: str = ACCOUNT) -> Path:
    """A data dir with every known family plus excluded artifacts."""
    data = base / "data"
    files: dict[str, bytes | str] = {}
    for i, fam in enumerate(sv2.SAVE_FAMILIES):
        files[f"{fam}_{account}.json"] = json.dumps({"family": fam, "n": i})
    for sub in sv2.PROGRESS_SUBFILES:
        files[f"progress_{account}_{sub}.json"] = json.dumps({"sub": sub})
    files[f"progress_{account}.json.bak"] = json.dumps({"backup": True})
    # Excluded artifacts (must never be captured):
    files[f"progress_{account}.json.pre_edit"] = "{}"
    files[f"progress_{account}.json.tmp"] = "{}"
    files[f".hidden_{account}.json"] = "{}"
    files[f"wallet_{account}.json.bak2"] = "{}"
    files["progress_other.json"] = "{}"
    files["progress_other_chars.json"] = "{}"
    files[f"wallet_{account}x.json"] = "{}"
    files["a_note.txt"] = "not a save"
    files["serve.json"] = "{}"
    write_files(data, files)
    (data / "subdir").mkdir()
    (data / "subdir" / f"wallet_{account}.json").write_text("{}", encoding="utf-8")
    return data


def expected_captured(account: str = ACCOUNT) -> list[str]:
    out = [f"{fam}_{account}.json" for fam in sv2.SAVE_FAMILIES]
    out += [f"progress_{account}_{sub}.json" for sub in sv2.PROGRESS_SUBFILES]
    out.append(f"progress_{account}.json.bak")
    return sorted(out)


def snapshot_fingerprint(snap_dir: Path) -> list[tuple[str, str]]:
    """(relative posix path, sha256) for every file under snap_dir."""
    out = []
    for p in sorted(snap_dir.rglob("*")):
        if p.is_file():
            out.append((p.relative_to(snap_dir).as_posix(), sv2.sha256_file(p)))
    return out


def dir_fingerprint(d: Path) -> dict[str, str]:
    return {
        p.name: sv2.sha256_file(p)
        for p in sorted(d.iterdir())
        if p.is_file()
    }


class SnapshotV2TestCase(unittest.TestCase):
    maxDiff = None

    def setUp(self):
        self._td = tempfile.TemporaryDirectory(prefix="snapv2test_")
        self.base = Path(self._td.name)
        self.data = make_fixture(self.base)
        self.snaps = self.base / "snapshots"
        self.snaps.mkdir()

    def tearDown(self):
        self._td.cleanup()

    # -- helpers ---------------------------------------------------------

    def create(self, name="snap1", account=None, **kw):
        params = dict(
            account_id=ACCOUNT_ID,
            kind="synthetic_fixture",
            source="unittest",
            created_at_ms=CREATED_MS,
            source_revision="none",
        )
        params.update(kw)
        return sv2.create_snapshot(self.data, self.snaps, account or ACCOUNT, name, **params)

    def snap(self, name="snap1") -> Path:
        return self.snaps / name

    def load_manifest_dict(self, snap_dir: Path) -> dict:
        return json.loads((snap_dir / "manifest.json").read_text(encoding="utf-8"))

    def rewrite_manifest(self, snap_dir: Path, manifest: dict) -> None:
        (snap_dir / "manifest.json").write_text(
            json.dumps(manifest, indent=2, sort_keys=True), encoding="utf-8"
        )

    def assertInvalid(self, snap_dir: Path, needle: str | None = None):
        errors = sv2.validate_snapshot(snap_dir)
        self.assertTrue(errors, "expected validation errors, got none")
        if needle is not None:
            joined = " | ".join(errors)
            self.assertIn(needle, joined, f"errors were: {joined}")
        return errors

    def fresh_snapshot(self, name="snap1", **kw) -> Path:
        self.create(name, **kw)
        return self.snap(name)

    # -- create / manifest completeness ---------------------------------

    def test_manifest_completeness_and_exclusions(self):
        before = dir_fingerprint(self.data)
        manifest = self.create()
        snap = self.snap()
        self.assertEqual(sv2.validate_snapshot(snap), [])
        self.assertEqual(sorted(e["name"] for e in manifest["payloads"]), expected_captured())
        # Exactly the known families + progress subfiles + one .bak.
        self.assertEqual(manifest["totals"]["file_count"], len(expected_captured()))
        total = sum(p.stat().st_size for p in self.data.iterdir()
                    if p.is_file() and p.name in expected_captured())
        self.assertEqual(manifest["totals"]["total_bytes"], total)
        # Excluded artifacts never appear anywhere in the manifest.
        raw_manifest = (snap / "manifest.json").read_text(encoding="utf-8")
        for banned in (".pre_edit", ".json.tmp", "txn_", ".hidden_", "other",
                       "subdir", "a_note", "serve.json", ".bak2"):
            self.assertNotIn(banned, raw_manifest)
        # Every payload's sha256 matches the bytes and the filename.
        for e in manifest["payloads"]:
            raw = (self.data / e["name"]).read_bytes()
            self.assertEqual(e["sha256"], sv2.sha256_bytes(raw))
            self.assertEqual(e["size"], len(raw))
            self.assertEqual(e["payload"], f"payloads/{e['sha256']}.json")
            self.assertEqual((snap / e["payload"]).read_bytes(), raw)
            self.assertRegex(e["sha256"], r"^[0-9a-f]{64}$")
            self.assertIsInstance(e["size"], int)
            self.assertIsInstance(e["name"], str)
        # Root layout is exactly manifest.json + payloads/.
        self.assertEqual(sorted(p.name for p in snap.iterdir()), ["manifest.json", "payloads"])
        for p in (snap / "payloads").iterdir():
            self.assertRegex(p.name, r"^[0-9a-f]{64}\.json$")
        # Explicit identity, versioning, metadata, consistency block.
        self.assertEqual(manifest["format"], "tinsley-account-snapshot")
        self.assertEqual(manifest["snapshot_version"], 2)
        self.assertEqual(manifest["schema_version"], 2)
        self.assertEqual(manifest["account"], {"account_id": ACCOUNT_ID, "legacy_key": ACCOUNT})
        self.assertEqual(manifest["created_at_ms"], CREATED_MS)
        self.assertEqual(manifest["created_at_utc"], sv2.utc_from_ms(CREATED_MS))
        self.assertEqual(manifest["kind"], "synthetic_fixture")
        self.assertEqual(manifest["source"], "unittest")
        self.assertFalse(manifest["protected"])
        self.assertIs(manifest["consistency"]["multi_file_atomic"], False)
        self.assertIs(manifest["consistency"]["manifest_written_last_atomically"], True)
        self.assertEqual(manifest["consistency"]["scope"], "single_account")
        self.assertEqual(manifest["consistency"]["mode"], "offline_quiescent")
        self.assertEqual(manifest["tool"], {"name": "snapshot_v2", "version": "2.0.0"})
        self.assertEqual(manifest["source_revision"],
                         {"git_commit": None, "git_branch": None, "git_dirty": None})
        self.assertEqual(manifest["payload_digest"],
                         sv2.compute_payload_digest(manifest["payloads"]))
        # Manifest references no files outside the snapshot and no traversal.
        for e in manifest["payloads"]:
            self.assertNotIn("..", e["payload"])
            self.assertFalse(e["name"].startswith("/"))
        # Source immutability: create never modifies the data dir.
        self.assertEqual(dir_fingerprint(self.data), before)
        # Manifest is deterministic bytes.
        self.assertEqual((snap / "manifest.json").read_bytes(),
                         sv2.manifest_bytes(manifest))
        # Inspect round-trips.
        info = sv2.inspect_snapshot(snap)
        self.assertTrue(info["valid"])
        self.assertEqual(info["name"], "snap1")
        self.assertEqual(info["totals"], manifest["totals"])

    def test_deterministic_output(self):
        self.create("snapA")
        snaps2 = self.base / "snapshots2"
        snaps2.mkdir()
        sv2.create_snapshot(
            self.data, snaps2, ACCOUNT, "snapA", account_id=ACCOUNT_ID,
            kind="synthetic_fixture", source="unittest", created_at_ms=CREATED_MS,
            source_revision="none",
        )
        a, b = self.snap("snapA"), snaps2 / "snapA"
        self.assertEqual((a / "manifest.json").read_bytes(), (b / "manifest.json").read_bytes())
        self.assertEqual(snapshot_fingerprint(a), snapshot_fingerprint(b))

    def test_deduplicated_payload_for_identical_content(self):
        # Two files with identical bytes share a single content-addressed payload.
        (self.data / f"mail_{ACCOUNT}.json").write_bytes(
            (self.data / f"guide_{ACCOUNT}.json").read_bytes()
        )
        manifest = self.create()
        by_name = {e["name"]: e for e in manifest["payloads"]}
        self.assertEqual(by_name[f"mail_{ACCOUNT}.json"]["sha256"],
                         by_name[f"guide_{ACCOUNT}.json"]["sha256"])
        payload_files = [p.name for p in (self.snap() / "payloads").iterdir()]
        self.assertEqual(len(payload_files), len(set(payload_files)))
        self.assertEqual(sv2.validate_snapshot(self.snap()), [])

    def test_create_refuses_existing_destination(self):
        self.create()
        before = snapshot_fingerprint(self.snap())
        with self.assertRaises(sv2.SnapshotRefusal):
            self.create()
        self.assertEqual(snapshot_fingerprint(self.snap()), before)

    def test_create_refuses_invalid_json_and_leaves_nothing(self):
        (self.data / f"wallet_{ACCOUNT}.json").write_text("{not json", encoding="utf-8")
        with self.assertRaises(sv2.SnapshotError):
            self.create("badjson")
        self.assertFalse(self.snap("badjson").exists())
        self.assertEqual([p.name for p in self.snaps.iterdir()], [])

    def test_create_refuses_duplicate_json_keys(self):
        (self.data / f"wallet_{ACCOUNT}.json").write_text('{"a": 1, "a": 2}', encoding="utf-8")
        with self.assertRaises(sv2.SnapshotError):
            self.create("dupkeys")
        self.assertFalse(self.snap("dupkeys").exists())

    def test_create_refuses_non_finite_json(self):
        (self.data / f"wallet_{ACCOUNT}.json").write_text('{"a": NaN}', encoding="utf-8")
        with self.assertRaises(sv2.SnapshotError):
            self.create("nan")
        self.assertFalse(self.snap("nan").exists())

    def test_create_refuses_no_known_files(self):
        empty = self.base / "emptydata"
        empty.mkdir()
        (empty / "readme.txt").write_text("x", encoding="utf-8")
        with self.assertRaises(sv2.SnapshotError):
            sv2.create_snapshot(empty, self.snaps, ACCOUNT, "empty", account_id=ACCOUNT_ID,
                                created_at_ms=CREATED_MS, source_revision="none")
        self.assertFalse(self.snap("empty").exists())

    def test_create_refuses_unsafe_args(self):
        for bad_name in ("..", "../evil", "a/b", ".hidden", "", "x" * 97, "a\\b", "a b"):
            with self.assertRaises(sv2.SnapshotError):
                sv2.create_snapshot(self.data, self.snaps, ACCOUNT, bad_name,
                                    account_id=ACCOUNT_ID, created_at_ms=CREATED_MS,
                                    source_revision="none")
        for bad_account in ("../x", "a/b", "", "a b", ".x", "x" * 97):
            with self.assertRaises(sv2.SnapshotError):
                sv2.create_snapshot(self.data, self.snaps, bad_account, "ok",
                                    account_id=ACCOUNT_ID, created_at_ms=CREATED_MS,
                                    source_revision="none")
        for bad_id in ("", "../x", "a/b", "a b", "x" * 129, ".x", "-x"):
            with self.assertRaises(sv2.SnapshotError):
                sv2.create_snapshot(self.data, self.snaps, ACCOUNT, "ok",
                                    account_id=bad_id, created_at_ms=CREATED_MS,
                                    source_revision="none")
        self.assertEqual([p.name for p in self.snaps.iterdir()], [])

    def test_create_refuses_invalid_metadata(self):
        with self.assertRaises(sv2.SnapshotError):
            self.create("badkind", kind="nonsense")
        with self.assertRaises(sv2.SnapshotError):
            self.create("badts", created_at_ms=0)
        with self.assertRaises(sv2.SnapshotError):
            self.create("boolts", created_at_ms=True)
        with self.assertRaises(sv2.SnapshotError):
            self.create("badrev", source_revision="svn")
        self.assertEqual([p.name for p in self.snaps.iterdir()], [])

    def test_create_pending_journal_refused_and_override(self):
        (self.data / f"txn_{ACCOUNT}_finalize.json").write_text("{}", encoding="utf-8")
        with self.assertRaises(sv2.SnapshotRefusal):
            self.create("blocked")
        self.assertFalse(self.snap("blocked").exists())
        manifest = self.create("allowed", allow_pending=True)
        self.assertEqual(len(manifest["payloads"]), len(expected_captured()))
        # The journal itself is never captured.
        self.assertNotIn("txn_", json.dumps(manifest))

    def test_create_failpoint_leaves_no_partial_snapshot(self):
        with self.assertRaises(sv2.SnapshotError):
            self.create("partial", fail_after_payloads=2)
        self.assertFalse(self.snap("partial").exists())
        self.assertEqual([p.name for p in self.snaps.iterdir()], [])

    def test_create_source_revision_git_mode(self):
        manifest = sv2.create_snapshot(
            self.data, self.snaps, ACCOUNT, "gitrev", account_id=ACCOUNT_ID,
            created_at_ms=CREATED_MS, source_revision="git",
        )
        rev = manifest["source_revision"]
        self.assertEqual(set(rev), {"git_commit", "git_branch", "git_dirty"})
        if rev["git_commit"] is not None:
            self.assertRegex(rev["git_commit"], r"^[0-9a-f]{40}$")
            self.assertIsInstance(rev["git_dirty"], bool)
        self.assertEqual(sv2.validate_snapshot(self.snap("gitrev")), [])

    def test_protected_flag_rules(self):
        for name, account in (
            ("tester5_restore", ACCOUNT),
            ("pre_blueprint_snap", ACCOUNT),
            ("x_protected_y", ACCOUNT),
            ("qa_tester1", ACCOUNT),
        ):
            m = self.create(name, account=account)
            self.assertTrue(m["protected"], name)
        m = self.create("normal1", protected_override=True)
        self.assertTrue(m["protected"])
        m = self.create("tester10_snap")
        self.assertFalse(m["protected"])
        (self.data / f"wallet_{ACCOUNT}.json").write_text("{\"w\": 1}", encoding="utf-8")
        t2data = self.base / "t2data"
        t2data.mkdir()
        (t2data / "wallet_tester2.json").write_text("{\"w\": 1}", encoding="utf-8")
        m = sv2.create_snapshot(
            t2data, self.base / "snapshots3", "tester2", "acct_snap",
            account_id=ACCOUNT_ID, created_at_ms=CREATED_MS, source_revision="none",
        )
        self.assertTrue(m["protected"])

    def test_selector_matches_v1_rules(self):
        for fam in sv2.SAVE_FAMILIES:
            self.assertTrue(sv2.is_account_file_name(f"{fam}_{ACCOUNT}.json", ACCOUNT))
            self.assertTrue(sv2.is_account_file_name(f"{fam}_{ACCOUNT}.json.bak", ACCOUNT))
        for sub in sv2.PROGRESS_SUBFILES:
            self.assertTrue(sv2.is_account_file_name(f"progress_{ACCOUNT}_{sub}.json", ACCOUNT))
        for bad in (
            f"progress_{ACCOUNT}.json.pre_x", f"progress_{ACCOUNT}.json.tmp",
            f".progress_{ACCOUNT}.json", f"txn_{ACCOUNT}_finalize.json",
            "progress_other.json", f"progress_{ACCOUNT}x.json",
            f"wallet_{ACCOUNT}.bak2", f"../wallet_{ACCOUNT}.json",
            f"wallet_{ACCOUNT}.json/x",
        ):
            self.assertFalse(sv2.is_account_file_name(bad, ACCOUNT), bad)

    # -- payload / root tampering ---------------------------------------

    def test_tampered_payload_hash_mismatch(self):
        snap = self.fresh_snapshot()
        victim = sorted((snap / "payloads").iterdir())[0]
        raw = bytearray(victim.read_bytes())
        raw[0] = ord(" ") if raw[0] != ord(" ") else ord("{")
        victim.write_bytes(bytes(raw))
        self.assertInvalid(snap, "sha256 mismatch")

    def test_payload_wrong_size_same_prefix(self):
        snap = self.fresh_snapshot()
        victim = sorted((snap / "payloads").iterdir())[0]
        raw = victim.read_bytes()
        victim.write_bytes(raw[:-1])
        self.assertInvalid(snap, "size mismatch")

    def test_missing_payload(self):
        snap = self.fresh_snapshot()
        victim = sorted((snap / "payloads").iterdir())[0]
        victim.unlink()
        self.assertInvalid(snap, "missing payload file")

    def test_extra_payload_file(self):
        snap = self.fresh_snapshot()
        (snap / "payloads" / ("0" * 64 + ".json")).write_text("{}", encoding="utf-8")
        self.assertInvalid(snap, "unlisted payload file")

    def test_unexpected_named_file_under_payloads(self):
        snap = self.fresh_snapshot()
        (snap / "payloads" / "notes.txt").write_text("x", encoding="utf-8")
        self.assertInvalid(snap, "unexpected file under payloads/")

    def test_extra_directory_under_payloads(self):
        snap = self.fresh_snapshot()
        (snap / "payloads" / "nested").mkdir()
        self.assertInvalid(snap, "unexpected non-file under payloads/")

    def test_extra_root_file_and_dir(self):
        snap = self.fresh_snapshot()
        (snap / "extra.txt").write_text("x", encoding="utf-8")
        self.assertInvalid(snap, "unexpected entry in snapshot root")
        (snap / "extra.txt").unlink()
        (snap / "other").mkdir()
        self.assertInvalid(snap, "unexpected entry in snapshot root")

    def test_payload_invalid_json_even_when_hashes_consistent(self):
        snap = self.fresh_snapshot()
        manifest = self.load_manifest_dict(snap)
        entry = manifest["payloads"][0]
        bad = b"{not-valid-json"
        old_payload = snap / entry["payload"]
        old_payload.unlink()
        new_sha = sv2.sha256_bytes(bad)
        (snap / "payloads" / f"{new_sha}.json").write_bytes(bad)
        entry["sha256"] = new_sha
        entry["size"] = len(bad)
        entry["payload"] = f"payloads/{new_sha}.json"
        manifest["totals"]["total_bytes"] = sum(e["size"] for e in manifest["payloads"])
        manifest["payload_digest"] = sv2.compute_payload_digest(manifest["payloads"])
        self.rewrite_manifest(snap, manifest)
        self.assertInvalid(snap, "invalid JSON")

    def test_missing_manifest(self):
        snap = self.fresh_snapshot()
        (snap / "manifest.json").unlink()
        self.assertInvalid(snap, "missing manifest.json")
        # A payload directory without a manifest (crash before commit) is refused.
        self.assertFalse(sv2.validate_snapshot(snap) == [])

    def test_missing_payloads_dir(self):
        snap = self.fresh_snapshot()
        shutil.rmtree(snap / "payloads")
        self.assertInvalid(snap, "missing payloads/ directory")

    def test_snapshot_dir_missing_or_file(self):
        self.assertTrue(sv2.validate_snapshot(self.base / "nope"))
        f = self.base / "afile"
        f.write_text("x", encoding="utf-8")
        self.assertTrue(sv2.validate_snapshot(f))

    def test_symlink_payload_refused(self):
        snap = self.fresh_snapshot()
        victim = sorted((snap / "payloads").iterdir())[0]
        outside = self.base / "outside.json"
        outside.write_bytes(victim.read_bytes())
        try:
            victim.unlink()
            os.symlink(outside, victim)
        except (OSError, NotImplementedError):
            self.skipTest("symlinks not permitted on this host")
        self.assertInvalid(snap, "symlink")

    # -- manifest tampering ---------------------------------------------

    def test_invalid_manifest_json_and_types(self):
        snap = self.fresh_snapshot()
        good = (snap / "manifest.json").read_text(encoding="utf-8")
        for bad_text in ("", "{", "[]", "null", "\"str\"", "42", "NaN",
                         '{"format": "x", "format": "y"}',
                         good.replace('"snapshot_version": 2', '"snapshot_version": NaN')):
            (snap / "manifest.json").write_text(bad_text, encoding="utf-8")
            self.assertTrue(sv2.validate_snapshot(snap), f"accepted: {bad_text[:60]!r}")
        (snap / "manifest.json").write_text(good, encoding="utf-8")
        self.assertEqual(sv2.validate_snapshot(snap), [])

    def test_duplicate_json_key_in_manifest(self):
        snap = self.fresh_snapshot()
        text = (snap / "manifest.json").read_text(encoding="utf-8")
        text = text.replace('"format": "tinsley-account-snapshot",',
                            '"format": "tinsley-account-snapshot",\n  "format": "tinsley-account-snapshot",', 1)
        (snap / "manifest.json").write_text(text, encoding="utf-8")
        self.assertInvalid(snap, "duplicate JSON key")

    def test_manifest_structure_mutations_refused(self):
        snap = self.fresh_snapshot()
        original = self.load_manifest_dict(snap)
        entry0_name = original["payloads"][0]["name"]
        entry0_sha = original["payloads"][0]["sha256"]

        def mut(fn):
            return fn

        cases = [
            ("wrong format", mut(lambda m: m.__setitem__("format", "other")), "format"),
            ("version 1", mut(lambda m: m.__setitem__("snapshot_version", 1)), "snapshot_version"),
            ("version str", mut(lambda m: m.__setitem__("snapshot_version", "2")), "snapshot_version"),
            ("version bool", mut(lambda m: m.__setitem__("snapshot_version", True)), "snapshot_version"),
            ("schema 1", mut(lambda m: m.__setitem__("schema_version", 1)), "schema_version"),
            ("schema 3", mut(lambda m: m.__setitem__("schema_version", 3)), "schema_version"),
            ("unknown key", mut(lambda m: m.__setitem__("extra", 1)), "unexpected keys"),
            ("missing key", mut(lambda m: m.pop("payload_digest")), "missing keys"),
            ("name unsafe", mut(lambda m: m.__setitem__("name", "../escape")), "name is unsafe"),
            ("name dot", mut(lambda m: m.__setitem__("name", ".hidden")), "name is unsafe"),
            ("kind", mut(lambda m: m.__setitem__("kind", "other")), "kind"),
            ("source type", mut(lambda m: m.__setitem__("source", 5)), "source"),
            ("note type", mut(lambda m: m.__setitem__("provenance_note", [])), "provenance_note"),
            ("created ms zero", mut(lambda m: m.__setitem__("created_at_ms", 0)), "created_at_ms"),
            ("created ms bool", mut(lambda m: m.__setitem__("created_at_ms", True)), "created_at_ms"),
            ("created utc mismatch", mut(lambda m: m.__setitem__("created_at_utc", "2000-01-01T00:00:00.000Z")), "created_at_utc"),
            ("protected str", mut(lambda m: m.__setitem__("protected", "false")), "protected"),
            ("protected int", mut(lambda m: m.__setitem__("protected", 0)), "protected"),
            ("account list", mut(lambda m: m.__setitem__("account", [])), "account"),
            ("account missing key", mut(lambda m: m["account"].pop("account_id")), "account: missing keys"),
            ("account extra key", mut(lambda m: m["account"].__setitem__("x", 1)), "account: unexpected keys"),
            ("account id unsafe", mut(lambda m: m["account"].__setitem__("account_id", "../x")), "account_id"),
            ("account id empty", mut(lambda m: m["account"].__setitem__("account_id", "")), "account_id"),
            ("legacy key unsafe", mut(lambda m: m["account"].__setitem__("legacy_key", "a/b")), "legacy_key"),
            ("legacy key other", mut(lambda m: m["account"].__setitem__("legacy_key", "someoneelse")), "legacy_key"),
            ("consistency atomic", mut(lambda m: m["consistency"].__setitem__("multi_file_atomic", True)), "multi_file_atomic"),
            ("consistency mlast", mut(lambda m: m["consistency"].__setitem__("manifest_written_last_atomically", False)), "manifest_written_last_atomically"),
            ("consistency scope", mut(lambda m: m["consistency"].__setitem__("scope", "multi_account")), "scope"),
            ("consistency mode", mut(lambda m: m["consistency"].__setitem__("mode", "live")), "mode"),
            ("consistency boundary", mut(lambda m: m["consistency"].__setitem__("boundary", "n/a")), "boundary"),
            ("consistency extra", mut(lambda m: m["consistency"].__setitem__("x", 1)), "consistency: unexpected keys"),
            ("tool name", mut(lambda m: m["tool"].__setitem__("name", "x")), "tool.name"),
            ("tool version", mut(lambda m: m["tool"].__setitem__("version", "1.0.0")), "tool.version"),
            ("tool extra", mut(lambda m: m["tool"].__setitem__("x", 1)), "tool: unexpected keys"),
            ("revision missing", mut(lambda m: m["source_revision"].pop("git_dirty")), "source_revision: missing keys"),
            ("revision bad commit", mut(lambda m: m["source_revision"].__setitem__("git_commit", "zz")), "git_commit"),
            ("revision dirty str", mut(lambda m: m["source_revision"].__setitem__("git_dirty", "yes")), "git_dirty"),
            ("payloads empty", mut(lambda m: m.__setitem__("payloads", [])), "payloads"),
            ("payloads dict", mut(lambda m: m.__setitem__("payloads", {})), "payloads"),
            ("payload entry extra", mut(lambda m: m["payloads"][0].__setitem__("x", 1)), "unexpected keys"),
            ("payload entry missing", mut(lambda m: m["payloads"][0].pop("payload")), "missing keys"),
            ("payload name traversal", mut(lambda m: m["payloads"][0].__setitem__("name", "../x.json")), "name is unsafe"),
            ("payload name absolute", mut(lambda m: m["payloads"][0].__setitem__("name", "/abs/wallet_testacct.json")), "name is unsafe"),
            ("payload name other account", mut(lambda m: m["payloads"][0].__setitem__("name", "progress_other.json")), "not a known account file"),
            ("payload name hidden", mut(lambda m: m["payloads"][0].__setitem__("name", ".hidden.json")), "name is unsafe"),
            ("payload sha uppercase", mut(lambda m: m["payloads"][0].__setitem__("sha256", entry0_sha.upper())), "sha256"),
            ("payload sha short", mut(lambda m: m["payloads"][0].__setitem__("sha256", "abc")), "sha256"),
            ("payload path traversal", mut(lambda m: m["payloads"][0].__setitem__("payload", f"payloads/../{entry0_sha}.json")), "payload must equal"),
            ("payload path absolute", mut(lambda m: m["payloads"][0].__setitem__("payload", f"/tmp/{entry0_sha}.json")), "payload must equal"),
            ("payload path mismatch", mut(lambda m: m["payloads"][0].__setitem__("payload", "payloads/" + "0" * 64 + ".json")), "payload must equal"),
            ("payload size negative", mut(lambda m: m["payloads"][0].__setitem__("size", -1)), "size"),
            ("payload size str", mut(lambda m: m["payloads"][0].__setitem__("size", "10")), "size"),
            ("payload size bool", mut(lambda m: m["payloads"][0].__setitem__("size", True)), "size"),
            ("duplicate payload name", mut(lambda m: m["payloads"].append(dict(m["payloads"][0]))), "duplicate payload entry name"),
            ("totals count", mut(lambda m: m["totals"].__setitem__("file_count", 1)), "file_count"),
            ("totals bytes", mut(lambda m: m["totals"].__setitem__("total_bytes", 1)), "total_bytes"),
            ("totals bool", mut(lambda m: m["totals"].__setitem__("file_count", True)), "file_count"),
            ("totals extra", mut(lambda m: m["totals"].__setitem__("x", 1)), "totals: unexpected keys"),
            ("payload digest", mut(lambda m: m.__setitem__("payload_digest", "0" * 64)), "payload_digest"),
        ]
        for label, fn, needle in cases:
            with self.subTest(label=label):
                manifest = json.loads(json.dumps(original))
                fn(manifest)
                self.rewrite_manifest(snap, manifest)
                self.assertInvalid(snap, needle)
        self.rewrite_manifest(snap, original)
        self.assertEqual(sv2.validate_snapshot(snap), [])

    def test_duplicate_payload_name_with_different_sha(self):
        snap = self.fresh_snapshot()
        manifest = self.load_manifest_dict(snap)
        entries = manifest["payloads"]
        # Two entries claiming the same original filename but different payloads.
        dup = dict(entries[1])
        dup["name"] = entries[0]["name"]
        manifest["payloads"].append(dup)
        manifest["totals"]["file_count"] += 1
        manifest["totals"]["total_bytes"] += dup["size"]
        manifest["payload_digest"] = sv2.compute_payload_digest(manifest["payloads"])
        self.rewrite_manifest(snap, manifest)
        self.assertInvalid(snap, "duplicate payload entry name")

    # -- restore --------------------------------------------------------

    def test_restore_success_backup_verify_and_immutability(self):
        snap = self.fresh_snapshot()
        snap_before = snapshot_fingerprint(snap)
        data_before = dir_fingerprint(self.data)
        target = self.base / "target"
        stale = b'{"stale": true}'
        write_files(target, {
            f"progress_{ACCOUNT}.json": stale,
            f"ach_{ACCOUNT}.json": b'{"old": 1}',
            "unrelated.json": "keep me",
            f"progress_other.json": "other account",
        })
        result = sv2.restore_snapshot(snap, target)
        self.assertTrue(result["post_write_verified"])
        self.assertTrue(result["snapshot_intact"])
        self.assertEqual(result["target_account"], ACCOUNT)
        self.assertEqual(len(result["restored_files"]), len(expected_captured()))
        self.assertEqual(result["pre_existing_files"], 2)
        # Restored bytes equal the original account files.
        for name in expected_captured():
            self.assertEqual((target / name).read_bytes(), (self.data / name).read_bytes(), name)
        # Pre-restore backup holds the stale bytes for pre-existing files.
        rb = Path(result["rollback_dir"])
        self.assertTrue(rb.name.startswith(sv2.ROLLBACK_PREFIX))
        self.assertEqual((rb / f"progress_{ACCOUNT}.json").read_bytes(), stale)
        self.assertEqual((rb / f"ach_{ACCOUNT}.json").read_bytes(), b'{"old": 1}')
        self.assertFalse((rb / f"guide_{ACCOUNT}.json").exists())
        rbm = json.loads((rb / "rollback_manifest.json").read_text(encoding="utf-8"))
        self.assertEqual(rbm["snapshot_name"], "snap1")
        existed = {e["name"]: e["existed"] for e in rbm["entries"]}
        self.assertTrue(existed[f"progress_{ACCOUNT}.json"])
        self.assertFalse(existed[f"guide_{ACCOUNT}.json"])
        # Unrelated and other-account files untouched.
        self.assertEqual((target / "unrelated.json").read_bytes(), b"keep me")
        self.assertEqual((target / f"progress_other.json").read_bytes(), b"other account")
        # No temp files left behind.
        self.assertFalse([p.name for p in target.iterdir() if ".tmp_" in p.name])
        # Snapshot and source data never modified.
        self.assertEqual(snapshot_fingerprint(snap), snap_before)
        self.assertEqual(dir_fingerprint(self.data), data_before)
        # Reconcile is clean (rollback dir is ignored by the selector).
        rep = sv2.reconcile_snapshot(snap, target)
        self.assertTrue(rep["in_sync"], rep)
        self.assertEqual(rep["extra_files"], [])
        self.assertEqual(len(rep["rollback_dirs"]), 1)

    def test_restore_over_same_content_is_clean(self):
        snap = self.fresh_snapshot()
        target = self.base / "same"
        write_files(target, {n: (self.data / n).read_bytes() for n in expected_captured()})
        res = sv2.restore_snapshot(snap, target)
        self.assertTrue(res["post_write_verified"])
        self.assertTrue(sv2.reconcile_snapshot(snap, target)["in_sync"])

    def test_restore_rollback_on_partial_failure(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        names = expected_captured()
        existing = {names[0]: b'{"orig": 0}', names[1]: b'{"orig": 1}'}
        write_files(target, existing)
        # fail after writing 3 files (two pre-existing + one newly created).
        with self.assertRaises(sv2.SnapshotError) as ctx:
            sv2.restore_snapshot(snap, target, fail_after_writes=3)
        details = ctx.exception.details
        self.assertTrue(details["rollback_ok"], details)
        self.assertEqual(len(details["written_before_failure"]), 3)
        # Existing files reverted byte-for-byte.
        self.assertEqual((target / names[0]).read_bytes(), existing[names[0]])
        self.assertEqual((target / names[1]).read_bytes(), existing[names[1]])
        # Newly created file removed.
        self.assertFalse((target / names[2]).exists())
        # Files never reached remain absent.
        for n in names[3:]:
            self.assertFalse((target / n).exists(), n)
        # Rollback backup directory still exists as evidence.
        self.assertTrue(Path(details["rollback_dir"]).is_dir())
        self.assertFalse([p.name for p in target.iterdir() if ".tmp_" in p.name])

    def test_restore_rollback_on_first_write_failure(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        names = expected_captured()
        write_files(target, {names[0]: b'{"orig": 0}'})
        with self.assertRaises(sv2.SnapshotError) as ctx:
            sv2.restore_snapshot(snap, target, fail_after_writes=1)
        self.assertTrue(ctx.exception.details["rollback_ok"])
        self.assertEqual((target / names[0]).read_bytes(), b'{"orig": 0}')
        self.assertEqual(sorted(p.name for p in target.iterdir() if p.is_file()), [names[0]])

    def test_restore_rollback_when_post_write_verification_fails(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        names = expected_captured()
        write_files(target, {names[0]: b'{"orig": 0}', names[1]: b'{"orig": 1}'})
        # Simulate a target that becomes corrupt after write by swapping the
        # verify helper via a failpoint-free path: patch _verify_targets.
        orig_verify = sv2._verify_targets

        def corrupt_verify(data_dir, plan):
            return ["injected verification failure"]

        sv2._verify_targets = corrupt_verify
        try:
            with self.assertRaises(sv2.SnapshotError) as ctx:
                sv2.restore_snapshot(snap, target)
        finally:
            sv2._verify_targets = orig_verify
        self.assertTrue(ctx.exception.details["rollback_ok"], ctx.exception.details)
        self.assertEqual(sorted(p.name for p in target.iterdir() if p.is_file()),
                         sorted([names[0], names[1]]))
        self.assertEqual((target / names[0]).read_bytes(), b'{"orig": 0}')
        self.assertEqual((target / names[1]).read_bytes(), b'{"orig": 1}')

    def test_restore_refuses_invalid_snapshot_without_touching_target(self):
        snap = self.fresh_snapshot()
        victim = sorted((snap / "payloads").iterdir())[0]
        victim.write_bytes(victim.read_bytes() + b" ")
        target = self.base / "target"
        write_files(target, {f"progress_{ACCOUNT}.json": b'{"keep": true}'})
        before = dir_fingerprint(target)
        with self.assertRaises(sv2.SnapshotError) as ctx:
            sv2.restore_snapshot(snap, target)
        self.assertIn("invalid snapshot", str(ctx.exception))
        self.assertEqual(dir_fingerprint(target), before)
        self.assertEqual([p.name for p in target.iterdir() if p.is_dir()], [])

    def test_restore_refuses_protected_manifest_and_protected_target(self):
        snap = self.fresh_snapshot("tester5_snap")
        target = self.base / "target"
        target.mkdir()
        with self.assertRaises(sv2.SnapshotRefusal):
            sv2.restore_snapshot(snap, target)
        self.assertEqual([p.name for p in target.iterdir()], [])
        res = sv2.restore_snapshot(snap, target, allow_protected=True)
        self.assertTrue(res["post_write_verified"])
        # Restoring INTO a protected account name is refused without override.
        snap2 = self.fresh_snapshot("plain_snap")
        target2 = self.base / "target2"
        target2.mkdir()
        with self.assertRaises(sv2.SnapshotRefusal):
            sv2.restore_snapshot(snap2, target2, to_account="tester1")
        self.assertEqual([p.name for p in target2.iterdir()], [])
        res2 = sv2.restore_snapshot(snap2, target2, to_account="itest1", allow_protected=False)
        self.assertEqual(res2["target_account"], "itest1")
        self.assertTrue(sv2.reconcile_snapshot(snap2, target2, to_account="itest1")["in_sync"])

    def test_restore_pending_journal_refused_and_override(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        target.mkdir()
        (target / f"txn_{ACCOUNT}_finalize.json").write_text("{}", encoding="utf-8")
        with self.assertRaises(sv2.SnapshotRefusal):
            sv2.restore_snapshot(snap, target)
        self.assertEqual(sorted(p.name for p in target.iterdir()),
                         [f"txn_{ACCOUNT}_finalize.json"])
        res = sv2.restore_snapshot(snap, target, allow_pending=True)
        self.assertTrue(res["post_write_verified"])
        # Reconcile reports the pending journal as drift.
        rep = sv2.reconcile_snapshot(snap, target)
        self.assertFalse(rep["in_sync"])
        self.assertEqual(rep["pending_journal"], [f"txn_{ACCOUNT}_finalize.json"])

    def test_restore_to_account_remap(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        target.mkdir()
        res = sv2.restore_snapshot(snap, target, to_account="clone")
        self.assertEqual(res["target_account"], "clone")
        self.assertEqual(res["legacy_key"], ACCOUNT)
        for name in expected_captured("clone"):
            self.assertEqual((target / name).read_bytes(),
                             (self.data / name.replace("clone", ACCOUNT, 1)).read_bytes(), name)
        # Original account files not created under the snapshot's legacy key.
        self.assertFalse((target / f"progress_{ACCOUNT}.json").exists())
        rep = sv2.reconcile_snapshot(snap, target, to_account="clone")
        self.assertTrue(rep["in_sync"], rep)
        self.assertEqual(rep["extra_files"], [])
        # A pre-existing non-conflicting clone file is preserved and reported.
        (target / "ach_clone.json.bak").write_bytes(b'{"clone": true}')
        rep = sv2.reconcile_snapshot(snap, target, to_account="clone")
        self.assertEqual(rep["extra_files"], ["ach_clone.json.bak"])
        self.assertFalse(rep["in_sync"])

    def test_restore_refuses_symlink_target(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        target.mkdir()
        outside = self.base / "outside.json"
        outside.write_text("{}", encoding="utf-8")
        try:
            os.symlink(outside, target / f"progress_{ACCOUNT}.json")
        except (OSError, NotImplementedError):
            self.skipTest("symlinks not permitted on this host")
        with self.assertRaises(sv2.SnapshotError):
            sv2.restore_snapshot(snap, target)
        self.assertEqual(outside.read_text(encoding="utf-8"), "{}")

    def test_restore_rejects_bad_data_dir(self):
        snap = self.fresh_snapshot()
        with self.assertRaises(sv2.SnapshotError):
            sv2.restore_snapshot(snap, self.base / "does-not-exist")
        f = self.base / "notadir"
        f.write_text("x", encoding="utf-8")
        with self.assertRaises(sv2.SnapshotError):
            sv2.restore_snapshot(snap, f)

    def test_restore_dry_run_writes_nothing(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        write_files(target, {f"progress_{ACCOUNT}.json": b'{"keep": true}'})
        before = dir_fingerprint(target)
        res = sv2.restore_snapshot(snap, target, dry_run=True)
        self.assertTrue(res["dry_run"])
        self.assertEqual(len(res["files"]), len(expected_captured()))
        self.assertEqual(dir_fingerprint(target), before)
        self.assertEqual([p.name for p in target.iterdir() if p.is_dir()], [])

    # -- reconcile ------------------------------------------------------

    def test_reconcile_clean_and_drift_variants(self):
        snap = self.fresh_snapshot()
        target = self.base / "target"
        write_files(target, {n: (self.data / n).read_bytes() for n in expected_captured()})
        rep = sv2.reconcile_snapshot(snap, target)
        self.assertTrue(rep["in_sync"])
        self.assertTrue(rep["snapshot_valid"])
        self.assertEqual(rep["extra_files"], [])
        self.assertTrue(all(it["status"] == "match" for it in rep["files"]))

        # One file differs.
        (target / f"ach_{ACCOUNT}.json").write_text('{"changed": true}', encoding="utf-8")
        rep = sv2.reconcile_snapshot(snap, target)
        self.assertFalse(rep["in_sync"])
        self.assertIn(f"ach_{ACCOUNT}.json", rep["differing_files"])
        statuses = {it["name"]: it["status"] for it in rep["files"]}
        self.assertEqual(statuses[f"ach_{ACCOUNT}.json"], "differs")

        # One file missing.
        (target / f"guide_{ACCOUNT}.json").unlink()
        rep = sv2.reconcile_snapshot(snap, target)
        self.assertIn(f"guide_{ACCOUNT}.json", rep["missing_files"])

        statuses = {it["name"]: it["status"] for it in rep["files"]}
        self.assertEqual(statuses[f"wallet_{ACCOUNT}.json"], "match")
        self.assertEqual(rep["extra_files"], [])
        data2 = self.base / "data_nowallet"
        write_files(data2, {
            n: (self.data / n).read_bytes() for n in expected_captured()
            if not n.startswith("wallet_")
        })
        snaps2 = self.base / "snapshots_nowallet"
        snaps2.mkdir()
        sv2.create_snapshot(data2, snaps2, ACCOUNT, "nowallet", account_id=ACCOUNT_ID,
                            created_at_ms=CREATED_MS, source_revision="none")
        rep2 = sv2.reconcile_snapshot(snaps2 / "nowallet", target)
        self.assertEqual(rep2["extra_files"], [f"wallet_{ACCOUNT}.json"])
        self.assertFalse(rep2["in_sync"])

        # Invalid JSON in target known file -> not match.
        (target / f"mail_{ACCOUNT}.json").write_text("{broken", encoding="utf-8")
        rep = sv2.reconcile_snapshot(snap, target)
        statuses = {it["name"]: it["status"] for it in rep["files"]}
        self.assertEqual(statuses[f"mail_{ACCOUNT}.json"], "invalid_json")

        # Pending journal -> drift.
        (target / f"txn_{ACCOUNT}_finalize.json").write_text("{}", encoding="utf-8")
        rep = sv2.reconcile_snapshot(snap, target)
        self.assertIn(f"txn_{ACCOUNT}_finalize.json", rep["pending_journal"])
        self.assertFalse(rep["in_sync"])

    def test_reconcile_invalid_snapshot(self):
        snap = self.fresh_snapshot()
        (snap / "manifest.json").write_text("{", encoding="utf-8")
        rep = sv2.reconcile_snapshot(snap, self.base)
        self.assertFalse(rep["snapshot_valid"])
        self.assertFalse(rep["in_sync"])
        self.assertTrue(rep["errors"])

    def test_reconcile_missing_data_dir_reports_error(self):
        snap = self.fresh_snapshot()
        rep = sv2.reconcile_snapshot(snap, self.base / "missing")
        self.assertFalse(rep["in_sync"])
        self.assertTrue(rep["errors"])

    # -- CLI / selftest -------------------------------------------------

    def run_cli(self, *args: str) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            capture_output=True, text=True, cwd=str(HERE.parents[1]),
        )

    def test_cli_end_to_end(self):
        # create
        r = self.run_cli(
            "create", "--data-dir", str(self.data), "--snapshots-dir", str(self.snaps),
            "--account", ACCOUNT, "--account-id", ACCOUNT_ID, "--name", "cli_snap",
            "--kind", "synthetic", "--source", "cli", "--note", "unit test",
            "--created-at-ms", str(CREATED_MS), "--source-revision", "none",
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        snap = self.snap("cli_snap")
        self.assertTrue((snap / "manifest.json").is_file())
        self.assertEqual(self.load_manifest_dict(snap)["kind"], "synthetic_fixture")
        # validate
        r = self.run_cli("validate", str(snap), "--json")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(json.loads(r.stdout)["valid"])
        # inspect
        r = self.run_cli("inspect", str(snap), "--json")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)["name"], "cli_snap")
        # restore (dry run then real)
        target = self.base / "cli_target"
        target.mkdir()
        r = self.run_cli("restore", "--snapshot", str(snap), "--data-dir", str(target), "--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([p.name for p in target.iterdir()], [])
        r = self.run_cli("restore", "--snapshot", str(snap), "--data-dir", str(target), "--json")
        self.assertEqual(r.returncode, 0, r.stderr + r.stdout)
        self.assertTrue(json.loads(r.stdout)["post_write_verified"])
        # reconcile clean
        r = self.run_cli("reconcile", "--snapshot", str(snap), "--data-dir", str(target), "--json")
        self.assertEqual(r.returncode, 0, r.stderr + r.stdout)
        self.assertTrue(json.loads(r.stdout)["in_sync"])
        # reconcile drift -> exit 2
        (target / f"ach_{ACCOUNT}.json").write_text('{"drift": 1}', encoding="utf-8")
        r = self.run_cli("reconcile", "--snapshot", str(snap), "--data-dir", str(target))
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("DRIFT", r.stdout)
        # restore with test failpoint -> exit 1 and rollback
        target2 = self.base / "cli_target2"
        target2.mkdir()
        r = self.run_cli("restore", "--snapshot", str(snap), "--data-dir", str(target2),
                         "--fail-after-write", "2")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual([p.name for p in target2.iterdir() if p.is_file()], [])
        # tampered snapshot -> validate exit 1, restore exit 1
        victim = sorted((snap / "payloads").iterdir())[0]
        victim.write_bytes(victim.read_bytes() + b"!")
        r = self.run_cli("validate", str(snap))
        self.assertEqual(r.returncode, 1)
        self.assertIn("INVALID", r.stdout)
        r = self.run_cli("inspect", str(snap))
        self.assertEqual(r.returncode, 1)
        r = self.run_cli("restore", "--snapshot", str(snap), "--data-dir", str(target2))
        self.assertEqual(r.returncode, 1)

    def test_cli_protected_refusal_exit_code(self):
        r = self.run_cli(
            "create", "--data-dir", str(self.data), "--snapshots-dir", str(self.snaps),
            "--account", ACCOUNT, "--account-id", ACCOUNT_ID, "--name", "tester5_cli",
            "--created-at-ms", str(CREATED_MS), "--source-revision", "none",
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("protected=True", r.stdout)
        target = self.base / "prot_target"
        target.mkdir()
        r = self.run_cli("restore", "--snapshot", str(self.snap("tester5_cli")),
                         "--data-dir", str(target))
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertEqual([p.name for p in target.iterdir()], [])
        r = self.run_cli("restore", "--snapshot", str(self.snap("tester5_cli")),
                         "--data-dir", str(target), "--allow-protected")
        self.assertEqual(r.returncode, 0, r.stderr + r.stdout)

    def test_cli_create_errors_exit_codes(self):
        r = self.run_cli(
            "create", "--data-dir", str(self.data), "--snapshots-dir", str(self.snaps),
            "--account", ACCOUNT, "--account-id", ACCOUNT_ID, "--name", "e1",
            "--created-at-ms", str(CREATED_MS), "--source-revision", "none",
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        r = self.run_cli(
            "create", "--data-dir", str(self.data), "--snapshots-dir", str(self.snaps),
            "--account", ACCOUNT, "--account-id", ACCOUNT_ID, "--name", "e1",
            "--created-at-ms", str(CREATED_MS), "--source-revision", "none",
        )
        self.assertEqual(r.returncode, 2, r.stderr)
        r = self.run_cli(
            "create", "--data-dir", str(self.data), "--snapshots-dir", str(self.snaps),
            "--account", "../bad", "--account-id", ACCOUNT_ID, "--name", "e2",
            "--created-at-ms", str(CREATED_MS), "--source-revision", "none",
        )
        self.assertEqual(r.returncode, 1, r.stderr)

    def test_selftest_cli(self):
        r = self.run_cli("selftest")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("selftest PASS", r.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)

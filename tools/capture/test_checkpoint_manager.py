#!/usr/bin/env python3
"""Unit tests for tools/capture/checkpoint_manager.py (G1 safety fixes).

Every test uses a private temporary directory; real data/checkpoints/saves are
never touched. Run either as:

    python -m unittest tools.capture.test_checkpoint_manager
    python tools/capture/test_checkpoint_manager.py
"""
from __future__ import annotations

import contextlib
import io
import json
import os
import shutil
import socket
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import checkpoint_manager as cm  # noqa: E402


def _unused_port(avoid: set[int] | None = None) -> int:
    """Return a currently closed loopback TCP port (bound then released)."""
    avoid = avoid or set()
    for _ in range(20):
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        if port not in avoid:
            return port
    return port


def _dead_pid() -> int:
    """Return a PID that pid_alive() reports as not running."""
    candidate = 0x7FFFFFF0
    while cm.pid_alive(candidate) is not False:
        candidate -= 1
    return candidate


PROG_TEMPLATE = {
    "role_id": 123,
    "role_name": "Stage",
    "map_id": 101,
    "task": {"task_id": 11002, "step_idx": 1, "finished": [[10001, 1]]},
    "items": [[11201003, 2]],
}
PPROG_TEMPLATE = {
    "wallet": {"1": 10},
    "motives": {"1": {"motive_id": 12031001}},
    "side_tasks": {"91001": {"task_id": 91001, "step_idx": 2}},
    "completed_tasks": [10001],
}


class CheckpointManagerTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.data = self.root / "data"
        self.cps = self.data / "checkpoints"
        self.data.mkdir()
        # Closed loopback ports so the offline gate never depends on whether a
        # real game server happens to be listening on the default ports.
        self.game_gate_port = _unused_port()
        self.recorder_gate_port = _unused_port({self.game_gate_port})
        (self.data / "tasks.json").write_text(
            json.dumps({"tasks": {"11002": {"steps": ["11002001", "11002002"]}}}),
            encoding="utf-8",
        )

    def tearDown(self):
        self._tmp.cleanup()

    # ---- helpers ---------------------------------------------------------
    def write_json(self, name: str, obj) -> Path:
        p = self.data / name
        p.write_text(json.dumps(obj), encoding="utf-8")
        return p

    def write_raw(self, path: Path, raw: str) -> Path:
        path.write_text(raw, encoding="utf-8")
        return path

    def seed_account(self, account: str, step_idx: int = 1, chars: bool = True):
        prog = {**PROG_TEMPLATE, "task": {"task_id": 11002, "step_idx": step_idx, "finished": [[10001, 1]]}}
        pprog = dict(PPROG_TEMPLATE)
        self.write_json(f"progress_{account}.json", prog)
        self.write_json(f"prog_{account}.json", pprog)
        if chars:
            self.write_json(f"progress_{account}_chars.json", [1002])
        return prog, pprog

    def run_main(self, *argv):
        """Run checkpoint_manager.main and capture SystemExit/stdout."""
        args = [str(a) for a in argv]
        out = io.StringIO()
        exc = None
        with contextlib.redirect_stdout(out):
            try:
                cm.main(args)
            except SystemExit as e:
                exc = e
        return exc, out.getvalue()

    def cli(self, *argv):
        return self.run_main(
            "--data-dir", self.data,
            "--checkpoints-dir", self.cps,
            "--game-gate-port", self.game_gate_port,
            "--recorder-gate-port", self.recorder_gate_port,
            *argv,
        )

    def expect_refusal(self, *argv, contains: str | None = None) -> str:
        exc, out = self.cli(*argv)
        self.assertIsNotNone(exc, f"expected refusal for {argv}, stdout={out!r}")
        msg = str(exc)
        if contains is not None:
            self.assertIn(contains, msg)
        return msg

    def create_ok(self, account: str, name: str, *extra) -> dict:
        exc, out = self.cli("create", "--account", account, "--name", name, "--note", "test", *extra)
        self.assertIsNone(exc, f"create failed: {exc} {out}")
        self.assertIn(f"created checkpoint '{name}'", out)
        return cm.load_manifest(self.cps, name)

    def clone_ok(self, name: str, to_account: str, *extra):
        exc, out = self.cli("clone", name, "--to-account", to_account, *extra)
        self.assertIsNone(exc, f"clone failed: {exc} {out}")
        return out

    def restore_ok(self, name: str, account: str, *extra):
        exc, out = self.cli("restore", name, "--account", account, *extra)
        self.assertIsNone(exc, f"restore failed: {exc} {out}")
        return out


    def snapshot_bytes(self, account: str) -> dict[str, bytes]:
        return {p.name: p.read_bytes() for p in cm.account_files(self.data, account)}

    # ---- 1. unsafe names -------------------------------------------------
    def test_is_safe_account_and_name(self):
        for good in ("tester1", "qa_bob", "cp-a_1", "A" * 96):
            self.assertTrue(cm.is_safe_account(good), good)
        for bad in ("", "../evil", "evil/../x", "a.b", ".hidden", "a b", "a/b", "a\\b", "é", "a" * 97, None):
            self.assertFalse(cm.is_safe_account(bad), repr(bad))
        for good in ("cp1", "cp.1", "auto_x_t1_s2", "a" * 96, "_rollback"):
            self.assertTrue(cm.is_safe_name(good), good)
        for bad in ("", ".", ".hidden", "..", "a..b", "a/b", "a\\b", "a b", "a" * 97, "cp:1", None):
            self.assertFalse(cm.is_safe_name(bad), repr(bad))

    def test_safe_account_never_sanitizes_traversal(self):
        with self.assertRaises(SystemExit) as ctx:
            cm.safe_account("../evil")
        self.assertIn("unsafe account name", str(ctx.exception))
        # never mapped to "evil"
        self.assertFalse((self.data / "evil").exists())

    def test_account_files_rejects_unsafe_account(self):
        for bad in ("../evil", "", "a.b", "a/b", "a b"):
            with self.assertRaises(SystemExit):
                cm.account_files(self.data, bad)

    def test_unsafe_names_refused_by_commands(self):
        self.seed_account("stage_a")
        outside = self.data / "evil_cp"
        outside.mkdir()
        (outside / "marker.txt").write_text("keep", encoding="utf-8")

        # create with unsafe account / checkpoint name
        self.expect_refusal("create", "--account", "../evil", "--name", "cp1", contains="unsafe account")
        self.expect_refusal("create", "--account", "stage_a", "--name", "../evil", contains="unsafe checkpoint")
        self.expect_refusal("create", "--account", "stage_a", "--name", ".hidden", contains="unsafe checkpoint")
        self.assertFalse(self.cps.exists(), "no checkpoint directory may be created for refused names")

        # delete / inspect / validate with traversal names
        self.expect_refusal("delete", "../evil_cp", "--yes", contains="unsafe checkpoint")
        self.assertTrue((outside / "marker.txt").exists(), "outside directory must not be deleted")
        self.expect_refusal("inspect", "../evil", contains="unsafe checkpoint")
        self.expect_refusal("validate", "../evil", contains="unsafe checkpoint")
        self.expect_refusal("delete", "_rollback", "--yes", contains="reserved")

        # valid checkpoint, then unsafe clone/restore targets and source names
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        self.expect_refusal("clone", "cp1", "--to-account", "../evil", "--replace", contains="unsafe account")
        self.expect_refusal("clone", "../evil", "--to-account", "cp_ok", "--replace", contains="unsafe checkpoint")
        self.expect_refusal("restore", "cp1", "--account", "../evil", contains="unsafe account")
        self.expect_refusal("restore", "../evil", "--account", "stage_b", contains="unsafe checkpoint")
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        self.assertFalse((self.data / "evil").exists())

    # ---- 2. selector collisions -----------------------------------------
    def test_account_files_selector_exact_families_no_collisions(self):
        names = [
            "progress_bob.json",
            "prog_bob.json",
            "progress_bob_chars.json",
            "progress_bob_team.json",
            "progress_bob_mails.json",
            "mail_bob.json",
            "ach_bob.json.bak",
            "chars_bob.json",
            "progress_qa_bob.json",
            "prog_qa_bob.json",
            "progress_ann_extra.json",
            "progress_ann.json",
            "progress_stage_b.json",
            "progress_bob.bak",
        ]
        for n in names:
            self.write_json(n, {})
        self.assertEqual(
            [p.name for p in cm.account_files(self.data, "bob")],
            [
                "ach_bob.json.bak",
                "chars_bob.json",
                "mail_bob.json",
                "prog_bob.json",
                "progress_bob.json",
                "progress_bob_chars.json",
                "progress_bob_mails.json",
                "progress_bob_team.json",
            ],
        )
        self.assertEqual([p.name for p in cm.account_files(self.data, "ann")], ["progress_ann.json"])
        self.assertEqual([p.name for p in cm.account_files(self.data, "stage")], [])
        self.assertFalse(cm.is_account_file_name("progress_qa_bob.json", "bob"))
        self.assertFalse(cm.is_account_file_name("prog_qa_bob.json", "bob"))
        self.assertFalse(cm.is_account_file_name("progress_ann_extra.json", "ann"))
        self.assertTrue(cm.is_account_file_name("progress_ann_chars.json", "ann"))
        self.assertTrue(cm.is_account_file_name("npc_interact_bob.json", "bob"))
        self.assertTrue(cm.is_account_file_name("story_letters_bob.json.bak", "bob"))

    def test_temp_hidden_pre_and_txn_excluded(self):
        genuine = ["progress_bob.json", "progress_bob.json.bak", "prog_bob.json"]
        junk = [
            ".progress_bob.json",
            "progress_bob.json.tmp",
            "prog_bob.json.pre_backup",
            "progress_bob.json.pre_talent_reconcile",
            "progress_bob.pre_x.json",
            "progress_bob.json.bak.tmp",
            "progress_bob.json.bak2",
            "progress_bob.jsonl",
            "progress_bob.json.old",
            "txn_bob_finalize.json",
        ]
        for n in genuine + junk:
            (self.data / n).write_text("{}", encoding="utf-8")
        self.assertEqual(sorted(p.name for p in cm.account_files(self.data, "bob")), sorted(genuine))

    def test_real_family_shapes_are_captured(self):
        families = [
            "prog", "progress", "mail", "ach", "collect", "interact", "npc_interact",
            "guide", "world", "events", "newbie", "acttask", "unlock_read",
            "story_letters", "affinity_quest", "wallet", "chars",
        ]
        expected = []
        for fam in families:
            for suffix in (".json", ".json.bak"):
                name = f"{fam}_bob{suffix}"
                self.write_json(name, {})
                expected.append(name)
        for sub in ("chars", "team", "mails"):
            name = f"progress_bob_{sub}.json"
            self.write_json(name, {})
            expected.append(name)
        self.assertEqual(sorted(p.name for p in cm.account_files(self.data, "bob")), sorted(expected))

    # ---- 2. protection predicate ---------------------------------------
    def test_protected_name_predicate(self):
        protected = [
            "tester1", "tester2", "tester3", "tester4",
            "tester1_snap", "qa_tester1", "tester4_current_20261224",
            "archive_tester1_t11002_s11002006", "tester5", "qa_tester5",
            "pre_blueprint", "tester5_pre_blueprint_qa_20261227",
            "my_protected_cp", "Tester1", "QA_TESTER2", "auto_tester3_t1_s2",
        ]
        for name in protected:
            self.assertTrue(cm.protected_name(name), name)
        not_protected = [
            "tester10", "tester14", "tester4x", "tester1a", "mytester1",
            "cp_tester10_snap", "stage_a", "auto_qa_bob_t11002_s1", "",
        ]
        for name in not_protected:
            self.assertFalse(cm.protected_name(name), name)

    def test_checkpoint_protected_union(self):
        self.assertTrue(cm.checkpoint_protected("tester1_snap", None))
        self.assertTrue(cm.checkpoint_protected("plain", {"protected": True}))
        self.assertFalse(cm.checkpoint_protected("plain", {"protected": False}))
        self.assertFalse(cm.checkpoint_protected("plain", {}))
        self.assertTrue(cm.checkpoint_protected("tester5_snap", {"protected": False}))
        self.assertTrue(cm.checkpoint_protected("tester5_snap", {}))
        self.assertIs(cm.checkpoint_protected("plain", {"protected": "true"}), False)

    def test_manifest_includes_protected_boolean(self):
        self.seed_account("stage_a")
        m_plain = self.create_ok("stage_a", "cp_plain")
        self.assertIs(m_plain["protected"], False)
        m_named = self.create_ok("stage_a", "tester5_named_cp")
        self.assertIs(m_named["protected"], True)
        self.seed_account("tester5")
        m_acct = self.create_ok("tester5", "some_snapshot")
        self.assertIs(m_acct["protected"], True)

    def test_protected_target_accounts_refused_with_override(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        for protected in ("tester1", "tester2", "tester3", "tester4", "tester5", "qa_tester5", "pre_blueprint_x", "my_protected_acct"):
            self.seed_account(protected, step_idx=0)
            before = self.snapshot_bytes(protected)
            self.expect_refusal("restore", "cp1", "--account", protected, contains="protected")
            self.expect_refusal("clone", "cp1", "--to-account", protected, "--replace", contains="protected")
            self.assertEqual(self.snapshot_bytes(protected), before, protected)
        # tester10 is not a protected token
        self.clone_ok("cp1", "tester10", "--replace")
        self.assertTrue((self.data / "progress_tester10.json").is_file())
        # explicit operator override restores protected target
        self.restore_ok("cp1", "tester4", "--allow-protected")
        self.assertEqual(
            json.loads((self.data / "progress_tester4.json").read_text(encoding="utf-8"))["task"]["step_idx"], 1
        )

    def test_protected_checkpoint_sources_refused_with_override(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "tester4_custom")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        self.expect_refusal("clone", "tester4_custom", "--to-account", "cp_disp", "--replace", contains="protected checkpoint")
        self.expect_refusal("restore", "tester4_custom", "--account", "stage_b", contains="protected checkpoint")
        self.assertFalse((self.data / "progress_cp_disp.json").exists())
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        # explicit override allows both
        self.clone_ok("tester4_custom", "cp_disp", "--replace", "--allow-protected")
        self.assertTrue((self.data / "progress_cp_disp.json").is_file())
        self.restore_ok("tester4_custom", "stage_b", "--allow-protected")
        self.assertEqual(
            json.loads((self.data / "progress_stage_b.json").read_text(encoding="utf-8"))["task"]["step_idx"], 1
        )

    def test_old_manifest_protected_true_blocks_and_false_cannot_clear_name(self):
        self.seed_account("stage_a")
        self.seed_account("stage_b", step_idx=0)
        # manifest protected: true on an ordinary name blocks clone/restore
        self.create_ok("stage_a", "marked_cp")
        mpath = self.cps / "marked_cp" / "manifest.json"
        m = json.loads(mpath.read_text(encoding="utf-8"))
        m["protected"] = True
        mpath.write_text(json.dumps(m), encoding="utf-8")
        self.expect_refusal("clone", "marked_cp", "--to-account", "cp_marked", "--replace", contains="protected checkpoint")
        self.expect_refusal("restore", "marked_cp", "--account", "stage_b", contains="protected checkpoint")
        self.assertFalse((self.data / "progress_cp_marked.json").exists())
        self.clone_ok("marked_cp", "cp_marked", "--replace", "--allow-protected")

        # protected name with manifest protected: false (or missing) stays protected
        self.create_ok("stage_a", "tester5_named")
        mpath2 = self.cps / "tester5_named" / "manifest.json"
        m2 = json.loads(mpath2.read_text(encoding="utf-8"))
        self.assertIs(m2["protected"], True)
        m2["protected"] = False
        mpath2.write_text(json.dumps(m2), encoding="utf-8")
        self.expect_refusal("clone", "tester5_named", "--to-account", "cp_named", "--replace", contains="protected checkpoint")
        self.expect_refusal("restore", "tester5_named", "--account", "stage_b", contains="protected checkpoint")
        del m2["protected"]
        mpath2.write_text(json.dumps(m2), encoding="utf-8")
        self.expect_refusal("restore", "tester5_named", "--account", "stage_b", contains="protected checkpoint")
        self.restore_ok("tester5_named", "stage_b", "--allow-protected")

        # checkpoint captured from a protected account is protected even if name is ordinary
        self.seed_account("tester5")
        self.create_ok("tester5", "ordinary_capture")
        m3 = cm.load_manifest(self.cps, "ordinary_capture")
        self.assertIs(m3["protected"], True)
        self.expect_refusal("clone", "ordinary_capture", "--to-account", "cp_capture", "--replace", contains="protected checkpoint")
        self.clone_ok("ordinary_capture", "cp_capture", "--replace", "--allow-protected")
        self.assertTrue((self.data / "progress_cp_capture.json").is_file())

    # ---- 4. pending finalize journal ------------------------------------
    def test_pending_journal_blocks_create(self):
        self.seed_account("stage_a")
        journal = self.write_json("txn_stage_a_finalize.json", {"op": "finalize"})
        self.expect_refusal("create", "--account", "stage_a", "--name", "cp1", contains="pending finalize")
        self.assertFalse((self.cps / "cp1").exists())
        exc, out = self.cli("create", "--account", "stage_a", "--name", "cp1", "--allow-pending")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertTrue((self.cps / "cp1" / "manifest.json").is_file())
        self.assertTrue(journal.exists(), "journal is left untouched")
        # a different account's journal does not block stage_a once its own is cleared
        journal.unlink()
        self.write_json("txn_stage_b_finalize.json", {})
        exc, out = self.cli("create", "--account", "stage_a", "--name", "cp2")
        self.assertIsNone(exc, f"{exc} {out}")

    def test_pending_journal_blocks_clone_and_restore(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("cp_target", step_idx=0)
        self.seed_account("stage_b", step_idx=0)
        before_t = self.snapshot_bytes("cp_target")
        before_b = self.snapshot_bytes("stage_b")
        self.write_json("txn_cp_target_finalize.json", {})
        self.write_json("txn_stage_b_finalize.json", {})
        self.expect_refusal("clone", "cp1", "--to-account", "cp_target", "--replace", contains="pending finalize")
        self.assertEqual(self.snapshot_bytes("cp_target"), before_t)
        self.assertFalse((self.cps / "_rollback").exists(), "refusal must happen before any write/backup")
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="pending finalize")
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        self.assertFalse((self.cps / "_rollback").exists())
        # restore to an account with no existing files must not create any files
        self.write_json("txn_stage_new_finalize.json", {})
        self.expect_refusal("restore", "cp1", "--account", "stage_new", contains="pending finalize")
        self.assertEqual(cm.account_files(self.data, "stage_new"), [])
        # explicit override
        self.clone_ok("cp1", "cp_target", "--replace", "--allow-pending")
        self.restore_ok("cp1", "stage_b", "--allow-pending")
        self.assertEqual(
            json.loads((self.data / "progress_stage_b.json").read_text(encoding="utf-8"))["task"]["step_idx"], 1
        )

    def test_pending_journal_blocks_auto(self):
        self.seed_account("qa_auto")
        self.write_json("txn_qa_auto_finalize.json", {})
        exc, out = self.cli("auto")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("skip qa_auto", out)
        self.assertIn("pending finalize", out)
        self.assertFalse(self.cps.exists() and any(p.name.startswith("auto_qa_auto") for p in self.cps.iterdir()))

    # ---- 5. fail-closed JSON validation ---------------------------------
    def test_create_refuses_invalid_json_and_json_bak(self):
        self.seed_account("stage_a")
        self.write_raw(self.data / "progress_stage_a.json", "{broken")
        self.expect_refusal("create", "--account", "stage_a", "--name", "cp_json", contains="invalid JSON")
        self.assertFalse((self.cps / "cp_json").exists())
        # restore valid json, corrupt .json.bak instead
        self.seed_account("stage_a")
        self.write_raw(self.data / "progress_stage_a.json.bak", "not json at all")
        self.expect_refusal("create", "--account", "stage_a", "--name", "cp_bak", contains="invalid JSON")
        self.assertFalse((self.cps / "cp_bak").exists())
        # .pre_* junk with invalid JSON is ignored and does not block create
        (self.data / "progress_stage_a.json.bak").unlink()
        self.write_raw(self.data / "progress_stage_a.json.pre_talent_reconcile", "not json")
        self.create_ok("stage_a", "cp_ok")

    def test_invalid_manifest_refused(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        # broken manifest JSON
        mpath = self.cps / "cp1" / "manifest.json"
        good = mpath.read_text(encoding="utf-8")
        mpath.write_text("{broken", encoding="utf-8")
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="invalid JSON")
        self.expect_refusal("clone", "cp1", "--to-account", "cp_bad", "--replace", contains="invalid JSON")
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        self.assertFalse((self.data / "progress_cp_bad.json").exists())
        # unsupported structure: JSON array
        mpath.write_text(json.dumps([]), encoding="utf-8")
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="unsupported structure")
        # unsupported structure: files not a list
        mpath.write_text(json.dumps({"name": "cp1", "account": "stage_a", "files": "nope"}), encoding="utf-8")
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="files list")
        # missing/invalid source account
        mpath.write_text(json.dumps({"name": "cp1", "files": json.loads(good)["files"]}), encoding="utf-8")
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="valid source account")
        self.expect_refusal("clone", "cp1", "--to-account", "cp_bad", "--replace", contains="valid source account")
        # unsafe manifest account is reported
        m = json.loads(good)
        m["account"] = "../evil"
        mpath.write_text(json.dumps(m), encoding="utf-8")
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="unsafe manifest account")
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)

    def test_invalid_snapshot_restore_refused_target_unchanged(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        # corrupt snapshot file bytes (same size, so sha256 disagreement is reported)
        snap = self.cps / "cp1" / "files" / "progress_stage_a.json"
        original_len = snap.stat().st_size
        snap.write_bytes(b"not json" + b" " * (original_len - len(b"not json")))
        exc, out = self.cli("validate", "cp1")
        self.assertEqual(exc.code, 1)
        self.assertIn("INVALID cp1", out)
        self.assertIn("sha256 mismatch", out)
        self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="checkpoint invalid")
        self.expect_refusal("clone", "cp1", "--to-account", "cp_new", "--replace", contains="checkpoint invalid")
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        self.assertFalse((self.data / "progress_cp_new.json").exists())
        self.assertFalse((self.cps / "_rollback").exists())

    def test_install_files_refuses_invalid_snapshot_before_any_write(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        bad = self.cps / "bad"
        shutil.copytree(self.cps / "cp1", bad)
        (bad / "files" / "prog_stage_a.json").write_text("not json", encoding="utf-8")
        src = {p.name: p for p in (bad / "files").iterdir() if p.is_file()}
        with self.assertRaises(SystemExit) as ctx:
            cm.install_files(src, self.data, "stage_a", "stage_b", allow_existing=True)
        self.assertIn("invalid snapshot file", str(ctx.exception))
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        self.assertFalse((self.cps / "_rollback").exists(), "no backup/mutation on staged validation failure")
        self.assertEqual(list(self.data.glob("*.tmp")), [])

    # ---- validate_checkpoint: hashes / sums / listing -------------------
    def test_validate_detects_missing_unlisted_size_sha(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.assertEqual(cm.validate_checkpoint(self.cps, "cp1"), [])
        files_dir = self.cps / "cp1" / "files"

        # unlisted file
        extra = files_dir / "extra_stage_a.json"
        extra.write_text("{}", encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("unlisted file: extra_stage_a.json" in e for e in errs), errs)
        extra.unlink()
        self.assertEqual(cm.validate_checkpoint(self.cps, "cp1"), [])

        # size mismatch
        p = files_dir / "progress_stage_a.json"
        original = p.read_bytes()
        p.write_bytes(original + b" ")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("size mismatch: progress_stage_a.json" in e for e in errs), errs)

        # sha256 mismatch (same length)
        p.write_bytes(original.replace(b"Stage", b"Stagf"))
        self.assertEqual(len(p.read_bytes()), len(original))
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("sha256 mismatch: progress_stage_a.json" in e for e in errs), errs)
        p.write_bytes(original)
        self.assertEqual(cm.validate_checkpoint(self.cps, "cp1"), [])

        # missing file
        p.unlink()
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("missing file: progress_stage_a.json" in e for e in errs), errs)
        p.write_bytes(original)
        self.assertEqual(cm.validate_checkpoint(self.cps, "cp1"), [])

    def test_sha256sums_entries_must_match_manifest(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        sums_path = self.cps / "cp1" / "SHA256SUMS.txt"
        self.assertTrue(sums_path.is_file(), "new checkpoints record SHA256SUMS.txt")
        original_sums = sums_path.read_text(encoding="utf-8")
        lines = [ln for ln in original_sums.splitlines() if ln.strip()]
        self.assertTrue(lines)

        # tampered hash
        first_name = lines[0].split("*", 1)[1]
        bad_lines = ["0" * 64 + " *" + first_name] + lines[1:]
        sums_path.write_text("\n".join(bad_lines) + "\n", encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any(f"SHA256SUMS.txt sha256 mismatch: {first_name}" in e for e in errs), errs)

        # missing entry
        sums_path.write_text("\n".join(lines[1:]) + "\n", encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any(f"SHA256SUMS.txt missing entry: {first_name}" in e for e in errs), errs)

        # unlisted entry
        sums_path.write_text(
            original_sums + f"{'a' * 64} *bogus_stage_a.json\n", encoding="utf-8"
        )
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("SHA256SUMS.txt unlisted entry: bogus_stage_a.json" in e for e in errs), errs)

        # malformed line
        sums_path.write_text(original_sums + "not-a-valid-line\n", encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("malformed SHA256SUMS.txt line" in e for e in errs), errs)

        # legacy checkpoint without SHA256SUMS.txt stays valid
        sums_path.unlink()
        self.assertEqual(cm.validate_checkpoint(self.cps, "cp1"), [])

    def test_validate_reports_manifest_unsafe_and_bad_structure(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        mpath = self.cps / "cp1" / "manifest.json"
        good = json.loads(mpath.read_text(encoding="utf-8"))

        # unsafe file name in manifest
        m = json.loads(json.dumps(good))
        m["files"].append({"name": "../evil.json", "size": 1, "sha256": "0" * 64})
        mpath.write_text(json.dumps(m), encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("unsafe checkpoint file name" in e for e in errs), errs)
        self.expect_refusal("inspect", "cp1", contains="unsafe checkpoint file name")

        # invalid JSON manifest
        mpath.write_text("{broken", encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("invalid JSON" in e for e in errs), errs)
        exc, out = self.cli("validate", "cp1")
        self.assertEqual(exc.code, 1)
        self.assertIn("INVALID cp1", out)

        # non-object manifest
        mpath.write_text("[]", encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("unsupported structure" in e for e in errs), errs)

        # files not a list / no files
        mpath.write_text(json.dumps({"name": "cp1", "account": "stage_a", "files": "x"}), encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("files list" in e for e in errs), errs)
        mpath.write_text(json.dumps({"name": "cp1", "account": "stage_a", "files": []}), encoding="utf-8")
        errs = cm.validate_checkpoint(self.cps, "cp1")
        self.assertTrue(any("lists no files" in e for e in errs), errs)

    # ---- 6. restore rollback --------------------------------------------
    def test_restore_rollback_on_simulated_write_failure(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        self.assertEqual(len(before_b), 3)
        original = cm.atomic_write_bytes
        calls = {"n": 0}

        def flaky(target, raw):
            calls["n"] += 1
            if calls["n"] == 2:
                raise OSError("simulated disk failure")
            return original(target, raw)

        with mock.patch.object(cm, "atomic_write_bytes", side_effect=flaky):
            exc, out = self.cli("restore", "cp1", "--account", "stage_b")
        self.assertIsNotNone(exc, f"expected failure, out={out}")
        self.assertIn("restore failed, rolled back", str(exc))
        self.assertIn("simulated disk failure", str(exc))
        # previous target files are restored byte-for-byte
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        for name, raw in before_b.items():
            self.assertEqual((self.data / name).read_bytes(), raw, name)
        self.assertEqual(list(self.data.glob("*.tmp")), [], "no temp files left behind")
        # rollback artifacts live under checkpoints/_rollback only
        rollback_root = self.cps / "_rollback"
        self.assertTrue(rollback_root.is_dir())
        backups = list(rollback_root.iterdir())
        self.assertEqual(len(backups), 1)
        self.assertTrue(backups[0].name.startswith("stage_b_"))
        self.assertEqual(sorted(p.name for p in backups[0].iterdir()), sorted(before_b))

    def test_rollback_removes_newly_created_files(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        original = cm.atomic_write_bytes
        calls = {"n": 0}

        def flaky(target, raw):
            calls["n"] += 1
            if calls["n"] == 2:
                raise OSError("simulated disk failure")
            return original(target, raw)

        with mock.patch.object(cm, "atomic_write_bytes", side_effect=flaky):
            exc, out = self.cli("clone", "cp1", "--to-account", "cp_rb", "--replace")
        self.assertIsNotNone(exc, f"expected failure, out={out}")
        self.assertIn("restore failed, rolled back", str(exc))
        self.assertEqual(cm.account_files(self.data, "cp_rb"), [])
        self.assertEqual(list(self.data.glob("*.tmp")), [])
        self.assertFalse((self.cps / "_rollback").exists(), "no backup dir for a fresh target")

    def test_rollback_failure_is_reported_clearly(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        original = cm.atomic_write_bytes
        calls = {"n": 0}

        def dead(target, raw):
            calls["n"] += 1
            if calls["n"] >= 2:
                raise OSError("simulated disk failure")
            return original(target, raw)

        with mock.patch.object(cm, "atomic_write_bytes", side_effect=dead):
            exc, out = self.cli("restore", "cp1", "--account", "stage_b")
        self.assertIsNotNone(exc, f"expected failure, out={out}")
        msg = str(exc)
        self.assertIn("restore failed", msg)
        self.assertIn("ROLLBACK FAILED", msg)
        self.assertIn("failed to restore backup", msg)
        self.assertIn("rollback verification failed", msg)

    def test_target_path_directory_refused_before_mutation(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.write_json("prog_cp_dir.json", {"keep": 1})
        (self.data / "progress_cp_dir.json").mkdir()
        before = (self.data / "prog_cp_dir.json").read_bytes()
        self.expect_refusal("clone", "cp1", "--to-account", "cp_dir", "--replace", contains="not a regular file")
        self.assertEqual((self.data / "prog_cp_dir.json").read_bytes(), before)
        self.assertTrue((self.data / "progress_cp_dir.json").is_dir())
        self.assertFalse((self.cps / "_rollback").exists())

    def test_checkpoint_listing_and_validate_ignore_rollback_dir(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        rollback = self.cps / "_rollback" / "stage_b_20260101-000000"
        rollback.mkdir(parents=True)
        (rollback / "progress_stage_b.json").write_text("{}", encoding="utf-8")
        # even if a stale manifest somehow exists inside _rollback it is ignored
        (rollback / "manifest.json").write_text("{}", encoding="utf-8")
        exc, out = self.cli("list")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("cp1", out)
        self.assertNotIn("_rollback", out)
        exc, out = self.cli("validate")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("OK cp1", out)
        self.assertNotIn("_rollback", out)

    # ---- 5. auto ---------------------------------------------------------
    def test_auto_skips_protected_and_unsafe_and_honors_include(self):
        self.seed_account("qa_auto")
        self.write_json("progress_qa_auto_team.json", {"team": 1})
        self.write_json("progress_qa_auto.json.pre_x", {})
        self.seed_account("tester5")
        self.seed_account("tester1")
        self.seed_account("tester10")
        self.write_json("progress_bad name.json", {"task": {"task_id": 11002, "step_idx": 1}})
        self.write_json("progress_qa_weird.json", {"task": {"task_id": "x/y", "step_idx": 0}})

        exc, out = self.cli("auto")
        self.assertIsNone(exc, f"{exc} {out}")
        names = sorted(d.name for d in self.cps.iterdir() if d.is_dir())
        self.assertTrue(any(n.startswith("auto_qa_auto_t11002_s1") for n in names), names)
        self.assertTrue(any(n.startswith("auto_tester10_t11002_s1") for n in names), names)
        self.assertFalse(any("tester5" in n or "tester1_" in n for n in names), names)
        self.assertFalse(any("qa_auto_team" in n or "qa_weird" in n or "bad" in n for n in names), names)
        # second run is idempotent
        exc, out = self.cli("auto")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("no new automatic checkpoints", out)
        # explicit --include-protected creates protected snapshots with protected=true
        exc, out = self.cli("auto", "--include-protected")
        self.assertIsNone(exc, f"{exc} {out}")
        t5 = [d for d in self.cps.iterdir() if d.name.startswith("auto_tester5_")]
        self.assertEqual(len(t5), 1, out)
        m5 = cm.load_manifest(self.cps, t5[0].name)
        self.assertIs(m5["protected"], True)

    # ---- 7. smoke: valid create / clone / restore / delete ---------------
    def test_cli_smoke_create_clone_restore_validate_delete(self):
        self.seed_account("stage_a", step_idx=1)
        self.create_ok("stage_a", "cp1")
        m = cm.load_manifest(self.cps, "cp1")
        self.assertEqual(m["state_summary"]["step_id"], "11002002")
        self.assertEqual(m["state_summary"]["motive_count"], 1)

        exc, out = self.cli("validate", "cp1")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("OK cp1", out)
        exc, out = self.cli("inspect", "cp1")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn('"protected": false', out)
        exc, out = self.cli("list")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("cp1", out)

        self.seed_account("stage_b", step_idx=0)
        out = self.restore_ok("cp1", "stage_b")
        self.assertIn("rollback backup=", out)
        prog_b = json.loads((self.data / "progress_stage_b.json").read_text(encoding="utf-8"))
        self.assertEqual(prog_b["task"]["step_idx"], 1)
        self.assertTrue((self.data / "progress_stage_b_chars.json").is_file())
        self.assertTrue((self.cps / "_rollback").is_dir())

        out = self.clone_ok("cp1", "cp_new", "--replace")
        self.assertIn("cloned 'cp1' -> account 'cp_new'", out)
        self.assertEqual(
            json.loads((self.data / "progress_cp_new.json").read_text(encoding="utf-8"))["task"]["step_idx"], 1
        )
        self.assertTrue((self.data / "progress_cp_new_chars.json").is_file())

        exc, out = self.cli("delete", "cp1", "--yes")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertFalse((self.cps / "cp1").exists())

    # ---- 8. offline/quiescence gate (G2) ---------------------------------
    def test_offline_gate_refuses_when_gateway_or_recorder_listening(self):
        self.seed_account("stage_a")
        self.seed_account("stage_b", step_idx=0)
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        listener.bind(("127.0.0.1", 0))
        listener.listen(64)
        open_port = listener.getsockname()[1]
        try:
            # Open game gateway port blocks create before any checkpoint dir.
            self.game_gate_port = open_port
            self.expect_refusal(
                "create", "--account", "stage_a", "--name", "cp_open",
                contains="game gateway must not be listening",
            )
            self.assertFalse((self.cps / "cp_open").exists())
            self.assertFalse(self.cps.exists(), "port refusal must not create the checkpoints directory")
        finally:
            listener.close()
            self.game_gate_port = _unused_port({self.recorder_gate_port})

        self.create_ok("stage_a", "cp1")
        before_b = self.snapshot_bytes("stage_b")

        # Open recorder gateway port blocks clone and restore before artifacts.
        rec_listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        rec_listener.bind(("127.0.0.1", 0))
        rec_listener.listen(64)
        try:
            self.recorder_gate_port = rec_listener.getsockname()[1]
            self.expect_refusal(
                "clone", "cp1", "--to-account", "cp_offline", "--replace",
                contains="game gateway must not be listening",
            )
            self.assertFalse((self.data / "progress_cp_offline.json").exists())
            self.assertFalse((self.cps / "_rollback").exists())
            self.expect_refusal(
                "restore", "cp1", "--account", "stage_b",
                contains="game gateway must not be listening",
            )
            self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
            self.assertFalse((self.cps / "_rollback").exists())

            # Explicit operator override warns on stderr and proceeds.
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                self.restore_ok("cp1", "stage_b", "--allow-online")
            self.assertIn("WARNING: --allow-online", err.getvalue())
            self.assertEqual(
                json.loads((self.data / "progress_stage_b.json").read_text(encoding="utf-8"))["task"]["step_idx"], 1
            )
            err2 = io.StringIO()
            with contextlib.redirect_stderr(err2):
                exc, out = self.cli("create", "--account", "stage_a", "--name", "cp_online_override", "--allow-online")
            self.assertIsNone(exc, f"{exc} {out}")
            self.assertIn("WARNING: --allow-online", err2.getvalue())
            self.assertTrue((self.cps / "cp_online_override" / "manifest.json").is_file())
        finally:
            rec_listener.close()
            self.recorder_gate_port = _unused_port({self.game_gate_port})
        # Closed ports afterwards allow normal operations again.
        self.clone_ok("cp1", "cp_offline_ok", "--replace")
        self.assertEqual(cm.probe_port_open(0), False)

    # ---- 9. cross-process lock (G2) --------------------------------------
    def test_cross_process_lock_blocks_interleaving_and_releases(self):
        self.seed_account("stage_a")
        self.seed_account("stage_b", step_idx=0)
        self.create_ok("stage_a", "cp1")
        before_b = self.snapshot_bytes("stage_b")
        lock_dir = self.cps / cm.LOCK_DIR_NAME
        with cm.checkpoint_lock(self.cps):
            self.assertTrue(lock_dir.is_dir())
            owner = cm.read_lock_owner(lock_dir)
            self.assertEqual(owner["pid"], os.getpid())
            self.assertEqual(owner["host"], cm.local_hostname())
            self.assertEqual(owner["tool"], "checkpoint_manager")

            # Nested acquisition (as another process would see it) is refused
            # as busy and must not remove the held lock.
            with self.assertRaises(SystemExit) as nested:
                with cm.checkpoint_lock(self.cps):
                    pass
            self.assertIn("checkpoint lock busy", str(nested.exception))
            self.assertTrue((lock_dir / cm.LOCK_OWNER_FILE).is_file())

            self.expect_refusal("create", "--account", "stage_a", "--name", "cp_locked", contains="checkpoint lock busy")
            self.assertFalse((self.cps / "cp_locked").exists())
            self.expect_refusal("clone", "cp1", "--to-account", "cp_locked_target", "--replace", contains="checkpoint lock busy")
            self.assertFalse((self.data / "progress_cp_locked_target.json").exists())
            self.assertFalse((self.cps / "_rollback").exists())
            self.expect_refusal("restore", "cp1", "--account", "stage_b", contains="checkpoint lock busy")
            self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
            self.expect_refusal("delete", "cp1", "--yes", contains="checkpoint lock busy")
            self.assertTrue((self.cps / "cp1").is_dir())
            self.assertTrue(lock_dir.is_dir(), "busy refusals must leave the holder's lock intact")
        self.assertFalse(lock_dir.exists(), "lock released on context exit")
        # Operations proceed once the lock is released.
        self.create_ok("stage_a", "cp_after")
        self.clone_ok("cp1", "cp_after_target", "--replace")
        self.restore_ok("cp1", "stage_b")
        exc, out = self.cli("delete", "cp_after", "--yes")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertFalse((self.cps / "cp_after").exists())

    def test_lock_released_on_exception_stale_reclaimed_and_unreadable_respected(self):
        self.seed_account("stage_a")
        lock_dir = self.cps / cm.LOCK_DIR_NAME
        with self.assertRaises(RuntimeError):
            with cm.checkpoint_lock(self.cps):
                raise RuntimeError("abort")
        self.assertFalse(lock_dir.exists(), "lock released on exception")

        # Live same-host owner (this test process) is respected, not stolen.
        lock_dir.mkdir(parents=True)
        (lock_dir / cm.LOCK_OWNER_FILE).write_text(
            json.dumps({
                "pid": os.getpid(), "host": cm.local_hostname(), "acquired_ms": cm.now_ms(),
                "token": "live-other", "tool": "test",
            }),
            encoding="utf-8",
        )
        self.assertIsNone(cm.stale_lock_reason(lock_dir))
        self.expect_refusal("create", "--account", "stage_a", "--name", "cp_live", contains="checkpoint lock busy")
        self.assertFalse((self.cps / "cp_live").exists())
        self.assertTrue((lock_dir / cm.LOCK_OWNER_FILE).is_file())

        # Dead same-host PID is stale and reclaimed atomically.
        dead_pid = _dead_pid()
        self.assertIs(cm.pid_alive(dead_pid), False)
        (lock_dir / cm.LOCK_OWNER_FILE).write_text(
            json.dumps({
                "pid": dead_pid, "host": cm.local_hostname(), "acquired_ms": cm.now_ms(),
                "token": "dead-owner", "tool": "test",
            }),
            encoding="utf-8",
        )
        self.assertIn("not running", cm.stale_lock_reason(lock_dir) or "")
        self.create_ok("stage_a", "cp_reclaimed")
        self.assertFalse(lock_dir.exists(), "stale lock reclaimed then released")

        # Unreadable owner metadata is not stolen during the grace period.
        lock_dir.mkdir(parents=True)
        (lock_dir / cm.LOCK_OWNER_FILE).write_text("{broken", encoding="utf-8")
        self.assertIsNone(cm.stale_lock_reason(lock_dir))
        self.expect_refusal("create", "--account", "stage_a", "--name", "cp_garbled", contains="checkpoint lock busy")
        self.assertFalse((self.cps / "cp_garbled").exists())
        shutil.rmtree(lock_dir)

    # ---- 10. interruption / recovery limits (G2) -------------------------
    def test_restore_abort_between_writes_rolls_back_and_releases_lock(self):
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        original = cm.atomic_write_bytes
        calls = {"n": 0}

        def aborting(target, raw):
            calls["n"] += 1
            if calls["n"] == 2:
                raise KeyboardInterrupt("simulated operator abort between writes")
            return original(target, raw)

        out = io.StringIO()
        with mock.patch.object(cm, "atomic_write_bytes", side_effect=aborting):
            with contextlib.redirect_stdout(out):
                with self.assertRaises(KeyboardInterrupt):
                    cm.main([
                        "--data-dir", str(self.data), "--checkpoints-dir", str(self.cps),
                        "--game-gate-port", str(self.game_gate_port),
                        "--recorder-gate-port", str(self.recorder_gate_port),
                        "restore", "cp1", "--account", "stage_b",
                    ])
        # Abort between writes rolls back to the prior target bytes.
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)
        self.assertEqual(list(self.data.glob("*.tmp")), [], "no temp files left behind")
        self.assertFalse((self.cps / cm.LOCK_DIR_NAME).exists(), "lock must be released on KeyboardInterrupt")

    def test_hard_kill_partial_restore_recovery_procedure(self):
        """Simulates a hard kill mid-restore (no rollback ran) and recovery.

        Interruption signature: backup exists under data/checkpoints/_rollback,
        one target file has new snapshot bytes, remaining targets are old, and a
        stale lock directory may remain. Guarantees are per-file only, so the
        operator recovers manually from _rollback or by re-running restore
        after validating the source checkpoint.
        """
        self.seed_account("stage_a", step_idx=1)
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        # Backup written before target mutation (as install_files does).
        backup_dir = self.cps / "_rollback" / "stage_b_20260101-000000"
        backup_dir.mkdir(parents=True)
        for name, raw in before_b.items():
            (backup_dir / name).write_bytes(raw)
        # First target write happened, then the process was killed: no rollback.
        first_snapshot = (self.cps / "cp1" / "files" / "progress_stage_a.json").read_bytes()
        (self.data / "progress_stage_b.json").write_bytes(first_snapshot)
        self.assertNotEqual(self.snapshot_bytes("stage_b"), before_b, "state is partially updated")
        # _rollback is ignored by listing and validation; cp1 still validates.
        self.assertEqual(cm.validate_checkpoint(self.cps, "cp1"), [])
        exc, out = self.cli("list")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("cp1", out)
        self.assertNotIn("_rollback", out)

        # Recovery A: restore every backed-up file manually from _rollback.
        for name, raw in before_b.items():
            (self.data / name).write_bytes((backup_dir / name).read_bytes())
        self.assertEqual(self.snapshot_bytes("stage_b"), before_b)

        # Recovery B: validate the source checkpoint, then re-run restore
        # (idempotent convergence to the checkpoint state).
        exc, out = self.cli("validate", "cp1")
        self.assertIsNone(exc, f"{exc} {out}")
        self.assertIn("OK cp1", out)
        self.restore_ok("cp1", "stage_b")
        prog_b = json.loads((self.data / "progress_stage_b.json").read_text(encoding="utf-8"))
        self.assertEqual(prog_b["task"]["step_idx"], 1)
        self.assertTrue((self.data / "progress_stage_b_chars.json").is_file())
        self.assertEqual(list(self.data.glob("*.tmp")), [])

    def test_rollback_failure_leaves_partial_state_and_releases_lock(self):
        """Documented limit: if rollback itself fails, targets stay partial and
        the error names ROLLBACK FAILED; the lock is still released."""
        self.seed_account("stage_a")
        self.create_ok("stage_a", "cp1")
        self.seed_account("stage_b", step_idx=0)
        before_b = self.snapshot_bytes("stage_b")
        original = cm.atomic_write_bytes
        calls = {"n": 0}

        def dead(target, raw):
            calls["n"] += 1
            if calls["n"] >= 2:
                raise OSError("simulated disk failure")
            return original(target, raw)

        with mock.patch.object(cm, "atomic_write_bytes", side_effect=dead):
            exc, out = self.cli("restore", "cp1", "--account", "stage_b")
        self.assertIsNotNone(exc, f"expected failure, out={out}")
        msg = str(exc)
        self.assertIn("ROLLBACK FAILED", msg)
        self.assertIn("failed to restore backup", msg)
        self.assertFalse((self.cps / cm.LOCK_DIR_NAME).exists(), "lock released even when rollback fails")
        # Partial state is a documented non-guarantee: targets differ from the
        # prior bytes, so manual recovery from _rollback is required.
        self.assertNotEqual(self.snapshot_bytes("stage_b"), before_b)
        backup_root = self.cps / "_rollback"
        self.assertTrue(backup_root.is_dir(), "pre-restore backup bytes remain for manual recovery")


if __name__ == "__main__":
    unittest.main(verbosity=2)

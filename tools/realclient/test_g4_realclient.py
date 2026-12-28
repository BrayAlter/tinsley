#!/usr/bin/env python3
"""Unit tests for the G4 real-client preparation/operation tooling.

Synthetic fixtures only: no database, network, game client or real secrets.
Run with:
    python3 -m unittest discover -s tools/realclient -p "test_*.py" -v
"""
from __future__ import annotations

import base64
import json
import os
import shutil
import sys
import tempfile
import time
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import g4_common as gc  # noqa: E402
import g4_realclient as rc  # noqa: E402
import prepare_g4_realclient as prep  # noqa: E402


FAKE_SECRETS = {
    "host": "127.0.0.1",
    "port": 55432,
    "database": "tinsley_dev",
    "roles": {
        "superuser": {"name": "tinsley_super", "password": "Sup3r-Secret-Pass-01"},
        "migrator": {"name": "tinsley_migrator", "password": "Migr@tor/Pass?02"},
        "server": {"name": "tinsley_server", "password": "Srv-Secr3t-Pass-03"},
        "blueprint": {"name": "tinsley_blueprint", "password": "Blue-Print-Pass-04"},
        "backup": {"name": "tinsley_backup", "password": "Back-Up-Pass-05"},
    },
    "service_tokens": {"operator": "tsvc_SecretTokenValue06"},
}
ACCOUNT_PW = "G4-TestAccountPass-07"


def _tmp_root() -> Path:
    d = Path(tempfile.mkdtemp(prefix="g4test-"))
    return d


def _cleanup(path: Path) -> None:
    shutil.rmtree(path, ignore_errors=True)


class RedactionTests(unittest.TestCase):
    def test_redact_replaces_raw_secret_values(self):
        text = f"dsn postgres://tinsley_server:{FAKE_SECRETS['roles']['server']['password']}@127.0.0.1/x"
        out = gc.redact(text, FAKE_SECRETS, [ACCOUNT_PW])
        self.assertNotIn(FAKE_SECRETS["roles"]["server"]["password"], out)
        self.assertIn("***", out)

    def test_secret_variants_cover_url_hex_and_base64(self):
        variants = gc.secret_variants(FAKE_SECRETS)
        pw = FAKE_SECRETS["roles"]["migrator"]["password"]
        self.assertIn(urllib.parse.quote(pw, safe=""), variants)
        self.assertIn(pw.encode().hex(), variants)
        self.assertIn(base64.b64encode(pw.encode()).decode(), variants)
        # longest-first ordering
        self.assertEqual(variants, sorted(variants, key=len, reverse=True))

    def test_redact_variants_removes_encoded_password(self):
        pw = ACCOUNT_PW.encode()
        payload = {
            "raw": ACCOUNT_PW,
            "hex": pw.hex(),
            "b64": base64.b64encode(pw).decode(),
            "url": urllib.parse.quote(ACCOUNT_PW, safe=""),
        }
        text = json.dumps(payload)
        cleaned, hits = gc.redact_variants(text, FAKE_SECRETS, [ACCOUNT_PW])
        self.assertGreater(hits, 0)
        for val in (ACCOUNT_PW, pw.hex(), base64.b64encode(pw).decode()):
            self.assertNotIn(val, cleaned)
        self.assertIn("***", cleaned)

    def test_scrub_file_only_writes_on_hit_and_scan_detects(self):
        root = _tmp_root()
        try:
            clean = root / "clean.log"
            clean.write_text("no secrets here\n", encoding="utf-8")
            self.assertEqual(gc.scrub_file(clean, FAKE_SECRETS), 0)
            self.assertFalse(gc.scan_file_for_secrets(clean, FAKE_SECRETS))

            dirty = root / "dirty.log"
            dirty.write_text('{"body":"' + ACCOUNT_PW.encode().hex() + '"}\n', encoding="utf-8")
            self.assertTrue(gc.scan_file_for_secrets(dirty, FAKE_SECRETS, [ACCOUNT_PW]))
            hits = gc.scrub_file(dirty, FAKE_SECRETS, [ACCOUNT_PW])
            self.assertGreaterEqual(hits, 1)
            self.assertNotIn(ACCOUNT_PW.encode().hex(), dirty.read_text(encoding="utf-8"))
            self.assertFalse(gc.scan_file_for_secrets(dirty, FAKE_SECRETS, [ACCOUNT_PW]))
        finally:
            _cleanup(root)

    def test_generated_password_policy(self):
        username = "<FIXTURE_ACCOUNT_3>"
        for _ in range(20):
            pw = prep._gen_password(username)
            self.assertGreaterEqual(len(pw), 12)
            self.assertNotIn(username.lower(), pw.lower())

    def test_cluster_key_is_deterministic(self):
        self.assertEqual(prep.cluster_key("g4c_a_1"), prep.cluster_key("g4c_a_1"))
        self.assertNotEqual(prep.cluster_key("g4c_a_1"), prep.cluster_key("<FIXTURE_ACCOUNT_B>"))


class DatabaseNameTests(unittest.TestCase):
    def test_rejects_shared_and_invalid_names(self):
        for bad in [
            "tinsley_dev", "postgres", "tinsley_g4_x;DROP TABLE game.accounts", "Tinsley_G4_Client",
            "tinsley_g4_client'--", "tinsley_g4_client/../x", "", None,
        ]:
            self.assertTrue(gc.db_name_issues(FAKE_SECRETS, bad), f"expected refusal for {bad!r}")

    def test_accepts_dedicated_disposable_name(self):
        self.assertEqual(gc.db_name_issues(FAKE_SECRETS, "tinsley_g4_client"), [])
        self.assertEqual(gc.validate_database_name("tinsley_g4_client", FAKE_SECRETS), "tinsley_g4_client")

    def test_validate_database_name_raises_safety_error(self):
        with self.assertRaises(gc.SafetyError):
            gc.validate_database_name("tinsley_dev", FAKE_SECRETS)
        with self.assertRaises(gc.SafetyError):
            gc.role_url(FAKE_SECRETS, "server", "tinsley_dev")

    def test_role_url_quotes_password_and_uses_requested_db(self):
        url = gc.role_url(FAKE_SECRETS, "migrator", "tinsley_g4_client")
        self.assertTrue(url.startswith("postgresql://tinsley_migrator:"))
        self.assertNotIn(FAKE_SECRETS["roles"]["migrator"]["password"], url)
        self.assertIn("/tinsley_g4_client?", url)

    def test_loopback_host_only(self):
        self.assertEqual(gc.db_host_issues(FAKE_SECRETS), [])
        self.assertTrue(gc.db_host_issues({"host": "10.0.0.5"}))
        self.assertTrue(gc.db_host_issues({"host": ""})) 

    def test_clean_env_strips_inherited_tinsley_vars(self):
        with mock.patch.dict(os.environ, {"TINSLEY_STORAGE_MODE": "postgres", "KEEP_ME": "1"}):
            env = gc.clean_env({"TINSLEY_DATA_DIR": "stage/data", "TINSLEY_EMPTY": None})
        self.assertNotIn("TINSLEY_STORAGE_MODE", env)
        self.assertIn("TINSLEY_DATA_DIR", env)
        self.assertNotIn("TINSLEY_EMPTY", env)
        self.assertEqual(env.get("KEEP_ME"), "1")


class PortTests(unittest.TestCase):
    def test_default_ports_are_valid_and_distinct(self):
        self.assertEqual(gc.ports_issues(gc.DEFAULT_PORTS), [])

    def test_rejects_missing_duplicate_and_out_of_range(self):
        self.assertTrue(gc.ports_issues({"ps_http": 8080}))
        dup = dict(gc.DEFAULT_PORTS)
        dup["account_api"] = dup["recorder"]
        self.assertTrue(any("both" in i for i in gc.ports_issues(dup)))
        bad = dict(gc.DEFAULT_PORTS)
        bad["ps_http"] = 70000
        self.assertTrue(gc.ports_issues(bad))
        bad2 = dict(gc.DEFAULT_PORTS)
        bad2["ps_http"] = True
        self.assertTrue(gc.ports_issues(bad2))

    def test_choose_ports_picks_distinct_free_ports(self):
        busy = {8080: True}  # only ps_http busy -> fixed port blocker, others free

        def fake_in_use(port):
            return bool(busy.get(port)) or port in (40000, 41000, 18080, 18101)

        with mock.patch.object(gc, "port_in_use", side_effect=fake_in_use), \
                mock.patch.object(gc, "listen_map", return_value={1234: "other.exe"}):
            chosen, notes, blockers = gc.choose_ports()
        self.assertTrue(any("ps_http" in b for b in blockers))
        self.assertEqual(gc.ports_issues(chosen), [])
        self.assertEqual(len(set(chosen.values())), 5)
        self.assertNotIn(40000, chosen.values())
        self.assertNotIn(41000, chosen.values())
        self.assertTrue(any("recorder" in n for n in notes))
        self.assertTrue(any("ps_gate" in n for n in notes))


class PathTests(unittest.TestCase):
    def test_root_must_be_outside_repo_and_client_saved(self):
        repo_root = gc.REPO / "tools" / "realclient" / "runtime-root"
        self.assertTrue(any("outside the repository" in i for i in gc.root_path_issues(repo_root)))
        self.assertTrue(gc.root_path_issues(gc.OFFICIAL_SAVED / "child"))
        self.assertTrue(gc.root_path_issues(gc.PS_SAVED))
        self.assertTrue(gc.root_path_issues(Path(gc.REPO.anchor) / "g4"))

    def test_root_accepts_isolated_workspace(self):
        root = _tmp_root()
        try:
            self.assertEqual(gc.root_path_issues(root), [])
        finally:
            _cleanup(root)

    def test_saved_dir_refusals(self):
        issues = gc.saved_dir_issues(gc.OFFICIAL_SAVED)
        self.assertTrue(any("official" in i for i in issues))
        self.assertTrue(gc.saved_dir_issues(gc.OFFICIAL_SAVED / "nested"))
        self.assertTrue(gc.saved_dir_issues(""))
        self.assertEqual(gc.saved_dir_issues(gc.PS_SAVED), [])
        self.assertTrue(gc.saved_dir_issues(Path("<OFFICIAL_SAVED_DIR>")))
        self.assertTrue(gc.saved_dir_issues(Path("<OFFICIAL_GAME_ROOT>")))

    def test_protected_output_paths(self):
        self.assertTrue(gc.protected_path_issues(gc.REPO / "docs" / "x.json"))
        self.assertTrue(gc.protected_path_issues(gc.OFFICIAL_SAVED / "x.json"))
        self.assertTrue(gc.protected_path_issues(gc.PS_SAVED / "x.json"))
        root = _tmp_root()
        try:
            self.assertEqual(gc.protected_path_issues(root / "out.json"), [])
        finally:
            _cleanup(root)

    def test_label_validation(self):
        for ok in ("01-before-login", "session_a", "Run.2026-12-28"):
            self.assertEqual(gc.validate_label(ok), ok)
        for bad in ("", "../escape", "a/b", "a\\b", "..", "-leading", "x" * 65, "a b", None, 5):
            with self.assertRaises(gc.SafetyError, msg=f"expected refusal for {bad!r}"):
                gc.validate_label(bad)

    def test_uuid_validation(self):
        good = "123e4567-e89b-12d3-a456-426614174000"
        self.assertEqual(gc.validate_uuid(good), good)
        for bad in ("", "not-a-uuid", "123e4567-e89b-12d3-a456-42661417400'; DROP TABLE game.accounts;--", 123):
            with self.assertRaises(gc.SafetyError):
                gc.validate_uuid(bad)


class RuntimeTests(unittest.TestCase):
    def _write_runtime(self, root: Path, **overrides):
        paths = gc.runtime_paths(root)
        doc = {
            "paths": paths,
            "ports": dict(gc.DEFAULT_PORTS),
            "database": gc.G4_DATABASE,
            "accounts": [],
        }
        doc.update(overrides)
        gc.write_json(paths["runtime_json"], doc)
        return doc

    def test_load_runtime_refuses_missing_and_foreign(self):
        root = _tmp_root()
        try:
            with self.assertRaises(gc.SafetyError):
                gc.load_runtime(root)
            self._write_runtime(root)
            rt = gc.load_runtime(root)
            self.assertEqual(rt["database"], gc.G4_DATABASE)
            other = _tmp_root()
            try:
                with self.assertRaises(gc.SafetyError):
                    gc.load_runtime(other)
            finally:
                _cleanup(other)
        finally:
            _cleanup(root)

    def test_load_runtime_refuses_bad_db_or_ports(self):
        root = _tmp_root()
        try:
            self._write_runtime(root, database="tinsley_dev")
            with self.assertRaises(gc.SafetyError):
                gc.load_runtime(root)
            dup = dict(gc.DEFAULT_PORTS)
            dup["recorder"] = dup["ps_gate"]
            self._write_runtime(root, ports=dup)
            with self.assertRaises(gc.SafetyError):
                gc.load_runtime(root)
        finally:
            _cleanup(root)

    def test_runtime_path_mismatch(self):
        root = _tmp_root()
        try:
            doc = self._write_runtime(root)
            doc["paths"]["root"] = str(_tmp_root())
            gc.write_json(Path(gc.runtime_paths(root)["runtime_json"]), doc)
            with self.assertRaises(gc.SafetyError):
                gc.load_runtime(root)
        finally:
            _cleanup(root)


class PrepareSafetyTests(unittest.TestCase):
    def _prep(self, root: Path):
        args = prep.build_parser().parse_args(["--dry-run", "--root", str(root), "--no-evidence"])
        p = prep.Prep(args)
        p.sec = FAKE_SECRETS
        return p

    def test_check_scrubs_secrets_and_records_blocker(self):
        root = _tmp_root()
        try:
            p = self._prep(root)
            leaked = f"failed with {FAKE_SECRETS['roles']['server']['password']} and {ACCOUNT_PW}"
            p._extra_secrets = (ACCOUNT_PW,)
            ok = p.check("thing", False, leaked)
            self.assertFalse(ok)
            self.assertTrue(p.report["blockers"])
            for blob in json.dumps(p.report):
                self.assertNotIn(FAKE_SECRETS["roles"]["server"]["password"], blob)
                self.assertNotIn(ACCOUNT_PW, blob)
        finally:
            _cleanup(root)

    def test_existing_accounts_reused_only_when_active(self):
        root = _tmp_root()
        try:
            cred_root = root / "secrets"
            cred_root.mkdir(parents=True)
            good = {
                "label": "primary", "username": "<DISPOSABLE_ACCOUNT>",
                "account_id": "11111111-1111-1111-1111-111111111111",
                "role_id": 1001, "status": "active", "password": ACCOUNT_PW,
            }
            stale = {
                "label": "secondary", "username": "<DISPOSABLE_ACCOUNT>",
                "account_id": "22222222-2222-2222-2222-222222222222",
                "role_id": 1002, "status": "active", "password": ACCOUNT_PW,
            }
            bad = {"label": "tertiary", "username": "x", "account_id": "../bad", "password": ACCOUNT_PW}
            gc.write_json(cred_root / "g4-accounts.json", {"accounts": [good, stale, bad]})

            p = self._prep(root)
            calls = []

            def fake_tools(tools_exe, sec, argv, **kw):
                calls.append(argv)
                aid = argv[-1]
                if aid == good["account_id"]:
                    return 0, {"account_id": aid, "username_norm": "<DISPOSABLE_ACCOUNT>", "status": "active", "role_id": 1001}, "", ""
                if aid == stale["account_id"]:
                    return 0, {"account_id": aid, "username_norm": "<DISPOSABLE_ACCOUNT>", "status": "disabled", "role_id": 1002}, "", ""
                return 1, None, "", "error"

            with mock.patch.object(p, "_tools_run", side_effect=fake_tools):
                valid, retired, old_doc = p._existing_accounts(Path("tinsley-tools.exe"), FAKE_SECRETS)
            self.assertIn("primary", valid)
            self.assertNotIn("secondary", valid)
            self.assertNotIn("tertiary", valid)
            self.assertEqual(valid["primary"]["password"], ACCOUNT_PW)
            self.assertEqual(len(retired), 2)
            self.assertIsNotNone(old_doc)
            self.assertTrue(all(c[0] == "account" and c[1] == "get" for c in calls))
        finally:
            _cleanup(root)

    def test_existing_accounts_handles_missing_or_corrupt_file(self):
        root = _tmp_root()
        try:
            p = self._prep(root)
            valid, retired, old_doc = p._existing_accounts(Path("tinsley-tools.exe"), FAKE_SECRETS)
            self.assertEqual((valid, retired, old_doc), ({}, [], None))
            (root / "secrets").mkdir(parents=True)
            (root / "secrets" / "g4-accounts.json").write_text("{not json", encoding="utf-8")
            valid, retired, old_doc = p._existing_accounts(Path("tinsley-tools.exe"), FAKE_SECRETS)
            self.assertEqual(valid, {})
            self.assertTrue(retired)
            self.assertIsNone(old_doc)
        finally:
            _cleanup(root)

    def test_prepare_writes_runtime_json_when_missing(self):
        root = _tmp_root()
        try:
            args = prep.build_parser().parse_args(["--prepare", "--root", str(root), "--no-evidence"])
            p = prep.Prep(args)
            p.sec = FAKE_SECRETS
            ports = dict(gc.DEFAULT_PORTS)
            bins = {"chosen": {"dir": "target/debug", "hashes": {"tinsley-server.exe": "ab"}, "embedded_commits": []}, "probes": []}
            rt = p._read_or_expected_runtime(bins, ports)
            rt_path = root / "runtime.json"
            self.assertTrue(rt_path.is_file())
            self.assertEqual(rt["database"], gc.G4_DATABASE)
            self.assertEqual(p.report["artifacts"]["runtime_json"], str(rt_path))
            loaded = gc.load_runtime(root)
            self.assertEqual(loaded["ports"], ports)
            self.assertEqual(p.mode, "prepare")
        finally:
            _cleanup(root)

    def test_restrict_file_leaves_file_readable(self):
        root = _tmp_root()
        try:
            path = root / "cred.json"
            path.write_text('{"accounts": []}\n', encoding="utf-8")
            self.assertTrue(gc.restrict_file(path))
            self.assertEqual(path.read_text(encoding="utf-8"), '{"accounts": []}\n')
            if os.name == "nt":
                self.assertTrue(gc._current_user_sid().startswith("S-1-"))
        finally:
            _cleanup(root)


class RealclientTests(unittest.TestCase):
    def _runtime_fixture(self, root: Path, password: str = ACCOUNT_PW):
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        run_id = "20261228T000000Z"
        run_dir = Path(paths["logs"]) / f"run-{run_id}"
        (run_dir).mkdir(parents=True, exist_ok=True)
        (run_dir / "ps.log").write_text("PS log line\n", encoding="utf-8")
        (run_dir / "recorder.log").write_text("gateway listening on 127.0.0.1:40000\n", encoding="utf-8")
        (Path(paths["data"]) / "logs").mkdir(parents=True, exist_ok=True)
        rt = {
            "schema_version": 1,
            "root": paths["root"],
            "paths": paths,
            "ports": dict(gc.DEFAULT_PORTS),
            "database": gc.G4_DATABASE,
            "repo_commit": "deadbeef" * 5,
            "repo_branch": "feature/phase-iii-persistence",
            "binaries": {"source_bin_dir": "target/debug"},
            "stage": {"manifest_ver": "1.0.1.16"},
            "evidence_dir": str(root / "evidence"),
            "accounts": [{"label": "primary", "username": "<DISPOSABLE_ACCOUNT>"}],
            "secrets_file": str(root / "secrets" / "dev-secrets.json"),
        }
        gc.write_json(paths["runtime_json"], rt)
        creds = {"accounts": [{
            "label": "primary", "username": "<DISPOSABLE_ACCOUNT>",
            "account_id": "11111111-1111-1111-1111-111111111111",
            "role_id": 1001, "status": "active", "password": password,
        }]}
        gc.write_json(paths["credentials"], creds)
        state = {
            "schema_version": 1, "run_id": run_id, "started_utc": gc.iso_utc(),
            "started_epoch": time.time() - 1, "pids": {"ps": 1, "recorder": 2},
            "ports": dict(gc.DEFAULT_PORTS), "run_dir": str(run_dir),
            "logs": {"ps": str(run_dir / "ps.log"), "recorder": str(run_dir / "recorder.log")},
            "saved_dir": str(gc.PS_SAVED), "second_login_policy": "takeover", "lease_secs": 300,
        }
        gc.write_json(Path(paths["run"]) / "current.json", state)
        return rt, creds, state, run_dir

    def test_diff_accounts_reports_changes(self):
        before = {
            "account": {"state_rev": 3, "status": "active"},
            "documents": [
                {"domain": "progress", "doc_rev": 1, "md5": "aa"},
                {"domain": "bag", "doc_rev": 1, "md5": "bb"},
                {"domain": "gone", "doc_rev": 1, "md5": "cc"},
            ],
            "table_counts": {"bag_items": 0, "quest_states": 2, "wallets": 1},
            "progress": {"map_id": 1}, "session": {"state": "active"},
            "welcome_deliveries": [], "admin_mail": [], "mail": [],
        }
        after = {
            "account": {"state_rev": 7, "status": "active"},
            "documents": [
                {"domain": "progress", "doc_rev": 2, "md5": "dd"},
                {"domain": "bag", "doc_rev": 1, "md5": "bb"},
                {"domain": "new", "doc_rev": 1, "md5": "ee"},
            ],
            "table_counts": {"bag_items": 3, "quest_states": 2, "wallets": 1},
            "progress": {"map_id": 2}, "session": {"state": "active"},
            "welcome_deliveries": [{"mail_id": 1}], "admin_mail": [], "mail": [],
        }
        d = rc.diff_accounts(before, after)
        self.assertEqual(d["state_rev"], {"before": 3, "after": 7, "delta": 4})
        changes = {x["domain"]: x["change"] for x in d["documents_changed"]}
        self.assertEqual(changes, {"progress": "changed", "gone": "removed", "new": "added"})
        self.assertEqual(d["table_count_deltas"], {"bag_items": {"before": 0, "after": 3, "delta": 3}})
        self.assertEqual(d["progress_after"], {"map_id": 2})

    def _args(self, **kw):
        ns = mock.Mock()
        for k, v in kw.items():
            setattr(ns, k, v)
        return ns

    def test_snapshot_refuses_bad_label_and_repo_output(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._runtime_fixture(root)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "snapshot_account", side_effect=AssertionError("must not query DB")):
                with self.assertRaises(gc.SafetyError):
                    rc.cmd_snapshot(self._args(root=str(root), label="../escape", account=None, out=None))
                with self.assertRaises(gc.SafetyError):
                    rc.cmd_snapshot(self._args(root=str(root), label="ok", account="bad/../x", out=None))
                self.assertEqual(rc.cmd_snapshot(self._args(root=str(root), label="ok", account=None, out=str(gc.REPO / "x.json"))), 2)
        finally:
            _cleanup(root)

    def test_analyze_refuses_unsafe_bundle_and_evidence_paths(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._runtime_fixture(root)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)):
                bad_bundle = self._args(root=str(root), bundle="../evil", before=None, after=None,
                                        evidence_dir=str(root / "ev"), run=None, force=False)
                with self.assertRaises(gc.SafetyError):
                    rc.cmd_analyze(bad_bundle)
                bad_ev = self._args(root=str(root), bundle="ok", before=None, after=None,
                                    evidence_dir=str(gc.REPO / "evidence"), run=None, force=False)
                self.assertEqual(rc.cmd_analyze(bad_ev), 2)
                bad_snap = self._args(root=str(root), bundle="ok", before="../../x", after=None,
                                      evidence_dir=str(root / "ev"), run=None, force=False)
                with self.assertRaises(gc.SafetyError):
                    rc.cmd_analyze(bad_snap)
        finally:
            _cleanup(root)

    def test_analyze_bundle_redacts_secrets_and_builds_context(self):
        root = _tmp_root()
        try:
            rt, creds, state, run_dir = self._runtime_fixture(root)
            capture = Path(rt["paths"]["data"]) / "logs" / "mitm-20261228-1.log"
            ev = [
                {"t_ms": 10, "dir": "c2s", "kind": "app", "cmd": 10001, "body": ACCOUNT_PW.encode().hex()},
                {"t_ms": 20, "dir": "s2c", "kind": "app", "cmd": 10002, "body": "00"},
                {"t_ms": 30, "dir": "c2s", "kind": "app", "cmd": 10117, "body": "01"},
                {"t_ms": 40, "dir": "udp", "kind": "udp", "cmd": 0, "body": ""},
            ]
            capture.write_text("\n".join(json.dumps(e) for e in ev) + "\n", encoding="utf-8")
            # also plant a raw password in the server log copy path to prove log scrubbing
            (run_dir / "ps.log").write_text(
                f"PS log line mention {ACCOUNT_PW} and hex {ACCOUNT_PW.encode().hex()}\n", encoding="utf-8")
            evidence = root / "evidence"
            args = self._args(root=str(root), bundle="session-01", before="01-before", after="02-after",
                              evidence_dir=str(evidence), run=None, force=False)

            def fake_tool(argv, env_extra=None, timeout=300):
                # simulate a G1 tool writing a decoded timeline that echoes the password
                out_dir = Path(env_extra["TINSLEY_CAPTURES_DIR"])
                (out_dir / "mitm-20261228-1.timeline.json").write_text(
                    json.dumps([{"cmd": 10001, "body": {"password": ACCOUNT_PW}}]), encoding="utf-8")
                return 0, f"timeline ok password={ACCOUNT_PW}", ""

            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_run_tool", side_effect=fake_tool):
                rc_code = rc.cmd_analyze(args)
            self.assertEqual(rc_code, 0)
            bundle = evidence / "sessions" / "session-01"
            doc = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["counts"]["captures"], 1)
            self.assertEqual(doc["counts"]["logs"], 2)
            self.assertTrue(doc["secrets_found_in_source_captures_or_logs"])
            self.assertIn("mitm-20261228-1.log", doc["secret_source_files_redacted"])
            self.assertGreater(doc["redactions_applied"], 0)
            self.assertEqual(doc["secrets_remaining_in_bundle"], [])
            self.assertEqual(doc["event_kinds"].get("app"), 3)
            self.assertEqual(doc["event_kinds"].get("udp"), 1)
            hc = doc["host_context"]
            for key in ("hostname", "platform", "database", "ports", "repo_commit", "saved_dir", "analyzed_utc"):
                self.assertIn(key, hc)
            self.assertEqual(hc["database"], gc.G4_DATABASE)
            self.assertTrue((bundle / "context" / "runtime.json").is_file())
            self.assertTrue((bundle / "context" / "run-state.json").is_file())
            for f in bundle.rglob("*"):
                if f.is_file():
                    self.assertFalse(gc.scan_file_for_secrets(f, FAKE_SECRETS, [ACCOUNT_PW]),
                                     f"secret survived in {f}")
        finally:
            _cleanup(root)

    def test_analyze_returns_error_without_captures(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._runtime_fixture(root)
            args = self._args(root=str(root), bundle="empty", before=None, after=None,
                              evidence_dir=str(root / "ev"), run=None, force=False)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)):
                self.assertEqual(rc.cmd_analyze(args), 1)
        finally:
            _cleanup(root)

    def test_status_reports_runtime_without_side_effects(self):
        root = _tmp_root()
        try:
            self._runtime_fixture(root)
            with mock.patch.object(rc.gc, "pid_image", return_value=None):
                code = rc.cmd_status(self._args(root=str(root)))
            self.assertEqual(code, 0)
        finally:
            _cleanup(root)


if __name__ == "__main__":
    unittest.main(verbosity=2)

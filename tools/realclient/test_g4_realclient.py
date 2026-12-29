#!/usr/bin/env python3
"""Unit tests for the G4 real-client preparation/operation tooling.

Synthetic fixtures only: no database, network, game client or real secrets.
Run with:
    python3 -m unittest discover -s tools/realclient -p "test_*.py" -v
"""
from __future__ import annotations

import base64
import contextlib
import io
import json
import os
import shutil
import subprocess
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
import g4_session as gs  # noqa: E402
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

# Synthetic client paths for tests only (never a real game install).
SYNTH_CLIENT_ROOT = Path(tempfile.gettempdir()) / "g4-synthetic-client"
SYNTH_PS_SAVED = SYNTH_CLIENT_ROOT / "private" / "SilverPalace" / "Saved"
SYNTH_OFFICIAL_SAVED = SYNTH_CLIENT_ROOT / "official" / "SilverPalace" / "Saved"

# Consistent synthetic account fixture identities.
FIXTURE_USERNAME = "fixture-account-1"
FIXTURE_SECONDARY_USERNAME = "fixture-account-2"
FIXTURE_PROBE_USERNAME = "fixture-probe"
FIXTURE_ACCOUNT_ID = "00000000-0000-4000-8000-000000000001"
FIXTURE_SECONDARY_ACCOUNT_ID = "00000000-0000-4000-8000-000000000002"
FIXTURE_OWNER_ACCOUNT_ID = "00000000-0000-4000-8000-0000000000ff"

# Isolate unit tests from any real machine-local config/env on this host.
_TEST_ENV_PATCH = None
_TEST_NONEXISTENT_CONFIG = Path(tempfile.gettempdir()) / "g4-test-no-such-local-config.json"


def setUpModule():
    global _TEST_ENV_PATCH
    _TEST_ENV_PATCH = mock.patch.dict(
        os.environ,
        {
            gc.LOCAL_CONFIG_ENV: str(_TEST_NONEXISTENT_CONFIG),
            gc.PS_SAVED_ENV: str(SYNTH_PS_SAVED),
            gc.OFFICIAL_SAVED_ENV: str(SYNTH_OFFICIAL_SAVED),
        },
        clear=False,
    )
    _TEST_ENV_PATCH.start()


def tearDownModule():
    if _TEST_ENV_PATCH is not None:
        _TEST_ENV_PATCH.stop()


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
        username = "fixture-account-3"
        for _ in range(20):
            pw = prep._gen_password(username)
            self.assertGreaterEqual(len(pw), 12)
            self.assertNotIn(username.lower(), pw.lower())

    def test_cluster_key_is_deterministic(self):
        self.assertEqual(prep.cluster_key(FIXTURE_USERNAME), prep.cluster_key(FIXTURE_USERNAME))
        self.assertNotEqual(prep.cluster_key(FIXTURE_USERNAME), prep.cluster_key("fixture-account-b"))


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
        self.assertTrue(gc.root_path_issues(SYNTH_OFFICIAL_SAVED / "child"))
        self.assertTrue(gc.root_path_issues(SYNTH_PS_SAVED))
        self.assertTrue(gc.root_path_issues(Path(gc.REPO.anchor) / "g4"))

    def test_root_accepts_isolated_workspace(self):
        root = _tmp_root()
        try:
            self.assertEqual(gc.root_path_issues(root), [])
        finally:
            _cleanup(root)

    def test_saved_dir_refusals(self):
        issues = gc.saved_dir_issues(SYNTH_OFFICIAL_SAVED)
        self.assertTrue(any("official" in i for i in issues))
        self.assertTrue(gc.saved_dir_issues(SYNTH_OFFICIAL_SAVED / "nested"))
        self.assertTrue(gc.saved_dir_issues(""))
        self.assertEqual(gc.saved_dir_issues(SYNTH_PS_SAVED), [])
        self.assertTrue(gc.saved_dir_issues(SYNTH_OFFICIAL_SAVED))
        self.assertTrue(gc.saved_dir_issues(SYNTH_OFFICIAL_SAVED.parent))

    def test_protected_output_paths(self):
        self.assertTrue(gc.protected_path_issues(gc.REPO / "docs" / "x.json"))
        self.assertTrue(gc.protected_path_issues(SYNTH_OFFICIAL_SAVED / "x.json"))
        self.assertTrue(gc.protected_path_issues(SYNTH_PS_SAVED / "x.json"))
        root = _tmp_root()
        try:
            self.assertEqual(gc.protected_path_issues(root / "out.json"), [])
        finally:
            _cleanup(root)

    def test_evidence_root_refuses_client_saved_dirs(self):
        root = _tmp_root()
        try:
            for bad in (SYNTH_OFFICIAL_SAVED, SYNTH_OFFICIAL_SAVED / "evidence",
                        SYNTH_PS_SAVED, SYNTH_PS_SAVED / "evidence"):
                self.assertTrue(gc.evidence_dir_issues(bad), bad)
                self.assertTrue(gc.protected_path_issues(bad), bad)
                self.assertTrue(gc.workspace_path_issues(bad / "x.json", root, allowed_roots=[root]), bad)
            self.assertEqual(gc.evidence_dir_issues(root / "evidence"), [])
        finally:
            _cleanup(root)

    def test_evidence_bundle_path_issues_require_strict_descendant(self):
        root = _tmp_root()
        try:
            ev = root / "evidence"
            sessions = ev / "sessions"
            sessions.mkdir(parents=True)
            self.assertEqual(gc.evidence_bundle_path_issues(ev, "bundle-1"), [])
            self.assertTrue(gc.evidence_bundle_path_issues(ev, "../escape"))
            self.assertTrue(gc.evidence_bundle_path_issues(ev, ""))
            # A path equal to the sessions directory is not a strict descendant.
            self.assertFalse(gc._strict_descendant(sessions, sessions))
            self.assertTrue(gc._strict_descendant(sessions / "bundle-1", sessions))
            self.assertTrue(gc.workspace_path_issues(root, root))
            self.assertEqual(gc.redirected_path_issues(sessions), [])
            other = _tmp_root()
            try:
                self.assertTrue(gc.workspace_path_issues(ev, other, allowed_roots=[ev]))
            finally:
                _cleanup(other)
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


class LocalConfigTests(unittest.TestCase):
    def test_local_config_supplies_saved_dirs_and_protected_ids(self):
        root = _tmp_root()
        try:
            cfg = root / "realclient-local.json"
            gc.write_json(cfg, {
                "ps_saved_dir": str(root / "client-private" / "Saved"),
                "official_saved_dir": str(root / "client-official" / "Saved"),
                "protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID],
            })
            env = {k: v for k, v in os.environ.items()
                   if k not in (gc.PS_SAVED_ENV, gc.OFFICIAL_SAVED_ENV)}
            env[gc.LOCAL_CONFIG_ENV] = str(cfg)
            with mock.patch.dict(os.environ, env, clear=True):
                self.assertEqual(gc.ps_saved_dir(), root / "client-private" / "Saved")
                self.assertEqual(gc.official_saved_dir(), root / "client-official" / "Saved")
                self.assertEqual(gc.protected_account_ids(required=True), [FIXTURE_OWNER_ACCOUNT_ID])
                self.assertTrue(gc.saved_dir_issues(root / "client-official" / "Saved"))
                self.assertEqual(gc.saved_dir_issues(root / "client-private" / "Saved"), [])
        finally:
            _cleanup(root)

    def test_missing_saved_config_fails_closed_with_clear_error(self):
        env = {k: v for k, v in os.environ.items()
               if k not in (gc.PS_SAVED_ENV, gc.OFFICIAL_SAVED_ENV)}
        env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
        with mock.patch.dict(os.environ, env, clear=True):
            self.assertIsNone(gc.ps_saved_dir())
            self.assertIsNone(gc.official_saved_dir())
            issues = gc.saved_dir_issues(Path(tempfile.gettempdir()) / "anywhere" / "Saved")
            self.assertTrue(any("not configured" in i for i in issues), issues)
            with self.assertRaises(gc.SafetyError) as ctx:
                gc.protected_account_ids(required=True)
            self.assertIn("protected_account_ids", str(ctx.exception))

    def test_protected_account_ids_validate_and_union_sources(self):
        extra = "00000000-0000-4000-8000-000000000003"
        ids = gc.protected_account_ids(
            rt={"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID]},
            local_config={"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID.upper(), extra]},
            required=True,
        )
        self.assertEqual(ids, [FIXTURE_OWNER_ACCOUNT_ID, extra])
        self.assertEqual(
            gc.parse_protected_account_ids(f"{extra}, {FIXTURE_OWNER_ACCOUNT_ID}"),
            [extra, FIXTURE_OWNER_ACCOUNT_ID],
        )
        # Store-compatible strict source validation: empty tokens and duplicates
        # (case-insensitive) within one source are refused.
        for bad in ([], "not-a-uuid", ["not-a-uuid"], [123], 42, None,
                    "", "   ", f"{extra},", f",{extra}", f"{extra},,{FIXTURE_OWNER_ACCOUNT_ID}",
                    [FIXTURE_OWNER_ACCOUNT_ID, FIXTURE_OWNER_ACCOUNT_ID],
                    [FIXTURE_OWNER_ACCOUNT_ID.upper(), FIXTURE_OWNER_ACCOUNT_ID],
                    f"{extra},{extra.upper()}", ["", extra]):
            with self.assertRaises(gc.SafetyError, msg=f"expected refusal for {bad!r}"):
                gc.parse_protected_account_ids(bad)
        with self.assertRaises(gc.SafetyError):
            gc.protected_account_ids(
                rt={"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID, FIXTURE_OWNER_ACCOUNT_ID]},
                local_config={"protected_account_ids": [extra]}, required=True,
            )
        with self.assertRaises(gc.SafetyError):
            gc.protected_account_ids(
                rt={"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID]},
                local_config={"protected_account_ids": f"{extra},"}, required=True,
            )
        # Explicit null is a malformed source, not an absent source.
        with self.assertRaises(gc.SafetyError):
            gc.protected_account_ids(
                rt={"protected_account_ids": None},
                local_config={"protected_account_ids": [extra]}, required=True,
            )
        with self.assertRaises(gc.SafetyError):
            gc.protected_account_ids(
                rt={"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID]},
                local_config={"protected_account_ids": None}, required=True,
            )
        # Merged canonical list must respect the store's 4096-byte limit.
        many_a = [f"00000000-0000-4000-8000-{i:012d}" for i in range(60)]
        many_b = [f"00000000-0000-4000-9000-{i:012d}" for i in range(60)]
        with self.assertRaises(gc.SafetyError):
            gc.protected_account_ids(
                rt={"protected_account_ids": many_a},
                local_config={"protected_account_ids": many_b}, required=True,
            )

    def test_local_config_inside_repo_is_rejected(self):
        with self.assertRaises(gc.SafetyError):
            gc.load_local_config(gc.REPO / "realclient-local.json")


class BlueprintConfigTests(unittest.TestCase):
    def _fixture(self, root: Path, protected=None):
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        bp_exe = Path(paths["bin"]) / "tinsley-blueprint.exe"
        bp_exe.write_text("placeholder", encoding="utf-8")
        rt = {
            "paths": paths,
            "ports": dict(gc.DEFAULT_PORTS),
            "database": gc.G4_DATABASE,
            "schema_version": 1,
            "root": paths["root"],
        }
        if protected is not None:
            rt["protected_account_ids"] = protected
        gc.write_json(paths["runtime_json"], rt)
        return rt

    def test_blueprint_env_passes_protected_ids(self):
        root = _tmp_root()
        try:
            rt = self._fixture(root, protected=[FIXTURE_OWNER_ACCOUNT_ID])
            paths = rt["paths"]
            env = rc._blueprint_env(rt, paths, rt["ports"], 8787, FAKE_SECRETS, None,
                                    [FIXTURE_OWNER_ACCOUNT_ID])
            self.assertEqual(env[gc.PROTECTED_ACCOUNT_IDS_ENV], FIXTURE_OWNER_ACCOUNT_ID)
            self.assertNotIn(ACCOUNT_PW, json.dumps(env))
        finally:
            _cleanup(root)

    def test_blueprint_start_fails_closed_without_protected_ids(self):
        root = _tmp_root()
        try:
            rt = self._fixture(root)
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            env.pop(gc.PROTECTED_ACCOUNT_IDS_ENV, None)
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, {})), \
                    mock.patch.object(gc, "port_in_use", return_value=False), \
                    mock.patch.object(rc.subprocess, "Popen") as popen, \
                    contextlib.redirect_stdout(io.StringIO()) as buf:
                code = rc.cmd_blueprint(mock.Mock(root=str(root), action="start", port=None))
            self.assertEqual(code, 2)
            popen.assert_not_called()
            self.assertIn("protected_account_ids", buf.getvalue())
        finally:
            _cleanup(root)

    def test_blueprint_start_passes_protected_env_from_runtime(self):
        root = _tmp_root()
        try:
            rt = self._fixture(root, protected=[FIXTURE_OWNER_ACCOUNT_ID])
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            env.pop(gc.PROTECTED_ACCOUNT_IDS_ENV, None)
            proc = mock.Mock(pid=4321)
            proc.poll.return_value = None
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, {})), \
                    mock.patch.object(gc, "port_in_use", return_value=False), \
                    mock.patch.object(rc, "_wait_ports", return_value=True), \
                    mock.patch.object(rc.subprocess, "Popen", return_value=proc) as popen, \
                    contextlib.redirect_stdout(io.StringIO()) as buf:
                code = rc.cmd_blueprint(mock.Mock(root=str(root), action="start", port=None))
            self.assertEqual(code, 0)
            child_env = popen.call_args.kwargs["env"]
            self.assertEqual(child_env[gc.PROTECTED_ACCOUNT_IDS_ENV], FIXTURE_OWNER_ACCOUNT_ID)
            state = json.loads((root / "run" / "blueprint.json").read_text(encoding="utf-8"))
            self.assertEqual(state["protected_accounts_count"], 1)
            self.assertNotIn(FIXTURE_OWNER_ACCOUNT_ID, buf.getvalue())
            self.assertNotIn(FIXTURE_OWNER_ACCOUNT_ID, json.dumps(state))
        finally:
            _cleanup(root)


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
                "label": "primary", "username": FIXTURE_USERNAME,
                "account_id": FIXTURE_ACCOUNT_ID,
                "role_id": 1001, "status": "active", "password": ACCOUNT_PW,
            }
            stale = {
                "label": "secondary", "username": FIXTURE_SECONDARY_USERNAME,
                "account_id": FIXTURE_SECONDARY_ACCOUNT_ID,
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
                    return 0, {"account_id": aid, "username_norm": FIXTURE_USERNAME, "status": "active", "role_id": 1001}, "", ""
                if aid == stale["account_id"]:
                    return 0, {"account_id": aid, "username_norm": FIXTURE_SECONDARY_USERNAME, "status": "disabled", "role_id": 1002}, "", ""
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

    def test_protected_accounts_fail_closed_without_config(self):
        root = _tmp_root()
        try:
            p = self._prep(root)
            with mock.patch.dict(os.environ, {gc.LOCAL_CONFIG_ENV: str(_TEST_NONEXISTENT_CONFIG)}, clear=False):
                os.environ.pop(gc.PROTECTED_ACCOUNT_IDS_ENV, None)
                p._resolve_protected_accounts()
            self.assertTrue(p.report["blockers"])
            chk = next(c for c in p.report["checks"] if c["name"] == "protected_account_ids")
            self.assertFalse(chk["ok"])
            self.assertIn("protected_account_ids", chk["detail"])
        finally:
            _cleanup(root)

    def test_protected_accounts_loaded_and_written_to_runtime(self):
        root = _tmp_root()
        try:
            cfg = root / "local.json"
            gc.write_json(cfg, {"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID]})
            args = prep.build_parser().parse_args(["--prepare", "--root", str(root), "--no-evidence"])
            p = prep.Prep(args)
            p.sec = FAKE_SECRETS
            with mock.patch.dict(os.environ, {gc.LOCAL_CONFIG_ENV: str(cfg)}, clear=False):
                p._resolve_protected_accounts()
                self.assertEqual(p._protected_account_ids, [FIXTURE_OWNER_ACCOUNT_ID])
                self.assertTrue(next(c for c in p.report["checks"]
                                     if c["name"] == "protected_account_ids")["ok"])
                # Protected UUIDs are scrubbed from report text/evidence.
                self.assertNotIn(FIXTURE_OWNER_ACCOUNT_ID, p.scrub(f"owner={FIXTURE_OWNER_ACCOUNT_ID}"))
                bins = {"chosen": {"dir": "target/debug", "hashes": {}, "embedded_commits": []}, "probes": []}
                rt = p._read_or_expected_runtime(bins, dict(gc.DEFAULT_PORTS))
            self.assertEqual(rt["protected_account_ids"], [FIXTURE_OWNER_ACCOUNT_ID])
            saved = json.loads((root / "runtime.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["protected_account_ids"], [FIXTURE_OWNER_ACCOUNT_ID])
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

    def test_failure_paths_create_nothing_under_client_or_protected_roots(self):
        base = _tmp_root()
        try:
            root = base / "runtime"
            client_saved = base / "client" / "Saved"
            (client_saved / "Version").mkdir(parents=True)
            (client_saved / "Version" / "Version.txt").write_text("1.0", encoding="utf-8")
            official_saved = base / "official" / "Saved"
            official_saved.mkdir(parents=True)
            protected = base / "protected" / "sensitive"
            protected.mkdir(parents=True)
            cfg = base / "local.json"
            gc.write_json(cfg, {
                "protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID],
                "protected_dirs": [str(protected)],
            })
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(cfg)
            env[gc.PS_SAVED_ENV] = str(client_saved)
            env[gc.OFFICIAL_SAVED_ENV] = str(official_saved)
            cases = (
                (client_saved / "evidence", client_saved / "report.json", client_saved),
                (protected / "evidence", protected / "report.json", protected),
            )
            for evidence, json_out, protected_root in cases:
                before = sorted(str(p.relative_to(protected_root)) for p in protected_root.rglob("*"))
                args = prep.build_parser().parse_args([
                    "--prepare", "--root", str(root),
                    "--evidence-dir", str(evidence),
                    "--json-out", str(json_out),
                ])
                p = prep.Prep(args)
                with mock.patch.dict(os.environ, env, clear=True), \
                        contextlib.redirect_stdout(io.StringIO()):
                    code = p.run()
                self.assertEqual(code, 1)
                self.assertFalse(evidence.exists())
                self.assertFalse(json_out.exists())
                self.assertEqual(
                    sorted(str(p.relative_to(protected_root))
                           for p in protected_root.rglob("*")),
                    before,
                )
            self.assertFalse(root.exists())
        finally:
            _cleanup(base)

    def test_write_evidence_validates_report_paths_before_mkdir(self):
        base = _tmp_root()
        try:
            root = base / "runtime"
            client_saved = base / "client" / "Saved"
            client_saved.mkdir(parents=True)
            official_saved = base / "official" / "Saved"
            official_saved.mkdir(parents=True)
            cfg = base / "local.json"
            gc.write_json(cfg, {"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID]})
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(cfg)
            env[gc.PS_SAVED_ENV] = str(client_saved)
            env[gc.OFFICIAL_SAVED_ENV] = str(official_saved)
            args = prep.build_parser().parse_args([
                "--dry-run", "--root", str(root),
                "--evidence-dir", str(client_saved / "evidence"),
                "--json-out", str(client_saved / "report.json"),
            ])
            p = prep.Prep(args)
            with mock.patch.dict(os.environ, env, clear=True):
                p._write_evidence()
            self.assertFalse((client_saved / "evidence").exists())
            self.assertFalse((client_saved / "history").exists())
            self.assertFalse((client_saved / "report.json").exists())
            # Valid evidence with an invalid JSON output still writes no client/protected file.
            evidence = base / "evidence"
            args2 = prep.build_parser().parse_args([
                "--dry-run", "--root", str(root),
                "--evidence-dir", str(evidence),
                "--json-out", str(client_saved / "report.json"),
            ])
            p2 = prep.Prep(args2)
            with mock.patch.dict(os.environ, env, clear=True):
                p2._write_evidence()
            self.assertTrue((evidence / "readiness-latest.json").is_file())
            self.assertTrue((evidence / "history").is_dir())
            self.assertFalse((client_saved / "report.json").exists())
        finally:
            _cleanup(base)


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
            "accounts": [{"label": "primary", "username": FIXTURE_USERNAME}],
            "secrets_file": str(root / "secrets" / "dev-secrets.json"),
        }
        gc.write_json(paths["runtime_json"], rt)
        creds = {"accounts": [{
            "label": "primary", "username": FIXTURE_USERNAME,
            "account_id": FIXTURE_ACCOUNT_ID,
            "role_id": 1001, "status": "active", "password": password,
        }]}
        gc.write_json(paths["credentials"], creds)
        state = {
            "schema_version": 1, "run_id": run_id, "started_utc": gc.iso_utc(),
            "started_epoch": time.time() - 1, "pids": {"ps": 1, "recorder": 2},
            "ports": dict(gc.DEFAULT_PORTS), "run_dir": str(run_dir),
            "logs": {"ps": str(run_dir / "ps.log"), "recorder": str(run_dir / "recorder.log")},
            "saved_dir": str(SYNTH_PS_SAVED), "second_login_policy": "takeover", "lease_secs": 300,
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

    def _link_dir(self, link: Path, target: Path, *, junction: bool = False) -> bool:
        if os.name == "nt" and junction:
            r = subprocess.run(
                ["cmd", "/c", "mklink", "/J", str(link), str(target)],
                capture_output=True, text=True, timeout=30,
            )
            return r.returncode == 0
        try:
            os.symlink(str(target), str(link), target_is_directory=True)
            return True
        except (OSError, NotImplementedError):
            return False

    def _unlink_dir(self, link: Path) -> None:
        try:
            os.unlink(link)
        except OSError:
            try:
                os.rmdir(link)
            except OSError:
                pass

    def _redirect_targets(self, base: Path):
        root = base / "runtime"
        rt, creds, _state, _run_dir = self._runtime_fixture(root)
        (root / "marker.txt").write_text("keep\n", encoding="utf-8")
        evidence = base / "evidence"
        sibling = evidence / "keep"
        external = base / "external"
        for d in (sibling, external):
            d.mkdir(parents=True, exist_ok=True)
            (d / "marker.txt").write_text("keep\n", encoding="utf-8")
        (evidence / "sessions").mkdir(parents=True, exist_ok=True)
        return rt, creds, evidence, {
            "runtime": root, "evidence_sibling": sibling, "external": external,
        }

    def _assert_redirected_bundles_refused(self, *, junction: bool) -> None:
        base = _tmp_root()
        try:
            rt, creds, evidence, targets = self._redirect_targets(base)
            sessions = evidence / "sessions"
            tested = 0
            for kind, target in targets.items():
                link = sessions / f"bundle-{kind}"
                if not self._link_dir(link, target, junction=junction):
                    if junction:
                        self.fail(f"could not create redirect link for {kind}")
                    continue
                tested += 1
                try:
                    before = sorted(str(p.relative_to(target)) for p in target.rglob("*"))
                    args = self._args(
                        root=str(targets["runtime"]), bundle=f"bundle-{kind}",
                        before=None, after=None, evidence_dir=str(evidence),
                        run=None, force=True,
                    )
                    with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                            contextlib.redirect_stdout(io.StringIO()) as buf:
                        code = rc.cmd_analyze(args)
                    self.assertEqual(code, 2, f"{kind}: {buf.getvalue()}")
                    self.assertTrue(target.is_dir(), kind)
                    self.assertTrue((target / "marker.txt").is_file(), kind)
                    self.assertEqual((target / "marker.txt").read_text(encoding="utf-8"), "keep\n")
                    self.assertEqual(
                        sorted(str(p.relative_to(target)) for p in target.rglob("*")), before, kind,
                    )
                finally:
                    self._unlink_dir(link)
            if not junction and tested == 0:
                self.skipTest("cannot create directory symlink on this host")
        finally:
            _cleanup(base)

    def test_analyze_force_refuses_junction_bundle_redirects(self):
        self._assert_redirected_bundles_refused(junction=True)

    def test_analyze_force_refuses_symlink_bundle_redirects(self):
        self._assert_redirected_bundles_refused(junction=False)

    def test_analyze_force_replaces_ordinary_bundle(self):
        base = _tmp_root()
        try:
            root = base / "runtime"
            rt, creds, _state, _run_dir = self._runtime_fixture(root)
            evidence = base / "evidence"
            bundle = evidence / "sessions" / "replace-me"
            bundle.mkdir(parents=True)
            (bundle / "old.txt").write_text("old\n", encoding="utf-8")
            args = self._args(
                root=str(root), bundle="replace-me", before=None, after=None,
                evidence_dir=str(evidence), run=None, runs=None, all_runs=False,
                force=True, allow_no_captures=True,
            )
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_run_tool", return_value=(0, "", "")), \
                    contextlib.redirect_stdout(io.StringIO()):
                code = rc.cmd_analyze(args)
            self.assertEqual(code, 0)
            self.assertFalse((bundle / "old.txt").exists())
            self.assertTrue((bundle / "bundle.json").is_file())
        finally:
            _cleanup(base)

    def test_analyze_refuses_evidence_inside_client_saved_and_creates_nothing(self):
        base = _tmp_root()
        try:
            root = base / "runtime"
            rt, creds, _state, _run_dir = self._runtime_fixture(root)
            client_saved = base / "client" / "Saved"
            (client_saved / "Version").mkdir(parents=True)
            (client_saved / "Version" / "Version.txt").write_text("1.0", encoding="utf-8")
            official = base / "official" / "Saved"
            official.mkdir(parents=True)
            env = {k: v for k, v in os.environ.items()}
            env[gc.PS_SAVED_ENV] = str(client_saved)
            env[gc.OFFICIAL_SAVED_ENV] = str(official)
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            before = sorted(str(p.relative_to(client_saved)) for p in client_saved.rglob("*"))
            args = self._args(
                root=str(root), bundle="bundle-1", before=None, after=None,
                evidence_dir=str(client_saved / "evidence"), run=None, force=True,
            )
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    contextlib.redirect_stdout(io.StringIO()):
                code = rc.cmd_analyze(args)
            self.assertEqual(code, 2)
            self.assertFalse((client_saved / "evidence").exists())
            self.assertEqual(
                sorted(str(p.relative_to(client_saved)) for p in client_saved.rglob("*")), before,
            )
        finally:
            _cleanup(base)

    def test_status_reports_runtime_without_side_effects(self):
        root = _tmp_root()
        try:
            self._runtime_fixture(root)
            with mock.patch.object(rc.gc, "pid_image", return_value=None):
                code = rc.cmd_status(self._args(root=str(root)))
            self.assertEqual(code, 0)
        finally:
            _cleanup(root)


class SessionReconstructionTests(unittest.TestCase):
    @staticmethod
    def _ev(t, d, cmd, body=None, kind="app"):
        return {"t_ms": t, "dir": d, "kind": kind, "cmd": cmd, "body": body if body is not None else ""}

    def test_build_reconstruction_extracts_pairs_quests_rewards_and_segments(self):
        cap1 = [
            self._ev(0, "sys", 0, "mitm #1 from 127.0.0.1:50000 -> 127.0.0.1:41000", kind="state"),
            self._ev(100, "c2s", 10001, {"username": FIXTURE_USERNAME}),
            self._ev(110, "s2c", 10002, {"result": 0}),
            self._ev(200, "c2s", 10311, {"task_id": 101}),
            self._ev(210, "s2c", 10312, {"result": 0}),
            self._ev(220, "s2c", 10302, {"task_id": 101, "step": 1}),
            self._ev(230, "s2c", 10212, {"id#1": 1001, "num#2": 3}),
            self._ev(240, "s2c", 10212, {"item_id": 1001, "num": -1}),
            self._ev(250, "s2c", 10404, {"money_type": 1, "value": -50}),
            self._ev(300, "c2s", 10001, {"username": FIXTURE_USERNAME}),
            self._ev(310, "s2c", 10002, {"result": 0}),
        ]
        cap2 = [
            self._ev(10, "c2s", 10213, {"item_id": 1001}),
            self._ev(20, "s2c", 10214, {"result": 5}),
        ]
        run_caps = [
            {"run_id": "run-1", "captures": [{"name": "mitm-1.log", "events": cap1}]},
            {"run_id": "run-2", "captures": [{"name": "mitm-2.log", "events": cap2}]},
        ]
        summary = gs.build_reconstruction(run_caps, gap_seconds=300)
        phases = [s["phase"] for s in summary["segments"]]
        self.assertEqual(phases, ["initial", "relogin", "restart"])
        self.assertEqual(summary["totals"]["runs"], 2)
        first = summary["segments"][0]
        self.assertIn("10311", [str(p["cmd"]) for p in first["requests"]])
        accept = next(p for p in first["requests"] if p["cmd"] == 10311)
        self.assertTrue(accept["matched"])
        self.assertEqual(accept["result"], 0)
        self.assertTrue(first["quest_progression"])
        self.assertEqual(first["rewards"]["items_granted"][0]["item_id"], 1001)
        self.assertEqual(first["rewards"]["items_granted"][0]["count"], 3)
        self.assertEqual(first["rewards"]["items_consumed"][0]["count"], 1)
        self.assertEqual(first["rewards"]["net_item_delta"][1001], 2)
        self.assertEqual(first["rewards"]["money_changes"][0]["value"], -50)
        self.assertEqual(first["rewards"]["money_changes"][0]["kind"], "consume")
        second = summary["segments"][1]
        self.assertTrue(any(e["cmd"] == 10001 for e in second["requests"]))
        third = summary["segments"][2]
        self.assertTrue(any(a["severity"] == "error" for a in third["anomalies"]))

    def test_events_from_capture_prefers_matching_timeline_and_falls_back(self):
        root = _tmp_root()
        try:
            cap = root / "mitm-1.log"
            cap.write_text("mitm #1\n" + "\n".join(json.dumps(e) for e in [
                self._ev(10, "c2s", 10311, "01"), self._ev(20, "s2c", 10312, "0a00"),
            ]) + "\n", encoding="utf-8")
            tl = root / "mitm-1.timeline.json"
            tl.write_text(json.dumps([
                {"t_ms": 10, "dir": "c2s", "kind": "app", "cmd": 10311, "name": "task accept", "body": {"task_id": 101}},
                {"t_ms": 20, "dir": "s2c", "kind": "app", "cmd": 10312, "name": "task accept rsp", "body": {"result": 0}},
            ]), encoding="utf-8")
            evs = gs.events_from_capture(cap, tl)
            apps = [e for e in evs if e["kind"] == "app"]
            self.assertEqual(apps[0]["body"], {"task_id": 101})
            self.assertEqual(apps[0]["name"], "task accept")
            # mismatched timeline length -> raw hex fallback
            tl.write_text(json.dumps([{"kind": "app", "cmd": 10311, "body": {"x": 1}}]), encoding="utf-8")
            evs2 = gs.events_from_capture(cap, tl)
            apps2 = [e for e in evs2 if e["kind"] == "app"]
            self.assertEqual(apps2[0]["body"], "01")
        finally:
            _cleanup(root)

    def test_render_report_includes_db_blueprint_and_log_sections(self):
        summary = gs.build_reconstruction([{"run_id": "r1", "captures": [{"name": "mitm-1.log", "events": [
            self._ev(10, "c2s", 10001, {"username": "u"}), self._ev(20, "s2c", 10002, {"result": 0}),
        ]}]}])
        before = {"account": {"state_rev": 3}, "operations": [], "quests": {}, "achievements": [],
                  "bag_items": [], "wallets": [], "mail": [], "welcome_deliveries": [], "admin_mail": [],
                  "documents": [], "table_counts": {}}
        after = {"account": {"state_rev": 8}, "operations": [{"operation_id": "op-1", "operation_kind": "task.accept",
                  "result_revision": 8, "details": {"task_id": 101}}],
                 "quests": {"states": [{"scope": "main", "task_key": "main", "task_id": 101, "step_idx": 1}],
                            "accepted": [{"task_id": 101, "position": 0}], "completions": []},
                 "achievements": [{"achievement_id": 7, "progress": 1, "completed": True}],
                 "bag_items": [{"item_id": 1001, "count": 2}], "wallets": [{"money_type": 1, "amount": 50}],
                 "mail": [{"mail_id": 1, "delivered": True}], "welcome_deliveries": [], "admin_mail": [],
                 "documents": [], "table_counts": {}}
        db_diff = {"before": "b", "after": "a", "snapshot_before_utc": "t0", "snapshot_after_utc": "t1",
                   "accounts": {"primary": rc.diff_accounts(before, after)}}
        bp = {"admin_audit_new": [{"id": 2, "ts_utc": "t", "actor": "owner", "action": "mail.send",
                                   "target": "primary", "result": "ok", "detail": {"subject": "hi"}}],
              "admin_audit_new_count": 1, "total_rows_before": 1, "total_rows_after": 2,
              "local_audit_new": [{"action": "mail.send"}], "local_audit_new_count": 1}
        md = gs.render_reconstruction_markdown(summary, db_diff=db_diff, blueprint_audit=bp,
                                               server_logs={"logs/ps.log": {"lines": 5, "db_mode_marker": True,
                                                                            "error_lines": 0, "warn_lines": 0, "bytes": 120}},
                                               collector={"checkpoints": [{"label": "chk-1", "captured_utc": "t"}]})
        for needle in ("## Segments", "## Requests and responses", "## Quest progression",
                       "## Rewards and resource consumption", "## Database state transitions",
                       "task.accept", "achievement_id", "## Blueprint admin audit snapshot",
                       "mail.send", "## Server / DB-mode logs", "## Automated collection checkpoints"):
            self.assertIn(needle, md)
        self.assertIn("initial", md)


class SnapshotEnhancementTests(unittest.TestCase):
    def test_snapshot_account_includes_operations_quests_rewards_mail_and_revisions(self):
        def fake_json(sec, role, db, sql):
            if "FROM game.accounts WHERE" in sql:
                return {"state_rev": 5, "status": "active", "role_id": 1001}
            if "FROM ops.account_sessions" in sql:
                return {"state": "active", "revision_seen": 5}
            if "FROM game.account_progress" in sql:
                return {"map_id": 1, "main_task_id": 101}
            if "FROM game.account_documents" in sql:
                return [{"domain": "progress", "doc_rev": 2, "bytes": 10, "md5": "aa", "doc": {"map": 1}}]
            if "json_build_object('bag_items'" in sql:
                return {"bag_items": 1, "quest_states": 1, "account_operations": 1}
            if "FROM game.account_mail" in sql:
                return [{"mail_id": 1, "delivered": True, "read": False, "claimed": False, "deleted": False}]
            if "FROM game.welcome_deliveries" in sql:
                return [{"mail_id": 900000001, "mode": "automatic", "template_revision": 1, "delivered": True}]
            if "FROM admin.mail_recipients" in sql:
                return []
            if "FROM game.account_operations" in sql:
                return [{"operation_id": "op-1", "operation_kind": "task.accept", "result_revision": 5,
                         "request_hash": "h", "details": {"task_id": 101}, "created_at": "t"}]
            if "FROM game.quest_states" in sql:
                return [{"scope": "main", "task_key": "main", "task_id": 101, "step_idx": 1}]
            if "FROM game.quest_accepted" in sql:
                return [{"task_id": 101, "position": 0}]
            if "FROM game.quest_completions" in sql:
                return []
            if "FROM game.achievement_state" in sql:
                return [{"achievement_id": 7, "progress": 1, "completed": True, "claimed": False}]
            if "FROM game.bag_items" in sql:
                return [{"item_id": 10, "count": 2}]
            if "FROM game.wallets" in sql:
                return [{"money_type": 1, "amount": 50}]
            if "FROM game.wallet_legacy" in sql:
                return {"amount": 50}
            raise AssertionError(f"unexpected SQL: {sql[:120]}")

        acct = {"label": "primary", "username": FIXTURE_USERNAME, "account_id": FIXTURE_ACCOUNT_ID}
        with mock.patch.object(gc, "psql_json", side_effect=fake_json), \
                mock.patch.object(gc, "psql_value", return_value=""):
            a = rc.snapshot_account(FAKE_SECRETS, gc.G4_DATABASE, acct)
        for key in ("operations", "quests", "achievements", "bag_items", "wallets", "wallet_legacy", "revisions"):
            self.assertIn(key, a)
        self.assertEqual(a["operations"][0]["operation_kind"], "task.accept")
        self.assertEqual(a["quests"]["states"][0]["task_id"], 101)
        self.assertEqual(a["achievements"][0]["achievement_id"], 7)
        self.assertEqual(a["bag_items"][0]["count"], 2)
        self.assertEqual(a["wallets"][0]["amount"], 50)
        self.assertEqual(a["documents"][0]["doc"], {"map": 1})
        self.assertFalse(a["revisions"]["account_revisions_table"]["present"])
        self.assertEqual(a["revisions"]["document_revs"], {"progress": 2})

    def test_snapshot_blueprint_audit_reads_db_and_local_audit(self):
        root = _tmp_root()
        try:
            data = root / "data"
            bp = data / "blueprint"
            bp.mkdir(parents=True)
            (bp / "audit.jsonl").write_text(
                json.dumps({"action": "mail.welcome_activate", "actor": "owner"}) + "\n" +
                json.dumps({"action": "mail.send", "detail": f"secret {ACCOUNT_PW}"}) + "\n", encoding="utf-8")
            rt = {"paths": {"data": str(data)}}
            calls = []

            def fake_json(sec, role, db, sql):
                calls.append(sql)
                if "admin.audit_log" in sql:
                    return {"total_rows": 2, "max_id": 2, "entries": [
                        {"id": 1, "action": "account.policy_set", "actor": "operator:g4-realclient"},
                        {"id": 2, "action": "mail.welcome_activate", "actor": "operator:g4-realclient"},
                    ]}
                return {"welcome": {"enabled": True, "active_revision": 1}, "welcome_revisions": 1,
                        "admin_mail_messages": 0, "admin_mail_recipients": 0}

            with mock.patch.object(gc, "psql_json", side_effect=fake_json):
                out = rc.snapshot_blueprint_audit(FAKE_SECRETS, gc.G4_DATABASE, rt)
            self.assertEqual(out["admin_audit_log"]["max_id"], 2)
            self.assertEqual(len(out["admin_audit_log"]["entries"]), 2)
            self.assertTrue(out["local_audit"]["present"])
            self.assertEqual(out["local_audit"]["lines"], 2)
            self.assertEqual(len(out["local_audit"]["entries"]), 2)
            self.assertTrue(out["digest"])
            # query failure is recorded, local audit is still captured
            with mock.patch.object(gc, "psql_json", side_effect=RuntimeError("no db")):
                out2 = rc.snapshot_blueprint_audit(FAKE_SECRETS, gc.G4_DATABASE, rt)
            self.assertIn("no db", out2["admin_audit_log"]["error"])
            self.assertEqual(out2["local_audit"]["lines"], 2)
        finally:
            _cleanup(root)

    def test_write_snapshot_doc_redacts_raw_hex_and_base64_secret(self):
        root = _tmp_root()
        try:
            doc = {"note": ACCOUNT_PW, "hex": ACCOUNT_PW.encode().hex(),
                   "b64": base64.b64encode(ACCOUNT_PW.encode()).decode()}
            out = root / "snap.json"
            hits = rc.write_snapshot_doc(out, doc, FAKE_SECRETS, [ACCOUNT_PW])
            self.assertGreater(hits, 0)
            text = out.read_text(encoding="utf-8")
            for val in (ACCOUNT_PW, ACCOUNT_PW.encode().hex(), base64.b64encode(ACCOUNT_PW.encode()).decode()):
                self.assertNotIn(val, text)
        finally:
            _cleanup(root)

    def test_diff_accounts_reports_operations_quests_rewards_mail_and_revisions(self):
        before = {
            "account": {"state_rev": 3, "status": "active"},
            "documents": [{"domain": "progress", "doc_rev": 1, "md5": "aa"}],
            "table_counts": {"bag_items": 0, "account_operations": 0},
            "operations": [],
            "quests": {"states": [], "accepted": [], "completions": []},
            "achievements": [],
            "bag_items": [],
            "wallets": [{"money_type": 1, "amount": 100}],
            "wallet_legacy": {"amount": 100},
            "mail": [],
            "welcome_deliveries": [], "admin_mail": [],
            "revisions": {"state_rev": 3, "document_revs": {"progress": 1},
                          "account_revisions_table": {"present": False}},
        }
        after = {
            "account": {"state_rev": 6, "status": "active"},
            "documents": [{"domain": "progress", "doc_rev": 2, "md5": "bb"}],
            "table_counts": {"bag_items": 1, "account_operations": 1},
            "operations": [{"operation_id": "op-1", "operation_kind": "task.accept", "result_revision": 6,
                            "request_hash": "h", "details": {"task_id": 101}}],
            "quests": {
                "states": [{"scope": "main", "task_key": "main", "task_id": 101, "step_idx": 1,
                            "progress": [1], "finished": [], "slot": 0, "task_type": 0, "subquest": False}],
                "accepted": [{"task_id": 101, "position": 0}],
                "completions": [{"task_id": 101, "completed": True, "completed_pos": 0,
                                 "finish_claimed": False, "finish_claimed_pos": None}],
            },
            "achievements": [{"achievement_id": 7, "progress": 1, "completed": True, "claimed": False}],
            "bag_items": [{"item_id": 10, "count": 2}],
            "wallets": [{"money_type": 1, "amount": 50}],
            "wallet_legacy": {"amount": 50},
            "mail": [{"mail_id": 1, "delivered": True, "read": False, "claimed": False, "deleted": False}],
            "welcome_deliveries": [], "admin_mail": [],
            "revisions": {"state_rev": 6, "document_revs": {"progress": 2},
                          "account_revisions_table": {"present": False}},
        }
        d = rc.diff_accounts(before, after)
        self.assertEqual(d["state_rev"]["delta"], 3)
        self.assertEqual(len(d["operations_added"]), 1)
        self.assertEqual(d["operations_added"][0]["operation_kind"], "task.accept")
        self.assertEqual(len(d["quest_changes"]["states"]["added"]), 1)
        self.assertEqual(len(d["quest_changes"]["accepted"]["added"]), 1)
        self.assertEqual(len(d["quest_changes"]["completions"]["added"]), 1)
        self.assertEqual(d["achievement_changes"][0]["achievement_id"], 7)
        self.assertEqual(d["bag_changes"][0], {"item_id": 10, "before": None, "after": 2, "delta": 2})
        self.assertEqual(d["wallet_changes"]["wallets"][0]["delta"], -50)
        self.assertEqual(d["wallet_changes"]["wallet_legacy"]["delta"], -50)
        self.assertEqual(len(d["mail_changes"]["account_mail_added"]), 1)
        self.assertEqual(d["account_revisions"]["document_rev_changes"][0],
                         {"domain": "progress", "before": 1, "after": 2})

    def test_diff_blueprint_audit_reports_new_admin_and_local_entries(self):
        before = {"admin_audit_log": {"total_rows": 1, "max_id": 1, "entries": [{"id": 1, "action": "old"}]},
                  "local_audit": {"present": True, "lines": 1, "entries": [{"action": "old"}]},
                  "admin_state": {"welcome": {"enabled": True}}}
        after = {"admin_audit_log": {"total_rows": 3, "max_id": 3, "entries": [
                     {"id": 1, "action": "old"}, {"id": 2, "action": "mail.send"},
                     {"id": 3, "action": "rewards.policy_update"}]},
                 "local_audit": {"present": True, "lines": 3, "entries": [
                     {"action": "old"}, {"action": "mail.send"}, {"action": "rewards.policy_update"}]},
                 "admin_state": {"welcome": {"enabled": False}}}
        d = rc.diff_blueprint_audit(before, after)
        self.assertEqual(d["admin_audit_new_count"], 2)
        self.assertEqual([e["action"] for e in d["admin_audit_new"]], ["mail.send", "rewards.policy_update"])
        self.assertEqual(d["local_audit_new_count"], 2)
        self.assertTrue(d["admin_state_changed"])
        self.assertEqual(rc.diff_blueprint_audit({}, after)["admin_audit_new_count"], 3)


class RecordingTests(unittest.TestCase):
    def _fixture(self, root: Path, password: str = ACCOUNT_PW):
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        run_id = "20261228T000000Z"
        run_dir = Path(paths["logs"]) / f"run-{run_id}"
        run_dir.mkdir(parents=True, exist_ok=True)
        (run_dir / "ps.log").write_text("G2 database account mode active\n", encoding="utf-8")
        (run_dir / "recorder.log").write_text("gateway listening on 127.0.0.1:40000\n", encoding="utf-8")
        (Path(paths["data"]) / "logs").mkdir(parents=True, exist_ok=True)
        rt = {
            "schema_version": 1, "root": paths["root"], "paths": paths, "ports": dict(gc.DEFAULT_PORTS),
            "database": gc.G4_DATABASE, "repo_commit": "deadbeef" * 5,
            "repo_branch": "feature/phase-iii-persistence",
            "binaries": {"source_bin_dir": "target/debug"}, "stage": {"manifest_ver": "1.0.1.16"},
            "evidence_dir": str(root / "evidence"),
            "accounts": [{"label": "primary", "username": FIXTURE_USERNAME}],
            "secrets_file": str(root / "secrets" / "dev-secrets.json"),
        }
        gc.write_json(paths["runtime_json"], rt)
        creds = {"accounts": [{
            "label": "primary", "username": FIXTURE_USERNAME,
            "account_id": FIXTURE_ACCOUNT_ID,
            "role_id": 1001, "status": "active", "password": password,
        }]}
        gc.write_json(paths["credentials"], creds)
        state = {
            "schema_version": 1, "run_id": run_id, "started_utc": gc.iso_utc(),
            "pids": {"ps": 1, "recorder": 2}, "ports": dict(gc.DEFAULT_PORTS),
            "run_dir": str(run_dir),
            "logs": {"ps": str(run_dir / "ps.log"), "recorder": str(run_dir / "recorder.log")},
            "saved_dir": str(SYNTH_PS_SAVED), "second_login_policy": "takeover", "lease_secs": 300,
        }
        gc.write_json(Path(paths["run"]) / "current.json", state)
        return rt, creds, state, run_dir

    def test_collector_tick_monitors_captures_logs_and_writes_checkpoint(self):
        root = _tmp_root()
        try:
            rt, creds, state, run_dir = self._fixture(root)
            cap = Path(rt["paths"]["data"]) / "logs" / "mitm-1.log"
            cap.write_text("mitm #1\n" + "\n".join(json.dumps(e) for e in [
                {"t_ms": 10, "dir": "c2s", "kind": "app", "cmd": 10001, "body": "0a01"},
                {"t_ms": 20, "dir": "s2c", "kind": "app", "cmd": 10002, "body": "0a00"},
            ]) + "\n", encoding="utf-8")
            session = {
                "session_id": "S1", "active": True, "run_id": state["run_id"], "run_dir": str(run_dir),
                "started_utc": gc.iso_utc(), "snapshot_interval_seconds": 60, "heartbeat_seconds": 1,
            }
            gc.write_json(rc._session_path(root), session)
            fake_doc = {
                "label": "chk-S1-01", "captured_utc": gc.iso_utc(),
                "accounts": {"primary": {"account": {"state_rev": 7}}},
                "blueprint_audit": {"admin_audit_log": {"max_id": 2, "total_rows": 2},
                                    "local_audit": {"present": True, "lines": 1}},
            }
            calls = []
            st, made = rc._collector_tick(root, session, None, snapshot_fn=lambda lbl: calls.append(lbl) or fake_doc,
                                          rt=rt, sec=FAKE_SECRETS, creds=creds)
            self.assertEqual(made, "chk-S1-01")
            self.assertEqual(calls, ["chk-S1-01"])
            self.assertEqual(st["captures_seen"], 1)
            self.assertEqual(st["captures"][0]["app_events"], 2)
            self.assertTrue(st["logs"]["ps"]["db_mode_marker"])
            self.assertEqual(len(st["checkpoints"]), 1)
            self.assertEqual(st["checkpoints"][0]["state_rev"], {"primary": 7})
            self.assertTrue((rc._collector_path(root)).is_file())
            self.assertTrue((Path(rt["paths"]["snapshots"]) / "chk-S1-01.json").is_file())
            # second tick within interval: no new checkpoint
            st2, made2 = rc._collector_tick(root, session, st, snapshot_fn=lambda lbl: calls.append(lbl) or fake_doc,
                                            rt=rt, sec=FAKE_SECRETS, creds=creds)
            self.assertIsNone(made2)
            self.assertEqual(len(st2["checkpoints"]), 1)
        finally:
            _cleanup(root)

    def test_record_status_and_missing_session(self):
        root = _tmp_root()
        try:
            self._fixture(root)
            self.assertEqual(rc.cmd_record_status(mock.Mock(root=str(root))), 0)
            session = {"session_id": "S1", "active": True, "run_id": "r1", "bundle": "b1",
                       "before_label": "b", "started_label": "s", "after_label": None,
                       "collector_pid": None}
            gc.write_json(rc._session_path(root), session)
            gc.write_json(rc._collector_path(root), {"session_id": "S1", "ticks": 3, "heartbeat_utc": gc.iso_utc(),
                                                     "captures_seen": 1, "checkpoints": [{"label": "chk-S1-01"}]})
            buf = io.StringIO()
            with mock.patch.object(rc, "_pid_is_our_python", return_value=False), contextlib.redirect_stdout(buf):
                self.assertEqual(rc.cmd_record_status(mock.Mock(root=str(root))), 0)
            out = buf.getvalue()
            self.assertIn("S1", out)
            self.assertIn("chk-S1-01", out)
            self.assertNotIn(ACCOUNT_PW, out)
        finally:
            _cleanup(root)

    def test_record_start_requires_saved_dir_and_stop_refuses_without_session(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._fixture(root)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)):
                self.assertEqual(rc.cmd_record_start(mock.Mock(root=str(root), saved_dir=None)), 2)
                self.assertEqual(rc.cmd_record_stop(mock.Mock(root=str(root))), 1)
        finally:
            _cleanup(root)

    def test_record_stop_finalizes_session_snapshot_and_analyze(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._fixture(root)
            session = {
                "schema_version": 1, "session_id": "S1", "active": True, "run_id": "r1",
                "run_dir": str(_run_dir), "before_label": "before-x", "started_label": "started-x",
                "after_label": None, "bundle": "b1", "collector_pid": None, "heartbeat_seconds": 1,
            }
            gc.write_json(rc._session_path(root), session)
            fake_doc = {"label": "99-after-S1", "captured_utc": gc.iso_utc(),
                        "accounts": {"primary": {"account": {"state_rev": 9}}}}
            args = mock.Mock(root=str(root), after=None, bundle=None, evidence_dir=str(root / "evidence"),
                             force=False, no_analyze=False, segment_gap_seconds=300)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "build_snapshot_doc", return_value=fake_doc), \
                    mock.patch.object(rc, "cmd_stop", return_value=0) as stop_mock, \
                    mock.patch.object(rc, "cmd_analyze", return_value=0) as analyze_mock:
                code = rc.cmd_record_stop(args)
            self.assertEqual(code, 0)
            stop_mock.assert_called_once()
            an = analyze_mock.call_args[0][0]
            self.assertTrue(an.allow_no_captures)
            self.assertEqual(an.bundle, "b1")
            self.assertEqual(an.after, "99-after-S1")
            self.assertTrue((Path(rt["paths"]["snapshots"]) / "99-after-S1.json").is_file())
            saved = json.loads(rc._session_path(root).read_text(encoding="utf-8"))
            self.assertFalse(saved["active"])
            self.assertTrue(saved["stopped_utc"])
            self.assertEqual(saved["after_label"], "99-after-S1")
            self.assertEqual(saved["analyze_rc"], 0)
            self.assertIn("sessions", saved["bundle_path"])
        finally:
            _cleanup(root)


class CredentialHelperTests(unittest.TestCase):
    def _fixture(self, root: Path):
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        rt = {"paths": paths, "database": gc.G4_DATABASE, "ports": dict(gc.DEFAULT_PORTS)}
        gc.write_json(paths["runtime_json"], rt)
        creds = {"accounts": [{
            "label": "primary", "username": FIXTURE_USERNAME,
            "account_id": FIXTURE_ACCOUNT_ID, "password": ACCOUNT_PW,
        }]}
        gc.write_json(paths["credentials"], creds)
        return rt, creds

    def test_credentials_never_prints_password_and_copies_without_echo(self):
        root = _tmp_root()
        try:
            rt, creds = self._fixture(root)
            buf = io.StringIO()
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_copy_to_clipboard", return_value=True) as clip, \
                    contextlib.redirect_stdout(buf):
                code = rc.cmd_credentials(mock.Mock(root=str(root), label="primary", blueprint_owner=False,
                                                    copy_password=True))
            self.assertEqual(code, 0)
            clip.assert_called_once_with(ACCOUNT_PW)
            self.assertNotIn(ACCOUNT_PW, buf.getvalue())
            self.assertIn("copied to clipboard", buf.getvalue())
            buf2 = io.StringIO()
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    contextlib.redirect_stdout(buf2):
                self.assertEqual(rc.cmd_credentials(mock.Mock(root=str(root), label="primary",
                                                              blueprint_owner=False, copy_password=False)), 0)
            self.assertNotIn(ACCOUNT_PW, buf2.getvalue())
            self.assertIn(FIXTURE_USERNAME, buf2.getvalue())
        finally:
            _cleanup(root)

    def test_blueprint_owner_bootstrap_credential_copy(self):
        root = _tmp_root()
        try:
            rt, creds = self._fixture(root)
            boot = Path(rt["paths"]["data"]) / "blueprint" / "bootstrap-owner-password.txt"
            boot.parent.mkdir(parents=True, exist_ok=True)
            boot.write_text("Blueprint-Owner-Secret-99\n", encoding="utf-8")
            buf = io.StringIO()
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_copy_to_clipboard", return_value=True) as clip, \
                    contextlib.redirect_stdout(buf):
                code = rc.cmd_credentials(mock.Mock(root=str(root), label="primary", blueprint_owner=True,
                                                    copy_password=True))
            self.assertEqual(code, 0)
            clip.assert_called_once_with("Blueprint-Owner-Secret-99")
            self.assertNotIn("Blueprint-Owner-Secret-99", buf.getvalue())
            boot.unlink()
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(rc.cmd_credentials(mock.Mock(root=str(root), label="primary",
                                                              blueprint_owner=True, copy_password=True)), 1)
        finally:
            _cleanup(root)


class AnalyzeEnhancedTests(unittest.TestCase):
    def _fixture(self, root: Path):
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        run_id = "20261228T000000Z"
        run_dir = Path(paths["logs"]) / f"run-{run_id}"
        run_dir.mkdir(parents=True, exist_ok=True)
        (run_dir / "ps.log").write_text("G2 database account mode active\nwallet ok\n", encoding="utf-8")
        (run_dir / "recorder.log").write_text("gateway listening on 127.0.0.1:40000\n", encoding="utf-8")
        (Path(paths["data"]) / "logs").mkdir(parents=True, exist_ok=True)
        rt = {
            "schema_version": 1, "root": paths["root"], "paths": paths, "ports": dict(gc.DEFAULT_PORTS),
            "database": gc.G4_DATABASE, "repo_commit": "deadbeef" * 5,
            "repo_branch": "feature/phase-iii-persistence", "binaries": {"source_bin_dir": "target/debug"},
            "stage": {"manifest_ver": "1.0.1.16"}, "evidence_dir": str(root / "evidence"),
            "accounts": [{"label": "primary", "username": FIXTURE_USERNAME}],
            "secrets_file": str(root / "secrets" / "dev-secrets.json"),
        }
        gc.write_json(paths["runtime_json"], rt)
        creds = {"accounts": [{
            "label": "primary", "username": FIXTURE_USERNAME,
            "account_id": FIXTURE_ACCOUNT_ID,
            "role_id": 1001, "status": "active", "password": ACCOUNT_PW,
        }]}
        gc.write_json(paths["credentials"], creds)
        state = {
            "schema_version": 1, "run_id": run_id, "started_utc": gc.iso_utc(), "started_epoch": time.time() - 1,
            "pids": {"ps": 1, "recorder": 2}, "ports": dict(gc.DEFAULT_PORTS), "run_dir": str(run_dir),
            "logs": {"ps": str(run_dir / "ps.log"), "recorder": str(run_dir / "recorder.log")},
            "saved_dir": str(SYNTH_PS_SAVED), "second_login_policy": "takeover", "lease_secs": 300,
        }
        gc.write_json(Path(paths["run"]) / "current.json", state)
        return rt, creds, state, run_dir

    def _snapshots(self, rt: dict):
        before = {
            "schema_version": 1, "kind": "g4-realclient-db-snapshot", "label": "before", "database": gc.G4_DATABASE,
            "captured_utc": "2026-12-28T00:00:00Z",
            "accounts": {"primary": {
                "label": "primary", "username": FIXTURE_USERNAME,
                "account_id": FIXTURE_ACCOUNT_ID,
                "account": {"state_rev": 3, "status": "active"},
                "documents": [{"domain": "progress", "doc_rev": 1, "md5": "aa", "doc": {"map": 1}}],
                "table_counts": {"bag_items": 0, "quest_states": 0, "account_operations": 0},
                "operations": [], "quests": {"states": [], "accepted": [], "completions": []},
                "achievements": [], "bag_items": [], "wallets": [{"money_type": 1, "amount": 100}],
                "wallet_legacy": {"amount": 100}, "mail": [], "welcome_deliveries": [], "admin_mail": [],
                "revisions": {"state_rev": 3, "document_revs": {"progress": 1},
                              "account_revisions_table": {"present": False}},
            }},
            "blueprint_audit": {
                "admin_audit_log": {"total_rows": 1, "max_id": 1, "entries": [
                    {"id": 1, "ts_utc": "2026-12-28T00:00:00Z", "actor": "operator:g4-realclient",
                     "action": "account.policy_set", "target": "policy", "result": "ok", "detail": {}}]},
                "admin_state": {"welcome": {"enabled": True, "active_revision": 1}},
                "local_audit": {"present": True, "lines": 0, "entries": []},
            },
        }
        after = json.loads(json.dumps(before))
        after["label"] = "after"
        after["captured_utc"] = "2026-12-28T00:10:00Z"
        a = after["accounts"]["primary"]
        a["account"]["state_rev"] = 8
        a["documents"] = [{"domain": "progress", "doc_rev": 2, "md5": "bb", "doc": {"map": 2}}]
        a["table_counts"] = {"bag_items": 1, "quest_states": 1, "account_operations": 1}
        a["operations"] = [{"operation_id": "op-1", "operation_kind": "task.accept", "result_revision": 8,
                            "request_hash": "h1", "details": {"task_id": 101}}]
        a["quests"] = {
            "states": [{"scope": "main", "task_key": "main", "task_id": 101, "step_idx": 1,
                        "progress": [1], "finished": [], "slot": 0, "task_type": 0, "subquest": False}],
            "accepted": [{"task_id": 101, "position": 0}],
            "completions": [{"task_id": 101, "completed": True, "completed_pos": 0,
                             "finish_claimed": False, "finish_claimed_pos": None}],
        }
        a["achievements"] = [{"achievement_id": 7, "progress": 1, "completed": True, "claimed": False}]
        a["bag_items"] = [{"item_id": 1001, "count": 2}]
        a["wallets"] = [{"money_type": 1, "amount": 50}]
        a["wallet_legacy"] = {"amount": 50}
        a["mail"] = [{"mail_id": 1, "delivered": True, "read": False, "claimed": False, "deleted": False}]
        a["welcome_deliveries"] = [{"mail_id": 900000001, "mode": "automatic", "template_revision": 1,
                                    "sender": "Tinsley Team", "subject": "Welcome", "delivered": True}]
        a["revisions"] = {"state_rev": 8, "document_revs": {"progress": 2},
                          "account_revisions_table": {"present": False}}
        after["blueprint_audit"] = {
            "admin_audit_log": {"total_rows": 2, "max_id": 2, "entries": before["blueprint_audit"]["admin_audit_log"]["entries"] + [
                {"id": 2, "ts_utc": "2026-12-28T00:05:00Z", "actor": "owner", "action": "mail.send",
                 "target": "primary", "result": "ok", "detail": {"subject": "G4 test mail"}}]},
            "admin_state": {"welcome": {"enabled": True, "active_revision": 1}},
            "local_audit": {"present": True, "lines": 1, "entries": [{"action": "mail.send"}]},
        }
        snapdir = Path(rt["paths"]["snapshots"])
        gc.write_json(snapdir / "before.json", before)
        gc.write_json(snapdir / "after.json", after)

    def _args(self, root: Path, **kw):
        ns = mock.Mock()
        defaults = dict(root=str(root), bundle="session-x", before="before", after="after", run=None,
                        runs=None, all_runs=False, evidence_dir=str(root / "evidence"), force=True,
                        segment_gap_seconds=300, allow_no_captures=False)
        defaults.update(kw)
        for k, v in defaults.items():
            setattr(ns, k, v)
        return ns

    def test_analyze_builds_reconstruction_blueprint_audit_and_db_deltas_without_secrets(self):
        root = _tmp_root()
        try:
            rt, creds, state, run_dir = self._fixture(root)
            self._snapshots(rt)
            cap_dir = Path(rt["paths"]["data"]) / "logs"
            cap1 = cap_dir / "mitm-1.log"
            cap1.write_text("mitm #1 from 127.0.0.1:50000 -> 127.0.0.1:41000\n" + "\n".join(json.dumps(e) for e in [
                {"t_ms": 100, "dir": "c2s", "kind": "app", "cmd": 10001, "body": "0a01"},
                {"t_ms": 110, "dir": "s2c", "kind": "app", "cmd": 10002, "body": "0a00"},
                {"t_ms": 200, "dir": "c2s", "kind": "app", "cmd": 10311, "body": "0a01"},
                {"t_ms": 210, "dir": "s2c", "kind": "app", "cmd": 10312, "body": "0a00"},
                {"t_ms": 220, "dir": "s2c", "kind": "app", "cmd": 10302, "body": "0a01"},
                {"t_ms": 230, "dir": "s2c", "kind": "app", "cmd": 10212, "body": "0a01"},
                {"t_ms": 240, "dir": "s2c", "kind": "app", "cmd": 10404, "body": "0a01"},
            ]) + "\n", encoding="utf-8")
            cap2 = cap_dir / "mitm-2.log"
            cap2.write_text("mitm #2 from 127.0.0.1:50001 -> 127.0.0.1:41000\n" + "\n".join(json.dumps(e) for e in [
                {"t_ms": 500, "dir": "c2s", "kind": "app", "cmd": 10001, "body": "0a01"},
                {"t_ms": 510, "dir": "s2c", "kind": "app", "cmd": 10002, "body": "0a00"},
                {"t_ms": 600, "dir": "c2s", "kind": "app", "cmd": 10213, "body": "0a01"},
                {"t_ms": 610, "dir": "s2c", "kind": "app", "cmd": 10214, "body": "0a01"},
                {"t_ms": 620, "dir": "s2c", "kind": "app", "cmd": 10212, "body": "0a01"},
            ]) + "\n", encoding="utf-8")
            # collector/session context files in run dir
            gc.write_json(run_dir / "session.json", {"session_id": "S1", "active": False, "run_id": state["run_id"]})
            gc.write_json(run_dir / "collector.json", {"session_id": "S1", "checkpoints": [
                {"label": "chk-S1-01", "captured_utc": "2026-12-28T00:05:00Z", "state_rev": {"primary": 8}}]})

            def fake_tool(argv, env_extra=None, timeout=300):
                if argv and str(argv[0]).endswith("analyze_capture.py"):
                    out_dir = Path(env_extra["TINSLEY_CAPTURES_DIR"])
                    for cap in argv[1:]:
                        cap = Path(cap)
                        raws = [json.loads(l) for l in cap.read_text(encoding="utf-8").splitlines() if l.strip().startswith("{")]
                        tl = []
                        for ev in raws:
                            cmd = ev["cmd"]
                            if cmd == 10001:
                                body = {"username": FIXTURE_USERNAME, "password": ACCOUNT_PW}
                            elif cmd == 10002:
                                body = {"result": 0}
                            elif cmd == 10311:
                                body = {"task_id": 101}
                            elif cmd == 10312:
                                body = {"result": 0}
                            elif cmd == 10302:
                                body = {"task_id": 101, "step": 1}
                            elif cmd == 10212:
                                body = {"item_id": 1001, "num": 3 if cap.stem.endswith("-1") else -1}
                            elif cmd == 10404:
                                body = {"money_type": 1, "value": -50}
                            elif cmd == 10213:
                                body = {"item_id": 1001}
                            elif cmd == 10214:
                                body = {"result": 5}
                            else:
                                body = {"_hex": ev.get("body", "")}
                            tl.append({"t_ms": ev.get("t_ms", 0), "dir": ev.get("dir"), "kind": "app",
                                       "cmd": cmd, "name": f"cmd{cmd}", "body": body})
                        (out_dir / f"{cap.stem}.timeline.json").write_text(json.dumps(tl), encoding="utf-8")
                    return 0, "timeline ok", ""
                return 0, "", ""

            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_run_tool", side_effect=fake_tool):
                code = rc.cmd_analyze(self._args(root))
            self.assertEqual(code, 0)
            bundle = root / "evidence" / "sessions" / "session-x"
            doc = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["counts"]["captures"], 2)
            self.assertEqual(doc["counts"]["segments"], 2)
            self.assertEqual([s["phase"] for s in doc["reconstruction"]["segments"]], ["initial", "reconnect"])
            self.assertEqual(doc["secrets_remaining_in_bundle"], [])
            self.assertGreater(doc["redactions_applied"], 0)
            self.assertTrue(doc["server_logs"]["logs/ps.log"]["db_mode_marker"])
            self.assertTrue(doc["collection"]["collector_present"])
            self.assertEqual(doc["blueprint_audit_diff"]["admin_audit_new_count"], 1)
            summary = json.loads((bundle / "reconstruction-summary.json").read_text(encoding="utf-8"))
            phases = [s["phase"] for s in summary["segments"]]
            self.assertEqual(phases, ["initial", "reconnect"])
            s0 = summary["segments"][0]
            self.assertTrue(any(p["cmd"] == 10311 and p["matched"] for p in s0["requests"]))
            self.assertTrue(s0["quest_progression"])
            self.assertEqual(s0["rewards"]["items_granted"][0]["count"], 3)
            self.assertEqual(s0["rewards"]["money_changes"][0]["value"], -50)
            s1 = summary["segments"][1]
            self.assertTrue(any(a["severity"] == "error" for a in s1["anomalies"]))
            diff = json.loads((bundle / "snapshot-diff.json").read_text(encoding="utf-8"))
            acct = diff["accounts"]["primary"]
            self.assertEqual(acct["state_rev"]["delta"], 5)
            self.assertEqual(acct["operations_added"][0]["operation_kind"], "task.accept")
            self.assertEqual(len(acct["quest_changes"]["states"]["added"]), 1)
            self.assertEqual(acct["achievement_changes"][0]["achievement_id"], 7)
            self.assertEqual(acct["bag_changes"][0]["item_id"], 1001)
            self.assertEqual(acct["wallet_changes"]["wallets"][0]["delta"], -50)
            self.assertEqual(len(acct["mail_changes"]["account_mail_added"]), 1)
            self.assertEqual(diff["blueprint_audit"]["admin_audit_new"][0]["action"], "mail.send")
            for name in ("blueprint-audit-before.json", "blueprint-audit-after.json",
                         "blueprint-audit-diff.json", "snapshot-diff.json",
                         "reconstruction-summary.json", "reconstruction-report.md",
                         "context/collector.json", "context/record-session.json"):
                self.assertTrue((bundle / name).is_file(), name)
            report = (bundle / "reconstruction-report.md").read_text(encoding="utf-8")
            for needle in ("Quest progression", "mail.send", "task.accept", "Rewards and resource consumption",
                           "Automated collection checkpoints", "chk-S1-01"):
                self.assertIn(needle, report)
            for f in bundle.rglob("*"):
                if f.is_file():
                    self.assertFalse(gc.scan_file_for_secrets(f, FAKE_SECRETS, [ACCOUNT_PW]),
                                     f"secret survived in {f}")
        finally:
            _cleanup(root)

    def test_analyze_segments_restart_across_runs(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._fixture(root)
            # replace current run state with two run dirs and captures separated in time
            paths = rt["paths"]
            run_a = Path(paths["logs"]) / "run-runA"
            run_b = Path(paths["logs"]) / "run-runB"
            for d in (run_a, run_b):
                d.mkdir(parents=True, exist_ok=True)
                (d / "ps.log").write_text("ps\n", encoding="utf-8")
                (d / "recorder.log").write_text("rec\n", encoding="utf-8")
            cap_dir = Path(paths["data"]) / "logs"
            cap_a = cap_dir / "mitm-a.log"
            cap_b = cap_dir / "mitm-b.log"
            cap_a.write_text(json.dumps({"t_ms": 10, "dir": "c2s", "kind": "app", "cmd": 10001, "body": "0a01"}) + "\n"
                             + json.dumps({"t_ms": 20, "dir": "s2c", "kind": "app", "cmd": 10002, "body": "0a00"}) + "\n",
                             encoding="utf-8")
            cap_b.write_text(json.dumps({"t_ms": 30, "dir": "c2s", "kind": "app", "cmd": 10001, "body": "0a01"}) + "\n"
                             + json.dumps({"t_ms": 40, "dir": "s2c", "kind": "app", "cmd": 10002, "body": "0a00"}) + "\n",
                             encoding="utf-8")
            now = time.time()
            os.utime(run_a / "ps.log", (now - 1000, now - 1000))
            os.utime(run_b / "ps.log", (now - 100, now - 100))
            os.utime(cap_a, (now - 900, now - 900))
            os.utime(cap_b, (now - 50, now - 50))
            gc.write_json(Path(paths["run"]) / "current.json", {
                "schema_version": 1, "run_id": "runB", "pids": {}, "ports": dict(gc.DEFAULT_PORTS),
                "run_dir": str(run_b),
                "logs": {"ps": str(run_b / "ps.log"), "recorder": str(run_b / "recorder.log")},
            })
            args = self._args(root, bundle="multi-run", before=None, after=None, run=None,
                              runs="runA,runB", all_runs=False, evidence_dir=str(root / "evidence"),
                              force=True, allow_no_captures=False)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_run_tool", return_value=(0, "", "")):
                code = rc.cmd_analyze(args)
            self.assertEqual(code, 0)
            bundle = root / "evidence" / "sessions" / "multi-run"
            doc = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["run_ids"], ["runA", "runB"])
            self.assertEqual([s["phase"] for s in doc["reconstruction"]["segments"]], ["initial", "restart"])
            summary = json.loads((bundle / "reconstruction-summary.json").read_text(encoding="utf-8"))
            self.assertEqual([s["run_id"] for s in summary["segments"]], ["runA", "runB"])
            self.assertTrue((bundle / "logs" / "run-runA" / "ps.log").is_file())
            self.assertTrue((bundle / "logs" / "run-runB" / "ps.log").is_file())
        finally:
            _cleanup(root)

    def test_analyze_allow_no_captures_builds_bundle_with_report(self):
        root = _tmp_root()
        try:
            rt, creds, _state, _run_dir = self._fixture(root)
            self._snapshots(rt)
            args = self._args(root, bundle="empty-ok", run=None, runs=None, all_runs=False,
                              before="before", after="after", evidence_dir=str(root / "evidence"),
                              force=True, allow_no_captures=True)
            with mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, creds)), \
                    mock.patch.object(rc, "_run_tool", return_value=(0, "", "")):
                code = rc.cmd_analyze(args)
            self.assertEqual(code, 0)
            bundle = root / "evidence" / "sessions" / "empty-ok"
            doc = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["counts"]["captures"], 0)
            self.assertEqual(doc["counts"]["segments"], 0)
            self.assertEqual(doc["secrets_remaining_in_bundle"], [])
            self.assertTrue((bundle / "reconstruction-report.md").is_file())
            self.assertTrue((bundle / "snapshot-diff.json").is_file())
            report = (bundle / "reconstruction-report.md").read_text(encoding="utf-8")
            self.assertIn("No capture segments were present", report)
        finally:
            _cleanup(root)


class PathHardeningTests(unittest.TestCase):
    """Symlink/junction/alias/overlap/traversal handling for workspace paths."""

    def _link_dir(self, link: Path, target: Path, *, junction: bool = False) -> bool:
        if os.name == "nt" and junction:
            r = subprocess.run(
                ["cmd", "/c", "mklink", "/J", str(link), str(target)],
                capture_output=True, text=True, timeout=30,
            )
            return r.returncode == 0
        try:
            os.symlink(str(target), str(link), target_is_directory=True)
            return True
        except (OSError, NotImplementedError):
            return False

    def test_path_syntax_rejects_relative_traversal_unc_and_nul(self):
        root = _tmp_root()
        try:
            for bad in ("relative/path", ".\\relative", str(root) + "\\..\\escape",
                        "\\\\server\\share\\g4", "//server/share/g4", "\\\\?\\C:\\g4\\x",
                        str(root) + "\x00evil", ""):
                issues = gc.root_path_issues(bad)
                self.assertTrue(issues, f"expected root refusal for {bad!r}")
                self.assertTrue(gc.saved_dir_issues(bad), f"expected saved refusal for {bad!r}")
                self.assertTrue(gc.protected_path_issues(bad), f"expected output refusal for {bad!r}")
            with self.assertRaises(gc.SafetyError):
                gc.canonical_path("relative/escape")
            with self.assertRaises(gc.SafetyError):
                gc.validate_workspace_path(str(root) + "\\..\\escape\\x", root)
            self.assertTrue(any("traversal" in i for i in gc.root_path_issues(str(root) + "\\..\\x")))
            self.assertTrue(any("absolute" in i for i in gc.root_path_issues("relative/root")))
            self.assertTrue(any("UNC" in i for i in gc.root_path_issues("\\\\server\\share\\root")))
        finally:
            _cleanup(root)

    def test_valid_workspace_and_evidence_root_accepted(self):
        root = _tmp_root()
        try:
            self.assertEqual(gc.workspace_path_issues(root / "stage" / "data" / "file.json", root), [])
            self.assertEqual(
                gc.workspace_path_issues(root / "snapshots" / "x.json", root, allowed_roots=[root / "evidence"]),
                [],
            )
            ev = _tmp_root()
            try:
                self.assertEqual(gc.workspace_path_issues(ev / "sessions" / "b", root, allowed_roots=[ev]), [])
            finally:
                _cleanup(ev)
            outside = root.parent / (root.name + "-outside") / "x.json"
            self.assertTrue(gc.workspace_path_issues(outside, root))
            with self.assertRaises(gc.SafetyError):
                gc.validate_workspace_path(outside, root)
        finally:
            _cleanup(root)

    def test_symlink_junction_escape_and_alias_resolution(self):
        base = _tmp_root()
        try:
            root = base / "workspace"
            target = base / "outside"
            root.mkdir()
            target.mkdir()
            linked = root / "escape"
            if not self._link_dir(linked, target, junction=False):
                self.skipTest("cannot create directory symlink on this host")
            # A future file under a symlink must resolve to the real target.
            self.assertTrue(gc.same_path(gc.canonical_path(linked / "new" / "file.json"), target / "new" / "file.json"))
            self.assertTrue(gc.workspace_path_issues(linked / "x.json", root))
            self.assertTrue(any("outside the authorized" in i for i in gc.workspace_path_issues(linked / "x.json", root)))
            # Forward-slash / mixed-case path alias still resolves to the same workspace.
            alias = str(root).replace("\\", "/")
            self.assertTrue(gc.same_path(alias, root))
            self.assertEqual(gc.workspace_path_issues(alias + "/stage/x.json", root), [])
            if os.name == "nt":
                junc = root / "junc-escape"
                if self._link_dir(junc, target, junction=True):
                    self.assertTrue(gc.workspace_path_issues(junc / "x.json", root))
                    self.assertTrue(gc.same_path(junc, target))
        finally:
            _cleanup(base)

    def test_symlink_and_junction_to_repo_or_official_saved_rejected(self):
        base = _tmp_root()
        try:
            official = base / "official-install" / "Saved"
            official.mkdir(parents=True)
            env = {k: v for k, v in os.environ.items()}
            env[gc.OFFICIAL_SAVED_ENV] = str(official)
            with mock.patch.dict(os.environ, env, clear=True):
                link_dir = base / "link-official"
                if self._link_dir(link_dir, official, junction=False):
                    self.assertTrue(any("outside the repository" in i or "official" in i
                                        for i in gc.root_path_issues(link_dir / "child")))
                    self.assertTrue(any("official" in i for i in gc.saved_dir_issues(link_dir / "nested")))
                    self.assertTrue(gc.protected_path_issues(link_dir / "x.json"))
                if os.name == "nt":
                    junc = base / "junc-official"
                    if self._link_dir(junc, official, junction=True):
                        self.assertTrue(gc.root_path_issues(junc / "child"))
                        self.assertTrue(gc.saved_dir_issues(junc / "nested"))
                        self.assertTrue(gc.protected_path_issues(junc / "x.json"))
            repo_link = base / "link-repo"
            workspace = base / "work" / "g4-runtime"
            workspace.mkdir(parents=True)
            if self._link_dir(repo_link, gc.REPO, junction=False):
                issues = gc.root_path_issues(repo_link / "runtime")
                self.assertTrue(any("outside the repository" in i for i in issues), issues)
                self.assertTrue(gc.protected_path_issues(repo_link / "x.json"))
                self.assertTrue(gc.workspace_path_issues(repo_link / "x.json", workspace))
        finally:
            _cleanup(base)

    def test_protected_local_config_roots_overlap(self):
        base = _tmp_root()
        try:
            sensitive = base / "sensitive" / "checkpoints"
            sensitive.mkdir(parents=True)
            cfg = base / "local.json"
            gc.write_json(cfg, {
                "protected_dirs": [str(sensitive)],
                "backups_dir": str(base / "backups"),
                "protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID],
            })
            workspace = base / "work" / "g4-runtime"
            workspace.mkdir(parents=True)
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(cfg)
            env[gc.PS_SAVED_ENV] = str(SYNTH_PS_SAVED)
            env[gc.OFFICIAL_SAVED_ENV] = str(SYNTH_OFFICIAL_SAVED)
            with mock.patch.dict(os.environ, env, clear=True):
                self.assertEqual(gc.root_path_issues(workspace), [])
                self.assertTrue(any("protected" in i for i in gc.root_path_issues(sensitive / "child")))
                self.assertTrue(gc.root_path_issues(base))
                self.assertTrue(gc.root_path_issues(base / "backups" / "child"))
                self.assertTrue(gc.protected_path_issues(sensitive / "x.json"))
                self.assertTrue(gc.saved_dir_issues(sensitive / "Saved"))
                self.assertEqual(gc.workspace_path_issues(workspace / "stage" / "x.json", workspace), [])
                self.assertTrue(gc.workspace_path_issues(sensitive / "x.json", workspace))
                self.assertEqual(
                    gc.protected_account_ids(required=True), [FIXTURE_OWNER_ACCOUNT_ID],
                )
            # Malformed protected root config fails closed.
            bad_cfg = base / "bad-local.json"
            gc.write_json(bad_cfg, {"protected_dirs": ["relative/escape"]})
            bad_env = dict(env)
            bad_env[gc.LOCAL_CONFIG_ENV] = str(bad_cfg)
            with mock.patch.dict(os.environ, bad_env, clear=True):
                issues = gc.root_path_issues(workspace)
                self.assertTrue(any("absolute" in i or "protected_dirs" in i for i in issues), issues)
        finally:
            _cleanup(base)

    def test_default_dev_sensitive_dirs_protected(self):
        base = _tmp_root()
        try:
            dev = base / "dev"
            for name in ("secrets", "backups", "checkpoints", "pgdata", "g4-evidence"):
                (dev / name).mkdir(parents=True)
            with mock.patch.object(gc, "DEV_DIR", dev):
                for name in ("secrets", "backups", "checkpoints", "pgdata"):
                    self.assertTrue(gc.root_path_issues(dev / name / "child"), name)
                    self.assertTrue(gc.protected_path_issues(dev / name / "x.json"), name)
                    self.assertTrue(gc.saved_dir_issues(dev / name / "Saved"), name)
                self.assertTrue(gc.root_path_issues(dev / "g4-evidence" / "child"))
                # A sibling workspace is valid.
                self.assertEqual(gc.root_path_issues(dev / "g4-realclient"), [])
                self.assertEqual(gc.protected_path_issues(dev / "g4-realclient" / "x.json"), [])
        finally:
            _cleanup(base)

    def test_runtime_json_paths_cannot_escape_workspace(self):
        base = _tmp_root()
        try:
            root = base / "runtime"
            paths = gc.runtime_paths(root)
            for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"], paths["snapshots"]):
                Path(d).mkdir(parents=True, exist_ok=True)
            rt = {
                "paths": paths, "ports": dict(gc.DEFAULT_PORTS), "database": gc.G4_DATABASE,
                "protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID],
            }
            gc.write_json(paths["runtime_json"], rt)
            self.assertEqual(gc.load_runtime(root)["database"], gc.G4_DATABASE)
            # Direct path outside root rejected.
            rt["paths"]["snapshots"] = str(gc.REPO / "evidence")
            gc.write_json(paths["runtime_json"], rt)
            with self.assertRaises(gc.SafetyError) as ctx:
                gc.load_runtime(root)
            self.assertIn("escapes", str(ctx.exception))
            # Symlink/junction inside root pointing outside rejected.
            outside = base / "outside"
            outside.mkdir()
            link = root / "linked"
            self.assertTrue(self._link_dir(link, outside, junction=False))
            rt["paths"]["snapshots"] = str(link)
            gc.write_json(paths["runtime_json"], rt)
            with self.assertRaises(gc.SafetyError):
                gc.load_runtime(root)
            # Relative runtime path rejected too.
            rt["paths"]["snapshots"] = "../escape"
            gc.write_json(paths["runtime_json"], rt)
            with self.assertRaises(gc.SafetyError):
                gc.load_runtime(root)
        finally:
            _cleanup(base)


class ServerProtectedEnvTests(unittest.TestCase):
    def _fixture(self, root: Path, protected=(FIXTURE_OWNER_ACCOUNT_ID,)):
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"],
                  paths["secrets"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        (Path(paths["bin"]) / "tinsley-server.exe").write_text("placeholder", encoding="utf-8")
        rt = {
            "schema_version": 1, "root": paths["root"], "paths": paths,
            "ports": dict(gc.DEFAULT_PORTS), "database": gc.G4_DATABASE,
            "evidence_dir": str(root / "evidence"),
        }
        if protected is not None:
            rt["protected_account_ids"] = list(protected)
        gc.write_json(paths["runtime_json"], rt)
        saved = root / "client" / "Saved"
        (saved / "Version").mkdir(parents=True, exist_ok=True)
        (saved / "Version" / "Version.txt").write_text("1.0", encoding="utf-8")
        (saved / "PersistentDownloadDir" / "Paks").mkdir(parents=True, exist_ok=True)
        return rt, saved

    def _start_args(self, root, saved):
        return mock.Mock(root=str(root), saved_dir=str(saved), second_login_policy="takeover",
                         lease_secs=300, skip_preflight=True)

    def test_start_passes_protected_ids_env_to_both_servers(self):
        root = _tmp_root()
        try:
            rt, saved = self._fixture(root)
            proc = mock.Mock(pid=1234)
            proc.poll.return_value = None
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, {"accounts": []})), \
                    mock.patch.object(gc, "port_in_use", return_value=False), \
                    mock.patch.object(rc, "_wait_ports", return_value=True), \
                    mock.patch.object(rc.subprocess, "Popen", return_value=proc) as popen, \
                    contextlib.redirect_stdout(io.StringIO()) as buf:
                code = rc.cmd_start(self._start_args(root, saved))
            self.assertEqual(code, 0)
            self.assertEqual(popen.call_count, 2)
            for idx, call in enumerate(popen.call_args_list):
                child_env = call.kwargs["env"]
                self.assertEqual(
                    child_env[gc.SERVER_PROTECTED_ACCOUNT_IDS_ENV], FIXTURE_OWNER_ACCOUNT_ID,
                )
                if idx == 0:
                    self.assertEqual(child_env["TINSLEY_SAVED_DIR"], str(saved))
            self.assertNotIn(FIXTURE_OWNER_ACCOUNT_ID, buf.getvalue())
        finally:
            _cleanup(root)

    def test_start_fails_closed_without_or_with_invalid_protected_ids(self):
        for protected in (None, ["not-a-uuid"]):
            root = _tmp_root()
            try:
                rt, saved = self._fixture(root, protected=protected)
                env = {k: v for k, v in os.environ.items()}
                env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
                env.pop(gc.PROTECTED_ACCOUNT_IDS_ENV, None)
                with mock.patch.dict(os.environ, env, clear=True), \
                        mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, {"accounts": []})), \
                        mock.patch.object(gc, "port_in_use", return_value=False), \
                        mock.patch.object(rc.subprocess, "Popen") as popen, \
                        contextlib.redirect_stdout(io.StringIO()) as buf:
                    code = rc.cmd_start(self._start_args(root, saved))
                self.assertEqual(code, 2)
                popen.assert_not_called()
                self.assertIn("protected_account_ids", buf.getvalue())
            finally:
                _cleanup(root)

    def test_record_start_fails_closed_without_protected_ids(self):
        root = _tmp_root()
        try:
            rt, saved = self._fixture(root, protected=None)
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            env.pop(gc.PROTECTED_ACCOUNT_IDS_ENV, None)
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(rc, "_load_all", return_value=(rt, FAKE_SECRETS, {"accounts": []})), \
                    mock.patch.object(rc, "build_snapshot_doc") as snap, \
                    mock.patch.object(rc, "cmd_start") as start, \
                    contextlib.redirect_stdout(io.StringIO()) as buf:
                code = rc.cmd_record_start(mock.Mock(root=str(root), saved_dir=str(saved)))
            self.assertEqual(code, 2)
            snap.assert_not_called()
            start.assert_not_called()
            self.assertIn("protected_account_ids", buf.getvalue())
        finally:
            _cleanup(root)

    def test_protected_ids_env_formatter_normalizes_and_validates(self):
        self.assertEqual(
            gc.protected_account_ids_env_value([FIXTURE_OWNER_ACCOUNT_ID.upper()]),
            FIXTURE_OWNER_ACCOUNT_ID,
        )
        # Duplicates within the emitted list are rejected by the store parser,
        # so the launcher must refuse them rather than silently de-duplicating.
        for bad in (
            ["bad"],
            [FIXTURE_OWNER_ACCOUNT_ID.upper(), FIXTURE_OWNER_ACCOUNT_ID],
            [FIXTURE_OWNER_ACCOUNT_ID, FIXTURE_OWNER_ACCOUNT_ID],
            f"{FIXTURE_OWNER_ACCOUNT_ID},",
            "",
        ):
            with self.assertRaises(gc.SafetyError, msg=f"expected refusal for {bad!r}"):
                gc.protected_account_ids_env_value(bad)
        self.assertEqual(gc.SERVER_PROTECTED_ACCOUNT_IDS_ENV, "TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS")


class PrepareProbeEnvTests(unittest.TestCase):
    def _fixture(self, root: Path, evidence: Path, protected=(FIXTURE_OWNER_ACCOUNT_ID,)):
        args = prep.build_parser().parse_args([
            "--prepare", "--root", str(root), "--evidence-dir", str(evidence), "--no-evidence",
        ])
        p = prep.Prep(args)
        p.sec = FAKE_SECRETS
        paths = gc.runtime_paths(root)
        for d in (paths["stage"], paths["data"], paths["bin"], paths["logs"], paths["run"],
                  paths["secrets"], paths["snapshots"]):
            Path(d).mkdir(parents=True, exist_ok=True)
        (Path(paths["bin"]) / "tinsley-server.exe").write_text("placeholder", encoding="utf-8")
        (Path(paths["bin"]) / "tinsley-tools.exe").write_text("placeholder", encoding="utf-8")
        creds = {"accounts": [{
            "label": "primary", "username": FIXTURE_USERNAME,
            "account_id": FIXTURE_ACCOUNT_ID, "role_id": 1001, "status": "active",
            "password": ACCOUNT_PW,
        }]}
        gc.write_json(paths["credentials"], creds)
        evidence.mkdir(parents=True, exist_ok=True)
        rt = {
            "paths": paths, "ports": dict(gc.DEFAULT_PORTS), "database": gc.G4_DATABASE,
            "protected_account_ids": list(protected) if protected is not None else None,
        }
        if protected is None:
            rt.pop("protected_account_ids")
        return p, rt

    def test_probe_passes_server_protected_ids_env(self):
        root = _tmp_root()
        try:
            evidence = root / "evidence"
            p, rt = self._fixture(root, evidence)
            proc = mock.Mock(pid=4321)
            proc.poll.return_value = None
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(prep.subprocess, "Popen", return_value=proc) as popen, \
                    mock.patch.object(prep, "_wait_listen", return_value=False):
                p._probe(rt, FAKE_SECRETS)
            self.assertEqual(popen.call_count, 1)
            child_env = popen.call_args.kwargs["env"]
            self.assertEqual(
                child_env[gc.SERVER_PROTECTED_ACCOUNT_IDS_ENV], FIXTURE_OWNER_ACCOUNT_ID,
            )
            self.assertTrue(evidence.is_dir())
        finally:
            _cleanup(root)

    def test_probe_fails_closed_without_protected_ids(self):
        root = _tmp_root()
        try:
            evidence = root / "evidence"
            p, rt = self._fixture(root, evidence, protected=None)
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(_TEST_NONEXISTENT_CONFIG)
            env.pop(gc.PROTECTED_ACCOUNT_IDS_ENV, None)
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(prep.subprocess, "Popen") as popen:
                p._probe(rt, FAKE_SECRETS)
            popen.assert_not_called()
            chk = next(c for c in p.report["checks"] if c["name"] == "probe_protected_account_ids")
            self.assertFalse(chk["ok"])
            self.assertIn("protected_account_ids", chk["detail"])
        finally:
            _cleanup(root)


class EvidenceBundleOverlapTests(unittest.TestCase):
    def test_bundle_containing_private_saved_is_refused(self):
        base = _tmp_root()
        try:
            evidence = base / "evidence"
            bundle = evidence / "sessions" / "would-delete"
            private_saved = bundle / "Saved"
            private_saved.mkdir(parents=True)
            (private_saved / "marker.txt").write_text("keep\n", encoding="utf-8")
            official_saved = base / "official" / "Saved"
            official_saved.mkdir(parents=True)
            cfg = base / "local.json"
            gc.write_json(cfg, {"protected_account_ids": [FIXTURE_OWNER_ACCOUNT_ID]})
            env = {k: v for k, v in os.environ.items()}
            env[gc.LOCAL_CONFIG_ENV] = str(cfg)
            env[gc.PS_SAVED_ENV] = str(private_saved)
            env[gc.OFFICIAL_SAVED_ENV] = str(official_saved)
            with mock.patch.dict(os.environ, env, clear=True):
                issues = gc.evidence_bundle_path_issues(evidence, "would-delete")
            self.assertTrue(any("Saved" in i for i in issues), issues)
            self.assertTrue((private_saved / "marker.txt").is_file())
        finally:
            _cleanup(base)


if __name__ == "__main__":
    unittest.main(verbosity=2)

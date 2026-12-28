#!/usr/bin/env python3
"""Standalone unit tests for g4_db_mode helpers and sweep DB-mode wiring.

All fixtures are synthetic: no PostgreSQL server, no real secrets file, and no
real binaries are touched. The dev secrets file is never read here.
"""
from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import g4_db_mode as dbmode  # noqa: E402
import run_isolated_quest_sweep as sweep  # noqa: E402
import test_run_isolated_quest_sweep as base_tests  # noqa: E402


def make_secrets():
    return {
        "host": "127.0.0.1",
        "port": 55432,
        "roles": {
            "superuser": {"name": "pg_admin", "password": "SuperSecret-AAA-123"},
            "migrator": {"name": "tinsley_migrator", "password": "MigratorSecret-BBB-456"},
            "server": {"name": "tinsley_server", "password": "ServerSecret-CCC-789"},
            "blueprint": {"name": "tinsley_blueprint", "password": "BlueprintSecret-DDD-012"},
            "backup": {"name": "tinsley_backup", "password": "BackupSecret-EEE-345"},
        },
    }


class FakeProc:
    def __init__(self, returncode=0, stdout="", stderr=""):
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr


class DbModeCoreTests(unittest.TestCase):
    def test_sanitize_text_redacts_env_and_extra_secrets(self):
        env = {
            "TINSLEY_DATABASE_URL": "postgresql://u:Sup3rS3cret@127.0.0.1:55432/db",
            "OTHER": "visible",
        }
        text = "boom postgresql://u:Sup3rS3cret@127.0.0.1:55432/db other-token"
        out = dbmode.sanitize_text(text, env, extra_secrets=("other-token",))
        self.assertNotIn("Sup3rS3cret", out)
        self.assertNotIn("other-token", out)
        self.assertIn("visible", dbmode.sanitize_text("visible", env))

    def test_redact_db_target_never_exposes_password(self):
        t = dbmode.redact_db_target("postgresql://user:pw123456@127.0.0.1:55432/tinsley_g4_sweep?sslmode=disable")
        self.assertEqual(t, {"host": "127.0.0.1", "port": 55432, "database": "tinsley_g4_sweep"})
        self.assertNotIn("pw123456", json.dumps(t))
        with self.assertRaises(dbmode.DbModeError):
            dbmode.redact_db_target("")

    def test_db_urls_from_env_requires_server_and_migrator(self):
        with self.assertRaises(dbmode.DbModeError):
            dbmode.db_urls_from_env({})
        with self.assertRaises(dbmode.DbModeError):
            dbmode.db_urls_from_env({"TINSLEY_DATABASE_URL": "postgresql://u:p@h:1/db"})
        urls = dbmode.db_urls_from_env({
            "TINSLEY_DATABASE_URL": "postgresql://u:p@h:1/db",
            "TINSLEY_MIGRATOR_DATABASE_URL": "postgresql://m:p@h:1/db",
        })
        self.assertEqual(set(urls), {"server_url", "migrator_url"})

    def test_db_mode_summary_has_no_secret_values(self):
        env = {
            "TINSLEY_DATABASE_URL": "postgresql://srv:SrvPass-123@127.0.0.1:55432/tinsley_g4_sweep",
            "TINSLEY_MIGRATOR_DATABASE_URL": "postgresql://mig:MigPass-123@127.0.0.1:55432/tinsley_g4_sweep",
        }
        summary = dbmode.db_mode_summary(env)
        blob = json.dumps(summary)
        self.assertNotIn("SrvPass-123", blob)
        self.assertNotIn("MigPass-123", blob)
        self.assertEqual(summary["storage_mode"], "postgres")
        self.assertEqual(summary["target"]["database"], "tinsley_g4_sweep")
        self.assertFalse(summary["secrets_logged"])

    def test_password_policy_and_generation(self):
        dbmode.validate_password_local("longenough1", "sweep_user")
        with self.assertRaises(dbmode.DbModeError):
            dbmode.validate_password_local("short", "")
        with self.assertRaises(dbmode.DbModeError):
            dbmode.validate_password_local("contains-username-here", "username")
        with self.assertRaises(dbmode.DbModeError):
            dbmode.validate_password_local("has\x00null-value", "")
        for user in ("acct_a", "acct_b"):
            pw = dbmode.generate_disposable_password(user)
            self.assertGreaterEqual(len(pw), dbmode.PASSWORD_MIN_CHARS)
            self.assertNotIn(user, pw.lower())

    def test_build_fixture_envelope_and_state_views(self):
        env = dbmode.build_fixture_envelope(
            {"items": [[1001, 2]], "task": {"finished": [[1001, 1]]}},
            {"completed_tasks": [1001], "wallet": 50},
            wallet=10,
        )
        self.assertEqual(env["schema_version"], 1)
        self.assertEqual(set(env["documents"]), set(dbmode.HELPER_DOC_DEFAULTS))
        self.assertEqual(env["wallet"], 10)
        progress, prog = dbmode.state_view(env)
        self.assertEqual(progress["items"], [[1001, 2]])
        self.assertEqual(prog["completed_tasks"], [1001])
        self.assertTrue(dbmode.envelope_task_finished(env, "1001"))
        self.assertFalse(dbmode.envelope_task_finished(env, "9999"))
        with self.assertRaises(dbmode.DbModeError):
            dbmode.build_fixture_envelope({}, {}, documents={"bogus": 1})
        # Missing progress.task means no unfinished task blocks completion.
        self.assertTrue(dbmode.envelope_task_finished({"progress": {}, "progression": {}}, 5))

    def test_persisted_state_summary_is_compact_and_sorted(self):
        env = dbmode.build_fixture_envelope(
            {"items": [[1002, 1], [1001, 3]], "task": {"task_id": 1001, "task_type": 1, "step_idx": 2}},
            {"completed_tasks": [1003, 1001], "side_tasks": {"b": {}, "a": {}}, "wallet": 7},
            wallet=7,
            roster=["r1"],
        )
        s = dbmode.persisted_state_summary(env, state_rev=4)
        self.assertEqual(s["completed_tasks"], [1001, 1003])
        self.assertEqual(s["side_tasks"], ["a", "b"])
        self.assertEqual(s["bag_items"], [[1001, 3], [1002, 1]])
        self.assertEqual(s["active_task"], {"task_id": 1001, "task_type": 1, "step_idx": 2})
        self.assertEqual(s["state_rev"], 4)


class DbModeSubprocessHelperTests(unittest.TestCase):
    def test_register_disposable_account_password_only_in_env(self):
        captured = {}

        def fake_runner(cmd, **kw):
            captured["cmd"] = cmd
            captured["env"] = kw["env"]
            return FakeProc(0, json.dumps({
                "account_id": "acct-1", "role_id": "role-1", "username_norm": "sweep_a",
                "status": "active", "state_rev": 1, "existing_account": False,
            }))

        password = "DisposablePass-999"
        env = {"TINSLEY_DATABASE_URL": "postgresql://srv:SrvSecret@127.0.0.1:55432/db", "PATH": "x"}
        doc = dbmode.register_disposable_account(
            "C:/fake/tinsley-tools.exe", "sweep_a", password, env=env, runner=fake_runner,
        )
        self.assertEqual(doc["account_id"], "acct-1")
        self.assertNotIn(password, " ".join(captured["cmd"]))
        self.assertEqual(captured["env"]["TINSLEY_ACCOUNT_PASSWORD"], password)
        self.assertEqual(captured["env"]["TINSLEY_DATABASE_URL"], env["TINSLEY_DATABASE_URL"])
        self.assertIn("account", captured["cmd"])
        self.assertIn("register", captured["cmd"])

    def test_register_failure_message_is_sanitised(self):
        password = "DisposablePass-999"
        env = {"TINSLEY_DATABASE_URL": "postgresql://srv:SrvSecret-123@127.0.0.1:55432/db"}

        def fake_runner(cmd, **kw):
            return FakeProc(1, "", f"auth failed for {kw['env']['TINSLEY_DATABASE_URL']} {password}")

        with self.assertRaises(dbmode.DbModeError) as cm:
            dbmode.register_disposable_account(
                "C:/fake/tinsley-tools.exe", "sweep_a", password, env=env, runner=fake_runner,
            )
        msg = str(cm.exception)
        self.assertNotIn(password, msg)
        self.assertNotIn("SrvSecret-123", msg)
        self.assertIn("***", msg)

    def test_policy_helpers(self):
        env = {"TINSLEY_DATABASE_URL": "postgresql://srv:SrvSecret@127.0.0.1:55432/db"}

        def fake_runner(cmd, **kw):
            if "policy-get" in cmd:
                return FakeProc(0, json.dumps({"policy": "operator_only"}))
            return FakeProc(0, json.dumps({"policy": "operator_only", "updated": True}))

        out = dbmode.set_registration_policy("tools.exe", "operator_only", env=env, runner=fake_runner)
        self.assertTrue(out["updated"])
        self.assertEqual(dbmode.registration_policy_get("tools.exe", env=env, runner=fake_runner)["policy"], "operator_only")

    def test_import_fixture_state_imports_and_cleans_temp_file(self):
        seen = {}

        def fake_runner(cmd, **kw):
            seen["cmd"] = cmd
            seen["env"] = kw["env"]
            return FakeProc(0, json.dumps({"ok": True, "revision": 7}))

        with base_tests._tmpdir() as td:
            env = dbmode.build_fixture_envelope({}, {})
            res = dbmode.import_fixture_state(
                "db.exe", "acct-9", env, env={
                    "TINSLEY_DATABASE_URL": "postgresql://srv:p@127.0.0.1:55432/db",
                    "TINSLEY_MIGRATOR_DATABASE_URL": "postgresql://mig:p@127.0.0.1:55432/db",
                },
                tmp_dir=td, runner=fake_runner,
            )
            self.assertEqual(res["revision"], 7)
            self.assertEqual(res["storage"], "postgres-envelope-import")
            self.assertEqual(len(res["source_sha256"]), 64)
            cmd = seen["cmd"]
            self.assertIn("g3-import-state", cmd)
            envelope_path = cmd[cmd.index("--file") + 1]
            self.assertFalse(Path(envelope_path).exists())
            self.assertEqual(list(Path(td).iterdir()), [])

    def test_import_fixture_state_requires_ok_and_int_revision(self):
        env_map = {
            "TINSLEY_DATABASE_URL": "postgresql://srv:p@127.0.0.1:55432/db",
            "TINSLEY_MIGRATOR_DATABASE_URL": "postgresql://mig:p@127.0.0.1:55432/db",
        }
        with base_tests._tmpdir() as td:
            with self.assertRaises(dbmode.DbModeError):
                dbmode.import_fixture_state(
                    "db.exe", "acct-9", {}, env=env_map, tmp_dir=td,
                    runner=lambda cmd, **kw: FakeProc(0, json.dumps({"ok": False, "revision": 1})),
                )
            with self.assertRaises(dbmode.DbModeError):
                dbmode.import_fixture_state(
                    "db.exe", "acct-9", {}, env=env_map, tmp_dir=td,
                    runner=lambda cmd, **kw: FakeProc(0, json.dumps({"ok": True, "revision": "1"})),
                )
            self.assertEqual(list(Path(td).iterdir()), [])

    def test_fetch_account_state_and_wait_loop(self):
        env = {"TINSLEY_DATABASE_URL": "postgresql://srv:p@127.0.0.1:55432/db"}
        seq = iter([False, False, True])
        clock = {"t": 0.0}

        def fake_fetch(tools_exe, account_id, env=None):
            return {"state": {"progress": {}, "progression": {}}, "done": next(seq)}

        def fake_clock():
            clock["t"] += 0.5
            return clock["t"]

        doc, meta = dbmode.wait_for_account_state(
            "tools.exe", "acct-1", predicate=lambda d: d.get("done"),
            env=env, timeout=5.0, interval=0.0, fetch=fake_fetch,
            sleeper=lambda _s: None, clock=fake_clock,
        )
        self.assertTrue(meta["ok"])
        self.assertEqual(meta["reads"], 3)
        self.assertTrue(doc["done"])

    def test_schema_version_check(self):
        env = {"TINSLEY_DATABASE_URL": "postgresql://srv:p@127.0.0.1:55432/db"}
        ok = lambda cmd, **kw: FakeProc(0, json.dumps({
            "match": True, "schema_version": 5, "expected_schema_version": 5,
        }))
        self.assertTrue(dbmode.schema_version_check("db.exe", env=env, runner=ok)["match"])
        bad = lambda cmd, **kw: FakeProc(0, json.dumps({
            "match": False, "schema_version": 4, "expected_schema_version": 5,
        }))
        with self.assertRaises(dbmode.DbModeError):
            dbmode.schema_version_check("db.exe", env=env, runner=bad)


class DbModeProvisioningTests(unittest.TestCase):
    def test_load_db_secrets_and_secret_strings(self):
        data = make_secrets()
        with base_tests._tmpdir() as td:
            p = Path(td) / "secrets.json"
            p.write_text(json.dumps(data), encoding="utf-8")
            loaded = dbmode.load_db_secrets(p)
            self.assertEqual(loaded["port"], 55432)
            strings = dbmode.secret_strings(loaded)
            self.assertIn("ServerSecret-CCC-789", strings)
            self.assertIn("SuperSecret-AAA-123", strings)
            broken = Path(td) / "broken.json"
            broken.write_text(json.dumps({"host": "h", "port": 1, "roles": {}}), encoding="utf-8")
            with self.assertRaises(dbmode.DbModeError):
                dbmode.load_db_secrets(broken)
            with self.assertRaises(dbmode.DbModeError):
                dbmode.load_db_secrets(Path(td) / "missing.json")

    def test_secrets_url_set_rejects_bad_db_name(self):
        data = make_secrets()
        urls = dbmode.secrets_url_set(data, "tinsley_g4_sweep")
        self.assertIn("/tinsley_g4_sweep?", urls["server_url"])
        self.assertIn("/postgres?", urls["superuser_url"])
        with self.assertRaises(dbmode.DbModeError):
            dbmode.secrets_url_set(data, "bad; DROP DATABASE x")

    def test_clean_pg_env_blocks_inherited_db_vars(self):
        with mock.patch.dict("os.environ", {
            "TINSLEY_DATABASE_URL": "leak", "PGPASSWORD": "leak", "PGHOST": "leak",
            "KEEP_ME": "yes",
        }, clear=False):
            env = dbmode.clean_pg_env({"PGPASSWORD": "new"})
        self.assertEqual(env["KEEP_ME"], "yes")
        self.assertEqual(env["PGPASSWORD"], "new")
        self.assertNotIn("TINSLEY_DATABASE_URL", env)
        self.assertNotIn("PGHOST", env)

    def test_psql_query_password_only_in_env_and_error_sanitised(self):
        data = make_secrets()
        with base_tests._tmpdir() as td:
            pg_bin = Path(td) / "pg"
            pg_bin.mkdir()
            (pg_bin / "psql.exe").write_text("", encoding="utf-8")
            seen = {}

            def fake_runner(cmd, **kw):
                seen["cmd"] = cmd
                seen["env"] = kw["env"]
                seen["input"] = kw["input"]
                return FakeProc(0, "1\n")

            out = dbmode.psql_query(pg_bin, data, "postgres", "SELECT 1;", runner=fake_runner)
            self.assertEqual(out.strip(), "1")
            self.assertIn("PGPASSWORD", seen["env"])
            self.assertNotIn("SuperSecret-AAA-123", " ".join(seen["cmd"]))
            self.assertNotIn("SuperSecret-AAA-123", json.dumps(seen["cmd"]))
            self.assertEqual(seen["input"], "SELECT 1;")

            def failing(cmd, **kw):
                return FakeProc(2, "", f"FATAL password={seen['env']['PGPASSWORD']}")

            with self.assertRaises(dbmode.DbModeError) as cm:
                dbmode.psql_query(pg_bin, data, "postgres", "SELECT 1;", runner=failing)
            self.assertNotIn("SuperSecret-AAA-123", str(cm.exception))

    def test_ensure_sweep_database_creates_migrates_and_sets_policy(self):
        data = make_secrets()
        with base_tests._tmpdir() as td:
            pg_bin = Path(td) / "pg"
            pg_bin.mkdir()
            (pg_bin / "psql.exe").write_text("", encoding="utf-8")
            db_exe = Path(td) / "tinsley-db.exe"
            db_exe.write_text("", encoding="utf-8")
            tools_exe = Path(td) / "tinsley-tools.exe"
            tools_exe.write_text("", encoding="utf-8")
            sql_log = []
            migrate_calls = []

            def fake_runner(cmd, **kw):
                if str(cmd[0]).endswith("psql.exe"):
                    sql = kw.get("input") or ""
                    sql_log.append(sql)
                    if "FROM pg_database" in sql:
                        return FakeProc(0, "")  # not present yet
                    return FakeProc(0, "1\n")
                if str(cmd[0]).endswith("tinsley-db.exe"):
                    if cmd[1] == "migrate":
                        migrate_calls.append(1)
                        if len(migrate_calls) == 1:
                            return FakeProc(0, json.dumps({"to_version": 5, "expected_version": 5, "already_current": False}))
                        return FakeProc(0, json.dumps({"to_version": 5, "expected_version": 5, "already_current": True}))
                    if cmd[1] == "health":
                        return FakeProc(0, json.dumps({"ok": True, "schema_version": 5, "expected_schema_version": 5}))
                    if cmd[1] == "schema-version":
                        return FakeProc(0, json.dumps({"match": True, "schema_version": 5, "expected_schema_version": 5}))
                if str(cmd[0]).endswith("tinsley-tools.exe"):
                    if "policy-get" in cmd:
                        return FakeProc(0, json.dumps({"policy": "operator_only"}))
                    return FakeProc(0, json.dumps({"policy": "operator_only"}))
                return FakeProc(1, "", "unexpected command")

            summary = dbmode.ensure_sweep_database(
                data, database="tinsley_g4_sweep", pg_bin=pg_bin, db_exe=db_exe,
                tools_exe=tools_exe, runner=fake_runner,
            )
            self.assertTrue(summary["created_new"])
            self.assertEqual(summary["target"]["database"], "tinsley_g4_sweep")
            self.assertTrue(summary["migrate_repeat_noop"])
            self.assertEqual(summary["policy_get"]["policy"], "operator_only")
            self.assertTrue(any('CREATE DATABASE "tinsley_g4_sweep"' in s for s in sql_log))
            blob = json.dumps(summary)
            for secret in dbmode.secret_strings(data):
                self.assertNotIn(secret, blob)
            # Reserved databases are refused before any command runs.
            with self.assertRaises(dbmode.DbModeError):
                dbmode.ensure_sweep_database(
                    data, database="postgres", pg_bin=pg_bin, db_exe=db_exe,
                    tools_exe=tools_exe, runner=fake_runner,
                )

    def test_verify_db_health(self):
        env = {"TINSLEY_DATABASE_URL": "postgresql://srv:p@127.0.0.1:55432/db"}

        def fake_runner(cmd, **kw):
            if cmd[1] == "health":
                return FakeProc(0, json.dumps({"ok": True, "schema_version": 5, "expected_schema_version": 5}))
            return FakeProc(0, json.dumps({"match": True, "schema_version": 5, "expected_schema_version": 5}))

        out = dbmode.verify_db_health("db.exe", env=env, runner=fake_runner)
        self.assertTrue(out["health"]["ok"])
        self.assertTrue(out["schema_version"]["match"])

        def bad_health(cmd, **kw):
            return FakeProc(0, json.dumps({"ok": False, "schema_version": 4, "expected_schema_version": 5}))

        with self.assertRaises(dbmode.DbModeError):
            dbmode.verify_db_health("db.exe", env=env, runner=bad_health)


class SweepDbWiringTests(unittest.TestCase):
    def test_arg_parser_db_defaults_and_explicit_flags(self):
        args = sweep.build_arg_parser().parse_args(["--full"])
        self.assertFalse(args.db_mode)
        self.assertEqual(args.db_name, "tinsley_g4_sweep")
        self.assertEqual(args.db_second_login_policy, "takeover")
        self.assertEqual(args.db_lease_secs, 300)
        self.assertEqual(args.pg_bin, dbmode.DEFAULT_PG_BIN)
        self.assertEqual(args.secrets_file, dbmode.DEFAULT_SECRETS_FILE)
        self.assertEqual(args.baseline_result, "")
        explicit = sweep.build_arg_parser().parse_args([
            "--full", "--db-mode", "--db-name", "tinsley_g4_sweep",
            "--db-exe", "C:/x/tinsley-db.exe", "--db-tmp-dir", "C:/tmp/dt",
            "--secrets-file", "C:/tmp/secrets.json", "--pg-bin", "C:/pg/bin",
            "--db-second-login-policy", "reject", "--db-lease-secs", "120",
            "--baseline-result", "C:/tmp/baseline.json",
        ])
        self.assertTrue(explicit.db_mode)
        self.assertEqual(explicit.db_name, "tinsley_g4_sweep")
        self.assertEqual(explicit.db_exe, "C:/x/tinsley-db.exe")
        self.assertEqual(explicit.db_tmp_dir, "C:/tmp/dt")
        self.assertEqual(explicit.secrets_file, "C:/tmp/secrets.json")
        self.assertEqual(explicit.pg_bin, "C:/pg/bin")
        self.assertEqual(explicit.db_second_login_policy, "reject")
        self.assertEqual(explicit.db_lease_secs, 120)
        self.assertEqual(explicit.baseline_result, "C:/tmp/baseline.json")
        with self.assertRaises(SystemExit):
            sweep.build_arg_parser().parse_args(["--full", "--db-second-login-policy", "bogus"])
        with self.assertRaises(SystemExit):
            sweep.build_arg_parser().parse_args(["--full", "--db-lease-secs", "not-a-number"])

    def test_db_env_and_args_helpers_never_include_secrets_in_argv(self):
        ctx = {
            "db": {
                "database": "tinsley_g4_sweep", "db_exe": "C:/x/tinsley-db.exe",
                "tmp_dir": "C:/tmp/db-tmp", "second_login_policy": "reject", "lease_secs": 120,
                "target": {"host": "127.0.0.1", "port": 55432, "database": "tinsley_g4_sweep"},
                "secrets_logged": False,
            },
            "db_urls": {
                "server_url": "postgresql://srv:SrvSecret-123@127.0.0.1:55432/tinsley_g4_sweep",
                "migrator_url": "postgresql://mig:MigSecret-456@127.0.0.1:55432/tinsley_g4_sweep",
            },
        }
        extra = sweep.framework_db_extra_args(ctx, Path("C:/work"))
        self.assertEqual(extra[:2], ["--db-mode", "--db-exe"])
        self.assertIn("--record-final-state", extra)
        blob = json.dumps(extra)
        self.assertNotIn("Secret", blob)
        senv = sweep.server_db_env(ctx)
        self.assertEqual(senv["TINSLEY_STORAGE_MODE"], "postgres")
        self.assertEqual(senv["TINSLEY_ENABLE_G2_ACCOUNT_DB"], "1")
        self.assertEqual(senv["TINSLEY_SECOND_LOGIN_POLICY"], "reject")
        self.assertEqual(senv["TINSLEY_LEASE_SECS"], "120")
        self.assertIn("SrvSecret-123", senv["TINSLEY_DATABASE_URL"])
        fenv = sweep.framework_db_env(ctx)
        self.assertIn("SrvSecret-123", fenv["TINSLEY_DATABASE_URL"])
        self.assertIn("MigSecret-456", fenv["TINSLEY_MIGRATOR_DATABASE_URL"])
        prov = json.dumps(sweep.db_provenance(ctx))
        self.assertNotIn("SrvSecret-123", prov)
        self.assertNotIn("MigSecret-456", prov)
        # File mode (no ctx["db"]) returns None/[] everywhere.
        file_ctx = {"db": None}
        self.assertIsNone(sweep.framework_db_extra_args(file_ctx, Path("C:/work")) or None)
        self.assertEqual(sweep.framework_db_extra_args(file_ctx, Path("C:/work")), [])
        self.assertIsNone(sweep.framework_db_env(file_ctx))
        self.assertIsNone(sweep.server_db_env(file_ctx))
        self.assertIsNone(sweep.db_provenance(file_ctx))


class BaselineCompareTests(unittest.TestCase):
    def _docs(self):
        ids = sweep.canonical_task_keys([str(100 + i) for i in range(6)])
        rows = [base_tests.make_rows(ids)["%s" % tid] for tid in ids]
        base = {"generated": "t0", "counts": {"passed": len(ids)}, "results": rows,
                "provenance": {"task_count": len(ids), "task_ids_digest": sweep.tasks_digest(ids),
                               "dataset_set_sha256": "a" * 64}}
        cand = json.loads(json.dumps(base))
        return ids, base, cand

    def test_identical_reports(self):
        ids, base, cand = self._docs()
        cmp = sweep.compare_reports_to_baseline(cand, base, baseline_path="b.json", baseline_sha256="f" * 64)
        self.assertTrue(cmp["summary"]["identical_to_baseline"])
        self.assertEqual(cmp["summary"]["status_mismatch_count"], 0)
        self.assertEqual(cmp["summary"]["field_mismatch_count"], 0)
        self.assertEqual(cmp["summary"]["compared_task_count"], len(ids))
        self.assertTrue(all(t["matches_baseline"] for t in cmp["task_by_task"]))
        md = sweep.render_baseline_compare_markdown(cmp)
        self.assertIn("identical_to_baseline: **True**", md)

    def test_status_and_field_mismatches_are_recorded_verbatim(self):
        ids, base, cand = self._docs()
        cand["results"][0]["status"] = "failed"
        cand["results"][0]["reason"] = "boom"
        cand["results"][0]["errors"] = ["x"]
        cand["results"][1]["verification_category"] = "changed_category"
        cand["results"][1]["letter_waits"] = [{"action_id": "a", "wait_type": 1, "letter_id": 7}]
        cand["counts"] = {"passed": len(ids) - 1, "failed": 1}
        cmp = sweep.compare_reports_to_baseline(cand, base)
        s = cmp["summary"]
        self.assertFalse(s["identical_to_baseline"])
        self.assertEqual(s["status_mismatch_count"], 1)
        self.assertFalse(s["counts_match"])
        mism = cmp["status"]["mismatches"][0]
        self.assertEqual(mism["task_id"], ids[0])
        self.assertEqual(mism["candidate_reason"], "boom")
        self.assertEqual(s["field_mismatch_counts_by_group"]["progression"], 1)
        self.assertEqual(s["field_mismatch_counts_by_group"]["successor"], 1)
        self.assertEqual(s["tasks_with_diffs_count"], 2)
        # Candidate rows must not be mutated by comparison.
        self.assertEqual(cand["results"][0]["status"], "failed")
        md = sweep.render_baseline_compare_markdown(cmp)
        self.assertIn("Status mismatches", md)
        self.assertIn("Field mismatches (first 100)", md)

    def test_missing_and_extra_task_identity(self):
        ids, base, cand = self._docs()
        cand["results"] = cand["results"][:-1]
        cand["results"].append({**base_tests.make_rows(ids)["100"], "task_id": "99999"})
        cmp = sweep.compare_reports_to_baseline(cand, base, partial=True)
        ident = cmp["identity"]
        self.assertEqual(ident["missing_in_candidate"], [ids[-1]])
        self.assertEqual(ident["extra_in_candidate"], ["99999"])
        self.assertFalse(cmp["summary"]["full_task_identity_match"])
        self.assertTrue(cmp["summary"]["partial"])
        self.assertFalse(cmp["summary"]["identical_to_baseline"])
        self.assertEqual(cmp["summary"]["uncompared_baseline_task_count"], 1)

    def test_non_passed_reason_difference_is_status_diff(self):
        ids, base, cand = self._docs()
        for doc in (base, cand):
            doc["results"][0]["status"] = "failed"
            doc["results"][0]["reason"] = "timeout"
        cand["results"][0]["reason"] = "different-timeout"
        cmp = sweep.compare_reports_to_baseline(cand, base)
        self.assertEqual(cmp["summary"]["status_mismatch_count"], 0)
        self.assertEqual(cmp["summary"]["field_mismatch_count"], 1)
        self.assertEqual(cmp["fields"]["mismatches"][0]["field"], "reason")

    def test_baseline_summary_is_compact(self):
        ids, base, cand = self._docs()
        cmp = sweep.compare_reports_to_baseline(cand, base, baseline_path="b.json", baseline_sha256="f" * 64)
        summary = sweep.baseline_compare_summary(cmp)
        self.assertNotIn("task_by_task", summary)
        self.assertEqual(summary["summary"]["identical_to_baseline"], True)
        self.assertEqual(sweep.baseline_compare_summary({}), {})


class FullRunDbModeTests(unittest.TestCase):
    def _ctx(self, base, source, ids, tasks_doc, compat_doc, pin):
        return {
            "source_data": source,
            "tasks_doc": tasks_doc,
            "compat_doc": compat_doc,
            "task_ids": ids,
            "pin": pin,
            "gate_port": 41120,
            "http_port": 8120,
            "warnings": [],
            "lock": None,
            "framework_path": "fw.py",
            "compat_report_path": "compat.json",
            "expected_task_count": 910,
            "db": {
                "mode": "postgres", "database": "tinsley_g4_sweep",
                "target": {"host": "127.0.0.1", "port": 55432, "database": "tinsley_g4_sweep"},
                "db_exe": "db.exe", "tmp_dir": "C:/work/db-tmp",
                "second_login_policy": "takeover", "lease_secs": 300,
                "registration_policy": "operator_only", "secrets_logged": False,
                "setup": {"created_new": True}, "preflight": {"health": {"schema_version": 5}},
                "post_check": None,
            },
            "db_urls": {
                "server_url": "postgresql://srv:SrvSecret-123@127.0.0.1:55432/tinsley_g4_sweep",
                "migrator_url": "postgresql://mig:MigSecret-456@127.0.0.1:55432/tinsley_g4_sweep",
            },
            "db_secrets": {},
            "baseline_doc": base,
            "baseline_meta": {"path": "b.json", "sha256": "f" * 64},
        }

    def test_full_db_run_forwards_env_args_and_writes_db_provenance_compare(self):
        with base_tests._tmpdir() as td:
            base_dir = Path(td)
            source = base_tests.make_source(base_dir / "source")
            staged_docs = base_tests.make_audit_docs("staged")
            for name, doc in staged_docs.items():
                (source / name).write_text(json.dumps(doc), encoding="utf-8")
            work = base_dir / "work"
            work.mkdir()
            tasks_doc, compat_doc, ids = base_tests.make_task_universe(910)
            docs = base_tests.make_shard_docs(ids, 4)
            pin = {
                "commit": "a" * 40, "commit_short": "a" * 7,
                "source_clean": True, "dirty_source_paths": [],
                "server_path": "srv.exe", "server_sha256": "b" * 64,
                "tools_path": "tools.exe", "tools_sha256": "c" * 64,
                "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
                "freshness": {"server_stale": False, "tools_stale": False, "stale": False,
                              "server_newest_source": None, "server_newest_source_mtime_ns": 0,
                              "tools_newest_source": None, "tools_newest_source_mtime_ns": 0},
            }
            base_rows = [base_tests.make_rows(ids)[tid] for tid in ids]
            base_doc = {
                "generated": "t0", "counts": {"passed": 910}, "results": base_rows,
                "provenance": {"task_count": 910, "task_ids_digest": sweep.tasks_digest(ids),
                               "dataset_set_sha256": None},
            }
            ctx = self._ctx(base_doc, source, ids, tasks_doc, compat_doc, pin)
            args = SimpleNamespace(
                shard_count=4, parallel_shards=2, shard_retries=0, task_retries=0,
                framework_timeout=60.0, time_budget=300.0, expected_task_count=910,
                server_exe="srv.exe", tools_exe="tools.exe", framework="fw.py",
                dataset_lock="", keep_stage_data=False, out_json="", out_md="",
                allow_stale_build=False, allow_dirty_source=False,
                db_mode=True, db_name="tinsley_g4_sweep", db_exe="db.exe",
                db_tmp_dir="", secrets_file="s.json",
                pg_bin=dbmode.DEFAULT_PG_BIN, db_second_login_policy="takeover",
                db_lease_secs=300, baseline_result="b.json",
            )
            started = []
            fw_calls = []

            def fake_start(self, server_exe, gate_port, http_port, timeout=20.0, extra_env=None):
                started.append({"name": self.name, "extra_env": extra_env})
                self.proc = mock.Mock(pid=1)
                self.ports = (gate_port, http_port)

            def fake_stop(self):
                self.proc = None
                return 0

            def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                                   *, shard_index=0, shard_count=1, task=None, timeout=1800.0,
                                   replay_wait_ms=None, extra_args=None, env_extra=None):
                fw_calls.append({"shard_index": shard_index, "extra_args": extra_args, "env": env_extra})
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": json.loads(json.dumps(docs[shard_index])),
                    "out_sha256": "a" * 64,
                }

            def fake_verify_context_end(c, prov=None):
                c["db"]["post_check"] = {
                    "checked_at": "t", "health": {"ok": True, "schema_version": 5},
                    "schema_version": {"match": True}, "policy": {"policy": "operator_only"},
                }

            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 mock.patch.object(sweep, "verify_merged_report", return_value={"task_count": 910}), \
                 mock.patch.object(sweep, "verify_context_end", side_effect=fake_verify_context_end), \
                 mock.patch.object(sweep, "ensure_db_ready", return_value=ctx["db"]) as ensure_mock, \
                 mock.patch.object(sweep.IsolatedStage, "start", fake_start), \
                 mock.patch.object(sweep.IsolatedStage, "stop", fake_stop):
                rc = sweep.run_full(args, ctx, work)

            self.assertEqual(rc, 0)
            ensure_mock.assert_called_once()
            self.assertEqual(len(started), 4)
            for s in started:
                self.assertEqual(s["extra_env"]["TINSLEY_STORAGE_MODE"], "postgres")
                self.assertEqual(s["extra_env"]["TINSLEY_ENABLE_G2_ACCOUNT_DB"], "1")
                self.assertIn("SrvSecret-123", s["extra_env"]["TINSLEY_DATABASE_URL"])
                self.assertNotIn("SrvSecret-123", json.dumps([s["name"]]))
            self.assertEqual(len(fw_calls), 4)
            for call in fw_calls:
                self.assertIn("--db-mode", call["extra_args"])
                self.assertIn("--record-final-state", call["extra_args"])
                self.assertNotIn("SrvSecret-123", json.dumps(call["extra_args"]))
                self.assertIn("SrvSecret-123", call["env"]["TINSLEY_DATABASE_URL"])
                self.assertIn("MigSecret-456", call["env"]["TINSLEY_MIGRATOR_DATABASE_URL"])

            report = json.loads((work / "quest-executable-results.json").read_text(encoding="utf-8"))
            self.assertEqual(report["counts"], {"passed": 910})
            self.assertEqual(report["provenance"]["storage_mode"], "postgres")
            dbp = report["provenance"]["db"]
            self.assertEqual(dbp["database"], "tinsley_g4_sweep")
            self.assertEqual(dbp["post_check"]["policy"]["policy"], "operator_only")
            self.assertEqual(dbp["second_login_policy"], "takeover")
            self.assertEqual(report["baseline_compare"]["summary"]["compared_task_count"], 910)
            cmp_json = json.loads((work / "db-baseline-compare.json").read_text(encoding="utf-8"))
            self.assertEqual(cmp_json["summary"]["candidate_task_count"], 910)
            self.assertTrue((work / "db-baseline-compare.md").is_file())
            md = (work / "quest-executable-results.md").read_text(encoding="utf-8")
            self.assertIn("DB-mode sweep vs accepted baseline", md)
            prov = json.loads((work / "provenance.json").read_text(encoding="utf-8"))
            self.assertEqual(prov["db"]["database"], "tinsley_g4_sweep")
            self.assertIn("baseline_compare", prov)
            for name in ("quest-executable-results.json", "provenance.json", "db-baseline-compare.json"):
                text = (work / name).read_text(encoding="utf-8")
                self.assertNotIn("SrvSecret-123", text)
                self.assertNotIn("MigSecret-456", text)
            # Shard attempt metadata records postgres storage mode.
            self.assertTrue(all(a.get("storage_mode") == "postgres"
                                for a in report["provenance"]["shard_attempts"]))


class WaveDbModeTests(unittest.TestCase):
    def test_wave_forwards_db_kwargs_only_when_given(self):
        with base_tests._tmpdir() as td:
            base = Path(td)
            source = base_tests.make_source(base / "source")
            work = base / "work"
            work.mkdir()
            tasks_doc, compat_doc, ids = base_tests.make_task_universe(910)
            plan = sweep.plan_shards(ids, 4)
            docs = base_tests.make_shard_docs(ids, 4)
            seen = []

            def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                                   *, shard_index=0, shard_count=1, task=None, timeout=1800.0,
                                   replay_wait_ms=None, extra_args=None, env_extra=None):
                seen.append({"extra_args": extra_args, "env": env_extra})
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": json.loads(json.dumps(docs[shard_index])),
                    "out_sha256": "a" * 64,
                }

            def fake_start(self, server_exe, gate_port, http_port, timeout=20.0, extra_env=None):
                seen.append({"stage": self.name, "extra_env": extra_env})
                self.proc = mock.Mock(pid=1)
                self.ports = (gate_port, http_port)

            def fake_stop(self):
                self.proc = None
                return 0

            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 mock.patch.object(sweep.IsolatedStage, "start", fake_start), \
                 mock.patch.object(sweep.IsolatedStage, "stop", fake_stop):
                wave = sweep.execute_shard_wave(
                    work_dir=work, source_data=source, indices=[0],
                    round_no=0, shard_count=4, plan=plan, main_prov=None,
                    lock=None, pin={}, task_ids=ids,
                    server_exe=Path("srv.exe"), tools_exe=Path("tools.exe"),
                    framework=Path("fw.py"), timeout=10.0, used_ports=set(), max_workers=1,
                    extra_env={"TINSLEY_STORAGE_MODE": "postgres"},
                    framework_extra_args=["--db-mode", "--db-exe", "db.exe"],
                    framework_env={"TINSLEY_DATABASE_URL": "postgresql://x:y@h:1/db"},
                )
            meta, _doc = wave["results"][0]
            self.assertEqual(meta["storage_mode"], "postgres")
            self.assertEqual(seen[0]["extra_env"], {"TINSLEY_STORAGE_MODE": "postgres"})
            self.assertEqual(seen[1]["extra_args"], ["--db-mode", "--db-exe", "db.exe"])
            self.assertEqual(seen[1]["env"], {"TINSLEY_DATABASE_URL": "postgresql://x:y@h:1/db"})


if __name__ == "__main__":
    unittest.main()

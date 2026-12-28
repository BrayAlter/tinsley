#!/usr/bin/env python3
"""Dry-run/unit tests for tools/db/backup_restore.py.

These tests never contact a PostgreSQL server: they substitute a fake runner
for ``backup_restore._exec`` and use dummy tool filenames in a temp dir.

Run:
    python -m unittest discover -s tools/db -p "test_*.py" -v
    python tools/db/test_backup_restore.py
"""
from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import backup_restore as br  # noqa: E402

SOURCE_DB = "tinsley_dev"
SU_PW = "Sup3r-Secret-Password-AAA"
MIG_PW = "Migr-Secret-Password-BBB"
SRV_PW = "Server-Secret-Password-CCC"
BP_PW = "Blueprint-Secret-Password-DDD"
BAK_PW = "Backup-Secret-Password-EEE"
ALL_PWS = [SU_PW, MIG_PW, SRV_PW, BP_PW, BAK_PW]

TOC_TEXT = (
    ";\n"
    "; Archive created at 2026-12-28\n"
    ";\n"
    "1; 1259 16385 TABLE public example_one postgres\n"
    "2; 1259 16386 TABLE public example_two postgres\n"
    "3; 0 0 ACL public SCHEMA public postgres\n"
)


def make_secrets(base: Path, **over) -> Path:
    data = {
        "roles": {
            "superuser": {"name": "tinsley_su", "password": SU_PW},
            "migrator": {"name": "tinsley_migrator", "password": MIG_PW},
            "server": {"name": "tinsley_server", "password": SRV_PW},
            "blueprint": {"name": "tinsley_blueprint", "password": BP_PW},
            "backup": {"name": "tinsley_backup", "password": BAK_PW},
        },
        "database": SOURCE_DB,
        "host": "127.0.0.1",
        "port": 55432,
        "service_tokens": {"operator": "op-token-should-be-redacted"},
    }
    data.update(over)
    p = base / "secrets.json"
    p.write_text(json.dumps(data), encoding="utf-8")
    return p


def inv_text(tables: dict[str, int], **counts) -> str:
    lines = [f"tbl|{name}|{rows}" for name, rows in sorted(tables.items())]
    for k in ("indexes", "constraints", "sequences", "views", "matviews", "functions"):
        lines.append(f"cnt|{k}|{counts.get(k, 0)}")
    return "\n".join(sorted(lines)) + "\n"


def completed(cmd, rc=0, out="", err=""):
    return subprocess.CompletedProcess(args=cmd, returncode=rc, stdout=out, stderr=err)


class FakePG:
    """Minimal stateful fake for psql / pg_dump / pg_restore."""

    def __init__(self):
        self.calls: list[tuple[list[str], dict]] = []
        self.dbs: set[str] = {"postgres", "template0", "template1", SOURCE_DB}
        self.inventories: dict[str, str] = {
            SOURCE_DB: inv_text(
                {"public.example_one": 3, "public.example_two": 5, "public._sqlx_migrations": 2},
                indexes=2, constraints=3, sequences=1, views=0, functions=1,
            )
        }
        self.ledgers: dict[str, str] = {
            SOURCE_DB: "mig|1|initial|t\nmig|2|add tables|t\n"
        }
        self.scratch_inventory_override: str | None = None
        self.scratch_ledger_override: str | None = None
        self.dump_bytes = b"PGDMP-FAKE-ARCHIVE-BYTES"
        self.dump_rc = 0
        self.dump_err = ""
        self.restore_rc = 0
        self.restore_err = ""
        self.write_partial_on_dump_failure = False
        self.toc_text = TOC_TEXT

    # -- helpers --------------------------------------------------------

    def psql_db(self, cmd: list[str]) -> str:
        return cmd[cmd.index("-d") + 1]

    def mutating_sql(self) -> list[str]:
        out = []
        for cmd, kw in self.calls:
            if Path(cmd[0]).stem.lower() != "psql":
                continue
            sql = (kw.get("input") or "").strip()
            if sql.upper().startswith(("CREATE DATABASE", "DROP DATABASE")):
                out.append(sql)
        return out

    def run(self, cmd, **kw):
        self.calls.append((list(cmd), dict(kw)))
        tool = Path(cmd[0]).stem.lower()
        if tool == "pg_dump":
            if "--version" in cmd:
                return completed(cmd, 0, "pg_dump (PostgreSQL) 17.12\n")
            if "--format=custom" in cmd:
                out_path = Path(cmd[cmd.index("-f") + 1])
                if self.dump_rc != 0:
                    if self.write_partial_on_dump_failure:
                        out_path.write_bytes(b"partial")
                    return completed(cmd, self.dump_rc, "", self.dump_err)
                out_path.write_bytes(self.dump_bytes)
                return completed(cmd, 0, "", "")
            raise AssertionError(f"unexpected pg_dump command: {cmd}")
        if tool == "pg_restore":
            if "--list" in cmd:
                return completed(cmd, 0, self.toc_text)
            if "--exit-on-error" in cmd:
                if self.restore_rc != 0:
                    return completed(cmd, self.restore_rc, "", self.restore_err)
                scratch = cmd[cmd.index("-d") + 1]
                self.inventories.setdefault(scratch, self.inventories[SOURCE_DB])
                if self.scratch_inventory_override is not None:
                    self.inventories[scratch] = self.scratch_inventory_override
                self.ledgers.setdefault(scratch, self.ledgers[SOURCE_DB])
                if self.scratch_ledger_override is not None:
                    self.ledgers[scratch] = self.scratch_ledger_override
                return completed(cmd, 0, "", "")
            raise AssertionError(f"unexpected pg_restore command: {cmd}")
        if tool == "psql":
            sql = (kw.get("input") or "").strip()
            db = self.psql_db(cmd)
            if sql.upper().startswith("CREATE DATABASE"):
                name = sql.split('"')[1]
                self.dbs.add(name)
                return completed(cmd, 0, "", "")
            if sql.upper().startswith("DROP DATABASE"):
                name = sql.split('"')[1]
                self.dbs.discard(name)
                return completed(cmd, 0, "", "")
            if "FROM pg_database" in sql and "datname" in sql:
                name = sql.split("datname = '")[1].split("'")[0]
                return completed(cmd, 0, "1\n" if name in self.dbs else "")
            if "query_to_xml" in sql:
                return completed(cmd, 0, self.inventories.get(db, inv_text({})))
            if "_sqlx_migrations" in sql:
                return completed(cmd, 0, self.ledgers.get(db, ""))
            if sql.upper().startswith("SELECT 1"):
                return completed(cmd, 0, "1\n")
            raise AssertionError(f"unexpected psql sql on {db}: {sql[:120]}")
        raise AssertionError(f"unexpected tool: {cmd}")

    # -- assertion helpers ----------------------------------------------

    def assert_no_secret_anywhere(self, test: unittest.TestCase, *texts: str):
        for t in texts:
            for pw in ALL_PWS:
                test.assertNotIn(pw, t)

    def assert_kwargs_have_no_secret_in_argv(self, test: unittest.TestCase):
        for cmd, _kw in self.calls:
            joined = " ".join(cmd)
            test.assertFalse(any(pw in joined for pw in ALL_PWS), cmd)


class BackupRestoreUnitTests(unittest.TestCase):
    maxDiff = None

    def setUp(self):
        self._td = tempfile.TemporaryDirectory(prefix="brtest_")
        self.base = Path(self._td.name)
        self.secrets_file = make_secrets(self.base)
        self.pg_bin = self.base / "pgbin"
        self.pg_bin.mkdir()
        for tool in ("pg_dump", "pg_restore", "psql"):
            (self.pg_bin / f"{tool}.exe").write_text("", encoding="utf-8")
            (self.pg_bin / tool).write_text("", encoding="utf-8")
        self.backup_dir = self.base / "backups"
        self.fake = FakePG()
        self._patch = mock.patch.object(br, "_exec", self.fake.run)
        self._patch.start()

    def tearDown(self):
        self._patch.stop()
        self._td.cleanup()

    def do_backup(self, **kw):
        params = dict(pg_bin=str(self.pg_bin), label="t")
        params.update(kw)
        return br.backup_database(self.secrets_file, self.backup_dir, **params)

    def do_drill(self, meta, **kw):
        params = dict(
            pg_bin=str(self.pg_bin), scratch_db="tinsley_g2_restore_unit",
            report_dir=str(self.base / "reports"),
        )
        params.update(kw)
        return br.restore_drill(
            self.secrets_file, self.backup_dir / meta["dump"]["file"],
            self.backup_dir / meta["dump"]["file"].replace(".pgdump", ".meta.json"), **params
        )

    # -- secrets / redaction --------------------------------------------

    def test_load_secrets_valid_and_redaction(self):
        s = br.load_secrets(self.secrets_file)
        self.assertEqual(s["database"], SOURCE_DB)
        self.assertEqual(s["port"], 55432)
        vals = br.collect_secrets_strings(s)
        for pw in ALL_PWS:
            self.assertIn(pw, vals)
        self.assertIn("op-token-should-be-redacted", vals)
        self.assertEqual(br.redact(f"oops {SU_PW} and {BAK_PW}", s), "oops *** and ***")

    def test_load_secrets_rejections(self):
        bad_variants = [
            {"roles": {k: v for k, v in json.loads(self.secrets_file.read_text())["roles"].items() if k != "backup"}},
            {"port": "55432"},
            {"port": True},
            {"database": "bad name"},
            {"host": ""},
        ]
        for over in bad_variants:
            with self.subTest(over=list(over)):
                p = self.base / "bad-secrets.json"
                base_data = {
                    "roles": {
                        "superuser": {"name": "su", "password": "x" * 8},
                        "migrator": {"name": "mi", "password": "x" * 8},
                        "server": {"name": "se", "password": "x" * 8},
                        "blueprint": {"name": "bl", "password": "x" * 8},
                        "backup": {"name": "ba", "password": "x" * 8},
                    },
                    "database": SOURCE_DB, "host": "127.0.0.1", "port": 55432,
                }
                base_data.update(over)
                p.write_text(json.dumps(base_data), encoding="utf-8")
                with self.assertRaises(br.BackupError):
                    br.load_secrets(p)
        # missing file
        with self.assertRaises(br.BackupError):
            br.load_secrets(self.base / "nope.json")
        # duplicate JSON key
        p = self.base / "dup-secrets.json"
        p.write_text(self.secrets_file.read_text(encoding="utf-8").replace(
            '"host": "127.0.0.1",', '"host": "127.0.0.1", "host": "127.0.0.1",', 1),
            encoding="utf-8")
        with self.assertRaises(br.BackupError):
            br.load_secrets(p)

    # -- dry runs -------------------------------------------------------

    def test_backup_dry_run_plan_no_secret_no_writes(self):
        plan = self.do_backup(dry_run=True)
        self.assertTrue(plan["dry_run"])
        self.assertFalse(self.backup_dir.exists())
        self.assertEqual(self.fake.calls, [])
        text = json.dumps(plan)
        self.assertIn("--format=custom", text)
        self.assertIn("pg_dump", text)
        for pw in ALL_PWS:
            self.assertNotIn(pw, text)
        self.assertEqual(plan["env_password_var"], "PGPASSWORD")

    def test_restore_drill_dry_run_plan(self):
        meta = self.do_backup()
        self.fake.calls.clear()
        plan = self.do_drill(meta, dry_run=True)
        self.assertTrue(plan["dry_run"])
        self.assertEqual(plan["scratch_db"], "tinsley_g2_restore_unit")
        steps = "\n".join(plan["steps"])
        self.assertIn("CREATE DATABASE \"tinsley_g2_restore_unit\"", steps)
        self.assertIn("DROP DATABASE IF EXISTS \"tinsley_g2_restore_unit\"", steps)
        text = json.dumps(plan)
        for pw in ALL_PWS:
            self.assertNotIn(pw, text)
        # Only a local pg_restore --list (verification) was executed; no DB mutation.
        self.assertEqual(self.fake.mutating_sql(), [])
        self.assertTrue(all("--list" in c for c, _ in self.fake.calls))
        self.assertFalse((self.base / "reports").exists())

    # -- backup ---------------------------------------------------------

    def test_backup_success_writes_dump_toc_meta_and_verifies(self):
        meta = self.do_backup()
        dump_path = self.backup_dir / meta["dump"]["file"]
        self.assertTrue(dump_path.is_file())
        self.assertEqual(meta["dump"]["size_bytes"], dump_path.stat().st_size)
        self.assertEqual(meta["dump"]["sha256"], br.sha256_file(dump_path))
        self.assertEqual(meta["toc"]["object_count"], 3)
        self.assertTrue((self.backup_dir / meta["toc"]["file"]).is_file())
        self.assertEqual(meta["source_db"], SOURCE_DB)
        self.assertEqual(meta["role_used"], "tinsley_backup")
        self.assertEqual(meta["format"], "tinsley-pg-backup-meta")
        self.assertEqual(meta["source_inventory_at_backup"]["tables"]["public.example_one"], 3)
        self.assertEqual(br.validate_meta(meta), [])
        meta_text = (self.backup_dir / meta["dump"]["file"].replace(".pgdump", ".meta.json")).read_text(
            encoding="utf-8")
        for pw in ALL_PWS:
            self.assertNotIn(pw, meta_text)
        # pg_dump ran as the backup role with custom format; password only in env.
        dump_calls = [c for c, _ in self.fake.calls if Path(c[0]).stem.lower() == "pg_dump"
                      and "--format=custom" in c]
        self.assertEqual(len(dump_calls), 1)
        self.assertEqual(dump_calls[0][dump_calls[0].index("-U") + 1], "tinsley_backup")
        self.assertIn("--format=custom", dump_calls[0])
        self.assertIn("--no-password", dump_calls[0])
        for cmd, kw in self.fake.calls:
            if Path(cmd[0]).stem.lower() == "pg_dump" and "--format=custom" in cmd:
                self.assertEqual(kw["env"]["PGPASSWORD"], BAK_PW)
                # NOINHERIT backup role activates pg_read_all_data explicitly.
                self.assertEqual(kw["env"]["PGOPTIONS"], br.BACKUP_ROLE_PGOPTIONS)
            tool = Path(cmd[0]).stem.lower()
            if tool == "psql" and cmd[cmd.index("-U") + 1] == "tinsley_backup":
                self.assertEqual(kw["env"]["PGOPTIONS"], br.BACKUP_ROLE_PGOPTIONS)
            if tool == "psql" and cmd[cmd.index("-U") + 1] == "tinsley_su":
                self.assertNotIn("PGOPTIONS", kw["env"])
        self.fake.assert_kwargs_have_no_secret_in_argv(self)
        # Local verification (no DB).
        verified = br.load_and_verify_backup(dump_path, self.backup_dir / meta["dump"]["file"].replace(".pgdump", ".meta.json"),
                                             pg_bin=str(self.pg_bin))
        self.assertTrue(verified["verified"])
        self.assertEqual(verified["dump_sha256"], meta["dump"]["sha256"])

    def test_backup_refuses_to_overwrite_existing_output(self):
        with mock.patch.object(br, "utc_stamp", return_value="20261228T000000Z"):
            meta = self.do_backup()
            self.assertTrue((self.backup_dir / meta["dump"]["file"]).is_file())
            with self.assertRaises(br.BackupRefusal):
                self.do_backup()
        # Original untouched.
        self.assertEqual(br.sha256_file(self.backup_dir / meta["dump"]["file"]),
                         meta["dump"]["sha256"])

    def test_backup_failure_cleans_partial_and_redacts_password(self):
        self.fake.dump_rc = 1
        self.fake.dump_err = f"connection failed for password {BAK_PW} secret"
        self.fake.write_partial_on_dump_failure = True
        with self.assertRaises(br.BackupError) as ctx:
            self.do_backup()
        msg = str(ctx.exception)
        self.assertNotIn(BAK_PW, msg)
        self.assertIn("***", msg)
        if self.backup_dir.exists():
            self.assertEqual(list(self.backup_dir.iterdir()), [])

    def test_backup_refuses_empty_or_invalid_toc_dump(self):
        self.fake.toc_text = "; only comments\n"
        with self.assertRaises(br.BackupError):
            self.do_backup()
        self.assertEqual(list(self.backup_dir.iterdir()), [])

    def test_backup_refuses_bad_source_db(self):
        with self.assertRaises(br.BackupError):
            self.do_backup(source_db="bad name; drop")
        self.assertFalse(self.backup_dir.exists())

    def test_backup_empty_source_database_succeeds(self):
        self.fake.inventories[SOURCE_DB] = inv_text({})
        self.fake.ledgers[SOURCE_DB] = ""
        meta = self.do_backup()
        self.assertEqual(meta["source_inventory_at_backup"]["tables"], {})
        self.assertIsNone(meta["source_inventory_at_backup"]["migration_ledger"])

    # -- verify ---------------------------------------------------------

    def test_verify_detects_tampering(self):
        meta = self.do_backup()
        dump_path = self.backup_dir / meta["dump"]["file"]
        meta_path = self.backup_dir / meta["dump"]["file"].replace(".pgdump", ".meta.json")
        original = dump_path.read_bytes()

        dump_path.write_bytes(original + b"X")
        with self.assertRaises(br.BackupRefusal) as ctx:
            br.load_and_verify_backup(dump_path, meta_path, pg_bin=str(self.pg_bin))
        self.assertIn("size mismatch", str(ctx.exception))
        br.load_and_verify_backup  # keep reference

        # same size, different bytes -> sha mismatch
        dump_path.write_bytes(b"Z" * len(original))
        with self.assertRaises(br.BackupRefusal) as ctx:
            br.load_and_verify_backup(dump_path, meta_path, pg_bin=str(self.pg_bin))
        self.assertIn("sha256 mismatch", str(ctx.exception))
        dump_path.write_bytes(original)

        # TOC count mismatch
        self.fake.toc_text = TOC_TEXT + "9; 1259 1 TABLE public.extra postgres\n"
        with self.assertRaises(br.BackupRefusal) as ctx:
            br.load_and_verify_backup(dump_path, meta_path, pg_bin=str(self.pg_bin))
        self.assertIn("TOC object count mismatch", str(ctx.exception))
        self.fake.toc_text = TOC_TEXT

        # filename mismatch
        other = self.base / "renamed.pgdump"
        other.write_bytes(original)
        with self.assertRaises(br.BackupRefusal):
            br.load_and_verify_backup(other, meta_path, pg_bin=str(self.pg_bin))

        # missing dump
        with self.assertRaises(br.BackupError):
            br.load_and_verify_backup(self.base / "missing.pgdump", meta_path, pg_bin=str(self.pg_bin))

        # missing meta
        with self.assertRaises(br.BackupError):
            br.load_and_verify_backup(dump_path, self.base / "missing.meta.json", pg_bin=str(self.pg_bin))

    def test_verify_detects_meta_schema_problems(self):
        meta = self.do_backup()
        meta_path = self.backup_dir / meta["dump"]["file"].replace(".pgdump", ".meta.json")
        dump_path = self.backup_dir / meta["dump"]["file"]
        mutations = [
            lambda m: m.__setitem__("format", "other"),
            lambda m: m.__setitem__("meta_version", 2),
            lambda m: m.pop("dump"),
            lambda m: m.__setitem__("extra", 1),
            lambda m: m["dump"].__setitem__("sha256", "abc"),
            lambda m: m["dump"].__setitem__("size_bytes", 0),
            lambda m: m["dump"].__setitem__("file", "../escape.pgdump"),
            lambda m: m["toc"].__setitem__("object_count", 0),
            lambda m: m.__setitem__("created_at_utc", "2000-01-01T00:00:00.000Z"),
            lambda m: m.__setitem__("source_db", "bad name"),
            lambda m: m.__setitem__("source_inventory_at_backup", []),
            lambda m: m.__setitem__("dump_format", "plain"),
        ]
        for i, fn in enumerate(mutations):
            with self.subTest(i=i):
                m = json.loads(json.dumps(meta))
                fn(m)
                meta_path.write_text(json.dumps(m), encoding="utf-8")
                with self.assertRaises(br.BackupRefusal):
                    br.load_and_verify_backup(dump_path, meta_path, pg_bin=str(self.pg_bin))

    # -- scratch policy -------------------------------------------------

    def test_scratch_name_policy(self):
        self.assertEqual(br.validate_scratch_name("tinsley_g2_restore_20261228_010203", SOURCE_DB), [])
        self.assertEqual(br.validate_scratch_name("tinsley_g2_restore_unit", SOURCE_DB), [])
        for bad in (
            "", "tinsley_dev", "postgres", "template0", "template1",
            "tinsley_g2_restore_", "tinsley_g2_restore_BAD", "tinsley_g2_restore_a-b",
            "tinsley_g2_restore_a b", "other_restore_x", "tinsley_g2_restore_a;drop",
            "../tinsley_g2_restore_x", "TINSLEY_G2_RESTORE_X",
        ):
            with self.subTest(bad=bad):
                self.assertTrue(br.validate_scratch_name(bad, SOURCE_DB), bad)
        self.assertTrue(br.validate_scratch_name(SOURCE_DB, SOURCE_DB))
        long_name = "tinsley_g2_restore_" + "a" * 41
        self.assertTrue(br.validate_scratch_name(long_name, SOURCE_DB))

    # -- restore drill --------------------------------------------------

    def test_restore_drill_success_flow_and_evidence(self):
        meta = self.do_backup()
        self.fake.calls.clear()
        report = self.do_drill(meta)
        self.assertEqual(report["status"], "PASS")
        self.assertTrue(report["created_scratch_db"])
        self.assertTrue(report["scratch_dropped"])
        self.assertIs(report["scratch_exists_after"], False)
        v = report["verification"]
        self.assertTrue(v["inventory_matches"])
        self.assertEqual(v["table_count_source"], 3)
        self.assertEqual(v["row_count_total_source"], 10)
        self.assertEqual(v["row_count_total_restored"], 10)
        self.assertEqual(report["verification_diffs"], [])
        self.assertEqual(v["migration_ledger_source"], v["migration_ledger_restored"])
        # Exactly one CREATE and one DROP, in order, and no other mutation.
        muts = self.fake.mutating_sql()
        self.assertEqual(len(muts), 2)
        self.assertTrue(muts[0].startswith('CREATE DATABASE "tinsley_g2_restore_unit"'))
        self.assertIn('OWNER "tinsley_migrator"', muts[0])
        self.assertEqual(muts[1], 'DROP DATABASE IF EXISTS "tinsley_g2_restore_unit";')
        # pg_restore targeted the scratch db as superuser.
        restore_calls = [c for c, _ in self.fake.calls if Path(c[0]).stem.lower() == "pg_restore"
                         and "--exit-on-error" in c]
        self.assertEqual(len(restore_calls), 1)
        self.assertEqual(restore_calls[0][restore_calls[0].index("-d") + 1], "tinsley_g2_restore_unit")
        # Source db only ever read (never a target of CREATE/DROP/pg_restore).
        for cmd, kw in self.fake.calls:
            if Path(cmd[0]).stem.lower() == "pg_restore" and "--exit-on-error" in cmd:
                self.assertNotEqual(cmd[cmd.index("-d") + 1], SOURCE_DB)
        # Report written, no secrets inside.
        rp = Path(report["report_path"])
        self.assertTrue(rp.is_file())
        text = rp.read_text(encoding="utf-8")
        self.assertIn('"status": "PASS"', text)
        for pw in ALL_PWS:
            self.assertNotIn(pw, text)
        self.fake.assert_kwargs_have_no_secret_in_argv(self)
        # Source is still present, scratch gone.
        self.assertIn(SOURCE_DB, self.fake.dbs)
        self.assertNotIn("tinsley_g2_restore_unit", self.fake.dbs)

    def test_restore_drill_refuses_existing_scratch_database(self):
        meta = self.do_backup()
        self.fake.dbs.add("tinsley_g2_restore_unit")
        self.fake.calls.clear()
        with self.assertRaises(br.BackupRefusal) as ctx:
            self.do_drill(meta)
        self.assertIn("already exists", str(ctx.exception))
        self.assertEqual(self.fake.mutating_sql(), [])
        self.assertIn("tinsley_g2_restore_unit", self.fake.dbs)
        self.assertFalse((self.base / "reports").exists())

    def test_restore_drill_refuses_bad_scratch_names_before_db_calls(self):
        meta = self.do_backup()
        self.fake.calls.clear()
        for bad, extra in (
            (SOURCE_DB, {}),
            ("tinsley_dev", {}),
            ("tinsley_g2_restore_", {}),
            ("whatever", {}),
            (None, {}),  # default would be valid; tested below
        ):
            if bad is None:
                continue
            with self.subTest(bad=bad):
                with self.assertRaises(br.BackupRefusal):
                    self.do_drill(meta, scratch_db=bad)
        self.assertEqual(self.fake.mutating_sql(), [])
        # Default name is generated with the required prefix.
        rep = self.do_drill(meta, scratch_db=None, report_dir=str(self.base / "reports2"))
        self.assertRegex(rep["scratch_db"], r"^tinsley_g2_restore_\d{8}_\d{6}$")
        self.assertEqual(rep["status"], "PASS")

    def test_restore_drill_refuses_tampered_dump_before_db_calls(self):
        meta = self.do_backup()
        dump_path = self.backup_dir / meta["dump"]["file"]
        dump_path.write_bytes(dump_path.read_bytes() + b"!")
        self.fake.calls.clear()
        with self.assertRaises(br.BackupRefusal) as ctx:
            self.do_drill(meta)
        self.assertIn("size mismatch", str(ctx.exception))
        self.assertEqual(self.fake.calls, [])  # no pg_restore --list or psql at all
        self.assertEqual(self.fake.mutating_sql(), [])

    def test_restore_drill_verification_mismatch_fails_and_drops_scratch(self):
        meta = self.do_backup()
        self.fake.scratch_inventory_override = inv_text(
            {"public.example_one": 3, "public.example_two": 4, "public._sqlx_migrations": 2},
            indexes=2, constraints=3, sequences=1, views=0, functions=1,
        )
        with self.assertRaises(br.BackupError) as ctx:
            self.do_drill(meta)
        self.assertIn("row count mismatch for public.example_two", str(ctx.exception))
        self.assertIn("scratch_dropped=True", str(ctx.exception))
        self.assertNotIn("tinsley_g2_restore_unit", self.fake.dbs)
        rp = self.base / "reports" / "tinsley_g2_restore_unit_restore_drill.json"
        report = json.loads(rp.read_text(encoding="utf-8"))
        self.assertEqual(report["status"], "FAILED")
        self.assertTrue(report["scratch_dropped"])
        self.assertIn("row count mismatch for public.example_two", "\n".join(report["verification_diffs"]))

    def test_restore_drill_detects_extra_table_and_ledger_mismatch(self):
        meta = self.do_backup()
        self.fake.scratch_inventory_override = inv_text(
            {"public.example_one": 3, "public.example_two": 5, "public._sqlx_migrations": 2,
             "public.sneaky": 0},
            indexes=2, constraints=3, sequences=1, views=0, functions=1,
        )
        with self.assertRaises(br.BackupError) as ctx:
            self.do_drill(meta)
        self.assertIn("unexpected table in restored db: public.sneaky", str(ctx.exception))

        # Ledger mismatch alone fails the drill.
        self.fake.scratch_inventory_override = None
        self.fake.scratch_ledger_override = "mig|1|initial|t\nmig|2|add tables|f\n"
        with self.assertRaises(br.BackupError) as ctx:
            self.do_drill(meta, scratch_db="tinsley_g2_restore_ledger")
        self.assertIn("migration ledger mismatch", str(ctx.exception))
        self.assertNotIn("tinsley_g2_restore_ledger", self.fake.dbs)

    def test_restore_drill_pg_restore_failure_redacts_and_drops(self):
        meta = self.do_backup()
        self.fake.restore_rc = 1
        self.fake.restore_err = f"pg_restore: error: password={SU_PW} connection lost"
        with self.assertRaises(br.BackupError) as ctx:
            self.do_drill(meta)
        msg = str(ctx.exception)
        self.assertNotIn(SU_PW, msg)
        self.assertIn("scratch_dropped=True", msg)
        self.assertIn("pg_restore failed", msg)
        self.assertNotIn("tinsley_g2_restore_unit", self.fake.dbs)
        rp = self.base / "reports" / "tinsley_g2_restore_unit_restore_drill.json"
        text = rp.read_text(encoding="utf-8")
        self.assertNotIn(SU_PW, text)
        self.assertIn('"status": "FAILED"', text)

    def test_restore_drill_keep_on_failure_leaves_scratch(self):
        meta = self.do_backup()
        self.fake.scratch_inventory_override = inv_text(
            {"public.example_one": 1, "public.example_two": 5, "public._sqlx_migrations": 2},
            indexes=2, constraints=3, sequences=1, views=0, functions=1,
        )
        with self.assertRaises(br.BackupError) as ctx:
            self.do_drill(meta, keep_on_failure=True)
        self.assertIn("scratch_dropped=False", str(ctx.exception))
        self.assertIn("tinsley_g2_restore_unit", self.fake.dbs)
        self.assertEqual(len(self.fake.mutating_sql()), 1)  # CREATE only, no DROP
        rp = self.base / "reports" / "tinsley_g2_restore_unit_restore_drill.json"
        report = json.loads(rp.read_text(encoding="utf-8"))
        self.assertFalse(report["scratch_dropped"])
        self.assertIs(report["scratch_exists_after"], True)

    # -- inventory parsing ----------------------------------------------

    def test_parse_inventory_and_compare(self):
        text = (
            "cnt|constraints|4\ncnt|functions|2\ncnt|indexes|5\ncnt|matviews|0\n"
            "cnt|sequences|1\ncnt|views|0\ntbl|public.a|10\ntbl|public.b|0\n"
        )
        inv = br.parse_inventory(text)
        self.assertEqual(inv["tables"], {"public.a": 10, "public.b": 0})
        self.assertEqual(inv["indexes"], 5)
        self.assertEqual(inv["constraints"], 4)
        self.assertEqual(inv["sequences"], 1)
        self.assertEqual(inv["functions"], 2)
        self.assertIsNone(inv["migration_ledger"])
        with self.assertRaises(br.BackupError):
            br.parse_inventory("weird|line")

    def test_parse_ledger(self):
        rows = br.parse_ledger("mig|1|initial schema|t\nmig|2|add|col|f\n")
        self.assertEqual(rows[0], {"version": 1, "description": "initial schema", "success": True})
        self.assertEqual(rows[1], {"version": 2, "description": "add|col", "success": False})
        with self.assertRaises(br.BackupError):
            br.parse_ledger("nope")

    # -- CLI ------------------------------------------------------------

    def test_cli_dry_runs_and_exit_codes(self):
        script = str(HERE / "backup_restore.py")
        r = subprocess.run(
            [sys.executable, script, "backup", "--secrets-file", str(self.secrets_file),
             "--backup-dir", str(self.backup_dir), "--pg-bin", str(self.pg_bin),
             "--dry-run"],
            capture_output=True, text=True,
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        plan = json.loads(r.stdout)
        self.assertTrue(plan["dry_run"])
        for pw in ALL_PWS:
            self.assertNotIn(pw, r.stdout + r.stderr)
        self.assertFalse(self.backup_dir.exists())
        # Real (fake-runner) backup via module API, then CLI verify on a tampered copy.
        meta = self.do_backup()
        dump_path = self.backup_dir / meta["dump"]["file"]
        meta_path = self.backup_dir / meta["dump"]["file"].replace(".pgdump", ".meta.json")
        dump_path.write_bytes(dump_path.read_bytes() + b"x")
        r = subprocess.run(
            [sys.executable, script, "verify", "--backup-file", str(dump_path),
             "--meta", str(meta_path), "--pg-bin", str(self.pg_bin)],
            capture_output=True, text=True,
        )
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("mismatch", r.stderr)
        for pw in ALL_PWS:
            self.assertNotIn(pw, r.stderr)
        # Bad scratch name refused before any DB work.
        r = subprocess.run(
            [sys.executable, script, "restore-drill", "--secrets-file", str(self.secrets_file),
             "--backup-file", str(dump_path), "--meta", str(meta_path),
             "--scratch-db", SOURCE_DB, "--pg-bin", str(self.pg_bin)],
            capture_output=True, text=True,
        )
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)

#!/usr/bin/env python3
"""Unit tests for tools/capture/acceptance_env.py (isolated stage hardening)."""
from __future__ import annotations

import contextlib
import io
import json
import os
import shutil
import stat
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import acceptance_env as env  # noqa: E402

COMMIT = "a" * 40
COMMIT_OTHER = "b" * 40
VER = "1.0.1.16"


def _tmpdir():
    root = os.environ.get("TMPDIR") or os.environ.get("TEMP") or tempfile.gettempdir()
    return tempfile.TemporaryDirectory(dir=root)


def make_manifest(ver=VER, encrypted=("pakchunk1.pak", "pakchunk2.pak"),
                  unencrypted=("pakchunk3.pak",), zip_override=None):
    entries = []
    nid = 0
    for name in encrypted:
        stem = name[:-4]
        entries.append({"filename": name, "size": 100 + nid, "id": nid,
                        "MD5": "0" * 32})
        nid += 1
        entries.append({"filename": stem + ".ucas", "size": 10 + nid, "id": nid,
                        "MD5": "0" * 32})
        nid += 1
    for name in unencrypted:
        entries.append({"filename": name, "size": 200 + nid, "id": nid,
                        "MD5": "0" * 32})
        nid += 1
    zipinfo = zip_override if zip_override is not None else [{
        "zip_name": "z.zip", "path": "private/z.zip", "version": ver,
        "size": 1, "full_md5": "0" * 32,
        "paks": [e["filename"] for e in entries],
    }]
    return {"ReqResult": "OK", "ErrorCode": "", "Ext": "",
            "Data": [{"ver": ver, "fileinfo": entries, "zipinfo": zipinfo}]}


def make_pak_keys(manifest_doc, names=None):
    entry = manifest_doc["Data"][0]
    by_name = {e["filename"]: e for e in entry["fileinfo"]}
    if names is None:
        names = [e["filename"] for e in entry["fileinfo"] if e["filename"].endswith(".pak")]
    out = []
    for idx, name in enumerate(names):
        out.append({
            "filename": name,
            "id": by_name.get(name, {}).get("id", idx),
            "guid": "0" * 32,
            "key": "0x" + (format(idx + 1, "x").zfill(64)),
        })
    return out


def write_json(path, doc):
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).write_text(json.dumps(doc, indent=1), encoding="utf-8")


def make_source_fixture(root: Path, commit=COMMIT, ver=VER,
                        encrypted=("pakchunk1.pak", "pakchunk2.pak")):
    root.mkdir(parents=True, exist_ok=True)
    data = root / "data"
    data.mkdir()
    for name in env.AUTHORED_DATASETS:
        write_json(data / name, {"name": name, "rows": {}})
    manifest = make_manifest(ver=ver, encrypted=encrypted)
    write_json(data / "manifest.json", manifest)
    write_json(data / "pak_keys.json", make_pak_keys(manifest, names=list(encrypted)))
    (data / ".content_generation").write_text(ver, encoding="utf-8")
    write_json(data / "manifest_live_1.0.1.21.json",
               {"Data": [{"ver": "1.0.1.21", "fileinfo": [], "zipinfo": []}]})
    bp = data / "blueprint"
    bp.mkdir()
    write_json(bp / "metadata.json", {"schema": 1})
    write_json(bp / "catalog_enrichment.json", {"schema": 1})
    write_json(bp / "entities.json", {"schema": 1})
    (bp / "brand").mkdir()
    (bp / "brand" / "login-art.webp").write_bytes(b"BRAND")
    # Runtime secrets/state that must never be copied into a fresh stage.
    write_json(bp / "admins.json", {"secret": "do-not-copy"})
    (bp / "bootstrap-owner-password.txt").write_text("secret", encoding="utf-8")
    write_json(bp / "sessions.json", {"schema": 1, "gateway_pid": 1, "sessions": []})
    bins = root / "bin"
    bins.mkdir()
    (bins / "tinsley-server.exe").write_bytes(b"MZ server fixture")
    (bins / "tinsley-blueprint.exe").write_bytes(b"MZ blueprint fixture " + commit.encode())
    (bins / "tinsley-tools.exe").write_bytes(b"MZ tools fixture")
    return data, bins


def force_writable_tree(path: Path):
    if not path.exists():
        return
    for p in [path] + list(path.rglob("*")):
        try:
            if p.is_file() or p.is_dir():
                os.chmod(p, stat.S_IWRITE | stat.S_IREAD | (stat.S_IEXEC if p.is_dir() else 0))
        except OSError:
            pass


class Base(unittest.TestCase):
    def setUp(self):
        self._td = _tmpdir()
        self.base = Path(self._td.name)

    def tearDown(self):
        force_writable_tree(self.base)
        self._td.cleanup()

    def make_stage(self, **kwargs):
        data, bins = make_source_fixture(self.base / "source")
        stage = self.base / "stage"
        prov = env.prepare_stage(data, stage, bins, expect_commit=COMMIT, **kwargs)
        return data, bins, stage, prov

    def run_preflight_cli(self, argv):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = env.preflight_main(argv)
        return rc, out.getvalue()


class PrepareTests(Base):
    def test_prepare_creates_verified_readonly_copies_without_hardlinks(self):
        data, bins = make_source_fixture(self.base / "source")
        stage = self.base / "stage"
        prov = env.prepare_stage(data, stage, bins, expect_commit=COMMIT)
        self.assertEqual(prov["copy_method"], env.COPY_METHOD)
        self.assertFalse(prov["hardlinks_allowed"])
        self.assertEqual(prov["manifest"]["encrypted_paks_expected"], 2)
        self.assertEqual(prov["pak_keys"]["count"], 2)
        for name in ("manifest.json", "pak_keys.json", ".content_generation",
                     "tasks.json", "blueprint/metadata.json"):
            dst = stage / "data" / name
            src = data / name
            self.assertTrue(dst.is_file(), name)
            self.assertEqual(env.sha256_file(dst), env.sha256_file(src))
            self.assertEqual(env.link_count(dst), 1)
            self.assertTrue(env.is_readonly(dst))
            self.assertNotEqual(env.file_identity(dst), env.file_identity(src))
            self.assertEqual(prov["files"][name]["copy_method"], env.COPY_METHOD)
        for name, src in (("tinsley-server.exe", "tinsley-server.exe"),
                          ("tinsley-blueprint.exe", "tinsley-blueprint.exe"),
                          ("tinsley-tools.exe", "tinsley-tools.exe")):
            dst = stage / "bin" / name
            self.assertTrue(dst.is_file())
            self.assertEqual(env.link_count(dst), 1)
            self.assertTrue(env.is_readonly(dst))
            self.assertEqual(prov["binaries"][name]["sha256"], env.sha256_file(bins / src))
        # Secrets and runtime state must not be copied into a fresh stage.
        bp = stage / "data" / "blueprint"
        self.assertFalse((bp / "admins.json").exists())
        self.assertFalse((bp / "bootstrap-owner-password.txt").exists())
        self.assertFalse((bp / "sessions.json").exists())
        self.assertTrue((bp / "brand" / "login-art.webp").is_file())
        self.assertFalse((bp / "assets").exists())

    def test_prepare_refuses_nonempty_stage_and_missing_pak_keys(self):
        data, bins = make_source_fixture(self.base / "source")
        stage = self.base / "stage"
        stage.mkdir()
        (stage / "occupied.txt").write_text("x", encoding="utf-8")
        with self.assertRaises(env.PrepareError):
            env.prepare_stage(data, stage, bins)
        data2, bins2 = make_source_fixture(self.base / "source2")
        (data2 / "pak_keys.json").unlink()
        with self.assertRaises(env.PrepareError) as ctx:
            env.prepare_stage(data2, self.base / "stage2", bins2)
        self.assertIn("pak_keys", str(ctx.exception))

    def test_prepare_refuses_wrong_encrypted_count_source(self):
        data, bins = make_source_fixture(self.base / "source")
        manifest = env.read_json(data / "manifest.json")
        keys = make_pak_keys(manifest, names=["pakchunk1.pak", "pakchunk2.pak"])
        keys[0]["key"] = "0x1234"
        write_json(data / "pak_keys.json", keys)
        with self.assertRaises(env.PrepareError) as ctx:
            env.prepare_stage(data, self.base / "stage", bins)
        self.assertIn("mismatch", str(ctx.exception))


class PreflightHappyPathTests(Base):
    def test_prepared_stage_static_preflight_passes(self):
        data, bins, stage, prov = self.make_stage()
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
        ])
        self.assertEqual(rc, 0, out)
        self.assertIn("PREFLIGHT PASS", out)
        self.assertIn("PASS pak_keys_present_format_count", out)
        self.assertIn("PASS isolated_readonly_no_hardlink", out)
        self.assertIn("PASS binary_sha_commit_identity", out)

    def test_static_preflight_with_source_compare_and_saved_packages(self):
        data, bins, stage, prov = self.make_stage()
        saved = self.base / "Saved"
        (saved / "Version").mkdir(parents=True)
        (saved / "Version" / "Version.txt").write_text(VER, encoding="utf-8")
        paks = saved / "PersistentDownloadDir" / "Paks" / "Paks-1.0.1.16"
        paks.mkdir(parents=True)
        manifest = env.read_json(stage / "data" / "manifest.json")
        for item in manifest["Data"][0]["fileinfo"]:
            (paks / item["filename"]).write_bytes(b"x" * item["size"])
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
            "--source-data", str(data), "--saved-dir", str(saved),
        ])
        self.assertEqual(rc, 0, out)
        self.assertIn("PASS saved_package_manifest_zipinfo", out)

    def test_preflight_expected_encrypted_count_mismatch_fails(self):
        data, bins, stage, prov = self.make_stage()
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
            "--expect-encrypted-paks", "999",
        ])
        self.assertEqual(rc, 1, out)
        self.assertIn("encrypted pak count mismatch", out)
        self.assertIn("expected 999", out)

    def test_prepare_cli_outputs_pass(self):
        data, bins = make_source_fixture(self.base / "source")
        stage = self.base / "stage"
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = env.prepare_main([
                "--source-data", str(data), "--stage-dir", str(stage),
                "--source-bin-dir", str(bins), "--expect-commit", COMMIT,
            ])
        self.assertEqual(rc, 0, out.getvalue())
        self.assertIn("PREPARE PASS", out.getvalue())


class PakKeyFailureTests(Base):
    def test_missing_pak_keys_fails_preflight(self):
        data, bins, stage, prov = self.make_stage()
        pk = stage / "data" / "pak_keys.json"
        env.make_writable(pk)
        pk.unlink()
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
        ])
        self.assertEqual(rc, 1, out)
        self.assertIn("PREFLIGHT FAIL", out)
        self.assertIn("missing pak_keys.json", out)
        self.assertIn("0 encrypted paks", out)

    def test_missing_pak_keys_direct_analysis_fails(self):
        data, bins = make_source_fixture(self.base / "source")
        mres = env.analyze_manifest(data / "manifest.json")
        self.assertTrue(mres["ok"])
        res = env.analyze_pak_keys(data / "manifest.json", data / "pak_keys.json", mres)
        self.assertTrue(res["ok"], res["failures"])
        os.unlink(data / "pak_keys.json")
        res = env.analyze_pak_keys(data / "manifest.json", data / "pak_keys.json", mres)
        self.assertFalse(res["ok"])
        joined = "\n".join(res["failures"])
        self.assertIn("missing pak_keys.json", joined)
        self.assertIn("0 encrypted paks", joined)
        self.assertEqual(res["server_predicted_count"], 0)

    def test_zero_encrypted_paks_fails(self):
        data, bins = make_source_fixture(self.base / "source")
        write_json(data / "pak_keys.json", [])
        mres = env.analyze_manifest(data / "manifest.json")
        res = env.analyze_pak_keys(data / "manifest.json", data / "pak_keys.json", mres)
        self.assertFalse(res["ok"])
        joined = "\n".join(res["failures"])
        self.assertIn("0 entries", joined)
        self.assertIn("manifest has 0 encrypted paks", joined)
        self.assertEqual(res["server_predicted_count"], 0)

    def test_encrypted_pak_count_mismatch_fails(self):
        data, bins = make_source_fixture(self.base / "source")
        manifest = env.read_json(data / "manifest.json")
        write_json(data / "pak_keys.json",
                   make_pak_keys(manifest, names=["pakchunk1.pak"]))
        mres = env.analyze_manifest(data / "manifest.json")
        res = env.analyze_pak_keys(
            data / "manifest.json", data / "pak_keys.json", mres,
            expected_count=2,
        )
        self.assertFalse(res["ok"])
        joined = "\n".join(res["failures"])
        self.assertIn("encrypted pak count mismatch", joined)
        self.assertIn("expected 2", joined)
        self.assertEqual(res["server_predicted_count"], 1)

    def test_invalid_key_reduces_valid_count_and_mismatches(self):
        data, bins = make_source_fixture(self.base / "source")
        manifest = env.read_json(data / "manifest.json")
        keys = make_pak_keys(manifest, names=["pakchunk1.pak", "pakchunk2.pak"])
        keys[0]["key"] = "0x1234"
        write_json(data / "pak_keys.json", keys)
        mres = env.analyze_manifest(data / "manifest.json")
        res = env.analyze_pak_keys(data / "manifest.json", data / "pak_keys.json", mres)
        self.assertFalse(res["ok"])
        joined = "\n".join(res["failures"])
        self.assertIn("64 hex characters", joined)
        self.assertIn("encrypted pak count mismatch", joined)
        self.assertEqual(res["server_predicted_count"], 2)
        self.assertEqual(res["valid_key_count"], 1)

    def test_extra_pak_keys_not_in_manifest_fails(self):
        data, bins = make_source_fixture(self.base / "source")
        manifest = env.read_json(data / "manifest.json")
        keys = make_pak_keys(manifest)
        keys.append({
            "filename": "not-in-manifest.pak", "id": 99, "guid": "0" * 32,
            "key": "0x" + "f" * 64,
        })
        write_json(data / "pak_keys.json", keys)
        mres = env.analyze_manifest(data / "manifest.json")
        res = env.analyze_pak_keys(data / "manifest.json", data / "pak_keys.json", mres)
        self.assertFalse(res["ok"])
        self.assertIn("not manifest .pak", "\n".join(res["failures"]))

    def test_invalid_key_format_fails(self):
        data, bins = make_source_fixture(self.base / "source")
        manifest = env.read_json(data / "manifest.json")
        keys = make_pak_keys(manifest, names=["pakchunk1.pak", "pakchunk2.pak"])
        keys[0]["key"] = "0x1234"
        write_json(data / "pak_keys.json", keys)
        mres = env.analyze_manifest(data / "manifest.json")
        res = env.analyze_pak_keys(data / "manifest.json", data / "pak_keys.json", mres)
        self.assertFalse(res["ok"])
        self.assertIn("64 hex characters", "\n".join(res["failures"]))

    def test_pak_key_log_zero_and_missing_detection(self):
        zero = "INFO gateway: pak keys: 0 encrypted paks in manifest\n"
        res = env.analyze_pak_key_log(zero)
        self.assertFalse(res["ok"])
        self.assertEqual(res["last_count"], 0)
        self.assertIn("PakKey step will time out", res["failures"][0])
        missing = "INFO gateway: gateway listening on 127.0.0.1:41000\n"
        self.assertFalse(env.analyze_pak_key_log(missing)["ok"])
        ok = "INFO gateway: pak keys: 2 encrypted paks in manifest\n"
        self.assertTrue(env.analyze_pak_key_log(ok, expected_count=2)["ok"])
        mismatch = env.analyze_pak_key_log(ok, expected_count=3)
        self.assertFalse(mismatch["ok"])
        self.assertIn("expect 3", mismatch["failures"][0])
        warn = zero + "WARN gateway: pak keys: cannot read manifest.json: missing\n"
        self.assertIn("cannot read manifest.json", "\n".join(env.analyze_pak_key_log(warn)["failures"]))

    def test_recording_preflight_pak_key_health_detection(self):
        import recording_preflight as rp
        args = type("A", (), {"data_dir": None, "manifest": None, "pak_keys": None})()
        failures = []
        rp.check_pak_key_health(args, "INFO: pak keys: 0 encrypted paks in manifest\n", failures)
        self.assertTrue(any("pak key failure" in f and "0 encrypted paks" in f for f in failures))
        failures2 = []
        rp.check_pak_key_health(args, "INFO: pak keys: 2 encrypted paks in manifest\n", failures2)
        self.assertEqual(failures2, [])


class ManifestHardeningTests(Base):
    def test_hardlink_dependency_is_rejected(self):
        data, bins, stage, prov = self.make_stage()
        pk = stage / "data" / "pak_keys.json"
        env.make_writable(pk)
        pk.unlink()
        try:
            os.link(data / "pak_keys.json", pk)
        except OSError as e:
            self.skipTest(f"hardlink creation unsupported on this filesystem: {e}")
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
        ])
        self.assertEqual(rc, 1, out)
        self.assertIn("hardlink", out.lower())
        self.assertIn("link count 2", out)

    def test_writable_protected_dependency_is_rejected(self):
        data, bins, stage, prov = self.make_stage()
        manifest = stage / "data" / "manifest.json"
        env.make_writable(manifest)
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
        ])
        self.assertEqual(rc, 1, out)
        self.assertIn("writable", out)
        self.assertIn("manifest.json", out)

    def test_manifest_mismatch_zipinfo_duplicate_and_version(self):
        doc = make_manifest()
        write_json(self.base / "m.json", doc)
        res = env.analyze_manifest(self.base / "m.json")
        self.assertTrue(res["ok"], res["failures"])

        # zipinfo missing a file
        bad = make_manifest(zip_override=[{
            "zip_name": "z.zip", "path": "private/z.zip", "version": VER,
            "paks": ["pakchunk1.pak"],
        }])
        write_json(self.base / "m2.json", bad)
        res = env.analyze_manifest(self.base / "m2.json")
        self.assertFalse(res["ok"])
        self.assertIn("not covered by zipinfo", "\n".join(res["failures"]))

        # duplicate fileinfo filename
        dup = make_manifest()
        dup["Data"][0]["fileinfo"].append(dict(dup["Data"][0]["fileinfo"][0]))
        write_json(self.base / "m3.json", dup)
        res = env.analyze_manifest(self.base / "m3.json")
        self.assertFalse(res["ok"])
        self.assertIn("duplicate fileinfo", "\n".join(res["failures"]))

        # zipinfo version mismatch
        zver = make_manifest(zip_override=[{
            "zip_name": "z.zip", "path": "private/z.zip", "version": "9.9.9",
            "paks": [e["filename"] for e in make_manifest()["Data"][0]["fileinfo"]],
        }])
        write_json(self.base / "m4.json", zver)
        res = env.analyze_manifest(self.base / "m4.json")
        self.assertFalse(res["ok"])
        self.assertIn("zipinfo version", "\n".join(res["failures"]))

    def test_version_compat_marker_and_live_manifest_mismatch(self):
        data, bins = make_source_fixture(self.base / "source")
        mres = env.analyze_manifest(data / "manifest.json")
        self.assertTrue(env.check_version_compat(data, mres)["ok"])
        (data / ".content_generation").write_text("1.0.1.99", encoding="utf-8")
        res = env.check_version_compat(data, mres)
        self.assertFalse(res["ok"])
        self.assertIn("content generation", "\n".join(res["failures"]))
        (data / ".content_generation").write_text(VER, encoding="utf-8")
        write_json(data / "manifest_live_1.0.1.21.json",
                   {"Data": [{"ver": "1.0.1.20"}]})
        res = env.check_version_compat(data, mres)
        self.assertFalse(res["ok"])
        self.assertIn("!= filename version", "\n".join(res["failures"]))
        # Installed Saved package generation mismatch
        saved = self.base / "Saved"
        (saved / "Version").mkdir(parents=True)
        (saved / "Version" / "Version.txt").write_text(VER, encoding="utf-8")
        (saved / "PersistentDownloadDir" / "Paks" / "Paks-1.0.1.21").mkdir(parents=True)
        write_json(data / "manifest_live_1.0.1.21.json",
                   {"Data": [{"ver": "1.0.1.21"}]})
        res = env.check_version_compat(data, mres, saved_dir=saved)
        self.assertFalse(res["ok"])
        self.assertIn("installed client content generation", "\n".join(res["failures"]))
        # Client Version.txt is authoritative and must match the served manifest.
        (saved / "Version" / "Version.txt").write_text("1.0.1.21", encoding="utf-8")
        res = env.check_version_compat(data, mres, saved_dir=saved)
        self.assertFalse(res["ok"])
        self.assertIn("client app version 1.0.1.21 != manifest ver 1.0.1.16", "\n".join(res["failures"]))

    def test_provenance_hash_tamper_fails(self):
        data, bins, stage, prov = self.make_stage()
        meta = stage / "data" / "blueprint" / "metadata.json"
        env.make_writable(meta)
        meta.write_text('{"schema":1,"tampered":true}', encoding="utf-8")
        rc, out = self.run_preflight_cli([
            "--stage-dir", str(stage), "--no-live", "--expect-commit", COMMIT,
        ])
        self.assertEqual(rc, 1, out)
        self.assertIn("hash differs from provenance", out)


class LogAndHttpValidationTests(Base):
    def test_blueprint_log_path_consistency(self):
        data = self.base / "stage" / "data"
        bp = data / "blueprint"
        ok_log = (
            "INFO Tinsley Blueprint backend listening listen=127.0.0.1:18798 "
            f"data_dir={data} bp_dir={bp} web_dist=C:\\web\\dist\n"
        )
        self.assertTrue(env.analyze_blueprint_log(ok_log, data)["ok"])
        bad_log = ok_log.replace(f"bp_dir={bp}", f"bp_dir={self.base / 'other'}")
        res = env.analyze_blueprint_log(bad_log, data)
        self.assertFalse(res["ok"])
        self.assertIn("bp_dir", "\n".join(res["failures"]))

    def test_sessions_registry_check(self):
        data = self.base / "data"
        bp = data / "blueprint"
        bp.mkdir(parents=True)
        self.assertFalse(env.check_sessions_registry(data, ps_pid=10)["ok"])
        write_json(bp / "sessions.json",
                   {"schema": 1, "gateway_pid": 10, "updated_at_ms": 1, "sessions": []})
        self.assertTrue(env.check_sessions_registry(data, ps_pid=10)["ok"])
        self.assertTrue(env.check_sessions_registry(data, ps_pid=11, allowed_pids={10, 11})["ok"])
        self.assertFalse(env.check_sessions_registry(data, ps_pid=11, allowed_pids={11, 12})["ok"])

    def test_ps_and_recorder_startup_logs(self):
        ps = (
            "INFO gateway: gateway listening on 127.0.0.1:41000\n"
            "INFO gateway: gateway advertising public port 40000 (listen port 41000)\n"
            "INFO gateway: pak keys: 2 encrypted paks in manifest\n"
        )
        self.assertTrue(env.analyze_ps_log(ps, 2, 41000, 40000)["ok"])
        bad = ps.replace("public port 40000", "public port 41000")
        self.assertFalse(env.analyze_ps_log(bad, 2, 41000, 40000)["ok"])
        rec = (
            "INFO gateway: gateway listening on 127.0.0.1:40000\n"
            "INFO gateway: udp channel handled by the recorder\n"
        )
        self.assertTrue(env.analyze_recorder_log(rec, 40000)["ok"])
        self.assertFalse(env.analyze_recorder_log(rec, 40001)["ok"])

    def test_endpoint_validators(self):
        base = "http://127.0.0.1:8080"
        q = {
            "ReqResult": "OK",
            "Data": {"urls": {"ASIA": {"urls": {
                "AnnouncementUrl": base,
                "GachaRecordUrl": base + "/gacha/redirect",
                "HotUpdateUrl": base,
                "ServerUrl": base + "/server_info",
            }}}},
        }
        self.assertTrue(env.validate_query_client_url(q, base)["ok"])
        qbad = json.loads(json.dumps(q))
        qbad["Data"]["urls"]["ASIA"]["urls"]["ServerUrl"] = "http://127.0.0.1:41000/server_info"
        self.assertFalse(env.validate_query_client_url(qbad, base)["ok"])

        si = {
            "Code": 0,
            "server_info": [{"world_id": 976, "addr": {"ip": "127.0.0.1", "port": 40000},
                             "addrs": [{"ip": "127.0.0.1", "port": 40000}]}],
        }
        self.assertTrue(env.validate_server_info(si, 40000, 41000)["ok"])
        si_bad = {
            "Code": 0,
            "server_info": [{"addr": {"ip": "127.0.0.1", "port": 41000}}],
        }
        self.assertFalse(env.validate_server_info(si_bad, 40000, 41000)["ok"])

        manifest = make_manifest()
        entry = manifest["Data"][0]
        ok_q = {"ReqResult": "OK", "Data": [json.loads(json.dumps(entry))]}
        self.assertTrue(env.validate_queryversionres(ok_q, entry)["ok"])
        empty_q = {"ReqResult": "OK", "Data": []}
        self.assertFalse(env.validate_queryversionres(empty_q, entry)["ok"])
        wrong_q = {"ReqResult": "OK", "Data": [dict(entry, ver="1.0.0.0")]}
        self.assertFalse(env.validate_queryversionres(wrong_q, entry)["ok"])

    def test_http_bootstrap_endpoints_happy_and_misroute(self):
        manifest = make_manifest()
        entry = manifest["Data"][0]
        state = {"advertised_port": 40000}

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def _send(self, doc):
                body = json.dumps(doc).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                host = f"127.0.0.1:{self.server.server_address[1]}"
                base = f"http://{host}"
                path = self.path.split("?", 1)[0]
                if "query_client_url" in path:
                    self._send({"ReqResult": "OK", "Data": {"urls": {"ASIA": {"urls": {
                        "AnnouncementUrl": base, "GachaRecordUrl": base + "/gacha/redirect",
                        "HotUpdateUrl": base, "ServerUrl": base + "/server_info",
                    }}}}})
                elif "queryversionres" in path:
                    self._send({"ReqResult": "OK", "Data": [entry]})
                elif "server_info" in path:
                    self._send({"Code": 0, "server_info": [{
                        "addr": {"ip": "127.0.0.1", "port": state["advertised_port"]},
                        "addrs": [{"ip": "127.0.0.1", "port": state["advertised_port"]}],
                    }]})
                else:
                    self.send_error(404)

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            res = env.run_http_bootstrap_checks(
                port, 40000, 41000, {"ver": VER, "entry": entry}, timeout=2.0,
            )
            self.assertTrue(res["ok"], res["failures"])
            state["advertised_port"] = 41000
            bad = env.run_http_bootstrap_checks(port, 40000, 41000,
                                                {"ver": VER, "entry": entry},
                                                timeout=2.0)
            self.assertFalse(bad["ok"])
            self.assertIn("internal PS gate port", "\n".join(bad["failures"]))
        finally:
            server.shutdown()
            server.server_close()


class ProbeAndIdentityTests(Base):
    def test_pak_key_query_body_shape_and_frame_decoding(self):
        body = env.encode_pak_key_query(VER)
        self.assertEqual(len(body), 64)
        e1 = env.field_bytes(2, b"key-one") + env.field_varint(3, 0)
        e2 = env.field_bytes(2, b"key-two") + env.field_varint(3, 1)
        frame1 = env.field_bytes(1, e1) + env.field_bytes(1, e2)
        frame2 = env.field_bytes(1, env.field_bytes(2, b"key-three") + env.field_varint(3, 2)) + env.field_varint(2, 1)
        summary = env.summarize_pak_key_replies([(10032, frame1), (10032, frame2)], 3)
        self.assertTrue(summary["ok"], summary["failures"])
        self.assertEqual(summary["entry_count"], 3)
        self.assertEqual(summary["frame_count"], 2)
        self.assertTrue(summary["complete_frame"])
        bad_count = env.summarize_pak_key_replies([(10032, frame1), (10032, frame2)], 4)
        self.assertFalse(bad_count["ok"])
        self.assertIn("key count 3", "\n".join(bad_count["failures"]))
        incomplete = env.summarize_pak_key_replies([(10032, frame1)], 2)
        self.assertFalse(incomplete["ok"])
        self.assertIn("complete frame", "\n".join(incomplete["failures"]))
        none = env.summarize_pak_key_replies([(10001, b"")], 2)
        self.assertFalse(none["ok"])

    def test_probe_account_cleanup(self):
        data = self.base / "data"
        data.mkdir()
        account = "preflightpk123"
        (data / f"progress_{account}.json").write_text("{}", encoding="utf-8")
        (data / f"preflight_{account}.jsonl").write_text("{}", encoding="utf-8")
        (data / f"prog_{account}.json").write_text("{}", encoding="utf-8")
        keep = data / "progress_other.json"
        keep.write_text("{}", encoding="utf-8")
        res = env.cleanup_account_files(data, account)
        self.assertTrue(res["ok"], res)
        self.assertFalse((data / f"progress_{account}.json").exists())
        self.assertFalse((data / f"preflight_{account}.jsonl").exists())
        self.assertTrue(keep.exists())

    def test_binary_identity_embedded_commit_and_sha(self):
        data, bins, stage, prov = self.make_stage()
        server = stage / "bin" / "tinsley-server.exe"
        blueprint = stage / "bin" / "tinsley-blueprint.exe"
        tools = stage / "bin" / "tinsley-tools.exe"
        ok = env.check_binary_identity(
            stage, server, blueprint, tools, expect_commit=COMMIT,
            provenance=prov,
        )
        self.assertTrue(ok["ok"], ok["failures"])
        self.assertEqual(ok["embedded_commit"], COMMIT)
        bad_commit = env.check_binary_identity(
            stage, server, blueprint, tools, expect_commit=COMMIT_OTHER,
            provenance=prov,
        )
        self.assertFalse(bad_commit["ok"])
        self.assertIn("does not embed expected commit", "\n".join(bad_commit["failures"]))
        bad_sha = env.check_binary_identity(
            stage, server, blueprint, tools, expect_commit=COMMIT,
            expect_server_sha="0" * 64, provenance=prov,
        )
        self.assertFalse(bad_sha["ok"])
        self.assertIn("server binary sha256", "\n".join(bad_sha["failures"]))


if __name__ == "__main__":
    unittest.main(verbosity=2)

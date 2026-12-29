#!/usr/bin/env python3
"""Prepare the isolated G4 real-client acceptance environment (dry-run or prepare).

What it does:
  * validates paths/DB/binary/port safety and detects the current runtime;
  * creates a fresh isolated stage via tools/capture/prepare_isolated_env.py
    (independent read-only copies, new/empty stage directory);
  * creates/updates the dedicated disposable PostgreSQL database
    ``tinsley_g4_client`` using superuser/migrator roles from the local secrets
    file and applies migrations through ``tinsley-db``;
  * sets operator_only registration policy, publishes/activates a Welcome Mail
    template and registers disposable test account(s) through
    ``tinsley-tools account register`` (operator enrollment);
  * runs a short DB-mode gate login probe (auth-smoke) with the staged server
    and stops it again - the game client is never launched;
  * prints and saves a safe readiness report (no passwords, URLs or tokens).

Without ``--prepare`` the script only inspects and reports what it would do.
Secrets are read from ``$HOME/tinsley-dev/secrets/dev-secrets.json`` (or
``--secrets-file``) and are never printed, logged or written into evidence.
Disposable account credentials are stored only in
``<root>/secrets/g4-accounts.json`` outside the repository.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import secrets as pysecrets
import shutil
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import g4_common as gc  # noqa: E402

if str(gc.CAPTURE_DIR) not in sys.path:
    sys.path.insert(0, str(gc.CAPTURE_DIR))
import acceptance_env as ae  # noqa: E402

ACCOUNT_LABELS = ("primary", "secondary", "tertiary", "quaternary")
DEFAULT_ACCOUNT_COUNT = 2
WELCOME_TEMPLATE = {
    "sender": "Tinsley Team",
    "subject": "Welcome to Tinsley (G4 acceptance)",
    "body": "Welcome to Tinsley. This is your G4 real-client acceptance Welcome Mail.",
}
PASSWORD_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
CRED_RESTRICT_WARNING = (
    "could not apply an owner-only ACL to the credential file (check icacls); "
    "the file still lives outside the repository"
)


def cluster_key(username: str) -> str:
    return hashlib.sha256(username.encode("utf-8")).hexdigest()[:16]


def _gen_password(username: str) -> str:
    raw = "".join(pysecrets.choice(PASSWORD_CHARS) for _ in range(20))
    pw = f"G4-{raw}-x9"
    assert len(pw) >= 12 and username.lower() not in pw.lower()
    return pw


def _stage_running(root: Path) -> list:
    """PIDs from run/current.json that are still alive (must stop before rotate)."""
    state = root / "run" / "current.json"
    if not state.is_file():
        return []
    try:
        doc = json.loads(state.read_text(encoding="utf-8"))
    except Exception:
        return []
    alive = []
    for pid in (doc.get("pids") or {}).values():
        if isinstance(pid, int) and gc.pid_alive(pid):
            alive.append(pid)
    return alive


def _terminate(proc) -> None:
    if proc.poll() is None:
        try:
            proc.terminate()
        except Exception:
            pass
        try:
            proc.wait(timeout=8)
        except Exception:
            try:
                proc.kill()
                proc.wait(timeout=5)
            except Exception:
                pass


def _wait_listen(ports, proc=None, timeout=40.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc is not None and proc.poll() is not None:
            return False
        if all(gc.port_in_use(p) for p in ports):
            return True
        time.sleep(0.25)
    return False


def _read_tail(path: Path, limit: int = 1500) -> str:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""
    return text[-limit:]


class Prep:
    def __init__(self, args):
        self.args = args
        self.mode = "prepare" if args.prepare else "dry-run"
        self.root = Path(args.root).expanduser()
        self.evidence = Path(args.evidence_dir).expanduser()
        self.sec = None
        self._protected_account_ids: list[str] = []
        self._protected_config_ok = False
        self.report = {
            "schema_version": 1,
            "kind": "g4-realclient-prepare-report",
            "mode": self.mode,
            "generated_utc": gc.iso_utc(),
            "repo": gc.git_info(),
            "root": str(self.root.resolve()) if self.root.exists() else str(self.root),
            "evidence_dir": str(self.evidence),
            "database": gc.G4_DATABASE,
            "checks": [],
            "blockers": [],
            "warnings": [],
            "remaining_before_final_acceptance": [],
            "accounts": [],
            "artifacts": {},
            "probe": None,
        }

    # -- report helpers ----------------------------------------------------
    def scrub(self, text) -> str:
        extra = tuple(self._extra_secrets) + tuple(self._protected_account_ids)
        return gc.redact(str(text), self.sec or {}, extra)

    _extra_secrets: tuple = ()

    def _resolve_protected_accounts(self) -> None:
        """Load protected account UUIDs from runtime.json/local config, fail closed."""
        rt_doc = None
        rt_path = self.root / "runtime.json"
        if rt_path.is_file():
            try:
                rt_doc = json.loads(rt_path.read_text(encoding="utf-8"))
            except Exception:
                rt_doc = None
        try:
            ids = gc.protected_account_ids(rt=rt_doc, required=True)
        except gc.SafetyError as e:
            self._protected_account_ids = []
            self._protected_config_ok = False
            self.check("protected_account_ids", False, str(e))
            return
        self._protected_account_ids = ids
        self._protected_config_ok = True
        self.check(
            "protected_account_ids",
            True,
            f"{len(ids)} protected account id(s) configured (values not shown; "
            f"passed to Blueprint through {gc.PROTECTED_ACCOUNT_IDS_ENV} and the server through "
            f"{gc.SERVER_PROTECTED_ACCOUNT_IDS_ENV})",
        )

    def warn(self, msg: str) -> None:
        self.report["warnings"].append(self.scrub(msg))

    def remaining(self, msg: str) -> None:
        self.report["remaining_before_final_acceptance"].append(self.scrub(msg))

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        detail = self.scrub(detail)
        self.report["checks"].append({"name": name, "ok": bool(ok), "detail": detail})
        if not ok:
            self.report["blockers"].append(f"{name}: {detail}")
        return bool(ok)

    def skip(self, name: str, detail: str) -> None:
        self.report["checks"].append(
            {"name": name, "ok": True, "skipped": True, "detail": self.scrub(detail)}
        )

    # -- steps -------------------------------------------------------------
    def run(self) -> int:
        a = self.args
        sec = None
        try:
            sec = gc.load_secrets(a.secrets_file)
        except gc.SafetyError as e:
            self.warn(str(e))
        self.sec = sec

        self._check_repo()
        self._resolve_protected_accounts()
        if not self._protected_config_ok:
            # Fail closed before any stage/database/account mutation.
            self._finish({}, {"chosen": None, "probes": []}, {})
            return 1
        if not self._check_paths():
            self._finish({}, {"chosen": None, "probes": []}, {})
            return 1
        if sec is not None:
            self._check_secrets(sec)
            self._check_postgres(sec)
        else:
            self.check("secrets_loaded", False, "local dev secrets file could not be loaded (path/format only; values not shown)")
        bins = self._check_binaries()
        ports = self._check_ports()
        self._check_tooling()
        stage_ok, data_dir = self._check_or_prepare_stage(bins)
        if stage_ok and data_dir:
            self._check_client_compat(data_dir)

        db_state = None
        tools_exe = None
        if sec is not None and self.report.get("_bin_dir"):
            tools_exe = Path(self.report["_bin_dir"]) / "tinsley-tools.exe"
        if sec is not None:
            db_state = self._ensure_database(sec)
            self.report["_db_usable"] = bool(db_state and db_state.get("usable"))
        if sec is not None and db_state and db_state.get("usable"):
            self._ensure_migrations(sec, self.report.get("_bin_dir"))
            self._prepare_accounts(sec, tools_exe)
            self._prepare_blueprint_service_token(sec, tools_exe)
        elif sec is not None and self.mode == "dry-run":
            self.skip("schema_migrations", "--prepare would apply migrations after creating the database")
            self._prepare_accounts(sec, tools_exe)
            self._prepare_blueprint_service_token(sec, tools_exe)

        rt = self._read_or_expected_runtime(bins, ports)
        if self.mode == "prepare" and sec is not None and rt and not a.skip_probe:
            self._probe(rt, sec)

        self._finish(rt, bins, ports)
        return 0 if not self.report["blockers"] else 1

    # -- repository / paths / secrets -------------------------------------
    def _check_repo(self) -> None:
        info = self.report["repo"]
        if info["branch"] != "feature/phase-iii-persistence":
            self.warn(f"branch is {info['branch']!r}, expected feature/phase-iii-persistence")
        if info["dirty"]:
            self.warn("working tree has uncommitted changes; evidence records the running HEAD")
        self.check(
            "repository_present",
            bool(info["head"]),
            f"branch={info['branch']} head={info['head'][:12] or 'unknown'}",
        )

    def _check_paths(self) -> bool:
        root = self.root
        issues = gc.root_path_issues(root)
        sec_path = Path(self.args.secrets_file).expanduser()
        issues += gc.path_syntax_issues(sec_path, "secrets file path")
        if gc._inside(sec_path, gc.REPO):
            issues.append(f"secrets file must be outside the repository: {sec_path}")
        ev = self.evidence
        issues += gc.evidence_dir_issues(ev)
        if gc._inside(ev, gc.REPO):
            issues.append(f"evidence dir must be outside the repository: {ev}")
        json_out = getattr(self.args, "json_out", None)
        if json_out:
            issues += gc.protected_path_issues(json_out)
            issues += gc.workspace_path_issues(
                json_out, root, allowed_roots=[ev], what="JSON report output path",
            )
        issues = gc._dedupe(issues)
        self.check("paths_isolated", not issues, "; ".join(issues) or f"root={root}")
        stage = root / "stage"
        if stage.exists() and any(stage.iterdir()):
            alive = _stage_running(root)
            if alive:
                self.check(
                    "existing_stage_not_running",
                    False,
                    f"existing G4 servers still running (pids {alive}); run g4_realclient.py stop first",
                )
            elif self.mode == "dry-run":
                self.warn(f"existing stage {stage} would be archived and recreated fresh on --prepare")
            else:
                self.warn(f"existing stage {stage} will be archived before the fresh copy")
        return not issues

    def _check_secrets(self, sec) -> None:
        issues = gc.db_host_issues(sec)
        self.check(
            "secrets_local_loopback_pg",
            not issues,
            "; ".join(issues) or f"host={sec['host']} port={sec['port']} roles=5 (values not shown)",
        )
        db_issues = gc.db_name_issues(sec, gc.G4_DATABASE)
        self.check("dedicated_database_name", not db_issues, "; ".join(db_issues) or gc.G4_DATABASE)

    def _check_postgres(self, sec) -> None:
        if not gc.PSQL.is_file():
            self.check("postgres_tools_present", False, f"psql missing: {gc.PSQL}")
            return
        self.check("postgres_tools_present", True, str(gc.PSQL))
        try:
            r = gc.psql(sec, "superuser", "postgres", "SELECT current_setting('server_version') || '|' || current_database()")
        except Exception as e:
            self.check("postgres_reachable", False, f"psql failed: {self.scrub(e)}")
            return
        if r.returncode != 0:
            self.check("postgres_reachable", False, "superuser connection failed (is the cluster running on 127.0.0.1:55432?)")
            return
        ver = r.stdout.strip()
        self.check("postgres_reachable", True, f"superuser ok server={ver}")

    def _check_binaries(self):
        info = gc.select_binaries(self.report["repo"].get("head", ""))
        chosen = info["chosen"]
        details = []
        for p in info["probes"]:
            state = "capable" if p["ok"] else "stale/incomplete: " + "; ".join(p.get("reasons") or [])
            details.append(f"{p['dir']}={state}")
        if chosen is None:
            self.check("current_binaries_available", False, " | ".join(details))
            self.report["_bin_dir"] = ""
            return info
        self.report["_bin_dir"] = chosen["dir"]
        self.check("current_binaries_available", True, f"using {chosen['dir']} | " + " | ".join(details))
        rel_probe = next((p for p in info["probes"] if p["dir"].endswith("target\\release") or p["dir"].endswith("target/release")), None)
        if rel_probe is not None and not rel_probe.get("ok"):
            self.warn(
                "target/release binaries are stale (" + "; ".join(rel_probe.get("reasons") or []) +
                "); stage binaries are copied from " + chosen["dir"]
            )
            self.remaining(
                "Rebuild release binaries from the accepted commit (cargo build --release) before final "
                "real-client acceptance; current stage uses the G3-capable debug build."
            )
        embedded = chosen.get("embedded_commits") or []
        if embedded and not chosen.get("embedded_commit_matches_head"):
            self.warn(
                "staged binaries do not embed the current HEAD commit "
                f"({self.report['repo'].get('head', '')[:12]}); embedded={embedded[:2] or 'none'}"
            )
            self.remaining(
                "Binary provenance: stage binaries embed a build commit that does not match HEAD; "
                "rebuild from the accepted commit and re-run prepare before final acceptance."
            )
        return info

    def _check_ports(self):
        ports, notes, blockers = gc.choose_ports()
        self.check("ports_available", not blockers, "; ".join(blockers) or f"ports={ports}")
        for n in notes:
            self.warn(n)
        self.report["_ports"] = ports
        return ports

    def _check_tooling(self) -> None:
        cap = gc.CAPTURE_DIR
        pre = cap / "recording_preflight.py"
        try:
            r = subprocess.run([sys.executable, str(pre), "--help"], capture_output=True, text=True, timeout=30)
            self.check("recording_preflight_help", r.returncode == 0, "recording_preflight.py --help rc=%d" % r.returncode)
        except Exception as e:
            self.check("recording_preflight_help", False, f"cannot run recording_preflight.py --help: {e}")

        analyzer_files = ["analyze_capture.py", "session_report.py", "gameplay_report.py", "recording_preflight.py"]
        missing = [n for n in analyzer_files if not (cap / n).is_file()]
        self.check("g1_redacted_analysis_tools", not missing, "missing: " + ", ".join(missing) if missing else "analyze_capture/session_report/gameplay_report present")

        session_module = HERE / "g4_session.py"
        self.check(
            "realclient_recording_tooling",
            session_module.is_file(),
            "g4_session.py present (segmentation/reconstruction helpers)" if session_module.is_file()
            else f"missing {session_module}",
        )

        probe_tool = cap / "check_resource_service.py"
        if probe_tool.is_file():
            self.warn(
                "tools/capture/check_resource_service.py is not executed by prepare: it writes a "
                "FastCheckCache sentinel into the Saved dir. Run it (with owner consent) only against "
                "the live isolated server via deploy_private/g4_realclient checks."
            )
        else:
            self.warn("tools/capture/check_resource_service.py not present")
        self.report["client_resource_check"] = {
            "tool": str(probe_tool),
            "executed_by_prepare": False,
            "reason": "writes Saved/FastCheckCache sentinel; live-only check against an isolated Saved dir",
        }

        protos = gc.REPO / "recon" / "project_extract" / "SilverPalace" / "Content" / "Proto"
        msgid = gc.REPO / "recon" / "scripts_src" / "ProtoMsgId.lua"
        proto_count = len(list(protos.rglob("*.proto"))) if protos.is_dir() else 0
        self.report["analysis_decode"] = {
            "protos_dir": str(protos), "protos_present": proto_count,
            "msgid_file": str(msgid), "msgid_present": msgid.is_file(),
        }
        if not proto_count or not msgid.is_file():
            self.warn("local proto/msgid extraction missing; analysis falls back to numeric commands/hex bodies")

    # -- stage -------------------------------------------------------------
    def _check_or_prepare_stage(self, bins):
        root_stage = self.root / "stage"
        chosen = bins.get("chosen")
        if chosen is None:
            self.check("stage_prepared", False, "no capable binaries to stage")
            return False, None
        try:
            root_stage = gc.validate_workspace_path(root_stage, self.root, what="stage directory")
        except gc.SafetyError as e:
            self.check("stage_prepared", False, str(e))
            return False, None
        if self.mode == "dry-run":
            if root_stage.exists() and any(root_stage.iterdir()):
                detail = f"existing stage {root_stage}; --prepare would archive it and create a fresh copy"
            else:
                detail = f"--prepare would create fresh stage {root_stage} from {gc.REPO / 'data'} + {chosen['dir']}"
            self.check("stage_prepared", True, detail)
            prov = root_stage / "provenance.json"
            data_dir = (root_stage / "data") if prov.is_file() else (gc.REPO / "data")
            return True, data_dir

        stage = root_stage
        if stage.exists() and any(stage.iterdir()):
            archive = self.root / "archive" / f"stage-{gc.stamp_utc()}"
            try:
                archive = gc.validate_workspace_path(archive, self.root, what="stage archive directory")
                archive.parent.mkdir(parents=True, exist_ok=True)
                shutil.move(str(stage), str(archive))
            except (OSError, gc.SafetyError) as e:
                self.check("stage_prepared", False, f"cannot archive existing stage: {e}")
                return False, None

        cmd = [
            sys.executable, str(gc.CAPTURE_DIR / "prepare_isolated_env.py"),
            "--stage-dir", str(stage),
            "--source-data", str(gc.REPO / "data"),
            "--source-bin-dir", chosen["dir"],
            "--expect-commit", self.report["repo"].get("head", ""),
        ]
        try:
            r = subprocess.run(cmd, cwd=str(gc.REPO), capture_output=True, text=True, timeout=600)
        except Exception as e:
            self.check("stage_prepared", False, f"prepare_isolated_env.py failed: {e}")
            return False, None
        out = self.scrub((r.stdout or "") + (r.stderr or ""))
        self.report["stage_prepare_output"] = out[-2000:]
        if r.returncode != 0 or "PREPARE PASS" not in out:
            self.check("stage_prepared", False, "prepare_isolated_env.py failed: " + out[-400:])
            return False, None
        prov_path = stage / "provenance.json"
        if not prov_path.is_file():
            self.check("stage_prepared", False, "stage provenance.json missing after prepare")
            return False, None
        try:
            prov = json.loads(prov_path.read_text(encoding="utf-8"))
        except Exception as e:
            self.check("stage_prepared", False, f"invalid provenance: {e}")
            return False, None
        self.report["stage_provenance"] = {
            "manifest_ver": (prov.get("manifest") or {}).get("ver"),
            "fileinfo": (prov.get("manifest") or {}).get("fileinfo_count"),
            "zipinfo": (prov.get("manifest") or {}).get("zipinfo_count"),
            "encrypted_paks": (prov.get("manifest") or {}).get("encrypted_paks_expected"),
            "content_generation": (prov.get("version_compat") or {}).get("content_generation"),
            "source_commit": prov.get("source_commit"),
            "copy_method": prov.get("copy_method"),
        }
        self.check(
            "stage_prepared", True,
            f"fresh stage {stage} ver={self.report['stage_provenance']['manifest_ver']} "
            f"files={self.report['stage_provenance']['fileinfo']} paks={self.report['stage_provenance']['encrypted_paks']}",
        )
        return True, stage / "data"

    def _check_client_compat(self, data_dir) -> None:
        data_dir = Path(data_dir)
        try:
            mres = ae.analyze_manifest(data_dir / "manifest.json")
        except Exception as e:
            self.check("client_manifest_compat", False, f"manifest analysis failed: {e}")
            return
        try:
            pres = ae.analyze_pak_keys(data_dir / "manifest.json", data_dir / "pak_keys.json", mres)
        except Exception as e:
            pres = {"ok": False, "failures": [f"pak key analysis failed: {e}"], "valid_key_count": 0}
        saved_ok = None
        saved_detail = {}
        try:
            ps_saved = gc.ps_saved_dir()
        except gc.SafetyError as e:
            ps_saved = None
            self.warn(f"client Saved dir configuration invalid: {e}")
        try:
            official_saved = gc.official_saved_dir()
        except gc.SafetyError as e:
            official_saved = None
            self.warn(f"official client Saved dir configuration invalid: {e}")
        if ps_saved is not None and ps_saved.is_dir():
            vres = ae.check_version_compat(data_dir, mres, saved_dir=str(ps_saved))
            pkg = ae.check_saved_packages(str(ps_saved), mres)
            saved_ok = bool(vres["ok"] and pkg["ok"])
            saved_detail = {
                "saved_dir": str(ps_saved),
                "client_version": vres.get("client_version"),
                "content_generation": vres.get("content_generation"),
                "package_files_local": pkg.get("local_count"),
                "package_files_manifest": pkg.get("manifest_count"),
                "failures": (vres.get("failures") or [])[:6] + (pkg.get("failures") or [])[:6],
            }
            if saved_ok:
                self.warn("private client Saved dir inspected read-only; prepare does not write to it")
            else:
                self.check("client_saved_compat", False, "; ".join(saved_detail["failures"])[:500])
        elif ps_saved is None:
            self.warn(
                "private client Saved dir is not configured "
                f"(set {gc.PS_SAVED_ENV} or ps_saved_dir in {gc.local_config_path()}); "
                "client compatibility with an installed build not verified"
            )
            self.remaining("Configure the patched private client Saved directory and run the live resource check.")
        else:
            self.warn(f"private client Saved dir not found ({ps_saved}); client compatibility with an installed build not verified")
            self.remaining("Confirm the client build that will be launched (patched private client, not the official launcher) and run the live resource check.")
        ok = bool(mres.get("ok") and pres.get("ok") and (saved_ok is None or saved_ok))
        self.report["client_compat"] = {
            "manifest_ok": bool(mres.get("ok")),
            "manifest_ver": mres.get("ver"),
            "fileinfo_count": mres.get("fileinfo_count"),
            "zipinfo_count": mres.get("zipinfo_count"),
            "pak_keys_ok": bool(pres.get("ok")),
            "pak_keys_valid": pres.get("valid_key_count"),
            "encrypted_paks": pres.get("server_predicted_count"),
            "manifest_failures": (mres.get("failures") or [])[:6],
            "pak_key_failures": (pres.get("failures") or [])[:6],
            "saved_dir": saved_detail,
            "official_saved_present": bool(official_saved and official_saved.exists()),
            "official_saved_used": False,
        }
        self.check(
            "client_manifest_compat", ok,
            f"manifest={mres.get('ver')} files={mres.get('fileinfo_count')} paks={pres.get('valid_key_count')} "
            f"saved_compat={saved_ok}",
        )

    # -- database ----------------------------------------------------------
    def _ensure_database(self, sec) -> dict:
        mig = sec["roles"]["migrator"]["name"]
        srv = sec["roles"]["server"]["name"]
        bp = sec["roles"]["blueprint"]["name"]
        bak = sec["roles"]["backup"]["name"]
        db = gc.G4_DATABASE
        try:
            exists = gc.psql_value(
                sec, "superuser", "postgres",
                f"SELECT count(*) FROM pg_database WHERE datname = '{db}'",
            ) == "1"
        except Exception as e:
            self.check("database_exists", False, f"cannot query pg_database: {e}")
            return {"usable": False}

        if not exists:
            if self.mode != "prepare":
                self.check("database_exists", True, f"{db} absent; --prepare would create it owned by {mig}")
                return {"usable": False, "exists": False}
            stmts = [
                f'CREATE DATABASE "{db}" OWNER "{mig}" ENCODING \'UTF8\' TEMPLATE template0',
                f'REVOKE ALL ON DATABASE "{db}" FROM PUBLIC',
                f'GRANT CONNECT ON DATABASE "{db}" TO "{mig}", "{srv}", "{bp}", "{bak}"',
            ]
            try:
                for sql in stmts:
                    r = gc.psql(sec, "superuser", "postgres", sql)
                    if r.returncode != 0:
                        self.check("database_created", False, self.scrub((r.stderr or "").strip()[:300]))
                        return {"usable": False}
                for sql in (
                    'REVOKE ALL ON SCHEMA public FROM PUBLIC',
                    f'GRANT USAGE, CREATE ON SCHEMA public TO "{mig}"',
                ):
                    r = gc.psql(sec, "superuser", db, sql)
                    if r.returncode != 0:
                        self.check("database_created", False, self.scrub((r.stderr or "").strip()[:300]))
                        return {"usable": False}
            except Exception as e:
                self.check("database_created", False, f"database creation failed: {e}")
                return {"usable": False}
            self.check("database_exists", True, f"created dedicated disposable database {db} (owner {mig})")
            return {"usable": True, "exists": True, "created": True}

        self.check("database_exists", True, f"reusing dedicated disposable database {db} (never dropped)")
        return {"usable": True, "exists": True, "created": False}

    def _ensure_migrations(self, sec, bin_dir=None) -> None:
        db = gc.G4_DATABASE
        dbexe = gc.find_tinsley_db(preferred_bin_dir=bin_dir)
        if dbexe is None:
            self.check("schema_migrations", False, "tinsley-db binary not found (target/debug or target/release)")
            return
        env = gc.clean_env({
            "TINSLEY_MIGRATOR_DATABASE_URL": gc.role_url(sec, "migrator", db),
            "TINSLEY_DATABASE_URL": gc.role_url(sec, "server", db),
            "RUST_LOG": "warn",
        })
        if self.mode != "prepare":
            try:
                cur = gc.psql_value(
                    sec, "superuser", db,
                    "SELECT COALESCE(max(version), 0) FROM public._sqlx_migrations WHERE success",
                )
            except Exception:
                cur = "unknown"
            self.check("schema_migrations", True, f"--prepare would apply migrations with {dbexe.relative_to(gc.REPO)}; current schema={cur}")
            return
        try:
            r = subprocess.run([str(dbexe), "migrate"], cwd=str(gc.REPO), env=env, capture_output=True, text=True, timeout=120)
        except Exception as e:
            self.check("schema_migrations", False, f"tinsley-db migrate failed: {e}")
            return
        out = (r.stdout or "").strip()
        try:
            doc = json.loads(out.splitlines()[-1]) if out else {}
        except Exception:
            doc = {}
        if r.returncode != 0 or not doc:
            self.check("schema_migrations", False, "migrate failed: " + self.scrub(((r.stderr or "") + out)[-400:]))
            return
        self.report["migrations"] = doc
        ok = doc.get("to_version") == doc.get("expected_version")
        self.check(
            "schema_migrations", ok,
            f"from={doc.get('from_version')} to={doc.get('to_version')} expected={doc.get('expected_version')} "
            f"already_current={doc.get('already_current')}",
        )

        try:
            h = subprocess.run(
                [str(dbexe), "health"], cwd=str(gc.REPO),
                env=gc.clean_env({"TINSLEY_DATABASE_URL": gc.role_url(sec, "server", db), "RUST_LOG": "warn"}),
                capture_output=True, text=True, timeout=60,
            )
            hdoc = json.loads((h.stdout or "").strip().splitlines()[-1]) if (h.stdout or "").strip() else {}
        except Exception as e:
            self.check("database_health", False, f"tinsley-db health failed: {e}")
            return
        self.report["db_health"] = hdoc
        self.check(
            "database_health", h.returncode == 0 and bool(hdoc.get("ok")) and bool(hdoc.get("schema_ok")),
            f"ok={hdoc.get('ok')} schema={hdoc.get('schema_version')}/{hdoc.get('expected_schema_version')} pg={hdoc.get('server_version')}",
        )

    # -- tools / accounts --------------------------------------------------
    def _tools_run(self, tools_exe, sec, args, password=None, timeout=90, role_key="server"):
        env = gc.clean_env({
            "TINSLEY_DATABASE_URL": gc.role_url(sec, role_key, gc.G4_DATABASE),
            "TINSLEY_ACCOUNT_PASSWORD": password,
            "TINSLEY_PROBE_PASS": password,
            "RUST_LOG": "warn",
        })
        extra = (password,) if password else ()
        r = subprocess.run([str(tools_exe), *args], cwd=str(gc.REPO), env=env, capture_output=True, text=True, timeout=timeout)
        out = gc.redact((r.stdout or "").strip(), sec, extra)
        err = gc.redact((r.stderr or "").strip(), sec, extra)
        parsed = None
        if out:
            try:
                parsed = json.loads(out)
            except Exception:
                parsed = None
        return r.returncode, parsed, out, err

    def _existing_accounts(self, tools_exe, sec):
        """Valid accounts already recorded in the restricted credential file.

        Re-running --prepare must reuse accounts that are still active in the
        database instead of registering new ones (or overwriting the file).
        """
        path = self.root / "secrets" / "g4-accounts.json"
        valid: dict = {}
        retired: list = []
        old_doc = None
        if not path.is_file():
            return valid, retired, old_doc
        try:
            old_doc = json.loads(path.read_text(encoding="utf-8"))
            entries = old_doc.get("accounts") or []
            if not isinstance(entries, list):
                entries = []
        except Exception as e:
            retired.append({"label": "?", "reason": f"unreadable credential file: {self.scrub(e)[:160]}"})
            return valid, retired, None
        for a in entries:
            if not isinstance(a, dict):
                continue
            label = a.get("label")
            aid = a.get("account_id")
            username = a.get("username")
            password = a.get("password")
            if (
                label not in ACCOUNT_LABELS
                or not isinstance(aid, str) or not gc.UUID_RE.match(aid)
                or not isinstance(username, str) or not username
                or not isinstance(password, str) or not password
            ):
                retired.append({"label": label, "username": username, "reason": "incomplete entry"})
                continue
            info = None
            try:
                rc, doc, out, err = self._tools_run(tools_exe, sec, ["account", "get", "--account-id", aid])
                if rc == 0 and isinstance(doc, dict):
                    info = doc
            except Exception as e:
                self.warn(f"account lookup failed for {label}: {self.scrub(e)[:160]}")
            if (
                not info
                or info.get("username_norm") != username.lower()
                or info.get("status") != "active"
            ):
                retired.append({
                    "label": label, "username": username, "account_id": aid,
                    "reason": "not found or not active in database",
                })
                continue
            if label in valid:
                retired.append({
                    "label": label, "username": username, "account_id": aid,
                    "reason": "duplicate label in credential file",
                })
                continue
            valid[label] = {
                **a,
                "role_id": info.get("role_id", a.get("role_id")),
                "status": info.get("status"),
            }
        return valid, retired, old_doc

    def _prepare_accounts(self, sec, tools_exe) -> None:
        db = gc.G4_DATABASE
        if tools_exe is None or not Path(tools_exe).is_file():
            tools_exe = gc.REPO / "target" / "debug" / "tinsley-tools.exe"
        if not Path(tools_exe).is_file():
            self.check("account_tooling", False, "tinsley-tools.exe not available")
            return

        # Registration policy -------------------------------------------------
        enabled = ""
        if self.mode == "prepare" or self.report.get("_db_usable"):
            try:
                enabled = gc.psql_value(sec, "superuser", db, "SELECT enabled::text || '|' || COALESCE(active_revision::text, '') FROM admin.welcome_active")
            except Exception as e:
                self.warn(f"cannot read admin.welcome_active: {self.scrub(e)[:200]}")
        if self.mode != "prepare":
            self.check(
                "registration_policy", True,
                "--prepare would set policy operator_only for operator enrollment (operator:g4-realclient)",
            )
            self.check(
                "welcome_template_active", True,
                (f"--prepare would publish+activate Welcome template (current {enabled})"
                 if not enabled.startswith("true|") else f"active welcome template revision {enabled.split('|', 1)[1]}")
            )
            return

        rc, doc, out, err = self._tools_run(tools_exe, sec, ["account", "policy-get"])
        current_policy = (doc or {}).get("policy") if isinstance(doc, dict) else None
        if rc != 0:
            self.warn("policy-get unavailable: " + (err or out)[-200:])
        if current_policy != "operator_only":
            rc, doc, out, err = self._tools_run(
                tools_exe, sec,
                ["account", "policy-set", "--policy", "operator_only", "--actor", "operator:g4-realclient"],
            )
            if rc != 0 or (doc or {}).get("policy") != "operator_only":
                self.check("registration_policy", False, "policy-set operator_only failed: " + (err or out)[-300:])
            else:
                self.check("registration_policy", True, f"policy {current_policy or 'unknown'} -> operator_only")
        else:
            self.check("registration_policy", True, "policy already operator_only")

        # Welcome Mail template ------------------------------------------------
        if enabled.startswith("true|") and enabled.split("|", 1)[1]:
            self.check("welcome_template_active", True, f"active revision {enabled.split('|', 1)[1]}")
            self.report["welcome_template"] = {"active": True, "revision": enabled.split("|", 1)[1]}
        else:
            # Welcome template publish/activate writes admin.* tables and is a
            # Blueprint/admin-role operation (tinsley_server only has SELECT on
            # the active template rows); run it as the blueprint role.
            rc, doc, out, err = self._tools_run(
                tools_exe, sec,
                [
                    "account", "welcome-template-publish",
                    "--sender", WELCOME_TEMPLATE["sender"],
                    "--subject", WELCOME_TEMPLATE["subject"],
                    "--body", WELCOME_TEMPLATE["body"],
                    "--activate",
                    "--actor", "operator:g4-realclient",
                ],
                role_key="blueprint",
            )
            if rc != 0 or not isinstance(doc, dict) or not doc.get("activated"):
                self.check("welcome_template_active", False, "welcome-template-publish failed: " + (err or out)[-300:])
            else:
                self.report["welcome_template"] = {"active": True, "revision": doc.get("revision")}
                self.check("welcome_template_active", True, f"published and activated revision {doc.get('revision')}")
            # Re-read the authoritative admin state regardless of tool output.
            try:
                after = gc.psql_value(
                    sec, "superuser", db,
                    "SELECT enabled::text || '|' || COALESCE(active_revision::text, '') || '|' || "
                    "(SELECT count(*)::text FROM admin.welcome_template_revisions WHERE revision = admin.welcome_active.active_revision) "
                    "FROM admin.welcome_active",
                )
            except Exception as e:
                after = ""
                self.warn(f"cannot re-read admin.welcome_active: {self.scrub(e)[:200]}")
            parts = after.split("|") if after else []
            active_ok = len(parts) == 3 and parts[0] == "true" and bool(parts[1]) and parts[2] == "1"
            self.check(
                "welcome_template_db_active",
                active_ok,
                f"admin.welcome_active enabled={parts[0] if parts else '?'} revision={parts[1] if len(parts) > 1 else '?'}",
            )
            if active_ok:
                self.report["welcome_template"] = {"active": True, "revision": parts[1]}

        # Disposable accounts --------------------------------------------------
        n = max(1, min(len(ACCOUNT_LABELS), int(self.args.account_count)))
        token = pysecrets.token_hex(3)
        valid, retired, old_doc = self._existing_accounts(tools_exe, sec)
        accounts = []
        creds_by_label = {}
        for i in range(n):
            label = ACCOUNT_LABELS[i]
            prev = valid.get(label)
            if prev is not None:
                entry = {k: prev.get(k) for k in ("label", "username", "account_id", "role_id", "status")}
                accounts.append(entry)
                creds_by_label[label] = prev
                self.check(
                    f"account_reuse_{label}", True,
                    f"reusing existing {prev['username']} account_id={prev['account_id']} (not re-registered)",
                )
                continue
            username = f"g4c_{token}_{i + 1}"
            password = _gen_password(username)
            self._extra_secrets = (password,)
            rc, doc, out, err = self._tools_run(
                tools_exe, sec,
                [
                    "account", "register",
                    "--username", username,
                    "--policy", "operator_only",
                    "--actor", "operator:g4-realclient",
                    "--idempotency-key", f"g4-{cluster_key(username)}",
                ],
                password=password,
            )
            self._extra_secrets = ()
            if rc != 0 or not isinstance(doc, dict) or not doc.get("account_id"):
                self.check(f"account_register_{label}", False, f"register failed rc={rc}: {(err or out)[-300:]}")
                continue
            entry = {
                "label": label,
                "username": username,
                "account_id": doc.get("account_id"),
                "role_id": doc.get("role_id"),
                "status": doc.get("status"),
            }
            accounts.append(entry)
            creds_by_label[label] = {**entry, "password": password}
            self.check(
                f"account_register_{label}", True,
                f"username={username} account_id={doc.get('account_id')} role_id={doc.get('role_id')} status={doc.get('status')}",
            )
        self.report["accounts"] = accounts

        if creds_by_label or valid:
            cred_path = self.root / "secrets" / "g4-accounts.json"
            issues = gc.protected_path_issues(cred_path)
            issues += gc.workspace_path_issues(cred_path, self.root, what="credentials file path")
            issues = gc._dedupe(issues)
            if issues:
                self.check("credentials_file_location", False, "; ".join(issues))
            else:
                merged = {**valid, **creds_by_label}
                ordered = [merged[label] for label in ACCOUNT_LABELS if label in merged]
                for extra_label, extra_cred in merged.items():
                    if extra_label not in ACCOUNT_LABELS:
                        ordered.append(extra_cred)
                self.report.pop("retired_accounts", None)
                if retired:
                    self.report["retired_accounts"] = retired
                try:
                    cred_path.parent.mkdir(parents=True, exist_ok=True)
                    doc_out = {
                        "_note": (
                            "RESTRICTED: disposable G4 real-client acceptance credentials for the isolated "
                            "tinsley_g4_client database. Outside the repository. Do not commit, paste or share; "
                            "delete after G4 acceptance."
                        ),
                        "created_utc": (old_doc or {}).get("created_utc") or gc.iso_utc(),
                        "updated_utc": gc.iso_utc(),
                        "root": str(self.root.resolve()),
                        "database": gc.G4_DATABASE,
                        "accounts": ordered,
                        "retired_accounts": retired,
                    }
                    cred_path.write_text(json.dumps(doc_out, indent=1) + "\n", encoding="utf-8")
                except OSError as e:
                    self.check("credentials_file_written", False, f"cannot write credential file: {e}")
                else:
                    restricted = gc.restrict_file(cred_path)
                    self.check(
                        "credentials_file_restricted",
                        restricted,
                        "owner-only ACL applied to the credential file" if restricted
                        else CRED_RESTRICT_WARNING,
                    )
                    self.report["artifacts"]["credentials_file"] = str(cred_path)
                    self.warn("disposable credentials written to the restricted file under the runtime root (values not printed)")

    def _prepare_blueprint_service_token(self, sec, tools_exe) -> None:
        """Provision the least-privilege service client token Blueprint uses for
        account mutations through the loopback server account API.

        The raw token is written only to the restricted runtime secrets file
        outside the repository; it is never printed, logged or included in the
        readiness report. Re-running --prepare reuses the token when the
        database hash and scopes still match.
        """
        db = gc.G4_DATABASE
        required = set(gc.BLUEPRINT_SERVICE_SCOPES)
        tok_path = gc.blueprint_service_token_path(self.root)
        issues = gc.protected_path_issues(tok_path)
        issues += gc.workspace_path_issues(tok_path, self.root, what="Blueprint service token path")
        issues = gc._dedupe(issues)
        if issues:
            self.check("blueprint_account_api_token", False, "; ".join(issues))
            return
        if self.mode != "prepare":
            self.check(
                "blueprint_account_api_token",
                True,
                f"--prepare would provision least-privilege service client {gc.BLUEPRINT_SERVICE_CLIENT_ID} "
                f"scopes={sorted(required)} and write a restricted token file outside the repository",
            )
            return
        if tools_exe is None or not Path(tools_exe).is_file():
            tools_exe = gc.REPO / "target" / "debug" / "tinsley-tools.exe"
        if not Path(tools_exe).is_file():
            self.check("blueprint_account_api_token", False, "tinsley-tools.exe not available to create service client")
            return

        def sql_lit(v: str) -> str:
            return "'" + v.replace("'", "''") + "'"

        def db_client(cid: str):
            if not cid or len(cid) > 64 or any(c not in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.-" for c in cid):
                return None
            try:
                return gc.psql_json(
                    sec, "superuser", db,
                    "SELECT json_build_object('client_id', client_id, 'token_hash', token_hash, "
                    "'scopes', scopes, 'disabled_at', disabled_at) "
                    f"FROM access.service_clients WHERE client_id = {sql_lit(cid)}",
                )
            except Exception:
                return None

        # 1) Reuse a valid restricted token file when it matches the DB row.
        existing = None
        if tok_path.is_file():
            try:
                existing = gc.load_blueprint_service_token(self.root)
            except gc.SafetyError as e:
                self.warn("existing Blueprint service token file ignored: " + self.scrub(e))
        if existing:
            cid = str(existing.get("client_id") or "")
            token = str(existing.get("token") or "")
            row = db_client(cid)
            tok_hash = hashlib.sha256(token.encode("utf-8")).hexdigest()
            scopes = set(row.get("scopes") or []) if isinstance(row, dict) else set()
            if (
                isinstance(row, dict)
                and row.get("disabled_at") is None
                and row.get("token_hash") == tok_hash
                and scopes == required
            ):
                restricted = gc.restrict_file(tok_path)
                self.report["blueprint_account_api"] = {
                    "configured": True,
                    "service_client_id": cid,
                    "scopes": sorted(scopes),
                    "token_file": str(tok_path),
                    "token_restricted": bool(restricted),
                }
                self.check(
                    "blueprint_account_api_token",
                    bool(restricted),
                    f"reusing least-privilege service client {cid} scopes={sorted(scopes)} (token value not shown)",
                )
                return

        # 2) Create a new service client; disable any unusable client with the
        # base id first so scopes never accumulate beyond least privilege.
        cid = gc.BLUEPRINT_SERVICE_CLIENT_ID
        if db_client(cid) is not None:
            try:
                gc.psql_value(
                    sec, "superuser", db,
                    f"UPDATE access.service_clients SET disabled_at = now() "
                    f"WHERE client_id = {sql_lit(cid)} AND disabled_at IS NULL RETURNING client_id",
                )
            except Exception:
                pass
            cid = f"{gc.BLUEPRINT_SERVICE_CLIENT_ID}-{gc.stamp_utc().replace('T', '-').replace('Z', '').lower()}"[:64]
        rc, doc, out, err = self._tools_run(
            tools_exe, sec,
            [
                "account", "service-client-create",
                "--client-id", cid,
                "--name", "G4 Blueprint admin UI (least privilege)",
                "--scopes", ",".join(gc.BLUEPRINT_SERVICE_SCOPES),
            ],
        )
        token = (doc or {}).get("token") if isinstance(doc, dict) else None
        if rc != 0 or not isinstance(token, str) or not token.startswith("tsvc_"):
            # Never echo tool output here: it could contain a token on success paths.
            self.check("blueprint_account_api_token", False, f"service-client-create failed rc={rc} (output redacted)")
            return
        self._extra_secrets = (token,)
        try:
            try:
                tok_path.parent.mkdir(parents=True, exist_ok=True)
                doc_out = {
                    "_note": (
                        "RESTRICTED: least-privilege loopback account-API service token for the Blueprint "
                        f"admin UI against isolated {db}. Outside the repository. Do not commit, paste or share."
                    ),
                    "created_utc": gc.iso_utc(),
                    "database": db,
                    "client_id": cid,
                    "name": "G4 Blueprint admin UI (least privilege)",
                    "scopes": sorted(required),
                    "token": token,
                    "token_used_for": "TINSLEY_SERVER_SERVICE_TOKEN (Blueprint -> server account API)",
                }
                tok_path.write_text(json.dumps(doc_out, indent=1) + "\n", encoding="utf-8")
            except OSError as e:
                self.check("blueprint_account_api_token", False, f"cannot write restricted token file: {e}")
                return
            restricted = gc.restrict_file(tok_path)
            row = db_client(cid)
            scopes_db = set((row or {}).get("scopes") or []) if isinstance(row, dict) else set()
            ok = (
                isinstance(row, dict)
                and row.get("disabled_at") is None
                and row.get("token_hash") == hashlib.sha256(token.encode("utf-8")).hexdigest()
                and scopes_db == required
                and bool(restricted)
            )
            if ok:
                self.report["blueprint_account_api"] = {
                    "configured": True,
                    "service_client_id": cid,
                    "scopes": sorted(scopes_db),
                    "token_file": str(tok_path),
                    "token_restricted": True,
                }
            self.check(
                "blueprint_account_api_token",
                ok,
                f"provisioned least-privilege service client {cid} scopes={sorted(required)} "
                f"token_file={tok_path} restricted={restricted} (token value not shown)",
            )
        finally:
            self._extra_secrets = ()

    # -- runtime / probe ---------------------------------------------------
    def _read_or_expected_runtime(self, bins, ports):
        rt_path = self.root / "runtime.json"
        try:
            rt_path = gc.validate_workspace_path(rt_path, self.root, what="runtime.json path")
        except gc.SafetyError as e:
            self.check("runtime_json_location", False, str(e))
            return {}
        rt = None
        if rt_path.is_file():
            try:
                rt = json.loads(rt_path.read_text(encoding="utf-8"))
            except Exception:
                rt = None
        if rt is None:
            # No usable runtime.json yet (first --prepare or dry-run).
            rt = {
                "schema_version": 1,
                "created_utc": gc.iso_utc(),
                "paths": gc.runtime_paths(self.root),
                "ports": ports,
                "database": gc.G4_DATABASE,
                "accounts": self.report.get("accounts") or [],
                "welcome_template": self.report.get("welcome_template"),
                "schema_version": (self.report.get("db_health") or {}).get("schema_version"),
            }
        if self._protected_account_ids:
            rt["protected_account_ids"] = list(self._protected_account_ids)
        if self.mode == "prepare":
            # Rewrite the non-secret runtime file for the freshly prepared layout.
            rt["updated_utc"] = gc.iso_utc()
            rt["paths"] = gc.runtime_paths(self.root)
            compat = self.report.get("client_compat") or {}
            rt.update({
                "ports": ports,
                "database": gc.G4_DATABASE,
                "repo_commit": self.report["repo"].get("head"),
                "repo_branch": self.report["repo"].get("branch"),
                "binaries": {
                    "source_bin_dir": self.report.get("_bin_dir"),
                    "hashes": (bins.get("chosen") or {}).get("hashes", {}),
                    "embedded_commits": (bins.get("chosen") or {}).get("embedded_commits", []),
                },
                "stage": self.report.get("stage_provenance"),
                "client_compat": {
                    "manifest_ver": compat.get("manifest_ver"),
                    "pak_keys": compat.get("pak_keys_valid"),
                    "client_version": (compat.get("saved_dir") or {}).get("client_version"),
                },
                "welcome_template": self.report.get("welcome_template"),
                "accounts": self.report.get("accounts") or rt.get("accounts") or [],
                "schema_version": (self.report.get("db_health") or {}).get("schema_version"),
                "evidence_dir": str(self.evidence),
                "secrets_file": str(Path(self.args.secrets_file).expanduser()),
            })
            acct = self.report.get("blueprint_account_api")
            if isinstance(acct, dict) and acct.get("configured"):
                rt["account_api"] = {
                    "configured": True,
                    "service_client_id": acct.get("service_client_id"),
                    "scopes": acct.get("scopes"),
                    "token_file": acct.get("token_file"),
                    "url_template": "http://127.0.0.1:{account_api}",
                    "note": "Blueprint starts with TINSLEY_SERVER_ACCOUNT_API_URL and TINSLEY_SERVER_SERVICE_TOKEN loaded from the restricted token_file; the token value is never printed.",
                }
            gc.write_json(rt_path, rt, root=self.root, what="runtime.json path")
            self.report["artifacts"]["runtime_json"] = str(rt_path)
            self.report["artifacts"]["stage"] = str(self.root / "stage")
            self.report["artifacts"]["credentials_file"] = str(self.root / "secrets" / "g4-accounts.json")
            if isinstance(acct, dict) and acct.get("token_file"):
                self.report["artifacts"]["blueprint_service_token_file"] = acct.get("token_file")
            return rt
        return rt

    def _probe(self, rt, sec) -> None:
        bin_dir = Path(rt["paths"]["bin"])
        server = bin_dir / "tinsley-server.exe"
        tools = bin_dir / "tinsley-tools.exe"
        ports = rt["ports"]
        creds_path = Path(rt["paths"]["credentials"])
        if not server.is_file() or not tools.is_file():
            self.check("probe_binaries", False, "staged server/tools binary missing")
            return
        if not creds_path.is_file():
            self.check("probe_accounts", False, "credential file missing; cannot run gate login probe")
            return
        creds = json.loads(creds_path.read_text(encoding="utf-8")).get("accounts") or []
        by_label = {a["label"]: a for a in creds}
        probe_label = getattr(self.args, "probe_label", "primary") or "primary"
        refusal_label = getattr(self.args, "refusal_label", "secondary") or "secondary"
        primary = by_label.get(probe_label)
        secondary = by_label.get(refusal_label)
        if secondary is primary:
            secondary = None
        if not primary:
            self.check("probe_accounts", False, f"no {probe_label} account registered")
            return

        stamp = gc.stamp_utc()
        log_path = self.evidence / f"probe-server-{stamp}.log"
        try:
            log_path = gc.validate_workspace_path(
                log_path, self.root, allowed_roots=[self.evidence], what="probe log path",
            )
        except gc.SafetyError as e:
            self.check("probe_log_path", False, str(e))
            return
        try:
            protected_ids = gc.server_protected_account_ids(rt=rt, required=True)
        except gc.SafetyError as e:
            self.check("probe_protected_account_ids", False, str(e))
            return
        self.evidence.mkdir(parents=True, exist_ok=True)
        env = gc.clean_env({
            "TINSLEY_STORAGE_MODE": "postgres",
            "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
            "TINSLEY_DATABASE_URL": gc.role_url(sec, "server", rt["database"]),
            "TINSLEY_DATA_DIR": rt["paths"]["data"],
            "TINSLEY_GATE_HOST": "127.0.0.1",
            "TINSLEY_PUBLIC_HOST": "127.0.0.1",
            "TINSLEY_HTTP_HOST": "127.0.0.1",
            "TINSLEY_GATE_PORT": ports["ps_gate"],
            "TINSLEY_PUBLIC_GATE_PORT": ports["recorder"],
            "TINSLEY_HTTP_PORT": ports["ps_http"],
            "TINSLEY_ACCOUNT_API_PORT": ports["account_api"],
            "TINSLEY_ACCOUNT_API_HOST": "127.0.0.1",
            "TINSLEY_SECOND_LOGIN_POLICY": "takeover",
            "TINSLEY_LEASE_SECS": "120",
            gc.SERVER_PROTECTED_ACCOUNT_IDS_ENV: gc.protected_account_ids_env_value(protected_ids),
            "RUST_LOG": "info",
        })
        probe = {"log": str(log_path), "ok": False, "steps": {}}
        self.report["probe"] = probe
        flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        logf = open(log_path, "w", encoding="utf-8", errors="replace")
        proc = None
        try:
            proc = subprocess.Popen([str(server)], cwd=str(gc.REPO), env=env, stdout=logf, stderr=subprocess.STDOUT, creationflags=flags)
            listen_ports = (ports["ps_gate"], ports["ps_http"], ports["account_api"])
            if not _wait_listen(listen_ports, proc=proc, timeout=45):
                detail = "probe server did not listen on gate/http/account-api"
                if proc.poll() is not None:
                    detail = f"probe server exited rc={proc.returncode}: " + self.scrub(_read_tail(log_path, 500))
                self.check("probe_server_started", False, detail)
                return
            self.check("probe_server_started", True, f"DB-mode server listening on gate={ports['ps_gate']} http={ports['ps_http']} api={ports['account_api']}")

            # HTTP directory must advertise the client-facing recorder port.
            adv = None
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{ports['ps_http']}/server_info", timeout=5) as resp:
                    adv = json.loads(resp.read().decode("utf-8", errors="replace"))
            except Exception as e:
                adv = None
                self.check("probe_http_advertise", False, f"cannot query /server_info: {e}")
            if adv is not None:
                recs = adv.get("server_info") if isinstance(adv, dict) else None
                adv_ports = []
                for rec in (recs or []):
                    if isinstance(rec.get("addr"), dict):
                        adv_ports.append(rec["addr"].get("port"))
                    for a in rec.get("addrs") or []:
                        if isinstance(a, dict):
                            adv_ports.append(a.get("port"))
                adv_ok = bool(adv_ports) and all(p == ports["recorder"] for p in adv_ports) and ports["ps_gate"] not in adv_ports
                self.check("probe_http_advertise", adv_ok,
                           f"server_info advertises gate ports {adv_ports} (recorder expected {ports['recorder']})")

            # acct 1: correct password must be accepted
            rc, j, out, err = self._tools_run(
                tools, sec,
                ["account", "auth-smoke", "--host", "127.0.0.1", "--port", str(ports["ps_gate"]), "--username", primary["username"]],
                password=primary["password"],
            )
            accepted = bool(j and j.get("accepted") is True and j.get("result") == 0 and j.get("role_id") == primary["role_id"])
            probe["steps"]["login_primary"] = {
                "rc": rc, "accepted": bool(j and j.get("accepted")), "result": (j or {}).get("result"),
                "role_id_matches": bool(j and j.get("role_id") == primary["role_id"]),
            }
            self.check("probe_login_primary", accepted, f"accepted={probe['steps']['login_primary']['accepted']} result={probe['steps']['login_primary']['result']} role_id_matches={probe['steps']['login_primary']['role_id_matches']}")

            # acct 2: wrong password must be refused with the generic DB refusal
            if secondary:
                refused = False
                detail = "no secondary account registered"
                wrong_pw = "Wrong-" + "".join(pysecrets.choice(PASSWORD_CHARS) for _ in range(16))
                self._extra_secrets = (wrong_pw,)
                rc2, j2, out2, err2 = self._tools_run(
                    tools, sec,
                    ["account", "auth-smoke", "--host", "127.0.0.1", "--port", str(ports["ps_gate"]), "--username", secondary["username"]],
                    password=wrong_pw,
                )
                self._extra_secrets = ()
                if isinstance(j2, dict):
                    refused = j2.get("accepted") is False and j2.get("result") not in (None, 0)
                    detail = f"accepted={j2.get('accepted')} result={j2.get('result')}"
                probe["steps"]["refusal_secondary"] = {"rc": rc2, **(({"accepted": j2.get("accepted"), "result": j2.get("result")} if isinstance(j2, dict) else {"detail": "no json"}))}
                self.check("probe_login_refusal", refused, detail)
            else:
                self.skip("probe_login_refusal", "no secondary account registered")

            # DB truth after the logins
            db = rt["database"]
            welcome_rev = (rt.get("welcome_template") or {}).get("revision")
            try:
                aid = gc.validate_uuid(primary["account_id"], "primary account id")
                rev = int(gc.psql_value(sec, "superuser", db, f"SELECT state_rev FROM game.accounts WHERE account_id = '{aid}'"))
                sess = gc.psql_value(sec, "superuser", db, f"SELECT COALESCE(string_agg(state || ':' || revision_seen, ','), '') FROM ops.account_sessions WHERE account_id = '{aid}'")
                wrows = gc.psql_json(
                    sec, "superuser", db,
                    "SELECT COALESCE(json_agg(json_build_object('mail_id', mail_id, 'mode', mode, "
                    "'revision', template_revision, 'subject', subject, 'delivered', delivered_at IS NOT NULL) "
                    f"ORDER BY mail_id), '[]'::json) FROM game.welcome_deliveries WHERE account_id = '{aid}'",
                ) or []
                mail_rows = gc.psql_value(
                    sec, "superuser", db,
                    f"SELECT count(*) FROM game.account_mail WHERE account_id = '{aid}'",
                )
                instances = int(gc.psql_value(sec, "superuser", db, "SELECT count(*) FROM ops.server_instances WHERE process_kind = 'server'"))
                probe["db"] = {
                    "state_rev": rev, "account_sessions": sess, "welcome_deliveries": wrows,
                    "account_mail_rows": int(mail_rows or 0), "server_instances": instances,
                }
            except Exception as e:
                probe["db"] = {"error": self.scrub(e)}
                self.warn("probe DB verification failed: " + self.scrub(e))

            log_txt = _read_tail(log_path, 200_000)
            secret_vals = gc.secret_values(sec, [primary["password"]] + ([secondary["password"]] if secondary else []))
            leaked = [v for v in secret_vals if v and v in log_txt]
            db_mode_line = "G2 database account mode active" in log_txt
            probe["steps"]["log"] = {"secret_values_present": bool(leaked), "db_mode_line": db_mode_line}
            self.check("probe_log_secrets_clean", not leaked, "server log contains no account or database secrets")
            self.check("probe_db_mode_log", db_mode_line, "server log shows G2 database account mode active")
            pdb = probe.get("db") or {}
            self.check(
                "probe_db_state",
                bool(pdb and not pdb.get("error") and pdb.get("state_rev") is not None),
                f"state_rev={pdb.get('state_rev')} sessions={pdb.get('account_sessions')} "
                f"welcome_rows={len(pdb.get('welcome_deliveries') or [])} instances={pdb.get('server_instances')}",
            )
            wrows = pdb.get("welcome_deliveries") or []
            w_ok = bool(wrows) and any(
                w.get("mode") == "automatic"
                and w.get("delivered") is True
                and (str(w.get("revision")) == str(welcome_rev) if welcome_rev else True)
                for w in wrows
            )
            self.check(
                "probe_welcome_delivery", w_ok,
                "welcome entitlement present/delivered for primary: "
                + (", ".join(f"mail={w.get('mail_id')} rev={w.get('revision')} delivered={w.get('delivered')}" for w in wrows) or "none"),
            )
            sess_txt = str(pdb.get("account_sessions") or "")
            s_ok = bool(sess_txt) and any(part.split(":", 1)[0] in ("active", "released") for part in sess_txt.split(","))
            self.check("probe_session_lease", s_ok, f"ops.account_sessions for primary: {sess_txt or 'none'}")
            probe["ok"] = all(
                c["ok"] for c in self.report["checks"]
                if c["name"] in {
                    "probe_server_started", "probe_http_advertise", "probe_login_primary", "probe_login_refusal",
                    "probe_log_secrets_clean", "probe_db_mode_log", "probe_db_state",
                    "probe_welcome_delivery", "probe_session_lease",
                }
            )
        finally:
            if proc is not None:
                _terminate(proc)
            logf.close()
            deadline = time.time() + 8
            while time.time() < deadline and any(gc.port_in_use(p) for p in (ports["ps_gate"], ports["ps_http"], ports["account_api"])):
                time.sleep(0.25)
            if any(gc.port_in_use(p) for p in (ports["ps_gate"], ports["ps_http"], ports["account_api"])):
                self.warn("probe server ports still show listeners after stop")

    # -- finish ------------------------------------------------------------
    def _finish(self, rt, bins, ports) -> None:
        rep = self.report
        rep.pop("_bin_dir", None)
        rep.pop("_ports", None)
        rep.pop("_db_usable", None)
        rep["ok"] = not rep["blockers"]
        rep["ports"] = ports
        rep["paths"] = gc.runtime_paths(self.root) if not rep.get("artifacts", {}).get("runtime_json") else rt.get("paths", gc.runtime_paths(self.root))
        rep["binaries"] = {
            "chosen": (bins.get("chosen") or {}).get("dir"),
            "probes": [
                {"dir": p["dir"], "ok": p["ok"], "reasons": p.get("reasons", []), "embedded_commits": p.get("embedded_commits", [])}
                for p in bins.get("probes", [])
            ],
        }
        rep["ready_for_client_launch"] = bool(rep["ok"] and self.mode == "prepare")
        if self.mode == "prepare":
            rep["remaining_before_final_acceptance"].insert(
                0,
                "Owner/player must run the real-client checklist through the recorder and return the evidence bundle; "
                "the preparation probe only verifies gate login/refusal in DB mode.",
            )
            if not (rep.get("artifacts") or {}).get("runtime_json"):
                rep["ready_for_client_launch"] = False
        self._write_evidence()
        self._print()

    def _write_evidence(self) -> None:
        rep = self.report
        # Validate every requested output path before creating any directory
        # or opening any file (including on failure paths).
        json_target = None
        if self.args.json_out:
            json_path = Path(self.args.json_out)
            json_issues = gc.workspace_path_issues(
                json_path, self.root, allowed_roots=[self.evidence],
                what="JSON report output path",
            )
            if json_issues:
                self.warn(
                    "could not write JSON report output: unsafe output path: "
                    + "; ".join(gc._dedupe(json_issues))
                )
            else:
                json_target = json_path
        evidence_writes = None
        if not self.args.no_evidence:
            stamp = gc.stamp_utc()
            hist = self.evidence / "history"
            hist_file = hist / f"{self.mode}-{stamp}.json"
            latest = self.evidence / "readiness-latest.json"
            issues = list(gc.evidence_dir_issues(self.evidence))
            if not issues:
                for p in (hist_file, latest):
                    issues.extend(gc.workspace_path_issues(
                        p, self.root, allowed_roots=[self.evidence],
                        what="evidence report path",
                    ))
            issues = gc._dedupe(issues)
            if issues:
                self.warn(
                    "could not write evidence report: unsafe evidence path: "
                    + "; ".join(issues)
                )
            else:
                evidence_writes = (hist, hist_file, latest)
        if json_target is not None:
            try:
                gc.write_json(
                    json_target, rep, root=self.root,
                    allowed_roots=[self.evidence], what="JSON report output path",
                )
            except (OSError, gc.SafetyError) as e:
                self.warn(f"could not write JSON report output: {e}")
        if self.args.no_evidence or evidence_writes is None:
            return
        hist, hist_file, latest = evidence_writes
        try:
            self.evidence.mkdir(parents=True, exist_ok=True)
            hist.mkdir(parents=True, exist_ok=True)
            rep["artifacts"]["evidence_report"] = str(latest)
            gc.write_json(
                hist_file, rep, root=self.root,
                allowed_roots=[self.evidence], what="evidence report path",
            )
            gc.write_json(
                latest, rep, root=self.root,
                allowed_roots=[self.evidence], what="evidence report path",
            )
        except (OSError, gc.SafetyError) as e:
            self.warn(f"could not write evidence report: {e}")

    def _print(self) -> None:
        rep = self.report
        print(f"G4 REAL-CLIENT PREPARE ({self.mode})")
        for c in rep["checks"]:
            tag = "SKIP" if c.get("skipped") else ("PASS" if c["ok"] else "FAIL")
            print(f"{tag} {c['name']}" + (f": {c['detail']}" if c["detail"] else ""))
        for w in rep["warnings"]:
            print(f"WARN {w}")
        print("")
        print(f"READINESS: {'READY (environment prepared)' if (rep['ok'] and self.mode == 'prepare') else ('READY (plan valid; nothing created)' if rep['ok'] else 'NOT READY')}  ready_for_client_launch={rep['ready_for_client_launch']}")
        if rep["blockers"]:
            print("BLOCKERS:")
            for b in rep["blockers"]:
                print(" - " + b)
        print(f"runtime_root: {self.root}")
        print(f"stage: {self.root / 'stage'}")
        print(f"database: {gc.G4_DATABASE} (dedicated disposable)")
        print(f"ports: {rep['ports']}")
        if rep.get("accounts"):
            print("accounts (passwords only in restricted file): " + ", ".join(
                f"{a['label']}={a['username']}/{a['account_id']}" for a in rep["accounts"]))
        arts = rep.get("artifacts") or {}
        for key in ("runtime_json", "credentials_file", "evidence_report"):
            if arts.get(key):
                print(f"{key}: {arts[key]}")
        if rep["remaining_before_final_acceptance"]:
            print("REMAINING BEFORE FINAL ACCEPTANCE:")
            for item in rep["remaining_before_final_acceptance"]:
                print(" - " + item)


def build_parser():
    ap = argparse.ArgumentParser(
        prog="prepare_g4_realclient.py",
        description="Dry-run or prepare the isolated G4 real-client acceptance environment.",
    )
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="inspect only (default)")
    mode.add_argument("--prepare", action="store_true", help="create stage/database/accounts and run the gate probe")
    ap.add_argument("--root", default=str(gc.DEFAULT_ROOT), help="isolated runtime root (default $HOME/tinsley-dev/g4-realclient)")
    ap.add_argument("--evidence-dir", default=str(gc.DEFAULT_EVIDENCE), help="safe evidence directory outside the repo")
    ap.add_argument("--secrets-file", default=str(gc.DEFAULT_SECRETS), help="local dev secrets JSON (never printed)")
    ap.add_argument("--account-count", type=int, default=DEFAULT_ACCOUNT_COUNT,
                    help="disposable accounts to register (1..4; default 2: primary+secondary)")
    ap.add_argument("--skip-probe", action="store_true", help="skip the short DB-mode gate login probe in --prepare")
    ap.add_argument("--probe-label", default="primary",
                    help="credential label for the positive login/welcome probe (default primary; use a disposable account to avoid touching the owner account)")
    ap.add_argument("--refusal-label", default="secondary",
                    help="credential label for the wrong-password refusal probe (default secondary)")
    ap.add_argument("--json-out", default=None, help="also write the readiness report JSON here")
    ap.add_argument("--no-evidence", action="store_true", help="do not write the evidence report")
    return ap


def main(argv=None) -> int:
    args = build_parser().parse_args(argv)
    return Prep(args).run()


if __name__ == "__main__":
    sys.exit(main())

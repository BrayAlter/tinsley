#!/usr/bin/env python3
"""Operate the prepared G4 real-client environment (servers never the game).

Commands:
  record    automated session: start (baseline snapshot + PS/recorder +
            detached collector with periodic DB checkpoints), status, stop
            (final snapshot + stop + diff/analyze bundle)
  start     launch the DB-mode PS (tinsley-server) on the internal gate and the
            MITM recorder on the client-facing gate/HTTP ports, then run
            recording_preflight --mode prestart
  status    show processes, ports, logs and captures
  stop      stop only the PIDs recorded by start (verified executable path)
  snapshot  read-only PostgreSQL snapshot (revisions, documents incl. content,
            account_operations, quests/achievements/bag/wallet/mail, table
            counts, Blueprint admin+local audit) for the disposable test accounts
  diff      diff two snapshots (documents, operations, quests, achievements,
            bag/wallet/mail, revisions, Blueprint audit)
  preflight run recording_preflight (prestart or live path check)
  blueprint start/stop/status the Blueprint DB-mode admin UI
  analyze   bundle one or more recorded runs: redacted capture/log copies,
            timeline/gameplay reports, reconstruction report (requests,
            state/quest/reward transitions, restart/reconnect segmentation),
            DB snapshot diff, Blueprint audit snapshot and secret-leak checks
  credentials show disposable account username or copy password to clipboard
            without printing it

No passwords are printed. Credentials are read from the restricted file under
the runtime root (outside the repository).
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import g4_common as gc  # noqa: E402
import g4_session as gs  # noqa: E402

UUID_RE = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")


def _state_path(root) -> Path:
    return Path(root) / "run" / "current.json"


def _read_state(root):
    p = _state_path(root)
    if not p.is_file():
        return None
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        return None


def _terminate_pid(pid: int, expected_exe: Path) -> str:
    img = gc.pid_image(pid)
    if img is None:
        return "not-running"
    if not gc.same_path(img, expected_exe):
        return f"skipped-foreign({img})"
    subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True, text=True, timeout=30)
    deadline = time.time() + 8
    while time.time() < deadline:
        if not gc.pid_alive(pid):
            return "stopped"
        time.sleep(0.25)
    return "still-running"


def _wait_ports(ports, proc=None, timeout=45.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc is not None and proc.poll() is not None:
            return False
        if all(gc.port_in_use(p) for p in ports):
            return True
        time.sleep(0.25)
    return False


def _tail(path: Path, limit=1200) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")[-limit:]
    except OSError:
        return ""


def _load_all(root):
    rt = gc.load_runtime(root)
    sec = gc.load_secrets(rt.get("secrets_file") or gc.DEFAULT_SECRETS)
    creds = gc.load_credentials(rt) if Path(rt["paths"]["credentials"]).is_file() else {"accounts": []}
    return rt, sec, creds


def _evidence_roots(rt, extra=None) -> list[str]:
    """Additional authorized output roots (evidence dirs) for workspace checks."""
    roots = []
    for val in ((rt or {}).get("evidence_dir"), extra, gc.DEFAULT_EVIDENCE):
        if isinstance(val, str) and val.strip() and val not in roots:
            roots.append(val)
    return roots


def _resolve_start_saved_dir(args):
    """Resolve + validate the patched private client Saved dir before start.

    Falls back to PS_SAVED_ENV / ps_saved_dir in the trusted local config so
    the existing untracked local workflow works without repeating CLI paths.
    Returns ``(Path|None, issues, rc)``; rc is 0 on success.
    """
    saved_value = getattr(args, "saved_dir", None)
    if not saved_value:
        try:
            configured_saved = gc.ps_saved_dir()
        except gc.SafetyError:
            configured_saved = None
        if configured_saved is not None:
            saved_value = str(configured_saved)
    if not saved_value:
        print("--saved-dir is required: the DB-mode PS refuses to serve the manifest without TINSLEY_SAVED_DIR")
        print(
            "pass the patched private client Saved dir or configure "
            f"{gc.PS_SAVED_ENV}/ps_saved_dir in {gc.local_config_path()}"
        )
        return None, [], 2
    saved = Path(saved_value).expanduser()
    issues = gc.saved_dir_issues(saved)
    if not saved.is_dir():
        issues.append(f"saved dir does not exist: {saved}")
    else:
        for rel in ("Version/Version.txt", "PersistentDownloadDir/Paks"):
            if not (saved / rel).exists():
                issues.append(f"saved dir missing {rel}: {saved}")
    if issues:
        print("refusing saved dir:")
        for i in issues:
            print(" - " + i)
        return None, issues, 2
    return saved, [], 0


def _start_protected_ids(rt) -> list[str] | None:
    """Fail-closed loader for the authoritative server protected account ids."""
    try:
        return gc.server_protected_account_ids(rt=rt, required=True)
    except gc.SafetyError as e:
        print(f"refusing to start fail-closed: {e}")
        return None


# ---------------------------------------------------------------------------
# start / stop / status
# ---------------------------------------------------------------------------

def cmd_start(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    protected_ids = _start_protected_ids(rt)
    if protected_ids is None:
        return 2
    paths = rt["paths"]
    ports = rt["ports"]
    state = _read_state(root)
    if state and any(isinstance(p, int) and gc.pid_alive(p) for p in (state.get("pids") or {}).values()):
        print("already running: run `g4_realclient.py stop` first")
        print(f"current run: {state.get('run_id')} pids={state.get('pids')}")
        return 1

    # saved dir: required/configurable, must be the patched private client, never official
    saved, _saved_issues, saved_rc = _resolve_start_saved_dir(args)
    if saved_rc:
        return saved_rc

    busy = {k: gc.listen_map(p) for k, p in ports.items() if gc.port_in_use(p)}
    if busy:
        print("refusing to start: ports already in use (not killing foreign processes):")
        for k, v in busy.items():
            print(f" - {k} port {ports[k]}: {v or 'in use'}")
        return 1
    port_issues = gc.ports_issues(ports)
    if port_issues:
        print("refusing to start: invalid runtime port map: " + "; ".join(port_issues))
        return 2
    if not (1 <= int(args.lease_secs) <= 86400):
        print("refusing to start: --lease-secs must be in 1..=86400")
        return 2

    server = Path(paths["bin"]) / "tinsley-server.exe"
    if not server.is_file():
        print(f"staged server binary missing: {server}")
        return 2
    run_id = gc.stamp_utc()
    run_dir = Path(paths["root"]) / "logs" / f"run-{run_id}"
    try:
        run_dir = gc.validate_workspace_path(run_dir, root, what="run log directory")
    except gc.SafetyError as e:
        print(f"refusing to start: {e}")
        return 2
    run_dir.mkdir(parents=True, exist_ok=True)
    ps_log = run_dir / "ps.log"
    rec_log = run_dir / "recorder.log"

    base = {
        "TINSLEY_DATA_DIR": paths["data"],
        "TINSLEY_GATE_HOST": "127.0.0.1",
        "TINSLEY_PUBLIC_HOST": "127.0.0.1",
        "TINSLEY_HTTP_HOST": "127.0.0.1",
        gc.SERVER_PROTECTED_ACCOUNT_IDS_ENV: gc.protected_account_ids_env_value(protected_ids),
        "RUST_LOG": "info",
    }
    ps_env = gc.clean_env({
        **base,
        "TINSLEY_STORAGE_MODE": "postgres",
        "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
        "TINSLEY_DATABASE_URL": gc.role_url(sec, "server", rt["database"]),
        "TINSLEY_SAVED_DIR": str(saved),
        "TINSLEY_GATE_PORT": str(ports["ps_gate"]),
        "TINSLEY_PUBLIC_GATE_PORT": str(ports["recorder"]),
        "TINSLEY_HTTP_PORT": str(ports["ps_http"]),
        "TINSLEY_ACCOUNT_API_PORT": str(ports["account_api"]),
        "TINSLEY_ACCOUNT_API_HOST": "127.0.0.1",
        "TINSLEY_SECOND_LOGIN_POLICY": args.second_login_policy,
        "TINSLEY_LEASE_SECS": str(args.lease_secs),
    })
    rec_env = gc.clean_env({
        **base,
        "TINSLEY_GATE_FORWARD": f"127.0.0.1:{ports['ps_gate']}",
        "TINSLEY_GATE_PORT": str(ports["recorder"]),
        "TINSLEY_HTTP_PORT": str(ports["recorder_http"]),
    })

    flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    ps_f = open(ps_log, "w", encoding="utf-8", errors="replace")
    rec_f = open(rec_log, "w", encoding="utf-8", errors="replace")
    ps_proc = rec_proc = None
    started_ok = False
    try:
        ps_proc = subprocess.Popen([str(server)], cwd=str(gc.REPO), env=ps_env, stdout=ps_f, stderr=subprocess.STDOUT, creationflags=flags)
        if not _wait_ports((ports["ps_gate"], ports["ps_http"], ports["account_api"]), proc=ps_proc, timeout=45):
            print("PS server failed to start:")
            print(gc.redact(_tail(ps_log), sec)[-800:])
            return 1
        rec_proc = subprocess.Popen([str(server)], cwd=str(gc.REPO), env=rec_env, stdout=rec_f, stderr=subprocess.STDOUT, creationflags=flags)
        if not _wait_ports((ports["recorder"], ports["recorder_http"]), proc=rec_proc, timeout=45):
            print("recorder failed to start:")
            print(gc.redact(_tail(rec_log), sec)[-800:])
            return 1
        state_doc = {
            "schema_version": 1,
            "run_id": run_id,
            "started_utc": gc.iso_utc(),
            "started_epoch": time.time(),
            "pids": {"ps": ps_proc.pid, "recorder": rec_proc.pid},
            "executables": {"ps": str(server), "recorder": str(server)},
            "ports": ports,
            "run_dir": str(run_dir),
            "logs": {"ps": str(ps_log), "recorder": str(rec_log)},
            "saved_dir": str(saved),
            "database": rt["database"],
            "second_login_policy": args.second_login_policy,
            "lease_secs": args.lease_secs,
        }
        gc.write_json(_state_path(root), state_doc, root=root, what="runtime state")

        if not args.skip_preflight:
            cmd = [
                sys.executable, str(gc.CAPTURE_DIR / "recording_preflight.py"), "--mode", "prestart",
                "--ps-http-port", str(ports["ps_http"]), "--ps-gate-port", str(ports["ps_gate"]),
                "--recorder-port", str(ports["recorder"]), "--recorder-http-port", str(ports["recorder_http"]),
                "--recorder-log", str(rec_log), "--server-log", str(ps_log),
                "--data-dir", paths["data"],
            ]
            r = subprocess.run(cmd, cwd=str(gc.REPO), capture_output=True, text=True, timeout=120)
            out = gc.redact(((r.stdout or "") + (r.stderr or "")).strip(), sec)
            print(out[-1500:])
            if r.returncode != 0 or "PRESTART PASS" not in out:
                print("recording preflight failed; stopping servers")
                stop_notes = {
                    "ps": _terminate_pid(ps_proc.pid, server),
                    "recorder": _terminate_pid(rec_proc.pid, server),
                }
                state_doc["stopped_utc"] = gc.iso_utc()
                state_doc["stop_results"] = stop_notes
                gc.write_json(_state_path(root), state_doc, root=root, what="runtime state")
                print(f"stop run_id={run_id}: {stop_notes}")
                return 1

        started_ok = True
        print("")
        print(f"G4 real-client environment started  run_id={run_id}")
        print(f"  database: {rt['database']} (dedicated disposable, DB mode)")
        print(f"  http bootstrap (patched client): http://127.0.0.1:{ports['ps_http']}/query_client_url")
        print(f"  client-facing recorder gate: 127.0.0.1:{ports['recorder']}  (PS internal gate {ports['ps_gate']})")
        print(f"  recorder HTTP mirror: 127.0.0.1:{ports['recorder_http']}  (clients use the PS HTTP port only)")
        print(f"  account API (loopback only): 127.0.0.1:{ports['account_api']}")
        print(f"  second login policy: {args.second_login_policy}  lease_secs={args.lease_secs}")
        print(f"  saved dir (TINSLEY_SAVED_DIR): {saved}")
        print(f"  logs: {ps_log}")
        print(f"        {rec_log}")
        print(f"  captures: {Path(paths['data']) / 'logs' / 'mitm-*.log'}")
        print("  accounts (passwords only in the restricted credentials file):")
        for a in creds.get("accounts", []):
            print(f"    - {a['label']}: username={a['username']} account_id={a['account_id']}")
        print(f"  credentials: {rt['paths']['credentials']}")
        print("")
        print("Next: snapshot --label 01-before-login, then launch the patched private client (NOT the official launcher).")
        return 0
    finally:
        ps_f.close()
        rec_f.close()
        if not started_ok:
            # Never leave half-started servers behind on any failure path.
            for proc in (rec_proc, ps_proc):
                if proc is not None and proc.poll() is None:
                    try:
                        _terminate_pid(proc.pid, server)
                    except Exception:
                        pass


def cmd_stop(args) -> int:
    root = Path(args.root).expanduser()
    rt = gc.load_runtime(root)
    state = _read_state(root)
    if not state:
        print("no current run recorded; nothing to stop")
        return 0
    server = Path(rt["paths"]["bin"]) / "tinsley-server.exe"
    notes = {}
    for role in ("ps", "recorder"):
        pid = (state.get("pids") or {}).get(role)
        if isinstance(pid, int):
            notes[role] = _terminate_pid(pid, server)
    state["stopped_utc"] = gc.iso_utc()
    state["stop_results"] = notes
    gc.write_json(_state_path(root), state, root=root, what="runtime state")
    print(f"stop run_id={state.get('run_id')}: {notes}")
    left = [k for k, p in (state.get("ports") or {}).items() if gc.port_in_use(p)]
    if left:
        print(f"warning: ports still listening after stop: {left}")
        return 1
    return 0


def cmd_status(args) -> int:
    root = Path(args.root).expanduser()
    rt = gc.load_runtime(root)
    state = _read_state(root)
    server = Path(rt["paths"]["bin"]) / "tinsley-server.exe"
    print(f"runtime root: {root}")
    print(f"database: {rt.get('database')}  stage: {rt['paths']['stage']}")
    if not state:
        print("state: not started (no run/current.json)")
    else:
        alive = {}
        for role, pid in (state.get("pids") or {}).items():
            img = gc.pid_image(pid) if isinstance(pid, int) else None
            alive[role] = {"pid": pid, "alive": img is not None, "ours": bool(img and gc.same_path(img, server))}
        print(f"run_id: {state.get('run_id')}  started: {state.get('started_utc')}  stopped: {state.get('stopped_utc')}")
        for role, info in alive.items():
            print(f"  {role}: pid={info['pid']} alive={info['alive']} ours={info['ours']}")
        print("  listeners: " + ", ".join(
            f"{k}:{v}={'up' if gc.port_in_use(v) else 'down'}" for k, v in (state.get("ports") or {}).items()))
        print(f"  logs: {state.get('run_dir')}")
    mitm = sorted((Path(rt["paths"]["data"]) / "logs").glob("mitm-*.log"), key=lambda p: p.stat().st_mtime) \
        if (Path(rt["paths"]["data"]) / "logs").is_dir() else []
    print(f"mitm captures: {len(mitm)}")
    for p in mitm[-10:]:
        print(f"  {p.name} {p.stat().st_size} bytes  mtime={time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(p.stat().st_mtime))}")
    snaps = sorted((Path(rt["paths"]["snapshots"])).glob("*.json")) if Path(rt["paths"]["snapshots"]).is_dir() else []
    print(f"snapshots: {len(snaps)}" + ((" (" + ", ".join(s.stem for s in snaps[-8:]) + ")") if snaps else ""))
    return 0


# ---------------------------------------------------------------------------
# snapshots
# ---------------------------------------------------------------------------

TABLES = (
    "bag_items", "wallets", "characters", "account_roster", "unique_items",
    "account_claims", "account_mail", "welcome_deliveries", "wallet_legacy",
    "character_levels", "team_state", "team_members", "quest_states",
    "quest_accepted", "quest_completions", "achievement_state", "account_operations",
    "account_snapshots", "account_identities",
)
TS_FMT = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'"
BLUEPRINT_AUDIT_LIMIT = 1000
LOCAL_AUDIT_LIMIT = 500
ACCOUNT_OPERATION_LIMIT = 1000


def _aid(value: str) -> str:
    return gc.validate_uuid(value, "account id")


def _ts(col: str) -> str:
    return f"to_char({col} AT TIME ZONE 'UTC', {TS_FMT})"


def snapshot_blueprint_audit(sec, database: str, rt: dict, limit: int = BLUEPRINT_AUDIT_LIMIT) -> dict:
    """Read-only snapshot of Blueprint/admin action logs (DB admin.audit_log +
    Blueprint local audit.jsonl). Values are redacted by the snapshot writer."""
    import hashlib as _hashlib
    out = {
        "admin_audit_log": {"total_rows": None, "max_id": None, "entries": [], "error": None},
        "admin_state": {},
        "local_audit": {"present": False, "path": None, "lines": 0, "entries": []},
        "digest": None,
    }
    try:
        sql = (
            "WITH recent AS (SELECT * FROM admin.audit_log ORDER BY id DESC LIMIT %d) "
            "SELECT json_build_object("
            "'total_rows', (SELECT count(*) FROM admin.audit_log), "
            "'max_id', (SELECT COALESCE(max(id), 0) FROM admin.audit_log), "
            "'entries', COALESCE((SELECT json_agg(row_to_json(r) ORDER BY r.id) FROM ("
            "SELECT id, %s AS ts_utc, actor, actor_kind, role, action, target, result, detail, "
            "correlation_id, prev_hash, row_hash FROM recent ORDER BY id) r), '[]'::json))"
        ) % (int(limit), _ts("ts"))
        doc = gc.psql_json(sec, "superuser", database, sql) or {}
        out["admin_audit_log"] = {
            "total_rows": doc.get("total_rows"),
            "max_id": doc.get("max_id"),
            "entries": doc.get("entries") or [],
            "error": None,
        }
    except Exception as e:
        out["admin_audit_log"]["error"] = gc.redact(str(e)[:300], sec)
    try:
        st = gc.psql_json(
            sec, "superuser", database,
            "SELECT json_build_object("
            "'welcome', COALESCE((SELECT row_to_json(w) FROM ("
            "SELECT enabled, active_revision, updated_by, %s AS updated_at FROM admin.welcome_active) w), 'null'::json), "
            "'welcome_revisions', (SELECT count(*) FROM admin.welcome_template_revisions), "
            "'reward_policy_revisions', (SELECT count(*) FROM admin.reward_policy_versions), "
            "'economy_profiles', (SELECT count(*) FROM admin.economy_profiles), "
            "'admin_mail_messages', (SELECT count(*) FROM admin.mail_messages), "
            "'admin_mail_recipients', (SELECT count(*) FROM admin.mail_recipients))" % _ts("updated_at"),
        )
        out["admin_state"] = st or {}
    except Exception as e:
        out["admin_state"] = {"error": gc.redact(str(e)[:300], sec)}

    data_dir = Path((rt.get("paths") or {}).get("data") or "")
    local = {"present": False, "path": None, "lines": 0, "entries": []}
    if str(data_dir) and data_dir.is_dir():
        for cand in (data_dir / "blueprint" / "audit.jsonl", data_dir / "blueprint" / "audit.log"):
            if cand.is_file():
                try:
                    lines = cand.read_text(encoding="utf-8", errors="replace").splitlines()
                except OSError:
                    lines = []
                entries = []
                for line in lines[-int(LOCAL_AUDIT_LIMIT):]:
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        entries.append(json.loads(line))
                    except Exception:
                        entries.append({"raw": line[:400]})
                local = {"present": True, "path": str(cand), "lines": len(lines), "entries": entries}
                break
    out["local_audit"] = local
    h = _hashlib.sha256()
    h.update(json.dumps(out["admin_audit_log"].get("entries") or [], sort_keys=True, default=str).encode())
    h.update(json.dumps(local.get("entries") or [], sort_keys=True, default=str).encode())
    out["digest"] = h.hexdigest()
    return out


def snapshot_account(sec, database: str, acct: dict) -> dict:
    aid = _aid(acct["account_id"])
    q = lambda sql: gc.psql_json(sec, "superuser", database, sql)
    account = q(
        "SELECT row_to_json(t) FROM (SELECT state_rev, status, role_id, username_norm, username_display, "
        f"{_ts('updated_at')} AS updated_at, next_motive_id, next_equip_id, existing_account "
        f"FROM game.accounts WHERE account_id = '{aid}') t"
    )
    session_row = q(
        "SELECT COALESCE((SELECT row_to_json(s) FROM (SELECT state, revision_seen, session_id::text AS session_id, "
        f"conn_id, {_ts('created_at')} AS created_at, {_ts('lease_expires_at')} AS lease_expires_at, "
        f"{_ts('last_seen_at')} AS last_seen_at "
        f"FROM ops.account_sessions WHERE account_id = '{aid}') s), 'null'::json)"
    )
    progress = q(
        "SELECT COALESCE((SELECT row_to_json(p) FROM (SELECT map_id, main_task_id, named, progress_present, "
        f"progression_present, role_id, role_name, md5(main_task_doc::text) AS main_task_doc_md5, {_ts('updated_at')} AS updated_at "
        f"FROM game.account_progress WHERE account_id = '{aid}') p), 'null'::json)"
    )
    documents = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.domain), '[]'::json) FROM ("
        "SELECT domain, doc_rev, octet_length(doc::text) AS bytes, md5(doc::text) AS md5, doc "
        f"FROM game.account_documents WHERE account_id = '{aid}') x"
    )
    counts_sql = ", ".join(
        f"'{t}', (SELECT count(*) FROM game.{t} WHERE account_id = '{aid}')" for t in TABLES
    )
    counts = q(f"SELECT json_build_object({counts_sql})")
    mail = q(
        "SELECT COALESCE(json_agg(m ORDER BY m.mail_id), '[]'::json) FROM ("
        "SELECT mail_id, delivered_at IS NOT NULL AS delivered, read_at IS NOT NULL AS read, "
        "claimed_at IS NOT NULL AS claimed, deleted_at IS NOT NULL AS deleted "
        f"FROM game.account_mail WHERE account_id = '{aid}') m"
    )
    welcome = q(
        "SELECT COALESCE(json_agg(w ORDER BY w.mail_id), '[]'::json) FROM ("
        "SELECT mail_id, mode, template_revision, sender, subject, delivered_at IS NOT NULL AS delivered, "
        f"claimed_at IS NOT NULL AS claimed, {_ts('delivered_at')} AS delivered_at_utc "
        f"FROM game.welcome_deliveries WHERE account_id = '{aid}') w"
    )
    admin_mail = q(
        "SELECT COALESCE(json_agg(m ORDER BY m.mail_id), '[]'::json) FROM ("
        "SELECT r.mail_id, m.sender, m.subject, r.delivered_at IS NOT NULL AS delivered, "
        f"{_ts('r.delivered_at')} AS delivered_at_utc "
        "FROM admin.mail_recipients r JOIN admin.mail_messages m USING (mail_id) "
        f"WHERE r.account_id = '{aid}') m"
    )
    operations = q(
        "SELECT COALESCE(json_agg(o ORDER BY o.created_at, o.operation_id), '[]'::json) FROM ("
        "SELECT operation_id::text AS operation_id, session_id::text AS session_id, operation_kind, operation_key, "
        f"request_hash, result_revision, details, {_ts('created_at')} AS created_at "
        "FROM (SELECT * FROM game.account_operations "
        f"WHERE account_id = '{aid}' ORDER BY created_at DESC, operation_id DESC LIMIT {ACCOUNT_OPERATION_LIMIT}) x"
        ") o"
    )
    quest_states = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.scope, x.task_key), '[]'::json) FROM ("
        "SELECT scope, task_key, slot, task_id, task_type, step_idx, progress, finished, subquest, "
        f"{_ts('updated_at')} AS updated_at "
        f"FROM game.quest_states WHERE account_id = '{aid}') x"
    )
    quest_accepted = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.position, x.task_id), '[]'::json) FROM ("
        "SELECT task_id, position, "
        f"{_ts('accepted_at')} AS accepted_at "
        f"FROM game.quest_accepted WHERE account_id = '{aid}') x"
    )
    quest_completions = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.task_id), '[]'::json) FROM ("
        "SELECT task_id, completed, completed_pos, finish_claimed, finish_claimed_pos, "
        f"{_ts('updated_at')} AS updated_at "
        f"FROM game.quest_completions WHERE account_id = '{aid}') x"
    )
    achievements = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.achievement_id), '[]'::json) FROM ("
        "SELECT achievement_id, progress, progress_pos, completed, completed_pos, claimed, claimed_pos, "
        f"claimed_group, claimed_group_pos, finish_time_ms, {_ts('updated_at')} AS updated_at "
        f"FROM game.achievement_state WHERE account_id = '{aid}') x"
    )
    bag_items = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.item_id), '[]'::json) FROM ("
        f"SELECT item_id, count, {_ts('updated_at')} AS updated_at FROM game.bag_items WHERE account_id = '{aid}') x"
    )
    wallets = q(
        "SELECT COALESCE(json_agg(x ORDER BY x.money_type), '[]'::json) FROM ("
        f"SELECT money_type, amount, {_ts('updated_at')} AS updated_at FROM game.wallets WHERE account_id = '{aid}') x"
    )
    wallet_legacy = q(
        "SELECT COALESCE((SELECT row_to_json(x) FROM ("
        f"SELECT amount, {_ts('updated_at')} AS updated_at FROM game.wallet_legacy WHERE account_id = '{aid}') x), 'null'::json)"
    )
    try:
        reg = gc.psql_value(sec, "superuser", database, "SELECT COALESCE(to_regclass('game.account_revisions')::text, '')")
        if reg:
            rev_rows = q(
                "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json) "
                f"FROM game.account_revisions t WHERE account_id = '{aid}'"
            )
            rev_table = {"present": True, "rows": rev_rows or []}
        else:
            rev_table = {
                "present": False, "rows": [],
                "note": "schema has no game.account_revisions table; revision evidence is captured via "
                        "game.accounts.state_rev and game.account_documents.doc_rev",
            }
    except Exception as e:
        rev_table = {"present": None, "rows": [], "error": gc.redact(str(e)[:200], sec)}
    revisions = {
        "state_rev": (account or {}).get("state_rev"),
        "document_revs": {d.get("domain"): d.get("doc_rev") for d in (documents or []) if isinstance(d, dict)},
        "account_revisions_table": rev_table,
    }
    return {
        "label": acct.get("label"),
        "username": acct.get("username"),
        "account_id": aid,
        "account": account,
        "session": session_row,
        "progress": progress,
        "documents": documents,
        "table_counts": counts,
        "mail": mail,
        "welcome_deliveries": welcome,
        "admin_mail": admin_mail,
        "operations": operations,
        "quests": {
            "states": quest_states or [],
            "accepted": quest_accepted or [],
            "completions": quest_completions or [],
        },
        "achievements": achievements or [],
        "bag_items": bag_items or [],
        "wallets": wallets or [],
        "wallet_legacy": wallet_legacy,
        "revisions": revisions,
    }


def build_snapshot_doc(rt: dict, sec: dict, creds: dict, label: str, account: str | None = None) -> dict:
    label = gc.validate_label(label, "snapshot label")
    if account is not None:
        gc.validate_label(account, "account label")
    accounts = [a for a in creds.get("accounts", []) if (not account or a["label"] == account)]
    if not accounts:
        raise SafetyError("no accounts matched; is the runtime prepared?")
    database = gc.validate_database_name(rt["database"])
    doc = {
        "schema_version": gc.BUNDLE_SCHEMA,
        "kind": "g4-realclient-db-snapshot",
        "label": label,
        "captured_utc": gc.iso_utc(),
        "database": database,
        "accounts": {},
    }
    for acct in accounts:
        doc["accounts"][acct["label"]] = snapshot_account(sec, database, acct)
    doc["blueprint_audit"] = snapshot_blueprint_audit(sec, database, rt)
    return doc


def write_snapshot_doc(path, doc: dict, sec: dict, extra=(), *, root=None, allowed_roots=()) -> int:
    """Write a snapshot outside the repo, redacting every secret encoding."""
    text = json.dumps(doc, indent=1, ensure_ascii=False) + "\n"
    text, hits = gc.redact_variants(text, sec or {}, extra)
    p = Path(path)
    if root is not None:
        p = gc.validate_workspace_path(p, root, allowed_roots=allowed_roots, what="snapshot output path")
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text, encoding="utf-8", newline="\n")
    return hits


def cmd_snapshot(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    label = gc.validate_label(args.label, "snapshot label")
    if args.account is not None:
        gc.validate_label(args.account, "account label")
    if args.out:
        issues = gc.protected_path_issues(args.out)
        issues += gc.workspace_path_issues(
            args.out, root, allowed_roots=_evidence_roots(rt), what="snapshot output path",
        )
        issues = gc._dedupe(issues)
        if issues:
            print("refusing snapshot output path:")
            for i in issues:
                print(" - " + i)
            return 2
    try:
        doc = build_snapshot_doc(rt, sec, creds, label, args.account)
    except SafetyError as e:
        if "no accounts matched" in str(e):
            print(str(e))
            return 1
        raise
    out = Path(args.out) if args.out else Path(rt["paths"]["snapshots"]) / f"{label}.json"
    hits = write_snapshot_doc(
        out, doc, sec, _account_passwords(creds, sec),
        root=root, allowed_roots=_evidence_roots(rt),
    )
    print(f"snapshot {label} -> {out}" + (f"  (redactions={hits})" if hits else ""))
    for label, a in doc["accounts"].items():
        acc = a.get("account") or {}
        c = a.get("table_counts") or {}
        nonempty = ", ".join(f"{k}={v}" for k, v in c.items() if v)
        print(f"  {label} {a.get('username')}: state_rev={acc.get('state_rev')} status={acc.get('status')} "
              f"docs={len(a.get('documents') or [])} tables[{nonempty or 'empty'}] "
              f"welcome={len(a.get('welcome_deliveries') or [])} admin_mail={len(a.get('admin_mail') or [])}")
    bp = doc.get("blueprint_audit") or {}
    al = bp.get("admin_audit_log") or {}
    la = bp.get("local_audit") or {}
    print(f"  blueprint audit: admin.audit_log rows={al.get('total_rows')} max_id={al.get('max_id')} "
          f"local_audit={'present(%s lines)' % la.get('lines') if la.get('present') else 'absent'}"
          + (f" error={al.get('error')}" if al.get("error") else ""))
    return 0


def _doc_map(acct):
    return {d["domain"]: d for d in (acct.get("documents") or []) if isinstance(d, dict)}


def _keyed(rows, key):
    out = {}
    for r in rows or []:
        if isinstance(r, dict) and r.get(key) is not None:
            out[str(r.get(key))] = r
    return out


def _diff_keyed(before_rows, after_rows, key, fields):
    b = _keyed(before_rows, key)
    a = _keyed(after_rows, key)
    added, removed, changed = [], [], []
    for k in a:
        if k not in b:
            added.append(a[k])
        elif any(b[k].get(f) != a[k].get(f) for f in fields):
            changed.append({"key": k, "before": {f: b[k].get(f) for f in fields}, "after": {f: a[k].get(f) for f in fields},
                            "row_before": b[k], "row_after": a[k]})
    for k in b:
        if k not in a:
            removed.append(b[k])
    return {"added": added, "removed": removed, "changed": changed}


def diff_blueprint_audit(before: dict | None, after: dict | None) -> dict:
    """New Blueprint/admin audit rows between two snapshot documents."""
    before = before or {}
    after = after or {}
    b_log = before.get("admin_audit_log") or {}
    a_log = after.get("admin_audit_log") or {}
    b_entries = b_log.get("entries") or []
    a_entries = a_log.get("entries") or []
    b_max = b_log.get("max_id")
    if b_max is not None:
        new_admin = [e for e in a_entries if isinstance(e, dict) and (e.get("id") or 0) > int(b_max)]
    else:
        b_ids = {e.get("id") for e in b_entries if isinstance(e, dict)}
        new_admin = [e for e in a_entries if isinstance(e, dict) and e.get("id") not in b_ids]
    b_local = before.get("local_audit") or {}
    a_local = after.get("local_audit") or {}
    b_lines = int(b_local.get("lines") or 0)
    a_lines = int(a_local.get("lines") or 0)
    new_local = []
    new_local_count = 0
    if a_local.get("present") and a_lines > b_lines:
        new_local_count = a_lines - b_lines
        new_local = (a_local.get("entries") or [])[-new_local_count:]
    elif a_local.get("present") and not b_local.get("present"):
        new_local_count = a_lines
        new_local = a_local.get("entries") or []
    return {
        "admin_audit_new": new_admin,
        "admin_audit_new_count": len(new_admin),
        "admin_audit_before_available": bool(b_log),
        "total_rows_before": b_log.get("total_rows"),
        "total_rows_after": a_log.get("total_rows"),
        "max_id_before": b_max,
        "max_id_after": a_log.get("max_id"),
        "admin_state_before": before.get("admin_state"),
        "admin_state_after": after.get("admin_state"),
        "admin_state_changed": before.get("admin_state") != after.get("admin_state"),
        "local_audit_new": new_local,
        "local_audit_new_count": new_local_count,
        "local_audit_lines_before": b_lines,
        "local_audit_lines_after": a_lines,
    }


def diff_accounts(before: dict, after: dict) -> dict:
    b_acc = before.get("account") or {}
    a_acc = after.get("account") or {}
    b_docs, a_docs = _doc_map(before), _doc_map(after)
    changed_docs = []
    for dom in sorted(set(b_docs) | set(a_docs)):
        b, a = b_docs.get(dom), a_docs.get(dom)
        if b is None:
            changed_docs.append({"domain": dom, "change": "added", "after": a})
        elif a is None:
            changed_docs.append({"domain": dom, "change": "removed", "before": b})
        elif b.get("doc_rev") != a.get("doc_rev") or b.get("md5") != a.get("md5"):
            changed_docs.append({"domain": dom, "change": "changed", "before": b, "after": a})
    b_counts = before.get("table_counts") or {}
    a_counts = after.get("table_counts") or {}
    count_delta = {
        k: {"before": b_counts.get(k), "after": a_counts.get(k), "delta": (a_counts.get(k) or 0) - (b_counts.get(k) or 0)}
        for k in sorted(set(b_counts) | set(a_counts)) if b_counts.get(k) != a_counts.get(k)
    }

    # committed operation rows (account_operations) added/changed between snapshots
    b_ops = _keyed(before.get("operations"), "operation_id")
    a_ops = _keyed(after.get("operations"), "operation_id")
    ops_added = [a_ops[k] for k in a_ops if k not in b_ops]
    ops_changed = [
        {"operation_id": k, "before": b_ops[k], "after": a_ops[k]}
        for k in a_ops if k in b_ops and (
            b_ops[k].get("result_revision") != a_ops[k].get("result_revision")
            or b_ops[k].get("request_hash") != a_ops[k].get("request_hash")
            or b_ops[k].get("details") != a_ops[k].get("details")
        )
    ]

    # quest tables
    bq = before.get("quests") or {}
    aq = after.get("quests") or {}
    quest_changes = {
        "states": _diff_keyed(
            [dict(r, _k=f"{r.get('scope')}:{r.get('task_key')}") for r in bq.get("states") or []],
            [dict(r, _k=f"{r.get('scope')}:{r.get('task_key')}") for r in aq.get("states") or []],
            "_k", ("task_id", "step_idx", "progress", "finished", "slot", "task_type", "subquest"),
        ),
        "accepted": _diff_keyed(bq.get("accepted"), aq.get("accepted"), "task_id",
                                ("position", "accepted_at")),
        "completions": _diff_keyed(bq.get("completions"), aq.get("completions"), "task_id",
                                   ("completed", "completed_pos", "finish_claimed", "finish_claimed_pos")),
    }
    ach = _diff_keyed(
        before.get("achievements"), after.get("achievements"), "achievement_id",
        ("progress", "completed", "claimed", "claimed_group", "finish_time_ms"),
    )
    achievement_changes = ach["added"] + [{"achievement_id": x["key"], **x["after"]} for x in ach["changed"]]
    achievement_removed = ach["removed"]

    # bag and wallet
    b_bag = {r.get("item_id"): r.get("count") for r in (before.get("bag_items") or []) if isinstance(r, dict)}
    a_bag = {r.get("item_id"): r.get("count") for r in (after.get("bag_items") or []) if isinstance(r, dict)}
    bag_changes = []
    for iid in sorted(set(b_bag) | set(a_bag), key=lambda x: str(x)):
        if b_bag.get(iid) != a_bag.get(iid):
            bag_changes.append({"item_id": iid, "before": b_bag.get(iid), "after": a_bag.get(iid),
                                "delta": (a_bag.get(iid) or 0) - (b_bag.get(iid) or 0)})
    b_wal = {r.get("money_type"): r.get("amount") for r in (before.get("wallets") or []) if isinstance(r, dict)}
    a_wal = {r.get("money_type"): r.get("amount") for r in (after.get("wallets") or []) if isinstance(r, dict)}
    wallet_rows = []
    for mt in sorted(set(b_wal) | set(a_wal), key=lambda x: str(x)):
        if b_wal.get(mt) != a_wal.get(mt):
            wallet_rows.append({"money_type": mt, "before": b_wal.get(mt), "after": a_wal.get(mt),
                                "delta": (a_wal.get(mt) or 0) - (b_wal.get(mt) or 0)})
    b_leg = (before.get("wallet_legacy") or {}).get("amount") if isinstance(before.get("wallet_legacy"), dict) else None
    a_leg = (after.get("wallet_legacy") or {}).get("amount") if isinstance(after.get("wallet_legacy"), dict) else None
    wallet_changes = {}
    if wallet_rows:
        wallet_changes["wallets"] = wallet_rows
    if b_leg != a_leg:
        wallet_changes["wallet_legacy"] = {"before": b_leg, "after": a_leg,
                                           "delta": (a_leg or 0) - (b_leg or 0)}

    # account_mail flags
    b_mail = _keyed(before.get("mail"), "mail_id")
    a_mail = _keyed(after.get("mail"), "mail_id")
    mail_added = [a_mail[k] for k in a_mail if k not in b_mail]
    mail_changed = [
        {"mail_id": k, "before": b_mail[k], "after": a_mail[k]}
        for k in a_mail if k in b_mail and any(
            b_mail[k].get(f) != a_mail[k].get(f) for f in ("delivered", "read", "claimed", "deleted"))
    ]
    mail_changes = {"account_mail_added": mail_added, "account_mail_changed": mail_changed}

    # revisions (state_rev + document doc_rev + optional account_revisions rows)
    b_rev = before.get("revisions") or {}
    a_rev = after.get("revisions") or {}
    rev_changes = None
    if b_rev or a_rev:
        b_drev = b_rev.get("document_revs") or {}
        a_drev = a_rev.get("document_revs") or {}
        doc_rev_changes = [
            {"domain": dom, "before": b_drev.get(dom), "after": a_drev.get(dom)}
            for dom in sorted(set(b_drev) | set(a_drev)) if b_drev.get(dom) != a_drev.get(dom)
        ]
        rev_changes = {
            "state_rev": {"before": b_rev.get("state_rev", b_acc.get("state_rev")),
                          "after": a_rev.get("state_rev", a_acc.get("state_rev")),
                          "delta": (a_rev.get("state_rev", a_acc.get("state_rev")) or 0) - (b_rev.get("state_rev", b_acc.get("state_rev")) or 0)},
            "document_rev_changes": doc_rev_changes,
            "account_revisions_table_present": (a_rev.get("account_revisions_table") or {}).get("present"),
        }

    return {
        "state_rev": {"before": b_acc.get("state_rev"), "after": a_acc.get("state_rev"),
                      "delta": (a_acc.get("state_rev") or 0) - (b_acc.get("state_rev") or 0)},
        "status": {"before": b_acc.get("status"), "after": a_acc.get("status")},
        "progress_before": before.get("progress"),
        "progress_after": after.get("progress"),
        "documents_changed": changed_docs,
        "table_count_deltas": count_delta,
        "operations_added": ops_added,
        "operations_changed": ops_changed,
        "quest_changes": quest_changes,
        "achievement_changes": achievement_changes,
        "achievements_removed": achievement_removed,
        "bag_changes": bag_changes,
        "wallet_changes": wallet_changes,
        "mail_changes": mail_changes,
        "account_revisions": rev_changes,
        "session_before": before.get("session"),
        "session_after": after.get("session"),
        "welcome_before": before.get("welcome_deliveries"),
        "welcome_after": after.get("welcome_deliveries"),
        "admin_mail_before": before.get("admin_mail"),
        "admin_mail_after": after.get("admin_mail"),
        "mail_before": before.get("mail"),
        "mail_after": after.get("mail"),
    }


def cmd_diff(args) -> int:
    root = Path(args.root).expanduser()
    rt = gc.load_runtime(root)
    if getattr(args, "json", None):
        issues = gc.protected_path_issues(args.json)
        issues += gc.workspace_path_issues(
            args.json, root, allowed_roots=_evidence_roots(rt), what="diff output path",
        )
        issues = gc._dedupe(issues)
        if issues:
            print("refusing diff output path:")
            for i in issues:
                print(" - " + i)
            return 2
    before = gc.validate_label(args.before, "before snapshot label")
    after = gc.validate_label(args.after, "after snapshot label")
    snapdir = Path(rt["paths"]["snapshots"])
    bp, ap = snapdir / f"{before}.json", snapdir / f"{after}.json"
    if not bp.is_file() or not ap.is_file():
        print(f"snapshot missing: {bp if not bp.is_file() else ap}")
        return 1
    bdoc = json.loads(bp.read_text(encoding="utf-8"))
    adoc = json.loads(ap.read_text(encoding="utf-8"))
    if bdoc.get("database") != adoc.get("database") or bdoc.get("database") != rt.get("database"):
        print("refusing diff: snapshots come from a different database than the runtime")
        return 2
    out = {"schema_version": gc.BUNDLE_SCHEMA, "kind": "g4-realclient-db-diff",
           "before": before, "after": after, "generated_utc": gc.iso_utc(),
           "snapshot_before_utc": bdoc.get("captured_utc"),
           "snapshot_after_utc": adoc.get("captured_utc"),
           "database": bdoc.get("database"), "accounts": {},
           "blueprint_audit": diff_blueprint_audit(bdoc.get("blueprint_audit"), adoc.get("blueprint_audit"))}
    for label in adoc.get("accounts", {}):
        if label not in bdoc.get("accounts", {}):
            continue
        out["accounts"][label] = diff_accounts(bdoc["accounts"][label], adoc["accounts"][label])
    print(f"diff {before} -> {after}")
    for label, d in out["accounts"].items():
        sr = d["state_rev"]
        print(f"  {label}: state_rev {sr['before']} -> {sr['after']} (delta {sr['delta']})")
        print(f"    documents changed: " + (", ".join(f"{x['domain']}({x['change']})" for x in d["documents_changed"]) or "none"))
        print("    table deltas: " + (", ".join(f"{k} {v['before']}->{v['after']}" for k, v in d["table_count_deltas"].items()) or "none"))
        print(f"    account_operations added: {len(d['operations_added'])}"
              + ("; " + ", ".join(str(o.get("operation_kind")) for o in d["operations_added"][:10]) if d["operations_added"] else ""))
        qc = d.get("quest_changes") or {}
        print(f"    quests: states +{len((qc.get('states') or {}).get('added') or [])}/~{len((qc.get('states') or {}).get('changed') or [])} "
              f"accepted +{len((qc.get('accepted') or {}).get('added') or [])} "
              f"completions +{len((qc.get('completions') or {}).get('added') or [])} "
              f"completions changed {len((qc.get('completions') or {}).get('changed') or [])}; "
              f"achievements changed {len(d.get('achievement_changes') or [])}; bag {len(d.get('bag_changes') or [])}; "
              f"wallet {len(d.get('wallet_changes') or {})}")
        print(f"    welcome mail: {len(d['welcome_before'] or [])} -> {len(d['welcome_after'] or [])}; "
              f"admin mail: {len(d['admin_mail_before'] or [])} -> {len(d['admin_mail_after'] or [])}")
    ba = out["blueprint_audit"]
    print(f"  blueprint admin audit: admin.audit_log {ba['total_rows_before']} -> {ba['total_rows_after']} "
          f"(new {ba['admin_audit_new_count']}), local audit new {ba['local_audit_new_count']}"
          + (": " + ", ".join(str(e.get("action")) for e in ba["admin_audit_new"][:10]) if ba["admin_audit_new"] else "")
          + ("" if ba.get("admin_audit_before_available", True)
             else " [baseline snapshot has no blueprint_audit data; listed rows may predate the session]"))
    if args.json:
        gc.write_json(
            Path(args.json), out, root=root, allowed_roots=_evidence_roots(rt), what="diff output path",
        )
        print(f"written: {args.json}")
    return 0


# ---------------------------------------------------------------------------
# analyze
# ---------------------------------------------------------------------------

def _run_tool(args, env_extra=None, timeout=300):
    env = gc.clean_env(env_extra)
    r = subprocess.run([sys.executable, *args], cwd=str(gc.REPO), env=env, capture_output=True, text=True, timeout=timeout)
    return r.returncode, (r.stdout or "").strip(), (r.stderr or "").strip()


def _account_passwords(creds: dict, sec: dict) -> list:
    return [a.get("password") for a in (creds.get("accounts") or []) if isinstance(a.get("password"), str)]


def _copy_and_scrub(src: Path, dst: Path, sec: dict, extra) -> tuple[int, bool]:
    """Copy a capture/log into the evidence bundle and redact secret encodings."""
    had_secret = gc.scan_file_for_secrets(src, sec, extra)
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    hits = gc.scrub_file(dst, sec, extra)
    return hits, had_secret


def _run_dirs(rt: dict, state: dict) -> list:
    base = Path(rt["paths"]["root"]) / "logs"
    out = []
    if base.is_dir():
        for d in sorted(base.glob("run-*")):
            if not d.is_dir():
                continue
            rid = d.name[4:]
            ps = d / "ps.log"
            since = (ps.stat().st_mtime if ps.is_file() else d.stat().st_mtime) - 5
            if state and state.get("run_id") == rid and state.get("started_epoch"):
                since = min(since, float(state["started_epoch"]) - 5)
            out.append({"run_id": rid, "dir": d, "since": since})
    return out


def _select_runs(args, rt: dict, state: dict) -> tuple[list, list]:
    run_arg = getattr(args, "run", None)
    runs_arg = getattr(args, "runs", None) or ""
    all_runs = getattr(args, "all_runs", False) is True
    ids = []
    if isinstance(runs_arg, str) and runs_arg.strip():
        ids += [x.strip() for x in runs_arg.split(",") if x.strip()]
    if isinstance(run_arg, str) and run_arg.strip():
        ids.append(run_arg.strip())
    for rid in ids:
        gc.validate_label(rid, "run id")
    dirs = _run_dirs(rt, state)
    by = {d["run_id"]: d for d in dirs}
    if all_runs:
        chosen = sorted(by.values(), key=lambda d: d["run_id"])
    elif ids:
        chosen = [by[i] for i in ids if i in by]
        if not chosen:
            since = float(state["started_epoch"]) - 5 if state.get("started_epoch") else None
            chosen = [{"run_id": ids[0], "dir": None, "since": since}]
    elif state.get("run_id") and state["run_id"] in by:
        chosen = [by[state["run_id"]]]
    elif dirs:
        latest = sorted(dirs, key=lambda d: d["since"])[-1]
        chosen = [latest]
    elif state.get("started_epoch"):
        chosen = [{"run_id": state.get("run_id") or "unknown", "dir": None,
                   "since": float(state["started_epoch"]) - 5}]
    else:
        chosen = [{"run_id": state.get("run_id") or "unknown", "dir": None, "since": None}]
    return chosen, ids


def _summarize_logs(bundle: Path) -> dict:
    out = {}
    for p in sorted((bundle / "logs").rglob("*")):
        if not p.is_file():
            continue
        if p.name not in ("ps.log", "recorder.log") and "blueprint" not in p.name.lower():
            continue
        rel = str(p.relative_to(bundle)).replace("\\", "/")
        try:
            text = p.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        lines = text.splitlines()
        low = text.lower()
        out[rel] = {
            "bytes": p.stat().st_size,
            "lines": len(lines),
            "db_mode_marker": ("g2 database account mode active" in low)
                             or ("database mode enabled" in low)
                             or ("blueprint database mode" in low),
            "error_lines": sum(1 for ln in lines if " error" in (" " + ln.lower()) or ln.lower().startswith("error")),
            "warn_lines": sum(1 for ln in lines if " warn" in (" " + ln.lower()) or ln.lower().startswith("warn")),
        }
    return out


def cmd_analyze(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    bundle_name = gc.validate_label(args.bundle, "bundle name")
    for lbl in (args.before, args.after):
        if lbl is not None:
            gc.validate_label(lbl, "snapshot label")
    data_dir = Path(rt["paths"]["data"])
    evidence = Path(args.evidence_dir).expanduser() if args.evidence_dir else Path(rt.get("evidence_dir") or gc.DEFAULT_EVIDENCE)
    ev_issues = gc.evidence_dir_issues(evidence)
    if ev_issues:
        print("refusing evidence dir:")
        for i in ev_issues:
            print(" - " + i)
        return 2
    bundle = evidence / "sessions" / bundle_name
    bundle_issues = gc.evidence_bundle_path_issues(evidence, bundle_name)
    if not bundle_issues:
        bundle_issues = gc.workspace_path_issues(
            bundle, root, allowed_roots=[evidence], what="evidence bundle path",
        )
    if bundle_issues:
        print("refusing evidence bundle path:")
        for i in bundle_issues:
            print(" - " + i)
        return 2
    bundle = gc.validate_workspace_path(bundle, root, allowed_roots=[evidence], what="evidence bundle path")
    if bundle.exists() and any(bundle.rglob("*")):
        if not args.force:
            print(f"bundle dir exists: {bundle} (use --force to replace)")
            return 1
        shutil.rmtree(bundle)
    (bundle / "captures").mkdir(parents=True, exist_ok=True)
    (bundle / "logs").mkdir(parents=True, exist_ok=True)
    (bundle / "context").mkdir(parents=True, exist_ok=True)

    state = _read_state(root) or {}
    chosen_runs, _requested = _select_runs(args, rt, state)
    run_ids = [r["run_id"] for r in chosen_runs]
    run_id = run_ids[0] if len(run_ids) == 1 else (",".join(run_ids) if run_ids else None)
    multi_run = len(chosen_runs) > 1
    allow_no_captures = getattr(args, "allow_no_captures", False) is True

    all_caps = sorted(data_dir.glob("logs/mitm-*.log"), key=lambda p: p.stat().st_mtime) \
        if (data_dir / "logs").is_dir() else []
    seen_caps = set()
    run_capture_plan = []  # (run_id, [source capture paths])
    for idx, run in enumerate(chosen_runs):
        since = run.get("since")
        next_since = chosen_runs[idx + 1].get("since") if idx + 1 < len(chosen_runs) else None
        caps = []
        for p in all_caps:
            if p in seen_caps:
                continue
            mt = p.stat().st_mtime
            if since is not None and mt < since:
                continue
            if multi_run and next_since is not None and mt >= next_since:
                continue
            seen_caps.add(p)
            caps.append(p)
        run_capture_plan.append((run.get("run_id") or "unknown", caps))
    logs = [p for _rid, caps in run_capture_plan for p in caps]
    if not logs and not allow_no_captures:
        print(f"no mitm-*.log found in {data_dir / 'logs'} for run {run_id or 'latest'}")
        return 1

    all_pw = _account_passwords(creds, sec)
    copied = []
    copied_by_run = {}
    redactions = 0
    found_sources = []
    for rid, caps in run_capture_plan:
        for p in caps:
            dst = bundle / "captures" / p.name
            if dst.exists():
                dst = bundle / "captures" / f"{p.stem}-{rid}{p.suffix}"
            hits, had = _copy_and_scrub(p, dst, sec, all_pw)
            redactions += hits
            if had:
                found_sources.append(p.name)
            copied.append(dst)
            copied_by_run.setdefault(rid, []).append(dst)

    run_logs = []
    def _copy_run_log_file(src: Path, dst: Path):
        nonlocal redactions
        hits, had = _copy_and_scrub(src, dst, sec, all_pw)
        redactions += hits
        if had:
            found_sources.append(src.name)
        run_logs.append(dst)

    for run in chosen_runs:
        rdir = run.get("dir")
        if rdir is None:
            continue
        for name in ("ps.log", "recorder.log"):
            src = rdir / name
            if src.is_file():
                dst = (bundle / "logs" / name) if not multi_run else (bundle / "logs" / f"run-{run['run_id']}" / name)
                _copy_run_log_file(src, dst)
    if not run_logs:
        dirs = _run_dirs(rt, state)
        if dirs:
            latest = sorted(dirs, key=lambda d: d["since"])[-1]
            for name in ("ps.log", "recorder.log"):
                src = latest["dir"] / name
                if src.is_file():
                    _copy_run_log_file(src, bundle / "logs" / name)

    # Blueprint server log (admin action evidence; redacted like other logs)
    bp_log_dir = Path(rt["paths"].get("logs") or "") / "blueprint"
    if str(bp_log_dir) and bp_log_dir.is_dir():
        since_any = min((r["since"] for r in chosen_runs if r.get("since") is not None), default=None)
        bp_logs = sorted(bp_log_dir.glob("*.log"), key=lambda p: p.stat().st_mtime)
        if since_any is not None:
            bp_logs = [p for p in bp_logs if p.stat().st_mtime >= since_any] or bp_logs[-1:]
        for p in bp_logs[-3:]:
            _copy_run_log_file(p, bundle / "logs" / "blueprint" / p.name)

    # Safe context copies for independent reconstruction (no credentials).
    gc.write_json(bundle / "context" / "runtime.json", rt, root=root, allowed_roots=[evidence], what="bundle context")
    gc.write_json(bundle / "context" / "run-state.json", state, root=root, allowed_roots=[evidence], what="bundle context")
    collector_doc = None
    for run in chosen_runs:
        rdir = run.get("dir")
        if rdir is not None and (rdir / "collector.json").is_file():
            try:
                collector_doc = json.loads((rdir / "collector.json").read_text(encoding="utf-8"))
            except Exception:
                collector_doc = None
        if rdir is not None and (rdir / "session.json").is_file():
            try:
                shutil.copyfile(rdir / "session.json", bundle / "context" / "record-session.json")
            except OSError:
                pass
    run_collector = Path(rt["paths"]["run"]) / "collector.json"
    session_path = Path(rt["paths"]["run"]) / "session.json"
    session_doc = None
    if session_path.is_file():
        try:
            session_doc = json.loads(session_path.read_text(encoding="utf-8"))
        except Exception:
            session_doc = None
    if collector_doc is None and run_collector.is_file():
        try:
            cand = json.loads(run_collector.read_text(encoding="utf-8"))
            if not session_doc or not collector_doc:
                collector_doc = cand
        except Exception:
            pass
    if collector_doc is not None:
        gc.write_json(bundle / "context" / "collector.json", collector_doc)
    if session_doc is not None and not (bundle / "context" / "record-session.json").exists():
        gc.write_json(bundle / "context" / "record-session.json", session_doc)

    # tool env: decode against local extraction when present
    protos = gc.REPO / "recon" / "project_extract" / "SilverPalace" / "Content" / "Proto"
    msgid = gc.REPO / "recon" / "scripts_src" / "ProtoMsgId.lua"
    tool_env = {"TINSLEY_CAPTURES_DIR": str(bundle / "captures")}
    if protos.is_dir() and list(protos.rglob("*.proto")):
        tool_env["TINSLEY_PROTOS_DIR"] = str(protos)
    if msgid.is_file():
        tool_env["TINSLEY_MSGID_FILE"] = str(msgid)

    def _clean(text: str) -> str:
        return gc.redact_variants(text, sec, all_pw)[0]

    tool_results = {}
    if copied:
        rc, out, err = _run_tool([str(gc.CAPTURE_DIR / "analyze_capture.py"), *[str(p) for p in copied]], tool_env)
    else:
        rc, out, err = 0, "skipped: no captures", ""
    tool_results["analyze_capture"] = {"rc": rc, "stdout": _clean(out[-1500:]), "stderr": _clean(err[-800:])}

    reports = []
    for p in copied:
        stem = p.stem
        ref = bundle / f"{stem}.session-reference.md"
        rc1, out1, err1 = _run_tool([str(gc.CAPTURE_DIR / "session_report.py"), str(p), "--out", str(ref)], tool_env)
        gp_md = bundle / f"{stem}.gameplay-report.md"
        gp_json = bundle / f"{stem}.gameplay-report.json"
        rc2, out2, err2 = _run_tool([str(gc.CAPTURE_DIR / "gameplay_report.py"), str(p), "--out", str(gp_md), "--json", str(gp_json)], tool_env)
        reports.append({
            "capture": p.name, "session_reference": str(ref), "session_reference_rc": rc1,
            "gameplay_report": str(gp_md), "gameplay_report_json": str(gp_json), "gameplay_report_rc": rc2,
            "errors": [_clean(x[-300:]) for x in (err1, err2) if x],
        })
    tool_results["per_capture"] = reports

    # device/host context from the raw event kinds + host block
    kinds = {}
    non_app_samples = []
    for p in copied:
        for line in p.read_text(encoding="utf-8", errors="replace").splitlines():
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                ev = json.loads(line)
            except Exception:
                continue
            kind = ev.get("kind") or "app"
            kinds[kind] = kinds.get(kind, 0) + 1
            if kind != "app" and len(non_app_samples) < 6:
                non_app_samples.append({"kind": kind, "dir": ev.get("dir"), "cmd": ev.get("cmd")})

    snapshot_diff = None
    blueprints_before = None
    blueprints_after = None
    if getattr(args, "before", None) and getattr(args, "after", None):
        snapdir = Path(rt["paths"]["snapshots"])
        bp, ap = snapdir / f"{args.before}.json", snapdir / f"{args.after}.json"
        if bp.is_file() and ap.is_file():
            bdoc = json.loads(bp.read_text(encoding="utf-8"))
            adoc = json.loads(ap.read_text(encoding="utf-8"))
            blueprints_before = bdoc.get("blueprint_audit")
            blueprints_after = adoc.get("blueprint_audit")
            snapshot_diff = {
                "before": args.before, "after": args.after,
                "snapshot_before_utc": bdoc.get("captured_utc"),
                "snapshot_after_utc": adoc.get("captured_utc"),
                "database": bdoc.get("database"),
                "accounts": {
                    label: diff_accounts(bdoc["accounts"][label], adoc["accounts"][label])
                    for label in adoc.get("accounts", {}) if label in bdoc.get("accounts", {})
                },
                "blueprint_audit": diff_blueprint_audit(blueprints_before, blueprints_after),
            }
            gc.write_json(bundle / "snapshot-diff.json", snapshot_diff, root=root, allowed_roots=[evidence], what="bundle output")
            if blueprints_before is not None:
                gc.write_json(bundle / "blueprint-audit-before.json", blueprints_before, root=root, allowed_roots=[evidence], what="bundle output")
            if blueprints_after is not None:
                gc.write_json(bundle / "blueprint-audit-after.json", blueprints_after, root=root, allowed_roots=[evidence], what="bundle output")
            gc.write_json(bundle / "blueprint-audit-diff.json", snapshot_diff["blueprint_audit"], root=root, allowed_roots=[evidence], what="bundle output")
        else:
            print(f"warning: snapshot labels not found ({args.before}/{args.after}); bundle without DB diff")

    # Redact tool outputs too (decoded bodies can echo raw credentials).
    outputs_redactions = 0
    for f in sorted(bundle.rglob("*")):
        if f.is_file() and f.name != "bundle.json" and f.suffix.lower() in (".md", ".json", ".txt", ".log"):
            outputs_redactions += gc.scrub_file(f, sec, all_pw)
    redactions += outputs_redactions

    # Reconstruction: restart/reconnect/relogin segments + concise summary/report.
    gap_arg = getattr(args, "segment_gap_seconds", 300)
    gap = float(gap_arg) if isinstance(gap_arg, (int, float)) and not isinstance(gap_arg, bool) else 300.0
    run_captures = []
    for rid, _caps in run_capture_plan:
        caps = []
        for dst in copied_by_run.get(rid, []):
            timeline = bundle / "captures" / f"{dst.stem}.timeline.json"
            caps.append({"name": dst.name, "events": gs.events_from_capture(dst, timeline)})
        run_captures.append({"run_id": rid, "captures": caps})
    summary = gs.build_reconstruction(run_captures, gap_seconds=gap)
    summary["run_ids"] = run_ids
    server_logs = _summarize_logs(bundle)
    report_md = gs.render_reconstruction_markdown(
        summary,
        db_diff=snapshot_diff,
        blueprint_audit=(snapshot_diff or {}).get("blueprint_audit") if snapshot_diff else None,
        server_logs=server_logs,
        collector=collector_doc,
    )
    gc.write_json(bundle / "reconstruction-summary.json", summary, root=root, allowed_roots=[evidence], what="bundle output")
    (bundle / "reconstruction-report.md").write_text(report_md, encoding="utf-8", newline="\n")
    for name in ("reconstruction-summary.json", "reconstruction-report.md"):
        redactions += gc.scrub_file(bundle / name, sec, all_pw)

    files = {}
    for f in sorted(bundle.rglob("*")):
        if f.is_file():
            files[str(f.relative_to(bundle)).replace("\\", "/")] = {
                "sha256": gc.sha256_file(f), "bytes": f.stat().st_size,
            }
    bundle_doc = {
        "schema_version": gc.BUNDLE_SCHEMA,
        "kind": "g4-realclient-session-bundle",
        "bundle": bundle_name,
        "generated_utc": gc.iso_utc(),
        "run_id": run_id,
        "run_ids": run_ids,
        "counts": {
            "captures": len(copied),
            "logs": len(run_logs),
            "segments": len(summary.get("segments") or []),
            "requests": (summary.get("totals") or {}).get("requests", 0),
            "quest_events": (summary.get("totals") or {}).get("quest_events", 0),
            "reward_events": (summary.get("totals") or {}).get("reward_events", 0),
        },
        "host_context": {
            "hostname": socket.gethostname(),
            "platform": sys.platform,
            "python": sys.version.split()[0],
            "repo_commit": rt.get("repo_commit"),
            "repo_branch": rt.get("repo_branch"),
            "database": rt.get("database"),
            "ports": rt.get("ports"),
            "binaries": rt.get("binaries"),
            "stage": rt.get("stage"),
            "saved_dir": state.get("saved_dir"),
            "second_login_policy": state.get("second_login_policy"),
            "lease_secs": state.get("lease_secs"),
            "run_started_utc": state.get("started_utc"),
            "analyzed_utc": gc.iso_utc(),
        },
        "event_kinds": kinds,
        "non_app_event_samples": non_app_samples,
        "secrets_found_in_source_captures_or_logs": bool(found_sources),
        "secret_source_files_redacted": sorted(set(found_sources)),
        "redactions_applied": redactions,
        "secrets_remaining_in_bundle": [],
        "tools": tool_results,
        "db_snapshot_diff": (snapshot_diff or {}).get("accounts") if snapshot_diff else None,
        "blueprint_audit_diff": (
            {k: v for k, v in (snapshot_diff.get("blueprint_audit") or {}).items() if k not in ("admin_state_before", "admin_state_after", "admin_audit_new", "local_audit_new")}
            if snapshot_diff else None
        ),
        "reconstruction": {
            "summary": "reconstruction-summary.json",
            "report": "reconstruction-report.md",
            "totals": summary.get("totals"),
            "segments": [
                {"segment_id": s["segment_id"], "phase": s["phase"], "run_id": s["run_id"],
                 "capture": s["capture"], "counts": s["counts"]}
                for s in summary.get("segments") or []
            ],
        },
        "server_logs": server_logs,
        "collection": {
            "collector_present": collector_doc is not None,
            "checkpoints": (collector_doc or {}).get("checkpoints") or [],
        } if collector_doc is not None else {"collector_present": False, "checkpoints": []},
        "files": files,
    }
    gc.write_json(bundle / "bundle.json", bundle_doc)
    remaining = []
    for f in sorted(bundle.rglob("*")):
        if f.is_file() and gc.scan_file_for_secrets(f, sec, all_pw):
            if f.name == "bundle.json":
                if gc.scrub_file(f, sec, all_pw):
                    continue
            remaining.append(str(f.relative_to(bundle)).replace("\\", "/"))
    if remaining:
        bundle_doc["secrets_remaining_in_bundle"] = remaining
        gc.write_json(bundle / "bundle.json", bundle_doc)
    print(f"bundle written: {bundle}")
    print(f"  captures={len(copied)} logs={len(run_logs)} runs={run_id} segments={len(summary.get('segments') or [])} event_kinds={kinds}")
    print(f"  secret encodings redacted: {redactions} (source files: {sorted(set(found_sources)) or 'none'})")
    print(f"  secrets remaining in bundle: {remaining or 'none'}")
    if snapshot_diff:
        for label, d in snapshot_diff["accounts"].items():
            sr = d["state_rev"]
            print(f"  DB {label}: state_rev {sr['before']} -> {sr['after']} (delta {sr['delta']}); "
                  f"docs changed: {', '.join(x['domain'] for x in d['documents_changed']) or 'none'}; "
                  f"ops added: {len(d.get('operations_added') or [])}; "
                  f"tables: {', '.join(k for k in d['table_count_deltas'] if any(v for v in d['table_count_deltas'][k].values() if v)) or 'none'}")
        ba = snapshot_diff.get("blueprint_audit") or {}
        print(f"  blueprint audit: admin new {ba.get('admin_audit_new_count', 0)}, local new {ba.get('local_audit_new_count', 0)}")
    print("  bundle.json + reconstruction-report.md + snapshot-diff.json + captures/*.timeline.* + *.gameplay-report.*")
    return 0 if not remaining and rc == 0 else 1


# ---------------------------------------------------------------------------
# automated recording session (start / collector / stop / status)
# ---------------------------------------------------------------------------

def _session_path(root) -> Path:
    return Path(root) / "run" / "session.json"


def _collector_path(root) -> Path:
    return Path(root) / "run" / "collector.json"


def _read_json_file(path):
    p = Path(path)
    if not p.is_file():
        return None
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        return None


def _pid_is_our_python(pid) -> bool:
    if not isinstance(pid, int):
        return False
    img = gc.pid_image(pid)
    if img is None:
        return False
    try:
        if gc.same_path(img, Path(sys.executable)):
            return True
    except Exception:
        pass
    return Path(str(img)).name.lower().startswith("python")


def _terminate_own_python(pid) -> str:
    if not isinstance(pid, int) or not gc.pid_alive(pid):
        return "not-running"
    if not _pid_is_our_python(pid):
        return "skipped-foreign"
    subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True, text=True, timeout=30)
    deadline = time.time() + 6
    while time.time() < deadline:
        if not gc.pid_alive(pid):
            return "stopped"
        time.sleep(0.2)
    return "still-running"


def _spawn_collector(root, session_id: str, log_path: Path) -> int:
    cmd = [sys.executable, str(Path(__file__).resolve()), "--root", str(root),
           "record", "_watch", "--session", session_id]
    env = gc.clean_env()
    kwargs = {}
    if os.name == "nt":
        flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) | getattr(subprocess, "CREATE_NO_WINDOW", 0)
        kwargs["creationflags"] = flags
    else:
        kwargs["start_new_session"] = True
    log_path = Path(log_path)
    try:
        log_path = Path(gc.validate_workspace_path(log_path, root, what="collector log path"))
    except gc.SafetyError:
        raise
    log_path.parent.mkdir(parents=True, exist_ok=True)
    logf = open(log_path, "a", encoding="utf-8", errors="replace")
    try:
        proc = subprocess.Popen(cmd, cwd=str(gc.REPO), env=env, stdout=logf, stderr=subprocess.STDOUT,
                                stdin=subprocess.DEVNULL, **kwargs)
    finally:
        logf.close()
    return proc.pid


def _collector_tick(root, session: dict, state: dict | None = None, snapshot_fn=None,
                    rt=None, sec=None, creds=None) -> tuple[dict, str | None]:
    """One read-only monitoring/checkpoint step (also directly unit-testable)."""
    root = Path(root)
    session = session or {}
    session_id = str(session.get("session_id") or "unknown")
    if rt is None:
        rt = gc.load_runtime(root)
    if sec is None:
        try:
            sec = gc.load_secrets(rt.get("secrets_file") or gc.DEFAULT_SECRETS)
        except gc.SafetyError:
            sec = {}
    if creds is None:
        try:
            creds = gc.load_credentials(rt)
        except Exception:
            creds = {"accounts": []}
    state = dict(state or {})
    state.setdefault("checkpoints", [])
    state["schema_version"] = 1
    state["session_id"] = session_id
    state["pid"] = state.get("pid") or os.getpid()
    state["started_utc"] = state.get("started_utc") or session.get("started_utc") or gc.iso_utc()
    now = time.time()
    state["heartbeat_utc"] = gc.iso_utc()
    state["heartbeat_epoch"] = now
    state["ticks"] = int(state.get("ticks") or 0) + 1

    data_dir = Path(rt["paths"]["data"])
    all_pw = _account_passwords(creds, sec)
    caps = []
    cap_dir = data_dir / "logs"
    if cap_dir.is_dir():
        for p in sorted(cap_dir.glob("mitm-*.log"), key=lambda x: x.stat().st_mtime):
            try:
                lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
            except OSError:
                continue
            events = app = 0
            header = ""
            for ln in lines:
                s = ln.strip()
                if not s:
                    continue
                if s.startswith("{"):
                    events += 1
                    try:
                        ev = json.loads(s)
                        if (ev.get("kind") or "app") == "app":
                            app += 1
                    except Exception:
                        pass
                elif not header:
                    header = s[:160]
            caps.append({"name": p.name, "bytes": p.stat().st_size, "mtime_epoch": p.stat().st_mtime,
                         "events": events, "app_events": app, "header": header})
    state["captures"] = caps
    state["captures_seen"] = len(caps)

    logs_info = {}
    run_dir = Path(session.get("run_dir") or "")
    if str(run_dir) and run_dir.is_dir():
        for name, key in (("ps.log", "ps"), ("recorder.log", "recorder")):
            p = run_dir / name
            if p.is_file():
                try:
                    text = p.read_text(encoding="utf-8", errors="replace")
                except OSError:
                    text = ""
                logs_info[key] = {"bytes": p.stat().st_size, "mtime_epoch": p.stat().st_mtime,
                                  "lines": len(text.splitlines()),
                                  "db_mode_marker": ("g2 database account mode active" in text.lower())}
    state["logs"] = logs_info

    local_audit = data_dir / "blueprint" / "audit.jsonl"
    if local_audit.is_file():
        try:
            n_lines = len(local_audit.read_text(encoding="utf-8", errors="replace").splitlines())
        except OSError:
            n_lines = 0
        state["blueprint_local_audit"] = {"present": True, "lines": n_lines}
    else:
        state["blueprint_local_audit"] = {"present": False, "lines": 0}

    made = None
    interval = float(session.get("snapshot_interval_seconds") or 60)
    last = state.get("last_checkpoint_epoch")
    if last is None or (now - float(last)) >= interval:
        n = len(state["checkpoints"]) + 1
        label = f"chk-{session_id}-{n:02d}"
        if len(label) > 64:
            label = f"chk-{session_id[-20:]}-{n:02d}"
        try:
            if snapshot_fn is not None:
                doc = snapshot_fn(label)
            else:
                doc = build_snapshot_doc(rt, sec, creds, label)
            out = Path(rt["paths"]["snapshots"]) / f"{label}.json"
            write_snapshot_doc(out, doc, sec, all_pw, root=root)
            state_revs = {}
            for lbl, acct in (doc.get("accounts") or {}).items():
                state_revs[lbl] = ((acct or {}).get("account") or {}).get("state_rev")
            al = ((doc.get("blueprint_audit") or {}).get("admin_audit_log") or {})
            cp = {
                "label": label,
                "captured_utc": doc.get("captured_utc") or gc.iso_utc(),
                "state_rev": state_revs,
                "captures_seen": len(caps),
                "admin_audit_max_id": al.get("max_id"),
                "admin_audit_rows": al.get("total_rows"),
                "local_audit_lines": ((doc.get("blueprint_audit") or {}).get("local_audit") or {}).get("lines"),
            }
            state["checkpoints"].append(cp)
            state["last_checkpoint_epoch"] = time.time()
            made = label
        except Exception as e:
            err = gc.redact_variants(f"checkpoint {label}: {e}", sec, all_pw)[0][:240]
            state.setdefault("errors", []).append(err)
    state["errors"] = (state.get("errors") or [])[-20:]
    state["updated_utc"] = gc.iso_utc()
    try:
        gc.write_json(_collector_path(root), state, root=root, what="collector state")
    except (OSError, gc.SafetyError):
        pass
    return state, made


def cmd_record_watch(args) -> int:
    root = Path(args.root).expanduser()
    session_id = getattr(args, "session", None)
    session = _read_json_file(_session_path(root)) or {}
    if not session_id or session.get("session_id") != session_id:
        print(f"collector: session {session_id!r} not active in {_session_path(root)}")
        return 1
    state = _read_json_file(_collector_path(root)) or {}
    if state.get("session_id") != session_id:
        state = {"session_id": session_id, "checkpoints": []}
    state["pid"] = os.getpid()
    poll = max(0.5, min(5.0, float(session.get("heartbeat_seconds") or 2.0)))
    while True:
        cur = _read_json_file(_session_path(root)) or {}
        if cur.get("session_id") != session_id or not cur.get("active") or cur.get("stop_requested"):
            break
        try:
            state, _made = _collector_tick(root, cur, state)
        except Exception as e:
            state = state or {"session_id": session_id, "checkpoints": []}
            state.setdefault("errors", []).append(str(e)[:240])
            state["updated_utc"] = gc.iso_utc()
            try:
                gc.write_json(_collector_path(root), state, root=root, what="collector state")
            except (OSError, gc.SafetyError):
                pass
        deadline = time.time() + poll
        stop = False
        while time.time() < deadline:
            cur2 = _read_json_file(_session_path(root)) or {}
            if cur2.get("session_id") != session_id or not cur2.get("active") or cur2.get("stop_requested"):
                stop = True
                break
            time.sleep(0.25)
        if stop:
            break
    state = state or {"session_id": session_id, "checkpoints": []}
    state["stopped_utc"] = gc.iso_utc()
    state["pid"] = None
    try:
        gc.write_json(_collector_path(root), state, root=root, what="collector state")
    except (OSError, gc.SafetyError):
        pass
    return 0


def cmd_record_start(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    protected_ids = _start_protected_ids(rt)
    if protected_ids is None:
        return 2
    existing = _read_json_file(_session_path(root)) or {}
    if existing.get("active") and _pid_is_our_python(existing.get("collector_pid")):
        print(f"recording session already active: {existing.get('session_id')} "
              f"(collector pid {existing.get('collector_pid')}); run `record stop` first")
        return 1
    state = _read_state(root)
    if state and any(isinstance(p, int) and gc.pid_alive(p) for p in (state.get("pids") or {}).values()):
        print("already running: run `g4_realclient.py stop` or `record stop` first")
        print(f"current run: {state.get('run_id')} pids={state.get('pids')}")
        return 1
    saved, _saved_issues, saved_rc = _resolve_start_saved_dir(args)
    if saved_rc:
        return saved_rc

    session_id = gc.stamp_utc()
    before_label = getattr(args, "before", None) or f"00-before-{session_id}"
    gc.validate_label(before_label, "before snapshot label")
    try:
        bdoc = build_snapshot_doc(rt, sec, creds, before_label)
    except Exception as e:
        print(f"baseline snapshot failed: {gc.redact(str(e)[:300], sec)}")
        return 1
    before_out = Path(rt["paths"]["snapshots"]) / f"{before_label}.json"
    write_snapshot_doc(before_out, bdoc, sec, _account_passwords(creds, sec), root=root)
    print(f"baseline snapshot: {before_label} -> {before_out}")

    start_args = argparse.Namespace(
        saved_dir=str(saved),
        second_login_policy=getattr(args, "second_login_policy", "takeover"),
        lease_secs=getattr(args, "lease_secs", 300),
        skip_preflight=bool(getattr(args, "skip_preflight", False)),
        root=str(root),
    )
    rc_start = cmd_start(start_args)
    if rc_start != 0:
        return rc_start
    state = _read_state(root) or {}
    run_id = state.get("run_id")
    run_dir = state.get("run_dir")

    started_label = getattr(args, "after_start", None) or f"01-started-{session_id}"
    gc.validate_label(started_label, "post-start snapshot label")
    try:
        sdoc = build_snapshot_doc(rt, sec, creds, started_label)
        write_snapshot_doc(
            Path(rt["paths"]["snapshots"]) / f"{started_label}.json", sdoc, sec,
            _account_passwords(creds, sec), root=root,
        )
        print(f"post-start snapshot: {started_label}")
    except Exception as e:
        print(f"warning: post-start snapshot failed: {gc.redact(str(e)[:240], sec)}")
        started_label = None

    bundle_name = getattr(args, "bundle", None) or f"g4-session-{session_id}"
    gc.validate_label(bundle_name, "bundle name")
    collector_log = (Path(run_dir) / "collector.log") if run_dir else (Path(rt["paths"]["root"]) / f"collector-{session_id}.log")
    try:
        collector_log = Path(gc.validate_workspace_path(collector_log, root, what="collector log path"))
    except gc.SafetyError as e:
        print(f"refusing collector log path: {e}")
        return 2
    session_doc = {
        "schema_version": 1,
        "session_id": session_id,
        "active": True,
        "started_utc": gc.iso_utc(),
        "started_epoch": time.time(),
        "run_id": run_id,
        "run_dir": run_dir,
        "before_label": before_label,
        "started_label": started_label,
        "after_label": None,
        "bundle": bundle_name,
        "collector_log": str(collector_log),
        "collector_pid": None,
        "snapshot_interval_seconds": float(getattr(args, "snapshot_interval_seconds", 60.0)),
        "heartbeat_seconds": float(getattr(args, "heartbeat_seconds", 2.0)),
    }
    gc.write_json(_session_path(root), session_doc, root=root, what="recording session state")
    try:
        pid = _spawn_collector(root, session_id, collector_log)
        session_doc["collector_pid"] = pid
    except Exception as e:
        session_doc["collector_error"] = str(e)[:240]
        print(f"warning: collector failed to start: {e}")
    gc.write_json(_session_path(root), session_doc, root=root, what="recording session state")
    print("")
    print(f"RECORDING STARTED  session={session_id}  run_id={run_id}  bundle={bundle_name}")
    print(f"  before snapshot: {before_label}  started snapshot: {started_label or 'n/a'}")
    print(f"  periodic DB checkpoints every {session_doc['snapshot_interval_seconds']:g}s (collector pid {session_doc.get('collector_pid')})")
    print(f"  captures: {Path(rt['paths']['data']) / 'logs' / 'mitm-*.log'}")
    print(f"  logs: {run_dir}")
    print(f"  collector log: {collector_log}")
    print("  Blueprint (optional admin actions): python tools/realclient/g4_realclient.py blueprint start")
    print("  Launch the patched private client now, play, then stop recording with:")
    print(f"    python tools/realclient/g4_realclient.py record stop --bundle {bundle_name}")
    return 0


def cmd_record_stop(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    session = _read_json_file(_session_path(root)) or {}
    if not session or not session.get("session_id"):
        print("no recording session found; run `record start` first")
        return 1
    session_id = session["session_id"]
    already_stopped = bool(session.get("stopped_utc")) and not session.get("active")
    if already_stopped and not getattr(args, "force", False):
        print(f"recording session {session_id} already stopped at {session.get('stopped_utc')}; use --force to re-finalize")
        return 1

    session["active"] = False
    session["stop_requested"] = True
    session["stop_requested_utc"] = gc.iso_utc()
    gc.write_json(_session_path(root), session, root=root, what="recording session state")
    pid = session.get("collector_pid")
    if pid and _pid_is_our_python(pid):
        deadline = time.time() + max(4.0, float(session.get("heartbeat_seconds") or 2.0) + 4.0)
        while time.time() < deadline and _pid_is_our_python(pid):
            time.sleep(0.25)
        if _pid_is_our_python(pid):
            session["collector_stop"] = _terminate_own_python(pid)
        else:
            session["collector_stop"] = "stopped"
    else:
        cdoc = _read_json_file(_collector_path(root)) or {}
        session["collector_stop"] = "stopped" if cdoc.get("stopped_utc") else "not-running"

    after_label = getattr(args, "after", None) or f"99-after-{session_id}"
    gc.validate_label(after_label, "after snapshot label")
    try:
        adoc = build_snapshot_doc(rt, sec, creds, after_label)
        write_snapshot_doc(
            Path(rt["paths"]["snapshots"]) / f"{after_label}.json", adoc, sec,
            _account_passwords(creds, sec), root=root,
        )
        print(f"final snapshot: {after_label}")
    except Exception as e:
        print(f"warning: final snapshot failed: {gc.redact(str(e)[:240], sec)}")
        after_label = None

    try:
        cmd_stop(argparse.Namespace(root=str(root)))
    except Exception as e:
        print(f"warning: server stop failed: {gc.redact(str(e)[:200], sec)}")

    collector = _read_json_file(_collector_path(root)) or {}
    if collector.get("session_id") != session_id:
        collector = {}
    bundle_name = getattr(args, "bundle", None) or session.get("bundle") or f"g4-session-{session_id}"
    gc.validate_label(bundle_name, "bundle name")
    session.update({
        "active": False,
        "stop_requested": True,
        "stopped_utc": gc.iso_utc(),
        "after_label": after_label,
        "bundle": bundle_name,
        "collector_summary": {
            "checkpoints": collector.get("checkpoints") or [],
            "captures_seen": collector.get("captures_seen", 0),
            "errors": collector.get("errors") or [],
        },
    })
    gc.write_json(_session_path(root), session, root=root, what="recording session state")

    rc = 0
    if getattr(args, "no_analyze", False):
        print(f"recording stopped; before={session.get('before_label')} after={after_label}; analyze skipped (--no-analyze)")
    else:
        evidence = getattr(args, "evidence_dir", None)
        an_args = argparse.Namespace(
            root=str(root), bundle=bundle_name, before=session.get("before_label"), after=after_label,
            run=session.get("run_id"), runs=None, all_runs=False, evidence_dir=evidence,
            force=bool(getattr(args, "force", False)),
            segment_gap_seconds=getattr(args, "segment_gap_seconds", 300.0),
            allow_no_captures=True,
        )
        rc = cmd_analyze(an_args)
        ev_dir = Path(evidence).expanduser() if evidence else Path(rt.get("evidence_dir") or gc.DEFAULT_EVIDENCE)
        session["analyze_rc"] = rc
        session["bundle_path"] = str(ev_dir / "sessions" / bundle_name)
        gc.write_json(_session_path(root), session, root=root, what="recording session state")
        print(f"return this bundle: {session['bundle_path']}")
    print(f"recording stopped: session={session_id} before={session.get('before_label')} after={after_label} "
          f"checkpoints={len((collector.get('checkpoints') or []))} collector={session.get('collector_stop')}")
    return rc


def cmd_record_status(args) -> int:
    root = Path(args.root).expanduser()
    session = _read_json_file(_session_path(root))
    if not session:
        print("recording: no session recorded (use `record start --saved-dir ...`)")
        return 0
    collector = _read_json_file(_collector_path(root)) or {}
    active = bool(session.get("active"))
    pid = session.get("collector_pid")
    alive = _pid_is_our_python(pid)
    print(f"recording session: {session.get('session_id')}  active={active}  run_id={session.get('run_id')}")
    print(f"  started: {session.get('started_utc')}  stopped: {session.get('stopped_utc')}  bundle: {session.get('bundle')}")
    print(f"  collector: pid={pid} alive={alive} heartbeat={collector.get('heartbeat_utc')} ticks={collector.get('ticks')} "
          f"captures_seen={collector.get('captures_seen', 0)} checkpoints={len(collector.get('checkpoints') or [])}")
    if collector.get("checkpoints"):
        cp = collector["checkpoints"][-1]
        print(f"  latest checkpoint: {cp.get('label')} @ {cp.get('captured_utc')} state_rev={cp.get('state_rev')}")
    print(f"  snapshots: before={session.get('before_label')} started={session.get('started_label')} after={session.get('after_label')}")
    if session.get("bundle_path"):
        print(f"  bundle: {session.get('bundle_path')} (analyze_rc={session.get('analyze_rc')})")
    return 0


def cmd_record(args) -> int:
    action = getattr(args, "action", None)
    if action == "start":
        return cmd_record_start(args)
    if action == "stop":
        return cmd_record_stop(args)
    if action == "status":
        return cmd_record_status(args)
    if action == "_watch":
        return cmd_record_watch(args)
    print(f"unknown record action: {action}")
    return 2


def _copy_to_clipboard(text: str) -> bool:
    if os.name == "nt":
        candidates = [["clip"]]
    elif sys.platform == "darwin":
        candidates = [["pbcopy"]]
    else:
        candidates = [["wl-copy"], ["xclip", "-selection", "clipboard"], ["xsel", "--clipboard", "--input"]]
    for cmd in candidates:
        try:
            r = subprocess.run(cmd, input=text, text=True, capture_output=True, timeout=10)
            if r.returncode == 0:
                return True
        except Exception:
            continue
    return False


def cmd_credentials(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    if getattr(args, "blueprint_owner", False):
        path = Path(rt["paths"]["data"]) / "blueprint" / "bootstrap-owner-password.txt"
        label = "blueprint-owner"
        username = "owner"
        account_id = None
        if not path.is_file():
            print(f"Blueprint owner bootstrap file not found: {path}")
            print("If the owner password was already changed, use that password (it is not stored here).")
            return 1
        secret = path.read_text(encoding="utf-8", errors="replace").strip()
    else:
        label = getattr(args, "label", None) or "primary"
        acct = next((a for a in (creds.get("accounts") or []) if a.get("label") == label), None)
        if acct is None:
            print(f"no account labelled {label!r} in the restricted credential file")
            return 1
        username = acct.get("username")
        account_id = acct.get("account_id")
        secret = acct.get("password") or ""
        path = Path(rt["paths"]["credentials"])

    if getattr(args, "copy_password", False):
        if not secret:
            print(f"no password value available for {label}")
            return 1
        if not _copy_to_clipboard(secret):
            print(f"could not copy the {label} password to the clipboard; open the restricted file locally in a text editor instead")
            return 1
        print(f"password copied to clipboard for {label} (username={username}); clear the clipboard after use")
    else:
        print(f"{label}: username={username}" + (f" account_id={account_id}" if account_id else ""))
        print(f"  restricted file: {path}")
        print("  password not shown; add --copy-password to copy it to the clipboard without printing")
    return 0


# ---------------------------------------------------------------------------
# blueprint (DB-mode admin UI for Welcome/Sparrow Post mail checks)
# ---------------------------------------------------------------------------

BLUEPRINT_PORTS = list(range(8787, 8797))


def _bp_state_path(root) -> Path:
    return Path(root) / "run" / "blueprint.json"


def _blueprint_env(rt, paths, ports, port, sec, service_token_doc, protected_ids) -> dict:
    """Environment for Blueprint; protected account IDs come from trusted config."""
    bp_env = {
        "TINSLEY_DATA_DIR": paths["data"],
        "TINSLEY_BLUEPRINT_DB_MODE": "1",
        "TINSLEY_BLUEPRINT_DATABASE_URL": gc.role_url(sec, "blueprint", rt["database"]),
        "TINSLEY_BLUEPRINT_ENVIRONMENT": "isolated",
        "TINSLEY_BLUEPRINT_HOST": "127.0.0.1",
        "TINSLEY_BLUEPRINT_PORT": str(port),
        "TINSLEY_BLUEPRINT_REPO_ROOT": str(gc.REPO),
        "TINSLEY_BLUEPRINT_WEB_DIR": str(gc.REPO / "crates" / "tinsley-blueprint" / "web" / "dist"),
        "TINSLEY_BLUEPRINT_GATEWAY_BIN": str(Path(paths["bin"]) / "tinsley-server.exe"),
        "TINSLEY_BLUEPRINT_RECORDER_BIN": str(Path(paths["bin"]) / "tinsley-server.exe"),
        "TINSLEY_BLUEPRINT_DISABLE_SYS_PROBE": "1",
        "TINSLEY_SERVER_ACCOUNT_API_URL": f"http://127.0.0.1:{ports['account_api']}",
        "RUST_LOG": "info",
    }
    if service_token_doc is not None:
        bp_env["TINSLEY_SERVER_SERVICE_TOKEN"] = service_token_doc["token"]
    if protected_ids:
        bp_env[gc.PROTECTED_ACCOUNT_IDS_ENV] = ",".join(protected_ids)
    return bp_env


def cmd_blueprint(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, _creds = _load_all(root)
    paths = rt["paths"]
    ports = rt["ports"]
    bp_exe = Path(paths["bin"]) / "tinsley-blueprint.exe"
    state_path = _bp_state_path(root)
    if args.action == "status":
        state = None
        if state_path.is_file():
            try:
                state = json.loads(state_path.read_text(encoding="utf-8"))
            except Exception:
                state = None
        if not state:
            print("blueprint: not started (no run/blueprint.json)")
            return 0
        pid = state.get("pid")
        img = gc.pid_image(pid) if isinstance(pid, int) else None
        print(f"blueprint: pid={pid} alive={img is not None} ours={bool(img and gc.same_path(img, bp_exe))}")
        print(f"  port {state.get('port')}: {'up' if gc.port_in_use(state.get('port')) else 'down'}")
        print(f"  log: {state.get('log')}")
        return 0
    if args.action == "stop":
        if not state_path.is_file():
            print("blueprint: no recorded process")
            return 0
        try:
            state = json.loads(state_path.read_text(encoding="utf-8"))
        except Exception:
            state = {}
        pid = state.get("pid")
        note = _terminate_pid(pid, bp_exe) if isinstance(pid, int) else "no-pid"
        state["stopped_utc"] = gc.iso_utc()
        gc.write_json(state_path, state, root=root, what="blueprint state")
        print(f"blueprint stop: {note}")
        return 0 if note in ("stopped", "not-running", "no-pid") else 1
    # start
    if not bp_exe.is_file():
        print(f"blueprint binary missing: {bp_exe}")
        return 2
    if state_path.is_file():
        try:
            old = json.loads(state_path.read_text(encoding="utf-8"))
        except Exception:
            old = {}
        opid = old.get("pid")
        if isinstance(opid, int) and gc.pid_image(opid) is not None:
            print("blueprint already running: run `g4_realclient.py blueprint stop` first")
            return 1
    port = None
    wanted = int(args.port) if args.port else 8787
    for cand in [wanted] + [p for p in BLUEPRINT_PORTS if p != wanted]:
        if not gc.port_in_use(cand):
            port = cand
            break
    if port is None:
        print("blueprint: no free loopback port in 8787..8796")
        return 1
    run_dir = Path(paths["root"]) / "logs" / "blueprint"
    try:
        run_dir = Path(gc.validate_workspace_path(run_dir, root, what="blueprint log directory"))
    except gc.SafetyError as e:
        print(f"blueprint: refusing to start: {e}")
        return 2
    run_dir.mkdir(parents=True, exist_ok=True)
    log_path = run_dir / f"blueprint-{gc.stamp_utc()}.log"
    # Protected account UUIDs are part of the trusted local config (runtime.json
    # field or realclient-local.json). Refuse to start Blueprint fail-closed if
    # they are missing or invalid so no unconfigured owner safeguard can run.
    try:
        protected_ids = gc.protected_account_ids(rt=rt, required=True)
    except gc.SafetyError as e:
        print(f"blueprint: refusing to start fail-closed: {e}")
        return 2
    # Account API configuration (G4-BP-003): Blueprint must be started with the
    # loopback account API URL and the least-privilege service token, otherwise
    # every account mutation fails closed with "server account API unavailable".
    # The token is read from the restricted runtime secrets file outside the
    # repository and is never printed.
    service_token_doc = None
    service_token_error = None
    try:
        service_token_doc = gc.load_blueprint_service_token(root)
    except gc.SafetyError as e:
        service_token_error = str(e)
    extra_secrets = gc.blueprint_service_token_secrets(service_token_doc or {}) + tuple(protected_ids)
    account_api_url = f"http://127.0.0.1:{ports['account_api']}"
    bp_env = _blueprint_env(rt, paths, ports, port, sec, service_token_doc, protected_ids)
    env = gc.clean_env(bp_env)
    flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    logf = open(log_path, "w", encoding="utf-8", errors="replace")
    proc = None
    try:
        proc = subprocess.Popen([str(bp_exe)], cwd=str(gc.REPO), env=env, stdout=logf, stderr=subprocess.STDOUT, creationflags=flags)
        if not _wait_ports((port,), proc=proc, timeout=35):
            print("blueprint failed to start:")
            print(gc.redact(_tail(log_path, 800), sec, extra_secrets))
            if proc.poll() is None:
                _terminate_pid(proc.pid, bp_exe)
            return 1
    finally:
        logf.close()
    gc.write_json(state_path, {
        "schema_version": 1,
        "pid": proc.pid,
        "port": port,
        "started_utc": gc.iso_utc(),
        "log": str(log_path),
        "database": rt["database"],
        "shared_dir": str(Path(paths["data"]) / "blueprint"),
        "account_api_url": account_api_url,
        "account_api_configured": bool(service_token_doc),
        "service_client_id": (service_token_doc or {}).get("client_id"),
        "service_token_file": str(gc.blueprint_service_token_path(root)),
        "protected_accounts_count": len(protected_ids),
    }, root=root, what="blueprint state")
    print(f"blueprint DB mode started: pid={proc.pid} url=http://127.0.0.1:{port}/")
    print(f"  database: {rt['database']} (role tinsley_blueprint, schema {rt.get('schema_version')})")
    print(f"  shared dir: {Path(paths['data']) / 'blueprint'}")
    print(f"  log: {log_path}")
    print(f"  protected accounts: {len(protected_ids)} configured (values not shown)")
    print(f"  account API: {account_api_url} configured={bool(service_token_doc)}"
          + (f" client={service_token_doc['client_id']} scopes={','.join(service_token_doc.get('scopes') or [])}" if service_token_doc else ""))
    if service_token_doc is None:
        print(f"  WARNING: account mutations will fail closed: {service_token_error}")
        print("  run `python tools/realclient/prepare_g4_realclient.py --prepare` to provision the service token")
    boot = Path(paths["data"]) / "blueprint" / "bootstrap-owner-password.txt"
    if boot.is_file():
        print(f"  first-run owner credentials written to {boot} (value not printed; outside the repo)")
    else:
        print("  owner login uses the existing Blueprint admins.json in the shared dir")
    print("  stop with: python tools/realclient/g4_realclient.py blueprint stop")
    return 0


def cmd_preflight(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, _creds = _load_all(root)
    ports = rt["ports"]
    state = _read_state(root) or {}
    logs = state.get("logs") or {}
    run_dir = Path(state.get("run_dir") or rt["paths"]["logs"])
    ps_log = logs.get("ps") or str(run_dir / "ps.log")
    rec_log = logs.get("recorder") or str(run_dir / "recorder.log")
    cmd = [
        sys.executable, str(gc.CAPTURE_DIR / "recording_preflight.py"), "--mode", args.mode,
        "--ps-http-port", str(ports["ps_http"]), "--ps-gate-port", str(ports["ps_gate"]),
        "--recorder-port", str(ports["recorder"]), "--recorder-http-port", str(ports["recorder_http"]),
        "--recorder-log", rec_log, "--server-log", ps_log,
        "--data-dir", rt["paths"]["data"],
    ]
    if args.mode == "live":
        if args.wait_seconds is not None:
            cmd += ["--wait-seconds", str(args.wait_seconds)]
        if args.sample_seconds is not None:
            cmd += ["--sample-seconds", str(args.sample_seconds)]
        if args.require_login:
            cmd += ["--require-login"]
    try:
        r = subprocess.run(cmd, cwd=str(gc.REPO), capture_output=True, text=True, timeout=180)
    except Exception as e:
        print(f"preflight could not run: {e}")
        return 1
    out = gc.redact_variants(((r.stdout or "") + (r.stderr or "")).strip(), sec)[0]
    print(out[-3000:])
    return r.returncode


# ---------------------------------------------------------------------------
def build_parser():
    ap = argparse.ArgumentParser(prog="g4_realclient.py", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--root", default=str(gc.DEFAULT_ROOT))
    sub = ap.add_subparsers(dest="command", required=True)

    p = sub.add_parser("start", help="start DB-mode PS + recorder")
    p.add_argument("--saved-dir", required=True, help="patched private client Saved dir (never the official Saved dir)")
    p.add_argument("--second-login-policy", choices=["takeover", "reject"], default="takeover")
    p.add_argument("--lease-secs", type=int, default=300)
    p.add_argument("--skip-preflight", action="store_true")
    p.set_defaults(func=cmd_start)

    p = sub.add_parser("stop", help="stop the recorded run PIDs")
    p.set_defaults(func=cmd_stop)

    p = sub.add_parser("status", help="show processes/ports/logs")
    p.set_defaults(func=cmd_status)

    p = sub.add_parser("snapshot", help="read-only DB snapshot")
    p.add_argument("--label", required=True)
    p.add_argument("--account", default=None)
    p.add_argument("--out", default=None)
    p.set_defaults(func=cmd_snapshot)

    p = sub.add_parser("diff", help="diff two DB snapshots")
    p.add_argument("--before", required=True)
    p.add_argument("--after", required=True)
    p.add_argument("--json", default=None)
    p.set_defaults(func=cmd_diff)

    p = sub.add_parser("blueprint", help="start/stop/status Blueprint DB-mode admin UI (Welcome/Sparrow Post mail checks)")
    p.add_argument("action", choices=["start", "status", "stop"])
    p.add_argument("--port", type=int, default=None, help="preferred loopback port (default 8787; falls back 8787..8796)")
    p.set_defaults(func=cmd_blueprint)

    p = sub.add_parser("preflight", help="run recording preflight (live path check)")
    p.add_argument("--mode", choices=["prestart", "live"], default="live")
    p.add_argument("--wait-seconds", type=float, default=None)
    p.add_argument("--sample-seconds", type=int, default=None)
    p.add_argument("--require-login", action="store_true")
    p.set_defaults(func=cmd_preflight)

    p = sub.add_parser("analyze", help="bundle a recorded session (redacted captures/logs, DB diff, reconstruction report)")
    p.add_argument("--bundle", required=True)
    p.add_argument("--before", default=None)
    p.add_argument("--after", default=None)
    p.add_argument("--run", default=None, help="run id (defaults to the recorded/latest run)")
    p.add_argument("--runs", default=None, help="comma-separated run ids to combine (restart segmentation)")
    p.add_argument("--all-runs", action="store_true", help="combine every recorded run in chronological order")
    p.add_argument("--segment-gap-seconds", type=float, default=300.0,
                   help="idle gap (seconds) that splits a capture without login markers (default 300)")
    p.add_argument("--allow-no-captures", action="store_true",
                   help="still write the bundle when no mitm capture exists (diff/logs/report only)")
    p.add_argument("--evidence-dir", default=None)
    p.add_argument("--force", action="store_true")
    p.set_defaults(func=cmd_analyze)

    p = sub.add_parser("record", help="automated session recording: start (baseline snapshot + stack + collector), status, stop (final snapshot + stop + analyze)")
    p.add_argument("action", choices=["start", "stop", "status", "_watch"])
    p.add_argument("--saved-dir", default=None, help="patched private client Saved dir (required for start)")
    p.add_argument("--second-login-policy", choices=["takeover", "reject"], default="takeover")
    p.add_argument("--lease-secs", type=int, default=300)
    p.add_argument("--skip-preflight", action="store_true")
    p.add_argument("--bundle", default=None, help="bundle name (default g4-session-<session id>)")
    p.add_argument("--before", default=None, help="override baseline snapshot label")
    p.add_argument("--after", default=None, help="override final snapshot label")
    p.add_argument("--after-start", default=None, help="override post-start snapshot label")
    p.add_argument("--evidence-dir", default=None)
    p.add_argument("--snapshot-interval-seconds", type=float, default=60.0,
                   help="periodic DB checkpoint interval while recording (default 60s)")
    p.add_argument("--heartbeat-seconds", type=float, default=2.0,
                   help="collector heartbeat/poll interval (default 2s)")
    p.add_argument("--segment-gap-seconds", type=float, default=300.0)
    p.add_argument("--no-analyze", action="store_true", help="stop without building the evidence bundle")
    p.add_argument("--force", action="store_true", help="replace an existing bundle / re-finalize a stopped session")
    p.add_argument("--session", default=None, help=argparse.SUPPRESS)
    p.set_defaults(func=cmd_record)

    p = sub.add_parser("credentials", help="show disposable account username or copy password to clipboard without printing it")
    p.add_argument("--label", default="primary")
    p.add_argument("--blueprint-owner", action="store_true", help="use the Blueprint first-run bootstrap owner password file")
    p.add_argument("--copy-password", action="store_true", help="copy the secret to the clipboard without printing it")
    p.set_defaults(func=cmd_credentials)
    return ap


def main(argv=None) -> int:
    args = build_parser().parse_args(argv)
    try:
        return args.func(args)
    except gc.SafetyError as e:
        print(f"error: {e}")
        return 2


if __name__ == "__main__":
    sys.exit(main())

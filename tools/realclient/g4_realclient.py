#!/usr/bin/env python3
"""Operate the prepared G4 real-client environment (servers never the game).

Commands:
  start     launch the DB-mode PS (tinsley-server) on the internal gate and the
            MITM recorder on the client-facing gate/HTTP ports, then run
            recording_preflight --mode prestart
  status    show processes, ports, logs and captures
  stop      stop only the PIDs recorded by start (verified executable path)
  snapshot  read-only PostgreSQL snapshot (revision, documents, table counts,
            mail/session state) for the disposable test accounts
  diff      diff two snapshots
  preflight run recording_preflight (prestart or live path check)
  analyze   bundle one recorded session: redacted capture copies, timeline and
            gameplay/session reports from the existing G1+ tools, server logs,
            optional DB snapshot diff and secret-leak checks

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


# ---------------------------------------------------------------------------
# start / stop / status
# ---------------------------------------------------------------------------

def cmd_start(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    paths = rt["paths"]
    ports = rt["ports"]
    state = _read_state(root)
    if state and any(isinstance(p, int) and gc.pid_alive(p) for p in (state.get("pids") or {}).values()):
        print("already running: run `g4_realclient.py stop` first")
        print(f"current run: {state.get('run_id')} pids={state.get('pids')}")
        return 1

    # saved dir: required, must be the patched private client, never official
    if not args.saved_dir:
        print("--saved-dir is required: the DB-mode PS refuses to serve the manifest without TINSLEY_SAVED_DIR")
        print(f"pass the patched private client Saved dir (e.g. {gc.PS_SAVED})")
        return 2
    saved = Path(args.saved_dir).expanduser()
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
        return 2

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
    run_dir.mkdir(parents=True, exist_ok=True)
    ps_log = run_dir / "ps.log"
    rec_log = run_dir / "recorder.log"

    base = {
        "TINSLEY_DATA_DIR": paths["data"],
        "TINSLEY_GATE_HOST": "127.0.0.1",
        "TINSLEY_PUBLIC_HOST": "127.0.0.1",
        "TINSLEY_HTTP_HOST": "127.0.0.1",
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
        gc.write_json(_state_path(root), state_doc)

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
                gc.write_json(_state_path(root), state_doc)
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
    gc.write_json(_state_path(root), state)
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


def _aid(value: str) -> str:
    return gc.validate_uuid(value, "account id")


def _ts(col: str) -> str:
    return f"to_char({col} AT TIME ZONE 'UTC', {TS_FMT})"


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
        "SELECT domain, doc_rev, octet_length(doc::text) AS bytes, md5(doc::text) AS md5 "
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
    }


def cmd_snapshot(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    label = gc.validate_label(args.label, "snapshot label")
    if args.account is not None:
        gc.validate_label(args.account, "account label")
    if args.out:
        issues = gc.protected_path_issues(args.out)
        if issues:
            print("refusing snapshot output path:")
            for i in issues:
                print(" - " + i)
            return 2
    labels = [a for a in creds.get("accounts", []) if (not args.account or a["label"] == args.account)]
    if not labels:
        print("no accounts matched; is the runtime prepared?")
        return 1
    doc = {
        "schema_version": gc.BUNDLE_SCHEMA,
        "kind": "g4-realclient-db-snapshot",
        "label": label,
        "captured_utc": gc.iso_utc(),
        "database": gc.validate_database_name(rt["database"]),
        "accounts": {},
    }
    for acct in labels:
        doc["accounts"][acct["label"]] = snapshot_account(sec, doc["database"], acct)
    out = Path(args.out) if args.out else Path(rt["paths"]["snapshots"]) / f"{label}.json"
    gc.write_json(out, doc)
    print(f"snapshot {label} -> {out}")
    for label, a in doc["accounts"].items():
        acc = a.get("account") or {}
        c = a.get("table_counts") or {}
        nonempty = ", ".join(f"{k}={v}" for k, v in c.items() if v)
        print(f"  {label} {a.get('username')}: state_rev={acc.get('state_rev')} status={acc.get('status')} "
              f"docs={len(a.get('documents') or [])} tables[{nonempty or 'empty'}] "
              f"welcome={len(a.get('welcome_deliveries') or [])} admin_mail={len(a.get('admin_mail') or [])}")
    return 0


def _doc_map(acct):
    return {d["domain"]: d for d in (acct.get("documents") or [])}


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
    return {
        "state_rev": {"before": b_acc.get("state_rev"), "after": a_acc.get("state_rev"),
                      "delta": (a_acc.get("state_rev") or 0) - (b_acc.get("state_rev") or 0)},
        "status": {"before": b_acc.get("status"), "after": a_acc.get("status")},
        "progress_before": before.get("progress"),
        "progress_after": after.get("progress"),
        "documents_changed": changed_docs,
        "table_count_deltas": count_delta,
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
           "database": bdoc.get("database"), "accounts": {}}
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
        print(f"    welcome mail: {len(d['welcome_before'] or [])} -> {len(d['welcome_after'] or [])}; "
              f"admin mail: {len(d['admin_mail_before'] or [])} -> {len(d['admin_mail_after'] or [])}")
    if args.json:
        gc.write_json(Path(args.json), out)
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
    shutil.copyfile(src, dst)
    hits = gc.scrub_file(dst, sec, extra)
    return hits, had_secret


def cmd_analyze(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, creds = _load_all(root)
    bundle_name = gc.validate_label(args.bundle, "bundle name")
    for lbl in (args.before, args.after):
        if lbl is not None:
            gc.validate_label(lbl, "snapshot label")
    data_dir = Path(rt["paths"]["data"])
    evidence = Path(args.evidence_dir).expanduser() if args.evidence_dir else Path(rt.get("evidence_dir") or gc.DEFAULT_EVIDENCE)
    ev_issues = gc.protected_path_issues(evidence)
    if ev_issues:
        print("refusing evidence dir:")
        for i in ev_issues:
            print(" - " + i)
        return 2
    bundle = evidence / "sessions" / bundle_name
    if bundle.exists() and any(bundle.rglob("*")):
        if not args.force:
            print(f"bundle dir exists: {bundle} (use --force to replace)")
            return 1
        shutil.rmtree(bundle)
    (bundle / "captures").mkdir(parents=True, exist_ok=True)
    (bundle / "logs").mkdir(parents=True, exist_ok=True)
    (bundle / "context").mkdir(parents=True, exist_ok=True)

    state = _read_state(root) or {}
    run_id = args.run or state.get("run_id")
    if run_id is not None:
        gc.validate_label(run_id, "run id")
    since = None
    for cand in sorted((Path(rt["paths"]["root"]) / "logs").glob("run-*/ps.log"), key=lambda p: p.stat().st_mtime, reverse=True):
        run_name = cand.parent.name.replace("run-", "")
        if run_id is None or run_name == run_id:
            if run_id is None:
                run_id = run_name
            since = cand.parent.stat().st_mtime - 5
            break
    if since is None and state.get("started_epoch"):
        since = float(state["started_epoch"]) - 5

    logs = sorted(data_dir.glob("logs/mitm-*.log"), key=lambda p: p.stat().st_mtime) if (data_dir / "logs").is_dir() else []
    if since is not None:
        logs = [p for p in logs if p.stat().st_mtime >= since]
    if not logs:
        print(f"no mitm-*.log found in {data_dir / 'logs'} for run {run_id or 'latest'}")
        return 1

    all_pw = _account_passwords(creds, sec)
    copied = []
    redactions = 0
    found_sources = []
    for p in logs:
        dst = bundle / "captures" / p.name
        hits, had = _copy_and_scrub(p, dst, sec, all_pw)
        redactions += hits
        if had:
            found_sources.append(p.name)
        copied.append(dst)

    run_logs = []
    for cand in sorted((Path(rt["paths"]["root"]) / "logs").glob("run-*/ps.log"), key=lambda p: p.stat().st_mtime, reverse=True):
        if run_id and cand.parent.name == f"run-{run_id}":
            for name in ("ps.log", "recorder.log"):
                src = cand.parent / name
                if src.is_file():
                    dst = bundle / "logs" / name
                    hits, had = _copy_and_scrub(src, dst, sec, all_pw)
                    redactions += hits
                    if had:
                        found_sources.append(src.name)
                    run_logs.append(dst)
            break
    if not run_logs:
        # fall back to the most recent run directory
        for cand in sorted((Path(rt["paths"]["root"]) / "logs").glob("run-*/ps.log"), key=lambda p: p.stat().st_mtime, reverse=True)[:1]:
            for name in ("ps.log", "recorder.log"):
                src = cand.parent / name
                if src.is_file():
                    dst = bundle / "logs" / name
                    hits, had = _copy_and_scrub(src, dst, sec, all_pw)
                    redactions += hits
                    if had:
                        found_sources.append(src.name)
                    run_logs.append(dst)

    # Safe context copies for independent reconstruction (no credentials).
    gc.write_json(bundle / "context" / "runtime.json", rt)
    gc.write_json(bundle / "context" / "run-state.json", state)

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
    rc, out, err = _run_tool([str(gc.CAPTURE_DIR / "analyze_capture.py"), *[str(p) for p in copied]], tool_env)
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
    if args.before and args.after:
        snapdir = Path(rt["paths"]["snapshots"])
        bp, ap = snapdir / f"{args.before}.json", snapdir / f"{args.after}.json"
        if bp.is_file() and ap.is_file():
            bdoc = json.loads(bp.read_text(encoding="utf-8"))
            adoc = json.loads(ap.read_text(encoding="utf-8"))
            snapshot_diff = {
                "before": args.before, "after": args.after,
                "snapshot_before_utc": bdoc.get("captured_utc"),
                "snapshot_after_utc": adoc.get("captured_utc"),
                "accounts": {
                    label: diff_accounts(bdoc["accounts"][label], adoc["accounts"][label])
                    for label in adoc.get("accounts", {}) if label in bdoc.get("accounts", {})
                },
            }
            gc.write_json(bundle / "snapshot-diff.json", snapshot_diff)
        else:
            print(f"warning: snapshot labels not found ({args.before}/{args.after}); bundle without DB diff")

    # Redact tool outputs too (decoded bodies can echo raw credentials).
    outputs_redactions = 0
    for f in sorted(bundle.rglob("*")):
        if f.is_file() and f.name != "bundle.json" and f.suffix.lower() in (".md", ".json", ".txt", ".log"):
            outputs_redactions += gc.scrub_file(f, sec, all_pw)
    redactions += outputs_redactions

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
        "counts": {"captures": len(copied), "logs": len(run_logs)},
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
        "db_snapshot_diff": snapshot_diff,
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
    print(f"  captures={len(copied)} logs={len(run_logs)} event_kinds={kinds}")
    print(f"  secret encodings redacted: {redactions} (source files: {sorted(set(found_sources)) or 'none'})")
    print(f"  secrets remaining in bundle: {remaining or 'none'}")
    if snapshot_diff:
        for label, d in snapshot_diff["accounts"].items():
            sr = d["state_rev"]
            print(f"  DB {label}: state_rev {sr['before']} -> {sr['after']} (delta {sr['delta']}); "
                  f"docs changed: {', '.join(x['domain'] for x in d['documents_changed']) or 'none'}; "
                  f"tables: {', '.join(k for k in d['table_count_deltas'] if any(v for v in d['table_count_deltas'][k].values() if v)) or 'none'}")
    print("  bundle.json + captures/*.timeline.* + *.gameplay-report.* + *.session-reference.md")
    return 0 if not remaining and rc == 0 else 1


# ---------------------------------------------------------------------------
# blueprint (DB-mode admin UI for Welcome/Sparrow Post mail checks)
# ---------------------------------------------------------------------------

BLUEPRINT_PORTS = list(range(8787, 8797))


def _bp_state_path(root) -> Path:
    return Path(root) / "run" / "blueprint.json"


def cmd_blueprint(args) -> int:
    root = Path(args.root).expanduser()
    rt, sec, _creds = _load_all(root)
    paths = rt["paths"]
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
        gc.write_json(state_path, state)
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
    run_dir.mkdir(parents=True, exist_ok=True)
    log_path = run_dir / f"blueprint-{gc.stamp_utc()}.log"
    env = gc.clean_env({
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
        "RUST_LOG": "info",
    })
    flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    logf = open(log_path, "w", encoding="utf-8", errors="replace")
    proc = None
    try:
        proc = subprocess.Popen([str(bp_exe)], cwd=str(gc.REPO), env=env, stdout=logf, stderr=subprocess.STDOUT, creationflags=flags)
        if not _wait_ports((port,), proc=proc, timeout=35):
            print("blueprint failed to start:")
            print(gc.redact(_tail(log_path, 800), sec))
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
    })
    print(f"blueprint DB mode started: pid={proc.pid} url=http://127.0.0.1:{port}/")
    print(f"  database: {rt['database']} (role tinsley_blueprint, schema {rt.get('schema_version')})")
    print(f"  shared dir: {Path(paths['data']) / 'blueprint'}")
    print(f"  log: {log_path}")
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

    p = sub.add_parser("analyze", help="bundle a recorded session")
    p.add_argument("--bundle", required=True)
    p.add_argument("--before", default=None)
    p.add_argument("--after", default=None)
    p.add_argument("--run", default=None, help="run id (defaults to the recorded/latest run)")
    p.add_argument("--evidence-dir", default=None)
    p.add_argument("--force", action="store_true")
    p.set_defaults(func=cmd_analyze)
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

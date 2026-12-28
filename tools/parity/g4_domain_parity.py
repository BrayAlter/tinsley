#!/usr/bin/env python3
"""G4 database-mode gameplay-domain parity harness.

Exercises representative end-to-end gameplay flows against a live, gated
DB-mode server using disposable accounts in the dedicated ``tinsley_g4_parity``
database, authenticates with ``tinsley-tools g4-session``, and compares protocol
responses plus persisted PostgreSQL rows / account-state envelopes with the
accepted file-mode semantics (documented in tools/capture tests and
docs/architecture/PHASE-III-G3-COVERAGE-MATRIX.md).

Secrets (database role passwords, disposable account passwords) are read from
the local secrets file or generated in memory and are never printed, logged, or
written into evidence. Evidence is written only under
``$HOME/tinsley-dev/g4-evidence/parity``.

Usage:
  python tools/parity/g4_domain_parity.py [--domains all|inv,char,...]
                                          [--keep-server]
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets as pysecrets
import shutil
import socket
import subprocess
import sys
import time
import urllib.parse
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
HOME = Path.home()
DEV = HOME / "tinsley-dev"
SECRETS_FILE = DEV / "secrets" / "dev-secrets.json"
PG_BIN = DEV / "postgresql" / "pgsql" / "bin"
PSQL = PG_BIN / "psql.exe"
EVIDENCE = DEV / "g4-evidence" / "parity"
STAGE_DATA_SRC = DEV / "g4-realclient" / "stage" / "data"
DB_NAME = "tinsley_g4_parity"
TOOLS_EXE = REPO / "target" / "release" / "tinsley-tools.exe"
DB_EXE = REPO / "target" / "release" / "tinsley-db.exe"
SERVER_EXE = REPO / "target" / "release" / "tinsley-server.exe"
WELCOME_SUBJECT = "Welcome to Tinsley (G4 parity)"
WELCOME_ATTACHMENTS = [{"item_id": "21100008", "count": 1}]

OWNED_BASE = 7_362_406_472_674_000_000
MAIL_SENTINEL_EXPIRES = 9223372036854775807

sys.path.insert(0, str(REPO / "tools" / "capture"))
try:
    import g4_db_mode as dbmode  # noqa: E402
except Exception:  # pragma: no cover - defensive
    dbmode = None


# ---------------------------------------------------------------------------
# protobuf helpers (same wire primitives as tools/capture tests)
# ---------------------------------------------------------------------------

def vi(n: int) -> bytes:
    out = bytearray()
    n = int(n) & ((1 << 64) - 1)
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def fv(num: int, val: int) -> bytes:
    return vi(num << 3) + vi(val)


def fb(num: int, b) -> bytes:
    if isinstance(b, str):
        b = b.encode()
    return vi((num << 3) | 2) + vi(len(b)) + b


def parse_fields(b: bytes):
    out = []
    i = 0
    n = len(b)
    while i < n:
        tag = 0
        shift = 0
        while True:
            if i >= n:
                return out
            x = b[i]
            i += 1
            tag |= (x & 0x7F) << shift
            shift += 7
            if not (x & 0x80):
                break
        f, wt = tag >> 3, tag & 7
        if wt == 0:
            v = 0
            shift = 0
            while True:
                if i >= n:
                    return out
                x = b[i]
                i += 1
                v |= (x & 0x7F) << shift
                shift += 7
                if not (x & 0x80):
                    break
            out.append((f, 0, v))
        elif wt == 2:
            ln = 0
            shift = 0
            while True:
                if i >= n:
                    return out
                x = b[i]
                i += 1
                ln |= (x & 0x7F) << shift
                shift += 7
                if not (x & 0x80):
                    break
            if i + ln > n:
                return out
            out.append((f, 2, b[i:i + ln]))
            i += ln
        elif wt == 1:
            if i + 8 > n:
                return out
            out.append((f, 1, b[i:i + 8]))
            i += 8
        elif wt == 5:
            if i + 4 > n:
                return out
            out.append((f, 5, b[i:i + 4]))
            i += 4
        else:
            break
    return out


def get_var(b, num, default=None):
    fields = b if isinstance(b, list) else parse_fields(b)
    for f, wt, v in fields:
        if f == num and wt == 0:
            return v
    if num == 1 and default is None:
        return 0
    return default


def get_bytes(b, num):
    fields = b if isinstance(b, list) else parse_fields(b)
    return [v for f, wt, v in fields if f == num and wt == 2]


def role_id_for(account: str) -> int:
    h = 0xCBF29CE484222325
    for b in account.encode():
        h ^= b
        h = (h * 0x100000001B3) & ((1 << 64) - 1)
    return 1_000_000_000 + (h % 3_000_000_000)


def inst(cid: int) -> int:
    return OWNED_BASE + int(cid)


# ---------------------------------------------------------------------------
# secrets / env / process helpers
# ---------------------------------------------------------------------------

def load_secrets() -> dict:
    doc = json.loads(SECRETS_FILE.read_text(encoding="utf-8"))
    return doc


def secret_values(sec: dict, extra=()) -> list[str]:
    vals = []
    for role in (sec.get("roles") or {}).values():
        for k in ("password",):
            v = role.get(k)
            if isinstance(v, str) and v:
                vals.append(v)
    for v in (sec.get("service_tokens") or {}).values():
        if isinstance(v, str) and v:
            vals.append(v)
    for v in extra:
        if isinstance(v, str) and v:
            vals.append(v)
    # URL encodings / base64 / hex variants as well.
    out = set()
    for v in vals:
        out.add(v)
        out.add(urllib.parse.quote(v, safe=""))
        out.add(v.encode().hex())
        import base64
        b64 = base64.b64encode(v.encode()).decode()
        out.add(b64)
        out.add(b64.rstrip("="))
    return sorted((x for x in out if len(x) >= 4), key=len, reverse=True)


def redact(text: str, sec: dict, extra=()) -> str:
    out = str(text or "")
    for val in secret_values(sec, extra):
        out = out.replace(val, "***")
    return out


def clean_env(extra: dict | None = None) -> dict:
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TINSLEY_")}
    for k, v in (extra or {}).items():
        if v is not None:
            env[k] = str(v)
    return env


def role_url(sec: dict, role_key: str, db: str = DB_NAME) -> str:
    role = sec["roles"][role_key]
    pw = urllib.parse.quote(role["password"], safe="")
    return f"postgresql://{role['name']}:{pw}@{sec['host']}:{sec['port']}/{db}?sslmode=disable"


def psql(sec: dict, sql: str, role_key: str = "superuser", db: str = DB_NAME, timeout: int = 40):
    role = sec["roles"][role_key]
    env = clean_env({
        "PGPASSWORD": role["password"],
        "PGOPTIONS": "-c client_min_messages=warning",
    })
    cmd = [
        str(PSQL), "-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1",
        "-h", str(sec["host"]), "-p", str(sec["port"]),
        "-U", role["name"], "-d", db, "-c", sql,
    ]
    return subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=timeout)


def psql_value(sec: dict, sql: str, role_key: str = "superuser", db: str = DB_NAME) -> str:
    r = psql(sec, sql, role_key, db)
    if r.returncode != 0:
        raise RuntimeError(redact((r.stderr or r.stdout or "").strip()[:400], sec))
    return (r.stdout or "").strip()


def psql_json(sec: dict, sql: str, role_key: str = "superuser", db: str = DB_NAME):
    r = psql(sec, sql, role_key, db)
    if r.returncode != 0:
        raise RuntimeError(redact((r.stderr or r.stdout or "").strip()[:400], sec))
    raw = (r.stdout or "").strip()
    return json.loads(raw) if raw else None


def port_in_use(port: int) -> bool:
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.settimeout(0.3)
    try:
        if s.connect_ex(("127.0.0.1", int(port))) == 0:
            return True
    finally:
        s.close()
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        s.bind(("127.0.0.1", int(port)))
        return False
    except OSError:
        return True
    finally:
        s.close()


def choose_port(start: int, excl=()):
    p = start
    while p < start + 200:
        if p not in excl and not port_in_use(p):
            return p
        p += 1
    raise RuntimeError("no free port")


def wait_listen(ports, proc=None, timeout=45.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc is not None and proc.poll() is not None:
            return False
        if all(port_in_use(p) for p in ports):
            return True
        time.sleep(0.25)
    return False


def run_json_tool(args, env, sec, extra_secrets=(), timeout=90):
    r = subprocess.run(args, cwd=str(REPO), env=env, capture_output=True, text=True, timeout=timeout)
    out = redact((r.stdout or "").strip(), sec, extra_secrets)
    err = redact((r.stderr or "").strip(), sec, extra_secrets)
    doc = None
    if out:
        try:
            doc = json.loads(out)
        except Exception:
            idx = out.find("{")
            if idx >= 0:
                try:
                    doc = json.loads(out[idx:])
                except Exception:
                    doc = None
    return r.returncode, doc, out, err


def gen_password(username: str) -> str:
    chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
    for _ in range(64):
        pw = "G4-" + "".join(pysecrets.choice(chars) for _ in range(24)) + "!"
        if len(pw) >= 10 and username.lower() not in pw.lower():
            return pw
    raise RuntimeError("password generation failed")


# ---------------------------------------------------------------------------
# data tables lookup (authored static data, read-only)
# ---------------------------------------------------------------------------

class DataTables:
    def __init__(self):
        self.prog = json.loads((REPO / "data" / "progression.json").read_text(encoding="utf-8"))
        self.game = json.loads((REPO / "data" / "gameplay.json").read_text(encoding="utf-8"))

    def map(self, key: str) -> dict:
        v = self.prog.get(key)
        if isinstance(v, dict) and isinstance(v.get("rows"), dict):
            return v["rows"]
        if isinstance(v, dict) and isinstance(v.get("rows"), list):
            out = {}
            for row in v["rows"]:
                rid = row.get("ID") or row.get("id")
                if rid is not None:
                    out[str(rid)] = row
            return out
        return v if isinstance(v, dict) else {}

    def pick_key(self, key: str):
        m = self.map(key)
        for k in m.keys():
            try:
                return int(k)
            except Exception:
                continue
        return None

    def item_exists(self, iid: int) -> bool:
        return str(iid) in self.map("items")

    def char_awaken_item(self, cid: int) -> int:
        c = self.map("characters").get(str(cid)) or {}
        try:
            return int(c.get("awaken_item") or 0)
        except Exception:
            return 0


# ---------------------------------------------------------------------------
# setup / DB / server / accounts
# ---------------------------------------------------------------------------

class Harness:
    def __init__(self, args):
        self.args = args
        self.sec = load_secrets()
        self.tables = DataTables()
        self.run_token = pysecrets.token_hex(4)
        self.extra_secrets: list[str] = []
        self.proc = None
        self.log_path = EVIDENCE / "logs" / "server.log"
        self.ports = {}
        self.results = []
        self.diag = {}
        EVIDENCE.mkdir(parents=True, exist_ok=True)
        for sub in ("logs", "sessions", "state", "reports", "tmp", "stage"):
            (EVIDENCE / sub).mkdir(parents=True, exist_ok=True)

    def server_url(self, role_key="server"):
        return role_url(self.sec, role_key)

    def setup_database(self):
        db = DB_NAME
        exists = psql_value(self.sec, f"SELECT count(*) FROM pg_database WHERE datname = '{db}'", db="postgres") == "1"
        migrator = self.sec["roles"]["migrator"]["name"]
        server = self.sec["roles"]["server"]["name"]
        bp = self.sec["roles"]["blueprint"]["name"]
        bak = self.sec["roles"]["backup"]["name"]
        if not exists:
            stmts = [
                f'CREATE DATABASE "{db}" OWNER "{migrator}" ENCODING \'UTF8\' TEMPLATE template0',
                f'REVOKE ALL ON DATABASE "{db}" FROM PUBLIC',
                f'GRANT CONNECT ON DATABASE "{db}" TO "{migrator}", "{server}", "{bp}", "{bak}"',
            ]
            for sql in stmts:
                r = psql(self.sec, sql, db="postgres")
                if r.returncode != 0:
                    raise RuntimeError("create database failed: " + redact((r.stderr or r.stdout)[:300], self.sec))
            for sql in (
                'REVOKE ALL ON SCHEMA public FROM PUBLIC',
                f'GRANT USAGE, CREATE ON SCHEMA public TO "{migrator}"',
            ):
                r = psql(self.sec, sql, db=db)
                if r.returncode != 0:
                    raise RuntimeError("schema setup failed: " + redact((r.stderr or r.stdout)[:300], self.sec))
        env = clean_env({
            "TINSLEY_MIGRATOR_DATABASE_URL": self.server_url("migrator"),
            "TINSLEY_DATABASE_URL": self.server_url("server"),
            "RUST_LOG": "warn",
        })
        r = subprocess.run([str(DB_EXE), "migrate"], cwd=str(REPO), env=env, capture_output=True, text=True, timeout=180)
        if r.returncode != 0:
            raise RuntimeError("migrate failed: " + redact((r.stderr or r.stdout)[:400], self.sec))
        mig = json.loads((r.stdout or "").strip().splitlines()[-1])
        self.diag["database"] = {"name": db, "created": not exists, "migration": mig}
        # schema check with server role
        env2 = clean_env({"TINSLEY_DATABASE_URL": self.server_url("server"), "RUST_LOG": "warn"})
        r = subprocess.run([str(DB_EXE), "schema-version"], cwd=str(REPO), env=env2, capture_output=True, text=True, timeout=60)
        if r.returncode != 0:
            raise RuntimeError("schema-version failed: " + redact((r.stderr or r.stdout)[:300], self.sec))
        self.diag["schema"] = json.loads((r.stdout or "").strip().splitlines()[-1])

    def setup_policy_and_welcome(self):
        tools_env = clean_env({
            "TINSLEY_DATABASE_URL": self.server_url("server"),
            "RUST_LOG": "warn",
        })
        rc, doc, out, err = run_json_tool(
            [str(TOOLS_EXE), "account", "policy-set", "--policy", "operator_only", "--actor", "operator:g4-parity"],
            tools_env, self.sec,
        )
        self.diag["registration_policy"] = {"rc": rc, "policy": (doc or {}).get("policy")}
        if rc != 0:
            raise RuntimeError("policy-set failed: " + (err or out)[-300:])
        active = psql_value(self.sec, "SELECT enabled::text || '|' || COALESCE(active_revision::text,'') FROM admin.welcome_active")
        if not active.startswith("true|"):
            bp_env = clean_env({
                "TINSLEY_DATABASE_URL": self.server_url("blueprint"),
                "RUST_LOG": "warn",
            })
            att = json.dumps(WELCOME_ATTACHMENTS, separators=(",", ":"))
            rc, doc, out, err = run_json_tool(
                [str(TOOLS_EXE), "account", "welcome-template-publish",
                 "--sender", "Tinsley Team", "--subject", WELCOME_SUBJECT,
                 "--body", "Welcome to Tinsley. G4 database-mode parity grant.",
                 "--attachments-json", att, "--activate", "--actor", "operator:g4-parity"],
                bp_env, self.sec,
            )
            if rc != 0 or not (doc or {}).get("activated"):
                raise RuntimeError("welcome-template-publish failed: " + (err or out)[-300:])
            active = f"true|{doc.get('revision')}"
        self.diag["welcome_active"] = active

    def prepare_stage(self):
        dst = EVIDENCE / "stage" / "data"
        if not (dst / "tasks.json").is_file():
            src = STAGE_DATA_SRC if STAGE_DATA_SRC.is_dir() else (REPO / "data")
            dst.mkdir(parents=True, exist_ok=True)
            # Static authored datasets only; never copy legacy account save files.
            skip_prefix = (
                "progress_", "prog_", "roster_", "ach_", "mail_", "chars_", "wallet_",
                "world_", "collect_", "guide_", "unlock_read_", "events_", "newbie_",
                "acttask_", "affinity_quest_", "story_letters_", "team_", "itest_", "selftest_",
                "affinity_", "team_gems_", "wallet_legacy_",
            )
            for p in sorted(src.glob("*.json")):
                if p.name.startswith(skip_prefix):
                    continue
                shutil.copy2(p, dst / p.name)
        return dst

    def start_server(self, data_dir: Path):
        gate = choose_port(41800)
        pub = choose_port(41801, {gate})
        http = choose_port(18180, {gate, pub})
        api = choose_port(18181, {gate, pub, http})
        self.ports = {"gate": gate, "public_gate": pub, "http": http, "account_api": api}
        env = clean_env({
            "TINSLEY_STORAGE_MODE": "postgres",
            "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
            "TINSLEY_DATABASE_URL": self.server_url("server"),
            "TINSLEY_DATA_DIR": str(data_dir),
            "TINSLEY_GATE_HOST": "127.0.0.1",
            "TINSLEY_GATE_PORT": str(gate),
            "TINSLEY_PUBLIC_HOST": "127.0.0.1",
            "TINSLEY_PUBLIC_GATE_PORT": str(pub),
            "TINSLEY_HTTP_HOST": "127.0.0.1",
            "TINSLEY_HTTP_PORT": str(http),
            "TINSLEY_ACCOUNT_API_HOST": "127.0.0.1",
            "TINSLEY_ACCOUNT_API_PORT": str(api),
            "TINSLEY_SECOND_LOGIN_POLICY": "takeover",
            "TINSLEY_LEASE_SECS": "240",
            "RUST_LOG": "info",
        })
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        self._logf = open(self.log_path, "w", encoding="utf-8", errors="replace")
        flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        self.proc = subprocess.Popen([str(SERVER_EXE)], cwd=str(REPO), env=env,
                                     stdout=self._logf, stderr=subprocess.STDOUT, creationflags=flags)
        if not wait_listen((gate, http, api), self.proc, timeout=45):
            tail = ""
            try:
                tail = self.log_path.read_text(encoding="utf-8", errors="replace")[-1200:]
            except Exception:
                pass
            raise RuntimeError("server did not listen: " + redact(tail, self.sec))
        self.diag["server"] = {"ports": self.ports, "log": str(self.log_path), "pid": self.proc.pid}

    def stop_server(self):
        if self.proc is not None and self.proc.poll() is None:
            try:
                self.proc.terminate()
                self.proc.wait(timeout=8)
            except Exception:
                try:
                    self.proc.kill()
                except Exception:
                    pass
        try:
            if hasattr(self, "_logf") and self._logf:
                self._logf.flush()
                self._logf.close()
        except Exception:
            pass

    def register_account(self, label: str):
        username = f"g4p_{self.run_token}_{label}"
        password = gen_password(username)
        self.extra_secrets.append(password)
        env = clean_env({
            "TINSLEY_DATABASE_URL": self.server_url("server"),
            "TINSLEY_ACCOUNT_PASSWORD": password,
            "RUST_LOG": "warn",
        })
        rc, doc, out, err = run_json_tool(
            [str(TOOLS_EXE), "account", "register", "--username", username,
             "--policy", "operator_only", "--actor", "operator:g4-parity"],
            env, self.sec, extra_secrets=(password,),
        )
        if rc != 0 or not isinstance(doc, dict) or not doc.get("account_id"):
            raise RuntimeError(f"register {label} failed: {(err or out)[-300:]}")
        return {
            "username": username,
            "password": password,
            "account_id": doc["account_id"],
            "role_id": doc.get("role_id") or role_id_for(username),
            "username_norm": doc.get("username_norm", username.lower()),
        }

    def import_envelope(self, account_id: str, envelope: dict, label: str):
        raw = json.dumps(envelope, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
        sha = hashlib.sha256(raw).hexdigest()
        path = EVIDENCE / "tmp" / f"env-{label}-{self.run_token}.json"
        path.write_bytes(raw)
        run_id = str(uuid.uuid4())
        env = clean_env({
            "TINSLEY_MIGRATOR_DATABASE_URL": self.server_url("migrator"),
            "TINSLEY_DATABASE_URL": self.server_url("server"),
            "RUST_LOG": "warn",
        })
        try:
            rc, doc, out, err = run_json_tool(
                [str(DB_EXE), "g3-import-state", "--account-id", account_id,
                 "--file", str(path), "--import-run", run_id,
                 "--source-sha256", sha, "--source-file", f"parity-{label}.json"],
                env, self.sec, timeout=120,
            )
        finally:
            try:
                path.unlink()
            except OSError:
                pass
        if rc != 0 or not (doc or {}).get("ok"):
            raise RuntimeError(f"import {label} failed: {(err or out)[-300:]}")
        return {"revision": doc.get("revision"), "import_run": run_id, "source_sha256": sha}

    def account_state(self, account_id: str):
        env = clean_env({"TINSLEY_DATABASE_URL": self.server_url("server"), "RUST_LOG": "warn"})
        rc, doc, out, err = run_json_tool(
            [str(TOOLS_EXE), "account", "state", "--account-id", account_id], env, self.sec, timeout=60,
        )
        if rc != 0 or not isinstance(doc, dict):
            raise RuntimeError(f"account state failed: {(err or out)[-300:]}")
        return doc

    def run_session(self, domain: str, acct: dict, steps: list[dict], wait_ms=250):
        script_path = EVIDENCE / "tmp" / f"script-{domain}-{self.run_token}.json"
        script_path.write_text(json.dumps({"steps": steps}, indent=1), encoding="utf-8")
        out_path = EVIDENCE / "sessions" / f"{domain}.jsonl"
        if out_path.exists():
            out_path.unlink()
        env = clean_env({
            "TINSLEY_G4_PASSWORD": acct["password"],
            "RUST_LOG": "warn",
        })
        cmd = [
            str(TOOLS_EXE), "g4-session",
            "--host", "127.0.0.1", "--port", str(self.ports["gate"]),
            "--username", acct["username"],
            "--password-env", "TINSLEY_G4_PASSWORD",
            "--label", domain,
            "--script", str(script_path),
            "--out", str(out_path),
            "--wait-ms", str(wait_ms),
        ]
        r = subprocess.run(cmd, cwd=str(REPO), env=env, capture_output=True, text=True, timeout=180)
        events = []
        if out_path.is_file():
            for line in out_path.read_text(encoding="utf-8", errors="replace").splitlines():
                line = line.strip()
                if line:
                    try:
                        events.append(json.loads(line))
                    except Exception:
                        pass
        sends = {}
        login_ok = False
        summary = {}
        for ev in events:
            if ev.get("event") == "login_step" and ev.get("cmd") == 10001:
                login_ok = ev.get("accepted") is True
            if ev.get("event") == "send":
                tag = ev.get("tag") or f"step{ev.get('step')}"
                sends[tag] = {
                    "cmd": ev.get("cmd"),
                    "request_hex": ev.get("request_hex"),
                    "replies": [(int(x["cmd"]), bytes.fromhex(x["body"])) for x in ev.get("replies", [])],
                    "closed": ev.get("closed"),
                    "error": ev.get("error"),
                }
            if ev.get("event") == "summary":
                summary = ev
        self.scrub_jsonl(out_path)
        return {
            "rc": r.returncode,
            "stderr": redact((r.stderr or "")[-600:], self.sec, self.extra_secrets),
            "stdout": redact((r.stdout or "")[-600:], self.sec, self.extra_secrets),
            "login_ok": login_ok,
            "sends": sends,
            "events": events,
            "summary": summary,
            "out_path": str(out_path),
        }

    def scrub_jsonl(self, path: Path):
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
            clean = redact(text, self.sec, self.extra_secrets)
            if clean != text:
                path.write_text(clean, encoding="utf-8")
        except Exception:
            pass

    # -- DB inspection ------------------------------------------------------

    def db_snapshot(self, account_id: str, admin_batch: str | None = None):
        aid = account_id
        def rows(sql):
            return psql_json(self.sec, f"SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM ({sql}) t")
        snap = {}
        snap["account"] = rows(f"SELECT state_rev, status FROM game.accounts WHERE account_id = '{aid}'")
        snap["progress"] = rows(f"SELECT role_id, gender, role_name, map_id, main_task_id, main_task_doc, progress_present, progression_present FROM game.account_progress WHERE account_id = '{aid}'")
        snap["bag_items"] = rows(f"SELECT item_id, count FROM game.bag_items WHERE account_id = '{aid}' ORDER BY item_id")
        snap["wallets"] = rows(f"SELECT money_type, amount FROM game.wallets WHERE account_id = '{aid}' ORDER BY money_type")
        snap["characters"] = rows(f"SELECT inst_id, char_id, level, exp, break_level, claimed_break_levels, motive_uniq_id FROM game.characters WHERE account_id = '{aid}' ORDER BY char_id")
        snap["roster"] = rows(f"SELECT position, char_id FROM game.account_roster WHERE account_id = '{aid}' ORDER BY position")
        snap["unique_items"] = rows(f"SELECT kind, uniq_id, item_id, data FROM game.unique_items WHERE account_id = '{aid}' ORDER BY kind, uniq_id")
        snap["team_state"] = rows(f"SELECT slot FROM game.team_state WHERE account_id = '{aid}'")
        snap["team_members"] = rows(f"SELECT position, inst_id, char_id, gems FROM game.team_members WHERE account_id = '{aid}' ORDER BY position")
        snap["quest_states"] = rows(f"SELECT scope, task_key, task_id, task_type, step_idx, progress, finished, subquest FROM game.quest_states WHERE account_id = '{aid}' ORDER BY scope, task_key")
        snap["quest_completions"] = rows(f"SELECT * FROM game.quest_completions WHERE account_id = '{aid}'")
        snap["account_claims"] = rows(f"SELECT claim_domain, claim_key FROM game.account_claims WHERE account_id = '{aid}' ORDER BY claim_domain, claim_key")
        snap["achievements"] = rows(f"SELECT * FROM game.achievement_state WHERE account_id = '{aid}' ORDER BY achievement_id")
        snap["account_mail"] = rows(f"SELECT mail_id, delivered_at IS NOT NULL AS delivered, read_at IS NOT NULL AS read, claimed_at IS NOT NULL AS claimed, deleted_at IS NOT NULL AS deleted FROM game.account_mail WHERE account_id = '{aid}' ORDER BY mail_id")
        snap["welcome_deliveries"] = rows(f"SELECT mail_id, mode, entitlement_key, template_revision, subject, attachments, delivered_at IS NOT NULL AS delivered, claimed_at IS NOT NULL AS claimed FROM game.welcome_deliveries WHERE account_id = '{aid}' ORDER BY mail_id")
        snap["documents"] = rows(f"SELECT domain, doc_rev, doc FROM game.account_documents WHERE account_id = '{aid}' ORDER BY domain")
        if admin_batch:
            b = admin_batch.replace("'", "''")
            snap["admin_mail"] = rows(f"SELECT m.mail_id, m.subject, m.attachments, r.delivered_at IS NOT NULL AS recipient_delivered, r.account_id::text AS recipient_account FROM admin.mail_messages m JOIN admin.mail_recipients r ON r.mail_id = m.mail_id WHERE m.batch_id = '{b}' ORDER BY m.mail_id")
        return snap

    def save_state_evidence(self, domain: str, account_id: str, state_doc: dict):
        clean = redact(json.dumps(state_doc, indent=1, ensure_ascii=False), self.sec, self.extra_secrets)
        (EVIDENCE / "state" / f"{domain}.json").write_text(clean + "\n", encoding="utf-8")

    def finish(self, report: dict):
        clean = redact(json.dumps(report, indent=1, ensure_ascii=False), self.sec, self.extra_secrets)
        (EVIDENCE / "reports" / f"parity-{self.run_token}.json").write_text(clean + "\n", encoding="utf-8")
        (EVIDENCE / "reports" / "latest.json").write_text(clean + "\n", encoding="utf-8")
        self.scrub_jsonl(self.log_path)


# ---------------------------------------------------------------------------
# envelope helpers
# ---------------------------------------------------------------------------

def base_envelope(rid: int, *, task=None, items=None, prog_extra=None,
                  roster=None, chars=None, wallet=None, documents=None,
                  achievements=None, mail_state=None, team=None):
    if task is None:
        task = {"task_id": 11002, "task_type": 1, "step_idx": 0, "progress": [], "finished": []}
    if items is None:
        items = []
    progress = {
        "role_id": rid,
        "gender": 1,
        "role_name": f"Parity{rid % 1000000}",
        "second_role_name": "Partner",
        "named": True,
        "map_id": 100001001001,
        "task": task,
        "items": items,
    }
    prog = {
        "wallet": wallet if wallet is not None else {"1": 5000000, "3": 5000000, "7": 5000000, "16": 5000000},
        "team_level": 1,
        "team_exp": 0,
        "world_level": 1,
        "world_level_max": 1,
        "accepted_tasks": [],
        "completed_tasks": [],
        "chars": chars if chars is not None else {},
    }
    if prog_extra:
        prog.update(prog_extra)
    env = {
        "schema_version": 1,
        "progress": progress,
        "progression": prog,
        "achievements": achievements if achievements is not None else {
            "progress": {}, "completed": [], "claimed": [], "claimed_groups": [], "finish_time": {}
        },
        "mail_state": mail_state if mail_state is not None else {
            "claimed": [], "deleted": [], "delivered": [], "read": []
        },
        "roster": roster if roster is not None else [],
        "team": team if team is not None else {"slot": 1, "members": []},
        "chars": chars if chars is not None else {},
        "wallet": (wallet or {}).get("1", 0) if wallet is not None else 5000000,
        "documents": documents if documents is not None else {
            "unlock_read": [], "collect": {}, "interact": {}, "npc_interact": {},
            "guide": {}, "world": {}, "events": 0, "newbie": {}, "acttask": {},
            "affinity_quest": {}, "story_letters": {},
        },
    }
    return env


def char_obj(level=1, exp=0, break_level=0, motive=0):
    return {
        "level": level, "exp": exp, "break_level": break_level,
        "claimed_break_lvs": [], "motive_uniq_id": motive, "skin_id": 0,
    }


def legacy_chars_map(roster, char_states):
    out = {}
    for cid in roster:
        cs = char_states.get(str(inst(cid))) or {}
        out[str(inst(cid))] = [cs.get("level", 1), cs.get("exp", 0)]
    return out


def S(tag: str, cmd: int, body: bytes = b"", wait_ms: int = 260, **extra):
    step = {"send": {"cmd": cmd, "body_hex": body.hex()}, "wait_ms": wait_ms, "tag": tag}
    step.update(extra)
    return step


def replies_of(sess: dict, tag: str, cmd: int | None = None):
    s = sess["sends"].get(tag)
    if not s:
        return []
    reps = s["replies"]
    if cmd is None:
        return reps
    return [b for c, b in reps if c == cmd]


def first_var(sess: dict, tag: str, reply_cmd: int, field: int):
    reps = replies_of(sess, tag, reply_cmd)
    if not reps:
        return None
    return get_var(reps[0], field)


def send_steps(steps: list[tuple[str, int, bytes]], wait_ms=260):
    return [S(tag, cmd, body, wait_ms) for tag, cmd, body in steps]


# ---------------------------------------------------------------------------
# domain scenarios
# ---------------------------------------------------------------------------

DOMAIN_SLUGS = {
    "inventory_currency": "inv", "character_progression": "char",
    "welcome_entitlement": "welcome", "mail_flow": "mail",
    "quest_progression": "quest", "achievements": "ach",
    "gacha_store": "gacha", "equipment_epiphanies": "equip",
    "psyche_constellation": "psyche", "team_reactor": "team",
    "vitality_economy": "vit", "world_collections": "world",
    "affinity_side": "aff",
}


def run_domain(h: Harness, domain: str):
    t0 = time.time()
    checks = []
    acct = None
    sess = None
    snap = None
    state_doc = None
    admin_batch = None
    notes = []

    def check(name, cond, detail=""):
        checks.append({"name": name, "ok": bool(cond), "detail": str(detail)[:500]})

    try:
        acct = h.register_account(DOMAIN_SLUGS.get(domain, domain[:8]))
        rid = acct["role_id"]
        env = None
        steps = []

        if domain == "inventory_currency":
            env = base_envelope(rid, items=[[11201003, 5], [770003, 2]], wallet={"1": 5000, "3": 5000})
            steps = send_steps([
                ("bag_read", 10210, b""),
                ("grant_item", 104, fb(1, "grant 11201003 3")),
                ("add_money", 104, fb(1, "addmoney 3 1000")),
                ("use_vitality_item", 10213, fv(1, 770003) + fv(2, 1)),
                ("bag_read2", 10210, b""),
            ])
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            bag = replies_of(sess, "bag_read", 10211)
            bag_items = []
            if bag:
                for e in get_bytes(bag[0], 1):
                    ef = parse_fields(e)
                    bag_items.append((get_var(ef, 1), get_var(ef, 2)))
            check("bag_read_initial", (11201003, 5) in bag_items and (770003, 2) in bag_items, bag_items)
            gm = replies_of(sess, "grant_item", 105)
            gm_text = get_bytes(gm[0], 1)[0].decode(errors="replace") if gm and get_bytes(gm[0], 1) else ""
            check("grant_ack", "granted item 11201003 x3" in gm_text, gm_text)
            money = replies_of(sess, "add_money", 10404)
            check("money_update_reply", any(get_var(m, 2) == 3 and get_var(m, 3) == 6000 for m in money),
                  [(get_var(m, 2), get_var(m, 3)) for m in money])
            use = replies_of(sess, "use_vitality_item", 10214)
            uv = parse_fields(use[0]) if use else []
            check("item_use_reply",
                  bool(use) and get_var(use[0], 1) == 0 and get_var(use[0], 2) == 770003 and get_var(use[0], 3) == 1,
                  [(f, w, v if w == 0 else len(v)) for f, w, v in uv])
            bag2 = replies_of(sess, "bag_read2", 10211)
            bag2_items = []
            if bag2:
                for e in get_bytes(bag2[0], 1):
                    ef = parse_fields(e)
                    bag2_items.append((get_var(ef, 1), get_var(ef, 2)))
            check("bag_read_after", (11201003, 8) in bag2_items and (770003, 1) in bag2_items, bag2_items)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            bag_db = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            wal_db = {r["money_type"]: r["amount"] for r in snap["wallets"]}
            check("db_bag_items", bag_db.get(11201003) == 8 and bag_db.get(770003) == 1, bag_db)
            check("db_wallets", wal_db.get(3) == 6000 and wal_db.get(1) == 5000, wal_db)
            env_doc = (state_doc.get("state") or {})
            bag_env = sorted((int(a), int(b)) for a, b in ((env_doc.get("progress") or {}).get("items") or []))
            check("envelope_bag_matches_db", bag_env == sorted([(11201003, 8), (770003, 1)]), bag_env)
            check("state_rev_advanced", (state_doc.get("state_rev") or 0) >= 1, state_doc.get("state_rev"))

        elif domain == "character_progression":
            roster = [1001, 1002]
            chars = {str(inst(1001)): char_obj(1, 0), str(inst(1002)): char_obj(1, 0)}
            env = base_envelope(
                rid, items=[[11201003, 5]], roster=roster, chars=legacy_chars_map(roster, chars),
                wallet={"1": 1000000, "3": 5000}, prog_extra={
                    "chars": chars, "team_level": 2, "claimed_levels": [],
                },
            )
            steps = send_steps([
                ("char_list", 10101, b""),
                ("grant_char", 104, fb(1, "grant 11041004 1")),
                ("char_list2", 10101, b""),
                ("level_up", 10103, fv(1, inst(1001)) + fb(2, fv(1, 11201003) + fv(2, 2))),
                ("level_claim", 23932, b""),
                ("level_list", 23930, b""),
            ])
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            l1 = replies_of(sess, "char_list", 10102)
            roster1 = []
            if l1:
                for cd in get_bytes(l1[0], 2):
                    cf = parse_fields(cd)
                    roster1.append((get_var(cf, 2), get_var(cf, 1)))
            check("character_list_initial", 1001 in [c for c, _ in roster1] and 1002 in [c for c, _ in roster1], roster1)
            l2 = replies_of(sess, "char_list2", 10102)
            roster2 = []
            if l2:
                for cd in get_bytes(l2[0], 2):
                    cf = parse_fields(cd)
                    roster2.append((get_var(cf, 2), get_var(cf, 1)))
            check("character_acquisition_1004", 1004 in [c for c, _ in roster2], roster2)
            lu = replies_of(sess, "level_up", 10104)
            lu_level = None
            if lu:
                data = get_bytes(lu[0], 2)
                if data:
                    df = parse_fields(data[0])
                    lu_level = get_var(df, 3)
            check("level_up_reply", bool(lu) and (lu_level or 0) > 1, {"level": lu_level})
            claim = replies_of(sess, "level_claim", 23933)
            check("level_reward_claim_reply", bool(claim) and get_var(claim[0], 1) == 0, claim[0].hex() if claim else None)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            roster_db = [r["char_id"] for r in snap["roster"]]
            check("db_roster_acquired", 1001 in roster_db and 1004 in roster_db, roster_db)
            ch_db = {r["char_id"]: r for r in snap["characters"]}
            check("db_character_level_persisted", (ch_db.get(1001) or {}).get("level", 0) > 1, ch_db.get(1001))
            bag_db = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_exp_books_consumed", bag_db.get(11201003) == 3, bag_db)
            doc = {d["domain"]: d for d in snap["documents"]}
            lvl_doc = (doc.get("progression.meta") or {}).get("doc") or {}
            prog_env = (state_doc.get("state") or {}).get("progression") or {}
            cl = set(prog_env.get("claimed_levels") or [])
            check("db_claimed_levels_persisted", {1, 2}.issubset(cl), sorted(cl))
            check("db_characters_env_document", any(d["domain"] == "progression.profile" or d["domain"].startswith("progression.") for d in snap["documents"]),
                  [d["domain"] for d in snap["documents"]])

        elif domain == "welcome_entitlement":
            env = base_envelope(rid, items=[], wallet={"1": 5000, "3": 5000})
            h.import_envelope(acct["account_id"], env, domain)
            # First login delivers the automatic Welcome notice.
            steps = send_steps([
                ("mail_list", 20600, fv(1, 0)),
            ])
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            w = psql_json(h.sec, f"SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT mail_id, subject, attachments, delivered_at IS NOT NULL AS delivered, claimed_at IS NOT NULL AS claimed FROM game.welcome_deliveries WHERE account_id = '{acct['account_id']}') t")
            check("welcome_row_created_on_login", len(w) == 1 and w[0]["subject"] == WELCOME_SUBJECT, w)
            mail_id = w[0]["mail_id"] if w else 0
            check("welcome_delivered_flag", bool(w) and w[0]["delivered"], w)
            # Claim via protocol (20604) in a fresh step sequence.
            steps2 = send_steps([
                ("mail_read", 20602, fv(1, mail_id)),
                ("mail_claim", 20604, fv(1, mail_id)),
                ("mail_list2", 20600, fv(1, 0)),
            ])
            sess2 = h.run_session(domain, acct, steps2)
            mr = replies_of(sess2, "mail_read", 20603)
            check("mail_read_reply", bool(mr) and get_var(mr[0], 2) == mail_id, mr[0].hex() if mr else None)
            mc = replies_of(sess2, "mail_claim", 20605)
            check("mail_claim_reply", bool(mc) and get_var(mc[0], 1) == 0 and get_var(mc[0], 2) == mail_id,
                  [(get_var(mc[0], 1), get_var(mc[0], 2))] if mc else None)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            w2 = snap["welcome_deliveries"]
            check("db_welcome_claimed", bool(w2) and w2[0]["claimed"] is True, w2)
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            wal = {r["money_type"]: r["amount"] for r in snap["wallets"]}
            check("welcome_attachment_granted", bag.get(21100008) == 1 or wal.get(17) == 1,
                  {"bag": bag, "wallet17": wal.get(17)})
            mails = {m["mail_id"]: m for m in snap["account_mail"]}
            check("db_account_mail_claimed_read",
                  mail_id in mails and mails[mail_id]["claimed"] and mails[mail_id]["read"],
                  mails.get(mail_id))
            env_w = (state_doc.get("state") or {}).get("mail_state") or {}
            check("envelope_mail_state", mail_id in (env_w.get("claimed") or []), env_w)
            sess = sess2

        elif domain == "mail_flow":
            env = base_envelope(rid, items=[], wallet={"1": 5000, "3": 5000})
            h.import_envelope(acct["account_id"], env, domain)
            admin_batch = f"parity_{h.run_token}_{domain}"
            now_ms = int(time.time() * 1000)
            aid = acct["account_id"]
            sql = f"""
            INSERT INTO admin.mail_batches(batch_id, created_by, mode, note)
            VALUES ('{admin_batch}', 'operator:g4-parity', 'database', 'parity fixture') ON CONFLICT DO NOTHING;
            WITH m1 AS (
              INSERT INTO admin.mail_messages(batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by)
              VALUES ('{admin_batch}', 'Sparrow', 'Parity mail 1', 'first', '[{{"item_id":"21100008","count":1}}]'::jsonb, {now_ms}, {MAIL_SENTINEL_EXPIRES}, 'operator:g4-parity')
              RETURNING mail_id
            ), r1 AS (
              INSERT INTO admin.mail_recipients(mail_id, account_id) SELECT mail_id, '{aid}'::uuid FROM m1 RETURNING mail_id
            ), m2 AS (
              INSERT INTO admin.mail_messages(batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by)
              VALUES ('{admin_batch}', 'Sparrow', 'Parity mail 2', 'second', '[{{"item_id":"770002","count":3}}]'::jsonb, {now_ms}, {MAIL_SENTINEL_EXPIRES}, 'operator:g4-parity')
              RETURNING mail_id
            )
            INSERT INTO admin.mail_recipients(mail_id, account_id) SELECT mail_id, '{aid}'::uuid FROM m2;
            """
            r = psql(h.sec, sql)
            if r.returncode != 0:
                raise RuntimeError("seed admin mail failed: " + redact((r.stderr or r.stdout)[:300], h.sec))
            seeded = psql_json(h.sec, f"SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT m.mail_id, m.subject FROM admin.mail_messages m JOIN admin.mail_recipients r ON r.mail_id=m.mail_id WHERE m.batch_id='{admin_batch}' ORDER BY m.mail_id) t")
            m1_id = seeded[0]["mail_id"]
            m2_id = seeded[1]["mail_id"]
            steps = send_steps([
                ("list_all", 20600, fv(1, 0)),
                ("list_page", 20600, fv(1, m2_id) + fv(2, 1)),
                ("read_m1", 20602, fv(1, m1_id)),
                ("claim_one", 20604, fv(1, m1_id)),
                ("claim_all", 20610, b""),
                ("list_after", 20600, fv(1, 0)),
            ])
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            la = replies_of(sess, "list_all", 20601)
            entries = []
            if la:
                for eb in get_bytes(la[0], 3):
                    ef = parse_fields(eb)
                    entries.append((get_var(ef, 1), get_var(ef, 9), get_var(ef, 11)))
            ids = [e[0] for e in entries]
            check("mail_list_contains_seeded_and_welcome",
                  m1_id in ids and m2_id in ids and any(i >= 900000001 for i in ids), entries)
            lp = replies_of(sess, "list_page", 20601)
            page_ids = []
            if lp:
                page_ids = [get_var(parse_fields(eb), 1) for eb in get_bytes(lp[0], 3)]
                check("mail_pagination_echo", get_var(lp[0], 1) == m2_id and get_var(lp[0], 2) == 1, page_ids)
            check("mail_pagination_one_older", page_ids == [m1_id], page_ids)
            rd = replies_of(sess, "read_m1", 20603)
            check("mail_read_reply", bool(rd) and get_var(rd[0], 2) == m1_id, rd[0].hex() if rd else None)
            co = replies_of(sess, "claim_one", 20605)
            check("mail_claim_one_reply", bool(co) and get_var(co[0], 1) == 0 and get_var(co[0], 2) == m1_id,
                  [(get_var(co[0], 1), get_var(co[0], 2))] if co else None)
            ca = replies_of(sess, "claim_all", 20611)
            check("mail_claim_all_reply_present", bool(ca), ca[0].hex()[:80] if ca else None)
            snap = h.db_snapshot(acct["account_id"], admin_batch)
            state_doc = h.account_state(acct["account_id"])
            mails = {m["mail_id"]: m for m in snap["account_mail"]}
            check("db_mail_rows_claimed_read",
                  m1_id in mails and mails[m1_id]["claimed"] and mails[m1_id]["read"],
                  mails.get(m1_id))
            check("db_mail_claim_all_claims_welcome_and_m2",
                  all(mails.get(i, {}).get("claimed") for i in (m2_id,)) and
                  any(i >= 900000001 and m["claimed"] for i, m in mails.items()),
                  mails)
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            wal = {r["money_type"]: r["amount"] for r in snap["wallets"]}
            check("db_mail_rewards_granted",
                  bag.get(21100008, 0) >= 1 or wal.get(17, 0) >= 1,
                  {"bag": bag, "wallet17": wal.get(17)})
            check("db_mail_reward_770002_via_wallet_or_bag",
                  wal.get(3, 0) >= 5003 or bag.get(770002, 0) >= 3,
                  {"wallet3": wal.get(3), "bag_770002": bag.get(770002)})
            admin_rows = snap.get("admin_mail") or []
            check("db_admin_mail_rows_present", len(admin_rows) == 2, admin_rows)
            if any(not r["recipient_delivered"] for r in admin_rows):
                notes.append("observed: admin.mail_recipients.delivered_at stays NULL after login/mail-list; "
                             "delivery/claim projections live in game.account_mail (documented Sparrow history partial)")
            check("db_seeded_mail_delivered_in_account_mail",
                  all(mails.get(mid, {}).get("delivered") for mid in (m1_id, m2_id)),
                  {mid: mails.get(mid) for mid in (m1_id, m2_id)})
            env_m = (state_doc.get("state") or {}).get("mail_state") or {}
            check("envelope_mail_state_claimed", m1_id in (env_m.get("claimed") or []) and m2_id in (env_m.get("claimed") or []),
                  env_m)

        elif domain == "quest_progression":
            # Mirrors tools/capture/test_quest_lifecycle_edges.py
            # test_duplicate_finalization_rewards: advancing world time
            # finalizes task 11020, grants rewards once and starts successors.
            tasks_doc = json.loads((REPO / "data" / "tasks.json").read_text(encoding="utf-8"))
            idx = tasks_doc["tasks"]["11020"]["steps"].index("11020054")
            task = {"task_id": 11020, "task_type": 1, "step_idx": idx, "progress": [],
                    "finished": [[10001, 1], [11001, 1], [11002, 1], [11003, 1]]}
            roster = [1001, 1002]
            chars = {str(inst(1001)): char_obj(1, 0), str(inst(1002)): char_obj(1, 0)}
            env = base_envelope(rid, task=task, roster=roster,
                                chars=legacy_chars_map(roster, chars),
                                wallet={"1": 5000000, "3": 5000})
            env["progression"]["chars"] = chars
            env["progression"]["team_level"] = 15
            env["progression"]["accepted_tasks"] = [11020]
            steps = send_steps([
                ("world_time_trigger", 20012, fv(1, 360)),
            ], wait_ms=600)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            finish_seen = False
            for b in replies_of(sess, "world_time_trigger", 10302):
                td = parse_fields(get_bytes(b, 1)[0]) if get_bytes(b, 1) else []
                if td and get_var(td, 1) == 11020 and get_var(b, 2) == 2:
                    finish_seen = True
            check("finish_update_reply", finish_seen, len(replies_of(sess, "world_time_trigger", 10302)))
            reward_frames = replies_of(sess, "world_time_trigger", 10217)
            check("quest_finalize_reward_frames", bool(reward_frames), len(reward_frames))
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            qs = {q["task_id"]: q for q in snap["quest_states"]}
            comp = next((c for c in snap["quest_completions"] if c.get("task_id") == 11020), None)
            check("db_quest_completion_finish_claimed",
                  bool(comp) and comp.get("finish_claimed") is True,
                  comp)
            check("db_quest_successor_side_tasks", 11024 in qs and 11025 in qs and
                  qs[11024].get("scope") == "side" and qs[11025].get("scope") == "side",
                  sorted(qs.keys()))
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_quest_finalize_rewards_granted",
                  bag.get(11201003) == 5 and bag.get(12240001) == 5, bag)
            prog_env = (state_doc.get("state") or {}).get("progression") or {}
            check("db_task_finish_claimed_persisted", 11020 in (prog_env.get("task_finish_claimed") or []),
                  prog_env.get("task_finish_claimed"))
            side_env = prog_env.get("side_tasks") or {}
            check("envelope_successor_side_tasks",
                  "11024" in side_env and "11025" in side_env, sorted(side_env.keys())[:20])

        elif domain == "achievements":
            now_ms = int(time.time() * 1000)
            env = base_envelope(rid, wallet={"1": 5000, "3": 5000}, achievements={
                "progress": {"10101": 1}, "completed": [10101], "claimed": [],
                "claimed_groups": [], "finish_time": {"10101": now_ms},
            })
            claim_body = fb(1, vi(10101))
            steps = send_steps([
                ("ach_query", 20450, b""),
                ("ach_claim", 20452, claim_body),
                ("ach_claim_repeat", 20452, claim_body),
            ], wait_ms=300)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            q = replies_of(sess, "ach_query", 20451)
            check("ach_query_reply", bool(q), len(q))
            cl = replies_of(sess, "ach_claim", 20453)
            check("ach_claim_reply", bool(cl) and get_var(cl[0], 1) == 0, [(get_var(c, 1), get_var(c, 2)) for c in cl])
            rew = replies_of(sess, "ach_claim", 10217)
            reward_items = []
            for b in rew:
                if get_var(b, 3) == 16:
                    for ib in get_bytes(b, 1):
                        it = parse_fields(ib)
                        reward_items.append((get_var(it, 1), get_var(it, 2)))
            check("ach_claim_award_source16", (770002, 5) in reward_items or bool(reward_items), reward_items)
            rep = replies_of(sess, "ach_claim_repeat", 10217)
            rep_src16 = [b for b in rep if get_var(b, 3) == 16]
            check("ach_claim_repeat_no_award", not rep_src16, len(rep_src16))
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            ach = snap["achievements"]
            row = next((r for r in ach if r.get("achievement_id") == 10101), None)
            check("db_achievement_claimed", bool(row) and row.get("claimed") is True, row)
            bag_a = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            wal_a = {r["money_type"]: r["amount"] for r in snap["wallets"]}
            check("db_achievement_claim_reward_granted",
                  wal_a.get(3) == 5005 or bag_a.get(770002, 0) >= 5,
                  {"wallets": wal_a, "bag_770002": bag_a.get(770002)})
            check("db_state_rev_advanced", (state_doc.get("state_rev") or 0) >= 1, state_doc.get("state_rev"))

        elif domain == "gacha_store":
            roster = [1001, 1004]
            chars = {str(inst(1001)): char_obj(1, 0), str(inst(1004)): char_obj(1, 0)}
            env = base_envelope(
                rid, items=[[21100001, 20], [21100002, 20], [21100003, 10]],
                wallet={"1": 5000000, "3": 5000000, "7": 5000000, "16": 5000000},
                roster=roster, chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars},
            )
            steps = send_steps([
                ("gacha_info", 10722, b""),
                ("gacha_pull", 10720, fv(1, 1001) + fv(3, 123456789)),
                ("gacha_info2", 10722, b""),
                ("shop_info", 10400, fv(1, 202)),
                ("shop_buy", 10402, fv(1, 202) + fb(2, fv(1, 20100001) + fv(2, 1))),
                ("shop_info2", 10400, fv(1, 202)),
            ], wait_ms=350)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            gi = replies_of(sess, "gacha_info", 10723)
            check("gacha_pool_info_present", bool(gi), gi[0].hex()[:80] if gi else None)
            gp = replies_of(sess, "gacha_pull", 10721)
            check("gacha_pull_reply", bool(gp) and get_var(gp[0], 1) == 0, gp[0].hex()[:80] if gp else None)
            si = replies_of(sess, "shop_info", 10401)
            goods = []
            if si:
                for gb in get_bytes(si[0], 3):
                    gf = parse_fields(gb)
                    goods.append((get_var(gf, 1), get_var(gf, 2), get_var(gf, 3)))
            check("shop_202_goods_present", any(x[0] == 20100001 for x in goods), goods[:8])
            sb = replies_of(sess, "shop_buy", 10403)
            check("shop_buy_reply", bool(sb) and get_var(sb[0], 1) == 0 and get_var(sb[0], 2) == 202,
                  [(get_var(s, 1), get_var(s, 2)) for s in sb])
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_gacha_cost_consumed", bag.get(21100001) == 19, bag)
            docs = {d["domain"]: d["doc"] for d in snap["documents"]}
            gacha_doc = docs.get("progression.gacha") or {}
            p1001 = (gacha_doc.get("1001") or gacha_doc.get(1001) or {})
            check("db_gacha_document_persisted", int(p1001.get("total_draws") or 0) == 1, p1001)
            check("db_shop_purchase_document_or_bag",
                  "progression.shop" in docs or bag.get(21207001, 0) >= 1,
                  {"domains": list(docs.keys()), "bag_20100001_related": {k: v for k, v in bag.items() if k > 21200000}})

        elif domain == "equipment_epiphanies":
            tid = h.tables.pick_key("main_equipment") or 71201011
            roster = [1001]
            chars = {str(inst(1001)): char_obj(1, 0)}
            uniq = 9_000_000_000_000_000_001
            equip = {str(uniq): {
                "uid": uniq, "tid": tid, "owner_uid": 0, "is_lock": False,
                "refine": [0, 0, 0], "enchant_slots": [], "enchant_candidate": 0,
                "total_enchant": 0,
            }}
            env = base_envelope(
                rid, items=[[13000001, 5]], wallet={"1": 5000000, "3": 5000},
                roster=roster, chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars, "equipment": equip, "next_equip_id": uniq + 10},
            )
            steps = send_steps([
                ("equip_list", 22000, fv(1, 1)),
                ("equip_wear", 22002, fv(1, uniq) + fv(2, inst(1001))),
                ("equip_refine", 22012, fv(1, uniq) + fv(3, 1)),
                ("equip_list2", 22000, fv(1, 1)),
            ], wait_ms=350)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            ed = replies_of(sess, "equip_list", 22001)
            check("equipment_data_reply", bool(ed) and get_var(ed[0], 1) == 0, ed[0].hex()[:80] if ed else None)
            ew = replies_of(sess, "equip_wear", 22003)
            check("equipment_wear_reply", bool(ew) and get_var(ew[0], 1) == 0 and get_var(ew[0], 2) == uniq and get_var(ew[0], 3) == inst(1001),
                  [(get_var(e, 1), get_var(e, 2), get_var(e, 3)) for e in ew])
            er = replies_of(sess, "equip_refine", 22013)
            check("equipment_refine_reply", bool(er) and get_var(er[0], 1) == 0 and any(get_var(er[0], 6) == 1 for _ in [0]) if er else False,
                  [(f, w, v) for f, w, v in (parse_fields(er[0]) if er else []) if w == 0])
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            ui = snap["unique_items"]
            row = next((r for r in ui if r["kind"] == "equipment" and r["uniq_id"] == uniq), None)
            check("db_unique_equipment_persisted", bool(row) and row["item_id"] == tid, row)
            data = (row or {}).get("data") or {}
            check("db_equipment_owner_and_refine", data.get("owner_uid") == inst(1001) and (data.get("refine") or [0])[0] >= 1,
                  {"owner_uid": data.get("owner_uid"), "refine": data.get("refine")})
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            wal = {r["money_type"]: r["amount"] for r in snap["wallets"]}
            check("db_refine_cost_consumed", bag.get(13000001) == 4 and wal.get(1, 0) < 5000000, {"bag": bag, "wallet1": wal.get(1)})

        elif domain == "psyche_constellation":
            roster = [1001, 1002]
            chars = {str(inst(1001)): char_obj(1, 0), str(inst(1002)): char_obj(1, 0)}
            awaken = h.tables.char_awaken_item(1001) or 770002
            env = base_envelope(
                rid, items=[[awaken, 3]], wallet={"1": 5000, "3": 5000},
                roster=roster, chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars},
            )
            steps = send_steps([
                ("con_query", 22800, b""),
                ("con_active", 22802, fv(1, inst(1001)) + fv(2, 1)),
                ("con_query2", 22800, b""),
                ("talent_query", 10500, b""),
            ], wait_ms=320)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            cq = replies_of(sess, "con_query", 22801)
            check("constellation_query_reply", bool(cq) and get_var(cq[0], 1) == 0, cq[0].hex()[:80] if cq else None)
            ca = replies_of(sess, "con_active", 22803)
            check("constellation_activate_reply", bool(ca) and get_var(ca[0], 1) == 0, ca[0].hex() if ca else None)
            cq2 = replies_of(sess, "con_query2", 22801)
            pts = []
            if cq2:
                for eb in get_bytes(cq2[0], 2):
                    ef = parse_fields(eb)
                    if get_var(ef, 1) == inst(1001):
                        pts = [x for b in get_bytes(ef, 2) for x in unpack_varints(b)]
            check("constellation_point_in_query", 1 in pts, pts)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            docs = {d["domain"]: d["doc"] for d in snap["documents"]}
            con = docs.get("progression.constellation") or {}
            act = con.get("activated") or {}
            check("db_constellation_document", 1 in (act.get("1001") or act.get(1001) or []) or any(1 in v for v in act.values()),
                  {"activated": act, "awaken": awaken})
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_awaken_item_consumed", bag.get(awaken) == 2 or (awaken in bag and bag[awaken] >= 0 and bag.get(awaken) == 2), {"awaken": awaken, "bag": bag})

        elif domain == "team_reactor":
            roster = [1001, 1002]
            chars = {str(inst(1001)): char_obj(1, 0), str(inst(1002)): char_obj(1, 0)}
            gem = 21501028 if h.tables.item_exists(21501028) else 770002
            env = base_envelope(
                rid, items=[[gem, 2]], wallet={"1": 5000, "3": 5000},
                roster=roster, chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars},
            )
            m1 = fv(1, 1) + fv(2, inst(1001)) + fv(3, 1001) + fb(4, fv(1, 1) + fv(2, gem) + fv(3, 1))
            m2 = fv(1, 2) + fv(2, inst(1002)) + fv(3, 1002)
            team_body = fb(1, fb(3, m1) + fb(3, m2))
            steps = send_steps([
                ("team_query", 10120, b""),
                ("team_update", 10108, team_body),
                ("team_cur", 10149, b""),
            ], wait_ms=320)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            tq = replies_of(sess, "team_query", 10121)
            check("team_query_reply", bool(tq), tq[0].hex()[:80] if tq else None)
            tu = replies_of(sess, "team_update", 10109)
            check("team_update_reply", bool(tu) and get_var(tu[0], 1) == 0, tu[0].hex()[:80] if tu else None)
            tc = replies_of(sess, "team_cur", 10150)
            check("team_cur_reply", bool(tc), tc[0].hex()[:80] if tc else None)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            members = snap["team_members"]
            check("db_team_members_persisted",
                  len(members) == 2 and {m["char_id"] for m in members} == {1001, 1002},
                  members)
            row1 = next((m for m in members if m["char_id"] == 1001), {})
            gems = row1.get("gems") or []
            gem_ids = []
            for g in gems:
                if isinstance(g, dict):
                    gem_ids.append(g.get("item_id") or g.get("item"))
                elif isinstance(g, (list, tuple)) and len(g) >= 2:
                    gem_ids.append(g[1])
            check("db_reactor_catalyst_gem_persisted", any(x == gem for x in gem_ids), {"gem": gem, "gems": gems})
            check("db_team_state_slot", len(snap["team_state"]) == 1, snap["team_state"])

        elif domain == "vitality_economy":
            roster = [1001]
            chars = {str(inst(1001)): char_obj(1, 0)}
            env = base_envelope(
                rid, items=[[770003, 10], [21308001, 3]], wallet={"1": 5000, "3": 5000},
                roster=roster, chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars, "stamina": 100, "stamina_fulltime_ms": 0},
            )
            steps = send_steps([
                ("use_vitality", 10213, fv(1, 21308001) + fv(2, 1)),
                ("attr_query", 20800, b""),
            ], wait_ms=320)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            ur = replies_of(sess, "use_vitality", 10214)
            check("vitality_item_use_reply",
                  bool(ur) and get_var(ur[0], 1) == 0 and get_var(ur[0], 2) == 21308001 and get_var(ur[0], 3) == 1,
                  [(get_var(u, 1), get_var(u, 2), get_var(u, 3)) for u in ur])
            attr = replies_of(sess, "use_vitality", 10205)
            attrs = {}
            for b in attr:
                for ab in get_bytes(b, 1):
                    af = parse_fields(ab)
                    ty = get_var(af, 1)
                    v3 = get_var(af, 3)
                    v4 = get_var(af, 4)
                    if ty is not None and v3 is not None:
                        attrs[ty] = v3
            check("vitality_attr3_increased", attrs.get(3, 0) == 160, attrs)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            docs = {d["domain"]: d["doc"] for d in snap["documents"]}
            vit = docs.get("progression.vitality") or {}
            prog_env = (state_doc.get("state") or {}).get("progression") or {}
            check("db_vitality_persisted", prog_env.get("stamina") == 160 or vit.get("stamina") == 160,
                  {"env_stamina": prog_env.get("stamina"), "doc": vit})
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_vitality_item_consumed", bag.get(21308001) == 2 and bag.get(770003) == 10, bag)
            pol = psql_json(h.sec, "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT version FROM admin.reward_policy_versions ORDER BY version DESC LIMIT 1) t")
            eco = psql_json(h.sec, "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT profile_id FROM admin.economy_active) t")
            notes.append(f"active admin reward policy versions={len(pol or [])}, economy active={eco}")

        elif domain == "world_collections":
            roster = [1001]
            chars = {str(inst(1001)): char_obj(1, 0)}
            env = base_envelope(
                rid, items=[], wallet={"1": 5000, "3": 5000}, roster=roster,
                chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars},
                documents={
                    "unlock_read": [], "collect": {}, "interact": {}, "npc_interact": {},
                    "guide": {}, "world": {"savepoints": [1101], "current_savepoint": 1101, "teleports": []},
                    "events": 0, "newbie": {}, "acttask": {}, "affinity_quest": {}, "story_letters": {},
                },
            )
            chest = 1104045
            steps = send_steps([
                ("savepoint_unlock", 20000, fv(1, 12020003)),
                ("world_clock", 20012, fv(1, 600) + fv(2, 2) + fv(3, 1)),
                ("collect_chest", 20102, fv(1, chest) + fv(3, 1)),
                ("collect_chest_again", 20102, fv(1, chest) + fv(3, 1)),
            ], wait_ms=350)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            sp = replies_of(sess, "savepoint_unlock", 20001)
            check("savepoint_unlock_reply", bool(sp) and get_var(sp[0], 2) == 12020003, sp[0].hex() if sp else None)
            wc = replies_of(sess, "world_clock", 20013)
            check("world_clock_reply", bool(wc) and get_var(wc[0], 2) == 600 and get_var(wc[0], 3) == 2,
                  [(get_var(w, 2), get_var(w, 3)) for w in wc])
            c1 = replies_of(sess, "collect_chest", 20103)
            check("collection_operate_reply", bool(c1), c1[0].hex()[:80] if c1 else None)
            c2 = replies_of(sess, "collect_chest_again", 20103)
            check("collection_repeat_reply", bool(c2), c2[0].hex()[:80] if c2 else None)
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            docs_rows = {d["domain"]: d for d in snap["documents"]}
            world = (docs_rows.get("world") or {}).get("doc") or {}
            check("db_world_savepoints_persisted", 12020003 in (world.get("savepoints") or []), world.get("savepoints"))
            prog = (state_doc.get("state") or {}).get("progression") or {}
            check("db_world_clock_persisted", prog.get("world_time") == 600 and prog.get("world_weather") == 2,
                  {"world_time": prog.get("world_time"), "weather": prog.get("world_weather")})
            collect_doc = (docs_rows.get("collect") or {}).get("doc") or {}
            items_col = collect_doc.get("items") or []
            check("db_collection_chest_state", any(int(x.get("uniq", 0)) == chest for x in items_col if isinstance(x, dict)),
                  {"collect_doc_keys": list(collect_doc.keys()), "items": len(items_col)})
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_chest_reward_granted_once", bag.get(41030001) == 1, bag)

        elif domain == "affinity_side":
            roster = [1001, 1004]
            chars = {str(inst(1001)): char_obj(1, 0), str(inst(1004)): char_obj(1, 0)}
            gift_item = 21900006
            env = base_envelope(
                rid, items=[[gift_item, 2]], wallet={"1": 5000, "3": 5000},
                roster=roster, chars=legacy_chars_map(roster, chars),
                prog_extra={"chars": chars},
                documents={
                    "unlock_read": [], "collect": {}, "interact": {}, "npc_interact": {},
                    "guide": {}, "world": {}, "events": 0, "newbie": {}, "acttask": {},
                    "affinity_quest": {},
                    "story_letters": {"delivered": [31150007]},
                },
            )
            gift_body = fv(1, inst(1004)) + fb(2, fv(1, gift_item) + fv(2, 1))
            steps = send_steps([
                ("aff_info", 22300, b""),
                ("aff_gift", 22306, gift_body),
                ("aff_info2", 22300, b""),
                ("letters_list", 23000, b""),
                ("letter_read", 23003, fv(1, 31150007)),
            ], wait_ms=350)
            h.import_envelope(acct["account_id"], env, domain)
            sess = h.run_session(domain, acct, steps)
            check("login_ok", sess["login_ok"])
            ai = replies_of(sess, "aff_info", 22301)
            check("affinity_info_reply", bool(ai) and get_var(ai[0], 1) == 0, ai[0].hex()[:80] if ai else None)
            ag = replies_of(sess, "aff_gift", 22307)
            check("affinity_gift_reply", bool(ag) and get_var(ag[0], 1) == 0, ag[0].hex()[:120] if ag else None)
            ai2 = replies_of(sess, "aff_info2", 22301)
            check("affinity_info_after", bool(ai2), ai2[0].hex()[:120] if ai2 else None)
            ll = replies_of(sess, "letters_list", 23001)
            letter_ids = []
            if ll:
                for eb in get_bytes(ll[0], 2):
                    ef = parse_fields(eb)
                    letter_ids.append(get_var(ef, 1))
            check("story_letter_delivered_listed", 31150007 in letter_ids, letter_ids)
            lr = replies_of(sess, "letter_read", 23004)
            check("letter_read_reply", bool(lr) and get_var(lr[0], 1) == 0 and get_var(lr[0], 2) == 31150007,
                  [(get_var(x, 1), get_var(x, 2)) for x in lr])
            snap = h.db_snapshot(acct["account_id"])
            state_doc = h.account_state(acct["account_id"])
            docs = {d["domain"]: d["doc"] for d in snap["documents"]}
            aff = docs.get("progression.affinity") or {}
            check("db_affinity_document", bool(aff) and ("1004" in aff or 1004 in aff or "levels" in aff),
                  {"affinity_keys": list(aff.keys()) if isinstance(aff, dict) else type(aff).__name__, "affinity": aff})
            bag = {r["item_id"]: r["count"] for r in snap["bag_items"]}
            check("db_affinity_gift_consumed", bag.get(gift_item) == 1, bag)
            prog = (state_doc.get("state") or {}).get("progression") or {}
            check("db_letter_read_persisted", 31150007 in (prog.get("letters_read") or []),
                  {"letters_read": prog.get("letters_read")})
        else:
            raise RuntimeError(f"unknown domain {domain}")

        # Persist evidence for all reached states
        if snap is not None:
            (EVIDENCE / "state" / f"{domain}-db.json").write_text(
                redact(json.dumps(snap, indent=1, ensure_ascii=False), h.sec, h.extra_secrets) + "\n", encoding="utf-8")
        if state_doc is not None:
            h.save_state_evidence(domain, acct["account_id"], state_doc)

        ok = bool(checks) and all(c["ok"] for c in checks)
        return {
            "domain": domain,
            "ok": ok,
            "account_id": acct["account_id"] if acct else None,
            "username": acct["username"] if acct else None,
            "role_id": acct["role_id"] if acct else None,
            "checks": checks,
            "notes": notes,
            "evidence": {
                "session": str(EVIDENCE / "sessions" / f"{domain}.jsonl"),
                "state": str(EVIDENCE / "state" / f"{domain}.json"),
                "db_snapshot": str(EVIDENCE / "state" / f"{domain}-db.json"),
            },
            "elapsed_s": round(time.time() - t0, 2),
        }
    except Exception as e:
        import traceback
        tb = traceback.format_exc()
        return {
            "domain": domain,
            "ok": False,
            "account_id": acct["account_id"] if acct else None,
            "username": acct["username"] if acct else None,
            "checks": checks + [{"name": "harness_exception", "ok": False,
                                 "detail": redact(str(e), h.sec, h.extra_secrets) + " | " + redact(tb, h.sec, h.extra_secrets)[-1200:]}],
            "notes": notes,
            "elapsed_s": round(time.time() - t0, 2),
        }


def get_bytes_from_list(fields, num):
    for f, w, v in fields:
        if f == num and w == 2:
            return v
    return None


def get_var_from(fields, num):
    for f, w, v in fields:
        if f == num and w == 0:
            return v
    return None


def unpack_varints(b: bytes):
    out = []
    i = 0
    while i < len(b):
        v = 0
        shift = 0
        while i < len(b):
            x = b[i]
            i += 1
            v |= (x & 0x7F) << shift
            shift += 7
            if not (x & 0x80):
                break
        out.append(v)
    return out


ALL_DOMAINS = [
    "inventory_currency", "character_progression", "welcome_entitlement",
    "mail_flow", "quest_progression", "achievements", "gacha_store",
    "equipment_epiphanies", "psyche_constellation", "team_reactor",
    "vitality_economy", "world_collections", "affinity_side",
]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--domains", default="all", help="comma list or all")
    ap.add_argument("--keep-server", action="store_true")
    args = ap.parse_args(argv)
    domains = ALL_DOMAINS if args.domains == "all" else [d.strip() for d in args.domains.split(",") if d.strip()]
    h = Harness(args)
    report = {"tool": "g4_domain_parity", "run_id": h.run_token, "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "domains": []}
    setup_error = None
    try:
        h.setup_database()
        h.setup_policy_and_welcome()
        data_dir = h.prepare_stage()
        h.start_server(data_dir)
        report["setup"] = h.diag
        for dom in domains:
            res = run_domain(h, dom)
            report["domains"].append(res)
            print(f"[{dom}] {'PASS' if res['ok'] else 'FAIL'} ({res['elapsed_s']}s)")
            for c in res["checks"]:
                if not c["ok"]:
                    print(f"   FAIL {c['name']}: {c['detail'][:300]}")
    except Exception as e:
        setup_error = redact(str(e), h.sec, h.extra_secrets)
        print("SETUP/ERROR:", setup_error)
        report["error"] = setup_error
        report["setup"] = h.diag
    finally:
        if setup_error is None:
            report["setup"] = h.diag
        if not args.keep_server:
            h.stop_server()
        report["finished_utc"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        report["passed"] = sum(1 for d in report["domains"] if d.get("ok"))
        report["failed"] = sum(1 for d in report["domains"] if not d.get("ok"))
        h.finish(report)
    print(f"RESULT passed={report.get('passed',0)} failed={report.get('failed',0)} report={EVIDENCE / 'reports' / 'latest.json'}")
    return 0 if setup_error is None and report.get("failed", 1) == 0 else 1


if __name__ == "__main__":
    sys.exit(main())

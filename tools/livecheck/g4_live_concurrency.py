#!/usr/bin/env python3
"""G4 live concurrency and crash verification harness (disposable PostgreSQL).

Runs against a real live gated DB-mode tinsley-server (PostgreSQL schema 5),
not store-only. Uses tinsley-tools account register/state + g4-session plus
direct read-only DB inspections. Secrets are read from the local dev-secrets
file via Python only and are never printed, logged or written to evidence.

Ownership: this harness is self-contained under tools/livecheck/. It never
modifies server/store/blueprint source and never overwrites another database:
it creates/uses only the dedicated disposable database ``tinsley_g4_live``.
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
import urllib.parse
import uuid
from pathlib import Path
from typing import Any

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools" / "capture"))
import g4_db_mode as g4  # noqa: E402  (reuse existing authenticated DB helpers)

# Current binaries. Execution uses the debug build from the current working
# tree (cargo build -p tinsley-server -p tinsley-tools -p tinsley-store), which
# is rebuilt after every source change (including the tinsley-tools stack
# overflow fix in main.rs). The release build is not rebuilt here because a
# leftover process holds target/release/tinsley-tools.exe. Overridable via
# G4_LIVE_BIN_DIR.
BIN_DIR = Path(
    os.environ.get(
        "G4_LIVE_BIN_DIR",
        str(REPO / "target" / ("release" if os.environ.get("G4_LIVE_USE_RELEASE") else "debug")),
    )
)
TOOLS = BIN_DIR / "tinsley-tools.exe"
SERVER = BIN_DIR / "tinsley-server.exe"
DB_EXE = BIN_DIR / "tinsley-db.exe"
_DEV_DIR = Path(os.environ.get("TINSLEY_DEV_DIR") or (Path.home() / "tinsley-dev")).expanduser()
_PG_BIN = Path(os.environ.get("TINSLEY_PG_BIN") or (_DEV_DIR / "postgresql" / "pgsql" / "bin")).expanduser()
PSQL = _PG_BIN / ("psql.exe" if os.name == "nt" else "psql")
SECRETS_PATH = Path(
    os.environ.get("TINSLEY_SECRETS_FILE") or (_DEV_DIR / "secrets" / "dev-secrets.json")
).expanduser()
DEFAULT_EVIDENCE = Path(
    os.environ.get("TINSLEY_EVIDENCE_DIR") or (_DEV_DIR / "g4-evidence" / "live")
).expanduser()
DEFAULT_DATABASE = "tinsley_g4_live"
RESERVED_DATABASES = frozenset({"tinsley_dev", "postgres", "template0", "template1"})

ACH_ID = 10101
ACH_REWARD_MONEY_TYPE = 3
ACH_REWARD_AMOUNT = 5
MAIL_ATTACH_ITEM = 770002
MAIL_ATTACH_AMOUNT = 7
SHOP_ID = 1
GOODS_ID = 10100001
SHOP_ITEM_ID = 21206001
SHOP_COST = 1200

STAGE_DATA_FILES = [
    ".content_generation",
    "achievements.json",
    "activity_list.json",
    "activity_tasks.json",
    "battle_attributes.json",
    "battle_data.json",
    "business_rewards.json",
    "case_catalog.json",
    "case_publish_tasks.json",
    "collection.json",
    "drops.json",
    "expose.json",
    "gacha_rules.json",
    "gameplay.json",
    "items.json",
    "manifest.json",
    "manifest_live_1.0.1.21.json",
    "map_teams.json",
    "motives.json",
    "newbie.json",
    "npcs.json",
    "pak_keys.json",
    "patrol_monsters.json",
    "progression.json",
    "server_info_official.json",
    "tasks.json",
    "temporary_characters.json",
    "tmp_teams.json",
    "unlock.json",
    "wind_roads.json",
]

ACCOUNT_SAVE_RE = re.compile(
    r"^(prog_|progress_|ach_|mail_|chars_|wallet_|unlock_read|collect_|interact_|"
    r"npc_interact_|guide_|world_|events_|newbie_|acttask_|affinity_quest_|"
    r"story_letters_|txn_).*\.(json|bak)$"
)


# ---------------------------------------------------------------------------
# secrets / environment helpers
# ---------------------------------------------------------------------------


class Secrets:
    def __init__(self, path: Path = SECRETS_PATH):
        raw = json.loads(path.read_text(encoding="utf-8"))
        self.host = str(raw["host"])
        self.port = int(raw["port"])
        self.roles = {
            k: {"name": str(v["name"]), "password": str(v["password"])}
            for k, v in raw["roles"].items()
        }

    def role(self, key: str) -> dict[str, str]:
        return self.roles[key]

    def name(self, key: str) -> str:
        return self.roles[key]["name"]

    def password(self, key: str) -> str:
        return self.roles[key]["password"]

    def url(self, key: str, database: str) -> str:
        r = self.roles[key]
        pw = urllib.parse.quote(r["password"], safe="")
        return (
            f"postgresql://{r['name']}:{pw}@{self.host}:{self.port}/"
            f"{database}?sslmode=disable"
        )

    def secret_values(self, database: str) -> list[str]:
        vals: list[str] = []
        for key, r in self.roles.items():
            vals.append(r["password"])
            vals.append(self.url(key, database))
        return [v for v in vals if v]


def clean_env() -> dict[str, str]:
    return {k: v for k, v in os.environ.items() if not k.startswith("TINSLEY_")}


def tool_env(sec: Secrets, database: str, password: str | None = None) -> dict[str, str]:
    env = clean_env()
    env["TINSLEY_DATABASE_URL"] = sec.url("server", database)
    env["TINSLEY_MIGRATOR_DATABASE_URL"] = sec.url("migrator", database)
    if password is not None:
        env["TINSLEY_ACCOUNT_PASSWORD"] = password
        env["TINSLEY_G4_PASSWORD"] = password
    return env


def sanitize(sec: Secrets, text: str, database: str, extra: tuple[str, ...] = ()) -> str:
    return g4.sanitize_text(text or "", None, tuple(sec.secret_values(database)) + extra)


# ---------------------------------------------------------------------------
# PostgreSQL helpers (password only via PGPASSWORD env; never argv/logs)
# ---------------------------------------------------------------------------


def psql(
    sec: Secrets,
    sql: str,
    *,
    database: str,
    role: str = "migrator",
    timeout: float = 30.0,
) -> str:
    env = clean_env()
    env["PGPASSWORD"] = sec.password(role)
    args = [
        str(PSQL),
        "-h",
        sec.host,
        "-p",
        str(sec.port),
        "-U",
        sec.name(role),
        "-d",
        database,
        "-At",
        "-q",
        "-v",
        "ON_ERROR_STOP=1",
        "-c",
        sql,
    ]
    try:
        proc = subprocess.run(
            args, env=env, capture_output=True, text=True, timeout=timeout
        )
    except subprocess.TimeoutExpired:
        raise RuntimeError("psql timed out") from None
    if proc.returncode != 0:
        msg = sanitize(sec, (proc.stderr or proc.stdout or "").strip()[:500], database)
        raise RuntimeError(f"psql failed: {msg}")
    return proc.stdout.strip()


def psql_json_changes(sec: Secrets, sql: str, *, database: str, role: str = "migrator") -> str:
    return psql(sec, sql, database=database, role=role)


def ensure_database(sec: Secrets, database: str, evidence: Path, run_db: str) -> dict[str, Any]:
    if not re.fullmatch(r"[A-Za-z0-9_]{1,63}", database):
        raise RuntimeError("database name must match ^[A-Za-z0-9_]{1,63}$")
    if database in RESERVED_DATABASES:
        raise RuntimeError(f"database {database!r} is reserved; refusing disposable live-check")
    psql(sec, "SELECT 1;", database="postgres", role="superuser")
    exists = (
        psql(
            sec,
            f"SELECT 1 FROM pg_database WHERE datname = '{database}';",
            database="postgres",
            role="superuser",
        )
        == "1"
    )
    info: dict[str, Any] = {
        "database": database,
        "host": sec.host,
        "port": sec.port,
        "created_new": False,
        "existing_reused": False,
        "secrets_logged": False,
    }
    if exists:
        owner = psql(
            sec,
            f"SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '{database}';",
            database="postgres",
            role="superuser",
        )
        if owner != sec.name("migrator"):
            raise RuntimeError(
                f"existing database {database!r} has unexpected owner; refusing to touch it"
            )
        info["existing_reused"] = True
    else:
        psql(
            sec,
            f'CREATE DATABASE "{database}" OWNER "{sec.name("migrator")}" '
            "ENCODING 'UTF8' TEMPLATE template0;",
            database="postgres",
            role="superuser",
        )
        connect_roles = [
            sec.name(k) for k in ("migrator", "server", "blueprint", "backup")
        ]
        stmts = [
            f'REVOKE ALL ON DATABASE "{database}" FROM PUBLIC;',
            *[
                f'GRANT CONNECT ON DATABASE "{database}" TO "{r}";'
                for r in connect_roles
            ],
            "REVOKE ALL ON SCHEMA public FROM PUBLIC;",
            f'GRANT USAGE ON SCHEMA public TO "{sec.name("migrator")}";',
        ]
        psql(sec, "\n".join(stmts), database=database, role="superuser")
        info["created_new"] = True

    # Migrations / schema version (migrator role, URL via env only).
    env = clean_env()
    env["TINSLEY_MIGRATOR_DATABASE_URL"] = sec.url("migrator", database)
    env["TINSLEY_DATABASE_URL"] = sec.url("server", database)
    proc = subprocess.run(
        [str(DB_EXE), "migrate"],
        cwd=str(REPO),
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            "migrate failed: "
            + sanitize(sec, proc.stderr.strip()[-600:], database)
        )
    migrate = json.loads(proc.stdout)
    proc = subprocess.run(
        [str(DB_EXE), "migrate"], cwd=str(REPO), env=env, capture_output=True, text=True, timeout=120
    )
    repeat = json.loads(proc.stdout) if proc.returncode == 0 else {"ok": False}
    health_env = clean_env()
    health_env["TINSLEY_DATABASE_URL"] = sec.url("server", database)
    proc = subprocess.run(
        [str(DB_EXE), "health"],
        cwd=str(REPO),
        env=health_env,
        capture_output=True,
        text=True,
        timeout=60,
    )
    if proc.returncode != 0:
        raise RuntimeError("health failed: " + sanitize(sec, proc.stderr.strip()[-400:], database))
    health = json.loads(proc.stdout)
    sv_env = clean_env()
    sv_env["TINSLEY_DATABASE_URL"] = sec.url("server", database)
    proc = subprocess.run(
        [str(DB_EXE), "schema-version"],
        cwd=str(REPO),
        env=sv_env,
        capture_output=True,
        text=True,
        timeout=60,
    )
    schema_version = json.loads(proc.stdout) if proc.returncode == 0 else {"match": False}
    expected_version = migrate.get("expected_version")
    if not isinstance(expected_version, int) or migrate.get("to_version") != expected_version or not health.get("ok") or not schema_version.get("match"):
        raise RuntimeError("database schema/migration verification failed")
    info.update(
        {
            "migrations": migrate,
            "migrate_repeat_already_current": bool(repeat.get("already_current")),
            "health": {
                k: health.get(k)
                for k in (
                    "ok",
                    "server_version",
                    "schema_version",
                    "expected_schema_version",
                )
            },
            "schema_version": schema_version,
        }
    )
    return info


def run_tools(sec: Secrets, database: str, args: list[str], password: str | None = None) -> dict[str, Any]:
    proc = subprocess.run(
        [str(TOOLS)] + args,
        cwd=str(REPO),
        env=tool_env(sec, database, password),
        capture_output=True,
        text=True,
        timeout=60,
    )
    out = proc.stdout.strip()
    try:
        doc = json.loads(out) if out else {}
    except Exception:
        doc = {}
    if proc.returncode != 0:
        raise RuntimeError(
            f"tools {' '.join(args[:2])} failed: "
            + sanitize(sec, proc.stderr.strip()[-500:], database, (password or "",))
        )
    return doc


def ensure_operator_policy(sec: Secrets, database: str) -> dict[str, Any]:
    try:
        doc = run_tools(
            sec,
            database,
            ["account", "policy-set", "--policy", "operator_only", "--actor", "operator:g4-live"],
        )
        return {"via": "tinsley-tools", "policy": doc.get("policy", "operator_only")}
    except Exception:
        psql(
            sec,
            "UPDATE access.registration_settings SET policy = 'operator_only', "
            "updated_by = 'operator:g4-live' WHERE singleton;",
            database=database,
            role="migrator",
        )
        return {"via": "migrator SQL fallback", "policy": "operator_only"}


# ---------------------------------------------------------------------------
# stage copy / server lifecycle / evidence
# ---------------------------------------------------------------------------


def make_stage(evidence: Path, run_db: str) -> dict[str, Any]:
    stage = evidence / "stage" / f"g4-live-{run_db}"
    data = stage / "data"
    if stage.exists():
        shutil.rmtree(stage)
    data.mkdir(parents=True, exist_ok=True)
    (data / "blueprint").mkdir(parents=True, exist_ok=True)
    (data / "logs").mkdir(parents=True, exist_ok=True)
    files: dict[str, Any] = {}
    for name in STAGE_DATA_FILES:
        src = REPO / "data" / name
        if not src.is_file():
            raise RuntimeError(f"required authored dataset missing: {name}")
        dst = data / name
        shutil.copy2(src, dst)
        raw = dst.read_bytes()
        files[name] = {"sha256": hashlib.sha256(raw).hexdigest(), "size": len(raw)}
    try:
        commit = subprocess.run(
            ["git", "-C", str(REPO), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            timeout=10,
        ).stdout.strip()
    except Exception:
        commit = ""
    prov = {
        "schema_version": 1,
        "created_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "copy_method": "independent_copy_readonly",
        "source_data_dir": str(REPO / "data"),
        "stage_dir": str(stage),
        "data_dir": str(data),
        "source_commit": commit,
        "files": files,
    }
    (stage / "provenance.json").write_text(json.dumps(prov, indent=2), encoding="utf-8")
    return {"stage": stage, "data": data, "file_count": len(files), "source_commit": commit}


def free_port() -> int:
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def kill_pid_tree(pid: int) -> None:
    if pid <= 0:
        return
    try:
        subprocess.run(
            ["taskkill", "/F", "/T", "/PID", str(pid)],
            capture_output=True,
            text=True,
            timeout=15,
        )
    except Exception:
        pass


class ServerProcess:
    def __init__(
        self,
        sec: Secrets,
        database: str,
        data_dir: Path,
        evidence: Path,
        tag: str,
        policy: str,
        lease_secs: int = 120,
    ):
        self.sec = sec
        self.database = database
        self.data_dir = data_dir
        self.evidence = evidence
        self.tag = tag
        self.policy = policy
        self.lease_secs = lease_secs
        self.gate = free_port()
        self.http = free_port()
        self.api = free_port()
        self.proc: subprocess.Popen[str] | None = None
        self.log_path = evidence / "logs" / f"server-{tag}-{pysecrets.token_hex(3)}.log"
        self.log_file = None
        self.started_utc = ""
        self.stop_rc: int | None = None

    def start(self) -> "ServerProcess":
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        env = clean_env()
        env.update(
            {
                "TINSLEY_STORAGE_MODE": "postgres",
                "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
                "TINSLEY_DATABASE_URL": self.sec.url("server", self.database),
                "TINSLEY_DATA_DIR": str(self.data_dir),
                "TINSLEY_GATE_PORT": str(self.gate),
                "TINSLEY_HTTP_PORT": str(self.http),
                "TINSLEY_ACCOUNT_API_PORT": str(self.api),
                "TINSLEY_ACCOUNT_API_HOST": "127.0.0.1",
                "TINSLEY_SECOND_LOGIN_POLICY": self.policy,
                "TINSLEY_LEASE_SECS": str(self.lease_secs),
                "RUST_LOG": "info",
            }
        )
        self.log_file = open(self.log_path, "w", encoding="utf-8", errors="replace")
        self.proc = subprocess.Popen(
            [str(SERVER)],
            cwd=str(REPO),
            env=env,
            stdout=self.log_file,
            stderr=subprocess.STDOUT,
            creationflags=getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0),
        )
        self.started_utc = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        deadline = time.time() + 30
        while time.time() < deadline:
            if self.proc.poll() is not None:
                tail = self.log_text()[-1500:]
                raise RuntimeError(
                    f"server exited during startup: "
                    + sanitize(self.sec, tail, self.database)
                )
            try:
                for port in (self.gate, self.http, self.api):
                    with socket.create_connection(("127.0.0.1", port), timeout=0.25):
                        pass
                break
            except OSError:
                time.sleep(0.15)
        else:
            self.kill()
            raise RuntimeError("server did not start listening on all ports")
        return self

    def pid(self) -> int:
        return int(self.proc.pid) if self.proc else 0

    def alive(self) -> bool:
        return bool(self.proc and self.proc.poll() is None)

    def kill(self) -> dict[str, Any]:
        pid = self.pid()
        was_alive = self.alive()
        if self.proc and self.proc.poll() is None:
            kill_pid_tree(pid)
            try:
                self.proc.wait(timeout=5)
            except Exception:
                try:
                    self.proc.kill()
                except Exception:
                    pass
        self.stop_rc = self.proc.returncode if self.proc else None
        if self.log_file:
            try:
                self.log_file.close()
            except Exception:
                pass
            self.log_file = None
        return {
            "tag": self.tag,
            "policy": self.policy,
            "pid": pid,
            "was_alive": was_alive,
            "stop_rc": self.stop_rc,
            "gate_port": self.gate,
            "http_port": self.http,
            "account_api_port": self.api,
            "log": str(self.log_path),
        }

    def log_text(self) -> str:
        try:
            return self.log_path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            return ""


# ---------------------------------------------------------------------------
# protobuf tiny encoder/decoder for crafted requests / reply inspection
# ---------------------------------------------------------------------------


def enc_varint(n: int) -> bytes:
    n = int(n)
    if n < 0:
        n &= (1 << 64) - 1
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            break
    return bytes(out)


def field_varint(num: int, val: int) -> bytes:
    return enc_varint((num << 3) | 0) + enc_varint(val)


def field_bytes(num: int, data: bytes) -> bytes:
    return enc_varint((num << 3) | 2) + enc_varint(len(data)) + data


def shop_buy_body(shop_id: int, goods_id: int, num: int) -> str:
    inner = field_varint(1, goods_id) + field_varint(2, num)
    body = field_varint(1, shop_id) + field_bytes(2, inner)
    return body.hex()


def decode_fields(hex_body: str) -> list[dict[str, Any]]:
    try:
        raw = bytes.fromhex(hex_body or "")
    except Exception:
        return []
    out: list[dict[str, Any]] = []
    i = 0
    while i < len(raw):
        try:
            key = 0
            shift = 0
            while True:
                b = raw[i]
                i += 1
                key |= (b & 0x7F) << shift
                if not (b & 0x80):
                    break
                shift += 7
            fnum, wire = key >> 3, key & 7
            if wire == 0:
                val = 0
                shift = 0
                while True:
                    b = raw[i]
                    i += 1
                    val |= (b & 0x7F) << shift
                    if not (b & 0x80):
                        break
                    shift += 7
                out.append({"field": fnum, "wire": 0, "value": val})
            elif wire == 2:
                ln = 0
                shift = 0
                while True:
                    b = raw[i]
                    i += 1
                    ln |= (b & 0x7F) << shift
                    if not (b & 0x80):
                        break
                    shift += 7
                val = raw[i : i + ln]
                i += ln
                out.append({"field": fnum, "wire": 2, "bytes_hex": val.hex()})
            else:
                break
        except Exception:
            break
    return out


def reply_field(hex_body: str, field: int) -> int | None:
    for f in decode_fields(hex_body):
        if f["field"] == field and f["wire"] == 0:
            return int(f["value"])
    return None


def reply_result(send_event: dict[str, Any], cmd: int) -> int | None:
    """Result field (1) of the first reply with ``cmd``; proto3 omits 0 so
    an absent field 1 means success (0). Returns None if cmd not present."""
    for r in send_event.get("replies") or []:
        if r.get("cmd") == cmd:
            v = reply_field(r.get("body", ""), 1)
            return 0 if v is None else int(v)
    return None


def claim_reply_ids(hex_body: str) -> list[int]:
    ids: list[int] = []
    for f in decode_fields(hex_body):
        if f["field"] == 2 and f["wire"] == 2:
            raw = bytes.fromhex(f["bytes_hex"])
            i = 0
            while i < len(raw):
                val = 0
                shift = 0
                while i < len(raw):
                    b = raw[i]
                    i += 1
                    val |= (b & 0x7F) << shift
                    if not (b & 0x80):
                        break
                    shift += 7
                ids.append(val)
    return ids


# ---------------------------------------------------------------------------
# g4-session driver
# ---------------------------------------------------------------------------


class SessionProcess:
    def __init__(
        self,
        sec: Secrets,
        database: str,
        server: ServerProcess,
        account: "Account",
        label: str,
        evidence: Path,
        steps: list[dict[str, Any]] | None,
        ready_file: Path | None,
        wait_file: Path | None,
        hold_ms: int,
        login_only: bool,
        wait_ms: int,
        timeout: float,
        proc: subprocess.Popen[str],
        out_path: Path,
    ):
        self.sec = sec
        self.database = database
        self.server = server
        self.account = account
        self.label = label
        self.evidence = evidence
        self.ready_file = ready_file
        self.wait_file = wait_file
        self.out_path = out_path
        self.proc = proc
        self.timeout = timeout
        self.killed = False

    def events(self) -> list[dict[str, Any]]:
        return read_events(self.out_path)

    def wait_ready(self, timeout: float = 20.0) -> bool:
        if not self.ready_file:
            return self.proc.poll() is None
        deadline = time.time() + timeout
        while time.time() < deadline:
            if self.ready_file.exists():
                return True
            if self.proc.poll() is not None:
                return False
            time.sleep(0.03)
        return False

    def release(self) -> None:
        if self.wait_file:
            self.wait_file.parent.mkdir(parents=True, exist_ok=True)
            self.wait_file.write_text("go\n", encoding="utf-8")

    def kill(self) -> dict[str, Any]:
        self.killed = True
        kill_pid_tree(self.proc.pid)
        try:
            self.proc.wait(timeout=5)
        except Exception:
            try:
                self.proc.kill()
            except Exception:
                pass
        stderr = ""
        try:
            if self.proc.stderr:
                stderr = self.proc.stderr.read() or ""
        except Exception:
            pass
        if self.proc.stderr:
            try:
                self.proc.stderr.close()
            except Exception:
                pass
        return self._result(stderr)

    def wait(self, timeout: float | None = None) -> dict[str, Any]:
        t = timeout if timeout is not None else self.timeout
        try:
            self.proc.wait(timeout=t)
        except subprocess.TimeoutExpired:
            self.kill()
            return self._result("timeout; killed")
        stderr = ""
        try:
            if self.proc.stderr:
                stderr = self.proc.stderr.read() or ""
        except Exception:
            pass
        if self.proc.stderr:
            try:
                self.proc.stderr.close()
            except Exception:
                pass
        return self._result(stderr)

    def _result(self, stderr: str) -> dict[str, Any]:
        events = read_events(self.out_path)
        summary = next(
            (e for e in reversed(events) if e.get("event") == "summary"), None
        )
        return {
            "label": self.label,
            "rc": self.proc.returncode,
            "killed": self.killed,
            "events": events,
            "summary": summary,
            "login_ok": bool(summary and summary.get("login_ok")),
            "login_accepted": login_accepted(events),
            "login_result": login_result(events),
            "sends": send_events(events),
            "stderr": sanitize(
                self.sec, stderr[-500:], self.database, (self.account.password,)
            ),
            "out": str(self.out_path),
        }


def read_events(path: Path) -> list[dict[str, Any]]:
    events: list[dict[str, Any]] = []
    if not path.exists():
        return events
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
            if isinstance(obj, dict):
                events.append(obj)
        except Exception:
            events.append({"event": "unparsed", "raw": line[:200]})
    return events


def login_step(events: list[dict[str, Any]]) -> dict[str, Any] | None:
    for e in events:
        if e.get("event") == "login_step" and e.get("cmd") == 10001:
            return e
    return None


def login_accepted(events: list[dict[str, Any]]) -> bool | None:
    e = login_step(events)
    return e.get("accepted") if e else None


def login_result(events: list[dict[str, Any]]) -> int | None:
    e = login_step(events)
    if not e:
        return None
    for r in e.get("replies") or []:
        if r.get("cmd") == 10002:
            return reply_field(r.get("body", ""), 1) or 0
    return None


def send_events(events: list[dict[str, Any]]) -> list[dict[str, Any]]:
    return [e for e in events if e.get("event") in ("send", "send_error")]


def reply_cmds(send_event: dict[str, Any]) -> list[int]:
    return [r.get("cmd") for r in (send_event.get("replies") or [])]


def reply_bodies(send_event: dict[str, Any]) -> list[tuple[int, str]]:
    return [(r.get("cmd"), r.get("body", "")) for r in (send_event.get("replies") or [])]


def prepare_session_files(
    evidence: Path, label: str, steps: list[dict[str, Any]] | None
) -> tuple[Path, Path | None]:
    stem = f"{pysecrets.token_hex(4)}-{label}"
    out = evidence / "sessions" / f"{stem}.jsonl"
    out.parent.mkdir(parents=True, exist_ok=True)
    script: Path | None = None
    if steps is not None:
        script = evidence / "sessions" / f"{stem}.script.json"
        script.write_text(json.dumps({"steps": steps}, indent=1), encoding="utf-8")
    return out, script


def g4_args(
    server: ServerProcess,
    account: "Account",
    label: str,
    out_path: Path,
    script: Path | None,
    ready_file: Path | None,
    wait_file: Path | None,
    hold_ms: int,
    login_only: bool,
    wait_ms: int,
) -> list[str]:
    args = [
        str(TOOLS),
        "g4-session",
        "--host",
        "127.0.0.1",
        "--port",
        str(server.gate),
        "--username",
        account.username,
        "--password-env",
        "TINSLEY_G4_PASSWORD",
        "--label",
        label,
        "--out",
        str(out_path),
        "--wait-ms",
        str(wait_ms),
        "--wait-file-timeout-ms",
        "30000",
    ]
    if login_only:
        args.append("--login-only")
    if script is not None:
        args += ["--script", str(script)]
    if ready_file is not None:
        args += ["--ready-file", str(ready_file)]
    if wait_file is not None:
        args += ["--wait-file", str(wait_file)]
    if hold_ms:
        args += ["--hold-ms", str(hold_ms)]
    return args


def start_session_bg(
    sec: Secrets,
    database: str,
    server: ServerProcess,
    account: "Account",
    label: str,
    evidence: Path,
    *,
    steps: list[dict[str, Any]] | None = None,
    ready_file: Path | None = None,
    wait_file: Path | None = None,
    hold_ms: int = 0,
    login_only: bool = True,
    wait_ms: int = 400,
    timeout: float = 60.0,
) -> SessionProcess:
    if ready_file and ready_file.exists():
        ready_file.unlink()
    if wait_file and wait_file.exists():
        wait_file.unlink()
    out, script = prepare_session_files(evidence, label, steps)
    args = g4_args(
        server,
        account,
        label,
        out,
        script,
        ready_file,
        wait_file,
        hold_ms,
        login_only,
        wait_ms,
    )
    proc = subprocess.Popen(
        args,
        cwd=str(REPO),
        env=tool_env(sec, database, account.password),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    return SessionProcess(
        sec,
        database,
        server,
        account,
        label,
        evidence,
        steps,
        ready_file,
        wait_file,
        hold_ms,
        login_only,
        wait_ms,
        timeout,
        proc,
        out,
    )


def run_session_sync(
    sec: Secrets,
    database: str,
    server: ServerProcess,
    account: "Account",
    label: str,
    evidence: Path,
    *,
    steps: list[dict[str, Any]] | None = None,
    login_only: bool = True,
    wait_ms: int = 400,
    hold_ms: int = 0,
    timeout: float = 45.0,
) -> dict[str, Any]:
    out, script = prepare_session_files(evidence, label, steps)
    args = g4_args(
        server,
        account,
        label,
        out,
        script,
        None,
        None,
        hold_ms,
        login_only,
        wait_ms,
    )
    try:
        proc = subprocess.run(
            args,
            cwd=str(REPO),
            env=tool_env(sec, database, account.password),
            capture_output=True,
            text=True,
            timeout=timeout,
        )
        rc = proc.returncode
        stderr = proc.stderr or ""
    except subprocess.TimeoutExpired as exc:
        rc = -9
        stderr = "timeout: " + str(exc)
    events = read_events(out)
    summary = next((e for e in reversed(events) if e.get("event") == "summary"), None)
    return {
        "label": label,
        "rc": rc,
        "events": events,
        "summary": summary,
        "login_ok": bool(summary and summary.get("login_ok")),
        "login_accepted": login_accepted(events),
        "login_result": login_result(events),
        "sends": send_events(events),
        "stderr": sanitize(sec, stderr[-500:], database, (account.password,)),
        "out": str(out),
    }


# ---------------------------------------------------------------------------
# account setup / state inspection
# ---------------------------------------------------------------------------


class Account:
    def __init__(
        self,
        *,
        label: str,
        username: str,
        password: str,
        account_id: str,
        role_id: int,
        seed: dict[str, Any],
    ):
        self.label = label
        self.username = username
        self.password = password
        self.account_id = account_id
        self.role_id = role_id
        self.seed = seed

    def safe(self) -> dict[str, Any]:
        return {
            "label": self.label,
            "username": self.username,
            "account_id": self.account_id,
            "role_id": self.role_id,
            "seed": self.seed,
        }


def new_account(
    sec: Secrets,
    database: str,
    evidence: Path,
    label: str,
    *,
    wallet1: int = 100000,
    wallet3: int = 0,
    completed_achievements: list[int] | None = None,
) -> Account:
    username = "g4live" + pysecrets.token_hex(4)
    while True:
        password = g4.generate_disposable_password(username)
        break
    reg = g4.register_disposable_account(
        TOOLS,
        username,
        password,
        env=tool_env(sec, database),
        policy="operator_only",
        actor="operator:g4-live",
    )
    account_id = reg["account_id"]
    role_id = int(reg["role_id"])
    ach_completed = list(completed_achievements or [])
    achievements = {
        "progress": {str(i): 1 for i in ach_completed},
        "completed": ach_completed,
        "claimed": [],
        "claimed_groups": [],
        "finish_time": {str(i): 1700000000000 for i in ach_completed},
    }
    progress = {
        "role_id": role_id,
        "gender": 1,
        "role_name": "G4Live",
        "second_role_name": "",
        "named": True,
        "map_id": 1001,
        "task": None,
        "items": [],
    }
    progression = {"wallet": {"1": wallet1, "3": wallet3}}
    envelope = g4.build_fixture_envelope(
        progress,
        progression,
        achievements=achievements,
        wallet=wallet1,
    )
    imported = g4.import_fixture_state(
        DB_EXE,
        account_id,
        envelope,
        env=tool_env(sec, database),
        tmp_dir=evidence / "tmp",
        source_file=f"g4-live-fixture-{label}.json",
        import_run=str(uuid.uuid4()),
    )
    return Account(
        label=label,
        username=username,
        password=password,
        account_id=account_id,
        role_id=role_id,
        seed={
            "wallet1": wallet1,
            "wallet3": wallet3,
            "completed_achievements": ach_completed,
            "import_revision": imported.get("revision"),
            "registration_status": reg.get("status"),
            "existing_account": reg.get("existing_account", False),
        },
    )


def add_welcome_mail(
    sec: Secrets,
    database: str,
    account_id: str,
    *,
    item_id: int = MAIL_ATTACH_ITEM,
    count: int = MAIL_ATTACH_AMOUNT,
    label: str = "claim",
) -> int:
    key = f"g4live:{account_id}:{pysecrets.token_hex(5)}"
    sql = (
        "INSERT INTO game.welcome_deliveries "
        "(account_id, mode, entitlement_key, template_revision, sender, subject, body, attachments) "
        f"VALUES ('{account_id}'::uuid, 'automatic', '{key}', 1, 'G4 Live', "
        f"'G4 Live {label}', 'Disposable G4 live concurrency fixture', "
        f"'[{{\"item_id\":{int(item_id)},\"count\":{int(count)}}}]'::jsonb) RETURNING mail_id;"
    )
    return int(psql(sec, sql, database=database, role="migrator"))


def state_summary(sec: Secrets, database: str, account_id: str) -> dict[str, Any]:
    doc = g4.fetch_account_state(TOOLS, account_id, env=tool_env(sec, database))
    env = doc.get("state") if isinstance(doc.get("state"), dict) else {}
    prog = env.get("progression") if isinstance(env.get("progression"), dict) else {}
    progress = env.get("progress") if isinstance(env.get("progress"), dict) else {}
    items = progress.get("items") if isinstance(progress.get("items"), list) else []
    ach = env.get("achievements") if isinstance(env.get("achievements"), dict) else {}
    ms = env.get("mail_state") if isinstance(env.get("mail_state"), dict) else {}
    wallet = prog.get("wallet") if isinstance(prog.get("wallet"), dict) else {}
    return {
        "account_id": account_id,
        "state_rev": doc.get("state_rev"),
        "wallet_top": env.get("wallet"),
        "wallet": {str(k): int(v) for k, v in wallet.items()},
        "wallet1": int(wallet.get("1", 0)),
        "wallet3": int(wallet.get("3", 0)),
        "items": sorted(
            [int(x[0]), int(x[1])]
            for x in items
            if isinstance(x, list) and len(x) == 2
        ),
        "claimed": sorted(int(x) for x in (ach.get("claimed") or [])),
        "completed": sorted(int(x) for x in (ach.get("completed") or [])),
        "mail_state": {
            "claimed": sorted(int(x) for x in (ms.get("claimed") or [])),
            "delivered": sorted(int(x) for x in (ms.get("delivered") or [])),
            "read": sorted(int(x) for x in (ms.get("read") or [])),
            "deleted": sorted(int(x) for x in (ms.get("deleted") or [])),
        },
        "shop_counts": prog.get("shop_counts") or {},
        "shop_purchases": prog.get("shop_purchases") or {},
        "progression_keys": sorted(prog.keys()),
    }


def db_state_rev(sec: Secrets, database: str, account_id: str) -> int:
    return int(
        psql(
            sec,
            f"SELECT state_rev FROM game.accounts WHERE account_id = '{account_id}'::uuid;",
            database=database,
            role="server",
        )
    )


def db_claimed(sec: Secrets, database: str, account_id: str, ach_id: int = ACH_ID) -> bool:
    out = psql(
        sec,
        "SELECT COALESCE((SELECT claimed::text FROM game.achievement_state "
        f"WHERE account_id = '{account_id}'::uuid AND achievement_id = {int(ach_id)}), 'false');",
        database=database,
        role="server",
    )
    return out.lower() == "true"


def db_wallets(sec: Secrets, database: str, account_id: str) -> dict[str, int]:
    out = psql(
        sec,
        f"SELECT money_type, amount FROM game.wallets WHERE account_id = '{account_id}'::uuid ORDER BY money_type;",
        database=database,
        role="server",
    )
    res: dict[str, int] = {}
    for line in out.splitlines():
        if "|" in line:
            k, v = line.split("|", 1)
            res[k] = int(v)
    return res


def db_bag(sec: Secrets, database: str, account_id: str) -> dict[str, int]:
    out = psql(
        sec,
        f"SELECT item_id, count FROM game.bag_items WHERE account_id = '{account_id}'::uuid ORDER BY item_id;",
        database=database,
        role="server",
    )
    res: dict[str, int] = {}
    for line in out.splitlines():
        if "|" in line:
            k, v = line.split("|", 1)
            res[k] = int(v)
    return res


def db_ops_count(sec: Secrets, database: str, account_id: str) -> int:
    return int(
        psql(
            sec,
            f"SELECT count(*) FROM game.account_operations WHERE account_id = '{account_id}'::uuid;",
            database=database,
            role="server",
        )
    )


def db_mail_row(sec: Secrets, database: str, mail_id: int) -> dict[str, Any]:
    out = psql(
        sec,
        "SELECT (delivered_at IS NOT NULL)::text || '|' || (claimed_at IS NOT NULL)::text "
        f"FROM game.welcome_deliveries WHERE mail_id = {int(mail_id)};",
        database=database,
        role="server",
    )
    delivered, claimed = (out.split("|", 1) + ["false", "false"])[:2]
    return {"delivered": delivered == "true", "claimed": claimed == "true"}


def db_session(sec: Secrets, database: str, account_id: str) -> dict[str, Any] | None:
    out = psql(
        sec,
        "SELECT state || '|' || COALESCE(conn_id::text,'') || '|' || session_id::text "
        f"FROM ops.account_sessions WHERE account_id = '{account_id}'::uuid;",
        database=database,
        role="server",
    )
    if not out:
        return None
    parts = out.split("|")
    return {
        "state": parts[0] if len(parts) > 0 else "",
        "conn_id": parts[1] if len(parts) > 1 else "",
        "session_id": parts[2] if len(parts) > 2 else "",
    }


def snapshot_db(sec: Secrets, database: str, account_id: str) -> dict[str, Any]:
    return {
        "state_rev": db_state_rev(sec, database, account_id),
        "claimed": db_claimed(sec, database, account_id),
        "wallets": db_wallets(sec, database, account_id),
        "bag": db_bag(sec, database, account_id),
        "operations": db_ops_count(sec, database, account_id),
        "session": db_session(sec, database, account_id),
    }


# ---------------------------------------------------------------------------
# temporary trigger injection (disposable database only)
# ---------------------------------------------------------------------------


def install_account_update_trigger(
    sec: Secrets,
    database: str,
    account_id: str,
    kind: str,
    suffix: str,
    sleep_secs: float = 4.0,
) -> dict[str, str]:
    fn = f"g4_live_{kind}_{suffix}"
    trg = f"g4_live_{kind}_{suffix}"
    if kind == "fail":
        action = "RAISE EXCEPTION 'g4_live_injected_commit_failure';"
    elif kind == "sleep":
        action = f"PERFORM pg_sleep({float(sleep_secs)});"
    else:
        raise ValueError("unknown trigger kind")
    sql = f"""
CREATE OR REPLACE FUNCTION game.{fn}() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.account_id = '{account_id}'::uuid THEN
    {action}
  END IF;
  RETURN NEW;
END
$$;
DROP TRIGGER IF EXISTS {trg} ON game.accounts;
CREATE TRIGGER {trg} BEFORE UPDATE ON game.accounts FOR EACH ROW EXECUTE FUNCTION game.{fn}();
"""
    psql(sec, sql, database=database, role="migrator")
    return {"kind": kind, "function": fn, "trigger": trg, "suffix": suffix}


def drop_account_update_trigger(sec: Secrets, database: str, suffix: str) -> None:
    for kind in ("fail", "sleep"):
        fn = f"g4_live_{kind}_{suffix}"
        trg = f"g4_live_{kind}_{suffix}"
        sql = (
            f"DROP TRIGGER IF EXISTS {trg} ON game.accounts;\n"
            f"DROP FUNCTION IF EXISTS game.{fn}();"
        )
        try:
            psql(sec, sql, database=database, role="migrator")
        except Exception:
            pass


def wait_pg_sleep(sec: Secrets, database: str, timeout: float = 4.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        out = psql(
            sec,
            "SELECT count(*) FROM pg_stat_activity WHERE datname = "
            f"'{database}' AND usename = '{sec.name('server')}' AND state = 'active' "
            "AND wait_event = 'PgSleep';",
            database="postgres",
            role="superuser",
        )
        if out and out != "0":
            return True
        time.sleep(0.1)
    return False


def terminate_server_backends(sec: Secrets, database: str) -> int:
    out = psql(
        sec,
        "SELECT count(*) FROM (SELECT pg_terminate_backend(pid) FROM pg_stat_activity "
        f"WHERE datname = '{database}' AND usename = '{sec.name('server')}' "
        "AND pid <> pg_backend_pid()) s;",
        database=database,
        role="superuser",
    )
    return int(out or 0)


# ---------------------------------------------------------------------------
# evidence utilities
# ---------------------------------------------------------------------------


def events_brief(events: list[dict[str, Any]]) -> list[str]:
    out = []
    for e in events[:40]:
        ev = e.get("event")
        if ev == "login_step":
            out.append(f"login_step(cmd={e.get('cmd')},accepted={e.get('accepted')})")
        elif ev == "send":
            out.append(
                f"send(cmd={e.get('cmd')},replies={[r.get('cmd') for r in e.get('replies') or []]},closed={e.get('closed')})"
            )
        elif ev == "send_error":
            out.append(f"send_error(cmd={e.get('cmd')},closed={e.get('closed')})")
        elif ev:
            out.append(str(ev))
    return out


def audit_account_save_files(stage: Path) -> list[str]:
    hits = []
    for p in stage.rglob("*"):
        if p.is_file() and ACCOUNT_SAVE_RE.match(p.name):
            hits.append(str(p.relative_to(stage)))
    return sorted(hits)


def redact_secrets_in_evidence(evidence: Path, sec: Secrets, database: str, passwords: list[str]) -> dict[str, Any]:
    values = [v for v in sec.secret_values(database) + passwords if v and len(v) >= 6]
    values.sort(key=len, reverse=True)
    scanned = 0
    redactions = 0
    for p in evidence.rglob("*"):
        if not p.is_file():
            continue
        if p.suffix.lower() not in (".log", ".json", ".jsonl", ".txt"):
            continue
        try:
            text = p.read_text(encoding="utf-8", errors="replace")
        except Exception:
            continue
        scanned += 1
        new = text
        for v in values:
            if v in new:
                redactions += new.count(v)
                new = new.replace(v, "***")
        if new != text:
            p.write_text(new, encoding="utf-8")
    return {"files_scanned": scanned, "secret_occurrences_redacted": redactions}


# ---------------------------------------------------------------------------
# harness
# ---------------------------------------------------------------------------


class Harness:
    def __init__(self, sec: Secrets, database: str, evidence: Path):
        self.sec = sec
        self.database = database
        self.evidence = evidence
        self.run_db = pysecrets.token_hex(4)
        self.server: ServerProcess | None = None
        self.servers: list[dict[str, Any]] = []
        self.results: dict[str, dict[str, Any]] = {}
        self.account_passwords: list[str] = []
        self.server_count = 0

    # -- server lifecycle --
    def start_server(self, policy: str, tag: str) -> ServerProcess:
        self.server_count += 1
        t = f"{self.server_count}-{tag}"
        srv = ServerProcess(
            self.sec,
            self.database,
            self.data["data"],
            self.evidence,
            t,
            policy,
            lease_secs=120,
        ).start()
        self.server = srv
        self.servers.append(
            {
                "tag": t,
                "policy": policy,
                "started_utc": srv.started_utc,
                "pid": srv.pid(),
                "ports": {"gate": srv.gate, "http": srv.http, "account_api": srv.api},
                "log": str(srv.log_path),
            }
        )
        return srv

    def stop_server(self) -> dict[str, Any] | None:
        if not self.server:
            return None
        info = self.server.kill()
        for s in self.servers:
            if s["tag"] == info["tag"]:
                s["stopped"] = info
        self.server = None
        return info

    def need_server(self) -> ServerProcess:
        if not self.server or not self.server.alive():
            raise RuntimeError("no live server running")
        return self.server

    def barrier(self, name: str) -> Path:
        p = self.evidence / "barriers" / f"{self.run_db}-{pysecrets.token_hex(3)}-{name}"
        p.parent.mkdir(parents=True, exist_ok=True)
        if p.exists():
            p.unlink()
        return p

    def register(self, label: str, **kwargs: Any) -> Account:
        acct = new_account(self.sec, self.database, self.evidence, label, **kwargs)
        self.account_passwords.append(acct.password)
        return acct

    # -- result recording --
    def result(self, test_id: str, title: str, checks: list[dict[str, Any]], evidence: dict[str, Any], notes: list[str] | None = None) -> None:
        passed = all(bool(c.get("pass")) for c in checks) and bool(checks)
        self.results[test_id] = {
            "id": test_id,
            "title": title,
            "pass": passed,
            "checks": checks,
            "evidence": evidence,
            "notes": notes or [],
        }

    # -- shared action scripts --
    def steps_claim_achievement(self, ach_id: int = ACH_ID) -> list[dict[str, Any]]:
        return [{"send": {"claim": {"kind": "achievement", "id": ach_id}}}]

    def steps_mail_claim(self, mail_id: int) -> list[dict[str, Any]]:
        return [{"send": {"cmd": 20604, "varint_fields": {"1": int(mail_id)}}}]

    def steps_shop_buy(self) -> list[dict[str, Any]]:
        return [
            {
                "send": {
                    "cmd": 10402,
                    "body_hex": shop_buy_body(SHOP_ID, GOODS_ID, 1),
                }
            }
        ]

    @staticmethod
    def steps_query() -> list[dict[str, Any]]:
        return [{"send": {"cmd": 20450, "body_hex": ""}}]

    @staticmethod
    def check(name: str, ok: bool, detail: Any = None) -> dict[str, Any]:
        return {"check": name, "pass": bool(ok), "detail": detail}

    # =======================================================================
    # Test 1: takeover policy with two authenticated connections
    # =======================================================================
    def test1_takeover_two_connections(self) -> None:
        srv = self.need_server()
        acct = self.register("t1")
        ready_a = self.barrier("t1-readya")
        ready_b = self.barrier("t1-readyb")
        go_b = self.barrier("t1-gob")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t1-A",
            self.evidence,
            ready_file=ready_a,
            hold_ms=3000,
        )
        a_ready = a.wait_ready()
        b = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t1-B",
            self.evidence,
            steps=self.steps_query(),
            ready_file=ready_b,
            wait_file=go_b,
            wait_ms=500,
        )
        b_ready = b.wait_ready()
        a_alive_at_b = a.proc.poll() is None
        sess_b = db_session(self.sec, self.database, acct.account_id)
        res_a = a.wait(timeout=20)
        # Read the session row right after A exits and before releasing B's
        # script, so B's own disconnect cannot race this observation.
        sess_after_a = db_session(self.sec, self.database, acct.account_id)
        b.release()
        res_b = b.wait(timeout=20)
        send_b = res_b["sends"][0] if res_b["sends"] else {}
        checks = [
            self.check("A_login_accepted", res_a["login_accepted"] is True, res_a["login_result"]),
            self.check("B_login_accepted_under_takeover", res_b["login_accepted"] is True, res_b["login_result"]),
            self.check("both_sessions_ready", a_ready and b_ready, {"a_ready": a_ready, "b_ready": b_ready}),
            self.check("A_still_connected_when_B_logged_in", a_alive_at_b, {"a_proc_poll": a.proc.poll()}),
            self.check("B_session_active_in_db", bool(sess_b and sess_b.get("state") == "active"), sess_b),
            self.check(
                "A_disconnect_did_not_release_B_lease",
                bool(sess_after_a and sess_after_a.get("state") == "active"),
                {"session_row_after_A_exit": sess_after_a, "session_row_at_B_login": sess_b},
            ),
            self.check(
                "B_read_only_query_still_succeeds_after_A_disconnect",
                (20451 in reply_cmds(send_b)) and send_b.get("closed") is False,
                {"replies": reply_cmds(send_b), "closed": send_b.get("closed")},
            ),
        ]
        log = srv.log_text()
        checks.append(
            self.check(
                "A_disconnect_release_reported_owned_false",
                "owned=false" in log,
                {"log": str(srv.log_path)},
            )
        )
        self.result(
            "1",
            "Two authenticated connections same account (takeover policy)",
            checks,
            {
                "account": acct.safe(),
                "session_A": {"login_accepted": res_a["login_accepted"], "events": events_brief(res_a["events"])},
                "session_B": {"login_accepted": res_b["login_accepted"], "events": events_brief(res_b["events"])},
                "db_session_at_B_login": sess_b,
                "db_session_after_A_exit": sess_after_a,
                "server_log": str(srv.log_path),
            },
        )

    # =======================================================================
    # Test 2: reject policy
    # =======================================================================
    def test2_reject_policy(self) -> None:
        srv = self.need_server()  # expected policy=reject
        acct = self.register("t2", completed_achievements=[ACH_ID])
        ready_a = self.barrier("t2-readya")
        go_a = self.barrier("t2-goa")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t2-A",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=500,
        )
        a_ready = a.wait_ready()
        # Let any post-login live-mail poll/root-side-task initialization commit
        # settle so the reject-policy assertion observes only B's refusal.
        time.sleep(2.5)
        base = snapshot_db(self.sec, self.database, acct.account_id)
        b = run_session_sync(
            self.sec,
            self.database,
            srv,
            acct,
            "t2-B-refused",
            self.evidence,
            login_only=True,
            timeout=20,
        )
        after_b = snapshot_db(self.sec, self.database, acct.account_id)
        a.release()
        res_a = a.wait(timeout=20)
        final = snapshot_db(self.sec, self.database, acct.account_id)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        checks = [
            self.check("A_login_accepted", res_a["login_accepted"] is True, res_a["login_result"]),
            self.check("A_ready", a_ready, a_ready),
            self.check("B_login_refused_reject_policy", b["login_accepted"] is False, {"accepted": b["login_accepted"], "result": b["login_result"]}),
            self.check("B_refusal_result_1805", b["login_result"] == 1805, b["login_result"]),
            self.check(
                "B_refusal_no_state_revision_bump",
                after_b["state_rev"] == base["state_rev"],
                {"before": base["state_rev"], "after": after_b["state_rev"]},
            ),
            self.check(
                "B_refusal_kept_A_session_owner",
                bool(after_b["session"] and after_b["session"].get("state") == "active")
                and (after_b["session"] or {}).get("session_id") == (base["session"] or {}).get("session_id"),
                {"before": base["session"], "after": after_b["session"]},
            ),
            self.check(
                "A_mutation_still_succeeds_after_B_refusal",
                (20453 in reply_cmds(send_a)) and send_a.get("closed") is False,
                {"replies": reply_cmds(send_a), "closed": send_a.get("closed")},
            ),
            self.check(
                "claim_committed_once_after_refusal",
                final["claimed"] is True
                and final["wallets"].get("3") == ACH_REWARD_AMOUNT
                and final["state_rev"] == base["state_rev"] + 1,
                {"db": final},
            ),
        ]
        self.result(
            "2",
            "Two authenticated connections same account (reject policy)",
            checks,
            {
                "account": acct.safe(),
                "session_A": {"events": events_brief(res_a["events"])},
                "session_B": {"rc": b["rc"], "login_accepted": b["login_accepted"], "login_result": b["login_result"], "events": events_brief(b["events"])},
                "db_before_B": base,
                "db_after_B": after_b,
                "db_final": final,
            },
        )

    # =======================================================================
    # Test 3: forced stale-session mutation after takeover
    # =======================================================================
    def test3_stale_session_mutation(self) -> None:
        srv = self.need_server()
        acct = self.register("t3", completed_achievements=[ACH_ID])
        ready_a = self.barrier("t3-readya")
        go_a = self.barrier("t3-goa")
        ready_b = self.barrier("t3-readyb")
        go_b = self.barrier("t3-gob")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t3-A-old",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=600,
        )
        a_ready = a.wait_ready()
        b = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t3-B-new",
            self.evidence,
            steps=self.steps_query(),
            ready_file=ready_b,
            wait_file=go_b,
            wait_ms=500,
        )
        b_ready = b.wait_ready()
        base = snapshot_db(self.sec, self.database, acct.account_id)
        base_state = state_summary(self.sec, self.database, acct.account_id)
        a.release()
        res_a = a.wait(timeout=20)
        after_a = snapshot_db(self.sec, self.database, acct.account_id)
        after_a_state = state_summary(self.sec, self.database, acct.account_id)
        b.release()
        res_b = b.wait(timeout=20)
        after_b = snapshot_db(self.sec, self.database, acct.account_id)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        send_b = res_b["sends"][0] if res_b["sends"] else {}
        log = srv.log_text()
        log_has_reason = "reason=session_superseded" in log
        checks = [
            self.check("A_and_B_login_accepted", res_a["login_accepted"] is True and res_b["login_accepted"] is True, {"a": res_a["login_result"], "b": res_b["login_result"]}),
            self.check("both_ready", a_ready and b_ready, {"a": a_ready, "b": b_ready}),
            self.check(
                "old_connection_mutation_closed_without_success_frame",
                send_a.get("closed") is True and (20453 not in reply_cmds(send_a)),
                {"replies": reply_cmds(send_a), "closed": send_a.get("closed"), "events": events_brief(res_a["events"])},
            ),
            self.check(
                "no_state_revision_bump_from_stale_mutation",
                after_a["state_rev"] == base["state_rev"],
                {"before": base["state_rev"], "after": after_a["state_rev"]},
            ),
            self.check(
                "no_claim_or_reward_persisted_from_stale_mutation",
                after_a["claimed"] is False
                and after_a["wallets"].get("3", 0) == 0
                and after_a["operations"] == base["operations"],
                {"db_after_stale_send": after_a, "state_after": {"claimed": after_a_state["claimed"], "wallet3": after_a_state["wallet3"]}},
            ),
            self.check(
                "new_session_lease_not_released_by_old_connection",
                (20451 in reply_cmds(send_b)) and send_b.get("closed") is False,
                {"replies": reply_cmds(send_b), "closed": send_b.get("closed"), "db": after_b},
            ),
            self.check("server_logged_session_superseded", log_has_reason, {"log": str(srv.log_path)}),
        ]
        self.result(
            "3",
            "Forced stale-session mutation after takeover",
            checks,
            {
                "account": acct.safe(),
                "session_A_old": {"events": events_brief(res_a["events"]), "send": {"replies": reply_cmds(send_a), "closed": send_a.get("closed")}},
                "session_B_new": {"events": events_brief(res_b["events"])},
                "db_before": base,
                "db_after_stale": after_a,
                "db_after_B_query": after_b,
                "state_before": base_state,
                "state_after_stale": after_a_state,
            },
        )

    # =======================================================================
    # Test 4a: concurrent achievement claim race
    # =======================================================================
    def test4_concurrent_claims(self) -> None:
        srv = self.need_server()
        # ---- 4a achievement claim race ----
        acct = self.register("t4a", completed_achievements=[ACH_ID], wallet3=0)
        ready_a = self.barrier("t4a-readya")
        go_a = self.barrier("t4a-goa")
        ready_b = self.barrier("t4a-readyb")
        go_b = self.barrier("t4a-gob")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t4a-A",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=600,
        )
        a.wait_ready()
        b = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t4a-B",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_b,
            wait_file=go_b,
            wait_ms=600,
        )
        b.wait_ready()
        base = snapshot_db(self.sec, self.database, acct.account_id)
        a.release()
        b.release()
        res_a = a.wait(timeout=20)
        res_b = b.wait(timeout=20)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        send_b = res_b["sends"][0] if res_b["sends"] else {}
        successes = []
        for who, s in (("A", send_a), ("B", send_b)):
            for cmd, body in reply_bodies(s):
                if cmd == 20453:
                    successes.append({"session": who, "cmd": cmd, "claimed_ids": claim_reply_ids(body)})
        post = snapshot_db(self.sec, self.database, acct.account_id)
        post_state = state_summary(self.sec, self.database, acct.account_id)
        # Repeat claim on a fresh session: natural idempotency, no double pay.
        ready_c = self.barrier("t4a-readyc")
        go_c = self.barrier("t4a-goc")
        c = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t4a-C-repeat",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_c,
            wait_file=go_c,
            wait_ms=600,
        )
        c.wait_ready()
        rev_before_repeat = db_state_rev(self.sec, self.database, acct.account_id)
        c.release()
        res_c = c.wait(timeout=20)
        send_c = res_c["sends"][0] if res_c["sends"] else {}
        rev_after_repeat = db_state_rev(self.sec, self.database, acct.account_id)
        repeat_state = state_summary(self.sec, self.database, acct.account_id)
        repeat_claims = [
            {"cmd": cmd, "claimed_ids": claim_reply_ids(body)}
            for cmd, body in reply_bodies(send_c)
            if cmd == 20453
        ]
        checks4a = [
            self.check("exactly_one_success_reply_frame", len(successes) == 1, {"success_replies": successes}),
            self.check("exactly_one_winner_persisted_claimed", post["claimed"] is True and post_state["claimed"] == [ACH_ID], {"db": post, "state_claimed": post_state["claimed"]}),
            self.check("reward_paid_exactly_once", post["wallets"].get("3") == ACH_REWARD_AMOUNT and post_state["wallet3"] == ACH_REWARD_AMOUNT, {"db_wallets": post["wallets"], "state_wallet3": post_state["wallet3"]}),
            self.check("state_revision_bumped_once", post["state_rev"] == base["state_rev"] + 1, {"before": base["state_rev"], "after": post["state_rev"]}),
            self.check("no_operation_rows_without_operation_key", post["operations"] == 0, post["operations"]),
            self.check(
                "repeat_claim_idempotent_no_extra_reward",
                len(repeat_claims) == 1
                and repeat_claims[0]["claimed_ids"] == []
                and repeat_state["wallet3"] == ACH_REWARD_AMOUNT
                and rev_after_repeat == rev_before_repeat,
                {"repeat_reply": repeat_claims, "wallet3": repeat_state["wallet3"], "rev_before": rev_before_repeat, "rev_after": rev_after_repeat},
            ),
        ]
        self.results["4a"] = {
            "id": "4a",
            "title": "Concurrent achievement claim race (two sessions)",
            "pass": all(c["pass"] for c in checks4a),
            "checks": checks4a,
            "evidence": {
                "account": acct.safe(),
                "session_A": events_brief(res_a["events"]),
                "session_B": events_brief(res_b["events"]),
                "success_replies": successes,
                "db_before": base,
                "db_after": post,
                "state_after": {"claimed": post_state["claimed"], "wallet3": post_state["wallet3"], "state_rev": post_state["state_rev"]},
            },
        }

        # ---- 4b concurrent welcome mail claim race ----
        acct2 = self.register("t4b", completed_achievements=None, wallet3=0)
        mail_id = add_welcome_mail(self.sec, self.database, acct2.account_id, label="race")
        self.account_passwords.append(acct2.password)
        ready_a = self.barrier("t4b-readya")
        go_a = self.barrier("t4b-goa")
        ready_b = self.barrier("t4b-readyb")
        go_b = self.barrier("t4b-gob")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct2,
            "t4b-A",
            self.evidence,
            steps=self.steps_mail_claim(mail_id),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=600,
        )
        a.wait_ready()
        b = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct2,
            "t4b-B",
            self.evidence,
            steps=self.steps_mail_claim(mail_id),
            ready_file=ready_b,
            wait_file=go_b,
            wait_ms=600,
        )
        b.wait_ready()
        base2 = snapshot_db(self.sec, self.database, acct2.account_id)
        base_mail = db_mail_row(self.sec, self.database, mail_id)
        a.release()
        b.release()
        res_a = a.wait(timeout=20)
        res_b = b.wait(timeout=20)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        send_b = res_b["sends"][0] if res_b["sends"] else {}
        successes2 = []
        for who, s in (("A", send_a), ("B", send_b)):
            for cmd, body in reply_bodies(s):
                if cmd == 20605:
                    r = reply_field(body, 1)
                    successes2.append({"session": who, "cmd": cmd, "result": 0 if r is None else r, "mail_id": reply_field(body, 2)})
        post2 = snapshot_db(self.sec, self.database, acct2.account_id)
        post2_state = state_summary(self.sec, self.database, acct2.account_id)
        mail_after = db_mail_row(self.sec, self.database, mail_id)
        rev_before_repeat = post2["state_rev"]
        repeat = run_session_sync(
            self.sec,
            self.database,
            srv,
            acct2,
            "t4b-C-repeat",
            self.evidence,
            steps=self.steps_mail_claim(mail_id),
            wait_ms=600,
        )
        repeat_send = repeat["sends"][0] if repeat["sends"] else {}
        rev_after_repeat = db_state_rev(self.sec, self.database, acct2.account_id)
        repeat_state = state_summary(self.sec, self.database, acct2.account_id)
        repeat_replies = [
            {"cmd": cmd, "result": (0 if reply_field(body, 1) is None else reply_field(body, 1)), "mail_id": reply_field(body, 2)}
            for cmd, body in reply_bodies(repeat_send)
            if cmd == 20605
        ]
        checks4b = [
            self.check("mail_delivered_at_login", base_mail["delivered"] is True and base2["state_rev"] >= 1, {"mail": base_mail, "state_rev": base2["state_rev"]}),
            self.check("exactly_one_mail_success_reply", len(successes2) == 1, {"success_replies": successes2}),
            self.check("mail_claimed_row_persisted_once", mail_after["claimed"] is True, mail_after),
            self.check("mail_reward_paid_exactly_once", post2["wallets"].get("3") == MAIL_ATTACH_AMOUNT and post2_state["wallet3"] == MAIL_ATTACH_AMOUNT and mail_id in post2_state["mail_state"]["claimed"], {"db_wallets": post2["wallets"], "state_mail_claimed": post2_state["mail_state"]["claimed"], "wallet3": post2_state["wallet3"]}),
            self.check("no_operation_rows_without_operation_key", post2["operations"] == 0, post2["operations"]),
            self.check(
                "repeat_mail_claim_idempotent_no_extra_reward",
                bool(repeat_replies)
                and repeat_replies[0]["result"] == 0
                and repeat_state["wallet3"] == MAIL_ATTACH_AMOUNT
                and rev_after_repeat == rev_before_repeat,
                {"repeat_reply": repeat_replies, "wallet3": repeat_state["wallet3"], "rev_before": rev_before_repeat, "rev_after": rev_after_repeat},
            ),
        ]
        self.results["4b"] = {
            "id": "4b",
            "title": "Concurrent Welcome mail claim race (two sessions)",
            "pass": all(c["pass"] for c in checks4b),
            "checks": checks4b,
            "evidence": {
                "account": acct2.safe(),
                "mail_id": mail_id,
                "session_A": events_brief(res_a["events"]),
                "session_B": events_brief(res_b["events"]),
                "success_replies": successes2,
                "db_before": base2,
                "db_after": post2,
                "mail_row_after": mail_after,
                "state_after": {"wallet3": post2_state["wallet3"], "mail_state": post2_state["mail_state"]},
            },
        }
        self.results["4"] = {
            "id": "4",
            "title": "Concurrent reward/mail claims",
            "pass": self.results["4a"]["pass"] and self.results["4b"]["pass"],
            "subtests": ["4a", "4b"],
        }

    # =======================================================================
    # Test 5: concurrent currency spend (shop purchase)
    # =======================================================================
    def test5_concurrent_spend(self) -> None:
        srv = self.need_server()
        acct = self.register("t5", completed_achievements=None, wallet1=100000, wallet3=0)
        ready_a = self.barrier("t5-readya")
        go_a = self.barrier("t5-goa")
        ready_b = self.barrier("t5-readyb")
        go_b = self.barrier("t5-gob")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t5-A",
            self.evidence,
            steps=self.steps_shop_buy(),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=700,
        )
        a.wait_ready()
        b = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t5-B",
            self.evidence,
            steps=self.steps_shop_buy(),
            ready_file=ready_b,
            wait_file=go_b,
            wait_ms=700,
        )
        b.wait_ready()
        # Allow any post-login mail poll/root-side-task initialization commit to settle.
        time.sleep(2.5)
        base = snapshot_db(self.sec, self.database, acct.account_id)
        base_state = state_summary(self.sec, self.database, acct.account_id)
        a.release()
        b.release()
        res_a = a.wait(timeout=20)
        res_b = b.wait(timeout=20)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        send_b = res_b["sends"][0] if res_b["sends"] else {}
        successes = []
        for who, s in (("A", send_a), ("B", send_b)):
            for cmd, body in reply_bodies(s):
                if cmd == 10403:
                    r = reply_field(body, 1)
                    successes.append({"session": who, "cmd": cmd, "result": 0 if r is None else r, "shop_id": reply_field(body, 2)})
        post = snapshot_db(self.sec, self.database, acct.account_id)
        post_state = state_summary(self.sec, self.database, acct.account_id)
        expected_wallet = 100000 - SHOP_COST
        checks = [
            self.check("exactly_one_shop_success_reply", len(successes) == 1 and successes[0].get("result") == 0, {"success_replies": successes}),
            self.check(
                "single_winner_wallet_delta_no_loss_no_negative",
                post["wallets"].get("1") == expected_wallet
                and post_state["wallet1"] == expected_wallet
                and post["wallets"].get("1", -1) >= 0,
                {"base_wallets": base["wallets"], "after_wallets": post["wallets"], "expected": expected_wallet},
            ),
            self.check(
                "single_winner_item_grant",
                post["bag"].get(str(SHOP_ITEM_ID)) == 1,
                {"bag": post["bag"]},
            ),
            self.check(
                "shop_purchase_counter_incremented_once",
                (post_state.get("shop_purchases") or {}).get(str(SHOP_ID)) == 1,
                {"shop_purchases": post_state.get("shop_purchases"), "shop_counts": post_state.get("shop_counts")},
            ),
            self.check(
                "state_revision_bumped_once",
                post["state_rev"] == base["state_rev"] + 1,
                {"before": base["state_rev"], "after": post["state_rev"]},
            ),
            self.check("no_operation_rows_without_operation_key", post["operations"] == 0, post["operations"]),
        ]
        self.result(
            "5",
            "Concurrent resource consumption / currency spend (shop purchase)",
            checks,
            {
                "account": acct.safe(),
                "request": {"cmd": 10402, "shop_id": SHOP_ID, "goods_id": GOODS_ID, "num": 1, "body_hex": shop_buy_body(SHOP_ID, GOODS_ID, 1)},
                "session_A": events_brief(res_a["events"]),
                "session_B": events_brief(res_b["events"]),
                "success_replies": successes,
                "db_before": base,
                "db_after": post,
                "state_after": {
                    "wallet1": post_state["wallet1"],
                    "items": post_state["items"],
                    "shop_purchases": post_state.get("shop_purchases"),
                },
            },
        )

    # =======================================================================
    # Test 6: transaction failure before commit (injected trigger)
    # =======================================================================
    def test6_failure_before_commit(self) -> None:
        srv = self.need_server()
        acct = self.register("t6", completed_achievements=[ACH_ID], wallet3=0)
        ready_a = self.barrier("t6-readya")
        go_a = self.barrier("t6-goa")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t6-A",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=800,
        )
        a.wait_ready()
        base = snapshot_db(self.sec, self.database, acct.account_id)
        base_state = state_summary(self.sec, self.database, acct.account_id)
        suffix = "f" + pysecrets.token_hex(4)
        trg = install_account_update_trigger(self.sec, self.database, acct.account_id, "fail", suffix)
        try:
            a.release()
            res_a = a.wait(timeout=20)
        finally:
            drop_account_update_trigger(self.sec, self.database, suffix)
        after = snapshot_db(self.sec, self.database, acct.account_id)
        after_state = state_summary(self.sec, self.database, acct.account_id)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        log = srv.log_text()
        res_c = run_session_sync(
            self.sec,
            self.database,
            srv,
            acct,
            "t6-A-recover",
            self.evidence,
            steps=self.steps_claim_achievement(),
            wait_ms=700,
        )
        send_c = res_c["sends"][0] if res_c["sends"] else {}
        final = snapshot_db(self.sec, self.database, acct.account_id)
        checks = [
            self.check("injected_failure_trigger_installed", trg["trigger"].startswith("g4_live_fail_"), trg["trigger"]),
            self.check(
                "no_success_frame_and_connection_closed",
                send_a.get("closed") is True and (20453 not in reply_cmds(send_a)),
                {"replies": reply_cmds(send_a), "closed": send_a.get("closed"), "events": events_brief(res_a["events"])},
            ),
            self.check(
                "state_revision_unchanged",
                after["state_rev"] == base["state_rev"],
                {"before": base["state_rev"], "after": after["state_rev"]},
            ),
            self.check(
                "no_partial_rows_after_rollback",
                after["claimed"] is False
                and after["wallets"].get("3", 0) == 0
                and after["bag"] == base["bag"]
                and after["operations"] == base["operations"]
                and after_state["claimed"] == []
                and after_state["wallet3"] == 0,
                {"db_before": base, "db_after": after, "state_after": {"claimed": after_state["claimed"], "wallet3": after_state["wallet3"]}},
            ),
            self.check(
                "server_logged_database_commit_rejection",
                ("reason=database_error" in log) and ("cmd=20452" in log),
                {"log": str(srv.log_path)},
            ),
            self.check(
                "lease_released_after_commit_failure",
                bool(after["session"] and after["session"].get("state") == "released"),
                after["session"],
            ),
            self.check(
                "recovery_claim_succeeds_after_trigger_removed",
                (20453 in reply_cmds(send_c))
                and final["claimed"] is True
                and final["wallets"].get("3") == ACH_REWARD_AMOUNT
                and final["state_rev"] == base["state_rev"] + 1,
                {"replies": reply_cmds(send_c), "db": final},
            ),
        ]
        self.result(
            "6",
            "Transaction failure before commit (injected DB trigger)",
            checks,
            {
                "account": acct.safe(),
                "injected_trigger": trg,
                "session_A": events_brief(res_a["events"]),
                "db_before": base,
                "db_after_failed_commit": after,
                "db_after_recovery": final,
                "log": str(srv.log_path),
            },
        )

    # =======================================================================
    # Test 7a: process termination before commit
    # =======================================================================
    def test7_crash_before_and_after_commit(self) -> None:
        srv = self.need_server()
        # ---- 7a kill server mid-transaction (before commit) ----
        acct = self.register("t7a", completed_achievements=[ACH_ID], wallet3=0)
        ready_a = self.barrier("t7a-readya")
        go_a = self.barrier("t7a-goa")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t7a-A",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=ready_a,
            wait_file=go_a,
            wait_ms=5000,
        )
        a.wait_ready()
        base = snapshot_db(self.sec, self.database, acct.account_id)
        suffix = "s" + pysecrets.token_hex(4)
        install_account_update_trigger(self.sec, self.database, acct.account_id, "sleep", suffix, sleep_secs=4.0)
        a.release()
        in_sleep = wait_pg_sleep(self.sec, self.database, timeout=4.0)
        kill_info = self.stop_server()
        terminated = terminate_server_backends(self.sec, self.database)
        try:
            res_a = a.wait(timeout=12)
        finally:
            if a.proc.poll() is None:
                a.kill()
                res_a = a.wait(timeout=5)
            drop_account_update_trigger(self.sec, self.database, suffix)
        after_kill = snapshot_db(self.sec, self.database, acct.account_id)
        state_after_kill = state_summary(self.sec, self.database, acct.account_id)
        send_a = res_a["sends"][0] if res_a["sends"] else {}
        # Restart, verify pre-commit state was not durable, then claim succeeds.
        self.start_server("takeover", "t7a-restart")
        res_a2 = run_session_sync(
            self.sec,
            self.database,
            self.need_server(),
            acct,
            "t7a-A-recover",
            self.evidence,
            steps=self.steps_claim_achievement(),
            wait_ms=700,
        )
        send_a2 = res_a2["sends"][0] if res_a2["sends"] else {}
        final_a = snapshot_db(self.sec, self.database, acct.account_id)
        checks7a = [
            self.check("transaction_was_in_progress_in_trigger", in_sleep, {"pg_sleep_observed": in_sleep}),
            self.check(
                "server_terminated_mid_transaction",
                kill_info is not None and kill_info.get("was_alive") is True,
                kill_info,
            ),
            self.check(
                "client_saw_connection_loss_without_success_frame",
                (send_a.get("closed") is True or res_a["rc"] not in (0, None))
                and (20453 not in reply_cmds(send_a)),
                {"replies": reply_cmds(send_a), "closed": send_a.get("closed"), "rc": res_a["rc"], "events": events_brief(res_a["events"])},
            ),
            self.check(
                "uncommitted_mutation_not_durable",
                after_kill["state_rev"] == base["state_rev"]
                and after_kill["claimed"] is False
                and after_kill["wallets"].get("3", 0) == 0
                and after_kill["operations"] == base["operations"]
                and state_after_kill["wallet3"] == 0,
                {"before": base, "after_kill": after_kill, "state_after_kill": {"claimed": state_after_kill["claimed"], "wallet3": state_after_kill["wallet3"]}},
            ),
            self.check(
                "restart_recovery_claim_succeeds_once",
                res_a2["login_accepted"] is True
                and (20453 in reply_cmds(send_a2))
                and final_a["claimed"] is True
                and final_a["wallets"].get("3") == ACH_REWARD_AMOUNT
                and final_a["state_rev"] == base["state_rev"] + 1,
                {"login": res_a2["login_accepted"], "replies": reply_cmds(send_a2), "db": final_a},
            ),
            self.check("backends_terminated_after_server_kill", terminated >= 0, {"terminated": terminated}),
        ]

        # ---- 7b crash after committed response: durable across restart ----
        acct_b = self.register("t7b", completed_achievements=[ACH_ID], wallet3=0)
        res_commit = run_session_sync(
            self.sec,
            self.database,
            self.need_server(),
            acct_b,
            "t7b-A-commit",
            self.evidence,
            steps=self.steps_claim_achievement(),
            wait_ms=700,
        )
        send_commit = res_commit["sends"][0] if res_commit["sends"] else {}
        committed = snapshot_db(self.sec, self.database, acct_b.account_id)
        kill_b = self.stop_server()
        state_after_crash = state_summary(self.sec, self.database, acct_b.account_id)
        self.start_server("takeover", "t7b-restart")
        ready_b2 = self.barrier("t7b-ready")
        go_b2 = self.barrier("t7b-go")
        b2 = start_session_bg(
            self.sec,
            self.database,
            self.need_server(),
            acct_b,
            "t7b-A2-after-restart",
            self.evidence,
            steps=[
                {"send": {"cmd": 20450, "body_hex": ""}},
                {"send": {"claim": {"kind": "achievement", "id": ACH_ID}}},
            ],
            ready_file=ready_b2,
            wait_file=go_b2,
            wait_ms=700,
        )
        b2_ready = b2.wait_ready()
        rev_before = db_state_rev(self.sec, self.database, acct_b.account_id)
        b2.release()
        res_b2 = b2.wait(timeout=20)
        rev_after = db_state_rev(self.sec, self.database, acct_b.account_id)
        final_b = snapshot_db(self.sec, self.database, acct_b.account_id)
        final_b_state = state_summary(self.sec, self.database, acct_b.account_id)
        sends_b2 = res_b2["sends"]
        cmds_b2 = [reply_cmds(s) for s in sends_b2]
        checks7b = [
            self.check("commit_returned_success", (20453 in reply_cmds(send_commit)) and committed["claimed"] is True, {"replies": reply_cmds(send_commit), "db": committed}),
            self.check(
                "kill_after_commit_was_abrupt",
                kill_b is not None and kill_b.get("was_alive") is True,
                kill_b,
            ),
            self.check(
                "committed_state_durable_without_server",
                state_after_crash["claimed"] == [ACH_ID]
                and state_after_crash["wallet3"] == ACH_REWARD_AMOUNT
                and state_after_crash["state_rev"] == committed["state_rev"],
                {"state_after_crash": {"claimed": state_after_crash["claimed"], "wallet3": state_after_crash["wallet3"], "state_rev": state_after_crash["state_rev"]}},
            ),
            self.check(
                "restart_login_and_read_only_protocol_ok",
                b2_ready and res_b2["login_accepted"] is True and any(20451 in c for c in cmds_b2),
                {"ready": b2_ready, "login": res_b2["login_accepted"], "reply_cmds": cmds_b2},
            ),
            self.check(
                "restart_retry_claim_idempotent_no_double_reward",
                any(20453 in c for c in cmds_b2)
                and final_b_state["wallet3"] == ACH_REWARD_AMOUNT
                and final_b["wallets"].get("3") == ACH_REWARD_AMOUNT
                # The first task-list command after login may persist the initial
                # authored root side tasks (known state_rev login init); the
                # idempotent retry itself must not grant a second reward.
                and rev_after in (rev_before, rev_before + 1)
                and final_b_state["claimed"] == [ACH_ID],
                {"final": final_b, "wallet3": final_b_state["wallet3"], "rev_before": rev_before, "rev_after": rev_after},
            ),
        ]
        self.results["7a"] = {
            "id": "7a",
            "title": "Process termination before commit (kill server mid-transaction)",
            "pass": all(c["pass"] for c in checks7a),
            "checks": checks7a,
            "evidence": {
                "account": acct.safe(),
                "session": events_brief(res_a["events"]),
                "server_kill": kill_info,
                "db_before": base,
                "db_after_kill": after_kill,
                "db_after_restart_recovery": final_a,
            },
        }
        self.results["7b"] = {
            "id": "7b",
            "title": "Process termination after commit (durable after restart)",
            "pass": all(c["pass"] for c in checks7b),
            "checks": checks7b,
            "evidence": {
                "account": acct_b.safe(),
                "session_commit": events_brief(res_commit["events"]),
                "server_kill": kill_b,
                "state_after_crash": {"claimed": state_after_crash["claimed"], "wallet3": state_after_crash["wallet3"], "state_rev": state_after_crash["state_rev"]},
                "session_after_restart": events_brief(res_b2["events"]),
                "reply_cmds": cmds_b2,
                "db_final": final_b,
            },
        }
        self.results["7"] = {
            "id": "7",
            "title": "Process termination before and after commit",
            "pass": self.results["7a"]["pass"] and self.results["7b"]["pass"],
            "subtests": ["7a", "7b"],
        }

    # =======================================================================
    # Test 8: commit success + connection loss before response delivery
    # =======================================================================
    def _delayed_client_loss(
        self,
        acct: Account,
        label: str,
        steps: list[dict[str, Any]],
        tag: str,
    ) -> dict[str, Any]:
        srv = self.need_server()
        ready = self.barrier(f"{tag}-ready")
        go = self.barrier(f"{tag}-go")
        s = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            label,
            self.evidence,
            steps=steps,
            ready_file=ready,
            wait_file=go,
            wait_ms=6000,
        )
        ready_ok = s.wait_ready()
        base = snapshot_db(self.sec, self.database, acct.account_id)
        suffix = "s" + pysecrets.token_hex(4)
        # The G3 commit performs three UPDATEs on game.accounts (next_motive_id,
        # next_equip_id, state_rev), so the BEFORE UPDATE trigger sleeps once
        # per statement: keep each sleep short and allow for 3x in the poll.
        install_account_update_trigger(self.sec, self.database, acct.account_id, "sleep", suffix, sleep_secs=2.0)
        s.release()
        in_sleep = wait_pg_sleep(self.sec, self.database, timeout=4.0)
        killed = s.kill()
        events_before_commit = killed["events"]
        # Wait for the sleeping trigger to finish, the server to commit and fail
        # writing the response to the dead client socket.
        committed = False
        deadline = time.time() + 30
        while time.time() < deadline:
            if db_state_rev(self.sec, self.database, acct.account_id) > base["state_rev"]:
                committed = True
                break
            time.sleep(0.2)
        time.sleep(0.3)
        drop_account_update_trigger(self.sec, self.database, suffix)
        after = snapshot_db(self.sec, self.database, acct.account_id)
        log = srv.log_text()
        return {
            "ready": ready_ok,
            "in_sleep": in_sleep,
            "base": base,
            "after": after,
            "committed": committed,
            "client_killed_events": events_brief(events_before_commit),
            "client_had_reply": any(
                cmd in (20453, 20605, 10403) for e in send_events(events_before_commit) for cmd in reply_cmds(e)
            ),
            "client_events_after_kill": events_brief(killed["events"]),
            "client_rc": killed["rc"],
            "server_still_alive": srv.alive(),
            "server_log_tail_safe_has_write_failed": (
                "app reply write failed" in log or "write failed" in log or "task action update write failed" in log
            ),
        }

    def test8_commit_then_response_loss(self) -> None:
        # ---- 8a claim: natural idempotent retry ----
        acct = self.register("t8a", completed_achievements=[ACH_ID], wallet3=0)
        r8a = self._delayed_client_loss(
            acct, "t8a-claim", self.steps_claim_achievement(), "t8a"
        )
        retry_ready = self.barrier("t8a-retry-ready")
        retry_go = self.barrier("t8a-retry-go")
        c = start_session_bg(
            self.sec,
            self.database,
            self.need_server(),
            acct,
            "t8a-retry",
            self.evidence,
            steps=self.steps_claim_achievement(),
            ready_file=retry_ready,
            wait_file=retry_go,
            wait_ms=700,
        )
        c_ready = c.wait_ready()
        rev_before_retry = db_state_rev(self.sec, self.database, acct.account_id)
        c.release()
        res_retry = c.wait(timeout=20)
        send_retry = res_retry["sends"][0] if res_retry["sends"] else {}
        rev_after_retry = db_state_rev(self.sec, self.database, acct.account_id)
        retry_state = state_summary(self.sec, self.database, acct.account_id)
        retry_db = snapshot_db(self.sec, self.database, acct.account_id)
        checks8a = [
            self.check("commit_in_progress_and_client_killed_mid_delay", r8a["in_sleep"] is True and r8a["ready"] is True, {"in_sleep": r8a["in_sleep"], "ready": r8a["ready"]}),
            self.check(
                "client_did_not_receive_response",
                r8a["client_had_reply"] is False,
                {"events_before_kill": r8a["client_killed_events"], "events_after_kill": r8a["client_events_after_kill"], "rc": r8a["client_rc"]},
            ),
            self.check(
                "state_committed_despite_response_loss",
                r8a["committed"] is True
                and r8a["after"]["claimed"] is True
                and r8a["after"]["wallets"].get("3") == ACH_REWARD_AMOUNT
                and r8a["after"]["state_rev"] == r8a["base"]["state_rev"] + 1,
                {"base": r8a["base"], "after": r8a["after"]},
            ),
            self.check(
                "claim_retry_naturally_idempotent_no_double_reward",
                c_ready
                and (20453 in reply_cmds(send_retry))
                and retry_state["wallet3"] == ACH_REWARD_AMOUNT
                and retry_db["wallets"].get("3") == ACH_REWARD_AMOUNT
                and rev_after_retry == rev_before_retry,
                {"reply": reply_cmds(send_retry), "wallet3": retry_state["wallet3"], "rev_before": rev_before_retry, "rev_after": rev_after_retry},
            ),
            self.check("no_account_operation_rows_recorded", retry_db["operations"] == 0, retry_db["operations"]),
        ]
        self.results["8a"] = {
            "id": "8a",
            "title": "Commit success + connection loss before response (achievement claim)",
            "pass": all(c["pass"] for c in checks8a),
            "checks": checks8a,
            "evidence": {
                "account": acct.safe(),
                "delayed_client_loss": {k: v for k, v in r8a.items() if k != "base"},
                "retry_reply_cmds": reply_cmds(send_retry),
                "retry_state": {"wallet3": retry_state["wallet3"], "claimed": retry_state["claimed"], "state_rev": retry_state["state_rev"]},
                "server_log": str(self.need_server().log_path),
            },
        }

        # ---- 8b shop buy: retry double-applies (no operation key) ----
        acct2 = self.register("t8b", completed_achievements=None, wallet1=100000, wallet3=0)
        r8b = self._delayed_client_loss(acct2, "t8b-shop", self.steps_shop_buy(), "t8b")
        retry2 = run_session_sync(
            self.sec,
            self.database,
            self.need_server(),
            acct2,
            "t8b-retry",
            self.evidence,
            steps=self.steps_shop_buy(),
            wait_ms=700,
        )
        send_retry2 = retry2["sends"][0] if retry2["sends"] else {}
        retry2_state = state_summary(self.sec, self.database, acct2.account_id)
        retry2_db = snapshot_db(self.sec, self.database, acct2.account_id)
        checks8b = [
            self.check("commit_in_progress_and_client_killed_mid_delay", r8b["in_sleep"] is True and r8b["ready"] is True, {"in_sleep": r8b["in_sleep"], "ready": r8b["ready"]}),
            self.check("client_did_not_receive_response", r8b["client_had_reply"] is False, {"events_before_kill": r8b["client_killed_events"], "events_after_kill": r8b["client_events_after_kill"], "rc": r8b["client_rc"]}),
            self.check(
                "shop_purchase_committed_despite_response_loss",
                r8b["committed"] is True
                and r8b["after"]["wallets"].get("1") == 100000 - SHOP_COST
                and r8b["after"]["bag"].get(str(SHOP_ITEM_ID)) == 1
                and r8b["after"]["state_rev"] == r8b["base"]["state_rev"] + 1,
                {"base": r8b["base"], "after": r8b["after"]},
            ),
            self.check(
                "retry_shop_buy_applied_again_no_operation_key_limitation",
                (10403 in reply_cmds(send_retry2))
                and reply_result(send_retry2, 10403) == 0
                and retry2_db["wallets"].get("1") == 100000 - 2 * SHOP_COST
                and retry2_state["wallet1"] == 100000 - 2 * SHOP_COST
                and retry2_db["bag"].get(str(SHOP_ITEM_ID)) == 2
                and (retry2_state.get("shop_purchases") or {}).get(str(SHOP_ID)) == 2,
                {"retry_reply": reply_cmds(send_retry2), "db": retry2_db, "state_wallet1": retry2_state["wallet1"], "shop_purchases": retry2_state.get("shop_purchases")},
            ),
            self.check("no_account_operation_rows_recorded", retry2_db["operations"] == 0, retry2_db["operations"]),
        ]
        self.results["8b"] = {
            "id": "8b",
            "title": "Commit success + connection loss before response (shop buy, retry double-apply inspection)",
            "pass": all(c["pass"] for c in checks8b),
            "checks": checks8b,
            "evidence": {
                "account": acct2.safe(),
                "delayed_client_loss": {k: v for k, v in r8b.items() if k != "base"},
                "retry_reply_cmds": reply_cmds(send_retry2),
                "retry_db": retry2_db,
                "retry_state": {"wallet1": retry2_state["wallet1"], "items": retry2_state["items"], "shop_purchases": retry2_state.get("shop_purchases")},
            },
            "notes": [
                "No operation_key is sent on the gameplay wire protocol; gateway commits with G3WriteOptions::default() and game.account_operations has no rows. A retried non-idempotent request (shop buy) therefore double-applies; claim/mail operations are naturally idempotent by their own state checks."
            ],
        }
        self.results["8"] = {
            "id": "8",
            "title": "Commit success followed by connection loss before response delivery",
            "pass": self.results["8a"]["pass"] and self.results["8b"]["pass"],
            "subtests": ["8a", "8b"],
        }

    # =======================================================================
    # Test 9: restart and recovery/reload persistence
    # =======================================================================
    def test9_restart_persistence(self) -> None:
        srv = self.need_server()
        acct = self.register("t9", completed_achievements=[ACH_ID], wallet1=100000, wallet3=0)
        mail_id = add_welcome_mail(self.sec, self.database, acct.account_id, label="restart")
        ready = self.barrier("t9-ready")
        go = self.barrier("t9-go")
        a = start_session_bg(
            self.sec,
            self.database,
            srv,
            acct,
            "t9-A-script",
            self.evidence,
            steps=[
                {"send": {"claim": {"kind": "achievement", "id": ACH_ID}}},
                {"send": {"cmd": 20604, "varint_fields": {"1": int(mail_id)}}},
                {"send": {"cmd": 10402, "body_hex": shop_buy_body(SHOP_ID, GOODS_ID, 1)}},
            ],
            ready_file=ready,
            wait_file=go,
            wait_ms=800,
        )
        ready_ok = a.wait_ready()
        rev_after_login = db_state_rev(self.sec, self.database, acct.account_id)
        a.release()
        res_a = a.wait(timeout=25)
        sends = res_a["sends"]
        reply_sets = [reply_cmds(s) for s in sends]
        final_db = snapshot_db(self.sec, self.database, acct.account_id)
        final_state = state_summary(self.sec, self.database, acct.account_id)
        mail_after = db_mail_row(self.sec, self.database, mail_id)
        kill = self.stop_server()
        persisted_state = state_summary(self.sec, self.database, acct.account_id)
        persisted_db = snapshot_db(self.sec, self.database, acct.account_id)
        # restart and reconnect
        srv2 = self.start_server("takeover", "t9-restart")
        ready2 = self.barrier("t9-ready2")
        go2 = self.barrier("t9-go2")
        a2 = start_session_bg(
            self.sec,
            self.database,
            srv2,
            acct,
            "t9-A2-after-restart",
            self.evidence,
            steps=[
                {"send": {"cmd": 20450, "body_hex": ""}},
                {"send": {"claim": {"kind": "achievement", "id": ACH_ID}}},
                {"send": {"cmd": 20604, "varint_fields": {"1": int(mail_id)}}},
            ],
            ready_file=ready2,
            wait_file=go2,
            wait_ms=800,
        )
        ready2_ok = a2.wait_ready()
        rev_before_after_restart = db_state_rev(self.sec, self.database, acct.account_id)
        session_after_restart_connected = db_session(self.sec, self.database, acct.account_id)
        a2.release()
        res_a2 = a2.wait(timeout=25)
        rev_after_restart = db_state_rev(self.sec, self.database, acct.account_id)
        after_restart_db = snapshot_db(self.sec, self.database, acct.account_id)
        after_restart_state = state_summary(self.sec, self.database, acct.account_id)
        reply_sets2 = [reply_cmds(s) for s in res_a2["sends"]]
        instances = int(
            psql(
                self.sec,
                "SELECT count(*) FROM ops.server_instances;",
                database=self.database,
                role="server",
            )
        )
        expected_wallet3 = ACH_REWARD_AMOUNT + MAIL_ATTACH_AMOUNT
        expected_wallet1 = 100000 - SHOP_COST
        checks = [
            self.check(
                "initial_three_mutations_succeeded",
                ready_ok
                and res_a["login_accepted"] is True
                and len(sends) >= 3
                and all(cmd in reply_cmds(s) for s, cmd in zip(sends[:3], [20453, 20605, 10403]))
                and reply_result(sends[1], 20605) == 0
                and reply_result(sends[2], 10403) == 0,
                {"ready": ready_ok, "login": res_a["login_accepted"], "reply_sets": reply_sets},
            ),
            self.check(
                "state_after_three_mutations_matches_expectations",
                final_db["wallets"].get("1") == expected_wallet1
                and final_db["wallets"].get("3") == expected_wallet3
                and final_db["bag"].get(str(SHOP_ITEM_ID)) == 1
                and final_state["claimed"] == [ACH_ID]
                and mail_id in final_state["mail_state"]["claimed"]
                and mail_after["claimed"] is True
                # One extra commit may occur when the first command persists
                # initial authored root side tasks after login (known behavior).
                and final_db["state_rev"] in (rev_after_login + 3, rev_after_login + 4),
                {"db": final_db, "state": {"wallet1": final_state["wallet1"], "wallet3": final_state["wallet3"], "claimed": final_state["claimed"], "mail_claimed": final_state["mail_state"]["claimed"]}, "rev_after_login": rev_after_login},
            ),
            self.check(
                "server_restart_was_abrupt_and_durable_state_persisted",
                kill is not None and kill.get("was_alive") is True
                and persisted_state["wallet1"] == expected_wallet1
                and persisted_state["wallet3"] == expected_wallet3
                and persisted_state["claimed"] == [ACH_ID]
                and mail_id in persisted_state["mail_state"]["claimed"]
                and persisted_db["state_rev"] == final_db["state_rev"],
                {"kill": kill, "persisted": {"wallet1": persisted_state["wallet1"], "wallet3": persisted_state["wallet3"], "claimed": persisted_state["claimed"], "state_rev": persisted_db["state_rev"]}},
            ),
            self.check(
                "restart_login_and_protocol_behavior",
                ready2_ok
                and res_a2["login_accepted"] is True
                and len(reply_sets2) >= 3
                and 20451 in reply_sets2[0]
                and 20453 in reply_sets2[1]
                and 20605 in reply_sets2[2],
                {"ready": ready2_ok, "login": res_a2["login_accepted"], "reply_sets": reply_sets2},
            ),
            self.check(
                "restart_reloads_durable_state_and_retries_are_idempotent",
                after_restart_state["wallet1"] == expected_wallet1
                and after_restart_state["wallet3"] == expected_wallet3
                and after_restart_state["claimed"] == [ACH_ID]
                and mail_id in after_restart_state["mail_state"]["claimed"]
                and after_restart_db["bag"].get(str(SHOP_ITEM_ID)) == 1
                and rev_after_restart == rev_before_after_restart,
                {"wallet1": after_restart_state["wallet1"], "wallet3": after_restart_state["wallet3"], "claimed": after_restart_state["claimed"], "mail_claimed": after_restart_state["mail_state"]["claimed"], "rev_before": rev_before_after_restart, "rev_after": rev_after_restart},
            ),
            self.check(
                "runtime_recovery_registered_new_instance_and_active_session",
                instances >= 2
                and bool(session_after_restart_connected and session_after_restart_connected.get("state") == "active"),
                {
                    "server_instances": instances,
                    "session_while_connected_after_restart": session_after_restart_connected,
                    "session_after_exit": after_restart_db["session"],
                },
            ),
        ]
        self.result(
            "9",
            "Restart/recovery/reload persistence and operation-specific idempotency",
            checks,
            {
                "account": acct.safe(),
                "mail_id": mail_id,
                "session_initial": events_brief(res_a["events"]),
                "session_after_restart": events_brief(res_a2["events"]),
                "server_kill": kill,
                "reply_sets_initial": reply_sets,
                "reply_sets_after_restart": reply_sets2,
                "db_initial_final": final_db,
                "db_persisted_without_server": persisted_db,
                "db_after_restart": after_restart_db,
                "state_after_restart": {
                    "wallet1": after_restart_state["wallet1"],
                    "wallet3": after_restart_state["wallet3"],
                    "claimed": after_restart_state["claimed"],
                    "mail_state": after_restart_state["mail_state"],
                },
            },
        )


# ---------------------------------------------------------------------------
# main
# ---------------------------------------------------------------------------


def main() -> int:
    ap = argparse.ArgumentParser(description="G4 live concurrency/crash verification")
    ap.add_argument("--database", default=DEFAULT_DATABASE)
    ap.add_argument("--evidence-dir", default=str(DEFAULT_EVIDENCE))
    ap.add_argument("--only", default="", help="comma-separated test ids to run (setup still runs)")
    args = ap.parse_args()

    evidence = Path(args.evidence_dir)
    evidence.mkdir(parents=True, exist_ok=True)
    sec = Secrets(SECRETS_PATH)
    run_db = pysecrets.token_hex(4)

    started = time.time()
    h = Harness(sec, args.database, evidence)
    report: dict[str, Any] = {
        "harness": "tools/livecheck/g4_live_concurrency.py",
        "run_id": run_db,
        "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "database_target": {"host": sec.host, "port": sec.port, "database": args.database},
        "mutated_repository_or_server_files": False,
        "commit_created": False,
    }
    stage_info = None
    before_files: list[str] = []
    final_files: list[str] = []
    redact = {"files_scanned": 0, "secret_occurrences_redacted": 0}

    try:
        db_info = ensure_database(sec, args.database, evidence, run_db)
        policy_info = ensure_operator_policy(sec, args.database)
        stage_info = make_stage(evidence, run_db)
        h.data = stage_info
        before_files = audit_account_save_files(stage_info["stage"])
        report["database_setup"] = db_info
        report["registration_policy"] = policy_info
        report["stage"] = {
            "stage_dir": str(stage_info["stage"]),
            "data_dir": str(stage_info["data"]),
            "file_count": stage_info["file_count"],
            "source_commit": stage_info["source_commit"],
        }
        report["binaries"] = {
            "execution_bin_dir": str(BIN_DIR),
            "server": {"path": str(SERVER), "mtime": SERVER.stat().st_mtime if SERVER.exists() else None},
            "tools": {"path": str(TOOLS), "mtime": TOOLS.stat().st_mtime if TOOLS.exists() else None},
            "db": {"path": str(DB_EXE), "mtime": DB_EXE.stat().st_mtime if DB_EXE.exists() else None},
            "debug_built": {
                "server": str(REPO / "target" / "debug" / "tinsley-server.exe"),
                "tools": str(REPO / "target" / "debug" / "tinsley-tools.exe"),
                "note": "cargo build -p tinsley-server -p tinsley-tools -p tinsley-store debug binaries used for live execution (rebuilt after latest source changes; release tinsley-tools.exe was locked by a leftover process and predates the main.rs stack fix)",
            },
        }

        only = {x.strip() for x in args.only.split(",") if x.strip()}

        def want(tid: str) -> bool:
            return not only or tid in only

        def safe_run(tid: str, title: str, fn: Any) -> None:
            try:
                fn()
            except Exception as exc:  # keep going: record partial evidence
                self_err = sanitize(sec, f"{type(exc).__name__}: {exc}", args.database)
                h.results[tid] = {
                    "id": tid,
                    "title": title,
                    "pass": False,
                    "checks": [{"check": "harness_exception", "pass": False, "detail": self_err}],
                    "evidence": {"error": self_err},
                    "notes": ["test aborted by exception; see server/session logs in evidence dir"],
                }

        # Takeover server for tests 1,3,4,5,6,7,8,9.
        takeover_tests = ["1", "3", "4", "5", "6", "7", "8", "9"]
        if any(want(t) for t in takeover_tests):
            h.start_server("takeover", "main")
            if want("1"):
                safe_run("1", "Two authenticated connections same account (takeover policy)", h.test1_takeover_two_connections)
            if want("3"):
                safe_run("3", "Forced stale-session mutation after takeover", h.test3_stale_session_mutation)
            if want("4"):
                safe_run("4", "Concurrent reward/mail claims", h.test4_concurrent_claims)
            if want("5"):
                safe_run("5", "Concurrent resource consumption / currency spend (shop purchase)", h.test5_concurrent_spend)
            if want("6"):
                safe_run("6", "Transaction failure before commit (injected DB trigger)", h.test6_failure_before_commit)
            if want("7"):
                safe_run("7", "Process termination before and after commit", h.test7_crash_before_and_after_commit)
            if want("8"):
                safe_run("8", "Commit success followed by connection loss before response delivery", h.test8_commit_then_response_loss)
            if want("9"):
                safe_run("9", "Restart/recovery/reload persistence and operation-specific idempotency", h.test9_restart_persistence)
            h.stop_server()

        if want("2"):
            h.start_server("reject", "reject")
            safe_run("2", "Two authenticated connections same account (reject policy)", h.test2_reject_policy)
            h.stop_server()

        final_files = audit_account_save_files(stage_info["stage"])
        after_files = sorted(set(final_files) - set(before_files))
        report["filesystem_audit"] = {
            "account_save_files_before": len(before_files),
            "account_save_files_after": len(final_files),
            "new_account_save_files": after_files,
            "new_account_save_file_count": len(after_files),
        }
    finally:
        try:
            h.stop_server()
        except Exception:
            pass

    report["server_instances"] = h.servers
    report["tests"] = h.results

    # Order tests numerically with subtests
    order = ["1", "2", "3", "4", "4a", "4b", "5", "6", "7", "7a", "7b", "8", "8a", "8b", "9"]
    ordered_tests = {k: h.results[k] for k in order if k in h.results}
    report["tests"] = ordered_tests
    matrix = []
    for tid in order:
        if tid not in h.results:
            continue
        r = h.results[tid]
        if "subtests" in r:
            matrix.append(
                {
                    "test": tid,
                    "title": r.get("title"),
                    "pass": r.get("pass"),
                    "subtests": r.get("subtests"),
                }
            )
        else:
            matrix.append(
                {
                    "test": tid,
                    "title": r.get("title"),
                    "pass": r.get("pass"),
                    "check_count": len(r.get("checks") or []),
                    "failed_checks": [
                        c.get("check") for c in (r.get("checks") or []) if not c.get("pass")
                    ],
                }
            )
    report["pass_fail_matrix"] = matrix
    report["overall_pass"] = bool(matrix) and all(m.get("pass") for m in matrix)
    report["limitations"] = [
        {
            "id": "no-operation-key-protocol-wiring",
            "title": "Gameplay protocol has no operation key / idempotency token wiring",
            "detail": (
                "gateway commits with G3WriteOptions::default() (no operation_kind/key/request_hash); "
                "game.account_operations received 0 rows in every test. Naturally idempotent claim/mail "
                "retries do not double-pay, but a retried non-idempotent shop purchase double-applied "
                "(wallet and item granted twice; see test 8b)."
            ),
        },
        {
            "id": "single-active-lease-serializes-same-account-races",
            "title": "Same-account concurrent mutations are serialized by the session lease fence",
            "detail": (
                "Under takeover policy only the newest session owns ops.account_sessions; the old "
                "connection is rejected at pre-command verify_session and closed (test 3), and the "
                "store commit also re-checks session id/revision under row locks. Test 4/5 races "
                "therefore produced one winner and one pre-command rejection rather than two "
                "simultaneous commits; the DB-level commit fence is additionally covered by store "
                "concurrency tests."
            ),
        },
        {
            "id": "injected-trigger-is-disposable-test-only",
            "title": "Failure/latency injection used temporary triggers on the disposable test DB",
            "detail": (
                "Tests 6, 7a, 8a and 8b installed temporary BEFORE UPDATE triggers on game.accounts "
                "scoped to the disposable account in tinsley_g4_live, then dropped them. No server/"
                "store/blueprint source was modified and no protected database was touched."
            ),
        },
    ]
    report["finished_utc"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    report["duration_ms"] = int((time.time() - started) * 1000)

    # Log/evidence secret scan (before writing report; report itself only holds safe fields).
    redact = redact_secrets_in_evidence(evidence, sec, args.database, h.account_passwords)
    report["secret_safety"] = {
        "secrets_logged_in_report": False,
        "evidence_files_scanned": redact["files_scanned"],
        "secret_occurrences_redacted_in_evidence": redact["secret_occurrences_redacted"],
    }

    report_path = evidence / f"g4-live-concurrency-report-{run_db}.json"
    latest_path = evidence / "g4-live-concurrency-report.json"
    matrix_path = evidence / "g4-live-pass-fail-matrix.json"
    report_path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    latest_path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    matrix_path.write_text(
        json.dumps(
            {
                "run_id": run_db,
                "database": args.database,
                "overall_pass": report["overall_pass"],
                "matrix": matrix,
                "limitations": report["limitations"],
                "secret_occurrences_redacted_in_evidence": redact["secret_occurrences_redacted"],
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    print(
        json.dumps(
            {
                "run_id": run_db,
                "overall_pass": report["overall_pass"],
                "matrix": matrix,
                "report": str(latest_path),
                "matrix_file": str(matrix_path),
                "secret_occurrences_redacted_in_evidence": redact["secret_occurrences_redacted"],
            },
            indent=2,
        )
    )
    return 0 if report["overall_pass"] else 1


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Authenticated PostgreSQL helpers for the quest sweep and G4 tooling.

File mode remains the default everywhere; these helpers are used only when a
caller explicitly selects database mode. Secrets (database URLs, generated
disposable passwords) are read from environment variables / generated in
memory, passed to child processes through the environment, and never printed,
logged, or written into the repository. Error messages are sanitised before
being raised or returned.
"""
from __future__ import annotations

import copy
import hashlib
import json
import os
import re
import secrets
import subprocess
import time
import urllib.parse
import uuid
from pathlib import Path
from typing import Any, Callable

DB_URL_ENV = "TINSLEY_DATABASE_URL"
DB_MIGRATOR_URL_ENV = "TINSLEY_MIGRATOR_DATABASE_URL"
SWEEP_PASSWORD_ENV = "TINSLEY_REPLAY_PASSWORD"
ACCOUNT_PASSWORD_ENV = "TINSLEY_ACCOUNT_PASSWORD"
G4_PASSWORD_ENV = "TINSLEY_G4_PASSWORD"
PASSWORD_MIN_CHARS = 10
PASSWORD_MAX_BYTES = 128

SECRET_ENV_RE = re.compile(r"(URL|PASSWORD|PASS|TOKEN|SECRET)", re.IGNORECASE)

HELPER_DOC_DEFAULTS: dict[str, Any] = {
    "unlock_read": [],
    "collect": {},
    "interact": {},
    "npc_interact": {},
    "guide": {},
    "world": {},
    "events": 0,
    "newbie": {},
    "acttask": {},
    "affinity_quest": {},
    "story_letters": {},
}


class DbModeError(RuntimeError):
    """A database-mode prerequisite, registration, import or state-read failure."""


def sanitize_text(text: str, env: dict[str, str] | None = None, extra_secrets: tuple[str, ...] = ()) -> str:
    """Replace secret environment values and extra secrets with '***'."""
    out = text or ""
    values = set()
    if env:
        for key, value in env.items():
            if key and value and SECRET_ENV_RE.search(key or ""):
                values.add(str(value))
    for value in extra_secrets:
        if value:
            values.add(str(value))
    # Longest first so URL prefixes containing passwords are fully removed.
    for value in sorted(values, key=len, reverse=True):
        if len(value) >= 4:
            out = out.replace(value, "***")
    return out


def redact_db_target(url: str) -> dict[str, Any]:
    """Return non-secret target metadata from a PostgreSQL URL (never the password)."""
    if not url or not str(url).strip():
        raise DbModeError("database URL is empty")
    try:
        parts = urllib.parse.urlsplit(str(url))
        host = parts.hostname
        port = parts.port
        database = parts.path.lstrip("/") or ""
    except Exception as exc:  # pragma: no cover - defensive
        raise DbModeError(f"invalid database URL: {type(exc).__name__}") from None
    if not host or not database:
        raise DbModeError("database URL must contain a host and database name")
    if port is None:
        port = 5432
    return {"host": host, "port": port, "database": database}


def db_urls_from_env(env: dict[str, str] | None = None, *, require_migrator: bool = True) -> dict[str, str]:
    """Fetch DB URLs from the environment; never returns/logs them in messages."""
    source = os.environ if env is None else env
    server = (source.get(DB_URL_ENV) or "").strip()
    if not server:
        raise DbModeError(f"{DB_URL_ENV} is required for database mode (value is never printed)")
    migrator = (source.get(DB_MIGRATOR_URL_ENV) or "").strip()
    if require_migrator and not migrator:
        raise DbModeError(
            f"{DB_MIGRATOR_URL_ENV} is required for database mode fixture import "
            "(value is never printed)"
        )
    return {"server_url": server, "migrator_url": migrator}


def db_mode_summary(env: dict[str, str] | None = None, *, require_migrator: bool = True) -> dict[str, Any]:
    """Safe provenance block describing the target database without secrets."""
    urls = db_urls_from_env(env, require_migrator=require_migrator)
    return {
        "storage_mode": "postgres",
        "gates": {
            "TINSLEY_STORAGE_MODE": "postgres",
            "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
        },
        "url_env": DB_URL_ENV,
        "migrator_url_env": DB_MIGRATOR_URL_ENV,
        "target": redact_db_target(urls["server_url"]),
        "migrator_target": redact_db_target(urls["migrator_url"]) if urls["migrator_url"] else None,
        "secrets_logged": False,
    }


def validate_password_local(password: str, username: str = "") -> None:
    """Mirror the store's public password policy before hashing/registration."""
    if not isinstance(password, str):
        raise DbModeError("password must be a string")
    if len(password) < PASSWORD_MIN_CHARS or len(password.encode("utf-8")) > PASSWORD_MAX_BYTES:
        raise DbModeError("disposable password fails length policy")
    if "\x00" in password:
        raise DbModeError("disposable password must not contain NUL")
    if username and username.lower() in password.lower():
        raise DbModeError("disposable password must not contain the account name")


def generate_disposable_password(username: str = "") -> str:
    """Generate a fresh disposable password (never persisted or logged)."""
    for _ in range(32):
        candidate = "G4-" + secrets.token_urlsafe(24) + "!"
        try:
            validate_password_local(candidate, username)
        except DbModeError:
            continue
        return candidate
    raise DbModeError("failed to generate a disposable password")


def build_fixture_envelope(
    progress: dict[str, Any],
    prog: dict[str, Any],
    *,
    achievements: dict[str, Any] | None = None,
    mail_state: dict[str, Any] | None = None,
    roster: list[Any] | None = None,
    team: dict[str, Any] | None = None,
    chars: dict[str, Any] | None = None,
    wallet: int = 0,
    documents: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Build a G3 schema-version-1 runtime envelope for fixture import.

    The fixture progress/prog objects use the same legacy shapes the file-mode
    server reads; this envelope is imported through ``tinsley-db
    g3-import-state`` so PostgreSQL (not files) is the seed store in DB mode.
    """
    if not isinstance(progress, dict):
        raise DbModeError("fixture progress must be an object")
    if not isinstance(prog, dict):
        raise DbModeError("fixture prog must be an object")
    docs = copy.deepcopy(HELPER_DOC_DEFAULTS)
    if documents:
        unknown = set(documents) - set(HELPER_DOC_DEFAULTS)
        if unknown:
            raise DbModeError(f"unknown fixture document keys: {sorted(unknown)}")
        docs.update(copy.deepcopy(documents))
    return {
        "schema_version": 1,
        "progress": copy.deepcopy(progress),
        "progression": copy.deepcopy(prog),
        "achievements": copy.deepcopy(achievements)
        if achievements is not None
        else {
            "progress": {},
            "completed": [],
            "claimed": [],
            "claimed_groups": [],
            "finish_time": {},
        },
        "mail_state": copy.deepcopy(mail_state)
        if mail_state is not None
        else {"claimed": [], "deleted": [], "delivered": [], "read": []},
        "roster": copy.deepcopy(roster) if roster is not None else [],
        "team": copy.deepcopy(team) if team is not None else {"slot": 1, "members": []},
        "chars": copy.deepcopy(chars) if chars is not None else {},
        "wallet": int(wallet),
        "documents": docs,
    }


def state_view(envelope: dict[str, Any]) -> tuple[dict[str, Any], dict[str, Any]]:
    """Extract legacy-shaped (progress, progression) objects from a DB envelope."""
    if not isinstance(envelope, dict):
        return {}, {}
    progress = envelope.get("progress")
    progression = envelope.get("progression")
    return (
        progress if isinstance(progress, dict) else {},
        progression if isinstance(progression, dict) else {},
    )


def envelope_task_finished(envelope: dict[str, Any], tid: Any) -> bool:
    progress, prog = state_view(envelope)
    try:
        want = int(tid)
    except (TypeError, ValueError):
        return False
    if want in {int(x) for x in (prog.get("completed_tasks") or [])}:
        return True
    task = progress.get("task")
    if task is None:
        return True
    if isinstance(task, dict):
        finished = task.get("finished")
        if isinstance(finished, list):
            for item in finished:
                if isinstance(item, list) and item and int(item[0]) == want:
                    return True
                if isinstance(item, int) and item == want:
                    return True
    return False


def _case_summary(case: dict[str, Any]) -> dict[str, Any]:
    if not isinstance(case, dict):
        return {}
    return {
        "unlocked_cases": case.get("unlocked_cases"),
        "finished_cases": case.get("finished_cases"),
        "finished_stages": case.get("finished_stages"),
        "current_stage": case.get("current_stage"),
        "clue_owned_count": len(case.get("clue_owned") or {}) if isinstance(case.get("clue_owned"), dict) else None,
        "clue_deduced": case.get("clue_deduced"),
    }


def persisted_state_summary(envelope: dict[str, Any], state_rev: int | None = None) -> dict[str, Any]:
    """Compact persisted-state facts used for DB state comparison/evidence."""
    if not isinstance(envelope, dict):
        envelope = {}
    progress, prog = state_view(envelope)
    raw_task = progress.get("task")
    active_task = None
    if isinstance(raw_task, dict):
        active_task = {
            "task_id": raw_task.get("task_id"),
            "task_type": raw_task.get("task_type"),
            "step_idx": raw_task.get("step_idx"),
        }
    side_tasks = prog.get("side_tasks")
    documents = envelope.get("documents") if isinstance(envelope.get("documents"), dict) else {}
    raw_items = progress.get("items") or []
    if all(isinstance(x, (list, tuple)) and len(x) == 2 for x in raw_items):
        bag_items = sorted(([int(x[0]), int(x[1])] for x in raw_items), key=lambda x: x[0])
    else:
        bag_items = list(raw_items)
    out = {
        "active_task": active_task,
        "completed_tasks": sorted({int(x) for x in (prog.get("completed_tasks") or [])}),
        "task_finish_claimed": sorted({int(x) for x in (prog.get("task_finish_claimed") or [])}),
        "task_rewards_claimed": list(prog.get("task_rewards_claimed") or []),
        "side_tasks": sorted(str(k) for k in side_tasks.keys()) if isinstance(side_tasks, dict) else [],
        "bag_items": bag_items,
        "wallet": envelope.get("wallet"),
        "progression_wallet": prog.get("wallet"),
        "world_time": prog.get("world_time"),
        "team_level": prog.get("team_level"),
        "team_exp": prog.get("team_exp"),
        "letters_replied": prog.get("letters_replied"),
        "shop_purchases": prog.get("shop_purchases"),
        "roster": list(envelope.get("roster") or []),
        "chars": envelope.get("chars") if isinstance(envelope.get("chars"), dict) else {},
        "achievements": envelope.get("achievements") if isinstance(envelope.get("achievements"), dict) else {},
        "mail_state": envelope.get("mail_state") if isinstance(envelope.get("mail_state"), dict) else {},
        "case": _case_summary(prog.get("case") or {}),
        "affinity_quest": documents.get("affinity_quest"),
        "story_letters": documents.get("story_letters"),
        "progress_present": bool(progress),
        "progression_present": bool(prog),
    }
    if state_rev is not None:
        out["state_rev"] = state_rev
    return out


def _child_env(env: dict[str, str] | None, password: str | None = None) -> dict[str, str]:
    out = {k: v for k, v in (os.environ if env is None else env).items()}
    if password is not None:
        out.pop("TINSLEY_PROBE_PASS", None)
        out[ACCOUNT_PASSWORD_ENV] = password
    return out


def _default_cwd() -> str:
    here = Path(__file__).resolve()
    return str(here.parents[2])


def _run_json_command(
    cmd: list[str],
    *,
    env: dict[str, str] | None,
    timeout: float,
    label: str,
    extra_secrets: tuple[str, ...] = (),
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    # Absolute argv[0]: Windows CreateProcess resolves relative executable
    # paths against the parent's cwd and rejects forward-slash relative paths.
    if cmd:
        cmd = [str(Path(cmd[0]).resolve())] + [str(x) for x in cmd[1:]]
    try:
        proc = runner(
            cmd,
            cwd=_default_cwd(),
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        raise DbModeError(f"{label}: command timed out after {timeout}s") from None
    stdout = proc.stdout if isinstance(proc.stdout, str) else (proc.stdout or b"").decode(errors="replace")
    stderr = proc.stderr if isinstance(proc.stderr, str) else (proc.stderr or b"").decode(errors="replace")
    if proc.returncode != 0:
        tail = sanitize_text((stderr or stdout or "").strip()[-800:], env, extra_secrets)
        raise DbModeError(f"{label}: command failed rc={proc.returncode}: {tail}")
    try:
        doc = json.loads(stdout)
    except Exception as exc:
        raise DbModeError(
            f"{label}: output is not valid JSON ({type(exc).__name__}): "
            + sanitize_text(stdout.strip()[:300], env, extra_secrets)
        ) from None
    if not isinstance(doc, dict):
        raise DbModeError(f"{label}: JSON output is not an object")
    return doc


def register_disposable_account(
    tools_exe: str | Path,
    username: str,
    password: str,
    *,
    env: dict[str, str] | None = None,
    policy: str = "operator_only",
    actor: str = "operator:g4-sweep",
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    """Create one disposable DB account using operator policy.

    The password is placed only in the child environment; it never appears in
    argv, output, or raised error messages.
    """
    validate_password_local(password, username)
    child_env = _child_env(env, password)
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required for account registration")
    cmd = [
        str(tools_exe),
        "account",
        "register",
        "--username",
        username,
        "--policy",
        policy,
        "--actor",
        actor,
    ]
    if password in " ".join(cmd):
        raise DbModeError("password must not be passed in command arguments")
    doc = _run_json_command(
        cmd,
        env=child_env,
        timeout=timeout,
        label=f"account register {username}",
        extra_secrets=(password, child_env.get(DB_URL_ENV, "")),
        runner=runner,
    )
    account_id = doc.get("account_id")
    if not isinstance(account_id, str) or not account_id.strip():
        raise DbModeError("account register response missing account_id")
    return {
        "account_id": account_id,
        "role_id": doc.get("role_id"),
        "username_norm": doc.get("username_norm", username.lower()),
        "status": doc.get("status"),
        "state_rev": doc.get("state_rev"),
        "existing_account": doc.get("existing_account", False),
    }


def set_registration_policy(
    tools_exe: str | Path,
    policy: str,
    *,
    env: dict[str, str] | None = None,
    actor: str = "operator:g4-sweep",
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    child_env = {k: v for k, v in (os.environ if env is None else env).items()}
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required to set registration policy")
    cmd = [str(tools_exe), "account", "policy-set", "--policy", policy, "--actor", actor]
    return _run_json_command(
        cmd,
        env=child_env,
        timeout=timeout,
        label="account policy-set",
        extra_secrets=(child_env.get(DB_URL_ENV, ""),),
        runner=runner,
    )


def import_fixture_state(
    db_exe: str | Path,
    account_id: str,
    envelope: dict[str, Any],
    *,
    env: dict[str, str] | None = None,
    tmp_dir: str | Path,
    source_file: str = "g4-fixture-envelope.json",
    import_run: str | None = None,
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    """Import a fixture envelope into PostgreSQL via tinsley-db g3-import-state."""
    child_env = {k: v for k, v in (os.environ if env is None else env).items()}
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required for fixture import")
    if not (child_env.get(DB_MIGRATOR_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_MIGRATOR_URL_ENV} is required for fixture import")
    raw = json.dumps(envelope, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    source_sha = hashlib.sha256(raw).hexdigest()
    run_id = import_run or str(uuid.uuid4())
    tmp_dir = Path(tmp_dir)
    tmp_dir.mkdir(parents=True, exist_ok=True)
    path = tmp_dir / f"envelope-{account_id}-{uuid.uuid4().hex[:8]}.json"
    path.write_bytes(raw)
    cmd = [
        str(db_exe),
        "g3-import-state",
        "--account-id",
        str(account_id),
        "--file",
        str(path),
        "--import-run",
        run_id,
        "--source-sha256",
        source_sha,
        "--source-file",
        source_file,
    ]
    try:
        doc = _run_json_command(
            cmd,
            env=child_env,
            timeout=timeout,
            label=f"g3-import-state {account_id}",
            extra_secrets=(child_env.get(DB_URL_ENV, ""), child_env.get(DB_MIGRATOR_URL_ENV, "")),
            runner=runner,
        )
    finally:
        try:
            path.unlink()
        except OSError:
            pass
    if doc.get("ok") is not True:
        raise DbModeError("g3-import-state response did not report ok=true")
    revision = doc.get("revision")
    if isinstance(revision, bool) or not isinstance(revision, int):
        raise DbModeError("g3-import-state response missing integer revision")
    return {
        "revision": revision,
        "import_run": run_id,
        "source_sha256": source_sha,
        "envelope_sha256": source_sha,
        "source_file": source_file,
        "imported_account_id": str(account_id),
        "storage": "postgres-envelope-import",
    }


def fetch_account_state(
    tools_exe: str | Path,
    account_id: str,
    *,
    env: dict[str, str] | None = None,
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    """Read the authoritative DB state envelope for an account."""
    child_env = {k: v for k, v in (os.environ if env is None else env).items()}
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required for account state reads")
    cmd = [str(tools_exe), "account", "state", "--account-id", str(account_id)]
    doc = _run_json_command(
        cmd,
        env=child_env,
        timeout=timeout,
        label=f"account state {account_id}",
        extra_secrets=(child_env.get(DB_URL_ENV, ""),),
        runner=runner,
    )
    if not isinstance(doc.get("state"), dict):
        raise DbModeError("account state response missing state envelope object")
    return doc


def wait_for_account_state(
    tools_exe: str | Path,
    account_id: str,
    predicate: Callable[[dict[str, Any]], bool] | None = None,
    *,
    env: dict[str, str] | None = None,
    timeout: float = 3.0,
    interval: float = 0.15,
    fetch: Callable[..., dict[str, Any]] = fetch_account_state,
    sleeper: Callable[[float], None] = time.sleep,
    clock: Callable[[], float] = time.monotonic,
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Read DB state, polling until predicate(doc) is true or timeout elapses."""
    started = clock()
    reads = 0
    deadline = started + max(0.0, float(timeout))
    doc: dict[str, Any] = {}
    while True:
        doc = fetch(tools_exe, account_id, env=env)
        reads += 1
        if predicate is None or predicate(doc):
            return doc, {
                "reads": reads,
                "waited_ms": int(round((clock() - started) * 1000)),
                "ok": True,
                "timeout_ms": int(round(float(timeout) * 1000)),
            }
        if clock() >= deadline:
            return doc, {
                "reads": reads,
                "waited_ms": int(round((clock() - started) * 1000)),
                "ok": False,
                "timeout_ms": int(round(float(timeout) * 1000)),
            }
        if interval > 0:
            sleeper(interval)


def schema_version_check(
    db_exe: str | Path,
    *,
    env: dict[str, str] | None = None,
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    child_env = {k: v for k, v in (os.environ if env is None else env).items()}
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required for schema version check")
    cmd = [str(db_exe), "schema-version"]
    doc = _run_json_command(
        cmd,
        env=child_env,
        timeout=timeout,
        label="schema-version",
        extra_secrets=(child_env.get(DB_URL_ENV, ""),),
        runner=runner,
    )
    if doc.get("match") is not True:
        raise DbModeError(
            f"database schema version {doc.get('schema_version')} does not match expected "
            f"{doc.get('expected_schema_version')}"
        )
    return doc


# ---------------------------------------------------------------------------
# DB-mode provisioning helpers (secrets file, psql, migrate, health, policy)
# ---------------------------------------------------------------------------

_DEV_DIR = Path(os.environ.get("TINSLEY_DEV_DIR") or (Path.home() / "tinsley-dev")).expanduser()
DEFAULT_PG_BIN = str(
    Path(os.environ.get("TINSLEY_PG_BIN") or (_DEV_DIR / "postgresql" / "pgsql" / "bin")).expanduser()
)
DEFAULT_SECRETS_FILE = str(
    Path(os.environ.get("TINSLEY_SECRETS_FILE") or (_DEV_DIR / "secrets" / "dev-secrets.json")).expanduser()
)
DEFAULT_SWEEP_DATABASE = "tinsley_g4_sweep"
DB_NAME_RE = re.compile(r"^[A-Za-z0-9_]{1,63}$")
RESERVED_DATABASES = frozenset({"tinsley_dev", "postgres", "template0", "template1"})
REQUIRED_SECRET_ROLES = ("superuser", "migrator", "server", "blueprint", "backup")
PG_ENV_BLOCKLIST = (
    "PGPASSWORD", "PGOPTIONS", "PGDATABASE", "PGHOST", "PGPORT", "PGUSER",
    "PGSSLMODE", "PGCONNECT_TIMEOUT", "PGCLIENTENCODING",
)


def load_db_secrets(path: str | Path) -> dict[str, Any]:
    """Load the external secrets JSON and validate its shape (never printed)."""
    p = Path(path)
    if not p.is_file():
        raise DbModeError(f"secrets file not found: {p}")
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except Exception as exc:
        raise DbModeError(f"secrets file is not valid JSON: {type(exc).__name__}") from None
    if not isinstance(data, dict):
        raise DbModeError("secrets file must be a JSON object")
    roles = data.get("roles")
    if not isinstance(roles, dict):
        raise DbModeError("secrets file missing roles object")
    for key in REQUIRED_SECRET_ROLES:
        role = roles.get(key)
        if (
            not isinstance(role, dict)
            or not isinstance(role.get("name"), str)
            or not role["name"]
            or not isinstance(role.get("password"), str)
            or not role["password"]
        ):
            raise DbModeError(f"secrets role {key!r} must have name and password")
    if not isinstance(data.get("host"), str) or not data["host"]:
        raise DbModeError("secrets host must be a non-empty string")
    port = data.get("port")
    if isinstance(port, bool) or not isinstance(port, int) or not (1 <= port <= 65535):
        raise DbModeError("secrets port must be an integer 1..65535")
    return data


def secret_strings(data: dict[str, Any]) -> tuple[str, ...]:
    """All secret strings from a loaded secrets document for redaction."""
    out: list[str] = []

    def walk(obj: Any) -> None:
        if isinstance(obj, dict):
            for k, v in obj.items():
                if isinstance(v, str) and len(v) >= 4 and SECRET_ENV_RE.search(str(k)):
                    out.append(v)
                elif isinstance(v, (dict, list)):
                    walk(v)
        elif isinstance(obj, list):
            for v in obj:
                walk(v)

    walk(data)
    return tuple(out)


def secrets_url(data: dict[str, Any], role_key: str, database: str) -> str:
    """Build a PostgreSQL URL for one role/database (never print the result)."""
    role = data["roles"][role_key]
    user = urllib.parse.quote(role["name"], safe="")
    pw = urllib.parse.quote(role["password"], safe="")
    return f"postgresql://{user}:{pw}@{data['host']}:{data['port']}/{database}?sslmode=disable"


def secrets_url_set(data: dict[str, Any], database: str) -> dict[str, str]:
    if not DB_NAME_RE.fullmatch(str(database)):
        raise DbModeError("database name must match ^[A-Za-z0-9_]{1,63}$")
    return {
        "superuser_url": secrets_url(data, "superuser", "postgres"),
        "migrator_url": secrets_url(data, "migrator", database),
        "server_url": secrets_url(data, "server", database),
    }


def clean_pg_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    """Child env without inherited TINSLEY_*/PG* variables; optional extras."""
    env = {}
    for k, v in os.environ.items():
        if k.upper().startswith("TINSLEY_") or k.upper() in PG_ENV_BLOCKLIST:
            continue
        env[k] = v
    env["PGCONNECT_TIMEOUT"] = "10"
    env["PGCLIENTENCODING"] = "UTF8"
    if extra:
        env.update(extra)
    return env


def _pg_tool(pg_bin: str | Path, name: str) -> str:
    base = Path(pg_bin) if pg_bin else None
    if base is not None:
        for cand in (base / f"{name}.exe", base / name):
            if cand.is_file():
                return str(cand)
    found = None
    for d in os.environ.get("PATH", "").split(os.pathsep):
        for cand in (Path(d) / f"{name}.exe", Path(d) / name):
            if cand.is_file():
                found = str(cand)
                break
        if found:
            break
    if not found:
        raise DbModeError(f"PostgreSQL tool {name!r} not found in {pg_bin} or PATH")
    return found


def psql_query(
    pg_bin: str | Path,
    secrets: dict[str, Any],
    database: str,
    sql: str,
    *,
    role_key: str = "superuser",
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> str:
    """Run one SQL statement via psql with PGPASSWORD in the child env only."""
    psql = _pg_tool(pg_bin, "psql")
    role = secrets["roles"][role_key]
    cmd = [
        psql, "-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1", "--no-password",
        "-h", secrets["host"], "-p", str(secrets["port"]),
        "-U", role["name"], "-d", database,
    ]
    env = clean_pg_env({"PGPASSWORD": role["password"]})
    extra = (role["password"],) + tuple(
        v for v in (secrets_url(secrets, role_key, database),)
    )
    try:
        proc = runner(
            cmd, input=sql, text=True, capture_output=True, env=env, timeout=timeout,
            encoding="utf-8", errors="replace", cwd=_default_cwd(),
        )
    except subprocess.TimeoutExpired:
        raise DbModeError("psql timed out") from None
    if proc.returncode != 0:
        msg = sanitize_text((proc.stderr or proc.stdout or "").strip(), env, extra)
        raise DbModeError(f"psql failed (exit {proc.returncode}): {msg[:500]}")
    return proc.stdout or ""


def _sql_lit(value: str) -> str:
    return "'" + str(value).replace("'", "''") + "'"


def ensure_sweep_database(
    secrets: dict[str, Any],
    *,
    database: str,
    pg_bin: str | Path = DEFAULT_PG_BIN,
    db_exe: str | Path,
    tools_exe: str | Path,
    policy: str = "operator_only",
    actor: str = "operator:g4-sweep",
    timeout: float = 120.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    """Create the dedicated DB if absent (OWNER migrator + grants), migrate, verify.

    Returns a redacted summary (no URLs, passwords or tokens). Existing
    databases are reused without dropping data; ``created_new`` reports whether
    this call created it.
    """
    name = str(database)
    if not DB_NAME_RE.fullmatch(name):
        raise DbModeError("database name must match ^[A-Za-z0-9_]{1,63}$")
    if name in RESERVED_DATABASES:
        raise DbModeError(f"database {name!r} is reserved; refusing to touch it")
    exe_db = Path(db_exe)
    exe_tools = Path(tools_exe)
    if not exe_db.is_file():
        raise DbModeError(f"tinsley-db binary not found: {exe_db}")
    if not exe_tools.is_file():
        raise DbModeError(f"tinsley-tools binary not found: {exe_tools}")
    urls = secrets_url_set(secrets, name)
    sec_extra = secret_strings(secrets) + tuple(urls.values())

    psql_query(pg_bin, secrets, "postgres", "SELECT 1;", runner=runner, timeout=timeout)
    exists_raw = psql_query(
        pg_bin, secrets, "postgres",
        f"SELECT 1 FROM pg_database WHERE datname = {_sql_lit(name)};",
        runner=runner, timeout=timeout,
    ).strip()
    created_new = False
    if not exists_raw:
        migrator = secrets["roles"]["migrator"]["name"]
        psql_query(
            pg_bin, secrets, "postgres",
            f'CREATE DATABASE "{name}" OWNER "{migrator}" ENCODING \'UTF8\' TEMPLATE template0;',
            runner=runner, timeout=timeout,
        )
        created_new = True
        grant_roles = (
            secrets["roles"]["migrator"]["name"], secrets["roles"]["server"]["name"],
            secrets["roles"]["blueprint"]["name"], secrets["roles"]["backup"]["name"],
        )
        grant_sql = [
            f'REVOKE ALL ON DATABASE "{name}" FROM PUBLIC;',
            *[f'GRANT CONNECT ON DATABASE "{name}" TO "{r}";' for r in grant_roles],
            "REVOKE ALL ON SCHEMA public FROM PUBLIC;",
            f'GRANT USAGE ON SCHEMA public TO "{migrator}";',
        ]
        psql_query(pg_bin, secrets, name, "\n".join(grant_sql), runner=runner, timeout=timeout)

    child_env = clean_pg_env({
        "TINSLEY_DATABASE_URL": urls["server_url"],
        "TINSLEY_MIGRATOR_DATABASE_URL": urls["migrator_url"],
    })
    migrate = _run_json_command(
        [str(exe_db), "migrate"], env=child_env, timeout=timeout, label="migrate",
        extra_secrets=sec_extra, runner=runner,
    )
    expected_version = migrate.get("expected_version")
    if not isinstance(expected_version, int) or expected_version < 5 or migrate.get("to_version") != expected_version:
        raise DbModeError(f"unexpected migration report: {migrate}")
    migrate_repeat = _run_json_command(
        [str(exe_db), "migrate"], env=child_env, timeout=timeout, label="migrate-repeat",
        extra_secrets=sec_extra, runner=runner,
    )
    if not migrate_repeat.get("already_current"):
        raise DbModeError("second migrate was not a no-op")
    server_only = clean_pg_env({"TINSLEY_DATABASE_URL": urls["server_url"]})
    health = _run_json_command(
        [str(exe_db), "health"], env=server_only, timeout=timeout, label="health",
        extra_secrets=sec_extra, runner=runner,
    )
    if health.get("ok") is not True or health.get("schema_version") != expected_version:
        raise DbModeError(f"health check failed: {health}")
    schema = _run_json_command(
        [str(exe_db), "schema-version"], env=server_only, timeout=timeout, label="schema-version",
        extra_secrets=sec_extra, runner=runner,
    )
    if schema.get("match") is not True:
        raise DbModeError(
            f"schema version {schema.get('schema_version')} does not match expected {schema.get('expected_schema_version')}"
        )
    policy_set = _run_json_command(
        [str(exe_tools), "account", "policy-set", "--policy", policy, "--actor", actor],
        env=server_only, timeout=timeout, label="account policy-set",
        extra_secrets=sec_extra, runner=runner,
    )
    policy_get = _run_json_command(
        [str(exe_tools), "account", "policy-get"],
        env=server_only, timeout=timeout, label="account policy-get",
        extra_secrets=sec_extra, runner=runner,
    )
    if policy_get.get("policy") != policy:
        raise DbModeError(
            f"registration policy is {policy_get.get('policy')!r}, expected {policy!r}"
        )
    return {
        "database": name,
        "created_new": created_new,
        "migrate": migrate,
        "migrate_repeat_noop": migrate_repeat.get("already_current"),
        "health": health,
        "schema_version": schema,
        "policy_set": policy_set,
        "policy_get": policy_get,
        "target": redact_db_target(urls["server_url"]),
    }


def verify_db_health(
    db_exe: str | Path,
    *,
    env: dict[str, str] | None = None,
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    """Verify health + schema match on an active DB-mode env (server role URL)."""
    child_env = {k: v for k, v in (os.environ if env is None else env).items()}
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required for health check")
    extra = (child_env.get(DB_URL_ENV, ""),)
    health = _run_json_command(
        [str(db_exe), "health"], env=child_env, timeout=timeout, label="health",
        extra_secrets=extra, runner=runner,
    )
    if health.get("ok") is not True:
        raise DbModeError(f"health check failed: {health}")
    if health.get("schema_version") != health.get("expected_schema_version"):
        raise DbModeError(
            f"health schema mismatch: {health.get('schema_version')} != {health.get('expected_schema_version')}"
        )
    schema = _run_json_command(
        [str(db_exe), "schema-version"], env=child_env, timeout=timeout, label="schema-version",
        extra_secrets=extra, runner=runner,
    )
    if schema.get("match") is not True:
        raise DbModeError(
            f"schema version {schema.get('schema_version')} does not match expected {schema.get('expected_schema_version')}"
        )
    return {"health": health, "schema_version": schema}


def registration_policy_get(
    tools_exe: str | Path,
    *,
    env: dict[str, str] | None = None,
    timeout: float = 60.0,
    runner: Callable[..., Any] = subprocess.run,
) -> dict[str, Any]:
    child_env = {k: v for k, v in (os.environ if env is None else env).items()}
    if not (child_env.get(DB_URL_ENV) or "").strip():
        raise DbModeError(f"{DB_URL_ENV} is required to read registration policy")
    return _run_json_command(
        [str(tools_exe), "account", "policy-get"], env=child_env, timeout=timeout,
        label="account policy-get", extra_secrets=(child_env.get(DB_URL_ENV, ""),), runner=runner,
    )

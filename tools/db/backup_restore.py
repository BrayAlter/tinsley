#!/usr/bin/env python3
"""Verified PostgreSQL logical backup and restore-drill foundation.

Scope and boundaries
--------------------

This tool is *full-database* operational backup/DR foundation for the local
development cluster. It is deliberately separate from account snapshots
(``tools/snapshots/snapshot_v2.py``), which capture per-account JSON save files.
Account snapshots are not a database backup, and a database backup is not an
account snapshot.

What this tool does
-------------------

``backup``
    Runs ``pg_dump --format=custom`` as the read-only backup role (credentials
    from a local secrets JSON file outside the repository, passed only through
    the child process environment) and writes:

    * ``<db>_<utcstamp>.pgdump`` - the custom-format dump
    * ``<db>_<utcstamp>.toc.txt`` - ``pg_restore --list`` TOC (must parse)
    * ``<db>_<utcstamp>.meta.json`` - written LAST, atomically; records dump
      SHA-256, exact size, TOC object count, tool version, source db/port,
      and the read-only source inventory (tables + exact row counts, plus
      schema object counts) at backup time.

``verify``
    Re-checks a backup pair (meta schema, dump size + SHA-256, TOC readable)
    without connecting to any database.

``restore-drill``
    Restores a verified dump into a NEW scratch database whose name must match
    ``tinsley_g2_restore_<suffix>``. It refuses if the scratch database already
    exists, is the source database, or fails the naming policy - it NEVER
    overwrites an existing database. After restore it compares the scratch
    database against the live source database (tables, exact row counts,
    indexes, constraints, sequences, views, functions, and the SQLx migration
    ledger ``_sqlx_migrations`` if present), writes a JSON evidence report,
    and drops the scratch database (verified absent) unless
    ``--keep-on-failure`` is given for a failed drill.

``--dry-run``
    Prints the exact commands/SQL that would run (without passwords) and
    touches nothing. Useful for review and for tests without a live cluster.

Safety properties
-----------------

* Passwords are read from ``--secrets-file`` (JSON with ``roles`` and
  ``database``/``host``/``port``) or environment; they are never printed,
  never written into reports, and are redacted from any captured stderr.
* ``tinsley_dev`` (or any non-scratch database) can never be a restore target:
  the target must match ``^tinsley_g2_restore_[a-z0-9_]{1,40}$`` and must not
  already exist.
* The source database is only ever read (psql SELECT/pg_dump), never modified.
* Backup output never overwrites an existing file.
* RPO/RTO figures are NOT claimed here: no scheduling, retention, off-host
  copy, WAL archiving or measured restore-time objective exists yet. Any
  numbers in the operations doc are provisional targets for future drills.

Exit codes: 0 success/verified; 1 error or failed verification; 2 refusal
(existing target, bad scratch name, checksum mismatch, etc.).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

META_FORMAT = "tinsley-pg-backup-meta"
META_VERSION = 1
TOOL_NAME = "backup_restore.py"
TOOL_VERSION = "1.0.0"
SCRATCH_PREFIX = "tinsley_g2_restore_"
SCRATCH_RE = re.compile(r"^tinsley_g2_restore_[a-z0-9_]{1,40}$")
DB_NAME_RE = re.compile(r"^[A-Za-z0-9_]{1,63}$")
HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
DEFAULT_PG_BIN = Path(
    os.environ.get("TINSLEY_PG_BIN")
    or (Path.home() / "tinsley-dev" / "postgresql" / "pgsql" / "bin")
).expanduser()

# The dev cluster's tinsley_backup role is created NOINHERIT, so membership in
# the predefined pg_read_all_data role is not inherited automatically. Backup
# sessions explicitly activate it with SET ROLE, which works for both pg_dump
# and read-only inventory queries (verified live on PostgreSQL 17.12).
BACKUP_ROLE_PGOPTIONS = "-c role=pg_read_all_data"

# Module-level indirection so unit tests can substitute a fake runner.
_exec = subprocess.run


class BackupError(Exception):
    """Failure (exit 1)."""


class BackupRefusal(BackupError):
    """Policy refusal (exit 2)."""


# ---------------------------------------------------------------------------
# Small helpers
# ---------------------------------------------------------------------------


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def utc_stamp() -> str:
    return datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")


def utc_from_ms(ms: int) -> str:
    sec, milli = divmod(ms, 1000)
    base = datetime.fromtimestamp(sec, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%S")
    return f"{base}.{milli:03d}Z"


def quote_ident(name: str) -> str:
    return '"' + name.replace('"', '""') + '"'


def _strict_json(raw: bytes, label: str):
    def no_dup(pairs):
        out = {}
        for k, v in pairs:
            if k in out:
                raise ValueError(f"{label}: duplicate JSON key {k!r}")
            out[k] = v
        return out

    def no_const(v):
        raise ValueError(f"{label}: non-finite JSON constant {v}")

    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=no_dup, parse_constant=no_const)
    except ValueError as e:
        raise BackupError(f"{label}: invalid JSON: {e}")


def atomic_write_text(target: Path, text: str) -> None:
    tmp = target.with_name(f".{target.name}.tmp_{os.getpid()}")
    try:
        with tmp.open("w", encoding="utf-8", newline="\n") as f:
            f.write(text)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, target)
    except BaseException:
        try:
            if tmp.exists():
                tmp.unlink()
        except OSError:
            pass
        raise


# ---------------------------------------------------------------------------
# Secrets / configuration
# ---------------------------------------------------------------------------


def load_secrets(path: str | Path) -> dict:
    """Load the local secrets JSON. Never log or return printable forms."""
    p = Path(path)
    if not p.is_file():
        raise BackupError(f"secrets file not found: {p}")
    try:
        data = _strict_json(p.read_bytes(), "secrets")
    except BackupError as e:
        raise BackupError(f"cannot read secrets file: {e}")
    if not isinstance(data, dict):
        raise BackupError("secrets file must contain a JSON object")
    roles = data.get("roles")
    if not isinstance(roles, dict):
        raise BackupError("secrets file missing 'roles' object")
    for key in ("superuser", "migrator", "server", "blueprint", "backup"):
        role = roles.get(key)
        if not isinstance(role, dict) or not isinstance(role.get("name"), str) \
                or not isinstance(role.get("password"), str) or not role["name"] \
                or not role["password"]:
            raise BackupError(f"secrets file role '{key}' must have name and password")
    if not isinstance(data.get("database"), str) or not DB_NAME_RE.fullmatch(data["database"]):
        raise BackupError("secrets file 'database' must be a simple database name")
    if not isinstance(data.get("host"), str) or not data["host"]:
        raise BackupError("secrets file 'host' must be a non-empty string")
    port = data.get("port")
    if not isinstance(port, int) or isinstance(port, bool) or not (1 <= port <= 65535):
        raise BackupError("secrets file 'port' must be an integer 1..65535")
    return data


def collect_secrets_strings(obj, out: set[str] | None = None, _sensitive: bool = False) -> set[str]:
    """Every password/token value in the secrets blob (for redaction)."""
    if out is None:
        out = set()
    if isinstance(obj, dict):
        for k, v in obj.items():
            key_sensitive = _sensitive or any(
                t in k.lower() for t in ("password", "token", "secret")
            )
            if isinstance(v, str):
                if key_sensitive and len(v) >= 4:
                    out.add(v)
            else:
                collect_secrets_strings(v, out, key_sensitive)
    elif isinstance(obj, list):
        for v in obj:
            collect_secrets_strings(v, out, _sensitive)
    return out


def redact(text: str, secrets: dict | None) -> str:
    if not text or not secrets:
        return text
    for s in sorted(collect_secrets_strings(secrets), key=len, reverse=True):
        if s in text:
            text = text.replace(s, "***")
    return text


# ---------------------------------------------------------------------------
# Tool resolution and subprocess wrapper
# ---------------------------------------------------------------------------


def resolve_pg_bin(pg_bin: str | None) -> Path | None:
    if pg_bin:
        p = Path(pg_bin)
        if not p.is_dir():
            raise BackupError(f"pg-bin directory does not exist: {p}")
        return p
    env_bin = os.environ.get("TINSLEY_PG_BIN")
    if env_bin:
        p = Path(env_bin)
        if not p.is_dir():
            raise BackupError(f"TINSLEY_PG_BIN does not exist: {p}")
        return p
    if DEFAULT_PG_BIN.is_dir():
        return DEFAULT_PG_BIN
    return None


def resolve_tool(pg_bin: Path | None, name: str) -> str:
    if pg_bin is not None:
        for cand in (pg_bin / f"{name}.exe", pg_bin / name):
            if cand.is_file():
                return str(cand)
        raise BackupError(f"PostgreSQL tool '{name}' not found in {pg_bin}")
    found = shutil.which(name)
    if not found:
        raise BackupError(f"PostgreSQL tool '{name}' not found on PATH")
    return found


def run_tool(
    cmd: list[str],
    *,
    password: str | None = None,
    timeout: int = 600,
    input_text: str | None = None,
    secrets: dict | None = None,
    pgoptions: str | None = None,
) -> subprocess.CompletedProcess:
    """Run a PostgreSQL tool with credentials only in the child environment."""
    env = os.environ.copy()
    env.pop("PGPASSWORD", None)
    env.pop("PGOPTIONS", None)
    if password is not None:
        env["PGPASSWORD"] = password
    if pgoptions:
        env["PGOPTIONS"] = pgoptions
    env["PGCONNECT_TIMEOUT"] = "10"
    env["PGCLIENTENCODING"] = "UTF8"
    try:
        proc = _exec(
            cmd,
            input=input_text,
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
            encoding="utf-8",
            errors="replace",
        )
    except FileNotFoundError as e:
        raise BackupError(f"could not execute {Path(cmd[0]).stem}: {e}")
    except subprocess.TimeoutExpired:
        raise BackupError(f"{Path(cmd[0]).stem} timed out after {timeout}s")
    if proc.returncode != 0:
        msg = (proc.stderr or proc.stdout or "").strip()
        msg = redact(msg, secrets)
        raise BackupError(f"{Path(cmd[0]).stem} failed (exit {proc.returncode}): {msg[:2000]}")
    return proc


# ---------------------------------------------------------------------------
# psql helpers
# ---------------------------------------------------------------------------


def _psql_base(psql: str, host: str, port: int, user: str, db: str) -> list[str]:
    return [
        psql, "-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1",
        "--no-password", "-h", host, "-p", str(port), "-U", user, "-d", db,
    ]


def psql_query(
    psql: str,
    secrets: dict,
    role_key: str,
    db: str,
    sql: str,
    *,
    timeout: int = 120,
) -> str:
    role = secrets["roles"][role_key]
    cmd = _psql_base(psql, secrets["host"], secrets["port"], role["name"], db)
    pgoptions = BACKUP_ROLE_PGOPTIONS if role_key == "backup" else None
    proc = run_tool(
        cmd, password=role["password"], input_text=sql, timeout=timeout,
        secrets=secrets, pgoptions=pgoptions,
    )
    return (proc.stdout or "").strip()


def psql_exec(
    psql: str,
    secrets: dict,
    role_key: str,
    db: str,
    sql: str,
    *,
    timeout: int = 120,
) -> None:
    psql_query(psql, secrets, role_key, db, sql, timeout=timeout)


def database_exists(psql: str, secrets: dict, name: str) -> bool:
    if not DB_NAME_RE.fullmatch(name):
        raise BackupError(f"invalid database name: {name!r}")
    out = psql_query(
        psql, secrets, "superuser", "postgres",
        f"SELECT 1 FROM pg_database WHERE datname = '{name}';",
    )
    return out.strip() == "1"


# ---------------------------------------------------------------------------
# Inventory
# ---------------------------------------------------------------------------

INVENTORY_SQL = """
SELECT line FROM (
  SELECT 'tbl|' || schemaname || '.' || tablename || '|' ||
         (xpath('/row/cnt/text()', query_to_xml(
            format('SELECT count(*) AS cnt FROM %I.%I', schemaname, tablename),
            false, true, '')))[1]::text AS line
    FROM pg_tables
   WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
  UNION ALL
  SELECT 'cnt|indexes|' || count(*) FROM pg_indexes
   WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
  UNION ALL
  SELECT 'cnt|constraints|' || count(*) FROM pg_constraint c
    JOIN pg_namespace n ON n.oid = c.connamespace
   WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
  UNION ALL
  SELECT 'cnt|sequences|' || count(*) FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE c.relkind = 'S' AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  UNION ALL
  SELECT 'cnt|views|' || count(*) FROM pg_views
   WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
  UNION ALL
  SELECT 'cnt|matviews|' || count(*) FROM pg_matviews
   WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
  UNION ALL
  SELECT 'cnt|functions|' || count(*) FROM pg_proc p
    JOIN pg_namespace n ON n.oid = p.pronamespace
   WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
) s
ORDER BY line;
"""

LEDGER_SQL = """
SELECT 'mig|' || version || '|' || description || '|' || success
  FROM public._sqlx_migrations
 ORDER BY version;
"""


def parse_inventory(stdout: str) -> dict:
    tables: dict[str, int] = {}
    counts: dict[str, int] = {}
    for raw in stdout.splitlines():
        line = raw.strip()
        if not line:
            continue
        parts = line.split("|")
        if parts[0] == "tbl" and len(parts) >= 3:
            name = "|".join(parts[1:-1])
            tables[name] = int(parts[-1])
        elif parts[0] == "cnt" and len(parts) == 3:
            counts[parts[1]] = int(parts[2])
        else:
            raise BackupError(f"unparseable inventory line: {line!r}")
    return {
        "tables": dict(sorted(tables.items())),
        "indexes": counts.get("indexes", 0),
        "constraints": counts.get("constraints", 0),
        "sequences": counts.get("sequences", 0),
        "views": counts.get("views", 0),
        "matviews": counts.get("matviews", 0),
        "functions": counts.get("functions", 0),
        "migration_ledger": None,
    }


def parse_ledger(stdout: str) -> list[dict]:
    rows = []
    for raw in stdout.splitlines():
        line = raw.strip()
        if not line:
            continue
        parts = line.split("|")
        if len(parts) < 4 or parts[0] != "mig":
            raise BackupError(f"unparseable migration ledger line: {line!r}")
        rows.append(
            {
                "version": int(parts[1]),
                "description": "|".join(parts[2:-1]),
                "success": parts[-1] in ("t", "true", "True", "1"),
            }
        )
    return rows


def db_inventory(psql: str, secrets: dict, role_key: str, db: str) -> dict:
    inv = parse_inventory(psql_query(psql, secrets, role_key, db, INVENTORY_SQL, timeout=300))
    if "public._sqlx_migrations" in inv["tables"]:
        inv["migration_ledger"] = parse_ledger(
            psql_query(psql, secrets, role_key, db, LEDGER_SQL, timeout=120)
        )
    return inv


def compare_inventories(source: dict, restored: dict) -> list[str]:
    diffs: list[str] = []
    s_tables, r_tables = source.get("tables", {}), restored.get("tables", {})
    for name in sorted(set(s_tables) - set(r_tables)):
        diffs.append(f"missing table in restored db: {name}")
    for name in sorted(set(r_tables) - set(s_tables)):
        diffs.append(f"unexpected table in restored db: {name}")
    for name in sorted(set(s_tables) & set(r_tables)):
        if s_tables[name] != r_tables[name]:
            diffs.append(
                f"row count mismatch for {name}: source {s_tables[name]} != restored {r_tables[name]}"
            )
    for key in ("indexes", "constraints", "sequences", "views", "matviews", "functions"):
        if source.get(key) != restored.get(key):
            diffs.append(f"{key} count mismatch: source {source.get(key)} != restored {restored.get(key)}")
    s_ledger = source.get("migration_ledger")
    r_ledger = restored.get("migration_ledger")
    if s_ledger != r_ledger:
        diffs.append("migration ledger mismatch (_sqlx_migrations)")
    return diffs


# ---------------------------------------------------------------------------
# Backup
# ---------------------------------------------------------------------------


def _toc_object_count(toc_text: str) -> int:
    n = 0
    for line in toc_text.splitlines():
        s = line.strip()
        if not s or s.startswith(";"):
            continue
        n += 1
    return n


def backup_database(
    secrets_path: str | Path,
    backup_dir: str | Path,
    *,
    source_db: str | None = None,
    pg_bin: str | None = None,
    label: str = "",
    dry_run: bool = False,
) -> dict:
    """Create a verified logical backup (custom format) + meta. Never overwrites."""
    secrets = load_secrets(secrets_path)
    role = secrets["roles"]["backup"]
    host, port = secrets["host"], secrets["port"]
    src = source_db or secrets["database"]
    if not DB_NAME_RE.fullmatch(src):
        raise BackupError(f"invalid source database name: {src!r}")
    bdir = Path(backup_dir)
    bin_dir = resolve_pg_bin(pg_bin)
    pg_dump = resolve_tool(bin_dir, "pg_dump")
    pg_restore = resolve_tool(bin_dir, "pg_restore")
    psql = resolve_tool(bin_dir, "psql")

    stamp = utc_stamp()
    stem = f"{src}_{stamp}" + (f"_{label}" if label else "")
    stem = re.sub(r"[^A-Za-z0-9_.-]", "_", stem)
    dump_path = bdir / f"{stem}.pgdump"
    toc_path = bdir / f"{stem}.toc.txt"
    meta_path = bdir / f"{stem}.meta.json"
    for p in (dump_path, toc_path, meta_path):
        if p.exists():
            raise BackupRefusal(f"backup output already exists (refusing to overwrite): {p}")

    dump_cmd = [
        pg_dump, "--format=custom", "--compress=9", "--no-password",
        "--lock-wait-timeout=15000",
        "-h", host, "-p", str(port), "-U", role["name"], "-d", src,
        "-f", str(dump_path),
    ]
    if dry_run:
        return {
            "dry_run": True,
            "source_db": src,
            "backup_dir": str(bdir),
            "dump_file": str(dump_path),
            "toc_file": str(toc_path),
            "meta_file": str(meta_path),
            "pg_dump_command": dump_cmd,
            "pg_dump_version_command": [pg_dump, "--version"],
            "env_password_var": "PGPASSWORD",
        }

    if not bdir.exists():
        bdir.mkdir(parents=True, exist_ok=False)
    elif not bdir.is_dir():
        raise BackupError(f"backup directory is not a directory: {bdir}")

    # Connectivity / role check before dumping (read-only).
    psql_query(psql, secrets, "backup", src, "SELECT 1;")

    try:
        run_tool(
            dump_cmd, password=role["password"], timeout=1800, secrets=secrets,
            pgoptions=BACKUP_ROLE_PGOPTIONS,
        )
        if not dump_path.is_file() or dump_path.stat().st_size <= 0:
            raise BackupError("pg_dump produced no output file")
        toc_proc = run_tool(
            [pg_restore, "--list", str(dump_path)],
            timeout=120, secrets=secrets,
        )
        toc_text = toc_proc.stdout or ""
        toc_count = _toc_object_count(toc_text)
        if toc_count <= 0:
            raise BackupError("pg_restore --list reported no objects; dump is not a valid custom-format archive")
        atomic_write_text(toc_path, toc_text)
        version_proc = run_tool([pg_dump, "--version"], timeout=30, secrets=secrets)
        inventory = db_inventory(psql, secrets, "backup", src)
        digest = sha256_file(dump_path)
        size = dump_path.stat().st_size
        created_ms = int(time.time() * 1000)
        meta = {
            "format": META_FORMAT,
            "meta_version": META_VERSION,
            "tool": {"name": TOOL_NAME, "version": TOOL_VERSION},
            "created_at_ms": created_ms,
            "created_at_utc": utc_from_ms(created_ms),
            "source_db": src,
            "host": host,
            "port": port,
            "role_used": role["name"],
            "pg_dump_version": (version_proc.stdout or "").strip(),
            "dump_format": "custom",
            "compress": 9,
            "dump": {"file": dump_path.name, "sha256": digest, "size_bytes": size},
            "toc": {"file": toc_path.name, "object_count": toc_count},
            "source_inventory_at_backup": inventory,
            "label": label,
            "note": "Full PostgreSQL logical backup; separate from account snapshots (v2).",
        }
        # Meta is written LAST and atomically: it is the commit marker.
        atomic_write_text(meta_path, json.dumps(meta, indent=2, sort_keys=True) + "\n")
    except BaseException:
        for p in (dump_path, toc_path, meta_path):
            try:
                if p.exists():
                    p.unlink()
            except OSError:
                pass
        raise
    return meta


# ---------------------------------------------------------------------------
# Backup verification
# ---------------------------------------------------------------------------


def validate_meta(meta) -> list[str]:
    errors: list[str] = []
    if not isinstance(meta, dict):
        return ["meta is not a JSON object"]
    required = {
        "format", "meta_version", "tool", "created_at_ms", "created_at_utc",
        "source_db", "host", "port", "role_used", "pg_dump_version",
        "dump_format", "compress", "dump", "toc", "source_inventory_at_backup",
        "label", "note",
    }
    missing = sorted(required - set(meta))
    extra = sorted(set(meta) - required)
    if missing:
        errors.append(f"meta missing keys: {', '.join(missing)}")
    if extra:
        errors.append(f"meta unexpected keys: {', '.join(extra)}")
    if meta.get("format") != META_FORMAT:
        errors.append(f"meta format must be {META_FORMAT!r}")
    if meta.get("meta_version") != META_VERSION or isinstance(meta.get("meta_version"), bool):
        errors.append(f"meta_version must be {META_VERSION}")
    if not isinstance(meta.get("created_at_ms"), int) or isinstance(meta.get("created_at_ms"), bool) \
            or meta.get("created_at_ms", 0) <= 0:
        errors.append("meta created_at_ms must be a positive integer")
    elif meta.get("created_at_utc") != utc_from_ms(meta["created_at_ms"]):
        errors.append("meta created_at_utc does not match created_at_ms")
    if not isinstance(meta.get("source_db"), str) or not DB_NAME_RE.fullmatch(meta.get("source_db", "")):
        errors.append("meta source_db invalid")
    if meta.get("dump_format") != "custom":
        errors.append("meta dump_format must be 'custom'")
    if not isinstance(meta.get("compress"), int) or isinstance(meta.get("compress"), bool) \
            or not (0 <= meta.get("compress", -1) <= 9):
        errors.append("meta compress must be 0..9")
    dump = meta.get("dump")
    if not isinstance(dump, dict):
        errors.append("meta dump must be an object")
    else:
        if not isinstance(dump.get("file"), str) or not dump["file"] or "/" in dump["file"] \
                or "\\" in dump["file"] or ".." in dump["file"]:
            errors.append("meta dump.file invalid")
        if not isinstance(dump.get("sha256"), str) or not HEX64_RE.fullmatch(dump.get("sha256", "")):
            errors.append("meta dump.sha256 invalid")
        if not isinstance(dump.get("size_bytes"), int) or isinstance(dump.get("size_bytes"), bool) \
                or dump.get("size_bytes", 0) <= 0:
            errors.append("meta dump.size_bytes must be a positive integer")
    toc = meta.get("toc")
    if not isinstance(toc, dict):
        errors.append("meta toc must be an object")
    else:
        if not isinstance(toc.get("file"), str) or not toc["file"] or "/" in toc["file"] \
                or "\\" in toc["file"] or ".." in toc["file"]:
            errors.append("meta toc.file invalid")
        if not isinstance(toc.get("object_count"), int) or isinstance(toc.get("object_count"), bool) \
                or toc.get("object_count", 0) <= 0:
            errors.append("meta toc.object_count must be a positive integer")
    inv = meta.get("source_inventory_at_backup")
    if not isinstance(inv, dict) or not isinstance(inv.get("tables"), dict):
        errors.append("meta source_inventory_at_backup invalid")
    if not isinstance(meta.get("label"), str) or len(meta.get("label", "")) > 64:
        errors.append("meta label invalid")
    if not isinstance(meta.get("note"), str):
        errors.append("meta note must be a string")
    return errors


def load_and_verify_backup(
    backup_file: str | Path,
    meta_file: str | Path,
    *,
    pg_bin: str | None = None,
) -> dict:
    """Verify meta schema, dump SHA-256/size, and TOC readability (no DB)."""
    dump_path = Path(backup_file)
    meta_path = Path(meta_file)
    if not meta_path.is_file():
        raise BackupError(f"meta file not found: {meta_path}")
    meta = _strict_json(meta_path.read_bytes(), "meta")
    errors = validate_meta(meta)
    if errors:
        raise BackupRefusal("backup meta invalid: " + "; ".join(errors))
    if not dump_path.is_file():
        raise BackupError(f"dump file not found: {dump_path}")
    if dump_path.name != meta["dump"]["file"]:
        raise BackupRefusal(
            f"dump filename {dump_path.name!r} does not match meta dump.file {meta['dump']['file']!r}"
        )
    size = dump_path.stat().st_size
    if size != meta["dump"]["size_bytes"]:
        raise BackupRefusal(
            f"dump size mismatch: meta {meta['dump']['size_bytes']} actual {size}"
        )
    digest = sha256_file(dump_path)
    if digest != meta["dump"]["sha256"]:
        raise BackupRefusal(
            f"dump sha256 mismatch: meta {meta['dump']['sha256']} actual {digest}"
        )
    bin_dir = resolve_pg_bin(pg_bin)
    pg_restore = resolve_tool(bin_dir, "pg_restore")
    toc_proc = run_tool([pg_restore, "--list", str(dump_path)], timeout=120)
    toc_count = _toc_object_count(toc_proc.stdout or "")
    if toc_count != meta["toc"]["object_count"]:
        raise BackupRefusal(
            f"TOC object count mismatch: meta {meta['toc']['object_count']} actual {toc_count}"
        )
    toc_path = meta_path.parent / meta["toc"]["file"]
    if not toc_path.is_file():
        raise BackupError(f"TOC file missing: {toc_path}")
    return {
        "verified": True,
        "meta": meta,
        "dump_path": str(dump_path),
        "dump_sha256": digest,
        "dump_size_bytes": size,
        "toc_object_count": toc_count,
        "toc_path": str(toc_path),
    }


# ---------------------------------------------------------------------------
# Restore drill
# ---------------------------------------------------------------------------


def validate_scratch_name(name: str, source_db: str) -> list[str]:
    errors = []
    if not isinstance(name, str) or not SCRATCH_RE.fullmatch(name):
        errors.append(
            f"scratch database name must match {SCRATCH_RE.pattern!r} (got {name!r})"
        )
    if name == source_db:
        errors.append("scratch database must not equal source_db")
    if name in ("tinsley_dev", "postgres", "template0", "template1"):
        errors.append(f"scratch database must not be reserved name {name!r}")
    if name == SCRATCH_PREFIX:
        errors.append("scratch database needs a non-empty suffix")
    return errors


def restore_drill(
    secrets_path: str | Path,
    backup_file: str | Path,
    meta_file: str | Path,
    *,
    scratch_db: str | None = None,
    pg_bin: str | None = None,
    report_dir: str | Path | None = None,
    keep_on_failure: bool = False,
    dry_run: bool = False,
) -> dict:
    """Restore a verified dump into a NEW scratch DB, verify, and drop it."""
    secrets = load_secrets(secrets_path)
    backup_file = Path(backup_file)
    meta_file = Path(meta_file)
    if not meta_file.is_file():
        raise BackupError(f"meta file not found: {meta_file}")
    meta = _strict_json(meta_file.read_bytes(), "meta")
    errors = validate_meta(meta)
    if errors:
        raise BackupRefusal("backup meta invalid: " + "; ".join(errors))
    source_db = meta["source_db"]
    scratch = scratch_db or (SCRATCH_PREFIX + datetime.now(timezone.utc).strftime("%Y%m%d_%H%M%S"))
    name_errors = validate_scratch_name(scratch, source_db)
    if name_errors:
        raise BackupRefusal("; ".join(name_errors))
    bin_dir = resolve_pg_bin(pg_bin)
    psql = resolve_tool(bin_dir, "psql")
    pg_restore = resolve_tool(bin_dir, "pg_restore")
    su = secrets["roles"]["superuser"]
    migrator = secrets["roles"]["migrator"]

    # Verify the dump BEFORE any database-side action.
    verified = load_and_verify_backup(backup_file, meta_file, pg_bin=pg_bin)

    create_sql = (
        f"CREATE DATABASE {quote_ident(scratch)} OWNER {quote_ident(migrator['name'])} "
        "ENCODING 'UTF8' TEMPLATE template0;"
    )
    restore_cmd = [
        pg_restore, "--no-password", "--exit-on-error", "--single-transaction",
        "-h", secrets["host"], "-p", str(secrets["port"]),
        "-U", su["name"], "-d", scratch, str(backup_file),
    ]
    drop_sql = f"DROP DATABASE IF EXISTS {quote_ident(scratch)};"

    if dry_run:
        return {
            "dry_run": True,
            "source_db": source_db,
            "scratch_db": scratch,
            "verify": {k: verified[k] for k in ("dump_sha256", "dump_size_bytes", "toc_object_count")},
            "steps": [
                f"SELECT 1 FROM pg_database WHERE datname = '{scratch}';",
                create_sql,
                " ".join(restore_cmd[:-1]) + f" {'<dump>'}",
                "inventory(scratch) == inventory(source)",
                drop_sql,
                f"SELECT 1 FROM pg_database WHERE datname = '{scratch}';",
            ],
            "env_password_var": "PGPASSWORD",
            "report_path": str(
                (Path(report_dir) if report_dir else meta_file.parent) / f"{scratch}_restore_drill.json"
            ),
        }

    # Refuse before creating anything if the scratch database already exists.
    if database_exists(psql, secrets, scratch):
        raise BackupRefusal(f"scratch database already exists (refusing to overwrite): {scratch}")

    report: dict = {
        "format": "tinsley-pg-restore-drill",
        "report_version": 1,
        "tool": {"name": TOOL_NAME, "version": TOOL_VERSION},
        "started_at_ms": int(time.time() * 1000),
        "started_at_utc": utc_from_ms(int(time.time() * 1000)),
        "source_db": source_db,
        "scratch_db": scratch,
        "backup_file": backup_file.name,
        "backup_sha256": verified["dump_sha256"],
        "backup_size_bytes": verified["dump_size_bytes"],
        "toc_object_count": verified["toc_object_count"],
        "created_scratch_db": False,
        "scratch_dropped": False,
        "scratch_exists_after": None,
        "verification": None,
        "verification_diffs": [],
        "status": "FAILED",
        "error": None,
    }
    created = False
    ok = False
    try:
        psql_exec(psql, secrets, "superuser", "postgres", create_sql)
        created = True
        report["created_scratch_db"] = True
        t0 = time.time()
        run_tool(restore_cmd, password=su["password"], timeout=1800, secrets=secrets)
        report["restore_elapsed_ms"] = int((time.time() - t0) * 1000)
        source_inv = db_inventory(psql, secrets, "backup", source_db)
        scratch_inv = db_inventory(psql, secrets, "superuser", scratch)
        diffs = compare_inventories(source_inv, scratch_inv)
        report["verification"] = {
            "source": source_inv,
            "restored": scratch_inv,
            "table_count_source": len(source_inv["tables"]),
            "table_count_restored": len(scratch_inv["tables"]),
            "row_count_total_source": sum(source_inv["tables"].values()),
            "row_count_total_restored": sum(scratch_inv["tables"].values()),
            "migration_ledger_source": source_inv.get("migration_ledger"),
            "migration_ledger_restored": scratch_inv.get("migration_ledger"),
            "inventory_matches": not diffs,
        }
        report["verification_diffs"] = diffs
        ok = not diffs
    except BackupError as e:
        report["error"] = redact(str(e), secrets)
    finally:
        drop_error = None
        if created and not (keep_on_failure and not ok):
            try:
                psql_exec(psql, secrets, "superuser", "postgres", drop_sql)
            except BackupError as e:
                drop_error = redact(str(e), secrets)
            try:
                exists = database_exists(psql, secrets, scratch)
                report["scratch_exists_after"] = exists
                report["scratch_dropped"] = not exists
            except BackupError as e:
                drop_error = drop_error or redact(str(e), secrets)
            if drop_error:
                report["error"] = (report["error"] + "; " if report["error"] else "") + \
                    f"drop/verify scratch failed: {drop_error}"
        elif created and keep_on_failure and not ok:
            report["scratch_exists_after"] = True

    report["finished_at_ms"] = int(time.time() * 1000)
    report["finished_at_utc"] = utc_from_ms(report["finished_at_ms"])
    if ok and created and report["scratch_dropped"] and not report["error"]:
        report["status"] = "PASS"
    elif ok and created and not report["scratch_dropped"]:
        report["status"] = "FAILED"
        report["error"] = report["error"] or "scratch database was not dropped"
    else:
        report["status"] = "FAILED"

    out_dir = Path(report_dir) if report_dir else meta_file.parent
    out_dir.mkdir(parents=True, exist_ok=True)
    report_path = out_dir / f"{scratch}_restore_drill.json"
    atomic_write_text(report_path, json.dumps(report, indent=2, sort_keys=True) + "\n")
    report["report_path"] = str(report_path)

    if report["status"] != "PASS":
        raise BackupError(
            f"restore drill FAILED: {report['error'] or 'verification mismatch: ' + '; '.join(report['verification_diffs'])} "
            f"(scratch_dropped={report['scratch_dropped']}; report={report_path})"
        )
    return report


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _print_json(obj) -> None:
    print(json.dumps(obj, indent=2, sort_keys=True))


def cmd_backup(args) -> int:
    try:
        meta = backup_database(
            args.secrets_file, args.backup_dir, source_db=args.source_db,
            pg_bin=args.pg_bin, label=args.label, dry_run=args.dry_run,
        )
    except BackupError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2 if isinstance(e, BackupRefusal) else 1
    if args.json or args.dry_run:
        _print_json(meta)
    else:
        print(f"backup committed: {meta['dump']['file']} ({meta['dump']['size_bytes']} bytes, "
              f"sha256 {meta['dump']['sha256'][:16]}...)")
        print(f"source db: {meta['source_db']}  tables: {len(meta['source_inventory_at_backup']['tables'])}  "
              f"toc objects: {meta['toc']['object_count']}")
    return 0


def cmd_verify(args) -> int:
    try:
        res = load_and_verify_backup(args.backup_file, args.meta, pg_bin=args.pg_bin)
    except BackupError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2 if isinstance(e, BackupRefusal) else 1
    if args.json:
        _print_json({k: v for k, v in res.items() if k != "meta"} | {"source_db": res["meta"]["source_db"]})
    else:
        print(f"VERIFIED: {res['dump_path']} sha256={res['dump_sha256']} "
              f"bytes={res['dump_size_bytes']} toc_objects={res['toc_object_count']} "
              f"source_db={res['meta']['source_db']}")
    return 0


def cmd_restore_drill(args) -> int:
    try:
        report = restore_drill(
            args.secrets_file, args.backup_file, args.meta,
            scratch_db=args.scratch_db, pg_bin=args.pg_bin,
            report_dir=args.report_dir, keep_on_failure=args.keep_on_failure,
            dry_run=args.dry_run,
        )
    except BackupError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2 if isinstance(e, BackupRefusal) else 1
    if args.json or args.dry_run:
        _print_json(report)
    else:
        v = report.get("verification") or {}
        print(f"restore drill {report['status']}: {report['source_db']} -> {report['scratch_db']}")
        if v:
            print(f"  tables: source {v['table_count_source']} / restored {v['table_count_restored']}")
            print(f"  rows:   source {v['row_count_total_source']} / restored {v['row_count_total_restored']}")
            print(f"  inventory_matches={v['inventory_matches']}")
        print(f"  scratch_dropped={report['scratch_dropped']} scratch_exists_after={report['scratch_exists_after']}")
        print(f"  report: {report['report_path']}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(
        prog="backup_restore.py",
        description="Verified PostgreSQL logical backup + restore drill (never overwrites databases).",
    )
    sub = ap.add_subparsers(dest="command", required=True)

    b = sub.add_parser("backup", help="pg_dump custom-format backup + meta/checksums")
    b.add_argument("--secrets-file", required=True)
    b.add_argument("--backup-dir", required=True)
    b.add_argument("--source-db", default=None, help="default: secrets file 'database'")
    b.add_argument("--pg-bin", default=None)
    b.add_argument("--label", default="")
    b.add_argument("--dry-run", action="store_true")
    b.add_argument("--json", action="store_true")
    b.set_defaults(func=cmd_backup)

    v = sub.add_parser("verify", help="verify backup meta, checksum, size and TOC (no DB)")
    v.add_argument("--backup-file", required=True)
    v.add_argument("--meta", required=True)
    v.add_argument("--pg-bin", default=None)
    v.add_argument("--json", action="store_true")
    v.set_defaults(func=cmd_verify)

    r = sub.add_parser("restore-drill", help="restore into a NEW scratch db, verify, drop")
    r.add_argument("--secrets-file", required=True)
    r.add_argument("--backup-file", required=True)
    r.add_argument("--meta", required=True)
    r.add_argument("--scratch-db", default=None,
                   help="must match tinsley_g2_restore_*; default tinsley_g2_restore_<utcstamp>")
    r.add_argument("--pg-bin", default=None)
    r.add_argument("--report-dir", default=None)
    r.add_argument("--keep-on-failure", action="store_true")
    r.add_argument("--dry-run", action="store_true")
    r.add_argument("--json", action="store_true")
    r.set_defaults(func=cmd_restore_drill)
    return ap


def main(argv=None) -> int:
    args = build_parser().parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())

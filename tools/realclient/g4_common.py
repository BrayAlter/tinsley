#!/usr/bin/env python3
"""Shared helpers for the G4 real-client acceptance tooling.

Everything here is local-only: the isolated runtime lives outside the
repository under ``$HOME/tinsley-dev/g4-realclient`` and database credentials
are read from the local secrets file at call time. Secret values are never
printed, logged or written into evidence files.
"""
from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import socket
import stat
import subprocess
import sys
import urllib.parse
from datetime import datetime, timezone
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CAPTURE_DIR = REPO / "tools" / "capture"
HOME = Path.home()
DEV_DIR = Path(os.environ.get("TINSLEY_DEV_DIR") or (HOME / "tinsley-dev")).expanduser()
DEFAULT_ROOT = DEV_DIR / "g4-realclient"
DEFAULT_EVIDENCE = DEV_DIR / "g4-evidence" / "realclient"
DEFAULT_SECRETS = DEV_DIR / "secrets" / "dev-secrets.json"
PG_BIN = DEV_DIR / "postgresql" / "pgsql" / "bin"
PSQL = PG_BIN / "psql.exe"

# Machine-local, untracked configuration outside the repository. Optional
# environment overrides keep tests synthetic and allow non-default layouts.
LOCAL_CONFIG_ENV = "TINSLEY_REALCLIENT_LOCAL_CONFIG"
LOCAL_CONFIG_NAME = "realclient-local.json"
DEFAULT_LOCAL_CONFIG = DEV_DIR / LOCAL_CONFIG_NAME
PS_SAVED_ENV = "TINSLEY_PS_SAVED_DIR"
OFFICIAL_SAVED_ENV = "TINSLEY_OFFICIAL_SAVED_DIR"
PROTECTED_ACCOUNT_IDS_ENV = "TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS"
# Authoritative server-side protected-account gate (tinsley-store reads this
# from the server process environment; same UUID list as Blueprint).
SERVER_PROTECTED_ACCOUNT_IDS_ENV = "TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS"

# Dedicated disposable database for real-client acceptance. Never tinsley_dev
# and never any production database.
G4_DATABASE = "tinsley_g4_client"
G4_DB_PREFIX = "tinsley_g4_"

# Client install locations are machine-local configuration, not tracked
# defaults. Resolve them through PS_SAVED_ENV / OFFICIAL_SAVED_ENV or the
# trusted local config file (ps_saved_dir / official_saved_dir). The official
# Saved directory must never be used as a source, target or TINSLEY_SAVED_DIR
# value; callers fail closed when the locations are not configured.

# Default ports. ps_http is baked into the patched client BaseVersion.ini and
# the recorder port is advertised to the client through server_info; the other
# ports are internal to the G4 stack. Overlapping ports are re-picked in
# choose_ports() except ps_http (refused: the client would not find the HTTP
# bootstrap endpoint).
DEFAULT_PORTS = {
    "ps_http": 8080,
    "recorder": 40000,
    "ps_gate": 41000,
    "recorder_http": 18080,
    "account_api": 18101,
}
PORT_FALLBACKS = {
    "recorder": list(range(40000, 40020)) + list(range(41200, 41220)),
    "ps_gate": list(range(41000, 41020)) + list(range(41220, 41240)),
    "recorder_http": list(range(18080, 18090)) + list(range(18180, 18190)),
    "account_api": list(range(18101, 18110)) + list(range(18190, 18200)),
}

TOOL_NAMES = ("tinsley-server.exe", "tinsley-blueprint.exe", "tinsley-tools.exe")
BINARY_DIR_CANDIDATES = ("target/release", "target/debug")
REQUIRED_SECRET_ROLES = ("superuser", "migrator", "server", "blueprint", "backup")

BUNDLE_SCHEMA = 1


class SafetyError(RuntimeError):
    """A refusal to act outside the isolated G4 real-client boundary."""


def iso_utc() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def stamp_utc() -> str:
    return datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")


def sha256_file(path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def write_json(path, doc, *, root=None, allowed_roots=(), what="output path") -> None:
    p = Path(path)
    if root is not None:
        p = validate_workspace_path(p, root, allowed_roots=allowed_roots, what=what)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(doc, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


# ---------------------------------------------------------------------------
# secrets (read-only, never printed)
# ---------------------------------------------------------------------------

def load_secrets(path=DEFAULT_SECRETS) -> dict:
    p = Path(path)
    if not p.is_file():
        raise SafetyError(f"secrets file missing: {p}")
    doc = read_json(p)
    roles = doc.get("roles") or {}
    missing = [k for k in REQUIRED_SECRET_ROLES if k not in roles or not roles[k].get("name") or not roles[k].get("password")]
    if missing:
        raise SafetyError(f"secrets file missing role entries: {missing}")
    if not doc.get("host") or not isinstance(doc.get("port"), int):
        raise SafetyError("secrets file missing host/port")
    return doc


def secret_values(secrets: dict, extra=()) -> list[str]:
    """All secret strings that must never appear in output/evidence."""
    vals = []
    secrets = secrets or {}
    for role in (secrets.get("roles") or {}).values():
        for key in ("password",):
            v = role.get(key)
            if isinstance(v, str) and v:
                vals.append(v)
    for v in (secrets.get("service_tokens") or {}).values():
        if isinstance(v, str) and v:
            vals.append(v)
    for v in extra:
        if isinstance(v, str) and v:
            vals.append(v)
    # Longest first so partial prefixes cannot survive a replace.
    return sorted(set(vals), key=len, reverse=True)


def secret_variants(secrets: dict, extra=()) -> list[str]:
    """Secret encodings that could show up in captures: raw, URL-quoted, hex, base64."""
    out = set()
    for val in secret_values(secrets, extra):
        out.add(val)
        quoted = urllib.parse.quote(val, safe="")
        if quoted != val:
            out.add(quoted)
        raw = val.encode("utf-8")
        out.add(raw.hex())
        b64 = base64.b64encode(raw).decode("ascii")
        out.add(b64)
        out.add(b64.rstrip("="))
    return sorted((v for v in out if len(v) >= 4), key=len, reverse=True)


def redact(text: str, secrets: dict, extra=()) -> str:
    out = str(text or "")
    for val in secret_values(secrets or {}, extra):
        if val and val in out:
            out = out.replace(val, "***")
    return out


def redact_variants(text: str, secrets: dict, extra=()) -> tuple[str, int]:
    """Replace every secret encoding (raw/url/hex/base64). Returns (text, hits)."""
    out = str(text or "")
    hits = 0
    for val in secret_variants(secrets or {}, extra):
        if val in out:
            hits += out.count(val)
            out = out.replace(val, "***")
    return out, hits


def scrub_file(path, secrets: dict, extra=()) -> int:
    """Rewrite a copy of a capture/log file with every secret encoding replaced.

    Returns the number of replacements made. The file is only written when a
    secret was found, so captured frames without secrets stay byte-identical.
    """
    p = Path(path)
    try:
        text = p.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return 0
    cleaned, hits = redact_variants(text, secrets, extra)
    if hits:
        p.write_text(cleaned, encoding="utf-8", newline="\n")
    return hits


def scan_file_for_secrets(path, secrets: dict, extra=()) -> bool:
    try:
        text = Path(path).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return False
    return any(v in text for v in secret_variants(secrets or {}, extra))


def role_url(secrets: dict, role_key: str, database: str = G4_DATABASE) -> str:
    validate_database_name(database, secrets)
    role = secrets["roles"][role_key]
    pw = urllib.parse.quote(role["password"], safe="")
    host = secrets["host"]
    port = secrets["port"]
    return f"postgresql://{role['name']}:{pw}@{host}:{port}/{database}?sslmode=disable"


def clean_env(extra: dict | None = None) -> dict:
    """Parent environment with every TINSLEY_* variable removed."""
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TINSLEY_")}
    for k, v in (extra or {}).items():
        if v is not None:
            env[k] = str(v)
    return env


# ---------------------------------------------------------------------------
# PostgreSQL helpers (psql, no URL on the command line)
# ---------------------------------------------------------------------------

def psql(secrets: dict, role_key: str, database: str, sql: str, timeout: int = 40):
    role = secrets["roles"][role_key]
    env = clean_env({"PGPASSWORD": role["password"], "PGOPTIONS": "-c client_min_messages=warning"})
    cmd = [
        str(PSQL), "-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1",
        "-h", str(secrets["host"]), "-p", str(secrets["port"]),
        "-U", role["name"], "-d", database, "-c", sql,
    ]
    return subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=timeout)


def psql_value(secrets: dict, role_key: str, database: str, sql: str) -> str:
    r = psql(secrets, role_key, database, sql)
    if r.returncode != 0:
        raise RuntimeError(redact((r.stderr or r.stdout or "").strip()[:400], secrets))
    return r.stdout.strip()


def psql_json(secrets: dict, role_key: str, database: str, sql: str):
    raw = psql_value(secrets, role_key, database, sql)
    return json.loads(raw) if raw else None


# ---------------------------------------------------------------------------
# ports / processes
# ---------------------------------------------------------------------------

def port_in_use(port: int) -> bool:
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.settimeout(0.35)
    try:
        rc = s.connect_ex(("127.0.0.1", int(port)))
        if rc == 0:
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


def listen_map(port: int) -> dict:
    """(pid, process name) for a loopback TCP listener, best effort."""
    try:
        out = subprocess.run(["netstat", "-ano"], capture_output=True, text=True, timeout=20).stdout
    except Exception:
        out = ""
    pids = set()
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 5 and parts[0].upper() == "TCP" and parts[3].upper() == "LISTENING":
            local = parts[1]
            if local.rsplit(":", 1)[-1] == str(port) and local.startswith(("127.0.0.1:", "[::1]:", "0.0.0.0:")):
                if parts[4].isdigit():
                    pids.add(int(parts[4]))
    if not pids:
        return {}
    try:
        rows = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True, timeout=20).stdout
        names = {}
        for row in rows.splitlines():
            cells = [c.strip('"') for c in row.split('","')]
            if len(cells) >= 2 and cells[1].isdigit():
                names[int(cells[1])] = cells[0]
    except Exception:
        names = {}
    return {pid: names.get(pid, "?") for pid in sorted(pids)}


def choose_ports(preferred: dict | None = None, fixed=("ps_http",)):
    """Pick free loopback ports, keeping client-fixed ones unless impossible."""
    wanted = dict(DEFAULT_PORTS)
    if preferred:
        wanted.update({k: int(v) for k, v in preferred.items() if k in wanted})
    chosen = {}
    notes = []
    blockers = []
    for key in ("ps_http", "recorder", "ps_gate", "recorder_http", "account_api"):
        port = wanted[key]
        if not port_in_use(port):
            chosen[key] = port
            continue
        busy = listen_map(port)
        if key in fixed:
            blockers.append(
                f"port {port} for {key} is in use by {busy or 'unknown process'}; the patched client expects it"
            )
            chosen[key] = port
            continue
        alt = None
        for cand in PORT_FALLBACKS.get(key, []):
            if cand != port and not port_in_use(cand):
                alt = cand
                break
        if alt is None:
            blockers.append(f"no free fallback port for {key} (preferred {port} in use by {busy or 'unknown'})")
            chosen[key] = port
        else:
            chosen[key] = alt
            notes.append(f"{key}: preferred {port} busy ({busy or 'unknown'}); using {alt}")
    return chosen, notes, blockers


def pid_image(pid: int):
    """Executable path of a live PID, or None."""
    sys.path.insert(0, str(CAPTURE_DIR))
    try:
        import acceptance_env
        return acceptance_env.process_executable(int(pid))
    except Exception:
        return None
    finally:
        try:
            sys.path.remove(str(CAPTURE_DIR))
        except ValueError:
            pass


def pid_alive(pid: int) -> bool:
    return pid_image(pid) is not None


# ---------------------------------------------------------------------------
# path safety (canonical paths, symlinks/junctions/aliases, protected roots)
# ---------------------------------------------------------------------------

def _path_text(path) -> str:
    if isinstance(path, os.PathLike):
        raw = os.fspath(path)
        if isinstance(raw, bytes):
            raw = raw.decode("utf-8", "surrogateescape")
    elif isinstance(path, str):
        raw = path
    else:
        raise SafetyError(f"invalid path value: {path!r}")
    return raw


def path_syntax_issues(path, what: str = "path") -> list[str]:
    """Syntax refusals shared by every runtime/workspace path check.

    Requires a local absolute path (no relative paths, drive-relative paths,
    ``..`` traversal segments, UNC/network/device paths, NUL or control
    characters). Clear errors let callers fail closed with an actionable
    message instead of silently resolving an alias into a protected location.
    """
    issues: list[str] = []
    try:
        raw = _path_text(path)
    except SafetyError as e:
        return [str(e)]
    if not raw.strip():
        return [f"{what} is empty"]
    if "\x00" in raw:
        return [f"{what} contains a NUL byte"]
    if any(ord(ch) < 32 for ch in raw):
        issues.append(f"{what} contains control characters")
    s = raw.strip()
    if s.startswith("\\\\") or s.startswith("//"):
        return issues + [f"{what} must be a local absolute path, not a UNC/network/device path: {s}"]
    try:
        p = Path(s).expanduser()
    except Exception as e:
        return issues + [f"{what} cannot be parsed: {e}"]
    if not p.is_absolute():
        issues.append(f"{what} must be an absolute path: {s}")
    elif getattr(p, "drive", "") and not getattr(p, "root", ""):
        issues.append(f"{what} must be an absolute path (drive-relative paths are refused): {s}")
    if any(part == ".." for part in p.parts):
        issues.append(f"{what} must not contain path traversal ('..'): {s}")
    return issues


def _strip_windows_device_prefix(value: str) -> str:
    if value.startswith("\\\\?\\UNC\\"):
        return "\\\\" + value[8:]
    if value.startswith("\\\\?\\"):
        return value[4:]
    return value


def _windows_final_path(path: Path):
    """Resolve Windows final path (symlinks, junctions, 8.3 aliases, subst).

    ``os.path.realpath`` already resolves symlinks/junctions on modern Python;
    ``GetFinalPathNameByHandleW`` additionally canonicalizes 8.3 short names,
    subst drives and volume aliases. Returns None when unavailable.
    """
    if os.name != "nt":
        return None
    try:
        import ctypes
        from ctypes import wintypes

        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        create_file = kernel32.CreateFileW
        create_file.argtypes = [
            wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
            wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE,
        ]
        create_file.restype = wintypes.HANDLE
        get_final = kernel32.GetFinalPathNameByHandleW
        get_final.argtypes = [wintypes.HANDLE, wintypes.LPWSTR, wintypes.DWORD, wintypes.DWORD]
        get_final.restype = wintypes.DWORD
        close_handle = kernel32.CloseHandle
        close_handle.argtypes = [wintypes.HANDLE]
        close_handle.restype = wintypes.BOOL

        share_all = 0x1 | 0x2 | 0x4
        open_existing = 3
        file_flag_backup_semantics = 0x02000000
        handle = create_file(
            str(path), 0, share_all, None, open_existing, file_flag_backup_semantics, None,
        )
        invalid = ctypes.c_void_p(-1).value
        if not handle or handle == invalid:
            return None
        try:
            buf = ctypes.create_unicode_buffer(32768)
            n = get_final(handle, buf, len(buf), 0)
            if not n or n >= len(buf):
                return None
            value = _strip_windows_device_prefix(buf.value)
            return Path(value) if value else None
        finally:
            close_handle(handle)
    except Exception:
        return None


def _canonical_resolve(path: Path) -> Path:
    """realpath + Windows final path for the existing prefix, preserving tail."""
    resolved = Path(os.path.realpath(str(path)))
    if os.name != "nt":
        return resolved
    cur = resolved
    tail: list[str] = []
    while not cur.exists():
        parent = cur.parent
        if parent == cur:
            break
        tail.append(cur.name)
        cur = parent
    final = _windows_final_path(cur) if cur.exists() else None
    base = final if final is not None else cur
    if tail:
        return base.joinpath(*reversed(tail))
    return base


def canonical_path(path) -> Path:
    """Canonical absolute path, refusing syntax aliases/traversal/UNC.

    Existing symlinks, junctions and Windows path aliases are resolved to their
    final target; non-existing tails are resolved against the canonical
    nearest existing ancestor so a future file under a symlinked/junction root
    is still checked against the real protected/authorized directories.
    """
    issues = path_syntax_issues(path)
    if issues:
        raise SafetyError("; ".join(issues))
    p = Path(str(path).strip()).expanduser()
    try:
        return _canonical_resolve(p)
    except OSError as e:
        raise SafetyError(f"cannot resolve path {path!s}: {e}")


def _canonical_or_raw(path):
    try:
        return canonical_path(path)
    except SafetyError:
        try:
            return _canonical_resolve(Path(str(path).strip()).expanduser())
        except Exception:
            return None


def _path_key(path: Path) -> str:
    return os.path.normcase(os.path.normpath(str(path)))


def _key_inside(child_key: str, parent_key: str) -> bool:
    if child_key == parent_key:
        return True
    sep = "\\" if os.name == "nt" else "/"
    prefix = parent_key if parent_key.endswith(sep) else parent_key + sep
    return child_key.startswith(prefix)


def _is_link_or_junction(path) -> bool:
    """True when ``path`` itself is a symlink, junction or reparse point."""
    try:
        st = os.lstat(str(path))
    except OSError:
        return False
    if stat.S_ISLNK(st.st_mode):
        return True
    if os.name == "nt":
        attrs = getattr(st, "st_file_attributes", 0)
        if attrs & 0x400:  # FILE_ATTRIBUTE_REPARSE_POINT
            return True
    return False


def redirected_path_issues(path, what: str = "path") -> list[str]:
    """Refuse an existing symlink/junction/reparse point at ``path`` itself."""
    syn = path_syntax_issues(path, what)
    if syn:
        return syn
    p = Path(str(path).strip()).expanduser()
    if _is_link_or_junction(p):
        return [f"{what} must not be a symlink, junction or redirected path: {p}"]
    return []


def _paths_overlap(a, b) -> bool:
    pa = _canonical_or_raw(a)
    pb = _canonical_or_raw(b)
    if pa is None or pb is None:
        return False
    ka, kb = _path_key(pa), _path_key(pb)
    return _key_inside(ka, kb) or _key_inside(kb, ka)


def _dedupe(items):
    out = []
    for item in items:
        if item and item not in out:
            out.append(item)
    return out


def same_path(a, b) -> bool:
    pa = _canonical_or_raw(a)
    pb = _canonical_or_raw(b)
    if pa is None or pb is None:
        return False
    return _path_key(pa) == _path_key(pb)


# ---------------------------------------------------------------------------
# path safety
# ---------------------------------------------------------------------------

def _inside(child: Path, parent: Path) -> bool:
    pc = _canonical_or_raw(child)
    pp = _canonical_or_raw(parent)
    if pc is None or pp is None:
        return False
    return _key_inside(_path_key(pc), _path_key(pp))


# Local dev directories that must never overlap the runtime workspace or an
# arbitrary output path. These are defaults only; no operator-specific paths
# are hardcoded (everything derives from TINSLEY_DEV_DIR / Path.home()).
SENSITIVE_DEV_NAMES = ("secrets", "backups", "checkpoints", "pgdata")
PROTECTED_CONFIG_LIST_KEYS = ("protected_dirs", "protected_roots", "sensitive_dirs", "sensitive_roots")
PROTECTED_CONFIG_SCALAR_KEYS = ("secrets_dir", "backups_dir", "checkpoints_dir", "pgdata_dir")


def _configured_protected_entries() -> tuple[list[tuple[str, Path]], list[str]]:
    """Sensitive roots declared by the trusted untracked local config."""
    entries: list[tuple[str, Path]] = []
    issues: list[str] = []
    cfg_path = local_config_path()
    try:
        cfg = load_local_config()
    except SafetyError as e:
        return entries, [str(e)]
    if not isinstance(cfg, dict):
        return entries, []
    for key in PROTECTED_CONFIG_SCALAR_KEYS:
        val = cfg.get(key)
        if val is None:
            continue
        if not isinstance(val, str) or not val.strip():
            issues.append(f"{key} in {cfg_path} must be a non-empty path string")
            continue
        syn = path_syntax_issues(val.strip(), f"{key} in {cfg_path}")
        if syn:
            issues.extend(syn)
            continue
        try:
            entries.append((f"{key} in {cfg_path}", canonical_path(val.strip())))
        except SafetyError as e:
            issues.append(str(e))
    for key in PROTECTED_CONFIG_LIST_KEYS:
        val = cfg.get(key)
        if val is None:
            continue
        if isinstance(val, str):
            items = [part.strip() for part in val.split(",") if part.strip()]
        elif isinstance(val, list):
            items = val
        else:
            issues.append(f"{key} in {cfg_path} must be a list of paths or comma-separated string")
            continue
        if not items:
            issues.append(f"{key} in {cfg_path} must not be empty")
            continue
        for idx, item in enumerate(items):
            if not isinstance(item, str) or not item.strip():
                issues.append(f"{key}[{idx}] in {cfg_path} must be a path string")
                continue
            syn = path_syntax_issues(item.strip(), f"{key}[{idx}] in {cfg_path}")
            if syn:
                issues.extend(syn)
                continue
            try:
                entries.append((f"{key} in {cfg_path}", canonical_path(item.strip())))
            except SafetyError as e:
                issues.append(str(e))
    return entries, issues


def _allowed_evidence_roots() -> list[Path]:
    """Authorized evidence output roots (configured / default outside repo)."""
    roots: list[Path] = []
    for cand in (DEFAULT_EVIDENCE,):
        try:
            roots.append(canonical_path(cand))
        except SafetyError:
            pass
    try:
        cfg = load_local_config()
    except SafetyError:
        cfg = {}
    val = cfg.get("evidence_dir") if isinstance(cfg, dict) else None
    if isinstance(val, str) and val.strip() and not path_syntax_issues(val, "evidence_dir in local config"):
        try:
            roots.append(canonical_path(val.strip()))
        except SafetyError:
            pass
    return roots


def _protected_roots_and_issues(include_evidence: bool = True) -> tuple[list[tuple[str, Path]], list[str]]:
    entries: list[tuple[str, Path]] = []
    issues: list[str] = []
    repo = _canonical_or_raw(REPO)
    if repo is not None:
        entries.append(("repository", repo))
    for name in SENSITIVE_DEV_NAMES:
        cand = _canonical_or_raw(DEV_DIR / name)
        if cand is not None:
            entries.append((f"local {name} directory", cand))
    if include_evidence:
        cand = _canonical_or_raw(DEV_DIR / "g4-evidence")
        if cand is not None:
            entries.append(("local evidence directory", cand))
        for ev in _allowed_evidence_roots():
            entries.append(("local evidence directory", ev))
    cfg_entries, cfg_issues = _configured_protected_entries()
    entries.extend(cfg_entries)
    issues.extend(cfg_issues)
    # De-duplicate by canonical key while keeping the first label.
    seen = set()
    unique = []
    for label, path in entries:
        key = _path_key(path)
        if key in seen:
            continue
        seen.add(key)
        unique.append((label, path))
    return unique, issues


def protected_roots(include_evidence: bool = True) -> list[tuple[str, Path]]:
    """Canonical protected/sensitive roots that workspaces must never overlap."""
    roots, _issues = _protected_roots_and_issues(include_evidence=include_evidence)
    return roots


def _protected_overlap_issues(
    resolved: Path,
    *,
    what: str,
    include_evidence: bool = True,
    allow_evidence: bool = False,
) -> list[str]:
    issues: list[str] = []
    roots, cfg_issues = _protected_roots_and_issues(include_evidence=include_evidence)
    issues.extend(cfg_issues)
    key = _path_key(resolved)
    allowed_evidence = _allowed_evidence_roots() if allow_evidence else []
    for label, root in roots:
        rkey = _path_key(root)
        if label == "local evidence directory" and allowed_evidence:
            if any(_key_inside(key, _path_key(ev)) for ev in allowed_evidence):
                continue
        if not (_key_inside(key, rkey) or _key_inside(rkey, key)):
            continue
        if label == "repository":
            issues.append(f"{what} must be outside the repository: {resolved}")
        elif label == "local evidence directory":
            issues.append(f"{what} must not overlap the local evidence directory: {resolved}")
        else:
            issues.append(f"{what} must not overlap protected {label}: {resolved}")
    return _dedupe(issues)


def workspace_path_issues(path, root, allowed_roots=(), what: str = "path") -> list[str]:
    """Refusals for a path that must stay inside an authorized workspace.

    ``root`` is the isolated runtime root; ``allowed_roots`` are additional
    explicitly authorized roots (for example the configured evidence output
    directory). Canonicalization resolves symlinks/junctions/aliases before
    containment is checked, so a link inside the workspace cannot escape it.
    """
    issues: list[str] = []
    issues.extend(path_syntax_issues(path, what))
    if issues:
        return _dedupe(issues)
    root_syn = path_syntax_issues(root, "runtime root")
    if root_syn:
        return _dedupe(root_syn)
    try:
        resolved = canonical_path(path)
        croot = canonical_path(root)
    except SafetyError as e:
        return [str(e)]
    issues.extend(root_path_issues(root))
    allowed = [croot]
    for extra in allowed_roots or ():
        if extra is None:
            continue
        syn = path_syntax_issues(extra, "allowed workspace")
        if syn:
            issues.extend(syn)
            continue
        try:
            allowed.append(canonical_path(extra))
        except SafetyError as e:
            issues.append(str(e))
    if issues:
        return _dedupe(issues)
    key = _path_key(resolved)
    if not any(
        key != _path_key(a) and _key_inside(key, _path_key(a))
        for a in allowed
    ):
        issues.append(
            f"{what} is outside the authorized runtime/evidence workspace: {resolved} "
            f"(authorized roots: {', '.join(str(a) for a in allowed)})"
        )
    issues.extend(_protected_overlap_issues(resolved, what=what, include_evidence=True, allow_evidence=True))
    issues.extend(_client_saved_overlap_issues(resolved, what))
    return _dedupe(issues)


def validate_workspace_path(path, root, allowed_roots=(), what: str = "path") -> Path:
    """Return the canonical path or raise SafetyError when outside workspace."""
    issues = workspace_path_issues(path, root, allowed_roots=allowed_roots, what=what)
    if issues:
        raise SafetyError("unsafe workspace path: " + "; ".join(issues))
    return canonical_path(path)


def ensure_within_workspace(path, root, allowed_roots=(), what: str = "path") -> Path:
    return validate_workspace_path(path, root, allowed_roots=allowed_roots, what=what)


def _strict_descendant(child: Path, parent: Path) -> bool:
    ck = _path_key(child)
    pk = _path_key(parent)
    return ck != pk and _key_inside(ck, pk)


def evidence_dir_issues(evidence_dir) -> list[str]:
    """Refusals for the evidence output directory (authorized, outside guards)."""
    if not evidence_dir:
        return ["evidence dir not provided"]
    syn = path_syntax_issues(evidence_dir, "evidence dir")
    if syn:
        return syn
    try:
        resolved = canonical_path(evidence_dir)
    except SafetyError as e:
        return [str(e)]
    issues = _protected_overlap_issues(
        resolved, what="evidence dir", include_evidence=True, allow_evidence=True,
    )
    issues.extend(_client_saved_overlap_issues(resolved, "evidence dir"))
    return _dedupe(issues)


def evidence_bundle_path_issues(evidence_dir, bundle_name) -> list[str]:
    """Refusals for an evidence session bundle path.

    The bundle must be a strict descendant of the canonical
    ``<evidence>/sessions`` directory and neither the bundle entry nor the
    sessions directory may be a pre-existing symlink/junction/reparse point
    (which would otherwise redirect a forced replacement onto another
    authorized directory).
    """
    issues = list(evidence_dir_issues(evidence_dir))
    try:
        label = validate_label(bundle_name, "bundle name")
    except SafetyError as e:
        return _dedupe(issues + [str(e)])
    if issues:
        return _dedupe(issues)
    try:
        ev = canonical_path(evidence_dir)
    except SafetyError as e:
        return [str(e)]
    sessions = ev / "sessions"
    issues.extend(redirected_path_issues(sessions, "evidence sessions directory"))
    candidate = sessions / label
    issues.extend(redirected_path_issues(candidate, "evidence bundle path"))
    try:
        resolved_sessions = canonical_path(sessions)
        resolved_bundle = canonical_path(candidate)
    except SafetyError as e:
        return _dedupe(issues + [str(e)])
    if not _strict_descendant(resolved_bundle, resolved_sessions):
        issues.append(
            f"evidence bundle path must be a strict descendant of the evidence "
            f"sessions directory: {resolved_bundle}"
        )
    return _dedupe(issues)


# ---------------------------------------------------------------------------
# trusted local config / client install locations
# ---------------------------------------------------------------------------

def local_config_path() -> Path:
    """Path to the untracked machine-local config (env override or dev dir)."""
    raw = os.environ.get(LOCAL_CONFIG_ENV)
    if isinstance(raw, str) and raw.strip():
        return Path(raw.strip()).expanduser()
    return DEFAULT_LOCAL_CONFIG


def load_local_config(path=None, required: bool = False) -> dict:
    """Load the trusted local config outside the repository.

    Missing config is returned as ``{}`` unless ``required``; malformed,
    relative/UNC or in-repo config always raises SafetyError (fail closed).
    """
    p = Path(path).expanduser() if path else local_config_path()
    issues = path_syntax_issues(p, "trusted local config path")
    if issues:
        raise SafetyError("; ".join(issues))
    if _inside(p, REPO):
        raise SafetyError(f"trusted local config must live outside the repository: {p}")
    if not p.is_file():
        if required:
            raise SafetyError(
                f"trusted local config missing: {p} "
                f"(set {LOCAL_CONFIG_ENV} or create {LOCAL_CONFIG_NAME} under {DEV_DIR})"
            )
        return {}
    try:
        doc = read_json(p)
    except Exception as e:
        raise SafetyError(f"trusted local config unreadable: {p} ({type(e).__name__})")
    if not isinstance(doc, dict):
        raise SafetyError(f"trusted local config must be a JSON object: {p}")
    return doc


def _configured_path(config_key: str, env_var: str, what: str, required: bool = False) -> Path | None:
    raw = None
    source = None
    env_val = os.environ.get(env_var)
    if isinstance(env_val, str) and env_val.strip():
        raw = env_val.strip()
        source = env_var
    if raw is None:
        cfg = load_local_config()
        val = cfg.get(config_key)
        if isinstance(val, str) and val.strip():
            raw = val.strip()
            source = f"{config_key} in {local_config_path()}"
        elif val is not None:
            raise SafetyError(f"{config_key} in {local_config_path()} must be a path string")
    if raw is None:
        if required:
            raise SafetyError(
                f"{what} is not configured: set {env_var} or {config_key} in {local_config_path()}"
            )
        return None
    issues = path_syntax_issues(raw, what)
    if issues:
        raise SafetyError("; ".join(issues))
    try:
        return canonical_path(raw)
    except SafetyError as e:
        raise SafetyError(f"invalid {what}: {e}")


def ps_saved_dir(required: bool = False) -> Path | None:
    """Patched private-client Saved directory (allowed) or None if unset."""
    return _configured_path("ps_saved_dir", PS_SAVED_ENV, "private client Saved directory", required)


def official_saved_dir(required: bool = False) -> Path | None:
    """Official-client Saved directory (protected/refused) or None if unset."""
    return _configured_path("official_saved_dir", OFFICIAL_SAVED_ENV, "official client Saved directory", required)


def _client_saved_dirs():
    """Return (ps, official, issue) and fail closed when unconfigured."""
    try:
        return (
            ps_saved_dir(required=True),
            official_saved_dir(required=True),
            None,
        )
    except SafetyError as e:
        return None, None, str(e)


def _client_saved_overlap_issues(resolved: Path, what: str) -> list[str]:
    """Refusals when an output/evidence path overlaps a client install."""
    issues: list[str] = []
    ps_saved, official_saved, cfg_issue = _client_saved_dirs()
    if cfg_issue:
        issues.append(cfg_issue)
    if official_saved:
        try:
            off_resolved = canonical_path(official_saved)
            if _paths_overlap(resolved, off_resolved):
                issues.append(
                    f"{what} must not be inside the official client Saved directory: {resolved}"
                )
        except SafetyError as e:
            issues.append(f"official client Saved directory invalid: {e}")
    if ps_saved:
        try:
            ps_resolved = canonical_path(ps_saved)
            if _paths_overlap(resolved, ps_resolved):
                issues.append(f"{what} must not be inside or contain a client Saved directory: {resolved}")
        except SafetyError as e:
            issues.append(f"private client Saved directory invalid: {e}")
    return issues


def parse_protected_account_ids(value, source: str = "protected_account_ids") -> list[str]:
    """Validate a protected-account list (list or comma-separated UUID string).

    Matches the authoritative store parser: each source is validated strictly
    before merging (empty tokens and duplicates within one source are refused,
    case-insensitively). Overlap between separate sources is resolved by the
    caller's explicit union.
    """
    if isinstance(value, str):
        raw = value.strip()
        if not raw:
            raise SafetyError(f"{source}: protected_account_ids must not be empty")
        if len(raw) > 4096:
            raise SafetyError(f"{source}: protected_account_ids is malformed (value too long)")
        items = [part.strip() for part in raw.split(",")]
    elif isinstance(value, list):
        items = value
    else:
        raise SafetyError(f"{source}: protected_account_ids must be a list of UUIDs or a comma-separated string")
    if not items:
        raise SafetyError(f"{source}: protected_account_ids must not be empty")
    out: list[str] = []
    seen: set[str] = set()
    for idx, item in enumerate(items):
        if not isinstance(item, str) or not item.strip():
            raise SafetyError(
                f"{source}: protected_account_ids entry {idx + 1} is empty; entries must be UUID strings"
            )
        val = item.strip()
        if not UUID_RE.match(val):
            raise SafetyError(f"{source}: invalid protected account UUID entry")
        low = val.lower()
        if low in seen:
            raise SafetyError(
                f"{source}: protected_account_ids entry {idx + 1} duplicates an earlier UUID"
            )
        seen.add(low)
        out.append(low)
    return out


def protected_account_ids(
    rt: dict | None = None,
    *,
    required: bool = False,
    local_config: dict | None = None,
    config_path=None,
) -> list[str]:
    """Union protected account UUIDs from runtime.json and the local config.

    IDs are non-secret but are never printed by callers; the union is returned
    lowercase/deduplicated. Missing or invalid config fails closed when
    required.
    """
    found: list[str] = []
    rt_ids: list[str] = []
    if isinstance(rt, dict) and "protected_account_ids" in rt:
        if rt.get("protected_account_ids") is None:
            raise SafetyError("runtime.json protected_account_ids must not be null")
        rt_ids = parse_protected_account_ids(
            rt.get("protected_account_ids"), "runtime.json protected_account_ids"
        )
    cfg = local_config if local_config is not None else load_local_config(config_path)
    cfg_ids: list[str] = []
    if isinstance(cfg, dict) and "protected_account_ids" in cfg:
        if cfg.get("protected_account_ids") is None:
            raise SafetyError(
                f"local config {config_path or local_config_path()} protected_account_ids must not be null"
            )
        cfg_ids = parse_protected_account_ids(
            cfg.get("protected_account_ids"),
            f"local config {config_path or local_config_path()} protected_account_ids",
        )
    # Explicit union: valid overlap across separate sources is allowed and
    # deduplicated so the child env list contains no duplicate entries.
    for val in (*rt_ids, *cfg_ids):
        if val not in found:
            found.append(val)
    if found and len(",".join(found)) > 4096:
        raise SafetyError(
            "protected_account_ids merged list exceeds the authoritative 4096-byte limit"
        )
    if required and not found:
        raise SafetyError(
            "protected_account_ids is not configured: set protected_account_ids in runtime.json "
            f"or in {local_config_path()} (refusing to start fail-closed)"
        )
    return found


def protected_account_ids_env_value(ids, source: str = "protected_account_ids") -> str:
    """Format a validated protected-account UUID list for a child env var.

    Produces the canonical comma-separated lowercase form accepted by both
    Blueprint and the authoritative server-side protected-account gate
    (no duplicates, no whitespace, no empty entries).
    """
    normalized = parse_protected_account_ids(list(ids) if isinstance(ids, (list, tuple)) else ids, source)
    value = ",".join(normalized)
    if len(value) > 4096:
        raise SafetyError(f"{source}: protected_account_ids merged list exceeds 4096 bytes")
    return value


def server_protected_account_ids(rt: dict | None = None, *, required: bool = True, config_path=None) -> list[str]:
    """Protected account UUIDs for the server process (same source as Blueprint)."""
    return protected_account_ids(rt=rt, required=required, config_path=config_path)


def root_path_issues(root) -> list[str]:
    """Refusals for an isolated G4 real-client runtime root."""
    syn = path_syntax_issues(root, "runtime root")
    if syn:
        return syn
    rp = Path(str(root).strip()).expanduser()
    try:
        resolved = canonical_path(rp)
    except SafetyError as e:
        return [str(e)]
    issues = _protected_overlap_issues(
        resolved, what="runtime root", include_evidence=True, allow_evidence=False,
    )
    ps_saved, official_saved, cfg_issue = _client_saved_dirs()
    if cfg_issue:
        issues.append(cfg_issue)
    if official_saved:
        try:
            off_resolved = canonical_path(official_saved)
            if _paths_overlap(resolved, off_resolved):
                issues.append(
                    f"runtime root must not overlap the official client Saved directory: {resolved}"
                )
        except SafetyError as e:
            issues.append(f"official client Saved directory invalid: {e}")
    if ps_saved:
        try:
            ps_resolved = canonical_path(ps_saved)
            if _paths_overlap(resolved, ps_resolved) or _paths_overlap(resolved, ps_resolved.parent):
                issues.append(f"runtime root must not live inside a client install: {resolved}")
        except SafetyError as e:
            issues.append(f"private client Saved directory invalid: {e}")
    parts = [p.lower() for p in Path(resolved).parts]
    if any(p in {"saved", "persistentdownloaddir"} for p in parts):
        issues.append(f"runtime root looks like a client Saved directory: {resolved}")
    if resolved.parent == Path(resolved.anchor) or len(parts) < 3:
        issues.append(f"runtime root is too shallow to be an isolated workspace: {resolved}")
    return _dedupe(issues)


def saved_dir_issues(saved_dir) -> list[str]:
    """Refusals for a --saved-dir value (must be the patched private client)."""
    issues = []
    if not saved_dir:
        return ["saved dir not provided"]
    syn = path_syntax_issues(saved_dir, "saved dir")
    if syn:
        return syn
    sd = Path(str(saved_dir).strip()).expanduser()
    try:
        resolved = canonical_path(sd)
    except SafetyError as e:
        return [f"cannot resolve saved dir: {e}"]
    _ps_saved, official_saved, cfg_issue = _client_saved_dirs()
    if cfg_issue:
        issues.append(cfg_issue)
    if official_saved:
        try:
            off_resolved = canonical_path(official_saved)
            if _paths_overlap(resolved, off_resolved):
                issues.append(f"official client Saved directory is protected and refused: {resolved}")
        except SafetyError as e:
            issues.append(f"official client Saved directory invalid: {e}")
    issues.extend(_protected_overlap_issues(
        resolved, what="saved dir", include_evidence=False, allow_evidence=False,
    ))
    return _dedupe(issues)


def db_name_issues(secrets: dict, database: str) -> list:
    issues = []
    if not isinstance(database, str) or not re.fullmatch(r"[a-z0-9_]+", database):
        issues.append(f"database name has invalid characters: {database!r}")
        return issues
    if database == (secrets or {}).get("database"):
        issues.append(f"refusing the shared development database {database!r}")
    if not database.startswith(G4_DB_PREFIX):
        issues.append(f"database must start with {G4_DB_PREFIX!r}: {database!r}")
    if database == "tinsley_dev":
        issues.append("refusing tinsley_dev")
    return issues


def db_host_issues(secrets: dict) -> list[str]:
    host = str(secrets.get("host", "")).strip().lower()
    if host not in ("127.0.0.1", "localhost", "::1"):
        return [f"PostgreSQL host must be loopback for the isolated environment (got {host!r})"]
    return []


def validate_database_name(database, secrets: dict | None = None) -> str:
    """Raise SafetyError unless ``database`` is the dedicated disposable G4 DB."""
    if not isinstance(database, str):
        raise SafetyError(f"invalid database name: {database!r}")
    issues = db_name_issues(secrets or {}, database)
    if issues:
        raise SafetyError("refusing database: " + "; ".join(issues))
    return database


LABEL_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")


def validate_label(label, what: str = "label") -> str:
    """Validate a snapshot/bundle label used as a filename component."""
    if not isinstance(label, str) or not LABEL_RE.match(label) or ".." in label:
        raise SafetyError(
            f"invalid {what} {label!r}: use 1..64 characters from [A-Za-z0-9._-], no path separators"
        )
    return label


UUID_RE = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")


def validate_uuid(value, what: str = "id") -> str:
    if not isinstance(value, str) or not UUID_RE.match(value):
        raise SafetyError(f"invalid {what}: {value!r}")
    return value


def protected_path_issues(path) -> list[str]:
    """Refusals for output paths inside the repository or a client install."""
    syn = path_syntax_issues(path, "path")
    if syn:
        return syn
    try:
        resolved = canonical_path(path)
    except SafetyError as e:
        return [f"cannot resolve path: {e}"]
    issues = _protected_overlap_issues(
        resolved, what="path", include_evidence=True, allow_evidence=True,
    )
    issues.extend(_client_saved_overlap_issues(resolved, "path"))
    return _dedupe(issues)


REQUIRED_PORTS = ("ps_http", "recorder", "ps_gate", "recorder_http", "account_api")


def ports_issues(ports: dict) -> list[str]:
    """Validate the port map for the G4 stack: all present, distinct, 1..65535."""
    issues = []
    if not isinstance(ports, dict):
        return ["ports is not a mapping"]
    for key in REQUIRED_PORTS:
        if key not in ports:
            issues.append(f"missing port entry {key}")
    seen = {}
    for key, val in ports.items():
        if not isinstance(val, int) or isinstance(val, bool) or not (1 <= val <= 65535):
            issues.append(f"port for {key} is invalid: {val!r}")
            continue
        if val in seen:
            issues.append(f"port {val} is used by both {seen[val]} and {key}")
        seen[val] = key
    return issues


def _current_user_sid() -> str:
    """Windows SID of the running user (empty string if unavailable)."""
    try:
        whoami = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "whoami.exe"
        exe = str(whoami) if whoami.is_file() else "whoami.exe"
        r = subprocess.run([exe, "/user", "/fo", "csv", "/nh"], capture_output=True, text=True, timeout=20)
        if r.returncode == 0:
            for part in reversed((r.stdout or "").strip().split(",")):
                cand = part.strip().strip('"')
                if cand.startswith("S-1-") and cand[4:].replace("-", "").isdigit():
                    return cand
    except Exception:
        pass
    return ""


def restrict_file(path) -> bool:
    """Best-effort owner-only restriction for a credential file outside the repo.

    The grant principal is the current user's SID (``*SID:F``) because a bare
    account name passed from a git-bash environment can be mangled by icacls
    into an unusable ACE that locks the owner out of the file. The ACL is reset
    to inherited defaults first so any previously broken explicit ACEs are
    removed, and the restriction only reports success when the file is still
    readable afterwards.
    """
    p = Path(path)
    if os.name == "nt":
        sid = _current_user_sid()
        if not sid:
            user = os.environ.get("USERNAME") or ""
            if not user:
                return False
            principal = user
        else:
            principal = f"*{sid}"
        try:
            subprocess.run(
                ["icacls", str(p), "/reset"],
                capture_output=True, text=True, timeout=30,
            )
            r = subprocess.run(
                ["icacls", str(p), "/inheritance:r", "/grant:r", f"{principal}:(F)"],
                capture_output=True, text=True, timeout=30,
            )
            if r.returncode != 0:
                return False
            # Confirm the owner can still read the restricted file.
            with open(p, "rb") as fh:
                fh.read(1)
            return True
        except Exception:
            return False
    try:
        os.chmod(p, 0o600)
        return True
    except OSError:
        return False


# ---------------------------------------------------------------------------
# binary capability detection
# ---------------------------------------------------------------------------

def probe_binary_dir(bin_dir) -> dict:
    """Classify a build output directory as G3/G4 capable or stale."""
    bdir = Path(bin_dir)
    res = {
        "dir": str(bdir), "ok": False, "reasons": [], "hashes": {},
        "embedded_commits": [], "tools_account_cli": False,
        "server_storage_gate": False, "blueprint_db_mode": False,
    }
    for name in TOOL_NAMES:
        p = bdir / name
        if not p.is_file():
            res["reasons"].append(f"missing {name}")
        else:
            res["hashes"][name] = sha256_file(p)
    tools = bdir / "tinsley-tools.exe"
    if tools.is_file():
        try:
            r = subprocess.run([str(tools), "account", "--help"], capture_output=True, text=True, timeout=25)
            text = (r.stdout or "") + (r.stderr or "")
            if r.returncode == 0 and "register" in text:
                res["tools_account_cli"] = "auth-smoke" in text
                if not res["tools_account_cli"]:
                    res["reasons"].append("tinsley-tools lacks account auth-smoke (pre-G3 build)")
                if "welcome-template-publish" not in text:
                    res["reasons"].append("tinsley-tools lacks account welcome-template-publish")
            else:
                res["reasons"].append("tinsley-tools lacks the 'account' subcommand (pre-G2 build)")
        except Exception as e:
            res["reasons"].append(f"cannot probe tinsley-tools: {e}")
    server = bdir / "tinsley-server.exe"
    if server.is_file():
        data = server.read_bytes()
        res["server_storage_gate"] = b"TINSLEY_STORAGE_MODE" in data
        if not res["server_storage_gate"]:
            res["reasons"].append("tinsley-server lacks TINSLEY_STORAGE_MODE (pre-G2 build)")
    blueprint = bdir / "tinsley-blueprint.exe"
    if blueprint.is_file():
        data = blueprint.read_bytes()
        res["blueprint_db_mode"] = b"TINSLEY_BLUEPRINT_DB_MODE" in data
        if not res["blueprint_db_mode"]:
            res["reasons"].append("tinsley-blueprint lacks TINSLEY_BLUEPRINT_DB_MODE (pre-G3 build)")
        raw = sorted({m.group(0).decode() for m in re.finditer(rb"\b(?=[0-9a-f]*[a-f])[0-9a-f]{40}\b", data)})
        # Binary data contains arbitrary 40-hex hashes (build IDs/checksums);
        # keep only values that resolve to actual commits in this repository.
        commits = []
        for c in raw:
            try:
                r = subprocess.run(
                    ["git", "-C", str(REPO), "cat-file", "-e", c + "^{commit}"],
                    capture_output=True, timeout=10,
                )
                if r.returncode == 0:
                    commits.append(c)
            except Exception:
                pass
        res["embedded_commits"] = commits
    res["ok"] = not res["reasons"]
    return res


def select_binaries(head_commit: str) -> dict:
    """Pick the newest G3-capable build directory (prefers release)."""
    probes = []
    chosen = None
    for rel in BINARY_DIR_CANDIDATES:
        bdir = REPO / rel
        if not bdir.is_dir():
            probes.append({"dir": str(bdir), "ok": False, "reasons": ["directory missing"]})
            continue
        p = probe_binary_dir(bdir)
        p["embedded_commit_matches_head"] = bool(head_commit) and head_commit in (p.get("embedded_commits") or [])
        probes.append(p)
        if p["ok"] and chosen is None:
            chosen = p
    return {"chosen": chosen, "probes": probes}


def git_info() -> dict:
    def g(*args):
        try:
            r = subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True, timeout=25)
            return r.stdout.strip() if r.returncode == 0 else ""
        except Exception:
            return ""
    return {
        "branch": g("rev-parse", "--abbrev-ref", "HEAD"),
        "head": g("rev-parse", "HEAD"),
        "dirty": bool(g("status", "--porcelain")),
    }


def find_tinsley_db(preferred_bin_dir=None) -> Path | None:
    candidates = []
    if preferred_bin_dir:
        candidates.append(Path(preferred_bin_dir) / "tinsley-db.exe")
    candidates += [REPO / "target/debug/tinsley-db.exe", REPO / "target/release/tinsley-db.exe"]
    for p in candidates:
        if p.is_file():
            return p
    return None


def runtime_paths(root) -> dict:
    r = Path(root).expanduser().resolve()
    return {
        "root": str(r),
        "stage": str(r / "stage"),
        "data": str(r / "stage" / "data"),
        "bin": str(r / "stage" / "bin"),
        "logs": str(r / "logs"),
        "run": str(r / "run"),
        "secrets": str(r / "secrets"),
        "credentials": str(r / "secrets" / "g4-accounts.json"),
        "blueprint_service_token": str(r / "secrets" / BLUEPRINT_SERVICE_TOKEN_FILE),
        "snapshots": str(r / "snapshots"),
        "archive": str(r / "archive"),
        "runtime_json": str(r / "runtime.json"),
    }


RUNTIME_REQUIRED_PATH_KEYS = (
    "root", "stage", "data", "bin", "logs", "run", "secrets",
    "credentials", "blueprint_service_token", "snapshots", "archive", "runtime_json",
)


def runtime_path_issues(root, rt: dict) -> list[str]:
    """Refusals when runtime.json paths escape the authorized runtime root."""
    issues: list[str] = []
    root_syn = path_syntax_issues(root, "runtime root")
    if root_syn:
        return root_syn
    try:
        croot = canonical_path(root)
    except SafetyError as e:
        return [str(e)]
    paths = rt.get("paths") if isinstance(rt, dict) else None
    if not isinstance(paths, dict):
        return ["runtime.json paths must be a mapping"]
    for key in RUNTIME_REQUIRED_PATH_KEYS:
        if not isinstance(paths.get(key), str) or not paths[key].strip():
            issues.append(f"runtime.json paths.{key} is missing or invalid")
    root_key = _path_key(croot)
    for key, val in paths.items():
        if val is None:
            continue
        if not isinstance(val, str) or not val.strip():
            issues.append(f"runtime.json paths.{key} must be a path string")
            continue
        syn = path_syntax_issues(val, f"runtime.json paths.{key}")
        if syn:
            issues.extend(syn)
            continue
        try:
            cval = canonical_path(val)
        except SafetyError as e:
            issues.append(str(e))
            continue
        if key == "root":
            if not same_path(cval, croot):
                issues.append(
                    f"runtime.json paths.root mismatch: {val!r} (expected {str(croot)!r})"
                )
            continue
        if not _key_inside(_path_key(cval), root_key):
            issues.append(
                f"runtime.json paths.{key} escapes the authorized runtime workspace: {val}"
            )
            continue
        issues.extend(_protected_overlap_issues(
            cval, what=f"runtime.json paths.{key}", include_evidence=True, allow_evidence=False,
        ))
    return _dedupe(issues)


def load_runtime(root=DEFAULT_ROOT) -> dict:
    root_path = Path(root).expanduser()
    p = root_path / "runtime.json"
    if not p.is_file():
        raise SafetyError(f"runtime not prepared: {p} missing (run prepare_g4_realclient.py --prepare)")
    rt = read_json(p)
    paths = rt.get("paths") or {}
    rt_root = paths.get("root")
    if not rt_root or not same_path(rt_root, root_path):
        raise SafetyError(f"runtime.json belongs to a different root: {rt_root!r} (expected {str(root_path.resolve())!r})")
    issues = root_path_issues(root_path)
    if issues:
        raise SafetyError("unsafe runtime root: " + "; ".join(issues))
    path_issues = runtime_path_issues(root_path, rt)
    if path_issues:
        raise SafetyError("unsafe runtime workspace paths: " + "; ".join(path_issues))
    validate_database_name(rt.get("database"))
    port_issues = ports_issues(rt.get("ports") or {})
    if port_issues:
        raise SafetyError("invalid runtime ports: " + "; ".join(port_issues))
    return rt


def load_credentials(rt: dict) -> dict:
    p = Path(rt["paths"]["credentials"])
    if not p.is_file():
        raise SafetyError(f"credential file missing: {p}")
    return read_json(p)


# ---------------------------------------------------------------------------
# Blueprint least-privilege service token (environment account-API config)
# ---------------------------------------------------------------------------

BLUEPRINT_SERVICE_TOKEN_FILE = "g4-blueprint-service-token.json"
BLUEPRINT_SERVICE_CLIENT_ID = "blueprint-g4-admin"
BLUEPRINT_SERVICE_SCOPES = (
    "accounts:create",
    "accounts:invite",
    "accounts:moderate",
    "accounts:reset",
    "sessions:revoke",
)


def blueprint_service_token_path(root) -> Path:
    return Path(root).expanduser().resolve() / "secrets" / BLUEPRINT_SERVICE_TOKEN_FILE


def load_blueprint_service_token(root_or_rt) -> dict:
    """Load the restricted Blueprint account-API service token file (never printed).

    Accepts either a runtime root path or a runtime dict.
    """
    if isinstance(root_or_rt, dict):
        root = root_or_rt.get("paths", {}).get("root") or root_or_rt.get("root")
    else:
        root = root_or_rt
    if not root:
        raise SafetyError("runtime root unknown; cannot locate Blueprint service token file")
    p = blueprint_service_token_path(root)
    issues = protected_path_issues(p)
    if issues:
        raise SafetyError("unsafe Blueprint service token path: " + "; ".join(issues))
    if not p.is_file():
        raise SafetyError(f"Blueprint service token file missing: {p}")
    try:
        doc = read_json(p)
    except Exception as e:
        raise SafetyError(f"Blueprint service token file unreadable: {e}")
    token = doc.get("token")
    client_id = doc.get("client_id")
    scopes = doc.get("scopes")
    if not isinstance(token, str) or not token.startswith("tsvc_") or len(token) < 20:
        raise SafetyError("Blueprint service token file has an invalid token entry")
    if not isinstance(client_id, str) or not client_id:
        raise SafetyError("Blueprint service token file has no client_id")
    if not isinstance(scopes, list) or not all(isinstance(s, str) for s in scopes):
        raise SafetyError("Blueprint service token file has invalid scopes")
    return doc


def blueprint_service_token_secrets(doc: dict) -> tuple:
    """Extra secret values for redaction (never log the token)."""
    token = (doc or {}).get("token")
    return (token,) if isinstance(token, str) and token else ()

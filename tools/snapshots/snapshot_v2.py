#!/usr/bin/env python3
"""Tinsley account snapshot format v2 (create / validate / inspect / restore /
reconcile / selftest).

This is a development/persistence-foundation tool. It never talks to the game
protocol, never edits ``data/checkpoints`` and never touches database state. It
only reads existing per-account save files from an explicitly supplied data
directory and writes snapshots into an explicitly supplied snapshots directory.

Format v2 (on-disk layout)
--------------------------

::

    <snapshot_dir>/
      manifest.json          # written LAST, atomically; single source of truth
      payloads/
        <sha256>.json        # content-addressed payload bytes (one per unique sha)

``manifest.json`` records:

* ``format`` = ``tinsley-account-snapshot``, ``snapshot_version`` = 2,
  ``schema_version`` = 2 (independent integers, both must be 2).
* explicit account identity: ``account.account_id`` (opaque id, e.g. UUID) and
  ``account.legacy_key`` (the v1 filename key such as ``tester2``).
* ``kind`` / ``source`` / ``provenance_note``, ``created_at_ms`` (epoch ms),
  derived ``created_at_utc``, ``protected`` boolean.
* ``source_revision``: git commit / branch / dirty flag at capture time (or
  explicit nulls when captured with ``--source-revision none``).
* ``consistency``: documents the consistency boundary of the capture.
* ``payloads``: one entry per original file with exact ``name``, ``sha256``,
  ``size`` and the ``payload`` path ``payloads/<sha256>.json``.
* ``totals`` (file count, total bytes) and ``payload_digest`` (digest over the
  ordered name/sha256/size tuples), both recomputed during validation.

Consistency boundary
--------------------

A v2 snapshot covers exactly ONE account (``single_account``) and is taken
``offline_quiescent``: the caller must stop writers (or otherwise guarantee the
account is quiescent) before ``create``. A pending finalize journal
(``txn_<account>_finalize.json``) refuses create and restore unless the
operator passes ``--allow-pending``. Multi-file capture is NOT atomic: files
are read sequentially, so a snapshot of a mutating account can mix states.
The manifest is written last and atomically (temp file + ``os.replace``), so a
crash before commit leaves a directory with payloads but no manifest, which
validation refuses (fail closed).

Fail-closed validation
----------------------

``validate`` refuses: missing/invalid manifest, wrong format/version/schema,
unknown or missing manifest keys, duplicate JSON keys, non-finite JSON
constants, unsafe names, path traversal, symlinks, duplicate payload entries,
missing/extra files at the snapshot root or under ``payloads/``, size or
SHA-256 mismatch, payload filename mismatch, non-JSON payload bytes, wrong
totals or digest, and a mismatched ``created_at_utc``. There are no silent
defaults: every field is required and type-checked.

What is captured
----------------

Only exact known per-account save families for the account (same selector as
the v1 checkpoint manager): ``<family>_<account>.json`` / ``.json.bak`` for
the families in ``SAVE_FAMILIES`` plus ``progress_<account>_{chars,team,mails}``
``.json``/``.json.bak``. Hidden/dot files, ``.tmp``, ``.pre_*`` artifacts,
``txn_*`` journals, other accounts' files and unknown suffixes are excluded.

Protection
----------

A snapshot is ``protected`` when the snapshot name, legacy account key or
account id matches the protected naming rule (``pre_blueprint``, ``tester5``,
``protected``, or ``tester1``..``tester4`` as a delimited token) or when
``--protected`` is passed. Restoring FROM a protected snapshot or INTO a
protected account is refused unless ``--allow-protected`` is given.

Restore
-------

``restore`` validates the snapshot first, refuses symlinks/pending journals,
copies any pre-existing target files into a rollback directory
(``<data_dir>/.pre_snapshot_v2_restore_<ts>`` plus ``rollback_manifest.json``),
writes each target file atomically (temp + replace), verifies written bytes
by size/SHA-256/JSON parse, and on ANY failure rolls every touched target back
to its pre-restore state (or removes files it created) and reports the rollback
outcome. It never overwrites ``tinsley_dev``'s PostgreSQL tables and never
edits a snapshot directory.

Exit codes: 0 success / valid / in sync; 1 error or invalid snapshot; 2 drift
(reconcile) or refused protected/pending operation.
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
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

FORMAT = "tinsley-account-snapshot"
SNAPSHOT_VERSION = 2
SCHEMA_VERSION = 2
TOOL_NAME = "snapshot_v2"
TOOL_VERSION = "2.0.0"

ROOT = Path(__file__).resolve().parents[2]
ROLLBACK_PREFIX = ".pre_snapshot_v2_restore_"
MANIFEST_NAME = "manifest.json"
PAYLOADS_DIR = "payloads"
MAX_MANIFEST_BYTES = 16 * 1024 * 1024
MAX_NAME_LEN = 96
MAX_ACCOUNT_ID_LEN = 128

CONSISTENCY_SCOPE = "single_account"
CONSISTENCY_MODE = "offline_quiescent"
CONSISTENCY_BOUNDARY = (
    "Single account, offline/quiescent snapshot. Files are read sequentially "
    "and multi-file capture is NOT atomic; a snapshot of a mutating account "
    "can mix states. The manifest is written last and atomically; a directory "
    "without a valid manifest is refused."
)

# Exact per-account save families shared with the Rust Blueprint loader and
# the v1 checkpoint manager: <family>_<account>.json(.bak)
SAVE_FAMILIES = (
    "prog",
    "progress",
    "mail",
    "ach",
    "collect",
    "interact",
    "npc_interact",
    "guide",
    "world",
    "events",
    "newbie",
    "acttask",
    "unlock_read",
    "story_letters",
    "affinity_quest",
    "wallet",
    "chars",
)
PROGRESS_SUBFILES = ("chars", "team", "mails")

ALLOWED_KINDS = (
    "manual",
    "auto",
    "natural_progression",
    "synthetic_fixture",
)

_ACCOUNT_RE = re.compile(r"^[A-Za-z0-9_-]+$")
_ACCOUNT_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.:-]*$")
_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]*$")
_HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
_HEX40_RE = re.compile(r"^[0-9a-f]{40}$")
_PAYLOAD_FILE_RE = re.compile(r"^([0-9a-f]{64})\.json$")
_TESTER_TOKEN_RE = re.compile(r"(?<![a-z0-9])tester[1-4](?![a-z0-9])")

MANIFEST_KEYS = frozenset(
    {
        "format",
        "snapshot_version",
        "schema_version",
        "name",
        "account",
        "kind",
        "source",
        "provenance_note",
        "created_at_ms",
        "created_at_utc",
        "protected",
        "consistency",
        "tool",
        "source_revision",
        "payloads",
        "totals",
        "payload_digest",
    }
)
ACCOUNT_KEYS = frozenset({"account_id", "legacy_key"})
CONSISTENCY_KEYS = frozenset(
    {
        "scope",
        "mode",
        "multi_file_atomic",
        "manifest_written_last_atomically",
        "boundary",
    }
)
TOOL_KEYS = frozenset({"name", "version"})
REVISION_KEYS = frozenset({"git_commit", "git_branch", "git_dirty"})
PAYLOAD_KEYS = frozenset({"name", "payload", "sha256", "size"})
TOTALS_KEYS = frozenset({"file_count", "total_bytes"})


class SnapshotError(Exception):
    """Generic failure (exit code 1)."""


class SnapshotRefusal(SnapshotError):
    """Operation refused by policy (exit code 2)."""


# ---------------------------------------------------------------------------
# Basic helpers
# ---------------------------------------------------------------------------


def sha256_bytes(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def is_safe_account(account) -> bool:
    return (
        isinstance(account, str)
        and 0 < len(account) <= MAX_NAME_LEN
        and bool(_ACCOUNT_RE.fullmatch(account))
    )


def is_safe_account_id(account_id) -> bool:
    return (
        isinstance(account_id, str)
        and 0 < len(account_id) <= MAX_ACCOUNT_ID_LEN
        and ".." not in account_id
        and bool(_ACCOUNT_ID_RE.fullmatch(account_id))
    )


def is_safe_snapshot_name(name) -> bool:
    if not isinstance(name, str) or not name or len(name) > MAX_NAME_LEN:
        return False
    if name.startswith(".") or ".." in name:
        return False
    if "/" in name or "\\" in name:
        return False
    return bool(_NAME_RE.fullmatch(name))


def require_safe_account(account) -> str:
    if not is_safe_account(account):
        raise SnapshotError(
            f"unsafe account name {account!r}: must be 1-{MAX_NAME_LEN} ASCII "
            "[A-Za-z0-9_-] characters"
        )
    return account


def require_safe_snapshot_name(name) -> str:
    if not is_safe_snapshot_name(name):
        raise SnapshotError(
            f"unsafe snapshot name {name!r}: must be 1-{MAX_NAME_LEN} ASCII "
            "[A-Za-z0-9_.-], not start with '.', no '..'"
        )
    return name


def protected_name(name) -> bool:
    """Same rule as the v1 checkpoint manager."""
    if not isinstance(name, str):
        return False
    lower = name.lower()
    if "pre_blueprint" in lower or "tester5" in lower or "protected" in lower:
        return True
    return bool(_TESTER_TOKEN_RE.search(lower))


def pending_journal_name(account: str) -> str:
    return f"txn_{account}_finalize.json"


def is_account_file_name(name, account: str) -> bool:
    """Exact selector for the known save families of ``account``.

    Mirrors the v1 checkpoint manager selector: excludes hidden/dot files,
    txn_ journals, .tmp/.pre_* artifacts and any suffix other than .json or
    .json.bak, and prevents selector collisions between accounts.
    """
    if not is_safe_account(account):
        return False
    if not isinstance(name, str) or not name or name.startswith("."):
        return False
    if ".." in name or "/" in name or "\\" in name:
        return False
    if name.startswith("txn_"):
        return False
    if name.endswith(".tmp") or ".json.tmp" in name or ".tmp" in name:
        return False
    if ".pre_" in name:
        return False
    if not (name.endswith(".json") or name.endswith(".json.bak")):
        return False
    for suffix in (".json", ".json.bak"):
        if not name.endswith(suffix):
            continue
        stem = name[: -len(suffix)]
        for family in SAVE_FAMILIES:
            if stem == f"{family}_{account}":
                return True
        for sub in PROGRESS_SUBFILES:
            if stem == f"progress_{account}_{sub}":
                return True
    return False


def account_files(data_dir: Path, account: str) -> list[Path]:
    """Known account save files in ``data_dir`` (sorted, no symlinks)."""
    require_safe_account(account)
    out: list[Path] = []
    if not (data_dir.is_dir() and not data_dir.is_symlink()):
        return out
    for p in sorted(data_dir.iterdir()):
        if p.name in (".", ".."):
            continue
        if not is_account_file_name(p.name, account):
            continue
        if p.is_symlink():
            raise SnapshotError(f"refusing symlinked account file: {p.name}")
        if p.is_file():
            out.append(p)
    return out


def pending_journals(data_dir: Path, account: str) -> list[str]:
    require_safe_account(account)
    path = data_dir / pending_journal_name(account)
    if path.is_symlink():
        raise SnapshotError(f"refusing symlinked journal: {path.name}")
    return [path.name] if path.exists() else []


# ---------------------------------------------------------------------------
# Strict JSON
# ---------------------------------------------------------------------------


def _reject_constant(value):
    raise ValueError(f"non-finite JSON constant not allowed: {value}")


def _no_duplicate_keys(pairs):
    out = {}
    for k, v in pairs:
        if k in out:
            raise ValueError(f"duplicate JSON key: {k!r}")
        out[k] = v
    return out


def parse_json_strict(raw: bytes, label: str):
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as e:
        raise ValueError(f"{label}: not valid UTF-8: {e}")
    try:
        return json.loads(
            text,
            parse_constant=_reject_constant,
            object_pairs_hook=_no_duplicate_keys,
        )
    except ValueError as e:
        raise ValueError(f"{label}: invalid JSON: {e}")


def _is_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_str(value, max_len: int | None = None) -> bool:
    if not isinstance(value, str):
        return False
    return max_len is None or len(value) <= max_len


def utc_from_ms(ms: int) -> str:
    sec, milli = divmod(ms, 1000)
    base = datetime.fromtimestamp(sec, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%S")
    return f"{base}.{milli:03d}Z"


def compute_payload_digest(entries: list[dict]) -> str:
    parts = "".join(
        f"{p['name']}\0{p['sha256']}\0{p['size']}\n"
        for p in sorted(entries, key=lambda p: p["name"])
    )
    return sha256_bytes(parts.encode("utf-8"))


def manifest_bytes(manifest: dict) -> bytes:
    """Deterministic serialization: sorted keys, fixed indent, ASCII, LF, EOF NL."""
    return (
        json.dumps(manifest, indent=2, sort_keys=True, ensure_ascii=True) + "\n"
    ).encode("utf-8")


# ---------------------------------------------------------------------------
# Filesystem helpers
# ---------------------------------------------------------------------------


def _fsync_file(fh) -> None:
    fh.flush()
    os.fsync(fh.fileno())


def _fsync_dir(path: Path) -> None:
    try:
        fd = os.open(str(path), os.O_RDONLY)
    except OSError:
        return  # Windows cannot open directories; best effort only.
    try:
        os.fsync(fd)
    except OSError:
        pass
    finally:
        os.close(fd)


def atomic_write_bytes(target: Path, raw: bytes) -> None:
    """Write bytes to a sibling temp file, fsync, then os.replace atomically."""
    tmp = target.with_name(f".{target.name}.tmp_{os.getpid()}")
    try:
        with tmp.open("wb") as f:
            f.write(raw)
            _fsync_file(f)
        os.replace(tmp, target)
        _fsync_dir(target.parent)
    except BaseException:
        try:
            if tmp.exists() or tmp.is_symlink():
                tmp.unlink()
        except OSError:
            pass
        raise


def _is_inside(path: Path, parent: Path) -> bool:
    try:
        path.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


# ---------------------------------------------------------------------------
# Manifest validation (pure)
# ---------------------------------------------------------------------------


def _keyset_errors(obj: dict, expected: frozenset, label: str) -> list[str]:
    errors = []
    keys = set(obj.keys())
    missing = sorted(expected - keys)
    extra = sorted(keys - expected)
    if missing:
        errors.append(f"{label}: missing keys: {', '.join(missing)}")
    if extra:
        errors.append(f"{label}: unexpected keys: {', '.join(extra)}")
    return errors


def manifest_structure_errors(manifest) -> list[str]:
    """Validate manifest structure/values without touching payload files."""
    if not isinstance(manifest, dict):
        return ["manifest is not a JSON object"]
    errors: list[str] = []
    errors.extend(_keyset_errors(manifest, MANIFEST_KEYS, "manifest"))

    if manifest.get("format") != FORMAT:
        errors.append(f"manifest format must be {FORMAT!r}")
    for field, expected in (
        ("snapshot_version", SNAPSHOT_VERSION),
        ("schema_version", SCHEMA_VERSION),
    ):
        val = manifest.get(field)
        if not _is_int(val) or val != expected:
            errors.append(f"manifest {field} must be integer {expected}")

    name = manifest.get("name")
    if not is_safe_snapshot_name(name):
        errors.append(f"manifest name is unsafe: {name!r}")

    account = manifest.get("account")
    legacy_key = None
    if not isinstance(account, dict):
        errors.append("manifest account must be an object")
    else:
        errors.extend(_keyset_errors(account, ACCOUNT_KEYS, "manifest.account"))
        if not is_safe_account_id(account.get("account_id")):
            errors.append(
                f"manifest account.account_id is unsafe: {account.get('account_id')!r}"
            )
        legacy_key = account.get("legacy_key")
        if not is_safe_account(legacy_key):
            errors.append(
                f"manifest account.legacy_key is unsafe: {legacy_key!r}"
            )
            legacy_key = None

    kind = manifest.get("kind")
    if kind not in ALLOWED_KINDS:
        errors.append(f"manifest kind must be one of {list(ALLOWED_KINDS)}")

    if not _is_str(manifest.get("source"), 256):
        errors.append("manifest source must be a string <= 256 chars")
    if not _is_str(manifest.get("provenance_note"), 1024):
        errors.append("manifest provenance_note must be a string <= 1024 chars")

    created_ms = manifest.get("created_at_ms")
    if not _is_int(created_ms) or created_ms <= 0:
        errors.append("manifest created_at_ms must be a positive integer (epoch ms)")
    else:
        expected_utc = utc_from_ms(created_ms)
        if manifest.get("created_at_utc") != expected_utc:
            errors.append(
                f"manifest created_at_utc must equal {expected_utc!r} for created_at_ms"
            )

    if not isinstance(manifest.get("protected"), bool):
        errors.append("manifest protected must be a boolean")

    consistency = manifest.get("consistency")
    if not isinstance(consistency, dict):
        errors.append("manifest consistency must be an object")
    else:
        errors.extend(_keyset_errors(consistency, CONSISTENCY_KEYS, "manifest.consistency"))
        if consistency.get("scope") != CONSISTENCY_SCOPE:
            errors.append(f"manifest consistency.scope must be {CONSISTENCY_SCOPE!r}")
        if consistency.get("mode") != CONSISTENCY_MODE:
            errors.append(f"manifest consistency.mode must be {CONSISTENCY_MODE!r}")
        if consistency.get("multi_file_atomic") is not False:
            errors.append("manifest consistency.multi_file_atomic must be false")
        if consistency.get("manifest_written_last_atomically") is not True:
            errors.append(
                "manifest consistency.manifest_written_last_atomically must be true"
            )
        if consistency.get("boundary") != CONSISTENCY_BOUNDARY:
            errors.append("manifest consistency.boundary text is not the v2 boundary")

    tool = manifest.get("tool")
    if not isinstance(tool, dict):
        errors.append("manifest tool must be an object")
    else:
        errors.extend(_keyset_errors(tool, TOOL_KEYS, "manifest.tool"))
        if tool.get("name") != TOOL_NAME:
            errors.append(f"manifest tool.name must be {TOOL_NAME!r}")
        if tool.get("version") != TOOL_VERSION:
            errors.append(f"manifest tool.version must be {TOOL_VERSION!r}")

    revision = manifest.get("source_revision")
    if not isinstance(revision, dict):
        errors.append("manifest source_revision must be an object")
    else:
        errors.extend(_keyset_errors(revision, REVISION_KEYS, "manifest.source_revision"))
        commit = revision.get("git_commit")
        if commit is not None and not (
            isinstance(commit, str) and _HEX40_RE.fullmatch(commit)
        ):
            errors.append("manifest source_revision.git_commit must be 40-hex or null")
        branch = revision.get("git_branch")
        if branch is not None and not _is_str(branch, 128):
            errors.append("manifest source_revision.git_branch must be string<=128 or null")
        dirty = revision.get("git_dirty")
        if dirty is not None and not isinstance(dirty, bool):
            errors.append("manifest source_revision.git_dirty must be boolean or null")

    payloads = manifest.get("payloads")
    valid_entries: list[dict] = []
    if not isinstance(payloads, list):
        errors.append("manifest payloads must be a list")
        payloads = []
    elif not payloads:
        errors.append("manifest payloads must not be empty")
    seen_names: set[str] = set()
    for idx, entry in enumerate(payloads):
        label = f"manifest.payloads[{idx}]"
        if not isinstance(entry, dict):
            errors.append(f"{label} must be an object")
            continue
        e_errors = _keyset_errors(entry, PAYLOAD_KEYS, label)
        name = entry.get("name")
        if not is_safe_snapshot_name(name):
            e_errors.append(f"{label}.name is unsafe: {name!r}")
        elif legacy_key is not None and not is_account_file_name(name, legacy_key):
            e_errors.append(
                f"{label}.name {name!r} is not a known account file for legacy_key "
                f"{legacy_key!r}"
            )
        if isinstance(name, str):
            if name in seen_names:
                e_errors.append(f"duplicate payload entry name: {name}")
            seen_names.add(name)
        sha = entry.get("sha256")
        sha_ok = isinstance(sha, str) and bool(_HEX64_RE.fullmatch(sha))
        if not sha_ok:
            e_errors.append(f"{label}.sha256 must be 64 lowercase hex chars")
        size = entry.get("size")
        size_ok = _is_int(size) and size >= 0
        if not size_ok:
            e_errors.append(f"{label}.size must be a non-negative integer")
        payload = entry.get("payload")
        if sha_ok and payload != f"{PAYLOADS_DIR}/{sha}.json":
            e_errors.append(
                f"{label}.payload must equal {PAYLOADS_DIR}/{sha}.json"
            )
        elif not isinstance(payload, str):
            e_errors.append(f"{label}.payload must be a string")
        errors.extend(e_errors)
        if not e_errors and isinstance(name, str) and sha_ok and size_ok:
            valid_entries.append(entry)

    totals = manifest.get("totals")
    if not isinstance(totals, dict):
        errors.append("manifest totals must be an object")
    else:
        errors.extend(_keyset_errors(totals, TOTALS_KEYS, "manifest.totals"))
        if payloads:
            if totals.get("file_count") != len(payloads) or not _is_int(
                totals.get("file_count")
            ):
                errors.append("manifest totals.file_count does not match payloads")
            total_bytes = sum(
                e.get("size", 0)
                for e in payloads
                if isinstance(e, dict) and _is_int(e.get("size"))
            )
            if totals.get("total_bytes") != total_bytes or not _is_int(
                totals.get("total_bytes")
            ):
                errors.append("manifest totals.total_bytes does not match payloads")

    if payloads and all(
        isinstance(e, dict)
        and isinstance(e.get("name"), str)
        and isinstance(e.get("sha256"), str)
        and _is_int(e.get("size"))
        for e in payloads
    ):
        expected_digest = compute_payload_digest(payloads)
        if manifest.get("payload_digest") != expected_digest:
            errors.append("manifest payload_digest does not match payloads")
    elif not isinstance(manifest.get("payload_digest"), str):
        errors.append("manifest payload_digest must be a string")

    return errors


# ---------------------------------------------------------------------------
# Snapshot validation (touches disk)
# ---------------------------------------------------------------------------


def load_manifest(snap_dir: Path) -> tuple[dict | None, list[str]]:
    """Strictly load manifest.json; returns (manifest_or_None, errors)."""
    errors: list[str] = []
    snap_dir = Path(snap_dir)
    if not snap_dir.exists():
        return None, [f"snapshot directory does not exist: {snap_dir}"]
    if snap_dir.is_symlink():
        return None, ["snapshot directory must not be a symlink"]
    if not snap_dir.is_dir():
        return None, ["snapshot path is not a directory"]
    mpath = snap_dir / MANIFEST_NAME
    if mpath.is_symlink():
        return None, ["manifest.json must not be a symlink"]
    if not mpath.is_file():
        return None, ["missing manifest.json (snapshot not committed)"]
    try:
        size = mpath.stat().st_size
    except OSError as e:
        return None, [f"cannot stat manifest.json: {e}"]
    if size <= 0 or size > MAX_MANIFEST_BYTES:
        return None, [f"manifest.json size out of range: {size}"]
    try:
        raw = mpath.read_bytes()
    except OSError as e:
        return None, [f"cannot read manifest.json: {e}"]
    try:
        manifest = parse_json_strict(raw, "manifest.json")
    except ValueError as e:
        return None, [str(e)]
    if not isinstance(manifest, dict):
        return manifest, ["manifest.json must contain a JSON object"]
    return manifest, errors


def validate_snapshot(snap_dir: Path, verify_hashes: bool = True) -> list[str]:
    """Full fail-closed validation of a v2 snapshot directory."""
    snap_dir = Path(snap_dir)
    manifest, errors = load_manifest(snap_dir)
    if not isinstance(manifest, dict):
        return errors or ["manifest.json must contain a JSON object"]
    errors = manifest_structure_errors(manifest)

    # Root entries: only manifest.json (must be present) and payloads/ allowed.
    allowed_root = {MANIFEST_NAME, PAYLOADS_DIR}
    try:
        root_entries = sorted(snap_dir.iterdir(), key=lambda p: p.name)
    except OSError as e:
        return errors + [f"cannot list snapshot directory: {e}"]
    for p in root_entries:
        if p.name not in allowed_root:
            errors.append(f"unexpected entry in snapshot root: {p.name}")
    payloads_dir = snap_dir / PAYLOADS_DIR
    if payloads_dir.is_symlink():
        errors.append("payloads/ must not be a symlink")
        return errors
    if not payloads_dir.is_dir():
        errors.append("missing payloads/ directory")
        return errors

    # Root manifest itself must be a regular non-symlink file (checked in loader).
    mpath = snap_dir / MANIFEST_NAME
    if not mpath.is_file() or mpath.is_symlink():
        errors.append("manifest.json must be a regular file")

    payloads = manifest.get("payloads")
    if not isinstance(payloads, list):
        return errors

    referenced: dict[str, dict] = {}
    for entry in payloads:
        if not isinstance(entry, dict):
            continue
        sha = entry.get("sha256")
        if not (isinstance(sha, str) and _HEX64_RE.fullmatch(sha)):
            continue
        referenced[f"{sha}.json"] = entry

    try:
        actual_entries = sorted(payloads_dir.iterdir(), key=lambda p: p.name)
    except OSError as e:
        return errors + [f"cannot list payloads directory: {e}"]

    actual_names: set[str] = set()
    for p in actual_entries:
        if p.is_symlink():
            errors.append(f"payloads/{p.name} must not be a symlink")
            continue
        if not p.is_file():
            errors.append(f"unexpected non-file under payloads/: {p.name}")
            continue
        if not _PAYLOAD_FILE_RE.fullmatch(p.name):
            errors.append(f"unexpected file under payloads/: {p.name}")
            continue
        actual_names.add(p.name)

    ref_names = set(referenced)
    for missing in sorted(ref_names - actual_names):
        errors.append(f"missing payload file: {PAYLOADS_DIR}/{missing}")
    for extra in sorted(actual_names - ref_names):
        errors.append(f"unlisted payload file: {PAYLOADS_DIR}/{extra}")

    for fname in sorted(ref_names & actual_names):
        entry = referenced[fname]
        expected_sha = entry.get("sha256")
        expected_size = entry.get("size")
        p = payloads_dir / fname
        if not _is_inside(p, payloads_dir):
            errors.append(f"payload path escapes payloads/: {fname}")
            continue
        try:
            st = p.stat()
        except OSError as e:
            errors.append(f"cannot stat payload {fname}: {e}")
            continue
        if _is_int(expected_size) and st.st_size != expected_size:
            errors.append(
                f"payload size mismatch: {fname} (manifest {expected_size}, actual {st.st_size})"
            )
        if verify_hashes:
            try:
                raw = p.read_bytes()
            except OSError as e:
                errors.append(f"cannot read payload {fname}: {e}")
                continue
            actual_sha = sha256_bytes(raw)
            if actual_sha != expected_sha:
                errors.append(
                    f"payload sha256 mismatch: {fname} (manifest {expected_sha}, actual {actual_sha})"
                )
            if _is_int(expected_size) and len(raw) != expected_size:
                # Already reported above if stat differed; re-check bytes read.
                msg = (
                    f"payload size mismatch: {fname} (manifest {expected_size}, "
                    f"actual {len(raw)})"
                )
                if msg not in errors:
                    errors.append(msg)
            try:
                parse_json_strict(raw, f"payload {fname}")
            except ValueError as e:
                errors.append(str(e))
    return errors


# ---------------------------------------------------------------------------
# Source revision
# ---------------------------------------------------------------------------


def _git(args: list[str]) -> str | None:
    try:
        r = subprocess.run(
            ["git", *args],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if r.returncode != 0:
        return None
    return r.stdout.strip()


def detect_source_revision(mode: str = "git") -> dict:
    if mode == "none":
        return {"git_commit": None, "git_branch": None, "git_dirty": None}
    commit = _git(["rev-parse", "HEAD"]) or None
    if commit is not None and not _HEX40_RE.fullmatch(commit):
        commit = None
    branch = _git(["rev-parse", "--abbrev-ref", "HEAD"]) or None
    if branch is not None and len(branch) > 128:
        branch = branch[:128]
    status = _git(["status", "--porcelain"])
    dirty = None if status is None else bool(status)
    return {"git_commit": commit, "git_branch": branch, "git_dirty": dirty}


# ---------------------------------------------------------------------------
# Create
# ---------------------------------------------------------------------------


def create_snapshot(
    data_dir: Path,
    snapshots_dir: Path,
    account: str,
    name: str,
    *,
    account_id: str,
    kind: str = "manual",
    source: str = "",
    note: str = "",
    created_at_ms: int | None = None,
    protected_override: bool = False,
    allow_pending: bool = False,
    source_revision: str = "git",
    fail_after_payloads: int | None = None,
) -> dict:
    """Capture one account's known save files into a v2 snapshot directory.

    Fails closed: refuses on pending journal (unless allowed), invalid JSON,
    symlinks, existing destination, missing files. On any error no snapshot
    directory is left behind.
    """
    data_dir = Path(data_dir)
    snapshots_dir = Path(snapshots_dir)
    require_safe_account(account)
    require_safe_snapshot_name(name)
    if not is_safe_account_id(account_id):
        raise SnapshotError(f"unsafe account_id: {account_id!r}")
    if kind not in ALLOWED_KINDS:
        raise SnapshotError(f"kind must be one of {list(ALLOWED_KINDS)}")
    if not _is_str(source, 256):
        raise SnapshotError("source must be a string <= 256 chars")
    if not _is_str(note, 1024):
        raise SnapshotError("note must be a string <= 1024 chars")
    if source_revision not in ("git", "none"):
        raise SnapshotError("source_revision must be 'git' or 'none'")
    if created_at_ms is None:
        created_at_ms = int(time.time() * 1000)
    if not _is_int(created_at_ms) or created_at_ms <= 0:
        raise SnapshotError("created_at_ms must be a positive integer")

    if not data_dir.exists() or not data_dir.is_dir() or data_dir.is_symlink():
        raise SnapshotError(f"data directory does not exist or is not a regular directory: {data_dir}")
    if snapshots_dir.exists() and (not snapshots_dir.is_dir() or snapshots_dir.is_symlink()):
        raise SnapshotError(f"snapshots directory is not a regular directory: {snapshots_dir}")
    pending = pending_journals(data_dir, account)
    if pending and not allow_pending:
        raise SnapshotRefusal(
            f"account '{account}' has pending finalize journal(s): {pending}; "
            "retry after login recovery or pass --allow-pending"
        )

    files = account_files(data_dir, account)
    if not files:
        raise SnapshotError(
            f"no known persistent files found for account '{account}' in {data_dir}"
        )

    captured: list[tuple[str, bytes, str]] = []
    payload_bytes: dict[str, bytes] = {}
    for p in files:
        try:
            raw = p.read_bytes()
        except OSError as e:
            raise SnapshotError(f"refusing to snapshot unreadable file {p.name}: {e}")
        try:
            parse_json_strict(raw, p.name)
        except ValueError as e:
            raise SnapshotError(f"refusing to snapshot invalid JSON: {e}")
        digest = sha256_bytes(raw)
        captured.append((p.name, raw, digest))
        payload_bytes.setdefault(digest, raw)

    entries = [
        {
            "name": fname,
            "payload": f"{PAYLOADS_DIR}/{digest}.json",
            "sha256": digest,
            "size": len(raw),
        }
        for fname, raw, digest in sorted(captured, key=lambda t: t[0])
    ]
    protected = bool(protected_override) or protected_name(name) or protected_name(account) or protected_name(account_id)

    dest = snapshots_dir / name
    if dest.exists() or dest.is_symlink():
        raise SnapshotRefusal(f"snapshot destination already exists: {dest}")

    manifest = {
        "format": FORMAT,
        "snapshot_version": SNAPSHOT_VERSION,
        "schema_version": SCHEMA_VERSION,
        "name": name,
        "account": {"account_id": account_id, "legacy_key": account},
        "kind": kind,
        "source": source,
        "provenance_note": note,
        "created_at_ms": created_at_ms,
        "created_at_utc": utc_from_ms(created_at_ms),
        "protected": protected,
        "consistency": {
            "scope": CONSISTENCY_SCOPE,
            "mode": CONSISTENCY_MODE,
            "multi_file_atomic": False,
            "manifest_written_last_atomically": True,
            "boundary": CONSISTENCY_BOUNDARY,
        },
        "tool": {"name": TOOL_NAME, "version": TOOL_VERSION},
        "source_revision": detect_source_revision(source_revision),
        "payloads": entries,
        "totals": {
            "file_count": len(entries),
            "total_bytes": sum(e["size"] for e in entries),
        },
        "payload_digest": compute_payload_digest(entries),
    }

    # Structural self-check before touching disk (no partial writes on bad input).
    pre_errors = manifest_structure_errors(manifest)
    if pre_errors:
        raise SnapshotError("assembled manifest invalid: " + "; ".join(pre_errors))

    try:
        dest.mkdir(parents=True, exist_ok=False)
        payloads_dir = dest / PAYLOADS_DIR
        payloads_dir.mkdir()
        written = 0
        for digest in sorted(payload_bytes):
            raw = payload_bytes[digest]
            target = payloads_dir / f"{digest}.json"
            with target.open("wb") as f:
                f.write(raw)
                _fsync_file(f)
            written += 1
            if fail_after_payloads is not None and written >= fail_after_payloads:
                raise SnapshotError("injected failure before manifest commit")
        _fsync_dir(payloads_dir)
        # Manifest is written LAST and atomically: it is the commit marker.
        atomic_write_bytes(dest / MANIFEST_NAME, manifest_bytes(manifest))
        _fsync_dir(dest)
        errors = validate_snapshot(dest)
        if errors:
            raise SnapshotError("snapshot validation failed after commit: " + "; ".join(errors))
    except BaseException:
        shutil.rmtree(dest, ignore_errors=True)
        raise
    return manifest


# ---------------------------------------------------------------------------
# Inspect
# ---------------------------------------------------------------------------


def inspect_snapshot(snap_dir: Path) -> dict:
    """Return a JSON-serializable summary. Raises SnapshotError if invalid."""
    snap_dir = Path(snap_dir)
    errors = validate_snapshot(snap_dir)
    if errors:
        raise SnapshotError("snapshot invalid: " + "; ".join(errors))
    manifest, _ = load_manifest(snap_dir)
    assert manifest is not None
    return {
        "snapshot_dir": str(snap_dir),
        "format": manifest["format"],
        "snapshot_version": manifest["snapshot_version"],
        "schema_version": manifest["schema_version"],
        "name": manifest["name"],
        "account": manifest["account"],
        "kind": manifest["kind"],
        "source": manifest["source"],
        "provenance_note": manifest["provenance_note"],
        "created_at_ms": manifest["created_at_ms"],
        "created_at_utc": manifest["created_at_utc"],
        "protected": manifest["protected"],
        "source_revision": manifest["source_revision"],
        "consistency": manifest["consistency"],
        "tool": manifest["tool"],
        "totals": manifest["totals"],
        "payload_digest": manifest["payload_digest"],
        "files": [
            {
                "name": e["name"],
                "sha256": e["sha256"],
                "size": e["size"],
                "payload": e["payload"],
            }
            for e in manifest["payloads"]
        ],
        "valid": True,
    }


# ---------------------------------------------------------------------------
# Restore
# ---------------------------------------------------------------------------


def map_account_file_name(name: str, src_account: str, dst_account: str) -> str:
    """Rename a known account file from src_account to dst_account."""
    if src_account == dst_account:
        return name
    suffix = None
    for cand in (".json.bak", ".json"):
        if name.endswith(cand):
            suffix = cand
            break
    if suffix is None:
        raise SnapshotError(f"cannot remap unknown file name: {name!r}")
    stem = name[: -len(suffix)]
    for family in SAVE_FAMILIES:
        if stem == f"{family}_{src_account}":
            return f"{family}_{dst_account}{suffix}"
    for sub in PROGRESS_SUBFILES:
        if stem == f"progress_{src_account}_{sub}":
            return f"progress_{dst_account}_{sub}{suffix}"
    raise SnapshotError(f"cannot remap file name {name!r} from {src_account!r}")


def _unique_rollback_dir(data_dir: Path, root: Path | None) -> Path:
    base = Path(root) if root is not None else data_dir
    stamp = time.strftime("%Y%m%d-%H%M%S")
    for i in range(100):
        cand = base / f"{ROLLBACK_PREFIX}{stamp}_{os.getpid()}_{i}"
        if not cand.exists():
            return cand
    raise SnapshotError("could not allocate a unique rollback directory")


def _cleanup_tmp_files(data_dir: Path, names: list[str]) -> None:
    for name in names:
        tmp = data_dir / f".{name}.tmp_{os.getpid()}"
        try:
            if tmp.exists() or tmp.is_symlink():
                tmp.unlink()
        except OSError:
            pass


def _verify_targets(data_dir: Path, plan: list[dict]) -> list[str]:
    errors = []
    for item in plan:
        target = data_dir / item["target_name"]
        if target.is_symlink():
            errors.append(f"target is a symlink: {item['target_name']}")
            continue
        if not target.is_file():
            errors.append(f"missing target after write: {item['target_name']}")
            continue
        try:
            raw = target.read_bytes()
        except OSError as e:
            errors.append(f"unreadable target {item['target_name']}: {e}")
            continue
        if len(raw) != item["size"]:
            errors.append(f"post-write size mismatch: {item['target_name']}")
        elif sha256_bytes(raw) != item["sha256"]:
            errors.append(f"post-write sha256 mismatch: {item['target_name']}")
        else:
            try:
                parse_json_strict(raw, item["target_name"])
            except ValueError as e:
                errors.append(f"post-write JSON invalid: {e}")
    return errors


def _rollback_restore(
    data_dir: Path,
    originals: dict[str, tuple[bool, bytes | None]],
    touched: list[str],
) -> dict:
    """Restore every touched target to its pre-restore state."""
    problems: list[str] = []
    restored: list[dict] = []
    for fname in reversed(touched):
        existed, original = originals[fname]
        target = data_dir / fname
        try:
            if existed and original is not None:
                atomic_write_bytes(target, original)
                if (
                    not target.is_file()
                    or sha256_file(target) != sha256_bytes(original)
                    or target.stat().st_size != len(original)
                ):
                    problems.append(f"rollback verification failed: {fname}")
                else:
                    restored.append({"name": fname, "action": "reverted"})
            else:
                if target.exists() or target.is_symlink():
                    target.unlink()
                if target.exists():
                    problems.append(f"rollback removal failed: {fname}")
                else:
                    restored.append({"name": fname, "action": "removed"})
        except OSError as e:
            problems.append(f"rollback error for {fname}: {e}")
    return {
        "rollback_ok": not problems,
        "rollback_actions": restored,
        "rollback_problems": problems,
    }


def restore_snapshot(
    snap_dir: Path,
    data_dir: Path,
    *,
    to_account: str | None = None,
    allow_protected: bool = False,
    allow_pending: bool = False,
    rollback_parent: Path | None = None,
    fail_after_writes: int | None = None,
    dry_run: bool = False,
) -> dict:
    """Restore a validated v2 snapshot into ``data_dir`` (same or remapped key).

    Pre-restore backup is written under ``<data_dir>/.pre_snapshot_v2_restore_*``
    before any target change. On any write/verification failure every touched
    target is rolled back and SnapshotError is raised with details attached.
    """
    snap_dir = Path(snap_dir)
    data_dir = Path(data_dir)

    errors = validate_snapshot(snap_dir)
    if errors:
        raise SnapshotError("refusing to restore invalid snapshot: " + "; ".join(errors))
    manifest, _ = load_manifest(snap_dir)
    assert manifest is not None
    payload_digest_before = manifest["payload_digest"]
    legacy_key = manifest["account"]["legacy_key"]
    target_account = legacy_key if to_account is None else to_account
    require_safe_account(target_account)

    if manifest["protected"] and not allow_protected:
        raise SnapshotRefusal(
            "snapshot is protected; refusing restore without --allow-protected"
        )
    if protected_name(target_account) and not allow_protected:
        raise SnapshotRefusal(
            f"target account {target_account!r} is protected; refusing restore "
            "without --allow-protected"
        )
    if not data_dir.exists() or not data_dir.is_dir() or data_dir.is_symlink():
        raise SnapshotError(f"data directory does not exist or is not a regular directory: {data_dir}")
    pending = pending_journals(data_dir, target_account)
    if pending and not allow_pending:
        raise SnapshotRefusal(
            f"target account '{target_account}' has pending finalize journal(s): "
            f"{pending}; refusing restore without --allow-pending"
        )

    plan: list[dict] = []
    seen_targets: set[str] = set()
    for entry in sorted(manifest["payloads"], key=lambda e: e["name"]):
        target_name = map_account_file_name(entry["name"], legacy_key, target_account)
        if not is_account_file_name(target_name, target_account):
            raise SnapshotError(
                f"mapped target name {target_name!r} is not a known account file for "
                f"{target_account!r}"
            )
        if target_name in seen_targets:
            raise SnapshotError(f"duplicate restore target: {target_name}")
        seen_targets.add(target_name)
        plan.append(
            {
                "source_name": entry["name"],
                "target_name": target_name,
                "payload": snap_dir / entry["payload"],
                "sha256": entry["sha256"],
                "size": entry["size"],
            }
        )

    # Refuse to touch symlinked targets or leftover temp collisions.
    for item in plan:
        target = data_dir / item["target_name"]
        if target.is_symlink():
            raise SnapshotError(f"refusing to restore over symlink: {item['target_name']}")
        if target.exists() and not target.is_file():
            raise SnapshotError(
                f"refusing to restore over non-file target: {item['target_name']}"
            )

    if dry_run:
        return {
            "snapshot": str(snap_dir),
            "snapshot_name": manifest["name"],
            "legacy_key": legacy_key,
            "target_account": target_account,
            "data_dir": str(data_dir),
            "dry_run": True,
            "files": [
                {
                    "source_name": it["source_name"],
                    "target_name": it["target_name"],
                    "sha256": it["sha256"],
                    "size": it["size"],
                    "exists_in_target": (data_dir / it["target_name"]).exists(),
                }
                for it in plan
            ],
        }

    # Re-read and re-verify payload bytes before any write (TOCTOU guard).
    for item in plan:
        try:
            raw = item["payload"].read_bytes()
        except OSError as e:
            raise SnapshotError(f"cannot read payload for {item['source_name']}: {e}")
        if len(raw) != item["size"] or sha256_bytes(raw) != item["sha256"]:
            raise SnapshotError(f"payload changed during restore: {item['source_name']}")
        item["bytes"] = raw

    rollback_dir = _unique_rollback_dir(data_dir, rollback_parent)
    rollback_records = []
    originals: dict[str, tuple[bool, bytes | None]] = {}
    try:
        rollback_dir.mkdir(parents=True, exist_ok=False)
        for item in plan:
            target = data_dir / item["target_name"]
            if target.exists():
                existing = target.read_bytes()
                originals[item["target_name"]] = (True, existing)
                with (rollback_dir / item["target_name"]).open("wb") as f:
                    f.write(existing)
                    _fsync_file(f)
                rollback_records.append(
                    {
                        "name": item["target_name"],
                        "existed": True,
                        "sha256": sha256_bytes(existing),
                        "size": len(existing),
                    }
                )
            else:
                originals[item["target_name"]] = (False, None)
                rollback_records.append(
                    {"name": item["target_name"], "existed": False, "sha256": None, "size": 0}
                )
        rollback_manifest = {
            "format": "tinsley-snapshot-v2-rollback",
            "snapshot_name": manifest["name"],
            "snapshot_payload_digest": payload_digest_before,
            "legacy_key": legacy_key,
            "target_account": target_account,
            "rollback_created_ms": int(time.time() * 1000),
            "entries": rollback_records,
        }
        atomic_write_bytes(
            rollback_dir / "rollback_manifest.json",
            (json.dumps(rollback_manifest, indent=2, sort_keys=True) + "\n").encode("utf-8"),
        )
        _fsync_dir(rollback_dir)
    except BaseException as e:
        shutil.rmtree(rollback_dir, ignore_errors=True)
        raise SnapshotError(f"failed to stage pre-restore backup: {e}")

    touched: list[str] = []
    try:
        written = 0
        for item in plan:
            target = data_dir / item["target_name"]
            atomic_write_bytes(target, item["bytes"])
            touched.append(item["target_name"])
            written += 1
            if fail_after_writes is not None and written >= fail_after_writes:
                raise SnapshotError(
                    f"injected failure after {written} write(s) (test failpoint)"
                )
        post_errors = _verify_targets(data_dir, plan)
        if post_errors:
            raise SnapshotError("post-write verification failed: " + "; ".join(post_errors))
        # Source immutability: snapshot must still validate byte-for-byte.
        if validate_snapshot(snap_dir):
            raise SnapshotError("snapshot directory changed during restore")
        after, _ = load_manifest(snap_dir)
        if after is None or after.get("payload_digest") != payload_digest_before:
            raise SnapshotError("snapshot payload digest changed during restore")
    except BaseException as exc:
        _cleanup_tmp_files(data_dir, [it["target_name"] for it in plan])
        rb = _rollback_restore(data_dir, originals, touched)
        exc_type = SnapshotError if isinstance(exc, SnapshotError) else SnapshotError
        msg = (
            f"restore failed: {exc}; rollback_ok={rb['rollback_ok']}"
            f"{'' if rb['rollback_ok'] else ' problems=' + '; '.join(rb['rollback_problems'])}"
        )
        err = exc_type(msg)
        err.details = {  # type: ignore[attr-defined]
            "snapshot": str(snap_dir),
            "target_account": target_account,
            "rollback_dir": str(rollback_dir),
            "rollback_ok": rb["rollback_ok"],
            "rollback": rb,
            "written_before_failure": list(touched),
        }
        raise err from exc

    return {
        "snapshot": str(snap_dir),
        "snapshot_name": manifest["name"],
        "legacy_key": legacy_key,
        "target_account": target_account,
        "data_dir": str(data_dir),
        "restored_files": [
            {
                "name": it["target_name"],
                "source_name": it["source_name"],
                "sha256": it["sha256"],
                "size": it["size"],
                "status": "ok",
            }
            for it in plan
        ],
        "pre_existing_files": sum(1 for it in plan if originals[it["target_name"]][0]),
        "rollback_dir": str(rollback_dir),
        "rollback_entries": rollback_records,
        "post_write_verified": True,
        "snapshot_intact": True,
    }


# ---------------------------------------------------------------------------
# Reconcile
# ---------------------------------------------------------------------------


def reconcile_snapshot(
    snap_dir: Path,
    data_dir: Path,
    *,
    to_account: str | None = None,
) -> dict:
    """Compare a snapshot against the live account files in ``data_dir``."""
    snap_dir = Path(snap_dir)
    data_dir = Path(data_dir)
    report: dict = {
        "snapshot": str(snap_dir),
        "data_dir": str(data_dir),
        "snapshot_valid": False,
        "in_sync": False,
        "errors": [],
        "files": [],
        "extra_files": [],
        "pending_journal": [],
    }
    errors = validate_snapshot(snap_dir)
    if errors:
        report["errors"] = errors
        return report
    manifest, _ = load_manifest(snap_dir)
    assert manifest is not None
    report["snapshot_valid"] = True
    legacy_key = manifest["account"]["legacy_key"]
    target_account = legacy_key if to_account is None else to_account
    report["snapshot_name"] = manifest["name"]
    report["account"] = manifest["account"]
    report["legacy_key"] = legacy_key
    report["target_account"] = target_account
    report["protected"] = manifest["protected"]
    if not is_safe_account(target_account):
        report["errors"].append(f"unsafe target account: {target_account!r}")
        return report
    if not data_dir.exists() or not data_dir.is_dir() or data_dir.is_symlink():
        report["errors"].append(f"data directory does not exist: {data_dir}")
        return report
    try:
        pending = pending_journals(data_dir, target_account)
    except SnapshotError as e:
        report["errors"].append(str(e))
        pending = []
    report["pending_journal"] = pending

    expected_names: dict[str, dict] = {}
    for entry in sorted(manifest["payloads"], key=lambda e: e["name"]):
        target_name = map_account_file_name(entry["name"], legacy_key, target_account)
        expected_names[target_name] = entry
        target = data_dir / target_name
        item = {
            "name": target_name,
            "source_name": entry["name"],
            "expected_sha256": entry["sha256"],
            "expected_size": entry["size"],
            "status": "missing",
            "actual_sha256": None,
            "actual_size": None,
        }
        if target.is_symlink():
            item["status"] = "symlink_refused"
        elif target.is_file():
            raw = target.read_bytes()
            item["actual_sha256"] = sha256_bytes(raw)
            item["actual_size"] = len(raw)
            try:
                parse_json_strict(raw, target_name)
            except ValueError:
                item["status"] = "invalid_json"
            else:
                if item["actual_sha256"] == entry["sha256"] and len(raw) == entry["size"]:
                    item["status"] = "match"
                else:
                    item["status"] = "differs"
        report["files"].append(item)

    actual_known = []
    try:
        actual_known = sorted(p.name for p in account_files(data_dir, target_account))
    except SnapshotError as e:
        report["errors"].append(str(e))
    report["extra_files"] = sorted(set(actual_known) - set(expected_names))
    report["missing_files"] = sorted(
        it["name"] for it in report["files"] if it["status"] == "missing"
    )
    report["differing_files"] = sorted(
        it["name"]
        for it in report["files"]
        if it["status"] not in ("match", "missing")
    )
    report["rollback_dirs"] = sorted(
        p.name
        for p in data_dir.iterdir()
        if p.is_dir() and p.name.startswith(ROLLBACK_PREFIX)
    )
    report["in_sync"] = (
        not report["errors"]
        and all(it["status"] == "match" for it in report["files"])
        and not report["extra_files"]
        and not report["pending_journal"]
    )
    return report


# ---------------------------------------------------------------------------
# Selftest
# ---------------------------------------------------------------------------


def selftest() -> int:
    """Self-contained selftest in a temp dir; never touches real data/."""
    with tempfile.TemporaryDirectory(prefix="tinsley_snapshot_v2_selftest_") as td:
        base = Path(td)
        data = base / "data"
        snaps = base / "snapshots"
        data.mkdir()
        snaps.mkdir()
        account = "selftestacct"
        account_id = "00000000-0000-4000-8000-00000000a002"
        (data / f"progress_{account}.json").write_text(
            json.dumps({"account": account, "task_id": 1, "step": 2}), encoding="utf-8"
        )
        (data / f"progress_{account}_chars.json").write_text(
            json.dumps({"chars": [{"id": 1}]}), encoding="utf-8"
        )
        (data / f"ach_{account}.json").write_text("{\"ach\": []}", encoding="utf-8")
        (data / f"progress_{account}.json.bak").write_text("{\"old\": true}", encoding="utf-8")
        # Excluded artifacts that must never be captured:
        (data / f"progress_{account}.json.pre_edit").write_text("{}", encoding="utf-8")
        (data / f"progress_{account}.json.tmp").write_text("{}", encoding="utf-8")
        (data / f".hidden_{account}.json").write_text("{}", encoding="utf-8")
        (data / f"progress_other.json").write_text("{}", encoding="utf-8")
        (data / f"wallet_{account}.json").write_text("not json", encoding="utf-8")

        # Invalid JSON in a known account file must refuse create.
        try:
            create_snapshot(
                data, snaps, account, "should_fail", account_id=account_id,
                created_at_ms=1700000000000, source_revision="none",
            )
            raise AssertionError("expected refusal for invalid JSON")
        except SnapshotError:
            pass
        (data / f"wallet_{account}.json").unlink()

        # A pending finalize journal refuses create unless --allow-pending.
        (data / f"txn_{account}_finalize.json").write_text("{}", encoding="utf-8")
        try:
            create_snapshot(
                data, snaps, account, "should_fail_pending", account_id=account_id,
                created_at_ms=1700000000000, source_revision="none",
            )
            raise AssertionError("expected pending journal refusal")
        except SnapshotRefusal:
            pass
        (data / f"txn_{account}_finalize.json").unlink()

        manifest = create_snapshot(
            data, snaps, account, "snap1", account_id=account_id,
            kind="synthetic_fixture", source="selftest",
            created_at_ms=1700000000000, source_revision="none",
        )
        names = sorted(e["name"] for e in manifest["payloads"])
        assert names == sorted([
            f"ach_{account}.json",
            f"progress_{account}.json",
            f"progress_{account}.json.bak",
            f"progress_{account}_chars.json",
        ]), names
        assert manifest["snapshot_version"] == 2 and manifest["schema_version"] == 2
        assert manifest["protected"] is False
        snap = snaps / "snap1"
        assert validate_snapshot(snap) == [], validate_snapshot(snap)
        assert inspect_snapshot(snap)["valid"] is True

        # Tamper: payload byte change -> sha mismatch.
        victim = sorted((snap / "payloads").iterdir())[0]
        saved = victim.read_bytes()
        victim.write_bytes(saved + b" ")
        assert any("sha256 mismatch" in e for e in validate_snapshot(snap))
        victim.write_bytes(saved)
        assert validate_snapshot(snap) == []

        # Restore into a fresh data dir and reconcile.
        target = base / "restore_target"
        target.mkdir()
        (target / f"progress_{account}.json").write_text("{\"stale\": 1}", encoding="utf-8")
        result = restore_snapshot(snap, target)
        assert result["post_write_verified"] is True
        assert Path(result["rollback_dir"]).is_dir()
        rep = reconcile_snapshot(snap, target)
        assert rep["in_sync"] is True, rep
        assert (target / f"progress_{account}.json").read_bytes() == (
            data / f"progress_{account}.json"
        ).read_bytes()

        # Source data dir untouched by create.
        assert (data / f"progress_{account}.json.pre_edit").exists()

        # Protected snapshot refused on restore without override.
        prot = snaps / "tester5_protected"
        create_snapshot(
            data, snaps, account, "tester5_protected", account_id=account_id,
            created_at_ms=1700000000000, source_revision="none",
        )
        assert (prot / "manifest.json").exists()
        try:
            restore_snapshot(prot, target)
            raise AssertionError("expected protected refusal")
        except SnapshotRefusal:
            pass

        # Corrupt manifest refused.
        (snaps / "snap1" / "manifest.json").write_text("{", encoding="utf-8")
        assert validate_snapshot(snap), "corrupt manifest must fail validation"

    print("snapshot_v2 selftest PASS")
    return 0


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _print_json(obj) -> None:
    print(json.dumps(obj, indent=2, sort_keys=True))


def _err(msg: str) -> None:
    print(f"error: {msg}", file=sys.stderr)


def cmd_create(args) -> int:
    kind = {"synthetic": "synthetic_fixture", "natural": "natural_progression"}.get(
        args.kind, args.kind
    )
    try:
        manifest = create_snapshot(
            Path(args.data_dir),
            Path(args.snapshots_dir),
            args.account,
            args.name or f"{args.account}_{time.strftime('%Y%m%d-%H%M%S')}",
            account_id=args.account_id,
            kind=kind,
            source=args.source or "",
            note=args.note or "",
            created_at_ms=args.created_at_ms,
            protected_override=args.protected,
            allow_pending=args.allow_pending,
            source_revision="none" if args.source_revision == "none" else "git",
        )
    except SnapshotError as e:
        _err(str(e))
        return 2 if isinstance(e, SnapshotRefusal) else 1
    print(
        f"created snapshot '{manifest['name']}' for account "
        f"{manifest['account']['account_id']} (legacy {manifest['account']['legacy_key']}): "
        f"{manifest['totals']['file_count']} files, {manifest['totals']['total_bytes']} bytes, "
        f"protected={manifest['protected']}"
    )
    return 0


def cmd_validate(args) -> int:
    errors = validate_snapshot(Path(args.snapshot))
    if args.json:
        _print_json({"snapshot": args.snapshot, "valid": not errors, "errors": errors})
    else:
        if errors:
            print(f"INVALID: {args.snapshot}")
            for e in errors:
                print(f"  - {e}")
        else:
            print(f"VALID: {args.snapshot}")
    return 1 if errors else 0


def cmd_inspect(args) -> int:
    try:
        summary = inspect_snapshot(Path(args.snapshot))
    except SnapshotError as e:
        _err(str(e))
        return 1
    if args.json:
        _print_json(summary)
    else:
        print(f"snapshot:        {summary['snapshot_dir']}")
        print(f"name:            {summary['name']}")
        print(f"format/version:  {summary['format']} v{summary['snapshot_version']} (schema {summary['schema_version']})")
        print(f"account_id:      {summary['account']['account_id']}")
        print(f"legacy_key:      {summary['account']['legacy_key']}")
        print(f"kind/source:     {summary['kind']} / {summary['source']!r}")
        print(f"created_at_ms:   {summary['created_at_ms']} ({summary['created_at_utc']})")
        print(f"protected:       {summary['protected']}")
        print(f"source_revision: {summary['source_revision']}")
        print(f"totals:          {summary['totals']['file_count']} files, {summary['totals']['total_bytes']} bytes")
        print(f"payload_digest:  {summary['payload_digest']}")
        print("files:")
        for f in summary["files"]:
            print(f"  {f['size']:>10}  {f['sha256'][:12]}  {f['name']}  <- {f['payload']}")
    return 0


def cmd_restore(args) -> int:
    try:
        result = restore_snapshot(
            Path(args.snapshot),
            Path(args.data_dir),
            to_account=args.to_account,
            allow_protected=args.allow_protected,
            allow_pending=args.allow_pending,
            rollback_parent=Path(args.rollback_parent) if args.rollback_parent else None,
            fail_after_writes=args.fail_after_write,
            dry_run=args.dry_run,
        )
    except SnapshotError as e:
        _err(str(e))
        details = getattr(e, "details", None)
        if details:
            _print_json(details)
        return 2 if isinstance(e, SnapshotRefusal) else 1
    if args.json or args.dry_run:
        _print_json(result)
    else:
        print(
            f"restored '{result['snapshot_name']}' -> account {result['target_account']} "
            f"in {result['data_dir']}: {len(result['restored_files'])} files verified"
        )
        print(f"pre-existing files backed up: {result['pre_existing_files']}")
        print(f"rollback dir: {result['rollback_dir']}")
    return 0


def cmd_reconcile(args) -> int:
    report = reconcile_snapshot(
        Path(args.snapshot), Path(args.data_dir), to_account=args.to_account
    )
    if args.json:
        _print_json(report)
    else:
        if not report["snapshot_valid"]:
            print("INVALID snapshot; reconcile aborted:")
            for e in report["errors"]:
                print(f"  - {e}")
        else:
            status = "IN_SYNC" if report["in_sync"] else "DRIFT"
            print(f"{status}: snapshot '{report['snapshot_name']}' vs account "
                  f"{report['target_account']} in {report['data_dir']}")
            for it in report["files"]:
                print(f"  {it['status']:<14} {it['name']}")
            for extra in report["extra_files"]:
                print(f"  extra_in_target {extra}")
            for j in report["pending_journal"]:
                print(f"  pending_journal {j}")
            for e in report["errors"]:
                print(f"  error: {e}")
    if not report["snapshot_valid"] or report["errors"]:
        return 1
    return 0 if report["in_sync"] else 2


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(
        prog="snapshot_v2.py",
        description="Tinsley account snapshot format v2: create/validate/inspect/restore/reconcile.",
    )
    sub = ap.add_subparsers(dest="command", required=True)

    c = sub.add_parser("create", help="capture one account into a new v2 snapshot")
    c.add_argument("--data-dir", required=True, help="directory holding account save files")
    c.add_argument("--snapshots-dir", required=True, help="parent directory for snapshots")
    c.add_argument("--account", required=True, help="legacy account key used in file names")
    c.add_argument("--account-id", required=True, help="explicit account identity (e.g. UUID)")
    c.add_argument("--name", default=None, help="snapshot name (default: <account>_<timestamp>)")
    c.add_argument("--kind", default="manual",
                   choices=list(ALLOWED_KINDS) + ["synthetic", "natural"],
                   help="snapshot kind ('synthetic'->synthetic_fixture, 'natural'->natural_progression)")
    c.add_argument("--source", default="", help="capture source label")
    c.add_argument("--note", default="", help="provenance note")
    c.add_argument("--protected", action="store_true", help="force manifest protected=true")
    c.add_argument("--allow-pending", action="store_true", help="allow capture with finalize journal")
    c.add_argument("--created-at-ms", type=int, default=None, help="override created_at_ms (tests)")
    c.add_argument("--source-revision", default="git", choices=("git", "none"))
    c.set_defaults(func=cmd_create)

    v = sub.add_parser("validate", help="fail-closed validation of a snapshot directory")
    v.add_argument("snapshot")
    v.add_argument("--json", action="store_true")
    v.set_defaults(func=cmd_validate)

    i = sub.add_parser("inspect", help="print a validated snapshot summary")
    i.add_argument("snapshot")
    i.add_argument("--json", action="store_true")
    i.set_defaults(func=cmd_inspect)

    r = sub.add_parser("restore", help="restore a snapshot into a data directory with rollback")
    r.add_argument("--snapshot", required=True)
    r.add_argument("--data-dir", required=True)
    r.add_argument("--to-account", default=None, help="remap legacy key to another account")
    r.add_argument("--allow-protected", action="store_true")
    r.add_argument("--allow-pending", action="store_true")
    r.add_argument("--rollback-parent", default=None, help="parent dir for rollback backup")
    r.add_argument("--dry-run", action="store_true")
    r.add_argument("--fail-after-write", type=int, default=None,
                   help="TEST ONLY: inject failure after N writes to exercise rollback")
    r.add_argument("--json", action="store_true")
    r.set_defaults(func=cmd_restore)

    rc = sub.add_parser("reconcile", help="compare snapshot vs live account files")
    rc.add_argument("--snapshot", required=True)
    rc.add_argument("--data-dir", required=True)
    rc.add_argument("--to-account", default=None)
    rc.add_argument("--json", action="store_true")
    rc.set_defaults(func=cmd_reconcile)

    s = sub.add_parser("selftest", help="run temp-dir selftest")
    s.set_defaults(func=lambda _a: selftest())
    return ap


def main(argv=None) -> int:
    args = build_parser().parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Development-only account checkpoint manager for Tinsley.

Snapshots complete per-account persistent state (progress, progression, roster,
guide, achievements, world, collection, mail, etc.) into an inspectable directory
with provenance and SHA-256 hashes. Clones and restores are intended only for
designated test accounts; natural tester accounts and pre-Blueprint snapshots
are protected by default.

This is a development tool. It never talks to the live game protocol and does not
fabricate quest progress: it only copies and validates existing account files.

Safety model (mirrors the Rust Blueprint archive behaviour):
  * Account and checkpoint names are strictly validated; unsafe names (path
    separators, '..', non-ASCII, hidden names, over-long names) are refused
    instead of silently sanitized.
  * Protected naming rule: a name is protected when it contains
    ``pre_blueprint``, ``tester5`` or ``protected`` (case-insensitive), or
    contains ``tester1``..``tester4`` as an alphanumeric-delimited token
    (``tester1``, ``tester1_snap`` and ``qa_tester1`` are protected;
    ``tester10`` is not). Protected clone targets, restore targets and auto
    snapshots are refused, and restoring/cloning FROM a protected checkpoint
    is refused, unless the operator passes the explicit ``--allow-protected``
    override. A manifest ``protected: true`` also protects a checkpoint; an
    old manifest ``protected: false`` can never clear name-based protection.
  * Only exact known save families for the account are captured; ``.pre_*``,
    ``.tmp``, hidden files, ``txn_*`` journals and unknown suffixes are ignored.
  * A pending finalize journal (``txn_<account>_finalize.json``) refuses
    create, clone and restore for that account unless ``--allow-pending`` is
    given. Refusal happens before any target write or checkpoint creation.
  * All captured/snapshot JSON (``.json`` and ``.json.bak``) must parse before
    any write; manifests and optional ``SHA256SUMS.txt`` must agree; restores
    and clones stage and validate everything first and roll back on failure.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DATA = ROOT / "data"
DEFAULT_CHECKPOINTS = DEFAULT_DATA / "checkpoints"
PROTECTED_ACCOUNTS = {"tester1", "tester2", "tester3", "tester4", "tester5"}
FIXTURE_PREFIXES = ("itest", "cp_", "checkpoint_", "auto_")
SNAPSHOT_VERSION = 1
MAX_NAME_LEN = 96
ROLLBACK_DIR_NAME = "_rollback"
RESERVED_CHECKPOINT_NAMES = {ROLLBACK_DIR_NAME}

# Exact per-account save families shared with the Rust Blueprint loader:
#   <family>_<account>.json(.bak)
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
# Additional per-account progress sidecars:
#   progress_<account>_{chars,team,mails}.json(.bak)
PROGRESS_SUBFILES = ("chars", "team", "mails")

_ACCOUNT_RE = re.compile(r"^[A-Za-z0-9_-]+$")
_NAME_RE = re.compile(r"^[A-Za-z0-9_.-]+$")
_HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")
_TESTER_TOKEN_RE = re.compile(r"(?<![a-z0-9])tester[1-4](?![a-z0-9])")
_SUMS_LINE_RE = re.compile(r"^([0-9a-fA-F]{64})\s+\*?(.+)$")


def is_safe_account(account: str) -> bool:
    """True for a non-empty <=96 char ASCII [A-Za-z0-9_-] account name."""
    return (
        isinstance(account, str)
        and 0 < len(account) <= MAX_NAME_LEN
        and bool(_ACCOUNT_RE.fullmatch(account))
    )


def is_safe_name(name: str) -> bool:
    """True for a safe checkpoint name.

    Non-empty, <=96 chars, only ASCII [A-Za-z0-9_.-], no '..', no path
    separators and never starting with '.'.
    """
    if not isinstance(name, str) or not name or len(name) > MAX_NAME_LEN:
        return False
    if name.startswith(".") or ".." in name:
        return False
    if "/" in name or "\\" in name:
        return False
    return bool(_NAME_RE.fullmatch(name))


def require_safe_account(account: str) -> str:
    if not is_safe_account(account):
        raise SystemExit(
            f"unsafe account name {account!r}: must be 1-{MAX_NAME_LEN} ASCII [A-Za-z0-9_-] characters"
        )
    return account


def require_safe_checkpoint_name(name: str) -> str:
    if not is_safe_name(name):
        raise SystemExit(
            f"unsafe checkpoint name {name!r}: must be 1-{MAX_NAME_LEN} ASCII [A-Za-z0-9_.-] characters, "
            "no '..', no path separators and not start with '.'"
        )
    if name in RESERVED_CHECKPOINT_NAMES:
        raise SystemExit(f"checkpoint name {name!r} is reserved")
    return name


def safe_account(account: str) -> str:
    """Compatibility helper for already-validated internal callers.

    Never sanitizes: an unsafe account is refused instead of being mapped to a
    different name.
    """
    return require_safe_account(account)


def protected_name(name: str) -> bool:
    """Unified protection predicate for account and checkpoint names."""
    if not isinstance(name, str):
        return False
    lower = name.lower()
    if "pre_blueprint" in lower or "tester5" in lower or "protected" in lower:
        return True
    return bool(_TESTER_TOKEN_RE.search(lower))


def checkpoint_protected(name: str, manifest: dict | None = None) -> bool:
    """Union of the name rule and an explicit manifest ``protected: true``.

    An old manifest with ``protected: false`` (or no field) cannot clear
    name-based protection.
    """
    if protected_name(name):
        return True
    return isinstance(manifest, dict) and manifest.get("protected") is True


def is_account_file_name(name: str, account: str) -> bool:
    """Exact selector for the known save families of ``account``.

    Excludes hidden/dot files, txn_ journals, .tmp/.pre_* artifacts and any
    suffix other than .json or .json.bak. Prevents selector collisions such as
    progress_qa_bob.json belonging to bob or progress_ann_extra.json belonging
    to ann.
    """
    if not is_safe_account(account):
        return False
    if not isinstance(name, str) or not name or name.startswith("."):
        return False
    if ".." in name or "/" in name or "\\" in name:
        return False
    if name.startswith("txn_"):
        # Journals are transient transaction state, never part of a snapshot.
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
    require_safe_account(account)
    out: list[Path] = []
    if not data_dir.is_dir():
        return out
    for p in sorted(data_dir.iterdir()):
        if not p.is_file():
            continue
        if is_account_file_name(p.name, account):
            out.append(p)
    return out


def pending_journal_path(data_dir: Path, account: str) -> Path:
    require_safe_account(account)
    return data_dir / make_txn_pattern(account)


def pending_journals(data_dir: Path, account: str) -> list[str]:
    path = pending_journal_path(data_dir, account)
    return [path.name] if path.exists() else []


def refuse_pending(data_dir: Path, account: str, allow_pending: bool) -> None:
    pending = pending_journals(data_dir, account)
    if pending and not allow_pending:
        raise SystemExit(
            f"account '{account}' has pending finalize journal(s): {pending}; "
            "retry after login recovery or pass --allow-pending"
        )


def sha256_bytes(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def validate_json_bytes(raw: bytes, label: str) -> None:
    try:
        json.loads(raw.decode("utf-8"))
    except Exception as e:
        raise SystemExit(f"{label}: invalid JSON: {e}")


def snapshot_summary(files: dict[str, Path], account: str = "") -> dict:
    if account:
        require_safe_account(account)
    safe = account
    progress_name = f"progress_{safe}.json" if safe else ""
    prog_name = f"prog_{safe}.json" if safe else ""
    summary = {
        "files": sorted(files),
        "task_id": None,
        "step_idx": None,
        "step_id": None,
        "map_id": None,
        "role_id": None,
        "role_name": None,
        "item_stack_count": None,
        "motive_count": None,
        "story_finished_tasks": [],
    }
    for name, path in files.items():
        if name == progress_name:
            try:
                p = json.loads(path.read_text(encoding="utf-8"))
            except Exception:
                continue
            if not isinstance(p, dict):
                continue
            summary["role_id"] = p.get("role_id")
            summary["role_name"] = p.get("role_name")
            summary["map_id"] = p.get("map_id")
            t = p.get("task") or {}
            if not isinstance(t, dict):
                t = {}
            summary["task_id"] = t.get("task_id")
            summary["step_idx"] = t.get("step_idx")
            summary["story_finished_tasks"] = [x[0] if isinstance(x, list) else x for x in (t.get("finished") or [])]
            summary["item_stack_count"] = len(p.get("items") or [])
        if name == prog_name:
            try:
                p = json.loads(path.read_text(encoding="utf-8"))
            except Exception:
                continue
            if not isinstance(p, dict):
                continue
            summary["motive_count"] = len(p.get("motives") or {})
            summary["side_task_ids"] = sorted((p.get("side_tasks") or {}).keys())
            summary["completed_tasks"] = p.get("completed_tasks") or []
    return summary


def find_step_id(data_dir: Path, task_id, step_idx) -> str | None:
    try:
        tasks = json.loads((data_dir / "tasks.json").read_text(encoding="utf-8"))
        tdef = tasks["tasks"].get(str(task_id))
        if tdef and isinstance(step_idx, int) and 0 <= step_idx < len(tdef.get("steps", [])):
            return str(tdef["steps"][step_idx])
    except Exception:
        return None
    return None


def load_manifest(cp_root: Path, name: str) -> dict:
    require_safe_checkpoint_name(name)
    path = cp_root / name / "manifest.json"
    if not path.exists():
        raise SystemExit(f"checkpoint '{name}' not found in {cp_root}")
    try:
        manifest = json.loads(path.read_text(encoding="utf-8"))
    except Exception as e:
        raise SystemExit(f"checkpoint '{name}' manifest.json is invalid JSON: {e}")
    if not isinstance(manifest, dict):
        raise SystemExit(f"checkpoint '{name}' manifest.json has unsupported structure: expected a JSON object")
    return manifest


def manifest_structure_errors(manifest: dict, name: str = "") -> list[str]:
    errors: list[str] = []
    if not isinstance(manifest, dict):
        return ["manifest is not a JSON object"]
    account = manifest.get("account")
    if account is not None and not is_safe_account(account):
        errors.append(f"unsafe manifest account: {account!r}")
    files = manifest.get("files")
    if not isinstance(files, list):
        errors.append("manifest has no valid files list")
        return errors
    if not files:
        errors.append("manifest lists no files")
    seen: set[str] = set()
    for idx, entry in enumerate(files):
        if not isinstance(entry, dict):
            errors.append(f"manifest files[{idx}] is not an object")
            continue
        fname = entry.get("name")
        if not isinstance(fname, str) or not is_safe_name(fname):
            errors.append(f"unsafe checkpoint file name in manifest: {fname!r}")
        elif fname in seen:
            errors.append(f"duplicate manifest entry: {fname}")
        else:
            seen.add(fname)
        size = entry.get("size")
        if not isinstance(size, int) or isinstance(size, bool) or size < 0:
            errors.append(f"invalid size in manifest for {fname!r}")
        sha = entry.get("sha256")
        if not isinstance(sha, str) or not _HEX64_RE.fullmatch(sha):
            errors.append(f"invalid sha256 in manifest for {fname!r}")
    return errors


def manifest_entries(manifest: dict) -> list[tuple[str, int, str]]:
    """Validated (name, size, sha256) entries from a manifest."""
    out: list[tuple[str, int, str]] = []
    files = manifest.get("files") if isinstance(manifest, dict) else None
    if not isinstance(files, list):
        return out
    seen: set[str] = set()
    for entry in files:
        if not isinstance(entry, dict):
            continue
        fname = entry.get("name")
        size = entry.get("size")
        sha = entry.get("sha256")
        if not isinstance(fname, str) or not is_safe_name(fname) or fname in seen:
            continue
        if not isinstance(size, int) or isinstance(size, bool) or size < 0:
            continue
        if not isinstance(sha, str) or not _HEX64_RE.fullmatch(sha):
            continue
        seen.add(fname)
        out.append((fname, size, sha.lower()))
    return out


def sha256sums_errors(sums_path: Path, entries: list[tuple[str, int, str]]) -> list[str]:
    errors: list[str] = []
    try:
        text = sums_path.read_text(encoding="utf-8")
    except Exception as e:
        return [f"unreadable SHA256SUMS.txt: {e}"]
    sums: dict[str, str] = {}
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line:
            continue
        m = _SUMS_LINE_RE.match(line)
        if not m:
            errors.append(f"malformed SHA256SUMS.txt line {lineno}")
            continue
        digest = m.group(1).lower()
        fname = m.group(2).strip()
        if not is_safe_name(fname):
            errors.append(f"unsafe file name in SHA256SUMS.txt line {lineno}: {fname!r}")
            continue
        if fname in sums:
            errors.append(f"duplicate SHA256SUMS.txt entry: {fname}")
            continue
        sums[fname] = digest
    manifest_sums = {name: sha for name, _size, sha in entries}
    for missing in sorted(set(manifest_sums) - set(sums)):
        errors.append(f"SHA256SUMS.txt missing entry: {missing}")
    for extra in sorted(set(sums) - set(manifest_sums)):
        errors.append(f"SHA256SUMS.txt unlisted entry: {extra}")
    for fname in sorted(set(manifest_sums) & set(sums)):
        if sums[fname] != manifest_sums[fname]:
            errors.append(f"SHA256SUMS.txt sha256 mismatch: {fname}")
    return errors


def validate_checkpoint(cp_root: Path, name: str, verify_hashes: bool = True) -> list[str]:
    errors: list[str] = []
    try:
        require_safe_checkpoint_name(name)
    except SystemExit as e:
        return [str(e)]
    base = cp_root / name
    try:
        manifest = load_manifest(cp_root, name)
    except SystemExit as e:
        return [str(e)]
    errors.extend(manifest_structure_errors(manifest, name))
    entries = manifest_entries(manifest)
    listed_names = {e[0] for e in entries}
    files_dir = base / "files"
    if not files_dir.is_dir():
        errors.append("missing files/ directory")
        return errors
    actual_names = {p.name for p in files_dir.iterdir() if p.is_file()}
    for missing in sorted(listed_names - actual_names):
        errors.append(f"missing file: {missing}")
    for extra in sorted(actual_names - listed_names):
        errors.append(f"unlisted file: {extra}")
    for fname, size, sha in entries:
        p = files_dir / fname
        if not p.is_file():
            continue
        if p.stat().st_size != size:
            errors.append(f"size mismatch: {fname}")
        elif verify_hashes and sha256_file(p).lower() != sha:
            errors.append(f"sha256 mismatch: {fname}")
    sums_path = base / "SHA256SUMS.txt"
    if sums_path.exists():
        if not sums_path.is_file():
            errors.append("SHA256SUMS.txt is not a regular file")
        else:
            errors.extend(sha256sums_errors(sums_path, entries))
    return errors


def atomic_write_bytes(target: Path, raw: bytes) -> None:
    tmp = target.with_name(target.name + ".tmp")
    try:
        tmp.write_bytes(raw)
        tmp.replace(target)
    except Exception:
        try:
            if tmp.exists():
                tmp.unlink()
        except Exception:
            pass
        raise


def cmd_create(args):
    data_dir = Path(args.data_dir)
    cp_root = Path(args.checkpoints_dir)
    account = require_safe_account(args.account)
    allow_pending = bool(getattr(args, "allow_pending", False))
    if args.name is not None:
        name = require_safe_checkpoint_name(args.name)
    else:
        name = f"{account}_{time.strftime('%Y%m%d-%H%M%S')}"
        require_safe_checkpoint_name(name)
    # Refuse before reading/copying anything when a finalize journal is pending.
    refuse_pending(data_dir, account, allow_pending)
    files = account_files(data_dir, account)
    if not files:
        raise SystemExit(f"no persistent files found for account '{account}' in {data_dir}")
    # Fail-closed: every captured .json and .json.bak must parse before any write.
    captured: list[tuple[str, bytes]] = []
    for p in files:
        try:
            raw = p.read_bytes()
        except Exception as e:
            raise SystemExit(f"refusing to snapshot unreadable file {p.name}: {e}")
        try:
            validate_json_bytes(raw, p.name)
        except SystemExit as e:
            raise SystemExit(f"refusing to snapshot invalid JSON {e}")
        captured.append((p.name, raw))
    dest = cp_root / name
    if dest.exists():
        raise SystemExit(f"checkpoint '{name}' already exists")
    try:
        (dest / "files").mkdir(parents=True)
        file_entries = []
        sums = []
        staged: dict[str, Path] = {}
        for fname, raw in captured:
            dst = dest / "files" / fname
            dst.write_bytes(raw)
            staged[dst.name] = dst
            digest = sha256_bytes(raw)
            file_entries.append({"name": fname, "size": len(raw), "sha256": digest})
            sums.append(f"{digest} *{fname}\n")
        summary = snapshot_summary(staged, account)
        summary["step_id"] = find_step_id(data_dir, summary.get("task_id"), summary.get("step_idx"))
        kind = args.kind
        if kind == "auto":
            kind = "synthetic_fixture" if account.startswith(FIXTURE_PREFIXES) else "natural_progression"
        elif kind == "natural":
            kind = "natural_progression"
        elif kind == "synthetic":
            kind = "synthetic_fixture"
        # Explicit protected flag: union of checkpoint-name rule, protected
        # source account and any existing manifest convention (none on create).
        protected = protected_name(name) or protected_name(account)
        manifest = {
            "snapshot_version": SNAPSHOT_VERSION,
            "name": name,
            "account": account,
            "kind": kind,
            "source": args.source,
            "created_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            "provenance_note": args.note or "",
            "synthetic": kind != "natural_progression",
            "protected": protected,
            "files": file_entries,
            "state_summary": summary,
            "tools": {"format": "tinsley-account-checkpoint", "version": SNAPSHOT_VERSION},
        }
        (dest / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        (dest / "SHA256SUMS.txt").write_text("".join(sums), encoding="utf-8")
        errors = validate_checkpoint(cp_root, name)
        if errors:
            raise SystemExit("checkpoint validation failed: " + "; ".join(errors))
    except BaseException:
        # Never leave a partial checkpoint behind.
        if dest.exists():
            shutil.rmtree(dest, ignore_errors=True)
        raise
    print(f"created checkpoint '{name}' ({len(file_entries)} files, kind={kind}, protected={protected}, task={summary.get('task_id')} step={summary.get('step_idx')} {summary.get('step_id')})")


def make_txn_pattern(account: str) -> str:
    require_safe_account(account)
    return f"txn_{account}_finalize.json"


def cmd_list(args):
    cp_root = Path(args.checkpoints_dir)
    if not cp_root.exists():
        print("no checkpoints")
        return
    rows = []
    for d in sorted(cp_root.iterdir()):
        if not d.is_dir() or d.name.startswith("_") or d.name.startswith("."):
            continue
        if not (d / "manifest.json").exists():
            continue
        try:
            m = json.loads((d / "manifest.json").read_text(encoding="utf-8"))
            if not isinstance(m, dict):
                raise ValueError("manifest is not a JSON object")
        except Exception as e:
            print(f"warning: skipping checkpoint '{d.name}': invalid manifest: {e}", file=sys.stderr)
            continue
        s = m.get("state_summary") if isinstance(m.get("state_summary"), dict) else {}
        files = m.get("files") if isinstance(m.get("files"), list) else []
        rows.append((d.name, m.get("account"), m.get("kind"), s.get("task_id"), s.get("step_idx"), s.get("step_id"), len(files)))
    if not rows:
        print("no checkpoints")
        return
    print("name\taccount\tkind\ttask\tstep_idx\tstep_id\tfiles")
    for r in rows:
        print("\t".join(str(x) for x in r))


def cmd_inspect(args):
    cp_root = Path(args.checkpoints_dir)
    name = require_safe_checkpoint_name(args.name)
    m = load_manifest(cp_root, name)
    errors = manifest_structure_errors(m, name)
    if errors:
        raise SystemExit(f"checkpoint '{name}' manifest invalid: " + "; ".join(errors))
    print(json.dumps(m, indent=2))


def rewrite_filename(name: str, src_account: str, dst_account: str) -> str:
    require_safe_account(src_account)
    require_safe_account(dst_account)
    if not is_safe_name(name):
        raise SystemExit(f"unsafe snapshot file name: {name!r}")
    src = src_account
    dst = dst_account
    if name.startswith(f"progress_{src}_"):
        return f"progress_{dst}_" + name[len(f"progress_{src}_"):]
    if name.endswith(f"_{src}.json"):
        return name[: -len(f"_{src}.json")] + f"_{dst}.json"
    if name.endswith(f"_{src}.json.bak"):
        return name[: -len(f"_{src}.json.bak")] + f"_{dst}.json.bak"
    if f"_{src}_" in name:
        return name.replace(f"_{src}_", f"_{dst}_", 1)
    return name


def _rollback_install(
    data_dir: Path,
    staged: dict[Path, bytes],
    backup_bytes: dict[str, bytes],
) -> list[str]:
    """Undo a failed install: remove new files, restore backups, verify bytes."""
    errors: list[str] = []
    for target in staged:
        try:
            if target.is_file():
                target.unlink()
            elif target.exists():
                errors.append(f"cannot remove {target.name}: path is not a regular file")
        except Exception as e:
            errors.append(f"failed to remove {target.name}: {e}")
        tmp = target.with_name(target.name + ".tmp")
        try:
            if tmp.is_file():
                tmp.unlink()
        except Exception as e:
            errors.append(f"failed to remove temp file {tmp.name}: {e}")
    for fname, raw in backup_bytes.items():
        path = data_dir / fname
        try:
            atomic_write_bytes(path, raw)
        except Exception as e:
            errors.append(f"failed to restore backup {fname}: {e}")
    for fname, raw in backup_bytes.items():
        path = data_dir / fname
        try:
            if not path.is_file() or path.read_bytes() != raw:
                errors.append(f"rollback verification failed for {fname}")
        except Exception as e:
            errors.append(f"rollback verification failed for {fname}: {e}")
    for target in staged:
        if target.name not in backup_bytes and target.exists():
            errors.append(f"rollback left newly created file {target.name}")
    return errors


def install_files(source_files: dict[str, Path], data_dir: Path, src_account: str, dst_account: str, allow_existing: bool):
    """Validate and stage every snapshot file, then install with rollback.

    All bytes and JSON validation happen before any target file is deleted or
    written. Existing target files are backed up under
    ``data/checkpoints/_rollback`` (ignored by checkpoint listings/validation);
    on any failure the previous target files are restored and verified.
    """
    require_safe_account(src_account)
    require_safe_account(dst_account)
    if not source_files:
        raise SystemExit("snapshot contains no files")
    existing = account_files(data_dir, dst_account)
    if existing and not allow_existing:
        raise SystemExit(f"target account '{dst_account}' already has {len(existing)} persistent file(s); pass --replace to restore over it")
    staged: dict[Path, bytes] = {}
    for name in sorted(source_files):
        src = source_files[name]
        if not is_safe_name(name):
            raise SystemExit(f"refusing unsafe snapshot file name {name!r}")
        if not (name.endswith(".json") or name.endswith(".json.bak")):
            raise SystemExit(f"refusing unsupported snapshot file {name!r}: only .json and .json.bak can be installed")
        if not is_account_file_name(name, src_account):
            raise SystemExit(f"refusing snapshot file {name!r}: not a known save file for source account '{src_account}'")
        try:
            raw = src.read_bytes()
        except Exception as e:
            raise SystemExit(f"cannot read snapshot file {name}: {e}")
        try:
            json.loads(raw.decode("utf-8"))
        except Exception as e:
            raise SystemExit(f"invalid snapshot file {name}: {e}")
        new_name = rewrite_filename(name, src_account, dst_account)
        if not is_safe_name(new_name) or not is_account_file_name(new_name, dst_account):
            raise SystemExit(
                f"refusing snapshot file {name!r}: rewritten target name {new_name!r} "
                f"is not a known save file for account '{dst_account}'"
            )
        target = data_dir / new_name
        if target in staged:
            raise SystemExit(f"duplicate target file in snapshot: {new_name}")
        if target.exists() and not target.is_file():
            raise SystemExit(f"refusing install: target path {new_name} exists and is not a regular file")
        staged[target] = raw
    backup_dir: Path | None = None
    backup_bytes: dict[str, bytes] = {}
    if existing:
        backup_root = data_dir / "checkpoints" / ROLLBACK_DIR_NAME
        stamp = time.strftime("%Y%m%d-%H%M%S")
        base_name = f"{dst_account}_{stamp}"
        backup_dir = backup_root / base_name
        seq = 1
        while backup_dir.exists():
            seq += 1
            backup_dir = backup_root / f"{base_name}_{seq}"
        try:
            backup_dir.mkdir(parents=True)
            for p in existing:
                raw = p.read_bytes()
                (backup_dir / p.name).write_bytes(raw)
                backup_bytes[p.name] = raw
        except Exception as e:
            raise SystemExit(f"backup failed, no target files changed: {e}")
    try:
        for p in existing:
            p.unlink()
        for target, raw in staged.items():
            atomic_write_bytes(target, raw)
        # verify written bytes match staged bytes
        for target, raw in staged.items():
            if not target.is_file() or target.read_bytes() != raw:
                raise RuntimeError(f"post-write verification failed for {target.name}")
    except Exception as e:
        rollback_errors = _rollback_install(data_dir, staged, backup_bytes)
        if rollback_errors:
            raise SystemExit(
                f"restore failed: {e}; ROLLBACK FAILED: " + "; ".join(rollback_errors)
            )
        raise SystemExit(f"restore failed, rolled back: {e}")
    return len(staged), backup_dir


def _load_source_files(cp_root: Path, name: str, manifest: dict) -> tuple[str, dict[str, Path]]:
    src_account = manifest.get("account")
    if not isinstance(src_account, str) or not is_safe_account(src_account):
        raise SystemExit(f"checkpoint '{name}' manifest has no valid source account")
    files_dir = cp_root / name / "files"
    src_files = {p.name: p for p in files_dir.iterdir() if p.is_file()}
    if not src_files:
        raise SystemExit(f"checkpoint '{name}' has no snapshot files")
    return src_account, src_files


def cmd_clone(args):
    cp_root = Path(args.checkpoints_dir)
    data_dir = Path(args.data_dir)
    name = require_safe_checkpoint_name(args.name)
    dst = require_safe_account(args.to_account)
    allow_protected = bool(getattr(args, "allow_protected", False))
    allow_pending = bool(getattr(args, "allow_pending", False))
    if protected_name(dst) and not allow_protected:
        raise SystemExit(
            f"refusing to clone into protected account '{dst}'; pass --allow-protected to override"
        )
    errors = validate_checkpoint(cp_root, name)
    if errors:
        raise SystemExit("checkpoint invalid: " + "; ".join(errors))
    m = load_manifest(cp_root, name)
    if checkpoint_protected(name, m) and not allow_protected:
        raise SystemExit(
            f"refusing to clone from protected checkpoint '{name}'; pass --allow-protected to override"
        )
    # Refuse before any target write/checkpoint creation while a journal pends.
    refuse_pending(data_dir, dst, allow_pending)
    src_account, src_files = _load_source_files(cp_root, name, m)
    count, backup = install_files(src_files, data_dir, src_account, dst, bool(getattr(args, "replace", False)))
    print(f"cloned '{name}' -> account '{dst}' ({count} files, source kind={m.get('kind')}, backup={backup})")
    if m.get("kind") != "natural_progression":
        print("note: source checkpoint is synthetic/approx; cloned account remains synthetic test state")


def cmd_restore(args):
    cp_root = Path(args.checkpoints_dir)
    data_dir = Path(args.data_dir)
    name = require_safe_checkpoint_name(args.name)
    account = require_safe_account(args.account)
    allow_protected = bool(getattr(args, "allow_protected", False))
    allow_pending = bool(getattr(args, "allow_pending", False))
    if protected_name(account) and not allow_protected:
        raise SystemExit(
            f"refusing to restore protected natural account '{account}' "
            "(pre_blueprint, tester5, protected and tester1..tester4 are preserved); "
            "pass --allow-protected to override"
        )
    errors = validate_checkpoint(cp_root, name)
    if errors:
        raise SystemExit("checkpoint invalid: " + "; ".join(errors))
    m = load_manifest(cp_root, name)
    if checkpoint_protected(name, m) and not allow_protected:
        raise SystemExit(
            f"refusing to restore from protected checkpoint '{name}'; pass --allow-protected to override"
        )
    refuse_pending(data_dir, account, allow_pending)
    src_account, src_files = _load_source_files(cp_root, name, m)
    count, backup = install_files(src_files, data_dir, src_account, account, allow_existing=True)
    print(f"restored checkpoint '{name}' to account '{account}' ({count} files, rollback backup={backup})")


def cmd_delete(args):
    cp_root = Path(args.checkpoints_dir)
    name = require_safe_checkpoint_name(args.name)
    dest = cp_root / name
    if not dest.exists():
        raise SystemExit(f"checkpoint '{name}' not found")
    if not args.yes:
        raise SystemExit("pass --yes to delete a checkpoint")
    if not dest.is_dir():
        raise SystemExit(f"checkpoint '{name}' is not a directory")
    shutil.rmtree(dest)
    print(f"deleted checkpoint '{name}'")


def cmd_validate(args):
    cp_root = Path(args.checkpoints_dir)
    if args.name:
        names = [require_safe_checkpoint_name(args.name)]
    else:
        names = [
            d.name
            for d in (sorted(cp_root.iterdir()) if cp_root.exists() else [])
            if d.is_dir() and d.name != ROLLBACK_DIR_NAME and not d.name.startswith(".") and (d / "manifest.json").exists()
        ]
    if not names:
        print("no checkpoints")
        return
    bad = 0
    for name in names:
        errors = validate_checkpoint(cp_root, name)
        if errors:
            bad += 1
            print(f"INVALID {name}: " + "; ".join(errors))
        else:
            print(f"OK {name}")
    if bad:
        raise SystemExit(1)


def cmd_auto(args):
    data_dir = Path(args.data_dir)
    cp_root = Path(args.checkpoints_dir)
    created = 0
    existing = {}
    if cp_root.exists():
        for d in sorted(cp_root.iterdir()):
            if not d.is_dir() or d.name.startswith("_") or d.name.startswith("."):
                continue
            mf = d / "manifest.json"
            if mf.exists():
                try:
                    m = json.loads(mf.read_text(encoding="utf-8"))
                    if not isinstance(m, dict):
                        continue
                    ss = m.get("state_summary") if isinstance(m.get("state_summary"), dict) else {}
                    key = (m.get("account"), ss.get("task_id"), ss.get("step_idx"))
                    existing[key] = d.name
                except Exception:
                    pass
    for p in sorted(data_dir.glob("progress_*.json")):
        if not p.is_file():
            continue
        account = p.stem[len("progress_"):]
        if not is_safe_account(account):
            continue
        # progress_<acct>_{chars,team,mails}.json are sidecars, not account
        # progress files; never derive an account from them.
        if any(p.name.endswith(f"_{sub}.json") for sub in PROGRESS_SUBFILES):
            continue
        if not is_account_file_name(p.name, account):
            continue
        if account.startswith(FIXTURE_PREFIXES) and not args.include_synthetic:
            continue
        if protected_name(account) and not args.include_protected:
            continue
        try:
            prog = json.loads(p.read_text(encoding="utf-8"))
            if not isinstance(prog, dict):
                continue
            t = prog.get("task") or {}
            if not isinstance(t, dict):
                t = {}
            key = (account, t.get("task_id"), t.get("step_idx"))
        except Exception:
            continue
        if key in existing:
            continue
        name = f"auto_{account}_t{t.get('task_id')}_s{t.get('step_idx')}"
        ns = argparse.Namespace(data_dir=str(data_dir), checkpoints_dir=str(cp_root), account=account, name=name,
                                kind="auto", source="automatic milestone snapshot", note="derived from current legitimate account files",
                                allow_pending=False)
        try:
            cmd_create(ns)
            created += 1
        except SystemExit as e:
            print(f"skip {account}: {e}")
    if created == 0:
        print("no new automatic checkpoints")


def selftest():
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        data = root / "data"
        cps = data / "checkpoints"
        data.mkdir()
        tasks = {"tasks": {"11002": {"steps": ["11002001", "11002002"]}}}
        (data / "tasks.json").write_text(json.dumps(tasks))
        prog = {"role_id": 123, "role_name": "Stage", "map_id": 101, "task": {"task_id": 11002, "step_idx": 1, "finished": [[10001, 1]]}, "items": [[11201003, 2]]}
        pprog = {"wallet": {"1": 10}, "motives": {"1": {"motive_id": 12031001}}, "side_tasks": {"91001": {"task_id": 91001, "step_idx": 2}}, "completed_tasks": [10001]}
        (data / "progress_stage_a.json").write_text(json.dumps(prog))
        (data / "prog_stage_a.json").write_text(json.dumps(pprog))
        (data / "progress_stage_a_chars.json").write_text(json.dumps([1002]))
        (data / "progress_stage_b.json").write_text(json.dumps({**prog, "task": {"task_id": 11002, "step_idx": 0}}))
        ns = argparse.Namespace(data_dir=str(data), checkpoints_dir=str(cps), account="stage_a", name="cp1",
                                kind="natural", source="selftest", note="fixture", allow_pending=False)
        cmd_create(ns)
        assert validate_checkpoint(cps, "cp1") == []
        m = load_manifest(cps, "cp1")
        assert m["state_summary"]["step_id"] == "11002002" and m["state_summary"]["motive_count"] == 1
        assert m["protected"] is False
        cns = argparse.Namespace(checkpoints_dir=str(cps), data_dir=str(data), name="cp1", to_account="cp_clone", replace=True, allow_protected=False)
        cmd_clone(cns)
        assert (data / "progress_cp_clone.json").exists() and json.loads((data / "progress_cp_clone.json").read_text())["task"]["step_idx"] == 1
        assert (data / "progress_cp_clone_chars.json").exists()
        rns = argparse.Namespace(checkpoints_dir=str(cps), data_dir=str(data), name="cp1", account="stage_b", allow_protected=False)
        cmd_restore(rns)
        assert json.loads((data / "progress_stage_b.json").read_text())["task"]["step_idx"] == 1
        # rollback on write failure: invalid snapshot refusal leaves target unchanged
        bad = cps / "bad"
        shutil.copytree(cps / "cp1", bad)
        (bad / "files" / "progress_stage_a.json").write_text("not json")
        before = (data / "progress_stage_b.json").read_bytes()
        try:
            install_files({p.name: p for p in (bad / "files").iterdir()}, data, "stage_a", "cp_bad", False)
            raise AssertionError("invalid json should fail")
        except SystemExit:
            pass
        assert (data / "progress_stage_b.json").read_bytes() == before
        # protected account refusal
        try:
            rns2 = argparse.Namespace(checkpoints_dir=str(cps), data_dir=str(data), name="cp1", account="tester4", allow_protected=False)
            cmd_restore(rns2)
            raise AssertionError("tester4 must be protected")
        except SystemExit:
            pass
        # unsafe name refusal (no silent sanitization)
        assert not is_safe_account("../evil") and not is_safe_name("../evil")
        try:
            account_files(data, "../evil")
            raise AssertionError("unsafe account must be refused")
        except SystemExit:
            pass
        print("checkpoint selftest PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--data-dir", default=str(DEFAULT_DATA))
    ap.add_argument("--checkpoints-dir", default=str(DEFAULT_CHECKPOINTS))
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("create")
    p.add_argument("--account", required=True)
    p.add_argument("--name")
    p.add_argument("--kind", default="natural", choices=["natural", "synthetic", "auto", "natural_progression", "synthetic_fixture"])
    p.add_argument("--source", default="current account files")
    p.add_argument("--note", default="")
    p.add_argument("--allow-pending", action="store_true")
    p.set_defaults(func=cmd_create)
    p = sub.add_parser("list"); p.set_defaults(func=cmd_list)
    p = sub.add_parser("inspect"); p.add_argument("name"); p.set_defaults(func=cmd_inspect)
    p = sub.add_parser("validate"); p.add_argument("name", nargs="?"); p.set_defaults(func=cmd_validate)
    p = sub.add_parser("clone")
    p.add_argument("name")
    p.add_argument("--to-account", required=True)
    p.add_argument("--replace", action="store_true")
    p.add_argument("--allow-protected", action="store_true",
                   help="explicit override: allow protected clone targets and protected checkpoint sources")
    p.add_argument("--allow-pending", action="store_true",
                   help="explicit override: clone even when the target account has a pending finalize journal")
    p.set_defaults(func=cmd_clone)
    p = sub.add_parser("restore")
    p.add_argument("name")
    p.add_argument("--account", required=True)
    p.add_argument("--allow-protected", action="store_true",
                   help="explicit override: allow restoring protected accounts and protected checkpoint sources")
    p.add_argument("--allow-pending", action="store_true",
                   help="explicit override: restore even when the target account has a pending finalize journal")
    p.set_defaults(func=cmd_restore)
    p = sub.add_parser("delete"); p.add_argument("name"); p.add_argument("--yes", action="store_true"); p.set_defaults(func=cmd_delete)
    p = sub.add_parser("auto"); p.add_argument("--include-synthetic", action="store_true"); p.add_argument("--include-protected", action="store_true"); p.set_defaults(func=cmd_auto)
    p = sub.add_parser("selftest"); p.set_defaults(func=lambda a: selftest())
    args = ap.parse_args(argv)
    args.data_dir = str(Path(args.data_dir))
    args.checkpoints_dir = str(Path(args.checkpoints_dir))
    args.func(args)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Development-only account checkpoint manager for Tinsley.

Snapshots complete per-account persistent state (progress, progression, roster,
guide, achievements, world, collection, mail, etc.) into an inspectable directory
with provenance and SHA-256 hashes. Clones and restores are intended only for
designated test accounts; the natural tester accounts are protected by default.

This is a development tool. It never talks to the live game protocol and does not
fabricate quest progress: it only copies and validates existing account files.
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
PROTECTED_ACCOUNTS = {"tester1", "tester2", "tester3", "tester4"}
FIXTURE_PREFIXES = ("itest", "cp_", "checkpoint_", "auto_")
SNAPSHOT_VERSION = 1


def safe_account(account: str) -> str:
    s = "".join(c for c in account if c.isalnum() or c in "_-")
    return s or "account"


def account_files(data_dir: Path, account: str) -> list[Path]:
    safe = safe_account(account)
    out = []
    for p in sorted(data_dir.iterdir()):
        if not p.is_file() or p.suffix not in (".json", ".bak"):
            continue
        if p.name.startswith("txn_"):
            # Journals are transient transaction state, never part of a snapshot.
            continue
        name = p.name
        if name.endswith(f"_{safe}.json") or name.endswith(f"_{safe}.json.bak") or re.search(rf"_{re.escape(safe)}_[A-Za-z0-9-]+\.json(?:\.bak)?$", name):
            out.append(p)
    return out


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def snapshot_summary(files: dict[str, Path], account: str = "") -> dict:
    safe = safe_account(account) if account else ""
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
            summary["role_id"] = p.get("role_id")
            summary["role_name"] = p.get("role_name")
            summary["map_id"] = p.get("map_id")
            t = p.get("task") or {}
            summary["task_id"] = t.get("task_id")
            summary["step_idx"] = t.get("step_idx")
            summary["story_finished_tasks"] = [x[0] if isinstance(x, list) else x for x in (t.get("finished") or [])]
            summary["item_stack_count"] = len(p.get("items") or [])
        if name == prog_name:
            try:
                p = json.loads(path.read_text(encoding="utf-8"))
            except Exception:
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
    path = cp_root / name / "manifest.json"
    if not path.exists():
        raise SystemExit(f"checkpoint '{name}' not found in {cp_root}")
    return json.loads(path.read_text(encoding="utf-8"))


def validate_checkpoint(cp_root: Path, name: str, verify_hashes: bool = True) -> list[str]:
    errors = []
    manifest = load_manifest(cp_root, name)
    base = cp_root / name
    files_dir = base / "files"
    if not files_dir.exists():
        return ["missing files/ directory"]
    listed = manifest.get("files", [])
    listed_names = {f["name"] for f in listed}
    actual_names = {p.name for p in files_dir.iterdir() if p.is_file()}
    for missing in sorted(listed_names - actual_names):
        errors.append(f"missing file: {missing}")
    for extra in sorted(actual_names - listed_names):
        errors.append(f"unlisted file: {extra}")
    for entry in listed:
        p = files_dir / entry["name"]
        if not p.exists():
            continue
        if p.stat().st_size != entry["size"]:
            errors.append(f"size mismatch: {entry['name']}")
        elif verify_hashes and sha256_file(p) != entry["sha256"]:
            errors.append(f"sha256 mismatch: {entry['name']}")
    return errors


def cmd_create(args):
    data_dir = Path(args.data_dir)
    cp_root = Path(args.checkpoints_dir)
    account = args.account
    files = account_files(data_dir, account)
    if not files:
        raise SystemExit(f"no persistent files found for account '{account}' in {data_dir}")
    pending = sorted(p.name for p in data_dir.glob(make_txn_pattern(account)))
    if pending and not args.allow_pending:
        raise SystemExit(f"account '{account}' has pending finalize journal(s): {pending}; retry after login recovery or pass --allow-pending")
    for p in files:
        if p.suffix == ".json":
            try:
                json.loads(p.read_text(encoding="utf-8"))
            except Exception as e:
                raise SystemExit(f"refusing to snapshot invalid JSON {p.name}: {e}")
    name = args.name or f"{safe_account(account)}_{time.strftime('%Y%m%d-%H%M%S')}"
    dest = cp_root / name
    if dest.exists():
        raise SystemExit(f"checkpoint '{name}' already exists")
    (dest / "files").mkdir(parents=True)
    file_entries = []
    staged = {}
    for src in files:
        dst = dest / "files" / src.name
        shutil.copy2(src, dst)
        staged[dst.name] = dst
        file_entries.append({"name": src.name, "size": src.stat().st_size, "sha256": sha256_file(src)})
    summary = snapshot_summary(staged, account)
    summary["step_id"] = find_step_id(data_dir, summary.get("task_id"), summary.get("step_idx"))
    kind = args.kind
    if kind == "auto":
        kind = "synthetic_fixture" if account.startswith(FIXTURE_PREFIXES) else "natural_progression"
    elif kind == "natural":
        kind = "natural_progression"
    elif kind == "synthetic":
        kind = "synthetic_fixture"
    manifest = {
        "snapshot_version": SNAPSHOT_VERSION,
        "name": name,
        "account": account,
        "kind": kind,
        "source": args.source,
        "created_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "provenance_note": args.note or "",
        "synthetic": kind != "natural_progression",
        "files": file_entries,
        "state_summary": summary,
        "tools": {"format": "tinsley-account-checkpoint", "version": SNAPSHOT_VERSION},
    }
    (dest / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    errors = validate_checkpoint(cp_root, name)
    if errors:
        shutil.rmtree(dest)
        raise SystemExit("checkpoint validation failed: " + "; ".join(errors))
    print(f"created checkpoint '{name}' ({len(file_entries)} files, kind={kind}, task={summary.get('task_id')} step={summary.get('step_idx')} {summary.get('step_id')})")


def make_txn_pattern(account: str) -> str:
    return f"txn_{safe_account(account)}_finalize.json"


def cmd_list(args):
    cp_root = Path(args.checkpoints_dir)
    if not cp_root.exists():
        print("no checkpoints")
        return
    rows = []
    for d in sorted(cp_root.iterdir()):
        if not (d / "manifest.json").exists():
            continue
        m = json.loads((d / "manifest.json").read_text(encoding="utf-8"))
        s = m.get("state_summary", {})
        rows.append((d.name, m.get("account"), m.get("kind"), s.get("task_id"), s.get("step_idx"), s.get("step_id"), len(m.get("files", []))))
    if not rows:
        print("no checkpoints")
        return
    print("name\taccount\tkind\ttask\tstep_idx\tstep_id\tfiles")
    for r in rows:
        print("\t".join(str(x) for x in r))


def cmd_inspect(args):
    cp_root = Path(args.checkpoints_dir)
    m = load_manifest(cp_root, args.name)
    print(json.dumps(m, indent=2))


def rewrite_filename(name: str, src_account: str, dst_account: str) -> str:
    src = safe_account(src_account)
    dst = safe_account(dst_account)
    if name.startswith(f"progress_{src}_"):
        return f"progress_{dst}_" + name[len(f"progress_{src}_"):]
    if name.endswith(f"_{src}.json"):
        return name[: -len(f"_{src}.json")] + f"_{dst}.json"
    if name.endswith(f"_{src}.json.bak"):
        return name[: -len(f"_{src}.json.bak")] + f"_{dst}.json.bak"
    if f"_{src}_" in name:
        return name.replace(f"_{src}_", f"_{dst}_", 1)
    return name


def install_files(source_files: dict[str, Path], data_dir: Path, src_account: str, dst_account: str, allow_existing: bool):
    existing = account_files(data_dir, dst_account)
    if existing and not allow_existing:
        raise SystemExit(f"target account '{dst_account}' already has {len(existing)} persistent file(s); pass --replace to restore over it")
    staged: dict[Path, bytes] = {}
    for name, src in source_files.items():
        if not src.name.endswith(".json") and not src.name.endswith(".json.bak"):
            continue
        try:
            raw = src.read_bytes()
            if src.name.endswith(".json"):
                json.loads(raw.decode("utf-8"))
        except Exception as e:
            raise SystemExit(f"invalid snapshot file {src.name}: {e}")
        new_name = rewrite_filename(src.name, src_account, dst_account)
        target = data_dir / new_name
        if account_files(data_dir, dst_account) and new_name in {p.name for p in account_files(data_dir, dst_account)}:
            pass
        staged[target] = raw
    backup_dir = None
    if existing:
        backup_dir = data_dir / "checkpoints" / "_rollback" / f"{safe_account(dst_account)}_{time.strftime('%Y%m%d-%H%M%S')}"
        backup_dir.mkdir(parents=True, exist_ok=True)
        for p in existing:
            shutil.copy2(p, backup_dir / p.name)
    try:
        for p in existing:
            p.unlink()
        for target, raw in staged.items():
            tmp = target.with_suffix(target.suffix + ".tmp")
            tmp.write_bytes(raw)
            tmp.replace(target)
        # verify written files parse and match staged bytes
        for target, raw in staged.items():
            if target.read_bytes() != raw:
                raise RuntimeError(f"post-write verification failed for {target.name}")
    except Exception as e:
        # restore previous files on any failure
        for target in staged:
            try:
                if target.exists():
                    target.unlink()
            except Exception:
                pass
        if backup_dir and backup_dir.exists():
            for p in backup_dir.iterdir():
                shutil.copy2(p, data_dir / p.name)
        raise SystemExit(f"restore failed, rolled back: {e}")
    return len(staged), backup_dir


def cmd_clone(args):
    cp_root = Path(args.checkpoints_dir)
    data_dir = Path(args.data_dir)
    name = args.name
    errors = validate_checkpoint(cp_root, name)
    if errors:
        raise SystemExit("checkpoint invalid: " + "; ".join(errors))
    m = load_manifest(cp_root, name)
    dst = args.to_account
    if dst in PROTECTED_ACCOUNTS and not args.allow_protected:
        raise SystemExit(f"refusing to clone into protected account '{dst}'")
    src_files = {p.name: p for p in (cp_root / name / "files").iterdir() if p.is_file()}
    count, backup = install_files(src_files, data_dir, m["account"], dst, args.replace)
    print(f"cloned '{name}' -> account '{dst}' ({count} files, source kind={m.get('kind')}, backup={backup})")
    if m.get("kind") != "natural_progression":
        print("note: source checkpoint is synthetic/approx; cloned account remains synthetic test state")


def cmd_restore(args):
    cp_root = Path(args.checkpoints_dir)
    data_dir = Path(args.data_dir)
    name = args.name
    if args.account in PROTECTED_ACCOUNTS and not args.allow_protected:
        raise SystemExit(f"refusing to restore protected natural account '{args.account}' (tester4 and earlier testers are preserved)")
    errors = validate_checkpoint(cp_root, name)
    if errors:
        raise SystemExit("checkpoint invalid: " + "; ".join(errors))
    m = load_manifest(cp_root, name)
    src_files = {p.name: p for p in (cp_root / name / "files").iterdir() if p.is_file()}
    count, backup = install_files(src_files, data_dir, m["account"], args.account, allow_existing=True)
    print(f"restored checkpoint '{name}' to account '{args.account}' ({count} files, rollback backup={backup})")


def cmd_delete(args):
    cp_root = Path(args.checkpoints_dir)
    dest = cp_root / args.name
    if not dest.exists():
        raise SystemExit(f"checkpoint '{args.name}' not found")
    if not args.yes:
        raise SystemExit("pass --yes to delete a checkpoint")
    shutil.rmtree(dest)
    print(f"deleted checkpoint '{args.name}'")


def cmd_validate(args):
    cp_root = Path(args.checkpoints_dir)
    names = [args.name] if args.name else [d.name for d in sorted(cp_root.iterdir()) if (d / "manifest.json").exists()] if cp_root.exists() else []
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
        for d in cp_root.iterdir():
            mf = d / "manifest.json"
            if mf.exists():
                try:
                    m = json.loads(mf.read_text(encoding="utf-8"))
                    key = (m.get("account"), (m.get("state_summary") or {}).get("task_id"), (m.get("state_summary") or {}).get("step_idx"))
                    existing[key] = d.name
                except Exception:
                    pass
    for p in sorted(data_dir.glob("progress_*.json")):
        if "_chars" in p.name or p.name.endswith(".bak"):
            continue
        account = p.stem[len("progress_"):]
        if account.startswith(FIXTURE_PREFIXES) and not args.include_synthetic:
            continue
        if account in PROTECTED_ACCOUNTS and not args.include_protected:
            continue
        try:
            prog = json.loads(p.read_text(encoding="utf-8"))
            t = prog.get("task") or {}
            key = (account, t.get("task_id"), t.get("step_idx"))
        except Exception:
            continue
        if key in existing:
            continue
        name = f"auto_{safe_account(account)}_t{t.get('task_id')}_s{t.get('step_idx')}"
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
        cns = argparse.Namespace(checkpoints_dir=str(cps), data_dir=str(data), name="cp1", to_account="cp_clone", replace=True, allow_protected=False)
        cmd_clone(cns)
        assert (data / "progress_cp_clone.json").exists() and json.loads((data / "progress_cp_clone.json").read_text())["task"]["step_idx"] == 1
        assert (data / "progress_cp_clone_chars.json").exists()
        rns = argparse.Namespace(checkpoints_dir=str(cps), data_dir=str(data), name="cp1", account="stage_b", allow_protected=False)
        cmd_restore(rns)
        assert json.loads((data / "progress_stage_b.json").read_text())["task"]["step_idx"] == 1
        # rollback on write failure: corrupt target dir permission not easy; test invalid snapshot refusal
        bad = cps / "bad"
        shutil.copytree(cps / "cp1", bad)
        (bad / "files" / "progress_stage_a.json").write_text("not json")
        try:
            install_files({p.name: p for p in (bad / "files").iterdir()}, data, "stage_a", "cp_bad", False)
            raise AssertionError("invalid json should fail")
        except SystemExit:
            pass
        # protected account refusal
        try:
            rns2 = argparse.Namespace(checkpoints_dir=str(cps), data_dir=str(data), name="cp1", account="tester4", allow_protected=False)
            cmd_restore(rns2)
            raise AssertionError("tester4 must be protected")
        except SystemExit:
            pass
        print("checkpoint selftest PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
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
    p = sub.add_parser("clone"); p.add_argument("name"); p.add_argument("--to-account", required=True); p.add_argument("--replace", action="store_true"); p.add_argument("--allow-protected", action="store_true"); p.set_defaults(func=cmd_clone)
    p = sub.add_parser("restore"); p.add_argument("name"); p.add_argument("--account", required=True); p.add_argument("--allow-protected", action="store_true"); p.set_defaults(func=cmd_restore)
    p = sub.add_parser("delete"); p.add_argument("name"); p.add_argument("--yes", action="store_true"); p.set_defaults(func=cmd_delete)
    p = sub.add_parser("auto"); p.add_argument("--include-synthetic", action="store_true"); p.add_argument("--include-protected", action="store_true"); p.set_defaults(func=cmd_auto)
    p = sub.add_parser("selftest"); p.set_defaults(func=lambda a: selftest())
    args = ap.parse_args(argv)
    args.data_dir = str(Path(args.data_dir))
    args.checkpoints_dir = str(Path(args.checkpoints_dir))
    args.func(args)


if __name__ == "__main__":
    main()

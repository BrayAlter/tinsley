#!/usr/bin/env python3
"""Isolated acceptance environment preparation and preflight validation.

Prepares a disposable, self-contained stage from the repository data and
release binaries using independent, SHA-256-verified read-only copies (never
hardlinks), and validates an existing stage against the acceptance hardening
requirements:

  * required runtime dependencies and pak_keys.json format/count matching the
    manifest encrypted paks (fail on missing, zero, or mismatch);
  * manifest fileinfo/zipinfo integrity and optional local package checks;
  * client/manifest version compatibility (.content_generation, manifest_live
    files, installed package generation when a Saved directory is provided);
  * bootstrap HTTP endpoints (query_client_url, server_info advertising the
    recorder port, queryversionres non-empty Data matching the manifest);
  * real CS_PAK_KEY_QUERY (10031) -> SC_PAK_KEY_NTF (10032) expected response
    probe with key count + complete frame verification and temporary probe
    account cleanup;
  * recorder routing (log and probe evidence through the recorder port);
  * Blueprint + game server persistence path consistency (bp_dir ==
    data_dir/blueprint, sessions registry written by the game server);
  * service health and listener ownership;
  * running binary SHA-256 and embedded commit identity.

Exit code 0 = PASS, 1 = FAIL with reasons printed, 2 = usage error.
No secret key material, passwords, or captured commercial data are printed.
"""
from __future__ import annotations

import argparse
import ctypes
import csv
import hashlib
import io
import json
import os
import re
import shutil
import socket
import stat
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

try:  # Shared allowlist with the isolated quest sweep runner.
    from run_isolated_quest_sweep import REQUIRED_DATASETS, OPTIONAL_RUNTIME_DATASETS
except Exception:  # pragma: no cover - defensive fallback
    REQUIRED_DATASETS = (
        "gameplay.json", "progression.json", "tasks.json", "drops.json",
        "case_catalog.json", "collection.json", "expose.json", "npcs.json",
        "patrol_monsters.json", "wind_roads.json", "business_rewards.json",
        "case_publish_tasks.json", "tmp_teams.json",
        "temporary_characters.json", "battle_attributes.json", "unlock.json",
    )
    OPTIONAL_RUNTIME_DATASETS = (
        "items.json", "motives.json", "achievements.json", "activity_tasks.json",
        "activity_list.json", "battle_data.json", "map_teams.json",
        "newbie.json", "gacha_rules.json",
    )

AUTHORED_DATASETS = tuple(REQUIRED_DATASETS) + tuple(OPTIONAL_RUNTIME_DATASETS)
CORE_REQUIRED_FILES = AUTHORED_DATASETS + (
    "manifest.json", "pak_keys.json", ".content_generation",
)
BINARIES = ("tinsley-server.exe", "tinsley-blueprint.exe", "tinsley-tools.exe")
BLUEPRINT_SEED_FILES = (
    "metadata.json", "catalog_enrichment.json", "entities.json",
    "external_sources.local.json",
)
BLUEPRINT_SEED_DIRS = ("brand",)
BLUEPRINT_OPTIONAL_DIRS = ("assets",)
COPY_METHOD = "independent_copy_readonly"
SCHEMA_VERSION = 1


class PrepareError(RuntimeError):
    """A staging prerequisite or integrity failure."""


def iso_utc() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def sha256_file(path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def file_identity(path):
    st = os.stat(path)
    return st.st_dev, st.st_ino


def is_readonly(path) -> bool:
    try:
        mode = os.stat(path).st_mode
    except OSError:
        return False
    return (mode & (stat.S_IWUSR | stat.S_IWGRP | stat.S_IWOTH)) == 0


def link_count(path) -> int:
    try:
        return int(os.stat(path).st_nlink)
    except OSError:
        return 0


def make_readonly(path) -> None:
    try:
        os.chmod(path, stat.S_IREAD | stat.S_IRGRP | stat.S_IROTH)
    except OSError:
        os.chmod(path, stat.S_IREAD)


def make_writable(path) -> None:
    try:
        os.chmod(path, stat.S_IWRITE | stat.S_IREAD)
    except OSError:
        pass


def normalize_path(value) -> str:
    try:
        resolved = Path(value).resolve()
    except OSError:
        resolved = Path(value).absolute()
    return os.path.normcase(str(resolved))


def version_tuple(text: str):
    parts = []
    for part in str(text).split("."):
        try:
            parts.append(int(part))
        except ValueError:
            parts.append(-1)
    return tuple(parts)


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def looks_like_official_dir(path: Path) -> bool:
    parts = [x.lower() for x in path.parts]
    joined = str(path).lower()
    return (
        any(part in {"saved", "persistentdownloaddir"} for part in parts)
        or "silverpalacelauncherglobal" in joined
        or "silver palace" in joined
    )


# ---------------------------------------------------------------------------
# Manifest, pak keys, version compatibility, packages
# ---------------------------------------------------------------------------

def analyze_manifest(manifest_path) -> dict:
    mpath = Path(manifest_path)
    res = {
        "path": str(mpath), "failures": [], "ok": False, "entry": None,
        "ver": None, "fileinfo_count": 0, "zipinfo_count": 0,
        "fileinfo": {}, "zipped": set(),
    }
    if not mpath.is_file():
        res["failures"].append(f"missing manifest: {mpath}")
        return res
    try:
        doc = read_json(mpath)
    except Exception as e:
        res["failures"].append(f"manifest is not valid JSON: {e}")
        return res
    if not isinstance(doc, dict):
        res["failures"].append("manifest root is not a JSON object")
        return res
    data = doc.get("Data")
    if not isinstance(data, list) or not data or not isinstance(data[0], dict):
        res["failures"].append("manifest missing non-empty Data[0] object")
        return res
    entry = data[0]
    res["entry"] = entry
    ver = entry.get("ver")
    if not isinstance(ver, str) or not ver.strip():
        res["failures"].append("manifest Data[0].ver missing or empty")
    else:
        res["ver"] = ver.strip()

    files = {}
    fileinfo = entry.get("fileinfo")
    if not isinstance(fileinfo, list) or not fileinfo:
        res["failures"].append("manifest Data[0].fileinfo missing or empty")
    else:
        res["fileinfo_count"] = len(fileinfo)
        for idx, item in enumerate(fileinfo):
            if not isinstance(item, dict):
                res["failures"].append(f"manifest fileinfo[{idx}] is not an object")
                continue
            name = item.get("filename")
            size = item.get("size")
            if not isinstance(name, str) or not name:
                res["failures"].append(f"manifest fileinfo[{idx}] missing filename")
                continue
            if name in files:
                res["failures"].append(f"manifest duplicate fileinfo filename: {name}")
                continue
            if not isinstance(size, int) or isinstance(size, bool) or size < 0:
                res["failures"].append(f"manifest fileinfo size invalid for {name}")
            files[name] = item
        res["fileinfo"] = files

    zipinfo = entry.get("zipinfo")
    zipped = set()
    if not isinstance(zipinfo, list) or not zipinfo:
        res["failures"].append("manifest Data[0].zipinfo missing or empty")
    else:
        res["zipinfo_count"] = len(zipinfo)
        for idx, z in enumerate(zipinfo):
            if not isinstance(z, dict):
                res["failures"].append(f"manifest zipinfo[{idx}] is not an object")
                continue
            paks = z.get("paks")
            if not isinstance(paks, list) or not paks:
                res["failures"].append(f"manifest zipinfo[{idx}] missing paks list")
                continue
            zver = z.get("version")
            if zver is not None and res["ver"] and zver != res["ver"]:
                res["failures"].append(
                    f"zipinfo version {zver} != manifest ver {res['ver']}"
                )
            for name in paks:
                if not isinstance(name, str) or not name:
                    res["failures"].append(f"manifest zipinfo[{idx}] has invalid pak name")
                    continue
                if files and name not in files:
                    res["failures"].append(
                        f"zipinfo references unknown manifest file: {name}"
                    )
                zipped.add(name)
        res["zipped"] = zipped
        if files:
            missing = sorted(set(files) - zipped)
            if missing:
                res["failures"].append(
                    f"{len(missing)} manifest files not covered by zipinfo e.g. {missing[:3]}"
                )
    res["ok"] = not res["failures"]
    return res


def analyze_pak_keys(manifest_path, pak_keys_path, manifest_res: dict | None = None,
                     expected_count: int | None = None) -> dict:
    mpath = Path(manifest_path)
    pkpath = Path(pak_keys_path)
    mres = manifest_res or analyze_manifest(mpath)
    res = {
        "path": str(pkpath), "failures": [], "ok": False,
        "pak_keys_count": 0, "valid_key_count": 0,
        "server_predicted_count": 0, "encrypted_paks_in_manifest": 0,
        "matched_manifest_paks": [], "valid_keymap": set(),
        "expected_count": expected_count,
    }
    raw = ""
    if mpath.is_file():
        try:
            raw = mpath.read_text(encoding="utf-8", errors="replace")
        except OSError:
            raw = ""
    # pak_keys.json is what the server reads; the manifest is what it scans.
    pak_text = ""
    if pkpath.is_file():
        try:
            pak_text = pkpath.read_text(encoding="utf-8", errors="replace")
        except OSError as e:
            res["failures"].append(f"cannot read pak_keys.json: {e}")
    else:
        res["failures"].append(f"missing pak_keys.json: {pkpath}")

    manifest_paks = {n for n in mres.get("fileinfo", {}) if n.endswith(".pak")}
    # Server logic: filename appears in the raw pak_keys.json text.
    raw_matches = sorted(n for n in manifest_paks if n and n in pak_text)
    res["server_predicted_count"] = len(raw_matches)
    res["encrypted_paks_in_manifest"] = len(raw_matches)
    res["manifest_pak_names"] = manifest_paks
    res["raw_matches"] = raw_matches

    if not pkpath.is_file():
        res["failures"].append(
            "manifest has 0 encrypted paks because pak_keys.json is missing"
        )
        return res
    try:
        parsed = json.loads(pak_text)
    except Exception as e:
        res["failures"].append(f"pak_keys.json is not valid JSON: {e}")
        return res
    if not isinstance(parsed, list):
        res["failures"].append("pak_keys.json is not a JSON array")
        return res
    res["pak_keys_count"] = len(parsed)
    if len(parsed) == 0:
        res["failures"].append("pak_keys.json contains 0 entries (zero encrypted paks)")

    seen = set()
    valid = {}
    for idx, item in enumerate(parsed):
        if not isinstance(item, dict):
            res["failures"].append(f"pak_keys[{idx}] is not an object")
            continue
        fname = item.get("filename")
        key = item.get("key")
        if not isinstance(fname, str) or not fname:
            res["failures"].append(f"pak_keys[{idx}] missing filename")
            continue
        if fname in seen:
            res["failures"].append(f"pak_keys duplicate filename: {fname}")
            continue
        seen.add(fname)
        if not isinstance(key, str):
            res["failures"].append(f"pak_keys[{idx}] missing key for {fname}")
            continue
        hexkey = key[2:] if key[:2].lower() == "0x" else key
        if len(hexkey) != 64 or not re.fullmatch(r"[0-9a-fA-F]{64}", hexkey):
            res["failures"].append(
                f"pak_keys[{idx}] key is not 64 hex characters for {fname}"
            )
            continue
        valid[fname] = item
    res["valid_keymap"] = set(valid)
    res["valid_key_count"] = len(valid)

    if valid:
        extra = sorted(set(valid) - manifest_paks)
        if extra:
            res["failures"].append(
                f"{len(extra)} pak_keys entries are not manifest .pak files e.g. {extra[:3]}"
            )
    matched = sorted(manifest_paks & set(valid))
    res["matched_manifest_paks"] = matched

    if len(raw_matches) == 0:
        res["failures"].append(
            "manifest has 0 encrypted paks (no manifest .pak matches pak_keys.json)"
        )
    elif len(valid) == 0:
        res["failures"].append("0 valid pak keys loaded from pak_keys.json")
    elif len(raw_matches) != len(valid) or len(matched) != len(valid):
        res["failures"].append(
            "encrypted pak count mismatch: "
            f"manifest={len(raw_matches)} pak_keys={len(valid)} matched={len(matched)}"
        )
    missing_keys = sorted(set(raw_matches) - set(valid))
    if missing_keys:
        res["failures"].append(
            f"{len(missing_keys)} encrypted manifest paks lack a valid key e.g. {missing_keys[:3]}"
        )
    if expected_count is not None and (
        len(raw_matches) != expected_count or len(valid) != expected_count
    ):
        res["failures"].append(
            f"encrypted pak count mismatch: expected {expected_count}, "
            f"manifest={len(raw_matches)} pak_keys={len(valid)}"
        )
    for fname in matched:
        mitem = mres.get("fileinfo", {}).get(fname) or {}
        if "id" not in mitem:
            res["failures"].append(
                f"manifest .pak entry missing id for encrypted pak {fname} (server skips it)"
            )
    res["ok"] = not res["failures"]
    return res


def installed_content_generation(paks_dir) -> str | None:
    best = None
    paks_dir = Path(paks_dir)
    if not paks_dir.is_dir():
        return None
    for entry in paks_dir.iterdir():
        if not entry.is_dir():
            continue
        token = None
        for part in entry.name.split("-"):
            if part.count(".") >= 2 and part and all(c.isdigit() or c == "." for c in part):
                token = part
                break
        if not token:
            continue
        nums = version_tuple(token)
        if len(nums) < 3 or any(x < 0 for x in nums):
            continue
        if best is None or nums > version_tuple(best):
            best = token
    return best


def check_version_compat(data_dir, manifest_res: dict, saved_dir=None,
                         expect_client_version: str | None = None,
                         require_client_version: bool = False) -> dict:
    data_dir = Path(data_dir)
    res = {"failures": [], "ok": False, "manifest_ver": manifest_res.get("ver"),
           "content_generation": None, "client_version": None,
           "client_version_source": None, "manifest_live_version": None,
           "manifest_live_versions": []}
    failures = res["failures"]
    ver = manifest_res.get("ver")
    if not ver:
        failures.append("cannot validate version compatibility without manifest ver")
    marker = data_dir / ".content_generation"
    if not marker.is_file():
        failures.append(f"missing content generation marker: {marker}")
    else:
        try:
            marker_ver = marker.read_text(encoding="utf-8").strip()
        except OSError as e:
            marker_ver = ""
            failures.append(f"cannot read .content_generation: {e}")
        res["content_generation"] = marker_ver
        if not marker_ver:
            failures.append(".content_generation marker is empty")
        elif ver and marker_ver != ver:
            failures.append(
                f"content generation {marker_ver} != manifest ver {ver}"
            )

    # manifest_live_*.json are reference manifests kept in the authored data
    # directory. They are NOT the running client version; validate their
    # filename/Data[0].ver consistency and report the highest available
    # manifest_live version separately.
    live_tokens = []
    for p in sorted(data_dir.glob("manifest_live_*.json")):
        m = re.fullmatch(r"manifest_live_(.+)\.json", p.name)
        token = m.group(1) if m else None
        try:
            doc = read_json(p)
            entry = (doc.get("Data") or [None])[0] if isinstance(doc, dict) else None
            live_ver = entry.get("ver") if isinstance(entry, dict) else None
        except Exception as e:
            failures.append(f"invalid {p.name}: {e}")
            continue
        if not isinstance(live_ver, str) or not live_ver:
            failures.append(f"{p.name} missing Data[0].ver")
            continue
        if token and live_ver != token:
            failures.append(f"{p.name} ver {live_ver} != filename version {token}")
        live_tokens.append(live_ver)
    res["manifest_live_versions"] = sorted(set(live_tokens), key=version_tuple)
    if live_tokens:
        res["manifest_live_version"] = max(live_tokens, key=version_tuple)
        if not ver:
            res["client_version"] = res["manifest_live_version"]
            res["client_version_source"] = "manifest_live"
    if saved_dir:
        saved = Path(saved_dir)
        version_file = saved / "Version" / "Version.txt"
        if version_file.is_file():
            try:
                app_version = version_file.read_text(encoding="utf-8").strip()
            except OSError as e:
                app_version = ""
                failures.append(f"cannot read client Version.txt: {e}")
            if not app_version:
                failures.append(f"client Version.txt is empty: {version_file}")
            else:
                res["client_version"] = app_version
                res["client_version_source"] = str(version_file)
                if ver and app_version != ver:
                    failures.append(
                        f"client app version {app_version} != manifest ver {ver}"
                    )
        else:
            failures.append(f"client Version.txt missing: {version_file}")
        paks = saved / "PersistentDownloadDir" / "Paks"
        installed = installed_content_generation(paks)
        if paks.is_dir():
            res["installed_content_generation"] = installed
            if installed and ver and installed != ver:
                failures.append(
                    f"installed client content generation {installed} != manifest ver {ver}"
                )
        else:
            failures.append(f"Saved package directory missing: {paks}")
    elif require_client_version and not res["client_version"]:
        failures.append("client version unknown: pass --saved-dir containing Version/Version.txt")
    if expect_client_version:
        actual = res["client_version"]
        if actual != expect_client_version:
            failures.append(
                f"client version {actual} != expected {expect_client_version}"
            )
    res["ok"] = not failures
    return res


def check_saved_packages(saved_dir, manifest_res: dict) -> dict:
    res = {"failures": [], "ok": False, "local_count": 0, "manifest_count": 0}
    failures = res["failures"]
    entry = manifest_res.get("entry") or {}
    fileinfo = manifest_res.get("fileinfo") or {}
    zipped = manifest_res.get("zipped") or set()
    res["manifest_count"] = len(fileinfo)
    paks = Path(saved_dir) / "PersistentDownloadDir" / "Paks"
    if not paks.is_dir():
        failures.append(f"Saved package directory missing: {paks}")
        return res
    local = {}
    for d in paks.iterdir():
        if not d.is_dir():
            continue
        for f in d.iterdir():
            if f.is_file():
                local[f.name] = f.stat().st_size
    res["local_count"] = len(local)
    listed = {name: (e.get("size") if isinstance(e, dict) else None)
              for name, e in fileinfo.items()}
    missing = sorted(set(listed) - set(local))
    extra = sorted(set(local) - set(listed))
    bad = sorted(k for k in listed if k in local and listed[k] != local[k])
    unzipped = sorted(set(local) - set(zipped))
    if missing:
        failures.append(f"{len(missing)} manifest files missing locally e.g. {missing[:3]}")
    if extra:
        failures.append(f"{len(extra)} local files not in manifest e.g. {extra[:3]}")
    if bad:
        failures.append(f"{len(bad)} local size mismatches e.g. {bad[:3]}")
    if unzipped:
        failures.append(f"{len(unzipped)} local files not covered by zipinfo e.g. {unzipped[:3]}")
    if len(local) != len(listed):
        failures.append(
            f"package count mismatch: local={len(local)} manifest={len(listed)}"
        )
    res["ok"] = not failures
    return res


# ---------------------------------------------------------------------------
# Stage preparation (independent verified read-only copies, no hardlinks)
# ---------------------------------------------------------------------------

def _copy_verified_readonly(src: Path, dst: Path, record: dict, key: str) -> None:
    if not src.is_file():
        raise PrepareError(f"required source file missing: {src}")
    src_hash = sha256_file(src)
    src_identity = file_identity(src)
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    make_readonly(dst)
    dst_hash = sha256_file(dst)
    if dst_hash != src_hash:
        raise PrepareError(f"copy hash mismatch for {key}: {dst_hash} != {src_hash}")
    dst_identity = file_identity(dst)
    if dst_identity == src_identity:
        raise PrepareError(f"copy shares file identity with source (hardlink): {key}")
    if link_count(dst) != 1:
        raise PrepareError(
            f"copy has {link_count(dst)} links (hardlink forbidden): {key}"
        )
    if not is_readonly(dst):
        raise PrepareError(f"copy is not read-only: {key}")
    record[key] = {
        "sha256": dst_hash,
        "source_sha256": src_hash,
        "size": dst.stat().st_size,
        "readonly": True,
        "link_count": 1,
        "copy_method": COPY_METHOD,
    }


def prepare_stage(source_data, stage_dir, source_bin_dir,
                  copy_blueprint_assets: bool = False,
                  expect_commit: str = "",
                  saved_dir=None) -> dict:
    source_data = Path(source_data).resolve()
    stage_root = Path(stage_dir).absolute()
    source_bin_dir = Path(source_bin_dir).resolve()
    if not source_data.is_dir():
        raise PrepareError(f"source data directory missing: {source_data}")
    if looks_like_official_dir(source_data):
        raise PrepareError(f"refusing official-looking source data directory: {source_data}")
    if not source_bin_dir.is_dir():
        raise PrepareError(f"source binary directory missing: {source_bin_dir}")
    if stage_root.exists():
        if not stage_root.is_dir():
            raise PrepareError(f"stage path exists and is not a directory: {stage_root}")
        if any(stage_root.iterdir()):
            raise PrepareError(f"stage directory must be new/empty: {stage_root}")
    else:
        stage_root.mkdir(parents=True)
    if normalize_path(stage_root) == normalize_path(source_data):
        raise PrepareError("stage directory must differ from source data directory")
    data_dir = stage_root / "data"
    bin_dir = stage_root / "bin"
    logs_dir = stage_root / "logs"
    bp_dir = data_dir / "blueprint"
    for d in (data_dir, bin_dir, logs_dir, bp_dir):
        d.mkdir(parents=True, exist_ok=True)

    # Validate source runtime dependencies before copying anything.
    mres = analyze_manifest(source_data / "manifest.json")
    if mres["failures"]:
        raise PrepareError("source manifest invalid: " + "; ".join(mres["failures"][:5]))
    pres = analyze_pak_keys(source_data / "manifest.json", source_data / "pak_keys.json", mres)
    if pres["failures"]:
        raise PrepareError("source pak keys invalid: " + "; ".join(pres["failures"][:5]))
    vres = check_version_compat(source_data, mres, saved_dir=saved_dir,
                                require_client_version=bool(saved_dir))
    if vres["failures"]:
        raise PrepareError(
            "source version compatibility invalid: " + "; ".join(vres["failures"][:5])
        )

    files_record = {}
    missing = [n for n in CORE_REQUIRED_FILES if not (source_data / n).is_file()]
    if missing:
        raise PrepareError(f"source data missing required runtime files: {missing}")
    for name in CORE_REQUIRED_FILES:
        _copy_verified_readonly(source_data / name, data_dir / name, files_record, name)
    for src in sorted(source_data.glob("manifest_live_*.json")):
        _copy_verified_readonly(src, data_dir / src.name, files_record, src.name)
    for optional in ("server_info_official.json", "server_info.json"):
        if (source_data / optional).is_file():
            _copy_verified_readonly(
                source_data / optional, data_dir / optional, files_record, optional
            )

    # Blueprint seed files only; never copy admin/password/session/audit state.
    for name in BLUEPRINT_SEED_FILES:
        src = source_data / "blueprint" / name
        if src.is_file():
            _copy_verified_readonly(
                src, bp_dir / name, files_record, f"blueprint/{name}"
            )
    for dname in BLUEPRINT_SEED_DIRS + (
        BLUEPRINT_OPTIONAL_DIRS if copy_blueprint_assets else ()
    ):
        sdir = source_data / "blueprint" / dname
        if not sdir.is_dir():
            continue
        for src in sorted(p for p in sdir.rglob("*") if p.is_file()):
            rel = src.relative_to(source_data).as_posix()
            _copy_verified_readonly(src, data_dir / rel, files_record, rel)

    binaries_record = {}
    for name in BINARIES:
        src = source_bin_dir / name
        if not src.is_file():
            raise PrepareError(f"required source binary missing: {src}")
        dst = bin_dir / name
        src_hash = sha256_file(src)
        shutil.copyfile(src, dst)
        make_readonly(dst)
        dst_hash = sha256_file(dst)
        if dst_hash != src_hash:
            raise PrepareError(f"binary copy hash mismatch for {name}")
        if file_identity(src) == file_identity(dst) or link_count(dst) != 1:
            raise PrepareError(f"binary copy is hardlinked: {name}")
        if not is_readonly(dst):
            raise PrepareError(f"binary copy is not read-only: {name}")
        binaries_record[name] = {
            "source_path": str(src),
            "source_sha256": src_hash,
            "sha256": dst_hash,
            "size": dst.stat().st_size,
            "readonly": True,
            "link_count": 1,
            "copy_method": COPY_METHOD,
        }

    commit = expect_commit
    if not commit:
        try:
            r = subprocess.run(
                ["git", "-C", str(ROOT), "rev-parse", "HEAD"],
                capture_output=True, text=True, timeout=30,
            )
            commit = r.stdout.strip() if r.returncode == 0 else ""
        except Exception:
            commit = ""

    provenance = {
        "schema_version": SCHEMA_VERSION,
        "created_utc": iso_utc(),
        "copy_method": COPY_METHOD,
        "hardlinks_allowed": False,
        "source_data_dir": str(source_data),
        "source_bin_dir": str(source_bin_dir),
        "stage_dir": str(stage_root.resolve()),
        "data_dir": str(data_dir.resolve()),
        "bp_dir": str(bp_dir.resolve()),
        "source_commit": commit,
        "files": files_record,
        "binaries": binaries_record,
        "protected_files": sorted(files_record),
        "pak_keys": {
            "count": pres["valid_key_count"],
            "sha256": files_record["pak_keys.json"]["sha256"],
        },
        "manifest": {
            "ver": mres["ver"],
            "fileinfo_count": mres["fileinfo_count"],
            "zipinfo_count": mres["zipinfo_count"],
            "encrypted_paks_expected": pres["server_predicted_count"],
            "sha256": files_record["manifest.json"]["sha256"],
        },
        "version_compat": {
            "content_generation": vres["content_generation"],
            "client_version": vres["client_version"],
            "client_version_source": vres.get("client_version_source"),
            "manifest_live_version": vres.get("manifest_live_version"),
        },
        "blueprint_assets_copied": bool(copy_blueprint_assets),
    }
    prov_path = stage_root / "provenance.json"
    prov_path.write_text(json.dumps(provenance, indent=1), encoding="utf-8")
    return provenance


# ---------------------------------------------------------------------------
# Stage hardening checks (hardlink rejection, read-only, provenance hashes)
# ---------------------------------------------------------------------------

def check_stage_file_hardening(stage_dir, data_dir, provenance_path=None,
                               source_data=None, require_provenance: bool = True) -> dict:
    failures = []
    info = {"provenance_checked": False, "files_checked": 0, "binaries_checked": 0}
    data_dir = Path(data_dir)
    stage_dir = Path(stage_dir) if stage_dir else None
    prov_doc = None
    prov_file = Path(provenance_path) if provenance_path else (
        stage_dir / "provenance.json" if stage_dir else None
    )
    if prov_file and prov_file.is_file():
        try:
            prov_doc = read_json(prov_file)
            info["provenance_checked"] = True
        except Exception as e:
            failures.append(f"invalid stage provenance {prov_file}: {e}")
            prov_doc = None
    elif require_provenance:
        failures.append(
            f"missing stage provenance file: {prov_file}"
        )

    # Core protected runtime files always checked.
    protected_rel = list(CORE_REQUIRED_FILES)
    for p in sorted(data_dir.glob("manifest_live_*.json")):
        protected_rel.append(p.name)
    for name in ("server_info_official.json", "server_info.json"):
        if (data_dir / name).is_file():
            protected_rel.append(name)
    for name in BLUEPRINT_SEED_FILES:
        rel = f"blueprint/{name}"
        if (data_dir / rel).is_file():
            protected_rel.append(rel)
    if prov_doc:
        for rel in prov_doc.get("files", {}):
            if rel not in protected_rel:
                protected_rel.append(rel)
    seen = set()
    protected_rels = []
    for rel in protected_rel:
        if rel not in seen:
            seen.add(rel)
            protected_rels.append(rel)

    src_root = Path(source_data).resolve() if source_data else None
    for rel in protected_rels:
        path = data_dir / rel
        if not path.is_file():
            failures.append(f"protected runtime file missing: {rel}")
            continue
        info["files_checked"] += 1
        nlinks = link_count(path)
        if nlinks != 1:
            failures.append(
                f"writable/hardlink dependency rejected: {rel} has link count {nlinks} "
                "(isolated stage must use independent copies, not hardlinks)"
            )
        if src_root is not None:
            src = src_root / rel
            if src.is_file():
                if file_identity(src) == file_identity(path):
                    failures.append(
                        f"stage file shares inode with source (hardlink): {rel}"
                    )
                try:
                    if sha256_file(src) != sha256_file(path):
                        failures.append(f"stage copied file hash differs from source: {rel}")
                except OSError as e:
                    failures.append(f"cannot hash {rel} for source comparison: {e}")
        if not is_readonly(path):
            failures.append(
                f"protected dependency is writable; read-only copy required: {rel}"
            )
        if prov_doc:
            entry = (prov_doc.get("files") or {}).get(rel)
            if not entry:
                # Files not listed in provenance are allowed only if not protected core.
                failures.append(f"provenance does not pin file: {rel}")
            else:
                actual = sha256_file(path)
                if actual != entry.get("sha256"):
                    failures.append(
                        f"stage file hash differs from provenance: {rel} "
                        f"{actual} != {entry.get('sha256')}"
                    )
                if entry.get("copy_method") == "hardlink":
                    failures.append(f"provenance records forbidden hardlink copy for {rel}")
                if entry.get("link_count") not in (None, 1):
                    failures.append(
                        f"provenance records non-single link count for {rel}: {entry.get('link_count')}"
                    )
    if prov_doc:
        for name, entry in (prov_doc.get("binaries") or {}).items():
            if stage_dir:
                bpath = stage_dir / "bin" / name
            elif prov_doc.get("stage_dir"):
                bpath = Path(prov_doc["stage_dir"]) / "bin" / name
            else:
                bpath = Path(entry.get("path", ""))
            if not bpath.is_file():
                failures.append(f"staged binary missing: {name}")
                continue
            info["binaries_checked"] += 1
            if link_count(bpath) != 1:
                failures.append(
                    f"staged binary has {link_count(bpath)} links (hardlink forbidden): {name}"
                )
            if not is_readonly(bpath):
                failures.append(f"staged binary is writable; read-only copy required: {name}")
            actual = sha256_file(bpath)
            if actual != entry.get("sha256"):
                failures.append(f"staged binary hash differs from provenance: {name}")
            if entry.get("copy_method") == "hardlink":
                failures.append(f"provenance records forbidden hardlink for binary {name}")
            src_path = entry.get("source_path")
            if src_path and Path(src_path).is_file():
                if file_identity(src_path) == file_identity(bpath):
                    failures.append(f"staged binary shares inode with source: {name}")
    return {"ok": not failures, "failures": failures, "info": info, "provenance": prov_doc}


# ---------------------------------------------------------------------------
# Server / recorder / blueprint log checks
# ---------------------------------------------------------------------------

def strip_ansi(text: str) -> str:
    return re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", text or "")


def analyze_pak_key_log(ps_log_text: str, expected_count: int | None = None) -> dict:
    res = {"failures": [], "ok": False, "counts": [], "last_count": None}
    failures = res["failures"]
    ps_log_text = strip_ansi(ps_log_text)
    counts = [int(x) for x in re.findall(r"pak keys:\s*(\d+)\s+encrypted paks in manifest", ps_log_text)]
    res["counts"] = counts
    if not counts:
        failures.append(
            "server log has no 'pak keys: N encrypted paks in manifest' line"
        )
    else:
        last = counts[-1]
        res["last_count"] = last
        if last == 0:
            failures.append(
                "server log reports 0 encrypted paks in manifest; "
                "pak_keys.json missing/unreadable and client PakKey step will time out"
            )
        elif expected_count is not None and last != expected_count:
            failures.append(
                f"server log reports {last} encrypted paks but manifest/pak_keys expect {expected_count}"
            )
    if "pak keys: cannot read manifest.json" in ps_log_text:
        failures.append("server log shows pak keys cannot read manifest.json")
    if "pak keys: manifest parse error" in ps_log_text:
        failures.append("server log shows manifest parse error while loading pak keys")
    res["ok"] = not failures
    return res


def analyze_ps_log(ps_log_text: str, expected_count: int | None = None,
                   ps_gate_port: int | None = None,
                   recorder_port: int | None = None) -> dict:
    ps_log_text = strip_ansi(ps_log_text)
    res = analyze_pak_key_log(ps_log_text, expected_count)
    failures = res["failures"]
    if ps_gate_port is not None:
        if f"gateway listening on 127.0.0.1:{ps_gate_port}" not in ps_log_text:
            failures.append(
                f"PS log does not show gateway listening on 127.0.0.1:{ps_gate_port}"
            )
    if ps_gate_port is not None and recorder_port is not None:
        if (
            f"gateway advertising public port {recorder_port} (listen port {ps_gate_port})"
            not in ps_log_text
        ):
            failures.append(
                f"PS log does not show public port {recorder_port} advertisement "
                f"(listen port {ps_gate_port}); recorder routing not applied"
            )
    elif recorder_port is not None:
        if f"gateway advertising public port {recorder_port}" not in ps_log_text:
            failures.append(
                f"PS log does not show public port {recorder_port} advertisement"
            )
    res["ok"] = not failures
    return res


def analyze_recorder_log(rec_log_text: str, recorder_port: int) -> dict:
    rec_log_text = strip_ansi(rec_log_text)
    failures = []
    if f"gateway listening on 127.0.0.1:{recorder_port}" not in rec_log_text:
        failures.append(
            f"recorder log does not show gateway listening on 127.0.0.1:{recorder_port}"
        )
    if "udp channel handled by the recorder" not in rec_log_text:
        failures.append("recorder log does not show MITM UDP channel mode")
    return {"ok": not failures, "failures": failures}


def analyze_blueprint_log(bp_log_text: str, data_dir) -> dict:
    bp_log_text = strip_ansi(bp_log_text)
    failures = []
    res = {"ok": False, "failures": failures, "data_dir": None, "bp_dir": None}
    m = re.search(r"data_dir=(.*?)\s+bp_dir=(.*?)\s+web_dist=", bp_log_text)
    if not m:
        failures.append(
            "Blueprint log has no startup line with data_dir/bp_dir paths"
        )
        return res
    logged_data = m.group(1).strip()
    logged_bp = m.group(2).strip()
    res["data_dir"] = logged_data
    res["bp_dir"] = logged_bp
    expected_data = Path(data_dir)
    expected_bp = expected_data / "blueprint"
    if normalize_path(logged_data) != normalize_path(expected_data):
        failures.append(
            f"Blueprint data_dir {logged_data} != stage data_dir {expected_data}"
        )
    if normalize_path(logged_bp) != normalize_path(expected_bp):
        failures.append(
            f"Blueprint bp_dir {logged_bp} != game server persistence dir {expected_bp}"
        )
    res["ok"] = not failures
    return res


def check_sessions_registry(data_dir, ps_pid: int | None = None,
                            allowed_pids=None) -> dict:
    failures = []
    path = Path(data_dir) / "blueprint" / "sessions.json"
    res = {"ok": False, "failures": failures, "path": str(path), "gateway_pid": None}
    if not path.is_file():
        failures.append(
            f"game server session registry missing (expected persistence under data/blueprint): {path}"
        )
        return res
    try:
        doc = read_json(path)
    except Exception as e:
        failures.append(f"session registry is not valid JSON: {e}")
        return res
    if not isinstance(doc, dict):
        failures.append("session registry root is not an object")
        return res
    if doc.get("schema") != 1:
        failures.append(f"session registry schema {doc.get('schema')!r} != 1")
    gpid = doc.get("gateway_pid")
    res["gateway_pid"] = gpid
    allowed = set()
    if ps_pid is not None:
        allowed.add(int(ps_pid))
    for pid in (allowed_pids or ()):
        if isinstance(pid, int):
            allowed.add(pid)
    if not isinstance(gpid, int):
        failures.append("session registry missing numeric gateway_pid")
    elif allowed and gpid not in allowed:
        failures.append(
            f"session registry gateway_pid {gpid} is not one of the live "
            f"tinsley-server listener PIDs {sorted(allowed)}"
        )
    if not isinstance(doc.get("sessions"), list):
        failures.append("session registry missing sessions list")
    res["ok"] = not failures
    return res


# ---------------------------------------------------------------------------
# HTTP bootstrap endpoint validation
# ---------------------------------------------------------------------------

def http_json(url: str, timeout: float = 5.0):
    req = urllib.request.Request(url, headers={"Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        body = r.read().decode("utf-8", errors="replace")
        return r.status, json.loads(body)


def validate_query_client_url(doc, expected_base: str) -> dict:
    failures = []
    if not isinstance(doc, dict):
        failures.append("query_client_url response is not a JSON object")
        return {"ok": False, "failures": failures}
    if doc.get("ReqResult") != "OK":
        failures.append(f"query_client_url ReqResult={doc.get('ReqResult')!r}")
    data = doc.get("Data")
    urls_regions = data.get("urls") if isinstance(data, dict) else None
    if not isinstance(urls_regions, dict) or not urls_regions:
        failures.append("query_client_url Data.urls missing or empty")
        return {"ok": False, "failures": failures}
    allowed = (
        expected_base,
        expected_base + "/server_info",
        expected_base + "/gacha/redirect",
    )
    checked = 0
    for region, region_val in urls_regions.items():
        if not isinstance(region_val, dict):
            failures.append(f"query_client_url region {region} is not an object")
            continue
        urls = region_val.get("urls")
        if not isinstance(urls, dict) or not urls:
            failures.append(f"query_client_url region {region} missing urls")
            continue
        for key, value in urls.items():
            checked += 1
            if not isinstance(value, str) or not value.startswith(expected_base):
                failures.append(
                    f"query_client_url {region}.{key}={value!r} does not reference {expected_base}"
                )
            elif value != expected_base and value not in allowed and not value.startswith(expected_base + "/"):
                failures.append(
                    f"query_client_url {region}.{key}={value!r} not a local PS HTTP URL"
                )
    if checked == 0:
        failures.append("query_client_url has no URL entries")
    return {"ok": not failures, "failures": failures, "checked": checked}


def validate_server_info(doc, recorder_port: int, ps_gate_port: int,
                         public_host: str = "127.0.0.1") -> dict:
    failures = []
    res = {"ok": False, "failures": failures, "ports": []}
    if not isinstance(doc, dict):
        failures.append("server_info response is not a JSON object")
        return res
    if doc.get("Code") != 0:
        failures.append(f"server_info Code={doc.get('Code')!r} != 0")
    recs = doc.get("server_info")
    if not isinstance(recs, list) or not recs:
        failures.append("server_info has no server_info records")
        return res
    for rec in recs:
        if not isinstance(rec, dict):
            failures.append("server_info record is not an object")
            continue
        addrs = []
        if isinstance(rec.get("addr"), dict):
            addrs.append(rec["addr"])
        if isinstance(rec.get("addrs"), list):
            addrs.extend(a for a in rec["addrs"] if isinstance(a, dict))
        if not addrs:
            failures.append("server_info record has no addr/addrs")
        for a in addrs:
            port = a.get("port")
            res["ports"].append(port)
            if port != recorder_port:
                failures.append(
                    f"server_info advertises port {port}, expected recorder port {recorder_port}"
                )
            if port == ps_gate_port:
                failures.append(
                    f"server_info advertises internal PS gate port {ps_gate_port}; "
                    "fresh client will bypass recorder"
                )
            ip = a.get("ip")
            if ip not in (public_host, "localhost", "127.0.0.1"):
                failures.append(f"server_info advertises unexpected host {ip!r}")
    res["ok"] = not failures
    return res


def validate_queryversionres(doc, manifest_entry: dict) -> dict:
    failures = []
    res = {"ok": False, "failures": failures, "served_ver": None,
           "served_files": 0, "served_zips": 0}
    if not isinstance(doc, dict):
        failures.append("queryversionres response is not a JSON object")
        return res
    if doc.get("ReqResult") != "OK":
        failures.append(f"queryversionres ReqResult={doc.get('ReqResult')!r}")
    data = doc.get("Data")
    if not isinstance(data, list) or not data:
        failures.append(
            "queryversionres returned empty Data (manifest guard/Saved dir config missing?)"
        )
        return res
    entry = data[0]
    if not isinstance(entry, dict):
        failures.append("queryversionres Data[0] is not an object")
        return res
    res["served_ver"] = entry.get("ver")
    fi = entry.get("fileinfo")
    zi = entry.get("zipinfo")
    res["served_files"] = len(fi) if isinstance(fi, list) else 0
    res["served_zips"] = len(zi) if isinstance(zi, list) else 0
    expected_ver = manifest_entry.get("ver")
    if entry.get("ver") != expected_ver:
        failures.append(
            f"queryversionres ver {entry.get('ver')!r} != manifest ver {expected_ver!r}"
        )
    exp_fi = manifest_entry.get("fileinfo")
    if not isinstance(fi, list) or not isinstance(exp_fi, list) or len(fi) != len(exp_fi):
        failures.append(
            f"queryversionres fileinfo count {res['served_files']} != manifest {len(exp_fi or [])}"
        )
    exp_zi = manifest_entry.get("zipinfo")
    if not isinstance(zi, list) or not isinstance(exp_zi, list) or len(zi) != len(exp_zi):
        failures.append(
            f"queryversionres zipinfo count {res['served_zips']} != manifest {len(exp_zi or [])}"
        )
    try:
        same = json.dumps(entry, sort_keys=True) == json.dumps(manifest_entry, sort_keys=True)
    except Exception:
        same = False
    if not same:
        failures.append("queryversionres Data[0] does not match the stage manifest entry")
    res["ok"] = not failures
    return res


def run_http_bootstrap_checks(ps_http_port: int, recorder_port: int,
                              ps_gate_port: int, manifest_res: dict,
                              public_host: str = "127.0.0.1",
                              timeout: float = 5.0) -> dict:
    failures = []
    res = {"failures": failures, "ok": False, "details": {}}
    expected_base = f"http://{public_host}:{ps_http_port}"
    urls = [
        ("query_client_url", f"{expected_base}/query_client_url"),
        ("query_client_url_v1", f"{expected_base}/1.0/Release/query_client_url"),
    ]
    for label, url in urls:
        try:
            status, doc = http_json(url, timeout)
            if status != 200:
                failures.append(f"{label} HTTP {status}")
            v = validate_query_client_url(doc, expected_base)
            for f in v["failures"]:
                failures.append(f"{label}: {f}")
            res["details"][label] = {"status": status, **v}
        except Exception as e:
            failures.append(f"cannot query {url}: {e}")
    try:
        status, doc = http_json(f"{expected_base}/server_info", timeout)
        if status != 200:
            failures.append(f"server_info HTTP {status}")
        v = validate_server_info(doc, recorder_port, ps_gate_port, public_host)
        for f in v["failures"]:
            failures.append(f"server_info: {f}")
        res["details"]["server_info"] = {"status": status, **v}
    except Exception as e:
        failures.append(f"cannot query {expected_base}/server_info: {e}")
    entry = manifest_res.get("entry")
    ver = manifest_res.get("ver") or "1.0.1.16"
    if isinstance(entry, dict):
        q = urllib.parse.urlencode({
            "ver": ver, "env": "Release", "plat": "Win64", "region": "glb_release",
            "platform": "windows_oversea_release", "udid": "tinsley-preflight",
            "uuid": "HotUpdate_User",
        })
        url = f"{expected_base}/1.0/Release/queryversionres?{q}"
        try:
            status, doc = http_json(url, timeout)
            if status != 200:
                failures.append(f"queryversionres HTTP {status}")
            v = validate_queryversionres(doc, entry)
            for f in v["failures"]:
                failures.append(f"queryversionres: {f}")
            res["details"]["queryversionres"] = {"status": status, **v}
        except Exception as e:
            failures.append(f"cannot query {url}: {e}")
    else:
        failures.append("cannot validate queryversionres without a valid manifest entry")
    res["ok"] = not failures
    return res


# ---------------------------------------------------------------------------
# Live listener / process / binary identity checks
# ---------------------------------------------------------------------------

def netstat_rows():
    try:
        out = subprocess.run(
            ["netstat", "-ano"], capture_output=True, text=True, timeout=20
        ).stdout
    except Exception:
        return []
    rows = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) < 5 or parts[0].upper() != "TCP":
            continue
        local, foreign, state, pid_s = parts[1], parts[2], parts[3], parts[4]
        if not pid_s.isdigit():
            continue
        try:
            _, lp = local.rsplit(":", 1)
            _, rp = foreign.rsplit(":", 1)
            rows.append({
                "local_port": int(lp), "remote_port": int(rp),
                "state": state.upper(), "pid": int(pid_s),
            })
        except ValueError:
            continue
    return rows


def listening_pids(rows, port: int):
    return sorted({r["pid"] for r in rows if r["state"] == "LISTENING" and r["local_port"] == port})


def process_map():
    try:
        out = subprocess.run(
            ["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True, timeout=20
        ).stdout
    except Exception:
        return {}
    procs = {}
    for row in csv.reader(io.StringIO(out)):
        if len(row) >= 2 and row[1].strip().isdigit():
            procs[int(row[1].strip())] = row[0]
    return procs


def process_executable(pid: int) -> str | None:
    if os.name != "nt":
        try:
            return os.readlink(f"/proc/{pid}/exe")
        except OSError:
            return None
    try:
        k32 = ctypes.windll.kernel32
        handle = k32.OpenProcess(0x1000, False, int(pid))
        if not handle:
            return None
        size = ctypes.c_ulong(1024)
        buf = ctypes.create_unicode_buffer(1024)
        ok = k32.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size))
        k32.CloseHandle(handle)
        return buf.value if ok else None
    except Exception:
        return None


def resolve_expected_commit(value: str) -> str:
    if not value:
        return ""
    try:
        r = subprocess.run(
            ["git", "-C", str(ROOT), "rev-parse", "--verify", f"{value}^{{commit}}"],
            capture_output=True, text=True, timeout=30,
        )
        if r.returncode == 0 and r.stdout.strip():
            return r.stdout.strip()
    except Exception:
        pass
    return value


def check_binary_identity(stage_dir, server_exe, blueprint_exe, tools_exe,
                          expect_commit="", expect_server_sha="",
                          expect_blueprint_sha="", provenance=None,
                          live_pids=None) -> dict:
    failures = []
    res = {"failures": failures, "ok": False, "hashes": {}, "embedded_commit": None}
    exes = {
        "server": Path(server_exe),
        "blueprint": Path(blueprint_exe),
        "tools": Path(tools_exe),
    }
    hashes = {}
    for key, path in exes.items():
        if not path.is_file():
            failures.append(f"{key} binary missing: {path}")
            continue
        digest = sha256_file(path)
        hashes[key] = digest
        res["hashes"][key] = digest
        pentry = (provenance or {}).get("binaries", {}).get(path.name) if provenance else None
        if pentry and pentry.get("sha256") != digest:
            failures.append(
                f"{key} binary hash {digest} != stage provenance {pentry.get('sha256')}"
            )
    if expect_server_sha and hashes.get("server") and hashes["server"].lower() != expect_server_sha.lower():
        failures.append(
            f"server binary sha256 {hashes['server']} != expected {expect_server_sha}"
        )
    if expect_blueprint_sha and hashes.get("blueprint") and hashes["blueprint"].lower() != expect_blueprint_sha.lower():
        failures.append(
            f"blueprint binary sha256 {hashes['blueprint']} != expected {expect_blueprint_sha}"
        )
    if expect_commit:
        full = resolve_expected_commit(expect_commit)
        res["expected_commit"] = full
        if provenance and provenance.get("source_commit") and full:
            if provenance["source_commit"] != full and not full.startswith(provenance["source_commit"]):
                failures.append(
                    f"stage prepared at commit {provenance['source_commit']} != expected {full}"
                )
        bp = exes["blueprint"]
        if bp.is_file():
            data = bp.read_bytes()
            needle = full.encode("utf-8")
            if needle not in data:
                failures.append(
                    f"Blueprints binary does not embed expected commit {full} "
                    "(binary/commit identity mismatch)"
                )
            else:
                res["embedded_commit"] = full
        else:
            failures.append("cannot verify embedded commit: blueprint binary missing")

    if live_pids:
        expected_paths = {
            "server": exes["server"], "blueprint": exes["blueprint"],
        }
        for role, pids in live_pids.items():
            expected = expected_paths.get("server" if role in ("ps", "recorder") else role)
            for pid in pids or []:
                exe = process_executable(pid)
                if not exe:
                    failures.append(f"cannot resolve running executable for PID {pid}")
                    continue
                if expected and normalize_path(exe) != normalize_path(expected):
                    failures.append(
                        f"running {role} PID {pid} executable {exe} != expected {expected}"
                    )
    res["ok"] = not failures
    return res


def check_live_services(ports: dict, expected_roles: dict,
                        require_blueprint: bool = True,
                        blueprint_port: int = 18798) -> dict:
    failures = []
    res = {"failures": failures, "ok": False, "pids": {}, "listener_port_status": {}}
    rows = netstat_rows()
    procs = process_map()
    pids = {}
    for name, port in ports.items():
        if port is None:
            continue
        found = listening_pids(rows, port)
        res["listener_port_status"][name] = found
        if len(found) != 1:
            failures.append(f"expected one {name} listener on {port}, got {found}")
            continue
        pid = found[0]
        pids[name] = pid
        expected_proc = expected_roles.get(name)
        actual_proc = procs.get(pid, "?")
        if expected_proc and expected_proc.lower() not in actual_proc.lower():
            failures.append(
                f"{name} listener PID {pid} is {actual_proc}, expected {expected_proc}"
            )
    if pids.get("ps_gate") and pids.get("ps_http") and pids["ps_gate"] != pids["ps_http"]:
        failures.append("PS gate and PS HTTP listeners have different PIDs")
    if pids.get("recorder") and pids.get("recorder_http") and pids["recorder"] != pids["recorder_http"]:
        failures.append("recorder gate and recorder HTTP listeners have different PIDs")
    if pids.get("ps_gate") and pids.get("recorder") and pids["ps_gate"] == pids["recorder"]:
        failures.append("PS and recorder listeners share the same PID; recorder is not separate")
    if require_blueprint:
        bp = listening_pids(rows, blueprint_port)
        res["listener_port_status"]["blueprint"] = bp
        if len(bp) != 1:
            failures.append(f"expected one Blueprint listener on {blueprint_port}, got {bp}")
        else:
            pids["blueprint"] = bp[0]
            procs_name = procs.get(bp[0], "?")
            if "tinsley-blueprint" not in procs_name.lower():
                failures.append(
                    f"Blueprint listener PID {bp[0]} is {procs_name}, not tinsley-blueprint"
                )
    if pids.get("ps_gate") and pids.get("blueprint") and pids["ps_gate"] == pids["blueprint"]:
        failures.append("PS and Blueprint listeners share the same PID")
    res["pids"] = pids
    res["ok"] = not failures
    return res


def check_blueprint_http(blueprint_port: int, require_isolated: bool = True,
                         timeout: float = 5.0) -> dict:
    failures = []
    res = {"failures": failures, "ok": False, "environment": None}
    url = f"http://127.0.0.1:{blueprint_port}/api/auth/status"
    try:
        status, doc = http_json(url, timeout)
    except Exception as e:
        failures.append(f"cannot query Blueprint {url}: {e}")
        return res
    if status != 200:
        failures.append(f"Blueprint auth status HTTP {status}")
    env = doc.get("environment") if isinstance(doc, dict) else None
    res["environment"] = env
    if not isinstance(env, dict):
        failures.append("Blueprint auth status missing environment block")
    else:
        if require_isolated and env.get("id") != "isolated":
            failures.append(
                f"Blueprint environment {env.get('id')!r} != isolated; refusing live/staging stage"
            )
        if env.get("is_live") is True:
            failures.append("Blueprint reports live environment; isolated acceptance expected")
    res["ok"] = not failures
    return res


# ---------------------------------------------------------------------------
# Pak-key expected-response probe (real 10031 -> 10032, account cleanup)
# ---------------------------------------------------------------------------

def encode_varint(n: int) -> bytes:
    n = int(n) & ((1 << 64) - 1)
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def field_varint(num: int, value: int) -> bytes:
    return encode_varint(num << 3) + encode_varint(value)


def field_bytes(num: int, value) -> bytes:
    if isinstance(value, str):
        value = value.encode("utf-8")
    return encode_varint((num << 3) | 2) + encode_varint(len(value)) + value


def role_id_for(account: str) -> int:
    h = 0xCBF29CE484222325
    for b in account.encode("utf-8"):
        h ^= b
        h = (h * 0x100000001B3) & ((1 << 64) - 1)
    return 1_000_000_000 + (h % 3_000_000_000)


def encode_pak_key_query(manifest_ver: str) -> bytes:
    # Same 64-byte body shape observed from the real client 10031 frame.
    return (
        field_bytes(3, "glb_release")
        + field_bytes(4, manifest_ver or "1.0.1.16")
        + field_bytes(5, "Win64")
        + field_bytes(6, "windows_oversea_release")
        + field_bytes(1, "Release")
    )


def parse_fields(data: bytes):
    out = []
    i = 0
    n = len(data)
    while i < n:
        tag = 0
        shift = 0
        while True:
            if i >= n:
                return out
            x = data[i]
            i += 1
            tag |= (x & 0x7F) << shift
            shift += 7
            if not (x & 0x80):
                break
        field, wire = tag >> 3, tag & 7
        if wire == 0:
            val = 0
            shift = 0
            while True:
                if i >= n:
                    return out
                x = data[i]
                i += 1
                val |= (x & 0x7F) << shift
                shift += 7
                if not (x & 0x80):
                    break
            out.append((field, 0, val))
        elif wire == 2:
            ln = 0
            shift = 0
            while True:
                if i >= n:
                    return out
                x = data[i]
                i += 1
                ln |= (x & 0x7F) << shift
                shift += 7
                if not (x & 0x80):
                    break
            if i + ln > n:
                return out
            out.append((field, 2, data[i:i + ln]))
            i += ln
        elif wire == 1:
            if i + 8 > n:
                return out
            out.append((field, 1, data[i:i + 8]))
            i += 8
        elif wire == 5:
            if i + 4 > n:
                return out
            out.append((field, 5, data[i:i + 4]))
            i += 4
        else:
            return out
    return out


def parse_pak_key_ntf(body: bytes) -> dict:
    entries = []
    is_finished = False
    for field, wire, value in parse_fields(body):
        if field == 1 and wire == 2:
            key = None
            pid = None
            for ef, ew, ev in parse_fields(value):
                if ef == 2 and ew == 2:
                    key = ev
                elif ef == 3 and ew == 0:
                    pid = ev
            if key:
                entries.append((pid, key))
        elif field == 2 and wire == 0:
            if value == 1:
                is_finished = True
    return {"entries": entries, "is_finished": is_finished}


def summarize_pak_key_replies(replies, expected_count: int) -> dict:
    failures = []
    frames = []
    total = 0
    complete = False
    for cmd, body in replies:
        if int(cmd) != 10032:
            continue
        parsed = parse_pak_key_ntf(bytes(body))
        frames.append({
            "length": len(body),
            "entries": len(parsed["entries"]),
            "is_finished": parsed["is_finished"],
        })
        total += len(parsed["entries"])
        if parsed["is_finished"]:
            complete = True
    res = {"failures": failures, "ok": False, "frames": frames,
           "frame_count": len(frames), "entry_count": total,
           "complete_frame": complete}
    if not frames:
        failures.append("no SC_PAK_KEY_NTF (10032) replies received for 10031")
    else:
        if total == 0:
            failures.append("10032 frames contained 0 pak key entries")
        elif expected_count is not None and total != expected_count:
            failures.append(
                f"10032 key count {total} != expected encrypted pak count {expected_count}"
            )
        if not complete:
            failures.append("10032 sequence has no complete frame (is_finished=true)")
    res["ok"] = not failures
    return res


def cleanup_account_files(data_dir, account: str, baseline=None) -> dict:
    data_dir = Path(data_dir)
    baseline = set(baseline or ())
    removed = []
    errors = []
    for _attempt in range(5):
        remaining = []
        for p in sorted(data_dir.glob(f"*{account}*")):
            if p.name in baseline:
                continue
            if p.is_dir():
                try:
                    shutil.rmtree(p)
                    removed.append(p.name)
                except OSError as e:
                    errors.append(f"{p.name}: {e}")
                continue
            try:
                if not is_readonly(p):
                    pass
                p.unlink()
                removed.append(p.name)
            except OSError:
                try:
                    make_writable(p)
                    p.unlink()
                    removed.append(p.name)
                except OSError as e:
                    remaining.append(p.name)
                    errors.append(f"{p.name}: {e}")
        if not remaining:
            break
        time.sleep(0.1)
    still = sorted(
        p.name for p in data_dir.glob(f"*{account}*") if p.name not in baseline
    )
    return {"removed": sorted(set(removed)), "remaining": still,
            "errors": errors, "ok": not still}


def run_pak_key_probe(port: int, data_dir, tools_exe, expected_count: int,
                      manifest_ver: str, ps_log_path=None,
                      recorder_log_path=None, wait_ms: int = 400,
                      require_recorder_evidence: bool = False,
                      timeout: float = 90.0) -> dict:
    data_dir = Path(data_dir)
    tools_exe = Path(tools_exe)
    res = {
        "failures": [], "ok": False, "account": None, "frame_count": 0,
        "entry_count": 0, "complete_frame": False, "cleanup_ok": False,
    }
    failures = res["failures"]
    if not tools_exe.is_file():
        failures.append(f"replay tools binary missing: {tools_exe}")
        return res
    if expected_count is None or expected_count <= 0:
        failures.append(
            f"cannot run 10031 expected-response probe: expected encrypted pak count is {expected_count}"
        )
        return res
    stamp = int(time.time() * 1000) % 100000000
    account = f"preflightpk{stamp:08d}{os.getpid() % 1000:03d}"
    res["account"] = account
    baseline = {p.name for p in data_dir.glob(f"*{account}*")}
    # Probe login can create a Welcome Mail entitlement for a fresh probe
    # account when a template is active. Snapshot the durable Blueprint state
    # files so the probe leaves no delivery ledger or session mutation behind.
    bp_dir = data_dir / "blueprint"
    restore_files = {}
    for fname in ("welcome_deliveries.json", "sessions.json"):
        p = bp_dir / fname
        restore_files[p] = p.read_bytes() if p.is_file() else None
    req_path = data_dir / f"preflight_{account}.jsonl"
    out_path = data_dir / f"preflight_{account}_out.jsonl"
    ps_log_path = Path(ps_log_path) if ps_log_path else None
    rec_log_path = Path(recorder_log_path) if recorder_log_path else None
    ps_offset = ps_log_path.stat().st_size if ps_log_path and ps_log_path.is_file() else 0
    rec_offset = rec_log_path.stat().st_size if rec_log_path and rec_log_path.is_file() else 0
    reqs = [
        (10001, field_bytes(1, account)),
        (10007, field_varint(1, role_id_for(account))),
        (10101, b""),
        (10300, b""),
        (10910, b""),
        (10031, encode_pak_key_query(manifest_ver)),
    ]
    try:
        with open(req_path, "w", encoding="utf-8") as f:
            for cmd, body in reqs:
                f.write(json.dumps({
                    "kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()
                }) + "\n")
        cmd = [
            str(tools_exe), "replay", "--capture", str(req_path),
            "--out", str(out_path), "--account", account,
            "--host", "127.0.0.1", "--port", str(port), "--wait-ms", str(wait_ms),
        ]
        try:
            proc = subprocess.run(
                cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=timeout
            )
        except subprocess.TimeoutExpired:
            failures.append(f"pak key probe replay timed out after {timeout}s")
            proc = None
        if proc is not None:
            if proc.returncode != 0:
                tail = (proc.stderr or proc.stdout or "").strip()[-600:]
                failures.append(f"pak key probe replay failed rc={proc.returncode}: {tail}")
            elif not out_path.is_file():
                failures.append("pak key probe produced no replay output")
            else:
                rows = []
                for line in out_path.read_text(encoding="utf-8", errors="replace").splitlines():
                    line = line.strip()
                    if line:
                        try:
                            rows.append(json.loads(line))
                        except Exception:
                            pass
                targets = [r for r in rows if r.get("req") == 10031]
                if not targets:
                    failures.append("pak key probe did not send CS_PAK_KEY_QUERY (10031)")
                else:
                    replies = []
                    for row in targets:
                        for item in row.get("replies", []) or []:
                            try:
                                replies.append((
                                    int(item.get("cmd", 0)),
                                    bytes.fromhex(item.get("body", "") or ""),
                                ))
                            except Exception:
                                continue
                    summary = summarize_pak_key_replies(replies, expected_count)
                    failures.extend(summary["failures"])
                    res.update({
                        "frame_count": summary["frame_count"],
                        "entry_count": summary["entry_count"],
                        "complete_frame": summary["complete_frame"],
                        "frames": summary["frames"],
                    })
        time.sleep(0.15)
        if ps_log_path and ps_log_path.is_file():
            with open(ps_log_path, "rb") as f:
                f.seek(ps_offset)
                appended = f.read().decode("utf-8", errors="replace")
            if "app cmd=10031" not in appended:
                failures.append("server log shows no CS_PAK_KEY_QUERY (10031) frame during probe")
            sent = [int(x) for x in re.findall(r"sent\s+(\d+)\s+pak keys in packets", appended)]
            if not sent:
                failures.append("server log shows no 'sent N pak keys in packets' after probe")
            elif sent[-1] != expected_count or sent[-1] == 0:
                failures.append(
                    f"server logged sent {sent[-1]} pak keys, expected {expected_count}"
                )
            else:
                res["server_log_sent_count"] = sent[-1]
        if require_recorder_evidence and rec_log_path:
            if not rec_log_path.is_file():
                failures.append(f"recorder log missing for routing evidence: {rec_log_path}")
            else:
                with open(rec_log_path, "rb") as f:
                    f.seek(rec_offset)
                    appended = f.read().decode("utf-8", errors="replace")
                if "c2s cmd=10031" not in appended:
                    failures.append("recorder log shows no client 10031 frame during probe (misroute?)")
                if "s2c cmd=10032" not in appended:
                    failures.append("recorder log shows no server 10032 frame during probe (misroute?)")
    finally:
        cleanup = cleanup_account_files(data_dir, account, baseline=baseline)
        restore_errors = []
        for p, original in restore_files.items():
            try:
                if original is None:
                    if p.exists():
                        p.unlink()
                else:
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_bytes(original)
            except OSError as e:
                restore_errors.append(f"{p.name}: {e}")
        res["cleanup_ok"] = cleanup["ok"] and not restore_errors
        res["cleanup_removed"] = cleanup["removed"]
        if not cleanup["ok"]:
            failures.append(
                "probe account cleanup left files: " + ", ".join(cleanup["remaining"][:5])
            )
        if restore_errors:
            failures.append(
                "probe state restore failed: " + "; ".join(restore_errors[:3])
            )
    res["ok"] = not failures
    return res


# ---------------------------------------------------------------------------
# Preflight orchestration
# ---------------------------------------------------------------------------

def check_runtime_dependencies(data_dir, manifest_path, pak_keys_path,
                               expected_encrypted_paks=None) -> dict:
    failures = []
    data_dir = Path(data_dir)
    missing = [n for n in CORE_REQUIRED_FILES if not (data_dir / n).is_file()]
    if missing:
        failures.append(f"missing required runtime files: {missing}")
    mres = analyze_manifest(manifest_path)
    failures.extend(f"manifest: {f}" for f in mres["failures"])
    pres = analyze_pak_keys(
        manifest_path, pak_keys_path, mres,
        expected_count=expected_encrypted_paks,
    )
    failures.extend(f"pak_keys: {f}" for f in pres["failures"])
    return {
        "ok": not failures, "failures": failures,
        "manifest": mres, "pak_keys": pres,
        "expected_encrypted_paks": pres["server_predicted_count"],
    }


def run_preflight(args) -> int:
    stage_dir = Path(args.stage_dir) if args.stage_dir else None
    if args.data_dir:
        data_dir = Path(args.data_dir)
    elif stage_dir:
        data_dir = stage_dir / "data"
    else:
        data_dir = ROOT / "data"
    manifest_path = Path(args.manifest) if args.manifest else data_dir / "manifest.json"
    pak_keys_path = Path(args.pak_keys) if args.pak_keys else data_dir / "pak_keys.json"
    server_exe = Path(args.server_exe) if args.server_exe else (
        stage_dir / "bin" / "tinsley-server.exe" if stage_dir else ROOT / "target/release/tinsley-server.exe"
    )
    blueprint_exe = Path(args.blueprint_exe) if args.blueprint_exe else (
        stage_dir / "bin" / "tinsley-blueprint.exe" if stage_dir else ROOT / "target/release/tinsley-blueprint.exe"
    )
    tools_exe = Path(args.tools_exe) if args.tools_exe else (
        stage_dir / "bin" / "tinsley-tools.exe" if stage_dir else ROOT / "target/release/tinsley-tools.exe"
    )
    ps_log = Path(args.ps_log) if args.ps_log else (
        stage_dir / "logs" / "ps.log" if stage_dir else ROOT / "recon/server_ps.log"
    )
    recorder_log = Path(args.recorder_log) if args.recorder_log else (
        stage_dir / "logs" / "recorder.log" if stage_dir else ROOT / "data/recorder.log"
    )
    blueprint_log = Path(args.blueprint_log) if args.blueprint_log else (
        stage_dir / "logs" / "blueprint.log" if stage_dir else None
    )

    checks = []
    info = {}

    def record(name, failures, details=None):
        checks.append({"name": name, "ok": not failures, "failures": list(failures)})
        if details:
            info[name] = details

    prov_expected = None
    prov_file = Path(args.provenance) if args.provenance else (
        stage_dir / "provenance.json" if stage_dir else None
    )
    if prov_file and prov_file.is_file():
        try:
            pdoc = read_json(prov_file)
            val = (pdoc.get("manifest") or {}).get("encrypted_paks_expected")
            if isinstance(val, int) and not isinstance(val, bool):
                prov_expected = val
        except Exception:
            pass
    expected_ref = args.expect_encrypted_paks
    if expected_ref is None:
        expected_ref = prov_expected

    dep = check_runtime_dependencies(
        data_dir, manifest_path, pak_keys_path, expected_encrypted_paks=expected_ref,
    )
    mres = dep["manifest"]
    pres = dep["pak_keys"]
    expected_count = dep["expected_encrypted_paks"]
    if (
        prov_expected is not None and args.expect_encrypted_paks is not None
        and prov_expected != args.expect_encrypted_paks
    ):
        pres["failures"].append(
            f"expected encrypted paks {args.expect_encrypted_paks} != stage provenance {prov_expected}"
        )
    info["encrypted_paks_expected"] = expected_count
    info["manifest_ver"] = mres.get("ver")
    record("required_runtime_files", [
        x for x in dep["failures"]
        if x.startswith("missing required runtime files") or x.startswith("pak_keys: missing pak_keys")
    ])
    record("manifest_integrity", [f"manifest: {f}" for f in mres["failures"]])
    record("pak_keys_present_format_count", pres["failures"])

    vres = check_version_compat(
        data_dir, mres, saved_dir=args.saved_dir,
        expect_client_version=args.expect_client_version,
    )
    info["versions"] = {
        "manifest_ver": vres.get("manifest_ver"),
        "content_generation": vres.get("content_generation"),
        "client_version": vres.get("client_version"),
        "client_version_source": vres.get("client_version_source"),
        "manifest_live_version": vres.get("manifest_live_version"),
    }
    record("client_manifest_version_compat", vres["failures"])

    hard = check_stage_file_hardening(
        stage_dir, data_dir,
        provenance_path=args.provenance,
        source_data=args.source_data,
        require_provenance=not args.no_require_provenance,
    )
    info["stage_files"] = hard["info"]
    record("isolated_readonly_no_hardlink", hard["failures"])

    if args.saved_dir:
        pkg = check_saved_packages(args.saved_dir, mres)
        record("saved_package_manifest_zipinfo", pkg["failures"])
        info["saved_packages"] = {
            "local": pkg["local_count"], "manifest": pkg["manifest_count"],
        }

    prev_failures = list(hard["failures"]) + list(mres["failures"]) + list(pres["failures"])

    blueprint_ok = not args.skip_blueprint
    live = not args.no_live

    if live:
        # Server/recorder/blueprint logs are required in live mode.
        ps_failures = []
        if not ps_log.is_file():
            ps_failures.append(f"missing PS server log: {ps_log}")
            ps_txt = ""
        else:
            ps_txt = ps_log.read_text(encoding="utf-8", errors="replace")
        ps_analysis = analyze_ps_log(
            ps_txt, expected_count if expected_count > 0 else None,
            args.ps_gate_port, args.recorder_port,
        )
        ps_failures.extend(ps_analysis["failures"])
        record("ps_server_log_pak_keys_and_ports", ps_failures)

        rec_failures = []
        if not recorder_log.is_file():
            rec_failures.append(f"missing recorder log: {recorder_log}")
        else:
            rec_txt = recorder_log.read_text(encoding="utf-8", errors="replace")
            rec_analysis = analyze_recorder_log(rec_txt, args.recorder_port)
            rec_failures.extend(rec_analysis["failures"])
        record("recorder_log_routing", rec_failures)

        if blueprint_ok:
            bp_failures = []
            if blueprint_log is None or not blueprint_log.is_file():
                bp_failures.append(f"missing Blueprint log: {blueprint_log}")
            else:
                bp_txt = blueprint_log.read_text(encoding="utf-8", errors="replace")
                bp_analysis = analyze_blueprint_log(bp_txt, data_dir)
                bp_failures.extend(bp_analysis["failures"])
                info["blueprint_paths"] = {
                    "data_dir": bp_analysis.get("data_dir"),
                    "bp_dir": bp_analysis.get("bp_dir"),
                }
            record("blueprint_persistence_path", bp_failures)

        ports = {
            "ps_gate": args.ps_gate_port,
            "ps_http": args.ps_http_port,
            "recorder": args.recorder_port,
            "recorder_http": args.recorder_http_port,
        }
        roles = {
            "ps_gate": "tinsley-server", "ps_http": "tinsley-server",
            "recorder": "tinsley-server", "recorder_http": "tinsley-server",
            "blueprint": "tinsley-blueprint",
        }
        live_svc = check_live_services(
            ports, roles, require_blueprint=blueprint_ok,
            blueprint_port=args.blueprint_port,
        )
        record("service_health_listeners", live_svc["failures"],
               {"pids": live_svc.get("pids")})

        http_res = run_http_bootstrap_checks(
            args.ps_http_port, args.recorder_port, args.ps_gate_port,
            mres, public_host=args.public_host, timeout=args.http_timeout,
        )
        record("bootstrap_endpoints", http_res["failures"],
               http_res.get("details"))

        if blueprint_ok:
            bp_http = check_blueprint_http(
                args.blueprint_port, require_isolated=True,
                timeout=args.http_timeout,
            )
            record("blueprint_service_health", bp_http["failures"],
                   {"environment": bp_http.get("environment")})

        ps_pid = (live_svc.get("pids") or {}).get("ps_gate")
        server_pids = {
            pid for role_name, pid in (live_svc.get("pids") or {}).items()
            if role_name in ("ps_gate", "ps_http", "recorder", "recorder_http")
            and isinstance(pid, int)
        }
        sessions = check_sessions_registry(
            data_dir, ps_pid=ps_pid, allowed_pids=server_pids,
        )
        record("game_server_blueprint_sessions_path", sessions["failures"],
               {"gateway_pid": sessions.get("gateway_pid")})

        prov_doc = hard.get("provenance")
        live_pids = {}
        for role_name, pid in (live_svc.get("pids") or {}).items():
            if role_name in ("ps_gate", "ps_http"):
                live_pids.setdefault("ps", [])
                if pid not in live_pids["ps"]:
                    live_pids["ps"].append(pid)
            elif role_name in ("recorder", "recorder_http"):
                live_pids.setdefault("recorder", [])
                if pid not in live_pids["recorder"]:
                    live_pids["recorder"].append(pid)
            elif role_name == "blueprint":
                live_pids["blueprint"] = [pid]
        ident = check_binary_identity(
            stage_dir, server_exe, blueprint_exe, tools_exe,
            expect_commit=args.expect_commit,
            expect_server_sha=args.expect_server_sha,
            expect_blueprint_sha=args.expect_blueprint_sha,
            provenance=prov_doc, live_pids=live_pids,
        )
        record("binary_sha_commit_identity", ident["failures"],
               {"hashes": ident.get("hashes"),
                "embedded_commit": ident.get("embedded_commit")})

        if args.skip_pak_key_probe:
            checks.append({"name": "pak_key_10031_10032_probe",
                           "ok": True, "failures": [],
                           "skipped": True})
        else:
            probe_port = args.probe_port or args.recorder_port
            rec_evidence = probe_port == args.recorder_port
            probe = run_pak_key_probe(
                probe_port, data_dir, tools_exe, expected_count,
                mres.get("ver") or "1.0.1.16",
                ps_log_path=ps_log if ps_log.is_file() else None,
                recorder_log_path=recorder_log if recorder_log.is_file() else None,
                wait_ms=args.probe_wait_ms,
                require_recorder_evidence=rec_evidence,
                timeout=args.probe_timeout,
            )
            info["pak_key_probe"] = {
                "account": probe.get("account"),
                "frames": probe.get("frame_count"),
                "entries": probe.get("entry_count"),
                "complete_frame": probe.get("complete_frame"),
                "cleanup_ok": probe.get("cleanup_ok"),
            }
            record("pak_key_10031_10032_probe", probe["failures"])
    else:
        # Static mode still validates explicitly supplied logs.
        if args.ps_log:
            if not ps_log.is_file():
                record("ps_server_log_pak_keys_and_ports", [f"missing PS server log: {ps_log}"])
            else:
                ps_txt = ps_log.read_text(encoding="utf-8", errors="replace")
                ps_analysis = analyze_ps_log(
                    ps_txt, expected_count if expected_count > 0 else None,
                    args.ps_gate_port, args.recorder_port,
                )
                record("ps_server_log_pak_keys_and_ports", ps_analysis["failures"])
        if args.recorder_log:
            if not recorder_log.is_file():
                record("recorder_log_routing", [f"missing recorder log: {recorder_log}"])
            else:
                rec_txt = recorder_log.read_text(encoding="utf-8", errors="replace")
                rec_analysis = analyze_recorder_log(rec_txt, args.recorder_port)
                record("recorder_log_routing", rec_analysis["failures"])
        if args.blueprint_log and blueprint_ok:
            if not blueprint_log or not blueprint_log.is_file():
                record("blueprint_persistence_path", [f"missing Blueprint log: {blueprint_log}"])
            else:
                bp_txt = blueprint_log.read_text(encoding="utf-8", errors="replace")
                record("blueprint_persistence_path",
                       analyze_blueprint_log(bp_txt, data_dir)["failures"])
        ident = check_binary_identity(
            stage_dir, server_exe, blueprint_exe, tools_exe,
            expect_commit=args.expect_commit,
            expect_server_sha=args.expect_server_sha,
            expect_blueprint_sha=args.expect_blueprint_sha,
            provenance=hard.get("provenance"), live_pids=None,
        )
        record("binary_sha_commit_identity", ident["failures"],
               {"hashes": ident.get("hashes"),
                "embedded_commit": ident.get("embedded_commit")})

    failures_all = []
    for c in checks:
        if c["ok"]:
            suffix = " (skipped)" if c.get("skipped") else ""
            print(f"PASS {c['name']}{suffix}")
        else:
            print(f"FAIL {c['name']}:")
            for reason in c["failures"]:
                print(f" - {reason}")
            failures_all.extend(c["failures"])
    print(f"checks={len(checks)} failed_checks={sum(1 for c in checks if not c['ok'])} "
          f"manifest_ver={mres.get('ver')} files={mres.get('fileinfo_count')} "
          f"zipinfo={mres.get('zipinfo_count')} encrypted_paks={expected_count}")
    if args.json_out:
        Path(args.json_out).write_text(json.dumps({
            "ok": not failures_all, "checks": checks, "info": info,
            "failures": failures_all,
        }, indent=1), encoding="utf-8")
    if failures_all:
        print(f"PREFLIGHT FAIL: {len(failures_all)} reason(s)")
        print(" - " + "\n - ".join(failures_all[:40]))
        return 1
    print("PREFLIGHT PASS: isolated acceptance environment validated")
    return 0


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------

def build_prepare_parser():
    ap = argparse.ArgumentParser(
        prog="prepare_isolated_env.py",
        description="Prepare an isolated acceptance stage with verified read-only copies (no hardlinks).",
    )
    ap.add_argument("--source-data", default=str(ROOT / "data"))
    ap.add_argument("--stage-dir", required=True)
    ap.add_argument("--source-bin-dir", default=str(ROOT / "target" / "release"))
    ap.add_argument("--copy-blueprint-assets", action="store_true",
                    help="also copy data/blueprint/assets (large, UI artwork)")
    ap.add_argument("--saved-dir", default=None,
                    help="client Saved directory for Version/Version.txt compatibility validation")
    ap.add_argument("--expect-commit", default="")
    return ap


def prepare_main(argv=None) -> int:
    args = build_prepare_parser().parse_args(argv)
    try:
        prov = prepare_stage(
            args.source_data, args.stage_dir, args.source_bin_dir,
            copy_blueprint_assets=args.copy_blueprint_assets,
            expect_commit=args.expect_commit,
            saved_dir=args.saved_dir,
        )
    except PrepareError as e:
        print("PREPARE FAIL:")
        print(" -", e)
        return 1
    print("PREPARE PASS")
    print(f"  stage={prov['stage_dir']}")
    print(f"  data={prov['data_dir']}")
    print(f"  bp_dir={prov['bp_dir']}")
    print(f"  copy_method={prov['copy_method']} hardlinks_allowed={prov['hardlinks_allowed']}")
    print(f"  files={len(prov['files'])} binaries={len(prov['binaries'])}")
    print(f"  manifest_ver={prov['manifest']['ver']} fileinfo={prov['manifest']['fileinfo_count']} "
          f"zipinfo={prov['manifest']['zipinfo_count']} "
          f"encrypted_paks={prov['manifest']['encrypted_paks_expected']}")
    print(f"  pak_keys={prov['pak_keys']['count']} content_generation={prov['version_compat']['content_generation']} "
          f"client_version={prov['version_compat']['client_version']} "
          f"manifest_live_version={prov['version_compat'].get('manifest_live_version')}")
    print(f"  provenance={Path(prov['stage_dir']) / 'provenance.json'}")
    return 0


def build_preflight_parser():
    ap = argparse.ArgumentParser(
        prog="preflight_isolated_env.py",
        description="Validate an isolated acceptance stage (static + live bootstrap/probe).",
    )
    ap.add_argument("--stage-dir", default=None)
    ap.add_argument("--data-dir", default=None)
    ap.add_argument("--manifest", default=None)
    ap.add_argument("--pak-keys", default=None)
    ap.add_argument("--provenance", default=None)
    ap.add_argument("--source-data", default=None)
    ap.add_argument("--no-require-provenance", action="store_true")
    ap.add_argument("--saved-dir", default=None)
    ap.add_argument("--expect-client-version", default=None)
    ap.add_argument("--expect-encrypted-paks", type=int, default=None)
    ap.add_argument("--server-exe", default=None)
    ap.add_argument("--blueprint-exe", default=None)
    ap.add_argument("--tools-exe", default=None)
    ap.add_argument("--ps-log", default=None)
    ap.add_argument("--recorder-log", default=None)
    ap.add_argument("--blueprint-log", default=None)
    ap.add_argument("--ps-http-port", type=int, default=8080)
    ap.add_argument("--ps-gate-port", type=int, default=41000)
    ap.add_argument("--recorder-port", type=int, default=40000)
    ap.add_argument("--recorder-http-port", type=int, default=18080)
    ap.add_argument("--blueprint-port", type=int, default=18798)
    ap.add_argument("--public-host", default="127.0.0.1")
    ap.add_argument("--expect-commit", default="")
    ap.add_argument("--expect-server-sha", default="")
    ap.add_argument("--expect-blueprint-sha", default="")
    ap.add_argument("--probe-port", type=int, default=0)
    ap.add_argument("--probe-wait-ms", type=int, default=400)
    ap.add_argument("--probe-timeout", type=float, default=90.0)
    ap.add_argument("--http-timeout", type=float, default=5.0)
    ap.add_argument("--skip-pak-key-probe", action="store_true")
    ap.add_argument("--skip-blueprint", action="store_true")
    ap.add_argument("--no-live", action="store_true",
                    help="static checks only (no HTTP/listener/probe)")
    ap.add_argument("--json-out", default=None)
    return ap


def preflight_main(argv=None) -> int:
    args = build_preflight_parser().parse_args(argv)
    return run_preflight(args)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("command", choices=["prepare", "preflight"])
    ap.add_argument("rest", nargs=argparse.REMAINDER)
    args = ap.parse_args(argv)
    if args.command == "prepare":
        return prepare_main(args.rest)
    return preflight_main(args.rest)


if __name__ == "__main__":
    sys.exit(main())

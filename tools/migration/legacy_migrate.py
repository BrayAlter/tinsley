#!/usr/bin/env python3
"""Non-destructive legacy save inventory, dry-run and reconciliation foundation.

Phase III G2 migration foundation.  The tool is read-only with respect to the
legacy data directory:

* every examined file is hashed with SHA-256;
* source files are opened read-only and are never renamed, rewritten or deleted;
* all output is written under an explicit --out-dir that may not be the data
  directory or any directory below it;
* no database connection, import, password, credential or enrolment secret is
  created or written.

Classification deliberately separates account-owned save families (the exact
G1 families from ``crates/tinsley-blueprint/src/data.rs`` and
``tools/capture/checkpoint_manager.py``) from static authored datasets,
Blueprint/admin state, backups, pending journals, fixture/synthetic accounts,
artefacts, empty-token unowned records and unknown JSON.  In particular the
protected top-level 2,135 ``data/*.json`` baseline is *not* treated as 2,135
player saves.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import stat
import sys
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DATA_DIR = ROOT / "data"
TOOL_VERSION = "1.0.0"
REPORT_SCHEMA = "legacy-migration-report-v1"
CANDIDATE_SCHEMA = "legacy-migration-candidate-manifest-v1"
QUARANTINE_SCHEMA = "legacy-migration-quarantine-v1"

MAX_ACCOUNT_LEN = 96
MAX_U32 = 2**32 - 1
MAX_U64 = 2**64 - 1

# Exact per-account save families shared with G1 data.rs / checkpoint_manager.py.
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

# Explicit authored-dataset allowlist.  These are static inputs loaded at
# startup and are never migration inputs, even though they live beside saves in
# data/ and are part of the protected 2,135 top-level JSON baseline.
AUTHORED_ALLOWLIST = frozenset(
    {
        "achievements.json",
        "activity_list.json",
        "activity_tasks.json",
        "battle_attributes.json",
        "battle_data.json",
        "business_rewards.json",
        "case_catalog.json",
        "case_publish_tasks.json",
        "client_urls.json",
        "collection.json",
        "drops.json",
        "expose.json",
        "gacha_rules.json",
        "gameplay.json",
        "global_event_sub.json",
        "items.json",
        "manifest.json",
        "manifest.prev.json",
        "manifest_live.json",
        "manifest_live_1.0.1.21.json",
        "manifest_official.json",
        "manifest_record.json",
        "manifest_record_1.0.1.16.json",
        "manifest_record_1.0.1.21.json",
        "map_teams.json",
        "motives.json",
        "newbie.json",
        "npcs.json",
        "pak_keys.json",
        "patrol_monsters.json",
        "progression.json",
        "server_info_official.json",
        "server_info_official_prev_1.0.1.16.json",
        "tasks.json",
        "temporary_characters.json",
        "tmp_teams.json",
        "unlock.json",
        "wind_roads.json",
    }
)
AUTHORED_ALLOWLIST_PATTERNS = (
    re.compile(r"^manifest[^/\\]*\.json$"),
    re.compile(r"^server_info_official[^/\\]*\.json$"),
)
# Known generated QA report artefacts that live at top level but are neither
# saves nor startup authored datasets.
TOP_LEVEL_ARTIFACT_PATTERNS = (
    re.compile(r"^replay_report[0-9]*\.json$"),
)

# Synthetic/fixture prefixes from data.rs is_synthetic plus checkpoint_ from
# checkpoint_manager.py FIXTURE_PREFIXES.
SYNTHETIC_PREFIXES = (
    "itest",
    "qa_",
    "qa-",
    "cp_",
    "checkpoint_",
    "auto_",
    "dbg",
    "diag",
    "eco-",
    "gametest",
    "worldtest",
    "regress",
    "conformance",
    "sysreplay",
    "verify-",
    "official-replay",
    "fixture",
    "synth",
    "mig",
    "test-",
)

_ACCOUNT_RE = re.compile(r"^[A-Za-z0-9_-]+$")
_TESTER_TOKEN_RE = re.compile(r"(?<![a-z0-9])tester[1-4](?![a-z0-9])")
_USERNAME_RE = re.compile(r"^[a-z0-9][a-z0-9._-]{2,31}$")
_TXN_RE = re.compile(r"^txn_(?P<account>.*)_finalize\.json$")

# Known top-level document keys (used only to report unknown keys; values and
# the raw file remain preserved-by-hash and are never silently defaulted).
PROG_KEYS = frozenset(
    {
        "stamina",
        "stamina_fulltime_ms",
        "wallet",
        "team_level",
        "team_exp",
        "pending_team_exp",
        "world_level",
        "world_level_max",
        "accepted_tasks",
        "completed_tasks",
        "client_accept_conds",
        "unlock_notified",
        "side_tasks",
        "chars",
        "motives",
        "next_motive_id",
        "equipment",
        "next_equip_id",
        "buffs",
        "shop_counts",
        "claimed_levels",
        "profile",
        "activity",
        "gacha",
        "store",
        "house",
        "affinity",
        "constellation",
        "world_skill",
        "talents",
        "observe_collection",
        "urban_memory_exp",
        "urban_memory_level",
        "expose_counts",
        "wind_roads",
        "coffee",
        "intel",
        "case",
        "shop_purchases",
        "red_points",
        "dungeon",
        "tracked_tasks",
        "guide_reads",
        "recovered_creation_reward",
        "tutorial_gacha_reconciled",
        "letters_read",
        "letters_replied",
        "letters_rewarded",
        "blind_draws",
        "exchanges_done",
        "migrated",
        "gm_seq",
        "world_time",
        "world_weather",
        "world_time_locked",
        "world_time_anchor_ms",
        "temp_team",
        "task_rewards_claimed",
        "task_finish_claimed",
        "patrol_kills",
    }
)
PROGRESS_KEYS = frozenset(
    {
        "role_id",
        "gender",
        "role_name",
        "second_role_name",
        "named",
        "map_id",
        "task",
        "items",
    }
)
MAIL_KEYS = frozenset({"claimed", "deleted", "delivered", "read"})
ACH_KEYS = frozenset(
    {"claimed", "completed", "progress", "claimed_groups", "finish_time"}
)
COLLECT_KEYS = frozenset({"next_id", "items", "maze_claimed", "unlocked_world"})
GUIDE_KEYS = frozenset({"events", "guides", "rewarded"})
WORLD_KEYS = frozenset(
    {
        "current_savepoint",
        "savepoints",
        "teleports",
        "discovered_subregions",
        "host_map_id",
        "host_pos",
    }
)
EVENTS_KEYS = frozenset({"day", "login_days"})
NEWBIE_KEYS = frozenset({"newbies", "stages"})
ACTTASK_KEYS = frozenset({"tasks"})
TEAM_KEYS = frozenset({"members", "slot"})
STORY_KEYS = frozenset({"schema", "delivered"})
AFFINITY_KEYS = frozenset({"schema", "quotas"})
WALLET_KEYS = frozenset({"money"})

KNOWN_KEYS = {
    "prog": PROG_KEYS,
    "progress": PROGRESS_KEYS,
    "mail": MAIL_KEYS,
    "ach": ACH_KEYS,
    "collect": COLLECT_KEYS,
    "interact": frozenset({"items"}),
    "npc_interact": frozenset({"items"}),
    "guide": GUIDE_KEYS,
    "world": WORLD_KEYS,
    "events": EVENTS_KEYS,
    "newbie": NEWBIE_KEYS,
    "acttask": ACTTASK_KEYS,
    "story_letters": STORY_KEYS,
    "affinity_quest": AFFINITY_KEYS,
    "wallet": WALLET_KEYS,
}

BLOCKING_QUARANTINE_CLASSES = frozenset(
    {
        "invalid_json",
        "wrong_top_level_type",
        "missing_required_field",
        "unsupported_schema",
        "numeric_domain",
        "duplicate_key_in_document",
        "duplicate_value_in_field",
        "malformed_field",
        "unowned_record",
        "unnormalizable_account",
        "account_alias_collision",
        "selector_collision",
        "pending_finalize_journal",
        "unknown_json",
        "rejected_by_operator",
    }
)
NONBLOCKING_QUARANTINE_CLASSES = frozenset({"orphan_side_file", "backup_only"})


class MigrationError(Exception):
    """Operational error (usage/IO), never containing secrets."""


class JsonDocumentError(Exception):
    def __init__(self, qclass: str, reason: str) -> None:
        super().__init__(reason)
        self.qclass = qclass
        self.reason = reason


class DuplicateKeyError(ValueError):
    def __init__(self, key: str) -> None:
        super().__init__(key)
        self.key = key


# ---------------------------------------------------------------------------
# Basic rules shared with G1
# ---------------------------------------------------------------------------


def is_safe_account(account: str) -> bool:
    return (
        isinstance(account, str)
        and 0 < len(account) <= MAX_ACCOUNT_LEN
        and bool(_ACCOUNT_RE.fullmatch(account))
    )


def protected_name(name: str) -> bool:
    """Unified G1 protection predicate (name-based union rule)."""
    if not isinstance(name, str):
        return False
    lower = name.lower()
    if "pre_blueprint" in lower or "tester5" in lower or "protected" in lower:
        return True
    return bool(_TESTER_TOKEN_RE.search(lower))


def is_synthetic(account: str) -> bool:
    """Port of data.rs is_synthetic plus checkpoint_ fixture prefix."""
    a = account.lower()
    if len(a) <= 1:
        return True
    if any(a.startswith(p) for p in SYNTHETIC_PREFIXES):
        return True
    if a.startswith("test") and not a.startswith("tester"):
        return True
    if (
        a.startswith("qa")
        and len(a) > 2
        and (a[2].isdigit() or a[2] in "-_")
    ):
        return True
    return False


def role_id_for(account: str) -> int:
    """Documented FNV-1a 64-bit role id formula from gateway.rs role_id_for."""
    h = 0xCBF29CE484222325
    for b in account.encode("utf-8"):
        h ^= b
        h = (h * 0x100000001B3) & MAX_U64
    return 1_000_000_000 + (h % 3_000_000_000)


def username_normal_form(account: str) -> str:
    return unicodedata.normalize("NFKC", account).strip().casefold()


def username_conforming(account: str) -> bool:
    n = username_normal_form(account)
    return bool(_USERNAME_RE.fullmatch(n)) and ".." not in n and not n.endswith(".")


def is_blocking_class(qclass: str) -> bool:
    return qclass in BLOCKING_QUARANTINE_CLASSES


def safe_reason(text: str, limit: int = 240) -> str:
    text = " ".join(str(text).split())
    return text[:limit]


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# ---------------------------------------------------------------------------
# Strict JSON and filename selectors
# ---------------------------------------------------------------------------


def strict_json_loads(raw: bytes) -> Any:
    """Parse JSON fail-closed: UTF-8 only, no BOM, no duplicate keys, no NaN."""
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        raise JsonDocumentError("invalid_json", "file is not valid UTF-8") from None
    if "\ufeff" in text:
        raise JsonDocumentError("invalid_json", "UTF-8 BOM is not accepted")

    def pairs_hook(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        out: dict[str, Any] = {}
        for k, v in pairs:
            if k in out:
                raise DuplicateKeyError(k)
            out[k] = v
        return out

    def reject_constant(value: str) -> Any:
        raise ValueError(f"non-finite JSON constant {value}")

    try:
        return json.loads(
            text, object_pairs_hook=pairs_hook, parse_constant=reject_constant
        )
    except DuplicateKeyError as e:
        raise JsonDocumentError(
            "duplicate_key_in_document", f"duplicate object key {e.key!r}"
        ) from None
    except json.JSONDecodeError as e:
        raise JsonDocumentError("invalid_json", f"JSON parse error: {e.msg}") from None
    except (ValueError, RecursionError) as e:
        raise JsonDocumentError("invalid_json", f"JSON parse error: {e}") from None


def parse_save_stem(stem: str) -> dict[str, Any] | None:
    """Exact known-family selector for a filename stem (without suffix).

    Returns family/token/subfile or None.  Does not validate the token; empty
    tokens are returned and classified as unowned records by the caller.
    """
    for family in SAVE_FAMILIES:
        if stem == family:
            return {"family": family, "token": "", "subfile": None}
        prefix = family + "_"
        if not stem.startswith(prefix):
            continue
        rest = stem[len(prefix) :]
        if family == "progress":
            for sub in PROGRESS_SUBFILES:
                suffix = "_" + sub
                if rest.endswith(suffix) and len(rest) > len(suffix):
                    return {
                        "family": "progress",
                        "token": rest[: -len(suffix)],
                        "subfile": sub,
                    }
        return {"family": family, "token": rest, "subfile": None}
    return None


def detect_backup(name: str) -> dict[str, str] | None:
    """Return backup descriptor for .json.bak/.pre_*/.tmp/.bak_* names."""
    if name.endswith(".json.bak"):
        base = name[: -len(".json.bak")]
        return {"kind": "json_bak", "stem": base, "canonical": base + ".json"}
    if ".json.pre_" in name:
        base = name.split(".json.pre_", 1)[0]
        return {"kind": "pre_edit", "stem": base, "canonical": base + ".json"}
    if ".pre_" in name:
        base = name.split(".pre_", 1)[0]
        stem = base[:-5] if base.endswith(".json") else base
        return {"kind": "pre_edit", "stem": stem, "canonical": stem + ".json"}
    if name.endswith(".json.tmp"):
        base = name[: -len(".json.tmp")]
        return {"kind": "temp", "stem": base, "canonical": base + ".json"}
    if name.endswith(".tmp"):
        base = name[: -len(".tmp")]
        stem = base[:-5] if base.endswith(".json") else base
        return {"kind": "temp", "stem": stem, "canonical": stem + ".json"}
    if ".json.bak_" in name:
        base = name.split(".json.bak_", 1)[0]
        return {"kind": "other_bak", "stem": base, "canonical": base + ".json"}
    if ".bak_" in name:
        base = name.split(".bak_", 1)[0]
        stem = base[:-5] if base.endswith(".json") else base
        return {"kind": "other_bak", "stem": stem, "canonical": stem + ".json"}
    return None


def is_authored_name(name: str, extra_allowlist: frozenset[str]) -> bool:
    if name in AUTHORED_ALLOWLIST or name in extra_allowlist:
        return True
    return any(p.match(name) for p in AUTHORED_ALLOWLIST_PATTERNS)


def family_key(family: str, subfile: str | None) -> str:
    return f"{family}_{subfile}" if subfile else family


# ---------------------------------------------------------------------------
# Entry classification and family parsers
# ---------------------------------------------------------------------------


def _new_entry(rel: str, path: Path, scope: str) -> dict[str, Any]:
    st = path.lstat()
    is_regular = stat.S_ISREG(st.st_mode)
    return {
        "path": rel,
        "scope": scope,
        "size": st.st_size,
        "sha256": sha256_file(path) if is_regular else None,
        "class": None,
        "subtype": None,
        "family": None,
        "subfile": None,
        "account_token": None,
        "synthetic": False,
        "protected": False,
        "parse": None,
        "quarantine_classes": [],
        "blocking": False,
        "review_required": False,
        "sensitive_path": False,
        "related_canonical": None,
        "flags": [],
        "is_regular_file": is_regular,
        "_parse_needed": False,
    }


def _add_entry_q(entry: dict[str, Any], qclass: str, reason: str) -> None:
    item = {"class": qclass, "reason": safe_reason(reason)}
    if item not in entry["quarantine_classes"]:
        entry["quarantine_classes"].append(item)
    if is_blocking_class(qclass):
        entry["blocking"] = True


def _non_json_subtype(name: str) -> str:
    if name.endswith(".jsonl"):
        return "jsonl_log"
    if name.endswith(".log"):
        return "log_file"
    if name.endswith(".py"):
        return "tooling_script"
    if name.endswith(".pak"):
        return "client_patch_pak"
    if name.endswith(".pid"):
        return "pid_file"
    if name.endswith(".cmd"):
        return "command_script"
    if name == ".content_generation":
        return "marker_file"
    return "other_file"


def classify_top_level(
    entry: dict[str, Any],
    name: str,
    extra_allowlist: frozenset[str],
    reject_names: frozenset[str],
) -> None:
    entry["sensitive_path"] = name == "pak_keys.json"
    if name in reject_names:
        entry["class"] = "unknown_json"
        entry["subtype"] = "operator_rejected"
        entry["review_required"] = True
        _add_entry_q(entry, "rejected_by_operator", "file is in --reject list")
        return

    backup = detect_backup(name)
    if backup is not None:
        entry["class"] = "backup"
        entry["related_canonical"] = backup["canonical"]
        save = parse_save_stem(backup["stem"])
        if save is not None:
            token = save["token"]
            entry["family"] = save["family"]
            entry["subfile"] = save["subfile"]
            entry["account_token"] = token
            entry["synthetic"] = bool(token) and is_synthetic(token)
            subtype_map = {
                "json_bak": "save_backup",
                "pre_edit": "pre_edit_backup",
                "temp": "temp_backup",
                "other_bak": "other_backup",
            }
            entry["subtype"] = subtype_map[backup["kind"]]
            if token == "":
                entry["flags"].append("empty_account_token")
                reason = "backup of a save with an empty account token; never auto-load"
            elif not is_safe_account(token):
                entry["flags"].append("unsafe_account_token")
                reason = "backup of a save with an unsafe account token; never auto-load"
            else:
                reason = f"{entry['subtype']} is excluded from migration inputs; never auto-load"
        else:
            entry["subtype"] = "dataset_backup"
            reason = "backup of a non-save/authored file; excluded from migration inputs"
        _add_entry_q(entry, "backup_only", reason)
        entry["protected"] = protected_name(entry["account_token"] or "")
        return

    if name.endswith(".json"):
        if is_authored_name(name, extra_allowlist):
            entry["class"] = "static_authored_dataset"
            entry["subtype"] = "json_authored"
            return
        if any(p.match(name) for p in TOP_LEVEL_ARTIFACT_PATTERNS):
            entry["class"] = "logs_captures_artifacts"
            entry["subtype"] = "replay_report_artifact"
            return

        m = _TXN_RE.fullmatch(name)
        if m:
            token = m.group("account")
            entry["class"] = "journal_pending"
            entry["subtype"] = "finalize_journal"
            entry["account_token"] = token
            entry["synthetic"] = bool(token) and is_synthetic(token)
            entry["protected"] = protected_name(token)
            if token == "":
                entry["flags"].append("empty_account_token")
            _add_entry_q(
                entry,
                "pending_finalize_journal",
                "pending txn_<account>_finalize.json journal; must be resolved by "
                "owner/server recovery and never imported",
            )
            return

        save = parse_save_stem(name[:-5])
        if save is not None:
            family = save["family"]
            token = save["token"]
            subfile = save["subfile"]
            entry["family"] = family
            entry["subfile"] = subfile
            entry["account_token"] = token
            if token == "":
                entry["class"] = "unowned_record"
                entry["subtype"] = "empty_account_token"
                entry["flags"].append("empty_account_token")
                _add_entry_q(
                    entry,
                    "unowned_record",
                    "empty account token; real legacy data must be quarantined "
                    "and never mapped to a loginable account",
                )
                entry["_parse_needed"] = True
            elif not is_safe_account(token):
                entry["class"] = "unknown_json"
                entry["subtype"] = "unnormalizable_account_token"
                entry["flags"].append("unsafe_account_token")
                entry["review_required"] = True
                _add_entry_q(
                    entry,
                    "unnormalizable_account",
                    "save-like filename has an account token outside 1..96 "
                    "ASCII [A-Za-z0-9_-]",
                )
            else:
                synthetic = is_synthetic(token)
                entry["class"] = "fixture_save" if synthetic else "account_save"
                entry["subtype"] = "fixture_save" if synthetic else "canonical_save"
                entry["synthetic"] = synthetic
                entry["_parse_needed"] = True
            entry["protected"] = protected_name(token)
            return

        entry["class"] = "unknown_json"
        entry["subtype"] = "unclassified_json"
        entry["review_required"] = True
        _add_entry_q(
            entry,
            "unknown_json",
            "top-level JSON is neither an allowlisted authored dataset nor a "
            "known save family; owner review required",
        )
        return

    entry["class"] = "logs_captures_artifacts"
    entry["subtype"] = _non_json_subtype(name)


def classify_subdir(entry: dict[str, Any], rel_parts: tuple[str, ...]) -> None:
    top = rel_parts[0]
    name = rel_parts[-1]
    entry["sensitive_path"] = True
    if top == "blueprint":
        entry["class"] = "blueprint_admin_state"
        if detect_backup(name) is not None:
            entry["subtype"] = "blueprint_backup"
        elif name.endswith(".json"):
            entry["subtype"] = "blueprint_json"
        elif name.endswith(".jsonl"):
            entry["subtype"] = "blueprint_jsonl"
        else:
            entry["subtype"] = "blueprint_asset"
        return
    entry["class"] = "logs_captures_artifacts"
    if top == "checkpoints":
        entry["subtype"] = "checkpoint_artifact"
    elif top == "logs":
        entry["subtype"] = "log_capture_artifact"
    elif top in ("quarantine", "quarantine_ps"):
        entry["subtype"] = "historical_quarantine_artifact"
    elif top == "recorder_gui":
        entry["subtype"] = "recorder_gui_artifact"
    elif top in ("disabled_patch_pak", "logonly_patch_pak"):
        entry["subtype"] = "client_patch_pak"
    else:
        entry["subtype"] = "unknown_subdir_artifact"
        entry["review_required"] = True


def _is_uint(value: Any, maxv: int = MAX_U64) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and 0 <= value <= maxv


class ParseAccumulator:
    def __init__(self) -> None:
        self.tags: list[str] = []
        self.quarantines: list[dict[str, str]] = []
        self.unknown_keys: list[str] = []
        self.markers: dict[str, Any] = {}

    def tag(self, name: str) -> None:
        if name not in self.tags:
            self.tags.append(name)

    def q(self, qclass: str, reason: str) -> None:
        self.quarantines.append({"class": qclass, "reason": safe_reason(reason)})

    def missing(self, field: str) -> None:
        self.q("missing_required_field", f"required field {field!r} is missing")

    def check_uint(
        self,
        obj: dict[str, Any],
        field: str,
        *,
        required: bool = False,
        maxv: int = MAX_U64,
    ) -> int | None:
        if field not in obj:
            if required:
                self.missing(field)
            return None
        value = obj[field]
        if not _is_uint(value, maxv):
            self.q(
                "numeric_domain",
                f"field {field!r} must be an unsigned integer <= {maxv}",
            )
            return None
        return value

    def check_uint_list(
        self,
        obj: dict[str, Any],
        field: str,
        *,
        required: bool = False,
        maxv: int = MAX_U64,
    ) -> list[int] | None:
        if field not in obj:
            if required:
                self.missing(field)
            return None
        value = obj[field]
        if not isinstance(value, list):
            self.q("malformed_field", f"field {field!r} must be a JSON array")
            return None
        out: list[int] = []
        for idx, item in enumerate(value):
            if not _is_uint(item, maxv):
                self.q(
                    "numeric_domain",
                    f"field {field!r}[{idx}] must be an unsigned integer <= {maxv}",
                )
                return None
            out.append(item)
        return out

    def check_dict(self, obj: dict[str, Any], field: str, *, required: bool = False) -> Any:
        if field not in obj:
            if required:
                self.missing(field)
            return None
        value = obj[field]
        if not isinstance(value, dict):
            self.q("malformed_field", f"field {field!r} must be a JSON object")
            return None
        return value

    def check_unknown(self, obj: dict[str, Any], known: frozenset[str]) -> None:
        unknown = sorted(set(obj.keys()) - known)
        if unknown:
            self.unknown_keys = unknown
            self.tag("unknown_document_keys")


def _parse_prog(obj: dict[str, Any], acc: ParseAccumulator) -> None:
    migrated = acc.check_uint(obj, "migrated", maxv=MAX_U32)
    acc.markers["migrated"] = migrated
    if "migrated" not in obj:
        acc.tag("missing_migrated_marker")
    elif migrated is not None and migrated < 2:
        acc.tag("migrated_lt_2")
    for key in ("recovered_creation_reward", "tutorial_gacha_reconciled"):
        if key not in obj:
            acc.markers[key] = None
        elif isinstance(obj[key], bool):
            acc.markers[key] = obj[key]
        else:
            acc.q("malformed_field", f"field {key!r} must be a boolean")
    for key in (
        "wallet",
        "side_tasks",
        "chars",
        "motives",
        "equipment",
        "shop_counts",
        "gacha",
        "temp_team",
    ):
        if key in obj and not isinstance(obj[key], dict):
            acc.q("malformed_field", f"field {key!r} must be a JSON object")
    for key in ("team_level", "world_level", "next_motive_id", "next_equip_id"):
        acc.check_uint(obj, key)
    if isinstance(obj.get("wallet"), dict):
        for k, v in obj["wallet"].items():
            if not isinstance(k, str) or not _is_uint(v):
                acc.q("numeric_domain", "wallet values must be unsigned integers")
                break
    acc.check_unknown(obj, PROG_KEYS)


def _parse_progress(obj: dict[str, Any], acc: ParseAccumulator, account: str) -> None:
    for field in ("role_id", "gender", "map_id"):
        acc.check_uint(obj, field, required=True)
    for field in ("role_name", "second_role_name"):
        if field not in obj:
            acc.missing(field)
        elif not isinstance(obj[field], str):
            acc.q("malformed_field", f"field {field!r} must be a string")
    if "named" not in obj:
        acc.missing("named")
    elif not isinstance(obj["named"], bool):
        acc.q("malformed_field", "field 'named' must be a boolean")
    if "task" not in obj:
        acc.markers["task_present"] = False
        acc.tag("progress_missing_task")
    elif obj["task"] is not None and not isinstance(obj["task"], dict):
        acc.q("malformed_field", "field 'task' must be an object or null")
    if "items" not in obj:
        acc.markers["items_present"] = False
        acc.tag("progress_missing_items")
    else:
        acc.markers["items_present"] = True
        items = obj["items"]
        if not isinstance(items, list):
            acc.q("malformed_field", "field 'items' must be a JSON array")
        else:
            for idx, item in enumerate(items):
                if (
                    not isinstance(item, list)
                    or len(item) != 2
                    or not all(_is_uint(x, MAX_U32) for x in item)
                ):
                    acc.q(
                        "numeric_domain",
                        f"field 'items'[{idx}] must be [item_id, count] unsigned u32 pair",
                    )
                    break
    stored = obj.get("role_id")
    if _is_uint(stored):
        acc.markers["stored_role_id"] = stored
        if account and is_safe_account(account):
            acc.markers["role_id_for"] = role_id_for(account)
            acc.markers["role_id_matches_formula"] = stored == role_id_for(account)
            if stored != role_id_for(account):
                acc.tag("progress_stored_role_id_differs_from_formula")
    acc.check_unknown(obj, PROGRESS_KEYS)


def _parse_mail(obj: dict[str, Any], acc: ParseAccumulator, *, alt: bool = False) -> None:
    for field in ("claimed", "deleted", "delivered"):
        acc.check_uint_list(obj, field, required=True)
    if "read" not in obj:
        acc.markers["read_present"] = False
        acc.tag("progress_mails_missing_read" if alt else "mail_missing_read")
    else:
        acc.markers["read_present"] = True
        acc.check_uint_list(obj, "read")
    acc.check_unknown(obj, MAIL_KEYS)


def _parse_ach(obj: dict[str, Any], acc: ParseAccumulator) -> None:
    acc.check_uint_list(obj, "claimed", required=True)
    acc.check_uint_list(obj, "completed", required=True)
    acc.check_dict(obj, "progress", required=True)
    if "claimed_groups" not in obj:
        acc.markers["claimed_groups_present"] = False
        acc.tag("ach_missing_claimed_groups")
    else:
        acc.markers["claimed_groups_present"] = True
        if not isinstance(obj["claimed_groups"], (list, dict)):
            acc.q("malformed_field", "field 'claimed_groups' must be a list or object")
    if "finish_time" not in obj:
        acc.markers["finish_time_present"] = False
        acc.tag("ach_missing_finish_time")
    else:
        acc.markers["finish_time_present"] = True
        ft = obj["finish_time"]
        if not isinstance(ft, dict):
            acc.q("malformed_field", "field 'finish_time' must be an object")
        else:
            for k, v in ft.items():
                if not isinstance(k, str) or not _is_uint(v):
                    acc.q("numeric_domain", "finish_time values must be unsigned integers")
                    break
    acc.check_unknown(obj, ACH_KEYS)


def _parse_progress_team(obj: dict[str, Any], acc: ParseAccumulator) -> None:
    members = obj.get("members")
    if "members" not in obj:
        acc.missing("members")
    elif not isinstance(members, list):
        acc.q("malformed_field", "field 'members' must be a JSON array")
    else:
        inst_lengths: list[int] = []
        for idx, member in enumerate(members):
            # A 3rd element is the optional temp-team payload seen in legacy
            # files; preserve it in the raw document hash and flag extended form.
            if (
                not isinstance(member, list)
                or len(member) < 2
                or not all(isinstance(x, int) and not isinstance(x, bool) for x in member[:2])
                or any(x < 0 or x > MAX_U64 for x in member[:2])
            ):
                acc.q(
                    "numeric_domain",
                    f"field 'members'[{idx}] must be [instance_id, char_id, ...] unsigned integers",
                )
                continue
            if len(member) > 2:
                acc.tag("team_member_extended_form")
            inst_lengths.append(len(str(member[0])))
        lengths = sorted(set(inst_lengths))
        acc.markers["instance_id_lengths"] = lengths
        if not lengths:
            convention = "empty"
        elif lengths == [17]:
            convention = "legacy_17_digit"
            acc.tag("team_instance_ids_17_digit")
        elif lengths == [19]:
            convention = "canonical_19_digit"
            acc.tag("team_instance_ids_canonical")
        elif 17 in lengths and 19 in lengths:
            convention = "mixed_17_and_19_digit"
            acc.tag("team_instance_ids_17_digit")
            acc.tag("team_instance_ids_canonical")
            acc.tag("team_instance_ids_mixed")
        else:
            convention = "other_lengths"
            acc.tag("team_instance_ids_other")
        acc.markers["instance_id_convention"] = convention
    acc.check_uint(obj, "slot", required=True, maxv=MAX_U32)
    acc.check_unknown(obj, TEAM_KEYS)


def _parse_uint_list_document(value: Any, acc: ParseAccumulator, label: str) -> None:
    if not isinstance(value, list):
        acc.q("wrong_top_level_type", f"{label} must be a JSON array")
        return
    for idx, item in enumerate(value):
        if not _is_uint(item, MAX_U64):
            acc.q(
                "numeric_domain",
                f"{label}[{idx}] must be an unsigned integer <= {MAX_U64}",
            )
            return


def parse_save(
    raw: bytes, family: str, subfile: str | None, account: str
) -> dict[str, Any]:
    acc = ParseAccumulator()
    value: Any = None
    try:
        value = strict_json_loads(raw)
    except JsonDocumentError as e:
        return {
            "status": "quarantine",
            "top_level_type": None,
            "tags": [],
            "quarantines": [{"class": e.qclass, "reason": e.reason}],
            "unknown_keys": [],
            "markers": {},
        }

    top_type = (
        "object"
        if isinstance(value, dict)
        else "array"
        if isinstance(value, list)
        else "number"
        if isinstance(value, (int, float)) and not isinstance(value, bool)
        else "boolean"
        if isinstance(value, bool)
        else "null"
        if value is None
        else "string"
    )
    acc.markers["top_level_type"] = top_type

    if family == "progress" and subfile == "chars":
        _parse_uint_list_document(value, acc, "progress roster")
        if isinstance(value, list) and len({str(x) for x in value}) != len(value):
            acc.tag("roster_duplicate_char_ids")
    elif family == "progress" and subfile == "mails":
        if isinstance(value, list):
            acc.tag("progress_mails_list_form")
            _parse_uint_list_document(value, acc, "progress mails fallback")
        elif isinstance(value, dict):
            acc.tag("progress_mails_object_form")
            _parse_mail(value, acc, alt=True)
        else:
            acc.q(
                "wrong_top_level_type",
                "progress mails fallback must be a JSON array or mail object",
            )
    elif family == "progress" and subfile == "team":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "progress team must be a JSON object")
        else:
            _parse_progress_team(value, acc)
    elif family == "unlock_read":
        _parse_uint_list_document(value, acc, "unlock_read")
    elif family == "chars":
        if isinstance(value, list):
            acc.tag("chars_list_form")
            _parse_uint_list_document(value, acc, "chars")
        elif isinstance(value, dict):
            acc.tag("chars_map_form")
            for k, v in value.items():
                if not isinstance(k, str):
                    acc.q("malformed_field", "chars map keys must be strings")
                    break
                if not isinstance(v, list):
                    acc.q("malformed_field", f"chars map value for {k!r} must be an array")
                    break
        else:
            acc.q("wrong_top_level_type", "chars must be a JSON object or array")
    elif family == "progress":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "progress must be a JSON object")
        else:
            _parse_progress(value, acc, account)
            acc.check_unknown(value, PROGRESS_KEYS)
    elif family == "prog":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "prog must be a JSON object")
        else:
            _parse_prog(value, acc)
    elif family == "mail":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "mail must be a JSON object")
        else:
            _parse_mail(value, acc)
    elif family == "ach":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "ach must be a JSON object")
        else:
            _parse_ach(value, acc)
    elif family == "collect":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "collect must be a JSON object")
        else:
            acc.check_uint(value, "next_id", required=True)
            if "items" not in value:
                acc.missing("items")
            elif not isinstance(value["items"], list):
                acc.q("malformed_field", "field 'items' must be a JSON array")
            for opt in ("maze_claimed", "unlocked_world"):
                if opt not in value:
                    acc.tag(f"collect_missing_{opt}")
            acc.check_unknown(value, COLLECT_KEYS)
    elif family in ("interact", "npc_interact"):
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", f"{family} must be a JSON object")
        else:
            if "items" not in value:
                acc.missing("items")
            elif not isinstance(value["items"], list):
                acc.q("malformed_field", "field 'items' must be a JSON array")
            acc.check_unknown(value, KNOWN_KEYS[family])
    elif family == "guide":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "guide must be a JSON object")
        else:
            acc.check_dict(value, "events", required=True)
            acc.check_dict(value, "guides", required=True)
            if "rewarded" not in value:
                acc.tag("guide_missing_rewarded")
            acc.check_unknown(value, GUIDE_KEYS)
    elif family == "world":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "world must be a JSON object")
        else:
            acc.check_uint(value, "current_savepoint", required=True)
            acc.check_uint_list(value, "savepoints", required=True)
            acc.check_uint_list(value, "teleports", required=True)
            for opt in ("discovered_subregions", "host_map_id", "host_pos"):
                if opt not in value:
                    acc.tag(f"world_missing_{opt}")
            acc.check_unknown(value, WORLD_KEYS)
    elif family == "events":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "events must be a JSON object")
        else:
            acc.check_uint(value, "day", required=True)
            acc.check_uint(value, "login_days", required=True)
            acc.check_unknown(value, EVENTS_KEYS)
    elif family == "newbie":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "newbie must be a JSON object")
        else:
            acc.check_dict(value, "newbies", required=True)
            acc.check_dict(value, "stages", required=True)
            acc.check_unknown(value, NEWBIE_KEYS)
    elif family == "acttask":
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", "acttask must be a JSON object")
        else:
            acc.check_dict(value, "tasks", required=True)
            acc.check_unknown(value, ACTTASK_KEYS)
    elif family in ("story_letters", "affinity_quest"):
        if not isinstance(value, dict):
            acc.q("wrong_top_level_type", f"{family} must be a JSON object")
        else:
            schema = acc.check_uint(value, "schema", required=True, maxv=MAX_U32)
            if schema is not None:
                acc.markers["schema"] = schema
                if schema != 1:
                    acc.q(
                        "unsupported_schema",
                        f"{family} schema {schema} is not supported (expected 1)",
                    )
            if family == "story_letters":
                acc.check_uint_list(value, "delivered", required=True)
                acc.check_unknown(value, STORY_KEYS)
            else:
                acc.check_dict(value, "quotas", required=True)
                acc.check_unknown(value, AFFINITY_KEYS)
    elif family == "wallet":
        if isinstance(value, dict):
            acc.check_uint(value, "money", required=True)
            acc.check_unknown(value, WALLET_KEYS)
        elif _is_uint(value):
            acc.tag("wallet_scalar_form")
            acc.markers["scalar_form"] = True
        else:
            acc.q(
                "wrong_top_level_type",
                "wallet must be a JSON object with money or a scalar u64",
            )
    else:
        # Should be unreachable; fail closed rather than silently accepting.
        acc.q("unsupported_schema", f"no parser defined for family {family!r}")

    if acc.quarantines:
        status = "quarantine"
    elif acc.tags:
        status = "ok_legacy_variant"
    else:
        status = "ok"
    return {
        "status": status,
        "top_level_type": top_type,
        "tags": sorted(acc.tags),
        "quarantines": acc.quarantines,
        "unknown_keys": sorted(acc.unknown_keys),
        "markers": acc.markers,
    }


# ---------------------------------------------------------------------------
# Scanning
# ---------------------------------------------------------------------------


def _iter_regular_files(data_dir: Path) -> list[Path]:
    out: list[Path] = []
    for root, dirs, files in os.walk(data_dir, followlinks=False):
        dirs.sort()
        files.sort()
        root_path = Path(root)
        for fn in files:
            out.append(root_path / fn)
    out.sort(key=lambda p: p.relative_to(data_dir).as_posix())
    return out


def _digest_from_tuples(rows: list[tuple[str, int, str]]) -> str:
    h = hashlib.sha256()
    for rel, size, digest in sorted(rows, key=lambda x: x[0]):
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        h.update(str(size).encode("ascii"))
        h.update(b"\0")
        h.update(digest.encode("ascii"))
        h.update(b"\n")
    return h.hexdigest()


def _digest_from_entries(entries: list[dict[str, Any]], scope: str | None = None) -> str:
    rows = []
    for e in entries:
        if scope is not None and e["scope"] != scope:
            continue
        if e.get("sha256") is None or not e.get("is_regular_file"):
            continue
        rows.append((e["path"], e["size"], e["sha256"]))
    return _digest_from_tuples(rows)


def compute_tree_digest(data_dir: Path) -> dict[str, Any]:
    """Re-walk and re-hash every regular file for mutation detection."""
    rows: list[tuple[str, int, str]] = []
    all_rows: list[tuple[str, int, str]] = []
    blueprint_rows: list[tuple[str, int, str]] = []
    total_bytes = 0
    for p in _iter_regular_files(data_dir):
        rel = p.relative_to(data_dir).as_posix()
        st = p.lstat()
        if not stat.S_ISREG(st.st_mode):
            continue
        digest = sha256_file(p)
        row = (rel, st.st_size, digest)
        rows.append(row)
        all_rows.append(row)
        total_bytes += st.st_size
        if rel.startswith("blueprint/"):
            blueprint_rows.append(row)
    top_rows = [r for r in rows if "/" not in r[0]]
    return {
        "files": len(rows),
        "bytes": total_bytes,
        "corpus_sha256": _digest_from_tuples(all_rows),
        "top_level_sha256": _digest_from_tuples(top_rows),
        "blueprint_sha256": _digest_from_tuples(blueprint_rows),
    }


def load_name_list(path: Path, label: str) -> frozenset[str]:
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except Exception as e:
        raise MigrationError(f"{label} file {path} is not valid JSON: {e}") from None
    names: Any
    if isinstance(raw, dict) and isinstance(raw.get("files"), list):
        names = raw["files"]
    elif isinstance(raw, list):
        names = raw
    else:
        raise MigrationError(f"{label} file must be a JSON array or an object with a files array")
    out: set[str] = set()
    for name in names:
        if (
            not isinstance(name, str)
            or not name
            or "/" in name
            or "\\" in name
            or ".." in name
            or name.startswith(".")
        ):
            raise MigrationError(f"{label} contains an unsafe or invalid top-level filename: {name!r}")
        out.add(name)
    return frozenset(out)


def scan_data(
    data_dir: Path,
    extra_allowlist: frozenset[str] = frozenset(),
    reject_names: frozenset[str] = frozenset(),
) -> dict[str, Any]:
    if not data_dir.is_dir():
        raise MigrationError(f"data directory does not exist or is not a directory: {data_dir}")

    paths = _iter_regular_files(data_dir)
    entries: list[dict[str, Any]] = []
    for path in paths:
        rel = path.relative_to(data_dir).as_posix()
        parts = tuple(rel.split("/"))
        scope = "top_level" if len(parts) == 1 else parts[0]
        entry = _new_entry(rel, path, scope)
        if len(parts) == 1:
            classify_top_level(entry, parts[0], extra_allowlist, reject_names)
        else:
            classify_subdir(entry, parts)
        entries.append(entry)

    # Parse canonical top-level saves, unowned records and fixture saves.
    for entry in entries:
        if not entry.get("_parse_needed"):
            continue
        path = data_dir / Path(*entry["path"].split("/"))
        try:
            raw = path.read_bytes()
        except OSError as e:
            _add_entry_q(entry, "invalid_json", f"file could not be read: {e}")
            entry["parse"] = {
                "status": "quarantine",
                "top_level_type": None,
                "tags": [],
                "quarantines": [{"class": "invalid_json", "reason": "file unreadable"}],
                "unknown_keys": [],
                "markers": {},
            }
            continue
        parse = parse_save(
            raw,
            entry["family"],
            entry.get("subfile"),
            entry.get("account_token") or "",
        )
        entry["parse"] = parse
        for q in parse["quarantines"]:
            _add_entry_q(entry, q["class"], q["reason"])

    # Selector collision evidence: progress_<base>_<subfile>.json is a subfile
    # of <base>, but if an account token <base>_<subfile> also exists the same
    # filename is claimable by both under exact-name rules.
    canonical_tokens = {
        e["account_token"]
        for e in entries
        if e["scope"] == "top_level"
        and e["class"] in ("account_save", "fixture_save")
        and e["account_token"]
        and is_safe_account(e["account_token"])
    }
    for entry in entries:
        if (
            entry["scope"] == "top_level"
            and entry["class"] in ("account_save", "fixture_save")
            and entry["family"] == "progress"
            and entry.get("subfile")
        ):
            ambiguous = f"{entry['account_token']}_{entry['subfile']}"
            if ambiguous in canonical_tokens:
                _add_entry_q(
                    entry,
                    "selector_collision",
                    f"progress subfile for {entry['account_token']!r} is also "
                    f"claimable as progress save for account token {ambiguous!r}",
                )
                entry["flags"].append("selector_collision")

    before = {
        "files": sum(1 for e in entries if e.get("is_regular_file")),
        "bytes": sum(e["size"] for e in entries if e.get("is_regular_file")),
        "corpus_sha256": _digest_from_entries(entries),
        "top_level_sha256": _digest_from_entries(entries, "top_level"),
        "blueprint_sha256": _digest_from_entries(entries, "blueprint"),
    }
    after = compute_tree_digest(data_dir)

    accounts, backup_only_tokens, alias_records = build_accounts(entries)
    quarantine = build_quarantine(entries, accounts, alias_records)
    counts = build_counts(entries, accounts, quarantine, extra_allowlist, reject_names, backup_only_tokens)
    variants = build_variants(entries)

    source_digest = {
        "algorithm": "sha256",
        "files": before["files"],
        "bytes": before["bytes"],
        "corpus_sha256": before["corpus_sha256"],
        "top_level_sha256": before["top_level_sha256"],
        "blueprint_sha256": before["blueprint_sha256"],
        "after": after,
        "source_unchanged": (
            before["files"] == after["files"]
            and before["bytes"] == after["bytes"]
            and before["corpus_sha256"] == after["corpus_sha256"]
            and before["top_level_sha256"] == after["top_level_sha256"]
            and before["blueprint_sha256"] == after["blueprint_sha256"]
        ),
    }
    return {
        "entries": entries,
        "accounts": accounts,
        "backup_only_tokens": backup_only_tokens,
        "quarantine": quarantine,
        "counts": counts,
        "variants": variants,
        "source_digest": source_digest,
        "allowlist": {
            "builtin_files": sorted(AUTHORED_ALLOWLIST),
            "builtin_patterns": ["manifest*.json", "server_info_official*.json"],
            "extra_files": sorted(extra_allowlist),
            "reject_files": sorted(reject_names),
            "effective_authored_files": sorted(
                {
                    e["path"]
                    for e in entries
                    if e["scope"] == "top_level" and e["class"] == "static_authored_dataset"
                }
            ),
        },
    }


# ---------------------------------------------------------------------------
# Accounts, candidates, quarantine
# ---------------------------------------------------------------------------


def account_blocking_reasons(account_files: list[dict[str, Any]]) -> list[str]:
    reasons: set[str] = set()
    for f in account_files:
        if f.get("blocking"):
            for qclass in f.get("quarantine_classes", []):
                reasons.add(f"{qclass}:{f['path']}")
    return sorted(reasons)


def build_accounts(
    entries: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], list[str], list[dict[str, Any]]]:
    by_token: dict[str, list[dict[str, Any]]] = defaultdict(list)
    backups_by_token: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for e in entries:
        if e["scope"] != "top_level":
            continue
        token = e.get("account_token") or ""
        if not token or not is_safe_account(token):
            continue
        if e["class"] in ("account_save", "fixture_save"):
            by_token[token].append(e)
        elif e["class"] == "backup" and e.get("family") and e.get("is_regular_file"):
            backups_by_token[token].append(e)

    # Pending finalize journals by account token.
    journals_by_token: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for e in entries:
        if e["scope"] == "top_level" and e["class"] == "journal_pending":
            token = e.get("account_token") or ""
            if token and is_safe_account(token):
                journals_by_token[token].append(e)

    tokens = sorted(by_token)
    alias_groups: dict[str, list[str]] = defaultdict(list)
    role_groups: dict[int, list[str]] = defaultdict(list)
    for token in tokens:
        alias_groups[username_normal_form(token)].append(token)
        role_groups[role_id_for(token)].append(token)

    selector_ambiguity: dict[str, list[str]] = defaultdict(list)
    for e in entries:
        if e["scope"] != "top_level":
            continue
        if any(q["class"] == "selector_collision" for q in e.get("quarantine_classes", [])):
            owner = e.get("account_token") or ""
            ambiguous = f"{owner}_{e.get('subfile')}"
            reason = f"selector_collision:{e['path']}"
            for token in (owner, ambiguous):
                if token and reason not in selector_ambiguity[token]:
                    selector_ambiguity[token].append(reason)

    alias_collisions = {
        token: sorted(t for t in group if t != token)
        for group in alias_groups.values()
        if len(group) > 1
        for token in group
    }
    role_collisions = {
        token: sorted(t for t in group if t != token)
        for group in role_groups.values()
        if len(group) > 1
        for token in group
    }

    accounts: list[dict[str, Any]] = []
    for token in tokens:
        entries_for = sorted(by_token[token], key=lambda e: e["path"])
        files: list[dict[str, Any]] = []
        families: Counter[str] = Counter()
        for e in entries_for:
            fkey = family_key(e["family"], e.get("subfile"))
            families[fkey] += 1
            parse = e.get("parse") or {}
            files.append(
                {
                    "path": e["path"],
                    "family": e["family"],
                    "subfile": e.get("subfile"),
                    "family_key": fkey,
                    "sha256": e["sha256"],
                    "size": e["size"],
                    "parse_status": parse.get("status"),
                    "tags": parse.get("tags", []),
                    "quarantine_classes": sorted(
                        {q["class"] for q in e.get("quarantine_classes", [])}
                    ),
                    "blocking": bool(e.get("blocking")),
                }
            )
        backup_files = [
            {
                "path": e["path"],
                "family": e.get("family"),
                "subtype": e.get("subtype"),
                "sha256": e["sha256"],
                "size": e["size"],
            }
            for e in sorted(backups_by_token.get(token, []), key=lambda e: e["path"])
        ]
        has_prog = any(f["family"] == "prog" and not f["subfile"] for f in files)
        has_progress = any(f["family"] == "progress" and not f["subfile"] for f in files)
        has_character_save = has_prog or has_progress
        synthetic = is_synthetic(token)
        protected = protected_name(token)
        role_id = role_id_for(token)
        stored_role_id: int | None = None
        role_matches: bool | None = None
        for e in entries_for:
            markers = (e.get("parse") or {}).get("markers") or {}
            if markers.get("stored_role_id") is not None:
                stored_role_id = markers.get("stored_role_id")
                role_matches = markers.get("role_id_matches_formula")
                break
        pending_journal = bool(journals_by_token.get(token))
        reasons = set(account_blocking_reasons(files))
        if pending_journal:
            for j in journals_by_token[token]:
                reasons.add(f"pending_finalize_journal:{j['path']}")
        for reason in selector_ambiguity.get(token, []):
            reasons.add(reason)
        if token in alias_collisions:
            reasons.add(
                "account_alias_collision:normalized handle shared with "
                + ",".join(alias_collisions[token])
            )
        if token in role_collisions:
            reasons.add(
                "account_alias_collision:role_id_for shared with "
                + ",".join(role_collisions[token])
            )
        reasons_sorted = sorted(reasons)
        if reasons_sorted:
            status = "blocked"
        elif protected:
            status = "protected_hold"
        else:
            status = "ready"

        accounts.append(
            {
                "account_key": token,
                "existing_account": True,
                "existing_account_marker": True,
                "has_character_save": has_character_save,
                "shell_account": not has_character_save,
                "synthetic": synthetic,
                "cohort": "fixture_or_synthetic" if synthetic else "legacy_owner",
                "protected": protected,
                "role_id": role_id,
                "role_id_source": "role_id_for",
                "stored_role_id": stored_role_id,
                "role_id_matches_formula": role_matches,
                "username_normal_form": username_normal_form(token),
                "username_conforming": username_conforming(token),
                "families": dict(sorted(families.items())),
                "files": files,
                "backup_files": backup_files,
                "pending_journal": pending_journal,
                "alias_collision": token in alias_collisions,
                "role_id_collision": token in role_collisions,
                "quarantine_classes": sorted(
                    {q for f in files for q in f["quarantine_classes"]}
                    | ({"account_alias_collision"} if token in alias_collisions or token in role_collisions else set())
                    | ({"selector_collision"} if selector_ambiguity.get(token) else set())
                ),
                "blocking_reasons": reasons_sorted,
                "candidate_status": status,
                "eligible_for_import": status == "ready",
                "enrollment": {
                    "credential_state": "none",
                    "requires_operator_enrollment_ticket": True,
                    "password_generated": False,
                },
                "welcome": {
                    "existing_account_marker": True,
                    "automatic_welcome_allowed": False,
                },
                "has_backup_file": bool(backup_files),
            }
        )

    backup_only = sorted(set(backups_by_token) - set(by_token))

    alias_records: list[dict[str, Any]] = []
    for groups, label in ((alias_groups, "normalized handle"), (role_groups, "role_id_for")):
        for key, group in sorted(groups.items(), key=lambda kv: str(kv[0])):
            if len(group) <= 1:
                continue
            group_sorted = sorted(group)
            for token in group_sorted:
                others = [t for t in group_sorted if t != token]
                # Use the account's first canonical file/hash for the record.
                first = sorted(by_token[token], key=lambda e: e["path"])[0]
                alias_records.append(
                    {
                        "class": "account_alias_collision",
                        "file": first["path"],
                        "account_token": token,
                        "sha256": first["sha256"],
                        "size": first["size"],
                        "reason": safe_reason(
                            f"{label} collision: {token!r} shares {key!r} with {others!r}"
                        ),
                        "blocking": True,
                        "disposition": "blocked_pending_owner",
                        "source_class": first["class"],
                        "account_level": True,
                    }
                )
    alias_records.sort(key=lambda r: (r["file"], r["class"], r["account_token"], r["reason"]))
    return accounts, backup_only, alias_records


def _quarantine_record(
    qclass: str,
    file: str,
    token: str,
    sha: str | None,
    size: int,
    reason: str,
    source_class: str,
    *,
    account_level: bool = False,
) -> dict[str, Any]:
    blocking = is_blocking_class(qclass)
    return {
        "class": qclass,
        "file": file,
        "account_token": token,
        "sha256": sha,
        "size": size,
        "reason": safe_reason(reason),
        "blocking": blocking,
        "disposition": "blocked_pending_owner" if blocking else "reported_nonblocking",
        "source_class": source_class,
        "account_level": account_level,
    }


def build_quarantine(
    entries: list[dict[str, Any]],
    accounts: list[dict[str, Any]],
    alias_records: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    records: list[dict[str, Any]] = []
    for e in entries:
        for q in e.get("quarantine_classes", []):
            records.append(
                _quarantine_record(
                    q["class"],
                    e["path"],
                    e.get("account_token") or "",
                    e["sha256"],
                    e["size"],
                    q["reason"],
                    e["class"],
                )
            )

    # Shell/orphan side files: reported nonblocking; owner may approve or drop.
    for account in accounts:
        if not account["shell_account"]:
            continue
        for f in account["files"]:
            records.append(
                _quarantine_record(
                    "orphan_side_file",
                    f["path"],
                    account["account_key"],
                    f["sha256"],
                    f["size"],
                    "shell account has no prog_ or progress_ canonical save; "
                    "reported as orphan side file, not auto-mapped",
                    "fixture_save" if account["synthetic"] else "account_save",
                )
            )

    records.extend(alias_records)
    # Deduplicate identical records and sort deterministically.
    seen: set[tuple[Any, ...]] = set()
    unique: list[dict[str, Any]] = []
    for r in sorted(
        records,
        key=lambda r: (
            r["file"],
            r["class"],
            r["account_token"],
            r["reason"],
            r["sha256"] or "",
        ),
    ):
        key = (
            r["class"],
            r["file"],
            r["account_token"],
            r["sha256"],
            r["reason"],
            r["blocking"],
        )
        if key not in seen:
            seen.add(key)
            unique.append(r)
    return unique


# ---------------------------------------------------------------------------
# Counts, variants and report assembly
# ---------------------------------------------------------------------------


def build_variants(entries: list[dict[str, Any]]) -> dict[str, Any]:
    tag_counts: Counter[str] = Counter()
    by_family: dict[str, Counter[str]] = defaultdict(Counter)
    unknown_files: list[str] = []
    for e in entries:
        if e["scope"] != "top_level" or not e.get("parse"):
            continue
        for tag in e["parse"].get("tags", []):
            tag_counts[tag] += 1
            by_family[e.get("family") or "unknown"][tag] += 1
        if e["parse"].get("unknown_keys"):
            unknown_files.append(e["path"])
    return {
        "tags": dict(sorted(tag_counts.items())),
        "by_family": {
            fam: dict(sorted(counter.items()))
            for fam, counter in sorted(by_family.items())
        },
        "files_with_unknown_keys": sorted(unknown_files),
    }


def build_counts(
    entries: list[dict[str, Any]],
    accounts: list[dict[str, Any]],
    quarantine: list[dict[str, Any]],
    extra_allowlist: frozenset[str],
    reject_names: frozenset[str],
    backup_only_tokens: list[str],
) -> dict[str, Any]:
    by_class = Counter(e["class"] for e in entries)
    by_scope = Counter(e["scope"] for e in entries)
    top = [e for e in entries if e["scope"] == "top_level"]
    top_by_class = Counter(e["class"] for e in top)
    top_json = [e for e in top if e["path"].endswith(".json")]
    top_json_by_class = Counter(e["class"] for e in top_json)
    top_bak = [e for e in top if e["path"].endswith(".json.bak")]

    membership_keys = [
        "account_save",
        "fixture_save",
        "static_authored_dataset",
        "logs_captures_artifacts",
        "unowned_record",
        "journal_pending",
        "unknown_json",
    ]
    membership = {k: top_json_by_class.get(k, 0) for k in membership_keys}
    membership_sum = sum(membership.values())
    other_json = top_json_by_class.get("backup", 0)
    # Top-level *.json files should only be in the six membership classes.
    membership_other = sorted(
        {e["class"] for e in top_json} - set(membership_keys)
    )
    save_count = membership["account_save"] + membership["fixture_save"]
    is_all_saves = bool(top_json) and save_count == len(top_json)

    fam_counts: Counter[str] = Counter()
    parse_status: Counter[str] = Counter()
    markers = {
        "prog_migrated": Counter(),
        "prog_recovered_creation_reward": Counter(),
        "prog_tutorial_gacha_reconciled": Counter(),
        "progress_missing_items": 0,
        "progress_missing_task": 0,
        "mail_missing_read": 0,
        "ach_missing_claimed_groups": 0,
        "ach_missing_finish_time": 0,
        "team_instance_id_conventions": Counter(),
        "story_letters_schema": Counter(),
        "affinity_quest_schema": Counter(),
    }
    for e in entries:
        if e["scope"] != "top_level":
            continue
        if e["class"] in ("account_save", "fixture_save", "unowned_record"):
            fam_counts[family_key(e["family"], e.get("subfile"))] += 1
        parse = e.get("parse")
        if not parse:
            continue
        parse_status[parse.get("status")] += 1
        if e.get("family") == "prog":
            m = parse.get("markers") or {}
            mv = m.get("migrated")
            markers["prog_migrated"]["missing" if "migrated" not in (m or {}) or mv is None else str(mv)] += 1
            for key in ("recovered_creation_reward", "tutorial_gacha_reconciled"):
                val = m.get(key)
                markers[f"prog_{key}"]["missing" if key not in m or val is None else str(val).lower()] += 1
        tags = parse.get("tags", [])
        if "progress_missing_items" in tags:
            markers["progress_missing_items"] += 1
        if "progress_missing_task" in tags:
            markers["progress_missing_task"] += 1
        if "mail_missing_read" in tags:
            markers["mail_missing_read"] += 1
        if "ach_missing_claimed_groups" in tags:
            markers["ach_missing_claimed_groups"] += 1
        if "ach_missing_finish_time" in tags:
            markers["ach_missing_finish_time"] += 1
        if e.get("family") == "progress" and e.get("subfile") == "team":
            conv = (parse.get("markers") or {}).get("instance_id_convention", "unknown")
            markers["team_instance_id_conventions"][str(conv)] += 1
        if e.get("family") == "story_letters":
            markers["story_letters_schema"][str((parse.get("markers") or {}).get("schema", "missing"))] += 1
        if e.get("family") == "affinity_quest":
            markers["affinity_quest_schema"][str((parse.get("markers") or {}).get("schema", "missing"))] += 1

    q_by_class: dict[str, dict[str, int]] = {}
    for r in quarantine:
        slot = q_by_class.setdefault(r["class"], {"blocking": 0, "nonblocking": 0})
        slot["blocking" if r["blocking"] else "nonblocking"] += 1

    acct_counts = {
        "total": len(accounts),
        "non_synthetic": sum(1 for a in accounts if not a["synthetic"]),
        "synthetic": sum(1 for a in accounts if a["synthetic"]),
        "protected": sum(1 for a in accounts if a["protected"]),
        "shell": sum(1 for a in accounts if a["shell_account"]),
        "with_character_save": sum(1 for a in accounts if a["has_character_save"]),
        "with_prog": sum(1 for a in accounts if any(f["family"] == "prog" and not f["subfile"] for f in a["files"])),
        "with_progress": sum(1 for a in accounts if any(f["family"] == "progress" and not f["subfile"] for f in a["files"])),
        "with_progress_no_prog": sum(
            1
            for a in accounts
            if any(f["family"] == "progress" and not f["subfile"] for f in a["files"])
            and not any(f["family"] == "prog" and not f["subfile"] for f in a["files"])
        ),
        "multi_family": sum(1 for a in accounts if len(a["families"]) >= 2),
        "mail_only": sum(
            1
            for a in accounts
            if any(f["family"] == "mail" and not f["subfile"] for f in a["files"])
            and not a["has_character_save"]
        ),
        "ready": sum(1 for a in accounts if a["candidate_status"] == "ready"),
        "protected_hold": sum(1 for a in accounts if a["candidate_status"] == "protected_hold"),
        "blocked": sum(1 for a in accounts if a["candidate_status"] == "blocked"),
        "eligible_for_import": sum(1 for a in accounts if a["eligible_for_import"]),
        "ready_non_synthetic": sum(1 for a in accounts if a["candidate_status"] == "ready" and not a["synthetic"]),
        "ready_synthetic": sum(1 for a in accounts if a["candidate_status"] == "ready" and a["synthetic"]),
        "backup_only_tokens": len(backup_only_tokens),
        "pending_journal_accounts": sum(1 for a in accounts if a["pending_journal"]),
        "alias_collision_accounts": sum(1 for a in accounts if a["alias_collision"]),
        "role_id_collision_accounts": sum(1 for a in accounts if a["role_id_collision"]),
    }

    backups = [e for e in entries if e["class"] == "backup"]
    top_backups = [e for e in top if e["class"] == "backup"]
    backup_subtypes = Counter(e.get("subtype") for e in backups)

    return {
        "examined_files": len(entries),
        "examined_bytes": sum(e["size"] for e in entries if e.get("is_regular_file")),
        "non_regular_files": sum(1 for e in entries if not e.get("is_regular_file")),
        "by_class": dict(sorted(by_class.items())),
        "by_scope": dict(sorted(by_scope.items())),
        "top_level": {
            "files": len(top),
            "json": len(top_json),
            "json_bak": len(top_bak),
            "other": len(top) - len(top_json) - len(top_bak),
            "by_class": dict(sorted(top_by_class.items())),
        },
        "top_level_json_membership": {
            "total_json": len(top_json),
            "account_owned_save_json": membership["account_save"],
            "fixture_synthetic_save_json": membership["fixture_save"],
            "static_authored_dataset_json": membership["static_authored_dataset"],
            "artifact_json": membership["logs_captures_artifacts"],
            "unowned_empty_token_json": membership["unowned_record"],
            "pending_journal_json": membership["journal_pending"],
            "unknown_json": membership["unknown_json"],
            "membership_sum": membership_sum,
            "membership_other_classes": membership_other,
            "sum_equals_total": membership_sum == len(top_json) and not membership_other,
            "is_all_top_level_json_player_saves": is_all_saves,
            "literal_2135_is_pure_player_saves": False if len(top_json) == 2135 and not is_all_saves else is_all_saves,
            "note": (
                "The protected top-level data/*.json baseline includes authored "
                "datasets, authored backups/other non-save JSON, pending journals "
                "and unowned records; only account_save + fixture_save entries are "
                "account-owned canonical saves."
            ),
        },
        "accounts": acct_counts,
        "families": dict(sorted(fam_counts.items())),
        "parse_status": dict(sorted(parse_status.items())),
        "markers": {
            k: (dict(sorted(v.items())) if isinstance(v, Counter) else v)
            for k, v in markers.items()
        },
        "variants": None,
        "backups": {
            "total": len(backups),
            "top_level": len(top_backups),
            "by_subtype": dict(sorted(backup_subtypes.items())),
        },
        "static_authored_datasets": top_by_class.get("static_authored_dataset", 0),
        "blueprint_files": by_scope.get("blueprint", 0),
        "artifact_files": by_scope.get("checkpoints", 0)
        + by_scope.get("logs", 0)
        + by_scope.get("quarantine", 0)
        + by_scope.get("quarantine_ps", 0)
        + by_scope.get("recorder_gui", 0)
        + by_scope.get("disabled_patch_pak", 0)
        + by_scope.get("logonly_patch_pak", 0)
        + len([e for e in top if e["class"] == "logs_captures_artifacts"]),
        "quarantine": {
            "total": len(quarantine),
            "blocking": sum(1 for r in quarantine if r["blocking"]),
            "nonblocking": sum(1 for r in quarantine if not r["blocking"]),
            "blocking_files": len({r["file"] for r in quarantine if r["blocking"]}),
            "by_class": {k: q_by_class[k] for k in sorted(q_by_class)},
        },
        "allowlist": {
            "builtin_count": len(AUTHORED_ALLOWLIST),
            "extra_count": len(extra_allowlist),
            "reject_count": len(reject_names),
        },
    }


# ---------------------------------------------------------------------------
# Reconciliation
# ---------------------------------------------------------------------------


def _compare_prior_report(
    entries: list[dict[str, Any]], prior: dict[str, Any]
) -> dict[str, Any]:
    prior_files = prior.get("files")
    if not isinstance(prior_files, list):
        return {
            "available": False,
            "error": "prior report has no files list",
            "added": [],
            "removed": [],
            "size_changed": [],
            "hash_changed": [],
            "class_changed": [],
        }
    old = {}
    for row in prior_files:
        if isinstance(row, dict) and isinstance(row.get("path"), str):
            old[row["path"]] = row
    new = {e["path"]: e for e in entries}
    added = sorted(set(new) - set(old))
    removed = sorted(set(old) - set(new))
    size_changed: list[str] = []
    hash_changed: list[str] = []
    class_changed: list[str] = []
    for path in sorted(set(new) & set(old)):
        o, n = old[path], new[path]
        if o.get("size") != n.get("size"):
            size_changed.append(path)
        if o.get("sha256") != n.get("sha256"):
            hash_changed.append(path)
        if o.get("class") != n.get("class"):
            class_changed.append(path)
    return {
        "available": True,
        "prior_data_dir": prior.get("data_dir"),
        "prior_files": len(old),
        "current_files": len(new),
        "added": added,
        "removed": removed,
        "size_changed": size_changed,
        "hash_changed": hash_changed,
        "class_changed": class_changed,
        "ok": not (added or removed or size_changed or hash_changed or class_changed),
    }


def run_reconciliation(
    *,
    entries: list[dict[str, Any]],
    accounts: list[dict[str, Any]],
    quarantine: list[dict[str, Any]],
    counts: dict[str, Any],
    source_digest: dict[str, Any],
    prior_report: dict[str, Any] | None = None,
) -> dict[str, Any]:
    checks: list[dict[str, Any]] = []

    def add(name: str, ok: bool, details: dict[str, Any]) -> None:
        checks.append({"name": name, "ok": bool(ok), "details": details})

    # 1. Coverage: every examined file has a class and every blocking/unknown
    # record has a quarantine entry.
    q_files = {r["file"] for r in quarantine}
    top = [e for e in entries if e["scope"] == "top_level"]
    unclassified = [e["path"] for e in entries if not e.get("class")]
    top_by_class_sum = sum(counts["top_level"]["by_class"].values())
    unexplained = [
        e["path"]
        for e in entries
        if e["class"] in ("unknown_json", "unowned_record", "journal_pending")
        and e["path"] not in q_files
    ]
    blocking_entries_uncovered = [
        e["path"] for e in entries if e.get("blocking") and e["path"] not in q_files
    ]
    add(
        "coverage",
        not unclassified
        and not unexplained
        and not blocking_entries_uncovered
        and top_by_class_sum == len(top)
        and len(entries) == counts["examined_files"],
        {
            "examined_files": len(entries),
            "top_level_files": len(top),
            "top_level_class_sum": top_by_class_sum,
            "unclassified": unclassified,
            "unexplained": unexplained,
            "blocking_entries_without_quarantine": blocking_entries_uncovered,
        },
    )

    # 2. Top-level JSON membership: not all top-level JSON are player saves.
    membership = counts["top_level_json_membership"]
    add(
        "top_level_json_membership",
        membership["sum_equals_total"]
        and not membership["membership_other_classes"]
        and membership["literal_2135_is_pure_player_saves"]
        == membership["is_all_top_level_json_player_saves"],
        {
            "total_json": membership["total_json"],
            "account_save": membership["account_owned_save_json"],
            "fixture_save": membership["fixture_synthetic_save_json"],
            "static_authored_dataset": membership["static_authored_dataset_json"],
            "artifact_json": membership["artifact_json"],
            "unowned_record": membership["unowned_empty_token_json"],
            "journal_pending": membership["pending_journal_json"],
            "unknown_json": membership["unknown_json"],
            "is_all_top_level_json_player_saves": membership["is_all_top_level_json_player_saves"],
            "other_classes": membership["membership_other_classes"],
        },
    )

    # 3. Per-account family counts recomputed from files.
    acct_mismatches: list[dict[str, Any]] = []
    for a in accounts:
        recomputed: Counter[str] = Counter()
        for f in a["files"]:
            recomputed[f["family_key"]] += 1
        if dict(sorted(recomputed.items())) != a["families"]:
            acct_mismatches.append(
                {
                    "account": a["account_key"],
                    "recorded": a["families"],
                    "recomputed": dict(sorted(recomputed.items())),
                }
            )
        if sum(a["families"].values()) != len(a["files"]):
            acct_mismatches.append(
                {
                    "account": a["account_key"],
                    "error": "family sum differs from file count",
                }
            )
    add(
        "per_account_family_counts",
        not acct_mismatches,
        {"accounts": len(accounts), "mismatches": acct_mismatches},
    )

    # 4. Account union: every canonical safe-token save file is covered by an
    # account and every account file exists as an entry.
    entry_paths = {e["path"] for e in entries}
    union_expected: dict[str, set[str]] = defaultdict(set)
    for e in entries:
        if (
            e["scope"] == "top_level"
            and e["class"] in ("account_save", "fixture_save")
            and e.get("account_token")
            and is_safe_account(e["account_token"])
        ):
            union_expected[e["account_token"]].add(e["path"])
    union_actual = {a["account_key"]: {f["path"] for f in a["files"]} for a in accounts}
    union_missing_accounts = sorted(set(union_expected) - set(union_actual))
    union_extra_accounts = sorted(set(union_actual) - set(union_expected))
    union_file_mismatches = [
        a["account_key"]
        for a in accounts
        if union_actual[a["account_key"]] != union_expected.get(a["account_key"], set())
    ]
    union_missing_paths = sorted(
        p for files in union_actual.values() for p in files if p not in entry_paths
    )
    add(
        "account_union",
        not union_missing_accounts
        and not union_extra_accounts
        and not union_file_mismatches
        and not union_missing_paths,
        {
            "accounts_in_union": len(accounts),
            "accounts_expected": len(union_expected),
            "missing_accounts": union_missing_accounts,
            "extra_accounts": union_extra_accounts,
            "file_mismatch_accounts": sorted(union_file_mismatches),
            "missing_paths": union_missing_paths,
        },
    )

    # 5. Duplicate/alias detection.
    paths = [e["path"] for e in entries]
    duplicate_paths = sorted(k for k, v in Counter(paths).items() if v > 1)
    dup_accounts = sorted(
        k for k, v in Counter(a["account_key"] for a in accounts).items() if v > 1
    )
    alias_accounts = sorted(a["account_key"] for a in accounts if a["alias_collision"])
    role_accounts = sorted(a["account_key"] for a in accounts if a["role_id_collision"])
    selector_entries = sorted(
        e["path"]
        for e in entries
        if any(q["class"] == "selector_collision" for q in e.get("quarantine_classes", []))
    )
    add(
        "duplicates_and_aliases",
        not duplicate_paths
        and not dup_accounts
        and not alias_accounts
        and not role_accounts,
        {
            "duplicate_paths": duplicate_paths,
            "duplicate_accounts": dup_accounts,
            "alias_collision_accounts": alias_accounts,
            "role_id_collision_accounts": role_accounts,
            "selector_collision_files": selector_entries,
        },
    )

    # 6. Explained anomaly counts.
    unowned = sum(1 for e in entries if e["class"] == "unowned_record")
    unknown = sum(1 for e in entries if e["class"] == "unknown_json")
    journals = sum(1 for e in entries if e["class"] == "journal_pending")
    shell = sum(1 for a in accounts if a["shell_account"])
    orphan_side = sum(1 for r in quarantine if r["class"] == "orphan_side_file")
    backups = sum(1 for e in entries if e["class"] == "backup")
    add(
        "anomaly_counts",
        unowned == counts["top_level_json_membership"]["unowned_empty_token_json"]
        and unknown == counts["top_level_json_membership"]["unknown_json"]
        and journals == counts["top_level_json_membership"]["pending_journal_json"]
        and shell == counts["accounts"]["shell"]
        and backups == counts["backups"]["total"]
        and orphan_side == sum(len(a["files"]) for a in accounts if a["shell_account"]),
        {
            "unowned_records": unowned,
            "unknown_json": unknown,
            "pending_journals": journals,
            "shell_accounts": shell,
            "orphan_side_file_records": orphan_side,
            "backups": backups,
            "backup_only_tokens": counts["accounts"]["backup_only_tokens"],
        },
    )

    # 7. Source mutation digest.
    add(
        "no_source_mutation",
        bool(source_digest["source_unchanged"]),
        {
            "before": {
                "files": source_digest["files"],
                "bytes": source_digest["bytes"],
                "corpus_sha256": source_digest["corpus_sha256"],
                "top_level_sha256": source_digest["top_level_sha256"],
                "blueprint_sha256": source_digest["blueprint_sha256"],
            },
            "after": source_digest["after"],
            "source_unchanged": source_digest["source_unchanged"],
        },
    )

    # 8. Hash equality against prior report when supplied.
    if prior_report is not None:
        comparison = _compare_prior_report(entries, prior_report)
        hash_ok = bool(comparison.pop("ok", False))
        add(
            "hash_equality",
            hash_ok,
            {"basis": "prior_report", **comparison},
        )
    else:
        add(
            "hash_equality",
            bool(source_digest["source_unchanged"]),
            {
                "basis": "self_and_after_rescan",
                "manifest_corpus_sha256": source_digest["corpus_sha256"],
                "after_corpus_sha256": source_digest["after"]["corpus_sha256"],
            },
        )

    # 9. Quarantine accounting.
    required_fields = ("class", "file", "account_token", "sha256", "reason", "blocking", "disposition")
    malformed_records = [
        i
        for i, r in enumerate(quarantine)
        if any(k not in r for k in required_fields) or not r.get("class") or not r.get("reason")
    ]
    bad_disposition = [
        i
        for i, r in enumerate(quarantine)
        if (r["blocking"] and r["disposition"] != "blocked_pending_owner")
        or (not r["blocking"] and r["disposition"] != "reported_nonblocking")
    ]
    blocking_records = [r for r in quarantine if r["blocking"]]
    blocking_files = {r["file"] for r in blocking_records}
    blocking_entry_files = {e["path"] for e in entries if e.get("blocking")}
    add(
        "quarantine_accounting",
        not malformed_records
        and not bad_disposition
        and blocking_entry_files <= blocking_files
        and len(quarantine) == counts["quarantine"]["total"],
        {
            "total": len(quarantine),
            "blocking": len(blocking_records),
            "nonblocking": len(quarantine) - len(blocking_records),
            "malformed_records": malformed_records,
            "bad_disposition": bad_disposition,
            "blocking_entry_files_not_in_quarantine": sorted(blocking_entry_files - blocking_files),
            "blocking_files": sorted(blocking_files),
            "by_class": counts["quarantine"]["by_class"],
        },
    )

    # 10. Protected flags.
    protected_mismatch = [
        a["account_key"]
        for a in accounts
        if a["protected"] != protected_name(a["account_key"])
    ]
    add(
        "protected_flags",
        not protected_mismatch,
        {
            "protected_accounts": sorted(a["account_key"] for a in accounts if a["protected"]),
            "mismatches": protected_mismatch,
        },
    )

    # 11. Existing-account / shell markers.
    shell_mismatch = [
        a["account_key"]
        for a in accounts
        if a["shell_account"] == a["has_character_save"] or not a["existing_account"]
    ]
    add(
        "existing_account_and_shell_flags",
        not shell_mismatch,
        {"shell_accounts": shell, "mismatches": shell_mismatch},
    )

    ok = all(c["ok"] for c in checks)
    blocking_count = len([r for r in quarantine if r["blocking"]])
    blocking_file_count = len({r["file"] for r in quarantine if r["blocking"]})
    return {
        "ok": ok,
        "checks": checks,
        "check_count": len(checks),
        "checks_passed": sum(1 for c in checks if c["ok"]),
        "blocking_quarantine_records": blocking_count,
        "blocking_quarantine_files": blocking_file_count,
        "nonblocking_quarantine_records": len(quarantine) - blocking_count,
        "unexplained_blocking_records": 0
        if all(
            any(r["blocking"] for r in quarantine if r["file"] == p)
            for p in blocking_entry_files
        )
        else len(blocking_entry_files),
        "strict_ok": ok and blocking_count == 0,
    }


# ---------------------------------------------------------------------------
# Report, candidate manifest and summaries
# ---------------------------------------------------------------------------


def build_report(scan: dict[str, Any], command: str, data_dir: Path, prior_report: dict[str, Any] | None = None) -> dict[str, Any]:
    counts = dict(scan["counts"])
    counts["variants"] = scan["variants"]
    recon = run_reconciliation(
        entries=scan["entries"],
        accounts=scan["accounts"],
        quarantine=scan["quarantine"],
        counts=counts,
        source_digest=scan["source_digest"],
        prior_report=prior_report,
    )
    return {
        "schema": REPORT_SCHEMA,
        "tool": "tools/migration/legacy_migrate.py",
        "tool_version": TOOL_VERSION,
        "command": command,
        "data_dir": str(data_dir.resolve()),
        "allowlist": scan["allowlist"],
        "source_digest": scan["source_digest"],
        "counts": counts,
        "variants": scan["variants"],
        "accounts_summary": counts["accounts"],
        "quarantine_summary": counts["quarantine"],
        "reconciliation": recon,
        "files": scan["entries"],
        "accounts": scan["accounts"],
        "quarantine": scan["quarantine"],
        "backup_only_tokens": scan["backup_only_tokens"],
    }


def build_candidate_manifest(scan: dict[str, Any], data_dir: Path) -> dict[str, Any]:
    accounts = scan["accounts"]
    counts = scan["counts"]["accounts"]
    return {
        "schema": CANDIDATE_SCHEMA,
        "tool": "tools/migration/legacy_migrate.py",
        "tool_version": TOOL_VERSION,
        "data_dir": str(data_dir.resolve()),
        "source_digest": {
            "corpus_sha256": scan["source_digest"]["corpus_sha256"],
            "top_level_sha256": scan["source_digest"]["top_level_sha256"],
            "blueprint_sha256": scan["source_digest"]["blueprint_sha256"],
            "files": scan["source_digest"]["files"],
            "bytes": scan["source_digest"]["bytes"],
        },
        "credentials": {
            "created": False,
            "password_generated": False,
            "note": (
                "This manifest contains no passwords or secrets. Every account "
                "has credential_state=none and requires an operator-issued, "
                "expiring, single-use enrollment ticket through the account API; "
                "see docs/operations/LEGACY-MIGRATION-FOUNDATION.md."
            ),
        },
        "counts": counts,
        "accounts": accounts,
        "backup_only_tokens": scan["backup_only_tokens"],
    }


def build_quarantine_document(scan: dict[str, Any]) -> dict[str, Any]:
    return {
        "schema": QUARANTINE_SCHEMA,
        "tool": "tools/migration/legacy_migrate.py",
        "tool_version": TOOL_VERSION,
        "summary": scan["counts"]["quarantine"],
        "records": scan["quarantine"],
    }


def render_summary(report: dict[str, Any], command: str) -> str:
    c = report["counts"]
    sd = report["source_digest"]
    mem = c["top_level_json_membership"]
    q = c["quarantine"]
    a = c["accounts"]
    rec = report["reconciliation"]
    lines: list[str] = []
    lines.append(f"Legacy migration {command} summary (non-destructive, read-only source)")
    lines.append(f"tool_version: {report['tool_version']}")
    lines.append(f"data_dir: {report['data_dir']}")
    lines.append("")
    lines.append("Source immutability")
    lines.append(f"  examined files: {c['examined_files']} ({c['examined_bytes']} bytes)")
    lines.append(f"  source_digest.files: {sd['files']} bytes: {sd['bytes']}")
    lines.append(f"  corpus_sha256: {sd['corpus_sha256']}")
    lines.append(f"  top_level_sha256: {sd['top_level_sha256']}")
    lines.append(f"  blueprint_sha256: {sd['blueprint_sha256']}")
    lines.append(f"  source unchanged after rescan: {'yes' if sd['source_unchanged'] else 'NO'}")
    lines.append("")
    top = c["top_level"]
    lines.append("Top-level data/ inventory")
    lines.append(f"  all top-level files: {top['files']}")
    lines.append(f"  top-level *.json: {top['json']}")
    lines.append(f"  top-level *.json.bak: {top['json_bak']}")
    lines.append(f"  top-level other files: {top['other']}")
    lines.append("  IMPORTANT: top-level *.json is NOT a pure player-save count.")
    lines.append(f"  account-owned canonical saves (.json): {mem['account_owned_save_json']}")
    lines.append(f"  fixture/synthetic canonical saves (.json): {mem['fixture_synthetic_save_json']}")
    lines.append(f"  static authored datasets (allowlisted .json): {mem['static_authored_dataset_json']}")
    lines.append(f"  top-level QA report artifacts (.json): {mem['artifact_json']}")
    lines.append(f"  unowned empty-token records (.json, blocking): {mem['unowned_empty_token_json']}")
    lines.append(f"  pending finalize journals (.json): {mem['pending_journal_json']}")
    lines.append(f"  unknown/unclassified JSON (.json): {mem['unknown_json']}")
    lines.append(f"  membership sum equals top-level *.json: {'yes' if mem['sum_equals_total'] else 'NO'}")
    lines.append(f"  all top-level *.json are player saves: {'yes' if mem['is_all_top_level_json_player_saves'] else 'no'}")
    lines.append("")
    lines.append("Classification (all examined files)")
    for cls, n in sorted(c["by_class"].items()):
        lines.append(f"  {cls}: {n}")
    lines.append(f"  total backups (.json.bak/.pre_*/.tmp/.bak_*): {c['backups']['total']}")
    for sub, n in sorted(c["backups"]["by_subtype"].items()):
        lines.append(f"    backup/{sub}: {n}")
    lines.append("")
    lines.append("Accounts")
    lines.append(f"  account union: {a['total']} (non-synthetic {a['non_synthetic']}, synthetic {a['synthetic']})")
    lines.append(f"  protected: {a['protected']}; shell/orphan: {a['shell']}; with prog: {a['with_prog']}")
    lines.append(f"  with progress: {a['with_progress']}; progress without prog: {a['with_progress_no_prog']}")
    lines.append(f"  multi-family: {a['multi_family']}; mail-only: {a['mail_only']}; backup-only tokens: {a['backup_only_tokens']}")
    lines.append(f"  candidate status: ready {a['ready']}, protected_hold {a['protected_hold']}, blocked {a['blocked']}")
    lines.append(f"  ready non-synthetic {a['ready_non_synthetic']}, ready synthetic {a['ready_synthetic']}")
    lines.append(f"  pending journal accounts: {a['pending_journal_accounts']}; alias collisions: {a['alias_collision_accounts']}; role_id collisions: {a['role_id_collision_accounts']}")
    lines.append("")
    lines.append("Parser variants and markers")
    if report["variants"]["tags"]:
        for tag, n in sorted(report["variants"]["tags"].items()):
            lines.append(f"  {tag}: {n}")
    else:
        lines.append("  (no variant tags)")
    m = c["markers"]
    lines.append(f"  prog migrated: {m['prog_migrated']}")
    lines.append(f"  progress missing items: {m['progress_missing_items']}; mail missing read: {m['mail_missing_read']}")
    lines.append(f"  ach missing claimed_groups: {m['ach_missing_claimed_groups']}; ach missing finish_time: {m['ach_missing_finish_time']}")
    lines.append(f"  team instance id conventions: {m['team_instance_id_conventions']}")
    lines.append("")
    lines.append("Quarantine")
    lines.append(f"  records: {q['total']} (blocking {q['blocking']}, nonblocking {q['nonblocking']})")
    for cls, slot in sorted(q["by_class"].items()):
        lines.append(f"  {cls}: blocking {slot['blocking']}, nonblocking {slot['nonblocking']}")
    lines.append("")
    lines.append("Reconciliation")
    lines.append(f"  checks: {rec['checks_passed']}/{rec['check_count']} passed; structural ok: {'yes' if rec['ok'] else 'NO'}")
    for chk in rec["checks"]:
        lines.append(f"  [{'ok' if chk['ok'] else 'FAIL'}] {chk['name']}")
    lines.append(f"  blocking unexplained records: {rec['unexplained_blocking_records']}")
    lines.append(f"  strict_ok (no blocking quarantine): {'yes' if rec['strict_ok'] else 'no'}")
    lines.append("")
    lines.append("Safety")
    lines.append("  no database connection, import or write to data/ occurred")
    lines.append("  no passwords, credentials or enrollment secrets were generated")
    return "\n".join(lines) + "\n"


# ---------------------------------------------------------------------------
# Output and CLI
# ---------------------------------------------------------------------------


def ensure_out_dir(out_dir: Path, data_dir: Path) -> Path:
    data_r = data_dir.resolve()
    out_r = out_dir.resolve()
    if out_r == data_r or data_r in out_r.parents:
        raise MigrationError(
            f"refusing to write output inside the data directory: out_dir={out_r} data_dir={data_r}"
        )
    if out_dir.exists() and not out_dir.is_dir():
        raise MigrationError(f"out_dir exists and is not a directory: {out_dir}")
    out_dir.mkdir(parents=True, exist_ok=True)
    return out_r


def write_json(path: Path, obj: Any) -> None:
    text = json.dumps(obj, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
    path.write_text(text, encoding="utf-8", newline="\n")


def write_text(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8", newline="\n")


def _run_scan(args: argparse.Namespace) -> tuple[Path, Path, dict[str, Any]]:
    data_dir = Path(args.data_dir)
    out_dir = Path(args.out_dir)
    if not data_dir.is_dir():
        raise MigrationError(f"data directory does not exist or is not a directory: {data_dir}")
    extra: frozenset[str] = frozenset()
    reject: frozenset[str] = frozenset()
    if args.allowlist:
        extra = load_name_list(Path(args.allowlist), "--allowlist")
    if args.reject:
        reject = load_name_list(Path(args.reject), "--reject")
    out_r = ensure_out_dir(out_dir, data_dir)
    scan = scan_data(data_dir, extra, reject)
    return data_dir, out_r, scan


def cmd_inventory(args: argparse.Namespace) -> int:
    data_dir, out_dir, scan = _run_scan(args)
    report = build_report(scan, "inventory", data_dir)
    write_json(out_dir / "inventory-report.json", report)
    summary = render_summary(report, "inventory")
    write_text(out_dir / "inventory-summary.txt", summary)
    sys.stdout.write(summary)
    if args.strict and not report["reconciliation"]["strict_ok"]:
        return 1
    return 0 if report["reconciliation"]["ok"] else 1


def cmd_dry_run(args: argparse.Namespace) -> int:
    data_dir, out_dir, scan = _run_scan(args)
    report = build_report(scan, "dry-run", data_dir)
    candidate = build_candidate_manifest(scan, data_dir)
    quarantine_doc = build_quarantine_document(scan)
    write_json(out_dir / "dry-run-report.json", report)
    write_json(out_dir / "candidate-manifest.json", candidate)
    write_json(out_dir / "quarantine.json", quarantine_doc)
    summary = render_summary(report, "dry-run")
    write_text(out_dir / "dry-run-summary.txt", summary)
    sys.stdout.write(summary)
    if args.strict and not report["reconciliation"]["strict_ok"]:
        return 1
    return 0 if report["reconciliation"]["ok"] else 1


def cmd_reconcile(args: argparse.Namespace) -> int:
    data_dir = Path(args.data_dir)
    out_dir = Path(args.out_dir)
    if not data_dir.is_dir():
        raise MigrationError(f"data directory does not exist or is not a directory: {data_dir}")
    extra: frozenset[str] = frozenset()
    reject: frozenset[str] = frozenset()
    if args.allowlist:
        extra = load_name_list(Path(args.allowlist), "--allowlist")
    if args.reject:
        reject = load_name_list(Path(args.reject), "--reject")
    out_r = ensure_out_dir(out_dir, data_dir)
    prior_path: Path | None = None
    if args.report:
        prior_path = Path(args.report)
    else:
        candidate_default = out_r / "dry-run-report.json"
        if candidate_default.is_file():
            prior_path = candidate_default
    prior_report: dict[str, Any] | None = None
    if prior_path is not None:
        if not prior_path.is_file():
            raise MigrationError(f"prior report not found: {prior_path}")
        try:
            prior_report = json.loads(prior_path.read_text(encoding="utf-8"))
        except Exception as e:
            raise MigrationError(f"prior report is not valid JSON: {e}") from None
    scan = scan_data(data_dir, extra, reject)
    report = build_report(scan, "reconcile", data_dir, prior_report=prior_report)
    write_json(out_r / "reconcile-report.json", report)
    summary = render_summary(report, "reconcile")
    write_text(out_r / "reconcile-summary.txt", summary)
    sys.stdout.write(summary)
    if args.strict and not report["reconciliation"]["strict_ok"]:
        return 1
    return 0 if report["reconciliation"]["ok"] else 1


def cmd_inspect(args: argparse.Namespace) -> int:
    data_dir = Path(args.data_dir)
    if not data_dir.is_dir():
        raise MigrationError(f"data directory does not exist or is not a directory: {data_dir}")
    extra: frozenset[str] = frozenset()
    reject: frozenset[str] = frozenset()
    if args.allowlist:
        extra = load_name_list(Path(args.allowlist), "--allowlist")
    if args.reject:
        reject = load_name_list(Path(args.reject), "--reject")
    scan = scan_data(data_dir, extra, reject)
    if args.name:
        match = next((e for e in scan["entries"] if e["path"] == args.name), None)
        if match is None:
            raise MigrationError(f"file not found in inventory: {args.name}")
        account = next(
            (a for a in scan["accounts"] if a["account_key"] == match.get("account_token")),
            None,
        )
        out = {"entry": match, "account": account}
        if match.get("account_token"):
            out["account_quarantine"] = [
                r
                for r in scan["quarantine"]
                if r.get("account_token") == match.get("account_token")
            ]
        sys.stdout.write(json.dumps(out, sort_keys=True, indent=2, ensure_ascii=False) + "\n")
        return 0
    if args.account:
        account = next((a for a in scan["accounts"] if a["account_key"] == args.account), None)
        if account is None:
            raise MigrationError(f"account not found in inventory: {args.account}")
        out = {
            "account": account,
            "quarantine": [r for r in scan["quarantine"] if r.get("account_token") == args.account],
        }
        sys.stdout.write(json.dumps(out, sort_keys=True, indent=2, ensure_ascii=False) + "\n")
        return 0
    raise MigrationError("inspect requires --name <relative path> or --account <token>")


def cmd_build_envelopes(args: argparse.Namespace) -> int:
    import g3_envelope

    return g3_envelope.cli_build_envelopes(args)


def cmd_plan_import(args: argparse.Namespace) -> int:
    import g3_envelope

    return g3_envelope.cli_plan_import(args)


def cmd_reconcile_state(args: argparse.Namespace) -> int:
    import g3_envelope

    return g3_envelope.cli_reconcile_state(args)


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(
        description=(
            "Non-destructive legacy migration inventory, dry-run, G3 envelope "
            "building, import planning and reconciliation foundation (read-only "
            "source access; never imports into a database)."
        )
    )
    sub = ap.add_subparsers(dest="command", required=True)

    def add_common(p: argparse.ArgumentParser) -> None:
        p.add_argument(
            "--data-dir",
            default=str(DEFAULT_DATA_DIR),
            help=f"legacy data directory (read-only; default: {DEFAULT_DATA_DIR})",
        )
        p.add_argument(
            "--out-dir",
            default=None,
            help="explicit output directory outside the data directory (required for inventory/dry-run/reconcile)",
        )
        p.add_argument(
            "--allowlist",
            default=None,
            help="optional JSON file with extra authored-dataset filenames",
        )
        p.add_argument(
            "--reject",
            default=None,
            help="optional JSON file with filenames forced to unknown/rejected",
        )
        p.add_argument(
            "--strict",
            action="store_true",
            help="exit nonzero when any blocking quarantine record remains",
        )

    p_inv = sub.add_parser("inventory", help="inventory, classify, hash and parse without import")
    add_common(p_inv)
    p_inv.set_defaults(func=cmd_inventory)

    p_dry = sub.add_parser("dry-run", help="inventory + candidate manifest + quarantine + reconciliation")
    add_common(p_dry)
    p_dry.set_defaults(func=cmd_dry_run)

    p_rec = sub.add_parser("reconcile", help="re-scan and reconcile coverage/hashes/accounts")
    add_common(p_rec)
    p_rec.add_argument(
        "--report",
        default=None,
        help="prior dry-run/inventory report JSON to compare hashes against (default: <out-dir>/dry-run-report.json if present)",
    )
    p_rec.set_defaults(func=cmd_reconcile)

    p_ins = sub.add_parser("inspect", help="read-only inspection of one file or account")
    add_common(p_ins)
    p_ins.add_argument("--name", default=None, help="relative path of an inventory entry")
    p_ins.add_argument("--account", default=None, help="account token")
    p_ins.set_defaults(func=cmd_inspect)

    p_env = sub.add_parser(
        "build-envelopes",
        help="G3: build per-account schema_version 1 runtime envelopes + manifest",
    )
    add_common(p_env)
    p_env.add_argument(
        "--account-map",
        default=None,
        help="optional JSON mapping account_key -> account UUID string (or null)",
    )
    p_env.set_defaults(func=cmd_build_envelopes)

    p_plan = sub.add_parser(
        "plan-import",
        help="G3: dry-run import plan listing tinsley-db g3-import-state commands",
    )
    add_common(p_plan)
    p_plan.add_argument("--manifest", required=True, help="G3 envelope manifest.json path")
    p_plan.add_argument(
        "--account-map",
        default=None,
        help="optional JSON mapping account_key -> account UUID string (overrides manifest mapping)",
    )
    p_plan.set_defaults(func=cmd_plan_import)

    p_rs = sub.add_parser(
        "reconcile-state",
        help="G3: reconcile envelope files against a destination state file/dir/DB export",
    )
    add_common(p_rs)
    p_rs.add_argument("--manifest", required=True, help="G3 envelope manifest.json path")
    p_rs.add_argument("--state-file", default=None, help="destination state/export JSON file")
    p_rs.add_argument("--state-dir", default=None, help="destination per-account state directory")
    p_rs.add_argument("--db-url", default=None, help="optional PostgreSQL URL for read-only psql export (never printed)")
    p_rs.add_argument("--db-query-file", default=None, help="optional read-only SELECT/WITH SQL file for --db-url")
    p_rs.add_argument("--account", default=None, help="account key for a single-envelope --state-file")
    p_rs.set_defaults(func=cmd_reconcile_state)
    return ap


def main(argv: list[str] | None = None) -> int:
    ap = build_parser()
    args = ap.parse_args(argv)
    if args.command in (
        "inventory",
        "dry-run",
        "reconcile",
        "build-envelopes",
        "plan-import",
    ) and not args.out_dir:
        ap.error("--out-dir is required for inventory, dry-run, reconcile, build-envelopes and plan-import")
    try:
        return int(args.func(args))
    except MigrationError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())

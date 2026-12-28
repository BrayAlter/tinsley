#!/usr/bin/env python3
"""G3 transactional gameplay persistence: legacy -> runtime envelope tooling.

Phase III G3 extension of the legacy migration foundation.  The module is
read-only with respect to legacy source data and never connects to a database
unless the optional read-only ``reconcile-state --db-url`` engine is used.
It produces the runtime state envelope (schema_version 1) fixed by
``docs/architecture/PHASE-III-G3-PERSISTENCE-CONTRACT.md`` from classified
legacy account files, plus migration planning and file/DB-export
reconciliation.

Safety properties:

* legacy files are opened read-only and their SHA-256 is verified against the
  G2 inventory before parsing; a changed/unreadable source is quarantined;
* outputs are written only under an explicit --out-dir outside --data-dir;
* no credential, password, token or enrollment secret is created or written;
* parsing is fail-closed: ambiguous/malformed/unsupported records quarantine
  and the account is excluded from envelope writing and import plans;
* protected accounts and unowned empty-token records are never written as
  envelopes and never appear in import plans;
* the tool never executes tinsley-db or imports into a database.
"""
from __future__ import annotations

import hashlib
import json
import re
import shlex
import shutil
import subprocess
import uuid
from pathlib import Path
from typing import Any

import legacy_migrate as lm

G3_ENVELOPE_SCHEMA_VERSION = 1
G3_TRANSFORMATION_VERSION = "g3-envelope-v1"
G3_MANIFEST_SCHEMA = "legacy-g3-envelope-manifest-v1"
G3_PLAN_SCHEMA = "legacy-g3-import-plan-v1"
G3_RECONCILE_SCHEMA = "legacy-g3-reconcile-report-v1"
G3_TOOL = "tools/migration/g3_envelope.py"
ACCOUNT_UUID_PLACEHOLDER = "<ACCOUNT_UUID_REQUIRED>"

MAX_U32 = lm.MAX_U32
MAX_U64 = lm.MAX_U64
OWNED_INST_ID_BASE = 7_362_406_472_674_000_000

DOCUMENT_KEYS = (
    "unlock_read",
    "collect",
    "interact",
    "npc_interact",
    "guide",
    "world",
    "events",
    "newbie",
    "acttask",
    "affinity_quest",
    "story_letters",
)

DOCUMENT_DEFAULTS: dict[str, Any] = {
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

# Extra blocking quarantine classes used only by the G3 transformation.
G3_EXTRA_BLOCKING_CLASSES = frozenset(
    {
        "ambiguous_legacy_mapping",
        "protected_account_hold",
        "source_changed_during_read",
        "envelope_validation_failed",
    }
)

TRANSFORMATION_REGISTRY: dict[str, dict[str, str]] = {
    "prog": {
        "id": "g3-prog-v1",
        "source": "prog_<account>.json",
        "description": "verbatim progression::State legacy JSON object (unknown keys preserved)",
    },
    "progress": {
        "id": "g3-progress-v1",
        "source": "progress_<account>.json",
        "description": "fixed Progress fields; missing optional task/items default to null/[] with variant tags",
    },
    "progress_chars": {
        "id": "g3-roster-v1",
        "source": "progress_<account>_chars.json",
        "description": "ordered unique positive character id roster",
    },
    "progress_team": {
        "id": "g3-team-v1",
        "source": "progress_<account>_team.json",
        "description": "slot + ordered members [instance_id,char_id,gems]; legacy 2-element rows add empty gems; instance ids preserved verbatim",
    },
    "progress_mails": {
        "id": "g3-mail-fallback-v1",
        "source": "progress_<account>_mails.json",
        "description": "legacy claimed-mail fallback list or mail object",
    },
    "mail": {
        "id": "g3-mail-v1",
        "source": "mail_<account>.json",
        "description": "claimed/deleted/delivered/read arrays; missing read defaults [] with variant tag",
    },
    "ach": {
        "id": "g3-achievements-v1",
        "source": "ach_<account>.json",
        "description": "progress/completed/claimed/claimed_groups/finish_time; missing legacy groups/times default empty with tags",
    },
    "chars": {
        "id": "g3-chars-v1",
        "source": "chars_<account>.json",
        "description": "instance id -> [level,exp] map; legacy character-id list maps to canonical owned instances at [1,0]",
    },
    "wallet": {
        "id": "g3-wallet-v1",
        "source": "wallet_<account>.json",
        "description": "legacy scalar currency-1 mirror from {money:N} or scalar u64",
    },
}
for _doc in DOCUMENT_KEYS:
    TRANSFORMATION_REGISTRY[_doc] = {
        "id": f"g3-document-{_doc}-v1",
        "source": f"{_doc}_<account>.json",
        "description": f"named helper document '{_doc}'",
    }
TRANSFORMATION_REGISTRY["events"]["description"] = (
    "named helper document 'events': legacy login day counter projected to "
    "integer login_days; legacy {day,login_days} object preserved in manifest provenance"
)

_TOP_LEVEL_KEYS = frozenset(
    {
        "schema_version",
        "progress",
        "progression",
        "achievements",
        "mail_state",
        "roster",
        "team",
        "chars",
        "wallet",
        "documents",
    }
)
_PROGRESS_KEYS = frozenset(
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
_TASK_KEYS = frozenset({"task_id", "task_type", "step_idx", "progress", "finished"})
_ACH_KEYS = frozenset({"progress", "completed", "claimed", "claimed_groups", "finish_time"})
_MAIL_KEYS = frozenset({"claimed", "deleted", "delivered", "read"})
_TEAM_KEYS = frozenset({"slot", "members"})
_UUID_RE = re.compile(
    r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"
)
_FORBIDDEN_SQL_RE = re.compile(
    r"\b(insert|update|delete|drop|alter|create|truncate|grant|revoke|copy|vacuum|"
    r"analyze|call|do|execute|merge|lock|set|reset|begin|commit|rollback|savepoint|"
    r"prepare|listen|notify|pg_sleep)\b",
    re.IGNORECASE,
)


class EnvelopeError(lm.MigrationError):
    """Operational error in G3 envelope tooling (never contains secrets)."""


# ---------------------------------------------------------------------------
# Canonical JSON, hashes and small validators
# ---------------------------------------------------------------------------


def canonical_json_text(obj: Any) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False)


def canonical_envelope_bytes(envelope: dict[str, Any]) -> bytes:
    return canonical_json_text(envelope).encode("utf-8")


def envelope_sha256(envelope: dict[str, Any]) -> str:
    return hashlib.sha256(canonical_envelope_bytes(envelope)).hexdigest()


def sha256_bytes(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def _is_uint(value: Any, maxv: int = MAX_U64) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and 0 <= value <= maxv


def _copy_json(value: Any) -> Any:
    return json.loads(json.dumps(value))


def is_blocking_class(qclass: str) -> bool:
    return lm.is_blocking_class(qclass) or qclass in G3_EXTRA_BLOCKING_CLASSES


class TransformAccumulator:
    def __init__(self) -> None:
        self.tags: list[str] = []
        self.quarantine: list[dict[str, Any]] = []
        self.observations: list[dict[str, Any]] = []
        self.preserved_extra: dict[str, Any] = {}

    def tag(self, *names: str) -> None:
        for name in names:
            if name and name not in self.tags:
                self.tags.append(name)

    def q(
        self,
        qclass: str,
        reason: str,
        *,
        file: str | None = None,
        sha: str | None = None,
        family: str | None = None,
    ) -> None:
        rec = {
            "class": qclass,
            "reason": lm.safe_reason(reason),
            "file": file or "",
            "family": family or "",
            "sha256": sha,
            "blocking": True,
        }
        if rec not in self.quarantine:
            self.quarantine.append(rec)

    def observe(self, kind: str, **details: Any) -> None:
        item = {"kind": kind, **details}
        if item not in self.observations:
            self.observations.append(item)

    def has_blocking(self) -> bool:
        return any(is_blocking_class(q["class"]) for q in self.quarantine)


def _q_and_none(acc: TransformAccumulator, qclass: str, reason: str, fi: dict[str, Any], family: str) -> None:
    acc.q(qclass, reason, file=fi.get("path"), sha=fi.get("sha256"), family=family)


def _unique_uint_list(
    value: Any,
    acc: TransformAccumulator,
    fi: dict[str, Any],
    family: str,
    *,
    field: str,
    minv: int = 0,
    maxv: int = MAX_U64,
) -> list[int] | None:
    if not isinstance(value, list):
        _q_and_none(acc, "malformed_field", f"field {field!r} must be a JSON array", fi, family)
        return None
    out: list[int] = []
    seen: set[int] = set()
    for idx, item in enumerate(value):
        if not _is_uint(item, maxv) or item < minv:
            _q_and_none(
                acc,
                "numeric_domain",
                f"field {field!r}[{idx}] must be an integer in {minv}..{maxv}",
                fi,
                family,
            )
            return None
        if item in seen:
            _q_and_none(
                acc,
                "duplicate_value_in_field",
                f"field {field!r} contains duplicate id {item}",
                fi,
                family,
            )
            return None
        seen.add(item)
        out.append(item)
    return out


def _required_uint(
    obj: dict[str, Any],
    field: str,
    acc: TransformAccumulator,
    fi: dict[str, Any],
    family: str,
    *,
    maxv: int = MAX_U64,
    minv: int = 0,
) -> int | None:
    if field not in obj:
        _q_and_none(acc, "missing_required_field", f"required field {field!r} is missing", fi, family)
        return None
    value = obj[field]
    if not _is_uint(value, maxv) or value < minv:
        _q_and_none(
            acc,
            "numeric_domain",
            f"field {field!r} must be an integer in {minv}..{maxv}",
            fi,
            family,
        )
        return None
    return value


def _required_str(obj: dict[str, Any], field: str, acc: TransformAccumulator, fi: dict[str, Any], family: str) -> str | None:
    if field not in obj:
        _q_and_none(acc, "missing_required_field", f"required field {field!r} is missing", fi, family)
        return None
    if not isinstance(obj[field], str):
        _q_and_none(acc, "malformed_field", f"field {field!r} must be a string", fi, family)
        return None
    return obj[field]


def _required_bool(obj: dict[str, Any], field: str, acc: TransformAccumulator, fi: dict[str, Any], family: str) -> bool | None:
    if field not in obj:
        _q_and_none(acc, "missing_required_field", f"required field {field!r} is missing", fi, family)
        return None
    if not isinstance(obj[field], bool):
        _q_and_none(acc, "malformed_field", f"field {field!r} must be a boolean", fi, family)
        return None
    return obj[field]


def _record_unknown(obj: dict[str, Any], known: frozenset[str], acc: TransformAccumulator, fi: dict[str, Any], family: str, where: str = "") -> None:
    unknown = sorted(set(obj.keys()) - known)
    if unknown:
        label = f"{where}.unknown_keys" if where else "unknown_keys"
        acc.preserved_extra[label] = unknown
        acc.tag("unknown_document_keys")


def _read_source(data_dir: Path, fi: dict[str, Any], acc: TransformAccumulator, family: str) -> Any | None:
    rel = fi["path"]
    path = data_dir.joinpath(*rel.split("/"))
    try:
        raw = path.read_bytes()
    except OSError as e:
        _q_and_none(acc, "invalid_json", f"file could not be read: {e}", fi, family)
        return None
    digest = hashlib.sha256(raw).hexdigest()
    if digest != fi.get("sha256"):
        _q_and_none(
            acc,
            "source_changed_during_read",
            f"source sha256 changed during read: recorded {fi.get('sha256')} got {digest}",
            fi,
            family,
        )
        return None
    try:
        return lm.strict_json_loads(raw)
    except lm.JsonDocumentError as e:
        _q_and_none(acc, e.qclass, e.reason, fi, family)
        return None


# ---------------------------------------------------------------------------
# Per-family transformations
# ---------------------------------------------------------------------------


def _transform_progress(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> dict[str, Any] | None:
    family = "progress"
    if not isinstance(v, dict):
        _q_and_none(acc, "wrong_top_level_type", "progress must be a JSON object", fi, family)
        return None
    role_id = _required_uint(v, "role_id", acc, fi, family)
    gender = _required_uint(v, "gender", acc, fi, family)
    map_id = _required_uint(v, "map_id", acc, fi, family)
    role_name = _required_str(v, "role_name", acc, fi, family)
    second = _required_str(v, "second_role_name", acc, fi, family)
    named = _required_bool(v, "named", acc, fi, family)
    if role_id is not None and fi.get("_stored_role_id") is not None:
        if role_id != fi["_stored_role_id"]:
            acc.observe("progress_stored_role_id_differs_from_formula", stored=role_id, expected=fi["_stored_role_id"])
    _record_unknown(v, _PROGRESS_KEYS, acc, fi, family)

    if "task" not in v:
        task: dict[str, Any] | None = None
        acc.tag("progress_missing_task", "progress_defaulted_task")
    elif v["task"] is None:
        task = None
    else:
        raw_task = v["task"]
        if not isinstance(raw_task, dict):
            _q_and_none(acc, "malformed_field", "field 'task' must be an object or null", fi, family)
            return None
        t_id = _required_uint(raw_task, "task_id", acc, fi, family, maxv=MAX_U32, minv=1)
        t_type = _required_uint(raw_task, "task_type", acc, fi, family, maxv=MAX_U32)
        step = _required_uint(raw_task, "step_idx", acc, fi, family)
        task = {
            "task_id": t_id,
            "task_type": t_type,
            "step_idx": step,
            "progress": [],
            "finished": [],
        }
        for tfield in ("progress", "finished"):
            if tfield not in raw_task:
                acc.tag(f"progress_task_defaulted_{tfield}")
            else:
                pairs = raw_task[tfield]
                if not isinstance(pairs, list):
                    _q_and_none(acc, "malformed_field", f"task field {tfield!r} must be a JSON array", fi, family)
                    return None
                norm_pairs: list[list[int]] = []
                for idx, pair in enumerate(pairs):
                    if (
                        not isinstance(pair, list)
                        or len(pair) != 2
                        or not all(_is_uint(x) for x in pair)
                    ):
                        _q_and_none(
                            acc,
                            "numeric_domain",
                            f"task field {tfield!r}[{idx}] must be a two-element unsigned integer pair",
                            fi,
                            family,
                        )
                        return None
                    norm_pairs.append([pair[0], pair[1]])
                task[tfield] = norm_pairs
        _record_unknown(raw_task, _TASK_KEYS, acc, fi, family, where="task")

    if "items" not in v:
        items: list[list[int]] = []
        acc.tag("progress_missing_items", "progress_defaulted_items")
    else:
        raw_items = v["items"]
        if not isinstance(raw_items, list):
            _q_and_none(acc, "malformed_field", "field 'items' must be a JSON array", fi, family)
            return None
        items = []
        seen_items: set[int] = set()
        for idx, pair in enumerate(raw_items):
            if (
                not isinstance(pair, list)
                or len(pair) != 2
                or not _is_uint(pair[0], MAX_U32)
                or not _is_uint(pair[1], MAX_U32)
            ):
                _q_and_none(
                    acc,
                    "numeric_domain",
                    f"field 'items'[{idx}] must be [item_id, count] unsigned u32 pair",
                    fi,
                    family,
                )
                return None
            if pair[0] <= 0 or pair[1] <= 0:
                _q_and_none(
                    acc,
                    "numeric_domain",
                    f"field 'items'[{idx}] requires positive item_id and count",
                    fi,
                    family,
                )
                return None
            if pair[0] in seen_items:
                _q_and_none(
                    acc,
                    "duplicate_value_in_field",
                    f"field 'items' contains duplicate item id {pair[0]}",
                    fi,
                    family,
                )
                return None
            seen_items.add(pair[0])
            items.append([pair[0], pair[1]])

    if acc.has_blocking():
        return None
    return {
        "role_id": role_id,
        "gender": gender,
        "role_name": role_name,
        "second_role_name": second,
        "named": named,
        "map_id": map_id,
        "task": task,
        "items": items,
    }


def _transform_prog(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> dict[str, Any] | None:
    family = "prog"
    if not isinstance(v, dict):
        _q_and_none(acc, "wrong_top_level_type", "prog must be a JSON object", fi, family)
        return None
    # Preserve the legacy progression::State object verbatim (including
    # unknown keys and existing numeric domains such as buff left_time=-1).
    wallet = v.get("wallet")
    if wallet is not None:
        if not isinstance(wallet, dict):
            _q_and_none(acc, "malformed_field", "field 'wallet' must be a JSON object", fi, family)
            return None
        for key, val in wallet.items():
            if not isinstance(key, str) or not _is_uint(val):
                _q_and_none(acc, "numeric_domain", "wallet values must be unsigned integers", fi, family)
                return None
    chars = v.get("chars")
    if chars is not None:
        if not isinstance(chars, dict):
            _q_and_none(acc, "malformed_field", "field 'chars' must be a JSON object", fi, family)
            return None
        for key, val in chars.items():
            if not isinstance(key, str) or not isinstance(val, dict):
                _q_and_none(acc, "malformed_field", "progression chars entries must map instance id strings to objects", fi, family)
                return None
    if acc.has_blocking():
        return None
    return _copy_json(v)


def _transform_achievements(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> dict[str, Any] | None:
    family = "ach"
    if not isinstance(v, dict):
        _q_and_none(acc, "wrong_top_level_type", "ach must be a JSON object", fi, family)
        return None
    claimed = _unique_uint_list(v.get("claimed"), acc, fi, family, field="claimed", maxv=MAX_U32)
    completed = _unique_uint_list(v.get("completed"), acc, fi, family, field="completed", maxv=MAX_U32)

    progress_raw = v.get("progress")
    if not isinstance(progress_raw, dict):
        _q_and_none(acc, "malformed_field", "field 'progress' must be a JSON object", fi, family)
        return None
    progress: dict[str, int] = {}
    seen_progress: set[str] = set()
    for key, val in progress_raw.items():
        if not isinstance(key, str) or not key.isdigit() or not _is_uint(int(key), MAX_U32):
            _q_and_none(acc, "malformed_field", f"achievement progress key {key!r} must be a decimal u32 id", fi, family)
            return None
        norm_key = str(int(key))
        if norm_key in seen_progress:
            _q_and_none(acc, "duplicate_value_in_field", f"achievement progress duplicate id {norm_key}", fi, family)
            return None
        seen_progress.add(norm_key)
        if not _is_uint(val, MAX_U32):
            _q_and_none(acc, "numeric_domain", f"achievement progress value for {key!r} must be an unsigned u32", fi, family)
            return None
        progress[norm_key] = val

    if "claimed_groups" not in v:
        claimed_groups: list[int] = []
        acc.tag("ach_missing_claimed_groups", "ach_defaulted_claimed_groups")
    else:
        raw_groups = v["claimed_groups"]
        if isinstance(raw_groups, dict):
            _q_and_none(
                acc,
                "ambiguous_legacy_mapping",
                "claimed_groups is a JSON object; envelope schema requires a list and mapping is ambiguous",
                fi,
                family,
            )
            return None
        claimed_groups = _unique_uint_list(raw_groups, acc, fi, family, field="claimed_groups", maxv=MAX_U32)
        if claimed_groups is None:
            return None

    if "finish_time" not in v:
        finish_time: dict[str, int] = {}
        acc.tag("ach_missing_finish_time", "ach_defaulted_finish_time")
    else:
        raw_ft = v["finish_time"]
        if not isinstance(raw_ft, dict):
            _q_and_none(acc, "malformed_field", "field 'finish_time' must be a JSON object", fi, family)
            return None
        finish_time = {}
        seen_ft: set[str] = set()
        for key, val in raw_ft.items():
            if not isinstance(key, str) or not key.isdigit() or not _is_uint(int(key), MAX_U32):
                _q_and_none(acc, "malformed_field", f"finish_time key {key!r} must be a decimal u32 id", fi, family)
                return None
            norm_key = str(int(key))
            if norm_key in seen_ft:
                _q_and_none(acc, "duplicate_value_in_field", f"finish_time duplicate id {norm_key}", fi, family)
                return None
            seen_ft.add(norm_key)
            if not _is_uint(val, MAX_U64):
                _q_and_none(acc, "numeric_domain", f"finish_time value for {key!r} must be an unsigned integer", fi, family)
                return None
            finish_time[norm_key] = val

    _record_unknown(v, _ACH_KEYS, acc, fi, family)
    if acc.has_blocking():
        return None
    return {
        "progress": progress,
        "completed": completed or [],
        "claimed": claimed or [],
        "claimed_groups": claimed_groups,
        "finish_time": finish_time,
    }


def _parse_mail_object(v: Any, acc: TransformAccumulator, fi: dict[str, Any], family: str) -> dict[str, Any] | None:
    if not isinstance(v, dict):
        _q_and_none(acc, "wrong_top_level_type", f"{family} must be a JSON object", fi, family)
        return None
    claimed = _unique_uint_list(v.get("claimed"), acc, fi, family, field="claimed")
    deleted = _unique_uint_list(v.get("deleted"), acc, fi, family, field="deleted")
    delivered = _unique_uint_list(v.get("delivered"), acc, fi, family, field="delivered")
    if "read" not in v:
        read: list[int] = []
        acc.tag("mail_missing_read")
    else:
        read = _unique_uint_list(v.get("read"), acc, fi, family, field="read")
        if read is None:
            return None
    _record_unknown(v, _MAIL_KEYS, acc, fi, family)
    if acc.has_blocking():
        return None
    return {
        "claimed": claimed or [],
        "deleted": deleted or [],
        "delivered": delivered or [],
        "read": read,
    }


def _empty_mail_state() -> dict[str, list[int]]:
    return {"claimed": [], "deleted": [], "delivered": [], "read": []}


def _transform_mail_state(
    mail_v: Any | None,
    side_v: Any | None,
    acc: TransformAccumulator,
    mail_fi: dict[str, Any] | None,
    side_fi: dict[str, Any] | None,
) -> tuple[dict[str, Any] | None, str]:
    """Return (mail_state, side_role)."""
    base: dict[str, Any] | None = None
    side_role = "primary"
    if mail_v is not None and mail_fi is not None:
        base = _parse_mail_object(mail_v, acc, mail_fi, "mail")
        if base is None:
            return None, side_role
    else:
        base = _empty_mail_state()

    if side_v is None or side_fi is None:
        return base, side_role

    if isinstance(side_v, list):
        side_claimed = _unique_uint_list(side_v, acc, side_fi, "progress_mails", field="progress_mails")
        if side_claimed is None:
            return None, "fallback"
        if not base["claimed"]:
            if side_claimed:
                base["claimed"] = side_claimed
                acc.tag("mail_claimed_from_progress_mails")
                side_role = "fallback"
            else:
                side_role = "provenance"
        elif side_claimed == base["claimed"]:
            acc.tag("mail_side_file_matches")
            side_role = "provenance"
        elif side_claimed:
            acc.q(
                "ambiguous_legacy_mapping",
                "mail claimed ids differ between mail_<account>.json and progress_<account>_mails.json",
                file=side_fi.get("path"),
                sha=side_fi.get("sha256"),
                family="progress_mails",
            )
            return None, "conflict"
        else:
            side_role = "shadowed_provenance"
            acc.tag("mail_side_file_empty_ignored")
    elif isinstance(side_v, dict):
        side_state = _parse_mail_object(side_v, acc, side_fi, "progress_mails")
        if side_state is None:
            return None, "fallback"
        if side_state == base:
            acc.tag("mail_side_file_matches")
            side_role = "provenance"
        elif mail_v is None or base == _empty_mail_state():
            base = side_state
            acc.tag("mail_state_from_progress_mails_object")
            side_role = "fallback"
        elif any(side_state[k] for k in side_state):
            acc.q(
                "ambiguous_legacy_mapping",
                "progress_<account>_mails.json object conflicts with mail_<account>.json",
                file=side_fi.get("path"),
                sha=side_fi.get("sha256"),
                family="progress_mails",
            )
            return None, "conflict"
        else:
            side_role = "shadowed_provenance"
            acc.tag("mail_side_file_empty_ignored")
    else:
        acc.q(
            "wrong_top_level_type",
            "progress mails fallback must be a JSON array or mail object",
            file=side_fi.get("path"),
            sha=side_fi.get("sha256"),
            family="progress_mails",
        )
        return None, side_role

    if acc.has_blocking():
        return None, side_role
    return base, side_role


def _transform_roster(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> list[int] | None:
    return _unique_uint_list(
        v,
        acc,
        fi,
        "progress_chars",
        field="roster",
        minv=1,
        maxv=MAX_U32,
    )


def _transform_team(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> dict[str, Any] | None:
    family = "progress_team"
    if not isinstance(v, dict):
        _q_and_none(acc, "wrong_top_level_type", "progress team must be a JSON object", fi, family)
        return None
    slot = _required_uint(v, "slot", acc, fi, family, maxv=MAX_U32)
    if "members" not in v:
        _q_and_none(acc, "missing_required_field", "required field 'members' is missing", fi, family)
        return None
    members_raw = v["members"]
    if not isinstance(members_raw, list):
        _q_and_none(acc, "malformed_field", "field 'members' must be a JSON array", fi, family)
        return None
    members: list[list[Any]] = []
    seen_inst: set[int] = set()
    inst_lengths: set[int] = set()
    defaulted_gems = False
    for idx, member in enumerate(members_raw):
        if not isinstance(member, list) or len(member) not in (2, 3):
            _q_and_none(
                acc,
                "malformed_field",
                f"field 'members'[{idx}] must be [instance_id, char_id] or [instance_id, char_id, gems]",
                fi,
                family,
            )
            return None
        inst, char = member[0], member[1]
        if not _is_uint(inst, MAX_U64) or inst <= 0 or not _is_uint(char, MAX_U32) or char <= 0:
            _q_and_none(
                acc,
                "numeric_domain",
                f"field 'members'[{idx}] instance_id/char_id must be positive unsigned integers",
                fi,
                family,
            )
            return None
        if inst in seen_inst:
            _q_and_none(acc, "duplicate_value_in_field", f"team members contain duplicate instance id {inst}", fi, family)
            return None
        seen_inst.add(inst)
        inst_lengths.add(len(str(inst)))
        if len(member) == 2:
            gems: list[list[int]] = []
            defaulted_gems = True
        else:
            raw_gems = member[2]
            if not isinstance(raw_gems, list):
                _q_and_none(acc, "malformed_field", f"field 'members'[{idx}][2] gems must be a JSON array", fi, family)
                return None
            gems = []
            seen_slots: set[int] = set()
            for gidx, gem in enumerate(raw_gems):
                if (
                    not isinstance(gem, list)
                    or len(gem) != 3
                    or not _is_uint(gem[0], MAX_U32)
                    or not _is_uint(gem[1], MAX_U32)
                    or not _is_uint(gem[2])
                ):
                    _q_and_none(
                        acc,
                        "malformed_field",
                        f"field 'members'[{idx}][2][{gidx}] must be [slot, item_id, state]",
                        fi,
                        family,
                    )
                    return None
                if gem[0] <= 0 or gem[1] <= 0 or gem[2] not in (1, 2):
                    _q_and_none(
                        acc,
                        "numeric_domain",
                        f"field 'members'[{idx}][2][{gidx}] requires positive slot/item and state 1 or 2",
                        fi,
                        family,
                    )
                    return None
                if gem[0] in seen_slots:
                    _q_and_none(
                        acc,
                        "duplicate_value_in_field",
                        f"field 'members'[{idx}] gems contain duplicate slot {gem[0]}",
                        fi,
                        family,
                    )
                    return None
                seen_slots.add(gem[0])
                gems.append([gem[0], gem[1], gem[2]])
        members.append([inst, char, gems])

    if defaulted_gems:
        acc.tag("team_members_gems_defaulted_empty")
    lengths = sorted(inst_lengths)
    if not lengths:
        acc.tag("team_members_empty")
    elif lengths == [17]:
        acc.tag("team_instance_ids_17_digit")
    elif lengths == [19]:
        acc.tag("team_instance_ids_canonical")
    elif 17 in lengths and 19 in lengths:
        acc.tag("team_instance_ids_17_digit", "team_instance_ids_canonical", "team_instance_ids_mixed")
    else:
        acc.tag("team_instance_ids_other")
    _record_unknown(v, _TEAM_KEYS, acc, fi, family)
    if acc.has_blocking():
        return None
    return {"slot": slot, "members": members}


def _transform_chars(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> dict[str, list[int]] | None:
    family = "chars"
    if isinstance(v, dict):
        out: dict[str, list[int]] = {}
        seen_keys: set[str] = set()
        for key, val in v.items():
            if not isinstance(key, str) or not key.isdigit() or not _is_uint(int(key), MAX_U64) or int(key) <= 0:
                _q_and_none(acc, "malformed_field", f"chars map key {key!r} must be a positive decimal instance id", fi, family)
                return None
            norm = str(int(key))
            if norm in seen_keys:
                _q_and_none(acc, "duplicate_value_in_field", f"chars map contains duplicate instance id {norm}", fi, family)
                return None
            seen_keys.add(norm)
            if (
                not isinstance(val, list)
                or len(val) != 2
                or not _is_uint(val[0], MAX_U32)
                or not _is_uint(val[1], MAX_U32)
            ):
                _q_and_none(
                    acc,
                    "malformed_field",
                    f"chars map value for {key!r} must be [level, exp] unsigned integers",
                    fi,
                    family,
                )
                return None
            if val[0] < 1:
                _q_and_none(acc, "numeric_domain", f"chars level for {key!r} must be >= 1", fi, family)
                return None
            out[norm] = [val[0], val[1]]
        return out
    if isinstance(v, list):
        cids = _unique_uint_list(v, acc, fi, family, field="chars_list", minv=1, maxv=MAX_U32)
        if cids is None:
            return None
        acc.tag("chars_list_form_normalized")
        acc.preserved_extra["chars_legacy_list"] = list(cids)
        out = {}
        for cid in cids:
            inst = OWNED_INST_ID_BASE + cid
            key = str(inst)
            if key in out:
                _q_and_none(acc, "duplicate_value_in_field", f"chars list maps duplicate instance id {inst}", fi, family)
                return None
            out[key] = [1, 0]
        return out
    _q_and_none(acc, "wrong_top_level_type", "chars must be a JSON object or array", fi, family)
    return None


def _transform_wallet(v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> int | None:
    family = "wallet"
    if isinstance(v, dict):
        if "money" not in v:
            _q_and_none(acc, "missing_required_field", "required field 'money' is missing", fi, family)
            return None
        money = v["money"]
        if not _is_uint(money, MAX_U64):
            _q_and_none(acc, "numeric_domain", "wallet money must be an unsigned u64", fi, family)
            return None
        _record_unknown(v, frozenset({"money"}), acc, fi, family)
        return money
    if _is_uint(v, MAX_U64):
        acc.tag("wallet_scalar_form")
        return v
    _q_and_none(acc, "wrong_top_level_type", "wallet must be a JSON object with money or a scalar u64", fi, family)
    return None


def _check_id_uniqueness_in_items(v: dict[str, Any], id_key: str, label: str, acc: TransformAccumulator, fi: dict[str, Any]) -> bool:
    items = v.get("items")
    if not isinstance(items, list):
        return True
    seen: set[int] = set()
    for idx, item in enumerate(items):
        if not isinstance(item, dict) or id_key not in item:
            continue
        val = item[id_key]
        if not _is_uint(val):
            _q_and_none(acc, "numeric_domain", f"{label} items[{idx}].{id_key} must be an unsigned integer", fi, label)
            return False
        if val in seen:
            _q_and_none(acc, "duplicate_value_in_field", f"{label} items contain duplicate {id_key} {val}", fi, label)
            return False
        seen.add(val)
    return True


def _transform_document(family: str, v: Any, acc: TransformAccumulator, fi: dict[str, Any]) -> Any | None:
    if family == "unlock_read":
        ids = _unique_uint_list(v, acc, fi, family, field="unlock_read", minv=0, maxv=MAX_U32)
        return ids
    if family in ("collect", "interact", "npc_interact", "guide", "world", "newbie", "acttask"):
        if not isinstance(v, dict):
            _q_and_none(acc, "wrong_top_level_type", f"{family} must be a JSON object", fi, family)
            return None
        if family == "collect":
            if not _check_id_uniqueness_in_items(v, "uniq", "collect", acc, fi):
                return None
        elif family in ("interact", "npc_interact"):
            if not _check_id_uniqueness_in_items(v, "inst_id", family, acc, fi):
                return None
        if acc.has_blocking():
            return None
        return _copy_json(v)
    if family == "events":
        if not isinstance(v, dict):
            _q_and_none(acc, "wrong_top_level_type", "events must be a JSON object", fi, family)
            return None
        unknown = sorted(set(v.keys()) - {"day", "login_days"})
        if unknown:
            _q_and_none(
                acc,
                "ambiguous_legacy_mapping",
                f"events object has keys {unknown!r} that cannot be represented in the scalar login-days envelope document",
                fi,
                family,
            )
            return None
        day = _required_uint(v, "day", acc, fi, family)
        days = _required_uint(v, "login_days", acc, fi, family, maxv=MAX_U32)
        if acc.has_blocking():
            return None
        acc.preserved_extra["events_source"] = _copy_json(v)
        acc.tag("events_login_day_projection")
        acc.observe("events_day_preserved_in_provenance", day=day, login_days=days)
        return days
    if family == "affinity_quest":
        if not isinstance(v, dict):
            _q_and_none(acc, "wrong_top_level_type", "affinity_quest must be a JSON object", fi, family)
            return None
        if v.get("schema") != 1:
            schema = v.get("schema")
            _q_and_none(
                acc,
                "unsupported_schema",
                f"affinity_quest schema {schema!r} is not supported (expected 1)",
                fi,
                family,
            )
            return None
        if not isinstance(v.get("quotas"), dict):
            _q_and_none(acc, "malformed_field", "affinity_quest field 'quotas' must be a JSON object", fi, family)
            return None
        return _copy_json(v)
    if family == "story_letters":
        if not isinstance(v, dict):
            _q_and_none(acc, "wrong_top_level_type", "story_letters must be a JSON object", fi, family)
            return None
        if v.get("schema") != 1:
            schema = v.get("schema")
            _q_and_none(
                acc,
                "unsupported_schema",
                f"story_letters schema {schema!r} is not supported (expected 1)",
                fi,
                family,
            )
            return None
        delivered = _unique_uint_list(v.get("delivered"), acc, fi, family, field="delivered", minv=0, maxv=MAX_U32)
        if delivered is None:
            return None
        return _copy_json(v)
    _q_and_none(acc, "unsupported_schema", f"no G3 document transformation for {family!r}", fi, family)
    return None


# ---------------------------------------------------------------------------
# Envelope validation and projection
# ---------------------------------------------------------------------------


def _validate_progress_value(v: Any) -> list[str]:
    errors: list[str] = []
    if v is None:
        return errors
    if not isinstance(v, dict):
        return ["progress must be an object or null"]
    if set(v.keys()) != _PROGRESS_KEYS:
        errors.append(f"progress keys must be exactly {sorted(_PROGRESS_KEYS)}")
        return errors
    for field in ("role_id", "gender", "map_id"):
        if not _is_uint(v[field]):
            errors.append(f"progress.{field} must be an unsigned integer")
    for field in ("role_name", "second_role_name"):
        if not isinstance(v[field], str):
            errors.append(f"progress.{field} must be a string")
    if not isinstance(v["named"], bool):
        errors.append("progress.named must be boolean")
    task = v["task"]
    if task is not None:
        if not isinstance(task, dict) or set(task.keys()) != _TASK_KEYS:
            errors.append("progress.task must be null or an object with fixed SavedTask keys")
        else:
            for field in ("task_id", "task_type", "step_idx"):
                if not _is_uint(task[field]):
                    errors.append(f"progress.task.{field} must be an unsigned integer")
            if _is_uint(task["task_id"]) and task["task_id"] <= 0:
                errors.append("progress.task.task_id must be positive")
            for field in ("progress", "finished"):
                pairs = task[field]
                if not isinstance(pairs, list):
                    errors.append(f"progress.task.{field} must be an array")
                    continue
                for idx, pair in enumerate(pairs):
                    if not isinstance(pair, list) or len(pair) != 2 or not all(_is_uint(x) for x in pair):
                        errors.append(f"progress.task.{field}[{idx}] must be a two-element unsigned integer pair")
                        break
    items = v["items"]
    if not isinstance(items, list):
        errors.append("progress.items must be an array")
    else:
        seen: set[int] = set()
        for idx, pair in enumerate(items):
            if (
                not isinstance(pair, list)
                or len(pair) != 2
                or not _is_uint(pair[0], MAX_U32)
                or not _is_uint(pair[1], MAX_U32)
                or pair[0] <= 0
                or pair[1] <= 0
            ):
                errors.append(f"progress.items[{idx}] must be a positive [item_id,count] u32 pair")
                continue
            if pair[0] in seen:
                errors.append(f"progress.items duplicate item id {pair[0]}")
            seen.add(pair[0])
    return errors


def _validate_uint_array(value: Any, label: str, *, minv: int = 0, maxv: int = MAX_U64) -> list[str]:
    errors: list[str] = []
    if not isinstance(value, list):
        return [f"{label} must be an array"]
    seen: set[int] = set()
    for idx, item in enumerate(value):
        if not _is_uint(item, maxv) or item < minv:
            errors.append(f"{label}[{idx}] must be an integer in {minv}..{maxv}")
            continue
        if item in seen:
            errors.append(f"{label} contains duplicate id {item}")
        seen.add(item)
    return errors


def validate_envelope(envelope: Any) -> list[str]:
    """Fail-closed schema validation of the G3 runtime envelope."""
    if not isinstance(envelope, dict):
        return ["envelope must be a JSON object"]
    errors: list[str] = []
    if set(envelope.keys()) != _TOP_LEVEL_KEYS:
        errors.append(f"envelope keys must be exactly {sorted(_TOP_LEVEL_KEYS)}")
        return errors
    sv = envelope["schema_version"]
    if not (isinstance(sv, int) and not isinstance(sv, bool) and sv == G3_ENVELOPE_SCHEMA_VERSION):
        errors.append(f"schema_version must be {G3_ENVELOPE_SCHEMA_VERSION}")
    errors.extend(_validate_progress_value(envelope["progress"]))
    progression = envelope["progression"]
    if progression is not None:
        if not isinstance(progression, dict):
            errors.append("progression must be an object or null")
        else:
            wallet = progression.get("wallet")
            if wallet is not None and (
                not isinstance(wallet, dict)
                or any(not isinstance(k, str) or not _is_uint(v) for k, v in wallet.items())
            ):
                errors.append("progression.wallet must map strings to unsigned integers")
            chars = progression.get("chars")
            if chars is not None and (
                not isinstance(chars, dict)
                or any(not isinstance(k, str) or not isinstance(v, dict) for k, v in chars.items())
            ):
                errors.append("progression.chars must map instance id strings to objects")

    ach = envelope["achievements"]
    if not isinstance(ach, dict) or set(ach.keys()) != _ACH_KEYS:
        errors.append(f"achievements must be an object with keys {sorted(_ACH_KEYS)}")
    else:
        errors.extend(_validate_uint_array(ach["claimed"], "achievements.claimed", maxv=MAX_U32))
        errors.extend(_validate_uint_array(ach["completed"], "achievements.completed", maxv=MAX_U32))
        errors.extend(_validate_uint_array(ach["claimed_groups"], "achievements.claimed_groups", maxv=MAX_U32))
        prog = ach["progress"]
        if not isinstance(prog, dict) or any(
            not isinstance(k, str) or not k.isdigit() or not _is_uint(v, MAX_U32) for k, v in prog.items()
        ):
            errors.append("achievements.progress must map decimal ids to unsigned u32")
        ft = ach["finish_time"]
        if not isinstance(ft, dict) or any(
            not isinstance(k, str) or not k.isdigit() or not _is_uint(v) for k, v in ft.items()
        ):
            errors.append("achievements.finish_time must map decimal ids to unsigned integers")

    mail = envelope["mail_state"]
    if not isinstance(mail, dict) or set(mail.keys()) != _MAIL_KEYS:
        errors.append(f"mail_state must be an object with keys {sorted(_MAIL_KEYS)}")
    else:
        for key in ("claimed", "deleted", "delivered", "read"):
            errors.extend(_validate_uint_array(mail[key], f"mail_state.{key}"))

    errors.extend(_validate_uint_array(envelope["roster"], "roster", minv=1, maxv=MAX_U32))

    team = envelope["team"]
    if not isinstance(team, dict) or set(team.keys()) != _TEAM_KEYS:
        errors.append(f"team must be an object with keys {sorted(_TEAM_KEYS)}")
    else:
        if not _is_uint(team["slot"], MAX_U32):
            errors.append("team.slot must be an unsigned u32")
        members = team["members"]
        if not isinstance(members, list):
            errors.append("team.members must be an array")
        else:
            seen_inst: set[int] = set()
            for idx, member in enumerate(members):
                if not isinstance(member, list) or len(member) != 3:
                    errors.append(f"team.members[{idx}] must be [instance_id,char_id,gems]")
                    continue
                inst, cid, gems = member
                if not _is_uint(inst) or inst <= 0 or not _is_uint(cid, MAX_U32) or cid <= 0:
                    errors.append(f"team.members[{idx}] requires positive integer ids")
                elif inst in seen_inst:
                    errors.append(f"team.members contains duplicate instance id {inst}")
                seen_inst.add(inst) if _is_uint(inst) else None
                if not isinstance(gems, list):
                    errors.append(f"team.members[{idx}].gems must be an array")
                    continue
                seen_slots: set[int] = set()
                for gidx, gem in enumerate(gems):
                    if (
                        not isinstance(gem, list)
                        or len(gem) != 3
                        or not _is_uint(gem[0], MAX_U32)
                        or not _is_uint(gem[1], MAX_U32)
                        or not _is_uint(gem[2])
                        or gem[0] <= 0
                        or gem[1] <= 0
                        or gem[2] not in (1, 2)
                    ):
                        errors.append(f"team.members[{idx}].gems[{gidx}] must be [slot,item_id,state]")
                        continue
                    if gem[0] in seen_slots:
                        errors.append(f"team.members[{idx}].gems duplicate slot {gem[0]}")
                    seen_slots.add(gem[0])

    chars = envelope["chars"]
    if not isinstance(chars, dict):
        errors.append("chars must be an object")
    else:
        seen_chars: set[str] = set()
        for key, val in chars.items():
            if not isinstance(key, str) or not key.isdigit() or not _is_uint(int(key), MAX_U64) or int(key) <= 0:
                errors.append(f"chars key {key!r} must be a positive decimal instance id")
                continue
            if str(int(key)) in seen_chars:
                errors.append(f"chars contains duplicate instance id {int(key)}")
            seen_chars.add(str(int(key)))
            if (
                not isinstance(val, list)
                or len(val) != 2
                or not _is_uint(val[0], MAX_U32)
                or not _is_uint(val[1], MAX_U32)
                or val[0] < 1
            ):
                errors.append(f"chars value for {key!r} must be [level>=1, exp>=0]")

    if not _is_uint(envelope["wallet"]):
        errors.append("wallet must be an unsigned integer")

    docs = envelope["documents"]
    if not isinstance(docs, dict) or set(docs.keys()) != set(DOCUMENT_KEYS):
        errors.append(f"documents must be an object with fixed keys {list(DOCUMENT_KEYS)}")
    else:
        for key in DOCUMENT_KEYS:
            val = docs[key]
            if key == "unlock_read":
                errors.extend(_validate_uint_array(val, "documents.unlock_read", maxv=MAX_U32))
            elif key == "events":
                if not _is_uint(val, MAX_U32):
                    errors.append("documents.events must be an unsigned login-day integer")
            else:
                if not isinstance(val, dict):
                    errors.append(f"documents.{key} must be an object")
                    continue
                if key in ("story_letters", "affinity_quest") and val:
                    if val.get("schema") != 1:
                        errors.append(f"documents.{key}.schema must be 1 when present")
                if key == "story_letters" and "delivered" in val:
                    errors.extend(_validate_uint_array(val["delivered"], "documents.story_letters.delivered", maxv=MAX_U32))
    return errors


def legacy_projection_from_envelope(envelope: dict[str, Any]) -> dict[str, Any]:
    """Return the normalized legacy-view projection represented by an envelope."""
    return {
        "progress": _copy_json(envelope["progress"]),
        "progression": _copy_json(envelope["progression"]),
        "achievements": _copy_json(envelope["achievements"]),
        "mail_state": _copy_json(envelope["mail_state"]),
        "roster": list(envelope["roster"]),
        "team": _copy_json(envelope["team"]),
        "chars": _copy_json(envelope["chars"]),
        "wallet": envelope["wallet"],
        "documents": _copy_json(envelope["documents"]),
    }


def decode_envelope_bytes(raw: bytes) -> dict[str, Any]:
    """Parse an envelope file fail-closed (strict JSON, schema-1 validated)."""
    try:
        value = lm.strict_json_loads(raw)
    except lm.JsonDocumentError as e:
        raise EnvelopeError(f"envelope JSON error ({e.qclass}): {e.reason}") from None
    errors = validate_envelope(value)
    if errors:
        raise EnvelopeError(f"envelope schema validation failed: {errors[0]}")
    return value


# ---------------------------------------------------------------------------
# Account transformation
# ---------------------------------------------------------------------------


def _source_record(
    fi: dict[str, Any],
    role: str,
    entries_by_path: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    fkey = fi.get("family_key") or lm.family_key(fi["family"], fi.get("subfile"))
    entry = entries_by_path.get(fi["path"], {})
    parse = entry.get("parse") or {}
    return {
        "family": fi["family"],
        "subfile": fi.get("subfile"),
        "family_key": fkey,
        "path": fi["path"],
        "sha256": fi["sha256"],
        "size": fi["size"],
        "parse_status": fi.get("parse_status"),
        "source_tags": sorted(set(fi.get("tags") or [])),
        "source_unknown_keys": sorted(parse.get("unknown_keys") or []),
        "source_role": role,
        "transformation": TRANSFORMATION_REGISTRY.get(fkey, {}).get(
            "id", f"g3-unknown-{fkey}-v1"
        ),
    }


def transform_account(
    account: dict[str, Any],
    data_dir: Path,
    entries_by_path: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Transform one ready account's canonical files into a G3 envelope."""
    acc = TransformAccumulator()
    files = sorted(account["files"], key=lambda f: f["path"])
    slots: dict[str, dict[str, Any]] = {}
    sources: dict[str, dict[str, Any]] = {}
    for fi in files:
        fkey = fi["family_key"]
        if fkey in slots:
            acc.q(
                "ambiguous_legacy_mapping",
                f"duplicate canonical source family {fkey!r} for account",
                file=fi["path"],
                sha=fi["sha256"],
                family=fkey,
            )
            continue
        slots[fkey] = fi
        sources[fkey] = _source_record(fi, "primary", entries_by_path)
        acc.tag(*(fi.get("tags") or []))

    if acc.has_blocking():
        return _transform_result(account, acc, sources, None)

    values: dict[str, Any] = {}
    for fkey, fi in sorted(slots.items()):
        # progress stored role-id observation comes from the parsed markers.
        if fkey == "progress":
            entry = entries_by_path.get(fi["path"], {})
            markers = (entry.get("parse") or {}).get("markers") or {}
            if markers.get("role_id_for") is not None:
                fi = dict(fi)
                fi["_stored_role_id"] = markers["role_id_for"]
        val = _read_source(data_dir, fi, acc, fkey)
        if val is None:
            return _transform_result(account, acc, sources, None)
        values[fkey] = val

    # progress
    progress: dict[str, Any] | None = None
    if "progress" in values:
        progress = _transform_progress(values["progress"], acc, slots["progress"])
    else:
        acc.tag("progress_absent_null")

    # progression
    progression: dict[str, Any] | None = None
    if "prog" in values:
        progression = _transform_prog(values["prog"], acc, slots["prog"])
    else:
        acc.tag("progression_absent_null")

    # achievements
    if "ach" in values:
        achievements = _transform_achievements(values["ach"], acc, slots["ach"])
    else:
        achievements = {
            "progress": {},
            "completed": [],
            "claimed": [],
            "claimed_groups": [],
            "finish_time": {},
        }
        acc.tag("achievements_absent_default")
    if achievements is None:
        return _transform_result(account, acc, sources, None)

    # mail_state
    mail_v = values.get("mail")
    side_v = values.get("progress_mails")
    mail_state, side_role = _transform_mail_state(
        mail_v,
        side_v,
        acc,
        slots.get("mail"),
        slots.get("progress_mails"),
    )
    if mail_state is None:
        return _transform_result(account, acc, sources, None)
    if "progress_mails" in sources:
        sources["progress_mails"]["source_role"] = side_role
    if "mail" not in values and "progress_mails" not in values:
        acc.tag("mail_state_absent_default")

    # roster
    if "progress_chars" in values:
        roster = _transform_roster(values["progress_chars"], acc, slots["progress_chars"])
        if roster is None:
            return _transform_result(account, acc, sources, None)
    else:
        roster = []
        acc.tag("roster_absent_empty")

    # team
    if "progress_team" in values:
        team = _transform_team(values["progress_team"], acc, slots["progress_team"])
        if team is None:
            return _transform_result(account, acc, sources, None)
    else:
        team = {"slot": 0, "members": []}
        acc.tag("team_absent_empty")

    # chars
    if "chars" in values:
        chars = _transform_chars(values["chars"], acc, slots["chars"])
        if chars is None:
            return _transform_result(account, acc, sources, None)
    else:
        chars = {}
        acc.tag("chars_absent_empty")

    # wallet
    if "wallet" in values:
        wallet = _transform_wallet(values["wallet"], acc, slots["wallet"])
        if wallet is None:
            return _transform_result(account, acc, sources, None)
    else:
        wallet = 0
        acc.tag("wallet_absent_zero")

    # documents
    documents: dict[str, Any] = {}
    for doc_key in DOCUMENT_KEYS:
        if doc_key in values:
            doc_val = _transform_document(doc_key, values[doc_key], acc, slots[doc_key])
            if doc_val is None:
                return _transform_result(account, acc, sources, None)
            documents[doc_key] = doc_val
        else:
            documents[doc_key] = _copy_json(DOCUMENT_DEFAULTS[doc_key])
            acc.tag(f"document_{doc_key}_absent_default")

    # Cross-view observations (never auto-guessed or repaired).
    if roster and chars:
        missing = []
        for cid in roster:
            owned = str(OWNED_INST_ID_BASE + cid)
            if owned not in chars:
                missing.append(cid)
        if missing:
            acc.observe("roster_characters_without_chars_level_entry", character_ids=missing[:50])
    if progression and roster:
        pc = progression.get("chars") if isinstance(progression, dict) else None
        if isinstance(pc, dict):
            roster_insts = {str(OWNED_INST_ID_BASE + cid) for cid in roster}
            prog_keys = set(pc.keys())
            if roster_insts and prog_keys and roster_insts != prog_keys:
                acc.observe(
                    "progression_chars_and_roster_differ",
                    roster_only=sorted(roster_insts - prog_keys)[:20],
                    progression_only=sorted(prog_keys - roster_insts)[:20],
                )

    envelope = {
        "schema_version": G3_ENVELOPE_SCHEMA_VERSION,
        "progress": progress,
        "progression": progression,
        "achievements": achievements,
        "mail_state": mail_state,
        "roster": roster,
        "team": team,
        "chars": chars,
        "wallet": wallet,
        "documents": documents,
    }
    errors = validate_envelope(envelope)
    if errors:
        acc.q(
            "envelope_validation_failed",
            "G3 envelope validation failed: " + "; ".join(errors[:3]),
            file=slots[[k for k in slots if k in values][0]]["path"] if values else None,
            family="envelope",
        )
        return _transform_result(account, acc, sources, None)
    return _transform_result(account, acc, sources, envelope)


def _transform_result(
    account: dict[str, Any],
    acc: TransformAccumulator,
    sources: dict[str, dict[str, Any]],
    envelope: dict[str, Any] | None,
) -> dict[str, Any]:
    source_list = [sources[k] for k in sorted(sources)]
    if envelope is not None:
        env_hash = envelope_sha256(envelope)
        env_bytes = canonical_envelope_bytes(envelope)
        env_size = len(env_bytes)
    else:
        env_hash = None
        env_size = None
    return {
        "account_key": account["account_key"],
        "ok": envelope is not None and not acc.has_blocking(),
        "envelope": envelope,
        "envelope_sha256": env_hash,
        "canonical_size": env_size,
        "tags": sorted(acc.tags),
        "quarantine": sorted(
            acc.quarantine,
            key=lambda q: (q["file"], q["class"], q["family"], q["reason"]),
        ),
        "observations": acc.observations,
        "preserved_extra": acc.preserved_extra,
        "source_files": source_list,
    }


# ---------------------------------------------------------------------------
# Account map, manifest, build-envelopes
# ---------------------------------------------------------------------------


def load_account_map(path: Path) -> dict[str, str | None]:
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except Exception as e:
        raise EnvelopeError(f"account map {path} is not valid JSON: {e}") from None
    if isinstance(raw, dict) and isinstance(raw.get("accounts"), dict):
        raw = raw["accounts"]
    if not isinstance(raw, dict):
        raise EnvelopeError("account map must be a JSON object mapping account keys to UUID strings or null")
    out: dict[str, str | None] = {}
    seen_uuids: dict[str, str] = {}
    for key, val in raw.items():
        if not isinstance(key, str) or not lm.is_safe_account(key):
            raise EnvelopeError(f"account map contains unsafe account key: {key!r}")
        if val is None:
            out[key] = None
            continue
        if isinstance(val, dict) and isinstance(val.get("account_uuid"), str):
            val = val["account_uuid"]
        if not isinstance(val, str) or not _UUID_RE.fullmatch(val):
            raise EnvelopeError(f"account map value for {key!r} must be a UUID string or null")
        norm = str(uuid.UUID(val))
        if norm in seen_uuids:
            raise EnvelopeError(
                f"account map assigns duplicate account UUID {norm} to {seen_uuids[norm]!r} and {key!r}"
            )
        seen_uuids[norm] = key
        out[key] = norm
    return dict(sorted(out.items()))


def _ownership_fields(account_key: str, mapping: dict[str, str | None] | None) -> dict[str, Any]:
    supplied = mapping is not None and account_key in mapping and mapping[account_key] is not None
    account_uuid = mapping[account_key] if supplied and mapping else None
    return {
        "account_uuid": account_uuid,
        "account_uuid_source": "account_map" if supplied else "unmapped",
        "account_uuid_placeholder": None if supplied else ACCOUNT_UUID_PLACEHOLDER,
        "ownership": {
            "account_key": account_key,
            "account_uuid": account_uuid,
            "account_uuid_placeholder": None if supplied else ACCOUNT_UUID_PLACEHOLDER,
            "mapping_source": "account_map" if supplied else "unmapped",
            "existing_account": True,
        },
    }


def build_envelopes(
    data_dir: Path,
    out_dir: Path,
    *,
    account_map: dict[str, str | None] | None = None,
    extra_allowlist: frozenset[str] = frozenset(),
    reject_names: frozenset[str] = frozenset(),
) -> dict[str, Any]:
    if not data_dir.is_dir():
        raise EnvelopeError(f"data directory does not exist or is not a directory: {data_dir}")
    out_r = lm.ensure_out_dir(out_dir, data_dir)
    scan = lm.scan_data(data_dir, extra_allowlist, reject_names)
    entries_by_path = {e["path"]: e for e in scan["entries"]}

    env_dir = out_r / "envelopes"
    env_dir.mkdir(parents=True, exist_ok=True)
    for stale in sorted(env_dir.glob("*.json")):
        if stale.is_file():
            stale.unlink()

    accounts_out: list[dict[str, Any]] = []
    g3_quarantine: list[dict[str, Any]] = []
    protected_holds: list[dict[str, Any]] = []
    envelopes_written = 0
    g3_quarantined_accounts: list[str] = []

    for account in sorted(scan["accounts"], key=lambda a: a["account_key"]):
        key = account["account_key"]
        own = _ownership_fields(key, account_map)
        base = {
            "account_key": key,
            "role_id": account["role_id"],
            "synthetic": account["synthetic"],
            "protected": account["protected"],
            "existing_account": account["existing_account"],
            **own,
            "transformation_version": G3_TRANSFORMATION_VERSION,
            "envelope_schema_version": G3_ENVELOPE_SCHEMA_VERSION,
            "envelope_file": None,
            "envelope_file_sha256": None,
            "envelope_sha256": None,
            "envelope_size": None,
            "source_files": [],
            "tags": [],
            "observations": [],
            "preserved_extra": {},
            "exclusion_reasons": [],
        }
        first_file = account["files"][0] if account["files"] else None
        if account["protected"]:
            hold = {
                "account_key": key,
                "candidate_status": account["candidate_status"],
                "protected": True,
                "reason": "protected G1 account name rule; held out of G3 envelope writing and import plans",
                "files": [f["path"] for f in account["files"]],
                "source_hashes": {f["path"]: f["sha256"] for f in account["files"]},
            }
            protected_holds.append(hold)
            rec = _manifest_quarantine(
                "protected_account_hold",
                first_file["path"] if first_file else "",
                key,
                first_file["sha256"] if first_file else None,
                first_file["size"] if first_file else 0,
                "protected G1 account; requires explicit owner disposition before any import",
                "account_save" if not account["synthetic"] else "fixture_save",
                stage="g3_protected_hold",
                disposition="protected_hold",
            )
            g3_quarantine.append(rec)

        if account["candidate_status"] != "ready":
            reasons = list(account["blocking_reasons"])
            if account["protected"]:
                reasons.append("protected_hold")
            base.update(
                {
                    "candidate_status": account["candidate_status"],
                    "g3_status": "protected_hold" if account["protected"] and account["candidate_status"] == "protected_hold" else "blocked",
                    "eligible_for_import": False,
                    "exclusion_reasons": sorted(set(reasons)) or ["candidate_not_ready"],
                    "source_files": [
                        _source_record(f, "not_transformed", entries_by_path) for f in sorted(account["files"], key=lambda x: x["path"])
                    ],
                }
            )
            accounts_out.append(base)
            continue

        result = transform_account(account, data_dir, entries_by_path)
        tags = result["tags"]
        observations = result["observations"]
        if result["ok"] and result["envelope"] is not None:
            env_rel = f"envelopes/{key}.json"
            env_path = out_r / env_rel
            lm.write_json(env_path, result["envelope"])
            file_sha = lm.sha256_file(env_path)
            envelopes_written += 1
            base.update(
                {
                    "candidate_status": account["candidate_status"],
                    "g3_status": "envelope_built",
                    "eligible_for_import": True,
                    "exclusion_reasons": [],
                    "envelope_file": env_rel,
                    "envelope_file_sha256": file_sha,
                    "envelope_sha256": result["envelope_sha256"],
                    "envelope_size": result["canonical_size"],
                    "source_files": result["source_files"],
                    "tags": tags,
                    "observations": observations,
                    "preserved_extra": result["preserved_extra"],
                }
            )
        else:
            g3_quarantined_accounts.append(key)
            for q in result["quarantine"]:
                g3_quarantine.append(
                    _manifest_quarantine(
                        q["class"],
                        q["file"] or (first_file["path"] if first_file else ""),
                        key,
                        q["sha256"] or (first_file["sha256"] if first_file else None),
                        first_file["size"] if first_file else 0,
                        q["reason"],
                        "g3_transform",
                        stage="g3_transform",
                    )
                )
            base.update(
                {
                    "candidate_status": account["candidate_status"],
                    "g3_status": "blocked",
                    "eligible_for_import": False,
                    "exclusion_reasons": sorted(
                        {f"g3_quarantine:{q['class']}:{q['file']}" for q in result["quarantine"]}
                    ),
                    "source_files": result["source_files"],
                    "tags": tags,
                    "observations": observations,
                    "preserved_extra": result["preserved_extra"],
                }
            )
        accounts_out.append(base)

    # Combined quarantine: G2 scan records + G3 transformation/protected holds.
    scan_q: list[dict[str, Any]] = []
    for r in scan["quarantine"]:
        item = dict(r)
        item["stage"] = "g2_scan"
        scan_q.append(item)
    combined_q = _dedupe_quarantine(scan_q + g3_quarantine)

    unowned_records = [
        {
            "file": e["path"],
            "sha256": e["sha256"],
            "size": e["size"],
            "class": "unowned_record",
            "blocking": True,
            "disposition": "blocked_pending_owner",
            "reason": "empty account token; real legacy state quarantined and never mapped to an account or import plan",
        }
        for e in sorted(scan["entries"], key=lambda x: x["path"])
        if e["scope"] == "top_level" and e["class"] == "unowned_record"
    ]

    unused_mappings: list[str] = []
    if account_map:
        keys_present = {a["account_key"] for a in scan["accounts"]}
        unused_mappings = sorted(k for k in account_map if k not in keys_present)

    blocking_total = sum(1 for r in combined_q if r["blocking"])
    counts = {
        "accounts_total": len(accounts_out),
        "accounts_ready": sum(1 for a in accounts_out if a["candidate_status"] == "ready"),
        "accounts_protected_hold": sum(1 for a in accounts_out if a["candidate_status"] == "protected_hold"),
        "accounts_blocked": sum(1 for a in accounts_out if a["candidate_status"] == "blocked"),
        "accounts_protected": sum(1 for a in accounts_out if a["protected"]),
        "envelopes_written": envelopes_written,
        "g3_quarantined_accounts": len(g3_quarantined_accounts),
        "accounts_excluded_from_import": sum(1 for a in accounts_out if not a["eligible_for_import"]),
        "protected_holds": len(protected_holds),
        "unowned_records": len(unowned_records),
        "quarantine_total": len(combined_q),
        "quarantine_blocking": blocking_total,
        "quarantine_nonblocking": len(combined_q) - blocking_total,
        "g2_scan_quarantine": len(scan_q),
        "g3_quarantine": len(g3_quarantine),
        "account_map_entries": len(account_map) if account_map else 0,
        "account_uuid_mapped": sum(1 for a in accounts_out if a["account_uuid"] is not None),
        "account_uuid_unmapped": sum(1 for a in accounts_out if a["account_uuid"] is None),
    }
    source_digest = scan["source_digest"]
    strict_ok = blocking_total == 0 and bool(source_digest["source_unchanged"])
    manifest = {
        "schema": G3_MANIFEST_SCHEMA,
        "tool": G3_TOOL,
        "tool_version": lm.TOOL_VERSION,
        "transformation_version": G3_TRANSFORMATION_VERSION,
        "envelope_schema_version": G3_ENVELOPE_SCHEMA_VERSION,
        "data_dir": str(data_dir.resolve()),
        "envelopes_dir": "envelopes",
        "envelope_path_base": "manifest_directory",
        "allowlist": scan["allowlist"],
        "account_map": {
            "provided": account_map is not None,
            "entries": len(account_map) if account_map else 0,
            "mapped_accounts": counts["account_uuid_mapped"],
            "unmapped_accounts": counts["account_uuid_unmapped"],
            "unused_mappings": unused_mappings,
            "placeholder": ACCOUNT_UUID_PLACEHOLDER,
        },
        "transformation_registry": {
            k: v for k, v in sorted(TRANSFORMATION_REGISTRY.items())
        },
        "credentials": {
            "created": False,
            "password_generated": False,
            "enrollment_ticket_generated": False,
            "note": (
                "No credentials are generated, derived or written. Legacy accounts "
                "require operator-issued enrollment tickets through the account API."
            ),
        },
        "source_digest": source_digest,
        "counts": counts,
        "strict_ok": strict_ok,
        "protected_holds": protected_holds,
        "unowned_records": unowned_records,
        "accounts": accounts_out,
        "excluded_from_import": sorted(
            a["account_key"] for a in accounts_out if not a["eligible_for_import"]
        ),
        "quarantine": combined_q,
    }
    lm.write_json(out_r / "manifest.json", manifest)
    lm.write_text(out_r / "build-envelopes-summary.txt", render_build_summary(manifest))
    return manifest


def _manifest_quarantine(
    qclass: str,
    file: str,
    token: str,
    sha: str | None,
    size: int,
    reason: str,
    source_class: str,
    *,
    stage: str,
    account_level: bool = True,
    disposition: str | None = None,
) -> dict[str, Any]:
    blocking = is_blocking_class(qclass)
    return {
        "class": qclass,
        "file": file,
        "account_token": token,
        "sha256": sha,
        "size": size,
        "reason": lm.safe_reason(reason),
        "blocking": blocking,
        "disposition": disposition
        or ("blocked_pending_owner" if blocking else "reported_nonblocking"),
        "source_class": source_class,
        "account_level": account_level,
        "stage": stage,
    }


def _dedupe_quarantine(records: list[dict[str, Any]]) -> list[dict[str, Any]]:
    seen: set[tuple[Any, ...]] = set()
    out: list[dict[str, Any]] = []
    for r in sorted(
        records,
        key=lambda r: (
            r.get("file", ""),
            r.get("class", ""),
            r.get("account_token", ""),
            r.get("reason", ""),
            r.get("sha256") or "",
            r.get("stage", ""),
        ),
    ):
        key = (
            r.get("class"),
            r.get("file"),
            r.get("account_token"),
            r.get("sha256"),
            r.get("reason"),
            r.get("stage"),
        )
        if key not in seen:
            seen.add(key)
            out.append(r)
    return out


# ---------------------------------------------------------------------------
# plan-import
# ---------------------------------------------------------------------------


def _load_manifest_file(path: Path) -> tuple[dict[str, Any], Path, str]:
    if not path.is_file():
        raise EnvelopeError(f"manifest not found: {path}")
    raw = path.read_bytes()
    try:
        manifest = lm.strict_json_loads(raw)
    except lm.JsonDocumentError as e:
        raise EnvelopeError(f"manifest is not valid strict JSON: {e.reason}") from None
    if not isinstance(manifest, dict) or manifest.get("schema") != G3_MANIFEST_SCHEMA:
        raise EnvelopeError(f"manifest schema must be {G3_MANIFEST_SCHEMA}")
    return manifest, path.resolve().parent, sha256_bytes(raw)


def _deterministic_run_id(account_key: str, env_sha: str) -> str:
    payload = f"{account_key}\n{env_sha}\n{G3_TRANSFORMATION_VERSION}".encode("utf-8")
    digest = hashlib.sha256(payload).digest()[:16]
    # Deterministic RFC-4122-shaped UUID so tinsley-db --import-run accepts it.
    return str(uuid.UUID(bytes=digest, version=4))


def build_import_plan(
    manifest_path: Path,
    out_dir: Path,
    *,
    account_map: dict[str, str | None] | None = None,
) -> dict[str, Any]:
    manifest, manifest_dir, manifest_sha = _load_manifest_file(manifest_path)
    data_dir = Path(manifest.get("data_dir") or ".")
    out_r = lm.ensure_out_dir(out_dir, data_dir)

    commands: list[dict[str, Any]] = []
    excluded: list[dict[str, Any]] = []
    protected_included_guard = 0
    for entry in sorted(manifest.get("accounts", []), key=lambda a: a["account_key"]):
        key = entry["account_key"]
        own = _ownership_fields(key, account_map) if account_map is not None else {
            "account_uuid": entry.get("account_uuid"),
            "account_uuid_source": entry.get("account_uuid_source", "unmapped"),
            "account_uuid_placeholder": entry.get("account_uuid_placeholder", ACCOUNT_UUID_PLACEHOLDER),
            "ownership": entry.get("ownership", {}),
        }
        if account_map is not None and account_map.get(key) is None and entry.get("account_uuid"):
            # Partial override map: keep the manifest's supplied mapping.
            own = {
                "account_uuid": entry["account_uuid"],
                "account_uuid_source": entry.get("account_uuid_source", "account_map"),
                "account_uuid_placeholder": None,
                "ownership": entry.get("ownership", {}),
            }
        reasons: list[str] = []
        if entry.get("protected") or entry.get("candidate_status") == "protected_hold":
            reasons.append("protected_hold")
        if not entry.get("eligible_for_import") or entry.get("g3_status") != "envelope_built":
            reasons.extend(entry.get("exclusion_reasons") or ["not_eligible_for_import"])
        env_rel = entry.get("envelope_file")
        if not env_rel:
            if not (entry.get("protected") or entry.get("candidate_status") == "protected_hold"):
                reasons.append("no_envelope_file")
            excluded.append(
                {
                    "account_key": key,
                    "protected": bool(entry.get("protected")),
                    "status": entry.get("g3_status") or entry.get("candidate_status"),
                    "reasons": sorted(set(reasons)),
                }
            )
            continue
        env_path = manifest_dir.joinpath(*str(env_rel).split("/"))
        env_ok = True
        if not env_path.is_file():
            reasons.append("envelope_file_missing")
            env_ok = False
        else:
            raw = env_path.read_bytes()
            if entry.get("envelope_file_sha256") and sha256_bytes(raw) != entry["envelope_file_sha256"]:
                reasons.append("envelope_file_hash_mismatch")
                env_ok = False
            try:
                env = decode_envelope_bytes(raw)
            except EnvelopeError:
                reasons.append("envelope_invalid")
                env_ok = False
            else:
                if envelope_sha256(env) != entry.get("envelope_sha256"):
                    reasons.append("envelope_canonical_hash_mismatch")
                    env_ok = False
        if reasons or not env_ok:
            if entry.get("protected") or entry.get("candidate_status") == "protected_hold":
                if "protected_hold" not in reasons:
                    reasons.append("protected_hold")
            excluded.append(
                {
                    "account_key": key,
                    "protected": bool(entry.get("protected")),
                    "status": entry.get("g3_status") or entry.get("candidate_status"),
                    "reasons": sorted(set(reasons)),
                }
            )
            continue
        if entry.get("protected"):
            # Defensive guard: protected accounts must never be planned.
            protected_included_guard += 1
            excluded.append(
                {
                    "account_key": key,
                    "protected": True,
                    "status": "protected_hold",
                    "reasons": ["protected_hold"],
                }
            )
            continue

        account_uuid = own["account_uuid"]
        requires = [] if account_uuid else ["account_uuid_mapping"]
        run_id = _deterministic_run_id(key, entry["envelope_sha256"])
        # Matches the tinsley-db g3-import-state CLI:
        # --account-id UUID --file envelope.json --import-run UUID
        # --source-sha256 HEX [--source-file NAME] [--url URL]
        argv = [
            "tinsley-db",
            "g3-import-state",
            "--account-id",
            account_uuid or ACCOUNT_UUID_PLACEHOLDER,
            "--file",
            str(env_rel),
            "--import-run",
            run_id,
            "--source-sha256",
            entry["envelope_sha256"],
            "--source-file",
            str(env_rel),
        ]
        commands.append(
            {
                "account_key": key,
                "account_uuid": account_uuid,
                "account_uuid_placeholder": None if account_uuid else ACCOUNT_UUID_PLACEHOLDER,
                "requires": requires,
                "synthetic": bool(entry.get("synthetic")),
                "protected": False,
                "envelope_file": env_rel,
                "envelope_file_sha256": entry.get("envelope_file_sha256"),
                "envelope_sha256": entry["envelope_sha256"],
                "transformation_version": G3_TRANSFORMATION_VERSION,
                "run_id": run_id,
                "import_run": run_id,
                "source_sha256": entry["envelope_sha256"],
                "repeatable_by": ["account_id", "source_sha256", "import_run"],
                "command_argv": argv,
                "command": shlex.join(argv),
                "executed": False,
            }
        )

    assert protected_included_guard == 0
    unowned = manifest.get("unowned_records", [])
    counts = {
        "accounts_in_manifest": len(manifest.get("accounts", [])),
        "commands": len(commands),
        "commands_requiring_account_uuid": sum(1 for c in commands if c["requires"]),
        "excluded_accounts": len(excluded),
        "protected_hold_excluded": sum(1 for e in excluded if e["protected"]),
        "protected_included": protected_included_guard,
        "blocked_excluded": sum(
            1 for e in excluded if "protected_hold" not in e["reasons"]
        ),
        "unowned_records_excluded": len(unowned),
        "quarantine_records_in_manifest": len(manifest.get("quarantine", [])),
        "mapped_accounts_in_manifest": manifest.get("account_map", {}).get("mapped_accounts", 0),
    }
    strict_ok = (
        counts["excluded_accounts"] == 0
        and counts["unowned_records_excluded"] == 0
        and protected_included_guard == 0
    )
    plan = {
        "schema": G3_PLAN_SCHEMA,
        "tool": G3_TOOL,
        "tool_version": lm.TOOL_VERSION,
        "transformation_version": manifest.get("transformation_version"),
        "envelope_schema_version": manifest.get("envelope_schema_version"),
        "dry_run_only": True,
        "executed": False,
        "database_connections": 0,
        "database_commands_executed": 0,
        "importer_command": "tinsley-db g3-import-state",
        "manifest_schema": manifest.get("schema"),
        "manifest_sha256": manifest_sha,
        "manifest_source_digest": {
            k: manifest.get("source_digest", {}).get(k)
            for k in ("corpus_sha256", "top_level_sha256", "blueprint_sha256", "files", "bytes")
        },
        "envelope_path_base": "manifest_directory",
        "counts": counts,
        "strict_ok": strict_ok,
        "credentials": manifest.get("credentials"),
        "commands": commands,
        "excluded": excluded,
        "protected_holds": manifest.get("protected_holds", []),
        "unowned_records": unowned,
        "safety": {
            "dry_run_only": True,
            "never_executes_importer": True,
            "protected_accounts_excluded": True,
            "unowned_records_excluded": True,
            "cutover_rollback_limitation": (
                "A database with new committed gameplay writes cannot be safely "
                "rolled back to an older JSON snapshot without reconciliation. "
                "Import is repeatable by envelope content hash/import run; the "
                "per-account transaction is handled by the Rust importer."
            ),
        },
    }
    lm.write_json(out_r / "g3-import-plan.json", plan)
    lm.write_text(out_r / "g3-import-plan-summary.txt", render_plan_summary(plan))
    return plan


# ---------------------------------------------------------------------------
# reconcile-state
# ---------------------------------------------------------------------------


def _looks_like_envelope(obj: Any) -> bool:
    return (
        isinstance(obj, dict)
        and "schema_version" in obj
        and bool(set(obj.keys()) & {"documents", "achievements", "mail_state", "progress", "team"})
    )


def _extract_wrapper(item: dict[str, Any], *, origin: str) -> dict[str, Any] | None:
    env = item.get("envelope")
    if env is None and "state" in item:
        env = item["state"]
    if env is None and "body" in item:
        env = item["body"]
    if env is None:
        return None
    if not isinstance(env, dict):
        raise EnvelopeError(f"destination entry at {origin} has a non-object envelope/state value")
    return {
        "account_key": item.get("account_key") or item.get("account"),
        "account_uuid": item.get("account_uuid") or item.get("account_id"),
        "envelope": env,
        "declared_sha256": item.get("envelope_sha256"),
        "origin": origin,
    }


def _destination_records_from_json(obj: Any, *, source_kind: str) -> list[dict[str, Any]]:
    if _looks_like_envelope(obj):
        return [
            {
                "account_key": None,
                "account_uuid": None,
                "envelope": obj,
                "declared_sha256": None,
                "origin": source_kind,
            }
        ]
    records: list[dict[str, Any]] = []
    if isinstance(obj, dict) and "accounts" in obj:
        accounts = obj["accounts"]
        if isinstance(accounts, list):
            for idx, item in enumerate(accounts):
                if not isinstance(item, dict):
                    raise EnvelopeError(f"destination accounts[{idx}] must be an object")
                if _looks_like_envelope(item):
                    rec = {
                        "account_key": item.get("account_key"),
                        "account_uuid": item.get("account_uuid") or item.get("account_id"),
                        "envelope": item,
                        "declared_sha256": None,
                        "origin": f"{source_kind}:accounts[{idx}]",
                    }
                else:
                    rec = _extract_wrapper(item, origin=f"{source_kind}:accounts[{idx}]")
                    if rec is None:
                        raise EnvelopeError(f"destination accounts[{idx}] has no envelope/state object")
                records.append(rec)
            return records
        if isinstance(accounts, dict):
            for key, item in sorted(accounts.items()):
                if _looks_like_envelope(item):
                    records.append(
                        {
                            "account_key": key,
                            "account_uuid": None,
                            "envelope": item,
                            "declared_sha256": None,
                            "origin": f"{source_kind}:accounts.{key}",
                        }
                    )
                elif isinstance(item, dict):
                    rec = _extract_wrapper(item, origin=f"{source_kind}:accounts.{key}")
                    if rec is None:
                        raise EnvelopeError(f"destination accounts.{key} has no envelope/state object")
                    if rec["account_key"] is None:
                        rec["account_key"] = key
                    records.append(rec)
                else:
                    raise EnvelopeError(f"destination accounts.{key} must be an object")
            return records
        raise EnvelopeError("destination accounts must be a list or object")
    if isinstance(obj, dict):
        for key, item in sorted(obj.items()):
            if not isinstance(item, dict):
                raise EnvelopeError(
                    f"destination state file must map account keys to envelopes or wrappers; {key!r} is not an object"
                )
            if _looks_like_envelope(item):
                records.append(
                    {
                        "account_key": key,
                        "account_uuid": None,
                        "envelope": item,
                        "declared_sha256": None,
                        "origin": f"{source_kind}:{key}",
                    }
                )
            else:
                rec = _extract_wrapper(item, origin=f"{source_kind}:{key}")
                if rec is None:
                    raise EnvelopeError(f"destination entry {key!r} has no envelope/state object")
                if rec["account_key"] is None:
                    rec["account_key"] = key
                records.append(rec)
        return records
    raise EnvelopeError("destination state file must contain an envelope, an accounts collection, or an account map")


def _load_destination_file(path: Path) -> list[dict[str, Any]]:
    if not path.is_file():
        raise EnvelopeError(f"destination state file not found: {path}")
    raw = path.read_bytes()
    try:
        obj = lm.strict_json_loads(raw)
    except lm.JsonDocumentError as e:
        raise EnvelopeError(f"destination state file is not valid strict JSON: {e.reason}") from None
    return _destination_records_from_json(obj, source_kind="state_file")


def _load_destination_dir(path: Path, expected_keys: list[str]) -> tuple[list[dict[str, Any]], list[str]]:
    if not path.is_dir():
        raise EnvelopeError(f"destination state directory not found: {path}")
    records: list[dict[str, Any]] = []
    seen_paths: set[Path] = set()
    ignored_names = {
        "manifest.json",
        "g3-reconcile-report.json",
        "g3-import-plan.json",
        "build-envelopes-summary.txt",
    }
    for key in expected_keys:
        candidates = [path / f"{key}.json", path / "envelopes" / f"{key}.json"]
        for cand in candidates:
            if cand.is_file():
                seen_paths.add(cand.resolve())
                raw = cand.read_bytes()
                try:
                    obj = lm.strict_json_loads(raw)
                except lm.JsonDocumentError as e:
                    raise EnvelopeError(f"destination file {cand.name} is not valid strict JSON: {e.reason}") from None
                if _looks_like_envelope(obj):
                    records.append(
                        {
                            "account_key": key,
                            "account_uuid": None,
                            "envelope": obj,
                            "declared_sha256": None,
                            "origin": cand.relative_to(path).as_posix(),
                        }
                    )
                elif isinstance(obj, dict):
                    rec = _extract_wrapper(obj, origin=cand.relative_to(path).as_posix())
                    if rec is None:
                        raise EnvelopeError(f"destination file {cand.name} is neither envelope nor wrapper")
                    if rec["account_key"] is None:
                        rec["account_key"] = key
                    records.append(rec)
                else:
                    raise EnvelopeError(f"destination file {cand.name} must contain a JSON object")
                break
    extras: list[str] = []
    scan_files: list[Path] = []
    for p in sorted(path.glob("*.json")):
        if p.is_file():
            scan_files.append(p)
    env_sub = path / "envelopes"
    if env_sub.is_dir():
        for p in sorted(env_sub.glob("*.json")):
            if p.is_file():
                scan_files.append(p)
    for p in scan_files:
        if p.name in ignored_names or p.resolve() in seen_paths:
            continue
        extras.append(p.relative_to(path).as_posix())
    return records, extras


def validate_read_only_sql(sql: str) -> str:
    """Validate that a SQL string is a single read-only SELECT/WITH query."""
    if not isinstance(sql, str) or not sql.strip():
        raise EnvelopeError("read-only SQL query is empty")
    text = sql.strip()
    if text.endswith(";"):
        text = text[:-1].strip()
    # Strip comments for keyword checks while preserving the query text.
    probe = re.sub(r"/\*.*?\*/", " ", text, flags=re.DOTALL)
    probe = re.sub(r"--[^\n]*", " ", probe)
    if ";" in probe:
        raise EnvelopeError("read-only SQL must be a single statement")
    if not re.match(r"^(select|with)\b", probe, flags=re.IGNORECASE):
        raise EnvelopeError("read-only SQL must start with SELECT or WITH")
    if _FORBIDDEN_SQL_RE.search(probe):
        raise EnvelopeError("read-only SQL contains a forbidden mutating/session keyword")
    return text


def load_destination_from_db_export(
    db_url: str,
    query_file: Path | None,
) -> list[dict[str, Any]]:
    """Optional read-only psql engine; never logs the URL or mutates the DB."""
    import os

    if not isinstance(db_url, str) or not db_url.strip():
        raise EnvelopeError("--db-url must be a non-empty connection URL")
    raw_sql = ""
    if query_file is not None:
        if not query_file.is_file():
            raise EnvelopeError(f"SQL query file not found: {query_file}")
        raw_sql = query_file.read_text(encoding="utf-8")
    else:
        raw_sql = (
            "SELECT COALESCE(jsonb_agg(jsonb_build_object("
            "'account_key', account_key, 'account_uuid', account_uuid, 'envelope', envelope"
            ") ORDER BY account_key), '[]'::jsonb)::text FROM game.account_state_envelopes"
        )
    sql = validate_read_only_sql(raw_sql)
    psql = shutil.which("psql")
    if not psql:
        raise EnvelopeError("psql executable not found in PATH; use file-based reconciliation")
    env = dict(os.environ)
    env["PGOPTIONS"] = (env.get("PGOPTIONS", "") + " -c default_transaction_read_only=on").strip()
    try:
        proc = subprocess.run(
            [
                psql,
                db_url,
                "-X",
                "--no-psqlrc",
                "-v",
                "ON_ERROR_STOP=1",
                "-A",
                "-t",
                "-c",
                f"SET default_transaction_read_only = on; {sql}",
            ],
            capture_output=True,
            text=True,
            timeout=120,
            env=env,
        )
    except Exception as e:
        raise EnvelopeError(f"read-only psql export failed to start: {type(e).__name__}") from None
    if proc.returncode != 0:
        err = (proc.stderr or "").replace(db_url, "<redacted-db-url>")
        raise EnvelopeError(f"read-only psql export failed (rc={proc.returncode}): {lm.safe_reason(err)}")
    text = (proc.stdout or "").strip()
    if not text:
        raise EnvelopeError("read-only psql export returned no rows")
    try:
        obj = json.loads(text)
    except Exception:
        raise EnvelopeError("read-only psql export did not return valid JSON") from None
    if isinstance(obj, list):
        obj = {"accounts": obj}
    return _destination_records_from_json(obj, source_kind="db_export")


def _diff_json(expected: Any, actual: Any, prefix: str, out: list[dict[str, Any]], limit: int = 50) -> None:
    if len(out) >= limit:
        return
    if type(expected) is not type(actual):
        out.append({"path": prefix or "$", "expected_type": type(expected).__name__, "actual_type": type(actual).__name__})
        return
    if isinstance(expected, dict):
        for key in sorted(set(expected) | set(actual)):
            p = f"{prefix}.{key}" if prefix else str(key)
            if key not in expected:
                out.append({"path": p, "change": "unexpected_in_destination", "actual": _summarize(actual[key])})
            elif key not in actual:
                out.append({"path": p, "change": "missing_in_destination", "expected": _summarize(expected[key])})
            else:
                _diff_json(expected[key], actual[key], p, out, limit)
            if len(out) >= limit:
                return
    elif isinstance(expected, list):
        if len(expected) != len(actual):
            out.append({"path": prefix or "$", "change": "length", "expected": len(expected), "actual": len(actual)})
        for idx in range(min(len(expected), len(actual))):
            _diff_json(expected[idx], actual[idx], f"{prefix}[{idx}]", out, limit)
            if len(out) >= limit:
                return
    else:
        if expected != actual:
            out.append({"path": prefix or "$", "expected": _summarize(expected), "actual": _summarize(actual)})


def _summarize(value: Any) -> Any:
    if isinstance(value, (str, int, float, bool)) or value is None:
        return value if not isinstance(value, str) or len(value) <= 80 else value[:80] + "..."
    if isinstance(value, list):
        return f"list[{len(value)}]"
    if isinstance(value, dict):
        return f"object[{len(value)} keys]"
    return type(value).__name__


def reconcile_state(
    manifest_path: Path,
    *,
    state_file: Path | None = None,
    state_dir: Path | None = None,
    db_url: str | None = None,
    db_query_file: Path | None = None,
    account: str | None = None,
    out_dir: Path | None = None,
) -> dict[str, Any]:
    if sum(bool(x) for x in (state_file, state_dir, db_url)) != 1:
        raise EnvelopeError("reconcile-state requires exactly one of --state-file, --state-dir or --db-url")
    manifest, manifest_dir, manifest_sha = _load_manifest_file(manifest_path)
    if out_dir is not None:
        lm.ensure_out_dir(out_dir, Path(manifest.get("data_dir") or "."))

    expected: dict[str, dict[str, Any]] = {}
    source_envelopes: dict[str, dict[str, Any]] = {}
    source_integrity_errors: list[dict[str, Any]] = []
    for entry in sorted(manifest.get("accounts", []), key=lambda a: a["account_key"]):
        if not entry.get("eligible_for_import") or entry.get("g3_status") != "envelope_built":
            continue
        if not entry.get("envelope_file"):
            continue
        key = entry["account_key"]
        expected[key] = entry
        env_path = manifest_dir.joinpath(*str(entry["envelope_file"]).split("/"))
        if not env_path.is_file():
            source_integrity_errors.append({"account_key": key, "error": "source_envelope_missing"})
            continue
        raw = env_path.read_bytes()
        if entry.get("envelope_file_sha256") and sha256_bytes(raw) != entry["envelope_file_sha256"]:
            source_integrity_errors.append({"account_key": key, "error": "source_envelope_file_hash_mismatch"})
            continue
        try:
            env = decode_envelope_bytes(raw)
        except EnvelopeError as e:
            source_integrity_errors.append({"account_key": key, "error": str(e)})
            continue
        if envelope_sha256(env) != entry.get("envelope_sha256"):
            source_integrity_errors.append({"account_key": key, "error": "source_envelope_canonical_hash_mismatch"})
            continue
        source_envelopes[key] = env

    expected_keys = sorted(expected)
    destination_records: list[dict[str, Any]] = []
    destination_extras: list[str] = []
    state_kind = ""
    if state_file is not None:
        state_kind = "state_file"
        destination_records = _load_destination_file(state_file)
    elif state_dir is not None:
        state_kind = "state_dir"
        destination_records, destination_extras = _load_destination_dir(state_dir, expected_keys)
    else:
        state_kind = "db_url_read_only"
        destination_records = load_destination_from_db_export(db_url or "", db_query_file)

    # Single raw envelope states need an explicit or derivable account key.
    if len(destination_records) == 1 and destination_records[0]["account_key"] is None and destination_records[0]["account_uuid"] is None:
        if account:
            destination_records[0]["account_key"] = account
        elif len(expected_keys) == 1:
            destination_records[0]["account_key"] = expected_keys[0]
        else:
            raise EnvelopeError(
                "single-envelope state file requires --account or a manifest with exactly one importable account"
            )

    by_uuid = {
        e["account_uuid"]: k
        for k, e in expected.items()
        if e.get("account_uuid")
    }
    excluded_accounts = {
        a["account_key"]: a
        for a in manifest.get("accounts", [])
        if not a.get("eligible_for_import")
    }
    dest_by_key: dict[str, dict[str, Any]] = {}
    duplicate_destination_keys: list[dict[str, Any]] = []
    protected_in_destination: list[dict[str, Any]] = []
    unknown_destination: list[dict[str, Any]] = []
    declared_hash_mismatches: list[dict[str, Any]] = []
    invalid_destination_envelopes: list[dict[str, Any]] = []
    unowned_keys_in_destination: list[str] = []

    for rec in destination_records:
        key = rec.get("account_key")
        acc_uuid = rec.get("account_uuid")
        if key == "":
            unowned_keys_in_destination.append(rec.get("origin", "state"))
            continue
        mapped_key: str | None = None
        if isinstance(key, str) and key in expected:
            mapped_key = key
        elif isinstance(acc_uuid, str) and str(acc_uuid).lower() in by_uuid:
            mapped_key = by_uuid[str(acc_uuid).lower()]
        if mapped_key is None:
            if isinstance(key, str) and key in excluded_accounts:
                protected_in_destination.append(
                    {
                        "account_key": key,
                        "protected": bool(excluded_accounts[key].get("protected")),
                        "status": excluded_accounts[key].get("g3_status") or excluded_accounts[key].get("candidate_status"),
                        "origin": rec.get("origin"),
                    }
                )
            else:
                unknown_destination.append(
                    {
                        "account_key": key,
                        "account_uuid": acc_uuid,
                        "origin": rec.get("origin"),
                    }
                )
            continue
        if mapped_key in dest_by_key:
            duplicate_destination_keys.append({"account_key": mapped_key, "origin": rec.get("origin")})
            continue
        dest_by_key[mapped_key] = rec

    accounts_report: list[dict[str, Any]] = []
    missing_accounts: list[str] = []
    mismatches = 0
    matched = 0
    for key in expected_keys:
        entry = expected[key]
        src_env = source_envelopes.get(key)
        rec = dest_by_key.get(key)
        if rec is None:
            missing_accounts.append(key)
            accounts_report.append(
                {
                    "account_key": key,
                    "account_uuid": entry.get("account_uuid"),
                    "source_envelope_sha256": entry.get("envelope_sha256"),
                    "destination_envelope_sha256": None,
                    "hash_equal": False,
                    "semantic_equal": False,
                    "status": "missing_in_destination",
                    "diff_count": 0,
                    "diffs": [],
                }
            )
            mismatches += 1
            continue
        dest_env = rec["envelope"]
        dest_errors = validate_envelope(dest_env)
        if dest_errors:
            invalid_destination_envelopes.append(
                {"account_key": key, "origin": rec.get("origin"), "errors": dest_errors[:5]}
            )
        dest_canonical = envelope_sha256(dest_env)
        source_hash = entry.get("envelope_sha256")
        if rec.get("declared_sha256") and rec["declared_sha256"] != dest_canonical:
            declared_hash_mismatches.append(
                {
                    "account_key": key,
                    "declared_sha256": rec["declared_sha256"],
                    "computed_sha256": dest_canonical,
                }
            )
        diffs: list[dict[str, Any]] = []
        if src_env is not None:
            _diff_json(src_env, dest_env, "", diffs, limit=50)
            semantic_equal = not diffs
            hash_equal = source_hash == dest_canonical and semantic_equal
        else:
            semantic_equal = False
            hash_equal = False
        status = "match" if (semantic_equal and hash_equal and not dest_errors) else "mismatch"
        if status == "match":
            matched += 1
        else:
            mismatches += 1
        accounts_report.append(
            {
                "account_key": key,
                "account_uuid": entry.get("account_uuid"),
                "source_envelope_sha256": source_hash,
                "destination_envelope_sha256": dest_canonical,
                "hash_equal": hash_equal,
                "semantic_equal": semantic_equal,
                "declared_hash_valid": not any(m["account_key"] == key for m in declared_hash_mismatches),
                "destination_valid": not dest_errors,
                "status": status,
                "diff_count": len(diffs),
                "diffs": diffs,
            }
        )

    # Check destination excluded account values against all excluded keys
    # (protection/blocking quarantine must not be imported).
    excluded_present = []
    for rec in destination_records:
        key = rec.get("account_key")
        if isinstance(key, str) and key in excluded_accounts:
            acct = excluded_accounts[key]
            excluded_present.append(
                {
                    "account_key": key,
                    "protected": bool(acct.get("protected")),
                    "status": acct.get("g3_status") or acct.get("candidate_status"),
                }
            )

    checks: list[dict[str, Any]] = []

    def add_check(name: str, ok: bool, details: dict[str, Any]) -> None:
        checks.append({"name": name, "ok": bool(ok), "details": details})

    add_check(
        "source_envelope_integrity",
        not source_integrity_errors and len(source_envelopes) == len(expected),
        {
            "expected": len(expected),
            "valid": len(source_envelopes),
            "errors": source_integrity_errors[:50],
        },
    )
    add_check(
        "destination_coverage",
        not missing_accounts and not duplicate_destination_keys,
        {
            "expected": len(expected),
            "destination_records": len(destination_records),
            "missing": missing_accounts,
            "duplicate_destination_accounts": duplicate_destination_keys,
        },
    )
    add_check(
        "semantic_and_hash_equality",
        mismatches == 0 and not declared_hash_mismatches,
        {
            "matched": matched,
            "mismatched": mismatches,
            "missing": len(missing_accounts),
            "declared_hash_mismatches": declared_hash_mismatches,
        },
    )
    add_check(
        "destination_envelope_valid",
        not invalid_destination_envelopes,
        {"invalid": invalid_destination_envelopes},
    )
    add_check(
        "no_excluded_or_protected_accounts_in_destination",
        not excluded_present and not protected_in_destination and not unowned_keys_in_destination,
        {
            "excluded_accounts_present": excluded_present,
            "protected_in_destination": protected_in_destination,
            "empty_account_key_entries": unowned_keys_in_destination,
            "unowned_records_in_manifest": len(manifest.get("unowned_records", [])),
        },
    )
    add_check(
        "extra_destination_accounts",
        True,
        {
            "note": "extra destination accounts are allowed (for example accounts created after cutover) and reported for review",
            "extra_destination_accounts": unknown_destination[:100],
            "extra_destination_count": len(unknown_destination),
            "extra_state_dir_files": destination_extras,
        },
    )
    ok = all(c["ok"] for c in checks)
    report = {
        "schema": G3_RECONCILE_SCHEMA,
        "tool": G3_TOOL,
        "tool_version": lm.TOOL_VERSION,
        "transformation_version": manifest.get("transformation_version"),
        "envelope_schema_version": manifest.get("envelope_schema_version"),
        "source_manifest_schema": manifest.get("schema"),
        "source_manifest_sha256": manifest_sha,
        "state_source": {
            "kind": state_kind,
            "path": str(state_file) if state_file is not None else (str(state_dir) if state_dir is not None else None),
            "db_url_printed": False,
            "read_only": state_kind == "db_url_read_only",
        },
        "counts": {
            "expected_accounts": len(expected),
            "destination_records": len(destination_records),
            "matched": matched,
            "mismatched": mismatches,
            "missing": len(missing_accounts),
            "extra_destination_accounts": len(unknown_destination),
            "protected_in_destination": len(protected_in_destination),
            "excluded_accounts_in_destination": len(excluded_present),
        },
        "ok": ok,
        "checks": checks,
        "checks_passed": sum(1 for c in checks if c["ok"]),
        "checks_total": len(checks),
        "accounts": accounts_report,
        "missing_accounts": missing_accounts,
        "extra_destination_accounts": unknown_destination,
        "protected_holds": manifest.get("protected_holds", []),
        "unowned_records": manifest.get("unowned_records", []),
        "limitations": {
            "rollback": (
                "A database containing new committed gameplay writes cannot be safely "
                "rolled back to an older JSON snapshot without reconciliation; the "
                "legacy snapshot is exact only before the first accepted DB write."
            ),
            "db_engine": "optional --db-url is read-only psql SELECT/WITH over the export view; file reconciliation needs no database or secrets",
        },
    }
    if out_dir is not None:
        lm.write_json(out_dir / "g3-reconcile-report.json", report)
        lm.write_text(out_dir / "g3-reconcile-summary.txt", render_reconcile_summary(report))
    return report


# ---------------------------------------------------------------------------
# Summaries
# ---------------------------------------------------------------------------


def render_build_summary(manifest: dict[str, Any]) -> str:
    c = manifest["counts"]
    sd = manifest["source_digest"]
    lines = [
        "Legacy G3 build-envelopes summary (non-destructive, read-only source)",
        f"tool_version: {manifest['tool_version']}",
        f"transformation_version: {manifest['transformation_version']}",
        f"envelope_schema_version: {manifest['envelope_schema_version']}",
        f"data_dir: {manifest['data_dir']}",
        "",
        "Source immutability",
        f"  source_digest.files: {sd['files']} bytes: {sd['bytes']}",
        f"  corpus_sha256: {sd['corpus_sha256']}",
        f"  top_level_sha256: {sd['top_level_sha256']}",
        f"  blueprint_sha256: {sd['blueprint_sha256']}",
        f"  source unchanged after rescan: {'yes' if sd['source_unchanged'] else 'NO'}",
        "",
        "G3 envelopes",
        f"  accounts in manifest: {c['accounts_total']}",
        f"  envelopes written: {c['envelopes_written']}",
        f"  ready accounts: {c['accounts_ready']}",
        f"  protected_hold accounts (excluded): {c['accounts_protected_hold']}",
        f"  blocked accounts (excluded): {c['accounts_blocked']}",
        f"  g3 quarantined accounts: {c['g3_quarantined_accounts']}",
        f"  unowned empty-token records (quarantined, never accounts): {c['unowned_records']}",
        f"  accounts excluded from import: {c['accounts_excluded_from_import']}",
        f"  account UUID mapped: {c['account_uuid_mapped']}; unmapped placeholder: {c['account_uuid_unmapped']}",
        f"  protected holds: {c['protected_holds']}",
        "",
        "Quarantine",
        f"  total records: {c['quarantine_total']} (blocking {c['quarantine_blocking']}, nonblocking {c['quarantine_nonblocking']})",
        f"  g2 scan records: {c['g2_scan_quarantine']}; g3 transform/protected records: {c['g3_quarantine']}",
        "",
        "Safety",
        f"  strict_ok (no blocking quarantine): {'yes' if manifest['strict_ok'] else 'no'}",
        "  no database connection, import or write to data/ occurred",
        "  no passwords, credentials, enrollment tickets or secrets were generated",
        "  protected accounts and unowned records were excluded from envelope writing",
    ]
    return "\n".join(lines) + "\n"


def render_plan_summary(plan: dict[str, Any]) -> str:
    c = plan["counts"]
    lines = [
        "Legacy G3 import plan summary (dry-run only; nothing executed)",
        f"tool_version: {plan['tool_version']}",
        f"transformation_version: {plan['transformation_version']}",
        f"importer_command: {plan['importer_command']}",
        "",
        "Plan",
        f"  accounts in manifest: {c['accounts_in_manifest']}",
        f"  import commands listed: {c['commands']}",
        f"  commands requiring account UUID mapping: {c['commands_requiring_account_uuid']}",
        f"  excluded accounts: {c['excluded_accounts']} (protected_hold {c['protected_hold_excluded']}, blocked {c['blocked_excluded']})",
        f"  protected accounts included in commands: {c['protected_included']}",
        f"  unowned records excluded: {c['unowned_records_excluded']}",
        "",
        "Safety",
        "  dry-run only: no database connection and no importer command was executed",
        f"  strict_ok (no exclusions): {'yes' if plan['strict_ok'] else 'no'}",
        "  commands are repeatable by envelope content hash and import run id;",
        "  per-account transaction is handled by the Rust importer.",
        "  rollback limitation: committed DB writes cannot be rolled back to an older",
        "  JSON snapshot without reconciliation.",
    ]
    return "\n".join(lines) + "\n"


def render_reconcile_summary(report: dict[str, Any]) -> str:
    c = report["counts"]
    lines = [
        "Legacy G3 reconcile-state summary",
        f"tool_version: {report['tool_version']}",
        f"state_source: {report['state_source']['kind']}",
        f"expected accounts: {c['expected_accounts']}; destination records: {c['destination_records']}",
        f"matched: {c['matched']}; mismatched: {c['mismatched']}; missing: {c['missing']}",
        f"extra destination accounts: {c['extra_destination_accounts']}",
        f"protected/excluded in destination: {c['protected_in_destination']}/{c['excluded_accounts_in_destination']}",
        "",
        "Checks",
    ]
    for chk in report["checks"]:
        lines.append(f"  [{'ok' if chk['ok'] else 'FAIL'}] {chk['name']}")
    lines.extend(
        [
            "",
            f"result: {'ok' if report['ok'] else 'MISMATCH'}",
            "rollback limitation: a database with new committed gameplay writes cannot be",
            "rolled back to an older JSON snapshot without reconciliation.",
        ]
    )
    return "\n".join(lines) + "\n"


# ---------------------------------------------------------------------------
# CLI entry points (delegated from legacy_migrate.py)
# ---------------------------------------------------------------------------


def cli_build_envelopes(args: Any) -> int:
    data_dir = Path(args.data_dir)
    out_dir = Path(args.out_dir)
    extra: frozenset[str] = frozenset()
    reject: frozenset[str] = frozenset()
    if args.allowlist:
        extra = lm.load_name_list(Path(args.allowlist), "--allowlist")
    if args.reject:
        reject = lm.load_name_list(Path(args.reject), "--reject")
    account_map = load_account_map(Path(args.account_map)) if args.account_map else None
    manifest = build_envelopes(
        data_dir,
        out_dir,
        account_map=account_map,
        extra_allowlist=extra,
        reject_names=reject,
    )
    sys_stdout_write(render_build_summary(manifest))
    if args.strict and not manifest["strict_ok"]:
        return 1
    return 0


def cli_plan_import(args: Any) -> int:
    account_map = load_account_map(Path(args.account_map)) if args.account_map else None
    plan = build_import_plan(Path(args.manifest), Path(args.out_dir), account_map=account_map)
    sys_stdout_write(render_plan_summary(plan))
    if args.strict and not plan["strict_ok"]:
        return 1
    return 0


def cli_reconcile_state(args: Any) -> int:
    state_file = Path(args.state_file) if args.state_file else None
    state_dir = Path(args.state_dir) if args.state_dir else None
    db_query_file = Path(args.db_query_file) if args.db_query_file else None
    out_dir = Path(args.out_dir) if args.out_dir else None
    report = reconcile_state(
        Path(args.manifest),
        state_file=state_file,
        state_dir=state_dir,
        db_url=args.db_url,
        db_query_file=db_query_file,
        account=args.account,
        out_dir=out_dir,
    )
    sys_stdout_write(render_reconcile_summary(report))
    return 0 if report["ok"] else 1


def sys_stdout_write(text: str) -> None:
    import sys

    sys.stdout.write(text)

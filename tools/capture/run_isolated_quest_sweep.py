#!/usr/bin/env python3
"""Isolated, pinned-build staging runner for the quest progression sweep.

Prepares a disposable data directory that contains only the authored gameplay
datasets required by ``tinsley-server`` and ``quest_progression_framework.py``,
starts private servers bound to 127.0.0.1 on dedicated ports, and (for a full
run) executes the framework in deterministic shard waves, retries failures in
fresh isolated stages, and verifies exact 910-task coverage plus commit/dataset
provenance before writing a merged report. Each shard in a parallel wave owns
an independent staged data directory, server process, loopback port pair, and
framework output; attempt metadata and merged rows are ordered by shard index.
Full runs are bounded by shard count, parallel width, per-call framework
timeouts, retry counts, bounded replay waits, and an overall wall-clock
``--time-budget``.  ``--replay-wait-ms`` (default 80, flag omitted unless
explicitly set for backward compatibility) is forwarded to the framework on
regular attempts; ``--retry-replay-wait-ms`` (default 350, bounded) is always
forwarded for isolated failed-task retries and recorded in attempt/provenance
metadata without rewriting failed evidence.

Safety properties:
  * Never reads the official client Saved directory, manifest/pak keys, or
    account/credential files. Only allowlisted authored JSON datasets are
    copied (source is verified to be the repo data dir or a safe custom dir).
  * Never stops or reuses existing listeners. Ports are validated free,
    non-reserved, loopback-only, and the runner only terminates the exact
    server PID it spawned.
  * Sanitises all inherited ``TINSLEY_*`` environment variables before
    launching the server and never sets SAVED_DIR/MANIFEST/FORWARD/recording
    variables.
  * Refuses a full sweep when the release binaries are older than the source
    tree or when source files are dirty (unless explicitly overridden).

Usage:
  python tools/capture/run_isolated_quest_sweep.py --dry-run
  python tools/capture/run_isolated_quest_sweep.py --smoke --smoke-tasks 1001
  python tools/capture/run_isolated_quest_sweep.py --full --expect-commit 772ec2a \\
      --dataset-lock <work-dir>/dataset-lock.json

``--smoke`` writes ``smoke-report.json`` (audit-compatible pinned provenance,
``partial: true``, explicit tested ``scope`` and separate ``unrun`` complement;
never full 910-quest coverage) plus ``smoke-report.md`` and
``smoke-summary.json``.  ``quest_verification_audit.py`` accounts only the
declared scope and reports unrun tasks separately from failed/unknown rows.
"""
from __future__ import annotations

import argparse
import collections
import copy
import hashlib
import json
import math
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import g4_db_mode as dbmode  # noqa: E402

SCHEMA_VERSION = 1
EXPECTED_TASK_COUNT = 910
LOOPBACK_HOST = "127.0.0.1"

# Exactly the authored datasets consumed by tinsley-server.  Everything else
# in data/ (account saves, test captures, manifests, pak keys, recordings) is
# intentionally excluded.
REQUIRED_DATASETS = (
    "gameplay.json",
    "progression.json",
    "tasks.json",
    "drops.json",
    "case_catalog.json",
    "collection.json",
    "expose.json",
    "npcs.json",
    "patrol_monsters.json",
    "wind_roads.json",
    "business_rewards.json",
    "case_publish_tasks.json",
    "tmp_teams.json",
    "temporary_characters.json",
    "battle_attributes.json",
    "unlock.json",
)
OPTIONAL_RUNTIME_DATASETS = (
    "items.json",
    "motives.json",
    "achievements.json",
    "activity_tasks.json",
    "activity_list.json",
    "battle_data.json",
    "map_teams.json",
    "newbie.json",
    "gacha_rules.json",
)
AUTHORED_DATASETS = REQUIRED_DATASETS + OPTIONAL_RUNTIME_DATASETS
# Authored datasets consumed by ``quest_verification_audit.verify_report``.
# They must be parsed from the frozen staged copy, never re-read from the live
# source tree or the audit module's default-path fallback.
AUDIT_STAGED_DATASETS = (
    ("case_catalog.json", "catalog_doc"),
    ("npcs.json", "npcs_doc"),
    ("gameplay.json", "gameplay_doc"),
    ("progression.json", "progression_doc"),
)

# Existing project services / recorder / test defaults that must never be used.
RESERVED_PORTS = frozenset({
    40000, 41000, 8080, 18080,      # deploy_private listeners
    40100, 41100, 18180, 9010,      # recorder-soak pair + recorder HTTP/proxy
    30048,                           # default UDP relay port
    41002, 8082,                     # test_server_waits defaults
})
AUTO_GATE_PORT_START = 41120
AUTO_HTTP_PORT_START = 8120
AUTO_PORT_SCAN = 50
FAILED_STATUSES = {"failed", "error"}
# Bounds for the full sweep so a typo cannot stage hundreds of servers or hang
# indefinitely. The wall-clock budget is enforced across shard waves, shard
# retries, and task retries.
MAX_SHARD_COUNT = 16
MAX_PARALLEL_SHARDS = 4
DEFAULT_PARALLEL_SHARDS = 2
DEFAULT_TIME_BUDGET_SECONDS = 7200.0
# Per-request replay wait forwarded to the framework. 80 ms was the old fixed
# runner window, observed local sync I/O can take 104-205 ms, so isolated
# failed-task retries use a larger bounded wait (350 ms by default).
DEFAULT_REPLAY_WAIT_MS = 80
DEFAULT_RETRY_REPLAY_WAIT_MS = 350
MIN_REPLAY_WAIT_MS = 20
MAX_REPLAY_WAIT_MS = 1000

DEFAULT_SERVER_EXE = ROOT / "target/release/tinsley-server.exe"
DEFAULT_TOOLS_EXE = ROOT / "target/release/tinsley-tools.exe"
DEFAULT_FRAMEWORK = HERE / "quest_progression_framework.py"
DEFAULT_VALIDATOR = HERE / "validate_gameplay_data.py"
DEFAULT_COMPAT = ROOT / "docs/reports/quest-compatibility-report.json"
DEFAULT_TASKS = ROOT / "data/tasks.json"


class SweepError(RuntimeError):
    """A prerequisite, staging, or verification failure."""


# ---------------------------------------------------------------------------
# Small utilities
# ---------------------------------------------------------------------------

def iso_utc() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def default_scratch_root() -> Path:
    for key in ("HERMES_SCRATCH_DIR", "TMPDIR"):
        value = os.environ.get(key)
        if value:
            return Path(value)
    local = os.environ.get("LOCALAPPDATA")
    if local:
        candidate = Path(local) / "hermes" / "cache" / "scratch"
        if candidate.is_dir():
            return candidate
    return Path(tempfile.gettempdir())


def canonical_task_keys(tids) -> list[str]:
    return sorted((str(t) for t in tids), key=lambda x: (len(x), x))


def dataset_set_digest(datasets) -> str:
    """Stable digest over sorted filename -> sha256 entries."""
    lines = []
    for name in sorted(datasets):
        value = datasets[name]
        digest = value.get("sha256") if isinstance(value, dict) else value
        if not isinstance(digest, str) or len(digest) != 64:
            raise SweepError(f"invalid dataset digest for {name!r}")
        lines.append(f"{name} {digest}\n")
    return hashlib.sha256("".join(lines).encode("utf-8")).hexdigest()


def tasks_digest(task_ids) -> str:
    return hashlib.sha256(("\n".join(canonical_task_keys(task_ids))).encode("utf-8")).hexdigest()


def _tail(text: str, limit: int = 2000) -> str:
    text = (text or "").strip()
    return text if len(text) <= limit else text[-limit:]


def _budget_remaining(deadline: float, total_seconds: float, label: str) -> float:
    """Return positive seconds left in the bounded run, or fail clearly."""
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise SweepError(
            f"{label} exceeded its {total_seconds:g}s time budget; aborting bounded run"
        )
    return remaining


def validate_replay_wait_ms(value, label: str, *, allow_none: bool = False):
    """Validate a bounded per-request replay wait in milliseconds."""
    if value is None and allow_none:
        return None
    if isinstance(value, bool) or not isinstance(value, int):
        raise SweepError(
            f"{label} must be an integer number of milliseconds, got {value!r}"
        )
    if not (MIN_REPLAY_WAIT_MS <= value <= MAX_REPLAY_WAIT_MS):
        raise SweepError(
            f"{label} must be in {MIN_REPLAY_WAIT_MS}..{MAX_REPLAY_WAIT_MS} ms, got {value}"
        )
    return value


def resolve_initial_replay_wait_ms(args):
    """Return the explicitly configured initial wait, or None to omit the flag.

    ``None`` preserves backward compatibility: the runner does not pass
    ``--replay-wait-ms`` on regular/initial framework calls unless the value
    was explicitly requested (including explicit 80) or differs from the
    default.  Retry calls always pass their own bounded wait.
    """
    value = getattr(args, "replay_wait_ms", DEFAULT_REPLAY_WAIT_MS)
    if value is None:
        value = DEFAULT_REPLAY_WAIT_MS
    value = validate_replay_wait_ms(value, "--replay-wait-ms")
    explicit = bool(getattr(args, "replay_wait_ms_explicit", False))
    if not explicit and value == DEFAULT_REPLAY_WAIT_MS:
        return None
    return value


def retry_replay_wait_ms_from_args(args) -> int:
    value = getattr(args, "retry_replay_wait_ms", DEFAULT_RETRY_REPLAY_WAIT_MS)
    return validate_replay_wait_ms(value, "--retry-replay-wait-ms")


def validate_full_limits(
    *,
    shard_count: int,
    parallel_shards: int,
    shard_retries: int,
    task_retries: int,
    framework_timeout: float,
    time_budget: float,
    task_count: int,
    retry_replay_wait_ms: int = DEFAULT_RETRY_REPLAY_WAIT_MS,
) -> dict:
    """Validate and normalise bounded full-sweep limits before staging."""
    retry_replay_wait_ms = validate_replay_wait_ms(
        retry_replay_wait_ms, "retry replay wait"
    )
    if not isinstance(shard_count, int) or shard_count < 1:
        raise SweepError(f"shard count must be an integer >= 1, got {shard_count!r}")
    if shard_count > MAX_SHARD_COUNT:
        raise SweepError(
            f"shard count {shard_count} exceeds bounded maximum {MAX_SHARD_COUNT}"
        )
    if shard_count > task_count:
        raise SweepError(f"shard count {shard_count} exceeds task count {task_count}")
    if not isinstance(parallel_shards, int) or parallel_shards < 1:
        raise SweepError(f"parallel shards must be an integer >= 1, got {parallel_shards!r}")
    if parallel_shards > MAX_PARALLEL_SHARDS:
        raise SweepError(
            f"parallel shards {parallel_shards} exceeds bounded maximum {MAX_PARALLEL_SHARDS}"
        )
    if not isinstance(shard_retries, int) or shard_retries < 0:
        raise SweepError(f"shard retries must be an integer >= 0, got {shard_retries!r}")
    if not isinstance(task_retries, int) or task_retries < 0:
        raise SweepError(f"task retries must be an integer >= 0, got {task_retries!r}")
    if not math.isfinite(float(framework_timeout)) or float(framework_timeout) <= 0:
        raise SweepError(
            f"framework timeout must be a finite positive value, got {framework_timeout!r}"
        )
    if not math.isfinite(float(time_budget)) or float(time_budget) <= 0:
        raise SweepError(
            f"time budget must be a finite positive value, got {time_budget!r}"
        )
    return {
        "shard_count": shard_count,
        # A max wider than the shard count simply means one wave.
        "parallel_shards": min(parallel_shards, shard_count),
        "shard_retries": shard_retries,
        "task_retries": task_retries,
        "framework_timeout": float(framework_timeout),
        "time_budget": float(time_budget),
        "retry_replay_wait_ms": retry_replay_wait_ms,
    }


# ---------------------------------------------------------------------------
# Explicit DB-mode helpers (default file mode is untouched)
# ---------------------------------------------------------------------------

DEFAULT_DB_EXE = ROOT / "target/debug/tinsley-db.exe"
DEFAULT_BASELINE_RESULT = os.environ.get("TINSLEY_BASELINE_RESULT") or str(
    Path.home() / "tinsley-dev" / "g2-evidence" / "alpha-g1-sweep-result-2.json"
)
DB_POLICY = "operator_only"
DB_ACTOR = "operator:g4-sweep"
DB_SECOND_LOGIN_POLICIES = ("takeover", "reject")
MAX_DB_LEASE_SECS = 86400


def framework_db_extra_args(ctx, work_dir: Path) -> list:
    """Framework flags for explicit DB mode (paths only, never secrets)."""
    if not ctx.get("db"):
        return []
    tmp = ctx["db"].get("tmp_dir") or str((Path(work_dir) / "db-tmp").resolve())
    return [
        "--db-mode",
        "--db-exe", str(ctx["db"]["db_exe"]),
        "--db-tmp-dir", tmp,
        "--record-final-state",
    ]


def framework_db_env(ctx) -> dict | None:
    """TINSLEY_* env for the framework child in DB mode (server+migrator URLs)."""
    if not ctx.get("db"):
        return None
    urls = ctx["db_urls"]
    return {
        "TINSLEY_DATABASE_URL": urls["server_url"],
        "TINSLEY_MIGRATOR_DATABASE_URL": urls["migrator_url"],
    }


def server_db_env(ctx) -> dict | None:
    """Gated DB server env: storage mode + gate + URL + second-login/lease."""
    if not ctx.get("db"):
        return None
    urls = ctx["db_urls"]
    return {
        "TINSLEY_STORAGE_MODE": "postgres",
        "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
        "TINSLEY_DATABASE_URL": urls["server_url"],
        "TINSLEY_SECOND_LOGIN_POLICY": str(ctx["db"]["second_login_policy"]),
        "TINSLEY_LEASE_SECS": str(int(ctx["db"]["lease_secs"])),
    }


def server_role_env(ctx) -> dict:
    """Clean env with only the server-role DB URL (for tools/db verification)."""
    return dbmode.clean_pg_env({"TINSLEY_DATABASE_URL": ctx["db_urls"]["server_url"]})


def ensure_db_ready(args, ctx: dict, work_dir: Path) -> dict | None:
    """Create the dedicated DB if absent, migrate to schema 5, set operator policy."""
    if not ctx.get("db"):
        return None
    db = ctx["db"]
    if not db.get("tmp_dir"):
        db["tmp_dir"] = str((Path(work_dir) / "db-tmp").resolve())
    Path(db["tmp_dir"]).mkdir(parents=True, exist_ok=True)
    try:
        setup = dbmode.ensure_sweep_database(
            ctx["db_secrets"],
            database=db["database"],
            pg_bin=args.pg_bin,
            db_exe=Path(args.db_exe).resolve(),
            tools_exe=Path(args.tools_exe).resolve(),
            policy=DB_POLICY,
            actor=DB_ACTOR,
        )
        env = server_role_env(ctx)
        health = dbmode.verify_db_health(Path(args.db_exe).resolve(), env=env)
        policy = dbmode.registration_policy_get(Path(args.tools_exe).resolve(), env=env)
    except dbmode.DbModeError as e:
        raise SweepError(f"DB mode setup/verification failed: {e}") from None
    if policy.get("policy") != DB_POLICY:
        raise SweepError(
            f"DB registration policy is {policy.get('policy')!r}, expected {DB_POLICY!r}"
        )
    db["setup"] = copy.deepcopy(setup)
    db["preflight"] = {
        "checked_at": iso_utc(),
        "health": health["health"],
        "schema_version": health["schema_version"],
        "policy": policy,
    }
    return db


def db_provenance(ctx: dict):
    """Safe-to-serialize DB provenance block (no URLs/passwords/tokens)."""
    if not ctx.get("db"):
        return None
    return copy.deepcopy(ctx["db"])


# ---------------------------------------------------------------------------
# Baseline comparison
# ---------------------------------------------------------------------------

COMPARE_FIELD_GROUPS = {
    "progression": [
        "actions", "side_actions", "finish", "step_updates", "persisted_finish",
        "reconnect_checked", "reconnect_unchanged", "reconnect_duplicate_finish",
        "verification_category", "seeded_prerequisites", "fixture_assisted",
        "completion_fixture_kinds", "setup_fixture_kinds", "type20_deps",
        "world_time_driver", "item_handin_driver", "delivery_trigger_tasks",
        "delivery_trigger_fixture_kind", "fixture_writes",
    ],
    "rewards": ["reward_frames", "newcomer_chars", "newcomer_events"],
    "successor": [
        "letter_waits", "letter_23002_login_ids", "world_time_waits",
        "item_handin_waits",
    ],
}


def _norm_fixture_writes(rows):
    out = []
    for w in rows or []:
        if not isinstance(w, dict):
            out.append(w)
            continue
        out.append({
            "kind": w.get("kind"),
            "completion_affecting": bool(w.get("completion_affecting")),
            "action_id": w.get("action_id"),
            "detail": w.get("detail"),
        })
    return out


def _norm_letter_waits(rows):
    keys = (
        "action_id", "wait_type", "letter_id", "option_id", "request_cmd",
        "delivered_23002", "trigger_int_args", "delivery_trigger_task",
        "delivery_trigger_fixture",
    )
    return [{k: (r or {}).get(k) for k in keys} for r in (rows or [])]


def _norm_world_time_waits(rows):
    keys = (
        "action_id", "owner", "role", "target_minute", "request_cmd",
        "wait_step_id", "wait_step_idx", "reply_20013", "reply_20013_before_10302",
        "wait_action_progress_1", "step_advanced_in_row", "persisted_past_wait",
        "persisted_clock_exact", "persisted_clock_anchor", "reconnect_checked",
        "reconnect_state_unchanged", "reconnect_clock_safe",
    )
    return [{k: (r or {}).get(k) for k in keys} for r in (rows or [])]


def _norm_item_handin_waits(rows):
    keys = (
        "action_id", "owner", "role", "request_cmd", "cost", "wait_step_id",
        "wait_step_idx", "next_step_id", "ack_result", "ack_progress",
        "spend_frame_10212", "step_advanced_in_row", "persisted_past_wait",
        "persisted_cost_items_zero", "reconnect_checked", "reconnect_state_unchanged",
        "reconnect_cost_items_zero", "reconnect_ack_10304_count",
        "reconnect_spend_frame_10212",
    )
    out = []
    for r in rows or []:
        d = {k: (r or {}).get(k) for k in keys}
        d["grant_events"] = [
            {k: (g or {}).get(k) for k in (
                "action_id", "items", "ack_result", "ack_progress",
                "bag_change_10212", "award_10217",
            )}
            for g in ((r or {}).get("grant_events") or [])
        ]
        out.append(d)
    return out


def _norm_field(field: str, value):
    if field == "fixture_writes":
        return _norm_fixture_writes(value)
    if field == "letter_waits":
        return _norm_letter_waits(value)
    if field == "world_time_waits":
        return _norm_world_time_waits(value)
    if field == "item_handin_waits":
        return _norm_item_handin_waits(value)
    return value


def _short_json(value, limit: int = 400):
    try:
        text = json.dumps(value, sort_keys=True, default=str)
    except Exception:
        text = repr(value)
    return text if len(text) <= limit else text[:limit] + "...<truncated>"


def compare_reports_to_baseline(
    candidate_doc: dict,
    baseline_doc: dict,
    *,
    candidate_mode: str = "postgres",
    baseline_path: str | None = None,
    baseline_sha256: str | None = None,
    partial: bool = False,
) -> dict:
    """Task-by-task identity/status/progression/rewards/successor comparison.

    Compares the candidate report's final merged rows against an accepted
    baseline result document. Mismatches are recorded verbatim (never
    auto-reclassified or hidden).
    """
    base_rows = {}
    for r in baseline_doc.get("results") or []:
        if isinstance(r, dict) and r.get("task_id") is not None:
            base_rows[str(r["task_id"])] = r
    cand_rows = {}
    for r in candidate_doc.get("results") or []:
        if isinstance(r, dict) and r.get("task_id") is not None:
            cand_rows[str(r["task_id"])] = r
    base_ids = canonical_task_keys(base_rows)
    cand_ids = canonical_task_keys(cand_rows)
    base_set, cand_set = set(base_ids), set(cand_ids)
    compared_ids = [tid for tid in cand_ids if tid in base_set]
    missing_in_candidate = sorted(base_set - cand_set, key=lambda x: (len(x), x))
    extra_in_candidate = sorted(cand_set - base_set, key=lambda x: (len(x), x))

    base_prov = baseline_doc.get("provenance") or {}
    cand_prov = candidate_doc.get("provenance") or {}
    base_counts = baseline_doc.get("counts") or {}
    cand_counts = candidate_doc.get("counts") or {}

    def counts_equal(a, b):
        norm = lambda d: {str(k): int(v) for k, v in (d or {}).items() if isinstance(v, (int, float))}
        return dict(sorted(norm(a).items())) == dict(sorted(norm(b).items()))

    status_mismatches = []
    field_mismatches = []
    task_by_task = []
    group_counts = {g: 0 for g in COMPARE_FIELD_GROUPS}
    for tid in compared_ids:
        b = base_rows[tid]
        c = cand_rows[tid]
        diffs = []
        if str(b.get("status")) != str(c.get("status")):
            entry = {
                "task_id": tid,
                "baseline_status": b.get("status"),
                "candidate_status": c.get("status"),
                "baseline_reason": b.get("reason"),
                "candidate_reason": c.get("reason"),
                "baseline_errors": b.get("errors"),
                "candidate_errors": c.get("errors"),
            }
            status_mismatches.append(entry)
            diffs.append({"category": "status", "field": "status",
                          "baseline": b.get("status"), "candidate": c.get("status")})
        if str(b.get("task_type")) != str(c.get("task_type")):
            diffs.append({"category": "identity", "field": "task_type",
                          "baseline": b.get("task_type"), "candidate": c.get("task_type")})
            field_mismatches.append({"task_id": tid, "category": "identity", "field": "task_type",
                                     "baseline": b.get("task_type"), "candidate": c.get("task_type")})
        if str(b.get("status")) != "passed" and str(c.get("status")) != "passed":
            # Non-passed rows: status + reason identity is the contract.
            if b.get("reason") != c.get("reason"):
                diffs.append({"category": "status", "field": "reason",
                              "baseline": _short_json(b.get("reason")), "candidate": _short_json(c.get("reason"))})
                field_mismatches.append({"task_id": tid, "category": "status", "field": "reason",
                                         "baseline": _short_json(b.get("reason")), "candidate": _short_json(c.get("reason"))})
        else:
            for group, fields in COMPARE_FIELD_GROUPS.items():
                for field in fields:
                    bv = _norm_field(field, b.get(field))
                    cv = _norm_field(field, c.get(field))
                    if bv == cv:
                        continue
                    group_counts[group] += 1
                    diff = {
                        "category": group, "field": field,
                        "baseline": _short_json(bv), "candidate": _short_json(cv),
                    }
                    diffs.append(diff)
                    field_mismatches.append({"task_id": tid, **diff})
        task_by_task.append({
            "task_id": tid,
            "baseline_status": b.get("status"),
            "candidate_status": c.get("status"),
            "matches_baseline": not diffs,
            "diff_count": len(diffs),
            "diffs": diffs,
        })

    base_digest = base_prov.get("task_ids_digest")
    cand_digest = cand_prov.get("task_ids_digest") or tasks_digest(cand_ids)
    base_ds = base_prov.get("dataset_set_sha256")
    cand_ds = cand_prov.get("dataset_set_sha256")
    tasks_with_diffs = [t["task_id"] for t in task_by_task if not t["matches_baseline"]]
    summary = {
        "candidate_mode": candidate_mode,
        "partial": bool(partial),
        "baseline_task_count": len(base_ids),
        "candidate_task_count": len(cand_ids),
        "compared_task_count": len(compared_ids),
        "uncompared_baseline_task_count": len(missing_in_candidate),
        "counts_match": counts_equal(base_counts, cand_counts),
        "task_ids_digest_match": base_digest == cand_digest,
        "dataset_set_sha256_match": base_ds == cand_ds,
        "full_task_identity_match": (len(base_ids) == len(cand_ids) and base_set == cand_set and base_digest == cand_digest),
        "status_mismatch_count": len(status_mismatches),
        "field_mismatch_count": len(field_mismatches),
        "field_mismatch_counts_by_group": group_counts,
        "tasks_with_diffs_count": len(tasks_with_diffs),
        "tasks_with_diffs": tasks_with_diffs[:200],
        "all_status_match": not status_mismatches,
        "all_compared_fields_match": not field_mismatches,
        "identical_to_baseline": (not status_mismatches and not field_mismatches and not extra_in_candidate
                                  and not missing_in_candidate and base_digest == cand_digest),
    }
    return {
        "schema_version": 1,
        "generated": iso_utc(),
        "baseline": {
            "path": baseline_path,
            "sha256": baseline_sha256,
            "generated": baseline_doc.get("generated"),
            "tested_commit": baseline_doc.get("tested_commit"),
            "counts": base_counts,
            "task_count": base_prov.get("task_count", len(base_ids)),
            "task_ids_digest": base_digest,
            "dataset_set_sha256": base_ds,
        },
        "candidate": {
            "mode": candidate_mode,
            "generated": candidate_doc.get("generated"),
            "tested_commit": candidate_doc.get("tested_commit"),
            "counts": cand_counts,
            "task_count": len(cand_ids),
            "task_ids_digest": cand_digest,
            "dataset_set_sha256": cand_ds,
        },
        "identity": {
            "missing_in_candidate": missing_in_candidate,
            "extra_in_candidate": extra_in_candidate,
            "task_ids_digest_match": base_digest == cand_digest,
            "count_match": len(base_ids) == len(cand_ids),
            "task_type_mismatch_count": sum(
                1 for t in field_mismatches if t["field"] == "task_type"
            ),
        },
        "status": {
            "match_count": len(compared_ids) - len(status_mismatches),
            "mismatch_count": len(status_mismatches),
            "mismatches": status_mismatches,
        },
        "fields": {
            "compared_fields": COMPARE_FIELD_GROUPS,
            "mismatch_count": len(field_mismatches),
            "mismatch_counts_by_group": group_counts,
            "mismatches": field_mismatches[:500],
            "mismatch_list_truncated": len(field_mismatches) > 500,
        },
        "task_by_task": task_by_task,
        "summary": summary,
    }


def baseline_compare_summary(cmp: dict) -> dict:
    """Compact compare block safe to inline in report provenance."""
    if not cmp:
        return {}
    return {
        "baseline": cmp.get("baseline"),
        "candidate": cmp.get("candidate"),
        "identity": cmp.get("identity"),
        "status": cmp.get("status"),
        "fields_mismatch_count": (cmp.get("fields") or {}).get("mismatch_count"),
        "fields_mismatch_counts_by_group": (cmp.get("fields") or {}).get("mismatch_counts_by_group"),
        "fields_mismatches_sample": ((cmp.get("fields") or {}).get("mismatches") or [])[:50],
        "summary": cmp.get("summary"),
    }


def render_baseline_compare_markdown(cmp: dict) -> str:
    s = cmp.get("summary") or {}
    b = cmp.get("baseline") or {}
    c = cmp.get("candidate") or {}
    lines = [
        "# DB-mode sweep vs accepted baseline",
        "",
        f"Generated {cmp.get('generated')}.",
        f"Candidate mode: `{s.get('candidate_mode')}`  ",
        f"Baseline: `{b.get('path')}` (sha256 `{b.get('sha256')}`)  ",
        "",
        "| Metric | Baseline | Candidate |",
        "|---|---:|---:|",
        f"| Tasks | {s.get('baseline_task_count')} | {s.get('candidate_task_count')} |",
    ]
    for status in sorted(set(b.get("counts") or {}) | set(c.get("counts") or {})):
        lines.append(
            f"| status `{status}` | {(b.get('counts') or {}).get(status, 0)} | {(c.get('counts') or {}).get(status, 0)} |"
        )
    lines += [
        "",
        f"- task_ids_digest match: **{s.get('task_ids_digest_match')}**",
        f"- dataset_set_sha256 match: **{s.get('dataset_set_sha256_match')}**",
        f"- counts match: **{s.get('counts_match')}**",
        f"- status mismatches: **{s.get('status_mismatch_count')}**",
        f"- field mismatches: **{s.get('field_mismatch_count')}** (by group: {s.get('field_mismatch_counts_by_group')})",
        f"- tasks with diffs: **{s.get('tasks_with_diffs_count')}**",
        f"- identical_to_baseline: **{s.get('identical_to_baseline')}**",
        "",
    ]
    mism = (cmp.get("status") or {}).get("mismatches") or []
    if mism:
        lines += ["## Status mismatches", "", "| Task | Baseline | Candidate | Candidate errors |", "|---|---|---|---|"]
        for m in mism[:200]:
            errs = "; ".join(str(x) for x in (m.get("candidate_errors") or []))[:200]
            lines.append(
                f"| {m.get('task_id')} | {m.get('baseline_status')} | {m.get('candidate_status')} | {errs} |"
            )
        lines.append("")
    fm = (cmp.get("fields") or {}).get("mismatches") or []
    if fm:
        lines += ["## Field mismatches (first 100)", "", "| Task | Group | Field | Baseline | Candidate |", "|---|---|---|---|---|"]
        for m in fm[:100]:
            lines.append(
                f"| {m.get('task_id')} | {m.get('category')} | {m.get('field')} | "
                f"`{str(m.get('baseline'))[:120]}` | `{str(m.get('candidate'))[:120]}` |"
            )
        lines.append("")
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# Source data validation and staging
# ---------------------------------------------------------------------------

def resolve_source_data(path) -> Path:
    p = Path(path).resolve()
    if not p.is_dir():
        raise SweepError(f"source data directory missing: {p}")
    lowered_parts = [x.lower() for x in p.parts]
    text = str(p).lower()
    if (
        any(part in {"saved", "persistentdownloaddir"} for part in lowered_parts)
        or "silverpalacelauncherglobal" in text
        or "silver palace" in text
    ):
        raise SweepError(f"refusing official-looking source data directory: {p}")
    return p


def load_task_catalog(tasks_path: Path, compat_path: Path, expected_count: int):
    if not tasks_path.is_file():
        raise SweepError(f"tasks dataset missing: {tasks_path}")
    if not compat_path.is_file():
        raise SweepError(f"compatibility report missing: {compat_path}")
    try:
        tasks_doc = json.loads(tasks_path.read_text(encoding="utf-8"))
    except Exception as e:
        raise SweepError(f"invalid tasks JSON {tasks_path}: {e}") from e
    try:
        compat_doc = json.loads(compat_path.read_text(encoding="utf-8"))
    except Exception as e:
        raise SweepError(f"invalid compatibility report JSON {compat_path}: {e}") from e
    for key in ("tasks", "steps", "actions"):
        if not isinstance(tasks_doc.get(key), dict) or not tasks_doc[key]:
            raise SweepError(f"tasks.json missing non-empty {key!r} object")
    task_ids = canonical_task_keys(tasks_doc["tasks"].keys())
    if len(task_ids) != expected_count:
        raise SweepError(
            f"expected exactly {expected_count} authored tasks in tasks.json, found {len(task_ids)}"
        )
    compat_quests = compat_doc.get("quests")
    if not isinstance(compat_quests, list):
        raise SweepError("compatibility report missing quests list")
    compat_ids = set()
    for q in compat_quests:
        if isinstance(q, dict) and q.get("task_id") is not None:
            compat_ids.add(str(q["task_id"]))
    if compat_ids != set(task_ids):
        missing = sorted(set(task_ids) - compat_ids)[:10]
        extra = sorted(compat_ids - set(task_ids))[:10]
        raise SweepError(
            f"compatibility report/tasks.json task universe mismatch "
            f"(tasks={len(task_ids)} compat={len(compat_ids)} missing={missing} extra={extra})"
        )
    return tasks_doc, compat_doc, task_ids


def stage_isolated_data(source_data: Path, stage_data: Path) -> dict:
    """Copy only allowlisted authored datasets into a fresh stage data dir."""
    source_data = Path(source_data).resolve()
    stage_data = Path(stage_data).absolute()
    if stage_data.exists():
        if not stage_data.is_dir():
            raise SweepError(f"stage data path exists and is not a directory: {stage_data}")
        if any(stage_data.iterdir()):
            raise SweepError(f"stage data directory must be new/empty: {stage_data}")
    else:
        stage_data.mkdir(parents=True)
    if stage_data.resolve() == source_data:
        raise SweepError("stage data directory must differ from source data directory")

    missing = [name for name in AUTHORED_DATASETS if not (source_data / name).is_file()]
    if missing:
        raise SweepError(f"source data missing authored datasets: {missing}")

    datasets = {}
    for name in AUTHORED_DATASETS:
        src = source_data / name
        dst = stage_data / name
        shutil.copyfile(src, dst)
        src_hash = sha256_file(src)
        dst_hash = sha256_file(dst)
        if src_hash != dst_hash:
            raise SweepError(f"staged copy hash mismatch for {name}")
        datasets[name] = {"sha256": dst_hash, "size": dst.stat().st_size}

    # Provenance check: the stage must contain exactly the allowlist, nothing
    # else (no account saves, credentials, manifests, pak keys, captures).
    staged_names = sorted(p.name for p in stage_data.iterdir())
    expected_names = sorted(AUTHORED_DATASETS)
    if staged_names != expected_names:
        raise SweepError(
            f"stage data contents are not the allowlist: "
            f"extra={sorted(set(staged_names) - set(expected_names))} "
            f"missing={sorted(set(expected_names) - set(staged_names))}"
        )
    for name in staged_names:
        if name in {"manifest.json", "pak_keys.json", "client_urls.json"}:
            raise SweepError(f"forbidden resource/credential file staged: {name}")

    provenance = {
        "schema_version": SCHEMA_VERSION,
        "created_utc": iso_utc(),
        "source_data_dir": str(source_data),
        "staged_data_dir": str(stage_data.resolve()),
        "isolated": True,
        "allowlist": {
            "required": list(REQUIRED_DATASETS),
            "optional_runtime": list(OPTIONAL_RUNTIME_DATASETS),
        },
        "datasets": datasets,
        "dataset_set_sha256": dataset_set_digest(datasets),
        "forbidden_present": [],
    }
    return provenance


def verify_datasets_unchanged(data_dir: Path, provenance: dict, label: str) -> None:
    data_dir = Path(data_dir)
    expected = provenance["datasets"]
    for name in AUTHORED_DATASETS:
        p = data_dir / name
        if not p.is_file():
            raise SweepError(f"{label}: dataset disappeared: {name}")
        actual = sha256_file(p)
        if actual != expected[name]["sha256"]:
            raise SweepError(f"{label}: dataset hash changed for {name}: {actual} != {expected[name]['sha256']}")
    if dataset_set_digest({
        name: sha256_file(data_dir / name) for name in AUTHORED_DATASETS
    }) != provenance["dataset_set_sha256"]:
        raise SweepError(f"{label}: dataset set digest changed")


def load_frozen_audit_datasets(data_dir: Path, provenance: dict,
                               label: str = "staged audit inputs") -> dict:
    """Parse the exact hash-pinned staged datasets required by the audit.

    Reads only the isolated stage directory, checks every file against the
    digest captured in the runner provenance at staging time, and strictly
    requires a top-level JSON object.  Missing, altered, malformed, or
    non-object inputs raise ``SweepError`` instead of silently falling back to
    the live source tree or the audit's default-path lookup.
    """
    data_dir = Path(data_dir)
    datasets = (provenance or {}).get("datasets")
    if not isinstance(datasets, dict):
        raise SweepError(f"{label}: provenance missing staged dataset digests")
    frozen = {}
    for filename, key in AUDIT_STAGED_DATASETS:
        entry = datasets.get(filename)
        digest = entry.get("sha256") if isinstance(entry, dict) else entry
        if not isinstance(digest, str) or len(digest) != 64:
            raise SweepError(f"{label}: provenance missing pinned digest for {filename}")
        path = data_dir / filename
        if not path.is_file():
            raise SweepError(f"{label}: staged dataset missing: {path}")
        actual = sha256_file(path)
        if actual != digest.lower():
            raise SweepError(
                f"{label}: staged dataset hash changed for {filename}: "
                f"{actual} != {digest}"
            )
        try:
            doc = json.loads(path.read_text(encoding="utf-8"))
        except Exception as e:
            raise SweepError(f"{label}: invalid staged {filename}: {e}") from e
        if not isinstance(doc, dict):
            raise SweepError(f"{label}: staged {filename} is not a JSON object")
        frozen[key] = doc
    return frozen


def check_stage_residue(stage_data: Path) -> dict:
    """Report runtime-created files outside the allowlist (logs are expected)."""
    allowed = set(AUTHORED_DATASETS)
    unexpected = []
    for p in sorted(Path(stage_data).iterdir()):
        if p.name in allowed:
            continue
        if p.name == "logs" and p.is_dir():
            continue
        unexpected.append(p.name)
    return {"unexpected": unexpected, "logs_dir_present": (Path(stage_data) / "logs").is_dir()}


# ---------------------------------------------------------------------------
# Ports and loopback validation
# ---------------------------------------------------------------------------

def netstat_listeners() -> dict:
    """Return {port: [{'addr': ..., 'pid': ...}, ...]} for TCP listeners."""
    try:
        out = subprocess.run(
            ["netstat", "-ano"], capture_output=True, text=True, timeout=20
        ).stdout
    except Exception as e:
        raise SweepError(f"cannot inspect listeners with netstat: {e}") from e
    listeners = collections.defaultdict(list)
    for line in out.splitlines():
        parts = line.split()
        if len(parts) < 5 or not parts[0].upper().startswith("TCP") or parts[3] != "LISTENING":
            continue
        local = parts[1]
        if ":" not in local:
            continue
        addr, port_text = local.rsplit(":", 1)
        if not port_text.isdigit():
            continue
        try:
            pid = int(parts[4])
        except ValueError:
            continue
        listeners[int(port_text)].append({"addr": addr.strip("[]"), "pid": pid})
    return listeners


def _bind_probe(port: int, host: str = LOOPBACK_HOST) -> bool:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        try:
            s.bind((host, int(port)))
        except OSError:
            return False
    return True


def _check_port_basic(port: int, label: str) -> None:
    if not isinstance(port, int) or not (1024 <= port <= 65535):
        raise SweepError(f"{label} port must be in 1024..65535, got {port!r}")
    if port in RESERVED_PORTS:
        raise SweepError(f"{label} port {port} is reserved for existing project services/listeners")


def select_ports(gate_port: int = 0, http_port: int = 0, exclude=(), reserved=RESERVED_PORTS) -> tuple[int, int]:
    """Validate explicit ports or pick the first free loopback pair.

    Explicit ports must both be supplied and free; the function never stops or
    otherwise touches an existing listener.
    """
    if (gate_port == 0) != (http_port == 0):
        raise SweepError("specify both --gate-port and --http-port, or neither for auto-selection")
    exclude = set(int(x) for x in exclude)
    reserved = set(RESERVED_PORTS) | set(int(x) for x in reserved)
    listeners = netstat_listeners()

    def free(port: int, label: str) -> bool:
        if port in reserved:
            raise SweepError(f"{label} port {port} is reserved for existing project services/listeners")
        if port in exclude:
            return False
        if listeners.get(port):
            return False
        return _bind_probe(port)

    if gate_port:
        _check_port_basic(gate_port, "gateway")
        _check_port_basic(http_port, "HTTP")
        if gate_port == http_port:
            raise SweepError("gateway and HTTP ports must differ")
        if gate_port in reserved:
            raise SweepError(f"gateway port {gate_port} is reserved")
        if http_port in reserved:
            raise SweepError(f"HTTP port {http_port} is reserved")
        if gate_port in exclude or http_port in exclude:
            raise SweepError("explicit port already used by another stage")
        if listeners.get(gate_port):
            raise SweepError(f"gateway port {gate_port} is already listening; refusing to stop it")
        if listeners.get(http_port):
            raise SweepError(f"HTTP port {http_port} is already listening; refusing to stop it")
        if not _bind_probe(gate_port):
            raise SweepError(f"gateway port {gate_port} is not free on {LOOPBACK_HOST}")
        if not _bind_probe(http_port):
            raise SweepError(f"HTTP port {http_port} is not free on {LOOPBACK_HOST}")
        return gate_port, http_port

    for offset in range(AUTO_PORT_SCAN):
        gp = AUTO_GATE_PORT_START + offset
        hp = AUTO_HTTP_PORT_START + offset
        if gp == hp or gp in reserved or hp in reserved:
            continue
        if free(gp, "gateway") and free(hp, "HTTP"):
            return gp, hp
    raise SweepError(
        f"no free loopback port pair found in ranges "
        f"{AUTO_GATE_PORT_START}..{AUTO_GATE_PORT_START + AUTO_PORT_SCAN - 1} / "
        f"{AUTO_HTTP_PORT_START}..{AUTO_HTTP_PORT_START + AUTO_PORT_SCAN - 1}"
    )


# ---------------------------------------------------------------------------
# Build pin and lock verification
# ---------------------------------------------------------------------------

def _git(args: list[str]) -> str:
    r = subprocess.run(
        ["git", "-C", str(ROOT)] + args, capture_output=True, text=True, timeout=30
    )
    if r.returncode != 0:
        raise SweepError(f"git {' '.join(args)} failed: {(r.stderr or r.stdout).strip()}")
    return r.stdout.strip()


def resolve_commit(pin: str) -> str:
    if not pin:
        raise SweepError("empty expected commit")
    r = subprocess.run(
        ["git", "-C", str(ROOT), "rev-parse", "--verify", f"{pin}^{{commit}}"],
        capture_output=True, text=True, timeout=30,
    )
    if r.returncode != 0:
        raise SweepError(f"cannot resolve expected commit {pin!r}: {(r.stderr or r.stdout).strip()}")
    return r.stdout.strip()


def _newest_source(root: Path, extra_files=()):
    paths = []
    if root.is_dir():
        paths.extend(p for p in root.rglob("*") if p.is_file() and p.suffix in {".rs", ".toml"})
    paths.extend(Path(p) for p in extra_files if Path(p).is_file())
    if not paths:
        return 0, None
    newest = max(paths, key=lambda p: p.stat().st_mtime_ns)
    return newest.stat().st_mtime_ns, str(newest.relative_to(ROOT))


def collect_build_pin(
    server_exe: Path,
    tools_exe: Path,
    framework: Path,
    compat_report: Path,
    expect_commit: str = "",
    expect_server_sha256: str = "",
    expect_tools_sha256: str = "",
) -> dict:
    server_exe = Path(server_exe)
    tools_exe = Path(tools_exe)
    framework = Path(framework)
    compat_report = Path(compat_report)
    for label, path in (
        ("server binary", server_exe),
        ("tools binary", tools_exe),
        ("framework", framework),
        ("compatibility report", compat_report),
    ):
        if not path.is_file():
            raise SweepError(f"{label} missing: {path}")

    commit = _git(["rev-parse", "HEAD"])
    if expect_commit:
        expected = resolve_commit(expect_commit)
        if expected != commit:
            raise SweepError(f"HEAD {commit} does not match expected commit {expect_commit} ({expected})")

    source_paths = [
        "crates", "server", "Cargo.toml", "Cargo.lock",
        "tools/capture/quest_progression_framework.py",
        "tools/capture/test_integrated_gameplay.py",
        "tools/capture/test_server_waits.py",
    ]
    status = _git(["status", "--porcelain", "--"] + source_paths)
    dirty = [line for line in status.splitlines() if line.strip()]

    server_sha = sha256_file(server_exe)
    tools_sha = sha256_file(tools_exe)
    if expect_server_sha256 and server_sha.lower() != expect_server_sha256.strip().lower():
        raise SweepError(
            f"server binary sha256 mismatch: {server_sha} != {expect_server_sha256}"
        )
    if expect_tools_sha256 and tools_sha.lower() != expect_tools_sha256.strip().lower():
        raise SweepError(
            f"tools binary sha256 mismatch: {tools_sha} != {expect_tools_sha256}"
        )

    server_bin_mtime = server_exe.stat().st_mtime_ns
    tools_bin_mtime = tools_exe.stat().st_mtime_ns
    server_src_mtime, server_src_path = _newest_source(
        ROOT / "crates" / "tinsley-server" / "src",
        extra_files=[ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "crates" / "tinsley-server" / "Cargo.toml"],
    )
    tools_src_mtime, tools_src_path = _newest_source(
        ROOT / "crates" / "tinsley-tools" / "src",
        extra_files=[ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "crates" / "tinsley-tools" / "Cargo.toml"],
    )
    server_stale = server_bin_mtime < server_src_mtime
    tools_stale = tools_bin_mtime < tools_src_mtime

    return {
        "commit": commit,
        "commit_short": commit[:7],
        "source_clean": not dirty,
        "dirty_source_paths": dirty,
        "server_path": str(server_exe.resolve()),
        "server_sha256": server_sha,
        "tools_path": str(tools_exe.resolve()),
        "tools_sha256": tools_sha,
        "framework_sha256": sha256_file(framework),
        "compat_report_sha256": sha256_file(compat_report),
        "server_binary_mtime_ns": server_bin_mtime,
        "tools_binary_mtime_ns": tools_bin_mtime,
        "freshness": {
            "server_stale": server_stale,
            "tools_stale": tools_stale,
            "stale": server_stale or tools_stale,
            "server_newest_source": server_src_path,
            "server_newest_source_mtime_ns": server_src_mtime,
            "tools_newest_source": tools_src_path,
            "tools_newest_source_mtime_ns": tools_src_mtime,
        },
    }


def build_dataset_lock(provenance: dict, pin: dict, task_ids, expected_task_count: int) -> dict:
    return {
        "schema_version": SCHEMA_VERSION,
        "created_utc": iso_utc(),
        "dataset_set_sha256": provenance["dataset_set_sha256"],
        "datasets": {k: v["sha256"] for k, v in sorted(provenance["datasets"].items())},
        "task_count": len(task_ids),
        "expected_task_count": expected_task_count,
        "task_ids_digest": tasks_digest(task_ids),
        "commit": pin["commit"],
        "server_sha256": pin["server_sha256"],
        "tools_sha256": pin["tools_sha256"],
        "framework_sha256": pin["framework_sha256"],
        "compat_report_sha256": pin["compat_report_sha256"],
    }


def load_dataset_lock(path) -> dict:
    p = Path(path)
    if not p.is_file():
        raise SweepError(f"dataset lock missing: {p}")
    try:
        doc = json.loads(p.read_text(encoding="utf-8"))
    except Exception as e:
        raise SweepError(f"invalid dataset lock JSON {p}: {e}") from e
    if not isinstance(doc, dict):
        raise SweepError("dataset lock is not a JSON object")
    datasets = doc.get("datasets")
    if not isinstance(datasets, dict) or not datasets:
        raise SweepError("dataset lock missing datasets mapping")
    normalized = {}
    for name, value in datasets.items():
        digest = value.get("sha256") if isinstance(value, dict) else value
        if not isinstance(digest, str) or len(digest) != 64:
            raise SweepError(f"dataset lock has invalid digest for {name!r}")
        normalized[name] = digest.lower()
    expected_digest = doc.get("dataset_set_sha256") or dataset_set_digest(normalized)
    if dataset_set_digest(normalized) != expected_digest:
        raise SweepError("dataset lock dataset_set_sha256 does not match its datasets")
    doc = dict(doc)
    doc["datasets"] = normalized
    doc["dataset_set_sha256"] = expected_digest
    return doc


def verify_dataset_lock(lock: dict, provenance: dict, pin: dict, task_ids) -> None:
    if lock["dataset_set_sha256"] != provenance["dataset_set_sha256"]:
        raise SweepError(
            f"dataset set digest mismatch: staged {provenance['dataset_set_sha256']} != lock {lock['dataset_set_sha256']}"
        )
    staged = {k: v["sha256"] for k, v in provenance["datasets"].items()}
    if staged != lock["datasets"]:
        raise SweepError("staged dataset hashes do not match dataset lock")
    if "commit" in lock and lock["commit"] != pin["commit"]:
        raise SweepError(f"pinned commit mismatch: {pin['commit']} != lock {lock['commit']}")
    for field, pin_field in (
        ("server_sha256", "server_sha256"),
        ("tools_sha256", "tools_sha256"),
        ("framework_sha256", "framework_sha256"),
        ("compat_report_sha256", "compat_report_sha256"),
    ):
        if field in lock and lock[field] != pin[pin_field]:
            raise SweepError(f"{field} mismatch against dataset lock")
    if "task_count" in lock and int(lock["task_count"]) != len(task_ids):
        raise SweepError(f"task count mismatch against dataset lock: {len(task_ids)} != {lock['task_count']}")
    if "task_ids_digest" in lock and lock["task_ids_digest"] != tasks_digest(task_ids):
        raise SweepError("task id set digest mismatch against dataset lock")


# ---------------------------------------------------------------------------
# Isolated server stage
# ---------------------------------------------------------------------------

def build_server_env(stage_data: Path, gate_port: int, http_port: int, extra_env: dict | None = None) -> dict:
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TINSLEY_")}
    env.update({
        "TINSLEY_DATA_DIR": str(Path(stage_data).resolve()),
        "TINSLEY_GATE_HOST": LOOPBACK_HOST,
        "TINSLEY_PUBLIC_HOST": LOOPBACK_HOST,
        "TINSLEY_HTTP_HOST": LOOPBACK_HOST,
        "TINSLEY_GATE_PORT": str(gate_port),
        "TINSLEY_PUBLIC_GATE_PORT": str(gate_port),
        "TINSLEY_HTTP_PORT": str(http_port),
        "RUST_LOG": "info",
    })
    # Explicit DB mode only: gated PostgreSQL storage variables are merged in
    # here and never written to argv, logs, or provenance (URLs are secrets).
    if extra_env:
        env.update(extra_env)
    # Deliberately absent: TINSLEY_SAVED_DIR, TINSLEY_MANIFEST,
    # TINSLEY_GATE_FORWARD, TINSLEY_UDP_*, TINSLEY_PROBE_FILE,
    # TINSLEY_RECORD_PROFILE, TINSLEY_FINISHED_PT.
    return env


def wait_for_owned_listener(proc, gate_port: int, http_port: int, timeout: float = 20.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            raise SweepError(f"isolated server exited during startup with rc={proc.returncode}")
        listeners = netstat_listeners()

        def owned(port):
            entries = listeners.get(port, [])
            return bool(entries) and all(
                e["pid"] == proc.pid and e["addr"] == LOOPBACK_HOST for e in entries
            )

        if owned(gate_port) and owned(http_port):
            return
        time.sleep(0.2)
    raise SweepError(
        f"timed out waiting for isolated server pid={proc.pid} on "
        f"{LOOPBACK_HOST}:{gate_port}/{http_port}"
    )


class IsolatedStage:
    def __init__(self, work_dir: Path, name: str, source_data: Path):
        self.work_dir = Path(work_dir)
        self.name = name
        self.root = self.work_dir / name
        self.data_dir = self.root / "data"
        self.log_path = self.root / "server.log"
        self.provenance_path = self.root / "provenance.json"
        self.source_data = Path(source_data)
        self.provenance = None
        self.proc = None
        self.log_handle = None
        self.ports = None

    def prepare(self) -> dict:
        self.root.mkdir(parents=True, exist_ok=True)
        if self.data_dir.exists() and any(self.data_dir.iterdir()):
            raise SweepError(f"stage data dir must be new/empty: {self.data_dir}")
        prov = stage_isolated_data(self.source_data, self.data_dir)
        prov["stage"] = {
            "name": self.name,
            "root": str(self.root.resolve()),
            "data_dir": str(self.data_dir.resolve()),
            "server_log": str(self.log_path.resolve()),
        }
        self.provenance = prov
        self.provenance_path.write_text(json.dumps(prov, indent=1), encoding="utf-8")
        return prov

    def start(self, server_exe: Path, gate_port: int, http_port: int, timeout: float = 20.0, extra_env: dict | None = None) -> None:
        if self.proc is not None:
            raise SweepError(f"stage {self.name}: server already started")
        env = build_server_env(self.data_dir, gate_port, http_port, extra_env=extra_env)
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        self.log_handle = open(self.log_path, "wb")
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        proc = subprocess.Popen(
            [str(server_exe)],
            cwd=str(ROOT),
            env=env,
            stdout=self.log_handle,
            stderr=subprocess.STDOUT,
            creationflags=flags,
        )
        self.proc = proc
        self.ports = (gate_port, http_port)
        try:
            wait_for_owned_listener(proc, gate_port, http_port, timeout=timeout)
        except Exception:
            self.stop()
            raise

    def stop(self):
        proc = self.proc
        rc = None
        if proc is not None:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)
            rc = proc.returncode
            self.proc = None
        if self.log_handle is not None:
            try:
                self.log_handle.close()
            except Exception:
                pass
            self.log_handle = None
        return rc

    def log_tail(self, limit: int = 1500) -> str:
        try:
            return _tail(self.log_path.read_text(encoding="utf-8", errors="replace"), limit)
        except Exception:
            return ""


# ---------------------------------------------------------------------------
# Framework invocation and deterministic merge helpers
# ---------------------------------------------------------------------------

def _kill_process_tree(proc) -> None:
    """Kill the framework process and any replay children it spawned."""
    pid = getattr(proc, "pid", None)
    if os.name == "nt" and pid:
        try:
            subprocess.run(
                ["taskkill", "/F", "/T", "/PID", str(pid)],
                capture_output=True, text=True, timeout=15,
            )
        except Exception:
            pass
    elif pid:
        try:
            os.killpg(os.getpgid(pid), signal.SIGKILL)
        except Exception:
            pass
    try:
        if proc.poll() is None:
            proc.kill()
    except Exception:
        pass
    try:
        proc.wait(timeout=5)
    except Exception:
        pass


def run_framework(
    framework: Path,
    tools_exe: Path,
    port: int,
    data_dir: Path,
    out_json: Path,
    out_md: Path,
    *,
    shard_index: int = 0,
    shard_count: int = 1,
    task: str | None = None,
    timeout: float = 1800.0,
    replay_wait_ms: int | None = None,
    extra_args: list[str] | None = None,
    env_extra: dict[str, str] | None = None,
) -> dict:
    out_json = Path(out_json)
    out_md = Path(out_md)
    out_json.parent.mkdir(parents=True, exist_ok=True)
    for p in (out_json, out_md):
        if p.exists():
            p.unlink()
    cmd = [
        sys.executable, str(framework),
        "--port", str(port),
        "--data-dir", str(data_dir),
        "--tools-exe", str(tools_exe),
        "--out-json", str(out_json),
        "--out-md", str(out_md),
    ]
    if replay_wait_ms is not None:
        wait_ms = validate_replay_wait_ms(replay_wait_ms, "framework --replay-wait-ms")
        cmd += ["--replay-wait-ms", str(wait_ms)]
    if task is not None:
        cmd += ["--task", str(task)]
    elif shard_count > 1:
        cmd += ["--shard-count", str(shard_count), "--shard-index", str(shard_index)]
    if extra_args:
        cmd += [str(x) for x in extra_args]
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TINSLEY_")}
    # Explicit DB mode only: DB URL variables are passed to the framework via
    # its child environment (never argv, never printed, never in provenance).
    if env_extra:
        env.update(env_extra)
    started = time.time()
    popen_kwargs = {
        "cwd": str(ROOT),
        "env": env,
        "stdout": subprocess.PIPE,
        "stderr": subprocess.PIPE,
        "text": True,
    }
    if os.name == "nt":
        popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    else:
        popen_kwargs["start_new_session"] = True
    proc = subprocess.Popen(cmd, **popen_kwargs)
    try:
        stdout, stderr = proc.communicate(timeout=timeout)
        timed_out = False
    except subprocess.TimeoutExpired:
        timed_out = True
        _kill_process_tree(proc)
        try:
            stdout, stderr = proc.communicate(timeout=5)
        except Exception:
            stdout, stderr = "", ""
    duration = round(time.time() - started, 3)
    if isinstance(stdout, bytes):
        stdout = stdout.decode(errors="replace")
    if isinstance(stderr, bytes):
        stderr = stderr.decode(errors="replace")
    if timed_out:
        return {
            "ok": False,
            "error": f"framework timed out after {timeout}s",
            "duration_seconds": duration,
            "returncode": None,
            "stdout_tail": _tail(stdout or ""),
            "stderr_tail": _tail(stderr or ""),
        }
    result = {
        "ok": proc.returncode == 0,
        "returncode": proc.returncode,
        "duration_seconds": duration,
        "stdout_tail": _tail(stdout or ""),
        "stderr_tail": _tail(stderr or ""),
        "out_json": str(out_json),
        "out_md": str(out_md),
        "doc": None,
    }
    if proc.returncode != 0:
        result["error"] = f"framework exited rc={proc.returncode}"
        return result
    if not out_json.is_file():
        result["ok"] = False
        result["error"] = f"framework did not produce {out_json}"
        return result
    try:
        doc = json.loads(out_json.read_text(encoding="utf-8"))
    except Exception as e:
        result["ok"] = False
        result["error"] = f"framework output is not valid JSON: {e}"
        return result
    result["doc"] = doc
    result["out_sha256"] = sha256_file(out_json)
    return result


def validate_result_rows(doc, label: str, *, allow_partial: bool = False):
    """Validate a framework document's row uniqueness and declared counts."""
    if not isinstance(doc, dict):
        raise SweepError(f"{label}: result document is not an object")
    if doc.get("partial") and not allow_partial:
        raise SweepError(f"{label}: report is marked partial")
    results = doc.get("results")
    if not isinstance(results, list):
        raise SweepError(f"{label}: report missing results list")
    rows = {}
    for idx, row in enumerate(results):
        if not isinstance(row, dict) or row.get("task_id") is None:
            raise SweepError(f"{label}: row {idx} missing task_id")
        tid = str(row["task_id"])
        if tid in rows:
            raise SweepError(f"{label}: duplicate task_id {tid}")
        rows[tid] = row
    declared = doc.get("counts")
    if declared is not None:
        if not isinstance(declared, dict):
            raise SweepError(f"{label}: declared counts is not an object")
        actual = collections.Counter(str(r.get("status")) for r in rows.values())
        normalized = {str(k): int(v) for k, v in declared.items() if isinstance(v, (int, float))}
        if normalized != dict(actual):
            raise SweepError(f"{label}: declared counts {normalized} != actual {dict(actual)}")
    return rows


def validate_shard_document(doc, expected_ids, label: str) -> dict:
    rows = validate_result_rows(doc, label)
    expected = set(str(x) for x in expected_ids)
    missing = sorted(expected - set(rows))
    extra = sorted(set(rows) - expected)
    if missing or extra:
        raise SweepError(
            f"{label}: shard coverage mismatch missing={missing[:20]} extra={extra[:20]}"
        )
    return rows


def validate_task_document(doc, task_id: str, label: str) -> dict:
    rows = validate_result_rows(doc, label)
    tid = str(task_id)
    if set(rows) != {tid}:
        raise SweepError(f"{label}: expected only task {tid}, got {sorted(rows)[:10]}")
    row = rows[tid]
    if str(row.get("task_id")) != tid:
        raise SweepError(f"{label}: row task_id mismatch")
    return row


def plan_shards(task_ids, shard_count: int) -> dict[int, list[str]]:
    ids = canonical_task_keys(task_ids)
    if shard_count < 1:
        raise SweepError(f"shard count must be >= 1, got {shard_count}")
    if shard_count > len(ids):
        raise SweepError(f"shard count {shard_count} exceeds task count {len(ids)}")
    plan = {i: [] for i in range(shard_count)}
    for index, tid in enumerate(ids):
        plan[index % shard_count].append(tid)
    return plan


def plan_shard_batches(pending, parallel_shards: int) -> list[list[int]]:
    """Group pending shard indices into deterministic bounded batches."""
    if not isinstance(parallel_shards, int) or parallel_shards < 1:
        raise SweepError(f"parallel shards must be >= 1, got {parallel_shards!r}")
    ordered = sorted(int(x) for x in pending)
    return [ordered[i:i + parallel_shards] for i in range(0, len(ordered), parallel_shards)]


def shard_stage_name(round_no: int, shard_index: int) -> str:
    """Deterministic, unique stage directory name for a shard attempt."""
    if round_no == 0:
        return "stage-main" if shard_index == 0 else f"stage-shard-{shard_index}"
    return f"stage-shard-retry-{round_no}-{shard_index}"


def merge_shard_rows(shard_docs: dict, task_ids, shard_count: int) -> dict:
    ids = canonical_task_keys(task_ids)
    plan = plan_shards(ids, shard_count)
    merged = {}
    for idx in range(shard_count):
        if idx not in shard_docs or shard_docs[idx] is None:
            raise SweepError(f"missing shard document {idx}")
        rows = validate_shard_document(shard_docs[idx], plan[idx], f"shard {idx}")
        for tid, row in rows.items():
            if tid in merged:
                raise SweepError(f"duplicate task {tid} across shards")
            merged[tid] = row
    expected = set(ids)
    if set(merged) != expected:
        raise SweepError(
            f"merged coverage mismatch: missing={sorted(expected - set(merged))[:20]} "
            f"extra={sorted(set(merged) - expected)[:20]}"
        )
    if len(merged) != len(ids):
        raise SweepError(f"merged task count {len(merged)} != {len(ids)}")
    return merged


def apply_overrides(rows_by_id: dict, overrides: dict, allowed_ids, label: str) -> dict:
    allowed = set(str(x) for x in allowed_ids)
    updated = dict(rows_by_id)
    for tid, row in overrides.items():
        tid = str(tid)
        if tid not in allowed:
            raise SweepError(f"{label}: override for non-retryable task {tid}")
        if tid not in updated:
            raise SweepError(f"{label}: override for unknown task {tid}")
        if not isinstance(row, dict) or str(row.get("task_id")) != tid:
            raise SweepError(f"{label}: override row task_id mismatch for {tid}")
        updated[tid] = row
    return updated


def ordered_results(rows_by_id: dict, task_ids):
    ids = canonical_task_keys(task_ids)
    if set(rows_by_id) != set(ids):
        raise SweepError("result set does not match canonical task universe")
    ordered = [rows_by_id[tid] for tid in ids]
    counts = collections.Counter(str(r.get("status")) for r in ordered)
    return ordered, dict(sorted(counts.items()))


# ---------------------------------------------------------------------------
# Partial (smoke) report scope + audit-compatible provenance
# ---------------------------------------------------------------------------

SMOKE_SCOPE_KIND = "smoke_task_subset"


def build_scope_block(scope_ids, all_task_ids, kind: str = SMOKE_SCOPE_KIND) -> dict:
    """Declare the exact tested subset and the digest of the unrun complement.

    ``all_task_ids`` is always the full authored 910-task universe so the
    report's provenance stays identical to a full sweep while ``task_ids``
    names only the rows actually run and returned.
    """
    all_ids = canonical_task_keys(all_task_ids)
    scope = canonical_task_keys(scope_ids)
    if not scope:
        raise SweepError("scope must name at least one task")
    if len(set(scope)) != len(scope):
        raise SweepError("scope contains duplicate task ids")
    if len(set(all_ids)) != len(all_ids):
        raise SweepError("authored task universe contains duplicate task ids")
    unknown = sorted(set(scope) - set(all_ids))
    if unknown:
        raise SweepError(f"scope tasks not in authored task universe: {unknown[:10]}")
    scope_set = set(scope)
    unrun = [tid for tid in all_ids if tid not in scope_set]
    return {
        "kind": kind,
        "task_ids": scope,
        "task_count": len(scope),
        "task_ids_digest": tasks_digest(scope),
        "universe_task_count": len(all_ids),
        "universe_task_ids_digest": tasks_digest(all_ids),
        "unrun": {
            "count": len(unrun),
            "task_ids_digest": tasks_digest(unrun),
        },
    }


def build_smoke_report(
    *,
    pin: dict,
    provenance: dict,
    all_task_ids,
    scope_ids,
    rows_by_id: dict,
    validator: dict,
    stage: dict,
    warnings,
    generated: str | None = None,
    replay_wait: dict | None = None,
) -> dict:
    """Build a partial smoke report using the full sweep's pinned provenance.

    The report is explicitly marked partial, names the exact actual row ids,
    and carries the same build/dataset/task-universe provenance fields the
    audit requires for runtime-provenance certification.  It is never a full
    910-task result document.
    """
    all_ids = canonical_task_keys(all_task_ids)
    scope = build_scope_block(scope_ids, all_ids)
    scope_ids_set = set(scope["task_ids"])
    if set(rows_by_id) != scope_ids_set:
        missing = sorted(scope_ids_set - set(rows_by_id))
        extra = sorted(set(rows_by_id) - scope_ids_set)
        raise SweepError(
            f"smoke rows do not match declared scope: missing={missing[:10]} extra={extra[:10]}"
        )
    results = [rows_by_id[tid] for tid in scope["task_ids"]]
    counts = collections.Counter(str(r.get("status")) for r in results)
    return {
        "schema_version": SCHEMA_VERSION,
        "generated": generated or iso_utc(),
        "mode": "smoke",
        "partial": True,
        "full_sweep": False,
        "tested_commit": pin["commit"],
        "tested_commit_short": pin["commit_short"],
        "scope": scope,
        "unrun": {
            "count": scope["unrun"]["count"],
            "task_ids_digest": scope["unrun"]["task_ids_digest"],
            "excluded_from_categories": True,
        },
        "counts": dict(sorted(counts.items())),
        "results": results,
        "provenance": {
            "schema_version": SCHEMA_VERSION,
            "runner": "tools/capture/run_isolated_quest_sweep.py",
            "mode": "smoke",
            "partial": True,
            "build": pin,
            "datasets": {k: v["sha256"] for k, v in sorted(provenance["datasets"].items())},
            "dataset_set_sha256": provenance["dataset_set_sha256"],
            "task_count": len(all_ids),
            "task_ids_digest": tasks_digest(all_ids),
            "scope": scope,
            "stage": stage,
            "validator": validator,
            "warnings": list(warnings),
            **({"replay_wait": replay_wait} if replay_wait is not None else {}),
        },
    }


def verify_partial_report(
    report: dict,
    tasks_doc: dict,
    compat_doc: dict,
    provenance: dict,
    pin: dict,
    scope_ids,
    expected_task_count: int,
    *,
    catalog_doc=None,
    npcs_doc=None,
    gameplay_doc=None,
    progression_doc=None,
    label: str = "smoke report",
) -> dict:
    """Strictly verify a scoped partial report against its pin and scope.

    Unlike ``verify_merged_report`` this accepts the explicit partial scope,
    but still requires exact row coverage of that scope, matching scope/unrun
    digests, the same immutable build/dataset pin as a full sweep, and a clean
    quest-verification audit where unrun tasks are accounted separately.
    """
    if not isinstance(report, dict):
        raise SweepError(f"{label}: report is not an object")
    if report.get("partial") is not True:
        raise SweepError(f"{label}: report must be marked partial")
    if report.get("mode") != "smoke":
        raise SweepError(f"{label}: mode must be 'smoke', got {report.get('mode')!r}")
    if report.get("full_sweep") is not False:
        raise SweepError(f"{label}: partial report must declare full_sweep=false")

    all_ids = canonical_task_keys((tasks_doc.get("tasks") or {}).keys())
    if len(all_ids) != expected_task_count:
        raise SweepError(f"expected {expected_task_count} tasks, found {len(all_ids)}")
    if set(all_ids) != {
        str(q.get("task_id")) for q in compat_doc.get("quests", []) if isinstance(q, dict)
    }:
        raise SweepError("compatibility report/tasks.json mismatch during partial verification")
    expected_scope = canonical_task_keys(scope_ids)
    if len(set(expected_scope)) != len(expected_scope) or not expected_scope:
        raise SweepError(f"{label}: expected scope is empty or has duplicates")

    scope = report.get("scope")
    if not isinstance(scope, dict):
        raise SweepError(f"{label}: missing scope object")
    if scope.get("kind") != SMOKE_SCOPE_KIND:
        raise SweepError(f"{label}: unexpected scope kind {scope.get('kind')!r}")
    if scope.get("task_ids") != expected_scope:
        raise SweepError(
            f"{label}: scope task_ids mismatch: {scope.get('task_ids')!r} != {expected_scope!r}"
        )
    if scope.get("task_count") != len(expected_scope):
        raise SweepError(
            f"{label}: scope task_count {scope.get('task_count')!r} != {len(expected_scope)}"
        )
    if scope.get("task_ids_digest") != tasks_digest(expected_scope):
        raise SweepError(f"{label}: scope task_ids_digest mismatch")
    if scope.get("universe_task_count") != expected_task_count:
        raise SweepError(
            f"{label}: scope universe_task_count {scope.get('universe_task_count')!r} != {expected_task_count}"
        )
    if scope.get("universe_task_ids_digest") != tasks_digest(all_ids):
        raise SweepError(f"{label}: scope universe_task_ids_digest mismatch")
    expected_unrun = [tid for tid in all_ids if tid not in set(expected_scope)]
    scope_unrun = scope.get("unrun")
    if not isinstance(scope_unrun, dict):
        raise SweepError(f"{label}: scope unrun block missing")
    if scope_unrun.get("count") != len(expected_unrun):
        raise SweepError(
            f"{label}: unrun count {scope_unrun.get('count')!r} != {len(expected_unrun)}"
        )
    if scope_unrun.get("task_ids_digest") != tasks_digest(expected_unrun):
        raise SweepError(f"{label}: unrun task_ids_digest mismatch")
    top_unrun = report.get("unrun")
    if isinstance(top_unrun, dict):
        if top_unrun.get("count") != len(expected_unrun):
            raise SweepError(f"{label}: top-level unrun count mismatch")
        if top_unrun.get("task_ids_digest") != tasks_digest(expected_unrun):
            raise SweepError(f"{label}: top-level unrun task_ids_digest mismatch")

    rows = validate_result_rows(report, label, allow_partial=True)
    if set(rows) != set(expected_scope):
        missing = sorted(set(expected_scope) - set(rows))
        extra = sorted(set(rows) - set(expected_scope))
        raise SweepError(
            f"{label}: result rows do not match declared scope missing={missing[:10]} extra={extra[:10]}"
        )
    ordered = [rows[tid] for tid in expected_scope]
    counts = collections.Counter(str(r.get("status")) for r in ordered)
    counts = dict(sorted(counts.items()))
    if report.get("counts") != counts:
        raise SweepError(f"{label}: declared counts mismatch: {report.get('counts')!r} != {counts!r}")
    if report.get("tested_commit") != pin["commit"]:
        raise SweepError(f"{label}: tested_commit does not match pinned commit")
    if report.get("tested_commit_short") not in (None, pin["commit_short"]):
        raise SweepError(f"{label}: tested_commit_short does not match pinned commit")

    prov = report.get("provenance")
    if not isinstance(prov, dict):
        raise SweepError(f"{label}: missing report provenance object")
    if prov.get("schema_version") != SCHEMA_VERSION:
        raise SweepError(f"{label}: report provenance schema_version mismatch")
    if prov.get("runner") != "tools/capture/run_isolated_quest_sweep.py":
        raise SweepError(f"{label}: report provenance runner mismatch")
    if prov.get("mode") != "smoke" or prov.get("partial") is not True:
        raise SweepError(f"{label}: report provenance must declare smoke/partial")
    build = prov.get("build")
    if not isinstance(build, dict):
        raise SweepError(f"{label}: report provenance build pin missing")
    for field in (
        "commit", "commit_short", "server_sha256", "tools_sha256",
        "framework_sha256", "compat_report_sha256",
        "source_clean", "dirty_source_paths", "freshness",
    ):
        if build.get(field) != pin.get(field):
            raise SweepError(f"{label}: build pin {field} does not match expected pin")
    expected_datasets = {k: v["sha256"] for k, v in provenance["datasets"].items()}
    if prov.get("datasets") != expected_datasets:
        raise SweepError(f"{label}: report provenance dataset hashes mismatch")
    if prov.get("dataset_set_sha256") != provenance["dataset_set_sha256"]:
        raise SweepError(f"{label}: report provenance dataset_set_sha256 mismatch")
    if prov.get("task_count") != expected_task_count:
        raise SweepError(
            f"{label}: provenance task_count {prov.get('task_count')!r} != {expected_task_count}"
        )
    if prov.get("task_ids_digest") != tasks_digest(all_ids):
        raise SweepError(f"{label}: provenance task_ids_digest mismatch")

    audit_summary = None
    try:
        import quest_verification_audit as audit  # same directory, standalone
        audit_report = audit.verify_report(
            report,
            compat_doc=compat_doc,
            tasks_doc=tasks_doc,
            catalog_doc=catalog_doc or {},
            npcs_doc=npcs_doc or {},
            gameplay_doc=gameplay_doc,
            progression_doc=progression_doc,
        )
        errors = audit_report.get("integrity", {}).get("errors", [])
        if errors:
            raise SweepError(f"quest verification audit errors: {errors[:10]}")
        if audit_report.get("total") != len(expected_scope):
            raise SweepError(
                f"quest verification audit scope total {audit_report.get('total')} != {len(expected_scope)}"
            )
        audit_scope = audit_report.get("scope") or {}
        if not audit_scope.get("declared") or audit_scope.get("valid") is not True:
            raise SweepError(f"quest verification audit did not validate partial scope: {audit_scope.get('problems')}")
        audit_unrun = audit_report.get("unrun") or {}
        if audit_unrun.get("count") != len(expected_unrun):
            raise SweepError(
                f"quest verification audit unrun count {audit_unrun.get('count')} != {len(expected_unrun)}"
            )
        if audit_unrun.get("task_ids_digest") != tasks_digest(expected_unrun):
            raise SweepError("quest verification audit unrun digest mismatch")
        if sum((audit_report.get("categories") or {}).values()) != len(expected_scope):
            raise SweepError("quest verification audit categories do not sum to scoped task count")
        audit_summary = {
            "ok": True,
            "total": audit_report.get("total"),
            "categories": audit_report.get("categories"),
            "scope": audit_scope,
            "unrun": audit_unrun,
            "warnings": audit_report.get("integrity", {}).get("warnings", []),
        }
    except ImportError:
        audit_summary = {"ok": False, "skipped": "quest_verification_audit.py not importable"}
    return {
        "task_count": len(ordered),
        "counts": counts,
        "unrun": {
            "count": len(expected_unrun),
            "task_ids_digest": tasks_digest(expected_unrun),
        },
        "audit": audit_summary,
    }


def render_smoke_markdown(report: dict, verification: dict | None = None) -> str:
    scope = report["scope"]
    counts = report["counts"]
    prov = report["provenance"]
    lines = [
        "# Isolated quest smoke results (partial subset)",
        "",
        f"Generated {report['generated']} from isolated loopback stage.",
        f"Tested commit: `{report['tested_commit']}`  ",
        f"Dataset set sha256: `{prov['dataset_set_sha256']}`  ",
        (
            f"Scope: {scope['task_count']} of {scope['universe_task_count']} authored tasks "
            f"tested; **not a full sweep**  "
        ),
        (
            f"Unrun tasks: {scope['unrun']['count']} "
            "(no result row; excluded from status counts and audit categories)"
        ),
        "",
        "| Status | Tested quests |",
        "|---|---:|",
    ]
    for k in sorted(counts):
        lines.append(f"| {k} | {counts[k]} |")
    lines += [
        "",
        f"Tested task ids: {', '.join(scope['task_ids'])}",
        "",
        "Protocol-level isolated simulation; not real-client verification.",
        "",
    ]
    return "\n".join(lines)


def render_markdown(report: dict) -> str:
    counts = report["counts"]
    prov = report["provenance"]
    lines = [
        "# Isolated quest progression sweep results",
        "",
        f"Generated {report['generated']} from isolated loopback stage.",
        f"Tested commit: `{report['tested_commit']}`  ",
        f"Dataset set sha256: `{prov['dataset_set_sha256']}`  ",
        f"Tasks: {prov['task_count']} (exact unique coverage verified)",
        "",
        "| Status | Quests |",
        "|---|---:|",
    ]
    for k in sorted(counts):
        lines.append(f"| {k} | {counts[k]} |")
    lines += [
        "",
        "Protocol-level isolated simulation; not real-client verification.",
        "",
    ]
    return "\n".join(lines)


def verify_merged_report(report: dict, tasks_doc: dict, compat_doc: dict, provenance: dict,
                         pin: dict, expected_task_count: int, catalog_doc=None, npcs_doc=None,
                         gameplay_doc=None, progression_doc=None) -> dict:
    ids = canonical_task_keys((tasks_doc.get("tasks") or {}).keys())
    if len(ids) != expected_task_count:
        raise SweepError(f"expected {expected_task_count} tasks, found {len(ids)}")
    if set(ids) != {str(q.get("task_id")) for q in compat_doc.get("quests", []) if isinstance(q, dict)}:
        raise SweepError("compatibility report/tasks.json mismatch during final verification")
    rows = validate_result_rows(report, "merged report")
    if set(rows) != set(ids):
        raise SweepError("merged report does not cover exact task universe")
    ordered, counts = ordered_results(rows, ids)
    if report.get("counts") != counts:
        raise SweepError(f"merged declared counts mismatch: {report.get('counts')} != {counts}")
    if report.get("tested_commit") != pin["commit"]:
        raise SweepError("merged tested_commit does not match pinned commit")
    prov = report.get("provenance") or {}
    if prov.get("dataset_set_sha256") != provenance["dataset_set_sha256"]:
        raise SweepError("merged dataset_set_sha256 mismatch")
    if prov.get("datasets") != {k: v["sha256"] for k, v in provenance["datasets"].items()}:
        raise SweepError("merged dataset hashes mismatch")
    if prov.get("build", {}).get("server_sha256") != pin["server_sha256"]:
        raise SweepError("merged server binary hash mismatch")
    if prov.get("build", {}).get("tools_sha256") != pin["tools_sha256"]:
        raise SweepError("merged tools binary hash mismatch")
    if prov.get("build", {}).get("commit") != pin["commit"]:
        raise SweepError("merged build commit mismatch")

    audit_summary = None
    try:
        import quest_verification_audit as audit  # same directory, standalone
        audit_report = audit.verify_report(
            report,
            compat_doc=compat_doc,
            tasks_doc=tasks_doc,
            catalog_doc=catalog_doc or {},
            npcs_doc=npcs_doc or {},
            gameplay_doc=gameplay_doc,
            progression_doc=progression_doc,
        )
        errors = audit_report.get("integrity", {}).get("errors", [])
        if errors:
            raise SweepError(f"quest verification audit errors: {errors[:10]}")
        if audit_report.get("total") != expected_task_count:
            raise SweepError(
                f"quest verification audit universe {audit_report.get('total')} != {expected_task_count}"
            )
        audit_summary = {
            "ok": True,
            "total": audit_report.get("total"),
            "categories": audit_report.get("categories"),
            "warnings": audit_report.get("integrity", {}).get("warnings", []),
        }
    except ImportError:
        audit_summary = {"ok": False, "skipped": "quest_verification_audit.py not importable"}
    return {
        "task_count": len(ordered),
        "counts": counts,
        "audit": audit_summary,
    }


def run_validator(data_dir: Path) -> dict:
    if not DEFAULT_VALIDATOR.is_file():
        return {"ok": False, "skipped": "validate_gameplay_data.py missing"}
    p = subprocess.run(
        [sys.executable, str(DEFAULT_VALIDATOR), str(data_dir)],
        cwd=str(ROOT), capture_output=True, text=True, timeout=60,
    )
    out = _tail(p.stdout + "\n" + p.stderr, 2000)
    if p.returncode != 0:
        raise SweepError(f"staged dataset validator failed:\n{out}")
    lines = [x for x in p.stdout.splitlines() if x.strip()]
    return {"ok": True, "summary": lines[-1] if lines else "", "output_tail": out}


# ---------------------------------------------------------------------------
# Mode implementations
# ---------------------------------------------------------------------------

def create_work_dir(arg: str) -> Path:
    if arg:
        p = Path(arg).resolve()
        if p.exists():
            if not p.is_dir():
                raise SweepError(f"--work-dir exists and is not a directory: {p}")
            if any(p.iterdir()):
                raise SweepError(f"--work-dir must be new or empty: {p}")
        else:
            p.mkdir(parents=True)
        return p
    scratch = default_scratch_root()
    scratch.mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(prefix="tinsley-quest-sweep-", dir=str(scratch)))


def collect_context(args) -> dict:
    source_data = resolve_source_data(args.source_data)
    tasks_doc, compat_doc, task_ids = load_task_catalog(
        source_data / "tasks.json", Path(args.compat_report), args.expected_task_count
    )
    pin = collect_build_pin(
        Path(args.server_exe), Path(args.tools_exe), Path(args.framework),
        Path(args.compat_report),
        expect_commit=args.expect_commit,
        expect_server_sha256=args.expect_server_sha256,
        expect_tools_sha256=args.expect_tools_sha256,
    )
    gate_port, http_port = select_ports(args.gate_port, args.http_port)
    warnings = []
    if pin["freshness"]["stale"]:
        warnings.append(
            "stale build: binary mtime older than newest source "
            f"(server_stale={pin['freshness']['server_stale']} "
            f"tools_stale={pin['freshness']['tools_stale']} "
            f"server_newest_source={pin['freshness']['server_newest_source']})"
        )
    if pin["dirty_source_paths"]:
        warnings.append(f"dirty source paths at pin: {pin['dirty_source_paths'][:8]}")
    lock = None
    if args.dataset_lock:
        lock = load_dataset_lock(args.dataset_lock)
    db = None
    db_urls = None
    db_secrets = None
    baseline_doc = None
    baseline_meta = None
    if getattr(args, "db_mode", False):
        lease = int(getattr(args, "db_lease_secs", 300))
        if not (1 <= lease <= MAX_DB_LEASE_SECS):
            raise SweepError(f"--db-lease-secs must be in 1..{MAX_DB_LEASE_SECS}, got {lease}")
        second_login = str(getattr(args, "db_second_login_policy", "takeover"))
        if second_login not in DB_SECOND_LOGIN_POLICIES:
            raise SweepError(
                f"--db-second-login-policy must be one of {DB_SECOND_LOGIN_POLICIES}, got {second_login!r}"
            )
        db_exe = Path(args.db_exe).resolve()
        if not db_exe.is_file():
            raise SweepError(f"--db-exe binary not found: {db_exe}")
        if not Path(args.tools_exe).is_file():
            raise SweepError(f"--tools-exe binary not found: {args.tools_exe}")
        try:
            db_secrets = dbmode.load_db_secrets(args.secrets_file)
            db_urls = dbmode.secrets_url_set(db_secrets, args.db_name)
        except dbmode.DbModeError as e:
            raise SweepError(f"DB mode prerequisite failed: {e}") from None
        db = {
            "mode": "postgres",
            "database": args.db_name,
            "target": dbmode.redact_db_target(db_urls["server_url"]),
            "db_exe": str(db_exe),
            "tmp_dir": str(Path(args.db_tmp_dir).resolve()) if args.db_tmp_dir else "",
            "second_login_policy": second_login,
            "lease_secs": lease,
            "registration_policy": DB_POLICY,
            "account_model": "per-task disposable accounts (fresh password, operator_only registration)",
            "seed_path": "tinsley-db g3-import-state envelope import per task",
            "gates": {
                "TINSLEY_STORAGE_MODE": "postgres",
                "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
            },
            "secrets_logged": False,
            "setup": None,
            "preflight": None,
            "post_check": None,
        }
        baseline_path = args.baseline_result or DEFAULT_BASELINE_RESULT
        bp = Path(baseline_path)
        if not bp.is_file():
            raise SweepError(f"accepted baseline result not found: {bp}")
        try:
            baseline_doc = json.loads(bp.read_text(encoding="utf-8"))
        except Exception as e:
            raise SweepError(f"invalid baseline JSON {bp}: {e}") from e
        if not isinstance(baseline_doc.get("results"), list):
            raise SweepError(f"baseline result missing results list: {bp}")
        baseline_meta = {
            "path": str(bp),
            "sha256": sha256_file(bp),
            "generated": baseline_doc.get("generated"),
            "tested_commit": baseline_doc.get("tested_commit"),
            "counts": baseline_doc.get("counts"),
            "task_count": len(baseline_doc.get("results") or []),
        }
    elif args.baseline_result:
        bp = Path(args.baseline_result)
        if not bp.is_file():
            raise SweepError(f"baseline result not found: {bp}")
        baseline_doc = json.loads(bp.read_text(encoding="utf-8"))
        baseline_meta = {"path": str(bp), "sha256": sha256_file(bp), "generated": baseline_doc.get("generated")}
    return {
        "source_data": source_data,
        "tasks_doc": tasks_doc,
        "compat_doc": compat_doc,
        "task_ids": task_ids,
        "pin": pin,
        "gate_port": gate_port,
        "http_port": http_port,
        "warnings": warnings,
        "lock": lock,
        "framework_path": str(Path(args.framework).resolve()),
        "compat_report_path": str(Path(args.compat_report).resolve()),
        "db": db,
        "db_urls": db_urls,
        "db_secrets": db_secrets,
        "baseline_doc": baseline_doc,
        "baseline_meta": baseline_meta,
    }


def verify_context_end(ctx: dict, provenance: dict | None = None) -> None:
    pin2 = collect_build_pin(
        Path(ctx["pin"]["server_path"]), Path(ctx["pin"]["tools_path"]),
        Path(ctx["framework_path"]), Path(ctx["compat_report_path"]),
        expect_commit=ctx["pin"]["commit"],
        expect_server_sha256=ctx["pin"]["server_sha256"],
        expect_tools_sha256=ctx["pin"]["tools_sha256"],
    )
    if pin2["commit"] != ctx["pin"]["commit"]:
        raise SweepError("HEAD changed during isolated sweep")
    if pin2["framework_sha256"] != ctx["pin"]["framework_sha256"]:
        raise SweepError("framework script changed during isolated sweep")
    if pin2["compat_report_sha256"] != ctx["pin"]["compat_report_sha256"]:
        raise SweepError("compatibility report changed during isolated sweep")
    if not ctx["pin"]["dirty_source_paths"] and pin2["dirty_source_paths"]:
        raise SweepError(f"source tree became dirty during sweep: {pin2['dirty_source_paths'][:8]}")
    if provenance is not None:
        verify_datasets_unchanged(ctx["source_data"], provenance, "source data")
    if ctx.get("db"):
        env = server_role_env(ctx)
        try:
            health = dbmode.verify_db_health(ctx["db"]["db_exe"], env=env)
            policy = dbmode.registration_policy_get(ctx["pin"]["tools_path"], env=env)
        except dbmode.DbModeError as e:
            raise SweepError(f"DB health re-check failed after sweep: {e}") from None
        if policy.get("policy") != DB_POLICY:
            raise SweepError(
                f"DB registration policy is {policy.get('policy')!r}, expected {DB_POLICY!r}"
            )
        ctx["db"]["post_check"] = {
            "checked_at": iso_utc(),
            "health": health["health"],
            "schema_version": health["schema_version"],
            "policy": policy,
        }


def write_provenance_summary(work_dir: Path, ctx: dict, provenance: dict, extra: dict) -> Path:
    doc = {
        "schema_version": SCHEMA_VERSION,
        "generated": iso_utc(),
        "mode": extra.get("mode"),
        "pin": ctx["pin"],
        "ports": {"gate": ctx["gate_port"], "http": ctx["http_port"], "loopback": LOOPBACK_HOST},
        "tasks": {
            "count": len(ctx["task_ids"]),
            "expected": ctx["expected_task_count"] if "expected_task_count" in ctx else EXPECTED_TASK_COUNT,
            "ids_digest": tasks_digest(ctx["task_ids"]),
        },
        "warnings": list(ctx["warnings"]),
        "staging": provenance,
    }
    doc.update({k: v for k, v in extra.items() if k != "mode"})
    out = work_dir / "provenance.json"
    out.write_text(json.dumps(doc, indent=1), encoding="utf-8")
    return out


def run_dry_run(args, ctx, work_dir: Path) -> int:
    stage = IsolatedStage(work_dir, "stage-dry-run", ctx["source_data"])
    prov = stage.prepare()
    if ctx["lock"]:
        verify_dataset_lock(ctx["lock"], prov, ctx["pin"], ctx["task_ids"])
    validator = run_validator(stage.data_dir)
    verify_datasets_unchanged(stage.data_dir, prov, "dry-run stage data")
    verify_datasets_unchanged(ctx["source_data"], prov, "source data")
    check_stage_residue_after = check_stage_residue(stage.data_dir)
    if check_stage_residue_after["unexpected"]:
        raise SweepError(f"dry-run stage has unexpected files: {check_stage_residue_after['unexpected'][:10]}")
    ensure_db_ready(args, ctx, work_dir)
    verify_context_end(ctx, prov)

    lock = build_dataset_lock(prov, ctx["pin"], ctx["task_ids"], args.expected_task_count)
    lock_path = work_dir / "dataset-lock.json"
    lock_path.write_text(json.dumps(lock, indent=1), encoding="utf-8")
    dry_extra = {
        "mode": "dry-run",
        "validator": validator,
        "dataset_lock": str(lock_path.resolve()),
        "work_dir": str(work_dir.resolve()),
        "stage_started": False,
    }
    if ctx.get("db"):
        dry_extra["db"] = db_provenance(ctx)
    summary_path = write_provenance_summary(work_dir, ctx, prov, dry_extra)
    print(f"DRY-RUN PASS work_dir={work_dir.resolve()}")
    print(f"  commit={ctx['pin']['commit_short']} head={ctx['pin']['commit']} source_clean={ctx['pin']['source_clean']}")
    print(f"  server_sha256={ctx['pin']['server_sha256']} tools_sha256={ctx['pin']['tools_sha256']}")
    print(f"  tasks={len(ctx['task_ids'])} exact unique (tasks.json == compatibility report)")
    print(f"  dataset_set_sha256={prov['dataset_set_sha256']} datasets={len(prov['datasets'])}")
    print(f"  ports_free=gate:{ctx['gate_port']},http:{ctx['http_port']} loopback={LOOPBACK_HOST}")
    print(f"  stage={prov['staged_data_dir']} isolated=True")
    print(f"  validator={validator.get('summary','')}")
    if ctx.get("db"):
        db = ctx["db"]
        setup = db.get("setup") or {}
        health = (db.get("preflight") or {}).get("health") or {}
        print(
            f"  db_mode=postgres database={db['database']} target={db['target'].get('host')}:{db['target'].get('port')}"
            f" created_new={setup.get('created_new')} schema_version={health.get('schema_version')}"
            f" policy={(db.get('preflight') or {}).get('policy', {}).get('policy')}"
            f" second_login={db['second_login_policy']} lease_secs={db['lease_secs']}"
        )
        print(
            f"  baseline={ctx['baseline_meta']['path']} sha256={ctx['baseline_meta']['sha256']}"
            f" tasks={len(ctx['baseline_doc'].get('results') or [])} counts={ctx['baseline_doc'].get('counts')}"
        )
    for w in ctx["warnings"]:
        print(f"  WARNING: {w}")
    print(f"  lock={lock_path.resolve()}")
    print(f"  provenance={summary_path.resolve()}")
    return 0


def run_smoke(args, ctx, work_dir: Path) -> int:
    smoke_tasks = [x.strip() for x in str(args.smoke_tasks).split(",") if x.strip()]
    if not smoke_tasks:
        raise SweepError("--smoke-tasks must name at least one task")
    if len(set(smoke_tasks)) != len(smoke_tasks):
        raise SweepError("--smoke-tasks contains duplicate task ids")
    unknown = [t for t in smoke_tasks if t not in set(ctx["task_ids"])]
    if unknown:
        raise SweepError(f"smoke tasks not in authored 910-task universe: {unknown}")

    initial_replay_wait = resolve_initial_replay_wait_ms(args)
    replay_wait_block = {
        "default_ms": DEFAULT_REPLAY_WAIT_MS,
        "initial_ms": (
            initial_replay_wait
            if initial_replay_wait is not None
            else DEFAULT_REPLAY_WAIT_MS
        ),
        "initial_forwarded": initial_replay_wait is not None,
        "bounds_ms": [MIN_REPLAY_WAIT_MS, MAX_REPLAY_WAIT_MS],
    }

    stage = IsolatedStage(work_dir, "stage-smoke", ctx["source_data"])
    prov = stage.prepare()
    if ctx["lock"]:
        verify_dataset_lock(ctx["lock"], prov, ctx["pin"], ctx["task_ids"])
    validator = run_validator(stage.data_dir)
    ensure_db_ready(args, ctx, work_dir)
    results = []
    rows_by_id = {}
    stage_started = False
    stopped_rc = None
    try:
        start_kwargs = {}
        if ctx.get("db"):
            start_kwargs["extra_env"] = server_db_env(ctx)
        stage.start(Path(args.server_exe), ctx["gate_port"], ctx["http_port"], **start_kwargs)
        stage_started = True
        for tid in smoke_tasks:
            out_json = work_dir / "smoke" / f"task-{tid}.json"
            out_md = work_dir / "smoke" / f"task-{tid}.md"
            wait_kwargs = {}
            if initial_replay_wait is not None:
                wait_kwargs["replay_wait_ms"] = initial_replay_wait
            fw_kwargs = {}
            if ctx.get("db"):
                fw_kwargs["extra_args"] = framework_db_extra_args(ctx, work_dir)
                fw_kwargs["env_extra"] = framework_db_env(ctx)
            res = run_framework(
                Path(args.framework), Path(args.tools_exe), ctx["gate_port"], stage.data_dir,
                out_json, out_md, task=tid, timeout=min(args.framework_timeout, 600.0),
                **fw_kwargs, **wait_kwargs,
            )
            meta = {
                "task_id": tid, "ok": res["ok"], "returncode": res.get("returncode"),
                "duration_seconds": res.get("duration_seconds"),
                "replay_wait_ms": initial_replay_wait,
                "out_json": str(out_json),
                "error": res.get("error"),
            }
            row = None
            if res["ok"] and res.get("doc") is not None:
                try:
                    row = validate_task_document(res["doc"], tid, f"smoke task {tid}")
                    meta["status"] = row.get("status")
                    meta["result_sha256"] = res.get("out_sha256")
                    if row.get("status") != "passed":
                        meta["ok"] = False
                        meta["error"] = f"smoke task {tid} status={row.get('status')!r}"
                except SweepError as e:
                    meta["ok"] = False
                    meta["error"] = str(e)
            else:
                meta["error"] = meta.get("error") or res.get("error") or "no result row"
            if row is None:
                # Explicit runner-level failure marker so the partial report
                # still covers this scoped task; never a fabricated pass.
                reason = meta.get("error") or "no result row"
                row = {
                    "task_id": tid,
                    "status": "error",
                    "errors": [f"runner: {reason}"],
                    "runner_error": True,
                    "runner_error_detail": str(reason),
                }
                meta["status"] = "error"
                meta["runner_error"] = True
            rows_by_id[tid] = row
            meta["stdout_tail"] = res.get("stdout_tail", "")
            meta["stderr_tail"] = res.get("stderr_tail", "")
            results.append(meta)
    finally:
        stopped_rc = stage.stop()
    # process identity/log verification while server object is stopped
    verify_datasets_unchanged(stage.data_dir, prov, "staged data after smoke")
    verify_datasets_unchanged(ctx["source_data"], prov, "source data after smoke")
    residue = check_stage_residue(stage.data_dir)
    verify_context_end(ctx, prov)

    stage_prov_copy = work_dir / "stage-smoke.provenance.json"
    shutil.copyfile(stage.provenance_path, stage_prov_copy)
    server_log_copy = work_dir / "server-smoke.log"
    if stage.log_path.is_file():
        shutil.copyfile(stage.log_path, server_log_copy)
    stage_log_tail = stage.log_tail(1500)
    stage_block = {
        "name": "stage-smoke",
        "root": str(stage.root.resolve()),
        "provenance_path": str(stage_prov_copy.resolve()),
        "staged_data_dir": prov["staged_data_dir"],
        "dataset_set_sha256": prov["dataset_set_sha256"],
        "server_log": str(server_log_copy.resolve()),
        "stage_started": stage_started,
        "server_stop_returncode": stopped_rc,
        "residue": residue,
        "stage_data_deleted": not getattr(args, "keep_stage_data", False),
    }
    audit_inputs = load_frozen_audit_datasets(
        stage.data_dir, prov, label="smoke stage audit inputs"
    )
    smoke_report = build_smoke_report(
        pin=ctx["pin"],
        provenance=prov,
        all_task_ids=ctx["task_ids"],
        scope_ids=smoke_tasks,
        rows_by_id=rows_by_id,
        validator=validator,
        stage=stage_block,
        warnings=ctx["warnings"],
        replay_wait=replay_wait_block,
    )
    smoke_cmp = None
    if ctx.get("db"):
        smoke_report["provenance"]["db"] = db_provenance(ctx)
        if ctx.get("baseline_doc") is not None:
            smoke_cmp = compare_reports_to_baseline(
                smoke_report, ctx["baseline_doc"], candidate_mode="postgres",
                baseline_path=ctx["baseline_meta"]["path"],
                baseline_sha256=ctx["baseline_meta"]["sha256"], partial=True,
            )
            smoke_report["baseline_compare"] = smoke_cmp
            (work_dir / "db-baseline-compare.json").write_text(
                json.dumps(smoke_cmp, indent=1), encoding="utf-8")
            (work_dir / "db-baseline-compare.md").write_text(
                render_baseline_compare_markdown(smoke_cmp) + "\n", encoding="utf-8")
    verification = verify_partial_report(
        smoke_report, ctx["tasks_doc"], ctx["compat_doc"], prov, ctx["pin"],
        smoke_tasks, ctx.get("expected_task_count", len(ctx["task_ids"])),
        catalog_doc=audit_inputs["catalog_doc"],
        npcs_doc=audit_inputs["npcs_doc"],
        gameplay_doc=audit_inputs["gameplay_doc"],
        progression_doc=audit_inputs["progression_doc"],
        label="smoke report",
    )
    smoke_report_path = work_dir / "smoke-report.json"
    smoke_report_md = work_dir / "smoke-report.md"
    smoke_report_path.write_text(json.dumps(smoke_report, indent=1), encoding="utf-8")
    smoke_report_md.write_text(render_smoke_markdown(smoke_report, verification) + "\n", encoding="utf-8")

    summary = {
        "mode": "smoke",
        "partial": True,
        "generated": iso_utc(),
        "work_dir": str(work_dir.resolve()),
        "pin": ctx["pin"],
        "ports": {"gate": ctx["gate_port"], "http": ctx["http_port"], "loopback": LOOPBACK_HOST},
        "stage": stage_block,
        "validator": validator,
        "tasks": results,
        "replay_wait": replay_wait_block,
        "scope": smoke_report["scope"],
        "unrun": smoke_report["unrun"],
        "smoke_report": str(smoke_report_path.resolve()),
        "smoke_report_md": str(smoke_report_md.resolve()),
        "verification": verification,
        "warnings": ctx["warnings"],
        "smoke_ok": all(r.get("ok") for r in results if "task_id" in r),
    }
    if ctx.get("db"):
        summary["db"] = db_provenance(ctx)
        if smoke_cmp is not None:
            summary["baseline_compare"] = baseline_compare_summary(smoke_cmp)
    summary_path = work_dir / "smoke-summary.json"
    summary_path.write_text(json.dumps(summary, indent=1), encoding="utf-8")
    smoke_extra = {
        "mode": "smoke", "partial": True, "validator": validator,
        "smoke_summary": str(summary_path.resolve()),
        "smoke_report": str(smoke_report_path.resolve()),
        "scope": smoke_report["scope"],
        "stage_started": stage_started, "server_stop_returncode": stopped_rc,
    }
    if ctx.get("db"):
        smoke_extra["db"] = db_provenance(ctx)
    write_provenance_summary(work_dir, ctx, prov, smoke_extra)
    if not getattr(args, "keep_stage_data", False):
        shutil.rmtree(stage.root, ignore_errors=True)
    failed = [r for r in results if not r.get("ok")]
    if failed:
        print(f"SMOKE PARTIAL FAIL work_dir={work_dir.resolve()}")
        print(f"  commit={ctx['pin']['commit_short']} server_sha256={ctx['pin']['server_sha256']}")
        print(f"  tested={len(smoke_tasks)}/{len(ctx['task_ids'])} unrun={smoke_report['unrun']['count']}")
        print(f"  report={smoke_report_path.resolve()}")
        raise SweepError(
            f"smoke task(s) failed: {[(r.get('task_id'), r.get('error')) for r in failed][:5]}; "
            f"server_log={stage_log_tail}"
        )
    print(f"SMOKE PARTIAL PASS work_dir={work_dir.resolve()}")
    print(f"  commit={ctx['pin']['commit_short']} server_sha256={ctx['pin']['server_sha256']}")
    print(f"  ports=gate:{ctx['gate_port']},http:{ctx['http_port']} loopback={LOOPBACK_HOST} server_stop_rc={stopped_rc}")
    print(
        f"  tested={len(smoke_tasks)}/{len(ctx['task_ids'])} "
        f"unrun={smoke_report['unrun']['count']} "
        f"tasks={','.join(smoke_report['scope']['task_ids'])} "
        f"statuses={','.join(str(r.get('status')) for r in smoke_report['results'])}"
    )
    print(f"  stage_residue={residue['unexpected']}")
    print(f"  summary={summary_path.resolve()}")
    print(f"  report={smoke_report_path.resolve()}")
    for w in ctx["warnings"]:
        print(f"  WARNING: {w}")
    return 0


def prepare_isolated_stage(
    work_dir: Path,
    name: str,
    source_data: Path,
    reference_digest: str | None,
    lock,
    pin: dict,
    task_ids,
) -> tuple[IsolatedStage, dict, dict]:
    """Stage a fresh data copy, verify its digest/lock, and validate it."""
    stage = IsolatedStage(work_dir, name, source_data)
    prov = stage.prepare()
    if reference_digest is not None and prov["dataset_set_sha256"] != reference_digest:
        raise SweepError(
            f"stage {name} dataset digest {prov['dataset_set_sha256']} != main {reference_digest}"
        )
    if lock:
        verify_dataset_lock(lock, prov, pin, task_ids)
    validator = run_validator(stage.data_dir)
    return stage, prov, validator


def _new_retry_stage(work_dir: Path, name: str, source_data: Path, main_prov: dict,
                     lock, pin: dict, task_ids, expected_task_count: int) -> IsolatedStage:
    stage, _prov, _validator = prepare_isolated_stage(
        work_dir, name, source_data, main_prov["dataset_set_sha256"],
        lock, pin, task_ids,
    )
    return stage


def execute_shard_wave(
    *,
    work_dir: Path,
    source_data: Path,
    indices,
    round_no: int,
    shard_count: int,
    plan: dict,
    main_prov: dict | None,
    lock,
    pin: dict,
    task_ids,
    server_exe: Path,
    tools_exe: Path,
    framework: Path,
    timeout: float,
    used_ports: set,
    port_overrides: dict | None = None,
    max_workers: int = 1,
    replay_wait_ms: int | None = None,
    extra_env: dict | None = None,
    framework_extra_args: list[str] | None = None,
    framework_env: dict | None = None,
) -> dict:
    """Run a batch of shards, each against its own staged data and server ports.

    Every shard gets a fresh data copy (verified against the main dataset
    digest/lock), a dedicated server process on unique loopback ports, and a
    dedicated framework invocation/output. Results are returned keyed by shard
    index so callers can append attempt metadata and merge deterministically
    regardless of completion order. All started servers are stopped even when
    a shard fails.

    File mode is the default: ``extra_env``/``framework_extra_args``/
    ``framework_env`` are only forwarded to the stage server / framework child
    when explicitly supplied (DB mode), so file-mode call signatures and mocks
    are unchanged.
    """
    db_mode = extra_env is not None or framework_extra_args is not None or framework_env is not None
    indices = sorted(int(i) for i in indices)
    if not indices:
        raise SweepError("shard wave has no shard indices")
    port_overrides = dict(port_overrides or {})
    stages = {}
    provenance = {}
    validators = {}
    ports = {}
    reference_digest = main_prov["dataset_set_sha256"] if main_prov else None
    for idx in indices:
        name = shard_stage_name(round_no, idx)
        stage, prov, validator = prepare_isolated_stage(
            work_dir, name, source_data, reference_digest, lock, pin, task_ids
        )
        if reference_digest is None:
            reference_digest = prov["dataset_set_sha256"]
        if idx in port_overrides:
            gate_port, http_port = select_ports(
                int(port_overrides[idx][0]), int(port_overrides[idx][1]),
                exclude=used_ports,
            )
        else:
            gate_port, http_port = select_ports(0, 0, exclude=used_ports)
        # Reserve before launching/allocating the next shard so concurrent
        # stages can never be handed the same loopback pair.
        used_ports.update((gate_port, http_port))
        stages[idx] = stage
        provenance[idx] = prov
        validators[idx] = validator
        ports[idx] = (gate_port, http_port)

    def run_one(idx: int):
        stage = stages[idx]
        gate_port, http_port = ports[idx]
        out_json = work_dir / "shards" / f"shard-{idx}.json"
        out_md = work_dir / "shards" / f"shard-{idx}.md"
        meta = {
            "kind": "shard", "round": round_no, "shard_index": idx,
            "stage": stage.name, "ports": [gate_port, http_port],
            "replay_wait_ms": replay_wait_ms,
            "ok": False, "returncode": None,
            "duration_seconds": None,
            "out_json": str(out_json.resolve()),
            "error": None,
        }
        if db_mode:
            meta["storage_mode"] = "postgres"
        doc = None
        stop_rc = None
        try:
            start_kwargs = {}
            if extra_env is not None:
                start_kwargs["extra_env"] = extra_env
            stage.start(server_exe, gate_port, http_port, **start_kwargs)
            wait_kwargs = {}
            if replay_wait_ms is not None:
                wait_kwargs["replay_wait_ms"] = replay_wait_ms
            if framework_extra_args is not None:
                wait_kwargs["extra_args"] = framework_extra_args
            if framework_env is not None:
                wait_kwargs["env_extra"] = framework_env
            res = run_framework(
                framework, tools_exe, gate_port, stage.data_dir,
                out_json, out_md, shard_index=idx, shard_count=shard_count,
                timeout=timeout, **wait_kwargs,
            )
            meta["returncode"] = res.get("returncode")
            meta["duration_seconds"] = res.get("duration_seconds")
            meta["error"] = res.get("error")
            if res.get("ok") and res.get("doc") is not None:
                try:
                    validate_shard_document(
                        res["doc"], plan[idx], f"shard {idx} round {round_no}"
                    )
                    doc = res["doc"]
                    meta["ok"] = True
                    meta["out_sha256"] = res.get("out_sha256")
                    meta["counts"] = res["doc"].get("counts")
                except SweepError as e:
                    meta["error"] = str(e)
            elif res.get("ok"):
                meta["error"] = "no parsed result document"
            if not meta["ok"]:
                meta["stderr_tail"] = res.get("stderr_tail", "")
                meta["stdout_tail"] = res.get("stdout_tail", "")
        except Exception as e:
            meta["error"] = f"stage start/run failed: {e}"
            meta["server_log_tail"] = stage.log_tail()
        finally:
            try:
                stop_rc = stage.stop()
            except Exception as e:
                if meta["error"] is None:
                    meta["error"] = f"stage stop failed: {e}"
        meta["server_stop_returncode"] = stop_rc
        return idx, meta, doc

    results = {}
    worker_count = max(1, min(int(max_workers), len(indices)))
    if worker_count == 1:
        for idx in indices:
            out_idx, meta, doc = run_one(idx)
            results[out_idx] = (meta, doc)
    else:
        with ThreadPoolExecutor(max_workers=worker_count) as pool:
            futures = [pool.submit(run_one, idx) for idx in indices]
            for fut in futures:
                out_idx, meta, doc = fut.result()
                results[out_idx] = (meta, doc)
    ordered_results_map = {idx: results[idx] for idx in indices}
    for idx in indices:
        verify_datasets_unchanged(
            stages[idx].data_dir, provenance[idx], f"stage {stages[idx].name}"
        )
    return {
        "results": ordered_results_map,
        "stages": stages,
        "provenance": provenance,
        "validators": validators,
        "ports": ports,
    }


def run_full(args, ctx, work_dir: Path) -> int:
    # Pinned-build prerequisites for a full sweep.
    if ctx["pin"]["freshness"]["stale"] and not args.allow_stale_build:
        raise SweepError(
            "refusing full sweep: release binary is older than source tree "
            f"({ctx['pin']['freshness']}); rebuild release binaries for pinned commit "
            f"{ctx['pin']['commit_short']} or pass --allow-stale-build explicitly"
        )
    if ctx["pin"]["dirty_source_paths"] and not args.allow_dirty_source:
        raise SweepError(
            f"refusing full sweep: source files dirty at pin: {ctx['pin']['dirty_source_paths'][:8]}"
        )
    task_ids = ctx["task_ids"]
    expected = args.expected_task_count
    limits = validate_full_limits(
        shard_count=args.shard_count,
        parallel_shards=getattr(args, "parallel_shards", DEFAULT_PARALLEL_SHARDS),
        shard_retries=args.shard_retries,
        task_retries=args.task_retries,
        framework_timeout=args.framework_timeout,
        time_budget=getattr(args, "time_budget", DEFAULT_TIME_BUDGET_SECONDS),
        task_count=len(task_ids),
        retry_replay_wait_ms=retry_replay_wait_ms_from_args(args),
    )
    shard_count = limits["shard_count"]
    parallel_shards = limits["parallel_shards"]
    framework_timeout = limits["framework_timeout"]
    time_budget = limits["time_budget"]
    retry_replay_wait_ms = limits["retry_replay_wait_ms"]
    initial_replay_wait_ms = resolve_initial_replay_wait_ms(args)
    replay_wait_provenance = {
        "default_ms": DEFAULT_REPLAY_WAIT_MS,
        "initial_ms": (
            initial_replay_wait_ms
            if initial_replay_wait_ms is not None
            else DEFAULT_REPLAY_WAIT_MS
        ),
        "initial_forwarded": initial_replay_wait_ms is not None,
        "retry_ms": retry_replay_wait_ms,
        "retry_forwarded": True,
        "bounds_ms": [MIN_REPLAY_WAIT_MS, MAX_REPLAY_WAIT_MS],
    }
    deadline = time.monotonic() + time_budget
    plan = plan_shards(task_ids, shard_count)
    db_mode = bool(ctx.get("db"))
    ensure_db_ready(args, ctx, work_dir)
    db_wave_kwargs = {}
    db_fw_kwargs = {}
    if db_mode:
        db_wave_kwargs = {
            "extra_env": server_db_env(ctx),
            "framework_extra_args": framework_db_extra_args(ctx, work_dir),
            "framework_env": framework_db_env(ctx),
        }
        db_fw_kwargs = {
            "extra_args": db_wave_kwargs["framework_extra_args"],
            "env_extra": db_wave_kwargs["framework_env"],
        }

    main_stage = None
    main_prov = None
    validator = None
    used_ports = set()
    shard_docs = {}
    attempts = []
    pending = list(range(shard_count))
    round_no = 0
    while pending:
        _budget_remaining(deadline, time_budget, "full shard sweep")
        for batch_indices in plan_shard_batches(pending, parallel_shards):
            remaining = _budget_remaining(deadline, time_budget, "full shard sweep")
            timeout = min(framework_timeout, remaining)
            port_overrides = (
                {0: (ctx["gate_port"], ctx["http_port"])}
                if round_no == 0 and 0 in batch_indices else {}
            )
            wave = execute_shard_wave(
                work_dir=work_dir,
                source_data=ctx["source_data"],
                indices=batch_indices,
                round_no=round_no,
                shard_count=shard_count,
                plan=plan,
                main_prov=main_prov,
                lock=ctx["lock"],
                pin=ctx["pin"],
                task_ids=task_ids,
                server_exe=Path(args.server_exe),
                tools_exe=Path(args.tools_exe),
                framework=Path(args.framework),
                timeout=timeout,
                used_ports=used_ports,
                port_overrides=port_overrides,
                max_workers=parallel_shards,
                replay_wait_ms=initial_replay_wait_ms,
                **db_wave_kwargs,
            )
            # Append in deterministic shard-index order, never completion order.
            for idx in batch_indices:
                meta, doc = wave["results"][idx]
                attempts.append(meta)
                if doc is not None:
                    shard_docs[idx] = doc
            if round_no == 0 and 0 in batch_indices:
                main_stage = wave["stages"][0]
                main_prov = wave["provenance"][0]
                validator = wave["validators"][0]
        failed = [idx for idx in pending if idx not in shard_docs]
        if not failed:
            break
        if round_no >= limits["shard_retries"]:
            detail = [a for a in attempts if a.get("shard_index") in failed and not a.get("ok")]
            raise SweepError(
                f"shard(s) {failed} failed after {round_no + 1} attempt(s): {detail[-3:]}"
            )
        pending = failed
        round_no += 1
    if main_stage is None or main_prov is None:
        raise SweepError("full sweep did not prepare a main stage")
    main_stage.stop()
    verify_datasets_unchanged(main_stage.data_dir, main_prov, "main stage data after shards")

    base_rows = merge_shard_rows(shard_docs, task_ids, shard_count)
    current_rows = dict(base_rows)
    retry_history = []
    override_history = []
    failed_ids = canonical_task_keys(
        tid for tid, row in current_rows.items() if str(row.get("status")) in FAILED_STATUSES
    )
    for retry_round in range(1, limits["task_retries"] + 1):
        if not failed_ids:
            break
        _budget_remaining(deadline, time_budget, f"task retry round {retry_round}")
        stage = _new_retry_stage(
            work_dir, f"stage-task-retry-{retry_round}", ctx["source_data"],
            main_prov, ctx["lock"], ctx["pin"], task_ids, expected,
        )
        gate_port, http_port = select_ports(0, 0, exclude=used_ports)
        used_ports.update((gate_port, http_port))
        round_overrides = {}
        round_meta_by_tid = {}
        db_start_kwargs = {}
        if db_mode:
            db_start_kwargs["extra_env"] = db_wave_kwargs["extra_env"]
        try:
            stage.start(Path(args.server_exe), gate_port, http_port, **db_start_kwargs)
            for tid in failed_ids:
                remaining = _budget_remaining(deadline, time_budget, f"task retry round {retry_round}")
                out_json = work_dir / "retries" / f"retry-{retry_round}-{tid}.json"
                out_md = work_dir / "retries" / f"retry-{retry_round}-{tid}.md"
                res = run_framework(
                    Path(args.framework), Path(args.tools_exe), gate_port, stage.data_dir,
                    out_json, out_md, task=tid,
                    timeout=min(framework_timeout, 900.0, remaining),
                    replay_wait_ms=retry_replay_wait_ms,
                    **db_fw_kwargs,
                )
                meta = {
                    "kind": "task_retry", "round": retry_round, "task_id": tid,
                    "stage": stage.name, "ports": [gate_port, http_port],
                    "replay_wait_ms": retry_replay_wait_ms,
                    "replay_wait_source": "retry-replay-wait-ms",
                    "ok": False, "returncode": res.get("returncode"),
                    "duration_seconds": res.get("duration_seconds"),
                    "out_json": str(out_json.resolve()),
                    "error": res.get("error"),
                }
                if db_mode:
                    meta["storage_mode"] = "postgres"
                if res["ok"] and res.get("doc") is not None:
                    try:
                        row = validate_task_document(res["doc"], tid, f"retry {retry_round} task {tid}")
                        round_overrides[tid] = row
                        meta["ok"] = True
                        meta["status"] = row.get("status")
                        meta["out_sha256"] = res.get("out_sha256")
                    except SweepError as e:
                        meta["error"] = str(e)
                elif res["ok"]:
                    meta["error"] = "no parsed result document"
                if not meta["ok"]:
                    meta["stderr_tail"] = res.get("stderr_tail", "")
                    meta["stdout_tail"] = res.get("stdout_tail", "")
                round_meta_by_tid[tid] = {"meta": meta, "index": len(retry_history)}
                retry_history.append(meta)
        finally:
            stop_rc = stage.stop()
            if retry_history and retry_history[-1]["stage"] == stage.name:
                retry_history[-1]["server_stop_returncode"] = stop_rc
        if round_overrides:
            for tid, replacement in round_overrides.items():
                attempt_info = round_meta_by_tid.get(tid) or {}
                attempt_meta = attempt_info.get("meta", {})
                # Keep the failed evidence verbatim; overrides only decide the
                # merged row and record what changed, never rewrite the raw
                # failed shard report or prior attempt metadata.
                override_history.append({
                    "round": retry_round,
                    "task_id": tid,
                    "replay_wait_ms": retry_replay_wait_ms,
                    "replay_wait_source": "retry-replay-wait-ms",
                    "previous_row": copy.deepcopy(current_rows.get(tid)),
                    "replacement_row": copy.deepcopy(replacement),
                    "replacement_out_json": attempt_meta.get("out_json"),
                    "replacement_out_sha256": attempt_meta.get("out_sha256"),
                    "retry_attempt_index": attempt_info.get("index"),
                })
            current_rows = apply_overrides(
                current_rows, round_overrides, failed_ids, f"task retry round {retry_round}"
            )
        failed_ids = canonical_task_keys(
            tid for tid, row in current_rows.items() if str(row.get("status")) in FAILED_STATUSES
        )
        verify_datasets_unchanged(stage.data_dir, main_prov, f"retry stage {retry_round}")

    ordered, counts = ordered_results(current_rows, task_ids)
    audit_inputs = load_frozen_audit_datasets(
        main_stage.data_dir, main_prov, label="main stage audit inputs"
    )
    stage_prov_copy = work_dir / "stage-main.provenance.json"
    shutil.copyfile(main_stage.provenance_path, stage_prov_copy)
    report = {
        "generated": iso_utc(),
        "tested_commit": ctx["pin"]["commit"],
        "tested_commit_short": ctx["pin"]["commit_short"],
        "counts": counts,
        "provenance": {
            "schema_version": SCHEMA_VERSION,
            "runner": "tools/capture/run_isolated_quest_sweep.py",
            "build": ctx["pin"],
            "datasets": {k: v["sha256"] for k, v in main_prov["datasets"].items()},
            "dataset_set_sha256": main_prov["dataset_set_sha256"],
            "task_count": len(task_ids),
            "task_ids_digest": tasks_digest(task_ids),
            "shard_count": shard_count,
            "parallel_shards": parallel_shards,
            "time_budget_seconds": time_budget,
            "replay_wait": replay_wait_provenance,
            "retry_replay_wait_ms": retry_replay_wait_ms,
            "shard_attempts": attempts,
            "retry_attempts": retry_history,
            "override_attempts": override_history,
            "stage": {
                "name": "stage-main",
                "staged_data_dir": main_prov["staged_data_dir"],
                "provenance_path": str(stage_prov_copy.resolve()),
                "stage_data_deleted": not args.keep_stage_data,
            },
            "validator": validator,
            "warnings": list(ctx["warnings"]),
        },
        "results": ordered,
    }
    if db_mode:
        report["provenance"]["storage_mode"] = "postgres"
        report["provenance"]["db"] = db_provenance(ctx)
    verify_merged_report(
        report, ctx["tasks_doc"], ctx["compat_doc"], main_prov, ctx["pin"],
        expected,
        catalog_doc=audit_inputs["catalog_doc"],
        npcs_doc=audit_inputs["npcs_doc"],
        gameplay_doc=audit_inputs["gameplay_doc"],
        progression_doc=audit_inputs["progression_doc"],
    )
    verify_datasets_unchanged(ctx["source_data"], main_prov, "source data after full sweep")
    verify_context_end(ctx, main_prov)
    # DB provenance is complete only after the post-sweep health/policy check.
    if db_mode:
        report["provenance"]["db"] = db_provenance(ctx)

    full_cmp = None
    if ctx.get("baseline_doc") is not None:
        full_cmp = compare_reports_to_baseline(
            report, ctx["baseline_doc"],
            candidate_mode="postgres" if db_mode else "file",
            baseline_path=ctx["baseline_meta"]["path"],
            baseline_sha256=ctx["baseline_meta"]["sha256"],
            partial=False,
        )
        report["baseline_compare"] = full_cmp
        cmp_json = work_dir / "db-baseline-compare.json"
        cmp_md = work_dir / "db-baseline-compare.md"
        cmp_json.write_text(json.dumps(full_cmp, indent=1), encoding="utf-8")
        cmp_md.write_text(render_baseline_compare_markdown(full_cmp) + "\n", encoding="utf-8")

    out_json = Path(args.out_json).resolve() if args.out_json else (work_dir / "quest-executable-results.json")
    out_md = Path(args.out_md).resolve() if args.out_md else (work_dir / "quest-executable-results.md")
    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_md.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(report, indent=1), encoding="utf-8")
    md_text = render_markdown(report) + "\n"
    if full_cmp is not None:
        md_text += "\n" + render_baseline_compare_markdown(full_cmp) + "\n"
    out_md.write_text(md_text, encoding="utf-8")
    prov_extra = {
        "mode": "full",
        "dataset_lock": str(Path(args.dataset_lock).resolve()) if args.dataset_lock else "",
        "out_json": str(out_json),
        "out_md": str(out_md),
        "counts": counts,
        "parallel_shards": parallel_shards,
        "time_budget_seconds": time_budget,
        "replay_wait": replay_wait_provenance,
        "retry_replay_wait_ms": retry_replay_wait_ms,
        "retry_attempts": retry_history,
        "override_attempts": override_history,
    }
    if db_mode:
        prov_extra["db"] = db_provenance(ctx)
    if full_cmp is not None:
        prov_extra["baseline_compare"] = baseline_compare_summary(full_cmp)
    write_provenance_summary(work_dir, ctx, main_prov, prov_extra)
    if not args.keep_stage_data:
        for child in work_dir.iterdir():
            if child.is_dir() and child.name.startswith("stage-"):
                shutil.rmtree(child, ignore_errors=True)
    print(f"FULL SWEEP PASS work_dir={work_dir.resolve()}")
    print(f"  commit={ctx['pin']['commit_short']} counts={counts} total={len(ordered)}")
    print(f"  dataset_set_sha256={main_prov['dataset_set_sha256']}")
    print(f"  out_json={out_json} out_md={out_md}")
    if db_mode:
        db = ctx["db"]
        setup = db.get("setup") or {}
        health = (db.get("post_check") or {}).get("health") or {}
        print(
            f"  db_mode=postgres database={db['database']} target={db['target'].get('host')}:{db['target'].get('port')}"
            f" created_new={setup.get('created_new')} schema_version={health.get('schema_version')}"
            f" policy={(db.get('post_check') or {}).get('policy', {}).get('policy')}"
            f" second_login={db['second_login_policy']} lease_secs={db['lease_secs']}"
        )
    if full_cmp is not None:
        cs = full_cmp.get("summary") or {}
        print(
            f"  baseline={ctx['baseline_meta']['path']} sha256={ctx['baseline_meta']['sha256']}"
            f" identical={cs.get('identical_to_baseline')} status_mismatches={cs.get('status_mismatch_count')}"
            f" field_mismatches={cs.get('field_mismatch_count')} compare={work_dir / 'db-baseline-compare.json'}"
        )
    return 0


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------

def build_arg_parser() -> argparse.ArgumentParser:
    class _ExplicitValueAction(argparse.Action):
        """Store the value and remember the flag was explicitly supplied."""

        def __call__(self, parser, namespace, values, option_string=None):
            setattr(namespace, self.dest, values)
            setattr(namespace, f"{self.dest}_explicit", True)

    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="prerequisites + staged data only, no server start (default)")
    mode.add_argument("--smoke", action="store_true", help="start isolated server and run small task smoke")
    mode.add_argument("--full", action="store_true", help="run full 910-task sharded sweep and deterministic merge")
    ap.add_argument("--source-data", default=str(DEFAULT_TASKS.parent))
    ap.add_argument("--server-exe", default=str(DEFAULT_SERVER_EXE))
    ap.add_argument("--tools-exe", default=str(DEFAULT_TOOLS_EXE))
    ap.add_argument("--framework", default=str(DEFAULT_FRAMEWORK))
    ap.add_argument("--compat-report", default=str(DEFAULT_COMPAT))
    ap.add_argument("--work-dir", default="", help="new/empty output+staging directory (default: unique scratch dir)")
    ap.add_argument("--gate-port", type=int, default=0)
    ap.add_argument("--http-port", type=int, default=0)
    ap.add_argument("--expect-commit", default="")
    ap.add_argument("--expect-server-sha256", default="")
    ap.add_argument("--expect-tools-sha256", default="")
    ap.add_argument("--dataset-lock", default="", help="dataset-lock.json from a previous dry-run")
    ap.add_argument("--expected-task-count", type=int, default=EXPECTED_TASK_COUNT)
    ap.add_argument("--shard-count", type=int, default=4)
    ap.add_argument(
        "--parallel-shards", type=int, default=DEFAULT_PARALLEL_SHARDS,
        help=(
            "maximum shards run concurrently, each with its own staged data dir, "
            f"server process, and loopback ports (1..{MAX_PARALLEL_SHARDS}; "
            f"default {DEFAULT_PARALLEL_SHARDS})"
        ),
    )
    ap.add_argument(
        "--time-budget", type=float, default=DEFAULT_TIME_BUDGET_SECONDS,
        help=(
            "wall-clock budget in seconds for the full sweep including shard and "
            f"task retries (default {DEFAULT_TIME_BUDGET_SECONDS:g})"
        ),
    )
    ap.add_argument("--shard-retries", type=int, default=1)
    ap.add_argument("--task-retries", type=int, default=1)
    ap.add_argument("--framework-timeout", type=float, default=1800.0)
    ap.add_argument(
        "--replay-wait-ms", type=int, default=DEFAULT_REPLAY_WAIT_MS,
        action=_ExplicitValueAction,
        help=(
            "per-request replay wait in ms forwarded to the framework on regular/"
            "initial task attempts when explicitly set "
            f"({MIN_REPLAY_WAIT_MS}..{MAX_REPLAY_WAIT_MS}; default "
            f"{DEFAULT_REPLAY_WAIT_MS}, omitted when unset for backward compatibility)"
        ),
    )
    ap.add_argument(
        "--retry-replay-wait-ms", type=int, default=DEFAULT_RETRY_REPLAY_WAIT_MS,
        help=(
            "bounded per-request replay wait in ms forwarded to the framework for "
            "isolated failed-task retry attempts "
            f"({MIN_REPLAY_WAIT_MS}..{MAX_REPLAY_WAIT_MS}; default "
            f"{DEFAULT_RETRY_REPLAY_WAIT_MS})"
        ),
    )
    ap.set_defaults(replay_wait_ms_explicit=False)
    ap.add_argument("--smoke-tasks", default="1001")
    ap.add_argument("--out-json", default="")
    ap.add_argument("--out-md", default="")
    ap.add_argument("--keep-stage-data", action="store_true")
    ap.add_argument("--allow-stale-build", action="store_true")
    ap.add_argument("--allow-dirty-source", action="store_true")
    # Explicit database mode. File mode remains the default when --db-mode is
    # absent: none of these flags are read and no DB helper is invoked.
    ap.add_argument(
        "--db-mode", action="store_true",
        help="run against a gated PostgreSQL database (schema 5, dedicated DB) instead of files",
    )
    ap.add_argument(
        "--db-name", default=dbmode.DEFAULT_SWEEP_DATABASE,
        help=f"dedicated sweep database to create/migrate (default {dbmode.DEFAULT_SWEEP_DATABASE})",
    )
    ap.add_argument(
        "--db-exe", default=str(DEFAULT_DB_EXE),
        help="tinsley-db executable for migrate/health/schema checks and fixture imports (DB mode only)",
    )
    ap.add_argument(
        "--db-tmp-dir", default="",
        help="scratch directory for temporary fixture envelope files (DB mode only; default work-dir/db-tmp)",
    )
    ap.add_argument(
        "--secrets-file", default=dbmode.DEFAULT_SECRETS_FILE,
        help="external dev-secrets JSON with DB role credentials (DB mode only; never printed or logged)",
    )
    ap.add_argument(
        "--pg-bin", default=dbmode.DEFAULT_PG_BIN,
        help="PostgreSQL bin directory containing psql (DB mode only)",
    )
    ap.add_argument(
        "--db-second-login-policy", choices=list(DB_SECOND_LOGIN_POLICIES), default="takeover",
        help="TINSLEY_SECOND_LOGIN_POLICY forwarded to staged DB-mode servers",
    )
    ap.add_argument(
        "--db-lease-secs", type=int, default=300,
        help=f"TINSLEY_LEASE_SECS forwarded to staged DB-mode servers (1..{MAX_DB_LEASE_SECS})",
    )
    ap.add_argument(
        "--baseline-result", default="",
        help=(
            "accepted baseline result JSON for task-by-task comparison "
            f"(DB mode default: {DEFAULT_BASELINE_RESULT})"
        ),
    )
    return ap


def main(argv=None) -> int:
    args = build_arg_parser().parse_args(argv)
    mode = "dry-run"
    if args.smoke:
        mode = "smoke"
    elif args.full:
        mode = "full"
    try:
        validate_replay_wait_ms(args.replay_wait_ms, "--replay-wait-ms")
        validate_replay_wait_ms(args.retry_replay_wait_ms, "--retry-replay-wait-ms")
        ctx = collect_context(args)
        ctx["expected_task_count"] = args.expected_task_count
        ctx["mode"] = mode
        work_dir = create_work_dir(args.work_dir)
        print(f"work_dir={work_dir.resolve()}")
        if args.expected_task_count != EXPECTED_TASK_COUNT:
            print(f"WARNING: expected task count overridden to {args.expected_task_count} (canonical is {EXPECTED_TASK_COUNT})")
        if mode == "dry-run":
            return run_dry_run(args, ctx, work_dir)
        if mode == "smoke":
            return run_smoke(args, ctx, work_dir)
        return run_full(args, ctx, work_dir)
    except SweepError as e:
        print(f"ISOLATED QUEST SWEEP FAILED: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())

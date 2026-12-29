#!/usr/bin/env python3
"""G3/G4 legacy migration rehearsal into a dedicated disposable PostgreSQL DB.

This tool drives the *existing* G3 tooling end-to-end against an isolated,
disposable PostgreSQL database:

1. builds deterministic synthetic legacy fixtures covering every G3 legacy
   family/document plus a protected-hold account and unowned records;
2. runs ``g3_envelope.build_envelopes`` and the dry-run ``build_import_plan``
   (explicitly marked as envelope construction/dry-run, never executed);
3. reads a small deterministic sample of eligible envelopes from the existing
   read-only isolated corpus copy (``declared_manifest``) while asserting the
   5 protected-hold accounts and 4 unowned records remain excluded;
4. creates a NEW disposable database (refuses to touch an existing one),
   applies schema migrations with ``tinsley-db migrate`` and verifies the
   binary's expected schema version;
5. operator-provisions invited legacy accounts (no credentials, no default
   password), issues an enrollment ticket through the real `tinsley-store`
   CLI path and redeems it with an ephemeral in-memory passphrase;
6. imports the envelopes with ``tinsley-db g3-import-state`` (actual committed
   DB import), verifies inserted rows per gameplay domain and reconciles
   source -> envelope -> database rows plus content-hash provenance;
7. repeats imports to prove idempotency (same source hash -> same revision,
   no duplicate writes), then injects a temporary trigger failure in the
   disposable DB to prove transaction rollback with zero partial changes;
8. reorders the backup/restore drill BEFORE any accepted server login so the
   restored database equals the exact imported state (state_rev 1 and the
   original imported document set);
9. starts the real server process in gated PostgreSQL mode, verifies login
   refusal before enrollment, login accepted after enrollment, and reload of
   the committed state after a full server stop/restart; captures the
   pre-login vs post-login state diff and verifies that unknown progression
   fields (``progression.overflow`` / ``side_extension``) are preserved across
   the login boundary commit and server restart;
10. backs up the disposable DB, restores it into uniquely named scratch
   databases and verifies both full inventory equality and exact
   imported-state equality before login.

Safety:
* passwords/secrets are loaded from an external JSON file, passed only through
  child process environments, never printed and never written to evidence;
* the disposable database name must not already exist unless
  ``--recreate-existing`` is given; that flag is only accepted for names
  starting with ``tinsley_g4_rehearsal`` and drops the database with
  ``DROP DATABASE ... WITH (FORCE)``; ``tinsley_dev``/``postgres``/template
  databases are always refused;
* no existing evidence/copy under ``g2-evidence`` or ``g3-evidence`` is written;
  the isolated manifest and envelopes are read-only; repository ``data/`` is
  only read for static authored datasets staged for the server reload check;
* no legacy save, protected save, store/server/blueprint/capture source file
  is modified. No commit, push or deployment is performed.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import secrets as pysecrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.parse
import uuid
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import g3_envelope as g3  # noqa: E402
import legacy_migrate as lm  # noqa: E402

REPORT_SCHEMA = "g4-migration-rehearsal-report-v1"
DEFAULT_DATABASE = "tinsley_g4_rehearsal"
TINSLEY_DEV_DIR = Path(os.environ.get("TINSLEY_DEV_DIR") or (Path.home() / "tinsley-dev")).expanduser()
DEFAULT_EVIDENCE_DIR = str(TINSLEY_DEV_DIR / "g4-evidence" / "migration")
DEFAULT_SECRETS_FILE = str(TINSLEY_DEV_DIR / "secrets" / "dev-secrets.json")
DEFAULT_PG_BIN = str(TINSLEY_DEV_DIR / "postgresql" / "pgsql" / "bin")
DEFAULT_ISOLATED_MANIFEST = str(TINSLEY_DEV_DIR / "g2-evidence" / "legacy-g3" / "manifest.json")
DEFAULT_BACKUP_DIR = str(TINSLEY_DEV_DIR / "backups" / "g4-rehearsal")
RESERVED_DATABASES = frozenset({"tinsley_dev", "postgres", "template0", "template1"})
RECREATE_PREFIX = "tinsley_g4_rehearsal"
DB_NAME_RE = re.compile(r"^[A-Za-z0-9_]{1,63}$")
HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
UUID_RE = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")

# Expected runtime login reload markers for synth_alpha. The runtime prepends
# the main detective (1002 for gender 1) to the imported roster [1001, 1006],
# so the logged roster is [1002, 1001, 1006].
EXPECTED_ALPHA_ROSTER = (1002, 1001, 1006)
EXPECTED_PROGRESSION_LOG_RE = re.compile(
    r"progression loaded: wallet1=500 chars=3 motives=1 equipment=1 "
    r"roster=\[1002, 1001, 1006\]"
)
EXPECTED_PROGRESS_LOG_RE = re.compile(r"progress loaded: named=true gender=1 map=11001")

# Deterministic sample from the isolated G3 manifest. These are not protected
# accounts; they cover every legacy family plus the documented variants.
REAL_SAMPLE_KEYS = ("a", "d", "mig-test", "conformance-7", "official-replay-1")

# Tables queried for per-domain verification (in report order).
STATE_QUERY_TABLES = (
    "account_progress",
    "bag_items",
    "wallets",
    "wallet_legacy",
    "characters",
    "character_levels",
    "unique_items",
    "account_roster",
    "team_state",
    "team_members",
    "quest_states",
    "quest_accepted",
    "quest_completions",
    "account_claims",
    "achievement_state",
    "account_mail",
    "account_documents",
)

DOMAIN_GROUPS: dict[str, tuple[str, ...]] = {
    "progress": ("account_progress", "bag_items"),
    "progression": (
        "wallets",
        "characters",
        "unique_items",
        "team_state",
        "team_members",
        "quest_states",
        "quest_accepted",
        "quest_completions",
        "account_claims",
    ),
    "achievements": ("achievement_state",),
    "mail_state": ("account_mail",),
    "roster": ("account_roster",),
    "chars": ("character_levels",),
    "wallet": ("wallet_legacy",),
    "documents": ("account_documents",),
    "accounts": ("accounts",),
}


class RehearsalError(Exception):
    """Operational rehearsal failure (messages never contain secrets)."""


class Refusal(RehearsalError):
    """Safety refusal (exit 2)."""


def validate_database_target(database: str, *, recreate_existing: bool = False) -> None:
    """Validate the disposable rehearsal database name / recreate policy."""
    if not DB_NAME_RE.fullmatch(database):
        raise Refusal("database name must match ^[A-Za-z0-9_]{1,63}$")
    if database in RESERVED_DATABASES:
        raise Refusal(f"database {database!r} is reserved; refusing disposable rehearsal")
    if recreate_existing and not database.startswith(RECREATE_PREFIX):
        raise Refusal(
            f"--recreate-existing is only allowed for databases named {RECREATE_PREFIX}* "
            f"(got {database!r})"
        )


def drop_database_force_sql(database: str) -> str:
    """Build the guarded DROP DATABASE ... WITH (FORCE) statement."""
    if not isinstance(database, str) or not database.startswith(RECREATE_PREFIX):
        raise Refusal(
            f"refusing to drop database {database!r}: only {RECREATE_PREFIX}* may be recreated"
        )
    if not DB_NAME_RE.fullmatch(database) or database in RESERVED_DATABASES:
        raise Refusal(f"refusing to drop invalid/reserved database {database!r}")
    return f'DROP DATABASE IF EXISTS "{database}" WITH (FORCE);'


def scratch_names(run_token: str) -> tuple[str, str]:
    """Return unique-per-run backup drill and restore scratch database names."""
    if not isinstance(run_token, str) or not re.fullmatch(r"[a-f0-9]{8,32}", run_token):
        raise RehearsalError("run_token must be 8..32 lowercase hex characters")
    drill = f"tinsley_g2_restore_g4_{run_token}"
    restore = f"tinsley_g4_restore_{run_token}"
    if not re.fullmatch(r"tinsley_g2_restore_[a-z0-9_]{1,40}", drill):
        raise RehearsalError("restore drill scratch name violates backup tool policy")
    if not DB_NAME_RE.fullmatch(restore):
        raise RehearsalError("restore scratch database name invalid")
    return drill, restore


def clean_evidence_outputs(evidence_dir: Path) -> None:
    """Remove stale rehearsal outputs we own before rebuilding evidence."""
    for sub in ("logs", "synthetic", "restore"):
        path = evidence_dir / sub
        if path.exists():
            shutil.rmtree(path)
    for name in ("rehearsal-report.json", "rehearsal-summary.txt"):
        path = evidence_dir / name
        if path.exists():
            path.unlink()


def login_log_markers(log_text: str) -> dict[str, bool]:
    """Check the expected runtime reload lines emitted on synth_alpha login."""
    return {
        "progress_loaded_line": bool(re.search(r"progress loaded:", log_text)),
        "progression_loaded_line": bool(re.search(r"progression loaded:", log_text)),
        "progress_named_map_match": bool(EXPECTED_PROGRESS_LOG_RE.search(log_text)),
        "progression_loaded_values_roster_match": bool(EXPECTED_PROGRESSION_LOG_RE.search(log_text)),
        "progression_wallet1_match": bool(re.search(r"progression loaded: wallet1=500\b", log_text)),
        "progression_chars_match": bool(re.search(r"progression loaded: wallet1=500 chars=3\b", log_text)),
        "progression_motives_equipment_match": bool(
            re.search(r"progression loaded: wallet1=500 chars=3 motives=1 equipment=1\b", log_text)
        ),
        "progression_roster_match": bool(
            re.search(r"roster=\[" + r", ".join(str(x) for x in EXPECTED_ALPHA_ROSTER) + r"\]", log_text)
        ),
    }


# ---------------------------------------------------------------------------
# Secrets and redaction
# ---------------------------------------------------------------------------


def _strict_json(raw: bytes, label: str) -> Any:
    def no_dup(pairs):
        out = {}
        for k, v in pairs:
            if k in out:
                raise RehearsalError(f"{label}: duplicate JSON key {k!r}")
            out[k] = v
        return out

    def no_const(v):
        raise RehearsalError(f"{label}: non-finite JSON constant {v}")

    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=no_dup, parse_constant=no_const)
    except RehearsalError:
        raise
    except ValueError as e:
        raise RehearsalError(f"{label}: invalid JSON: {e}") from None


def collect_secret_strings(obj: Any, out: set[str] | None = None, sensitive: bool = False) -> set[str]:
    if out is None:
        out = set()
    if isinstance(obj, dict):
        for k, v in obj.items():
            ks = sensitive or any(t in str(k).lower() for t in ("password", "token", "secret"))
            if isinstance(v, str):
                if ks and len(v) >= 4:
                    out.add(v)
            else:
                collect_secret_strings(v, out, ks)
    elif isinstance(obj, list):
        for v in obj:
            collect_secret_strings(v, out, sensitive)
    return out


class Secrets:
    def __init__(self, path: Path):
        if not path.is_file():
            raise RehearsalError(f"secrets file not found: {path}")
        data = _strict_json(path.read_bytes(), "secrets")
        if not isinstance(data, dict):
            raise RehearsalError("secrets file must be a JSON object")
        roles = data.get("roles")
        if not isinstance(roles, dict):
            raise RehearsalError("secrets file missing roles object")
        for key in ("superuser", "migrator", "server", "backup"):
            role = roles.get(key)
            if not isinstance(role, dict) or not isinstance(role.get("name"), str) or not role.get("name") \
                    or not isinstance(role.get("password"), str) or not role.get("password"):
                raise RehearsalError(f"secrets role {key!r} must have name and password")
        if not isinstance(data.get("host"), str) or not data["host"]:
            raise RehearsalError("secrets host must be a non-empty string")
        port = data.get("port")
        if not isinstance(port, int) or isinstance(port, bool) or not (1 <= port <= 65535):
            raise RehearsalError("secrets port must be an integer 1..65535")
        self.path = path
        self.data = data
        self.host = data["host"]
        self.port = port
        self.strings = collect_secret_strings(data)

    def role(self, key: str) -> dict[str, str]:
        return self.data["roles"][key]

    def role_name(self, key: str) -> str:
        return self.data["roles"][key]["name"]

    def url(self, role_key: str, database: str) -> str:
        role = self.role(role_key)
        user = urllib.parse.quote(role["name"], safe="")
        pw = urllib.parse.quote(role["password"], safe="")
        return f"postgresql://{user}:{pw}@{self.host}:{self.port}/{database}?sslmode=disable"

    def add_secret(self, value: str) -> None:
        if value:
            self.strings.add(value)

    def redact(self, text: str) -> str:
        if not text:
            return text
        out = text
        for s in sorted(self.strings, key=len, reverse=True):
            if s in out:
                out = out.replace(s, "***")
        # Also redact raw one-time ticket tokens defensively.
        out = re.sub(r"tenr_[A-Za-z0-9_-]+", "tenr_***", out)
        return out


# ---------------------------------------------------------------------------
# Tool runner
# ---------------------------------------------------------------------------


def clean_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    env = {}
    for k, v in os.environ.items():
        if k.startswith("TINSLEY_") or k in (
            "PGPASSWORD", "PGOPTIONS", "PGDATABASE", "PGHOST", "PGPORT", "PGUSER",
            "PGSSLMODE", "PGCONNECT_TIMEOUT", "PGCLIENTENCODING",
        ):
            continue
        env[k] = v
    env["PGCONNECT_TIMEOUT"] = "10"
    env["PGCLIENTENCODING"] = "UTF8"
    if extra:
        env.update(extra)
    return env


class Runner:
    def __init__(self, secrets: Secrets, pg_bin: Path, evidence: "Evidence"):
        self.secrets = secrets
        self.pg_bin = pg_bin
        self.evidence = evidence

    def tool(self, name: str) -> str:
        for cand in (self.pg_bin / f"{name}.exe", self.pg_bin / name):
            if cand.is_file():
                return str(cand)
        found = shutil.which(name)
        if not found:
            raise RehearsalError(f"PostgreSQL tool {name!r} not found in {self.pg_bin} or PATH")
        return found

    def psql(
        self,
        database: str,
        sql: str,
        *,
        role_key: str = "superuser",
        timeout: int = 120,
        record: bool = True,
    ) -> str:
        psql = self.tool("psql")
        role = self.secrets.role(role_key)
        cmd = [
            psql, "-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1", "--no-password",
            "-h", self.secrets.host, "-p", str(self.secrets.port),
            "-U", role["name"], "-d", database,
        ]
        env = clean_env({
            "PGPASSWORD": role["password"],
            "PGOPTIONS": "-c client_min_messages=warning",
        })
        if record:
            self.evidence.command({
                "tool": "psql",
                "role": role["name"],
                "database": database,
                "sql_sha256": hashlib.sha256(sql.encode("utf-8")).hexdigest(),
                "sql_preview": self.secrets.redact(" ".join(sql.split()))[:160],
            })
        try:
            proc = subprocess.run(
                cmd, input=sql, text=True, capture_output=True, env=env,
                timeout=timeout, encoding="utf-8", errors="replace",
            )
        except subprocess.TimeoutExpired:
            raise RehearsalError("psql timed out") from None
        if proc.returncode != 0:
            msg = self.secrets.redact((proc.stderr or proc.stdout or "").strip())
            raise RehearsalError(f"psql failed (exit {proc.returncode}): {msg[:800]}")
        return proc.stdout

    def run(
        self,
        argv: list[str],
        *,
        env_extra: dict[str, str] | None = None,
        timeout: int = 180,
        allow_failure: bool = False,
        record_label: str | None = None,
        redact_argv_tokens: tuple[str, ...] = (),
        redact_output: bool = True,
    ) -> tuple[int, str, str]:
        env = clean_env(env_extra)
        display = list(argv)
        for i, tok in enumerate(display):
            if tok in redact_argv_tokens and i + 1 < len(display):
                display[i + 1] = "<redacted>"
        if record_label is not None or env_extra is None:
            self.evidence.command({
                "tool": Path(argv[0]).name,
                "argv": [self.secrets.redact(x) for x in display],
            })
        try:
            proc = subprocess.run(
                argv, text=True, capture_output=True, env=env, timeout=timeout,
                encoding="utf-8", errors="replace",
            )
        except subprocess.TimeoutExpired:
            raise RehearsalError(f"{Path(argv[0]).name} timed out") from None
        except FileNotFoundError:
            raise RehearsalError(f"executable not found: {argv[0]}") from None
        out = proc.stdout or ""
        if redact_output:
            out = self.secrets.redact(out)
        err = self.secrets.redact(proc.stderr or "")
        if proc.returncode != 0 and not allow_failure:
            raise RehearsalError(
                f"{Path(argv[0]).name} {display[1] if len(display) > 1 else ''} failed "
                f"(exit {proc.returncode}): {(err or out).strip()[:800]}"
            )
        return proc.returncode, out, err


class Evidence:
    def __init__(self, out_dir: Path, secrets: Secrets):
        self.out_dir = out_dir
        self.secrets = secrets
        self.commands: list[dict[str, Any]] = []
        self.report: dict[str, Any] = {"schema": REPORT_SCHEMA}

    def command(self, entry: dict[str, Any]) -> None:
        self.commands.append(entry)

    def sanitize_obj(self, obj: Any) -> Any:
        text = self.secrets.redact(json.dumps(obj, sort_keys=True))
        return json.loads(text)

    def write_json(self, path: Path, obj: Any) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        safe = self.sanitize_obj(obj)
        path.write_text(json.dumps(safe, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")

    def write_text(self, path: Path, text: str) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(self.secrets.redact(text), encoding="utf-8", newline="\n")


# ---------------------------------------------------------------------------
# Synthetic fixtures and envelope construction (no database)
# ---------------------------------------------------------------------------


def _canonical_source_bytes(obj: Any) -> bytes:
    return (json.dumps(obj, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode("utf-8")


def synthetic_fixture_files() -> dict[str, Any]:
    """Deterministic synthetic legacy corpus covering all families."""
    import legacy_migrate as _lm

    alpha_rid = _lm.role_id_for("synth_alpha")
    beta_rid = 3_000_000_001  # deliberately different from role_id_for(synth_beta)
    return {
        # --- synth_alpha: every family/domain, canonical forms ---
        "progress_synth_alpha.json": {
            "role_id": alpha_rid,
            "gender": 1,
            "role_name": "RehearsalAlpha",
            "second_role_name": "RehearsalAlpha2",
            "named": True,
            "map_id": 11001,
            "task": {
                "task_id": 1001,
                "task_type": 1,
                "step_idx": 1,
                "progress": [[1, 2]],
                "finished": [],
            },
            "items": [[2001, 3], [2002, 1]],
        },
        "prog_synth_alpha.json": {
            "migrated": 2,
            "recovered_creation_reward": True,
            "tutorial_gacha_reconciled": False,
            "wallet": {"1": 500, "2": 12},
            "chars": {
                "7362406472674001001": {
                    "level": 12,
                    "exp": 340,
                    "break_level": 1,
                    "claimed_break_lvs": [1],
                    "motive_uniq_id": 8100000000000000001,
                    "skin_id": 2,
                },
                "7362406472674001002": {
                    "level": 1,
                    "exp": 0,
                    "break_level": 0,
                    "claimed_break_lvs": [],
                    "motive_uniq_id": 0,
                    "skin_id": 0,
                },
            },
            "team_level": 5,
            "team_exp": 70,
            "pending_team_exp": 3,
            "claimed_levels": [1, 2],
            "side_tasks": {
                "side_a": {
                    "task_id": 2001,
                    "task_type": 2,
                    "step_idx": 1,
                    "progress": [[1, 1]],
                    "finished": [],
                    "subquest": False,
                }
            },
            "accepted_tasks": [2001, 2002],
            "completed_tasks": [1001],
            "task_finish_claimed": [1001],
            "task_rewards_claimed": ["task:1001"],
            "motives": {
                "8100000000000000001": {
                    "uniq_id": 8100000000000000001,
                    "motive_id": 5101,
                    "level": 2,
                    "exp": 3,
                    "refine": 0,
                    "break_level": 0,
                    "lock_state": False,
                }
            },
            "equipment": {
                "9100000000000000001": {
                    "uid": 9100000000000000001,
                    "tid": 6101,
                    "owner_uid": 0,
                    "refine": [1, 0],
                    "enchant_slots": [],
                    "is_lock": False,
                }
            },
            "next_motive_id": 8100000000000000010,
            "next_equip_id": 9100000000000000010,
            "profile": {
                "head_icon_id": 7,
                "introduction": "Alpha",
                "display_chars": [7362406472674001001],
            },
            "activity": {"claimed": [1]},
            "shop_counts": {"1": {"period": "daily", "count": 2}},
            "shop_purchases": {"2": 1},
            "observe_collection": {"1": 2},
            "expose_counts": {"3": 4},
            "urban_memory_exp": 10,
            "urban_memory_level": 2,
            "wind_roads": [1, 2],
            "world_time": 100,
            "world_weather": 2,
            "world_time_locked": False,
            "world_time_anchor_ms": 1000,
            "stamina": 50,
            "stamina_fulltime_ms": 2000,
            "buffs": [],
            "letters_read": [1],
            "letters_replied": [[1, 2]],
            "letters_rewarded": [1],
            "exchanges_done": [1],
            "blind_draws": [[1, 100]],
            "red_points": {
                "read": [1],
                "static_read": [2],
                "dynamic_read": [[1, 2]],
                "new_items": [3],
                "new_chars": [7362406472674001001],
            },
            "client_accept_conds": [],
            "unlock_notified": [1],
            "tracked_tasks": [[1, 2, 3]],
            "world_level": 3,
            "world_level_max": 10,
            "dungeon": {},
            "guide_reads": [1],
            "gm_seq": 4,
            "patrol_kills": [{"monster_id": 4201104, "killed_at_ms": 1000}],
            "side_extension": {"x": 1},
        },
        "progress_synth_alpha_chars.json": [1001, 1006],
        "progress_synth_alpha_team.json": {
            "slot": 1,
            "members": [
                [7362406472674000001, 1001, [[1, 6101, 1]]],
                [73624064726740001, 1006],
            ],
        },
        "progress_synth_alpha_mails.json": [5002],
        "mail_synth_alpha.json": {
            "claimed": [],
            "deleted": [5003],
            "delivered": [5001],
            "read": [5001],
        },
        "ach_synth_alpha.json": {
            "progress": {"1": 5, "2": 0},
            "completed": [1],
            "claimed": [1],
            "claimed_groups": [1],
            "finish_time": {"1": 123456789},
        },
        "chars_synth_alpha.json": {
            "7362406472674001001": [12, 340],
            "7362406472674001002": [1, 0],
            "7362406472674001006": [3, 0],
        },
        "wallet_synth_alpha.json": {"money": 500},
        "unlock_read_synth_alpha.json": [1, 2, 3],
        "collect_synth_alpha.json": {
            "next_id": 5,
            "items": [{"uniq": 1, "item_id": 1001, "count": 1}],
            "maze_claimed": [],
            "unlocked_world": [1],
        },
        "interact_synth_alpha.json": {"items": [{"inst_id": 11, "state": 1}]},
        "npc_interact_synth_alpha.json": {"items": [{"inst_id": 21, "value": 1}]},
        "guide_synth_alpha.json": {
            "events": {"1": 1},
            "guides": {"2": 2},
            "rewarded": [],
        },
        "world_synth_alpha.json": {
            "current_savepoint": 1,
            "savepoints": [1, 2],
            "teleports": [1001],
            "discovered_subregions": [1],
            "host_map_id": 11001,
            "host_pos": [1, 2],
        },
        "events_synth_alpha.json": {"day": 3, "login_days": 7},
        "newbie_synth_alpha.json": {"newbies": {"1": 1}, "stages": {"1": 1}},
        "acttask_synth_alpha.json": {"tasks": {"1": 1}},
        "affinity_quest_synth_alpha.json": {"schema": 1, "quotas": {"1": 2}},
        "story_letters_synth_alpha.json": {"schema": 1, "delivered": [1, 2]},
        # --- synth_beta: legacy variants / defaults ---
        "progress_synth_beta.json": {
            "role_id": beta_rid,
            "gender": 2,
            "role_name": "RehearsalBeta",
            "second_role_name": "",
            "named": False,
            "map_id": 11002,
        },
        "prog_synth_beta.json": {"migrated": 1, "wallet": {"1": 25}},
        "progress_synth_beta_chars.json": [1006],
        "progress_synth_beta_team.json": {"slot": 0, "members": []},
        "mail_synth_beta.json": {"claimed": [], "deleted": [], "delivered": [7001]},
        "ach_synth_beta.json": {"progress": {}, "completed": [], "claimed": []},
        "chars_synth_beta.json": [1006],
        "wallet_synth_beta.json": 25,
        "unlock_read_synth_beta.json": [9],
        "events_synth_beta.json": {"day": 1, "login_days": 2},
        # --- protected hold + unowned records (must be excluded) ---
        "progress_tester1.json": {
            "role_id": _lm.role_id_for("tester1"),
            "gender": 1,
            "role_name": "Protected",
            "second_role_name": "",
            "named": True,
            "map_id": 1001,
            "task": None,
            "items": [],
        },
        "prog_tester1.json": {"migrated": 2, "wallet": {"1": 1}},
        "prog_.json": {"migrated": 2},
        "progress.json": {
            "role_id": 1,
            "gender": 1,
            "role_name": "Unowned",
            "second_role_name": "",
            "named": False,
            "map_id": 1,
            "task": None,
            "items": [],
        },
        "ach_.json": {"progress": {}, "completed": [], "claimed": []},
        "newbie_.json": {"newbies": {}, "stages": {}},
    }


def write_synthetic_source(source_dir: Path) -> dict[str, str]:
    if source_dir.exists():
        shutil.rmtree(source_dir)
    source_dir.mkdir(parents=True, exist_ok=True)
    hashes: dict[str, str] = {}
    for name, obj in sorted(synthetic_fixture_files().items()):
        raw = _canonical_source_bytes(obj)
        path = source_dir / name
        path.write_bytes(raw)
        hashes[name] = hashlib.sha256(raw).hexdigest()
    return hashes


def build_synthetic_envelopes(evidence_dir: Path) -> dict[str, Any]:
    source_dir = evidence_dir / "synthetic" / "source"
    build_dir = evidence_dir / "synthetic" / "build"
    source_hashes = write_synthetic_source(source_dir)
    if build_dir.exists():
        shutil.rmtree(build_dir)
    manifest = g3.build_envelopes(source_dir, build_dir)
    counts = manifest["counts"]
    if counts["accounts_total"] != 3 or counts["envelopes_written"] != 2:
        raise RehearsalError(f"unexpected synthetic build counts: {counts}")
    if counts["protected_holds"] != 1 or counts["accounts_protected_hold"] != 1:
        raise RehearsalError(f"protected hold exclusion failed: {counts}")
    if counts["unowned_records"] != 4 or counts["quarantine_blocking"] < 4:
        raise RehearsalError(f"unowned record exclusion failed: {counts}")
    if counts["accounts_excluded_from_import"] != 1:
        raise RehearsalError(f"expected 1 excluded synthetic account: {counts}")
    if not manifest["source_digest"]["source_unchanged"]:
        raise RehearsalError("synthetic source changed during build")
    # Confirm the alpha envelope covers every helper document key.
    alpha = json.loads((build_dir / "envelopes" / "synth_alpha.json").read_text(encoding="utf-8"))
    if set(alpha["documents"].keys()) != set(g3.DOCUMENT_KEYS):
        raise RehearsalError("synthetic alpha envelope missing document domains")
    return {
        "source_dir": source_dir,
        "build_dir": build_dir,
        "manifest": manifest,
        "manifest_path": build_dir / "manifest.json",
        "source_hashes": source_hashes,
    }


def load_isolated_corpus(manifest_path: Path) -> dict[str, Any]:
    if not manifest_path.is_file():
        raise RehearsalError(f"isolated manifest not found: {manifest_path}")
    raw = manifest_path.read_bytes()
    manifest = _strict_json(raw, "isolated manifest")
    if manifest.get("schema") != g3.G3_MANIFEST_SCHEMA:
        raise RehearsalError("isolated manifest schema mismatch")
    protected_holds = manifest.get("protected_holds") or []
    unowned = manifest.get("unowned_records") or []
    if len(protected_holds) != 5:
        raise RehearsalError(f"isolated manifest expected 5 protected holds, found {len(protected_holds)}")
    if len(unowned) != 4:
        raise RehearsalError(f"isolated manifest expected 4 unowned records, found {len(unowned)}")
    protected_keys = {h["account_key"] for h in protected_holds}
    by_key = {a["account_key"]: a for a in manifest.get("accounts", [])}
    selected: list[dict[str, Any]] = []
    for key in REAL_SAMPLE_KEYS:
        entry = by_key.get(key)
        if entry is None:
            raise RehearsalError(f"isolated sample account missing from manifest: {key!r}")
        if key in protected_keys or entry.get("protected") or entry.get("candidate_status") == "protected_hold":
            raise RehearsalError(f"isolated sample account is protected: {key!r}")
        if not entry.get("eligible_for_import") or entry.get("g3_status") != "envelope_built":
            raise RehearsalError(f"isolated sample account is not eligible: {key!r}")
        if entry.get("g3_status") in ("blocked", "protected_hold"):
            raise RehearsalError(f"isolated sample account status invalid: {key!r}")
        selected.append(entry)
    manifest_dir = manifest_path.resolve().parent
    for entry in selected:
        env_path = manifest_dir.joinpath(*entry["envelope_file"].split("/"))
        if not env_path.is_file():
            raise RehearsalError(f"isolated envelope missing: {entry['envelope_file']}")
        file_sha = hashlib.sha256(env_path.read_bytes()).hexdigest()
        if file_sha != entry.get("envelope_file_sha256"):
            raise RehearsalError(f"isolated envelope file hash mismatch: {entry['envelope_file']}")
    return {
        "manifest_path": manifest_path,
        "manifest": manifest,
        "manifest_sha256": hashlib.sha256(raw).hexdigest(),
        "manifest_dir": manifest_dir,
        "selected": selected,
        "protected_holds": protected_holds,
        "unowned_records": unowned,
    }


# ---------------------------------------------------------------------------
# Expected state projection from an envelope (mirrors tinsley-store g3.rs)
# ---------------------------------------------------------------------------


def _as_obj(v: Any, path: str = "") -> dict[str, Any]:
    if not isinstance(v, dict):
        raise RehearsalError(f"expected projection: {path} must be an object")
    return v


def _as_arr(v: Any, path: str = "") -> list[Any]:
    if not isinstance(v, list):
        raise RehearsalError(f"expected projection: {path} must be an array")
    return v


def _pv(v: Any) -> Any:
    return json.loads(json.dumps(v))


def _char_id_for_inst(inst_id: int) -> int:
    base = g3.OWNED_INST_ID_BASE
    if inst_id >= base and inst_id - base <= 0xFFFFFFFF:
        cid = inst_id - base
        if cid > 0:
            return cid
    return inst_id if inst_id > 0 else 1


def _project_quest_task(task: dict[str, Any], scope: str, task_key: str, include_subquest: bool) -> dict[str, Any]:
    return {
        "scope": scope,
        "task_key": task_key,
        "task_id": task["task_id"],
        "task_type": task.get("task_type", 0),
        "step_idx": task.get("step_idx", 0),
        "progress": _pv(task.get("progress", [])),
        "finished": _pv(task.get("finished", [])),
        "subquest": bool(task.get("subquest", False)),
        "_include_subquest": include_subquest,
    }


def _project_progression(prog: dict[str, Any] | None) -> dict[str, Any]:
    out: dict[str, Any] = {
        "present": prog is not None,
        "wallet": [],
        "chars": [],
        "motives": [],
        "equipment": [],
        "side_tasks": [],
        "accepted_tasks": [],
        "completed_tasks": [],
        "finish_claimed": [],
        "task_rewards_claimed": [],
        "team_level": None,
        "team_exp": None,
        "pending_team_exp": None,
        "claimed_levels": [],
        "next_motive_id": None,
        "next_equip_id": None,
        "docs": {},
    }
    if prog is None:
        return out
    obj = _as_obj(prog, "progression")
    docs: dict[str, dict[str, Any]] = {}
    overflow: dict[str, Any] = {}

    def push(domain: str, field: str, val: Any) -> None:
        docs.setdefault(domain, {})[field] = _pv(val)

    for key in sorted(obj.keys()):
        val = obj[key]
        if key == "wallet":
            for k, amount in obj["wallet"].items():
                out["wallet"].append({"money_type": int(k), "amount": amount})
            out["wallet"].sort(key=lambda r: r["money_type"])
        elif key == "chars":
            rows = []
            for k, ch in val.items():
                inst_id = int(k)
                ch = _as_obj(ch, f"progression.chars.{k}")
                rows.append({
                    "inst_id": inst_id,
                    "char_id": _char_id_for_inst(inst_id),
                    "level": ch.get("level", 1),
                    "exp": ch.get("exp", 0),
                    "break_level": ch.get("break_level", 0),
                    "claimed_break_levels": _pv(ch.get("claimed_break_lvs", [])),
                    "motive_uniq_id": ch.get("motive_uniq_id", 0),
                    "skin_id": ch.get("skin_id", 0),
                })
            out["chars"] = sorted(rows, key=lambda r: r["inst_id"])
        elif key == "motives":
            for k, item in val.items():
                out["motives"].append({
                    "kind": "motive",
                    "uniq_id": int(k),
                    "item_id": item["motive_id"],
                    "data": _pv(item),
                })
        elif key == "equipment":
            for k, item in val.items():
                out["equipment"].append({
                    "kind": "equipment",
                    "uniq_id": int(k),
                    "item_id": item["tid"],
                    "data": _pv(item),
                })
        elif key == "side_tasks":
            for idx, k in enumerate(sorted(val.keys())):
                task = dict(val[k])
                task.setdefault("task_type", 0)
                task["scope"] = "side"
                task["task_key"] = k
                task["slot"] = idx
                out["side_tasks"].append(task)
        elif key == "accepted_tasks":
            out["accepted_tasks"] = list(val)
        elif key == "completed_tasks":
            out["completed_tasks"] = list(val)
        elif key == "task_finish_claimed":
            out["finish_claimed"] = list(val)
        elif key == "task_rewards_claimed":
            out["task_rewards_claimed"] = list(val)
        elif key == "team_level":
            out["team_level"] = val
        elif key == "team_exp":
            out["team_exp"] = val
        elif key == "pending_team_exp":
            out["pending_team_exp"] = val
        elif key == "claimed_levels":
            out["claimed_levels"] = _pv(val)
        elif key == "next_motive_id":
            out["next_motive_id"] = val
        elif key == "next_equip_id":
            out["next_equip_id"] = val
        elif key in (
            "profile", "activity", "gacha", "store", "house", "affinity", "constellation",
            "world_skill", "talents", "coffee", "intel", "case",
        ):
            docs[f"progression.{key}"] = _pv(val)
        elif key == "temp_team":
            docs["progression.team_temp"] = _pv(val)
        elif key in ("shop_counts", "shop_purchases"):
            push("progression.shop", key, val)
        elif key in ("observe_collection", "expose_counts", "urban_memory_exp", "urban_memory_level", "wind_roads"):
            push("progression.observe", key, val)
        elif key in ("world_time", "world_weather", "world_time_locked", "world_time_anchor_ms"):
            push("progression.world_clock", key, val)
        elif key in ("stamina", "stamina_fulltime_ms"):
            push("progression.vitality", key, val)
        elif key == "buffs":
            push("progression.buffs", key, val)
        elif key in ("letters_read", "letters_rewarded", "exchanges_done", "letters_replied", "blind_draws", "red_points"):
            push("progression.social", key, val)
        elif key in ("client_accept_conds", "unlock_notified", "tracked_tasks"):
            push("progression.quest_aux", key, val)
        elif key in (
            "world_level", "world_level_max", "dungeon", "guide_reads", "recovered_creation_reward",
            "tutorial_gacha_reconciled", "migrated", "gm_seq", "patrol_kills",
        ):
            push("progression.misc", key, val)
        else:
            overflow[key] = _pv(val)
    if overflow:
        docs["progression.overflow"] = {"fields": overflow}
    docs["progression.meta"] = {"present_keys": sorted(obj.keys())}
    out["docs"] = docs
    return out


def project_envelope(envelope: dict[str, Any]) -> dict[str, Any]:
    """Return the expected relational/document rows that tinsley-store writes."""
    p = _project_progression(envelope.get("progression"))

    # --- progress / account_progress / bag_items ---
    progress = envelope.get("progress")
    progress_present = progress is not None
    progression_present = envelope.get("progression") is not None
    if progress_present:
        pr = _as_obj(progress, "progress")
        task = pr.get("task")
        main_task_id = task["task_id"] if isinstance(task, dict) else None
        if isinstance(task, dict):
            main_task_doc = {
                "task_id": task["task_id"],
                "task_type": task.get("task_type", 0),
                "step_idx": task.get("step_idx", 0),
                "progress": _pv(task.get("progress", [])),
                "finished": _pv(task.get("finished", [])),
            }
        else:
            main_task_doc = {}
        account_progress = {
            "role_id": pr["role_id"],
            "gender": pr["gender"],
            "role_name": pr["role_name"],
            "second_role_name": pr["second_role_name"],
            "named": pr["named"],
            "map_id": pr["map_id"],
            "main_task_id": main_task_id,
            "main_task_doc": main_task_doc,
            "progress_present": True,
            "progression_present": progression_present,
        }
        bag_items = [
            {"item_id": pair[0], "count": pair[1], "position": idx}
            for idx, pair in enumerate(pr.get("items", []))
        ]
        main_task = _project_quest_task(task, "main", "main", False) if isinstance(task, dict) else None
    else:
        account_progress = {
            "role_id": None,
            "gender": None,
            "role_name": None,
            "second_role_name": None,
            "named": False,
            "map_id": None,
            "main_task_id": None,
            "main_task_doc": {},
            "progress_present": False,
            "progression_present": progression_present,
        }
        bag_items = []
        main_task = None

    # --- team ---
    team = envelope.get("team")
    team_slot = 1
    team_members: list[dict[str, Any]] = []
    if isinstance(team, dict):
        team_slot = team.get("slot", 1)
        for idx, member in enumerate(team.get("members", [])):
            if len(member) == 3:
                gems = _pv(member[2])
                has_gems = True
            else:
                gems = []
                has_gems = False
            team_members.append({
                "position": idx,
                "inst_id": member[0],
                "char_id": member[1],
                "gems": gems,
                "has_gems": has_gems,
            })
    team_state = {
        "slot": team_slot,
        "team_level": p["team_level"] if p["team_level"] is not None else 1,
        "team_exp": p["team_exp"] if p["team_exp"] is not None else 0,
        "pending_team_exp": p["pending_team_exp"] if p["pending_team_exp"] is not None else 0,
        "claimed_levels": p["claimed_levels"] if p["claimed_levels"] is not None else [],
    }

    # --- chars ---
    char_levels = []
    for k, pair in (envelope.get("chars") or {}).items():
        if not isinstance(pair, list) or len(pair) != 2:
            raise RehearsalError(f"expected projection: chars.{k} invalid")
        char_levels.append({"inst_id": int(k), "level": pair[0], "exp": pair[1]})
    char_levels.sort(key=lambda r: r["inst_id"])

    # --- quest states / accepted / completions / claims ---
    quest_states: list[dict[str, Any]] = []
    if main_task is not None:
        mt = dict(main_task)
        mt.pop("_include_subquest", None)
        mt["slot"] = 0
        quest_states.append(mt)
    for task in p["side_tasks"]:
        st = {
            "scope": "side",
            "task_key": task["task_key"],
            "slot": task["slot"],
            "task_id": task["task_id"],
            "task_type": task.get("task_type", 0),
            "step_idx": task.get("step_idx", 0),
            "progress": _pv(task.get("progress", [])),
            "finished": _pv(task.get("finished", [])),
            "subquest": bool(task.get("subquest", False)),
        }
        quest_states.append(st)
    quest_states.sort(key=lambda r: (r["scope"], r["task_key"]))
    quest_accepted = [{"task_id": tid, "position": idx} for idx, tid in enumerate(p["accepted_tasks"])]
    completions_map: dict[int, list[Any]] = {}
    for idx, tid in enumerate(p["completed_tasks"]):
        completions_map.setdefault(tid, [None, None])[0] = idx
    for idx, tid in enumerate(p["finish_claimed"]):
        completions_map.setdefault(tid, [None, None])[1] = idx
    quest_completions = [
        {
            "task_id": tid,
            "completed": vals[0] is not None,
            "completed_pos": vals[0],
            "finish_claimed": vals[1] is not None,
            "finish_claimed_pos": vals[1],
        }
        for tid, vals in sorted(completions_map.items())
    ]
    account_claims = [
        {"claim_domain": "quest_reward", "claim_key": key, "position": idx}
        for idx, key in enumerate(p["task_rewards_claimed"])
    ]

    # --- achievements ---
    ach = envelope.get("achievements") or {}
    ach_rows: dict[int, dict[str, Any]] = {}
    prog_obj = ach.get("progress") or {}
    for pos, key in enumerate(sorted(prog_obj.keys())):
        aid = int(key)
        row = ach_rows.setdefault(aid, {
            "achievement_id": aid, "progress": 0, "progress_pos": None,
            "completed": False, "completed_pos": None, "claimed": False, "claimed_pos": None,
            "claimed_group": False, "claimed_group_pos": None, "finish_time_ms": None,
        })
        row["progress"] = prog_obj[key]
        row["progress_pos"] = pos
    for field, flag, pos_field in (
        ("completed", "completed", "completed_pos"),
        ("claimed", "claimed", "claimed_pos"),
        ("claimed_groups", "claimed_group", "claimed_group_pos"),
    ):
        for pos, aid in enumerate(ach.get(field, [])):
            row = ach_rows.setdefault(int(aid), {
                "achievement_id": int(aid), "progress": 0, "progress_pos": None,
                "completed": False, "completed_pos": None, "claimed": False, "claimed_pos": None,
                "claimed_group": False, "claimed_group_pos": None, "finish_time_ms": None,
            })
            row[flag] = True
            row[pos_field] = pos
    for key, ms in (ach.get("finish_time") or {}).items():
        aid = int(key)
        row = ach_rows.setdefault(aid, {
            "achievement_id": aid, "progress": 0, "progress_pos": None,
            "completed": False, "completed_pos": None, "claimed": False, "claimed_pos": None,
            "claimed_group": False, "claimed_group_pos": None, "finish_time_ms": None,
        })
        row["finish_time_ms"] = ms
    achievement_state = [ach_rows[k] for k in sorted(ach_rows.keys())]

    # --- mail ---
    mail = envelope.get("mail_state") or {}
    mail_rows: dict[int, dict[str, Any]] = {}
    for field in ("claimed", "deleted", "delivered", "read"):
        for mid in mail.get(field, []):
            row = mail_rows.setdefault(int(mid), {
                "mail_id": int(mid), "delivered": False, "read": False,
                "claimed": False, "deleted": False,
            })
            row[field] = True
    account_mail = [mail_rows[k] for k in sorted(mail_rows.keys())]

    # --- documents ---
    docs: dict[str, Any] = {k: _pv(v) for k, v in p["docs"].items()}
    for key, val in (envelope.get("documents") or {}).items():
        if key in ("unlock_read", "events"):
            doc = {"value": _pv(val)}
        else:
            doc = _pv(val)
        docs[key] = doc
    account_documents = [
        {"domain": domain, "doc_schema": 1, "doc_rev": 1, "doc": docs[domain]}
        for domain in sorted(docs.keys())
    ]

    return {
        "accounts": {
            "next_motive_id": p["next_motive_id"] if p["next_motive_id"] is not None else 8000000000000000000,
            "next_equip_id": p["next_equip_id"] if p["next_equip_id"] is not None else 9000000000000000000,
        },
        "account_progress": account_progress,
        "bag_items": bag_items,
        "wallets": p["wallet"],
        "wallet_legacy": {"amount": envelope.get("wallet", 0) if envelope.get("wallet") is not None else 0},
        "characters": p["chars"],
        "character_levels": char_levels,
        "unique_items": sorted(p["motives"] + p["equipment"], key=lambda r: (r["kind"], r["uniq_id"])),
        "account_roster": [
            {"position": idx, "char_id": cid}
            for idx, cid in enumerate(envelope.get("roster") or [])
        ],
        "team_state": team_state,
        "team_members": team_members,
        "quest_states": quest_states,
        "quest_accepted": quest_accepted,
        "quest_completions": quest_completions,
        "account_claims": account_claims,
        "achievement_state": achievement_state,
        "account_mail": account_mail,
        "account_documents": account_documents,
        "_doc_split": {
            "progression_documents": len(p["docs"]),
            "helper_documents": len(envelope.get("documents") or {}),
        },
    }


# ---------------------------------------------------------------------------
# Database inspection
# ---------------------------------------------------------------------------


def _sql_lit(value: str) -> str:
    return "'" + str(value).replace("'", "''") + "'"


def _validate_uuid(account_id: str) -> str:
    if not UUID_RE.fullmatch(account_id):
        raise RehearsalError(f"invalid account UUID: {account_id!r}")
    return account_id


def state_query(account_id: str) -> str:
    aid = _validate_uuid(account_id)

    def arr(sql: str) -> str:
        return f"COALESCE((SELECT json_agg(row_to_json(x)) FROM ({sql}) x), '[]'::json)"

    def one(sql: str) -> str:
        return f"(SELECT row_to_json(x) FROM ({sql}) x)"

    parts = [
        "'accounts'", one(
            f"SELECT state_rev, next_motive_id, next_equip_id, role_id, status, existing_account, username_norm "
            f"FROM game.accounts WHERE account_id = {_sql_lit(aid)}"
        ),
        "'account_progress'", one(
            "SELECT role_id, gender, role_name, second_role_name, named, map_id, main_task_id, "
            "main_task_doc, progress_present, progression_present FROM game.account_progress "
            f"WHERE account_id = {_sql_lit(aid)}"
        ),
        "'bag_items'", arr(
            "SELECT item_id, count, position FROM game.bag_items "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY position, item_id"
        ),
        "'wallets'", arr(
            "SELECT money_type, amount FROM game.wallets "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY money_type"
        ),
        "'wallet_legacy'", one(
            f"SELECT amount FROM game.wallet_legacy WHERE account_id = {_sql_lit(aid)}"
        ),
        "'characters'", arr(
            "SELECT inst_id, char_id, level, exp, break_level, claimed_break_levels, motive_uniq_id, skin_id "
            f"FROM game.characters WHERE account_id = {_sql_lit(aid)} ORDER BY inst_id"
        ),
        "'character_levels'", arr(
            "SELECT inst_id, level, exp FROM game.character_levels "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY inst_id"
        ),
        "'unique_items'", arr(
            "SELECT kind, uniq_id, item_id, data FROM game.unique_items "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY kind, uniq_id"
        ),
        "'account_roster'", arr(
            "SELECT position, char_id FROM game.account_roster "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY position"
        ),
        "'team_state'", one(
            "SELECT slot, team_level, team_exp, pending_team_exp, claimed_levels FROM game.team_state "
            f"WHERE account_id = {_sql_lit(aid)}"
        ),
        "'team_members'", arr(
            "SELECT position, inst_id, char_id, gems, has_gems FROM game.team_members "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY position"
        ),
        "'quest_states'", arr(
            "SELECT scope, task_key, slot, task_id, task_type, step_idx, progress, finished, subquest "
            f"FROM game.quest_states WHERE account_id = {_sql_lit(aid)} ORDER BY scope, task_key"
        ),
        "'quest_accepted'", arr(
            "SELECT task_id, position FROM game.quest_accepted "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY position"
        ),
        "'quest_completions'", arr(
            "SELECT task_id, completed, completed_pos, finish_claimed, finish_claimed_pos "
            f"FROM game.quest_completions WHERE account_id = {_sql_lit(aid)} ORDER BY task_id"
        ),
        "'account_claims'", arr(
            "SELECT claim_domain, claim_key, position FROM game.account_claims "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY position"
        ),
        "'achievement_state'", arr(
            "SELECT achievement_id, progress, progress_pos, completed, completed_pos, claimed, claimed_pos, "
            "claimed_group, claimed_group_pos, finish_time_ms FROM game.achievement_state "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY achievement_id"
        ),
        "'account_mail'", arr(
            "SELECT mail_id, (delivered_at IS NOT NULL) AS delivered, (read_at IS NOT NULL) AS read, "
            "(claimed_at IS NOT NULL) AS claimed, (deleted_at IS NOT NULL) AS deleted "
            f"FROM game.account_mail WHERE account_id = {_sql_lit(aid)} ORDER BY mail_id"
        ),
        "'account_documents'", arr(
            "SELECT domain, doc_schema, doc_rev, doc FROM game.account_documents "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY domain"
        ),
        "'legacy_import_log'", arr(
            "SELECT import_run::text AS import_run, domain, legacy_key, source_file, source_sha256, "
            "source_record_hash, outcome, detail FROM ops.legacy_import_log "
            f"WHERE account_id = {_sql_lit(aid)} ORDER BY import_run, domain, legacy_key"
        ),
    ]
    pairs = ", ".join(parts)
    return f"SELECT json_build_object({pairs})::text;"


def fetch_account_state(runner: Runner, db: str, account_id: str, *, role_key: str = "backup") -> dict[str, Any]:
    raw = runner.psql(db, state_query(account_id), role_key=role_key, record=False).strip()
    if not raw:
        raise RehearsalError("state query returned no rows")
    return json.loads(raw)


def deep_diff(expected: Any, actual: Any, path: str = "", out: list[str] | None = None, limit: int = 20) -> list[str]:
    if out is None:
        out = []
    if len(out) >= limit:
        return out
    if isinstance(expected, bool) or isinstance(actual, bool):
        if not (isinstance(expected, bool) and isinstance(actual, bool) and expected == actual):
            out.append(f"{path or '$'}: expected {expected!r} got {actual!r}")
        return out
    if isinstance(expected, dict) and isinstance(actual, dict):
        for k in sorted(set(expected.keys()) | set(actual.keys())):
            if k not in expected:
                out.append(f"{path}.{k}: unexpected key (actual={actual[k]!r})")
            elif k not in actual:
                out.append(f"{path}.{k}: missing key (expected={expected[k]!r})")
            else:
                deep_diff(expected[k], actual[k], f"{path}.{k}" if path else k, out, limit)
            if len(out) >= limit:
                break
        return out
    if isinstance(expected, list) and isinstance(actual, list):
        if len(expected) != len(actual):
            out.append(f"{path}: expected {len(expected)} rows got {len(actual)}")
        for idx, (e, a) in enumerate(zip(expected, actual)):
            deep_diff(e, a, f"{path}[{idx}]", out, limit)
            if len(out) >= limit:
                break
        return out
    if expected != actual:
        out.append(f"{path or '$'}: expected {expected!r} got {actual!r}")
    return out


def summarize_state_changes(
    before: dict[str, Any],
    after: dict[str, Any],
    *,
    limit: int = 50,
) -> dict[str, Any]:
    """Summarize table/document changes between two fetched account states.

    Used to capture the post-login boundary commit diff and verify that
    unknown progression fields in ``progression.overflow`` are preserved
    (retained document, no lost fields) without emitting full unrelated state.
    """
    tables_changed: dict[str, list[str]] = {}
    for table in STATE_QUERY_TABLES:
        if table == "account_documents":
            continue
        exp = before.get(table)
        act = after.get(table)
        diffs = deep_diff(exp, act, path=table, limit=10)
        if diffs:
            tables_changed[table] = diffs
    acc_diffs = deep_diff(before.get("accounts"), after.get("accounts"), path="accounts", limit=10)
    if acc_diffs:
        tables_changed["accounts"] = acc_diffs

    def docs_map(state: dict[str, Any]) -> dict[str, dict[str, Any]]:
        out: dict[str, dict[str, Any]] = {}
        for row in state.get("account_documents") or []:
            out[str(row.get("domain"))] = row
        return out

    pre_docs = docs_map(before)
    post_docs = docs_map(after)
    removed = sorted(set(pre_docs) - set(post_docs))
    added = sorted(set(post_docs) - set(pre_docs))
    changed: list[str] = []
    rev_changed: list[str] = []
    unchanged = 0
    for domain in sorted(set(pre_docs) & set(post_docs)):
        a = pre_docs[domain]
        b = post_docs[domain]
        if json.dumps(a.get("doc"), sort_keys=True) != json.dumps(b.get("doc"), sort_keys=True) \
                or a.get("doc_schema") != b.get("doc_schema"):
            changed.append(domain)
        elif a.get("doc_rev") != b.get("doc_rev"):
            rev_changed.append(domain)
        else:
            unchanged += 1

    pre_overflow = pre_docs.get("progression.overflow")
    post_overflow = post_docs.get("progression.overflow")
    pre_overflow_doc = pre_overflow.get("doc") if pre_overflow else None
    post_overflow_doc = post_overflow.get("doc") if post_overflow else None
    pre_fields = {}
    if isinstance(pre_overflow_doc, dict) and isinstance(pre_overflow_doc.get("fields"), dict):
        pre_fields = pre_overflow_doc["fields"]
    post_fields = {}
    if isinstance(post_overflow_doc, dict) and isinstance(post_overflow_doc.get("fields"), dict):
        post_fields = post_overflow_doc["fields"]
    lost_fields = sorted(set(pre_fields) - set(post_fields))
    preserved_fields = sorted(set(pre_fields) & set(post_fields))
    overflow_loss = bool(
        lost_fields
        or (pre_overflow is not None and post_overflow is None)
        or (pre_fields and pre_fields != post_fields)
    )
    overflow_retained = not overflow_loss
    return {
        "state_equal": before == after,
        "tables_changed": tables_changed,
        "accounts_changed": acc_diffs,
        "documents_removed": removed,
        "documents_added": added,
        "documents_changed": changed,
        "documents_doc_rev_changed_only": rev_changed,
        "documents_unchanged_count": unchanged,
        "documents_before_count": len(pre_docs),
        "documents_after_count": len(post_docs),
        "progression_overflow_before": pre_overflow_doc,
        "progression_overflow_after": post_overflow_doc,
        "progression_overflow_fields_lost": lost_fields,
        "progression_overflow_preserved_fields": preserved_fields,
        "progression_overflow_retained": overflow_retained,
        "progression_overflow_side_extension_present": "side_extension" in post_fields,
        "progression_overflow_loss_observed": overflow_loss,
    }


def progression_meta_present_keys(state: dict[str, Any]) -> list[str] | None:
    """Return the recorded ``progression.meta.present_keys`` list, if present."""
    for row in state.get("account_documents") or []:
        if str(row.get("domain")) == "progression.meta":
            doc = row.get("doc")
            if isinstance(doc, dict) and isinstance(doc.get("present_keys"), list):
                return [str(k) for k in doc["present_keys"]]
    return None


def state_content_snapshot(state: dict[str, Any], *, ignore_doc_rev: bool = False) -> dict[str, Any]:
    snap = json.loads(json.dumps(state))
    snap.pop("legacy_import_log", None)
    if "accounts" in snap and isinstance(snap["accounts"], dict):
        snap["accounts"].pop("state_rev", None)
        snap["accounts"].pop("status", None)
        snap["accounts"].pop("existing_account", None)
        snap["accounts"].pop("username_norm", None)
    if ignore_doc_rev:
        for doc in snap.get("account_documents") or []:
            doc.pop("doc_rev", None)
    return snap


def reconcile_account(
    envelope: dict[str, Any],
    actual: dict[str, Any],
    *,
    import_run: str,
    envelope_sha256: str,
) -> dict[str, Any]:
    expected = project_envelope(envelope)
    tables: dict[str, Any] = {}
    ok = True
    for table in STATE_QUERY_TABLES:
        exp = expected[table]
        act = actual.get(table)
        if table in ("account_progress", "wallet_legacy", "team_state"):
            diffs = deep_diff(exp, act or {})
            exp_count = 1 if exp else 0
            act_count = 0 if act is None else 1
        else:
            diffs = deep_diff(exp, act or [])
            exp_count = len(exp)
            act_count = len(act or [])
        tables[table] = {
            "match": not diffs,
            "expected_rows": exp_count,
            "actual_rows": act_count,
            "diffs": diffs,
        }
        if diffs:
            ok = False
    # accounts projection (next id fences) compared separately.
    exp_acc = expected["accounts"]
    act_acc = actual.get("accounts") or {}
    acc_diffs = deep_diff(exp_acc, {k: act_acc.get(k) for k in exp_acc}, "accounts")
    tables["accounts"] = {
        "match": not acc_diffs,
        "expected_rows": 1,
        "actual_rows": 1 if act_acc else 0,
        "diffs": acc_diffs,
    }
    if acc_diffs:
        ok = False
    # legacy import log provenance
    logs = actual.get("legacy_import_log") or []
    log_row = None
    for row in logs:
        if row.get("domain") == "account_state" and row.get("legacy_key") == "envelope" \
                and row.get("source_sha256") == envelope_sha256 and row.get("outcome") == "imported":
            log_row = row
            break
    canonical_sha = g3.envelope_sha256(envelope)
    expected_record_hash = hashlib.sha256(g3.canonical_envelope_bytes(envelope)).hexdigest()
    provenance = {
        "legacy_import_log_rows": len(logs),
        "source_sha256_matches_envelope_sha256": bool(log_row and log_row.get("source_sha256") == envelope_sha256),
        "import_run_matches_deterministic_run_id": bool(log_row and log_row.get("import_run") == import_run),
        "source_record_hash": log_row.get("source_record_hash") if log_row else None,
        "source_record_hash_matches_canonical_envelope_sha256": bool(
            log_row and log_row.get("source_record_hash") == expected_record_hash == canonical_sha
        ),
        "source_file": log_row.get("source_file") if log_row else None,
        "outcome": log_row.get("outcome") if log_row else None,
        "detail": log_row.get("detail") if log_row else None,
        "credential_material_in_log": False,
    }
    if not log_row:
        ok = False
    # group domains
    groups: dict[str, Any] = {}
    for group, tables_in_group in DOMAIN_GROUPS.items():
        if group == "documents":
            split = expected["_doc_split"]
            actual_docs = actual.get("account_documents") or []
            act_prog_docs = sum(1 for d in actual_docs if str(d.get("domain", "")).startswith("progression."))
            act_helper_docs = len(actual_docs) - act_prog_docs
            groups[group] = {
                "match": tables["account_documents"]["match"]
                and act_prog_docs == split["progression_documents"]
                and act_helper_docs == split["helper_documents"],
                "progression_documents": act_prog_docs,
                "helper_documents": act_helper_docs,
                "expected_progression_documents": split["progression_documents"],
                "expected_helper_documents": split["helper_documents"],
            }
        elif group == "progression":
            match = all(tables[t]["match"] for t in tables_in_group)
            actual_docs = actual.get("account_documents") or []
            expected_prog = expected["_doc_split"]["progression_documents"]
            got_prog = sum(1 for d in actual_docs if str(d.get("domain", "")).startswith("progression."))
            groups[group] = {
                "match": match and got_prog == expected_prog,
                "tables": list(tables_in_group),
                "progression_documents": got_prog,
                "expected_progression_documents": expected_prog,
            }
        else:
            groups[group] = {
                "match": all(tables[t]["match"] for t in tables_in_group),
                "tables": list(tables_in_group),
            }
        if not groups[group]["match"]:
            ok = False
    return {
        "ok": ok,
        "domains": groups,
        "tables": tables,
        "provenance": provenance,
    }


# ---------------------------------------------------------------------------
# Live rehearsal steps
# ---------------------------------------------------------------------------


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def wait_port(host: str, port: int, timeout: float = 20.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with socket.create_connection((host, port), timeout=0.5):
                return True
        except OSError:
            time.sleep(0.1)
    return False


def deterministic_account_id(label: str) -> str:
    digest = hashlib.sha256(f"g4-rehearsal-account-v1\n{label}".encode("utf-8")).digest()[:16]
    return str(uuid.UUID(bytes=digest, version=4))


def deterministic_injected_run_id(account_key: str, sha256_hex: str) -> str:
    payload = f"{account_key}\n{sha256_hex}\ng4-rollback-probe-v1".encode("utf-8")
    return str(uuid.UUID(bytes=hashlib.sha256(payload).digest()[:16], version=4))


def write_rollback_envelope(evidence_dir: Path, envelope: dict[str, Any]) -> tuple[Path, str]:
    mutated = json.loads(json.dumps(envelope))
    mutated["wallet"] = 9999
    if isinstance(mutated.get("progress"), dict):
        mutated["progress"]["role_name"] = "RollbackMustNotPersist"
        mutated["progress"]["items"] = [[9001, 1]]
    if isinstance(mutated.get("team"), dict):
        mutated["team"]["slot"] = 7
    out = evidence_dir / "synthetic" / "injected-failure-envelope.json"
    raw = g3.canonical_envelope_bytes(mutated) + b"\n"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(raw)
    return out, g3.envelope_sha256(mutated)


def parse_json_output(text: str, label: str) -> dict[str, Any]:
    text = text.strip()
    if not text:
        raise RehearsalError(f"{label}: empty JSON output")
    try:
        return json.loads(text)
    except ValueError:
        # Some tools may emit multiple lines; take the last JSON object line.
        for line in reversed(text.splitlines()):
            line = line.strip()
            if line.startswith("{"):
                try:
                    return json.loads(line)
                except ValueError:
                    continue
    raise RehearsalError(f"{label}: could not parse JSON output")


def stage_server_data(repo_data: Path, stage_data: Path) -> dict[str, Any]:
    if stage_data.exists():
        shutil.rmtree(stage_data)
    stage_data.mkdir(parents=True, exist_ok=True)
    copied: list[dict[str, Any]] = []
    for name in sorted(lm.AUTHORED_ALLOWLIST):
        if name == "pak_keys.json":
            continue
        src = repo_data / name
        if not src.is_file():
            continue
        dst = stage_data / name
        shutil.copy2(src, dst)
        copied.append({
            "name": name,
            "size": dst.stat().st_size,
            "sha256": hashlib.sha256(dst.read_bytes()).hexdigest(),
        })
    required = [
        "gameplay.json", "progression.json", "tasks.json", "drops.json", "case_catalog.json",
        "collection.json", "expose.json", "npcs.json", "patrol_monsters.json", "wind_roads.json",
        "business_rewards.json", "case_publish_tasks.json", "tmp_teams.json",
        "temporary_characters.json", "battle_attributes.json", "unlock.json",
    ]
    missing = [r for r in required if not (stage_data / r).is_file()]
    if missing:
        raise RehearsalError(f"stage data missing required authored datasets: {missing}")
    (stage_data / "logs").mkdir(exist_ok=True)
    return {"copied_files": len(copied), "files": copied}


class ServerProcess:
    def __init__(
        self,
        runner: Runner,
        secrets: Secrets,
        server_exe: Path,
        data_dir: Path,
        db: str,
        log_path: Path,
        gate_port: int,
        http_port: int,
    ):
        self.runner = runner
        self.secrets = secrets
        self.server_exe = server_exe
        self.data_dir = data_dir
        self.db = db
        self.log_path = log_path
        self.gate_port = gate_port
        self.http_port = http_port
        self.proc: subprocess.Popen | None = None
        self.log_handle = None

    def start(self) -> None:
        env = clean_env({
            "TINSLEY_DATA_DIR": str(self.data_dir),
            "TINSLEY_STORAGE_MODE": "postgres",
            "TINSLEY_ENABLE_G2_ACCOUNT_DB": "1",
            "TINSLEY_DATABASE_URL": self.secrets.url("server", self.db),
            "TINSLEY_GATE_PORT": str(self.gate_port),
            "TINSLEY_PUBLIC_GATE_PORT": str(self.gate_port),
            "TINSLEY_HTTP_PORT": str(self.http_port),
            "TINSLEY_LEASE_SECS": "300",
            "RUST_LOG": "info",
        })
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        self.log_handle = self.log_path.open("w", encoding="utf-8", errors="replace")
        self.proc = subprocess.Popen(
            [str(self.server_exe)],
            env=env,
            stdout=self.log_handle,
            stderr=subprocess.STDOUT,
            text=True,
        )
        if not wait_port("127.0.0.1", self.gate_port, timeout=30.0):
            self.stop()
            tail = self.secrets.redact(self.log_path.read_text(encoding="utf-8", errors="replace")[-2000:])
            raise RehearsalError(f"server did not listen on gate port: {tail}")
        if self.proc.poll() is not None:
            self.stop()
            raise RehearsalError("server exited before serving")

    def stop(self) -> None:
        if self.proc is not None and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                try:
                    self.proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    pass
        if self.log_handle is not None:
            try:
                self.log_handle.close()
            except OSError:
                pass
            self.log_handle = None

    def log_text(self) -> str:
        return self.log_path.read_text(encoding="utf-8", errors="replace")


def run_auth_smoke(runner: Runner, tools_exe: Path, port: int, username: str, password: str) -> dict[str, Any]:
    env = {
        "TINSLEY_PROBE_PASS": password,
        "TINSLEY_ACCOUNT_PASSWORD": password,
    }
    rc, out, err = runner.run(
        [
            str(tools_exe), "account", "auth-smoke",
            "--host", "127.0.0.1",
            "--port", str(port),
            "--username", username,
        ],
        env_extra=env,
        redact_argv_tokens=(),
    )
    payload = parse_json_output(out, "auth-smoke")
    return {"rc": rc, "accepted": bool(payload.get("accepted")), "result": payload.get("result"),
            "role_id": payload.get("role_id"), "username_echo_matches": payload.get("username_echo_matches"),
            "stderr": err.strip()[:300]}


# ---------------------------------------------------------------------------
# Main rehearsal
# ---------------------------------------------------------------------------


def perform_rehearsal(args: argparse.Namespace) -> int:
    secrets = Secrets(Path(args.secrets_file))
    evidence_dir = Path(args.evidence_dir)
    evidence_dir.mkdir(parents=True, exist_ok=True)
    evidence = Evidence(evidence_dir, secrets)
    clean_evidence_outputs(evidence_dir)
    runner = Runner(secrets, Path(args.pg_bin), evidence)

    database = args.database
    validate_database_target(database, recreate_existing=bool(args.recreate_existing))

    run_token = uuid.uuid4().hex[:8]
    pg_ok = False
    db_created = False
    recreated_existing = False
    scratch_restore_db: str | None = None
    server_proc: ServerProcess | None = None
    stage_root: Path | None = None
    try:
        # 0. Preconditions: PostgreSQL reachable; create a new database, or
        # only recreate an explicitly named tinsley_g4_rehearsal* database
        # when --recreate-existing is supplied.
        runner.psql("postgres", "SELECT 1;", role_key="superuser")
        pg_ok = True
        exists = runner.psql(
            "postgres",
            f"SELECT 1 FROM pg_database WHERE datname = {_sql_lit(database)};",
        ).strip()
        if exists:
            if not args.recreate_existing:
                raise Refusal(
                    f"database {database!r} already exists; refusing to overwrite "
                    "(use a new name or --recreate-existing for tinsley_g4_rehearsal*)"
                )
            runner.psql("postgres", drop_database_force_sql(database))
            still_exists = runner.psql(
                "postgres",
                f"SELECT 1 FROM pg_database WHERE datname = {_sql_lit(database)};",
            ).strip()
            if still_exists:
                raise RehearsalError(f"database {database!r} still exists after DROP ... WITH (FORCE)")
            recreated_existing = True
        runner.psql(
            "postgres",
            f'CREATE DATABASE "{database}" OWNER "{secrets.role_name("migrator")}" '
            "ENCODING 'UTF8' TEMPLATE template0;",
        )
        db_created = True
        grant_roles = (secrets.role_name("migrator"), secrets.role_name("server"),
                       secrets.role_name("blueprint"), secrets.role_name("backup"))
        grant_sql = [
            f'REVOKE ALL ON DATABASE "{database}" FROM PUBLIC;',
            *[f'GRANT CONNECT ON DATABASE "{database}" TO "{r}";' for r in grant_roles],
            f'REVOKE ALL ON SCHEMA public FROM PUBLIC;',
            f'GRANT USAGE ON SCHEMA public TO "{secrets.role_name("migrator")}";',
        ]
        runner.psql(database, "\n".join(grant_sql))

        # 1. Schema migrations (actual DB work, migration role).
        db_exe = Path(args.tinsley_db)
        if not db_exe.is_file():
            raise RehearsalError(f"tinsley-db binary not found: {db_exe}")
        migrate_env = {
            "TINSLEY_MIGRATOR_DATABASE_URL": secrets.url("migrator", database),
            "TINSLEY_DATABASE_URL": secrets.url("server", database),
        }
        rc, out, err = runner.run(
            [str(db_exe), "migrate"],
            env_extra=migrate_env,
            record_label="migrate",
        )
        migrate_report = parse_json_output(out, "migrate")
        expected_schema_version = migrate_report.get("expected_version")
        if (
            not isinstance(expected_schema_version, int)
            or expected_schema_version < 5
            or migrate_report.get("to_version") != expected_schema_version
        ):
            raise RehearsalError(f"unexpected migration report: {migrate_report}")
        rc, out, err = runner.run(
            [str(db_exe), "migrate"],
            env_extra=migrate_env,
            record_label="migrate-repeat",
        )
        migrate_repeat = parse_json_output(out, "migrate-repeat")
        if not migrate_repeat.get("already_current"):
            raise RehearsalError("second migrate was not a no-op")
        rc, out, err = runner.run(
            [str(db_exe), "health"],
            env_extra={"TINSLEY_DATABASE_URL": secrets.url("server", database)},
            record_label="health",
        )
        health = parse_json_output(out, "health")
        if (
            not health.get("ok")
            or health.get("schema_version") != expected_schema_version
            or health.get("expected_schema_version") != expected_schema_version
        ):
            raise RehearsalError(f"health check failed: {health}")
        evidence.report["database_setup"] = {
            "database": database,
            "created_new": True,
            "existing_database_present_before_run": bool(exists),
            "recreated_existing_database": recreated_existing,
            "recreate_existing_flag_used": bool(args.recreate_existing),
            "recreate_allowed_only_for_prefix": RECREATE_PREFIX,
            "recreate_drop_statement": (
                drop_database_force_sql(database) if recreated_existing else None
            ),
            "migrations": migrate_report,
            "migrate_repeat_noop": migrate_repeat.get("already_current"),
            "health": health,
            "run_token": run_token,
        }

        # 2. Synthetic fixtures -> envelope construction (no DB import).
        synth = build_synthetic_envelopes(evidence_dir)
        synth_manifest = synth["manifest"]
        evidence.report["envelope_construction"] = {
            "stage": "dry_run_construction_no_database_import",
            "database_connections": 0,
            "importer_commands_executed": 0,
            "synthetic_source_files": len(synth["source_hashes"]),
            "synthetic_source_sha256": synth["source_hashes"],
            "manifest_counts": synth_manifest["counts"],
            "source_digest": synth_manifest["source_digest"],
            "strict_ok": synth_manifest["strict_ok"],
            "protected_holds": [h["account_key"] for h in synth_manifest["protected_holds"]],
            "unowned_records": [u["file"] for u in synth_manifest["unowned_records"]],
            "envelope_schema_version": synth_manifest["envelope_schema_version"],
            "transformation_version": synth_manifest["transformation_version"],
            "credentials_created": False,
        }

        # 3. Isolated real-corpus sample (read-only).
        isolated = load_isolated_corpus(Path(args.isolated_manifest))
        isolated_manifest = isolated["manifest"]
        # Validate all selected envelopes semantically and via canonical hash.
        real_entries: list[dict[str, Any]] = []
        for idx, entry in enumerate(isolated["selected"], start=1):
            env_path = isolated["manifest_dir"].joinpath(*entry["envelope_file"].split("/"))
            raw = env_path.read_bytes()
            env = g3.decode_envelope_bytes(raw)
            env_sha = g3.envelope_sha256(env)
            if env_sha != entry["envelope_sha256"]:
                raise RehearsalError(f"isolated envelope canonical hash mismatch: {entry['envelope_file']}")
            source_digest_rows = sorted(
                [f.get("path", ""), f.get("sha256", "")] for f in entry.get("source_files", [])
            )
            source_files_digest = hashlib.sha256(
                json.dumps(source_digest_rows, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
            ).hexdigest()
            real_entries.append({
                "label": f"real-{idx:02d}",
                "account_key": entry["account_key"],
                "account_key_sha256": hashlib.sha256(entry["account_key"].encode("utf-8")).hexdigest(),
                "account_uuid": deterministic_account_id(f"real-{idx:02d}"),
                "username": f"g4real{idx:02d}",
                "role_id": entry["role_id"],
                "envelope_path": env_path,
                "envelope_file": entry["envelope_file"],
                "envelope": env,
                "envelope_sha256": env_sha,
                "envelope_file_sha256": entry["envelope_file_sha256"],
                "source_files_count": len(entry.get("source_files", [])),
                "source_files_digest_sha256": source_files_digest,
                "families": sorted({f["family_key"] for f in entry.get("source_files", [])}),
                "tags": list(entry.get("tags", [])),
                "import_run": g3._deterministic_run_id(entry["account_key"], env_sha),
                "source_format": "isolated_corpus_copy",
            })
        protected_keys = {h["account_key"] for h in isolated["protected_holds"]}
        if any(e["account_key"] in protected_keys for e in real_entries):
            raise RehearsalError("protected account selected for real-corpus import")
        evidence.report["isolated_source_copy"] = {
            "manifest_sha256": isolated["manifest_sha256"],
            "read_only": True,
            "manifest_counts": isolated_manifest["counts"],
            "protected_hold_accounts": len(isolated["protected_holds"]),
            "unowned_records": len(isolated["unowned_records"]),
            "protected_holds_excluded_from_selection": True,
            "unowned_records_excluded_from_selection": True,
            "selected": [
                {
                    "label": e["label"],
                    "account_key_sha256": e["account_key_sha256"],
                    "envelope_file": e["envelope_file"],
                    "envelope_sha256": e["envelope_sha256"],
                    "envelope_file_sha256": e["envelope_file_sha256"],
                    "source_files_count": e["source_files_count"],
                    "source_files_digest_sha256": e["source_files_digest_sha256"],
                    "families": e["families"],
                    "tags": e["tags"],
                }
                for e in real_entries
            ],
        }

        # Build synthetic account descriptors from the synthetic manifest.
        synth_entries: list[dict[str, Any]] = []
        for acc in synth_manifest["accounts"]:
            if not acc.get("eligible_for_import"):
                continue
            key = acc["account_key"]
            env_path = synth["build_dir"].joinpath(*acc["envelope_file"].split("/"))
            env = g3.decode_envelope_bytes(env_path.read_bytes())
            env_sha = g3.envelope_sha256(env)
            synth_entries.append({
                "label": key,
                "account_key": key,
                "account_key_sha256": hashlib.sha256(key.encode("utf-8")).hexdigest(),
                "account_uuid": deterministic_account_id(key),
                "username": key,
                "role_id": lm.role_id_for(key),
                "envelope_path": env_path,
                "envelope_file": acc["envelope_file"],
                "envelope": env,
                "envelope_sha256": env_sha,
                "envelope_file_sha256": acc["envelope_file_sha256"],
                "source_files": acc.get("source_files", []),
                "tags": acc.get("tags", []),
                "import_run": g3._deterministic_run_id(key, env_sha),
                "source_format": "synthetic_fixture",
            })
        all_entries = synth_entries + real_entries

        # 4. Dry-run import plans (never executed by g3_envelope).
        plan_out = evidence_dir / "synthetic" / "plan"
        if plan_out.exists():
            shutil.rmtree(plan_out)
        synth_acct_map = {e["account_key"]: e["account_uuid"] for e in synth_entries}
        synth_plan = g3.build_import_plan(
            synth["manifest_path"], plan_out, account_map=synth_acct_map
        )
        plan_cmds = {c["account_key"]: c for c in synth_plan["commands"]}
        for e in synth_entries:
            cmd = plan_cmds.get(e["account_key"])
            if not cmd or cmd["run_id"] != e["import_run"] or cmd["source_sha256"] != e["envelope_sha256"]:
                raise RehearsalError(f"synthetic plan mismatch for {e['account_key']}")
        # Real manifest dry-run plan into a temporary directory (not copied to
        # evidence; only the aggregate safe summary is recorded).
        real_map = {e["account_key"]: e["account_uuid"] for e in real_entries}
        with tempfile.TemporaryDirectory(prefix="g4-real-plan-") as tmp:
            real_plan = g3.build_import_plan(
                isolated["manifest_path"], Path(tmp), account_map=real_map
            )
            real_cmds = {c["account_key"]: c for c in real_plan["commands"]}
            for e in real_entries:
                cmd = real_cmds.get(e["account_key"])
                if not cmd or cmd["run_id"] != e["import_run"] or cmd["source_sha256"] != e["envelope_sha256"]:
                    raise RehearsalError("real manifest plan mismatch for selected account")
            if real_plan["counts"]["protected_included"] != 0:
                raise RehearsalError("protected account appeared in isolated real plan")
            real_plan_summary = {
                "counts": real_plan["counts"],
                "dry_run_only": real_plan["dry_run_only"],
                "executed": real_plan["executed"],
                "database_connections": real_plan["database_connections"],
                "database_commands_executed": real_plan["database_commands_executed"],
                "protected_included": real_plan["counts"]["protected_included"],
                "selected_commands_match": True,
                "selected_labels": [e["label"] for e in real_entries],
            }
        evidence.report["import_plan_dry_run"] = {
            "stage": "dry_run_plan_only_no_import",
            "synthetic_plan": {
                "counts": synth_plan["counts"],
                "dry_run_only": synth_plan["dry_run_only"],
                "executed": synth_plan["executed"],
                "database_connections": synth_plan["database_connections"],
                "protected_included": synth_plan["counts"]["protected_included"],
                "plan_files": [
                    "synthetic/plan/g3-import-plan.json",
                    "synthetic/plan/g3-import-plan-summary.txt",
                ],
                "commands": [
                    {
                        "account_key": c["account_key"],
                        "account_uuid": c["account_uuid"],
                        "run_id": c["run_id"],
                        "source_sha256": c["source_sha256"],
                        "executed": c["executed"],
                    }
                    for c in synth_plan["commands"]
                ],
            },
            "isolated_real_plan": real_plan_summary,
            "note": "Plan outputs are dry-run metadata only; actual committed import is recorded separately under database_import.",
        }

        # 5. Operator-provision invited accounts (no credentials, no default password).
        all_account_ids = [e["account_uuid"] for e in all_entries]
        if len(set(all_account_ids)) != len(all_account_ids):
            raise RehearsalError("duplicate deterministic account uuid")
        role_ids = [e["role_id"] for e in all_entries]
        if len(set(role_ids)) != len(role_ids):
            raise RehearsalError(f"duplicate role_id in rehearsal selection: {role_ids}")
        usernames = [e["username"] for e in all_entries]
        if len(set(usernames)) != len(usernames):
            raise RehearsalError("duplicate rehearsal username")
        create_sql = []
        for e in all_entries:
            uid = _validate_uuid(e["account_uuid"])
            if not re.fullmatch(r"[a-z0-9][a-z0-9._-]{2,31}", e["username"]):
                raise RehearsalError(f"unsafe rehearsal username: {e['username']!r}")
            create_sql.append(
                "INSERT INTO game.accounts "
                "(account_id, username_norm, username_display, role_id, status, existing_account) VALUES "
                f"({_sql_lit(uid)}, {_sql_lit(e['username'])}, {_sql_lit(e['username'])}, "
                f"{int(e['role_id'])}, 'invited', true);"
            )
            create_sql.append(
                f"INSERT INTO game.account_progress (account_id) VALUES ({_sql_lit(uid)});"
            )
            create_sql.append(
                "SELECT admin.audit_append('g4-rehearsal','operator','account_api',"
                f"'account.create_invited', {_sql_lit(uid)}, 'ok', "
                + _sql_lit(json.dumps({"username_norm": e["username"], "existing_account": True}, sort_keys=True))
                + "::jsonb, NULL);"
            )
        runner.psql(database, "\n".join(create_sql), role_key="server")
        cred_count = runner.psql(
            database,
            "SELECT count(*) FROM game.account_credentials WHERE account_id IN ("
            + ",".join(_sql_lit(_validate_uuid(x)) for x in all_account_ids) + ");",
            role_key="server",
        ).strip()
        invited_check = runner.psql(
            database,
            "SELECT string_agg(status || ':' || existing_account::text, ',' ORDER BY username_norm) "
            "FROM game.accounts;",
            role_key="server",
        ).strip()
        if cred_count != "0":
            raise RehearsalError("operator-provisioned accounts unexpectedly have credentials")
        evidence.report["account_provisioning"] = {
            "accounts_created": len(all_entries),
            "synthetic_accounts": len(synth_entries),
            "isolated_real_accounts": len(real_entries),
            "status": "invited",
            "existing_account": True,
            "credentials_created": 0,
            "default_passwords_generated": False,
            "credential_rows_at_creation": 0,
            "status_summary": invited_check,
            "accounts": [
                {
                    "label": e["label"],
                    "account_id": e["account_uuid"],
                    "username": e["username"] if e["source_format"] == "synthetic_fixture" else e["username"],
                    "role_id": e["role_id"],
                    "source_format": e["source_format"],
                    "existing_account": True,
                    "status": "invited",
                    "credentials_created": False,
                }
                for e in all_entries
            ],
        }

        # 6. Actual committed DB import (tinsley-db g3-import-state) for each account.
        import_env = {
            "TINSLEY_MIGRATOR_DATABASE_URL": secrets.url("migrator", database),
            "TINSLEY_DATABASE_URL": secrets.url("server", database),
        }
        import_results: list[dict[str, Any]] = []
        for e in all_entries:
            rc, out, err = runner.run(
                [
                    str(db_exe), "g3-import-state",
                    "--account-id", e["account_uuid"],
                    "--file", str(e["envelope_path"]),
                    "--import-run", e["import_run"],
                    "--source-sha256", e["envelope_sha256"],
                    "--source-file", e["envelope_file"],
                ],
                env_extra=import_env,
                record_label="g3-import-state",
            )
            rep = parse_json_output(out, "g3-import-state")
            if not rep.get("ok") or rep.get("revision") != 1:
                raise RehearsalError(f"unexpected import result for {e['label']}: {rep}")
            actual = fetch_account_state(runner, database, e["account_uuid"])
            recon = reconcile_account(
                e["envelope"], actual,
                import_run=e["import_run"], envelope_sha256=e["envelope_sha256"],
            )
            if not recon["ok"]:
                # include compact mismatch detail for diagnosis
                bad = {t: v["diffs"][:3] for t, v in recon["tables"].items() if not v["match"]}
                raise RehearsalError(f"post-import reconciliation failed for {e['label']}: {bad}")
            import_results.append({
                "entry": e,
                "revision": rep["revision"],
                "adapter": "tinsley-db g3-import-state",
                "reconciliation": recon,
                "state_after_import": actual,
            })
        evidence.report["database_import"] = {
            "stage": "actual_committed_database_import",
            "executed": True,
            "importer": "tinsley-db g3-import-state",
            "accounts_imported": len(import_results),
            "synthetic_accounts_imported": len(synth_entries),
            "isolated_real_accounts_imported": len(real_entries),
            "imported": [
                {
                    "label": r["entry"]["label"],
                    "account_id": r["entry"]["account_uuid"],
                    "source_format": r["entry"]["source_format"],
                    "account_key_sha256": r["entry"]["account_key_sha256"],
                    "envelope_file": r["entry"]["envelope_file"],
                    "envelope_sha256": r["entry"]["envelope_sha256"],
                    "envelope_file_sha256": r["entry"]["envelope_file_sha256"],
                    "import_run": r["entry"]["import_run"],
                    "source_file": r["entry"]["envelope_file"],
                    "revision": r["revision"],
                    "state_rev_after_import": r["state_after_import"]["accounts"]["state_rev"],
                    "reconciliation_ok": r["reconciliation"]["ok"],
                    "domains": r["reconciliation"]["domains"],
                    "tables": r["reconciliation"]["tables"],
                    "provenance": r["reconciliation"]["provenance"],
                    "source_files": (
                        [
                            {"path": f.get("path"), "sha256": f.get("sha256"), "family_key": f.get("family_key"),
                             "transformation": f.get("transformation")}
                            for f in r["entry"].get("source_files", [])
                        ]
                        if r["entry"]["source_format"] == "synthetic_fixture"
                        else None
                    ),
                    "source_files_count": (
                        len(r["entry"].get("source_files", []))
                        if r["entry"]["source_format"] == "synthetic_fixture"
                        else r["entry"].get("source_files_count")
                    ),
                    "source_files_digest_sha256": r["entry"].get("source_files_digest_sha256"),
                }
                for r in import_results
            ],
        }

        # 7. Idempotency: repeat exact import -> same revision, no writes.
        idem_results: list[dict[str, Any]] = []
        for r in import_results:
            e = r["entry"]
            before = fetch_account_state(runner, database, e["account_uuid"])
            rc, out, err = runner.run(
                [
                    str(db_exe), "g3-import-state",
                    "--account-id", e["account_uuid"],
                    "--file", str(e["envelope_path"]),
                    "--import-run", e["import_run"],
                    "--source-sha256", e["envelope_sha256"],
                    "--source-file", e["envelope_file"],
                ],
                env_extra=import_env,
                record_label="g3-import-state-repeat",
            )
            rep_same = parse_json_output(out, "g3-import-state-repeat")
            after_same = fetch_account_state(runner, database, e["account_uuid"])
            # Also repeat with same source hash and a distinct run id (must still
            # return the prior revision and write nothing).
            alt_run = deterministic_injected_run_id("idem-alt", e["envelope_sha256"])
            rc2, out2, err2 = runner.run(
                [
                    str(db_exe), "g3-import-state",
                    "--account-id", e["account_uuid"],
                    "--file", str(e["envelope_path"]),
                    "--import-run", alt_run,
                    "--source-sha256", e["envelope_sha256"],
                    "--source-file", e["envelope_file"],
                ],
                env_extra=import_env,
                record_label="g3-import-state-repeat-alt-run",
            )
            rep_alt = parse_json_output(out2, "g3-import-state-repeat-alt-run")
            after_alt = fetch_account_state(runner, database, e["account_uuid"])
            idem_ok = (
                rep_same.get("revision") == r["revision"]
                and rep_alt.get("revision") == r["revision"]
                and after_same == before
                and after_alt == before
                and len(before["legacy_import_log"]) == 1
            )
            idem_results.append({
                "label": e["label"],
                "account_id": e["account_uuid"],
                "source_sha256": e["envelope_sha256"],
                "first_revision": r["revision"],
                "repeat_same_run_revision": rep_same.get("revision"),
                "repeat_different_run_same_hash_revision": rep_alt.get("revision"),
                "legacy_import_log_rows_before": len(before["legacy_import_log"]),
                "legacy_import_log_rows_after": len(after_same["legacy_import_log"]),
                "state_rev_before": before["accounts"]["state_rev"],
                "state_rev_after": after_same["accounts"]["state_rev"],
                "no_duplicate_writes": before == after_same == after_alt,
                "same_revision_returned": rep_same.get("revision") == r["revision"] == rep_alt.get("revision"),
                "ok": idem_ok,
            })
            if not idem_ok:
                raise RehearsalError(f"idempotency check failed for {e['label']}")
        evidence.report["idempotency"] = {
            "same_source_hash_returns_same_revision": all(x["same_revision_returned"] for x in idem_results),
            "no_duplicate_writes": all(x["no_duplicate_writes"] for x in idem_results),
            "checks": idem_results,
        }

        # 8. Injected failure inside the disposable DB -> transaction rollback.
        # Use synthetic beta: mutated envelope has a different source hash so
        # the importer runs apply_state instead of returning the prior revision.
        beta = next(e for e in synth_entries if e["account_key"] == "synth_beta")
        rollback_env_path, rollback_sha = write_rollback_envelope(evidence_dir, beta["envelope"])
        rollback_run = deterministic_injected_run_id(beta["account_key"], rollback_sha)
        before_rb = fetch_account_state(runner, database, beta["account_uuid"])
        trigger_sql = (
            "CREATE OR REPLACE FUNCTION game.g4_rehearsal_injected_fail() RETURNS trigger "
            "LANGUAGE plpgsql AS $$ BEGIN IF NEW.account_id = "
            f"{_sql_lit(beta['account_uuid'])}::uuid THEN "
            "RAISE EXCEPTION 'g4_rehearsal_injected_failure'; END IF; RETURN NEW; END $$;\n"
            "DROP TRIGGER IF EXISTS g4_rehearsal_injected_fail ON game.account_documents;\n"
            "CREATE TRIGGER g4_rehearsal_injected_fail BEFORE INSERT ON game.account_documents "
            "FOR EACH ROW EXECUTE FUNCTION game.g4_rehearsal_injected_fail();"
        )
        runner.psql(database, trigger_sql)
        rb_error = ""
        rb_rc = 0
        try:
            rb_rc, rb_out, rb_err = runner.run(
                [
                    str(db_exe), "g3-import-state",
                    "--account-id", beta["account_uuid"],
                    "--file", str(rollback_env_path),
                    "--import-run", rollback_run,
                    "--source-sha256", rollback_sha,
                    "--source-file", "injected-failure-envelope.json",
                ],
                env_extra=import_env,
                allow_failure=True,
                record_label="g3-import-state-injected-failure",
            )
            rb_error = secrets.redact((rb_err or rb_out).strip())[:500]
        finally:
            cleanup_sql = (
                "DROP TRIGGER IF EXISTS g4_rehearsal_injected_fail ON game.account_documents;\n"
                "DROP FUNCTION IF EXISTS game.g4_rehearsal_injected_fail();"
            )
            try:
                runner.psql(database, cleanup_sql)
            except RehearsalError:
                pass
        after_rb = fetch_account_state(runner, database, beta["account_uuid"])
        rollback_ok = (
            rb_rc != 0
            and "g4_rehearsal_injected_failure" in rb_error
            and before_rb == after_rb
            and len(after_rb["legacy_import_log"]) == len(before_rb["legacy_import_log"]) == 1
            and after_rb["accounts"]["state_rev"] == before_rb["accounts"]["state_rev"]
        )
        # Explicitly confirm the attempted mutation values never persisted.
        attempted_values_absent = (
            (after_rb.get("wallet_legacy") or {}).get("amount") != 9999
            and (after_rb.get("account_progress") or {}).get("role_name") != "RollbackMustNotPersist"
            and not any(row.get("item_id") == 9001 for row in after_rb.get("bag_items") or [])
            and (after_rb.get("team_state") or {}).get("slot") != 7
        )
        if not (rollback_ok and attempted_values_absent):
            raise RehearsalError(
                f"rollback injection check failed: rc={rb_rc} error={rb_error!r} "
                f"state_equal={before_rb == after_rb} attempted_absent={attempted_values_absent}"
            )
        evidence.report["transaction_rollback"] = {
            "injection": "temporary BEFORE INSERT trigger on game.account_documents raising exception",
            "trigger_installed_and_removed_in_disposable_database": True,
            "target_label": beta["label"],
            "target_account_id": beta["account_uuid"],
            "attempted_envelope_sha256": rollback_sha,
            "attempted_import_run": rollback_run,
            "attempted_values": {
                "wallet": 9999,
                "progress_role_name": "RollbackMustNotPersist",
                "bag_items": [[9001, 1]],
                "team_slot": 7,
            },
            "import_exit_code": rb_rc,
            "error_message": rb_error,
            "injected_failure_observed": "g4_rehearsal_injected_failure" in rb_error,
            "zero_partial_changes": before_rb == after_rb,
            "state_rev_unchanged": after_rb["accounts"]["state_rev"] == before_rb["accounts"]["state_rev"],
            "legacy_import_log_unchanged": len(after_rb["legacy_import_log"]) == len(before_rb["legacy_import_log"]),
            "attempted_values_absent": attempted_values_absent,
            "ok": rollback_ok and attempted_values_absent,
        }

        # 9. Enrollment boundary: no credentials / no default passwords, then
        # operator-issued single-use ticket + redemption through real CLI path.
        tools_exe = Path(args.tinsley_tools)
        if not tools_exe.is_file():
            raise RehearsalError(f"tinsley-tools binary not found: {tools_exe}")
        server_exe = Path(args.tinsley_server)
        if not server_exe.is_file():
            raise RehearsalError(f"tinsley-server binary not found: {server_exe}")
        tool_env = {"TINSLEY_DATABASE_URL": secrets.url("server", database)}
        alpha = next(e for e in synth_entries if e["account_key"] == "synth_alpha")

        # 9a. Server starts before enrollment and refuses login (no credential).
        stage_root = Path(tempfile.mkdtemp(prefix="g4-stage-"))
        stage_data = stage_root / "data"
        stage_info = stage_server_data(Path(args.repo_data), stage_data)
        log_pre = evidence_dir / "logs" / "server-pre-enrollment.log"
        log_a = evidence_dir / "logs" / "server-login-a.log"
        log_b = evidence_dir / "logs" / "server-login-b.log"
        pre_port = free_port()
        pre_http = free_port()
        server_proc = ServerProcess(runner, secrets, server_exe, stage_data, database,
                                    stage_root / "server-pre.log", pre_port, pre_http)
        server_proc.start()
        dummy_password = "Not-A-Credential-" + pysecrets.token_urlsafe(12)
        secrets.add_secret(dummy_password)
        pre_smoke = run_auth_smoke(runner, tools_exe, pre_port, alpha["username"], dummy_password)
        pre_log = server_proc.log_text()
        server_proc.stop()
        server_proc = None
        evidence.write_text(log_pre, pre_log)
        if pre_smoke["accepted"]:
            raise RehearsalError("pre-enrollment login unexpectedly accepted")
        if "login refused" not in pre_log and "refused" not in pre_log:
            # refusal is also visible in auth-smoke result; keep log check soft
            pass

        # 9b. Issue enrollment ticket + redeem using a caller-chosen ephemeral
        # passphrase held only in memory (never recorded/stored).
        rc, out, err = runner.run(
            [
                str(tools_exe), "account", "credential-reset",
                "--account-id", alpha["account_uuid"],
                "--expires-in-seconds", "600",
                "--actor", "g4-rehearsal",
            ],
            env_extra=tool_env,
            record_label="credential-reset",
            redact_output=False,
        )
        ticket_resp = parse_json_output(out, "credential-reset")
        ticket = ticket_resp.get("ticket")
        if not isinstance(ticket, str) or not ticket:
            raise RehearsalError("credential-reset did not return a ticket")
        secrets.add_secret(ticket)
        ticket_id = ticket_resp.get("ticket_id")
        # Verify before redemption: ticket stored as keyed hash only, no credential row yet.
        ticket_rows_before = runner.psql(
            database,
            "SELECT json_agg(json_build_object('ticket_id', ticket_id::text, 'account_id', account_id::text, "
            "'ticket_hash_is_sha256_hex', ticket_hash ~ '^[0-9a-f]{64}$', 'used_at_null', used_at IS NULL, "
            "'must_change', must_change)) FROM access.enrollment_tickets WHERE account_id = "
            f"{_sql_lit(alpha['account_uuid'])};",
            role_key="server",
        ).strip()
        ticket_info_before = json.loads(ticket_rows_before) if ticket_rows_before else []
        cred_before_redeem = runner.psql(
            database,
            f"SELECT count(*) FROM game.account_credentials WHERE account_id = {_sql_lit(alpha['account_uuid'])};",
            role_key="server",
        ).strip()
        if cred_before_redeem != "0":
            raise RehearsalError("credential existed before enrollment ticket redemption")
        # Verify raw ticket string is not stored in DB columns (hash only).
        raw_ticket_leaked = runner.psql(
            database,
            "SELECT count(*) FROM access.enrollment_tickets WHERE ticket_hash = "
            f"{_sql_lit(ticket)};",
            role_key="server",
        ).strip()
        if raw_ticket_leaked != "0":
            raise RehearsalError("raw ticket stored instead of hash")

        ephemeral_password = "G4-" + pysecrets.token_urlsafe(18) + "-9aZ"
        secrets.add_secret(ephemeral_password)
        rc, out, err = runner.run(
            [str(tools_exe), "account", "redeem-ticket", "--ticket", ticket],
            env_extra={
                "TINSLEY_DATABASE_URL": secrets.url("server", database),
                "TINSLEY_ACCOUNT_PASSWORD": ephemeral_password,
            },
            record_label="redeem-ticket",
            redact_argv_tokens=("--ticket",),
        )
        redeem_resp = parse_json_output(out, "redeem-ticket")
        ticket = None  # drop raw value as soon as practical
        post_enroll = runner.psql(
            database,
            "SELECT json_build_object("
            "'status', (SELECT status FROM game.accounts WHERE account_id = " + _sql_lit(alpha["account_uuid"]) + "), "
            "'state_rev', (SELECT state_rev FROM game.accounts WHERE account_id = " + _sql_lit(alpha["account_uuid"]) + "), "
            "'algorithm', (SELECT algorithm FROM game.account_credentials WHERE account_id = " + _sql_lit(alpha["account_uuid"]) + "), "
            "'phc_argon2id_prefix', (SELECT phc LIKE '$argon2id$%' FROM game.account_credentials WHERE account_id = " + _sql_lit(alpha["account_uuid"]) + "), "
            "'must_change', (SELECT must_change FROM game.account_credentials WHERE account_id = " + _sql_lit(alpha["account_uuid"]) + "), "
            "'tickets_used', (SELECT count(*) FROM access.enrollment_tickets WHERE account_id = " + _sql_lit(alpha["account_uuid"]) + " AND used_at IS NOT NULL)"
            ")::text;",
            role_key="server",
        ).strip()
        post_enroll_info = json.loads(post_enroll)
        if not (
            post_enroll_info.get("status") == "active"
            and post_enroll_info.get("algorithm") == "argon2id"
            and post_enroll_info.get("phc_argon2id_prefix") is True
            and post_enroll_info.get("tickets_used") == 1
        ):
            raise RehearsalError(f"enrollment did not activate account correctly: {post_enroll_info}")
        cred_rows_total = runner.psql(
            database,
            "SELECT json_build_object("
            "'total', (SELECT count(*) FROM game.account_credentials), "
            "'other_accounts', (SELECT count(*) FROM game.account_credentials WHERE account_id <> "
            + _sql_lit(alpha["account_uuid"]) + "))::text;",
            role_key="server",
        ).strip()
        cred_totals = json.loads(cred_rows_total)
        if cred_totals.get("other_accounts") != 0:
            raise RehearsalError("other rehearsal accounts unexpectedly have credentials")
        evidence.report["legacy_account_enrollment"] = {
            "account_label": alpha["label"],
            "account_id": alpha["account_uuid"],
            "pre_enrollment_login_refused": not pre_smoke["accepted"],
            "pre_enrollment_login_result": pre_smoke["result"],
            "credentials_before_enrollment": 0,
            "default_passwords_generated": False,
            "ticket_issued_via_store_cli": True,
            "ticket_id": ticket_id,
            "ticket_stored_as_sha256_hash_only": all(
                r["ticket_hash_is_sha256_hex"] and r["used_at_null"] for r in ticket_info_before
            ),
            "ticket_raw_token_not_stored_in_db": raw_ticket_leaked == "0",
            "ticket_redeemed_via_store_cli": True,
            "redemption_must_change": redeem_resp.get("must_change"),
            "status_after_redemption": post_enroll_info.get("status"),
            "credential_algorithm": post_enroll_info.get("algorithm"),
            "credential_argon2id_phc": post_enroll_info.get("phc_argon2id_prefix"),
            "credential_rows_total": cred_totals.get("total"),
            "credential_rows_other_accounts": cred_totals.get("other_accounts"),
            "other_accounts_remain_invited_without_credentials": cred_totals.get("other_accounts") == 0,
            "ephemeral_passphrase_recorded": False,
            "no_default_password": True,
        }

        # 10. Backup + restore of the exact imported state BEFORE any accepted
        # server login. The post-login boundary commit rewrites documents and
        # bumps state_rev, so ordering the backup/restore first is required for
        # the restored database to equal the exact imported state (rev 1 and
        # the original imported document set, including progression.overflow).
        backup_restore_py = REPO_ROOT / "tools" / "db" / "backup_restore.py"
        backup_dir = Path(args.backup_dir)
        backup_dir.mkdir(parents=True, exist_ok=True)
        source_snapshot = {
            e["account_uuid"]: fetch_account_state(runner, database, e["account_uuid"])
            for e in all_entries
        }
        source_state_revs = {
            e["label"]: source_snapshot[e["account_uuid"]]["accounts"]["state_rev"]
            for e in all_entries
        }
        # Enrollment ticket issue/redemption updates the account row status and
        # bumps state_rev, but must not alter imported gameplay state/documents.
        alpha_import = next(
            r for r in import_results
            if r["entry"]["account_uuid"] == alpha["account_uuid"]
        )
        pre_login_vs_imported_diffs = deep_diff(
            state_content_snapshot(alpha_import["state_after_import"], ignore_doc_rev=True),
            state_content_snapshot(source_snapshot[alpha["account_uuid"]], ignore_doc_rev=True),
            path="pre_login_vs_imported",
        )
        if pre_login_vs_imported_diffs:
            raise RehearsalError(
                "enrollment changed imported gameplay content before server login: "
                f"{pre_login_vs_imported_diffs[:5]}"
            )
        py_exe = sys.executable
        rc, out, err = runner.run(
            [
                py_exe, str(backup_restore_py), "backup",
                "--secrets-file", str(Path(args.secrets_file).resolve()),
                "--backup-dir", str(backup_dir),
                "--source-db", database,
                "--pg-bin", str(Path(args.pg_bin)),
                "--label", "g4-rehearsal",
                "--json",
            ],
            env_extra={},
            record_label="backup",
        )
        backup_meta = parse_json_output(out, "backup")
        dump_path = backup_dir / backup_meta["dump"]["file"]
        meta_path = backup_dir / f"{dump_path.stem}.meta.json"
        if not meta_path.is_file():
            meta_candidates = sorted(backup_dir.glob("*.meta.json"), key=lambda p: p.stat().st_mtime_ns)
            if not meta_candidates:
                raise RehearsalError("backup meta file not found")
            meta_path = meta_candidates[-1]
        rc, out, err = runner.run(
            [
                py_exe, str(backup_restore_py), "verify",
                "--backup-file", str(dump_path),
                "--meta", str(meta_path),
                "--pg-bin", str(Path(args.pg_bin)),
                "--json",
            ],
            env_extra={},
            record_label="backup-verify",
        )
        backup_verify = parse_json_output(out, "backup-verify")
        if not backup_verify.get("verified"):
            raise RehearsalError("backup verification failed")

        scratch_drill, scratch_restore_candidate = scratch_names(run_token)
        # Refuse to collide with a pre-existing scratch database.
        existing_scratch = runner.psql(
            "postgres",
            f"SELECT 1 FROM pg_database WHERE datname = {_sql_lit(scratch_drill)};",
        ).strip()
        if existing_scratch:
            raise Refusal(f"scratch database {scratch_drill!r} already exists")
        report_dir = evidence_dir / "restore"
        rc, out, err = runner.run(
            [
                py_exe, str(backup_restore_py), "restore-drill",
                "--secrets-file", str(Path(args.secrets_file).resolve()),
                "--backup-file", str(dump_path),
                "--meta", str(meta_path),
                "--scratch-db", scratch_drill,
                "--pg-bin", str(Path(args.pg_bin)),
                "--report-dir", str(report_dir),
                "--json",
            ],
            env_extra={},
            record_label="restore-drill",
        )
        drill_report = parse_json_output(out, "restore-drill")
        if drill_report.get("status") != "PASS" or drill_report.get("verification_diffs"):
            raise RehearsalError(f"restore drill failed: {drill_report}")

        # Custom restore into another unique scratch database and exact
        # imported-state comparison (then drop and verify absent).
        if runner.psql(
            "postgres",
            f"SELECT 1 FROM pg_database WHERE datname = {_sql_lit(scratch_restore_candidate)};",
        ).strip():
            raise Refusal(f"restore scratch database {scratch_restore_candidate!r} already exists")
        scratch_restore_db = scratch_restore_candidate
        runner.psql(
            "postgres",
            f'CREATE DATABASE "{scratch_restore_db}" OWNER "{secrets.role_name("migrator")}" '
            "ENCODING 'UTF8' TEMPLATE template0;",
        )
        pg_restore = runner.tool("pg_restore")
        su = secrets.role("superuser")
        rc, out, err = runner.run(
            [
                pg_restore, "--no-password", "--exit-on-error", "--single-transaction",
                "-h", secrets.host, "-p", str(secrets.port),
                "-U", su["name"], "-d", scratch_restore_db, str(dump_path),
            ],
            env_extra={"PGPASSWORD": su["password"]},
            record_label="pg-restore-imported-state",
        )
        restored_diffs: dict[str, list[str]] = {}
        restored_states: dict[str, dict[str, Any]] = {}
        for e in all_entries:
            restored_state = fetch_account_state(runner, scratch_restore_db, e["account_uuid"])
            restored_states[e["account_uuid"]] = restored_state
            diffs = deep_diff(source_snapshot[e["account_uuid"]], restored_state)
            if diffs:
                restored_diffs[e["label"]] = diffs[:10]
        legacy_log_equal = all(
            source_snapshot[e["account_uuid"]].get("legacy_import_log")
            == restored_states[e["account_uuid"]].get("legacy_import_log")
            for e in all_entries
        )
        runner.psql("postgres", f'DROP DATABASE IF EXISTS "{scratch_restore_db}";')
        dropped_exists = runner.psql(
            "postgres",
            f"SELECT 1 FROM pg_database WHERE datname = {_sql_lit(scratch_restore_db)};",
        ).strip()
        if restored_diffs or dropped_exists:
            raise RehearsalError(
                f"custom restore state verification failed: diffs={restored_diffs} dropped_exists={dropped_exists}"
            )
        restored_scratch_name = scratch_restore_db
        scratch_restore_db = None
        evidence.report["backup_restore"] = {
            "backup_tool": "tools/db/backup_restore.py",
            "backup_order": "before_any_accepted_server_login",
            "backup_sha256_before_login": True,
            "source_state_revs_at_backup": source_state_revs,
            "alpha_imported_state_rev_after_import": alpha_import["revision"],
            "alpha_state_rev_before_login": source_state_revs.get(alpha["label"]),
            "pre_login_gameplay_content_equals_imported_state": not pre_login_vs_imported_diffs,
            "pre_login_vs_imported_state_diffs": pre_login_vs_imported_diffs,
            "unique_scratch_run_token": run_token,
            "scratch_names_unique_per_run": True,
            "backup_file": backup_meta["dump"]["file"],
            "backup_path_outside_evidence": str(dump_path),
            "backup_sha256": backup_meta["dump"]["sha256"],
            "backup_size_bytes": backup_meta["dump"]["size_bytes"],
            "backup_toc_object_count": backup_meta["toc"]["object_count"],
            "backup_meta_file": meta_path.name,
            "backup_verified": True,
            "backup_dump_contains_credential_hash_not_copied_into_evidence": True,
            "restore_drill": {
                "source_db": drill_report["source_db"],
                "scratch_db": drill_report["scratch_db"],
                "status": drill_report["status"],
                "verification_diffs": drill_report["verification_diffs"],
                "table_count_source": drill_report["verification"]["table_count_source"],
                "table_count_restored": drill_report["verification"]["table_count_restored"],
                "row_count_total_source": drill_report["verification"]["row_count_total_source"],
                "row_count_total_restored": drill_report["verification"]["row_count_total_restored"],
                "inventory_matches": drill_report["verification"]["inventory_matches"],
                "scratch_dropped": drill_report["scratch_dropped"],
                "scratch_exists_after": drill_report["scratch_exists_after"],
                "report_file": f"restore/{Path(drill_report['report_path']).name}",
            },
            "custom_restore_imported_state_check": {
                "scratch_db": restored_scratch_name,
                "restored_from_same_verified_dump": True,
                "accounts_checked": len(all_entries),
                "imported_state_equal_after_restore": not restored_diffs,
                "legacy_import_log_equal_after_restore": legacy_log_equal,
                "restored_state_revs": {
                    e["label"]: restored_states[e["account_uuid"]]["accounts"]["state_rev"]
                    for e in all_entries
                },
                "scratch_dropped": not dropped_exists,
                "scratch_exists_after": bool(dropped_exists),
            },
        }

        # 11. Server login/restart persistence and post-login boundary commit.
        # The imported state was backed up/restored above, before any accepted
        # login. Logging in now exercises the boundary commit; unknown
        # progression fields stored in progression.overflow must be preserved
        # across the login commit, server restart and relogin.
        state_before_login = fetch_account_state(runner, database, alpha["account_uuid"])
        if state_before_login["accounts"]["state_rev"] != source_state_revs[alpha["label"]]:
            raise RehearsalError(
                "backup/restore changed account state_rev before server login: "
                f"{state_before_login['accounts']['state_rev']} != "
                f"{source_state_revs[alpha['label']]}"
            )
        instances: list[dict[str, Any]] = []
        login_runs: list[tuple[str, dict[str, Any], str]] = []
        phase_states: dict[str, dict[str, Any]] = {}
        for phase, log_path in (("login-a", log_a), ("login-after-restart-b", log_b)):
            gate = free_port()
            http = free_port()
            server_proc = ServerProcess(runner, secrets, server_exe, stage_data, database,
                                        stage_root / f"server-{phase}.log", gate, http)
            server_proc.start()
            try:
                smoke = run_auth_smoke(runner, tools_exe, gate, alpha["username"], ephemeral_password)
                log_text = server_proc.log_text()
            finally:
                server_proc.stop()
                server_proc = None
            evidence.write_text(log_path, log_text)
            markers = login_log_markers(log_text)
            entry = {
                "phase": phase,
                "gate_port": gate,
                "login": smoke,
                "log": f"logs/{log_path.name}",
                **markers,
            }
            if not smoke["accepted"] or not smoke["username_echo_matches"]:
                raise RehearsalError(f"server login failed during {phase}: {smoke}")
            if smoke["role_id"] != alpha["role_id"]:
                raise RehearsalError(f"server role_id mismatch during {phase}: {smoke['role_id']} != {alpha['role_id']}")
            if not all(markers.values()):
                missing = [k for k, v in markers.items() if not v]
                raise RehearsalError(f"server reload log checks failed during {phase}: missing={missing}")
            instances.append(entry)
            login_runs.append((phase, smoke, log_text))
            phase_states[phase] = fetch_account_state(runner, database, alpha["account_uuid"])

        state_after_login_a = phase_states["login-a"]
        state_after_login_b = phase_states["login-after-restart-b"]
        state_after_login = state_after_login_b
        imported_to_login_a = summarize_state_changes(state_before_login, state_after_login_a)
        login_a_to_restart_b = summarize_state_changes(state_after_login_a, state_after_login_b)
        overflow_doc_before = imported_to_login_a["progression_overflow_before"]
        overflow_doc_after_a = imported_to_login_a["progression_overflow_after"]
        overflow_doc_after_b = login_a_to_restart_b["progression_overflow_after"]
        before_fields = (
            overflow_doc_before.get("fields")
            if isinstance(overflow_doc_before, dict)
            else None
        )
        if not isinstance(before_fields, dict) or "side_extension" not in before_fields:
            raise RehearsalError(
                "pre-login progression.overflow fixture is missing side_extension: "
                f"{overflow_doc_before!r}"
            )
        overflow_preserved_after_login_a = bool(
            imported_to_login_a["progression_overflow_retained"]
            and imported_to_login_a["progression_overflow_side_extension_present"]
            and overflow_doc_after_a == overflow_doc_before
        )
        overflow_preserved_after_restart_b = bool(
            login_a_to_restart_b["progression_overflow_retained"]
            and login_a_to_restart_b["progression_overflow_side_extension_present"]
            and overflow_doc_after_b == overflow_doc_before
        )
        meta_keys_before = progression_meta_present_keys(state_before_login)
        meta_keys_after_a = progression_meta_present_keys(state_after_login_a)
        meta_keys_after_b = progression_meta_present_keys(state_after_login_b)
        meta_side_extension_preserved = bool(
            meta_keys_before
            and "side_extension" in meta_keys_before
            and meta_keys_after_a
            and "side_extension" in meta_keys_after_a
            and meta_keys_after_b
            and "side_extension" in meta_keys_after_b
            and set(meta_keys_before) <= set(meta_keys_after_a)
            and set(meta_keys_after_a) <= set(meta_keys_after_b)
        )
        overflow_preserved = bool(
            overflow_preserved_after_login_a
            and overflow_preserved_after_restart_b
            and meta_side_extension_preserved
        )
        if not overflow_preserved:
            raise RehearsalError(
                "expected progression.overflow document and side_extension to be "
                "preserved across login/restart boundary commits "
                f"(after_login_a={overflow_preserved_after_login_a}, "
                f"after_restart_b={overflow_preserved_after_restart_b}, "
                f"meta_present_keys={meta_side_extension_preserved}, "
                f"before={overflow_doc_before!r}, after_login_a={overflow_doc_after_a!r}, "
                f"after_restart_b={overflow_doc_after_b!r})"
            )
        log_before = state_before_login.get("legacy_import_log")
        if (
            state_after_login_a.get("legacy_import_log") != log_before
            or state_after_login_b.get("legacy_import_log") != log_before
        ):
            raise RehearsalError("legacy_import_log changed across server login/restart")

        def _relational_projection(state: dict[str, Any]) -> dict[str, Any]:
            out = {
                t: state.get(t)
                for t in STATE_QUERY_TABLES
                if t not in ("account_documents",)
            }
            acc = state.get("accounts") or {}
            out["accounts_fences"] = {
                k: acc.get(k) for k in ("next_motive_id", "next_equip_id", "role_id")
            }
            return out

        restart_table_diffs = deep_diff(
            _relational_projection(state_after_login_a),
            _relational_projection(state_after_login_b),
            path="tables",
            limit=50,
        )
        restart_removed_docs = login_a_to_restart_b["documents_removed"]
        restart_added_docs = login_a_to_restart_b["documents_added"]
        if restart_table_diffs or restart_removed_docs or restart_added_docs:
            raise RehearsalError(
                "server restart persistence check failed: "
                f"table_diffs={restart_table_diffs[:5]} removed={restart_removed_docs} added={restart_added_docs}"
            )
        evidence.report["restart_persistence"] = {
            "method": "two separate server processes, stop/restart, gate protocol login (auth-smoke); "
                      "backup/restore completed before logins",
            "server_processes": 2,
            "instance_logins": instances,
            "role_id_before_after_match": True,
            "state_reload_from_postgres_verified_by_server_log": True,
            "persisted_domain_content_unchanged_across_restart": not restart_table_diffs,
            "restart_relational_table_diff": restart_table_diffs,
            "restart_document_domains_removed": restart_removed_docs,
            "restart_document_domains_added": restart_added_docs,
            "state_rev_before_logins": state_before_login["accounts"]["state_rev"],
            "state_rev_after_login_a": state_after_login_a["accounts"]["state_rev"],
            "state_rev_after_login_b": state_after_login_b["accounts"]["state_rev"],
            "state_rev_after_logins": state_after_login["accounts"]["state_rev"],
            "doc_revs_before_logins": {
                d["domain"]: d["doc_rev"] for d in state_before_login["account_documents"]
            },
            "doc_revs_after_login_a": {
                d["domain"]: d["doc_rev"] for d in state_after_login_a["account_documents"]
            },
            "doc_revs_after_login_b": {
                d["domain"]: d["doc_rev"] for d in state_after_login_b["account_documents"]
            },
            "doc_revs_after_logins": {
                d["domain"]: d["doc_rev"] for d in state_after_login["account_documents"]
            },
            "post_login_state_diffs": {
                "imported_to_after_login_a": imported_to_login_a,
                "after_login_a_to_after_restart_login_b": login_a_to_restart_b,
            },
            "progression_overflow_preserved": overflow_preserved,
            "progression_overflow_preserved_after_login_a": overflow_preserved_after_login_a,
            "progression_overflow_preserved_after_restart_b": overflow_preserved_after_restart_b,
            "progression_overflow_document_before_login": overflow_doc_before,
            "progression_overflow_document_after_login_a": overflow_doc_after_a,
            "progression_overflow_document_after_restart_b": overflow_doc_after_b,
            "progression_meta_side_extension_preserved": meta_side_extension_preserved,
            "progression_meta_present_keys_before_login": meta_keys_before,
            "progression_meta_present_keys_after_login_a": meta_keys_after_a,
            "progression_meta_present_keys_after_restart_b": meta_keys_after_b,
            "filesystem_account_save_files_before": 0,
            "filesystem_account_save_files_after": 0,
            "account_save_files_written": 0,
            "stage_data_files_copied_from_repo_authored_allowlist": stage_info["copied_files"],
            "stage_pak_keys_copied": False,
        }
        evidence.report["overflow_preservation"] = {
            "verified": overflow_preserved,
            "verified_after_login_a": overflow_preserved_after_login_a,
            "verified_after_restart_b": overflow_preserved_after_restart_b,
            "progression_overflow_document_retained": overflow_doc_after_b == overflow_doc_before,
            "side_extension_present_after_login_a": imported_to_login_a[
                "progression_overflow_side_extension_present"
            ],
            "side_extension_present_after_restart_b": login_a_to_restart_b[
                "progression_overflow_side_extension_present"
            ],
            "overflow_document_before_login": overflow_doc_before,
            "overflow_document_after_login_a": overflow_doc_after_a,
            "overflow_document_after_restart_b": overflow_doc_after_b,
            "progression_meta_present_keys_before_login": meta_keys_before,
            "progression_meta_present_keys_after_login_a": meta_keys_after_a,
            "progression_meta_present_keys_after_restart_b": meta_keys_after_b,
            "progression_meta_side_extension_preserved": meta_side_extension_preserved,
            "documents_removed_by_login_commit": imported_to_login_a["documents_removed"],
            "documents_added_by_login_commit": imported_to_login_a["documents_added"],
            "documents_changed_by_login_commit": imported_to_login_a["documents_changed"],
            "state_rev_before_login": state_before_login["accounts"]["state_rev"],
            "state_rev_after_login_a": state_after_login_a["accounts"]["state_rev"],
            "state_rev_after_restart_b": state_after_login_b["accounts"]["state_rev"],
            "note": "Runtime progression::State captures unknown progression keys via "
                    "#[serde(flatten)] extra; progression.overflow and side_extension survive "
                    "the login boundary commit, server restart and relogin.",
        }

        # Verify no per-account save files were created in the stage data dir.
        save_like = [
            p.name for p in stage_data.glob("*.json")
            if any(p.name.startswith(prefix) for prefix in (
                "prog_", "progress_", "mail_", "ach_", "chars_", "wallet_", "collect_",
                "interact_", "npc_interact_", "guide_", "world_", "events_", "newbie_",
                "acttask_", "unlock_read_", "story_letters_", "affinity_quest_",
            ))
        ]
        if save_like:
            raise RehearsalError(f"DB mode wrote account save files into stage data: {save_like}")

        # 12. Sanitized evidence files.
        server_log_texts = []
        for p in sorted((evidence_dir / "logs").glob("*.log")):
            server_log_texts.append(p.read_text(encoding="utf-8", errors="replace"))
        combined_logs = "\n".join(server_log_texts)
        log_secret_leaks = [s for s in secrets.strings if s in combined_logs]
        if log_secret_leaks:
            # Rewrite sanitized copies (should not happen; server redacts).
            for p in sorted((evidence_dir / "logs").glob("*.log")):
                evidence.write_text(p, p.read_text(encoding="utf-8", errors="replace"))
        # Verify no known secret value appears anywhere in evidence we write.
        unsanitized = []
        for p in sorted(evidence_dir.rglob("*")):
            if p.is_file() and p.suffix in (".json", ".txt", ".log", ".md"):
                txt = p.read_text(encoding="utf-8", errors="replace")
                for s in secrets.strings:
                    if s in txt:
                        unsanitized.append(f"{p.name}: secret-value-present")
                        break
        if unsanitized:
            raise RehearsalError(f"evidence contains secret values: {unsanitized[:5]}")

        evidence.report["limits_and_final_state"] = {
            "database_left_in_place_disposable": database,
            "database_dropped": False,
            "backup_kept_outside_evidence": str(dump_path),
            "no_commit": True,
            "no_push": True,
            "no_deploy": True,
            "no_original_or_protected_save_modified": True,
            "evidence_root": str(evidence_dir),
            "sanitized": True,
            "known_secret_values_in_evidence": 0,
            "secrets_used": "local dev secrets file only; never printed or written",
        }
        evidence.report["commands_executed"] = evidence.commands
        evidence.write_json(evidence_dir / "rehearsal-report.json", evidence.report)
        summary = render_summary(evidence.report)
        evidence.write_text(evidence_dir / "rehearsal-summary.txt", summary)
        print(summary)
        return 0
    finally:
        if server_proc is not None:
            try:
                server_proc.stop()
            except Exception:
                pass
        if stage_root is not None:
            shutil.rmtree(stage_root, ignore_errors=True)
        if scratch_restore_db is not None:
            try:
                runner.psql("postgres", f'DROP DATABASE IF EXISTS "{scratch_restore_db}";')
            except Exception:
                pass
        # Keep the disposable rehearsal database for inspection when created
        # successfully; on refusal before creation nothing was changed.
        _ = (pg_ok, db_created)


def render_summary(report: dict[str, Any]) -> str:
    lines = [
        "G4 legacy migration rehearsal summary (actual committed import into disposable PostgreSQL DB)",
        f"database: {report.get('database_setup', {}).get('database')}",
        f"migrations applied: {report.get('database_setup', {}).get('migrations', {}).get('applied_versions')}",
        f"health ok: {report.get('database_setup', {}).get('health', {}).get('ok')} schema={report.get('database_setup', {}).get('health', {}).get('schema_version')}",
        "",
        "Envelope construction (dry-run, no DB import)",
        f"  synthetic source files: {report.get('envelope_construction', {}).get('synthetic_source_files')}",
        f"  synthetic accounts/envelopes: {report.get('envelope_construction', {}).get('manifest_counts', {}).get('accounts_total')} / {report.get('envelope_construction', {}).get('manifest_counts', {}).get('envelopes_written')}",
        f"  protected holds excluded: {report.get('envelope_construction', {}).get('manifest_counts', {}).get('protected_holds')}",
        f"  unowned records excluded: {report.get('envelope_construction', {}).get('manifest_counts', {}).get('unowned_records')}",
        f"  credentials created: {report.get('envelope_construction', {}).get('credentials_created')}",
        "Import plan (dry-run only)",
        f"  synthetic commands: {report.get('import_plan_dry_run', {}).get('synthetic_plan', {}).get('counts', {}).get('commands')}",
        f"  isolated manifest commands: {report.get('import_plan_dry_run', {}).get('isolated_real_plan', {}).get('counts', {}).get('commands')}",
        f"  protected included: {report.get('import_plan_dry_run', {}).get('isolated_real_plan', {}).get('protected_included')}",
        "Actual committed DB import",
        f"  accounts imported: {report.get('database_import', {}).get('accounts_imported')}",
        f"  synthetic / isolated real: {report.get('database_import', {}).get('synthetic_accounts_imported')} / {report.get('database_import', {}).get('isolated_real_accounts_imported')}",
        f"  all per-domain reconciliations ok: {all(x.get('reconciliation_ok') for x in report.get('database_import', {}).get('imported', []))}",
        "Idempotency",
        f"  same source hash same revision: {report.get('idempotency', {}).get('same_source_hash_returns_same_revision')}",
        f"  no duplicate writes: {report.get('idempotency', {}).get('no_duplicate_writes')}",
        "Injected failure rollback",
        f"  injected failure observed: {report.get('transaction_rollback', {}).get('injected_failure_observed')}",
        f"  zero partial changes: {report.get('transaction_rollback', {}).get('zero_partial_changes')}",
        "Legacy account enrollment",
        f"  pre-enrollment login refused: {report.get('legacy_account_enrollment', {}).get('pre_enrollment_login_refused')}",
        f"  credential rows before enrollment: {report.get('legacy_account_enrollment', {}).get('credentials_before_enrollment')}",
        f"  ticket stored as hash only: {report.get('legacy_account_enrollment', {}).get('ticket_stored_as_sha256_hash_only')}",
        f"  status after redemption: {report.get('legacy_account_enrollment', {}).get('status_after_redemption')}",
        "Restart persistence",
        f"  server processes / logins accepted: {report.get('restart_persistence', {}).get('server_processes')}",
        f"  reload verified from postgres: {report.get('restart_persistence', {}).get('state_reload_from_postgres_verified_by_server_log')}",
        f"  account save files written: {report.get('restart_persistence', {}).get('account_save_files_written')}",
        "Backup and restore (before any accepted server login)",
        f"  backup sha256: {report.get('backup_restore', {}).get('backup_sha256')}",
        f"  backup order: {report.get('backup_restore', {}).get('backup_order')}",
        f"  restore drill status: {report.get('backup_restore', {}).get('restore_drill', {}).get('status')}",
        f"  imported state equal after restore: {report.get('backup_restore', {}).get('custom_restore_imported_state_check', {}).get('imported_state_equal_after_restore')}",
        "Post-login boundary commit (overflow preservation)",
        f"  progression.overflow preserved across login/restart: {report.get('restart_persistence', {}).get('progression_overflow_preserved')}",
        f"  side_extension present after login/restart: {report.get('overflow_preservation', {}).get('side_extension_present_after_login_a')} / {report.get('overflow_preservation', {}).get('side_extension_present_after_restart_b')}",
        f"  progression.overflow document before/after login/restart: {report.get('overflow_preservation', {}).get('overflow_document_before_login')} / {report.get('overflow_preservation', {}).get('overflow_document_after_login_a')} / {report.get('overflow_preservation', {}).get('overflow_document_after_restart_b')}",
        f"  progression.meta side_extension preserved: {report.get('restart_persistence', {}).get('progression_meta_side_extension_preserved')}",
        f"  documents removed/added/changed: {report.get('overflow_preservation', {}).get('documents_removed_by_login_commit')} / {report.get('overflow_preservation', {}).get('documents_added_by_login_commit')} / {report.get('overflow_preservation', {}).get('documents_changed_by_login_commit')}",
        "",
        "Sanitized evidence: no passwords, credentials, account keys or secrets are present;",
        "backup dump kept outside evidence because it necessarily contains the argon2id hash.",
    ]
    return "\n".join(lines) + "\n"


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(
        description="Actual G3/G4 legacy migration rehearsal into a NEW disposable PostgreSQL database."
    )
    ap.add_argument("--secrets-file", default=DEFAULT_SECRETS_FILE)
    ap.add_argument("--database", default=DEFAULT_DATABASE)
    ap.add_argument(
        "--recreate-existing",
        action="store_true",
        help="Drop and recreate an existing disposable database; allowed only for names "
             "starting with tinsley_g4_rehearsal (DROP DATABASE ... WITH (FORCE))",
    )
    ap.add_argument("--evidence-dir", default=DEFAULT_EVIDENCE_DIR)
    ap.add_argument("--backup-dir", default=DEFAULT_BACKUP_DIR)
    ap.add_argument("--pg-bin", default=DEFAULT_PG_BIN)
    ap.add_argument("--tinsley-db", default=str(REPO_ROOT / "target" / "debug" / "tinsley-db.exe"))
    ap.add_argument("--tinsley-tools", default=str(REPO_ROOT / "target" / "debug" / "tinsley-tools.exe"))
    ap.add_argument("--tinsley-server", default=str(REPO_ROOT / "target" / "debug" / "tinsley-server.exe"))
    ap.add_argument("--isolated-manifest", default=DEFAULT_ISOLATED_MANIFEST)
    ap.add_argument("--repo-data", default=str(REPO_ROOT / "data"))
    return ap


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        return perform_rehearsal(args)
    except Refusal as e:
        print(f"refused: {e}", file=sys.stderr)
        return 2
    except RehearsalError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

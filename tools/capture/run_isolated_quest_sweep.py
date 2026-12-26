#!/usr/bin/env python3
"""Isolated, pinned-build staging runner for the quest progression sweep.

Prepares a disposable data directory that contains only the authored gameplay
datasets required by ``tinsley-server`` and ``quest_progression_framework.py``,
starts a private server bound to 127.0.0.1 on dedicated ports, and (for a full
run) executes the framework in deterministic shards, retries failures in fresh
isolated stages, and verifies exact 910-task coverage plus commit/dataset
provenance before writing a merged report.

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
"""
from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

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

def build_server_env(stage_data: Path, gate_port: int, http_port: int) -> dict:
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

    def start(self, server_exe: Path, gate_port: int, http_port: int, timeout: float = 20.0) -> None:
        if self.proc is not None:
            raise SweepError(f"stage {self.name}: server already started")
        env = build_server_env(self.data_dir, gate_port, http_port)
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
    if task is not None:
        cmd += ["--task", str(task)]
    elif shard_count > 1:
        cmd += ["--shard-count", str(shard_count), "--shard-index", str(shard_index)]
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TINSLEY_")}
    started = time.time()
    try:
        proc = subprocess.run(
            cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=timeout, env=env
        )
    except subprocess.TimeoutExpired as e:
        return {
            "ok": False,
            "error": f"framework timed out after {timeout}s",
            "duration_seconds": round(time.time() - started, 3),
            "returncode": None,
            "stdout_tail": _tail(e.stdout.decode(errors="replace") if isinstance(e.stdout, bytes) else (e.stdout or "")),
            "stderr_tail": _tail(e.stderr.decode(errors="replace") if isinstance(e.stderr, bytes) else (e.stderr or "")),
        }
    duration = round(time.time() - started, 3)
    result = {
        "ok": proc.returncode == 0,
        "returncode": proc.returncode,
        "duration_seconds": duration,
        "stdout_tail": _tail(proc.stdout),
        "stderr_tail": _tail(proc.stderr),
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


def validate_result_rows(doc, label: str):
    """Validate a framework document's row uniqueness and declared counts."""
    if not isinstance(doc, dict):
        raise SweepError(f"{label}: result document is not an object")
    if doc.get("partial"):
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
                         pin: dict, expected_task_count: int, catalog_doc=None, npcs_doc=None) -> dict:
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


def load_side_docs(source_data: Path, args):
    catalog = None
    npcs = None
    cp = source_data / "case_catalog.json"
    np = source_data / "npcs.json"
    if cp.is_file():
        try:
            catalog = json.loads(cp.read_text(encoding="utf-8"))
        except Exception:
            catalog = None
    if np.is_file():
        try:
            npcs = json.loads(np.read_text(encoding="utf-8"))
        except Exception:
            npcs = None
    return catalog, npcs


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
    verify_context_end(ctx, prov)

    lock = build_dataset_lock(prov, ctx["pin"], ctx["task_ids"], args.expected_task_count)
    lock_path = work_dir / "dataset-lock.json"
    lock_path.write_text(json.dumps(lock, indent=1), encoding="utf-8")
    summary_path = write_provenance_summary(work_dir, ctx, prov, {
        "mode": "dry-run",
        "validator": validator,
        "dataset_lock": str(lock_path.resolve()),
        "work_dir": str(work_dir.resolve()),
        "stage_started": False,
    })
    print(f"DRY-RUN PASS work_dir={work_dir.resolve()}")
    print(f"  commit={ctx['pin']['commit_short']} head={ctx['pin']['commit']} source_clean={ctx['pin']['source_clean']}")
    print(f"  server_sha256={ctx['pin']['server_sha256']} tools_sha256={ctx['pin']['tools_sha256']}")
    print(f"  tasks={len(ctx['task_ids'])} exact unique (tasks.json == compatibility report)")
    print(f"  dataset_set_sha256={prov['dataset_set_sha256']} datasets={len(prov['datasets'])}")
    print(f"  ports_free=gate:{ctx['gate_port']},http:{ctx['http_port']} loopback={LOOPBACK_HOST}")
    print(f"  stage={prov['staged_data_dir']} isolated=True")
    print(f"  validator={validator.get('summary','')}")
    for w in ctx["warnings"]:
        print(f"  WARNING: {w}")
    print(f"  lock={lock_path.resolve()}")
    print(f"  provenance={summary_path.resolve()}")
    return 0


def run_smoke(args, ctx, work_dir: Path) -> int:
    smoke_tasks = [x.strip() for x in str(args.smoke_tasks).split(",") if x.strip()]
    if not smoke_tasks:
        raise SweepError("--smoke-tasks must name at least one task")
    unknown = [t for t in smoke_tasks if t not in set(ctx["task_ids"])]
    if unknown:
        raise SweepError(f"smoke tasks not in authored 910-task universe: {unknown}")

    stage = IsolatedStage(work_dir, "stage-smoke", ctx["source_data"])
    prov = stage.prepare()
    if ctx["lock"]:
        verify_dataset_lock(ctx["lock"], prov, ctx["pin"], ctx["task_ids"])
    validator = run_validator(stage.data_dir)
    results = []
    stage_started = False
    stopped_rc = None
    try:
        stage.start(Path(args.server_exe), ctx["gate_port"], ctx["http_port"])
        stage_started = True
        for tid in smoke_tasks:
            out_json = work_dir / "smoke" / f"task-{tid}.json"
            out_md = work_dir / "smoke" / f"task-{tid}.md"
            res = run_framework(
                Path(args.framework), Path(args.tools_exe), ctx["gate_port"], stage.data_dir,
                out_json, out_md, task=tid, timeout=min(args.framework_timeout, 600.0),
            )
            meta = {
                "task_id": tid, "ok": res["ok"], "returncode": res.get("returncode"),
                "duration_seconds": res.get("duration_seconds"),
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
            meta["stdout_tail"] = res.get("stdout_tail", "")
            meta["stderr_tail"] = res.get("stderr_tail", "")
            results.append(meta)
            if not meta["ok"]:
                raise SweepError(
                    f"smoke task {tid} failed: {meta.get('error')}; server_log={stage.log_tail()}"
                )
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
    summary = {
        "mode": "smoke",
        "generated": iso_utc(),
        "work_dir": str(work_dir.resolve()),
        "pin": ctx["pin"],
        "ports": {"gate": ctx["gate_port"], "http": ctx["http_port"], "loopback": LOOPBACK_HOST},
        "stage": {
            "provenance_path": str(stage_prov_copy.resolve()),
            "staged_data_dir": prov["staged_data_dir"],
            "dataset_set_sha256": prov["dataset_set_sha256"],
            "server_log": str(server_log_copy.resolve()),
            "stage_started": stage_started,
            "server_stop_returncode": stopped_rc,
            "residue": residue,
            "stage_data_deleted": not args.keep_stage_data,
        },
        "validator": validator,
        "tasks": results,
        "warnings": ctx["warnings"],
        "smoke_ok": all(r.get("ok") for r in results if "task_id" in r),
    }
    summary_path = work_dir / "smoke-summary.json"
    summary_path.write_text(json.dumps(summary, indent=1), encoding="utf-8")
    write_provenance_summary(work_dir, ctx, prov, {
        "mode": "smoke", "validator": validator, "smoke_summary": str(summary_path.resolve()),
        "stage_started": stage_started, "server_stop_returncode": stopped_rc,
    })
    if not args.keep_stage_data:
        shutil.rmtree(stage.root, ignore_errors=True)
    print(f"SMOKE PASS work_dir={work_dir.resolve()}")
    print(f"  commit={ctx['pin']['commit_short']} server_sha256={ctx['pin']['server_sha256']}")
    print(f"  ports=gate:{ctx['gate_port']},http:{ctx['http_port']} loopback={LOOPBACK_HOST} server_stop_rc={stopped_rc}")
    print(f"  tasks={','.join(smoke_tasks)} statuses={','.join(str(r.get('status')) for r in results if 'task_id' in r)}")
    print(f"  stage_residue={residue['unexpected']}")
    print(f"  summary={summary_path.resolve()}")
    for w in ctx["warnings"]:
        print(f"  WARNING: {w}")
    return 0


def _new_retry_stage(work_dir: Path, name: str, source_data: Path, main_prov: dict,
                     lock, pin: dict, task_ids, expected_task_count: int) -> IsolatedStage:
    stage = IsolatedStage(work_dir, name, source_data)
    prov = stage.prepare()
    if prov["dataset_set_sha256"] != main_prov["dataset_set_sha256"]:
        raise SweepError(
            f"retry stage dataset digest {prov['dataset_set_sha256']} != main {main_prov['dataset_set_sha256']}"
        )
    if lock:
        verify_dataset_lock(lock, prov, pin, task_ids)
    run_validator(stage.data_dir)
    return stage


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
    shard_count = args.shard_count
    plan = plan_shards(task_ids, shard_count)

    main_stage = IsolatedStage(work_dir, "stage-main", ctx["source_data"])
    main_prov = main_stage.prepare()
    if ctx["lock"]:
        verify_dataset_lock(ctx["lock"], main_prov, ctx["pin"], task_ids)
    validator = run_validator(main_stage.data_dir)

    used_ports = set()
    shard_docs = {}
    attempts = []
    pending = list(range(shard_count))
    round_no = 0
    while pending:
        if round_no == 0:
            stage = main_stage
            gate_port, http_port = ctx["gate_port"], ctx["http_port"]
        else:
            stage = _new_retry_stage(
                work_dir, f"stage-shard-retry-{round_no}", ctx["source_data"],
                main_prov, ctx["lock"], ctx["pin"], task_ids, expected,
            )
            gate_port, http_port = select_ports(0, 0, exclude=used_ports)
        used_ports.update((gate_port, http_port))
        started = False
        try:
            stage.start(Path(args.server_exe), gate_port, http_port)
            started = True
            for idx in pending:
                out_json = work_dir / "shards" / f"shard-{idx}.json"
                out_md = work_dir / "shards" / f"shard-{idx}.md"
                res = run_framework(
                    Path(args.framework), Path(args.tools_exe), gate_port, stage.data_dir,
                    out_json, out_md, shard_index=idx, shard_count=shard_count,
                    timeout=args.framework_timeout,
                )
                meta = {
                    "kind": "shard", "round": round_no, "shard_index": idx,
                    "stage": stage.name, "ports": [gate_port, http_port],
                    "ok": False, "returncode": res.get("returncode"),
                    "duration_seconds": res.get("duration_seconds"),
                    "out_json": str(out_json.resolve()),
                    "error": res.get("error"),
                }
                if res["ok"] and res.get("doc") is not None:
                    try:
                        validate_shard_document(res["doc"], plan[idx], f"shard {idx} round {round_no}")
                        shard_docs[idx] = res["doc"]
                        meta["ok"] = True
                        meta["out_sha256"] = res.get("out_sha256")
                        meta["counts"] = res["doc"].get("counts")
                    except SweepError as e:
                        meta["error"] = str(e)
                elif res["ok"]:
                    meta["error"] = "no parsed result document"
                if not meta["ok"]:
                    meta["stderr_tail"] = res.get("stderr_tail", "")
                    meta["stdout_tail"] = res.get("stdout_tail", "")
                attempts.append(meta)
        finally:
            stop_rc = stage.stop()
            if attempts and attempts[-1]["stage"] == stage.name:
                attempts[-1]["server_stop_returncode"] = stop_rc
        failed = [idx for idx in pending if idx not in shard_docs]
        if not failed:
            break
        if round_no >= args.shard_retries:
            detail = [a for a in attempts if a.get("shard_index") in failed and not a.get("ok")]
            raise SweepError(
                f"shard(s) {failed} failed after {round_no + 1} attempt(s): {detail[-3:]}"
            )
        pending = failed
        round_no += 1
    main_stage.stop()
    verify_datasets_unchanged(main_stage.data_dir, main_prov, "main stage data after shards")

    base_rows = merge_shard_rows(shard_docs, task_ids, shard_count)
    current_rows = dict(base_rows)
    retry_history = []
    failed_ids = canonical_task_keys(
        tid for tid, row in current_rows.items() if str(row.get("status")) in FAILED_STATUSES
    )
    for retry_round in range(1, args.task_retries + 1):
        if not failed_ids:
            break
        stage = _new_retry_stage(
            work_dir, f"stage-task-retry-{retry_round}", ctx["source_data"],
            main_prov, ctx["lock"], ctx["pin"], task_ids, expected,
        )
        gate_port, http_port = select_ports(0, 0, exclude=used_ports)
        used_ports.update((gate_port, http_port))
        round_overrides = {}
        try:
            stage.start(Path(args.server_exe), gate_port, http_port)
            for tid in failed_ids:
                out_json = work_dir / "retries" / f"retry-{retry_round}-{tid}.json"
                out_md = work_dir / "retries" / f"retry-{retry_round}-{tid}.md"
                res = run_framework(
                    Path(args.framework), Path(args.tools_exe), gate_port, stage.data_dir,
                    out_json, out_md, task=tid,
                    timeout=min(args.framework_timeout, 900.0),
                )
                meta = {
                    "kind": "task_retry", "round": retry_round, "task_id": tid,
                    "stage": stage.name, "ports": [gate_port, http_port],
                    "ok": False, "returncode": res.get("returncode"),
                    "duration_seconds": res.get("duration_seconds"),
                    "out_json": str(out_json.resolve()),
                    "error": res.get("error"),
                }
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
                retry_history.append(meta)
        finally:
            stop_rc = stage.stop()
            if retry_history and retry_history[-1]["stage"] == stage.name:
                retry_history[-1]["server_stop_returncode"] = stop_rc
        if round_overrides:
            current_rows = apply_overrides(
                current_rows, round_overrides, failed_ids, f"task retry round {retry_round}"
            )
        failed_ids = canonical_task_keys(
            tid for tid, row in current_rows.items() if str(row.get("status")) in FAILED_STATUSES
        )
        verify_datasets_unchanged(stage.data_dir, main_prov, f"retry stage {retry_round}")

    ordered, counts = ordered_results(current_rows, task_ids)
    catalog_doc, npcs_doc = load_side_docs(ctx["source_data"], args)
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
            "shard_attempts": attempts,
            "retry_attempts": retry_history,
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
    verify_merged_report(
        report, ctx["tasks_doc"], ctx["compat_doc"], main_prov, ctx["pin"],
        expected, catalog_doc=catalog_doc, npcs_doc=npcs_doc,
    )
    verify_datasets_unchanged(ctx["source_data"], main_prov, "source data after full sweep")
    verify_context_end(ctx, main_prov)

    out_json = Path(args.out_json).resolve() if args.out_json else (work_dir / "quest-executable-results.json")
    out_md = Path(args.out_md).resolve() if args.out_md else (work_dir / "quest-executable-results.md")
    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_md.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(report, indent=1), encoding="utf-8")
    out_md.write_text(render_markdown(report) + "\n", encoding="utf-8")
    write_provenance_summary(work_dir, ctx, main_prov, {
        "mode": "full",
        "dataset_lock": str(Path(args.dataset_lock).resolve()) if args.dataset_lock else "",
        "out_json": str(out_json),
        "out_md": str(out_md),
        "counts": counts,
        "retry_attempts": retry_history,
    })
    if not args.keep_stage_data:
        for child in work_dir.iterdir():
            if child.is_dir() and child.name.startswith("stage-"):
                shutil.rmtree(child, ignore_errors=True)
    print(f"FULL SWEEP PASS work_dir={work_dir.resolve()}")
    print(f"  commit={ctx['pin']['commit_short']} counts={counts} total={len(ordered)}")
    print(f"  dataset_set_sha256={main_prov['dataset_set_sha256']}")
    print(f"  out_json={out_json} out_md={out_md}")
    return 0


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------

def build_arg_parser() -> argparse.ArgumentParser:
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
    ap.add_argument("--shard-retries", type=int, default=1)
    ap.add_argument("--task-retries", type=int, default=1)
    ap.add_argument("--framework-timeout", type=float, default=1800.0)
    ap.add_argument("--smoke-tasks", default="1001")
    ap.add_argument("--out-json", default="")
    ap.add_argument("--out-md", default="")
    ap.add_argument("--keep-stage-data", action="store_true")
    ap.add_argument("--allow-stale-build", action="store_true")
    ap.add_argument("--allow-dirty-source", action="store_true")
    return ap


def main(argv=None) -> int:
    args = build_arg_parser().parse_args(argv)
    mode = "dry-run"
    if args.smoke:
        mode = "smoke"
    elif args.full:
        mode = "full"
    try:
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

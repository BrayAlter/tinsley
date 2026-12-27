#!/usr/bin/env python3
"""Detect authored catalog drift against committed Blueprint artifacts.

Regenerates entities.json and metadata.json into a temporary directory using
the deterministic offline extractors, then compares them with the committed
files. Reports source client version, newly introduced raw records, removed
raw records, changed raw records, newly introduced/changed/removed canonical
entities and metadata validation status.

Usage:
  python tools/blueprint/check_catalog_drift.py \
      [--entities data/blueprint/entities.json] \
      [--metadata data/blueprint/metadata.json] \
      [--report PATH] [--no-fail]

The command never writes the committed artifacts. Exit code 1 means drift was
detected unless --no-fail is passed.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load(path: pathlib.Path) -> dict:
    raw = path.read_bytes()
    return {"sha256": sha256_bytes(raw), "data": json.loads(raw)}


def raw_fingerprint(rec: dict) -> str:
    return sha256_bytes(json.dumps(rec, sort_keys=True, separators=(",", ":")).encode())[:16]


def compare(baseline: dict, current: dict) -> dict:
    base_raw = baseline.get("raw_records", {})
    cur_raw = current.get("raw_records", {})
    b_ids, c_ids = set(base_raw), set(cur_raw)
    added_raw = sorted(c_ids - b_ids)
    removed_raw = sorted(b_ids - c_ids)
    changed_raw = sorted(
        i for i in (b_ids & c_ids)
        if raw_fingerprint(base_raw[i]) != raw_fingerprint(cur_raw[i])
    )

    base_entities = {e.get("id"): e for e in baseline.get("entities", [])}
    cur_entities = {e.get("id"): e for e in current.get("entities", [])}
    b_e, c_e = set(base_entities), set(cur_entities)
    added_entities = sorted(c_e - b_e)
    removed_entities = sorted(b_e - c_e)
    changed_entities = sorted(
        eid for eid in (b_e & c_e)
        if raw_fingerprint(base_entities[eid]) != raw_fingerprint(cur_entities[eid])
    )
    return {
        "baseline_sha256": baseline.get("_sha256"),
        "generated_sha256": current.get("_sha256"),
        "identical": baseline.get("_sha256") == current.get("_sha256"),
        "source_client_version": {
            "baseline": baseline.get("source_client_version"),
            "generated": current.get("source_client_version"),
        },
        "raw_records": {
            "baseline": len(base_raw),
            "generated": len(cur_raw),
            "added": added_raw,
            "removed": removed_raw,
            "changed": changed_raw,
        },
        "canonical_entities": {
            "baseline": len(base_entities),
            "generated": len(cur_entities),
            "added": added_entities,
            "removed": removed_entities,
            "changed": changed_entities,
        },
        "corrections": {
            "baseline": len(baseline.get("corrections", [])),
            "generated": len(current.get("corrections", [])),
        },
        "counts": current.get("counts"),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--entities", default=str(ROOT / "data/blueprint/entities.json"))
    ap.add_argument("--metadata", default=str(ROOT / "data/blueprint/metadata.json"))
    ap.add_argument("--report", default="")
    ap.add_argument("--no-fail", action="store_true")
    args = ap.parse_args()

    entities_path = pathlib.Path(args.entities)
    metadata_path = pathlib.Path(args.metadata)
    baseline_entities = load(entities_path)
    baseline_metadata = load(metadata_path)

    with tempfile.TemporaryDirectory(prefix="tinsley_catalog_drift_") as tmp:
        tmpdir = pathlib.Path(tmp)
        gen_entities_path = tmpdir / "entities.json"
        gen_metadata_path = tmpdir / "metadata.json"
        for script, out in (
            ("extract_entities.py", gen_entities_path),
            ("extract_metadata.py", gen_metadata_path),
        ):
            proc = subprocess.run(
                [sys.executable, str(ROOT / "tools/blueprint" / script), "--out", str(out)],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            if proc.returncode != 0:
                print(proc.stderr or proc.stdout, file=sys.stderr)
                return 2
        gen_entities = load(gen_entities_path)
        gen_metadata = load(gen_metadata_path)

    cur_entities = dict(gen_entities["data"])
    cur_entities["_sha256"] = gen_entities["sha256"]
    base_entities = dict(baseline_entities["data"])
    base_entities["_sha256"] = baseline_entities["sha256"]
    entity_report = compare(base_entities, cur_entities)
    metadata_report = {
        "baseline_sha256": baseline_metadata["sha256"],
        "generated_sha256": gen_metadata["sha256"],
        "identical": baseline_metadata["sha256"] == gen_metadata["sha256"],
        "baseline_schema": baseline_metadata["data"].get("schema"),
        "generated_schema": gen_metadata["data"].get("schema"),
        "sources": gen_metadata["data"].get("sources", {}),
    }
    drift = not entity_report["identical"] or not metadata_report["identical"]
    report = {
        "schema": 1,
        "tool": "tools/blueprint/check_catalog_drift.py",
        "drift_detected": drift,
        "entities": entity_report,
        "metadata": metadata_report,
    }
    text = json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True)
    if args.report:
        pathlib.Path(args.report).write_text(text + "\n", encoding="utf-8")
    print(text)
    return 0 if (not drift or args.no_fail) else 1


if __name__ == "__main__":
    raise SystemExit(main())

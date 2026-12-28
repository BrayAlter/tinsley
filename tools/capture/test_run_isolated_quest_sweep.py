#!/usr/bin/env python3
"""Standalone tests for tools/capture/run_isolated_quest_sweep.py."""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
import run_isolated_quest_sweep as sweep  # noqa: E402


def _tmpdir():
    root = os.environ.get("TMPDIR") or os.environ.get("TEMP") or tempfile.gettempdir()
    return tempfile.TemporaryDirectory(dir=root)


def make_source(root: Path):
    root.mkdir(parents=True, exist_ok=True)
    for name in sweep.AUTHORED_DATASETS:
        (root / name).write_text(json.dumps({"name": name}), encoding="utf-8")
    # Files that must never be staged.
    for name in [
        "progress_tester4.json", "prog_tester4.json", "chars_tester4.json",
        "ach_tester4.json", "events_tester4.json", "manifest.json",
        "pak_keys.json", "client_urls.json", "affinity_quest_tester4.json",
        "probe.bin",
    ]:
        (root / name).write_text('{"secret":"must-not-copy"}', encoding="utf-8")
    return root


def make_task_universe(count=910):
    # Mix digit lengths so canonical ordering is non-trivial.
    ids = [str(100 + i) for i in range(count - 10)] + [str(10000 + i) for i in range(10)]
    ids = sweep.canonical_task_keys(ids)
    tasks = {tid: {"task_type": 1, "steps": [f"{tid}0"]} for tid in ids}
    steps = {f"{tid}0": {"task_id": int(tid), "task_type": 1, "actions": [f"{tid}00"]} for tid in ids}
    acts = {f"{tid}00": {"server_target_type": 0, "necessary": True} for tid in ids}
    tasks_doc = {"tasks": tasks, "steps": steps, "actions": acts}
    compat = {"quests": [{"task_id": tid, "unsupported_server_target_types": []} for tid in ids]}
    return tasks_doc, compat, ids


def make_rows(ids, status="passed"):
    return {
        str(tid): {
            "task_id": str(tid),
            "task_type": 1,
            "status": status,
            "verification_category": "natural_driver",
            "seeded_prerequisites": [],
            "errors": [],
        }
        for tid in ids
    }


def make_shard_docs(ids, shard_count=4, status="passed"):
    plan = sweep.plan_shards(ids, shard_count)
    docs = {}
    for idx, shard_ids in plan.items():
        rows = [make_rows(shard_ids, status)[tid] for tid in shard_ids]
        counts = {}
        for r in rows:
            counts[r["status"]] = counts.get(r["status"], 0) + 1
        docs[idx] = {"generated": "t", "counts": counts, "results": rows}
    return docs


def make_audit_docs(marker):
    """Distinct valid JSON objects for the four audit-side staged datasets."""
    return {
        "case_catalog.json": {"marker": marker, "cases": {}},
        "npcs.json": {"marker": marker, "npcs": []},
        "gameplay.json": {
            "marker": marker,
            "p_letters": {"rows": {}},
            "p_letter_replycontent": {"rows": {}},
        },
        "progression.json": {"marker": marker, "items": {}},
    }


class StagingTests(unittest.TestCase):
    def test_copies_only_allowlisted_datasets_with_hashes(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            stage = base / "stage" / "data"
            prov = sweep.stage_isolated_data(source, stage)
            self.assertEqual(sorted(p.name for p in stage.iterdir()), sorted(sweep.AUTHORED_DATASETS))
            self.assertTrue(prov["isolated"])
            self.assertEqual(prov["source_data_dir"], str(source.resolve()))
            self.assertEqual(prov["staged_data_dir"], str(stage.resolve()))
            self.assertEqual(set(prov["datasets"]), set(sweep.AUTHORED_DATASETS))
            self.assertEqual(prov["dataset_set_sha256"], sweep.dataset_set_digest(prov["datasets"]))
            for name in sweep.AUTHORED_DATASETS:
                self.assertEqual(
                    sweep.sha256_file(stage / name), prov["datasets"][name]["sha256"]
                )
            # Source untouched, forbidden files stayed in source.
            self.assertTrue((source / "progress_tester4.json").exists())
            self.assertFalse((stage / "progress_tester4.json").exists())
            self.assertFalse((stage / "manifest.json").exists())
            self.assertFalse((stage / "pak_keys.json").exists())
            self.assertEqual(sweep.check_stage_residue(stage)["unexpected"], [])

    def test_allowlist_excludes_accounts_credentials_resource_files(self):
        excluded = {
            "manifest.json", "pak_keys.json", "client_urls.json",
            "progress_tester4.json", "prog_tester4.json", "chars_tester4.json",
            "ach_tester4.json", "events_x.json", "affinity_quest_tester4.json",
            "probe.bin", "recorder.log",
        }
        self.assertFalse(excluded & set(sweep.AUTHORED_DATASETS))

    def test_stage_requires_empty_directory(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            stage = base / "stage"
            stage.mkdir()
            (stage / "occupied").write_text("x")
            with self.assertRaises(sweep.SweepError):
                sweep.stage_isolated_data(source, stage)

    def test_stage_rejects_missing_authored_dataset(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            (source / "tasks.json").unlink()
            with self.assertRaises(sweep.SweepError) as ctx:
                sweep.stage_isolated_data(source, base / "stage")
            self.assertIn("missing authored datasets", str(ctx.exception))

    def test_resolve_source_rejects_official_like_paths(self):
        with _tmpdir() as td:
            good = make_source(Path(td) / "data")
            self.assertEqual(sweep.resolve_source_data(good), good.resolve())
            bad = Path(td) / "Silver Palace" / "SilverPalace" / "Saved"
            bad.mkdir(parents=True)
            with self.assertRaises(sweep.SweepError):
                sweep.resolve_source_data(bad)

    def test_verify_datasets_unchanged_detects_tamper(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            stage = base / "stage"
            prov = sweep.stage_isolated_data(source, stage)
            (stage / "tasks.json").write_text("tampered")
            with self.assertRaises(sweep.SweepError):
                sweep.verify_datasets_unchanged(stage, prov, "stage")

    def test_frozen_audit_datasets_use_staged_bytes_and_strict_validation(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            staged_docs = make_audit_docs("staged")
            live_docs = make_audit_docs("live-source")
            for name, doc in staged_docs.items():
                (source / name).write_text(json.dumps(doc), encoding="utf-8")
            stage = base / "stage"
            prov = sweep.stage_isolated_data(source, stage)
            # Mutate the live source after the stage pin; frozen inputs must
            # still come from the staged copies, never the live source.
            for name, doc in live_docs.items():
                (source / name).write_text(json.dumps(doc), encoding="utf-8")

            frozen = sweep.load_frozen_audit_datasets(stage, prov)
            for name, key in sweep.AUDIT_STAGED_DATASETS:
                self.assertEqual(frozen[key], staged_docs[name])
                self.assertNotEqual(frozen[key], live_docs[name])

            # Missing pinned digest.
            bad_prov = json.loads(json.dumps(prov))
            del bad_prov["datasets"]["progression.json"]
            with self.assertRaises(sweep.SweepError):
                sweep.load_frozen_audit_datasets(stage, bad_prov)

            # Altered staged bytes vs provenance digest.
            original = (stage / "gameplay.json").read_bytes()
            (stage / "gameplay.json").write_text(
                json.dumps(live_docs["gameplay.json"]), encoding="utf-8"
            )
            with self.assertRaises(sweep.SweepError):
                sweep.load_frozen_audit_datasets(stage, prov)

            # Malformed JSON even when its digest matches provenance.
            (stage / "gameplay.json").write_text("{not json", encoding="utf-8")
            bad_json = json.loads(json.dumps(prov))
            bad_json["datasets"]["gameplay.json"]["sha256"] = sweep.sha256_file(
                stage / "gameplay.json"
            )
            with self.assertRaises(sweep.SweepError):
                sweep.load_frozen_audit_datasets(stage, bad_json)

            # Non-object JSON must also be rejected strictly.
            (stage / "gameplay.json").write_text(
                json.dumps(["not", "an", "object"]), encoding="utf-8"
            )
            bad_obj = json.loads(json.dumps(prov))
            bad_obj["datasets"]["gameplay.json"]["sha256"] = sweep.sha256_file(
                stage / "gameplay.json"
            )
            with self.assertRaises(sweep.SweepError):
                sweep.load_frozen_audit_datasets(stage, bad_obj)

            # Missing staged file.
            (stage / "gameplay.json").write_bytes(original)
            (stage / "progression.json").unlink()
            with self.assertRaises(sweep.SweepError):
                sweep.load_frozen_audit_datasets(stage, prov)


class PortTests(unittest.TestCase):
    def test_reserved_and_same_ports_rejected(self):
        with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
             mock.patch.object(sweep, "_bind_probe", return_value=True):
            with self.assertRaises(sweep.SweepError):
                sweep.select_ports(41100, 8120)  # reserved PS soak port
            with self.assertRaises(sweep.SweepError):
                sweep.select_ports(41120, 41120)  # same port
            with self.assertRaises(sweep.SweepError):
                sweep.select_ports(41120, 0)  # half explicit

    def test_explicit_busy_port_refuses_without_touching(self):
        listeners = {41120: [{"addr": "127.0.0.1", "pid": 99999}], 8120: []}
        with mock.patch.object(sweep, "netstat_listeners", return_value=listeners), \
             mock.patch.object(sweep, "_bind_probe", return_value=True):
            with self.assertRaises(sweep.SweepError) as ctx:
                sweep.select_ports(41120, 8120)
            self.assertIn("already listening", str(ctx.exception))
            self.assertIn("refusing to stop", str(ctx.exception))

    def test_auto_skips_busy_pairs_and_returns_loopback_pair(self):
        listeners = {
            41120: [{"addr": "127.0.0.1", "pid": 1}],
            8120: [{"addr": "127.0.0.1", "pid": 1}],
        }
        with mock.patch.object(sweep, "netstat_listeners", return_value=listeners), \
             mock.patch.object(sweep, "_bind_probe", return_value=True):
            ports = sweep.select_ports(0, 0)
            self.assertEqual(ports, (41121, 8121))

    def test_server_env_has_loopback_only_and_no_official_vars(self):
        with mock.patch.dict(os.environ, {
            "TINSLEY_SAVED_DIR": "<GAME_INSTALL_PATH> Palace/SilverPalace/Saved",
            "TINSLEY_MANIFEST": "data/manifest.json",
            "TINSLEY_GATE_FORWARD": "127.0.0.1:41000",
            "TINSLEY_RECORD_PROFILE": "official",
            "TINSLEY_DATA_DIR": "data",
        }, clear=False):
            env = sweep.build_server_env(Path("C:/stage/data"), 41120, 8120)
        for key in env:
            self.assertFalse(key.upper().startswith("TINSLEY_") and key in {
                "TINSLEY_SAVED_DIR", "TINSLEY_MANIFEST", "TINSLEY_GATE_FORWARD",
                "TINSLEY_RECORD_PROFILE",
            })
        self.assertEqual(env["TINSLEY_DATA_DIR"], str(Path("C:/stage/data").resolve()))
        self.assertEqual(env["TINSLEY_GATE_HOST"], "127.0.0.1")
        self.assertEqual(env["TINSLEY_PUBLIC_HOST"], "127.0.0.1")
        self.assertEqual(env["TINSLEY_HTTP_HOST"], "127.0.0.1")
        self.assertEqual(env["TINSLEY_GATE_PORT"], "41120")
        self.assertEqual(env["TINSLEY_HTTP_PORT"], "8120")
        self.assertNotIn("TINSLEY_SAVED_DIR", env)
        self.assertNotIn("TINSLEY_MANIFEST", env)
        self.assertNotIn("TINSLEY_GATE_FORWARD", env)
        self.assertNotIn("TINSLEY_RECORD_PROFILE", env)


class MergeTests(unittest.TestCase):
    def test_plan_shards_exact_unique_deterministic(self):
        tasks_doc, compat_doc, ids = make_task_universe(910)
        plan1 = sweep.plan_shards(ids, 4)
        plan2 = sweep.plan_shards(list(reversed(ids)), 4)
        self.assertEqual(plan1, plan2)
        flat = [tid for idx in range(4) for tid in plan1[idx]]
        self.assertEqual(len(flat), 910)
        self.assertEqual(len(set(flat)), 910)
        self.assertEqual(set(flat), set(ids))
        # Framework shard assignment: canonical index mod shard_count.
        for idx in range(4):
            expected = [tid for i, tid in enumerate(sweep.canonical_task_keys(ids)) if i % 4 == idx]
            self.assertEqual(plan1[idx], expected)

    def test_merge_exact_910_and_deterministic_order(self):
        tasks_doc, compat_doc, ids = make_task_universe(910)
        docs = make_shard_docs(ids, 4)
        merged = sweep.merge_shard_rows(docs, ids, 4)
        self.assertEqual(set(merged), set(ids))
        self.assertEqual(len(merged), 910)
        ordered, counts = sweep.ordered_results(merged, ids)
        self.assertEqual(len(ordered), 910)
        self.assertEqual(counts, {"passed": 910})
        self.assertEqual([r["task_id"] for r in ordered], sweep.canonical_task_keys(ids))
        # Shard order should not affect merged result order.
        reordered = sweep.merge_shard_rows({3: docs[3], 0: docs[0], 2: docs[2], 1: docs[1]}, ids, 4)
        self.assertEqual([r["task_id"] for r in sweep.ordered_results(reordered, ids)[0]],
                         [r["task_id"] for r in ordered])

    def test_merge_rejects_missing_shard_partial_duplicate_counts(self):
        tasks_doc, compat_doc, ids = make_task_universe(910)
        docs = make_shard_docs(ids, 4)
        with self.assertRaises(sweep.SweepError):
            sweep.merge_shard_rows({0: docs[0], 1: docs[1], 2: docs[2]}, ids, 4)

        partial = json.loads(json.dumps(docs[0]))
        partial["partial"] = True
        with self.assertRaises(sweep.SweepError):
            sweep.merge_shard_rows({**docs, 0: partial}, ids, 4)

        dup = json.loads(json.dumps(docs[0]))
        dup["results"].append(dict(dup["results"][0]))
        with self.assertRaises(sweep.SweepError):
            sweep.merge_shard_rows({**docs, 0: dup}, ids, 4)

        bad_count = json.loads(json.dumps(docs[0]))
        bad_count["counts"] = {"passed": 1}
        with self.assertRaises(sweep.SweepError):
            sweep.merge_shard_rows({**docs, 0: bad_count}, ids, 4)

        wrong_ids = json.loads(json.dumps(docs[0]))
        wrong_ids["results"].pop()
        wrong_ids["counts"] = {"passed": len(wrong_ids["results"])}
        with self.assertRaises(sweep.SweepError):
            sweep.merge_shard_rows({**docs, 0: wrong_ids}, ids, 4)

    def test_merge_rejects_duplicate_across_shards_and_extra_task(self):
        tasks_doc, compat_doc, ids = make_task_universe(910)
        docs = make_shard_docs(ids, 4)
        # Move one row from shard 1 into shard 0 by replacing a shard 0 row.
        plan = sweep.plan_shards(ids, 4)
        tid0 = plan[0][0]
        tid1 = plan[1][0]
        docs[0]["results"] = [r for r in docs[0]["results"] if r["task_id"] != tid0]
        docs[0]["results"].append(dict(docs[1]["results"][0]))
        docs[0]["counts"] = {"passed": len(docs[0]["results"])}
        with self.assertRaises(sweep.SweepError):
            sweep.merge_shard_rows(docs, ids, 4)

    def test_retry_overrides_are_scoped_and_deterministic(self):
        tasks_doc, compat_doc, ids = make_task_universe(910)
        docs = make_shard_docs(ids, 4)
        rows = sweep.merge_shard_rows(docs, ids, 4)
        target = ids[0]
        rows[target] = dict(rows[target], status="failed", errors=["boom"])
        failed = [tid for tid, r in rows.items() if r["status"] == "failed"]
        self.assertEqual(failed, [target])
        retry_row = dict(rows[target], status="passed", errors=[])
        updated = sweep.apply_overrides(rows, {target: retry_row}, failed, "retry")
        self.assertEqual(updated[target]["status"], "passed")
        self.assertEqual(rows[target]["status"], "failed")  # original map untouched
        with self.assertRaises(sweep.SweepError):
            sweep.apply_overrides(updated, {ids[1]: retry_row}, failed, "retry")
        with self.assertRaises(sweep.SweepError):
            sweep.apply_overrides(updated, {"999999999": retry_row}, failed, "retry")
        with self.assertRaises(sweep.SweepError):
            sweep.apply_overrides(updated, {target: {"task_id": "other"}}, failed, "retry")


class LockTests(unittest.TestCase):
    def _setup(self):
        td = _tmpdir()
        base = Path(td.name)
        source = make_source(base / "source")
        prov = sweep.stage_isolated_data(source, base / "stage")
        tasks_doc, compat_doc, ids = make_task_universe(910)
        pin = {
            "commit": "a" * 40, "commit_short": "a" * 7,
            "server_sha256": "b" * 64, "tools_sha256": "c" * 64,
            "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
        }
        lock = sweep.build_dataset_lock(prov, pin, ids, 910)
        return td, base, source, prov, pin, ids, lock

    def test_lock_roundtrip_and_tamper_checks(self):
        td, base, source, prov, pin, ids, lock = self._setup()
        try:
            p = base / "lock.json"
            p.write_text(json.dumps(lock), encoding="utf-8")
            loaded = sweep.load_dataset_lock(p)
            sweep.verify_dataset_lock(loaded, prov, pin, ids)

            # Tamper dataset content -> verification fails.
            bad_prov = json.loads(json.dumps(prov))
            name = sweep.AUTHORED_DATASETS[0]
            bad_prov["datasets"][name]["sha256"] = "0" * 64
            bad_prov["dataset_set_sha256"] = sweep.dataset_set_digest(bad_prov["datasets"])
            with self.assertRaises(sweep.SweepError):
                sweep.verify_dataset_lock(loaded, bad_prov, pin, ids)

            # Tamper commit in lock -> mismatch against pin.
            bad_lock = dict(loaded, commit="f" * 40)
            with self.assertRaises(sweep.SweepError):
                sweep.verify_dataset_lock(bad_lock, prov, pin, ids)

            # Tamper digest in lock JSON -> loader rejects.
            broken = json.loads(json.dumps(lock))
            broken["dataset_set_sha256"] = "1" * 64
            p2 = base / "broken.json"
            p2.write_text(json.dumps(broken), encoding="utf-8")
            with self.assertRaises(sweep.SweepError):
                sweep.load_dataset_lock(p2)
        finally:
            td.cleanup()

    def test_merged_report_provenance_and_exact_910_verification(self):
        td, base, source, prov, pin, ids, lock = self._setup()
        try:
            tasks_doc, compat_doc, ids = make_task_universe(910)
            plan = sweep.plan_shards(ids, 4)
            base_rows = {}
            for idx, shard_ids in plan.items():
                for tid in shard_ids:
                    base_rows[tid] = {
                        "task_id": tid, "task_type": 1, "status": "not_drivable",
                        "reason": "unit test fixture", "errors": [],
                    }
            ordered, counts = sweep.ordered_results(base_rows, ids)
            pin_full = dict(pin)
            pin_full.update({"source_clean": True, "dirty_source_paths": []})
            report = {
                "generated": "2026-12-27T00:00:00Z",
                "tested_commit": pin["commit"],
                "counts": counts,
                "provenance": {
                    "build": {"commit": pin["commit"], "server_sha256": pin["server_sha256"],
                              "tools_sha256": pin["tools_sha256"]},
                    "datasets": {k: v["sha256"] for k, v in prov["datasets"].items()},
                    "dataset_set_sha256": prov["dataset_set_sha256"],
                    "task_count": 910,
                },
                "results": ordered,
            }
            dummy_audit = mock.Mock()
            dummy_audit.verify_report.return_value = {
                "total": 910,
                "categories": {"evidence_blocked": 910},
                "integrity": {"ok": True, "errors": [], "warnings": []},
            }
            with mock.patch.dict(sys.modules, {"quest_verification_audit": dummy_audit}):
                summary = sweep.verify_merged_report(
                    report, tasks_doc, compat_doc, prov, pin_full, 910,
                    catalog_doc={}, npcs_doc={},
                )
                old_kwargs = dummy_audit.verify_report.call_args.kwargs
                self.assertIsNone(old_kwargs["gameplay_doc"])
                self.assertIsNone(old_kwargs["progression_doc"])
                catalog_doc = {"marker": "staged-catalog"}
                npcs_doc = {"marker": "staged-npcs"}
                gameplay_doc = {"marker": "staged-gameplay"}
                progression_doc = {"marker": "staged-progression"}
                sweep.verify_merged_report(
                    report, tasks_doc, compat_doc, prov, pin_full, 910,
                    catalog_doc=catalog_doc, npcs_doc=npcs_doc,
                    gameplay_doc=gameplay_doc, progression_doc=progression_doc,
                )
                audit_kwargs = dummy_audit.verify_report.call_args.kwargs
                self.assertEqual(audit_kwargs["catalog_doc"], catalog_doc)
                self.assertEqual(audit_kwargs["npcs_doc"], npcs_doc)
                self.assertEqual(audit_kwargs["gameplay_doc"], gameplay_doc)
                self.assertEqual(audit_kwargs["progression_doc"], progression_doc)
            self.assertEqual(summary["task_count"], 910)
            self.assertEqual(summary["counts"], {"not_drivable": 910})
            self.assertTrue(summary["audit"]["ok"])
            md = sweep.render_markdown(report)
            self.assertIn("exact unique coverage verified", md)
            # Missing one task must fail exact-910 verification.
            short = dict(report, results=ordered[:-1], counts={"not_drivable": 909})
            with self.assertRaises(sweep.SweepError):
                sweep.verify_merged_report(
                    short, tasks_doc, compat_doc, prov, pin_full, 910,
                    catalog_doc={}, npcs_doc={},
                )
            # Wrong commit must fail.
            with self.assertRaises(sweep.SweepError):
                sweep.verify_merged_report(
                    dict(report, tested_commit="0" * 40), tasks_doc, compat_doc,
                    prov, pin_full, 910, catalog_doc={}, npcs_doc={},
                )
        finally:
            td.cleanup()

    def test_real_repo_task_universe_is_exact_910(self):
        tasks_path = sweep.ROOT / "data" / "tasks.json"
        compat_path = sweep.ROOT / "docs" / "reports" / "quest-compatibility-report.json"
        if not tasks_path.is_file() or not compat_path.is_file():
            self.skipTest("repo datasets not present")
        tasks_doc, compat_doc, ids = sweep.load_task_catalog(tasks_path, compat_path, 910)
        self.assertEqual(len(ids), 910)
        self.assertEqual(len(set(ids)), 910)
        self.assertEqual(len(tasks_doc["tasks"]), 910)
        self.assertEqual(len(compat_doc["quests"]), 910)


class BatchAndBudgetTests(unittest.TestCase):
    def test_validate_full_limits_bounds(self):
        base = dict(
            shard_count=4, parallel_shards=2, shard_retries=1, task_retries=1,
            framework_timeout=1800.0, time_budget=7200.0, task_count=910,
        )
        valid = sweep.validate_full_limits(**base)
        self.assertEqual(valid["shard_count"], 4)
        self.assertEqual(valid["parallel_shards"], 2)
        self.assertEqual(valid["time_budget"], 7200.0)
        overrides = [
            {"shard_count": 0},
            {"shard_count": sweep.MAX_SHARD_COUNT + 1},
            {"shard_count": 911},
            {"parallel_shards": 0},
            {"shard_count": 10, "parallel_shards": sweep.MAX_PARALLEL_SHARDS + 1},
            {"shard_retries": -1},
            {"task_retries": -1},
            {"framework_timeout": 0},
            {"framework_timeout": float("inf")},
            {"time_budget": 0},
            {"time_budget": float("nan")},
            {"retry_replay_wait_ms": 0},
            {"retry_replay_wait_ms": -1},
            {"retry_replay_wait_ms": sweep.MAX_REPLAY_WAIT_MS + 1},
            {"retry_replay_wait_ms": "350"},
            {"retry_replay_wait_ms": 12.5},
            {"retry_replay_wait_ms": True},
            {"retry_replay_wait_ms": None},
        ]
        self.assertEqual(valid["retry_replay_wait_ms"], sweep.DEFAULT_RETRY_REPLAY_WAIT_MS)
        custom = sweep.validate_full_limits(**dict(base, retry_replay_wait_ms=275))
        self.assertEqual(custom["retry_replay_wait_ms"], 275)
        for change in overrides:
            kwargs = dict(base, **change)
            with self.subTest(change=change):
                with self.assertRaises(sweep.SweepError):
                    sweep.validate_full_limits(**kwargs)
        # A parallel width wider than the shard count is clamped, not an error.
        wide = sweep.validate_full_limits(**dict(base, shard_count=2, parallel_shards=4))
        self.assertEqual(wide["parallel_shards"], 2)

    def test_cli_defaults_and_new_flags(self):
        args = sweep.build_arg_parser().parse_args(["--full"])
        self.assertEqual(args.parallel_shards, sweep.DEFAULT_PARALLEL_SHARDS)
        self.assertEqual(args.time_budget, sweep.DEFAULT_TIME_BUDGET_SECONDS)
        self.assertEqual(args.replay_wait_ms, sweep.DEFAULT_REPLAY_WAIT_MS)
        self.assertEqual(args.retry_replay_wait_ms, sweep.DEFAULT_RETRY_REPLAY_WAIT_MS)
        self.assertFalse(args.replay_wait_ms_explicit)
        explicit = sweep.build_arg_parser().parse_args([
            "--full", "--shard-count", "4", "--parallel-shards", "3",
            "--time-budget", "1234", "--replay-wait-ms", "120",
            "--retry-replay-wait-ms", "275",
        ])
        self.assertEqual(explicit.parallel_shards, 3)
        self.assertEqual(explicit.time_budget, 1234.0)
        self.assertEqual(explicit.replay_wait_ms, 120)
        self.assertTrue(explicit.replay_wait_ms_explicit)
        self.assertEqual(explicit.retry_replay_wait_ms, 275)
        explicit_default = sweep.build_arg_parser().parse_args([
            "--full", "--replay-wait-ms", "80",
        ])
        self.assertEqual(explicit_default.replay_wait_ms, 80)
        self.assertTrue(explicit_default.replay_wait_ms_explicit)

    def test_plan_shard_batches_and_stage_names_deterministic(self):
        self.assertEqual(sweep.plan_shard_batches([3, 0, 2, 1], 2), [[0, 1], [2, 3]])
        self.assertEqual(sweep.plan_shard_batches([2, 0], 2), [[0, 2]])
        self.assertEqual(sweep.plan_shard_batches([], 2), [])
        with self.assertRaises(sweep.SweepError):
            sweep.plan_shard_batches([0, 1], 0)
        self.assertEqual(sweep.shard_stage_name(0, 0), "stage-main")
        self.assertEqual(sweep.shard_stage_name(0, 2), "stage-shard-2")
        self.assertEqual(sweep.shard_stage_name(1, 2), "stage-shard-retry-1-2")
        names = [sweep.shard_stage_name(0, i) for i in range(4)]
        self.assertEqual(len(set(names)), 4)

    def test_budget_remaining_enforced(self):
        with mock.patch.object(sweep.time, "monotonic", return_value=100.0):
            self.assertAlmostEqual(sweep._budget_remaining(160.0, 60.0, "sweep"), 60.0)
            self.assertAlmostEqual(sweep._budget_remaining(100.5, 60.0, "sweep"), 0.5)
            with self.assertRaises(sweep.SweepError) as ctx:
                sweep._budget_remaining(100.0, 60.0, "sweep")
            self.assertIn("time budget", str(ctx.exception))


class FrameworkTimeoutTests(unittest.TestCase):
    def test_timeout_kills_process_tree_and_reports(self):
        class FakeProc:
            pid = 4321
            returncode = None

            def __init__(self):
                self.calls = 0
                self.killed = False

            def communicate(self, timeout=None):
                self.calls += 1
                if self.calls == 1:
                    raise subprocess.TimeoutExpired(cmd=["python"], timeout=timeout)
                return ("out-tail", "err-tail")

            def poll(self):
                return self.returncode

            def kill(self):
                self.returncode = -9

            def wait(self, timeout=None):
                return self.returncode

        fake = FakeProc()
        with _tmpdir() as td:
            base = Path(td)
            with mock.patch.object(sweep.subprocess, "Popen", return_value=fake) as popen, \
                 mock.patch.object(sweep, "_kill_process_tree") as kill_tree:
                def do_kill(proc):
                    proc.killed = True
                    proc.returncode = -9
                kill_tree.side_effect = do_kill
                res = sweep.run_framework(
                    Path("fw.py"), Path("tools.exe"), 41120, base,
                    base / "shard.json", base / "shard.md", timeout=5,
                )
        self.assertFalse(res["ok"])
        self.assertIn("timed out", res["error"])
        self.assertIsNone(res["returncode"])
        self.assertEqual(res["stdout_tail"], "out-tail")
        self.assertEqual(res["stderr_tail"], "err-tail")
        kill_tree.assert_called_once_with(fake)
        self.assertTrue(fake.killed)
        popen.assert_called_once()


class ShardWaveTests(unittest.TestCase):
    def _lifecycle_patches(self, started, stopped):
        lock = threading.Lock()

        def fake_start(self, server_exe, gate_port, http_port, timeout=20.0):
            if self.proc is not None:
                raise sweep.SweepError(f"stage {self.name}: server already started")
            with lock:
                started.append({
                    "name": self.name, "gate": gate_port, "http": http_port,
                    "data_dir": str(self.data_dir),
                })
            self.proc = mock.Mock(pid=9999)
            self.ports = (gate_port, http_port)

        def fake_stop(self):
            rc = 0
            if self.proc is not None:
                with lock:
                    stopped.append(self.name)
                self.proc = None
            return rc

        return (
            mock.patch.object(sweep.IsolatedStage, "start", fake_start),
            mock.patch.object(sweep.IsolatedStage, "stop", fake_stop),
        )

    def test_wave_isolation_parallelism_and_deterministic_result_order(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            work = base / "work"
            work.mkdir()
            tasks_doc, compat_doc, ids = make_task_universe(910)
            plan = sweep.plan_shards(ids, 4)
            docs = make_shard_docs(ids, 4)
            barrier = threading.Barrier(2)
            calls = []
            calls_lock = threading.Lock()

            def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                                   *, shard_index=0, shard_count=1, task=None, timeout=1800.0):
                barrier.wait(timeout=5)  # both shards must be in flight together
                if shard_index == 1:
                    time.sleep(0.05)  # finish shard 1 after shard 2
                with calls_lock:
                    calls.append({
                        "shard_index": shard_index, "port": port,
                        "data_dir": str(data_dir), "timeout": timeout,
                    })
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": json.loads(json.dumps(docs[shard_index])),
                    "out_sha256": "a" * 64,
                }

            started, stopped = [], []
            start_patch, stop_patch = self._lifecycle_patches(started, stopped)
            used_ports = set()
            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 start_patch, stop_patch:
                wave = sweep.execute_shard_wave(
                    work_dir=work, source_data=source, indices=[2, 1],
                    round_no=0, shard_count=4, plan=plan, main_prov=None,
                    lock=None, pin={}, task_ids=ids,
                    server_exe=Path("srv.exe"), tools_exe=Path("tools.exe"),
                    framework=Path("fw.py"), timeout=42.0,
                    used_ports=used_ports, max_workers=2,
                )
            self.assertEqual(list(wave["results"]), [1, 2])
            for idx in (1, 2):
                meta, doc = wave["results"][idx]
                self.assertTrue(meta["ok"], meta)
                self.assertIsNotNone(doc)
                self.assertEqual(meta["shard_index"], idx)
                self.assertEqual(meta["round"], 0)
                self.assertEqual(meta["duration_seconds"], 0.01)
            # Independent data dirs/stages and unique loopback port pairs.
            self.assertEqual(sorted(s["name"] for s in started), ["stage-shard-1", "stage-shard-2"])
            self.assertEqual(len({s["data_dir"] for s in started}), 2)
            pairs = {(s["gate"], s["http"]) for s in started}
            self.assertEqual(len(pairs), 2)
            self.assertEqual(used_ports, {41120, 8120, 41121, 8121})
            self.assertEqual({c["data_dir"] for c in calls}, {s["data_dir"] for s in started})
            self.assertTrue(all(c["timeout"] == 42.0 for c in calls))
            self.assertEqual(sorted(stopped), ["stage-shard-1", "stage-shard-2"])
            provs = wave["provenance"]
            self.assertEqual(provs[1]["dataset_set_sha256"], provs[2]["dataset_set_sha256"])

    def test_wave_stops_all_servers_when_one_shard_raises(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            work = base / "work"
            work.mkdir()
            tasks_doc, compat_doc, ids = make_task_universe(910)
            plan = sweep.plan_shards(ids, 4)
            docs = make_shard_docs(ids, 4)

            def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                                   *, shard_index=0, shard_count=1, task=None, timeout=1800.0):
                if shard_index == 1:
                    raise RuntimeError("boom")
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": docs[shard_index], "out_sha256": "b" * 64,
                }

            started, stopped = [], []
            start_patch, stop_patch = self._lifecycle_patches(started, stopped)
            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 start_patch, stop_patch:
                wave = sweep.execute_shard_wave(
                    work_dir=work, source_data=source, indices=[1, 2],
                    round_no=0, shard_count=4, plan=plan, main_prov=None,
                    lock=None, pin={}, task_ids=ids,
                    server_exe=Path("srv.exe"), tools_exe=Path("tools.exe"),
                    framework=Path("fw.py"), timeout=10.0,
                    used_ports=set(), max_workers=2,
                )
            meta_bad, doc_bad = wave["results"][1]
            meta_ok, doc_ok = wave["results"][2]
            self.assertFalse(meta_bad["ok"])
            self.assertIsNone(doc_bad)
            self.assertIn("boom", meta_bad["error"])
            self.assertTrue(meta_ok["ok"])
            self.assertIsNotNone(doc_ok)
            self.assertEqual(sorted(stopped), ["stage-shard-1", "stage-shard-2"])


class FullRunParallelTests(unittest.TestCase):
    def test_parallel_shards_fresh_retry_stage_and_deterministic_report(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            staged_docs = make_audit_docs("staged")
            live_docs = make_audit_docs("live-source")
            for name, doc in staged_docs.items():
                (source / name).write_text(json.dumps(doc), encoding="utf-8")
            work = base / "work"
            work.mkdir()
            tasks_doc, compat_doc, ids = make_task_universe(910)
            docs = make_shard_docs(ids, 4)
            pin = {
                "commit": "a" * 40, "commit_short": "a" * 7,
                "source_clean": True, "dirty_source_paths": [],
                "server_path": "srv.exe", "server_sha256": "b" * 64,
                "tools_path": "tools.exe", "tools_sha256": "c" * 64,
                "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
                "freshness": {
                    "server_stale": False, "tools_stale": False, "stale": False,
                    "server_newest_source": None, "server_newest_source_mtime_ns": 0,
                    "tools_newest_source": None, "tools_newest_source_mtime_ns": 0,
                },
            }
            ctx = {
                "source_data": source,
                "tasks_doc": tasks_doc,
                "compat_doc": compat_doc,
                "task_ids": ids,
                "pin": pin,
                "gate_port": 41120,
                "http_port": 8120,
                "warnings": [],
                "lock": None,
                "framework_path": str(base / "fw.py"),
                "compat_report_path": str(base / "compat.json"),
                "expected_task_count": 910,
            }
            args = SimpleNamespace(
                shard_count=4, parallel_shards=2, shard_retries=1, task_retries=0,
                framework_timeout=60.0, time_budget=300.0, expected_task_count=910,
                server_exe="srv.exe", tools_exe="tools.exe", framework="fw.py",
                dataset_lock="", keep_stage_data=False, out_json="", out_md="",
                allow_stale_build=False, allow_dirty_source=False,
            )
            calls = []
            calls_lock = threading.Lock()
            failed_once = {"done": False}
            captured_audit = {}
            real_ordered_results = sweep.ordered_results

            def mutate_source_after_staging(*a, **kw):
                result = real_ordered_results(*a, **kw)
                # All stages are prepared by now; diverge the live source so a
                # full-mode verifier reading it would capture the wrong docs.
                for name, doc in live_docs.items():
                    (source / name).write_text(json.dumps(doc), encoding="utf-8")
                return result

            def fake_verify_merged_report(*a, **kw):
                captured_audit.update(kw)
                for name, doc in staged_docs.items():
                    (source / name).write_text(json.dumps(doc), encoding="utf-8")
                return {"task_count": 910}

            def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                                   *, shard_index=0, shard_count=1, task=None, timeout=1800.0):
                with calls_lock:
                    calls.append({
                        "shard_index": shard_index, "port": port,
                        "data_dir": str(data_dir),
                    })
                if shard_index == 2 and not failed_once["done"]:
                    failed_once["done"] = True
                    return {
                        "ok": False, "returncode": 1, "duration_seconds": 0.01,
                        "stdout_tail": "", "stderr_tail": "transient",
                        "error": "transient failure",
                    }
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": json.loads(json.dumps(docs[shard_index])),
                    "out_sha256": "a" * 64,
                }

            started, stopped = [], []
            lock = threading.Lock()

            def fake_start(self, server_exe, gate_port, http_port, timeout=20.0):
                with lock:
                    started.append((self.name, gate_port, http_port, str(self.data_dir)))
                self.proc = mock.Mock(pid=9998)
                self.ports = (gate_port, http_port)

            def fake_stop(self):
                rc = 0
                if self.proc is not None:
                    with lock:
                        stopped.append(self.name)
                    self.proc = None
                return rc

            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 mock.patch.object(sweep, "ordered_results", side_effect=mutate_source_after_staging), \
                 mock.patch.object(sweep, "verify_merged_report", side_effect=fake_verify_merged_report), \
                 mock.patch.object(sweep, "verify_context_end"), \
                 mock.patch.object(sweep.IsolatedStage, "start", fake_start), \
                 mock.patch.object(sweep.IsolatedStage, "stop", fake_stop):
                rc = sweep.run_full(args, ctx, work)

            self.assertEqual(rc, 0)
            report = json.loads((work / "quest-executable-results.json").read_text(encoding="utf-8"))
            self.assertEqual(report["counts"], {"passed": 910})
            self.assertEqual([r["task_id"] for r in report["results"]], sweep.canonical_task_keys(ids))
            prov = report["provenance"]
            self.assertEqual(prov["parallel_shards"], 2)
            self.assertEqual(prov["time_budget_seconds"], 300.0)
            attempts = prov["shard_attempts"]
            self.assertEqual([a["shard_index"] for a in attempts], [0, 1, 2, 3, 2])
            self.assertEqual([a["round"] for a in attempts], [0, 0, 0, 0, 1])
            self.assertEqual([a["ok"] for a in attempts], [True, True, False, True, True])
            self.assertEqual(attempts[-1]["stage"], "stage-shard-retry-1-2")
            # Four concurrent-safe round-0 stages plus one fresh retry stage,
            # all on independent loopback port pairs.
            self.assertEqual(len(started), 5)
            self.assertEqual(len({s[3] for s in started}), 5)
            port_pairs = {(s[1], s[2]) for s in started}
            self.assertEqual(len(port_pairs), 5)
            self.assertEqual(len({a["stage"] for a in attempts if a["round"] == 0}), 4)
            self.assertEqual(sorted(stopped), sorted(s[0] for s in started))
            self.assertEqual(prov["stage"]["name"], "stage-main")
            for name, key in sweep.AUDIT_STAGED_DATASETS:
                self.assertEqual(captured_audit[key], staged_docs[name])
                self.assertNotEqual(captured_audit[key], live_docs[name])
            for child in work.iterdir():
                if child.is_dir():
                    self.assertFalse(child.name.startswith("stage-"))


class ReplayWaitForwardingTests(unittest.TestCase):
    def test_replay_wait_validation_and_malformed_limits(self):
        for bad in (0, sweep.MIN_REPLAY_WAIT_MS - 1, sweep.MAX_REPLAY_WAIT_MS + 1,
                    True, 1.5, "80", None):
            with self.subTest(bad=bad):
                with self.assertRaises(sweep.SweepError):
                    sweep.validate_replay_wait_ms(bad, "--replay-wait-ms")
        self.assertEqual(
            sweep.validate_replay_wait_ms(sweep.MIN_REPLAY_WAIT_MS, "wait"),
            sweep.MIN_REPLAY_WAIT_MS,
        )
        self.assertEqual(
            sweep.validate_replay_wait_ms(sweep.MAX_REPLAY_WAIT_MS, "wait"),
            sweep.MAX_REPLAY_WAIT_MS,
        )
        parser = sweep.build_arg_parser()
        for flag in ("--replay-wait-ms", "--retry-replay-wait-ms"):
            with self.subTest(flag=flag):
                with self.assertRaises(SystemExit):
                    parser.parse_args(["--full", flag, "not-an-int"])
        # Out-of-range limits fail before staging/context collection.
        for argv in (
            ["--dry-run", "--replay-wait-ms", "0"],
            ["--dry-run", "--replay-wait-ms", str(sweep.MAX_REPLAY_WAIT_MS + 1)],
            ["--dry-run", "--retry-replay-wait-ms", "0"],
            ["--dry-run", "--retry-replay-wait-ms", str(sweep.MAX_REPLAY_WAIT_MS + 1)],
        ):
            with self.subTest(argv=argv):
                self.assertEqual(sweep.main(argv), 2)

    def test_run_framework_forwards_wait_only_when_set(self):
        class FakeProc:
            pid = 4321
            returncode = 1

            def communicate(self, timeout=None):
                return ("", "")

            def poll(self):
                return self.returncode

            def kill(self):
                self.returncode = -9

            def wait(self, timeout=None):
                return self.returncode

        with _tmpdir() as td:
            base = Path(td)
            with mock.patch.object(sweep.subprocess, "Popen", return_value=FakeProc()) as popen:
                sweep.run_framework(
                    Path("fw.py"), Path("tools.exe"), 41120, base,
                    base / "with.json", base / "with.md",
                    replay_wait_ms=120,
                )
            cmd = popen.call_args.args[0]
            self.assertIn("--replay-wait-ms", cmd)
            self.assertEqual(cmd[cmd.index("--replay-wait-ms") + 1], "120")

            with mock.patch.object(sweep.subprocess, "Popen", return_value=FakeProc()) as popen:
                sweep.run_framework(
                    Path("fw.py"), Path("tools.exe"), 41120, base,
                    base / "without.json", base / "without.md",
                )
            self.assertNotIn("--replay-wait-ms", popen.call_args.args[0])

            with mock.patch.object(sweep.subprocess, "Popen") as popen:
                with self.assertRaises(sweep.SweepError):
                    sweep.run_framework(
                        Path("fw.py"), Path("tools.exe"), 41120, base,
                        base / "bad.json", base / "bad.md",
                        replay_wait_ms=0,
                    )
                popen.assert_not_called()


class TaskRetryReplayWaitTests(unittest.TestCase):
    def _run_retry_fixture(self, *, retry_wait=275, initial_wait=110,
                           initial_explicit=True, task_retries=2,
                           omit_retry_wait=False):
        td = _tmpdir()
        self.addCleanup(td.cleanup)
        base = Path(td.name)
        source = make_source(base / "source")
        work = base / "work"
        work.mkdir()
        tasks_doc, compat_doc, ids = make_task_universe(910)
        plan = sweep.plan_shards(ids, 4)
        target = plan[1][0]
        docs = make_shard_docs(ids, 4)
        for row in docs[1]["results"]:
            if str(row["task_id"]) == target:
                row["status"] = "failed"
                row["errors"] = ["missing 10304 acknowledgment"]
        docs[1]["counts"] = {
            "failed": 1,
            "passed": len(docs[1]["results"]) - 1,
        }
        pin = {
            "commit": "a" * 40, "commit_short": "a" * 7,
            "source_clean": True, "dirty_source_paths": [],
            "server_path": "srv.exe", "server_sha256": "b" * 64,
            "tools_path": "tools.exe", "tools_sha256": "c" * 64,
            "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
            "freshness": {
                "server_stale": False, "tools_stale": False, "stale": False,
                "server_newest_source": None, "server_newest_source_mtime_ns": 0,
                "tools_newest_source": None, "tools_newest_source_mtime_ns": 0,
            },
        }
        ctx = {
            "source_data": source, "tasks_doc": tasks_doc, "compat_doc": compat_doc,
            "task_ids": ids, "pin": pin, "gate_port": 41120, "http_port": 8120,
            "warnings": [], "lock": None,
            "framework_path": str(base / "fw.py"),
            "compat_report_path": str(base / "compat.json"),
            "expected_task_count": 910,
        }
        args = SimpleNamespace(
            shard_count=4, parallel_shards=1, shard_retries=0,
            task_retries=task_retries,
            framework_timeout=45.0, time_budget=300.0, expected_task_count=910,
            server_exe="srv.exe", tools_exe="tools.exe", framework="fw.py",
            dataset_lock="", keep_stage_data=False, out_json="", out_md="",
            allow_stale_build=True, allow_dirty_source=True,
            replay_wait_ms=initial_wait,
            replay_wait_ms_explicit=initial_explicit,
        )
        if not omit_retry_wait:
            args.retry_replay_wait_ms = retry_wait
        calls = []
        retry_attempts = {}

        def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                               *, shard_index=0, shard_count=1, task=None, timeout=1800.0,
                               replay_wait_ms="__missing__"):
            calls.append({
                "task": task, "shard_index": shard_index,
                "replay_wait_ms": replay_wait_ms, "timeout": timeout,
            })
            if task is None:
                doc = json.loads(json.dumps(docs[shard_index]))
                out_path = Path(out_json)
                out_path.parent.mkdir(parents=True, exist_ok=True)
                out_path.write_text(json.dumps(doc), encoding="utf-8")
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": doc, "out_sha256": "a" * 64,
                }
            n = retry_attempts.get(task, 0)
            retry_attempts[task] = n + 1
            if n == 0:
                return {
                    "ok": False, "returncode": 1, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "retry transient",
                    "error": "retry transient failure",
                }
            row = {
                "task_id": task, "task_type": 1, "status": "passed",
                "verification_category": "natural_driver",
                "seeded_prerequisites": [], "errors": [],
            }
            return {
                "ok": True, "returncode": 0, "duration_seconds": 0.01,
                "stdout_tail": "", "stderr_tail": "",
                "out_json": str(out_json), "out_md": str(out_md),
                "doc": {"counts": {"passed": 1}, "results": [row]},
                "out_sha256": "b" * 64,
            }

        started, stopped = [], []

        def fake_start(self, server_exe, gate_port, http_port, timeout=20.0):
            started.append((self.name, str(self.data_dir)))
            self.proc = mock.Mock(pid=9996)
            self.ports = (gate_port, http_port)

        def fake_stop(self):
            rc = 0
            if self.proc is not None:
                stopped.append(self.name)
                self.proc = None
            return rc

        with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
             mock.patch.object(sweep, "_bind_probe", return_value=True), \
             mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
             mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
             mock.patch.object(sweep, "verify_merged_report", return_value={"task_count": 910}), \
             mock.patch.object(sweep, "verify_context_end"), \
             mock.patch.object(sweep.IsolatedStage, "start", fake_start), \
             mock.patch.object(sweep.IsolatedStage, "stop", fake_stop):
            rc = sweep.run_full(args, ctx, work)
        self.assertEqual(rc, 0)
        report = json.loads(
            (work / "quest-executable-results.json").read_text(encoding="utf-8")
        )
        raw_shard = json.loads(
            (work / "shards" / "shard-1.json").read_text(encoding="utf-8")
        )
        return report, calls, raw_shard, target, started, stopped

    def test_retry_uses_bounded_wait_and_retains_failed_evidence(self):
        report, calls, raw_shard, target, _started, _stopped = self._run_retry_fixture()
        self.assertEqual(report["counts"], {"passed": 910})
        final_row = next(r for r in report["results"] if str(r["task_id"]) == target)
        self.assertEqual(final_row["status"], "passed")

        shard_calls = [c for c in calls if c["task"] is None]
        retry_calls = [c for c in calls if c["task"] is not None]
        self.assertEqual(len(shard_calls), 4)
        self.assertTrue(all(c["replay_wait_ms"] == 110 for c in shard_calls))
        self.assertEqual(len(retry_calls), 2)
        self.assertTrue(all(c["replay_wait_ms"] == 275 for c in retry_calls))
        self.assertTrue(all(0 < c["timeout"] <= 45.0 for c in retry_calls))

        prov = report["provenance"]
        self.assertEqual(prov["replay_wait"]["default_ms"], 80)
        self.assertEqual(prov["replay_wait"]["initial_ms"], 110)
        self.assertTrue(prov["replay_wait"]["initial_forwarded"])
        self.assertEqual(prov["replay_wait"]["retry_ms"], 275)
        self.assertTrue(prov["replay_wait"]["retry_forwarded"])
        self.assertEqual(prov["retry_replay_wait_ms"], 275)

        # Both retry attempts are recorded; the failed attempt stays intact.
        self.assertEqual(len(prov["retry_attempts"]), 2)
        first, second = prov["retry_attempts"]
        self.assertFalse(first["ok"])
        self.assertEqual(first["error"], "retry transient failure")
        self.assertEqual(first["replay_wait_ms"], 275)
        self.assertEqual(first["replay_wait_source"], "retry-replay-wait-ms")
        self.assertTrue(second["ok"])
        self.assertEqual(second["status"], "passed")
        self.assertEqual(second["replay_wait_ms"], 275)
        self.assertEqual(second["replay_wait_source"], "retry-replay-wait-ms")

        # Override provenance records the wait and preserves the failed row.
        overrides = prov["override_attempts"]
        self.assertEqual(len(overrides), 1)
        ov = overrides[0]
        self.assertEqual(str(ov["task_id"]), target)
        self.assertEqual(ov["round"], 2)
        self.assertEqual(ov["replay_wait_ms"], 275)
        self.assertEqual(ov["replay_wait_source"], "retry-replay-wait-ms")
        self.assertEqual(ov["previous_row"]["status"], "failed")
        self.assertEqual(
            ov["previous_row"]["errors"], ["missing 10304 acknowledgment"]
        )
        self.assertEqual(ov["replacement_row"]["status"], "passed")
        self.assertEqual(ov["retry_attempt_index"], 1)
        self.assertEqual(ov["replacement_out_sha256"], "b" * 64)

        # Raw failed shard report on disk was never rewritten.
        raw_row = next(
            r for r in raw_shard["results"] if str(r["task_id"]) == target
        )
        self.assertEqual(raw_row["status"], "failed")
        self.assertEqual(raw_row["errors"], ["missing 10304 acknowledgment"])

    def test_retry_wait_defaults_to_350_when_not_configured(self):
        report, calls, _raw_shard, target, _started, _stopped = (
            self._run_retry_fixture(omit_retry_wait=True)
        )
        retry_calls = [c for c in calls if c["task"] is not None]
        self.assertEqual(len(retry_calls), 2)
        self.assertTrue(all(c["replay_wait_ms"] == 350 for c in retry_calls))
        prov = report["provenance"]
        self.assertEqual(prov["retry_replay_wait_ms"], 350)
        self.assertEqual(prov["replay_wait"]["retry_ms"], 350)
        self.assertEqual(
            prov["replay_wait"]["bounds_ms"],
            [sweep.MIN_REPLAY_WAIT_MS, sweep.MAX_REPLAY_WAIT_MS],
        )
        self.assertTrue(all(a["replay_wait_ms"] == 350 for a in prov["retry_attempts"]))


class PartialSmokeReportTests(unittest.TestCase):
    def _setup(self, scope_count=2):
        td = _tmpdir()
        base = Path(td.name)
        source = make_source(base / "source")
        prov = sweep.stage_isolated_data(source, base / "stage")
        tasks_doc, compat_doc, ids = make_task_universe(910)
        pin = {
            "commit": "a" * 40, "commit_short": "a" * 7,
            "source_clean": True, "dirty_source_paths": [],
            "server_path": "srv.exe", "server_sha256": "b" * 64,
            "tools_path": "tools.exe", "tools_sha256": "c" * 64,
            "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
            "freshness": {
                "server_stale": False, "tools_stale": False, "stale": False,
                "server_newest_source": None, "server_newest_source_mtime_ns": 0,
                "tools_newest_source": None, "tools_newest_source_mtime_ns": 0,
            },
        }
        scope = ids[:scope_count]
        rows_by_id = {tid: make_rows([tid])[tid] for tid in scope}
        report = sweep.build_smoke_report(
            pin=pin, provenance=prov, all_task_ids=ids, scope_ids=scope,
            rows_by_id=rows_by_id, validator={"ok": True},
            stage={"name": "stage-smoke"}, warnings=[],
        )
        return td, base, source, prov, tasks_doc, compat_doc, ids, pin, scope, rows_by_id, report

    def _verify(self, report, tasks_doc, compat_doc, prov, pin, scope):
        return sweep.verify_partial_report(
            report, tasks_doc, compat_doc, prov, pin, scope, 910,
            catalog_doc={}, npcs_doc={},
        )

    def test_partial_report_forwards_all_staged_audit_inputs(self):
        td, base, source, prov, tasks_doc, compat_doc, ids, pin, scope, rows, report = self._setup()
        try:
            unrun = [tid for tid in ids if tid not in set(scope)]
            dummy_audit = mock.Mock()
            dummy_audit.verify_report.return_value = {
                "total": len(scope),
                "categories": {"protocol_unknown_unverified": len(scope)},
                "integrity": {"ok": True, "errors": [], "warnings": []},
                "scope": {"declared": True, "valid": True, "problems": []},
                "unrun": {
                    "count": len(unrun),
                    "task_ids_digest": sweep.tasks_digest(unrun),
                },
            }
            docs = {
                key: {"marker": key} for _name, key in sweep.AUDIT_STAGED_DATASETS
            }
            with mock.patch.dict(sys.modules, {"quest_verification_audit": dummy_audit}):
                verification = sweep.verify_partial_report(
                    report, tasks_doc, compat_doc, prov, pin, scope, 910,
                    catalog_doc=docs["catalog_doc"],
                    npcs_doc=docs["npcs_doc"],
                    gameplay_doc=docs["gameplay_doc"],
                    progression_doc=docs["progression_doc"],
                )
            kwargs = dummy_audit.verify_report.call_args.kwargs
            for key in (
                "catalog_doc", "npcs_doc", "gameplay_doc", "progression_doc",
            ):
                self.assertEqual(kwargs[key], docs[key])
            self.assertTrue(verification["audit"]["ok"])
            self.assertEqual(verification["audit"]["unrun"]["count"], len(unrun))
        finally:
            td.cleanup()

    def test_partial_report_pins_scope_and_separates_unrun(self):
        td, base, source, prov, tasks_doc, compat_doc, ids, pin, scope, rows, report = self._setup()
        try:
            self.assertTrue(report["partial"])
            self.assertEqual(report["mode"], "smoke")
            self.assertIs(report["full_sweep"], False)
            self.assertEqual(report["scope"]["kind"], sweep.SMOKE_SCOPE_KIND)
            self.assertEqual(report["scope"]["task_ids"], sweep.canonical_task_keys(scope))
            self.assertEqual(report["scope"]["task_count"], len(scope))
            self.assertEqual(report["scope"]["task_ids_digest"], sweep.tasks_digest(scope))
            self.assertEqual(report["scope"]["universe_task_count"], 910)
            self.assertEqual(report["scope"]["universe_task_ids_digest"], sweep.tasks_digest(ids))
            expected_unrun = [tid for tid in ids if tid not in set(scope)]
            self.assertEqual(report["scope"]["unrun"]["count"], 910 - len(scope))
            self.assertEqual(report["scope"]["unrun"]["task_ids_digest"], sweep.tasks_digest(expected_unrun))
            self.assertEqual([r["task_id"] for r in report["results"]], sweep.canonical_task_keys(scope))
            self.assertEqual(report["counts"], {"passed": len(scope)})
            prov_block = report["provenance"]
            self.assertEqual(prov_block["build"], pin)
            self.assertEqual(prov_block["task_count"], 910)
            self.assertEqual(prov_block["task_ids_digest"], sweep.tasks_digest(ids))
            self.assertEqual(prov_block["dataset_set_sha256"], prov["dataset_set_sha256"])
            self.assertEqual(
                prov_block["datasets"],
                {k: v["sha256"] for k, v in prov["datasets"].items()},
            )
            verification = self._verify(report, tasks_doc, compat_doc, prov, pin, scope)
            self.assertEqual(verification["task_count"], len(scope))
            self.assertEqual(verification["unrun"]["count"], 910 - len(scope))
            self.assertTrue(verification["audit"]["ok"])
            self.assertEqual(verification["audit"]["total"], len(scope))
            self.assertEqual(sum(verification["audit"]["categories"].values()), len(scope))
            self.assertEqual(verification["audit"]["unrun"]["count"], 910 - len(scope))
            md = sweep.render_smoke_markdown(report)
            self.assertIn("not a full sweep", md)
            self.assertIn(f"Unrun tasks: {910 - len(scope)}", md)
            # Audit must not invent missing_result entries for the unrun tasks.
            self.assertNotIn("missing_result", verification["audit"].get("categories", {}))
        finally:
            td.cleanup()

    def test_partial_report_rejects_scope_and_hash_mismatches(self):
        td, base, source, prov, tasks_doc, compat_doc, ids, pin, scope, rows, report = self._setup()
        try:
            cases = []

            bad = json.loads(json.dumps(report))
            bad["scope"]["task_ids_digest"] = "0" * 64
            cases.append(("scope digest", bad))

            bad = json.loads(json.dumps(report))
            bad["scope"]["task_ids"] = sweep.canonical_task_keys(ids[:3])
            cases.append(("scope ids", bad))

            bad = json.loads(json.dumps(report))
            bad["scope"]["unrun"]["count"] = 1
            cases.append(("unrun count", bad))

            bad = json.loads(json.dumps(report))
            bad["scope"]["unrun"]["task_ids_digest"] = "1" * 64
            cases.append(("unrun digest", bad))

            bad = json.loads(json.dumps(report))
            bad["scope"]["universe_task_ids_digest"] = "2" * 64
            cases.append(("universe digest", bad))

            bad = json.loads(json.dumps(report))
            bad["results"].pop()
            bad["counts"] = {"passed": len(scope) - 1}
            cases.append(("missing scoped row", bad))

            bad = json.loads(json.dumps(report))
            extra = dict(bad["results"][0], task_id=ids[10])
            bad["results"].append(extra)
            bad["counts"] = {"passed": len(scope) + 1}
            cases.append(("extra row", bad))

            bad = json.loads(json.dumps(report))
            bad["provenance"]["build"]["server_sha256"] = "f" * 64
            cases.append(("server hash", bad))

            bad = json.loads(json.dumps(report))
            bad["provenance"]["build"]["commit"] = "f" * 40
            cases.append(("build commit", bad))

            bad = json.loads(json.dumps(report))
            bad["provenance"]["datasets"]["tasks.json"] = "f" * 64
            cases.append(("dataset hash", bad))

            bad = json.loads(json.dumps(report))
            bad["provenance"]["dataset_set_sha256"] = "f" * 64
            cases.append(("dataset set digest", bad))

            bad = json.loads(json.dumps(report))
            bad["provenance"]["task_ids_digest"] = "f" * 64
            cases.append(("provenance task digest", bad))

            bad = json.loads(json.dumps(report))
            bad["tested_commit"] = "0" * 40
            cases.append(("tested commit", bad))

            bad = json.loads(json.dumps(report))
            bad["counts"] = {"passed": 1}
            cases.append(("counts", bad))

            bad = json.loads(json.dumps(report))
            bad["partial"] = False
            cases.append(("not partial", bad))

            bad = json.loads(json.dumps(report))
            bad["mode"] = "full"
            cases.append(("full mode", bad))

            bad = json.loads(json.dumps(report))
            bad["full_sweep"] = True
            cases.append(("full flag", bad))

            for label, bad in cases:
                with self.subTest(case=label):
                    with self.assertRaises(sweep.SweepError):
                        self._verify(bad, tasks_doc, compat_doc, prov, pin, scope)
        finally:
            td.cleanup()

    def test_scope_block_rejects_bad_sets(self):
        ids = sweep.canonical_task_keys(["1", "2", "3"])
        with self.assertRaises(sweep.SweepError):
            sweep.build_scope_block([], ids)
        with self.assertRaises(sweep.SweepError):
            sweep.build_scope_block(["1", "1"], ids)
        with self.assertRaises(sweep.SweepError):
            sweep.build_scope_block(["9"], ids)

    def _run_smoke_fixture(self, framework_rows, expect_raise=False,
                           extra_args=None, capture_calls=None):
        td = _tmpdir()
        base = Path(td.name)
        source = make_source(base / "source")
        work = base / "work"
        work.mkdir()
        tasks_doc, compat_doc, ids = make_task_universe(910)
        scope = [ids[0], ids[5]]
        pin = {
            "commit": "a" * 40, "commit_short": "a" * 7,
            "source_clean": True, "dirty_source_paths": [],
            "server_path": "srv.exe", "server_sha256": "b" * 64,
            "tools_path": "tools.exe", "tools_sha256": "c" * 64,
            "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
            "freshness": {
                "server_stale": False, "tools_stale": False, "stale": False,
                "server_newest_source": None, "server_newest_source_mtime_ns": 0,
                "tools_newest_source": None, "tools_newest_source_mtime_ns": 0,
            },
        }
        ctx = {
            "source_data": source, "tasks_doc": tasks_doc, "compat_doc": compat_doc,
            "task_ids": ids, "pin": pin, "gate_port": 41120, "http_port": 8120,
            "warnings": [], "lock": None,
            "framework_path": str(base / "fw.py"),
            "compat_report_path": str(base / "compat.json"),
            "expected_task_count": 910,
        }
        args = SimpleNamespace(
            smoke_tasks=",".join(scope), server_exe="srv.exe", tools_exe="tools.exe",
            framework="fw.py", framework_timeout=60.0, keep_stage_data=False,
            replay_wait_ms=sweep.DEFAULT_REPLAY_WAIT_MS,
            replay_wait_ms_explicit=False,
            retry_replay_wait_ms=sweep.DEFAULT_RETRY_REPLAY_WAIT_MS,
        )
        for key, value in (extra_args or {}).items():
            setattr(args, key, value)
        started, stopped = [], []

        def fake_start(self, server_exe, gate_port, http_port, timeout=20.0):
            started.append(self.name)
            self.proc = mock.Mock(pid=9997)
            self.ports = (gate_port, http_port)

        def fake_stop(self):
            rc = 0
            if self.proc is not None:
                stopped.append(self.name)
                self.proc = None
            return rc

        def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                               *, shard_index=0, shard_count=1, task=None, timeout=1800.0,
                               replay_wait_ms="__missing__"):
            if capture_calls is not None:
                capture_calls.append({
                    "task": task, "port": port,
                    "replay_wait_ms": replay_wait_ms,
                    "timeout": timeout,
                })
            row = framework_rows(task)
            if row is None:
                return {
                    "ok": False, "returncode": 1, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "boom", "error": "framework failed",
                }
            return {
                "ok": True, "returncode": 0, "duration_seconds": 0.01,
                "stdout_tail": "", "stderr_tail": "",
                "out_json": str(out_json), "out_md": str(out_md),
                "doc": {"counts": {row["status"]: 1}, "results": [row]},
                "out_sha256": "a" * 64,
            }

        try:
            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 mock.patch.object(sweep, "verify_context_end"), \
                 mock.patch.object(sweep.IsolatedStage, "start", fake_start), \
                 mock.patch.object(sweep.IsolatedStage, "stop", fake_stop):
                if expect_raise:
                    with self.assertRaises(sweep.SweepError):
                        sweep.run_smoke(args, ctx, work)
                else:
                    rc = sweep.run_smoke(args, ctx, work)
                    self.assertEqual(rc, 0)
            report = json.loads((work / "smoke-report.json").read_text(encoding="utf-8"))
            summary = json.loads((work / "smoke-summary.json").read_text(encoding="utf-8"))
            summary["_staged_tasks_sha256"] = json.loads(
                (work / "stage-smoke.provenance.json").read_text(encoding="utf-8")
            )["datasets"]["tasks.json"]["sha256"]
            self.assertTrue(report["partial"])
            self.assertEqual(report["scope"]["task_ids"], sweep.canonical_task_keys(scope))
            self.assertEqual(summary["smoke_report"], str((work / "smoke-report.json").resolve()))
            self.assertTrue((work / "smoke-report.md").is_file())
            self.assertEqual(started, ["stage-smoke"])
            self.assertEqual(stopped, ["stage-smoke"])
            return report, summary
        finally:
            td.cleanup()

    def test_run_smoke_emits_auditable_partial_report_with_actual_rows(self):
        def rows(tid):
            return {
                "task_id": tid, "task_type": 1, "status": "passed",
                "verification_category": "natural_driver",
                "seeded_prerequisites": [], "errors": [],
            }
        report, summary = self._run_smoke_fixture(rows)
        self.assertEqual(report["scope"]["task_count"], 2)
        self.assertEqual(report["scope"]["unrun"]["count"], 908)
        self.assertEqual(report["counts"], {"passed": 2})
        self.assertEqual(
            [r["task_id"] for r in report["results"]],
            sweep.canonical_task_keys([r["task_id"] for r in report["results"]]),
        )
        self.assertEqual(report["provenance"]["build"]["commit"], "a" * 40)
        self.assertEqual(report["provenance"]["datasets"]["tasks.json"],
                         summary["_staged_tasks_sha256"])
        self.assertTrue(report["provenance"]["partial"])

    def test_run_smoke_failure_rows_stay_tested_not_unrun(self):
        def rows(tid):
            return {
                "task_id": tid, "task_type": 1, "status": "failed",
                "errors": ["scripted failure"],
            }
        report, summary = self._run_smoke_fixture(rows, expect_raise=True)
        self.assertEqual(report["counts"], {"failed": 2})
        self.assertEqual(report["scope"]["unrun"]["count"], 908)
        self.assertEqual(len(report["results"]), 2)
        self.assertFalse(summary["smoke_ok"])

    def test_run_smoke_hard_framework_failure_is_error_not_unrun(self):
        def rows(tid):
            return None
        report, summary = self._run_smoke_fixture(rows, expect_raise=True)
        self.assertEqual(report["counts"], {"error": 2})
        self.assertEqual(report["scope"]["unrun"]["count"], 908)
        for row in report["results"]:
            self.assertTrue(row.get("runner_error"))
            self.assertEqual(row["status"], "error")
        self.assertFalse(summary["smoke_ok"])

    def test_run_smoke_explicit_replay_wait_affects_requested_tasks(self):
        def rows(tid):
            return {
                "task_id": tid, "task_type": 1, "status": "passed",
                "verification_category": "natural_driver",
                "seeded_prerequisites": [], "errors": [],
            }
        calls = []
        report, summary = self._run_smoke_fixture(
            rows,
            extra_args={"replay_wait_ms": 130, "replay_wait_ms_explicit": True},
            capture_calls=calls,
        )
        self.assertEqual([c["replay_wait_ms"] for c in calls], [130, 130])
        self.assertEqual({c["task"] for c in calls}, set(report["scope"]["task_ids"]))
        self.assertEqual(report["provenance"]["replay_wait"]["initial_ms"], 130)
        self.assertTrue(report["provenance"]["replay_wait"]["initial_forwarded"])
        self.assertEqual(summary["replay_wait"]["initial_ms"], 130)
        self.assertTrue(all(t["replay_wait_ms"] == 130 for t in summary["tasks"]))

    def test_run_smoke_default_replay_wait_omits_framework_flag(self):
        def rows(tid):
            return {
                "task_id": tid, "task_type": 1, "status": "passed",
                "verification_category": "natural_driver",
                "seeded_prerequisites": [], "errors": [],
            }
        calls = []
        report, summary = self._run_smoke_fixture(rows, capture_calls=calls)
        self.assertEqual([c["replay_wait_ms"] for c in calls], ["__missing__", "__missing__"])
        self.assertEqual(
            report["provenance"]["replay_wait"]["initial_ms"],
            sweep.DEFAULT_REPLAY_WAIT_MS,
        )
        self.assertFalse(report["provenance"]["replay_wait"]["initial_forwarded"])
        self.assertTrue(all(t["replay_wait_ms"] is None for t in summary["tasks"]))

    def test_run_smoke_feeds_staged_docs_not_live_source(self):
        with _tmpdir() as td:
            base = Path(td)
            source = make_source(base / "source")
            staged_docs = make_audit_docs("staged")
            live_docs = make_audit_docs("live-source")
            for name, doc in staged_docs.items():
                (source / name).write_text(json.dumps(doc), encoding="utf-8")
            work = base / "work"
            work.mkdir()
            tasks_doc, compat_doc, ids = make_task_universe(910)
            scope = [ids[0], ids[5]]
            pin = {
                "commit": "a" * 40, "commit_short": "a" * 7,
                "source_clean": True, "dirty_source_paths": [],
                "server_path": "srv.exe", "server_sha256": "b" * 64,
                "tools_path": "tools.exe", "tools_sha256": "c" * 64,
                "framework_sha256": "d" * 64, "compat_report_sha256": "e" * 64,
                "freshness": {
                    "server_stale": False, "tools_stale": False, "stale": False,
                    "server_newest_source": None, "server_newest_source_mtime_ns": 0,
                    "tools_newest_source": None, "tools_newest_source_mtime_ns": 0,
                },
            }
            ctx = {
                "source_data": source, "tasks_doc": tasks_doc, "compat_doc": compat_doc,
                "task_ids": ids, "pin": pin, "gate_port": 41120, "http_port": 8120,
                "warnings": [], "lock": None,
                "framework_path": str(base / "fw.py"),
                "compat_report_path": str(base / "compat.json"),
                "expected_task_count": 910,
            }
            args = SimpleNamespace(
                smoke_tasks=",".join(scope), server_exe="srv.exe", tools_exe="tools.exe",
                framework="fw.py", framework_timeout=60.0, keep_stage_data=False,
            )
            captured = {}

            def fake_verify_partial(report, tasks, compat, prov, pin, scope_ids,
                                    expected, **kw):
                captured.update(kw)
                return {
                    "task_count": len(scope_ids),
                    "counts": {},
                    "audit": {"ok": True},
                }

            def mutate_source_after_source_check(stage_data):
                # Runs after the source check but before frozen audit loading.
                for name, doc in live_docs.items():
                    (source / name).write_text(json.dumps(doc), encoding="utf-8")
                return {"unexpected": [], "logs_dir_present": False}

            def fake_start(self, server_exe, gate_port, http_port, timeout=20.0):
                self.proc = mock.Mock(pid=9997)
                self.ports = (gate_port, http_port)

            def fake_stop(self):
                rc = 0
                if self.proc is not None:
                    self.proc = None
                return rc

            def fake_run_framework(framework, tools_exe, port, data_dir, out_json, out_md,
                                   *, shard_index=0, shard_count=1, task=None, timeout=1800.0):
                row = {
                    "task_id": task, "task_type": 1, "status": "passed",
                    "verification_category": "natural_driver",
                    "seeded_prerequisites": [], "errors": [],
                }
                return {
                    "ok": True, "returncode": 0, "duration_seconds": 0.01,
                    "stdout_tail": "", "stderr_tail": "",
                    "out_json": str(out_json), "out_md": str(out_md),
                    "doc": {"counts": {"passed": 1}, "results": [row]},
                    "out_sha256": "a" * 64,
                }

            with mock.patch.object(sweep, "netstat_listeners", return_value={}), \
                 mock.patch.object(sweep, "_bind_probe", return_value=True), \
                 mock.patch.object(sweep, "run_validator", return_value={"ok": True}), \
                 mock.patch.object(sweep, "run_framework", side_effect=fake_run_framework), \
                 mock.patch.object(sweep, "verify_context_end"), \
                 mock.patch.object(
                     sweep, "check_stage_residue",
                     side_effect=mutate_source_after_source_check,
                 ), \
                 mock.patch.object(
                     sweep, "verify_partial_report", side_effect=fake_verify_partial,
                 ), \
                 mock.patch.object(sweep.IsolatedStage, "start", fake_start), \
                 mock.patch.object(sweep.IsolatedStage, "stop", fake_stop):
                rc = sweep.run_smoke(args, ctx, work)
            self.assertEqual(rc, 0)
            for name, key in sweep.AUDIT_STAGED_DATASETS:
                self.assertEqual(captured[key], staged_docs[name])
                self.assertNotEqual(captured[key], live_docs[name])


if __name__ == "__main__":
    unittest.main(verbosity=2)

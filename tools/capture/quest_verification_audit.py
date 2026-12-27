#!/usr/bin/env python3
"""Standalone quest verification / fixture audit utility.

This tool verifies the executable quest report produced by
``tools/capture/quest_progression_framework.py`` without importing or editing
the driver (which imports server/protocol test helpers).  It has two jobs:

1. ``--fixture-audit`` prints the exact state writes performed by the
   framework's ``seed()`` path (reviewed at ``9b2cdc1``), separated into
   baseline defaults, action-derived fixtures, and optional fallbacks.  Type41
   reply and type50 read waits are driven with real 23005/23003 requests and
   are never seeded into ``letters_replied``.
2. Default mode verifies a results report and accounts for every quest in
   exactly one of five categories:

   ``real_client_verified``
       A separate real-client ledger names the quest as verified and supplies
       an evidence reference.  This is never inferred from protocol results.
   ``evidence_blocked``
       The report blocked the quest (not_eligible / not_drivable) on a
       documented evidence-gated mechanism or the multi-ending case-back
       blocker.  The per-quest ``disposition`` is ``evidence_blocker``.
   ``protocol_natural_pass``
       Report status is passed, provenance metadata is complete, the report
       declares a natural driver with no declared prerequisites, and there are
       no completion-affecting fixture writes.  For new-driver rows this is
       established from complete, coherent observed runtime provenance
       (``fixture_writes`` + ``fixture_provenance``) that is immutably tied to
       the report's pinned build/inputs (matching commit, clean/fresh build,
       binary/framework/compat hashes, dataset digests, task count/digest).
       For the explicitly verified ordered world-time task (``31081``), a
       natural claim additionally requires observed ``world_time_driver =
       ordered_20012`` provenance whose target/step/action/clock/reconnect
       evidence matches the authored type26 wait and whose baseline records
       the absent-world-time seed marker; missing or tampered ordered evidence
       stays unknown.  Legacy rows lacking runtime provenance still use the
       static seed audit and require the report's ``tested_commit`` to match
       the reviewed fixture-model commit.  The legacy static model keeps the
       historical ``pre_seeded_world_time_type26`` write; ordered mode is
       never applied retroactively to ``9b2cdc1``/``de48504`` rows.  Baseline
       harness setup and setup-only fixtures (side task activation, map
       position) are still reported separately.
       For the explicitly verified ordered item hand-in task (``31015``), a
       natural claim additionally requires observed
       ``item_handin_driver = ordered_type1_type2`` provenance whose
       cost/grant/step/spend evidence matches the authored type1 reward grants
       and type2 hand-in action, whose baseline records the absent-inventory
       ``inventory_handin_seed`` marker, and whose pinned inputs include
       ``progression.json``; missing or tampered evidence stays unknown.
   ``protocol_fixture_assisted``
       Passed with explicit fixture provenance (declared seeded prerequisites,
       ``fixture_assisted: true``, or a non-empty ``completion_fixtures`` list),
       OR the report claims natural but the independent fixture audit finds
       completion-affecting fixture writes on a matching commit basis.  The
       result is a protocol-level pass with fixture state, not a natural
       progression pass.  A row that claims ordered ``20012`` mode while also
       declaring completion fixtures is contradictory and stays unknown.
   ``protocol_unknown_unverified``
       Anything that cannot be counted as a verified protocol pass: incomplete
       provenance metadata (kept unknown, never upgraded to natural), incomplete
       or incoherent runtime fixture metadata, observed runtime provenance not
       tied to a complete immutable build/input pin, missing/tampered ordered
       world-time evidence (target, step, action, clock, reconnect, baseline
       seed marker or fixture contradiction), a natural claim whose static
       audit basis is unproven (report ``tested_commit`` missing or different
       from the fixture-model commit without runtime provenance; findings
       recorded as ``disposition: inferred``), unknown
       verification_category, failed/error results, driver-gap /
       missing-implementation not_drivable, missing results, or real-client
       failures.

Provenance and disposition rules
--------------------------------
Two evidence paths are kept distinct:

* Observed runtime provenance (new driver rows with ``fixture_writes`` and
  ``fixture_provenance``).  The audit requires structural completeness and
  coherence between row fields, provenance fields, write list, derived fixture
  kinds and baseline defaults; a natural claim must also agree with the
  independent static seed audit of the task inputs and match its task identity.
  It is only certified when the report carries a complete immutable build/input
  pin: ``provenance.schema_version``/``runner``, ``build.commit`` matching
  ``tested_commit``, ``source_clean`` with no dirty paths, ``freshness.stale``
  false, server/tools/framework/compat SHA-256 hashes, a ``datasets`` mapping
  with valid digests whose ``dataset_set_sha256`` recomputes, and
  ``task_count``/``task_ids_digest`` matching ``tasks.json``.  Such rows are
  recorded with observed dispositions (``observed_natural``), never as
  ``inferred``.  A null baseline ``start_task`` is accepted only for the
  documented ``main_task_as_side`` setup state: ``task_as_side`` true, a
  matching setup-only ``main_task_as_side`` write for the row task, the task
  id in ``side_tasks_activated``, and a static audit that derives
  ``main_as_side``.  Any other null/invalid start_task stays incomplete
  provenance.
* Static seed audit (legacy rows without runtime provenance).  It replicates
  the framework seed path at ``FIXTURE_MODEL_COMMIT``.  Static audit of current
  code cannot prove actual writes performed by a different historical
  ``tested_commit``.  When the report commit differs or is missing, audit
  findings are recorded as inferred only (per-quest ``disposition ==
  "inferred"`` and, when present, ``inferred_completion_fixture_kinds``) and
  the quest stays in ``protocol_unknown_unverified``.  The historical static
  model keeps the legacy ``pre_seeded_world_time_type26`` seed write; the
  ordered ``20012`` world-time mode is only mirrored for runtime rows whose
  task is in the explicit verified allowlist (``ORDERED_WORLD_TIME_TASKS``,
  currently only task ``31081``) and whose authored shape passes the same
  planning rules as the driver.  Historical ``9b2cdc1``/``de48504`` sweep
  categories therefore do not change.
* Static item hand-in audit mirrors ``plan_item_handin_events`` only for the
  explicit verified allowlist (``ORDERED_ITEM_HANDIN_TASKS``, currently only
  task ``31015``) and only when the runtime row carries the baseline
  ``inventory_handin_seed`` absent marker; when that marker is absent the
  legacy ``pre_seeded_inventory_type2_3`` category is preserved.  Validated
  ordered evidence covers real earlier type1 grant acks/frames (10303/10304,
  10212 reason-10 bag grant, 10217 source-10 award), the type2 hand-in ack and
  10212 reason-31 zero-count spend frames, 10302 step advance, persisted empty
  cost bag, row-level reconnect flags, and progression.json in the pinned
  report dataset mapping.

Explicit fixture declarations from the report are honored regardless of commit
basis because they are report-provided provenance, not an audit inference.
Passed rows missing required provenance metadata (``verification_category`` or
``seeded_prerequisites``) stay unknown.

Provisional compatibility metadata (``provisional_compatibility`` on result
rows, including chain rows that report another task's provisional behavior) is
surfaced in the report's ``provisional_compatibility``/``provisional_tasks``
sections and warnings.  It is informational only and never upgrades a quest to
natural, fixture-free, or real-client verified conformance.  Setup-only runtime
writes remain separate from completion-affecting writes in every category.

Blocked rows carry an explicit ``disposition``.  ``evidence_blocker`` is used
only when the reported blocker matches the evidence-gated mechanism allowlist
(``EVIDENCE_GATED_TARGET_TYPES``) or the documented case-back conflict;
otherwise the disposition is ``missing_implementation`` (driver/scanner gap),
``mixed_evidence_and_implementation``, or ``unknown_blocker``, and the category
is ``protocol_unknown_unverified``.  A bare ``not_eligible_for_client_driver``
status is never treated as evidence-blocked by default.

Driver result schema contract (the driver is not imported)
----------------------------------------------------------
Top level: ``generated``, ``tested_commit``, optional ``partial``, ``counts``,
``results``, plus the sweep runner's ``provenance`` block (``schema_version``,
``runner``, ``build`` pin, ``datasets``, ``dataset_set_sha256``, ``task_count``,
``task_ids_digest``) for observed runtime recognition. A partial report may
also carry a ``scope`` object (``kind``, ``task_ids``, ``task_count``,
``task_ids_digest``, ``universe_task_count``, ``universe_task_ids_digest``,
``unrun: {count, task_ids_digest}``): when present and valid, only the named
scope rows are accounted in the five categories, ``result`` rows must cover
that scope exactly, and the unrun complement is reported separately (never as
``missing_result`` or ``protocol_unknown_unverified``). Reports without a
``scope`` keep the legacy partial behavior.
Passed rows: ``task_id``, ``task_type``, ``status="passed"``,
``verification_category`` (string; natural_driver / seeded_prerequisite / ...),
``seeded_prerequisites`` (list, required; non-empty means fixture-assisted),
optional ``fixture_assisted`` (bool; true means fixture-assisted), optional
``completion_fixture_kinds`` or ``completion_fixtures`` (list of
completion-affecting fixture kind strings; aliases accepted:
``completion_affecting_fixtures``, ``fixture_kinds``, ``seeded_fixtures``,
``seeded_fixture_kinds``), optional structured ``fixture_writes`` entries
(``kind``, ``completion_affecting`` bool, ``detail`` object, ``action_id``,
``file``), optional ``fixture_provenance`` object (``schema_version`` 1,
``account``, ``isolation``, ``baseline_defaults``, ``fixture_writes``,
``completion_fixture_kinds``, ``setup_fixture_kinds``, ``completion_affecting``,
``setup_only``, ``warnings``), optional ``setup_fixture_kinds`` (recorded
separately, never completion-affecting), optional ``letter_waits`` list
(informational observed 23005/23003 wait plans; the audit re-derives plans
from gameplay.json rather than trusting the row), optional
``provisional_compatibility`` list (informational only), plus ``finish`` /
``persisted_finish`` / ``errors``.

Ordered world-time rows (verified task ``31081`` only): the driver emits
``world_time_driver = "ordered_20012"`` (or ``"legacy_seed_fallback"`` when
the shape is not eligible, with ``world_time_fallback_reason``), and
``world_time_waits`` containing one evidence object per driven wait:
``action_id``, ``owner``, ``role``, ``target_minute``, ``request_cmd`` (20012),
``wait_step_id``, ``wait_step_idx``, ``next_step_id``, ``reply_20013``,
``slip_echo``, ``reply_20013_before_10302``, ``wait_action_progress_1``,
``row_task_updates``, ``row_task_update_actions``, ``step_advanced_in_row``,
``persisted_finished``, ``persisted_step_idx`` (and ``persisted_task_id`` for
main tasks), ``persisted_past_wait``, ``persisted_clock``,
``persisted_clock_exact``, ``persisted_clock_forward_delta``,
``persisted_clock_anchor``, ``reconnect_checked``,
``reconnect_state_unchanged``, ``reconnect_clock``,
``reconnect_clock_forward_delta``, ``reconnect_clock_safe``.  The audit
re-derives the expected action/owner/role/target/step from ``tasks.json`` and
requires: exact wait identity and step position, request 20012, integer target
matching ``server_param1 % 1440`` (1..1439), slip echo == target with 20013
before 10302, wait action progress 1 on the authored wait step, step advance,
persisted past wait, persisted clock % 1440 == target with anchor and no
lock, reconnect checked with unchanged state and clock forward delta <= 30
minutes, plus row-level ``finish``/``persisted_finish``/``reconnect_checked``/
``reconnect_unchanged`` true and ``reconnect_duplicate_finish`` false.  Its
``fixture_provenance.baseline_defaults`` must carry the exact
``world_time_seed = "absent (server default 401); ordered real 20012 events"``
marker and must not carry ``world_time_default`` or any
``pre_seeded_world_time_type26`` write.  The report-level pinned build/input
provenance is required before any observed natural certification.  Missing,
mismatched, or tampered ordered evidence keeps the row in
``protocol_unknown_unverified`` (``ordered_world_time_evidence_missing`` /
``ordered_world_time_evidence_invalid`` / contradictory fixture declarations
as ``ordered_world_time_provenance_conflict``); every non-31081 type26 task or
fallback shape keeps the legacy seeded fixture model.  Report entries for
these tasks carry a ``world_time_provenance`` object with expected mode/waits,
reported driver/waits, problems and verification status.

Ordered item hand-in rows (verified task ``31015`` only): the driver emits
``item_handin_driver = "ordered_type1_type2"`` (or ``"legacy_seed_fallback"``
with ``item_handin_fallback_reason``), ``item_handin_waits`` with
one evidence object per driven type2 hand-in: ``action_id``, ``owner``,
``role``, ``request_cmd`` (10303), ``cost`` (``[[item_id,count],...]``),
``wait_step_id``, ``wait_step_idx``, ``next_step_id``, ``grant_events``
(each: ``action_id``, ``items``, ``step_id``, ``step_idx``, ``ack_10304``,
``ack_result`` (0), ``ack_progress`` (>=1), ``bag_change_10212``,
``award_10217``), ``seeded_cost_items`` (must be empty),
``cost_items_pre_seeded`` (must be false), ``ack_10304``, ``ack_result`` (0),
``ack_progress`` (>=1), ``spend_frame_10212``, ``spend_observed``
(``[[item_id,0],...]`` zero-count reason-31 spend frames),
``row_task_updates``, ``row_task_update_actions``, ``step_advanced_in_row``,
``persisted_finished``, ``persisted_past_wait``, ``persisted_cost_items``,
``persisted_cost_items_zero``, ``persisted_step_idx`` (and
``persisted_task_id`` for main tasks).  The audit re-derives expected
action/owner/cost/grants/step positions from ``tasks.json`` and
``progression.json`` item ``use_type``, requires row-level ``finish`` /
``persisted_finish`` / ``reconnect_checked`` / ``reconnect_unchanged`` true
and ``reconnect_duplicate_finish`` false, baseline ``inventory_handin_seed =
"absent (items_default []); ordered real type1 grants and type2 hand-in
events"`` and no ``pre_seeded_inventory_type2_3`` write, plus the
``progression.json`` dataset in the pinned report inputs.  Missing or
tampered evidence keeps the row in ``protocol_unknown_unverified``
(``ordered_item_handin_evidence_missing`` /
``ordered_item_handin_evidence_invalid`` / contradictory declarations as
``ordered_item_handin_provenance_conflict``); legacy rows (marker absent)
keep the seeded fixture and historical categories.  Report entries for
these tasks carry an ``item_handin_provenance`` object with expected
mode/events, reported driver/events, problems and verification status.
Blocked rows: ``task_id``, ``status`` (``not_eligible_for_client_driver`` or
``not_drivable``), ``reason``.

The five counts sum to the number of quests in the accounting universe
(report results plus compatibility-report quests, deduplicated).  The tool also
checks duplicate ids, missing results, and declared-vs-actual status counts.

Re-auditing saved reports: run

  python tools/capture/quest_verification_audit.py \\
      --results <saved-results.json> --compat <compat.json> \\
      --tasks <staged>/tasks.json --case-catalog <staged>/case_catalog.json \\
      --npcs <staged>/npcs.json --gameplay <staged>/gameplay.json \\
      --progression <staged>/progression.json \\
      --json-out <audit.json> --md-out <audit.md>

Pass the same staged data files the pinned sweep used, especially
``gameplay.json`` (p_letters / p_letter_replycontent), so type41/50 letter-wait
derivability and seed writes are independently re-checked against the authored
tables.  Passed rows whose letter wait cannot be re-derived from the supplied
tables stay unknown instead of being upgraded to natural.  The same CLI accepts
a partial smoke report (``partial: true`` plus a validated ``scope``): only the
declared scope is accounted in the five categories and the unrun complement is
reported separately.

Real-client ledger schema (all optional):
  {"schema_version": 1, "source": "...", "quests": [
      {"task_id": "11002", "status": "verified",
       "evidence": "docs/... or capture reference", "verified_at": "..."}
  ]}
A bare list or a mapping {task_id: {...}} is also accepted.  An entry only
counts as real_client_verified when status is verified/passed AND a non-empty
evidence/source/capture reference is present; incomplete entries stay
unverified and are reported as warnings.
"""
from __future__ import annotations

import argparse
import collections
import hashlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEFAULT_RESULTS = ROOT / "docs/reports/quest-executable-results.json"
DEFAULT_COMPAT = ROOT / "docs/reports/quest-compatibility-report.json"
DEFAULT_TASKS = ROOT / "data/tasks.json"
DEFAULT_CATALOG = ROOT / "data/case_catalog.json"
DEFAULT_NPCS = ROOT / "data/npcs.json"
DEFAULT_GAMEPLAY = ROOT / "data/gameplay.json"
DEFAULT_PROGRESSION = ROOT / "data/progression.json"

SCHEMA_VERSION = 2
RUNTIME_PROVENANCE_SCHEMA_VERSION = 1

CATEGORY_ORDER = [
    "real_client_verified",
    "evidence_blocked",
    "protocol_natural_pass",
    "protocol_fixture_assisted",
    "protocol_unknown_unverified",
]

CATEGORY_DEFINITIONS = {
    "real_client_verified": "Explicit real-client ledger entry with evidence reference.",
    "evidence_blocked": "Blocked on documented evidence-gated mechanism (not protocol-tested); explicit evidence_blocker disposition.",
    "protocol_natural_pass": "Protocol pass with no completion-affecting fixture writes: complete, coherent observed runtime provenance immutably associated with the pinned build/inputs, or (for legacy rows) matching-commit static seed audit. Setup-only fixtures are reported separately.",
    "protocol_fixture_assisted": "Protocol pass with explicit, observed runtime, or audited completion-affecting fixture provenance; not natural progression.",
    "protocol_unknown_unverified": "Incomplete/incoherent metadata, unproven audit basis, runtime provenance not tied to a pinned build/inputs, unknown/failed/missing-implementation/missing result, or real-client failure; never counted natural.",
}

# Mirrors quest_progression_framework.py constants (driver file is not imported).
DRIVER_TYPES = {0, 1, 2, 3, 6, 7, 8, 15, 17, 18, 20, 26, 28, 31, 34, 35, 36, 41, 50, 52, 54}
MAP_TYPES = {4, 44, 46}
LETTER_WAIT_TYPES = {41, 50}
# Activating an authored Event=3 trigger task manufactures the letter-delivery
# prerequisite; it is always completion-affecting (never setup-only/natural).
EVENT3_TRIGGER_FIXTURE_KIND = "pre_activated_event3_trigger_task"
# Explicit proved mapping (owner task id, letter id) -> trigger task id.
# Mirrors the driver: only the exact proved 21001/31150092/11010 relation may
# activate a trigger automatically; multiple playable candidates defer.
PROVED_EVENT3_TRIGGER_FIXTURES = {
    ("21001", 31150092): "11010",
}
# Ordered world-time driver (mirrors quest_progression_framework.py).  Only the
# explicitly end-to-end verified quest 31081 retires the seeded world_time
# fixture; every other type26 shape keeps the legacy pre_seeded_world_time_type26
# path.  The historical static model (9b2cdc1/de48504) never enables this mode.
ORDERED_WORLD_TIME_TASKS = frozenset({"31081"})
WORLD_TIME_DRIVER_ORDERED = "ordered_20012"
WORLD_TIME_DRIVER_LEGACY = "legacy_seed_fallback"
WORLD_TIME_REQUEST_CMD = 20012
WORLD_TIME_REPLY_CMD = 20013
WORLD_TIME_SEED_ABSENT_MARKER = (
    "absent (server default 401); ordered real 20012 events"
)
WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES = 30
# Ordered item hand-in driver (mirrors quest_progression_framework.py).  Only
# the explicitly end-to-end verified quest 31015 retires the seeded inventory
# fixture; every other type2/3 shape keeps the legacy
# pre_seeded_inventory_type2_3 path.  The historical static model
# (9b2cdc1/de48504) never enables this mode, so historical categories do not
# change when the baseline inventory_handin_seed marker is absent.
ORDERED_ITEM_HANDIN_TASKS = frozenset({"31015"})
ITEM_HANDIN_DRIVER_ORDERED = "ordered_type1_type2"
ITEM_HANDIN_DRIVER_LEGACY = "legacy_seed_fallback"
ITEM_HANDIN_REQUEST_CMD = 10303
ITEM_HANDIN_SEED_ABSENT_MARKER = (
    "absent (items_default []); ordered real type1 grants and type2 hand-in events"
)
AUTO_WAIT_TYPES = {3, 6, 18, 20, 41, 50, 52, 54}
SIDE_AUTO_TYPES = {3, 6, 18, 20, 31, 36, 41, 44, 50, 52, 54}
NATURAL_CATEGORIES = {"natural_driver", "natural", "natural_sequential", "sequential_natural"}
FIXTURE_CATEGORIES = {"seeded_prerequisite", "seeded_fixture", "fixture_assisted"}

# Explicit allowlist of target types whose unsupported/blocked status is due to
# missing game evidence (evidence-gated mechanism), not missing driver code.
# Types outside this set must never be labeled evidence_blocked by default.
EVIDENCE_GATED_TARGET_TYPES = {17, 23, 27, 33, 37, 41, 43, 47, 48, 49, 50, 51, 54}

# Row fields that explicitly declare completion-affecting fixture usage.
EXPLICIT_COMPLETION_FIXTURE_FIELDS = (
    "completion_fixture_kinds",
    "completion_fixtures",
    "completion_affecting_fixtures",
    "fixture_kinds",
    "seeded_fixtures",
    "seeded_fixture_kinds",
)

PROVISIONAL_TASKS = {
    "11002": "step-entry scripted character unlock is provisional compatibility behavior; official tutorial gacha not conformance-verified",
}

# Fixture kinds produced by the seed-path replication.
COMPLETION_FIXTURE_KINDS = {
    "pre_seeded_completed_task_type54",
    "pre_owned_clue_type17",
    "pre_finished_case_stage_type18",
    "pre_finished_case_stage_type36",
    "pre_current_case_stage_type34",
    "auto_granted_stage_clue_type34",
    "pre_seeded_inventory_type2_3",
    "pre_seeded_team_level_type6",
    "pre_seeded_shop_purchase_type52",
    "pre_seeded_world_time_type26",
    "pre_activated_event3_trigger_task",
}
SETUP_FIXTURE_KINDS = {
    "map_position_override_type31",
    "active_side_task_activation",
    "main_task_as_side",
}

# Static inventory of the framework seed path (quest_progression_framework.py
# reviewed at 9b2cdc1; relative to 772ec2a the driver removed the type41
# pre_seeded_letter_reply_type41 seed write and added real 23005/23003 letter
# reply/read wait driving via plan_letter_waits, plus runtime fixture provenance).
FRAMEWORK_FIXTURE_AUDIT = {
    "framework": "tools/capture/quest_progression_framework.py",
    "reviewed_baseline": "9b2cdc1",
    "isolation": {
        "account": "fresh per-task account qaud<stamp><pid%100000><idx>; cleanup_account called before seed and in finally",
        "files_overwritten": [
            "data/progress_{acct}.json (seed line 304)",
            "data/prog_{acct}.json (seed line 316)",
        ],
        "merge_behavior": "state files are replaced, not merged with prior account state",
    },
    "baseline_defaults": {
        "progress_file": [
            "role_id = base.role_id_for(acct)",
            "gender = 1; role_name = 'Tester'; second_role_name = 'Partner'; named = True",
            "map_id = 101001001001 unless a type31 seed override applies",
            "task = {task_id, task_type, step_idx: 0, progress: [], finished: []} (null when main_as_side)",
            "items = [] unless types 2/3 seed inventory",
        ],
        "prog_file": [
            "migrated = 2",
            "case = empty investigation state with unlocked_cases [1001, 1002]; all clue/stage/ending/phase/reward fields empty",
            "side_tasks = direct/recursive type20 prerequisite specs active at step_idx 0 (plus main task when main_as_side)",
            "completed_tasks = sorted(done) from type54 p3=1 actions (duplicate dict key in prog literal; same value wins)",
            "task_finish_claimed = []; team_exp = 0",
            "team_level = max(15, type6 p1 values)",
            "letters_replied = [] always (type41/50 letter waits use real 23005/23003 requests, never a seed write); letters_read = [] and trigger_tasks_activated = [] unless the post-9b2cdc1 Event=3 trigger bridge seeds a trigger activation; shop_purchases = {}; world_time = 0 unless action-derived writes apply",
        ],
        "task_start": "Every driven task starts at authored step index 0; side prerequisite tasks are injected active at step 0.",
    },
    "action_derived_fixtures": [
        {
            "kind": "pre_seeded_completed_task_type54",
            "trigger": "server_target_type 54 with p2=1 and p3=1",
            "write": "adds server_param1 to prog.completed_tasks before any request",
            "completion_affecting": True,
            "source": "seed lines 252-257, 315",
        },
        {
            "kind": "pre_owned_clue_type17",
            "trigger": "server_target_type 17 with p2 != 2 (mode 0)",
            "write": "clue_owned[cid]=1 and clue_deduced.append(cid) for every digit in p1 split on '#', ',', '|'",
            "completion_affecting": True,
            "source": "seed lines 244-249; own_clue 245-249",
        },
        {
            "kind": "pre_finished_case_stage_type18",
            "trigger": "server_target_type 18 with numeric p1",
            "write": "unlocks stage's case_id when catalog has the stage; appends p1 to finished_stages",
            "completion_affecting": True,
            "source": "seed lines 279-285; chain branch 722-740",
        },
        {
            "kind": "pre_finished_case_stage_type36",
            "trigger": "server_target_type 36 with numeric p1,p2",
            "write": "unlocks case p1; appends stage p2 to finished_stages",
            "completion_affecting": True,
            "source": "seed lines 286-290",
        },
        {
            "kind": "pre_current_case_stage_type34",
            "trigger": "server_target_type 34 with numeric p1,p2",
            "write": "sets current_stage[p1]=p2, unlocks p1, and owns+deduces stage p2 clue_ids from catalog; conflicting repeat is a not_drivable error",
            "completion_affecting": True,
            "source": "seed lines 291-299; conflict handling 301-303",
        },
        {
            "kind": "auto_granted_stage_clue_type34",
            "trigger": "type34 stage definition clue_ids in catalog",
            "write": "every clue_id of the seeded current stage is marked owned and deduced",
            "completion_affecting": True,
            "source": "seed lines 294-298",
        },
        {
            "kind": "pre_seeded_inventory_type2_3",
            "trigger": "server_target_type 2 or 3 with p1 in legacy seed mode: the historical 9b2cdc1/de48504 static model, every non-31015 task, or a 31015 fallback shape (type3 action, multiple/non-driven type2 hand-ins, malformed cost, missing progression item use_type, non-bag use_type, or missing/mismatched earlier type1 reward grants)",
            "write": "appends [item_id, count] to progress.items for each 'id#count' or bare 'id' token split on '|'; never written for verified task 31015 when ordered_type1_type2 planning succeeds",
            "completion_affecting": True,
            "source": "seed lines 523-530, 630 (legacy guard)",
        },
        {
            "kind": "pre_seeded_team_level_type6",
            "trigger": "server_target_type 6 with numeric p1",
            "write": "team_level = max(default 15, p1)",
            "completion_affecting": True,
            "source": "seed lines 237, 258-261, 315",
        },
        {
            "kind": "pre_seeded_shop_purchase_type52",
            "trigger": "server_target_type 52 with p1",
            "write": "sets prog.shop_purchases[p1]=1",
            "completion_affecting": True,
            "source": "seed lines 270-272, 315",
        },
        {
            "kind": "pre_seeded_world_time_type26",
            "trigger": "server_target_type 26 with numeric p1 in legacy seed mode: the historical 9b2cdc1/de48504 static model, every non-31081 task, or a 31081 fallback shape (letter wait present, multiple/non-driven type26 action, invalid target)",
            "write": "sets prog.world_time=p1; never written for verified task 31081 when ordered_20012 planning succeeds",
            "completion_affecting": True,
            "source": "seed lines 273-275, 315 (guard at 353-356)",
        },
        {
            "kind": "pre_activated_event3_trigger_task",
            "trigger": "type41/50 letter wait in the explicit proved mapping (21001 letter 31150092 -> trigger task 11010) where the mapped task is in authored Event=3 TriggerIntArgs, playable (task_type 1/2 with steps), and the unique playable candidate outside the target + type20 active set",
            "write": "activates only the proved authored trigger task in prog.side_tasks at step_idx 0; trigger actions are not driven, letter delivery/read/reply state is not seeded and the real 23002/23003 remains required; always completion-affecting (never setup-only/natural); fixture key event3_trigger_task:<task_id>",
            "completion_affecting": True,
            "source": "post-9b2cdc1 driver seed trigger_tasks branch; 21001/31150092/11010 proved mapping",
        },
        {
            "kind": "map_position_override_type31",
            "trigger": "type31 in seeded actions when no map transition type (4/44/46) is present",
            "write": "map_id becomes p1 when numeric/nonzero, otherwise npcs.json lookup of p2; first resolved target wins",
            "completion_affecting": False,
            "source": "seed lines 231-236",
        },
        {
            "kind": "active_side_task_activation",
            "trigger": "type20 waits resolved to prerequisite tasks",
            "write": "prerequisite tasks injected active at step 0, subquest False; direct deps use chosen actions, recursive nested deps use all authored actions",
            "completion_affecting": False,
            "source": "seed lines 307-315; main 1184-1230",
        },
        {
            "kind": "main_task_as_side",
            "trigger": "any type28 dungeon-clear action in chosen main sequence",
            "write": "main task is stored under side_tasks and progress.task is null; combined with type20 side specs is not_drivable",
            "completion_affecting": False,
            "source": "seed lines 304-313; main 1227-1230",
        },
    ],
    "not_seeded_in_seed_path": [
        "types 0, 1, 7, 8, 15, 35 and map types 4, 44, 46 are applied as protocol requests or server-side case effects, not seed writes",
        "type20 prerequisites are NOT pre-completed in current baseline (completed_tasks fallback removed); they are active side tasks driven through actions",
        "type41 reply waits (23005) and type50 read waits (23003) are NOT seeded into letters_replied; plan_letter_waits resolves the authored Event=3 letter delivery and exact reply option from data/gameplay.json p_letters/p_letter_replycontent and the driver sends real 23005/23003 requests. Undelivered or ambiguous waits are deferred not_drivable with the exact reason before seed.",
        "the 21001 bridge does not seed letter delivery/read/reply state or completed_tasks; it activates only authored Event=3 trigger task 11010 at step 0 as a completion-affecting fixture and still requires the server's real 23002 delivery plus the 23003 read.",
        "no seed write for type37/23/etc. unsupported waits; those quests fail eligibility/drivability checks before seed",
        "verified task 31081 (single valid type26 wait, target 1140, no letter wait) is driven by an ordered real 20012 request after seed with no prog.world_time write; its baseline records world_time_seed='absent (server default 401); ordered real 20012 events' (no world_time_default) and the row records world_time_driver='ordered_20012' plus verified world_time_waits evidence. Every other type26 task/shape keeps the legacy seed write.",
        "verified task 31015 (single valid type2 hand-in action 310152000, cost 21400001#1|21400002#1|21400003#1|21400004#1, each granted earlier by real type1 reward actions 310150600/310151000/310151400/310151700, no letter wait) is driven without the seeded inventory fixture: seed writes no items, baseline records inventory_handin_seed='absent (items_default []); ordered real type1 grants and type2 hand-in events', and the row records item_handin_driver='ordered_type1_type2', item_handin_fallback_reason=null and item_handin_waits evidence (real 10303/10304 acks, 10212 reason-10 bag grants and reason-31 zero-count spends, 10217 source-10 awards, 10302 step advance, persisted empty cost bag, reconnect idempotence). Every other type2/3 task/shape keeps the legacy seed write.",
    ],
    "optional_fallbacks": [
        {
            "path": "data/gameplay.json letter tables",
            "behavior": "load_letter_tables loads p_letters/p_letter_replycontent rows re-wrapped in try/except returning empty maps on missing/malformed file",
            "effect": "type41/50 waits cannot be resolved; plan_letter_waits defers the task not_drivable with 'letter <id> missing from p_letters' before seed",
            "source": "load_letter_tables 346-357; plan_letter_waits 461-482; driver 1231-1234",
        },
        {
            "path": "data/npcs.json",
            "behavior": "load wrapped in try/except pass; missing or malformed file yields empty npc map and records a fixture_provenance warning",
            "effect": "type31 with nonnumeric/zero p1 and unresolved p2 leaves map_id at default/previous value; driver map request target also becomes empty so no map transition is sent",
            "source": "seed 214-236; load_npc_maps 336-343; driver 1264-1275, 1304-1314",
        },
        {
            "path": "data/case_catalog.json",
            "behavior": "loaded only if exists else {}",
            "effect": "type18 still records finished_stage but cannot unlock case_id; type34 still sets current_stage/unlocks case but grants no stage clues",
            "source": "main 1133; seed 245-299",
        },
        {
            "path": "chosen_actions",
            "behavior": "necessary actions win if any exist in a step; otherwise all actions; missing step/action is not_drivable",
            "effect": "optional actions are skipped whenever a necessary action exists",
            "source": "chosen_actions 176-201; driver 1168-1171",
        },
        {
            "path": "seed_actions map transition check",
            "behavior": "has_map_transition is computed over all main authored actions plus side chosen actions",
            "effect": "any type4/44/46 disables the type31 map_id seed override even if the transition appears later",
            "source": "seed 223; driver 1239-1243",
        },
        {
            "path": "ordered world-time planning fallback",
            "behavior": "plan_world_time_events applies ordered_20012 only when the owning task is in ORDERED_WORLD_TIME_TASKS (31081), the driven sequences have exactly one type26 wait with target p1 mod 1440 in 1..1439, no letter wait is present, and every type26 action in seed_actions is that driven wait",
            "effect": "otherwise drive_world_time is false, seed writes pre_seeded_world_time_type26, baseline records world_time_default=0, and the row reports world_time_driver='legacy_seed_fallback' with world_time_fallback_reason",
            "source": "plan_world_time_events 250-289; driver 1572-1577",
        },
        {
            "path": "ordered item hand-in planning fallback",
            "behavior": "plan_item_handin_events applies ordered_type1_type2 only when the owning task is in ORDERED_ITEM_HANDIN_TASKS (31015), there is exactly one driven type2 hand-in, no type3 action exists, every type2/3 action in seed_actions is that hand-in, the cost parses as a non-empty item list whose items exist in progression.json with bag-owned use_type (not 6/7/9/10/13), and every cost component is granted with exact counts earlier in the same authored owner sequence by real type1 reward actions (no extra granted items)",
            "effect": "otherwise drive_item_handin is false, seed writes pre_seeded_inventory_type2_3, baseline keeps items_default [] without inventory_handin_seed, and the row reports item_handin_driver='legacy_seed_fallback' with item_handin_fallback_reason",
            "source": "plan_item_handin_events 372-462; seed 523-530, 627-630",
        },
        {
            "path": "type31 instance-local authored NPC",
            "behavior": "when action map_id > 100, driver suppresses map requests and interacts in current instance",
            "effect": "no map transition is sent for that action; seed map_id still uses the type31-derived target",
            "source": "driver 1265-1275, 1304-1314",
        },
        {
            "path": "seed exception handling",
            "behavior": "broad try/except around action processing only propagates strings beginning 'case34 stage conflict'; all other conversion errors are swallowed into fixture_provenance warnings",
            "effect": "malformed action params are skipped with a provenance warning instead of a result error",
            "source": "seed 250-303",
        },
        {
            "path": "nested type20 recursion",
            "behavior": "nested prerequisites only collected when referenced id is a digit, exists in tasks, and task_type < 10; direct dep failures mark not_drivable",
            "effect": "unresolvable nested ids are skipped silently; recursive cycle guard compares int to str set",
            "source": "main 1208-1226",
        },
        {
            "path": "map_requests city/scene split",
            "behavior": "map ids starting '100001001' or equal to '101001001001' use city type 0 requests; others use scene type 2 with extra field 6=1",
            "effect": "hardcoded city-detection heuristic",
            "source": "map_requests 485-493",
        },
    ],
    "provenance_gaps": [
        "Runtime rows from 84217d5 onward emit fixture_writes/fixture_provenance, completion/setup fixture kinds and seeded_prerequisites recorded at the seed/write sites; legacy rows without runtime provenance rely on this static seed audit.",
        "Type41/50 letter waits emit a row-level letter_waits list (action_id, wait_type, letter_id, option_id, request_cmd, delivered_23002, trigger_int_args); it is informational, and the audit re-derives the wait plan independently from gameplay.json p_letters/p_letter_replycontent.",
        "baseline defaults are emitted in fixture_provenance.baseline_defaults for runtime rows, but remain unverified on legacy rows except for the fields modeled by this static audit.",
        "case catalog optional fallback still degrades behavior without a per-row warning; npcs.json load and non-conflict seed conversion errors are recorded in fixture_provenance.warnings.",
        "11002 passes using a provisional step-entry scripted character unlock in server code; the row carries provisional_compatibility metadata that the audit surfaces as informational only, never conformance.",
        "41012 chain uses its special fixture-assisted driver (start cursor 11002, active side tasks 91001/91003, pre-finished case stage 1002103, real 23005 letter reply for 41005) rather than the generic seed path; its runtime provenance is emitted explicitly.",
        "Post-9b2cdc1 runtime rows may emit the completion-affecting pre_activated_event3_trigger_task fixture (21001: 11010 for letter 31150092), its fixture key event3_trigger_task:11010, and baseline trigger_tasks_activated/letters_read_default. Legacy 9b2cdc1 rows do not require trigger activation; new rows are validated against the authored Event=3 TriggerIntArgs/action relation.",
        "Post-de48504 runtime rows for verified task 31081 emit world_time_driver='ordered_20012', world_time_fallback_reason=null, world_time_waits evidence, baseline world_time_seed marker (no world_time_default), and no pre_seeded_world_time_type26 write. The audit validates target/step/action/clock/reconnect evidence against tasks.json and requires an intact report-level build/input pin; missing or tampered evidence stays unknown. Legacy 9b2cdc1/de48504 rows retain the seeded fixture and historical categories.",
        "Post-handin runtime rows for verified task 31015 emit item_handin_driver='ordered_type1_type2', item_handin_fallback_reason=null, item_handin_waits evidence (grant_events with 10304 ack + 10212 reason-10 bag + 10217 source-10 award; hand-in 10304 ack + 10212 reason-31 zero-count spends; 10302 step advance; persisted empty cost bag; reconnect row flags), baseline inventory_handin_seed marker, and no pre_seeded_inventory_type2_3 write. The audit re-derives cost/grants/step positions from tasks.json + progression.json item use_type, requires the progression.json dataset in the pinned report inputs, and validates row-level reconnect flags; missing or tampered evidence stays unknown. Legacy rows (marker absent) retain pre_seeded_inventory_type2_3 and historical categories.",
    ],
}

# Commit whose framework seed path the static audit models.  Reports tested at a
# different commit (or with no tested_commit) cannot be certified by this audit;
# their audit findings are inferred only.
FIXTURE_MODEL_COMMIT = FRAMEWORK_FIXTURE_AUDIT["reviewed_baseline"]


def load_json_file(path, errors, label, required=True):
    path = Path(path)
    if not path.exists():
        if required:
            errors.append(f"missing {label}: {path}")
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001 - report parser should not crash
        errors.append(f"cannot parse {label} {path}: {exc}")
        return None


def _int_or_none(value):
    try:
        if isinstance(value, bool):
            return None
        return int(str(value).strip())
    except (TypeError, ValueError):
        return None


def load_npc_maps(data_dir):
    out = {}
    try:
        nd = json.loads((Path(data_dir) / "npcs.json").read_text(encoding="utf-8"))
        rows = nd.get("npcs", nd) if isinstance(nd, dict) else nd
        if isinstance(rows, dict):
            rows = list(rows.values())
        for r in rows:
            if isinstance(r, dict) and r.get("id") is not None:
                out[int(r["id"])] = int(r.get("map_id") or 0)
    except Exception:  # noqa: BLE001 - mirrors framework optional loader
        pass
    return out


def chosen_actions(tid, tasks, steps, acts):
    seq = []
    problem = None
    task = tasks.get(str(tid))
    if not isinstance(task, dict):
        return seq, f"missing task {tid}"
    for sid in task.get("steps", []):
        st = steps.get(str(sid))
        if not st:
            problem = f"missing step {sid}"
            break
        aids = st.get("actions", [])
        if not aids:
            problem = f"step {sid} has no actions"
            break
        nec = [x for x in aids if acts.get(str(x), {}).get("necessary")]
        chosen = nec if nec else list(aids)
        for aid in chosen:
            ad = acts.get(str(aid))
            if not ad:
                problem = f"missing action {aid}"
                break
            seq.append((str(aid), ad))
        if problem:
            break
    return seq, problem


def letter_tables_from_gameplay(gameplay_doc):
    """Extract p_letters / p_letter_replycontent rows (driver-compatible)."""
    if not isinstance(gameplay_doc, dict):
        return {}, {}
    letters = ((gameplay_doc.get("p_letters") or {}).get("rows") or {})
    replies = ((gameplay_doc.get("p_letter_replycontent") or {}).get("rows") or {})
    if not isinstance(letters, dict):
        letters = {}
    if not isinstance(replies, dict):
        replies = {}
    return letters, replies


def _letter_row(letters, letter_id):
    row = letters.get(str(letter_id))
    if isinstance(row, dict):
        return row
    try:
        target = int(letter_id)
    except (TypeError, ValueError):
        return None
    for value in letters.values():
        if isinstance(value, dict):
            try:
                if int(value.get("ID") or 0) == target:
                    return value
            except (TypeError, ValueError):
                continue
    return None


def _letter_reply_options(letters, replies, letter_id):
    row = _letter_row(letters, letter_id)
    if row is None:
        return [], f"letter {letter_id} missing from p_letters"
    try:
        temp = int(row.get("ReplyTemp") or 0)
    except (TypeError, ValueError):
        return [], f"letter {letter_id} has invalid ReplyTemp"
    if temp == 0:
        return [], f"letter {letter_id} has no authored ReplyTemp"
    opts = []
    for value in replies.values():
        if not isinstance(value, dict):
            continue
        try:
            if int(value.get("TempId") or 0) != temp:
                continue
            oid = int(value.get("OptionId") or 0)
        except (TypeError, ValueError):
            continue
        if oid == 0:
            return [], f"letter {letter_id} ReplyTemp {temp} has OptionId 0"
        if oid not in opts:
            opts.append(oid)
    if not opts:
        return [], f"letter {letter_id} ReplyTemp {temp} has no p_letter_replycontent rows"
    return sorted(opts), None


def _letter_event3_triggers(letters, letter_id):
    row = _letter_row(letters, letter_id)
    if row is None:
        return None, f"letter {letter_id} missing from p_letters"
    try:
        event = int(row.get("Event") if row.get("Event") is not None else -1)
    except (TypeError, ValueError):
        event = -1
    if event != 3:
        return None, f"letter {letter_id} has Event={event} (not Event=3 task-receive delivery)"
    args = row.get("TriggerIntArgs") or []
    triggers = []
    if isinstance(args, list):
        for x in args:
            if isinstance(x, int) and not isinstance(x, bool) and x > 0:
                triggers.append(x)
    if not triggers:
        return None, f"letter {letter_id} Event=3 has no TriggerIntArgs task id"
    return triggers, None


def _resolve_letter_wait_action(aid, ad, letters, replies, active_tasks):
    """Mirror driver plan_letter_waits action resolution for one wait action."""
    st = _int_or_none(ad.get("server_target_type")) or 0
    p1 = (ad.get("server_param1") or "").strip()
    p2 = (ad.get("server_param2") or "").strip()
    if st == 41:
        if not p1.isdigit() or int(p1) == 0:
            return None, f"action {aid} type41 has invalid/missing letter server_param1 {p1!r}"
        letter = int(p1)
        if p2 and not p2.isdigit():
            return None, f"action {aid} type41 has non-numeric server_param2 {p2!r}"
        p2v = int(p2) if p2.isdigit() else 0
        opts, oerr = _letter_reply_options(letters, replies, letter)
        if p2v != 0:
            if oerr:
                return None, f"action {aid} type41 letter {letter} option p2={p2v} cannot be validated: {oerr}"
            if p2v not in opts:
                return None, f"action {aid} type41 option p2={p2v} not in authored ReplyTemp options {opts} for letter {letter}"
            option = p2v
        else:
            if oerr:
                return None, f"action {aid} type41 letter {letter} p2=0 exact option not derivable: {oerr}"
            if len(opts) != 1:
                return None, f"action {aid} type41 letter {letter} p2=0 exact option not derivable: ReplyTemp authors {len(opts)} options {opts}"
            option = opts[0]
        triggers, terr = _letter_event3_triggers(letters, letter)
        if terr:
            return None, f"action {aid} type41 letter {letter} delivery not derivable: {terr}"
        if not ({str(x) for x in triggers} & {str(x) for x in active_tasks}):
            return None, (
                f"action {aid} type41 letter {letter} not delivered: Event=3 TriggerIntArgs "
                f"{triggers} matches no active task {sorted(active_tasks)}"
            )
        return {"wait_type": 41, "letter": letter, "option": option, "request": 23005,
                "trigger_int_args": triggers}, None
    if st == 50:
        if not p1.isdigit() or int(p1) == 0:
            return None, f"action {aid} type50 has invalid/missing letter server_param1 {p1!r}"
        letter = int(p1)
        triggers, terr = _letter_event3_triggers(letters, letter)
        if terr:
            return None, f"action {aid} type50 letter {letter} delivery not derivable: {terr}"
        if not ({str(x) for x in triggers} & {str(x) for x in active_tasks}):
            return None, (
                f"action {aid} type50 letter {letter} not delivered: Event=3 TriggerIntArgs "
                f"{triggers} matches no active task {sorted(active_tasks)}"
            )
        return {"wait_type": 50, "letter": letter, "option": None, "request": 23003,
                "trigger_int_args": triggers}, None
    return None, f"action {aid} unsupported letter wait type {st}"


def _proved_event3_trigger_task(owner, letter, triggers, tasks, fixture_map=None):
    """Return the explicitly proved Event=3 trigger task for one letter wait.

    Mirrors driver planning: fails closed (None) unless the (owner, letter)
    pair is in the explicit proved mapping, the mapped task is authored in
    TriggerIntArgs, is playable (task_type 1/2 with steps), and is the only
    playable trigger candidate.  Never guesses first-of-many.
    """
    if not isinstance(tasks, dict) or not triggers:
        return None
    mapping = PROVED_EVENT3_TRIGGER_FIXTURES if fixture_map is None else fixture_map
    try:
        mapped = mapping.get((str(owner), int(letter)))
    except (TypeError, ValueError):
        return None
    if mapped is None:
        return None
    try:
        mapped = int(mapped)
        trigger_ints = [int(x) for x in triggers]
    except (TypeError, ValueError):
        return None
    if mapped not in trigger_ints:
        return None
    candidates = []
    for x in trigger_ints:
        row = tasks.get(str(x))
        if not isinstance(row, dict):
            continue
        try:
            task_type = int(row.get("task_type", 1))
        except (TypeError, ValueError):
            continue
        if task_type not in (1, 2):
            continue
        if not row.get("steps"):
            continue
        candidates.append(int(x))
    if candidates != [mapped]:
        return None
    return mapped


def _world_time_target(ad):
    """Parse one type26 action's authored target minute (mod 1440 in 1..1439)."""
    p1 = str(ad.get("server_param1") or "").strip()
    if not p1.isdigit():
        return None, f"non-numeric server_param1 {p1!r}"
    target = int(p1) % 1440
    if target == 0:
        return None, f"invalid target minute {p1!r}"
    return target, None


def plan_world_time_events(tid, seq, side_specs, seed_actions, letter_plans=None):
    """Mirror the driver's ordered 20012 planning for the verified task only.

    Returns (plan, has_type26, fallback_reason).  A plan is produced only when
    the owning task is in ORDERED_WORLD_TIME_TASKS (31081), the driven
    main/side sequences contain exactly one type26 wait with a valid target
    minute, no letter wait is present, and every type26 action in seed_actions
    is that driven wait.  Any other shape keeps the legacy seeded world_time
    path, exactly like the driver.
    """
    seed_t26 = [
        str(aid) for aid, ad in seed_actions
        if (_int_or_none(ad.get("server_target_type")) or 0) == 26
    ]
    if not seed_t26:
        return {}, False, None
    if letter_plans:
        return {}, True, "type26 wait combined with a letter wait keeps the legacy seeded world_time path"
    waits = []
    for aid, ad in seq:
        if (_int_or_none(ad.get("server_target_type")) or 0) == 26:
            waits.append((str(aid), str(tid), "main", ad))
    for p, _pt, pseq in side_specs:
        for aid, ad in pseq:
            if (_int_or_none(ad.get("server_target_type")) or 0) == 26:
                waits.append((str(aid), str(p), "side", ad))
    if len(waits) != 1:
        return {}, True, f"expected exactly one type26 wait in driven sequences, found {len(waits)}"
    aid, owner, role, ad = waits[0]
    if set(seed_t26) != {aid}:
        return {}, True, f"type26 action(s) {sorted(set(seed_t26))} include non-driven actions"
    if str(owner) not in ORDERED_WORLD_TIME_TASKS:
        return {}, True, (
            f"task {owner} is not an explicitly verified ordered 20012 case "
            f"{sorted(ORDERED_WORLD_TIME_TASKS)}; keeping legacy seeded world_time path"
        )
    target, err = _world_time_target(ad)
    if err:
        return {}, True, f"type26 action {aid}: {err}"
    plan = {
        aid: {
            "action_id": aid,
            "owner": owner,
            "role": role,
            "target_minute": target,
            "request_cmd": WORLD_TIME_REQUEST_CMD,
        }
    }
    return plan, True, None


def _parse_item_cost(param):
    """Strict 'itemId#count|...' parser mirroring driver/server item cost."""
    raw = str(param or "").strip()
    if not raw:
        return None, "empty item cost"
    total = collections.OrderedDict()
    for part in raw.split("|"):
        part = part.strip()
        if not part:
            continue
        if part.count("#") != 1:
            return None, f"malformed item pair {part!r}"
        iid_s, cnt_s = part.split("#", 1)
        iid_s = iid_s.strip()
        cnt_s = cnt_s.strip()
        if not iid_s.isdigit() or not cnt_s.isdigit():
            return None, f"malformed item pair {part!r}"
        iid = int(iid_s)
        cnt = int(cnt_s)
        if iid == 0 or cnt == 0:
            return None, f"zero item pair {part!r}"
        total[iid] = total.get(iid, 0) + cnt
    if not total:
        return None, "empty item cost"
    return sorted(total.items()), None


def _parse_task_reward_items(param):
    """Strict type1 authored reward list ('itemId#count' separated by |;,) ."""
    raw = str(param or "").strip()
    if not raw:
        return [], None
    out = []
    for part in raw.replace(";", "|").replace(",", "|").split("|"):
        part = part.strip()
        if not part:
            continue
        bits = part.split("#")
        if len(bits) > 2:
            return [], f"malformed reward pair {part!r}"
        iid_s = bits[0].strip()
        cnt_s = bits[1].strip() if len(bits) == 2 else "1"
        if not iid_s.isdigit() or not cnt_s.isdigit():
            return [], f"malformed reward pair {part!r}"
        iid = int(iid_s)
        cnt = int(cnt_s)
        if iid == 0 or cnt == 0:
            return [], f"zero reward pair {part!r}"
        out.append((iid, cnt))
    return out, None


def progression_item_use_types(progression_doc):
    """Extract authored progression.json items -> use_type (driver-compatible)."""
    out = {}
    if not isinstance(progression_doc, dict):
        return out
    items = progression_doc.get("items")
    if not isinstance(items, dict):
        return out
    for key, value in items.items():
        if not isinstance(value, dict):
            continue
        try:
            iid = int(value.get("id", key))
            use_type = int(value.get("use_type") or 0)
        except (TypeError, ValueError):
            continue
        out[iid] = use_type
    return out


def load_progression_item_use_types(data_dir):
    """Load authored item use_type map from progression.json (fail-soft)."""
    out = {}
    try:
        doc = json.loads(
            (Path(data_dir) / "progression.json").read_text(encoding="utf-8")
        )
    except Exception:  # noqa: BLE001 - mirrors framework optional loader
        return out
    return progression_item_use_types(doc)


def load_pinned_progression_fallback(results_doc):
    """Load DEFAULT_PROGRESSION only when its bytes match the report pin.

    ``run_isolated_quest_sweep.verify_partial_report`` / ``verify_merged_report``
    do not pass ``progression_doc`` to this audit, so ordered item hand-in rows
    would otherwise have no item use_type table and fall back to the legacy
    static seed model.  Accept the repo's authored progression.json only when
    its SHA-256 equals the digest pinned in the report's provenance datasets;
    any missing, malformed or mismatched file returns None so the row stays
    conservatively unknown instead of being upgraded on an unpinned table.
    """
    if not isinstance(results_doc, dict):
        return None
    prov = results_doc.get("provenance")
    if not isinstance(prov, dict):
        return None
    datasets = prov.get("datasets")
    if not isinstance(datasets, dict):
        return None
    value = datasets.get("progression.json")
    digest = value.get("sha256") if isinstance(value, dict) else value
    if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-fA-F]{64}", digest.strip()):
        return None
    try:
        raw = DEFAULT_PROGRESSION.read_bytes()
    except OSError:
        return None
    if hashlib.sha256(raw).hexdigest() != digest.strip().lower():
        return None
    try:
        return json.loads(raw.decode("utf-8"))
    except Exception:  # noqa: BLE001 - malformed pinned file stays unusable
        return None


def plan_item_handin_events(tid, seq, side_specs, seed_actions, item_use_types=None):
    """Mirror the driver's ordered 10303 hand-in planning for the verified task.

    Returns (plan, has_item_seed_action, fallback_reason).  A plan is produced
    only when the owning task is in ORDERED_ITEM_HANDIN_TASKS (31015), the
    driven sequences contain exactly one type2 hand-in, no type3 action exists,
    every type2/3 action in seed_actions is that hand-in, the cost parses as a
    non-empty item list of bag-owned progression items, and every cost
    component is granted with exact counts earlier in the same authored owner
    sequence by real type1 reward actions.  Any other shape keeps the legacy
    seeded pre_seeded_inventory_type2_3 path, exactly like the driver.
    """
    seed_item = [
        (str(aid), ad) for aid, ad in seed_actions
        if (_int_or_none(ad.get("server_target_type")) or 0) in (2, 3)
    ]
    if not seed_item:
        return {}, False, None
    if any(
        (_int_or_none(ad.get("server_target_type")) or 0) == 3
        for _, ad in seed_item
    ):
        return {}, True, "type3 ownership waits keep the legacy seeded inventory path"
    driven = []
    for aid, ad in seq:
        driven.append((str(aid), str(tid), "main", ad))
    for p, _pt, pseq in side_specs:
        for aid, ad in pseq:
            driven.append((str(aid), str(p), "side", ad))
    handins = [
        (aid, owner, role, ad) for aid, owner, role, ad in driven
        if (_int_or_none(ad.get("server_target_type")) or 0) == 2
    ]
    if len(handins) != 1:
        return {}, True, (
            "expected exactly one type2 hand-in in driven sequences, "
            f"found {len(handins)}"
        )
    aid, owner, role, ad = handins[0]
    if {a for a, _ in seed_item} != {aid}:
        return {}, True, (
            f"item action(s) {sorted({a for a, _ in seed_item})} include "
            "non-driven/extra hand-in actions"
        )
    if str(owner) not in ORDERED_ITEM_HANDIN_TASKS:
        return {}, True, (
            f"task {owner} is not an explicitly verified ordered type1-grant/type2-handin case "
            f"{sorted(ORDERED_ITEM_HANDIN_TASKS)}; keeping legacy seeded inventory path"
        )
    if 2 in AUTO_WAIT_TYPES or 2 in SIDE_AUTO_TYPES:
        return {}, True, "type2 hand-in action is auto-waited by the driver"
    cost, err = _parse_item_cost(ad.get("server_param1"))
    if err:
        return {}, True, f"hand-in action {aid}: {err}"
    if not isinstance(item_use_types, dict) or not item_use_types:
        return {}, True, (
            f"hand-in action {aid}: progression item table unavailable for use_type validation"
        )
    for iid, _cnt in cost:
        if iid not in item_use_types:
            return {}, True, f"hand-in action {aid}: item {iid} missing from progression items"
        use_type = item_use_types[iid]
        if use_type in (6, 7, 9, 10, 13):
            return {}, True, (
                f"hand-in action {aid}: item {iid} use_type {use_type} is not bag-owned"
            )
    if role == "main":
        owner_seq = [(str(a), d) for a, d in seq]
    else:
        owner_seq = None
        for p, _pt, pseq in side_specs:
            if str(p) == str(owner):
                owner_seq = [(str(a), d) for a, d in pseq]
                break
    if not owner_seq:
        return {}, True, f"hand-in action {aid}: owner sequence not found"
    hidx = next(
        (i for i, (a, _d) in enumerate(owner_seq) if a == aid), None
    )
    if hidx is None:
        return {}, True, f"hand-in action {aid}: missing from owner sequence"
    if 1 in AUTO_WAIT_TYPES or 1 in SIDE_AUTO_TYPES:
        return {}, True, "type1 grant actions are auto-waited by the driver"
    cost_map = dict(cost)
    granted = {iid: 0 for iid in cost_map}
    grants = []
    for gaid, gad in owner_seq[:hidx]:
        if (_int_or_none(gad.get("server_target_type")) or 0) != 1:
            continue
        items, gerr = _parse_task_reward_items(gad.get("server_param1"))
        if gerr:
            return {}, True, f"grant action {gaid}: {gerr}"
        relevant = []
        for iid, cnt in items:
            if iid not in cost_map:
                return {}, True, (
                    f"grant action {gaid}: grants item {iid} not in hand-in cost "
                    f"{sorted(cost_map)}"
                )
            granted[iid] = granted.get(iid, 0) + cnt
            relevant.append([iid, cnt])
        if relevant:
            grants.append({"action_id": gaid, "items": relevant})
    if not grants:
        return {}, True, f"hand-in action {aid}: no earlier type1 grant actions in owner sequence"
    for iid, need in cost_map.items():
        if granted.get(iid, 0) != need:
            return {}, True, (
                f"hand-in action {aid}: item {iid} needs {need} but earlier type1 grants "
                f"provide {granted.get(iid, 0)}"
            )
    plan = {
        aid: {
            "action_id": aid,
            "owner": owner,
            "role": role,
            "request_cmd": ITEM_HANDIN_REQUEST_CMD,
            "cost": [[iid, cnt] for iid, cnt in cost],
            "grants": grants,
        }
    }
    return plan, True, None


def _world_time_step_position(task_def, steps, acts, aid):
    """Authored (step_id, step_idx) containing action aid, or (None, None)."""
    step_id = str((acts.get(str(aid)) or {}).get("step_id") or "")
    step_list = [str(s) for s in (task_def.get("steps") or [])]
    if step_id in step_list:
        return step_id, step_list.index(step_id)
    for sid in step_list:
        if str(aid) in [
            str(x) for x in ((steps.get(str(sid)) or {}).get("actions") or [])
        ]:
            return sid, step_list.index(sid)
    return None, None


def audit_task_setup(tid, tasks, steps, acts, catalog, npc_maps, gameplay_doc=None,
                     activate_event3_triggers=True, event3_fixture_map=None,
                     drive_world_time=False, drive_item_handin=False,
                     item_use_types=None):
    """Replicate chosen_actions + seed() setup writes for one task.

    Returns a dict with fixture writes; does not perform network/protocol work.
    Type41/50 letter waits are validated against gameplay_doc letter tables
    exactly as the driver's plan_letter_waits does; they produce no seed write.
    When activate_event3_triggers is true, the post-9b2cdc1 Event=3 trigger
    bridge is mirrored: only the explicit proved (owner, letter) mapping is
    activated at step 0 as a completion-affecting fixture.  Pass false for the
    historic 9b2cdc1 static model where such waits deferred.  When
    drive_world_time is true, the post-de48504 ordered 20012 bridge is mirrored
    for the explicit verified allowlist (task 31081) and valid single-wait
    shape: no pre_seeded_world_time_type26 write, and out['world_time']
    describes the expected ordered wait.  Pass false (default) for the
    historical 9b2cdc1/de48504 static model where every type26 action seeded
    prog.world_time.
    """
    tid = str(tid)
    out = {
        "task_id": tid,
        "available": False,
        "problem": None,
        "chosen_count": 0,
        "side_dep_ids": [],
        "recursive_side_dep_ids": [],
        "main_as_side": False,
        "seed_action_count": 0,
        "has_map_transition": False,
        "map_id_seeded": None,
        "fixtures": [],
        "completion_fixture_kinds": [],
        "setup_fixture_kinds": [],
        "seed_warnings": [],
        "conflict": None,
        "letter_waits": {},
    }
    if not isinstance(tasks, dict) or tid not in tasks:
        return out
    out["available"] = True
    seq, problem = chosen_actions(tid, tasks, steps, acts)
    if problem or not seq:
        out["problem"] = problem or "no actions"
        return out
    out["chosen_count"] = len(seq)
    for aid, ad in seq:
        st = _int_or_none(ad.get("server_target_type")) or 0
        if st not in DRIVER_TYPES | MAP_TYPES:
            out["problem"] = f"action {aid} server target {st} needs dedicated driver"
            return out
        if st == 17 and str(ad.get("server_param2") or "").strip() == "2":
            out["problem"] = f"action {aid} server target 17_mode2 needs dedicated driver"
            return out
        if st == 54 and str(ad.get("server_param3") or "").strip() != "1":
            out["problem"] = f"action {aid} server target 54_p3_0 needs dedicated driver"
            return out

    # Direct type20 prerequisites exactly as framework resolves them.
    dep_ids = []
    side_specs = []
    for aid, ad in seq:
        if (_int_or_none(ad.get("server_target_type")) or 0) != 20:
            continue
        p = str(ad.get("server_param1") or "").strip()
        if not p.isdigit() or p not in tasks:
            out["problem"] = f"action {aid} type20 referenced task {p or '?'} missing"
            return out
        if p not in dep_ids:
            pseq, pprob = chosen_actions(p, tasks, steps, acts)
            if pprob or not pseq:
                out["problem"] = f"type20 prerequisite task {p}: {pprob or 'no actions'}"
                return out
            ptypes = [(_int_or_none(x.get("server_target_type")) or 0) for _, x in pseq]
            badp = [x for x in ptypes if x not in DRIVER_TYPES | MAP_TYPES]
            if badp:
                out["problem"] = f"type20 prerequisite task {p} needs server target types {sorted(set(badp))}"
                return out
            if any((_int_or_none(x.get("server_target_type")) or 0) == 17 and str(x.get("server_param2") or "").strip() == "2" for _, x in pseq):
                out["problem"] = f"type20 prerequisite task {p} uses type17 mode2 (evidence barrier)"
                return out
            if any((_int_or_none(x.get("server_target_type")) or 0) == 54 and str(x.get("server_param3") or "").strip() != "1" for _, x in pseq):
                out["problem"] = f"type20 prerequisite task {p} uses type54 p3=0 (evidence barrier)"
                return out
            dep_ids.append(p)
            side_specs.append((p, int(tasks[p].get("task_type", 1)), pseq))
    out["side_dep_ids"] = list(dep_ids)

    if side_specs:
        final = []
        seen_side = set()
        extra_dep_ids = []

        def collect_side(spec):
            p, pt, pseq = spec
            if p in seen_side:
                return
            for _, ad in pseq:
                if (_int_or_none(ad.get("server_target_type")) or 0) != 20:
                    continue
                q = str(ad.get("server_param1") or "").strip()
                if q.isdigit() and q in tasks and q not in seen_side:
                    qtyp = int(tasks[q].get("task_type", 1))
                    if qtyp < 10:
                        qseq = [
                            (str(aid), acts[str(aid)])
                            for sid in tasks[q].get("steps", [])
                            for aid in steps.get(str(sid), {}).get("actions", [])
                            if str(aid) in acts
                        ]
                        if q not in dep_ids and q not in extra_dep_ids:
                            extra_dep_ids.append(q)
                        collect_side((q, qtyp, qseq))
            seen_side.add(p)
            final.append(spec)

        for sp in side_specs:
            collect_side(sp)
        side_specs = final
        out["recursive_side_dep_ids"] = extra_dep_ids

    main_as_side = any((_int_or_none(ad.get("server_target_type")) or 0) == 28 for _, ad in seq)
    out["main_as_side"] = main_as_side
    if main_as_side and side_specs:
        out["problem"] = "type28 dungeon-clear task combined with type20 prerequisites needs combined driver"
        return out

    # Letter waits (type41 reply / type50 read) are resolved from authored
    # gameplay.json tables by the driver before seed; they never write seed
    # state.  Mirror plan_letter_waits so a passed row cannot slip through with
    # an undelivered or ambiguous wait.  New-driver rows may attach an authored
    # Event=3 trigger task as an explicit completion-affecting fixture when no
    # target/type20 active task delivers the letter.
    letters, replies = letter_tables_from_gameplay(gameplay_doc)
    base_active = {str(tid)} | {str(p) for p, _, _ in side_specs}
    active_tasks = set(base_active)
    letter_plans = {}
    for owner, owner_actions in [(str(tid), seq)] + [
        (str(p), pseq) for p, _, pseq in side_specs
    ]:
        for aid, ad in owner_actions:
            st = _int_or_none(ad.get("server_target_type")) or 0
            if st not in LETTER_WAIT_TYPES:
                continue
            plan, letter_problem = _resolve_letter_wait_action(
                str(aid), ad, letters, replies, base_active
            )
            if (
                letter_problem
                and activate_event3_triggers
                and isinstance(tasks, dict)
                and "matches no active task" in letter_problem
            ):
                p1 = str(ad.get("server_param1") or "").strip()
                letter = int(p1) if p1.isdigit() else 0
                triggers = None
                if letter:
                    triggers, _ = _letter_event3_triggers(letters, letter)
                trigger_task = _proved_event3_trigger_task(
                    owner, letter, triggers, tasks, fixture_map=event3_fixture_map
                )
                if trigger_task is not None:
                    active_tasks.add(str(trigger_task))
                    plan, letter_problem = _resolve_letter_wait_action(
                        str(aid), ad, letters, replies, active_tasks
                    )
                    if plan is not None and not letter_problem:
                        plan["delivery_trigger_task"] = trigger_task
                        plan["delivery_trigger_fixture"] = EVENT3_TRIGGER_FIXTURE_KIND
            if letter_problem:
                out["problem"] = letter_problem
                return out
            letter_plans[str(aid)] = plan
    out["letter_waits"] = letter_plans

    # Exact fixture specs for trigger tasks attached by letter-wait planning
    # (mirrors driver delivery_trigger_specs).
    trigger_specs = []
    seen_trigger_specs = set()
    for aid, plan in sorted(letter_plans.items()):
        trigger = plan.get("delivery_trigger_task")
        if trigger is None:
            continue
        key = (str(trigger), int(plan.get("letter") or 0), str(aid))
        if key in seen_trigger_specs:
            continue
        seen_trigger_specs.add(key)
        trow = (tasks or {}).get(str(trigger)) or {}
        try:
            trigger_task_type = int(trow.get("task_type", 1))
        except (TypeError, ValueError):
            trigger_task_type = 1
        trigger_specs.append({
            "task_id": str(trigger),
            "task_type": trigger_task_type,
            "step_idx": 0,
            "letter_id": int(plan.get("letter") or 0),
            "action_id": str(aid),
        })
    trigger_ids = {spec["task_id"] for spec in trigger_specs}
    out["trigger_specs"] = trigger_specs
    out["trigger_tasks_activated"] = sorted(trigger_ids)

    # seed_actions: all authored main-task actions + side driven actions.
    alltask = [
        (str(aid), acts[str(aid)])
        for sid in tasks[tid].get("steps", [])
        for aid in steps.get(str(sid), {}).get("actions", [])
        if str(aid) in acts
    ]
    seed_actions = list(alltask)
    for _, _, pseq in side_specs:
        seed_actions.extend(pseq)
    out["seed_action_count"] = len(seed_actions)

    # Ordered world-time mode (verified task 31081 only) replaces the legacy
    # pre_seeded_world_time_type26 fixture with a real 20012 after seed.  The
    # historical static model (drive_world_time=False) always keeps the seed.
    if drive_world_time:
        wt_plan, wt_has_type26, wt_fallback_reason = plan_world_time_events(
            tid, seq, side_specs, seed_actions, out["letter_waits"]
        )
    else:
        wt_plan = {}
        wt_has_type26 = any(
            (_int_or_none(ad.get("server_target_type")) or 0) == 26
            for _, ad in seed_actions
        )
        wt_fallback_reason = None
    wt_ordered = bool(wt_plan)
    wt_expected_waits = []
    if wt_ordered:
        for aid, info in sorted(wt_plan.items()):
            owner = str(info["owner"])
            tdef = tasks.get(owner) or {}
            step_id, step_idx = _world_time_step_position(tdef, steps, acts, aid)
            step_list = [str(s) for s in (tdef.get("steps") or [])]
            next_step_id = None
            if step_idx is not None and step_idx + 1 < len(step_list):
                next_step_id = step_list[step_idx + 1]
            wt_expected_waits.append({
                "action_id": str(info["action_id"]),
                "owner": owner,
                "role": str(info["role"]),
                "target_minute": int(info["target_minute"]),
                "request_cmd": int(info.get("request_cmd", WORLD_TIME_REQUEST_CMD)),
                "wait_step_id": step_id,
                "wait_step_idx": step_idx,
                "next_step_id": next_step_id,
            })
    out["world_time"] = {
        "has_type26": bool(wt_has_type26),
        "mode": (
            WORLD_TIME_DRIVER_ORDERED if wt_ordered
            else (WORLD_TIME_DRIVER_LEGACY if wt_has_type26 else None)
        ),
        "fallback_reason": wt_fallback_reason,
        "waits": wt_expected_waits,
        "baseline_world_time_seed": (
            WORLD_TIME_SEED_ABSENT_MARKER if wt_ordered else None
        ),
    }

    # Ordered item hand-in mode (verified task 31015 only) replaces the legacy
    # pre_seeded_inventory_type2_3 fixture with real type1 reward grants and a
    # real type2 hand-in action after seed.  The historical static model
    # (drive_item_handin=False) always keeps the seed write; the mode is never
    # applied retroactively when the baseline inventory_handin_seed marker is
    # absent from a runtime row.
    if drive_item_handin:
        ih_plan, ih_has_item, ih_fallback_reason = plan_item_handin_events(
            tid, seq, side_specs, seed_actions, item_use_types
        )
    else:
        ih_plan = {}
        ih_has_item = any(
            (_int_or_none(ad.get("server_target_type")) or 0) in (2, 3)
            for _, ad in seed_actions
        )
        ih_fallback_reason = None
    ih_ordered = bool(ih_plan)
    ih_expected_events = []
    if ih_ordered:
        for aid, info in sorted(ih_plan.items()):
            owner = str(info["owner"])
            tdef = tasks.get(owner) or {}
            step_id, step_idx = _world_time_step_position(tdef, steps, acts, aid)
            step_list = [str(s) for s in (tdef.get("steps") or [])]
            next_step_id = None
            if step_idx is not None and step_idx + 1 < len(step_list):
                next_step_id = step_list[step_idx + 1]
            grants = []
            for g in sorted(
                info.get("grants") or [], key=lambda x: str(x.get("action_id"))
            ):
                gaid = str(g["action_id"])
                gstep_id, gstep_idx = _world_time_step_position(
                    tdef, steps, acts, gaid
                )
                grants.append({
                    "action_id": gaid,
                    "items": [[int(i), int(c)] for i, c in g["items"]],
                    "step_id": gstep_id,
                    "step_idx": gstep_idx,
                })
            ih_expected_events.append({
                "action_id": str(info["action_id"]),
                "owner": owner,
                "role": str(info["role"]),
                "request_cmd": int(info.get("request_cmd", ITEM_HANDIN_REQUEST_CMD)),
                "cost": [[int(i), int(c)] for i, c in info["cost"]],
                "wait_step_id": step_id,
                "wait_step_idx": step_idx,
                "next_step_id": next_step_id,
                "grants": grants,
            })
    out["item_handin"] = {
        "has_item_action": bool(ih_has_item),
        "mode": (
            ITEM_HANDIN_DRIVER_ORDERED if ih_ordered
            else (ITEM_HANDIN_DRIVER_LEGACY if ih_has_item else None)
        ),
        "fallback_reason": ih_fallback_reason,
        "events": ih_expected_events,
        "baseline_item_handin_seed": (
            ITEM_HANDIN_SEED_ABSENT_MARKER if ih_ordered else None
        ),
    }

    fixtures = out["fixtures"]

    def add_fixture(kind, action_id=None, detail=None):
        fixtures.append({"kind": kind, "action_id": action_id, "detail": detail})

    for p, pt, _ in side_specs:
        if p in trigger_ids:
            continue
        add_fixture("active_side_task_activation", None, {"task_id": p, "task_type": pt, "step_idx": 0})
    for spec in trigger_specs:
        add_fixture(
            EVENT3_TRIGGER_FIXTURE_KIND,
            spec["action_id"],
            {
                "task_id": spec["task_id"],
                "task_type": spec["task_type"],
                "step_idx": 0,
                "letter_id": spec["letter_id"],
                "action_id": spec["action_id"],
            },
        )
    if main_as_side:
        add_fixture("main_task_as_side", None, {"task_id": tid})

    has_map_transition = any(
        (_int_or_none(a.get("server_target_type")) or 0) in MAP_TYPES for _, a in seed_actions
    )
    out["has_map_transition"] = has_map_transition

    # Map seed override (first resolved type31, only without map transitions).
    map_id = 101001001001
    if not has_map_transition:
        for aid, a in seed_actions:
            if (_int_or_none(a.get("server_target_type")) or 0) != 31:
                continue
            p1 = str(a.get("server_param1") or "").strip()
            p2 = str(a.get("server_param2") or "").strip()
            tgt = int(p1) if p1.isdigit() and int(p1) != 0 else (npc_maps.get(int(p2)) if p2.isdigit() else 0)
            if tgt:
                map_id = tgt
                add_fixture("map_position_override_type31", aid, {"map_id": tgt})
                break
            if not p1.isdigit() or int(p1) == 0:
                out["seed_warnings"].append(
                    f"type31 action {aid} map target unresolved (p1={p1!r}, p2={p2!r}); default/previous map kept"
                )
    out["map_id_seeded"] = map_id

    # State seed writes in action order.
    cli_stages = catalog.get("server_stages", {}) if isinstance(catalog, dict) else {}
    team_level = 15
    current_stage = {}
    finished_stages = []
    done = set()
    deduced = []

    def own_clue(cid, aid):
        if cid not in deduced:
            deduced.append(cid)
        add_fixture("pre_owned_clue_type17", aid, {"clue_id": cid, "deduced": True})

    for aid, a in seed_actions:
        try:
            st = int(a.get("server_target_type") or 0)
            p1 = str(a.get("server_param1") or "").strip()
            p2 = str(a.get("server_param2") or "").strip()
            p3 = str(a.get("server_param3") or "").strip()
            if st == 54 and p3 == "1" and p2 == "1" and int(p1):
                done.add(int(p1))
                add_fixture("pre_seeded_completed_task_type54", aid, {"task_id": int(p1)})
            elif st == 6 and int(p1):
                if int(p1) > team_level:
                    team_level = int(p1)
                    add_fixture("pre_seeded_team_level_type6", aid, {"team_level": team_level})
            elif st in (2, 3) and p1:
                if not ih_ordered:
                    for part in p1.split("|"):
                        if "#" in part:
                            iid, cnt = part.split("#", 1)
                            add_fixture("pre_seeded_inventory_type2_3", aid, {"item_id": int(iid), "count": int(cnt)})
                        elif part.strip().isdigit():
                            add_fixture("pre_seeded_inventory_type2_3", aid, {"item_id": int(part.strip()), "count": 1})
            elif st == 52 and p1:
                add_fixture("pre_seeded_shop_purchase_type52", aid, {"shop_id": p1})
            elif st == 26 and int(p1):
                if not wt_ordered:
                    add_fixture("pre_seeded_world_time_type26", aid, {"world_time": int(p1)})
            elif st == 17 and p2 != "2":
                for part in p1.replace("#", "|").replace(",", "|").split("|"):
                    if part.strip().isdigit():
                        own_clue(int(part.strip()), aid)
            elif st == 18 and int(p1):
                sid = str(int(p1))
                unlocked = None
                if sid in cli_stages:
                    sc = int(cli_stages[sid]["case_id"])
                    unlocked = sc
                    add_fixture("pre_finished_case_stage_type18", aid, {"stage_id": int(p1), "unlocked_case": sc})
                else:
                    add_fixture("pre_finished_case_stage_type18", aid, {"stage_id": int(p1), "unlocked_case": None})
                if int(p1) not in finished_stages:
                    finished_stages.append(int(p1))
            elif st == 36 and int(p1) and int(p2):
                add_fixture("pre_finished_case_stage_type36", aid, {"unlocked_case": int(p1), "stage_id": int(p2)})
                if int(p2) not in finished_stages:
                    finished_stages.append(int(p2))
            elif st == 34 and int(p1) and int(p2):
                ck = str(int(p1))
                prev = current_stage.get(ck)
                if prev is not None and int(prev) != int(p2):
                    out["conflict"] = f"case34 stage conflict case {ck}: {prev} vs {p2}"
                    break
                current_stage[ck] = int(p2)
                sdef = cli_stages.get(str(int(p2))) or {}
                clues = []
                for cid in sdef.get("clue_ids", []):
                    clues.append(int(cid))
                    add_fixture("auto_granted_stage_clue_type34", aid, {"case_id": int(p1), "stage_id": int(p2), "clue_id": int(cid)})
                add_fixture("pre_current_case_stage_type34", aid, {"case_id": int(p1), "stage_id": int(p2), "clues": clues})
        except Exception as exc:  # noqa: BLE001 - mirror framework's swallowed errors
            out["seed_warnings"].append(f"action {aid} seed conversion ignored: {exc}")

    out["completion_fixture_kinds"] = sorted(
        {f["kind"] for f in fixtures if f["kind"] in COMPLETION_FIXTURE_KINDS}
    )
    out["setup_fixture_kinds"] = sorted(
        {f["kind"] for f in fixtures if f["kind"] in SETUP_FIXTURE_KINDS}
    )
    return out


def _evidence_type_name(t):
    return {
        17: "type17_mode2",
        54: "type54_p3_0",
        41: "type41_p2_0",
        23: "type23_map_wait",
        27: "type27_collection",
        33: "type33_scene_wait",
        37: "type37_map_wait",
        43: "type43_scene_wait",
        47: "type47_outside_buff",
        48: "type48_outside_buff",
        49: "type49_task_state",
        50: "type50_letter",
        51: "type51_collection",
    }.get(t, f"type{t}")


def derive_evidence_types(compat):
    """Union of server target types the scanner marks unsupported/partial."""
    out = set()
    if not isinstance(compat, dict):
        return set(EVIDENCE_GATED_TARGET_TYPES)
    for q in compat.get("quests", []):
        for t in q.get("unsupported_server_target_types", []) or []:
            tv = _int_or_none(t)
            if tv is not None:
                out.add(tv)
        for m in q.get("unsupported_action_modes", []) or []:
            if isinstance(m, dict):
                tv = _int_or_none(m.get("server_target_type"))
                if tv is not None:
                    out.add(tv)
    return out or set(EVIDENCE_GATED_TARGET_TYPES)


def _partition_evidence_types(types, evidence_types):
    """Split reported types into evidence-gated vs implementation-gap sets."""
    ev = sorted({t for t in types if t in EVIDENCE_GATED_TARGET_TYPES and t in evidence_types})
    non = sorted({t for t in types if t not in ev})
    return ev, non


def _blocker_detail(subcategory, disposition, is_evidence_blocked, ev=None, non=None):
    return {
        "is_evidence_blocked": bool(is_evidence_blocked),
        "subcategory": subcategory,
        "disposition": disposition,
        "evidence_types": list(ev or []),
        "non_evidence_types": list(non or []),
    }


def classify_blocked_reason_detail(status, reason, evidence_types):
    """Classify a blocked row with an explicit evidence/implementation disposition."""
    reason = str(reason or "")
    low = reason.lower()
    if status == "not_eligible_for_client_driver":
        m = re.search(r"unsupported server target types:\s*([0-9,\s]+)", reason)
        if m:
            types = [int(x) for x in re.findall(r"\d+", m.group(1))]
            if types:
                ev, non = _partition_evidence_types(types, evidence_types)
                names = "+".join(_evidence_type_name(t) for t in sorted(set(types)))
                if not non:
                    return _blocker_detail(
                        "+".join(_evidence_type_name(t) for t in ev),
                        "evidence_blocker",
                        True,
                        ev=ev,
                    )
                if ev:
                    return _blocker_detail(
                        "mixed_target_types:" + names,
                        "mixed_evidence_and_implementation",
                        False,
                        ev=ev,
                        non=non,
                    )
                return _blocker_detail(
                    "implementation_gap_types:" + names,
                    "missing_implementation",
                    False,
                    non=non,
                )
        if "not in scanner" in low:
            return _blocker_detail("not_in_scanner", "missing_implementation", False)
        return _blocker_detail("not_eligible_unclassified", "unknown_blocker", False)

    if status == "not_drivable":
        if "case34 stage conflict" in low:
            return _blocker_detail("case34_case_back", "evidence_blocker", True, ev=[34])
        if "evidence barrier" in low:
            if "type54 p3=0" in low:
                return _blocker_detail("type54_p3_0", "evidence_blocker", True, ev=[54])
            if "type17 mode2" in low:
                return _blocker_detail("type17_mode2", "evidence_blocker", True, ev=[17])
            if "type41 p2=0" in low:
                return _blocker_detail("type41_p2_0", "evidence_blocker", True, ev=[41])
            return _blocker_detail("evidence_barrier_other", "evidence_blocker", True)
        if "41_p2_0" in low:
            return _blocker_detail("type41_p2_0", "evidence_blocker", True, ev=[41])
        if "54_p3_0" in low:
            return _blocker_detail("type54_p3_0", "evidence_blocker", True, ev=[54])
        if "17_mode2" in low:
            return _blocker_detail("type17_mode2", "evidence_blocker", True, ev=[17])
        m = re.search(r"needs server target types\s*\[([0-9,\s]+)\]", reason)
        if m:
            types = [int(x) for x in re.findall(r"\d+", m.group(1))]
            if types:
                ev, non = _partition_evidence_types(types, evidence_types)
                names = "+".join(_evidence_type_name(t) for t in sorted(set(types)))
                if not non:
                    return _blocker_detail(
                        "+".join(_evidence_type_name(t) for t in ev),
                        "evidence_blocker",
                        True,
                        ev=ev,
                    )
                if ev:
                    return _blocker_detail(
                        "mixed_prereq_types:" + names,
                        "mixed_evidence_and_implementation",
                        False,
                        ev=ev,
                        non=non,
                    )
                return _blocker_detail(
                    "prereq_driver_gap_types:" + names,
                    "missing_implementation",
                    False,
                    non=non,
                )
        if "letter" in low and "not delivered" in low:
            return _blocker_detail("letter_wait_not_delivered", "missing_implementation", False)
        if "letter" in low and (
            "not derivable" in low
            or "cannot be validated" in low
            or "not in authored replytemp options" in low
            or "missing from p_letters" in low
            or "has event=" in low
            or "has no triggerintargs" in low
            or "has no authored replytemp" in low
            or "has optionid 0" in low
            or "has no p_letter_replycontent" in low
            or "invalid/missing letter" in low
            or "non-numeric server_param2" in low
        ):
            return _blocker_detail("letter_wait_not_derivable", "missing_implementation", False)
        if "needs dedicated driver" in low or "needs combined driver" in low:
            return _blocker_detail("driver_gap", "missing_implementation", False)
        if "case34" in low:
            return _blocker_detail("case34_case_back", "evidence_blocker", True, ev=[34])
        return _blocker_detail("not_drivable_other", "unknown_blocker", False)
    return _blocker_detail("unclassified", "unknown_blocker", False)


def classify_blocked_reason(status, reason, evidence_types):
    """Return (is_evidence_blocked, subcategory) for blocked statuses."""
    d = classify_blocked_reason_detail(status, reason, evidence_types)
    return d["is_evidence_blocked"], d["subcategory"]


def normalize_real_client_ledger(data, errors, warnings):
    """Parse real-client ledger; return (verified_map, failed_map, verified_notes)."""
    verified = {}
    failed = {}
    notes = {}
    entries = []
    if data is None:
        return verified, failed, notes
    if isinstance(data, list):
        entries = [(None, e) for e in data]
    elif isinstance(data, dict):
        if isinstance(data.get("quests"), list):
            entries = [(None, e) for e in data["quests"]]
        elif isinstance(data.get("quests"), dict):
            entries = list(data["quests"].items())
        else:
            # mapping task_id -> entry (ignore top-level metadata keys)
            meta_keys = {"schema_version", "source", "generated", "notes", "description"}
            for k, v in data.items():
                if k in meta_keys:
                    continue
                if isinstance(v, dict):
                    entries.append((k, v))
    else:
        errors.append("real-client ledger is not a list or object")
        return verified, failed, notes

    for key, e in entries:
        if not isinstance(e, dict):
            warnings.append(f"real-client ledger entry {key!r} is not an object; ignored")
            continue
        tid_raw = e.get("task_id", key)
        if tid_raw is None:
            warnings.append(f"real-client ledger entry without task_id ignored: {e!r}")
            continue
        tid = str(tid_raw)
        status = str(e.get("status") or "").strip().lower()
        evidence = (
            e.get("evidence")
            or e.get("evidence_ref")
            or e.get("source")
            or e.get("capture")
            or ""
        )
        if isinstance(evidence, list):
            evidence = "; ".join(str(x) for x in evidence)
        evidence = str(evidence).strip()
        if tid in verified or tid in failed:
            errors.append(f"duplicate real-client ledger entry for task {tid}")
            continue
        if status in {"verified", "passed", "pass", "real_client_verified", "real-client-verified"}:
            if not evidence:
                warnings.append(f"real-client ledger task {tid} marked {status} but has no evidence reference; kept unverified")
                continue
            verified[tid] = {
                "task_id": tid,
                "status": "verified",
                "evidence": evidence,
                "verified_at": e.get("verified_at") or e.get("date") or "",
                "scope": e.get("scope") or "",
            }
        elif status in {"failed", "fail", "error", "real_client_failed"}:
            failed[tid] = {"task_id": tid, "status": "failed", "evidence": evidence, "note": e.get("note") or ""}
        else:
            warnings.append(f"real-client ledger task {tid} has unrecognized status {status!r}; ignored")
    return verified, failed, notes


def _normalize_commit(value):
    if value is None:
        return ""
    return str(value).strip().lower()


def commits_match(a, b):
    """True when two commit identifiers name the same commit (exact or short prefix)."""
    a = _normalize_commit(a)
    b = _normalize_commit(b)
    if not a or not b:
        return False
    if a == b:
        return True
    if len(a) >= 7 and len(b) >= 7:
        return a.startswith(b) or b.startswith(a)
    return False


# ---------------------------------------------------------------------------
# Runtime provenance / immutable build+input association helpers
# ---------------------------------------------------------------------------

def canonical_task_keys(tids):
    """Same canonical ordering as the isolated sweep runner."""
    return sorted((str(t) for t in tids), key=lambda x: (len(x), x))


def tasks_digest(task_ids):
    return hashlib.sha256(("\n".join(canonical_task_keys(task_ids))).encode("utf-8")).hexdigest()


def dataset_set_digest(datasets):
    """Same filename-sorted digest as the isolated sweep runner."""
    lines = []
    for name in sorted(datasets):
        value = datasets[name]
        digest = value.get("sha256") if isinstance(value, dict) else value
        if not isinstance(digest, str) or len(digest) != 64:
            raise ValueError(f"invalid dataset digest for {name!r}")
        lines.append(f"{name} {digest}\n")
    return hashlib.sha256("".join(lines).encode("utf-8")).hexdigest()


def _valid_sha256(value):
    return isinstance(value, str) and bool(re.fullmatch(r"[0-9a-fA-F]{64}", value.strip()))


def _valid_commit(value):
    return isinstance(value, str) and bool(re.fullmatch(r"[0-9a-fA-F]{7,40}", value.strip()))


def fixture_key(write):
    """Derive the driver's seeded_prerequisites key from a runtime fixture write."""
    kind = write.get("kind")
    detail = write.get("detail") or {}
    if kind == "pre_seeded_completed_task_type54":
        return str(detail.get("task_id"))
    if kind in ("pre_owned_clue_type17", "auto_granted_stage_clue_type34"):
        return f"clue:{detail.get('clue_id')}"
    if kind in ("pre_finished_case_stage_type18", "pre_finished_case_stage_type36",
                "pre_current_case_stage_type34"):
        return f"case_stage:{detail.get('stage_id')}"
    if kind == "pre_seeded_inventory_type2_3":
        return f"item:{detail.get('item_id')}x{detail.get('count')}"
    if kind == "pre_seeded_team_level_type6":
        return f"team_level:{detail.get('team_level')}"
    if kind == "pre_seeded_letter_reply_type41":
        # Legacy write kind from saved pre-9b2cdc1 reports; current driver sends
        # a real 23005 reply and never seeds letters_replied.
        return f"letter_reply:{detail.get('letter_id')}:{detail.get('option_id')}"
    if kind == "pre_seeded_shop_purchase_type52":
        return f"shop_purchase:{detail.get('shop_id')}"
    if kind == "pre_seeded_world_time_type26":
        return f"world_time:{detail.get('world_time')}"
    if kind == "map_position_override_type31":
        return f"map_override:{detail.get('map_id')}"
    if kind == "active_side_task_activation":
        return f"side_task:{detail.get('task_id')}"
    if kind == "main_task_as_side":
        return f"main_as_side:{detail.get('task_id')}"
    if kind == "pre_activated_event3_trigger_task":
        return f"event3_trigger_task:{detail.get('task_id')}"
    return str(kind)


def _baseline_declares_main_task_as_side(baseline, writes, task_id):
    """True only for the documented main_task_as_side baseline state.

    The framework seed path stores the main task under ``prog.side_tasks`` and
    writes ``progress.task`` as null when any chosen action is type28.  That
    path intentionally emits ``baseline_defaults.start_task = None`` together
    with ``task_as_side = true``, the task id in ``side_tasks_activated``, and
    a setup-only ``main_task_as_side`` write for the same task.  A null
    start_task is acceptable only when every one of those documented markers
    is present; anything else remains incomplete provenance.
    """
    if not isinstance(baseline, dict) or not isinstance(writes, list):
        return False
    if baseline.get("task_as_side") is not True:
        return False
    if task_id is None or isinstance(task_id, bool) or not str(task_id).strip():
        return False
    tid = str(task_id)
    side_ids = baseline.get("side_tasks_activated")
    if not isinstance(side_ids, list) or tid not in {str(x) for x in side_ids}:
        return False
    for write in writes:
        if not isinstance(write, dict) or write.get("kind") != "main_task_as_side":
            continue
        if write.get("completion_affecting") is not False:
            continue
        detail = write.get("detail")
        if isinstance(detail, dict) and str(detail.get("task_id")) == tid:
            return True
    return False


def inspect_runtime_provenance(row):
    """Inspect per-row runtime fixture metadata emitted by the new driver.

    Returns a dict describing presence, structural coherence, derived fixture
    kinds and derived seeded-prerequisite keys.  A row is only runtime-complete
    when all row/provenance/write/baseline metadata is present and mutually
    coherent; anything less stays unverified instead of natural.  The only
    accepted null ``start_task`` baseline is the documented main_task_as_side
    setup state (task_as_side true, matching main_task_as_side write, task id
    in side_tasks_activated)."""
    out = {
        "present": False,
        "complete": False,
        "problems": [],
        "writes": [],
        "completion_fixture_kinds": [],
        "setup_fixture_kinds": [],
        "seeded_prerequisites": [],
        "completion_affecting": False,
        "baseline_defaults": None,
        "account": None,
    }
    if not isinstance(row, dict):
        return out
    runtime_keys = (
        "fixture_provenance", "fixture_writes", "completion_fixture_kinds",
        "setup_fixture_kinds",
    )
    if not any(k in row for k in runtime_keys):
        return out
    out["present"] = True
    problems = out["problems"]
    baseline_fields_complete = False

    prov = row.get("fixture_provenance")
    if "fixture_provenance" not in row:
        problems.append("missing fixture_provenance object")
        prov = {}
    elif not isinstance(prov, dict):
        problems.append("fixture_provenance is not an object")
        prov = {}
    if isinstance(prov, dict):
        sv = prov.get("schema_version")
        if isinstance(sv, bool) or sv != RUNTIME_PROVENANCE_SCHEMA_VERSION:
            problems.append("fixture_provenance schema_version missing/unsupported")
        account = prov.get("account")
        if not isinstance(account, str) or not account.strip():
            problems.append("fixture_provenance account missing")
        else:
            out["account"] = account.strip()
        isolation = prov.get("isolation")
        if not isinstance(isolation, dict):
            problems.append("fixture_provenance isolation missing")
        else:
            files = isolation.get("files_written")
            if not isinstance(files, list) or not files or not all(
                isinstance(x, str) and x.strip() for x in files
            ):
                problems.append("isolation.files_written missing/empty")
            merge_behavior = isolation.get("merge_behavior")
            if not isinstance(merge_behavior, str) or not merge_behavior.strip():
                problems.append("isolation.merge_behavior missing")
        baseline = prov.get("baseline_defaults")
        if not isinstance(baseline, dict) or not baseline:
            problems.append("fixture_provenance baseline_defaults missing")
        else:
            out["baseline_defaults"] = baseline
            required_baseline = (
                "start_task", "start_task_type", "start_step_idx", "items_default",
                "migrated", "unlocked_cases_default", "completed_tasks_default",
                "team_level_default", "side_tasks_activated",
            )
            missing_baseline = [k for k in required_baseline if k not in baseline]
            if missing_baseline:
                problems.append(
                    "baseline_defaults missing field(s): " + ",".join(missing_baseline)
                )
            else:
                baseline_fields_complete = True
                stt = baseline.get("start_task_type")
                if isinstance(stt, bool) or not isinstance(stt, int):
                    problems.append("baseline start_task_type missing/invalid")
                if baseline.get("start_step_idx") != 0 or isinstance(baseline.get("start_step_idx"), bool):
                    problems.append("baseline start_step_idx is not 0")
                if baseline.get("items_default") != []:
                    problems.append("baseline items_default is not empty")
                if baseline.get("migrated") != 2:
                    problems.append("baseline migrated is not 2")
                if baseline.get("unlocked_cases_default") != [1001, 1002]:
                    problems.append("baseline unlocked_cases_default is not [1001,1002]")
                if baseline.get("completed_tasks_default") != []:
                    problems.append("baseline completed_tasks_default is not empty")
                if baseline.get("team_level_default") != 15:
                    problems.append("baseline team_level_default is not 15")
                if not isinstance(baseline.get("side_tasks_activated"), list):
                    problems.append("baseline side_tasks_activated is not a list")
            for key, expected in (
                ("task_finish_claimed_default", []),
                ("team_exp_default", 0),
                ("letters_replied_default", []),
                ("letters_read_default", []),
                ("shop_purchases_default", {}),
                ("world_time_default", 0),
            ):
                if key in baseline and baseline.get(key) != expected:
                    problems.append(f"baseline {key} is not {expected!r}")
            if "world_time_seed" in baseline:
                if baseline.get("world_time_seed") != WORLD_TIME_SEED_ABSENT_MARKER:
                    problems.append("baseline world_time_seed is not the ordered 20012 absent marker")
                if "world_time_default" in baseline:
                    problems.append("baseline has both world_time_seed marker and world_time_default")
            if "inventory_handin_seed" in baseline:
                if baseline.get("inventory_handin_seed") != ITEM_HANDIN_SEED_ABSENT_MARKER:
                    problems.append(
                        "baseline inventory_handin_seed is not the ordered hand-in absent marker"
                    )

        prov_writes = prov.get("fixture_writes")
        if not isinstance(prov_writes, list):
            problems.append("fixture_provenance fixture_writes missing/not a list")
        row_writes = row.get("fixture_writes")
        if "fixture_writes" not in row:
            problems.append("row fixture_writes missing")
        elif not isinstance(row_writes, list):
            problems.append("row fixture_writes is not a list")
        if isinstance(prov_writes, list) and isinstance(row_writes, list) and prov_writes != row_writes:
            problems.append("row fixture_writes differ from fixture_provenance.fixture_writes")
    else:
        prov_writes = None
        row_writes = row.get("fixture_writes")

    writes = row_writes if isinstance(row_writes, list) else (
        prov_writes if isinstance(prov_writes, list) else []
    )
    good_writes = []
    for idx, write in enumerate(writes):
        if not isinstance(write, dict):
            problems.append(f"fixture_writes[{idx}] is not an object")
            continue
        kind = write.get("kind")
        if not isinstance(kind, str) or not kind.strip():
            problems.append(f"fixture_writes[{idx}] kind missing")
            continue
        if not isinstance(write.get("completion_affecting"), bool):
            problems.append(f"fixture_writes[{idx}] completion_affecting is not boolean")
            continue
        if not isinstance(write.get("detail"), dict):
            problems.append(f"fixture_writes[{idx}] detail missing/not object")
            continue
        action_id = write.get("action_id")
        if action_id is not None and not isinstance(action_id, str):
            problems.append(f"fixture_writes[{idx}] action_id invalid")
        file_name = write.get("file")
        if file_name is not None and not isinstance(file_name, str):
            problems.append(f"fixture_writes[{idx}] file invalid")
        if kind == EVENT3_TRIGGER_FIXTURE_KIND:
            detail = write.get("detail")
            if write.get("completion_affecting") is not True:
                problems.append(
                    f"fixture_writes[{idx}] {EVENT3_TRIGGER_FIXTURE_KIND} must be completion_affecting=true"
                )
            trigger_id = detail.get("task_id")
            if trigger_id is None or isinstance(trigger_id, bool) or not str(trigger_id).strip():
                problems.append(f"fixture_writes[{idx}] trigger detail task_id missing")
            if "task_type" in detail:
                trigger_type = detail.get("task_type")
                if isinstance(trigger_type, bool) or not isinstance(trigger_type, int):
                    problems.append(f"fixture_writes[{idx}] trigger detail task_type invalid")
            step_idx = detail.get("step_idx")
            if isinstance(step_idx, bool) or step_idx != 0:
                problems.append(f"fixture_writes[{idx}] trigger detail step_idx is not 0")
            letter_id = detail.get("letter_id")
            if isinstance(letter_id, bool) or _int_or_none(letter_id) in (None, 0):
                problems.append(f"fixture_writes[{idx}] trigger detail letter_id missing/invalid")
            detail_action_id = detail.get("action_id")
            if detail_action_id is None or isinstance(detail_action_id, bool) or not str(detail_action_id).strip():
                problems.append(f"fixture_writes[{idx}] trigger detail action_id missing/invalid")
            elif action_id is not None and str(action_id) != str(detail_action_id):
                problems.append(
                    f"fixture_writes[{idx}] action_id does not match trigger detail action_id"
                )
        good_writes.append(write)
    out["writes"] = list(good_writes)

    baseline = out["baseline_defaults"] if isinstance(out.get("baseline_defaults"), dict) else None
    row_wt_driver = row.get("world_time_driver")
    if "world_time_driver" in row and row_wt_driver is not None and not isinstance(row_wt_driver, str):
        problems.append("row world_time_driver is not a string")
    elif isinstance(row_wt_driver, str) and row_wt_driver not in (
        WORLD_TIME_DRIVER_ORDERED, WORLD_TIME_DRIVER_LEGACY,
    ):
        problems.append(f"row world_time_driver {row_wt_driver!r} is unsupported")
    if row_wt_driver == WORLD_TIME_DRIVER_ORDERED:
        if str(row.get("task_id")) not in ORDERED_WORLD_TIME_TASKS:
            problems.append("ordered_20012 world_time_driver is not verified for this task")
        if baseline is not None:
            if baseline.get("world_time_seed") != WORLD_TIME_SEED_ABSENT_MARKER:
                problems.append("ordered_20012 world_time_driver requires baseline world_time_seed marker")
            if "world_time_default" in baseline:
                problems.append("ordered_20012 world_time_driver baseline must not carry world_time_default")
        else:
            problems.append("ordered_20012 world_time_driver requires baseline_defaults")
        if any(
            isinstance(w, dict) and w.get("kind") == "pre_seeded_world_time_type26"
            for w in good_writes
        ):
            problems.append("ordered_20012 world_time_driver contradicts pre_seeded_world_time_type26 write")
        if row.get("world_time_fallback_reason") not in (None, ""):
            problems.append("ordered_20012 world_time_driver must not have a fallback reason")
    elif baseline is not None and "world_time_seed" in baseline and row_wt_driver != WORLD_TIME_DRIVER_ORDERED:
        problems.append("baseline world_time_seed marker requires world_time_driver ordered_20012")

    row_ih_driver = row.get("item_handin_driver")
    if (
        "item_handin_driver" in row
        and row_ih_driver is not None
        and not isinstance(row_ih_driver, str)
    ):
        problems.append("row item_handin_driver is not a string")
    elif isinstance(row_ih_driver, str) and row_ih_driver not in (
        ITEM_HANDIN_DRIVER_ORDERED, ITEM_HANDIN_DRIVER_LEGACY,
    ):
        problems.append(f"row item_handin_driver {row_ih_driver!r} is unsupported")
    if "item_handin_fallback_reason" in row:
        ih_reason = row.get("item_handin_fallback_reason")
        if ih_reason is not None and not isinstance(ih_reason, str):
            problems.append("row item_handin_fallback_reason is not a string/null")
        elif row_ih_driver is None and ih_reason not in (None, ""):
            problems.append(
                "row item_handin_fallback_reason present without item_handin_driver"
            )
    if (
        "item_handin_waits" in row
        and row.get("item_handin_waits") is not None
        and not isinstance(row.get("item_handin_waits"), list)
    ):
        problems.append("row item_handin_waits is not a list")
    if row_ih_driver == ITEM_HANDIN_DRIVER_LEGACY:
        legacy_reason = row.get("item_handin_fallback_reason")
        if not isinstance(legacy_reason, str) or not legacy_reason.strip():
            problems.append(
                "legacy item hand-in driver requires a non-empty item_handin_fallback_reason"
            )
    if row_ih_driver == ITEM_HANDIN_DRIVER_ORDERED:
        if str(row.get("task_id")) not in ORDERED_ITEM_HANDIN_TASKS:
            problems.append("ordered item hand-in driver is not verified for this task")
        if baseline is not None:
            if baseline.get("inventory_handin_seed") != ITEM_HANDIN_SEED_ABSENT_MARKER:
                problems.append(
                    "ordered item hand-in driver requires baseline inventory_handin_seed marker"
                )
        else:
            problems.append("ordered item hand-in driver requires baseline_defaults")
        if any(
            isinstance(w, dict) and w.get("kind") == "pre_seeded_inventory_type2_3"
            for w in good_writes
        ):
            problems.append(
                "ordered item hand-in driver contradicts pre_seeded_inventory_type2_3 write"
            )
        if row.get("item_handin_fallback_reason") not in (None, ""):
            problems.append("ordered item hand-in driver must not have a fallback reason")
    elif (
        baseline is not None
        and "inventory_handin_seed" in baseline
        and row_ih_driver != ITEM_HANDIN_DRIVER_ORDERED
    ):
        problems.append(
            "baseline inventory_handin_seed marker requires item_handin_driver ordered_type1_type2"
        )

    # start_task must be an integer/string task id.  The single documented
    # exception is a main_task_as_side setup: the producer stores progress.task
    # as null (and side_tasks_activated includes the main task), so baseline
    # start_task is null only with task_as_side=true and the matching setup
    # write.  Anything else is still incomplete provenance.
    if baseline_fields_complete:
        st = out["baseline_defaults"].get("start_task")
        if isinstance(st, bool) or not isinstance(st, (int, str)):
            if not (
                st is None
                and _baseline_declares_main_task_as_side(
                    out["baseline_defaults"], good_writes, row.get("task_id")
                )
            ):
                problems.append("baseline start_task invalid")

    derived_completion = sorted({
        w["kind"] for w in good_writes if w.get("completion_affecting") is True
    })
    derived_setup = sorted({
        w["kind"] for w in good_writes if w.get("completion_affecting") is False
    })
    out["completion_fixture_kinds"] = derived_completion
    out["setup_fixture_kinds"] = derived_setup
    out["completion_affecting"] = bool(derived_completion)
    try:
        derived_seeded = sorted({
            fixture_key(w) for w in good_writes if w.get("completion_affecting") is True
        })
    except Exception:  # noqa: BLE001 - defensive against malformed detail values
        derived_seeded = None
        problems.append("completion fixture write details malformed")
    out["seeded_prerequisites"] = derived_seeded or []

    def check_kind_field(label, obj, key, expected):
        if not isinstance(obj, dict) or key not in obj:
            problems.append(f"{label} {key} missing")
            return
        val = obj.get(key)
        if not isinstance(val, list) or not all(isinstance(x, str) for x in val):
            problems.append(f"{label} {key} is not a list of strings")
        elif sorted(set(val)) != sorted(set(expected)):
            problems.append(f"{label} {key} does not match fixture_writes")

    check_kind_field("fixture_provenance", prov, "completion_fixture_kinds", derived_completion)
    check_kind_field("fixture_provenance", prov, "setup_fixture_kinds", derived_setup)
    check_kind_field("row", row, "completion_fixture_kinds", derived_completion)
    check_kind_field("row", row, "setup_fixture_kinds", derived_setup)

    if isinstance(prov, dict):
        for flag, expected in (
            ("completion_affecting", bool(derived_completion)),
            ("setup_only", bool(derived_setup) and not derived_completion),
        ):
            if flag not in prov:
                problems.append(f"fixture_provenance {flag} missing")
            elif prov.get(flag) is not expected:
                problems.append(f"fixture_provenance {flag} contradicts fixture_writes")
        if "warnings" in prov and not isinstance(prov.get("warnings"), list):
            problems.append("fixture_provenance warnings is not a list")

    declared_vc_raw = row.get("verification_category")
    declared_vc = declared_vc_raw.strip().lower() if isinstance(declared_vc_raw, str) else None
    if derived_completion:
        if declared_vc not in FIXTURE_CATEGORIES:
            problems.append("verification_category does not declare observed completion fixtures")
    else:
        if declared_vc not in NATURAL_CATEGORIES:
            problems.append("verification_category does not declare natural driver")
    if "fixture_assisted" not in row or not isinstance(row.get("fixture_assisted"), bool):
        problems.append("row fixture_assisted missing/not boolean")
    elif row.get("fixture_assisted") is not bool(derived_completion):
        problems.append("row fixture_assisted contradicts fixture_writes")
    declared_seeded = row.get("seeded_prerequisites")
    if not isinstance(declared_seeded, list):
        problems.append("row seeded_prerequisites missing/not a list")
    elif derived_seeded is not None and sorted({str(x) for x in declared_seeded}) != derived_seeded:
        problems.append("row seeded_prerequisites does not match completion fixture writes")

    baseline = out["baseline_defaults"]
    trigger_write_ids = set()
    for write in writes:
        if not isinstance(write, dict) or write.get("kind") != EVENT3_TRIGGER_FIXTURE_KIND:
            continue
        detail = write.get("detail") or {}
        if isinstance(detail, dict) and detail.get("task_id") is not None:
            trigger_write_ids.add(str(detail.get("task_id")))
    if isinstance(baseline, dict) and isinstance(baseline.get("side_tasks_activated"), list):
        activation_ids = set()
        for write in good_writes:
            kind = write.get("kind")
            if kind not in (
                "active_side_task_activation",
                "main_task_as_side",
                EVENT3_TRIGGER_FIXTURE_KIND,
            ):
                continue
            detail = write.get("detail") or {}
            if detail.get("task_id") is not None:
                activation_ids.add(str(detail.get("task_id")))
        baseline_ids = {str(x) for x in baseline.get("side_tasks_activated", [])}
        if activation_ids != baseline_ids:
            problems.append("baseline side_tasks_activated does not match activation writes")
        if trigger_write_ids and not trigger_write_ids.issubset(baseline_ids):
            problems.append(
                "baseline side_tasks_activated missing Event=3 trigger task(s): "
                + ",".join(sorted(trigger_write_ids - baseline_ids))
            )

    if isinstance(baseline, dict):
        trigger_ids = sorted(trigger_write_ids)
        if "trigger_tasks_activated" in baseline:
            declared_triggers = baseline.get("trigger_tasks_activated")
            if not isinstance(declared_triggers, list) or not all(
                isinstance(x, (str, int)) and not isinstance(x, bool) and str(x).strip()
                for x in declared_triggers
            ):
                problems.append("baseline trigger_tasks_activated is not a list of task ids")
            else:
                normalized = sorted({str(x) for x in declared_triggers})
                if normalized != trigger_ids:
                    problems.append(
                        "baseline trigger_tasks_activated does not match trigger fixture writes"
                    )
        elif trigger_ids:
            problems.append("baseline trigger_tasks_activated missing for trigger fixture writes")

    out["complete"] = not problems
    return out


def _row_has_runtime_fixture_objects(row):
    return isinstance(row, dict) and (
        "fixture_writes" in row or "fixture_provenance" in row
    )


def row_mentions_event3_trigger_fixture(row, runtime=None):
    """True when a row claims/records the Event=3 trigger completion fixture."""
    kind = EVENT3_TRIGGER_FIXTURE_KIND
    if isinstance(row, dict):
        if kind in explicit_completion_fixtures(row):
            return True
        prov = row.get("fixture_provenance")
        prov_writes = prov.get("fixture_writes") if isinstance(prov, dict) else None
        for source_writes in (row.get("fixture_writes"), prov_writes):
            if isinstance(source_writes, list):
                for write in source_writes:
                    if isinstance(write, dict) and write.get("kind") == kind:
                        return True
        seeded = row.get("seeded_prerequisites")
        if isinstance(seeded, list) and any(
            str(x).startswith("event3_trigger_task:") for x in seeded
        ):
            return True
        delivery_tasks = row.get("delivery_trigger_tasks")
        if isinstance(delivery_tasks, list) and delivery_tasks:
            return True
        if row.get("delivery_trigger_fixture_kind") == kind:
            return True
        letter_waits = row.get("letter_waits")
        if isinstance(letter_waits, list):
            for wait in letter_waits:
                if not isinstance(wait, dict):
                    continue
                if wait.get("delivery_trigger_fixture") == kind or wait.get("delivery_trigger_task") is not None:
                    return True
    if isinstance(runtime, dict):
        for write in runtime.get("writes") or []:
            if isinstance(write, dict) and write.get("kind") == kind:
                return True
    return False


def validate_event3_trigger_fixture(row, runtime, audit_result):
    """Validate a row's Event=3 trigger fixture against authored inputs.

    The trigger task activation is completion-affecting, not setup-only.  Its
    record must match the authored wait action/letter relation and the
    independently derived static trigger specs; row/baseline activation records
    must agree.  Returns a list of human-readable problems.
    """
    kind = EVENT3_TRIGGER_FIXTURE_KIND
    problems = []

    def add(message):
        problems.append(message)

    row_writes = row.get("fixture_writes") if isinstance(row, dict) else None
    prov = row.get("fixture_provenance") if isinstance(row, dict) else None
    prov_writes = prov.get("fixture_writes") if isinstance(prov, dict) else None
    if isinstance(row_writes, list):
        raw_writes = [
            w for w in row_writes if isinstance(w, dict) and w.get("kind") == kind
        ]
    elif isinstance(prov_writes, list):
        raw_writes = [
            w for w in prov_writes if isinstance(w, dict) and w.get("kind") == kind
        ]
    elif isinstance(runtime, dict):
        raw_writes = [
            w for w in (runtime.get("writes") or [])
            if isinstance(w, dict) and w.get("kind") == kind
        ]
    else:
        raw_writes = []

    for write in raw_writes:
        if write.get("completion_affecting") is not True:
            add(f"{kind} fixture write must be completion_affecting=true, not setup-only")
        detail = write.get("detail")
        if not isinstance(detail, dict):
            add(f"{kind} fixture write detail missing")
            continue
        if detail.get("task_id") in (None, "") or isinstance(detail.get("task_id"), bool):
            add(f"{kind} fixture detail task_id missing")
        letter_id = _int_or_none(detail.get("letter_id"))
        if letter_id in (None, 0):
            add(f"{kind} fixture detail letter_id missing/invalid")
        action_id = detail.get("action_id")
        if action_id is None or isinstance(action_id, bool) or not str(action_id).strip():
            add(f"{kind} fixture detail action_id missing/invalid")
        elif write.get("action_id") is not None and str(write.get("action_id")) != str(action_id):
            add(f"{kind} fixture write action_id does not match detail action_id")
        step_idx = detail.get("step_idx")
        if isinstance(step_idx, bool) or step_idx != 0:
            add(f"{kind} fixture detail step_idx is not 0")

    if isinstance(row, dict):
        row_completion = row.get("completion_fixture_kinds")
        if isinstance(row_completion, list) and kind not in row_completion:
            add(f"row completion_fixture_kinds missing {kind}")
        row_setup = row.get("setup_fixture_kinds")
        if isinstance(row_setup, list) and kind in row_setup:
            add(f"row setup_fixture_kinds must not contain completion-affecting {kind}")
        if row.get("fixture_assisted") is not True:
            add(f"row fixture_assisted must be true for completion-affecting {kind}")
    if isinstance(prov, dict):
        prov_completion = prov.get("completion_fixture_kinds")
        if isinstance(prov_completion, list) and kind not in prov_completion:
            add(f"fixture_provenance completion_fixture_kinds missing {kind}")
        prov_setup = prov.get("setup_fixture_kinds")
        if isinstance(prov_setup, list) and kind in prov_setup:
            add(f"fixture_provenance setup_fixture_kinds must not contain {kind}")
        if "completion_affecting" in prov and prov.get("completion_affecting") is not True:
            add(f"fixture_provenance completion_affecting contradicts completion-affecting {kind}")
        if "setup_only" in prov and prov.get("setup_only") is not False:
            add(f"fixture_provenance setup_only contradicts completion-affecting {kind}")

    expected_specs = []
    audit_problem = None
    if audit_result is None:
        audit_problem = "tasks data unavailable to verify authored Event=3 trigger relation"
    elif not audit_result.get("available"):
        audit_problem = "task not found in tasks data to verify authored Event=3 trigger relation"
    elif audit_result.get("problem"):
        audit_problem = (
            "independent seed audit cannot derive authored Event=3 trigger relation: "
            + str(audit_result.get("problem"))
        )
    elif audit_result.get("conflict"):
        audit_problem = (
            "independent seed audit conflict verifying Event=3 trigger relation: "
            + str(audit_result.get("conflict"))
        )
    else:
        expected_specs = [
            spec for spec in (audit_result.get("trigger_specs") or [])
            if isinstance(spec, dict)
        ]

    if audit_problem:
        add(audit_problem)

    def norm_spec(spec):
        return (
            str(spec.get("task_id")),
            str(spec.get("action_id")),
            _int_or_none(spec.get("letter_id")),
            0,
        )

    def norm_write(write):
        detail = write.get("detail") or {}
        return (
            str(detail.get("task_id")),
            str(detail.get("action_id")),
            _int_or_none(detail.get("letter_id")),
            detail.get("step_idx"),
        )

    if not audit_problem:
        expected_sigs = sorted(norm_spec(spec) for spec in expected_specs)
        runtime_sigs = sorted(norm_write(write) for write in raw_writes)
        if expected_specs:
            if not raw_writes:
                add(
                    "missing completion-affecting pre_activated_event3_trigger_task fixture "
                    "write for authored Event=3 trigger task(s) "
                    + ",".join(sorted({str(spec.get("task_id")) for spec in expected_specs}))
                )
            elif expected_sigs != runtime_sigs:
                add(
                    "runtime Event=3 trigger fixture writes do not match the authored "
                    "action/letter/trigger relation"
                )
            else:
                expected_type_by_id = {}
                for spec in expected_specs:
                    expected_type_by_id[str(spec.get("action_id"))] = spec.get("task_type")
                for write in raw_writes:
                    detail = write.get("detail") or {}
                    if "task_type" not in detail:
                        continue
                    expected_type = expected_type_by_id.get(str(detail.get("action_id")))
                    if isinstance(expected_type, int) and detail.get("task_type") != expected_type:
                        add(
                            f"{kind} detail task_type {detail.get('task_type')!r} does not "
                            f"match authored task {detail.get('task_id')!r} task_type {expected_type}"
                        )
        elif raw_writes:
            add(
                "row records pre_activated_event3_trigger_task but the authored wait/"
                "letter relation requires no trigger activation"
            )

    baseline = runtime.get("baseline_defaults") if isinstance(runtime, dict) else None
    if not isinstance(baseline, dict) and isinstance(prov, dict):
        baseline = prov.get("baseline_defaults")
    if isinstance(baseline, dict):
        expected_ids = sorted({str(spec.get("task_id")) for spec in expected_specs})
        if expected_ids:
            declared_triggers = baseline.get("trigger_tasks_activated")
            if not isinstance(declared_triggers, list) or sorted(
                {str(x) for x in declared_triggers}
            ) != expected_ids:
                add("baseline trigger_tasks_activated does not match authored Event=3 trigger task")
            side_activated = baseline.get("side_tasks_activated")
            if not isinstance(side_activated, list) or not set(expected_ids).issubset(
                {str(x) for x in side_activated}
            ):
                add("baseline side_tasks_activated missing authored Event=3 trigger task")
            elif isinstance(audit_result, dict):
                expected_activation_ids = set()
                for fixture in audit_result.get("fixtures") or []:
                    if not isinstance(fixture, dict):
                        continue
                    if fixture.get("kind") not in (
                        "active_side_task_activation",
                        "main_task_as_side",
                        kind,
                    ):
                        continue
                    detail = fixture.get("detail") or {}
                    if isinstance(detail, dict) and detail.get("task_id") is not None:
                        expected_activation_ids.add(str(detail.get("task_id")))
                if expected_activation_ids and {
                    str(x) for x in side_activated
                } != expected_activation_ids:
                    add(
                        "baseline side_tasks_activated does not match authored "
                        "Event=3 trigger/side activation relation"
                    )
        for key, expected in (
            ("letters_replied_default", []),
            ("letters_read_default", []),
        ):
            if key in baseline and baseline.get(key) != expected:
                add(f"baseline {key} is not {expected!r}")
    elif isinstance(runtime, dict) and runtime.get("present"):
        add("baseline_defaults unavailable to verify Event=3 trigger fixture provenance")

    declared_seeded = row.get("seeded_prerequisites") if isinstance(row, dict) else None
    if expected_specs:
        expected_keys = sorted(
            {f"event3_trigger_task:{spec.get('task_id')}" for spec in expected_specs}
        )
        if not isinstance(declared_seeded, list) or not set(expected_keys).issubset(
            {str(x) for x in declared_seeded}
        ):
            add(
                "row seeded_prerequisites missing authored fixture key(s): "
                + ",".join(expected_keys)
            )
        if isinstance(declared_seeded, list) and {
            str(x) for x in declared_seeded if str(x).startswith("event3_trigger_task:")
        } != set(expected_keys):
            add("row seeded_prerequisites event3_trigger_task key does not match authored trigger task")
        expected_ids = sorted({str(spec.get("task_id")) for spec in expected_specs})
        delivery_tasks = row.get("delivery_trigger_tasks") if isinstance(row, dict) else None
        if delivery_tasks is not None and (
            not isinstance(delivery_tasks, list)
            or sorted({str(x) for x in delivery_tasks}) != expected_ids
        ):
            add("row delivery_trigger_tasks does not match authored Event=3 trigger task")
        if isinstance(row, dict) and row.get("delivery_trigger_fixture_kind") not in (None, kind):
            add("row delivery_trigger_fixture_kind does not match Event=3 trigger fixture kind")
        letter_waits = row.get("letter_waits") if isinstance(row, dict) else None
        if isinstance(letter_waits, list):
            specs_by_action = {}
            for spec in expected_specs:
                specs_by_action.setdefault(str(spec.get("action_id")), []).append(spec)
            for wait in letter_waits:
                if not isinstance(wait, dict):
                    continue
                specs = specs_by_action.get(str(wait.get("action_id")))
                if not specs:
                    continue
                expected_task = str(specs[0].get("task_id"))
                if "delivery_trigger_task" in wait and str(wait.get("delivery_trigger_task")) != expected_task:
                    add("row letter_waits delivery_trigger_task does not match authored trigger task")
                if "delivery_trigger_fixture" in wait and wait.get("delivery_trigger_fixture") != kind:
                    add("row letter_waits delivery_trigger_fixture does not match Event=3 trigger fixture kind")
    return problems


def evaluate_build_input_association(results_doc, tasks_doc, compat_doc):
    """Validate the report-level immutable build + input pin.

    The isolated sweep pins commit, binary/framework/compat hashes, dataset
    hashes (with a recomputable set digest), task count and task-id digest.
    Rows with observed runtime provenance can only be certified clean when this
    association is complete and coherent with the audit inputs.
    """
    problems = []
    info = {
        "present": False,
        "ok": False,
        "problems": problems,
        "build_commit": None,
        "commit_matches_build": False,
        "source_clean": False,
        "fresh_build": False,
        "datasets_verified": False,
        "dataset_names": [],
        "tasks_digest_verified": False,
        "compat_ids_match": None,
    }
    if not isinstance(results_doc, dict):
        problems.append("results report is not an object")
        return info
    prov = results_doc.get("provenance")
    if not isinstance(prov, dict):
        problems.append("missing report provenance object")
        return info
    info["present"] = True
    sv = prov.get("schema_version")
    if isinstance(sv, bool) or sv != RUNTIME_PROVENANCE_SCHEMA_VERSION:
        problems.append("report provenance schema_version missing/unsupported")
    runner = prov.get("runner")
    if not isinstance(runner, str) or not runner.strip():
        problems.append("report provenance runner missing")

    build = prov.get("build")
    if not isinstance(build, dict):
        problems.append("report provenance build pin missing")
        build = {}
    commit = build.get("commit")
    info["build_commit"] = commit
    tested = results_doc.get("tested_commit")
    commit_ok = _valid_commit(commit)
    tested_ok = _valid_commit(tested)
    if not commit_ok:
        problems.append("build pin commit missing/invalid")
    if not tested_ok:
        problems.append("results tested_commit missing/invalid")
    if commit_ok and tested_ok:
        if commits_match(tested, commit):
            info["commit_matches_build"] = True
        else:
            problems.append(f"tested_commit {tested!r} does not match build pin commit {commit!r}")
    commit_short = build.get("commit_short")
    if commit_short is not None:
        if not _valid_commit(commit_short) or not commits_match(commit_short, commit):
            problems.append("build commit_short is not a prefix of build commit")
    source_clean = build.get("source_clean")
    dirty = build.get("dirty_source_paths")
    if source_clean is not True:
        problems.append("build source_clean is not true")
    if not isinstance(dirty, list):
        problems.append("build dirty_source_paths missing/not a list")
    elif dirty:
        problems.append(f"build source tree was dirty at pin: {dirty[:5]}")
    info["source_clean"] = source_clean is True and isinstance(dirty, list) and not dirty
    for field in ("server_sha256", "tools_sha256", "framework_sha256", "compat_report_sha256"):
        if not _valid_sha256(build.get(field)):
            problems.append(f"build {field} missing/invalid sha256")
    freshness = build.get("freshness")
    fresh_ok = False
    if not isinstance(freshness, dict):
        problems.append("build freshness missing")
    else:
        stale = freshness.get("stale")
        if not isinstance(stale, bool):
            problems.append("build freshness.stale missing/not boolean")
        elif stale:
            problems.append("build freshness reports a stale build")
        else:
            fresh_ok = True
        for key in ("server_stale", "tools_stale"):
            if key in freshness and freshness.get(key) is not False:
                problems.append(f"build freshness.{key} is not false")
                fresh_ok = False
    info["fresh_build"] = fresh_ok

    datasets = prov.get("datasets")
    dataset_ok = False
    if not isinstance(datasets, dict) or not datasets:
        problems.append("report provenance datasets missing/empty")
    else:
        normalized = {}
        bad = []
        for name, value in datasets.items():
            digest = value.get("sha256") if isinstance(value, dict) else value
            if not isinstance(name, str) or not name:
                bad.append(repr(name))
                continue
            if not _valid_sha256(digest):
                bad.append(str(name))
                continue
            normalized[name] = digest.strip().lower()
        info["dataset_names"] = sorted(normalized)
        if bad:
            problems.append("report provenance datasets with invalid digest: " + ",".join(sorted(bad)[:10]))
        if "tasks.json" not in normalized:
            problems.append("report provenance datasets missing tasks.json")
        ds_digest = prov.get("dataset_set_sha256")
        if not _valid_sha256(ds_digest):
            problems.append("report provenance dataset_set_sha256 missing/invalid")
        elif not bad:
            try:
                computed = dataset_set_digest(normalized)
            except Exception as exc:  # noqa: BLE001
                problems.append(f"report provenance datasets invalid: {exc}")
            else:
                if computed != ds_digest.strip().lower():
                    problems.append("report provenance dataset_set_sha256 does not match datasets")
                else:
                    dataset_ok = True
    info["datasets_verified"] = dataset_ok

    task_count = prov.get("task_count")
    count_ok = isinstance(task_count, int) and not isinstance(task_count, bool) and task_count > 0
    if not count_ok:
        problems.append("report provenance task_count missing/invalid")
    task_digest_field = prov.get("task_ids_digest")
    if not _valid_sha256(task_digest_field):
        problems.append("report provenance task_ids_digest missing/invalid")
    tasks = tasks_doc.get("tasks", {}) if isinstance(tasks_doc, dict) else {}
    if not isinstance(tasks, dict) or not tasks:
        problems.append("tasks data unavailable to verify report task universe")
    else:
        if count_ok and task_count != len(tasks):
            problems.append(f"report task_count {task_count} != tasks data count {len(tasks)}")
        if _valid_sha256(task_digest_field):
            if tasks_digest(tasks.keys()) != task_digest_field.strip().lower():
                problems.append("report task_ids_digest does not match tasks data")
            else:
                info["tasks_digest_verified"] = True
        if isinstance(compat_doc, dict):
            quests = compat_doc.get("quests")
            if isinstance(quests, list):
                compat_ids = {
                    str(q["task_id"]) for q in quests
                    if isinstance(q, dict) and q.get("task_id") is not None
                }
                task_ids = {str(x) for x in tasks}
                if compat_ids != task_ids:
                    problems.append("compatibility report task ids do not match tasks data")
                    info["compat_ids_match"] = False
                else:
                    info["compat_ids_match"] = True
    info["ok"] = not problems
    return info


def evaluate_partial_scope(results_doc, tasks_doc, compat_doc):
    """Validate an optional partial-report ``scope`` declaration.

    A scoped partial report names the exact tested task subset (canonical task
    ids, count and digest) plus the digest/count of the unrun complement of the
    full authored universe.  Only those scoped rows are accounted in the five
    verification categories; unrun tasks are reported separately and are never
    folded into ``protocol_unknown_unverified`` or ``missing_result``.  Reports
    without a ``scope`` block keep the legacy behavior (partial merely
    downgrades missing results to a warning).
    """
    problems = []
    info = {
        "declared": False,
        "valid": False,
        "partial": bool(results_doc.get("partial")) if isinstance(results_doc, dict) else False,
        "kind": None,
        "task_ids": [],
        "task_count": 0,
        "task_ids_digest": None,
        "universe_task_count": None,
        "universe_task_ids_digest": None,
        "unrun_count": None,
        "unrun_task_ids_digest": None,
        "unknown_scope_ids": [],
        "problems": problems,
    }
    if not isinstance(results_doc, dict):
        problems.append("results report is not an object")
        return info
    partial = bool(results_doc.get("partial"))
    if "scope" not in results_doc or results_doc.get("scope") is None:
        return info
    info["declared"] = True
    if not partial:
        problems.append("scope declared on a report not marked partial")
        return info
    scope = results_doc.get("scope")
    if not isinstance(scope, dict):
        problems.append("partial report scope is not an object")
        return info
    raw_ids = scope.get("task_ids")
    if not isinstance(raw_ids, list) or not raw_ids:
        problems.append("partial report scope.task_ids missing/empty")
        return info
    if any(
        isinstance(x, bool) or not isinstance(x, (str, int)) or not str(x).strip()
        for x in raw_ids
    ):
        problems.append("partial report scope.task_ids contains invalid ids")
        return info
    ids = [str(x) for x in raw_ids]
    if len(set(ids)) != len(ids):
        problems.append("partial report scope.task_ids contains duplicates")
    canonical = canonical_task_keys(ids)
    digest = tasks_digest(canonical)
    count = scope.get("task_count")
    if isinstance(count, bool) or not isinstance(count, int):
        problems.append("partial report scope.task_count missing/invalid")
    elif count != len(ids):
        problems.append(f"partial report scope.task_count {count} != {len(ids)} declared task ids")
    if scope.get("task_ids_digest") != digest:
        problems.append("partial report scope.task_ids_digest does not match scope.task_ids")
    kind = scope.get("kind")
    if kind is not None and (not isinstance(kind, str) or not kind.strip()):
        problems.append("partial report scope.kind is empty/not a string")

    tasks = tasks_doc.get("tasks", {}) if isinstance(tasks_doc, dict) else {}
    task_ids = {str(x) for x in tasks.keys()} if isinstance(tasks, dict) else set()
    compat_ids = set()
    if isinstance(compat_doc, dict):
        for q in compat_doc.get("quests", []) or []:
            if isinstance(q, dict) and q.get("task_id") is not None:
                compat_ids.add(str(q["task_id"]))
    universe_ids = task_ids | compat_ids
    info["universe_task_count"] = len(universe_ids)
    if universe_ids:
        unknown = sorted(set(ids) - universe_ids)
        info["unknown_scope_ids"] = unknown
        if unknown:
            problems.append(f"partial report scope names tasks outside universe: {unknown[:10]}")
        uni_count = scope.get("universe_task_count")
        if isinstance(uni_count, bool) or not isinstance(uni_count, int):
            problems.append("partial report scope.universe_task_count missing/invalid")
        elif uni_count != len(universe_ids):
            problems.append(
                f"partial report scope.universe_task_count {uni_count} != {len(universe_ids)}"
            )
        actual_uni_digest = tasks_digest(universe_ids)
        info["universe_task_ids_digest"] = actual_uni_digest
        if scope.get("universe_task_ids_digest") != actual_uni_digest:
            problems.append("partial report scope.universe_task_ids_digest does not match task universe")
        expected_unrun = universe_ids - set(ids)
        info["unrun_count"] = len(expected_unrun)
        info["unrun_task_ids_digest"] = tasks_digest(expected_unrun)
        unrun = scope.get("unrun")
        if not isinstance(unrun, dict):
            problems.append("partial report scope.unrun missing/not an object")
        else:
            uc = unrun.get("count")
            if isinstance(uc, bool) or not isinstance(uc, int):
                problems.append("partial report scope.unrun.count missing/invalid")
            elif uc != len(expected_unrun):
                problems.append(f"partial report scope.unrun.count {uc} != {len(expected_unrun)}")
            if unrun.get("task_ids_digest") != tasks_digest(expected_unrun):
                problems.append("partial report scope.unrun.task_ids_digest does not match unrun complement")
    info.update({
        "valid": not problems,
        "kind": kind if isinstance(kind, str) else None,
        "task_ids": canonical,
        "task_count": len(canonical),
        "task_ids_digest": digest,
    })
    return info


def parse_provisional_compatibility(row, warnings=None):
    """Surface provisional-compatibility entries attached to a result row.

    These entries are informational and can never upgrade a quest to natural,
    fixture-free, or real-client verified conformance.
    """
    if not isinstance(row, dict) or "provisional_compatibility" not in row:
        return []
    raw = row.get("provisional_compatibility")
    source = str(row.get("task_id")) if row.get("task_id") is not None else "?"
    if raw is None:
        return []
    if not isinstance(raw, list):
        if warnings is not None:
            warnings.append(f"row {source} provisional_compatibility is not a list; ignored")
        return []
    out = []
    for idx, item in enumerate(raw):
        if not isinstance(item, dict):
            if warnings is not None:
                warnings.append(f"row {source} provisional_compatibility[{idx}] is not an object; ignored")
            continue
        tid = item.get("task_id")
        if tid is None:
            if warnings is not None:
                warnings.append(f"row {source} provisional_compatibility[{idx}] missing task_id; ignored")
            continue
        conformance = item.get("conformance_verified")
        if conformance is True and warnings is not None:
            warnings.append(
                f"row {source} provisional_compatibility entry for task {tid} claims "
                "conformance_verified=true; provisional metadata is not conformance evidence"
            )
        out.append({
            "task_id": str(tid),
            "character_id": item.get("character_id"),
            "character_name": item.get("character_name"),
            "mechanism": item.get("mechanism"),
            "server_behavior": item.get("server_behavior"),
            "conformance_verified": conformance if isinstance(conformance, bool) else False,
            "counts_as_conformance": False,
            "note": str(item.get("note") or ""),
            "source_report_task": source,
        })
    return out


def explicit_completion_fixtures(row, warnings=None):
    """Declared completion-affecting fixture kinds/flag from a passed result row."""
    out = []
    if not isinstance(row, dict):
        return out
    if row.get("fixture_assisted") is True:
        out.append("fixture_assisted_flag")
    for field in EXPLICIT_COMPLETION_FIXTURE_FIELDS:
        if field not in row:
            continue
        val = row.get(field)
        if val is None or val is False:
            continue
        if isinstance(val, str):
            if val.strip():
                out.append(val.strip())
        elif isinstance(val, (list, tuple)):
            for item in val:
                if item is None or item is False:
                    continue
                s = str(item).strip()
                if s:
                    out.append(s)
        elif isinstance(val, dict):
            for item in val:
                s = str(item).strip()
                if s:
                    out.append(s)
        elif val is True:
            out.append(field)
        elif warnings is not None:
            warnings.append(
                f"result row {row.get('task_id')} field {field} has unrecognized fixture declaration {val!r}; ignored"
            )
    # Structured fixture-write provenance (driver schema): honor entries tagged
    # completion_affecting=true; setup-only writes are reported separately by the
    # driver in setup_fixture_kinds and do not make a pass fixture-assisted.
    for source in ("fixture_writes",):
        writes = row.get(source)
        if isinstance(writes, list):
            for w in writes:
                if isinstance(w, dict) and w.get("completion_affecting") is True:
                    kind = str(w.get("kind") or "").strip()
                    if kind:
                        out.append(kind)
    prov = row.get("fixture_provenance")
    if isinstance(prov, dict) and isinstance(prov.get("fixture_writes"), list):
        for w in prov["fixture_writes"]:
            if isinstance(w, dict) and w.get("completion_affecting") is True:
                kind = str(w.get("kind") or "").strip()
                if kind:
                    out.append(kind)
    seen = set()
    uniq = []
    for kind in out:
        if kind not in seen:
            seen.add(kind)
            uniq.append(kind)
    return uniq


def passed_metadata_problems(row):
    """Required provenance metadata fields absent/malformed on a passed row."""
    problems = []
    vc = row.get("verification_category") if isinstance(row, dict) else None
    if not isinstance(vc, str) or not vc.strip():
        problems.append("verification_category")
    if not isinstance(row, dict) or "seeded_prerequisites" not in row or not isinstance(
        row.get("seeded_prerequisites"), list
    ):
        problems.append("seeded_prerequisites")
    return problems


def _is_int_value(value):
    return isinstance(value, int) and not isinstance(value, bool)


def validate_ordered_world_time_evidence(row, runtime, audit_result):
    """Validate observed ordered_20012 evidence against authored expectations.

    Re-derives the expected wait identity/target/step from the independent
    static mirror and checks row-level world_time_driver/world_time_waits,
    clock/step/reconnect evidence, row finish/reconnect flags, baseline
    world_time_seed marker and absence of a legacy seed write.  Returns a dict
    with problems, missing/invalid flags, expected mode/waits and verification
    result.  Missing or tampered evidence is never accepted as natural.
    """
    missing = []
    invalid = []
    wt_info = audit_result.get("world_time") if isinstance(audit_result, dict) else None
    expected_waits = []
    if not isinstance(wt_info, dict) or wt_info.get("mode") != WORLD_TIME_DRIVER_ORDERED:
        invalid.append("static audit does not derive ordered_20012 world-time mode for this task")
        wt_info = {}
    else:
        expected_waits = [
            w for w in (wt_info.get("waits") or []) if isinstance(w, dict)
        ]
        if not expected_waits:
            invalid.append("static audit has no expected ordered world-time wait")

    if not isinstance(row, dict):
        missing.append("result row unavailable")
        row = {}
    driver = row.get("world_time_driver")
    if "world_time_driver" not in row or driver in (None, ""):
        missing.append("row world_time_driver missing")
    elif driver != WORLD_TIME_DRIVER_ORDERED:
        invalid.append(
            f"row world_time_driver {driver!r} is not {WORLD_TIME_DRIVER_ORDERED!r}"
        )
    if row.get("world_time_fallback_reason") not in (None, ""):
        invalid.append(
            "row world_time_fallback_reason must be null/empty in ordered_20012 mode, "
            f"got {row.get('world_time_fallback_reason')!r}"
        )

    raw_waits = row.get("world_time_waits")
    if "world_time_waits" not in row or raw_waits is None:
        missing.append("row world_time_waits missing")
        awaits = []
    elif not isinstance(raw_waits, list):
        invalid.append("row world_time_waits is not a list")
        awaits = []
    else:
        awaits = raw_waits
        if not awaits:
            missing.append("row world_time_waits empty")
    if awaits and expected_waits and len(awaits) != len(expected_waits):
        invalid.append(
            f"row world_time_waits count {len(awaits)} != expected {len(expected_waits)}"
        )

    for field, expected in (
        ("finish", True),
        ("persisted_finish", True),
        ("reconnect_checked", True),
        ("reconnect_unchanged", True),
        ("reconnect_duplicate_finish", False),
    ):
        if field not in row:
            missing.append(f"row {field} missing")
        elif row.get(field) is not expected:
            invalid.append(
                f"row {field} is {row.get(field)!r}, expected {expected!r}"
            )

    baseline = runtime.get("baseline_defaults") if isinstance(runtime, dict) else None
    if not isinstance(baseline, dict):
        missing.append("baseline_defaults unavailable for ordered world-time provenance")
    else:
        if "world_time_seed" not in baseline:
            missing.append("baseline world_time_seed marker missing")
        elif baseline.get("world_time_seed") != WORLD_TIME_SEED_ABSENT_MARKER:
            invalid.append(
                "baseline world_time_seed is not the ordered 20012 absent marker "
                f"({baseline.get('world_time_seed')!r})"
            )
        if "world_time_default" in baseline:
            invalid.append("baseline world_time_default present in ordered_20012 mode")
    if isinstance(runtime, dict):
        for write in runtime.get("writes") or []:
            if isinstance(write, dict) and write.get("kind") == "pre_seeded_world_time_type26":
                invalid.append(
                    "ordered_20012 row contains a pre_seeded_world_time_type26 fixture write"
                )
                break

    expected_by_key = {
        (str(w.get("owner")), str(w.get("action_id"))): w
        for w in expected_waits
    }
    matched_expected = set()
    for idx, wait in enumerate(awaits):
        if not isinstance(wait, dict):
            invalid.append(f"world_time_waits[{idx}] is not an object")
            continue
        for field in ("action_id", "owner", "role"):
            if field not in wait or wait.get(field) in (None, ""):
                missing.append(f"world_time_waits[{idx}].{field} missing")
        key = (str(wait.get("owner")), str(wait.get("action_id")))
        exp = expected_by_key.get(key)
        if exp is None:
            invalid.append(
                f"world_time_waits[{idx}] action {wait.get('action_id')!r} owner "
                f"{wait.get('owner')!r} does not match authored ordered wait"
            )
            exp = expected_waits[0] if len(expected_waits) == 1 else None
        else:
            matched_expected.add(key)
        target_val = wait.get("target_minute") if _is_int_value(wait.get("target_minute")) else None
        if exp is not None:
            if "role" in wait and str(wait.get("role")) != str(exp.get("role")):
                invalid.append(
                    f"world_time_waits[{idx}].role {wait.get('role')!r} != "
                    f"expected {exp.get('role')!r}"
                )
            if _is_int_value(exp.get("target_minute")):
                target_val = exp.get("target_minute")
            for field in (
                "target_minute", "request_cmd", "wait_step_id",
                "wait_step_idx", "next_step_id",
            ):
                if field not in wait:
                    missing.append(f"world_time_waits[{idx}].{field} missing")
                    continue
                val = wait.get(field)
                expv = exp.get(field)
                if field in ("target_minute", "request_cmd", "wait_step_idx"):
                    if not _is_int_value(val) or val != expv:
                        invalid.append(
                            f"world_time_waits[{idx}].{field} {val!r} != expected {expv!r}"
                        )
                elif val != expv:
                    invalid.append(
                        f"world_time_waits[{idx}].{field} {val!r} != expected {expv!r}"
                    )
        for field in (
            "reply_20013", "reply_20013_before_10302",
            "wait_action_progress_1", "step_advanced_in_row",
            "persisted_finished", "persisted_past_wait",
            "persisted_clock_exact", "persisted_clock_anchor",
            "reconnect_checked", "reconnect_state_unchanged",
            "reconnect_clock_safe",
        ):
            if field not in wait:
                missing.append(f"world_time_waits[{idx}].{field} missing")
            elif wait.get(field) is not True:
                invalid.append(f"world_time_waits[{idx}].{field} is not true")
        for field in ("row_task_updates", "row_task_update_actions"):
            if field not in wait:
                missing.append(f"world_time_waits[{idx}].{field} missing")
            elif not isinstance(wait.get(field), list):
                invalid.append(f"world_time_waits[{idx}].{field} is not a list")

        if "slip_echo" not in wait:
            missing.append(f"world_time_waits[{idx}].slip_echo missing")
        else:
            slip = wait.get("slip_echo")
            if not _is_int_value(slip) or target_val is None or slip != target_val:
                invalid.append(
                    f"world_time_waits[{idx}].slip_echo {slip!r} != target {target_val!r}"
                )

        clock = wait.get("persisted_clock")
        if "persisted_clock" not in wait:
            missing.append(f"world_time_waits[{idx}].persisted_clock missing")
            clock = None
        elif not _is_int_value(clock) or target_val is None or clock % 1440 != target_val:
            invalid.append(
                f"world_time_waits[{idx}].persisted_clock {clock!r} != target minute {target_val!r}"
            )
        if "persisted_clock_forward_delta" not in wait:
            missing.append(f"world_time_waits[{idx}].persisted_clock_forward_delta missing")
        else:
            pdelta = wait.get("persisted_clock_forward_delta")
            expected_delta = (
                (clock - target_val) % 1440
                if _is_int_value(clock) and target_val is not None else None
            )
            if not _is_int_value(pdelta) or pdelta != expected_delta:
                invalid.append(
                    f"world_time_waits[{idx}].persisted_clock_forward_delta {pdelta!r} "
                    f"does not match persisted clock/target ({expected_delta!r})"
                )
        if "persisted_step_idx" not in wait:
            missing.append(f"world_time_waits[{idx}].persisted_step_idx missing")
        elif wait.get("persisted_step_idx") is not None and not _is_int_value(wait.get("persisted_step_idx")):
            invalid.append(f"world_time_waits[{idx}].persisted_step_idx is not an integer/null")
        if "persisted_task_id" in wait:
            ptid = wait.get("persisted_task_id")
            if ptid is not None and not isinstance(ptid, (str, int)):
                invalid.append(f"world_time_waits[{idx}].persisted_task_id invalid")
            elif ptid is not None and str(ptid) != str(wait.get("owner")):
                invalid.append(
                    f"world_time_waits[{idx}].persisted_task_id {ptid!r} != owner {wait.get('owner')!r}"
                )

        if "reconnect_clock" not in wait:
            missing.append(f"world_time_waits[{idx}].reconnect_clock missing")
        else:
            rclock = wait.get("reconnect_clock")
            if not _is_int_value(rclock):
                invalid.append(f"world_time_waits[{idx}].reconnect_clock is not an integer")
            else:
                if "reconnect_clock_forward_delta" not in wait:
                    missing.append(f"world_time_waits[{idx}].reconnect_clock_forward_delta missing")
                else:
                    rdelta = wait.get("reconnect_clock_forward_delta")
                    expected_rdelta = (
                        (rclock - target_val) % 1440 if target_val is not None else None
                    )
                    if not _is_int_value(rdelta) or rdelta != expected_rdelta:
                        invalid.append(
                            f"world_time_waits[{idx}].reconnect_clock_forward_delta {rdelta!r} "
                            f"does not match reconnect clock/target ({expected_rdelta!r})"
                        )
                    elif rdelta > WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES:
                        invalid.append(
                            f"world_time_waits[{idx}].reconnect_clock_forward_delta {rdelta} "
                            f"exceeds {WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES}m limit"
                        )

    if expected_waits:
        for key in expected_by_key:
            if key not in matched_expected:
                missing.append(
                    f"world_time_waits missing authored wait action {key[1]} owner {key[0]}"
                )

    problems = missing + invalid
    return {
        "problems": problems,
        "present": bool(problems),
        "missing": bool(missing),
        "invalid": bool(invalid),
        "verified": not problems,
        "expected_mode": wt_info.get("mode"),
        "expected_waits": expected_waits,
        "reported_driver": driver,
        "reported_waits": awaits,
        "reported_fallback_reason": row.get("world_time_fallback_reason"),
    }


def _normalize_pair_list(value):
    """Normalize a list of [id, count] pairs to int tuples, or None if malformed."""
    if not isinstance(value, list):
        return None
    out = []
    for entry in value:
        if not isinstance(entry, (list, tuple)) or len(entry) != 2:
            return None
        a, b = entry
        if isinstance(a, bool) or isinstance(b, bool):
            return None
        if not isinstance(a, int) or not isinstance(b, int):
            return None
        out.append((a, b))
    return out


def validate_item_handin_evidence(row, runtime, audit_result):
    """Validate observed ordered_type1_type2 item hand-in evidence against authored data.

    Re-derives the expected hand-in action identity, cost, earlier type1 reward
    grants, wait step and next step from the independent static mirror and
    checks row-level item_handin_driver/item_handin_waits, grant and
    spend evidence (10304 ack, 10212 reason-10 grant / reason-31 zero-count
    spend, 10217 source-10 award), 10302 step advance, persisted empty cost
    bag, row finish/reconnect flags, baseline inventory_handin_seed marker and
    absence of a legacy seed write.  Returns a dict with problems,
    missing/invalid flags, expected mode/events and verification result.
    Missing or tampered evidence is never accepted as natural.
    """
    missing = []
    invalid = []
    ih_info = audit_result.get("item_handin") if isinstance(audit_result, dict) else None
    expected_events = []
    if not isinstance(ih_info, dict) or ih_info.get("mode") != ITEM_HANDIN_DRIVER_ORDERED:
        invalid.append("static audit does not derive ordered item hand-in mode for this task")
        ih_info = {}
    else:
        expected_events = [
            e for e in (ih_info.get("events") or []) if isinstance(e, dict)
        ]
        if not expected_events:
            invalid.append("static audit has no expected ordered item hand-in event")

    if not isinstance(row, dict):
        missing.append("result row unavailable")
        row = {}
    driver = row.get("item_handin_driver")
    if "item_handin_driver" not in row or driver in (None, ""):
        missing.append("row item_handin_driver missing")
    elif driver != ITEM_HANDIN_DRIVER_ORDERED:
        invalid.append(
            f"row item_handin_driver {driver!r} is not {ITEM_HANDIN_DRIVER_ORDERED!r}"
        )
    if row.get("item_handin_fallback_reason") not in (None, ""):
        invalid.append(
            "row item_handin_fallback_reason must be null/empty in ordered item "
            f"hand-in mode, got {row.get('item_handin_fallback_reason')!r}"
        )

    raw_events = row.get("item_handin_waits")
    if "item_handin_waits" not in row or raw_events is None:
        missing.append("row item_handin_waits missing")
        events = []
    elif not isinstance(raw_events, list):
        invalid.append("row item_handin_waits is not a list")
        events = []
    else:
        events = raw_events
        if not events:
            missing.append("row item_handin_waits empty")
    if events and expected_events and len(events) != len(expected_events):
        invalid.append(
            f"row item_handin_waits count {len(events)} != expected {len(expected_events)}"
        )

    for field, expected in (
        ("finish", True),
        ("persisted_finish", True),
        ("reconnect_checked", True),
        ("reconnect_unchanged", True),
        ("reconnect_duplicate_finish", False),
    ):
        if field not in row:
            missing.append(f"row {field} missing")
        elif row.get(field) is not expected:
            invalid.append(
                f"row {field} is {row.get(field)!r}, expected {expected!r}"
            )

    baseline = runtime.get("baseline_defaults") if isinstance(runtime, dict) else None
    if not isinstance(baseline, dict):
        missing.append("baseline_defaults unavailable for ordered item hand-in provenance")
    else:
        if "inventory_handin_seed" not in baseline:
            missing.append("baseline inventory_handin_seed marker missing")
        elif baseline.get("inventory_handin_seed") != ITEM_HANDIN_SEED_ABSENT_MARKER:
            invalid.append(
                "baseline inventory_handin_seed is not the ordered hand-in absent marker "
                f"({baseline.get('inventory_handin_seed')!r})"
            )
    if isinstance(runtime, dict):
        for write in runtime.get("writes") or []:
            if isinstance(write, dict) and write.get("kind") == "pre_seeded_inventory_type2_3":
                invalid.append(
                    "ordered item hand-in row contains a pre_seeded_inventory_type2_3 fixture write"
                )
                break

    expected_by_key = {
        (str(e.get("owner")), str(e.get("action_id"))): e
        for e in expected_events
    }
    matched_expected = set()
    for idx, ev in enumerate(events):
        if not isinstance(ev, dict):
            invalid.append(f"item_handin_waits[{idx}] is not an object")
            continue
        for field in ("action_id", "owner", "role"):
            if field not in ev or ev.get(field) in (None, ""):
                missing.append(f"item_handin_waits[{idx}].{field} missing")
        key = (str(ev.get("owner")), str(ev.get("action_id")))
        exp = expected_by_key.get(key)
        if exp is None:
            invalid.append(
                f"item_handin_waits[{idx}] action {ev.get('action_id')!r} owner "
                f"{ev.get('owner')!r} does not match authored ordered hand-in"
            )
            exp = expected_events[0] if len(expected_events) == 1 else None
        else:
            matched_expected.add(key)
        if exp is not None:
            if "role" in ev and str(ev.get("role")) != str(exp.get("role")):
                invalid.append(
                    f"item_handin_waits[{idx}].role {ev.get('role')!r} != "
                    f"expected {exp.get('role')!r}"
                )
            for field in ("request_cmd", "wait_step_idx"):
                if field not in ev:
                    missing.append(f"item_handin_waits[{idx}].{field} missing")
                    continue
                val = ev.get(field)
                expv = exp.get(field)
                if not _is_int_value(val) or val != expv:
                    invalid.append(
                        f"item_handin_waits[{idx}].{field} {val!r} != expected {expv!r}"
                    )
            for field in ("wait_step_id", "next_step_id"):
                if field not in ev:
                    missing.append(f"item_handin_waits[{idx}].{field} missing")
                    continue
                if ev.get(field) != exp.get(field):
                    invalid.append(
                        f"item_handin_waits[{idx}].{field} {ev.get(field)!r} != "
                        f"expected {exp.get(field)!r}"
                    )
            if "cost" not in ev:
                missing.append(f"item_handin_waits[{idx}].cost missing")
            else:
                ev_cost = _normalize_pair_list(ev.get("cost"))
                exp_cost = _normalize_pair_list(exp.get("cost"))
                if ev_cost is None or exp_cost is None or ev_cost != exp_cost:
                    invalid.append(
                        f"item_handin_waits[{idx}].cost {ev.get('cost')!r} != "
                        f"expected {exp.get('cost')!r}"
                    )

            # Earlier type1 reward grant evidence (real 10303/10304 ack plus
            # 10212 reason-10 bag grant and 10217 source-10 award frames).
            raw_grants = ev.get("grant_events")
            if "grant_events" not in ev or raw_grants is None:
                missing.append(f"item_handin_waits[{idx}].grant_events missing")
                raw_grants = []
            elif not isinstance(raw_grants, list):
                invalid.append(f"item_handin_waits[{idx}].grant_events is not a list")
                raw_grants = []
            exp_grants = exp.get("grants") if isinstance(exp, dict) else []
            if not isinstance(exp_grants, list):
                exp_grants = []
            if raw_grants and exp_grants and len(raw_grants) != len(exp_grants):
                invalid.append(
                    f"item_handin_waits[{idx}].grant_events count {len(raw_grants)} "
                    f"!= expected {len(exp_grants)}"
                )
            expected_grants_by_id = {
                str(g.get("action_id")): g
                for g in exp_grants if isinstance(g, dict)
            }
            matched_grants = set()
            for gidx, ge in enumerate(raw_grants):
                if not isinstance(ge, dict):
                    invalid.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}] is not an object"
                    )
                    continue
                gaid = ge.get("action_id")
                if gaid in (None, ""):
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].action_id missing"
                    )
                gexp = expected_grants_by_id.get(str(gaid))
                if gexp is None:
                    invalid.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}] action "
                        f"{gaid!r} does not match an authored earlier type1 grant"
                    )
                    continue
                matched_grants.add(str(gaid))
                if "items" not in ge:
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].items missing"
                    )
                else:
                    ge_items = _normalize_pair_list(ge.get("items"))
                    gexp_items = _normalize_pair_list(gexp.get("items"))
                    if ge_items is None or gexp_items is None or ge_items != gexp_items:
                        invalid.append(
                            f"item_handin_waits[{idx}].grant_events[{gidx}].items "
                            f"{ge.get('items')!r} != expected {gexp.get('items')!r}"
                        )
                if "step_id" not in ge:
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].step_id missing"
                    )
                elif ge.get("step_id") != gexp.get("step_id"):
                    invalid.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].step_id "
                        f"{ge.get('step_id')!r} != expected {gexp.get('step_id')!r}"
                    )
                if "step_idx" not in ge:
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].step_idx missing"
                    )
                elif not _is_int_value(ge.get("step_idx")) or ge.get("step_idx") != gexp.get("step_idx"):
                    invalid.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].step_idx "
                        f"{ge.get('step_idx')!r} != expected {gexp.get('step_idx')!r}"
                    )
                if "ack_result" not in ge:
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].ack_result missing"
                    )
                elif not _is_int_value(ge.get("ack_result")) or ge.get("ack_result") != 0:
                    invalid.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].ack_result "
                        f"{ge.get('ack_result')!r} != 0"
                    )
                if "ack_progress" not in ge:
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].ack_progress missing"
                    )
                elif not _is_int_value(ge.get("ack_progress")) or ge.get("ack_progress") < 1:
                    invalid.append(
                        f"item_handin_waits[{idx}].grant_events[{gidx}].ack_progress "
                        f"{ge.get('ack_progress')!r} < 1"
                    )
                for flag in ("ack_10304", "bag_change_10212", "award_10217"):
                    if flag not in ge:
                        missing.append(
                            f"item_handin_waits[{idx}].grant_events[{gidx}].{flag} missing"
                        )
                    elif ge.get(flag) is not True:
                        invalid.append(
                            f"item_handin_waits[{idx}].grant_events[{gidx}].{flag} is not true"
                        )
            for gaid in expected_grants_by_id:
                if gaid not in matched_grants:
                    missing.append(
                        f"item_handin_waits[{idx}].grant_events missing authored grant action {gaid}"
                    )

        for flag in (
            "ack_10304", "spend_frame_10212", "step_advanced_in_row",
            "persisted_finished", "persisted_past_wait", "persisted_cost_items_zero",
        ):
            if flag not in ev:
                missing.append(f"item_handin_waits[{idx}].{flag} missing")
            elif ev.get(flag) is not True:
                invalid.append(f"item_handin_waits[{idx}].{flag} is not true")
        for field in ("ack_result",):
            if field not in ev:
                missing.append(f"item_handin_waits[{idx}].{field} missing")
            elif not _is_int_value(ev.get(field)) or ev.get(field) != 0:
                invalid.append(
                    f"item_handin_waits[{idx}].{field} {ev.get(field)!r} != 0"
                )
        if "ack_progress" not in ev:
            missing.append(f"item_handin_waits[{idx}].ack_progress missing")
        elif not _is_int_value(ev.get("ack_progress")) or ev.get("ack_progress") < 1:
            invalid.append(
                f"item_handin_waits[{idx}].ack_progress {ev.get('ack_progress')!r} < 1"
            )
        for field in (
            "row_task_updates", "row_task_update_actions", "spend_observed",
            "seeded_cost_items", "persisted_cost_items",
        ):
            if field not in ev:
                missing.append(f"item_handin_waits[{idx}].{field} missing")
            elif not isinstance(ev.get(field), list):
                invalid.append(f"item_handin_waits[{idx}].{field} is not a list")

        # No cost item may be pre-seeded; ordered mode requires the real grant
        # pipeline to supply and the real hand-in to consume every cost item.
        if "cost_items_pre_seeded" not in ev:
            missing.append(f"item_handin_waits[{idx}].cost_items_pre_seeded missing")
        elif ev.get("cost_items_pre_seeded") is not False:
            invalid.append(
                f"item_handin_waits[{idx}].cost_items_pre_seeded is not false"
            )
        if isinstance(ev.get("seeded_cost_items"), list) and ev.get("seeded_cost_items"):
            invalid.append(
                f"item_handin_waits[{idx}].seeded_cost_items is non-empty "
                f"({ev.get('seeded_cost_items')!r})"
            )

        exp_cost = None
        if isinstance(exp, dict):
            exp_cost = _normalize_pair_list(exp.get("cost"))

        # Actual 10212 reason-31 spend frames: every cost item must appear with
        # zero remaining count (proto3 omits zero counts as 0).
        if isinstance(ev.get("spend_observed"), list):
            spend_obs = _normalize_pair_list(ev.get("spend_observed"))
            if spend_obs is None:
                invalid.append(
                    f"item_handin_waits[{idx}].spend_observed contains malformed entries"
                )
            elif exp_cost is not None:
                cost_counts = dict(exp_cost)
                for iid, _cnt in exp_cost:
                    if (iid, 0) not in spend_obs:
                        invalid.append(
                            f"item_handin_waits[{idx}].spend_observed missing "
                            f"zero-count reason-31 spend frame for item {iid}"
                        )
                for iid, cnt in spend_obs:
                    if iid in cost_counts and cnt != 0:
                        invalid.append(
                            f"item_handin_waits[{idx}].spend_observed item {iid} "
                            f"shows count {cnt}, expected 0"
                        )

        # Persisted bag must contain every cost item at zero count.
        if isinstance(ev.get("persisted_cost_items"), list) and exp_cost is not None:
            persisted_items = _normalize_pair_list(ev.get("persisted_cost_items"))
            if persisted_items is None:
                invalid.append(
                    f"item_handin_waits[{idx}].persisted_cost_items malformed"
                )
            else:
                persisted_map = {}
                for iid, cnt in persisted_items:
                    persisted_map[iid] = persisted_map.get(iid, 0) + cnt
                if set(persisted_map) != {iid for iid, _ in exp_cost}:
                    invalid.append(
                        f"item_handin_waits[{idx}].persisted_cost_items "
                        f"{ev.get('persisted_cost_items')!r} does not match cost items "
                        f"{[[i, c] for i, c in exp_cost]!r}"
                    )
                for iid, _cnt in exp_cost:
                    if persisted_map.get(iid) != 0:
                        invalid.append(
                            f"item_handin_waits[{idx}].persisted_cost_items item "
                            f"{iid} is not zero ({persisted_map.get(iid)!r})"
                        )

        # 10302 step advance must be evidenced by the reported owner updates.
        if isinstance(ev.get("row_task_updates"), list):
            owner = str(ev.get("owner") or (exp or {}).get("owner") or "")
            next_step = (exp or {}).get("next_step_id")
            valid_upds = []
            malformed = False
            for u in ev.get("row_task_updates"):
                if not isinstance(u, (list, tuple)) or len(u) < 3:
                    malformed = True
                    continue
                valid_upds.append(u)
            if malformed:
                invalid.append(
                    f"item_handin_waits[{idx}].row_task_updates contains malformed entries"
                )
            else:
                owner_upds = [u for u in valid_upds if str(u[0]) == owner]
                advanced = any(_int_or_none(u[2]) == 2 for u in owner_upds) or (
                    next_step is not None
                    and any(str(u[1]) == str(next_step) for u in owner_upds)
                )
                if not advanced:
                    invalid.append(
                        f"item_handin_waits[{idx}].row_task_updates do not show a "
                        "10302 step advance/FINISH for the owner"
                    )
        if isinstance(ev.get("row_task_update_actions"), list):
            for t in ev.get("row_task_update_actions"):
                if not isinstance(t, (list, tuple)) or len(t) < 3 or not isinstance(t[2], list):
                    invalid.append(
                        f"item_handin_waits[{idx}].row_task_update_actions contains malformed entries"
                    )
                    break

        if "persisted_step_idx" not in ev:
            missing.append(f"item_handin_waits[{idx}].persisted_step_idx missing")
        elif ev.get("persisted_step_idx") is not None and not _is_int_value(ev.get("persisted_step_idx")):
            invalid.append(
                f"item_handin_waits[{idx}].persisted_step_idx is not an integer/null"
            )
        exp_role = (exp or {}).get("role")
        if exp_role == "main" and "persisted_task_id" not in ev:
            missing.append(f"item_handin_waits[{idx}].persisted_task_id missing")
        if "persisted_task_id" in ev:
            ptid = ev.get("persisted_task_id")
            if ptid is not None and not isinstance(ptid, (str, int)):
                invalid.append(
                    f"item_handin_waits[{idx}].persisted_task_id invalid"
                )
            elif isinstance(ptid, bool):
                invalid.append(
                    f"item_handin_waits[{idx}].persisted_task_id invalid"
                )

        # Persisted progression must be internally coherent: a row that claims
        # past-wait without finish must show a later step or a task switch.
        if exp is not None:
            finished_flag = ev.get("persisted_finished") is True
            past_flag = ev.get("persisted_past_wait") is True
            if past_flag and not finished_flag:
                step_idx_val = ev.get("persisted_step_idx")
                wait_idx = exp.get("wait_step_idx")
                advanced_by_step = (
                    _is_int_value(step_idx_val) and _is_int_value(wait_idx)
                    and step_idx_val > wait_idx
                )
                task_id_val = ev.get("persisted_task_id")
                advanced_by_task = (
                    exp.get("role") == "main" and task_id_val is not None
                    and str(task_id_val) != str(exp.get("owner"))
                )
                if not (advanced_by_step or advanced_by_task):
                    invalid.append(
                        f"item_handin_waits[{idx}].persisted_past_wait claimed "
                        "without finish, later persisted step, or task switch"
                    )

        # Reconnect evidence emitted by the driver: the re-login row must not
        # re-acknowledge the hand-in, re-emit a reason-31 spend frame, or
        # reintroduce cost items, and persisted cost items stay zero.
        for flag in ("reconnect_checked", "reconnect_state_unchanged", "reconnect_cost_items_zero"):
            if flag not in ev:
                missing.append(f"item_handin_waits[{idx}].{flag} missing")
            elif ev.get(flag) is not True:
                invalid.append(f"item_handin_waits[{idx}].{flag} is not true")
        if "reconnect_cost_items" not in ev:
            missing.append(f"item_handin_waits[{idx}].reconnect_cost_items missing")
        elif not isinstance(ev.get("reconnect_cost_items"), list):
            invalid.append(f"item_handin_waits[{idx}].reconnect_cost_items is not a list")
        else:
            reconnect_items = _normalize_pair_list(ev.get("reconnect_cost_items"))
            if reconnect_items is None:
                invalid.append(f"item_handin_waits[{idx}].reconnect_cost_items malformed")
            elif exp_cost is not None:
                reconnect_map = {}
                for iid, cnt in reconnect_items:
                    reconnect_map[iid] = reconnect_map.get(iid, 0) + cnt
                if set(reconnect_map) != {iid for iid, _ in exp_cost}:
                    invalid.append(
                        f"item_handin_waits[{idx}].reconnect_cost_items "
                        f"{ev.get('reconnect_cost_items')!r} does not match cost items "
                        f"{[[i, c] for i, c in exp_cost]!r}"
                    )
                for iid, _cnt in exp_cost:
                    if reconnect_map.get(iid) != 0:
                        invalid.append(
                            f"item_handin_waits[{idx}].reconnect_cost_items item "
                            f"{iid} is not zero ({reconnect_map.get(iid)!r})"
                        )
        if "reconnect_ack_10304_count" not in ev:
            missing.append(f"item_handin_waits[{idx}].reconnect_ack_10304_count missing")
        elif not _is_int_value(ev.get("reconnect_ack_10304_count")) or ev.get("reconnect_ack_10304_count") != 0:
            invalid.append(
                f"item_handin_waits[{idx}].reconnect_ack_10304_count "
                f"{ev.get('reconnect_ack_10304_count')!r} != 0"
            )
        if "reconnect_spend_frame_10212" not in ev:
            missing.append(f"item_handin_waits[{idx}].reconnect_spend_frame_10212 missing")
        elif ev.get("reconnect_spend_frame_10212") is not False:
            invalid.append(
                f"item_handin_waits[{idx}].reconnect_spend_frame_10212 "
                f"{ev.get('reconnect_spend_frame_10212')!r} is not false"
            )

    if expected_events:
        for key in expected_by_key:
            if key not in matched_expected:
                missing.append(
                    f"item_handin_waits missing authored hand-in action {key[1]} owner {key[0]}"
                )

    problems = missing + invalid
    return {
        "problems": problems,
        "present": bool(problems),
        "missing": bool(missing),
        "invalid": bool(invalid),
        "verified": not problems,
        "expected_mode": ih_info.get("mode"),
        "expected_events": expected_events,
        "reported_driver": driver,
        "reported_events": events,
        "reported_fallback_reason": row.get("item_handin_fallback_reason"),
    }


def verify_report(
    results_doc,
    compat_doc=None,
    tasks_doc=None,
    catalog_doc=None,
    npcs_doc=None,
    real_client_doc=None,
    results_label="quest-executable-results.json",
    audit_basis_commit=None,
    gameplay_doc=None,
    progression_doc=None,
):
    """Verify a quest results report and return accounting + integrity details."""
    errors = []
    warnings = []
    if not isinstance(results_doc, dict):
        errors.append("results report is not a JSON object")
        results_doc = {}
    results = results_doc.get("results")
    if not isinstance(results, list):
        errors.append("results report has no results list")
        results = []

    # Index report rows, flagging duplicates/malformed rows.
    result_by_id = {}
    duplicate_result_ids = []
    for idx, row in enumerate(results):
        if not isinstance(row, dict) or row.get("task_id") is None:
            errors.append(f"results row {idx} missing task_id/object; ignored")
            continue
        tid = str(row["task_id"])
        if tid in result_by_id:
            duplicate_result_ids.append(tid)
            errors.append(f"duplicate results row for task {tid}")
            continue
        result_by_id[tid] = row

    compat_by_id = {}
    if isinstance(compat_doc, dict):
        for q in compat_doc.get("quests", []) or []:
            if isinstance(q, dict) and q.get("task_id") is not None:
                compat_by_id[str(q["task_id"])] = q
    elif compat_doc is not None:
        errors.append("compatibility report is not a JSON object")

    tasks = tasks_doc.get("tasks", {}) if isinstance(tasks_doc, dict) else {}
    steps = tasks_doc.get("steps", {}) if isinstance(tasks_doc, dict) else {}
    acts = tasks_doc.get("actions", {}) if isinstance(tasks_doc, dict) else {}

    if tasks_doc is not None and not isinstance(tasks_doc, dict):
        errors.append("tasks data is not a JSON object")
    if catalog_doc is not None and not isinstance(catalog_doc, dict):
        warnings.append("case catalog is not a JSON object; treated as absent")
        catalog_doc = None

    npc_maps = {}
    if isinstance(npcs_doc, dict):
        rows = npcs_doc.get("npcs", npcs_doc)
        if isinstance(rows, dict):
            rows = list(rows.values())
        if isinstance(rows, list):
            for r in rows:
                if isinstance(r, dict) and r.get("id") is not None:
                    try:
                        npc_maps[int(r["id"])] = int(r.get("map_id") or 0)
                    except (TypeError, ValueError):
                        pass

    evidence_types = derive_evidence_types(compat_doc)
    progression_source = "argument" if progression_doc is not None else None
    if progression_doc is None:
        progression_doc = load_pinned_progression_fallback(results_doc)
        if progression_doc is not None:
            progression_source = "pinned_default"
    item_use_types = (
        progression_item_use_types(progression_doc)
        if progression_doc is not None else {}
    )
    verified_rc, failed_rc, _ = normalize_real_client_ledger(real_client_doc, errors, warnings)
    build_assoc = evaluate_build_input_association(results_doc, tasks_doc, compat_doc)
    scope_info = evaluate_partial_scope(results_doc, tasks_doc, compat_doc)
    errors.extend(scope_info["problems"])
    scoped_partial = bool(
        scope_info["declared"]
        and scope_info["valid"]
        and scope_info["unrun_count"] is not None
    )

    all_known_ids = (
        (set(result_by_id) | set(compat_by_id) | set(tasks))
        if isinstance(tasks, dict)
        else (set(result_by_id) | set(compat_by_id))
    )
    if scoped_partial:
        universe = set(scope_info["task_ids"])
    else:
        universe = set(result_by_id) | set(compat_by_id)
        if not compat_by_id and not result_by_id and isinstance(tasks, dict):
            universe |= set(tasks)
    for tid in sorted(verified_rc):
        if tid not in all_known_ids:
            errors.append(f"real-client ledger references unknown task {tid}")
    for tid in sorted(failed_rc):
        if tid not in all_known_ids:
            errors.append(f"real-client ledger references unknown task {tid}")

    # Cross-report integrity.
    if scoped_partial:
        scope_ids = set(scope_info["task_ids"])
        missing_results = sorted(scope_ids - set(result_by_id))
        extra_results = sorted(set(result_by_id) - scope_ids)
        if missing_results:
            errors.append(
                f"scoped partial report missing results for {len(missing_results)} declared task(s): {missing_results[:20]}"
            )
        if extra_results:
            errors.append(
                f"scoped partial report has {len(extra_results)} result row(s) outside declared scope: {extra_results[:20]}"
            )
        unrun_n = scope_info["unrun_count"] if scope_info["unrun_count"] is not None else 0
        warnings.append(
            f"partial report: scope covers {len(scope_ids)} of {len(universe) + unrun_n} tasks; "
            f"{unrun_n} unrun tasks excluded from categories"
        )
    elif compat_by_id:
        missing_results = sorted(set(compat_by_id) - set(result_by_id))
        extra_results = sorted(set(result_by_id) - set(compat_by_id))
        if missing_results and not results_doc.get("partial"):
            errors.append(
                f"{len(missing_results)} compatibility-report quests missing from results: {missing_results[:20]}"
            )
        elif missing_results:
            warnings.append(f"partial report: {len(missing_results)} quests have no result row")
        if extra_results:
            warnings.append(f"{len(extra_results)} result task ids not present in compatibility report: {extra_results[:20]}")
    if isinstance(tasks, dict) and tasks and compat_by_id:
        # data/tasks.json is the authored inventory; mismatch is informational.
        if set(tasks) != set(compat_by_id):
            warnings.append(
                f"tasks.json has {len(tasks)} tasks vs compatibility report {len(compat_by_id)} quests"
            )

    declared_counts = results_doc.get("counts")
    actual_status_counts = collections.Counter(str(r.get("status")) for r in result_by_id.values())
    if isinstance(declared_counts, dict):
        normalized_declared = {str(k): int(v) for k, v in declared_counts.items() if isinstance(v, (int, float))}
        if normalized_declared != dict(actual_status_counts):
            errors.append(
                f"declared counts {normalized_declared} != actual status counts {dict(actual_status_counts)}"
            )
    else:
        warnings.append("results report has no counts object")
    if "generated" not in results_doc:
        warnings.append("results report missing generated timestamp")
    tested_commit_raw = results_doc.get("tested_commit")
    model_commit = audit_basis_commit if audit_basis_commit is not None else FIXTURE_MODEL_COMMIT
    model_commit_display = str(model_commit)
    if not _normalize_commit(tested_commit_raw):
        commit_basis = "missing_tested_commit"
        audit_basis = "missing_tested_commit"
        warnings.append(
            "results report missing tested_commit; static fixture audit findings are inferred only and natural claims stay unknown"
        )
    elif commits_match(tested_commit_raw, model_commit):
        commit_basis = "matched_tested_commit"
        audit_basis = "matched_tested_commit"
    else:
        commit_basis = "commit_mismatch"
        audit_basis = "inferred_current_code"
        warnings.append(
            f"results report tested_commit {tested_commit_raw!r} does not match fixture model commit "
            f"{model_commit_display!r}; static audit of current code cannot prove past writes; natural claims "
            "without complete observed runtime provenance stay unknown (inferred)"
        )
    if results_doc.get("partial"):
        warnings.append("results report is marked partial")

    categories = {c: 0 for c in CATEGORY_ORDER}
    subcategories = collections.Counter()
    fixture_kind_quests = collections.Counter()
    setup_kind_quests = collections.Counter()
    evidence_breakdown = collections.Counter()
    per_quest = []

    passed_total = 0
    meta = {
        "passed_total": 0,
        "passed_missing_verification_category": 0,
        "passed_missing_seeded_prerequisites": 0,
        "declared_natural_driver": 0,
        "declared_seeded_prerequisite": 0,
        "declared_unknown_category": 0,
        "explicit_fixture_declared_passes": 0,
        "audit_available_passed": 0,
        "audit_unavailable_passed": 0,
        "audit_clean_natural": 0,
        "audit_fixture_assisted": 0,
        "audit_basis_commit_mismatch": 0,
        "audit_basis_missing_tested_commit": 0,
        "inferred_clean_natural_claims": 0,
        "inferred_fixture_assisted_claims": 0,
        "mislabeled_natural": 0,
        "natural_claims_missing_audited_seeded_completion": 0,
        "type20_side_activation_quests": 0,
        "runtime_provenance_passed_present": 0,
        "runtime_provenance_passed_complete": 0,
        "runtime_provenance_passed_incomplete": 0,
        "runtime_observed_natural": 0,
        "runtime_observed_fixture_assisted": 0,
        "runtime_build_association_unverified": 0,
        "runtime_static_audit_conflict": 0,
        "runtime_identity_mismatch": 0,
        "runtime_setup_only_passes": 0,
        "runtime_provisional_rows": 0,
        "runtime_provisional_entries": 0,
        "ordered_world_time_rows": 0,
        "ordered_world_time_observed_natural": 0,
        "ordered_world_time_evidence_invalid": 0,
        "ordered_world_time_legacy_fixture": 0,
        "ordered_item_handin_rows": 0,
        "ordered_item_handin_observed_natural": 0,
        "ordered_item_handin_evidence_invalid": 0,
        "ordered_item_handin_legacy_fixture": 0,
    }
    dispositions = collections.Counter()
    mislabeled_ids = []
    inferred_fixture_ids = []
    missing_audit_ids = []
    provisional_hits = []
    provisional_entries = []
    runtime_observed_any = False
    runtime_inferred_any = False

    def audit_for(tid, activate_event3_triggers=False, drive_world_time=False,
                  drive_item_handin=False):
        if not isinstance(tasks_doc, dict) or not tasks:
            return None
        return audit_task_setup(
            tid, tasks, steps, acts, catalog_doc or {}, npc_maps,
            gameplay_doc=gameplay_doc,
            activate_event3_triggers=activate_event3_triggers,
            drive_world_time=drive_world_time,
            drive_item_handin=drive_item_handin,
            item_use_types=item_use_types,
        )

    for tid in sorted(universe, key=lambda x: (len(x), x)):
        row = result_by_id.get(tid)
        status = str(row.get("status") if row else "missing_result")
        reason = str(row.get("reason") or "") if row else "no result row"
        runtime = inspect_runtime_provenance(row) if row and status == "passed" else None
        audit = (
            audit_for(
                tid,
                activate_event3_triggers=bool(runtime and runtime["present"]),
                drive_world_time=bool(runtime and runtime["present"]),
                drive_item_handin=bool(runtime and runtime["present"]),
            )
            if row and status == "passed"
            else None
        )
        trigger_fixture_mentioned = False
        trigger_problems = []
        if row and status == "passed" and _row_has_runtime_fixture_objects(row):
            trigger_fixture_mentioned = row_mentions_event3_trigger_fixture(row, runtime)
            if trigger_fixture_mentioned:
                trigger_problems = validate_event3_trigger_fixture(row, runtime, audit)
        row_provisional = parse_provisional_compatibility(row, warnings) if row else []
        if row_provisional:
            meta["runtime_provisional_rows"] += 1
            meta["runtime_provisional_entries"] += len(row_provisional)
            provisional_entries.extend(row_provisional)
        category = "protocol_unknown_unverified"
        subcategory = ""
        disposition = "unknown"
        detail = None
        fixture_kinds = []
        setup_kinds = []
        inferred_fixture_kinds = []
        declared_fixture_kinds = []
        entry_audit_basis = None
        static_audit_completion = []
        static_audit_setup = []
        declared_vc_raw = row.get("verification_category") if row else None
        declared_vc = declared_vc_raw.strip().lower() if isinstance(declared_vc_raw, str) else None
        declared_seeded = row.get("seeded_prerequisites") if row else None
        world_time_problems = []
        world_time_missing = False
        world_time_invalid = False
        world_time_summary = None
        world_time_verified = False
        inventory_handin_problems = []
        inventory_handin_missing = False
        inventory_handin_invalid = False
        inventory_handin_summary = None
        inventory_handin_verified = False

        if tid in verified_rc:
            category = "real_client_verified"
            subcategory = "verified_ledger"
            disposition = "real_client_ledger_verified"
            detail = verified_rc[tid]
        elif tid in failed_rc:
            category = "protocol_unknown_unverified"
            subcategory = "real_client_failed"
            disposition = "real_client_ledger_failed"
            detail = failed_rc[tid]
        elif row is None:
            category = "protocol_unknown_unverified"
            subcategory = "missing_result"
            disposition = "unknown"
            detail = "no results row for compatibility-report quest"
        elif status == "passed":
            passed_total += 1
            problems = passed_metadata_problems(row)
            declared_fixture_kinds = explicit_completion_fixtures(row, warnings)
            runtime_present = bool(runtime and runtime["present"])
            runtime_complete = bool(runtime_present and runtime["complete"])
            if problems:
                if "verification_category" in problems:
                    meta["passed_missing_verification_category"] += 1
                if "seeded_prerequisites" in problems:
                    meta["passed_missing_seeded_prerequisites"] += 1
                category = "protocol_unknown_unverified"
                subcategory = "incomplete_metadata"
                disposition = "incomplete_provenance"
                detail = "passed row lacks valid provenance field(s): " + ", ".join(problems)
            elif trigger_fixture_mentioned and trigger_problems:
                category = "protocol_unknown_unverified"
                if runtime and runtime["present"] and not runtime["complete"]:
                    subcategory = "runtime_provenance_incomplete"
                    disposition = "incomplete_provenance"
                else:
                    meta["runtime_static_audit_conflict"] += 1
                    subcategory = "runtime_provenance_static_conflict"
                    disposition = "incoherent_provenance"
                detail = (
                    "Event=3 trigger fixture validation failed: "
                    + "; ".join(trigger_problems[:8])
                )
            elif (
                tid in ORDERED_WORLD_TIME_TASKS
                and runtime_present
                and (
                    (
                        row.get("world_time_driver") == WORLD_TIME_DRIVER_ORDERED
                        and (
                            declared_fixture_kinds or declared_seeded
                            or declared_vc in FIXTURE_CATEGORIES
                        )
                    )
                    or (
                        "world_time_driver" in row
                        and row.get("world_time_driver") not in (
                            None, WORLD_TIME_DRIVER_ORDERED, WORLD_TIME_DRIVER_LEGACY,
                        )
                    )
                )
            ):
                meta["ordered_world_time_evidence_invalid"] += 1
                category = "protocol_unknown_unverified"
                subcategory = "ordered_world_time_provenance_conflict"
                disposition = "incoherent_provenance"
                detail = (
                    "ordered 20012 world-time row has contradictory driver/fixture "
                    f"provenance: world_time_driver={row.get('world_time_driver')!r}, "
                    f"fixture_assisted={row.get('fixture_assisted')!r}, "
                    f"declared_seeded={declared_seeded!r}, "
                    f"declared_completion_fixtures={declared_fixture_kinds!r}"
                )
                world_time_problems = [detail]
                world_time_invalid = True
            elif (
                tid in ORDERED_ITEM_HANDIN_TASKS
                and runtime_present
                and (
                    (
                        row.get("item_handin_driver") == ITEM_HANDIN_DRIVER_ORDERED
                        and (
                            declared_fixture_kinds or declared_seeded
                            or declared_vc in FIXTURE_CATEGORIES
                        )
                    )
                    or (
                        "item_handin_driver" in row
                        and row.get("item_handin_driver") not in (
                            None, ITEM_HANDIN_DRIVER_ORDERED, ITEM_HANDIN_DRIVER_LEGACY,
                        )
                    )
                )
            ):
                meta["ordered_item_handin_evidence_invalid"] += 1
                category = "protocol_unknown_unverified"
                subcategory = "ordered_item_handin_provenance_conflict"
                disposition = "incoherent_provenance"
                detail = (
                    "ordered 10303 item hand-in row has contradictory driver/fixture "
                    f"provenance: item_handin_driver={row.get('item_handin_driver')!r}, "
                    f"fixture_assisted={row.get('fixture_assisted')!r}, "
                    f"declared_seeded={declared_seeded!r}, "
                    f"declared_completion_fixtures={declared_fixture_kinds!r}"
                )
                inventory_handin_problems = [detail]
                inventory_handin_invalid = True
            elif declared_vc in NATURAL_CATEGORIES and declared_seeded:
                category = "protocol_fixture_assisted"
                subcategory = "contradictory_metadata"
                disposition = "declared_fixture"
                detail = "declared natural but seeded_prerequisites is non-empty"
                if runtime_complete:
                    fixture_kinds = list(runtime["completion_fixture_kinds"])
                    setup_kinds = list(runtime["setup_fixture_kinds"])
                    entry_audit_basis = "runtime_provenance_observed"
            elif declared_fixture_kinds:
                meta["explicit_fixture_declared_passes"] += 1
                category = "protocol_fixture_assisted"
                subcategory = "explicit_fixture_declaration"
                disposition = "declared_fixture"
                detail = "explicit completion-affecting fixture declaration: " + ",".join(declared_fixture_kinds)
                if runtime_complete:
                    fixture_kinds = list(runtime["completion_fixture_kinds"])
                    setup_kinds = list(runtime["setup_fixture_kinds"])
                    entry_audit_basis = "runtime_provenance_observed"
            elif declared_vc in FIXTURE_CATEGORIES or declared_seeded:
                category = "protocol_fixture_assisted"
                subcategory = "declared_fixture"
                disposition = "declared_fixture"
                detail = "declared fixture verification_category or seeded_prerequisites"
                if runtime_complete:
                    fixture_kinds = list(runtime["completion_fixture_kinds"])
                    setup_kinds = list(runtime["setup_fixture_kinds"])
                    entry_audit_basis = "runtime_provenance_observed"
            elif declared_vc in NATURAL_CATEGORIES:
                if runtime_present:
                    identity_problems = []
                    static_conflicts = []
                    static_unavailable = []
                    baseline = runtime["baseline_defaults"] if isinstance(runtime.get("baseline_defaults"), dict) else {}
                    if runtime_complete:
                        start_task = baseline.get("start_task")
                        identity_is_documented_main_as_side = (
                            start_task is None
                            and baseline.get("task_as_side") is True
                            and "main_task_as_side" in (runtime.get("setup_fixture_kinds") or [])
                            and isinstance(audit, dict)
                            and bool(audit.get("available"))
                            and not audit.get("problem")
                            and not audit.get("conflict")
                            and bool(audit.get("main_as_side"))
                        )
                        if not identity_is_documented_main_as_side and str(start_task) != str(tid):
                            identity_problems.append(
                                f"baseline start_task {start_task!r} != result task_id {tid!r}"
                            )
                        if row.get("task_type") is not None and str(baseline.get("start_task_type")) != str(row.get("task_type")):
                            identity_problems.append(
                                f"baseline start_task_type {baseline.get('start_task_type')!r} != result task_type {row.get('task_type')!r}"
                            )
                        if audit is None:
                            static_unavailable.append("tasks data unavailable for independent seed audit")
                        elif not audit.get("available"):
                            static_unavailable.append("task not found in tasks data for independent seed audit")
                        elif audit.get("problem"):
                            static_unavailable.append(
                                "independent seed audit unavailable: " + str(audit["problem"])
                            )
                        elif audit.get("conflict"):
                            static_conflicts.append(
                                "independent seed audit conflict: " + str(audit["conflict"])
                            )
                        else:
                            static_audit_completion = list(audit["completion_fixture_kinds"])
                            static_audit_setup = list(audit["setup_fixture_kinds"])
                            if static_audit_completion:
                                static_conflicts.append(
                                    "independent seed audit finds completion-affecting fixture writes: "
                                    + ",".join(static_audit_completion)
                                )
                            if sorted(static_audit_setup) != sorted(runtime["setup_fixture_kinds"]):
                                static_conflicts.append(
                                    "runtime setup fixtures ("
                                    + ",".join(runtime["setup_fixture_kinds"])
                                    + ") differ from static seed audit ("
                                    + ",".join(static_audit_setup)
                                    + ")"
                                )
                            if isinstance(baseline.get("task_as_side"), bool):
                                if baseline.get("task_as_side") != bool(audit.get("main_as_side")):
                                    static_conflicts.append(
                                        "baseline task_as_side disagrees with static seed audit"
                                    )
                    if not runtime_complete:
                        category = "protocol_unknown_unverified"
                        subcategory = "runtime_provenance_incomplete"
                        disposition = "incomplete_provenance"
                        detail = "incomplete/incoherent runtime fixture provenance: " + "; ".join(
                            runtime["problems"][:6]
                        )
                        if tid in ORDERED_WORLD_TIME_TASKS:
                            meta["ordered_world_time_evidence_invalid"] += 1
                            world_time_problems = list(runtime["problems"]) or [detail]
                            world_time_missing = True
                        if tid in ORDERED_ITEM_HANDIN_TASKS:
                            meta["ordered_item_handin_evidence_invalid"] += 1
                            inventory_handin_problems = list(runtime["problems"]) or [detail]
                            inventory_handin_missing = True
                    elif identity_problems:
                        meta["runtime_identity_mismatch"] += 1
                        category = "protocol_unknown_unverified"
                        subcategory = "runtime_provenance_identity_mismatch"
                        disposition = "incoherent_provenance"
                        detail = "; ".join(identity_problems)
                    elif static_conflicts:
                        meta["runtime_static_audit_conflict"] += 1
                        category = "protocol_unknown_unverified"
                        subcategory = "runtime_provenance_static_conflict"
                        disposition = "incoherent_provenance"
                        detail = "; ".join(static_conflicts)
                    elif static_unavailable:
                        meta["audit_unavailable_passed"] += 1
                        missing_audit_ids.append(tid)
                        category = "protocol_unknown_unverified"
                        subcategory = "fixture_audit_unavailable"
                        disposition = "unknown"
                        detail = "; ".join(static_unavailable)
                    elif not build_assoc["ok"]:
                        meta["runtime_build_association_unverified"] += 1
                        category = "protocol_unknown_unverified"
                        subcategory = "unverified_build_input_association"
                        disposition = "unknown"
                        detail = "runtime fixture provenance not tied to complete immutable build/input pin: " + "; ".join(
                            build_assoc["problems"][:8]
                        )
                    elif tid in ORDERED_WORLD_TIME_TASKS:
                        wt_check = validate_ordered_world_time_evidence(row, runtime, audit)
                        world_time_summary = wt_check
                        world_time_problems = list(wt_check["problems"])
                        world_time_missing = bool(wt_check["missing"])
                        world_time_invalid = bool(wt_check["invalid"])
                        if world_time_problems:
                            meta["ordered_world_time_evidence_invalid"] += 1
                            category = "protocol_unknown_unverified"
                            if world_time_missing and not world_time_invalid:
                                subcategory = "ordered_world_time_evidence_missing"
                                disposition = "incomplete_provenance"
                            else:
                                subcategory = "ordered_world_time_evidence_invalid"
                                disposition = "incoherent_provenance"
                            detail = (
                                "ordered 20012 world-time evidence invalid: "
                                + "; ".join(world_time_problems[:8])
                            )
                        else:
                            meta["runtime_observed_natural"] += 1
                            meta["ordered_world_time_observed_natural"] += 1
                            category = "protocol_natural_pass"
                            fixture_kinds = []
                            setup_kinds = list(runtime["setup_fixture_kinds"])
                            if setup_kinds:
                                meta["runtime_setup_only_passes"] += 1
                                subcategory = "observed_setup_fixtures_reported"
                            else:
                                subcategory = "observed_clean_natural"
                            disposition = "observed_natural"
                            entry_audit_basis = "runtime_provenance_observed"
                            runtime_observed_any = True
                            world_time_verified = True
                    elif tid in ORDERED_ITEM_HANDIN_TASKS:
                        if "progression.json" not in (build_assoc.get("dataset_names") or []):
                            meta["runtime_build_association_unverified"] += 1
                            category = "protocol_unknown_unverified"
                            subcategory = "unverified_build_input_association"
                            disposition = "unknown"
                            detail = (
                                "ordered item hand-in requires progression.json in the "
                                "pinned report datasets"
                            )
                            inventory_handin_problems = [detail]
                            inventory_handin_missing = True
                        else:
                            ih_check = validate_item_handin_evidence(row, runtime, audit)
                            inventory_handin_summary = ih_check
                            inventory_handin_problems = list(ih_check["problems"])
                            inventory_handin_missing = bool(ih_check["missing"])
                            inventory_handin_invalid = bool(ih_check["invalid"])
                            if inventory_handin_problems:
                                meta["ordered_item_handin_evidence_invalid"] += 1
                                category = "protocol_unknown_unverified"
                                if inventory_handin_missing and not inventory_handin_invalid:
                                    subcategory = "ordered_item_handin_evidence_missing"
                                    disposition = "incomplete_provenance"
                                else:
                                    subcategory = "ordered_item_handin_evidence_invalid"
                                    disposition = "incoherent_provenance"
                                detail = (
                                    "ordered 10303 item hand-in evidence invalid: "
                                    + "; ".join(inventory_handin_problems[:8])
                                )
                            else:
                                meta["runtime_observed_natural"] += 1
                                meta["ordered_item_handin_observed_natural"] += 1
                                category = "protocol_natural_pass"
                                fixture_kinds = []
                                setup_kinds = list(runtime["setup_fixture_kinds"])
                                if setup_kinds:
                                    meta["runtime_setup_only_passes"] += 1
                                    subcategory = "observed_setup_fixtures_reported"
                                else:
                                    subcategory = "observed_clean_natural"
                                disposition = "observed_natural"
                                entry_audit_basis = "runtime_provenance_observed"
                                runtime_observed_any = True
                                inventory_handin_verified = True
                    else:
                        meta["runtime_observed_natural"] += 1
                        category = "protocol_natural_pass"
                        fixture_kinds = []
                        setup_kinds = list(runtime["setup_fixture_kinds"])
                        if setup_kinds:
                            meta["runtime_setup_only_passes"] += 1
                            subcategory = "observed_setup_fixtures_reported"
                        else:
                            subcategory = "observed_clean_natural"
                        disposition = "observed_natural"
                        entry_audit_basis = "runtime_provenance_observed"
                        runtime_observed_any = True
                elif audit is None:
                    meta["audit_unavailable_passed"] += 1
                    missing_audit_ids.append(tid)
                    category = "protocol_unknown_unverified"
                    subcategory = "fixture_audit_unavailable"
                    disposition = "unknown"
                    detail = "no tasks data to independently verify natural driver claim"
                elif not audit.get("available"):
                    meta["audit_unavailable_passed"] += 1
                    missing_audit_ids.append(tid)
                    category = "protocol_unknown_unverified"
                    subcategory = "fixture_audit_unavailable"
                    disposition = "unknown"
                    detail = "task not found in tasks data"
                elif audit.get("problem"):
                    meta["audit_unavailable_passed"] += 1
                    missing_audit_ids.append(tid)
                    category = "protocol_unknown_unverified"
                    subcategory = "fixture_audit_problem"
                    disposition = "unknown"
                    detail = audit["problem"]
                elif audit.get("conflict"):
                    meta["audit_unavailable_passed"] += 1
                    missing_audit_ids.append(tid)
                    category = "protocol_unknown_unverified"
                    subcategory = "fixture_audit_conflict"
                    disposition = "unknown"
                    detail = audit["conflict"]
                else:
                    meta["audit_available_passed"] += 1
                    fixture_kinds = audit["completion_fixture_kinds"]
                    setup_kinds = audit["setup_fixture_kinds"]
                    static_audit_completion = list(fixture_kinds)
                    static_audit_setup = list(setup_kinds)
                    if commit_basis == "matched_tested_commit":
                        if fixture_kinds:
                            meta["audit_fixture_assisted"] += 1
                            category = "protocol_fixture_assisted"
                            subcategory = "undeclared_fixture_audit"
                            disposition = "audit_detected_fixture"
                            detail = "seed path pre-writes: " + ",".join(fixture_kinds)
                            mislabeled_ids.append(tid)
                        else:
                            meta["audit_clean_natural"] += 1
                            category = "protocol_natural_pass"
                            subcategory = "clean_natural" if not setup_kinds else "setup_fixtures_reported"
                            disposition = "audited_natural"
                    else:
                        if commit_basis == "missing_tested_commit":
                            meta["audit_basis_missing_tested_commit"] += 1
                            base_sub = "missing_tested_commit"
                            commit_why = "tested_commit is missing"
                        else:
                            meta["audit_basis_commit_mismatch"] += 1
                            base_sub = "audit_basis_commit_mismatch"
                            commit_why = (
                                f"tested_commit {tested_commit_raw!r} != fixture model {model_commit_display!r}"
                            )
                        if fixture_kinds:
                            meta["inferred_fixture_assisted_claims"] += 1
                            inferred_fixture_kinds = list(fixture_kinds)
                            subcategory = base_sub + "_inferred_fixtures"
                            detail = (
                                "static audit of current code infers completion-affecting fixtures ("
                                + ",".join(fixture_kinds)
                                + f") but {commit_why}; inferred only, not proof of past writes"
                            )
                            inferred_fixture_ids.append(tid)
                        else:
                            meta["inferred_clean_natural_claims"] += 1
                            subcategory = base_sub
                            detail = (
                                f"static audit of current code finds no completion-affecting fixtures but {commit_why}; "
                                "natural claim unproven (inferred only)"
                            )
                        category = "protocol_unknown_unverified"
                        disposition = "inferred"
                        runtime_inferred_any = True
            else:
                category = "protocol_unknown_unverified"
                subcategory = "unknown_verification_category"
                disposition = "unknown"
                detail = f"unrecognized verification_category {declared_vc_raw!r}"
        elif status in ("not_eligible_for_client_driver", "not_drivable"):
            bd = classify_blocked_reason_detail(status, reason, evidence_types)
            disposition = bd["disposition"]
            subcategory = bd["subcategory"]
            if bd["is_evidence_blocked"]:
                category = "evidence_blocked"
                evidence_breakdown[subcategory] += 1
            else:
                category = "protocol_unknown_unverified"
            detail = {
                "evidence_types": bd["evidence_types"],
                "non_evidence_types": bd["non_evidence_types"],
            }
        elif status in ("failed", "error"):
            category = "protocol_unknown_unverified"
            subcategory = status
            disposition = "unknown"
        else:
            category = "protocol_unknown_unverified"
            subcategory = "unrecognized_status"
            disposition = "unknown"

        # Declared metadata stats independent of category.
        if row and status == "passed":
            if declared_vc in NATURAL_CATEGORIES:
                meta["declared_natural_driver"] += 1
            elif declared_vc in FIXTURE_CATEGORIES:
                meta["declared_seeded_prerequisite"] += 1
            elif not isinstance(declared_vc, str) or not declared_vc.strip():
                pass
            else:
                meta["declared_unknown_category"] += 1
            if audit and audit.get("available") and audit.get("problem") is None:
                audited_completed = sorted(
                    {str(f["detail"]["task_id"]) for f in audit["fixtures"] if f["kind"] == "pre_seeded_completed_task_type54"}
                )
                declared_ids = sorted({str(x) for x in (declared_seeded or [])}) if isinstance(declared_seeded, list) else []
                if declared_vc in NATURAL_CATEGORIES and not declared_ids:
                    missing = [x for x in audited_completed if x not in declared_ids]
                    if missing:
                        meta["natural_claims_missing_audited_seeded_completion"] += 1
                if audit["setup_fixture_kinds"] and "active_side_task_activation" in audit["setup_fixture_kinds"]:
                    meta["type20_side_activation_quests"] += 1
            if runtime is not None and runtime["present"]:
                meta["runtime_provenance_passed_present"] += 1
                if runtime["complete"]:
                    meta["runtime_provenance_passed_complete"] += 1
                    if runtime["completion_fixture_kinds"] and category == "protocol_fixture_assisted":
                        meta["runtime_observed_fixture_assisted"] += 1
                        runtime_observed_any = True
                else:
                    meta["runtime_provenance_passed_incomplete"] += 1
            if tid in ORDERED_WORLD_TIME_TASKS:
                meta["ordered_world_time_rows"] += 1
                if category == "protocol_fixture_assisted":
                    meta["ordered_world_time_legacy_fixture"] += 1
            if tid in ORDERED_ITEM_HANDIN_TASKS:
                meta["ordered_item_handin_rows"] += 1
                if category == "protocol_fixture_assisted":
                    meta["ordered_item_handin_legacy_fixture"] += 1

        if fixture_kinds:
            for k in fixture_kinds:
                fixture_kind_quests[k] += 1
        if setup_kinds:
            for k in setup_kinds:
                setup_kind_quests[k] += 1

        categories[category] += 1
        subcategories[subcategory] += 1
        dispositions[disposition] += 1
        if (
            tid in ORDERED_WORLD_TIME_TASKS
            and category == "protocol_unknown_unverified"
            and not world_time_problems
            and detail is not None
        ):
            world_time_problems = [
                detail if isinstance(detail, str) else str(detail)
            ]
        if (
            tid in ORDERED_ITEM_HANDIN_TASKS
            and category == "protocol_unknown_unverified"
            and not inventory_handin_problems
            and detail is not None
        ):
            inventory_handin_problems = [
                detail if isinstance(detail, str) else str(detail)
            ]
        if tid in PROVISIONAL_TASKS:
            provisional_hits.append({"task_id": tid, "note": PROVISIONAL_TASKS[tid]})

        entry = {
            "task_id": tid,
            "report_status": status,
            "category": category,
            "subcategory": subcategory,
            "disposition": disposition,
            "audit_basis": entry_audit_basis or audit_basis,
            "declared_verification_category": declared_vc_raw if isinstance(declared_vc_raw, str) else None,
            "declared_seeded_prerequisites": declared_seeded if isinstance(declared_seeded, list) else None,
            "declared_completion_fixtures": declared_fixture_kinds,
            "audit_completion_fixture_kinds": fixture_kinds,
            "inferred_completion_fixture_kinds": inferred_fixture_kinds,
            "audit_setup_fixture_kinds": setup_kinds,
            "runtime_provenance_present": bool(runtime and runtime["present"]),
            "runtime_provenance_complete": bool(runtime and runtime["present"] and runtime["complete"]),
            "runtime_provenance_problems": list(runtime["problems"]) if runtime and runtime["present"] else [],
            "runtime_completion_fixture_kinds": list(runtime["completion_fixture_kinds"]) if runtime and runtime["present"] else [],
            "runtime_setup_fixture_kinds": list(runtime["setup_fixture_kinds"]) if runtime and runtime["present"] else [],
            "runtime_seeded_prerequisites": list(runtime["seeded_prerequisites"]) if runtime and runtime["present"] else [],
            "static_audit_completion_fixture_kinds": static_audit_completion,
            "static_audit_setup_fixture_kinds": static_audit_setup,
        }
        wt_audit_info = (
            audit.get("world_time")
            if isinstance(audit, dict) and isinstance(audit.get("world_time"), dict)
            else None
        )
        if (
            tid in ORDERED_WORLD_TIME_TASKS
            or (isinstance(row, dict) and row.get("world_time_driver") is not None)
            or (wt_audit_info and wt_audit_info.get("has_type26"))
        ):
            entry["world_time_provenance"] = {
                "verified_ordered_task": tid in ORDERED_WORLD_TIME_TASKS,
                "expected_mode": wt_audit_info.get("mode") if wt_audit_info else None,
                "expected_waits": list(wt_audit_info.get("waits") or []) if wt_audit_info else [],
                "expected_fallback_reason": wt_audit_info.get("fallback_reason") if wt_audit_info else None,
                "reported_driver": row.get("world_time_driver") if isinstance(row, dict) else None,
                "reported_fallback_reason": row.get("world_time_fallback_reason") if isinstance(row, dict) else None,
                "reported_waits": (
                    list(row.get("world_time_waits"))
                    if isinstance(row, dict) and isinstance(row.get("world_time_waits"), list)
                    else None
                ),
                "evidence_verified": bool(world_time_verified),
                "problems": list(world_time_problems),
                "missing": bool(world_time_missing),
                "invalid": bool(world_time_invalid),
            }
        ih_audit_info = (
            audit.get("item_handin")
            if isinstance(audit, dict) and isinstance(audit.get("item_handin"), dict)
            else None
        )
        if (
            tid in ORDERED_ITEM_HANDIN_TASKS
            or (isinstance(row, dict) and row.get("item_handin_driver") is not None)
            or (ih_audit_info and ih_audit_info.get("has_item_action"))
        ):
            entry["item_handin_provenance"] = {
                "verified_ordered_task": tid in ORDERED_ITEM_HANDIN_TASKS,
                "expected_mode": ih_audit_info.get("mode") if ih_audit_info else None,
                "expected_events": list(ih_audit_info.get("events") or []) if ih_audit_info else [],
                "expected_fallback_reason": ih_audit_info.get("fallback_reason") if ih_audit_info else None,
                "reported_driver": row.get("item_handin_driver") if isinstance(row, dict) else None,
                "reported_fallback_reason": row.get("item_handin_fallback_reason") if isinstance(row, dict) else None,
                "reported_events": (
                    list(row.get("item_handin_waits"))
                    if isinstance(row, dict) and isinstance(row.get("item_handin_waits"), list)
                    else None
                ),
                "evidence_verified": bool(inventory_handin_verified),
                "problems": list(inventory_handin_problems),
                "missing": bool(inventory_handin_missing),
                "invalid": bool(inventory_handin_invalid),
            }
        if row_provisional:
            entry["provisional_compatibility"] = row_provisional
        if detail is not None:
            entry["detail"] = detail
        if row and row.get("reason"):
            entry["reason"] = row["reason"]
        per_quest.append(entry)

    # Surface provisional compatibility metadata from rows (including chain rows
    # that describe a provisional behavior on another task) separately from
    # fixture provenance and conformance claims.
    provisional_compatibility = []
    provisional_by_key = {}
    for pe in provisional_entries:
        key = (pe["task_id"], pe.get("mechanism"), pe.get("character_id"))
        existing = provisional_by_key.get(key)
        if existing is None:
            item = dict(pe)
            src = item.pop("source_report_task", None)
            item["source_report_tasks"] = [src] if src is not None else []
            provisional_by_key[key] = item
            provisional_compatibility.append(item)
        else:
            src = pe.get("source_report_task")
            if src is not None and src not in existing["source_report_tasks"]:
                existing["source_report_tasks"].append(src)
            if not existing.get("note") and pe.get("note"):
                existing["note"] = pe["note"]
    for item in provisional_compatibility:
        item["source_report_tasks"] = sorted(
            set(item.get("source_report_tasks") or []), key=lambda x: (len(x), x)
        )
    for tid in sorted(universe, key=lambda x: (len(x), x)):
        if tid not in PROVISIONAL_TASKS:
            continue
        existing = next((x for x in provisional_compatibility if x["task_id"] == tid), None)
        if existing is None:
            provisional_compatibility.append({
                "task_id": tid,
                "character_id": None,
                "character_name": None,
                "mechanism": None,
                "server_behavior": None,
                "conformance_verified": False,
                "counts_as_conformance": False,
                "note": PROVISIONAL_TASKS[tid],
                "source_report_tasks": [],
            })
        elif not existing.get("note"):
            existing["note"] = PROVISIONAL_TASKS[tid]
    provisional_compatibility.sort(key=lambda x: (len(x["task_id"]), x["task_id"]))
    provisional_tasks = list(provisional_hits)
    seen_provisional_ids = {x["task_id"] for x in provisional_tasks}
    for item in provisional_compatibility:
        if item["task_id"] in seen_provisional_ids:
            continue
        seen_provisional_ids.add(item["task_id"])
        provisional_tasks.append({
            "task_id": item["task_id"],
            "note": item.get("note") or "provisional compatibility behavior",
        })
    provisional_tasks.sort(key=lambda x: (len(x["task_id"]), x["task_id"]))

    if commit_basis == "commit_mismatch":
        if runtime_observed_any and not runtime_inferred_any:
            audit_basis = "runtime_provenance_observed"
        elif runtime_observed_any and runtime_inferred_any:
            audit_basis = "mixed_runtime_observed_and_inferred"
        else:
            audit_basis = "inferred_current_code"

    meta["mislabeled_natural"] = len(mislabeled_ids)
    meta["passed_total"] = passed_total
    if mislabeled_ids:
        warnings.append(
            f"{len(mislabeled_ids)} passed rows declare natural_driver but independent seed audit on the matching commit basis finds completion-affecting fixture writes"
        )
    if inferred_fixture_ids:
        warnings.append(
            f"{len(inferred_fixture_ids)} passed rows' static audit infers completion-affecting fixtures on an unproven tested_commit basis; kept unknown (inferred)"
        )
    if meta["passed_missing_verification_category"] or meta["passed_missing_seeded_prerequisites"]:
        warnings.append(
            "passed rows with incomplete provenance metadata: "
            f"{meta['passed_missing_verification_category']} missing verification_category, "
            f"{meta['passed_missing_seeded_prerequisites']} missing seeded_prerequisites"
        )
    if meta["audit_unavailable_passed"]:
        warnings.append(
            f"{meta['audit_unavailable_passed']} passed rows could not be independently audited (kept unknown, not natural)"
        )
    if meta["runtime_provenance_passed_incomplete"]:
        warnings.append(
            f"{meta['runtime_provenance_passed_incomplete']} passed rows have incomplete/incoherent runtime fixture provenance (kept unknown)"
        )
    if meta["runtime_static_audit_conflict"]:
        warnings.append(
            f"{meta['runtime_static_audit_conflict']} passed rows' runtime provenance conflicts with the independent seed audit (kept unknown)"
        )
    if meta["runtime_build_association_unverified"]:
        warnings.append(
            f"{meta['runtime_build_association_unverified']} passed rows with observed runtime provenance lack a complete immutable build/input association (kept unknown)"
        )
    if duplicate_result_ids:
        warnings.append(f"duplicate result task ids: {sorted(set(duplicate_result_ids))[:20]}")
    if provisional_tasks:
        warnings.append(
            "provisional-behavior tasks present in report: "
            + ", ".join(x["task_id"] for x in provisional_tasks)
            + " (provisional, not conformance-verified)"
        )

    total = len(universe)
    if sum(categories.values()) != total:
        errors.append(f"category accounting mismatch: {sum(categories.values())} != {total}")

    report = {
        "schema_version": SCHEMA_VERSION,
        "inputs": {
            "results": results_label,
            "generated": results_doc.get("generated"),
            "tested_commit": tested_commit_raw,
            "fixture_model_commit": model_commit_display,
            "tested_commit_matches_fixture_model": commit_basis == "matched_tested_commit",
            "commit_basis": commit_basis,
            "audit_basis": audit_basis,
            "partial": bool(results_doc.get("partial")),
            "partial_scope_declared": bool(scope_info["declared"]),
            "partial_scope_valid": bool(scope_info["valid"]) if scope_info["declared"] else None,
            "unrun_count": scope_info["unrun_count"] if scoped_partial else 0,
            "unrun_task_ids_digest": scope_info["unrun_task_ids_digest"] if scoped_partial else None,
            "accounting_universe_count": total,
            "compat_quests": len(compat_by_id),
            "tasks_available": bool(tasks),
            "catalog_available": isinstance(catalog_doc, dict),
            "npcs_maps_loaded": len(npc_maps),
            "gameplay_letter_tables_available": bool(
                isinstance(gameplay_doc, dict) and any(letter_tables_from_gameplay(gameplay_doc))
            ),
            "progression_item_table_available": bool(item_use_types),
            "progression_dataset_source": progression_source,
            "real_client_ledger_entries": len(verified_rc) + len(failed_rc),
            "build_input_association": {
                "ok": build_assoc["ok"],
                "present": build_assoc["present"],
                "problems": list(build_assoc["problems"]),
                "commit_matches_build": build_assoc["commit_matches_build"],
                "source_clean": build_assoc["source_clean"],
                "fresh_build": build_assoc["fresh_build"],
                "datasets_verified": build_assoc["datasets_verified"],
                "dataset_names": list(build_assoc.get("dataset_names") or []),
                "tasks_digest_verified": build_assoc["tasks_digest_verified"],
                "compat_ids_match": build_assoc["compat_ids_match"],
            },
            "runtime_provenance_passed_rows": meta["runtime_provenance_passed_present"],
            "runtime_observed_natural": meta["runtime_observed_natural"],
            "ordered_world_time_tasks": sorted(ORDERED_WORLD_TIME_TASKS),
            "ordered_item_handin_tasks": sorted(ORDERED_ITEM_HANDIN_TASKS),
        },
        "total": total,
        "scope": {
            "declared": bool(scope_info["declared"]),
            "valid": bool(scope_info["valid"]) if scope_info["declared"] else None,
            "kind": scope_info["kind"],
            "task_count": scope_info["task_count"] if scoped_partial else None,
            "task_ids_digest": scope_info["task_ids_digest"] if scoped_partial else None,
            "universe_task_count": scope_info["universe_task_count"],
            "universe_task_ids_digest": scope_info["universe_task_ids_digest"],
            "unknown_scope_ids": list(scope_info["unknown_scope_ids"]),
            "problems": list(scope_info["problems"]),
        },
        "unrun": {
            "count": scope_info["unrun_count"] if scoped_partial else 0,
            "task_ids_digest": scope_info["unrun_task_ids_digest"] if scoped_partial else None,
            "excluded_from_categories": bool(scoped_partial),
        },
        "categories": categories,
        "category_order": list(CATEGORY_ORDER),
        "category_definitions": dict(CATEGORY_DEFINITIONS),
        "subcategories": dict(sorted(subcategories.items(), key=lambda kv: (-kv[1], kv[0]))),
        "dispositions": dict(sorted(dispositions.items(), key=lambda kv: (-kv[1], kv[0]))),
        "status_counts": dict(sorted(actual_status_counts.items())),
        "declared_counts": declared_counts if isinstance(declared_counts, dict) else None,
        "metadata": meta,
        "fixture_kind_quests": dict(sorted(fixture_kind_quests.items(), key=lambda kv: (-kv[1], kv[0]))),
        "setup_fixture_kind_quests": dict(sorted(setup_kind_quests.items(), key=lambda kv: (-kv[1], kv[0]))),
        "evidence_blocked_breakdown": dict(sorted(evidence_breakdown.items(), key=lambda kv: (-kv[1], kv[0]))),
        "mislabeled_natural_ids": sorted(mislabeled_ids, key=lambda x: (len(x), x)),
        "inferred_fixture_ids": sorted(inferred_fixture_ids, key=lambda x: (len(x), x)),
        "audit_unavailable_ids": sorted(missing_audit_ids, key=lambda x: (len(x), x)),
        "runtime_provenance": {
            "passed_rows_present": meta["runtime_provenance_passed_present"],
            "passed_rows_complete": meta["runtime_provenance_passed_complete"],
            "passed_rows_incomplete": meta["runtime_provenance_passed_incomplete"],
            "observed_natural": meta["runtime_observed_natural"],
            "observed_fixture_assisted": meta["runtime_observed_fixture_assisted"],
            "build_input_association_ok": build_assoc["ok"],
        },
        "world_time_provenance": {
            "verified_ordered_tasks": sorted(ORDERED_WORLD_TIME_TASKS),
            "ordered_rows": meta["ordered_world_time_rows"],
            "observed_ordered_natural": meta["ordered_world_time_observed_natural"],
            "evidence_invalid": meta["ordered_world_time_evidence_invalid"],
            "legacy_seed_fixture_rows": meta["ordered_world_time_legacy_fixture"],
        },
        "item_handin_provenance": {
            "verified_ordered_tasks": sorted(ORDERED_ITEM_HANDIN_TASKS),
            "ordered_rows": meta["ordered_item_handin_rows"],
            "observed_ordered_natural": meta["ordered_item_handin_observed_natural"],
            "evidence_invalid": meta["ordered_item_handin_evidence_invalid"],
            "legacy_seed_fixture_rows": meta["ordered_item_handin_legacy_fixture"],
        },
        "build_input_association": build_assoc,
        "provisional_compatibility": provisional_compatibility,
        "provisional_tasks": provisional_tasks,
        "integrity": {
            "ok": not errors,
            "errors": errors,
            "warnings": warnings,
        },
        "quests": per_quest,
    }
    return report


def format_fixture_audit_text():
    a = FRAMEWORK_FIXTURE_AUDIT
    lines = [
        "Quest harness fixture-path audit",
        "================================",
        f"Framework: {a['framework']} (baseline {a['reviewed_baseline']})",
        "Evidence-gated target-type allowlist (only these may be evidence_blocked): "
        + ",".join(str(t) for t in sorted(EVIDENCE_GATED_TARGET_TYPES)),
        "",
        "Isolation",
        f"  account: {a['isolation']['account']}",
        "  files overwritten:",
    ]
    for x in a["isolation"]["files_overwritten"]:
        lines.append(f"    - {x}")
    lines.append(f"  merge behavior: {a['isolation']['merge_behavior']}")
    lines.append("")
    lines.append("Baseline defaults (always written, even with empty action list)")
    for x in a["baseline_defaults"]["progress_file"]:
        lines.append(f"  progress: {x}")
    for x in a["baseline_defaults"]["prog_file"]:
        lines.append(f"  prog:     {x}")
    lines.append(f"  task start: {a['baseline_defaults']['task_start']}")
    lines.append("")
    lines.append("Action-derived fixture writes")
    for item in a["action_derived_fixtures"]:
        flag = "COMPLETION-AFFECTING" if item["completion_affecting"] else "setup-only"
        lines.append(f"  [{flag}] {item['kind']}")
        lines.append(f"    trigger: {item['trigger']}")
        lines.append(f"    write:   {item['write']}")
        lines.append(f"    source:  {item['source']}")
    lines.append("")
    lines.append("Not seeded in seed()")
    for x in a["not_seeded_in_seed_path"]:
        lines.append(f"  - {x}")
    lines.append("")
    lines.append("Optional fallbacks / silent degradations")
    for item in a["optional_fallbacks"]:
        lines.append(f"  {item['path']}")
        lines.append(f"    behavior: {item['behavior']}")
        lines.append(f"    effect:   {item['effect']}")
        lines.append(f"    source:   {item['source']}")
    lines.append("")
    lines.append("Provenance gaps in emitted results")
    for x in a["provenance_gaps"]:
        lines.append(f"  - {x}")
    return "\n".join(lines)


def format_report_text(report):
    c = report["categories"]
    m = report["metadata"]
    inp = report["inputs"]
    lines = [
        "Quest verification report audit",
        "===============================",
        f"Results: {inp['results']}",
        f"Generated: {inp['generated']}  Tested commit: {inp['tested_commit']}  Partial: {inp['partial']}",
        f"Fixture model commit: {inp.get('fixture_model_commit')}  Commit basis: {inp.get('commit_basis')}  "
        f"Audit basis: {inp.get('audit_basis')}",
        f"Universe: {report['total']} quests (compat rows: {inp['compat_quests']}, "
        f"tasks data: {inp['tasks_available']}, catalog: {inp['catalog_available']}, "
        f"npc maps: {inp['npcs_maps_loaded']}, letter tables: "
        f"{inp.get('gameplay_letter_tables_available', False)})",
        (
            f"Partial scope: {report.get('scope', {}).get('task_count')} tested, "
            f"{report.get('unrun', {}).get('count', 0)} unrun "
            f"(excluded from categories; universe {report.get('scope', {}).get('universe_task_count')})"
            if report.get("scope", {}).get("declared") else ""
        ),
        f"Build/input association: {'OK' if inp.get('build_input_association', {}).get('ok') else 'incomplete'} "
        f"(runtime-provenanced passed rows: {inp.get('runtime_provenance_passed_rows', 0)}, "
        f"observed natural: {inp.get('runtime_observed_natural', 0)})",
        "",
        "Five-category accounting",
        "------------------------",
    ]
    for cat in CATEGORY_ORDER:
        lines.append(f"  {cat:<30} {c[cat]:>5}")
        lines.append(f"    {CATEGORY_DEFINITIONS[cat]}")
    lines.append(f"  {'TOTAL':<30} {sum(c.values()):>5}")
    lines.append("")
    lines.append("Subcategories")
    for k, v in report["subcategories"].items():
        lines.append(f"  {k:<42} {v:>5}")
    if report.get("dispositions"):
        lines.append("")
        lines.append("Explicit dispositions")
        for k, v in report["dispositions"].items():
            lines.append(f"  {k:<42} {v:>5}")
    lines.append("")
    lines.append("Metadata / fixture audit of passed rows")
    for k in (
        "passed_total",
        "declared_natural_driver",
        "declared_seeded_prerequisite",
        "declared_unknown_category",
        "explicit_fixture_declared_passes",
        "passed_missing_verification_category",
        "passed_missing_seeded_prerequisites",
        "audit_available_passed",
        "audit_unavailable_passed",
        "audit_clean_natural",
        "audit_fixture_assisted",
        "audit_basis_commit_mismatch",
        "audit_basis_missing_tested_commit",
        "inferred_clean_natural_claims",
        "inferred_fixture_assisted_claims",
        "mislabeled_natural",
        "natural_claims_missing_audited_seeded_completion",
        "type20_side_activation_quests",
        "runtime_provenance_passed_present",
        "runtime_provenance_passed_complete",
        "runtime_provenance_passed_incomplete",
        "runtime_observed_natural",
        "runtime_observed_fixture_assisted",
        "runtime_build_association_unverified",
        "runtime_static_audit_conflict",
        "runtime_identity_mismatch",
        "runtime_setup_only_passes",
        "runtime_provisional_rows",
        "runtime_provisional_entries",
        "ordered_world_time_rows",
        "ordered_world_time_observed_natural",
        "ordered_world_time_evidence_invalid",
        "ordered_world_time_legacy_fixture",
        "ordered_item_handin_rows",
        "ordered_item_handin_observed_natural",
        "ordered_item_handin_evidence_invalid",
        "ordered_item_handin_legacy_fixture",
    ):
        lines.append(f"  {k:<42} {m.get(k, 0):>5}")
    if report["fixture_kind_quests"]:
        lines.append("  completion-affecting fixture kinds (quests affected):")
        for k, v in report["fixture_kind_quests"].items():
            lines.append(f"    {k:<40} {v:>5}")
    if report["setup_fixture_kind_quests"]:
        lines.append("  setup-only fixture kinds (quests affected):")
        for k, v in report["setup_fixture_kind_quests"].items():
            lines.append(f"    {k:<40} {v:>5}")
    if report["evidence_blocked_breakdown"]:
        lines.append("")
        lines.append("Evidence-blocked breakdown")
        for k, v in report["evidence_blocked_breakdown"].items():
            lines.append(f"  {k:<42} {v:>5}")
    if report.get("provisional_compatibility") or report.get("provisional_tasks"):
        lines.append("")
        lines.append("Provisional compatibility (informational, not conformance-verified)")
        for item in report.get("provisional_compatibility") or []:
            srcs = item.get("source_report_tasks") or []
            via = f" [reported by rows: {','.join(srcs)}]" if srcs else ""
            lines.append(
                f"  task {item['task_id']}: mechanism={item.get('mechanism')} "
                f"character={item.get('character_id')} conformance_verified="
                f"{item.get('conformance_verified')}{via}"
            )
            if item.get("note"):
                lines.append(f"    {item['note']}")
        if not report.get("provisional_compatibility"):
            for x in report.get("provisional_tasks") or []:
                lines.append(f"  {x['task_id']}: {x['note']}")
    lines.append("")
    integ = report["integrity"]
    lines.append(f"Integrity: {'PASS (no errors)' if integ['ok'] else 'FAIL'} — "
                 f"{len(integ['errors'])} errors, {len(integ['warnings'])} warnings")
    for e in integ["errors"]:
        lines.append(f"  ERROR: {e}")
    for w in integ["warnings"]:
        lines.append(f"  WARN:  {w}")
    return "\n".join(lines)


def build_arg_parser():
    ap = argparse.ArgumentParser(description="Standalone quest fixture auditor and five-category report verifier")
    ap.add_argument("--results", default=str(DEFAULT_RESULTS), help="quest-executable-results.json path")
    ap.add_argument("--compat", default=str(DEFAULT_COMPAT), help="quest-compatibility-report.json path")
    ap.add_argument("--tasks", default=str(DEFAULT_TASKS), help="data/tasks.json path")
    ap.add_argument("--case-catalog", default=str(DEFAULT_CATALOG), help="data/case_catalog.json path")
    ap.add_argument("--npcs", default=str(DEFAULT_NPCS), help="data/npcs.json path")
    ap.add_argument("--gameplay", default=str(DEFAULT_GAMEPLAY), help="data/gameplay.json path (p_letters/p_letter_replycontent for letter waits)")
    ap.add_argument("--progression", default=str(DEFAULT_PROGRESSION), help="data/progression.json path (items/use_type for ordered item hand-in planning)")
    ap.add_argument("--real-client", default="", help="optional real-client verification ledger JSON")
    ap.add_argument("--json-out", default="", help="write full audit JSON to this path")
    ap.add_argument("--md-out", default="", help="write summary text/markdown to this path")
    ap.add_argument("--fixture-audit", action="store_true", help="print framework fixture path audit and exit")
    ap.add_argument(
        "--audit-basis-commit",
        default="",
        help=f"fixture-model commit basis for static audit (default {FIXTURE_MODEL_COMMIT})",
    )
    ap.add_argument("--include-quests-in-json", action="store_true", help="keep per-quest rows in --json-out (default keeps them too)")
    ap.add_argument("--strict", action="store_true", help="exit 1 on warnings as well as errors")
    return ap


def main(argv=None):
    args = build_arg_parser().parse_args(argv)
    if args.fixture_audit:
        text = format_fixture_audit_text()
        print(text)
        if args.json_out:
            Path(args.json_out).write_text(json.dumps(FRAMEWORK_FIXTURE_AUDIT, indent=1), encoding="utf-8")
        return 0

    errors = []
    results_doc = load_json_file(args.results, errors, "results report", required=True)
    compat_doc = load_json_file(args.compat, errors, "compatibility report", required=False)
    tasks_doc = load_json_file(args.tasks, errors, "tasks data", required=False)
    catalog_doc = load_json_file(args.case_catalog, errors, "case catalog", required=False)
    npcs_doc = load_json_file(args.npcs, errors, "npcs data", required=False)
    gameplay_doc = load_json_file(args.gameplay, errors, "gameplay data", required=False)
    progression_doc = load_json_file(args.progression, errors, "progression data", required=False)
    real_client_doc = None
    if args.real_client:
        real_client_doc = load_json_file(args.real_client, errors, "real-client ledger", required=True)

    report = verify_report(
        results_doc or {},
        compat_doc=compat_doc,
        tasks_doc=tasks_doc,
        catalog_doc=catalog_doc,
        npcs_doc=npcs_doc,
        real_client_doc=real_client_doc,
        results_label=str(args.results),
        audit_basis_commit=args.audit_basis_commit or None,
        gameplay_doc=gameplay_doc,
        progression_doc=progression_doc,
    )
    if errors:
        report["integrity"]["errors"] = errors + report["integrity"]["errors"]
        report["integrity"]["ok"] = False
    if not args.include_quests_in_json:
        # Per-quest rows stay in JSON output: downstream tooling needs them.
        pass

    text = format_report_text(report)
    print(text)
    if args.json_out:
        out = Path(args.json_out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(report, indent=1), encoding="utf-8")
    if args.md_out:
        out = Path(args.md_out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text + "\n", encoding="utf-8")

    if report["integrity"]["errors"]:
        return 2
    if args.strict and report["integrity"]["warnings"]:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())

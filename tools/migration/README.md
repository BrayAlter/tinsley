# Legacy migration foundation tool (G2)

`legacy_migrate.py` is a **non-destructive** inventory, classification, parser,
quarantine, dry-run and reconciliation tool for the Phase III G2 legacy
migration foundation. It is read-only with respect to `data/`:

- every examined file is opened read-only and hashed with SHA-256;
- source files are never rewritten, renamed or deleted;
- output is written only under an explicit `--out-dir`; an output directory
  equal to or below `--data-dir` is refused;
- no database connection or import is made;
- no password, credential or enrollment secret is generated.

The tool does **not** classify the 2,135 top-level `data/*.json` files as 2,135
player saves. Authored datasets, QA artifacts, backups, pending journals and
unowned empty-token records are separated from account-owned save families.

## Usage

Run from the repository root (Python 3.14, standard library only):

```bash
# Read-only inventory (no database import).
python tools/migration/legacy_migrate.py inventory \
  --data-dir data \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy

# Full dry-run: inventory + normalized candidate manifest + quarantine +
# reconciliation checks. Writes only under --out-dir.
python tools/migration/legacy_migrate.py dry-run \
  --data-dir data \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy

# Re-scan and reconcile, comparing hashes against a prior report. If
# --report is omitted, <out-dir>/dry-run-report.json is used when present.
python tools/migration/legacy_migrate.py reconcile \
  --data-dir data \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy \
  --report <USER_HOME>/tinsley-dev/g2-evidence/legacy/dry-run-report.json

# Read-only inspection of one entry or account (prints JSON, writes nothing).
python tools/migration/legacy_migrate.py inspect --data-dir data --name prog_.json
python tools/migration/legacy_migrate.py inspect --data-dir data --account alice
```

Options:

| Option | Meaning |
|---|---|
| `--data-dir PATH` | Legacy data directory. Default: `<repo>/data`. Read-only. |
| `--out-dir PATH` | Explicit output directory; required for `inventory`, `dry-run`, `reconcile`. Must not be the data directory or below it. |
| `--allowlist PATH` | Optional JSON array (or `{"files": [...]}`) of extra top-level authored-dataset filenames. Built-in allowlist always applies. |
| `--reject PATH` | Optional JSON array (or `{"files": [...]}`) of filenames forced to unknown/rejected, overriding the built-in allowlist. |
| `--report PATH` | Prior `inventory-report.json` / `dry-run-report.json` for `reconcile` hash/classification comparison. |
| `--strict` | Exit nonzero when any blocking quarantine record remains. |

Exit codes: `0` success; `1` strict failure or failed reconciliation check;
`2` usage/IO error (including an unsafe output directory).

## Outputs

All JSON is deterministic: sorted objects/lists, no timestamps, no random ids,
UTF-8, trailing newline. The same source bytes and tool version produce
byte-identical reports.

- `inventory-report.json` + `inventory-summary.txt`
- `dry-run-report.json` + `dry-run-summary.txt`
- `candidate-manifest.json` (normalized account candidates, hashes, flags,
  enrollment markers only; no secrets)
- `quarantine.json` (records with class, file, account token, raw SHA-256,
  reason, blocking flag and disposition)
- `reconcile-report.json` + `reconcile-summary.txt`

Every report includes the full per-file SHA-256 manifest, a corpus/top-level/
Blueprint digest, before/after source digests, classification counts, account
union details, parser variants/markers, quarantine summary and reconciliation
checks. `source_digest.source_unchanged` is computed by re-walking and
re-hashing the source tree after the scan.

## Classification

Top-level files are classified as:

- `account_save` — exact known save family for a safe, non-synthetic account
  token (`prog_`, `progress_`, `mail_`, `ach_`, `collect_`, `interact_`,
  `npc_interact_`, `guide_`, `world_`, `events_`, `newbie_`, `acttask_`,
  `unlock_read_`, `story_letters_`, `affinity_quest_`, `wallet_`, `chars_`, and
  `progress_<acct>_{chars,team,mails}`) with a `.json` suffix;
- `fixture_save` — same families for synthetic/fixture account tokens using the
  prefixes from `data.rs` plus `checkpoint_` from `checkpoint_manager.py`;
- `static_authored_dataset` — explicit allowlist (see below) or
  `manifest*.json` / `server_info_official*.json` patterns;
- `blueprint_admin_state` — any file under `blueprint/` (hash only; content is
  never copied into reports);
- `backup` — `.json.bak`, `.pre_*`, `.tmp`, `.json.bak_*`, `.bak_*` (including
  dataset backups and save backups); never a migration input;
- `journal_pending` — `txn_<account>_finalize.json`; blocks that account;
- `logs_captures_artifacts` — logs, JSONL captures, checkpoints, historical
  quarantine trees, recorder artefacts, client patch paks, scripts, top-level
  QA `replay_report*.json` artifacts and other non-save files;
- `unowned_record` — empty-token save records such as `prog_.json`,
  `progress.json`, `ach_.json`, `newbie_.json`; always blocking quarantine,
  never an account;
- `unknown_json` — any other top-level `.json` (blocking; owner review), or a
  save-like filename with an unsafe account token (`unnormalizable_account`).

Subdirectories are classified by role: `blueprint/**` →
`blueprint_admin_state`; `checkpoints/**`, `logs/**`, `quarantine/**`,
`quarantine_ps/**`, `recorder_gui/**`, `*_patch_pak/**` →
`logs_captures_artifacts` with specific subtypes. Every examined file is
hashed; subdirectory content is not parsed or reproduced.

### Explicit authored allowlist

`achievements.json`, `activity_list.json`, `activity_tasks.json`,
`battle_attributes.json`, `battle_data.json`, `business_rewards.json`,
`case_catalog.json`, `case_publish_tasks.json`, `client_urls.json`,
`collection.json`, `drops.json`, `expose.json`, `gacha_rules.json`,
`gameplay.json`, `global_event_sub.json`, `items.json`, `manifest.json`,
`manifest.prev.json`, `manifest_live.json`, `manifest_live_1.0.1.21.json`,
`manifest_official.json`, `manifest_record.json`,
`manifest_record_1.0.1.16.json`, `manifest_record_1.0.1.21.json`,
`map_teams.json`, `motives.json`, `newbie.json`, `npcs.json`, `pak_keys.json`,
`patrol_monsters.json`, `progression.json`, `server_info_official.json`,
`server_info_official_prev_1.0.1.16.json`, `tasks.json`,
`temporary_characters.json`, `tmp_teams.json`, `unlock.json`,
`wind_roads.json`. `newbie.json` is an authored dataset and takes precedence
over the empty-token `newbie_.json` record.

## Parser / normalizer foundation

Parsers are per family and fail closed. JSON is parsed as UTF-8 without BOM,
with duplicate object keys, `NaN`/`Infinity` and non-standard values rejected.
No silent defaults are applied; missing optional known fields are recorded as
legacy-variant tags and missing required fields quarantine.

Captured variants/markers include:

- `prog_*`: `migrated`, `recovered_creation_reward`,
  `tutorial_gacha_reconciled`; `migrated < 2` is tagged, not converted;
- `progress_*`: missing `items`/`task` variants, stored `role_id` compared with
  the documented FNV-1a `role_id_for(account)` formula
  (`1_000_000_000 + (fnv1a64(account) % 3_000_000_000)`);
- `progress_*_team`: 17-digit legacy vs 19-digit canonical instance ids
  (including mixed/other), plus 3-element extended member rows preserved by
  hash;
- `mail_*`: missing `read` accepted as variant; missing
  `claimed`/`deleted`/`delivered` quarantines;
- `ach_*`: missing `claimed_groups`/`finish_time` variants;
- `progress_*_mails`: list fallback or mail-object form;
- `chars_*`: list or map form; `wallet_*`: object or scalar form;
- `story_letters` / `affinity_quest`: schema 1 required; other schema
  quarantines;
- unknown top-level document keys are listed in `unknown_keys` and preserved in
  the raw file SHA-256; values are not reproduced in reports.

Account records include `account_key`, `families` and per-file hashes,
`existing_account` / `has_character_save` / `shell_account`, `synthetic`,
`protected` (unified G1 name rule), `role_id`, `stored_role_id`,
`username_normal_form`, `candidate_status`
(`ready` / `protected_hold` / `blocked`), blocking reasons and an `enrollment`
block stating that no credential exists. Alias collisions (normalized handle
or `role_id_for` collision) and selector collisions (`progress_<base>_<sub>`
where `<base>_<sub>` is also an account token) block the affected accounts.

## Quarantine and reconciliation

Blocking classes: `invalid_json`, `wrong_top_level_type`,
`missing_required_field`, `unsupported_schema`, `numeric_domain`,
`duplicate_key_in_document`, `duplicate_value_in_field`, `malformed_field`,
`unowned_record`, `unnormalizable_account`, `account_alias_collision`,
`selector_collision`, `pending_finalize_journal`, `unknown_json`,
`rejected_by_operator`. Nonblocking: `orphan_side_file` (shell account without
`prog_`/`progress_`), `backup_only`. Blocking records have disposition
`blocked_pending_owner`; nonblocking have `reported_nonblocking`.

`reconcile` checks coverage, top-level JSON membership (not all 2,135 files
are player saves), per-account family counts, account union, duplicate/alias
collisions, anomaly counts, no source mutation, hash equality (against a prior
report or self/after-rescan), quarantine accounting, protected flags and
existing-account/shell flags. `--strict` additionally requires zero blocking
quarantine records.

## Tests

```bash
python -m unittest discover -s tools/migration/tests -p "test_*.py" -v
```

Tests use only temporary synthetic fixtures (including a 2,135 top-level JSON
regression corpus and a small synthetic-copy read-only dry-run); they never
read or write repository `data/`.

See `docs/operations/LEGACY-MIGRATION-FOUNDATION.md` for the G2 corpus
definition, measured counts and credential enrollment boundary, and
`docs/operations/LEGACY-MIGRATION-G3.md` for the G3 runtime envelope
transformation, import planning and state reconciliation.

## G3 envelope, planning and reconciliation

`g3_envelope.py` (exposed through `legacy_migrate.py`) adds read-only G3
tooling; the G2 commands above are unchanged.

```bash
# Build per-account schema_version 1 runtime envelopes + manifest.
python tools/migration/legacy_migrate.py build-envelopes \
  --data-dir data --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3 \
  [--account-map account-map.json] [--strict]

# Dry-run only: list tinsley-db g3-import-state commands (never executed).
python tools/migration/legacy_migrate.py plan-import \
  --manifest <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/manifest.json \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/plan

# Reconcile source envelopes against state files/dir/export (no DB or secrets
# required); optional --db-url uses read-only psql.
python tools/migration/legacy_migrate.py reconcile-state \
  --manifest <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/manifest.json \
  --state-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3 \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/reconcile
```

`build-envelopes` writes `envelopes/<account_key>.json`, `manifest.json` and
`build-envelopes-summary.txt`. `plan-import` writes `g3-import-plan.json` and
`g3-import-plan-summary.txt` (`dry_run_only: true`, `executed: false`).
`reconcile-state` writes `g3-reconcile-report.json` / summary when `--out-dir`
is supplied. Protected accounts, unowned records and quarantined accounts are
excluded from envelope writing and import plans. Tests:
`python -m unittest discover -s tools/migration/tests -p "test_*.py"`.

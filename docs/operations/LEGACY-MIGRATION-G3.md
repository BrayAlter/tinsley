# Legacy migration G3: runtime envelopes, import planning and reconciliation

Status: G3 envelope transformation, import planning and reconciliation tooling
implemented and verified locally. Tooling lives in
`tools/migration/g3_envelope.py` and is exposed through new
`tools/migration/legacy_migrate.py` subcommands (`build-envelopes`,
`plan-import`, `reconcile-state`). Existing G2 commands (`inventory`, `dry-run`,
`reconcile`, `inspect`) and their outputs are unchanged.

No Rust crate, `data/` file, protected save/checkpoint/evidence, database,
service, or git commit/push was touched by this work package. No database
connection was made and no importer was executed.

Labels: `[Implemented]`, `[Verified]`, `[Proposal]`, `[Unresolved]`.

## 1. Scope and safety boundary

`[Implemented]` `build-envelopes` classifies the legacy corpus through the G2
inventory/parser, then converts each eligible account's canonical legacy files
into the Phase III G3 runtime state envelope (`schema_version = 1`) fixed by
`docs/architecture/PHASE-III-G3-PERSISTENCE-CONTRACT.md`. It writes one JSON
envelope per eligible account plus `manifest.json` and a summary.

`[Verified]` Safety guarantees enforced by code and tests:

- every legacy source file is opened read-only, SHA-256 verified against the G2
  inventory before parsing, and re-hashed before/after the scan; a source that
  changes during read is quarantined (`source_changed_during_read`);
- outputs are written only under an explicit `--out-dir`; an output directory
  equal to or below `--data-dir` is refused (exit 2);
- output is deterministic: canonical JSON (sorted object keys, fixed compact
  encoding for hashing, no wall clock, no random ids); repeated runs on the
  same source bytes produce byte-identical envelopes, manifests and plans;
- no password, credential, enrollment ticket, token or secret is generated,
  derived or written; manifests contain only hashes, account keys, role ids,
  account UUID mappings supplied by the operator and flags;
- no database connection or import is made by `build-envelopes` or
  `plan-import`; the importer command is only listed, never executed;
- `reconcile-state` is file-based by default and needs no database or secrets;
  its optional `--db-url` path is read-only (`psql` + `default_transaction_read_only`)
  and never prints the URL;
- protected accounts and unowned empty-token records never receive envelope
  files and never appear in import plans.

## 2. Runtime envelope mapping

`[Implemented]` Envelope top-level keys are fixed:
`schema_version`, `progress`, `progression`, `achievements`, `mail_state`,
`roster`, `team`, `chars`, `wallet`, `documents`. Unknown top-level keys and
unknown `documents` keys fail closed during validation.

| Legacy family | Envelope field | Transformation (`g3-envelope-v1`) | Missing-file behavior / variants |
|---|---|---|---|
| `prog_<acct>.json` | `progression` | `g3-prog-v1`: legacy `progression::State` object preserved verbatim, including unknown keys, wallet/chars/motives/equipment/side tasks/world clock/temp team/claims/patrol kills | Missing file → `null` (`progression_absent_null`); never fabricates a legacy file |
| `progress_<acct>.json` | `progress` | `g3-progress-v1`: fixed `Progress` fields; `task`/`items` normalized to `SavedTask`/`[item_id,count]` pairs; positive item counts and unique item ids enforced | Missing file → `null`; missing optional `task`/`items` → `null`/`[]` with `progress_missing_task` / `progress_missing_items` + `progress_defaulted_*` tags |
| `progress_<acct>_chars.json` | `roster` | `g3-roster-v1`: ordered unique positive character ids (`u32`) | Missing → `[]`; duplicate ids quarantine (`duplicate_value_in_field`) |
| `progress_<acct>_team.json` | `team` | `g3-team-v1`: `{slot, members: [[instance_id, char_id, gems], ...]}`. Instance ids are preserved exactly; 17-digit legacy and 19-digit canonical conventions are tagged, never rewritten. Legacy 2-element rows gain `gems: []` with `team_members_gems_defaulted_empty`; 3-element gem arrays are validated and preserved | Missing → `{"slot": 0, "members": []}`; duplicate instance ids/gem slots quarantine; instance id convention tags remain in manifest |
| `mail_<acct>.json` + `progress_<acct>_mails.json` | `mail_state` | `g3-mail-v1` + `g3-mail-fallback-v1`: `claimed`/`deleted`/`delivered`/`read` unique uint arrays. Missing `read` → `[]` with `mail_missing_read`. When `mail_<acct>.json` has empty `claimed`, a `progress_<acct>_mails.json` list supplies `claimed` (matching legacy runtime fallback); an object-form side file can supply the full state when `mail_<acct>.json` is absent/empty | Missing both → empty mail state; conflicting non-empty mail sources quarantine (`ambiguous_legacy_mapping`); side-file source role `fallback`/`provenance`/`shadowed_provenance` recorded |
| `ach_<acct>.json` | `achievements` | `g3-achievements-v1`: `{progress, completed, claimed, claimed_groups, finish_time}`; duplicate ids quarantined | Missing file → empty state; missing `claimed_groups`/`finish_time` → `[]`/`{}` with legacy variant tags; object-form `claimed_groups` quarantines as ambiguous mapping |
| `chars_<acct>.json` | `chars` | `g3-chars-v1`: `{instance_id_string: [level, exp]}`, `level >= 1`, `exp >= 0`, canonical decimal keys. Legacy list form (`[1001, 1006]`) maps each character id to canonical owned instance `7362406472674000000 + cid` at default `[1, 0]`, tagged `chars_list_form_normalized` with the original list preserved in manifest `preserved_extra.chars_legacy_list` | Missing → `{}`; invalid level/keys/duplicates quarantine |
| `wallet_<acct>.json` | `wallet` | `g3-wallet-v1`: legacy scalar currency-1 mirror from `{"money": N}` or scalar `u64` | Missing → `0`; scalar form tagged `wallet_scalar_form` |
| `unlock_read_<acct>.json` | `documents.unlock_read` | `g3-document-unlock_read-v1`: unique unsigned id list | Missing → `[]` |
| `collect_<acct>.json` | `documents.collect` | `g3-document-collect-v1`: domain object preserved verbatim (unknown keys preserved); duplicate item `uniq` ids quarantine | Missing → `{}` |
| `interact_<acct>.json` | `documents.interact` | `g3-document-interact-v1`: domain object preserved verbatim; duplicate `inst_id` values quarantine | Missing → `{}` |
| `npc_interact_<acct>.json` | `documents.npc_interact` | `g3-document-npc_interact-v1`: domain object preserved verbatim; duplicate `inst_id` values quarantine | Missing → `{}` |
| `guide_<acct>.json` | `documents.guide` | `g3-document-guide-v1`: domain object preserved verbatim (including legacy `rewarded` absence/presence) | Missing → `{}` |
| `world_<acct>.json` | `documents.world` | `g3-document-world-v1`: domain object preserved verbatim (including legacy missing optional keys) | Missing → `{}` |
| `events_<acct>.json` | `documents.events` | `g3-document-events-v1`: legacy `{"day": ..., "login_days": N}` projects to the scalar login-day counter `N` (contract default `0`), tagged `events_login_day_projection`. The full legacy object (including `day`) is preserved in manifest `preserved_extra.events_source` and raw source SHA-256 | Missing → `0`; extra/unknown keys quarantine as `ambiguous_legacy_mapping` because a scalar projection cannot preserve them |
| `newbie_<acct>.json` | `documents.newbie` | `g3-document-newbie-v1`: domain object preserved verbatim | Missing → `{}` |
| `acttask_<acct>.json` | `documents.acttask` | `g3-document-acttask-v1`: domain object preserved verbatim | Missing → `{}` |
| `affinity_quest_<acct>.json` | `documents.affinity_quest` | `g3-document-affinity_quest-v1`: schema 1 required; whole `{schema, quotas}` object preserved verbatim | Missing → `{}`; other schema quarantines |
| `story_letters_<acct>.json` | `documents.story_letters` | `g3-document-story_letters-v1`: schema 1 required; whole `{schema, delivered}` object preserved verbatim; duplicate delivered ids quarantine | Missing → `{}`; other schema quarantines |

Cross-view checks are reported as observations, never auto-repaired:
`roster_characters_without_chars_level_entry` and
`progression_chars_and_roster_differ` (roster/`chars`/`progression.chars`
mismatches), plus stored role-id formula mismatch from the G2 parser. The
stored `progress.role_id` is preserved; the computed `role_id_for(account)` is
never substituted.

Source files not projected into envelope fields still appear in the manifest
`source_files` list with path, size, SHA-256, source parse tags/unknown keys,
raw transformation id and source role (`primary`/`fallback`/`provenance`/
`shadowed_provenance`). Every account also has a canonical envelope SHA-256
(compact sorted-key UTF-8 JSON) and an envelope-file SHA-256; the separate
manifest records its own hash in `plan-import`/`reconcile-state`.

## 3. Provenance, ordering and versioning

`[Implemented]`

- `transformation_version = "g3-envelope-v1"`; the manifest carries a
  `transformation_registry` mapping every source family key to a versioned
  transformation id and description.
- Source provenance: every canonical file's relative path, size and SHA-256
  from the G2 inventory, verified on read; source parse status/tags/unknown
  keys preserved per file.
- Content-hash provenance: `envelope_sha256` is SHA-256 of the canonical
  compact sorted-key envelope bytes; `envelope_file_sha256` is SHA-256 of the
  written pretty-printed JSON file. `plan-import` re-verifies both before
  listing a command.
- Deterministic ordering: accounts sorted by `account_key`; source files
  sorted by path; envelope object keys sorted on serialization; gameplay list
  order (bag items, roster, team members, mail arrays) preserved from source;
  no timestamps, random ids or wall-clock values.
- Deterministic repeatability: the importer `run_id` / `--import-run` is a
  deterministic RFC-4122-shaped UUID derived from
  `sha256(account_key, envelope_sha256, transformation_version)`; repeat
  imports with the same content hash/import run are identifiable and the Rust
  importer owns idempotency and per-account transactions.

## 4. Account ownership and credentials

`[Implemented]` The manifest gives each account an explicit ownership block:

```json
"ownership": {
  "account_key": "alice",
  "account_uuid": null,
  "account_uuid_placeholder": "<ACCOUNT_UUID_REQUIRED>",
  "mapping_source": "unmapped",
  "existing_account": true
}
```

`--account-map FILE` accepts a JSON object mapping account keys to UUID strings
(or `null`, or `{"accounts": {...}}`). Supplied UUIDs are validated and must be
unique; `account_uuid_source` becomes `account_map` and the placeholder is
`null`. Unmapped accounts keep the placeholder and `plan-import` marks their
commands with `requires: ["account_uuid_mapping"]`. Unused map entries are
listed as `account_map.unused_mappings`. No credential material is accepted
from or written to the map file.

`[Verified]` The tool never generates passwords, password hashes, tokens,
enrollment tickets or secrets. Manifest `credentials.created`,
`password_generated` and `enrollment_ticket_generated` are `false`; legacy
accounts still require operator-issued enrollment tickets through the account
API as described in `docs/operations/LEGACY-MIGRATION-FOUNDATION.md`.

## 5. Fail-closed quarantine and protected holds

`[Implemented]` G3 builds on the G2 quarantine taxonomy and adds blocking G3
classes:

| Class | Trigger | Disposition |
|---|---|---|
| `ambiguous_legacy_mapping` | conflicting non-empty mail sources; object-form `claimed_groups`; events object with keys that cannot project to scalar login day | `blocked_pending_owner` |
| `protected_account_hold` | account matches the unified G1 protected-name rule (`tester1`..`tester4`, `tester5`, names containing `pre_blueprint`/`tester5`/`protected`) | `protected_hold` |
| `source_changed_during_read` | source SHA-256 differs from inventory at read time | `blocked_pending_owner` |
| `envelope_validation_failed` | final envelope fails strict schema validation | `blocked_pending_owner` |

Reused G2 blocking classes (`invalid_json`,
`duplicate_key_in_document`, `missing_required_field`, `malformed_field`,
`numeric_domain`, `unsupported_schema`, `duplicate_value_in_field`,
`unowned_record`, selector/alias collisions, etc.) also prevent envelope
writing. Duplicate ids in roster/team/mail/achievement/unlock/story arrays,
non-positive bag counts, invalid character levels/exp, and malformed team gem
rows are rejected per the G3 contract.

`[Implemented]` Accounts with any scan or transformation blocking reason, and
all protected accounts, are excluded: no envelope file is written, the
manifest records `g3_status` (`blocked` / `protected_hold`), false
`eligible_for_import`, exclusion reasons and source hashes, and
`plan-import` never lists a command for them. Unowned empty-token records
(`prog_.json`, `progress.json`, `ach_.json`, `newbie_.json` in the current
corpus) remain blocking `unowned_record` quarantine entries and never become
accounts.

## 6. CLI commands

Run from the repository root with Python 3.14, standard library only:

```bash
# Read-only source scan -> per-account envelopes + manifest.
python tools/migration/legacy_migrate.py build-envelopes \
  --data-dir data \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3 \
  [--account-map path/to/account-map.json] [--strict]

# Dry-run only: verify envelopes and list tinsley-db g3-import-state commands.
python tools/migration/legacy_migrate.py plan-import \
  --manifest <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/manifest.json \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/plan \
  [--account-map path/to/account-map.json] [--strict]

# Compare source envelope content/hashes with destination state files, a
# state directory, a DB export JSON file or an optional read-only psql export.
python tools/migration/legacy_migrate.py reconcile-state \
  --manifest <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/manifest.json \
  --state-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3 \
  --out-dir <USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/reconcile
```

`build-envelopes` writes `manifest.json`, `envelopes/<account>.json` and
`build-envelopes-summary.txt`. `plan-import` writes `g3-import-plan.json` and
`g3-import-plan-summary.txt`; it marks `dry_run_only: true`, `executed: false`,
`database_connections: 0`. `reconcile-state` requires exactly one of
`--state-file`, `--state-dir` or `--db-url`; `--out-dir` is optional and writes
`g3-reconcile-report.json` / `g3-reconcile-summary.txt`. Exit codes: `0`
success/ok; `1` strict failure or reconciliation mismatch; `2` usage/IO error
or refused output directory.

`plan-import` command shape, matching the implemented `tinsley-db
g3-import-state` CLI (commands are listed only and never executed by this
tool):

```
tinsley-db g3-import-state \
  --account-id <uuid-or-<ACCOUNT_UUID_REQUIRED>> \
  --file envelopes/<account>.json \
  --import-run <deterministic-uuid> \
  --source-sha256 <canonical-envelope-sha256> \
  --source-file envelopes/<account>.json
```

Envelope paths are relative to the manifest directory. `--source-sha256` is
the canonical envelope content hash; `--import-run` is the deterministic
content-hash UUID. The Rust importer is responsible for validating envelope
schema/hash, per-account transaction, account ownership mapping,
idempotency/repeatability by content hash/import run, and refusing
protected/unmapped accounts (the CLI also requires an existing account row
for `--account-id` and accepts `--url`/`--max-connections` from its own
configuration).

### Reconciliation inputs

`reconcile-state` accepts destination state in these forms:

- `--state-dir DIR`: `<account_key>.json` or `envelopes/<account_key>.json`
  per importable account, each a raw envelope or wrapper with
  `account_key`/`account_uuid` + `envelope`/`state`/`body` (optional
  `envelope_sha256`); extra JSON files are reported.
- `--state-file FILE`: a raw envelope (needs `--account` or a single-importable
  account manifest), an `accounts` list/object (DB export style), or a direct
  `{account_key: envelope-or-wrapper}` map.
- `--db-url URL [--db-query-file FILE]`: optional read-only `psql` engine.
  The SQL must be a single `SELECT`/`WITH` query; mutating/session keywords and
  multi-statements are rejected. The default query expects a proposed read-only
  export relation `game.account_state_envelopes(account_key, account_uuid,
  envelope)`. The URL is never written to reports or stdout; `psql` errors are
  redacted. File reconciliation requires no database or secrets.

Checks: source envelope file/canonical integrity against the manifest;
destination coverage/duplicates; semantic + hash equality (recursive diff paths
reported); destination envelope schema validity; declared hash validity; no
protected or excluded/quarantined accounts (or empty account keys) in the
destination; extra destination accounts reported as non-failing (for example
post-cutover accounts). Any mismatch exits 1.

## 7. Cutover boundary and rollback limitation

`[Implemented]` / `[Proposal]`

- Envelopes are built from an isolated read-only legacy snapshot; the legacy
  directory remains unchanged and is never dual-written.
- Planned import commands are dry-run metadata only. Import execution belongs
  to the Rust `tinsley-db g3-import-state` importer, which must apply one
  account per transaction and use envelope content hash/import run identity so
  a repeated run is detectable/repeatable.
- **Rollback limitation:** a database with new committed gameplay writes
  cannot be safely rolled back to an older JSON snapshot without
  reconciliation. The legacy JSON snapshot is an exact rollback artefact only
  before the first accepted post-cutover DB write; after any accepted write,
  rollback requires reverse export/reconciliation or restoring a DB backup and
  accepting the loss of newer writes. This tool does not promise dual-write
  recovery.
- Import is repeatable by content hash/import run, and per-account transaction
  boundaries are handled by the Rust importer (not by this Python tool).

## 8. Verification (real outputs)

`[Verified]` Unit tests (synthetic temp fixtures only):

```bash
python -m unittest discover -s tools/migration/tests -p "test_*.py" -v
```

Result: **36 tests OK** (21 existing G2 tests + 15 new G3 tests; Python 3.14.9)
covering: envelope schema/round-trip for all families and helper documents,
absent-family defaults, progress missing items/task, mail missing read and
mail fallback, team 17-digit vs 19-digit vs extended gems, chars map/list,
malformed/duplicate/ambiguous quarantine, unsupported schema, unowned records,
five protected holds excluded from envelope writing and import plans,
deterministic repeatability, source byte/mtime immutability, output-directory
refusal inside `data/`, reconciliation match/mismatch/diff/source tampering/
protected-in-destination/DB-export/single-envelope, read-only SQL guard and
mocked `--db-url` secret redaction, no credentials.

`[Verified]` Read-only run against repository `data/`, writing only to
`<USER_HOME>/tinsley-dev/g2-evidence/legacy-g3/` (outside the repository):

| Measure | Value |
|---|---:|
| Source corpus files / bytes | 28,767 / 774,911,761 |
| `source_digest.corpus_sha256` | `44beda2e8175820df430a195e5cd3729e34527e1089cd93b498a5b4d0310c46b` |
| Source unchanged after rescan | yes |
| Accounts in manifest | 884 |
| Envelopes written | 879 |
| Ready accounts | 879 |
| Protected-hold accounts excluded | 5 (`tester1`..`tester5`) |
| Blocked accounts / G3-quarantined accounts | 0 / 0 |
| Unowned empty-token records quarantined | 4 (`ach_.json`, `newbie_.json`, `prog_.json`, `progress.json`) |
| Combined quarantine records | 3,351 (blocking 9, nonblocking 3,342) |
| Envelope validation (all 879) | 0 errors |
| Envelope file hash mismatches | 0 |
| Import commands listed (dry-run only) | 879; 0 protected; 4 unowned excluded |
| Commands requiring account UUID mapping | 879 (placeholder `<ACCOUNT_UUID_REQUIRED>`) |
| Reconciliation `--state-dir` (envelopes) | ok; 879 matched, 0 mismatched, 0 missing; 6/6 checks passed |

No database was contacted, no importer command was executed, no credentials
were generated, and repository `data/` was not modified.

## 9. Limitations and unresolved items

- `[Unresolved]` The Rust importer/`0004` schema appeared in a parallel
  workstream after this tooling was implemented and its `tinsley-db
  g3-import-state` flags (`--account-id`, `--file`, `--import-run`,
  `--source-sha256`, `--source-file`) were aligned into the plan output. No
  real database import or DB export was performed by this work package.
- `[Unresolved]` `--db-url` reconciliation depends on a read-only export
  relation (`game.account_state_envelopes`) or operator-supplied SQL returning
  `account_key`/`account_uuid`/`envelope` rows, plus `psql` on PATH; it was
  only exercised with a mocked `psql`.
- `[Implemented]` `events` runtime document is the scalar login-day counter
  per the G3 contract example (`0` default); legacy `day` and the full object
  are preserved in manifest provenance (`preserved_extra.events_source`) and
  the raw source hash, not in the runtime envelope. If the runtime helper needs
  the full events object, a versioned follow-up transformation is required.
- `[Implemented]` `chars_<acct>.json` list form is normalized to canonical
  owned instance ids at `[1, 0]` with the original list preserved in manifest
  provenance; legacy 2-element team members gain `gems: []`. Both are tagged,
  versioned transformations in `g3-envelope-v1`.
- `[Unresolved]` Owner disposition is still required for the 4 unowned records
  and the 5 protected-hold accounts; `--strict` fails while blocking quarantine
  or exclusions remain.
- `[Implemented]` No commit or push was performed.

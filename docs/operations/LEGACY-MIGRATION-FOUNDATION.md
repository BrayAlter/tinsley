# Legacy migration foundation (Phase III G2)

Status: G2 migration foundation implemented and locally verified; no database
import, schema application, save modification, service restart or commit/push
is included. Tooling lives in `tools/migration/legacy_migrate.py` with tests in
`tools/migration/tests/test_legacy_migrate.py`.

Labels: `[Implemented]`, `[Verified]`, `[Proposal]`, `[Unresolved]`.

## 1. Scope and non-destructive guarantees

`[Implemented]` The tool provides inventory, classification, per-family
parser/normalizer foundation, account union/candidate manifest, quarantine
taxonomy, dry-run and reconciliation for the G2 foundation.

`[Verified]` Safety properties enforced by code and tests:

- source files are opened read-only and SHA-256 hashed; no rename, rewrite,
  delete, backup consumption or temp creation under `data/`;
- `--out-dir` is mandatory for `inventory`, `dry-run` and `reconcile` and is
  refused if it resolves to `--data-dir` or below it;
- source immutability is measured twice per run (manifest digest before and
  full re-walk/re-hash after) and enforced as a reconciliation check;
- deterministic output: sorted lists/objects, no wall clock, random ids or
  timestamps; same source bytes + tool version produce byte-identical JSON and
  summaries;
- no database connection, import, credential, password, ticket or enrollment
  secret is created or written. `candidate-manifest.json` contains account keys,
  role ids and hashes only;
- historical logs/captures/checkpoints/Blueprint state are classified by path
  and hashed only; their content is not copied into reports and remains private.

Commands and output schema are documented in `tools/migration/README.md`.

## 2. Corpus definition and baseline clarification

`[Verified]` The 2,135 protected top-level `data/*.json` baseline is **not**
2,135 player saves. It is the count of every top-level `data/*.json` file.
The migration corpus is defined by exact save-family selectors plus an explicit
authored-dataset allowlist, not by the top-level JSON count.

Read-only measurement of the current `data/` at implementation time
(2,135 top-level `*.json`; 1,801 top-level `*.json.bak`; 4,157 top-level files;
28,767 examined files including subdirectories; 774,911,761 bytes):

| Top-level `*.json` membership | Count |
|---|---:|
| Total top-level `*.json` | 2,135 |
| Account-owned canonical saves (`account_save`) | 91 |
| Fixture/synthetic canonical saves (`fixture_save`) | 1,997 |
| Static authored datasets (allowlist) | 38 |
| Top-level QA report artifacts (`replay_report*.json`) | 5 |
| Unowned empty-token records (blocking) | 4 |
| Pending finalize journals | 0 |
| Unknown/unclassified JSON | 0 |
| Membership sum equals total | yes |

Other measured totals:

| Measure | Value |
|---|---:|
| Account-owned + fixture canonical saves | 2,088 |
| Top-level backups (`.json.bak`, `.pre_*`, `.bak_*`) | 1,812 (1,800 save backups, 6 dataset backups, 6 pre-edit backups) |
| `blueprint/**` files classified separately | 1,066 |
| Account union (safe non-empty tokens) | 884 (13 non-synthetic, 871 synthetic, 5 protected) |
| Accounts with `prog_*` | 86 |
| Accounts with `progress_*` but no `prog_*` | 25 |
| Accounts across two or more tracked family keys | 564 |
| Shell accounts (no canonical `prog_`/`progress_`) | 773 |
| Mail-only accounts (no canonical `prog_`/`progress_`) | 120 |
| Accounts with only `progress_<acct>_chars` or other sidecars | included in shell count |
| Candidate status | ready 879, protected_hold 5, blocked 0 |
| Quarantine records | 3,346 (4 blocking, 3,342 nonblocking) |
| Blocking quarantine | 4 × `unowned_record` (`prog_.json`, `progress.json`, `ach_.json`, `newbie_.json`) |
| Nonblocking quarantine | 1,812 `backup_only` + 1,530 `orphan_side_file` |
| Reconciliation | 11/11 checks passed; source unchanged yes |
| `--strict` outcome | exit 1 until the 4 unowned records receive owner disposition |

Parser variants measured on the same corpus: `mail_missing_read` 146,
`ach_missing_claimed_groups` / `ach_missing_finish_time` 13 each,
`progress_missing_items` 1, team instance ids 8 × 17-digit legacy and
10 × 19-digit canonical, `team_member_extended_form` 1,
`progress_mails_list_form` 1, `chars` map 5 / list 1,
`progress_stored_role_id_differs_from_formula` 12, `migrated` distribution
0 × 1 / 2 × 86. Empty-token records contain real legacy state and are
quarantined as `unowned_record`; they never create an account.

The 5 top-level QA artifacts (`replay_report*.json`) and `pak_keys.json` are
excluded from migration inputs; `pak_keys.json` is allowlisted as sensitive and
only hashed.

## 3. Classification model

| Class | Meaning | Migration input |
|---|---|---|
| `account_save` | Exact G1 family for safe non-synthetic account token, `.json` | Candidate |
| `fixture_save` | Same families for synthetic/fixture prefix | Candidate with `synthetic: true` |
| `static_authored_dataset` | Explicit allowlist or `manifest*.json` / `server_info_official*.json` | No |
| `blueprint_admin_state` | `blueprint/**` | No |
| `backup` | `.json.bak`, `.pre_*`, `.tmp`, `.bak_*`, dataset backups | No; nonblocking `backup_only` |
| `journal_pending` | `txn_<acct>_finalize.json` | No; blocks account |
| `logs_captures_artifacts` | Logs, captures, checkpoints, historical quarantine, recorder artifacts, top-level QA reports | No |
| `unowned_record` | Empty token (`prog_.json`, `progress.json`, `ach_.json`, `newbie_.json`) | No; blocking quarantine |
| `unknown_json` | Other top-level JSON or unsafe save-like token | No; blocking review |

Exact selectors are the 17 G1 families (`prog`, `progress`, `mail`, `ach`,
`collect`, `interact`, `npc_interact`, `guide`, `world`, `events`, `newbie`,
`acttask`, `unlock_read`, `story_letters`, `affinity_quest`, `wallet`, `chars`)
plus `progress_<acct>_{chars,team,mails}`, matching the account token exactly.
`progress_qa_bob.json` belongs to `qa_bob`, not `bob`. A `progress_<base>_<sub>`
filename whose `<base>_<sub>` also exists as an account token is a blocking
`selector_collision` for both accounts.

Authored allowlist (38 files): `achievements.json`, `activity_list.json`,
`activity_tasks.json`, `battle_attributes.json`, `battle_data.json`,
`business_rewards.json`, `case_catalog.json`, `case_publish_tasks.json`,
`client_urls.json`, `collection.json`, `drops.json`, `expose.json`,
`gacha_rules.json`, `gameplay.json`, `global_event_sub.json`, `items.json`,
`manifest.json`, `manifest.prev.json`, `manifest_live.json`,
`manifest_live_1.0.1.21.json`, `manifest_official.json`,
`manifest_record.json`, `manifest_record_1.0.1.16.json`,
`manifest_record_1.0.1.21.json`, `map_teams.json`, `motives.json`,
`newbie.json`, `npcs.json`, `pak_keys.json`, `patrol_monsters.json`,
`progression.json`, `server_info_official.json`,
`server_info_official_prev_1.0.1.16.json`, `tasks.json`,
`temporary_characters.json`, `tmp_teams.json`, `unlock.json`,
`wind_roads.json`. `--allowlist` extends this set; `--reject` forces files to
review.

## 4. Parser/normalizer foundation

`[Implemented]` Fail-closed strict JSON: UTF-8 without BOM, duplicate object
keys rejected (`duplicate_key_in_document`), non-finite constants rejected,
top-level type checked per family, required fields checked, unsigned integer
ranges checked. Missing optional fields are tagged as legacy variants; no
silent defaults or conversions are applied and no `prog_*` migration transform
is run in this foundation.

`[Implemented]` Captured schema markers and variants:

- `prog`: `migrated`, `recovered_creation_reward`,
  `tutorial_gacha_reconciled`; `migrated < 2` is tagged `migrated_lt_2`; known
  key set from `progression::State` (60 fields); unknown top-level keys listed
  and preserved in raw SHA-256;
- `progress`: required `role_id`, `gender`, `role_name`, `second_role_name`,
  `named`, `map_id`; optional `task`/`items` missing variants; stored `role_id`
  compared with `role_id_for(account)` (FNV-1a 64-bit mapped to
  `1_000_000_000..4_000_000_000` from `gateway.rs:157-164`); stored mismatch is
  reported, never used to change the computed id;
- `progress_<acct>_team`: `members`/`slot` required; 17-digit legacy and
  19-digit canonical instance id conventions preserved per file with
  mixed/other tags; extended 3-element member rows accepted and tagged;
- `mail`: `claimed`/`deleted`/`delivered` required; missing `read` accepted as
  `mail_missing_read`; no empty-default applied on corrupt files;
- `ach`: `claimed`/`completed`/`progress` required; missing
  `claimed_groups`/`finish_time` tagged;
- `progress_<acct>_mails`: list fallback form and mail-object form tagged;
- `chars`: list or map; `wallet`: object or scalar; other domain documents
  validate their required top-level keys (collect/guide/world/events/newbie/
  acttask/interact/guide);
- `story_letters` / `affinity_quest`: schema 1 required; other schema is
  `unsupported_schema` quarantine.

Normalized candidate manifest: one record per safe non-empty account token in
canonical save filenames (including blocked accounts, so nothing disappears),
with `account_key`, `families` counts, per-file `family`/`subfile`/SHA-256/
size/parse status/tags/quarantine classes, `synthetic`, `protected`,
`existing_account`, `has_character_save`, `shell_account`, `role_id`,
`stored_role_id`, `username_normal_form`, `username_conforming`,
`candidate_status`, `blocking_reasons`, `pending_journal`, `alias_collision`,
`role_id_collision`, backup file hashes, `welcome` existing-account marker and
`enrollment` (`credential_state: none`, `requires_operator_enrollment_ticket:
true`, `password_generated: false`). Protected names are held
(`protected_hold`), synthetic fixtures are flagged (`synthetic: true`,
`cohort: fixture_or_synthetic`), and alias/selector collisions block both
involved accounts.

## 5. Quarantine taxonomy and dispositions

| Class | Blocking | Trigger | Disposition |
|---|---:|---|---|
| `invalid_json` | yes | unreadable/non-UTF-8/BOM/bad JSON | blocked_pending_owner |
| `duplicate_key_in_document` | yes | duplicate object key at any depth | blocked_pending_owner |
| `wrong_top_level_type` | yes | family expects object/array, got other | blocked_pending_owner |
| `missing_required_field` | yes | required family field absent | blocked_pending_owner |
| `malformed_field` | yes | known field wrong shape/type | blocked_pending_owner |
| `numeric_domain` | yes | negative/overflow/non-integer/out-of-range | blocked_pending_owner |
| `unsupported_schema` | yes | story_letters/affinity_quest schema ≠ 1 | blocked_pending_owner |
| `unowned_record` | yes | empty account token | blocked_pending_owner |
| `unnormalizable_account` | yes | save-like token outside safe rule | blocked_pending_owner |
| `account_alias_collision` | yes | normalized handle or `role_id_for` collision | blocked_pending_owner |
| `selector_collision` | yes | progress subfile name also an account token | blocked_pending_owner |
| `pending_finalize_journal` | yes | `txn_<acct>_finalize.json` present | blocked_pending_owner |
| `unknown_json` | yes | unclassified top-level JSON | blocked_pending_owner |
| `rejected_by_operator` | yes | filename in `--reject` | blocked_pending_owner |
| `orphan_side_file` | no | shell account file without `prog_`/`progress_` | reported_nonblocking |
| `backup_only` | no | `.json.bak`/`.pre_*`/`.tmp`/`.bak_*` | reported_nonblocking |

Legacy variants (`ok_legacy_variant`) and unknown document keys are accepted
with tags and preserved by raw SHA-256; they are reported in
`variants`/`markers`, not placed in the blocking quarantine list. Each
quarantine record includes class, file, account token, raw SHA-256, size,
reason, blocking flag, disposition and source class; account-level collision
records set `account_level: true`. No blocking class may be ignored silently;
`--strict` fails while any blocking record remains.

## 6. Dry-run and reconciliation

`[Implemented]` `reconcile` (and each command's report) evaluates 11 checks:

1. coverage — every examined file has a class; every unknown/unowned/journal
   or blocking entry has a quarantine record; top-level class sum matches;
2. top-level JSON membership — membership sum equals total; 2,135 is not
   misreported as pure player saves;
3. per-account family counts — recomputed family counts equal recorded counts
   and sum to file count;
4. account union — every safe canonical save entry belongs to an account and
   every account file is an inventory entry;
5. duplicates and aliases — duplicate paths/accounts, normalized-handle and
   `role_id_for` collisions, selector collisions listed;
6. anomaly counts — unowned, unknown, pending journals, shell accounts,
   orphan side files, backups and backup-only tokens match;
7. no source mutation — before/after corpus, top-level and Blueprint digests
   and file/byte counts equal;
8. hash equality — prior report per-file hash/size/class comparison, or
   self/after-rescan digest equality when no prior report exists;
9. quarantine accounting — every record has required fields and correct
   disposition; blocking entries are covered;
10. protected flags — account `protected` equals the unified G1 name rule;
11. existing-account and shell flags — `existing_account`, `has_character_save`
    and `shell_account` are consistent.

Exit behavior: structural reconciliation failure exits 1; `--strict` also
exits 1 when any blocking quarantine record remains. The current corpus has
reconciliation 11/11 passed with source unchanged, and `--strict` exits 1 for
the four blocking `unowned_record` entries pending owner disposition.

## 7. Credential enrollment foundation

`[Implemented]` The tool creates **no credentials**. It does not generate,
derive, default or print passwords, password hashes, enrollment tickets or
tokens. Existing usernames were never secrets and are not reused as passwords.
The candidate manifest records only:

```json
"enrollment": {
  "credential_state": "none",
  "requires_operator_enrollment_ticket": true,
  "password_generated": false
}
```

`[Proposal]` Existing legacy accounts are enrolled only through secure,
operator-issued, expiring, single-use enrollment tickets:

- ticket possession is not a password and must not be derived from the legacy
  account key, role id, filename, hash or any shared/default value;
- a ticket is generated by the server/store account boundary with at least 128
  bits of cryptographic randomness, returned once to the operator, and stored
  only as a keyed hash with `account_id`, `purpose` (`legacy_enrollment` or
  `credential_reset`), `created_by`, `created_at`, `expires_at`,
  `required_uses = 1`, `used_at = null`, `revoked_at = null`;
- presentation must be bound to the target account/username and single-use
  transaction; consumption is atomic (`UPDATE ... WHERE used_at IS NULL AND
  expires_at > now()`), audited, and rejects expired/used/revoked tickets with
  a generic error;
- the ticket exchange lets the player choose their own password (minimum
  policy, Argon2id PHC storage, no password logging); if operator creates a
  temporary credential instead, it is random, one-time and `must_change=true`;
- imported accounts carry the existing-account marker and are excluded from
  automatic Welcome Mail; migration maps the legacy Welcome ledger by legacy
  key in the same step as account import;
- ticket issuance and redemption belong to the store/account API boundary
  (proposed `POST /account-api/v1/invites` for invite codes and
  `POST /account-api/v1/accounts/{account_id}/credential-reset` for one-time
  reset/enrollment tickets). This tool does not call that API, does not hold
  service tokens and is not a credential store. No enrollment CLI command is
  implemented in this work package; when the store exposes one it must keep
  the secret out of reports, command history and logs.

`[Unresolved]` Owner policy for tester/protected accounts and whether an
explicit enrollment window is allowed; exact store command/API name and ticket
table DDL are outside this tool. Until then legacy file-mode remains available
for the protected baseline and no database import is authorized by this
foundation.

## 8. Verification and limitations

`[Verified]` Unit tests: `python -m unittest discover -s
tools/migration/tests -p "test_*.py" -v` — **21 tests OK** (synthetic temp
fixtures only): all classification classes, 2,135 top-level JSON regression
with 1,801 backups not counted as saves, selector/property collisions,
malformed JSON/duplicate-key/domain/schema quarantine, legacy variants and
markers, protected flags and `protected_hold`, empty-token unowned records,
allowlist/--reject, deterministic idempotent reports, source byte/mtime
immutability, output-directory refusal inside `data/`, strict exit codes,
reconcile prior-report hash drift detection, inspect, and a read-only
subprocess dry-run on a small synthetic copy.

`[Verified]` Read-only dry-run against repository `data/` wrote only to
`$HOME/tinsley-dev/g2-evidence/legacy/` (outside the repository);
source digest was unchanged after re-scan. `data/` was not modified.

`[Unresolved]` This is an inventory/parse/dry-run/reconcile foundation, not an
importer: no database schema/load, per-account transaction, reverse projection
R3/R4/R14 implementation, quarantine DB table, Welcome ledger import or
credential ticket implementation is included. The 5 `protected_hold`
accounts (unified G1 rule: `tester1`..`tester5`), 1,997 fixture/synthetic
saves, historical captures/checkpoints and the 2,135 baseline remain protected
assets requiring owner decisions before any future import or cutover.

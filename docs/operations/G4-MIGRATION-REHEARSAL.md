# G4 Migration Rehearsal (Disposable PostgreSQL, Actual Committed Import)

Date: 2026-12-28
Owner scope: `tools/migration/**` and this document only. No server, store,
blueprint, capture or repository `data/` files were modified.

This document records the end-to-end G3/G4 migration rehearsal run against the
disposable database `tinsley_g4_rehearsal`, using the real `tinsley-db
g3-import-state` path, the real `tinsley-store` enrollment/credential CLI
commands and the real `tinsley-server` PostgreSQL gateway mode.

## Command run

```bash
python tools/migration/rehearse_g4_import.py \
  --recreate-existing \
  --database tinsley_g4_rehearsal
```

Exit code `0`. Evidence root:
`$HOME/tinsley-dev/g4-evidence/migration`.

Unit tests:

```bash
python -m unittest discover -s tools/migration/tests -p 'test_*.py' -v
```

Result: `Ran 53 tests ... OK` (36 pre-existing tests + 17 new tests in
`tools/migration/tests/test_rehearse_g4.py`).

Secrets were read only from the external local file
`$HOME/tinsley-dev/secrets/dev-secrets.json` at runtime and passed to
child process environments only. They were never printed, logged, written to
evidence or committed.

## Fixes applied to the rehearsal tool

1. **Runtime-shaped synthetic fixtures**: `prog_synth_alpha.json` uses the
   runtime `progression::State` structures (`profile.head_icon_id/introduction/
   display_chars`, `activity.claimed`, object-shaped `shop_counts`, structured
   `red_points`, `patrol_kills[{monster_id,killed_at_ms}]`, runtime `chars`
   records, side task, motive and equipment fields) plus one deliberate unknown
   key `side_extension` to exercise `progression.overflow`. The legacy roster
   fixture is `[1001, 1006]`; the runtime prepends main detective `1002`, so the
   expected logged roster is `[1002, 1001, 1006]`.
2. **Login log assertions**: `login_log_markers()` now requires the actual
   runtime reload line:
   `progression loaded: wallet1=500 chars=3 motives=1 equipment=1 roster=[1002, 1001, 1006]`
   and `progress loaded: named=true gender=1 map=11001`.
3. **Backup/restore reordered before accepted server login**: the verified
   `pg_dump` backup, `backup_restore.py restore-drill` and custom restore exact
   state check now run before `login-a`/`login-after-restart-b`. This makes the
   restored database equal the exact pre-login imported gameplay state and
   original document set (including `progression.overflow`).
4. **Safe `--recreate-existing`**: only names starting with
   `tinsley_g4_rehearsal` may be recreated; reserved databases
   (`tinsley_dev`, `postgres`, `template0`, `template1`) and all other names are
   refused. Recreation uses `DROP DATABASE IF EXISTS "<db>" WITH (FORCE);` and
   verifies absence before `CREATE DATABASE`.
5. **Unique scratch restore names**: each run uses a random 8-hex run token
   (`2129d278` in this run), giving
   `tinsley_g2_restore_g4_2129d278` (restore-drill policy name) and
   `tinsley_g4_restore_2129d278` (custom restore). Both were dropped and
   verified absent.
6. **Post-login state diff capture + known defect reporting**: the script now
   records pre-login vs post-login state changes, document adds/removes/rewrites,
   `progression.overflow` loss and restart relational-state equality instead of
   failing on the known runtime rewrite.
7. **Stale evidence cleanup**: owned output subtrees (`logs/`, `synthetic/`,
   `restore/`) and report files are removed before rebuilding, so no pre-fix
   synthetic shapes remain.

## Actual rehearsal results

### Database setup and recreation

- Existing `tinsley_g4_rehearsal` present before run: `true`.
- Recreated with `DROP DATABASE IF EXISTS "tinsley_g4_rehearsal" WITH (FORCE);`:
  `true`.
- Created new database owned by migrator; schema migrations applied:
  `[1, 2, 3, 4, 5]` (`from_version 0`, `to_version 5`).
- Repeated `tinsley-db migrate`: `already_current = true` (no-op).
- Health: `ok = true`, `schema_version = 5`, `expected_schema_version = 5`,
  PostgreSQL `17.12`.

### Synthetic fixture construction and dry-run plan (no DB import in this stage)

- Synthetic source files: `36`, corpus/top-level SHA-256:
  `d1ce46ac56bbcd29e05aebdf7ed1747acd890036bc7b7c3b8bc5c5e9360835fe`,
  source unchanged: `true`.
- Manifest accounts: `3` total; `2` envelopes written (`synth_alpha`,
  `synth_beta`); `1` protected hold (`tester1`) excluded; `4` unowned records
  excluded; `1` account excluded from import; blocking quarantine `5`
  (intentional negative fixtures; `strict_ok = false` is expected here).
- Synthetic dry-run import plan: `2` commands, `0` DB connections, `0` executed,
  `protected_included = 0`.

### Isolated read-only corpus sample and dry-run plan

- Manifest SHA-256:
  `df495016a16b3346b17e48838dad935c1a8f78cd746378cd240950567d446d10`.
- Manifest counts: `884` accounts total, `879` envelopes written, `5`
  protected-hold accounts, `4` unowned records, `5` accounts excluded from
  import. All `5` protected holds and `4` unowned records were excluded from
  selection.
- Selected deterministic sample: `a`, `d`, `mig-test`, `conformance-7`,
  `official-replay-1` (recorded as `real-01`..`real-05`; envelope file and
  canonical hashes verified before use).
- Isolated dry-run import plan: `879` commands, `0` DB connections, `0`
  executed, `protected_included = 0`, selected commands match.

### Actual committed database import

`tinsley-db g3-import-state` imported **7 accounts** (`2` synthetic + `5`
isolated real sample), all at revision `1` with state_rev `1`, and all
per-domain reconciliations passed (`7/7`):

- 9 domain groups verified per account: `progress`, `progression`,
  `achievements`, `mail_state`, `roster`, `chars`, `wallet`, `documents`,
  `accounts`.
- 17 state tables plus the `accounts` projection and `ops.legacy_import_log`
  provenance checked per account.
- Source -> envelope -> DB row reconciliation and content hashes matched for
  every account (`source_sha256`, `import_run`, canonical envelope hash and
  `source_record_hash` equal; credentials absent).
- Documents: `synth_alpha` has `12` progression documents + `11` helper
  documents (progression docs include `progression.overflow`); all 7 accounts
  verified with expected document splits.

| Label | Source format | Source files | Envelope SHA-256 |
|---|---|---:|---|
| `synth_alpha` | synthetic | 20 | `90b43163812720cb518ddd458098c14b96e322c93bf1d5a85500018c995dc18f` |
| `synth_beta` | synthetic | 10 | `c80cd885571783eefb82e5402f57572bc0ff31650f173e0e28e3e11d6236ef12` |
| `real-01` | isolated corpus copy (`a`) | 1 | `ec6a679cdd4d550810748554d492b1a1aa41ba711465f9c73d2293c69b440d4e` |
| `real-02` | isolated corpus copy (`d`) | 7 | `34b0379683fbd09c77009f452892e0c91fc81d46bdf558dc6c4510ce53c9b226` |
| `real-03` | isolated corpus copy (`mig-test`) | 5 | `4fea8799794b44a24c6394c792a5d2260c4a0156b47b5f193c66c520c5fe8318` |
| `real-04` | isolated corpus copy (`conformance-7`) | 13 | `ec5adc8948203e52c05391f5e4e6ad0391637a93f896ba298bd15e536d53f8ab` |
| `real-05` | isolated corpus copy (`official-replay-1`) | 13 | `b3fafdc43cbc0e73c8a59439c72f04b9a26192e8cd6f7c8538ac2a25bb6422b4` |

### Idempotency

`7/7` accounts passed repeated-import checks:

- repeat with the same import run: revision stays `1`;
- repeat with a distinct run id and same source hash: revision stays `1`;
- `state_rev` before/after stays `1`; `ops.legacy_import_log` rows stay `1`;
- full account state before/after identical (`no_duplicate_writes = true`).

### Trigger-injected transaction rollback

- Temporary `BEFORE INSERT` trigger on `game.account_documents` raised
  `g4_rehearsal_injected_failure` for `synth_beta`; trigger/function removed
  afterwards in the disposable DB.
- Importer exited `1` with
  `g3-import-state failed: database error: ... g4_rehearsal_injected_failure`.
- Attempted mutations (`wallet = 9999`, role_name `RollbackMustNotPersist`,
  bag item `9001`, team slot `7`) were absent; full state equal before/after;
  `state_rev` unchanged; `legacy_import_log` unchanged;
  `zero_partial_changes = true`.

### Legacy account enrollment (no default passwords)

- 7 operator-provisioned accounts started `status = invited`,
  `existing_account = true`, `0` credential rows.
- Pre-enrollment login refused: `pre_enrollment_login_result = 1805`,
  accepted `false`; server log archived.
- Enrollment ticket was issued via `tinsley-tools account credential-reset`
  and redeemed via `redeem-ticket` with an ephemeral in-memory passphrase.
- Ticket stored as SHA-256 hash only; raw `tenr_...` token not stored in DB and
  redacted from evidence; ticket used once.
- After redemption: account status `active`, credential algorithm `argon2id`
  (`$argon2id$` PHC), `must_change = true`; total credential rows `1`; all other
  rehearsal accounts remain invited with `0` credential rows.
- `default_passwords_generated = false`,
  `ephemeral_passphrase_recorded = false`.

### Backup and restore (before any accepted server login)

- Backup tool: `tools/db/backup_restore.py backup` against
  `tinsley_g4_rehearsal`.
- Backup file (kept outside evidence because the dump contains the argon2id
  credential hash):
  `$HOME/tinsley-dev/backups/g4-rehearsal/tinsley_g4_rehearsal_20261228T151043Z_g4-rehearsal.pgdump`
  - SHA-256: `96b9d16cba0b04a2f794d7ab1d02808354250de682bf21e41b6e6f14c9b33e3f`
  - Size: `140273` bytes; TOC objects: `319`; `verify.verified = true`.
- State revisions at backup: `real-01..05 = 1`, `synth_beta = 1`,
  `synth_alpha = 3` (ticket issue + redemption bump the account row
  `state_rev`; gameplay content verified equal to imported state via
  `pre_login_gameplay_content_equals_imported_state = true` and zero diffs).
- Restore drill (`tinsley_g2_restore_g4_2129d278`): status `PASS`, inventory
  matches, `44` tables source/restored, `359` rows source/restored,
  `verification_diffs = []`; scratch dropped and verified absent.
- Custom restore (`tinsley_g4_restore_2129d278`): all `7` accounts checked;
  exact state equality after restore `true`; `legacy_import_log` equal `true`;
  restored state_revs match backup; scratch dropped and verified absent.
- Evidence report: `restore/tinsley_g2_restore_g4_2129d278_restore_drill.json`.

### Server login, restart persistence and post-login boundary defect

- Two separate server processes (stop/restart) logged in `synth_alpha` through
  the gate protocol (`auth-smoke`): both accepted, username echo matched,
  `role_id = <ROLE_ID_REDACTED>` matched.
- Both logs contain:
  - `account 'synth_alpha' progress loaded: named=true gender=1 map=11001 task=Some((1001, 1))`
  - `account 'synth_alpha' progression loaded: wallet1=500 chars=3 motives=1 equipment=1 roster=[1002, 1001, 1006]`
- `stage_data` used `37` authored files copied from the repo allowlist; no
  `pak_keys.json`; `0` per-account save files written.
- `state_rev`: `3` before login -> `4` after `login-a` -> `4` after restart
  `login-b`. Restart relational table diff `[]`; no documents added/removed
  between `login-a` and `login-b`.
- Post-login boundary commit diff (captured in
  `restart_persistence.post_login_state_diffs` and `known_defects`):
  - **`progression.overflow` lost**: before
    `{"fields":{"side_extension":{"x":1}}}`; after `null`; lost fields
    `["side_extension"]`; document removed.
  - Documents added (runtime defaults): `progression.affinity`,
    `progression.case`, `progression.coffee`, `progression.constellation`,
    `progression.gacha`, `progression.house`, `progression.intel`,
    `progression.store`, `progression.talents`, `progression.team_temp`,
    `progression.world_skill`.
  - Documents changed: `progression.activity`, `progression.meta`,
    `progression.misc`, `progression.profile`, `progression.quest_aux`,
    `progression.world_clock`.
  - Other runtime normalizations observed in the same boundary commit:
    `account_roster` 2 -> 3 rows (runtime prepends main `1002`),
    `characters` 2 -> 3 rows, `character_levels` adds/normalizes `1006` to
    level `1`, `achievement_state` 2 -> 26 rows, `quest_states` adds
    auto-started root side task `9006`, `team_members` empty-gem row loses
    explicit `has_gems = true`, `unique_items` gains runtime-default fields
    (`claim_time`, `owner`, `skin_id`, `enchant_candidate`, `total_enchant`).

## Evidence inventory

Under `$HOME/tinsley-dev/g4-evidence/migration`:

- `rehearsal-report.json` (schema `g4-migration-rehearsal-report-v1`, 117455
  bytes) and `rehearsal-summary.txt`;
- `logs/server-pre-enrollment.log`, `logs/server-login-a.log`,
  `logs/server-login-b.log`;
- `synthetic/source/` (36 deterministic fixture files);
- `synthetic/build/manifest.json`, `synthetic/build/envelopes/synth_alpha.json`,
  `synthetic/build/envelopes/synth_beta.json`, `synthetic/build/build-envelopes-summary.txt`;
- `synthetic/plan/g3-import-plan.json`, `synthetic/plan/g3-import-plan-summary.txt`;
- `synthetic/injected-failure-envelope.json`;
- `restore/tinsley_g2_restore_g4_2129d278_restore_drill.json`.

Sanitization check: `known_secret_values_in_evidence = 0`; ticket and passwords
redacted/never written; backup dump deliberately kept outside evidence.

## Tests

`tools/migration/tests/test_rehearse_g4.py` adds 17 deterministic unit tests
(no DB, network, secrets or repository `data/` access) covering:

- database target validation and `--recreate-existing` prefix guard;
- `DROP DATABASE ... WITH (FORCE)` SQL guard/refusals and parser flag;
- unique scratch names and policy-shaped naming;
- login log markers requiring runtime-prepended roster
  `[1002, 1001, 1006]` and runtime fields;
- runtime-shaped synthetic fixture structures and envelope projection of
  `progression.overflow`;
- projected-state reconciliation match and mutation/missing-overflow detection;
- post-login state diff summarizer (overflow loss, doc add/remove/rewrite,
  doc_rev-only, no-op);
- stale evidence cleanup, deterministic UUIDs and deep-diff behavior.

## Limitations and known defects

1. **`progression.overflow` loss on post-login boundary commit (known defect,
   out of scope to fix in `tools/migration`)**: store round-trip preserves
   unknown progression keys in `progression.overflow`, but runtime
   `progression::State` has no unknown-field capture. When the gateway commits
   the boundary envelope on login, unknown overflow keys are dropped and named
   progression documents are rewritten/added in runtime shapes, advancing
   `state_rev`. This rehearsal reproduces and records the defect; it does not
   patch server/store code. Mitigation for this run: backup/restore is executed
   before any accepted login, so the restored database preserves the exact
   imported state including `progression.overflow`.
2. **Other login-boundary normalizations**: roster main-character prepend
   (`1002`), auto-started root side task (`9006`), runtime default achievement
   rows, legacy `character_levels` fallback for `1006`, empty-gem team
   normalization and unique-item runtime-default fields are captured in the
   report diff. They are runtime load/commit behavior, not import loss.
3. **Enrollment ticket bumps account `state_rev`** (`1 -> 3` for
   `synth_alpha`) while leaving gameplay content unchanged; the backup is taken
   after enrollment so it includes active status/credential state, and
   pre-login gameplay content is explicitly verified equal to imported state.
4. **Sample coverage**: only a deterministic 5-account sample of the 879
   eligible isolated accounts was imported; the protected 5 accounts and 4
   unowned records were excluded and verified excluded from selection.
5. **Disposable artifacts**: `tinsley_g4_rehearsal` is intentionally left in
   place for inspection; scratch restore databases are dropped and verified
   absent. The backup dump is outside evidence because it contains the
   argon2id credential hash. No commit, push or deployment was performed.

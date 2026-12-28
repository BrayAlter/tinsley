# Account snapshot v2 and PostgreSQL backup/recovery foundation

Status: G2 persistence-foundation work on `feature/phase-iii-persistence`.
This is a local development foundation, not a production recovery plan. No
scheduling, retention, off-host copies, WAL archiving or measured RPO/RTO
exist yet (see [Limitations](#limitations-and-provisional-rpo-rto)).

## Two separate things

| Concern | Tool | Unit of recovery | Storage |
| --- | --- | --- | --- |
| Account save files (JSON) | `tools/snapshots/snapshot_v2.py` | one account's known save files | snapshot directory (manifest + content-addressed payloads) |
| Full PostgreSQL database | `tools/db/backup_restore.py` | whole database (schema + data + migration ledger) | `pg_dump --format=custom` file + TOC + meta JSON |

Account snapshots are **not** a database backup, and a database backup is
**not** an account snapshot. Protected checkpoints/evidence under
`data/checkpoints/` are neither: they are never read, written or validated by
either tool. Existing `tools/capture/checkpoint_manager.py` (v1) is unchanged.

## Account snapshot v2 (`tools/snapshots/snapshot_v2.py`)

### Layout

```
<snapshot_dir>/
  manifest.json          # written LAST, atomically; single source of truth
  payloads/
    <sha256>.json        # content-addressed payload bytes (one per unique sha)
```

Two original files with identical bytes share one payload file; the manifest
keeps the mapping to original filenames. No other file or directory is
allowed at the snapshot root or under `payloads/`.

### Manifest fields (`snapshot_version` = 2, `schema_version` = 2)

* `format`: `tinsley-account-snapshot`
* `name`: safe snapshot name (`[A-Za-z0-9][A-Za-z0-9_.-]{0,95}`, no `..`,
  no leading dot)
* `account`: `{ "account_id": <explicit identity, e.g. UUID>, "legacy_key":
  <v1 filename key> }` - `account_id` is required on `create`; it is the
  stable identity going forward while `legacy_key` drives the current v1
  filename convention (`<family>_<legacy_key>.json`)
* `kind`: `manual` | `auto` | `natural_progression` | `synthetic_fixture`
* `source`, `provenance_note`
* `created_at_ms` (epoch ms, positive int) and derived `created_at_utc`
  (must equal the derivation; mismatch refuses)
* `protected`: boolean (union of protected name/account rule and `--protected`)
* `consistency`: `scope=single_account`, `mode=offline_quiescent`,
  `multi_file_atomic=false`, `manifest_written_last_atomically=true`, and the
  boundary text (validated exactly)
* `tool`: `{ "name": "snapshot_v2", "version": "2.0.0" }`
* `source_revision`: `{ "git_commit": 40-hex|null, "git_branch": str|null,
  "git_dirty": bool|null }` captured from the repository at `create` time
  (`--source-revision none` writes explicit nulls, used by deterministic tests)
* `payloads`: list of `{ "name", "payload": "payloads/<sha256>.json",
  "sha256", "size" }`, sorted by original filename, no duplicate names,
  exact lowercase hex SHA-256 and exact byte size
* `totals`: `{ "file_count", "total_bytes" }`, must equal the payload list
* `payload_digest`: SHA-256 over ordered `name\0sha256\0size\n` tuples

Manifest serialization is deterministic: sorted keys, 2-space indent, ASCII,
LF, trailing newline (`manifest_bytes()`), so identical inputs and
`--created-at-ms` produce byte-identical snapshots.

### Consistency boundary

A v2 snapshot covers exactly **one account** and is taken
**offline/quiescent**: stop writers (or otherwise guarantee the account is not
mutating) before `create`. Multi-file capture is **not atomic** - files are
read sequentially, so capturing a mutating account can mix states. A pending
finalize journal (`txn_<account>_finalize.json`) refuses `create` and
`restore` unless `--allow-pending` is passed. The manifest is written last and
atomically (temp file + `os.replace`); a crash before commit leaves payloads
without a manifest, which validation refuses.

### What is captured

Only exact known per-account save families (same selector as v1
`checkpoint_manager.py`): `<family>_<account>.json` and `.json.bak` for
`prog, progress, mail, ach, collect, interact, npc_interact, guide, world,
events, newbie, acttask, unlock_read, story_letters, affinity_quest, wallet,
chars`, plus `progress_<account>_{chars,team,mails}.json(.bak)`.

Excluded by default: hidden/dot files, `.tmp`, `.pre_*` artifacts, `txn_*`
journals, other accounts' files, unknown suffixes, subdirectories and
symlinked account files (symlink refuses `create`). `create` refuses an
account with no known files and refuses any captured file that is not strict
JSON (UTF-8, no duplicate keys, no NaN/Infinity). Source files are only read;
`create` never modifies the source data directory.

### Protection

Protected naming rule (identical to v1): name contains `pre_blueprint`,
`tester5` or `protected`, or contains `tester1`..`tester4` as an
alphanumeric-delimited token; or `--protected` was passed. `protected: true`
forces the flag in the manifest. `restore` FROM a protected snapshot or INTO
a protected account is refused unless `--allow-protected` is given. Reconcile
and inspect never mutate anything, so they do not require the override.

### Fail-closed validation (`validate`)

Refuses, with no silent defaults:

* missing / unreadable / non-regular / symlinked / oversized manifest, or
  manifest that is not a JSON object
* invalid JSON, duplicate JSON keys, non-finite constants, non-UTF-8
* wrong `format`, `snapshot_version` != 2, `schema_version` != 2, booleans
  where integers are required
* missing or unexpected keys at every level (manifest, account, consistency,
  tool, source_revision, payload entries, totals)
* unsafe names, `..`, path separators, leading dots, absolute paths, payload
  paths other than `payloads/<sha256>.json`, payload names that are not known
  account files for `legacy_key`, duplicate payload entry names
* sha256 not 64 lowercase hex, negative/string/boolean sizes, payload path not
  matching sha256
* wrong totals or `payload_digest`, mismatched `created_at_utc`
* missing `payloads/`, missing payload files, unlisted/extra payload files or
  directories under `payloads/`, unexpected entries at the snapshot root,
  symlinks
* payload size mismatch, payload SHA-256 mismatch, payload not strict JSON
  (checked even when the manifest was rewritten to match tampered bytes)

### Commands

```bash
# Capture (offline/quiescent; destination must not exist; manifest last)
python tools/snapshots/snapshot_v2.py create \
  --data-dir data --snapshots-dir data/snapshots_v2 \
  --account itestexample --account-id 11111111-2222-4333-8444-555555555555 \
  --name itestexample_20261228 --kind manual --source manual_capture

python tools/snapshots/snapshot_v2.py validate data/snapshots_v2/itestexample_20261228
python tools/snapshots/snapshot_v2.py inspect  data/snapshots_v2/itestexample_20261228 --json

python tools/snapshots/snapshot_v2.py restore \
  --snapshot data/snapshots_v2/itestexample_20261228 --data-dir data [--dry-run]

python tools/snapshots/snapshot_v2.py reconcile \
  --snapshot data/snapshots_v2/itestexample_20261228 --data-dir data [--json]

python tools/snapshots/snapshot_v2.py selftest
```

`restore` validates the whole snapshot first, refuses symlinked/pending
targets, copies any pre-existing target files into
`<data_dir>/.pre_snapshot_v2_restore_<utcstamp>_<pid>_<n>/` (with
`rollback_manifest.json`), writes each target atomically, verifies size +
SHA-256 + JSON parse on read-back, confirms the snapshot directory is
unchanged, and on **any** write or verification failure reverts every touched
target to its pre-restore bytes (or removes files it created), verifying the
rollback. The rollback directory is kept as evidence. `--to-account <key>`
remaps filenames to another account key; files not in the snapshot are left
alone (and reported by `reconcile`). `--fail-after-write N` is a test-only
failpoint used by the rollback tests.

Exit codes: 0 success/valid/in-sync; 1 error or invalid snapshot; 2 drift
(reconcile) or refused protected/pending operation.

### Verified for snapshot v2

* `python tools/snapshots/snapshot_v2.py selftest` -> `snapshot_v2 selftest PASS`
* `python tools/snapshots/test_snapshot_v2.py` -> 50 tests OK, all in temp
  dirs: manifest completeness/exclusions, deterministic output, dedup,
  protection rules, v1 selector parity, tampered/missing/extra/symlinked
  payloads, wrong size/hash, invalid JSON payload, invalid/duplicate-key
  manifest, path traversal, all field mutations, rollback on partial write
  failure and on post-write verification failure, protected/pending refusals,
  to-account remap, dry run, reconcile clean/drift/extra/missing, source
  immutability, CLI exit codes and selftest.
* Real `data/` and `data/checkpoints/` were not read or modified by these
  tests or by the selftest.

## PostgreSQL logical backup and restore drill (`tools/db/backup_restore.py`)

### Prerequisites

* Portable PG 17.12 binaries at
  `$HOME/tinsley-dev/postgresql/pgsql/bin` (override with `--pg-bin`
  or `TINSLEY_PG_BIN`).
* Secrets JSON outside the repo (`$HOME/tinsley-dev/secrets/dev-secrets.json`),
  containing `roles.{superuser,migrator,server,blueprint,backup}`,
  `database`, `host`, `port`. Passwords are passed only via the child
  process `PGPASSWORD` environment, are redacted from any captured
  stderr/report, and never appear in argv, meta or reports.
* `tinsley_backup` is created `NOINHERIT`, so its `pg_read_all_data`
  membership is not automatic. Backup sessions explicitly activate it with
  `PGOPTIONS='-c role=pg_read_all_data'` (set by the tool for the backup
  role only); this is what makes `pg_dump` and inventory queries work as the
  read-only backup role. Superuser/migrator sessions do not get that option.

### Commands

```bash
export PG_BIN=$HOME/tinsley-dev/postgresql/pgsql/bin
export SECRETS=$HOME/tinsley-dev/secrets/dev-secrets.json

# Dry run first (prints commands; touches nothing; no passwords)
python tools/db/backup_restore.py backup --secrets-file "$SECRETS" \
  --backup-dir $HOME/tinsley-dev/backups/<label> --pg-bin "$PG_BIN" --dry-run

# Verified custom-format backup (never overwrites existing outputs)
python tools/db/backup_restore.py backup --secrets-file "$SECRETS" \
  --backup-dir $HOME/tinsley-dev/backups/<label> --pg-bin "$PG_BIN" --label manual

# Local verification: meta schema, size, SHA-256, TOC count (no DB contact)
python tools/db/backup_restore.py verify \
  --backup-file <file.pgdump> --meta <file.meta.json> --pg-bin "$PG_BIN"

# Restore drill into a NEW scratch database, verify against source, drop scratch
python tools/db/backup_restore.py restore-drill --secrets-file "$SECRETS" \
  --backup-file <file.pgdump> --meta <file.meta.json> \
  --scratch-db tinsley_g2_restore_<timestamp> --pg-bin "$PG_BIN" \
  --report-dir <backup-dir>
```

`backup` writes `<db>_<utcstamp>[_label].pgdump`, `.toc.txt` and
`.meta.json` (meta last, atomically). `meta` records dump SHA-256 and exact
size, TOC object count, pg_dump version, source db/port, role name, and the
read-only source inventory at backup time (tables with exact `COUNT(*)`,
indexes, constraints, sequences, views, matviews, functions, and the SQLx
`_sqlx_migrations` ledger if present). On any failure partial outputs are
removed.

`restore-drill` policy and steps:

1. Load secrets, parse meta strictly (duplicate keys refused), validate meta
   schema, verify dump filename/size/SHA-256 and `pg_restore --list` TOC count
   - all **before** any database-side action.
2. Scratch name must match `^tinsley_g2_restore_[a-z0-9_]{1,40}$`, must not be
   `tinsley_dev`/`postgres`/`template0`/`template1`, must differ from
   `source_db`. Default: `tinsley_g2_restore_<UTCstamp>`.
3. Refuse if the scratch database already exists (never overwrite).
4. `CREATE DATABASE <scratch> OWNER tinsley_migrator ENCODING 'UTF8' TEMPLATE template0`
   as superuser.
5. `pg_restore --exit-on-error --single-transaction` into the scratch DB.
6. Read-only inventory of the live source and of the scratch DB; compare
   tables, exact row counts, schema object counts, and migration ledger.
7. Write `<scratch>_restore_drill.json` (evidence: hashes, timings, both
   inventories, diffs, status).
8. Drop the scratch DB and verify it is absent; a failed drill is still
   cleaned up unless `--keep-on-failure` is passed (then the report says
   `scratch_dropped=false`).

The source database is only read (`psql` SELECTs and `pg_dump`). The tool
never issues DDL/DML against it, and the scratch policy makes `tinsley_dev`
impossible as a restore target.

### Dry-run tests (no live DB)

`python tools/db/test_backup_restore.py` -> 24 tests OK using a fake runner
for `psql`/`pg_dump`/`pg_restore`: secrets validation and redaction, dry-run
plans without secrets/writes, backup success/overwrite refusal/partial
cleanup/redaction, TOC/empty-dump refusal, verify tampering (size, SHA-256,
TOC count, filename, meta schema mutations), scratch name policy,
restore-drill success command sequence, existing-scratch refusal, tampered
dump refusal before any DB call, row/table/ledger mismatch detection,
pg_restore failure redaction and cleanup, keep-on-failure, inventory/ledger
parsing, CLI exit codes, and confirming `PGOPTIONS='-c role=pg_read_all_data'`
is only applied to backup-role sessions.

### Live drill evidence (2026-12-28, local dev cluster 127.0.0.1:55432, PG 17.12)

At drill time `tinsley_dev` contained **0 user tables** (the other workstream
had not yet applied `0001_schema.sql`..`0003_grants.sql`), so the primary
drill used a dedicated scratch fixture source database rather than touching
protected data. Both runs used real `pg_dump`/`pg_restore`/`psql` against the
running dev cluster.

**A. Fixture source drill (tables + rows + migration ledger)**

* Source (scratch): `tinsley_g2_fixture_20261228_193701` - created for the
  drill as superuser, owned by `tinsley_migrator`, `CONNECT` granted to
  `tinsley_backup`; tables `public.g2_fixture_items` (5 rows) and
  `public._sqlx_migrations` (2 rows, fixture ledger), 2 indexes, 2
  constraints.
* Backup: `tools/db/backup_restore.py backup --source-db tinsley_g2_fixture_20261228_193701 --label fixture`
  run as `tinsley_backup` (with the `pg_read_all_data` session role),
  PostgreSQL 17.12 custom format, compress 9.
  Output in `$HOME/tinsley-dev/backups/g2-drill-20261228_193701/`:
  `tinsley_g2_fixture_20261228_193701_20261228T113701Z_fixture.pgdump`
  (3412 bytes, SHA-256
  `8463e62ca421dfc6d06ba16880c3b411a8719beb392cc9a131239a5be47d81fc`,
  TOC objects 6), `.toc.txt`, `.meta.json`. `verify` -> VERIFIED.
* Restore drill into NEW `tinsley_g2_restore_20261228_193701`:
  status PASS, created=true, dropped=true, exists_after=false,
  restore 48 ms (tiny fixture - not a performance claim),
  tables 2/2, total rows 7/7 (`public.g2_fixture_items` 5,
  `public._sqlx_migrations` 2), indexes/constraints/ledger equal, diffs `[]`.
  Report:
  `$HOME/tinsley-dev/backups/g2-drill-20261228_193701/tinsley_g2_restore_20261228_193701_restore_drill.json`.
* Report and meta contain none of the role passwords (checked in-script);
  backup role permissions needed the `NOINHERIT` workaround described above
  (the first attempt failed with `permission denied for table` and left no
  partial backup).
* Cleanup: fixture source DB and scratch restore DB both dropped; only
  `tinsley_dev` plus a pre-existing `tinsley_g2_scratch` (not created by this
  work) remain.

**B. `tinsley_dev` as-is drill (empty schema)**

* Backup `tinsley_dev` -> `$HOME/tinsley-dev/backups/g2-drill-tinsley_dev-20261228T113717Z/`
  (`tinsley_dev_20261228T113717Z_dev.pgdump`, 1470 bytes, SHA-256
  `979cb0d4a5106fcc89316668fb2980e988f8c8924b6f004abf5bca1e15110011`,
  1 TOC object = public schema ACL), `verify` -> VERIFIED.
* Restore drill into `tinsley_g2_restore_20261228_193717_dev`: status PASS,
  0/0 tables, 0/0 rows, inventory match, scratch dropped (exists_after=false).
* This proves the real development database path works end to end.

**C. `tinsley_dev` post-migration drill (schema version 3, real tables)**

* After the G2 migrations were applied, `tinsley_dev` was backed up to
  `$HOME/tinsley-dev/backups/g2-live-20261228/` and restored into a new
  `tinsley_g2_restore_20261228_1151` scratch database using the same tool.
* Result: status PASS; 35 tables restored and compared (34 schema tables plus
  `public._sqlx_migrations`), 4 views, 4 sequences, 258 TOC objects; every
  table row count and the migration ledger matched the source with
  `verification_diffs: []`; scratch database dropped. The source database was
  never modified. This is a development fixture/dev-database drill, not a
  production RPO/RTO measurement.

## Limitations and provisional RPO/RTO

* **Snapshot consistency**: single account only, offline/quiescent only;
  multi-file capture is not atomic and there is no cross-file transaction.
  Live-session writes during `create` can produce a mixed snapshot; the
  manifest digest proves integrity of what was captured, not consistency of
  a mutating writer.
* **Snapshot identity**: `account_id` is recorded and validated but current
  save filenames are still the v1 `<family>_<legacy_key>` convention;
  `--to-account` remaps legacy keys. File layouts keyed directly by account
  UUID are future work.
* **Snapshot restore scope**: restores only files listed in the snapshot;
  extra account files in the target are preserved and surfaced by
  `reconcile`. Rollback directories are kept under the data dir and are
  ignored by the selector; there is no automatic garbage collection.
* **No v1 migration**: existing v1 checkpoints are not read or converted by
  this tool; `tools/capture/checkpoint_manager.py` is untouched.
* **Backup drill compares to the live source at drill time**, not to the
  backup-time inventory: if the source changes between `backup` and
  `restore-drill`, the drill fails on the diff (the backup-time inventory is
  kept in `meta.source_inventory_at_backup` for comparison). Run drills on a
  quiescent source or against the backup-time inventory in a future
  improvement.
* **No production DR features yet**: no scheduling/cron, retention/rotation,
  encryption at rest, off-host replication, WAL archiving / PITR, or
  automated verification history. Backups live on the same host under
  `$HOME/tinsley-dev/backups/` (outside the repo); losing the host
  loses both database and backups.
* **RPO/RTO are provisional, not production claims**: with manual backups
  only, RPO equals the time since the last manual dump (unbounded; no
  schedule). RTO is unmeasured beyond the 48 ms tiny-fixture and empty-DB
  drills; no target is committed. Future drills must measure wall-clock
  restore time on representative data before any RPO/RTO figure is stated.
* **Passwords**: never printed or stored in repo/reports; they remain in the
  local secrets JSON on disk, protected only by OS file permissions.
* **No commit**: these files are uncommitted working-tree additions on
  `feature/phase-iii-persistence`; `tools/db/provision_dev.py` was not edited.

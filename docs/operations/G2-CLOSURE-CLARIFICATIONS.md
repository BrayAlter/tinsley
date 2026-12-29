# G2 Closure Clarifications

Status: G2 accepted baseline clarifications, prepared alongside G3 work.
G2 baseline commit: `47c5ad7237b7ea75719f723782be942f6cf40d84`.

## 1. Table count reconciliation: 34 schema tables versus 35 backup tables

Verified against the live development database before G3 migration 0004:

- 34 tables owned by the application schemas:
  `game` 13, `access` 4, `admin` 11, `ops` 6.
- `public._sqlx_migrations`: 1 SQLx migration metadata table.
- The backup/restore inventory counts all tables visible to `tinsley_backup`,
  so it reported 35 = 34 schema tables + 1 migration metadata table. It also
  counted 4 views and 4 sequences; `_sqlx_migrations` is not gameplay state
  and no application-domain data is stored in it.
- At G3 closure the live isolated database is schema version 5 (migrations
  `0001`..`0005`) with 43 application tables (`game` 23, `access` 4,
  `admin` 12, `ops` 4) plus `public._sqlx_migrations` migration metadata.
  Migration `0004` added the nine G3 relational tables and migration `0005`
  only added read-only server SELECT grants on admin policy tables (no new
  tables). The backup/restore inventory remains authoritative for the actual
  live count.

## 2. Database integration tests: executed versus skipped

The Rust test harness counts a test as passed even when its body returns early
with a `SKIP:` message. To distinguish executed database tests from
environment-gated skips, the integration helpers print the skip reason only
when captured output is shown and skip bodies return immediately.

G2 baseline evidence:

- `cargo test --workspace` with `TINSLEY_TEST_MIGRATOR_URL`,
  `TINSLEY_TEST_SERVER_URL` and `TINSLEY_TEST_BLUEPRINT_URL` set: 462 passed,
  0 failed. Database-backed tests executed real PostgreSQL work:
  `tinsley-store` accounts 9 tests in about 5.7 s, schema/roles 4 tests in
  about 1.0 s, sessions 5 tests in about 4.2 s; server account API router
  test executed against the real database; total `SKIP:` lines with
  `--nocapture` at G2 closure run: 0.
- `cargo test --workspace` without database environment: 462 passed,
  0 failed, but the database-backed tests returned early with `SKIP:` markers
  and elapsed 0.00 s (they do not prove database execution).
- The workspace/harness totals are therefore not treated as database proof
  without the environment-enabled run. G3 verification records both counts
  explicitly and keeps environment-gated tests clearly labelled.

## 3. Replay-wait failure provenance

- First full isolated G1 Alpha sweep (`f94c48a`, pinned binaries, dataset set
  `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`)
  ran while four agents, a release build and test suites shared CPU load. It
  produced 805 passed, 45 not drivable, 58 not eligible, 2 failed (tasks 11001
  and 11002 with `missing 10304` replay-wait errors).
- A quiet smoke rerun of exactly those two tasks with the same pinned
  binaries passed both.
- A quiet full rerun with the same pinned binaries, source data and dataset
  digest produced 807 passed, 45 not drivable, 58 not eligible, 0 failed.
- Evidence retained outside the repository:
  `$HOME/tinsley-dev/g2-evidence/alpha-g1-sweep-result.json` (first run),
  `smoke-11001-11002-a.json`, and `alpha-g1-sweep-result-2.json` (quiet run).
  No task status or baseline was reclassified; both runs are preserved.

## 4. Session fencing at actual mutation boundaries

G2 established the lease/revision fence in `tinsley-store`
(`verify_session`, `fence_session_and_bump_revision`, `login_with_password`,
takeover/reject, stale-session tests) and the gateway verified the session
before processing authenticated app commands. G3 requires enforcement inside
the same PostgreSQL transaction that writes gameplay state, not only in a
separate lease check.

G3 verification evidence:

- `tinsley-store` migration `0004` (gameplay state) raises the schema to
  version 4 and migration `0005` (server read-only SELECT on the active
  Blueprint reward-policy and economy configuration tables) raises it to 5.
  `tinsley-db migrate` applied 5 once, a second run was a no-op
  (`already_current:true`, `applied_versions:[]`), and health reported
  `schema_version:5`, `ok:true`, PostgreSQL 17.12.
- Store live-database tests in `crates/tinsley-store/tests/g3_state.rs`
  include stale, superseded, expired and inactive session commit rejections
  with unchanged state/revision, concurrent commits from two sessions where the
  loser receives a fencing conflict without lost updates, injected transaction
  failure leaving zero partial table/document changes, idempotent operation
  replay and hash conflict, and real lease commit/load round trips.
- Server test
  `gateway::g3_redirection_tests::real_db_session_commit_reload_mail_welcome_and_superseded_rejection`
  initializes a real DB session/lease, commits gameplay/helper/mail state via
  `g3::commit_boundary`, reloads from PostgreSQL after takeover, and confirms
  the superseded lease is rejected without changes.
- Gateway DB mode calls `commit_account_state` inside the command handler before
  any success frame is emitted; on commit error it sends no success frame,
  releases the lease and closes the connection. Live DB-mode smoke (probe-battle
  protocol flow, restart/reconnect) committed revisions 0 -> 8 -> 9 with zero
  account save files written; a live-socket forced stale-session mutation was
  not separately injected and is covered at the real transaction boundary by the
  store/server tests above.

## 5. Quarantine and protected-hold inventory (sanitized)

Identifiers below are placeholders for short SHA-256 prefixes of the legacy
account key. Actual prefixes, account names, role ids and file contents are
not reproduced here.
These items remain quarantined or protected; no deletion, repair,
reinterpretation, migration or credential generation is authorized without
explicit owner approval.

### Five protected-hold accounts

| Sanitized id | Legacy files | Source families | Existing marker | Recommendation |
|---|---:|---|---|---|
| P-01 `<protected-hash-prefix-P01>` | 11 | ach, events, guide, mail, newbie, prog, progress, progress_chars, progress_team, wallet, world | yes | Keep protected hold; operator review before any future migration and enrollment ticket |
| P-02 `<protected-hash-prefix-P02>` | 12 | P-01 families plus unlock_read | yes | Keep protected hold; operator review before any future migration and enrollment ticket |
| P-03 `<protected-hash-prefix-P03>` | 13 | P-02 families plus collect, interact (minus wallet) | yes | Keep protected hold; operator review before any future migration and enrollment ticket |
| P-04 `<protected-hash-prefix-P04>` | 15 | ach, affinity_quest, collect, events, guide, interact, mail, newbie, prog, progress, progress_chars, progress_team, story_letters, unlock_read, world | yes | Keep protected hold; operator review before any future migration and enrollment ticket |
| P-05 `<protected-hash-prefix-P05>` | 15 | Same family set as P-04 | yes | Keep protected hold; operator review before any future migration and enrollment ticket |

Common classification reasons: unified protected naming rule, existing
account marker, non-synthetic legacy owner cohort, candidate status
`protected_hold`, `eligible_for_import: false`, credential state `none`,
`requires_operator_enrollment_ticket: true`. Backups exist for all five.
None has been imported, rewritten or assigned a credential.

### Four blocking unowned records

| Sanitized id | Source file | Family | Classification reason | Recommendation |
|---|---|---|---|---|
| U-01 | `ach_.json` | ach | empty account token; unowned record; blocking | Keep quarantined; owner confirms whether it belongs to an account or is an orphan before any disposition |
| U-02 | `newbie_.json` | newbie | empty account token; unowned record; blocking | Keep quarantined; owner confirms owner/orphan disposition |
| U-03 | `prog_.json` | prog | empty account token; unowned record; blocking | Keep quarantined; owner confirms owner/orphan disposition |
| U-04 | `progress.json` | progress | empty account token; unowned record; blocking | Keep quarantined; owner confirms owner/orphan disposition |

These four files remain byte-for-byte intact in the repository data
directory. They are excluded from synthetic and protected candidate import
plans; `--strict` remains intentionally nonzero until owner disposition.

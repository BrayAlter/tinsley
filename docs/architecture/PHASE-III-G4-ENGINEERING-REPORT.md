# Phase III G4 Engineering Report

Status: G4 automated database parity and verification complete; manual owner
real-client acceptance remains pending. Local milestone only: no public
deployment, production migration/cutover, push, merge, protected save migration
or service restart.

- Branch: `feature/phase-iii-persistence`
- G3 accepted baseline: `d4ea50575cbe9c3aed10eee82afc3805c3bb49f0` / `ba1a4064cd6f9768581faa12caa8d07b3e67bf7e`
- G4 implementation commit: `65aef3fd4f3aff34e588bad0b94babf89c91be06`
- Verification report commit: recorded in git log (this file)
- Schema: PostgreSQL 17.12 isolated development instance, schema version 5
- Evidence root: `$HOME/tinsley-dev/g4-evidence`

## 1. Audit and corrections

Independent source audit: `docs/architecture/PHASE-III-G4-AUDIT.md`.
Implemented P0/P1 corrections: read-only/no-op commands compare against the
last committed envelope and skip rewrites/revision bumps; commit and heartbeat
failure paths release the owned DB lease before closing; UDP world updates no
longer touch state outside a G3 session and are drained into the next session
commit with post-commit frames; store preserves `account_mail` timestamps and
only increments `doc_rev` for changed documents; debug `tinsley-tools` runs on
a fixed 32 MiB worker stack. Remaining documented limitations: no wire
operation-key idempotency (retried non-idempotent shop purchase double-applies),
admin mail live push is login-only, policy/economy config loads at session
start.

## 2. Full database-mode quest sweep

Final clean run `$HOME/tinsley-dev/g4-evidence/sweep/full-2` (release binaries
server `07f0eea5...`, tools `da736dcc...`, db `b8c6d7dc...`; dataset digest
`fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`):

- **910 total, 807 passed, 45 not_drivable, 58 not_eligible, 0 failed.**
- Task-by-task comparison against `alpha-g1-sweep-result-2.json`:
  `identical=True`, `status_mismatches=0`, `field_mismatches=0`, including
  progression, rewards and successor fields.
- Earlier attempt `full-1` had 5 `missing 10304` timing failures (`10001`,
  `11003`, `11004`, `11005`, `31002`), all passed as isolated task retries; the
  run aborted only because another build replaced `tinsley-tools.exe` mid-run.
  Both attempts and retries are preserved; no classification was changed.
- Tooling: `tools/capture/run_isolated_quest_sweep.py`,
  `quest_progression_framework.py`, `g4_db_mode.py`; tests: 29 new DB helper
  tests + 41 existing sweep tests + 3 Rust tools tests.

## 3. Gameplay-domain parity

`docs/architecture/PHASE-III-G4-GAMEPLAY-PARITY.md`.
13/13 live DB-mode domain flows passed on dedicated `tinsley_g4_parity` with
reconciled replies and persisted PostgreSQL rows/documents: inventory/currency,
character acquisition/progression, Welcome delivery/claim, mail pagination/
read/single/claim-all, quest rewards/successor, achievements, gacha/store,
equipment/Epiphanies, Psyche/constellation, team/Reactor Catalysts, Vitality,
world/collection, affinity/story letters. Evidence: 139 files under
`$HOME/tinsley-dev/g4-evidence/parity`, secret scan clean. Documented gap:
`admin.mail_recipients.delivered_at` remains NULL for admin mail though claim
state persists correctly.

## 4. Actual migration rehearsal

`docs/operations/G4-MIGRATION-REHEARSAL.md`. Disposable
`tinsley_g4_rehearsal` recreated cleanly; 7 accounts imported (2 synthetic + 5
isolated sample; protected holds and unowned records excluded), 7/7 reconciled
across 9 domain groups; all 7 content-hash idempotency checks returned the same
revision with no duplicate writes; injected-trigger failure left zero partial
changes; enrollment ticket flow created zero credentials until operator redeem
with no default password; backup/restore before login matched exact imported
state (44 tables, 359 rows); restart persistence stable. Documented security/
data defect: first server login boundary commit drops unknown
`progression.overflow` fields (`side_extension` lost; `progression.overflow`
removed, 6 docs changed, state_rev 3->4); runtime State unknown-field
preservation is required before migrating accounts with unknown legacy fields.
Migration tests: 53 passed (36 existing + 17 new).

## 5. Live concurrency and crash verification

`docs/operations/G4-LIVE-CONCURRENCY.md`. **9/9 tests, 15 matrix rows, 75
checks, 0 failed** on both current debug (`ba72c929`) and freshly rebuilt
release binaries (83.6 s), evidence under `$HOME/tinsley-dev/g4-evidence/live`:
takeover/reject sessions, forced stale mutation rejection at mutation boundary,
concurrent claim races (one winner), concurrent shop spend (one winner),
trigger-injected transaction failure with full rollback and lease release,
kill before/after commit, commit-success followed by client connection loss,
restart/reload recovery. Confirmed defect: shop-buy retry after response loss
double-applies (wallet 98800->97600, bag 1->2, purchase count 2) because no
operation key is sent on the protocol; claims/mail retries are naturally
idempotent. Hard kill leaves lease active until takeover/expiry.

## 6. Blueprint database-mode parity

`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` and
`docs/operations/BLUEPRINT-DATABASE-MODE.md`. Added DB health endpoint, merged
audit read model, overview DB stats, Sparrow Post DB options/preview/send/list,
player dossier mail/welcome blocks, archive snapshot status, fail-closed quest
inspector, capabilities and UI representation (`DatabaseAccounts.tsx`, health
card, DB notices, rebuilt dist). Authorization/fail-closed tests added.
Final `cargo test -p tinsley-blueprint` **114 passed, 0 failed** both without
and with DB env; frontend `tsc --noEmit && vite build` passed. Remaining gaps:
gameplay/inventory/character read views, `game.account_snapshots`, roster and
access invite/policy read views need a migrator forward migration; Blueprint
remains fail-closed for them; Welcome drafts process-local, live mail push
requires relog, character-acquisition mail attachments refused.

## 7. Real-client acceptance environment

`docs/operations/G4-REAL-CLIENT-TESTING.md`; `tools/realclient/**` with 35
unit tests. `prepare_g4_realclient.py --prepare` reported **29/29 checks PASS,
ready_for_client_launch=true**: isolated stage, dedicated `tinsley_g4_client`
DB schema 5, `operator_only`, active Welcome template, disposable accounts,
DB-mode gate auth-smoke (accepted result 0, wrong-password refusal 1805),
Welcome delivery/session lease probe, `/server_info` recorder port advertised,
log secret scan clean. Safe start/status/preflight/snapshot/diff/stop/analyze
paths exercised; Blueprint DB-mode start/status/stop added. Stage currently uses
debug binaries; rebuild release from the committed tree and re-run `--prepare`
before final owner sign-off. Owner manual gameplay checklist remains the only
manual acceptance dependency; automated G4 readiness is complete subject to
re-release and known defects.

## 8. Combined verification and integrity

- Rust workspace with DB env after G4 fixes: **498 passed, 0 failed**
  (Blueprint 114, policy 12, server 325, store 44, tools 3); Blueprint no-env
  114 passed.
- Python: capture G4 DB helpers 29, isolated sweep 41, migration 53,
  realclient 35, old checkpoint suite 36, snapshots 50, db backup/restore 24.
- Full DB sweep 807/45/58/0, identical baseline; gameplay parity 13/13; live
  concurrency 9/9; migration rehearsal 7/7.
- Integrity: protected saves 2,135 (0 missing/0 changed), durable evidence
  1,734 (0 bad), deployment binary pins intact, git fsck 0, no Tinsley
  processes left running; protected deployment `7779935` untouched; no secrets
  in repository or evidence.

## 9. Remaining defects and limitations

1. No wire operation-key idempotency for non-repeatable commands; retry after
   response loss can double-apply shop purchases (claims are naturally
   idempotent).
2. Legacy unknown `progression.overflow` fields are dropped on first server
   login commit due runtime State deserialization; do not migrate accounts with
   unknown fields until fixed.
3. Admin mail recipient `delivered_at` not updated; admin mail live push is
   login-only; policy/economy reload requires relog.
4. Blueprint gameplay/snapshot/access read views remain unavailable/fail-closed
   pending a migrator forward migration.
5. Real-client environment uses debug binaries until release is rebuilt from
   the committed tree; owner manual checklist/evidence pending.
6. Same-account live races are serialized by the session lease (pre-command
   fence); hard kill leaves lease row active until takeover/expiry; proto3
   successful result fields may be omitted on the wire (decoded as 0).

## 10. Acceptance gate

Automated G4 deliverables and evidence are complete. G4 is NOT declared fully
complete while owner manual real-client testing is pending. Stop at the G4
acceptance gate; do not advance to G5 or push/deploy without owner authorization.

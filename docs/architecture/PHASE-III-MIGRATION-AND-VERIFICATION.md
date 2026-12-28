# Phase III migration and verification

Status: Phase III-A planning deliverable. No migration, database install, regression run,
save modification, service restart or push is included.

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`, accepted source tree
`0771f1d1cb78bc445339fc9c91ebaea271e1e058`. Historical mapping: accepted implementation
`8a7bf93` -> `cb86fa49b35c161b0aa53820e2fb37bc5e1a9cf4`; closure `94cfa45` ->
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`; handover docs `b038605` ->
`1e0cbcbbb1aa1f57ced9f7f15891603c14dbb10f`.

Labels: `[Verified]` source/document or read-only corpus fact at baseline; `[Proposal]`
recommended plan; `[Assumption]` planning condition; `[Unresolved]` owner/engineering
decision.

## 1. Scope, evidence and cautions

`[Verified]` Accepted baseline: 378 workspace tests passed, 0 failed, 0 ignored in debug and
release at closure (Blueprint 72, policy 12, server 294, tools 0); protected player-save
baseline 2,135 entries; 910-task isolated sweep 807 passed / 45 not drivable / 58 not
eligible / 0 failed; audit 648 natural / 159 fixture-assisted / 103 evidence-blocked / 0
unverified; acceptance artifacts and protected deployment `7779935` preserved. See
`docs/blueprint/PHASE-II-CLOSURE.md`, `docs/blueprint/VERIFICATION.md`.

`[Verified]` Read-only corpus measurements at baseline (top level of `data/`, which contains
QA/fixture accounts, not a production player-save corpus):

| Measure | Value |
|---|---:|
| Files directly under `data/` | 4,157 |
| Top-level `*.json` | 2,135 |
| Top-level `*.json.bak` | 1,801 |
| `.tmp` leftovers | 0 |
| JSON matching save-family patterns | 2,092 (including 4 empty-token files) |
| Distinct non-empty account tokens | 884 |
| Accounts with `prog_*` | 86 |
| Accounts with `progress_*` but no `prog_*` | 25 |
| Accounts across two or more tracked families | 564 |
| Accounts with `mail_*` but no `prog_` or `progress_` | 120 |
| Account tokens outside `[A-Za-z0-9_-]` | 0 |
| Account tokens longer than 20 chars | 0 |
| Sanitiser collisions among corpus tokens | 0 |
| JSON files failing strict parse | 0 |

`[Unresolved]` The protected baseline of 2,135 entries equals the count of all top-level
`data/*.json` files including authored datasets and non-save files; it is not a pure save
count. The migration manifest must define its own save-corpus allowlist and not reuse the
"2,135 protected player saves" label without clarifying membership. Authored datasets
(`tasks.json`, `gameplay.json`, `progression.json`, `items.json`, `drops.json`,
`gacha_rules.json`, manifests, keys, captures/logs/checkpoints) are not migration inputs.

No performance claim is made here: the 100 to 500 CCU range is a design target, not a
measured capacity; the only recorded latency figures predate Phase II and are explicitly
unverified at current HEAD (`PHASE-III-HANDOVER.md:359-365`).

## 2. Legacy format inventory and migration requirements

`[Verified]` Format facts come from the save structs/loaders cited in
`PHASE-III-HANDOVER.md:725-784` and the format audit read at baseline.

| Family / artifact | Schema or markers | Bad-data behavior today | Migration requirement |
|---|---|---|---|
| `prog_<account>.json` (`progression::State`) | No schema version; every field `#[serde(default)]`; markers `migrated` (<2 triggers conversion), `recovered_creation_reward`, `tutorial_gacha_reconciled`; ~50 fields including wallet map, chars map, motives/equipment maps and id counters, claims, activity/gacha/store/world/side maps | Parse failure -> `None` -> `load_or_migrate` creates defaults and can overwrite, replacing good `.bak` with corrupt copy | Preserve all fields in typed columns or versioned JSON overflow; preserve markers and id floors/counters; apply legacy bag transform and tutorial-gacha reconciliation explicitly with golden vectors/event log; quarantine on inconsistency; never drop unknown fields |
| `progress_<account>.json` (`progress::Progress`) | No schema; `task`/`items` default; other fields required (`role_id`, gender, names, named, map_id); bag as list of `(item_id,count)` | Parse failure -> `None` -> "fresh role", overwritten on next save | Preserve identity/gender/names/map/task/items order; quarantine missing required fields; do not silently default corrupt file |
| `progress_<account>_chars.json` | JSON array of character ids | Plain write/parse defaults | Import ordered roster; enforce unique char per account; reconcile with `State.chars`; report mismatches, do not auto-guess |
| `progress_<account>_team.json` | Team members/active slot/gem slots | Plain write/parse defaults; two instance-id conventions observed (17-digit legacy and canonical owned instance id) | Preserve exact instance id convention per file (8 of 18 use 17-digit form; loader only normalizes `inst <= u32::MAX`); do not "fix" silently; verify protocol-owned id equivalence |
| `mail_<account>.json` | No schema; `claimed`, `deleted`, `delivered`, `read` vectors; old files may lack `read` | Parse failure defaults empty -> makes every mail unclaimed | Import rows with flags/timestamps; preserve legacy fallback from `progress_<account>_mails.json` when claimed empty; quarantine corrupt; never empty-default in DB mode |
| `txn_<account>_finalize.json` | Version 1 entries with drops `before` counts and successors | Fixed temp, no fsync; login-time recovery | Resolve on source copy with current server logic under single owner, or quarantine; never import with pending journal; no journal in DB mode |
| `ach_<account>.json` | Completed/claimed/groups/progress/finish times; no schema | Plain write, parse failure default | Import completed/claimed sets/rows; preserve group and finish-time data; no default on corrupt |
| `collect`, `interact`, `npc_interact` | Domain JSON objects | Plain write, parse default | Import as versioned documents or typed rows; preserve unknown fields |
| `guide`, `world`, `events`, `newbie`, `acttask`, `unlock_read` | Domain JSON; events stores login day counters | Plain write, parse default | Import as documents/rows with `doc_schema`; preserve day counters and read ids; no default on corrupt |
| `story_letters`, `affinity_quest` | Schema 1 | Fixed temp + rename; unknown schema loads empty | Import schema-1 rows/documents; unknown schema quarantine/fail closed |
| `wallet_<account>.json`, `chars_<account>.json` | Legacy single-value/per-character arrays, read only when new state is created | Read once during state creation | Import as provenance/legacy source if `prog_` absent; otherwise preserve read-only archive; do not double-apply |
| `blueprint/mail.json` + `mail_deliveries.json` | Schema 1 or 2 (schema 2 recipient snapshot, ids >=1000) | Schema mismatch rejects whole file/empty mailbox; two files written separately | Run schema 1->2 logic on copy; import batches, mail messages, recipient snapshots, history; reconcile by batch id; preserve ids/expiry |
| `blueprint/welcome_mail.json` + `welcome_deliveries.json` | Schema 1; active revision; immutable delivery snapshot | Unknown/corrupt ledger loads empty -> all accounts may get second Welcome Mail | Import template revisions/active pointer; import ledger rows by legacy key -> imported `account_id` in same account step; corrupt ledger blocks whole cutover |
| `blueprint/reward_policy.json`, economy files, admins/audit | Versioned/schema 1; audit JSONL | Parse defaults/empty; audit ids derived at startup | Import versions/active pointer; admins/hash/roles; audit lines in order with source hash; preserve unknown roles/conflicts as quarantine/report |
| Checkpoint manifests/files | Version 1 files + `SHA256SUMS.txt`; Blueprint and Python writers differ | Restore gap fixed by P0 work; two protection rules | Index legacy v1 checkpoints read-only after hashing; new v2 snapshots from DB; do not modify legacy checkpoints |
| Authored datasets/assets | None | Read-only startup validation | Not imported; stay files loaded at startup |

`[Verified]` Legacy variants observed in the corpus: every parsed `prog_*` had `migrated=2`;
one `progress_*` lacked `items`; all `mail_*` lacked `read`; 13 of 60 `ach_*` lacked
`claimed_groups`/`finish_time`; 8 team files used 17-digit instance ids; 4 empty-token files
(`prog_.json`, `progress.json`, `ach_.json`, `newbie_.json`) contain real progress and must
be quarantined as unowned, never mapped to a loginable account.

## 3. Migration strategy

### 3.1 Principles

`[Proposal]`

- **P1 Non-destructive:** source files opened read-only; migration reads an immutable,
  checksummed copy (independent copies, link count 1); legacy directory stays unchanged for
  the whole Alpha; no rename, `.bak` consumption or delete.
- **P2 Single writer:** stop game server, Blueprint, recorder and tools during inventory,
  snapshot and cutover; use single-owner data-directory lock once available. Until that gate
  exists, require a closed stage and manual procedure; treat shared-stage migration as unsafe.
- **P3 Deterministic:** same source bytes + tool version => same rows and digests; no wall
  clock/random ids in persisted content; stable natural keys so reruns find same rows.
- **P4 Idempotent and fail-closed:** each account one transaction; repeated run inserts
  nothing and yields identical digests; conflicting existing row with different source hash
  errors/quarantines account, never overwrites.
- **P5 Lossless or quarantined:** every record maps completely or quarantines raw bytes; no
  silent field drop; preserve unknown fields in overflow.
- **P6 No silent defaults:** parse failure quarantines; defaults only where current loader
  applies them to a well-formed document missing an optional field.
- **P7 No gameplay logic in SQL:** login-path transforms implemented once in a versioned
  normalizer with golden vectors/event log or explicit data migration inside transaction.
- **P8 Reversible by construction:** frozen legacy corpus is rollback artefact until first
  accepted post-cutover write.

### 3.2 Stages

| Stage | Action | Exit/gate |
|---|---|---|
| M0 Inventory | Stop writers; inventory manifest per file (path/size/mtime/SHA-256/family/account token/parse status/markers/excluded reason); corpus identity digest | Reproducible digest; `.bak`/`.tmp`/unowned/pending counts recorded |
| M1 Immutable copy | Independent copy to migration source area; verify every SHA-256; mark read-only | Source digest equals manifest |
| M2 Parse/classify | Per-family parser/normalizer v1; canonical JSON encoding; classification `ok`, `ok_legacy_variant`, `normalized`, `quarantine`; parse report | Zero unexplained records; blocking quarantines dispositioned |
| M3 Dry run | Plan row counts, field coverage, aggregate projections, anomaly/quarantine lists against disposable DB/rollback-only transaction | Owner signs disposition table; no blocking quarantine unapproved |
| M4 Rehearsal load | Load full corpus into fresh DB; run R1-R14; boot server on isolated loopback, smoke synthetic accounts; teardown; source digest unchanged | All reconciliation passes; smoke passes |
| M5 Rehearsal rollback | On copy: file mode baseline, import, DB mode smoke, revert to file mode, verify digest and login | Path A rollback exact |
| M6 Apply (closed stage) | Re-run M0/M2 to confirm digest; load per account in deterministic order with bounded workers; per-account transaction commits/rolls back alone | R1-R14 pass; quarantine zero for blocking classes |
| M7 Post-cutover verification | Start DB mode; run preflight checks, synthetic smoke (login/mail/claim/quest/achievement/relog/Welcome); verify legacy directory byte-identical; package evidence | Acceptance gate G7 |
| M8 Retention | Legacy directory remains read-only; decommission only after owner retention period and verified DB backup restore | Owner decision; never in Alpha window |

### 3.3 Idempotency mechanics

`[Proposal]` Tables (`ops.migration_runs`, `ops.legacy_import_log`, `ops.migration_quarantine`)
record run id, mode (`dry_run|rehearsal|apply`), tool/normalizer versions, manifest digest,
per-account/per-domain source hashes, outcomes, event log, raw quarantine bytes and
disposition. Per account:

1. `pg_advisory_xact_lock` on account key to serialize workers.
2. Insert rows with `ON CONFLICT (natural key) DO NOTHING`.
3. Select rows back, recompute canonical record hash, compare to intended hash; mismatch
   rolls back and records quarantine `conflict_existing_row`.
4. Insert import log rows; commit.
5. Rerun with same source: zero writes, identical digests; crash mid-account: nothing
   partially committed; changed source hash -> `stale_manifest` until new dry run/sign-off.

### 3.4 Reconciliation and validation

| ID | Check | Failure action |
|---|---|---|
| R1 | Corpus coverage: every manifest save file is ok/legacy/normalized/quarantine with class/disposition; sum equals manifest | Block cutover |
| R2 | Per-domain row counts equal M3 plan | Block |
| R3 | Field-level equality: reverse-project every non-quarantined record to legacy shape, canonicalise and compare SHA-256 to source (or expected post-normalizer record) | Block |
| R4 | Aggregate conservation: wallet sums by money type, bag counts by item id, roster/mail/achievement/unlock/story-letter set sizes | Block |
| R5 | Uniqueness: duplicate natural keys scan returns 0 | Block |
| R6 | Referential inventory: roster without `State.chars`, team member not in roster, missing main character, progress without prog, side file without progress match approved anomaly plan | Block only if differs from plan |
| R7 | Account union: every file family resolves to `accounts` row (including shell accounts); count equals plan | Block |
| R8 | Quarantine accounting: every quarantine has raw hash/class/disposition; blocking class without disposition blocks | Block |
| R9 | Sampling: 100% quarantined + deterministic sample (at least 50 accounts) reverse-projected byte for byte | Block |
| R10 | Rerun: second full load zero inserts/updates, identical digests | Block |
| R11 | Parallelism: 2-worker and 4-worker loads identical digests, no unhandled deadlock/serialization | Block |
| R12 | Markers/schema/legacy tags equal M2 classification per account | Block |
| R13 | No legacy mutation: source digest equals M0 at every stage end | Block |
| R14 | Ordering: bag/roster/mail list/team order in reverse projection equals source order or approved canonical order | Block |

### 3.5 Quarantine taxonomy and corrupt records

Fail-closed classes `[Proposal]`: `invalid_json`, `wrong_top_level_type`,
`missing_required_field`, `unsupported_schema`, `numeric_domain` (negative/overflow/non-integer),
`duplicate_key_in_document` (do not sum/dedupe silently), `unowned_record` (empty account
token), `unnormalizable_account` (path separators, `..`, control chars, reserved names,
over-length), `account_alias_collision`, `pending_finalize_journal`, `orphan_side_file`
(shell account with `has_character_save=false` and report), `unknown_document_keys` (preserve
in overflow, not quarantine), `legacy_variant` (accept with tag), `bak_only` (never auto-load;
candidate recovery requiring owner approval). Owner disposition required for every blocking
class; never load unowned/duplicate-key records silently.

### 3.6 Cutover and rollback

`[Proposal]` Cutover window: stop recorder/Blueprint/gateway; confirm ports free; freeze and
digest legacy directory; ensure DB-backup restore into scratch passed R1-R13; start DB-mode
server with legacy path read-only; run synthetic smoke (login, mail list/claim, task
accept/finish, achievement claim, relog, Welcome for one new synthetic account); compare reply
shapes to file-mode replay; open only closed cohort after smoke passes.

Rollback:

- **Path A (no accepted post-cutover write):** stop DB-mode server, revert mode flag, confirm
  legacy digest unchanged, start file-mode server, smoke. Exact, no loss.
- **Path B (any accepted post-cutover write):** stop; reverse-export changed accounts to a
  fresh output directory (never over frozen legacy); verify reverse exporter output loads in
  file-mode binary and passes reverse reconciliation; label lossy for state exported cannot
  represent. For Alpha closed stages, preferred action is reset to frozen corpus and treat
  window as test data. Reverse export requirement for Alpha versus public deployment is
  `[Unresolved]`; proposal requires only Path A for Alpha.

Rehearsals: **H1** full corpus default; **H2** full + synthetic scaled corpus (10,000 accounts
plus 500 hot accounts with large state, `lt_` prefix for synthetic); **H3** fault rehearsal
(corrupt JSON, numeric overflow, duplicate item, unowned file, pending journal, kill loader
mid-run; rerun converges). Record tool hash, normalizer version, manifest digest, DB version/
settings, hardware, timing, R1-R14 results and reviewer.

## 4. Performance workloads and acceptance criteria

### 4.1 Status and definitions

`[Proposal]` Tiers 25 / 100 / 250 / 500 CCU are proposed workloads, not verified capacity.
Report every result with tier, profile, binary/commit, dataset lock, DB version/settings,
hardware; loopback single-workstation measurements are not a public capacity claim. No
performance improvement may be claimed without measured before/after under same workload.
`[Assumption]` 25/100/250/500 are the tiers of interest; owner has not said whether 500 is
required for Alpha.

- **CCU:** accounts with established gateway session, login complete, heartbeating.
- **Virtual player:** one load-driver worker owning one account with deterministic seeded op
  schedule and expected-outcome log.
- **Profile P1 (Alpha representative):** 70% light reads/status (map, red points, mail list,
  bag view), 20% world movement/location sync, 8% quest/task progression, 2% reward-bearing
  claims/purchases; think time uniform 5-30s per player; 5% sessions reconnect every 10 min;
  one new account per 100 logins for Welcome path; 50% warm accounts with large state near
  78 KB `prog_`, 50% cold first-login accounts.

Op mix per player-minute (to be calibrated from a real capture trace): login sync 0.1, mail
list 0.5, mail read 0.2, mail claim single 0.05/claim-all 0.02, quest accept/step/finish 0.4,
quest server reward 0.1, bag read/item use 0.5, store/gacha 0.05, achievement claim 0.02,
world UDP sync 2.0; total about 3.9 ops/player-minute, about 1.0 persistence-bearing.

Derived steady-state rates (arithmetic, not measurement):

| Tier CCU | Total ops/s | Persistence-bearing ops/s | Sessions/10 min churn |
|---:|---:|---:|---:|
| 25 | 1.6 | 0.42 | 0.13 |
| 100 | 6.6 | 1.67 | 0.5 |
| 250 | 16.4 | 4.17 | 1.25 |
| 500 | 32.8 | 8.33 | 2.5 |

`[Proposal]` At these rates workload is latency-tail and contention sensitive, not uniform
throughput bound; load driver must model bursts of at least 25% of tier acting within one
second. A tier is "met" only if whole scenario passes; partial passes reported as measured
limit (e.g. "250 met, 500 not met; highest passing tier 250"), never "up to 500".

### 4.2 Scenarios

| ID | Scenario | Tiers | Duration | Purpose |
|---|---|---|---:|---|
| W0 | Functional baseline | 1 | 10 min | validate harness, expected-state simulator, instruments |
| W1 | Steady state calibration | 25 | 30 min | first calibration/thresholds |
| W2 | Steady state | 100 | 60 min | Alpha cohort size |
| W3 | Steady state | 250 | 60 min | growth tier |
| W4 | Steady state | 500 | 60 min | design target |
| W5 | Soak | 500 | 4 h | leaks, WAL/pool/memory/fd stability |
| W6 | Login storm | 25/100/250/500 | 10 min | all login within 60s; first-load/entitlement/mail merge |
| W7 | Reward contention | 100/250/500 | 30 min | 50% claim same broadcast mail + single claims; claim serialization/exactly-once |
| W8 | Crash under load | 100/500 | 20 min | terminate server at steady state, restart; lost writes/duplicate grants/recovery time |
| W9 | Cold migration cohort | 100/500 | 30 min | all accounts first login against migrated state |
| W10 | Dependency failure | 100 | 20 min | DB restart/connection exhaustion mid-run; fail closed/degrade, never corrupt |

### 4.3 Provisional acceptance thresholds

Every row must hold at tier for tier to be met. Thresholds are provisional, calibrated at
W0/W1 and recorded before W2; may be adjusted once with reason recorded; not relaxed after a
failure without explicit owner decision recorded.

| Area | Metric | Provisional threshold |
|---|---|---:|
| Availability | Crashes/panics/aborted processes | 0 |
| Availability | Request error/timeout rate | <= 0.1%, 0 undocumented protocol errors |
| Login | Success (excluding negative tests) | 100% |
| Login | Client-observed complete | p95 <= 2.0 s, p99 <= 4.0 s |
| Read ops | Latency | p95 <= 25 ms, p99 <= 80 ms |
| Write ops | Persistence-bearing latency | p95 <= 150 ms, p99 <= 400 ms |
| Durability | Acknowledged writes lost after kill/restart (W8) | 0 |
| Exactly once | Duplicate/lost grants or claims | 0 |
| Isolation | Cross-account leakage | 0 |
| Database | Pool acquisition timeouts | 0 |
| Database | Unhandled deadlock/serialization failures | 0 |
| Database | Commit latency | p95 <= 50 ms |
| Database | Longest lock wait | <= 1 s |
| Database | Sequential scans on tables >10,000 rows in top statements | 0 |
| Database | WAL growth/hour steady state | calibrated at W1, stable within 20% W2-W5 |
| Memory | RSS after warmup | stable within 10% over soak |
| Recovery | Restart to accepting logins after kill | <= 60 s |
| Recovery | Post-crash state | equals one serial order of acknowledged ops |

Expected-state simulator `[Proposal]`: load driver computes per-account final wallet/bag/
roster/mail/achievement state implied by acknowledged op log using authored tables; final DB
state must equal it. Measurement: proposed load driver reusing isolated-stage construction
and replay framing; record op timing JSONL/read-only status endpoint; warmup 5 min excluded;
3 repeats per tier; report median + spread; record hardware, DB settings,
`synchronous_commit=on`, fsync, pool size, disk placement. Fault scenarios use real process
terminate where possible.

Bottleneck hypotheses to measure, not findings: whole-document `State` rewrite scaling with
history; global mail mutex serializing all accounts; synchronous fsync on worker threads;
per-account serialization; connection pool/round-trip; first-load normalization burst.

## 5. Verification strategy and gates

### 5.1 Baseline preservation

- **V1** 378 workspace tests protected; counts: Blueprint 72 (lib 9, auth_security 9,
  corrections_api 2, data_api 9, final_polish 4, mail_recipient_snapshot 13, ops_api 6,
  refinements_api 7, selector_and_sets 10, semantic_metadata 3), policy 12, server 294,
  tools 0. No existing test deleted, ignored, renamed away or weakened; per-binary counts may
  only grow.
- **V2** 910-task sweep and provenance protected: result `9cfdfc88...`, provenance
  `6acc2827...`, audit JSON `27c70b51...`, audit markdown `a627bb39...`, accepted server
  `6d97f4f6...`, tools `1bbe1182...`, dataset set `fa83ee9a...`; every candidate persistence
  binary swept in both modes with pinned hashes and must reproduce 807/45/58/0 and audit
  648/159/103/0; changed classification is a stop and root cause, never a rebaseline.
- **V3** Sweep runner stages only allowlisted authored datasets; DB-backed sweep needs explicit
  storage mode and per-shard database provisioning through environment variables, not staged
  files; file mode remains default until parity proven.
- **V4** Protected artifacts stay: tag `pre-blueprint-verified-7779935`,
  `target/verified-pre-blueprint/`, preserved checkpoints, protected names (`tester1` to
  `tester4`, names containing `pre_blueprint`, `tester5`, `protected`), gitignored acceptance
  archives.
- **V5** Protected top-level `data/*.json` count check remains before/after rehearsals; the
  exact membership of the 2,135 baseline is `[Unresolved]` and the migration manifest defines
  its own corpus identity.

### 5.2 Test layers

| Layer | Scope | When | Gate |
|---|---|---|---|
| Unit/golden | normalizer per family, canonical encoder, idempotency keys, parser classes, auth/crypto | every change | G1/G2 |
| Property/corpus | round-trip full corpus copy, duplicate/overflow, unknown fields | parser/encoder changes | G2 |
| Migration integration | full load into disposable DB, R1-R14, rerun, 2/4 workers | loader/schema changes | G2 |
| Concurrency | C1-C12 | storage/transaction changes | G3 |
| Crash injection | K1-K12 | storage/transaction changes; before cutover | G3 |
| Security | S1-S11 | account/SQL/auth/config changes; before non-local deployment | G5 |
| Protocol compatibility | P1-P9 including replay parity and full sweep | every server binary candidate | G4 |
| Recovery/backup | BK1-BK10 drills | before cutover and backup config changes | G5/G7 |
| Performance | W0-W10 | before capacity claims/tier increase | G6 |
| Migration rehearsal | H1-H3 | before apply | G2/G7 |

### 5.3 Concurrency tests (C)

C1 two connections same account claim same mail: one grant, consistent claimed state; C2
item use + task finalize concurrent: final state one serial order, no mixed bag/state; C3 50
accounts claim-all concurrently: no unhandled serialization failure, exactly once, no lock
held across client round-trip; C4 mail claim + Welcome ledger failure after claim before
grant: neither or both; C5 concurrent achievement claim: one grant; C6 login while session
live: chosen reject/takeover policy; C7 finalize vs commit interleaving: structurally
impossible; C8 Blueprint Dev edit while gateway live: refused or routed through single
writer; C9 concurrent Welcome entitlement for new account: one delivery; existing
`entitlement_is_once_per_account_even_concurrently` stays green; C10 pool exhaustion bounded
wait/retry, no partial commit/panic; C11 1,000 random multi-account op sequences no deadlock/
duplicate side effect; C12 two server processes against one DB/data dir rejected before write.

### 5.4 Crash-injection tests (K)

K1 terminate after begin before first write; K2 after claim ledger before reward inside
transaction: neither persists; K3 after commit before reply: client retry idempotent, no
duplicate; K4 terminate at five statement boundaries inside account transaction: old or new
state only; K5 terminate during startup/recovery: next start completes; K6 old mail-state/
reward boundary: now one transaction; K7 connection drop mid-transaction: fail/retry same
outcome; K8 disk/fsync error: error returned, no acknowledged loss; K9 DB restart steady
load: bounded retry/fail, consistent state; K10 kill loader mid-account/mid-run: rerun
converges; K11 kill file-mode server mid-commit in rehearsal: existing guarantees unchanged;
K12 power-loss style kill server+DB: committed state survives WAL setting, no corruption.

### 5.5 Security tests (S)

S1 canonical account-name rule rejects traversal/control/reserved/overlong and round-trips
through every family sanitiser; S2 every SQL statement parameterized; injection tokens cannot
alter SQL; S3 unauthenticated peer cannot read/claim another account; S4 DB role separation
tests (migrator/server/Blueprint/backup); S5 secrets only env/restricted file, redaction
test; S6 destructive/migration commands require explicit token, no HTTP endpoint runs
migration/restore; S7 parser/request bounds; S8 no raw save/credential/SQL internals in
client errors/logs; S9 importer accepts only manifest files, verifies SHA-256/path traversal;
S10 Blueprint cannot bypass gate/write player data; S11 PostgreSQL loopback/private, TLS if
cross-host, Blueprint loopback HTTP for Alpha, public gateway separately gated.

### 5.6 Protocol compatibility tests (P) and recovery (BK)

- **P1** replay parity file vs DB mode on deterministic accounts; zero command-id/body diffs
  except run timestamps. **P2** full 910-task sweep both modes identical classification/audit.
  **P3** mail protocol: paged 20600 positive empty page, full 20601 count=-1, repeat claim
  20604 result 0 no frames, claim-all newly claimed ids, 20612 pushes. **P4** handshake/10031-
  10032/preflight untouched. **P5** client version/dataset set unchanged. **P6** deterministic
  ordering for bag/roster/team/mail/achievement/unlock lists. **P7** id floors/counters
  (motive >= 8e18, equipment >= 9e18, admin mail >= 1000, Welcome >= 900000001, collect >=
  1e9, permanent mail expiry 4102444800). **P8** no new client-visible commands/error codes/GM
  surface.
- **BK1** backup configuration with documented RPO/RTO (provisional RPO <=5 min, RTO <=30 min
  measured, not asserted); **BK2** restore drill before shared-stage cutover; **BK3** data
  checksums and corruption detection; **BK4** fail-closed startup when DB unreachable;
  **BK5** invalid/contradictory storage config fails startup; **BK6** migration idempotent
  against restored snapshot; **BK7** legacy dir read-only enforcement; **BK8**
  `synchronous_commit=on` and zero acknowledged loss under terminate; **BK9** ephemeral
  sessions cleared/expired after restart; **BK10** PITR restore semantics documented.

### 5.7 Migration tests (M-01 to M-13)

M-01 golden vectors per family (synthetic/sanitised fixtures only); M-02 full corpus dry run
counts/quarantine/digest stable; M-03 round-trip DB->canonical JSON equals source or expected
normalized record; M-04 rerun zero writes/identical digests; M-05 failure converges; M-06
duplicate-key quarantines, no summing; M-07 unowned empty-token quarantines, no account
created; M-08 unknown fields preserved in overflow; M-09 legacy variants accepted with tags
(wallet/chars without prog, mail without read, ach missing groups, team 17-digit ids, schema
2 story letters quarantine); M-10 rollback Path A digest equality and file-mode smoke;
M-11 scale synthetic 10,000 accounts + 500 hot accounts, report load duration/timing; M-12
2/4 workers identical digests/no deadlock; M-13 corrupt Welcome ledger blocks run, corrupt
mail reported.

## 6. Gates and sequencing

Use the same gate IDs as `PHASE-III-IMPLEMENTATION-PLAN.md`:

| Gate | Migration/verification exit criteria |
|---|---|
| G0 Plan accepted | Inventory manifest reproducible; corpus definition/quarantine taxonomy approved; owner decisions recorded; 500-CCU Alpha requirement confirmed |
| G1 Safety fixes | P0 archive/protection/selector/path/recorder/name fixes pass; 378 tests still green; protected artifacts unchanged |
| G2 Schema/import | Target schema and importer pass dry run/rehearsal R1-R14; M-01..M-13 (except DB-later) green; zero unexplained records |
| G3 Transactional correctness | C1-C12 and K1-K12 pass on migrated domains; frame-order golden tests match; recovery/backup subset passes |
| G4 Dual-mode parity | Both modes pass workspace suite (>=378 passed, 0 failed, 0 ignored) and full 910-task sweep identical (807/45/58/0; audit 648/159/103/0); replay diffs 0 |
| G5 Security/operations | S1-S11 and BK1-BK10 pass; role denial tests; restore drill; fail-closed startup |
| G6 Performance statement | W0-W2 met; W3/W4 measured and met or recorded as measured limits; thresholds calibrated/recorded; results packaged |
| G7 Cutover readiness | H1-H3 complete; rollback Path A rehearsed/digest equal; owner decision recorded; public exposure requires auth+transport review |

Work packages/dependencies mirror implementation plan: F-01 inventory, F-02 parser/normalizer
golden vectors (depends on account name rule), F-03 quarantine taxonomy/disposition, F-04
load driver/workload P1, F-05 timing instrumentation (depends storage boundary), F-06
reconciliation R1-R14 (depends schema), F-07 migration runner (depends schema/transaction
API/ownership gate), F-08 reverse exporter/rollback, F-09 mode switch/dual-mode harness, F-10
DB-mode sweep runner, F-11/12 crash/concurrency/security/recovery suites, F-13 rehearsals,
F-14 performance W0-W10, F-15 cutover runbook.

### 6.1 Sequence against 31 December 2026 Alpha

`[Proposal]` Today is 28 December 2026; Alpha target is 31 December 2026. A verified public
PostgreSQL cutover is not credible in this window:

| Period | Realistic work | Gate |
|---|---|---|
| 28-29 Dec | P0 safety fixes (restore verify, protection, selector, path resolver, recorder redaction, name rule); inventory F-01, parser skeleton F-02, taxonomy, load driver start; schema draft | G0/G1 partial |
| 29-30 Dec | Schema review, store crate skeleton, golden vectors, reconciliation queries, importer on disposable DB; auth/session design decisions | G2 partial only |
| 30-31 Dec | Dry run/rehearsal only if database available; otherwise plan evidence only; Alpha runs file backend | G2 not credible for full DB |
| After Alpha | Dual-mode 378 tests + 910 sweep parity, crash/concurrency/security, restore drill, W0-W4, H1-H3, cutover | G3-G7 |

`[Proposal]` Alpha on 31 Dec ships the existing verified file backend on a restricted local or
closed stage with P0 safety fixes and any verified auth/ownership protections; database path
stays behind explicit mode flag and gated. If owner requires database-backed Alpha, only a
closed stage with no migrated production data, no public exposure, and limited G1/G2 subset/
G3 crash subset is defensible; this is not recommended. Never reorder parity, durability,
performance and cutover to fit a date.

## 7. Risks and unresolved items

| ID | Item | Classification | Mitigation / decision |
|---|---|---|---|
| RF1 | 2,135 baseline is top-level `data/*.json`, not pure saves | Unresolved | Define migration corpus allowlist and report separately; do not mislabel |
| RF2 | Legacy files mutate on login (`migrate`, tutorial-gacha reconcile) | Verified | Migration runs on checksummed copy only; normalizer events recorded |
| RF3 | Team legacy 17-digit instance ids | Verified | Preserve per-file convention; test loader/protocol equivalence; no silent repair |
| RF4 | Unowned/empty-token records contain real progress | Verified | Quarantine `unowned_record`; never assign/create loginable account |
| RF5 | Corrupt Welcome ledger/empty loader duplicates Welcome Mail | Risk | Corrupt ledger blocks cutover; import ledger by account key; unique DB index |
| RF6 | Account name alias collisions | Risk | Canonical rule before import; quarantine collisions; owner disposition |
| RF7 | No single-owner gate during migration window | Risk | Closed stage and manual freeze until ownership gate; P2 procedure |
| RF8 | Crash/rollback after first DB write | Risk | Path A exact only before first accepted write; Path B lossy, backup restore |
| RF9 | No current latency/perf baseline | Unresolved | Measure W0/W1 before thresholds; no performance claims without before/after |
| RF10 | 31 Dec deadline vs public cutover | Risk | Restricted/closed file-backend Alpha; DB path gated; no integrity shortcuts |
| RF11 | Blueprint read/write migration compatibility | Risk | Shared views/commands, no game write grants, contract parity tests |
| RF12 | Unknown fields/forward compatibility | Risk | Preserve overflow; version `doc_schema`; fail closed on unknown schema |

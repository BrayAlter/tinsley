# Phase III implementation plan

Status: Phase III-A planning deliverable. No implementation is authorized by this document.
Do not create schemas, install PostgreSQL, migrate saves, modify accepted gameplay, restart
services or push changes until the owner approves the architecture and a separate
implementation directive.

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`, accepted source tree
`0771f1d1cb78bc445339fc9c91ebaea271e1e058`. Historical mapping: accepted `8a7bf93` ->
`cb86fa49b35c161b0aa53820e2fb37bc5e1a9cf4`; closure `94cfa45` ->
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`; docs `b038605` ->
`1e0cbcbbb1aa1f57ced9f7f15891603c14dbb10f`.

Labels: `[Verified]` read from baseline; `[Proposal]` recommended plan; `[Assumption]`
planning condition; `[Unresolved]` owner/engineering decision.

## 1. Planning premises

`[Verified]` Accepted Phase II baseline:

- 378 workspace tests passed in debug and release (Blueprint 72, policy 12, server 294,
  tools 0) at closure; protected player-save baseline 2,135 entries; protected deployment
  tag `pre-blueprint-verified-7779935` / binary `7779935`.
- Full 910-task isolated quest sweep: 807 passed, 45 not drivable, 58 not eligible, 0
  failed; audit 648 natural, 159 fixture-assisted, 103 evidence-blocked, 0 unverified. The
  sweep is protocol-level verification, not real-client verification.
- Accepted Blueprint UI and behavior, mail pagination and idempotent repeat-claim fix
  (`8a7bf93`/sanitized `cb86fa49`), Welcome Mail ledger, reward policy, canonical catalog and
  protected save/evidence archives are preserved.

`[Verified]` Owner product direction and priority from the Phase III directive:

- Modular monolith in Rust/Tokio, PostgreSQL/SQLx, shared domain/persistence where
  appropriate, independent game server and Blueprint processes, server-local accounts,
  extensible registration/authentication APIs, Local/Private/Public deployment modes.
- No microservices, Kubernetes, Redis or distributed infrastructure without a demonstrated
  requirement.
- Design target 100 to 500 concurrent players per server; not a verified capacity claim.
- P0: account security, data integrity, transactional correctness, session ownership and
  gameplay-blocking issues.
- P1: database integration, migration, Blueprint compatibility and operational reliability.
- P2: maintainability improvements and non-blocking enhancements.
- Alpha target is 31 December 2026; do not trade data integrity or authentication security
  for that date. If public safety cannot be reached, define the requirements for a restricted
  local or closed Alpha instead.

## 2. Workstream dependency map

```
P0 safety fixes (no DB) ---------------------------+
  archive verify/protection/selectors/path/audit    |
  account-name rule + recorder redaction             |
  baseline freeze + replay reference                 |
                                                     v
Schema v1 + tinsley-store + importer design ---> migration tooling/reconciliation
         |                                              |
         v                                              v
Account/auth/registration/Welcome --------+      migration dry-run/H1-H3
         |                                |             |
         v                                v             v
Session ownership + writer gate -----> transactional gameplay domains ---> Blueprint DB integration
         |                                |                              |
         +----------------+---------------+------------------------------+
                          v
                 dual-mode parity gates (378 tests + 910 sweep + replay)
                          v
                 crash/concurrency/security/performance gates
                          v
                 cutover runbook / Alpha decision / public deployment gate
```

Parallelization opportunities `[Proposal]`:

- **Can proceed immediately without PostgreSQL:** baseline freeze/replay capture; document
  and code-level safety fixes in Blueprint archive/protection/selectors; account-name rule
  decision/implementation scaffolding; recorder redaction test; storage seam W1/write
  inventory W2; inventory manifest generator and parser/normalizer skeleton; load-driver
  skeleton; checkpoint/integrity tooling; read-only audit validation.
- **Can proceed in parallel once schema API is drafted:** `tinsley-store` crate/schema,
  account/auth credential design, Blueprint read-view mapping, migration parser/reconciler.
- **Must be serialized or coordinated:** `gateway.rs` arm extraction (W7) vs session
  ownership/writer-gate touch the same state; `progression_net::commit` replacement vs
  inventory/character transactions; Blueprint game-state edits vs server admin command
  surface; account normalization vs file-path migration and entitlement import.
- **Do not parallelize writes to the same files/modules without a single owner:** server
  `gateway.rs`/`progression.rs` refactors, migration runner, and Blueprint storage adapter.

## 3. Decisions required before implementation authorization

These are approval-gate decisions, not implementation work:

1. `[Unresolved]` Account identity: adopt opaque `account_id` UUIDv7 (recommended) or
   `bigint` identity; adopt username normal form and reserved names.
2. `[Unresolved]` Second-login policy: takeover default (recommended) versus reject with
   explicit client result; client result-code experiment needed.
3. `[Unresolved]` Local deployment packaging: bundled/managed PostgreSQL or documented
   external service; minimum supported PostgreSQL version and connection settings.
4. `[Unresolved]` Blueprint-to-server admin command boundary: loopback service-authenticated
   endpoint on the game server (recommended, needs ADR) versus separate admin CLI/binary.
5. `[Unresolved]` Server admin audit ownership: shared append-only audit table/function or
   separate server command audit projected to Blueprint; Blueprint audit read role
   (`admin` code versus `gm` security doc).
6. `[Unresolved]` Checkpoint snapshot v2 storage: normalized snapshot tables, JSONB payload,
   or exported manifest files; restoration command ownership.
7. `[Unresolved]` Alpha scope and date: file backend restricted/closed Alpha (recommended)
   versus database-backed closed Alpha with no migrated production data; public Alpha
   requires authentication, transport review, crash/load evidence and restore drill.
8. `[Unresolved]` Whether legacy `.bak` files are included in migration manifest archive
   only; how the 2,135 entry baseline is defined (it equals top-level `data/*.json`, not a
   pure save count).
9. `[Unresolved]` Whether reverse export from database to legacy files is required for
   Alpha or only for public cutover; rollback Path B is lossy after first accepted write.

## 4. Work packages

IDs align with the audit workstreams. Each package lists dependencies, priority and exit
criteria. No package is implemented now.

### 4.1 P0 safety packages that do not require PostgreSQL

| ID | Work | Depends | Priority | Exit criteria |
|---|---|---|---|---|
| P0-01 | Freeze behavioral baseline: workspace tests, named replay capture with `tinsley-tools replay` + `compare_replay.py`, binary SHA-256, golden frame-order captures for mail claim/repeat/claim-all, store, gacha, finalize, achievement, level reward | none | P0 | Reference artifacts stored with hashes; diff harness green before/after each refactor |
| P0-02 | Blueprint archive restore verification: verify manifest, `SHA256SUMS.txt`, per-file SHA-256 before any write; refuse empty source account; no partial write on verification failure | none | P0 | Corrupt-checkpoint restore test leaves target bytes/rows unchanged |
| P0-03 | Unified checkpoint protection predicate shared by Rust and Python; OR of name rule and manifest flag; manifest always writes `protected`; canonical account identity for protection | P0-02 design | P0 | Union truth-table test includes `tester1..4`, `pre_blueprint`, `tester5`, `protected`; manifest false cannot clear |
| P0-04 | Fix checkpoint selection collisions (`bob` vs `qa_bob`, `ann` vs `ann_extra`), exclude dot-temp files, align Blueprint and Python file set | account naming decision | P0 | Selection fixture tests; create/clone/restore capture only target account files |
| P0-05 | Blueprint create refuses pending `txn_*_finalize.json`, validates JSON before snapshot, records gateway status in audit; single path resolver so `bp_dir == data_dir/blueprint` or explicit database-mode config | none | P0 | Refusal tests; config test; acceptance_env updated only in implementation phase |
| P0-06 | Recorder redaction: field 2 of `CS_Account_Login` must never be written to captures/logs; test raw capture bytes contain no password | none | P0 | Redaction test passes; existing captures policy documented |
| P0-07 | Account-name safe rejection in gateway/Blueprint/server file writers; decide canonical normalization; reject empty/unsafe/overlong/path traversal before any account creation | decision 1 | P0 | Parser/normalizer tests; no new path aliases; existing conforming accounts map unchanged |
| P0-08 | Audit role documentation alignment and path-root doc fixes; no runtime behavior change | none | P1 | Docs match handler enforcement; review approved |

`[Proposal]` P0-01 to P0-06 are small, independent of the database and protect live data
during the whole migration window. P0-07 depends on the account decision and should land
before any import.

### 4.2 Foundation packages

| ID | Work | Depends | Priority | Exit criteria |
|---|---|---|---|---|
| C1 | `tinsley-store` crate skeleton: migrations directory, `AccountId`/`Revision` types, `StoreError`, pool config, startup schema check, role grants design | decision 1/3 | P1 | Crate compiles without depending on server/Blueprint internals; schema check fails closed; unit tests for error mapping |
| C2 | Schema v1 migration: `game`, `admin`, `access`, `ops` tables, constraints/indexes, partial unique Welcome index, sequences, views for Blueprint | C1 | P1 | Migration applies to disposable empty DB; rollback/restore test; schema review |
| C3 | Shared transaction command API: account lock, revision fence, session lease check, claim/item/wallet/document operations | C1/C2 | P1 | Rust tests with temp database prove lock, revision mismatch, idempotent claim, rollback |
| C4 | Read models/views and role grants: `game.v_*`, `admin.v_*`, `ops.v_*`; Blueprint no write grants on `game` | C2 | P1 | Role-denial test passes; Blueprint fixture comparisons |
| A-01..A-08 | Server modularization W0-W8 from audit: freeze reference, `storage` + path rules, `tables`, `mail`, `side_store`, `task_txn`, `session_registry`, `SessionState`/handlers (W7 gated by ownership), optional `tinsley-gate-proto`/`tinsley-account-files` | P0-01; W7 requires C5/A-ownership | P2 except W1/W2 | Per-step gates: cargo workspace green, replay parity, persistence-byte equality, static rules, Blueprint/Python discovery parity |
| F-01/F-02/F-03 | Inventory manifest generator; parser/normalizer v1 + golden vectors; quarantine taxonomy and owner disposition table | P0-07; C2 for target mapping | P1 | Corpus digest reproducible; dry-run classes reviewed; fixture tests green |

### 4.3 Account, auth and session ownership

| ID | Work | Depends | Priority | Exit criteria |
|---|---|---|---|---|
| B1 | Account identity and credential schema/commands: `account_id`, normalized username, Argon2id PHC, failed-attempt counters, lockout, status lifecycle, identities provenance, invite codes/service clients | C2/C3, decision 1 | P0 | Credential hashing/verification tests; unknown-user dummy-hash timing test; throttling and audit tests |
| B2 | Explicit registration API and consumers: invites, create/read/reset/status/session revoke, scoped service tokens, idempotency keys; no implicit login-time account creation | B1, decision 4 | P0 | API tests; idempotent retry creates one account/Welcome; consumers cannot exceed scopes |
| B3 | Stock gateway login verification: read/normalize field 1 and verify field 2 with Argon2id off async runtime; generic failure codes verified against client; no account creation on login; recorder redaction live | B1, P0-06, client experiment | P0 | Unit tests and replay/isolated login tests; real-client experiment for failure/success; captures contain no password |
| B4 | Single active session lease + takeover/reject policy; session id/generation fence in every transaction; disconnect cleanup; startup stale-lease cleanup; Blueprint online view | C3, decision 2 | P0 | Concurrent second-login tests; superseded session cannot commit; reconnect 10029 gets no account state |
| B5 | Legacy username account migration + Welcome ledger mapping by legacy key -> account_id; existing-account marker; operator-issued credential/ticket flow; no duplicate Welcome | B1/B2, F-02/F-07 | P0 | Every legacy account has identity; no second Welcome; collision/unowned records quarantined; owner decisions recorded |

### 4.4 Transactional gameplay and Blueprint integration

| ID | Work | Depends | Priority | Exit criteria |
|---|---|---|---|---|
| D1 | Registration + Welcome entitlement transaction | C3, B1/B2 | P0 | Crash/failure tests: account+credential+entitlement+initial state all or none; template activation race test |
| D2 | Mail read/list/delete/claim/claim-all/repeat claim + reward grant + Welcome claimed marker in one transaction; paged 20600 contract preserved | C3, D1 | P0 | Concurrent claims exactly one grant; repeat claim result 0 no frames; crash injection K2/K6; original mail regression tests green |
| D3 | Quest finalization and task reward claims in one transaction; remove file journal dependency in DB mode; successor activation atomic | C3, D2? independent | P0 | Finalize crash tests; no duplicate successor/reward; 910 sweep parity later |
| D4 | Achievements completion/claim transaction; claim rows + grants + progress document atomic | C3, D3 | P0 | Concurrent claim one grant; ignored-save-error bug eliminated in DB mode; tests |
| D5 | Inventory/currency/characters/unique items/store/gacha on repository transaction; replace `progression_net::commit` with store command behind same `Ctx`/handler seam; per-account id sequences | C3, W1/W3 | P1 | Existing commit/gacha/store/item tests pass in DB mode; no mixed bag/state; K4/K7 tests |
| D6 | Teams/world/side domains moved to typed rows/documents; login repair paths become diagnostics/startup jobs; remove per-login journal recovery in DB mode | C3, D5 | P1 | Side-domain parity tests; recovery tests; no silent default-on-corrupt |
| E-01..E-06 | Blueprint pre-db safety fixes (overlap with P0-02..P0-08) | none | P0 | Same acceptance as P0 table |
| E-10..E-20 | Blueprint DB integration: admin store/auth sessions/audit chain, admin mail/Welcome template/policy/economy versioned transactions, server command client, read views, account API UI, health/integrity/backups, checkpoint v2, migration harness | C1-C4, B1-B3, D1-D4 | P1 | Per-package tests in `PHASE-III-TARGET-ARCHITECTURE.md`; Blueprint has no `game` write grant; API field parity checks |

### 4.5 Migration, operations and performance

| ID | Work | Depends | Priority | Exit criteria |
|---|---|---|---|---|
| F-01..F-03 | Inventory/parser/classifier/quarantine taxonomy (above) | account rule | P1 | Corpus manifest digest; zero unexplained records in dry run |
| F-04 | Load driver/workload profile P1 + deterministic expected-state simulator | none | P1 | Harness validated at W0/W1; no capacity claims before thresholds calibrated |
| F-05 | Persistence timing instrumentation and read-only local status | server storage boundary | P1 | Timing JSONL/status endpoint behind loopback default; instrumentation tests |
| F-06 | Reconciliation suite R1-R14 | F-02, C2 | P1 | Reverse projection field equality; counts/aggregates/uniqueness/order checks pass |
| F-07 | Migration runner: run ledger, per-account transaction, advisory lock, idempotent insert, quarantine records | C2/C3, F-02, ownership gate | P1 | Rerun zero inserts; crash mid-run converges; quarantine fail-closed |
| F-08 | Reverse exporter and rollback tooling (Path A required for Alpha; Path B public decision) | F-07, F-06 | P1 | Rehearsal Path A digest equality; Path B documented as lossy |
| F-09 | Storage mode switch and dual-mode test harness | server store integration | P1 | File mode/default unchanged; DB mode fail closed; mode visible in logs |
| F-10 | Extend quest sweep runner for database mode with per-shard DB provisioning | F-09 | P1 | Sweep runs same pinned dataset in both modes; provenance includes DB settings |
| F-11..F-12 | Crash-injection/concurrency/security/protocol/recovery suites K/C/S/P/BK | F-07, F-09 | P1 | Gate G3/G5 test sets green |
| F-13..F-15 | Rehearsals H1-H3, performance W0-W10, cutover runbook and evidence package | F-06/F-07/F-09/F-10/F-14 | P1 | G4/G5 evidence packaged with hashes and owner review |

## 5. Acceptance gates

| Gate | Purpose | Exit criteria |
|---|---|---|
| G0 Plan accepted | Owner approves decisions in section 3 and scope | This document set reviewed; unresolved decisions recorded; no implementation before approval |
| G1 Safety fixes | Data-safe baseline before storage change | P0-01..P0-07 and E-01..E-06 pass; 378 tests still 378+ green; protected artifacts unchanged |
| G2 Schema/import | New store and migration tooling proven on copies | Schema applies; importer dry-run fully classified; R1-R14 pass on rehearsal; rerun idempotent; no data dir mutation |
| G3 Transactional correctness | Domain transactions are sound | Crash K1-K12, concurrency C1-C12, recovery BK tests for migrated domains pass; frame ordering golden tests match baseline |
| G4 Dual-mode parity | DB mode matches accepted behavior | File and DB modes both pass workspace suite (at least 378 passed, 0 failed, 0 ignored) and full 910-task sweep with identical classification 807/45/58/0 and audit 648/159/103/0; replay differences 0 |
| G5 Security/operations | Safe deployment | S1-S11 pass; backup/restore drill; least-privilege roles; fail-closed startup; no secrets in logs; owner security review |
| G6 Performance statement | Capacity claims measured | W0-W2 met; W3/W4 measured and met or recorded as measured limits; thresholds calibrated before run; results packaged with hardware/settings/hashes |
| G7 Cutover readiness | Safe cutover and rollback | H1-H3 complete; rollback Path A rehearsed with digest equality; owner decision recorded; public exposure additionally requires auth and transport review |

`[Proposal]` No stage runs database mode until G1, G2, G3 (for domains in that stage), and
at least G4 smoke parity for those domains pass. A failed tier or sweep classification is
reported as a measured limit or regression; never rebaselined to manufacture a pass.

## 6. Alpha 31 December 2026 recommendation

`[Verified]` Today is 28 December 2026; the target is 31 December 2026. The planning
evidence shows a public PostgreSQL cutover cannot be completed and verified safely in that
window: build/review, schema and importer, crash/concurrency/security suites, dual-mode
378-test + 910-task sweep parity, backup restore drill and performance measurements all need
implementation time that does not exist.

`[Proposal]` Recommended Alpha path:

1. **Now to 31 Dec:** land only P0 data-safety fixes that are independent of the database
   (archive restore verification, protection union, checkpoint selector fix, pending journal
   and path resolver checks, recorder redaction, baseline freeze), and any account/session
   safety work that can be verified without risking accepted gameplay.
2. **Alpha on 31 Dec:** ship the existing verified file backend on a restricted local or
   closed-stage deployment, with registration/access restricted to trusted operators and
   invite-only accounts. Do not publicly expose the server without authentication and
   transport review. Keep the protected `7779935` deployment untouched.
3. **Post-Alpha:** build schema/store/importer and dual-mode tests behind
   `TINSLEY_PERSISTENCE_MODE=db`, then execute G2-G7 before any shared-stage or public cutover.
4. **If owner insists on database-backed Alpha:** restrict to a closed stage with no migrated
   production data, no public exposure, and only G1 plus limited G2/G3 smoke/crash subsets.
   This is not recommended because full parity and durability evidence cannot be produced in
   two working days.

This is a schedule recommendation, not a reduction in the target architecture.

## 7. Risk classification and mitigations

| Risk | Priority | Mitigation |
|---|---|---|
| Password auth enabled before recorder redaction leaks credentials into captures | P0 | P0-06 lands before B3; test capture bytes; treat existing post-change captures as secrets |
| Legacy accounts receive duplicate/missing Welcome Mail after migration | P0 | Import ledger keyed by legacy account -> account_id in same transaction; unique partial index; reconciliation R1-R14 |
| Path traversal/account alias collisions during migration | P0 | One normalization rule before import; quarantine unowned/unnormalizable/alias collisions; no automatic load |
| Overlapping session overwrites accepted writes during transition | P0 | Ownership lease + account row lock before any DB cutover; tests with stale sessions/Blueprint edits |
| Silent default-on-corrupt data loss | P0 | Fail closed/quarantine; `.bak` never auto-fallback silently; migration fails on invalid JSON |
| Protocol frame order or result code regression | P0 | Golden frame-order tests; replay parity; preserve ADR-014 mail contract; real-client code experiment |
| Blueprint writes around server gate (Dev Mode/restore) | P0 | Server admin commands; remove game write grants; P0 restore/protection/selector fixes |
| Hidden `gateway.rs` coupling breaks arm extraction | P2 | W0-W6 first; W7 after ownership; batch by domain; replay + byte gates |
| Dual-write corruption during rollout | P1 | One authoritative store per domain; mode switch only; no dual writer; rollback from pre-cutover restore/backup |
| 31 Dec deadline tempts skipping gates | P1 | Explicit restricted/closed Alpha recommendation; P0 safety fixes only before gate approval |
| PostgreSQL packaging/ops complexity for self-hosters | P1 | Local/Private/Public configs, documented migrations, backup/restore drill; measure before tuning |

## 8. Immediate next steps after architecture approval

Only after explicit owner authorization:

1. Record the section 3 decisions and append superseding ADRs for ADR-002/003/004/reward
   policy/account identity/session ownership/admin command boundary.
2. Start P0-01 baseline freeze and P0-02..P0-06 safety fixes in parallel; run workspace tests
   and targeted archive/checkpoint tests.
3. Draft `tinsley-store` crate and schema v1 in a branch/worktree without wiring it to the
   live server; build migration dry-run tool and golden vectors in parallel.
4. Implement account/auth and session-ownership commands against disposable PostgreSQL only;
   do not touch protected deployment, protected saves or acceptance checkpoints.
5. Stop after each gate for owner review; do not begin gameplay regression reruns or database
   cutover until the directive approves implementation.

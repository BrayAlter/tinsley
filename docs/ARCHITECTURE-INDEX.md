# Server architecture index (lightweight)

Branch: `feature/official-gameplay-systems`. This is a navigation aid, not a
spec. Line ranges were captured with `grep -n "^fn "`/`"fn "` and will drift;
re-grep the symbol name before editing.

## Startup and command dispatch

`crates/tinsley-server/src/main.rs`
- Declares every server module, validates critical `data/*.json`, initializes
  `progression`, `cases`, `systems`, then runs `http_dir::serve` and
  `gateway::serve` concurrently.
- `validate_critical_data` checks required datasets before binding ports.

Command path (gateway is the only socket owner):
```
gateway::session (gateway.rs:2806-7562)
  -> progression_net::handle   (progression_net.rs:75-123)
       -> systems_net::handle  (systems_net.rs:32-51, defers to extras)
       -> progression/economy commands (character, item use, shop, dungeon,
          dungeon finish, business reward 22600)
  -> systems_extras::handle    (systems_extras.rs:25-50)
       -> systems_gacha::handle (systems_gacha.rs:116-125)
       -> matching activity/daily/redpoint/settings/guide commands
       -> systems_store::handle (systems_store.rs:13-28)
       -> systems_world::handle (systems_world.rs:12-83)
  -> gateway inline match for map/task/collection/guide/newbie/unlock packets
```
Handlers return the response body; the gateway wraps and seals frames.
`progression_net::Ctx` carries `state`, `items`, `roster`, account/data dir and
`extra` frames. Mutating handlers clone `State`, commit through
`progression_net::commit` (`progression_net.rs:369-416`, atomic state + bag +
roster save with rollback), then emit notifications. Never mutate shared state
outside a commit.

## Shared tables, state and events

- `systems.rs`: `gameplay.json` loader (`init` 18-35, `tables` 36-39) and row
  helpers (`row_items` 173-202, `listv_str` 104-124, `day_key` 214-221,
  `drops` 222-252). All p_* table rows are read through `gp::tables()`.
- `progression.rs`: `State` schema (starts 804), persisted stamina
  (`stamina` 808, `Option<u32>`; `None` preserves observed login default 240),
  `DailyState` 564-575, `CoffeeState` 673-684, `State::load` 1106-1129,
  `State::save` 1130-1134, atomic file write 1028-1044, `load_or_migrate`
  1218-1373, bag helpers 1413-1451, `grant_items` 1474-1602,
  `dungeon_vitality_cost` 367-390.
- `progress.rs`: bag/roster/task file format (`progress_<account>.json`).
- `systems_extras.rs`: shared daily/activity event mechanism.
  - `event_add` 71-81 resets `State.activity.daily` on day rollover and adds
    progress under the subtype key.
  - `event_add_stamina_cost` 82-86 (subtype 22, GES_StaminaCost) helper for
    `business_reward` callers; call after atomic stamina validation/deduction.
  - `event_add_risk_value_cost` 91-96 (subtype 114, GES_RiskValueCost), used by
    coffee replay claims for authored `ReplayRiskCost`; does not debit Free Time.
  - `event_value` 97-131 resolves subtype progress from state (10 dungeon
    counts, 106 coffee stage completion, etc.) before falling back to daily
    progress; `row_progress` 132-153 feeds daily and activity rows.
- `unlock.rs`: pure unlock-condition/feature evaluation from `p_unlock*` +
  `p_globaleventfinish_*` tables (`event_met` 268-274, `evaluate` 275-311).
  Gateway builds facts and sends 10912/10913 diffs (`unlock_diff_frames`
  gateway.rs:9153-9195).

## gateway.rs responsibility map

| Area | Function/range |
|---|---|
| Table/static caches | loaders 49-909 (`load_collect_runtime` 315-387, `load_collection_cfg_drops` 262-314, `load_guide_store` 849-881, `load_world_state` 910-946) |
| Collection/gatherable lifecycle | `collection_operate` 2121-2484; daily gather event 25 at ~2190-2193 |
| Newbie/activity-task UI sync | `load_newbie_tables` 1050-1091, `event_progress` 1191-1258, `newbie_reconcile` 1319-1344, `newbie_sync_frame` 1368-1403, `acttask_reconcile` 1450-1470 |
| Task server rewards / recovery | `task_reward_present` 1514-1541, `reward_task_server_action` 1542-1605, `recover_missed_parallel_rewards` 1647-1708, `recover_missed_task_rewards` 1709-1767 |
| Session loop (auth, packets, inline protocol) | `session` 2806-7562; task action 10303 handling starts ~3242; live progression settlement allowlist ~4543; expose count update ~5393 |
| Task finalization / side tasks | `ensure_root_side_tasks` 7840-7983, `finalize_finished_tasks` 8170-8338, `progress_main_with_finalize` 8811-8867, `progress_server_waits` 8674-8727 |
| Authorization | `server_authoritative_action` 8728-8734, `action_authorized` 8735-8782, `grant_step_scripted_characters` 8783-8810 |
| Vehicle/equipment inline handlers | ~6935-6975 |
| Generic fallback replies | ~7480-7505 (cmd+1 empty body) |

## Feature/system modules

- `systems_world.rs` (3792 lines; unit tests inside from 2947):
  - Router `handle` 12-83.
  - House/manor 92-690 (`house_buy` 260-317 persists 20502 purchase and emits
    daily event 9 for GES_AddHouse).
  - Affinity 691-1441: level tables 691-758, entry/state encoding 783-851,
    `affinity_gift` 914-1048 (daily event 124 at ~990), `affinity_reward`
    1049-1123 (trust source 65), `affinity_event` 1124-1161, invite/couple/
    read memos 1176-1440.
  - Expose/wind roads 1501-1605.
  - **Coffee 1606-1832**: helpers `coffee_item_pairs` 1606-1618,
    `coffee_stage_unlocked` 1619-1633, `coffee_stage_info` 1634-1666,
    `coffee_start` 1667-1694, `coffee_finish` 1695-1769, `coffee_claim`
    1770-1807, `coffee_active` 1808-1832. Commands 23500/23502/23504/23506/
    23508 -> 23501/23503/23505/23507/23509. `CoffeeState` persists best score,
    star lists, active stage and claim count. `coffee_finish` records event 106
    (GES_CoffeeFinishLevel) once per distinct stage clear; `coffee_claim` records
    event 114 (GES_RiskValueCost) from authored `ReplayRiskCost * times` and
    grants `ReplayReward * times`. Free Time numeric identity/balance/debit is
    unverified and intentionally NOT implemented; no guessed resource is debited.
  - Talents 1840-1976; Urban Memory observe 1977-2079; constellation/world
    skill tree 2080-2289; intel 2290-2387; letters 2388-2562; exchanges
    2563-2692; blind box 2693-2805; case request wrappers 2806-2930.
- `systems_extras.rs` (unit tests inside from 1048):
  - Activity configs/list/claim 154-461; daily query/claim 462-615; red points
    616-959; limits/settings/friend/guide reads 960-1031.
- `systems_store.rs`: in-game store/charge/month-card handlers 13-618.
- `systems_gacha.rs`: pool info/draw/rebate/self-select 116-650.
- `systems_net.rs`: profile, level rewards, sign-in, sign gift handlers 32-754.
- `systems.rs`: gameplay table loader/helpers 1-309.

## Case/task/resource support

- `tasks.rs` (1164 lines): task table structs 39-83, `TaskState` 105-192,
  `TaskEngine::load` 226, `on_action_update` 599-625, `on_enter_map` 626-658,
  `on_enter_map_side` 659-693, `on_exit_instance_map` 777-812,
  `on_server_task_finished` 813+.
- `cases.rs` (1490 lines): catalog load 77-145, stage selection
  `select_next_stage` 349-380, `complete_task_stage_with_changed` 458-505,
  clue put/unput/deduce 675-919, publish 931-1001, `current_stage_for_task`
  1012-1490. Case back 10710/10711 remains honest-failure because checkpoint
  rollback semantics are not evidenced.
- `progression_net.rs` (3349 lines; tests from 2667): command router 75-123,
  `commit` 369-416, `item_use` 703-797 (daily event 26 on success ~785),
  `task_accept_req` 1017, `dungeon_enter` 1093, `business_reward` 1257-1339
  (Vitality deduction + daily event 113 at ~1317; subtype 22 helper is available
  for the authorized owner to call), `dungeon_finish` 1405-1528, `shop_buy`
  1658+. Do not edit this file from workers that do not own it.
- `item_spend.rs`: reusable item/currency cost validation and `spend` 155-322.
- `affinity_quest.rs`: type42/type53 quota store and gift consumption 81-385.
- `attributes.rs` / `battle_codec.rs` / `patrol.rs` / `temp_team_state.rs` /
  `tmp_teams.rs` / `achievements.rs` / `story_letters.rs`: attribute profiles,
  encrypted battle rows, patrol monster data, temporary story/map teams,
  achievements, story letters.

## Data and tests

- Local/generated data lives in `data/` (gitignored; keep out of commits):
  `gameplay.json` (p_* tables incl. `p_coffeestage`, `p_dailymissiontable`,
  `p_activitytasktable`), `global_event_sub.json` (GlobalEventSub enum names),
  `progression.json`, `tasks.json`, `case_catalog.json`, `drops.json`,
  `battle_attributes.json`, `newbie.json`, `activity_tasks.json`.
- Rust tests: `CARGO_TARGET_DIR=target/alpha-release cargo test` (module-local
  `#[cfg(test)] mod tests`; 117 passed at last run). Python integration suites
  live in `tools/capture/` (e.g. `test_batchde_gameplay.py` covers coffee,
  talents, urban memory, expose, business rewards).

## Daily event subtype status (from `data/global_event_sub.json`)

| Daily mission subtype | Name | Producer status |
|---|---|---|
| 21 | GES_PlayerLogin | satisfied by login/state |
| 22 | GES_StaminaCost | helper `event_add_stamina_cost` ready; caller in `business_reward` owned by Worker B |
| 25 | GES_CollectItemType | wired at gateway collection child pickup (~2190) |
| 26 | GES_UseItemType | wired in `progression_net::item_use` (~785) |
| 113 | GES_ClaimHouseIncome | wired in `progression_net::business_reward` (~1317) |
| 114 | GES_RiskValueCost (Free Time spending) | wired in `coffee_claim` from authored `ReplayRiskCost`; Free Time balance/debit unverified |
| 124 | GES_AffinityGiftDailyCount | wired in `affinity_gift` (~990) and tested |
| 28 | GES_WantedPosterFinish (Hilbert) | unsupported: Args/semantics not evidenced |
| 167 | GES_BattleCastSkillDaily (Ultimate, Args 0,8) | unsupported: missing Args filtering |
| 33 / 10 | GES_ExposeSucc / GES_DungeonCount (Expose) | Expose success mapping uncertain; do not wire guessed producer |

## Phase II Blueprint additions (branch `feature/phase-ii-blueprint`)

- `crates/tinsley-policy/`: pure shared reward-policy model/evaluator and Vitality economy
  override validation (12 tests). Used by both Blueprint and the server.
- `crates/tinsley-blueprint/`: independent Axum admin backend. Main files:
  `lib.rs` (router, static SPA serving, security headers), `config.rs` (env/config),
  `auth.rs` (sessions, CSRF, RBAC, password hashing), `store.rs` (admins, atomic writes,
  audit), `util.rs` (atomic JSON/backup helpers), `catalog.rs` (3,511 raw catalog records and
  canonical entity merge), `data.rs` (save discovery, mail state, session registry reader),
  `metadata.rs`/`semantic.rs` (read-only semantic metadata resolution), `winprobe.rs`
  (native Win32 process/port/host probes and owned-process termination), `services.rs`
  (cached service probes and controlled lifecycle), `build.rs` (embedded build commit and
  dirty flag), `api_*.rs` handlers (auth, players, catalog, mail including Welcome Mail,
  rewards, economy, quests, monitor, archive, foundry, services, misc). Integration tests
  live in `crates/tinsley-blueprint/tests/` (`auth_security`, `corrections_api`, `data_api`,
  `final_polish`, `mail_recipient_snapshot`, `ops_api`, `refinements_api`,
  `selector_and_sets`, `semantic_metadata`). Frontend source and committed build under
  `crates/tinsley-blueprint/web/` with `dist/index.html` and hashed assets.
- `crates/tinsley-server/`: `reward_policy.rs` (read-only policy loader cached by
  mtime+size; applied in `gateway.rs` `reward_task_server_action`, `finalize_finished_tasks`,
  `collection_grant_list`); `welcome_mail.rs` (immutable template reader and entitlement
  ledger); `gateway.rs` admin mail reader/claim pipeline (Blueprint `mail.json`, schema 1/2,
  string or numeric attachment item ids), per-account `mail_<account>.json` claim/read/
  delivered state with `mail_state_lock()`, 20600/20601 pagination and idempotent 20604/20605
  handling, live mail push registry and `sessions.json` writer; `progression.rs`
  `stamina_config()` Vitality override loader from `blueprint/economy_active.json`.
- `tools/blueprint/`: `extract_catalog.py` (deterministic catalog enrichment generator),
  `extract_metadata.py` (deterministic semantic metadata artifact), `check_catalog_drift.py`
  (regeneration drift check), `test_blueprint_integration.py` (isolated cross-process
  Blueprint + server check).
- `tools/capture/`: isolated acceptance stage preparation/preflight (`prepare_isolated_env.py`,
  `preflight_isolated_env.py`, `acceptance_env.py`), recording preflight (`recording_preflight.py`),
  resource service check (`check_resource_service.py`), gameplay data validation
  (`validate_gameplay_data.py`) and the pinned 910-quest isolated sweep runner
  (`run_isolated_quest_sweep.py`) with independent `quest_verification_audit.py`.
- Docs: `docs/blueprint/{README,SECURITY-MODEL,REWARD-POLICY-AND-ECONOMY,ASSET-PROVENANCE,VERIFICATION,API-CONTRACT,PHASE-II-CHECKLIST,FINAL-CLAIM-STATE-CORRECTION,FINAL-ACCEPTANCE-RECORD,PHASE-II-CLOSURE}.md`,
  `docs/architecture/{PHASE-II-AUDIT,ARCHITECTURE-DECISIONS,PHASE-III-HANDOVER}.md`,
  `docs/PROTOCOL.md`, `docs/ALPHA-PERSISTENCE-BOUNDARY.md`. Note `docs/ROADMAP.md`
  is historical (describes the older Python/SQLite prototype).

## Phase III-A planning documents (planning only; no implementation authorized)

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0` (sanitized accepted closure; historical mapping
in `docs/architecture/PHASE-III-HANDOVER.md`/`docs/blueprint/PHASE-II-CLOSURE.md`).

- `docs/architecture/PHASE-III-ARCHITECTURE-AUDIT.md`: current workspace, module, dispatch,
  shared-state, persistence-seam and risk audit.
- `docs/architecture/PHASE-III-TARGET-ARCHITECTURE.md`: target modular-monolith boundaries,
  process/schema ownership, deployment modes, future ecosystem boundaries.
- `docs/architecture/PHASE-III-IMPLEMENTATION-PLAN.md`: workstream dependencies, P0/P1/P2
  work packages, parallelization, acceptance gates and Alpha recommendation.
- `docs/architecture/PHASE-III-DATABASE-DESIGN.md`: PostgreSQL schemas, preliminary DDL,
  roles, concurrency, transaction ownership, pooling, backup and health.
- `docs/architecture/PHASE-III-ACCOUNT-AND-AUTH-DESIGN.md`: client login evidence, identity,
  credentials, registration API, session lease/takeover, Welcome Mail and migration.
- `docs/architecture/PHASE-III-MIGRATION-AND-VERIFICATION.md`: legacy format inventory,
  staged migration/reconciliation/rollback, workloads, verification suites and gates.
- `docs/architecture/PHASE-III-G1-SAFETY-FIXES.md`: G1 implementation record, regression
  and protected-integrity verification, remaining limitations and next sequence.
- `docs/architecture/PHASE-III-G2-STORE-CONTRACT.md`: G2 `tinsley-store` schema,
  privilege matrix, API and CLI contract (implemented and verified against local
  PostgreSQL 17.12).
- `docs/architecture/PHASE-III-G2-FOUNDATION.md`: G2 acceptance record (database,
  accounts/auth, sessions, Track A safety gaps, migration/snapshot tooling and
  protected-integrity evidence).
- `docs/operations/{LOCAL-POSTGRESQL-DEV,CHECKPOINT-SAFETY,LEGACY-MIGRATION-FOUNDATION,SNAPSHOT-V2-AND-RECOVERY,SERVER-DATABASE-AUTH-MODE}.md`:
  G2 local operator and limitation records.

G2 is complete as a local isolated development foundation only: PostgreSQL is installed
outside the repository on loopback, schema version 3 is applied to `tinsley_dev`, and
PostgreSQL account/session mode is gated behind explicit environment flags. Gameplay
persistence, player saves, Blueprint production use, deployment and public exposure are
unchanged; no protected save migration, service restart, deployment change, push or merge
has been performed at G2 closure.

## Phase III G3 transactional gameplay persistence (isolated development environment)

G2 baseline: `47c5ad7237b7ea75719f723782be942f6cf40d84`. G3 moves migrated mutable
gameplay state into PostgreSQL behind the explicit database gate, with one
account transaction and lease/revision fence per authenticated command; file mode
remains the default and unchanged.

- Schema: `crates/tinsley-store/migrations/0004_g3_gameplay.sql` (G3 relational
  tables, named versioned documents, operation identity, constraints/grants;
  schema version 4) and `0005_server_policy_reads.sql` (server read-only
  SELECT on active Blueprint reward-policy/economy configuration; schema
  version 5). Store API in `crates/tinsley-store/src/g3.rs`, CLI
  `tinsley-db g3-import-state`.
- Server runtime: `crates/tinsley-server/src/g3.rs` task-local session context,
  helper redirection, pre-reply `commit_account_state` fence, DB-backed
  Welcome/admin mail and DB policy/economy config reads; touched progress,
  progression, achievements, affinity/story helpers, gateway and welcome mail.
- Blueprint database mode (explicit gate): `crates/tinsley-blueprint/src/db.rs`,
  `api_accounts.rs` and DB branches in players/welcome/rewards/economy/mail/
  archive/misc, with fail-closed unsupported operations; docs in
  `docs/operations/BLUEPRINT-DATABASE-MODE.md`.
- Legacy G3 migration tooling: `tools/migration/g3_envelope.py`,
  `legacy_migrate.py` commands `build-envelopes`, `plan-import`,
  `reconcile-state`; docs in `docs/operations/LEGACY-MIGRATION-G3.md`.
- G3 docs: `docs/architecture/PHASE-III-G3-PERSISTENCE-CONTRACT.md`,
  `PHASE-III-G3-COVERAGE-MATRIX.md`, `PHASE-III-G3-ENGINEERING-REPORT.md`,
  `docs/operations/G2-CLOSURE-CLARIFICATIONS.md`,
  `docs/operations/SERVER-G3-DATABASE-MODE.md`,
  `docs/operations/BLUEPRINT-DATABASE-MODE.md`,
  `docs/operations/LEGACY-MIGRATION-G3.md`.
- G3 is an isolated local engineering milestone only: no public deployment,
  production migration/cutover, push, protected save migration or service
  restart has been performed; the five protected-hold accounts and four
  blocking unowned legacy records remain quarantined/protected.

## Phase III G4 database gameplay parity and real-client acceptance preparation

G3 accepted baseline: `d4ea50575cbe9c3aed10eee82afc3805c3bb49f0` /
`ba1a4064cd6f9768581faa12caa8d07b3e67bf7e`, schema version 5.

- Audit and P0 corrections (`PHASE-III-G4-AUDIT.md`): read-only/no-op envelope
  skip against last committed state; failure-path DB lease release; deferred
  UDP world updates drained into a session commit; store mail timestamp and
  `doc_rev` preservation; DB-mode tests.
- Full 910-task DB-mode sweep: 807 passed / 45 not_drivable / 58 not_eligible /
  0 failed, `identical=True` against accepted baseline, status/field mismatches
  0; earlier timing-only attempt/retry evidence preserved.
- Gameplay-domain parity: 13/13 live DB-mode domain flows passed
  (`PHASE-III-G4-GAMEPLAY-PARITY.md`).
- Actual migration rehearsal: 7 accounts imported/reconciled, idempotency,
  trigger rollback, enrollment, backup/restore and restart verified; unknown
  `progression.overflow` drop on first server login documented
  (`docs/operations/G4-MIGRATION-REHEARSAL.md`).
- Live concurrency/crash: 9/9 tests, 15 matrix rows, 75 checks, 0 failed on
  debug and release binaries (`docs/operations/G4-LIVE-CONCURRENCY.md`);
  operation-key wire idempotency remains a known limitation.
- Blueprint DB-mode parity: compatibility matrix and fail-closed UI/read models
  (`PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md`, `BLUEPRINT-DATABASE-MODE.md`),
  114 Blueprint tests pass with and without DB env.
- Real-client preparation: `tools/realclient/**`, readiness 30/30 checks,
  owner checklist in `docs/operations/G4-REAL-CLIENT-TESTING.md`; manual owner
  gameplay acceptance remains pending.

## Phase III G4 pre-manual closure

`PHASE-III-G4-CLOSURE-REPORT.md` records the defect fixes (idempotency analysis,
unknown progression preservation, live admin mail/delivered_at, policy/economy
refresh, Blueprint migration 0006 read views + 0007 column grant, schema 7),
release-candidate provenance (`97cc8f4`), rerun suites (518 Rust tests,
13/13 release-binary domain parity, mail/policy 8/8, rehearsal 7/7) and the
concise owner gameplay-session instructions. Candidate is READY for owner
manual testing; G4 remains open until that recorded session is reviewed.

### G4 manual session 01 remediation (27DEC2026)

- Session 01 recording `g4-fresh-play-01` finalized, immutably preserved and
  backed up with restore drill PASS; owner account preserved at Constabulary
  `state_rev=1195`.
- `G4-REMEDIATION-ENGINEERING-REPORT.md` is the consolidated A-G report:
  session reconstruction, defect inventory, GAME-001..006 fixes, mail
  reconciliation, Blueprint visual/functional parity, regression results and
  candidate readiness.
- Fixes: real first-Revelation tutorial pull without early 1004 grant; general
  live progression change-set sweep (10855/99988/11004/11009) with single
  successor ownership; City Property upgrade thresholds/targets/unlocks;
  Combat Approaches sub61 ownership unlock + dungeon eligibility; Crime exit
  host savepoint/return/23303/type31/46; Free Roam encounter reward spawn/
  claim/risk persistence; Welcome immutable snapshot explanation; Blueprint
  Casefile/artwork/capabilities/account API/protected-owner safeguards.
- Candidate `cd4d66f` verified: 566 Rust tests both modes, 13/13 parity,
  full 910 sweep 807/45/58/0 (0 status mismatches; intentional live-sweep and
  tutorial-pull field deltas documented), mail/policy 8/8, live concurrency
  9/9, rehearsal 7/7, prepare 31 PASS READY, schema 7, protected saves 2,135
  and durable evidence 1,734 intact. Remaining manual owner acceptance and
  documented evidence-blocked paths only; do not advance to G5.

G4 is an isolated local engineering milestone only; no push, merge, deployment,
production migration/cutover, protected save migration or service restart was
performed.

## Phase III G4 manual session 02 closeout (29DEC2026)

- `G4-S02-CLOSEOUT-REPORT.md` is the consolidated Session 02 closeout and
  hardening report: `g4-manual-02` evidence preservation (12 captures, 42,804
  events, 397/397 matched responses, 0 anomalies), verified PostgreSQL backup
  `a04d6967...` with isolated restore drill PASS, SHA-256 evidence manifest,
  owner account preserved active at `state_rev=2473`.
- Session 02 defect documentation: `G4-SESSION-02-ANALYSIS.md`,
  `G4-S02-DEFECT-MATRIX.md`, `G4-S02-BROADER-AUDIT.md`,
  `G4-S02-ARCHITECTURE-DECISIONS.md`, `G4-S02-007-MOTIVE-AND-ID-PRECISION.md`,
  and dataset provenance audit `G4-S02-DATASET-PROVENANCE-AUDIT.md` (36002 vs
  promoted 36001; current battle dataset hash `21de4c5a...`).
- Integrated hardening commits: `6fb797f` (Blueprint motive/equipment display
  and exact decimal string IDs > Number.MAX_SAFE_INTEGER), `f5db63b`
  (authoritative protected-account enforcement + atomic credential reset),
  `f6c4244` (bounded Argon2id auth), `4b969a9` (realclient directory safety +
  protected env wiring), `70715f4` (City Property unlock/20519/24421 frames and
  persisted encounter claim safety), followed by independent-review corrections
  `27a851d`, `f888378`, `479546e`, `0196975`, `9eb6ac1`, `11344a9`, `d9f93ff`,
  `6b90bac`, `4ad84ee`, `8ea6baf`, `c7f7cf8`, `72413d8`, `fd9bf49`.
- Automated verification at final candidate source `fd9bf49`: Rust workspace
  622 passed in debug and release profiles both with and without PostgreSQL env;
  Blueprint DB 15; realclient 83; affected Python 94; migration 56; frontend
  tsc/build pass; prepare 32 PASS READY; schema 7; owner account preserved at
  `state_rev=2473`. Full 910 sweep remains the `70715f4` result
  (807/45/58/0, 0 status mismatches); not rerun for later review/auth/file-mode
  and documentation corrections.
- Independent review outcome: Opus provider unavailable; Sol review found 2
  High/7 Medium/2 Low; DeepSeek corrections applied; Sol re-verification found
  3 PASS/4 GAP; all gaps corrected in `6b90bac` through `fd9bf49`, with Sol
  confirming `6b90bac`, `8ea6baf`, `c7f7cf8`, `72413d8` login path and prior
  review fixes. Final `fd9bf49` verification attempt on Sol failed with HTTP 404
  unknown model on `kuroneko`; parent regression tests and source review cover it.
- Remaining evidence-blocked/authored-data items: G4-S02-002 client popup
  queue, G4-S02-003 `100100201` reward mapping, G4-S02-004 timestamped repro,
  G4-S02-005 missing attr 36002, G4-S02-006 missing rows 1106/1101/34001,
  broader login-day/today_first_login follow-ups. G4 remains open; no merge,
  deployment, protected-pin change or G5 advancement.

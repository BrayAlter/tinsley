# Phase III architecture audit

Status: Phase III-A planning deliverable. Read-only audit; no implementation, schema, save
migration, service change or dependency installation is included.

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`, accepted source tree
`0771f1d1cb78bc445339fc9c91ebaea271e1e058`. Historical sanitization mapping used for old
references: accepted implementation `8a7bf93` -> `cb86fa49b35c161b0aa53820e2fb37bc5e1a9cf4`;
closure `94cfa45` -> `d90046037dcef90b8165e6eac7cbecb1a2a528c0`; handover docs `b038605` ->
`1e0cbcbbb1aa1f57ced9f7f15891603c14dbb10f`. Line numbers below refer to this baseline and
will drift after edits; re-grep symbols before using a line as a patch anchor.

Labels used in this document set:

- `[Verified]` a fact read directly from the cited source or from an accepted baseline record.
- `[Proposal]` an engineering recommendation for Phase III, not implemented or accepted.
- `[Assumption]` an operating condition assumed for planning and needing confirmation.
- `[Unresolved]` an unknown or owner decision; a default may be offered but is not decided.

Evidence basis: direct read of `Cargo.toml`, `crates/tinsley-server`, `crates/tinsley-blueprint`,
`crates/tinsley-policy`, `crates/tinsley-tools`, `tools/capture`, `tools/blueprint`, and the
accepted planning inputs: `docs/architecture/PHASE-III-HANDOVER.md`,
`docs/ALPHA-PERSISTENCE-BOUNDARY.md`, `docs/architecture/ARCHITECTURE-DECISIONS.md` (ADR-001 to
ADR-014), `docs/architecture/PHASE-II-AUDIT.md`, `docs/blueprint/PHASE-II-CLOSURE.md`,
`docs/blueprint/FINAL-ACCEPTANCE-RECORD.md`, `docs/blueprint/VERIFICATION.md`. No production
architecture, PostgreSQL instance, save file or service was touched.

## 1. Executive findings

- `[Verified]` The workspace has four crates: `tinsley-server`, `tinsley-blueprint`,
  `tinsley-tools`, and `tinsley-policy` (`Cargo.toml:3-4`). `tinsley-server` has no `lib.rs`
  target and no external `tests/` directory (`crates/tinsley-server/Cargo.toml:7-9`); its test
  coverage is in-module. `gateway.rs` is 13,677 lines, of which about 11,205 are production
  code, inside a 35,649-line production server crate.
- `[Verified]` The current game architecture is a modular monolith in name only at the file
  level: `gateway.rs` owns transport, session state, dispatch, mail, side-file stores, session
  registry, task finalization, Blueprint integration and hundreds of protocol arms. `session()`
  is a single 4,977-line async function (`gateway.rs:3892-8868`) containing a 143-arm inline
  `match` at `gateway.rs:5863`.
- `[Verified]` Protocol dispatch is split across two mechanisms. The `progression_net::handle`
  chain (`progression_net.rs:75-118`) runs first for every command and delegates to
  `systems_net`, `systems_extras`, `systems_gacha`, `systems_store` and `systems_world`. Only on
  a miss does the inline match in `gateway.rs` run, and the chain result is post-processed in
  `gateway.rs:5599-5862`.
- `[Verified]` There are two live dependency cycles: `systems_extras.rs:652,747` calls
  `gateway::{mail_has_claimable, mail_unclaimed_ids}`, and `gateway.rs:3796` interacts with
  `http_dir.rs:192` for the internal notify flow.
- `[Verified]` `gateway.rs` holds 28 module-level statics: 20 write-once dataset caches, 6
  mutable globals, 1 atomic connection counter and 1 lazy map. None of the 38 `pstate.save` or
  24 `save_progress` call sites is covered by an account-scoped lock.
- `[Verified]` Persistence is inline synchronous filesystem I/O on Tokio worker threads; there
  is no `spawn_blocking` in the server crate. Seven distinct atomic/temp write implementations
  exist in the server crate, four of them use fixed temp names. Four different account-name to
  file-path rules exist inside the server, and Blueprint and the Python checkpoint tool add
  further independent naming/discovery rules.
- `[Verified]` The only existing packet-level differential harness is `tinsley-tools replay`
  plus `tools/capture/compare_replay.py`. It is the natural behavior-preservation gate for
  modularization, but whether a canonical replay capture exists for every command family is
  `[Unresolved]`.
- `[Proposal]` The target should stay a modular monolith: one shared pure protocol crate for
  the gate/framing seam, one in-crate storage seam and named domain modules, a shared
  persistence crate for PostgreSQL/SQLx, and no microservices or distributed infrastructure.
  The detailed target shape is in `PHASE-III-TARGET-ARCHITECTURE.md`; the incremental sequence is
  in `PHASE-III-IMPLEMENTATION-PLAN.md`.

## 2. Current workspace and runtime boundaries

### 2.1 Workspace map

| Crate | Role | Existing dependencies | Notes |
|---|---|---|---|
| `tinsley-server` | Game gateway (TCP/UDP), HTTP resource directory, recorder/MITM mode | `tinsley-policy`, tokio, axum, serde, protocol/codec crates | `main.rs` starts HTTP and gateway tasks, validates datasets and handles Ctrl-C (`main.rs:36,84-97`). |
| `tinsley-blueprint` | Independent admin API and embedded React/TS UI | `tinsley-policy`, axum, argon2, sqlite-free JSON store | Owns admin files and checkpoints; direct Developer Mode save edits behind a TCP port probe. |
| `tinsley-tools` | CLI for manifest, guard, backup, restore, patch, tables, battle probe and replay | policy/protocol helpers | `tinsley-tools replay` plus `tools/capture/compare_replay.py` is the only replay-diff harness. |
| `tinsley-policy` | Pure reward-policy model/evaluator | serde only | Used by Blueprint and server reward hook; precedent for a shared pure crate. |

`[Verified]` Workspace manifest: `Cargo.toml:1-15`. Server production module sizes at baseline:
`gateway.rs` 13,677 lines, `systems_world.rs` 4,532, `progression_net.rs` 4,477,
`progression.rs` 3,987, `proto.rs` 3,663, `systems_store.rs` 2,487, `systems_gacha.rs` 2,044,
`systems_extras.rs` 2,016, `temp_team_state.rs` 1,947, `cases.rs` 1,490, `tasks.rs` 1,208,
`systems_net.rs` 1,056. Blueprint's largest files are `api_mail.rs` 1,125, `entities.rs` 978,
`services.rs` 897, `api_players.rs` 815, `api_archive.rs` 749, `api_welcome.rs` 628,
`api_monitor.rs` 612 and `lib.rs` 590.

### 2.2 Runtime boundaries

```
client / recorder
      |
      v
tinsley-server process (tokio multi-thread)
  ├─ HTTP directory/resource server (axum, default 8080)
  ├─ game gateway listener (TCP/UDP, default 40000)
  ├─ recorder mode when TINSLEY_GATE_FORWARD is set
  └─ per-connection tokio task: handshake -> session loop -> dispatch -> persistence
      |
      v
<data_dir> JSON files  <---- direct reads/writes ---- tinsley-blueprint process
      ^                                                 (loopback HTTP API/UI)
      |                                                 + checkpoint tooling
      +---- server startup validation of datasets, no save integrity scan
```

- `[Verified]` Startup loads datasets once into `OnceLock` tables and spawns HTTP and gateway
  tasks (`main.rs:73-97`). Dataset validation checks 16 required files and exits with code 2 on
  failure. Ctrl-C aborts tasks without flushing per-connection state.
- `[Verified]` Each accepted connection is a spawned `session` task (`gateway.rs:3875-3889`).
  All per-connection state is local; only files and the small set of process globals are shared
  between connections. There is no account ownership, session lock or revision check.
- `[Verified]` Blueprint and the game server are independent processes with independent
  lifecycles; the game server continues when Blueprint is down. Blueprint's admin state is
  file-based under `<data_dir>/blueprint` (or `TINSLEY_BLUEPRINT_DATA_DIR` when overridden) and
  it reads or rewrites game save files for dossiers, Developer Mode and archive operations.
- `[Verified]` Recorder mode uses the same binary with `TINSLEY_GATE_FORWARD` set and writes
  capture/log artifacts; it is not a database consumer.

### 2.3 Current persistence architecture in one view

The handover is the detailed source (`docs/architecture/PHASE-III-HANDOVER.md:82-132`,
`:136-185`, `:189-276`, `:279-366`). Summary:

| Area | Current verified behavior |
|---|---|
| Per-account files | About 20 filename families under `<data_dir>`: progression, progress, roster, team, legacy mail list, mail state, finalize journal, achievements, collection, interact, NPC interact, guide, world, login events, newbie, act task, unlock reads, story letters, affinity quest, legacy wallet/chars. |
| Shared files | Blueprint mail, mail history, Welcome template/ledger, reward policy/versions, economy profiles/active, sessions mirror, admins, audit log, backups, notify token, checkpoints. |
| Server write primitives | `progression::write_atomic` is the strongest: unique temp, fsync, one `.bak`, rename. Six other server writers are weaker; roughly 46 non-test `std::fs::write` sites remain. |
| Multi-file boundary | `progression_net::commit` writes bag, roster, state in that order with a best-effort rollback guard. It is not a transaction. Many reward paths bypass it and save files independently. |
| Recovery | Task finalization has a journal with login-time delta recovery. Mail saves claim state before rewards (duplicate-safe, loss-possible). Achievements save the claim last with ignored errors (duplicate-possible). There is no `.bak` fallback on load. |
| Concurrency | No per-account writer lock, no revision or lease, no single-owner data directory guard. `mail_state_lock` is one global mutex; Welcome ledger has its own global lock; Blueprint has one store mutex. |
| Blueprint | Reads game files directly, writes shared admin files and mutates game files in Developer Mode/Archive; only safety check is a TCP port probe. |

## 3. Server module map and dispatch

### 3.1 Module responsibilities

| Module | Main responsibility | Main coupling / seam |
|---|---|---|
| `gateway.rs` | Socket accept/session loop, handshake invoke, framing, dispatch, login, mail, push registry, side stores, finalization, session registry, Blueprint internal mail reader, many command arms | Owns `session()` and almost every mutable global; depends on all domain modules; calls `http_dir` and is called by `systems_extras` |
| `progression.rs` | Persisted `State` schema, atomic write primitive, load/migrate, roster/bag/wallet helpers, reward routing (`grant_items`), economy override and attributes | Mixes persistence, migration, gameplay rules and config; used by nearly every other module |
| `progression_net.rs` | Chain router entry, commit transaction over three core files, command handlers for progression; two direct `State::save` paths outside `commit` | `Ctx` is too narrow for post-processing; gateway adds callbacks after chain returns |
| `progress.rs` | `Progress` role/task/bag document, `file_for`, atomic save | Shares bag with `progression` and `progression_net`; two writers of same file shape |
| `systems_net.rs` | Network/session command handlers, some commit callers | Direct `State::save` at two sites; pushes frames through `Ctx` |
| `systems_extras.rs` | Side/gameplay operations, mail red-point callbacks | Live cycle to `gateway` through two mail reader functions (`:652,747`) |
| `systems_gacha.rs`, `systems_store.rs`, `systems_world.rs` | Gacha, store and world command handlers | Mostly on `commit` path; direct side-file writes exist (for example affinity quest) |
| `tasks.rs`, `cases.rs`, `temp_team_state.rs`, `proto.rs` | Task engine, case logic, temp-team state, message builders | `proto.rs` is domain-aware and imported by every layer; it is not a pure codec |
| `handshake.rs`, `mitm.rs`, `http_dir.rs`, `config.rs` | Gate handshake, recorder relay, Axum HTTP directory, environment config | `mitm.rs:27-101` duplicates framing crypto; `http_dir` and `gateway` depend on each other for notify token/call |

### 3.2 Dispatch flow

`[Verified]` The request path is:

1. `gateway::serve` binds and spawns one `session` task per connection (`gateway.rs:3789-3890`).
2. The session handles handshake, decrypts app frames and parses command ids.
3. The `progression_net::handle` chain tries `systems_net`, `systems_extras`, `systems_gacha`,
   `systems_store`, `systems_world`, then local handlers (`progression_net.rs:75-118`). The chain
   returns a handled/unhandled result and frames.
4. If unhandled, the large inline match in `gateway.rs:5863` executes the command arm.
5. The session loop appends deferred award frames, sends `extra` frames, then the reply, then
   `post_reply` frames (`gateway.rs:8812-8848`). Login uses an ordered `replies` vector
   (`gateway.rs:5448-5500`).

Consequence `[Verified]`: moving a command arm or changing a handler boundary can change
protocol-visible ordering or borrow scope. The future refactor must keep the extra/reply/post
order and the chain-router priority unchanged.

### 3.3 Per-connection state and shared state

`[Verified]` Session locals at `gateway.rs:3915-3962` include account, items, roster, team, task
state, `pstate`, achievements, wallet, character state, map/world state and pending frames.
Process-global state:

| State | Scope | Current protection |
|---|---|---|
| 20 dataset caches | read-only after startup | `OnceLock`, no lock |
| `mail_state_lock` | all accounts mail state | one global `Mutex` |
| `mail_push_registry` | account -> connection senders | global mutex |
| `admin_mail_cache` | parsed `blueprint/mail.json` | mutex + mtime/size check |
| `session_registry` | Blueprint sessions mirror file | mutex + 1s throttle |
| `PENDING_SUBREGION_FRAMES`, `UDP_SESS`, `SESSION` | runtime transport/frame state | process-local |
| `welcome_mail::ledger_lock` | whole Welcome ledger | global mutex |
| `reward_policy::policy_cache`, `economy_stamina_cache` | parsed config files | mutex + mtime/size |
| Blueprint `Store::lock` | all Blueprint state and file edits | process-local mutex |

No lock covers the three core gameplay files outside mail. `[Verified]`

## 4. Persistence seams and naming

### 4.1 Seven atomic/temp writers

`[Verified]` The server crate contains seven write mechanisms rather than one:

1. `progression::write_atomic` (`progression.rs:1340-1378`): unique `*.json.tmp.<pid>.<seq>`,
   `sync_all`, one `.bak`, rename, best-effort parent sync.
2. `save_mail_state` (`gateway.rs:1941-1966`): pid/nanos temp, rename, direct-write fallback, no
   fsync, no `.bak`.
3. `welcome_mail::write_atomic` (`welcome_mail.rs:127-140`): per-process temp name, write,
   rename, remove on error; no fsync, no `.bak`.
4. `write_finalize_journal` (`gateway.rs:9462-9468`): fixed `.json.tmp`, rename, no fsync.
5. `story_letters::save` (`story_letters.rs:58-65`): fixed `.json.tmp`, rename.
6. `affinity_quest::save` (`affinity_quest.rs:90-96`): fixed `.json.tmp`, rename.
7. `SessionRegistry::write_atomic` (`gateway.rs:2774-2810`): fixed `sessions.json.tmp`, rename,
   throttled.

All other side files use plain `std::fs::write`. No `.bak` is read back by any loader.

### 4.2 Account-name to path rules

`[Verified]` Four server rules coexist:

- Filter to ASCII alphanumeric, `_`, `-`, fallback to empty/default (`progress::file_for`,
  `progression::state_file`, `roster_file`, some legacy writers).
- Replace disallowed characters with `_` (collection, interact and NPC interact helpers).
- Interpolate the raw account string (mail state, guide, world, events, newbie, acttask).
- Blueprint's `is_safe_account` permits 1 to 96 characters `[A-Za-z0-9_-]`; Python checkpoint
  selection matches filename suffix/prefix families; Blueprint discovery has its own filter.
- `welcome_mail::account_has_existing_save` builds raw names including a legacy name no writer
  produces.

This is both a path traversal risk if a client can send separators or `..` and a correctness
risk where two spellings collapse to one file. `[Verified]` code facts; whether the stock client
can emit such names is `[Unresolved]`.

## 5. Coupling findings and risk register

| ID | Finding | Evidence | Class | Severity |
|---|---|---|---|---|
| A1 | `gateway.rs` is an 11,205-line production file owning transport, dispatch, session registry, mail, side files, finalization and Blueprint integration | `gateway.rs:32-11040` | Verified | High |
| A2 | `session()` is one 4,977-line async function with a 143-arm inline match and 23 nesting levels | `gateway.rs:3892-8868`, `:5863`, `:8787` | Verified | High |
| A3 | Dispatch is split between the chain router and inline match; chain result post-processing lives in transport file | `gateway.rs:5599-5862`, `progression_net.rs:75-118` | Verified | High |
| A4 | `progression.rs` mixes persisted schema, file naming, atomic write, migration, reward routing, attribute math and economy config | `progression.rs:18-2910` | Verified | High |
| A5 | Seven server atomic-write implementations and four path-sanitizer rules | section 4.1-4.2 | Verified | High |
| A6 | Cycle `systems_extras -> gateway` exists for two mail reader functions | `systems_extras.rs:652,747` | Verified | Medium |
| A7 | Cycle `gateway <-> http_dir` exists for notify token and notify call | `gateway.rs:3796`, `http_dir.rs:192` | Verified | Low |
| A8 | `proto.rs` is domain-aware and references `attributes`, `progression`, `systems`; it cannot be a shared pure codec unchanged | `proto.rs` imports (6 attributes, 3 progression, 2 systems) | Verified | Medium |
| A9 | `mitm.rs` duplicates handshake framing crypto instead of reusing `handshake.rs` | `mitm.rs:27-101` vs `handshake.rs:180-230` | Verified | Low |
| A10 | `Ctx` omits achievement, wallet, team, map-task and unlock state needed by post-processing, forcing gateway callbacks | `progression_net.rs:60-73` | Verified | Medium |
| A11 | Account-file naming and discovery have three independent implementations (server, Blueprint, Python) | section 4.2 | Verified | Medium |
| A12 | All persistence is inline on Tokio workers; no lock covers the core files | handover 5.1-5.5; `gateway.rs:3892-3962` | Verified | High |
| A13 | `tinsley-server` has no library target, so module boundaries cannot be tested from outside | `Cargo.toml:7-9`, absence of `tests/` | Verified | Medium |
| A14 | Whether the real client can send an account string outside the safe set is unknown | handover section 19 | Unresolved | Medium |
| A15 | No account-scoped ownership, revision or single-owner data-directory guard | handover 5.3-5.4; `ALPHA-PERSISTENCE-BOUNDARY.md` | Verified | High |
| A16 | Existing behavioral replay coverage is limited to captured commands; canonical replay corpus unconfirmed | `tinsley-tools` replay + `compare_replay.py`; not measured here | Unresolved | Medium |

## 6. Blueprint and tooling dependency audit

`[Verified]` Blueprint is coupled to legacy JSON in three ways with different risk:

1. It writes files the server reads: `blueprint/mail.json`, `welcome_mail.json`,
   `reward_policy.json`, `economy_active.json` (`api_mail.rs:914`, `api_welcome.rs:86-108`,
   `api_rewards.rs:27-29`, `api_economy.rs:263`) without a shared transaction or change
   protocol beyond mtime/size caching and a loopback notify hint.
2. It reads server-owned state by parsing files: account discovery/dossier from
   `prog_*`, `progress_*`, `progress_*_chars.json`, `progress_*_team.json`,
   `mail_<account>.json` (`data.rs:56-166`, `api_players.rs:318-572`), Welcome ledger stats
   (`api_welcome.rs:227-241`) and live sessions from `blueprint/sessions.json`
   (`data.rs:347-371`).
3. It mutates game saves directly in Developer Mode and Archive after a TCP port probe
   (`api_players.rs:586-595,597-716,726-815`; `api_archive.rs:466-647,656-749`).

Ownership summary at baseline:

| Artifact | Writer | Blueprint read/write | Server read/write |
|---|---|---|---|
| `prog_*`, `progress_*`, roster, team, side files | Server | Read dossier; Developer Mode rewrites wallet/items | Read/write |
| `mail_<account>.json` | Server | Read claim status | Read/write |
| `blueprint/mail.json`, `mail_deliveries.json` | Blueprint | Read/write | Server reads `mail.json` |
| `blueprint/welcome_mail.json` | Blueprint | Read/write | Server reads active template |
| `blueprint/welcome_deliveries.json` | Server | Read-only stats | Server read/write |
| `blueprint/reward_policy.json`, economy profiles/active | Blueprint | Read/write | Server reads active policy/economy |
| `blueprint/sessions.json` | Server | Read | Server write |
| `blueprint/admins.json`, `audit.jsonl`, `backups/` | Blueprint | Read/write | None |
| `checkpoints/<name>/` | Blueprint and `checkpoint_manager.py` | Read/write | Not involved |
| `data/*.json` authored datasets, catalog artifacts/assets | Tools/operator | Read | Server reads datasets |

Key verified findings (details also reflected in
`PHASE-III-TARGET-ARCHITECTURE.md` section 5.6 and `PHASE-III-IMPLEMENTATION-PLAN.md`):

- Blueprint and server resolve shared files from different roots when
  `TINSLEY_BLUEPRINT_DATA_DIR` is set: mail/welcome use `data_dir/blueprint`, while policy,
  economy, admins and audit use `bp_dir` (`config.rs:118-120,220-222`;
  `api_welcome.rs:86-88,227-241`; `acceptance_env.py:20-21,953-962`).
- Archive restore does not verify checkpoint hashes although `SECURITY-MODEL.md:67-69` says
  it does; clone verifies at `api_archive.rs:513-617`, restore copies at `:656-749`.
- Protection rules differ in four places: Blueprint name substrings `pre_blueprint`,
  `tester5`, `protected` (`api_archive.rs:18-21`), Blueprint manifest `protected` override
  including `false` clearing (`api_archive.rs:25-33`), Python `tester1`..`tester4`
  (`checkpoint_manager.py:27`), and ADR-003's union rule (`ARCHITECTURE-DECISIONS.md:154-156`).
  Blueprint has no `tester1`..`tester4` rule; manifest `protected:false` can downgrade
  name protection; new manifests never write `protected`.
- Blueprint and Python checkpoint selectors both match by filename suffix/prefix and can pull
  another account's file when names share suffix/prefix (`bob` vs `qa_bob`, `ann` vs
  `ann_extra`); Blueprint also captures dot-temp files because its selector lacks a `.json`
  end filter (`data.rs:168-180,213-237`; `checkpoint_manager.py:37-49`).
- `verify_checkpoint_dir` checks only manifest-listed files: extra files ignored,
  `SHA256SUMS.txt` not checked, manifest self-hash not checked, size check skipped when
  manifest size is 0 (`api_archive.rs:264-322`).
- Blueprint create does not refuse pending `txn_*_finalize.json`, does not validate JSON and
  does not probe gateway; Python create does first two (`api_archive.rs:325-410`;
  `checkpoint_manager.py:151-159`). Blueprint restore has no rollback on partial failure
  (`api_archive.rs:707-726`).
- Admin mail send writes `mail.json`, `mail_deliveries.json` and audit in separate calls
  (`api_mail.rs:829-981`); mail claim read-back scans each recipient's `mail_<account>.json`
  (`api_mail.rs:999-1015,1060-1125`). Welcome template activation and server entitlement are
  separate writes (`ADR-013`; `api_welcome.rs:300-470`).
- Blueprint admin store has one process-local `Store::lock`, audit without tamper evidence,
  audit ids derived from file at startup; admin sessions are process memory only (`store.rs:29-51,111-140`;
  `auth.rs:252-266`). Audit role docs disagree: code requires `admin`
  (`api_misc.rs:358-363`), SECURITY-MODEL lists `gm`, API-CONTRACT lists owner/admin.
- Code applies reward policy at three server sites (`gateway.rs:1648,1877,9510`) while
  ADR-005/ADR-008 say server application is deferred; Blueprint still reports preview-only in
  places. Append a superseding ADR, do not silently rewrite ADR history.
- The game server does not read Blueprint admins, audit, delivery history, checkpoints or
  metrics; Blueprint can be offline without stopping gameplay. `[Verified]` This property must
  be preserved in the target architecture.

`[Proposal]` Immediate data-safety fixes independent of the database are listed as P0-02 to
P0-08 in `PHASE-III-IMPLEMENTATION-PLAN.md` and E-01 to E-06 in `PHASE-III-ARCHITECTURE-AUDIT.md` section 6:
restore hash verification, unified protection predicate, selector collision fix, pending
journal/JSON checks, single path resolver, audit role docs, and server-owned admin command
surface for game-state writes.

## 7. Structural risks that Phase III must not inherit

- `[Risk]` Extracting code without an account-scoped writer gate would only move the existing
  last-writer-wins race into more files; source structure is not a substitute for ownership.
- `[Risk]` Consolidating the four account-name rules before choosing the account identity model
  would silently change paths for existing saves; keep per-call `PathRule` semantics until the
  account model decision lands.
- `[Risk]` Turning `proto.rs` into a shared crate before separating domain-aware builders from
  pure field codecs would pull gameplay types into the shared boundary or break the recorder.
- `[Risk]` Making `tinsley-server` a library or splitting `session()` without replay and golden
  ordering tests would risk protocol-visible changes.
- `[Risk]` Blueprint importing server internals to reach storage would violate ADR-001's
  independent-service boundary. A shared persistence crate and database views/commands are the
  allowed seam.

## 8. Audit limits and unresolved items

- `[Unresolved]` Whether a canonical recorder capture exists for replay gating, or whether one
  must be selected from local recordings before refactoring.
- `[Unresolved]` Whether any test or operator command depends on fixed temp names
  (`<file>.json.tmp`); Blueprint and Python discovery filters appear to exclude them, but this
  was not enumerated for every writer.
- `[Unresolved]` How many `proto.rs` functions are domain-aware versus pure codec; only the
  crate imports were counted.
- `[Unresolved]` Whether the replay harness covers every command arm in the inline table; a
  capture-driven gate is only as broad as its capture.
- `[Assumption]` `cargo test --workspace` is green at the baseline (378 passed per Phase II
  closure); this audit did not rerun the suite, and the full workspace verification is recorded
  in `docs/blueprint/PHASE-II-CLOSURE.md`.
- `[Verified]` No implementation, database, service, save file, checkpoint or protected
  deployment was modified by this audit.

## 9. Grouped source index

- Workspace: `Cargo.toml`; `crates/tinsley-server/Cargo.toml`,
  `crates/tinsley-blueprint/Cargo.toml`, `crates/tinsley-policy/Cargo.toml`,
  `crates/tinsley-tools/Cargo.toml`.
- Server runtime and dispatch: `crates/tinsley-server/src/main.rs`, `config.rs`, `gateway.rs`,
  `handshake.rs`, `mitm.rs`, `http_dir.rs`, `proto.rs`, `progression_net.rs`,
  `systems_net.rs`, `systems_extras.rs`, `systems_gacha.rs`, `systems_store.rs`,
  `systems_world.rs`.
- Server persistence: `crates/tinsley-server/src/progression.rs`, `progress.rs`,
  `welcome_mail.rs`, `reward_policy.rs`, `achievements.rs`, `story_letters.rs`,
  `affinity_quest.rs`.
- Blueprint and tools: `crates/tinsley-blueprint/src/`, `crates/tinsley-tools/src/`,
  `tools/capture/checkpoint_manager.py`, `tools/capture/acceptance_env.py`.
- Accepted documents: `docs/architecture/PHASE-III-HANDOVER.md`,
  `docs/architecture/ARCHITECTURE-DECISIONS.md`, `docs/architecture/PHASE-II-AUDIT.md`,
  `docs/ALPHA-PERSISTENCE-BOUNDARY.md`, `docs/blueprint/PHASE-II-CLOSURE.md`,
  `docs/blueprint/VERIFICATION.md`.

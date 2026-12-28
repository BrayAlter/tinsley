# Phase II architecture audit

Status banner: baseline audit before implementation at `ab2392a`. It is retained
as the design record and is superseded as a description of current state by
`docs/ARCHITECTURE-INDEX.md`, `docs/architecture/ARCHITECTURE-DECISIONS.md`,
`docs/architecture/PHASE-III-HANDOVER.md`, and the Phase II closure documents
under `docs/blueprint/`.

Date: 2026-12-27
Branch: `feature/phase-ii-blueprint`
Audit baseline: `ab2392a` (`docs: record pre-blueprint real-client acceptance results`, 2026-12-27 14:44:29 +0800)
Verified code baseline: `7779935` (code `a115068`), ancestor of `ab2392a`; tag `pre-blueprint-verified-7779935` resolves to `7779935`

Scope: read-only architecture audit of the existing Rust server, capture/deploy tools, checkpoint
tooling and recorder GUI, to ground the Phase II Blueprint design and decisions. No code, data or
existing docs were modified by this audit.

Method: direct reads of the tree at `ab2392a`. All `file:line` citations refer to that commit, not to
the working tree (concurrent Phase II work adds `crates/tinsley-blueprint` and modifies
`gateway.rs`, `proto.rs` and the Cargo manifests; line numbers there have already shifted). Runtime
facts were not re-measured; verification figures are quoted from
`docs/TINSLEY-PRE-BLUEPRINT-QA-REPORT.md` and `docs/blueprint/PHASE-II-CHECKLIST.md`.

Evidence boundary:
- At `ab2392a` the workspace has two crates only: `crates/tinsley-server` (44,929 lines across 29
  source files) and `crates/tinsley-tools` (2,292 lines). No `tinsley-blueprint` crate exists yet.
- `docs/blueprint/API-CONTRACT.md` and `docs/blueprint/PHASE-II-CHECKLIST.md` are untracked inputs at
  the baseline and describe the intended Blueprint backend, API and P0-P3 scope. This audit treats
  them as requirements, not as implemented behaviour.
- The live private server remains the verified `7779935` binary while Phase II is developed on
  isolated ports (checklist lines 3-6).

## 1. Module inventory and responsibility map

Server sources total 44,929 lines. Counts below are `wc -l` at `ab2392a`.

| Module | Lines | Responsibility | Key symbols (baseline lines) |
| --- | ---: | --- | --- |
| `gateway.rs` | 11,057 | TCP accept, per-connection handshake and dispatch, inline protocol handlers, progress/task/mail/collection flows, finalize journal | `serve` 2878, `session` 2976, `save_progress` 106, `grant_reward_list` 1517, `collection_grant_list` 1814, `claim_mail_items` 1913, `grant_drop` 2216, `finalize_finished_tasks` 8434, `recover_finalize_journal` 8604, `mailbox` 9638 |
| `progression_net.rs` | 4,477 | Shared progression/economy command router and multi-file transaction owner; GM chat command | `Ctx` 60, `handle` 75, `commit` 383, `gm_command` 2769 |
| `systems_world.rs` | 4,421 | Housing, affinity, expose, coffee, talents, urban memory, constellation, intel, letters, exchanges, blind box | `handle` 12, `house_claim_income` 369, `affinity_reward` 1049, `coffee_claim` 1798, `constellation_active` 2211 |
| `proto.rs` | 3,437 | Protobuf field codec, message builders, command constants | `CMD_CS_MAIL_GET_LIST` 2071, `CMD_CS_MAIL_RECV_ONE` 2110, `CMD_SC_MAIL_ADD_DEL` 2109 |
| `progression.rs` | 3,270 | `progression.json` table access, account `State` schema, atomic writes, reward routing, bag/roster helpers | `state_file` 1195, `write_atomic` 1203, `State::load` 1428, `State::save` 1452, `roster_file` 1774, `save_bag` 1790, `grant_items` 1800 |
| `systems_store.rs` | 2,487 | In-game store, charge catalog, month card and big month card; service-time period resets | `handle` 13; store 24050/24053, big card 24150-24162; local-service period keys |
| `systems_gacha.rs` | 2,023 | Gacha pools, draw, rebate and self-select; probabilities from `data/gacha_rules.json` | `RULES` 80, `handle` 116 |
| `temp_team_state.rs` | 1,947 | Persistent temporary-team source stack and wire transitions, stored inside `progression::State` | `TempTeamState` 90, `activate_source` 632, `sync_map_entry_ctx` 978 |
| `systems_extras.rs` | 1,727 | Activities, daily missions, red points, limits, settings, guide reads, shared event counters | `handle` 25, `event_add` 71, `event_value` 97, `active_redpoints` 641 |
| `cases.rs` | 1,490 | Case catalog and clue/stage/publish helpers | `init` 70, `load` 77, `complete_task_stage_with_changed` 458, `grant_clues_atomic` 526 |
| `tasks.rs` | 1,208 | Quest-main task tables, `TaskState`, step/action engine | `TaskEngine::load` 226, `TaskState` 105, `on_action_update`, `on_enter_map` |
| `systems_net.rs` | 1,056 | Profile, level rewards, sign-in, sign gift; defers to `systems_extras` | `handle` 32 |
| `systems_gacha_integrity_tests.rs` | 789 | Gacha integrity tests | test module |
| `mitm.rs` | 661 | Recording relay; same binary runs as MITM when `TINSLEY_GATE_FORWARD` is set | `run` 336, `REC_CONTROL_PATH` 254, pause control 269 |
| `tmp_teams.rs` | 527 | Authored story and map temporary-team tables | `TmpTeams::load`, `MapTmpTeams::load` |
| `story_letters.rs` | 449 | Task-triggered story letter delivery and store | `LetterStore` 18, `store_path` 45, `deliver_for_task` 178 |
| `http_dir.rs` | 404 | HTTP directory, server info, hot-update manifest, notices | `router` 37, `manifest_is_safe` 175, `query_version_res` 254, `serve` 353 |
| `battle_codec.rs` | 395 | Encrypted battle row codec | loader and row encoding |
| `affinity_quest.rs` | 385 | Affinity quest quota store and gift consumption | `store_path` 77 |
| `attributes.rs` | 362 | Temporary-character attribute profiles | `init`, `TEMP_PROFILES` 29 |
| `achievements.rs` | 345 | Achievement engine, state and claim validation | `Engine::load` 35, `State::load` 107, `State::save` 139, `claim_valid` 277 |
| `item_spend.rs` | 322 | Authored item-pair cost parsing and atomic spend | `parse_cost_report`, `spend` |
| `unlock.rs` | 311 | Unlock condition/feature evaluation | `event_met`, `evaluate` |
| `systems.rs` | 309 | `gameplay.json` table loader and row helpers | `init` 18, `tables` 36, `drops` 222, `day_key` 214 |
| `progress.rs` | 286 | Role identity/map/task/bag file format and atomic save | `Progress` 26, `file_for` 55, `save_path` 75 |
| `handshake.rs` | 263 | X25519 handshake, frame seal/open | frame and session key helpers |
| `patrol.rs` | 246 | Patrol monster cluster data | `clusters` 22 |
| `main.rs` | 182 | Startup validation, module init, HTTP + gateway tasks | `main` 35, `validate_critical_data` 98 |
| `config.rs` | 93 | `TINSLEY_*` environment configuration | `Config` 7, `from_env` 45 |

Non-Rust components:
- `crates/tinsley-tools` (2,292 lines): `main.rs` 823, `probe.rs` 931, `tables.rs` 538. Native probe/table
  and patch tooling built from the same workspace.
- `tools/capture` (78 Python files): data generators, loopback test suites, `checkpoint_manager.py`
  (477 lines), `deploy_private.py` (152), `recording_preflight.py` (425), `check_resource_service.py`
  (103), `gameplay_report.py` (652), `recorder_soak.py` (189), plus per-system tests.
- `tools/recorder-gui` (8,449 lines C#): WinForms control app for the recorder and private server.
  `Engine.cs` 2,457 (with `ChildProcess` 68 and `RecorderEngine` 270), `Compatibility.cs` 1,062,
  `Tests.cs` 1,159, `MainForm.cs` 924, `Monitor.cs` 519, `Dialogs.cs` 484, `Json.cs` 583,
  `Session.cs` 226, `Theme.cs` 157, `Program.cs` 146.
- `docs/ROADMAP.md` still describes an earlier Python server with SQLite and an admin HTTP API. Neither
  exists in the Rust tree; treat that document as historical and do not use it as an architecture
  reference.

## 2. Runtime topology and lifecycle

### 2.1 Startup and services

`crates/tinsley-server/src/main.rs`:
- `main` 35: reads `TINSLEY_*` config (`Config::from_env`, `config.rs:45`).
- `validate_critical_data` 98: parses 16 required datasets (`gameplay.json`, `progression.json`,
  `tasks.json`, `drops.json`, `case_catalog.json`, `collection.json`, `expose.json`, `npcs.json`,
  `patrol_monsters.json`, `wind_roads.json`, `business_rewards.json`, `case_publish_tasks.json`,
  `tmp_teams.json`, `temporary_characters.json`, `battle_attributes.json`, `unlock.json`) and exits
  with code 2 on any failure (71-75). Missing or empty datasets fail closed.
- Initializes process-global tables once: `progression::init` 76, `cases::init` 77, `systems::init` 78.
- Spawns `http_dir::serve` 80-85 and `gateway::serve` 87-90 as two tasks in one process; aborts both on
  Ctrl-C 93-95. There is no supervisor, health endpoint or graceful drain.

Two-process operating model (see `tools/capture/deploy_private.py`):
- Process 1 (private server): `tinsley-server`, owns the internal game gate (41000 in the deploy
  script), advertises the client-facing gate port (40000), and serves the HTTP directory/resource
  service (8080).
- Process 2 (recorder): the same `tinsley-server.exe` launched with `TINSLEY_GATE_FORWARD` pointing at
  the internal gate. `gateway::serve` 2951-2955 then routes accepted sockets to `mitm::run` instead of
  `session`. In the deploy script it listens on the client-facing gate port (40000) and serves HTTP on
  18080 for recorder/asset traffic.
- Blueprint is specified as a third, independent process on `127.0.0.1:8787`
  (`docs/blueprint/API-CONTRACT.md:3-5`).

### 2.2 Gateway connection lifecycle

`gateway.rs`:
- `serve` 2878 loads all dataset caches into `OnceLock` statics (2881-2910), binds
  `TcpListener::bind((gate_host, gate_port))` 2937, and accepts in a loop 2959. Each connection gets a
  monotonic id (`SESSION` 32) and a `tokio::spawn`ed `session` task 2970-2972.
- `session` 2976: per-connection state is entirely local stack state: handshake keys, sequence counters,
  `account` 3002, `items` 3005, `task_state` 3015, `pstate` 3022, `roster`, `team`, `ach`, `wallet`,
  map state and pending award frames. It creates a dump file `gate-<stamp>-<n>.bin` and writes/flushes
  every received chunk (3050-3051).
- Outer read loop 3045-3046; frame parsing `handshake::parse_frame` 3067; handshake messages
  3077-3142; `MT_DATA` 3143 decrypts, enforces receive sequence order, and appends every plaintext
  frame to `log_dir/data.log` (3155-3164) with synchronous open/write per frame.
- App envelope dispatch: `progression_net::handle` 4671 for registered commands; the fallback inline
  `match env.cmd` starts at 4920 for map, task, collection, guide, mail, achievement, team and newbie
  packets.
- Login: `CMD_CS_ACCOUNT_LOGIN` 4921 takes the account string directly from the client payload field
  (`proto::field_bytes(&f, 1)`, 4923-4924). There is no credential, token or account-existence check.
  The account is stored on the connection and in the UDP session table (`UdpSess.account`, 2746-2755,
  4925-4927). It then loads `progress_<account>.json` (4933 onward), migrates/loads progression state
  (`load_or_migrate`, 5198), loads achievements (5200) and runs login recovery including
  `recover_finalize_journal` 5212.
- Disconnect: read loop breaks on `Ok(0)` and the task ends (3047). The last state is whatever the
  mutation paths saved; there is no disconnect flush hook beyond UDP session cleanup.

### 2.3 Shared state ownership and concurrency

- Dataset caches are immutable after startup: `gateway.rs` statics 32-47, 138-313, 718, 778, 973,
  1019, 1090 (`TASK_ENGINE`, `TMP_TEAMS`, `MAP_TEAMS`, `UNLOCK_TABLES`, `NPCS`, `PAK_KEYS`,
  `BATTLE_ROWS`, `BATTLE_TEMPLATES`, `ACH_ENGINE`, `ITEM_SHOW`, `ITEM_RARE`, `MOTIVE_IDS`,
  `COLLECT_BLOCK`, `COLLECT`, `COLLECT_CFG_DROPS`, `COLLECT_RUNTIME`, `EXPOSE`, `DROPS`,
  `NEWBIE_TABLES`, `ACT_TASKS`); `progression.rs:18` `TABLES`; `systems.rs:11` `GAMEPLAY` and 12
  `DATA_DIR`. Editing a dataset or policy file on disk has no effect until the process restarts.
- Mutable process-wide state is limited to: `PENDING_SUBREGION_FRAMES` `Mutex<HashMap<String, Vec<..>>>`
  973-975, `UDP_SESS` `Mutex<HashMap<u64, UdpSess>>` 2746-2752, the `SESSION` counter 32, and
  recorder control atomics in `mitm.rs` 254-255.
- There is no account-to-connection registry and no online-player set. Multiple connections may log
  in with the same account string. Each holds its own in-memory `pstate`, `items`, `roster` and
  `task_state`; last writer wins. `progression_net::commit` explicitly states it is not an
  overlapping-session fix (376-382).
- An external writer (Blueprint or a script) editing `prog_<account>.json` while a gateway session is
  live is unsafe: the live session will later save its stale in-memory copy over the edit, or commit
  will roll back based on bytes it wrote. This is the core reason v1 direct edits require the gateway
  to be stopped (see ADR-003).

### 2.4 Blocking operations

The gateway is a Tokio multi-thread runtime but all persistence is synchronous `std::fs` inside async
tasks, and there is no `spawn_blocking` anywhere in the server crate:
- Per-connection dump write + flush on every receive (3050-3051) and synchronous append to
  `log_dir/data.log` per data frame (3160-3164).
- `save_progress` 106 and `progression::write_atomic` 1203 run temp create, write, `sync_all` (1216),
  `.bak` copy, rename and (Unix) parent sync inside request handling.
- `progression_net::commit` 383 performs up to three such saves per mutating request, plus reads for
  rollback snapshots.
- `systems_store`, `systems_gacha`, `systems_extras`, `systems_world` and `progression_net` all call
  these synchronously; grep shows 72 `std::fs`/`fs::` sites in `gateway.rs` and 62 in
  `progression_net.rs`.
- Measured effect from the pre-blueprint QA report: 1,861 request/reply pairs had server latency p50
  2.8 ms, p95 47 ms, p99 83 ms; reward-bearing claims took 23-43 ms because of persistence
  (`docs/TINSLEY-PRE-BLUEPRINT-QA-REPORT.md`, QA-007; `docs/qa/QA-007-latency-and-anomalies.md`).
  This is acceptable for the current player count but is a hard constraint for adding blocking admin
  work to this process. Keeping Blueprint in its own process avoids competing for gateway worker
  threads.

## 3. Persistence and transaction model

### 3.1 Account file inventory

Per-account state is file-based JSON under `TINSLEY_DATA_DIR`. Filenames are derived from the account
string with a simple sanitizer.

| Pattern | Contents | Writer | Atomic? |
| --- | --- | --- | --- |
| `prog_<account>.json` | `progression::State`: wallet, currencies, chars, motives, equipment, dungeon, store limits, activity/daily, side tasks, temp team, claim ledgers, etc. | `State::save` (`progression.rs:1452`) via `write_atomic` | Yes |
| `progress_<account>.json` | `progress::Progress`: role identity, map id, main task state, bag items | `Progress::save_path` (`progress.rs:75`, `write_atomic` at 78); bag part by `save_bag` (`progression.rs:1790`) | Yes |
| `progress_<account>_chars.json` | Owned character roster | `save_roster_file` (`progression.rs:1783`) via `write_atomic`; legacy `save_roster` (`gateway.rs:9630`) uses `std::fs::write` | Mixed |
| `progress_<account>_team.json` | Team slot/members/gems | `save_team` (`gateway.rs:9923`) | No (`std::fs::write`) |
| `progress_<account>_mails.json` | Legacy claimed mail id list | `save_claimed_mails` (`gateway.rs:9671`) | No |
| `mail_<account>.json` | `MailState {claimed, deleted, delivered}` | `save_mail_state` (`gateway.rs:1872`) | No (`std::fs::write`) |
| `ach_<account>.json` | Achievement completion, claims, progress, finish times | `achievements.rs:139` `State::save` | No (`std::fs::write`) |
| `collect_<account>.json` | Collection container/child state, allocator | `save_collect_state` (`gateway.rs:568`) | No |
| `interact_<account>.json` | Puzzle/maze interact state | `save_interact_state` (`gateway.rs:604`) | No |
| `npc_interact_<account>.json` | NPC interaction records | `gateway.rs` loader/saver 657-696 | No |
| `guide_<account>.json`, `world_<account>.json` | Guide reads; world savepoints, teleports, subregions | `save_guide_store` 882, `save_world_state` 946 | No |
| `newbie_<account>.json`, `acttask_<account>.json` | Newbie and activity-task progress | `save_newbie_state` 1349, `save_acttask_state` 1480 | No |
| `events_<account>.json` | Login day count | `touch_login_days` (`gateway.rs:1134`) | No |
| `unlock_read_<account>.json` | Read unlock notifications | `save_unlock_read` 98 | No |
| `story_letters_<account>.json` | Delivered story letters | `story_letters::save` (`story_letters.rs:58`) | tmp + rename, no fsync or `.bak` |
| `affinity_quest_<account>.json` | Affinity quest quotas | `affinity_quest.rs:77` | No |
| `txn_<account>_finalize.json` | Task finalization journal | `write_finalize_journal` (`gateway.rs:8420`) | tmp + rename, no fsync |

Filename sanitizers are not uniform: most use `filter(alphanumeric | '_' | '-')` (`progress.rs:55`,
`progression.rs:1195`, `gateway.rs:8411`), while `interact_state_path` (`gateway.rs:589`) replaces other
characters with `'_'`. Blueprint must reuse the server's actual rule per file type or refuse accounts
whose names would not round-trip identically.

### 3.2 Atomic write primitive

`progression::write_atomic` (`progression.rs:1203-1239`):
- Creates parent directories; writes a process-unique temp file
  `*.json.tmp.<pid>.<seq>` (`TMP_SEQ` 1205, 1212-1213); calls `write_all` then `sync_all` (1216).
- Copies the existing target to `*.json.bak` (1222-1228) before the rename.
- `std::fs::rename` replaces the target (1229-1233); removes temp on failure.
- Best-effort parent directory fsync on Unix (1235-1240).
- Unit tests cover overwrite, `.bak` previous generation, concurrent writers and concurrent readers
  never observing partial JSON (`progress.rs` tests 117-285; `progression.rs:3243`).
- Limits: not crash-consistent across files, one `.bak` generation, and on Windows a reader opening
  the target can race with rename (the tests pass on this host, but Blueprint should still retry reads
  on transient sharing errors).

### 3.3 Three-file transaction (`progression_net::commit`)

`commit` (`progression_net.rs:383-558`) is the transaction owner for progression/economy handlers:
- Inputs: new `State`, bag items, roster, frames, `bag_changed`.
- Snapshots `progress_<account>.json` and `progress_<account>_chars.json` before writing.
- Order: bag first (`save_bag`), roster second (`save_roster_file`), state last (`State::save`) as the
  commit record carrying `rewards_claimed`, stamina and claim ledgers.
- On ordinary I/O error it rolls back only files written by this call whose bytes still equal its
  output (`restore_if_unchanged`, 404-441); failed saves never rewrite the target.
- Doc comment 376-382 explicitly disclaims cross-file atomicity, crash consistency and overlapping
  sessions. `#[cfg(test)]` failpoints (`commit_test_point` 574, tests 3902-4470) cover mid-commit
  failures.
- Audit finding: this is stronger than the ad-hoc multi-file saves in `gateway.rs`, which are not
  transactionally protected (see 4.1).

### 3.4 Finalize journal and recovery

- `FinalizeJournal` / `FinalizeJournalEntry` / `FinalizeDropEntry` (`gateway.rs:8391-8413`), path
  `txn_<account>_finalize.json` (8411).
- `write_finalize_journal` 8420 writes tmp + rename without fsync.
- `finalize_finished_tasks` 8434: refuses to grant anything if the journal cannot be written (fail
  closed, 8493-8498), records pre-grant bag counts for stackables, records unique storage items as
  presence-based, writes successors, then grants via `grant_items` reason 9 and marks
  `pstate.task_finish_claimed` (ledger). Journal removed only after bag, roster and state saves all
  succeed.
- `recover_finalize_journal` 8604 runs at login (5212): grants only the missing delta for stackables,
  checks unique storage by presence (uses `task_reward_present`, 1560), never duplicates successors for
  already-claimed tasks, and keeps the journal when any save fails.
- `checkpoint_manager.py` deliberately excludes `txn_*.json` from snapshots (lines 44-47) and refuses
  to snapshot an account with a pending journal unless `--allow-pending` (152-155).

### 3.5 Persistence gaps relevant to admin mutation

1. Many account side files are written with `std::fs::write` (truncate + write). A crash or concurrent
   reader can observe partial JSON. This includes `ach_<account>.json`, `mail_<account>.json`,
   `progress_<account>_team.json`, collection/interact/newbie/acttask/world/guide/events files.
2. Mail state is split across two ledgers: `mail_<account>.json` (`claimed/deleted/delivered`,
   `gateway.rs:1841-1880`) and the legacy `progress_<account>_mails.json`
   (`load_claimed_mails` 9664, `save_claimed_mails` 9671). `load_mail_state` falls back to the legacy
   list only when `claimed` is empty (1866-1868).
3. Gateway reward paths outside `commit` save state, bag and roster in separate calls without
   rollback (`grant_reward_list` 1532-1538, `collection_grant_list` 1830-1836, `grant_drop` 2235-2241,
   `claim_mail_items` 1986-1994, `reward_task_server_action` 1616-1641, achievement claim 7355-7370).
4. No lock file or per-account ownership marker exists. Only conventions prevent two writers.
5. The checkpoint tool and Blueprint would share the data directory. There is no advisory locking in
   the server, so Blueprint must enforce offline gating itself and should create checkpoints before
   any direct write.

## 4. Reward and mutation pathways

### 4.1 Inventory

All item/currency/character grants route through `progression::grant_items` (`progression.rs:1800`),
which dispatches on item `UseType` (`progression.rs:1816-1900`): 9 currency (`add_money` + money
update), 10 team/world exp, 6 character (roster + newcomer), 7 motive, 13 equipment, otherwise stack
count in the bag. It appends award and change frames to the caller list.

| Pathway | Entry point | Grant call | Persistence | Transactional |
| --- | --- | --- | --- | --- |
| Task completion drops | `finalize_finished_tasks` `gateway.rs:8434` | `grant_items` 8533, reason 9, show 2 | journal + bag + roster + state via save_* | Journaled; not `commit` |
| Task server-target rewards | `reward_task_server_action` 1588 | `grant_items` 1623, reason 10, show 1 | bag, roster, then ledger state (1616-1641) | No |
| Generic drops | `grant_drop` 2216 | `grant_items` 2233, reason 9, show 2 | state, bag, roster separately 2235-2241 | No |
| World collection | `collection_operate` 2266 -> `collection_grant_list` 1814 | `grant_items` 1829, reason 12, show 1 | state, bag, roster separately 1830-1836 | No |
| Mail claim | `claim_mail_items` 1913 (20604/20610) | special-case UseType 0/9 and item 11051011; other types `grant_items` 1972 reason 23 | mail state, state, bag, roster separately 1986-1994 | No |
| Achievement claim | `CMD_CS_ACHIEVEMENT_CLAIM` 7329; `ach.claim_valid` 7336 | `grant_items` 7345, reason 16, show 1 | state, progress, then `ach.save` 7370 (each non-atomic) | No |
| Store purchase / big card | `systems_store::handle` 13; store buy 24053, big card 24155/24157 | `grant_items` 437, 801 reason 138 | `progression_net::commit` | Yes (commit) |
| Gacha | `systems_gacha::handle` 116 | `grant_items` 536, 846, 934, 967 reason 18 | `commit` | Yes (commit) |
| Profile level rewards, sign-in, sign gift | `systems_net::handle` 32 | `grant_items` 159, 332, 482 reasons 112/32 | `commit` | Yes |
| Activities, daily, red points | `systems_extras::handle` 25 | `grant_items` 424, 476, 616 reasons 16/1 | `commit` | Yes |
| World systems (house, affinity, coffee, blind box) | `systems_world::handle` 12 | `grant_items` 521, 615, 1108, 1766, 1821 reasons 1, 65, 97, 98 | `commit` | Yes |
| Progression handlers | `progression_net::handle` 75 | `item_use` 946/1003, `shop_buy` 1978, dungeon/business 1540-1543, 1740, motive recycle | `commit` | Yes |
| GM chat command | `gm_command` `progression_net.rs:2769` (cmd 104) | `grant`, `addmoney`, `addequip`, `addmotive`, `setlevel`, `setbreak`, `setworld`, `setteam`; `grant_items` 2805 reason 1 | `commit` 2887 | Yes |
| Task step scripted characters | `grant_step_scripted_characters` `gateway.rs:9055` | `grant_items` 9075 reason 10 | caller persistence | Caller |

### 4.2 Duplicated validation and mutation logic

- The gateway paths (task rewards, drops, collection, mail, achievement) duplicate the same pattern:
  call `grant_items`, then save state / bag / roster in a hand-written order with `warn!` on failure.
  Each reproduces the ordering logic that `commit` already centralizes, without its rollback guard.
  This is the largest duplicated mutation risk for adding policy or admin operations.
- Special cases are inlined: item `11051011` unlocks character 1011 inside `claim_mail_items`
  (1940-1944, 1987-2000); `UseType` matches `{6,7,9,10,13}` are repeated in drop snapshots and
  recovery (`gateway.rs:8461`, `8645`, `task_reward_present` 1569-1583).
- Reward "source" is an integer `reason` passed to `grant_items` (1, 2, 3, 4, 9, 10, 12, 13, 16, 18,
  19, 23, 32, 39, 65, 97, 98, 112, 121, 138 across call sites). There is no named source enum, no
  source-to-item-id table access layer and no central list, so a policy layer needs an explicit
  reason-to-source map validated against these call sites.
- Achievement claim mutates `ach` (completed/claimed sets) before granting and persists `ach` after
  the reward files; a failure between them can leave a claimed achievement without its reward, or a
  reward without the claim ledger (7336-7377).

### 4.3 Absent policy layer

There is no reward multiplier, override, protected-item list or policy file anywhere in the server
(grep for `multiplier`, `reward_policy`, `admin` in `crates/tinsley-server/src` returns no matches at
`ab2392a`). Drop selection uses `drops.json` and gacha weights use `data/gacha_rules.json`
(`systems_gacha.rs:80-92`), independent of `grant_items`. Any reward policy is therefore a Blueprint
preview feature in v1 unless and until the server calls the evaluation code explicitly (ADR-005,
ADR-008).

## 5. Administrative surface today

- HTTP (`http_dir.rs:37-55`): only `query_client_url`, `server_info`, `queryversionres`, notices,
  `/gacha/redirect` and a catch-all. No authentication, no admin routes, no mutation endpoints.
  `manifest_is_safe` 175 and `check_content_generation` (`gateway.rs:2854`) are the only safety
  guards; the manifest must match installed packages.
- Game protocol: the only admin-like capability is the in-game GM chat command
  `cmd 104 -> gm_command` (`progression_net.rs:2769`). It is reachable by any connection that has
  sent `CS_Account_Login` with an account string; there is no separate GM credential or permission
  check.
- Account model: login is client-asserted (`gateway.rs:4921-4927`). There is no account table, no
  password, no create/delete/reset path. The account name is the filename key.
- Sessions: no registry, no kick/ban channel, no online list. `SESSION` is a counter only. The
  `UDP_SESS` map is keyed by connection id and only used for the UDP channel.
- Mail: static `mailbox()` (`gateway.rs:9638-9653`) with ids 1-7; claim state in `mail_<account>.json`;
  no external mail file is read. There is no outbound push of newly added mail to an online session.
- Metrics: no HTTP metrics, no CPU/memory/uptime endpoint, no dataset count endpoint. Blueprint must
  obtain these from OS process data and the data tree, and mark their source.

Consequences for Phase II: `/api/capabilities` must report account creation, password reset, kick, ban
and unban as `unavailable`, and reward delivery via Sparrow Post as the only supported moderation
action in v1 (`docs/blueprint/API-CONTRACT.md:79-81`).

## 6. Tooling, services and deploy workflow

### 6.1 Checkpoint manager

`tools/capture/checkpoint_manager.py` (477 lines):
- `PROTECTED_ACCOUNTS = {tester1, tester2, tester3, tester4}` (27); fixture prefixes
  `itest`, `cp_`, `checkpoint_`, `auto_` (28); snapshot schema version 1 (29).
- `account_files` 37 matches `<anything>_<account>.json(.bak)` and `<prefix>_<account>_<suffix>.json`
  for the account, excluding `txn_*` journals (44-47). This is the de facto definition of the per-account
  file set for Blueprint archive operations.
- `cmd_create` 144: refuses invalid JSON files, refuses pending journals unless `--allow-pending`,
  copies files into `data/checkpoints/<name>/files/`, computes SHA-256, writes `manifest.json` with
  `state_summary` (task id, step idx, step id, map, roster/items/motives counts), then validates.
- `validate_checkpoint` 119 re-hashes files and checks manifest consistency.
- `install_files` 246: validates staged JSON, backs up existing target files under
  `data/checkpoints/_rollback/<account>_<timestamp>/`, deletes existing, writes temp + replace,
  verifies written bytes, and restores the backup on failure.
- `cmd_restore` 315 refuses protected account names without `--allow-protected`; `cmd_clone` 297
  refuses protected target accounts; `cmd_auto` 359 creates one milestone snapshot per
  (account, task, step) under `auto_<account>_t<task>_s<step>` and skips protected/synthetic by
  default.
- Gaps for Blueprint reuse: `tester5` (the current preserved account in the QA report and checklist)
  is not in `PROTECTED_ACCOUNTS`; protection is exact-name only, not the API contract's name-substring
  rule (`pre_blueprint`, `tester5`, `protected`); the script does not verify that the gateway is
  stopped; there is no lock against a live server writing during copy or restore; restore rewrites
  filenames to the target account, which is correct for clones but destructive for natural accounts.

### 6.2 Deploy script

`tools/capture/deploy_private.py` (152 lines):
- `PORTS = {ps_gate: 41000, public_gate: 40000, ps_http: 8080, recorder_http: 18080}` (27);
  `SERVER_EXE = target/release/tinsley-server.exe` (25).
- `check_config` 58: requires configured client `Saved` directory, manifest, release binary, client
  package backup mirror, and refuses if the private Saved path resolves to the official one; runs
  `validate_gameplay_data.py`; verifies every manifest file exists with the declared size and every
  local package is covered, and that the backup mirror is complete.
- `check_runtime` 95: checks all four ports are listening, runs `recording_preflight.py
  --mode prestart` and `check_resource_service.py`.
- `start` 112: kills any listener on all four ports, then launches the private server and recorder with
  `TINSLEY_*` environment variables (data dir, manifest, saved dir, hosts, ports, `RUST_LOG`).
- `kill_port` 41 kills any PID listening on a port via `netstat -ano` and `OpenProcess` /
  `TerminateProcess`, without checking that the process belongs to this repository. Blueprint service
  control must not copy this behaviour (API contract requires refusing unrelated processes).
- The script and `check_resource_service.py` contain workstation-specific client paths. They must not be
  copied into documentation or into Blueprint defaults; Blueprint should discover paths from explicit
  configuration.

### 6.3 Recorder and resource service

- Recorder: the second `tinsley-server` process in `TINSLEY_GATE_FORWARD` mode (`gateway.rs:2951-2955`
  -> `mitm::run`, `mitm.rs:336`). It terminates the client handshake, dials the upstream gate, logs
  both directions, and supports a pause control file (`TINSLEY_RECORDER_CONTROL`,
  `REC_CONTROL_PATH` 254-270). Captures and timelines live under `captures/` and `data/logs/`.
- Resource service: `http_dir` in the private server process serves `/1.0/Release/queryversionres`
  (`http_dir.rs:254`) with the manifest guard (`manifest_is_safe` 175) and removes the client fast-check
  cache when `TINSLEY_SAVED_DIR` is set. `check_resource_service.py` (23 `main`) asserts the served
  manifest matches `data/manifest.json`, local package sizes and zipinfo coverage, and that a missing
  package returns 404. It never fabricates a manifest.
- There is no process supervisor. Services are started by scripts or the recorder GUI, and both can
  terminate foreign listeners on their ports.

### 6.4 Recorder GUI

`tools/recorder-gui` is a standalone .NET Framework WinForms app (`TinsleyGameplayRecorder.exe`,
docs/RECORDER-GUI.md) with official and private profiles, compatibility checks and process control:
- `Engine.cs`: `ChildProcess` 68 (start with env overrides and log redirection, stop with wait),
  `NetHelper` 179 (listening PIDs, established connections, process path/name, safe kill),
  `RecorderEngine` 270 (`StartPlan` construction in `BuildPlan` 699, stale-listener checks, preflight,
  process launch 1181-1206, monitor wiring 1250).
- It records PIDs it starts and refuses to replace a process that does not look like its own server
  (path/port checks, e.g. 692-699, 801). This is the ownership pattern Blueprint's service control
  should follow in-process rather than shelling out to `netstat` + kill.
- `Tests.cs` 1,159 lines gives compile-time/in-app tests; `Compatibility.cs` 1,062 handles client
  version and package inventory checks.

## 7. Incremental refactorings safe for this phase

### 7.1 Safe now (additive, no behaviour change to verified paths unless explicitly gated)

1. Shared reward-policy crate (proposed name `tinsley-reward-policy`): pure library with policy
   schema loading/validation, deterministic evaluation, protected-item rules and version metadata.
   No filesystem access and no server dependency. Blueprint preview and tests use it first; the server
   adopts it later behind one explicit call. Additive crate, zero impact on the verified binary until
   a server change is made and tested (ADR-008).
2. Admin mail reader in the server: a new small module that parses
   `<data_dir>/blueprint/mail.json` defensively (schema, id range >= 1000, recipient `*` or account,
   expiry, attachment validation) and merges it with the static mailbox at `20600/20601` list and
   claim/red-point checks. Reuses `mail_<account>.json` claim ledger, leaves ids 1-7 untouched. Narrow
   call sites, temp-dir unit tests, no change to `grant_items` (ADR-004).
3. Atomic write for side files: replace the `std::fs::write` calls listed in section 3.1 with
   `progression::write_atomic` (or a shared helper) one file type at a time, with tests for `.bak`
   handling and read-back. Mechanical and low risk; must confirm `checkpoint_manager` globs ignore
   `*.tmp.*` (they match only `.json`/`.json.bak`, so safe) and that temp names do not collide with
   `account_files`.
4. Session status registry writer: minimal `Arc<Mutex<HashMap<account, SessionInfo>>>` created in
   `gateway::serve`, inserted at login and removed on session exit, optionally mirrored to a status
   file for Blueprint. Do not refactor `session()` to use it; it is a read-mostly side channel. Gate
   behind a config flag if any risk is unacceptable.
5. Checkpoint contract reuse: keep `checkpoint_manager.py` as the CLI authority, but define its
   manifest schema v1 and protected-name rules as the shared contract Blueprint implements in Rust.
   Extend protection to the contract's substring rule (`pre_blueprint`, `tester5`, `protected`) in
   both tools; do not change existing snapshot formats.
6. Offline gate helper: one shared specification (and Rust implementation in Blueprint) for
   "gateway stopped" detection: configured gate ports not listening, no `tinsley-server` process owning
   them, pending `txn_<account>_finalize.json` absent, pre-write checkpoint created and validated.

### 7.2 Future domain module extraction list (not this phase)

Use these boundaries only after Blueprint v1 verification, each as a separate change with tests:
- Collection subsystem: loaders and state helpers (`gateway.rs:288-720`) plus `collection_operate`
  (2266-2650) and collection grant path into its own module.
- Task finalization and transaction journal: journal types/writers (`gateway.rs:8391-8432`),
  `finalize_finished_tasks` 8434, `recover_finalize_journal` 8604 and recovery helpers into a
  `task_txn` module independent of `gateway.rs`.
- Mail subsystem: `MailState`, mail load/save, `mailbox`, `claim_mail_items`, mail command handlers
  (`gateway.rs:1841-2020`, 6069-6130, 9638-9690) into `mail.rs`, including the new admin mail reader.
- Reward service: `grant_reward_list`, `task_reward_server_action`, `collection_grant_list`,
  `grant_drop` and achievement grant call sites into one service that always uses the commit path.
- GM command: `gm_command` (`progression_net.rs:2769-2888`) into an admin/dev module with an explicit
  permission decision, not an implicit chat command.
- Remove the stale Python/SQLite description in `docs/ROADMAP.md` when docs are next edited.

### 7.3 Must not be refactored now

- `gateway::session` structure, dispatch order, framing, handshake and inline packet shapes. The
  verified binary depends on this protocol behaviour and the QA sweeps pin it.
- `progression::State` schema and file names, `Progress` format, item `UseType` routing and grant
  `reason` integers. Blueprint must read these formats as-is.
- `progression_net::commit` ordering and rollback semantics. Changing them alters crash behaviour
  covered by failpoint tests.
- Dataset files and generated tables, gacha rules and store period logic.
- `mitm.rs` recorder behaviour and recorder GUI.
- No SQLite migration, no async persistence rewrite, no `spawn_blocking` sweep, no splitting
  `gateway.rs` in this phase. Each is high-diff, high-regression risk and not needed for Blueprint.
- No change to GM command authorization or login semantics without a separate security design; v1
  Blueprint must not expose GM chat commands as a feature.

## 8. Why Blueprint is an independent crate

1. Blast radius: the live gameplay path is the verified `7779935` (`a115068`) binary. A separate
   `crates/tinsley-blueprint` process on 8787 can be built, restarted and tested without touching
   the running gateway or the verified rollback binaries. Embedding Axum admin routes in
   `tinsley-server` would change the binary that passes the client protocol sweeps.
2. Dependency and build isolation: the server has a deliberately small dependency set (`axum`,
   `tokio`, `serde`, `serde_json`, `tracing`, crypto crates; `Cargo.toml`). Blueprint needs cookie
   sessions, CSRF, password hashing, rate limiting, static asset serving and a React build pipeline.
   Keeping those out of the gameplay binary keeps build time, supply surface and failure modes
   separate.
3. Security boundary: the game gateway has no authentication and accepts client-asserted account ids
   (`gateway.rs:4921`). Admin RBAC, sessions, CSRF and the audit log must live on a loopback-only
   service that is never exposed through the game HTTP directory or gate. Sharing a process would put
   admin routes near unauthenticated protocol handlers and the same port surface.
4. State ownership: sessions, account state and dataset caches are per-connection locals and
   process-wide `OnceLock`s (section 2). The server has no registry or admin API to embed into.
   Embedding would require invasive gateway changes (session registry, locking, admin dispatch) before
   any UI work could start. An independent service can read the shared data directory and files
   without sharing memory, and can enforce offline checks for writes.
5. Shared contract instead of shared internals: Blueprint and the server exchange files
   (`<data_dir>/blueprint/mail.json`, saves, checkpoints) and process status, which are already the
   interfaces the tools and QA use. This keeps the server untouched except for the narrow admin mail
   reader and optional session status writer, both testable in isolation.
6. Delivery speed for P0/P1: the blueprint crate can ship auth, store, audit, players, catalog,
   monitor and archive views without waiting for a server refactor. Gameplay integration (mail
   delivery, session visibility, policy application) lands later as small reviewed server changes.
7. Testability: Blueprint API/security tests run against its own binary on an isolated port and
   temporary data directory; server tests remain `cargo test -p tinsley-server` and protocol sweeps.

Trade-offs accepted: a third process to supervise, a shared data directory that requires explicit
locking discipline, and a file protocol that must be versioned. These are bounded and are covered by
ADR-001 to ADR-004. The shared workspace still lets a future pure crate (`tinsley-reward-policy`) be
used by both binaries.

## 9. Updated architecture map (planned Blueprint placement)

Process and data flow (solid arrows are current or specified interfaces):

```
Blueprint (tinsley-blueprint)            private server (tinsley-server)
127.0.0.1:8787                           gate 41000 (internal) / 40000 (advertised)
  |  reads: data/*.json (players, catalog, tasks)   http 8080 (directory + resources)
  |  writes: data/blueprint/*                       |
  |  writes(when offline): account files            |  reads: data/prog_*, progress_*,
  |  writes: data/checkpoints/*                     |         side files, mail.json
  +---------------- shared data/ ---------------->  |  writes: account files
                                                    |
recorder process (tinsley-server, TINSLEY_GATE_FORWARD)  <-- started by deploy_private.py
  port 40000 client gate / 18080 http                    or TinsleyGameplayRecorder.exe
  writes captures/, data/logs/                           (C# GUI controls both processes)
```

Planned file layout (crate does not exist at `ab2392a`):
- `crates/tinsley-blueprint/Cargo.toml` and `src/`: `main.rs`, `lib.rs`, `config.rs`, `state.rs`,
  `auth.rs` (sessions, password hashing, bootstrap owner), `rbac.rs`, `security.rs` (headers, CSRF,
  rate limit), `store/` (atomic JSON writer, backups, mutex, audit JSONL), `audit.rs`,
  `mail_protocol.rs` (read/write `<data_dir>/blueprint/mail.json`, deliveries history),
  `routes/` or `api/` per contract area (auth, admins, capabilities, overview, players, catalog, mail,
  rewards, economy, quests, monitor, archive, foundry, services, builds, audit), and `domain/`
  read models over the server data files.
- `crates/tinsley-blueprint/web/`: React + TypeScript + Vite frontend; built `dist/` served by the
  backend at `/` per API contract. Working tree `.gitignore` currently adds `node_modules/` and states
  the built `dist` is committed for local startup.
- `crates/tinsley-blueprint/tests/`: API, auth/RBAC/CSRF, store atomicity, mail protocol and offline
  gate tests.
- Runtime data under `<data_dir>/blueprint/` (gitignored with `data/`): spec-fixed files are
  `mail.json` (line 102), `mail_deliveries.json` (line 108), `economy_active.json` (line 150),
  `catalog_enrichment.json` (line 96), `bootstrap-owner-password.txt` (line 43). Proposed files:
  `admins.json`, `sessions.json`, `reward_policy.json`, `reward_policy_versions/<n>.json`,
  `economy_profiles.json`, `audit.jsonl`, `backups/`.
- Shared existing locations: `data/checkpoints/<name>/` (manifest schema v1, `files/`, `SHA256SUMS`),
  `data/checkpoints/_rollback/` (checkpoint_manager backups), account save files at `data/` root.
- Spec and architecture docs: `docs/blueprint/API-CONTRACT.md`, `docs/blueprint/PHASE-II-CHECKLIST.md`,
  `docs/architecture/PHASE-II-AUDIT.md` (this file), `docs/architecture/ARCHITECTURE-DECISIONS.md`.
- Server touch points, when implemented: a new mail reader module called from `20600/20601/20604/20610`
  handling and `mail_has_claimable`/`mail_unclaimed_ids` (`gateway.rs:1890-1910`); optional session
  registry in `gateway::serve` / `session`; shared reward-policy crate call only if policy application
  is approved and tested.

## 10. Phased roadmap mapped to P0-P3 checklist items

Each work package lists dependencies and the risk that needs a test or guard.

### P0: foundation

| WP | Checklist items | Concrete work | Depends | Risk notes |
| --- | --- | --- | --- | --- |
| WP-0.1 | Baseline, branch, rollback, audit | Keep tag `pre-blueprint-verified-7779935`; verify binaries; this audit + ADRs | none | Line drift in `gateway.rs`; pin refs to commits |
| WP-0.2 | Independent crate with own lifecycle | Add workspace member `crates/tinsley-blueprint`; Axum on `127.0.0.1:8787`; config via env/args for data dir and port; graceful shutdown; `/health`; no import of server code | WP-0.1 | Port conflicts with 41000/40000/8080/18080/8787; must stay loopback-only |
| WP-0.3 | Auth, RBAC, sessions, CSRF, rate limit, audit | Owner bootstrap file, password hashing, HttpOnly SameSite=Strict cookie, CSRF token per session, role checks owner/admin/gm/readonly, IP failure cooldown, JSONL audit writer, security headers | WP-0.2 | Cookie/CSRF tests; no secrets in logs/exports; session expiry |
| WP-0.4 | Blueprint local state store | Atomic write helper (temp + fsync + rename + `.bak` + backups), single-writer mutex, schema version, corrupt-file recovery, no secrets in state or exports | WP-0.2 | Read retry on transient Windows sharing errors; backup retention |
| WP-0.5 | Offline mutation boundary + checkpoints | Gateway-stopped probe on all configured gate ports + process ownership check, pending `txn_*` refusal, protected-name refusal, auto pre-write checkpoint, rollback on failure, Developer Mode + confirm token + reason | WP-0.3, WP-0.4 | TOCTOU between probe and write; must re-check immediately before replace; never touch protected accounts |
| WP-0.6 | Server mail integration + session registry | New admin mail reader module in `tinsley-server`; merge in `20600/20601/20604/20610`, red point checks; delivery/claim tests with temp data dir; optional session status registry | WP-0.4 (mail schema frozen) | Server changes must be isolated and tested; leave ids 1-7 and existing claim ledger semantics intact; no live server redeploy during tests |
| WP-0.7 | Regression protection | `cargo test --workspace`, Blueprint API/security tests, server mail tests, isolated launch script on temp data dir, no official client/live server changes | WP-0.2 to WP-0.6 | Tests must not read the real `data/` account files or start on production ports |

### P1: usable Blueprint core

| WP | Checklist items | Concrete work | Depends | Risk notes |
| --- | --- | --- | --- | --- |
| WP-1.1 | Design system, responsive React/TS frontend | Navy/Gold design tokens, layout shell, accessible components, Vite build served by backend | WP-0.2 | Build output location and CSP compatibility; no inline scripts |
| WP-1.2 | Overview command center with real metrics | Read commit/build info, package/binary hashes, service ports, registered accounts from save index, checkpoint last backup, OS process CPU/memory with source labels, availability flags | WP-0.2, WP-0.3, WP-0.6 (online if registry exists), WP-0.4 | `online_players` must be null without a source; never infer from file mtime |
| WP-1.3 | Players list/detail | Index `prog_<account>.json`/`progress_<account>.json`; parse roster, wallet, inventory, quests, team, reactor, mail, file list; read-only | WP-0.4 | Non-atomic side files may be mid-write; retry parse; treat missing as absent |
| WP-1.4 | Visual Game Catalog | Read `progression.json`/`items.json`; optional enrichment file; icon extraction; provenance per item; explicit fallback tiles | WP-0.4 | No invented icons/names; report missing assets |
| WP-1.5 | Sparrow Post | Compose, preview recipients/attachments against item table, send through `mail.json` atomically, history, claims derived from per-account mail files | WP-0.6, WP-0.4, WP-0.3 | Recipient `*` expansion; id allocation >= 1000; expiry; claim-once compatibility |
| WP-1.6 | Developer Mode | Per-session flag with password re-entry; all elevated operations require confirm token, reason, offline probe and auto checkpoint; audit every action | WP-0.3, WP-0.5 | Do not expose login/GM chat as a mutation path |
| WP-1.7 | Reward policy engine + versioning | Pure policy crate (`tinsley-reward-policy`): validation, protected items, deterministic precedence, preview; persist immutable versions; no server application in v1 | WP-0.4 | Preview only; must state server does not apply policy yet; integer overflow guards |
| WP-1.8 | Economy profiles | Profile CRUD, active profile file, applied vs unsupported fields list; only fields the server can apply at startup are marked applied | WP-0.4 | Do not claim live effect; restart required for any supported field |
| WP-1.9 | Quest inspector | Read `tasks.json`, `progression.json`, `case_catalog.json`, account state; condition statuses verified/failed/unsupported/unknown/missing_evidence; JSON export | WP-1.3 | No mutation; mark unsupported checks explicitly |
| WP-1.10 | Clockwork monitoring/logs | Bounded tail reads of gateway/recorder/server/blueprint logs, severity parse, redaction, bounded ring buffers, diagnostic export | WP-0.2, WP-0.4 | Never load unbounded logs; redact tokens/account secrets |
| WP-1.11 | Archive checkpoints | List/inspect/verify parity with checkpoint_manager; create/clone/restore offline gated; protected names substring rule; pre-restore checkpoint; clone targets restricted to `qa_`/`cp_`/`auto_` | WP-0.5 | Format compatibility with manifest v1; verify hashes before restore; refuse protected |
| WP-1.12 | Foundry diagnostics | Parse blocker registry, dataset metadata and hashes, recordings list, diagnostic bundle with bounded logs and no raw saves | WP-0.4, WP-1.10 | No private paths or secrets in bundle; keep bundle bounded |
| WP-1.13 | Service status and controlled supervisor | Status from allowed ports/PIDs; start/stop/restart only repo-owned processes with recorded PID + exe path + port; confirm token; Developer Mode; audit | WP-0.2, WP-0.3, WP-0.6 | Do not reuse `deploy_private.kill_port`; never kill unrelated listeners |
| WP-1.14 | Persistent audit history | Append-only JSONL with rotation, filtering, newest-first API; secrets excluded | WP-0.3, WP-0.4 | Concurrent append safety; size bounds |

### P2: post-core verification

| WP | Checklist items | Concrete work | Depends | Risk notes |
| --- | --- | --- | --- | --- |
| WP-2.1 | Advanced economy scheduling | Scheduled profile/policy activation stored in Blueprint; still preview/startup-apply only unless server integration exists | WP-1.7, WP-1.8 | Scheduling cannot imply live effect |
| WP-2.2 | Recorder controls | Status/pause via recorder control file (`mitm.rs:254-270`), capture listing, preflight; coordinate with C# GUI, do not duplicate process logic | WP-1.13 | Two controllers racing; recorder process ownership |
| WP-2.3 | Build deployment and rollback workflow | SHA-256 inventory of verified binaries, tag/commit metadata, explicit deployment workflow separated from live server; report `deployment_supported` honestly | WP-0.5, WP-1.13 | Official client untouched; no automatic promotion to live server |
| WP-2.4 | Extended Developer Mode and Player Time Machine | Snapshot/branch/restore UX over checkpoints, diff views, offline gated | WP-1.6, WP-1.11 | Save schema drift; protected accounts |
| WP-2.5 | Live operations | Announcements, scheduled mail, redeem codes, events | WP-0.6, WP-1.5 | Redeem codes/announcements need server protocol support that does not exist at baseline; report unavailable until implemented |
| WP-2.6 | Custom item feasibility and future extension | Feasibility study over item tables, `grant_items` routing and client tables; no fabricated items | WP-1.4, WP-1.7 | Evidence-blocked if tables/behaviour unproven |

### P3: future / not scheduled

- Server-side admin authentication and account store: create/reset/kick/ban/unban capability and a
  session registry used for moderation. Requires a server security design; until then `/api/capabilities`
  reports `unavailable` (ADR-007).
- Server-side reward-policy application (shared crate call in grant paths) and live policy reload.
  Requires the domain extraction in 7.2 and a full protocol sweep.
- Revisit SQLite for Blueprint only if a trigger in ADR-002 is met.
- Async persistence offload in the server (`spawn_blocking` or dedicated writer) and `gateway.rs`
  domain extraction.

## 11. Open risks and required verification

1. Offline gate is a port-listening check with a TOCTOU window. Blueprint must re-check immediately
   before replacing a file and record the probe result in the audit entry. A gateway on a non-default
   port configured only in another process would not be detected; allowed ports must come from one
   shared config contract.
2. Protected account rules differ between the checklist/API contract (substring names, tester5) and
   `checkpoint_manager.py` (exact tester1-4). Align before implementing archive restore.
3. Mail protocol is unverified until the server reader exists: claim-once semantics must be proven
   against existing `mail_<account>.json` and red-point logic, including expiry and `*` recipients.
4. Reward policy has no server application path in v1. UI wording and API must not imply that
   saved policy or economy profiles change live gameplay.
5. Settings/metrics: CPU/memory and online counts are not exposed by the server. Blueprint must label
   sources and use null plus `availability` flags when unavailable.
6. Concurrency with the verified server binary: Phase II tests must run on isolated ports and
   temporary data directories; the live private server and tester accounts stay untouched.
7. Line numbers in this audit are pinned to `ab2392a`; re-grep symbols before editing because the
   Phase II branch already moves `gateway.rs` and `proto.rs`.

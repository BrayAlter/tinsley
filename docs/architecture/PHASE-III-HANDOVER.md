# Tinsley Phase III handover: persistence, transactions and durable state

Status: prepared for Phase III planning as the Phase II closure handover. Documentation only.
This document does not implement Phase III and does not propose code patches. It records what
the code does today, what is risky, and what Phase III must settle before changing storage.

Evidence basis: branch `feature/phase-ii-blueprint`, code HEAD `b038605` (implementation commit
`8a7bf93`, accepted by the owner on 2026-12-28 after final real-client verification; see
`docs/blueprint/PHASE-II-CLOSURE.md`, `docs/blueprint/FINAL-ACCEPTANCE-RECORD.md`).
All line numbers refer to this working tree and will drift after further edits; re-grep the named
functions before relying on them. Behavioural statements come from reading the source and the
Phase II documents listed in section 20. The full 910-quest sweep on `b038605` reproduced the
protected baseline (807 passed, 45 not drivable, 58 not eligible, 0 failed; audit 648 natural,
159 fixture-assisted, 103 evidence-blocked, 0 unverified). Items that could not be confirmed
from the code are marked **Unverified**.

Labels used throughout:

- **[Verified]** behaviour read directly from code at the cited lines.
- **[Risk]** a failure mode or inconsistency that follows from the code.
- **[Phase III]** work or decisions recommended for the next phase. No implementation is proposed here.

---

## 1. Executive summary

- The game server (`tinsley-server`) stores every account as a set of JSON files in one flat data
  directory. There is no database, no account table, and no authentication. The account name is a
  client-supplied string that becomes part of file names. `[Verified]`
- Single-file saves use an atomic temp, fsync, rename, `.bak` primitive (`progression::write_atomic`).
  Many side files still use plain `std::fs::write`, some use fixed-name temp files, and none of the
  `.bak` files is ever read back by the server. `[Verified]`
- The three core gameplay files (`prog_<account>.json`, `progress_<account>.json`,
  `progress_<account>_chars.json`) are written in a fixed order by `progression_net::commit` with a
  limited rollback guard. This is per-file atomicity with best-effort in-process undo, not a
  transaction. `[Verified]`
- Each TCP connection is a separate Tokio task holding its own in-memory copy of the account state.
  There is no per-account lock, session ownership, or revision check. Two connections for one account
  can overwrite each other; last writer wins. This is documented in the repository as a deliberate
  non-goal so far. `[Verified]`
- There is no single-owner guard on the data directory. Two `tinsley-server` processes, or a server
  plus Blueprint or a checkpoint restore, can write the same files. `[Verified]`
- Mail claim state (`mail_<account>.json`), the Welcome Mail ledger
  (`blueprint/welcome_deliveries.json`), and the task finalization journal (`txn_<account>_finalize.json`)
  each have a named durability mechanism. They are the only server-owned recovery or idempotency
  structures that cross file boundaries. `[Verified]`
- Phase II outcome: Blueprint, canonical catalog, Sparrow Post mail with pagination and
  idempotent repeat-claim handling, Welcome Mail entitlement ledger, reward policy, semantic
  metadata, native Win32 telemetry and acceptance tooling were accepted by the owner after real
  client testing of commit `8a7bf93` (server SHA-256 `6d97f4f6...`). The verified server
  `7779935` and its tag `pre-blueprint-verified-7779935` remain the protected rollback baseline.
  `[Verified]`
- The main Phase III persistence question is not "which database" but "who is the single writer
  for one account, and what is the unit of commit". Account registration, entitlement, mailbox,
  claim and reward grant currently span several files with no shared boundary. `[Phase III]`

---

## 2. Processes, ports and data directory

### 2.1 Processes

| Process | Binary | Role | Notes |
| --- | --- | --- | --- |
| Game server | `tinsley-server` (`crates/tinsley-server/src/main.rs:36`) | Game gateway, UDP log/relay, HTTP directory and resource service | One process serves both `http_dir::serve` and `gateway::serve` as spawned tasks (`main.rs:84-93`) |
| Recorder | same `tinsley-server.exe` with `TINSLEY_GATE_FORWARD` set | Terminates the client handshake and relays upstream (`gateway.rs:3860-3884`, `mitm.rs`) | Writes captures and `data/logs` |
| Blueprint | `tinsley-blueprint` (`crates/tinsley-blueprint`) | Admin API and UI on loopback, default port 8787 | Owns files under `<data_dir>/blueprint` and `data/checkpoints` |

`[Verified]` Startup initialises process-global tables once, then spawns HTTP and gateway tasks. On
Ctrl-C `main` aborts both tasks (`main.rs:95-97`). There is no shutdown hook that flushes per-connection
state, and `session()` has no disconnect flush: the saved files are whatever the mutation paths wrote.
`[Verified]`

Ports and paths come from environment variables (`crates/tinsley-server/src/config.rs`:
`TINSLEY_DATA_DIR` default `data`, `TINSLEY_GATE_PORT` default 40000, `TINSLEY_HTTP_PORT` default 8080,
`TINSLEY_PUBLIC_GATE_PORT`, `TINSLEY_GATE_FORWARD`, `TINSLEY_SAVED_DIR`). Blueprint reads its own
`TINSLEY_*` variables and derives `bp_dir` from `data_dir/blueprint` unless overridden
(`crates/tinsley-blueprint/src/config.rs:115-120`). Its gateway-offline probes use
`TINSLEY_BLUEPRINT_GATE_PORT` (41000) and `TINSLEY_BLUEPRINT_RECORDER_GATE_PORT` (40000)
(`config.rs:175-181`).

### 2.2 Data directory layout

All paths are relative to `<data_dir>`. Account names are sanitised differently per writer, which
matters for every listing and for the checkpoint tool (section 5.4).

| Path | Owner | Content | Write mechanism |
| --- | --- | --- | --- |
| `prog_<account>.json` | server | `progression::State` (`progression.rs:1110-1253`) | `write_atomic` (`progression.rs:1589-1593`) |
| `progress_<account>.json` | server | `progress::Progress`: role identity, gender, names, map id, main task state, bag items (`progress.rs:23-35`) | `write_atomic` through `Progress::save_path` (`progress.rs:75-84`); also bag part via `save_bag` (`progression.rs:1927-1932`) |
| `progress_<account>_chars.json` | server | Owned character roster, JSON array of character ids | `save_roster_file` (`progression.rs:1920-1924`) via `write_atomic`; legacy `gateway::save_roster` uses `std::fs::write` (`gateway.rs:10691-10695`) |
| `progress_<account>_team.json` | server | Team members, active slot, gem slots | `gateway::save_team` (`gateway.rs:10984`), plain write |
| `progress_<account>_mails.json` | legacy read only | Legacy claimed mail id list | Read in `load_claimed_mails` (`gateway.rs:10725-10730`); no current writer calls `save_claimed_mails` (`gateway.rs:10732`) |
| `mail_<account>.json` | server | Mail claim state: `claimed`, `deleted`, `delivered`, `read` (`gateway.rs:1905-1913`) | `save_mail_state` temp + rename (`gateway.rs:1941-1966`) |
| `txn_<account>_finalize.json` | server | Task finalization journal (`gateway.rs:9439-9460`) | Temp + rename, no fsync (`gateway.rs:9462-9468`) |
| `ach_<account>.json` | server | Achievement completed, claimed, claimed_groups, progress, finish_time (`achievements.rs:99-158`) | `std::fs::write` (`achievements.rs:157`) |
| `collect_<account>.json` | server | Collection container and child state | `std::fs::write` (`gateway.rs:568-570`) |
| `interact_<account>.json` | server | Puzzle, maze and interact state | `std::fs::write` (`gateway.rs:604-609`) |
| `npc_interact_<account>.json` | server | NPC interaction records | Loader/saver around `gateway.rs:662-696`, plain write |
| `guide_<account>.json`, `world_<account>.json` | server | Guide reads and rewards; savepoints, teleports, subregions | `std::fs::write` (`gateway.rs:882-894`, `946-956`) |
| `events_<account>.json` | server | Login day counter (`day`, `login_days`) | `std::fs::write` inside `touch_login_days` (`gateway.rs:1134-1152`) |
| `newbie_<account>.json`, `acttask_<account>.json` | server | Newbie and activity-task progress | `std::fs::write` (`gateway.rs:1349-1363`, `1480-1494`) |
| `unlock_read_<account>.json` | server | Read unlock notification ids | `std::fs::write` (`gateway.rs:98-102`) |
| `story_letters_<account>.json` | server | Delivered story letters, schema 1 | fixed `.json.tmp` then rename (`story_letters.rs:58-65`) |
| `affinity_quest_<account>.json` | server | Affinity quest quota store, schema 1 | fixed `.json.tmp` then rename (`affinity_quest.rs:90-96`) |
| `blueprint/mail.json` | Blueprint writes, server reads | Admin mail file, schema 1 or 2 (`api_mail.rs:85-102`, `gateway.rs:2085-2150`) | Blueprint `atomic_write_json` |
| `blueprint/mail_deliveries.json` | Blueprint | Mail send history and batch metadata | Blueprint `write_json` |
| `blueprint/welcome_mail.json` | Blueprint | Welcome template document, schema 1, enabled flag, active revision, revisions (`welcome_mail.rs:143-157`) | Blueprint `write_json` |
| `blueprint/welcome_deliveries.json` | server | Welcome entitlement and delivery ledger, schema 1 (`welcome_mail.rs:83-91`) | Server `welcome_mail::write_atomic` (`welcome_mail.rs:127-140`) |
| `blueprint/welcome_test_history.json` | Blueprint | Welcome test-send history | Blueprint `write_json` |
| `blueprint/reward_policy.json` | Blueprint writes, server reads | Active reward policy, schema 1 (`reward_policy.rs:54-71`) | Blueprint `write_json` |
| `blueprint/economy_active.json` | Blueprint writes, server reads | Active economy profile fields (`progression.rs:525-576`) | Blueprint `write_json` |
| `blueprint/sessions.json` | server | Live session mirror for Blueprint (`gateway.rs:2762-2886`) | Temp `.json.tmp` then rename, throttled to one write per second |
| `blueprint/admins.json`, `audit.jsonl`, `backups/` | Blueprint | Admin accounts, append-only audit, per-file backups | `store.rs:65-152`, `util.rs:190-282` |
| `blueprint/.internal_notify_token` | server | Shared token for the internal mail notify endpoint (`http_dir.rs:61-104`) | Created once at startup |
| `logs/` | server | Per-connection `gate-<stamp>-<n>.bin` dumps, `data.log` | Synchronous append per frame |
| `checkpoints/<name>/` | Blueprint and `checkpoint_manager.py` | `files/`, `manifest.json`, `SHA256SUMS.txt` | Two independent implementations |
| `checkpoints/_rollback/` | `checkpoint_manager.py` | Pre-restore backups | Python tool only |
| `disabled_patch_pak/`, `logonly_patch_pak/`, `quarantine/`, `manifest*.json` | tooling | Non-save data and patches | Not server-written |

### 2.3 Process-global state in the server

Dataset tables and caches are loaded once into `OnceLock` statics (`gateway.rs:35-313, 718-1092`;
`progression.rs:18`). Edits to datasets or to `blueprint/reward_policy.json` and
`blueprint/economy_active.json` are picked up only through their file caches (mtime and size check,
`reward_policy.rs:75-139`, `progression.rs:528-576`), never through a reload signal. `[Verified]`

Mutable process-wide state is limited to: `mail_state_lock()` (`gateway.rs:2373-2376`),
`mail_push_registry()` (`gateway.rs:2343-2347`), `admin_mail_cache()` (`gateway.rs:2016-2019`),
`session_registry()` (`gateway.rs:2888-2892`), `PENDING_SUBREGION_FRAMES` (`gateway.rs:973-978`),
`UDP_SESS` (`gateway.rs:3657-3661`), the `SESSION` counter (`gateway.rs:32`), and the Blueprint
`Store::lock` (`store.rs:29-51`). `[Verified]`

---

## 3. Atomic write primitives

### 3.1 Server: `progression::write_atomic` (`progression.rs:1340-1378`)

Sequence: create parent directories; pick a temp name `*.json.tmp.<pid>.<seq>` with a process-wide
`AtomicU64` counter; write all bytes; `sync_all`; on failure remove the temp and return the error; if
the target exists, copy it to `*.json.bak` and best-effort sync the backup; rename temp over target;
best-effort parent directory sync on Unix. `[Verified]`

Properties:

- Per-file atomic replacement on rename. Readers observe either the old or the new whole file.
- One `.bak` generation, overwritten on each save. No `.bak` is ever read by the server; the only
  reads are in tests (`progress.rs:163, 186, 223`, `progression.rs:3975`, `progression_net.rs:4285`).
  `[Verified]`
- The backup step copies the current file before the rename. If the current file is corrupt, the good
  `.bak` from the previous save is replaced by a copy of the corrupt file. `[Risk]`
- Temp names are unique per process; the code does not guard against a second process using the same
  data directory except by pid in the temp name. `[Verified]`

### 3.2 Other server writers

- `save_mail_state` (`gateway.rs:1941-1966`): temp name `*.json.tmp.<pid>.<nanos>`, `std::fs::write`,
  then rename; on rename failure it falls back to a direct write to the target. No fsync, no `.bak`.
  `[Verified]`
- `welcome_mail::write_atomic` (`welcome_mail.rs:127-140`): temp name `*.json.tmp.<pid>`, write, rename,
  remove temp on error. No fsync, no `.bak`, and the temp name is per process, so two processes sharing
  the ledger path can collide on the temp file. `[Verified]`
- `write_finalize_journal` (`gateway.rs:9462-9468`): fixed temp name `txn_<account>_finalize.json.tmp`,
  write, rename, no fsync. Concurrent finalization attempts for one account share the temp path.
  `[Verified]`
- `story_letters::save` and `affinity_quest::save`: fixed temp name `<file>.json.tmp`, then rename. Two
  threads saving the same account's file can clobber each other's temp. `[Verified]`
- `SessionRegistry::write_atomic` (`gateway.rs:2774-2810`): fixed temp name
  `blueprint/sessions.json.tmp`, write, rename, throttled to one write per second unless forced.
  `[Verified]`
- Roughly 46 non-test `std::fs::write` sites remain in the server crate, including achievements,
  collection, interact, guide, world, newbie, acttask, team, legacy roster, login days, and unlock
  reads. A crash or concurrent reader can observe truncated JSON in these files. `[Verified]`

### 3.3 Blueprint: `util::atomic_write_bytes` (`util.rs:229-259`)

Create parent; optional timestamped backup into `<bp_dir>/backups/<name>.<ts>.bak` with retention of
20 per file name (`util.rs:190-226`); temp file named `.<name>.tmp.<pid>.<seq>` in the same directory;
write; `sync_all`; rename. `atomic_write_json` serialises pretty JSON and calls the same function.
`append_line_sync` opens `audit.jsonl` in append mode, writes the line, and calls `sync_data`
(`util.rs:271-282`). `[Verified]`

Blueprint holds one in-process `Store::lock` for its own state mutations and for offline account file
writes; it does not coordinate with the game server. `[Verified]`

---

## 4. Transaction boundaries

### 4.1 The three-file commit: `progression_net::commit` (`progression_net.rs:383-...`)

`commit` takes a new `State`, new bag items, a new roster, frames, and a `bag_changed` flag.

Order and rules (read at lines 383-560):

1. Snapshot `progress_<account>.json` and `progress_<account>_chars.json` bytes before writing
   (lines 439-440).
2. Write the bag first when `bag_changed` is true, using the same serialization as `save_bag`
   (lines 447-465).
3. Write the roster second (`save_roster_file`).
4. Write `prog_<account>.json` last (`State::save`). The comment states why: state carries the claim
   ledger (`task_finish_claimed`, `task_rewards_claimed`, stamina and similar), so it is treated as the
   commit record (lines 441-445).
5. On an ordinary error it calls `restore_if_unchanged` for files this call wrote and whose current
   bytes still equal what this call wrote (lines 401-438). A failed save never rewrites its target,
   because `write_atomic` returns `Err` only before a successful rename (doc comment lines 376-382).
6. Frames and context updates are applied only after all writes succeed (caller behaviour; see the
   `commit` return value).

What this is not: there is no journal, no cross-file atomicity, no crash consistency, and no protection
against another connection or another process writing the same files between steps. The function
documents this explicitly. `[Verified]`

`docs/ALPHA-PERSISTENCE-BOUNDARY.md` documents the decision at an earlier HEAD: overlapping sessions
stay allowed, no per-account session lock, and a commit-scoped journal is blocked until there is one
account-scoped writer gate covering every writer of the three files, recovery that runs only at
process startup, and a single-owner data directory. The two local hardenings it allowed (rollback
guard in `commit`, atomic `Progress` saves) are present in the current tree
(`progression_net.rs:401-438`, `progress.rs:75-84`). `[Verified]`

### 4.2 Writers outside `commit`

The following grant paths call `grant_items` and then save state, bag and roster in separate calls
without rollback. Line numbers are current and approximate for the save block only:

- `gateway::claim_mail_items` (`gateway.rs:2613-2734`, saves at 2713-2719).
- `gateway::grant_reward_list` (`gateway.rs:1517-1543`).
- `gateway::reward_task_server_action` (`gateway.rs:1610-1690`).
- `gateway::grant_drop` (`gateway.rs:3127-3158`).
- `gateway::collection_grant_list` (`gateway.rs:1862-1903`).
- `gateway::finalize_finished_tasks` (`gateway.rs:9476-9659`), which has its own journal.
- Achievement claim (`gateway.rs:8372-8424`): `ach.claim_valid` mutates the in-memory claim sets
  first, then grants, then saves state, roster and progress with results ignored (`let _`), then
  `ach.save`.

`[Verified]`

### 4.3 The task finalization journal (`gateway.rs:9433-9749`)

- Journal schema: `{ version: 1, entries: [ { task_id, reward_drop, drops: [ { item_id, count, before } ], successors: [task ids] } ] }`
  (`gateway.rs:9433-9451`).
- `finalize_finished_tasks` (`gateway.rs:9476`) computes the reward list for each finished task that is
  not in `pstate.task_finish_claimed`, applies the server-side reward policy before writing the
  journal so recovery never re-scales counts (`gateway.rs:9506-9523`), records `before` bag counts for
  stackable items and 0 for use types 6, 7, 9, 10, 13 (`gateway.rs:9524-9539`), and writes the journal
  before any grant. If the journal write fails it declines to finalise (`gateway.rs:9554-9560`).
- After granting, it saves bag, roster, then state (`gateway.rs:9627-9647`). The journal is removed
  only if all three succeed; otherwise it is retained for recovery (`gateway.rs:9648-9656`).
- `recover_finalize_journal` (`gateway.rs:9665-9749`) runs from the login handler
  (`gateway.rs:6176-6190`). For stackable items it grants only the delta between the current bag
  count and `before + count`. For use types 6, 7, 9, 10, 13 it grants only if
  `task_reward_present` says the reward is absent. A task already in `task_finish_claimed` still gets
  its missing drops reconciled but never duplicate successors or claims (`gateway.rs:9686-9726`). The
  journal is removed only after bag, roster and state all save (`gateway.rs:9734-9747`).
- The `before` baseline was captured at journal time from the in-memory bag of one connection. If a
  second connection for the same account changed the bag in between, the delta calculation is against
  the wrong baseline. `[Risk]`

### 4.4 Cross-file gaps that remain

- Mail claim: `claim_mail_items` marks the mail claimed and saves mail state, then marks the Welcome
  ledger, then saves state, bag and roster (`gateway.rs:2709-2719`). A crash between these leaves the
  mail claimed without rewards, or rewards without a claim record. The order chosen (mail state first)
  makes duplicate delivery impossible and loss possible. `[Verified]` behaviour, `[Risk]` consequence.
- Account registration and Welcome Mail: the entitlement ledger is written at the login boundary before
  the login reply completes (`gateway.rs:5912-5923`, `welcome_mail.rs:288-354`). If the process dies
  after the ledger write, the entry is delivered on a later mailbox request. There is no transaction
  that ties registration, entitlement, first save files and mailbox together. `[Verified]`
- Achievement claim mutates in-memory completion and claim sets before granting, ignores the save
  results for state, roster and progress, and persists `ach_<account>.json` last (`gateway.rs:8372-8414`).
  `[Risk]`
- Blueprint Developer Mode edits read a whole file, modify a field, and rewrite the whole file under
  the Blueprint store lock only (`api_players.rs:640-689`, `784-790`). Nothing prevents the gateway from
  writing the same file if the port probe is stale. `[Risk]`

---

## 5. Concurrency model and risks

### 5.1 Server threading

`#[tokio::main]` is multi-threaded (`main.rs:36`). Each accepted socket becomes a spawned `session`
task (`gateway.rs:3875-3889`). All persistence is synchronous `std::fs` inside those async tasks; there
is no `spawn_blocking` anywhere in the crate. `[Verified]`

Per-connection state is local variables inside `session()`: `account`, `items`, `roster`, `team`,
`task_state`, `pstate`, `ach`, `wallet`, `char_state`, map and world state, and pending award frames
(`gateway.rs:3915-3962`). Nothing is shared between two connections for the same account except files
on disk and the few process-wide mutexes listed in section 2.3. `[Verified]`

### 5.2 Locks that exist

| Lock | Scope | Held around |
| --- | --- | --- |
| `mail_state_lock()` (`gateway.rs:2373`) | One global mutex for all accounts' mail state | mail list, read, single claim, delete, delete-all-read, claim-all, push frame building (`gateway.rs:2437, 2498, 2571, 7056, 7080, 7122, 7148`) |
| `admin_mail_cache()` (`gateway.rs:2016`) | Parsed `blueprint/mail.json` cache | cache lookup and reload only |
| `welcome_mail::ledger_lock()` (`welcome_mail.rs:110`) | Whole Welcome ledger | entitlement creation (`288-354`) and claim marking (`378-397`) |
| `reward_policy::policy_cache()` (`reward_policy.rs:49`) | Parsed policy cache | cache lookup and reload |
| `economy_stamina_cache()` (`progression.rs:508`) | Parsed `economy_active.json` cache | cache lookup and reload |
| `session_registry()` (`gateway.rs:2888`) | `blueprint/sessions.json` in memory and file | login, progress, remove |
| `mail_push_registry()` (`gateway.rs:2343`) | account to connection senders | register, unregister, notify |
| Blueprint `Store::lock` (`store.rs:49`) | All Blueprint state files and offline account edits | mutating handlers |

`[Verified]`

Notes:

- `mail_state_lock` is held across `claim_mail_items`, which also saves `pstate`, bag and roster
  (`gateway.rs:7085`, `7152`). That serializes all accounts' mail operations behind those file writes.
  It does not lock the progression files for other request types. `[Verified]`
- The Welcome ledger lock is separate from `mail_state_lock`. `claim_mail_items` calls
  `welcome_mail::mark_claimed` while holding `mail_state_lock` (line 2711), so lock order is mail then
  ledger. Entitlement creation takes only the ledger lock. `[Verified]`
- No lock covers `prog_*`, `progress_*`, roster, achievements, or any other side file outside mail.
  `[Verified]`

### 5.3 No account ownership

Multiple connections may send `CS_Account_Login` with the same account string. Each loads its own copy
and saves its own copy. There is no revision, generation, mtime check, or rejection of a second
session. `[Verified]`

Consequences `[Risk]`:

- Lost updates: two sessions progress in parallel, the later save replaces the earlier one wholesale.
- Claims duplicated or lost: mail claims are protected by `mail_state_lock`, but the reward grant goes
  into that connection's `pstate` and `items`, which may be stale relative to the other connection's
  copy of the same files.
- Journal interaction: `recover_finalize_journal` runs on every login for an account, so a second login
  can reconcile a journal while the first session is mid-finalization (section 4.3 baseline risk).
- The Blueprint offline probe (`gateways_off`, `api_archive.rs:447-457`, `ensure_gateways_off`,
  `api_players.rs:586-595`) only checks that configured ports are not listening. A time-of-check window
  exists between the probe and the writes, and a gateway on an unexpected port is not detected.
  `[Verified]` behaviour, `[Risk]` consequence.

### 5.4 Multi-process and file name collisions

- No instance lock or pid file exists for the server or Blueprint (`grep` for `flock`, lock files, pid
  files returns only monitoring code). Two server processes on one data directory will both use
  `*.json.tmp.<pid>.<seq>`, which is unique per process, but both will write the same target paths and
  the same `.bak` paths. `[Verified]`
- Welcome ledger, story letters, affinity quest, sessions registry and finalize journals use fixed temp
  names, so concurrent writers collide on the temp file itself. `[Verified]`
- The account name that reaches file names is client-supplied. Some writers sanitise it by filtering to
  ASCII alphanumeric, `_` and `-` (`progression.rs:1332-1338`, `progress.rs:55-62`,
  `progression.rs:1911-1918`, `gateway.rs:10716-10722`). Others interpolate it raw:
  `mail_<account>.json` (`gateway.rs:1915-1917`), `guide_<account>.json` (`gateway.rs:851, 893`),
  `world_<account>.json` (`gateway.rs:912, 955`), `events_<account>.json` (`gateway.rs:1122-1123`),
  `newbie_<account>.json` (`gateway.rs:1309-1310`), `acttask_<account>.json` (`gateway.rs:1450-1451`),
  and the Welcome existing-save check (`welcome_mail.rs:271-283`). An account string containing path
  separators or `..` is not rejected at login. This is a path-traversal and cross-account collision
  risk, and it also means two distinct account strings (`a/b` and `ab`) can resolve to the same
  sanitised file for the writers that filter. `[Risk]`
- Blueprint requires account names to match `is_safe_account` (`util.rs:52-57`: non-empty, at most 96
  chars, ASCII alphanumeric, `_`, `-`). Its account discovery skips anything else (`data.rs:83-85`).
  Blueprint and the server therefore disagree about which account names are legal. `[Verified]`

### 5.5 Blocking

All persistence runs on Tokio worker threads, including fsync and the multi-save commit paths. The
Phase II audit measured p50 2.8 ms, p95 47 ms, p99 83 ms and 23-43 ms for reward-bearing claims; that
measurement predates the current tree and was not repeated here. **Unverified at current HEAD.** This
is a scaling constraint for Phase III, not a correctness bug.

---

## 6. Crash recovery

### 6.1 What recovers automatically

| Failure | Recovery | Evidence |
| --- | --- | --- |
| Crash mid task finalization | `recover_finalize_journal` runs at login, grants only missing deltas or absent unique rewards, removes the journal only after three saves succeed | `gateway.rs:9665-9749`, called at `6176` |
| Crash after a reward step but before state ledger save | `task_rewards_claimed` checks at `gateway.rs:1626, 1782, 1838, 5025` suppress repeat grants; `recover_missed_task_rewards`, `recover_missed_parallel_rewards`, `recover_missed_side_case_actions` (`gateway.rs:1700-1860`) reconcile on login | `[Verified]` in code and comments |
| Crash between side task completion and main task save | Login repair advances the main task when a completed wait side task is found (`gateway.rs:6009-6025`) | `[Verified]` |
| A previous Welcome entitlement with no delivered mail | `mail_available` merges ledger deliveries on every mailbox query (`gateway.rs:2301-2330`) | `[Verified]` |
| `.tmp` files left by an interrupted save | Never cleaned up by the server; ignored because loaders read only the final name | `[Verified]` |
| Interrupted mail claim | Mail state is saved first; a crash after that point leaves the claim recorded with no reward, not the reverse | `[Verified]` order at `gateway.rs:2709-2719` |

### 6.2 What does not recover

- No `.bak` fallback on load anywhere in the server. `State::load` reads only `prog_<account>.json`
  (`progression.rs:1565-1588`); `Progress::load_for` reads only `progress_<account>.json`
  (`progress.rs:64-67`); mail, achievements and side files read only their primary path. `[Verified]`
- A corrupt `prog_<account>.json` makes `State::load` return `None`. `load_or_migrate` then builds a
  default state from legacy files and, because `migrated < 2` on that default, saves it over the
  corrupt file (`progression.rs:1677-1831`; save condition at 1819-1823). The good `.bak` is replaced
  by a copy of the corrupt file in the same `write_atomic` call. Net effect: one corrupt read can
  reset wallet, characters, motives, equipment and claim ledgers to defaults and destroy the previous
  backup. `[Risk]`
- A corrupt `progress_<account>.json` makes `Progress::load_for` return `None`, so the login path logs
  "has no progress: fresh role" and proceeds with empty role state (`gateway.rs:5886-5912`). The next
  save overwrites the file. `[Risk]`
- `load_ledger` treats a corrupt or wrong-schema Welcome ledger as empty (`welcome_mail.rs:235-249`).
  The next entitlement write replaces it, losing all prior delivery and claim records for all accounts.
  `[Risk]`
- `parse_admin_mail_json` rejects the whole file on unsupported schema and `load_admin_mail_file`
  falls back to an empty file with one warning (`gateway.rs:2085-2150, 2153-2194`). No mail is
  delivered while the file is invalid, and there is no partial recovery. `[Verified]`
- `ach` state, collection, interact, guide, world, newbie, acttask, team, events and unlock reads all
  return defaults on parse failure (`achievements.rs:107-135`, `gateway.rs:849-860, 910-920`,
  `1313-1325`, etc.). A partial write therefore reads as "no progress" rather than an error. `[Risk]`
- `main.rs` aborts tasks on Ctrl-C (`main.rs:95-97`). There is no flush of in-memory state and no
  wait for in-flight saves. Any state not already saved is lost. `[Verified]`

### 6.3 Startup

Startup validates 16 critical datasets and exits with code 2 on failure (`main.rs:73-77, 100-184`). It
then initialises tables and spawns the two services. It does not scan for journals, `.tmp` files, or
orphaned backups. Recovery is per login, not at startup. `[Verified]`

---

## 7. Account registration and initial save creation

### 7.1 What registration is today

There is no registration RPC, no account table, no credential check. `CS_Account_Login` reads field 1 of
the payload as the account string (`gateway.rs:5864-5867`) and uses it as the file key. Any string
accepted by the client is an account. Accounts exist as soon as files with that name exist. `[Verified]`

On login (`gateway.rs:5864-5961`):

1. `account` is set from the packet; the session is registered for mail push (`5869-5877`).
2. `progress::Progress::load_for` loads `progress_<account>.json`, or reports "fresh role"
   (`5886-5924`).
3. If no progress file exists, `welcome_mail::ensure_entitlement_for_new_account` is called
   (`5912-5922`).
4. Task state is normalised from the loaded progress (`5925-5935`).
5. Roster is loaded and the main character for the role gender is inserted at position 0 if absent
   (`load_roster`, `gateway.rs:10680-10689`; called at `5936-5940`).
6. Team is refreshed from `progress_<account>_team.json`, dropping members not in the roster, and
   defaulted from the roster when empty (`refresh_team`, `gateway.rs:10745-10770`; called at `5941`).
7. `progression::load_or_migrate` loads or creates `prog_<account>.json`, applies legacy migrations,
   and writes the state file if it is new (`5936-5943`, `progression.rs:1677-1831`).
8. Achievements are loaded from `ach_<account>.json` (`5946`).
9. Login recovery runs: stale side task prune (`5962-5990`), wait reconciliation (`5991-6030`),
   reward recovery (`6162-6174`), finalize journal recovery (`6175-6190`), world clock sync (`6191-6200`).

`[Verified]`

### 7.2 Initial state rules

- New state defaults (`progression.rs:1265-1330`): team level 1 (or legacy level, minimum 1), team exp
  100 if legacy level is at least 6, world level 1, world level max 1, motive ids start at
  8_000_000_000_000_000_000, equipment ids start at 9_000_000_000_000_000_000, world time 401,
  weather 1, everything else empty.
- On first load the legacy migration reads `wallet_<account>.json` (money type 1) and
  `chars_<account>.json` (level and exp per instance) when present (`progression.rs:1692-1716`).
- Legacy bag entries are migrated once (`st.migrated < 2`): use type 9 becomes wallet currency, 10
  becomes `pending_team_exp`, 6 adds a character to the roster, 7 creates a motive, 13 creates an
  equipment (`progression.rs:1722-1775`). The mark is `migrated = 2` (`1820`).
- Legacy first-pull reconciliation can add character 1004 and item 21_100_003 x 3 and rewrites
  `progress_<account>_chars.json` with a plain `std::fs::write` (`progression.rs:1781-1818`).
- `State::load` clamps team level, world level and world level max, and floors the id counters
  (`progression.rs:1565-1588`).
- `load_or_migrate` always calls `ensure_char` for every roster id and saves state when the file was
  missing, a migration ran, or `migrated < 2` (`progression.rs:1719-1721, 1819-1829`).

`[Verified]`

### 7.3 Welcome eligibility depends on file presence

`account_has_existing_save` (`welcome_mail.rs:271-283`) treats an account as existing if any of
`progress_<account>.json`, `prog_<account>.json`, `progress_<account>_chars.json`,
`progress_<account>_team.json`, `prog_<account>_chars.json` is a file. The names are built with the raw
account string, not the sanitised one used by `progress::file_for` and `progression::state_file`.
`[Risk]` for accounts with characters outside the allowed set. Also note the check lists
`prog_<account>_chars.json`, a name no current writer produces. `[Verified]`

---

## 8. Inventory

- Location: `Progress.items`, a list of `(item_id: u32, count: u32)` pairs inside
  `progress_<account>.json` (`progress.rs:33-34`). Loaded at login into the connection's `items`
  (`gateway.rs:5902`) and initialised empty otherwise.
- Helpers: `bag_add`, `bag_count`, `bag_remove`, `bag_set_count` (`progression.rs:1872-1908`). Counts
  saturate on add and remove only on exact or greater availability.
- Writes: `progression::save_bag` (`progression.rs:1927-1932`) reloads non-item fields from disk, sets
  `items`, and calls `write_atomic`. This preserves role name, map and task state from another writer,
  but it also means a concurrent login save can replace the item list with its own in-memory version.
  `[Verified]`
- Grants: all item grants go through `progression::grant_items` (`progression.rs:2043` and following).
  Use type 0 becomes a bag count; 9 becomes wallet currency; 10 team exp; 6 character; 7 motive; 13
  equipment. `[Verified]`
- Non-stackable and special items (motives, equipment) live in `prog_<account>.json` maps keyed by
  decimal id strings, with monotonic counters `next_motive_id` and `next_equip_id`
  (`progression.rs:1833-1866`). The counters live in the per-connection state, so two connections can
  allocate the same id. `[Risk]`
- Developer Mode item edits in Blueprint rewrite `items` in `progress_<account>.json` directly after an
  offline probe and an automatic checkpoint (`api_players.rs:597-714`). The probe is not repeated
  immediately before the replace, and no pending finalize journal is checked. `[Verified]` code,
  `[Risk]` against the ADR-003 list.

---

## 9. Currency

- Wallet is `State.wallet`, a `BTreeMap<String, u64>` keyed by the decimal money type
  (`progression.rs:1120-1121`). Accessors are `wallet`, `set_wallet`, `add_money`, `spend_money`
  (`progression.rs:1422-1439`); spend refuses insufficient funds.
- The connection caches `wallet = pstate.wallet(1)` at login and after claims (`gateway.rs:5945`,
  `2712`); money update frames read `pstate.wallet(mt)`.
- Money types map to items through the authored `P_MoneyTable` (`money_type_for_item`, `money_item`,
  `progression.rs:120-135`). Use type 9 items become wallet amounts both on grant and on legacy bag
  migration.
- Legacy `wallet_<account>.json` (a single `money` integer) is read only when creating a new state file
  (`progression.rs:1692-1700`). It is not kept in sync afterwards. `[Verified]`
- Blueprint wallet edits rewrite the `wallet` object in `prog_<account>.json` directly after an
  automatic checkpoint (`api_players.rs:784-790`). Same offline-probe caveat as inventory. `[Verified]`

---

## 10. Character ownership

- Roster: `progress_<account>_chars.json`, a JSON array of character ids written by
  `save_roster_file` (`progression.rs:1911-1924`). Loader `gateway::load_roster` inserts the main
  character id for the role gender at index 0 if missing (`gateway.rs:10680-10689`). The main
  character id is gender-derived (`proto::main_character_id`, `proto.rs:752-759`).
- Per-character progress: `State.chars`, keyed by the decimal owned instance id string
  (`progression.rs:1144-1145`). Owned instance ids are a fixed base plus the character id
  (`proto::owned_inst_id`, `proto.rs:809-811`). `CharState` carries level, exp, break level, claimed
  break levels, motive id and skin id (`progression.rs:698-711`).
- Legacy per-character file: `chars_<account>.json`, object of `inst -> [level, exp]`, read only during
  new-state creation (`progression.rs:1702-1716`). `gateway::load_chars` and `save_chars` still exist
  for the older flat format (`gateway.rs:10926-10950`) and seed the connection's local `char_state`.
- Three independent sources of "which characters does this account own" exist: the roster file, the
  character acquisition bag item (use type 6, held until used), and the `State.chars` map. They are
  reconciled at login by `ensure_char` for roster ids (`progression.rs:1719-1721`) and by
  `grant_items` when a use type 6 item is consumed (`progression.rs:2072` onward). `[Verified]`
- Achievements persist their own claimed and completed sets in `ach_<account>.json`
  (`achievements.rs:99-158`) which references character or item ids but does not own them.
  `[Verified]`

---

## 11. Mail

### 11.1 Sources of mail

`mail_available` (`gateway.rs:2301-2330`) merges three sources into one list:

1. Static mailbox ids 1 to 7 from `mailbox()` (`gateway.rs:10699` and following).
2. Admin mail from `<data_dir>/blueprint/mail.json`, ids 1000 and up (`admin_mails_for`,
   `gateway.rs:2241-2277`).
3. Welcome Mail deliveries from the ledger, ids 900000000 and up (`welcome_mail::mail_items_for`,
   `welcome_mail.rs:401-427`).

Every item then gets `claimed` and `read` stamped from `MailState` (`gateway.rs:2325-2328`).
`[Verified]`

### 11.2 Per-account state: `mail_<account>.json`

Schema: `{ "claimed": [ids], "deleted": [ids], "delivered": [ids], "read": [ids] }`
(`gateway.rs:1905-1913, 1941-1947`).

- `load_mail_state` reads the object and falls back to the legacy `progress_<account>_mails.json` list
  only when `claimed` is empty (`gateway.rs:1919-1939`). Older files without `read` load empty.
- `save_mail_state` writes temp then rename, with a direct-write fallback on rename failure
  (`gateway.rs:1941-1966`).
- `delivered` is the one-shot push ledger. `build_mail_push_frames` announces only ids not already in
  `delivered` and records them (`gateway.rs:2430-2478`). `mail_list_action_paged` also records
  delivered ids for returned mails (`gateway.rs:2515-2523`).
- `read` is set by the read command (`7053-7075`), by successful claims (`gateway.rs:2699-2707`), and
  by claim-all (`gateway.rs:7153-7169`). `deleted` filters the mailbox in every source.
- The file name uses the raw account string (`gateway.rs:1915-1917`). `[Risk]` as in section 5.4.

### 11.3 Admin mail file protocol

- Blueprint writes `blueprint/mail.json` with `atomic_write_json` under its store lock
  (`api_mail.rs:829-949`). The document shape is `{schema, next_id, mails:[...]}`; schema 1 is legacy,
  schema 2 adds immutable recipient snapshots (`api_mail.rs:85-102`, `parse_admin_mail_json`
  `gateway.rs:2085-2150`).
- The server reads it on demand, caching by path, mtime and size (`gateway.rs:2153-2194`). It ignores
  ids below 1000 and duplicates, drops entries without an account, clamps attachments, and treats
  schema other than 1 or 2 as a whole-file error with an empty fallback. `[Verified]`
- Eligibility (`admin_mail_eligible`, `gateway.rs:2226-2237`): targeted rows match the account in both
  schemas; schema 2 broadcasts require membership in the recipient snapshot; schema 2 broadcasts
  without a snapshot are ignored; schema 1 broadcasts are delivered only if the account's `MailState`
  already lists the id as delivered or claimed. Expired rows are filtered by the caller
  (`gateway.rs:2250-2253`).
- Blueprint reads claim status back from per-account `mail_<account>.json` (`api_mail.rs:999-1015`).
  The server is the only writer of that file. `[Verified]`
- Blueprint can notify running sessions through the server's internal HTTP endpoint
  `/internal/mail/notify` with the shared token (`http_dir.rs:39-56, 156-192`), which calls
  `gateway::notify_mail_accounts` (`gateway.rs:2384-2423`). Offline accounts get the mail on next login
  through the login push. `[Verified]`

### 11.4 Claim path

`claim_mail_items` (`gateway.rs:2613-2734`) is shared by single claim and claim-all:

- It recomputes the available mailbox from the loaded `MailState`, skips ids already in `claimed` or
  `deleted`, and skips ids not currently available.
- Use type 9 attachments add wallet currency and emit a money update frame. Use type 0 adds to bag
  directly. Everything else routes through `progression::grant_items` with reason 23, with character
  acquisition presentation when a character becomes owned (`2677-2695`).
- After processing, it marks each id claimed, read and delivered, saves mail state, then marks the
  Welcome ledger claimed, then saves state, bag and roster (`gateway.rs:2709-2719`).
- Duplicate claims cannot grant twice because `claimed` is checked before any grant and is saved before
  any reward file is saved. The `20604` handler additionally answers a repeat claim on an available,
  already claimed mail with result 0 and no frames (`gateway.rs:7090-7117`), while unknown mail stays
  3901. This was the `8a7bf93` correction recorded in `docs/blueprint/FINAL-CLAIM-STATE-CORRECTION.md`.
  `[Verified]`
- Claim-all returns only newly claimed ids and marks all currently available mail read and delivered
  (`gateway.rs:7147-7169`).

### 11.5 Known limits

- `claimed`, `deleted`, `delivered` and `read` are unbounded vectors in one JSON file per account.
  Growth is linear with the number of mails ever seen. `[Verified]` structure, `[Risk]` at scale.
- Expiry for permanent mail uses the sentinel `proto::PERMANENT_MAIL_EXPIRES_AT_SECS`, documented as
  `4102444800` in `FINAL-CLAIM-STATE-CORRECTION.md` section 7.
- Mail state is not validated against a schema version; an unrecognised object silently loads as empty
  vectors, which would make every mail appear unclaimed again. `[Risk]`

---

## 12. Welcome Mail

Files and ownership (also stated in `welcome_mail.rs:1-23` and
`FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md` section 12):

- Template: `<data_dir>/blueprint/welcome_mail.json`, schema 1, written by Blueprint
  (`api_welcome.rs:86-108`). Contains `enabled`, optional `active` with `revision` and `template`,
  draft, revision history and `next_revision`. The server only reads it through
  `load_active_template` (`welcome_mail.rs:143-157`), which returns nothing unless schema is 1, the
  file is enabled, and an active revision exists.
- Ledger: `<data_dir>/blueprint/welcome_deliveries.json`, schema 1, owned and written only by the
  server (`welcome_mail.rs:83-91, 263-267`). Shape:
  `{ schema, next_mail_id, deliveries: [ { mail_id, account, mode, entitlement_id, template_revision,
  sender, subject, body, attachments, created_at_ms, delivered_at_ms, claimed_at_ms, expires_at_ms,
  test_batch_id } ] }`. Ids start at 900000001 (`welcome_mail.rs:31, 96-98`). `load_ledger` raises
  `next_mail_id` above the maximum existing id (`250-259`).

Entitlement creation (`ensure_entitlement_for_new_account`, `welcome_mail.rs:288-354`):

1. Takes the process-wide ledger lock.
2. Refuses if `account_has_existing_save` is true or the ledger already has an automatic delivery for
   the account.
3. Loads and validates the active template (`validate_template`, `160-228`: subject required and at
   most 200 chars, body at most 5000, sender at most 80, at most 20 attachments, numeric non-zero item
   ids, counts 1 to 9999, no duplicates, item must exist in authored tables, use type must be one of 0,
   6, 7, 9, 10, 13, character acquisition count must be 1 and reference a valid character, count must
   not exceed the authored hold limit).
4. Snapshots sender, subject, body, attachments and revision into a new delivery row and saves the
   ledger before returning the id.
5. Called only from the login path when `Progress::load_for` returned `None`
   (`gateway.rs:5904-5923`). It is not called from any registration handler because none exists.

Claim marking: `claim_mail_items` calls `welcome_mail::mark_claimed` for newly claimed ids after
saving the per-account mail state (`gateway.rs:2709-2711`; `welcome_mail.rs:378-397`). It sets
`claimed_at_ms` on matching rows if unset and saves the ledger.

Duplication protection:

- One delivery per account is enforced by the ledger scan under the ledger lock (`welcome_mail.rs:292-303`).
- Delivery to the client is by merge at mailbox query time, so no separate "send" step can repeat
  (`gateway.rs:2310-2324`).
- Claim-once is the per-account `MailState.claimed` list, the same as any other mail.
- Tests cover concurrent entitlement creation, template edits not mutating snapshots, existing
  accounts, deleted filtering, invalid templates, claimed state across reload, and restart or repeated
  claims (`welcome_mail.rs:437-619`).

Limits and risks:

- The ledger is a single global file holding every account's delivery. A corrupt or wrong-schema file
  loads as empty and the next entitlement write replaces it, so all accounts can receive a second
  Welcome Mail. `[Risk]`
- `ensure_entitlement_for_new_account` checks existing save files by name and can return `None` for a
  fresh account if a stale file with that name exists, or can grant when the sanitised name differs
  from the raw one. `[Risk]` for non-conforming account strings.
- The template is read directly from disk at the login boundary. Blueprint activation and server
  entitlement are separate writes with no shared transaction. `[Verified]`, flagged in the Phase II
  documents as a Phase III boundary.
- No test or history file for test sends is written by the server; Blueprint owns
  `welcome_test_history.json` and test delivery goes through `mail.json` with a `welcome_test_` batch
  id (`api_welcome.rs:487-602`).

---

## 13. Reward claims and duplication protections

Reward sources all funnel into `progression::grant_items` (`progression.rs:2043` onward). The
duplication guards are ledger fields in `State` plus per-domain files:

| Reward | Guard | Where |
| --- | --- | --- |
| Task completion drop | `task_finish_claimed` list plus finalize journal with `before` counts | `gateway.rs:9490-9494, 9607, 9691-9708` |
| Quest server-action item reward | `task_rewards_claimed` list of `task:step` style keys | `gateway.rs:1626-1688` |
| Parallel and missed task rewards | Same ledger plus login recovery | `gateway.rs:1741-1860` |
| Side case actions | `side_tasks` map plus recovery | `gateway.rs:1700-1740` |
| Mail attachment | `MailState.claimed`, saved before rewards | `gateway.rs:2632, 2698, 2709-2719` |
| Welcome Mail claim | `MailState.claimed` plus ledger `claimed_at_ms` | `gateway.rs:2711`, `welcome_mail.rs:378-397` |
| Achievement claim | `completed` and `claimed` sets in `ach_<account>.json`; `claim_valid` mutates memory first, rewards are saved before the achievement file | `gateway.rs:8372-8424`, `achievements.rs:139-158` |
| Character level rewards | `claimed_levels` vector | `progression.rs:1158-1159` |
| Sign-in, activity, daily | `activity` state in `prog_<account>.json` | `progression.rs:1031-1043` |
| Dungeon rewards | `dungeon.rewards_claimed` map | `progression.rs:1088`, `progression_net.rs:1492, 1545` |
| Gacha | per-pool counters in `gacha` map | `progression.rs:840-864` |
| Store purchases and limits | `store`, `shop_purchases`, `shop_counts` | `progression.rs:1045-1072` |
| Double claims on mail | Additional idempotent result handling | `gateway.rs:2534-2558, 7090-7117` |

`[Verified]`

Risks in the claim model:

- The ledger and the reward payload live in different files. Where the ledger is saved first (mail,
  finalize journal), a crash can lose a reward without duplicating it; where the ledger is saved last
  (achievements), a crash can duplicate a reward. `[Risk]`
- `task_finish_claimed` and `task_rewards_claimed` are plain vectors, so membership checks are linear
  and the files grow. `[Verified]` structure, `[Risk]` at scale.
- Reward policy is now applied server-side at three points: task completion finalization
  (`gateway.rs:9510`), task reward server actions (`gateway.rs:1648`), and achievement/collection
  grants (`gateway.rs:1877`). The policy is read from `blueprint/reward_policy.json` with cache
  invalidation by mtime and size (`reward_policy.rs:75-139`). This is newer than the Phase II ADR-005
  and ADR-008 text, which describe server application as deferred. The code is the current fact; the
  ADRs need a superseding record. `[Verified]` code versus doc mismatch.
- Gacha weight selection and drop table selection still read `data/gacha_rules.json` and `drops.json`
  directly and do not pass through policy. `[Verified]` by absence of calls.

---

## 14. Migration and compatibility

### 14.1 Server saves

- `progression::State` marks every field with `#[serde(default)]` or a default function
  (`progression.rs:1110-1253`). Unknown fields in a save file are ignored by default. A new binary can
  read an older `prog_<account>.json`; an older binary reading a newer file will silently drop fields
  it does not know and then write them away on the next save. There is no schema version field and no
  forward-compatibility guard. `[Verified]` structure, `[Risk]` for rollback.
- `progress::Progress` defaults `task` and `items` (`progress.rs:31-34`) and has no schema field.
  `[Verified]`
- `State.migrated` (values below 2 trigger legacy bag migration) and the boolean one-time flags
  `recovered_creation_reward`, `tutorial_gacha_reconciled` are the only migration markers.
  `[Verified]`
- Legacy file formats read once: `wallet_<account>.json`, `chars_<account>.json`,
  `progress_<account>_mails.json` (`progression.rs:1692-1716`, `gateway.rs:1935-1937`).
- Blueprint discovers accounts by scanning for `prog_<account>.json` and `progress_<account>.json`
  (`data.rs:56-107`), so it depends on these names staying stable.

### 14.2 Versioned JSON with schemas

| File | Schema field | Unknown schema behaviour |
| --- | --- | --- |
| `blueprint/mail.json` | 1 or 2 | Whole file rejected, empty mailbox, one warning (`gateway.rs:2085-2090`) |
| `blueprint/welcome_mail.json` | 1 | Treated as no active template (`welcome_mail.rs:146-148`) |
| `blueprint/welcome_deliveries.json` | 1 | Ledger treated as empty (`welcome_mail.rs:242-249`) |
| `blueprint/reward_policy.json` | 1 | Identity policy, rewards unchanged (`reward_policy.rs:56-61`) |
| `blueprint/economy_active.json` | 1 | Authored Vitality values used (`progression.rs:513-518`) |
| `blueprint/world_sessions` (`sessions.json`) | 1 | Server writes; Blueprint reads |
| `story_letters_<account>.json`, `affinity_quest_<account>.json` | 1 | Treated as empty store |
| `mail_<account>.json`, `ach_<account>.json`, side files | none | Parse failure becomes empty defaults |

`[Verified]`

### 14.3 Blueprint store

- Blueprint files carry `schema` integers. `Store::new` creates `bp_dir` and `backups`, and reads the
  audit log to recover the last audit id (`store.rs:36-46`). Audit entries are appended with
  `append_line_sync`; the id sequence is derived from the existing file at startup, so two Blueprint
  processes would both continue from the same id. `[Verified]`
- `admin_mail_json` schema 1 to 2 migration exists and is triggered before send and list
  (`api_mail.rs:219-407`, `migrate_mail_file_if_needed` at 400).
- Blueprint `read_json` returns `None` on any error; callers generally fall back to defaults
  (`util.rs:284-287`). `[Verified]`

### 14.4 Checkpoint format

- Blueprint `create_checkpoint_at` writes `snapshot_version: 1`, `name`, `account`, `kind`,
  `source: "blueprint"`, `created_at_ms`, `synthetic`, `files: [{name, size, sha256}]`,
  `state_summary` (task id, step idx, map id, role id, role name), `tools` marker, plus
  `SHA256SUMS.txt` (`api_archive.rs:383-398`).
- Python `checkpoint_manager.py` writes the same `snapshot_version`, a `created_at` string, optional
  `provenance_note`, and a richer `state_summary` including `step_id`, `item_stack_count`,
  `motive_count` and `story_finished_tasks` (`tools/capture/checkpoint_manager.py:144-200`).
- File selection differs in code but is intended to match: Python matches suffix `_<account>.json`,
  `_<account>.json.bak` and `_<account>_<suffix>.json` and excludes `txn_*`
  (`checkpoint_manager.py:37-49`); Blueprint's `data::account_checkpoint_files` is in `data.rs` and
  uses the same family of names. The two manifests are compatible on the fields both read but are not
  generated by one shared writer. `[Verified]`

---

## 15. Backup, restore and checkpoint behaviour

### 15.1 Server-side

- Only the `.bak` copy inside `write_atomic` and the `write_mail_state` temp. No rotation, no backup
  directory, no restore command. `[Verified]`
- No backup is taken before `claim_mail_items`, `finalize_finished_tasks`, or any side-file write.
  `[Verified]`

### 15.2 Blueprint archive API (`api_archive.rs`)

- Protected names: `protected_name` matches substrings `pre_blueprint`, `tester5`, `protected`
  (`api_archive.rs:18-20`); a manifest `protected: true` also protects a checkpoint (lines 23-32).
  `checkpoint_manager.py` protects exact names `tester1` to `tester4`
  (`checkpoint_manager.py:27`). The two rules are different sets. `[Verified]`
- Create: requires admin, checks the account exists, takes the store lock, refuses an existing
  checkpoint name, copies every discovered account file into `files/` with SHA-256, writes manifest and
  sums (`api_archive.rs:325-445`). It does not refuse a pending `txn_*_finalize.json` and does not
  probe the gateway (`create` lines 420-445). `[Verified]`. The Python tool does both
  (`checkpoint_manager.py:152-155`). `[Risk]`
- Clone: requires admin, confirm `CLONE`, a disposable target prefix (`qa_`, `cp_`, `auto_`), verifies
  the checkpoint before and after, refuses a source file that does not reference the source account,
  takes an automatic pre-clone checkpoint of the target when files exist, checks gateways are off, and
  writes renamed target files (`api_archive.rs:466-653`). `[Verified]`
- Restore: requires admin, confirm `RESTORE`, refuses protected checkpoint and protected account,
  checks gateways are off, creates a `pre_restore_<account>_<ts>` checkpoint when the account has
  files, renames files for a different source account, writes each file with `store.write_bytes`, and
  audits (`api_archive.rs:656-749`). It does **not** call `verify_checkpoint_dir` before writing, and
  it does not verify written bytes after. `SECURITY-MODEL.md` states restore verifies manifest and
  SHA-256 before restore; the current code does that only for clone. `[Verified]` code versus doc
  mismatch, `[Risk]`
- `gateways_off` only checks TCP connect on `game_gate_port` and `recorder_gate_port`
  (`api_archive.rs:447-457`). No process ownership check and no re-check after the probe. `[Verified]`
- No rollback if a multi-file restore fails partway: files written before the failure stay written.
  `[Risk]`

### 15.3 Python checkpoint manager (`tools/capture/checkpoint_manager.py`)

- `account_files` (37-49) defines the de facto per-account file set and excludes `txn_*`.
- `cmd_create` (144-200) refuses invalid JSON, refuses pending journals unless `--allow-pending`,
  copies files, hashes, writes manifest, validates, and deletes the checkpoint on validation failure.
- `install_files` (246-295) stages, backs up existing files under `checkpoints/_rollback/<account>_<ts>/`,
  replaces, verifies. Restore and clone refuse protected names unless overridden. Does not check that
  the gateway is stopped. `[Verified]`
- The tool is not invoked by the server or Blueprint; it is a manual or scripted tool that shares the
  same directory. `[Verified]`

---

## 16. Tooling that constructs or validates the data directory

- `tools/capture/acceptance_env.py` builds an isolated stage from repository data and release binaries
  using SHA-256-verified read-only copies, and validates manifest, pak keys, version compatibility,
  HTTP bootstrap, the real 10031 to 10032 pak-key probe, recorder routing, Blueprint and server
  persistence path consistency, the `blueprint/sessions.json` registry, and binary identity
  (`acceptance_env.py:1-30` and function list). It treats `bp_dir == data_dir/blueprint` and the
  sessions registry as a checked invariant. `[Verified]`
- `tools/capture/deploy_private.py` starts server and recorder with `TINSLEY_*` variables, runs
  `validate_gameplay_data.py` and preflight scripts, and terminates any listener on the four configured
  ports (`PHASE-II-AUDIT.md` section 6.2; file present in `tools/capture`). `[Verified]` by audit
  reference; line-level re-read not performed in this pass.
- The server's own startup validation covers datasets only, not saves (`main.rs:100-184`). There is no
  save-file integrity scan anywhere, and no test in this pass ran the full workspace suite.
  **Unverified** whether any test exercises corrupt-save fallback at the HTTP level.

---

## 17. Risk register

Severity is an engineering judgement for Phase III planning, not a measured value.

| # | Risk | Evidence | Severity | Type |
| --- | --- | --- | --- | --- |
| R1 | No per-account writer boundary; overlapping sessions lose or duplicate state | `gateway.rs:3915-3962`, `progression_net.rs:376-382`, `ALPHA-PERSISTENCE-BOUNDARY.md` | High | Verified |
| R2 | Corrupt `prog_<account>.json` resets state to defaults and destroys the previous `.bak` | `progression.rs:1565-1588, 1677-1831, 1340-1378` | High | Verified |
| R3 | Corrupt Welcome ledger resets all deliveries and allows a second Welcome Mail | `welcome_mail.rs:235-249, 288-354` | High | Verified |
| R4 | Account string reaches file names unsanitised for mail, guide, world, events, newbie, acttask | `gateway.rs:1915-1917, 851, 893, 912, 955, 1122-1123, 1309-1310, 1450-1451` | High | Verified |
| R5 | Restore lacks SHA-256 verification although the security model claims it | `api_archive.rs:656-749` versus `SECURITY-MODEL.md` | Medium to High | Verified mismatch |
| R6 | No single-owner data directory guard; two processes can write the same saves | absence of lock or pid guard; shared `.bak` and fixed temp names | High | Verified |
| R7 | Multi-file rewards and claims are not transactional; crash window can lose or duplicate | section 4.4 | Medium to High | Verified |
| R8 | Blueprint offline probe is port-only with a time-of-check window and no pending-journal check on dev edits or checkpoint create | `api_players.rs:586-595, 619`, `api_archive.rs:447-457, 420-445` | Medium | Verified |
| R9 | Forward compatibility: unknown fields silently dropped on resave; no save schema version | `progression.rs:1110-1253` | Medium | Verified |
| R10 | Side files not atomic (about 46 `std::fs::write` sites); fixed temp names in four writers | section 3.2 | Medium | Verified |
| R11 | `mail_<account>.json` and `ach_<account>.json` have no schema and load empty on parse failure | `gateway.rs:1919-1939`, `achievements.rs:107-135` | Medium | Verified |
| R12 | Protection rules differ between Blueprint and the Python checkpoint tool | `api_archive.rs:18-20` versus `checkpoint_manager.py:27` | Medium | Verified |
| R13 | Reward policy server application exists but ADR-005 and ADR-008 say it is deferred | `gateway.rs:1648, 1877, 9510` versus `ARCHITECTURE-DECISIONS.md` | Low (documentation) | Verified mismatch |
| R14 | Blocking fsync and multi-save paths inside async tasks | audit report; not re-measured | Medium at scale | Partially verified |
| R15 | `finalize` recovery baseline can be wrong under overlapping sessions | `gateway.rs:9665-9708` | Medium | Verified |
| R16 | Entitlement existing-save check uses raw account names and a name no writer produces | `welcome_mail.rs:271-283` | Low to Medium | Verified |

---

## 18. What Phase III must settle

Listed as requirements and questions, in dependency order. No implementation is proposed.

### 18.1 Ownership and concurrency

1. Decide whether one account may have at most one live gateway session. If yes, define the rejection
   or takeover behaviour and where ownership is recorded. If no, define merge semantics for concurrent
   writers, which is much harder and should be justified.
2. Introduce a single account-scoped writer gate that covers every writer of the three core files and
   the side files, inside the process and across processes. The gate must be held across the whole
   read-modify-write, not just the rename.
3. Enforce one owner of the data directory for the server lifetime, and decide how Blueprint and
   tooling cooperate with that (for example a lock file both respect, or a service-owned admin
   channel).
4. Decide the relationship between the Blueprint offline probe and the gate. A port probe cannot be
   the authority if a gate exists.

### 18.2 Transaction boundaries

5. Define the unit of commit for each operation that crosses files. At minimum: account registration
   plus Welcome entitlement; mail claim plus reward grant plus progression save; task finalization
   already has a journal and should be reviewed against the new model; achievement claim; store and
   gacha purchases (already via `commit`); Developer Mode edits.
6. Decide whether the storage layer is one database, an embedded store, or files with a write-ahead
   log. `docs/ALPHA-PERSISTENCE-BOUNDARY.md` lists the conditions a redo journal for `commit` needs:
   the writer gate, startup-only recovery under the gate, single-owner directory, and versioned
   journal semantics with idempotent re-apply. Those conditions apply to any of the options.
7. Define the ordering rule for ledgers versus payloads per domain. Today mail saves the claim record
   first (no duplicate, possible loss) and achievements save the claim last (possible duplicate).
   Pick one policy and apply it consistently, or make both atomic.

### 18.3 Recovery and backup

8. Define recovery triggers. Today recovery runs per login; the Alpha document recommends startup
   only. Any change needs the ownership guarantee first.
9. Define corrupt-file policy per file type: fail the login, fall back to `.bak`, quarantine, or
   restore from checkpoint. Today most loaders return empty defaults and the next save makes that
   permanent.
10. Define backup retention and restore verification. Close the gap where restore does not verify
    hashes, and unify the two protected-name rules.
11. Decide how `blueprint/sessions.json`, the notify token, and the log directory behave when the
    server is restarted or killed. Stale sessions are cleared at startup (`session_reg_init`,
    `gateway.rs:2894-2900`); nothing else is reconciled.

### 18.4 Account model

12. Decide what an account is. Today it is a client-supplied string used as a file key, with three
    different sanitisers across the server and Blueprint. Any real account model (identifiers,
    credentials, creation, deletion) needs a name normalisation rule that every writer and reader
    shares, and it must be applied before Phase III storage changes so existing files can be mapped.
13. Decide where registration happens. Today the "registration boundary" is the first
    `CS_Account_Login` with no progress file (`gateway.rs:5904-5923`). If a real registration step is
    added, the Welcome entitlement trigger moves with it.
14. Decide whether the legacy files (`wallet_<account>.json`, `chars_<account>.json`,
    `progress_<account>_mails.json`) are dropped, migrated once, or kept as read-only fallback.

### 18.5 Schema and migration

15. Give every persisted server file a schema version and a documented unknown-version policy
    (fail closed, as `mail.json` does, rather than load empty). Decide forward compatibility rules for
    downgrade: today an older binary drops unknown fields on resave.
16. Decide whether `prog_<account>.json` splits. It currently mixes wallet, characters, motives,
    equipment, store, gacha, activities, dungeon, world clock, temporary team and several claim
    ledgers, which is why every write rewrites the whole document.
17. Decide how Blueprint's read models (`data.rs`, `api_players.rs`) adapt if save files change, since
    Blueprint parses them directly and several Blueprint tests pin the current file names.

### 18.6 Testing and evidence for Phase III

18. The current tests that must continue to hold include: `progress.rs` concurrency and backup tests,
    `progression.rs` `write_atomic` tests, `progression_net.rs` commit failpoint tests, the five mail
    claim-state regression tests listed in `FINAL-CLAIM-STATE-CORRECTION.md` section 4, the Welcome
    Mail unit tests (`welcome_mail.rs:437-619`), and Blueprint `data_api`, `ops_api`,
    `auth_security`, `mail_recipient_snapshot` and `refinements_api` suites.
19. Any new persistence layer should be provable against the same failure classes the Alpha document
    lists: ordinary I/O error, crash mid-commit, overlapping sessions, second process on the data
    directory, and crash during recovery.

---

## 19. Open questions and unverified items

- Whether any production or acceptance stage still contains saves written by older schemas that lack
  the newer `State` fields. Not checked in this pass; `data/` holds many test accounts but the live
  set was not enumerated.
- Whether the real client can send an account string outside `[A-Za-z0-9_-]` (the path-traversal risk
  in R4). The server performs no validation, so the code accepts it; whether the client UI can produce
  it is **Unverified**.
- Current latency of persistence under load at this HEAD. The Phase II figure predates the mail
  locking and policy code. **Unverified**.
- Whether `api_archive.rs` restore intentionally omits hash verification (doc drift) or is an
  oversight. **Unverified** intent; the code fact is confirmed.
- Whether the Blueprint `account_checkpoint_files` selection in `data.rs` matches
  `checkpoint_manager.py` byte for byte for accounts whose files use the `_<account>_<suffix>` family.
  Not diffed in this pass.
- Whether `reward_policy` application at `gateway.rs:1648` and `1877` covers all intended grant sites,
  or only three of the many listed in the audit. Only three call sites exist in the server crate.
- Whether any other consumer reads `progress_<account>_mails.json` in live stages.

---

## 20. Source index

Primary code, current HEAD:

- `crates/tinsley-server/src/main.rs` (startup, validation, task spawn, Ctrl-C)
- `crates/tinsley-server/src/config.rs` (environment configuration)
- `crates/tinsley-server/src/gateway.rs` (serve, session, login, mail, push registry, session registry,
  finalize journal, side-file writers)
- `crates/tinsley-server/src/progression.rs` (`State`, `write_atomic`, `load_or_migrate`, roster, bag,
  wallet, economy override)
- `crates/tinsley-server/src/progress.rs` (`Progress`, `file_for`, atomic save)
- `crates/tinsley-server/src/progression_net.rs` (`commit` and rollback guard, GM command)
- `crates/tinsley-server/src/welcome_mail.rs` (ledger, entitlement, claim marking)
- `crates/tinsley-server/src/reward_policy.rs` (policy load and evaluation)
- `crates/tinsley-server/src/achievements.rs`, `story_letters.rs`, `affinity_quest.rs` (side stores)
- `crates/tinsley-server/src/http_dir.rs` (directory routes, internal notify token and endpoint)
- `crates/tinsley-server/src/proto.rs` (`owned_inst_id`, `main_character_id`, mail wire helpers)
- `crates/tinsley-blueprint/src/store.rs`, `util.rs`, `data.rs`, `config.rs`, `auth.rs`
- `crates/tinsley-blueprint/src/api_mail.rs`, `api_welcome.rs`, `api_archive.rs`, `api_players.rs`
- `tools/capture/checkpoint_manager.py`, `acceptance_env.py`, `deploy_private.py`

Phase II documents that describe or constrain this area:

- `docs/architecture/ARCHITECTURE-DECISIONS.md` (ADR-001 to ADR-014)
- `docs/architecture/PHASE-II-AUDIT.md` (sections 2 to 4, 6)
- `docs/ALPHA-PERSISTENCE-BOUNDARY.md`
- `docs/blueprint/PHASE-II-CLOSURE.md`
- `docs/blueprint/FINAL-ACCEPTANCE-RECORD.md`
- `docs/blueprint/FINAL-CLAIM-STATE-CORRECTION.md`
- `docs/blueprint/FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md` (sections 12, 17, 20)
- `docs/blueprint/FINAL-HARDENING-AND-ACCEPTANCE.md` (section 8)
- `docs/blueprint/SECURITY-MODEL.md`
- `docs/blueprint/FINAL-REAL-CLIENT-CORRECTIONS.md`
- `docs/blueprint/VERIFICATION.md`
- `docs/blueprint/API-CONTRACT.md`, `docs/blueprint/REWARD-POLICY-AND-ECONOMY.md`

Evidence archives used to close Phase II (local-only, gitignored):

- `data/checkpoints/phase2-final-acceptance-20261228/` contains the preserved final owner
  acceptance evidence (1,384 files), the earlier claim-state evidence (338 files), and the
  final sweep result, provenance, audit and retry artifacts, with `SHA256SUMS.txt` and
  `DURABLE-MANIFEST.json` (1,734 files, 0 manifest failures).
- `docs/blueprint/FINAL-ACCEPTANCE-RECORD.md` records the capture-level analysis and what the
  recorded evidence proves versus what only the owner could observe.

End of handover.

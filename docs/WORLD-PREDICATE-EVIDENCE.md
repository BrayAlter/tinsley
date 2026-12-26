# World predicate evidence: type 27 and type 51

Date: 2026-12-27. Baseline: `32662ab` (`feature/official-gameplay-systems`).
Scope: local plaintext repository evidence only (`data/tasks.json`,
`data/gameplay.json`, `data/drops.json`, `data/collection.json`,
`crates/tinsley-server/src/*`, `recon/scripts_src`, existing recovered
captures under `recordings/recovery/official/`). No official services, no
protected extraction, no auth/crypto bypass, no shared server changes, no
commit/push. Only this file is added by this batch; `gateway.rs` is owned
elsewhere and was read only.

Status: checkpoint written immediately from the existing `deleg_29ab0d81`
task-2 findings plus targeted local verification. Type 27 has one captured
completion; type 51 has no capture. Neither is implemented at baseline
`32662ab`. All `gateway.rs` / `proto.rs` line numbers below are against that
committed baseline; other workers have concurrent uncommitted edits to those
files that shift later lines (not reviewed here).

## Bottom line

1. **Type 27 has one real captured completion**: action `4100400700` on task
   `41004` step `41004007` (`p1=21800001`, `p2=3002`). Entering the step
   spawns a task-source dynamic collection object; collecting that object
   grants `21800001` and clears the wait in the same collection burst.
2. **Three p1+p2 rows have an exact authored fixed-drop relation.** All
   other type 27 rows either have no `p2` (9036/9037/9039) or have `p1=0`
   with a world-placement `p2` (61039900). Those variants have no capture.
3. **Bounded contract**: type 27 may be implemented only as a post-commit
   collection-operation match for the three p1+p2 rows, keyed on the
   collection object actually operated and its committed grant/status.
   It must **not** be implemented as bag ownership of `p1`, as "any static
   world placement of template `p2` was collected", or as a spawn-only
   event. The task-source spawn producer (`20104` from_type 4) does not
   exist in the current server and its authored inputs are not recovered.
4. **Type 51** (`8030500200`/`8070103100`/`8070700500`, `p1=20002/20003`)
   has authored table and client-UI links only (`WantedPosterUsed=true`),
   no completion capture, and no proven count/placement/UI-mode predicate.
   The `quest_support_matrix.json` type 51 text claiming task 61004 is stale
   and wrong (see §6).

---

## 1. Preserved concrete finding: type 27 completion (official capture)

Source:
`recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.txt`
lines 27376-27416 (and duplicated decoded view around 50660). `t_ms` below is
the sanitized decoded gameplay time in that file.

| t_ms | direction / cmd | observed payload |
|---:|---|---|
| 4039960 | s2c `10304` | `action_id=4100400300`, progress 1 (previous step ack) |
| 4039960 | s2c `10302` | task `41004` step `41004007`, actions `[4100400700]`, `is_activated=true` |
| 4039961 | s2c `20104` | full item: `uniq_id=1000000056`, `cfg_id=3002`, `status=1`, `status_time=1798206447`, `block_id=100`, `location={152626,44604,32497}`, `from_type=4`, `from_id=4100401`, `from_location={}` |
| 4042950 | c2s `20102` | `op=1`, `uniq_id=1000000056` (also opaque `f5` bytes) |
| 4043093 | s2c `10212` | bag change `21800001`, `item_num=4`, reason 12 |
| 4043093 | s2c `10217` | award show `21800001`, `item_count=1`, source 12 |
| 4043093 | s2c `20103` | full item: `uniq_id=1000000056`, `cfg_id=3002`, `status=3`, `status_time=1798206450`, same block/location/`from_type=4`/`from_id=4100401` |
| 4043093 | s2c `10302` | action `4100400700`, progress 1 (same step `41004007`) |
| 4043093 | s2c `10302` | next step `41004008`, action `4100400800` |
| 4043124 | c2s `10303` | client reports `4100400700` progress 1 (after server already cleared it) |
| 4043254 | s2c `10304` | ack for `4100400700` |

Conclusions supported by the capture:

- Step entry (`10302`, t=4039960) is followed 1 ms later by a server-pushed
  `20104` dynamic object for the wait: cfg `3002`, `from_type=4`, `from_id
  4100401`, status 1. `from_type=4` is `ECOLLECT_FROM_TASK` in
  `recon/scripts_src/SMC_BW_CollectionObject.lua:44-48` and
  `recon/scripts_src/ProtoCommMacroEnum.lua:1225-1229` (0 GM, 1 TABLE,
  2 COLLECTION, 3 BATTLE, 4 TASK). The object is therefore task-source, not
  a static world placement and not a box/container child (`from_type=2`).
- The wait does not clear on the spawn. It clears only after the client's
  `20102` op 1 on uniq `1000000056` at t=4042950 and after the server has
  committed the collection at t=4043093 (status 3 + reward frames).
- The reward frames prove `p1=21800001` was granted by that operation:
  `10217` awards 1; `10212` reports the resulting stack count 4. The reward
  source in `data/collection.json` is `3002 -> drops [413010]`, and
  `data/drops.json[413010].fixed = [[21800001,1]]`.
- The server pushed `10302` progress 1 before the client's `10303`
  (4043124), then acked with `10304`. This is server-authoritative
  completion on the collection event, not client-report completion.
- `20103` order in this capture is reward frames (`10212`, `10217`) → `20103`
  → `10302`s. Current gateway ordering differs for child rewards (see §4).

Prior delegation result `deleg_29ab0d81` (task 2) recorded the same finding:
"At 4039960 step 41004007 entered; 4039961 server pushes 20104 spawning
dynamic collection object uniq 1000000056, cfg_id 3002, from_id 4100401,
from_type 4, status 1; 4042950 client 20102 op 1; at 4043093 10212 bag change
21800001 x4, 10217 award 21800001 x1, 20103 status 3 for cfg 3002, then 10302
progress 1 for action 4100400700 and step advance to 41004008."

Existing local traces of the same event (reuse, do not re-scan):
`docs/RECORDING-20261225-GAMEPLAY-RECONSTRUCTION.md:139-140,292-293`
summarizes it as "collection `3002` from battle `4100401`"; that wording is
imprecise for provenance — the decoded frame has `from_type=4`
(ECOLLECT_FROM_TASK), not 3 (ECOLLECT_FROM_BATTLE), and the same timeline has
no battle with play id `4100401`. Cite the timeline, not the "battle" wording,
for spawn provenance. `docs/ASTRA-DUNGEON-WORLD-OBJECTS.md:89,101` already
documents static template `3002` objects (`408001`, `104105`) paying
`21800001` and the client collection source split; those static objects are
distinct from the task-source object in this capture.

Only this capture in `recordings/` and `captures/` contains `4100400700`,
`3112201600`, or `8020500100` (grep of action ids). No capture exists for the
other type 27 rows or for any type 51 action.

## 2. Authored type 27 rows and fixed-drop relations

All 13 type 27 actions from `data/tasks.json`:

| Action | Task / step | p1 | p2 | Authored relation |
|---|---|---:|---:|---|
| `3112201600` | `31122` / `31122016` (task_type 1) | `21700063` | `40057` | `P_CollectionTable[40057].DropID=[414057]` → `drops[414057].fixed=[[21700063,1]]` |
| `4100400700` | `41004` / `41004007` (task_type 1) | `21800001` | `3002` | `P_CollectionTable[3002].DropID=[413010]` → `drops[413010].fixed=[[21800001,1]]`; `DropCoreCollectionID=21800001` |
| `8020500100` | `80205` / `80205001` (task_type 1) | `21700083` | `40076` | `P_CollectionTable[40076].DropID=[414076]` → `drops[414076].fixed=[[21700083,1]]` |
| `90360200`, `90360201` | `9036` / `903602` (task_type 2) | `21700014`, `21700015` | empty | `p2` absent; items are fixed drops `414008`/`414009` of collection rows `40007`/`40008` |
| `90370100` | `9037` / `903701` (task_type 2) | `21700016` | empty | `p2` absent; fixed drop `414010` of collection row `40009` |
| `90390200` | `9039` / `903902` (task_type 2) | `21700017` | empty | `p2` absent; fixed drop `414011` of collection row `40010` |
| `610399000100`..`610399000105` | `61039900` / `6103990001` (task_type 2, map 103) | `0` | `111661`..`111666` | `p2` are world placement IDs in `data/collection.json`, not P_CollectionTable ids |

Collection table rows (`data/gameplay.json` `p_collectiontable`; extracted copy
in `data/collection.json` `collection`/`collection_meta`):

- `3002`: `CollectionType 0`, `UUID 101104037`, `DropID [413010]`,
  `RefreshConfigID 1001`, `RewardLimitID 1`, `AutoDestroy true`, `RadarID 2`,
  `DropCoreCollectionID 21800001`, `WantedPosterUsed false`.
- `40057`: `UUID 101104034`, `DropID [414057]`, refresh 1001, reward limit 1,
  `AutoDestroy true`, `WantedPosterUsed false`.
- `40076`: `UUID 101104031`, `DropID [414076]`, refresh 1001, reward limit 1,
  `AutoDestroy true`, `WantedPosterUsed false`.
- `40007`/`40008`: `UUID 101104033`, drops `414008`/`414009`;
  `40009`/`40010`: `UUID 101104028`, drops `414010`/`414011`. Same
  refresh/reward-limit/AutoDestroy values.
- All p1 items have `show_type 22` (`21700063`, `21700083`, `21700014..17`)
  or `show_type 21` (`21800001`); `21800001` is rare 5.
- World placements for template `3002` exist at 148 static uniq IDs across 12
  blocks; template `3002` is therefore **not uniquified** to the captured
  task object in authored world data. This is why cfg-only matching would
  admit unsupported static-placement paths.
- `61039900` p2 IDs `111661..111666` are six static world placements,
  template `202`, collect_type 1, drops `[9002]`, block `100001002006`,
  `unlock_type=1` with `unlock_param` `61260502` (111661-111663) and
  `61260501` (111664-111666). They are all in one step
  `6103990001`; if any/all completion were per-cfg this would be ambiguous.
  No capture shows this task activating to completion (only task activation
  at `captures/mitm-1797929621-1.timeline.txt:5575`).

The three p1+p2 rows share the same authored pattern: `p1` is the single
fixed drop of the collection template `p2`, both non-empty, `AutoDestroy`
true, reward limit 1. That is the only row class for which the captured
event semantics are directly relevant.

## 3. What is proven, what is not

Proven by the capture + tables:

- A task-source dynamic collection object for `p2=3002` (`from_type=4`,
  `from_id=4100401`) was spawned on entering step `41004007`, not before.
- Collecting that object (`20102` op 1) committed status 3 and granted the
  fixed drop `p1=21800001`; the type 27 wait cleared in that same burst.
- The wait did not clear on spawn, on prior bag ownership, or on client
  report (the `10303` came after the server's `10302`).

Not proven (must not be implemented as fact):

- **Item ownership vs collection event.** In the capture `p1` is granted by
  the same operation that clears the wait, so the data cannot distinguish
  "check item `p1` owned" from "check collection `p2` performed". Because
  both coincide, implementers must not substitute a pure item-ownership
  wait (type 3-style) for type 27; the only evidenced trigger is the
  collection operation. Equally, "already owned from earlier play" is not
  evidenced to satisfy a freshly entered type 27 step.
- **Cfg-only vs task-provenance.** The captured object is task-sourced
  (`from_type=4`, `from_id=4100401`) and was operated ~3 seconds after
  spawn. No capture shows whether collecting a pre-existing static template
  `3002` (148 world placements) or a container child of cfg `3002` would
  satisfy `4100400700`. The bounded contract therefore keys on the
  task-spawned object/provenance, not on arbitrary cfg `p2` rows.
- **Placement-only variant.** For `61039900` (`p1=0`, six world placement
  IDs), no evidence shows whether each action maps to its own uniq, whether
  one/all of the six are required, or whether unlock (`unlock_type=1`
  battle params `61260501/61260502`) gates it. Do not implement.
- **p2-empty rows.** For `9036`/`9037`/`9039`, `p2` is empty. Whether these
  wait on item ownership, first pickup event, or a specific collection
  template (`40007..40010`) is not captured. Do not implement an item-only
  fallback.
- **from_id derivation.** `4100401` appears nowhere in `data/tasks.json` or
  `data/gameplay.json` (exact-value scan). It is presumably an authored
  task/collection-source id from a table not extracted locally, but its
  derivation from task `41004`/step `41004007` is unproven. Do not guess
  it from the decimal digits.
- **Spawn timing/location/persistence.** Only one sample: spawn arrives 1 ms
  after step-entry `10302`, at a fixed location `(152626,44604,32497)` in
  block 100. Whether location is player-relative, table-driven, per-account,
  persisted across relog, or deleted on completion is not established beyond
  this sample (`20103` destroys it as AutoDestroy).

## 4. Existing server trace (read-only)

### 4.1 Wait engine (currently no type 27/51)

- `gateway.rs:8496-8606` `server_wait_satisfied` matches only types
  3, 6, 18, 31, 41, 50, 42, 53, 52, 54, 20, 36, 2; everything else returns
  `false` at line 8604. No type 27 or 51 arm.
- `gateway.rs:8709-8761` `progress_server_waits` iterates only
  `3 | 6 | 18 | 20 | 31 | 41 | 42 | 50 | 52 | 53 | 54` (plus optional 36).
  It never examines type 27 or 51.
- `gateway.rs:8763-8765` `server_authoritative_action` is
  `3 | 6 | 18 | 20 | 26 | 31 | 41 | 42 | 50 | 52 | 53 | 54`. Type 27/51 are
  not server-authoritative.
- `gateway.rs:8453-8460` `server_action_type_supported` does not include
  27 or 51, so a main/side task action report for type 27 is rejected as
  unsupported (`valid=false`, line 3568) with `1202` at line 3613. The
  official capture instead expects the server to clear it first and only
  then ack `10303` with `10304`.

### 4.2 Collection operation pipeline (20100-20104)

- `gateway.rs:2116-2483` `collection_operate` is the single 20102 handler;
  called from `CMD_CS_COLLECTION_OPERATE` at `gateway.rs:5655-5691`.
- State: `CollectItem {uniq, cfg, status, status_time, block, loc, from_id,
  from_loc, rewarded}` and `CollectState {next_id, items, maze_claimed,
  unlocked_world}` (`gateway.rs:517-543`), persisted per account to
  `collect_<account>.json` (`gateway.rs:549-570`). `next_id` starts at
  `1_000_000_000`, matching the client dynamic UID boundary
  (`SMC_BW_CollectionObject.lua:36`). **No `from_type` field exists in
  `CollectItem`.**
- Branches in `collection_operate`:
  1. `gateway.rs:2139-2218` existing persisted child/object record. If
     `status >= 2`, returns the stored full item without paying again. Else
     pays `COLLECT_CFG_DROPS[cfg]` once (`pay_now`), sets status via
     `collect_completed_status` (AutoDestroy → 3, otherwise 2), saves state,
     appends rewards to `cextra` via `collection_grant_list`, returns
     `20103` full item (`sc_collection_operate_item`).
  2. `gateway.rs:2220-2442` static world object from `COLLECT_RUNTIME.world`:
     - container (drop group) path at 2233-2353: spawns children, appends
       `20104` full items to `cextra`, returns minimal `20103` for parent;
     - op 2 destroy path at 2365-2383 (no reward);
     - direct fixed-drop path at 2384-2440: pays fixed drops, writes a
       completed `CollectItem {from_id:0}` with cfg `w.template`, saved.
  3. `gateway.rs:2444-2482` fallback for unlisted world ids (cfg 0).
- Handler flush (`gateway.rs:5683-5690`): `CMD_SC_COLLECTION_DATA_NTF`
  frames go to `extra` (sent before the reply, `gateway.rs:7538-7557`);
  other `cextra` frames (rewards) go to `post_reply` (sent after the reply,
  `gateway.rs:7559-7568`). Reply ordering:
  - captured 20261225: `10212`/`10217` → `20103` → `10302`s;
  - current child branch: `20103` reply → `post_reply` rewards;
  - current container branch: `20104`s (`extra`) → minimal `20103` → rewards.
  Intra-burst reward-vs-20103 order is an existing gateway concern; the
  contract only requires the type 27 `10302` to be in the same 20102 burst
  after the collection commit (and after `20103`, as captured). Note the
  current handler does **not** call `progress_server_waits` at all: there is
  no generic post-packet wait sweep (the only calls are per-branch, e.g.
  map enter `3174` and `10303` `3689/3692`; `20102` never invokes one).
  Adding a type 27 arm alone would therefore never fire on a 20102.
- 20100/20101 list path: `gateway.rs:6064-6147`; `sc_collection_get_list`
  (`proto.rs:1693-1713`) sends static rows minimally and full rows only for
  active dynamic (`from_id != 0`, status < 2). `20101` filter excludes
  dynamic rows when `skip_dynamic` is true (line 6133).

### 4.3 Dynamic collection encoding and spawn producers

- `proto.rs:1615-1659` `collection_item_msg` hardcodes `from_type = 2`
  whenever `from_id != 0` (field 8, line 1652).
- `proto.rs:2446-2481` `sc_collection_data_ntf` (20104) always writes
  field 8 = 2 (line 2469) and field 9 = from_id (2470), field 10 optionally.
  **Current protocol builders cannot emit `from_type=3` (battle) or `4`
  (task).** They can only express collection/box children.
- Existing 20104 producers:
  1. container child spawn at `gateway.rs:2328-2342` (full 20104, from_id =
     parent container uniq, from_type implicitly 2);
  2. reset/delete notifications via `sc_collection_reset_list_ntf` /
     `sc_collection_delete_uid` (minimal `{uniq,status}`; `gateway.rs:414-417`,
     `6108-6116`, `2253-2258`);
  3. battle-unlock minimal reset list (`gateway.rs:5462-5493`,
     unlock_type=1). None emits a full task-source object with cfg 3002 and
     from_type 4.
- `unlock_task_collection_step` (`gateway.rs:388-418`) handles
  `unlock_type=2` (step-id unlock) by adding world uniq IDs to
  `unlocked_world` and pushing a minimal 20104 status=1 reset list. This is
  a **gate unlock for authored static placements**, not a task-source
  dynamic spawn and not a collection completion.
- Client handling: `s_BW_CO_DynamicCollectionSystem.lua` treats
  `from_type` 2/3/4 as dynamic (`IsDynamicItem`, lines 69-72) and stores
  them separately by source (`AddServerItem`, 78-94; `OnCollectionNtfItem`,
  124-139). `lt_BW_CO_Instance.lua` uses `FromType`/`FromID` for
  behavior (e.g. `IsBattleChest` at 581+). A task-source object is thus a
  distinct client concept that the current server has never emitted.

### 4.4 What the existing pickup flow already does correctly

For a hypothetical task-source `CollectItem` with cfg `p2` and from_id
provenance, branch 1 of `collection_operate` would already:
pay `COLLECT_CFG_DROPS[p2]` = fixed `p1 x1` once, set status 3
(AutoDestroy), save `collect_<account>.json`, send `20103` full item with
cfg/status/status_time/block/loc/from_id/from_loc, and avoid double-pay on
repeat operate (`status >= 2` early return). What is missing is (a) the
producer that creates that task-source `CollectItem`/20104, (b) persisted
`from_type`/task provenance fields, (c) a type 27 wait arm, and (d) calling
wait progression from the 20102 commit path (main and side tasks) in the
same burst. Item grants already persist via the existing bag/roster save
inside `collection_grant_list` (`gateway.rs:1768-1792`: `grant_items` reason
12, then `pstate.save`, `save_bag`, `save_roster_file`).

One ordering caveat in the existing child branch: `save_collect_state` at
`gateway.rs:2178` runs before `collection_grant_list` at `2194`; the latter
logs save failures but does not roll back the completed status. A type 27
matcher must be invoked only after the reward persistence step has run, so a
bag-save failure cannot push `10302` without the `p1` grant. Also
`collection_grant_list` returns `true` for any non-empty `drop_list`, not
"p1 was granted"; the matcher should read the authored `p1` fixed-drop
relation for `p2` (or the built drop list), not rely on that bool alone.

## 5. Bounded type 27 implementation contract (proposal, not implemented)

This is the max that the current evidence supports without guessing. It is
deliberately split so the event matcher can be reviewed independently of the
spawn producer.

### 5.1 In scope

Only the three p1+p2 actions where `p1` is the authored fixed drop of
`P_CollectionTable[p2]`:

- `3112201600` (`31122`): `p1=21700063`, `p2=40057`
- `4100400700` (`41004`): `p1=21800001`, `p2=3002`
- `8020500100` (`80205`): `p1=21700083`, `p2=40076`

Out of scope until new evidence: `9036`/`9037`/`9039` (`p2` empty),
`61039900` six `p1=0`/world-placement rows, all type 51 rows.

### 5.2 Component A — post-commit event matching (evidenced)

A pure match, evaluated only after a collection operation has committed and
saved its state, with inputs `(action_def, committed_operation)`:

1. Action is active and `progress < 1`; `server_target_type == 27`;
   `p1` and `p2` parse as non-zero ids; `p2` resolves in `P_CollectionTable`
   and its authored drop chain's fixed entries contain `p1` exactly
   (the three relations in §2). Otherwise the wait remains pending (no
   guess, no generic "any collection" fallback).
2. `committed_operation` is the just-committed 20102 op 1 on a collection
   object with:
   - `object.cfg == p2`;
   - provenance is task-source (`from_type == ECOLLECT_FROM_TASK == 4`) and
     belongs to this task/step's spawn record (see Component B; exact
     task linkage is part of the missing spawn contract);
   - `new_status` is a collected/destroyed completion state (`2` or `3`;
     AutoDestroy rows use `3`, as captured);
   - the same committed operation granted the fixed drop containing `p1`
     (capture has 10217 award `p1 x1`, 10212 stack update).
3. On match, mark the action progressed and advance the task in the same
   20102 burst, after the `20103` reply, emitting `10302` progress and the
   next-step `10302` exactly as the capture does (server-authoritative).
   Evaluation point is after both the collection-state save and the reward
   persistence (`collection_grant_list`) have completed; its `10302` frames
   are queued after the `20103` reply, as captured.
   Note: `server_wait_satisfied` currently takes only persisted state and bag
   items, not the just-committed operation record. A pure predicate over
   `CollectState` would need a durable per-account marker for task-source
   completion (or the matcher must take the committed operation explicitly).
   Either way it must not degrade to "any `cfg == p2` row has status >= 2",
   because 148 static `3002` placements share that cfg.
4. Idempotence: an already progressed action is not re-progressed; a
   repeated 20102 on a completed object returns the stored `20103` without
   re-paying or re-firing; a second account/object cannot satisfy another
   account's wait because state is per-account `collect_<account>.json`.
5. Client `10303` for type 27: if already server-progressed/satisfied,
   acknowledge with `10304` (official ack arrived after server clear);
   if not satisfied keep `1202` barrier. Never let the client report be the
   sole authority.

Explicit forbidden substitutions (all unsupported):
- **Item ownership**: do not satisfy type 27 from `items` bag count of `p1`
  or `task_reward_present`-style checks. `21800001` could be owned from an
  earlier kill/loot; no capture shows that clearing the wait.
- **Cfg-only global match**: do not satisfy from any `CollectState` record
  with `cfg == p2` regardless of where it came from. There are 148 static
  world placements of template `3002`; collecting one of those is not the
  captured event (the captured object is task-source `from_id=4100401`).
- **Placement-only**: do not map `p2` world-placement IDs (61039900) to
  collection completion without a capture.
- **Spawn-only**: do not clear on 20104 (status 1) alone. The capture shows
  spawn at 4039961 and clear only at 4043093 after 20102.
- **p1-only/empty-p2 fallback**: do not extend the matcher to `9036`/`9037`/
  `9039` until their condition is captured.

### 5.3 Component B — task-source spawn producer (not implementable yet)

The captured 20104 (`4039961`: cfg 3002, from_type 4, from_id 4100401,
status 1, block 100, loc `(152626,44604,32497)`, status_time 1798206447)
requires a producer that currently does not exist. Required contract skeleton
(only what is observed; fields marked TBD are missing evidence):

- Trigger: after step entry (`10302` for a step containing an unsatisfied
  in-scope type 27 action), create one task-source dynamic collection object
  in the current block. Not on login/relog, not on task accept (not observed).
- Object fields: `uniq` in the dynamic namespace (`>= 1_000_000_000`;
  captured `1000000056`), `cfg = p2`, `status = 1`, `status_time = now`,
  `block = captured block_id 100` (matches action `map_id=100`; world
  placement blocks in `data/collection.json` use 12-digit subregion ids, so
  block semantics for task spawns need the second sample), `location` =
  observed fixed point (source unknown: table vs player-relative),
  `from_type = 4`, `from_id = TBD` (captured `4100401`; not derived from any
  local table), `from_location` empty in capture.
- Persist in the account collection ledger with task/step provenance and
  `from_type`, so relog/list/20103/20104 can reproduce it; current
  `CollectItem` lacks `from_type` and `proto::collection_item_msg` /
  `sc_collection_data_ntf` hardcode from_type 2.
- Do not spawn for out-of-scope rows until their semantics are captured.
- Do not use this producer as proof of completion: spawn is only setup.

## 6. Type 51 — 20002/20003 WantedPosterUsed (exact missing evidence)

Authored rows (`data/tasks.json`, 3 actions):

| Action | Task / step | p1 | p2/p3 |
|---|---|---|---:|
| `8030500200` | `80305` / `80305002` | `20002` | empty |
| `8070103100` | `80701` / `80701031` | `20003` | empty |
| `8070700500` | `80707` / `80707005` | `20003` | empty |

(All necessary, task_type 1, map 100, target_type 0.)

Authored table facts (`P_CollectionTable` / `data/collection.json`):

- `20002`: `CollectionType 0`, `UUID 101104003`, `DropID [311001]`,
  `RefreshConfigID 4001`, `RewardLimitID 1`, `AutoDestroy true`,
  `WantedPosterUsed true`, `DropCoreCollectionID 0`, `RadarID 0`.
- `20003`: same except `UUID 101104004`, `WantedPosterUsed true`.
- `311001` → `data/drops.json[311001].fixed = [[770013,15]]` (not a type 51
  `p1` item; reward is separate).
- World placements: template `20002` appears at 2 world uniq IDs (`103`,
  `206112062`), template `20003` at 38 uniq IDs (e.g. `104`, `206112010`,
  ...), all in block `206001001001`, `unlock_type 0`.
- Client: `s_BW_CO_CollectionSystem.lua:616-629` `FilterWantedPoster`:
  while `InWantedPoster == true`, only configs with `WantedPosterUsed` pass
  the filter (others are excluded from the wanted-poster collection list);
  `InitWantedPosterCollectionList` (632-637) sets `InWantedPoster = true`
  and requests lists. `s_BW_CO_DynamicCollectionSystem.lua:135` and
  `s_BW_CO_CollectionSystem.lua:411` apply the same filter to incoming
  collection notifications. This establishes a client UI link between
  20002/20003 and wanted-poster mode only.

Not established (exact missing evidence):

- No capture contains any type 51 action or any collection operation on cfg
  `20002`/`20003` (grep across `recordings/` and `captures/`).
- Whether type 51 completes on one pickup (`20102`/`20103` of any placement
  with cfg 20002/20003), on a per-placement uniq, on all placements
  (2 for 20002, 38 for 20003), or only during an active wanted-poster list
  mode (`InWantedPoster` / subregion list request) is unknown.
- Whether `WantedPosterUsed` is merely list-visibility metadata or the actual
  predicate key is unknown; `WantedPosterUsed=true` only explains why the
  client filters them in/out and cannot prove completion count.
- Whether type 51 reads collection ledger `cfg`/`status`, placement `uniq`,
  or a separate wanted-poster progress store is unknown.
- Interaction with type 27 semantics (shared collection ledger) must not be
  assumed.
- **Matrix drift**: `tools/capture/quest_support_matrix.json` type 51 entry
  says "3 actions all on task 61004 steps 61004002/61004004 with
  server_param1=61004 and server_param2=61005001/6100600x". That does not
  match `data/tasks.json` (actual rows above). Treat that matrix text as
  stale/wrong; this doc does not edit the matrix.

Minimum capture needed: one official completion of any of `8030500200`,
`8070103100`, or `8070700500` showing the `20100`/`20101` list request(s)
(including whether they came from `InitWantedPosterCollectionList`), the
`20102`/`20103`/`20104` frames for cfg 20002/20003, and the `10302` clear.
A second row with the other cfg would establish whether one or all placements
are required.

## 7. Exact missing evidence checklist

| # | Predicate / gap | Exact artifact needed |
|---|---|---|
| 1 | Type 27 `3112201600` / `8020500100` spawn producer | Decoded capture of step `31122016` / `80205001` entry showing any `20104` for cfg `40057` / `40076`: cfg, `from_type`, `from_id`, `status`, block, location, timing relative to `10302`. Or a recovered server table/rule mapping task/step to task-source spawn cfg/from_id/location. |
| 2 | Type 27 match discriminator (cfg-only vs task-provenance vs item-only) | One capture where an in-scope type 27 step is active and the player collects a pre-existing static placement of the same cfg (e.g. a static `3002`), or already owns `p1` before step entry and the step does/doesn't clear. Until then only the task-source object event is evidenced. |
| 3 | `from_id 4100401` derivation | The authored task-source table/rule defining `4100401` for task 41004 step 41004007 (not present in local `tasks.json`/`gameplay.json`). Needed to generalize the producer beyond the single capture. |
| 4 | Type 27 `9036`/`9037`/`9039` (`p2` empty) | Capture of one of these steps clearing after obtaining `21700014`..`21700017`, showing whether the trigger is item ownership, pickup/collection event, or template `40007`..`40010` collection. |
| 5 | Type 27 `61039900` (`p1=0`, p2 `111661`..`111666`) | Capture of task 61039900 activation through completion showing whether each action maps to its own world uniq, whether one/any/all six are required, and the `unlock_type=1` battle parameters `61260501`/`61260502` interaction. |
| 6 | Type 51 `20002`/`20003` WantedPosterUsed | One completion capture of `8030500200`, `8070103100`, or `8070700500` with `20100`/`20101`, `20102`/`20103`/`20104`, and `10302`; must show wanted-poster list mode and whether one pickup or all placements (2 vs 38) / per-uniq is required. |
| 7 | Type 27 burst ordering contract | Confirm whether `10302` must precede `20103`/rewards or only be in the same burst; the single capture shows `10212, 10217, 20103, 10302, 10302` at the same t_ms, while current gateway child path sends `20103` before post_reply rewards. |

## 8. Checkpoint

- `docs/WORLD-PREDICATE-EVIDENCE.md` created (this file). This batch did not
  modify any other file; `gateway.rs` was read only (other workers'
  concurrent uncommitted file edits are theirs, not part of this batch).
- Verified locally and preserved: exact type 27 capture window (4039960 →
  4043093), all three p1+p2 fixed-drop relations, all 13 type 27 rows and
  3 type 51 rows, existing server wait/collection code paths and protocol
  builders, task-source `from_type=4` enum and client filter behavior.
- Not implemented and intentionally left as evidence barriers: type 27
  spawn producer and all out-of-scope variants; type 27 event matcher
  (proposal only); type 51 entirely.
- Open items are the seven exact-evidence rows in §7.

# Tester4 real-client verification and next gameplay blockers (2026-12-25)

Base: `bbd1671` on `feature/official-gameplay-systems` (main untouched). Checkpoint
`pre_cafe_20261224_2330` was created read-only for tester4 before any recovery or
migration. Tester4 progression was not reset, forced, or migrated.

## Real-client verified successes (preserved)

- Revelation pull animation works.
- Revelation result screen works.
- Detailed character attributes are displayed correctly (20806/20807 path).
- Character upgrades work and displayed attributes update accordingly.
- Motive leveling works up to level 20.
- Main story progression continued naturally to task `11003`, step `1100304`
  (cafe ordering), where the missing NPC blocked progress.

## Confirmed root causes

### Issue 1: missing cafe NPC and NPC lifecycle (P0)

- Client table layer: `data/npcs.json` only contained 273 rows from the obsolete
  layer-7 combined table. The live client loads split BaseTableData tables:
  `p_functionalnpc_com` (987 rows), `p_functionalnpc_com_qd` (22),
  `p_functionalnpctable_main` (338), `p_functionalnpctable_qd` (6). Merged meta is
  1353 rows with 0 conflicts.
- The cafe NPC is `17010100`, MapID `100001001001`, Type `102`
  (NormalConversationNPC), TemplateID `102038`, ImportantNPC `1`. Its `_Com` row
  has no Position/Rotation because the official server supplies placement through
  `SC_NPC_POS_RES` (24461). Official capture `mitm-1797807700-1.timeline.json`
  carries pos `[13983752, 3287555, 3214152]`, rot `[0, 18000, 0]`.
- Backfilling all requested-map rows from official 24461 transforms filled 1119
  positionless rows; `data/npcs.json` now has 1227 NPCs across 21 maps (was 273).
- Client log evidence from the 23:15 session: `s_Common_FunctionalNPC.lua:3045
  attempt to index a nil value (field 'Position')` was suppressed 100 times
  repeatedly while walking, matching the missing transforms for the many new
  table rows returned by the old server.
- Proactive lifecycle finding: client `s_CSM_NIR_Manager.lua` caches
  `RequestingStatesMap` until `24503` returns a `Record`; the old generic empty
  response left `Record` nil so `RequestingStatesMap` was never cleared after the
  first interaction. `24500-24503` now persist/echo started (`1`) and finished
  (`2`) records per account.

### Issue 2: motive ascension and character ascension (P1)

- Client tables `P_BreakLimitTable` / `P_MotiveBreakLimitTable` map the
  **current** `BreakLevel` to the `NeedWorldLevel` required to leave that tier
  (`0->1`, `1->2`, ..., `6->0`, `7->0`). Server code checked
  `break_limit(next_break)` / `motive_break_limit(next_break)`, so ascending from
  break 0 at world level 1 wrongly required world level 2 and returned `result=1`
  with no state mutation. This matches tester4's repeated
  `20165 SC_MOTIVE_BREAK {"result":1,"motive_uniq_id":8000000000000000022}`
  at t_ms 312979, 433081 and 446165 and the client `System Error: 1`.
- Both paths lacked an explicit max-break guard. Motive template `301` has a
  `BreakLevel=7` row with empty cost, and character templates have a
  `BreakLevel=6` row; without a cap the handlers could break past the legal cap.
- Character ascension was **not** tested in the real client, so it is not
  reported as a confirmed client-visible bug; the same current-break predicate
  and cap guard were applied to both handlers because they share the table
  semantics. Cumulative bag checks also prevent duplicate/overlapping cost rows
  from panicking or double-deducting.
- Combat-attribute audit: progression/display attributes (`20800`, `20801`,
  `20802`, `20806`, `20807`) are table-driven and refresh after level, ascension,
  refine, equipment and motive changes. Battle payload `20909` still serves
  recovered static rows from `data/battle_attributes.json`
  (`P_SyncBattleDataSystem` 39-field rows); mapping progression attributes into
  those columns requires the missing `C_FixedAttributeTable`/attribute-growth
  evidence. No combat stats or formulas were fabricated.

### Issue 3: Wallborne Maze and collection lifecycle (P1)

- The actual tester4 board is `102050` (template `201`, drop group `9001`, block
  `100001001002`, pos `[140955,40140,34305]`), confirmed from
  `captures/mitm-1798095142-2.timeline.json` (board operate 211109, four dynamic
  children 1000000008..11, collected 211811-212087) and pre-fix
  `mitm-1798120294-1` 20101 lists at 8625/127024/421292 returning `102050
  status=3` and all four children `status=3`, matching the 22:08/22:12
  screenshots. The latest post-fix capture `mitm-1798125310-1` (23:15) did not
  visit or operate `102050`: login map was `100001001001`, 20101 at t=8323 had
  17 items without `102050`, and 20102 occurred only for
  `100106007`/`100108004`. There is no post-fix real-client reproduction of the
  board in the latest capture.
- Official evidence contradicts treating the forced purge as official behavior:
  in `mitm-1797997335-1`, 20101 repeatedly retains `102050:3` after completion,
  and the 20104 reset example at t=7903 deletes static IDs `102041,100221008,
  100221010,100228009` and then resets those same IDs to 1 before 20101. That is
  the official pattern for a normal static collection reset, not proof that
  completed board `102050` is reset. The private server's purge/replay is
  therefore an explicit replay policy for the repeated-maze blocker, separate
  from the official persistent-completion behavior.
- Official evidence also does not prove that the four `20104` children are the
  playable maze physics instance or ball; they are confirmed collection objects
  and reward drops (`12010` pays the five-item reward bundle). Real-client maze
  physics/playability remains unverified.
- Confirmed client-visible defects fixed in the working tree:
  - `gen_collection_positions.py` read `p_collectiontable` with fields 12/23
    swapped (actual field 12 = RadarID, field 23 = CollectionCategory). Category
    is a LowBox/MidBox/HighBox classification, not refresh eligibility;
    `RefreshConfigID` (field 5) and `RewardLimitID` (field 6) are now exported,
    but the refresh tables needed to resolve eligibility were not in the
    extracted layers.
  - 20101 ignored `block_list` and emitted full static rows; official 20101
    returns only requested blocks and minimal `{uniq_id,status}` static entries,
    with full rows only for surviving active dynamic children and destroyed
    dynamic children omitted.
  - `skip_dynamic` (CS_Collection_Get_List field 2) is a statistics query and
    must not mutate collection state or emit reset pushes.
  - The generic stored-UID branch returned early for a persisted container
    parent, bypassing completed-board replay; static containers must route to
    the container branch even when a persisted row exists.
  - Reset only omitted the purged board from 20101 without 20104 push; official
    reset shape is 20104 `delete_uid` followed by minimal status=1 `ntf_list`.
    The active maze could also be purged by a 20100 list or 20102 operate while
    children were still uncollected.
  - A confirmed missing unlock path exists for collection object `104039`
    (template `201`, block `100001001002`): `P_WorldCollectObjTable` has
    `unlock_type=1`, `unlock_param=11120701`; official sequence is winning
    `battle_play_id=11120701` -> 20903 success -> minimal 20104
    `{104039,status=1}` -> 20102 operation.

## Implemented fixes

- `tools/capture/gen_npcs.py`: reusable generator merging the live split NPC
  tables and official 24461 capture transforms, reporting fills and unresolved
  rows without fabricating data. Regenerated `data/npcs.json` (1227 NPCs, 21 maps,
  126 unresolved positionless rows documented). Machine paths come from
  `TINSLEY_PROJECT_DIR`/`TINSLEY_BASETABLE_PAK`/`TINSLEY_PAK_KEY`/`TINSLEY_PAK_PREFIX`.
- `crates/tinsley-server/src/proto.rs`, `gateway.rs`:
  - `CMD_CS_NPC_POS_BY_ID_REQ/RES` (`24462/24463`) by-id NPC navigation query.
  - `CMD_CS_24502`/`CMD_SC_24503` NPC interact record trigger handler with
    account-scoped persistence (`npc_interact_<account>.json`) and `24500/24501`
    full record listing.
  - `progression.rs`/`progression_net.rs`: current-break world-level checks,
    max-break guards for character (`6`) and motive template cap, cumulative
    cost checks, and four Rust regression tests covering success/persistence,
    no-mutation failures, duplicate/replay, missing material/currency, world
    level gates and max-break rejection.
  - Collection runtime now exports `refresh_config_id` (field 5),
    `reward_limit_id` (field 6), and world `unlock_type`/`unlock_param`
    (fields 11/12) alongside corrected `radar_id`/`category`/`reset`.
  - 20101: decodes block_list first, filters requested blocks, omits dynamic rows
    when `skip_dynamic`, emits minimal static rows and full active dynamic rows
    only.
  - 20100: reset scope restricted to requested blocks; `skip_dynamic` never
    mutates state or pushes 20104; resettable completed boards with no active
    children push 20104 `delete_uid` containing the static board and stale
    dynamic children, then minimal status=1 reset, before 20101.
  - 20102: static containers route before the generic stored-child branch;
    completed boards with no active children purge and replay; active boards
    with uncollected children are never purged; completed-board purge sends
    delete_uid for stale dynamic children.
  - 20902 battle success with `battle_result=1` and matching
    `battle_play_id` unlocks world collection objects with
    `unlock_type=1, unlock_param=play_id`, persists `unlocked_world`, and pushes
    minimal 20104 status=1. Locked world objects are rejected on 20102 and do not
    spawn children before unlock.
- `tools/capture/test_wallborne_maze.py`: asserts 4 separate official-field
  20104 child frames followed by one minimal parent 20103, unique IDs, weighted
  cfgs, locations/timestamps, positive/unrelated/skip_dynamic block queries with
  zero mutations/pushes, active-child preservation, direct completed reoperate
  without 20100, exact delete membership and ordered
  `[20104 delete, 20104 reset, 20101]`, 104039 battle-win unlock fixture,
  config field mapping and no double pay on replay.
- `tools/capture/test_npc_lifecycle.py`: asserts 24461/24462 cafe NPC transform,
  24502/24503 record echo, 24501 persistence after reconnect, 10303 cafe action,
  shop 202 ordering and reconnect.
- `tools/capture/test_integrated_gameplay.py`: collection fixture now wins battle
  11120701 before operating gated `104039`, and persistence asserts completed
  static parent `204004:2` while destroyed dynamic children are not replayed.
- `tools/capture/test_revelation_lifecycle.py`: daily-cap counter reset in the
  presentation test so a bad roll streak does not turn the 160-pull search into
  a flaky failure.

## Related systems proactively audited

- NPC table categories and templates: all 1353 meta rows merged across Com,
  Com_QD, Main and QD tables; types present in the 21-map output include
  SavePoint 101, NormalConversationNPC 102, CaseInspectNPC 103,
  WorldDungeonNPC 104, Billboard 105, TeleportPoint 106, HorseRaceNPC 107,
  Observeboard 108, AssistantArea 109, CompanionNPC 113 and TaskNPC 115.
- Client NPC lifecycle: template table lookup, `ActiveGateApprovedSet`,
  `TaskNPCLoadingDataByID`, by-id navigation, and interact record state cache.
- Character/motive ascension lifecycle: world-level gate semantics, max-break
  rows, cost deduction atomicity, persistence, 20802 attribute notification and
  detailed attributes.
- Collection/maze lifecycle: static board default state, dynamic child spawn,
  from_type/from_id/from_location/rotation fields, block filtering, active-child
  preservation, completed-board replay notifications, battle-win unlock and
  static reset notification ordering.
- Combat attribute pipeline: battle 20909 static row serving documented as an
  evidence-gated remaining gap, not claimed as progression-derived.

## Automated verification

- `cargo test --workspace`: 93 passed, 0 failed (includes 4 new ascension tests).
- `tools/capture/test_npc_lifecycle.py`: PASS.
- `tools/capture/test_wallborne_maze.py`: PASS (extended official child fields,
  block/skip_dynamic queries, reset/delete ordering, active-child preservation,
  direct reoperate, 104039 battle unlock, config mapping, no double pay).
- `tools/capture/test_revelation_lifecycle.py`: PASS.
- `tools/capture/test_integrated_gameplay.py --port 41003`: PASS across 30
  synthetic accounts.
- `tools/capture/test_server_waits.py`: PASS (7 itestwait accounts).
- `tools/capture/test_gate4_mechanics.py`: PASS.
- Release build `cargo build --release -p tinsley-server`: PASS.

## Remaining real-client verification requirements

1. Re-enter the cafe with tester4 and confirm NPC `17010100` is present,
   interactable and opens the ordering conversation; complete `1100304` via a
   legitimate `10303` action and confirm shop 202 ordering and subsequent task
   progression.
2. Confirm the `Position` nil Lua errors disappear or drop to only the two
   unresolved requested-map rows; confirm repeated NPC interactions no longer
   become unresponsive.
3. Retry motive ascension from break 0 at world level 1 on motive uniq
   `8000000000000000022` and confirm 20165 succeeds, cost is deducted once,
   attributes refresh and state persists after reconnect.
4. Character ascension is untested in the real client; verify after motive.
5. Visit board `102050` in map `100001001002`, confirm the board and its
   interactive/puzzle instance are usable, operate it, confirm movable
   children/ball physics (not just collection drops), collect them, then
   relog/map-switch and confirm the forced replay policy resets the board and
   ball without duplicate rewards.
6. On `104039`, verify the battle `11120701` victory pushes 20104 status=1 and
   allows the collection operation; verify a failed battle does not unlock it.
7. Confirm whether combat stats in real fights reflect legitimate character/
   motive progression; if not, recover `C_FixedAttributeTable`/attribute-growth
   evidence before changing 20909 rows.

## Evidence gaps and unresolved blockers

- 126 positionless NPC rows remain unresolved (mostly instance/tutorial maps not
  covered by official 24461 captures; 50 on `101001001001`, 2 in requested map
  `100001002004`). They are omitted rather than given fabricated coordinates.
- No post-fix real-client capture/screenshot of board `102050` exists; the 23:15
  capture did not visit it. Official persistence keeps `102050:3` and does not
  demonstrate a maze reset; the private reset is an explicit replay policy.
- A previously operated static board may still have a queued/20-second
  client-side force-destroy; a 20104 status=1 reset may be cancelled or delayed
  until that pending destruction drains or the client relogs. Real-client
  confirmation is required.
- `RefreshConfigID`/`RewardLimitID` are exported, but `p_refreshconfigtable` and
  `p_refreshtable` were not present in the extracted table layers, so refresh
  eligibility is not derived from category/radar; the current reset flag remains
  an explicit legacy replay policy.
- Battle attribute mapping from progression attributes to 39 combat columns is
  evidence-gated; static `battle_attributes.json` remains unchanged.
- The single authorized Astra High read-only verification was used for the
  Wallborne Maze investigation and its corrections are incorporated above; no
  additional Astra delegation was used.

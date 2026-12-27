# QA-006 investigation — Reactor Catalyst cannot be equipped

Proven from the real-client capture, client Lua, tracked server source and authored
item data. Evidence: `captures/mitm-1798344133-2.timeline.json` (t_ms 1,919,238 …
1,971,716), `data/logs/mitm-1798344133-2.log`, `data/recorder.log` lines 3077–3160,
`recon/scripts_src/*`, `crates/tinsley-server/src/{gateway.rs,proto.rs}`,
`data/progression.json`. Read-only investigation note.

## Root cause — team-save packet drops member `gem_slots`

- **Request** (repeated 10× at t_ms `1,919,238; 1,919,940; 1,921,277; 1,921,432;
  1,921,586; 1,921,739; 1,922,346; 1,922,592; 1,922,835; 1,923,594` — identical, ~0.6 s
  apart; 11th at `1,971,716` on another member): `CS_REQ_CHARACTER_UPDATE_TEAM`
  (cmd 10108), `team_id 1`, `member_slot_id 1`, with
  `gem_slots:[{gem_slot_id:1, gem_itemid:21501028, gem_state:1}]`; members 1–4 are
  characters 1001/1008/1503/1016 (inst 7362406472674001001/008/503/016). The 11th
  request targets `member_slot_id 3`, `gem_itemid 21501037`.
  Raw wire: `0a51 0801 1a1a 0801 2209 0801 10e4a8a00a 1801 …` → team_data field 1 /
  member (field 3) field 4 `gem_slots` = {slot 1, item 21501028, state 1}.
- **Response** (1–5 ms later each time): `SC_NTF_CHARACTER_UPDATE_TEAM` (10109),
  result 0, same 4 members **without `gem_slots`**, plus attrib_data/liquid. No error.
- **Server**: `gateway.rs:5423-5472` (`CMD_CS_CHARACTER_UPDATE_TEAM`) parses only member
  fields 1–3 (slot/inst/cid) and ignores field 4. Reply is built by
  `proto::sc_character_update_team` (`gateway.rs:5467` → `proto.rs:2099-2116` →
  `team_data_pairs` `proto.rs:912-919` → `team_member` `proto.rs:892-898`), which writes
  only fields 1, 2, 3. `save_team` (`gateway.rs:9781-9789`) persists only `slot` and
  `members:[[inst,cid]]`.
- **Client**: Equip button → `c_UMG_Gem_Equip_GemInfo.lua:312-315` →
  `s_CSM_G_GemUISystem.lua:846 ChangeGemInSlot` → `s_CSM_PDD_GemData.lua:702 ApplyGem` →
  `s_CSM_PDD_TeamData.lua:1449 SetGemData` → `ReqUpdateTeam` (`:439`) →
  `MakeCS_TeamDataMsg` (`:807-863`, adds gem_slots when gem_itemid > 0) → 10108. On the
  reply, `OnTeamUpdateRsp` (`:460-515`) calls
  `GemDataManager:UpdateGemData(team_id, msg.team_data)`; missing gem_slots →
  `InitGemDataMsg` (`s_CSM_PDD_GemData.lua:141-181`) creates empty 4×3 slots and
  `_setGemData` (`:293-340`) resets to EMPTY → UI refreshes unequipped. Nothing changes,
  no toast.

## Quest context (correction)

- Attempts happened in **task 11006** (1,796,692–2,421,371 ms), step 11006012 active —
  not 11008 (no 10108 traffic in 11008's window). Localization `1511004037
  "All Becomes Clear"` (adjacent `1511004036 "Act II"`, `1511004013 "Crime"` = 11004)
  makes 11006 All Becomes Clear (inference).
- Instruction + grant is step **11006011** / action **1100601100** (active
  1,883,573–1,905,574 ms): `target_type 34`, `server_target_type 1`,
  `client_param1 "20007,30062"`, `server_param1 "21501037#1"`. At 1,905,487 client
  sends `CS_TASK_ACTION_UPDATE 1100601100`; at 1,905,574 server sends
  `SC_ITEM_BAG_CHANGE_NTF reason 10 items:[{21501037,1}]` and step→11006012. No step in
  11004–11009 has an equip/catalyst server target; 11008 steps contain none.

## Authored data and client-side cost/power rules

- `data/progression.json items`: 21501028, 21501037, 21501022 → `show_type 13, rare 4,
  hold_limit 1`. Bag: at 1,794,251 ms only 21501028; 21501037 granted 1,905,574; at
  2,560,710 ms bag has 21501028 + 21501037 + 21501022 (matches "Golden Topaz and
  Asphaltnium available" plus a third).
- Name mapping (strong inference): c_en loc id = item_id + 1,678,509,100 →
  21501028→1700010128 "Golden Topaz", 21501037→1700010137 "Asphaltnium",
  21501022→1700010122 "Heavy Black Lead"; Jovian = loc 1700000513.
- Cost/power-limit semantics are client-side and the tables (`P_GemTable`,
  `P_GemGlobalConfig`, `P_WorldLevelTable`) are not extracted into repo data:
  `MaxCost = P_WorldLevelTable[world_level_max].max_gem_cost` (=1 at WL 1 → "Power
  Limit 0/1", `s_CSM_PDD_GemData.lua:351-366`); `MaxGemNum = 3` from GemGlobalConfig
  `MaxGemPerCharacter` (`:375-397`); `_getCharacterGemCost` (`:668-682`) sums
  `GemCostConfig[ordinal]`; `_canApplyGemData` (`:811-890`) checks bag ownership
  (`GetItemNumByID > 0`), slot range, same-gem, cost, element limits. Cost tips UI
  `c_UMG_Gem_Equip_GemInfo.lua:296-311`.

## Secondary shared-system gaps (code-verified)

- Server has **zero** gem references (`grep -rniE "\bgem" crates/tinsley-server/src`
  → 0 hits).
- No handlers for 10134 `CS_TMP_TEAM_UPDATE_GEM_REQ`, 10124
  `CS_CHARACTER_UPDATE_TMP_TEAM`, 22900 `CS_WANTED_GEMS_REQ`, 22910 auto-equip → generic
  fallback `gateway.rs:7724-7730` replies cmd+1 with empty body. `gateway.rs:7166-7171`
  22913→22914 returns empty `gem_chain`. No capture ever contained 10134/10124/22900.
- Client tmp-team path `s_CSM_PDD_TeamData.lua:1570-1596 SetGemData_TmpTeam` silently
  returns when `TravelMap` is set (`:882-885`) or temp copy is nil; sends 10124/10134
  otherwise. Not exercised in this capture.

## Fix direction (shared team system, no quest-specific bypass)

1. Extend 10108 to parse member field 4 `gem_slots` (slot/item/state); validate
   ownership, slot range (≤3, unique slots), duplicate gem, cost ≤ world-level
   `max_gem_cost`, element limits; reject invalid equip with a proper non-zero result.
2. Persist gems with the team (`save_team` / `load_team`) and echo `gem_slots` in
   `team_member` and all team builders (10109, 10121, 10133/cur/tmp) so the client's
   `UpdateGemData` reflects state across reconnect.
3. Implement 10134→10135 / 10124→10125, 22900→22901, 22910 as supported; stop using the
   empty-body fallback for gem commands.
4. Combat effect semantics remain evidence-gated (client-only `GetGemTagValue` `:916`,
   `GetCurrentTeamAffixesByCharacterID` `:979`); do not claim official combat effect.

Regression ideas: proto round-trip includes gem_slots; equip 21501028 in slot 1 →
reply has gem, persisted across reload/reconnect (10121); reject unowned/duplicate/4th
gem/cost over limit/bad slot with non-zero result; unequip clears; tmp-team round-trip.

Note: `data/recorder.log` timestamps run about +40 s ahead of session-2 t_ms due to
session-start alignment; its 10108/10109 lines 3077–3160 confirm the same 10+1 pairs.

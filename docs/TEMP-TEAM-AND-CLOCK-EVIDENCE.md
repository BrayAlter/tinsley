# Temporary-team lifecycle and world-clock evidence

Read-only research report at `HEAD ff1496f` (`server: add case/clue/stage catalog and quest
target systems 7/8/17/34/35/36`). Scope: Batch 4 subsystem 1 (temporary teams) and subsystem 2
(world clock). No Rust, tools, data or other docs were modified.

Evidence cited below:
- Rust: `crates/tinsley-server/src/{gateway,tmp_teams,proto,attributes,progression,tasks}.rs`
- Data: `data/{tmp_teams,map_teams,temporary_characters}.json`
- Proto definitions: `recon/project_extract/SilverPalace/Content/Proto/{cs,comm}/*.proto`
- Client Lua: `recon/scripts_src/*.lua` (extracted client scripts)
- Official captures: `captures/mitm-1797929621-1.timeline.{txt,json}` ("capture A") and
  `captures/mitm-1797940676-1.timeline.{txt,json}` ("capture B"). Times are capture `t_ms`.

---

# 1. Temporary-team lifecycle

## 1.1 Protocol surface (from shipped proto definitions)

### Story / area temp team (`EnmTmpTeamType`, `ProtoCommMacroEnum.lua:1461-1469`)

| ID | Name | Meaning |
|---:|---|---|
| 0 | `ENM_TMP_TEAM_TYPE_NONE` | normal/owned team |
| 2 | `DUNGEON` | |
| 3 | `WANTED` | |
| 5 | `ABYSS` | |
| 6 | `WORLD` | story/area checker team (persistent task object source) |
| 7 | `MAP` | map-entry / LA team (map id source) |
| 8 | `DUNGEON_CONFIG` | |

`cs_character_team.proto:939-233`:

- `CS_Set_Tmp_Team_Req` (cmd **10132**): `team_type` int32 field 1, `team_src`
  (`TeamSrc {src uint64=1, src_ext uint64=2}`) field 2.
- `SC_Set_Tmp_Team_Rsp` (cmd **10133**): `result` int32 field 1, `team_type` int32 field 2,
  `team_src` field 3, `cur_team` (`CurTeamData`) field 4.
- `CurTeamData`: `team_type=1`, `team_src=2`, `using_member_slot=3`, `team_data=4`
  (`team_id=1`, `name=2`, repeated `member_data=3 {member_slot_id=1, inst_id=2,
  character_id=3, gem_slots=4}`), deprecated `temporary_liquid=5`, repeated
  `attrib_data=6` (`PBCharacterAttribData {inst_id=1, repeated PBAttribDataElem
  attrib_data=2}`), repeated `character_temporary_liquid=7`
  (`CharacterTemporaryLiquid {chara_uid=1, value=2}`, `comm_data.proto:132-136`).
- `CS_Character_Teams` **10120** -> `SC_Character_Teams` **10121**:
  `result=1`, repeated `teams=2` (normal TeamData list), `cur_team=3`.
- `CS_Character_Cur_Team_Req` **10149** -> `SC_Character_Cur_Team_Rsp` **10150**:
  `result=1`, `cur_team=2`.
- `CS_Character_Update_Tmp_Team` **10134** -> `SC_Character_Update_Tmp_Team` **10135**
  (`team_type=1`, repeated `TmpTeamData {team_src=1, team_data=2}` field 2/3) and
  `CS_CHARACTER_TMP_TEAM_QUERY` **10130** -> **10131** exist in the proto/Lua but are not
  implemented in PS and were not observed in either official capture.

### Temp characters

`cs_tmp_character.proto`:

- `TmpCharacterData`: `inst_id uint64=1`, `tmp_character_id uint32=2` (key of
  `P_TmpCharacterTable`), `source uint32=3` (`EnmTmpCharacterSource`: 0 GM, 1 TMP_TEAM,
  2 TRIAL; `ProtoCommMacroEnum.lua:1596-1600`), repeated `attrib_data` (PBAttribDataElem) field 4.
- `CS_TmpCharacter_List_Req` **23300** -> `SC_TmpCharacter_List_Rsp` **23301**:
  `result=1`, repeated `list=2`.
- `SC_TmpCharacter_Add_Ntf` **23302**: repeated `list=1` (official sends one frame per temp
  character).
- `SC_TmpCharacter_Del_Ntf` **23303**: repeated `uint64 list=1` (packed ids; official
  captures send one id per frame).

### Attrib queries

`cs_attrib.proto`:

- `CS_Outside_Attrib_Query` **20800**: repeated `uint64 inst_id=1` (proto3 packed on wire).
- `SC_Outside_Attrib_Query` **20801**: `result=1`, repeated `PBCharacterAttribData data=2`.
- `SC_Outside_Attrib_Ntf` **20802**: `PBCharacterAttribData data=1`.

## 1.2 Official client lifecycle (Lua source)

Two independent client systems issue `10132`:

1. **Area checker / story team** (`s_CSM_PDD_SwitchTempTeam.lua:38-81`,
   `s_CSM_PDD_TempTeam.lua:118-131`). When task persistent object `PersistData.ID` enables
   `SwitchTempTeam`, the client sends `team_type=6`, `team_src.src=PersistData.ID`,
   `src_ext=PersistData.TaskType` (observed `1`). On disable it calls
   `SwitchTempTeamToMainTeam()` -> `10132 {team_type=0, team_src={}}`
   (`s_CSM_PDD_TempTeam.lua:147-151`). It skips a redundant request if the current team id
   already equals the persistent object's `ObjectParam` (`s_CSM_PDD_SwitchTempTeam.lua:83-99`).
2. **LA / map team** (`s_CSM_PDD_TempTeam.lua:141-145`). `SwitchTempTeamFromLA({src,
   src_ext})` sends `team_type=7`, `src=map id`, `src_ext=origin_step`
   (`lt_Common_TaskSystem_Action_ChangeTmpTeam.lua:33-44`). Official capture B's map team
   request/response uses `src=212001001001`, `src_ext` omitted (=0).
3. `s_BW_WEE_WorldEnemyEncounter.lua:284-312` also calls `SwitchTempTeamFromLA` and
   `SwitchTempTeamToMainTeam`, showing a third caller sharing the same single current temp
   team slot.
4. LockTOD / clock is a separate persistent object `SystemType 24`
   (`DataEnumTypeConfig.lua:1496`), unrelated to temp teams.

On response (`s_CSM_PDD_TempTeam.lua:200-211` -> `s_CSM_PDD_TeamData.lua:536-671`):

- `cur_team.team_type == 0` selects the owned/normal team container; non-zero selects the
  single `TEMP_TEAM_INDEX` container. Client copies `team_data.member_data`, replaces
  `attrib_data` into `TempCharacterAttribute` / `CharacterAttribute`, and copies
  `character_temporary_liquid` via `UpdateLiquid`.
- Client has **one** temp team container, not one per source. It also maintains the normal
  `teams` list from `10121.teams` independently of `cur_team`.
- Reconnect (`s_CSM_PDD_TeamData.lua:2708-2759`): on disconnect `IsDisConnected=true`; on
  establish, if a `10132` request was pending (`TmpTeamMsgCopy`) and the server's current
  team (`10121.cur_team`) does not already match `(team_type, team_src.src, team_src.src_ext)`,
  the client resends the pending request. If it already matches, it re-assembles the temp
  team without resending. Therefore `10121.cur_team` (and `23300/23301`) must reflect the
  active temp team after reconnect, otherwise the client either resends or silently falls
  back to the normal team.

## 1.3 Official capture facts

### Story teams (capture A, `mitm-1797929621-1`)

| t_ms | Dir | Cmd | Payload (abridged) |
|---:|---|---|---|
| 171663 | c2s | 10132 | `team_type=6`, `team_src={src=100010146, src_ext=1}` |
| 171796 | s2c | 23302 | one temp char: `inst_id=73624064726741540`, `tmp_character_id=1009001`, `source=1`, 13 attrib rows |
| 171796 | s2c | 10133 | `team_type=6`, `team_src={100010146,1}`, `cur_team.team_type=6`, `using_member_slot=1`, `team_data.team_id=12` (P_TmpTeamTable id), member `{slot 1, inst 73624064726741540, cid 1002}`, `attrib_data[6]` for member, `character_temporary_liquid[7]` for member |
| 171796 | s2c | 20802 | `data.inst_id=73624064726741249` (owned main, 12 rows), then `data.inst_id=73624064726741540` (temp, 13 rows) |
| 283796 | c2s | 10132 | `team_type=6`, `team_src={src=100010135, src_ext=1}` |
| 283938 | s2c | 23303 | deletes old temp `73624064726741540` (packed hex `a4e4d487a696e48201`) |
| 283938 | s2c | 23302 | new temp `inst=73624064726741760` tmp 1011001; then separate 23302 `inst=73624064726741761` tmp 1011002 |
| 283938 | s2c | 10133 | `team_data.team_id=13`, members `{slot1, 73624064726741760, cid 1001}`, `{slot2, 73624064726741761, cid 1002}`, attribs + liquids |
| 283938 | s2c | 20802 | owned main `73624064726741249`, then both temps (ascending inst id) |
| 621213 | c2s | 10132 | clear: `team_src={}` (team_type omitted = 0) |
| 621352 | s2c | 23303 ×2 | one frame per deleted temp (`73624064726741760`, `...761`) |
| 621352 | s2c | 10133 | `team_src={}`; `cur_team` has **no team_type/team_src**, `using_member_slot=1`, `team_data.team_id=1`, saved team member `{inst 73624064726741249, cid 1001}`, `attrib_data[6]`, `character_temporary_liquid[7]` |
| 621352 | s2c | 20802 | restored owned member `73624064726741249` |

### Map team (capture B, `mitm-1797940676-1`)

| t_ms | Dir | Cmd | Payload (abridged) |
|---:|---|---|---|
| 224272 | s2c | 10014/10017 then 23302 | entering map `212001001001` (`map_type=2`): one `23302` with `inst=72229883983082957`, `tmp_character_id=1006001`, `source=1`, 13 rows. **No 10133 and no CS 10132** for the map team. |
| 233850 | c2s | 23300 | temp list request (post-map-load query burst) |
| 234065 | s2c | 20801 | three owned characters (`73624064726741249`, `...42916`, `...43353`), 12 rows each — **not** the temp character |
| 234065 | s2c | 23301 | active temp list contains `inst=72229883983082957`, tmp 1006001, source 1, 13 rows |
| 234065 | s2c | 10121 | `teams[2]` = normal owned team team_id 1 (3 members); `cur_team[3]` = `team_type=7`, `team_src.src=212001001001` (no src_ext), `using_member_slot=1`, `team_data.team_id=6`, member `{slot1, 72229883983082957, cid 1001}`, attrib_data[6] 13 rows, liquid[7] |
| 299703 | c2s | 10013 | leave Mind Palace back to host map `100001001001` |
| 299946 | s2c | 23303 | deletes map temp `72229883983082957` (hex `cdebea87a696a78001`); no 10133 |
| 311957/312119 | c2s/s2c | 23300/23301 | temp list now empty; 10121 returns normal owned team (3 members) |

### Another story team and clear with a multi-member saved team (capture B)

| t_ms | Dir | Cmd | Payload (abridged) |
|---:|---|---|---|
| 363981 | c2s | 10132 | `team_type=6`, `src=1100216`, `src_ext=1` |
| 364245/364255 | s2c | 23302 ×2 | `inst=72229883983083273` tmp 100120; `inst=72229883983083274` tmp 100620 |
| 364255 | s2c | 10133 | `team_data.team_id=16`, members cid 1001 + fixed 1006, attribs + liquids |
| 364255 | s2c | 20802 ×5 | temp 83273 (13 rows), temp 83274 (14 rows), owned 41249, owned 42916, owned 43353 (12 rows each) |
| 402333 | c2s | 10132 | clear `team_src={}` |
| 402463/402464 | s2c | 23303 ×2 | one frame per temp |
| 402464 | s2c | 10133 | restored `cur_team`: no team_type/team_src, team_id=1 with **all three** saved members (41249/1001, 42916/1006, 43353/1011), attrib_data[6] for all three, liquids `[41249 value 1000000, 42916 value 906698, 43353 no value]` |
| 402464 | s2c | 20802 ×3 | restored owned members (all three) |

### Key official invariants

- Temp instance ids are **opaque, stable while active, and server-allocated**. Capture A:
  owned `73624064726741249`, temp `73624064726741540` then `...1760/...1761`. Capture B:
  owned `73624064726741249`, temp `72229883983082957` then `...83273/...83274`. Owned and
  temp ids share the same ~7.36e16 magnitude/namespace; values advance across activations
  (41540 -> 41760; 82957 -> 83273), consistent with a server-side allocator, not a formula
  from role/team ids. `23302`, `23303`, `23301`, `10133`, `10121`, `20802` all carry the
  exact same instance id for a given active member.
- Source key is the tuple `(team_type, team_src.src, team_src.src_ext)`. Story: type 6 +
  persistent task object id + `src_ext=TaskType` (1). Map: type 7 + map id + `src_ext=0`
  (client can pass origin step).
- `10133.teams` uses the P_TmpTeamTable id (12/13/16), never 0. `10121.teams` holds the
  owned normal teams; `10121.cur_team` is the temp team when one is active.
- Temp add/delete are separate per-character frames in official captures (`23302` one entry
  per frame; `23303` one id per frame).
- Official 20802 order matches ascending `inst_id` in all observed teams (main before temp
  when main id is lower, temps first when temp ids are lower).
- Clearing a temp team restores the **saved normal team** (all members, slots, attributes,
  and per-member temporary liquid values), not a single main character. `10133` restore has
  `team_src={}`, cur_team without `team_type`/`team_src`, and a following `20802` per
  restored member.
- Map entry pushes `23302` only; map exit pushes `23303` only. The subsequent post-load
  query burst (`23300`, `20800`, `10121`, ...) exposes the active map temp team and then
  the normal team after deletion.

## 1.4 Current PS implementation and bugs

Relevant code:
- `crates/tinsley-server/src/tmp_teams.rs:27-153`: `TmpTeam` deserializes only `team_id`,
  `select_main`, `step_end`, `members`; `data/tmp_teams.json` also carries `map_id`,
  `task_id`, `step_start` (see `recon/extract_tmp_teams.py:115-123`) which are silently
  dropped. `MapTmpTeams` is keyed only by map id (`tmp_teams.rs:59-104`).
- `gateway.rs:2499-2509`: per-connection `tmp_chars: Vec<(inst, tmp_id)>`,
  `map_tmp: Option<(map_id, team_id, members, tmp_ids, slot)>`, `active_tmp_src: u64`.
  None are persisted; a reconnect starts with all three empty.
- `gateway.rs:2757-2793`: map temp push in `10013` (`CMD_CS_ENTER_MAP`), deletes previous
  map temp if map id differs, pushes `23302` and stores `map_tmp`.
- `gateway.rs:4208-4214`: `10150` always returns normal team; does not consider temp team.
- `gateway.rs:4165-4174`: `10121` passes only `map_tmp` as `cur_team`; story temp team never
  appears in `10121` or `10150`.
- `gateway.rs:4215-4348`: `10132` handler: stale check by `step_end` and current main task
  step; team_type 0 branch makes a singleton main team; temp branch deletes old `tmp_chars`,
  assigns `tmp_chars`/`active_tmp_src`, pushes `23302` one per member, pushes `20802` temp
  members then main; `23303` is a single frame with all old ids packed.
- `gateway.rs:3304-3336`: auto-cleanup after any `10303` task action whose action def has
  `target_type==6` and `client_param1 == active_tmp_src`; sends `23303` + `10133` restore
  with singleton main team.
- `gateway.rs:4349-4358`: `23300` returns `tmp_chars` plus `map_tmp` members (dedup by inst).
- `gateway.rs:5957-5975`: `20800`; if empty uses main character id as a fake inst id;
  calls `proto::sc_outside_attrib_query`.
- `proto.rs:747-778` `sc_outside_attrib_query`: for each requested id calls
  `attributes::temp_attributes(id as u32)`. `proto.rs:864-919` `attrib_data_for` and
  `temp_attrib_data`; `proto.rs:963-987` `sc_set_tmp_team_rsp`; `proto.rs:993-998`
  `temp_character_inst_id`; `proto.rs:1952-2001` `10121`/`10150` builders.
- `proto.rs:828-836` `cur_team_data`: emits `team_src {src:1}` and `team_id=1` for normal
  team; `proto.rs:1933-1946` `10109`; `proto.rs:2237` `20802` uses `attrib_data_for(inst)`.

### Confirmed bugs / gaps

| # | Bug | Evidence / effect |
|---:|---|---|
| T1 | **Opaque/derived inst id formula collides.** `temp_character_inst_id(role_id, team_id, index) = 74e15 + (role_id % 1e9)*10000 + (team_id % 100)*100 + index % 100` (`proto.rs:993-998`). Two accounts whose role ids share the low 9 digits collide; team ids differing by 100 collide (`10` vs `10010`, `4` vs `104`); same `(role, team_id, slot)` from two different sources (e.g. map team 4 and story team 4, or map team 6 and story team 6) produces identical inst ids. Official ids are not derived from role/team: B owned `73624064726741249` and temp `72229883983082957`; A temp ids `73624064726741540` -> `73624064726741760/61`. | Duplicate inst ids cause wrong delete/add and client container key collisions. |
| T2 | **Single `active_tmp_src: u64` loses the source key.** It stores only `src`, dropping `team_type` and `src_ext`, and overwrites on any new source. There is no stack/set of active sources. If source A is active, source B activates (replaces `tmp_chars`), then B ends, PS restores the main team even though A is still active. | `gateway.rs:2509, 4297-4306, 4340-4344, 3306-3325`; client can hold two independent `SwitchTempTeam` sources (area persistent object + LA map team / world encounter). Overlapping-source official behavior is not captured (unknown), but dropping A is incorrect under any multi-source model. |
| T3 | **Story temp team never clears `map_tmp`; map temp never clears `tmp_chars`.** `10132 team_type=0` only clears `tmp_chars`/`active_tmp_src`; `map_tmp` remains and `10121` still serves it. Entering a map while story temp active adds map temp chars without removing story temp chars; `23300` then returns both; `10133` from story later leaves map temp active. | `gateway.rs:4297-4344, 2757-2793, 4349-4358`. Overlap not evidenced officially. |
| T4 | **`10133` clear restore is a singleton with wrong ids and missing data.** Restore calls `sc_set_tmp_team_rsp(0,0,0,1,&[(cid as u64,cid)],&[],1)` (`gateway.rs:3319-3322, 4338-4339`). `cid as u64` is the small character id (1001/1002), not the owned inst id (`73624064726741249`). `cur_team_data` also emits `team_src {src:1}` (`proto.rs:828-836`) whereas official restore omits team_src. Saved team members beyond main are dropped; `attrib_data[6]` and `character_temporary_liquid[7]` are omitted; no trailing `20802` for restored members. Official capture B 402464 restores 3 members with attribs and liquid values. | Client `UpdateTmpTeamToMainTeamData` replaces `cur_team` from this message; loses party/liquid and uses fake inst ids. |
| T5 | **`23303` packing differs.** PS sends one `SC_TmpCharacter_Del_Ntf` containing all old ids packed in field 1 (`gateway.rs:4298-4303, 4340-4343`; `proto.rs:1059-1070`). Official sends one frame per id in every multi-temp clear/switch observed (A 621352 ×2; B 402463/402464 ×2). | Client tolerates repeated list, but official ordering/segmentation differs. Low risk, protocol fidelity gap. |
| T6 | **Missing `20802` after restore and incomplete `20802` set after temp activation.** PS sends 20802 only for temp members + main (`gateway.rs:4319-4334`); official B 364255 sends 20802 for temp members **and all three saved owned members** (because they are in the resulting team's attribute set), and restore B 402464 sends 20802 for all three restored members. PS sends none on clear/auto-restore. | Client stats can stay stale for non-main owned members and after returning to normal team. |
| T7 | **`20802` order differs.** Official order matches ascending `inst_id`; PS sends temp members then main. Because PS owned inst ids are `7.3624e18` (`proto.rs:743-745`) while temp ids are `7.4e16`, sorting is not equivalent. Official owned/temp ids are both ~`7.3624e16` (A main `73624064726741249` < temp `73624064726741540`; A/B all sequences ascending). | Visible frame order mismatch, and the owned-id magnitude is 100× official. |
| T8 | **`20800/20801` temp lookup is broken.** `CS_Outside_Attrib_Query` ids are instance ids (7.36e16). `sc_outside_attrib_query` casts `id as u32` and calls `temp_attributes` keyed by `tmp_character_id` (`proto.rs:753-774`), so temp lookups always miss/truncate and fall back to `BASE_ATTRIBUTES`. There is no inst_id -> tmp_character_id map. Empty `20800` returns only the main character with `inst_id` = small character id (`gateway.rs:5957-5975`), while official empty queries return **all owned roster characters** with their real owned inst ids and 12 attribute rows (B 234065: 3 entries; A 933994: 2 entries) and do not include the active temp char. `attrib_data_for(inst)` (`proto.rs:864-890`) has the same truncation for 10109/10121/10150/20802 owned members, so every owned character gets the flat `BASE_ATTRIBUTES` instead of its profile. | Wrong attributes for temp queries and normal team attribute blocks; wrong inst ids. |
| T9 | **Temp attributes keyed by inst id in `10121/10150`.** For temp cur_team PS uses `temp_attrib_data(inst, tid)` correctly in `cur_team_data_full` (`proto.rs:929-959`), but `10121` only supplies `map_tmp` and `10150` never does; `10109` uses `attrib_data_for(inst)` which cannot resolve temp. | Query paths not coherent for story temp. |
| T10 | **No reconnect persistence.** `tmp_chars`, `map_tmp`, `active_tmp_src` are connection-local (`gateway.rs:2499-2509`). On reconnect `23300` returns empty, `10121` returns normal team, `10150` returns normal team; map temp is only re-pushed if client sends `10013` again; story temp is never restored. Client `OnEstablished` compares `10121.cur_team` against pending request and may resend or accept normal team, causing temp loss/duplicate pushes. Official post-map query B 234065 returns active map temp in `23301` and `10121.cur_team`. | Reconnect loses active temp team identity and membership. |
| T11 | **Stale/removal logic is narrow.** `step_end` check only consults the main task state and only for `TMP_TEAMS`; map source is not checked against current map/step. Auto-removal fires on any `10303` for an action def with `target_type==6 && client_param1==active_tmp_src`, regardless of task type/step and even if the action was already at progress 1; it cannot restore another active source. | `gateway.rs:4240-4263, 3304-3336`. |
| T12 | **`tmp_teams.json` lifetime fields dropped.** `TmpTeam` struct lacks `map_id`, `task_id`, `step_start` even though JSON has them (`tmp_teams.rs:35-43`; `extract_tmp_teams.py:115-123`); `step_start`/`map_id` cannot be used for activation/stale checks. `MapTmpTeams` ignores `map_team_id`. | Data-model gap for source scoping. |
| T13 | **`23300` dedups by inst but combines conflicting sets; no `source` field variation.** `23300` returns `tmp_chars` + `map_tmp` (`gateway.rs:4349-4358`) using `TmpCharacterData.source=1`; official 23301 after map enter returns the map temp with full attr profile. PS `23301` does include attr data via `tmp_character_data`; that part matches. But combining both teams is not evidenced and can show stale members. |
| T14 | **Unimplemented temp-team edit/query messages.** `10130/10131` (query), `10134/10135` (update temp team), `10136` (`update gem`) are in proto/Lua (`cs_character_team.proto:158-258`) but absent from `gateway.rs`. Not observed in captures; mark unknown priority. |
| T15 | **Owned inst id namespace mismatch.** `owned_inst_id` = `7_362_406_472_674_000_000 + cid` (`proto.rs:743-745`, ~7.36e18) vs official owned `73624064726741249` (~7.36e16). This is outside temp teams but directly affects temp/owned ordering and any code that expects same magnitude. |

## 1.5 Minimal implementation/data-model proposal (temp teams)

No code changed here; this is the smallest model that fits all observed official frames.

### Data model

```rust
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TempSource {
    team_type: u32, // 6 WORLD, 7 MAP
    src: u64,       // persistent task object id (6) or map id (7)
    src_ext: u64,   // TaskType (6) or origin step (7, may be 0)
}

#[derive(Clone, Serialize, Deserialize)]
struct TempMember {
    inst_id: u64,          // server-allocated opaque id, stable while active
    character_id: u32,     // resolved gender-adaptive character
    tmp_char_id: u32,      // P_TmpCharacterTable id (profile key)
}

#[derive(Clone, Serialize, Deserialize)]
struct ActiveTempTeam {
    source: TempSource,
    team_id: u32,          // P_TmpTeamTable id (12/13/16/6)
    using_slot: u32,
    members: Vec<TempMember>,
    activation_seq: u64,   // monotonic; highest active wins
}
```

Per-account persisted state (e.g. beside the existing progress/team files):
- `next_temp_inst_id: u64` (monotonic, initialized near `73624064726741900`; or a shared
  allocator with owned ids if owned ids are moved to the same range). Allocate fresh ids per
  activation; never derive from role/team/slot.
- `temp_teams: Vec<ActiveTempTeam>` (or map keyed by `TempSource`) for currently active
  sources. Keep only the winning team's temp chars pushed to the client, or push all active
  teams' chars if a capture confirms multi-source `23300`; see unknown U1.
- Persist enough to recover after reconnect: active source(s), team_id, slot, member
  `(inst_id, character_id, tmp_char_id)` and `activation_seq`. Map team may alternatively be
  re-derived from persisted `current_map` + `MAP_TEAMS` (with `src_ext` stored) if no map
  step table is needed.
- Extend `TmpTeam` deserialization with `map_id`, `task_id`, `step_start` (already in
  `data/tmp_teams.json`), and `MapTmpTeams` with `map_team_id` if needed.

### Behavior rules (minimal, official-compatible)

1. **Resolve source.** On `10132`:
   - `team_type=0` or empty `team_src`: remove the current/top source (or the source
     identified by non-empty `team_src` if client sends one); then pop the next remaining
     active source if any, otherwise restore the saved normal team.
   - `team_type=6`: resolve `TMP_TEAMS[src]` (verify task_type/src mapping if present);
     stale if the persistent object's end step is at/before the current task step (existing
     check, but use task type and support side tasks).
   - `team_type=7`: resolve `MAP_TEAMS[map_id]`; optionally validate `src_ext` against
     `P_MapTeamTable.StepTmpTeam` (client uses origin_step; capture uses 0).
   - If no entry resolves, either return error result (official result code unknown) or
     restore normal team; current fallback to main is a silent lie.
2. **Idempotence.** If the requested source is already active with the same resolved
   team/members, return the current `10133` without delete/add churn.
3. **Activation ordering.** When activating a new source that becomes current:
   - allocate new inst ids for its members (once, persist them);
   - push `23303` one frame per previously pushed temp char (if replacing current);
   - push `23302` one frame per new temp char, in `TmpCharacters` order;
   - push `10133` with `team_type`, `team_src`, `cur_team` (`team_id` = P_TmpTeamTable id,
     members with real inst ids, `attrib_data[6]` from temp profile keyed by tmp id,
     `character_temporary_liquid[7]` per member);
   - push `20802` for every member of the resulting current team (temp members + saved
     normal team members), using each real inst id and its profile, sorted ascending by
     `inst_id` to match captures.
4. **Clear/restore.** On source end/clear:
   - push `23303` one frame per removed temp id;
   - restore from the saved normal team file: `10133 {result=0, team_src={}, cur_team}` with
     no `team_type`/no `team_src`, `using_member_slot` = saved slot, `team_data.team_id=1`
     with all saved members using owned inst ids, `attrib_data[6]` for every member,
     `character_temporary_liquid[7]` with saved values (omit zero value field as official
     does);
   - push `20802` for each restored member;
   - if another active source remains, instead reconstruct/switch to it (see unknown U1).
5. **Map lifecycle.** Keep `23302` on map enter (after `10014/10017`) and `23303` on map
   leave, no `10133`, exactly as captures A/B. Do not leave `map_tmp` visible after
   `10132 team_type=0` or after leaving the map. Use one current-team source stack; do not
   let `tmp_chars` and `map_tmp` both be considered current.
6. **Queries.**
   - `23300/23301`: return all currently active/pushed temp chars with `source=1` and full
     `attrib_data`, including the map temp after map enter and after reconnect.
   - `10120/10121`: `teams` = saved owned teams; `cur_team` = current temp team
     (`team_type` 6/7, `team_src`, P_TmpTeamTable id, members, attrs, liquids) or normal
     saved team if none. Same for `10149/10150`.
   - `20800/20801`: build `inst_id -> profile` from saved owned roster + active temp members;
     empty request returns all owned roster characters with owned inst ids and profiles;
     explicit ids resolve temp via its stored `tmp_char_id` (never cast inst to u32) and owned
     via `owned_character_id`. Emit real inst ids in `PBCharacterAttribData.inst_id`.
   - `20802` helper uses the same profile resolver for owned and temp ids.
7. **Reconnect.** Load persisted active temp state before the first `10121/23300/20800`
   responses; return the same ids/team as before disconnect so client `OnEstablished` does
   not resend or revert.
8. **Cleanup hooks.** Generalize the `10303` removal hook to match a source by
   `(task_type, persistent object id)` and only when that object actually ends; pop that
   source and restore the next active source or saved team. Do not restore the main team
   from a hook that fires for an unrelated action that happens to share `client_param1`.
9. **`20800` query tests.** Add tests for temp inst lookup, owned roster response, restore
   multi-member with liquids, and stale/overlap source transitions.

### Explicit temp-team unknowns

- **U1 Overlapping sources.** No official capture shows two temp sources active
  simultaneously (e.g. story team + map team, or two area persistent objects). Whether
  official keeps both sets of temp characters in `23303/23301`, whether clearance restores
  the previous source automatically, and priority between `team_type` 6 and 7 are unknown.
  Client Lua has one `TEMP_TEAM_INDEX` container and a single `SwitchTempTeam` function
  with multiple disable sources, suggesting a single current team plus a client-side source
  stack, but server wire behavior for stacking is not captured.
- **U2 Reconnect while temp active.** No capture in these two files starts a new TCP
  connection with a temp team already active. Client Lua `OnEstablished` and the post-map
  `10121/23300` query sequence require the server to expose the active team, but exact
  official persistence is inferred.
- **U3 Error results for invalid/stale `10132`.** Client handles `msg.result != 0` with toast;
  numeric result codes for temp teams are not observed.
- **U4 Map temp vs `src_ext`.** Client sends `src_ext=origin_step` for LA teams; capture B
  has 0. Whether official uses `P_MapTeamTable.StepTmpTeam` to select team by step is not
  observed; `data/map_teams.json` stores only one team per map.
- **U5 `10130/10131` and `10134/10135` edits.** Not captured; client sends
  `CS_CHARACTER_UPDATE_TMP_TEAM` when editing gems/team in temp mode
  (`s_CSM_PDD_TeamData.lua:714-724`). PS has no handlers.
- **U6 Temp attribute profiles for non-prologue temp characters.** `temporary_characters.json`
  has derived approximations for several ids and exact official rows only for 1006001,
  1009001, 1011001, 1011002 (see profiles `source` fields); later teams (e.g. 100120/100620
  in capture B) would use derived/fallback stats. This report does not change data.

---

# 2. World clock

## 2.1 Protocol surface

### Clock messages (`cs_map.proto:78-129`, `ProtoMsgId.lua:907-941`, `cmd_id.proto:289-297`)

- `SC_GameTime_Slip_Ntf` **20007**: `slip_to_time uint32=1` (advance-to minute),
  `cur_weather uint32=2`.
- `CS_GameTime_Setup_Req` **20012**: `slip_to_time uint32=1`, `weather uint32=2`
  (0 = server random, comment "对应WeatherType,0表示服务器随机"), oneof `reason`:
  `EnmGameTimeLockReason lock=3` or `unlock=4` (enum: 0 invalid, 1 tracked task).
- `SC_GameTime_Setup_Res` **20013**: `result int32=1`, `slip_to_time=2`, `weather=3`,
  oneof `lock=4` / `unlock=5`.
- `CS_GameTime_Align_Req` **20014** (empty) -> `SC_GameTime_Align_Rsp` **20015**:
  `cur_time uint32=1`, `cur_weather uint32=2`.
- `SC_Enter_Map` **10014** (`cs_login.proto:172-179`) carries `RoleMapInfo map_info=5`
  with `current_gametime=1` (minutes) and `current_weather=2` (`comm_data.proto:61-65`).

### Client clock model (`s_BW_GBWT_GameBigWorldTime.lua`)

- Constructor loads `P_GameTimeParamConfig.GameTimeRate` (fallback 1) and registers handlers
  for 20007, 20013, 20015 (`lines 14-25`).
- `InitDataTable` loads `P_GameTimeTable`: each row has `ID`, `Start`/`End` as `HH:MM`
  strings, and `Weather` entries `"weather_id:weight"` (`lines 226-247`).
- On establish, `InitNetData`/`OnEstablish` sends `20014` (`lines 68-97`) and/or resends
  cached LockTOD setup params if a lock was pending.
- `On_SC_GAMETIME_ALIGN_RSP_Rsp`: `UpdateGameTime(cur_time, cur_weather)` (`lines 475-484`).
- `UpdateGameTime`: resets local prediction counters; stores `CurrentGameTime = NewTime %
  1440`; computes a forward `PassTime` (if `NewTime < CurrentGameTime`, add 1440) (`lines
  250-287`). It triggers TOD/period/weather delegate changes.
- `RefreshTimeRecord` (client-side prediction): returns immediately if `bIsTODLocked`;
  every second does `PredictedSeconds += 1 * GameTimeRate`; `PredictedMinutes =
  PredictedSeconds // 60`; `GetCurrentGameTime() = (CurrentGameTime + ClientTimeRecordMinutes)
  % 1440` (`lines 486-508, 629-631`). So `GameTimeRate` is in **game seconds per real
  second**; a value of 15 yields 0.25 game minutes per real second.
- `RequestPushGameTimeWeather`: if `SlipToTime < CurrentTime`, adds 1440 before sending
  (`lines 341-370`). Sends `weather = NewWeather or 0`; oneof `lock` or `unlock` with
  `LockReason=1` for task locks. Thus a client can send `slip_to_time` in `[0, 2879]`
  (current + 1440); server must handle day wrap.
- `CalcTimePeriod` wraps periods where `StartTime > EndTime` across midnight (`lines
  571-595`), and `GetRandomWeatherByTimePeriod` picks weighted random from the row's weather
  list (`lines 535-569`).
- LockTOD task persistent object (`SystemType 24`, `DataEnumTypeConfig.lua:1496`;
  `SMC_Common_TaskSystem.lua:230-237`): `ObjectParam` is split by `#` into
  `TargetBeginTime#TargetEndTime#TargetWeather` (`HH:MM`, `HH:MM`, weather id), optional
  `ObjectParam2` = performance style. On create the client pushes `20012` with `lock=1` and
  target begin/weather; on destroy it pushes `20012` with `unlock=1`
  (`s_BW_GBWT_GameBigWorldTime.lua:726-793`). If current time is inside `[Begin,End]`,
  `TargetBeginTime` is clamped to current (`lines 737-740, 777-780`). If weather missing it
  picks random weather for the begin period (`lines 741-746`).
- Error handling on `20013` result != 0 recognizes `EnmTextCode`:
  `ENM_TEXT_TASK_TRACK_TOD_CONF_NOT_FOUND=1224`, `..._TIME_INVALID=1225`,
  `..._STEP_INVALID=1226`, `..._NOT_LOCKED=1227`
  (`ProtoCommMacroEnum.lua:499-502`, `s_BW_GBWT_GameBigWorldTime.lua:428-463`). These are
  task-tracking/TOD errors; exact server rejection rules for raw clock requests are unknown.

## 2.2 Official capture evidence (quantified)

All times are capture-relative `t_ms` milliseconds. "Rate" is `Δgame_minutes /
Δreal_seconds`.

### Captured 20015 alignments / setup / slips

| Capture | t_ms | Event | Value |
|---|---:|---|---|
| A | 65819 | 20015 align | `cur_time=401`, `cur_weather=1` |
| A | 684002 | 20015 align | `cur_time=555`, `cur_weather=4` |
| A | 917439 | 20007 slip push | `slip_to_time=1020`, `cur_weather=3` (immediately after task progress burst for task 11001; 10014 at 917570 reports `current_gametime=1020`, `current_weather=3`) |
| A | 933854/933994 | 20014/20015 align | `cur_time=1024`, `cur_weather=3` |
| A | 936388/936630 | 20012/20013 | req `slip_to_time=1024 weather=3 lock=1`; rsp `slip_to_time=1024 weather=3 lock=1` |
| B | 10545 | 20015 align | `cur_time=1026`, `cur_weather=3` |
| B | 17723/17855 | 20012/20013 | req `slip_to_time=1026 weather=3 lock=1`; rsp same with `lock=1` |
| B | 234064 | 20015 align | `cur_time=1026`, `cur_weather=3` (223.519 s after t=10545, while lock set at 17723) |
| B | 299703/299946 | 10013/10014/10017 | leaving Mind Palace; `map_info.current_gametime=1026`, `current_weather=3` |
| B | 312120 | 20015 align | `cur_time=1045`, `cur_weather=3` (78.056 s after t=234064, before next lock at 314942) |
| B | 314942/315073 | 20012/20013 | req `slip_to_time=1045 weather=3 lock=1`; rsp same |
| B | 423579/423721 | 20012/20013 | req `slip_to_time=1020 weather=3 unlock=1`; rsp `slip_to_time=1020 weather=3 unlock=1` |
| B | 428795 | 20007 slip push | `slip_to_time=1080`, `cur_weather=1` (after task progress to step 11002032) |
| B | 445435/445569 | 20012/20013 | req `slip_to_time=1140` (weather omitted=0); rsp `slip_to_time=1140`, `weather=2` |

### Wall-clock rate (evidenced)

- Unlocked span A: `401` at 65.819 s -> `555` at 684.002 s. `Δtime=154 min`,
  `Δt=618.183 s`, rate = **0.2491 game min / real s** (4.01 real s per game minute;
  ~14.95 game min per real minute). This implies `GameTimeRate` in client formula ≈ 14.95
  game seconds/real second, i.e. likely **15** (15× real time). The table value itself is
  not extracted (`P_GameTimeParamConfig` not present under `recon/tables*`), so 15 is an
  inference, not a direct read.
- Span B after the locked interval: `1026` at 234.064 s -> `1045` at 312.120 s. `Δ=19`,
  `Δt=78.056 s`, rate = **0.2434 game min / real s**, consistent with the ~0.25 rate.
- Explicit slips dominate other intervals: A `684.002 -> 933.994`: +469 min in 250 s
  (1.876 min/s) because of the 20007 slip to 1020 plus later 1024 lock request; do not use
  as a rate measure.

### Lock behavior (evidenced + ambiguity)

- Client-side: `20012 lock=1` sets `bIsTODLocked=true`; client prediction stops
  (`RefreshTimeRecord` returns while locked), and `20013 lock/unlock` echoes the state.
  `Task` LockTOD persistent object emits lock on create and unlock on destroy.
- Server-side captured evidence: B sets lock at 1026 at t=17723. At t=234064 (223.5 s
  later) `20015` still returns exactly 1026 — consistent with **server freezing the clock
  while locked** (a running 0.25 rate would have added ~56 minutes).
- Ambiguity: after B leaves the Mind Palace instance (`10013` at 299703, `10014` at 299946
  still reports 1026), the next `20015` at 312120 reports 1045 (+19 minutes in 78 s ≈
  unlocked rate). The +19 minutes equals roughly the ~75 s spent inside Mind Palace at
  unlocked rate, yet no `20012 unlock` is present between t=17723 and t=423579 (the next
  unlock is much later at 423579). Possible explanations: (a) leaving an instance/task
  transition implicitly cleared or bypassed the lock, (b) 10014's `map_info` used a cached
  value while 20015 recomputed from wall time, or (c) lock applies per-world/instance
  region. The capture does not disambiguate; **mark lock interaction with map transitions
  as unknown**. The minimal safe model (below) freezes while locked globally and tests
  against future captures.
- `world_time_locked` is persisted in PS `progression.rs:824-825`, but no code reads it to
  gate clock advancement (PS has no wall-clock advancement at all).

### Weather derivation (evidenced + uncertainty)

Observed pairs:
- `401 -> 1` (initial default, 20015 A)
- `555 -> 4` (20015 A, server value with no recent explicit weather request)
- `1020 -> 3` (20007 explicit, A)
- `1024 -> 3`, `1026 -> 3`, `1045 -> 3`, `1020 -> 3` (explicit lock/align values)
- `1080 -> 1` (20007 explicit, B)
- `1140 -> 2` (20012 request with `weather=0`, B: previous weather was 3; server chose 2)
- `1026 -> 3` appears consistently across both B alignments and lock requests.

Client Lua proves the intended mechanism: weather is selected per `P_GameTimeTable` time
period from weighted lists (`"id:weight"`), with random selection when request weather is 0
(`GetRandomWeatherByTimePeriod`). However `P_GameTimeTable` and `P_GameTimeParamConfig`
are not extracted in this repo (`recon/hotfix_table_list.txt:86826-86827` lists them; no
`.data` under `recon/tables*`), so the period boundaries and weights are **unknown**. The
two observed random choices (`555->4`, `1140->2`) cannot establish a deterministic mapping;
the only hard rule is that `weather=0` must produce a server-chosen weather consistent with
the time period, and explicit non-zero weather is echoed (all captures with `weather=3`
return 3; `water=0` at 1140 changed 3 to 2).

### Midnight wrap / range (evidenced client rules, server unknown)

- Client explicitly handles midnight: `UpdateGameTime` and `CalcTimePeriod` use `%1440`;
  `RequestPushGameTimeWeather` adds 1440 when target is earlier than current; time periods
  with `Start > End` span midnight (`s_BW_GBWT_GameBigWorldTime.lua:258-279, 341-350,
  571-595`). So valid wire `slip_to_time` can be `0..2879`, and midnight targets are sent
  as e.g. `1440` (00:00 next day), not `0`.
- Official captures contain no `slip_to_time >= 1440` and no post-midnight align, so server
  canonical storage/echo behavior for wrapped values is **not directly evidenced**. The
  client accepts any value and reduces `%1440`; storing normalized `0..1439` and echoing a
  value the client can reduce is safe. PS currently clamps `.min(1440)`
  (`gateway.rs:5271-5273`), which turns >1440 into 1440 and 1440 into 1440 (not 0) — wrong.
- `NpcTimeCheck` (client NPC time-travel prompt, `s_BW_GBWT_GameBigWorldTime.lua:372-402`)
  only offers forward targets within `1..720` minutes (`ForwardDist > 0 && <= 720`), but
  that is a UI constraint, not server enforcement. `c_UMG_BigWorld_ProactiveTimeManagement`
  offers wheel options with `Day = floor(Option.Time/1440)` labels (`lines 225-307`),
  confirming next-day option values >1440.

### `20007` slip evidence / trigger

- B 428795 and A 917439 show `20007` emitted by the server immediately after task-progress
  bursts and before a map transition (`A`: after task 11001 steps 1100120/1100121, then
  `10014` at 917570 has `current_gametime=1020`; `B`: after task 11002 step 11002032, no map
  transition immediately). Both values (1020, 1080) correspond to story-scripted times, not
  client requests. `20007` is absent from PS entirely (no constant/builder/handler).
- The authoring source (task step action, task persistent object, or map preset) is not
  present in `data/tasks.json`; search for `client`/`server_param1` values 1020/1080 found
  only type-26 wait rows, not emit actions. Therefore the exact trigger table is **unknown**;
  it should be treated as a server-driven clock change event that must also run the type-26
  wait evaluation (and update persisted clock/weather).

### Type-26 predicate waits (evidenced + current gap)

- `data/tasks.json` has **19** actions with `server_target_type=26`, each with
  `server_param1` equal to a minute-of-day: `60, 360, 420, 720, 840, 900, 1020, 1140,
  1200, 1260, 1320` (no early-morning targets, but any value 0..1439 is conceptually
  possible). Example: `1100203400` at step `11002034`, `server_param1="1140"`.
- Official B t=445435 `20012 slip_to_time=1140` -> `20013` at 445569, then immediately
  `10302` for current step `11002034` action `1100203400 progress=1` and next step
  `11002028` (capture B lines 1256-1259). This proves at least **exact equality on an
  explicit slip** completes a type-26 action immediately and advances the step.
- No capture shows a type-26 action completing purely from wall-clock passage or from a
  midnight crossing. The client/server semantics are likely “world time reached target”,
  but equality vs forward-crossing and late-start behavior are **not directly evidenced**.
  PS currently only calls `on_world_time_set` on `20012` when `slip > 0`
  (`gateway.rs:5297-...`), never on `20014/20015`, `20007`, map enter/login, or wall-clock
  ticks; and compares `target == world_time` exactly (`tasks.rs:661-687`), which fails for
  `slip_to_time > 1440` or any wrapped value. It also only evaluates when an explicit
  `slip>0` is present, so `unlock` with `slip=0` would skip evaluation.

## 2.3 Current PS implementation and bugs

- State fields: `world_time` (default 401), `world_weather` (default 1),
  `world_time_locked` (default false) in `progression.rs:818-825, 838-839, 885-887`.
  No anchor timestamp/rate/period table.
- `10014` and `10013` (`sc_enter_map`) use `pstate.world_time/world_weather`
  (`gateway.rs:2739, 4139`; `proto.rs:354-365`).
- `20014 -> 20015` returns stored values verbatim (`gateway.rs:5259-5264`).
- `20012 -> 20013` handler (`gateway.rs:5265-5379`):
  - parses fields 1-4 correctly;
  - `if slip > 0 { pstate.world_time = slip.min(1440) }` — no modulo, treats 0 as absent,
    clamps 1440; does not update anchor/advance;
  - `if weather > 0 { world_weather = weather }` — ignores `weather=0` random/derived rule
    (leaves previous weather; contradicted by B 1140 -> 2 from previous 3);
  - `lock != 0 => locked=true`, `unlock != 0 => locked=false`; both can be present and
    unlock wins; `world_time_locked` is never used anywhere else;
  - response always echoes `resp_slip = if slip>0 {slip} else {world_time}` and
    `resp_weather`; fields 4/5 mirror request. No `result` field needed for success;
  - only if `slip>0` evaluates `on_world_time_set` for main and saved side tasks and saves;
    no evaluation on align/map/login/20007, and no completion finalization consistency
    (ASTRA review P0 noted).
- `tasks.rs:661-687` `on_world_time_set`: iterates actions of the current task state with
  `server_target_type == 26`, parses `server_param1` as u32, requires `target == world_time`,
  marks progress 1, emits current-step `10302` then `advance()` steps. Side task handling in
  gateway loops `pstate.side_tasks` only inside the `slip>0` branch.
- No handler/builder for `20007` (`SC_GAMETIME_SLIP_NTF`), so story pushes of time cannot be
  served; no scheduling/wall-clock tick or anchor.
- `world_time` stored 0..1440; `sc_enter_map` sends it as-is; `progression.rs` default 401
  matches A initial 401, but no clock ever advances between requests.

### Confirmed clock bugs/gaps

| # | Bug | Evidence |
|---:|---|---|
| C1 | **No wall-clock rate/anchor.** `20015` always returns stored `world_time` forever unless `20012`; official `20015` advances at ~0.25 game min/s between slips (A 401->555 over 618 s; B 1026->1045 over 78 s). | `gateway.rs:5259-5264`; captures A 65819/684002, B 234064/312120. |
| C2 | **Lock is stored but not enforced.** `world_time_locked` never read; no freeze/resume anchor; client stops local prediction when locked. Official B shows `20015` frozen at 1026 over 223.5 s while `lock=1`. | `gateway.rs:5277-5281`; `progression.rs:824-825`; capture B 17723/234064. |
| C3 | **Range/midnight handling wrong.** `slip.min(1440)` clamps instead of reducing modulo 1440; 1440 should represent midnight/next day, and client legitimately sends current+1440 (up to 2879). `slip==0` is treated as "no change". | `gateway.rs:5271-5273`; `s_BW_GBWT_GameBigWorldTime.lua:341-350`; captures no >1140 so server echo semantics unknown. |
| C4 | **Weather=0 does not choose/derive weather.** It keeps old weather; official B `20012 {slip=1140, weather omitted}` responded `weather=2` while previous was 3. Client Lua documents weighted random per time period; table not present locally. | `gateway.rs:5274-5276`; capture B 445435/445569; `s_BW_GBWT_GameBigWorldTime.lua:535-569`. |
| C5 | **Predicate waits only equality and only on explicit slip.** `target == world_time` fails for wrapped/next-day times; no evaluation on `20014/20015`, `20007`, map enter, login, or wall-clock ticks; side tasks only in `slip>0` branch; completion path lacks consistent task finalization. | `tasks.rs:661-687`; `gateway.rs:5297-...`; capture B 445435-445569 (exact slip evidence) and ASTRA review P0. |
| C6 | **`20007` unsupported.** No constant/builder/handler for `SC_GAMETIME_SLIP_NTF`; story-scripted slips (A 1020/3 at 917439, B 1080/1 at 428795) cannot be sent; map `10014` after A slip already used 1020 in official. | `gateway.rs`/`proto.rs` no 20007; capture A 917439/917570, B 428795. |
| C7 | **Map enter/align/login does not reconcile time or waits.** `10013` uses stored clock without computing elapsed time; login `10121` etc. does not trigger type-26 checks. | `gateway.rs:2739, 4139`; `tasks.rs` only called in 20012 branch. |
| C8 | **Lock/unlock oneof not validated; both can be applied; lock reason discarded.** `lock=1` and `unlock=1` in same body both execute with unlock winning; reason not persisted/echoed beyond echoing fields. Official protocol uses oneof; task lock reason 1. | `gateway.rs:5269-5292`; `cs_map.proto:94-115`. |
| C9 | **No weather period validation.** Client expects `cur_weather` consistent with `P_GameTimeTable` period; PS accepts any nonzero weather and never validates/changes weather when time crosses period. No `P_GameTimeTable` data loaded. | `gateway.rs:5274-5276`; client Lua `GetPeriodWeather`/`GetRandomWeatherByTimePeriod`; table absent locally. |

## 2.4 Minimal implementation proposal (clock)

### Persisted model (smallest change)

Add to `State` (with serde defaults for existing saves):

```rust
world_time: u32,                 // canonical minute-of-day 0..1439 (keep existing key)
world_weather: u32,              // current weather id
world_time_locked: bool,         // keep existing key
world_time_anchor_unix_ms: u64,  // wall-clock time when world_time was last authoritative
world_time_anchor_locked: bool,  // whether anchor was captured while locked (optional)
```

Optional: `world_time_reason: u32` for lock reason; or store `lock` as bool only.

Algorithm on every authoritative read/write (helper `world_now(&mut State, now_ms)`):
- If `world_time_locked`: current = `world_time % 1440` (frozen; no elapsed addition).
- Else: `elapsed_ms = now_ms.saturating_sub(anchor_ms)`;
  `game_seconds = elapsed_ms * 15 / 1000` (assume `GameTimeRate=15`; make constant/table
  configurable and document inference);
  `current = (world_time + (game_seconds / 60)) % 1440`.
  (Minute resolution matches client `//60`; avoids drift by always deriving from anchor,
  not mutating on read.)
- On `20012` with a slip: set `world_time = slip % 1440` (accept 0..2879; if `slip==0`
  field is absent in proto3, treat as no slip; if value >=1440, normalize), set anchor_ms =
  now, update weather (below), update lock state per oneof.
- On lock: freeze current computed time into `world_time`, set `anchor_ms=now`, lock=true.
- On unlock: set `world_time = (slip provided ? slip%1440 : frozen current)`, anchor_ms=now,
  lock=false.
- On `20007` server push (when a story time-event is identified): set `world_time =
  slip % 1440`, weather = given `cur_weather` (0 means derive), anchor_ms=now; persist and
  evaluate waits; emit 20007.
- On load: if unlocked, compute lazily from stored `world_time` + anchor; if anchor is 0
  (old saves), initialize anchor=now so existing saves don't jump.

### Protocol behavior

1. **20012/20013**:
   - Parse oneof lock/unlock separately; if both fields present, reject or apply last oneof
     deterministically (proto3 oneof normally only one is on wire; document unknown error
     result). Echo `lock`/`unlock` field with the request's reason.
   - `slip_to_time`: apply modulo 1440 for state; respond with the normalized value or the
     requested value? Captures only have 0..1140. Safest for client: echo requested value
     reduced? Client does `%1440`; either works. Recommend response `slip_to_time` = the
     effective forwarded value (requested value, or `current + 1440` if client target was
     earlier; server can echo request `slip` as official appears to echo 1020/1140); store
     `%1440`.
   - `weather`: if request weather != 0 -> use/echo it; if 0 -> derive for resulting time
     period (below); always echo chosen weather.
   - `result` field omitted for success (0), or explicit result on rejection; unknown error
     codes 1224-1227 apply to task-tracked TOD context; do not invent codes for generic
     invalid requests without capture.
   - Save state and evaluate type-26 waits on any actual time/weather change (including
     unlock with slip), for main and all saved side tasks.
2. **20014/20015**: compute `current = world_now()` at request time; return `%1440` and
   current weather; no persistence mutation needed except optional anchor rollover.
3. **10013/10014**: use `world_now()` for `map_info.current_gametime/current_weather` at
   map enter; evaluate type-26 waits against it (or at login/map finish); keep 10015/10016
   consistent if they carry map_info (they do not; 10014 does).
4. **20007**: add `CMD_SC_20007` constant and `sc_gametime_slip_ntf(slip, weather)` builder
   (fields 1/2). Detect the story trigger from the task/persistent table once identified
   (open unknown C-U2); at minimum expose an internal event that updates anchor, persists,
   evaluates type-26 waits, and sends 20007 before/at map enter when scripted.
5. **Weather derivation**: import `P_GameTimeTable` and `P_GameTimeParamConfig` into
   `data/` (not present now). `P_GameTimeTable` rows: ID, Start/End `HH:MM`, Weather
   `"id:weight"`; `CalcTimePeriod` supports Start>End wrapping. If weather request=0, pick
   weighted random from period's list; if unavailable, use deterministic/period fallback
   matching observed samples only as a temporary measure. Explicit nonzero weather is
   returned unchanged (validate only if period table available; rejection rule unknown).
6. **Type-26 waits**:
   - Evaluate on every clock change (20012 slip/lock? lock doesn't change time; unlock;
     20007; wall-clock on `20014`, map enter/login) and for all task/side-task states.
   - Compare normalized target `target % 1440` with normalized current. To handle midnight
     and non-exact progression, record the current time at step start (or previous
     evaluation) and complete when the forward modular interval from prev to new contains
     target (including endpoints), while treating a forward slip that wraps as crossing; do
     not complete on backward-only movement unless target equals current. Mark exact rule
     as inferred/unknown (only exact-slip evidence exists).
   - Use the central task-finalization path for rewards/successors/achievements (existing
     ASTRA P0 issue), not a separate ad-hoc branch.
7. **Persistence/reconnect**: derive `world_time` from anchor at login; keep lock state and
   weather; send `20015` on `20014`; map enter sees correct advanced time.

### Explicit clock unknowns

- **C-U1 Exact `GameTimeRate` table value.** Observed ~0.249 min/s => inferred 15 game
  seconds/real second; `P_GameTimeParamConfig` not extracted. Need table import to confirm
  integer 15 and whether rate changes by map/state.
- **C-U2 `20007` trigger source.** Emitted after task progress bursts, before map enter;
  no matching column/action found in `data/tasks.json` or `recon` tables. Need
  `P_TaskPersistentTable` / task action table row or official capture with source metadata.
- **C-U3 Weather period table and weights.** `P_GameTimeTable` not in `recon/tables*`
  (only listed in `recon/hotfix_table_list.txt:86827`). Observed pairs cannot reconstruct
  period boundaries/weights; `weather=0` -> random weighted per period is from client Lua.
- **C-U4 Lock behavior across map/instance transitions.** B shows lock at 1026 frozen for
  223 s, then +19 min at 312120 before next lock without a 20012 unlock; whether map
  transition clears lock, instances freeze/exclude time, or 10014 vs 20015 uses different
  clocks is unresolved.
- **C-U5 Lock/unlock error semantics and validation.** Error codes 1224-1227 exist for
  task-tracked TOD; exact acceptance rules for arbitrary `slip_to_time` ranges, backward
  slips, and unlock when not locked are not captured (`EnmTextCode` map in client only
  handles those four).
- **C-U6 Midnight wire behavior.** Client sends values up to 2879 and reduces `%1440`;
  no official capture contains >=1440, so server echo normalization is unverified.
- **C-U7 Predicate crossing semantics.** Only exact `slip=1140` completion is captured;
  wall-clock arrival, midnight crossing, late-step start, and side/case task evaluation
  remain unverified.
- **C-U8 `20007`/lock ordering with map entry.** A shows 20007 at 917439 then 10014 with
  1020 at 917570; whether 20007 is required before 10014 for every scripted time change is
  unknown.

---

# 3. Suggested targeted tests (for future implementation, no code changed)

Temporary teams:
- Multi-member story team switch: old temp ids deleted one frame each, new added one frame
  each, `10133` team_id = P_TmpTeamTable id, restored `20802` set includes all saved team
  members sorted by inst id.
- Clear after multi-member saved team: `10133` restores all saved members with owned inst
  ids, attribs, liquid values; `20802` per restored member; no `team_src` in cur_team.
- Map enter/leave flow: `23302` only on enter, `23301/10121.cur_team` type 7 team id 6 after
  enter, `23303` only on leave, `10121` normal after leave; no story/map cross-contamination.
- Overlapping source stack: activate A, activate B (A remains active), end B -> restore A;
  end A -> restore saved team. (Rule is proposed because official overlap is unknown.)
- Reconnect while story and map temp active: `23300/23301`, `10121`, `10149/10150`,
  `20800/20801` return same inst ids/team; client `OnEstablished` does not resend.
- `20800`: empty returns all owned roster inst ids + profiles; explicit temp inst returns
  temp profile (not cast); `20801` includes inst ids.
- Collision tests for inst allocator: two accounts low-9-digit match, team ids differing by
  100, same team id from two sources.

World clock:
- Rate: set 401 at t0, query 20015 at t0+618.18s -> 555 (allow ±1 minute); no drift on
  repeated queries.
- Lock: lock at 1026, advance real 223s, 20015 remains 1026; unlock with slip 1020 applies
  1020 and resumes; 20013 echoes lock/unlock reason.
- Midnight: set target 1440/0 from current 500 -> stored 0, 20015 returns 0, type-26 target
  60 from 1400 crossing midnight completes; next-day request 1470 stores 30.
- Weather: 20012 weather=3 echoes 3; weather=0 picks a valid period weather (once table
  imported) and changes from previous if period allows; 20015/10014 match stored weather.
- Type-26: slip 1140 completes 11002034 immediately (capture B); side task type-26 also
  completes; evaluation occurs on 20014/map enter/login without requiring 20012.
- Save/load: unlocked elapsed time advances on load; locked time stays frozen.

# Batch D / Batch E Evidence Report (worker)

Read-only investigation of `C:/Users/brian/silver-palace-ps` on `feature/official-gameplay-systems`.
No source, data, recording or git state was changed. Timestamps quoted in UTC come from the
reconstruction/audit docs; everything else was re-read from the files named below.

Evidence sources actually opened:
- `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json`
  (decoded bodies are dicts keyed like `{"inst_id#1": ...}`; the `.txt` sibling is truncated, use JSON).
  10,188 app events (`t_ms` 493..7,414,682).
- `recon/project_extract/SilverPalace/Content/Proto/cs/*.proto` (authoritative client wire schemas; 94 files).
- `recon/scripts_src/DataEnumTypeConfig.lua` (client enum table source).
- `recon/tables7/*.data` (71 extracted binary tables, proto2 schema embedded), `recon/hotfix_table_list.txt`.
- `data/gameplay.json`, `data/progression.json`, `docs/RECORDING-20261225-{GAMEPLAY-RECONSTRUCTION,COMPATIBILITY-AUDIT}.md`.
- `crates/tinsley-server/src/{proto.rs,attributes.rs,progression.rs,systems_world.rs,gateway.rs}`.

---

## 0. Cross-cutting facts

### 0.1 Attribute source enum (authoritative)
`recon/scripts_src/DataEnumTypeConfig.lua:3105-3114`:
```
OutsideAttributeSource = { Init=1, Level=2, Motive=3, Talent=4, Equipment=5, Buff=6, Break=7, Constellation=8 }
```
`attributes.rs:87-90` only defines `Init=1, Level=2, Motive=3, Equipment=5`.
Directly **observed** in the capture's single `20807`: sources `2`, `3`, `6` only.
Sources `4` (Talent), `7` (Break), `8` (Constellation) are confirmed by the client enum but **their
numbers were never observed in a `20807`** — any implementation of them is inferred from the enum,
not from a captured value.

### 0.2 `20802` / `20801` / `20807` wire shapes (from `cs_attrib.proto`, confirmed against JSON bodies)
- `20801 SC_Outside_Attrib_Query`: `result=1`, `data=2 repeated PBCharacterAttribData{inst_id=1, attrib_data=2 repeated PBAttribDataElem{attrib_type=1, total_base=2, total_multi=3, total_add=4}}`.
- `20802 SC_Outside_Attrib_Ntf`: `data=1 PBCharacterAttribData`. Observed first frame (t_ms 234369):
  `{"data#1":{"inst_id#1":73624064726741249,"attrib_data#2":[{"attrib_type#1":101,"total_base#2":11170176},{"attrib_type#1":102,"total_base#2":969300,"total_multi#3":800},{"attrib_type#1":103,"total_base#2":763400},{"attrib_type#1":104,"total_base#2":2500},{"attrib_type#1":105,"total_base#2":5000},{"attrib_type#1":113,"total_base#2":10000},{"attrib_type#1":1164,"total_base#2":1000000},…]}}`.
  Count: 19 `20800`, 19 `20801`, **277** `20802`, 1 `20806`, 1 `20807`.
- `20806/20807`: `CS_Outside_Attrib_Details_Query_Req{inst_id=1}` →
  `SC_Outside_Attrib_Details_Query_Rsp{result=1, inst_id=2, data=3 repeated PBAttribDetailDataElem{attrib_type=1, sources=2 repeated PBAttribDetailSourceElem{attrib_source=1, total_base=2, total_multi=3, total_add=4}}}`.
- Tinsley: `proto.rs:59-62` constants, `proto.rs:767 sc_outside_attrib_query`, `proto.rs:806 sc_outside_attrib_details_query_rsp`, `proto.rs:912 attrib_data_for`, `proto.rs:2358 CMD_SC_OUTSIDE_ATTRIB_NTF`; 20806 handler `gateway.rs:6861-6883`.

### 0.3 Existing pre-existing data tables (names verified)
`data/gameplay.json` top-level keys (all `{fields, rows}`): p_activitytable, p_activitytasktable,
p_activitytaskgrouptable, p_signin*, p_cumulativesigngift*, p_gacha*, p_dailymission*, p_newbietable,
p_globalevent*, p_storetable*, p_substoretable, p_charge*, p_monthcardtable, p_bigmonthcard*,
p_house*, p_affinity*, p_intelcenterconfig, p_intellevel, **p_constellationtable**, **p_characterconstconfig**,
**p_worldskilltreenodetable**, p_worldskilltreenodeleveltable, p_case*, p_blindbox*, p_exchangetable,
p_letters, p_letter_replycontent, **p_collectiontable**, **p_collectiondroptable**, **p_collectionrewardlimittable**,
**p_observecollectiontable**, p_limitgrouptable, p_serverglobalconfig, p_tmpteamtable, p_tmpcharactertable,
**p_repeatabledungeonsgrouptable**, **p_repeatabledungeonstable**.

`data/progression.json` keys: schema, attr_enum(305), items(3486), money(14), character_const(8),
characters(30), develop(21), level_cost(2), **level_template(7 keys)**, break_limit(7), **break_template(21)**,
team_level(80), world_level(7), motives(72), motive_level_cost(3), motive_level_template(8),
motive_break_limit(8), motive_break_template(38), motive_refine_template(6), motive_const(16),
**buff_effect(116)**, **buff_defs(274)**, main_equipment(175), sub_equipment(1280), sub_attr_group(448),
sub_attr_scale(3), main_refine(7), equipment_const(21), shops(48), shop_goods(364), shop_buff_goods(15),
shop_precond(26), store_items(0), task_accept(57), task_accept_cond(73), repeatable_dungeons(221),
dungeon_types(19).

`recon/tables7/` extracted tables relevant here: `c_talentcontenttable.data`, `c_tmptalenttable.data`,
`c_exposeinfotable.data`, `c_motiveeffecttable.data`, `c_motivetable.data`, `c_tmpmotivetable.data`,
`c_tmpcharacterconstconfig.data`, `p_charactertable.data`, `p_collectiontable.data`,
`p_collectiondroptable.data`, `p_collectionrewardlimittable.data`, `p_collectionsubregionmapping.data`,
`p_droptable.data`, `p_droptable_system.data`, `p_teamleveltable.data`, `p_developattributetable.data`,
`p_levelupcosttable.data`, `p_leveluptemplatetable.data`, `p_unlockconditiontable.data`,
`p_unlockfeaturetable.data`, `p_tmpcharactertable.data`, `p_tmpteamtable.data`, `p_worldcollectobjtable.data`.
Also `recon/tables/`, `tables8/`, `tables9/`, `tables_x/`, `tables_monster/`, `tables_npc/`, `tables_side/`.
**Not extracted** anywhere under `recon/`: coffee, constellation, wind-road, character talent-node tables
(see gaps below; `recon/hotfix_table_list.txt` lists them as client hotfix tables).

### 0.4 Keyword scan of authored config (all `data/*.json` except per-account state files)
- `talent`: only `gameplay.json` (icons inside `p_worldskilltreenodetable`, e.g. `rows/1001/NodeIcon`), `global_event_sub.json`, `temporary_characters.json`.
- `coffee`: only `global_event_sub.json` (1 hit).
- `wind_road` / `windroad`: only `global_event_sub.json`.
- `urban_memory`: no hits anywhere in `data/`.
- `constellation`: `gameplay.json` (`p_constellationtable`, `p_characterconstconfig`), `gacha_rules.json`, `temporary_characters.json`, `global_event_sub.json`.
- `observe`: `gameplay.json` (`p_observecollectiontable`), `case_catalog.json`, `gacha_rules.json`.

---

## 1. Batch D

### D1. Talents — `10500..10504`

**Wire (exact, from `recon/project_extract/SilverPalace/Content/Proto/cs/cs_talent.proto`):**
```
TalentNodeInfo { uint32 node_id=1; uint32 level=2; uint32 extra_level=3; }
TalentInfo     { uint64 inst_id=1; repeated TalentNodeInfo nodes=2; }
CS_Talent_Query        (10500) { int32 reserved=1; }
SC_Talent_Query        (10501) { int32 result=1; repeated TalentInfo infos=2; }
CS_Talent_Level_Up     (10502) { uint64 inst_id=1; uint32 node_id=2; }
SC_Talent_Level_Up     (10503) { int32 result=1; uint64 inst_id=2; TalentNodeInfo node_info=3; }
SC_Talent_Level_Changed_Ntf (10504) { uint64 inst_id=1; TalentNodeInfo node_info=2; }
```
Command IDs from timeline names: 10500 `CS_TALENT_QUERY`, 10501 `SC_TALENT_QUERY`, 10503
`SC_TALENT_LEVEL_UP`, 10504 `SC_TALENT_LEVEL_CHANGED_NTF`.

**Observed in the capture:** 19× `10500/10501`, 5× `10502/10503/10504`.
- `10502 {"inst_id#1": 73624064726741249, "node_id#2": 6}` → `10503 {"inst_id#2": 73624064726741249, "node_info#3": {"level#2": 1, "node_id#1": 6}}` → `10504 {"inst_id#1": 73624064726741249, "node_info#2": {"level#2": 1, "node_id#1": 6}}`.
- Sequence of node_ids: 6, 7, 1, 2, 3, all reaching `level=1` (docs: 13:21:00/13:21:04 for 6/7 and 13:21:36/39/42 for 1/2/3; increments 1→2→3→4→5 in the client guide? No — only level 1 each).
- `result` is omitted in every `10503` (proto3 zero = 0).
- No `10501` body contents were sampled; the timeline holds 19 responses that must be read before assuming the query shape for owned vs unowned nodes (`TalentInfo.nodes` includes `extra_level`).

**Tables:** none. `p_talentnodetable`, `p_talenttemplatetable`, `p_talentattributecontenttable`,
`p_talentskillcontenttable`, `p_talentcontenttable`, `c_talentconstconfig` appear only as names in
`recon/hotfix_table_list.txt`. Extracted: `recon/tables7/c_talentcontenttable.data` (text only:
`ID, CharacterID, NodeID, Name, Desc, UnlockDesc, ExtraUnlockDesc`) and `c_tmptalenttable.data`
(`ID, DataID, NodeID, Level` for temporary training-group characters — not the owned-character tree).
No talent rows in `data/gameplay.json` or `data/progression.json`.

**Code:** no handler/state. `grep` for `10502|10503|10504` in `crates/tinsley-server/src` hits only
`gateway.rs:8616`, which is the `REWARD_GUIDES` guide-ID list (a coincidental ID collision, not a command).
`proto.rs` has no 10500-10504 constants or encoders. `gateway.rs` has no talent state.
Note: `22700/22701` in this capture are `CS_WANTED_TALENT_REQ` / `SC_WANTED_TALENT_RSP` (10 each) — a
separate wanted-poster system (`cs_wanted_talent.proto`), not the character talent tree.

**Implementable now:** the protocol/persistence skeleton (store per-inst `(node_id → {level, extra_level})`,
answer `10500`, validate roster inst, return `10503`+`10504` and persist across relog) — wire shape is exact.
**Not implementable without new extraction:** which nodes exist per character, prerequisites, max level,
`extra_level` meaning, cost/material consumption, and attribute values. Whether `10502` consumes items is
**not yet checked** (need the events immediately before each `10502`).
**Missing evidence:** p_talentnodetable / p_talenttemplatetable / p_talentattributecontenttable extraction;
bag-change (`10212`) or `10217` events around each `10502`; a `20807` taken after talents to see source 4.

### D2. Constellation source 8

**Wire (`cs_constellation.proto`):** `ConstellationElem{unique_id=1, repeated uint32 points=2}`;
`22800 {reserved=1}`; `22801 {result=1, repeated constellation_elems=2}`;
`22802 {unique_id=1, point=2}`; `22803 {result=1, constellation_elem=2}`.

**Observed:** 19× `22800/22801`, 1× `22802/22803`:
`22802 {"point#2": 2, "unique_id#1": 74249688040145868}` →
`22803 {"constellation_elem#2": {"points#2": ["0102"], "unique_id#1": 74249688040145868}}` (docs: 13:43:01, newcomer 1509).
`22801` at login shows elements like `{"unique_id#1": 73624064726741249}` (no points), `{"unique_id#1": 74249688040143353, "points#2": ["0102"]}`, `{"unique_id#1": 74249688040143731, "points#2": ["010203"]}`, `{"unique_id#1": 74249688040145801, "points#2": ["01"]}`.
`points` is packed, two hex chars per point (01 → `[1]`, 0102 → `[1,2]`).

**Tables:**
- `p_constellationtable` (`data/gameplay.json`, 126 rows): fields `ID, CharacterID, Point, AttributeType(bytes, opt), AttributeValue(uint32, opt), SkillType(int32, opt), SkillLevel(uint32, opt), AffixID(uint32, opt)`.
  Rows `100101 {CharacterID:1001, Point:1, AffixID:[510011]}`, `100102 {CharacterID:1001, Point:2, AffixID:[510012]}`.
  Observed rows carry only `AffixID` (no `AttributeType/AttributeValue`), so attribute numbers come from the
  AffixID indirection — **no affix table is extracted** (`data/` and `recon/tables*` contain none).
- `p_characterconstconfig` (8 rows): `ID, Key(bytes), Value`; `1 CurrencyID=1`, `2 LevelUpItemID1=11201001`.
- `recon/tables7/c_tmpcharacterconstconfig.data` exists (temp characters); `c_constellationtable.data` / `c_constellationconstconfig.data` are in `hotfix_table_list.txt` only.

**Code:** `systems_world.rs:42-43` routes 22800/22802; `constellation_points` 1430-1435,
`constellation_elem` 1437-1444, `constellation_query` 1446-1459, `constellation_active` 1461-1504
(costs item `11_801_000 + cid - 1000` at 1478, pushes `20802` via `pn::attrib_ntf_for_state` at 1494, returns `22803`).
State: `progression.rs:653 ConstellationState{activated: BTreeMap<String, Vec<u32>>}`.
Attribute source 8 is **not produced**: `owned_attr_details` (`progression.rs:1857`) has no constellation branch;
`attributes.rs:87-90` has no `Constellation` constant.

**Implementable now:** the 22800-22803 protocol + persistence already exist and match the proto/observed frames.
**Blocked:** source-8 attribute rows. Need the affix table (AffixID 510011/510012 → attributes) and an official
`20807` taken after an activation (the single `20807` in this capture is at 12:50:14, before 13:43:01).

### D3. Buff source 6

**Observed only in the single `20807`** (request `20806 {"inst_id#1":73624064726741249}`, 12:50:14):
```
attrib_type 101: sources [{2, total_base 13695696}, {3, total_base 3400320}, {6, total_multi 1600}]
attrib_type 102: sources [{2, total_base 1165016}, {3, total_base 607299, total_multi 800}, …]
```
`20802` for the same character at the same moment carries `101 total_base 17096016`
(= 13,695,696 + 3,400,320) and later `total_multi#3 1600` on 101 in a 20801 sample.
So the Buff source contributes a pure `total_multi` (1600 = 16%) on MAXHP, nothing on ATK in the observed rows.
**The buff's identity is unknown**: there is no `Buff`/source-6 field in any frame sampled, and
`data/progression.json` `buff_effect`/`buff_defs`/`shop_buff_goods` are shop-buff definitions with no
established link to source 6. `cs_buff.proto` exists but no buff command IDs were looked up.
**Not implementable:** the 1600 constant could be echoed for char 1001 only if it is a fixed account buff,
which is unproven. **Missing:** which buff(s) produce source 6, their attribute values, expiry, and the buff table
(`c_buffdata.data` is hotfix-listed only).

### D4. Character level / break attribute parity

**Observed checkpoints (docs `RECORDING-20261225-GAMEPLAY-RECONSTRUCTION.md:335-340`, audit G6):**
- char 1001 `20807` at 12:50:14 (L20, break 0, no equipment yet): source 2 Level MAXHP base 13,695,696; ATK base 1,165,016; source 3 Motive MAXHP base 3,400,320, ATK base 607,299 multi 800; source 6 Buff MAXHP multi 1600.
- `20802` MAXHP 17,096,016 at L20 → 19,890,192 after break 1 → 23,389,968 at L30.
- sub-equipment `total_add` 1,764,000 → 3,528,000; ATK `total_multi` 800 → 1250 → 1410 → 1570 after equipment/talent nodes (docs' timestamps 13:20:05-13:21:15).
- `20801` samples seen: `101 11170176`, `102 969300 multi 800`, `103 763400`, `104 2500`, `105 5000`, `113 10000`, `1164 1000000`; later `101 17096016`, `102 1772315 multi 800`, `103 1335950`, `104 500`.

**Local tables that should reproduce these:** `develop` (per develop_id attributes; `1001 MAXHP 7056, ATK 428, DEF 347`),
`level_template` (7 keys; key `0` starts at level 1 with MAXHP 1000, key `1` contains `20: MAXHP 2337, ATK 3448, DEF 5050 … 30: MAXHP 2833`),
`break_template` (per character id, 0..n cost items + cost_currency + award_items), `level_cost` (keys 4 and 5).
Motive tables: `motives(72)`, `motive_level_template(8)`, `motive_break_template(38)`, `motive_refine_template(6)`.
Equipment: `main_equipment(175)`, `sub_equipment(1280)`, `sub_attr_group(448)`, `sub_attr_scale(3)`, `main_refine(7)`.

**Open arithmetic check (important):** 13,695,696 / 7056 = **1941** exactly, whereas `level_template["1"]["20"].MAXHP = 2337`
(and key `0` at level 20 is the next candidate). So either the official server picks a different template row for
break 0 at L20, or uses a different scale formula than `progression.rs:1866-1867` (`tb.level_template(br, level)`; scale default 1000).
This must be resolved against `data/progression.json` before claiming parity. I did not finish that check.

**Code:** `owned_attr_details` `progression.rs:1857-2066` adds only source 2 (Level: develop × level_template), source 3
(Motive: `maxhp`/`atk` + `sub_attrs`, refine template scale) and source 5 (Equipment: main + sub groups; note
`let rare = 1;` hardcoded at `progression.rs:1991`); HP copies MAXHP sources (2029-2035); fixed ordering 2038.
Break level is read at 1865 and passed only into `level_template`. No source 4/6/7/8 branches.

**Implementable now:** (a) verify/repair level_template+break mapping against the L20/break/L30 checkpoints and the
13,695,696 value; (b) add a `Break=7` and `Talent=4`/`Buff=6`/`Constellation=8` slot structure to `AttrDetailMap`
(`progression.rs:1832-1852`) and `attributes.rs:87-90` — but only `2/3/5/6` have observed numbers (`6` only for MAXHP multi 1600 on char 1001).

### D5. Motive / equipment attribute integration

- Already wired in `owned_attr_details`: motive (`maxhp`, `atk` via `config_wire_value` with `motive_level_template`; `sub_attrs` scaled by `motive_refine_scale`) at `progression.rs:1899-1953`; equipment main+sub at 1955-2027.
- Observed gaps vs capture: rarity is hardcoded `1` (`:1991`), which directly affects `sub_attr_scale(sid, rare, lvl)`; the docs' equipment `total_add 1,764,000 → 3,528,000` checkpoints are the test to drive this.
- Motive refine evidence (docs): 12:49:03 refine 1→5 via `20154/20155`, `20167` reason 20 removing four duplicates and `20166` re-adding; `motive tables` exist locally. Not re-inspected in this pass.

---

## 2. Batch E

### E1. Coffee minigame — `23500..23509`

**Observed frames (exact bodies from timeline JSON; docs times 13:45:21.868–13:46:02.635):**
- `23500 {}` → `23501 {"stages#2": [{"stage_id#1": 33671001, "status#2": 1}, {"stage_id#1": 33671002, "need_count#6": 1}, {"stage_id#1": 33671003, "need_count#6": 1}, {"stage_id#1": 33671004, "need_count#6": 1}, {"stage_id#1": 33671005, "need_count#6": 1}, {"stage_id#1": 33671006, "need_count#6": 1}, {"stage_id#1": 33671007, "need_count#6": 1}, {"stage_id#1": 40000001, "need_count#6": 1}]}` (first response; 8 stages; truncated word before end in `.txt`, full body is in JSON).
- `23502 {"stage_id#1": 33671001}` → `23503 {"stage_id#2": 33671001}`.
- `23508 {}` → `23509 {"stage_id#2": 33671001, "unlock_add_ins_ids#4": ["b2ce8410b1ce8410"], "unlock_ingre_ids#3": ["a5808410a3808410a1808410"]}` (packed byte strings; 8 hex chars per entry).
- `23504 {"index_star#3": ["010203"], "stage_id#1": 33671001, "total_score#2": 864}` → `23505 {"index_star#4": ["010203"], "is_new_best#6": true, "rank_rewards#5": [{"count#2": 20, "item_id#1": 770002}, {"count#2": 20, "item_id#1": 770002}, {"count#2": 10, "item_id#1": 770002}], "stage_id#2": 33671001, "total_score#3": 864}`.
- `23506 {"receive_times#2": 1, "stage_id#1": 33671001}` → `23507 {"rewards#2": [{"count#2": 4000, "item_id#1": 21100008}]}`.
- Second `23500/23501`: stage 33671001 now `{"best_score#3": 864, "index_star#4": ["010203"], "stage_id#1": 33671001, "status#2": 2}`, stage 33671002 `status#1`. So `status 1`=unlocked/available, `2`=completed; `need_count#6` is the unlock requirement for later stages (value 1 observed).
- Docs: café map `801001001001` entered 13:45:26.139; exit city 13:46:08.
- Counts: 23500/23501 ×2, each other pair ×1.

**Schema & tables:** `cs_coffee.proto` exists at `recon/project_extract/.../cs/cs_coffee.proto` (not opened here —
field names above are the decoded names, so cross-check numeric field numbers against the proto before coding).
`recon/hotfix_table_list.txt` lists the client coffee tables (`c_coffeeaddins`, `c_coffeeaddinsgroup`, `c_coffeeflavor`,
`c_coffeeingre`, `c_coffeeorder`, `c_coffeestagegroup`, …) — **none extracted**. `data/` has no coffee table
(single hit is `global_event_sub.json`). `proto.rs` has no 2350x constants/encoders; no handler found.

**Implementable now:** the full request/response contract for the single stage `33671001` (status, score 864, stars
`010203`, rewards 770002×20/20/10, claim → 21100008×4000, `receive_times`), plus the stage list from the observed
`23501`. **Blocked on tables:** the full stage→rewards mapping, unlock `need_count` semantics, `unlock_add_ins_ids` /
`unlock_ingre_ids` catalogs, star thresholds, best-score persistence rules for other stages.

### E2. Urban memory — `10810..10813` (+ `10821`, `10824/10825`)

**Observed:**
- `10810 {}` → `10811 {"urban_memory_list#2": [{"urban_memory_id#1": 1001}], "observe_collection_list#3": [{"observe_cfg_id#1": 1010077, "observe_state#2": 2}]}` (first login response has only `urban_memory_list#2 [{"urban_memory_id#1": 1001}]`; later ones add `observe_collection_list#3`).
- `10812 {"observe_cfg_id#1": 1010077}` → `10813 {"observe_cfg_id#2": 1010077, "observe_state#3": 2}`; ×3 with `1010077`, `1010040`, `1010294` (docs: 12:54:03, 13:09:10, 14:32:08, "state 2").
- `10821 SC_URBAN_MEMORY_OBTAIN_ITEM_NTF` ×5 (body not sampled); `10824/10825` `CS/SC_URBAN_MEMORY_GET_TRACK_REQ/RSP` ×17 (bodies not sampled).
- Counts: 10810/10811 ×17, 10812/10813 ×3.

**Table:** `p_observecollectiontable` (150 rows) fields `ID, ObserveCollectionType(int32), UrbanMemoryLevelGroupID(uint64), RewardItem(bytes, repeated), ObserveExp(uint32, opt), RegionID(uint64), SubregionID(uint64)`; e.g. `1001004 {ObserveCollectionType:1, RewardItem:["21100008=1000"], RegionID:100001001, SubregionID:100001001002}`. Also `c_exposeinfotable.data` extracted in `recon/tables7`, `p_collectionsubregionmapping.data`.
**Code:** `proto.rs`/gateway have no 10810-10813 handler (grep for URBAN_MEMORY found nothing).
**Implementable now:** yes for the query/observe pair — request/response field numbers are observed (`10811`: 2=urban_memory_list, 3=observe_collection_list; `10812`: 1=observe_cfg_id; `10813`: 2=observe_cfg_id, 3=observe_state) backed by `p_observecollectiontable`. Still missing: `10821`/`10824`/`10825` bodies and what `observe_state 2` triggers (rewards/compendium).

### E3. Wind roads — `21206..21210`

**Observed:**
- `21206 {}` ×10 → `21207 {"wind_roads#2": [{"sub_region_id#1": 100001002002, "wind_road_id#2": ["aefdac05affdac05b0fdac05b1fdac05c5cbad05"]}, {"sub_region_id#1": 100001002006, "wind_road_id#2": ["ffb5af05feb5af05fdb5af05fcb5af05fbb5af05fab5af05f9b5af05f8b5af05f7b5af05f6b5af05f5b5af05f4b5af05f3b5af05f2b5af05f1b5af05efb5af05eeb5af0580b6af0581b6af05"]}, {"sub_region_id#1": 100001002001, "wind_road_id#2": ["a7afac05b1afac05af…"]}]}` (identical on each request; full list is in the JSON).
- At the unlock moment: `21209 {"wind_road_id#1": 11112702}` → `21208 {"wind_road_data#2": {"sub_region_id#1": 100001001001, "wind_road_id#2": ["fea1a605"]}}` → `21210 {"wind_road_id#2": 11112702}`.
  (Note the order: request, push `21208` for the subregion, then `21210` echo; `21210` shows no `result` field = 0.)
- `wind_road_id#2` entries are packed variable-length (4- or 5-byte) values, not fixed-width.

**Tables:** no wind-road table exists under `data/` or `recon/tables*`; `hotfix_table_list.txt` has no matching name found for wind roads (keyword `wind` appears only in `global_event_sub.json`).
**Code:** no 21206-21210 constants in `proto.rs`; no handler.
**Implementable now:** response shape (`21207/21208/21210`) and the by-cost unlock round trip, **if** the road catalog
(all wind_road_id per sub_region_id, costs) is supplied; the observed `21207` body gives the initial unlocked set
for the 3 subregions in that capture. **Missing:** wind-road table (cost, subregion membership, prerequisite feature 32?).

### E4. Exploration expose — `20019/20020`, `20023-20025`

**Observed:**
- `20019 {"line_ids#1": ["caaefda707cbaefda707…"]}` → `20020 {"lines#2": [{"line_id#1": 1962891082}, {"line_id#1": 1962891083}, …]}`; one request was `{}` and its response `{}` (lines 7714→7727 in the `.txt`), so an empty `line_ids` yields an empty `lines` list.
- `20023 {"region_ids#1": ["91e498c4f40292e498c4f402…"]}` → `20024 {"regions#2": [{"region_id#1": 100001002001}, …, {"expose_count#2": 1, "region_id#1": 100001001001}, {"region_id#1": 100001001002}, …]}` (second sample shows `100001001002` `expose_count#2: 1`).
- `20025` ×2: `{"regions#1": [{"expose_count#2": 1, "region_id#1": 100001001002}]}` then `{"regions#1": [{"expose_count#2": 2, "region_id#1": 100001001002}]}` (docs: 12:45:17.573 → 14:01:54.301).
- Counts: 20019/20020 ×18, 20023/20024 ×18, 20025 ×2.

**Tables/data:** `data/expose.json` exists (not inspected); `recon/tables7/c_exposeinfotable.data`,
`p_collectionsubregionmapping.data`, `p_worldcollectobjtable.data` extracted; `p_observecollectiontable` carries
`RegionID`/`SubregionID`/`RewardItem`.
**Code:** no 20019/20020/20023-20025 handlers in `proto.rs` (grep found none).
**Implementable now:** the three request/response pairs plus the `20025` push; `20024` only needs region ids with
optional `expose_count` (0 omitted) and `20020` only needs echoed `line_id`s (client renders line contents itself).
**Missing:** whether `20020` must filter by unlocked lines and how `expose_count` is derived (from `20102` collection operations) — needs `data/expose.json`/`c_exposeinfotable` inspection.

### E5. Generic business reward — `22600/22601`

**Observed (3 pairs; body carries `business_type` and `business_param` = the dungeon/group id):**
- `22600 {"id#2": {"business_param#2": 203061, "business_type#1": 1}}` → `22601 {"id#3": {"business_param#2": 203061, "business_type#1": 1}, "items#4": [{"item_id#1": 1, "item_num#2": 1600}, {"item_id#1": 770004, "item_num#2": 150}, {"item_id#1": 11406001, "item_num#2": 17}]}`.
- `22600 {"id#2": {"business_param#2": 203061, "business_type#1": 1}, "method#1": 1}` → `22601 {"id#3": {…203061…}, "items#4": [ …same 1600/150/16 …], "extra_items#5": [ …1600/150/16… ], "method#2": 1}` (note `method=1` response also carries `extra_items`; observed `items` count 16 in this second pair — the `.txt` sample shows `11406001: 16`).
- `22600 {"id#2": {"business_param#2": 204051, "business_type#1": 1}}` → `22601 {"id#3": {"business_param#2": 204051, "business_type#1": 1}, "items#4": [{"item_id#1": 1, "item_num#2": 500}, {"item_id#1": 770004, "item_num#2": 150}, {"item_id#1": 71201032, "item_num#2": 1}, {"item_id#1": 71201163, "item_num#2": 2}, {"item_id#1": 71201162, "item_num#2": 1}, {"item_id#1": 71202162, "item_num#2": 1}, {"item_id#1": 71202031, "item_num#2": 1}]}`.
**Wire:** `id` = field 2/3, `items` = field 4 (item_id=1, item_num=2), `extra_items` = field 5, `method` = 1/2.
**Code:** no `22600/22601` constants or handler in `proto.rs`/gateway (matches audit "missing").
**Tables:** `data/progression.json` `repeatable_dungeons(221)`, `dungeon_types(19)`, `data/gameplay.json`
`p_repeatabledungeonsgrouptable`/`p_repeatabledungeonstable`, `data/drops.json` — not inspected here.
**Implementable now:** the request/response envelope and the two observed reward payloads (203061, 204051) are exact;
table-driven rewards need the repeatable-dungeon reward rows confirmed. `business_type 1` only was observed.

### E6. Task-driven collection/container unlocks (`unlock_type=2`, children)

Evidence is from the docs (reconstruction lines 285-296; audit G4), not re-read from the timeline in this pass:
- `102026` opens at 12:47:24.198 right after side task `9021` completes, `unlock_type=2`, param `902102`; children `12010×5 / 12020×5 / 12031×4 / 12042×4` spawn and `20103` status updates follow.
- `109034`, `unlock_type=2`, param `901102`, after `9011`; children `12032/12041`.
- `109039` children `11010/11020/11030/11040 ×11`; `106072` children `13010×2/13020×2/13031/13042`; `110101` children `13032/13041`.
- Local data: `p_collectiontable` (431 rows; fields incl. `CollectionType, UUID, DropID, RefreshConfigID, RewardLimitID, CollectionDropID, AutoDestroy, RewardLevel, IconID, StaminaType…`),
  `p_collectiondroptable` (16 rows: `ID, CollectionDropID, GroupID, CollectionID, Weight`; e.g. drop 9002 → group 1 `13010`, group 2 `13020`),
  `p_collectionrewardlimittable` (5 rows), `p_collectionsubregionmapping.data` extracted.
- Param pattern: both observed params equal `task_id * 100 + step` (`9021→902102`, `9011→901102`); this is a
  consistent hypothesis only, not verified against a table.
**Implementable now:** the data tables for children/reward limits exist; the `unlock_type=2` rule itself needs
the `unlockconditiontable` (extracted at `recon/tables7/p_unlockconditiontable.data`) read to confirm the param format.

### E7. Additional dungeon rewards

Not investigated beyond what is listed above (E5). Local tables present but unread: `progression.json`
`repeatable_dungeons`, `dungeon_types`, `gameplay.json` `p_repeatabledungeonsgrouptable`/`p_repeatabledungeonstable`,
`data/drops.json`, `recon/tables7/p_droptable*.data`. Docs record `207004` finish (`20205` rewards
`770004×200, 21100001×2, 11201003×1, 12240001×1, 71201111-14×1, 21501038×1`, team level 1→2, group unlocks
20401-20408) and `204051` via `22600` (E5). Remaining: map each `20205` reward list and `22601` payload to the
repeatable-dungeon tables.

---

## 3. Implementability summary

| Item | Protocol evidence | Local table | Can implement now |
|---|---|---|---|
| Talents `10500-10504` | exact (proto + 5 sequences) | **none** (node/template/attr tables not extracted) | protocol + persistence only; costs/prereqs/attrs blocked |
| Constellation `22800-22803` | exact (existing code matches) | `p_constellationtable` (AffixID), `p_characterconstconfig` | already done; **source 8 attributes blocked** (no affix table, no post-activation `20807`) |
| Buff source 6 | `20807` row: MAXHP multi 1600 only | `buff_defs`/`buff_effect` are shop buffs (link unproven) | blocked (buff identity unknown) |
| Level/break parity | checkpoints in docs | `develop`, `level_template`, `break_template`, `level_cost` | verify/fix template-row mapping (13,695,696 vs 2337 mismatch); then add slots |
| Motive/equipment attrs | wired in `owned_attr_details` | `motives`, `main_equipment`, `sub_equipment`, `sub_attr_group`, `sub_attr_scale`, `main_refine` | fix hardcoded `rare=1` (`progression.rs:1991`) against equipment checkpoints |
| Coffee `23500-23509` | full lifecycle, 1 stage | **none** (coffee tables hotfix-listed only) | protocol + stage 33671001 exact; other stages/costs blocked |
| Urban memory `10810-10813` | query/observe exact | `p_observecollectiontable` | implementable; 10821/10824/10825 bodies unsampled |
| Wind roads `21206-21210` | 21207/21208/21210 bodies exact | **none** | response shape + observed unlocked set; cost table missing |
| Expose `20019-20025` | exact bodies (1 empty-request pair) | `data/expose.json` (unread), `c_exposeinfotable` | implementable; derivation of `expose_count` to confirm |
| Business reward `22600/22601` | exact for 203061/204051 | repeatable-dungeon tables present (unread) | envelope + two payloads implementable now |
| Container `unlock_type=2`/children | docs only in this pass | `p_collectiontable`, `p_collectiondroptable`, `p_collectionrewardlimittable`, `p_unlockconditiontable` | tables present; rule to confirm from unlock condition table |
| Dungeon rewards | docs only | repeatable dungeon tables/drops present (unread) | mapping unstarted |

### Exact gaps (each needs a file read or capture before coding)
1. Talent node catalog/prereq/cost/attribute tables: `p_talentnodetable`, `p_talenttemplatetable`, `p_talentattributecontenttable`, `c_talentconstconfig` — not under `recon/`; only the hotfix list names them.
2. `20807` after a talent upgrade / constellation activation / motive change — only one `20807` exists in this capture.
3. Affix table for constellation `AffixID 510011/510012`.
4. Buff identity for source 6 (no buff frame inspected, ids unknown).
5. Level-template row/break mapping arithmetic (13,695,696 = 7056×1941 vs template 2337).
6. Events surrounding each `10502` (item consumption/bag change `10212`, `10217`) — unread.
7. Full `21207`/`20020`/`20024` bodies, `10821`/`10824`/`10825` bodies, `10501` bodies — all in the timeline JSON, not yet dumped.
8. Coffee/or wind-road client tables and the repeatable-dungeon reward rows — not extracted/read.
9. `data/expose.json`, `data/collection.json`, `data/drops.json`, `data/battle_attributes.json` — not opened.

# Consolidated quest evidence-blocker report

Date: 2026-12-26. Baseline: commit `222f807`, branch `feature/official-gameplay-systems`. Account/progression state was not modified. No server or client gameplay code was changed for this report.

## Executive status

Current executable framework result across 910 authored quests:

| Status | Quests |
|---|---:|
| Passed (protocol-level executable simulation) | 742 |
| Not drivable by current drivers (72; 67 prerequisite-chain limits, 3 case34 conflicts, 1 type53 affinity, 1 type41 p2=0) | 72 |
| Not eligible (scanner unsupported target types) | 96 |
| Failed | 0 |

Of the 168 currently blocked quests, **65 can be reduced without new official evidence** through driver/framework/server work using already established behavior:
- **34 not-eligible quests**: 19 using only type 17 mode 0 (already implemented/auto-tested; currently excluded because the matrix marks type 17 globally partial) and 15 using only type 54 p3=1 (official semantics proven by capture 1798202407, but scanner/matrix marks type 54 partial and the driver does not yet seed/complete the referenced finished task).
- **31 not-drivable quests**: 18 blocked only by map/side-chain prerequisite driver limits, 9 by type 54 p3=1-only prerequisites (same known semantics), 3 by case34 multi-ending stage conflicts in the test fixture, and 1 by type 53 affinity driver coverage (affinity behavior already has targeted tests).

Upper bound after that no-new-evidence work: **807 passed / 103 genuinely evidence-blocked** (62 not-eligible + 41 not-drivable). This is an upper bound; individual driver work can still uncover test failures.

## Blockers by shared root cause, in coverage-impact order

Coverage-impact order uses the union of directly affected quests (quests containing the action) and indirectly affected quests (not-drivable quests whose type20 prerequisite task needs the mechanism). Counts are from `data/tasks.json`, `data/case_catalog.json`, `docs/reports/quest-compatibility-report.json`, and `docs/reports/quest-executable-results.json`.

### 1. Cross-task and phase-reference waits (type 54 and type 49) — 81 quests affected

#### 1A. Type 54, p3=0 (unresolved state variant) — 47 quests

- **Mechanism / parameters**: `server_target_type=54`, `server_param1` = referenced task ID, `server_param2=1`, `server_param3=0`. Server currently implements only p3=1 (referenced task finished). p3=0 remains a 1202 pending barrier.
- **Directly affected**: **17 quests** (54 actions): 80436, 80437, 80462, 80463, 80464, 80608, 80609, 80702, 80703, 80726, 80727, 80728, 80808, 80819, 81206, 81207, 910003.
- **Indirectly affected**: **30 not-drivable quests** whose type20 prerequisite task contains p3=0 actions (80432, 80438, 80465-66, 80472-75, 80611-12, 80614-17, 80704, 80712-13, 80715-18, 80827-30, 81210, 81213-16).
- **Representative quests, objectives, cases**:
  - 80608 / 80609, *The Scarlet Poison* (case 2007): waits on linked case tasks 80602, 80613, 80611, 80612, 80614-80617 etc.; action 8060800801 has `p1=80602,p2=1,p3=0`.
  - 80702 / 80703, *The Macabre Soirée* (case 2008): waits on 80713, 80716, 80718 etc.
  - 80462 / 80463, *Between Breaths* (case 2009): waits on 80470, 80471, 80465 etc.
  - 80436 / 80437, *The Perfect Blend* (case 2013): waits on 80432 p3=0 plus others.
  - 81206 / 81207, *Kith, Kin, and Craftsmanship* (case 2014): waits on 81203, 81211, 81212 etc.
  - 80808 / 80819, *Descriptive Notation* (case 2015): waits on 80821, 80822, 80829/80827.
  - 80464, 80726-80728, 910003: standalone story tasks with type54 p3=0 and no linked case row.
- **Existing evidence / research**: Official recovered publish capture `1798202407` events 22134-22145 proves only **p3=1** (70107 after 70100 FINISH; 70107 step 70107002 action 7010700200 already progressed, then 70107003). p3=0 rows point to sibling/child tasks; no timeline capture in `captures/` or `recordings/` contains a p3=0 action. Task graphs show p3=0 targets are parallel case tasks and some have p3=1 rows to the parent task in the same step.
- **Exact missing information**: What state of the referenced task p1 satisfies p3=0 (not started, started/accepted, failed, or optional-ignored), and whether p2=1 means same state value or count.
- **Further independent investigation possible?** Limited: re-check task graph relationships and case publish tables; existing captures already scanned, and no client enum definition exists locally. Likely cannot be closed without a capture.
- **Driver improvement alone?** No; semantics are genuinely unknown.
- **New official recording genuinely required?** Yes.
- **Expected coverage improvement if resolved**: up to +47 quests (17 direct + 30 indirect), with largest effect after p3=1 is also enabled.

#### 1B. Type 54, p3=1 (implemented, eligibility/driver gap) — 64 quests union, 24 reducible without new evidence

- **Mechanism / parameters**: type 54, p1 referenced task, p2=1, p3=1. Server implements it from official capture; waits complete when p1 is in `completed_tasks`.
- **Directly affected**: **28 not-eligible quests**: 70106-70108, 80358-59, 80397-98, 80436-37, 80439, 80462-63, 80608-10, 80702-03, 80808, 80819, 80909-10, 81206-07, 81308-09, 81608-09, 910003.
- **Indirectly affected**: **36 not-drivable quests** via prerequisite tasks containing p3=1 actions.
- **Representative quests**:
  - 70106/70107/70108, *The Resurrection Mystery* (case 3001): wait on case task 70100, 70117/70118/70114.
  - 80358/80359, *Death of an Artist* (case 2011): wait on 80351.
  - 80397/80398, *Death of a Writer* (case 2002): wait on 80301.
  - 80909/80910, *In the Name of Love* (case 2004): wait on 80901.
  - 81308/81309, *Where There's a Will* (case 2016): wait on 81301.
  - 81608/81609, *The Vanishing Silhouette* (case 2018): wait on 81607.
  - 80610, 80439, 910003: standalone story tasks; 80610 waits 80611/80612; 80439 waits 80438; 910003 waits 910005.
- **Existing evidence**: Official capture 1798202407 events 22134-22145 plus `test_type54_task_wait.py` PASS (negative gate and positive 70107002→70107003). Framework currently skips all type54 quests because matrix status is partially implemented and driver has no type54 p3=1 seed/completion path.
- **Exact missing information**: No official evidence missing for p3=1. Missing only driver support and granular matrix/eligibility handling so p3=1 is allowed while p3=0 stays barred.
- **Further independent investigation possible?** Yes, implementation work; no new capture needed.
- **Driver improvement alone?** Yes, completes the referenced task/precondition through real completion state and marks p3=1 rows eligible.
- **New official recording required?** No for p3=1.
- **Expected coverage improvement**: +24 quests without new evidence (15 not-eligible with only p3=1; 9 not-drivable whose prerequisites need only p3=1), plus p3=1 portions of mixed quests after p3=0 evidence arrives.

#### 1C. Type 49 — 10 quests

- **Mechanism / parameters**: `server_target_type=49`, `server_param1` = task ID, `server_param2=1`; one row per quest, p3 empty.
- **Direct/indirect**: **10 directly affected, 0 indirect**: 41007, 80101-80105, 80201, 80202, 80204, 80205.
- **Representative quests/objectives**:
  - 80101-80105, *Extraterrestrial Tales* (case 4002): final objectives wait on task 80107 (`p1=80107,p2=1`) after client/case actions.
  - 80201/80202/80204/80205, *Legend of the Werehound* (case 4001): wait on task 80210.
  - 41007 (character/affinity story chain 41xxx): waits on task 1030401.
- **Existing evidence**: Task relationships show 80107/80210 are parallel case tasks; type20 already means "wait for referenced task finished", so type49 likely means started/accepted or another task-state check. No capture contains an 801/802/41007 type49 action completion. Matrix has no implementation entry (insufficient evidence).
- **Missing information**: Exact referenced task state (accepted/started vs finished vs published) and whether p2=1 is state or matching mode.
- **Independent investigation possible?** Limited: inspect case publish/start order in catalog and task `next` graph; currently ambiguous and no client-side server enum.
- **Driver improvement alone?** No.
- **Recording required?** Yes.
- **Expected coverage improvement**: up to +9 quests (9 only-type49; 80205 also needs type27; all 10 if type27 also resolved).

### 2. Case and Evidence Board mechanics (type 17 mode 2, case34 multi-ending conflicts, advance_type 4) — 15 quests directly/indirectly touched; 3 reducible now

#### 2A. Type 17 mode 2 (clue condition) — 15 quests union

- **Mechanism / parameters**: `server_target_type=17`, `server_param1` = clue IDs joined by `#`, `server_param2=2` (mode 0 checks clue ownership; mode 2 unresolved). 8 mode-2 actions in 7 quests.
- **Directly affected**: **7 not-eligible quests**: 80431 (*The Perfect Blend*), 80701 (*The Macabre Soirée*), 80814 (*Miracle of the Waterways*), 81201 (*Kith, Kin, and Craftsmanship*), 81401 (*The Potted Rose*), 81501 (*The Gutter Wraith*), 81607 (*The Vanishing Silhouette*).
- **Indirectly affected**: **8 not-drivable quests** whose prerequisite task contains mode-2 actions (5 also need type51; 3 need only mode2).
- **Representative quests/objectives**:
  - 80431, *The Perfect Blend*: step 80431008 checks clue groups `2013201#2013202` and `2013204#2013205#2013206` with p2=2.
  - 80701, *The Macabre Soirée*: `2008201#2008202#2008203#2008204#2008207`.
  - 80814, *Miracle of the Waterways*: `2010202-2010209` (map 106).
  - 81201, *Kith, Kin, and Craftsmanship*: `2014201-2014205#2014209`.
  - 81401, *The Potted Rose*: `2017206`.
  - 81501, *The Gutter Wraith*: `2012201-2012209` (map 106).
  - 81607, *The Vanishing Silhouette*: `2018205#2018206`.
- **Existing evidence/research**: `cases.rs clues_owned_for_wait` treats mode 0 as clue ownership and returns a 1202 error for mode 2 explicitly; 140 total type17 actions, 132 mode 0 implemented, 8 mode 2 unresolved. Case catalog has clue `required_by_stage_ids` and `clue_deduced` state. No capture for mode2.
- **Missing information**: Whether mode2 checks clues placed on the board (`clue_on_slot`), deduced state (`clue_deduced`), evidence/conclusion association, or negation.
- **Independent investigation possible?** Yes: compare mode2 clue lists with stage `required_by_stage_ids`, `clue_deduced`/`clue_on_slot` state in case state and client Evidence Board handling (`c_UMG_ClueBoardMain`/`ClueBoardNew_Dynamic`); test hypotheses against the listed stages. If a single predicate distinguishes mode2 from mode0, it may be derivable locally; otherwise capture needed.
- **Driver improvement alone?** No until predicate is known; after semantics known, no new driver needed beyond case state seed/place-clue driver.
- **Recording required?** Only if local predicate investigation remains ambiguous; otherwise likely not.
- **Expected coverage improvement**: up to +15 quests (7 direct not-eligible + 8 indirect), with ancillary unblocking of mixed type51 chains.

#### 2B. Case stage `advance_type=4` — 5 stages, 1 direct quest, case 1006

- **Mechanism / parameters**: `server_stages` `advance_type=4` on stages 1006104, 1006105, 1006106, 1006107, 1006108 of *Cinderellas Case* (case 1006); stage 1006108 is required by task 11028 action 1102801300 (type18, `server_param1=1006108`, map 222). `advance_type_name` is absent; known enums Auto=1, Task=2.
- **Direct/indirect**: 1 direct quest action (11028), case 1006 has 7 associated quests (11010, 11011, 11014, 11020, 11023, 11025, 11028); framework passes 11028 by seeding finished stage, so current executable count does not show it, but natural player progression through these stages is at risk.
- **Representative objective**: *Cinderellas Case* / *The Stolen Silver Mystery* investigation in the ClueBoard stage chain; task 11028 step 11028013 waits for stage 1006108 after clues 1006211/1006212.
- **Existing evidence/research**: Case catalog records 5 stages with advance_type4, clue requirements, and one type18 wait action; server case logic handles Auto/Task/other types but no explicit advance_type4 transition rule; no official capture showing these stages advancing.
- **Missing information**: Enum meaning of advance_type4 (likely clue/deduction-triggered auto-advance or client-side stage advance; not proven) and the event that advances the stage.
- **Independent investigation possible?** Yes: inspect client Evidence Board `OnUIStageAdvance`/ClueBoardNew Lua and case table fields for advance types; compare with stage clue requirements and `clue_deduced` handling. May be derivable or at least narrow the capture.
- **Driver improvement alone?** No if semantics wrong; current test seed bypasses it and must not be treated as proof.
- **Recording required?** Yes unless local client Lua establishes the exact rule with confidence; recommend one Evidence Board capture during Cinderellas Case.
- **Expected coverage improvement**: 1 direct task action plus correct real-case progression for up to 7 case 1006 quests.

#### 2C. Case34 multi-ending stage conflicts (driver limitation) — 3 not-drivable quests

- **Quests**: 80509 (*Between Meals*, case 2006), 80824 (*Miracle of the Waterways*, case 2010), 81502 (*The Gutter Wraith*, case 2012).
- **Cause**: One seeded case state cannot have two different `current_stage` values for the same case; side/prerequisite tasks in these scenarios require stages 20061051 vs 20061052, 2010106 vs 20101042, 2012106 vs 20121032. Server can handle them sequentially in a real multi-ending playthrough; framework's one-shot seed cannot.
- **Existing evidence**: Case catalog stage definitions and the framework conflict detector; no official evidence gap.
- **Missing information**: None for server mechanics; need a sequential case-branch driver or per-phase seeding with legitimate prior ending state.
- **Independent investigation possible?** Yes, test harness design only.
- **Driver improvement alone?** Yes.
- **Recording required?** No.
- **Expected coverage improvement**: +3 quests without new official evidence.

### 3. World collection / pickup objectives (types 27 and 51) — 15 quests union

#### 3A. Type 27 — 7 quests

- **Mechanism / parameters**: `server_target_type=27`, `server_param1` item id or 0, `server_param2` collection/world placement id or empty. 13 actions in 7 quests: 9036, 9037, 9039, 31122, 41004, 80205, 61039900.
- **Direct/indirect**: **7 directly affected, 0 indirect**.
- **Representative quests/objectives**:
  - 9036/9037/9039 (side tasks, task_type 2): item ids 21700014/15/16/17 (items table show_type 22 collection items), empty p2.
  - 31122: p1=21700063, p2=40057 (collection template 101104034 scatter pickup, refresh 1001, reward limit 40057).
  - 41004 (character story 41xxx): p1=21800001 (show_type 21, rare 5), p2=3002.
  - 80205, *Legend of the Werehound* (case 4001): p1=21700083, p2=40076.
  - 61039900 (task_type 2, map 103): six rows p1=0, p2=111661-111666 (world placement objects at block 100001002006, template 202 collection type 1, positions in `data/collection.json`).
- **Existing evidence/research**: Items `217000xx` have collection/observation UI types; collection templates and world placements exist in `data/collection.json`; no server handler for type27; no capture.
- **Missing information**: Exact completion predicate: owning item p1, harvesting specific world placement p2, collecting from template, or any pickup; whether count/threshold matters.
- **Independent investigation possible?** Yes: inspect `P_CollectionTable`/world pickup and client target_type near these actions; maybe infer ownership vs placement; still ambiguous for p1+p2 combinations.
- **Driver improvement alone?** No; after predicate is known, a pickup/drop simulation driver is possible.
- **Recording required?** Yes; one of 9036 / 31122 / 80205 acquiring the listed item and watching objective clear.
- **Expected coverage improvement**: +7 (6 pure type27; 80205 also needs type49).

#### 3B. Type 51 — 8 quests union

- **Mechanism / parameters**: `server_target_type=51`, `server_param1` = collection table id (20002/20003; world pickup templates uuid 101104003/101104004), p2/p3 empty. 3 actions.
- **Directly affected**: **3 not-eligible quests**: 80305 (*Death of a Writer*, case 2002, p1=20002), 80701 (*The Macabre Soirée*, case 2008, p1=20003), 80707 (*The Macabre Soirée*, p1=20003).
- **Indirectly affected**: **5 not-drivable quests** whose prerequisites also need type17 mode2/type51 (80702/80703/80704/80705/80712? as per dependency chain; all 5 have mode2 as well).
- **Representative objectives**: collect world pickup type 20002/20003 placed in map; exact display wording not in extracted task action tables.
- **Existing evidence**: `data/collection.json` maps 20002/20003 to collection type 0, refresh config 4001, auto-destroy, reward limit 1; no type51 handler/capture.
- **Missing information**: Whether type51 checks pickup once, total pickup count, or spot collected; relationship to `collection_type`, and interaction with type27.
- **Independent investigation possible?** Yes, extend collection extraction/localization and inspect client state; likely still needs one pickup capture to confirm.
- **Driver improvement alone?** Not yet; after predicate known, map to collection pickup driver.
- **Recording required?** Yes, unless local tables prove the exact predicate; recommend one pickup in 80305/80701.
- **Expected coverage improvement**: +2 direct quests if only type51 resolved; up to +7 combined with type17 mode2 (3 direct +5 indirect minus overlaps).

### 4. World interaction and story-event objectives (types 47/48, 23, 33, 37, 43) — 17 quests union

#### 4A. Types 47 and 48 (outside stamina buffs) — 12 quests

- **Mechanism / parameters**: `server_target_type=47` and `48`; 12 actions each, p1=`160001#160002` (outside buff table: 160001 StaminaRecoverSpeed_ADD +1000000, 160002 StaminaCostModifier_MUL 2000), p2/p3 empty. Both appear in the same 12 character-story tasks (task_type 2): 11113701, 11123701, 11133701, 11143701, 11213701, 11223702, 11233701, 11243701, 11253701, 11263701, 11413701, 11423701.
- **Direct/indirect**: 12 directly affected each, same 12-quest union; 0 indirect.
- **Representative objective**: character/companion story steps containing client target types 49/55/66/33 followed by a server target that checks or applies stamina buffs 160001/160002. Task 11233701 order: target49 → target55 → server47 → target66 → target33 → server48.
- **Existing evidence**: `P_OutsideBuffTable` data and task sequence; no server handler or capture; buff semantics (apply buff, require buff active, remove/expire) not established.
- **Missing information**: Whether 47 applies/checks buffs or enters a stamina mode and whether 48 removes/verifies removal; what gameplay action normally triggers it (e.g. mount/vehicle, food, tea, or story interaction).
- **Independent investigation possible?** Yes: inspect client player-state/buff Lua and character-story scripted actions (`target_type 55/66/33` semantics, vehicle/mount systems) to correlate with buff ids; likely narrows it, but a short capture is safest.
- **Driver improvement alone?** No until action trigger is known.
- **Recording required?** Yes, one complete character story step showing which player action precedes the buff change and objective completion.
- **Expected coverage improvement**: +12 quests (both types must be resolved; 0 if only one is resolved because every task contains both).

#### 4B. Type 23 normal map actions plus dormant fail_action rows — 3 quests union

- **Mechanism / parameters**: `server_target_type=23`; 219 rows total = **2 normal progress actions** (`2112001800` p1=map234 task 21120; `7010006200` p1=map100 task 70100, *The Resurrection Mystery*), **206 fail_action rows** referenced from step fail_action fields, **11 orphan rows**. Normal server_param1 equals action map id.
- **Direct/indirect**: 2 direct not-eligible quests (21120 also needs type37; 70100 also has type17 mode0); 1 indirect not-drivable quest waits on task 21120.
- **Existing evidence**: Engine does not execute fail_action transitions; normal rows likely map/region event but no capture; fail rows dormant unless a task fails.
- **Missing information**: Normal action semantics (map entry, map open, or leave?) and whether fail_action execution is needed for any reachable quest; no official capture of normal 2112001800/7010006200.
- **Independent investigation possible?** Yes: inspect scenario/map data for maps 234/100 and step context; still no definitive server rule.
- **Driver improvement alone?** No for normal rows; map driver could report arrival once semantics confirmed.
- **Recording required?** Yes for one normal map objective; fail_action sample only if a reachable fail path is intended.
- **Expected coverage improvement**: 1 direct quest if 37 also resolved (21120) and 1 indirect chain (2 quests total for 23+37); 70100 additionally needs 17 mode0 eligibility (already driver-supported).

#### 4C. Types 33, 37, 43 one-off waits — 3 quests direct, 4 union with 23/37

- **Type 33**: action 4100600100, p1=0,p2=0, task 41006 (character/affinity chain 41xxx; has map-exit type44 nearby). 1 quest direct, 0 indirect.
- **Type 37**: action 2112003000, p1=2, map 262, task 21120 (world story/exploration quest); 1 quest direct + 1 indirect (`21136` or dependency chain) = 2 union.
- **Type 43**: action 4100800200, p1=0, task 41008 (character/affinity chain 41xxx; adjacent type4 map action); 1 quest direct.
- **Existing evidence**: Neighboring task steps inspected; no capture or client/server enum definition; each appears once, suggesting a scene/cutscene/state milestone rather than a recurring system.
- **Missing information**: Exact event or state for each single action; whether they wait for scenario end, interaction, vehicle state, or map condition.
- **Independent investigation possible?** Limited: inspect scenario/task action target types and Lua listeners; likely cannot prove without capture.
- **Driver improvement alone?** No.
- **Recording required?** Yes, one story/scene capture each (can be combined in a single run if these quests are accessible).
- **Expected coverage improvement**: +1 type33, +1 type43, +2 type37/23 group (4 quests combined with type23; 41006/41008 may be reachable in Lorin companion chain).

### 5. Letter delivery / read / reply conditions (types 50 and 41 p2=0) — 6 quests union

#### 5A. Type 50 — 4 quests

- **Mechanism / parameters**: `server_target_type=50`, `server_param1` = letter id, p2/p3 empty. Actions: 2100100200 (letter 31150092, task 21001), 8080100200 (31150091, task 80801), 11100400200 (31150056, task 111004), 11101700101 (31150078, task 111017).
- **Direct/indirect**: 4 direct not-eligible; 0 indirect.
- **Representative objectives**: story/letter objectives in 21001 (follow-up of *The Nameless Ashes Case* 11010), 80801 (story/character chain near *Cinderellas Case*/*Out of the Downpour*), 111004 and 111017 (main/character story letters). P_Letters rows: letter 31150092 Event=3 TriggerIntArgs [1,11010]; 31150056 [1,111004]; 31150078 [1,111017]; 31150091 [1,80801].
- **Existing evidence**: `story_letters.rs` persists delivered, read, replied; client/story mail state exists; Event=3 delivers 23002 when trigger task becomes active; `letters_replied` only covers type41; no type50 handler or capture.
- **Missing information**: Whether type50 requires letter delivered, opened/read, or replied/claimed.
- **Independent investigation possible?** Yes: inspect client letter UI handlers and P_Letters trigger/delivery flow; delivered vs read state distinction can be tested against task context; capture still needed to confirm exact condition.
- **Driver improvement alone?** No for predicate; after condition known, state/event driver is straightforward.
- **Recording required?** Yes, one letter sequence showing which action clears the objective.
- **Expected coverage improvement**: +4 quests.

#### 5B. Type 41 p2=0 (any-reply caveat) — 2 quests union

- **Mechanism / parameters**: `server_target_type=41`, p1=letter 31150009, p2=0 (empty option) in task 111001 action 11100100101; all other 6 type41 rows have concrete reply option ids and are implemented/tested.
- **Direct/indirect**: 1 direct not-drivable (111001) + 1 indirect not-drivable waiting on task 111001 (111002) = 2.
- **Existing evidence**: Server requires nonzero option id and exact `(letter,option)` match; p2=0 deliberately left pending because "any reply" meaning unconfirmed. Official capture 1797997335 proves exact-option type41; no p2=0 sample.
- **Missing information**: Whether p2=0 means any reply option or a client-local default/first option.
- **Independent investigation possible?** Yes: inspect `p_letters`/reply content table for letter 31150009 and client reply UI to see if it is single-option or if option id defaults to 0; could resolve locally.
- **Driver improvement alone?** No; state predicate needed.
- **Recording required?** Only if local table/UI inspection cannot distinguish any-reply vs specific option; recommend local audit first, fallback one reply capture.
- **Expected coverage improvement**: +2 quests without capture if local evidence resolves; otherwise +2 with one reply capture.

### 6. Combat data and resource systems (not task target types; global blockers)

#### 6A. Missing exact battle attribute rows (102, 1106, 34001, 34002, 34003) — affects 5 named rows and dungeon/encounter progression

- **Mechanism / parameters**: `20909 SC_Get_Battle_Data_Rsp` requests `attr_ids`; server deliberately refuses partial row sets (no sibling cloning). Missing exact encrypted rows: 102, 1106, 34001, 34002, 34003.
- **Affected encounters (recognizable)**:
  - *Experimentum Albi I* / dungeon 206061 requests 34001, 34002, 34003 (field/wave config reconstructed; Experimentum Albi I is in the Combat Training dungeon group).
  - Story/scripted encounter `11410901` requests fight attribute 102 (`c_customworldbattle[11410901]`, field 108114101, expert 11 custom battle).
  - Encounter `320000` requests 1106 (monster instance 4200109 overrides FightAttribute to 1106, level 80).
- **Broader impact**: Audit coverage: missing 33004 touches 14 stage candidates, 34001 touches 12, 34002/34003 each 7; of 186 candidate stages 48 covered with 28 installed rows and 87 with 40-row union (13 additional official candidates recovered but not yet promoted); 28 installed + 13 candidates = 41 vs 48 referenced. Root-cause row count not a quest count; 6 scripted/dungeon flows directly listed as refusing partial 20909 in deployed logs (`1106, 34003, 34002, 34001, 102`).
- **Existing evidence**: Exact row 6 recovered from official capture 1797997335; 13 more exact candidates recovered from official O; scaling validated 51/51 official and 28/28 QA for known bases; missing five rows not present in any recording, official log, or installed package.
- **Missing information**: Exact ciphertext/decrypted stat rows for 102, 1106, 34001, 34002, 34003 under matching role/world context; verified base-stat generator for unknown archetypes; promotion decisions for 13 candidates (require controlled validation).
- **Independent investigation possible?** Yes for promoting the 13 already-recovered candidates and validating known bases; no for the five missing rows (all local evidence scanned). No production base-stat generator exists; do not fabricate.
- **Driver improvement alone?** No; data missing (but candidate promotion/test coverage can be improved without new recording).
- **Recording required?** Yes for the five missing rows; one capture per encounter with same role/world context and raw mitm so row decryption works.
- **Expected coverage improvement**: Removes refusal for 3 named encounters/story fights (206061, 11410901, 320000), plus recovered candidate stages from 48 toward 87+ candidate coverage; not directly counted in 742/72/96 task statuses but required for real gameplay.

#### 6B. Vitality and Free Time rules — global resource/cost enforcement gap

- **Mechanism / parameters**: Vitality and Free Time resource lifecycle and spending; verified Vitality item 770003; Combat Training I (201011) and Experimentum Albi I (206061) authored VitalityCost **30 per base claim, 60 with Multi option**; business reward method 1 currently grants base + extra lists; Free Time numeric identity unverified; coffee_claim consumption unimplemented.
- **Affected gameplay**: Simulation/Combat Training claim flow, Experimentum Albi claims, Café/Free Time consumption, business reward claims, daily missions subtype 22 (Vitality spending), 114 (Free Time spending), 167 (Ultimate uses), 28 (Hilbert Hotel clears), 10 (Expose defeats) remain unrecorded/unsupported; tester5 Lv16 provenance was repeated Combat Training double claims without Vitality charge (preserved, not corrected).
- **Existing evidence**: Costs 30/60 from recovered dungeon type tables; item 770003 identity; official evidence shows rewards appear but not full resource transaction/cap/regen; daily mission subtype partial mapping.
- **Missing information**: Vitality capacity, regeneration rate, overflow/cap behavior, insufficient-resource rejection/display, exact transaction ordering (deduct before/after reward), Free Time numeric id/authored cost/regen, and whether business rewards cost resources or pay both lists by design.
- **Independent investigation possible?** Yes: local tables/configs for Vitality/Free Time and café/coffee/business rewards can be parsed further to recover constants; existing official capture may contain currency displays; implementation/transaction tests can be written once constants are known. Some values may remain evidence-gated.
- **Driver improvement alone?** No for unknown constants; framework can add resource assertions once rules exist.
- **Recording required?** Yes for capacity/regen/insufficient block/Free Time spending if local tables do not provide authoritative values; likely one short Simulation/Café capture.
- **Expected coverage improvement**: No task-action count increase in the 742 executable matrix; unblocks correct economy/daily mission behavior and prevents false reward/resource parity.

## Specifically: can the remaining 72 not-drivable quests be reduced without new official evidence?

Yes, up to **31 of 72**:

| Reducible group | Quests | Why no new evidence is needed |
|---|---:|---|
| Map/side-chain prerequisite driver limits | 18 | Map/return/exit/31 behavior already implemented and tested for main tasks; framework needs side-task map/chain sequencing and side finish handling. |
| Type54 p3=1-only prerequisites | 9 | p3=1 official semantics proven; framework just needs to seed/complete referenced task state for prerequisite tasks and finalize main wait. |
| Case34 multi-ending stage conflicts | 3 | Server logic exists; test fixture needs sequential per-ending case staging instead of one shared current_stage seed. |
| Type53 affinity driver | 1 (41012) | Affinity quota/gift behavior implemented with targeted passing tests; framework lacks a 22306 gift/quota driver. |
| **Total reducible without new official evidence** | **31** | 72 reduces to **41** genuinely evidence-blocked not-drivable quests. |

The remaining 41 not-drivable break down as:
- 30 blocked by p3=0 in a prerequisite (27 mixed 54 p3=0+p3=1, 3 p3=0+mapside).
- 8 blocked by type17 mode2 (5 also type51, 3 mode2 only).
- 1 blocked by type23+type37 map prerequisite.
- 1 blocked by type41 p2=0 (111002 waiting on 111001).
- 1 direct type41 p2=0 (111001) is included above; total 41 with the remaining direct/non-dependency classification: 40 dependency + 1 direct 111001.

Not-eligible reduction without new evidence: **34 of 96** (19 type17 mode0-only + 15 type54 p3=1-only). Remaining 62 not-eligible and 41 not-drivable = **103 genuine evidence-blocked** (upper bound after no-evidence work), leaving at most 103 quests needing evidence; 807 executable potential.

## Consolidation and priorities

1. **Do first without recording (no new evidence):**
   - Driver/matrix granularity for type17 mode0 (19 quests) and type54 p3=1 (15 NE + 9 ND = 24 quests).
   - Side-task map/chain driver and server side-wait finalization (18 quests).
   - Sequential multi-ending case fixture (3 quests).
   - Affinity gift/quota driver (1 quest).
   - Local investigation of type17 mode2 predicate, type41 p2=0 reply options, case stage advance_type4 client rule, and Vitality/Free Time local constants; if resolved, additional gains without recording.

2. **Recording plan only for genuine blockers** (one official session with staged saves is sufficient; no general private-server QA):
   - **Priority A — case/task state waits (54 p3=0, 49)**: play the named Major Cases from the commission/case list (*The Scarlet Poison*, *The Macabre Soirée*, *Between Breaths*, *The Perfect Blend*, *Kith, Kin, and Craftsmanship*, *Descriptive Notation*, *Extraterrestrial Tales*, *Legend of the Werehound*). Capture case acceptance/publish and the task-progress update that clears a side-task objective when a linked case task (e.g. 80602/80613/80611/80612 in *The Scarlet Poison*, 80107/80210 in the named cases) is started or finished.
   - **Priority B — Evidence Board**: in the same cases, complete clue placement on stages listed for type17 mode2 (clue groups in *The Perfect Blend*, *The Macabre Soirée*, *Miracle of the Waterways*, *Kith, Kin, and Craftsmanship*, *The Potted Rose*, *The Gutter Wraith*, *The Vanishing Silhouette*), and specifically advance *Cinderellas Case* stages to stage 1006108 while task 11028 waits. Capture clue grant, placement, deduction, and stage-advance notifications.
   - **Priority C — letters**: during the story triggers for letters 31150092/31150091/31150056/31150078 (tasks 21001, 80801, 111004, 111017) and letter 31150009 (task 111001), open the in-game mail/letter UI and record delivery, opening, reading, replying, and objective update.
   - **Priority D — world pickups and character-story stamina**: collect world pickup objectives in *Legend of the Werehound* (task 80205), *Death of a Writer* (80305), *The Macabre Soirée* (80701/80707), and the collection objectives in 9036/9037/9039/31122/41004/61039900; in any companion Character Story (11233701 etc.) perform the action that applies stamina buffs 160001/160002 and capture the objective update.
   - **Priority E — single-event story waits**: play the companion story steps 41006/41008 and the world quest 21120 through the map 234/262 transitions; capture the step that clears type33/37/43/23.
   - **Priority F — battle/resource**: for the five missing fight rows, run *Experimentum Albi I* (attrs 34001-34003), the encounter `11410901` (attr 102), and `320000` (attr 1106) with raw capture and same account context; for Vitality/Free Time capture a Simulation/Combat Training claim, an insufficient-Vitality block, natural regeneration, a Café/Free Time spend, and a business reward claim.

## Addendum: multi-ending case checkpoint access (70710/70711 evidence requirement)

Case34 quests 80509 (Between Meals), 80824 (Miracle of the Waterways), and 81502 (The Gutter Wraith) require completing both alternative ending Task stages of one multi-ending side case. Authored data records `server.save_stages` and branch publish stages, but after an ending stage completes `select_next_stage` removes `current_stage`; the server never consumes `save_stages`, and `systems_world::case_back` (CS 10710 / SC 10711) explicitly refuses with an honest failure because checkpoint rollback state is unknown. No local capture contains 10710/10711. The legitimate alternate-ending access mechanism is therefore an official-evidence blocker, not a framework-only defect.

Minimized official recording requirement: one session of a multi-ending side case (preferably Between Meals / case 2006) in which the player finishes one ending, switches/accesses the alternate ending, and completes it. Capture the Case Back request/response (10710/10711), any menu action that triggers it, the back type value, resulting current stage and clue ownership/placement/deduction, retention of the first ending, and any reward/unlock notifications. This single recording can close the case34 evidence gap for all three quests.

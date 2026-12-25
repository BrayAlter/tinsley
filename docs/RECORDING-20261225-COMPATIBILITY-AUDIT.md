# Gameplay Compatibility Audit — Recovered Official Session `20261225-203913-official`

Sanitized audit against the Tinsley gameplay baseline (`4baf83c`) using the recovered
client `1.0.1.21` session (`2026-12-25T12:40:08.094Z` to `14:43:42.283Z`, 2h 03m 34.189s,
10,188 application events). Raw evidence is local/ignored. Findings distinguish confirmed
root causes from hypotheses and do not treat a protocol handler or synthetic test as
complete gameplay parity.

## Executive findings

1. **Tester4 reputation blocker has a confirmed official dependency class:** side tasks
   (`task_type 2`) contribute team EXP (+20 observed) and are a large official task
   population (228 active at login; 341 distinct task IDs across the session), but current
   Tinsley has only `QuestMain` rows in `data/tasks.json` and rejects unknown task action
   IDs. Case publish (`3001`) also starts case `task_ids` (`70107/70113/70118/70123/70125`)
   that are not in QuestMain `next_tasks`. Simply raising reputation EXP would mask missing
   side-task/case progression and is not the recommended fix.
2. **Partner Debut trial enemy behavior is not evidenced in this recording.**
   Activity `1008` was listed (state 3) but the player never entered its trial dungeon or
   fought its battles. The trial enemy lifecycle remains insufficient official evidence;
   only the activity/temp-team protocol is test-verified.
3. **Open-world patrol post-combat state is implemented incorrectly:** official pushes
   `21502` after victorious patrol battles, maintains `cd_monsters` in `21501`, returns
   `21504` with 313 clusters plus one leading empty placeholder, and does not remove killed
   clusters from `21504`; current Tinsley returns empty `21501`, no `21502`, no cooldown
   persistence, and lacks the placeholder shape.
4. **Wallborne Maze movable ball remains unverified:** board `102050` was already
   `status=3` before capture and never received an operation. No official movable-ball
   evidence was captured; this is an evidence gap, not proof that the ball should be absent.
5. **Affinity model is implemented incorrectly in multiple places:** observed affinity EXP
   resets per level (e.g. level 2 exp 380 -> gift -> level 3 exp 310), claim-all grants use
   reason/source 65, `22301` carries task gift quotas/daily invite counters, and
   assistant/invite/read/couple/memoir operations push state updates. Current Tinsley uses
   a cumulative threshold model, omits fields, and lacks several push/persistence paths.
6. **Character depth and combat scaling are incomplete:** talents (`10502-10504`),
   buff/source-6 attributes, constellation attributes (source 8), break parity and battle
   row derivation are missing or partially wired; existing attribute UI can respond to
   simple upgrades without matching late-game official values or `20909` battle rows.
7. **New business/reward surfaces exist in the capture but are not implemented**, notably
   `22600/22601` business reward for dungeon `204051`, wind roads `21206-21210`, region
   expose counts/line data, and multiple minigame/activity surfaces.

## Updated gameplay compatibility matrix

Statuses use the requested audit classification. "Evidence" refers to the recovered session
unless noted; prior status is from existing repository documentation and was not re-claimed
as real-client verification without evidence.

| System | Classification | Recovered-session evidence | Current Tinsley audit notes |
|---|---|---|---|
| Authentication/account/login | Implemented and real-client verified | Login `10001/10002`, map entry, official session connectivity | Prior in-game login verification; current session confirms protocol shape |
| Character data/progression overview | Partially implemented | Level ups, breaks, `20802/20807`, talents, new character 1509 | Prior UI updates verified; late-game attribute sources incomplete |
| Talents (`10502-10504`) | Missing | Five node upgrades at `13:21:00-13:21:42` | No handler/persistence/attributes found in audit |
| Constellation attributes | Partially implemented | `22802/22803` point 2 at `13:43:01` | Query/activation exists; `owned_attr_details` ignores source 8 |
| Buff/source 6 and break attribute parity | Implemented incorrectly | `20807` source 6 Buff MAXHP multi 1600; `20802` break checkpoints | `owned_attr_details` omits buff; break/level parity needs rework |
| Main quests / story progression | Partially implemented | Main chain 11005/11006/11007/70100 etc. | Prior verified through earlier story; later chain/task links incomplete |
| Side tasks (`task_type 2`) | Missing | 228 active at login; 341 distinct IDs; 89 action IDs absent from tables | Only 472 QuestMain rows in `data/tasks.json`; unknown action returns 1202 |
| Task accept/remove notifications (`10315`) | Implemented incorrectly | `10315` includes type 2/4 finish/removal entries | Tinsley emits new-unlock notifications only (hypothesis/confirmed code audit) |
| Case-publish task startup | Implemented incorrectly | Case 3001 publish `14:18:23`; tasks start `14:18:24` | `cases.rs`/`gateway.rs` publish does not start case `task_ids` |
| Team reputation/EXP progression | Implemented incorrectly | Side task +20; main/business +800/+1200/+150; level thresholds | `add_team_exp` arithmetic works; `sync_team_world_frames` misses side/business sources |
| Inventory and item use | Partially implemented | Bag snapshots, 181 award grants, item uses `10213` | Existing working paths; full reward/expenditure parity unverified |
| Equipment and upgrades | Partially implemented | Wear 4 sub-equipment; equipment grants `207004`/`204051` | Existing wear/lock/refine paths; enchant/decompose missing |
| Motives | Partially implemented | Equip, level 1->20, refine 1->5 with duplicates | Existing equip/level/refine; depth/attribute parity incomplete |
| Open-world exploration/maps/expose/teleports/savepoints | Partially implemented | 19 map entries, 6 subregions, 36 savepoints, 12 teleports, 194 expose requests | Prior working paths; line data/region count shapes incomplete |
| Expose line data/region counts (`20019-20025`) | Partially implemented | `20025` expose_count 1->2; line data requests | Tinsley returns empty/fallback for several of these surfaces |
| Open-world enemies/patrol lifecycle | Implemented incorrectly | `21501` `cd_monsters`; 7 `21502` kills; `21504` 313 clusters + placeholder | `patrol.rs`: empty `21501`, no `21502`, no cooldown store/expiry, `21504` shape differs |
| Monsters and battles | Partially implemented | 19 battles, result/type/play IDs, end info | Battle rows recovered but clone fallback; full semantics incomplete |
| Battle data rows and combat attribute scaling | Partially implemented | Opaque `20909` rows; `23800` character attributes; new attr families | Loads 18 rows/clone fallback; does not derive scaling; `23800` mostly echoed |
| Gacha/revelation | Partially implemented | Not exercised heavily in this session | Existing partial pull/pity gaps from prior docs |
| Achievements | Partially implemented | 21 achievement events, 3 claims | Engine works; many event types still blocked |
| Mail and rewards | Implemented and automated-test verified only | Mails 10/11 read/claim; mail 11 survey | Relog replay verified previously; claim/red-dot edge parity unconfirmed |
| Red-dot notifications | Partially implemented | Not fully exercised in capture | Many official state-driven ids still unmapped |
| Activity tasks and events | Partially implemented | 11 activity rows; activity 1002 task claim; 1003 completed | 23200-23205 works; Partner Debut trial/activity 1012 evidence-gated |
| Partner Debut activity and temp-team protocol | Implemented and automated-test verified only | Activity 1008 listed state 3; no trial entry | Protocol/temp-team tests exist; real-client retest pending |
| Partner Debut trial dungeon enemy lifecycle | Insufficient official evidence | Activity listed, zero trial battles/`20202` entry | Trial map lacks validated enemy/battle data; do not infer behavior from protocol |
| Shops and purchases | Partially implemented | 12 `10402` shop requests across shops | Item/Buff catalogs working; premium/store/some shop types incomplete |
| Acquaintances and affinity | Implemented incorrectly | 14 claims; gifts/invites/read/assistant/couple/memoir | Per-level EXP model, missing fields/counters/pushes, wrong reward reason |
| Multiplayer and social | Missing | Not in official capture | No implementation |
| Rookie guide and UI tutorials | Partially implemented | Many guide completions and newbie claims | State survives; some event types unsupported |
| Newbie progress | Partially implemented | `10850-10856` progress/claims | Many event types unsupported |
| Collections, containers and chests | Partially implemented | 155 `20102` ops, 19 cfg IDs, 5 container examples | Container/children/unlock dependencies partially wired; reward parity unverified |
| Wallborne Maze movable ball/puzzle objects | Insufficient official evidence | Board 102050 already status=3; no maze operation | No ball/puzzle client evidence; native puzzle tables unextracted |
| Other puzzle reset states (`22502-22507`) | Partially implemented | Reset states for map 267001001001; delete result 4703 | Persistence/echo works; `22506` key/type encoding needs verification |
| Coffee minigame (`23500-23509`) | Partially implemented | Full stage lifecycle at 13:45:21-13:46:02, score 864 | Official lifecycle captured; Tinsley parity not independently verified |
| Urban memory (`10810-10813`) | Partially implemented | 3 memories, state 2, compendium updates | Protocol surface captured; implementation audit incomplete |
| Evidence board/case publish and deduction | Partially implemented | Case 1003 phases; case 3001 clues/deductions/publish | Deduction/publish exists; case task_ids startup missing |
| Time/weather locks and clock sync | Implemented but unverified | `20012-20015`, locks/unlocks/slips throughout | Protocol observed; current Tinsley parity not audited in this pass |
| Wind roads (`21206-21210`) | Missing | Wind road `11112702` unlock `13:17:25` | No visible implementation; confirm fallback before marking missing |
| Generic business reward (`22600/22601`) | Missing | Dungeon 204051 reward: money/EXP/equipment `14:30:24` | No `22600` handler found |
| Housing, intel, abyss, horse track, profile, level rewards, month cards/store | Insufficient official evidence | Mostly queries or single notifications | Lifecycle not captured enough for parity judgments |
| Battle pass/blindbox/month cards premium surfaces | Insufficient official evidence | Queries only | Do not implement from queries alone |

## Detailed gap audit (focused priorities)

### G1 — Reputation EXP, side tasks and case-task unlocks (P0 progression blocker)

- **Gameplay system:** Team reputation level/EXP, side task (`task_type 2`) lifecycle,
  case publish task activation.
- **Official observed behavior:** Initial `10301` snapshot has 240 processing tasks: 12
  `task_type 1` and **228 `task_type 2`**. Side completions grant +20 team EXP. Main task
  `11005` completion at `13:03:27` grants +800 and level 18->19; `11006` completion
  `13:09:29`; `11007` `13:26:35`; `31100` `13:19:44` +200 and world level 1->2; `70100`
  `14:18:24` grants `770004x1200`; side completions at `12:47:25`, `12:54:44`,
  `12:56:00`, `13:13:22`, `13:14:01`, `14:09:10`, `14:36:33` fill intermediate EXP.
  Side unlock waves: `12:41:26` ~50 tasks after `11241124/11251125`; `12:53:41` 18 tasks
  after `11221122`; `14:37:17` 26 tasks after `11141114`. Case `3001` publish
  `14:18:23` starts `70107/70113/70118/70123/70125`; `70113` finishes immediately at
  `14:18:24.100-.260` from existing type-36 waits.
- **Current Tinsley behavior:** `progression.rs::add_team_exp` applies level/caps from
  `P_TeamLevelTable`; `sync_team_world_frames` applies only story floors (1/3/6) and
  completed QuestMain task drops. `data/tasks.json` contains 472 QuestMain rows only;
  214 distinct side task mentions / 89 distinct side action IDs observed are absent.
  Unknown action IDs are rejected (1202). `cases.rs` / `gateway.rs` `case_publish` does
  not start case `task_ids`; `70107` etc have empty `next` and are not accepted through
  `task_accept`.
- **Evidence references:** `10301` login snapshot; `10302` 670 updates across 157 task
  IDs (types 1/2/3 = 126/43/31); `10303/10304` side action/echo; `10315` accept/remove
  entries; `10712` case publish; `10117` EXP/level updates; timestamps above.
- **Relevant source:** `crates/tinsley-server/src/tasks.rs`, `progression.rs`,
  `gateway.rs` (`sync_team_world_frames`, `finalize_finished_tasks`), `cases.rs`,
  `data/tasks.json`, `data/case_catalog.json`.
- **Missing/incorrect dependencies:** side task catalog/type-2 actions; side unlock
  wave logic; `10315` type 2/4 remove notifications; case task startup on publish;
  completion EXP/reward source mapping; `770004`/business reward integration.
- **Root cause:** **Confirmed** missing side-task/case-task data and integration; **high
  confidence** that this is the current tester4 blocker class because main/side EXP and
  task unlocks are absent. Do not assume raising EXP alone is valid.
- **Priority:** P0 for tester4 progression; P1 for full side-task breadth.
- **Recommended approach:** extract/model task_type 2 rows and action handlers from
  official task tables/captures; implement completion EXP/reward rules from observed
  evidence and table config; emit `10315` removals/finishes; on case publish start case
  `task_ids` and evaluate immediate waits; add regression fixtures using the exact observed
  task IDs/timestamps.
- **Required regression tests:** side task completion +20 EXP; `11241124/11251125` unlock
  wave; `11221122` wave; `11141114` wave; case 3001 publish starts five tasks; `70113`
  immediate type-36 completion; `70100` finish/team level 23; `22600` business reward EXP.
- **Required real-client verification:** private test account at relevant level/side-task
  progression: compare team EXP/level updates with P_TeamLevelTable, verify side task
  accept/complete/remove and case 3001 publish task list in client quest UI; ensure no
  forced completion.

### G2 — Partner Debut trial dungeon enemies (P1; official evidence insufficient)

- **System:** Activity `1008` trial dungeon lifecycle (entry, temp team, enemy spawn,
  objectives, reward).
- **Official observed:** `21701` lists activity `1008` type 6, feature_lock 17, state 3
  throughout (`12:40:19` onward, latest `14:20:29`), start/end window around
  `1790395200-1799035199`. No `20202` trial entry for `310001-310008`, no trial
  `20909` battle rows (`250401501/250401009/250401008/250401003`), no activity `1008`
  task queries; only activity 1002 queried via `23200/23201`.
- **Current Tinsley:** `progression_net.rs::dungeon_enter` preloads temp team state and
  `dungeon_finish` increments counts/grants drops without battle validation; tests cover
  activity list, tasks 10601-10604, temp-team entry/exit and reward claim. Trial map
  `203001001001` has no enemy/battle data.
- **Evidence refs:** `21701` activity row; absence of `20202/20909/23200` trial records;
  map list showing `209001001001`, `240001001001`, etc.
- **Relevant source:** `progression_net.rs`, existing partner debut tests,
  map/battle data (`data/battle_attributes.json` 18 rows, sibling cloning).
- **Missing deps:** authoritative trial map enemy composition/spawn/block definitions and
  completion semantics; battle validation.
- **Root cause:** **Insufficient official evidence**; current behavior is a hypothesis-level
  gap, not a confirmed exact mechanism.
- **Priority:** P1 when evidence is obtained; do not fabricate enemy data.
- **Approach:** retain protocol; collect targeted official capture with eligible account
  entering trial; then implement enemy/battle data from capture/tables; add battle
  validation only after observed semantics.
- **Tests:** keep existing protocol tests; add replay fixture for captured trial only
  after official evidence; private test verifying trial cannot grant rewards without
  valid battle once semantics known.
- **Real-client verification:** required official trial entry capture; then private
  client retest.

### G3 — Open-world enemy patrol/post-combat lifecycle (P1)

- **Official observed:** `21501` includes packed `cd_monsters` list; first kill
  `11210308` added after battle `12:52:51-12:53:18`; later kills `11120703` (13:28:37),
  `11410401` (13:33:58), `11410705` (13:38:02), `11110304` (13:48:22), `11130316`
  (14:25:39), `11130312` (14:35:41). `21502` kill push occurs only after victorious
  `20903` (`battle_result=1`) for patrol play IDs, not for dungeon/task battles
  (`203061`, `207004`, `204051`, `7010002100`). `21504` returns same 313 clusters every
  request plus a leading empty placeholder (314 elements); killed clusters remain in
  `21504`; cooldowns persist at least 1h27m in-session; no respawn expiry observed.
  `20902` end info has `block_id/play_time/monsters/position` and anti-cheat data.
- **Current Tinsley:** `patrol.rs` returns empty `21501`, emits no `21502`, `21504`
  returns 313 rows without placeholder, no per-account cooldown/kill store or respawn
  timer; `21500` always empty. Extraction gap: monster refresh tables not present under
  `recon/tables7`; `data/patrol_monsters.json` has IDs/blocks/transforms only.
- **Relevant source:** `patrol.rs`, battle/progression gateway paths, patrol data.
- **Missing deps:** per-account kill/cooldown persistence, victory→21502 trigger,
  `21504` placeholder/shape parity, refresh/respawn timing table.
- **Root cause:** **Confirmed** implementation mismatch for `21501/21502/21504` shape;
  exact respawn expiry is **hypothesis/evidence gap**.
- **Priority:** P1.
- **Approach:** persist patrol kill state alongside battle victory; emit `21502` only for
  matching patrol play IDs/type; include placeholder row in `21504`; do not remove killed
  clusters unless official evidence proves a condition; extract refresh table for expiry.
- **Tests:** synthetic battle victory + kill push; relog persistence of `cd_monsters`;
  `21504` 314-element shape and placeholder position; negative test for dungeon/task
  battles not pushing `21502`.
- **Real-client verification:** kill specific patrol enemies, relog/re-enter map, compare
  `21501/21502/21504`, verify no respawn within recorded cooldown window and aligned
  victory rewards.

### G4 — Wallborne Maze movable ball and puzzle object spawning (P1/P2; insufficient evidence)

- **Official observed:** Board `102050` present in every `20101` from login with
  `status=3`; no `20102/20103/20104` operations, no maze child spawns, no `22504` for
  board. Container/child spawning evidence is strong for other IDs (102026, 109039,
  106072, 109034, 110101). Puzzle protocol `22502-22507` shows reset states, deletes
  returning 4703 and persistence.
- **Current Tinsley:** collection board recognized, containers/chests partially working;
  movable ball/physics not verified. Native puzzle/ball tables (`USPPuzzleSystem`,
  `c_puzzleinteractingobjecttable`, `p_puzzleinstancetable`, `c_puzzlesystemconfig`)
  not extracted.
- **Root cause:** **Insufficient official evidence**; previous automated tests passing
  while actual client lacked ball is consistent with unverified object-spawn path, but
  exact cause not proven by this capture.
- **Priority:** P1 for puzzle feature, but blocked on evidence; P2 until targeted capture.
- **Approach:** do not fabricate ball; collect official client capture of board 102050
  before completion with recorder + client log; extract puzzle tables; then implement
  object spawn/state transitions and verify in private client.
- **Tests after evidence:** replay fixture asserting board init, child/ball object spawn,
  `20102/20103` status and `22504/22505/22506` encoding; regression for reset/replay.
- **Real-client verification:** targeted official capture required; private test after
  official evidence.

### G5 — Acquaintances and affinity (P1)

- **Official observed:** `22301` roster fields include assistant_pos,
  remaining_day_gift_cnt, claimed_reward_level, total_companion_days, total_gift_count,
  red_point_info, invite_location_list, read/voice/intel/memoir/couple vectors, plus
  field 4 `task_gift_quota_list` (char `1004`) and field 5 daily invite remaining (`1`).
  Observed EXP is per-level: `1004` level 2 exp 380 at 12:41:13, gift 12:41:33 ->
  level 3 exp 310. 14 `22308/22309` trust claims from 12:40:42 to 13:44:27; `1004`
  claims at level 2 then level 3 with claim-all-unlocked behavior; reward notifications use
  reason 65. `22306` gift with `is_invite True` decrements daily gifts, increments total
  gifts, triggers `23002` story letter `31150017` and `22330` memoir type 27. Assistant
  `22304` pushes `22330` type 15 then `22303` update type 1 then `22305` changed entry.
  Invite `22333` at 12:41:19 -> `22303` exp +30 (380->410), `22334` invite count
  `1`, daily remaining `1`, `22302` info update with invite location `12100002`,
  scenario `883000`. Reads stages/intel/voice push `22302`; couple action persists
  `completed_couple_action_ids`; memoir `22329` returns real events types 15/20/27;
  `22335` rollback response is empty body.
- **Current Tinsley:** `affinity_level_for` treats exp as cumulative; omits field 4,
  hardcodes field 5=2; `22306` ignores `is_invite`, uses item count for quota, invents
  `22303 update_type 4`, misses `23002/22330`; `22304` misses pushes; `22333` echo-only;
  reads not persisted into response fields; `22329` fabricates first four roster entries;
  `22335` returns fields where official is empty; `22308` gating too strict for level 1
  claims; reward reason not 65.
- **Relevant source:** affinity handling in systems/world progression code (grep
  `affinity_level_for`, `22306`, `22308`, `22333`, `22335`); `systems_world.rs` and
  related modules.
- **Root cause:** **Confirmed** model/field mismatches from source audit; exact
  `p_affinitylevel` threshold interpretation should be rechecked before code changes.
- **Priority:** P1.
- **Approach:** switch to per-level affinity EXP with table-backed thresholds; replicate
  official response fields/counters; reason 65 grants; implement pushes/persistence for
  assistant/invite/reads/memoir/couple; empty `22335`; gift quota by request count and
  `is_invite`.
- **Tests:** replay exact claim/gift/assistant/invite sequence from 12:40:41-12:42:03 and
  13:44:27-13:45:08; persistence after relog; claim-all-level-2-then-3 check; reason 65
  notifications.
- **Real-client verification:** private test account affinity level up, gift/invite,
  assistant, read state, trust claim; relog and compare roster fields.

### G6 — Character, motive, equipment and combat scaling (P1)

- **Official observed:** level ups `10103/10104`, breaks `10105/10106`, motive equips
  `20150/20151`, level `20152/20153`, refine `20154/20155` with `20167/20166` reason 20,
  equipment `22002/22003` wear x4 and `22008` add pushes, talents `10502/10503/10504` five
  nodes, constellation `22802/22803` point 2. Attributes: `20807` char 1001 at 12:50:14
  includes source 2 Level, source 3 Motive, **source 6 Buff MAXHP multi 1600** before
  equipment; `20802` MAXHP 17,096,016 L20 -> 19,890,192 break -> 23,389,968 L30;
  sub-equipment total_add 1,764,000 -> 3,528,000 and ATK multi 800 -> 1250 -> 1410 -> 1570
  after talent nodes (13:20:05-13:21:15). `23800` reports combat attributes (char 1001
  value 19,831,378 at 12:52:52); `20909` rows are opaque keyed by attr_id with new attr
  families `30001/30003/31001-31003/32001/32003/32004/33002/33003/35001/35002/35003/
  35007/36004/36007/36008/37001/39001/42001/42002/42010/42011/42012/100011/103/75001/
  38002/78002`.
- **Current Tinsley:** no `10502/10503/10504` handlers or talent persistence; `20800`
  returns only inst ids; `owned_attr_details` computes only Level/Motive/Equipment with
  hardcoded rarity 1, ignores talents/buff source 6/constellation source 8; break parity
  uncertain; battle rows 18 rows with same/100 or same/1000 fallback and no derived
  character scaling; `23800` payload ignored except bounce/achievement hooks.
- **Relevant source:** character/motive/equipment/talent handlers in progression modules,
  `data/battle_rows*` / `tools/capture/extract_battle_rows.py`,
  `data/battle_attributes.json`.
- **Root cause:** **Confirmed** missing handlers/attribute sources; combat formula exact
  derivation is **unconfirmed/hypothesis** beyond observed attribute checkpoints.
- **Priority:** P1 (attribute/combat fidelity), talent implementation P1.
- **Approach:** implement talents/persistence/attr source 4; constellation source 8;
  buff source 6; verify break/level checkpoints; rerun `extract_battle_rows.py` on the
  recovered raw capture to recover new rows; do not invent formulas—only encode observed
  sources/fallbacks with explicit evidence labels.
- **Tests:** `20807` source-total checkpoint; `20802` L20/break/L30 and equipment/talent
  changes; talent persistence relog; battle row extraction regression; ensure unknown
  rows still fallback safely.
- **Real-client verification:** tester character at L20/30 with break/equipment/talents/
  buff; compare attribute panel and battle behavior; mark formulas only after observed
  parity.

### G7 — Case evidence board publish/task dependency (P0/P1)

- **Official observed:** Case `1003` phases 1003103->1003104->1003105; case `3001` 20
  clues, deductions 14:15:38/14:16:28/14:17:27/14:17:31, publish 14:18:23; case 3001
  task_ids `70107/70113/70118/70123/70125` start 14:18:24; `70113` immediate type-36
  completion.
- **Current Tinsley:** case publish does not start case task_ids; `70107` etc absent from
  accept flow.
- **Evidence refs:** `10712` at 14:18:23; `10302 NEW` 14:18:24 for five tasks; `10302`
  completion 14:18:24.100-.260 for 70113.
- **Root cause:** **Confirmed** missing publish→task start integration (source audit).
- **Priority:** P0 if case progression blocks main story; included in Batch A.
- **Approach/tests/verification:** same as G1 (case 3001 fixture; private client UI case
  publish -> quest list update).

### G8 — New business reward, activities and exploration surfaces (P1/P2)

- **Official observed:** `22600/22601` business reward for dungeon `204051` at
  `14:30:24` (money/team EXP/equipment); wind road `21206-21210` (`11112702` unlock
  13:17:25); region expose counts `20023-20025` (`100001001002` count 1->2); coffee
  stage `23500-23509`; urban memory `10810-10813`; lock picking queries only; activity
  list 11 rows with `1008` state 3 and no 1012.
- **Current Tinsley:** no `22600` handler found; wind roads no visible implementation;
  expose count/line surfaces empty/fallback; activities 23200-23205 partial; coffee/
  urban memory parity not audited; Partner Debut trial missing evidence; 1012 evidence-
  gated.
- **Root cause:** `22600`/wind road/task dependencies are **missing** (confirmed by
  source/visible absence where audited; confirm fallback handlers before coding);
  lifecycle of minigames/new surfaces is evidence-limited.
- **Priority:** P1 for `22600`/rewards and wind roads if they unlock progression; P2 for
  secondary minigames.
- **Approach:** implement generic business reward receipt/response from `22600/22601`
  evidence; add wind-road unlock state only from observed table/config; defer secondary
  surfaces until evidence/code audit complete.
- **Tests/verification:** private test business reward for `204051` rewards; wind-road
  unlock snapshot; targeted official capture for coffee/marathon if needed.

## Prioritized implementation backlog

| Priority | Item | Why |
|---|---|---|
| P0 | Side-task catalog/action handling, side unlock waves, case publish task startup, completion EXP/rewards | Current tester4 main-story reputation blocker; confirmed gap class |
| P0 | `10315` accept/remove finish entries and task state correctness | Prevents stuck/incorrect quest UI |
| P1 | Patrol `21501/21502/21504` semantics, cooldown persistence and refresh table extraction | Open-world enemy lifecycle implemented incorrectly |
| P1 | Affinity per-level EXP model, roster fields, claim reason 65, gift/invite/assistant/read/memoir pushes and persistence | Core social progression currently wrong |
| P1 | Talents `10502-10504`, attr source 4; constellation source 8; buff source 6; break parity; rerun battle row extractor | Character/combat scaling gap |
| P1 | `22600/22601` generic business reward | Observed dungeon reward and team EXP/equipment path missing |
| P1 | Partner Debut trial enemy lifecycle after targeted official capture | Currently blocked on evidence; do not invent |
| P1/P2 | Wallborne Maze movable ball/puzzle objects after targeted official capture | Evidence gap; native puzzle tables missing |
| P2 | Wind roads `21206-21210`, expose line/region count shapes (`20019-20025`) | Exploration parity |
| P2 | Coffee minigame, urban memory, evidence board remaining phases, lock picking lifecycle | Secondary minigames; partial evidence |
| P2 | Battle data row coverage/new attr families and `23800` combat validation | Needed for combat fidelity; requires observed formulas |
| P3 | Time/weather lock parity, remaining red-dot mappings, achievement event breadth | Non-blocking/polish once core progression works |

## Recommended next development batches

- **Batch A — Side tasks, case tasks and reputation progression (P0).** Extract/model
  task_type 2 data and action semantics; implement case publish `task_ids` start and
  immediate waits; implement observed completion EXP/reward sources; fix `10315`.
- **Batch B — Patrol and open-world lifecycle (P1).** Persist kills/cooldowns, emit
  `21502` on victorious patrol battles, match `21504` 314-entry shape/placeholder, extract
  refresh/respawn config, verify persistence.
- **Batch C — Acquaintances correctness (P1).** Per-level affinity EXP from table,
  response fields/counters, reason 65, invite/gift/assistant/read/memoir persistence and
  pushes.
- **Batch D — Character/combat depth (P1).** Talents, buff/constellation/break attributes,
  rerun battle-row extraction from recovered capture, compare checkpoint attributes.
- **Batch E — Evidence-gated features and secondary systems (P1/P2).** Obtain targeted
  official captures for Partner Debut trial and Wallborne Maze before implementation;
  then business rewards/wind roads/expose shapes/minigames in small evidence-backed
  increments. Do not start Batch 6/7 private-server infrastructure.

## Targeted real-client verification plan

1. **Reputation/side-task/case flow:** private account matching tester progress; verify
   side task finish +20 EXP, level thresholds vs `P_TeamLevelTable`, side unlock waves,
   case 3001 publish starts 70107/70113/70118/70123/70125, immediate 70113 wait, and no
   forced rewards. Re-run with captured task IDs/timestamps.
2. **Patrol lifecycle:** kill specific patrol enemies, verify `21502`, `21501 cd_monsters`,
   `21504` 314 rows/placeholder, cooldown and relog persistence; confirm dungeon/task
   battles do not push patrol kills.
3. **Affinity:** replay claim-all `1004` level 2/3, gift `is_invite`, invite, assistant,
   reads, couple action, memoir and trust claim; compare exact response fields, reason 65
   notifications, and relog state.
4. **Character/combat:** repeat `1001` L20 -> break -> L30, equipment wear, talents
   nodes 6/7/1/2/3, motive refine; compare `20802/20807` values and `20909`/`23800`
   battle observations; mark formulas only after verified parity.
5. **Partner Debut:** authorize/capture a real official trial entry with an eligible
   activity `1008` account; preserve recording; implement only from observed trial
   enemy/objective lifecycle; private retest.
6. **Wallborne Maze:** capture official board `102050` before completion with recorder
   and client log; inspect `20101/20102/20103/20104`, `22504/22505/22506`, movable object
   state; extract puzzle tables; implement and verify private client.
7. **Client compatibility:** complete schema/field diff 1.0.1.16 vs 1.0.1.21 and rerun
   `extract_battle_rows.py` over the recovered raw capture; compare table configs.

## Remaining evidence gaps

- Partner Debut trial entry/enemy composition/completion/rewards.
- Wallborne Maze movable ball and board 102050 interaction.
- Lock-picking action protocol (only queries captured).
- Respawn/cooldown expiry timing; relog persistence (no relog within capture).
- Full 1.0.1.21 table/schema diff and unknown/new field semantics (`20102 f5`, `20010 f2`).
- Exact battle attribute derivation from encrypted `20909` rows and `23800` payload.
- Complete lifecycle for secondary surfaces observed mostly as queries (housing, abyss,
  horse track, month cards, battle pass, blindbox, level rewards, store charges).

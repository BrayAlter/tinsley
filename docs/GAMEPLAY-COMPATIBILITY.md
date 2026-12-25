# Gameplay compatibility matrix

Living document. It tracks every major gameplay system, how far tinsley matches the official
service, what evidence backs that claim, and what has to happen next. Update this file
whenever a system moves to a new status or a new difference is found.

## 2026-12-25 recovered official session audit

A 2h 03m 34.189s official client `1.0.1.21` session (`20261225-203913-official`, recovered
after a recorder GUI crash) was independently reconstructed and audited. See:

- `docs/RECORDING-20261225-GAMEPLAY-RECONSTRUCTION.md` — chronological gameplay record,
  activity index, lifecycle findings and client-version observations.
- `docs/RECORDING-20261225-COMPATIBILITY-AUDIT.md` — complete classified compatibility
  matrix, detailed gap audit, prioritized backlog, next development batches and targeted
  real-client verification plan.
- `docs/RECORDING-20261225-RECOVERY.md` and `docs/RECORDER-CRASH-ANALYSIS.md` — evidence
  recovery and recorder crash root-cause report.

Highest-priority audit findings: side tasks (`task_type 2`) and case-publish `task_ids`
are missing from Tinsley task progression, explaining the reputation progression blocker
class; patrol `21501/21502/21504` lifecycle and cooldown persistence are implemented
incorrectly; affinity belongs to an implemented-incorrectly per-level EXP/field model;
talents, buff/constellation attributes and battle scaling are incomplete; Partner Debut
trial enemies and Wallborne Maze movable-ball behavior lack official evidence in this
session and require targeted captures before implementation.

## Status legend

| Status | Meaning |
| --- | --- |
| Not Investigated | No recording, decoding or code for this system yet |
| Investigating | Wiring or logic understood, implementation not finished or not verified |
| Partially Working | Some paths work and are verified in game, others are stubs or missing |
| Functionally Working | Playable end to end in game AND state survives a relog. A valid reply alone does not earn this status |
| Broken | Implemented but fails in normal play |
| Blocked | Needs data, a capture or another system before it can move |

## Evidence sources used in this document

- Recordings (`data/logs/mitm-*.log`, gitignored; preserved per-session archives under
  `data/logs/session-*/`): `mitm-1797912105-1.log` (prologue),
  `mitm-1797929621-1.log` (fresh account through the return quest), `mitm-1797940676-1.log`
  (official Mind Palace entry, investigation completion, city return and later story),
  `mitm-1798043742-1.log` (tester2), `mitm-1798084526-1.log` / `mitm-1798085953-2.log` (tester3).
  Per-recording index, official Mind Palace offsets and timeline regeneration commands:
  `docs/OFFICIAL-RECORDINGS.md` (`captures/mitm-1797940676-1.timeline.txt` / `.json` are generated locally).
- Replay conformance: `tinsley-tools replay` against a local gate plus
  `tools/capture/compare_replay.py`. Latest reports: `data/replay_report5.json`,
  `data/replay_report6.json` (770 requests, 989 replies from the prologue recording).
- Client tables extracted from the pak and derived JSON in `data/`.
- In-game tests reported by the player (marked "in-game verified").

## Summary

| System | Status | Short note |
| --- | --- | --- |
| Authentication and account management | Functionally Working | Login, fresh account, prologue gate flow verified in game |
| Character data and progression | Functionally Working | Real-client verified: character level upgrades update displayed attributes; detailed 20806/20807 attributes match overview and update after level/motive/equipment changes; motive leveling to 20 verified in game; ascension world-level off-by-one fixed and automated-tested (real-client retest pending); talents/constellations missing |
| Quests and missions | Partially Working | Main story real-client verified through 11002 and into 11003; Evidence Board clue placement/deduction now completes stage 1002103 and wait 1100322000 (automated, real-client pending); type-3 tutorial wait and shop-202 type-52 wait verified; cafe NPC 17010100 restored (automated, real-client pending); Mind Palace parallel task 91001, map temp team 6 and rollback implemented; authored side-task roots activate idempotently, completing `next` chains start side successors, case 3001 publish starts its authored task family (`test_side_tasks.py` PASS, real-client pending) |
| Inventory and items | Partially Working | UseType reward routing, bag separation, team exp use, item use (buff and select award) and buff sync implemented and replay-verified; inventory persistence passed tester3 |
| Equipment and upgrades | Partially Working | Motive equip/unequip/level/break/refine and main/sub equipment wear, unwear, lock and refine implemented; first-time Motive equip fixed (Identity vs MotiveType mismatch; equipment first-time wear audited); real-client leveling/refine/display verified, first-time equip retest pending; enchant/decompose missing |
| Open-world exploration | Partially Working | Maps, expose lists, savepoints, teleports, sub-regions and functional NPC positions verified in game; NPC table regenerated from live split client tables plus official 24461 transforms (1227 NPCs across 21 maps including cafe 17010100); 24462/24463 by-id query added; patrol monster 21503/21504 now serves 313 extracted clusters with exact official transforms and the official leading empty placeholder; 21501 reports packed killed-cluster `cd_monsters`; 20902 victories push 21502 and persist per-account `patrol_kills` (`test_patrol_monsters.py` PASS, real-client retest pending); 126 positionless rows remain documented; exact respawn cooldown timing remains evidence-gated |
| Monsters and battles | Partially Working | Battle rows recovered from recordings; clone fallback for unknown ids |
| Gacha and summoning | Partially Working | Revelation single/ten pulls grant characters/motives with 10206 presentation, 10217, 10721 and cost 10212; real-client pull animation/result screen verified; tutorial ownership wait auto-completes 11002; full pool/banner catalog and pity recovery incomplete |
| Achievements | Partially Working | Engine, 233 entries, claims and relog persistence verified in game (manual 20452 claim, 10217 source 16); many event types still blocked |
| Mail and rewards | Partially Working | List, claim, delete and 20612 push with persistence; full relog flow replay-verified; mail red dot 2002 state-driven |
| Red-dot notifications | Partially Working | State-driven 10741/10742/10743/10744 for mail 2002/5001, achievements 2004, level rewards 28001, active tasks 7001, activities 19001/19002, new bag items 3004 and new characters 11001; read persistence and automatic 10744 diffs; official 4002/2017/60007/2018 and other ids still unmapped |
| Activity tasks and events | Partially Working | 23200-23205 implemented; progress matches official on 5 recorded activities; claim persists; Partner Debut activity 1008 (UpCharacterTrial) listed with feature_lock 17, trial dungeon SubType 10 progress, reward claim and temp-team cleanup automated-tested; real-client retest pending; activity 1012 schedule evidence-gated |
| Shops and purchases | Partially Working | Separate authored Item (P_ShopGoodsTable) and Buff (P_ShopBuffTable) catalogs resolved by shop Type; product identity/quantity/authored price automated-tested for shops 201/202; premium charge/store missing; real-client retest pending |
| Motives (character weapons) | Partially Working | Instances, equip/unequip, level up to 20, refine, lock, decompose and attributes; real-client leveling/refine/display verified; break world-level off-by-one and first-time equip identity mismatch fixed and automated-tested (real-client retest pending) |
| Acquaintances and affinity | Partially Working | Affinity info, gifts, read stages, memoir/photo reads and trust-level reward claims; claimed_reward_level field 7 exposed; official per-level affinity EXP model (`P_AffinityLevel.Exp` is per-level requirement, EXP resets on level up) with deterministic legacy migration; 22333 invite grants +30 EXP, daily allowance and per-location counts; invite-gift pushes 23002 letter 31150017 and 22330 memoir type 27; trust reward source 65; 22336 rollback empty body; `test_affinity_trust.py` and `test_affinity_per_level.py` PASS, real-client retest pending |
| Multiplayer and social features | Not Investigated | No implementation |
| Rookie guide and UI tutorials | Partially Working | Guide state persists; official completion rewards (770002 x1) and story-step feature unlocks implemented and replay-tested; real-client tutorial 10103 check pending |
| Newbie progress (beginner stages) | Partially Working | 10850-10856 wired, state-derived events and claims replay-verified; many event types unsupported |
| Collection, chests and minigames | Partially Working | Container/chest rewards and static collections verified in game; collection protocol now covers block_list/skip_dynamic queries, minimal static 20101 rows, active-child preservation, 20104 reset/delete ordering and battle-gated 104039 unlock (automated); board 102050 is confirmed as a collection board, but real-client movable-ball/physics verification is still pending |
| Reputation (team) level | Partially Working | Team level/exp from P_TeamLevelTable; spurious map-enter 10117 removed; story floors follow finished tasks; side-task completion grants authored drop EXP (+20 via 770004) and flushes 10117 in the same reply burst; business `22600/22601` rewards remain unimplemented (no authored reward table; exact observed 204051 items documented as evidence gap); replay-tested, in-game acceptance pending |
| Teleport points and savepoints | Functionally Working | Unlocks tracked per account and sent in 10016/10017; 20010 teleport echo/persistence fixed |
| Battle data codec and rows | Partially Working | Codec works; rows extracted from recordings with extract_battle_rows.py |

## Systems in detail

### Authentication and account management

- **Status:** Functionally Working.
- **Official behaviour:** HeSDK device login (`IsAuth=True`) or account dialog; gate handshake
  with X25519 and AES-GCM framing; `10001` login answers `10002`; role login `10007`/`10008`;
  directory and manifest through the HTTP gateway.
- **Tinsley behaviour:** Serves its own manifest with `enableAuth: False`; account identified
  by `10001` field 1 and stored per account; directory answers from local paks; full protocol
  handshake implemented in `handshake.rs` and `gateway.rs`.
- **Known issues:** role id is a deterministic hash of the account name (`role_id_for`), so
  collisions with official-style 10 digit ids are possible in principle. The client UID shown
  in the HUD is not the official account UID.
- **Evidence:** multiple in-game sessions (new account from prologue to return quest, "everything
  went smooth"); replay `10001`/`10007`/`10015` exchanges match the recorded official replies.
- **Next steps:** leave as is unless a UID-dependent feature shows up; keep manifest guards in
  `tinsley-tools guard/backup`.

### Character data and progression

- **Status:** Partially Working (level up, break, break reward, attributes and roster persistence implemented and replay-verified; in-game acceptance pending; talents and constellations missing).
- **Official behaviour:** character roster `10101`/`10102`, level up `10103`/`10104`, break `10105`/`10106`, break reward `10143`/`10144`, attribute query and pushes `20801`/`20802`, growth costs from `P_CharacterConstConfig`, `P_LevelUpCostTable`, `P_LevelUpTemplateTable`, `P_BreakLimitTable`, `P_BreakTemplateTable`; motive equip `20150`/`20151`/`10114`.
- **Tinsley behaviour:** the slice replaces the stub level-up with real exp-book validation, level curve by rarity, gold deduction per level, break-tier level cap, overflow recycle items, world-level gated breakthrough, break reward claim tracking and calculated attributes (recorded level 6 MAXHP 8,798,832, ATK 621,884, DEF 607,250 match exactly). Character state lives in `prog_<account>.json`; legacy `chars_<account>.json` is migrated once. Temporary story characters still use the training-group profiles.
- **Known issues:** talents (`10500`-`10504`), constellations (`22800`-`22803`) and equipment enchant/decompose remain missing; world levels above 2 use the same generic unlock check but are not replayed end to end; break tiers check the maximum unlocked world level, which still needs official confirmation; later story temp characters still fall back to the level 1 base profile; official capture coverage for break and break reward is absent.
- **Evidence:** recorded `10103`/`10104` and `20802` level 6 values; Rust tests for attributes, level cost, team exp capping and world level 2 unlock; synthetic replay flow for level up to 6, break at 20, break reward claim, relog and migration; world breakthrough replay for task `31100` and dungeon `207004` granting world level 2 and four sub equipment items.
- **Next steps:** verify the character and breakthrough UI flow in game, then talents/constellations in a later character depth slice; record one official breakthrough session.


### Quests and missions

- **Status:** Partially Working (main story path verified in game).
- **Official behaviour:** task state per account: main story tasks (`p_taskslist_questmain`),
  step and action progress (`10303`/`10304`), task updates `10302`, task list `10301`,
  accept conditions `10315`/`10317`, side lists (daily, POI, wanted, activity tasks).
- **Tinsley behaviour:** task engine from the quest main tables with step advance, map enter
  actions, jump-to-step, battle rewind, rewards (`grant_drop`), task hooks into achievements,
  thought-map tasks (`map_task_for`) and the case-file flow.
- **Known issues:** non-main task types (daily, POI, wanted) not served; `10322` task track
  and `10015` reply details still differ slightly; some `10303` reply command sets differ from
  official in the replay diff (partly windowing noise).
- **Evidence:** in-game: prologue, detective select, naming, chapter 1, return quest `11001`
  with reward character and reputation level; tester4 real-client progression naturally through
  `11002` and into `11003`; replay: task action echo now always a valid `10304` (fixed in `3227d4b`).
- **Next steps:** align `10302` notification timing; implement side task lists; keep replay diff
  on `10303` as the regression signal.

### Evidence Board (case/clue/stage)

- **Status:** Partially Working (investigation-to-conclusion lifecycle fixed and automated-tested; real-client retest pending).
- **Official behaviour:** `10700`/`10701` case data, `10702`/`10703` clue placement, `10704`/`10705`
  receive/new clue, `10707` evidence decrypt, `10709` update, `10712`/`10713` publish, `10714`/`10715`
  reward claim, `10770`/`10771` unput, `10772`/`10773` deduce. Client marks a manually placed clue
  `on_slot`/`deduced` locally for non-multi-ending cases; Auto stages complete when every required clue
  is owned and deduced. `1002` stage `1002103` requires clues `1002201..3`; its completion satisfies
  task `11003` step `11003220` action `1100322000` (server wait type 18). Stage `1002104` is a Task stage
  completed by task `11005` action `1100500301` (server wait type 34); `1002105`/`1002106` add clues
  `1002204` and `1002205..7` leading to task `11031` wait `1103104500`.
- **Tinsley behaviour:** `CS_Case_Clue_Put` is handled as the put command itself: field 2 `on_slot`
  is not a removal flag; omitted nodes resolve to the clue's authored node. Placed clues are stored in
  `clue_on_slot`, non-multi-ending cases auto-mark them deduced in `clue_deduced`, Auto stages sync
  (`10709`) before the `10703` reply, and the reply echoes `on_slot`, `node_id`, `gain_time`, `deduced`
  and `finished_phase`. Case commands `10702`/`10712`/`10772` re-evaluate pending server waits in the same
  response burst; multi-ending cases still require the explicit deduce request; duplicate node conflicts
  and unowned/unknown clues fail atomically without mutation. `test_evidence_board.py` reproduces the exact
  tester4 stuck state (task `11003` step `11003220`, case `1002` stage `1002103`) and verifies placement,
  deduction, stage completion, same-burst task advance, persistence and conclusion stage `1002104` -> `1002105`.
- **Known issues:** real-client acceptance of the Evidence Board exit/re-interaction flow is pending. Type 17
  server waits with explicit mode 2 (8 actions in later side quests) remain an honest barrier because the
  condition is unrecovered; default ownership mode is implemented. Type 7/8/18/34/35/36 are implemented and
  tested, including conclusion-stage completion and pending Auto branches.
- **Next steps:** in the real client, re-open the Evidence Board on the existing tester4 state, place the three
  clues and confirm task `11003` advances; continue later case stages with normal play as they are reached.

### Inventory and items

- **Status:** Partially Working (reward routing, bag separation, currency updates, consumable buff use and buff sync implemented and replay-verified; in-game acceptance pending).
- **Official behaviour:** bag list `10210`/`10211` contains normal items only; item use `10213`/`10214`; bag change `10212`; award show `10217`; money updates `10404`; buffs `10600`-`10604`; UseTypes from `P_ItemTable` (currency 9, team exp 10, character 6, motive 7, equipment 13, buff 1, select award 28).
- **Tinsley behaviour:** a single reward service routes UseTypes into the multi-currency wallet, bag, roster, motive store, equipment store or the team/world level progression service. Legacy bag entries with non-bag UseTypes are migrated out once. `10213` supports AddBuffEffect (item effect table, buff definitions, mutex/refresh) and SelectAward with candidate validation, sends consumption and buff notifications and persists. `10600` returns active buffs and prunes expired timed buffs.
- **Known issues:** timed item batch expiry and some UseTypes (stamina, books, compose recipes) remain unsupported and return an explicit error; SelectAward `Param` layout and some response details still need official capture confirmation; team exp items now apply through `P_TeamLevelTable` instead of banking; SelectAward `Param` layout needs official confirmation; bag capacity rules are not modelled.
- **Evidence:** in-game earlier mail and item consumption; synthetic replay for 21206001 use, buff add/sync and relog; recorded reward drops route correctly; Rust UseType routing test.
- **Next steps:** verify item use UI in game; record one official consumable use; add remaining item use types with their own systems.


### Equipment and upgrades

- **Status:** Partially Working (motive equip/unequip/level up/break/refine/lock/decompose implemented; main/sub equipment data, wear, unwear, lock and refine implemented; in-game acceptance pending).
- **Official behaviour:** motive protocol `20150` to `20167`; equipment protocol `22000` to `22013`; growth costs from `P_Motive*`, `P_MainEquipment*`, `P_SubEquipment*` and constant config tables. `P_MotiveTable.Identity` (1..6) is the character-compatibility identity; `MotiveType` is Normal/Souvenir and is not an identity.
- **Tinsley behaviour:** persisted motive instances with durable ids, query pagination, equip/unequip with character data update, level up with exp items and duplicate motives, break with world level and materials, refine with duplicate motives, lock and decompose. Main/sub equipment instances with durable uids, page query, wear with slot replacement, unwear, lock, refine with duplicate gear or generic refine item and currency cost. Both contribute to dynamic attributes. Equipment can be granted for testing through the GM command and no natural early source exists.
- **Known issues:** equipment enchant and decompose are not implemented; the world breakthrough dungeon (`207004`) now gives the first natural sub equipment source (drop `606001`), though GM `addequip` is still useful for isolated testing; talent and constellation growth remain missing; official captures exist only for motive equip/query, not for upgrades or equipment actions. Tester4 first-time motives on characters 1008/1006 failed before the fix because the generator omitted `P_MotiveTable.Identity` and the server compared character identity against `MotiveType`; first-time wear for newly obtained characters was audited and passes (main 72205045 and sub 71201011).
- **Evidence:** recorded `20150`/`20162`/`20163`; synthetic replay flows for level up, break, refine, wear, unwear, refine, GM grant, world breakthrough dungeon reward and relog persistence; recorded `20802` values for character attributes.
- **Next steps:** verify in game, obtain short official recordings for motive upgrade/refine and one equipment session, then handle enchant/decompose and talents in a later character depth slice.


### Open-world exploration

- **Status:** Partially Working (maps, savepoints, teleports, sub-regions, functional NPC positions and static patrol-monster transforms automated-tested; real-client retest pending).
- **Official behaviour:** enter map (`10013`/`10014`), finish enter map (`10015`/`10016`),
  subregion updates (`21204`/`21205`), savepoints (`20000`/`20005`), teleport unlocks
  (`10900` event 101), expose lists (`20008`/`20009`), collection and maze minigames
  (`20102`-`20104`), NPC positions (`24461`), patrol monster cooldown `21500`/`21501`,
  patrol monster transforms `21503`/`21504` (repeated `{id, pos, rot}` fixed-point x100)
  and cooldown notify `21502`.
- **Tinsley behaviour:** map enter/finish, world map id, `expose.json` built from tables and
  the `20009` reply validated against 37/37 recorded official responses; savepoint and
  teleport storage in `world_<account>.json` now included in `10016`/`10017`; maze board
  spawn and collectible payouts; subregion update notify; NPC positions from `npcs.json`.
  `21503` parses packed or unpacked `block_list` and returns only requested blocks from
  `data/patrol_monsters.json` (313 clusters across 22 blocks: ids/BlockIDs from the extracted
  `p_patrolmonsterclustertable`, exact fixed-point pos/rot from official 21504 capture
  `mitm-1797807700-1`); `21500` returns empty `cd_monsters` for fresh accounts.
- **Known issues:** `21502` cooldown notify, killed-cluster tracking and the per-account
  official `21504` filter (fresh prologue returned 45 clusters vs later sessions 313 for the
  same blocks) are not recovered; `21205` subregion update payload is approximate; `10016`
  sometimes adds the world map id field where one official sample omitted it; exploration
  percentages not tracked; lock picking minigame has no action capture yet.
- **Evidence:** replay after `3227d4b` shows `10016` matching official savepoint/task fields;
  37/37 `20009` comparison; tester4 client log has 110 `ClusterWorldTransform is missing`
  errors covering 28 static clusters, all present in the 313-cluster official response and
  now served; Rust `patrol::tests` (2) and `tools/capture/test_patrol_monsters.py` assert all
  313 exact transforms and block filtering.
- **Next steps:** retest city hostiles in the real client; capture a patrol battle kill and a
  later relog to derive cooldown and `21502` timing; decode `21205` fully from the third
  recording; add exploration tracking for `GES_Exploration` and newbie table conditions.

### Monsters and battles

- **Status:** Partially Working.
- **Official behaviour:** battle data rows (`20908`/`20909`) encrypted per `(role_id, world_id,
  attribute_id)`, clear (`20910`/`20911`), battle start/leave (`20900`/`20902`), battle verify
  report, battle log report used for achievement counters (`23800`).
- **Tinsley behaviour:** row codec with AES/XXTEA/RC4 (validated against official samples),
  `battle_attributes.json` with 18 rows after recovering 30001, 30003, 32001, 32003, 32004,
  35001, 35007, 36004, 36007, 36008, 42001 and others straight from the recordings using
  `tools/capture/extract_battle_rows.py`; clone fallback for unknown attribute ids; battle keys
  tracked for `20911` remaining count; battle row requests now all succeed in the prologue
  replay (`20909` mismatch gone in report 6).
- **Known issues:** attribute ids outside the recovered families have no row and cannot
  clone; `23800` battle segment echo still differs from official; `20900`/`20902` reply
  command sets differ; monster kill achievements (`148`) need monster ids from battle payload.
- **Evidence:** `extract_battle_rows.py` recovered 2 rows from log 2 and matched recorded
  plaintext; replay report 6 no longer lists `20909` in field differences; server log shows
  `battle rows: 18 rows loaded`.
- **Next steps:** recover every battle row present in all recordings (the tool scans all three
  logs); decode `23800` payload for monster ids and skill events; check `20900`/`20902`.

### Gacha and summoning

- **Status:** Not Investigated.
- **Official behaviour:** banner list, pull request, results with item ids and inst ids, pity
  counters; client tables `cs_gacha.proto` exist.
- **Tinsley behaviour:** no implementation; any request hits the generic fallback.
- **Known issues:** full system absent.
- **Evidence:** no gacha commands in the three recordings (player did not pull).
- **Next steps:** record a session that opens the gacha page and performs one pull; then decode
  with the proto schema and model banner config plus pity state.

### Achievements

- **Status:** Partially Working.
- **Official behaviour:** achievement state per account, progress updates, completion notify
  `20454` with `achievement_id`, `progress`, `finish_time`; rewards are manual: the award
  `10217` with `source` 16 is sent only in response to `20452`, immediately before `20453`
  (`mitm-7912105` at 470279/478373 and `mitm-7997335` at 387061/879437 show the complete
  `20454` -> query -> `20452` -> `10217` + `20453` sequence; `20454` alone never pays).
- **Tinsley behaviour:** engine from `p_achievementtable`; per-account JSON; successful `20454`
  pushes verified in recordings; hooks for task, task step, item count, item show type,
  motive rarity, collection box, teleport point, unlock feature, role/account level reconcile.
- **Known issues:** blocked subtypes: monster kills (`148`, needs `23800` decode), motive level
  and break (`51`, `50`), task tag counts (`107`, tag source table unknown), equipment, talents,
  gacha, affinity, Balatro, dungeons, wanted (`64`, `108`, `28`, `87`, `93`), case endings
  (`52`, `53`), player level (`3`, need 999 with no args).
- **Evidence:** replay `20452`/`20454` exchanges; in-game earlier achievement test after
  fixing completion pushes; group 1 wiring commits `20e65c9`, `7acc192`, `cd19aa7`, `4c60938`,
  `5fe2760`.
- **Next steps:** finish task tag source lookup; decode `23800` to unlock 148, 171, 150-152,
  162; add remaining hooks as systems land.

### Mail and rewards

- **Status:** Partially Working (claim verified in game; delete/notification/persistence verified by replay).
- **Official behaviour:** mail list `20600`/`20601` (echo `field 2 = u64::MAX`, `MailData` entries under field 3
  with id, items, times, type and localized contents), read marker `20602`/`20603`, claim one
  `20604`/`20605`, delete `20606`/`20607`, delete all read `20608`/`20609`, claim all `20610`/`20611`
  returning packed claimed ids, and `20612 SC_MAIL_ADD_DEL_NTF` (add mail data in field 1, deleted ids
  packed in field 2) pushed at session start and on changes.
- **Tinsley behaviour:** per-account `mail_<account>.json` (`claimed`, `deleted`, `delivered`, with migration
  from the old `_mails.json` file); list excludes deleted mail; single claim and claim-all add money
  (`item id 1` -> `10404` money type 1 wallet update) or items with bag changes, award show and
  achievement item hooks; the pre-registration mail unlocks character 1011; delete and delete-all-read
  push `20612` with the removed ids; `20612` is also pushed on world enter with every undelivered mail
  and the delivered set is saved, so a relog does not resend it.
- **Known issues:** mailbox contents are still the seven recorded mails in `mailbox()` rather than a
  server mail table; read state is not tracked (protocol only echoes the id, the client keeps read state);
  mail expiry is not enforced (fixed far-future expire time); reward reason is approximated.
- **Evidence:** replay report 8 keeps `20600`/`20610` out of the field diff list; crafted replay tests:
  `20612` push at `10015` lists all 7 mail ids, `20604` mail 7 returns money update `type 1 amount 1000`
  and award show, `20606` mail 6 pushes `del_mail_ids [6]` and `20601` then lists `[1,2,3,4,5,7]`,
  a second replay on the same account lists `[1,2,3,4,5,7]` and does not resend `20612`.
- **Next steps:** in-game check of delete and single-mail claim; later drive mail from a real mail table
  and emit `20612` on reward events.

### Activity tasks and events

- **Status:** Partially Working (core data path, claims, persistence and Partner Debut activity 1008 replay-verified; real-client acceptance pending).
- **Official behaviour:** `CS_Task_Activity_Data_Req 23200 {activity_id}` answers `23201` with the
  activity id and `TaskActivityData {activity_task_id, progress, is_finished, has_claimed}`; reward
  claim `23202`/`23203` returns the reward items; claim all `23204`/`23205` returns claimed task ids;
  periodic reset notify `23206`. Task conditions use the same GlobalEventSub event model as
  achievements (from `p_activitytasktable` field 5 subtype, field 6 need, field 7 args, field 8
  rewards). Activity list `21700`/`21701` carries `feature_lock` field 17; state 4 is COMPLETED
  once all activity tasks are finished and claimed. Partner Debut is UpCharacterTrial activity
  `1008` (Cinderella, Type 6, ClientSystemType 318, SortID 85, FeatureLock 17; official row
  start 1790395200 / end 1799035199) and `1012` (Red Rose, same UI; no official 21701 schedule captured).
- **Tinsley behaviour:** `data/activity_tasks.json` generated by `tools/capture/gen_activity_tasks.py`
  from `p_activitytasktable` and `p_activitytaskgrouptable`; `23200`/`23202`/`23204` live in
  `systems_extras.rs` on the current gameplay tables with per-account task state (progress, finished,
  claimed); progress is derived from current server state for RoleLvUp (1), WorldLv (2), PlayerLv (3),
  Task (4), TaskStep (5), TeleportPoint (27), UnlockSubRegionTeleportPoint (42), item count (67), item
  show type (166), login days (138) and GES_DungeonCount (10, persisted
  `dungeon.finish_counts[dungeon_id]`). `data/activity_list.json` and `gen_activity_list.py` include
  the observed official 1008 row with `feature_lock` 17 and encode field 17 in `21701`. `20202` trial
  dungeon entry preloads the authored `TmpTeamID` members as a persistent map temp-team source (23302),
  map entry of `203001001001` preserves it, `20204` finish increments dungeon count, `23202` claims
  authored rewards once, and leaving for another map expires the source with 23303 so 23300/23301 is empty.
- **Known issues:** activity 1012 schedule is not guessed (no official 21701 row); event subtypes
  outside the supported set report 0 progress (for example affinity 70/72, wanted/poster 28, hunt 64,
  Balatro 94, coffee 106, task tag 107, intel center 65, abyss 144, daily mission active point 145,
  stamina cost 22); task order in `23201` is table order while official used a different order on
  activity 1002 (values identical); reset notify `23206` not sent; SystemJump table 10410-10417
  is not extracted (client resolves JumpSys directly; dungeon ids match task Args 310001-310008).
- **Evidence:** replay report 8 no longer lists `23201`; activities 1003, 1011, 1031, 1010 and 1022
  match official 23201 field for field; official 21701 in `mitm-1797807599-1`/`mitm-1797807700-1`
  contains 1008 with feature_lock 17, state 4 for the completed account; new Rust test
  `up_character_trial_1008_activity_exposes_feature_lock_and_dungeon_count` and protocol test
  `tools/capture/test_partner_debut.py` cover list, unlock, 4 tasks, trial entry, map entry,
  finish progress, reward claim (770002=20, 14300002=3), duplicate rejection, persistence, temp-team
  23302/23303 cleanup and empty 23301.
- **Next steps:** verify Partner Debut in the real client (activity card, trial list, jump into
  dungeon 310001, settlement and reward claim); capture an official 1012 schedule row before listing
  Red Rose; add remaining event subtypes and `23206`.

### Affinity

- **Status:** Partially Working (trust-level reward claiming fixed and isolated-server tested; real-client retest pending).
- **Official behaviour:** `22300`/`22301 SC_Res_Affinity_Info {result, affinity_list, total_remaining_day_gift_cnt,
  task_gift_quota_list, daily_invite_remaining_cnt}`; first recorded response is an empty affinity
  list with field 3 = 12 and field 5 = 2; after affinity activity the list carries `AffinityInfo`
  per character (`char_uid`, level, exp, claimed_reward_level field 7, assistant_pos, gift counters, companion days, memoir
  photos, red point info, invite locations). `22328`/`22329` returns memoir event completion entries.
  Gift, invite, assistant, memoir reading, couple actions and date tasks have their own commands
  (`22302`-`22326`).
- **Tinsley behaviour:** `22300`/`22301` per-character affinity info, gifts, read stages, assistant position,
  memoir/photo reads and trust-level reward claiming. `22308`/`22309` claims all newly unlocked
  `p_affinitylevel` rows (`claimed < Level <= current level`) exactly once, grants items, persists the
  high-water mark in `read_stage["reward_<cid>"]`, serializes it as `AffinityInfo.claimed_reward_level`
  (field 7), and is idempotent on repeat. Affinity level is always derived from persisted exp using
  positive `Exp` thresholds only (zero-exp sentinel excluded). Claim state is separated from the
  red-point read stage key.
- **Known issues:** no official capture contains a `22308`/`22309` claim exchange; claim-all-unlocked
  semantics is inferred from the request shape, the high-water field and the existing accumulation logic.
  Memoir/read/couple stages are implemented from tables and not yet exercised in real-client acceptance.
- **Evidence:** session 2 decodes at 684962 (empty affinity list, field 3 = 12, field 5 = 2) and
  832950 (one affinity entry with level 1, assistant_pos 3, companion days 1, red point info with one read
  stage); prologue captures show `claimed_reward_level=1` at level 1 and `=2` at level 2. Tester4 capture
  `mitm-1798130571-1` showed repeated `22308` requests returning no items/info without field 7; Rust affinity
  tests (7) and `tools/capture/test_affinity_trust.py` cover eligible, ineligible, repeated, multiple milestones,
  legacy tester4 state and reconnect.
- **Next steps:** retest the Acquaintances trust reward button in the real client and record one eligible
  claim, one ineligible claim and a multi-milestone claim; continue memoir/read/couple coverage.

### Shops and purchases

- **Status:** Partially Working (table-driven item/buff catalogs, buy validation, quotas and persistence automated-tested; real-client retest pending). Premium store and charge are not implemented.
- **Official behaviour:** single goods `10400`/`10401`, multi goods `10405`/`10406`, buy `10402`/`10403`, money updates `10404`.
  `P_ShopTable.Type = 1` (Buff) shops list goods from `P_ShopBuffTable`; `Type = 2` (Item) shops list goods from
  `P_ShopGoodsTable`. The two catalogs reuse ids such as `20100001` for different products. Shop 201 is Item
  (`20100001 -> 21207007 @ 800`, `20100002 -> 21207008 @ 1600`); shop 202 is Buff
  (`20100001 -> 21207001 @ 1000`, `20200003 -> 21207012 @ 3500`). Preconditions come from
  `P_ShopGoodsPreconditionTable`.
- **Tinsley behaviour:** `data/progression.json` keeps `shop_goods` (P_ShopGoodsTable) and `shop_buff_goods`
  (P_ShopBuffTable) separate with authored item ids, quantities and prices. `goods_sorted`, `goods_for_shop`,
  `10400`/`10405` and `10402` resolve the catalog from the shop's authored `Type`; purchase quota keys are
  shop-scoped (`<shop_id>:<goods_id>`) so overlapping catalog ids never share counters. Buy validates shop
  membership, catalog membership, quantity, period quota, precondition and currency balance, deducts currency,
  grants the authored item through the progression reward service, persists quota counters and returns `10403`.
  Unsupported preconditions such as intelligence center level report unmet with current progress 0. Premium store
  `p_storetable_item` data is generated but purchase/charge remains out of scope.
- **Known issues:** the pre-fix hardcoded shop-202 reconciliation swapped buff goods and forced that single catalog
  onto shop 201 (wrong items and prices); it has been removed and the tables regenerated. Tester4's historical
  purchase items are preserved and require evidence-based reconciliation if requested (recorded transactions:
  shop 201 `20100001` granted `21207012@1000` instead of `21207007@800`, `20100002` granted `21207013@1800` instead
  of `21207008@1600`, shop 202 `20200003` granted `21207001@3500` instead of `21207012@3500`, `20100001` granted
  `21207012@1000` instead of `21207001@1000`).
- **Evidence:** recorded `10401` for shops 199, 201 and 202 (`mitm-1798130571-1`), purchase replies `10403`/`10404`/
  `10212`/`10217`, official capture shop-202 items; current client BaseTable layers 7/8 agree with the regenerated
  catalogs (`p_shopgoodstable` 364 rows, `p_shopbufftable` 15 rows). Rust tests assert product identity, quantity and
  authored price plus cross-catalog rejection; `tools/capture/test_shop_motive.py` and `test_server_waits.py` cover
  the protocol flows and prices.
- **Next steps:** purchase one item from Item and Buff shops in the real client to verify displayed product matches
  the granted item; decide tester4 transaction reconciliation only after reviewing the exact recorded evidence.

### Multiplayer and social features

- **Status:** Not Investigated.
- **Official behaviour:** friends, profiles, messages, visit/team codes (commands exist in
  protos).
- **Tinsley behaviour:** none; generic fallback replies.
- **Known issues:** out of scope for a private single-player server until the rest works.
- **Evidence:** none in recordings.
- **Next steps:** leave for later; return a clean "not available" only if the client needs a
  reply to avoid hanging.

### Rookie guide and UI tutorials

- **Status:** Partially Working (guide state and observed completion rewards persist; feature unlocks follow story steps; real-client tutorial 10103 acceptance pending).
- **Official behaviour:** client requests guide infos `22404`/`22405`; client reports step
  start/complete and event modify (`22400`/`22402`/`22408`); completion list includes guide ids such
  as `10103` (TeamGuide_Step1 chain), `20039`, `40008`, `40019`.
- **Tinsley behaviour:** guide store per account `guide_<account>.json`, answers `22404` with full
  infos, stores completions and event indices, answers step start `22400`.
- **Known issues:** the team guide `10103` was not observed starting in PS before the unlock fix; the server now pushes feature `4` at step `11001001` (with Lorin 10107) and feature `44` at step `1100106`, which matches the official 10913 sequence. Observed official guide completions award `770002` x1 (`10217` source 34) once per guide. Real-client verification of guide `10103` is still pending.
- **Evidence:** capture `22405` decode; PS log shows guide completions `1002`, `1006`, `1008`, `1016`;
  replay before `ded92e0` showed empty `22405`.
- **Next steps:** verify in game whether the team guide appears now that both guide info and newbie
  data exist; if not, trace the client trigger for guide 10103.

### Newbie progress (beginner stages)

- **Status:** Partially Working (endpoints, state derivation, claims and persistence replay-verified;
  not yet checked in the game client).
- **Official behaviour:** `10850` returns `10851` with stage states (`stage_id`, `is_unlocked`,
  `is_reward`) and newbie states (`newbie_id`, `progress`, `is_finish`, `is_reward`); `10852`
  notifies progress changes (the only recorded push is newbie 505, an exploration event); stage
  reward claim `10853`/`10854`; newbie reward claim `10855`/`10856`.
- **Tinsley behaviour:** `data/newbie.json` generated by `tools/capture/gen_newbie.py` from
  `p_newbietable` and `p_newbiestagetable` (8 stages, 52 newbie rows; each row is a GlobalEventSub
  condition: field 5 subtype, field 6 need, field 7 args, field 4 rewards, field 2 stage). State in
  `newbie_<account>.json`. `10850` reconciles from live state and returns full data; `10855` grants
  finished newbie rewards; `10853` grants stage rewards once the stage is unlocked and all its newbie
  rows are finished; stages unlock sequentially (stage 1 always, stage N when stage N-1 is complete).
  `10852` pushes progress and stage changes on world enter, on task actions and on teleport unlock.
  Login days tracked in `events_<account>.json` for subtype 138.
- **Known issues:** 20 of the 25 event subtypes used by newbie rows are not derivable yet, including
  the recorded 505 exploration event (subtype 38) and progression 9/23/29/31/35/37/40/44/52/56/64/65/68/81/94/106/129/158/160;
  stage unlock rule is inferred (no official 10851 capture to confirm); no in-game UI check yet.
- **Evidence:** fresh replay: `10015` pushes `10852` with stage 1 unlocked; crafted replay: `10900`
  teleport unlock `11112401` pushes `10852` with newbie 102 `progress 1 is_finish`, `10850` then
  returns newbie 102 finished, `10855` claims it and returns bag change (770004 x800, 41030001 x3)
  and award show, the next `10850` shows `is_reward`, and a relog replay on the same account still
  shows newbie 102 finished and claimed.
- **Next steps:** map the remaining subtypes to server state as systems land (exploration for 505 and
  38, collect item type 25, affinity 70/72, etc.); confirm stage unlock behaviour in game.

### Collection, chests and minigames

- **Status:** Partially Working (20100-20104 container/child/chest rewards and persistence implemented and replay-tested; lock pick still not implemented; in-game acceptance pending).
- **Official behaviour:** `20102`-`20104` operate/data notify for world objects and maze
  boards; rewards via drops and `10217`; block ids map to subregion boxes.
- **Tinsley behaviour:** `collection.json` built from `p_collectiontable`,
  `p_worldcollectobjtable`, `p_collectiondroptable`, `c_worldcollectclientdata` (431 rows,
  3531 block ids, 72 motives). Containers (templates 200/201/301) spawn four weighted children
  from their collection drop group around the container; children and regular chests pay from
  `p_droptable_system`; state persists in `collect_<account>.json` and `20101` restores it.
  Completed status follows `p_collectiontable` AutoDestroy: templates 200/201/202 (and children
  `110xx`/`120xx`/`130xx`) complete directly as DESTROYED 3, while persistent template 301 stays
  at COLLECTED 2. Both completed states reject duplicate rewards.
  Full collection items now always carry `rotation#7` (an empty submessage when zero); official
  `20101`/`20103`/`20104` always include it. Tester3 crashed in
  `lt_BW_CO_Instance.lua:229` on `SpawnDirection` because the field was absent, so dynamic
  children (Wallbourne Maze balls) never spawned. The field is now emitted for every full item.
- **Maze / static puzzle persistence:** the playable maze/puzzle engine runs in the client
  (`s_Common_PuzzleManager`: Blueprint physics conditions, `SetPuzzlePersistState` calls
  `InteractStateData` with type Puzzle=0 and `inst_id = PuzzleInstanceUID / 100`). The server
  side is the `22502`-`22507` interact-state table, confirmed by official recordings returning
  type 0 states `11211001` and `11421104` with state `1` (Finish) in `22503`. Tinsley now persists
  every accepted `22504` update in `interact_<account>.json`, echoes `22505`, replays saved states
  in `22503` after relog, and deletes records on `22506` (`22507` result 4703). Reset-point
  interact state (type 1) shares the same store. Puzzle activation/conditions are client asset
  data; quest progress from finishing a puzzle still arrives as normal `10303` task actions.
- **Known issues:** lock pick minigame still needs a recording where it is played; container
  child offsets are generated along the board yaw and scatter distance rather than exact
  board-specific trails. Wallborne Maze physics ball: latest tester4 capture contains no maze
  visit (no `20102`/`20104` for `102050`, no `22504` puzzle update, no `LittleGameOrb` log),
  so the post-fix ball cannot be confirmed. The board remains interactable (`20102 102050`
  spawns children and `20103`), static collection object `102050` is built client-side from
  `p_collectiontable` (template 201, UUID 5002), and the client puzzle/ball creation lives in
  native assets/config (`USPPuzzleSystem`, `c_puzzleinteractingobjecttable`,
  `p_puzzleinstancetable`, `c_puzzlesystemconfig`, not yet extracted). Persisted-Finish puzzle
  state is ruled out. A targeted real-client board visit with `SilverPalace.log` and capture is
  required before changing reset/state behavior.
- **Evidence:** third recording maze sequence (`424603` create, `427299`/`427391` collects,
  `427565` reward batch); official `22503` captures with persisted puzzle state in
  `mitm-1797807599-1`/`mitm-1797807700-1`; user confirmed maze works in game.
- **Next steps:** record chest opening and lock pick; add those paths.

### Reputation (team) level

- **Status:** Partially Working (spurious map-enter 10117 fixed, story checkpoints now tied to finished tasks, system drop table restored; replay-tested, real-client acceptance pending).
- **Official behaviour:** `10117` pushes team level and exp, derived from story progress,
  separate from character level.
- **Tinsley behaviour:** `account_level`/`account_exp` derived from task state, `10117` sent on
  world entry and when it changes.
- **Known issues:** level thresholds beyond the recorded ones are approximations. `10016` no
  longer emits an unconditional `10117`; the server only pushes when the snapshot changes.
- **Evidence:** in-game: reputation reached level 6 with the return quest; captures show
  `10117` at level 6 with exp 100 -> 140.
- **Next steps:** confirm later thresholds from a later chapter recording.

### Teleport points and savepoints

- **Status:** Functionally Working (data flow verified; UI check pending).
- **Official behaviour:** teleport unlock reported by client in `10900` event 101 with ASCII
  point ids; savepoint unlock `20000`; sync `20005`; both lists returned in `10016` fields 5,
  7, 11 for the savepoint and teleport menus.
- **Tinsley behaviour:** stores savepoints and teleport ids in `world_<account>.json` and sends
  them in `10016`/`10017`; `20010` now answers `20011` with the teleport id and persists it
  (previously missing, causing 107 client retries); also feeds newbie/achievement events.
- **Known issues:** need an in-game check that the teleport list survives relog and shows every
  unlocked point.
- **Evidence:** replay report 6 shows `10016` savepoint/task fields present like official;
  official `10016` decode confirms `unlocked_savepoints` and `unlocked_teleport_id_list` usage
  in `s_CSM_LP_SavePoint.lua` and `s_CSM_LP_TeleportPoint.lua`.
- **Next steps:** player relog test.

### Battle data codec and rows

- **Status:** Partially Working.
- **Official behaviour:** encrypted rows per `(role_id, world_id, attribute_id)` in `20909`.
- **Tinsley behaviour:** codec implemented both directions; `extract_battle_rows.py` recovers
  rows from recorded official responses; 18 rows currently loaded from
  `data/battle_attributes.json`.
- **Known issues:** rows only for attribute ids seen in recordings; `clone_row_for` covers
  same-family fallbacks but not new families; tester4 observed `20909` rows `attr_id=36004`/`42001`
  whose payloads are opaque encrypted `P_SyncBattleDataSystem` rows and any progression/character
  attribute scaling rule into those rows is still unrecovered (`C_FixedAttributeTable` and growth
  conversion data missing). No fabricated scaling is applied; the server serves recovered rows and
  sibling clones so battles start.
- **Evidence:** recovered row 30001 (MAXHP 279, ATK 33) and 30003 (MAXHP 465) directly from
  `mitm-1797929621-1.log`; replay report 6 without `20909` mismatch; official capture
  `mitm-1797997335-1` holds 60 `20908`/`20909` exchanges for formula recovery.
- **Next steps:** decode official `20909` rows against known official character/equipment stats;
  if no mapping is derivable, record one battle where the player opens character attributes on the
  same character without changing gear, then map progression into the row payload.

## Recording needs versus reconstructable work

Reconstructable from existing recordings, tables or replay tests (no player action needed):
- Battle rows (`extract_battle_rows.py`); newbie and activity task tables and state derivation;
  mail flows; savepoint/teleport lists; expose monster lists; achievement events that read state.

Needs a new official recording (or a probe run) because the current captures have no such traffic
or no completed example:
- Gacha: open the banner page and do one pull.
- Affinity: open the affinity screen, send one gift, start one invite, set an assistant.
- Chest opening and lock pick minigame (the earlier recording only had the maze board and a static
  lock pick info reply).
- Side task types: daily tasks, POI tasks and wanted poster.
- Shops and charge: open shop 198 or 102 and buy one item with gold; later open the premium store and month card page.
- Item use: use one consumable from the bag (for example 21206001) and let the buff appear.
- Character break at level 20 and break reward claim.
- Motive level up, break and refine once with a duplicate.
- Equipment screen: open equipment data, wear one item, refine once, unwear it.
- Events and battle buffs: a session where outside-world buffs are active (`10601` non-empty).
- Newbie exploration event (newbie 505, subtype 38) if exploration percentages are wanted before
  the map exploration system is modelled.

## Progression and Economy slice status

Detailed plan, data pipeline, GM commands and the full in-game test checklist are in
`docs/PROGRESSION-SLICE.md`. The implementation lives on branch
`feature/progression-economy-slice` and is not merged to `main` until the player accepts the
in-game flow.

Verified by tests or synthetic gate replays so far:
- UseType reward routing into currency, bag, roster, motive, equipment and pending team exp.
- Legacy save migration once without duplicating currency; roster, state and bag persistence.
- Character level up matching the recorded level 6 / exp 1000 / gold 2160 case and exact
  recorded level 6 attribute values; break, break reward claim and level cap.
- Shop goods lists and purchases with balance deduction, period quotas and relog persistence.
- Consumable use (21206001 buff), buff sync and persistence.
- Motive creation, equip, level up, break, refine, query and attribute effects.
- Equipment creation (GM), wear, unwear, refine with duplicate gear and attribute effects.

Not yet verified in the game client (status remains Partially Working):
- Character screen level up, break and break reward UI flow.
- Shop buy UI flow and goods list rendering for shops 198/102/199/302.
- Bag item use UI, buff display and relog buff sync.
- Motive screen equip/level/break/refine UI and equipment screen wear/refine UI.
- No-account-reset check on an existing player save during real login.

Honest limitations at this point:
- Team exp from 770004 is banked in `pending_team_exp`; team level remains story-derived until the recorded 10117 mismatch with `P_TeamLevelTable` is reconciled. No gameplay gate uses pending exp.
- World level stays 1 in normal play, so break tier 1 is blocked by world level 2 until world level progression is implemented. GM `setworld` is available for isolated testing.
- Talents, constellations, equipment enchant/decompose, compose, premium store/charge and gacha remain later slices.
- SelectAward `Param` layout and several response shapes (shop buy, break, motive upgrade, equipment) are derived from protos and Lua and still need one short official capture each.

## Branch state

- `main` contains the replay tooling and the hybrid research note (`996b70b`, `216eabb`
  merged fast-forward), plus the parity fixes in `3227d4b` and this document.
- `experiment/hybrid-official` points at the same tooling commits and holds no unmerged code.
  The hybrid runtime idea stays documented in `docs/EXPERIMENT-HYBRID.md` as a future option;
  it is not used at runtime.
- The recorder (`mitm.rs`), its log format and the guard/backup flows are unchanged.

## Official gameplay systems phase (2026-12-23)

Branch `feature/official-gameplay-systems` turns the 2026-12-23 official recording and the
extracted client tables into playable systems. Status words below follow the requested
scale: Not implemented, Under investigation, Implemented, Automatically tested,
In-game verified, Naturally playable. A system is listed at the highest state it has
actually reached; packet replies alone do not promote a system.

| System | Highest status | What is confirmed by evidence | Limits / what is inferred |
| --- | --- | --- | --- |
| Level reward persistence and claim safety | Automatically tested | Client `P_PlayerLevelRewardTable` nodes; claim state persisted as `claimed_levels`; selftest verifies state 3 and duplicate safety | In-game UI acceptance pending |
| Sign-in and cumulative sign gifts | Automatically tested | Activity tables drive day rewards and character unlock; duplicate claim returns result 4; selftest verifies | Long multi-day schedules not played in game yet |
| Shops 201/202 authored catalogs and purchases | Automatically tested | `P_ShopTable.Type` selects `P_ShopGoodsTable` (201: `20100001->21207007@800`, `20100002->21207008@1600`) or `P_ShopBuffTable` (202: `20100001->21207001@1000`, `20200003->21207012@3500`); hardcoded 202 reconciliation removed; Rust + protocol tests assert item identity, quantity and price and cross-catalog rejection | Real-client purchase retest pending; tester4 historical transactions preserved for evidence-based reconciliation |
| Gacha pools, pulls, pity and duplicates | Automatically tested | Seven pools from `p_gachatable`; costs, currencies, limits and item lists from tables; pull and state persistence verified by selftest | Probabilities, SSR/SR pity and featured rules have no table source; `data/gacha_rules.json` is an explicit local policy |
| Activities, daily missions, activity tasks | Automatically tested | Nine activities from client tables; daily claim and activity list verified by selftest | Some activity task progress types still state-derived only |
| Premium store, charge catalog, month card | Automatically tested | Store/charge/gift tables; purchases deduct listed currency; charge catalog entries granted by local policy | No payment processing by design; month-card event schedule is local policy |
| Housing, upgrade, targets and income | Automatically tested | `p_housetable` states, level/global effect tables; buy, upgrade, target group advance verified by selftest | Dispatch/butler refinements still partial |
| Affinity, gifts and assistants | Automatically tested | `p_affinity*` tables; gift consumption, daily count, exp and assistant position verified by selftest; trust reward claim-all-unlocked once, `claimed_reward_level` field 7, positive-Exp level thresholds and reconnect covered by 7 Rust tests + `test_affinity_trust.py` | Memoir/read/couple stages implemented from tables, not yet in selftest; no official `22308`/`22309` claim capture |
| Constellation activation | Automatically tested | Item family `11801xxx` (character id minus 1000) consumed, points persisted, attribute notification sent; selftest verifies activation | Affix/blackboard values follow extracted tables; long-term stat scaling not yet in-game verified |
| World skill tree | Automatically tested | Node table, node level table, item cost; upgrade and node level persistence verified by selftest | Higher node prerequisites still need table detail review |
| Intel center progression | Automatically tested | Config/level tables, coin earning and upgrades persisted; selftest verifies level 2 after upgrade | Full idle-income model is inferred from table fields |
| Letters, blind box, exchange, case file | Implemented | Commands `23000/23003/23005`, `24480/24482`, `22500`, `10700/10702/10717` decode with expected state changes in synthetic replay | Not covered by selftest assertions yet; case endings and all blind box series remain open |
| Profile edits and display state | Automatically tested | Head icon, introduction and profile query persisted; selftest verifies after edits | Display character slot edits and friends settings still partial |
| Dungeon state, temp characters, finish and group data | Automatically tested | `20202` pushes `23302` temporary characters from `p_tmpteamtable`/`p_tmpcharactertable`; `20207 -> 20210`, `20208 -> 20209`, `20204 -> 20205`, `20212 -> 20213`, `20703 -> 20704` group state verified | `p_repeatabledungeonsgrouptable` is still missing; group unlock states beyond recorded groups need confirmation |
| Task action validation and tracking | Implemented | Invalid action returns 1202, past-step action returns 1203, accepted side tasks still progress normally; tracking persisted | Fresh-account replay of a late-game recording naturally rejects late actions; real in-game validation pending |
| Map entry synchronization | Implemented | `SC_Fin_Enter_Map` now fills level/exp, money and name code from persisted state | Full subregion/exploration snapshot still partial |
| NPC position query | Implemented | `24460 -> 24461` now parses packed map ids and returns positions/rotations for requested maps from `npcs.json`; selftest verifies non-empty results | Live capture NPC ids differ from the current generated list and need confirmation against client map config |
| Full achievement list and claim validation | Automatically tested | Full `p_achievementtable` data (233 live-equivalent entries: visible plus progressed hidden entries), 21 groups, persisted progress/finish times, validated claims with table rewards; selftest and unit tests pass | Group reward tables and remaining condition hooks still being reviewed |

Automated verification: `tools/capture/test_gameplay_systems.py` drives a synthetic
`tinsley-tools replay` session against a local gate and asserts state and response behaviour
for level rewards, sign-in duplicate safety, profile edits, gacha pulls and persisted counters,
shops, housing, affinity, constellation, world tree, intel and the dungeon loop. Rust unit
tests cover the table value helpers.

Additional recording requirements / unresolved mechanics:
- Official gacha probability weights, pity counters and featured guarantee rules.
- Dungeon repeatable group table (`p_repeatabledungeonsgrouptable`) and unlock conditions for
  groups never reached in the recording.
- NPC position id parity with live map config and dynamic mail sources.
- Group reward tables and remaining state-derived achievement condition classes.
- Housing dispatch rewards, butler skills and time-based income after elapsed play.
- Case endings, all blind box series, exchange catalog edge cases and exploration queries not
  yet exercised.
- Map entry snapshots beyond level/money/name code.

## Integrated gameplay analysis: tester2 recording and player report (2026-12-24)

Evidence used for this pass:

- Bidirectional recorder session `tester2`: `data/logs/mitm-1798043742-1.log` (archived with server, client and account snapshot under `data/logs/session-20261224-003542-tester2/`). 2819 APP frames: 1291 client requests and 1528 server frames, 128 distinct client commands.
- Archived direct-connection `tester1` session: `data/logs/session-20261223-235713-direct/` (server log, client log and account state).
- Official recordings and derived timelines in `captures/` (44-minute official session and shorter sessions).
- Client tables under `recon/` (`p_droptable*`, `p_collectiontable`, `p_collectiondroptable`, `p_worldcollectobjtable`, `p_unlock*`, `c_guidetable`) and protobuf sources under `recon/project_extract/`.

### What the tester2 recording contains

The session exercised the following activity families (commands are client requests unless noted):

| Activity | Main commands seen | Result observed in tester2 |
| --- | --- | --- |
| Login, role login, character naming, prologue maps | `10001`, `10007`, `10020`, `10101`, `10013`, `10015` | Completed; prologue already stable |
| Quests and task actions | `10300`, `10303` (139 actions), `10313`, `10320` (task tracking) | Main story advanced through 11001 to 11002 step `11002009`; the Lost in Thoughts step did not progress |
| Lost in Thoughts instance | `10013`/`10015` map `212001001001`, battle flow around `20900`/`20906`/`20908` | Entered and exited; map task `91001` never advanced from its first map-enter step |
| Rookie guides and unlock notifications | `22402` (13 guide completions), `22404`, `22408`, `10910`, `10914` | Guides completed, no source-34 tutorial rewards; feature unlock was a fixed chapter burst instead of story-step driven |
| Reputation | `10117` server pushes from map enter | Repeated before/after values at unrelated times on map entry |
| Achievements | `20450`, `20454` server pushes | Same completed achievements pushed again on every map enter; claims not tested by the player |
| Collection / chests / maze boards | `20100` (5), `20102` (3 fixed-drop collectibles `1104045`-`1104047`) | Fixed-drop collectibles paid `41030001`; containers (templates 200/201/301) and maze boards were not playable from the earlier implementation |
| Savepoints and teleports | `20000` (16), `20005` (14), `20010` (107 retries), `20027` (10) | `20010` had no handler: empty `20011` made the client retry 107 times in 4.3 s and the teleport was not persisted |
| World / NPC / exploration | `24460` (87), `20008`, `20019`, `20023`, `21200`, `22502`-`22506` | Mostly basic queries; interaction states were empty |
| Inventory / characters / equipment / motives | `10210`, `10101`-`10145`, `20162`, `22000`, `22800`, `23970` | Queries returned saved state |
| Shops, mail, profile, activities, social | `10400`/`10405`, `20600`-`20610`, `23900`-`23932`, `21700`, `23200`, `24032`/`24034`, `22520` | Queries worked; `24035` had a malformed submessage and caused client Lua decode errors at every map enter |
| Combat | `20900`, `20906`, `20908`, `20910`, `23800` (78 battle log reports) | Battle rounds ran; no new codec issue observed |
| Notices and polls | `22520` (369 five-second polls), `22518`, `24520` | Newspaper polling every 5 s; no failure tied to it, not investigated further |

### Player-reported issues: root causes and fixes

| Issue | Confirmed root cause | Fix | Highest status |
| --- | --- | --- | --- |
| 1. Incorrect reputation notification timing | `10016` always emitted a `10117` with equal before/after snapshots; `story_floor`/`account_level` also hit level 3 at `step_idx >= 66` or whenever task 11001 was active instead of when task 10001 finished | Removed the unconditional `10117`; `10117` is now only sent when the derived snapshot actually changes; floors/account levels only follow finished story checkpoints; `data/drops.json` regenerated with system drop precedence | Automatically tested |
| 2. Missing Lorin tutorial and delayed Partners menu | Feature unlock was a fixed `CHAPTER_ONE_FEATURES` burst at task 11001 start (missing features `4` and `44`), and tutorial completion rewards were not implemented; drops extraction let `p_droptable` overwrite `p_droptable_system` | Server now evaluates the real `p_unlock*` tables on every task/map change and pushes `10912`/`10913` only for newly satisfied conditions/features. Official evidence shows feature `4` unlocks at step `11001001` (with Lorin newcomer `10107`), and feature `44` unlocks at step `1100106`. Guide completions observed in official recordings now award item `770002` x1 through `10217` source `34`; rewarded guides are persisted per account to prevent duplicates | Automatically tested; real-client tutorial `10103` verification pending |
| 3. The Case, Lost in Thoughts, quest not progressing, city black screen | `10017` was almost empty (no savepoint, teleport, born position or unlocked lists), causing spawn at `(0,0,0)` and unloaded city; map task `91001` first step (`server_target_type 4`, map 212) was never auto-completed, so action `1100200900` waited forever; `24035` response was a bare varint instead of a `FriendSettingData` submessage (3 Lua errors at map enter); leaving early left the main task stuck | `10017` now carries current savepoint, born position type, packed unlocked savepoints and teleports; instance maps use born type `2` (map default), main-world returns use born type `0` with the saved savepoint. Map tasks auto-complete their map-enter step on activation, close exit/return steps when leaving, and complete main `server_target_type 20` actions when the map task finishes. Early abandonment rewinds the main task to the previous map-entry step; login also repairs an existing stuck map-wait step (supports preserving tester2 as-is). Friend setting response fixed | Automatically tested; real-client city return verification pending |
| 4. Maze minigame not playable | Only template `201` boards were hardcoded as maze boards; spawn ids, positions and rewards were synthetic; nothing persisted; templates `200`/`301` containers fell through as empty objects | Generic collection container runtime from `p_collectiontable`/`p_collectiondroptable`/`p_worldcollectobjtable`: templates `200`/`201`/`301` spawn four weighted children from their drop group around the container along its yaw using the table scatter distance; child configs are `110xx`/`120xx`/`130xx`; `20101` restores persisted items; `20103`/`20104` match official shapes; child `11010`/`12010`/`13010` grants drop `500004`/`500005`/`500006` once | Automatically tested; real-client maze play verification pending |
| 5. Empty chest rewards | Same collection gap as issue 4; `p_droptable` overwrite also corrupted some drops; no persistence meant opened objects could not be distinguished from unopened | Regular chests/collectibles use fixed drops from `p_droptable_system`; containers spawn children; opened objects and child collections persist in `collect_<account>.json`; duplicate operations return status 3 without paying again; exploration achievement event 43 fires on collection | Automatically tested; in-game chest opening pending |
| 6. Missing achievement and tutorial completion rewards | Achievement state was loaded once at connection start with an empty account name and never reloaded on login, so achievements were lost/empty on relog; claims had rewards but no verified end-to-end run; guide rewards missing entirely | Achievements reload per account at `10001`; claiming completed achievements grants the table reward (for example `10101 -> 770002 x5`) with `10217` source 16 and duplicate claims are rejected; tutorial rewards follow the observed official guide list rather than a blanket grant | Automatically tested |

### Additional defects found by analyzing the whole recording

| Defect | Evidence | Fix | Status |
| --- | --- | --- | --- |
| Achievement persistence broken across relog | `ach` loaded before `10001` with empty account; `ach_<account>.json` never read back | Reload `achievements::State` on login | Automatically tested |
| Teleport unlock handler missing | `20010` sent 107 times for `11112401` in 4.3 s; `20011` empty; official echoes `teleport_id` and persists unlock | Added `20010 -> 20011`; updates `world_<account>.json` teleports and newbie event sync | Automatically tested |
| Friend setting decode Lua error | Client log shows `24035 MsgData is nil` three times at map transitions; tester2 `24035` was `10 08` instead of submessage `12 02 08 08` | `systems_extras::friend_update_setting` writes `FriendSettingData` submessage | Automatically tested |
| Duplicate completed achievement popups | Every map enter re-sent all completed unclaimed `20454` notifications | Removed the replay loop; completion notifications only fire on transition | Automatically tested |
| Map task mis-detection | `map_task_for` matched exit/return actions naming the host city, re-activating task `91001` on the way out | Match only `server_target_type 4` map-enter actions for tasks `91000..91999` | Automatically tested |
| Drop table precedence | `recon/extract_drops.py` checked integer id against string keys, so `p_droptable` overwrote `p_droptable_system` (e.g. 600001 gave 2250 team exp instead of 800) | Fixed key comparison and regenerated `data/drops.json` | Verified in generated data and tests |

### tester3 real-client verification and follow-up fixes (2026-12-24)

#### Verified in game by tester3

| Mechanic | Result |
| --- | --- |
| Prologue, character appearance and boss spawning | PASS, naturally playable |
| Reputation level-up notification timing | PASS, naturally playable |
| Lorin tutorial after obtaining the character | PASS, naturally playable |
| Partners menu available before the Werewolf fight | PASS, naturally playable |
| Lorin added to team and used in combat | PASS, naturally playable |
| Tutorial completion grants Reactor Crystal | PASS, naturally playable |
| Achievement rewards claimed manually | PASS, naturally playable |
| Progression, inventory and rewards persist after relog | PASS, naturally playable |

#### Failed in tester3 and fixes applied

| Issue | Confirmed root cause | Fix implemented | Status |
| --- | --- | --- | --- |
| Missing red-dot notifications for claimable rewards | `static_redpoints()` was hardcoded `[4002,2017,60007,2018]`; `compute_redpoints` emitted unrelated ids; dynamic field encoding was not packed; 10742 stored only point ids; `10744` was never pushed | State-driven `10741`: mail 2002 when unclaimed attachments exist, achievements 2004 when completed and unclaimed, dynamic 28001 with unclaimed level business ids minus read ids; packed dynamic ids; 10742 persists `(point, business_id)` reads and returns only newly read entries; claim/delete/completion paths push 10744 add/remove updates. Hardcoded ids removed. Other official systems (19001/19002, activity tasks, sign-in, 4002/2017/60007/2018) remain unmapped rather than permanently enabled | Automatically tested; real-client retest pending |
| Mind Palace loads with no investigation objectives | Task table `11001` lists six successors (`11002,41014,91001,91003,99972,111002`); `TaskEngine::advance` started only the first and dropped the rest; the old map-task workaround was separate, unserialized in snapshots, unpersisted and tied to `10015` | When a main task finishes, the other `QUEST_MAIN` successors start as persistent `side_tasks` and are included in 10013/10015/10016/10301 snapshots and relog. Existing accounts backfill missing successors of finished main tasks at login. Actions on side tasks (e.g. `91001001..91001010`) resolve through pstate side tasks, emit 10302/10304, and completing a side task advances waiting type-20 main actions (`11002009 -> 11002027`). Leaving an instance closes side-task exit/return steps. Old map_task runtime removed | Automatically tested; real-client retest pending |
| City blackscreen after leaving Mind Palace | `10016.world_map_id` was hardcoded `101001001001` (`QuestMain_P_Free`); the client uses it to choose Leave destination, so leaving `MindPalaceFinal_P` loaded the wrong level. Official host was `100001001002` (`SP_OW_Main`, world 100) | `sc_fin_enter_map` now takes a real `world_map_id`. UDP location sync tracks the last host map/sub-region and position; instance `10016` carries the host map id (fallback `100001001001` for old saves) and return `10016`/`10017` carry the saved host position with born type 1 when it matches the destination world. Savepoint `12020003` is preserved, not replaced | Automatically tested; real-client retest pending |
| City minimap stays black after The Return / Case Files | UDP `20002` CS_LocationSync (decrypted as `[1][CS_Udp_Msg_Pkg body#2]`) was logged but ignored; `21201` always empty and no 21204/21205 were ever sent | UDP handler parses map id and Vector3 position; first visit to a configured sub-region (`region = sub/1000`, `100001001/002/004`) is persisted in `world_<account>.json`, queued as `21204` + `21205` and pushed over TCP on the next keepalive; `21200` reconstructs `21201` for discovered sub-regions grouped by region with security level 1. Instance map ids do not overwrite host context or grant discovery. Progress counters remain empty rather than fabricated | Automatically tested; real-client retest pending |
| Wallbourne Maze dynamic children/balls never spawn | Official 20101/20103/20104 full items always carry `rotation#7`; tinsley omitted it; client `lt_BW_CO_Instance.lua:229` indexed nil `SpawnDirection` and crashed in `DynamicCollectionSystem` | All full collection items (`collection_item_msg` and `sc_collection_data_ntf`) always emit field 7 (empty submessage when zero); non-zero rotation preserved | Automatically tested; real-client retest pending |
| Missing chest rewards / collection behavior in tester3 | Container/chest rewards were previously auto-tested but the real session still reported gaps; dynamic children were blocked by the rotation crash, and automatic tests did not cover real client spawning | Rotation fix above; existing state/duplicate/AutoDestroy tests remain; integrated replay covers containers and chest drops | Failed real-client verification in tester3; automated tests pass; real-client retest pending |

### Remaining implementation completed before tester4 (2026-12-24)

| Item | Implementation | Evidence / verification |
| --- | --- | --- |
| Mind Palace temporary map team 6 (`1006001`) | `MapTmpTeams` loads `data/map_teams.json` from all `p_mapdatatable` rows via `p_mapteamtable.InitTmpTeam` -> `p_tmpteamtable` (39 map rows). On `10013` entering a configured map the server sends `23302` after `10017` with the map temp character (`1006001`, gender-adaptive character), reports current team type 7 with `src=map_id`, team id `6` and the temp member in `10121`, and includes it in `23301`. On changing maps it sends `23303` after the next `10017` cleanup, clears the current team to normal and `23301` no longer lists the temp character. No hardcoded map special case; official `mitm-1797940676-1.log` `t=299946` `23303`/`10121` and `p_mapdatatable` -> `p_mapteamtable[3]` -> `p_tmpcharactertable[1006001]` | Rust test `mind_palace_map_team_resolves_official_tmp_team_6`; integrated section 4e covers enter `10013` -> `23302` -> `10121` -> `23301` -> leave `10013` -> `23303` -> normal `10121`/`23301` |
| Table-driven abandonment rollback to `11002006` | Task extractor now preserves `fail_action` and `rollback_step` (`P_TaskSteps_QuestMain` fields); `TaskEngine::rollback_on_abandon` moves the current step to its table rollback target. The first version emitted `10302` NORMAL and only handled a bare `10015` exit; tester4 proved both were wrong, see tester4 section below (now FAIL update type, real `10013 -> 10015` tracking and login repair) | Rust test `rollback_on_abandon_is_table_driven_to_11002006`; integrated sections 4b/4f assert FAIL update type, persisted steps, NPC recovery and re-entry |
| Chest reward lifecycle | Official order is `20103` full item reply first, then reward frames; container `20104` children still precede `20103`. Collection handler now routes child `20104` to pre-reply and reward frames (`10212`, `10217`, `10404`, `10117`, `10404` etc.) to post-reply. Verified full item status 3 and `rotation#7`, `10212` reason 12 bag update with items, `10217` reason 12 show type 1 popup, `10744` bag red-dot 3004 for new items, duplicate claim suppression and relog `20101` restoration | Integrated section 6 runs chest and container lifecycle on synthetic account; automated PASS |
| Red-dot systems from official evidence | Active sets now derive from state: static `2002` (unclaimed mail attachments), `2004` (completed unclaimed achievement); dynamic `28001` unclaimed levels, `7001` active main/side/accepted tasks, `19001` claimable sign-in/activity task rewards, `19002` open activities, `5001` unclaimed mail ids, `3004` newly acquired bag items, `11001` newly unlocked character instances. `10742` read persists `(point, business_id)` and removes read business ids from active state; newly acquired items/characters push `10744` add; packet loop diffs state changes to `10744` add/remove for real state transitions only. Official static leaf ids `4002/2017/60007/2018` and unmapped dynamic ids (`60002`, `60000`, `6004/6005`, etc.) are still omitted rather than hardcoded | Rust tests `active_redpoints_is_state_driven` and related; integrated section 8 verifies `10741` sets, `10742`/`10743` persistence and removal, and section 6 verifies `10744` bag add |
| Official Mind Palace recording indexed | `docs/OFFICIAL-RECORDINGS.md` records local paths, contents, key `t_ms` offsets and regeneration command; local timelines generated at `captures/mitm-1797940676-1.timeline.txt` / `.json` (gitignored with raw captures) | 1617 events, 240 commands decoded from `data/logs/mitm-1797940676-1.log` |

Astra's original read-only review had confirmed the official Mind Palace recording
`mitm-1797940676-1.log` and identified the map temporary team and table-driven rollback
requirements; both are now implemented. No additional Astra runs were used.

### tester4 real-client verification and Mind Palace root-cause fix (2026-12-24)

Tester4's full session was preserved before analysis at
`data/logs/session-20261224-1451-tester4/` (README, SHA-256 manifest, three recorder logs,
server/recorder logs, raw gate streams, client log, account-state snapshot) and indexed in
`docs/OFFICIAL-RECORDINGS.md`. Timelines were generated for all three connections. A single
read-only Astra investigation (`gpt-6.3-astra`, 373.2s, 23 API calls) independently matched the
root causes found from the raw frames; no retry or additional Astra worker was used.

#### Confirmed working in tester4

| Mechanic | Result |
| --- | --- |
| Prologue, character naming, boss encounter | PASS |
| Reputation notifications | PASS |
| Lorin tutorial, Partners, combat, Reactor Crystal reward | PASS |
| Mind Palace temporary character/team initialization | PASS |
| Returning to the city without a black screen | PASS |
| Natural minimap discovery | PASS |
| Chest and container rewards, reward popups, inventory updates | PASS |
| Red-dot notifications (implemented state-driven sets) | PASS |
| Persistence after relog | PASS |

#### Failed in tester4 and confirmed root causes

| Issue | Evidence from tester4 vs official | Root cause | Fix implemented |
| --- | --- | --- | --- |
| Investigation objectives never appear inside Mind Palace | Tester4 `1798095142-2` #1389-1390: after `10015`, `10016` carries `91001` at step `91001001`; `10301` #1426 same; client never sends `10303` for `9100100200`. Official `1797940676-1` #590-596: after `10015` five `10302` frames precede `10016`, ending with `91001001` progress 1 and `91001002`; `10016`/`10301` carry `91001002`; client reports `9100100200` at #699. Client log 06:56:31.873-31.965 prepares scenario `20027` content `20024` (`bError:0`) but never plays it; it stops at 06:56:51.376 | `gateway.rs` called `engine.on_enter_map()` only for the main `task_state`; persistent side task `91001` (action `9100100100`, server target 4, map `212001001001`) never received the server map-entry event. `10015` snapshots were encoded before any task update, and `10015` also resent an extra `10017` not present in official. Step `91001002` action `9100100200` has client target 11 / param `20027` (`PlayScenarioAndWaitingToEnd`), which starts the investigation scenario and its objectives/interactions | Added `TaskEngine::on_enter_map_side` (target 4 only; emits `10302` for the completing step with action progress 1, then `10302` for the next step). `10015` now advances active side tasks before encoding `10016`, persists side state, includes the frames before `10016`, and sends only `10016` (10013 already sent `10017`). Real-client test invokes the true `10013 -> 10015` sequence, no fabricated `10303(9100100100)` action |
| Post-exit NPC softlock after early exit | Tester4 connection 2 #1553-1557: `10013` city clears the instance state and restores the city/removes temp characters; #1563 `10015` city; #1565 `10016`, #1643 `10301`, #1717 `10319` still show `11002009`; no rollback `10302`; connection 3 #112/#185 still `11002009`. Archived `progress_tester4.json` step_idx 8 and `prog_tester4.json` side `91001` step_idx 0. Client sent no NPC action `10303`; NPC `110020101` is created by persistent row `1100203` across `11002006..11002010` but only step `11002006` registers `OnNPCStateChangeTo` action `1100200600`; step `11002009` only waits server task `91001` | `10013` set `last_map_was_instance = is_instance_map(new map)`, so the real client's `10013` city leg cleared the flag before `10015`; the exit/rollback branch was skipped. Even when it ran, `td_now` was encoded before rollback and rollback used `10302` NORMAL, which Lua only accepts for the immediate next step (backward rollback requires `FAIL=3`, causing task rebuild) | Added `pending_instance_exit` set on the `10013` instance-to-host transition. `10015` processes exit closure/rollback before encoding `10016`: side exit/return actions close normally on successful completion, or table-driven rollback applies (`91001001..` side; main `11002009 -> 11002006`), emits `10302` with `FAIL=3`, persists both states and includes the frames before `10016`. Login repair detects host-world saves waiting on an unfinished instance side task and applies the same table rollback; stale side tasks already finished in main history are pruned |
| Map-triggered main completions did not seed parallel side tasks / duplicate side successor | Tester4 connection 1 `server_ps.log` line 6030: `11001 finished (map enter)` but no parallel successors; `91001` only appeared on login #2 at line 8742. Archived `prog_tester4.json` has stale side task `11001` while main finished history also contains `11001` | `start_parallel_successors` was called for action-triggered completions and login seeding, but not for the two map-enter main completion paths; it also did not skip ids already in `main.finished` | Both `10013` and `10015` map-enter main completion paths now call `start_parallel_successors`. Successor seeding skips ids in `main.finished`; login prunes stale side tasks already finished in main history |
| Previous automated tests masked both bugs | Old integration test invented `10303(9100100100)`, asserted snapshot `91001001` before that action, and returned with `10015` alone | Test encoded the wrong expectation and bypassed the real `10013 -> 10015` client sequence | Rewrote sections 4/4b to the real sequence, assert official `10302` order before `10016`, snapshot `91001002`, FAIL=3 rollback, restored NPC interaction `1100200600 -> 11002007`, legitimate re-entry, persisted rollback, and added section 4f for login repair and stale-side pruning |

Astra also confirmed that temporary team 6 / temp character `1006001`, born type 2, savepoint
`12020003`, host `100001001002`, empty `20351`/`24461` map target responses and `22503` interact
states are identical to official and are not causes. The client preloads five future task steps
(`SMC_Common_TaskSystem.lua:31`; `s_Common_TS_TaskInfoSystem.lua:1201-1211`) but starts actions
only on the current step, explaining the prepare-without-play log line.

### Status summary (requested scale)

| Capability | Not implemented | Under investigation | Implemented | Automatically tested | Failed real-client verification | Passed real-client verification | Naturally playable |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Prologue, appearance and boss spawning | | | yes | yes | | yes (tester3, tester4) | yes |
| Reputation level-up timing | | | yes | yes | | yes (tester3, tester4) | yes |
| Lorin tutorial and Partners unlock before Werewolf | | | yes | yes | | yes (tester3, tester4) | yes |
| Lorin team/combat and Reactor Crystal reward | | | yes | yes | | yes (tester3, tester4) | yes |
| Achievement manual claim and relog persistence | | | yes | yes | | yes (tester3) | yes |
| Progression/inventory/reward persistence | | | yes | yes | | yes (tester3, tester4) | yes |
| Red-dot notification system (mail/achievement/level/task/activity/new item/character) | | | yes | yes | | yes (tester4, implemented ids) | yes |
| Mind Palace investigation objectives (parallel task 91001) | | | yes | yes | yes (tester3, tester4 before fix) | retest pending (tester5) | retest pending |
| Mind Palace map-specific temporary team 6 (1006001) | | | yes | yes | | yes (tester4) | yes |
| Table-driven abandonment rollback (11002006) | | | yes | yes | yes (tester4 before fix) | retest pending (tester5) | retest pending |
| Post-exit NPC interaction restoration (11002006) | | | yes | yes | yes (tester4 before fix) | retest pending (tester5) | retest pending |
| City return after leaving Mind Palace | | | yes | yes | yes (tester3, before fix) | yes (tester4) | yes |
| Minimap sub-region discovery (UDP 20002, 21204/21205/21201) | | | yes | yes | yes (tester3, before fix) | yes (tester4) | yes |
| Wallbourne Maze dynamic children (rotation#7) | | | yes | yes | yes (tester3, before fix) | unverified in tester4 | unverified |
| Collection containers/chests and reward lifecycle | | | yes | yes | yes (tester3 gaps) | yes (tester4) | yes |
| Login repair for stalled instance saves | | | yes | yes | | retest pending (tester4 relog) | retest pending |
| Remaining official red-dot ids (4002/2017/60007/2018, 60002/60000, 6004/6005 etc.) | | yes | | | | | |
| Lock-pick minigame | yes | | | | | | |
| Other guide reward ids beyond the observed official set | | yes | | | | | |

### Automated regression coverage added

- Rust unit tests: 41 passing (`cargo test --workspace`), including `proto::map_ready_tests`
  (10017 fields, packed unlock conditions, full collection item, collection `rotation#7`
  always present, region progress grouping), `systems_extras` state-driven red points and
  dynamic-read filtering, `tasks` map-task map-enter completion (`on_enter_map_side` official
  two-frame sequence), exit/return completion, main task advancement on map task finish,
  table-driven `rollback_on_abandon` (`11002006`, FAIL update type 3), map-wait rewind,
  `tmp_teams` official map team 6 resolution, and `proto` parallel temp-team tests.
- `tools/capture/test_integrated_gameplay.py`: 14 synthetic accounts covering the real
  `10013 -> 10015` sequence, official `91001001`/`91001002` `10302` order before `10016` and
  snapshot `91001002`, scenario action `9100100200`, successful 91001 completion and main
  advance to `11002027` with no `10017` on `10015`, early abandonment FAIL=3 rollback of main
  and side tasks, restored NPC interaction `1100200600 -> 11002007`, relog and legitimate
  re-entry re-activating `91001002`, login repair of a stranded tester4-style save plus stale
  side pruning, guide reward source 34 and dedupe/relog, achievement claim source 16 and
  duplicate claim rejection, feature `4`/`44`, Lorin `10107`, 10017 fields, Mind Palace map
  temp team lifecycle, spurious 10117 and duplicate 20454 suppression, 24035 submessage,
  `20010` teleport echo/persistence, containers/children/chest reward ordering and `10744`
  bag dot, duplicate prevention, `20101` relog restore, and red-dot `10741`/`10742`/`10743`
  state and read persistence.
- `tools/capture/test_prologue_flow.py`: both genders pass after fixture advances task 10001 via real 10303 actions to authored steps 1000139 and 1000177 before 10132; gateway stale-interval validation is preserved and the test now also asserts 10133 result=0.
- `tools/capture/test_gameplay_systems.py`: 86 requests, 86 grouped replies pass.

### Remaining uncertainties and evidence needs

- Tester5 must verify on the real client: Mind Palace investigation objectives and scenario `20027` actions inside the instance, normal investigation completion and city return, early-exit rollback to `11002006` with restored NPC interaction, legitimate re-entry and completion, and login repair when logging into tester4.
- Wallbourne Maze dynamic children/ball behavior remained unverified because tester4 did not reach that maze; needs a real-client check when available.
- Official red-dot static leaf ids `4002/2017/60007/2018` and other dynamic systems (`19101`, `27301`, `60002`, `60000`, `6004`, `6005`, `29103/29105/29109`, etc.) are not all mapped to gameplay state yet. They remain state-driven/omitted rather than permanently enabled; `19001/19002/5001/7001/28001/3004/11001/2002/2004` are implemented and tested.
- Region progress counters (`p_regionprogresstable`/`p_regionsequencetable`) were extracted with only one row each, so `21201`/`21205` restore discovered tiles with empty progress and security level 1 rather than fabricated percentages.
- Container child positions are generated from the board yaw and scatter distance; official recordings show board-specific offset patterns (including longer trails for some boards). Gameplay works with nearby placement, but exact official pattern is not fully recovered.
- The lock-pick minigame (`23960`) is still not implemented and needs a recording where it is played.
- Guide reward list is the set observed in official recordings; other guides may have rewards that were never observed. No blanket reward is granted.
- Map task step `91001011` (`target_type 58`) depends on the client reporting its guide event action; the replay test sends it, real-client behavior still needs acceptance.
- Newspaper `22520` polled every 5 seconds for most of the session; no user-visible failure was tied to it, so it was not changed.
- Official achievement claim UI flow was not in the player's tester2 actions; claim behavior is verified against client tables and protocol rather than an official claim recording.

## Change log

- 2026-12-25 (tester4 expanded audit follow-up): extracted `p_patrolmonsterclustertable`, `p_npcmonsterrefreshtable`, `c_npcmonsterconfig`, `c_npcmonstershowinfotable`, `p_newactivitytable` and `c_systemjumptable` from client BaseTable layer 7; generated `data/patrol_monsters.json` (313 clusters, 22 blocks; ids/blocks from the table, exact fixed-point transforms from official 21504 capture) and implemented `21503`/`21504` block-filtered patrol responses plus `21500`/`21501` empty cooldown for fresh accounts; `21502`/kill tracking/account progress filter documented gaps. Partner Debut/UpCharacterTrial: added observed official activity 1008 (start 1790395200, end 1799035199, sort 85, feature_lock 17) to `data/activity_list.json`/`gen_activity_list.py`, encode `feature_lock` field 17 and COMPLETED state 4 when all tasks claimed, implemented SubType 10 GES_DungeonCount from persisted dungeon finishes, and made `20202` trial entry preload/persist its map temp team (23302) so entering trial map keeps it and leaving to host map expires it with 23303 (23300/23301 empty); added Rust `patrol::tests` + `up_character_trial_1008_activity_exposes_feature_lock_and_dungeon_count` and protocol tests `test_patrol_monsters.py` + `test_partner_debut.py`; all workspace Rust tests (111) and 11 protocol/integrated suites PASS. Wallborne Maze physics ball root cause remains evidence-gated (latest capture had no maze visit; native puzzle tables unextracted; targeted board-visit recording request documented). 20909 combat scaling remains evidence-gated (opaque encrypted rows; `C_FixedAttributeTable`/growth conversion missing; targeted in-battle attribute recording request documented).
- 2026-12-25 (tester4 expanded audit pass): Evidence Board P0 fixed (`CS_Case_Clue_Put` omitted `on_slot` is a put, not a removal; non-multi-ending clues auto-deduce; Auto stage sync + `10709` before `10703`; `10702`/`10712`/`10772` re-evaluate server waits in the same burst). Shop transaction integrity P0 fixed: `P_ShopTable.Type` selects separate `shop_goods` (`P_ShopGoodsTable`) or `shop_buff_goods` (`P_ShopBuffTable`) catalogs for list/buy, removed the hardcoded shop-202 reconciliation that swapped products/prices, scoped quotas by shop+goods; regenerated `data/progression.json` (`p_shopgoodstable` 364, `p_shopbufftable` 15). First-time Motive equip P1 fixed: generator exports `P_MotiveTable.Identity`, server compares character identity to motive identity instead of `MotiveType`; first-time main/sub equipment wear audited. Acquaintances trust rewards P1 fixed: `claimed_reward_level` field 7 serialized, eligibility uses derived positive-Exp level thresholds and `claimed < Level <= level`, high-water mark persisted once; red-point read stage untouched. New Rust tests for evidence board, shop identity/price/quantity, cross-catalog rejection, new-char motive equip/unequip/replace/transfer, identity mismatch, equipment first-time wear and affinity (workspace 108 passing); new `test_evidence_board.py`, `test_shop_motive.py`, `test_affinity_trust.py`; `test_server_waits.py` updated to authored shop-202 item/price; `test_integrated_gameplay.py` accepts `--data-dir/--tools-exe`. Partner Debut/events, open-world hostiles, Wallborne Maze physics ball and 20909 combat attribute scaling remain under investigation/evidence-gated.
- 2026-12-25 (tester4 cafe/ascension/maze pass): regenerated `data/npcs.json` from live client split BaseTableData tables (`p_functionalnpc_com/main/qd/com_qd`, 1353 merged rows) with official 24461 transforms backfilled (1119 fills, 0 conflicts; 1227 NPCs across 21 maps including cafe NPC 17010100 type 102 template 102038 at pos [13983752,3287555,3214152]); added `24462/24463` by-id NPC position query and `24500-24503` NPC interact-record persistence/echo (fixes client RequestingStatesMap stuck after first interaction). Fixed current-vs-next `BreakLevel` off-by-one in character/motive ascension (use `break_limit(cur_break)` / `motive_break_limit(cur_break)`), added max-break guards and cumulative bag-cost check; 4 Rust regression tests. Wallborne Maze / collection: corrected `p_collectiontable` field mapping (field 12 RadarID, field 23 CollectionCategory) and exported RefreshConfigID/RewardLimitID plus world unlock_type/unlock_param; `20101` now filters by decoded `block_list`, treats `skip_dynamic` as a non-mutating statistics query, emits minimal `{uniq_id,status}` static rows and full active dynamic rows only; `20100` pushes `20104` delete_uid (static board + stale children) then minimal status=1 reset before `20101` scoped to requested blocks; `20102` routes static containers before stored-child rows, preserves active boards, deletes stale dynamic children on completed replay; battle-win `20902` with `battle_play_id` unlocks configured collection worlds (`104039`/`11120701`) with persisted state and 20104 status=1. Rust tests 93; NPC lifecycle, extended Wallborne Maze, Revelation, integrated replay, server-wait and gate4 tests PASS.
- 2026-12-24 (tester4 real-client pass): fixed Revelation gacha lifecycle (`10206` precious award with per-draw is_new/repeat_convert/extra_items before `10217`/`10721`, cost reason `46`, gacha reply hook completing type-3 tutorial waits with finalization); added `20806`/`20807` detailed attribute query handler backed by the same table-driven attribute calculation as the overview; made Wallborne Maze/radar boards resettable from `p_collectiontable` metadata (20100 normalization + 20102 fresh children, replay reward gating). Rust tests 89; `test_revelation_lifecycle.py`, `test_wallborne_maze.py`, integrated replay, server-wait and gate4 tests PASS; tester4 checkpoint recovery PASS.
- 2026-12-24 (gates 1-4 pass): temporary-team lifecycle moved to `temp_team_state.rs` with persistent source stack, opaque source-scoped IDs, multi-member restore, map-team sync, 10121/10133/20800-20802/23300-23303 consistency and 14 Rust tests. World clock completed core (anchored wall clock, lock freeze/resume, midnight wrap, crossing-aware type-26 waits, 20014/login sync, 20007 builder) with Rust + integrated 4g; 20007 trigger source and weather table derivation remain evidence-gated. Dedicated `test_server_waits.py` covers types 3/6/31/41/52 (satisfied/unsatisfied/persistence/duplicate). Added affinity quota 42/53, Event=3 story letter delivery and type 2 atomic item spend with `test_gate4_mechanics.py`. Scanner unsupported types 13 -> 10. Rust tests 62 passing.
- 2026-12-24 (batch 4 part 3): added server-wait engine `progress_server_waits` for types 3 (ownership incl. auto-use character unlock), 6 (team-level gates), 18 (case stage), 31 (map/NPC arrival), 41 (letter reply), 52 (shop purchase hook via persisted `shop_purchases`). Existing integrated replay passes; these five new waits are marked implemented_unverified pending dedicated tests. Priority reports added: `docs/UNSUPPORTED-TYPES-PRIORITY.md`, `docs/TEMP-TEAM-AND-CLOCK-EVIDENCE.md`. Scanner unsupported types 18 -> 13 (17 partial). Temp-team and wall-clock implementation pending.
- 2026-12-24 (batch 4 part 2): Mind Palace task/destination scoping (`task_concerns_map`, completed-side login repair; unrelated tasks excluded from exit rollback); type 18 inferred finished-stage wait; integrated tests for types 7, 18, 35 added; Rust 46 tests, integrated 30 synthetic accounts. Scanner unsupported types 19 -> 18. Alpha readiness checklist added (`docs/ALPHA-READINESS.md`).
- 2026-12-24 (master-plan batch 4 part 1): extracted 24 case tables from installed pak layer 7 into `data/case_catalog.json` (28 cases, 221 clues, 238 server stages, 261 client stages, 443 linked actions) via `tools/capture/extract_case_catalog.py`; documented in `docs/CASE-CATALOG.md`. Added `crates/tinsley-server/src/cases.rs` and gateway `evaluate_case_action`: types 8 (atomic clue grants), 17 (default ownership waits; mode 2 pending), 34 (current Task-stage completion), 36 (finished-stage/ending waits), 7 (case unlock) and 35 (case hide). Preserved server-action barriers. Extended case protocol handlers 10700/10702/10712/10770/10772. Added Mind Palace nine-quest audit `docs/MIND-PALACE-AUDIT.md`. Integrated replay now 27 synthetic accounts with 4n case tests; scanner reports 19 unsupported types (17 remains listed because mode 2 is unresolved). Rust tests 45 passing.
- 2026-12-24 (master-plan batch 3 and 5): shared task finalization across all completion paths (client action, map enter/exit, clock slip, side/subquest, login) with task_finish_claimed ledger, drop/successor consistency and task 11020 regression; crash-safe finalize journal and login delta recovery; forward-jump barrier validation, supported-action checks and 1202 rejection for unsupported server action types; checkpoint manager CLI with SHA-256 manifests, provenance, protected tester accounts and rollback. Rust tests 45 passing; integrated 22 synthetic accounts passing; checkpoint selftest PASS.
- 2026-12-24 (master-plan batch 2): implemented `server_target_type 15` child subquest lifecycle from official `1797929621` (persisted subquest side task, NEW child before parent ack, FINISH without 10315); gated type 1 rewards on real progress and saved payload before receipt; fixed Lorin newcomer burst to defer to `story_newcomers` and emit 10107, 23916 head icon, 10206 and two-item is_new 10217 before 10304; removed duplicate attribute 1150; returned persisted clock/weather in `SC_Enter_Map`; archived Astra/DeepSeek review findings and updated roadmap. Rust tests 44 passing; integrated replay 19 synthetic accounts passing.
- 2026-12-24 (tester4 extended / master-plan batch 1): archived and analyzed the tester4 recovery and extended session against official `1797940676`; added `docs/TESTER4-RECOVERY-ANALYSIS.md`. Fixed: Mind Palace exit step auto-progress (`91001009` progress 1 then `91001010`), jump-to-action progress ordering, late action acknowledgements, `server_target_type 1` item rewards with reason 10 and `task_rewards_claimed` dedupe plus legacy login recovery that skips already-owned rewards, first Motive `20166` + `10217 is_new` and query/equip/unequip persistence, Time adjustment `20012` lock/unlock echo and persisted `world_time`/`world_weather`/`world_time_locked` across `20014`/relog, server time action `server_target_type 26` completion with `20013` before post-reply `10302`, and full temporary-character profile generation (221 profile rows, preserved prologue + official 100120/100620 + derived approximations). Added reusable quest compatibility scanner, support matrix, JSON/Markdown reports, persistent compatibility matrix and development roadmap. Rust tests 44 passing; integrated replay 17 synthetic accounts passing; real-client tester5 verification pending.
- 2026-12-24 (tester4): preserved and archived the complete tester4 session (three connections, client/server logs, account state, SHA-256 manifest) and indexed it. Analyzed it against the official Mind Palace recording with one read-only Astra specialist (373.2s, 23 API calls, no retry). Fixed the Mind Palace objectives failure (side task `91001` now receives `on_enter_map_side` before the `10015`/`10016` snapshot, advancing `91001001 -> 91001002` and activating scenario `20027`), the post-exit NPC softlock (`pending_instance_exit` across the real `10013 -> 10015` transition, FAIL=3 table rollback to `11002006`, snapshot/order before `10016`, login repair of stranded saves and stale-side pruning), and map-triggered parallel successor seeding without duplicating already-finished main tasks. Rewrote the false-positive map-task tests, added login-repair and early-exit/NPC/re-entry coverage. Rust tests 41 passing; integrated replay 14 accounts passing; rebuilt release binary and prepared tester5 environment (`docs/TESTER5-CHECKLIST.md`). Preserved tester1 through tester4 accounts and recordings.
- 2026-12-24 (pre-tester4): implemented the remaining Mind Palace map temporary team 6
  (`1006001`) from `p_mapdatatable`/`p_mapteamtable`/`p_tmpcharactertable`
  (`data/map_teams.json`), lifecycle `23302` entry / `10121` current map team / `23301` list /
  `23303` cleanup; table-driven abandonment rollback (`11002009` -> `11002006`,
  `91001002..08` -> `91001001`) persisted and notified with `10302`; moved chest/collection
  reward frames after the `20103` full item reply while keeping `20104` children before it;
  extended state-driven red dots to `19001/19002/5001/7001/3004/11001` plus automatic `10744`
  state diffs; indexed the official Mind Palace recording and generated its local timeline
  (`docs/OFFICIAL-RECORDINGS.md`). Rust tests 40 passing; integrated replay 13 accounts
  passing; latest release binary running with recorder on 40000 -> PS 41000 and preflight PASS.
  Preserved tester1/2/3 accounts and all recordings; prepared `docs/TESTER4-CHECKLIST.md`.
- 2026-12-24 (tester3): preserved tester3 session, analyzed official Mind Palace recording
  `mitm-1797940676-1.log` with independent Astra review, and fixed: parallel main-quest
  successors persisted as side tasks (Mind Palace `91001` objectives), `10016.world_map_id`
  host context (city blackscreen), UDP `20002` location discovery with `21204`/`21205`/`21201`
  minimap unlock, collection `rotation#7` always present (Wallbourne Maze dynamic children),
  and state-driven red dots with dynamic read persistence and `10744` claim updates. Removed the
  hardcoded red-dot list and old map-task runtime; added login backfill for existing accounts.
  Rust tests 38 passing; integrated replay 11 accounts passing. Documented tester3 real-client
  PASS results and remaining real-client retests.
- 2026-12-24: integrated gameplay analysis of tester2 recording plus player report. Fixed spurious
  reputation pushes, story-step unlock notifications, guide completion rewards, achievement login
  persistence and claims, map ready spawn/savepoint data, Lost in Thoughts map task progression and
  early-leave recovery, collection containers/maze children/chests with persistence, teleport unlock
  `20010/20011`, `24035` friend setting submessage shape, duplicate 20454 map-enter notifications,
  map task mis-detection on host-city return, and drop-table system precedence. Added Rust unit
  tests (34 total) and `tools/capture/test_integrated_gameplay.py`; prologue and gameplay system
  selftests still pass.

- 2026-12-23: fixed 62% map-load hang: proto3 omitted zero `PlayerAttr.value` fields in
  `SC_Fin_Enter_Map` (10016), so the client Lua crashed in `HandlePlayerAttrUpdate` on
  `math.floor(value / 1000)`. Zero oneof values are now written explicitly; the gameplay
  selftest asserts their presence on the wire and `proto.rs` has a unit test for it.

- 2026-12-23: Progression and Economy slice implemented on `feature/progression-economy-slice`
  with table generator, persistent economy state, reward routing, item/buff use, shops, character
  level/break/attributes, motives and equipment; supports `tinsley-tools gm`; automated tests and
  synthetic replays pass, in-game acceptance pending.
- 2026-12-22 (later): newbie progress system (10850-10856), activity task system
  (23200-23205), mail persistence and 20612 notifications; battle rows 30001/30003 recovered from
  recordings; affinity investigated.
- 2026-12-22: first version. Fixed `10304` max_progress and empty fallback, `10133` team_src,
  `20009` expose monster list, `20911` remaining count, `10016`/`10017` savepoint/task/teleport
  fields; recovered battle rows 30001/30003 and others from recordings; verified buff sync
  (official reply is empty, tinsley matches); mail basic claim verified; newbie system and
  activity task data identified as next gaps.
- 2026-12-23: NPC position query packed map-id fix; selftest coverage added.
- 2026-12-23: full achievement list from the client table, persisted finish times and validated claims; repeatable dungeon group table added to gameplay tables.
- 2026-12-23: official gameplay systems phase: gacha engine with local policy rules, table-driven
  sign-in/sign gifts, profile persistence, activities/dailies, premium store and month card,
  housing, affinity, constellation, world skill tree, intel, letters, blind box, exchange,
  case handling, dungeon state and temporary characters, task action validation, shop 202
  reconciliation, motive refine and team-edit reward fixes, plus synthetic gameplay selftest.


## 2026-12-26 second-session additions
- Talents `10500-10504`: implemented query/level-up/notification, authored table costs/prerequisites and persistence (`test_batchde_gameplay.py` PASS; source 4 attributes table-driven, official 20807 post-talent observation unavailable).
- Attribute sources: enabled Talent=4, Buff=6, Constellation=8 slots; constellation direct AttributeType rows and outside-buff Temp/Immediate rows included; AffixID table and source-6 identity remain evidence gaps.
- Urban memory `10810-10813`: persisted observe collection, memory level/EXP, source-67 first reward and duplicate rejection; `10821/10824/10825` unsampled.
- Coffee `23500-23509`: full stage/start/active/finish/replay lifecycle from extracted coffee tables; replay risk cost caveat; only stage 33671001 observed.
- Expose `20019/20020/20023/20024/20025`: line/region queries and victory-driven expose count persistence.
- Wind roads `21206-21210`: official 21207 catalog (13 groups/186 roads), unlock push/echo/persistence; cost currency unproven.
- Business rewards `22600/22601`: authored repeatable-dungeon mapping + drop show/fixed + evidence-pinned extras, unclaimed finish eligibility and persistence.
- Task-driven collection unlock: type-2 world objects unlock by completed step id and push collection status; battle unlock path retained.
- Recorder deployment: two-process 41000 PS / 40000 MITM / 8080 HTTP restored and preflight PASS; recorder UDP task handle leak fixed (soak 119->121 handles after 180.9 s).

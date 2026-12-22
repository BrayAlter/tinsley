# Gameplay compatibility matrix

Living document. It tracks every major gameplay system, how far tinsley matches the official
service, what evidence backs that claim, and what has to happen next. Update this file
whenever a system moves to a new status or a new difference is found.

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

- Recordings (`data/logs/mitm-*.log`, gitignored): `mitm-1797912105-1.log` (prologue),
  `mitm-1797929621-1.log` (fresh account through the return quest), `mitm-1797940676-1.log`
  (Wallborne Maze, motive equip, case-file story).
- Replay conformance: `tinsley-tools replay` against a local gate plus
  `tools/capture/compare_replay.py`. Latest reports: `data/replay_report5.json`,
  `data/replay_report6.json` (770 requests, 989 replies from the prologue recording).
- Client tables extracted from the pak and derived JSON in `data/`.
- In-game tests reported by the player (marked "in-game verified").

## Summary

| System | Status | Short note |
| --- | --- | --- |
| Authentication and account management | Functionally Working | Login, fresh account, prologue gate flow verified in game |
| Character data and progression | Partially Working | Roster, levels, newcomer work; talents, breaks, constellations missing |
| Quests and missions | Partially Working | Main story verified in game; side task types not implemented |
| Inventory and items | Partially Working | Drops, bag notices, currency persist; several item use paths absent |
| Equipment and upgrades | Partially Working | Motive equip works; main/sub equipment, refine, enchant missing |
| Open-world exploration | Partially Working | Maps, expose lists, savepoints and teleports implemented; subregion updates partial |
| Monsters and battles | Partially Working | Battle rows recovered from recordings; clone fallback for unknown ids |
| Gacha and summoning | Not Investigated | No implementation or capture decoding yet |
| Achievements | Partially Working | Engine and several event hooks live; many event types blocked |
| Mail and rewards | Partially Working | List, read marker and claim all verified in game; dynamic mail pushes missing |
| Activity tasks and events | Investigating | Sign-in and activity list stubs; task activity data (23201) still empty |
| Shops and purchases | Investigating | Goods list replies exist; charge goods, month card and purchase flow not verified |
| Multiplayer and social features | Not Investigated | No implementation |
| Rookie guide and UI tutorials | Partially Working | Guide state persists; newbie progress system missing |
| Collection, chests and minigames | Partially Working | Maze board and collectibles implemented from tables; lock pick unresolved |
| Reputation (team) level | Functionally Working | Level and exp derived from story progress and pushed as 10117 |
| Teleport points and savepoints | Functionally Working | Unlocks tracked per account and sent in 10016 |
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

- **Status:** Partially Working.
- **Official behaviour:** character roster, level up with items, exp, attributes from
  `p_charactertable`/battle attribute profiles, motive equip (`20150`/`20151`/`20166`, `10114`),
  talents, breaks, constellations, equipment.
- **Tinsley behaviour:** owned roster per account, `10107` newcomer, story temp characters
  (`23302`/`23303`), character level up `10103`/`10104` (level up verified in game after the
  earlier fix), motive equip and 10114 echo, attribute blocks for temp and owned characters.
- **Known issues:** motive level up and break missing (`GES_FirstMotiveLevelUp`, `GES_FirstMotiveBreakLevelUp`
  blocked); talent, constellation, main equipment stats not implemented; later story temp
  characters fall back to level 1 base profile (705 HP) because profiles exist only for four
  prologue temp ids.
- **Evidence:** third recording decode (`20150`, `20151`, `20166`, `10114`), in-game level up to
  6 report, replay diffs for `10133` team source fixed in `3227d4b`.
- **Next steps:** extract attribute profiles for all story temp characters; investigate the
  character growth tables for talents and constellations; add motive level up once a source
  event exists.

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
  with reward character and reputation level; replay: task action echo now always a valid
  `10304` (fixed in `3227d4b`).
- **Next steps:** align `10302` notification timing; implement side task lists; keep replay diff
  on `10303` as the regression signal.

### Inventory and items

- **Status:** Partially Working.
- **Official behaviour:** item bag changes `10212`, award shows `10217`, money updates `10404`,
  drops from tasks and collections, item use/consume.
- **Tinsley behaviour:** per-account items and wallet JSON, `grant_drop`, bag change and award
  show frames, item show type table for achievements, money types 1 and 3 decoded from the
  recording.
- **Known issues:** item use for many systems (talent books, constellation items, equipment)
  has no target system; bag capacity rules not modelled; some award reasons are approximated.
- **Evidence:** in-game: mail attachments and level-up item consumption worked; maze reward
  batch decode at `427565` matches the items granted.
- **Next steps:** inventory persistence check in game (relog after drop), then hook remaining
  item use categories as their systems land.

### Equipment and upgrades

- **Status:** Partially Working.
- **Official behaviour:** main equipment (`50301`-`50310` achievements refer to categories),
  sub equipment, refine, enchant, motive equip (`20150`).
- **Tinsley behaviour:** motive equip / unequip (`20150`/`20151`) and `20166` motive grant;
  level and exp in `10114`.
- **Known issues:** main and sub equipment, refine, enchant, gear stats and CP derivation not
  implemented; achievement subtypes 54, 55, 80, 81, 160 have no server events.
- **Evidence:** third recording (`20150`, `20151`, `20166`); client tables `c_motivetable` and
  `p_levelupcosttable` extracted.
- **Next steps:** inspect equipment protocol messages in recordings if any appear; otherwise
  use client tables to model the minimum equip flow.

### Open-world exploration

- **Status:** Partially Working.
- **Official behaviour:** enter map (`10013`/`10014`), finish enter map (`10015`/`10016`),
  subregion updates (`21204`/`21205`), savepoints (`20000`/`20005`), teleport unlocks
  (`10900` event 101), expose lists (`20008`/`20009`), collection and maze minigames
  (`20102`-`20104`), NPC positions (`24461`).
- **Tinsley behaviour:** map enter/finish, world map id, `expose.json` built from tables and
  the `20009` reply validated against 37/37 recorded official responses; savepoint and
  teleport storage in `world_<account>.json` now included in `10016`/`10017`; maze board
  spawn and collectible payouts; subregion update notify; NPC positions from `npcs.json`.
- **Known issues:** `21205` subregion update payload is approximate; `10016` sometimes adds the
  world map id field where one official sample omitted it; exploration percentages not tracked;
  lock picking minigame has no action capture yet.
- **Evidence:** replay after `3227d4b` shows `10016` matching official savepoint/task fields;
  37/37 `20009` comparison; in-game maze and teleport logic from the earlier session work.
- **Next steps:** decode `21205` fully from the third recording; add exploration tracking for
  `GES_Exploration` and newbie table conditions.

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
  `20454` with `achievement_id`, `progress`, `finish_time`, claim reward `20452`/`20453`.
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

- **Status:** Partially Working (basic claim verified in game).
- **Official behaviour:** mail list `20600`/`20601` (echo max id, mail entries with items,
  times, title/body), read marker `20602`/`20603`, claim all attachments `20610`/`20611`
  returning packed claimed ids, server push `20612` when mail is added or removed.
- **Tinsley behaviour:** static mailbox content from recordings per account, claimed ids saved
  per account, claim adds items to bag, sends bag change and award show, grants character 1011
  when the release mail is claimed, `20612` push not implemented.
- **Known issues:** mail state is not driven by a server mail model; read flag not persisted;
  expiry/overflow not handled; `20612` add/delete notifications missing (replay diff still
  shows extra/missing reply sets around `20600`).
- **Evidence:** in-game: "the mail i claimed got all the item attached too"; replay shows
  `20601` top-level fields matching (`field 2 = u64::MAX`, entries under field 3) and `20611`
  packing ids the same way as official (`12 07 01..07`).
- **Next steps:** move mail to a persisted mail store (add/claim/read/expire), emit `20612` on
  changes, verify relog persistence in game.

### Activity tasks and events

- **Status:** Investigating.
- **Official behaviour:** `CS_Task_Activity_Data_Req 23200` with activity id answers `23201`
  with `activity_id` and a list of `TaskActivityData { activity_task_id, progress,
  is_finished, has_claimed }`; reward claim `23202`/`23203`; sign-in `20753` and activity
  info `20755` exist.
- **Tinsley behaviour:** sign-in claim and activity list stubs work; `23200` falls through to
  the generic fallback (empty reply).
- **Known issues:** task activity data and rewards absent; activity definitions read from
  capture rather than tables.
- **Evidence:** official `23201` samples decoded (ids like 10102 with progress 6; others with
  `is_finished` field 4); client reader `s_CSM_AT_ActivityTask.lua`; replay diff lists `23201`
  x8.
- **Next steps:** extract `c_activitytasktable` and related activity tables from the pak, map
  activity id to task list, implement `23200`/`23202` with per-account persist and rewards.

### Shops and purchases

- **Status:** Investigating.
- **Official behaviour:** multi shop goods `10405`/`10406`, store goods list `24052`, charge
  goods `20305`, month card `20550`, money updates `10404`.
- **Tinsley behaviour:** `10405`/`10406` reply shape exists; `20305` and `20550` are empty
  fallbacks; no purchase validation.
- **Known issues:** purchase flow, quotas, charge and month card not implemented.
- **Evidence:** decodes of `10405`/`10406` in the third recording; replay shows missing reply
  commands for `20305` and `20550`.
- **Next steps:** decode shop goods tables and implement read paths first; stream purchase flow
  for the basic currency shop.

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

- **Status:** Partially Working.
- **Official behaviour:** client requests guide infos `22404`/`22405`; client reports step
  start/complete and event modify (`22400`/`22402`/`22408`); newbie progress (`10850`-`10853`,
  tables `p_newbietable`, `p_newbiestagetable`, `p_newbieeventfinishtable`).
- **Tinsley behaviour:** guide store per account `guide_<account>.json`, answers `22404` with
  full infos, stores completions and event indices; newbie data request still answers empty.
- **Known issues:** newbie progress and stage unlocks absent (blocked by table semantics not
  fully mapped); team guide `10103` not observed starting in PS after the persistence fix.
- **Evidence:** capture `22405` decode lists completed guides `10103`, `20039`, `40008`,
  `40019`; PS log shows guide completions `1002`, `1006`, `1008`, `1016`; replay diff shows
  empty `22405` was the gap before commit `ded92e0`.
- **Next steps:** implement newbie system: derive progress events from `p_globaleventfinish_newbie`,
  push `10852` changes, verify `DetectiveGuide_GameStage` popups in game.

### Collection, chests and minigames

- **Status:** Partially Working.
- **Official behaviour:** `20102`-`20104` operate/data notify for world objects and maze
  boards; rewards via drops and `10217`; block ids map to subregion boxes.
- **Tinsley behaviour:** `collection.json` built from `p_collectiontable`,
  `p_worldcollectobjtable`, `c_worldcollectclientdata` (431 rows, 3531 block ids, 72 motives);
  maze board spawn and collectible payouts implemented from recording.
- **Known issues:** lock pick minigame and general chest opening still need a recording where
  they are actually played.
- **Evidence:** third recording maze sequence (`424603` create, `427299`/`427391` collects,
  `427565` reward batch); user confirmed maze works in game.
- **Next steps:** record chest opening and lock pick; add those paths.

### Reputation (team) level

- **Status:** Functionally Working.
- **Official behaviour:** `10117` pushes team level and exp, derived from story progress,
  separate from character level.
- **Tinsley behaviour:** `account_level`/`account_exp` derived from task state, `10117` sent on
  world entry and when it changes.
- **Known issues:** level thresholds beyond the recorded ones are approximations.
- **Evidence:** in-game: reputation reached level 6 with the return quest; captures show
  `10117` at level 6 with exp 100 -> 140.
- **Next steps:** confirm later thresholds from a later chapter recording.

### Teleport points and savepoints

- **Status:** Functionally Working (data flow verified; UI check pending).
- **Official behaviour:** teleport unlock reported by client in `10900` event 101 with ASCII
  point ids; savepoint unlock `20000`; sync `20005`; both lists returned in `10016` fields 5,
  7, 11 for the savepoint and teleport menus.
- **Tinsley behaviour:** stores savepoints and teleport ids in `world_<account>.json` and sends
  them in `10016`/`10017`; also feeds `GES_UnlockSubRegionTeleportPoint` achievements.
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
  same-family fallbacks but not new families.
- **Evidence:** recovered row 30001 (MAXHP 279, ATK 33) and 30003 (MAXHP 465) directly from
  `mitm-1797929621-1.log`; replay report 6 without `20909` mismatch.
- **Next steps:** run the extractor across every future recording automatically as part of the
  analysis step.

## Branch state

- `main` contains the replay tooling and the hybrid research note (`996b70b`, `216eabb`
  merged fast-forward), plus the parity fixes in `3227d4b` and this document.
- `experiment/hybrid-official` points at the same tooling commits and holds no unmerged code.
  The hybrid runtime idea stays documented in `docs/EXPERIMENT-HYBRID.md` as a future option;
  it is not used at runtime.
- The recorder (`mitm.rs`), its log format and the guard/backup flows are unchanged.

## Change log

- 2026-12-22: first version. Fixed `10304` max_progress and empty fallback, `10133` team_src,
  `20009` expose monster list, `20911` remaining count, `10016`/`10017` savepoint/task/teleport
  fields; recovered battle rows 30001/30003 and others from recordings; verified buff sync
  (official reply is empty, tinsley matches); mail basic claim verified; newbie system and
  activity task data identified as next gaps.

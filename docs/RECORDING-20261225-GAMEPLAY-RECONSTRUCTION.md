# Official Gameplay Reconstruction — Recovered Session `20261225-203913-official`

Sanitized analysis of the recovered official recording from client `1.0.1.21`. All times
are UTC. Evidence comes from the preserved raw capture and decoded timeline in
`recordings/recovery/official/20261225-203913-official/` (not committed to Git); raw logs
contain authentication material and were never copied into this document.

**Evidence convention:** "Observed" means directly present in the decoded protocol timeline
or recovered logs. "Inferred" means an ID was correlated through extracted client tables or
prior documentation; these correlations are marked and should be rechecked before
implementation.

## Session envelope and coverage

- First application event: `2026-12-25T12:40:08.094Z` (`10001` login request).
- Last application event: `2026-12-25T14:43:42.283Z` (`23801` battle-log report).
- Usable capture span: **7,414,189 ms = 2h 03m 34.189s**.
- Application events: **10,188** (`3,954 c2s / 6,234 s2c`); decoded timeline:
  `26,969` events across `415` distinct command IDs; decoder exit 0, no decode failures.
- One login only; no relog or reconnect inside captured application events. Sixteen later
  handshake-only reconnect logs contained zero application events. Capture ends mid-battle
  at `14:43:42.283Z`; session remains `interrupted`.

### Coverage gaps (important)

- **No Wallborne Maze play captured.** Board `102050` was already `status=3` at login and
  never received a puzzle operation; no maze movable-ball evidence exists in this session.
- **No Partner Debut trial entry captured.** Activity `1008` is listed but no trial dungeon
  battle/interaction occurs.
- **No lock-picking action captured** (queries only).
- No relog/reconnect persistence test within the application capture.
- The session truncates mid-battle at `14:43:42.283Z`.

## Client version `1.0.1.21` compatibility observations

- All application events resolved to known command IDs/names in the existing analyzer; no
  `cmd=0` or unknown-name application events were observed.
- `10031` sends version hex `312e302e312e3231` = `1.0.1.21`; `10032` returns key batches
  (801-804, 10+, 359+, 627+, 143+).
- Fields preserved as raw hex because they are not in the older schema:
  - `20102 CS_COLLECTION_OPERATE` carries non-schema field `f5` on all 155 requests.
  - `20010`/`20011` carry `f2` hex.
  - `20101` request includes `block_list#1`.
  - `21701/21702` wrap rows under `activity_list.activity_infos`.
- `data/manifest_live_1.0.1.21.json` and `data/manifest_record_1.0.1.21.json` were prepared
  for the recorder; the full table/schema diff against `1.0.1.16` was **not completed** and
  remains a follow-up for the analysis-only tooling.

## Chronological gameplay reconstruction

Times are UTC on 2026-12-25. Activity names/IDs are from decoded protocol and extracted
tables; where named, the mapping is inferred from client tables.

### Phase 1 — Login and opening city activity (12:40:08 - 12:57:20)

- `12:40:08` login; character/roster initialization, 13 characters present at start
  (`1001` L9, `1006` L11, `1011` L10, `1008` L20, others L1 including `1013`, `1505`).
- `12:40:16` time/weather sync `20014/20015` (`cur_time 899`, `weather 4`); 12:40:17 map
  `100001001001` (Linhe, world 100) enters; `10016` snapshot and `21501` monster state;
  `21504` patrol clusters returned.
- `12:40:19` affinity/acquaintance list `22301` (13 entries, all level 1, exp 52/102);
  `12:40:41-12:42:03` trust reward claims `22308/22309` for starting characters, including
  `1004` twice (level 2 then level 3; claim-all-unlocked behavior).
- `12:41:13-12:42:09` read intel/voice/stage, assistant positions, invite `1004`,
  couple action, mail reads/claims (mail 10), affine gift `21900006` raising `1004` level 3.
- `12:43:15` world skill tree node purchase; `12:43:38` achievement claim.
- `12:44:48-12:45:17` open-world battle type 1 `100100201` (19 s), reward/
  `20102` collection pickup `20688` from battle; `12:45:17` expose count region
  `100001001002` reaches 1; `12:46:40-12:47:13` side task `41014`.
- `12:47:00-12:47:25` side task `9021` completes `12:47:22`; immediately afterwards
  container `102026` (`unlock_type=2`, param `902102`) opens at `12:47:24.198`, its static
  children `12010x5 / 12020x5 / 12031x4 / 12042x4` spawn `12:47:24.328-.329`, and
  `20103` status updates complete `12:47:25.885-26.016`. This is a directly observed
  task-completion -> unlock -> container-open dependency.
- `12:47:30` collection item `3002`; `12:48:59-12:50:11` motive equips and level ups:
  `1505` equipped motive `12036003`, motive refine 1->5 (`20154/20155`) removing four
  duplicate refine motives (`20167` reason 20) and re-adding `20166`; character `1505`
  reaches L20 `12:49:13`; `1013` reaches L20 `12:49:19`; `1001` reaches L20 `12:50:11`
  (`10103/10104`, recycle `11201002`).
- `12:51:10` guide completion; `12:52:51-12:53:27` battle type 2 `110100701` play
  `11210308` (27 s) and `21502` patrol kill push `11210308` at `12:53:27.273`;
  `21501` `cd_monsters` gains `11210308`.
- `12:54:03` urban memory `1010077`; `12:55:05-12:56:00` side task `11211501`.
- `12:56:31` subregion `100001002002` unlock; `12:57:20` enters instance `209001001001`
  (parallel main world 209).
- `12:57:21-13:03:16` side task `91004` (42 step entries) in instance; `12:57:28` feature
  unlock `60` Stealth Mode + `75` popup at `12:57:30`; `12:59:28` battle type 4
  `1000103` (play `9100402602`, 132 s, block `209001001001`, temp team `1004001`).
- `13:03:16` returns to `100001002002`; `13:03:27.505` main task `11005` finishes
  (step `11005008`), team level 18->19, feature unlock `40` Scarlet Gambit.
- `13:03:16-13:16:03` city/instance work: `13:04:04` subregion `100001004002` unlock;
  `13:04:44` feature unlock `10`; `13:06:25` container `109039` children `11010/11020/
  11030/11040` x11; `13:06:40-13:07:12` battle type 2 `1000106` play `21420101` (32 s);
  `13:09:00` side activity `1003` completes (`21701` state -> 4), triggering `10206`
  reward `11041003` repeat -> `11801003` source 10; `13:09:10` urban memory `1010040`;
  `13:09:29.045` main task `11006` finishes.
- `13:12:41-13:13:48` dungeon group `20306` unlock/single battle type 9 `100101003` play
  `203061` twice (17 s and 12 s, keys 98/99; drop `331601`); `20206` type_instance 12
  count 1->2; no reward list.
- `13:14:01.101` team level 19->20; `13:14:41` character `1001` break 1; `13:14:44`
  `1001` -> L30; `13:14:01-13:19:44` side task `31100`; `13:16:03` enters map
  `100001002001`.

### Phase 2 — Breakthrough dungeon, case board, equipment and city loop (13:17:20 - 13:57:00)

- `13:17:25` wind road `11112702` unlock (`21209/21210`); `13:17:45.974` dungeon
  `20202` type `207004` (drop `606001`) enters `240001001001`; `20207/20210` show
  play ID; `13:17:55-13:19:17` battle type 5 `240111351` play `207004` (82 s, key 113).
- `13:19:44.654` dungeon finish `20205` grants rewards: `770004x200`, `21100001x2`,
  `11201003x1`, `12240001x1`, `71201111-14x1`, `21501038x1`; team level 1->2; group
  unlocks `20401-20408`; `13:19:53.896` world level 1->2.
- `13:19:44.787` equipment `71201111-14` added; `13:20:05.217/.349/.481` worn on `1001`;
  `13:20:25` sign-in days 1-3; `13:20:27` activity `1002` task query; `13:20:28` claim
  task `10102` -> `21100001x10 + 21308001x2`.
- `13:21:00.951-13:21:42.436` talent nodes `6,7,1,2,3` upgraded (`10502/10503/10504`);
  `13:21:15.785` `1001` break 2; `13:21:29` compose recipe `128` x11 consuming
  `14300002` -> `11401001`.
- `13:22:59-13:26:09` evidence case `1003` phase progression `1003103 -> 1003104 ->
  1003105` (video `1003104` at `13:23:10`); `13:26:49` mail 11 survey added;
  `13:26:35.378` main task `11007` completes; `13:26:51` case/task `70100` accepted.
- `13:27:12` case `3001` received with 20 clues `3001201-3001220`; `13:28:10-13:28:37`
  battle type 2 `110100702` play `11120703` (18 s), `21502` kill at `13:28:37.753`.
- `13:29:58` guide `30102`; `13:30-14:17` evidence clues placed; `13:31:30` subregion
  `100001004001` unlock; `13:31:53-13:33:58` battle type 2 `110100101` play `11410401`
  (88 s), patrol kill `11410401` `13:33:58.651`.
- `13:36:34-13:38:02` battle `110100701` play `11410705` (69 s), kill `11410705`
  `13:38:02.156`; `13:40:16-13:40:18` newbie guide claims and team level 20->21->22;
  `13:41:01-13:41:51` item use `60200004x6`, newcomer `1509` acquisition `10107`
  (`72583928519437703`), `10206` award `11051509`, motive `12053003`, guide rewards.
- `13:42:12.709` newcomer `1509` -> L20; `13:42:19.530` motive equipped; `13:43:01`
  constellation point 2 activated (`22802/22803`); `13:43:40` item use
  `60200009x4`; `13:43:55` mail 11 claim; `13:44:05-13:44:13` world skill nodes
  `1003/1004/1006/1008`.
- `13:44:27` affinity trust claim for newcomer `1509`; `13:44:41-13:45:08` rollback task,
  couple action on `1509`; `13:45:21-13:46:08` coffee minigame stage `33671001`
  (`23500` info `13:45:21.868`; start `13:45:25.978`; café map `801001001001` entered
  `13:45:26.139`; finish `13:45:53.406` score `864`, 3 stars `010203`, rewards
  `770002x20/20/10`; claim `13:46:02.635` -> `21100008x4000`; exit city `13:46:08`).
- `13:46:35` achievement claim; `13:47:25` guide `11601`; `13:47:30.694` collection
  `3002` from battle `4100401`; `13:47:37-13:48:22` battle `110100104` play
  `11110304` (37 s), kill `11110304` `13:48:22.409`.
- `13:49:18` container `106072` children `13010x2/13020x2/13031/13042`; `13:50:41`
  battle `1020102` play `7010003200` (40 s, key 191); `13:53:57-14:00:58` enters
  parallel world `267001001001`; puzzle reset states `22504` type 1 using `inst_id`
  `267001001001` and `state 7012701/8080101` begin at `13:54:08`.

### Phase 3 — Mind Palace, breakthrough, case deduction and publishing (13:57:00 - 14:25:00)

- `13:57`-`14:00:58` instance `267001001001` exploration and puzzle reset state persistence
  (`22503/22504/22505`); `14:00:58` returns to city; task `70127` last step
  `70127004` at `14:00:58.799`.
- `14:01:14-14:01:54` second open-world battle type 1 `100100201` (31 s); region
  `100001001002` expose count 1->2 at `14:01:54.301`.
- `14:06:10` guide `40005`; `14:07:25` task accept `10316/10317`; `14:07:50` time
  `1020` unlock; `14:07:03` compendium update.
- `14:09:10` side task `31109` completes; `14:09:59-14:10:24` side task `9011`
  completes; `14:10:27.945` container `109034` (`unlock_type=2` param `901102`) opens,
  children `12032/12041`.
- `14:11:37-14:14:39` dungeon `228001001001` enters; `14:14:39` returns city; `14:14:48`
  re-enters `228001001001`; `14:18:35` returns city.
- `14:15:38.315`, `14:16:28.964`, `14:17:27.647`, `14:17:31.933` evidence deductions
  (`10772`), case `3001` phases `30011102/12/22`; `14:18:23` publish (`10712`).
- `14:18:24.088` case `3001` publish completes main task `70100` (63 steps), team
  level 22->23 at `14:18:42.099`, and starts `70107/70113/70118/70123/70125`; `70113`
  finishes immediately from already-satisfied type-36 waits (`14:18:24.100-.260`);
  `14:18:24.088` award `770004x1200`; `14:18:51-14:20:19` enters/deep instance
  `259001001001` and returns.
- `14:20:28.520` end-of-city inventory state: 61 stacks (`11201003x69`, `12240001x53`,
  `11406001x49`, `11401001x8`, `21100001x21`, `21501037/8`, `21900076-80`, ...).
- `14:21:43.766` task `70107` completes; phase `30011131` at `14:21:43.766`;
  `14:21:45` guide `30104`; `14:24:46` subregion `100001001003` unlock;
  `14:24:57-14:25:23` battle `109100501` play `11130316` (26 s); `14:25:39.123`
  patrol kill `11130316`.

### Phase 4 — Abyss dungeon, final trial battle and interruption (14:25:46 - 14:43:42)

- `14:25:46` dungeon group `20601` unlock; `14:25:58-14:27:25` main task `11131801`;
  `14:27:38` group `20405` unlock; `14:27:41.508` dungeon `204051` enters (drop
  `337051`); `14:27:41-14:30:13.995` battle type 9 `100102005` play `204051`
  (114 s, key 274); `14:30:13.995` victory; `14:30:24.682` six equipment added
  (`71201032`, `71201163x2`, `71201162`, `71202162`, `71202031`).
- `14:30:24.682` generic get-reward business `22600` for `204051` returns money/team
  EXP/equipment via `22601` (team EXP `770004x150`); type_instance 13.
- `14:31:10-14:34:45` main task `11131001` (30 alternating steps); `14:32:08.252`
  urban memory `1010294` state 2; `14:32:15` compendium update; `14:34:55-14:35:29`
  battle `109100501` play `11130312` (34 s); `14:35:41.789` patrol kill `11130312`.
- `14:36:33.712` container `110101` children `13032/13041`; side-task completions;
  `14:37:14.872` guide `40014`; `14:37:14` main task `11130901` starts (step
  `1113090103` running at end); `14:37:17.614` `1114xxxx` task set starts;
  `14:37:17` side task completion wave unlocks 26 tasks.
- `14:37:22` battle type 9 `108111301` play `11130901` begins; `14:40:34.733` pauses;
  `14:40:37.695` `battle_result=4` (160 play_time, no monsters/empty vector3);
  pre-battle item uses `21207050x2`, `21206020`, `21206022x3`, `21206017`
  `14:40:45-14:41:24`; `14:41:31.826` same battle restarts and is still open at
  `14:43:42.283`; battle-log segments 1-27 every ~5 s; capture ends mid-battle.

## Gameplay activity index

| Activity / system | Session occurrences | Representative evidence |
|---|---|---|
| Login/character roster | 1 login, 13 characters | `12:40:08` `10001`; roster levels `1001 L9`, `1006 L11`, `1011 L10`, `1008 L20` |
| Map transitions / instances | 19 `10013` entries, complete `10014-10017-10015-10016` | Linhe 12:40:09; 209 12:57:20; dungeon 207004 13:17:45; 214 13:23:14; café 13:45:26; 267 13:53:57; 228 14:11:37 & 14:14:48; 259 14:18:51; dungeon 204051 14:27:41 |
| Main quest chain | 11005, 11006, 11007, 11008 (unfinished), 31001/31017, 41004, 70100, 70107/70118/70123/70125, 70127, 11131801, 11131001, 11130901 | completions at `13:03:27`, `13:09:29`, `13:26:35`, `14:18:24`, `14:21:43` |
| Side tasks | ~341 distinct task_type 2 IDs across session | 41014, 9021, 11211501, 91004, 9015, 9013, 11421201, 11213701, 31100, 31109, 9011, 11425000-2, 70101/2/3, 70104/5/9/30, 70110-13/31, 9011, 11421302 |
| Feature unlocks (`10913`) | 71 at login + 60/75/40/10/32 | Stealth Mode `12:57:28`; Scarlet Gambit `13:03:27`; unlock `10` `13:04:44`; unlock `32` `13:19:44` |
| Open-world combat/patrol | 19 battles; 7 patrol kills | battles listed below; `21502` kills 11210308, 11120703, 11410401, 11410705, 11110304, 11130316, 11130312 |
| Dungeons | 207004, 203061 x2, 204051 | rewards `13:19:44` and equipment `14:30:24`; 204051 victory `14:30:13` |
| Puzzles/minigames | coffee stage 33671001; urban memory x3; evidence case 1003/3001; puzzle reset states | coffee score 864 `13:45:53`; case 3001 publish `14:18:23`; maze `102050` not played |
| Collections/containers | 155 `20102` ops; 19 distinct cfg_ids | containers 102026, 109039, 106072, 109034, 110101; children spawns |
| Character progression | levels, breaks, talents, motives, equipment, constellation, compose | 1505/1013/1011/1001/1509 progress; break 1/2 on 1001; talents 6,7,1,2,3; motive refine 1->5 |
| Affinity/acquaintances | 13 entries, 14 claim exchanges, gifts/invites/couple actions | claims `12:40:41-12:42:03`; invite `12:41:19`; gift `12:41:33`; newcomer claim `13:44:27` |
| Activities/events | 11 activity rows; partner debut 1008 state 3; activity 1002 claim | `21701` list; 1002 task claim `13:20:28`; 1003 completed `13:09:00` |
| Expose/exploration | 194 requests / 188 responses; 6 subregion unlocks; 36 savepoints; 12 teleports | subregions 12:41:35, 12:52:01, 12:56:31, 13:04:04, 13:31:30, 14:24:46 |
| Time/weather | 18 `20014/20015`; 15 `20012/20013`; locks/slips | `cur_time 899` start; locks/unlocks throughout; final window before interruption |
| Guides/tutorials/newbie | many guide completions, newbie progress, claims | 40003, 30013, 40011, 40016, 10107, 40006, 30019, 10206 x9, 10208 x4, 30102, 40009, 10801, 11601, 40005, 30202, 30104, 40012, 40014 |
| Sign-in/achievements/mail/shops | sign-in days 1-3; 21 achievements/3 claims; 2 mails; 12 shop requests | shop requests 204, 402, 102x3, 112, 203, 115, 302x4 |
| Affinity rewards/trust | reward claim reason/source 65 | claim-all-unlocked `1004` level 2->3 |

## Official lifecycle findings by system

### Quests, unlocks and side tasks

- **Observed:** main task chain transitions are server-pushed through `10302` (update
  types 1 activate, 2 complete, 3 progress; 126/43/31 respectively across 157 task IDs).
  Side tasks are a large first-class population: initial `10301` snapshot contains 240
  processing tasks (12 task_type 1, **228 task_type 2**); across the session 341 distinct
  task_type 2 IDs and 56 task_type 1 IDs appear.
- Side-quest unlock waves are event-driven rather than only static `next_tasks`:
  `12:41:26` finishing `11241124`/`11251125` unlocks about 50 tasks; `12:53:41`
  finishing `11221122` unlocks 18; `14:37:17` finishing `11141114` unlocks 26.
- Case-to-task dependency observed: `14:18:23` publish case `3001` (`10712`), then
  `14:18:24` completes `70100` and sends new tasks `70107/70113/70118/70123/70125`
  (case `3001` task IDs). `70113` immediately completes from already-satisfied type-36
  waits at `14:18:24.100-.260`.
- `10315` task accept list includes finish/remove entries (type 2/4 at `12:41:22` for
  `31033` and `14:07:25` for `31109`), not only new unlocks.

### Reputation EXP and team/world progression

- **Observed values:** `10117` team-level progression matches extracted
  `P_TeamLevelTable.require_exp` (level 18->19 at exp 830->655, requires 975; 19->20 at
  1035->135, requires 1050; later levels consume `770004 x800` and `770004 x1200`).
- Side task completions grant **+20 team EXP** (`12:47:25`, `12:54:44`, `12:56:00`).
- Main/case/breakthrough sources: `13:03:27` task `11005` +800 and level 18->19;
  `13:13:22`/`13:14:01` +150 twice; `13:19:53` `31100` +200 and world level 1->2;
  `13:26:35` `11007` +800; `13:40:17`/`13:40:18` `70100` source 111 `770004x800` twice
  giving level 20->21->22; `14:09:10` `31109` +200; `14:18:24` case 3001 publish +
  `70100` finish +`770004x1200`; `14:30:24` `22600` business `204051` +`770004x150`;
  `14:36:33` side completions.
- **Inference / dependency:** team EXP is not only quest-main next-task drops; side task
  completion and business reward pipelines feed it. Current Tinsley only applies
  `story_floor` (1/3/6) and completed QuestMain drops, so side-task EXP is a confirmed
  missing source in the current implementation audit.

### Combat lifecycle

- 19 battles observed; 18 finish with `battle_result=1`; four battle types (1/2/4/5/9)
  and `20902` end info carries `block_id`, `play_time`, monster instance hashes, position,
  anti-cheat metadata.
- Representative end times/durations: type 1 `12:44:48-12:45:17` (19 s); type 2
  `12:52:51-12:53:18` (27 s); type 4 `12:59:28-13:01:40` (132 s, block
  `209001001001`, temp team `1004001`); type 2 `13:06:40-13:07:12` (32 s); type 9
  `13:12:45/13:13:31` (17/12 s); type 5 `13:17:55-13:19:17` (82 s, key 113); type 2
  `13:28:10-13:28:28` (18 s); `13:31:53-13:33:21` (88 s); `13:36:34-13:37:43` (69 s);
  `13:38:34-13:39:03` (29 s, team_type 6, temp team 1001/1003/1004); `13:47:37-13:48:14`
  (37 s); `13:50:41-13:51:21` (40 s, key 191); `14:01:14-14:01:45` (31 s); `14:24:57-14:25:23`
  (26 s); type 9 `14:27:41-14:30:13` (114 s, key 274); `14:34:55-14:35:29` (34 s);
  type 9 `14:37:22-14:40:37` result 4; same field restarted `14:41:31` still open at
  interruption.
- Battle-log `23800` reports character combat attributes (for example, character 1001
  value `19,831,378` at `12:52:52`); `20909` rows are opaque synchronized battle data
  keyed by `attr_id`.

### Dungeons

- **20306/203061** (13:12): unlock group, two type-9 battles, no reward list, `20206`
  type_instance 12 count 1->2.
- **207004** (13:17:45-13:19:44): entry, battle, finish rewards list with currencies/items/
  equipment, team level 1->2, group unlocks 20401-20408, world level 1->2.
- **204051** (14:27:41-14:30:13): entry, victory with no reward list, six equipment added
  at `14:30:24.682` via `22600/22601` business reward and team EXP.
- Dungeon entries use `20202` with drop group, `20207/20210` existing play IDs when
  resuming, `20208/20209` battle, `20205` finish rewards, `20211` groups.

### Collections, puzzles and minigames

- **Collections:** 155 `20102` operations; 19 distinct cfg IDs collected. Container
  examples and unlock dependencies:
  - `102026` (children 12010x5/12020x5/12031x4/12042x4) opens after side task `9021`
    via `unlock_type=2 param 902102` at `12:47:24.198`.
  - `109039` children 11010/11020/11030/11040 x11 at `13:06:25.905`.
  - `106072` children 13010x2/13020x2/13031/13042 at `13:49:18.415`; `3002` from battle
    `4100401` at `13:47:30.694`.
  - `109034` (`unlock_type=2 param 901102`) opens at `14:10:27.945` right after `9011`
    completion; children 12032/12041.
  - `110101` children 13032/13041 at `14:36:33.712`.
- **Puzzle interaction protocol (`22502-22507`):** type 0 finish states for task IDs
  `11121008`, `11211501`, `11421104`, `11213701`, `11411303`, `11421301`, `11421601`,
  `11421302`, `11131801`, `11131001`; type 1 reset-point states use `inst_id`
  `267001001001` with state `7012701/8080101` from `13:54:08` to `14:14:37`; `22506`
  deletes return result `4703`; states persist across city/instance transitions and
  reappear in `22503` after later map entries.
- **Wallborne Maze:** board `102050` appears in every `20101` already at `status=3`;
  no `20102/20103/20104` or `22504` operation touches it; no movable-ball evidence.
- **Coffee minigame:** stage `33671001` full lifecycle: info `13:45:21.868`, start
  `13:45:25.978`, café map `801001001001` at `13:45:26.139`, finish `13:45:53.406`
  score 864 with 3 stars `010203`, rewards `770002x20/20/10` new best, claim
  `13:46:02.635` -> `21100008x4000`.
- **Urban memory (`10812/10813`) x3:** `1010077` 12:54:03, `1010040` 13:09:10,
  `1010294` 14:32:08 -> state 2; `10821` item obtains x5; compendium updates at
  `13:45:18`, `13:48:53`, `13:49:12`, `14:07:03`, `14:32:15`.
- **Lock picking:** query-only evidence (`23960` level 1, pin quality 1, 4/5 pins,
  durability 100/100); no action packet, so not played.
- **Evidence board/case:** case `1003` phases `1003103 -> 1003104 -> 1003105`;
  case `3001` 20 clues `3001201-3001220` placed 13:30-14:17, deductions at 14:15:38/
  14:16:28/14:17:27/14:17:31 -> phases `30011102/12/22`; publish `14:18:24.088` with
  phase `300111220`; phase `30011131` at `14:21:43.766`.

### Character, equipment, motive and progression

- **Levels:** 1505->20 `12:49:13`; 1013->20 `12:49:19` (recycle `11201002x1`);
  1001->20 `12:50:11`; break 1 `13:14:41`; 1001->30 `13:14:44`; break 2 `13:21:15`;
  1509->20 `13:42:12`.
- **Talents:** nodes 6,7 `13:21:00/13:21:04`; nodes 1,2,3 `13:21:36/39/42`.
- **Newcomer 1509:** `10107` acquisition at `13:41:20.708` (inst
  `72583928519437703`), head icon `23916`, memoir event, `10206` `11051509`, `20166`
  motive `12053003` reason 3; motive equipped `13:42:19.530`; level 1->20 `13:42:22.245`.
- **Motive:** equips 12:48:59 (`1505`, motive `12036003`), 12:49:28 (`1013`);
  refine 1->5 `12:49:03` (`20154/20155`) removing four refine motives (`20167` reason 20)
  and re-adding (`20166` reason 20); level ups at 12:49:36/43/52 and 12:50:04.
- **Equipment:** `71201111-14` granted `13:19:44.787`, worn `13:20:05.217/349/481`;
  six more granted `14:30:24.682` (not worn in capture).
- **Team/world:** team level 18->19 `13:03:27`, ->20 `13:14:01`, ->21 `13:40:17`,
  ->22 `13:40:18`, ->23 `14:18:42`; world level 1->2 `13:19:53.896`.
- **Attributes:** `20807` at `12:50:14` for 1001 has source 2 Level, source 3 Motive,
  source 6 Buff (`MAXHP multi 1600`) before equipment; `20802` MAXHP `17,096,016` at
  L20 -> `19,890,192` after break -> `23,389,968` at L30; sub-equipment adds
  `total_add 1,764,000` then `3,528,000`, ATK multi `800 -> 1250 -> 1410 -> 1570`
  after talent nodes (`13:20:05-13:21:15`). These are direct observed checkpoints for
  attribute parity.

### Rewards and economy

- `10217` item award notifications: **181**; sources include 12 (79), 34 guide (15),
  65 (14), 27 (13), 104 (13), 7 (7), 10 (6), 9 (5), 112 (4), 3 (4), 16 (3), 67 (3),
  and lower counts. Top items: currency/`1 x386,200` (91 grants), `21100008 x33,792`,
  `770004 x5,200`, `770002 x875`, `11201003 x62`, `12230001 x46`, `11201002 x41`,
  `12220001 x29`, `11201001 x28`, `12240001 x26`, `11401001 x17`, `41030001 x15`.
- `10206` awards x3: `11041003` repeat -> `11801003` (`13:09:00.262`, source 10);
  `11051509` (`13:41:20.708`, source 3); `12053003` (`13:41:51.150`, source 3).
- Item uses `10213` x12: `60200004x6` (`13:41:01`), `60200001/2` (`13:41:20/51`),
  `60200009x4` (`13:43:40`), and pre-battle `21207050x2`, `21206020`,
  `21206022x3`, `21206017` (`14:40:45-14:41:24`).
- Currency `10404`: type1 `404,620 -> 555,370` (120 updates, min 374,580); type3
  `202 -> 1,057` (78); type6 constant 45,597; type17 `56,792 -> 48,392` (17).

### Acquaintances and affinity

- Initial list `22301` at `12:40:19.210`: 13 entries, all level 1 (exp 52/102).
- Trust reward claims `22308/22309` x14 from `12:40:42.070` to `13:44:27.197`:
  12 starting characters, `1004` twice (level 3), newcomer `1509`.
- Assistant positions: `1011` pos 1; `1505` pos 2 `12:41:51.658`; `1013` pos 5
  `12:41:57.672`. Invite `12:41:19.619` location `12100002`, scenario `883000`, `1004`.
- Gift `21900006` `12:41:33.221` raises `1004` to level 3; gift `21900013`
  `13:22:14.909` on `1013` exp 200; read stage x5, read intel `12:41:13.616`, read
  voice `12:41:15.023`; couple action `100000` at `13:44:42.230` and `13:45:08.561`
  on `1509`; rollback task `13:44:41.794`; memoir events x4.
- Observed push/result structure and counters include `22301` field 4 task gift quota list
  (character `1004`), field 5 daily invite remaining, and claim reward notifications using
  reason/source 65.

### Activities, events, open world and time

- `21701` x12 / `21702` x1 lists 11 activities: 1022, 1020 (type 9, feature_lock 49),
  1019, 1001, 1031, 1002, 1003 (completed state 4 at `13:09:00.262`), 1006 (requires
  11001), **1008 Partner Debut** (type 6, start `1790395200`, end `1799035199`, sort 85,
  feature_lock 17, state 3 throughout), 1010, 1011. No 1012 Red Rose row.
- `23200/23201` queried activity 1002 at `13:20:27/28`; claim task 10102
  `13:20:28` -> `21100001x10 + 21308001x2`. No other activity-task progress and no
  Partner Debut trial interaction.
- Open-world expose `20008/20009`: 194 requests / 188 responses across city subregions;
  `20025` region `100001001002` expose_count 1 at `12:45:17.573` -> 2 at `14:01:54.301`.
- Patrol kills `21502` x7: `11210308` 12:53:27, `11120703` 13:28:37, `11410401`
  13:33:58, `11410705` 13:38:02, `11110304` 13:48:22, `11130316` 14:25:39, `11130312`
  14:35:41; `cd_monsters` grows with these IDs. `21504` returns 313 clusters plus a leading
  empty placeholder every time; killed clusters are not removed from `21504`; cooldowns
  persist over 1 hour 27 minutes.
- Subregion unlocks `21204` x6: `100001002004` 12:41:35; `100001002001` 12:52:01;
  `100001002002` 12:56:31; `100001004002` 13:04:04; `100001004001` 13:31:30;
  `100001001003` 14:24:46. Wind road `11112702` `13:17:25`. Savepoints `20001` x36;
  teleports `20027` x12; `20010/20011` x4 (`11212401`, `11222402`, `11422401`,
  `11132401`).
- Time/weather `20014/20015` x18 and `20012/20013` x15: `cur_time 899 weather 4` at
  `12:40:16.986` progressing through `1156/3`, `1246/3`, `1436/2`, `21/2`, ...,
  `438/1`, `542/3`, `1041`, `1085`, `1020`, `1077`, `420/2`, `441/2`. Locks/unlocks
  observed repeatedly (`lock 1140` 13:26:54, unlock 13:29:23; `lock 1260` 13:29:28,
  unlock 13:39:35; `lock 1860` 13:39:36; unlock 420 13:44:43; etc.).
- Guide/tutorial completions and newbie progress explained in the activity index; other
  systems observed: achievements (`20454` x21, 3 claims), mail (10/11), shops `10402` x12,
  house/intel income (`12:42:44`), constellation (`22802`), compose (`21902` x11),
  store goods (`24052` x8), blind box/battle pass/month card queries.

## Newly discovered systems / evidence not previously documented

- **Task-driven container unlocks:** `unlock_type=2` with task param (`102026` -> task
  9021 param 902102; `109034` -> task 9011 param 901102); opening occurs immediately after
  task completion and spawns static child objects with `20103` status transitions.
- **Case-publish task startup:** case `3001` publish starts case `task_ids` that are not
  in QuestMain `next_tasks`; immediate type-36 wait completion for `70113`.
- **Team EXP side-task pipeline:** side tasks add +20 EXP and contribute to leveling
  alongside main tasks/business rewards; `22600/22601` generic business rewards for
  dungeon `204051` award money, EXP and equipment.
- **Patrol cooldown persistence:** `21501` `cd_monsters` and `21502` kill pushes; `21504`
  does not remove dead clusters and includes an empty placeholder entry.
- **Affinity level reset behavior:** observed character 1004 level 2 exp 380 at 12:41:13
  -> gift -> level 3 exp 310, consistent with per-level affinity exp rather than
  cumulative exp.
- **Coffee minigame full lifecycle:** `23500-23509` stage info/start/score/stars/reward/
  claim; urban memory `10810/10812/10813` and compendium updates.
- **Puzzle reset-state persistence:** `22504` type 1 states keyed by map instance and
  reset-point state IDs; `22506` returns 4703 and deletes state.
- **Expose region counts and wind roads:** `20019/20020`, `20023/20024`, `20025`,
  `21206/21207`, `21208`, `21209/21210`; wind road `11112702` unlock.
- **New protocol/business surfaces:** `22600/22601` generic business reward,
  `23970` world tree, `23400` intel, `23500` coffee, `10810` urban memory,
  `10850` newbie, `10930` compendium, `21150` daily mission, `24050` store,
  `20305` charge, `20550/24150` month cards, `20500` housing, `22100` abyss,
  `21600` horse track, `23960` lock picking, `23900` profile, `20751/20850` sign-in,
  `23930` level rewards, `23200` activities, `20202` dungeons.

## Cross-system dependencies

- **Reputation blocker (tester4):** team level requires task completion EXP; side
  task_type 2 population and case-publish task startup feed EXP; missing side-task/case
  handling blocks main-story reputation gate.
- **Task -> collection -> rewards:** side task completion unlocks containers via
  `unlock_type=2` task param; container child spawns and collection state become rewards
  and completion prerequisites for later tasks.
- **Quest -> feature unlock:** `11005` completion unlocks Scarlet Gambit (feature 40) and
  team level; `91004` unlocks Stealth Mode (60/75); `31100` unlocks team/world level.
- **Dungeon/breakthrough -> progression:** `207004` finish grants equipment, team level 2,
  groups 20401-20408 and world level 2; `204051` business reward grants equipment and EXP.
- **Combat -> patrol -> cooldown:** victorious patrol `20902/20903` triggers `21502` kill
  push and `21501` cooldown state; `21504` still lists all clusters; persistence across
  relog is not directly captured but cooldown persists across 1.5h session.
- **Affinity -> claim/gift/invite:** trust claim uses level/exp model; gift increments
  total gift count and can trigger story letter/memoir; invite increments invite counts
  and pushes info update; assistant/couple/read actions update roster fields.
- **Character/motive/talent/equipment -> attributes:** `20802/20807` and battle rows
  depend on level, break, motive, equipment, talent nodes, buffs, constellation; current
  Tinsley attribute model omits several sources.
- **Case publish -> tasks -> main progression:** case 3001 publish -> tasks 70107 etc ->
  `70100` completion -> team level 23.

## Evidence confidence and gaps

- **High confidence observed:** exact event timestamps, command IDs, task/case IDs,
  battle results/play IDs, map transitions, container/child IDs, inventory/currency
  transitions, count transitions, affinity claim sequences, and crash/recovery evidence.
- **Medium confidence inferred:** name-to-ID correlations from extracted tables
  (`p_mapdatatable`, `p_subregiontable`, `P_TeamLevelTable`) and player-facing meaning of
  some activity/task labels.
- **Not established:** full client-table schema/field diff 1.0.1.16 vs 1.0.1.21; exact
  official combat formula derivation from `20909` rows; Wallborne Maze movable-ball
  behavior; Partner Debut trial enemy composition; post-combat patrol despawn/respawn
  timing beyond >1h27m cooldown; affinity level table exact thresholds if not rechecked;
  reconnect/relog persistence.

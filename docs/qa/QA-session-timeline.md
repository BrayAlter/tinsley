# Reconstructed gameplay timeline — pre-Blueprint real-client session

Evidence: `captures/mitm-1798344133-2.timeline.json` (main), `captures/mitm-1798344016-1.timeline.json`
(pre-session), `captures/mitm-1798347086-3.timeline.json` (reconnect), `data/recorder.log`,
`data/tasks.json`, `data/collection.json`. Account tester5 UID <ROLE_ID_REDACTED>; client 1.0.1.16.

## Session envelope (wall clock +08, from recorder.log epoch tags)

| Session | File | Window (+08) | Events |
|---|---|---|---|
| 1 | `mitm-1798344016-1` | 12:00:16.603 – 12:01:06 | 222 (ends mid-battle, no leave) |
| 2 | `mitm-1798344133-2` | 12:02:13.114 – 12:50:13.873 | 12,027 (t_ms 0–2,880,267) |
| 3 | `mitm-1798347086-3` | 12:51:26.995 – 12:55:07 | 919 (reconnect, t_ms 0–220,439) |

recorder.log boundaries: line 20 (#1 open), 175 (#2 open), 4543–4545 (#2 closed),
4546 (#3 open). Timeline t_ms=0 for session 2 = 04:02:13.050648Z (aligned to 4,366
`[rec]` lines / 4,366 app events).

## Login and world entry

- Session 1: `CS_REQ_ACC_LOGIN 10001` @91 → `SC_RES_ACC_LOGIN`; `ROLE_LOGIN` @351;
  enter map 213001001001 type 2 @746, savepoint 17020017; bootstrap burst @7,773–7,842;
  task 11004 Crime at step **11004039**.
- Session 2: same map/savepoint @727–730; after `SC_FINISH_ENTER_MAP` @5,341 task 11004
  resumes at **11004041** (battle-interrupted state persisted).

## Quests (t_ms in session 2 unless noted)

- **11004 Crime**: S1 11004039→11004041 (battle); S2 11004041→11004073, action
  `1100407300` @189,170; finished 189,236 (12:05:22.236) → accept-info type 1
  30312/80109/80501/80726/80727/80729, 11009 advances to 11009011.
- **11009**: 11009010 @7,903, 11009011 @189,236 (`1100901100` acked **1202** @195,362),
  11009012 @195,265; removed 587,422 (12:12:00.422) → 11005 + 91004 start.
- **31004**: steps 003→028 (first @227,318, last @390,759), removed 390,866
  (12:08:43.866); reward granted; level 16/155→16/355.
- **91004**: 42 updates 587,422→1,785,848 (steps 91004001…91004037), removed 1,785,848
  (12:31:58.848) on map enter 100001002002; battle 4 (play 9100402602) at its core.
- **11005 Constabulary**: 11005001 @587,422 … 11005019 @1,267,058, 11005020 @1,796,546
  (`1100502000` **1202** @1,796,694); removed 1,796,693 (12:32:09.693) → feature 40,
  achievement 10106, level 18/270, accept-info 31106, 11006 starts.
- **11006**: 52 updates 1,796,692→2,421,371 (steps 11006001…11006046); finish 2,421,371
  (12:42:34) → 11007, 11008, 99962 all started.
- **11007**: 11007001 @2,421,371 … 11007012 @2,551,662, 110070120 @2,703,283
  (server-driven), 11007013…11007020; finish 2,744,823 (12:47:57.823).
- **11008 All Becomes Clear**: 1100775 @2,421,371 → 1100723 @2,558,783 … 1100763/65
  @2,703,208, finish 2,703,283 (12:47:16.283) → 1100701200 fires for 11007.
- **Side tasks**: 11214601 @830,408→1105 @895,231, removed 895,376; 11214502 @1,125,015
  →204 @1,125,199; 11221122 removed 1,114,617; 11425101 @2,048,544→102; 9015 @1,822,642
  →502; 9013 @2,073,796→302, removed 2,124,520; 11421201 @2,272,409→102, removed
  2,289,162; 9005 @755,248 (rollback 900501→9005103 @755,248→900502 @755,375);
  11210901 @977,870→103 @984,240, removed 2,240,499; 11120402 @239,466→202 @239,615;
  31106 accepted 1,796,692, present in accept-info RSP from 2,710,274.

## Maps (6 enters in session 2)

213001001001 type 2 @727; 100001001001 type 0 @189,170; 209001001001 type 2 @1,267,044;
100001002002 type 0 @1,785,775; 214001001001 type 2 @2,551,638; 100001001001 type 0
@2,703,239. S1: 213001001001 type 2 @746. S3: 100001001001 type 0 @779.

## Battles (5 uids; 4 in session 2)

| uid | field / type / play | enter | start | leave (result) |
|---|---|---|---|---|
| 1 | 1000105 / 2 / 21300301 | S1 16,821 | S1 16,854 | none in S1 (session ended) |
| 2 | 1000105 / 2 / 21300301 | 29,332 | 29,364 | 66,465 (12:03:19.465) result **1** |
| 3 | 108112101 / 9 / 11210901 | 984,331 | 985,801 (key 47) | 992,917 result **4** (play_time 6) |
| 4 | 1000103 / 4 / 9100402602 | 1,448,368 | 1,448,430 | 1,761,376 result **1** (play_time 140) |
| 5 | 1000106 / 2 / 21420101 | 2,194,850 | 2,194,942 | 2,240,431 result **1** |

Battle 3: `GET_BATTLE_DATA_REQ` key 47 @984,223 → `result:1` error @984,225 (attr 102
missing from battle_attributes.json; see QA-004).

## Temporary teams

Initial `cur_team` type 7 src 213001001001 team_id 10 tmp char 72230061938209429 (1004001),
using_member_slot 1. S2: del 95e5b9ffbc9ba78001 @189,251; add 72229984430187077 (1004001)
@1,267,072 (map 209, team_id 4). `CS_SET_TMP_TEAM_REQ {src 209001001001, src_ext 91004026}`
@1,448,644 → del c5c4dfa09c99a78001, add 72230159501131173/1005001,
72230836376713883/1005002, 72229942082327724/1005004, team_id 5, using_member_slot 1,
`character_temporary_liquid` 3 uids @1,448,658. `{src_ext 91004028}` @1,775,311 → del
three, add 72229984430187077/1004001, team_id 4 @1,775,324. Del c5c4dfa09c99a78001
@1,785,788; add 72230082253029956/1004001 @2,551,650; del c484a8d6889ca78001 @2,703,292.

## Collection (39 CS_COLLECTION_OPERATE, op 1, all answered)

- Gather nodes spawning 4 children: 105043 (tmpl 203→12010/12020/12032/12042) @845,447;
  105037 (200→11010/11020/11030/11040) @948,088; 109039 @2,103,582; 209011 @2,298,601.
- Singles status 3: 405001 @920,667, 405008 @945,013, 305100 @960,535, 405002 @1,151,627,
  405005 @2,460,778, 1301007 @2,064,588, 1301006 @2,064,781.
- Singles status 2: 200112003 @941,877, 200116019 @995,968, 200117002 @1,135,017,
  105047 @1,177,491, 400216036 @2,105,040, 400215002 @2,126,734, 400216032 @2,257,323,
  400213004 @2,260,148, 400216034 @2,263,640.
- Singles status 3: 100203004 @469,266, 100209006 @470,293, 200122005 @1,179,110.
- Urban memory observes 1010040/1010044/1010040/1010041 @2,391,407–2,406,817 (levels 4→6).
- Chests: template 200 boxes 105037 & 109039, template 203 container 105043, 209011 (301).

## Dungeon / encounter initialization

`CS_DUNGEONS_FULL_DATA` at 192,116; 1,794,246; 2,710,229; S3 8,430. Battle 3 entry chain
1121090100→103 → battle; S3 has 4 GET_BATTLE_DATA preloads (11110355, 11120301,
111304030300, 112604010300) keys 1–4 @12,705–13,497.

## Reactor / equipment (target_type 12) 2.55M–2.70M

110072600/601/602 (50092/50093/50094) acked 2,608,426; 2,615,962; 2,622,014 (order
602,600,601); 110072900 (30077) 2,626,908; 110073000 (50095) 2,637,506; 110073100
(30078) 2,645,252; 110073200 (50096) 2,657,156; 110073300 (30079) 2,658,166; 110073400
(50097) 2,688,453. Earlier 31004 type-12: 65080 @228,458 … 65079 @388,805.

## Lock picking

4 REQ/RSP (192,116→192,146; 1,794,246→1,794,315; 2,710,229→2,710,262; S3 8,428→8,471)
all `level 1, quality 1, count 4, durability 100, max 5/100`; no minigame play request.

## Savepoints / teleports

23 unlocks (12020013 @789,344 … 17020024 @2,462,736), 57 syncs; teleports CHECK 11112401
@584,303; UNLOCK 11222402 @1,248,469; UNLOCK 11422401 @1,873,121.

## Reputation (SC_PLAYER_LEVEL_DATA_NTF 10117)

390,866 16/155→16/355; 587,422 →**17**/330; 846,877 17/350; 953,131 17/360; 960,567
17/370; 1,796,693 →**18**/270; 2,106,012 18/280; 2,289,162 18/300; 2,359,359 18/310;
2,744,823 (12:47:57.823) → **19**/135 (first Lv 19); S3 `SC_PROFILE_FULL_DATA_RSP` @8,488
level 19.

## Unlocks after 2,703,283

2,710,274 accept-info RSP 26 type-1 tasks (+31106); 2,744,823 type-4 remove 11007,
updateType 1 new-task pushes 31001 (×2 duplicate), 31017, 41004, 70100, 99991; 4100400100
@2,745,363→step 41004002. Also unlock conditions @755,364 and @775,798 (+feature 51),
@2,744,823; features 60 @1,274,543, 40 @1,796,693, 10 @1,905,574; sub-regions
100001002001 @821,941, 100001002002 @1,227,901, 100001004002 @1,824,481; achievements
10105 @587,422, 10106 @1,796,693, 20504 @2,240,499, 10107 @2,744,823; guide steps 10504
@78,620, 40019 @239,508, 40013 @830,409, 40015 @1,125,017, 40016 @1,274,865, 10107 @1,336,195.

## Tracking and black screen (2.8M ms)

`CS_TASK_CANCEL_TRACK_REQ 31017` @2,829,677; `CS_TASK_TRACK_REQ 31017` @2,830,240;
`CS_TASK_GET_REQ 31017` @2,830,832 → `SC_TASK_GET_RSP {"tasks":[{"task":{}}]}` @2,830,833;
then 49.4 s until `CS_REQ_SET_SETTING` @2,880,265 → reply @2,880,267, close 12:50:13.873.
Earlier 2.70–2.80M: world skill tree 1004 @2,786,196, 1006 @2,793,320; affinity read
stages 2,806,310/2,807,334, reward 2,808,319; achievement claim 2,815,149.

## Session 3 (reconnect)

Letter 31150014 @109; map 100001001001 finish @5,783; bootstrap burst 8,426–8,490;
track 31017 @12,624, GET 31017 empty @12,673; mail count −1 @15,840; 3 side actions
111204020250 / 111118030350 / 112145020402 @21,941 (same as S2 @2,714,442); savepoint
sync 12020016 @22,662; markreads @29,914 and @156,427; cancel/track/get 31017
@158,578/159,834/160,486; last `CS_REQ_SET_SETTING` @220,178 (12:55:06.178). S3 task
list shows 31001, 31017, 41004, 70100, 99991, 99962 active; no 11004–11008, no 91004.

## Independently observed anomalies

- **HTTP-like reply latency** (see QA-007 doc): 1,861 pairs, 0 unanswered, p50 2.8 ms,
  p99 83 ms, max 92 ms — no delayed server ack.
- **7× result 1202** on `SC_TASK_ACTION_UPDATE`: 1100405400 @116,839; 1100405700 @128,965;
  1100901100 @195,362; 9100403501 @1,335,386; 1100502000 @1,796,694; 1100700800
  @2,535,017; 1100701000 @2,551,755 (barrier reject, answered 1–5 ms, client re-sends).
- `SC_GET_BATTLE_DATA_RSP result 1` key 47 @984,225; `SC_INTERACTSTATE_DEL_RSP result
  4703` ×3 @1,463,402, 2,289,163, 2,703,332.
- Battle uid 1 never closed in S1; S2 restarts at uid 2 same field/play.
- 112109010400 (fail_action, target 1015) acked progress 1 @995,633 but piece stayed at
  1121090103, no rollback to 1121090103's rollback step; task removed 2,240,499
  coincident with battle 5 leave.
- `SC_TASK_GET_RSP {"tasks":[{"task":{}}]}` @2,749,588, 2,830,833, S3 8,487/12,673
  (see QA-008/009 — root cause of black screen).
- Duplicate updateType-1 pushes: 31001 ×2 @2,744,823; duplicate first-step pushes for
  11005/11006/11007/11008 @587,422/1,796,692/2,421,371; same-t duplicates of
  `SC_CLEAR_BATTLE_DATA_RSP` and `SC_NTF_REDPOINT_UPDATE_NOTIFY`.
- Collection reset on map enter: `SC_COLLECTION_DATA_NTF` delete_uid 8fb44f8eb44f +
  status 1 for 1301007/1301006 @2,710,260 (they were status 3 at 2,064,629/2,064,819).
- Empty payload shapes: `SC_TASK_TRACK_DATA_RSP`/`SC_COLLECTION_GET_LIST` `{}` on
  interior maps; `SC_NPC_POS_RES {}`; `SC_MAIL_RECV_ALL_ATTACHMENTS {"mail_ids":[""]}`
  @2,769,073; `SC_MAP_GET_ALL_TARGETS {}`; `SC_COLLECTION_GET_LIST {}` @7,823/7,922.
- Ack→objective lag >250 ms only for multi-action steps (e.g. 1100405901 6.7 s;
  110072600/601/602 ~6 s; 1100701500/501 5.7/2.9 s; 9100401700 2.8 s; 9100402500 1.5 s)
  and server-driven chain steps (1100405400 @116,804; 1100405700 @128,932;
  1100701200 @2,703,283; 1100502000).

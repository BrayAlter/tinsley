# Protocol notes (verified against the shipped client)

Game build: package 1.0.1.0, script hotfix 1.0.1.16. Engine: UE 5.4, UnLua (Lua 5.4 bytecode).

## 1. Content layout

- Script layer: ~7,300 Lua 5.4 bytecode files (`ScriptBytecode/PC/*.luac`) inside the base
  script pak, with hotfix script paks (`...-Script_Release-*`) in the downloaded-package directory.
  Decompiles cleanly with unluac (Lua 5.4).
- Protocol schemas: ~146 `.proto` text files (`Content/Proto/{comm,cs}/*.proto`, package `msg`)
  shipped inside the main legacy pak (`pakchunk0-Project-*.pak`).
- `comm/cmd_id.proto` lists the complete command table (`EClientServerCmds`); the Lua script
  `ProtoMsgId` mirrors it (1,054 entries: `cmd` number -> protobuf message name).
- AES pak keys: main key plus per-pak dynamic keys (published by the community API archive).

## 2. Login flow (client side)

- `AuthRequired = CPPUtil.AuthRequired()`; config `Config/BaseVersion.ini [ClientVersion] IsAuth=True`
  selects HeSDK token login. With `IsAuth=False` the client shows an account/password dialog and sends
  `CS_Account_Login{userid, passwd, standalone, version, ...}` (cmd 10001).
- Dir request: HTTP GET to region `ServerUrl` (from the global URL service `query_client_url`),
  query params `app_id, channel_name, hei_token, channel_token, sTag, sBranch, version, auth_ver`.
  Response JSON (verified against the live directory service): top level is NOT the
  `ReqResult` envelope; it is
  `{ "Code": 0, "ErrorMsg": "", "server_info": [ { world_id, name, region, branch, tag, status, private, addr: { ip, port }, addrs: [...] } ], "auth_info": { "phone": "", "mail": "" } }`.
  A missing/non-zero `Code` makes the C++ NetCommon layer report a failed directory
  lookup ("Failed to retrieve the server list"). `status == 1` means selectable;
  `branch`/`tag` must match the client package (`1.0` / `Release`).
- After `SC_Account_Login{result=0, brief_role}`:
  - no role -> `CS_Create_Role{role_name, second_role_name}` (10005)
  - has role -> `CS_Role_Login{role_id}` (10007) -> `SC_Role_Login{result, game_svr_url, port, map_id, ...}`
  - then `CS_Enter_Map` (10013) / `CS_Fin_Enter_Map` (10015) / `SC_Map_Ready_Ntf` (10017).
- `CS_Schema_Info_Sync` (10024), `CS_Pak_Key_Query` (10031), `CS_Report_Time` (10051),
  `CS_Query_Time` (10053), `CS_Set_Language_Req` (10035) are sent around login.

### Gate frame layout (verified against a relayed live session and the live binary)

Every frame on the gate socket is:

```
[u8 msgType][u32 BE payloadLen][payload]
```

| msgType | direction | payload |
| --- | --- | --- |
| 1 | C->S | `u16 BE 1` + 32-byte client X25519 public key (34 bytes) |
| 2 | S->C | `u32 BE 0` + `u64 BE connid` + `u16 BE udpPort` + 32-byte server X25519 public key |
| 3 | C->S | ClientFinished: `u64 LE seq` + 4 zero bytes + AES-256-GCM ct + 16-byte tag |
| 4 | S->C | ServerFinished: `u32 BE EnmGateHandshakeCode` (0 = ok) + 16 zero bytes, sealed like msgType 3 |
| 5 | both | application data: sealed protobuf envelope (see below) |
| 6 | both | keepalive / heartbeat ack (sealed, can carry an empty or short body) |

Handshake v2, reversed from the live client memory (the shipping binary's code section is
unpacked at runtime):

- `shared = X25519(client_sk, server_pk)`
- `h = BLAKE2b-512(shared || client_pk || server_pk)`, `rx = h[0..32]`, `tx = h[32..64]`
- `transcript = BLAKE2b-256(clientHelloPayload || serverHelloPayload)`
- channel keys: `BLAKE2b-256(key = rx or tx, "silver-gate-v1/tcp" || transcript)` and
  `BLAKE2b-256(key = rx or tx, "silver-gate-v1/udp" || transcript)`
- AEAD: AES-256-GCM, nonce = `seq` as u64 LE followed by 4 zero bytes, AAD = the 5-byte frame
  header, plaintext starts with `u64 LE seq` + 4 zero bytes (the first 12 bytes are the nonce
  material, then the message).
- ClientFinished plaintext: `u32 BE 0` + 12 zero bytes. ServerFinished must start with
  `u32 BE 0` (`EnmGateHandshakeCode`), otherwise the client logs
  "tcp server finished carries a code outside EnmGateHandshakeCode".

TCP keepalive: the client sends an empty msgType 6 frame every 5 s. The server must answer with
msgType 6 frames carrying a 12-byte HB ack body (`u32 BE rttSvrMs` + `u64 BE ackMs`); an empty
answer makes the client log "tcp malformed HB ack reached game thread, len:0", and no answer at
all gives "hb ack missing" and drops the connection after about 20 s.

UDP channel:

- datagram: `[u64 BE connid][u64 LE counter][4 zero][AES-256-GCM ct + 16-byte tag]`,
  AAD = the 8-byte connid, nonce = counter LE + 4 zero bytes, `/udp` keys.
- client heartbeat: plaintext `[u8 2][u64 BE unixMs][8 zero]`, sent every 5 s.
- server ack: plaintext `[u8 3][u64 BE echoed unixMs][u64 BE server unixMs]` with the `s2c` UDP
  key and an incrementing counter.

Our server (`crates/tinsley-server/src/handshake.rs` + `gateway.rs`) implements the full
handshake, the sealed data channel, the UDP heartbeat ack and the application envelope.

### Application envelope (gate msgType 5)

```
field 1 (message) Header { 1: varint 1, 2: varint cmd, 3: varint 1 }
field 2 (bytes)   body = serialized protobuf message for cmd
```

Every client request has its response at `cmd + 1` (see `ProtoMsgId`). The server answers the
unhandled init requests with an empty body; sub-messages that the Lua indexes into must be
present (an absent sub-message decodes to nil, an empty one decodes to an empty table), while
repeated fields default to empty tables.

### Login and enter-world sequence (implemented)

1. `CS_Account_Login` 10001 -> `SC_Account_Login` 10002
2. `CS_Pak_Key_Query` 10031 -> `SC_Pak_Key_Ntf` 10032 (key payload is base64, not hex)
3. `CS_Create_Role` 10005 -> `SC_Create_Role` 10006 (role id 1000001)
4. `CS_Role_Login` 10007 -> `SC_Role_Login` 10008 (world host/port, map id, timezone, login id)
5. `CS_Set_Language_Req` 10035 -> `SC_Set_Language_Rsp` 10036
6. `CS_Enter_Map` 10013 -> `SC_Enter_Map` 10014, then `SC_Map_Ready_Ntf` 10017
7. `CS_Fin_Enter_Map` 10015 -> `SC_Fin_Enter_Map` 10016 (role info), then `SC_Map_Ready_Ntf` 10017
8. about 65 init data requests (settings, task list, characters, bag, battle pass, ...) each
   answered at `cmd + 1`
9. `CS_Init_Role_Gender_And_Name` 10020 -> `SC_Init_Role_Gender_And_Name` 10021

A role whose name is not initialised must be sent to the create-role map in `SC_Role_Login`:
`map_id = 900001001001` (P_MapDataTable row with ModuleType 38 = CreateRole, level
`/Game/Maps/WC/CreateRole/SP_CreateRole_P`). That map runs the prologue cutscene, the detective
select and the naming UI, then the client requests the next map. Sending the world map id
(101001001001) instead skips the whole flow and leaves the client in the world with no
character (HUD over a black scene). The client data tables are readable from
`Content/Paks/pakchunk0-BaseTableData-WindowsClient.pak` with the main pak key
(`p_mapdatatable.data` is a length-delimited protobuf: field 1 = schema, field 2 = rows).

## 3. Transport

- Custom plugin compiled into the main executable: TCP gate connection + UDP channel,
  "handshake v2", libsodium (X25519 + AEAD), AES-256-GCM data frames.
- Handshake sequence (client log strings):
  1. `SendClientHello` -> "tcp handshake v2 start, hasToken:<0|1>, timeoutSec:20"
  2. `OnPktServerHello` -> "tcp server hello ok, connid:<u64>, udpPort:<u16>, connType:1"
  3. "gate tcp keys installed"
  4. `OnPktServerFinished` -> "tcp handshake v2 done, connid:<u64>, reconnect:<0|1>"
  5. UDP worker to the same host:udpPort, "udp first heartbeat requested for implicit register",
     "gate udp channel installed".
- Application frame: `CSMsgPkg{ CSMsgHead{version, cmd, game_id}, bytes body }` (`cs_pkg.proto`),
  body = serialized message for `cmd`. UDP variant `CSUdpMsgPkg{ CSUdpMsgHead{cmd}, bytes body }`.
- Keepalive: heartbeat 20 s, disconnect 30 s, max message 1,024,000 bytes.

## 4. HTTP services

| Purpose | Endpoint pattern |
| --- | --- |
| Global URL service | `GET /query_client_url` -> region -> { AnnouncementUrl, GachaRecordUrl, HotUpdateUrl, ServerUrl, worlds[] } |
| Directory / server list | `GET <ServerUrl>` -> `{ server_info: [...] }` |
| Hot update manifest | `GET <HotUpdateUrl>/1.0/Release/queryversionres` |
| Notices | `GET <AnnouncementUrl>/1.0/Release` |
| Launcher package API | `launchServer/v2/launch/{checkUpdate,getGameDataV7,getMainPackageManifestV7,getLaunchChangelog}` |
| Account (HeSDK) | LYS-encrypted JSON (`/api/v3/safeLogin`, `/api/v3/fetchCurrentToken`) |

World IDs: ASIA 976, HMT 977, EU 978, NA 979, CN 975.

## 5. GM / commands

- Wire: `CSReqGM{ bytes cmd; repeated bytes params; }` (cmd 104), server pushes
  `CSNotifyGMText{ bytes text; }` (cmd 105); `GMDocItem{CMD, DESC, PARAM, EXAMPLE}` for help.
- Client Lua has GM handler modules (`s_CSM_G_GMCommand`, `GM_*Handlers`, `QAGM*`).

## 6. Story state: tasks, rewards, temporary teams

### Task state and recovery

- The story task (`P_TasksList_QuestMain`) is server driven: `SC_Task_List` carries the current
  step plus per-action progress, and the client reports progress with `CS_Task_ActionUpdate`
  (action id, task type, progress).
- A step completes when its authored actions are satisfied. Steps with necessary actions need all
  of them; a step whose actions are all optional needs every optional action reported, and a
  client that has already moved on (it reports an action that belongs to a later step) pulls the
  server step forward instead of leaving it behind.
- On login the saved step is re-synced from the saved action progress. A battle report step
  (`target_type 1001`) with no running battle rewinds to the nearest earlier step that starts the
  battle (`target_type 1014`), which matches the authored `rollback_step_when_fail` checkpoint.

### Quest rewards

- `P_TasksList_QuestMain.reward_id` is a drop id resolved through the drop tables (`FixedDrop`
  entries of the form `item=count`; `P_DropTable_System` and `P_DropTable_Mono` use the same
  encoding).
- Delivery on task completion: `SC_Item_Bag_Change_Ntf` (reason 9 = task, final item counts)
  followed by `SC_AWARD_SHOW_NTF` (type 2 = middle popup, source 9 = task). Every `ShowAwardInfo`
  needs `item_id` and `item_count`, and the item must exist in `P_ItemTable`, otherwise the client
  skips it without any visible error.
- When the task finishes on a map transition the client is still loading, so the popup opens
  behind the loading screen and looks like a missing reward. The server now queues award frames
  produced during a map enter and flushes them with the next client request.

### Temporary (story) teams

- Chain: `P_TaskPersistentTable_QuestMain` (SystemType 12 = AreaControl; its `id` is the
  `team_src` the client asks for) -> `ObjectParam` = `P_TmpTeamTable.ID` -> `TmpCharacters` =
  `P_TmpCharacterTable.ID` -> `CharacterID` plus `GenderAdaptiveType` (1 = the player's own
  detective, 2 = the partner).
- The client asks with `CS_Set_Tmp_Team_Req` and expects `SC_TmpCharacter_Add_Ntf` before
  `SC_Set_Tmp_Team_Rsp`; the temp container uses `team_id = 0`.
- Attributes: the client applies the per-member `attrib_data` of the team reply
  (`cur_team.attrib_data`, `s_CSM_PDD_TeamData.lua`) and that is what the character container
  uses. The flat develop base there pins the character to level 1 stats; the training group
  profile (level, gear, motive, talent) reproduces the live numbers.
- Profiles live in `data/temporary_characters.json`. Only the four prologue characters are
  derived so far; any other team logs `temp char <id> has no attribute profile`.

## 7. Open questions

- Attribute profiles for story temporary characters beyond the prologue: the level and break
  scaling alone does not reproduce the live values (develop 7056 x level-40 scale 3724 gives
  26,276,544 MAXHP against a real 43,524,744), so the equipment refine, motive, talent and
  constellation chains still have to be recovered before those teams can be served correctly.
- Case and side quests: they run on their own task types and persistent tables, and their reward
  claims are none of the story flow.
- Unlock gating: `P_UnlockConditionTable`, `P_UnlockFeatureTable` and `P_GlobalEventFinish_Unlock`
  are evaluated from task progress, but every feature mapping still needs checking against the
  live client behaviour.
- `server_info` record fields: `world_id`, `name`, `region`, `branch`, `tag`, `status`, `private`,
  `addr {ip, port}` are read by `ServerDirScheduler`/`ServerSelectionData`; live shape confirmed.
- How the client resolves `Config/BaseVersion.ini` (pak vs loose override) -> patch-pak test.
## 8. What a live session shows (prologue to chapter 1)

Recorded from a real account with the gate recorder, from login to the opening of the first
chapter. These are the shapes the server has to produce, not guesses.

### Battle

- `20900 CS_ENTER_BATTLE {battle_field_id, battle_play_id, battle_type}` opens the fight; the
  answer `20901 SC_ENTER_BATTLE` carries `battle_uid`, `random_seed` and echoes the field and type.
- `20906 CS_START_BATTLE` is echoed by `20907` with the same uid.
- The fight is **client authoritative**. The client keeps sending `23800 CS_BATTLE_LOG_REPORT`
  about every five seconds with `segment_id` counting up, a `start_frame`/`end_frame` window, an
  `events` list and a `state` block holding every character's attribute snapshot. Events seen:
  `skill_cast`, `attack_hit`, `add_buff`, `add_affix`, `deactive_affix`, `summon_spawn`,
  `parry_success`, `attribute_mutations`, `battle_end`.
- The server answers only `23801 SC_BATTLE_LOG_REPORT {battle_uid, segment_id}`. It sends no
  damage, no monster state and no verdict; the closing `battle_end` event in the last segment is
  what ends the fight. `23802/23803` is a verification feature toggle query.
- Consequence for this server: issuing a uid and a seed, echoing the segment id and granting the
  step reward when `battle_end` arrives is the whole battle contract.

### Achievements

- `20454 SC_ACHIEVEMENT_COMPLETE_NOTIFY {achievement_id, progress, finish_time}` is pushed the
  moment a condition trips, not pulled. Three of them landed during the prologue fight.
- `20452 CS_ACHIEVEMENT_CLAIM_REWARD` sends `all_achievement_ids` as **hex strings**
  (for example `a6b902`), not as numbers. The answer `20453` echoes the same list, and is
  preceded by `10404 SC_MONEY_UPDATE {amount 5, type 3}` and
  `10217 SC_AWARD_SHOW_NTF {item 770002 x5, source 16, type 1}`. One claim per achievement, in
  order, and the popup comes from `10217`.

### Story rewards

- A finished step pays out as a burst: `10404 SC_MONEY_UPDATE`, then
  `10212 SC_ITEM_BAG_CHANGE_NTF` (`reason 112` for a prologue completion) and
  `10217 SC_AWARD_SHOW_NTF` for the popup.

### Temporary teams

- `10132 CS_SET_TMP_TEAM_REQ {team_src {src, src_ext}, team_type}` and its answer
  `10133 SC_SET_TMP_TEAM_RSP`. During the prologue the source moved from the partner group to the
  main pair.
- An empty `team_src` clears the team, and the answer then carries the owned character's own base
  (`7056000` MAXHP). That is how the game hands control back to your character when the prologue
  ends, and it is the signal this server needs to do the same.

### Progress plumbing

- Savepoints: `20000 CS_SAVEPOINT_UNLOCK {savepoint_id}` answered by `20001`. The chapter
  transition unlocks one, a side area unlocks another.
- Unlock bursts: `10912 SC_UNLOCK_CONDITION_UPDATE_NTF` carries a packed hex blob and
  `10913 SC_UNLOCK_FEATURE_UPDATE_NTF` a list of `feature_id`s, both pushed together when a
  milestone lands.
- Map entry: `10013` request, `10014` answer, `10017` map ready, `10015` client finished,
  `10016` finished.
- Map entry: `10013` request, `10014` answer, `10017` map ready, `10015` client finished,
  `10016` finished.

The full index of that session, the same events in order and one payload per state-changing
command, is in [SESSION-PROLOGUE.md](SESSION-PROLOGUE.md).

## 9. A fresh account through the first quest


From a second recording, this one starting at role creation and running into the second
story quest. These are the systems that only appear on a new account.

### Naming and the starting detective

- `10022 CS_CHECK_TEXT {event_type 1, text}` is sent before committing a name; `10023`
  echoes it. The client only commits once the check comes back.
- `10020 CS_INIT_ROLE_GENDER_AND_NAME {gender, language_id, role_name, second_role_name}`
  sets both names at once. `10021` echoes them and adds `name_code`.
- Right after that `10107 SC_CHARACTER_NEWCOMER_NTF {newcomer {character_id, inst_id,
  level 1}}` grants the starting detective: the first choice gives `1001`, the other `1002`.
  The same notification is the only permanent character unlock channel; temporary story
  characters still use `23302`/`23303`. Further `10107` pushes (1006, 1011) arrive during
  the first quest, so an unlock is not a temp character just because it happens mid quest.

### Levels

- Character level up: `10103 CS_CHARACTER_LEVEL_UP {inst_id, items [{item_id 11201003,
  count 1}]}` answered by `10104 {current_data {character_id, inst_id, level, exp}}`.
- Player and team level: `10117 SC_PLAYER_LEVEL_DATA_NTF {before_list, update_list}` with
  `{team_level, team_exp, world_level_cur, world_level_max}` on each side. It is pushed on
  every exp change, and it is where the level belongs rather than in `10008`.

### Guides and tutorial popups

- `22408/22409 CS_ROOKIE_GUIDE_EVENT_MODIFY_REQ {guide_id, index_completed ["01"]}` echoes
  as `event_complete_info`.
- `22402/22403 CS_ROOKIE_GUIDE_STEP_COMPLETE_REQ {guide_id 1001}` answers
  `{guide_info {guide_id, is_guide_complete true}}`.
- `21303/21304 CS_REQ_READ_GUIDE {guide_id packed}` returns a `{guide_id, state}` list, and
  `10914/10915` plays a feature unlock animation for a `feature_id`.

### Mail and events

- `20600 CS_MAIL_GET_LIST` carries `from_mail_id` (field 1, `uint32`) and signed
  `count` (field 2, `int32`; negative values use the proto3 negative varint
  encoding). A missing count keeps the legacy full-sync behavior.
- `20601 SC_MAIL_GET_LIST`: `count < 0` returns the full available mailbox with
  response `count = -1` (the initial append sync). `count >= 0` returns at most
  `count` mails with id strictly below `from_mail_id`, sorted descending by id,
  echoing `from_mail_id` and the positive count. An empty positive page is
  valid and is what sets the stock client's `IsGetAllOldMails` flag; for
  example `from_mail_id = 1, count = 20` when the oldest mail id is 1 returns
  `count = 20` with zero mails. Never answer a paged request with a full
  `count = -1` list again; doing so makes the stock client append duplicate
  `MailList` entries.
- Mail entries carry persisted `open` (field 7, from `MailState.read`) and
  `has_rcv_attach` (field 11, from `MailState.claimed`). `20601` listing records
  returned ids as delivered. Static ids 1 to 7 remain unchanged; admin mail
  from `blueprint/mail.json` starts at id 1000; Welcome Mail uses ids from
  `900000000`.
- `20612 SC_MAIL_ADD_DEL_NTF {add_mails, del_mail_ids}` announces only newly
  delivered ids (login push and live internal notify push update `delivered`;
  repeated notify returns empty). It does not modify previously claimed state.
- `20602/20603` marks one mail read and persists `read` plus `delivered`.
- `20604 CS_MAIL_RECV_ONE` / `20605 SC_MAIL_RECV_ONE`: a new claim returns
  result 0, marks the mail claimed/open, persists `mail_<account>.json`, and
  emits reward frames once. An available already-claimed mail is classified
  internally as official result `3900`
  (`ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV`) but is answered on the wire with
  idempotent success result `0`, no reward frames, and the mail id; the stock
  client maps every result except `3901` to toast `1010400018` and
  `NoEnoughRoom = true`, which caused the misleading inventory-space message.
  Missing mail stays `3901` (`ENM_TEXT_MAIL_NOT_FOUND`); other codes pass
  through unchanged. `claim_mail_items` never grants an id already present in
  `MailState.claimed`.
- `20608`/`20609` deletes read mail using the tracked read state; `20606/20607`
  deletes one mail; `20610 {}` collects all unclaimed attachments at once and
  answers `20611 {result, mail_ids}` containing only newly claimed ids,
  followed by the reward trio. A repeat Claim All returns success with an
  empty `mail_ids` list and grants nothing.
- Per-account `mail_<account>.json` holds `claimed`, `deleted`, `delivered`,
  and `read`; it is the authoritative claim state for both regular Sparrow
  Post mail and Welcome Mail. A process-wide mail state lock serializes list,
  read, claim, delete, delete-all-read, claim-all, and live push building so
  concurrent dispatch and claim operations cannot lose flags or emit stale
  pushes.
- Sign-in: `20755 SC_SIGNIN_ACTIVITY_POP` carries the event and its per-day reward table at
  login, `20751/20752` returns the data for one `activity_id`, and `20753/20754` claims it,
  answering `{activity_id, day, reward_items}`.

### Free roam

- Disguised monsters: `20008 CS_EXPOSE_GET_MONSTER_LIST {subregion}` answers
  `20009 {npcgroup_data [{npc_group_id, battle_list [{battle_id, weight}]}]}`. The subregion
  is the key that selects the group table. Expose counters are `20023/20024` and `20025`.
- Intel risk: `23400/23401 {risk_capacity, risk_value}`, pushes on change with
  `23402 {risk_value, risk_capacity, full_recover_time}` and `23409 {total_intel_coin_earned}`.
- World collectibles and chests: `20102 CS_COLLECTION_OPERATE {uniq_id, op 1}` answers
  `20103 {collection_item {uniq_id, status 2}}`; `20104 SC_COLLECTION_DATA_NTF` lists the
  placed objects with `{uniq_id, cfg_id, block_id, location, rotation, from_id, from_type,
  status, status_time}`.
- Lock picking minigame: `23960/23961` carries `{info {level, pin_info {count, durability,
  max_count, max_durability, quality}}}`.

### Profile card

- `23914 CS_PROFILE_CHANGE_DISPLAY_CHARACTERS_REQ` sends the chosen characters as packed
  inst ids and `23915` returns `{display_character_list [{character_id, inst_id, level}]}`.
- `23916 SC_PROFILE_HEAD_ICON_UNLOCK_NTF {unlocked_head_icon_list packed}` unlocks icons.

### Taking the next quest

- `10318 CS_TASK_GET_REQ {task [{task_id, task_type}]}` answers `10319 {tasks [{task {task_id,
  task_type, current_step {step_id, actions}}}]}`, with `10316/10317` for accept conditions
  and `10315` as the accept notification.

The full index of this session is in [SESSION-RETURN.md](SESSION-RETURN.md).
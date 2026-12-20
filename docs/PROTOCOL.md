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

### Gate frame layout (verified against a relayed live session)

Every TCP frame on the gate socket is:

```
[u32 LE msgType][u16 LE len][u8 code][payload of len-2 bytes]      (total = 5 + len)
```

| msgType | direction | code | payload |
| --- | --- | --- | --- |
| 1 | C->S | 1 | 32-byte client X25519 public key |
| 2 | S->C | 1 | `u32 0` + `u64 BE connid` + `u16 BE udpPort` + 32-byte server X25519 public key |
| 3 | C->S | 0 | `u64 BE seq` + `u16 0` + 33 bytes (ClientFinished, AEAD) |
| 4 | S->C | 0 | `u64 BE seq` + `u16 0` + 36 bytes (ServerFinished, AEAD) |
| 5 | C->S | 0 | `u64 BE seq` + `u16 0` + AEAD (larger proto/data message) |
| 6 | both | 0 | `u64 BE seq` + `u16 0` + 16 bytes + inner structure (data frames) |

Live exchange: hello -> server hello (`tcp server hello ok, connid, udpPort, connType:1`) ->
`gate tcp keys installed` -> ClientFinished -> ServerFinished (`tcp handshake v2 done, connid,
reconnect:0`) -> client opens UDP to the same host:udpPort (`udp first heartbeat requested for
implicit registration`) -> `gate udp channel installed`. The first encrypted frame from the
client is 50 bytes total (msgType 3). KDF labels found in the binary: `silver-gate-v1/tcp` and
`silver-gate-v1/udp` (AES-256-GCM via libsodium, X25519 keys, 12-byte nonce space).

Our server (`crates/tinsley-server/src/handshake.rs` + `gateway.rs`) answers the client hello
with its own keypair and the client accepts it ("tcp server hello ok, connid:..., udpPort:40000,
connType:1", "gate tcp keys installed"); the key derivation for the AEAD frames is still being
matched offline against the captured ClientFinished frame.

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

## 6. Open questions

- Exact gateway handshake v2 wire format, KDF and frame layout (Ghidra analysis of the
  gateway plugin code in progress).
- `server_info` record fields: `world_id`, `name`, `region`, `branch`, `tag`, `status`, `private`,
  `addr {ip, port}` are read by `ServerDirScheduler`/`ServerSelectionData`; live shape confirmed.
- How the client resolves `Config/BaseVersion.ini` (pak vs loose override) -> patch-pak test.
- Minimal server message set for role login -> enter map -> open world.

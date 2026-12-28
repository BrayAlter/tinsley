//! Minimal protobuf helpers for the gate app messages.
//!
//! App messages (gate msgType 5, plaintext after channel decryption) are an
//! envelope:
//!   field 1 (message) : header { 1: varint (1), 2: varint cmd id, 3: varint (1) }
//!   field 2 (bytes)   : body (the protobuf message for that cmd id)
//!
//! Cmd ids come from `comm/cmd_id.proto` in the game protos.

pub const CMD_CS_ACCOUNT_LOGIN: u32 = 10001;
pub const CMD_SC_ACCOUNT_LOGIN: u32 = 10002;
pub const CMD_CS_CREATE_ROLE: u32 = 10005;
pub const CMD_SC_CREATE_ROLE: u32 = 10006;
pub const CMD_CS_ROLE_LOGIN: u32 = 10007;
pub const CMD_SC_ROLE_LOGIN: u32 = 10008;
pub const CMD_CS_PAK_KEY_QUERY: u32 = 10031;
pub const CMD_SC_PAK_KEY_NTF: u32 = 10032;
pub const CMD_CS_SET_LANGUAGE_REQ: u32 = 10035;
pub const CMD_SC_SET_LANGUAGE_RSP: u32 = 10036;
pub const CMD_CS_SCHEMA_INFO_SYNC: u32 = 10024;
pub const CMD_SC_SCHEMA_INFO_SYNC: u32 = 10025;
pub const CMD_CS_ACCOUNT_INFO_QUERY_REQ: u32 = 10029;
pub const CMD_SC_ACCOUNT_INFO_QUERY_RSP: u32 = 10030;
pub const CMD_CS_ENTER_MAP: u32 = 10013;
pub const CMD_SC_ENTER_MAP: u32 = 10014;
pub const CMD_CS_FIN_ENTER_MAP: u32 = 10015;
pub const CMD_SC_FIN_ENTER_MAP: u32 = 10016;
pub const CMD_SC_MAP_READY_NTF: u32 = 10017;
pub const CMD_CS_TASK_LIST: u32 = 10300;
pub const CMD_SC_TASK_LIST: u32 = 10301;
pub const CMD_CS_ITEM_BAG_GET_LIST: u32 = 10210;
pub const CMD_SC_ITEM_BAG_GET_LIST: u32 = 10211;
pub const CMD_SC_ITEM_BAG_CHANGE_NTF: u32 = 10212;
pub const CMD_SC_AWARD_SHOW_NTF: u32 = 10217;
pub const CMD_CS_TASK_TRACK_DATA_REQ: u32 = 10320;
pub const CMD_SC_TASK_TRACK_DATA_RSP: u32 = 10321;
pub const CMD_CS_HOUSE_INFO_REQ: u32 = 20500;
pub const CMD_SC_HOUSE_INFO_RSP: u32 = 20501;
pub const CMD_CS_NPC_POS_REQ: u32 = 24460;
pub const CMD_SC_NPC_POS_RES: u32 = 24461;
pub const CMD_CS_UNLOCK_DATA_GET: u32 = 10910;
pub const CMD_SC_UNLOCK_DATA_GET: u32 = 10911;
pub const CMD_SC_UNLOCK_CONDITION_UPDATE_NTF: u32 = 10912;
pub const CMD_SC_UNLOCK_FEATURE_UPDATE_NTF: u32 = 10913;
pub const CMD_CS_UNLOCK_FEATURE_PLAY_ANIMATION_REQ: u32 = 10914;
pub const CMD_SC_UNLOCK_FEATURE_PLAY_ANIMATION_RSP: u32 = 10915;
pub const CMD_CS_DAILY_MISSION_QUERY: u32 = 21150;
pub const CMD_SC_DAILY_MISSION_QUERY: u32 = 21151;
pub const CMD_CS_INIT_ROLE_GENDER_AND_NAME: u32 = 10020;
pub const CMD_SC_INIT_ROLE_GENDER_AND_NAME: u32 = 10021;
pub const CMD_CS_IDLE_STATE_REPORT_REQ: u32 = 20017;
pub const CMD_SC_IDLE_STATE_REPORT_RSP: u32 = 20018;
pub const CMD_CS_REQ_CHARACTER_LIST: u32 = 10101;
pub const CMD_SC_RES_CHARACTER_LIST: u32 = 10102;
pub const CMD_CS_CHARACTER_TEAMS: u32 = 10120;
pub const CMD_SC_CHARACTER_TEAMS: u32 = 10121;
pub const CMD_CS_CHARACTER_CUR_TEAM_REQ: u32 = 10149;
pub const CMD_SC_CHARACTER_CUR_TEAM_RSP: u32 = 10150;
pub const CMD_CS_OUTSIDE_ATTRIB_QUERY: u32 = 20800;
pub const CMD_SC_OUTSIDE_ATTRIB_QUERY: u32 = 20801;
pub const CMD_CS_OUTSIDE_ATTRIB_DETAILS_QUERY_REQ: u32 = 20806;
pub const CMD_SC_OUTSIDE_ATTRIB_DETAILS_QUERY_RSP: u32 = 20807;
pub const CMD_CS_TASK_TRACK_REQ: u32 = 10322;
pub const CMD_SC_TASK_TRACK_RSP: u32 = 10323;
pub const CMD_CS_TASK_CANCEL_TRACK_REQ: u32 = 10324;
pub const CMD_SC_TASK_CANCEL_TRACK_RSP: u32 = 10325;
pub const CMD_CS_SET_TMP_TEAM_REQ: u32 = 10132;
pub const CMD_SC_SET_TMP_TEAM_RSP: u32 = 10133;
pub const CMD_CS_TMP_CHARACTER_LIST_REQ: u32 = 23300;
pub const CMD_SC_TMP_CHARACTER_LIST_RSP: u32 = 23301;
pub const CMD_SC_TMP_CHARACTER_ADD_NTF: u32 = 23302;
pub const CMD_SC_TMP_CHARACTER_DEL_NTF: u32 = 23303;
pub const CMD_CS_ENTER_BATTLE: u32 = 20900;
pub const CMD_SC_ENTER_BATTLE: u32 = 20901;
pub const CMD_CS_LEAVE_BATTLE: u32 = 20902;
pub const CMD_SC_LEAVE_BATTLE: u32 = 20903;
pub const CMD_CS_START_BATTLE: u32 = 20906;
pub const CMD_SC_START_BATTLE: u32 = 20907;
pub const CMD_SC_PLAYER_ATTR_UPDATE_NTF: u32 = 10205;
pub const CMD_CS_GET_BATTLE_DATA_REQ: u32 = 20908;
pub const CMD_SC_GET_BATTLE_DATA_RSP: u32 = 20909;

/// Default world map id (the Lua falls back to this when SC_Role_Login.map_id is 0).
pub const WORLD_ID: u32 = 976;
pub const WORLD_MAP_ID: u64 = 101_001_001_001;

/// Create-role map (P_MapDataTable row 900001001001, ModuleType 38 CreateRole,
/// LevelPath /Game/Maps/WC/CreateRole/SP_CreateRole_P). A role whose name is
/// not initialised logs into this map so the client runs the prologue,
/// detective select and naming flow.
pub const CREATE_ROLE_MAP_ID: u64 = 900_001_001_001;

pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

pub fn put_tag(out: &mut Vec<u8>, field: u32, wire: u8) {
    put_varint(out, ((field as u64) << 3) | wire as u64);
}

pub fn put_varint_field(out: &mut Vec<u8>, field: u32, v: u64) {
    if v == 0 {
        return; // proto3 default
    }
    put_tag(out, field, 0);
    put_varint(out, v);
}

/// Write a varint field even when its value is zero. Proto3 normally omits
/// default values, but the client distinguishes an absent oneof value from an
/// explicit zero (missing `PlayerAttr.value` crashes g_NetWorkManager.lua).
pub fn put_varint_field_always(out: &mut Vec<u8>, field: u32, v: u64) {
    put_tag(out, field, 0);
    put_varint(out, v);
}

pub fn put_bytes_field(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    put_tag(out, field, 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Write a packed repeated varint field (proto3 default for repeated scalars).
pub fn put_packed_varints(out: &mut Vec<u8>, field: u32, values: &[u64]) {
    if values.is_empty() {
        return;
    }
    let mut data = Vec::new();
    for &v in values {
        put_varint(&mut data, v);
    }
    put_tag(out, field, 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(&data);
}

/// Like `put_bytes_field` but keeps an empty submessage on the wire. Some
/// client readers index fields of embedded messages directly and crash with
/// "attempt to index a nil value" when the message was omitted.
pub fn put_bytes_field_always(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    put_tag(out, field, 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Write a length-delimited field even when its payload is empty. Needed for
/// sub-messages the client indexes into: an absent sub-message decodes to nil,
/// while an empty one decodes to an empty table.
pub fn put_empty_msg_field(out: &mut Vec<u8>, field: u32) {
    put_tag(out, field, 2);
    put_varint(out, 0);
}

pub fn get_varint(buf: &[u8], i: &mut usize) -> Option<u64> {
    let mut r = 0u64;
    let mut s = 0u32;
    loop {
        let b = *buf.get(*i)?;
        *i += 1;
        r |= ((b & 0x7f) as u64) << s;
        if b & 0x80 == 0 {
            return Some(r);
        }
        s += 7;
        if s > 63 {
            return None;
        }
    }
}

/// One decoded field: (field number, wire type, varint value or bytes).
pub enum Field<'a> {
    Varint(u32, u64),
    Bytes(u32, &'a [u8]),
}

pub fn parse_fields(buf: &[u8]) -> Vec<Field<'_>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < buf.len() {
        let key = match get_varint(buf, &mut i) {
            Some(k) => k,
            None => break,
        };
        let field = (key >> 3) as u32;
        let wire = (key & 7) as u8;
        match wire {
            0 => match get_varint(buf, &mut i) {
                Some(v) => out.push(Field::Varint(field, v)),
                None => break,
            },
            1 => {
                if i + 8 > buf.len() {
                    break;
                }
                i += 8;
            }
            2 => {
                let len = match get_varint(buf, &mut i) {
                    Some(l) => l as usize,
                    None => break,
                };
                if i + len > buf.len() {
                    break;
                }
                out.push(Field::Bytes(field, &buf[i..i + len]));
                i += len;
            }
            5 => {
                if i + 4 > buf.len() {
                    break;
                }
                i += 4;
            }
            _ => break,
        }
    }
    out
}

pub fn field_bytes<'a>(fields: &[Field<'a>], num: u32) -> Option<&'a [u8]> {
    fields.iter().find_map(|f| match f {
        Field::Bytes(n, b) if *n == num => Some(*b),
        _ => None,
    })
}

pub fn field_varint(fields: &[Field<'_>], num: u32) -> Option<u64> {
    fields.iter().find_map(|f| match f {
        Field::Varint(n, v) if *n == num => Some(*v),
        _ => None,
    })
}

/// Decoded app envelope.
pub struct Envelope<'a> {
    pub cmd: u32,
    pub body: &'a [u8],
}

pub fn parse_envelope(pt: &[u8]) -> Option<Envelope<'_>> {
    let fields = parse_fields(pt);
    let hdr = field_bytes(&fields, 1)?;
    let hf = parse_fields(hdr);
    let cmd = field_varint(&hf, 2)? as u32;
    let body = field_bytes(&fields, 2).unwrap_or(&[]);
    Some(Envelope { cmd, body })
}

/// Build an app envelope with the given cmd and body.
pub fn build_envelope(cmd: u32, body: &[u8]) -> Vec<u8> {
    let mut hdr = Vec::new();
    put_tag(&mut hdr, 1, 0);
    put_varint(&mut hdr, 1);
    put_tag(&mut hdr, 2, 0);
    put_varint(&mut hdr, cmd as u64);
    put_tag(&mut hdr, 3, 0);
    put_varint(&mut hdr, 1);
    let mut out = Vec::new();
    put_bytes_field(&mut out, 1, &hdr);
    put_bytes_field(&mut out, 2, body);
    out
}

/// SC_Account_Login (10002).
pub fn sc_account_login(userid: &[u8], world_id: u32, timestamp: i64, role_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    // 1 result = 0 (success, omitted)
    put_varint_field(&mut b, 2, 0); // connect_identify_id
    put_varint_field(&mut b, 3, world_id as u64);
    if timestamp != 0 {
        put_tag(&mut b, 5, 0);
        put_varint(&mut b, timestamp as u64);
    }
    // brief_role { role_id }: the client uses this as the current role id
    // from login onwards (official captures always carry it).
    let mut br = Vec::new();
    put_varint_field(&mut br, 1, role_id);
    put_bytes_field(&mut b, 6, &br);
    put_bytes_field(&mut b, 8, userid);
    b
}

/// SC_Account_Login result code `ENM_TEXT_SDK_LOGIN_TOKEN_WRONG` (1805) from
/// `comm_macro.proto`. The stock client treats any non-zero result as a login
/// failure: `s_Login_Login_SystemV1:LoginRet` logs the failure, then
/// `OnLoginDone` disconnects and aborts the login instead of entering the
/// game (official gates also answer 1805 when a probe lacks a valid SDK
/// token). Used as the generic refusal for an unsafe account name.
///
/// G2 unresolved result-code mapping: the observed client/capture evidence
/// only verifies that any non-zero result aborts login, not which specific
/// codes the official gate uses for invalid credentials, inactive accounts or
/// an active second session. G2 database-mode login refusals therefore all
/// reuse this single generic 1805 value (no oracle distinguishing unknown
/// user, wrong password, suspended account or rejected second login). Update
/// this mapping only if captures/verification establish distinct codes.
pub const LOGIN_RESULT_REFUSED: u64 = 1805;

/// G2 database-mode login refusal alias: every refusal uses the generic
/// non-zero code until result-code mapping is verified (see
/// [`LOGIN_RESULT_REFUSED`]).
pub const LOGIN_RESULT_DB_REFUSAL_GENERIC: u64 = LOGIN_RESULT_REFUSED;

/// SC_Account_Login (10002) refusal: a non-zero result in field 1 and no
/// success fields (no connect id, world id, brief_role or userid echo).
/// `result == 0` is coerced to `LOGIN_RESULT_REFUSED` so a refusal can never
/// encode as success.
pub fn sc_account_login_refusal(result: u64) -> Vec<u8> {
    let mut b = Vec::new();
    let code = if result == 0 { LOGIN_RESULT_REFUSED } else { result };
    put_varint_field(&mut b, 1, code);
    b
}

/// SC_Pak_Key_Ntf (10032): one packet of key entries, is_finished, result 0.
pub fn sc_pak_key_ntf(entries: &[(i64, &[u8])], is_finished: bool) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, key) in entries {
        let mut e = Vec::new();
        put_bytes_field(&mut e, 2, key);
        put_varint_field(&mut e, 3, *id as u64);
        put_bytes_field(&mut b, 1, &e);
    }
    if is_finished {
        put_varint_field(&mut b, 2, 1);
    }
    b
}

/// SC_Create_Role (10006): result 0, brief_role { role_id }.
pub fn sc_create_role(role_id: u64) -> Vec<u8> {
    let mut br = Vec::new();
    put_varint_field(&mut br, 1, role_id);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &br);
    b
}

/// SC_Role_Login (10008).
pub fn sc_role_login(url: &[u8], port: i32, map_id: u64, tz_offset: i32, login_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, url);
    if port > 0 {
        put_varint_field(&mut b, 3, port as u64);
    }
    put_varint_field(&mut b, 5, map_id);
    put_varint_field(&mut b, 6, 1); // today_first_login
    // 9 is_inited_name: omitted (= false) so a fresh role runs the prologue,
    // character select and naming flow (CS_Init_Role_Gender_And_Name).
    if tz_offset != 0 {
        put_tag(&mut b, 10, 0);
        put_varint(&mut b, tz_offset as i64 as u64);
    }
    put_varint_field(&mut b, 11, login_id);
    b
}

/// SC_Set_Language_Rsp (10036): result 0, echo the language.
pub fn sc_set_language_rsp(language: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, language);
    b
}

/// SC_Schema_Info_Sync (10025): result 0, login_id.
pub fn sc_schema_info_sync(login_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, login_id);
    b
}

/// SC_Enter_Map (10014): result 0, role_id, map_id, map_info.
/// current_gametime/weather come from the persisted world clock rather than
/// fixed defaults so Time adjustment survives map transitions.
/// SC_GameTime_Slip_Ntf (20007): story-scripted advance-to minute + weather.
pub fn sc_gametime_slip_ntf(slip_to_time: u32, cur_weather: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, slip_to_time as u64);
    put_varint_field(&mut b, 2, cur_weather as u64);
    b
}

pub fn sc_enter_map(role_id: u64, map_id: u64, world_time: u32, weather: u32) -> Vec<u8> {
    let mut mi = Vec::new();
    put_varint_field(&mut mi, 1, world_time as u64); // current_gametime (minutes)
    put_varint_field(&mut mi, 2, weather as u64); // weather
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, role_id);
    put_varint_field(&mut b, 3, map_id);
    put_bytes_field(&mut b, 5, &mi);
    b
}

/// SC_Fin_Enter_Map (10016): result 0, role_id, map_id, role_info, world_map_id.
/// `stamina` and `stamina_fulltime_ms` are player_attr attr 3 / attr 4 (official
/// 10016 evidence: 240 / 0 at full, live balance / completion epoch-ms after spend).
/// `global_conf` contains the config-backed `RoleInfo.global_conf#3`
/// (`GlobalConf`) fields for Vitality display; an empty slice omits the
/// submessage (fail-closed when the authored config is unavailable).
#[allow(clippy::too_many_arguments)]
pub fn sc_fin_enter_map(
    role_id: u64,
    map_id: u64,
    role_name: &[u8],
    second_role_name: &[u8],
    gender: u64,
    named: bool,
    savepoints: &[u64],
    current_savepoint: u64,
    teleports: &[u64],
    task_data: &[u8],
    level: (u32, u32, u32, u32),
    money: &[(u32, u64)],
    stamina: u32,
    stamina_fulltime_ms: u64,
    global_conf: &[(u32, u64)],
    world_map_id: u64,
    last_location: Option<[i32; 3]>,
    born_pos_type: u32,
    name_code: i32,
) -> Vec<u8> {
    let mut base = Vec::new();
    put_varint_field(&mut base, 1, role_id);
    put_bytes_field(&mut base, 2, role_name);
    // 4 gender: the client picks the main detective and the partner NPC from
    // this (GetCurrentMainCharacterID / GetCurrentFamilyCharacterID).
    if gender != 0 {
        put_varint_field(&mut base, 4, gender);
    }
    // 6 role_name_inited: false until the player finishes naming, so the
    // client starts the create-role flow (prologue, detective select, naming).
    if named {
        put_varint_field(&mut base, 6, 1);
    }
    if !second_role_name.is_empty() {
        put_bytes_field(&mut base, 12, second_role_name);
    }
    put_varint_field(&mut base, 13, name_code as u64);
    // 5 player_attr: account stamina/other summary shown in the map enter UI.
    for (ty, val, is64) in [
        (2u32, 0u64, false),
        (3u32, u64::from(stamina), false),
        (4u32, stamina_fulltime_ms, true),
    ] {
        let mut a = Vec::new();
        put_varint_field(&mut a, 1, ty as u64);
        if is64 {
            // Official 10016 encodes value_int64 = 0 explicitly (wire field 4).
            put_varint_field_always(&mut a, 4, val);
        } else {
            // Official 10016 encodes value_uint32 = 0 explicitly (wire field 3).
            put_varint_field_always(&mut a, 3, val);
        }
        put_bytes_field_always(&mut base, 5, &a);
    }
    // 10 level_data (PlayerLevelData): team_level/team_exp are the reputation
    // (adventure) level shown on the main menu. The client looks the level up
    // in P_TeamLevelTable and the menu init fails when level_data is missing.
    let mut ld = Vec::new();
    put_varint_field(&mut ld, 1, level.0 as u64); // world_level_max
    put_varint_field(&mut ld, 2, level.1 as u64); // world_level_cur
    put_varint_field(&mut ld, 3, level.2 as u64); // team_level
    put_varint_field(&mut ld, 4, level.3 as u64); // team_exp
    put_bytes_field(&mut base, 10, &ld);
    // 11 money list, matching the live map-enter snapshot.
    for &(mt, amount) in money {
        if amount == 0 {
            continue;
        }
        let mut m = Vec::new();
        put_varint_field(&mut m, 1, mt as u64);
        put_varint_field(&mut m, 2, amount);
        put_bytes_field_always(&mut base, 11, &m);
    }
    let mut ri = Vec::new();
    put_bytes_field(&mut ri, 1, &base);
    // 3 global_conf (RoleInfo.global_conf = GlobalConf). The client's
    // g_NetWorkManager.lua OnEnterMapFinishRsp copies this block into
    // NetWorkManager.ServerGlobalConfig, which drives the Vitality
    // current/cap/regen display. Only config-backed stamina fields (3
    // stamina_regen_max, 4 max_stamina, 5 stamina_regen_interval) are
    // emitted; unrelated GlobalConf members are neither copied from
    // recordings nor invented. The resulting partial block is safe because
    // every omitted field the client reads has an explicit fallback
    // (satiety_limit `or 200`, default_character -> 1001, and
    // max_silver_creature_cost/num defaulted to 15/6 by NetWorkManager).
    // Keep this nested under role_info (outer 10016 field 3 is map_id).
    if !global_conf.is_empty() {
        let mut gc = Vec::new();
        for &(field, value) in global_conf {
            put_varint_field(&mut gc, field, value);
        }
        if !gc.is_empty() {
            put_bytes_field(&mut ri, 3, &gc);
        }
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, role_id);
    put_varint_field(&mut b, 3, map_id);
    put_bytes_field(&mut b, 4, &ri);
    // 5 unlocked savepoints, 6 last logout location (zero vector), 7 current
    // savepoint, 9 task data, 11 unlocked teleport points: official sends
    // these so the savepoint and teleport menus are populated on map enter
    // (s_CSM_LP_SavePoint / s_CSM_LP_TeleportPoint read them from 10016).
    for sp in savepoints {
        if *sp != 0 {
            put_varint_field(&mut b, 5, *sp);
        }
    }
    if let Some(loc) = last_location {
        put_vec3_int(&mut b, 6, loc);
    } else {
        put_bytes_field_always(&mut b, 6, &[]);
    }
    if current_savepoint != 0 {
        put_varint_field(&mut b, 7, current_savepoint);
    }
    if born_pos_type != 0 {
        put_varint_field(&mut b, 8, born_pos_type as u64);
    }
    if !task_data.is_empty() {
        put_bytes_field(&mut b, 9, task_data);
    }
    // Official 10016.world_map_id is the host world map id: the same as map_id
    // for an ordinary world, and the player's last host map/sub-region while
    // inside an instance. The client uses this field to choose the Leave
    // destination (s_MP_MP_MindPalaceSystem / s_CSM_WR_EnterMapCore).
    put_varint_field(&mut b, 10, if world_map_id != 0 { world_map_id } else { map_id });
    for tp in teleports {
        if *tp != 0 {
            put_varint_field(&mut b, 11, *tp);
        }
    }
    b
}

/// SC_Map_Ready_Ntf (10017). The client's s_CSM_WR_EnterMapCore / SavePoint
/// handlers read the unlocked savepoints, teleports and born position from this
/// notification. Without them the first map enter and every return from an
/// instance spawn the player at (0,0,0) and leave the city unloaded.
pub fn sc_map_ready_ntf(
    map_id: u64,
    last_location: Option<[i32; 3]>,
    current_savepoint: u64,
    born_pos_type: u32,
    savepoints: &[u64],
    teleports: &[u64],
    rotation_y: Option<i32>,
) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, map_id);
    if let Some(loc) = last_location {
        put_vec3_int(&mut b, 3, loc);
    }
    if current_savepoint != 0 {
        put_varint_field(&mut b, 4, current_savepoint);
    }
    if born_pos_type != 0 {
        put_varint_field(&mut b, 5, born_pos_type as u64);
    }
    let sp: Vec<u64> = savepoints.iter().copied().filter(|x| *x != 0).collect();
    put_packed_varints(&mut b, 6, &sp);
    let tp: Vec<u64> = teleports.iter().copied().filter(|x| *x != 0).collect();
    put_packed_varints(&mut b, 7, &tp);
    if let Some(y) = rotation_y {
        let mut rot = Vec::new();
        put_varint_field(&mut rot, 2, y as i64 as u64);
        put_bytes_field(&mut b, 9, &rot);
    }
    b
}

/// SC_Init_Role_Gender_And_Name (10021): echo the chosen gender and names back
/// with all result codes 0 (success).
pub fn sc_init_role_gender_and_name(gender: u64, role_name: &[u8], second_role_name: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    if gender != 0 {
        put_varint_field(&mut b, 1, gender);
    }
    put_bytes_field(&mut b, 3, role_name);
    put_bytes_field(&mut b, 5, second_role_name);
    put_varint_field(&mut b, 7, 1001); // name_code (numeric tag)
    b
}

/// SC_Task_List (10301): result 0, task_data = empty PlayerTaskData
/// (processing_tasks / finished_tasks decode to empty lists).
pub fn sc_task_list() -> Vec<u8> {
    let mut b = Vec::new();
    put_empty_msg_field(&mut b, 4);
    b
}

/// SC_Daily_Mission_Query (21151): result 0, data = DailyMissionData with
/// mission_list_data and reward_data present (empty lists).
pub fn sc_daily_mission_query() -> Vec<u8> {
    let mut data = Vec::new();
    put_empty_msg_field(&mut data, 2); // mission_list_data
    put_empty_msg_field(&mut data, 3); // reward_data
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &data);
    b
}

/// SC_Unlock_Data_Get (10911): result 0, repeated unlock_condition_list
/// (satisfied condition ids) and repeated unlock_feature_list
/// (UnlockFeatureData { feature_id, is_read }).
pub fn sc_unlock_data_get(conditions: &[u32], features: &[(u32, bool)]) -> Vec<u8> {
    let mut b = Vec::new();
    let conds: Vec<u64> = conditions.iter().map(|&c| c as u64).collect();
    put_packed_varints(&mut b, 2, &conds);
    for &(fid, is_read) in features {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, fid as u64);
        if is_read {
            put_varint_field(&mut e, 2, 1);
        }
        put_bytes_field(&mut b, 3, &e);
    }
    b
}

/// 10912: newly satisfied unlock conditions. Official encodes the repeated
/// uint32 field 1 as packed varints.
pub fn sc_unlock_condition_update(conditions: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    let vals: Vec<u64> = conditions.iter().map(|&c| c as u64).collect();
    put_packed_varints(&mut b, 1, &vals);
    b
}

fn put_vec3_int(out: &mut Vec<u8>, field: u32, v: [i32; 3]) {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, v[0] as i64 as u64);
    put_varint_field(&mut b, 2, v[1] as i64 as u64);
    put_varint_field(&mut b, 3, v[2] as i64 as u64);
    put_bytes_field_always(out, field, &b);
}

/// SC_Npc_Pos_Res (24461) and SC_Patrol_Monster_Pos_Res (21504):
/// result 0, repeated { id, pos, rot } entries with fixed-point x100 integers.
/// Leading placeholder used by SC_Patrol_Monster_Pos_Res (21504): official
/// decodes it as `{pos:{}, rot:{}}` (both sub-messages present but empty).
/// An entirely empty entry decodes without `rot`, causing the client Lua
/// `s_BW_NPCM_NPCMonster_ServerData.lua` to throw "attempt to index a nil
/// value (field 'rot')" while entering the world.
pub fn put_pos_rot_placeholder(out: &mut Vec<u8>, field: u32) {
    let mut e = Vec::new();
    put_vec3_int(&mut e, 2, [0, 0, 0]);
    put_vec3_int(&mut e, 3, [0, 0, 0]);
    put_bytes_field_always(out, field, &e);
}

pub fn put_pos_rot_entries(out: &mut Vec<u8>, entries: &[(u64, [i32; 3], [i32; 3])]) {
    for &(id, pos, rot) in entries {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id);
        put_vec3_int(&mut e, 2, pos);
        put_vec3_int(&mut e, 3, rot);
        put_bytes_field_always(out, 2, &e);
    }
}

pub fn sc_npc_pos_res(npcs: &[(u64, [i32; 3], [i32; 3])]) -> Vec<u8> {
    let mut b = Vec::new();
    put_pos_rot_entries(&mut b, npcs);
    b
}

pub fn sc_patrol_monster_pos_res(monsters: &[(u64, [i32; 3], [i32; 3])]) -> Vec<u8> {
    let mut b = Vec::new();
    put_pos_rot_entries(&mut b, monsters);
    b
}

/// SC_House_Info_Rsp (20501): result 0, empty house_list, house_sys_info
/// present (fresh property system at level 1, no houses owned yet).
pub fn sc_house_info_rsp() -> Vec<u8> {
    let mut sysinfo = Vec::new();
    put_varint_field(&mut sysinfo, 1, 1); // level
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 3, &sysinfo);
    b
}

/// SC_Task_Track_Data_Rsp (10321): repeated TaskTrackData
/// { world_map_id, task { task_id, task_type } }.
pub fn sc_task_track_data_rsp(tracked: &[(u32, u32, u64)]) -> Vec<u8> {
    let mut b = Vec::new();
    for &(task_id, task_type, world_map_id) in tracked {
        let mut t = Vec::new();
        put_varint_field(&mut t, 1, task_id as u64);
        put_varint_field(&mut t, 2, task_type as u64);
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, world_map_id);
        put_bytes_field(&mut e, 2, &t);
        put_bytes_field(&mut b, 1, &e);
    }
    b
}

fn put_cmd_item(out: &mut Vec<u8>, field: u32, items: &[(u32, u32)]) {
    for &(item_id, count) in items {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, item_id as u64);
        put_varint_field(&mut e, 2, count as u64);
        put_bytes_field(out, field, &e);
    }
}

/// SC_Item_Bag_Get_List (10211): result 0, repeated CmdItem { item_id, item_num }.
pub fn sc_item_bag_get_list(items: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_cmd_item(&mut b, 1, items);
    b
}

/// SC_Item_Bag_Change_Ntf (10212): reason, repeated CmdItem (final counts).
pub fn sc_item_bag_change_ntf(reason: u32, items: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, reason as u64);
    put_cmd_item(&mut b, 2, items);
    b
}

/// SC_Award_Show_Ntf (10217): repeated ShowAwardInfo { item_id, item_count },
/// type (EnmAwardShowType), source (EnmItemReason).
pub fn sc_award_show_ntf(items: &[(u32, u32)], show_type: u32, source: u32) -> Vec<u8> {
    let flagged: Vec<(u32, u32, bool)> = items.iter().map(|&(i, c)| (i, c, false)).collect();
    sc_award_show_ntf_flags(&flagged, show_type, source)
}

/// 23916 SC_Profile_Head_Icon_Unlock_Ntf: repeated unlocked_head_icon_list.
pub fn sc_profile_head_icon_unlock(ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    for &id in ids {
        put_varint_field(&mut b, 1, id as u64);
    }
    b
}

/// 10217 with optional per-item `is_new` (field 3), matching official
/// 1797940676 #1006 where the first Motive reward carries is_new true.
pub fn sc_award_show_ntf_flags(items: &[(u32, u32, bool)], show_type: u32, source: u32) -> Vec<u8> {
    let mut b = Vec::new();
    for &(item_id, count, is_new) in items {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, item_id as u64);
        put_varint_field(&mut e, 2, count as u64);
        if is_new {
            put_varint_field(&mut e, 3, 1);
        }
        put_bytes_field(&mut b, 1, &e);
    }
    put_varint_field(&mut b, 2, show_type as u64);
    put_varint_field(&mut b, 3, source as u64);
    b
}

// ---------------------------------------------------------------------------
// Characters and teams (SC_RES_CHARACTER_LIST 10102, SC_CHARACTER_TEAMS 10121)
// ---------------------------------------------------------------------------

/// Characters a fresh role owns: only the gender-matched main detective
/// (male = Hugin 1002, female = Munin 1001; the client's create-role naming
/// screens default to those names). More characters come from story/gacha.
pub const MAIN_CHARACTER_ID_MALE: u32 = 1002;
pub const MAIN_CHARACTER_ID_FEMALE: u32 = 1001;

pub fn main_character_id(gender: u64) -> u32 {
    // EnmGender: 1 = male, 2 = female
    if gender == 2 {
        MAIN_CHARACTER_ID_FEMALE
    } else {
        MAIN_CHARACTER_ID_MALE
    }
}

/// The other detective (the blood relative / story partner).
pub fn sibling_character_id(gender: u64) -> u32 {
    if gender == 2 {
        MAIN_CHARACTER_ID_MALE
    } else {
        MAIN_CHARACTER_ID_FEMALE
    }
}

/// Base attribute values sent for the main character (Attr_Enum: 101 MAXHP,
/// 102 ATK, 103 DEF, 104 crit chance, 105 crit damage, 1001 HP, 1150/1151
/// permanent liquid, 1153 level).
// Attribute ids and constants taken from the official server's
// SC_Outside_Attrib_Query reply (captured with the MITM relay):
// 101 MAXHP, 102 ATK, 103 DEF, 104 crit chance, 105 crit damage,
// 113 body-part break rate, 1164 pursue break DEF, 1149 liquid absorb rate,
// 1204/1205 abnormal crit, 1001 HP, 1150 permanent liquid, 1153 level.
const BASE_ATTRIBUTES: &[(u32, u64)] = &[
    (101, 7_056_000),
    (102, 428_000),
    (103, 347_000),
    (104, 500),
    (105, 5000),
    (113, 10000),
    (1149, 10000),
    (1164, 1_000_000),
    (1204, 500),
    (1205, 5000),
    (1001, 7_056_000),
    (1150, 0),
];

/// SC_Outside_Attrib_Query (20801): result 0, repeated PBCharacterAttribData.
/// Instance id of an owned character. The live server gives every character
/// instance a 64-bit id that is distinct from the small character id; keeping
/// them equal makes the client skip its "team changed" branch and then read a
/// field the server never sends (`team_data.characters`), which black screens
/// the teams menu.
/// Reverse of `owned_inst_id`: the character id behind an instance id.
pub fn owned_character_id(inst: u64) -> Option<u32> {
    let base = 7_362_406_472_674_000_000u64;
    if inst >= base && inst - base <= u64::from(u32::MAX) {
        Some((inst - base) as u32)
    } else {
        None
    }
}

pub fn owned_inst_id(character_id: u32) -> u64 {
    7_362_406_472_674_000_000u64 + character_id as u64
}

pub fn sc_outside_attrib_query(inst_ids: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0); // result
    for &id in inst_ids {
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, id);
        // Temporary characters (e.g. 1011001) use their training-group profile
        // instead of the develop base.
        match crate::attributes::temp_attributes(id as u32) {
            Some(rows) => {
                for a in rows {
                    let mut e = Vec::new();
                    put_varint_field(&mut e, 1, a.attrib_type as u64);
                    put_varint_field(&mut e, 2, a.total_base.max(0) as u64);
                    put_varint_field(&mut e, 3, a.total_multi.max(0) as u64);
                    put_varint_field(&mut e, 4, a.total_add.max(0) as u64);
                    put_bytes_field(&mut d, 2, &e);
                }
            }
            None => {
                for &(ty, base) in BASE_ATTRIBUTES {
                    let mut e = Vec::new();
                    put_varint_field(&mut e, 1, ty as u64);
                    put_varint_field(&mut e, 2, base);
                    put_bytes_field(&mut d, 2, &e);
                }
            }
        }
        put_bytes_field(&mut b, 2, &d);
    }
    b
}

/// SC_Outside_Attrib_Details_Query_Rsp (20807): result 0, inst_id, repeated
/// PBAttribDetailDataElem {
///   attrib_type = 1,
///   sources = 2 [{ attrib_source = 1, total_base = 2, total_multi = 3, total_add = 4 }]
/// }. The client's 20806 detail panel builds every displayed base/advanced
/// attribute from this reply; the overview uses 20801/20802 instead.
pub fn sc_outside_attrib_details_query_rsp(
    inst_id: u64,
    details: &[crate::attributes::AttrDetailRow],
) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, inst_id);
    for d in details {
        let mut de = Vec::new();
        put_varint_field(&mut de, 1, d.attrib_type as u64);
        for s in &d.sources {
            let mut se = Vec::new();
            put_varint_field(&mut se, 1, s.attrib_source as u64);
            put_varint_field(&mut se, 2, s.total_base.max(0) as u64);
            put_varint_field(&mut se, 3, s.total_multi.max(0) as u64);
            put_varint_field(&mut se, 4, s.total_add.max(0) as u64);
            put_bytes_field_always(&mut de, 2, &se);
        }
        put_bytes_field_always(&mut b, 3, &de);
    }
    b
}

/// CharacterData: inst_id, character_id, level, exp, break_level, motive, skin.
pub fn character_data(inst_id: u64, character_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, inst_id);
    put_varint_field(&mut b, 2, character_id as u64);
    put_varint_field(&mut b, 3, 1); // level
    b
}

/// SC_Character_List_Rsp (10102): result 0, repeated CharacterData list.
pub fn sc_character_list(ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    for &id in ids {
        put_bytes_field(&mut b, 2, &character_data(owned_inst_id(id), id));
    }
    b
}

/// GemSlotData from `cs_character_team.proto`: slot 1..=MAX_GEM_SLOTS,
/// gem_itemid, and EnmGemStatus (0 EMPTY, 1 VALID, 2 INVALID).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct GemSlot {
    pub slot: u32,
    pub item_id: u32,
    pub state: u32,
}

/// `EnmSizeLimit.MAX_GEM_SLOTS` / P_GemGlobalConfig MaxGemPerCharacter = 3
/// (see recon/scripts_src/s_CSM_PDD_GemData.lua `_initGemConfig`,
/// `_canApplyGemData`).
pub const MAX_GEM_SLOTS: u32 = 3;

/// Equipped gems per team member, keyed by member `inst_id`. Members without
/// an entry (or with an empty list) emit no `gem_slots` field at all, keeping
/// the exact pre-gem wire shape.
pub type TeamGems = std::collections::BTreeMap<u64, Vec<GemSlot>>;

fn gem_slot_bytes(g: &GemSlot) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, g.slot as u64);
    put_varint_field(&mut b, 2, g.item_id as u64);
    put_varint_field(&mut b, 3, g.state as u64);
    b
}

fn team_member_with_gems(
    slot: u32,
    inst_id: u64,
    character_id: u32,
    gems: &[GemSlot],
) -> Vec<u8> {
    let mut m = Vec::new();
    put_varint_field(&mut m, 1, slot as u64);
    put_varint_field(&mut m, 2, inst_id);
    put_varint_field(&mut m, 3, character_id as u64);
    for g in gems {
        if g.item_id == 0 || g.slot == 0 {
            continue;
        }
        put_bytes_field(&mut m, 4, &gem_slot_bytes(g));
    }
    m
}

fn team_member(slot: u32, inst_id: u64, character_id: u32) -> Vec<u8> {
    team_member_with_gems(slot, inst_id, character_id, &[])
}

/// TeamData: team_id, name, repeated TeamMemberData (member_slot_id starts at 1).
fn team_data(team_id: u32, ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, team_id as u64);
    for (i, &cid) in ids.iter().enumerate() {
        put_bytes_field(&mut b, 3, &team_member((i + 1) as u32, cid as u64, cid));
    }
    b
}

/// TeamData with explicit (inst_id, character_id) members; temp teams use the
/// P_TmpCharacterTable id as inst_id.
fn team_data_pairs(team_id: u32, members: &[(u64, u32)]) -> Vec<u8> {
    team_data_pairs_with_gems(team_id, members, &TeamGems::new())
}

/// TeamData with explicit members and their equipped gems (member field 4
/// `gem_slots`, repeated GemSlotData). Members absent from `gems` encode
/// exactly like `team_member` without field 4.
pub fn team_data_pairs_with_gems(
    team_id: u32,
    members: &[(u64, u32)],
    gems: &TeamGems,
) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, team_id as u64);
    for (i, &(inst, cid)) in members.iter().enumerate() {
        let g = gems.get(&inst).map(|v| v.as_slice()).unwrap_or(&[]);
        put_bytes_field(&mut b, 3, &team_member_with_gems((i + 1) as u32, inst, cid, g));
    }
    b
}

/// CurTeamData: team_type 0 (normal), team_src, using_member_slot 1, team_data.
fn cur_team_data(ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    let mut src = Vec::new();
    put_varint_field(&mut src, 1, 1);
    put_bytes_field(&mut b, 2, &src);
    put_varint_field(&mut b, 3, 1);
    put_bytes_field(&mut b, 4, &team_data(1, ids));
    b
}

/// SC_Character_Teams (10121): result 0, repeated TeamData teams, CurTeamData.
pub fn sc_character_teams(ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &team_data(1, ids));
    put_bytes_field(&mut b, 3, &cur_team_data(ids));
    b
}

/// SC_Character_Cur_Team_Rsp (10150): result 0, CurTeamData cur_team.
pub fn sc_character_cur_team(ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &cur_team_data(ids));
    b
}

fn team_src(src: u64, src_ext: u64) -> Vec<u8> {
    let mut b = Vec::new();
    if src != 0 {
        put_varint_field(&mut b, 1, src);
    }
    if src_ext != 0 {
        put_varint_field(&mut b, 2, src_ext);
    }
    b
}

fn attrib_data_for(id: u64) -> Vec<u8> {
    let mut d = Vec::new();
    put_varint_field(&mut d, 1, id);
    // Story temporary characters carry their training-group profile here too:
    // this is the PBCharacterAttribData the client applies for the team.
    match crate::attributes::temp_attributes(id as u32) {
        Some(rows) => {
            for a in rows {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, a.attrib_type as u64);
                put_varint_field(&mut e, 2, a.total_base.max(0) as u64);
                put_varint_field(&mut e, 3, a.total_multi.max(0) as u64);
                put_varint_field(&mut e, 4, a.total_add.max(0) as u64);
                put_bytes_field(&mut d, 2, &e);
            }
        }
        None => {
            for &(ty, base) in BASE_ATTRIBUTES {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, ty as u64);
                put_varint_field(&mut e, 2, base);
                put_bytes_field(&mut d, 2, &e);
            }
        }
    }
    d
}

/// PBCharacterAttribData for a temporary character instance: the instance id
/// is the unique team member inst id, the attribute rows come from the
/// P_TmpCharacterTable profile keyed by tmp_character_id (not inst id).
fn temp_attrib_data(inst_id: u64, tmp_character_id: u32) -> Vec<u8> {
    let mut d = Vec::new();
    put_varint_field(&mut d, 1, inst_id);
    match crate::attributes::temp_attributes(tmp_character_id) {
        Some(rows) => {
            for a in rows {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, a.attrib_type as u64);
                put_varint_field(&mut e, 2, a.total_base.max(0) as u64);
                put_varint_field(&mut e, 3, a.total_multi.max(0) as u64);
                put_varint_field(&mut e, 4, a.total_add.max(0) as u64);
                put_bytes_field(&mut d, 2, &e);
            }
        }
        None => {
            for &(ty, base) in BASE_ATTRIBUTES {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, ty as u64);
                put_varint_field(&mut e, 2, base);
                put_bytes_field(&mut d, 2, &e);
            }
        }
    }
    d
}

/// SC_Outside_Attrib_Ntf (20802) row for a temporary character.
pub fn sc_tmp_outside_attrib_ntf(inst_id: u64, tmp_character_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 1, &temp_attrib_data(inst_id, tmp_character_id));
    b
}

/// CurTeamData with an explicit team_type / team_src and attributes.
fn cur_team_data_full(
    team_type: u64,
    src: u64,
    src_ext: u64,
    team_id: u32,
    members: &[(u64, u32)],
    tmp_ids: &[u32],
    slot: u32,
) -> Vec<u8> {
    let mut b = Vec::new();
    if team_type != 0 {
        put_varint_field(&mut b, 1, team_type);
    }
    put_bytes_field(&mut b, 2, &team_src(src, src_ext));
    put_varint_field(&mut b, 3, slot as u64); // using_member_slot
    // Official team_data carries the P_TmpTeamTable team id (12, 13, ...),
    // not 0; the client's team container keys temp teams by that id.
    put_bytes_field(&mut b, 4, &team_data_pairs(team_id, members));
    for (i, &(inst, _)) in members.iter().enumerate() {
        let tid = tmp_ids.get(i).copied().unwrap_or(inst as u32);
        put_bytes_field(&mut b, 6, &temp_attrib_data(inst, tid));
    }
    // CharacterTemporaryLiquid: per character switch-skill energy, value is
    // in 1e-4 units (10000 = full).
    for &(inst, _) in members {
        let mut l = Vec::new();
        put_varint_field(&mut l, 1, inst);
        put_bytes_field(&mut b, 7, &l);
    }
    b
}

/// SC_Set_Tmp_Team_Rsp (10133): result 0, team_type, team_src, cur_team.
/// `team_type == 0` clears the temp team back to the normal team.
pub fn sc_set_tmp_team_rsp(
    team_type: u64,
    src: u64,
    src_ext: u64,
    team_id: u32,
    members: &[(u64, u32)],
    tmp_ids: &[u32],
    slot: u32,
) -> Vec<u8> {
    let mut b = Vec::new();
    if team_type != 0 {
        put_varint_field(&mut b, 2, team_type);
    }
    // Official sends team_src even when it is an empty message (1a00) for the
    // main-team restore reply.
    put_bytes_field_always(&mut b, 3, &team_src(src, src_ext));
    let cur = if team_type == 0 {
        let ids: Vec<u32> = members.iter().map(|&(_, cid)| cid).collect();
        cur_team_data(&ids)
    } else {
        cur_team_data_full(team_type, src, src_ext, team_id, members, tmp_ids, slot)
    };
    put_bytes_field(&mut b, 4, &cur);
    b
}

/// Unique temp character instance id for a team slot. Official ids are
/// opaque 64-bit values distinct from both owned character inst ids and the
/// P_TmpCharacterTable template id. Keep it deterministic per role/team/slot
/// and in the same ~7.4e16 range as the official server.
pub fn temp_character_inst_id(role_id: u64, team_id: u32, index: u32) -> u64 {
    74_000_000_000_000_000u64
        + (role_id % 1_000_000_000).wrapping_mul(10_000)
        + (u64::from(team_id) % 100).wrapping_mul(100)
        + u64::from(index % 100)
}

// ---------------------------------------------------------------------------
// Temp characters (23300..23303)
// ---------------------------------------------------------------------------

/// TmpCharacterData: inst_id, tmp_character_id, source, attrib_data.
fn tmp_character_data(inst_id: u64, tmp_character_id: u32) -> Vec<u8> {
    let mut d = Vec::new();
    put_varint_field(&mut d, 1, inst_id);
    put_varint_field(&mut d, 2, tmp_character_id as u64);
    // EnmTmpCharacterSource: 1 = temporary story team character (official
    // captures always carry source=1). 0 is the GM/debug source and makes the
    // client build only a preview shell for the actor.
    put_varint_field(&mut d, 3, 1);
    // Temporary characters use their training-group profile (level, gear,
    // motive, talent) when known; otherwise the develop base attributes.
    // Every PBAttribDataElem carries total_base (2), total_multi (3) and
    // total_add (4) exactly like the official reply.
    match crate::attributes::temp_attributes(tmp_character_id) {
        Some(rows) => {
            for a in rows {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, a.attrib_type as u64);
                put_varint_field(&mut e, 2, a.total_base.max(0) as u64);
                put_varint_field(&mut e, 3, a.total_multi.max(0) as u64);
                put_varint_field(&mut e, 4, a.total_add.max(0) as u64);
                put_bytes_field(&mut d, 4, &e);
            }
        }
        None => {
            for &(ty, base) in BASE_ATTRIBUTES {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, ty as u64);
                put_varint_field(&mut e, 2, base);
                put_bytes_field(&mut d, 4, &e);
            }
        }
    }
    d
}

/// SC_TmpCharacter_List_Rsp (23301): result 0, repeated TmpCharacterData list.
pub fn sc_tmp_character_list_rsp(chars: &[(u64, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    for &(inst, tid) in chars {
        put_bytes_field(&mut b, 2, &tmp_character_data(inst, tid));
    }
    b
}

/// SC_TmpCharacter_Add_Ntf (23302): repeated TmpCharacterData list.
pub fn sc_tmp_character_add_ntf(chars: &[(u64, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    for &(inst, tid) in chars {
        put_bytes_field(&mut b, 1, &tmp_character_data(inst, tid));
    }
    b
}

/// SC_TmpCharacter_Del_Ntf (23303): packed repeated uint64 inst ids.
pub fn sc_tmp_character_del_ntf(insts: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    if insts.is_empty() {
        return b;
    }
    let mut packed = Vec::new();
    for &i in insts {
        put_varint(&mut packed, i);
    }
    put_bytes_field_always(&mut b, 1, &packed);
    b
}

/// SC_Task_Track_Rsp (10323) / SC_Task_Cancel_Track_Rsp (10325):
/// result 0, task {task_id, task_type}, world_map_id.
pub fn sc_task_track_rsp(task_id: u32, task_type: u32, world_map_id: u64) -> Vec<u8> {
    let mut t = Vec::new();
    put_varint_field(&mut t, 1, task_id as u64);
    put_varint_field(&mut t, 2, task_type as u64);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &t);
    put_varint_field(&mut b, 3, world_map_id);
    b
}

// ---------------------------------------------------------------------------
// Battles (20900 / 20906 / 20902 / 20908)
// ---------------------------------------------------------------------------

/// SC_Enter_Battle (20901): ret 0, battle_uid, battle_type, battle_field_id,
/// random_seed.
pub fn sc_enter_battle(battle_uid: u64, battle_type: u64, battle_field_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, battle_uid);
    if battle_type != 0 {
        put_varint_field(&mut b, 3, battle_type);
    }
    if battle_field_id != 0 {
        put_varint_field(&mut b, 4, battle_field_id);
    }
    put_varint_field(&mut b, 5, 20261221); // random_seed
    b
}

/// SC_Start_Battle (20907): ret 0, battle_uid, battle_type, battle_field_id.
pub fn sc_start_battle(battle_uid: u64, battle_type: u64, battle_field_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, battle_uid);
    if battle_type != 0 {
        put_varint_field(&mut b, 3, battle_type);
    }
    if battle_field_id != 0 {
        put_varint_field(&mut b, 4, battle_field_id);
    }
    b
}

/// SC_Leave_Battle (20903): ret 0, battle_uid, battle_type, battle_field_id,
/// battle_result.
pub fn sc_leave_battle(battle_uid: u64, battle_type: u64, battle_field_id: u64, battle_result: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, battle_uid);
    if battle_type != 0 {
        put_varint_field(&mut b, 3, battle_type);
    }
    if battle_field_id != 0 {
        put_varint_field(&mut b, 4, battle_field_id);
    }
    if battle_result != 0 {
        put_varint_field(&mut b, 5, battle_result);
    }
    b
}

/// SC_Get_Battle_Data_Rsp (20909) with a non-zero result: the client resets
/// its expected battle data count to 0 and still starts the battle field.
pub fn sc_get_battle_data_rsp_err(battle_key: u64, result: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, result);
    put_varint_field(&mut b, 2, battle_key);
    b
}

/// SC_Get_Battle_Data_Rsp (20909): result 0, battle_key echo, play_data echo,
/// and one PBBattleData entry (result 0) per requested attr_id.
pub fn sc_get_battle_data_rsp(battle_key: u64, play_data: &[u8], attr_ids: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, battle_key);
    if !play_data.is_empty() {
        put_bytes_field(&mut b, 3, play_data);
    }
    for &id in attr_ids {
        let mut d = Vec::new();
        put_varint_field(&mut d, 2, id);
        put_bytes_field(&mut b, 4, &d);
    }
    b
}

/// SC_Get_Battle_Data_Rsp (20909) with real P_SyncBattleDataSystem rows:
/// result 0, battle_key echo, play_data echo, and one PBBattleData entry per
/// row (result 0, attr_id, encrypted row bytes).
pub fn sc_get_battle_data_rsp_rows(battle_key: u64, play_data: &[u8], rows: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, battle_key);
    if !play_data.is_empty() {
        put_bytes_field(&mut b, 3, play_data);
    }
    for (attr_id, data) in rows {
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, 0);
        put_varint_field(&mut d, 2, *attr_id);
        put_bytes_field(&mut d, 3, data);
        put_bytes_field(&mut b, 4, &d);
    }
    b
}

/// attr_ids requested inside a PBBattlePlayData (field 4, packed or single).
pub fn play_data_attr_ids(play_data: &[u8]) -> Vec<u64> {
    let mut out = Vec::new();
    for f in parse_fields(play_data) {
        match f {
            Field::Varint(4, v) => out.push(v),
            Field::Bytes(4, b) => {
                let mut i = 0usize;
                while let Some(v) = get_varint(b, &mut i) {
                    out.push(v);
                }
            }
            _ => {}
        }
    }
    out
}

/// Monotonic battle uid handed out in SC_Enter_Battle.
pub fn next_battle_uid() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    SEQ.fetch_add(1, Ordering::Relaxed)
}
// ---------------------------------------------------------------------------
// Battle log, achievements, profile and level rewards.
//
// Shapes taken from a recorded live session (docs/SESSION-PROLOGUE.md):
// the battle is client authoritative and only wants its segment id echoed,
// achievements are pushed by id and claimed by the raw id bytes the client
// sends, and the profile block is what the main menu reads the player level
// from.
// ---------------------------------------------------------------------------

pub const CMD_SC_MONEY_UPDATE: u32 = 10404;
pub const CMD_CS_ACHIEVEMENT_QUERY: u32 = 20450;
pub const CMD_SC_ACHIEVEMENT_QUERY: u32 = 20451;
pub const CMD_CS_ACHIEVEMENT_CLAIM: u32 = 20452;
pub const CMD_SC_ACHIEVEMENT_CLAIM: u32 = 20453;
pub const CMD_SC_ACHIEVEMENT_COMPLETE: u32 = 20454;
pub const CMD_CS_BATTLE_LOG_REPORT: u32 = 23800;
pub const CMD_SC_BATTLE_LOG_REPORT: u32 = 23801;
pub const CMD_CS_PROFILE_FULL: u32 = 23900;
pub const CMD_SC_PROFILE_FULL: u32 = 23901;
pub const CMD_CS_PROFILE_QUERY: u32 = 23902;
pub const CMD_SC_PROFILE_QUERY: u32 = 23903;
pub const CMD_CS_LEVEL_REWARD_DATA: u32 = 23930;
pub const CMD_SC_LEVEL_REWARD_DATA: u32 = 23931;
pub const CMD_CS_LEVEL_REWARD_CLAIM: u32 = 23932;
pub const CMD_SC_LEVEL_REWARD_CLAIM: u32 = 23933;

/// Achievement groups the client asks for on entering a map. Group ids only;
/// each one expands to its own achievements on the client.
pub const ACHIEVEMENT_GROUPS: [u32; 21] = [
    101, 102, 103, 104, 201, 202, 203, 204, 205, 206, 301, 302, 303, 304, 401, 402, 403, 501, 502,
    503, 504,
];

/// Achievements a finished prologue hands out.
pub const PROLOGUE_ACHIEVEMENTS: [u32; 3] = [40102, 40108, 40109];

pub fn sc_money_update(amount: u64, kind: u32) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 2, kind as u64);
    put_varint_field(&mut out, 3, amount);
    out
}

/// 23801: the entire server side of a battle. The client streams its own event
/// segments and only needs the segment id echoed back.
pub fn sc_battle_log_report(battle_uid: u64, segment_id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 2, battle_uid);
    put_varint_field(&mut out, 3, segment_id as u64);
    out
}

pub fn sc_achievement_complete(achievement_id: u32, progress: u32, finish_ms: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, achievement_id as u64);
    put_varint_field(&mut out, 2, progress as u64);
    put_varint_field(&mut out, 3, finish_ms);
    out
}

/// 20451: `data { achievement_list, achievement_group_list }`.
pub fn sc_achievement_query(achievements: &[u32], groups: &[u32]) -> Vec<u8> {
    let mut data = Vec::new();
    for a in achievements {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *a as u64);
        put_bytes_field_always(&mut data, 1, &e);
    }
    for g in groups {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *g as u64);
        put_bytes_field_always(&mut data, 2, &e);
    }
    let mut out = Vec::new();
    put_bytes_field_always(&mut out, 2, &data);
    out
}

/// 20451: table-driven achievement query payload built by the achievement engine.
pub fn sc_achievement_query_data(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_bytes_field_always(&mut out, 2, data);
    out
}

/// 20453: echoes the raw id bytes the client claimed with.
pub fn sc_achievement_claim(ids: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for id in ids {
        put_bytes_field_always(&mut out, 2, id);
    }
    out
}

/// 20453 with packed uint32 id lists (the wire shape from the live server).
pub fn sc_achievement_claim_result(ids: &[u32], groups: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    if !ids.is_empty() {
        let mut packed = Vec::new();
        for &id in ids {
            put_varint(&mut packed, id as u64);
        }
        put_bytes_field_always(&mut out, 2, &packed);
    }
    if !groups.is_empty() {
        let mut packed = Vec::new();
        for &g in groups {
            put_varint(&mut packed, g as u64);
        }
        put_bytes_field_always(&mut out, 3, &packed);
    }
    out
}

/// Read a repeated uint32 field whether the client sent packed bytes or repeated varints.
pub fn repeated_u32(fields: &[Field], num: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for fl in fields {
        match fl {
            Field::Varint(n, v) if *n == num => out.push(*v as u32),
            Field::Bytes(n, b) if *n == num => {
                let mut i = 0;
                while let Some(v) = get_varint(b, &mut i) {
                    out.push(v as u32);
                }
            }
            _ => {}
        }
    }
    out
}

/// The profile block the main menu and the profile card read.
pub fn profile_data(level: u32, gender: u64, name: &[u8], name_code: u32, achievement_low: u32) -> Vec<u8> {
    let mut p = Vec::new();
    put_bytes_field(&mut p, 2, name);
    put_varint_field(&mut p, 3, name_code as u64);
    put_varint_field(&mut p, 4, level as u64);
    put_varint_field(&mut p, 5, 22_210_012);
    put_varint_field(&mut p, 6, 22_220_001);
    put_varint_field(&mut p, 8, 22_240_001);
    put_varint_field(&mut p, 13, 1);
    put_varint_field(&mut p, 15, 1);
    put_varint_field(&mut p, 17, achievement_low as u64);
    put_varint_field(&mut p, 22, gender);
    p
}

pub fn sc_profile_full(profile: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_bytes_field_always(&mut out, 2, profile);
    out
}

pub fn sc_profile_query(profile: &[u8]) -> Vec<u8> {
    let mut entry = Vec::new();
    put_bytes_field_always(&mut entry, 2, profile);
    let mut out = Vec::new();
    put_bytes_field_always(&mut out, 2, &entry);
    out
}

/// 23931: one node per level, state 2 when already claimed.
pub fn sc_level_reward_data(player_level: u32, max_level: u32, claimed: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for lv in 1..=max_level {
        let mut n = Vec::new();
        put_varint_field(&mut n, 1, lv as u64);
        let state = if claimed.contains(&lv) || lv <= player_level { 2 } else { 1 };
        put_varint_field(&mut n, 3, state);
        put_bytes_field_always(&mut out, 2, &n);
    }
    out
}

/// 23933: the claimed levels packed as varints, as the live server sends them.
pub fn sc_level_reward_claim(levels: &[u32]) -> Vec<u8> {
    let mut packed = Vec::new();
    for lv in levels {
        put_varint(&mut packed, *lv as u64);
    }
    let mut out = Vec::new();
    put_bytes_field_always(&mut out, 2, &packed);
    out
}
pub const CMD_CS_SAVEPOINT_UNLOCK: u32 = 20000;
pub const CMD_SC_SAVEPOINT_UNLOCK: u32 = 20001;
pub const CMD_CS_UNLOCK_TELEPORT: u32 = 20010;
pub const CMD_SC_UNLOCK_TELEPORT: u32 = 20011;

/// 20001: the live server echoes the savepoint the client reports, which is
/// what makes it permanent on the client side.
pub fn sc_savepoint_unlock(savepoint_id: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 2, savepoint_id);
    out
}
// ---------------------------------------------------------------------------
// Fresh-account systems from the second recording (docs/SESSION-RETURN.md).
// ---------------------------------------------------------------------------

pub const CMD_CS_CHECK_TEXT: u32 = 10022;
pub const CMD_SC_CHECK_TEXT: u32 = 10023;
pub const CMD_CS_CHARACTER_LEVEL_UP: u32 = 10103;
pub const CMD_SC_CHARACTER_LEVEL_UP: u32 = 10104;
pub const CMD_SC_CHARACTER_NEWCOMER: u32 = 10107;
pub const CMD_SC_PLAYER_LEVEL_DATA: u32 = 10117;
pub const CMD_CS_TASK_GET: u32 = 10318;
pub const CMD_SC_TASK_GET: u32 = 10319;
pub const CMD_CS_EXPOSE_MONSTER_LIST: u32 = 20008;
pub const CMD_SC_EXPOSE_MONSTER_LIST: u32 = 20009;
pub const CMD_CS_COLLECTION_OPERATE: u32 = 20102;
pub const CMD_SC_COLLECTION_OPERATE: u32 = 20103;
pub const CMD_CS_SIGNIN_DATA: u32 = 20751;
pub const CMD_SC_SIGNIN_DATA: u32 = 20752;
pub const CMD_CS_SIGNIN_REWARD: u32 = 20753;
pub const CMD_SC_SIGNIN_REWARD: u32 = 20754;
pub const CMD_CS_READ_GUIDE: u32 = 21303;
pub const CMD_SC_READ_GUIDE: u32 = 21304;
pub const CMD_CS_ROOKIE_GUIDE_START: u32 = 22400;
pub const CMD_SC_ROOKIE_GUIDE_START: u32 = 22401;
pub const CMD_SC_ROOKIE_GUIDE_CHANGE: u32 = 22406;
pub const CMD_CS_ROOKIE_GUIDE_STEP: u32 = 22402;
pub const CMD_SC_ROOKIE_GUIDE_STEP: u32 = 22403;
pub const CMD_CS_ROOKIE_GUIDE_EVENT: u32 = 22408;
pub const CMD_SC_ROOKIE_GUIDE_EVENT: u32 = 22409;
pub const CMD_CS_INTEL_RISK: u32 = 23400;
pub const CMD_SC_INTEL_RISK: u32 = 23401;
pub const CMD_CS_LOCK_PICKING_DATA: u32 = 23960;
pub const CMD_SC_LOCK_PICKING_DATA: u32 = 23961;
pub const CMD_CS_PROFILE_DISPLAY: u32 = 23914;
pub const CMD_SC_PROFILE_DISPLAY: u32 = 23915;

/// 10023: the name check echoes the candidate text back.
pub fn sc_check_text(event_type: u64, text: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, event_type);
    put_bytes_field(&mut b, 3, text);
    b
}

/// 10107: the only permanent character unlock channel. A new account gets its
/// starting detective through this, and story rewards hand out more of them.
pub fn sc_character_newcomer(character_id: u32, inst_id: u64, level: u32) -> Vec<u8> {
    let mut n = Vec::new();
    put_varint_field(&mut n, 1, inst_id);
    put_varint_field(&mut n, 2, character_id as u64);
    put_varint_field(&mut n, 3, level as u64);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 1, &n);
    b
}

pub fn sc_character_level_up(character_id: u32, inst_id: u64, level: u32, exp: u32) -> Vec<u8> {
    let mut d = Vec::new();
    put_varint_field(&mut d, 1, inst_id);
    put_varint_field(&mut d, 2, character_id as u64);
    put_varint_field(&mut d, 3, level as u64);
    put_varint_field(&mut d, 4, exp as u64);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &d);
    b
}

fn level_block(t: (u32, u32, u32, u32)) -> Vec<u8> {
    let mut m = Vec::new();
    put_varint_field(&mut m, 1, t.0 as u64);
    put_varint_field(&mut m, 2, t.1 as u64);
    put_varint_field(&mut m, 3, t.2 as u64);
    put_varint_field(&mut m, 4, t.3 as u64);
    m
}

/// 10117: player and team level, pushed with the before and after values.
pub fn sc_player_level_data(before: (u32, u32, u32, u32), after: (u32, u32, u32, u32)) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field(&mut b, 1, &level_block(after));
    put_bytes_field(&mut b, 3, &level_block(before));
    b
}

/// 10319: task detail reply. Each requested task is one `tasks` entry whose
/// `task` submessage (field 2) is the same TaskData the progress frames use.
/// Never emit an entry for an empty task payload: a zero-length Task decodes
/// as task_id 0 and the client crashes/black-screens when re-resolving a
/// tracked side task (QA-009).
pub fn sc_task_get_rsp(task_data: &[u8]) -> Vec<u8> {
    if task_data.is_empty() {
        return Vec::new();
    }
    let mut entry = Vec::new();
    put_bytes_field_always(&mut entry, 2, task_data);
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, &entry);
    b
}

/// 10319: multiple task entries in request order, skipping empty payloads.
pub fn sc_task_get_rsp_many(tasks: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    for task_data in tasks {
        if task_data.is_empty() {
            continue;
        }
        let mut entry = Vec::new();
        put_bytes_field_always(&mut entry, 2, task_data);
        put_bytes_field_always(&mut b, 2, &entry);
    }
    b
}

/// 20009: exposed monster groups for a subregion. Empty when the server does
/// not place disguised monsters there.
pub fn sc_expose_monster_list(subregion: u64, groups: &[(u64, &[(u64, u32)])]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, subregion);
    for (gid, battles) in groups {
        let mut g = Vec::new();
        put_varint_field(&mut g, 1, *gid);
        for (bid, wt) in *battles {
            let mut bl = Vec::new();
            put_varint_field(&mut bl, 1, *bid);
            put_varint_field(&mut bl, 2, *wt as u64);
            put_bytes_field_always(&mut g, 2, &bl);
        }
        put_bytes_field_always(&mut b, 3, &g);
    }
    b
}

/// 20911: SC_Clear_Battle_Data_Rsp. Official sends remaining_count (field 2)
/// only when it is non-zero.
pub fn sc_clear_battle_data_rsp(remaining: u32) -> Vec<u8> {
    let mut b = Vec::new();
    if remaining > 0 {
        put_varint_field(&mut b, 2, remaining as u64);
    }
    b
}

fn collection_item_msg(
    uniq: u64,
    cfg: u32,
    status: u32,
    time: u64,
    block: u64,
    loc: (u64, u64, u64),
    rotation: Option<(u64, u64, u64)>,
    from_id: u64,
    from_loc: Option<(u64, u64, u64)>,
) -> Vec<u8> {
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, uniq);
    put_varint_field(&mut e, 2, cfg as u64);
    put_varint_field(&mut e, 3, status as u64);
    put_varint_field(&mut e, 4, time);
    put_varint_field(&mut e, 5, block);
    let mut l = Vec::new();
    put_varint_field(&mut l, 1, loc.0);
    put_varint_field(&mut l, 2, loc.1);
    put_varint_field(&mut l, 3, loc.2);
    put_bytes_field(&mut e, 6, &l);
    if let Some(r) = rotation {
        let mut rv = Vec::new();
        put_varint_field(&mut rv, 1, r.0);
        put_varint_field(&mut rv, 2, r.1);
        put_varint_field(&mut rv, 3, r.2);
        put_bytes_field_always(&mut e, 7, &rv);
    } else {
        // The client's lt_BW_CO_Instance dereferences ItemInfo.rotation.pitch/
        // yaw/roll while creating a dynamic collection object. Omit the field
        // and it crashes with "attempt to index a nil value (field
        // 'SpawnDirection')", so dynamic children/balls never spawn. Official
        // 20101/20103/20104 frames always carry field 7 (empty when zero).
        put_bytes_field_always(&mut e, 7, &[]);
    }
    if from_id != 0 {
        put_varint_field(&mut e, 8, 2);
        put_varint_field(&mut e, 9, from_id);
    }
    if let Some(fl) = from_loc {
        let mut l = Vec::new();
        put_varint_field(&mut l, 1, fl.0);
        put_varint_field(&mut l, 2, fl.1);
        put_varint_field(&mut l, 3, fl.2);
        put_bytes_field(&mut e, 10, &l);
    }
    e
}

pub fn sc_collection_operate(uniq_id: u64, status: u32) -> Vec<u8> {
    let mut c = Vec::new();
    put_varint_field(&mut c, 1, uniq_id);
    put_varint_field(&mut c, 3, status as u64);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &c);
    b
}

/// 20103 with the full post-operation item (official sends the complete item
/// for spawned/collected child objects so the client can update its marker).
pub fn sc_collection_operate_item(
    uniq: u64,
    cfg: u32,
    status: u32,
    time: u64,
    block: u64,
    loc: (u64, u64, u64),
    from_id: u64,
    from_loc: Option<(u64, u64, u64)>,
) -> Vec<u8> {
    let c = collection_item_msg(uniq, cfg, status, time, block, loc, None, from_id, from_loc);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &c);
    b
}

/// 20101: collection list response with saved active/collected items.
pub fn sc_collection_get_list(
    items: &[(u64, u32, u32, u64, u64, (u64, u64, u64), u64, Option<(u64, u64, u64)>)],
) -> Vec<u8> {
    let mut b = Vec::new();
    for &(uniq, cfg, status, time, block, loc, from_id, from_loc) in items {
        if from_id == 0 {
            // Official 20101 sends static world objects as minimal
            // {uniq_id, status} entries only.
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, uniq);
            put_varint_field(&mut e, 3, status as u64);
            put_bytes_field_always(&mut b, 2, &e);
        } else if status < 2 {
            // Full rows are only needed for surviving active dynamic children;
            // collected/destroyed dynamic children are omitted from 20101.
            let e = collection_item_msg(uniq, cfg, status, time, block, loc, None, from_id, from_loc);
            put_bytes_field_always(&mut b, 2, &e);
        }
    }
    b
}

/// 22503: all persisted interact-state records (reset points, static and
/// dynamic puzzles / maze minigames).
pub fn sc_interact_states_list(states: &[(u32, u64, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    for &(ty, inst_id, state) in states {
        let mut e = Vec::new();
        if ty != 0 {
            put_varint_field(&mut e, 1, ty as u64);
        }
        put_varint_field(&mut e, 2, inst_id);
        put_varint_field(&mut e, 3, state as u64);
        put_bytes_field_always(&mut b, 1, &e);
    }
    b
}

/// 22505: echo the accepted state update as field 2 (result 0 omitted, as in
/// the live server capture). The puzzle manager only leaves its Finishing
/// state after this response arrives, so it must be sent immediately.
pub fn sc_interact_state_update(state_bytes: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, state_bytes);
    b
}

/// 22507: delete response; the live server answers every delete with 4703.
pub fn sc_interact_state_delete() -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 4703);
    b
}

/// 24501 SC_NPC_INTERACT_RECORD_GET_DATA: result 0 and all persisted records.
pub fn sc_npc_interact_record_get_data(records: &[(u64, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field_always(&mut b, 1, 0);
    for &(npc_id, state) in records {
        let mut r = Vec::new();
        put_varint_field(&mut r, 1, npc_id);
        put_varint_field(&mut r, 2, state as u64);
        put_bytes_field(&mut b, 2, &r);
    }
    b
}

/// 24503 SC_NPC_INTERACT_RECORD_TRIGGER: result 0 and the echoed final record.
pub fn sc_npc_interact_record_trigger(npc_id: u64, state: u32) -> Vec<u8> {
    let mut r = Vec::new();
    put_varint_field(&mut r, 1, npc_id);
    put_varint_field(&mut r, 2, state as u64);
    let mut b = Vec::new();
    put_varint_field_always(&mut b, 1, 0);
    put_bytes_field(&mut b, 2, &r);
    b
}

/// 20752: sign-in event data, seven days of rewards.
pub fn sc_signin_data(activity_id: u32, days: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut confs = Vec::new();
    for (day, item, count) in days {
        let mut items = Vec::new();
        let mut it = Vec::new();
        put_varint_field(&mut it, 1, *item as u64);
        put_varint_field(&mut it, 2, *count as u64);
        put_bytes_field_always(&mut items, 2, &it);
        let mut c = Vec::new();
        put_varint_field(&mut c, 1, *day as u64);
        put_bytes_field_always(&mut c, 2, &items);
        put_bytes_field_always(&mut confs, 3, &c);
    }
    let mut data = Vec::new();
    put_varint_field(&mut data, 1, activity_id as u64);
    put_bytes_field_always(&mut data, 3, &confs);
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, &data);
    b
}

pub fn sc_signin_reward(activity_id: u32, day: u32, items: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, activity_id as u64);
    put_varint_field(&mut b, 3, day as u64);
    for (item, count) in items {
        let mut it = Vec::new();
        put_varint_field(&mut it, 1, *item as u64);
        put_varint_field(&mut it, 2, *count as u64);
        put_bytes_field_always(&mut b, 4, &it);
    }
    b
}

/// 22403: a guide step completed.
pub fn sc_guide_step(guide_id: u64, complete: bool) -> Vec<u8> {
    let mut g = Vec::new();
    put_varint_field(&mut g, 1, guide_id);
    if complete {
        put_varint_field(&mut g, 4, 1);
    }
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &g);
    b
}

/// 22401/22403: SC_Rookie_Guide_Step_Start_Res / Step_Complete_Res with step id.
pub fn sc_rookie_guide_step(guide_id: u64, step_id: u64, started: bool, complete: bool) -> Vec<u8> {
    let mut g = Vec::new();
    put_varint_field(&mut g, 1, guide_id);
    if step_id != 0 {
        put_varint_field(&mut g, 2, step_id);
    }
    if started {
        put_varint_field(&mut g, 3, 1);
    }
    if complete {
        put_varint_field(&mut g, 4, 1);
    }
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &g);
    b
}

/// 22405: SC_Rookie_Guide_Infos_Res with every stored guide and event completion.
pub fn sc_rookie_guide_infos(infos: &[(u32, u32, bool, bool)], events: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut b = Vec::new();
    for (gid, step, started, complete) in infos {
        let mut g = Vec::new();
        put_varint_field(&mut g, 1, *gid as u64);
        if *step != 0 {
            put_varint_field(&mut g, 2, *step as u64);
        }
        if *started {
            put_varint_field(&mut g, 3, 1);
        }
        if *complete {
            put_varint_field(&mut g, 4, 1);
        }
        put_bytes_field_always(&mut b, 2, &g);
    }
    for (gid, blob) in events {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *gid as u64);
        put_bytes_field_always(&mut e, 2, blob);
        put_bytes_field_always(&mut b, 3, &e);
    }
    b
}

/// 22406: SC_Rookie_Guide_Info_Change_Ntf for a guide that started or finished.
pub fn sc_rookie_guide_change(guide_id: u32, step_id: u32, started: bool, complete: bool) -> Vec<u8> {
    let mut g = Vec::new();
    put_varint_field(&mut g, 1, guide_id as u64);
    if step_id != 0 {
        put_varint_field(&mut g, 2, step_id as u64);
    }
    if started {
        put_varint_field(&mut g, 3, 1);
    }
    if complete {
        put_varint_field(&mut g, 4, 1);
    }
    let mut b = Vec::new();
    put_bytes_field(&mut b, 1, &g);
    b
}

/// 22409: echo of the completed guide events.
pub fn sc_guide_event(guide_id: u64, indices: &[Vec<u8>]) -> Vec<u8> {
    let mut g = Vec::new();
    put_varint_field(&mut g, 1, guide_id);
    for idx in indices {
        put_bytes_field_always(&mut g, 2, idx);
    }
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &g);
    b
}

/// 21304: the guide entries the client asked to mark as read.
pub fn sc_read_guide(ids: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    for id in ids {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *id);
        put_varint_field(&mut e, 2, 1);
        put_bytes_field_always(&mut b, 2, &e);
    }
    b
}

/// 23401: intel risk, the cost of exposing disguised monsters.
pub fn sc_intel_risk(risk_value: u32, risk_capacity: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, risk_value as u64);
    put_varint_field(&mut b, 4, risk_capacity as u64);
    b
}

/// 23961: lock picking minigame state, one pin set.
pub fn sc_lock_picking_data(level: u32) -> Vec<u8> {
    let mut pin = Vec::new();
    put_varint_field(&mut pin, 1, 1);
    put_varint_field(&mut pin, 2, 4);
    put_varint_field(&mut pin, 3, 100);
    put_varint_field(&mut pin, 5, 5);
    put_varint_field(&mut pin, 6, 100);
    let mut info = Vec::new();
    put_varint_field(&mut info, 1, level as u64);
    put_bytes_field(&mut info, 3, &pin);
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &info);
    b
}

/// 23915: the characters shown on the profile card.
pub fn sc_profile_display(entries: &[(u32, u64, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    for (character_id, inst_id, level) in entries {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *inst_id);
        put_varint_field(&mut e, 2, *character_id as u64);
        put_varint_field(&mut e, 3, *level as u64);
        put_bytes_field_always(&mut b, 2, &e);
    }
    b
}
/// 10206: an award that also carries the item as a "precious" (first-time) drop.
pub const CMD_SC_PRECIOUS_AWARD: u32 = 10206;

pub struct PreciousAwardEntry {
    pub item_id: u32,
    pub is_new: bool,
    pub repeat_convert: Vec<(u32, u32)>,
    pub extra_items: Vec<(u32, u32)>,
}

/// 10206: full gacha/precious reward presentation (source 18 for gacha).
/// Field layout from cs_itembag.proto: source(1), items(2) {item_id(1),
/// is_new(2), repeat_convert(3), extra_items(4)}.
pub fn sc_precious_award_entries(entries: &[PreciousAwardEntry], source: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, source as u64);
    for entry in entries {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, entry.item_id as u64);
        if entry.is_new {
            put_varint_field(&mut e, 2, 1);
        }
        for &(id, cnt) in &entry.repeat_convert {
            let mut c = Vec::new();
            put_varint_field(&mut c, 1, id as u64);
            put_varint_field(&mut c, 2, cnt as u64);
            put_bytes_field_always(&mut e, 3, &c);
        }
        for &(id, cnt) in &entry.extra_items {
            let mut c = Vec::new();
            put_varint_field(&mut c, 1, id as u64);
            put_varint_field(&mut c, 2, cnt as u64);
            put_bytes_field_always(&mut e, 4, &c);
        }
        put_bytes_field_always(&mut b, 2, &e);
    }
    b
}

pub fn sc_precious_award(items: &[u32], source: u32) -> Vec<u8> {
    let entries: Vec<PreciousAwardEntry> = items
        .iter()
        .map(|&it| PreciousAwardEntry {
            item_id: it,
            is_new: true,
            repeat_convert: Vec::new(),
            extra_items: Vec::new(),
        })
        .collect();
    sc_precious_award_entries(&entries, source)
}
// ---------------------------------------------------------------------------
// Mail. Seven welcome and celebration mails at login; the pre-registration one
// carries the item that unlocks character 1011.
// ---------------------------------------------------------------------------

pub const CMD_CS_MAIL_GET_LIST: u32 = 20600;
pub const CMD_SC_MAIL_GET_LIST: u32 = 20601;
pub const CMD_CS_MAIL_READ: u32 = 20602;
pub const CMD_SC_MAIL_READ: u32 = 20603;
pub const CMD_CS_MAIL_RECV_ALL: u32 = 20610;
pub const CMD_SC_MAIL_RECV_ALL: u32 = 20611;

/// Official permanent mail wire value: 4102444800 seconds (2100-01-01 UTC).
/// The client has no permanent branch for mail expiry and renders this value
/// as a finite countdown (26667d); do not invent another sentinel value.
pub const PERMANENT_MAIL_EXPIRES_AT_SECS: u64 = 4_102_444_800;

/// EnmTextCode values used by the mail handlers (comm_macro.proto / Lua).
pub const ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV: u32 = 3900;
pub const ENM_TEXT_MAIL_NOT_FOUND: u32 = 3901;

/// One mail entry for 20601 (list) and 20612 (add/del notify). The static
/// mailbox uses sender "Operations Team" and the fixed sent/expire stamps;
/// Sparrow Post admin mails carry their own sender, sent time and expiry
/// (unix seconds; the static mailbox expires 2100-01-01).
/// `read` is MailData.open (field 7) and `claimed` is has_rcv_attach
/// (field 11), both verified against comm_data.proto and the client Lua.
pub struct MailWire<'a> {
    pub id: u64,
    pub items: &'a [(u32, u32)],
    pub title: &'a str,
    pub sender: &'a str,
    pub body: &'a str,
    pub sent_at_secs: u64,
    pub expires_at_secs: u64,
    pub read: bool,
    pub claimed: bool,
}

fn mail_entry_wire(m: &MailWire<'_>) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, m.id);
    for (item_id, count) in m.items {
        let mut it = Vec::new();
        put_varint_field(&mut it, 1, *item_id as u64);
        put_varint_field(&mut it, 2, *count as u64);
        put_bytes_field_always(&mut b, 6, &it);
    }
    if m.read {
        put_varint_field(&mut b, 7, 1);
    }
    put_varint_field(&mut b, 8, m.sent_at_secs);
    if m.claimed {
        put_varint_field(&mut b, 11, 1);
    }
    put_varint_field(&mut b, 12, 1);
    put_varint_field(&mut b, 13, m.expires_at_secs);
    // Content block: 1 language, 2 subject/title, 3 sender, 4 body.
    let mut c = Vec::new();
    put_bytes_field(&mut c, 1, b"en_US");
    put_bytes_field(&mut c, 2, m.title.as_bytes());
    put_bytes_field(&mut c, 3, m.sender.as_bytes());
    put_bytes_field(&mut c, 4, m.body.as_bytes());
    put_bytes_field_always(&mut b, 14, &c);
    b
}

/// 20601: `count` is -1 for "all", then one entry per mail.
fn mail_entry(id: u64, items: &[(u32, u32)], title: &str, body: &str) -> Vec<u8> {
    mail_entry_wire(&MailWire {
        id,
        items,
        title,
        sender: "Operations Team",
        body,
        sent_at_secs: 1_797_386_400,
        expires_at_secs: PERMANENT_MAIL_EXPIRES_AT_SECS,
        read: false,
        claimed: false,
    })
}

pub fn sc_mail_list(mails: &[(u64, &[(u32, u32)], &str, &str)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, u64::MAX);
    for (id, items, title, body) in mails {
        put_bytes_field_always(&mut b, 3, &mail_entry(*id, items, title, body));
    }
    b
}

pub fn sc_mail_list_wire_paged(
    mails: &[MailWire<'_>],
    from_mail_id: u64,
    count: i32,
) -> Vec<u8> {
    let mut b = Vec::new();
    if from_mail_id != 0 {
        put_varint_field(&mut b, 1, from_mail_id);
    }
    if count < 0 {
        // Initial / full-list sync: field 2 < 0 tells the client to append.
        put_varint_field(&mut b, 2, u64::MAX);
    } else {
        // Paged older-mail response: echo the positive page count so the
        // client uses its prepend path and marks IsGetAllOldMails when empty.
        put_varint_field(&mut b, 2, count as u64);
    }
    for m in mails {
        put_bytes_field_always(&mut b, 3, &mail_entry_wire(m));
    }
    b
}

/// 20601 with explicit sender/timestamps (owned dynamic admin mails from
/// Sparrow Post, `blueprint/mail.json`). Same wire shape as `sc_mail_list`.
pub fn sc_mail_list_wire(mails: &[MailWire<'_>]) -> Vec<u8> {
    sc_mail_list_wire_paged(mails, 0, -1)
}

pub const CMD_SC_MAIL_ADD_DEL: u32 = 20612;
pub const CMD_CS_MAIL_RECV_ONE: u32 = 20604;
pub const CMD_SC_MAIL_RECV_ONE: u32 = 20605;
pub const CMD_CS_MAIL_DEL: u32 = 20606;
pub const CMD_SC_MAIL_DEL: u32 = 20607;
pub const CMD_CS_MAIL_DEL_ALL_READ: u32 = 20608;
pub const CMD_SC_MAIL_DEL_ALL_READ: u32 = 20609;

/// 20612: SC_Mail_Add_Del_Ntf, new mails (field 1) and deleted mail ids (field 2 packed).
pub fn sc_mail_add_del(add: &[(u64, &[(u32, u32)], &str, &str)], del: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, items, title, body) in add {
        put_bytes_field_always(&mut b, 1, &mail_entry(*id, items, title, body));
    }
    if !del.is_empty() {
        let mut packed = Vec::new();
        for id in del {
            put_varint(&mut packed, *id);
        }
        put_bytes_field_always(&mut b, 2, &packed);
    }
    b
}

/// 20612 with explicit sender/timestamps, mirroring `sc_mail_add_del`.
pub fn sc_mail_add_del_wire(add: &[MailWire<'_>], del: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    for m in add {
        put_bytes_field_always(&mut b, 1, &mail_entry_wire(m));
    }
    if !del.is_empty() {
        let mut packed = Vec::new();
        for id in del {
            put_varint(&mut packed, *id);
        }
        put_bytes_field_always(&mut b, 2, &packed);
    }
    b
}

/// 20605: SC_Mail_Recv_Attachments response, result 0 and mail id echo.
/// Non-zero results use the verified EnmTextCode values (3900 already
/// received, 3901 not found); proto3 omits zero so success stays byte
/// identical to the previous builder.
pub fn sc_mail_recv_one_result(result: u32, mail_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, result as u64);
    put_varint_field(&mut b, 2, mail_id);
    b
}

pub fn sc_mail_recv_one(mail_id: u64) -> Vec<u8> {
    sc_mail_recv_one_result(0, mail_id)
}

/// 20609: SC_Mail_Del_All_Readed response. Encode result explicitly even when
/// zero so the body is never an empty/malformed state.
pub fn sc_mail_del_all_read_result(result: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field_always(&mut b, 1, result as u64);
    b
}

/// 20607: SC_Mail_Del response, result 0 and mail id echo.
pub fn sc_mail_del(mail_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, mail_id);
    b
}

/// 20603: the read marker echoes the mail id.
pub fn sc_mail_read(mail_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, mail_id);
    b
}

/// 20611: the claimed mail ids packed as varints.
pub fn sc_mail_recv_all(ids: &[u64]) -> Vec<u8> {
    let mut packed = Vec::new();
    for id in ids {
        put_varint(&mut packed, *id);
    }
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, &packed);
    b
}
// ---------------------------------------------------------------------------
// Team edits from the teams menu. The live server answers `10108` with `10109`
// carrying the saved team and the attribute block; without that the client
// closes the menu into a black screen.
// ---------------------------------------------------------------------------

pub const CMD_CS_CHARACTER_UPDATE_TEAM: u32 = 10108;
pub const CMD_SC_CHARACTER_UPDATE_TEAM: u32 = 10109;

/// 10109: the saved team, its attribute block and the per-member liquid.
pub fn sc_character_update_team(members: &[(u64, u32)], slot: u32) -> Vec<u8> {
    sc_character_update_team_with_gems(members, slot, &TeamGems::new())
}

/// 10109 with equipped gems echoed on each member that has any.
pub fn sc_character_update_team_with_gems(
    members: &[(u64, u32)],
    slot: u32,
    gems: &TeamGems,
) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &team_data_pairs_with_gems(1, members, gems));
    put_varint_field(&mut b, 3, slot as u64);
    for &(inst, _cid) in members {
        put_bytes_field(&mut b, 4, &attrib_data_for(inst));
    }
    for &(inst, _cid) in members {
        let mut l = Vec::new();
        put_varint_field(&mut l, 1, inst);
        put_bytes_field(&mut b, 5, &l);
    }
    b
}

/// 10109 rejection: only the non-zero `result` field (EnmTextCode), no
/// team_data/attrib_data. The client's OnTeamUpdateRsp does not call
/// UpdateGemData when result != 0, so a rejected equip leaves state intact.
pub fn sc_character_update_team_result(result: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, result as u64);
    b
}

/// 10121 with the full current team block: the team list, then the current
/// team with its attribute block and liquid. If an official temporary map
/// team is active, `cur` carries (team_type, src=map_id, src_ext, team_id,
/// members, tmp_ids, using_member_slot) and field 3 becomes that temp team.
pub fn sc_character_teams_full_with_cur(
    members: &[(u64, u32)],
    slot: u32,
    cur: Option<(u64, u64, u64, u32, &[(u64, u32)], &[u32], u32)>,
) -> Vec<u8> {
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, &team_data_pairs(1, members));
    if let Some((team_type, src, src_ext, team_id, cmembers, tmp_ids, cslot)) = cur {
        put_bytes_field_always(
            &mut b,
            3,
            &cur_team_data_full(team_type, src, src_ext, team_id, cmembers, tmp_ids, cslot),
        );
        return b;
    }
    let mut cur = Vec::new();
    put_varint_field(&mut cur, 3, slot as u64);
    put_bytes_field(&mut cur, 4, &team_data_pairs(1, members));
    for &(inst, _cid) in members {
        put_bytes_field(&mut cur, 6, &attrib_data_for(inst));
    }
    for &(inst, _cid) in members {
        let mut l = Vec::new();
        put_varint_field(&mut l, 1, inst);
        put_bytes_field(&mut cur, 7, &l);
    }
    put_bytes_field_always(&mut b, 3, &cur);
    b
}

pub fn sc_character_teams_full(members: &[(u64, u32)], slot: u32) -> Vec<u8> {
    sc_character_teams_full_with_cur(members, slot, None)
}

/// 10150 with the attribute block on the current team.
pub fn sc_character_cur_team_full(members: &[(u64, u32)], slot: u32) -> Vec<u8> {
    let mut cur = Vec::new();
    put_varint_field(&mut cur, 3, slot as u64);
    put_bytes_field(&mut cur, 4, &team_data_pairs(1, members));
    for &(inst, _cid) in members {
        put_bytes_field(&mut cur, 6, &attrib_data_for(inst));
    }
    for &(inst, _cid) in members {
        let mut l = Vec::new();
        put_varint_field(&mut l, 1, inst);
        put_bytes_field(&mut cur, 7, &l);
    }
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, &cur);
    b
}
// ---------------------------------------------------------------------------
// Remaining commands seen in the second recording (docs/SESSION-RETURN.md).
// Named by number so the handlers in gateway.rs read like the capture.
// ---------------------------------------------------------------------------
pub const CMD_CS_10137: u32 = 10137;
pub const CMD_SC_10138: u32 = 10138;
pub const CMD_CS_10145: u32 = 10145;
pub const CMD_SC_10146: u32 = 10146;
pub const CMD_CS_10600: u32 = 10600;
pub const CMD_SC_10601: u32 = 10601;
pub const CMD_CS_10700: u32 = 10700;
pub const CMD_SC_10701: u32 = 10701;
pub const CMD_CS_10824: u32 = 10824;
pub const CMD_SC_10825: u32 = 10825;
pub const CMD_CS_10930: u32 = 10930;
pub const CMD_SC_10931: u32 = 10931;
pub const CMD_CS_20019: u32 = 20019;
pub const CMD_SC_20020: u32 = 20020;
pub const CMD_CS_20023: u32 = 20023;
pub const CMD_SC_20024: u32 = 20024;
pub const CMD_CS_20027: u32 = 20027;
pub const CMD_SC_20028: u32 = 20028;
pub const CMD_CS_20100: u32 = 20100;
pub const CMD_SC_20101: u32 = 20101;
pub const CMD_CS_20310: u32 = 20310;
pub const CMD_SC_20311: u32 = 20311;
pub const CMD_CS_20350: u32 = 20350;
pub const CMD_SC_20351: u32 = 20351;
pub const CMD_CS_20910: u32 = 20910;
pub const CMD_SC_20911: u32 = 20911;
pub const CMD_CS_21200: u32 = 21200;
pub const CMD_SC_21201: u32 = 21201;

/// 21204 SC_Unlock_Sub_Region_Ntf.
pub fn sc_unlock_sub_region_ntf(sub_region_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, sub_region_id);
    b
}

/// 21205 SC_Sub_Region_Update_Ntf with the discovered sub-region data.
pub fn sc_sub_region_update_ntf(region_id: u32, sub_region_id: u64, security_level: u32) -> Vec<u8> {
    let mut sd = Vec::new();
    put_varint_field(&mut sd, 1, sub_region_id);
    if security_level != 0 {
        put_varint_field(&mut sd, 5, security_level as u64);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, region_id as u64);
    put_bytes_field_always(&mut b, 2, &sd);
    b
}

/// 21201 SC_Res_Region_Progress with already-discovered sub-regions grouped by
/// region id. Progress counters stay empty (the extracted tables contain only
/// one sequence row); discovery alone restores the minimap tiles.
pub fn sc_region_progress_rsp(discovered: &[(u32, u64)]) -> Vec<u8> {
    let mut grouped: Vec<(u32, Vec<u64>)> = Vec::new();
    for &(region, sub) in discovered {
        if sub == 0 {
            continue;
        }
        if let Some((_, list)) = grouped.iter_mut().find(|(r, _)| *r == region) {
            if !list.contains(&sub) {
                list.push(sub);
            }
        } else {
            grouped.push((region, vec![sub]));
        }
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for (region, subs) in grouped {
        let mut rp = Vec::new();
        put_varint_field(&mut rp, 1, region as u64);
        for sub in subs {
            let mut sr = Vec::new();
            put_varint_field(&mut sr, 1, sub);
            put_varint_field(&mut sr, 5, 1);
            put_bytes_field_always(&mut rp, 2, &sr);
        }
        put_bytes_field_always(&mut b, 2, &rp);
    }
    b
}
pub const CMD_CS_21300: u32 = 21300;
pub const CMD_SC_21301: u32 = 21301;
pub const CMD_CS_21400: u32 = 21400;
pub const CMD_SC_21401: u32 = 21401;
pub const CMD_CS_21500: u32 = 21500;
pub const CMD_SC_21501: u32 = 21501;
pub const CMD_SC_21502: u32 = 21502;
pub const CMD_CS_21600: u32 = 21600;
pub const CMD_SC_21601: u32 = 21601;
pub const CMD_CS_21800: u32 = 21800;
pub const CMD_SC_21801: u32 = 21801;
pub const CMD_CS_21802: u32 = 21802;
pub const CMD_SC_21803: u32 = 21803;
pub const CMD_CS_21900: u32 = 21900;
pub const CMD_SC_21901: u32 = 21901;
pub const CMD_CS_22404: u32 = 22404;
pub const CMD_SC_22405: u32 = 22405;
pub const CMD_CS_22502: u32 = 22502;
pub const CMD_SC_22503: u32 = 22503;
pub const CMD_CS_22512: u32 = 22512;
pub const CMD_SC_22513: u32 = 22513;
pub const CMD_CS_22518: u32 = 22518;
pub const CMD_SC_22519: u32 = 22519;
pub const CMD_CS_22525: u32 = 22525;
pub const CMD_SC_22526: u32 = 22526;
pub const CMD_CS_22700: u32 = 22700;
pub const CMD_SC_22701: u32 = 22701;
pub const CMD_CS_23000: u32 = 23000;
pub const CMD_SC_23001: u32 = 23001;
pub const CMD_CS_23009: u32 = 23009;
pub const CMD_SC_23010: u32 = 23010;
pub const CMD_CS_23403: u32 = 23403;
pub const CMD_SC_23404: u32 = 23404;
pub const CMD_CS_23970: u32 = 23970;
pub const CMD_SC_23971: u32 = 23971;
pub const CMD_CS_23980: u32 = 23980;
pub const CMD_SC_23981: u32 = 23981;
pub const CMD_CS_24303: u32 = 24303;
pub const CMD_SC_24304: u32 = 24304;
pub const CMD_CS_24500: u32 = 24500;
pub const CMD_SC_24501: u32 = 24501;
pub const CMD_CS_24502: u32 = 24502;
pub const CMD_SC_24503: u32 = 24503;
pub const CMD_CS_NPC_POS_BY_ID_REQ: u32 = 24462;
pub const CMD_SC_NPC_POS_BY_ID_RES: u32 = 24463;
pub const CMD_CS_10316: u32 = 10316;
pub const CMD_SC_10317: u32 = 10317;
pub const CMD_CS_10900: u32 = 10900;
pub const CMD_SC_10901: u32 = 10901;
pub const CMD_CS_20005: u32 = 20005;
pub const CMD_SC_20006: u32 = 20006;
pub const CMD_CS_23003: u32 = 23003;
pub const CMD_SC_23004: u32 = 23004;
pub const CMD_CS_20014: u32 = 20014;
pub const CMD_SC_20015: u32 = 20015;
pub const CMD_CS_20012: u32 = 20012;
pub const CMD_SC_20013: u32 = 20013;
pub const CMD_SC_20007: u32 = 20007;
pub const CMD_CS_22504: u32 = 22504;
pub const CMD_SC_22505: u32 = 22505;
pub const CMD_CS_22506: u32 = 22506;
pub const CMD_SC_22507: u32 = 22507;
pub const CMD_CS_24034: u32 = 24034;
pub const CMD_SC_24035: u32 = 24035;
pub const CMD_CS_10740: u32 = 10740;
pub const CMD_SC_10741: u32 = 10741;
pub const CMD_CS_10742: u32 = 10742;
pub const CMD_SC_10743: u32 = 10743;
pub const CMD_CS_24032: u32 = 24032;
pub const CMD_SC_24033: u32 = 24033;
pub const CMD_CS_10313: u32 = 10313;
pub const CMD_SC_10314: u32 = 10314;
pub const CMD_CS_10400: u32 = 10400;
pub const CMD_SC_10401: u32 = 10401;
pub const CMD_CS_10500: u32 = 10500;
pub const CMD_SC_10501: u32 = 10501;
pub const CMD_CS_10810: u32 = 10810;
pub const CMD_SC_10811: u32 = 10811;
pub const CMD_CS_10812: u32 = 10812;
pub const CMD_SC_10813: u32 = 10813;
pub const CMD_CS_20162: u32 = 20162;
pub const CMD_SC_20163: u32 = 20163;
pub const CMD_CS_20305: u32 = 20305;
pub const CMD_SC_20306: u32 = 20306;
pub const CMD_CS_20550: u32 = 20550;
pub const CMD_SC_20551: u32 = 20551;
pub const CMD_CS_20703: u32 = 20703;
pub const CMD_SC_20704: u32 = 20704;
pub const CMD_CS_20850: u32 = 20850;
pub const CMD_SC_20851: u32 = 20851;
pub const CMD_CS_21100: u32 = 21100;
pub const CMD_SC_21101: u32 = 21101;
pub const CMD_CS_21206: u32 = 21206;
pub const CMD_SC_21207: u32 = 21207;
pub const CMD_CS_21503: u32 = 21503;
pub const CMD_SC_21504: u32 = 21504;
pub const CMD_CS_21700: u32 = 21700;
pub const CMD_SC_21701: u32 = 21701;
pub const CMD_CS_22000: u32 = 22000;
pub const CMD_SC_22001: u32 = 22001;
pub const CMD_CS_22100: u32 = 22100;
pub const CMD_SC_22101: u32 = 22101;
pub const CMD_CS_22300: u32 = 22300;
pub const CMD_SC_22301: u32 = 22301;
pub const CMD_CS_22328: u32 = 22328;
pub const CMD_SC_22329: u32 = 22329;
pub const CMD_CS_22520: u32 = 22520;
pub const CMD_SC_22521: u32 = 22521;
pub const CMD_CS_22800: u32 = 22800;
pub const CMD_SC_22801: u32 = 22801;
pub const CMD_CS_22913: u32 = 22913;
pub const CMD_SC_22914: u32 = 22914;
pub const CMD_CS_23102: u32 = 23102;
pub const CMD_SC_23103: u32 = 23103;
pub const CMD_CS_23200: u32 = 23200;
pub const CMD_SC_23201: u32 = 23201;
pub const CMD_CS_23407: u32 = 23407;
pub const CMD_SC_23408: u32 = 23408;
pub const CMD_CS_23802: u32 = 23802;
pub const CMD_SC_23803: u32 = 23803;
pub const CMD_CS_24161: u32 = 24161;
pub const CMD_SC_24162: u32 = 24162;
pub const CMD_CS_24320: u32 = 24320;
pub const CMD_SC_24321: u32 = 24321;
pub const CMD_CS_24326: u32 = 24326;
pub const CMD_SC_24327: u32 = 24327;
pub const CMD_CS_24480: u32 = 24480;
pub const CMD_SC_24481: u32 = 24481;
pub const CMD_CS_24520: u32 = 24520;
pub const CMD_SC_24521: u32 = 24521;
pub const CMD_CS_10011: u32 = 10011;
pub const CMD_SC_10012: u32 = 10012;
pub const CMD_CS_24000: u32 = 24000;
pub const CMD_SC_24001: u32 = 24001;
pub const CMD_CS_24002: u32 = 24002;
pub const CMD_SC_24003: u32 = 24003;
/// 10913: features unlocked at a milestone. The first chapter opens the main
/// menus with this burst; the list is the one the live server sent.
pub const CHAPTER_ONE_FEATURES: [u32; 14] = [43, 36, 33, 31, 19, 18, 56, 1001, 1009, 13, 1012, 67, 1011, 1010];

pub fn sc_unlock_feature_update(features: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    for f in features {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *f as u64);
        put_bytes_field_always(&mut b, 1, &e);
    }
    b
}
/// 20802: the outside attribute refresh the live server pushes right after a
/// team change. One message per member; the client refreshes the team panel
/// from it and black screens on exit when it never arrives.
pub const CMD_SC_OUTSIDE_ATTRIB_NTF: u32 = 20802;

pub fn sc_outside_attrib_ntf(inst_ids: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    for &id in inst_ids {
        put_bytes_field_always(&mut b, 1, &attrib_data_for(id));
    }
    b
}

pub const CMD_SC_CHARACTER_UPDATE_NTF: u32 = 10114;
pub const CMD_CS_MOTIVE_EQUIP: u32 = 20150;
pub const CMD_SC_MOTIVE_EQUIP: u32 = 20151;
pub const CMD_SC_MOTIVE_ADD_NTF: u32 = 20166;
pub const CMD_SC_COLLECTION_DATA_NTF: u32 = 20104;

/// 10114: one character with its current level, exp and equipped motive.
pub fn sc_character_update_ntf(cid: u32, inst: u64, level: u32, exp: u32, motive: u64) -> Vec<u8> {
    let mut c = Vec::new();
    put_varint_field(&mut c, 1, inst);
    put_varint_field(&mut c, 2, cid as u64);
    put_varint_field(&mut c, 3, level as u64);
    put_varint_field(&mut c, 4, exp as u64);
    if motive != 0 {
        put_varint_field(&mut c, 6, motive);
    }
    let mut b = Vec::new();
    put_bytes_field(&mut b, 1, &c);
    b
}

/// 20151: the equip answer, echoing the motive and the character.
pub fn sc_motive_equip(motive: u64, inst: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, motive);
    put_varint_field(&mut b, 3, inst);
    b
}

/// 20104: one world collectible placed by the server (maze reward objects).
pub fn sc_collection_data_ntf(
    uniq: u64,
    cfg: u32,
    status: u32,
    time: u64,
    block: u64,
    loc: (u64, u64, u64),
    from_id: u64,
    from_loc: Option<(u64, u64, u64)>,
) -> Vec<u8> {
    let mut l = Vec::new();
    put_varint_field(&mut l, 1, loc.0);
    put_varint_field(&mut l, 2, loc.1);
    put_varint_field(&mut l, 3, loc.2);
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, uniq);
    put_varint_field(&mut e, 2, cfg as u64);
    put_varint_field(&mut e, 3, status as u64);
    put_varint_field(&mut e, 4, time);
    put_varint_field(&mut e, 5, block);
    put_bytes_field(&mut e, 6, &l);
    // Always present for full collection items; see collection_item_msg.
    put_bytes_field_always(&mut e, 7, &[]);
    put_varint_field(&mut e, 8, 2);
    put_varint_field(&mut e, 9, from_id);
    if let Some(fl) = from_loc {
        let mut l = Vec::new();
        put_varint_field(&mut l, 1, fl.0);
        put_varint_field(&mut l, 2, fl.1);
        put_varint_field(&mut l, 3, fl.2);
        put_bytes_field(&mut e, 10, &l);
    }
    let mut b = Vec::new();
    put_bytes_field(&mut b, 2, &e);
    b
}

/// 20104 reset helper: ntf_list entries with only uniq_id + status=1, as the
/// official server sends when resetting static collection objects.
pub fn sc_collection_reset_list_ntf(ids: &[u64], status: u32) -> Vec<u8> {
    let mut b = Vec::new();
    for &id in ids {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id);
        put_varint_field(&mut e, 3, status as u64);
        put_bytes_field(&mut b, 2, &e);
    }
    b
}

/// 20104 delete helper: packed delete_uid field 1, used for removed dynamic
/// maze children during a reset.
pub fn sc_collection_delete_uid(uids: &[u64]) -> Vec<u8> {
    let mut packed = Vec::new();
    for &u in uids {
        put_varint(&mut packed, u);
    }
    let mut b = Vec::new();
    if !packed.is_empty() {
        put_bytes_field_always(&mut b, 1, &packed);
    }
    b
}

// ---- newbie progress (10850..10856) ---------------------------------------

pub const CMD_CS_NEWBIE_GET_DATA: u32 = 10850;
pub const CMD_SC_NEWBIE_GET_DATA: u32 = 10851;
pub const CMD_SC_NEWBIE_PROGRESS: u32 = 10852;
pub const CMD_CS_NEWBIE_CLAIM_STAGE: u32 = 10853;
pub const CMD_SC_NEWBIE_CLAIM_STAGE: u32 = 10854;
pub const CMD_CS_NEWBIE_CLAIM_NEWBIE: u32 = 10855;
pub const CMD_SC_NEWBIE_CLAIM_NEWBIE: u32 = 10856;

fn newbie_info(id: u32, progress: u64, finished: bool, reward: bool) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, id as u64);
    if progress != 0 {
        put_varint_field(&mut b, 2, progress);
    }
    if finished {
        put_varint_field(&mut b, 3, 1);
    }
    if reward {
        put_varint_field(&mut b, 4, 1);
    }
    b
}

fn newbie_stage(id: u32, unlocked: bool, reward: bool) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, id as u64);
    if unlocked {
        put_varint_field(&mut b, 2, 1);
    }
    if reward {
        put_varint_field(&mut b, 3, 1);
    }
    b
}

/// 10851: SC_Newbie_Get_Data_Response {result 0, stages = field 2, newbies = field 3}.
pub fn sc_newbie_data(stages: &[(u32, bool, bool)], newbies: &[(u32, u64, bool, bool)]) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, unlocked, reward) in stages {
        put_bytes_field_always(&mut b, 2, &newbie_stage(*id, *unlocked, *reward));
    }
    for (id, progress, finished, reward) in newbies {
        put_bytes_field_always(&mut b, 3, &newbie_info(*id, *progress, *finished, *reward));
    }
    b
}

/// 10852: SC_Newbie_Progress_Update_Ntf {newbies = field 1, stages = field 2}.
pub fn sc_newbie_progress(newbies: &[(u32, u64, bool, bool)], stages: &[(u32, bool, bool)]) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, progress, finished, reward) in newbies {
        put_bytes_field_always(&mut b, 1, &newbie_info(*id, *progress, *finished, *reward));
    }
    for (id, unlocked, reward) in stages {
        put_bytes_field_always(&mut b, 2, &newbie_stage(*id, *unlocked, *reward));
    }
    b
}

/// 10854: SC_Newbie_Claim_Stage_Reward_Response {result 0, stage_id = field 2}.
pub fn sc_newbie_claim_stage(stage_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, stage_id as u64);
    b
}

/// 10856: SC_Newbie_Claim_Newbie_Reward_Response {result 0, newbie_id = field 2}.
pub fn sc_newbie_claim_newbie(newbie_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, newbie_id as u64);
    b
}

// ---- task activity (23200..23205) -----------------------------------------

pub const CMD_CS_TASK_ACTIVITY_DATA: u32 = 23200;
pub const CMD_SC_TASK_ACTIVITY_DATA: u32 = 23201;
pub const CMD_CS_TASK_ACTIVITY_REWARD: u32 = 23202;
pub const CMD_SC_TASK_ACTIVITY_REWARD: u32 = 23203;
pub const CMD_CS_TASK_ACTIVITY_CLAIM_ALL: u32 = 23204;
pub const CMD_SC_TASK_ACTIVITY_CLAIM_ALL: u32 = 23205;

/// 23201: SC_Task_Activity_Data_Rsp {result 0, activity_id = 2, activity_data = 3}.
pub fn sc_task_activity_data(activity_id: u32, data: &[(u32, u32, bool, bool)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, activity_id as u64);
    for (id, progress, finished, claimed) in data {
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, *id as u64);
        if *progress != 0 {
            put_varint_field(&mut d, 2, *progress as u64);
        }
        if *finished {
            put_varint_field(&mut d, 3, 1);
        }
        if *claimed {
            put_varint_field(&mut d, 4, 1);
        }
        put_bytes_field_always(&mut b, 3, &d);
    }
    b
}

/// 23203: SC_Task_Activity_Reward_Rsp {result 0, task id = 2, items = 3}.
pub fn sc_task_activity_reward(task_id: u32, items: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, task_id as u64);
    for (iid, cnt) in items {
        let mut it = Vec::new();
        put_varint_field(&mut it, 1, *iid as u64);
        put_varint_field(&mut it, 2, *cnt as u64);
        put_bytes_field_always(&mut b, 3, &it);
    }
    b
}

pub fn base_attribute_rows() -> Vec<(u32, u64, u64, u64)> {
    let mut out: Vec<(u32, u64, u64, u64)> = BASE_ATTRIBUTES
        .iter()
        .map(|&(ty, base)| (ty, base, 0, 0))
        .collect();
    out.push((1150, 0, 0, 0));
    out
}

/// CmdMotiveData for progression/motive notifications.
pub fn prog_motive_data(m: &crate::progression::Motive) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, m.uniq_id);
    put_varint_field(&mut b, 2, m.claim_time);
    put_varint_field(&mut b, 3, m.level as u64);
    put_varint_field(&mut b, 4, m.refine as u64);
    put_varint_field(&mut b, 5, u64::from(m.lock_state));
    put_varint_field(&mut b, 6, m.exp as u64);
    put_varint_field(&mut b, 7, m.break_level as u64);
    put_varint_field(&mut b, 8, m.motive_id as u64);
    if m.skin_id != 0 {
        put_varint_field(&mut b, 9, m.skin_id as u64);
    }
    b
}

/// 20166 SC_Motive_Add_Ntf: reason, repeated CmdMotiveData.
pub fn sc_motive_add_ntf(reason: u32, elems: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, reason as u64);
    for e in elems {
        put_bytes_field_always(&mut b, 2, e);
    }
    b
}

/// 20167 SC_Motive_Remove_Ntf: reason, repeated motive_uniq_id.
pub fn sc_motive_remove_ntf(reason: u32, uniq_ids: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, reason as u64);
    for id in uniq_ids {
        put_varint_field(&mut b, 2, *id);
    }
    b
}

/// CmdEquipmentData: tid, uid, owner_uid, is_lock, refine_level_array, enchant_data.
pub fn prog_equipment_data(e: &crate::progression::Equip) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, e.tid as u64);
    put_varint_field(&mut b, 2, e.uid);
    if e.owner_uid != 0 {
        put_varint_field(&mut b, 3, e.owner_uid);
    }
    if e.is_lock {
        put_varint_field(&mut b, 4, 1);
    }
    for &lv in &e.refine {
        put_varint_field(&mut b, 5, lv as u64);
    }
    if !e.enchant_slots.is_empty() || e.enchant_candidate != 0 || e.total_enchant != 0 {
        let mut ed = Vec::new();
        for &(id, lv) in &e.enchant_slots {
            let mut s = Vec::new();
            put_varint_field(&mut s, 1, id as u64);
            put_varint_field(&mut s, 2, lv as u64);
            put_bytes_field_always(&mut ed, 1, &s);
        }
        if e.enchant_candidate != 0 {
            put_varint_field(&mut ed, 2, e.enchant_candidate as u64);
        }
        if e.total_enchant != 0 {
            put_varint_field(&mut ed, 3, e.total_enchant as u64);
        }
        put_bytes_field_always(&mut b, 6, &ed);
    }
    b
}

/// 22008 SC_Equipment_Add_Ntf: repeated CmdEquipmentData field 1.
pub fn sc_equipment_add_ntf(elems: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    for e in elems {
        put_bytes_field_always(&mut b, 1, e);
    }
    b
}

/// 22009 SC_Equipment_Remove_Ntf: repeated uid field 1.
pub fn sc_equipment_remove_ntf(uids: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    for u in uids {
        put_varint_field(&mut b, 1, *u);
    }
    b
}

/// 23205: SC_Task_Activity_Claim_All_Rsp {result 0, activity id = 2, packed task ids = 3}.
pub fn sc_task_activity_claim_all(activity_id: u32, ids: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, activity_id as u64);
    if !ids.is_empty() {
        let mut packed = Vec::new();
        for id in ids {
            put_varint(&mut packed, *id as u64);
        }
        put_bytes_field_always(&mut b, 3, &packed);
    }
    b
}


#[cfg(test)]
mod attr_zero_tests {
    use super::*;

    #[test]
    fn fin_enter_map_keeps_zero_player_attr_values_on_wire() {
        let b = sc_fin_enter_map(1, 900001001001, b"name", b"", 1, true, &[], 0, &[], &[], (1, 1, 1, 0), &[], 240, 0, &[], 900001001001, None, 0, 1001);
        let outer = parse_fields(&b);
        let role_info = field_bytes(&outer, 4).expect("role_info");
        let ri = parse_fields(role_info);
        let base = field_bytes(&ri, 1).expect("base_info");
        let bf = parse_fields(base);
        let mut saw_type2 = false;
        let mut saw_type4 = false;
        for fl in &bf {
            if let Field::Bytes(5, a) = fl {
                let af = parse_fields(a);
                let ty = field_varint(&af, 1).unwrap_or(0);
                if ty == 2 {
                    let has_val = af.iter().any(|x| matches!(x, Field::Varint(3, _)));
                    assert!(has_val, "PlayerAttr type 2 must carry explicit value_uint32");
                    saw_type2 = true;
                }
                if ty == 4 {
                    let has_val = af.iter().any(|x| matches!(x, Field::Varint(4, _)));
                    assert!(has_val, "PlayerAttr type 4 must carry explicit value_int64");
                    saw_type4 = true;
                }
            }
        }
        assert!(saw_type2 && saw_type4);
    }

    #[test]
    fn fin_enter_map_and_attr_update_carry_live_stamina_and_fulltime() {
        let fulltime = 1_798_236_802_044u64;
        let b = sc_fin_enter_map(1, 900001001001, b"name", b"", 1, true, &[], 0, &[], &[], (1, 1, 1, 0), &[], 150, fulltime, &[], 900001001001, None, 0, 1001);
        let outer = parse_fields(&b);
        let role_info = field_bytes(&outer, 4).expect("role_info");
        let ri = parse_fields(role_info);
        let base = field_bytes(&ri, 1).expect("base_info");
        let mut attr3 = None;
        let mut attr4 = None;
        for fl in parse_fields(base) {
            if let Field::Bytes(5, a) = fl {
                let af = parse_fields(a);
                match field_varint(&af, 1) {
                    Some(3) => attr3 = field_varint(&af, 3),
                    Some(4) => attr4 = field_varint(&af, 4),
                    _ => {}
                }
            }
        }
        assert_eq!(attr3, Some(150));
        assert_eq!(attr4, Some(fulltime));

        let u = sc_player_attr_update_ntf(&[(3, 150, false), (4, fulltime, true)]);
        let rows: Vec<&[u8]> = parse_fields(&u)
            .iter()
            .filter_map(|f| match f {
                Field::Bytes(1, b) => Some(*b),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 2);
        let a3 = parse_fields(rows[0]);
        assert_eq!(field_varint(&a3, 1), Some(3));
        assert_eq!(field_varint(&a3, 3), Some(150));
        assert!(a3.iter().all(|f| !matches!(f, Field::Varint(4, _))));
        let a4 = parse_fields(rows[1]);
        assert_eq!(field_varint(&a4, 1), Some(4));
        assert_eq!(field_varint(&a4, 4), Some(fulltime));
        assert!(a4.iter().all(|f| !matches!(f, Field::Varint(3, _))));
    }

    #[test]
    fn fin_enter_map_emits_role_info_global_conf_from_authored_config() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if crate::systems::tables().is_none() {
            crate::systems::init(&dir);
        }
        let Some(cfg) = crate::progression::stamina_config() else {
            eprintln!("skip: no gameplay.json p_serverglobalconfig");
            return;
        };
        let fields = cfg.global_conf_fields();
        assert_eq!(fields, [(3, 240), (4, 9999), (5, 360)]);
        let b = sc_fin_enter_map(
            1,
            900001001001,
            b"name",
            b"",
            1,
            true,
            &[],
            0,
            &[],
            &[],
            (1, 1, 1, 0),
            &[],
            240,
            0,
            &fields,
            900001001001,
            None,
            0,
            1001,
        );
        let outer = parse_fields(&b);
        assert_eq!(field_varint(&outer, 2), Some(1), "role_id");
        assert_eq!(
            field_varint(&outer, 3),
            Some(900001001001),
            "outer map_id#3 must stay intact"
        );
        let role_info = field_bytes(&outer, 4).expect("role_info#4");
        let ri = parse_fields(role_info);
        assert!(field_bytes(&ri, 1).is_some(), "base_info#1");
        let conf = field_bytes(&ri, 3).expect("role_info.global_conf#3");
        let cf = parse_fields(conf);
        assert_eq!(field_varint(&cf, 3), Some(240), "stamina_regen_max");
        assert_eq!(field_varint(&cf, 4), Some(9999), "max_stamina");
        assert_eq!(field_varint(&cf, 5), Some(360), "stamina_regen_interval");
        assert_eq!(cf.len(), 3, "only authored stamina config fields are sent");
        assert!(cf
            .iter()
            .all(|f| matches!(f, Field::Varint(n, _) if matches!(*n, 3 | 4 | 5))));
    }

    #[test]
    fn fin_enter_map_omits_global_conf_when_authored_config_missing() {
        let b = sc_fin_enter_map(1, 900001001001, b"name", b"", 1, true, &[], 0, &[], &[], (1, 1, 1, 0), &[], 240, 0, &[], 900001001001, None, 0, 1001);
        let outer = parse_fields(&b);
        let role_info = field_bytes(&outer, 4).expect("role_info");
        let ri = parse_fields(role_info);
        assert!(field_bytes(&ri, 1).is_some(), "base_info#1 still present");
        assert!(
            field_bytes(&ri, 3).is_none(),
            "global_conf#3 must be omitted rather than fabricated"
        );
    }
}



#[cfg(test)]
mod temp_team_proto_tests {
    use super::*;

    fn ensure_temp_profiles() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        crate::attributes::init(&dir);
    }

    fn bytes_field(msg: &[u8], num: u32) -> Vec<Vec<u8>> {
        parse_fields(msg)
            .into_iter()
            .filter_map(|f| match f {
                Field::Bytes(n, b) if n == num => Some(b.to_vec()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn temp_inst_ids_are_unique_and_not_template_ids() {
        let a = temp_character_inst_id(3648667684, 13, 0);
        let b = temp_character_inst_id(3648667684, 13, 1);
        assert_ne!(a, b);
        assert!(a >= 74_000_000_000_000_000);
        assert_ne!(a, 1_011_001);
        assert_ne!(b, 1_011_002);
        assert_eq!(a, temp_character_inst_id(3648667684, 13, 0));
        assert_ne!(a, temp_character_inst_id(3648667684, 12, 0));
        assert_ne!(a, temp_character_inst_id(3648667685, 13, 0));
        assert_ne!(a, owned_inst_id(1002));
        assert_ne!(a, owned_inst_id(1001));
    }

    #[test]
    fn temp_character_add_carries_source_and_profile_attrs() {
        ensure_temp_profiles();
        let inst = 74_000_000_000_000_000u64;
        let body = sc_tmp_character_add_ntf(&[(inst, 1011001)]);
        let outer = parse_fields(&body);
        let td_bytes = bytes_field(&body, 1).into_iter().next().expect("23302 list#1");
        let td = parse_fields(&td_bytes);
        assert_eq!(field_varint(&td, 1), Some(inst));
        assert_eq!(field_varint(&td, 2), Some(1011001));
        assert_eq!(field_varint(&td, 3), Some(1), "source must be TMP_TEAM (1)");
        let attrs = bytes_field(&td_bytes, 4);
        assert_eq!(attrs.len(), 13, "P_TmpCharacterTable profile has 13 rows");
        let a0 = parse_fields(&attrs[0]);
        assert_eq!(field_varint(&a0, 1), Some(101));
        assert_eq!(field_varint(&a0, 2), Some(43_524_744));
        let _ = outer;
    }

    #[test]
    fn set_tmp_team_rsp_matches_official_shape() {
        ensure_temp_profiles();
        let r = 3_648_667_684u64;
        let i0 = temp_character_inst_id(r, 13, 0);
        let i1 = temp_character_inst_id(r, 13, 1);
        let members = [(i0, 1002u32), (i1, 1001u32)];
        let body = sc_set_tmp_team_rsp(6, 100010135, 1, 13, &members, &[1011001, 1011002], 1);
        let outer = parse_fields(&body);
        assert_eq!(field_varint(&outer, 2), Some(6));
        let ts_b = bytes_field(&body, 3).into_iter().next().expect("team_src");
        let ts = parse_fields(&ts_b);
        assert_eq!(field_varint(&ts, 1), Some(100010135));
        assert_eq!(field_varint(&ts, 2), Some(1));
        let cur_b = bytes_field(&body, 4).into_iter().next().expect("cur_team");
        let cur = parse_fields(&cur_b);
        assert_eq!(field_varint(&cur, 1), Some(6));
        assert_eq!(field_varint(&cur, 3), Some(1), "using_member_slot");
        let td_b = bytes_field(&cur_b, 4).into_iter().next().expect("team_data");
        let td = parse_fields(&td_b);
        assert_eq!(field_varint(&td, 1), Some(13), "team_id must be the P_TmpTeamTable id");
        let members_b = bytes_field(&td_b, 3);
        assert_eq!(members_b.len(), 2);
        let m0 = parse_fields(&members_b[0]);
        assert_eq!(field_varint(&m0, 1), Some(1));
        assert_eq!(field_varint(&m0, 2), Some(i0));
        assert_eq!(field_varint(&m0, 3), Some(1002), "slot1 is selected main Hugin");
        let m1 = parse_fields(&members_b[1]);
        assert_eq!(field_varint(&m1, 1), Some(2));
        assert_eq!(field_varint(&m1, 2), Some(i1));
        assert_eq!(field_varint(&m1, 3), Some(1001), "slot2 is sibling Munin");

        let ad = bytes_field(&cur_b, 6);
        assert_eq!(ad.len(), 2);
        let p0 = parse_fields(&ad[0]);
        assert_eq!(field_varint(&p0, 1), Some(i0));
        assert_eq!(bytes_field(&ad[0], 2).len(), 13);
        let p1 = parse_fields(&ad[1]);
        assert_eq!(field_varint(&p1, 1), Some(i1));
        assert_eq!(bytes_field(&ad[1], 2).len(), 13, "each member gets its own tmp profile");
        assert_eq!(bytes_field(&cur_b, 7).len(), 2);
    }

    #[test]
    fn tmp_del_is_packed_varints() {
        let a = 74_000_000_000_000_123u64;
        let b = 74_000_000_000_000_456u64;
        let body = sc_tmp_character_del_ntf(&[a, b]);
        let outer = parse_fields(&body);
        assert_eq!(outer.len(), 1, "one packed field, not one field per id");
        let packed = bytes_field(&body, 1).into_iter().next().expect("packed list#1");
        let mut i = 0usize;
        assert_eq!(get_varint(&packed, &mut i), Some(a));
        assert_eq!(get_varint(&packed, &mut i), Some(b));
        assert_eq!(i, packed.len());
    }

    #[test]
    fn account_login_carries_brief_role_id() {
        let body = sc_account_login(b"acct", 976, 0, 3_648_667_684);
        let br_b = bytes_field(&body, 6).into_iter().next().expect("brief_role");
        let br = parse_fields(&br_b);
        assert_eq!(field_varint(&br, 1), Some(3_648_667_684));
    }

    #[test]
    fn outside_attrib_ntf_carries_temp_inst_and_rows() {
        ensure_temp_profiles();
        let inst = 74_000_000_000_000_000u64;
        let body = sc_tmp_outside_attrib_ntf(inst, 1011001);
        let data_b = bytes_field(&body, 1).into_iter().next().expect("data#1");
        let data = parse_fields(&data_b);
        assert_eq!(field_varint(&data, 1), Some(inst));
        assert_eq!(bytes_field(&data_b, 2).len(), 13);
    }
}

#[cfg(test)]
mod map_ready_tests {
    use super::*;

    fn bytes_field(msg: &[u8], num: u32) -> Vec<Vec<u8>> {
        parse_fields(msg)
            .into_iter()
            .filter_map(|f| match f {
                Field::Bytes(n, b) if n == num => Some(b.to_vec()),
                _ => None,
            })
            .collect()
    }

    fn unpack_u64s(data: &[u8]) -> Vec<u64> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < data.len() {
            out.push(get_varint(data, &mut i).unwrap_or(0));
        }
        out
    }

    #[test]
    fn map_ready_ntf_carries_savepoints_born_type_and_location() {
        let body = sc_map_ready_ntf(
            101_001_001_001,
            Some([137_642, 31_512, 32_145]),
            1101,
            2,
            &[1101, 1202_0003],
            &[1001, 1002],
            Some(4500),
        );
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 1), Some(101_001_001_001));
        let loc_b = bytes_field(&body, 3);
        let loc = parse_fields(&loc_b[0]);
        assert_eq!(field_varint(&loc, 1), Some(137_642));
        assert_eq!(field_varint(&loc, 2), Some(31_512));
        assert_eq!(field_varint(&loc, 3), Some(32_145));
        assert_eq!(field_varint(&f, 4), Some(1101));
        assert_eq!(field_varint(&f, 5), Some(2));
        let sp = bytes_field(&body, 6);
        assert_eq!(unpack_u64s(&sp[0]), vec![1101, 1202_0003]);
        let tp = bytes_field(&body, 7);
        assert_eq!(unpack_u64s(&tp[0]), vec![1001, 1002]);
        let rot_b = bytes_field(&body, 9);
        let rot = parse_fields(&rot_b[0]);
        assert_eq!(field_varint(&rot, 2), Some(4500));
    }

    #[test]
    fn packed_unlock_condition_update_parses_as_varints() {
        let body = sc_unlock_condition_update(&[415_003_101, 42]);
        let c = bytes_field(&body, 1);
        assert_eq!(unpack_u64s(&c[0]), vec![415_003_101, 42]);
    }

    #[test]
    fn collection_operate_full_carries_from_location() {
        let body = sc_collection_operate_item(
            1_000_000_014,
            12010,
            3,
            1_797_931_000,
            1_000_010_010_01,
            (137_642, 31_512, 32_145),
            303_004,
            Some((137_707, 31_513, 32_145)),
        );
        let item_b = bytes_field(&body, 2);
        let item = parse_fields(&item_b[0]);
        assert_eq!(field_varint(&item, 1), Some(1_000_000_014));
        assert_eq!(field_varint(&item, 2), Some(12010));
        assert_eq!(field_varint(&item, 3), Some(3));
        assert_eq!(field_varint(&item, 8), Some(2));
        assert_eq!(field_varint(&item, 9), Some(303_004));
        let fl_b = bytes_field(&item_b[0], 10);
        let fl = parse_fields(&fl_b[0]);
        assert_eq!(field_varint(&fl, 1), Some(137_707));
    }

    #[test]
    fn collection_full_items_always_have_rotation_field() {
        let item = collection_item_msg(
            1_000_000_014,
            12010,
            3,
            1_797_931_000,
            1_000_010_010_01,
            (137_642, 31_512, 32_145),
            None,
            0,
            None,
        );
        let f = parse_fields(&item);
        assert!(
            f.iter().any(|x| matches!(x, Field::Bytes(7, _))),
            "rotation#7 must be present even when zero (client SpawnDirection crash)"
        );
        // A non-zero rotation is preserved.
        let rotated = collection_item_msg(
            1_000_000_015,
            12010,
            3,
            1_797_931_000,
            1_000_010_010_01,
            (137_642, 31_512, 32_145),
            Some((1, 2, 3)),
            0,
            None,
        );
        let rf = parse_fields(&rotated);
        let rot = bytes_field(&rotated, 7);
        assert!(rf.iter().any(|x| matches!(x, Field::Bytes(7, _))));
        assert_eq!(field_varint(&parse_fields(&rot[0]), 1), Some(1));
    }

    #[test]
    fn region_progress_rsp_groups_discovered_subregions() {
        let b = sc_region_progress_rsp(&[
            (100_001_001, 100_001_001_002),
            (100_001_001, 100_001_001_001),
            (100_001_002, 100_001_002_001),
        ]);
        let f = parse_fields(&b);
        assert_eq!(field_varint(&f, 1).unwrap_or(0), 0);
        let regions = bytes_field(&b, 2);
        assert_eq!(regions.len(), 2);
        let r1 = parse_fields(&regions[0]);
        assert_eq!(field_varint(&r1, 1), Some(100_001_001));
        let subs = bytes_field(&regions[0], 2);
        assert_eq!(subs.len(), 2);
        assert_eq!(field_varint(&parse_fields(&subs[0]), 1), Some(100_001_001_002));
    }
}

#[cfg(test)]
mod task_get_rsp_tests {
    use super::*;

    #[test]
    fn empty_task_data_emits_empty_body_not_zero_length_entry() {
        assert!(sc_task_get_rsp(&[]).is_empty());
        assert_eq!(sc_task_get_rsp(&[]), Vec::<u8>::new());
        assert_ne!(sc_task_get_rsp(&[]), vec![0x12, 0x02, 0x12, 0x00]);
    }

    #[test]
    fn non_empty_task_keeps_entry_and_task_field_shape() {
        let b = sc_task_get_rsp(&[0x08, 0x99, 0xf2, 0x01]);
        // outer tasks#2 -> entry{ task#2 -> task_data }
        assert_eq!(
            b,
            vec![0x12, 0x06, 0x12, 0x04, 0x08, 0x99, 0xf2, 0x01]
        );
        let outer = parse_fields(&b);
        let entry = field_bytes(&outer, 2).expect("tasks entry");
        let entry_fields = parse_fields(entry);
        assert_eq!(field_bytes(&entry_fields, 2), Some(&[0x08, 0x99, 0xf2, 0x01][..]));
    }

    #[test]
    fn many_skips_empty_payloads_and_preserves_order() {
        let a = vec![0x08, 0x01];
        let b = vec![0x08, 0x02];
        let many = sc_task_get_rsp_many(&[Vec::new(), a.clone(), Vec::new(), b.clone()]);
        let outer = parse_fields(&many);
        let entries: Vec<&[u8]> = outer
            .iter()
            .filter_map(|f| match f {
                Field::Bytes(2, data) => Some(*data),
                _ => None,
            })
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(field_bytes(&parse_fields(entries[0]), 2), Some(a.as_slice()));
        assert_eq!(field_bytes(&parse_fields(entries[1]), 2), Some(b.as_slice()));
        assert!(sc_task_get_rsp_many(&[Vec::new(), Vec::new()]).is_empty());
        assert!(sc_task_get_rsp_many(&[]).is_empty());
    }
}

pub const CMD_CS_10502: u32 = 10502;
pub const CMD_SC_10503: u32 = 10503;
pub const CMD_SC_10504: u32 = 10504;
pub const CMD_CS_23500: u32 = 23500;
pub const CMD_SC_23501: u32 = 23501;
pub const CMD_CS_23502: u32 = 23502;
pub const CMD_SC_23503: u32 = 23503;
pub const CMD_CS_23504: u32 = 23504;
pub const CMD_SC_23505: u32 = 23505;
pub const CMD_CS_23506: u32 = 23506;
pub const CMD_SC_23507: u32 = 23507;
pub const CMD_CS_23508: u32 = 23508;
pub const CMD_SC_23509: u32 = 23509;
pub const CMD_SC_20025: u32 = 20025;
pub fn sc_expose_region_count_ntf(block_id: u64, expose_count: u32) -> Vec<u8> {
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, block_id);
    put_varint_field(&mut e, 2, expose_count as u64);
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 1, &e);
    b
}

pub const CMD_SC_21208: u32 = 21208;
pub const CMD_CS_21209: u32 = 21209;
pub const CMD_SC_21210: u32 = 21210;
pub const CMD_CS_22600: u32 = 22600;
pub const CMD_SC_22601: u32 = 22601;

/// SC_Player_Attr_Update_Ntf (10205): repeated PlayerAttr updates.
/// Each tuple is `(attr_type, value, is_int64)`: uint32 attrs encode field 3,
/// int64 attrs (e.g. fulltime attr 4) encode field 4, matching official wire.
pub fn sc_player_attr_update_ntf(attrs: &[(u32, u64, bool)]) -> Vec<u8> {
    let mut b = Vec::new();
    for &(ty, val, is64) in attrs {
        let mut a = Vec::new();
        put_varint_field(&mut a, 1, ty as u64);
        if is64 {
            put_varint_field_always(&mut a, 4, val);
        } else {
            put_varint_field_always(&mut a, 3, val);
        }
        put_bytes_field_always(&mut b, 1, &a);
    }
    b
}

#[cfg(test)]
mod team_gem_proto_tests {
    use super::*;

    fn bytes_fields(msg: &[u8], num: u32) -> Vec<Vec<u8>> {
        parse_fields(msg)
            .into_iter()
            .filter_map(|f| match f {
                Field::Bytes(n, b) if n == num => Some(b.to_vec()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn update_team_echoes_gem_slots_and_keeps_gemless_shape() {
        let members = [
            (owned_inst_id(1001), 1001u32),
            (owned_inst_id(1008), 1008u32),
        ];
        let mut gems = TeamGems::new();
        gems.insert(
            owned_inst_id(1001),
            vec![GemSlot { slot: 1, item_id: 21_501_028, state: 1 }],
        );

        // Gemless byte shape must be identical to the legacy builder.
        let legacy = sc_character_update_team(&members, 1);
        assert_eq!(legacy, sc_character_update_team_with_gems(&members, 1, &TeamGems::new()));

        let body = sc_character_update_team_with_gems(&members, 1, &gems);
        let outer = parse_fields(&body);
        assert_eq!(field_varint(&outer, 1), None, "result 0 omitted");
        assert_eq!(field_varint(&outer, 3), Some(1), "using_member_slot");
        let td_b = bytes_fields(&body, 2).into_iter().next().expect("team_data");
        assert_eq!(field_varint(&parse_fields(&td_b), 1), Some(1), "team_id");
        let member_b = bytes_fields(&td_b, 3);
        assert_eq!(member_b.len(), 2);

        let m0 = parse_fields(&member_b[0]);
        assert_eq!(field_varint(&m0, 1), Some(1));
        assert_eq!(field_varint(&m0, 2), Some(owned_inst_id(1001)));
        assert_eq!(field_varint(&m0, 3), Some(1001));
        let g0 = bytes_fields(&member_b[0], 4);
        assert_eq!(g0.len(), 1, "member 1 carries one gem_slot");
        // Exact captured GemSlotData encoding for slot 1 / item 21501028 / state 1.
        assert_eq!(
            g0[0],
            vec![0x08, 0x01, 0x10, 0xe4, 0xa8, 0xa0, 0x0a, 0x18, 0x01]
        );
        let gf = parse_fields(&g0[0]);
        assert_eq!(field_varint(&gf, 1), Some(1));
        assert_eq!(field_varint(&gf, 2), Some(21_501_028));
        assert_eq!(field_varint(&gf, 3), Some(1));

        // Member 2 has no gem_slots field and no extra bytes.
        assert!(bytes_fields(&member_b[1], 4).is_empty());
        let m1 = parse_fields(&member_b[1]);
        assert_eq!(m1.len(), 3, "only slot, inst_id, character_id fields");
        assert_eq!(field_varint(&m1, 1), Some(2));
        assert_eq!(field_varint(&m1, 2), Some(owned_inst_id(1008)));
        assert_eq!(field_varint(&m1, 3), Some(1008));
    }

    #[test]
    fn team_data_pairs_with_gems_only_adds_field_four_for_gem_members() {
        let members = [
            (owned_inst_id(1001), 1001u32),
            (owned_inst_id(1008), 1008u32),
            (owned_inst_id(1503), 1503u32),
            (owned_inst_id(1016), 1016u32),
        ];
        let mut gems = TeamGems::new();
        gems.insert(
            owned_inst_id(1503),
            vec![GemSlot { slot: 3, item_id: 21_501_037, state: 2 }],
        );
        let td = team_data_pairs_with_gems(1, &members, &gems);
        let members_b = bytes_fields(&td, 3);
        assert_eq!(members_b.len(), 4);
        assert!(bytes_fields(&members_b[0], 4).is_empty());
        assert!(bytes_fields(&members_b[1], 4).is_empty());
        let g = bytes_fields(&members_b[2], 4);
        assert_eq!(g.len(), 1);
        assert_eq!(field_varint(&parse_fields(&g[0]), 1), Some(3));
        assert_eq!(field_varint(&parse_fields(&g[0]), 2), Some(21_501_037));
        assert_eq!(field_varint(&parse_fields(&g[0]), 3), Some(2));
        assert!(bytes_fields(&members_b[3], 4).is_empty());
    }

    #[test]
    fn update_team_result_error_is_only_result_field() {
        let body = sc_character_update_team_result(1119);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 1), Some(1119));
        assert!(field_bytes(&f, 2).is_none(), "no team_data on rejection");
        assert!(body == vec![0x08, 0xdf, 0x08]);
    }
}

#[cfg(test)]
mod mail_wire_tests {
    use super::*;

    #[test]
    fn static_and_wire_mail_builders_encode_identically() {
        let legacy = sc_mail_list(&[(1, &[(770_002, 100)], "Title", "Body")]);
        let wire = sc_mail_list_wire(&[MailWire {
            id: 1,
            items: &[(770_002, 100)],
            title: "Title",
            sender: "Operations Team",
            body: "Body",
            sent_at_secs: 1_797_386_400,
            expires_at_secs: PERMANENT_MAIL_EXPIRES_AT_SECS,
            read: false,
            claimed: false,
        }]);
        assert_eq!(legacy, wire, "20601 static encoding must be unchanged");

        let legacy_add = sc_mail_add_del(&[(1, &[(770_002, 100)], "Title", "Body")], &[5, 6]);
        let wire_add = sc_mail_add_del_wire(
            &[MailWire {
                id: 1,
                items: &[(770_002, 100)],
                title: "Title",
                sender: "Operations Team",
                body: "Body",
                sent_at_secs: 1_797_386_400,
                expires_at_secs: PERMANENT_MAIL_EXPIRES_AT_SECS,
                read: false,
                claimed: false,
            }],
            &[5, 6],
        );
        assert_eq!(legacy_add, wire_add, "20612 static encoding must be unchanged");
    }

    #[test]
    fn admin_mail_entry_carries_subject_sender_body_and_attachments() {
        let body = sc_mail_list_wire(&[MailWire {
            id: 1001,
            items: &[(770_002, 100)],
            title: "Admin Subject",
            sender: "Blueprint",
            body: "Admin Body",
            sent_at_secs: 1_800_000_000,
            expires_at_secs: 1_900_000_000,
            read: false,
            claimed: false,
        }]);
        let outer = parse_fields(&body);
        assert_eq!(field_varint(&outer, 2), Some(u64::MAX), "count = -1 (all)");
        let entry = field_bytes(&outer, 3).expect("mail entry");
        let f = parse_fields(entry);
        assert_eq!(field_varint(&f, 1), Some(1001));
        assert_eq!(field_varint(&f, 7), None, "unread mail omits open");
        assert_eq!(field_varint(&f, 8), Some(1_800_000_000), "sent_at");
        assert_eq!(field_varint(&f, 11), None, "unclaimed mail omits has_rcv_attach");
        assert_eq!(field_varint(&f, 12), Some(1));
        assert_eq!(field_varint(&f, 13), Some(1_900_000_000), "expires_at");
        let att = field_bytes(&f, 6).expect("attachment");
        let af = parse_fields(att);
        assert_eq!(field_varint(&af, 1), Some(770_002));
        assert_eq!(field_varint(&af, 2), Some(100));
        let content = field_bytes(&f, 14).expect("content");
        let cf = parse_fields(content);
        assert_eq!(field_bytes(&cf, 1), Some(&b"en_US"[..]));
        assert_eq!(field_bytes(&cf, 2), Some(&b"Admin Subject"[..]), "subject");
        assert_eq!(field_bytes(&cf, 3), Some(&b"Blueprint"[..]), "sender");
        assert_eq!(field_bytes(&cf, 4), Some(&b"Admin Body"[..]), "body");
    }

    #[test]
    fn claimed_and_open_are_encoded_from_mail_flags() {
        let body = sc_mail_list_wire(&[MailWire {
            id: 1002,
            items: &[(770_002, 5)],
            title: "Already Claimed",
            sender: "Blueprint",
            body: "Body",
            sent_at_secs: 1_800_000_000,
            expires_at_secs: PERMANENT_MAIL_EXPIRES_AT_SECS,
            read: true,
            claimed: true,
        }]);
        let outer = parse_fields(&body);
        let entry = field_bytes(&outer, 3).expect("mail entry");
        let f = parse_fields(entry);
        assert_eq!(field_varint(&f, 7), Some(1), "open from read state");
        assert_eq!(field_varint(&f, 11), Some(1), "has_rcv_attach from claimed state");
        assert_eq!(
            field_varint(&f, 13),
            Some(PERMANENT_MAIL_EXPIRES_AT_SECS),
            "permanent mail keeps official 4102444800 wire value"
        );
    }

    #[test]
    fn recv_one_already_claimed_and_del_all_read_results() {
        let ok = sc_mail_recv_one(1001);
        let okf = parse_fields(&ok);
        assert_eq!(field_varint(&okf, 1), None, "success result 0 omitted");
        assert_eq!(field_varint(&okf, 2), Some(1001));
        let already = sc_mail_recv_one_result(ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV, 1001);
        let af = parse_fields(&already);
        assert_eq!(field_varint(&af, 1), Some(3900));
        assert_eq!(field_varint(&af, 2), Some(1001));
        let not_found = sc_mail_recv_one_result(ENM_TEXT_MAIL_NOT_FOUND, 1001);
        assert_eq!(field_varint(&parse_fields(&not_found), 1), Some(3901));
        let del_all = sc_mail_del_all_read_result(0);
        assert!(!del_all.is_empty(), "20609 must not send an empty body");
        let df = parse_fields(&del_all);
        assert!(matches!(df.first(), Some(Field::Varint(1, 0))), "explicit result 0");
    }
}

#[cfg(test)]
mod sc_account_login_refusal_tests {
    use super::*;

    #[test]
    fn refusal_parses_as_nonzero_result_only() {
        let body = sc_account_login_refusal(LOGIN_RESULT_REFUSED);
        let fields = parse_fields(&body);
        assert_eq!(fields.len(), 1, "refusal must carry only field 1 result");
        assert_eq!(field_varint(&fields, 1), Some(1805));
        assert_eq!(field_varint(&fields, 2), None, "no connect_identify_id");
        assert_eq!(field_varint(&fields, 3), None, "no world_id");
        assert_eq!(field_varint(&fields, 5), None, "no timestamp");
        assert!(field_bytes(&fields, 6).is_none(), "no brief_role");
        assert!(field_bytes(&fields, 8).is_none(), "no userid echo");
    }

    #[test]
    fn refusal_never_encodes_zero_result() {
        let body = sc_account_login_refusal(0);
        let fields = parse_fields(&body);
        assert_eq!(field_varint(&fields, 1), Some(LOGIN_RESULT_REFUSED));
        assert_ne!(field_varint(&fields, 1), Some(0));
    }
}

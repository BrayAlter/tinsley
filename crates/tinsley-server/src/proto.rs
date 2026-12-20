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
pub const CMD_CS_DAILY_MISSION_QUERY: u32 = 21150;
pub const CMD_SC_DAILY_MISSION_QUERY: u32 = 21151;
pub const CMD_CS_INIT_ROLE_GENDER_AND_NAME: u32 = 10020;
pub const CMD_SC_INIT_ROLE_GENDER_AND_NAME: u32 = 10021;
pub const CMD_CS_IDLE_STATE_REPORT_REQ: u32 = 20017;
pub const CMD_SC_IDLE_STATE_REPORT_RSP: u32 = 20018;

/// Default world map id (the Lua falls back to this when SC_Role_Login.map_id is 0).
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

pub fn put_bytes_field(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    if data.is_empty() {
        return;
    }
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
pub fn sc_account_login(userid: &[u8], world_id: u32, timestamp: i64) -> Vec<u8> {
    let mut b = Vec::new();
    // 1 result = 0 (success, omitted)
    put_varint_field(&mut b, 2, 0); // connect_identify_id
    put_varint_field(&mut b, 3, world_id as u64);
    if timestamp != 0 {
        put_tag(&mut b, 5, 0);
        put_varint(&mut b, timestamp as u64);
    }
    put_bytes_field(&mut b, 8, userid);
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
pub fn sc_enter_map(role_id: u64, map_id: u64) -> Vec<u8> {
    let mut mi = Vec::new();
    put_varint_field(&mut mi, 1, 480); // current_gametime (minutes)
    put_varint_field(&mut mi, 2, 0); // weather
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, role_id);
    put_varint_field(&mut b, 3, map_id);
    put_bytes_field(&mut b, 5, &mi);
    b
}

/// SC_Fin_Enter_Map (10016): result 0, role_id, map_id, role_info, world_map_id.
pub fn sc_fin_enter_map(role_id: u64, map_id: u64, role_name: &[u8]) -> Vec<u8> {
    let mut base = Vec::new();
    put_varint_field(&mut base, 1, role_id);
    put_bytes_field(&mut base, 2, role_name);
    // 6 role_name_inited: omitted (= false) so the client starts the
    // create-role flow (prologue, detective select, naming) after entering.
    let mut ri = Vec::new();
    put_bytes_field(&mut ri, 1, &base);
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, role_id);
    put_varint_field(&mut b, 3, map_id);
    put_bytes_field(&mut b, 4, &ri);
    put_varint_field(&mut b, 10, WORLD_MAP_ID);
    b
}

/// SC_Map_Ready_Ntf (10017).
pub fn sc_map_ready_ntf(map_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, map_id);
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

//! Persistent temporary-team state and wire transitions.
//!
//! Evidence: `docs/TEMP-TEAM-AND-CLOCK-EVIDENCE.md` section 1.
//!
//! Design notes / intentionally documented gaps:
//! - One client-side temp-team container exists, but the server keeps a stack of
//!   active sources. Only the top source is pushed to the client (23302/23303).
//!   Popping the top source restores the previous source, and popping the last
//!   source restores the full saved normal team. Official captures never show
//!   two simultaneous sources, so overlap ordering is an explicit inference (U1).
//! - Instance ids are opaque 64-bit values allocated by a persisted allocator
//!   keyed by (role_id, source) and are never derived from a template id. Map
//!   teams use a deterministic role+map derivation for their first allocation
//!   (then remain persisted), matching the capture-B requirement that a map-entry
//!   team has a stable id without a prior CS 10132.
//! - Official reconnect-with-temp-active is not captured (U2); persisting the
//!   stack and allocation table in `progression::State` makes 23300/23301,
//!   10121/10150, 20800/20801 and 20802 return the same ids after reconnect.
//! - Per-member temporary liquid values are not present anywhere in current PS
//!   state. We preserve an optional persisted map and omit zero values exactly
//!   like the official restore for a zero-liquid member; nonzero captured values
//!   would require a state source not available in this codebase (U6-adjacent).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

use crate::proto;

/// Official-like opaque namespace for story/world temp characters (~7.36e16).
pub const TEMP_INST_ID_BASE: u64 = 73_624_064_726_741_900;
/// Deterministic namespace for map-entry temp characters (~7.22e16).
pub const MAP_INST_ID_BASE: u64 = 72_229_883_983_080_000;
const TEMP_ROLE_SPAN: u64 = 1_000_000_000_000;
const MAP_ID_SPAN: u64 = 1_000_000_000_000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TempSource {
    #[serde(default)]
    pub team_type: u32,
    #[serde(default)]
    pub src: u64,
    #[serde(default)]
    pub src_ext: u64,
}

impl TempSource {
    pub fn new(team_type: u32, src: u64, src_ext: u64) -> Self {
        Self { team_type, src, src_ext }
    }
    pub fn is_clear(&self) -> bool {
        self.team_type == 0 && self.src == 0
    }
    pub fn is_map(&self) -> bool {
        self.team_type == 7
    }
    fn key(&self) -> String {
        format!("{}:{}:{}", self.team_type, self.src, self.src_ext)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TempMember {
    pub inst_id: u64,
    pub character_id: u32,
    pub tmp_char_id: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ActiveTempTeam {
    pub source: TempSource,
    pub team_id: u32,
    pub using_slot: u32,
    pub members: Vec<TempMember>,
    #[serde(default)]
    pub activation_seq: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TempAllocationMember {
    pub tmp_char_id: u32,
    pub character_id: u32,
    pub inst_id: u64,
}

fn temp_inst_base() -> u64 {
    TEMP_INST_ID_BASE
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TempTeamState {
    #[serde(default = "temp_inst_base")]
    pub next_temp_inst_id: u64,
    #[serde(default)]
    pub next_by_role: BTreeMap<String, u64>,
    #[serde(default)]
    pub next_activation_seq: u64,
    /// key = "{role_id}:{team_type}:{src}:{src_ext}" -> members (inst + template).
    #[serde(default)]
    pub allocations: BTreeMap<String, Vec<TempAllocationMember>>,
    /// Active sources, oldest first; the last entry is the client-visible team.
    #[serde(default)]
    pub active: Vec<ActiveTempTeam>,
    /// Optional per-instance temporary liquid values (0/absent = omitted).
    #[serde(default)]
    pub saved_liquids: BTreeMap<String, u64>,
}

impl Default for TempTeamState {
    fn default() -> Self {
        Self {
            next_temp_inst_id: TEMP_INST_ID_BASE,
            next_by_role: BTreeMap::new(),
            next_activation_seq: 0,
            allocations: BTreeMap::new(),
            active: Vec::new(),
            saved_liquids: BTreeMap::new(),
        }
    }
}

impl TempTeamState {
    pub fn normalize(&mut self) {
        if self.next_temp_inst_id < TEMP_INST_ID_BASE {
            self.next_temp_inst_id = TEMP_INST_ID_BASE;
        }
        let max_seq = self
            .active
            .iter()
            .map(|t| t.activation_seq)
            .max()
            .unwrap_or(0);
        if self.next_activation_seq <= max_seq {
            self.next_activation_seq = max_seq.saturating_add(1);
        }
    }

    pub fn current(&self) -> Option<&ActiveTempTeam> {
        self.active.last()
    }

    pub fn pushed_chars(&self) -> Vec<(u64, u32)> {
        self.current()
            .map(|t| t.members.iter().map(|m| (m.inst_id, m.tmp_char_id)).collect())
            .unwrap_or_default()
    }

    /// Find an active member template id by instance id, searching from the top.
    pub fn member_for_inst(&self, inst: u64) -> Option<&TempMember> {
        self.active
            .iter()
            .rev()
            .flat_map(|t| t.members.iter())
            .find(|m| m.inst_id == inst)
    }

    /// True when `inst` belongs to any temporary allocation or active source,
    /// active or retained in the persisted allocation table.
    pub fn is_temp_instance(&self, inst: u64) -> bool {
        self.active
            .iter()
            .any(|t| t.members.iter().any(|m| m.inst_id == inst))
            || self
                .allocations
                .values()
                .any(|allocs| allocs.iter().any(|a| a.inst_id == inst))
    }

    fn used_ids(&self) -> HashSet<u64> {
        let mut used = HashSet::new();
        for allocs in self.allocations.values() {
            for a in allocs {
                used.insert(a.inst_id);
            }
        }
        for t in &self.active {
            for m in &t.members {
                used.insert(m.inst_id);
            }
        }
        used
    }

    fn next_seq(&mut self) -> u64 {
        let s = self.next_activation_seq.max(1);
        self.next_activation_seq = s.saturating_add(1);
        s
    }
}

fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn role_key(role_id: u64) -> String {
    role_id.to_string()
}

fn role_seed(role_id: u64) -> u64 {
    TEMP_INST_ID_BASE + (splitmix64(role_id ^ 0x5eed_1234_abcd_ef01) % TEMP_ROLE_SPAN)
}

fn alloc_key(role_id: u64, source: TempSource) -> String {
    format!("{}:{}", role_id, source.key())
}

fn deterministic_map_inst(role_id: u64, source: TempSource, tmp_char_id: u32, index: usize, salt: u64) -> u64 {
    let mut h = role_id
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ source.src.wrapping_mul(0xbf58_476d_1ce4_e5b9)
        ^ source.src_ext.rotate_left(17)
        ^ u64::from(tmp_char_id).rotate_left(29)
        ^ (index as u64).rotate_left(41)
        ^ salt.wrapping_mul(0x94d0_49bb_1331_11eb);
    h = splitmix64(h);
    MAP_INST_ID_BASE + (h % MAP_ID_SPAN)
}

/// Allocate (or reuse) persisted instance ids for one role+source. Reusing the
/// persisted allocation keeps ids stable across source reactivation/reconnect.
fn allocate_members(
    state: &mut crate::progression::State,
    role_id: u64,
    source: TempSource,
    resolved: &[(u32, u32)],
) -> Vec<TempMember> {
    let key = alloc_key(role_id, source);
    let existing = state.temp_team.allocations.get(&key).cloned().unwrap_or_default();
    let mut used = state.temp_team.used_ids();
    let mut out: Vec<TempMember> = Vec::with_capacity(resolved.len());
    let mut new_allocs: Vec<TempAllocationMember> = Vec::with_capacity(resolved.len());

    for (idx, &(tmp_char_id, character_id)) in resolved.iter().enumerate() {
        let picked: Option<u64> = existing
            .iter()
            .find(|a| a.tmp_char_id == tmp_char_id && !out.iter().any(|m| m.inst_id == a.inst_id))
            .map(|a| a.inst_id)
            .or_else(|| {
                existing
                    .get(idx)
                    .filter(|a| a.tmp_char_id == tmp_char_id)
                    .map(|a| a.inst_id)
            });
        let inst_id = match picked {
            Some(id) => id,
            None => {
                if source.is_map() {
                    let mut salt = 0u64;
                    loop {
                        let cand = deterministic_map_inst(role_id, source, tmp_char_id, idx, salt);
                        if !used.contains(&cand) {
                            used.insert(cand);
                            break cand;
                        }
                        salt = salt.wrapping_add(1);
                    }
                } else {
                    let start = *state
                        .temp_team
                        .next_by_role
                        .entry(role_key(role_id))
                        .or_insert_with(|| role_seed(role_id));
                    let mut cand = start.max(TEMP_INST_ID_BASE);
                    while used.contains(&cand) {
                        cand = cand.saturating_add(1);
                    }
                    state.temp_team.next_by_role.insert(role_key(role_id), cand.saturating_add(1));
                    if state.temp_team.next_temp_inst_id <= cand {
                        state.temp_team.next_temp_inst_id = cand.saturating_add(1);
                    }
                    used.insert(cand);
                    cand
                }
            }
        };
        used.insert(inst_id);
        out.push(TempMember { inst_id, character_id, tmp_char_id });
        new_allocs.push(TempAllocationMember { tmp_char_id, character_id, inst_id });
    }
    state.temp_team.allocations.insert(key, new_allocs);
    out
}

// ---------------------------------------------------------------------------
// Proto wire builders (reusing proto field primitives; no proto.rs changes)
// ---------------------------------------------------------------------------

fn team_src_bytes(src: u64, src_ext: u64) -> Vec<u8> {
    let mut b = Vec::new();
    if src != 0 {
        proto::put_varint_field(&mut b, 1, src);
    }
    if src_ext != 0 {
        proto::put_varint_field(&mut b, 2, src_ext);
    }
    b
}

fn team_member_bytes(slot: u32, inst: u64, cid: u32) -> Vec<u8> {
    let mut m = Vec::new();
    proto::put_varint_field(&mut m, 1, slot as u64);
    proto::put_varint_field(&mut m, 2, inst);
    proto::put_varint_field(&mut m, 3, cid as u64);
    m
}

fn team_data_bytes(team_id: u32, members: &[(u64, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 1, team_id as u64);
    for (i, &(inst, cid)) in members.iter().enumerate() {
        proto::put_bytes_field(&mut b, 3, &team_member_bytes((i + 1) as u32, inst, cid));
    }
    b
}

fn liquid_bytes(inst: u64, value: u64) -> Vec<u8> {
    let mut l = Vec::new();
    proto::put_varint_field(&mut l, 1, inst);
    proto::put_varint_field(&mut l, 2, value);
    l
}

fn attrib_rows_wire(inst: u64, rows: &[(u32, u64, u64, u64)]) -> Vec<u8> {
    let mut d = Vec::new();
    proto::put_varint_field(&mut d, 1, inst);
    for &(ty, base, multi, add) in rows {
        let mut e = Vec::new();
        proto::put_varint_field(&mut e, 1, ty as u64);
        proto::put_varint_field(&mut e, 2, base);
        proto::put_varint_field(&mut e, 3, multi);
        proto::put_varint_field(&mut e, 4, add);
        proto::put_bytes_field_always(&mut d, 2, &e);
    }
    d
}

fn profile_rows_for(
    state: &crate::progression::State,
    inst: u64,
    tmp_char_id: Option<u32>,
) -> Vec<(u32, u64, u64, u64)> {
    if let Some(tid) = tmp_char_id {
        if let Some(rows) = crate::attributes::temp_attributes(tid) {
            return rows
                .into_iter()
                .map(|a| {
                    (
                        a.attrib_type,
                        a.total_base.max(0) as u64,
                        a.total_multi.max(0) as u64,
                        a.total_add.max(0) as u64,
                    )
                })
                .collect();
        }
    }
    if let Some(tb) = crate::progression::tables() {
        // attrs_for_inst already resolves owned profile rows and has a base
        // fallback; for an unknown inst it returns base rows. It cannot resolve
        // opaque temp inst ids, which is why tmp_char_id is passed explicitly.
        return crate::progression::attrs_for_inst(tb, state, inst);
    }
    proto::base_attribute_rows()
}

pub fn attrib_data_wire(
    state: &crate::progression::State,
    inst: u64,
    tmp_char_id: Option<u32>,
) -> Vec<u8> {
    let rows = profile_rows_for(state, inst, tmp_char_id);
    attrib_rows_wire(inst, &rows)
}

pub fn outside_attrib_ntf_frame(
    state: &crate::progression::State,
    inst: u64,
    tmp_char_id: Option<u32>,
) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    let data = attrib_data_wire(state, inst, tmp_char_id);
    proto::put_bytes_field_always(&mut b, 1, &data);
    (proto::CMD_SC_OUTSIDE_ATTRIB_NTF, b)
}

fn cur_team_temp_body(state: &crate::progression::State, team: &ActiveTempTeam) -> Vec<u8> {
    let mut b = Vec::new();
    if team.source.team_type != 0 {
        proto::put_varint_field(&mut b, 1, team.source.team_type as u64);
    }
    proto::put_bytes_field(&mut b, 2, &team_src_bytes(team.source.src, team.source.src_ext));
    proto::put_varint_field(&mut b, 3, team.using_slot as u64);
    let pairs: Vec<(u64, u32)> = team.members.iter().map(|m| (m.inst_id, m.character_id)).collect();
    proto::put_bytes_field(&mut b, 4, &team_data_bytes(team.team_id, &pairs));
    for m in &team.members {
        let data = attrib_rows_wire(
            m.inst_id,
            &profile_rows_for(state, m.inst_id, Some(m.tmp_char_id)),
        );
        proto::put_bytes_field(&mut b, 6, &data);
    }
    for m in &team.members {
        let value = state
            .temp_team
            .saved_liquids
            .get(&m.inst_id.to_string())
            .copied()
            .unwrap_or(0);
        proto::put_bytes_field(&mut b, 7, &liquid_bytes(m.inst_id, value));
    }
    b
}

/// Official normal-team CurTeamData omits team_type and team_src entirely.
fn cur_team_normal_body(
    state: &crate::progression::State,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 3, saved_slot.max(1) as u64);
    proto::put_bytes_field(&mut b, 4, &team_data_bytes(1, saved_team));
    for &(inst, _cid) in saved_team {
        let data = attrib_rows_wire(
            inst,
            &profile_rows_for(state, inst, None),
        );
        proto::put_bytes_field(&mut b, 6, &data);
    }
    for &(inst, _cid) in saved_team {
        let value = state
            .temp_team
            .saved_liquids
            .get(&inst.to_string())
            .copied()
            .unwrap_or(0);
        proto::put_bytes_field(&mut b, 7, &liquid_bytes(inst, value));
    }
    b
}

fn cur_team_body_for_state(
    state: &crate::progression::State,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> Vec<u8> {
    match state.temp_team.current() {
        Some(top) => cur_team_temp_body(state, top),
        None => cur_team_normal_body(state, saved_team, saved_slot),
    }
}

fn set_tmp_team_rsp_body(result: u32, response_source: TempSource, cur_team: Vec<u8>) -> Vec<u8> {
    let mut b = Vec::new();
    if result != 0 {
        proto::put_varint_field(&mut b, 1, result as u64);
    }
    if response_source.team_type != 0 {
        proto::put_varint_field(&mut b, 2, response_source.team_type as u64);
    }
    // Official always sends team_src, including the empty submessage on clear.
    proto::put_bytes_field_always(&mut b, 3, &team_src_bytes(response_source.src, response_source.src_ext));
    proto::put_bytes_field_always(&mut b, 4, &cur_team);
    b
}

fn del_frame(inst: u64) -> (u32, Vec<u8>) {
    (
        proto::CMD_SC_TMP_CHARACTER_DEL_NTF,
        proto::sc_tmp_character_del_ntf(&[inst]),
    )
}

fn add_frame(inst: u64, tmp_char_id: u32) -> (u32, Vec<u8>) {
    (
        proto::CMD_SC_TMP_CHARACTER_ADD_NTF,
        proto::sc_tmp_character_add_ntf(&[(inst, tmp_char_id)]),
    )
}

/// 20802 frames for every member of the resulting current team: the top temp
/// source members plus every saved normal-team member, ordered by ascending
/// inst id exactly like the official captures.
fn current_team_20802_frames(
    state: &crate::progression::State,
    saved_team: &[(u64, u32)],
) -> Vec<(u32, Vec<u8>)> {
    let mut entries: Vec<(u64, Option<u32>)> = Vec::new();
    if let Some(top) = state.temp_team.current() {
        for m in &top.members {
            entries.push((m.inst_id, Some(m.tmp_char_id)));
        }
        for &(inst, _cid) in saved_team {
            entries.push((inst, None));
        }
    } else {
        for &(inst, _cid) in saved_team {
            entries.push((inst, None));
        }
    }
    entries.sort_by_key(|e| e.0);
    entries.dedup_by_key(|e| e.0);
    entries
        .into_iter()
        .map(|(inst, tmp)| outside_attrib_ntf_frame(state, inst, tmp))
        .collect()
}

pub fn sc_character_teams_body(
    state: &crate::progression::State,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> Vec<u8> {
    let mut b = Vec::new();
    // 10121.teams = saved owned normal team (team_id 1), independent of cur.
    proto::put_bytes_field_always(&mut b, 2, &team_data_bytes(1, saved_team));
    let cur = cur_team_body_for_state(state, saved_team, saved_slot);
    proto::put_bytes_field_always(&mut b, 3, &cur);
    b
}

pub fn sc_character_cur_team_body(
    state: &crate::progression::State,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> Vec<u8> {
    let mut b = Vec::new();
    let cur = cur_team_body_for_state(state, saved_team, saved_slot);
    proto::put_bytes_field_always(&mut b, 2, &cur);
    b
}

/// 20801 Outside_Attrib_Query response. Empty request returns every owned
/// roster character with its real owned inst id and profile (never the active
/// temp character); explicit ids resolve temp instances through the active
/// member's tmp_character_id instead of truncating inst_id to u32.
pub fn sc_outside_attrib_query_body(
    state: &crate::progression::State,
    roster: &[u32],
    requested: &[u64],
    saved_team: &[(u64, u32)],
) -> Vec<u8> {
    let ids: Vec<u64> = if requested.is_empty() {
        let mut cids: Vec<u32> = roster.to_vec();
        if cids.is_empty() {
            cids = saved_team.iter().map(|&(_, c)| c).collect();
        }
        cids.sort_unstable();
        cids.dedup();
        cids.into_iter().map(proto::owned_inst_id).collect()
    } else {
        requested.to_vec()
    };
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 1, 0);
    for id in ids {
        let tmp = state.temp_team.member_for_inst(id).map(|m| m.tmp_char_id);
        let data = attrib_data_wire(state, id, tmp);
        proto::put_bytes_field_always(&mut b, 2, &data);
    }
    b
}

// ---------------------------------------------------------------------------
// State transitions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct TempTeamRsp {
    pub result: u32,
    /// 23303/23302 frames pushed before the 10133 reply.
    pub before_reply: Vec<(u32, Vec<u8>)>,
    /// 10133 body.
    pub body: Vec<u8>,
    /// 20802 frames pushed after the 10133 reply.
    pub after_reply: Vec<(u32, Vec<u8>)>,
    pub changed: bool,
}

fn remove_active_index(
    state: &mut crate::progression::State,
    idx: usize,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
    result: u32,
) -> TempTeamRsp {
    let was_top = idx + 1 == state.temp_team.active.len();
    let removed = state.temp_team.active.remove(idx);
    let mut before_reply: Vec<(u32, Vec<u8>)> = Vec::new();
    if !was_top {
        // A source below the visible top was removed: no wire churn now.
        let cur = cur_team_body_for_state(state, saved_team, saved_slot);
        let resp_src = state.temp_team.current().map(|t| t.source).unwrap_or_default();
        let body = set_tmp_team_rsp_body(result, resp_src, cur);
        return TempTeamRsp { result, before_reply, body, after_reply: Vec::new(), changed: true };
    }
    for m in &removed.members {
        before_reply.push(del_frame(m.inst_id));
    }
    if let Some(top) = state.temp_team.current().cloned() {
        for m in &top.members {
            before_reply.push(add_frame(m.inst_id, m.tmp_char_id));
        }
        let cur = cur_team_temp_body(state, &top);
        let body = set_tmp_team_rsp_body(result, top.source, cur);
        let after_reply = current_team_20802_frames(state, saved_team);
        TempTeamRsp { result, before_reply, body, after_reply, changed: true }
    } else {
        let cur = cur_team_normal_body(state, saved_team, saved_slot);
        let body = set_tmp_team_rsp_body(result, TempSource::default(), cur);
        let after_reply = current_team_20802_frames(state, saved_team);
        TempTeamRsp { result, before_reply, body, after_reply, changed: true }
    }
}

fn same_tmp_shape(team: &ActiveTempTeam, resolved: &(u32, Vec<(u32, u32)>, u32)) -> bool {
    if team.team_id != resolved.0 || team.using_slot != resolved.2 {
        return false;
    }
    if team.members.len() != resolved.1.len() {
        return false;
    }
    team.members
        .iter()
        .zip(resolved.1.iter())
        .all(|(m, &(tmp_id, cid))| m.tmp_char_id == tmp_id && m.character_id == cid)
}

/// Activate a resolved temporary source (CS 10132 non-clear).
pub fn activate_source(
    state: &mut crate::progression::State,
    role_id: u64,
    source: TempSource,
    resolved: &(u32, Vec<(u32, u32)>, u32),
    saved_team: &[(u64, u32)],
    _saved_slot: u32,
) -> TempTeamRsp {
    // 1) Idempotence: exact source already on top with same shape.
    if let Some(top) = state.temp_team.current().cloned() {
        if top.source == source && same_tmp_shape(&top, resolved) {
            let cur = cur_team_temp_body(state, &top);
            let body = set_tmp_team_rsp_body(0, source, cur);
            return TempTeamRsp { result: 0, before_reply: Vec::new(), body, after_reply: Vec::new(), changed: false };
        }
        // Map entry sources (team_type 7) are identified by map id; a client
        // 10132 from LA may carry origin_step as src_ext. Refresh the source
        // extension in place so ids and team membership stay stable (U4).
        if source.is_map() && top.source.is_map() && top.source.src == source.src && same_tmp_shape(&top, resolved) {
            let changed_src = top.source.src_ext != source.src_ext || top.source.team_type != source.team_type;
            if let Some(t) = state.temp_team.active.last_mut() {
                t.source = source;
            }
            let top = state.temp_team.current().cloned().unwrap();
            let cur = cur_team_temp_body(state, &top);
            let body = set_tmp_team_rsp_body(0, source, cur);
            return TempTeamRsp { result: 0, before_reply: Vec::new(), body, after_reply: Vec::new(), changed: changed_src };
        }
    }

    // 2) Source exists lower in the stack: bring it to the top, reusing its ids.
    if let Some(pos) = state.temp_team.active.iter().rposition(|t| t.source == source) {
        let prev_top = state.temp_team.current().cloned();
        let mut existing = state.temp_team.active.remove(pos);
        existing.source = source;
        existing.activation_seq = state.temp_team.next_seq();
        if existing.tmp_ids_match(resolved) {
            // keep members
        } else {
            let members = allocate_members(state, role_id, source, &resolved.1);
            existing.members = members;
            existing.team_id = resolved.0;
            existing.using_slot = resolved.2;
        }
        state.temp_team.active.push(existing.clone());
        let mut before_reply = Vec::new();
        if let Some(pt) = &prev_top {
            if pt.source != source {
                for m in &pt.members {
                    before_reply.push(del_frame(m.inst_id));
                }
            }
        }
        for m in &existing.members {
            before_reply.push(add_frame(m.inst_id, m.tmp_char_id));
        }
        let cur = cur_team_temp_body(state, &existing);
        let body = set_tmp_team_rsp_body(0, source, cur);
        let after_reply = current_team_20802_frames(state, saved_team);
        return TempTeamRsp { result: 0, before_reply, body, after_reply, changed: true };
    }

    // Map source with same map id already active under a different src_ext.
    if source.is_map() {
        if let Some(pos) = state.temp_team.active.iter().rposition(|t| t.source.is_map() && t.source.src == source.src) {
            let prev_top = state.temp_team.current().cloned();
            let mut existing = state.temp_team.active.remove(pos);
            if !same_tmp_shape(&existing, resolved) {
                let members = allocate_members(state, role_id, source, &resolved.1);
                existing.members = members;
                existing.team_id = resolved.0;
                existing.using_slot = resolved.2;
            }
            existing.source = source;
            existing.activation_seq = state.temp_team.next_seq();
            state.temp_team.active.push(existing.clone());
            let mut before_reply = Vec::new();
            if let Some(pt) = &prev_top {
                if pt.source != source {
                    for m in &pt.members {
                        before_reply.push(del_frame(m.inst_id));
                    }
                }
            }
            for m in &existing.members {
                before_reply.push(add_frame(m.inst_id, m.tmp_char_id));
            }
            let cur = cur_team_temp_body(state, &existing);
            let body = set_tmp_team_rsp_body(0, source, cur);
            let after_reply = current_team_20802_frames(state, saved_team);
            return TempTeamRsp { result: 0, before_reply, body, after_reply, changed: true };
        }
    }

    // 3) New source: push onto the stack, replacing the visible temp chars.
    let prev_top = state.temp_team.current().cloned();
    let members = allocate_members(state, role_id, source, &resolved.1);
    let team = ActiveTempTeam {
        source,
        team_id: resolved.0,
        using_slot: resolved.2,
        members,
        activation_seq: state.temp_team.next_seq(),
    };
    let mut before_reply = Vec::new();
    if let Some(pt) = &prev_top {
        if pt.source != source {
            for m in &pt.members {
                before_reply.push(del_frame(m.inst_id));
            }
        }
    }
    for m in &team.members {
        before_reply.push(add_frame(m.inst_id, m.tmp_char_id));
    }
    state.temp_team.active.push(team.clone());
    let cur = cur_team_temp_body(state, &team);
    let body = set_tmp_team_rsp_body(0, source, cur);
    let after_reply = current_team_20802_frames(state, saved_team);
    TempTeamRsp { result: 0, before_reply, body, after_reply, changed: true }
}

impl ActiveTempTeam {
    fn tmp_ids_match(&self, resolved: &(u32, Vec<(u32, u32)>, u32)) -> bool {
        same_tmp_shape(self, resolved)
    }
}

/// Reject an unresolvable/stale-invalid `10132` without faking an activation.
pub fn reject_source(
    state: &crate::progression::State,
    requested: TempSource,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> TempTeamRsp {
    let cur = cur_team_body_for_state(state, saved_team, saved_slot);
    let body = set_tmp_team_rsp_body(1, requested, cur);
    TempTeamRsp { result: 1, before_reply: Vec::new(), body, after_reply: Vec::new(), changed: false }
}

/// Clear the top active source (empty team_src) or a specific source.
pub fn clear_source(
    state: &mut crate::progression::State,
    requested: TempSource,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> TempTeamRsp {
    let idx_opt = if requested.is_clear() {
        if state.temp_team.active.is_empty() {
            let cur = cur_team_normal_body(state, saved_team, saved_slot);
            let body = set_tmp_team_rsp_body(0, TempSource::default(), cur);
            return TempTeamRsp { result: 0, before_reply: Vec::new(), body, after_reply: Vec::new(), changed: false };
        }
        Some(state.temp_team.active.len() - 1)
    } else {
        let found = state
            .temp_team
            .active
            .iter()
            .rposition(|t| {
                t.source.src == requested.src
                    && (requested.team_type == 0 || t.source.team_type == requested.team_type)
                    && (requested.src_ext == 0 || t.source.src_ext == requested.src_ext)
            });
        match found {
            Some(i) => Some(i),
            None => {
                let cur = cur_team_body_for_state(state, saved_team, saved_slot);
                let body = set_tmp_team_rsp_body(1, requested, cur);
                return TempTeamRsp { result: 1, before_reply: Vec::new(), body, after_reply: Vec::new(), changed: false };
            }
        }
    };
    remove_active_index(state, idx_opt.unwrap(), saved_team, saved_slot, 0)
}

/// Match a task action to an active story/world source by
/// (action task_type == source.src_ext, persistent object id in client_param1).
pub fn match_action_source(
    state: &TempTeamState,
    action_task_type: u32,
    client_param1: &str,
) -> Option<TempSource> {
    let ids: Vec<u64> = client_param1
        .split('#')
        .filter_map(|s| s.trim().parse::<u64>().ok())
        .collect();
    if ids.is_empty() {
        return None;
    }
    state
        .active
        .iter()
        .rev()
        .filter(|t| !t.source.is_map())
        .find(|t| {
            ids.contains(&t.source.src)
                && (t.source.src_ext == 0 || t.source.src_ext == u64::from(action_task_type))
        })
        .map(|t| t.source)
}

/// Cleanup source for an accepted 10303 action transition. Only a
/// RemovePersistent action (`target_type == 6`) whose persistent object id
/// names an active story/world source can end that source, and only when this
/// report newly completes the action (0 -> >=1). Call this BEFORE advancing
/// task progress: step completion clears `TaskState::progress`, so checking
/// after advancement would miss the transition.
pub fn accepted_action_cleanup(
    state: &TempTeamState,
    action_target_type: u32,
    action_task_type: u32,
    client_param1: &str,
    progress_before: u32,
    progress_reported: u32,
) -> Option<TempSource> {
    if action_target_type != 6 || progress_reported == 0 {
        return None;
    }
    let before = progress_before.min(1);
    let after = progress_reported.min(1);
    if after <= before {
        return None;
    }
    match_action_source(state, action_task_type, client_param1)
}

/// Validate an owned-team edit (CS 10108). Each entry is
/// `(member_slot_id, inst_id, character_id)`. Only owned roster characters
/// with their matching canonical owned instance id are accepted; temporary
/// instances, arbitrary/mismatched id-character pairs, duplicate members,
/// out-of-range slots (1..=4) and oversized teams are rejected.
pub const TEAM_SLOT_MIN: u32 = 1;
pub const TEAM_SLOT_MAX: u32 = 4;
pub const MAX_TEAM_MEMBERS: usize = 4;

pub fn validate_owned_team_edit(
    members: &[(u32, u64, u32)],
    roster: &[u32],
    temp: &TempTeamState,
) -> Option<Vec<(u64, u32)>> {
    if members.is_empty() || members.len() > MAX_TEAM_MEMBERS {
        return None;
    }
    let mut slots = HashSet::new();
    let mut insts = HashSet::new();
    let mut cids = HashSet::new();
    let mut out = Vec::with_capacity(members.len());
    for &(slot, inst, cid) in members {
        if !(TEAM_SLOT_MIN..=TEAM_SLOT_MAX).contains(&slot) {
            return None;
        }
        if cid == 0 || !roster.contains(&cid) {
            return None;
        }
        if temp.is_temp_instance(inst) {
            return None;
        }
        if proto::owned_character_id(inst) != Some(cid) || inst != proto::owned_inst_id(cid) {
            return None;
        }
        if !slots.insert(slot) || !insts.insert(inst) || !cids.insert(cid) {
            return None;
        }
        out.push((inst, cid));
    }
    Some(out)
}

/// Remove a specific active source and restore the next source / saved team.
/// Used by the 10303 persistent-object-end cleanup hook.
pub fn remove_active_source(
    state: &mut crate::progression::State,
    source: TempSource,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> Option<TempTeamRsp> {
    let idx = state.temp_team.active.iter().rposition(|t| t.source == source)?;
    Some(remove_active_index(state, idx, saved_team, saved_slot, 0))
}

/// Preload the temporary team for a repeatable/character-trial dungeon map
/// before its 10015 map entry. Returns the 23303/23302 frames to send now; the
/// persisted map source survives entry of `map_id` and is expired with 23303
/// by `sync_map_entry(None)` when the player returns to another map.
pub fn preload_dungeon_map_team(
    state: &mut crate::progression::State,
    role_id: u64,
    map_id: u64,
    team_id: u32,
    using_slot: u32,
    resolved: &[(u32, u32)],
) -> (Vec<(u32, Vec<u8>)>, bool) {
    if map_id == 0 || resolved.is_empty() {
        return (Vec::new(), false);
    }
    let source = TempSource::new(7, map_id, 0);
    let shape = (team_id, resolved.to_vec(), using_slot);
    if let Some(top) = state.temp_team.current().cloned() {
        if top.source == source && same_tmp_shape(&top, &shape) {
            return (Vec::new(), false);
        }
    }
    let prev_top = state.temp_team.current().cloned();
    // Replace stale map-entry sources; story sources underneath stay stacked.
    state.temp_team.active.retain(|t| !t.source.is_map());
    let members = allocate_members(state, role_id, source, resolved);
    let team = ActiveTempTeam {
        source,
        team_id,
        using_slot,
        members,
        activation_seq: state.temp_team.next_seq(),
    };
    let mut frames = Vec::new();
    if let Some(pt) = &prev_top {
        if pt.source != source {
            for m in &pt.members {
                frames.push(del_frame(m.inst_id));
            }
        }
    }
    for m in &team.members {
        frames.push(add_frame(m.inst_id, m.tmp_char_id));
    }
    state.temp_team.active.push(team);
    (frames, true)
}

/// Official map-entry/leave lifecycle: 23302 only on entry, 23303 only on
/// leave with no 10133 (unless an underlying story source must be restored).
pub fn sync_map_entry(
    state: &mut crate::progression::State,
    role_id: u64,
    map_id: u64,
    resolved: Option<&(u32, Vec<(u32, u32)>, u32)>,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> (Vec<(u32, Vec<u8>)>, bool) {
    sync_map_entry_ctx(state, role_id, map_id, 0, resolved, saved_team, saved_slot)
}

/// `sync_map_entry` with the effective map context (authored override step /
/// action id) resolved from the active task step. When non-zero the map source
/// carries the context as `src_ext`, so per-override allocations stay distinct
/// from the default map context and from each other.
pub fn sync_map_entry_ctx(
    state: &mut crate::progression::State,
    role_id: u64,
    map_id: u64,
    context: u64,
    resolved: Option<&(u32, Vec<(u32, u32)>, u32)>,
    saved_team: &[(u64, u32)],
    saved_slot: u32,
) -> (Vec<(u32, Vec<u8>)>, bool) {
    match resolved {
        Some(res) => {
            let map_source = TempSource::new(7, map_id, context);
            if let Some(top) = state.temp_team.current().cloned() {
                if top.source.is_map() && top.source.src == map_id && same_tmp_shape(&top, res) {
                    return (Vec::new(), false);
                }
            }
            let prev_top = state.temp_team.current().cloned();
            // Direct map-to-map transitions replace the previous map source;
            // stale map entries for other maps must not remain underneath.
            state
                .temp_team
                .active
                .retain(|t| !(t.source.is_map() && t.source.src != map_id));
            // Reuse an existing same-map stack entry if present (bring to top).
            let existing_pos = state.temp_team.active.iter().rposition(|t| {
                t.source.is_map() && t.source.src == map_id && same_tmp_shape(t, res)
            });
            let team = if let Some(pos) = existing_pos {
                let mut existing = state.temp_team.active.remove(pos);
                // Preserve the existing same-map source (including its src_ext)
                // so a persisted override activation keeps its allocation
                // identity instead of collapsing back to the default context.
                existing.activation_seq = state.temp_team.next_seq();
                existing
            } else {
                // Drop any stale same-map entry then allocate fresh/reused ids.
                state
                    .temp_team
                    .active
                    .retain(|t| !(t.source.is_map() && t.source.src == map_id));
                let members = allocate_members(state, role_id, map_source, &res.1);
                ActiveTempTeam {
                    source: map_source,
                    team_id: res.0,
                    using_slot: res.2,
                    members,
                    activation_seq: state.temp_team.next_seq(),
                }
            };
            let mut frames = Vec::new();
            if let Some(pt) = &prev_top {
                if !(pt.source.is_map() && pt.source.src == map_id && pt.source == team.source) {
                    for m in &pt.members {
                        frames.push(del_frame(m.inst_id));
                    }
                }
            }
            for m in &team.members {
                frames.push(add_frame(m.inst_id, m.tmp_char_id));
            }
            state.temp_team.active.push(team);
            (frames, true)
        }
        None => {
            // A trial/dungeon team preloaded for this exact map (by 20202
            // dungeon_enter) is kept on entering that map; leaving for any
            // other map expires it below.
            if state
                .temp_team
                .current()
                .map(|t| t.source.is_map() && t.source.src == map_id)
                .unwrap_or(false)
            {
                return (Vec::new(), false);
            }
            // Leaving the map expires every active map-entry source, no matter
            // where it sits in the source stack. A story source activated above
            // the map must not keep the departed map team alive to be restored
            // later when the story source clears.
            if !state.temp_team.active.iter().any(|t| t.source.is_map()) {
                return (Vec::new(), false);
            }
            let top_is_map = state.temp_team.current().map(|t| t.source.is_map()).unwrap_or(false);
            if !top_is_map {
                // The visible client team is a story/world source: drop stale
                // map entries below it silently (no wire churn for the top).
                state.temp_team.active.retain(|t| !t.source.is_map());
                return (Vec::new(), true);
            }
            let removed = state.temp_team.active.pop().unwrap();
            // Any other map entries (even below a stale map) are expired too.
            state.temp_team.active.retain(|t| !t.source.is_map());
            let mut frames = Vec::new();
            for m in &removed.members {
                frames.push(del_frame(m.inst_id));
            }
            if let Some(top) = state.temp_team.current().cloned() {
                // Underlying story source remains active: restore it (inferred
                // overlap behavior; U1).
                for m in &top.members {
                    frames.push(add_frame(m.inst_id, m.tmp_char_id));
                }
                let cur = cur_team_temp_body(state, &top);
                let body = set_tmp_team_rsp_body(0, top.source, cur);
                frames.push((proto::CMD_SC_SET_TMP_TEAM_RSP, body));
                frames.extend(current_team_20802_frames(state, saved_team));
            }
            let _ = saved_slot;
            (frames, true)
        }
    }
}

/// 23301 list reflects exactly the client-visible (top) temp members.
pub fn active_tmp_chars(state: &crate::progression::State) -> Vec<(u64, u32)> {
    state.temp_team.pushed_chars()
}

/// All active temp instance ids (top and stacked) for diagnostics/tests.
pub fn all_active_inst_ids(state: &crate::progression::State) -> Vec<u64> {
    state
        .temp_team
        .active
        .iter()
        .flat_map(|t| t.members.iter().map(|m| m.inst_id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progression::State;
    use crate::proto::{self, Field};

    fn ensure() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        crate::attributes::init(&dir);
    }

    fn saved3() -> (Vec<(u64, u32)>, u32) {
        (
            vec![
                (proto::owned_inst_id(1001), 1001),
                (proto::owned_inst_id(1006), 1006),
                (proto::owned_inst_id(1011), 1011),
            ],
            2,
        )
    }

    fn resolve_a() -> (u32, Vec<(u32, u32)>, u32) {
        (13, vec![(1011001, 1002), (1011002, 1001)], 1)
    }

    fn resolve_b() -> (u32, Vec<(u32, u32)>, u32) {
        (16, vec![(100120, 1001), (100620, 1006)], 1)
    }

    fn bytes_field(msg: &[u8], num: u32) -> Vec<Vec<u8>> {
        proto::parse_fields(msg)
            .into_iter()
            .filter_map(|f| match f {
                Field::Bytes(n, b) if n == num => Some(b.to_vec()),
                _ => None,
            })
            .collect()
    }

    fn frame_ids(frames: &[(u32, Vec<u8>)], cmd: u32) -> Vec<u64> {
        let mut out = Vec::new();
        for (c, body) in frames {
            if *c != cmd {
                continue;
            }
            match cmd {
                23303 => {
                    for packed in bytes_field(body, 1) {
                        let mut i = 0;
                        while let Some(v) = proto::get_varint(&packed, &mut i) {
                            out.push(v);
                        }
                    }
                }
                23302 => {
                    for entry in bytes_field(body, 1) {
                        let tf = proto::parse_fields(&entry);
                        out.push(proto::field_varint(&tf, 1).unwrap_or(0));
                    }
                }
                20802 => {
                    let data = bytes_field(body, 1).into_iter().next().unwrap_or_default();
                    let df = proto::parse_fields(&data);
                    out.push(proto::field_varint(&df, 1).unwrap_or(0));
                }
                _ => {}
            }
        }
        out
    }

    fn parse_10133(body: &[u8]) -> (u32, u32, u64, u64, Vec<u8>) {
        let f = proto::parse_fields(body);
        let result = proto::field_varint(&f, 1).unwrap_or(0) as u32;
        let tt = proto::field_varint(&f, 2).unwrap_or(0) as u32;
        let ts = bytes_field(body, 3).into_iter().next().unwrap_or_default();
        let tsf = proto::parse_fields(&ts);
        let src = proto::field_varint(&tsf, 1).unwrap_or(0);
        let ext = proto::field_varint(&tsf, 2).unwrap_or(0);
        let cur = bytes_field(body, 4).into_iter().next().unwrap_or_default();
        (result, tt, src, ext, cur)
    }

    #[test]
    fn multi_member_restore_has_all_members_attrs_liquids_and_20802() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let src = TempSource::new(6, 1100216, 1);
        let rsp = activate_source(&mut st, 3_648_667_684, src, &resolve_b(), &saved, slot);
        assert_eq!(rsp.result, 0);
        assert!(rsp.changed);
        // 23302 one frame per temp member, in team order.
        let adds = frame_ids(&rsp.before_reply, 23302);
        assert_eq!(adds.len(), 2);
        let b_ids = adds.clone();
        // 10133 carries P_TmpTeamTable id 16 and both temp inst ids.
        let (res, tt, s, ext, cur) = parse_10133(&rsp.body);
        assert_eq!((res, tt, s, ext), (0, 6, 1100216, 1));
        let cf = proto::parse_fields(&cur);
        assert_eq!(proto::field_varint(&cf, 1), Some(6));
        let td = bytes_field(&cur, 4).into_iter().next().unwrap();
        let tdf = proto::parse_fields(&td);
        assert_eq!(proto::field_varint(&tdf, 1), Some(16));
        let member_insts: Vec<u64> = bytes_field(&td, 3)
            .iter()
            .map(|m| proto::field_varint(&proto::parse_fields(m), 2).unwrap_or(0))
            .collect();
        assert_eq!(member_insts, b_ids);
        assert_eq!(bytes_field(&cur, 6).len(), 2);
        assert_eq!(bytes_field(&cur, 7).len(), 2);
        // 20802 includes temp members AND all three saved owned members, sorted.
        let ntf = frame_ids(&rsp.after_reply, 20802);
        assert_eq!(ntf.len(), 5);
        let mut sorted = ntf.clone();
        sorted.sort();
        assert_eq!(ntf, sorted, "20802 must be ascending inst id");
        for (_, cid) in &saved {
            assert!(ntf.contains(&proto::owned_inst_id(*cid)));
            let _ = cid;
        }

        // Clear restores ALL three saved members with owned inst ids.
        let rsp2 = clear_source(&mut st, TempSource::default(), &saved, slot);
        assert_eq!(rsp2.result, 0);
        let dels = frame_ids(&rsp2.before_reply, 23303);
        assert_eq!(dels, b_ids);
        let (res2, tt2, s2, ext2, cur2) = parse_10133(&rsp2.body);
        assert_eq!((res2, tt2, s2, ext2), (0, 0, 0, 0));
        let cf2 = proto::parse_fields(&cur2);
        assert_eq!(proto::field_varint(&cf2, 1), None, "normal cur has no team_type");
        assert_eq!(proto::field_varint(&cf2, 2), None, "normal cur has no team_src");
        assert_eq!(proto::field_varint(&cf2, 3), Some(slot as u64));
        let td2 = bytes_field(&cur2, 4).into_iter().next().unwrap();
        let tdf2 = proto::parse_fields(&td2);
        assert_eq!(proto::field_varint(&tdf2, 1), Some(1));
        let restored: Vec<(u64, u32)> = bytes_field(&td2, 3)
            .iter()
            .map(|m| {
                let mf = proto::parse_fields(m);
                (
                    proto::field_varint(&mf, 2).unwrap_or(0),
                    proto::field_varint(&mf, 3).unwrap_or(0) as u32,
                )
            })
            .collect();
        assert_eq!(restored, saved);
        assert_eq!(bytes_field(&cur2, 6).len(), 3);
        assert_eq!(bytes_field(&cur2, 7).len(), 3);
        let ntf2 = frame_ids(&rsp2.after_reply, 20802);
        assert_eq!(ntf2.len(), 3);
        assert_eq!(ntf2, vec![saved[0].0, saved[1].0, saved[2].0]);
    }

    #[test]
    fn overlapping_sources_stack_and_restore_each_other() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let a = TempSource::new(6, 1100216, 1);
        let b = TempSource::new(6, 100010135, 1);
        let ra = activate_source(&mut st, 3_648_667_684, a, &resolve_b(), &saved, slot);
        let ids_a = frame_ids(&ra.before_reply, 23302);
        let rb = activate_source(&mut st, 3_648_667_684, b, &resolve_a(), &saved, slot);
        let ids_b = frame_ids(&rb.before_reply, 23302);
        // Switching B pushes delete for A then add for B.
        let dels_b = frame_ids(&rb.before_reply, 23303);
        assert_eq!(dels_b, ids_a);
        assert_eq!(ids_b.len(), 2);
        assert!(ids_b.iter().all(|id| !ids_a.contains(id)));
        assert_eq!(st.temp_team.active.len(), 2);
        // B ends -> stats include A temp ids again, not normal team only.
        let pop_b = clear_source(&mut st, TempSource::default(), &saved, slot);
        assert_eq!(frame_ids(&pop_b.before_reply, 23303), ids_b);
        assert_eq!(frame_ids(&pop_b.before_reply, 23302), ids_a);
        let (_, tt, src, _, _) = parse_10133(&pop_b.body);
        assert_eq!((tt, src), (6, 1100216));
        assert_eq!(st.temp_team.active.len(), 1);
        // A ends -> full saved normal team restored.
        let pop_a = clear_source(&mut st, TempSource::default(), &saved, slot);
        assert_eq!(frame_ids(&pop_a.before_reply, 23303), ids_a);
        let (_, tt2, src2, _, _) = parse_10133(&pop_a.body);
        assert_eq!((tt2, src2), (0, 0));
        assert!(st.temp_team.active.is_empty());
        assert_eq!(frame_ids(&pop_a.after_reply, 20802).len(), 3);
    }

    #[test]
    fn opaque_ids_are_source_scoped_deterministic_map_and_collision_free() {
        ensure();
        let (saved, slot) = saved3();
        let r = 3_648_667_684u64;
        // Same team_id/members from two different sources must not collide.
        let mut st = State::default();
        let a = TempSource::new(6, 100010135, 1);
        let b = TempSource::new(6, 1100216, 1);
        let ra = activate_source(&mut st, r, a, &resolve_a(), &saved, slot);
        let rb = activate_source(&mut st, r, b, &resolve_a(), &saved, slot);
        let ia = frame_ids(&ra.before_reply, 23302);
        let ib = frame_ids(&rb.before_reply, 23302);
        assert!(ia.iter().all(|x| !ib.contains(x)));
        assert!(ia.iter().all(|id| *id != 1_011_001 && *id != 1_011_002));
        assert!(ia.iter().all(|id| *id != proto::owned_inst_id(1002) && *id != proto::owned_inst_id(1001)));

        // Old formula collided roles sharing low 9 digits; new allocator mixes
        // the full role id and persists per role.
        let mut s1 = State::default();
        let mut s2 = State::default();
        let r1 = activate_source(&mut s1, 1_000_000_001, a, &resolve_a(), &saved, slot);
        let r2 = activate_source(&mut s2, 2_000_000_001, a, &resolve_a(), &saved, slot);
        let i1 = frame_ids(&r1.before_reply, 23302);
        let i2 = frame_ids(&r2.before_reply, 23302);
        assert_ne!(i1, i2);

        // Map ids are deterministic for role+map, unique per map/role.
        let map_src = TempSource::new(7, 212_001_001_001, 0);
        let map_res = (6u32, vec![(1006001u32, 1002u32)], 1u32);
        let mut m1 = State::default();
        let mut m2 = State::default();
        let mr1 = activate_source(&mut m1, r, map_src, &map_res, &saved, slot);
        let mr2 = activate_source(&mut m2, r, map_src, &map_res, &saved, slot);
        let mi1 = frame_ids(&mr1.before_reply, 23302);
        let mi2 = frame_ids(&mr2.before_reply, 23302);
        assert_eq!(mi1, mi2);
        assert_ne!(mi1[0], 1006001);
        let mut m3 = State::default();
        let other_map = TempSource::new(7, 209_001_001_001, 0);
        let mr3 = activate_source(&mut m3, r, other_map, &(4u32, vec![(1004001u32, 1001u32)], 1u32), &saved, slot);
        assert_ne!(mi1, frame_ids(&mr3.before_reply, 23302));
        let mut m4 = State::default();
        let mr4 = activate_source(&mut m4, r + 1, map_src, &map_res, &saved, slot);
        assert_ne!(mi1, frame_ids(&mr4.before_reply, 23302));
    }

    #[test]
    fn reconnect_persistence_keeps_ids_team_and_queries() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let src = TempSource::new(6, 1100216, 1);
        let rsp = activate_source(&mut st, 3_648_667_684, src, &resolve_b(), &saved, slot);
        let ids = frame_ids(&rsp.before_reply, 23302);
        let json = serde_json::to_string(&st).unwrap();
        let st2: State = serde_json::from_str(&json).unwrap();
        assert_eq!(active_tmp_chars(&st2), vec![(ids[0], 100120), (ids[1], 100620)]);
        let teams = sc_character_teams_body(&st2, &saved, slot);
        let cur = bytes_field(&teams, 3).into_iter().next().unwrap();
        let cf = proto::parse_fields(&cur);
        assert_eq!(proto::field_varint(&cf, 1), Some(6));
        let cur_src = bytes_field(&cur, 2).into_iter().next().unwrap();
        assert_eq!(proto::field_varint(&proto::parse_fields(&cur_src), 1), Some(1100216));
        let td = bytes_field(&cur, 4).into_iter().next().unwrap();
        let insts: Vec<u64> = bytes_field(&td, 3)
            .iter()
            .map(|m| proto::field_varint(&proto::parse_fields(m), 2).unwrap_or(0))
            .collect();
        assert_eq!(insts, ids);
        // 10150 equivalent carries same temp ids.
        let body50 = sc_character_cur_team_body(&st2, &saved, slot);
        let cur50_direct = bytes_field(&body50, 2)
            .into_iter()
            .next()
            .unwrap();
        let c50 = proto::parse_fields(&cur50_direct);
        assert_eq!(proto::field_varint(&c50, 1), Some(6));
        let td50 = bytes_field(&cur50_direct, 4).into_iter().next().unwrap();
        let insts50: Vec<u64> = bytes_field(&td50, 3)
            .iter()
            .map(|m| proto::field_varint(&proto::parse_fields(m), 2).unwrap_or(0))
            .collect();
        assert_eq!(insts50, ids);
        // 20800 explicit temp id resolves via stored tmp id, not cast.
        let q = sc_outside_attrib_query_body(&st2, &[1001, 1006, 1011], &[ids[0]], &saved);
        let qf = proto::parse_fields(&q);
        assert_eq!(proto::field_varint(&qf, 1).unwrap_or(0), 0);
        let data = bytes_field(&q, 2).into_iter().next().unwrap();
        let df = proto::parse_fields(&data);
        assert_eq!(proto::field_varint(&df, 1), Some(ids[0]));
        let rows = bytes_field(&data, 2);
        assert_eq!(rows.len(), 13, "temp profile rows, not flat fallback");
        // Legacy save without temp_team deserializes to default state.
        let legacy = serde_json::json!({"wallet": {}});
        let legacy_st: State = serde_json::from_value(legacy).unwrap();
        assert!(legacy_st.temp_team.active.is_empty());
        assert!(legacy_st.temp_team.next_temp_inst_id >= TEMP_INST_ID_BASE);
    }

    #[test]
    fn action_cleanup_matches_task_type_and_object_only_on_completion() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let src = TempSource::new(6, 100010146, 1);
        let rsp = activate_source(&mut st, 3_648_667_684, src, &(12, vec![(1009001, 1001)], 1), &saved, slot);
        assert_eq!(rsp.result, 0);
        // Wrong task_type or unrelated object do not match.
        assert!(match_action_source(&st.temp_team, 2, "100010146").is_none());
        assert!(match_action_source(&st.temp_team, 1, "999999").is_none());
        let matched = match_action_source(&st.temp_team, 1, "100010146").expect("match");
        assert_eq!(matched, src);
        let removed = remove_active_source(&mut st, matched, &saved, slot).expect("removed");
        assert_eq!(removed.result, 0);
        assert!(!removed.before_reply.is_empty());
        assert_eq!(frame_ids(&removed.after_reply, 20802).len(), 3);
        assert!(st.temp_team.active.is_empty());
        // Repeating the cleanup does nothing.
        assert!(remove_active_source(&mut st, src, &saved, slot).is_none());
        // Second cleanup after a new source is a new activation, not double restore.
        let _ = activate_source(&mut st, 3_648_667_684, TempSource::new(6, 1100216, 1), &resolve_b(), &saved, slot);
        assert_eq!(st.temp_team.active.len(), 1);
    }

    #[test]
    fn map_entry_and_leave_shapes_and_underlying_restore() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let map_res = (6u32, vec![(1006001u32, 1002u32)], 1u32);
        let (frames, changed) = sync_map_entry(
            &mut st,
            3_648_667_684,
            212_001_001_001,
            Some(&map_res),
            &saved,
            slot,
        );
        assert!(changed);
        // Map enter pushes 23302 only.
        assert!(frames.iter().all(|(c, _)| *c == proto::CMD_SC_TMP_CHARACTER_ADD_NTF));
        let map_ids = frame_ids(&frames, 23302);
        assert_eq!(map_ids.len(), 1);
        // Idempotent re-enter: no churn.
        let (frames2, changed2) = sync_map_entry(
            &mut st,
            3_648_667_684,
            212_001_001_001,
            Some(&map_res),
            &saved,
            slot,
        );
        assert!(!changed2 && frames2.is_empty());
        // Post-map query state: 23301 and 10121.cur_team expose type 7 team 6.
        assert_eq!(active_tmp_chars(&st), vec![(map_ids[0], 1006001)]);
        let teams = sc_character_teams_body(&st, &saved, slot);
        let cur = bytes_field(&teams, 3).into_iter().next().unwrap();
        let cf = proto::parse_fields(&cur);
        assert_eq!(proto::field_varint(&cf, 1), Some(7));
        let td = bytes_field(&cur, 4).into_iter().next().unwrap();
        assert_eq!(proto::field_varint(&proto::parse_fields(&td), 1), Some(6));
        // Leave map: 23303 only, no 10133, normal team after.
        let (leave, changed3) = sync_map_entry(&mut st, 3_648_667_684, 100_001_001_001, None, &saved, slot);
        assert!(changed3);
        assert!(leave.iter().all(|(c, _)| *c == proto::CMD_SC_TMP_CHARACTER_DEL_NTF));
        assert_eq!(frame_ids(&leave, 23303), map_ids);
        assert!(st.temp_team.active.is_empty());
        assert!(active_tmp_chars(&st).is_empty());
        // Story under map: map leave restores story.
        let story = TempSource::new(6, 1100216, 1);
        let _ = activate_source(&mut st, 3_648_667_684, story, &resolve_b(), &saved, slot);
        let story_ids = active_tmp_chars(&st).iter().map(|x| x.0).collect::<Vec<_>>();
        let _ = sync_map_entry(&mut st, 3_648_667_684, 212_001_001_001, Some(&map_res), &saved, slot);
        let (back, _) = sync_map_entry(&mut st, 3_648_667_684, 100_001_001_001, None, &saved, slot);
        let re = frame_ids(&back, 23302);
        assert_eq!(re, story_ids);
        assert!(back.iter().any(|(c, _)| *c == proto::CMD_SC_SET_TMP_TEAM_RSP));

        // Direct map-to-map switch replaces the old map source (no stale map
        // left underneath to be restored later).
        let map2_res = (4u32, vec![(1004001u32, 1001u32)], 1u32);
        let _ = sync_map_entry(&mut st, 3_648_667_684, 212_001_001_001, Some(&map_res), &saved, slot);
        let (sw, changed_sw) = sync_map_entry(
            &mut st,
            3_648_667_684,
            209_001_001_001,
            Some(&map2_res),
            &saved,
            slot,
        );
        assert!(changed_sw);
        assert!(sw.iter().any(|(c, _)| *c == proto::CMD_SC_TMP_CHARACTER_DEL_NTF));
        assert!(sw.iter().any(|(c, _)| *c == proto::CMD_SC_TMP_CHARACTER_ADD_NTF));
        assert_eq!(st.temp_team.active.iter().filter(|t| t.source.is_map()).count(), 1);
    }

    #[test]
    fn reject_and_20800_20801_20802_consistency() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        // Reject unresolvable source: result != 0, no fake activation.
        let bad = reject_source(&st, TempSource::new(6, 424242, 1), &saved, slot);
        assert_eq!(bad.result, 1);
        let (r, _, _, _, cur) = parse_10133(&bad.body);
        assert_eq!(r, 1);
        assert!(st.temp_team.active.is_empty());
        let cf = proto::parse_fields(&cur);
        // Current team is normal saved team (no temp team_type).
        assert_eq!(proto::field_varint(&cf, 1), None);

        let src = TempSource::new(6, 1100216, 1);
        let rsp = activate_source(&mut st, 3_648_667_684, src, &resolve_b(), &saved, slot);
        let temp_ids = frame_ids(&rsp.before_reply, 23302);
        // Empty 20800 returns all owned roster chars (3), no temp.
        let roster = [1001u32, 1006, 1011];
        let empty = sc_outside_attrib_query_body(&st, &roster, &[], &saved);
        let ef = proto::parse_fields(&empty);
        assert_eq!(proto::field_varint(&ef, 1).unwrap_or(0), 0);
        let datas = bytes_field(&empty, 2);
        assert_eq!(datas.len(), 3);
        let insts: Vec<u64> = datas
            .iter()
            .map(|d| proto::field_varint(&proto::parse_fields(d), 1).unwrap_or(0))
            .collect();
        assert_eq!(
            insts,
            vec![
                proto::owned_inst_id(1001),
                proto::owned_inst_id(1006),
                proto::owned_inst_id(1011)
            ]
        );
        assert!(insts.iter().all(|id| !temp_ids.contains(id)));
        // Explicit temp id gets temp profile and same inst id as 20802.
        let q = sc_outside_attrib_query_body(&st, &roster, &temp_ids, &saved);
        let qdatas = bytes_field(&q, 2);
        assert_eq!(qdatas.len(), temp_ids.len());
        let active = active_tmp_chars(&st);
        for (i, (d, want_inst)) in qdatas.iter().zip(temp_ids.iter()).enumerate() {
            let df = proto::parse_fields(d);
            assert_eq!(proto::field_varint(&df, 1), Some(*want_inst));
            let want_rows = crate::attributes::temp_attributes(active[i].1).map(|x| x.len()).unwrap_or(0);
            assert!(want_rows >= 13);
            assert_eq!(bytes_field(d, 2).len(), want_rows);
        }
        let ntf = frame_ids(&rsp.after_reply, 20802);
        assert_eq!(ntf.len(), 5);
        // Every 20800 id for temp is present in 20802 and 23301 list.
        for id in &temp_ids {
            assert!(ntf.contains(id));
            assert!(active_tmp_chars(&st).iter().any(|(x, _)| x == id));
        }
        // 20802 payload for a temp id matches 20801 payload.
        let temp_frame = rsp
            .after_reply
            .iter()
            .find(|(_, body)| {
                let d = bytes_field(body, 1).into_iter().next().unwrap_or_default();
                proto::field_varint(&proto::parse_fields(&d), 1) == Some(temp_ids[0])
            })
            .expect("temp 20802");
        let ntf_data = bytes_field(&temp_frame.1, 1).into_iter().next().unwrap();
        let q_data = qdatas
            .iter()
            .find(|d| proto::field_varint(&proto::parse_fields(d), 1) == Some(temp_ids[0]))
            .unwrap();
        assert_eq!(&ntf_data, q_data, "20801 and 20802 must use the same resolver");
    }

    #[test]
    fn config_files_resolve_into_lifecycle() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(tmp) = crate::tmp_teams::TmpTeams::load(&dir) else { return };
        let Some(map) = crate::tmp_teams::MapTmpTeams::load(&dir) else { return };
        ensure();
        let story = tmp.resolve(1100216, 1).expect("story team 16");
        assert_eq!(story.0, 16);
        let map_res = map.resolve(212_001_001_001, 0, 1).expect("map team 6");
        assert_eq!(map_res.0, 6);
        let (saved, slot) = saved3();
        let mut st = State::default();
        let rsp = activate_source(&mut st, 3_648_667_684, TempSource::new(6, 1100216, 1), &story, &saved, slot);
        assert_eq!(rsp.result, 0);
        let mp = sync_map_entry(&mut st, 3_648_667_684, 212_001_001_001, Some(&map_res), &saved, slot);
        assert!(mp.1);
        // Map is top; leaving restores story with same ids.
        let story_ids = st.temp_team.active[0].members.iter().map(|m| m.inst_id).collect::<Vec<_>>();
        let leave = sync_map_entry(&mut st, 3_648_667_684, 100_001_001_001, None, &saved, slot);
        assert_eq!(frame_ids(&leave.0, 23302), story_ids);
    }

    #[test]
    fn remove_persistent_accepted_transition_cleans_before_progress_reset() {
        ensure();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(engine) = crate::tasks::TaskEngine::load(&dir) else { return };
        let (saved, slot) = saved3();
        let mut st = State::default();
        let src12 = TempSource::new(6, 100010146, 1);
        let team12 = (12u32, vec![(1009001u32, 1001u32)], 1u32);
        let _ = activate_source(&mut st, 3_648_667_684, src12, &team12, &saved, slot);

        let mut ts = crate::tasks::TaskState::start(&engine.tables, 10001).expect("task 10001");
        let steps = engine.tables.task(10001).unwrap().steps.clone();
        let step_idx = steps.iter().position(|s| s == "1000177").expect("step 1000177");
        ts.step_idx = step_idx;
        if let Some(sd) = engine.tables.step(1000177) {
            for aid_s in &sd.actions {
                let aid: u64 = aid_s.parse().unwrap_or(0);
                if aid != 100017704 {
                    ts.progress.insert(aid, 1);
                }
            }
        }
        let action_id = 100017704u64;
        let def = engine.tables.action(action_id).expect("action 100017704");
        assert_eq!(def.target_type, 6);
        assert_eq!(def.client_param1, "100010146");
        let before = ts.progress.get(&action_id).copied().unwrap_or(0);
        // A non-RemovePersistent action type must not clean up a temp source
        // even when its client_param1 names the active source.
        assert!(accepted_action_cleanup(&st.temp_team, 5, def.task_type, &def.client_param1, before, 1).is_none());
        // Accepted transition is determined BEFORE advancement resets progress.
        let hit = accepted_action_cleanup(&st.temp_team, def.target_type, def.task_type, &def.client_param1, before, 1)
            .expect("RemovePersistent accepted transition must match active source");
        assert_eq!(hit, src12);
        let _ = engine.on_action_update(&mut ts, action_id, 1, 1);
        assert_eq!(ts.progress.get(&action_id).copied().unwrap_or(0), 0);
        assert!(ts.step_idx > step_idx, "completing step must advance");
        let rsp = remove_active_source(&mut st, hit, &saved, slot).expect("cleanup response");
        assert_eq!(rsp.result, 0);
        assert!(st.temp_team.active.is_empty());
    }

    #[test]
    fn stale_delayed_team12_request_removes_only_team12_then_final_clear() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let src12 = TempSource::new(6, 100010146, 1);
        let src13 = TempSource::new(6, 100010135, 1);
        let team12 = (12u32, vec![(1009001u32, 1001u32)], 1u32);
        let _ = activate_source(&mut st, 3_648_667_684, src12, &team12, &saved, slot);
        let r13 = activate_source(&mut st, 3_648_667_684, src13, &resolve_a(), &saved, slot);
        let ids13 = frame_ids(&r13.before_reply, 23302);
        assert_eq!(st.temp_team.active.len(), 2);

        // Delayed stale 10132 for departed team12 while team13 is visible:
        // gateway clears only the requested source, never default/top.
        let stale = clear_source(&mut st, src12, &saved, slot);
        assert_eq!(stale.result, 0);
        assert_eq!(st.temp_team.active.len(), 1);
        assert_eq!(st.temp_team.current().unwrap().source, src13);
        assert_eq!(active_tmp_chars(&st).iter().map(|x| x.0).collect::<Vec<_>>(), ids13);
        assert!(frame_ids(&stale.before_reply, 23303).is_empty());
        assert!(frame_ids(&stale.before_reply, 23302).is_empty());
        // Repeating the stale source request rejects without touching team13.
        let stale2 = clear_source(&mut st, src12, &saved, slot);
        assert_eq!(stale2.result, 1);
        assert_eq!(st.temp_team.current().unwrap().source, src13);
        // Final clear pops team13 and restores the full saved normal team.
        let fin = clear_source(&mut st, TempSource::default(), &saved, slot);
        assert_eq!(fin.result, 0);
        assert_eq!(frame_ids(&fin.before_reply, 23303), ids13);
        assert!(st.temp_team.active.is_empty());
        assert_eq!(frame_ids(&fin.after_reply, 20802).len(), 3);
    }

    #[test]
    fn map_under_story_leave_map_drops_expired_map_without_resurrection() {
        ensure();
        let (saved, slot) = saved3();
        let mut st = State::default();
        let map_res = (6u32, vec![(1006001u32, 1002u32)], 1u32);
        let (mf, mchg) = sync_map_entry(&mut st, 3_648_667_684, 212_001_001_001, Some(&map_res), &saved, slot);
        assert!(mchg);
        let map_ids = frame_ids(&mf, 23302);
        let story = TempSource::new(6, 1100216, 1);
        let rs = activate_source(&mut st, 3_648_667_684, story, &resolve_b(), &saved, slot);
        let story_ids = frame_ids(&rs.before_reply, 23302);
        assert_eq!(st.temp_team.active.len(), 2);

        // Leave map while story is above map: expired map entry is removed
        // even below the top; visible story team stays untouched.
        let (leave, leave_changed) = sync_map_entry(&mut st, 3_648_667_684, 100_001_001_001, None, &saved, slot);
        assert!(leave_changed);
        assert!(leave.is_empty());
        assert_eq!(st.temp_team.active.len(), 1);
        assert_eq!(st.temp_team.current().unwrap().source, story);
        assert_eq!(active_tmp_chars(&st).iter().map(|x| x.0).collect::<Vec<_>>(), story_ids);

        // Reconnect before story clear: map stays gone, story persists.
        let json = serde_json::to_string(&st).unwrap();
        let mut reconnected: State = serde_json::from_str(&json).unwrap();
        assert_eq!(reconnected.temp_team.active.len(), 1);
        assert!(reconnected.temp_team.active.iter().all(|t| !t.source.is_map()));
        assert_eq!(active_tmp_chars(&reconnected).iter().map(|x| x.0).collect::<Vec<_>>(), story_ids);

        // Clearing story must not resurrect departed map temp members.
        let fin = clear_source(&mut reconnected, TempSource::default(), &saved, slot);
        assert_eq!(fin.result, 0);
        assert_eq!(frame_ids(&fin.before_reply, 23303), story_ids);
        let adds = frame_ids(&fin.before_reply, 23302);
        assert!(adds.is_empty(), "no map resurrection on story clear");
        assert!(map_ids.iter().all(|id| !adds.contains(id)));
        assert!(reconnected.temp_team.active.is_empty());
        let ntf = frame_ids(&fin.after_reply, 20802);
        assert_eq!(ntf.len(), 3);
        assert!(map_ids.iter().all(|id| !ntf.contains(id)));

        // Reconnect after final clear stays on the normal saved team.
        let json2 = serde_json::to_string(&reconnected).unwrap();
        let again: State = serde_json::from_str(&json2).unwrap();
        assert!(again.temp_team.active.is_empty());
        assert!(active_tmp_chars(&again).is_empty());
        let teams = sc_character_teams_body(&again, &saved, slot);
        let cur = bytes_field(&teams, 3).into_iter().next().unwrap();
        assert_eq!(proto::field_varint(&proto::parse_fields(&cur), 1), None);
    }

    #[test]
    fn owned_team_edit_rejects_temporary_mismatched_and_bad_slot_members() {
        ensure();
        let roster = vec![1001u32, 1002, 1006, 1011];
        let (saved, slot) = saved3();
        let mut st = State::default();
        let map_res = (6u32, vec![(1006001u32, 1002u32)], 1u32);
        let (mf, _) = sync_map_entry(&mut st, 3_648_667_684, 212_001_001_001, Some(&map_res), &saved, slot);
        let temp_inst = frame_ids(&mf, 23302)[0];
        assert!(st.temp_team.is_temp_instance(temp_inst));
        let valid = [(1u32, proto::owned_inst_id(1001), 1001u32), (2, proto::owned_inst_id(1006), 1006)];
        assert_eq!(
            validate_owned_team_edit(&valid, &roster, &st.temp_team),
            Some(vec![(proto::owned_inst_id(1001), 1001), (proto::owned_inst_id(1006), 1006)])
        );
        // Temporary instance paired with a character the account owns is rejected.
        assert!(validate_owned_team_edit(&[(1, temp_inst, 1002)], &roster, &st.temp_team).is_none());
        // Arbitrary/mismatched instance-character pair rejected.
        assert!(validate_owned_team_edit(&[(1, proto::owned_inst_id(1001), 1006)], &roster, &st.temp_team).is_none());
        assert!(validate_owned_team_edit(&[(1, 42, 1001)], &roster, &st.temp_team).is_none());
        // Unowned character with a canonical owned id rejected.
        assert!(validate_owned_team_edit(&[(1, proto::owned_inst_id(1009), 1009)], &roster, &st.temp_team).is_none());
        // Slot bounds, duplicates, and empty/oversized teams rejected.
        assert!(validate_owned_team_edit(&[(0, proto::owned_inst_id(1001), 1001)], &roster, &st.temp_team).is_none());
        assert!(validate_owned_team_edit(&[(5, proto::owned_inst_id(1001), 1001)], &roster, &st.temp_team).is_none());
        let dup_slot = [(1u32, proto::owned_inst_id(1001), 1001u32), (1, proto::owned_inst_id(1006), 1006)];
        assert!(validate_owned_team_edit(&dup_slot, &roster, &st.temp_team).is_none());
        let too_many = [
            (1u32, proto::owned_inst_id(1001), 1001u32),
            (2, proto::owned_inst_id(1002), 1002),
            (3, proto::owned_inst_id(1006), 1006),
            (4, proto::owned_inst_id(1011), 1011),
            (1, proto::owned_inst_id(1001), 1001),
        ];
        assert!(validate_owned_team_edit(&too_many, &roster, &st.temp_team).is_none());
        assert!(validate_owned_team_edit(&[], &roster, &st.temp_team).is_none());
    }

    fn map_resume_fixture() -> Option<(
        crate::tmp_teams::MapTmpTeams,
        crate::tasks::TaskEngine,
        Vec<String>,
    )> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let map = crate::tmp_teams::MapTmpTeams::load(&dir)?;
        let engine = crate::tasks::TaskEngine::load(&dir)?;
        let steps = engine.tables.task(11004).expect("task 11004").steps.clone();
        Some((map, engine, steps))
    }

    #[test]
    fn map_entry_resume_keeps_override_team8_source_and_ids() {
        ensure();
        let Some((map, engine, steps)) = map_resume_fixture() else { return };
        let map_id = 213_001_001_001u64;
        let role = 3_648_667_684u64;
        let (saved, slot) = saved3();
        // Resumed at step 11004041, past authored override step 11004029.
        let ctx = map.effective_context(map_id, 11004, 11004041, &steps, Some(&engine.tables));
        assert_eq!(ctx, 11004029);
        let res8 = map.resolve(map_id, ctx, 1).expect("override team 8");
        assert_eq!(res8.0, 8);
        assert_eq!(
            res8.1,
            vec![(1008001, 1002), (1008002, 1004), (1008003, 1006)]
        );

        let mut st = State::default();
        let (frames, changed) =
            sync_map_entry_ctx(&mut st, role, map_id, ctx, Some(&res8), &saved, slot);
        assert!(changed);
        let ids8 = frame_ids(&frames, 23302);
        assert_eq!(ids8.len(), 3);
        let top = st.temp_team.current().expect("active map team").clone();
        assert_eq!(top.team_id, 8);
        assert_eq!(top.source, TempSource::new(7, map_id, ctx));
        assert_eq!(
            active_tmp_chars(&st),
            vec![
                (ids8[0], 1008001),
                (ids8[1], 1008002),
                (ids8[2], 1008003),
            ]
        );
        let key8 = alloc_key(role, TempSource::new(7, map_id, ctx));
        let alloc8: Vec<u64> = st.temp_team.allocations[&key8]
            .iter()
            .map(|a| a.inst_id)
            .collect();
        assert_eq!(alloc8, ids8);

        // Reconnect and enter the same map at the same task step: persisted
        // override source/team/ids are preserved with no wire churn/default reset.
        let json = serde_json::to_string(&st).unwrap();
        let mut reconnected: State = serde_json::from_str(&json).unwrap();
        let (frames2, changed2) = sync_map_entry_ctx(
            &mut reconnected,
            role,
            map_id,
            ctx,
            Some(&res8),
            &saved,
            slot,
        );
        assert!(!changed2, "resume must preserve matching active map team");
        assert!(frames2.is_empty());
        let top2 = reconnected.temp_team.current().unwrap();
        assert_eq!(top2.team_id, 8);
        assert_eq!(top2.source, TempSource::new(7, map_id, ctx));
        assert_eq!(frame_ids(&frames2, 23302), Vec::<u64>::new());
        assert_eq!(
            top2.members.iter().map(|m| m.inst_id).collect::<Vec<_>>(),
            ids8
        );
    }

    #[test]
    fn map_entry_preserves_persisted_same_map_override_source_below_story() {
        ensure();
        let Some((map, _engine, _steps)) = map_resume_fixture() else { return };
        let map_id = 213_001_001_001u64;
        let role = 3_648_667_684u64;
        let ctx = 11004029u64;
        let res8 = map.resolve(map_id, ctx, 1).expect("override team 8");
        let (saved, slot) = saved3();
        let mut st = State::default();
        let (mf, _) = sync_map_entry_ctx(&mut st, role, map_id, ctx, Some(&res8), &saved, slot);
        let ids8 = frame_ids(&mf, 23302);
        assert_eq!(ids8.len(), 3);
        // Story source stacked above the persisted override map source.
        let story = TempSource::new(6, 1100216, 1);
        let _ = activate_source(&mut st, role, story, &resolve_b(), &saved, slot);
        assert_eq!(st.temp_team.active.len(), 2);
        // A same-map sync that resolves the same team must reuse the existing
        // map entry and keep its override source (src_ext), not reset it to
        // the default context 0.
        let (_, changed) = sync_map_entry(&mut st, role, map_id, Some(&res8), &saved, slot);
        assert!(changed);
        let top = st.temp_team.current().expect("map entry on top").clone();
        assert_eq!(top.team_id, 8);
        assert_eq!(top.source, TempSource::new(7, map_id, ctx));
        assert_eq!(
            top.members.iter().map(|m| m.inst_id).collect::<Vec<_>>(),
            ids8
        );
        assert!(st
            .temp_team
            .allocations
            .contains_key(&alloc_key(role, TempSource::new(7, map_id, ctx))));
        assert!(!st
            .temp_team
            .allocations
            .contains_key(&alloc_key(role, TempSource::new(7, map_id, 0))));
    }

    #[test]
    fn map_override_and_default_allocations_distinct_by_src_ext() {
        ensure();
        let Some((map, _engine, _steps)) = map_resume_fixture() else { return };
        let map_id = 213_001_001_001u64;
        let role = 3_648_667_684u64;
        let (saved, slot) = saved3();
        let ctx8 = 11004029u64;
        let ctx10 = 11004048u64;
        let res8 = map.resolve(map_id, ctx8, 1).expect("team 8");
        let res10 = map.resolve(map_id, ctx10, 1).expect("team 10 override");
        let default10 = map.resolve(map_id, 0, 1).expect("default team 10");
        assert_eq!(res8.0, 8);
        assert_eq!(res10.0, 10);
        assert_eq!(default10.0, 10);

        let mut st = State::default();
        let (f8, _) = sync_map_entry_ctx(&mut st, role, map_id, ctx8, Some(&res8), &saved, slot);
        let ids8 = frame_ids(&f8, 23302);
        assert_eq!(ids8.len(), 3);

        // Client 10132 override transition to step 11004048 team 10 replaces
        // the active map team while keeping both persisted allocation slots.
        let src10 = TempSource::new(7, map_id, ctx10);
        let rsp10 = activate_source(&mut st, role, src10, &res10, &saved, slot);
        assert_eq!(rsp10.result, 0);
        assert!(rsp10.changed);
        let ids10 = frame_ids(&rsp10.before_reply, 23302);
        assert_eq!(ids10.len(), 1);
        assert!(ids10.iter().all(|id| !ids8.contains(id)));
        let top10 = st.temp_team.current().unwrap().clone();
        assert_eq!(top10.team_id, 10);
        assert_eq!(top10.source, src10);
        assert!(st
            .temp_team
            .allocations
            .contains_key(&alloc_key(role, TempSource::new(7, map_id, ctx8))));
        assert!(st
            .temp_team
            .allocations
            .contains_key(&alloc_key(role, TempSource::new(7, map_id, ctx10))));

        // Default context 0 allocation is separate from both override slots.
        // (On a fresh state; syncing the same team 10 shape onto the active
        // 11004048 map entry preserves that override source instead.)
        let mut st_default = State::default();
        let (fd, _) =
            sync_map_entry_ctx(&mut st_default, role, map_id, 0, Some(&default10), &saved, slot);
        let ids_default = frame_ids(&fd, 23302);
        assert_eq!(ids_default.len(), 1);
        assert!(st_default
            .temp_team
            .allocations
            .contains_key(&alloc_key(role, TempSource::new(7, map_id, 0))));

        // Switching back to the 11004029 override reuses the exact team 8 ids.
        let src8 = TempSource::new(7, map_id, ctx8);
        let rsp8 = activate_source(&mut st, role, src8, &res8, &saved, slot);
        assert_eq!(rsp8.result, 0);
        assert!(rsp8.changed);
        assert_eq!(frame_ids(&rsp8.before_reply, 23302), ids8);
        let top8 = st.temp_team.current().unwrap().clone();
        assert_eq!(top8.team_id, 8);
        assert_eq!(top8.source, src8);
        // Both override allocation slots remain persisted.
        for s in [
            TempSource::new(7, map_id, ctx8),
            TempSource::new(7, map_id, ctx10),
        ] {
            assert!(st
                .temp_team
                .allocations
                .contains_key(&alloc_key(role, s)));
        }
    }
}

//! Case, clue and task-stage configuration and state helpers.
//!
//! Configuration is extracted from the installed client tables into
//! `data/case_catalog.json` by `tools/capture/extract_case_catalog.py`.
//! Server target semantics implemented here:
//!   7  unlock authored case
//!   8  grant authored clue id list atomically
//!   17 wait for clue ownership (default form only; mode 2 stays pending)
//!   34 complete the authored Task-advance stage
//!   35 hide authored case
//!   36 wait for an actually completed Publish stage or ending path

use crate::progression::CaseState;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static CATALOG: OnceLock<Option<Catalog>> = OnceLock::new();

#[derive(Clone, Debug)]
pub struct CaseDef {
    pub id: u32,
    pub start_stage: Option<u32>,
    pub multi_ending: bool,
    pub reward: u32,
}

#[derive(Clone, Debug)]
pub struct ClueDef {
    pub id: u32,
    pub case_id: u32,
    pub auto_unlock_case: bool,
    pub put_type: u32,
    pub node_ids: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct StageDef {
    pub id: u32,
    pub case_id: u32,
    pub advance_type: u32,
    pub clue_ids: Vec<u32>,
    pub next_stage_ids: Vec<u32>,
    pub give_clue_ids: Vec<u32>,
    pub ending_type: u32,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub cases: HashMap<u32, CaseDef>,
    pub clues: HashMap<u32, ClueDef>,
    pub stages: HashMap<u32, StageDef>,
}

fn u32v(v: &Value, key: &str) -> u32 {
    v.get(key).and_then(|x| x.as_u64()).unwrap_or(0) as u32
}

fn u32s(v: &Value, key: &str) -> Vec<u32> {
    v.get(key)
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect())
        .unwrap_or_default()
}

pub fn init(data_dir: &Path) -> bool {
    let loaded = load(&data_dir.join("case_catalog.json"));
    let ok = loaded.is_some();
    let _ = CATALOG.set(loaded);
    ok
}

pub fn load(path: &Path) -> Option<Catalog> {
    let raw = fs::read_to_string(path).ok()?;
    let doc: Value = serde_json::from_str(&raw).ok()?;
    let mut cat = Catalog {
        cases: HashMap::new(),
        clues: HashMap::new(),
        stages: HashMap::new(),
    };
    if let Some(obj) = doc.get("cases").and_then(|x| x.as_object()) {
        for (k, v) in obj {
            let id = u32v(v, "id").max(k.parse().unwrap_or(0));
            let server = v.get("server").cloned().unwrap_or(Value::Null);
            let start = u32v(&server, "start_stage");
            cat.cases.insert(
                id,
                CaseDef {
                    id,
                    start_stage: if start == 0 { None } else { Some(start) },
                    multi_ending: u32v(&server, "multi_ending") != 0,
                    reward: u32v(&server, "reward"),
                },
            );
        }
    }
    if let Some(obj) = doc.get("clues").and_then(|x| x.as_object()) {
        for (k, v) in obj {
            let id = u32v(v, "id").max(k.parse().unwrap_or(0));
            let node_ids = v
                .get("client")
                .and_then(|c| c.get("node_ids"))
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect())
                .unwrap_or_default();
            cat.clues.insert(
                id,
                ClueDef {
                    id,
                    case_id: u32v(v, "case_id"),
                    auto_unlock_case: u32v(v, "auto_unlock_case") != 0,
                    put_type: u32v(v, "put_type"),
                    node_ids,
                },
            );
        }
    }
    if let Some(obj) = doc.get("server_stages").and_then(|x| x.as_object()) {
        for (k, v) in obj {
            let id = u32v(v, "id").max(k.parse().unwrap_or(0));
            cat.stages.insert(
                id,
                StageDef {
                    id,
                    case_id: u32v(v, "case_id"),
                    advance_type: u32v(v, "advance_type"),
                    clue_ids: u32s(v, "clue_ids"),
                    next_stage_ids: u32s(v, "next_stage_ids"),
                    give_clue_ids: u32s(v, "give_clue_ids"),
                    ending_type: u32v(v, "ending_type"),
                },
            );
        }
    }
    if cat.cases.is_empty() || cat.clues.is_empty() || cat.stages.is_empty() {
        return None;
    }
    Some(cat)
}

pub fn catalog() -> Option<&'static Catalog> {
    CATALOG.get().and_then(|o| o.as_ref())
}

pub fn gain_time_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn case_str(v: u32) -> String {
    v.to_string()
}

fn clue_owned(st: &CaseState, clue_id: u32) -> bool {
    st.clue_owned.contains_key(&clue_id.to_string())
}

fn clue_deduced(st: &CaseState, clue_id: u32) -> bool {
    st.clue_deduced.contains(&clue_id)
}

fn case_unlocked(st: &CaseState, case_id: u32) -> bool {
    st.unlocked_cases.contains(&case_id)
}

pub fn case_state_unlocked(st: &CaseState, case_id: u32) -> bool {
    case_unlocked(st, case_id)
}

/// Encode one ProcessingCase message (cs_case.proto).
pub fn encode_processing_case(st: &CaseState, cat: &Catalog, case_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    crate::proto::put_varint_field(&mut b, 1, case_id as u64);
    let finished_phase = st
        .stages
        .get(&case_str(case_id))
        .copied()
        .unwrap_or(0);
    if finished_phase != 0 {
        crate::proto::put_varint_field(&mut b, 2, finished_phase as u64);
    }
    let mut clue_ids: Vec<u32> = st
        .clue_owned
        .keys()
        .filter_map(|k| k.parse::<u32>().ok())
        .filter(|id| cat.clues.get(id).map(|c| c.case_id) == Some(case_id))
        .collect();
    clue_ids.sort_unstable();
    for cid in clue_ids {
        let gain = st.clue_owned.get(&cid.to_string()).copied().unwrap_or(0);
        let mut cs = Vec::new();
        crate::proto::put_varint_field(&mut cs, 1, cid as u64);
        if let Some(node) = st.clue_on_slot.get(&cid.to_string()).copied() {
            if node != 0 {
                crate::proto::put_varint_field(&mut cs, 2, 1);
                crate::proto::put_varint_field(&mut cs, 3, node as u64);
            }
        }
        if gain != 0 {
            crate::proto::put_varint_field(&mut cs, 4, gain);
        }
        if clue_deduced(st, cid) {
            crate::proto::put_varint_field(&mut cs, 5, 1);
        }
        crate::proto::put_bytes_field(&mut b, 3, &cs);
    }
    if let Some(list) = st.published_phases.get(&case_str(case_id)) {
        for p in list {
            crate::proto::put_varint_field(&mut b, 5, *p as u64);
        }
    }
    if st.reward_claimed.contains(&case_id) {
        crate::proto::put_varint_field(&mut b, 6, 1);
    }
    if let Some(list) = st.ending_phases.get(&case_str(case_id)) {
        for p in list {
            crate::proto::put_varint_field(&mut b, 7, *p as u64);
        }
    }
    for v in &st.played_videos {
        crate::proto::put_varint_field(&mut b, 8, *v as u64);
    }
    b
}

fn receive_ntf(st: &CaseState, cat: &Catalog, case_id: u32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    crate::proto::put_varint_field(&mut b, 1, case_id as u64);
    for k in st.clue_owned.keys() {
        let Ok(cid) = k.parse::<u32>() else { continue };
        let Some(cd) = cat.clues.get(&cid) else { continue };
        if cd.case_id != case_id {
            continue;
        }
        let gain = st.clue_owned.get(k).copied().unwrap_or(0);
        let mut cs = Vec::new();
        crate::proto::put_varint_field(&mut cs, 1, cid as u64);
        if let Some(node) = st.clue_on_slot.get(k).copied() {
            if node != 0 {
                crate::proto::put_varint_field(&mut cs, 2, 1);
                crate::proto::put_varint_field(&mut cs, 3, node as u64);
            }
        }
        if gain != 0 {
            crate::proto::put_varint_field(&mut cs, 4, gain);
        }
        if clue_deduced(st, cid) {
            crate::proto::put_varint_field(&mut cs, 5, 1);
        }
        crate::proto::put_bytes_field(&mut b, 2, &cs);
    }
    (10704, b)
}

fn update_ntf(st: &CaseState, cat: &Catalog, case_id: u32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    let pc = encode_processing_case(st, cat, case_id);
    crate::proto::put_bytes_field(&mut b, 1, &pc);
    // reminder_info field 2 omitted when no reminder applies.
    (10709, b)
}

fn new_clue_ntf(clue_id: u32, gain: u64) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    crate::proto::put_varint_field(&mut b, 1, clue_id as u64);
    if gain != 0 {
        crate::proto::put_varint_field(&mut b, 2, gain);
    }
    (10705, b)
}

fn hide_ntf(case_id: u32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    crate::proto::put_varint_field(&mut b, 1, case_id as u64);
    (10716, b)
}

fn stage_requirements_ready(st: &CaseState, cat: &Catalog, stage_id: u32) -> bool {
    let Some(def) = cat.stages.get(&stage_id) else { return false };
    def.clue_ids
        .iter()
        .all(|cid| clue_owned(st, *cid) && clue_deduced(st, *cid))
}

/// Advance Auto stages from the case current stage while their authored clue
/// conditions are satisfied. Ambiguous branches (multiple eligible Auto
/// successors) remain pending rather than inventing a choice.
pub fn sync_auto_stages(st: &mut CaseState, cat: &Catalog, case_id: u32, frames: &mut Vec<(u32, Vec<u8>)>) {
    if !case_unlocked(st, case_id) {
        return;
    }
    let key = case_str(case_id);
    for _ in 0..64 {
        let Some(&cur) = st.current_stage.get(&key) else { return };
        let Some(def) = cat.stages.get(&cur) else { return };
        if def.advance_type != 1 {
            return;
        }
        if !stage_requirements_ready(st, cat, cur) {
            return;
        }
        complete_stage_internal(st, cat, case_id, def, frames);
        // Pick the next stage only when exactly one eligible successor exists.
        let candidates: Vec<u32> = def
            .next_stage_ids
            .iter()
            .copied()
            .filter(|nid| cat.stages.get(nid).map(|s| s.case_id == case_id).unwrap_or(false))
            .collect();
        if candidates.is_empty() {
            st.current_stage.remove(&key);
            return;
        }
        if candidates.len() == 1 {
            st.current_stage.insert(key.clone(), candidates[0]);
            continue;
        }
        let eligible: Vec<u32> = candidates
            .iter()
            .copied()
            .filter(|nid| stage_requirements_ready(st, cat, *nid))
            .collect();
        if eligible.len() == 1 {
            st.current_stage.insert(key.clone(), eligible[0]);
            continue;
        }
        // Zero or multiple eligible branches: keep the case pending without a
        // guessed current stage.
        st.current_stage.remove(&key);
        return;
    }
}

fn complete_stage_internal(
    st: &mut CaseState,
    cat: &Catalog,
    case_id: u32,
    def: &StageDef,
    frames: &mut Vec<(u32, Vec<u8>)>,
) {
    if st.finished_stages.contains(&def.id) {
        return;
    }
    st.finished_stages.push(def.id);
    st.stages.insert(case_str(case_id), def.id);
    if def.ending_type != 0 {
        let e = st.ending_phases.entry(case_str(case_id)).or_default();
        if !e.contains(&def.id) {
            e.push(def.id);
        }
    }
    let mut grant_frames = Vec::new();
    if grant_clues_atomic(st, cat, &def.give_clue_ids, &mut grant_frames).is_ok() {
        frames.extend(grant_frames);
    }
    frames.push(update_ntf(st, cat, case_id));
}

pub fn complete_task_stage(st: &mut CaseState, cat: &Catalog, case_id: u32, stage_id: u32) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let Some(def) = cat.stages.get(&stage_id) else {
        return Err(format!("unknown stage {stage_id}"));
    };
    if def.case_id != case_id {
        return Err(format!("stage {stage_id} belongs to case {}, not {case_id}", def.case_id));
    }
    if !case_unlocked(st, case_id) {
        return Err(format!("case {case_id} is not unlocked"));
    }
    if def.advance_type != 2 {
        return Err(format!("stage {stage_id} is not a Task-advance stage"));
    }
    let key = case_str(case_id);
    if st.finished_stages.contains(&stage_id) {
        return Ok(Vec::new());
    }
    if !stage_requirements_ready(st, cat, stage_id) {
        return Err(format!("stage {stage_id} clue prerequisites not satisfied"));
    }
    let current = st.current_stage.get(&key).copied();
    let eligible_current = current == Some(stage_id)
        || (current.is_none()
            && (cat.cases.get(&case_id).and_then(|c| c.start_stage) == Some(stage_id)
                || def
                    .next_stage_ids
                    .iter()
                    .all(|_| false)));
    if !eligible_current {
        return Err(format!(
            "stage {stage_id} is not the authored current stage {:?}",
            current
        ));
    }
    let mut frames = Vec::new();
    complete_stage_internal(st, cat, case_id, def, &mut frames);
    let next = def.next_stage_ids.clone();
    if next.len() == 1 {
        st.current_stage.insert(key.clone(), next[0]);
        sync_auto_stages(st, cat, case_id, &mut frames);
    } else if next.is_empty() {
        st.current_stage.remove(&key);
    } else {
        st.current_stage.remove(&key);
        sync_auto_stages(st, cat, case_id, &mut frames);
        // After removing the current stage, branch selection requires explicit
        // eligibility; install a unique ready candidate if there is exactly one.
        let candidates: Vec<u32> = next
            .iter()
            .copied()
            .filter(|nid| cat.stages.get(nid).map(|s| s.case_id == case_id).unwrap_or(false))
            .collect();
        let eligible: Vec<u32> = candidates
            .iter()
            .copied()
            .filter(|nid| stage_requirements_ready(st, cat, *nid))
            .collect();
        if eligible.len() == 1 {
            st.current_stage.insert(key, eligible[0]);
            sync_auto_stages(st, cat, case_id, &mut frames);
        }
    }
    Ok(frames)
}

pub fn unlock_case(st: &mut CaseState, cat: &Catalog, case_id: u32) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let Some(def) = cat.cases.get(&case_id) else {
        return Err(format!("unknown case {case_id}"));
    };
    let mut frames = Vec::new();
    if !st.unlocked_cases.contains(&case_id) {
        st.unlocked_cases.push(case_id);
        st.hidden_cases.retain(|x| *x != case_id);
        frames.push(receive_ntf(st, cat, case_id));
    }
    if let Some(start) = def.start_stage {
        if !st.current_stage.contains_key(&case_str(case_id)) {
            st.current_stage.insert(case_str(case_id), start);
        }
    }
    sync_auto_stages(st, cat, case_id, &mut frames);
    frames.push(update_ntf(st, cat, case_id));
    Ok(frames)
}

pub fn grant_clues_atomic(
    st: &mut CaseState,
    cat: &Catalog,
    clue_ids: &[u32],
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> Result<(), String> {
    if clue_ids.is_empty() {
        return Err("empty clue list".to_string());
    }
    for cid in clue_ids {
        if !cat.clues.contains_key(cid) {
            return Err(format!("unknown clue id {cid}"));
        }
    }
    let now = gain_time_now();
    let mut changed_cases: HashSet<u32> = HashSet::new();
    let mut newly_owned: Vec<(u32, u64)> = Vec::new();
    let mut unlocked_now: Vec<u32> = Vec::new();
    for &cid in clue_ids {
        let cdef = cat.clues.get(&cid).cloned().unwrap();
        let key = cid.to_string();
        if !st.clue_owned.contains_key(&key) {
            st.clue_owned.insert(key.clone(), now);
            newly_owned.push((cid, now));
            if cdef.put_type == 2 {
                if let Some(node) = cdef.node_ids.first().copied() {
                    st.clue_on_slot.insert(key.clone(), node);
                }
            }
            changed_cases.insert(cdef.case_id);
            if !case_unlocked(st, cdef.case_id) && cdef.auto_unlock_case {
                st.unlocked_cases.push(cdef.case_id);
                if let Some(case_def) = cat.cases.get(&cdef.case_id) {
                    if let Some(start) = case_def.start_stage {
                        st.current_stage.insert(case_str(cdef.case_id), start);
                    }
                }
                unlocked_now.push(cdef.case_id);
            }
        }
    }
    for cid in &unlocked_now {
        frames.push(receive_ntf(st, cat, *cid));
    }
    let unlocked_set: HashSet<u32> = unlocked_now.iter().copied().collect();
    for (cid, gain) in newly_owned {
        let cdef = cat.clues.get(&cid).unwrap();
        if case_unlocked(st, cdef.case_id) && !unlocked_set.contains(&cdef.case_id) {
            frames.push(new_clue_ntf(cid, gain));
        }
    }
    for cid in &unlocked_now {
        sync_auto_stages(st, cat, *cid, frames);
    }
    for cid in &unlocked_now {
        frames.push(update_ntf(st, cat, *cid));
    }
    let unlocked_set: HashSet<u32> = unlocked_now.iter().copied().collect();
    for case_id in changed_cases {
        if !unlocked_set.contains(&case_id) && case_unlocked(st, case_id) {
            frames.push(update_ntf(st, cat, case_id));
        }
    }
    Ok(())
}

pub fn hide_case(st: &mut CaseState, cat: &Catalog, case_id: u32) -> Result<Vec<(u32, Vec<u8>)>, String> {
    if !cat.cases.contains_key(&case_id) {
        return Err(format!("unknown case {case_id}"));
    }
    if !st.hidden_cases.contains(&case_id) {
        st.hidden_cases.push(case_id);
    }
    Ok(vec![hide_ntf(case_id)])
}

/// Type 17 default ownership wait. Explicit mode 2 is intentionally pending
/// until its semantics are recovered.
pub fn clues_owned_for_wait(st: &CaseState, cat: &Catalog, clue_ids: &[u32], mode: u32) -> Result<bool, String> {
    if mode == 2 {
        return Err("type 17 clue wait mode 2 is unrecovered".to_string());
    }
    if mode != 0 {
        return Err(format!("type 17 unsupported mode {mode}"));
    }
    if clue_ids.is_empty() {
        return Err("type 17 empty clue list".to_string());
    }
    for cid in clue_ids {
        if !cat.clues.contains_key(cid) {
            return Err(format!("type 17 unknown clue id {cid}"));
        }
    }
    Ok(clue_ids.iter().all(|cid| clue_owned(st, *cid)))
}

pub fn stage_wait_satisfied(st: &CaseState, cat: &Catalog, case_id: u32, stage_id: u32) -> Result<bool, String> {
    let Some(def) = cat.stages.get(&stage_id) else {
        return Err(format!("unknown stage {stage_id}"));
    };
    if def.case_id != case_id {
        return Err(format!("stage {stage_id} belongs to case {}", def.case_id));
    }
    Ok(st.finished_stages.contains(&stage_id)
        || st
            .ending_phases
            .get(&case_str(case_id))
            .map(|v| v.contains(&stage_id))
            .unwrap_or(false))
}

pub fn stage_wait_by_id(st: &CaseState, cat: &Catalog, stage_id: u32) -> Result<bool, String> {
    let Some(def) = cat.stages.get(&stage_id) else {
        return Err(format!("unknown stage {stage_id}"));
    };
    stage_wait_satisfied(st, cat, def.case_id, stage_id)
}

pub fn case_data_response(st: &CaseState, cat: &Catalog) -> Vec<u8> {
    let mut b = Vec::new();
    let mut cases: Vec<u32> = st
        .unlocked_cases
        .iter()
        .copied()
        .filter(|c| !st.hidden_cases.contains(c))
        .collect();
    cases.sort_unstable();
    cases.dedup();
    for cid in cases {
        let pc = encode_processing_case(st, cat, cid);
        crate::proto::put_bytes_field(&mut b, 1, &pc);
    }
    for fid in &st.finished_cases {
        crate::proto::put_varint_field(&mut b, 2, *fid as u64);
    }
    b
}

pub fn clue_put_req(st: &mut CaseState, cat: &Catalog, body: &[u8]) -> Vec<u8> {
    use crate::proto::{parse_fields, Field};
    let fields = parse_fields(body);
    // New proto: repeated ClueStatus clues field 1 (length-delimited).
    let mut statuses: Vec<(u32, u32, u32, bool)> = Vec::new();
    for f in &fields {
        if let Field::Bytes(1, bytes) = f {
            let sf = parse_fields(bytes);
            let cid = crate::proto::field_varint(&sf, 1).unwrap_or(0) as u32;
            if cid != 0 {
                let on_slot = crate::proto::field_varint(&sf, 2).unwrap_or(0) != 0;
                let node = crate::proto::field_varint(&sf, 3).unwrap_or(0) as u32;
                let deduced = crate::proto::field_varint(&sf, 5).unwrap_or(0) != 0;
                statuses.push((cid, if on_slot { 1 } else { 0 }, node, deduced));
            }
        }
    }
    // Legacy smoke-test shape: varint field1 case_id, varint field2 clue_id.
    if statuses.is_empty() {
        let cid = crate::proto::field_varint(&fields, 2).unwrap_or(0) as u32;
        if cid != 0 {
            statuses.push((cid, 1, 0, false));
        }
    }
    let mut result: i32 = 0;
    let mut case_id: u32 = 0;
    let mut accepted: Vec<u32> = Vec::new();
    if statuses.is_empty() {
        result = 1;
    } else {
        // Validate atomically before mutating.
        for (cid, on_slot, node, _) in &statuses {
            let Some(def) = cat.clues.get(cid) else { result = 1; break };
            if !clue_owned(st, *cid) || !case_unlocked(st, def.case_id) {
                result = 1;
                break;
            }
            if *on_slot != 0 && *node != 0 {
                // A node can hold only one clue in the batch; reject conflicts.
                if let Some(existing) = st.clue_on_slot.iter().find(|(k, v)| *k != &cid.to_string() && **v == *node) {
                    if st.clue_on_slot.get(&cid.to_string()) != Some(node) {
                        let _ = existing;
                        result = 1;
                        break;
                    }
                }
            }
        }
        if result == 0 {
            for (cid, on_slot, node, _) in &statuses {
                let def = cat.clues.get(cid).unwrap();
                case_id = def.case_id;
                if *on_slot != 0 {
                    let n = if *node != 0 { *node } else { def.node_ids.first().copied().unwrap_or(0) };
                    st.clue_on_slot.insert(cid.to_string(), n);
                } else {
                    st.clue_on_slot.remove(&cid.to_string());
                }
                accepted.push(*cid);
            }
            // updates delivered via 10709 on next sync/case data
        }
    }
    let mut b = Vec::new();
    if result != 0 {
        crate::proto::put_varint_field(&mut b, 1, result as u64);
    }
    for cid in &accepted {
        let gain = st.clue_owned.get(&cid.to_string()).copied().unwrap_or(0);
        let mut cs = Vec::new();
        crate::proto::put_varint_field(&mut cs, 1, *cid as u64);
        if let Some(node) = st.clue_on_slot.get(&cid.to_string()).copied() {
            if node != 0 {
                crate::proto::put_varint_field(&mut cs, 2, 1);
                crate::proto::put_varint_field(&mut cs, 3, node as u64);
            }
        }
        if gain != 0 {
            crate::proto::put_varint_field(&mut cs, 4, gain);
        }
        crate::proto::put_bytes_field(&mut b, 2, &cs);
    }
    if case_id != 0 {
        crate::proto::put_varint_field(&mut b, 3, case_id as u64);
    }
    let finished: u32 = if case_id != 0 { st.stages.get(&case_id.to_string()).copied().unwrap_or(0) } else { 0 };
    if finished != 0 {
        crate::proto::put_varint_field(&mut b, 4, finished as u64);
    }
    b
}

pub fn clue_unput_req(st: &mut CaseState, cat: &Catalog, body: &[u8]) -> Vec<u8> {
    let fields = crate::proto::parse_fields(body);
    let cid = crate::proto::field_varint(&fields, 1).unwrap_or(0) as u32;
    let mut result = 0u32;
    let mut case_id = 0u32;
    if let Some(def) = cat.clues.get(&cid) {
        case_id = def.case_id;
        if clue_owned(st, cid) {
            st.clue_on_slot.remove(&cid.to_string());
        } else {
            result = 1;
        }
    } else {
        result = 1;
    }
    let mut b = Vec::new();
    if result != 0 {
        crate::proto::put_varint_field(&mut b, 1, result as u64);
    }
    crate::proto::put_varint_field(&mut b, 2, cid as u64);
    if case_id != 0 {
        crate::proto::put_varint_field(&mut b, 3, case_id as u64);
    }
    b
}

pub fn clue_deduce_req(st: &mut CaseState, cat: &Catalog, body: &[u8]) -> Vec<u8> {
    use crate::proto::{parse_fields, Field};
    let fields = parse_fields(body);
    let mut ids: Vec<u32> = Vec::new();
    for f in &fields {
        match f {
            Field::Bytes(1, bytes) => {
                let mut i = 0;
                while let Some(v) = crate::proto::get_varint(bytes, &mut i) {
                    ids.push(v as u32);
                }
            }
            Field::Varint(1, v) => ids.push(*v as u32),
            _ => {}
        }
    }
    let mut accepted = Vec::new();
    let mut case_id = 0u32;
    for cid in ids {
        if let Some(def) = cat.clues.get(&cid) {
            if clue_owned(st, cid) {
                if !st.clue_deduced.contains(&cid) {
                    st.clue_deduced.push(cid);
                }
                if case_id == 0 {
                    case_id = def.case_id;
                }
                accepted.push(cid);
            }
        }
    }
    let mut b = Vec::new();
    if accepted.is_empty() && !fields.is_empty() {
        crate::proto::put_varint_field(&mut b, 1, 1);
    }
    for cid in &accepted {
        crate::proto::put_varint_field(&mut b, 2, *cid as u64);
    }
    if case_id != 0 {
        crate::proto::put_varint_field(&mut b, 3, case_id as u64);
    }
    b
}

pub fn publish_req(
    st: &mut CaseState,
    cat: &Catalog,
    body: &[u8],
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> Vec<u8> {
    let fields = crate::proto::parse_fields(body);
    let case_id = crate::proto::field_varint(&fields, 1).unwrap_or(0) as u32;
    let mut result = 0u32;
    let mut already = false;
    let mut publish_phase = 0u32;
    if !case_unlocked(st, case_id) || !cat.cases.contains_key(&case_id) {
        result = 1;
    } else {
        let key = case_str(case_id);
        let cur = st.current_stage.get(&key).copied().unwrap_or(0);
        let stage = cat.stages.get(&cur).cloned();
        match stage {
            Some(def) if def.advance_type == 3 => {
                let list = st.published_phases.entry(key.clone()).or_default();
                if list.contains(&def.id) {
                    already = true;
                    publish_phase = def.id;
                } else {
                    list.push(def.id);
                    publish_phase = def.id;
                    complete_stage_internal(st, cat, case_id, &def, frames);
                    let next = def.next_stage_ids.clone();
                    if next.len() == 1 {
                        st.current_stage.insert(key.clone(), next[0]);
                        sync_auto_stages(st, cat, case_id, frames);
                    } else if next.is_empty() {
                        st.current_stage.remove(&key);
                    } else {
                        st.current_stage.remove(&key);
                    }
                }
            }
            Some(_) => {
                // Already published or not on a Publish stage; report the
                // already-published state when the stage was previously done.
                if let Some(prev) = st
                    .published_phases
                    .get(&key)
                    .and_then(|v| v.iter().rev().find(|p| cat.stages.get(p).map(|s| s.advance_type == 3).unwrap_or(false)))
                {
                    already = true;
                    publish_phase = *prev;
                } else {
                    result = 1;
                }
            }
            None => result = 1,
        }
    }
    let mut b = Vec::new();
    if result != 0 {
        crate::proto::put_varint_field(&mut b, 1, result as u64);
    }
    crate::proto::put_varint_field(&mut b, 2, case_id as u64);
    if already {
        crate::proto::put_varint_field(&mut b, 3, 1);
    }
    if publish_phase != 0 {
        crate::proto::put_varint_field(&mut b, 4, publish_phase as u64);
    }
    b
}

pub fn cases_for_deduced(clue_ids: &[u32], cat: &Catalog) -> Vec<u32> {
    let mut out: Vec<u32> = clue_ids
        .iter()
        .filter_map(|cid| cat.clues.get(cid).map(|c| c.case_id))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

pub fn current_stage_for_task(st: &CaseState, case_id: u32) -> Option<u32> {
    st.current_stage.get(&case_str(case_id)).copied()
}

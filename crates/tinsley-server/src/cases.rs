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
    pub task_ids: Vec<u32>,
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
                    task_ids: u32s(v, "task_ids"),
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

/// Authored case task ids activated when this case is published.
pub fn case_task_ids(case_id: u32) -> Option<Vec<u32>> {
    let cat = catalog()?;
    let def = cat.cases.get(&case_id)?;
    if def.task_ids.is_empty() {
        None
    } else {
        Some(def.task_ids.clone())
    }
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

fn authored_successors(cat: &Catalog, def: &StageDef, case_id: u32) -> Vec<u32> {
    def.next_stage_ids
        .iter()
        .copied()
        .filter(|nid| {
            cat.stages
                .get(nid)
                .map(|s| s.case_id == case_id)
                .unwrap_or(false)
        })
        .collect()
}

fn eligible_successors(st: &CaseState, cat: &Catalog, def: &StageDef, case_id: u32) -> Vec<u32> {
    authored_successors(cat, def, case_id)
        .into_iter()
        .filter(|nid| !st.finished_stages.contains(nid) && stage_requirements_ready(st, cat, *nid))
        .collect()
}

/// Without an installed current stage, only the authored start stage or an
/// authored, still-eligible branch successor of a completed stage may run.
/// An empty `next_stage_ids` list never satisfies this predicate.
fn stage_authorized_without_current(st: &CaseState, cat: &Catalog, case_id: u32, stage_id: u32) -> bool {
    if cat.cases.get(&case_id).and_then(|c| c.start_stage) == Some(stage_id) {
        return true;
    }
    st.finished_stages.iter().any(|prev_id| {
        cat.stages
            .get(prev_id)
            .map(|prev| {
                prev.case_id == case_id
                    && prev.next_stage_ids.contains(&stage_id)
                    && !prev
                        .next_stage_ids
                        .iter()
                        .any(|other| *other != stage_id && st.finished_stages.contains(other))
            })
            .unwrap_or(false)
    })
}

/// Resolve successors of a completed stage. Multiple authored branches stay
/// pending at the completed branch point when no successor is ready yet, so a
/// later clue deduction can reconsider them instead of losing `current_stage`.
/// If several branches are ready, choose the first in authored catalog order.
fn select_next_stage(
    st: &mut CaseState,
    cat: &Catalog,
    case_id: u32,
    key: &str,
    def: &StageDef,
) -> bool {
    let candidates = authored_successors(cat, def, case_id);
    if candidates.is_empty() {
        st.current_stage.remove(key);
        return false;
    }
    if candidates.len() == 1 {
        st.current_stage.insert(key.to_string(), candidates[0]);
        return true;
    }
    let eligible = eligible_successors(st, cat, def, case_id);
    if eligible.is_empty() {
        // Retain the completed branch point as pending state.
        st.current_stage.insert(key.to_string(), def.id);
        return false;
    }
    // Exactly one ready branch, or deterministic authored resolution (first
    // eligible entry in catalog order) when several branches are ready.
    st.current_stage.insert(key.to_string(), eligible[0]);
    true
}

/// Advance Auto stages from the case current stage while their authored clue
/// conditions are satisfied. Ambiguous branches remain pending at the branch
/// point until a branch is ready; if several are ready simultaneously the
/// first authored successor is used deterministically.
pub fn sync_auto_stages(st: &mut CaseState, cat: &Catalog, case_id: u32, frames: &mut Vec<(u32, Vec<u8>)>) {
    let _ = sync_auto_stages_changed(st, cat, case_id, frames);
}

/// Same as [`sync_auto_stages`], reporting whether stage state changed so a
/// caller can re-evaluate waits that depend on stage completion/advancement.
pub fn sync_auto_stages_changed(
    st: &mut CaseState,
    cat: &Catalog,
    case_id: u32,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> bool {
    if !case_unlocked(st, case_id) {
        return false;
    }
    let key = case_str(case_id);
    let mut changed = false;
    for _ in 0..64 {
        let Some(&cur) = st.current_stage.get(&key) else { return changed };
        let Some(def) = cat.stages.get(&cur) else { return changed };
        let finished = st.finished_stages.contains(&cur);
        let pending_branch = finished && def.next_stage_ids.len() > 1;
        if !pending_branch {
            if def.advance_type != 1 {
                return changed;
            }
            if !stage_requirements_ready(st, cat, cur) {
                return changed;
            }
            if !finished {
                complete_stage_internal(st, cat, case_id, def, frames);
                changed = true;
            }
        }
        let before = st.current_stage.get(&key).copied();
        let advanced = select_next_stage(st, cat, case_id, &key, def);
        if st.current_stage.get(&key).copied() != before {
            changed = true;
        }
        if !advanced {
            return changed;
        }
    }
    changed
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
    complete_task_stage_with_changed(st, cat, case_id, stage_id).map(|(frames, _)| frames)
}

/// Complete a Task-advance stage and report whether state changed so callers
/// can re-evaluate server waits after completion/advancement.
pub fn complete_task_stage_with_changed(
    st: &mut CaseState,
    cat: &Catalog,
    case_id: u32,
    stage_id: u32,
) -> Result<(Vec<(u32, Vec<u8>)>, bool), String> {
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
        return Ok((Vec::new(), false));
    }
    if !stage_requirements_ready(st, cat, stage_id) {
        return Err(format!("stage {stage_id} clue prerequisites not satisfied"));
    }
    let current = st.current_stage.get(&key).copied();
    let eligible_current = match current {
        Some(cur) => {
            cur == stage_id
                || (st.finished_stages.contains(&cur)
                    && stage_authorized_without_current(st, cat, case_id, stage_id))
        }
        None => stage_authorized_without_current(st, cat, case_id, stage_id),
    };
    if !eligible_current {
        return Err(format!(
            "stage {stage_id} is not the authored current stage {:?}",
            current
        ));
    }
    let mut frames = Vec::new();
    complete_stage_internal(st, cat, case_id, def, &mut frames);
    if select_next_stage(st, cat, case_id, &key, def) {
        let _ = sync_auto_stages_changed(st, cat, case_id, &mut frames);
    }
    Ok((frames, true))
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
    let mut frames = Vec::new();
    clue_put_req_with_frames(st, cat, body, &mut frames).0
}

/// Place clues on the board. CS_Case_Clue_Put is the put command itself: the
/// real client sends only clue_id (and usually an omitted node_id), never an
/// `on_slot=false` removal flag. Treating missing field 2 as "remove" broke the
/// evidence-board investigation. For non-multi-ending cases the client also
/// marks every placed clue as deduced locally, so authoritative state must do
/// the same and sync Auto stages before the reply is sent.
pub fn clue_put_req_with_frames(
    st: &mut CaseState,
    cat: &Catalog,
    body: &[u8],
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> (Vec<u8>, bool) {
    use crate::proto::{parse_fields, Field};
    let fields = parse_fields(body);
    // New proto: repeated ClueStatus clues field 1 (length-delimited).
    // (clue_id, legacy_on_slot_flag, requested_node, deduced_flag)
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
    let mut changed = false;
    let mut touched_cases: Vec<u32> = Vec::new();
    if statuses.is_empty() {
        result = 1;
    } else {
        // Validate atomically before mutating. Resolve default nodes first so
        // an omitted node_id cannot collide with another clue's own node.
        let mut resolved: Vec<(u32, u32, bool)> = Vec::new();
        for (cid, _on_slot, node, deduced) in &statuses {
            let Some(def) = cat.clues.get(cid) else { result = 1; break };
            if !clue_owned(st, *cid) || !case_unlocked(st, def.case_id) {
                result = 1;
                break;
            }
            let n = if *node != 0 {
                Some(*node)
            } else {
                def.node_ids.first().copied().filter(|n| *n != 0)
            };
            if let Some(n) = n {
                if let Some((other, _, _)) = resolved.iter().find(|(oc, on, _)| *oc != *cid && *on == n) {
                    let _ = other;
                    result = 1;
                    break;
                }
                if st
                    .clue_on_slot
                    .iter()
                    .any(|(k, v)| *k != cid.to_string() && *v == n)
                    && st.clue_on_slot.get(&cid.to_string()) != Some(&n)
                {
                    result = 1;
                    break;
                }
            }
            let auto_deduce = cat
                .cases
                .get(&def.case_id)
                .map(|c| !c.multi_ending)
                .unwrap_or(false);
            resolved.push((*cid, n.unwrap_or(0), *deduced || auto_deduce));
            touched_cases.push(def.case_id);
        }
        if result == 0 {
            for (cid, n, deduced) in &resolved {
                let def = cat.clues.get(cid).unwrap();
                case_id = def.case_id;
                // Placing a clue always puts it on a board slot. A node-less
                // clue still counts as on-board for deduction purposes.
                if *n != 0 {
                    st.clue_on_slot.insert(cid.to_string(), *n);
                } else {
                    st.clue_on_slot.remove(&cid.to_string());
                }
                if *deduced && !clue_deduced(st, *cid) {
                    st.clue_deduced.push(*cid);
                }
                accepted.push(*cid);
            }
            changed = true;
            touched_cases.sort_unstable();
            touched_cases.dedup();
            for cid in &touched_cases {
                if sync_auto_stages_changed(st, cat, *cid, frames) {
                    changed = true;
                }
            }
            if !frames.is_empty() {
                changed = true;
            }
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
        if clue_deduced(st, *cid) {
            crate::proto::put_varint_field(&mut cs, 5, 1);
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
    (b, changed)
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

fn parse_deduce_clue_ids(body: &[u8]) -> (Vec<u32>, bool) {
    use crate::proto::{parse_fields, Field};
    let fields = parse_fields(body);
    let non_empty = !fields.is_empty();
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
    (ids, non_empty)
}

fn deduce_clue_ids_internal(
    st: &mut CaseState,
    cat: &Catalog,
    body: &[u8],
) -> (Vec<u8>, bool, Vec<u32>) {
    let (ids, fields_non_empty) = parse_deduce_clue_ids(body);
    let mut accepted = Vec::new();
    let mut case_id = 0u32;
    let mut newly_deduced = false;
    for cid in &ids {
        if let Some(def) = cat.clues.get(cid) {
            if clue_owned(st, *cid) {
                if !st.clue_deduced.contains(cid) {
                    st.clue_deduced.push(*cid);
                    newly_deduced = true;
                }
                if case_id == 0 {
                    case_id = def.case_id;
                }
                accepted.push(*cid);
            }
        }
    }
    let mut b = Vec::new();
    if accepted.is_empty() && fields_non_empty {
        crate::proto::put_varint_field(&mut b, 1, 1);
    }
    for cid in &accepted {
        crate::proto::put_varint_field(&mut b, 2, *cid as u64);
    }
    if case_id != 0 {
        crate::proto::put_varint_field(&mut b, 3, case_id as u64);
    }
    (b, newly_deduced, ids)
}

pub fn clue_deduce_req(st: &mut CaseState, cat: &Catalog, body: &[u8]) -> Vec<u8> {
    deduce_clue_ids_internal(st, cat, body).0
}

/// Deduce clues, immediately sync Auto stages for every affected case into
/// `frames`, and report whether deduced/stage state changed so the caller can
/// re-evaluate server waits in the same reply burst.
pub fn clue_deduce_req_with_frames(
    st: &mut CaseState,
    cat: &Catalog,
    body: &[u8],
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> (Vec<u8>, bool) {
    let (resp, newly_deduced, ids) = deduce_clue_ids_internal(st, cat, body);
    let mut changed = newly_deduced;
    for case_id in cases_for_deduced(&ids, cat) {
        if sync_auto_stages_changed(st, cat, case_id, frames) {
            changed = true;
        }
    }
    if !frames.is_empty() {
        changed = true;
    }
    (resp, changed)
}

pub fn publish_req(
    st: &mut CaseState,
    cat: &Catalog,
    body: &[u8],
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> Vec<u8> {
    publish_req_with_changed(st, cat, body, frames).0
}

/// Publish a Publish-stage and report whether publish/stage state changed so
/// callers can re-evaluate server waits in the same reply burst.
pub fn publish_req_with_changed(
    st: &mut CaseState,
    cat: &Catalog,
    body: &[u8],
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> (Vec<u8>, bool) {
    let fields = crate::proto::parse_fields(body);
    let case_id = crate::proto::field_varint(&fields, 1).unwrap_or(0) as u32;
    let mut result = 0u32;
    let mut already = false;
    let mut publish_phase = 0u32;
    let mut changed = false;
    if !case_unlocked(st, case_id) || !cat.cases.contains_key(&case_id) {
        result = 1;
    } else {
        let key = case_str(case_id);
        let cur = st.current_stage.get(&key).copied().unwrap_or(0);
        let stage = cat.stages.get(&cur).cloned();
        match stage {
            Some(def) if def.advance_type == 3 => {
                let already_published = {
                    let list = st.published_phases.entry(key.clone()).or_default();
                    if list.contains(&def.id) {
                        true
                    } else {
                        list.push(def.id);
                        false
                    }
                };
                publish_phase = def.id;
                if already_published {
                    already = true;
                } else {
                    complete_stage_internal(st, cat, case_id, &def, frames);
                    changed = true;
                    if select_next_stage(st, cat, case_id, &key, &def) {
                        let _ = sync_auto_stages_changed(st, cat, case_id, frames);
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
    (b, changed)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progression::CaseState;

    fn stage(
        id: u32,
        case_id: u32,
        advance_type: u32,
        clue_ids: &[u32],
        next_stage_ids: &[u32],
        ending_type: u32,
    ) -> StageDef {
        StageDef {
            id,
            case_id,
            advance_type,
            clue_ids: clue_ids.to_vec(),
            next_stage_ids: next_stage_ids.to_vec(),
            give_clue_ids: Vec::new(),
            ending_type,
        }
    }

    fn clue(id: u32, case_id: u32) -> ClueDef {
        ClueDef {
            id,
            case_id,
            auto_unlock_case: false,
            put_type: 0,
            node_ids: Vec::new(),
        }
    }

    fn catalog(
        cases: &[(u32, Option<u32>)],
        clues: Vec<ClueDef>,
        stages: Vec<StageDef>,
    ) -> Catalog {
        let mut cat = Catalog {
            cases: HashMap::new(),
            clues: HashMap::new(),
            stages: HashMap::new(),
        };
        for &(id, start_stage) in cases {
            cat.cases.insert(
                id,
                CaseDef {
                    id,
                    start_stage,
                    multi_ending: false,
                    reward: 0,
                    task_ids: Vec::new(),
                },
            );
        }
        for c in clues {
            cat.clues.insert(c.id, c);
        }
        for s in stages {
            cat.stages.insert(s.id, s);
        }
        cat
    }

    fn unlocked(case_id: u32) -> CaseState {
        let mut st = CaseState::default();
        st.unlocked_cases.push(case_id);
        st
    }

    fn own_and_deduce(st: &mut CaseState, clue_ids: &[u32]) {
        for &cid in clue_ids {
            st.clue_owned.insert(cid.to_string(), 1);
            if !st.clue_deduced.contains(&cid) {
                st.clue_deduced.push(cid);
            }
        }
    }

    #[test]
    fn empty_successor_list_requires_authored_stage() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![],
            vec![
                stage(10, 1, 2, &[], &[], 0),
                stage(20, 1, 2, &[], &[], 0),
            ],
        );
        let mut st = unlocked(1);
        // No authored current stage: old `next_stage_ids.iter().all(|_| false)`
        // made every empty-successor stage eligible.
        let err = complete_task_stage(&mut st, &cat, 1, 20).unwrap_err();
        assert!(err.contains("not the authored current stage"), "{err}");
        assert!(!st.finished_stages.contains(&20));
        assert!(!st.current_stage.contains_key("1"));

        // The authored start stage is still allowed without current_stage.
        let (frames, changed) = complete_task_stage_with_changed(&mut st, &cat, 1, 10).unwrap();
        assert!(changed);
        assert!(!frames.is_empty());
        assert!(st.finished_stages.contains(&10));
    }

    #[test]
    fn eligible_branch_requires_authored_predecessor_and_unused_branch() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1), clue(102, 1)],
            vec![
                stage(10, 1, 2, &[], &[20, 21], 0),
                stage(20, 1, 2, &[101], &[], 1),
                stage(21, 1, 2, &[102], &[], 2),
            ],
        );
        let mut st = unlocked(1);
        st.finished_stages.push(10); // predecessor completed, current pending
        own_and_deduce(&mut st, &[101, 102]);

        let (frames, changed) = complete_task_stage_with_changed(&mut st, &cat, 1, 20).unwrap();
        assert!(changed);
        assert!(!frames.is_empty());
        assert!(st.finished_stages.contains(&20));

        // The alternate branch is no longer an eligible authored branch.
        let err = complete_task_stage(&mut st, &cat, 1, 21).unwrap_err();
        assert!(err.contains("not the authored current stage"), "{err}");
        assert!(!st.finished_stages.contains(&21));

        // A stage not authored as start or branch successor is still rejected.
        let cat2 = catalog(
            &[(1, Some(10))],
            vec![],
            vec![
                stage(10, 1, 2, &[], &[], 0),
                stage(99, 1, 2, &[], &[], 0),
            ],
        );
        let mut st2 = unlocked(1);
        st2.finished_stages.push(10);
        assert!(complete_task_stage(&mut st2, &cat2, 1, 99).is_err());
    }

    #[test]
    fn ambiguous_auto_branch_retains_pending_state_and_resolves_later() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1), clue(102, 1)],
            vec![
                stage(10, 1, 1, &[], &[20, 21], 0),
                stage(20, 1, 1, &[101], &[30], 0),
                stage(21, 1, 1, &[102], &[30], 0),
                stage(30, 1, 3, &[], &[], 0),
            ],
        );
        let mut st = CaseState::default();
        let mut frames = Vec::new();
        unlock_case(&mut st, &cat, 1).unwrap();

        // Stage 10 completes, but neither branch is ready. The branch point
        // must remain installed as pending state, not be dropped.
        assert!(st.finished_stages.contains(&10));
        assert_eq!(st.current_stage.get("1").copied(), Some(10));
        assert!(!st.finished_stages.contains(&20));
        assert!(!st.finished_stages.contains(&21));

        // Same state is stable on repeated sync (no lost pending marker).
        assert!(!sync_auto_stages_changed(&mut st, &cat, 1, &mut frames));
        assert_eq!(st.current_stage.get("1").copied(), Some(10));

        own_and_deduce(&mut st, &[101]);
        frames.clear();
        assert!(sync_auto_stages_changed(&mut st, &cat, 1, &mut frames));
        assert!(!frames.is_empty());
        assert!(st.finished_stages.contains(&10));
        assert!(st.finished_stages.contains(&20));
        assert!(!st.finished_stages.contains(&21));
        assert_eq!(st.current_stage.get("1").copied(), Some(30));
    }

    #[test]
    fn ambiguous_both_ready_uses_deterministic_authored_order() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1), clue(102, 1)],
            vec![
                stage(10, 1, 1, &[], &[20, 21], 0),
                stage(20, 1, 1, &[101], &[30], 0),
                stage(21, 1, 1, &[102], &[30], 0),
                stage(30, 1, 3, &[], &[], 0),
            ],
        );
        let mut st = unlocked(1);
        st.current_stage.insert("1".to_string(), 10);
        own_and_deduce(&mut st, &[101, 102]);
        let mut frames = Vec::new();
        assert!(sync_auto_stages_changed(&mut st, &cat, 1, &mut frames));
        assert!(st.finished_stages.contains(&20));
        assert!(!st.finished_stages.contains(&21));
        assert_eq!(st.current_stage.get("1").copied(), Some(30));
    }

    #[test]
    fn task_branch_pending_state_resolves_after_clue_deduction() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1), clue(102, 1)],
            vec![
                stage(10, 1, 2, &[], &[20, 21], 0),
                stage(20, 1, 1, &[101], &[30], 0),
                stage(21, 1, 1, &[102], &[30], 0),
                stage(30, 1, 3, &[], &[], 0),
            ],
        );
        let mut st = unlocked(1);
        st.current_stage.insert("1".to_string(), 10);
        let (frames, changed) = complete_task_stage_with_changed(&mut st, &cat, 1, 10).unwrap();
        assert!(changed);
        assert!(!frames.is_empty());
        assert!(st.finished_stages.contains(&10));
        assert_eq!(st.current_stage.get("1").copied(), Some(10));

        own_and_deduce(&mut st, &[102]);
        let mut extra = Vec::new();
        assert!(sync_auto_stages_changed(&mut st, &cat, 1, &mut extra));
        assert!(!extra.is_empty());
        assert!(st.finished_stages.contains(&21));
        assert!(!st.finished_stages.contains(&20));
        assert_eq!(st.current_stage.get("1").copied(), Some(30));
    }

    #[test]
    fn publish_stage_advances_and_reports_state_changed() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1)],
            vec![
                stage(10, 1, 3, &[], &[20], 0),
                stage(20, 1, 1, &[101], &[30], 0),
                stage(30, 1, 3, &[], &[], 0),
            ],
        );
        let mut st = CaseState::default();
        unlock_case(&mut st, &cat, 1).unwrap();
        assert_eq!(st.current_stage.get("1").copied(), Some(10));

        let mut body = Vec::new();
        crate::proto::put_varint_field(&mut body, 1, 1);
        let mut frames = Vec::new();
        let (resp, changed) = publish_req_with_changed(&mut st, &cat, &body, &mut frames);
        assert!(changed);
        assert!(!frames.is_empty());
        assert!(st.finished_stages.contains(&10));
        assert!(st.published_phases.get("1").map(|v| v.contains(&10)).unwrap_or(false));
        assert_eq!(st.current_stage.get("1").copied(), Some(20));
        let rf = crate::proto::parse_fields(&resp);
        assert_eq!(crate::proto::field_varint(&rf, 1), None);
        assert_eq!(crate::proto::field_varint(&rf, 2), Some(1));
        assert_eq!(crate::proto::field_varint(&rf, 4), Some(10));

        // Once clue 101 is deduced, the Auto stage after publish advances.
        own_and_deduce(&mut st, &[101]);
        frames.clear();
        assert!(sync_auto_stages_changed(&mut st, &cat, 1, &mut frames));
        assert!(st.finished_stages.contains(&20));
        assert_eq!(st.current_stage.get("1").copied(), Some(30));
    }

    #[test]
    fn clue_deduce_with_frames_advances_stage_and_reports_changed() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1)],
            vec![
                stage(10, 1, 1, &[], &[20], 0),
                stage(20, 1, 1, &[101], &[30], 0),
                stage(30, 1, 3, &[], &[], 0),
            ],
        );
        let mut st = CaseState::default();
        unlock_case(&mut st, &cat, 1).unwrap();
        assert!(st.finished_stages.contains(&10));
        assert_eq!(st.current_stage.get("1").copied(), Some(20));

        st.clue_owned.insert("101".to_string(), 1);
        let mut body = Vec::new();
        crate::proto::put_varint_field(&mut body, 1, 101);
        let mut frames = Vec::new();
        let (resp, changed) = clue_deduce_req_with_frames(&mut st, &cat, &body, &mut frames);
        assert!(changed);
        assert!(!frames.is_empty());
        assert!(st.clue_deduced.contains(&101));
        assert!(st.finished_stages.contains(&20));
        assert_eq!(st.current_stage.get("1").copied(), Some(30));
        let rf = crate::proto::parse_fields(&resp);
        assert_eq!(crate::proto::field_varint(&rf, 1), None);
        assert_eq!(crate::proto::field_varint(&rf, 3), Some(1));

        // Legacy signature still deduces clues without discarding response.
        let mut st2 = unlocked(1);
        st2.clue_owned.insert("101".to_string(), 1);
        let resp2 = clue_deduce_req(&mut st2, &cat, &body);
        let rf2 = crate::proto::parse_fields(&resp2);
        assert_eq!(crate::proto::field_varint(&rf2, 3), Some(1));
        assert!(st2.clue_deduced.contains(&101));
    }

    #[test]
    fn existing_case_behavior_preserved() {
        let cat = catalog(
            &[(1, Some(10))],
            vec![clue(101, 1)],
            vec![
                stage(10, 1, 2, &[], &[20], 0),
                stage(20, 1, 3, &[], &[], 0),
            ],
        );
        let mut st = CaseState::default();
        let frames = unlock_case(&mut st, &cat, 1).unwrap();
        assert!(st.unlocked_cases.contains(&1));
        assert_eq!(st.current_stage.get("1").copied(), Some(10));
        assert!(frames.iter().any(|(cmd, _)| *cmd == 10704));
        assert!(frames.iter().any(|(cmd, _)| *cmd == 10709));

        let frames = complete_task_stage(&mut st, &cat, 1, 10).unwrap();
        assert!(!frames.is_empty());
        assert!(st.finished_stages.contains(&10));
        assert_eq!(st.stages.get("1").copied(), Some(10));
        assert_eq!(st.current_stage.get("1").copied(), Some(20));
        assert!(stage_wait_satisfied(&st, &cat, 1, 10).unwrap());
        assert!(!stage_wait_satisfied(&st, &cat, 1, 20).unwrap());

        // Duplicate completion is an empty no-op.
        let dup = complete_task_stage(&mut st, &cat, 1, 10).unwrap();
        assert!(dup.is_empty());
        assert_eq!(st.finished_stages.iter().filter(|x| **x == 10).count(), 1);

        let mut gframes = Vec::new();
        grant_clues_atomic(&mut st, &cat, &[101], &mut gframes).unwrap();
        assert!(clue_owned(&st, 101));
        assert!(clues_owned_for_wait(&st, &cat, &[101], 0).unwrap());
        assert!(clues_owned_for_wait(&st, &cat, &[101], 2).is_err());

        let hframes = hide_case(&mut st, &cat, 1).unwrap();
        assert!(st.hidden_cases.contains(&1));
        assert_eq!(hframes.first().map(|(cmd, _)| *cmd), Some(10716));
    }

    fn clue_put_body_without_flags(cids: &[u32]) -> Vec<u8> {
        use crate::proto::{put_bytes_field, put_varint_field};
        let mut body = Vec::new();
        for cid in cids {
            let mut status = Vec::new();
            put_varint_field(&mut status, 1, *cid as u64);
            put_bytes_field(&mut body, 1, &status);
        }
        body
    }

    #[test]
    fn real_client_clue_put_without_on_slot_places_deduces_and_advances_stage() {
        let mut cl1 = clue(101, 1);
        cl1.node_ids = vec![1010];
        let mut cl2 = clue(102, 1);
        cl2.node_ids = vec![1020];
        let cat = catalog(
            &[(1, Some(20))],
            vec![cl1, cl2],
            vec![
                stage(20, 1, 1, &[101, 102], &[30], 0),
                stage(30, 1, 2, &[], &[], 0),
            ],
        );
        let mut st = unlocked(1);
        st.current_stage.insert("1".to_string(), 20);
        st.clue_owned.insert("101".to_string(), 111);
        st.clue_owned.insert("102".to_string(), 112);
        let mut frames = Vec::new();
        let (resp, changed) = clue_put_req_with_frames(
            &mut st,
            &cat,
            &clue_put_body_without_flags(&[101, 102]),
            &mut frames,
        );
        assert!(changed);
        assert_eq!(st.clue_on_slot.get("101").copied(), Some(1010));
        assert_eq!(st.clue_on_slot.get("102").copied(), Some(1020));
        assert!(st.clue_deduced.contains(&101));
        assert!(st.clue_deduced.contains(&102));
        assert!(st.finished_stages.contains(&20));
        assert_eq!(st.current_stage.get("1").copied(), Some(30));
        assert!(frames.iter().any(|(cmd, _)| *cmd == 10709));

        let rf = crate::proto::parse_fields(&resp);
        assert_eq!(crate::proto::field_varint(&rf, 1), None, "result 0 is omitted");
        assert_eq!(crate::proto::field_varint(&rf, 3), Some(1));
        assert_eq!(crate::proto::field_varint(&rf, 4), Some(20));
        let clue_frames: Vec<&[u8]> = rf
            .iter()
            .filter_map(|f| match f {
                crate::proto::Field::Bytes(2, b) => Some(&b[..]),
                _ => None,
            })
            .collect();
        assert_eq!(clue_frames.len(), 2);
        let cf = crate::proto::parse_fields(clue_frames[0]);
        assert_eq!(crate::proto::field_varint(&cf, 1), Some(101));
        assert_eq!(crate::proto::field_varint(&cf, 2), Some(1));
        assert_eq!(crate::proto::field_varint(&cf, 3), Some(1010));
        assert_eq!(crate::proto::field_varint(&cf, 5), Some(1));
    }

    #[test]
    fn multi_ending_clue_put_requires_deduce_request() {
        let mut cl = clue(101, 1);
        cl.node_ids = vec![1010];
        let mut cat = catalog(
            &[(1, Some(20))],
            vec![cl],
            vec![
                stage(20, 1, 1, &[101], &[30], 0),
                stage(30, 1, 2, &[], &[], 0),
            ],
        );
        cat.cases.get_mut(&1).unwrap().multi_ending = true;
        let mut st = unlocked(1);
        st.current_stage.insert("1".to_string(), 20);
        st.clue_owned.insert("101".to_string(), 111);
        let mut frames = Vec::new();
        let (_, changed) = clue_put_req_with_frames(
            &mut st,
            &cat,
            &clue_put_body_without_flags(&[101]),
            &mut frames,
        );
        assert!(changed);
        assert_eq!(st.clue_on_slot.get("101").copied(), Some(1010));
        assert!(!st.clue_deduced.contains(&101));
        assert!(!st.finished_stages.contains(&20));

        let mut db = Vec::new();
        crate::proto::put_varint_field(&mut db, 1, 101);
        let (_, changed) = clue_deduce_req_with_frames(&mut st, &cat, &db, &mut frames);
        assert!(changed);
        assert!(st.clue_deduced.contains(&101));
        assert!(st.finished_stages.contains(&20));
    }

    #[test]
    fn clue_put_rejects_unowned_or_unknown_atomically() {
        let mut cl = clue(101, 1);
        cl.node_ids = vec![1010];
        let cat = catalog(
            &[(1, Some(20))],
            vec![cl],
            vec![stage(20, 1, 1, &[101], &[], 0)],
        );
        let mut st = unlocked(1);
        st.current_stage.insert("1".to_string(), 20);
        let mut frames = Vec::new();
        let (resp, changed) = clue_put_req_with_frames(
            &mut st,
            &cat,
            &clue_put_body_without_flags(&[101, 999]),
            &mut frames,
        );
        assert!(!changed);
        assert!(st.clue_on_slot.is_empty());
        assert!(!st.clue_deduced.contains(&101));
        assert!(frames.is_empty());
        let rf = crate::proto::parse_fields(&resp);
        assert_eq!(crate::proto::field_varint(&rf, 1), Some(1));
    }
}

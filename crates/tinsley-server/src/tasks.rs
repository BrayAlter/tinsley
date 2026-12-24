//! Minimal server-side task engine for the QuestMain chain.
//!
//! The client's task system is server driven: `SC_Task_List` seeds the active
//! task and its current step, client side actions report completion through
//! `CS_Task_ActionUpdate`, and the server advances steps by pushing
//! `SC_Task_ProgressUpdate_Ntf` (NORMAL = next step, FINISH = task done,
//! NEW = a new task started). Server tracked actions (`server_target_type`
//! other than 0) are completed by the server, for example "arrive in map X".
//!
//! Tables come from `data/tasks.json`, extracted from the client's
//! `P_TasksList_QuestMain`, `P_TaskSteps_QuestMain` and `P_TaskActions_QuestMain`
//! sheets by `recon/extract_tasks.py`. They are game data and stay local.

use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

use crate::proto;

pub const CMD_CS_TASK_LIST: u32 = 10300;
pub const CMD_SC_TASK_LIST: u32 = 10301;
pub const CMD_SC_TASK_PROGRESS_NTF: u32 = 10302;
pub const CMD_CS_TASK_ACTION_UPDATE: u32 = 10303;
pub const CMD_SC_TASK_ACTION_UPDATE: u32 = 10304;

pub const UPDATE_NORMAL: u32 = 0;
pub const UPDATE_NEW: u32 = 1;
pub const UPDATE_FINISH: u32 = 2;
/// Rebuild/rollback update type (ETASK_ACTION_UPDATE_TYPE_FAIL). Lua only
/// accepts NORMAL for the immediate next step; backward abandonment rollback
/// must use FAIL so the client rebuilds the task at the rollback step.
pub const UPDATE_FAIL: u32 = 3;

/// First quest task of a fresh role.
pub const FIRST_TASK_ID: u32 = 10001;
pub const QUEST_MAIN: u32 = 1;

#[derive(Deserialize, Clone, Debug)]
pub struct TaskDef {
    pub task_type: u32,
    pub steps: Vec<String>,
    pub next: Vec<u32>,
    #[serde(default)]
    pub reward: u32,
    #[serde(default)]
    pub active: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct StepDef {
    pub task_id: u32,
    pub task_type: u32,
    pub actions: Vec<String>,
    #[serde(default)]
    pub fail_action: u64,
    #[serde(default)]
    pub rollback_step: u64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ActionDef {
    pub task_type: u32,
    pub step_id: String,
    pub necessary: bool,
    pub target_type: u32,
    pub server_target_type: u32,
    pub client_param1: String,
    pub client_param2: String,
    pub client_param3: String,
    pub client_param4: String,
    pub server_param1: String,
    pub server_param2: String,
    pub server_param3: String,
    pub map_id: u64,
}

#[derive(Deserialize, Debug)]
pub struct Tables {
    pub tasks: HashMap<String, TaskDef>,
    pub steps: HashMap<String, StepDef>,
    pub actions: HashMap<String, ActionDef>,
}

impl Tables {
    pub fn load(path: &Path) -> Option<Tables> {
        let data = std::fs::read(path).ok()?;
        serde_json::from_slice(&data).ok()
    }

    pub fn task(&self, id: u32) -> Option<&TaskDef> {
        self.tasks.get(&id.to_string())
    }

    pub fn step(&self, id: u64) -> Option<&StepDef> {
        self.steps.get(&id.to_string())
    }

    pub fn action(&self, id: u64) -> Option<&ActionDef> {
        self.actions.get(&id.to_string())
    }
}

/// Per connection task progress.
#[derive(Clone, Debug)]
pub struct TaskState {
    pub task_id: u32,
    pub task_type: u32,
    pub step_idx: usize,
    pub progress: HashMap<u64, u32>,
    pub finished: Vec<(u32, u32)>,
    /// Step ids finished since the gateway last drained them (achievement hooks).
    pub steps_passed: Vec<String>,
}

impl TaskState {
    pub fn start(tables: &Tables, task_id: u32) -> Option<TaskState> {
        let t = tables.task(task_id)?;
        Some(TaskState {
            task_id,
            task_type: t.task_type,
            step_idx: 0,
            progress: HashMap::new(),
            finished: Vec::new(),
            steps_passed: Vec::new(),
        })
    }

    pub fn step_id(&self, tables: &Tables) -> Option<u64> {
        let t = tables.task(self.task_id)?;
        let sid = t.steps.get(self.step_idx)?;
        sid.parse::<u64>().ok()
    }

    pub fn actions(&self, tables: &Tables) -> Vec<u64> {
        let sid = match self.step_id(tables) {
            Some(s) => s,
            None => return Vec::new(),
        };
        tables
            .step(sid)
            .map(|s| s.actions.iter().filter_map(|a| a.parse::<u64>().ok()).collect())
            .unwrap_or_default()
    }

    /// Encode `TaskData` for the current task / step.
    pub fn encode_task_data(&self, tables: &Tables) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, self.task_id as u64);
        proto::put_varint_field(&mut b, 2, self.task_type as u64);
        if let Some(sid) = self.step_id(tables) {
            let mut st = Vec::new();
            proto::put_varint_field(&mut st, 1, sid);
            for aid in self.actions(tables) {
                let mut act = Vec::new();
                proto::put_varint_field(&mut act, 1, aid);
                let p = *self.progress.get(&aid).unwrap_or(&0);
                if p > 0 {
                    proto::put_varint_field(&mut act, 2, p as u64);
                }
                proto::put_varint_field(&mut act, 3, 1);
                proto::put_bytes_field(&mut st, 2, &act);
            }
            proto::put_bytes_field(&mut b, 3, &st);
        }
        proto::put_varint_field(&mut b, 4, 1); // is_activated
        b
    }

    /// `PlayerTaskData` wrapper used by `SC_Fin_Enter_Map` (10016) field 9:
    /// repeated TaskData processing_tasks = 2 plus finished_tasks = 3.
    pub fn encode_player_task_data(&self, tables: &Tables) -> Vec<u8> {
        let mut pd = Vec::new();
        proto::put_bytes_field(&mut pd, 2, &self.encode_task_data(tables));
        for (tid, ttype) in &self.finished {
            let mut f = Vec::new();
            proto::put_varint_field(&mut f, 1, *tid as u64);
            proto::put_varint_field(&mut f, 2, *ttype as u64);
            proto::put_bytes_field(&mut pd, 3, &f);
        }
        pd
    }

    /// SC_Task_List (10301) body: result 0, task_data with processing and finished tasks.
    pub fn encode_task_list(&self, tables: &Tables) -> Vec<u8> {
        let pd = self.encode_player_task_data(tables);
        let mut b = Vec::new();
        proto::put_bytes_field(&mut b, 4, &pd);
        b
    }
}

/// SC_Task_ActionUpdate (10304): result 0, echo the action progress.
pub fn sc_task_action_update(action_id: u64, task_type: u32, progress: u32, max_progress: u32) -> Vec<u8> {
    sc_task_action_update_result(0, action_id, task_type, progress, max_progress)
}

pub fn sc_task_action_update_result(result: u32, action_id: u64, task_type: u32, progress: u32, max_progress: u32) -> Vec<u8> {
    let mut b = Vec::new();
    if result != 0 {
        proto::put_varint_field(&mut b, 1, result as u64);
    }
    proto::put_varint_field(&mut b, 2, action_id);
    proto::put_varint_field(&mut b, 3, task_type as u64);
    proto::put_varint_field(&mut b, 4, progress as u64);
    // Official recordings never send max_progress (field 5) on 10304; the client
    // falls back to 1 (s_Common_TS_TaskInfoSystem.lua: max_progress or 1).
    let _ = max_progress;
    b
}

/// SC_Task_ProgressUpdate_Ntf (10302).
pub fn sc_task_progress_ntf(task_data: &[u8], update_type: u32) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_bytes_field(&mut b, 1, task_data);
    if update_type != 0 {
        proto::put_varint_field(&mut b, 2, update_type as u64);
    }
    b
}

pub struct TaskEngine {
    pub tables: Tables,
}

impl TaskEngine {
    pub fn load(data_dir: &Path) -> Option<TaskEngine> {
        let tables = Tables::load(&data_dir.join("tasks.json"))?;
        Some(TaskEngine { tables })
    }

    /// Step completion rule:
    /// - a step that has necessary actions is done once every necessary action
    ///   is complete (optional actions are ignored);
    /// - a step with no necessary actions at all (e.g. the scenario node
    ///   listeners of step 1000116) waits until every one of its actions
    ///   reports completion, otherwise the gameplay scenario would be skipped.
    fn step_done(&self, st: &TaskState) -> bool {
        let acts = st.actions(&self.tables);
        if acts.is_empty() {
            return true;
        }
        let has_necessary = acts
            .iter()
            .any(|&aid| self.tables.action(aid).map(|a| a.necessary).unwrap_or(true));
        for aid in acts {
            let needed = self.tables.action(aid).map(|a| a.necessary).unwrap_or(true);
            if *st.progress.get(&aid).unwrap_or(&0) >= 1 {
                continue;
            }
            if !has_necessary || needed {
                return false;
            }
        }
        true
    }

    /// Move to the next step or task. Returns the notification bodies to push
    /// (each is an SC_Task_ProgressUpdate_Ntf payload).
    ///
    /// Steps whose actions are all optional (`necessary == false`, e.g. the
    /// scenario-node listeners) are done the moment they start, so they are
    /// walked through in the same pass. One notification per step is pushed
    /// because the client only accepts the immediate next step in its list.
    fn advance(&self, st: &mut TaskState) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for _ in 0..64 {
            let steps = match self.tables.task(st.task_id) {
                Some(t) => t.steps.clone(),
                None => return out,
            };
            if st.step_idx + 1 < steps.len() {
                if let Some(sid) = steps.get(st.step_idx) {
                    st.steps_passed.push(sid.clone());
                }
                st.step_idx += 1;
                st.progress.clear();
                out.push(sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL));
                if self.step_done(st) {
                    continue;
                }
                return out;
            }
            // Task finished.
            if let Some(sid) = steps.get(st.step_idx) {
                st.steps_passed.push(sid.clone());
            }
            st.finished.push((st.task_id, st.task_type));
            let done_data = st.encode_task_data(&self.tables);
            out.push(sc_task_progress_ntf(&done_data, UPDATE_FINISH));
            let next = self
                .tables
                .task(st.task_id)
                .map(|t| t.next.clone())
                .unwrap_or_default();
            let mut next_started = false;
            for nid in next {
                if let Some(def) = self.tables.task(nid) {
                    if def.task_type != QUEST_MAIN || def.steps.is_empty() {
                        continue;
                    }
                    st.task_id = nid;
                    st.task_type = def.task_type;
                    st.step_idx = 0;
                    st.progress.clear();
                    out.push(sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NEW));
                    next_started = true;
                    break;
                }
            }
            if !next_started {
                break;
            }
            if self.step_done(st) {
                continue;
            }
            return out;
        }
        out
    }

    pub fn action_step_index_pub(&self, st: &TaskState, action_id: u64) -> Option<usize> {
        self.action_step_index(st, action_id)
    }

    /// Step index of the step an action belongs to inside the current task.
    fn action_step_index(&self, st: &TaskState, action_id: u64) -> Option<usize> {
        let def = self.tables.action(action_id)?;
        let task = self.tables.task(st.task_id)?;
        task.steps.iter().position(|s| *s == def.step_id)
    }

    /// If the client reports an action that belongs to a later step of the
    /// current task, the client has already moved on: jump to that step and
    /// return the progress notification for it.
    fn jump_to_action_step(&self, st: &mut TaskState, action_id: u64) -> Option<Vec<u8>> {
        let idx = self.action_step_index(st, action_id)?;
        if idx > st.step_idx {
            if let Some(t) = self.tables.task(st.task_id) {
                for sid in t.steps.iter().take(idx).skip(st.step_idx) {
                    st.steps_passed.push(sid.clone());
                }
            }
            st.step_idx = idx;
            st.progress.clear();
            return Some(sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL));
        }
        None
    }

    /// Battle-report steps (target_type 1001, "defeat the enemy") can only be
    /// completed by a battle that an earlier StartBattle step (target_type
    /// 1014) starts. After a relogin the battle is not running, so rewind to
    /// that StartBattle step so the client replays the fight instead of
    /// waiting forever on the report step.
    pub fn rewind_to_battle_step(&self, st: &mut TaskState) -> bool {
        let Some(task) = self.tables.task(st.task_id) else {
            return false;
        };
        let acts = st.actions(&self.tables);
        let is_type = |aid: u64, t: u32| {
            self.tables.action(aid).map(|a| a.target_type == t).unwrap_or(false)
        };
        let needs_report = acts.iter().any(|&aid| is_type(aid, 1001));
        if !needs_report {
            return false;
        }
        if acts
            .iter()
            .any(|&aid| is_type(aid, 1001) && *st.progress.get(&aid).unwrap_or(&0) >= 1)
        {
            return false;
        }
        for (i, sid) in task.steps.iter().enumerate().take(st.step_idx).rev() {
            let Ok(step_id) = sid.parse::<u64>() else { continue };
            let Some(step) = self.tables.step(step_id) else { continue };
            let starts_battle = step
                .actions
                .iter()
                .filter_map(|a| a.parse::<u64>().ok())
                .any(|aid| is_type(aid, 1014));
            if starts_battle {
                st.step_idx = i;
                st.progress.clear();
                return true;
            }
        }
        false
    }

    /// If the current step only waits on a server task (e.g. a map task that
    /// is not running because the player left the instance or relogged),
    /// rewind to the most recent earlier step that entered that map so the
    /// client shows the entry objective again. Progress already finished is
    /// kept; only the active step pointer moves back.
    pub fn rewind_to_map_wait_step(&self, st: &mut TaskState) -> bool {
        let Some(task) = self.tables.task(st.task_id) else { return false };
        let acts = st.actions(&self.tables);
        let waits_only = !acts.is_empty()
            && acts.iter().all(|&aid| {
                self.tables
                    .action(aid)
                    .map(|a| a.server_target_type == 20)
                    .unwrap_or(false)
            });
        if !waits_only {
            return false;
        }
        for (i, sid) in task.steps.iter().enumerate().take(st.step_idx).rev() {
            let Ok(step_id) = sid.parse::<u64>() else { continue };
            let Some(step) = self.tables.step(step_id) else { continue };
            let enters_map = step
                .actions
                .iter()
                .filter_map(|a| a.parse::<u64>().ok())
                .any(|aid| {
                    self.tables
                        .action(aid)
                        .map(|a| a.server_target_type == 46)
                        .unwrap_or(false)
                });
            if enters_map {
                st.step_idx = i;
                st.progress.clear();
                return true;
            }
        }
        false
    }

    /// Table-driven abandonment rollback. When the current step has both
    /// fail_action and rollback_step (P_TaskSteps_QuestMain fields 8 and 10),
    /// move the task back to rollback_step and return the 10302 NORMAL
    /// notification. Used when the player leaves an instance before finishing
    /// the investigation: 11002009 rolls back to 11002006, and 91001002..08
    /// roll back to 91001001 so the objectives stay playable on re-entry.
    pub fn rollback_on_abandon(&self, st: &mut TaskState) -> Option<Vec<u8>> {
        let sid = st.step_id(&self.tables)?;
        let step = self.tables.step(sid)?;
        if step.fail_action == 0 || step.rollback_step == 0 {
            return None;
        }
        let task = self.tables.task(st.task_id)?;
        let target = step.rollback_step.to_string();
        let idx = task.steps.iter().position(|s| *s == target)?;
        if idx == st.step_idx {
            return None;
        }
        st.step_idx = idx;
        st.progress.clear();
        Some(sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_FAIL))
    }

    /// Re-sync a saved task state: when the saved progress contains actions of
    /// steps later than the saved step (the client kept playing while the
    /// server step lagged behind), move the step to the latest one reported.
    pub fn normalize_loaded(&self, st: &mut TaskState) -> bool {
        let mut best = st.step_idx;
        for &aid in st.progress.keys() {
            if let Some(idx) = self.action_step_index(st, aid) {
                if idx > best {
                    best = idx;
                }
            }
        }
        if best > st.step_idx {
            st.step_idx = best;
            st.progress.clear();
            true
        } else {
            false
        }
    }

    /// Handle CS_Task_ActionUpdate (10303). Returns the frames to send back:
    /// the SC_Task_ActionUpdate echo and any step/task notifications.
    pub fn on_action_update(&self, st: &mut TaskState, action_id: u64, task_type: u32, progress: u32) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        if task_type != st.task_type {
            return out;
        }
        let max = 1u32;
        let p = progress.min(max);
        if p > *st.progress.get(&action_id).unwrap_or(&0) {
            st.progress.insert(action_id, p);
        }
        if let Some(ntf) = self.jump_to_action_step(st, action_id) {
            out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
        }
        out.push((CMD_SC_TASK_ACTION_UPDATE, sc_task_action_update(action_id, task_type, p, max)));
        if self.step_done(st) {
            for ntf in self.advance(st) {
                out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
            }
        }
        out
    }

    /// Called when the client reports entering a map (CS_Enter_Map / CS_Fin_Enter_Map).
    /// Completes server tracked "arrive map" actions whose server_param1 matches.
    pub fn on_enter_map(&self, st: &mut TaskState, map_id: u64) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        let mid = map_id.to_string();
        for aid in st.actions(&self.tables) {
            let def = match self.tables.action(aid) {
                Some(d) => d,
                None => continue,
            };
            if def.server_target_type == 0 {
                continue;
            }
            if def.server_param1 != mid {
                continue;
            }
            if *st.progress.get(&aid).unwrap_or(&0) >= 1 {
                continue;
            }
            st.progress.insert(aid, 1);
            out.push((CMD_SC_TASK_ACTION_UPDATE, sc_task_action_update(aid, st.task_type, 1, 1)));
        }
        if !out.is_empty() && self.step_done(st) {
            for ntf in self.advance(st) {
                out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
            }
        }
        out
    }

    /// Server map-entry advancement for a persistent side task. Official
    /// 1797940676 #590-591 sends 10302 for the completing map-entry step (with
    /// action progress 1) and then 10302 for the next step (91001002, whose
    /// action target_type 11 / client_param1 20027 starts the investigation
    /// scenario). It does not send 10304 for this server-only action.
    pub fn on_enter_map_side(&self, st: &mut TaskState, map_id: u64) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        let mid = map_id.to_string();
        for aid in st.actions(&self.tables) {
            let Some(def) = self.tables.action(aid) else { continue };
            // Only the server-tracked arrive-map action belongs to map entry;
            // exit-instance (44) and return/map-open (46) actions are closed
            // by on_exit_instance_map or reported by the client.
            if def.server_target_type != 4 || def.server_param1 != mid {
                continue;
            }
            if *st.progress.get(&aid).unwrap_or(&0) >= 1 {
                continue;
            }
            st.progress.insert(aid, 1);
            out.push((
                CMD_SC_TASK_PROGRESS_NTF,
                sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL),
            ));
        }
        if !out.is_empty() && self.step_done(st) {
            for ntf in self.advance(st) {
                out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
            }
        }
        out
    }

    /// Completes the current step's server-target "exit instance / return to
    /// main world" actions when the player leaves an instance. The client's
    /// Leave menu sends a raw CS_Enter_Map back to the host world without a
    /// matching 10303 action report, so the server has to close these actions
    /// itself or the map task (and any main quest waiting on it) stays stuck.
    pub fn on_exit_instance_map(&self, st: &mut TaskState) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        for _ in 0..8 {
            let mut did = false;
            for aid in st.actions(&self.tables) {
                let def = match self.tables.action(aid) {
                    Some(d) => d,
                    None => continue,
                };
                if def.server_target_type != 44 && def.server_target_type != 46 {
                    continue;
                }
                if *st.progress.get(&aid).unwrap_or(&0) >= 1 {
                    continue;
                }
                st.progress.insert(aid, 1);
                out.push((CMD_SC_TASK_ACTION_UPDATE, sc_task_action_update(aid, st.task_type, 1, 1)));
                did = true;
            }
            if !did {
                break;
            }
            if self.step_done(st) {
                for ntf in self.advance(st) {
                    out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
                }
            } else {
                break;
            }
        }
        out
    }

    /// Completes a main/current-task action whose server_target_type 20 waits
    /// for another task (typically a map task) to finish. server_param1 is the
    /// finished task id and server_param2 the needed progress.
    pub fn on_server_task_finished(&self, st: &mut TaskState, finished_tid: u32) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        let tid_str = finished_tid.to_string();
        for aid in st.actions(&self.tables) {
            let def = match self.tables.action(aid) {
                Some(d) => d,
                None => continue,
            };
            if def.server_target_type != 20 {
                continue;
            }
            if def.server_param1.trim() != tid_str {
                continue;
            }
            let need = def.server_param2.trim().parse::<u32>().unwrap_or(1).max(1);
            if *st.progress.get(&aid).unwrap_or(&0) >= need {
                continue;
            }
            st.progress.insert(aid, need);
            out.push((CMD_SC_TASK_ACTION_UPDATE, sc_task_action_update(aid, st.task_type, need, need)));
        }
        if !out.is_empty() && self.step_done(st) {
            for ntf in self.advance(st) {
                out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewind_battle_report_step() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, FIRST_TASK_ID).expect("task 10001");
        st.step_idx = 66; // 1000186 "defeat the enemy"
        st.progress.clear();
        let ok = engine.rewind_to_battle_step(&mut st);
        assert!(ok, "should rewind");
        assert_eq!(st.step_idx, 63);
    }
    #[test]
    fn map_task_91001_side_enter_emits_official_step_sequence() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 91_001).expect("task 91001");
        let frames = engine.on_enter_map_side(&mut st, 212_001_001_001);
        assert_eq!(frames.len(), 2, "side map enter emits two 10302 frames");
        assert!(frames.iter().all(|(c, _)| *c == CMD_SC_TASK_PROGRESS_NTF));
        let first = proto::parse_fields(&frames[0].1);
        assert_eq!(proto::field_varint(&first, 2).unwrap_or(0), u64::from(UPDATE_NORMAL));
        assert_eq!(st.step_idx, 1);
        assert_eq!(st.step_id(&engine.tables), Some(91001002));
    }

    #[test]
    fn map_task_91001_auto_completes_map_enter_step() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 91_001).expect("task 91001");
        let frames = engine.on_enter_map(&mut st, 212_001_001_001);
        assert!(frames.iter().any(|(c, _)| *c == CMD_SC_TASK_ACTION_UPDATE));
        assert!(frames.iter().any(|(c, _)| *c == CMD_SC_TASK_PROGRESS_NTF));
        assert!(st.finished.is_empty());
        assert_eq!(st.step_idx, 1);
    }

    #[test]
    fn exit_instance_before_investigation_does_not_skip_objectives() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 91_001).expect("task 91001");
        let _ = engine.on_enter_map(&mut st, 212_001_001_001);
        assert_eq!(st.step_idx, 1, "map enter only completes step 91001001");
        let frames = engine.on_exit_instance_map(&mut st);
        assert!(frames.is_empty(), "early exit must not close later exit/return steps");
        assert!(st.finished.is_empty());
        assert_eq!(st.step_idx, 1, "investigation objectives 91001002..08 remain");
    }

    #[test]
    fn exit_instance_closes_exit_and_return_steps_and_finishes_map_task() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 91_001).expect("task 91001");
        st.step_idx = 9; // 91001009 (exit instance)
        let frames = engine.on_exit_instance_map(&mut st);
        assert!(frames.iter().any(|(c, _)| *c == CMD_SC_TASK_ACTION_UPDATE));
        assert!(st.finished.iter().any(|(t, _)| *t == 91_001));
    }

    #[test]
    fn main_task_11002_advances_when_map_task_91001_finishes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        st.step_idx = 8; // 11002009 waits for task 91001
        let frames = engine.on_server_task_finished(&mut st, 91_001);
        assert!(frames.iter().any(|(c, _)| *c == CMD_SC_TASK_ACTION_UPDATE));
        assert_eq!(st.step_idx, 9);
        assert_eq!(st.step_id(&engine.tables), Some(11002027));
    }

    #[test]
    fn rollback_on_abandon_is_table_driven_to_11002006() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        st.step_idx = 8; // 11002009 fail_action=1100200950 rollback=11002006
        let ntf = engine.rollback_on_abandon(&mut st).expect("rollback");
        assert!(!ntf.is_empty());
        let f = proto::parse_fields(&ntf);
        assert_eq!(proto::field_varint(&f, 2), Some(u64::from(UPDATE_FAIL)));
        assert_eq!(st.step_id(&engine.tables), Some(11002006));
        let mut side = TaskState::start(&engine.tables, 91_001).expect("task 91001");
        side.step_idx = 2; // 91001002 rollback=91001001
        let side_ntf = engine.rollback_on_abandon(&mut side).expect("side rollback");
        let sf = proto::parse_fields(&side_ntf);
        assert_eq!(proto::field_varint(&sf, 2), Some(u64::from(UPDATE_FAIL)));
        assert_eq!(side.step_id(&engine.tables), Some(91001001));
    }

    #[test]
    fn map_wait_step_rewinds_to_previous_map_entry_step() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        st.step_idx = 8; // 11002009 waits for 91001, no map action of its own
        assert!(engine.rewind_to_map_wait_step(&mut st));
        assert_eq!(st.step_id(&engine.tables), Some(11002008));
    }

}

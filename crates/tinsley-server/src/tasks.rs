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
        // All-optional server-wait 36 actions are alternatives: official
        // recording advanced 70113006 -> 70113 FINISH when only 7011300601
        // reported complete while 7011300600/7011300602 stayed pending.
        if !has_necessary
            && acts.iter().any(|&aid| {
                self.tables
                    .action(aid)
                    .map(|a| a.server_target_type == 36)
                    .unwrap_or(false)
            })
        {
            return acts.iter().any(|aid| *st.progress.get(aid).unwrap_or(&0) >= 1);
        }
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

    /// Server-tracked exit-instance actions (server_target_type 44) are
    /// auto-progressed when their step becomes current. Official 1797940676
    /// #747-748 sends step 91001009 with action 9100100900 progress 1 and
    /// immediately advances to step 91001010; without this the final exit
    /// objective remains unfinished and exit-menu bypasses it.
    fn auto_complete_step_entry(&self, st: &mut TaskState) -> bool {
        let mut changed = false;
        for aid in st.actions(&self.tables) {
            let Some(def) = self.tables.action(aid) else { continue };
            if def.server_target_type == 44 && *st.progress.get(&aid).unwrap_or(&0) < 1 {
                st.progress.insert(aid, 1);
                changed = true;
            }
        }
        changed
    }

    /// Move to the next step or task. Returns the notification bodies to push
    /// (each is an SC_Task_ProgressUpdate_Ntf payload).
    ///
    /// Steps whose actions are all optional (`necessary == false`, e.g. the
    /// scenario-node listeners) are done the moment they start, so they are
    /// walked through in the same pass. One notification per step is pushed
    /// because the client only accepts the immediate next step in its list.
    ///
    /// `start_next` controls ownership of the main-quest successor NEW frame.
    /// A main task cursor owns promoting its next QUEST_MAIN task here; a
    /// persisted side/parallel cursor must only emit its own step/NEW/FINISH
    /// frames because the gateway owns side-successor creation through
    /// `start_parallel_successors`. Starting a successor on the throwaway side
    /// cursor produced duplicate NEW 11004 frames when 99988 finished.
    fn advance_mode(&self, st: &mut TaskState, start_next: bool) -> Vec<Vec<u8>> {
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
                self.auto_complete_step_entry(st);
                out.push(sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL));
                if self.step_done(st) {
                    continue;
                }
                return out;
            }
            // Task finished. A late server-wait report may revisit a terminal
            // task (e.g. a type20 wait needs progress 2 after an earlier sweep
            // finished the step at progress 1). Never emit a second FINISH or
            // append another finished record for the same task.
            if st.finished.iter().any(|(t, _)| *t == st.task_id) {
                break;
            }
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
            if start_next {
                for nid in next {
                    if let Some(def) = self.tables.task(nid) {
                        if def.task_type != QUEST_MAIN || def.steps.is_empty() {
                            continue;
                        }
                        st.task_id = nid;
                        st.task_type = def.task_type;
                        st.step_idx = 0;
                        st.progress.clear();
                        self.auto_complete_step_entry(st);
                        out.push(sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NEW));
                        next_started = true;
                        break;
                    }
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

    fn advance(&self, st: &mut TaskState) -> Vec<Vec<u8>> {
        self.advance_mode(st, true)
    }

    fn advance_side(&self, st: &mut TaskState) -> Vec<Vec<u8>> {
        self.advance_mode(st, false)
    }

    /// True when the task's authored steps reference this map either as a
    /// direct action map_id or as an instance enter/exit/return parameter.
    pub fn task_concerns_map(&self, task_id: u32, map_id: u64) -> bool {
        let Some(task) = self.tables.task(task_id) else {
            return false;
        };
        for sid_s in &task.steps {
            let sid = sid_s.trim().parse::<u64>().unwrap_or(0);
            let Some(sdef) = self.tables.step(sid) else { continue };
            for aid_s in &sdef.actions {
                let aid = aid_s.trim().parse::<u64>().unwrap_or(0);
                let Some(ad) = self.tables.action(aid) else { continue };
                if u64::from(ad.map_id) == map_id {
                    return true;
                }
                for p in [&ad.server_param1, &ad.client_param1, &ad.server_param2, &ad.client_param2] {
                    if p.trim().parse::<u64>().ok() == Some(map_id) {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn step_wait_tasks(&self, st: &TaskState) -> Vec<u32> {
        st.actions(&self.tables)
            .iter()
            .filter_map(|aid| {
                let def = self.tables.action(*aid)?;
                if def.server_target_type == 20 {
                    def.server_param1.parse::<u32>().ok()
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn action_step_index_pub(&self, st: &TaskState, action_id: u64) -> Option<usize> {
        self.action_step_index(st, action_id)
    }

    /// A forward client report may skip authored steps only when none of the
    /// skipped steps carries a necessary server-tracked action barrier. This
    /// preserves client pipelining across empty/client-only steps (for example
    /// step 11002032 -> 11002033) without silently bypassing rewards, clocks,
    /// subquest starts or interaction handlers.
    pub fn can_jump_to_action_step(&self, st: &TaskState, action_id: u64) -> bool {
        let Some(idx) = self.action_step_index(st, action_id) else {
            return false;
        };
        if idx <= st.step_idx {
            return true;
        }
        let Some(task) = self.tables.task(st.task_id) else {
            return false;
        };
        for pos in st.step_idx..idx {
            let Some(sid_s) = task.steps.get(pos) else {
                return false;
            };
            let sid = sid_s.trim().parse::<u64>().unwrap_or(0);
            if let Some(sdef) = self.tables.step(sid) {
                for aid_s in &sdef.actions {
                    let aid = aid_s.trim().parse::<u64>().unwrap_or(0);
                    if let Some(adef) = self.tables.action(aid) {
                        if adef.necessary && adef.server_target_type != 0 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Step index of the step an action belongs to inside the current task.
    /// Prefer the authored step action list over Action.step_id metadata:
    /// some rows (e.g. 111321010200, 112237010200) have stale step_id while
    /// being listed in the next step, which made the final report look late
    /// and left the task unfinished.
    fn action_step_index(&self, st: &TaskState, action_id: u64) -> Option<usize> {
        let def = self.tables.action(action_id)?;
        let task = self.tables.task(st.task_id)?;
        if let Some(idx) = task.steps.iter().position(|s| {
            s.trim()
                .parse::<u64>()
                .ok()
                .and_then(|sid| self.tables.step(sid))
                .map(|sd| {
                    sd.actions
                        .iter()
                        .any(|a| a.trim().parse::<u64>().ok() == Some(action_id))
                })
                .unwrap_or(false)
        }) {
            return Some(idx);
        }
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
        self.on_action_update_mode(st, action_id, task_type, progress, true)
    }

    /// Side/parallel cursor variant: same progress/step/FINISH semantics, but
    /// the throwaway cursor never starts a main successor. Gateway
    /// `start_parallel_successors` is the single owner of side successors.
    pub fn on_action_update_side(&self, st: &mut TaskState, action_id: u64, task_type: u32, progress: u32) -> Vec<(u32, Vec<u8>)> {
        self.on_action_update_mode(st, action_id, task_type, progress, false)
    }

    /// Complete a server-tracked wait action satisfied from persisted state.
    /// Official server-side completions emit only 10302 progress updates and
    /// never a 10304 echo (there was no client 10303 report).
    pub fn on_server_wait(&self, st: &mut TaskState, action_id: u64) -> Vec<(u32, Vec<u8>)> {
        self.on_server_wait_mode(st, action_id, true)
    }

    /// Side cursor variant of `on_server_wait`: side tasks never start the
    /// main successor here; gateway `start_parallel_successors` owns that.
    pub fn on_server_wait_side(&self, st: &mut TaskState, action_id: u64) -> Vec<(u32, Vec<u8>)> {
        self.on_server_wait_mode(st, action_id, false)
    }

    fn on_server_wait_mode(
        &self,
        st: &mut TaskState,
        action_id: u64,
        start_next: bool,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        if *st.progress.get(&action_id).unwrap_or(&0) >= 1 {
            return out;
        }
        st.progress.insert(action_id, 1);
        out.push((
            CMD_SC_TASK_PROGRESS_NTF,
            sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL),
        ));
        if self.step_done(st) {
            for ntf in self.advance_mode(st, start_next) {
                out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
            }
        }
        out
    }

    fn on_action_update_mode(
        &self,
        st: &mut TaskState,
        action_id: u64,
        task_type: u32,
        progress: u32,
        start_next: bool,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        if task_type != st.task_type {
            return out;
        }
        let max = 1u32;
        let p = progress.min(max);
        // Resolve a forward jump first: jump_to_action_step clears progress,
        // so the action reported in this same packet must be recorded after
        // the jump or a client that is one step ahead stalls forever.
        if let Some(ntf) = self.jump_to_action_step(st, action_id) {
            out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
        }
        if p > *st.progress.get(&action_id).unwrap_or(&0) {
            st.progress.insert(action_id, p);
        }
        out.push((CMD_SC_TASK_ACTION_UPDATE, sc_task_action_update(action_id, task_type, p, max)));
        if self.step_done(st) {
            for ntf in self.advance_mode(st, start_next) {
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
            for ntf in self.advance_side(st) {
                out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
            }
        }
        out
    }

    /// World-time-dependent server actions (server_target_type 26) complete
    /// when the current world time reaches server_param1 (minutes). Official
    /// 1797940676 #1260-1262: setting time 1140 for step 11002034 sends 20013
    /// and immediately two 10302 frames: the current step with action
    /// 1100203400 progress 1, then the next step 11002028.
    /// Crossing-aware time wait: completes a type-26 action when the forward
    /// modular interval from prev to new contains its target minute.
    pub fn on_world_time_advance(
        &self,
        st: &mut TaskState,
        prev: u32,
        new: u32,
    ) -> Vec<(u32, Vec<u8>)> {
        self.on_world_time_advance_mode(st, prev, new, true)
    }

    pub fn on_world_time_advance_side(
        &self,
        st: &mut TaskState,
        prev: u32,
        new: u32,
    ) -> Vec<(u32, Vec<u8>)> {
        self.on_world_time_advance_mode(st, prev, new, false)
    }

    fn on_world_time_advance_mode(
        &self,
        st: &mut TaskState,
        prev: u32,
        new: u32,
        start_next: bool,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        let prev = prev % 1440;
        let new = new % 1440;
        let span = (new + 1440 - prev) % 1440;
        let mut changed = false;
        for aid in st.actions(&self.tables) {
            let Some(def) = self.tables.action(aid) else { continue };
            if def.server_target_type != 26 {
                continue;
            }
            let raw = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            if raw == 0 {
                continue;
            }
            let target = raw % 1440;
            let dist = (target + 1440 - prev) % 1440;
            let hit = if span == 0 { target == new } else { dist <= span };
            if !hit {
                continue;
            }
            if *st.progress.get(&aid).unwrap_or(&0) >= 1 {
                continue;
            }
            st.progress.insert(aid, 1);
            changed = true;
        }
        if changed {
            out.push((
                CMD_SC_TASK_PROGRESS_NTF,
                sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL),
            ));
            if self.step_done(st) {
                for ntf in self.advance_mode(st, start_next) {
                    out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
                }
            }
        }
        out
    }

    pub fn on_world_time_set(&self, st: &mut TaskState, world_time: u32) -> Vec<(u32, Vec<u8>)> {
        self.on_world_time_set_mode(st, world_time, true)
    }

    pub fn on_world_time_set_side(&self, st: &mut TaskState, world_time: u32) -> Vec<(u32, Vec<u8>)> {
        self.on_world_time_set_mode(st, world_time, false)
    }

    fn on_world_time_set_mode(
        &self,
        st: &mut TaskState,
        world_time: u32,
        start_next: bool,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        let mut changed = false;
        for aid in st.actions(&self.tables) {
            let Some(def) = self.tables.action(aid) else { continue };
            if def.server_target_type != 26 {
                continue;
            }
            let target = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            if target == 0 || target != world_time {
                continue;
            }
            if *st.progress.get(&aid).unwrap_or(&0) >= 1 {
                continue;
            }
            st.progress.insert(aid, 1);
            changed = true;
        }
        if changed {
            out.push((
                CMD_SC_TASK_PROGRESS_NTF,
                sc_task_progress_ntf(&st.encode_task_data(&self.tables), UPDATE_NORMAL),
            ));
            if self.step_done(st) {
                for ntf in self.advance_mode(st, start_next) {
                    out.push((CMD_SC_TASK_PROGRESS_NTF, ntf));
                }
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
        self.on_exit_instance_map_mode(st, true)
    }

    pub fn on_exit_instance_map_side(&self, st: &mut TaskState) -> Vec<(u32, Vec<u8>)> {
        self.on_exit_instance_map_mode(st, false)
    }

    fn on_exit_instance_map_mode(
        &self,
        st: &mut TaskState,
        start_next: bool,
    ) -> Vec<(u32, Vec<u8>)> {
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
                for ntf in self.advance_mode(st, start_next) {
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
    fn action_step_index_prefers_step_action_list_over_stale_metadata() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11132101).expect("task 11132101");
        let idx = engine.action_step_index_pub(&st, 111321010200).expect("action index");
        let task = engine.tables.task(11132101).expect("task");
        assert_eq!(task.steps[idx], "1113210102");
        st.step_idx = idx;
        st.progress.clear();
        let frames = engine.on_action_update(&mut st, 111321010200, 2, 1);
        assert!(st.finished.iter().any(|(t, _)| *t == 11132101), "task must finish");
        assert!(frames.iter().any(|(c, _)| *c == CMD_SC_TASK_PROGRESS_NTF), "finish ntf missing");
    }

    #[test]
    fn jump_action_update_keeps_progress_and_advances() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        // Pretend the server is on the previous EmptyActionFast step while the
        // client reports action 1100203300 of step 11002033.
        let steps = &engine.tables.task(11_002).unwrap().steps;
        let idx33 = steps.iter().position(|s| s == "11002033").unwrap();
        st.step_idx = idx33 - 1;
        st.progress.clear();
        let frames = engine.on_action_update(&mut st, 1_100_203_300, 1, 1);
        assert!(frames.iter().any(|(c, _)| *c == CMD_SC_TASK_ACTION_UPDATE));
        assert_eq!(st.step_id(&engine.tables), Some(11002034));
        assert!(frames
            .iter()
            .any(|(c, b)| *c == CMD_SC_TASK_PROGRESS_NTF
                && proto::parse_fields(b)
                    .iter()
                    .any(|f| matches!(f, proto::Field::Bytes(1, td)
                        if proto::parse_fields(td).iter().any(|x| matches!(x, proto::Field::Bytes(3, stb)
                            if proto::parse_fields(stb).iter().any(|y| matches!(y, proto::Field::Varint(1, 11002034)))))))));
    }

    #[test]
    fn forward_jump_blocked_by_server_barrier() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        let steps = &engine.tables.task(11_002).unwrap().steps;
        let idx18 = steps.iter().position(|s| s == "11002018").unwrap();
        st.step_idx = idx18 - 1;
        st.progress.clear();
        // Crossing step 11002018 (necessary server reward) to its next step
        // must be rejected as a forward jump.
        assert!(!engine.can_jump_to_action_step(&st, 1_100_201_900));
        // A client-only skipped step remains jumpable.
        assert!(engine.can_jump_to_action_step(&st, 1_100_201_800));
    }

    #[test]
    fn mind_palace_map_events_are_task_scoped() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        assert!(engine.task_concerns_map(91_001, 212_001_001_001));
        assert!(engine.task_concerns_map(11_002, 212_001_001_001));
        assert!(!engine.task_concerns_map(910_010, 212_001_001_001));
        assert!(!engine.task_concerns_map(11_003, 212_001_001_001));
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        let steps = &engine.tables.task(11_002).unwrap().steps;
        st.step_idx = steps.iter().position(|s| s == "11002009").unwrap();
        st.progress.clear();
        assert_eq!(engine.step_wait_tasks(&st), vec![91_001]);
    }

    #[test]
    fn map_task_exit_step_auto_progresses_to_return_step() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 91_001).expect("task 91001");
        st.step_idx = 8; // 91001008: last investigation action 9100100800
        st.progress.clear();
        let frames = engine.on_action_update(&mut st, 910_010_080_0, 1, 1);
        let nf: Vec<Vec<u8>> = frames
            .iter()
            .filter(|(c, _)| *c == CMD_SC_TASK_PROGRESS_NTF)
            .map(|(_, b)| b.clone())
            .collect();
        assert!(nf.len() >= 2, "exit step and return step notifications");
        let step_of = |b: &[u8]| -> Option<u64> {
            let f = proto::parse_fields(b);
            let td = proto::field_bytes(&f, 1)?;
            let tdf = proto::parse_fields(td);
            let stb = proto::field_bytes(&tdf, 3)?;
            let stf = proto::parse_fields(stb);
            proto::field_varint(&stf, 1)
        };
        assert_eq!(step_of(&nf[0]), Some(91001009));
        assert_eq!(step_of(&nf[1]), Some(91001010));
        assert_eq!(st.step_id(&engine.tables), Some(91001010));
        // The exit action is already marked complete in the first frame.
        let f0 = proto::parse_fields(&nf[0]);
        let td0 = proto::parse_fields(proto::field_bytes(&f0, 1).unwrap());
        let st0 = proto::parse_fields(proto::field_bytes(&td0, 3).unwrap());
        let acts: Vec<&[u8]> = st0
            .iter()
            .filter_map(|x| match x {
                proto::Field::Bytes(2, b) => Some(*b),
                _ => None,
            })
            .collect();
        assert!(acts
            .iter()
            .any(|ab| proto::parse_fields(ab).iter().any(|x| matches!(x, proto::Field::Varint(1, 9100100900)))
                && proto::parse_fields(ab)
                    .iter()
                    .any(|x| matches!(x, proto::Field::Varint(2, 1)))));
    }

    #[test]
    fn world_time_target_completes_step_11002034_and_advances() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        let steps = &engine.tables.task(11_002).unwrap().steps;
        let idx = steps.iter().position(|s| s == "11002034").unwrap();
        st.step_idx = idx;
        st.progress.clear();
        let wrong = engine.on_world_time_set(&mut st, 1020);
        assert!(wrong.is_empty(), "1020 must not complete a 1140 target");
        let frames = engine.on_world_time_set(&mut st, 1140);
        assert_eq!(frames.len(), 2, "current-step progress + next-step notifications");
        assert_eq!(st.step_id(&engine.tables), Some(11002028));
    }

    #[test]
    fn world_time_advance_crossing_is_interval_aware() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        let steps = &engine.tables.task(11_002).unwrap().steps;
        let idx = steps.iter().position(|s| s == "11002034").unwrap();
        st.step_idx = idx;
        st.progress.clear();
        // Interval not containing 1140 must stay pending.
        assert!(engine.on_world_time_advance(&mut st, 1145, 10).is_empty());
        // Crossing midnight through 00:00 to 00:50 traverses 19:00 (1140)
        // forward from 11:30 (1130), so it completes the target.
        let frames = engine.on_world_time_advance(&mut st, 1130, 50);
        assert!(!frames.is_empty());
        assert_eq!(st.step_id(&engine.tables), Some(11002028));
        // Single-minute exact crossing from 1139 to 1140 also works.
        let mut st2 = TaskState::start(&engine.tables, 11_002).expect("task 11002");
        st2.step_idx = idx;
        st2.progress.clear();
        let f2 = engine.on_world_time_advance(&mut st2, 1139, 1140);
        assert!(!f2.is_empty());
        assert_eq!(st2.step_id(&engine.tables), Some(11002028));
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
    fn terminal_task_does_not_finish_twice_from_late_wait_progress() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("tasks.json").exists() {
            eprintln!("skipping: data/tasks.json not present");
            return;
        }
        let engine = TaskEngine::load(&dir).expect("task tables");
        let mut st = TaskState::start(&engine.tables, 60_001).expect("task 60001");
        st.step_idx = 2; // 6000103: type20 wait on 9034 with server_param2 = 2
        st.progress.clear();
        let is_finish = |b: &[u8]| {
            let f = proto::parse_fields(b);
            proto::field_varint(&f, 2) == Some(u64::from(UPDATE_FINISH))
        };
        let first = engine.advance(&mut st);
        assert_eq!(first.iter().filter(|b| is_finish(b)).count(), 1, "first FINISH");
        assert_eq!(
            st.finished.iter().filter(|(t, _)| *t == 60_001).count(),
            1,
            "first finished record"
        );
        // A late on_server_task_finished for the same wait needs progress 2
        // while the state holds progress 1; it must not re-enter FINISH.
        st.progress.insert(600_010_301, 1);
        let late = engine.on_server_task_finished(&mut st, 9034);
        let finish_frames = late
            .iter()
            .filter(|(c, b)| *c == CMD_SC_TASK_PROGRESS_NTF && is_finish(b))
            .count();
        assert_eq!(finish_frames, 0, "no duplicate FINISH on late wait progress");
        assert_eq!(
            st.finished.iter().filter(|(t, _)| *t == 60_001).count(),
            1,
            "finished record must stay unique"
        );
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

//! Unlock system (feature / system unlock state).
//!
//! Pure server logic derived from the client tables:
//!
//!   P_GlobalEventFinish_Unlock  event rows: SubType (GlobalEventSub enum),
//!                               NeedCount, Args
//!   P_UnlockConditionTable      condition rows: UnlockType, FinishEvents
//!   P_UnlockFeatureTable        feature rows: ClientSystemType, SubType/
//!                               NeedCount/Args 1..3 (all must be met)
//!
//! The server evaluates the rows against the player's own progress (task
//! state, team level) and answers `CS_Unlock_Data_Get` with the satisfied
//! conditions and unlocked features. Nothing here comes from captured server
//! traffic.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

// GlobalEventSub enum values (DataEnumTypeConfig.GlobalEventSub).
const GES_ROLE_LV_UP: i32 = 1;
const GES_WORLD_LV: i32 = 2;
const GES_PLAYER_LV: i32 = 3;
const GES_TASK: i32 = 4;
const GES_TASK_STEP: i32 = 5;
const GES_UNLOCK_FEATURE: i32 = 58;
const GES_ACCEPT_TASK: i32 = 78;
const GES_ACCEPT_TASK_STEP: i32 = 79;

#[derive(Clone, Debug)]
pub struct EventRow {
    pub sub: i32,
    pub need: u64,
    pub args: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ConditionRow {
    pub unlock_type: i32,
    pub events: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct SubCond {
    pub sub: i32,
    pub need: u64,
    pub args: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct FeatureRow {
    pub client_system: i32,
    pub subs: Vec<SubCond>,
}

pub struct UnlockTables {
    pub events: HashMap<u32, EventRow>,
    pub conditions: HashMap<u32, ConditionRow>,
    pub features: HashMap<u32, FeatureRow>,
}

fn parse_sub(v: &Value) -> Option<SubCond> {
    let sub = v.get("sub")?.as_i64()? as i32;
    let need = v.get("need").and_then(|x| x.as_u64()).unwrap_or(1);
    let args = v
        .get("args")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    Some(SubCond { sub, need, args })
}

impl UnlockTables {
    pub fn load(data_dir: &Path) -> Option<UnlockTables> {
        let s = std::fs::read_to_string(data_dir.join("unlock.json")).ok()?;
        let v: Value = serde_json::from_str(&s).ok()?;

        let mut events = HashMap::new();
        if let Some(map) = v.get("events").and_then(|x| x.as_object()) {
            for (k, e) in map {
                let Ok(id) = k.parse::<u32>() else { continue };
                let sub = e.get("sub").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let need = e.get("need").and_then(|x| x.as_u64()).unwrap_or(1);
                let args = e
                    .get("args")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                events.insert(id, EventRow { sub, need, args });
            }
        }

        let mut conditions = HashMap::new();
        if let Some(map) = v.get("conditions").and_then(|x| x.as_object()) {
            for (k, c) in map {
                let Ok(id) = k.parse::<u32>() else { continue };
                let unlock_type = c.get("type").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let evs = c
                    .get("events")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_u64().map(|v| v as u32)).collect())
                    .unwrap_or_default();
                conditions.insert(id, ConditionRow { unlock_type, events: evs });
            }
        }

        let mut features = HashMap::new();
        if let Some(map) = v.get("features").and_then(|x| x.as_object()) {
            for (k, f) in map {
                let Ok(id) = k.parse::<u32>() else { continue };
                let client_system = f.get("client_system").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let subs = f
                    .get("subs")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(parse_sub).collect())
                    .unwrap_or_default();
                features.insert(id, FeatureRow { client_system, subs });
            }
        }

        Some(UnlockTables { events, conditions, features })
    }
}

/// Player-side facts the unlock rows are evaluated against.
#[derive(Clone, Debug, Default)]
pub struct UnlockFacts {
    pub team_level: u32,
    pub world_level: u32,
    pub accepted_tasks: HashSet<u32>,
    pub finished_tasks: HashSet<u32>,
    pub accepted_steps: HashSet<u64>,
    pub finished_steps: HashSet<u64>,
    /// Attained world-skill level row ids (GES_WorldSkillNodeLevel subtype 129).
    pub attained_rows: HashSet<u32>,
}

impl UnlockFacts {
    /// Build the facts from the current task state: every finished task (all
    /// its steps accepted and finished) plus the current task (steps up to the
    /// current step are accepted, steps before it are finished).
    pub fn from_task_state(
        tables: &crate::tasks::Tables,
        st: Option<&crate::tasks::TaskState>,
        team_level: u32,
        world_level: u32,
    ) -> UnlockFacts {
        let mut f = UnlockFacts { team_level, world_level, ..Default::default() };
        let Some(st) = st else { return f };

        for &(tid, _) in &st.finished {
            f.accepted_tasks.insert(tid);
            f.finished_tasks.insert(tid);
            if let Some(def) = tables.task(tid) {
                for sid in &def.steps {
                    if let Ok(id) = sid.parse::<u64>() {
                        f.accepted_steps.insert(id);
                        f.finished_steps.insert(id);
                    }
                }
            }
        }

        f.accepted_tasks.insert(st.task_id);
        if let Some(def) = tables.task(st.task_id) {
            for (i, sid) in def.steps.iter().enumerate() {
                if let Ok(id) = sid.parse::<u64>() {
                    if i <= st.step_idx {
                        f.accepted_steps.insert(id);
                    }
                    if i < st.step_idx {
                        f.finished_steps.insert(id);
                    }
                }
            }
        }
        f
    }

    /// Add accepted/finished steps of active parallel tasks and completed
    /// task ids, so feature conditions such as 58 (finish step 11009005) are
    /// evaluated from parallel cursor progress as well as the main cursor.
    pub fn extend_parallel(
        &mut self,
        tables: &crate::tasks::Tables,
        pstate: &crate::progression::State,
    ) {
        for tid in &pstate.completed_tasks {
            self.accepted_tasks.insert(*tid);
            self.finished_tasks.insert(*tid);
            if let Some(def) = tables.task(*tid) {
                for sid in &def.steps {
                    if let Ok(id) = sid.parse::<u64>() {
                        self.accepted_steps.insert(id);
                        self.finished_steps.insert(id);
                    }
                }
            }
        }
        for side in pstate.side_tasks.values() {
            let ts = side.to_state();
            self.accepted_tasks.insert(ts.task_id);
            for (tid, _) in &ts.finished {
                self.accepted_tasks.insert(*tid);
                self.finished_tasks.insert(*tid);
                if let Some(def) = tables.task(*tid) {
                    for sid in &def.steps {
                        if let Ok(id) = sid.parse::<u64>() {
                            self.accepted_steps.insert(id);
                            self.finished_steps.insert(id);
                        }
                    }
                }
            }
            if let Some(def) = tables.task(ts.task_id) {
                for (i, sid) in def.steps.iter().enumerate() {
                    if let Ok(id) = sid.parse::<u64>() {
                        if i <= ts.step_idx {
                            self.accepted_steps.insert(id);
                        }
                        if i < ts.step_idx {
                            self.finished_steps.insert(id);
                        }
                    }
                }
            }
        }
    }
}

fn arg_u64(args: &[String]) -> Option<u64> {
    args.first().and_then(|a| a.trim().parse::<u64>().ok())
}

/// How many times the event `(sub, args)` has been completed by this player.
fn event_count(facts: &UnlockFacts, unlocked: &HashSet<u32>, sub: i32, args: &[String]) -> u64 {
    match sub {
        GES_PLAYER_LV | GES_ROLE_LV_UP => facts.team_level as u64,
        GES_WORLD_LV => facts.world_level as u64,
        GES_TASK => match arg_u64(args) {
            Some(tid) => facts.finished_tasks.contains(&(tid as u32)) as u64,
            None => facts.finished_tasks.len() as u64,
        },
        GES_TASK_STEP => match arg_u64(args) {
            Some(sid) => facts.finished_steps.contains(&sid) as u64,
            None => facts.finished_steps.len() as u64,
        },
        GES_ACCEPT_TASK => match arg_u64(args) {
            Some(tid) => facts.accepted_tasks.contains(&(tid as u32)) as u64,
            None => facts.accepted_tasks.len() as u64,
        },
        GES_ACCEPT_TASK_STEP => match arg_u64(args) {
            Some(sid) => facts.accepted_steps.contains(&sid) as u64,
            None => facts.accepted_steps.len() as u64,
        },
        GES_UNLOCK_FEATURE => match arg_u64(args) {
            Some(fid) => unlocked.contains(&(fid as u32)) as u64,
            None => unlocked.len() as u64,
        },
        129 => match arg_u64(args) {
            Some(rid) => facts.attained_rows.contains(&(rid as u32)) as u64,
            None => facts.attained_rows.len() as u64,
        },
        _ => 0,
    }
}

fn event_met(facts: &UnlockFacts, unlocked: &HashSet<u32>, ev: &EventRow) -> bool {
    event_count(facts, unlocked, ev.sub, &ev.args) >= ev.need
}

/// Evaluate the tables: returns (satisfied condition ids, unlocked feature
/// ids), both sorted. Features may depend on other features (GES_UnlockFeature),
/// so the evaluation iterates until no new feature unlocks.
pub fn evaluate(tables: &UnlockTables, facts: &UnlockFacts) -> (Vec<u32>, Vec<u32>) {
    let mut unlocked: HashSet<u32> = HashSet::new();
    loop {
        let mut changed = false;
        for (&fid, f) in &tables.features {
            if unlocked.contains(&fid) {
                continue;
            }
            if f.subs
                .iter()
                .all(|s| event_count(facts, &unlocked, s.sub, &s.args) >= s.need)
            {
                unlocked.insert(fid);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut conds: Vec<u32> = Vec::new();
    for (&cid, c) in &tables.conditions {
        let ok = c.events.iter().all(|eid| match tables.events.get(eid) {
            Some(ev) => event_met(facts, &unlocked, ev),
            None => false,
        });
        if ok {
            conds.push(cid);
        }
    }
    conds.sort_unstable();

    let mut feats: Vec<u32> = unlocked.into_iter().collect();
    feats.sort_unstable();
    (conds, feats)
}

//! Achievement engine backed by the client achievement table.
//!
//! `data/achievements.json` is generated from `p_achievementtable.data`
//! (`id`, `subtype` = GlobalEventSub enum, `need`, `args`). Progress is kept
//! per account as `progress` counters keyed by achievement id; an achievement
//! becomes cleared (`completed`) once its counter reaches `need`, which is
//! what makes the server push `20454 SC_Achievement_Complete_Notify`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Def {
    pub id: u32,
    pub subtype: u32,
    pub need: u32,
    pub args: Vec<String>,
}

impl Def {
    /// Whether an event key matches one of the achievement's comma separated args.
    pub fn matches_key(&self, key: &str) -> bool {
        self.args.iter().any(|a| a.split(',').any(|t| t.trim() == key))
    }
}

pub struct Engine {
    pub defs: Vec<Def>,
}

impl Engine {
    pub fn load(data_dir: &Path) -> Engine {
        let mut defs = Vec::new();
        if let Ok(raw) = std::fs::read(data_dir.join("achievements.json")) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
                if let Some(obj) = v.as_object() {
                    for (k, e) in obj {
                        let Ok(id) = k.parse::<u32>() else { continue };
                        let subtype = e.get("subtype").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let need = e.get("need").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let args: Vec<String> = e
                            .get("args")
                            .and_then(|x| x.as_array())
                            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_owned())).collect())
                            .unwrap_or_default();
                        if id != 0 && subtype != 0 && need > 0 {
                            defs.push(Def { id, subtype, need, args });
                        }
                    }
                }
            }
        }
        Engine { defs }
    }

    pub fn def(&self, id: u32) -> Option<&Def> {
        self.defs.iter().find(|d| d.id == id)
    }
}

pub struct State {
    pub progress: HashMap<u32, u32>,
    pub completed: HashSet<u32>,
    pub claimed: HashSet<u32>,
}

fn ach_file(data_dir: &Path, account: &str) -> PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    data_dir.join(format!("ach_{safe}.json"))
}

impl State {
    pub fn load(data_dir: &Path, account: &str) -> State {
        let mut st = State { progress: HashMap::new(), completed: HashSet::new(), claimed: HashSet::new() };
        if let Ok(raw) = std::fs::read(ach_file(data_dir, account)) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
                for (key, set) in [("completed", &mut st.completed), ("claimed", &mut st.claimed)] {
                    if let Some(arr) = v.get(key).and_then(|a| a.as_array()) {
                        for x in arr {
                            if let Some(n) = x.as_u64() {
                                set.insert(n as u32);
                            }
                        }
                    }
                }
                if let Some(obj) = v.get("progress").and_then(|p| p.as_object()) {
                    for (k, val) in obj {
                        if let (Ok(id), Some(n)) = (k.parse::<u32>(), val.as_u64()) {
                            st.progress.insert(id, n as u32);
                        }
                    }
                }
            }
        }
        st
    }

    pub fn save(&self, data_dir: &Path, account: &str) {
        let mut comp: Vec<u32> = self.completed.iter().copied().collect();
        comp.sort();
        let mut cl: Vec<u32> = self.claimed.iter().copied().collect();
        cl.sort();
        let mut prog = serde_json::Map::new();
        let mut ids: Vec<u32> = self.progress.keys().copied().collect();
        ids.sort();
        for id in ids {
            prog.insert(id.to_string(), serde_json::json!(self.progress[&id]));
        }
        let body = serde_json::json!({ "completed": comp, "claimed": cl, "progress": prog });
        if let Ok(bytes) = serde_json::to_vec_pretty(&body) {
            let _ = std::fs::write(ach_file(data_dir, account), bytes);
        }
    }

    /// Feed an event of `subtype` into progress. `key` is the id carried by the
    /// event (task id, item id, feature id, ...) when the definition filters on
    /// args; definitions without args count every event of the subtype.
    /// Returns the achievement ids that became completed by this event.
    pub fn on_event(&mut self, engine: &Engine, subtype: u32, key: Option<&str>, amount: u32) -> Vec<u32> {
        let mut done = Vec::new();
        for d in engine.defs.iter().filter(|d| d.subtype == subtype) {
            if self.completed.contains(&d.id) {
                continue;
            }
            let matched = if d.args.is_empty() {
                true
            } else if let Some(k) = key {
                d.matches_key(k)
            } else {
                false
            };
            if !matched {
                continue;
            }
            let cur = self.progress.entry(d.id).or_insert(0);
            *cur = cur.saturating_add(amount).min(d.need);
            if *cur >= d.need {
                self.completed.insert(d.id);
                done.push(d.id);
            }
        }
        done
    }

    /// Raise progress to at least `target` (capped at `need`), for state-based
    /// events like team level or character level counts. Returns true when the
    /// achievement just completed.
    pub fn ensure_at_least(&mut self, engine: &Engine, id: u32, target: u32) -> bool {
        let Some(d) = engine.def(id) else { return false };
        if self.completed.contains(&id) {
            return false;
        }
        let cap = target.min(d.need);
        let cur = self.progress.entry(id).or_insert(0);
        if cap > *cur {
            *cur = cap;
        }
        if *cur >= d.need {
            self.completed.insert(id);
            return true;
        }
        false
    }

    /// Mark achievements claimed (20452) and therefore cleared as well.
    pub fn claim(&mut self, ids: &[u32]) {
        for &id in ids {
            self.claimed.insert(id);
            self.completed.insert(id);
        }
    }
}

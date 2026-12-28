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
    pub group: u32,
    pub subtype: u32,
    pub need: u32,
    pub args: Vec<String>,
    pub vis: u32,
    pub rewards: Vec<(u32, u64)>,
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
                        let group = e.get("group").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let vis = e.get("vis").and_then(|x| x.as_u64()).unwrap_or(1) as u32;
                        let mut rewards = Vec::new();
                        if let Some(arr) = e.get("rewards").and_then(|x| x.as_array()) {
                            for r in arr {
                                if let Some(text) = r.as_str() {
                                    for part in text.split(';') {
                                        let mut it = part.split('=');
                                        let iid = it.next().unwrap_or("").trim().parse::<u32>().ok();
                                        let cnt = it.next().unwrap_or("1").trim().parse::<u64>().ok();
                                        if let (Some(i), Some(c)) = (iid, cnt) {
                                            if i != 0 && c != 0 {
                                                rewards.push((i, c));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if id != 0 && subtype != 0 && need > 0 {
                            defs.push(Def { id, group, subtype, need, args, vis, rewards });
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
    pub claimed_groups: HashSet<u32>,
    pub finish_time: HashMap<u32, u64>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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
        let mut st = State { progress: HashMap::new(), completed: HashSet::new(), claimed: HashSet::new(), claimed_groups: HashSet::new(), finish_time: HashMap::new() };
        let raw_value: Option<serde_json::Value> = if crate::g3::db_mode_active() {
            crate::g3::get_achievements()
        } else {
            std::fs::read(ach_file(data_dir, account))
                .ok()
                .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        };
        if let Some(v) = raw_value {
            for (key, set) in [("completed", &mut st.completed), ("claimed", &mut st.claimed), ("claimed_groups", &mut st.claimed_groups)] {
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
            if let Some(obj) = v.get("finish_time").and_then(|p| p.as_object()) {
                for (k, val) in obj {
                    if let (Ok(id), Some(n)) = (k.parse::<u32>(), val.as_u64()) {
                        st.finish_time.insert(id, n);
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
        let mut cg: Vec<u32> = self.claimed_groups.iter().copied().collect();
        cg.sort();
        let mut ft = serde_json::Map::new();
        let mut ft_ids: Vec<u32> = self.finish_time.keys().copied().collect();
        ft_ids.sort();
        for id in ft_ids {
            ft.insert(id.to_string(), serde_json::json!(self.finish_time[&id]));
        }
        let body = serde_json::json!({ "completed": comp, "claimed": cl, "claimed_groups": cg, "progress": prog, "finish_time": ft });
        if crate::g3::db_mode_active() {
            let _ = crate::g3::set_achievements(body);
            return;
        }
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
                self.finish_time.insert(d.id, now_ms());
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
            self.finish_time.entry(id).or_insert_with(now_ms);
            return true;
        }
        false
    }

    /// Mark achievements claimed (20452) and therefore cleared as well.
    pub fn claim(&mut self, ids: &[u32]) {
        for &id in ids {
            self.claimed.insert(id);
            self.completed.insert(id);
            self.finish_time.entry(id).or_insert_with(now_ms);
        }
    }

    /// Full table-driven achievement query payload (`SC_Achievement_Query`).
    /// Visible entries plus any hidden entry with recorded progress are returned,
    /// matching the live server, along with all achievement groups.
    pub fn query_data(&self, engine: &Engine) -> Vec<u8> {
        let mut data = Vec::new();
        let mut groups: std::collections::BTreeMap<u32, Vec<&Def>> = std::collections::BTreeMap::new();
        for d in &engine.defs {
            if d.group != 0 {
                groups.entry(d.group).or_default().push(d);
            }
            let prog = self.progress.get(&d.id).copied().unwrap_or(0) as u64;
            if d.vis != 1 && prog == 0 && !self.completed.contains(&d.id) && !self.claimed.contains(&d.id) {
                continue;
            }
            let mut e = Vec::new();
            crate::proto::put_varint_field(&mut e, 1, d.id as u64);
            if prog > 0 {
                crate::proto::put_varint_field(&mut e, 2, prog);
            }
            if let Some(&ft) = self.finish_time.get(&d.id) {
                if ft > 0 {
                    crate::proto::put_varint_field(&mut e, 3, ft);
                }
            }
            if self.claimed.contains(&d.id) {
                crate::proto::put_varint_field(&mut e, 4, 1);
            }
            crate::proto::put_bytes_field_always(&mut data, 1, &e);
        }
        for (gid, list) in &groups {
            let all_done = !list.is_empty() && list.iter().all(|d| self.completed.contains(&d.id));
            let all_claimed = !list.is_empty() && list.iter().all(|d| self.claimed.contains(&d.id));
            let mut g = Vec::new();
            crate::proto::put_varint_field(&mut g, 1, *gid as u64);
            if all_done {
                let ft = list.iter().filter_map(|d| self.finish_time.get(&d.id).copied()).max().unwrap_or(0);
                if ft > 0 {
                    crate::proto::put_varint_field(&mut g, 2, ft);
                }
                if all_claimed {
                    crate::proto::put_varint_field(&mut g, 3, 1);
                }
            }
            crate::proto::put_bytes_field_always(&mut data, 2, &g);
        }
        let mut out = Vec::new();
        crate::proto::put_bytes_field_always(&mut out, 2, &data);
        out
    }

    /// Validate a 20452 claim: only completed and unclaimed ids/groups succeed.
    /// Returns (claimed achievement ids, claimed group ids, total rewards).
    pub fn claim_valid(&mut self, engine: &Engine, ids: &[u32], groups: &[u32]) -> (Vec<u32>, Vec<u32>, Vec<(u32, u64)>) {
        let mut ok_ids = Vec::new();
        let mut ok_groups = Vec::new();
        let mut rewards: std::collections::BTreeMap<u32, u64> = std::collections::BTreeMap::new();
        for &id in ids {
            let Some(d) = engine.def(id) else { continue };
            if !self.completed.contains(&id) || self.claimed.contains(&id) {
                continue;
            }
            self.claimed.insert(id);
            self.completed.insert(id);
            self.finish_time.entry(id).or_insert_with(now_ms);
            ok_ids.push(id);
            for &(iid, cnt) in &d.rewards {
                *rewards.entry(iid).or_insert(0) += cnt;
            }
        }
        for &gid in groups {
            if self.claimed_groups.contains(&gid) {
                continue;
            }
            let list: Vec<&Def> = engine.defs.iter().filter(|d| d.group == gid).collect();
            if list.is_empty() || !list.iter().all(|d| self.completed.contains(&d.id)) {
                continue;
            }
            self.claimed_groups.insert(gid);
            ok_groups.push(gid);
        }
        (ok_ids, ok_groups, rewards.into_iter().collect())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn test_engine() -> Engine {
        Engine { defs: vec![
            Def { id: 1, group: 10, subtype: 4, need: 1, args: vec!["10001".to_string()], vis: 1, rewards: vec![(770002, 5)] },
            Def { id: 2, group: 10, subtype: 4, need: 1, args: vec!["10002".to_string()], vis: 2, rewards: vec![] },
        ] }
    }

    #[test]
    fn claim_requires_completion_and_pays_once() {
        let e = test_engine();
        let mut st = State { progress: HashMap::new(), completed: HashSet::new(), claimed: HashSet::new(), claimed_groups: HashSet::new(), finish_time: HashMap::new() };
        let (ids, groups, rewards) = st.claim_valid(&e, &[1], &[10]);
        assert!(ids.is_empty() && groups.is_empty() && rewards.is_empty());
        st.on_event(&e, 4, Some("10001"), 1);
        assert!(st.completed.contains(&1));
        let (ids, _groups, rewards) = st.claim_valid(&e, &[1], &[10]);
        assert_eq!(ids, vec![1]);
        assert_eq!(rewards, vec![(770002, 5)]);
        let (ids2, _g2, r2) = st.claim_valid(&e, &[1], &[10]);
        assert!(ids2.is_empty() && r2.is_empty());
    }

    #[test]
    fn query_hides_unseen_hidden_achievements() {
        let e = test_engine();
        let st = State { progress: HashMap::new(), completed: HashSet::new(), claimed: HashSet::new(), claimed_groups: HashSet::new(), finish_time: HashMap::new() };
        let data = st.query_data(&e);
        assert!(!data.is_empty());
        // group 10 is emitted even when no member is done
        assert!(data.windows(2).any(|w| w == [0x08, 10]));
    }
}

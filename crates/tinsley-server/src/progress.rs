//! Role progress persistence.
//!
//! Saves the role identity, the current map and the QuestMain task state to
//! `data/progress.json` so a server restart resumes the story where the player
//! left off instead of replaying the prologue.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "progress.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SavedTask {
    pub task_id: u32,
    pub task_type: u32,
    pub step_idx: usize,
    #[serde(default)]
    pub progress: Vec<(u64, u32)>,
    #[serde(default)]
    pub finished: Vec<(u32, u32)>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Progress {
    pub role_id: u64,
    pub gender: u64,
    pub role_name: String,
    pub second_role_name: String,
    pub named: bool,
    pub map_id: u64,
    #[serde(default)]
    pub task: Option<SavedTask>,
    #[serde(default)]
    pub items: Vec<(u32, u32)>,
}

impl Default for Progress {
    fn default() -> Self {
        Progress {
            role_id: 0,
            gender: 1,
            role_name: String::new(),
            second_role_name: String::new(),
            named: false,
            map_id: 0,
            task: None,
            items: Vec::new(),
        }
    }
}

impl Progress {
    /// File name for an account: `progress_<account>.json`, or `progress.json`
    /// when the login has no user id.
    pub fn file_for(account: &str) -> String {
        let safe: String = account.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        if safe.is_empty() {
            FILE.to_string()
        } else {
            format!("progress_{safe}.json")
        }
    }

    pub fn load_for(data_dir: &Path, account: &str) -> Option<Progress> {
        if crate::g3::db_mode_active() {
            let v = crate::g3::get_progress()?;
            if v.is_null() {
                return None;
            }
            return serde_json::from_value(v).ok();
        }
        let data = std::fs::read(data_dir.join(Self::file_for(account))).ok()?;
        serde_json::from_slice(&data).ok()
    }

    pub fn save_for(&self, data_dir: &Path, account: &str) {
        if crate::g3::db_mode_active() {
            if let Ok(v) = serde_json::to_value(self) {
                let _ = crate::g3::set_progress(v);
            }
            return;
        }
        Self::save_path(self, &data_dir.join(Self::file_for(account)));
    }

    /// Serialize then atomically replace `path` (temp file + rename, `.bak`),
    /// preserving the existing warn-on-error behavior.
    fn save_path(&self, path: &Path) {
        if crate::g3::db_mode_active() && crate::g3::is_account_save_path(path) {
            return;
        }
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                if let Err(e) = crate::progression::write_atomic(path, &bytes) {
                    tracing::warn!("progress save failed: {e}");
                }
            }
            Err(e) => tracing::warn!("progress encode failed: {e}"),
        }
    }

    pub fn load(data_dir: &Path) -> Option<Progress> {
        if crate::g3::db_mode_active() {
            let v = crate::g3::get_progress()?;
            if v.is_null() {
                return None;
            }
            return serde_json::from_value(v).ok();
        }
        let data = std::fs::read(data_dir.join(FILE)).ok()?;
        serde_json::from_slice(&data).ok()
    }

    pub fn save(&self, data_dir: &Path) {
        if crate::g3::db_mode_active() {
            if let Ok(v) = serde_json::to_value(self) {
                let _ = crate::g3::set_progress(v);
            }
            return;
        }
        Self::save_path(self, &data_dir.join(FILE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_progress_{}_{}_{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample(role_id: u64) -> Progress {
        Progress {
            role_id,
            gender: 1,
            role_name: format!("role{role_id}"),
            second_role_name: format!("alt{role_id}"),
            named: true,
            map_id: role_id * 10,
            task: Some(SavedTask {
                task_id: 1000 + role_id as u32,
                task_type: 2,
                step_idx: 3,
                progress: vec![(11, 22)],
                finished: vec![(33, 44)],
            }),
            items: vec![(1001, role_id as u32)],
        }
    }

    fn json(v: &Progress) -> serde_json::Value {
        serde_json::to_value(v).unwrap()
    }

    fn leftover_temps(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains(".tmp"))
            .collect()
    }

    #[test]
    fn save_for_overwrite_reads_back_latest_and_keeps_previous_backup() {
        let dir = temp_dir("save_for");
        let first = sample(1);
        let second = sample(2);
        first.save_for(&dir, "acct");
        second.save_for(&dir, "acct");

        let path = dir.join(Progress::file_for("acct"));
        let raw = std::fs::read(&path).unwrap();
        let current: Progress = serde_json::from_slice(&raw).unwrap();
        assert_eq!(json(&current), json(&second));
        assert_eq!(json(&Progress::load_for(&dir, "acct").unwrap()), json(&second));

        let bak = std::fs::read(path.with_extension("json.bak")).unwrap();
        let previous: Progress = serde_json::from_slice(&bak).unwrap();
        assert_eq!(json(&previous), json(&first));

        let leftovers = leftover_temps(&dir);
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_overwrite_reads_back_latest_and_keeps_previous_backup() {
        let dir = temp_dir("save");
        let first = sample(11);
        let second = sample(12);
        first.save(&dir);
        second.save(&dir);

        let path = dir.join(FILE);
        let raw = std::fs::read(&path).unwrap();
        let current: Progress = serde_json::from_slice(&raw).unwrap();
        assert_eq!(json(&current), json(&second));
        assert_eq!(json(&Progress::load(&dir).unwrap()), json(&second));

        let bak = std::fs::read(path.with_extension("json.bak")).unwrap();
        let previous: Progress = serde_json::from_slice(&bak).unwrap();
        assert_eq!(json(&previous), json(&first));

        let leftovers = leftover_temps(&dir);
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_save_for_leaves_whole_parseable_json() {
        let dir = temp_dir("concurrent");
        let expected: Vec<serde_json::Value> = (0..8).map(|i| json(&sample(i as u64 + 1))).collect();
        let dir_arc = Arc::new(dir.clone());
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let dir = Arc::clone(&dir_arc);
                std::thread::spawn(move || {
                    let value = sample(i as u64 + 1);
                    for _ in 0..40 {
                        value.save_for(&dir, "shared");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }

        let path = dir.join(Progress::file_for("shared"));
        let raw = std::fs::read(&path).unwrap();
        let parsed: Progress = serde_json::from_slice(&raw).expect("whole JSON after concurrent saves");
        assert!(expected.contains(&json(&parsed)));
        assert!(Progress::load_for(&dir, "shared").is_some());

        // A concurrent backup copy need not be ordered, but it must never be
        // partial JSON.
        if let Ok(bak) = std::fs::read(path.with_extension("json.bak")) {
            let _: Progress = serde_json::from_slice(&bak).expect("whole JSON in backup");
        }

        let leftovers = leftover_temps(&dir);
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_reader_never_observes_partial_json() {
        let dir = temp_dir("reader");
        let first = sample(21);
        let second = sample(22);
        first.save_for(&dir, "acct");
        let path = dir.join(Progress::file_for("acct"));

        let stop = Arc::new(AtomicBool::new(false));
        let reads = Arc::new(AtomicUsize::new(0));
        let reader = {
            let stop = Arc::clone(&stop);
            let reads = Arc::clone(&reads);
            let path = path.clone();
            std::thread::spawn(move || {
                let mut errors = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            reads.fetch_add(1, Ordering::Relaxed);
                            if let Err(e) = serde_json::from_slice::<Progress>(&bytes) {
                                errors.push(format!("partial JSON: {e}"));
                                break;
                            }
                        }
                        Err(e) => {
                            errors.push(format!("read failed: {e}"));
                            break;
                        }
                    }
                }
                errors
            })
        };

        for i in 0..200u64 {
            if i % 2 == 0 {
                second.save_for(&dir, "acct");
            } else {
                first.save_for(&dir, "acct");
            }
        }
        stop.store(true, Ordering::Relaxed);
        let errors = reader.join().unwrap();
        assert!(errors.is_empty(), "reader errors: {errors:?}");
        assert!(reads.load(Ordering::Relaxed) > 0, "reader never ran");

        let raw = std::fs::read(&path).unwrap();
        let parsed: Progress = serde_json::from_slice(&raw).expect("whole JSON after saves");
        assert!(json(&parsed) == json(&first) || json(&parsed) == json(&second));
        let leftovers = leftover_temps(&dir);
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

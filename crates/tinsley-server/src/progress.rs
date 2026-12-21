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
        let data = std::fs::read(data_dir.join(Self::file_for(account))).ok()?;
        serde_json::from_slice(&data).ok()
    }

    pub fn save_for(&self, data_dir: &Path, account: &str) {
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                if let Err(e) = std::fs::write(data_dir.join(Self::file_for(account)), bytes) {
                    tracing::warn!("progress save failed: {e}");
                }
            }
            Err(e) => tracing::warn!("progress encode failed: {e}"),
        }
    }

    pub fn load(data_dir: &Path) -> Option<Progress> {
        let data = std::fs::read(data_dir.join(FILE)).ok()?;
        serde_json::from_slice(&data).ok()
    }

    pub fn save(&self, data_dir: &Path) {
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                if let Err(e) = std::fs::write(data_dir.join(FILE), bytes) {
                    tracing::warn!("progress save failed: {e}");
                }
            }
            Err(e) => tracing::warn!("progress encode failed: {e}"),
        }
    }
}

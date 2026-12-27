//! Read-only access to game data files and per-account saves.

use crate::config::Config;
use crate::util::{now_ms, read_json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct AccountInfo {
    pub account: String,
    pub synthetic: bool,
    pub modified_ms: i64,
}

pub fn is_synthetic(account: &str) -> bool {
    let a = account.to_ascii_lowercase();
    if a.len() <= 1 {
        return true;
    }
    const PREFIXES: [&str; 19] = [
        "itest",
        "qa_",
        "qa-",
        "cp_",
        "auto_",
        "dbg",
        "diag",
        "eco-",
        "gametest",
        "worldtest",
        "regress",
        "conformance",
        "sysreplay",
        "verify-",
        "official-replay",
        "fixture",
        "synth",
        "mig",
        "test-",
    ];
    if PREFIXES.iter().any(|p| a.starts_with(p)) {
        return true;
    }
    if a.starts_with("test") && !a.starts_with("tester") {
        return true;
    }
    if a.starts_with("qa") && a.len() > 2 && (a.as_bytes()[2].is_ascii_digit() || a.as_bytes()[2] == b'-' || a.as_bytes()[2] == b'_') {
        return true;
    }
    false
}

pub fn discover_accounts(data_dir: &Path) -> Vec<AccountInfo> {
    let mut found: HashMap<String, i64> = HashMap::new();
    let Ok(rd) = fs::read_dir(data_dir) else {
        return Vec::new();
    };
    for e in rd.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.contains(".json.") {
            continue;
        }
        let acct = if let Some(rest) = name.strip_prefix("prog_") {
            rest.strip_suffix(".json").unwrap_or("").to_string()
        } else if let Some(rest) = name.strip_prefix("progress_") {
            let Some(tail) = rest.strip_suffix(".json") else {
                continue;
            };
            if tail.ends_with("_chars") || tail.ends_with("_team") || tail.ends_with("_mails") {
                continue;
            }
            tail.to_string()
        } else {
            continue;
        };
        if acct.is_empty() || !crate::util::is_safe_account(&acct) {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let slot = found.entry(acct).or_insert(0);
        if mtime > *slot {
            *slot = mtime;
        }
    }
    let mut out: Vec<AccountInfo> = found
        .into_iter()
        .map(|(account, modified_ms)| AccountInfo {
            synthetic: is_synthetic(&account),
            account,
            modified_ms,
        })
        .collect();
    out.sort_by(|a, b| a.account.cmp(&b.account));
    out
}

pub fn account_exists(data_dir: &Path, account: &str) -> bool {
    if !crate::util::is_safe_account(account) {
        return false;
    }
    data_dir.join(format!("prog_{account}.json")).is_file()
        || data_dir.join(format!("progress_{account}.json")).is_file()
}

pub fn progress_path(data_dir: &Path, account: &str) -> PathBuf {
    data_dir.join(format!("progress_{account}.json"))
}

pub fn prog_path(data_dir: &Path, account: &str) -> PathBuf {
    data_dir.join(format!("prog_{account}.json"))
}

pub fn load_progress(data_dir: &Path, account: &str) -> Option<Value> {
    read_json(&progress_path(data_dir, account))
}

pub fn load_prog(data_dir: &Path, account: &str) -> Option<Value> {
    read_json(&prog_path(data_dir, account))
}

pub fn load_roster(data_dir: &Path, account: &str) -> Option<Vec<u64>> {
    read_json(&data_dir.join(format!("progress_{account}_chars.json")))
}

pub fn load_team(data_dir: &Path, account: &str) -> Option<Value> {
    read_json(&data_dir.join(format!("progress_{account}_team.json")))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MailState {
    #[serde(default)]
    pub claimed: Vec<u64>,
    #[serde(default)]
    pub deleted: Vec<u64>,
    #[serde(default)]
    pub delivered: Vec<u64>,
}

pub fn load_mail_state(data_dir: &Path, account: &str) -> MailState {
    let mut st: MailState = read_json(&data_dir.join(format!("mail_{account}.json")))
        .unwrap_or_default();
    if let Some(alt) = read_json::<MailState>(&data_dir.join(format!("progress_{account}_mails.json"))) {
        if st.claimed.is_empty() {
            st.claimed = alt.claimed;
        }
        if st.deleted.is_empty() {
            st.deleted = alt.deleted;
        }
        if st.delivered.is_empty() {
            st.delivered = alt.delivered;
        }
    }
    st
}

fn file_belongs_to_account(name: &str, account: &str) -> bool {
    let suffix = format!("_{account}");
    if let Some(idx) = name.find(".json") {
        let stem = &name[..idx];
        if stem.ends_with(&suffix) {
            return true;
        }
        if stem.starts_with(&format!("progress_{account}_")) {
            return true;
        }
    }
    false
}

/// Current state files belonging to an account (top-level `.json` only).
pub fn account_files(data_dir: &Path, account: &str) -> Vec<(String, PathBuf, u64, i64)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(data_dir) else {
        return out;
    };
    for e in rd.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.contains(".json.") {
            continue;
        }
        if !file_belongs_to_account(&name, account) {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push((name, e.path(), meta.len(), mtime));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Files captured in checkpoints: current files plus `.bak` / `.pre_*` backups.
pub fn account_checkpoint_files(data_dir: &Path, account: &str) -> Vec<(String, PathBuf, u64, i64)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(data_dir) else {
        return out;
    };
    for e in rd.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if !file_belongs_to_account(&name, account) {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push((name, e.path(), meta.len(), mtime));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn account_modified_ms(data_dir: &Path, account: &str) -> i64 {
    account_files(data_dir, account)
        .iter()
        .map(|(_, _, _, m)| *m)
        .max()
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TaskDef {
    #[serde(default)]
    pub task_type: u32,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub next: Vec<u64>,
    #[serde(default)]
    pub reward: u64,
    #[serde(default)]
    pub active: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct StepDef {
    #[serde(default)]
    pub task_id: u64,
    #[serde(default)]
    pub task_type: u32,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub fail_action: u64,
    #[serde(default)]
    pub rollback_step: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ActionDef {
    #[serde(default)]
    pub task_type: u32,
    #[serde(default)]
    pub step_id: String,
    #[serde(default)]
    pub necessary: bool,
    #[serde(default)]
    pub target_type: u32,
    #[serde(default)]
    pub server_target_type: u32,
    #[serde(default)]
    pub client_param1: String,
    #[serde(default)]
    pub client_param2: String,
    #[serde(default)]
    pub client_param3: String,
    #[serde(default)]
    pub client_param4: String,
    #[serde(default)]
    pub server_param1: String,
    #[serde(default)]
    pub server_param2: String,
    #[serde(default)]
    pub server_param3: String,
    #[serde(default)]
    pub map_id: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TasksTables {
    #[serde(default)]
    pub tasks: HashMap<String, TaskDef>,
    #[serde(default)]
    pub steps: HashMap<String, StepDef>,
    #[serde(default)]
    pub actions: HashMap<String, ActionDef>,
}

pub fn load_tasks(data_dir: &Path) -> Option<TasksTables> {
    read_json(&data_dir.join("tasks.json"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionEntry {
    pub conn: u32,
    pub account: String,
    #[serde(default)]
    pub role_id: Option<u64>,
    pub login_at_ms: i64,
    #[serde(default)]
    pub map_id: Option<u64>,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SessionsFile {
    #[serde(default = "one")]
    pub schema: u32,
    #[serde(default)]
    pub gateway_pid: Option<u32>,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub sessions: Vec<SessionEntry>,
}

fn one() -> u32 {
    1
}

pub fn load_sessions(cfg: &Config) -> Result<Option<SessionsFile>, String> {
    let path = cfg.bp_dir.join("sessions.json");
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read(&path).map_err(|e| format!("sessions.json unreadable: {e}"))?;
    let file: SessionsFile =
        serde_json::from_slice(&raw).map_err(|e| format!("sessions.json invalid: {e}"))?;
    let now = now_ms();
    if now - file.updated_at_ms > 90_000 {
        return Err(format!(
            "sessions.json is stale ({} ms old, limit 90000)",
            now - file.updated_at_ms
        ));
    }
    Ok(Some(file))
}

/// Count only fresh sessions (updated within 90s).
pub fn fresh_session_count(file: &SessionsFile, now: i64) -> usize {
    file.sessions
        .iter()
        .filter(|s| now - s.updated_at_ms <= 90_000)
        .count()
}

/// Read local enrichment or other shared blueprint dir safely.
pub fn blueprint_data_dir(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("blueprint")
}

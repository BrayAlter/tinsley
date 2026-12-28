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

/// Known per-account save families written by the game server. Matching is
/// exact against the account name (never substring/suffix) so accounts such as
/// `bob` and `qa_bob` cannot collide.
const ACCOUNT_FILE_PREFIXES: [&str; 17] = [
    "prog",
    "progress",
    "mail",
    "ach",
    "collect",
    "interact",
    "npc_interact",
    "guide",
    "world",
    "events",
    "newbie",
    "acttask",
    "unlock_read",
    "story_letters",
    "affinity_quest",
    "wallet",
    "chars",
];

/// Sub-files of `progress_<account>.json` kept in separate files.
const PROGRESS_SUB_FILES: [&str; 3] = ["chars", "team", "mails"];

/// A checkpointable/current save file must be a visible `.json` or `.json.bak`
/// file. Temp files (`.json.tmp`, `.tmp`), hidden dot files and arbitrary
/// backup suffixes (`.json.pre_*`, `.bak_123`, ...) are excluded.
fn checkpoint_file_stem(name: &str) -> Option<&str> {
    if name.is_empty()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return None;
    }
    if let Some(stem) = name.strip_suffix(".json.bak") {
        if !stem.is_empty() {
            return Some(stem);
        }
        return None;
    }
    if let Some(stem) = name.strip_suffix(".json") {
        if !stem.is_empty() {
            return Some(stem);
        }
    }
    None
}

/// True when `name` is a visible `.json`/`.json.bak` save file (not a temp or
/// hidden file).
pub fn is_checkpoint_file_name(name: &str) -> bool {
    checkpoint_file_stem(name).is_some()
}

/// Exact account ownership for a save filename. Only known save families for
/// the exact account are accepted: `prog_<acct>.json`, `progress_<acct>.json`,
/// `mail_<acct>.json`, `ach_<acct>.json`, `collect_<acct>.json`,
/// `interact_<acct>.json`, `npc_interact_<acct>.json`, `guide_<acct>.json`,
/// `world_<acct>.json`, `events_<acct>.json`, `newbie_<acct>.json`,
/// `acttask_<acct>.json`, `unlock_read_<acct>.json`,
/// `story_letters_<acct>.json`, `affinity_quest_<acct>.json`,
/// `wallet_<acct>.json`, `chars_<acct>.json` and the
/// `progress_<acct>_{chars,team,mails}.json` sub-files, each optionally with a
/// `.bak` suffix.
pub fn file_belongs_to_account(name: &str, account: &str) -> bool {
    if account.is_empty() || !crate::util::is_safe_account(account) {
        return false;
    }
    let Some(stem) = checkpoint_file_stem(name) else {
        return false;
    };
    for prefix in ACCOUNT_FILE_PREFIXES {
        if stem == format!("{prefix}_{account}") {
            return true;
        }
    }
    for sub in PROGRESS_SUB_FILES {
        if stem == format!("progress_{account}_{sub}") {
            return true;
        }
    }
    false
}

/// Compute the target-account filename for a save file owned by exactly
/// `source_account`. Returns `None` if the source name is not owned by the
/// source account or the renamed result is not owned by `target_account`.
pub fn rename_file_for_account(
    name: &str,
    source_account: &str,
    target_account: &str,
) -> Option<String> {
    if !crate::util::is_safe_account(source_account)
        || !crate::util::is_safe_account(target_account)
    {
        return None;
    }
    if !file_belongs_to_account(name, source_account) {
        return None;
    }
    let suffix = if name.ends_with(".json.bak") {
        ".json.bak"
    } else if name.ends_with(".json") {
        ".json"
    } else {
        return None;
    };
    let stem = name.strip_suffix(suffix)?;
    let mut new_stem: Option<String> = None;
    for prefix in ACCOUNT_FILE_PREFIXES {
        if stem == format!("{prefix}_{source_account}") {
            new_stem = Some(format!("{prefix}_{target_account}"));
            break;
        }
    }
    if new_stem.is_none() {
        for sub in PROGRESS_SUB_FILES {
            if stem == format!("progress_{source_account}_{sub}") {
                new_stem = Some(format!("progress_{target_account}_{sub}"));
                break;
            }
        }
    }
    let out = format!("{}{}", new_stem?, suffix);
    if out.contains('/') || out.contains('\\') || out.contains("..") {
        return None;
    }
    if !file_belongs_to_account(&out, target_account) {
        return None;
    }
    Some(out)
}

/// Current state files belonging to an account (top-level visible `.json`
/// only; `.json.bak` is checkpoint-only). Ownership is exact per save family.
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
        if name.starts_with('.') || !name.ends_with(".json") {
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

/// Files captured in checkpoints: current visible `.json` files plus
/// `.json.bak` backups. Temp files (`.json.tmp`, `.tmp`), hidden dot files,
/// `.json.pre_*` and other backup suffixes are excluded. Ownership is exact.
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
        if !is_checkpoint_file_name(&name) || !file_belongs_to_account(&name, account) {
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
    let path = cfg.shared_path("sessions.json");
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
    cfg.shared_dir()
}

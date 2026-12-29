//! Game gateway: handshake v2 + encrypted channel (server side).
//!
//! Modes (selected by config):
//!   * TINSLEY_GATE_FORWARD=host:port -> relay to that server, recording both
//!     directions (used to observe the live handshake).
//!   * data/probe.bin (or TINSLEY_PROBE_FILE) -> send those bytes after the
//!     first client data (frame-parsing probes).
//!   * default -> handshake v2: answer the client hello, derive the session
//!     keys, verify the client finished message, send our finished message and
//!     decrypt the data channel.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::account_db::{safe_reason, GatewayDb};
use crate::config::Config;
use crate::handshake::{self, ServerKey, SessionKeys};
use crate::proto;
use crate::progress;
use crate::temp_team_state as tts;
use crate::unlock::{UnlockFacts, UnlockTables};
use crate::tasks::{self, TaskEngine, TaskState};

static SESSION: AtomicU64 = AtomicU64::new(0);

/// Quest task tables (data/tasks.json) and the per connection task state.
static TASK_ENGINE: std::sync::OnceLock<Option<TaskEngine>> = std::sync::OnceLock::new();

/// Story temp teams (data/tmp_teams.json): persistent id -> tmp team.
static TMP_TEAMS: std::sync::OnceLock<Option<crate::tmp_teams::TmpTeams>> = std::sync::OnceLock::new();

/// Map-entry temporary teams (data/map_teams.json): map id -> tmp team.
static MAP_TEAMS: std::sync::OnceLock<Option<crate::tmp_teams::MapTmpTeams>> = std::sync::OnceLock::new();

/// Unlock tables (data/unlock.json) for the feature/system unlock state.
static UNLOCK_TABLES: std::sync::OnceLock<Option<UnlockTables>> = std::sync::OnceLock::new();

/// Functional NPC positions (data/npcs.json): (id, map_id, pos, rot).
static NPCS: std::sync::OnceLock<Vec<(u64, u64, [i32; 3], [i32; 3])>> = std::sync::OnceLock::new();

fn load_npcs(data_dir: &std::path::Path) -> Vec<(u64, u64, [i32; 3], [i32; 3])> {
    let mut out = Vec::new();
    let Ok(s) = fs::read_to_string(data_dir.join("npcs.json")) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else {
        return out;
    };
    if let Some(arr) = v.get("npcs").and_then(|x| x.as_array()) {
        for n in arr {
            let id = n.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
            let map_id = n.get("map_id").and_then(|x| x.as_u64()).unwrap_or(0);
            let v3 = |k: &str| -> [i32; 3] {
                let a = n.get(k).and_then(|x| x.as_array());
                let g = |i: usize| {
                    a.and_then(|a| a.get(i)).and_then(|x| x.as_i64()).unwrap_or(0) as i32
                };
                [g(0), g(1), g(2)]
            };
            if id != 0 {
                out.push((id, map_id, v3("pos"), v3("rot")));
            }
        }
    }
    info!("npcs: {} loaded", out.len());
    out
}


fn unlock_read_path(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let name = if safe.is_empty() {
        "unlock_read.json".to_string()
    } else {
        format!("unlock_read_{safe}.json")
    };
    data_dir.join(name)
}

fn load_unlock_read(data_dir: &std::path::Path, account: &str) -> Vec<u32> {
    if crate::g3::db_mode_active() {
        return crate::g3::get_document("unlock_read")
            .and_then(|v| v.as_array().cloned())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64())
                    .filter_map(|n| u32::try_from(n).ok())
                    .collect()
            })
            .unwrap_or_default();
    }
    std::fs::read(unlock_read_path(data_dir, account))
        .ok()
        .and_then(|d| serde_json::from_slice::<Vec<u32>>(&d).ok())
        .unwrap_or_default()
}

fn save_unlock_read(data_dir: &std::path::Path, account: &str, read: &[u32]) {
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_document("unlock_read", serde_json::json!(read));
        return;
    }
    if let Ok(b) = serde_json::to_vec(read) {
        let _ = std::fs::write(unlock_read_path(data_dir, account), b);
    }
}


/// Write the current role state to data/progress.json.
fn save_progress(
    data_dir: &std::path::Path,
    account: &str,
    role_id: u64,
    role_gender: u64,
    role_name: &[u8],
    second_role_name: &[u8],
    role_named: bool,
    current_map: u64,
    task_state: &Option<TaskState>,
    items: &[(u32, u32)],
) {
    let p = progress::Progress {
        role_id: if role_id != 0 { role_id } else { ROLE_ID },
        gender: role_gender,
        role_name: String::from_utf8_lossy(role_name).to_string(),
        second_role_name: String::from_utf8_lossy(second_role_name).to_string(),
        named: role_named,
        map_id: current_map,
        task: task_state.as_ref().map(|t| progress::SavedTask {
            task_id: t.task_id,
            task_type: t.task_type,
            step_idx: t.step_idx,
            progress: t.progress.iter().map(|(k, v)| (*k, *v)).collect(),
            finished: t.finished.clone(),
        }),
        items: items.to_vec(),
    };
    p.save_for(data_dir, account);
}

/// (manifest id, 32-byte key) for every encrypted pak in the manifest.
static PAK_KEYS: std::sync::OnceLock<Vec<(i64, Vec<u8>)>> = std::sync::OnceLock::new();

/// Recovered P_SyncBattleDataSystem fight rows: (attribute_id, encoded
/// plaintext payload). Each request encrypts the rows with the context derived
/// from (role_id, world_id, attribute_id) in `battle_codec`, so any account
/// role id works.
static BATTLE_ROWS: std::sync::OnceLock<Vec<(u32, Vec<u8>)>> = std::sync::OnceLock::new();
/// Recovered rows as JSON objects, used to clone a sibling row when an exact
/// attribute id has not been recovered yet.
static BATTLE_TEMPLATES: std::sync::OnceLock<Vec<(u32, serde_json::Value)>> =
    std::sync::OnceLock::new();

fn load_battle_rows(data_dir: &std::path::Path) -> Vec<(u32, Vec<u8>)> {
    let rows = crate::battle_codec::load_rows(&data_dir.join("battle_attributes.json"));
    info!("battle rows: {} rows loaded", rows.len());
    rows
}

/// Deterministic per-account role id (10-digit, like the official ids).
fn role_id_for(account: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in account.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    1_000_000_000 + (h % 3_000_000_000)
}

/// Blueprint account-name rule (`tinsley_blueprint::util::is_safe_account`):
/// non-empty, at most 96 bytes, ASCII alphanumeric or '_' or '-'. Used so an
/// account name can never escape the data directory or differ between gate
/// and Blueprint.
pub(crate) fn is_safe_account_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Why a `CS_Account_Login` field-1 userid was rejected. Display contains only
/// the rejection kind and byte length, never the raw name bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoginAccountRejection {
    NonUtf8 { len: usize },
    UnsafeName { len: usize },
}

impl std::fmt::Display for LoginAccountRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonUtf8 { len } => write!(f, "userid is not valid UTF-8 (len={len})"),
            Self::UnsafeName { len } => write!(
                f,
                "unsafe account name (len={len}); must be 1..=96 ASCII alphanumeric, '_' or '-'"
            ),
        }
    }
}

/// True when a plaintext app frame carries CS_Account_Login credentials and
/// must never be written verbatim to a server log or app.log.
fn is_redacted_app_plaintext(pt: &[u8]) -> bool {
    matches!(
        proto::parse_envelope(pt),
        Some(env) if env.cmd == proto::CMD_CS_ACCOUNT_LOGIN
    )
}

/// Validate the `CS_Account_Login` field-1 userid before any account state is
/// touched. Pure (no I/O, no globals) so the handler can reject unsafe names
/// before assigning the account, registering mail push, updating the UDP
/// session, or loading/migrating progress.
pub(crate) fn validate_login_account(body: &[u8]) -> Result<String, LoginAccountRejection> {
    let fields = proto::parse_fields(body);
    let raw = proto::field_bytes(&fields, 1).unwrap_or(b"");
    let Ok(name) = std::str::from_utf8(raw) else {
        return Err(LoginAccountRejection::NonUtf8 { len: raw.len() });
    };
    if !is_safe_account_name(name) {
        return Err(LoginAccountRejection::UnsafeName { len: name.len() });
    }
    Ok(name.to_string())
}

/// Maximum accepted `CS_Account_Login` password bytes. The store's password
/// policy already caps valid passwords at 128 bytes; this is a protocol-level
/// guard against oversized frames. The value is never logged or formatted.
pub(crate) const LOGIN_PASSWORD_MAX_BYTES: usize = 256;

/// Why a `CS_Account_Login` field-2 password was rejected. Display contains
/// only the rejection kind and byte length, never the password bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoginPasswordRejection {
    Missing,
    NonUtf8 { len: usize },
    TooLong { len: usize },
}

impl std::fmt::Display for LoginPasswordRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(f, "password is missing or empty"),
            Self::NonUtf8 { len } => write!(f, "password is not valid UTF-8 (len={len})"),
            Self::TooLong { len } => write!(
                f,
                "password exceeds {} bytes (len={len})",
                LOGIN_PASSWORD_MAX_BYTES
            ),
        }
    }
}

/// Validate the `CS_Account_Login` field-2 password bytes for G2 database
/// mode: non-empty, valid UTF-8, bounded length. Pure (no I/O) and safe for
/// logging rejections (never includes the password).
pub(crate) fn validate_login_password(body: &[u8]) -> Result<String, LoginPasswordRejection> {
    let fields = proto::parse_fields(body);
    let raw = proto::field_bytes(&fields, 2).unwrap_or(b"");
    if raw.is_empty() {
        return Err(LoginPasswordRejection::Missing);
    }
    if raw.len() > LOGIN_PASSWORD_MAX_BYTES {
        return Err(LoginPasswordRejection::TooLong { len: raw.len() });
    }
    let Ok(password) = std::str::from_utf8(raw) else {
        return Err(LoginPasswordRejection::NonUtf8 { len: raw.len() });
    };
    if password.is_empty() {
        return Err(LoginPasswordRejection::Missing);
    }
    Ok(password.to_string())
}

/// Task/quest reward drops (data/drops.json): drop_id -> fixed items.
/// World collectible objects: uniq id -> reward drop ids (data/collection.json).
/// Achievement table from the client data (data/achievements.json).
static ACH_ENGINE: std::sync::OnceLock<crate::achievements::Engine> = std::sync::OnceLock::new();

/// Item show type per item id (data/items.json, from p_itemtable ShowType).
static ITEM_SHOW: std::sync::OnceLock<std::collections::HashMap<u32, u32>> = std::sync::OnceLock::new();

/// Item rarity per item id (data/items.json, from p_itemtable Rare).
static ITEM_RARE: std::sync::OnceLock<std::collections::HashMap<u32, u32>> = std::sync::OnceLock::new();

fn load_item_rare(data_dir: &std::path::Path) -> std::collections::HashMap<u32, u32> {
    let mut out = std::collections::HashMap::new();
    if let Ok(raw) = std::fs::read(data_dir.join("items.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(obj) = v.as_object() {
                for (k, e) in obj {
                    if let Ok(id) = k.parse::<u32>() {
                        if let Some(r) = e.get("rare").and_then(|x| x.as_u64()) {
                            out.insert(id, r as u32);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Motive item ids (data/motives.json, from c_motivetable).
static MOTIVE_IDS: std::sync::OnceLock<std::collections::HashSet<u32>> = std::sync::OnceLock::new();

fn load_motive_ids(data_dir: &std::path::Path) -> std::collections::HashSet<u32> {
    let mut out = std::collections::HashSet::new();
    if let Ok(raw) = std::fs::read(data_dir.join("motives.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(arr) = v.as_array() {
                for x in arr {
                    if let Some(n) = x.as_u64() {
                        out.insert(n as u32);
                    }
                }
            }
        }
    }
    out
}

/// World object -> map block id (data/collection.json world[uniq].block).
static COLLECT_BLOCK: std::sync::OnceLock<std::collections::HashMap<u64, u64>> = std::sync::OnceLock::new();

fn load_collect_block(data_dir: &std::path::Path) -> std::collections::HashMap<u64, u64> {
    let mut out = std::collections::HashMap::new();
    if let Ok(raw) = std::fs::read(data_dir.join("collection.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(w) = v.get("world").and_then(|x| x.as_object()) {
                for (k, e) in w {
                    if let (Ok(u), Some(b)) = (k.parse::<u64>(), e.get("block").and_then(|x| x.as_u64())) {
                        if b != 0 {
                            out.insert(u, b);
                        }
                    }
                }
            }
        }
    }
    out
}


fn load_item_show(data_dir: &std::path::Path) -> std::collections::HashMap<u32, u32> {
    let mut out = std::collections::HashMap::new();
    if let Ok(raw) = std::fs::read(data_dir.join("items.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(obj) = v.as_object() {
                for (k, e) in obj {
                    if let Ok(id) = k.parse::<u32>() {
                        if let Some(st) = e.get("show_type").and_then(|x| x.as_u64()) {
                            out.insert(id, st as u32);
                        }
                    }
                }
            }
        }
    }
    out
}


static COLLECT: std::sync::OnceLock<std::collections::HashMap<u64, Vec<u32>>> =
    std::sync::OnceLock::new();

/// Collection template cfg (11010, 12010, chest templates, ...) -> drop ids.
static COLLECT_CFG_DROPS: std::sync::OnceLock<std::collections::HashMap<u64, Vec<u32>>> =
    std::sync::OnceLock::new();

fn load_collection_cfg_drops(data_dir: &std::path::Path) -> std::collections::HashMap<u64, Vec<u32>> {
    let mut out = std::collections::HashMap::new();
    if let Ok(raw) = std::fs::read(data_dir.join("collection.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(c) = v.get("collection").and_then(|x| x.as_object()) {
                for (k, e) in c {
                    if let Ok(cfg) = k.parse::<u64>() {
                        let drops: Vec<u32> = e
                            .get("drops")
                            .and_then(|d| d.as_array())
                            .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect())
                            .unwrap_or_default();
                        if !drops.is_empty() {
                            out.insert(cfg, drops);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Runtime collection data (data/collection.json): world object templates and
/// positions, container drop groups and container scatter distances.
#[derive(Clone, Debug)]
struct CollectWorld {
    template: u32,
    block: u64,
    drops: Vec<u32>,
    pos: [i64; 3],
    dir: f64,
    /// P_WorldCollectObjTable unlock gate: 0 = always available, 1 = win battle
    /// with battle_play_id == unlock_param (official 104039 case).
    unlock_type: u32,
    unlock_param: u64,
}

#[derive(Clone, Debug, Default)]
struct CollectRuntime {
    world: HashMap<u64, CollectWorld>,
    /// container drop group -> [(child group index, child cfg, weight)]
    groups: HashMap<u32, Vec<(u32, u32, u32)>>,
    /// collection template cfg -> scatter distance
    scatter: HashMap<u32, f64>,
    /// collection template cfg -> AutoDestroy (completed state 3 vs 2)
    auto_destroy: HashMap<u32, bool>,
    /// collection template cfg -> resettable maze/radar board from P_CollectionTable
    reset: HashMap<u32, bool>,
}

static COLLECT_RUNTIME: std::sync::OnceLock<CollectRuntime> = std::sync::OnceLock::new();

fn load_collect_runtime(data_dir: &std::path::Path) -> CollectRuntime {
    let mut out = CollectRuntime::default();
    let Ok(raw) = std::fs::read(data_dir.join("collection.json")) else {
        return out;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return out;
    };
    if let Some(w) = v.get("world").and_then(|x| x.as_object()) {
        for (k, e) in w {
            let Ok(uniq) = k.parse::<u64>() else { continue };
            let pos_v = e.get("pos").and_then(|p| p.as_array());
            let coord = |i: usize| -> i64 {
                pos_v
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_f64())
                    .map(|f| f.round() as i64)
                    .unwrap_or(0)
            };
            out.world.insert(
                uniq,
                CollectWorld {
                    template: e.get("template").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    block: e.get("block").and_then(|x| x.as_u64()).unwrap_or(0),
                    drops: e
                        .get("drops")
                        .and_then(|x| x.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect())
                        .unwrap_or_default(),
                    pos: [coord(0), coord(1), coord(2)],
                    dir: e.get("dir").and_then(|x| x.as_f64()).unwrap_or(0.0),
                    unlock_type: e.get("unlock_type").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    unlock_param: e.get("unlock_param").and_then(|x| x.as_u64()).unwrap_or(0),
                },
            );
        }
    }
    if let Some(g) = v.get("drop_groups").and_then(|x| x.as_object()) {
        for (k, arr) in g {
            let Ok(gid) = k.parse::<u32>() else { continue };
            let mut list = Vec::new();
            if let Some(a) = arr.as_array() {
                for it in a {
                    let grp = it.get("group").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let cfg = it.get("cfg").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let wt = it.get("weight").and_then(|x| x.as_u64()).unwrap_or(100) as u32;
                    if cfg != 0 {
                        list.push((grp, cfg, wt.max(1)));
                    }
                }
            }
            out.groups.insert(gid, list);
        }
    }
    if let Some(m) = v.get("collection_meta").and_then(|x| x.as_object()) {
        for (k, e) in m {
            if let Ok(cfg) = k.parse::<u32>() {
                let sc = e.get("scatter").and_then(|x| x.as_f64()).unwrap_or(45.0);
                out.scatter.insert(cfg, sc);
                let ad = e.get("auto_destroy").and_then(|x| x.as_u64()).unwrap_or(0) != 0;
                out.auto_destroy.insert(cfg, ad);
                // Only the explicit authored reset flag from collection meta
                // may reset a completed object. Category/radar fallback caused
                // normal chests 107002 (template 201) and 108003 (template 202)
                // to be re-enabled on reconnect (tester5 Session 2).
                let reset = e.get("reset").and_then(|x| x.as_bool()).unwrap_or(false);
                out.reset.insert(cfg, reset);
            }
        }
    }
    out
}

fn unlock_task_collection_step(
    data_dir: &std::path::Path,
    account: &str,
    step_id: u64,
    frames: &mut Vec<(u32, Vec<u8>)>,
) {
    if step_id == 0 {
        return;
    }
    let Some(rt) = COLLECT_RUNTIME.get() else { return };
    let mut cst = load_collect_state(data_dir, account);
    let mut newly: Vec<u64> = Vec::new();
    for (&w_uid, w) in &rt.world {
        if w.unlock_type == 2
            && w.unlock_param == step_id
            && !cst.unlocked_world.contains(&w_uid)
        {
            cst.unlocked_world.push(w_uid);
            newly.push(w_uid);
        }
    }
    if newly.is_empty() {
        return;
    }
    newly.sort_unstable();
    save_collect_state(data_dir, account, &cst);
    frames.push((
        proto::CMD_SC_COLLECTION_DATA_NTF,
        proto::sc_collection_reset_list_ntf(&newly, 1),
    ));
}

/// Return the official completed CollectionStatus for a template:
/// AutoDestroy templates disappear (3=DESTROYED); persistent ones stay in the
/// world in the collected-visible state (2=COLLECTED).
fn collect_completed_status(rt: &CollectRuntime, cfg: u32, fallback: u32) -> u32 {
    if rt.auto_destroy.get(&cfg).copied().unwrap_or(fallback == 3) {
        3
    } else {
        2
    }
}

/// Remove a completed resettable maze/radar board and its dynamic children
/// from persisted collection state, remembering which child cfgs already paid
/// their one-time reward so a replay cannot double-pay. Returns the removed
/// dynamic child uniq ids so the caller can send delete_uid notifications.
fn purge_resettable_maze_parent(cst: &mut CollectState, parent_uniq: u64) -> Vec<u64> {
    let children: Vec<CollectItem> = cst
        .items
        .iter()
        .filter(|it| it.from_id == parent_uniq)
        .cloned()
        .collect();
    let mut claimed = cst
        .maze_claimed
        .get(&parent_uniq.to_string())
        .cloned()
        .unwrap_or_default();
    let mut remove: Vec<u64> = vec![parent_uniq];
    let mut removed_children: Vec<u64> = Vec::new();
    for ch in &children {
        let has_drop = COLLECT_CFG_DROPS
            .get()
            .and_then(|m| m.get(&(ch.cfg as u64)))
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        if (ch.status >= 2 || ch.rewarded) && has_drop && !claimed.contains(&ch.cfg) {
            claimed.push(ch.cfg);
        }
        remove.push(ch.uniq);
        if ch.uniq >= 1_000_000_000 {
            removed_children.push(ch.uniq);
        }
    }
    cst.maze_claimed.insert(parent_uniq.to_string(), claimed);
    cst.items.retain(|it| !remove.contains(&it.uniq));
    removed_children
}

/// Normalize persisted collection state before the 20101 list: completed
/// resettable maze/radar boards are dropped so the client sees the fresh
/// world object and can spawn new movable children on the next 20102 operate.
/// Returns (static board ids reset to status 1, removed dynamic child ids) so
/// the handler can push official-style 20104 reset/delete notifications before
/// the 20101 reply; omission alone cannot restore a board already destroyed in
/// a running client session.
fn reset_completed_mazes_for_list(
    data_dir: &std::path::Path,
    account: &str,
    cst: &mut CollectState,
    rt: Option<&CollectRuntime>,
    requested_blocks: &[u64],
) -> (Vec<u64>, Vec<u64>) {
    let Some(rt) = rt else { return (Vec::new(), Vec::new()) };
    let mut parents: Vec<u64> = Vec::new();
    for it in cst.items.iter() {
        if it.from_id == 0
            && it.status >= 2
            && (requested_blocks.is_empty() || requested_blocks.contains(&it.block))
            && rt.reset.get(&it.cfg).copied().unwrap_or(false)
        {
            // A board keeps status 3 from the moment it spawns its movable
            // children; only reset it once every child is completed (no active
            // child remains), otherwise a map switch/relog would discard an
            // in-progress puzzle.
            let active_child = cst
                .items
                .iter()
                .any(|ch| ch.from_id == it.uniq && ch.status < 2);
            if !active_child {
                parents.push(it.uniq);
            }
        }
    }
    if parents.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut delete_children = Vec::new();
    for p in &parents {
        delete_children.extend(purge_resettable_maze_parent(cst, *p));
    }
    save_collect_state(data_dir, account, cst);
    (parents, delete_children)
}

/// Persisted per-account collection objects (spawned container children,
/// opened chests and collected items). Keeping these lets 20101 restore the
/// world after relog and prevents duplicate rewards on re-open.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default)]
struct CollectItem {
    uniq: u64,
    cfg: u32,
    status: u32,
    status_time: u64,
    block: u64,
    loc: [i64; 3],
    from_id: u64,
    from_loc: Option<[i64; 3]>,
    #[serde(default)]
    rewarded: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default)]
struct CollectState {
    next_id: u64,
    items: Vec<CollectItem>,
    /// Maze/radar board uniq -> child cfgs whose one-time reward was already
    /// paid before the board was reset for replay.
    #[serde(default)]
    maze_claimed: HashMap<String, Vec<u32>>,
    /// World collection object uniq ids unlocked by a configured battle win
    /// (P_WorldCollectObjTable unlock_type=1 + unlock_param battle_play_id).
    #[serde(default)]
    unlocked_world: Vec<u64>,
}

fn collect_world_unlocked(cst: &CollectState, uniq: u64, w: &CollectWorld) -> bool {
    w.unlock_type == 0 || cst.unlocked_world.contains(&uniq)
}

fn collect_state_path(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    data_dir.join(format!("collect_{safe}.json"))
}

fn load_collect_state(data_dir: &std::path::Path, account: &str) -> CollectState {
    let mut st = if crate::g3::db_mode_active() {
        crate::g3::get_document("collect")
            .and_then(|v| serde_json::from_value::<CollectState>(v).ok())
            .unwrap_or_default()
    } else {
        std::fs::read(collect_state_path(data_dir, account))
            .ok()
            .and_then(|b| serde_json::from_slice::<CollectState>(&b).ok())
            .unwrap_or_default()
    };
    if st.next_id < 1_000_000_000 {
        st.next_id = 1_000_000_000;
    }
    st
}

fn save_collect_state(data_dir: &std::path::Path, account: &str, st: &CollectState) {
    if crate::g3::db_mode_active() {
        if let Ok(v) = serde_json::to_value(st) {
            let _ = crate::g3::set_document("collect", v);
        }
        return;
    }
    let _ = std::fs::write(collect_state_path(data_dir, account), serde_json::to_vec(st).unwrap_or_default());
}

/// Per-account persisted InteractStateData (22502-22507). The client keeps
/// maze/puzzle completion in InteractStateData with type Puzzle=0 and
/// inst_id = PuzzleInstanceUID / 100; without replaying it in 22503 a solved
/// static puzzle comes back unsolved after relog. Reset-point interact state
/// (type 1) rides the same table.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct InteractStateEntry {
    ty: u32,
    inst_id: u64,
    state: u32,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default)]
struct InteractStateStore {
    items: Vec<InteractStateEntry>,
}

fn interact_state_path(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    data_dir.join(format!("interact_{safe}.json"))
}

fn load_interact_state(data_dir: &std::path::Path, account: &str) -> InteractStateStore {
    if crate::g3::db_mode_active() {
        return crate::g3::get_document("interact")
            .and_then(|v| serde_json::from_value::<InteractStateStore>(v).ok())
            .unwrap_or_default();
    }
    std::fs::read(interact_state_path(data_dir, account))
        .ok()
        .and_then(|b| serde_json::from_slice::<InteractStateStore>(&b).ok())
        .unwrap_or_default()
}

fn save_interact_state(data_dir: &std::path::Path, account: &str, st: &InteractStateStore) {
    if crate::g3::db_mode_active() {
        if let Ok(v) = serde_json::to_value(st) {
            let _ = crate::g3::set_document("interact", v);
        }
        return;
    }
    let _ = std::fs::write(
        interact_state_path(data_dir, account),
        serde_json::to_vec(st).unwrap_or_default(),
    );
}

fn interact_state_set(
    data_dir: &std::path::Path,
    account: &str,
    ty: u32,
    inst_id: u64,
    state: u32,
) {
    let mut st = load_interact_state(data_dir, account);
    if let Some(e) = st
        .items
        .iter_mut()
        .find(|e| e.ty == ty && e.inst_id == inst_id)
    {
        e.state = state;
    } else {
        st.items.push(InteractStateEntry { ty, inst_id, state });
    }
    save_interact_state(data_dir, account, &st);
}

fn interact_state_remove(
    data_dir: &std::path::Path,
    account: &str,
    ty: u32,
    inst_id: u64,
) {
    let mut st = load_interact_state(data_dir, account);
    let before = st.items.len();
    st.items.retain(|e| !(e.ty == ty && e.inst_id == inst_id));
    if st.items.len() != before {
        save_interact_state(data_dir, account, &st);
    }
}

/// Per-account NPC interact records (24500-24503): started(1)/finished(2)
/// states for configured dispatch NPCs (shopkeepers, quest NPCs and service
/// NPCs). The client suppresses duplicate reports in RequestingStatesMap until
/// a matching trigger response with the record arrives, so echoing and
/// persisting the final state is required for interactions to stay available.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct NpcInteractRecord {
    npc_id: u64,
    interact_state: u32,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default)]
struct NpcInteractStore {
    #[serde(default)]
    records: Vec<NpcInteractRecord>,
}

fn npc_interact_path(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    data_dir.join(format!("npc_interact_{safe}.json"))
}

fn load_npc_interact_records(data_dir: &std::path::Path, account: &str) -> NpcInteractStore {
    if crate::g3::db_mode_active() {
        return crate::g3::get_document("npc_interact")
            .and_then(|v| serde_json::from_value::<NpcInteractStore>(v).ok())
            .unwrap_or_default();
    }
    std::fs::read(npc_interact_path(data_dir, account))
        .ok()
        .and_then(|b| serde_json::from_slice::<NpcInteractStore>(&b).ok())
        .unwrap_or_default()
}

fn set_npc_interact_record(
    data_dir: &std::path::Path,
    account: &str,
    npc_id: u64,
    state: u32,
) {
    let mut st = load_npc_interact_records(data_dir, account);
    if let Some(r) = st.records.iter_mut().find(|r| r.npc_id == npc_id) {
        r.interact_state = state;
    } else {
        st.records.push(NpcInteractRecord {
            npc_id,
            interact_state: state,
        });
    }
    if crate::g3::db_mode_active() {
        if let Ok(v) = serde_json::to_value(&st) {
            let _ = crate::g3::set_document("npc_interact", v);
        }
        return;
    }
    let _ = std::fs::write(
        npc_interact_path(data_dir, account),
        serde_json::to_vec(&st).unwrap_or_default(),
    );
}

fn collect_pick_child(list: &[(u32, u32, u32)], group: u32, seed: u64) -> Option<u32> {
    let cand: Vec<&(u32, u32, u32)> = list.iter().filter(|(g, _, _)| *g == group).collect();
    if cand.is_empty() {
        return None;
    }
    let total: u64 = cand.iter().map(|(_, _, w)| *w as u64).sum();
    let mut r = seed % total.max(1);
    for &(_, cfg, w) in cand.iter().copied() {
        if r < w as u64 {
            return Some(cfg);
        }
        r -= w as u64;
    }
    Some(cand[0].1)
}

/// Subregion -> exposed monster groups with their weighted battle lists
/// (data/expose.json, built from p_subregionnpcgroup and p_npcgroupenterbattle).
type ExposeMap = HashMap<u64, Vec<(u64, Vec<(u64, u32)>)>>;

static EXPOSE: std::sync::OnceLock<ExposeMap> = std::sync::OnceLock::new();

fn load_expose(data_dir: &std::path::Path) -> ExposeMap {
    let mut out: ExposeMap = HashMap::new();
    if let Ok(raw) = std::fs::read(data_dir.join("expose.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(obj) = v.as_object() {
                for (k, groups) in obj {
                    let Ok(sub) = k.parse::<u64>() else { continue };
                    let mut list: Vec<(u64, Vec<(u64, u32)>)> = Vec::new();
                    if let Some(arr) = groups.as_array() {
                        for g in arr {
                            let gid = g.get(0).and_then(|x| x.as_u64()).unwrap_or(0);
                            let mut battles: Vec<(u64, u32)> = Vec::new();
                            if let Some(bs) = g.get(1).and_then(|x| x.as_array()) {
                                for b in bs {
                                    let bid = b.get(0).and_then(|x| x.as_u64()).unwrap_or(0);
                                    let wt = b.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                                    if bid != 0 {
                                        battles.push((bid, wt));
                                    }
                                }
                            }
                            if gid != 0 {
                                list.push((gid, battles));
                            }
                        }
                    }
                    out.insert(sub, list);
                }
            }
        }
    }
    info!("expose: {} subregions loaded", out.len());
    out
}

fn load_collection(data_dir: &std::path::Path) -> std::collections::HashMap<u64, Vec<u32>> {
    let mut out = std::collections::HashMap::new();
    if let Ok(raw) = std::fs::read(data_dir.join("collection.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(w) = v.get("world").and_then(|x| x.as_object()) {
                for (k, e) in w {
                    if let Ok(uniq) = k.parse::<u64>() {
                        let drops: Vec<u32> = e
                            .get("drops")
                            .and_then(|d| d.as_array())
                            .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect())
                            .unwrap_or_default();
                        if !drops.is_empty() {
                            out.insert(uniq, drops);
                        }
                    }
                }
            }
        }
    }
    out
}

static DROPS: std::sync::OnceLock<std::collections::HashMap<u32, Vec<(u32, u32)>>> =
    std::sync::OnceLock::new();

fn load_drops(data_dir: &std::path::Path) -> std::collections::HashMap<u32, Vec<(u32, u32)>> {
    let mut out = std::collections::HashMap::new();
    let Ok(s) = fs::read_to_string(data_dir.join("drops.json")) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else {
        return out;
    };
    if let Some(obj) = v.as_object() {
        for (k, d) in obj {
            let Ok(id) = k.parse::<u32>() else { continue };
            let mut fixed = Vec::new();
            if let Some(arr) = d.get("fixed").and_then(|x| x.as_array()) {
                for it in arr {
                    let item = it.get(0).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let cnt = it.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    if item != 0 && cnt != 0 {
                        fixed.push((item, cnt));
                    }
                }
            }
            if !fixed.is_empty() {
                out.insert(id, fixed);
            }
        }
    }
    info!("drops: {} reward drops loaded", out.len());
    out
}

/// Add a drop's fixed items to the bag and return the notification frames
/// (item bag change + award show popup). Source reason 9 = ENM_ITEM_CHANGE_TASK.
/// Frames for GES_AddItemCount (67) when items enter the bag.
/// Re-checks the state-based achievement events (same idea as Lunaria's
/// ProgressionHooks reconcile): PlayerLv = team level, WorldLv = world level,
/// RoleLvUp = number of characters whose level is at least the arg threshold.
/// Fires the per-step achievement event (GES_TaskStep, subtype 5) for each
/// task step id the engine just completed.
#[derive(Default)]
struct GuideStore {
    guides: std::collections::BTreeMap<u32, (u32, bool, bool)>,
    events: std::collections::BTreeMap<u32, String>,
    rewarded: std::collections::BTreeSet<u32>,
}

fn hex_of(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn unhex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < b.len() {
        let hi = (b[i] as char).to_digit(16);
        let lo = (b[i + 1] as char).to_digit(16);
        if let (Some(h), Some(l)) = (hi, lo) {
            out.push(((h << 4) | l) as u8);
        }
        i += 2;
    }
    out
}

fn load_guide_store(data_dir: &std::path::Path, account: &str) -> GuideStore {
    let db = crate::g3::db_mode_active();
    let raw_value = if db {
        crate::g3::get_document("guide")
    } else {
        std::fs::read(data_dir.join(format!("guide_{account}.json")))
            .ok()
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    };
    let mut out = GuideStore::default();
    if let Some(v) = raw_value {
        {
            if let Some(g) = v.get("guides").and_then(|x| x.as_object()) {
                for (k, e) in g {
                    if let Ok(id) = k.parse::<u32>() {
                        let step = e.get("step").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let st = e.get("started").and_then(|x| x.as_bool()).unwrap_or(false);
                        let cp = e.get("complete").and_then(|x| x.as_bool()).unwrap_or(false);
                        out.guides.insert(id, (step, st, cp));
                    }
                }
            }
            if let Some(ev) = v.get("events").and_then(|x| x.as_object()) {
                for (k, e) in ev {
                    if let Ok(id) = k.parse::<u32>() {
                        if let Some(sv) = e.as_str() {
                            out.events.insert(id, sv.to_string());
                        }
                    }
                }
            }
            if let Some(rew) = v.get("rewarded").and_then(|x| x.as_array()) {
                for id in rew.iter().filter_map(|x| x.as_u64()) {
                    out.rewarded.insert(id as u32);
                }
            }
        }
    }
    out
}

fn save_guide_store(data_dir: &std::path::Path, account: &str, st: &GuideStore) {
    let mut guides = serde_json::Map::new();
    for (id, entry) in &st.guides {
        guides.insert(id.to_string(), serde_json::json!({"step": entry.0, "started": entry.1, "complete": entry.2}));
    }
    let mut events = serde_json::Map::new();
    for (id, blob) in &st.events {
        events.insert(id.to_string(), serde_json::Value::String(blob.clone()));
    }
    let rewarded: Vec<u32> = st.rewarded.iter().copied().collect();
    let v = serde_json::json!({"guides": guides, "events": events, "rewarded": rewarded});
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_document("guide", v);
        return;
    }
    let _ = std::fs::write(data_dir.join(format!("guide_{account}.json")), v.to_string());
}

/// Per-account world unlocks the client reads from SC_Fin_Enter_Map (10016):
/// savepoints, the current savepoint and the unlocked teleport points.
#[derive(Default, Clone)]
struct WorldState {
    savepoints: Vec<u64>,
    current_savepoint: u64,
    /// Last host (non-instance) current savepoint. Instance-zone savepoints
    /// (e.g. 17020017) may become `current_savepoint` while the player is in
    /// a scripted instance, but must not erase the host savepoint restored on
    /// exit (official 1797997335: 213001001001 -> 100001001001 restores
    /// 12020016).
    host_current_savepoint: u64,
    teleports: Vec<u64>,
    /// Last valid host (non-instance) map/sub-region seen over UDP 20002.
    host_map_id: u64,
    host_pos: [i32; 3],
    /// Instance map the session is currently inside (0 outside instances).
    /// While non-zero, UDP location syncs must not overwrite the host position
    /// with instance-local coordinates.
    active_instance_map: u64,
    /// Discovered sub-regions, in first-visit order (from UDP CS_LocationSync).
    discovered_subregions: Vec<u64>,
}

fn load_world_state(data_dir: &std::path::Path, account: &str) -> WorldState {
    let mut out = WorldState::default();
    let raw_value = if crate::g3::db_mode_active() {
        crate::g3::get_document("world")
    } else {
        std::fs::read(data_dir.join(format!("world_{account}.json")))
            .ok()
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    };
    if let Some(v) = raw_value {
        {
            let arr = |key: &str| -> Vec<u64> {
                v.get(key)
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
                    .unwrap_or_default()
            };
            out.savepoints = arr("savepoints");
            out.teleports = arr("teleports");
            out.current_savepoint = v
                .get("current_savepoint")
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            out.host_current_savepoint = v
                .get("host_current_savepoint")
                .and_then(|x| x.as_u64())
                .unwrap_or_else(|| {
                    if is_instance_savepoint_id(out.current_savepoint) {
                        0
                    } else {
                        out.current_savepoint
                    }
                });
            out.active_instance_map = v
                .get("active_instance_map")
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            out.host_map_id = v
                .get("host_map_id")
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            let pos = |key: &str| -> [i32; 3] {
                let p = v.get(key).and_then(|x| x.as_array());
                let get = |i: usize| -> i32 {
                    p.and_then(|a| a.get(i))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0) as i32
                };
                [get(0), get(1), get(2)]
            };
            out.host_pos = pos("host_pos");
            out.discovered_subregions = arr("discovered_subregions");
        }
    }
    out
}

fn save_world_state(data_dir: &std::path::Path, account: &str, w: &WorldState) {
    let v = serde_json::json!({
        "savepoints": w.savepoints,
        "current_savepoint": w.current_savepoint,
        "host_current_savepoint": w.host_current_savepoint,
        "teleports": w.teleports,
        "host_map_id": w.host_map_id,
        "host_pos": w.host_pos,
        "active_instance_map": w.active_instance_map,
        "discovered_subregions": w.discovered_subregions,
    });
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_document("world", v);
        return;
    }
    let _ = std::fs::write(data_dir.join(format!("world_{account}.json")), v.to_string());
}

/// Static C_MapRegionInfo_SP / C_RegionData mapping shipped by the client:
/// sub-region id = region id * 1000 + local index.
fn region_for_subregion(sub: u64) -> Option<u32> {
    let region = sub / 1000;
    if matches!(region, 100_001_001 | 100_001_002 | 100_001_004) && sub % 1000 != 0 {
        Some(region as u32)
    } else {
        None
    }
}

fn is_instance_map(map_id: u64, map_type: u32) -> bool {
    // 212 (Mind Palace) and 213 (Crime quest) are scripted instanced maps;
    // their saved current_map loses map_type on login, so recognize the ids
    // explicitly for world-context restoration and login repair.
    map_type == 2 || matches!(map_id, 212_001_001_001 | 213_001_001_001)
}

/// Instance-zone savepoint namespace (e.g. 17020017 for Crime map 213).
/// These may become the displayed `current_savepoint` inside a scripted
/// instance, but must not replace the host savepoint restored on exit.
fn is_instance_savepoint_id(id: u64) -> bool {
    id / 1_000_000 == 17
}

/// Update persisted world context for a map transition (10013/10015).
/// Entering an instance preserves the host savepoint/position; exiting to a
/// host map restores the saved host savepoint. Returns true when persisted
/// fields changed.
fn apply_map_transition_world(ws: &mut WorldState, map_id: u64, map_type: u32) -> bool {
    let instance = is_instance_map(map_id, map_type);
    let mut changed = false;
    if instance {
        if ws.active_instance_map != map_id {
            ws.active_instance_map = map_id;
            changed = true;
        }
        if ws.host_current_savepoint == 0
            && ws.current_savepoint != 0
            && !is_instance_savepoint_id(ws.current_savepoint)
        {
            ws.host_current_savepoint = ws.current_savepoint;
            changed = true;
        }
    } else {
        if ws.active_instance_map != 0 {
            ws.active_instance_map = 0;
            changed = true;
        }
        if ws.host_current_savepoint != 0 && ws.current_savepoint != ws.host_current_savepoint {
            ws.current_savepoint = ws.host_current_savepoint;
            changed = true;
        }
    }
    changed
}

static PENDING_SUBREGION_FRAMES: std::sync::OnceLock<
    std::sync::Mutex<HashMap<String, Vec<(u32, Vec<u8>)>>>,
> = std::sync::OnceLock::new();

fn pending_subregion_frames() -> &'static std::sync::Mutex<HashMap<String, Vec<(u32, Vec<u8>)>>> {
    PENDING_SUBREGION_FRAMES.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn queue_subregion_frame(account: &str, cmd: u32, body: Vec<u8>) {
    if account.is_empty() || crate::g3::process_db_mode() {
        // DB mode never queues unverified out-of-band unlock pushes; pending
        // UDP world updates are drained and committed inside a live session.
        return;
    }
    let mut map = pending_subregion_frames().lock().unwrap();
    let entry = map.entry(account.to_string()).or_default();
    if entry.len() < 64 {
        entry.push((cmd, body));
    }
}

fn take_pending_subregion_frames(account: &str) -> Vec<(u32, Vec<u8>)> {
    if crate::g3::process_db_mode() {
        return Vec::new();
    }
    pending_subregion_frames()
        .lock()
        .unwrap()
        .remove(account)
        .unwrap_or_default()
}

/// Bounded pending UDP location updates recorded by the async UDP task while
/// the process is in DB mode. The UDP task has no task-local G3 session, so it
/// must not read/write account state there; the next authenticated TCP command
/// drains these into the session cache and commits them before sending frames.
#[derive(Default, Clone)]
struct PendingUdpWorldUpdate {
    host_map_id: u64,
    host_pos: [i32; 3],
    subregions: Vec<u64>,
}

static PENDING_UDP_WORLD: std::sync::OnceLock<
    std::sync::Mutex<HashMap<String, PendingUdpWorldUpdate>>,
> = std::sync::OnceLock::new();

fn pending_udp_world() -> &'static std::sync::Mutex<HashMap<String, PendingUdpWorldUpdate>> {
    PENDING_UDP_WORLD.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn record_pending_udp_world(
    account: &str,
    map_id: u64,
    pos: [i32; 3],
    region: Option<u32>,
) {
    if account.is_empty() || map_id == 0 {
        return;
    }
    let mut map = pending_udp_world().lock().unwrap();
    let entry = map.entry(account.to_string()).or_default();
    entry.host_map_id = map_id;
    entry.host_pos = pos;
    if region.is_some() && !entry.subregions.contains(&map_id) && entry.subregions.len() < 32 {
        entry.subregions.push(map_id);
    }
}

/// Drain deferred UDP world updates into the active G3 session world document.
/// Returns unlock/update frames to be emitted only after the boundary commit.
fn drain_pending_udp_world(
    data_dir: &std::path::Path,
    account: &str,
) -> Vec<(u32, Vec<u8>)> {
    if !crate::g3::db_mode_active() || account.is_empty() {
        return Vec::new();
    }
    let Some(upd) = pending_udp_world().lock().unwrap().remove(account) else {
        return Vec::new();
    };
    let mut ws = load_world_state(data_dir, account);
    if upd.host_map_id != 0 && ws.active_instance_map == 0 {
        ws.host_map_id = upd.host_map_id;
        ws.host_pos = upd.host_pos;
    }
    let mut frames = Vec::new();
    for sub in upd.subregions {
        if !ws.discovered_subregions.contains(&sub) {
            ws.discovered_subregions.push(sub);
            if let Some(region) = region_for_subregion(sub) {
                frames.push((21204, proto::sc_unlock_sub_region_ntf(sub)));
                frames.push((21205, proto::sc_sub_region_update_ntf(region, sub, 1)));
                info!(
                    "drained udp location: new sub-region {sub} (region {region}) for {account}"
                );
            }
        }
    }
    save_world_state(data_dir, account, &ws);
    frames
}

// ---- newbie + activity task event engine ---------------------------------

#[derive(Clone)]
struct NewbieDef {
    id: u32,
    stage: u32,
    sub: u32,
    need: u32,
    args: Vec<String>,
    rewards: Vec<(u32, u32)>,
}

struct NewbieTables {
    stages: Vec<u32>,
    stage_rewards: HashMap<u32, Vec<(u32, u32)>>,
    newbies: Vec<NewbieDef>,
}

static NEWBIE_TABLES: std::sync::OnceLock<Option<NewbieTables>> = std::sync::OnceLock::new();

fn json_str_args(v: Option<&serde_json::Value>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .map(|x| match x {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_reward_list(v: Option<&serde_json::Value>) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if let Some(arr) = v.and_then(|x| x.as_array()) {
        for it in arr {
            if let Some(pair) = it.as_array() {
                let a = pair.get(0).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let b = pair.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if a != 0 && b != 0 {
                    out.push((a, b));
                }
            }
        }
    }
    out
}

fn load_newbie_tables(data_dir: &std::path::Path) -> Option<NewbieTables> {
    let raw = std::fs::read(data_dir.join("newbie.json")).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let mut stages = Vec::new();
    let mut stage_rewards = HashMap::new();
    if let Some(arr) = v.get("stages").and_then(|x| x.as_array()) {
        for st in arr {
            let id = st.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            if id != 0 {
                stages.push(id);
                stage_rewards.insert(id, parse_reward_list(st.get("rewards")));
            }
        }
    }
    let mut newbies = Vec::new();
    if let Some(arr) = v.get("newbies").and_then(|x| x.as_array()) {
        for n in arr {
            newbies.push(NewbieDef {
                id: n.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                stage: n.get("stage").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                sub: n.get("sub").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                need: n.get("need").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                args: json_str_args(n.get("args")),
                rewards: parse_reward_list(n.get("rewards")),
            });
        }
    }
    info!("newbie: {} stages, {} defs loaded", stages.len(), newbies.len());
    Some(NewbieTables { stages, stage_rewards, newbies })
}

#[derive(Clone)]
struct ActTaskDef {
    id: u32,
    sub: u32,
    need: u32,
    args: Vec<String>,
    rewards: Vec<(u32, u32)>,
}

static ACT_TASKS: std::sync::OnceLock<HashMap<u32, Vec<ActTaskDef>>> = std::sync::OnceLock::new();

fn load_activity_tasks(data_dir: &std::path::Path) -> HashMap<u32, Vec<ActTaskDef>> {
    let mut out: HashMap<u32, Vec<ActTaskDef>> = HashMap::new();
    let Ok(raw) = std::fs::read(data_dir.join("activity_tasks.json")) else {
        return out;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return out;
    };
    if let Some(acts) = v.get("activities").and_then(|x| x.as_object()) {
        for (k, a) in acts {
            let Ok(activity) = k.parse::<u32>() else { continue };
            let mut list = Vec::new();
            if let Some(arr) = a.get("tasks").and_then(|x| x.as_array()) {
                for t in arr {
                    list.push(ActTaskDef {
                        id: t.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        sub: t.get("sub").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        need: t.get("need").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        args: json_str_args(t.get("args")),
                        rewards: parse_reward_list(t.get("rewards")),
                    });
                }
            }
            out.insert(activity, list);
        }
    }
    info!("activity tasks: {} activities loaded", out.len());
    out
}

fn login_day_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    data_dir.join(format!("events_{account}.json"))
}

fn load_login_days(data_dir: &std::path::Path, account: &str) -> u32 {
    if crate::g3::db_mode_active() {
        return crate::g3::login_days_get().unwrap_or(0);
    }
    std::fs::read(login_day_file(data_dir, account))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("login_days").and_then(|x| x.as_u64()))
        .unwrap_or(0) as u32
}

fn touch_login_days(data_dir: &std::path::Path, account: &str) -> u32 {
    if crate::g3::db_mode_active() {
        let day_now = (now_secs() / 86_400) as u64;
        return crate::g3::login_days_touch(day_now).unwrap_or(0);
    }
    let day_now = (now_secs() / 86_400) as u64;
    let prev = std::fs::read(login_day_file(data_dir, account))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    let prev_day = prev
        .as_ref()
        .and_then(|v| v.get("day").and_then(|x| x.as_u64()))
        .unwrap_or(0);
    let prev_days = prev
        .as_ref()
        .and_then(|v| v.get("login_days").and_then(|x| x.as_u64()))
        .unwrap_or(0) as u32;
    if prev_day == day_now && prev_days > 0 {
        return prev_days;
    }
    let days = prev_days.saturating_add(1);
    let v = serde_json::json!({"day": day_now, "login_days": days});
    let _ = std::fs::write(login_day_file(data_dir, account), v.to_string());
    days
}

struct EventCtx<'a> {
    char_state: &'a HashMap<u64, (u32, u32)>,
    items: &'a [(u32, u32)],
    task_state: &'a Option<TaskState>,
    world: &'a WorldState,
    login_days: u32,
    house_count: u32,
    dungeon_finishes: &'a std::collections::BTreeMap<String, u32>,
}

fn event_task_done(st: &Option<TaskState>, task_id: u32) -> bool {
    st.as_ref()
        .map(|s| s.finished.iter().any(|(t, _)| *t == task_id))
        .unwrap_or(false)
}

fn event_step_done(engine: &TaskEngine, st: &Option<TaskState>, step_id: &str) -> bool {
    let Some(st) = st.as_ref() else { return false };
    if let Some(task) = engine.tables.task(st.task_id) {
        if let Some(pos) = task.steps.iter().position(|x| x == step_id) {
            if pos < st.step_idx {
                return true;
            }
        }
    }
    for (tid, _) in &st.finished {
        if let Some(task) = engine.tables.task(*tid) {
            if task.steps.iter().any(|x| x == step_id) {
                return true;
            }
        }
    }
    false
}

/// Limited GES_DungeonCount value for the authored rows: all of them have
/// NeedCount 1, so report completion when any listed dungeon id has a
/// persisted finish count, without guessing multi-arg aggregation.
fn dungeon_count_progress(
    args: &[String],
    finishes: &std::collections::BTreeMap<String, u32>,
) -> Option<u32> {
    let ids: Vec<&str> = args
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && s.parse::<u64>().is_ok())
        .collect();
    if ids.is_empty() {
        return None;
    }
    Some(u32::from(
        ids.iter()
            .any(|id| finishes.get(*id).copied().unwrap_or(0) > 0),
    ))
}

/// Selected metric for newbie rows driven by GES_DungeonCount (subtype 10).
/// Used to decide whether a committed dungeon finish actually changed the
/// event's own progress before pushing 10852.
fn newbie_dungeon_metric(
    tables: &NewbieTables,
    finishes: &std::collections::BTreeMap<String, u32>,
) -> Vec<(u32, u32)> {
    tables
        .newbies
        .iter()
        .filter(|d| d.sub == 10)
        .filter_map(|d| {
            dungeon_count_progress(&d.args, finishes)
                .map(|v| (d.id, v.min(d.need.max(1))))
        })
        .collect()
}

/// Progress value for the GlobalEventSub types tinsley can derive from state.
fn event_progress(sub: u32, args: &[String], ctx: &EventCtx) -> Option<u32> {
    match sub {
        1 => {
            let lvl = args
                .first()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(0);
            if lvl == 0 {
                return None;
            }
            Some(ctx.char_state.values().filter(|x| x.0 >= lvl).count() as u32)
        }
        2 => Some(1),
        3 => Some(account_level(ctx.task_state)),
        4 => {
            let tid = args.first().and_then(|s| s.trim().parse::<u32>().ok())?;
            Some(if event_task_done(ctx.task_state, tid) { 1 } else { 0 })
        }
        5 => {
            let sid = args.first()?;
            let engine = TASK_ENGINE.get().and_then(|o| o.as_ref())?;
            Some(if event_step_done(engine, ctx.task_state, sid) { 1 } else { 0 })
        }
        27 | 42 => {
            let id = args
                .first()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            if id == 0 {
                return None;
            }
            Some(if ctx.world.teleports.contains(&id) { 1 } else { 0 })
        }
        67 => {
            let iid = args.first().and_then(|s| s.trim().parse::<u32>().ok())?;
            Some(
                ctx.items
                    .iter()
                    .filter(|(i, _)| *i == iid)
                    .map(|(_, c)| *c)
                    .sum(),
            )
        }
        166 => {
            let st = args.first().and_then(|s| s.trim().parse::<u32>().ok())?;
            let cnt = ctx
                .items
                .iter()
                .filter(|(i, _)| {
                    ITEM_SHOW
                        .get()
                        .and_then(|m| m.get(i).copied())
                        == Some(st)
                })
                .map(|(_, c)| *c)
                .sum();
            Some(cnt)
        }
        138 => Some(ctx.login_days),
        // Phase Plan 104/105/304/405 (GES_DungeonCount): authored Args list the
        // dungeons that count (105 = Combat Training 201011-201016). Every
        // authored row has NeedCount 1, so the limited semantics are "any
        // listed dungeon has a persisted completion"; summing/aggregation for
        // a hypothetical NeedCount > 1 row is not inferred.
        10 => dungeon_count_progress(args, ctx.dungeon_finishes),
        // Phase Plan 103 (GES_AddHouseAny): authored NeedCount 2; official
        // 20503 purchases advanced 10852 progress. Count owned houses.
        29 => Some(ctx.house_count),
        _ => None,
    }
}

#[derive(Default, Clone)]
struct NewbieState {
    newbies: HashMap<u32, (u32, bool, bool)>,
    stages: HashMap<u32, (bool, bool)>,
}

fn newbie_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    data_dir.join(format!("newbie_{account}.json"))
}

fn load_newbie_state(data_dir: &std::path::Path, account: &str) -> NewbieState {
    let mut out = NewbieState::default();
    let raw_value = if crate::g3::db_mode_active() {
        crate::g3::get_document("newbie")
    } else {
        std::fs::read(newbie_file(data_dir, account))
            .ok()
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    };
    if let Some(v) = raw_value {
        {
            if let Some(nb) = v.get("newbies").and_then(|x| x.as_object()) {
                for (k, e) in nb {
                    if let Ok(id) = k.parse::<u32>() {
                        out.newbies.insert(
                            id,
                            (
                                e.get("progress").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                                e.get("finished").and_then(|x| x.as_bool()).unwrap_or(false),
                                e.get("claimed").and_then(|x| x.as_bool()).unwrap_or(false),
                            ),
                        );
                    }
                }
            }
            if let Some(sg) = v.get("stages").and_then(|x| x.as_object()) {
                for (k, e) in sg {
                    if let Ok(id) = k.parse::<u32>() {
                        out.stages.insert(
                            id,
                            (
                                e.get("unlocked").and_then(|x| x.as_bool()).unwrap_or(false),
                                e.get("claimed").and_then(|x| x.as_bool()).unwrap_or(false),
                            ),
                        );
                    }
                }
            }
        }
    }
    out
}

fn save_newbie_state(data_dir: &std::path::Path, account: &str, st: &NewbieState) {
    let mut nb = serde_json::Map::new();
    for (id, e) in &st.newbies {
        nb.insert(
            id.to_string(),
            serde_json::json!({"progress": e.0, "finished": e.1, "claimed": e.2}),
        );
    }
    let mut sg = serde_json::Map::new();
    for (id, e) in &st.stages {
        sg.insert(id.to_string(), serde_json::json!({"unlocked": e.0, "claimed": e.1}));
    }
    let v = serde_json::json!({"newbies": nb, "stages": sg});
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_document("newbie", v);
        return;
    }
    let _ = std::fs::write(newbie_file(data_dir, account), v.to_string());
}

fn newbie_reconcile(tables: &NewbieTables, st: &mut NewbieState, ctx: &EventCtx) {
    for d in &tables.newbies {
        let e = st.newbies.entry(d.id).or_insert((0, false, false));
        if let Some(val) = event_progress(d.sub, &d.args, ctx) {
            let p = val.min(d.need.max(1));
            if p > e.0 {
                e.0 = p;
            }
        }
        e.1 = d.need > 0 && e.0 >= d.need;
    }
    let mut prev_done = true;
    for (idx, sid) in tables.stages.iter().enumerate() {
        let e = st.stages.entry(*sid).or_insert((false, false));
        if idx == 0 || prev_done {
            e.0 = true;
        }
        let all_done = tables
            .newbies
            .iter()
            .filter(|n| n.stage == *sid)
            .all(|n| st.newbies.get(&n.id).map(|x| x.1).unwrap_or(false));
        prev_done = prev_done && e.0 && all_done;
    }
}

fn newbie_snapshot(
    tables: &NewbieTables,
    st: &NewbieState,
) -> (Vec<(u32, bool, bool)>, Vec<(u32, u64, bool, bool)>) {
    let stages = tables
        .stages
        .iter()
        .map(|sid| {
            let e = st.stages.get(sid).copied().unwrap_or((false, false));
            (*sid, e.0, e.1)
        })
        .collect();
    let newbies = tables
        .newbies
        .iter()
        .map(|d| {
            let e = st.newbies.get(&d.id).copied().unwrap_or((0, false, false));
            (d.id, e.0 as u64, e.1, e.2)
        })
        .collect();
    (stages, newbies)
}

fn newbie_sync_frame(
    data_dir: &std::path::Path,
    account: &str,
    ctx: &EventCtx,
) -> Option<(u32, Vec<u8>)> {
    let tables = NEWBIE_TABLES.get().and_then(|o| o.as_ref())?;
    let mut st = load_newbie_state(data_dir, account);
    let before_n = st.newbies.clone();
    let before_s = st.stages.clone();
    newbie_reconcile(tables, &mut st, ctx);
    let mut changed_n: Vec<(u32, u64, bool, bool)> = Vec::new();
    for d in &tables.newbies {
        let e = st.newbies.get(&d.id).copied().unwrap_or((0, false, false));
        let b = before_n.get(&d.id).copied().unwrap_or((0, false, false));
        if e.0 != b.0 || e.1 != b.1 {
            changed_n.push((d.id, e.0 as u64, e.1, e.2));
        }
    }
    let mut changed_s: Vec<(u32, bool, bool)> = Vec::new();
    for sid in &tables.stages {
        let e = st.stages.get(sid).copied().unwrap_or((false, false));
        let b = before_s.get(sid).copied().unwrap_or((false, false));
        if e.0 != b.0 {
            changed_s.push((*sid, e.0, e.1));
        }
    }
    save_newbie_state(data_dir, account, &st);
    if changed_n.is_empty() && changed_s.is_empty() {
        return None;
    }
    Some((
        proto::CMD_SC_NEWBIE_PROGRESS,
        proto::sc_newbie_progress(&changed_n, &changed_s),
    ))
}

fn acttask_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    data_dir.join(format!("acttask_{account}.json"))
}

fn load_acttask_state(
    data_dir: &std::path::Path,
    account: &str,
) -> HashMap<u32, (u32, bool, bool)> {
    let mut out = HashMap::new();
    let raw_value = if crate::g3::db_mode_active() {
        crate::g3::get_document("acttask")
    } else {
        std::fs::read(acttask_file(data_dir, account))
            .ok()
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    };
    if let Some(v) = raw_value {
        {
            if let Some(tasks) = v.get("tasks").and_then(|x| x.as_object()) {
                for (k, e) in tasks {
                    if let Ok(id) = k.parse::<u32>() {
                        out.insert(
                            id,
                            (
                                e.get("progress").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                                e.get("finished").and_then(|x| x.as_bool()).unwrap_or(false),
                                e.get("claimed").and_then(|x| x.as_bool()).unwrap_or(false),
                            ),
                        );
                    }
                }
            }
        }
    }
    out
}

fn save_acttask_state(
    data_dir: &std::path::Path,
    account: &str,
    st: &HashMap<u32, (u32, bool, bool)>,
) {
    let mut tasks = serde_json::Map::new();
    for (id, e) in st {
        tasks.insert(
            id.to_string(),
            serde_json::json!({"progress": e.0, "finished": e.1, "claimed": e.2}),
        );
    }
    let v = serde_json::json!({"tasks": tasks});
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_document("acttask", v);
        return;
    }
    let _ = std::fs::write(acttask_file(data_dir, account), v.to_string());
}

fn acttask_reconcile(
    defs: &[ActTaskDef],
    st: &mut HashMap<u32, (u32, bool, bool)>,
    ctx: &EventCtx,
) {
    for d in defs {
        let e = st.entry(d.id).or_insert((0, false, false));
        if !e.2 {
            if let Some(val) = event_progress(d.sub, &d.args, ctx) {
                let p = val.min(d.need.max(1));
                if p > e.0 {
                    e.0 = p;
                }
            }
        }
        e.1 = e.1 || (d.need > 0 && e.0 >= d.need);
    }
}

/// Adds a reward list through the progression reward service (UseType routing,
/// atomic save) and returns the client notifications.
fn grant_reward_list(
    items: &mut Vec<(u32, u32)>,
    wallet: &mut u64,
    pstate: &mut crate::progression::State,
    roster: &mut Vec<u32>,
    data_dir: &std::path::Path,
    account: &str,
    list: &[(u32, u32)],
    reason: u32,
) -> Vec<(u32, Vec<u8>)> {
    let mut frames = Vec::new();
    if let Some(tb) = crate::progression::tables() {
        crate::progression::grant_items(tb, pstate, items, roster, list, reason, 2, &mut frames);
    }
    *wallet = pstate.wallet(1);
    if let Err(e) = pstate.save(data_dir, account) {
        tracing::warn!("caller: progression save failed: {e}");
    }
    if let Err(e) = crate::progression::save_bag(data_dir, account, items) {
        tracing::warn!("caller: bag save failed: {e}");
    }
    let _ = crate::progression::save_roster_file(data_dir, account, roster);
    frames
}

/// Reward list encoded in server_target_type 1 actions (`"itemId#count"`,
/// optionally several `|`-separated entries).
fn task_server_reward_list(param: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for part in param.split(['|', ';', ',']) {
        let mut it = part.trim().split('#');
        let id = it.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
        let count = it.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(1);
        if id != 0 && count != 0 {
            out.push((id, count));
        }
    }
    out
}

/// True when an old save already holds the reward item (or its storage
/// equivalent: motive by motive_id, character by roster, currency by wallet)
/// so legacy recovery never duplicates what earlier server paths granted.
fn task_reward_present(
    tb: &crate::progression::Tables,
    pstate: &crate::progression::State,
    items: &[(u32, u32)],
    roster: &[u32],
    iid: u32,
) -> bool {
    let param = tb.item_param(iid).first().copied().unwrap_or(0);
    match tb.item_use_type(iid) {
        6 => param != 0 && roster.contains(&param),
        7 => pstate.motives.values().any(|m| m.motive_id == param),
        13 => pstate.equipment.values().any(|e| e.tid == param),
        9 => {
            let mt = tb
                .money_type_for_item(iid)
                .or_else(|| tb.item_param(iid).first().copied())
                .unwrap_or(1);
            pstate.wallet(mt) > 0
        }
        10 => pstate.team_level > 1 || pstate.team_exp > 0,
        _ => crate::progression::bag_count(items, iid) > 0,
    }
}

/// Authored task type for an action: prefer the task referenced by the
/// action's step, falling back to the action's own task_type metadata.
fn action_task_type(engine: &tasks::TaskEngine, action_id: u64) -> Option<u32> {
    let def = engine.tables.action(action_id)?;
    if let Ok(step_id) = def.step_id.trim().parse::<u64>() {
        if let Some(step) = engine.tables.step(step_id) {
            if let Some(task) = engine.tables.task(step.task_id) {
                return Some(task.task_type);
            }
        }
    }
    Some(def.task_type)
}

fn task_type_category(task_type: u32) -> &'static str {
    if task_type == tasks::QUEST_MAIN {
        tinsley_policy::CATEGORY_MAIN_QUEST
    } else {
        tinsley_policy::CATEGORY_SIDE_QUEST
    }
}

/// Execute the server-target reward of one completed task action (official
/// 1797940676 #999-1007: step 11002018 action 1100201800 grants motive
/// 12031001 with reason 10 and emits 20166 then 10217). Returns notification
/// frames and records the action id in the account claim ledger.
fn reward_task_server_action(
    engine: &tasks::TaskEngine,
    action_id: u64,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    data_dir: &std::path::Path,
    account: &str,
    missing_only: bool,
) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let Some(def) = engine.tables.action(action_id) else { return out };
    if def.server_target_type != 1 {
        return out;
    }
    let key = action_id.to_string();
    if pstate.task_rewards_claimed.iter().any(|x| x == &key) {
        return out;
    }
    let mut list = task_server_reward_list(&def.server_param1);
    if list.is_empty() {
        return out;
    }
    if missing_only {
        let Some(tb) = crate::progression::tables() else { return out };
        list.retain(|&(iid, _)| !task_reward_present(tb, pstate, items, roster, iid));
        if list.is_empty() {
            pstate.task_rewards_claimed.push(key);
            if let Err(e) = pstate.save(data_dir, account) {
                tracing::warn!("task reward ledger save failed: {e}");
            }
            return out;
        }
    }
    // Apply the active reward policy once, after missing-only filtering, so
    // a recovery retry can never multiply/duplicate what the ledger paid.
    let task_type = action_task_type(engine, action_id).unwrap_or(def.task_type);
    let category = task_type_category(task_type);
    let applied = crate::reward_policy::apply_reward_policy(
        data_dir,
        tinsley_policy::SOURCE_QUEST,
        category,
        &list,
    );
    if applied.policy_version > 0 {
        tracing::debug!(
            "task reward action {action_id} ({account}) policy v{} source={} category={}",
            applied.policy_version,
            tinsley_policy::SOURCE_QUEST,
            category
        );
    }
    list = applied.rewards;
    if list.is_empty() {
        pstate.task_rewards_claimed.push(key);
        if let Err(e) = pstate.save(data_dir, account) {
            tracing::warn!("task reward ledger save failed: {e}");
        }
        return out;
    }
    let Some(tb) = crate::progression::tables() else { return out };
    crate::progression::grant_items(tb, pstate, items, roster, &list, 10, 1, &mut out);
    // Persist granted payload before the receipt so a crash cannot leave a
    // claimed-but-unpaid reward (reconcile can safely re-check the ledger).
    let bag_ok = match crate::progression::save_bag(data_dir, account, items) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("task reward bag save failed: {e}");
            false
        }
    };
    if crate::progression::save_roster_file(data_dir, account, roster).is_err() {
        tracing::warn!("task reward roster save failed");
    }
    if bag_ok {
        pstate.task_rewards_claimed.push(key);
        if let Err(e) = pstate.save(data_dir, account) {
            tracing::warn!("task reward progression save failed: {e}");
        }
    }
    out
}

/// One-time recovery for older saves that passed server reward steps before
/// the reward handler existed (tester4 reached 11002033 without the first
/// Motive from step 11002018). Table-driven over every step earlier than the
/// current step of the active main task; grants each unclaimed reward once.
/// One-time idempotent recovery for case mutating actions on active parallel
/// tasks whose effects were skipped before the parallel case-action path
/// existed (7 unlock case, 8 grant authored clues, 34 complete task stage).
fn recover_missed_side_case_actions(
    engine: &tasks::TaskEngine,
    pstate: &mut crate::progression::State,
) -> usize {
    if crate::cases::catalog().is_none() {
        return 0;
    }
    let keys: Vec<String> = pstate.side_tasks.keys().cloned().collect();
    let mut recovered = 0usize;
    for key in keys {
        let Some(saved) = pstate.side_tasks.get(&key).cloned() else { continue };
        let ts = saved.to_state();
        let Some(task) = engine.tables.task(ts.task_id) else { continue };
        for (idx, sid) in task.steps.iter().enumerate() {
            if idx >= ts.step_idx {
                break;
            }
            if let Ok(step_id) = sid.parse::<u64>() {
                if let Some(step) = engine.tables.step(step_id) {
                    for aid in &step.actions {
                        if let Ok(a) = aid.parse::<u64>() {
                            if let Some(def) = engine.tables.action(a) {
                                if matches!(def.server_target_type, 7 | 8 | 34) {
                                    let before = format!("{:?}", pstate.case.unlocked_cases);
                                    if evaluate_case_action(pstate, def).is_ok() {
                                        let after = format!("{:?}", pstate.case.unlocked_cases);
                                        if before != after {
                                            recovered += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    recovered
}

fn recover_missed_parallel_rewards(
    engine: &tasks::TaskEngine,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    data_dir: &std::path::Path,
    account: &str,
) -> usize {
    let keys: Vec<String> = pstate.side_tasks.keys().cloned().collect();
    let mut action_ids: Vec<u64> = Vec::new();
    for key in keys {
        let Some(saved) = pstate.side_tasks.get(&key).cloned() else { continue };
        let ts = saved.to_state();
        let Some(task) = engine.tables.task(ts.task_id) else { continue };
        for (idx, sid) in task.steps.iter().enumerate() {
            if idx >= ts.step_idx {
                break;
            }
            if let Ok(step_id) = sid.parse::<u64>() {
                if let Some(step) = engine.tables.step(step_id) {
                    for aid in &step.actions {
                        if let Ok(a) = aid.parse::<u64>() {
                            if engine
                                .tables
                                .action(a)
                                .map(|d| d.server_target_type == 1)
                                .unwrap_or(false)
                            {
                                action_ids.push(a);
                            }
                        }
                    }
                }
            }
        }
    }
    action_ids.sort_unstable();
    action_ids.dedup();
    let mut recovered = 0usize;
    for aid in action_ids {
        let key = aid.to_string();
        if pstate.task_rewards_claimed.iter().any(|x| x == &key) {
            continue;
        }
        let frames = reward_task_server_action(
            engine,
            aid,
            pstate,
            items,
            roster,
            data_dir,
            account,
            true,
        );
        if !frames.is_empty() || pstate.task_rewards_claimed.iter().any(|x| x == &key) {
            recovered += 1;
            info!("recovered missed parallel task reward action {aid} for {account}");
        }
    }
    recovered
}

fn recover_missed_task_rewards(
    engine: &tasks::TaskEngine,
    st: &tasks::TaskState,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    data_dir: &std::path::Path,
    account: &str,
) -> usize {
    let Some(task) = engine.tables.task(st.task_id) else { return 0 };
    let mut action_ids: Vec<u64> = Vec::new();
    for (idx, sid) in task.steps.iter().enumerate() {
        if idx >= st.step_idx {
            break;
        }
        if let Ok(step_id) = sid.parse::<u64>() {
            if let Some(step) = engine.tables.step(step_id) {
                for aid in &step.actions {
                    if let Ok(a) = aid.parse::<u64>() {
                        if engine
                            .tables
                            .action(a)
                            .map(|d| d.server_target_type == 1)
                            .unwrap_or(false)
                        {
                            action_ids.push(a);
                        }
                    }
                }
            }
        }
    }
    let mut recovered = 0usize;
    for aid in action_ids {
        let key = aid.to_string();
        if pstate.task_rewards_claimed.iter().any(|x| x == &key) {
            continue;
        }
        let frames = reward_task_server_action(
            engine,
            aid,
            pstate,
            items,
            roster,
            data_dir,
            account,
            true,
        );
        if !frames.is_empty() || pstate.task_rewards_claimed.iter().any(|x| x == &key) {
            recovered += 1;
            info!("recovered missed task reward action {aid} for {account}");
        }
    }
    recovered
}

/// Grants a world-collection reward list through the shared progression
/// pipeline (handles stack items, currencies, team exp and characters) and
/// persists the account state before returning. Reason 12 = world collection.
fn collection_grant_list(
    drop_list: &[(u32, u32)],
    items: &mut Vec<(u32, u32)>,
    pstate: &mut crate::progression::State,
    roster: &mut Vec<u32>,
    data_dir: &std::path::Path,
    account: &str,
    extra: &mut Vec<(u32, Vec<u8>)>,
) -> bool {
    if drop_list.is_empty() {
        return false;
    }
    let Some(tb) = crate::progression::tables() else {
        return false;
    };
    let applied = crate::reward_policy::apply_reward_policy(
        data_dir,
        tinsley_policy::SOURCE_COLLECTION,
        tinsley_policy::CATEGORY_COLLECTION,
        drop_list,
    );
    if applied.policy_version > 0 {
        tracing::debug!(
            "collection reward policy v{} source={} category={}",
            applied.policy_version,
            tinsley_policy::SOURCE_COLLECTION,
            tinsley_policy::CATEGORY_COLLECTION
        );
    }
    if applied.rewards.is_empty() {
        return false;
    }
    crate::progression::grant_items(tb, pstate, items, roster, &applied.rewards, 12, 1, extra);
    if let Err(e) = pstate.save(data_dir, account) {
        tracing::warn!("collection: progression save failed: {e}");
    }
    if let Err(e) = crate::progression::save_bag(data_dir, account, items) {
        tracing::warn!("collection: bag save failed: {e}");
    }
    let _ = crate::progression::save_roster_file(data_dir, account, roster);
    true
}

#[derive(Default, Clone)]
struct MailState {
    claimed: Vec<u64>,
    deleted: Vec<u64>,
    delivered: Vec<u64>,
    /// Mail ids the client marked read (20602) or that were opened by a claim.
    /// Persisted in the same JSON file; older files without `read` load empty.
    read: Vec<u64>,
}

fn mail_state_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    data_dir.join(format!("mail_{account}.json"))
}

fn load_mail_state(data_dir: &std::path::Path, account: &str) -> MailState {
    let mut out = MailState::default();
    if crate::g3::db_mode_active() {
        if let Some(v) = crate::g3::get_mail_state() {
            let arr = |k: &str| -> Vec<u64> {
                v.get(k)
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
                    .unwrap_or_default()
            };
            out.claimed = arr("claimed");
            out.deleted = arr("deleted");
            out.delivered = arr("delivered");
            out.read = arr("read");
        }
        if out.claimed.is_empty() {
            out.claimed = load_claimed_mails(data_dir, account);
        }
        return out;
    }
    if let Ok(raw) = std::fs::read(mail_state_file(data_dir, account)) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
            let arr = |k: &str| -> Vec<u64> {
                v.get(k)
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
                    .unwrap_or_default()
            };
            out.claimed = arr("claimed");
            out.deleted = arr("deleted");
            out.delivered = arr("delivered");
            out.read = arr("read");
        }
    }
    if out.claimed.is_empty() {
        out.claimed = load_claimed_mails(data_dir, account);
    }
    out
}

fn save_mail_state(data_dir: &std::path::Path, account: &str, st: &MailState) {
    let v = serde_json::json!({
        "claimed": st.claimed,
        "deleted": st.deleted,
        "delivered": st.delivered,
        "read": st.read,
    });
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_mail_state(v);
        return;
    }
    let path = mail_state_file(data_dir, account);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("json.tmp.{}.{}", std::process::id(), nanos));
    let bytes = v.to_string();
    if std::fs::write(&tmp, &bytes).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::write(&path, &bytes);
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::write(&path, &bytes);
    }
}

// ---------------------------------------------------------------------------
// Sparrow Post admin mail: `<data_dir>/blueprint/mail.json` is written
// atomically by the Blueprint backend and read here on list/claim/red-dot
// paths. The parsed file is cached by mtime+size; a missing or corrupt file
// falls back to the static mailbox (warn once, never panic). Admin ids start
// at 1000 so they never collide with the static ids 1..7.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct RecipientSnapshot {
    accounts: Vec<String>,
    resolved_at_ms: Option<i64>,
    source: Option<String>,
    needs_review: bool,
}

#[derive(Clone, Debug)]
struct AdminMail {
    schema: u32,
    mail_id: u64,
    account: String,
    /// SP-007: schema 2 broadcast rows carry an immutable recipient snapshot;
    /// targeted rows have none. Schema 1 rows never carry one.
    recipient_snapshot: Option<RecipientSnapshot>,
    subject: String,
    body: String,
    sender: String,
    attachments: Vec<(u32, u32)>,
    created_at_ms: i64,
    expires_at_ms: Option<i64>,
}

#[derive(Default, Clone, Debug)]
struct AdminMailFile {
    schema: u32,
    mails: Vec<AdminMail>,
}

#[derive(Default)]
struct AdminMailCache {
    path: Option<std::path::PathBuf>,
    exists: bool,
    mtime: Option<SystemTime>,
    size: u64,
    parsed: AdminMailFile,
    warned: bool,
}

fn admin_mail_cache() -> &'static std::sync::Mutex<AdminMailCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<AdminMailCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(AdminMailCache::default()))
}

/// One mailbox entry as delivered to the client: either a static welcome mail
/// (ids 1..7), an active Sparrow Post admin mail (ids >= 1000) or a Welcome
/// Mail delivery (ids >= 900000000). `claimed` and `read` mirror the
/// per-account MailState so MailData field 11 and field 7 are accurate.
#[derive(Clone, Debug)]
struct MailItem {
    id: u64,
    items: Vec<(u32, u32)>,
    title: String,
    body: String,
    sender: String,
    sent_at_secs: u64,
    expires_at_secs: u64,
    claimed: bool,
    read: bool,
}

impl MailItem {
    fn wire(&self) -> proto::MailWire<'_> {
        proto::MailWire {
            id: self.id,
            items: &self.items,
            title: &self.title,
            sender: &self.sender,
            body: &self.body,
            sent_at_secs: self.sent_at_secs,
            expires_at_secs: self.expires_at_secs,
            read: self.read,
            claimed: self.claimed,
        }
    }
}

fn parse_recipient_snapshot(m: &serde_json::Value) -> Option<RecipientSnapshot> {
    let obj = m.get("recipient_snapshot")?.as_object()?;
    let mut accounts: Vec<String> = obj
        .get("accounts")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    // The contract stores accounts sorted/deduped; normalise defensively so
    // membership checks and admin_mail_targets are deterministic.
    accounts.sort();
    accounts.dedup();
    Some(RecipientSnapshot {
        accounts,
        resolved_at_ms: obj.get("resolved_at_ms").and_then(|x| x.as_i64()),
        source: obj
            .get("source")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        needs_review: obj
            .get("needs_review")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
    })
}

fn parse_admin_mail_json(raw: &[u8]) -> Result<AdminMailFile, String> {
    let v: serde_json::Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let schema = v.get("schema").and_then(|x| x.as_u64()).unwrap_or(0);
    if schema != 1 && schema != 2 {
        return Err("unsupported schema (expected 1 or 2)".to_string());
    }
    let arr = v
        .get("mails")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "missing mails array".to_string())?;
    let mut mails = Vec::new();
    let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for m in arr {
        let Some(mail_id) = m.get("mail_id").and_then(|x| x.as_u64()) else { continue };
        // Admin ids start at 1000; anything lower would collide with the
        // static welcome mails and is ignored.
        if mail_id < 1000 || !seen.insert(mail_id) {
            continue;
        }
        let account = m.get("account").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if account.is_empty() {
            continue;
        }
        let attachments: Vec<(u32, u32)> = m
            .get("attachments")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|at| {
                        let item_id = match at.get("item_id") {
                            Some(serde_json::Value::Number(n)) => n.as_u64(),
                            Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().ok(),
                            _ => None,
                        }?;
                        let count = at.get("count").and_then(|x| x.as_u64()).unwrap_or(1);
                        if item_id == 0 || item_id > u64::from(u32::MAX) || count == 0 {
                            return None;
                        }
                        Some((item_id as u32, count.min(u64::from(u32::MAX)) as u32))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let recipient_snapshot = if schema == 2 {
            parse_recipient_snapshot(m)
        } else {
            None
        };
        mails.push(AdminMail {
            schema: schema as u32,
            mail_id,
            account,
            recipient_snapshot,
            subject: m.get("subject").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            body: m.get("body").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            sender: m.get("sender").and_then(|x| x.as_str()).unwrap_or("Blueprint").to_string(),
            attachments,
            created_at_ms: m.get("created_at_ms").and_then(|x| x.as_i64()).unwrap_or(0),
            expires_at_ms: m.get("expires_at_ms").and_then(|x| x.as_i64()),
        });
    }
    Ok(AdminMailFile {
        schema: schema as u32,
        mails,
    })
}

/// Parsed `<data_dir>/blueprint/mail.json`, cached by path+mtime+size.
fn load_admin_mail_file(data_dir: &std::path::Path) -> AdminMailFile {
    let path = data_dir.join("blueprint").join("mail.json");
    let mut cache = admin_mail_cache().lock().unwrap_or_else(|e| e.into_inner());
    let meta = std::fs::metadata(&path);
    let (exists, mtime, size) = match &meta {
        Ok(m) => (true, m.modified().ok(), m.len()),
        Err(_) => (false, None, 0),
    };
    if cache.path.as_deref() == Some(path.as_path())
        && cache.exists == exists
        && cache.mtime == mtime
        && cache.size == size
    {
        return cache.parsed.clone();
    }
    cache.path = Some(path.clone());
    cache.exists = exists;
    cache.mtime = mtime;
    cache.size = size;
    cache.parsed = AdminMailFile::default();
    if !exists {
        return cache.parsed.clone();
    }
    match std::fs::read(&path) {
        Ok(raw) => match parse_admin_mail_json(&raw) {
            Ok(parsed) => cache.parsed = parsed,
            Err(e) => {
                if !cache.warned {
                    warn!("admin mail: ignoring corrupt {}: {e}", path.display());
                    cache.warned = true;
                }
            }
        },
        Err(e) => {
            if !cache.warned {
                warn!("admin mail: cannot read {}: {e}", path.display());
                cache.warned = true;
            }
        }
    }
    cache.parsed.clone()
}

/// Concrete recipient accounts for an admin mail row.
///
/// Targeted rows target their account. Schema 2 broadcast rows target the
/// immutable recipient_snapshot accounts (normalised sorted/deduped). Schema 1
/// broadcast rows and schema 2 broadcasts without a snapshot have no new
/// enumerable recipients: schema 1 wildcards remain fail-closed per account in
/// `admin_mail_eligible`, and schema 2 wildcards without a snapshot are ignored.
fn admin_mail_targets(m: &AdminMail) -> Vec<String> {
    if m.account != "*" {
        return vec![m.account.clone()];
    }
    match &m.recipient_snapshot {
        Some(s) => {
            let mut accounts = s.accounts.clone();
            accounts.sort();
            accounts.dedup();
            accounts
        }
        None => Vec::new(),
    }
}

/// SP-007 server-side eligibility.
///
/// * Targeted rows (account != "*") deliver to that account in schema 1 and 2.
/// * Schema 2 broadcast rows require snapshot membership; a wildcard row with
///   no snapshot is ignored (fail-closed).
/// * Schema 1 broadcast rows fail closed for fresh accounts: only accounts
///   whose MailState already recorded the id as delivered or claimed keep it.
///   Deleted ids are filtered separately by the caller.
fn admin_mail_eligible(m: &AdminMail, account: &str, st: &MailState) -> bool {
    if account.is_empty() || st.deleted.contains(&m.mail_id) {
        return false;
    }
    if m.account != "*" {
        return m.account == account;
    }
    if m.recipient_snapshot.is_some() {
        return admin_mail_targets(m).iter().any(|a| a == account);
    }
    m.schema == 1 && (st.delivered.contains(&m.mail_id) || st.claimed.contains(&m.mail_id))
}

/// Active admin mails for `account`, skipping expired entries, deleted ids and
/// rows that fail the SP-007 eligibility rules.
fn admin_mails_for(
    data_dir: &std::path::Path,
    account: &str,
    st: &MailState,
    now_ms: i64,
) -> Vec<MailItem> {
    let mut mails: Vec<AdminMail> = load_admin_mail_file(data_dir)
        .mails
        .into_iter()
        .filter(|m| {
            admin_mail_eligible(m, account, st)
                && m.expires_at_ms.map_or(true, |exp| exp >= now_ms)
        })
        .collect();
    mails.sort_by_key(|m| m.mail_id);
    mails
        .into_iter()
        .map(|m| MailItem {
            id: m.mail_id,
            items: m.attachments,
            title: m.subject,
            body: m.body,
            sender: if m.sender.is_empty() { "Blueprint".to_string() } else { m.sender },
            sent_at_secs: if m.created_at_ms > 0 {
                (m.created_at_ms / 1000) as u64
            } else {
                1_797_386_400
            },
            expires_at_secs: m
                .expires_at_ms
                .map(|ms| (ms.max(0) / 1000) as u64)
                .unwrap_or(proto::PERMANENT_MAIL_EXPIRES_AT_SECS),
            claimed: false,
            read: false,
        })
        .collect()
}

/// Static welcome mails with the same sender/stamps the legacy builder used.
fn static_mail_items() -> Vec<MailItem> {
    mailbox()
        .into_iter()
        .map(|(id, items, title, body)| MailItem {
            id,
            items: items.to_vec(),
            title: title.to_string(),
            body: body.to_string(),
            sender: "Operations Team".to_string(),
            sent_at_secs: 1_797_386_400,
            expires_at_secs: proto::PERMANENT_MAIL_EXPIRES_AT_SECS,
            claimed: false,
            read: false,
        })
        .collect()
}

fn parse_mail_attachments(v: Option<&serde_json::Value>) -> Vec<(u32, u32)> {
    v.and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|at| {
                    let item_id = match at.get("item_id") {
                        Some(serde_json::Value::Number(n)) => n.as_u64(),
                        Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().ok(),
                        _ => None,
                    }?;
                    let count = at.get("count").and_then(|x| x.as_u64()).unwrap_or(1);
                    if item_id == 0 || item_id > u64::from(u32::MAX) || count == 0 {
                        return None;
                    }
                    Some((
                        item_id as u32,
                        count.min(u64::from(u32::MAX)) as u32,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn db_welcome_mail_items(rows: &[serde_json::Value], now_ms: i64) -> Vec<MailItem> {
    let mut out: Vec<MailItem> = rows
        .iter()
        .filter_map(|r| {
            let id = r.get("mail_id").and_then(|v| v.as_u64())?;
            let delivered = r
                .get("delivered_at_ms")
                .map(|v| !v.is_null())
                .unwrap_or(false)
                || r.get("claimed_at_ms").map(|v| !v.is_null()).unwrap_or(false);
            if !delivered {
                return None;
            }
            if let Some(exp) = r.get("expires_at_ms").and_then(|v| v.as_i64()) {
                if exp < now_ms {
                    return None;
                }
            }
            let created_ms = r.get("created_at_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            let expires_ms = r.get("expires_at_ms").and_then(|v| v.as_i64());
            Some(MailItem {
                id,
                items: parse_mail_attachments(r.get("attachments")),
                title: r
                    .get("subject")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                body: r
                    .get("body")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                sender: {
                    let s = r.get("sender").and_then(|v| v.as_str()).unwrap_or("");
                    if s.is_empty() {
                        "Operations Team".to_string()
                    } else {
                        s.to_string()
                    }
                },
                sent_at_secs: if created_ms > 0 {
                    (created_ms / 1000) as u64
                } else {
                    1_797_386_400
                },
                expires_at_secs: expires_ms
                    .map(|ms| (ms.max(0) / 1000) as u64)
                    .unwrap_or(proto::PERMANENT_MAIL_EXPIRES_AT_SECS),
                claimed: false,
                read: false,
            })
        })
        .collect();
    out.sort_by_key(|m| m.id);
    out
}

fn db_admin_mail_items(rows: &[serde_json::Value], st: &MailState, now_ms: i64) -> Vec<MailItem> {
    let mut out: Vec<MailItem> = rows
        .iter()
        .filter_map(|m| {
            let id = m.get("mail_id").and_then(|v| v.as_u64())?;
            if st.deleted.contains(&id) {
                return None;
            }
            let expires = m.get("expires_at").and_then(|v| v.as_i64()).unwrap_or(0);
            if expires > 0 && expires < now_ms {
                return None;
            }
            let created_ms = m.get("created_at_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            Some(MailItem {
                id,
                items: parse_mail_attachments(m.get("attachments")),
                title: m
                    .get("subject")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                body: m
                    .get("body")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                sender: {
                    let s = m.get("sender").and_then(|v| v.as_str()).unwrap_or("");
                    if s.is_empty() {
                        "Blueprint".to_string()
                    } else {
                        s.to_string()
                    }
                },
                sent_at_secs: if created_ms > 0 {
                    (created_ms / 1000) as u64
                } else {
                    1_797_386_400
                },
                expires_at_secs: if expires > 0 {
                    (expires / 1000) as u64
                } else {
                    proto::PERMANENT_MAIL_EXPIRES_AT_SECS
                },
                claimed: false,
                read: false,
            })
        })
        .collect();
    out.sort_by_key(|m| m.id);
    out
}

/// Static mailbox (ids 1..7, exact order/content) followed by active admin
/// mails for this account (ids >= 1000, ascending) and Welcome Mail deliveries.
/// `claimed`/`read` are stamped onto every item from the account MailState so
/// the 20601/20612 wire entries carry has_rcv_attach (field 11) and open (7).
fn mail_available(data_dir: &std::path::Path, account: &str, st: &MailState) -> Vec<MailItem> {
    let now_ms = unix_ms() as i64;
    if crate::g3::db_mode_active() {
        // Database mode: Welcome/admin mail rows were loaded from the store at
        // login (immutable snapshot fields). Static authored mail stays local.
        let mut out: Vec<MailItem> = static_mail_items()
            .into_iter()
            .filter(|m| !st.deleted.contains(&m.id))
            .collect();
        let admin_rows = crate::g3::admin_rows().unwrap_or_default();
        out.extend(db_admin_mail_items(&admin_rows, st, now_ms));
        let welcome_rows = crate::g3::welcome_rows().unwrap_or_default();
        let welcome: Vec<MailItem> = db_welcome_mail_items(&welcome_rows, now_ms)
            .into_iter()
            .filter(|m| !st.deleted.contains(&m.id))
            .collect();
        out.extend(welcome);
        for m in &mut out {
            m.claimed = st.claimed.contains(&m.id);
            m.read = st.read.contains(&m.id);
        }
        return out;
    }
    let mut out: Vec<MailItem> = static_mail_items()
        .into_iter()
        .filter(|m| !st.deleted.contains(&m.id))
        .collect();
    out.extend(admin_mails_for(data_dir, account, st, now_ms));
    // Welcome Mail (automatic new-account onboarding) deliveries come from the
    // server-owned durable entitlement ledger. Snapshots are immutable.
    out.extend(
        crate::welcome_mail::mail_items_for(data_dir, account, &st.deleted, now_ms)
            .into_iter()
            .map(|(id, items, title, body, sender, sent_at_secs, expires_at_secs)| MailItem {
                id,
                items,
                title,
                body,
                sender,
                sent_at_secs,
                expires_at_secs,
                claimed: false,
                read: false,
            }),
    );
    for m in &mut out {
        m.claimed = st.claimed.contains(&m.id);
        m.read = st.read.contains(&m.id);
    }
    out
}

// ---------------------------------------------------------------------------
// SP-001 mail push: account -> active session registry, fresh-mail frame
// builder shared by login push (10015) and live internal notify pushes.
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct MailPushSub {
    conn: u32,
    tx: tokio::sync::mpsc::UnboundedSender<Vec<(u32, Vec<u8>)>>,
}

fn mail_push_registry() -> &'static std::sync::Mutex<HashMap<String, Vec<MailPushSub>>> {
    static REG: std::sync::OnceLock<std::sync::Mutex<HashMap<String, Vec<MailPushSub>>>> =
        std::sync::OnceLock::new();
    REG.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn register_mail_push(account: &str, conn: u32, tx: tokio::sync::mpsc::UnboundedSender<Vec<(u32, Vec<u8>)>>) {
    if account.is_empty() {
        return;
    }
    let mut reg = mail_push_registry().lock().unwrap_or_else(|e| e.into_inner());
    let subs = reg.entry(account.to_string()).or_default();
    subs.retain(|s| s.conn != conn);
    subs.push(MailPushSub { conn, tx });
}

fn unregister_mail_push(account: &str, conn: u32) {
    let mut reg = mail_push_registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(subs) = reg.get_mut(account) {
        subs.retain(|s| s.conn != conn);
        if subs.is_empty() {
            reg.remove(account);
        }
    }
}

/// Serializes every per-account mail state load/modify/save (list, read,
/// claim, delete, claim-all, and live push building). Without this, a
/// concurrent list or live notify can overwrite claimed flags or enqueue a
/// stale 20612 add containing a mail that was just claimed.
fn mail_state_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

/// Trigger an immediate mail push for each listed account that has an active
/// gateway session. Offline accounts are ignored here and receive fresh mail
/// on their next login (10015 push). Frames are built once per account under a
/// build lock and broadcast to every live session of that account, so two
/// concurrent connections cannot produce duplicate or missed reads. Returns the
/// number of live sessions that accepted the frame batch.
pub(crate) fn notify_mail_accounts(data_dir: &std::path::Path, accounts: &[String]) -> usize {
    let db_mode = crate::g3::db_mode_active();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut targets: Vec<String> = Vec::new();
    {
        let reg = mail_push_registry().lock().unwrap_or_else(|e| e.into_inner());
        for raw in accounts {
            let account = raw.trim();
            if account.is_empty() {
                continue;
            }
            let dedupe_key = if db_mode {
                account.to_ascii_lowercase()
            } else {
                account.to_string()
            };
            if !seen.insert(dedupe_key) {
                continue;
            }
            let live = if db_mode {
                // DB sessions register under the normalized username; Blueprint
                // resolves recipients by display name, so match case-insensitively.
                let want = account.to_ascii_lowercase();
                reg.iter().any(|(k, subs)| {
                    k.to_ascii_lowercase() == want
                        && subs.iter().any(|s| !s.tx.is_closed())
                })
            } else {
                reg.get(account).map_or(false, |subs| {
                    subs.iter().any(|s| !s.tx.is_closed())
                })
            };
            if live {
                targets.push(account.to_string());
            }
        }
    }
    if db_mode {
        // The HTTP notify task has no task-local G3 session/store, so it cannot
        // build account frames. Wake each matching live connection; that task
        // reloads admin.mail_* rows, commits delivered mail_state +
        // admin.mail_recipients.delivered_at, then sends the 20612 push after
        // the commit succeeds (lease/fencing enforced by that session).
        let mut notified = 0usize;
        let mut reg = mail_push_registry().lock().unwrap_or_else(|e| e.into_inner());
        for account in targets {
            let want = account.to_ascii_lowercase();
            let keys: Vec<String> = reg
                .keys()
                .filter(|k| k.to_ascii_lowercase() == want)
                .cloned()
                .collect();
            for key in keys {
                if let Some(subs) = reg.get_mut(&key) {
                    subs.retain(|s| {
                        if s.tx.send(Vec::new()).is_ok() {
                            notified += 1;
                            true
                        } else {
                            false
                        }
                    });
                    if subs.is_empty() {
                        reg.remove(&key);
                    }
                }
            }
        }
        return notified;
    }
    let mut notified = 0usize;
    for account in targets {
        let frames = build_mail_push_frames(data_dir, &account);
        if frames.is_empty() {
            continue;
        }
        let mut reg = mail_push_registry().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(subs) = reg.get_mut(&account) {
            subs.retain(|s| {
                if s.tx.send(frames.clone()).is_ok() {
                    notified += 1;
                    true
                } else {
                    false
                }
            });
            if subs.is_empty() {
                reg.remove(&account);
            }
        }
    }
    notified
}

/// Build the frames for a mail push (login at 10015 and live internal notify)
/// from the account's current mailbox compared with its persisted delivered
/// ledger. Returns the verified 20612 add frame plus a 10744 red-dot update
/// for the new mail's claimable red points, and updates `delivered`. Calling
/// it again without new mail returns an empty vec (one-shot, never duplicate).
fn build_mail_push_frames(
    data_dir: &std::path::Path,
    account: &str,
) -> Vec<(u32, Vec<u8>)> {
    if account.is_empty() {
        return Vec::new();
    }
    if crate::g3::db_mode_active() && !crate::g3::in_session() {
        // Live notify runs on the HTTP task with no DB gameplay session; fail
        // closed instead of building file-backed state or writing account files.
        return Vec::new();
    }
    let _build_guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut st = load_mail_state(data_dir, account);
    let avail = mail_available(data_dir, account, &st);
    let fresh_ids: Vec<u64> = avail
        .iter()
        .map(|m| m.id)
        .filter(|id| !st.delivered.contains(id))
        .collect();
    if fresh_ids.is_empty() {
        return Vec::new();
    }
    let adds: Vec<proto::MailWire> = avail
        .iter()
        .filter(|m| fresh_ids.contains(&m.id))
        .map(|m| m.wire())
        .collect();
    let mut frames = vec![(
        proto::CMD_SC_MAIL_ADD_DEL,
        proto::sc_mail_add_del_wire(&adds, &[]),
    )];
    for id in &fresh_ids {
        st.delivered.push(*id);
    }
    save_mail_state(data_dir, account, &st);
    // These ids were delivered to the inbox by the login/live push. In DB mode
    // the next boundary commit stamps admin.mail_recipients.delivered_at in
    // the same transaction (read/claim handlers never call this).
    crate::g3::note_admin_mail_deliveries(&fresh_ids);
    let dynamic_read = crate::progression::State::load(data_dir, account)
        .map(|s| s.red_points.dynamic_read)
        .unwrap_or_default();
    let unclaimed: Vec<u64> = avail
        .iter()
        .filter(|m| !m.items.is_empty() && !st.claimed.contains(&m.id))
        .filter(|m| !dynamic_read.contains(&(5001, m.id)))
        .map(|m| m.id)
        .collect();
    if !unclaimed.is_empty() {
        frames.extend(crate::systems_extras::redpoint_notify_frames(
            1,
            &[2002],
            &[(5001, unclaimed)],
        ));
    }
    frames
}

/// 20600 list action with the official pagination contract.
///
/// `count < 0` is the initial/sync request: return the full mailbox with
/// field 2 = -1 so the client appends the initial set. `count >= 0` is a
/// paged older-mail request: return at most `count` mails with id smaller
/// than `from_mail_id` in descending order and echo the positive count.
/// Returning an empty positive page for `from_mail_id <= oldest mail` is what
/// lets the client set `IsGetAllOldMails` and stop issuing duplicate paged
/// requests. Answering every request with the full list (count -1) made the
/// stock client append duplicate MailList copies on every page request; after
/// a claim only the first copy was marked claimed, so reopening or a live
/// mail update could surface a stale unclaimed duplicate.
fn mail_list_action_paged(
    data_dir: &std::path::Path,
    account: &str,
    from_mail_id: u64,
    count: i32,
) -> Vec<u8> {
    let _guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut mst = load_mail_state(data_dir, account);
    let mut list = mail_available(data_dir, account, &mst);
    list.sort_by_key(|m| m.id);
    let selected: Vec<&MailItem> = if count < 0 {
        list.iter().collect()
    } else {
        let mut older: Vec<&MailItem> = list
            .iter()
            .filter(|m| from_mail_id == 0 || m.id < from_mail_id)
            .collect();
        older.sort_by(|a, b| b.id.cmp(&a.id));
        older.truncate(count as usize);
        older
    };
    let wires: Vec<proto::MailWire> = selected.iter().map(|m| m.wire()).collect();
    let newly_delivered: Vec<u64> = selected
        .iter()
        .map(|m| m.id)
        .filter(|id| !mst.delivered.contains(id))
        .collect();
    for id in &newly_delivered {
        mst.delivered.push(*id);
    }
    if !newly_delivered.is_empty() {
        save_mail_state(data_dir, account, &mst);
        // Every mail returned by the list is now in the client's inbox; pass
        // the displayed ids so admin.mail_recipients.delivered_at is stamped
        // in the same commit transaction (idempotent, never on claim/read).
        let displayed: Vec<u64> = selected.iter().map(|m| m.id).collect();
        crate::g3::note_admin_mail_deliveries(&displayed);
    }
    proto::sc_mail_list_wire_paged(&wires, from_mail_id, count)
}

/// Default full-list form used by tests and internal callers.
fn mail_list_action(data_dir: &std::path::Path, account: &str) -> Vec<u8> {
    mail_list_action_paged(data_dir, account, 0, -1)
}

/// Pure result-code decision for 20604. Uses verified EnmTextCode values:
/// 3900 when already claimed, 3901 when the mail is not available.
fn mail_recv_one_result_code(st: &MailState, avail: &[MailItem], mail_id: u64) -> u32 {
    if mail_id == 0 || !avail.iter().any(|m| m.id == mail_id) {
        proto::ENM_TEXT_MAIL_NOT_FOUND
    } else if st.claimed.contains(&mail_id) {
        proto::ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV
    } else {
        0
    }
}

/// 20605 response code for an already-claimed mail. The stock client's
/// `s_CSM_M_Mail.OnSCRecvMailAttachments` forwards 3900 to
/// `s_CSM_MUI_MailUI.OnReceiveAttachment`, whose generic error branch shows
/// toast 1010400018 (the inventory-space message). Treat a repeat claim on an
/// already-claimed available mail as an idempotent success (result 0, no
/// rewards, no state change) so the client marks its local entry claimed
/// without the unrelated error toast. Unknown mail stays 3901 and other
/// errors pass through unchanged.
fn mail_recv_one_reply_code(classification: u32) -> u32 {
    if classification == proto::ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV {
        0
    } else {
        classification
    }
}

/// 20608 delete-read action. Deletes mail that the client's own predicate
/// considers deletable: open (tracked read) and not important and either
/// already claimed or having no attachments. Returns the deleted ids and the
/// explicit 20609 reply body. It deliberately does not produce a 20612 delete
/// push: sending 20612 before 20609 empties MailData and crashes the client
/// UI handler (s_CSM_MUI_MailUI.OnDeleteAllReadMail indexing MailData); the
/// 20609 success handler removes the read mails locally.
fn mail_del_all_read_action(
    data_dir: &std::path::Path,
    account: &str,
) -> (Vec<u64>, Vec<u8>) {
    let _guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut mst = load_mail_state(data_dir, account);
    let avail = mail_available(data_dir, account, &mst);
    let dels: Vec<u64> = avail
        .iter()
        .filter(|m| m.read && (m.claimed || m.items.is_empty()))
        .filter(|m| !mst.deleted.contains(&m.id))
        .map(|m| m.id)
        .collect();
    if !dels.is_empty() {
        for id in &dels {
            mst.deleted.push(*id);
            if !mst.delivered.contains(id) {
                mst.delivered.push(*id);
            }
        }
        save_mail_state(data_dir, account, &mst);
    }
    (dels, proto::sc_mail_del_all_read_result(0))
}

/// True when at least one delivered mailbox mail still has unclaimed
/// attachments. Drives static red point 2002 (MainMenu_Mail).
pub(crate) fn mail_has_claimable(data_dir: &std::path::Path, account: &str) -> bool {
    let st = load_mail_state(data_dir, account);
    mail_available(data_dir, account, &st)
        .into_iter()
        .any(|m| !m.items.is_empty() && !st.claimed.contains(&m.id))
}

/// Mail ids with unclaimed attachments, used as business ids for the 5001
/// Mail_Item dynamic red dot (official carries mail_id, e.g. 201001001).
pub(crate) fn mail_unclaimed_ids(data_dir: &std::path::Path, account: &str) -> Vec<u64> {
    let st = load_mail_state(data_dir, account);
    mail_available(data_dir, account, &st)
        .into_iter()
        .filter(|m| !m.items.is_empty() && !st.claimed.contains(&m.id))
        .map(|m| m.id)
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn claim_mail_items(
    data_dir: &std::path::Path,
    account: &str,
    ids: &[u64],
    st: &mut MailState,
    items: &mut Vec<(u32, u32)>,
    wallet: &mut u64,
    pstate: &mut crate::progression::State,
    ach: &mut crate::achievements::State,
    roster: &mut Vec<u32>,
    out: &mut Vec<(u32, Vec<u8>)>,
) -> Vec<u64> {
    let mut newly = Vec::new();
    let mut changed: Vec<(u32, u32)> = Vec::new();
    let mut award: Vec<(u32, u32, bool)> = Vec::new();
    // Snapshot of static + active admin mails for this account (expired and
    // deleted entries are already filtered out).
    let avail = mail_available(data_dir, account, st);
    for mid in ids {
        if st.claimed.contains(mid) || st.deleted.contains(mid) {
            continue;
        }
        let Some(mail) = avail.iter().find(|m| m.id == *mid) else {
            continue;
        };
        newly.push(*mid);
        let mut normal_items: Vec<(u32, u32)> = Vec::new();
        for &(iid, cnt) in &mail.items {
            if let Some(tb) = crate::progression::tables() {
                let ut = tb.item_use_type(iid);
                if ut == 9 {
                    if let Some(mt) = tb.money_type_for_item(iid).or_else(|| tb.item_param(iid).first().copied()) {
                        pstate.add_money(mt, u64::from(cnt));
                        out.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(pstate.wallet(mt), mt)));
                    }
                    award.push((iid, cnt, false));
                    continue;
                }
                if ut == 0 {
                    if let Some(slot) = items.iter_mut().find(|(id, _)| *id == iid) {
                        slot.1 = slot.1.saturating_add(cnt);
                        normal_items.push((iid, slot.1));
                    } else {
                        items.push((iid, cnt));
                        normal_items.push((iid, cnt));
                    }
                    out.extend(ach_item_frames(ach, iid, cnt));
                    award.push((iid, cnt, false));
                    continue;
                }
            }
            // Characters, motives, equipment and other UseTypes route through
            // the shared reward service. Character acquisition presentation
            // (10107, verified 23916, 10206) comes from the progression helper;
            // the mail keeps its single aggregate 10217 summary below.
            let mut f2 = Vec::new();
            let mut char_award: Option<Vec<(u32, u32, bool)>> = None;
            if let Some(tb) = crate::progression::tables() {
                let char_cid = if tb.item_use_type(iid) == 6 {
                    tb.item_param(iid).first().copied().unwrap_or(0)
                } else {
                    0
                };
                let was_owned = char_cid != 0 && roster.contains(&char_cid);
                crate::progression::grant_items(tb, pstate, items, roster, &[(iid, cnt)], 23, 1, &mut f2);
                if char_cid != 0 && !was_owned && roster.contains(&char_cid) {
                    char_award = Some(
                        crate::progression::character_acquisition_presentation(char_cid, iid, cnt, 23)
                            .award_entries,
                    );
                }
            }
            // keep the mail's own award frame; drop the per-item award frame
            for (c, b) in f2 {
                if c != proto::CMD_SC_AWARD_SHOW_NTF {
                    out.push((c, b));
                }
            }
            if let Some(entries) = char_award {
                award.extend(entries);
            } else {
                award.push((iid, cnt, false));
            }
        }
        changed.extend(normal_items);
        st.claimed.push(*mid);
        // A successful claim opens the mail on the client (open = true,
        // has_rcv_attach = true in s_CSM_M_Mail.OnSCRecvMailAttachments and
        // OnSCRecvAllMailAttachments), so persist read + delivered too.
        if !st.read.contains(mid) {
            st.read.push(*mid);
        }
        if !st.delivered.contains(mid) {
            st.delivered.push(*mid);
        }
    }
    if !newly.is_empty() {
        save_mail_state(data_dir, account, st);
        if !crate::g3::db_mode_active() {
            crate::welcome_mail::mark_claimed(data_dir, &newly);
        }
        *wallet = pstate.wallet(1);
        if let Err(e) = pstate.save(data_dir, account) {
            tracing::warn!("mail: progression save failed: {e}");
        }
        if let Err(e) = crate::progression::save_bag(data_dir, account, items) {
            tracing::warn!("mail: bag save failed: {e}");
        }
        let _ = crate::progression::save_roster_file(data_dir, account, roster);
        if !changed.is_empty() {
            out.push((
                proto::CMD_SC_ITEM_BAG_CHANGE_NTF,
                proto::sc_item_bag_change_ntf(112, &changed),
            ));
        }
        if !award.is_empty() {
            out.push((
                proto::CMD_SC_AWARD_SHOW_NTF,
                proto::sc_award_show_ntf_flags(&award, 1, 23),
            ));
        }
    }
    newly
}

// ---------------------------------------------------------------------------
// Blueprint session registry: `<data_dir>/blueprint/sessions.json` mirrors the
// currently logged-in connections so the Blueprint Overview can report online
// players. Writes are atomic (temp+rename), progress touches are throttled to
// at most one write per second, and failures only log a warning.
// ---------------------------------------------------------------------------

const SESSION_TOUCH_THROTTLE_MS: i64 = 1000;

#[derive(Clone, Debug)]
struct SessionEntry {
    conn: u32,
    account: String,
    role_id: Option<u64>,
    login_at_ms: i64,
    map_id: Option<u64>,
    updated_at_ms: i64,
}

struct SessionRegistry {
    path: std::path::PathBuf,
    entries: Vec<SessionEntry>,
    last_write_ms: i64,
    warned: bool,
}

impl SessionRegistry {
    fn new(data_dir: &std::path::Path) -> Self {
        let dir = data_dir.join("blueprint");
        let _ = std::fs::create_dir_all(&dir);
        Self {
            path: dir.join("sessions.json"),
            entries: Vec::new(),
            last_write_ms: 0,
            warned: false,
        }
    }

    fn write_atomic(&mut self, force: bool) {
        let now = unix_ms() as i64;
        if !force && now.saturating_sub(self.last_write_ms) < SESSION_TOUCH_THROTTLE_MS {
            return;
        }
        self.last_write_ms = now;
        let mut entries = self.entries.clone();
        entries.sort_by_key(|e| e.conn);
        let v = serde_json::json!({
            "schema": 1,
            "gateway_pid": std::process::id(),
            "updated_at_ms": now,
            "sessions": entries
                .iter()
                .map(|e| serde_json::json!({
                    "conn": e.conn,
                    "account": e.account,
                    "role_id": e.role_id,
                    "login_at_ms": e.login_at_ms,
                    "map_id": e.map_id,
                    "updated_at_ms": e.updated_at_ms,
                }))
                .collect::<Vec<_>>(),
        });
        let Ok(bytes) = serde_json::to_vec(&v) else { return };
        let tmp = self.path.with_extension("json.tmp");
        let res = std::fs::write(&tmp, &bytes).and_then(|_| std::fs::rename(&tmp, &self.path));
        match res {
            Ok(()) => self.warned = false,
            Err(e) => {
                if !self.warned {
                    warn!("sessions registry write failed: {e}");
                    self.warned = true;
                }
            }
        }
    }

    /// Register (or refresh) a completed account login for this connection.
    fn login(&mut self, conn: u32, account: &str, role_id: Option<u64>, map_id: Option<u64>) {
        if account.is_empty() {
            return;
        }
        let now = unix_ms() as i64;
        if let Some(e) = self.entries.iter_mut().find(|e| e.conn == conn) {
            e.account = account.to_string();
            if role_id.is_some() {
                e.role_id = role_id;
            }
            if map_id.is_some() {
                e.map_id = map_id;
            }
            e.login_at_ms = now;
            e.updated_at_ms = now;
        } else {
            self.entries.push(SessionEntry {
                conn,
                account: account.to_string(),
                role_id,
                login_at_ms: now,
                map_id,
                updated_at_ms: now,
            });
        }
        self.write_atomic(true);
    }

    /// Record progress (role login, map enter, heartbeat, app traffic). The
    /// in-memory entry is always refreshed; the file is written at most once
    /// per second unless `force` is set.
    fn progress(
        &mut self,
        conn: u32,
        account: &str,
        role_id: Option<u64>,
        map_id: Option<u64>,
        force: bool,
    ) {
        if account.is_empty() {
            return;
        }
        let now = unix_ms() as i64;
        if let Some(e) = self.entries.iter_mut().find(|e| e.conn == conn) {
            if role_id.is_some() {
                e.role_id = role_id;
            }
            if map_id.is_some() {
                e.map_id = map_id;
            }
            e.updated_at_ms = now;
        } else {
            self.entries.push(SessionEntry {
                conn,
                account: account.to_string(),
                role_id,
                login_at_ms: now,
                map_id,
                updated_at_ms: now,
            });
        }
        self.write_atomic(force);
    }

    /// Remove a connection on disconnect and flush the file immediately so no
    /// stale entry lingers.
    fn remove(&mut self, conn: u32) {
        let before = self.entries.len();
        self.entries.retain(|e| e.conn != conn);
        if before != self.entries.len() {
            self.write_atomic(true);
        }
    }
}

fn session_registry() -> &'static std::sync::Mutex<Option<SessionRegistry>> {
    static REG: std::sync::OnceLock<std::sync::Mutex<Option<SessionRegistry>>> =
        std::sync::OnceLock::new();
    REG.get_or_init(|| std::sync::Mutex::new(None))
}

fn session_reg_init(data_dir: &std::path::Path) {
    let mut reg = SessionRegistry::new(data_dir);
    reg.write_atomic(true);
    if let Ok(mut guard) = session_registry().lock() {
        *guard = Some(reg);
    }
}

fn session_reg_login(conn: u32, account: &str, role_id: Option<u64>, map_id: Option<u64>) {
    if let Ok(mut guard) = session_registry().lock() {
        if let Some(reg) = guard.as_mut() {
            reg.login(conn, account, role_id, map_id);
        }
    }
}

fn session_reg_progress(
    conn: u32,
    account: &str,
    role_id: Option<u64>,
    map_id: Option<u64>,
    force: bool,
) {
    if account.is_empty() {
        return;
    }
    if let Ok(mut guard) = session_registry().lock() {
        if let Some(reg) = guard.as_mut() {
            reg.progress(conn, account, role_id, map_id, force);
        }
    }
}

fn session_reg_remove(conn: u32) {
    if let Ok(mut guard) = session_registry().lock() {
        if let Some(reg) = guard.as_mut() {
            reg.remove(conn);
        }
    }
}

fn ach_on_steps(
    ach: &mut crate::achievements::State,
    steps: &[String],
    data_dir: &std::path::Path,
    account: &str,
    out: &mut Vec<(u32, Vec<u8>)>,
) {
    if steps.is_empty() {
        return;
    }
    let Some(ae) = ACH_ENGINE.get() else { return };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut done: Vec<u32> = Vec::new();
    for sid in steps {
        done.extend(ach.on_event(ae, 5, Some(sid), 1));
    }
    let had_done = !done.is_empty();
    for aid in done {
        if !ach.claimed.contains(&aid) {
            out.push((
                proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                proto::sc_achievement_complete(aid, 1, now_ms),
            ));
        }
    }
    if had_done && ach.completed.iter().any(|id| !ach.claimed.contains(id)) {
        let already = out.iter().any(|(c, _)| *c == crate::systems_extras::CMD_SC_REDPOINT_NTF);
        if !already {
            out.extend(crate::systems_extras::redpoint_notify_frames(1, &[2004], &[]));
        }
    }
    ach.save(data_dir, account);
}

/// Whether a definition's args are empty or only contain `allowed`
/// (comma-separated tokens are split like `Def::matches_key`).
fn ach_args_allow_only(d: &crate::achievements::Def, allowed: &str) -> bool {
    d.args.iter().all(|a| {
        a.split(',')
            .map(|t| t.trim())
            .all(|t| t.is_empty() || t == allowed)
    })
}

/// World-skill tree level row ids currently attained from `pstate`.
fn world_skill_attained_rows(pstate: &crate::progression::State) -> Vec<u32> {
    let mut rows = Vec::new();
    if let Some(gp) = crate::systems::tables() {
        for (_, row) in gp.rows("p_worldskilltreenodeleveltable") {
            let nid = row.get("NodeID").and_then(|x| x.as_u64()).unwrap_or(0);
            let lv = row.get("Level").and_then(|x| x.as_u64()).unwrap_or(0);
            let id = row.get("ID").and_then(|x| x.as_u64()).unwrap_or(0);
            let cur = pstate
                .world_skill
                .node_levels
                .get(&nid.to_string())
                .copied()
                .unwrap_or(0) as u64;
            if nid != 0 && id != 0 && cur >= lv && lv > 0 {
                rows.push(id as u32);
            }
        }
    }
    rows
}

/// Core state-based achievement reconciliation, independent of the global
/// `ACH_ENGINE` so tests can drive it with a synthetic engine.
fn reconcile_with(
    ae: &crate::achievements::Engine,
    ach: &mut crate::achievements::State,
    char_state: &HashMap<u64, (u32, u32)>,
    pstate: &crate::progression::State,
) -> Vec<u32> {
    let mut done = Vec::new();
    let chars: Vec<u32> = char_state.values().map(|x| x.0).collect();
    let ws_rows = if ae.defs.iter().any(|d| d.subtype == 129) {
        world_skill_attained_rows(pstate)
    } else {
        Vec::new()
    };
    for d in ae.defs.iter() {
        let target: Option<u32> = match d.subtype {
            3 => Some(pstate.team_level),
            2 => Some(pstate.world_level_max),
            1 => {
                let lvl = d
                    .args
                    .iter()
                    .filter_map(|a| a.trim().parse::<u32>().ok())
                    .next()
                    .unwrap_or(0);
                if lvl == 0 {
                    None
                } else {
                    Some(chars.iter().filter(|l| **l >= lvl).count() as u32)
                }
            }
            68 => {
                if ach_args_allow_only(d, "1001") {
                    Some(pstate.urban_memory_level)
                } else {
                    None
                }
            }
            129 => {
                let attained = d.args.iter().any(|a| {
                    a.split(',')
                        .map(|t| t.trim())
                        .filter(|t| !t.is_empty())
                        .filter_map(|t| t.parse::<u32>().ok())
                        .any(|row_id| ws_rows.contains(&row_id))
                });
                Some(if attained { 1 } else { 0 })
            }
            154 => Some(
                pstate
                    .constellation
                    .activated
                    .values()
                    .map(|pts| {
                        let mut dedup = pts.clone();
                        dedup.sort_unstable();
                        dedup.dedup();
                        dedup.len() as u32
                    })
                    .sum(),
            ),
            137 => {
                if ach_args_allow_only(d, "0") {
                    Some(pstate.house.owned.len() as u32)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(t) = target {
            if ach.ensure_at_least(ae, d.id, t) {
                done.push(d.id);
            }
        }
    }
    done
}

fn ach_reconcile(
    ach: &mut crate::achievements::State,
    char_state: &HashMap<u64, (u32, u32)>,
    task_state: &Option<TaskState>,
    pstate: &crate::progression::State,
) -> Vec<u32> {
    let _ = task_state;
    let Some(ae) = ACH_ENGINE.get() else { return Vec::new() };
    reconcile_with(ae, ach, char_state, pstate)
}

fn ach_item_frames(ach: &mut crate::achievements::State, item_id: u32, cnt: u32) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if let Some(ae) = ACH_ENGINE.get() {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let key = item_id.to_string();
        let mut done: Vec<u32> = Vec::new();
        done.extend(ach.on_event(ae, 67, Some(&key), cnt));
        if let Some(st) = ITEM_SHOW.get().and_then(|m| m.get(&item_id).copied()) {
            let skey = st.to_string();
            done.extend(ach.on_event(ae, 166, Some(&skey), cnt));
        }
        if MOTIVE_IDS.get().map(|m| m.contains(&item_id)).unwrap_or(false) {
            if let Some(r) = ITEM_RARE.get().and_then(|m| m.get(&item_id).copied()) {
                let rkey = r.to_string();
                done.extend(ach.on_event(ae, 8, Some(&rkey), cnt));
            }
        }
        for aid in done {
            if !ach.claimed.contains(&aid) {
                out.push((
                    proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                    proto::sc_achievement_complete(aid, 1, now_ms),
                ));
            }
        }
    }
    out
}

fn grant_drop(
    drops: &std::collections::HashMap<u32, Vec<(u32, u32)>>,
    items: &mut Vec<(u32, u32)>,
    drop_id: u32,
    pstate: &mut crate::progression::State,
    roster: &mut Vec<u32>,
    data_dir: &std::path::Path,
    account: &str,
) -> Vec<(u32, Vec<u8>)> {
    let mut frames = Vec::new();
    let Some(list) = drops.get(&drop_id) else {
        return frames;
    };
    if list.is_empty() {
        return frames;
    }
    if let Some(tb) = crate::progression::tables() {
        crate::progression::grant_items(tb, pstate, items, roster, list, 9, 2, &mut frames);
    }
    if let Err(e) = pstate.save(data_dir, account) {
        tracing::warn!("drop: progression save failed: {e}");
    }
    if let Err(e) = crate::progression::save_bag(data_dir, account, items) {
        tracing::warn!("drop: bag save failed: {e}");
    }
    let _ = crate::progression::save_roster_file(data_dir, account, roster);
    frames
}


/// Record a sub-region expose victory: bump the persisted expose count for
/// `block_id` and advance Daily Mission row 10 (GES_ExposeSucc, subtype 33).
fn record_expose_victory(pstate: &mut crate::progression::State, block_id: u64) -> u32 {
    let cnt = pstate
        .expose_counts
        .get(&block_id)
        .copied()
        .unwrap_or(0)
        .saturating_add(1);
    pstate.expose_counts.insert(block_id, cnt);
    crate::systems_extras::event_add(pstate, 33, 1);
    cnt
}


/// Handle a world collection operation (20102). Containers whose client
/// template references a P_CollectionDropTable group spawn their weighted
/// child collectibles around the container instead of granting items directly;
/// those children (and regular chests) are persisted per account so relogging
/// restores the world and re-operating a finished object never double-pays.
fn collection_operate(
    data_dir: &std::path::Path,
    account: &str,
    uniq: u64,
    op: u32,
    now: u64,
    items: &mut Vec<(u32, u32)>,
    pstate: &mut crate::progression::State,
    roster: &mut Vec<u32>,
    wallet: &mut u64,
    ach: &mut crate::achievements::State,
    extra: &mut Vec<(u32, Vec<u8>)>,
    n: u64,
) -> Option<(u32, Vec<u8>)> {
    let loc_t = |l: [i64; 3]| (l[0] as u64, l[1] as u64, l[2] as u64);
    let mut cst = load_collect_state(data_dir, account);
    let runtime = COLLECT_RUNTIME.get();

    // 1) A spawned child belonging to a container (or any previously opened object).
    // Static container UIDs route to the container branch below even when a
    // persisted parent row exists, so a completed board can replay directly.
    let container_gid = runtime.and_then(|rt| {
        rt.world
            .get(&uniq)
            .and_then(|w| w.drops.iter().copied().find(|d| rt.groups.contains_key(d)))
    });
    if container_gid.is_none() {
    if let Some(idx) = cst.items.iter().position(|it| it.uniq == uniq) {
        let mut it = cst.items[idx].clone();
        if it.status >= 2 {
            // COLLECTED (2) and DESTROYED (3) are both completed states; never pay twice.
            let reply = proto::sc_collection_operate_item(
                uniq,
                it.cfg,
                it.status,
                it.status_time,
                it.block,
                loc_t(it.loc),
                it.from_id,
                it.from_loc.map(loc_t),
            );
            return Some((proto::CMD_SC_COLLECTION_OPERATE, reply));
        }
        let drop_ids: Vec<u32> = COLLECT_CFG_DROPS
            .get()
            .and_then(|m| m.get(&(it.cfg as u64)).cloned())
            .unwrap_or_default();
        let pay_now = !it.rewarded && !drop_ids.is_empty();
        let new_status = runtime
            .map(|rt| collect_completed_status(rt, it.cfg, 3))
            .unwrap_or(3);
        it.status = new_status;
        it.status_time = now;
        if pay_now {
            it.rewarded = true;
        }
        cst.items[idx] = it.clone();
        save_collect_state(data_dir, account, &cst);
        let mut list: Vec<(u32, u32)> = Vec::new();
        if pay_now {
            if let Some(drops) = DROPS.get() {
                for did in &drop_ids {
                    if let Some(l) = drops.get(did) {
                        list.extend_from_slice(l);
                    }
                }
            }
        }
        if pay_now {
            // Daily Mission 7 (collect gatherables, subtype 25): successful
            // spawned gatherable collection advances once per object.
            crate::systems_extras::event_add(pstate, 25, 1);
        }
        let any = collection_grant_list(&list, items, pstate, roster, data_dir, account, extra);
        *wallet = pstate.wallet(1);
        if any {
            for &(iid, cnt) in &list {
                extra.extend(ach_item_frames(ach, iid, cnt));
            }
        }
        // Achievement event 43 (GES_CollectSubRegionBox): an uncollected
        // container-spawned child (or a persisted direct object) advancing to
        // a completed state is a real pickup and counts by its parent block,
        // matching the direct-world branch below.
        if let Some(ae) = ACH_ENGINE.get() {
            let bkey = it.block.to_string();
            let mut done: Vec<u32> = ach.on_event(ae, 43, Some(&bkey), 1);
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            for aid in done.drain(..) {
                if !ach.claimed.contains(&aid) {
                    extra.push((
                        proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                        proto::sc_achievement_complete(aid, 1, now_ms),
                    ));
                }
            }
        }
        if any || ACH_ENGINE.get().is_some() {
            let _ = ach.save(data_dir, account);
        }
        info!(
            "#{n} collection child uniq={uniq} cfg={} collected drops={drop_ids:?} granted={any}",
            it.cfg
        );
        let reply = proto::sc_collection_operate_item(
            uniq,
            it.cfg,
            new_status,
            now,
            it.block,
            loc_t(it.loc),
            it.from_id,
            it.from_loc.map(loc_t),
        );
        return Some((proto::CMD_SC_COLLECTION_OPERATE, reply));
    }
    }

    // 2) A static world collectible present in the runtime table.
    if let Some(rt) = runtime {
        if let Some(w) = rt.world.get(&uniq) {
            if !collect_world_unlocked(&cst, uniq, w) {
                info!(
                    "#{n} collection operate uniq={uniq} rejected: locked (unlock_type={} param={})",
                    w.unlock_type, w.unlock_param
                );
                return Some((
                    proto::CMD_SC_COLLECTION_OPERATE,
                    proto::sc_collection_operate(uniq, 0),
                ));
            }
            // 2a) Container that spawns child collectibles from a drop group.
            let group_id = w.drops.iter().copied().find(|d| rt.groups.contains_key(d));
            if let Some(gid) = group_id {
                if let Some(parent) = cst.items.iter().find(|it| it.uniq == uniq).cloned() {
                    let resettable = rt.reset.get(&w.template).copied().unwrap_or(false);
                    let completed = resettable
                        && parent.status >= 2
                        && !cst
                            .items
                            .iter()
                            .any(|ch| ch.from_id == uniq && ch.status < 2);
                    if !completed {
                        return Some((
                            proto::CMD_SC_COLLECTION_OPERATE,
                            proto::sc_collection_operate(uniq, parent.status),
                        ));
                    }
                    // Completed resettable maze/radar board: drop the stale
                    // parent and destroyed children, remember paid rewards,
                    // then fall through and spawn a fresh set of children.
                    let old_children = purge_resettable_maze_parent(&mut cst, uniq);
                    if !old_children.is_empty() {
                        extra.push((
                            proto::CMD_SC_COLLECTION_DATA_NTF,
                            proto::sc_collection_delete_uid(&old_children),
                        ));
                    }
                    save_collect_state(data_dir, account, &cst);
                }
                let glist = &rt.groups[&gid];
                let mut groups: Vec<u32> = glist.iter().map(|x| x.0).collect();
                groups.sort_unstable();
                groups.dedup();
                let scatter = rt.scatter.get(&w.template).copied().unwrap_or(45.0);
                let yaw = w.dir.to_radians();
                let (cf, sf) = (yaw.cos(), yaw.sin());
                let seed_base = now
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(uniq);
                let mut spawned: Vec<CollectItem> = Vec::new();
                for (gi, g) in groups.iter().enumerate() {
                    let cfg = match collect_pick_child(
                        glist,
                        *g,
                        seed_base.wrapping_add((gi as u64) * 977),
                    ) {
                        Some(c) => c,
                        None => continue,
                    };
                    let dist = scatter * (1.0 + 0.45 * gi as f64)
                        + ((uniq / 10 + gi as u64) % 5) as f64;
                    let lat = if gi % 2 == 0 { 0.35 } else { -0.35 }
                        * scatter
                        * (0.5 + gi as f64 * 0.15);
                    let dx = dist * cf - lat * sf;
                    let dy = dist * sf + lat * cf;
                    let loc = [
                        w.pos[0] + dx.round() as i64,
                        w.pos[1] + dy.round() as i64,
                        w.pos[2],
                    ];
                    let cu = cst.next_id;
                    cst.next_id += 1;
                    let item = CollectItem {
                        uniq: cu,
                        cfg,
                        status: 1,
                        status_time: now,
                        block: w.block,
                        loc,
                        from_id: uniq,
                        from_loc: Some(w.pos),
                        rewarded: cst
                            .maze_claimed
                            .get(&uniq.to_string())
                            .map(|v| v.contains(&cfg))
                            .unwrap_or(false),
                    };
                    cst.items.push(item.clone());
                    spawned.push(item);
                }
                let pstatus = collect_completed_status(rt, w.template, 3);
                let parent = CollectItem {
                    uniq,
                    cfg: w.template,
                    status: pstatus,
                    status_time: now,
                    block: w.block,
                    loc: w.pos,
                    from_id: 0,
                    from_loc: None,
                    rewarded: false,
                };
                cst.items.push(parent);
                save_collect_state(data_dir, account, &cst);
                for ch in &spawned {
                    extra.push((
                        proto::CMD_SC_COLLECTION_DATA_NTF,
                        proto::sc_collection_data_ntf(
                            ch.uniq,
                            ch.cfg,
                            1,
                            now,
                            ch.block,
                            loc_t(ch.loc),
                            uniq,
                            Some(loc_t(w.pos)),
                        ),
                    ));
                }
                info!(
                    "#{n} collection container uniq={uniq} template={} group={gid} spawned={} cfgs={:?}",
                    w.template,
                    spawned.len(),
                    spawned.iter().map(|x| x.cfg).collect::<Vec<_>>()
                );
                // Spawning a container is not a pickup: this branch grants no
                // items itself (children pay on their own 20102 operate), so
                // daily subtype 25 and achievement 43 do not advance here.
                return Some((
                    proto::CMD_SC_COLLECTION_OPERATE,
                    proto::sc_collection_operate(uniq, pstatus),
                ));
            }

            // 2b) Regular world collectible / chest with direct fixed drops.
            if let Some(parent) = cst.items.iter().find(|it| it.uniq == uniq).cloned() {
                if parent.status >= 2 {
                    return Some((
                        proto::CMD_SC_COLLECTION_OPERATE,
                        proto::sc_collection_operate(uniq, parent.status),
                    ));
                }
            }
            let done_status = collect_completed_status(rt, w.template, 3);
            if op == 2 {
                // EN_COLLECTION_OP_DESTROY: remove the object without paying its drops.
                cst.items.push(CollectItem {
                    uniq,
                    cfg: w.template,
                    status: 3,
                    status_time: now,
                    block: w.block,
                    loc: w.pos,
                    from_id: 0,
                    from_loc: None,
                    rewarded: false,
                });
                save_collect_state(data_dir, account, &cst);
                return Some((
                    proto::CMD_SC_COLLECTION_OPERATE,
                    proto::sc_collection_operate(uniq, 3),
                ));
            }
            let drop_ids: Vec<u32> = COLLECT
                .get()
                .and_then(|m| m.get(&uniq).cloned())
                .unwrap_or_else(|| w.drops.clone());
            let mut list: Vec<(u32, u32)> = Vec::new();
            if let Some(drops) = DROPS.get() {
                for did in &drop_ids {
                    if let Some(l) = drops.get(did) {
                        list.extend_from_slice(l);
                    }
                }
            }
            let any = collection_grant_list(&list, items, pstate, roster, data_dir, account, extra);
            *wallet = pstate.wallet(1);
            if any {
                for &(iid, cnt) in &list {
                    extra.extend(ach_item_frames(ach, iid, cnt));
                }
            }
            let item = CollectItem {
                uniq,
                cfg: w.template,
                status: done_status,
                status_time: now,
                block: w.block,
                loc: w.pos,
                from_id: 0,
                from_loc: None,
                rewarded: false,
            };
            cst.items.push(item);
            save_collect_state(data_dir, account, &cst);
            if let Some(ae) = ACH_ENGINE.get() {
                let bkey = w.block.to_string();
                let mut done: Vec<u32> = ach.on_event(ae, 43, Some(&bkey), 1);
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                for aid in done.drain(..) {
                    if !ach.claimed.contains(&aid) {
                        extra.push((
                            proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                            proto::sc_achievement_complete(aid, 1, now_ms),
                        ));
                    }
                }
            }
            let _ = ach.save(data_dir, account);
            info!(
                "#{n} collection operate uniq={uniq} op={op} cfg={} drops={drop_ids:?} granted={any} status={done_status}",
                w.template
            );
            return Some((
                proto::CMD_SC_COLLECTION_OPERATE,
                proto::sc_collection_operate(uniq, done_status),
            ));
        }
    }

    // 3) Fallback for world objects missing from the runtime position table.
    let drop_ids: Vec<u32> = COLLECT
        .get()
        .and_then(|m| m.get(&uniq).cloned())
        .unwrap_or_default();
    let mut list: Vec<(u32, u32)> = Vec::new();
    if let Some(drops) = DROPS.get() {
        for did in &drop_ids {
            if let Some(l) = drops.get(did) {
                list.extend_from_slice(l);
            }
        }
    }
    let any = collection_grant_list(&list, items, pstate, roster, data_dir, account, extra);
    *wallet = pstate.wallet(1);
    if any {
        for &(iid, cnt) in &list {
            extra.extend(ach_item_frames(ach, iid, cnt));
        }
        let block = COLLECT_BLOCK.get().and_then(|m| m.get(&uniq).copied()).unwrap_or(0);
        cst.items.push(CollectItem {
            uniq,
            cfg: 0,
            status: 3,
            status_time: now,
            block,
            loc: [0, 0, 0],
            from_id: 0,
            from_loc: None,
            rewarded: false,
        });
        save_collect_state(data_dir, account, &cst);
        let _ = ach.save(data_dir, account);
    }
    info!("#{n} collection operate uniq={uniq} op={op} drops={drop_ids:?} granted={any} (fallback)");
    Some((
        proto::CMD_SC_COLLECTION_OPERATE,
        proto::sc_collection_operate(uniq, if any { 3 } else { 2 }),
    ))
}

/// G4-GAME-006: 20902 victory hook. For a won EXPOSE battle whose
/// battle_field_id is explicitly mapped (tracked embedded config or runtime
/// data), parse `battle_end_info` (block_id field 2, vector3 field 1), allocate
/// a uniq, persist the spawned status=1 from_type=3 reward object and return
/// the 20104 frame to push after the 20903 reply. Unmapped/unknown configs or
/// missing battle_end_info fail closed with None (no spawn, no grant).
fn expose_encounter_spawn(
    data_dir: &std::path::Path,
    account: &str,
    f: &[proto::Field<'_>],
    battle_type: u64,
    result: u64,
    battle_field_id: u64,
    n: u64,
) -> Option<(u32, Vec<u8>)> {
    use crate::encounter_rewards as er;
    if !er::battle_spawns_reward(battle_type as u32, result as u32) || battle_field_id == 0 {
        return None;
    }
    let be = proto::field_bytes(f, 7)?;
    let bf = proto::parse_fields(be);
    let block_id = proto::field_varint(&bf, 2).unwrap_or(0);
    if block_id == 0 {
        return None;
    }
    let loc = proto::field_bytes(&bf, 1)
        .map(|v| {
            let vf = proto::parse_fields(v);
            [
                proto::field_varint(&vf, 1).unwrap_or(0) as i64,
                proto::field_varint(&vf, 2).unwrap_or(0) as i64,
                proto::field_varint(&vf, 3).unwrap_or(0) as i64,
            ]
        })
        .unwrap_or([0, 0, 0]);
    let map = er::BattleRewardMap::load(data_dir);
    let er_cfg = map.reward_cfg(battle_field_id)?;
    let table = er::RewardTable::load(data_dir);
    let mut store = er::load_store(data_dir, account);
    let uniq = store.allocate_uniq();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let obj = er::spawn_battle_reward(
        &mut store,
        &table,
        uniq,
        er_cfg,
        battle_field_id,
        block_id,
        loc,
        now,
    )?;
    if let Err(e) = er::save_store_checked(data_dir, account, &store) {
        warn!("#{n} expose reward spawn save failed for field={battle_field_id}: {e}");
        return None;
    }
    info!(
        "#{n} expose reward spawned uniq={} cfg={er_cfg} field={battle_field_id} block={block_id}",
        obj.uniq
    );
    Some((
        proto::CMD_SC_COLLECTION_DATA_NTF,
        er::collection_data_ntf_bytes(&obj),
    ))
}

/// G4-GAME-006: 20102 operation on a battle reward object owned by
/// `encounter_rewards` (dynamic from_type=3 object, not in CollectState).
/// Returns None when `uniq` is not an encounter reward object so the caller
/// falls back to the existing world-collection handler.
#[allow(clippy::too_many_arguments)]
fn encounter_reward_operate(
    data_dir: &std::path::Path,
    account: &str,
    uniq: u64,
    op: u32,
    now: u64,
    items: &mut Vec<(u32, u32)>,
    pstate: &mut crate::progression::State,
    roster: &mut Vec<u32>,
    extra: &mut Vec<(u32, Vec<u8>)>,
    post_reply: &mut Vec<(u32, Vec<u8>)>,
    role_gender: u64,
    n: u64,
) -> Option<(u32, Vec<u8>)> {
    use crate::encounter_rewards as er;
    let store = er::load_store(data_dir, account);
    if !store.objects.iter().any(|o| o.uniq == uniq) {
        return None;
    }
    let table = er::RewardTable::load(data_dir);
    let risk_cfg = er::IntelRiskConfig::load(data_dir);
    let wallet_before = pstate.wallet(er::MONEY_TYPE_INTEL_COIN);
    let total_before = pstate.intel.total_coin_earned;
    let mut candidate_store = store.clone();
    let mut candidate_state = pstate.clone();
    let mut candidate_items = items.clone();
    let candidate_roster = roster.clone();
    let mut vitality = candidate_state.stamina_persisted_or_default();
    let out = er::claim_reward(
        &table,
        &risk_cfg,
        Some(&mut vitality),
        wallet_before,
        total_before,
        &mut candidate_store,
        uniq,
        op,
        now,
    );
    match out {
        er::ClaimOutcome::Applied(fx) => {
            if matches!(fx.cost, Some(c) if c.stamina_type == er::STAMINA_COMMON) {
                candidate_state.stamina = Some(vitality);
            }
            for &(iid, cnt) in &fx.items {
                if iid == er::ITEM_INTEL_COIN {
                    candidate_state.add_money(er::MONEY_TYPE_INTEL_COIN, u64::from(cnt));
                } else if let Some(mt) = crate::progression::tables()
                    .and_then(|tb| tb.money_type_for_item(iid))
                {
                    candidate_state.add_money(mt, u64::from(cnt));
                } else if let Some(slot) = candidate_items.iter_mut().find(|(i, _)| *i == iid) {
                    slot.1 = slot.1.saturating_add(cnt);
                } else {
                    candidate_items.push((iid, cnt));
                }
            }
            if let Some(total) = fx.intel_coin_total {
                candidate_state.intel.total_coin_earned = total;
            }
            // Medium 8: completion marker + Vitality/wallet/inventory/roster
            // commit together through the recoverable bundle boundary. On any
            // save failure nothing is applied in memory and no success frames
            // are queued.
            if let Err(e) = er::commit_claim_persisted(
                data_dir,
                account,
                &candidate_store,
                &candidate_state,
                &candidate_items,
                &candidate_roster,
            ) {
                warn!("#{n} encounter reward save failed uniq={uniq}: {e}");
                let status = store
                    .objects
                    .iter()
                    .find(|o| o.uniq == uniq)
                    .map(|o| o.status)
                    .unwrap_or(er::STATUS_LOCK);
                return Some((
                    proto::CMD_SC_COLLECTION_OPERATE,
                    proto::sc_collection_operate(uniq, status),
                ));
            }
            *pstate = candidate_state;
            *items = candidate_items;
            *roster = candidate_roster;
            // Official t=1433153 order: 23402, 10404(type 17), 10217,
            // 20802, 20103 reply, 23409. Pre-reply frames ride `extra`.
            for e in &fx.pre_reply {
                let (cmd, body) = er::encode_effect(e);
                extra.push((cmd, body));
            }
            // 20802 attribute refresh between 10217 and the 20103 reply; only
            // when the operation actually charged or granted something.
            if fx.cost.is_some() || !fx.items.is_empty() {
                let inst = proto::owned_inst_id(proto::main_character_id(role_gender));
                extra.extend(crate::progression_net::attrib_ntf_for_state(pstate, &[inst]));
            }
            for e in &fx.post_reply {
                let (cmd, body) = er::encode_effect(e);
                post_reply.push((cmd, body));
            }
            info!(
                "#{n} encounter reward collected uniq={uniq} cfg={} cost={:?} items={:?}",
                fx.object.cfg, fx.cost, fx.items
            );
            Some((
                proto::CMD_SC_COLLECTION_OPERATE,
                er::collection_operate_reply_bytes(&fx.object),
            ))
        }
        er::ClaimOutcome::Rejected(er::ClaimRejection::AlreadyCompleted(obj)) => {
            // Idempotent repeat: echo the completed object, no cost/reward.
            Some((
                proto::CMD_SC_COLLECTION_OPERATE,
                er::collection_operate_reply_bytes(&obj),
            ))
        }
        er::ClaimOutcome::Rejected(rej) => {
            warn!("#{n} encounter reward rejected uniq={uniq} op={op}: {rej:?}");
            let status = store
                .objects
                .iter()
                .find(|o| o.uniq == uniq)
                .map(|o| o.status)
                .unwrap_or(er::STATUS_LOCK);
            Some((
                proto::CMD_SC_COLLECTION_OPERATE,
                proto::sc_collection_operate(uniq, status),
            ))
        }
    }
}

fn load_pak_keys(data_dir: &std::path::Path) -> Vec<(i64, Vec<u8>)> {
    use std::collections::HashMap;
    let mut out = Vec::new();
    let manifest = match fs::read_to_string(data_dir.join("manifest.json")) {
        Ok(s) => s,
        Err(e) => {
            warn!("pak keys: cannot read manifest.json: {e}");
            return out;
        }
    };
    let mv: serde_json::Value = match serde_json::from_str(&manifest) {
        Ok(v) => v,
        Err(e) => {
            warn!("pak keys: manifest parse error: {e}");
            return out;
        }
    };
    let mut keymap: HashMap<String, Vec<u8>> = HashMap::new();
    if let Ok(s) = fs::read_to_string(data_dir.join("pak_keys.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            if let Some(items) = v.as_array() {
                for it in items {
                    let fname = it.get("filename").and_then(|x| x.as_str()).unwrap_or("");
                    let key = it.get("key").and_then(|x| x.as_str()).unwrap_or("");
                    let hexkey = key.trim_start_matches("0x").trim_start_matches("0X");
                    if hexkey.len() == 64 {
                        if let Some(raw) = decode_hex(hexkey) {
                            keymap.insert(fname.to_string(), b64_encode(&raw).into_bytes());
                        }
                    }
                }
            }
        }
    }
    // fallback key for paks whose key is not in pak_keys.json
    let dummy = b64_encode(&[0u8; 32]).into_bytes();
    if let Some(fi) = mv
        .get("Data")
        .and_then(|d| d.get(0))
        .and_then(|d| d.get("fileinfo"))
        .and_then(|f| f.as_array())
    {
        for e in fi {
            let fname = e.get("filename").and_then(|x| x.as_str()).unwrap_or("");
            if !fname.ends_with(".pak") {
                continue;
            }
            let id = match e.get("id").and_then(|x| x.as_i64()) {
                Some(i) => i,
                None => continue,
            };
            // only encrypted paks appear in pak_keys.json
            let is_enc = fs::read_to_string(data_dir.join("pak_keys.json"))
                .map(|s| s.contains(fname))
                .unwrap_or(false);
            if !is_enc {
                continue;
            }
            let key = keymap.get(fname).cloned().unwrap_or_else(|| dummy.clone());
            out.push((id, key));
        }
    }
    info!("pak keys: {} encrypted paks in manifest", out.len());
    out
}

fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

struct UdpSess {
    k_c2s: [u8; 32],
    k_s2c: [u8; 32],
    tx_counter: u64,
    rx_counter: Option<u64>,
    addr: Option<std::net::SocketAddr>,
    account: String,
}

static UDP_SESS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<u64, UdpSess>>> =
    std::sync::OnceLock::new();

fn udp_sessions() -> &'static std::sync::Mutex<std::collections::HashMap<u64, UdpSess>> {
    UDP_SESS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Gate msgType for app messages (protobuf envelope, encrypted like data frames).
const MT_APP: u8 = 5;

/// Role id handed to the client in SC_Create_Role.
// Role id of the account whose battle data rows were captured from the
// official server; the row cipher is bound to (role_id, world_id).
pub(crate) const ROLE_ID: u64 = 3_641_997_338;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn hex(bytes: &[u8]) -> String {
    handshake::hex(bytes)
}

fn probe_bytes(cfg: &Config) -> Option<Vec<u8>> {
    let p = match &cfg.probe_file {
        Some(p) => p.clone(),
        None => cfg.data_dir.join("probe.bin"),
    };
    fs::read(&p).ok().filter(|v| !v.is_empty())
}

/// ServerFinished plaintext. The live server sends 20 bytes; override with
/// TINSLEY_FINISHED_PT (hex) when probing what the client accepts.
fn finished_plaintext() -> Vec<u8> {
    if let Ok(v) = std::env::var("TINSLEY_FINISHED_PT") {
        let cleaned: String = v.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if cleaned.len() % 2 == 0 && !cleaned.is_empty() {
            if let Some(bytes) = decode_hex(&cleaned) {
                return bytes;
            }
        }
    }
    let mut pt = vec![0u8; 20];
    pt[0] = 0;
    pt
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
        i += 2;
    }
    Some(out)
}

/// Newest package generation installed in the client (for example `1.0.1.16`),
/// read from the hotfix package directory names.
fn installed_content_generation(paks_dir: &std::path::Path) -> Option<String> {
    let mut best: Option<(Vec<u64>, String)> = None;
    for entry in fs::read_dir(paks_dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(token) = name.split('-').find(|part| {
            let mut dots = 0;
            let mut ok = !part.is_empty();
            for ch in part.chars() {
                if ch == '.' {
                    dots += 1;
                } else if !ch.is_ascii_digit() {
                    ok = false;
                    break;
                }
            }
            ok && dots >= 2
        }) else {
            continue;
        };
        let nums: Vec<u64> = token.split('.').filter_map(|p| p.parse().ok()).collect();
        if nums.len() < 3 {
            continue;
        }
        if best.as_ref().map(|(b, _)| nums > *b).unwrap_or(true) {
            best = Some((nums, token.to_string()));
        }
    }
    best.map(|(_, token)| token)
}

/// Compare the installed package generation with the one the derived tables
/// were built from, so a client update does not silently run on stale data.
fn check_content_generation(saved_dir: &Path, data_dir: &Path) {
    let paks = saved_dir.join("PersistentDownloadDir").join("Paks");
    let Some(current) = installed_content_generation(&paks) else {
        return;
    };
    let marker = data_dir.join(".content_generation");
    let recorded = fs::read_to_string(&marker)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match recorded.as_deref() {
        Some(version) if version == current => {
            info!("client content generation {current}, derived tables match");
        }
        Some(version) => warn!(
            "client content is {current} but data/ was derived from {version}: re-extract the tables and run `tinsley-tools tables --tables-dir <dir> --out data --content-generation {current}`"
        ),
        None => {
            let _ = fs::write(&marker, &current);
            info!("client content generation {current} recorded in data/.content_generation");
        }
    }
}

pub async fn serve(cfg: Config, db: Option<GatewayDb>) -> std::io::Result<()> {
    let log_dir = cfg.data_dir.join("logs");
    fs::create_dir_all(&log_dir)?;
    // Publish an empty Blueprint session registry right at startup; logins
    // fill it in and disconnects remove their entries.
    session_reg_init(&cfg.data_dir);
    if db.is_some() {
        crate::g3::set_process_db_mode(true);
        info!("G2 database account mode: CS_Account_Login uses tinsley-store password auth + session lease");
    } else {
        crate::g3::set_process_db_mode(false);
    }
    // Ensure the internal notify token exists at server startup (never logged).
    let _ = crate::http_dir::ensure_internal_notify_token(&cfg.data_dir);
    let _ = PAK_KEYS.set(load_pak_keys(&cfg.data_dir));
    let _ = BATTLE_ROWS.set(load_battle_rows(&cfg.data_dir));
    let _ = BATTLE_TEMPLATES.set(crate::battle_codec::load_row_values(&cfg.data_dir.join("battle_attributes.json")));
    let _ = UNLOCK_TABLES.set(UnlockTables::load(&cfg.data_dir));
    let _ = NPCS.set(load_npcs(&cfg.data_dir));
    let _ = DROPS.set(load_drops(&cfg.data_dir));
    let _ = COLLECT.set(load_collection(&cfg.data_dir));
    let _ = COLLECT_CFG_DROPS.set(load_collection_cfg_drops(&cfg.data_dir));
    let _ = ACH_ENGINE.set(crate::achievements::Engine::load(&cfg.data_dir));
    let _ = ITEM_SHOW.set(load_item_show(&cfg.data_dir));
    let _ = ITEM_RARE.set(load_item_rare(&cfg.data_dir));
    let _ = MOTIVE_IDS.set(load_motive_ids(&cfg.data_dir));
    let _ = COLLECT_BLOCK.set(load_collect_block(&cfg.data_dir));
    let _ = EXPOSE.set(load_expose(&cfg.data_dir));
    let _ = NEWBIE_TABLES.set(load_newbie_tables(&cfg.data_dir));
    let _ = ACT_TASKS.set(load_activity_tasks(&cfg.data_dir));
    let _ = COLLECT_RUNTIME.set(load_collect_runtime(&cfg.data_dir));
    let n_temp = crate::attributes::init(&cfg.data_dir);
    info!("temp character profiles: {n_temp} loaded");
    if let Some(saved) = cfg.saved_dir.as_deref() {
        check_content_generation(saved, &cfg.data_dir);
    }
    if let Some(t) = UNLOCK_TABLES.get().and_then(|o| o.as_ref()) {
        info!("unlock tables: {} events, {} conditions, {} features", t.events.len(), t.conditions.len(), t.features.len());
    }
    match TaskEngine::load(&cfg.data_dir) {
        Some(e) => {
            info!("task tables loaded: {} tasks, {} steps, {} actions", e.tables.tasks.len(), e.tables.steps.len(), e.tables.actions.len());
            let _ = TASK_ENGINE.set(Some(e));
        }
        None => {
            warn!("task tables not loaded (data/tasks.json missing)");
            let _ = TASK_ENGINE.set(None);
        }
    }
    match crate::tmp_teams::TmpTeams::load(&cfg.data_dir) {
        Some(t) => {
            info!("tmp team tables loaded: {} story teams", t.len());
            let _ = TMP_TEAMS.set(Some(t));
        }
        None => {
            warn!("tmp team tables not loaded (data/tmp_teams.json missing)");
            let _ = TMP_TEAMS.set(None);
        }
    }
    crate::story_letters::preload(&cfg.data_dir);
    match crate::tmp_teams::MapTmpTeams::load(&cfg.data_dir) {
        Some(t) => {
            info!("map temp team tables loaded: {} maps", t.len());
            let _ = MAP_TEAMS.set(Some(t));
        }
        None => {
            warn!("map temp team tables not loaded (data/map_teams.json missing)");
            let _ = MAP_TEAMS.set(None);
        }
    }
    let listener = TcpListener::bind((cfg.gate_host.as_str(), cfg.gate_port)).await?;
    info!("gateway listening on {}:{}", cfg.gate_host, cfg.gate_port);
    info!(
        "gateway advertising public port {} (listen port {})",
        cfg.public_gate_port, cfg.gate_port
    );
    let log_dir = Arc::new(log_dir);
    if cfg.gate_forward.is_some() {
        // Recording mode: the MITM terminates the client's UDP channel itself
        // and keeps the upstream heartbeat, so no byte-level UDP relay runs.
        info!("udp channel handled by the recorder");
    } else {
        // UDP channel: log datagrams (format still being reversed).
        let ucfg = cfg.clone();
        let ulog = log_dir.clone();
        tokio::spawn(async move {
            if let Err(e) = udp_log(ucfg, ulog).await {
                warn!("udp listener failed: {e}");
            }
        });
    }
    let cfg = Arc::new(cfg);
    loop {
        let (socket, peer) = listener.accept().await?;
        let log_dir = log_dir.clone();
        let cfg = cfg.clone();
        let n = SESSION.fetch_add(1, Ordering::SeqCst) + 1;
        let session_db = db.clone();
        if let Some(target) = cfg.gate_forward.clone() {
            tokio::spawn(async move {
                crate::mitm::run(socket, peer, target, log_dir, n).await;
            });
            continue;
        }
        tokio::spawn(async move {
            let handle = crate::g3::new_handle();
            crate::g3::run_with_handle(
                handle,
                session(socket, peer, cfg, log_dir, n, session_db),
            )
            .await;
        });
    }
}

async fn g3_commit_if_active(
    session_lease: &mut Option<tinsley_store::SessionLease>,
    snap: crate::g3::BoundarySnapshot<'_>,
) -> Result<bool, tinsley_store::StoreError> {
    if !crate::g3::in_session() || session_lease.is_none() {
        return Ok(false);
    }
    let Some(envelope) = crate::g3::boundary_envelope(&snap) else {
        return Ok(false);
    };
    let res = crate::g3::commit_boundary(envelope, tinsley_store::G3WriteOptions::default()).await?;
    if let Some(res) = res {
        if let Some(lease) = session_lease.as_mut() {
            lease.revision_seen = res.revision;
        }
    }
    Ok(true)
}

async fn session(
    mut socket: tokio::net::TcpStream,
    peer: std::net::SocketAddr,
    cfg: Arc<Config>,
    log_dir: Arc<std::path::PathBuf>,
    n: u64,
    db: Option<GatewayDb>,
) {
    let path = log_dir.join(format!("gate-{}-{n}.bin", stamp()));
    info!("connection #{n} from {peer} -> {}", path.display());
    let mut dump = match File::create(&path) {
        Ok(f) => f,
        Err(e) => {
            warn!("#{n} cannot create dump file: {e}");
            return;
        }
    };
    let mut buf = vec![0u8; 65536];
    let mut total = 0usize;
    let mut pending: Vec<u8> = Vec::new();
    let mut probed = false;
    let mut keys: Option<SessionKeys> = None;
    let mut tx_seq: u64 = 0;
    let mut last_rx_seq: Option<u64> = None;
    // Account id from CS_Account_Login; progress is saved per account and
    // loaded when the account logs in. A connection starts with a fresh role
    // until then, so an account without a save file gets the prologue.
    let mut account: String = String::new();
    let mut my_conn_id: Option<u64> = None;
    let mut role_id: u64 = 0;
    let mut items: Vec<(u32, u32)> = Vec::new();
    let mut roster: Vec<u32> = Vec::new();
    let mut team: Vec<(u64, u32)> = Vec::new();
    let mut team_slot: u32 = 1;
    // Equipped gems per team member (keyed by member inst_id), persisted with
    // the team file and echoed in 10109/10121/10150 team packets.
    let mut team_gems: proto::TeamGems = proto::TeamGems::new();
    let mut known_conditions: Vec<u32> = Vec::new();
    let mut known_features: Vec<u32> = Vec::new();
    let mut tracked: Option<(u32, u32, u64)> = None;
    let mut task_state: Option<TaskState> = None;
    let mut map_task: Option<TaskState> = None;
    let mut pushed_level: u32 = 1;
    let mut battle_keys: std::collections::HashSet<u64> = std::collections::HashSet::new();
    let mut claimed_levels: Vec<u32> = Vec::new();
    let mut char_state: HashMap<u64, (u32, u32)> = load_chars(&cfg.data_dir, &account);
    let mut motive_of: HashMap<u64, u64> = HashMap::new();
    let mut pstate = crate::progression::State::default();
    let mut ach = crate::achievements::State::load(&cfg.data_dir, &account);
    let mut wallet: u64 = load_wallet(&cfg.data_dir, &account);
    let mut task_list_sent = false;
    let mut role_gender: u64 = 1;
    let mut role_name: Vec<u8> = Vec::new();
    let mut second_role_name: Vec<u8> = Vec::new();
    let mut role_named = false;
    let mut current_map: u64 = 0;
    let mut last_map_was_instance = false;
    // The real client exits an instance with CS_Enter_Map (10013) to the host
    // map, then CS_Finish_Enter_Map (10015). The 10013 handler sees the
    // instance -> host transition and records it here so 10015 can close/roll
    // back instance tasks before encoding its 10016 snapshot.
    let mut pending_instance_exit = false;
    let mut last_instance_map_id: u64 = 0;
    // Temporary-team state is persisted inside pstate.temp_team (source stack,
    // opaque instance-id allocations and active members), so reconnect
    // recovery uses the same state as the live connection.
    // Award frames (bag change + award popup) that were produced while the
    // client was still loading a map. They are flushed with the next request
    // so the reward popup lands in gameplay instead of the loading screen.
    let mut pending_awards: Vec<(u32, Vec<u8>)> = Vec::new();
    let (mail_push_tx, mut mail_push_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<(u32, Vec<u8>)>>();
    let mut mail_push_account: Option<String> = None;
    // G2 database-mode session lease (present only after a successful DB login).
    let mut session_lease: Option<tinsley_store::SessionLease> = None;
    let mut last_lease_beat = std::time::Instant::now();
    // DB-mode fallback: poll for newly planted admin mail even when the
    // Blueprint backend did not call /internal/mail/notify (immediate notify
    // still wakes through mail_push_rx). File mode never polls.
    let mut mail_poll = tokio::time::interval_at(
        tokio::time::Instant::now() + std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(2),
    );
    mail_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    /// Commit the current runtime state + helper cache through the G3 session
    /// context before any success frame is written; Err closes the connection.
    macro_rules! g3_commit_now {
        () => {{
            let snap = crate::g3::BoundarySnapshot {
                role_id,
                role_gender,
                role_name: &role_name,
                second_role_name: &second_role_name,
                role_named,
                current_map,
                task_state: &task_state,
                items: &items,
                pstate: &pstate,
                ach: &ach,
                roster: &roster,
                team: &team,
                team_slot,
                team_gems: &team_gems,
                chars: &char_state,
                wallet,
            };
            g3_commit_if_active(&mut session_lease, snap).await
        }};
    }
    macro_rules! release_lease_now {
        () => {{
            if let Some(db) = db.as_ref() {
                if let Some(lease) = session_lease.take() {
                    match db.release(&lease).await {
                        Ok(owned) => info!("#{n} database session lease released: owned={owned}"),
                        Err(e) => warn!(
                            "#{n} database session lease release failed: reason={}",
                            safe_reason(&e)
                        ),
                    }
                }
            } else {
                session_lease = None;
            }
        }};
    }
    'conn: loop {
        let nread = tokio::select! {
            r = socket.read(&mut buf) => {
                match r {
                    Ok(0) => break,
                    Ok(k) => k,
                    Err(e) => {
                        info!("#{n} read error: {e}");
                        break;
                    }
                }
            }
            Some(frames) = mail_push_rx.recv() => {
                // DB mode live notify wake: the HTTP task cannot access a
                // connection's task-local session, so it sends an empty marker.
                // Reload admin mail, build fresh frames, commit mailbox delivery
                // + delivered_at inside the lease fence, then push only after
                // the commit succeeds. No duplicate push: delivered state is
                // committed before any later wake sees it.
                if frames.is_empty() && crate::g3::in_session() {
                    if account.is_empty() || keys.is_none() {
                        continue;
                    }
                    if let Some(db) = db.as_ref() {
                        if let Some(current) = session_lease.clone() {
                            match db.verify(&current).await {
                                Ok(verified) => {
                                    crate::g3::set_lease(verified.clone());
                                    session_lease = Some(verified);
                                }
                                Err(e) => {
                                    warn!(
                                        "#{n} live mail refresh rejected: reason={}",
                                        safe_reason(&e)
                                    );
                                    release_lease_now!();
                                    break 'conn;
                                }
                            }
                        }
                    }
                    if let Err(e) = crate::g3::refresh_admin_mail_rows().await {
                        warn!(
                            "#{n} live mail admin row refresh failed: reason={}",
                            safe_reason(&e)
                        );
                        release_lease_now!();
                        break 'conn;
                    }
                    let frames = build_mail_push_frames(&cfg.data_dir, &account);
                    if frames.is_empty() {
                        continue;
                    }
                    if let Err(e) = g3_commit_now!() {
                        warn!(
                            "#{n} G3 live mail commit rejected reason={}",
                            safe_reason(&e)
                        );
                        release_lease_now!();
                        break 'conn;
                    }
                    if let Some(sk) = keys.as_ref() {
                        info!("#{n} live mail push for '{account}': {} frames", frames.len());
                        for (rcmd, rbody) in frames {
                            let envbytes = proto::build_envelope(rcmd, &rbody);
                            if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                tx_seq += 1;
                                match socket.write_all(&fr).await {
                                    Ok(()) => info!("#{n} sent live push cmd={rcmd} ({} bytes)", fr.len()),
                                    Err(e) => warn!("#{n} live mail push write failed: {e}"),
                                }
                            }
                        }
                    }
                    continue;
                }
                if !account.is_empty() {
                    if let Some(sk) = keys.as_ref() {
                        if !frames.is_empty() {
                            info!("#{n} live mail push for '{account}': {} frames", frames.len());
                            for (rcmd, rbody) in frames {
                                let envbytes = proto::build_envelope(rcmd, &rbody);
                                if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                    tx_seq += 1;
                                    match socket.write_all(&fr).await {
                                        Ok(()) => info!("#{n} sent live push cmd={rcmd} ({} bytes)", fr.len()),
                                        Err(e) => warn!("#{n} live mail push write failed: {e}"),
                                    }
                                }
                            }
                        }
                    }
                }
                continue;
            }
            _ = mail_poll.tick(),
                if crate::g3::in_session()
                    && session_lease.is_some()
                    && !account.is_empty()
                    && keys.is_some() =>
            {
                if let Err(e) = crate::g3::refresh_admin_mail_rows().await {
                    warn!(
                        "#{n} live mail poll admin row refresh failed: reason={}",
                        safe_reason(&e)
                    );
                    release_lease_now!();
                    break 'conn;
                }
                let frames = build_mail_push_frames(&cfg.data_dir, &account);
                if frames.is_empty() {
                    continue;
                }
                if let Err(e) = g3_commit_now!() {
                    warn!(
                        "#{n} G3 live mail poll commit rejected reason={}",
                        safe_reason(&e)
                    );
                    release_lease_now!();
                    break 'conn;
                }
                if let Some(sk) = keys.as_ref() {
                    info!("#{n} live mail poll push for '{account}': {} frames", frames.len());
                    for (rcmd, rbody) in frames {
                        let envbytes = proto::build_envelope(rcmd, &rbody);
                        if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                            tx_seq += 1;
                            match socket.write_all(&fr).await {
                                Ok(()) => info!("#{n} sent live push cmd={rcmd} ({} bytes)", fr.len()),
                                Err(e) => warn!("#{n} live mail push write failed: {e}"),
                            }
                        }
                    }
                }
                continue;
            }
        };
        total += nread;
                let _ = dump.write_all(&buf[..nread]);
                let _ = dump.flush();
                info!("#{n} recv {nread} bytes: {}", hex(&buf[..nread.min(256)]));
                if !probed {
                    probed = true;
                    if let Some(p) = probe_bytes(&cfg) {
                        match socket.write_all(&p).await {
                            Ok(()) => info!(
                                "#{n} sent probe {} bytes: {}",
                                p.len(),
                                hex(&p[..p.len().min(256)])
                            ),
                            Err(e) => warn!("#{n} probe write failed: {e}"),
                        }
                    }
                }
                pending.extend_from_slice(&buf[..nread]);
                while let Some((frame, used)) = handshake::parse_frame(&pending) {
                    let header: Vec<u8> = pending[..handshake::HEADER_LEN].to_vec();
                    pending.drain(..used);
                    info!(
                        "#{n} frame msgType={} payloadLen={} payload={}",
                        frame.msg_type,
                        frame.payload.len(),
                        hex(&frame.payload[..frame.payload.len().min(200)])
                    );
                    match frame.msg_type {
                        handshake::MT_CLIENT_HELLO if keys.is_none() => {
                            let client_pk = match handshake::parse_client_hello(&frame.payload) {
                                Some(pk) => pk,
                                None => {
                                    warn!("#{n} client hello payload too short");
                                    continue;
                                }
                            };
                            let k = ServerKey::generate();
                            let conn_id = rand_conn_id();
                            my_conn_id = Some(conn_id);
                            let sh_payload = handshake::server_hello_payload(&k, conn_id, cfg.gate_port);
                            let sk = handshake::derive_keys(&client_pk, &k, &frame.payload, &sh_payload);
                            let _ = handshake::save_handshake(&log_dir, n, &client_pk, &k, conn_id, &sk);
                            info!(
                                "#{n} client handshake accepted connid={conn_id} (session keys redacted)"
                            );
                            let hello = handshake::build_plain_frame(handshake::MT_SERVER_HELLO, &sh_payload);
                            match socket.write_all(&hello).await {
                                Ok(()) => info!("#{n} sent server hello ({} bytes): {}", hello.len(), hex(&hello)),
                                Err(e) => warn!("#{n} server hello write failed: {e}"),
                            }
                            keys = Some(sk);
                            {
                                let mut m = udp_sessions().lock().unwrap();
                                let sk2 = keys.as_ref().unwrap();
                                m.insert(conn_id, UdpSess { k_c2s: sk2.c2s_udp, k_s2c: sk2.s2c_udp, tx_counter: 0, rx_counter: None, addr: None, account: String::new() });
                            }
                        }
                        handshake::MT_CLIENT_FINISHED => {
                            let sk = match keys.as_ref() {
                                Some(k) => k,
                                None => {
                                    warn!("#{n} finished before hello");
                                    continue;
                                }
                            };
                            match handshake::open_frame(&sk.c2s_tcp, &header, &frame.payload) {
                                Some((seq, pt)) => {
                                    info!("#{n} client finished ok seq={seq} pt={}", hex(&pt));
                                    last_rx_seq = Some(seq);
                                }
                                None => {
                                    warn!("#{n} client finished DECRYPT FAILED");
                                    continue;
                                }
                            }
                            let pt = finished_plaintext();
                            let sk = keys.as_ref().unwrap();
                            match handshake::seal_frame(&sk.s2c_tcp, handshake::MT_SERVER_FINISHED, tx_seq, &pt) {
                                Some(f) => {
                                    tx_seq += 1;
                                    match socket.write_all(&f).await {
                                        Ok(()) => info!("#{n} sent server finished ({} bytes): {}", f.len(), hex(&f)),
                                        Err(e) => warn!("#{n} server finished write failed: {e}"),
                                    }
                                }
                                None => warn!("#{n} could not seal server finished"),
                            }
                        }
                        handshake::MT_DATA => {
                            let sk = match keys.as_ref() {
                                Some(k) => k,
                                None => {
                                    warn!("#{n} data before handshake");
                                    continue;
                                }
                            };
                            match handshake::open_frame(&sk.c2s_tcp, &header, &frame.payload) {
                                Some((seq, pt)) => {
                                    if let Some(prev) = last_rx_seq {
                                        if seq <= prev {
                                            warn!("#{n} seq gate rejected got={seq} prev={prev}");
                                        }
                                    }
                                    last_rx_seq = Some(seq);
                                    info!("#{n} data seq={seq} ptLen={} pt={}", pt.len(), hex(&pt));
                                    let log = log_dir.join("data.log");
                                    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&log) {
                                        let _ = writeln!(f, "seq={seq} len={} {}", pt.len(), hex(&pt));
                                    }
                                    // TCP keepalive: answer with an HB ack frame (12 bytes: u32 rttSvrMs, u64 ackMs)
                                    if pt.is_empty() {
                                        // Heartbeat also refreshes the Blueprint session registry
                                        // (throttled to at most one file write per second).
                                        session_reg_progress(n as u32, &account, None, None, false);
                                        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                                        let mut b1 = Vec::with_capacity(12);
                                        b1.extend_from_slice(&0u32.to_be_bytes());
                                        b1.extend_from_slice(&now_ms.to_be_bytes());
                                        let mut b2 = Vec::with_capacity(12);
                                        b2.extend_from_slice(&now_ms.to_be_bytes());
                                        b2.extend_from_slice(&0u32.to_be_bytes());
                                        for body in [b1, b2] {
                                                                if let Some(f) = handshake::seal_frame(&sk.s2c_tcp, handshake::MT_DATA, tx_seq, &body) {
                                                                    tx_seq += 1;
                                                                    match socket.write_all(&f).await {
                                                                        Ok(()) => info!("#{n} sent tcp hb ack seq={} body={}", tx_seq - 1, hex(&body)),
                                                                        Err(e) => warn!("#{n} tcp hb ack write failed: {e}"),
                                                                    }
                                                                }
                                                            }
                                                            if !account.is_empty() {
                                                                for (rcmd, rbody) in take_pending_subregion_frames(&account) {
                                                                    let envbytes = proto::build_envelope(rcmd, &rbody);
                                                                    if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                                        tx_seq += 1;
                                                                        match socket.write_all(&fr).await {
                                                                            Ok(()) => info!("#{n} pushed sub-region cmd={rcmd} ({} bytes)", fr.len()),
                                                                            Err(e) => warn!("#{n} sub-region push failed: {e}"),
                                                                        }
                                                                    }
                                                                }
                                                            }
                                    }
                                }
                                None => warn!("#{n} data DECRYPT FAILED (len={})", frame.payload.len()),
                            }
                        }
                        MT_APP => {
                            let sk = match keys.as_ref() {
                                Some(k) => k,
                                None => {
                                    warn!("#{n} app before handshake");
                                    continue;
                                }
                            };
                            match handshake::open_frame(&sk.c2s_tcp, &header, &frame.payload) {
                                Some((seq, pt)) => {
                                    if let Some(prev) = last_rx_seq {
                                        if seq <= prev {
                                            warn!("#{n} seq gate rejected got={seq} prev={prev}");
                                        }
                                    }
                                    last_rx_seq = Some(seq);
                                    let parsed_env = proto::parse_envelope(&pt);
                                    let login_payload = is_redacted_app_plaintext(&pt);
                                    if login_payload {
                                        info!(
                                            "#{n} app seq={seq} ptLen={} cmd=10001 (login payload redacted)",
                                            pt.len()
                                        );
                                        let log = log_dir.join("app.log");
                                        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&log) {
                                            let _ = writeln!(
                                                f,
                                                "c2s seq={seq} len={} cmd=10001 body=<redacted>",
                                                pt.len()
                                            );
                                        }
                                    } else {
                                        info!(
                                            "#{n} app seq={seq} ptLen={} pt={}",
                                            pt.len(),
                                            hex(&pt[..pt.len().min(240)])
                                        );
                                        let log = log_dir.join("app.log");
                                        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&log) {
                                            let _ = writeln!(f, "c2s seq={seq} len={} {}", pt.len(), hex(&pt));
                                        }
                                    }
                                    match parsed_env {
                                        Some(env) => {
                                            if env.cmd == proto::CMD_CS_ACCOUNT_LOGIN {
                                                info!(
                                                    "#{n} app cmd={} bodyLen={} body=<redacted>",
                                                    env.cmd,
                                                    env.body.len()
                                                );
                                            } else {
                                                info!(
                                                    "#{n} app cmd={} bodyLen={} body={}",
                                                    env.cmd,
                                                    env.body.len(),
                                                    hex(&env.body[..env.body.len().min(240)])
                                                );
                                            }
                                            // G2 isolated database mode: every app command
                                            // requires an authenticated DB session lease before
                                            // any command handler can read or mutate state.
                                            if let Some(db) = db.as_ref() {
                                                if env.cmd == proto::CMD_CS_ACCOUNT_LOGIN {
                                                    // Handled by the login arm below (which does
                                                    // the password login before any side effects).
                                                } else if session_lease.is_some() {
                                                    let current = session_lease
                                                        .clone()
                                                        .expect("checked session lease");
                                                    match db.verify(&current).await {
                                                        Ok(verified) => {
                                                            crate::g3::set_lease(verified.clone());
                                                            session_lease = Some(verified);
                                                            let beat_interval = (db.lease_secs / 3)
                                                                .clamp(1, 60)
                                                                as u64;
                                                            if last_lease_beat.elapsed()
                                                                >= std::time::Duration::from_secs(
                                                                    beat_interval,
                                                                )
                                                            {
                                                                let cur = session_lease
                                                                    .clone()
                                                                    .expect("session lease");
                                                                match db.heartbeat(&cur).await {
                                                                    Ok(new_exp) => {
                                                                        if let Some(lease) =
                                                                            session_lease.as_mut()
                                                                        {
                                                                            lease.lease_expires_at =
                                                                                new_exp;
                                                                        }
                                                                        if let Some(lease) =
                                                                            session_lease.as_ref()
                                                                        {
                                                                            crate::g3::set_lease(lease.clone());
                                                                        }
                                                                        last_lease_beat =
                                                                            std::time::Instant::now();
                                                                    }
                                                                    Err(e) => {
                                                                        warn!("#{n} session heartbeat rejected: reason={}", safe_reason(&e));
                                                                        release_lease_now!();
                                                                        break 'conn;
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        Err(e) => {
                                                            // Superseded/expired/stale/inactive or a
                                                            // database error: fail closed and close
                                                            // before any command can write.
                                                            warn!("#{n} session rejected before app cmd={}: reason={}", env.cmd, safe_reason(&e));
                                                            release_lease_now!();
                                                            break 'conn;
                                                        }
                                                    }
                                                    // Live configuration refresh: load active
                                                    // Blueprint reward-policy/economy docs in one
                                                    // read-only snapshot before command dispatch so
                                                    // changes apply to the next operation without
                                                    // relog. Mail commands also refresh admin mail
                                                    // rows so newly planted admin mail is visible
                                                    // even if a notify wake was missed.
                                                    if let Err(e) = crate::g3::refresh_config_from_store().await {
                                                        warn!(
                                                            "#{n} policy/economy refresh failed before cmd={}: reason={}",
                                                            env.cmd,
                                                            safe_reason(&e)
                                                        );
                                                        release_lease_now!();
                                                        break 'conn;
                                                    }
                                                    let mail_cmd = matches!(
                                                        env.cmd,
                                                        proto::CMD_CS_MAIL_GET_LIST
                                                            | proto::CMD_CS_MAIL_READ
                                                            | proto::CMD_CS_MAIL_RECV_ONE
                                                            | proto::CMD_CS_MAIL_RECV_ALL
                                                            | proto::CMD_CS_MAIL_DEL
                                                            | proto::CMD_CS_MAIL_DEL_ALL_READ
                                                    );
                                                    if mail_cmd {
                                                        if let Err(e) = crate::g3::refresh_admin_mail_rows().await {
                                                            warn!(
                                                                "#{n} admin mail refresh failed before cmd={}: reason={}",
                                                                env.cmd,
                                                                safe_reason(&e)
                                                            );
                                                            release_lease_now!();
                                                            break 'conn;
                                                        }
                                                    }
                                                } else {
                                                    // No authenticated session: never return account
                                                    // state, never load files and never mutate.
                                                    // CS_Account_Info_Query_Req gets an explicit
                                                    // empty SC_Account_Info_Query_Rsp; all other
                                                    // commands get an empty cmd+1 refusal.
                                                    warn!("#{n} unauthenticated app cmd={} rejected: no session lease", env.cmd);
                                                    let rcmd = if env.cmd
                                                        == proto::CMD_CS_ACCOUNT_INFO_QUERY_REQ
                                                    {
                                                        proto::CMD_SC_ACCOUNT_INFO_QUERY_RSP
                                                    } else {
                                                        env.cmd.wrapping_add(1)
                                                    };
                                                    let envbytes =
                                                        proto::build_envelope(rcmd, &[]);
                                                    if let Some(f) = handshake::seal_frame(
                                                        &sk.s2c_tcp,
                                                        MT_APP,
                                                        tx_seq,
                                                        &envbytes,
                                                    ) {
                                                        tx_seq += 1;
                                                        if let Err(e) =
                                                            socket.write_all(&f).await
                                                        {
                                                            warn!("#{n} unauthenticated refusal write failed: {e}");
                                                            break 'conn;
                                                        }
                                                    }
                                                    continue 'conn;
                                                }
                                            }
                                            // Any app traffic refreshes the session registry
                                            // (throttled, so this is at most one write per second).
                                            session_reg_progress(n as u32, &account, None, None, false);
                                            if env.cmd == proto::CMD_CS_PAK_KEY_QUERY {
                                                let table = PAK_KEYS.get().map(|v| v.as_slice()).unwrap_or(&[]);
                                                let chunk = 64usize;
                                                let mut sent = 0usize;
                                                let total = table.len();
                                                while sent < total {
                                                    let end = (sent + chunk).min(total);
                                                    let entries: Vec<(i64, &[u8])> = table[sent..end].iter().map(|(id, k)| (*id, k.as_slice())).collect();
                                                    let body = proto::sc_pak_key_ntf(&entries, end == total);
                                                    let envbytes = proto::build_envelope(proto::CMD_SC_PAK_KEY_NTF, &body);
                                                    if let Some(f) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                        tx_seq += 1;
                                                        if let Err(e) = socket.write_all(&f).await {
                                                            warn!("#{n} pak key packet write failed: {e}");
                                                            break;
                                                        }
                                                    }
                                                    sent = end;
                                                }
                                                info!("#{n} sent {} pak keys in packets", total);
                                                continue;
                                            }
                                            if env.cmd == proto::CMD_CS_ENTER_MAP {
                                                let f = proto::parse_fields(env.body);
                                                let req_role = proto::field_varint(&f, 1).unwrap_or(0);
                                                let rid = if role_id != 0 { role_id } else if req_role != 0 { req_role } else { ROLE_ID };
                                                let map_id = proto::field_varint(&f, 2).unwrap_or(proto::WORLD_MAP_ID);
                                                let map_type = proto::field_varint(&f, 3).unwrap_or(0) as u32;
                                                let mut ws = load_world_state(&cfg.data_dir, &account);
                                                let ws_changed = apply_map_transition_world(&mut ws, map_id, map_type);
                                                if ws_changed {
                                                    save_world_state(&cfg.data_dir, &account, &ws);
                                                }
                                                let last_loc = if !is_instance_map(map_id, map_type)
                                                    && ws.host_map_id != 0
                                                    && ws.host_map_id / 1000 == map_id / 1000
                                                {
                                                    Some(ws.host_pos)
                                                } else {
                                                    None
                                                };
                                                let born_pos_type = if is_instance_map(map_id, map_type) {
                                                    2
                                                } else if last_loc.is_some() {
                                                    1
                                                } else if ws.current_savepoint == 0 {
                                                    2
                                                } else {
                                                    0
                                                };
                                                let mut replies = vec![
                                                    (proto::CMD_SC_ENTER_MAP, proto::sc_enter_map(rid, map_id, pstate.world_now(unix_ms()), pstate.world_weather)),
                                                    (
                                                        proto::CMD_SC_MAP_READY_NTF,
                                                        proto::sc_map_ready_ntf(
                                                            map_id,
                                                            last_loc,
                                                            ws.current_savepoint,
                                                            born_pos_type,
                                                            &ws.savepoints,
                                                            &ws.teleports,
                                                            None,
                                                        ),
                                                    ),
                                                ];
                                                // Official map-entry temporary team: the official
                                                // server pushes 23302 (temp character 1006001 for
                                                // Mind Palace) immediately after 10017, and pushes
                                                // 23303 on leaving the map. Team data comes from
                                                // data/map_teams.json (configuration-driven).
                                                if team.is_empty() {
                                                    if roster.is_empty() {
                                                        roster = load_roster(
                                                            &cfg.data_dir,
                                                            &account,
                                                            proto::main_character_id(role_gender),
                                                        );
                                                    }
                                                    refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                }
                                                // The client does not resend CS_Set_Tmp_Team when
                                                // resuming inside the map past a step override, so
                                                // derive the authored map context from the active
                                                // main task step (step/action key position in the
                                                // task's authored step list).
                                                if task_state.is_none() {
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        task_state = TaskState::start(&engine.tables, tasks::FIRST_TASK_ID);
                                                    }
                                                }
                                                let effective_context = map_entry_effective_context(
                                                    map_id,
                                                    MAP_TEAMS.get().and_then(|o| o.as_ref()),
                                                    TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    task_state.as_ref(),
                                                );
                                                let map_team_res = MAP_TEAMS
                                                    .get()
                                                    .and_then(|o| o.as_ref())
                                                    .and_then(|t| t.resolve(map_id, effective_context, role_gender));
                                                let role_id_eff = if role_id != 0 { role_id } else { role_id_for(&account) };
                                                let (tmp_frames, temp_changed) = tts::sync_map_entry_ctx(
                                                    &mut pstate,
                                                    role_id_eff,
                                                    map_id,
                                                    effective_context,
                                                    map_team_res.as_ref(),
                                                    &team,
                                                    team_slot,
                                                );
                                                if temp_changed {
                                                    if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                        warn!("#{n} temp team map save failed: {e}");
                                                    }
                                                    info!("#{n} map temp sync map={map_id} active={} pushed={}", pstate.temp_team.active.len(), pstate.temp_team.pushed_chars().len());
                                                }
                                                replies.extend(tmp_frames);
                                                let mut task_frames_out: Vec<(u32, Vec<u8>)> = Vec::new();
                                                // Server tracked "arrive map" task actions.
                                                if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                    if task_state.is_none() {
                                                        task_state = TaskState::start(&engine.tables, tasks::FIRST_TASK_ID);
                                                    }
                                                    if let Some(st) = task_state.as_mut() {
                                                        let prev_finished = st.finished.len();
                                                        let mut frames = engine.on_enter_map(st, map_id);
                                                        // Map entry can land (or already sit) on a
                                                        // server-wait step (e.g. 11009 step 11009010
                                                        // type20). Always sweep waits so the next client
                                                        // action is accepted on the new step.
                                                        let mut wf = Vec::new();
                                                        progress_main_with_finalize(
                                                            engine, st, &mut pstate, &mut items, &mut roster,
                                                            &mut ach, &cfg.data_dir, &account, map_id,
                                                            &mut wf, &mut pending_awards, n,
                                                        );
                                                        frames.extend(wf);

                                                        let passed: Vec<String> = st.steps_passed.drain(..).collect();
                                                        ach_on_steps(&mut ach, &passed, &cfg.data_dir, &account, &mut pending_awards);

                                                        if st.finished.len() > prev_finished {
                                                            let finished_now: Vec<u32> = st.finished[prev_finished..]
                                                                .iter()
                                                                .map(|(t, _)| *t)
                                                                .collect();
                                                            finalize_finished_tasks(
                                                                engine,
                                                                &mut pstate,
                                                                &mut items,
                                                                &mut roster,
                                                                &mut ach,
                                                                Some(&*st),
                                                                &finished_now,
                                                                &cfg.data_dir,
                                                                &account,
                                                                &mut frames,
                                                                &mut pending_awards,
                                                                n,
                                                            );
                                                        }
                                                        current_map = map_id;
                                                        session_reg_progress(n as u32, &account, None, Some(map_id), true);
                                                        let now_instance = is_instance_map(map_id, map_type);
                                                        if !now_instance && last_map_was_instance {
                                                            pending_instance_exit = true;
                                                        }
                                                        if now_instance {
                                                            pending_instance_exit = false;
                                                            last_instance_map_id = map_id;
                                                        }
                                                        last_map_was_instance = now_instance;
                                                        save_progress(&cfg.data_dir, &account, role_id, role_gender, &role_name, &second_role_name, role_named, map_id, &Some(st.clone()), &items);
                                                        {
                                                            let sync = sync_team_world_frames(&cfg.data_dir, &account, &mut pstate, &task_state, &[]);
                                                            frames.extend(sync);
                                                        }
                                                        {
                                                            let ul = unlock_diff_frames(&mut known_conditions, &mut known_features, &task_state, &pstate);
                                                            if !ul.is_empty() {
                                                                frames.extend(ul);
                                                            }
                                                        }
                                                        if task_list_sent {
                                                            task_frames_out = frames;
                                                        }
                                                    }
                                                }
                                                let udp_frames = drain_pending_udp_world(&cfg.data_dir, &account);
                                                if let Err(e) = g3_commit_now!() {
                                                    warn!(
                                                        "#{n} G3 gameplay commit rejected cmd={} reason={}",
                                                        proto::CMD_CS_ENTER_MAP,
                                                        safe_reason(&e)
                                                    );
                                                    release_lease_now!();
                                                    break 'conn;
                                                }
                                                for (rcmd, rbody) in replies
                                                    .into_iter()
                                                    .chain(task_frames_out.into_iter())
                                                    .chain(udp_frames.into_iter())
                                                {
                                                    let envbytes = proto::build_envelope(rcmd, &rbody);
                                                    if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                        tx_seq += 1;
                                                        match socket.write_all(&fr).await {
                                                            Ok(()) => info!("#{n} sent app cmd={rcmd} ({} bytes)", fr.len()),
                                                            Err(e) => warn!("#{n} app reply write failed: {e}"),
                                                        }
                                                    }
                                                }
                                                continue;
                                            }
                                            if env.cmd == tasks::CMD_CS_TASK_ACTION_UPDATE {
                                                let f = proto::parse_fields(env.body);
                                                let action_id = proto::field_varint(&f, 1).unwrap_or(0);
                                                let task_type = proto::field_varint(&f, 2).unwrap_or(0) as u32;
                                                let progress = proto::field_varint(&f, 3).unwrap_or(0) as u32;
                                                let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
                                                let mut pending_newcomer_action: Option<u64> = None;

                                                let mut side_tid: Option<u32> = None;
                                                if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                    if let Some(ad) = engine.tables.action(action_id) {
                                                        if server_action_type_supported(ad.server_target_type) {
                                                            if let Ok(sid) = ad.step_id.parse::<u64>() {
                                                                if let Some(sd) = engine.tables.step(sid) {
                                                                    if pstate.side_tasks.contains_key(&sd.task_id.to_string())
                                                                        && (task_type == 0 || ad.task_type == task_type || sd.task_type == task_type)
                                                                    {
                                                                        if let Some(saved) = pstate.side_tasks.get(&sd.task_id.to_string()) {
                                                                            let ts = saved.to_state();
                                                                            let step_ok = engine
                                                                                .action_step_index_pub(&ts, action_id)
                                                                                .map(|p| p == ts.step_idx || (p > ts.step_idx && engine.can_jump_to_action_step(&ts, action_id)))
                                                                                .unwrap_or(false);
                                                                            let side_authorized = progress == 0
                                                                                || !server_authoritative_action(ad.server_target_type)
                                                                                || action_authorized(
                                                                                    &pstate,
                                                                                    &items,
                                                                                    &roster,
                                                                                    ad,
                                                                                    current_map as u64,
                                                                                    ts.task_id,
                                                                                    action_id,
                                                                                    &cfg.data_dir,
                                                                                    &account,
                                                                                );
                                                                            if step_ok && side_authorized {
                                                                                side_tid = Some(sd.task_id);
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                if let Some(tid) = side_tid {
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        if let Some(saved) = pstate.side_tasks.get(&tid.to_string()).cloned() {
                                                            let mut ts = saved.to_state();
                                                            let mut pst = pstate.clone();
                                                            // Parallel/side tasks own the same authored case-action
                                                            // effects as main tasks (case unlock 7, clue grant 8,
                                                            // clue wait 17, stage wait 18, task stage 34, hide 35,
                                                            // stage gate 36). Evaluate them before advancing the
                                                            // step and reject with the normal 1202 barrier on failure.
                                                            let mut case_frames: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            let mut case_applied = false;
                                                            if progress > 0 {
                                                                if let Some(ad) = engine.tables.action(action_id) {
                                                                    if matches!(ad.server_target_type, 7 | 8 | 17 | 18 | 34 | 35 | 36) {
                                                                        match evaluate_case_action(&mut pst, ad) {
                                                                            Ok(f) => { case_frames = f; case_applied = true; }
                                                                            Err(e) => {
                                                                                info!("#{n} side case action {action_id} pending barrier: {e}");
                                                                                let rf = vec![(tasks::CMD_SC_TASK_ACTION_UPDATE, tasks::sc_task_action_update_result(1202, action_id, task_type, progress, 1))];
                                                                                for (rcmd, rbody) in rf {
                                                                                    let envbytes = proto::build_envelope(rcmd, &rbody);
                                                                                    if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                                                        tx_seq += 1;
                                                                                        match socket.write_all(&fr).await {
                                                                                            Ok(()) => info!("#{n} sent app cmd={rcmd} ({} bytes)", fr.len()),
                                                                                            Err(e) => warn!("#{n} side case reject write failed: {e}"),
                                                                                        }
                                                                                    }
                                                                                }
                                                                                continue;
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            let prev_fin = ts.finished.len();
                                                            let prev_step = ts.step_idx;
                                                            let prev_prog = ts.progress.get(&action_id).copied().unwrap_or(0);
                                                            let eff_type = if task_type == 0 { ts.task_type } else { task_type };
                                                            let mut sframes = engine.on_action_update_side(&mut ts, action_id, eff_type, progress);
                                                            // on_action_update clears progress when a step advances;
                                                            // record the validated positive transition before clearing.
                                                            let progressed = progress > 0
                                                                && (ts.progress.get(&action_id).copied().unwrap_or(0) > prev_prog
                                                                    || ts.step_idx > prev_step
                                                                    || ts.finished.len() > prev_fin);
                                                            let passed: Vec<String> = ts.steps_passed.drain(..).collect();
                                                            ach_on_steps(&mut ach, &passed, &cfg.data_dir, &account, &mut pending_awards);
                                                            let finished = ts.finished.len() > prev_fin
                                                                && ts.finished.iter().any(|(t, _)| *t == tid);
                                                            if progressed && engine
                                                                .tables
                                                                .action(action_id)
                                                                .map(|d| d.server_target_type == 1)
                                                                .unwrap_or(false)
                                                            {
                                                                let rfs = reward_task_server_action(
                                                                    engine,
                                                                    action_id,
                                                                    &mut pst,
                                                                    &mut items,
                                                                    &mut roster,
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    false,
                                                                );
                                                                if !rfs.is_empty() {
                                                                    let at = sframes
                                                                        .iter()
                                                                        .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                        .unwrap_or(sframes.len());
                                                                    sframes.splice(at..at, rfs);
                                                                }
                                                            }
                                                            if finished {
                                                                pst.side_tasks.remove(&tid.to_string());
                                                                pst.accepted_tasks.retain(|x| *x != tid);
                                                                if !pst.completed_tasks.contains(&tid) {
                                                                    pst.completed_tasks.push(tid);
                                                                }
                                                            } else {
                                                                let mut next_saved = crate::progression::SideTask::from_state(&ts);
                                                                next_saved.subquest = saved.subquest;
                                                                pst.side_tasks.insert(tid.to_string(), next_saved);
                                                            }
                                                            // Side-task actions can also carry server_target_type 15
                                                            // (start authored subquest); mirror the main-task path.
                                                            if progress > 0 {
                                                                if let Some(ad) = engine.tables.action(action_id) {
                                                                    if ad.server_target_type == 15 {
                                                                        if let Some(child_id) = ad.server_param1.trim().parse::<u32>().ok() {
                                                                            let ckey = child_id.to_string();
                                                                            if !pst.side_tasks.contains_key(&ckey)
                                                                                && !pst.completed_tasks.contains(&child_id)
                                                                            {
                                                                                if let Some(cts) = tasks::TaskState::start(&engine.tables, child_id) {
                                                                                    let ntf = tasks::sc_task_progress_ntf(
                                                                                        &cts.encode_task_data(&engine.tables),
                                                                                        tasks::UPDATE_NEW,
                                                                                    );
                                                                                    pst.side_tasks.insert(
                                                                                        ckey,
                                                                                        crate::progression::SideTask::from_state_subquest(&cts),
                                                                                    );
                                                                                    let at = sframes
                                                                                        .iter()
                                                                                        .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                                        .unwrap_or(sframes.len());
                                                                                    sframes.insert(at, (tasks::CMD_SC_TASK_PROGRESS_NTF, ntf));
                                                                                    info!("#{n} side subquest {child_id} started by action {action_id}");
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if finished {
                                                                finalize_finished_tasks(
                                                                    engine,
                                                                    &mut pst,
                                                                    &mut items,
                                                                    &mut roster,
                                                                    &mut ach,
                                                                    task_state.as_ref(),
                                                                    &[tid],
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    &mut sframes,
                                                                    &mut pending_awards,
                                                                    n,
                                                                );
                                                            }
                                                            let sync = sync_team_world_frames(&cfg.data_dir, &account, &mut pst, &task_state, &[]);
                                                            sframes.extend(sync);
                                                            let side_done_before = pst.completed_tasks.len();
                                                            progress_side_waits(
                                                                engine,
                                                                &mut pst,
                                                                &mut items,
                                                                &mut roster,
                                                                &mut ach,
                                                                task_state.as_ref(),
                                                                &cfg.data_dir,
                                                                &account,
                                                                current_map as u64,
                                                                &mut sframes,
                                                                &mut pending_awards,
                                                                n,
                                                            );
                                                            if pst.completed_tasks.len() > side_done_before {
                                                                if let Some(st) = task_state.as_mut() {
                                                                    let mut mwf = Vec::new();
                                                                    progress_main_with_finalize(
                                                                        engine, st, &mut pst, &mut items,
                                                                        &mut roster, &mut ach, &cfg.data_dir,
                                                                        &account, current_map as u64,
                                                                        &mut mwf, &mut pending_awards, n,
                                                                    );
                                                                    sframes.extend(mwf);
                                                                }
                                                            }
                                                            let finished_via_waits = !pst.side_tasks.contains_key(&tid.to_string())
                                                                && pst.completed_tasks.contains(&tid);
                                                            if finished || finished_via_waits {
                                                                if let Some(st) = task_state.as_mut() {
                                                                    let mut mwf = Vec::new();
                                                                    progress_main_with_finalize(
                                                                        engine, st, &mut pst, &mut items,
                                                                        &mut roster, &mut ach, &cfg.data_dir,
                                                                        &account, current_map as u64,
                                                                        &mut mwf, &mut pending_awards, n,
                                                                    );
                                                                    sframes.extend(mwf);
                                                                }
                                                                if !saved.subquest {
                                                                    sframes.push((10315, crate::progression_net::sc_task_accept_ntf_raw(4, &[], &[(tid, ts.task_type)])));
                                                                }
                                                                if let Some(st) = task_state.as_mut() {
                                                                    let mf = engine.on_server_task_finished(st, tid);
                                                                    sframes.extend(mf);
                                                                    let mut wf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                                    if progress_main_with_finalize(
                                                                        engine,
                                                                        st,
                                                                        &mut pst,
                                                                        &mut items,
                                                                        &mut roster,
                                                                        &mut ach,
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        current_map as u64,
                                                                        &mut wf,
                                                                        &mut pending_awards,
                                                                        n,
                                                                    ) {
                                                                        sframes.extend(wf);
                                                                    }
                                                                    save_progress(
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        role_id,
                                                                        role_gender,
                                                                        &role_name,
                                                                        &second_role_name,
                                                                        role_named,
                                                                        current_map,
                                                                        &Some(st.clone()),
                                                                        &items,
                                                                    );
                                                                }
                                                                info!("#{n} side task {tid} finished");
                                                            }
                                                            if case_applied && !case_frames.is_empty() {
                                                                let at = sframes
                                                                    .iter()
                                                                    .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                    .unwrap_or(sframes.len());
                                                                sframes.splice(at..at, case_frames);
                                                            }
                                                            if let Err(e) = pst.save(&cfg.data_dir, &account) {
                                                                warn!("#{n} side task {tid} save failed: {e}");
                                                            } else {
                                                                pstate = pst;
                                                            }
                                                            let ul = unlock_diff_frames(
                                                                &mut known_conditions,
                                                                &mut known_features,
                                                                &task_state,
                                                                &pstate,
                                                            );
                                                            sframes.extend(ul);
                                                            if let Some(ad) = engine.tables.action(action_id) {
                                                                let sid = ad.step_id.trim().parse::<u64>().unwrap_or(0);
                                                                unlock_task_collection_step(&cfg.data_dir, &account, sid, &mut sframes);
                                                            }
                                                            if !sframes.iter().any(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE) {
                                                                sframes.push((
                                                                    tasks::CMD_SC_TASK_ACTION_UPDATE,
                                                                    tasks::sc_task_action_update(action_id, task_type, progress, 1),
                                                                ));
                                                            }
                                                            // Side completion finalizes rewards through the
                                                            // shared deferred award queue; flush it in this
                                                            // reply burst (this branch continues before the
                                                            // normal end-of-request flush).
                                                            if !pending_awards.is_empty() {
                                                                sframes.append(&mut pending_awards);
                                                            }
                                                            sframes.extend(drain_pending_udp_world(&cfg.data_dir, &account));
                                                            if let Err(e) = g3_commit_now!() {
                                                                warn!(
                                                                    "#{n} G3 gameplay commit rejected cmd={} reason={}",
                                                                    tasks::CMD_CS_TASK_ACTION_UPDATE,
                                                                    safe_reason(&e)
                                                                );
                                                                release_lease_now!();
                                                                break 'conn;
                                                            }
                                                            for (rcmd, rbody) in sframes {
                                                                let envbytes = proto::build_envelope(rcmd, &rbody);
                                                                if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                                    tx_seq += 1;
                                                                    match socket.write_all(&fr).await {
                                                                        Ok(()) => info!("#{n} sent app cmd={rcmd} ({} bytes)", fr.len()),
                                                                        Err(e) => warn!("#{n} side task write failed: {e}"),
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                    continue;
                                                }

                                                let mut newly_finished_ids: Vec<u32> = Vec::new();
                                                let mut temp_cleanup_hit: Option<tts::TempSource> = None;
                                                if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                    if task_state.is_none() {
                                                        task_state = TaskState::start(&engine.tables, tasks::FIRST_TASK_ID);
                                                    }
                                                    if let Some(st) = task_state.as_mut() {
                                                        let prev_finished = st.finished.len();
                                                        let pos = engine.action_step_index_pub(st, action_id);
                                                        let action_def_pre = engine.tables.action(action_id);
                                                        let action_supported = action_def_pre
                                                            .map(|d| server_action_type_supported(d.server_target_type))
                                                            .unwrap_or(false);
                                                        let step_ok = pos
                                                            .map(|p| p == st.step_idx || (p > st.step_idx && engine.can_jump_to_action_step(st, action_id)))
                                                            .unwrap_or(false);
                                                        let valid = task_type == st.task_type && step_ok && action_supported;
                                                        let late = pos.map(|p| p < st.step_idx).unwrap_or(false);
                                                        let already_done = st.progress.get(&action_id).copied().unwrap_or(0) >= progress.max(1);
                                                        let action_premature = valid
                                                            && progress > 0
                                                            && action_def_pre
                                                                .map(|d| {
                                                                    server_authoritative_action(d.server_target_type)
                                                                        && !action_authorized(
                                                                            &pstate,
                                                                            &items,
                                                                            &roster,
                                                                            d,
                                                                            current_map as u64,
                                                                            st.task_id,
                                                                            action_id,
                                                                            &cfg.data_dir,
                                                                            &account,
                                                                        )
                                                                })
                                                                .unwrap_or(false);
                                                        let mut case_frames: Vec<(u32, Vec<u8>)> = Vec::new();
                                                        let mut case_err: Option<String> = None;
                                                        let mut case_applied = false;
                                                        if valid && progress > 0 {
                                                            if let Some(def) = action_def_pre {
                                                                if matches!(def.server_target_type, 7 | 8 | 17 | 18 | 34 | 35 | 36) {
                                                                    match evaluate_case_action(&mut pstate, def) {
                                                                        Ok(f) => { case_frames = f; case_applied = true; }
                                                                        Err(e) => case_err = Some(e),
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        if late && task_type == st.task_type && action_supported {
                                                            // Official accepts a late report for the
                                                            // step the client just left (e.g.
                                                            // 1100203400 after time completion or
                                                            // 9100100900 after the exit step) with a
                                                            // normal progress echo and no state change.
                                                            frames = vec![(tasks::CMD_SC_TASK_ACTION_UPDATE, tasks::sc_task_action_update(action_id, task_type, progress.max(1), 1))];
                                                        } else if !valid || case_err.is_some() {
                                                            if let Some(e) = &case_err {
                                                                info!("#{n} case action {action_id} pending barrier: {e}");
                                                            }
                                                            frames = vec![(tasks::CMD_SC_TASK_ACTION_UPDATE, tasks::sc_task_action_update_result(1202, action_id, task_type, progress, 1))];
                                                        } else if already_done {
                                                            frames = vec![(tasks::CMD_SC_TASK_ACTION_UPDATE, tasks::sc_task_action_update_result(1203, action_id, task_type, progress, 1))];
                                                        } else if action_premature {
                                                            frames = vec![(tasks::CMD_SC_TASK_ACTION_UPDATE, tasks::sc_task_action_update_result(1202, action_id, task_type, progress, 1))];
                                                        } else {
                                                            // Type 2: atomic authored item-pair hand-in.
                                                            // Deduct only on the client's interactive action
                                                            // report; never on login. Missing components keep
                                                            // the action pending at the 1202 barrier.
                                                            let mut spend_fail = false;
                                                            let mut spend_frames: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if let Some(def) = action_def_pre {
                                                                if def.server_target_type == 2 {
                                                                    if progress != 1 {
                                                                        // A hand-in completes exactly once (0 -> 1);
                                                                        // zero reports must not spend and oversized
                                                                        // reports cannot be used to defeat dedupe.
                                                                        spend_fail = true;
                                                                    } else {
                                                                    let cost = crate::item_spend::parse_cost(&def.server_param1);
                                                                    let before_items = items.clone();
                                                                    if crate::item_spend::spend(&mut items, &cost).is_some() {
                                                                        if crate::progression::save_bag(&cfg.data_dir, &account, &items).is_err() {
                                                                            items = before_items;
                                                                            spend_fail = true;
                                                                        } else {
                                                                        let mut lefts: Vec<(u32, u32)> = Vec::new();
                                                                        for &(id, _) in &cost {
                                                                            if !lefts.iter().any(|(i, _)| *i == id) {
                                                                                lefts.push((id, crate::progression::bag_count(&items, id)));
                                                                            }
                                                                        }
                                                                        spend_frames.push(crate::progression_net::bag_change_frame(31, &lefts));
                                                                        }
                                                                    } else {
                                                                        spend_fail = true;
                                                                    }
                                                                    }
                                                                }
                                                            }
                                                            if spend_fail {
                                                                frames = vec![(tasks::CMD_SC_TASK_ACTION_UPDATE, tasks::sc_task_action_update_result(1202, action_id, task_type, progress, 1))];
                                                            } else {
                                                            // A persistent object that grants a story temp
                                                            // team ends when its RemovePersistent action
                                                            // (target_type 6) newly completes. Capture the
                                                            // accepted transition BEFORE advancement clears
                                                            // TaskState::progress, and never fire for
                                                            // repeated/unrelated 10303s.
                                                            if let Some(def) = action_def_pre {
                                                                let before = st.progress.get(&action_id).copied().unwrap_or(0);
                                                                temp_cleanup_hit = tts::accepted_action_cleanup(
                                                                    &pstate.temp_team,
                                                                    def.target_type,
                                                                    def.task_type,
                                                                    &def.client_param1,
                                                                    before,
                                                                    progress,
                                                                );
                                                            }
                                                            frames = engine.on_action_update(st, action_id, task_type, progress);
                                                            if let Some(ad) = action_def_pre {
                                                                let sid = ad.step_id.trim().parse::<u64>().unwrap_or(0);
                                                                unlock_task_collection_step(&cfg.data_dir, &account, sid, &mut frames);
                                                            }
                                                            if !spend_frames.is_empty() {
                                                                let at = frames
                                                                    .iter()
                                                                    .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                    .unwrap_or(frames.len());
                                                                frames.splice(at..at, spend_frames);
                                                            }
                                                            let action_def = action_def_pre;
                                                            {
                                                                let mut wf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                                if progress_main_with_finalize(engine, st, &mut pstate, &mut items, &mut roster, &mut ach, &cfg.data_dir, &account, current_map as u64, &mut wf, &mut pending_awards, n) {
                                                                    frames.extend(wf);
                                                                }
                                                                if progress_side_waits(engine, &mut pstate, &mut items, &mut roster, &mut ach, Some(&*st), &cfg.data_dir, &account, current_map as u64, &mut frames, &mut pending_awards, n) {
                                                                    let _ = pstate.save(&cfg.data_dir, &account);
                                                                }
                                                                let mut aframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                                if prepare_affinity_step(&cfg.data_dir, &account, engine, st, current_map as u64, &mut aframes) {
                                                                    frames.extend(aframes);
                                                                }
                                                            }
                                                            if case_applied {
                                                                if !case_frames.is_empty() {
                                                                    let at = frames
                                                                        .iter()
                                                                        .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                        .unwrap_or(frames.len());
                                                                    frames.splice(at..at, case_frames);
                                                                }
                                                                if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                                    warn!("#{n} case state save failed: {e}");
                                                                }
                                                            }
                                                            // server_target_type 15 starts an authored subquest
                                                            // (official 1797929621 #4612-4614: 10302 NEW child,
                                                            // 10304 parent ack, 10302 parent next step).
                                                            if progress > 0 && action_def.map(|d| d.server_target_type == 15).unwrap_or(false) {
                                                                if let Some(child_id) = action_def
                                                                    .and_then(|d| d.server_param1.trim().parse::<u32>().ok())
                                                                {
                                                                    let ckey = child_id.to_string();
                                                                    if !pstate.side_tasks.contains_key(&ckey)
                                                                        && !pstate.completed_tasks.contains(&child_id)
                                                                    {
                                                                        if let Some(cts) = tasks::TaskState::start(&engine.tables, child_id) {
                                                                            let ntf = tasks::sc_task_progress_ntf(
                                                                                &cts.encode_task_data(&engine.tables),
                                                                                tasks::UPDATE_NEW,
                                                                            );
                                                                            pstate.side_tasks.insert(
                                                                                ckey,
                                                                                crate::progression::SideTask::from_state_subquest(&cts),
                                                                            );
                                                                            if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                                                warn!("#{n} subquest {child_id} save failed: {e}");
                                                                            }
                                                                            let at = frames
                                                                                .iter()
                                                                                .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                                .unwrap_or(frames.len());
                                                                            frames.insert(at, (tasks::CMD_SC_TASK_PROGRESS_NTF, ntf));
                                                                            info!("#{n} subquest {child_id} started by action {action_id}");
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            // Execute server-target item rewards
                                                            // (server_target_type 1) and insert them
                                                            // before the 10304 echo, matching
                                                            // official 1797940676 #1005-1007.
                                                            if progress > 0 && action_def.map(|d| d.server_target_type == 1).unwrap_or(false) {
                                                                let defer_newcomer = {
                                                                    let nc = story_newcomers(engine, st);
                                                                    action_def
                                                                        .map(|d| task_server_reward_list(&d.server_param1))
                                                                        .unwrap_or_default()
                                                                        .iter()
                                                                        .any(|(iid, _)| {
                                                                            crate::progression::tables()
                                                                                .map(|tb| {
                                                                                    tb.item_use_type(*iid) == 6
                                                                                        && tb.item_param(*iid)
                                                                                            .first()
                                                                                            .map(|cid| nc.contains(cid))
                                                                                            .unwrap_or(false)
                                                                                })
                                                                                .unwrap_or(false)
                                                                        })
                                                                };
                                                                if defer_newcomer {
                                                                    // Story newcomer presentation (10107, 10206,
                                                                    // marked 10217 pair) is emitted by the
                                                                    // dedicated story_newcomers path below.
                                                                    // Record the receipt only after the roster
                                                                    // save succeeds.
                                                                    pending_newcomer_action = Some(action_id);
                                                                } else {
                                                                    let rfs = reward_task_server_action(
                                                                        engine,
                                                                        action_id,
                                                                        &mut pstate,
                                                                        &mut items,
                                                                        &mut roster,
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        false,
                                                                    );
                                                                    if !rfs.is_empty() {
                                                                        wallet = pstate.wallet(1);
                                                                        let at = frames
                                                                            .iter()
                                                                            .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                            .unwrap_or(frames.len());
                                                                        frames.splice(at..at, rfs);
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        }

                                                        let passed: Vec<String> = st.steps_passed.drain(..).collect();
                                                        ach_on_steps(&mut ach, &passed, &cfg.data_dir, &account, &mut pending_awards);
                                                        if st.finished.len() > prev_finished {
                                                            let finished_now: Vec<u32> = st.finished[prev_finished..]
                                                                .iter()
                                                                .map(|(t, _)| *t)
                                                                .collect();
                                                            finalize_finished_tasks(
                                                                engine,
                                                                &mut pstate,
                                                                &mut items,
                                                                &mut roster,
                                                                &mut ach,
                                                                Some(&*st),
                                                                &finished_now,
                                                                &cfg.data_dir,
                                                                &account,
                                                                &mut frames,
                                                                &mut pending_awards,
                                                                n,
                                                            );
                                                            newly_finished_ids = finished_now;
                                                        }
                                                        {
                                                            let mut aframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if prepare_affinity_step(&cfg.data_dir, &account, engine, st, current_map as u64, &mut aframes) {
                                                                frames.extend(aframes);
                                                            }
                                                            let mut lframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if deliver_story_letters_active(&cfg.data_dir, &account, Some(st.task_id), &pstate, &mut lframes) {
                                                                frames.extend(lframes);
                                                            }
                                                        }
                                                        save_progress(&cfg.data_dir, &account, role_id, role_gender, &role_name, &second_role_name, role_named, current_map, &Some(st.clone()), &items);
                                                    }
                                                }
                                                if task_state.is_some() {
                                                    let sync = sync_team_world_frames(
                                                        &cfg.data_dir,
                                                        &account,
                                                        &mut pstate,
                                                        &task_state,
                                                        &[],
                                                    );
                                                    if !sync.is_empty() {
                                                        info!("#{n} team/world sync pushed {} frames (level={} exp={} world={}/{})", sync.len(), pstate.team_level, pstate.team_exp, pstate.world_level, pstate.world_level_max);
                                                    }
                                                    frames.extend(sync);
                                                }
                                                if task_state.is_some() {
                                                    let ul = unlock_diff_frames(
                                                        &mut known_conditions,
                                                        &mut known_features,
                                                        &task_state,
                                                        &pstate,
                                                    );
                                                    if !ul.is_empty() {
                                                        info!("#{n} unlock diff pushed {} frame(s)", ul.len());
                                                        frames.extend(ul);
                                                    }
                                                }
                                                if let (Some(engine), Some(st)) = (
                                                    TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    task_state.as_ref(),
                                                ) {
                                                    for cid_new in story_newcomers(engine, st) {
                                                        if !roster.contains(&cid_new) {
                                                            roster.push(cid_new);
                                                            save_roster(&cfg.data_dir, &account, &roster);
                                                            info!("#{n} story newcomer granted: character {cid_new}");
                                                            let nf = newcomer_frames(cid_new);
                                                            let at = frames
                                                                .iter()
                                                                .position(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
                                                                .unwrap_or(frames.len());
                                                            for (off, frame) in nf.into_iter().enumerate() {
                                                                frames.insert(at + off, frame);
                                                            }
                                                        }
                                                    }
                                                    if let Some(naid) = pending_newcomer_action {
                                                        let key = naid.to_string();
                                                        if !pstate.task_rewards_claimed.iter().any(|x| x == &key) {
                                                            pstate.task_rewards_claimed.push(key);
                                                        }
                                                        if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                            warn!("#{n} newcomer reward ledger save failed: {e}");
                                                        }
                                                    }
                                                }
                                                // state-based achievement events follow team level and roster changes
                                                {
                                                    let done = ach_reconcile(&mut ach, &char_state, &task_state, &pstate);
                                                    if !done.is_empty() {
                                                        let now_ms = std::time::SystemTime::now()
                                                            .duration_since(std::time::UNIX_EPOCH)
                                                            .map(|d| d.as_millis() as u64)
                                                            .unwrap_or(0);
                                                        for aid in done {
                                                            if !ach.claimed.contains(&aid) {
                                                                frames.push((
                                                                        proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                                                                        proto::sc_achievement_complete(aid, 1, now_ms),
                                                                    ));
                                                            }
                                                        }
                                                        ach.save(&cfg.data_dir, &account);
                                                    }
                                                }
                                                // newbie progress follows the same state changes
                                                {
                                                    let ws_now = load_world_state(&cfg.data_dir, &account);
                                                    let days_now = load_login_days(&cfg.data_dir, &account);
                                                    let ctx = EventCtx {
                                                        char_state: &char_state,
                                                        items: items.as_slice(),
                                                        task_state: &task_state,
                                                        world: &ws_now,
                                                        login_days: days_now,
                                                        house_count: pstate.house.owned.len() as u32,
                                                        dungeon_finishes: &pstate.dungeon.finish_counts,
                                                    };
                                                    if let Some(fr) = newbie_sync_frame(&cfg.data_dir, &account, &ctx) {
                                                        frames.push(fr);
                                                    }
                                                }
                                                // Removing the persistent object that granted an
                                                // active story temp source ends that source: pop it
                                                // and restore the next stacked source or the full
                                                // saved normal team (10133 + 20802 per member).
                                                let mut pushes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                if let Some(src) = temp_cleanup_hit {
                                                    if team.is_empty() {
                                                        refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                    }
                                                    if let Some(rsp) = tts::remove_active_source(&mut pstate, src, &team, team_slot) {
                                                        if rsp.changed && !account.is_empty() {
                                                            if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                                warn!("#{n} temp team cleanup save failed: {e}");
                                                            }
                                                        }
                                                        pushes.extend(rsp.before_reply);
                                                        pushes.push((proto::CMD_SC_SET_TMP_TEAM_RSP, rsp.body));
                                                        pushes.extend(rsp.after_reply);
                                                        info!("#{n} temp team source removed (action {action_id} src={}:{}) active={}", src.team_type, src.src, pstate.temp_team.active.len());
                                                    }
                                                }
                                                if frames.is_empty() {
                                                    // Official always echoes a valid 10304 for every 10303;
                                                    // an empty body decodes as no progress echo.
                                                    frames.push((
                                                        tasks::CMD_SC_TASK_ACTION_UPDATE,
                                                        tasks::sc_task_action_update(action_id, task_type, progress, 1),
                                                    ));
                                                }
                                                frames.extend(drain_pending_udp_world(&cfg.data_dir, &account));
                                                if let Err(e) = g3_commit_now!() {
                                                    warn!(
                                                        "#{n} G3 gameplay commit rejected cmd={} reason={}",
                                                        tasks::CMD_CS_TASK_ACTION_UPDATE,
                                                        safe_reason(&e)
                                                    );
                                                    release_lease_now!();
                                                    break 'conn;
                                                }
                                                for (rcmd, rbody) in frames {
                                                    let envbytes = proto::build_envelope(rcmd, &rbody);
                                                    if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                        tx_seq += 1;
                                                        match socket.write_all(&fr).await {
                                                            Ok(()) => info!("#{n} task action update cmd={rcmd} ({} bytes)", fr.len()),
                                                            Err(e) => warn!("#{n} task action update write failed: {e}"),
                                                        }
                                                    }
                                                }
                                                for (xcmd, xbody) in pushes {
                                                    let envbytes = proto::build_envelope(xcmd, &xbody);
                                                    if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                        tx_seq += 1;
                                                        match socket.write_all(&fr).await {
                                                            Ok(()) => info!("#{n} sent app cmd={xcmd} ({} bytes)", fr.len()),
                                                            Err(e) => warn!("#{n} app push write failed: {e}"),
                                                        }
                                                    }
                                                }
                                                continue;
                                            }
                                            if env.cmd == proto::CMD_CS_FIN_ENTER_MAP {
                                                let f = proto::parse_fields(env.body);
                                                let req_role = proto::field_varint(&f, 1).unwrap_or(0);
                                                let rid = if role_id != 0 { role_id } else if req_role != 0 { req_role } else { ROLE_ID };
                                                let map_id = proto::field_varint(&f, 2).unwrap_or(proto::WORLD_MAP_ID);
                                                let map_type = proto::field_varint(&f, 3).unwrap_or(0) as u32;
                                                let mut ws = load_world_state(&cfg.data_dir, &account);
                                                let ws_changed = apply_map_transition_world(&mut ws, map_id, map_type);
                                                if ws_changed {
                                                    save_world_state(&cfg.data_dir, &account, &ws);
                                                }
                                                let last_loc = if !is_instance_map(map_id, map_type)
                                                    && ws.host_map_id != 0
                                                    && ws.host_map_id / 1000 == map_id / 1000
                                                {
                                                    Some(ws.host_pos)
                                                } else {
                                                    None
                                                };
                                                let born_pos_type = if is_instance_map(map_id, map_type) {
                                                    2
                                                } else if last_loc.is_some() {
                                                    1
                                                } else if ws.current_savepoint == 0 {
                                                    2
                                                } else {
                                                    0
                                                };
                                                let world_map_id = if is_instance_map(map_id, map_type) {
                                                    if ws.host_map_id != 0 {
                                                        ws.host_map_id
                                                    } else {
                                                        100_001_001_001
                                                    }
                                                } else {
                                                    map_id
                                                };
                                                let mut early_frames: Vec<(u32, Vec<u8>)> = Vec::new();
                                                // Temp-team teardown when the client skips 10013 and
                                                // finishes map entry directly with 10015: map-entry
                                                // sync expires the departed map source with 23303
                                                // before the 10016 snapshot (idempotent when 10013
                                                // already ran it).
                                                if task_state.is_none() {
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        task_state = TaskState::start(&engine.tables, tasks::FIRST_TASK_ID);
                                                    }
                                                }
                                                if team.is_empty() {
                                                    if roster.is_empty() {
                                                        roster = load_roster(&cfg.data_dir, &account, proto::main_character_id(role_gender));
                                                    }
                                                    refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                }
                                                let effective_context = map_entry_effective_context(
                                                    map_id,
                                                    MAP_TEAMS.get().and_then(|o| o.as_ref()),
                                                    TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    task_state.as_ref(),
                                                );
                                                let map_team_res = MAP_TEAMS
                                                    .get()
                                                    .and_then(|o| o.as_ref())
                                                    .and_then(|t| t.resolve(map_id, effective_context, role_gender));
                                                let role_id_eff = if role_id != 0 { role_id } else { role_id_for(&account) };
                                                let (tmp_frames, temp_changed) = tts::sync_map_entry_ctx(
                                                    &mut pstate,
                                                    role_id_eff,
                                                    map_id,
                                                    effective_context,
                                                    map_team_res.as_ref(),
                                                    &team,
                                                    team_slot,
                                                );
                                                if temp_changed {
                                                    if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                        warn!("#{n} temp team 10015 save failed: {e}");
                                                    }
                                                }
                                                early_frames.extend(tmp_frames);
                                                // Official 10015 flow: active side tasks receive
                                                // their server map-entry advancement before the
                                                // 10016 snapshot (1797940676 #590-595). For Mind
                                                // Palace this moves 91001 91001001 -> 91001002 and
                                                // pushes 10302, activating the client task action
                                                // PlayScenarioAndWaitingToEnd(20027).
                                                if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                    let tids: Vec<u32> = pstate
                                                        .side_tasks
                                                        .keys()
                                                        .filter_map(|k| k.parse::<u32>().ok())
                                                        .filter(|tid| engine.task_concerns_map(*tid, map_id))
                                                        .collect();
                                                    let mut side_changed = false;
                                                    for tid in tids {
                                                        let Some(saved) = pstate.side_tasks.get(&tid.to_string()).cloned() else { continue };
                                                        let mut ts = saved.to_state();
                                                        let prev_fin = ts.finished.len();
                                                        let mut sframes = engine.on_enter_map_side(&mut ts, map_id);
                                                        if sframes.is_empty() {
                                                            // Side return/map-open (type 46) actions complete when the
                                                            // player enters their authored target map even if the task
                                                            // was already rolled back to the return step (e.g. 11004).
                                                            let mid_s = map_id.to_string();
                                                            let opens_target = ts.actions(&engine.tables).iter().any(|aid| {
                                                                engine.tables.action(*aid).map(|d| d.server_target_type == 46 && d.server_param1.trim() == mid_s).unwrap_or(false)
                                                            });
                                                            if opens_target {
                                                                sframes = engine.on_exit_instance_map_side(&mut ts);
                                                            }
                                                        }
                                                        if sframes.is_empty() {
                                                            continue;
                                                        }
                                                        let passed: Vec<String> = ts.steps_passed.drain(..).collect();
                                                        ach_on_steps(&mut ach, &passed, &cfg.data_dir, &account, &mut pending_awards);
                                                        let finished = ts.finished.len() > prev_fin
                                                            && ts.finished.iter().any(|(t, _)| *t == tid);
                                                        if finished {
                                                            pstate.side_tasks.remove(&tid.to_string());
                                                            pstate.accepted_tasks.retain(|x| *x != tid);
                                                            if !pstate.completed_tasks.contains(&tid) {
                                                                pstate.completed_tasks.push(tid);
                                                            }
                                                            finalize_finished_tasks(
                                                                engine,
                                                                &mut pstate,
                                                                &mut items,
                                                                &mut roster,
                                                                &mut ach,
                                                                task_state.as_ref(),
                                                                &[tid],
                                                                &cfg.data_dir,
                                                                &account,
                                                                &mut sframes,
                                                                &mut pending_awards,
                                                                n,
                                                            );
                                                            if !saved.subquest {
                                                                sframes.push((10315, crate::progression_net::sc_task_accept_ntf_raw(4, &[], &[(tid, ts.task_type)])));
                                                            }
                                                            if let Some(st) = task_state.as_mut() {
                                                                let mf = engine.on_server_task_finished(st, tid);
                                                                sframes.extend(mf);
                                                                let mut mwf = Vec::new();
                                                                progress_main_with_finalize(
                                                                    engine, st, &mut pstate, &mut items,
                                                                    &mut roster, &mut ach, &cfg.data_dir,
                                                                    &account, current_map as u64,
                                                                    &mut mwf, &mut pending_awards, n,
                                                                );
                                                                sframes.extend(mwf);
                                                            }
                                                            info!("#{n} side task {tid} finished on map enter {map_id}");
                                                        } else {
                                                            pstate.side_tasks.insert(tid.to_string(), crate::progression::SideTask::from_state(&ts));
                                                        }
                                                        side_changed = true;
                                                        info!(
                                                            "#{n} side task {tid} map-enter map={map_id} step={:?} frames={}",
                                                            ts.step_id(&engine.tables),
                                                            sframes.len()
                                                        );
                                                        early_frames.extend(sframes);
                                                    }
                                                    // Always run the server-wait sweep after map entry.
                                                    // A side task can sit on a host-map server wait
                                                    // (e.g. 11004072 type31 NPC 12020016, 11004073
                                                    // type46 return) without on_enter_map_side/type46
                                                    // emitting a frame; skipping the sweep left those
                                                    // waits pending until the next client action.
                                                    let before_me = pstate.completed_tasks.len();
                                                    if progress_side_waits(
                                                        engine, &mut pstate, &mut items, &mut roster,
                                                        &mut ach, task_state.as_ref(), &cfg.data_dir,
                                                        &account, current_map as u64,
                                                        &mut early_frames, &mut pending_awards, n,
                                                    ) {
                                                        side_changed = true;
                                                    }
                                                    if pstate.completed_tasks.len() > before_me {
                                                        side_changed = true;
                                                        if let Some(st) = task_state.as_mut() {
                                                            let mut mwf = Vec::new();
                                                            progress_main_with_finalize(
                                                                engine, st, &mut pstate, &mut items,
                                                                &mut roster, &mut ach, &cfg.data_dir,
                                                                &account, current_map as u64,
                                                                &mut mwf, &mut pending_awards, n,
                                                            );
                                                            early_frames.extend(mwf);
                                                        }
                                                    }
                                                    if side_changed {
                                                        if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                            warn!("#{n} side map-enter save failed: {e}");
                                                        }
                                                    }
                                                }
                                                // Leaving an instance back to the open world closes
                                                // exit/return steps on active side tasks and lets the
                                                // waiting main step advance, or applies the table-driven
                                                // abandonment rollback. Runs before 10016 so the snapshot
                                                // already carries the restored steps.
                                                let exited_map = if last_instance_map_id != 0 { last_instance_map_id } else { current_map };
                                                if map_type == 0 && (last_map_was_instance || pending_instance_exit) {
                                                    current_map = map_id;
                                                    session_reg_progress(n as u32, &account, None, Some(map_id), true);
                                                    last_map_was_instance = false;
                                                    pending_instance_exit = false;
                                                    last_instance_map_id = 0;
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        let tids: Vec<u32> = pstate
                                                            .side_tasks
                                                            .keys()
                                                            .filter_map(|k| k.parse::<u32>().ok())
                                                            .filter(|tid| engine.task_concerns_map(*tid, exited_map))
                                                            .collect();
                                                        let mut changed = false;
                                                        for tid in tids {
                                                            let Some(saved) = pstate
                                                                .side_tasks
                                                                .get(&tid.to_string())
                                                                .cloned()
                                                            else {
                                                                continue;
                                                            };
                                                            let mut ts = saved.to_state();
                                                            let prev_fin = ts.finished.len();
                                                            let mut ef = engine.on_exit_instance_map_side(&mut ts);
                                                            if ts.finished.len() == prev_fin {
                                                                if let Some(rb) = engine.rollback_on_abandon(&mut ts) {
                                                                    ef.push((tasks::CMD_SC_TASK_PROGRESS_NTF, rb));
                                                                }
                                                            }
                                                            if ef.is_empty() && ts.finished.len() == prev_fin {
                                                                continue;
                                                            }
                                                            early_frames.extend(ef);
                                                            changed = true;
                                                            if ts.finished.len() > prev_fin {
                                                                pstate.side_tasks.remove(&tid.to_string());
                                                                if !pstate.completed_tasks.contains(&tid) {
                                                                    pstate.completed_tasks.push(tid);
                                                                }
                                                                finalize_finished_tasks(
                                                                    engine,
                                                                    &mut pstate,
                                                                    &mut items,
                                                                    &mut roster,
                                                                    &mut ach,
                                                                    task_state.as_ref(),
                                                                    &[tid],
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    &mut early_frames,
                                                                    &mut pending_awards,
                                                                    n,
                                                                );
                                                                if let Some(st) = task_state.as_mut() {
                                                                    let mf = engine.on_server_task_finished(st, tid);
                                                                    early_frames.extend(mf);
                                                                }
                                                            } else {
                                                                pstate.side_tasks.insert(
                                                                    tid.to_string(),
                                                                    crate::progression::SideTask::from_state(&ts),
                                                                );
                                                            }
                                                        }
                                                        if changed {
                                                            let before_exit = pstate.completed_tasks.len();
                                                            progress_side_waits(
                                                                engine, &mut pstate, &mut items, &mut roster,
                                                                &mut ach, task_state.as_ref(), &cfg.data_dir,
                                                                &account, current_map as u64,
                                                                &mut early_frames, &mut pending_awards, n,
                                                            );
                                                            if pstate.completed_tasks.len() > before_exit {
                                                                if let Some(st) = task_state.as_mut() {
                                                                    let mut mwf = Vec::new();
                                                                    progress_main_with_finalize(
                                                                        engine, st, &mut pstate, &mut items,
                                                                        &mut roster, &mut ach, &cfg.data_dir,
                                                                        &account, current_map as u64,
                                                                        &mut mwf, &mut pending_awards, n,
                                                                    );
                                                                    early_frames.extend(mwf);
                                                                }
                                                            }
                                                            let _ = pstate.save(&cfg.data_dir, &account);
                                                        }
                                                        // Main rollback is scoped to tasks actually linked to the
                                                        // exited instance (direct map event or a type 20 wait on a
                                                        // side task that belongs to this instance).
                                                        if let Some(st) = task_state.as_mut() {
                                                            let linked = engine.task_concerns_map(st.task_id, exited_map)
                                                                || engine
                                                                    .step_wait_tasks(st)
                                                                    .iter()
                                                                    .any(|tid| engine.task_concerns_map(*tid, exited_map));
                                                            if !linked {
                                                                info!("#{n} skip main rollback for unrelated task {} on exit of {exited_map}", st.task_id);
                                                            } else if let Some(rb) = engine.rollback_on_abandon(st) {
                                                                info!("#{n} main task rolled back on instance exit: step={:?}", st.step_id(&engine.tables));
                                                                early_frames.push((tasks::CMD_SC_TASK_PROGRESS_NTF, rb));
                                                                changed = true;
                                                            }
                                                        }
                                                        if changed {
                                                            save_progress(
                                                                &cfg.data_dir,
                                                                &account,
                                                                role_id,
                                                                role_gender,
                                                                &role_name,
                                                                &second_role_name,
                                                                role_named,
                                                                map_id,
                                                                &task_state,
                                                                &items,
                                                            );
                                                        }
                                                    }
                                                }
                                                current_map = map_id;
                                                session_reg_progress(n as u32, &account, None, Some(map_id), true);
                                                last_map_was_instance = is_instance_map(map_id, map_type);
                                                if is_instance_map(map_id, map_type) {
                                                    pending_instance_exit = false;
                                                    last_instance_map_id = map_id;
                                                }
                                                let sync_frames = if task_state.is_some() {
                                                    sync_team_world_frames(&cfg.data_dir, &account, &mut pstate, &task_state, &[])
                                                } else {
                                                    Vec::new()
                                                };
                                                let td_now = match (
                                                    TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    task_state.as_ref(),
                                                ) {
                                                    (Some(engine), Some(st)) => encode_player_task_data_with_side(st, &pstate, &engine.tables),
                                                    _ => Vec::new(),
                                                };
                                                // Reconcile persisted Vitality regeneration before the
                                                // 10016 snapshot; legacy saves with stamina=None stay
                                                // untouched and display the observed 240 default.
                                                let stamina_now_ms = unix_ms();
                                                let stamina_cfg = crate::progression::stamina_config();
                                                let stamina_changed = match stamina_cfg.as_ref() {
                                                    Some(cfg) => pstate.reconcile_stamina(stamina_now_ms, cfg),
                                                    None => false,
                                                };
                                                if stamina_changed {
                                                    if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                        warn!("#{n} stamina reconcile save failed: {e}");
                                                    }
                                                }
                                                let (stamina_now, stamina_fulltime) =
                                                    pstate.stamina_at(stamina_now_ms, stamina_cfg.as_ref());
                                                // RoleInfo.global_conf#3 carries the config-backed
                                                // Vitality display fields (3/4/5). If the authored
                                                // config is unavailable, send no block at all rather
                                                // than inventing or copying recording values.
                                                let global_conf_fields: Vec<(u32, u64)> =
                                                    match stamina_cfg.as_ref() {
                                                        Some(cfg) => cfg.global_conf_fields().to_vec(),
                                                        None => Vec::new(),
                                                    };
                                                let level_snap = (pstate.world_level_max, pstate.world_level, pstate.team_level, pstate.team_exp);
                                                let money_snap: Vec<(u32, u64)> = pstate
                                                    .wallet
                                                    .iter()
                                                    .filter_map(|(k, v)| k.parse::<u32>().ok().map(|mt| (mt, *v)))
                                                    .filter(|(_, v)| *v != 0)
                                                    .collect();
                                                // Official order: task progress/failure frames
                                                // (side map-enter / exit or rollback) precede the
                                                // 10016 snapshot. 10013 already sent 10017, so 10015
                                                // sends only 10016.
                                                let mut replies: Vec<(u32, Vec<u8>)> = Vec::new();
                                                replies.extend(early_frames);
                                                replies.push((
                                                    proto::CMD_SC_FIN_ENTER_MAP,
                                                    proto::sc_fin_enter_map(
                                                        rid,
                                                        map_id,
                                                        &role_name,
                                                        &second_role_name,
                                                        role_gender,
                                                        role_named,
                                                        &ws.savepoints,
                                                        ws.current_savepoint,
                                                        &ws.teleports,
                                                        &td_now,
                                                        level_snap,
                                                        &money_snap,
                                                        stamina_now,
                                                        stamina_fulltime,
                                                        &global_conf_fields,
                                                        world_map_id,
                                                        last_loc,
                                                        born_pos_type,
                                                        34407,
                                                    ),
                                                ));
                                                replies.extend(sync_frames);
        touch_login_days(&cfg.data_dir, &account);
        {
            // Login push and live notify share the same fresh-mail builder.
            replies.extend(build_mail_push_frames(&cfg.data_dir, &account));
        }
        {
            let days_now = load_login_days(&cfg.data_dir, &account);
            let ctx = EventCtx {
                char_state: &char_state,
                items: items.as_slice(),
                task_state: &task_state,
                world: &ws,
                login_days: days_now,
                house_count: pstate.house.owned.len() as u32,
                dungeon_finishes: &pstate.dungeon.finish_counts,
            };
            if let Some(fr) = newbie_sync_frame(&cfg.data_dir, &account, &ctx) {
                replies.push(fr);
            }
        }
        let mut task_frames_out: Vec<(u32, Vec<u8>)> = Vec::new();
        if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                    if task_state.is_none() {
                                                        task_state = TaskState::start(&engine.tables, tasks::FIRST_TASK_ID);
                                                    }
                                                    if let Some(st) = task_state.as_mut() {
                                                        let prev_finished = st.finished.len();
                                                        let mut frames = engine.on_enter_map(st, map_id);
                                                        let mut wf = Vec::new();
                                                        progress_main_with_finalize(
                                                            engine, st, &mut pstate, &mut items,
                                                            &mut roster, &mut ach, &cfg.data_dir,
                                                            &account, map_id,
                                                            &mut wf, &mut pending_awards, n,
                                                        );
                                                        frames.extend(wf);

                                                        let passed: Vec<String> = st.steps_passed.drain(..).collect();
                                                        ach_on_steps(&mut ach, &passed, &cfg.data_dir, &account, &mut pending_awards);

                                                        if st.finished.len() > prev_finished {
                                                            let finished_now: Vec<u32> = st.finished[prev_finished..]
                                                                .iter()
                                                                .map(|(t, _)| *t)
                                                                .collect();
                                                            finalize_finished_tasks(
                                                                engine,
                                                                &mut pstate,
                                                                &mut items,
                                                                &mut roster,
                                                                &mut ach,
                                                                Some(&*st),
                                                                &finished_now,
                                                                &cfg.data_dir,
                                                                &account,
                                                                &mut frames,
                                                                &mut pending_awards,
                                                                n,
                                                            );
                                                        }
                                                        current_map = map_id;
                                                        session_reg_progress(n as u32, &account, None, Some(map_id), true);
                                                        save_progress(&cfg.data_dir, &account, role_id, role_gender, &role_name, &second_role_name, role_named, map_id, &Some(st.clone()), &items);
                                                        {
                                                            let sync = sync_team_world_frames(&cfg.data_dir, &account, &mut pstate, &task_state, &[]);
                                                            frames.extend(sync);
                                                        }
                                                        {
                                                            let ul = unlock_diff_frames(&mut known_conditions, &mut known_features, &task_state, &pstate);
                                                            if !ul.is_empty() {
                                                                frames.extend(ul);
                                                            }
                                                        }
                                                        if task_list_sent {
                                                            task_frames_out = frames;
                                                        }
                                                    }
                                                }
                                                let udp_frames = drain_pending_udp_world(&cfg.data_dir, &account);
                                                if let Err(e) = g3_commit_now!() {
                                                    warn!(
                                                        "#{n} G3 gameplay commit rejected cmd={} reason={}",
                                                        proto::CMD_CS_FIN_ENTER_MAP,
                                                        safe_reason(&e)
                                                    );
                                                    release_lease_now!();
                                                    break 'conn;
                                                }
                                                for (rcmd, rbody) in replies
                                                    .into_iter()
                                                    .chain(task_frames_out.into_iter())
                                                    .chain(udp_frames.into_iter())
                                                {
                                                    let envbytes = proto::build_envelope(rcmd, &rbody);
                                                    if let Some(fr) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                        tx_seq += 1;
                                                        match socket.write_all(&fr).await {
                                                            Ok(()) => info!("#{n} sent app cmd={rcmd} ({} bytes)", fr.len()),
                                                            Err(e) => warn!("#{n} app reply write failed: {e}"),
                                                        }
                                                    }
                                                }
                                                continue;
                                            }
                                            let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
                                            let mut post_reply: Vec<(u32, Vec<u8>)> = Vec::new();
                                            let mut prog_reply: Option<(u32, Vec<u8>)> = None;
                                            let mut progression_frames: Vec<(u32, Vec<u8>)> = Vec::new();
                                            let mut progression_changed = false;
                                            // Selected GES_DungeonCount newbie metric before a
                                            // dungeon finish; only an actual pre/post committed
                                            // change may emit 10852 (20205 result 0 is not proof
                                            // of victory because defeat also returns 0).
                                            let pre_dungeon_metric = if env.cmd == 20204 && !account.is_empty() {
                                                NEWBIE_TABLES
                                                    .get()
                                                    .and_then(|o| o.as_ref())
                                                    .map(|tables| {
                                                        newbie_dungeon_metric(
                                                            tables,
                                                            &pstate.dungeon.finish_counts,
                                                        )
                                                    })
                                            } else {
                                                None
                                            };
                                            // Red-dot snapshot before this request; after the
                                            // handler runs, only real state changes produce 10744
                                            // add/remove frames (mail, achievements, levels, tasks,
                                            // activities, new items, new characters, claims).
                                            let rp_before = if !account.is_empty() {
                                                Some(crate::systems_extras::active_redpoints(
                                                    &pstate,
                                                    &cfg.data_dir,
                                                    &account,
                                                    task_state.as_ref(),
                                                ))
                                            } else {
                                                None
                                            };
                                            // Capture progression-relevant state before the
                                            // command runs; after it, any real mutation triggers the
                                            // general wait/finalize sweep (no per-command allowlist).
                                            let prog_before = if !account.is_empty() {
                                                Some(progression_change_digest(
                                                    &pstate,
                                                    &items,
                                                    &roster,
                                                    wallet,
                                                    &char_state,
                                                    task_state.as_ref(),
                                                ))
                                            } else {
                                                None
                                            };
                                            if !account.is_empty() {
                                                let mut pctx = crate::progression_net::Ctx {
                                                    data_dir: &cfg.data_dir,
                                                    account: &account,
                                                    state: &mut pstate,
                                                    items: &mut items,
                                                    roster: &mut roster,
                                                    role_gender,
                                                    role_id,
                                                    role_name: role_name.clone(),
                                                    role_named,
                                                    task_state: &task_state,
                                                    engine: TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    extra: &mut extra,
                                                };
                                                prog_reply = crate::progression_net::handle(env.cmd, env.body, &mut pctx);
                                            }
                                            if prog_reply.is_some() && env.cmd == crate::progression_net::CMD_CS_SHOP_BUY {
                                                let rf = proto::parse_fields(&env.body);
                                                let shop_id = proto::field_varint(&rf, 1).unwrap_or(0);
                                                let ok = prog_reply
                                                    .as_ref()
                                                    .and_then(|(_, b)| {
                                                        let pf = proto::parse_fields(b);
                                                        proto::field_varint(&pf, 1)
                                                    })
                                                    .unwrap_or(0)
                                                    == 0;
                                                if ok && shop_id != 0 {
                                                    let key = shop_id.to_string();
                                                    *pstate.shop_purchases.entry(key).or_insert(0) += 1;
                                                    let _ = pstate.save(&cfg.data_dir, &account);
                                                }
                                            }
                                            // Case publish (10712) can start authored case tasks; the
                                            // general state-change sweep below handles every wait,
                                            // reward, successor and affinity step for all commands.
                                            if prog_reply.is_some() && env.cmd == 10712 {
                                                if let Some((cid, fresh)) = prog_reply
                                                    .as_ref()
                                                    .and_then(|(_, rb)| case_publish_reply_info(&env.body, rb))
                                                {
                                                    if fresh {
                                                        if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                            let mut cf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            start_case_tasks(
                                                                engine,
                                                                cid,
                                                                task_state.as_ref(),
                                                                &mut pstate,
                                                                &cfg.data_dir,
                                                                &account,
                                                                &mut cf,
                                                            );
                                                            extra.extend(cf);
                                                        }
                                                    }
                                                }
                                            }
                                            wallet = pstate.wallet(1);
                                            char_state = pstate
                                                .chars
                                                .iter()
                                                .filter_map(|(k, v)| k.parse::<u64>().ok().map(|inst| (inst, (v.level.max(1), v.exp))))
                                                .collect();
                                            if let (Some(pre), Some(tables)) = (
                                                pre_dungeon_metric.as_ref(),
                                                NEWBIE_TABLES.get().and_then(|o| o.as_ref()),
                                            ) {
                                                let post = newbie_dungeon_metric(
                                                    tables,
                                                    &pstate.dungeon.finish_counts,
                                                );
                                                if &post != pre {
                                                    let ws_now = load_world_state(&cfg.data_dir, &account);
                                                    let days_now = load_login_days(&cfg.data_dir, &account);
                                                    let ctx = EventCtx {
                                                        char_state: &char_state,
                                                        items: items.as_slice(),
                                                        task_state: &task_state,
                                                        world: &ws_now,
                                                        login_days: days_now,
                                                        house_count: pstate.house.owned.len() as u32,
                                                        dungeon_finishes: &pstate.dungeon.finish_counts,
                                                    };
                                                    if let Some(fr) = newbie_sync_frame(&cfg.data_dir, &account, &ctx) {
                                                        extra.push(fr);
                                                    }
                                                }
                                            }
                                            let done = ach_reconcile(&mut ach, &char_state, &task_state, &pstate);
                                            if !done.is_empty() {
                                                let now_ms = std::time::SystemTime::now()
                                                    .duration_since(std::time::UNIX_EPOCH)
                                                    .map(|d| d.as_millis() as u64)
                                                    .unwrap_or(0);
                                                for aid in done {
                                                    if !ach.claimed.contains(&aid) {
                                                        extra.push((
                                                            proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                                                            proto::sc_achievement_complete(aid, 1, now_ms),
                                                        ));
                                                    }
                                                }
                                                ach.save(&cfg.data_dir, &account);
                                            }
                                            let reply = if prog_reply.is_some() { prog_reply } else { match env.cmd {
                                                proto::CMD_CS_ACCOUNT_LOGIN => 'login: {
                                                    // G2 database mode: a connection that already
                                                    // holds a lease cannot re-authenticate in place.
                                                    if db.is_some() && session_lease.is_some() {
                                                        warn!("#{n} account login rejected: connection already authenticated");
                                                        break 'login Some((
                                                            proto::CMD_SC_ACCOUNT_LOGIN,
                                                            proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED),
                                                        ));
                                                    }
                                                    let userid = match validate_login_account(env.body) {
                                                        Ok(name) => name,
                                                        Err(rej) => {
                                                            // Log only safe info (length/reason), never raw
                                                            // account bytes. No account, mail push, UDP
                                                            // session, progress, roster or save side effects
                                                            // happen before this point.
                                                            warn!("#{n} account login rejected: {rej}");
                                                            break 'login Some((
                                                                proto::CMD_SC_ACCOUNT_LOGIN,
                                                                proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED),
                                                            ));
                                                        }
                                                    };
                                                    // G2 isolated database mode: verify username +
                                                    // password against tinsley-store BEFORE assigning
                                                    // account state, mail push, UDP session, progress
                                                    // load/save, welcome mail or file side effects.
                                                    // On any refusal only a safe reason code is
                                                    // logged and SC_Account_Login returns non-zero
                                                    // (1805 generic; result-code mapping unresolved).
                                                    // Accounts are never created at login.
                                                    let mut pending_db_lease: Option<
                                                        tinsley_store::SessionLease,
                                                    > = None;
                                                    if let Some(db) = db.as_ref() {
                                                        let password = match validate_login_password(env.body) {
                                                            Ok(pw) => pw,
                                                            Err(rej) => {
                                                                warn!("#{n} account login rejected: {rej}");
                                                                break 'login Some((
                                                                    proto::CMD_SC_ACCOUNT_LOGIN,
                                                                    proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED),
                                                                ));
                                                            }
                                                        };
                                                        match db.login(&userid, &password, n as i64).await {
                                                            Ok(outcome) => {
                                                                // G3: initialize the task-local session context and load
                                                                // the authoritative account envelope + mail rows before any
                                                                // existing progress/state load helper runs. On failure fail
                                                                // login closed with no account assignment or side effects.
                                                                if let Err(e) = crate::g3::init_session(db, outcome.lease.clone()).await {
                                                                    warn!(
                                                                        "#{n} database account state load failed: reason={}",
                                                                        safe_reason(&e)
                                                                    );
                                                                    let _ = db.release(&outcome.lease).await;
                                                                    break 'login Some((
                                                                        proto::CMD_SC_ACCOUNT_LOGIN,
                                                                        proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED),
                                                                    ));
                                                                }
                                                                info!(
                                                                    "#{n} database account login accepted: account='{}' role_id={} must_change={}",
                                                                    outcome.lease.username_norm,
                                                                    outcome.lease.role_id,
                                                                    outcome.must_change
                                                                );
                                                                pending_db_lease = Some(outcome.lease);
                                                            }
                                                            Err(e) => {
                                                                warn!(
                                                                    "#{n} database account login refused: reason={}",
                                                                    safe_reason(&e)
                                                                );
                                                                break 'login Some((
                                                                    proto::CMD_SC_ACCOUNT_LOGIN,
                                                                    proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED),
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    // G2 database mode: the store returns the canonical
                                                    // normalized username; use it for account identity,
                                                    // file paths and the login reply. The raw field-1
                                                    // spelling is never used as a storage key.
                                                    // Resolve any interrupted claim bundle before binding
                                                    // connection/account state or reading bag/roster/state.
                                                    // Recovery failure fails login closed without binding:
                                                    // continuing would mix pre- and post-journal state and
                                                    // let later commands see stale account state.
                                                    let login_account = match pending_db_lease.as_ref() {
                                                        Some(lease) => lease.username_norm.clone(),
                                                        None => userid.clone(),
                                                    };
                                                    if let Err(e) = crate::progression::recover_pending_transaction(
                                                        &cfg.data_dir,
                                                        &login_account,
                                                    ) {
                                                        warn!(
                                                            "#{n} pending save transaction recovery failed for '{}': {e}",
                                                            login_account
                                                        );
                                                        if let (Some(db), Some(lease)) = (
                                                            db.as_ref(),
                                                            pending_db_lease.take(),
                                                        ) {
                                                            let _ = db.release(&lease).await;
                                                        }
                                                        break 'login Some((
                                                            proto::CMD_SC_ACCOUNT_LOGIN,
                                                            proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED),
                                                        ));
                                                    }
                                                    account = login_account;
                                                    // Register this live session for internal mail notify pushes.
                                                    if mail_push_account.as_deref() != Some(account.as_str()) {
                                                        if let Some(old) = mail_push_account.take() {
                                                            unregister_mail_push(&old, n as u32);
                                                        }
                                                        if !account.is_empty() {
                                                            register_mail_push(&account, n as u32, mail_push_tx.clone());
                                                            mail_push_account = Some(account.clone());
                                                        }
                                                    }
                                                    if let Some(cid) = my_conn_id {
                                                        if let Some(s) = udp_sessions().lock().unwrap().get_mut(&cid) {
                                                            s.account = account.clone();
                                                        }
                                                    }
                                                    // Load this account's progress; an account with no
                                                    // save file starts fresh (prologue, detective select,
                                                    // naming).
                                                    match progress::Progress::load_for(&cfg.data_dir, &account) {
                                                        Some(p) => {
                                                            role_gender = if p.gender != 0 { p.gender } else { 1 };
                                                            role_name = p.role_name.as_bytes().to_vec();
                                                            second_role_name = p.second_role_name.as_bytes().to_vec();
                                                            role_named = p.named;
                                                            current_map = p.map_id;
                                                            task_state = p.task.as_ref().map(|t| TaskState {
                                                                task_id: t.task_id,
                                                                task_type: t.task_type,
                                                                step_idx: t.step_idx,
                                                                progress: t.progress.iter().cloned().collect(),
                                                                finished: t.finished.clone(),
                                steps_passed: Vec::new(),
                                                            });
                                                            info!("#{n} account '{account}' progress loaded: named={} gender={} map={} task={:?}", p.named, p.gender, p.map_id, p.task.as_ref().map(|t| (t.task_id, t.step_idx)));
                                                            items = p.items.clone();
                                                        }
                                                        None => {
                                                            role_gender = 1;
                                                            role_name.clear();
                                                            second_role_name.clear();
                                                            role_named = false;
                                                            current_map = 0;
                                                            task_state = None;
                                                            info!("#{n} account '{account}' has no progress: fresh role");
                                                            // New-account registration boundary: create the
                                                            // durable Welcome Mail entitlement (if an active,
                                                            // enabled template exists) exactly once.
                                                            // G2 database mode: registration already created
                                                            // any DB Welcome entitlement, so the legacy
                                                            // file-backed welcome mail is skipped.
                                                            if db.is_none() {
                                                                if let Some(mid) =
                                                                    crate::welcome_mail::ensure_entitlement_for_new_account(
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                    )
                                                                {
                                                                    info!("#{n} welcome mail entitlement created: account='{account}' mail_id={mid}");
                                                                }
                                                            } else {
                                                                info!("#{n} G2 database mode: skipping legacy file welcome entitlement for '{account}'");
                                                            }
                                                        }
                                                    }
                                                    if let (Some(engine), Some(st)) = (
                                                        TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                        task_state.as_mut(),
                                                    ) {
                                                        if engine.normalize_loaded(st) {
                                                            info!("#{n} task state re-synced from progress: step_idx={} step={:?}", st.step_idx, st.step_id(&engine.tables));
                                                        }
                                                        if engine.rewind_to_battle_step(st) {
                                                            info!("#{n} battle report step without a running battle: rewound to step_idx={} step={:?}", st.step_idx, st.step_id(&engine.tables));
                                                        }
                                                    }
                                                    roster = load_roster(
                                                        &cfg.data_dir,
                                                        &account,
                                                        proto::main_character_id(role_gender),
                                                    );
                                                    refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                    let legacy_level = account_level(&task_state);
                                                    pstate = crate::progression::load_or_migrate(&cfg.data_dir, &account, &mut items, &mut roster, legacy_level);
                                                    claimed_levels = pstate.claimed_levels.clone();
                                                    wallet = pstate.wallet(1);
                                                    ach = crate::achievements::State::load(&cfg.data_dir, &account);
                                                    char_state = pstate
                                                        .chars
                                                        .iter()
                                                        .filter_map(|(k, v)| k.parse::<u64>().ok().map(|inst| (inst, (v.level.max(1), v.exp))))
                                                        .collect();
                                                    info!("#{n} account '{account}' progression loaded: wallet1={} chars={} motives={} equipment={} roster={roster:?}", pstate.wallet(1), pstate.chars.len(), pstate.motives.len(), pstate.equipment.len());
                                                    if let (Some(engine), Some(st)) = (
                                                        TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                        task_state.as_ref(),
                                                    ) {
                                                        let mut rf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                        if ensure_root_side_tasks(engine, Some(st), &mut pstate, &cfg.data_dir, &account, &mut rf) > 0 {
                                                            extra.extend(rf);
                                                        }
                                                    }
                                                    {
                                                        // Repair saves stranded by the old
                                                        // 10013->10015 instance-exit bug and prune
                                                        // duplicate side tasks that are already finished
                                                        // in the main task history.
                                                        let finished_ids: Vec<u32> = task_state
                                                            .as_ref()
                                                            .map(|ts| ts.finished.iter().map(|(t, _)| *t).collect())
                                                            .unwrap_or_default();
                                                        let stale: Vec<String> = pstate
                                                            .side_tasks
                                                            .keys()
                                                            .filter(|k| {
                                                                k.parse::<u32>()
                                                                    .map(|id| {
                                                                        finished_ids.contains(&id)
                                                                            || pstate.completed_tasks.contains(&id)
                                                                    })
                                                                    .unwrap_or(false)
                                                            })
                                                            .cloned()
                                                            .collect();
                                                        if !stale.is_empty() {
                                                            for k in &stale {
                                                                pstate.side_tasks.remove(k);
                                                            }
                                                            let _ = pstate.save(&cfg.data_dir, &account);
                                                            info!("#{n} pruned stale finished side tasks on login: {stale:?}");
                                                        }
                                                        if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                            if !is_instance_map(current_map, 0) {
                                                                if let Some(st) = task_state.as_mut() {
                                                                    let wait_ids: Vec<u32> = st
                                                                        .actions(&engine.tables)
                                                                        .iter()
                                                                        .filter_map(|aid| {
                                                                            let def = engine.tables.action(*aid)?;
                                                                            if def.server_target_type == 20 {
                                                                                def.server_param1.parse::<u32>().ok()
                                                                            } else {
                                                                                None
                                                                            }
                                                                        })
                                                                        .collect();
                                                                    let has_unfinished = wait_ids.iter().any(|tid| {
                                                                        pstate.side_tasks.contains_key(&tid.to_string())
                                                                    });
                                                                    // Reconcile waits whose side task already completed
                                                                    // (crash between side completion and main save).
                                                                    let mut completed_wait = false;
                                                                    for tid in &wait_ids {
                                                                        if pstate.completed_tasks.contains(tid)
                                                                            && !pstate.side_tasks.contains_key(&tid.to_string())
                                                                        {
                                                                            let mf = engine.on_server_task_finished(st, *tid);
                                                                            if !mf.is_empty() {
                                                                                info!("#{n} login repair advanced main task {} for completed side task {tid}", st.task_id);
                                                                                completed_wait = true;
                                                                            }
                                                                        }
                                                                    }
                                                                    if !wait_ids.is_empty() && (has_unfinished || completed_wait) {
                                                                        let mut changed = completed_wait;
                                                                        for tid in &wait_ids {
                                                                            if let Some(saved) = pstate.side_tasks.get(&tid.to_string()).cloned() {
                                                                                let mut ts = saved.to_state();
                                                                                if engine.rollback_on_abandon(&mut ts).is_some() {
                                                                                    info!(
                                                                                        "#{n} login repair side task {tid} -> step {:?}",
                                                                                        ts.step_id(&engine.tables)
                                                                                    );
                                                                                    pstate.side_tasks.insert(
                                                                                        tid.to_string(),
                                                                                        crate::progression::SideTask::from_state(&ts),
                                                                                    );
                                                                                    changed = true;
                                                                                }
                                                                            }
                                                                        }
                                                                        if engine.rollback_on_abandon(st).is_some() {
                                                                            info!(
                                                                                "#{n} login repair main task {} -> step {:?}",
                                                                                st.task_id,
                                                                                st.step_id(&engine.tables)
                                                                            );
                                                                            changed = true;
                                                                        }
                                                                        if changed {
                                                                            if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                                                warn!("#{n} login repair save failed: {e}");
                                                                            }
                                                                            save_progress(
                                                                                &cfg.data_dir,
                                                                                &account,
                                                                                role_id,
                                                                                role_gender,
                                                                                &role_name,
                                                                                &second_role_name,
                                                                                role_named,
                                                                                current_map,
                                                                                &task_state,
                                                                                &items,
                                                                            );
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        if let Some(st) = task_state.as_mut() {
                                                            let mut wf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if progress_main_with_finalize(engine, st, &mut pstate, &mut items, &mut roster, &mut ach, &cfg.data_dir, &account, current_map as u64, &mut wf, &mut pending_awards, n) {
                                                                extra.extend(wf);
                                                                save_progress(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    role_id,
                                                                    role_gender,
                                                                    &role_name,
                                                                    &second_role_name,
                                                                    role_named,
                                                                    current_map,
                                                                    &Some(st.clone()),
                                                                    &items,
                                                                );
                                                            }
                                                            if progress_side_waits(engine, &mut pstate, &mut items, &mut roster, &mut ach, Some(&*st), &cfg.data_dir, &account, current_map as u64, &mut extra, &mut pending_awards, n) {
                                                                let _ = pstate.save(&cfg.data_dir, &account);
                                                                save_progress(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    role_id,
                                                                    role_gender,
                                                                    &role_name,
                                                                    &second_role_name,
                                                                    role_named,
                                                                    current_map,
                                                                    &Some(st.clone()),
                                                                    &items,
                                                                );
                                                            }
                                                            let mut aframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if prepare_affinity_step(&cfg.data_dir, &account, engine, st, current_map as u64, &mut aframes) {
                                                                extra.extend(aframes);
                                                                let _ = pstate.save(&cfg.data_dir, &account);
                                                                save_progress(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    role_id,
                                                                    role_gender,
                                                                    &role_name,
                                                                    &second_role_name,
                                                                    role_named,
                                                                    current_map,
                                                                    &Some(st.clone()),
                                                                    &items,
                                                                );
                                                            }
                                                            let mut lframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if deliver_story_letters_active(&cfg.data_dir, &account, Some(st.task_id), &pstate, &mut lframes) {
                                                                extra.extend(lframes);
                                                                save_progress(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    role_id,
                                                                    role_gender,
                                                                    &role_name,
                                                                    &second_role_name,
                                                                    role_named,
                                                                    current_map,
                                                                    &Some(st.clone()),
                                                                    &items,
                                                                );
                                                            }
                                                        }
                                                    }
                                                    if let (Some(engine), Some(st)) = (
                                                        TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                        task_state.as_ref(),
                                                    ) {
                                                        let nrec = recover_missed_task_rewards(
                                                            engine,
                                                            st,
                                                            &mut pstate,
                                                            &mut items,
                                                            &mut roster,
                                                            &cfg.data_dir,
                                                            &account,
                                                        );
                                                        if nrec > 0 {
                                                            info!("#{n} login recovered {nrec} missed task server reward(s) for '{account}'");
                                                        }
                                                    }
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        let crec = recover_missed_side_case_actions(engine, &mut pstate);
                                                        if crec > 0 {
                                                            info!("#{n} login recovered {crec} missed parallel case action(s) for '{account}'");
                                                        }
                                                    }
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        let prec = recover_missed_parallel_rewards(
                                                            engine,
                                                            &mut pstate,
                                                            &mut items,
                                                            &mut roster,
                                                            &cfg.data_dir,
                                                            &account,
                                                        );
                                                        if prec > 0 {
                                                            info!("#{n} login recovered {prec} missed parallel task server reward(s) for '{account}'");
                                                        }
                                                    }
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        let jrec = recover_finalize_journal(
                                                            engine,
                                                            &mut pstate,
                                                            &mut items,
                                                            &mut roster,
                                                            task_state.as_ref(),
                                                            &cfg.data_dir,
                                                            &account,
                                                            &mut extra,
                                                            &mut pending_awards,
                                                            n,
                                                        );
                                                        if jrec > 0 {
                                                            info!("#{n} login recovered {jrec} interrupted task finalization(s) for '{account}'");
                                                        }
                                                        let login_prev_wt = pstate.world_time;
                                                        if let Some(st) = task_state.as_mut() {
                                                            // Align the persisted wall-clock anchor on
                                                            // reconnect and evaluate any crossed time wait
                                                            // that became due while offline.
                                                            let prev_wt = login_prev_wt;
                                                            let cur_wt = pstate.world_sync_now(unix_ms());
                                                            let _ = pstate.save(&cfg.data_dir, &account);
                                                            let prev_fin = st.finished.len();
                                                            let tf = if clock_advance_allowed(prev_wt, cur_wt) {
                                                                engine.on_world_time_advance(st, prev_wt, cur_wt)
                                                            } else {
                                                                Vec::new()
                                                            };
                                                            if !tf.is_empty() {
                                                                let mut lframes: Vec<(u32, Vec<u8>)> = tf;
                                                                if st.finished.len() > prev_fin {
                                                                    let finished_now: Vec<u32> = st.finished[prev_fin..]
                                                                        .iter()
                                                                        .map(|(t, _)| *t)
                                                                        .collect();
                                                                    finalize_finished_tasks(
                                                                        engine,
                                                                        &mut pstate,
                                                                        &mut items,
                                                                        &mut roster,
                                                                        &mut ach,
                                                                        Some(&*st),
                                                                        &finished_now,
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        &mut lframes,
                                                                        &mut pending_awards,
                                                                        n,
                                                                    );
                                                                }
                                                                save_progress(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    role_id,
                                                                    role_gender,
                                                                    &role_name,
                                                                    &second_role_name,
                                                                    role_named,
                                                                    current_map,
                                                                    &Some(st.clone()),
                                                                    &items,
                                                                );
                                                                extra.extend(lframes);
                                                            }
                                                        }
                                                        let keys: Vec<String> = pstate.side_tasks.keys().cloned().collect();
                                                        for key in keys {
                                                            let Some(saved) = pstate.side_tasks.get(&key).cloned() else { continue };
                                                            let mut ts = saved.to_state();
                                                            let prev_fin = ts.finished.len();
                                                            let cur_wt_login = pstate.world_time;
                                                            let prev_wt_login = login_prev_wt;
                                                            let sf = if clock_advance_allowed(prev_wt_login, cur_wt_login) {
                                                                engine.on_world_time_advance_side(&mut ts, prev_wt_login, cur_wt_login)
                                                            } else {
                                                                Vec::new()
                                                            };
                                                            if sf.is_empty() {
                                                                continue;
                                                            }
                                                            extra.extend(sf);
                                                            if ts.finished.len() > prev_fin {
                                                                if let Ok(tid) = key.parse::<u32>() {
                                                                    pstate.side_tasks.remove(&key);
                                                                    pstate.accepted_tasks.retain(|x| *x != tid);
                                                                    if !pstate.completed_tasks.contains(&tid) {
                                                                        pstate.completed_tasks.push(tid);
                                                                    }
                                                                    finalize_finished_tasks(
                                                                        engine,
                                                                        &mut pstate,
                                                                        &mut items,
                                                                        &mut roster,
                                                                        &mut ach,
                                                                        task_state.as_ref(),
                                                                        &[tid],
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        &mut extra,
                                                                        &mut pending_awards,
                                                                        n,
                                                                    );
                                                                    if let Some(st) = task_state.as_mut() {
                                                                        extra.extend(engine.on_server_task_finished(st, tid));
                                                                    }
                                                                }
                                                            } else {
                                                                let mut next_saved = crate::progression::SideTask::from_state(&ts);
                                                                next_saved.subquest = saved.subquest;
                                                                pstate.side_tasks.insert(key, next_saved);
                                                            }
                                                        }
                                                    }
                                                    {
                                                        let fins: Vec<u32> = task_state
                                                            .as_ref()
                                                            .map(|ts| ts.finished.iter().map(|(t, _)| *t).collect())
                                                            .unwrap_or_default();
                                                        let sync_frames = sync_team_world_frames(&cfg.data_dir, &account, &mut pstate, &task_state, &fins);
                                                        extra.extend(sync_frames);
                                                        wallet = pstate.wallet(1);
                                                    }
                                                    if let (Some(engine), Some(st)) = (
                                                        TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                        task_state.as_ref(),
                                                    ) {
                                                        let finished: Vec<u32> = st
                                                            .finished
                                                            .iter()
                                                            .map(|(t, _)| *t)
                                                            .collect();
                                                        let mut tmp_frames = Vec::new();
                                                        start_parallel_successors(
                                                            engine,
                                                            Some(st),
                                                            &mut pstate,
                                                            &finished,
                                                            &cfg.data_dir,
                                                            &account,
                                                            &mut tmp_frames,
                                                        );
                                                        extra.extend(tmp_frames);
                                                    }
                                                    let (kc, kf) = unlock_snapshot(&task_state, &pstate);
                                                    known_conditions = kc;
                                                    known_features = kf;

                        {
                            let done = ach_reconcile(&mut ach, &char_state, &task_state, &pstate);
                            if !done.is_empty() {
                                let now_ms = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis() as u64)
                                    .unwrap_or(0);
                                for aid in done {
                                    if !ach.claimed.contains(&aid) {
                                        extra.push((
                                            proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                                            proto::sc_achievement_complete(aid, 1, now_ms),
                                        ));
                                    }
                                }
                                ach.save(&cfg.data_dir, &account);
                            }
                        }
                                                    if let (Some(engine), Some(st)) = (
                                                        TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                        task_state.as_ref(),
                                                    ) {
                                                        for cid_new in story_newcomers(engine, st) {
                                                            if !roster.contains(&cid_new) {
                                                                roster.push(cid_new);
                                                                save_roster(&cfg.data_dir, &account, &roster);
                                                                info!("#{n} story newcomer granted on login: character {cid_new}");
                                                                extra.extend(newcomer_frames(cid_new));
                                                            }
                                                        }
                                                    }
                                                    role_id = match pending_db_lease.as_ref() {
                                                        Some(lease) => lease.role_id as u64,
                                                        None => role_id_for(&account),
                                                    };
                                                    if let Some(lease) = pending_db_lease.take() {
                                                        crate::g3::set_lease(lease.clone());
                                                        session_lease = Some(lease);
                                                        last_lease_beat = std::time::Instant::now();
                                                    }
                                                    info!("#{n} account '{account}' role_id={role_id}");
                                                    session_reg_login(
                                                        n as u32,
                                                        &account,
                                                        if role_id != 0 { Some(role_id) } else { None },
                                                        if current_map != 0 { Some(current_map) } else { None },
                                                    );
                                                    let body = proto::sc_account_login(userid.as_bytes(), proto::WORLD_ID, now_secs(), if role_id != 0 { role_id } else { role_id_for(&account) });
                                                    Some((proto::CMD_SC_ACCOUNT_LOGIN, body))
                                                }
                                                proto::CMD_CS_CREATE_ROLE => {
                                                    Some((proto::CMD_SC_CREATE_ROLE, proto::sc_create_role(if role_id != 0 { role_id } else { ROLE_ID })))
                                                }
                                                proto::CMD_CS_ROLE_LOGIN => {
                                                    session_reg_progress(n as u32, &account, None, None, true);
                                                    let host = std::env::var("TINSLEY_WORLD_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
                                                    let port = std::env::var("TINSLEY_WORLD_PORT").ok().and_then(|v| v.parse::<i32>().ok()).unwrap_or(cfg.public_gate_port as i32);
                                                    let login_map = if role_named && current_map != 0 { current_map } else { proto::CREATE_ROLE_MAP_ID };
                                                    let body = proto::sc_role_login(host.as_bytes(), port, login_map, 28800, 1);
                                                    Some((proto::CMD_SC_ROLE_LOGIN, body))
                                                }
                                                proto::CMD_CS_ENTER_MAP => {
                                                    let f = proto::parse_fields(env.body);
                                                    let role_id = proto::field_varint(&f, 1).unwrap_or(if role_id != 0 { role_id } else { ROLE_ID });
                                                    let map_id = proto::field_varint(&f, 2).unwrap_or(proto::WORLD_MAP_ID);
                                                    Some((proto::CMD_SC_ENTER_MAP, proto::sc_enter_map(role_id, map_id, pstate.world_now(unix_ms()), pstate.world_weather)))
                                                }
                                                proto::CMD_CS_IDLE_STATE_REPORT_REQ => {
                                                    Some((proto::CMD_SC_IDLE_STATE_REPORT_RSP, Vec::new()))
                                                }
                                                proto::CMD_CS_SET_LANGUAGE_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let lang = proto::field_bytes(&f, 1).unwrap_or(b"").to_vec();
                                                    Some((proto::CMD_SC_SET_LANGUAGE_RSP, proto::sc_set_language_rsp(&lang)))
                                                }
                                                proto::CMD_CS_SCHEMA_INFO_SYNC => {
                                                    Some((proto::CMD_SC_SCHEMA_INFO_SYNC, proto::sc_schema_info_sync(1)))
                                                }
                                                proto::CMD_CS_REQ_CHARACTER_LIST => {
                                                    if roster.is_empty() {
                                                        roster = load_roster(
                                                            &cfg.data_dir,
                                                            &account,
                                                            proto::main_character_id(role_gender),
                                                        );
                                                    }
                                                    Some((
                                                        proto::CMD_SC_RES_CHARACTER_LIST,
                                                        proto::sc_character_list(&roster),
                                                    ))
                                                }
                                                proto::CMD_CS_CHARACTER_TEAMS => {
                                                    refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                    Some((
                                                        proto::CMD_SC_CHARACTER_TEAMS,
                                                        sc_character_teams_body_with_gems(&pstate, &team, team_slot, &team_gems),
                                                    ))
                                                }
                                                proto::CMD_CS_CHARACTER_UPDATE_TEAM => {
                                                    let requested = parse_update_team_request(env.body);
                                                    let mut result_code = 0u32;
                                                    if !requested.is_empty() {
                                                        if roster.is_empty() {
                                                            roster = load_roster(
                                                                &cfg.data_dir,
                                                                &account,
                                                                proto::main_character_id(role_gender),
                                                            );
                                                        }
                                                        match apply_team_update_request(
                                                            &requested,
                                                            &roster,
                                                            &pstate.temp_team,
                                                            &items,
                                                            crate::progression::tables(),
                                                        ) {
                                                            Ok((valid, gems)) => {
                                                                team = valid;
                                                                team_gems = gems;
                                                                save_team(&cfg.data_dir, &account, &team, team_slot, &team_gems);
                                                                info!("#{n} team updated: {:?} gems={:?}", team, team_gems);
                                                            }
                                                            Err(code) => {
                                                                result_code = code;
                                                                warn!("#{n} rejected team update (code {code}): {:?}", requested);
                                                            }
                                                        }
                                                    }
                                                    if result_code != 0 {
                                                        Some((
                                                            proto::CMD_SC_CHARACTER_UPDATE_TEAM,
                                                            proto::sc_character_update_team_result(result_code),
                                                        ))
                                                    } else {
                                                        let insts: Vec<u64> = team.iter().map(|(i, _)| *i).collect();
                                                        // The live server sends one 20802 per member, each with a
                                                        // single data block; packing them into one message makes
                                                        // the client read a malformed attribute set.
                                                        for inst in insts {
                                                            post_reply.extend(crate::progression_net::attrib_ntf_for_state(&pstate, &[inst]));
                                                        }
                                                        Some((
                                                            proto::CMD_SC_CHARACTER_UPDATE_TEAM,
                                                            proto::sc_character_update_team_with_gems(&team, team_slot, &team_gems),
                                                        ))
                                                    }
                                                }
                                                proto::CMD_CS_CHARACTER_CUR_TEAM_REQ => {
                                                    refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                    Some((
                                                        proto::CMD_SC_CHARACTER_CUR_TEAM_RSP,
                                                        sc_character_cur_team_body_with_gems(&pstate, &team, team_slot, &team_gems),
                                                    ))
                                                }
                                                proto::CMD_CS_SET_TMP_TEAM_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let team_type = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut src = 0u64;
                                                    let mut src_ext = 0u64;
                                                    if let Some(b) = proto::field_bytes(&f, 2) {
                                                        let sf = proto::parse_fields(b);
                                                        src = proto::field_varint(&sf, 1).unwrap_or(0);
                                                        src_ext = proto::field_varint(&sf, 2).unwrap_or(0);
                                                    }
                                                    refresh_team(&mut team, &mut team_slot, &mut team_gems, &roster, &cfg.data_dir, &account, role_gender);
                                                    let role_id_eff = if role_id != 0 { role_id } else { role_id_for(&account) };
                                                    let source = tts::TempSource::new(team_type as u32, src, src_ext);
                                                    // Story teams are owned by the persistent source in
                                                    // TMP_TEAMS and active only across the owning task's
                                                    // authored [step_start, step_end] interval. Validate
                                                    // source ownership, action/task type (src_ext) and the
                                                    // active step interval; never treat a delayed 10132 for
                                                    // a departed source as a reason to pop an unrelated
                                                    // currently visible source.
                                                    let story_meta = if team_type == 6 {
                                                        TMP_TEAMS
                                                            .get()
                                                            .and_then(|o| o.as_ref())
                                                            .and_then(|t| t.team(src))
                                                    } else {
                                                        None
                                                    };
                                                    let stale = if let Some(meta) = story_meta {
                                                        match (
                                                            TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                            task_state.as_ref(),
                                                        ) {
                                                            (Some(e), Some(st)) => {
                                                                let task_type_ok = e
                                                                    .tables
                                                                    .task(meta.task_id)
                                                                    .map(|td| src_ext == 0 || src_ext == u64::from(td.task_type))
                                                                    .unwrap_or(false);
                                                                if !task_type_ok || st.task_id != meta.task_id {
                                                                    true
                                                                } else {
                                                                    match (st.step_id(&e.tables), e.tables.task(st.task_id)) {
                                                                        (Some(cur_sid), Some(td)) => {
                                                                            !meta.is_active_at(st.task_id, cur_sid, &td.steps)
                                                                        }
                                                                        _ => false,
                                                                    }
                                                                }
                                                            }
                                                            _ => false,
                                                        }
                                                    } else {
                                                        false
                                                    };
                                                    let rsp = if stale {
                                                        info!("#{n} tmp team src={src} is stale for the current step, removing only the requested source");
                                                        tts::clear_source(&mut pstate, source, &team, team_slot)
                                                    } else if team_type == 0 {
                                                        // Clear empty team_src: pop the current source (or
                                                        // restore the next active stacked source / full
                                                        // saved normal team).
                                                        tts::clear_source(&mut pstate, source, &team, team_slot)
                                                    } else {
                                                        // Story/world sources resolve via tmp_teams.json;
                                                        // LA/map teams (team_type 7) via map_teams.json.
                                                        let resolved = if team_type == 7 {
                                                            MAP_TEAMS
                                                                .get()
                                                                .and_then(|o| o.as_ref())
                                                                .and_then(|t| t.resolve(src, src_ext, role_gender))
                                                        } else {
                                                            TMP_TEAMS
                                                                .get()
                                                                .and_then(|o| o.as_ref())
                                                                .and_then(|t| t.resolve(src, role_gender))
                                                        };
                                                        match resolved {
                                                            Some(res) => tts::activate_source(
                                                                &mut pstate,
                                                                role_id_eff,
                                                                source,
                                                                &res,
                                                                &team,
                                                                team_slot,
                                                            ),
                                                            None => {
                                                                warn!("#{n} tmp team src={src} type={team_type} has no configured source; rejecting without faking success");
                                                                tts::reject_source(&pstate, source, &team, team_slot)
                                                            }
                                                        }
                                                    };
                                                    if rsp.changed && !account.is_empty() {
                                                        if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                            warn!("#{n} temp team state save failed: {e}");
                                                        }
                                                    }
                                                    // Wire order: 23303/23302 pushes, 10133 reply, 20802 refreshes.
                                                    extra.extend(rsp.before_reply);
                                                    post_reply.extend(rsp.after_reply);
                                                    info!(
                                                        "#{n} tmp team req type={team_type} src={src} ext={src_ext} result={} active={} pushed={}",
                                                        rsp.result,
                                                        pstate.temp_team.active.len(),
                                                        pstate.temp_team.pushed_chars().len()
                                                    );
                                                    Some((proto::CMD_SC_SET_TMP_TEAM_RSP, rsp.body))
                                                }
                                                proto::CMD_CS_TMP_CHARACTER_LIST_REQ => {
                                                    // 23300/23301 reflects the active (top) temp source
                                                    // persisted across reconnect; no map_tmp/story mix.
                                                    let list = tts::active_tmp_chars(&pstate);
                                                    info!("#{n} tmp character list req -> {} chars", list.len());
                                                    Some((proto::CMD_SC_TMP_CHARACTER_LIST_RSP, proto::sc_tmp_character_list_rsp(&list)))
                                                }
                                                proto::CMD_CS_ENTER_BATTLE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let battle_type = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let battle_field_id = proto::field_varint(&f, 2).unwrap_or(0);
                                                    let battle_inst_id = proto::field_varint(&f, 3).unwrap_or(0);
                                                    let play_id = proto::field_varint(&f, 6).unwrap_or(0);
                                                    let uid = proto::next_battle_uid();
                                                    info!("#{n} enter battle type={battle_type} field={battle_field_id} inst={battle_inst_id} play={play_id} -> uid={uid}");
                                                    Some((proto::CMD_SC_ENTER_BATTLE, proto::sc_enter_battle(uid, battle_type, battle_field_id)))
                                                }
                                                proto::CMD_CS_START_BATTLE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let uid = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let battle_type = proto::field_varint(&f, 2).unwrap_or(0);
                                                    let battle_field_id = proto::field_varint(&f, 3).unwrap_or(0);
                                                    info!("#{n} start battle uid={uid} type={battle_type} field={battle_field_id}");
                                                    Some((proto::CMD_SC_START_BATTLE, proto::sc_start_battle(uid, battle_type, battle_field_id)))
                                                }
                                                proto::CMD_CS_LEAVE_BATTLE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let uid = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let battle_type = proto::field_varint(&f, 2).unwrap_or(0);
                                                    let battle_field_id = proto::field_varint(&f, 3).unwrap_or(0);
                                                    let result = proto::field_varint(&f, 4).unwrap_or(0);
                                                    let battle_inst_id = proto::field_varint(&f, 8).unwrap_or(0);
                                                    let mut play_id = proto::field_varint(&f, 15).unwrap_or(0);
                                                    if play_id == 0 {
                                                        play_id = battle_inst_id;
                                                    }
                                                    info!("#{n} leave battle uid={uid} type={battle_type} field={battle_field_id} result={result} play={play_id}");
                                                    // Victories in open-world patrol battles
                                                    // (battle_type 2, play id = authored cluster id)
                                                    // persist the kill and push 21502. Dungeon/task
                                                    // battles and defeats never register a patrol kill.
                                                    // Victory in an open-world battle increments the
                                                    // sub-region expose count (official 20025 push).
                                                    if result == 1 {
                                                        if let Some(be) = proto::field_bytes(&f, 7) {
                                                            let bf = proto::parse_fields(be);
                                                            let block_id = proto::field_varint(&bf, 2).unwrap_or(0);
                                                            if block_id != 0 {
                                                                let cnt = record_expose_victory(&mut pstate, block_id);
                                                                if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                                    warn!("#{n} expose count save failed: {e}");
                                                                }
                                                                extra.push((
                                                                    proto::CMD_SC_20025,
                                                                    proto::sc_expose_region_count_ntf(block_id, cnt),
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    if result == 1
                                                        && battle_type == 2
                                                        && play_id != 0
                                                        && crate::patrol::is_patrol_monster(play_id as u32)
                                                    {
                                                        let mid = play_id as u32;
                                                        if !pstate.patrol_kills.iter().any(|k| k.monster_id == mid) {
                                                            pstate.patrol_kills.push(crate::progression::PatrolKill {
                                                                monster_id: mid,
                                                                killed_at_ms: unix_ms(),
                                                            });
                                                            if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                                warn!("#{n} patrol kill save failed: {e}");
                                                            }
                                                            info!("#{n} patrol monster {mid} defeated and persisted");
                                                        }
                                                        extra.push((
                                                            proto::CMD_SC_21502,
                                                            crate::patrol::patrol_monster_kill_ntf(mid),
                                                        ));
                                                    }
                                                    // Configured collection unlock: winning battle
                                                    // play id unlocks matching P_WorldCollectObjTable
                                                    // objects (unlock_type=1, unlock_param=play_id),
                                                    // then pushes official-style minimal 20104 status=1.
                                                    if result == 1 && play_id != 0 {
                                                        if let Some(rt) = COLLECT_RUNTIME.get() {
                                                            let mut cst =
                                                                load_collect_state(&cfg.data_dir, &account);
                                                            let mut newly: Vec<u64> = Vec::new();
                                                            for (&w_uid, w) in &rt.world {
                                                                if w.unlock_type == 1
                                                                    && w.unlock_param == play_id
                                                                    && !cst.unlocked_world.contains(&w_uid)
                                                                {
                                                                    cst.unlocked_world.push(w_uid);
                                                                    newly.push(w_uid);
                                                                }
                                                            }
                                                            if !newly.is_empty() {
                                                                newly.sort_unstable();
                                                                save_collect_state(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    &cst,
                                                                );
                                                                info!(
                                                                    "#{n} battle play={play_id} unlocked collection worlds {newly:?}"
                                                                );
                                                                extra.push((
                                                                    proto::CMD_SC_COLLECTION_DATA_NTF,
                                                                    proto::sc_collection_reset_list_ntf(
                                                                        &newly, 1,
                                                                    ),
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    // G4-GAME-006: won EXPOSE battles spawn the
                                                    // disguised-enemy battle reward collection object
                                                    // (official 20903 reply then 20104 from_type=3).
                                                    if let Some(frame) = expose_encounter_spawn(
                                                        &cfg.data_dir,
                                                        &account,
                                                        &f,
                                                        battle_type,
                                                        result,
                                                        battle_field_id,
                                                        n,
                                                    ) {
                                                        // Official order: 20903 reply then 20104.
                                                        post_reply.push(frame);
                                                    }
                                                    Some((proto::CMD_SC_LEAVE_BATTLE, proto::sc_leave_battle(uid, battle_type, battle_field_id, result)))
                                                }
                                                proto::CMD_CS_GET_BATTLE_DATA_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let key = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let play_data = proto::field_bytes(&f, 2).unwrap_or(b"").to_vec();
                                                    let attr_ids = proto::play_data_attr_ids(&play_data);
                                                    info!("#{n} get battle data key={key} playDataLen={} attr_ids={attr_ids:?}", play_data.len());
                                                    // Encrypt the recovered fight rows for this account's
                                                    // (role_id, world_id, attribute_id) context.
                                                    let table = BATTLE_ROWS.get().map(|v| v.as_slice()).unwrap_or(&[]);
                                                    let mut rows: Vec<(u64, Vec<u8>)> = Vec::new();
                                                    for id in &attr_ids {
                                                        let rid = if role_id != 0 { role_id } else { ROLE_ID };
                                                        if let Some((a, enc)) = table.iter().find(|(a, _)| u64::from(*a) == *id) {
                                                            if let Some(ct) = crate::battle_codec::encrypt(rid, proto::WORLD_ID, *a, enc) {
                                                                rows.push((*id, ct));
                                                            }
                                                            continue;
                                                        }
                                                        // Exact recovery only: do not clone an unrelated
                                                        // sibling row to make a missing monster appear.
                                                        warn!("#{n} battle row {id} missing from recovered table; refusing partial response");
                                                    }
                                                    let complete = attr_ids.is_empty()
                                                        || rows.len() == attr_ids.len();
                                                    let reply = if rows.is_empty() || !complete {
                                                        proto::sc_get_battle_data_rsp_err(key, 1)
                                                    } else {
                                                        info!("#{n} serving {} battle data rows for key={key}", rows.len());
                                                        battle_keys.insert(key);
                                                        proto::sc_get_battle_data_rsp_rows(key, &play_data, &rows)
                                                    };
                                                    Some((proto::CMD_SC_GET_BATTLE_DATA_RSP, reply))
                                                }
                                                proto::CMD_CS_CHECK_TEXT => {
                                                    let f = proto::parse_fields(env.body);
                                                    let et = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let text = proto::field_bytes(&f, 2).unwrap_or(b"").to_vec();
                                                    Some((proto::CMD_SC_CHECK_TEXT, proto::sc_check_text(et, &text)))
                                                }
                                                proto::CMD_CS_CHARACTER_LEVEL_UP => {
                                                    let f = proto::parse_fields(env.body);
                                                    let inst_id = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let cid = proto::owned_character_id(inst_id)
                                                        .unwrap_or_else(|| proto::main_character_id(role_gender));
                                                    // The client sends the exp books it is spending.
                                                    let mut gained: u32 = 0;
                                                    let mut spent: Vec<(u32, u32)> = Vec::new();
                                                    for field in &f {
                                                        if let proto::Field::Bytes(2, b) = field {
                                                            let e = proto::parse_fields(b);
                                                            let item_id = proto::field_varint(&e, 1).unwrap_or(0) as u32;
                                                            let cnt = proto::field_varint(&e, 2).unwrap_or(0) as u32;
                                                            if item_id != 0 && cnt != 0 {
                                                                spent.push((item_id, cnt));
                                                                // 11201003: the character exp book, 10000 exp each.
                                                                if item_id == 11_201_003 {
                                                                    gained = gained.saturating_add(cnt.saturating_mul(10_000));
                                                                }
                                                            }
                                                        }
                                                    }
                                                    let mut consumed: Vec<(u32, u32)> = Vec::new();
                                                    for (item_id, cnt) in &spent {
                                                        if let Some(slot) = items.iter_mut().find(|(i, _)| i == item_id) {
                                                            slot.1 = slot.1.saturating_sub(*cnt);
                                                            consumed.push((*item_id, slot.1));
                                                        }
                                                    }
                                                    let old_level = char_state.get(&inst_id).map(|x| x.0).unwrap_or(1);
                                                    let st = char_state.entry(inst_id).or_insert((1, 0));
                                                    let mut level = st.0.max(1);
                                                    let mut exp = st.1.saturating_add(gained);
                                                    while level < 80 && exp >= char_level_need(level) {
                                                        exp -= char_level_need(level);
                                                        level += 1;
                                                    }
                                                    st.0 = level;
                                                    st.1 = exp;
                                                    save_chars(&cfg.data_dir, &account, &char_state);
                                                    {
                                                        let done = ach_reconcile(&mut ach, &char_state, &task_state, &pstate);
                                                        if !done.is_empty() {
                                                            let now_ms = std::time::SystemTime::now()
                                                                .duration_since(std::time::UNIX_EPOCH)
                                                                .map(|d| d.as_millis() as u64)
                                                                .unwrap_or(0);
                                                            for aid in done {
                                                                if !ach.claimed.contains(&aid) {
                                                                    extra.push((
                                                                        proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                                                                        proto::sc_achievement_complete(aid, 1, now_ms),
                                                                    ));
                                                                }
                                                            }
                                                            ach.save(&cfg.data_dir, &account);
                                                        }
                                                    }
                                                    info!("#{n} character level up inst={inst_id} cid={cid} spent={spent:?} -> level {level} exp {exp}");
                                                    if !consumed.is_empty() {
                                                        // reason 4: item consumed by the client action
                                                        extra.push((
                                                            proto::CMD_SC_ITEM_BAG_CHANGE_NTF,
                                                            proto::sc_item_bag_change_ntf(4, &consumed),
                                                        ));
                                                    }
                                                    Some((
                                                        proto::CMD_SC_CHARACTER_LEVEL_UP,
                                                        proto::sc_character_level_up(cid, inst_id, level, exp),
                                                    ))
                                                }
                                                proto::CMD_CS_TASK_GET => {
                                                    let requests = parse_task_get_requests(env.body);
                                                    let (body, found) = match TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        Some(engine) => {
                                                            let payloads = resolve_task_get_payloads(
                                                                engine,
                                                                task_state.as_ref(),
                                                                &pstate,
                                                                &requests,
                                                            );
                                                            let found = payloads.len();
                                                            (proto::sc_task_get_rsp_many(&payloads), found)
                                                        }
                                                        None => (Vec::new(), 0),
                                                    };
                                                    info!("#{n} task get {requests:?} found={found}");
                                                    Some((proto::CMD_SC_TASK_GET, body))
                                                }
                                                proto::CMD_CS_EXPOSE_MONSTER_LIST => {
                                                    let f = proto::parse_fields(env.body);
                                                    let sub = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let groups: Vec<(u64, Vec<(u64, u32)>)> =
                                                        EXPOSE.get().and_then(|m| m.get(&sub).cloned()).unwrap_or_default();
                                                    let refs: Vec<(u64, &[(u64, u32)])> =
                                                        groups.iter().map(|(g, b)| (*g, b.as_slice())).collect();
                                                    Some((
                                                        proto::CMD_SC_EXPOSE_MONSTER_LIST,
                                                        proto::sc_expose_monster_list(sub, &refs),
                                                    ))
                                                }
                                                proto::CMD_CS_MOTIVE_EQUIP => {
    let f = proto::parse_fields(env.body);
    let motive = proto::field_varint(&f, 1).unwrap_or(0);
    let inst = proto::field_varint(&f, 2).unwrap_or(0);
    let cid = proto::owned_character_id(inst)
        .unwrap_or_else(|| proto::main_character_id(role_gender));
    let (level, exp) = char_state.get(&inst).copied().unwrap_or((1, 0));
    motive_of.insert(inst, motive);
    info!("#{n} motive equip motive={motive} inst={inst}");
    extra.push((
        proto::CMD_SC_CHARACTER_UPDATE_NTF,
        proto::sc_character_update_ntf(cid, inst, level, exp, motive),
    ));
    Some((proto::CMD_SC_MOTIVE_EQUIP, proto::sc_motive_equip(motive, inst)))
}
proto::CMD_CS_COLLECTION_OPERATE => {
    let f = proto::parse_fields(env.body);
    let uniq = proto::field_varint(&f, 1).unwrap_or(0);
    let op = proto::field_varint(&f, 3).unwrap_or(0) as u32;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut cextra: Vec<(u32, Vec<u8>)> = Vec::new();
    // G4-GAME-006: battle reward objects live in encounter_rewards state and
    // must be handled before the generic world-collection paths.
    let r = encounter_reward_operate(
        &cfg.data_dir,
        &account,
        uniq,
        op,
        now,
        &mut items,
        &mut pstate,
        &mut roster,
        &mut extra,
        &mut post_reply,
        role_gender,
        n,
    )
    .or_else(|| {
        collection_operate(
            &cfg.data_dir,
            &account,
            uniq,
            op,
            now,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut wallet,
            &mut ach,
            &mut cextra,
            n,
        )
    });
    // Official container spawn order: 20104 child placements arrive before
    // the 20103 parent answer. Official child/direct claim order: the 20103
    // full item arrives first, then the reward frames (10212 bag change,
    // 10217 award popup, 10404 money, 10117 level). Keep each group in the
    // official position instead of sending rewards before the operate reply.
    for (c, b) in cextra {
        if c == proto::CMD_SC_COLLECTION_DATA_NTF {
            extra.push((c, b));
        } else {
            post_reply.push((c, b));
        }
    }
    r
}
                                                proto::CMD_CS_SIGNIN_DATA => {
                                                    let f = proto::parse_fields(env.body);
                                                    let activity = proto::field_varint(&f, 1).unwrap_or(1001) as u32;
                                                    const DAYS: [(u32, u32, u32); 7] = [
                                                        (1, 21_100_001, 2),
                                                        (2, 11_051_008, 1),
                                                        (3, 11_051_505, 1),
                                                        (4, 21_100_001, 3),
                                                        (5, 11_051_008, 1),
                                                        (6, 11_051_505, 1),
                                                        (7, 21_100_001, 5),
                                                    ];
                                                    Some((
                                                        proto::CMD_SC_SIGNIN_DATA,
                                                        proto::sc_signin_data(activity, &DAYS),
                                                    ))
                                                }
                                                proto::CMD_CS_SIGNIN_REWARD => {
                                                    let f = proto::parse_fields(env.body);
                                                    let activity = proto::field_varint(&f, 1).unwrap_or(1001) as u32;
                                                    let day = 1u32;
                                                    let items = [(21_100_001u32, 2u32)];
                                                    info!("#{n} sign-in reward activity={activity} day={day}");
                                                    extra.push((
                                                        proto::CMD_SC_ITEM_BAG_CHANGE_NTF,
                                                        proto::sc_item_bag_change_ntf(112, &items),
                                                    ));
                                                    extra.push((
                                                        proto::CMD_SC_AWARD_SHOW_NTF,
                                                        proto::sc_award_show_ntf(&items, 1, 16),
                                                    ));
                                                    Some((
                                                        proto::CMD_SC_SIGNIN_REWARD,
                                                        proto::sc_signin_reward(activity, day, &items),
                                                    ))
                                                }
                                                proto::CMD_CS_ROOKIE_GUIDE_START => {
                                                    let f = proto::parse_fields(env.body);
                                                    let guide = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    let step = proto::field_varint(&f, 2).unwrap_or(0) as u32;
                                                    let mut gs = load_guide_store(&cfg.data_dir, &account);
                                                    let e = gs.guides.entry(guide).or_insert((0, false, false));
                                                    if step != 0 {
                                                        e.0 = step;
                                                    }
                                                    if !e.2 {
                                                        e.1 = true;
                                                    }
                                                    let info = *e;
                                                    save_guide_store(&cfg.data_dir, &account, &gs);
                                                    info!("#{n} rookie guide {guide} started (step {})", info.0);
                                                    Some((
                                                        proto::CMD_SC_ROOKIE_GUIDE_START,
                                                        proto::sc_rookie_guide_step(guide as u64, info.0 as u64, info.1, info.2),
                                                    ))
                                                }
                                                proto::CMD_CS_ROOKIE_GUIDE_STEP => {
                                                    let f = proto::parse_fields(env.body);
                                                    let guide = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let step = proto::field_varint(&f, 2).unwrap_or(0) as u32;
                                                    let mut gs = load_guide_store(&cfg.data_dir, &account);
                                                    let e = gs.guides.entry(guide as u32).or_insert((0, false, false));
                                                    if step != 0 {
                                                        e.0 = step;
                                                    }
                                                    e.1 = false;
                                                    e.2 = true;
                                                    let step_now = e.0 as u64;
                                                    let gid = guide as u32;
                                                    let mut give_crystal = false;
                                                    if guide_rewards_crystal(gid) && !gs.rewarded.contains(&gid) {
                                                        gs.rewarded.insert(gid);
                                                        give_crystal = true;
                                                    }
                                                    save_guide_store(&cfg.data_dir, &account, &gs);
                                                    if give_crystal {
                                                        if let Some(tb) = crate::progression::tables() {
                                                            let mut rf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            crate::progression::grant_items(
                                                                tb,
                                                                &mut pstate,
                                                                &mut items,
                                                                &mut roster,
                                                                &[(770_002, 1)],
                                                                34,
                                                                1,
                                                                &mut rf,
                                                            );
                                                            let _ = pstate.save(&cfg.data_dir, &account);
                                                            let _ = crate::progression::save_bag(&cfg.data_dir, &account, &items);
                                                            let _ = crate::progression::save_roster_file(&cfg.data_dir, &account, &roster);
                                                            wallet = pstate.wallet(1);
                                                            info!("#{n} rookie guide {guide} reward: 1x770002 ({} frames)", rf.len());
                                                            extra.extend(rf);
                                                        }
                                                    }
                                                    info!("#{n} rookie guide step {guide} complete");
                                                    Some((
                                                        proto::CMD_SC_ROOKIE_GUIDE_STEP,
                                                        proto::sc_rookie_guide_step(guide, step_now, false, true),
                                                    ))
                                                }
                                                proto::CMD_CS_ROOKIE_GUIDE_EVENT => {
                                                    let f = proto::parse_fields(env.body);
                                                    let guide = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut idx: Vec<Vec<u8>> = Vec::new();
                                                    for fl in &f {
                                                        if let proto::Field::Bytes(2, b) = fl {
                                                            idx.push(b.to_vec());
                                                        }
                                                    }
                                                    let mut gs = load_guide_store(&cfg.data_dir, &account);
                                                    if let Some(first) = idx.first() {
                                                        gs.events.insert(guide as u32, hex_of(first));
                                                        save_guide_store(&cfg.data_dir, &account, &gs);
                                                    }
                                                    Some((
                                                        proto::CMD_SC_ROOKIE_GUIDE_EVENT,
                                                        proto::sc_guide_event(guide, &idx),
                                                    ))
                                                }
                                                proto::CMD_CS_READ_GUIDE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mut ids: Vec<u64> = Vec::new();
                                                    for fl in &f {
                                                        if let proto::Field::Bytes(1, b) = fl {
                                                            let mut i = 0usize;
                                                            while let Some(v) = proto::get_varint(b, &mut i) {
                                                                ids.push(v);
                                                            }
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_READ_GUIDE, proto::sc_read_guide(&ids)))
                                                }
                                                proto::CMD_CS_INTEL_RISK => {
                                                    let now = std::time::SystemTime::now()
                                                        .duration_since(std::time::UNIX_EPOCH)
                                                        .map(|d| d.as_secs())
                                                        .unwrap_or(0);
                                                    let store = crate::encounter_rewards::load_store(&cfg.data_dir, &account);
                                                    let risk_cfg = crate::encounter_rewards::IntelRiskConfig::load(&cfg.data_dir);
                                                    let snap = store.risk.snapshot(&risk_cfg, now);
                                                    Some((
                                                        proto::CMD_SC_INTEL_RISK,
                                                        crate::encounter_rewards::intel_risk_rsp_bytes(&snap),
                                                    ))
                                                }
                                                proto::CMD_CS_LOCK_PICKING_DATA => Some((
                                                    proto::CMD_SC_LOCK_PICKING_DATA,
                                                    proto::sc_lock_picking_data(1),
                                                )),
                                                proto::CMD_CS_PROFILE_DISPLAY => {
                                                    let cid = proto::main_character_id(role_gender);
                                                    let inst = proto::owned_inst_id(cid);
                                                    let lvl = char_state.get(&inst).map(|x| x.0).unwrap_or(1);
                                                    Some((
                                                        proto::CMD_SC_PROFILE_DISPLAY,
                                                        proto::sc_profile_display(&[(cid, inst, lvl)]),
                                                    ))
                                                }
                                                proto::CMD_CS_MAIL_GET_LIST => {
                                                    let f = proto::parse_fields(env.body);
                                                    let from_mail_id = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let raw_count = proto::field_varint(&f, 2);
                                                    let count = raw_count.map(|v| (v as u32) as i32).unwrap_or(-1);
                                                    let body = mail_list_action_paged(&cfg.data_dir, &account, from_mail_id, count);
                                                    let mails = proto::parse_fields(&body)
                                                        .iter()
                                                        .filter(|f| matches!(f, proto::Field::Bytes(3, _)))
                                                        .count();
                                                    info!("#{n} mail list from={from_mail_id} count={count} -> {mails} mails");
                                                    Some((proto::CMD_SC_MAIL_GET_LIST, body))
                                                }
                                                proto::CMD_CS_MAIL_READ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mail_id = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let _mail_guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
                                                    // Persist read state only for mail that is currently
                                                    // available; the reply still echoes the id.
                                                    let mut mst = load_mail_state(&cfg.data_dir, &account);
                                                    let avail = mail_available(&cfg.data_dir, &account, &mst);
                                                    if mail_id != 0 && avail.iter().any(|m| m.id == mail_id) {
                                                        let mut changed = false;
                                                        if !mst.read.contains(&mail_id) {
                                                            mst.read.push(mail_id);
                                                            changed = true;
                                                        }
                                                        if !mst.delivered.contains(&mail_id) {
                                                            mst.delivered.push(mail_id);
                                                            changed = true;
                                                        }
                                                        if changed {
                                                            save_mail_state(&cfg.data_dir, &account, &mst);
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_MAIL_READ, proto::sc_mail_read(mail_id)))
                                                }
                                                proto::CMD_CS_MAIL_RECV_ONE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mail_id = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let _mail_guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
                                                    let mut mst = load_mail_state(&cfg.data_dir, &account);
                                                    let avail = mail_available(&cfg.data_dir, &account, &mst);
                                                    let classification = mail_recv_one_result_code(&mst, &avail, mail_id);
                                                    if classification == 0 {
                                                        claim_mail_items(&cfg.data_dir, &account, &[mail_id], &mut mst, &mut items, &mut wallet, &mut pstate, &mut ach, &mut roster, &mut extra);
                                                        if !mail_has_claimable(&cfg.data_dir, &account) {
                                                            extra.extend(crate::systems_extras::redpoint_notify_frames(2, &[2002], &[]));
                                                        }
                                                        info!("#{n} mail {mail_id} attachments claimed (single)");
                                                    } else if classification == proto::ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV {
                                                        // Idempotent repeat claim: no reward/state grant. Ensure
                                                        // delivered/read/claimed are persisted, then answer with
                                                        // success so the stock client clears its stale claimed
                                                        // flag instead of showing the inventory-space toast
                                                        // triggered by the 3900 generic-error branch.
                                                        let mut changed = false;
                                                        if !mst.claimed.contains(&mail_id) {
                                                            mst.claimed.push(mail_id);
                                                            changed = true;
                                                        }
                                                        if !mst.delivered.contains(&mail_id) {
                                                            mst.delivered.push(mail_id);
                                                            changed = true;
                                                        }
                                                        if !mst.read.contains(&mail_id) {
                                                            mst.read.push(mail_id);
                                                            changed = true;
                                                        }
                                                        if changed {
                                                            save_mail_state(&cfg.data_dir, &account, &mst);
                                                        }
                                                        info!("#{n} mail {mail_id} already claimed; idempotent no-op");
                                                    } else {
                                                        info!("#{n} mail {mail_id} claim rejected result={classification}");
                                                    }
                                                    let reply = mail_recv_one_reply_code(classification);
                                                    Some((proto::CMD_SC_MAIL_RECV_ONE, proto::sc_mail_recv_one_result(reply, mail_id)))
                                                }
                                                proto::CMD_CS_MAIL_DEL => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mail_id = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let _mail_guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
                                                    let mut mst = load_mail_state(&cfg.data_dir, &account);
                                                    if mail_id != 0 && !mst.deleted.contains(&mail_id) {
                                                        mst.deleted.push(mail_id);
                                                        if !mst.delivered.contains(&mail_id) {
                                                            mst.delivered.push(mail_id);
                                                        }
                                                        save_mail_state(&cfg.data_dir, &account, &mst);
                                                        if !mail_has_claimable(&cfg.data_dir, &account) {
                                                            extra.extend(crate::systems_extras::redpoint_notify_frames(2, &[2002], &[]));
                                                        }
                                                    }
                                                    extra.push((proto::CMD_SC_MAIL_ADD_DEL, proto::sc_mail_add_del(&[], &[mail_id])));
                                                    Some((proto::CMD_SC_MAIL_DEL, proto::sc_mail_del(mail_id)))
                                                }
                                                proto::CMD_CS_MAIL_DEL_ALL_READ => {
                                                    // Safe delete-read: tracked read state, explicit 20609
                                                    // result and no preceding 20612 delete push (which
                                                    // would empty MailData before 20609 and crash the UI).
                                                    let (dels, body) = mail_del_all_read_action(&cfg.data_dir, &account);
                                                    if !dels.is_empty() {
                                                        info!("#{n} mail delete-read removed {:?}", dels);
                                                    }
                                                    Some((proto::CMD_SC_MAIL_DEL_ALL_READ, body))
                                                }
                                                proto::CMD_CS_MAIL_RECV_ALL => {
                                                    let _mail_guard = mail_state_lock().lock().unwrap_or_else(|e| e.into_inner());
                                                    let mut mst = load_mail_state(&cfg.data_dir, &account);
                                                    let avail = mail_available(&cfg.data_dir, &account, &mst);
                                                    let ids: Vec<u64> = avail.iter().map(|m| m.id).filter(|id| !mst.claimed.contains(id)).collect();
                                                    let newly = claim_mail_items(&cfg.data_dir, &account, &ids, &mut mst, &mut items, &mut wallet, &mut pstate, &mut ach, &mut roster, &mut extra);
                                                    // The client's OnSCRecvAllMailAttachments success branch
                                                    // sets open = true on every mail in its list, so persist
                                                    // read (and delivered) for every currently available mail.
                                                    let mut changed = false;
                                                    for m in &avail {
                                                        if !mst.read.contains(&m.id) {
                                                            mst.read.push(m.id);
                                                            changed = true;
                                                        }
                                                        if !mst.delivered.contains(&m.id) {
                                                            mst.delivered.push(m.id);
                                                            changed = true;
                                                        }
                                                    }
                                                    if changed {
                                                        save_mail_state(&cfg.data_dir, &account, &mst);
                                                    }
                                                    if !newly.is_empty() && !mail_has_claimable(&cfg.data_dir, &account) {
                                                        extra.extend(crate::systems_extras::redpoint_notify_frames(2, &[2002], &[]));
                                                    }
                                                    Some((proto::CMD_SC_MAIL_RECV_ALL, proto::sc_mail_recv_all(&newly)))
                                                }
                                                proto::CMD_CS_NEWBIE_GET_DATA => {
                                                    let mut body = Vec::new();
                                                    if let Some(tables) = NEWBIE_TABLES.get().and_then(|o| o.as_ref()) {
                                                        let days_now = load_login_days(&cfg.data_dir, &account);
                                                        let ws_now = load_world_state(&cfg.data_dir, &account);
                                                        let ctx = EventCtx { char_state: &char_state, items: items.as_slice(), task_state: &task_state, world: &ws_now, login_days: days_now, house_count: pstate.house.owned.len() as u32, dungeon_finishes: &pstate.dungeon.finish_counts };
                                                        let mut st = load_newbie_state(&cfg.data_dir, &account);
                                                        newbie_reconcile(tables, &mut st, &ctx);
                                                        save_newbie_state(&cfg.data_dir, &account, &st);
                                                        let (stages, newbies) = newbie_snapshot(tables, &st);
                                                        info!("#{n} newbie data: {} stages, {} newbies", stages.len(), newbies.len());
                                                        body = proto::sc_newbie_data(&stages, &newbies);
                                                    }
                                                    Some((proto::CMD_SC_NEWBIE_GET_DATA, body))
                                                }
                                                proto::CMD_CS_NEWBIE_CLAIM_NEWBIE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let nid = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    if let Some(tables) = NEWBIE_TABLES.get().and_then(|o| o.as_ref()) {
                                                        if let Some(d) = tables.newbies.iter().find(|n| n.id == nid).cloned() {
                                                            let mut st = load_newbie_state(&cfg.data_dir, &account);
                                                            let e = st.newbies.entry(nid).or_insert((0, false, false));
                                                            if e.1 && !e.2 {
                                                                let frames = grant_reward_list(&mut items, &mut wallet, &mut pstate, &mut roster, &cfg.data_dir, &account, &d.rewards, 23);
                                                                extra.extend(frames);
                                                                e.2 = true;
                                                                save_newbie_state(&cfg.data_dir, &account, &st);
                                                                info!("#{n} newbie {nid} reward claimed");
                                                            }
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_NEWBIE_CLAIM_NEWBIE, proto::sc_newbie_claim_newbie(nid)))
                                                }
                                                proto::CMD_CS_NEWBIE_CLAIM_STAGE => {
                                                    let f = proto::parse_fields(env.body);
                                                    let sid = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    if let Some(tables) = NEWBIE_TABLES.get().and_then(|o| o.as_ref()) {
                                                        let mut st = load_newbie_state(&cfg.data_dir, &account);
                                                        let se = st.stages.get(&sid).copied().unwrap_or((false, false));
                                                        let all_done = tables.newbies.iter().filter(|n| n.stage == sid).all(|n| st.newbies.get(&n.id).map(|x| x.1).unwrap_or(false));
                                                        if se.0 && !se.1 && all_done {
                                                            if let Some(list) = tables.stage_rewards.get(&sid).cloned() {
                                                                let frames = grant_reward_list(&mut items, &mut wallet, &mut pstate, &mut roster, &cfg.data_dir, &account, &list, 23);
                                                                extra.extend(frames);
                                                            }
                                                            if let Some(e) = st.stages.get_mut(&sid) {
                                                                e.1 = true;
                                                            }
                                                            save_newbie_state(&cfg.data_dir, &account, &st);
                                                            info!("#{n} newbie stage {sid} reward claimed");
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_NEWBIE_CLAIM_STAGE, proto::sc_newbie_claim_stage(sid)))
                                                }
                                                proto::CMD_CS_TASK_ACTIVITY_DATA => {
                                                    let f = proto::parse_fields(env.body);
                                                    let activity_id = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    let mut data: Vec<(u32, u32, bool, bool)> = Vec::new();
                                                    if let Some(defs) = ACT_TASKS.get().and_then(|m| m.get(&activity_id)) {
                                                        let days_now = load_login_days(&cfg.data_dir, &account);
                                                        let ws_now = load_world_state(&cfg.data_dir, &account);
                                                        let ctx = EventCtx { char_state: &char_state, items: items.as_slice(), task_state: &task_state, world: &ws_now, login_days: days_now, house_count: pstate.house.owned.len() as u32, dungeon_finishes: &pstate.dungeon.finish_counts };
                                                        let mut st = load_acttask_state(&cfg.data_dir, &account);
                                                        acttask_reconcile(defs, &mut st, &ctx);
                                                        save_acttask_state(&cfg.data_dir, &account, &st);
                                                        for d in defs {
                                                            let e = st.get(&d.id).copied().unwrap_or((0, false, false));
                                                            data.push((d.id, e.0, e.1, e.2));
                                                        }
                                                    }
                                                    info!("#{n} task activity {activity_id}: {} tasks", data.len());
                                                    Some((proto::CMD_SC_TASK_ACTIVITY_DATA, proto::sc_task_activity_data(activity_id, &data)))
                                                }
                                                proto::CMD_CS_TASK_ACTIVITY_REWARD => {
                                                    let f = proto::parse_fields(env.body);
                                                    let tid = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    let mut def: Option<ActTaskDef> = None;
                                                    if let Some(m) = ACT_TASKS.get() {
                                                        for list in m.values() {
                                                            if let Some(d) = list.iter().find(|t| t.id == tid) {
                                                                def = Some(d.clone());
                                                                break;
                                                            }
                                                        }
                                                    }
                                                    let mut reward_items: Vec<(u32, u32)> = Vec::new();
                                                    if let Some(d) = def {
                                                        let mut st = load_acttask_state(&cfg.data_dir, &account);
                                                        let e = st.entry(tid).or_insert((0, false, false));
                                                        if e.1 && !e.2 {
                                                            extra.extend(grant_reward_list(&mut items, &mut wallet, &mut pstate, &mut roster, &cfg.data_dir, &account, &d.rewards, 23));
                                                            reward_items = d.rewards.clone();
                                                            e.2 = true;
                                                            save_acttask_state(&cfg.data_dir, &account, &st);
                                                            info!("#{n} task activity {tid} reward claimed");
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_TASK_ACTIVITY_REWARD, proto::sc_task_activity_reward(tid, &reward_items)))
                                                }
                                                proto::CMD_CS_TASK_ACTIVITY_CLAIM_ALL => {
                                                    let f = proto::parse_fields(env.body);
                                                    let activity_id = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    let mut claimed_ids: Vec<u32> = Vec::new();
                                                    if let Some(defs) = ACT_TASKS.get().and_then(|m| m.get(&activity_id)).cloned() {
                                                        let days_now = load_login_days(&cfg.data_dir, &account);
                                                        let ws_now = load_world_state(&cfg.data_dir, &account);
                                                        let ctx = EventCtx { char_state: &char_state, items: items.as_slice(), task_state: &task_state, world: &ws_now, login_days: days_now, house_count: pstate.house.owned.len() as u32, dungeon_finishes: &pstate.dungeon.finish_counts };
                                                        let mut st = load_acttask_state(&cfg.data_dir, &account);
                                                        acttask_reconcile(&defs, &mut st, &ctx);
                                                        for d in &defs {
                                                            let e = st.entry(d.id).or_insert((0, false, false));
                                                            if e.1 && !e.2 {
                                                                extra.extend(grant_reward_list(&mut items, &mut wallet, &mut pstate, &mut roster, &cfg.data_dir, &account, &d.rewards, 23));
                                                                e.2 = true;
                                                                claimed_ids.push(d.id);
                                                            }
                                                        }
                                                        save_acttask_state(&cfg.data_dir, &account, &st);
                                                        info!("#{n} task activity {activity_id} claim all: {}", claimed_ids.len());
                                                    }
                                                    Some((proto::CMD_SC_TASK_ACTIVITY_CLAIM_ALL, proto::sc_task_activity_claim_all(activity_id, &claimed_ids)))
                                                }
                                                proto::CMD_CS_10137 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10138, b))
                                                }
                                                proto::CMD_CS_10145 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10146, b))
                                                }
                                                proto::CMD_CS_10600 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10601, b))
                                                }
                                                proto::CMD_CS_10700 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10701, b))
                                                }
                                                proto::CMD_CS_10824 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10825, b))
                                                }
                                                proto::CMD_CS_10930 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10931, b))
                                                }
                                                proto::CMD_CS_20019 => {
                                                    Some((
                                                        proto::CMD_SC_20020,
                                                        crate::systems_world::expose_line_data(&env.body),
                                                    ))
                                                }
                                                proto::CMD_CS_20023 => {
                                                    Some((
                                                        proto::CMD_SC_20024,
                                                        crate::systems_world::expose_region_count(
                                                            &env.body,
                                                            &pstate.expose_counts,
                                                        ),
                                                    ))
                                                }
                                                proto::CMD_CS_20027 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_20028, b))
                                                }
                                                proto::CMD_CS_20100 => {
                                                    // Decode block_list and skip_dynamic before any
                                                    // mutation: skip_dynamic is a statistics-only
                                                    // query and must not reset state or push 20104.
                                                    let f20100 = proto::parse_fields(env.body);
                                                    let mut requested_blocks: Vec<u64> = Vec::new();
                                                    for x in &f20100 {
                                                        match x {
                                                            proto::Field::Varint(1, v) => {
                                                                requested_blocks.push(*v)
                                                            }
                                                            proto::Field::Bytes(1, b) => {
                                                                let mut i = 0;
                                                                while let Some(v) = proto::get_varint(b, &mut i) {
                                                                    requested_blocks.push(v);
                                                                }
                                                            }
                                                            _ => {}
                                                        }
                                                    }
                                                    let skip_dynamic =
                                                        proto::field_varint(&f20100, 2).unwrap_or(0) != 0;
                                                    let mut cst = load_collect_state(&cfg.data_dir, &account);
                                                    let (reset_static, delete_children) = if skip_dynamic {
                                                        (Vec::new(), Vec::new())
                                                    } else {
                                                        reset_completed_mazes_for_list(
                                                            &cfg.data_dir,
                                                            &account,
                                                            &mut cst,
                                                            COLLECT_RUNTIME.get(),
                                                            &requested_blocks,
                                                        )
                                                    };
                                                    if !reset_static.is_empty() {
                                                        info!(
                                                            "#{n} collection list: reset {} completed resettable maze boards, {} stale children (blocks={:?})",
                                                            reset_static.len(),
                                                            delete_children.len(),
                                                            requested_blocks
                                                        );
                                                        let mut delete_ids = delete_children.clone();
                                                        delete_ids.extend(reset_static.iter().copied());
                                                        if !delete_ids.is_empty() {
                                                            extra.push((
                                                                proto::CMD_SC_COLLECTION_DATA_NTF,
                                                                proto::sc_collection_delete_uid(&delete_ids),
                                                            ));
                                                        }
                                                        extra.push((
                                                            proto::CMD_SC_COLLECTION_DATA_NTF,
                                                            proto::sc_collection_reset_list_ntf(&reset_static, 1),
                                                        ));
                                                    }
                                                    let rows: Vec<(
                                                        u64,
                                                        u32,
                                                        u32,
                                                        u64,
                                                        u64,
                                                        (u64, u64, u64),
                                                        u64,
                                                        Option<(u64, u64, u64)>,
                                                    )> = cst
                                                        .items
                                                        .iter()
                                                        .filter(|it| {
                                                            (requested_blocks.is_empty()
                                                                || requested_blocks.contains(&it.block))
                                                                && (!skip_dynamic || it.from_id == 0)
                                                        })
                                                        .map(|it| {
                                                            let loc = (it.loc[0] as u64, it.loc[1] as u64, it.loc[2] as u64);
                                                            let fl = it.from_loc.map(|f| (f[0] as u64, f[1] as u64, f[2] as u64));
                                                            (it.uniq, it.cfg, it.status, it.status_time, it.block, loc, it.from_id, fl)
                                                        })
                                                        .collect();
                                                    info!(
                                                        "#{n} collection list: {} saved items (blocks={:?}, skip_dynamic={skip_dynamic})",
                                                        rows.len(),
                                                        requested_blocks
                                                    );
                                                    let mut list_body = proto::sc_collection_get_list(&rows);
                                                    // G4-GAME-006: merge unclaimed battle reward objects
                                                    // (from_type=3 full items) into the same 20101 list.
                                                    let er_store = crate::encounter_rewards::load_store(&cfg.data_dir, &account);
                                                    for it in crate::encounter_rewards::active_list_item_bytes(
                                                        &er_store,
                                                        &requested_blocks,
                                                        skip_dynamic,
                                                    ) {
                                                        proto::put_bytes_field_always(&mut list_body, 2, &it);
                                                    }
                                                    Some((proto::CMD_SC_20101, list_body))
                                                }
                                                proto::CMD_CS_20310 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_20311, b))
                                                }
                                                proto::CMD_CS_20350 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_20351, b))
                                                }
                                                proto::CMD_CS_20910 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let clear_all = proto::field_varint(&f, 1).unwrap_or(0) != 0;
                                                    if clear_all {
                                                        battle_keys.clear();
                                                    } else {
                                                        for fl in &f {
                                                            if let proto::Field::Varint(2, k) = fl {
                                                                battle_keys.remove(k);
                                                            }
                                                        }
                                                    }
                                                    let remaining = battle_keys.len() as u32;
                                                    info!("#{n} clear battle data: clear_all={clear_all} remaining={remaining}");
                                                    Some((proto::CMD_SC_20911, proto::sc_clear_battle_data_rsp(remaining)))
                                                }
                                                proto::CMD_CS_21200 => {
                                                    let ws = load_world_state(&cfg.data_dir, &account);
                                                    let discovered: Vec<(u32, u64)> = ws
                                                        .discovered_subregions
                                                        .iter()
                                                        .filter_map(|s| {
                                                            region_for_subregion(*s)
                                                                .map(|r| (r, *s))
                                                        })
                                                        .collect();
                                                    Some((
                                                        proto::CMD_SC_21201,
                                                        proto::sc_region_progress_rsp(&discovered),
                                                    ))
                                                }
                                                proto::CMD_CS_21300 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21301, b))
                                                }
                                                proto::CMD_CS_21400 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21401, b))
                                                }
                                                proto::CMD_CS_21500 => {
                                                    let killed: Vec<u32> = pstate
                                                        .patrol_kills
                                                        .iter()
                                                        .map(|k| k.monster_id)
                                                        .collect();
                                                    Some((proto::CMD_SC_21501, crate::patrol::patrol_monster_res(&killed)))
                                                }
                                                proto::CMD_CS_21600 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21601, b))
                                                }
                                                proto::CMD_CS_21800 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21801, b))
                                                }
                                                proto::CMD_CS_21802 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21803, b))
                                                }
                                                proto::CMD_CS_21900 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21901, b))
                                                }
                                                proto::CMD_CS_22404 => {
                                                    let gs = load_guide_store(&cfg.data_dir, &account);
                                                    let infos: Vec<(u32, u32, bool, bool)> = gs
                                                        .guides
                                                        .iter()
                                                        .map(|(g, e)| (*g, e.0, e.1, e.2))
                                                        .collect();
                                                    let evs: Vec<(u32, Vec<u8>)> =
                                                        gs.events.iter().map(|(g, h)| (*g, unhex(h))).collect();
                                                    info!("#{n} rookie guide infos: {} guides, {} events", infos.len(), evs.len());
                                                    Some((
                                                        proto::CMD_SC_22405,
                                                        proto::sc_rookie_guide_infos(&infos, &evs),
                                                    ))
                                                }
                                                proto::CMD_CS_22502 => {
                                                    let st = load_interact_state(&cfg.data_dir, &account);
                                                    let rows: Vec<(u32, u64, u32)> = st
                                                        .items
                                                        .iter()
                                                        .map(|e| (e.ty, e.inst_id, e.state))
                                                        .collect();
                                                    info!(
                                                        "#{n} interact-state list: {} saved records",
                                                        rows.len()
                                                    );
                                                    Some((
                                                        proto::CMD_SC_22503,
                                                        proto::sc_interact_states_list(&rows),
                                                    ))
                                                }
                                                proto::CMD_CS_22512 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_22513, b))
                                                }
                                                proto::CMD_CS_22518 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_22519, b))
                                                }
                                                proto::CMD_CS_22525 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_22526, b))
                                                }
                                                proto::CMD_CS_22700 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_22701, b))
                                                }
                                                proto::CMD_CS_23000 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_23001, b))
                                                }
                                                proto::CMD_CS_23009 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_23010, b))
                                                }
                                                proto::CMD_CS_23403 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_23404, b))
                                                }
                                                proto::CMD_CS_23970 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_23971, b))
                                                }
                                                proto::CMD_CS_23980 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_23981, b))
                                                }
                                                proto::CMD_CS_24303 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_24304, b))
                                                }
                                                proto::CMD_CS_24500 => {
                                                    let st = load_npc_interact_records(&cfg.data_dir, &account);
                                                    let rows: Vec<(u64, u32)> = st
                                                        .records
                                                        .iter()
                                                        .map(|r| (r.npc_id, r.interact_state))
                                                        .collect();
                                                    info!(
                                                        "#{n} npc interact records: {} saved",
                                                        rows.len()
                                                    );
                                                    Some((
                                                        proto::CMD_SC_24501,
                                                        proto::sc_npc_interact_record_get_data(&rows),
                                                    ))
                                                }
                                                proto::CMD_CS_24502 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let rec = proto::field_bytes(&f, 1).unwrap_or(&[]);
                                                    let rf = proto::parse_fields(rec);
                                                    let npc_id = proto::field_varint(&rf, 1).unwrap_or(0);
                                                    let state =
                                                        proto::field_varint(&rf, 2).unwrap_or(0) as u32;
                                                    if npc_id != 0 && (state == 1 || state == 2) {
                                                        set_npc_interact_record(
                                                            &cfg.data_dir,
                                                            &account,
                                                            npc_id,
                                                            state,
                                                        );
                                                    }
                                                    Some((
                                                        proto::CMD_SC_24503,
                                                        proto::sc_npc_interact_record_trigger(
                                                            npc_id, state,
                                                        ),
                                                    ))
                                                }
                                                proto::CMD_CS_10316 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let v = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, v);
                                                    Some((proto::CMD_SC_10317, b))
                                                }
                                                proto::CMD_CS_10900 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let event = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut b = Vec::new();
                                                    let mut keys: Vec<String> = Vec::new();
                                                    for fl in &f {
                                                        if let proto::Field::Bytes(2, x) = fl {
                                                            proto::put_bytes_field_always(&mut b, 3, x);
                                                            if event == 101 {
                                                                if let Ok(txt) = std::str::from_utf8(x) {
                                                                    keys.push(txt.to_string());
                                                                }
                                                            }
                                                        }
                                                    }
                                                    // event 101: a subregion teleport point unlocked (arg = point id).
                                                    if event == 101 && !keys.is_empty() {
                                                        {
                                                            let mut ws = load_world_state(&cfg.data_dir, &account);
                                                            let mut changed = false;
                                                            for k in &keys {
                                                                if let Ok(id) = k.parse::<u64>() {
                                                                    if id != 0 && !ws.teleports.contains(&id) {
                                                                        ws.teleports.push(id);
                                                                        changed = true;
                                                                    }
                                                                }
                                                            }
                                                            if changed {
                                                                save_world_state(&cfg.data_dir, &account, &ws);
                                                            }
                                                        }
                                                    
                                                        // newbie progress (teleport points) is pushed right away
                                                        {
                                                            let ws_now = load_world_state(&cfg.data_dir, &account);
                                                            let days_now = load_login_days(&cfg.data_dir, &account);
                                                            let ctx = EventCtx {
                                                                char_state: &char_state,
                                                                items: items.as_slice(),
                                                                task_state: &task_state,
                                                                world: &ws_now,
                                                                login_days: days_now,
                                                                house_count: pstate.house.owned.len() as u32,
                                                                dungeon_finishes: &pstate.dungeon.finish_counts,
                                                            };
                                                            if let Some(fr) = newbie_sync_frame(&cfg.data_dir, &account, &ctx) {
                                                                extra.push(fr);
                                                            }
                                                        }
                                                        if let Some(ae) = ACH_ENGINE.get() {
                                                            let mut done: Vec<u32> = Vec::new();
                                                            for k in &keys {
                                                                done.extend(ach.on_event(ae, 42, Some(k), 1));
                                                            }
                                                            let now_ms = std::time::SystemTime::now()
                                                                .duration_since(std::time::UNIX_EPOCH)
                                                                .map(|d| d.as_millis() as u64)
                                                                .unwrap_or(0);
                                                            for aid in done {
                                                                if !ach.claimed.contains(&aid) {
                                                                    extra.push((
                                                                        proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                                                                        proto::sc_achievement_complete(aid, 1, now_ms),
                                                                    ));
                                                                }
                                                            }
                                                            ach.save(&cfg.data_dir, &account);
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_10901, b))
                                                }
                                                proto::CMD_CS_UNLOCK_TELEPORT => {
                                                    let f = proto::parse_fields(env.body);
                                                    let tid = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut b = Vec::new();
                                                    if tid != 0 {
                                                        let mut ws = load_world_state(&cfg.data_dir, &account);
                                                        if !ws.teleports.contains(&tid) {
                                                            ws.teleports.push(tid);
                                                        }
                                                        save_world_state(&cfg.data_dir, &account, &ws);
                                                        let ws_now = load_world_state(&cfg.data_dir, &account);
                                                        let days_now = load_login_days(&cfg.data_dir, &account);
                                                        let ctx = EventCtx {
                                                            char_state: &char_state,
                                                            items: items.as_slice(),
                                                            task_state: &task_state,
                                                            world: &ws_now,
                                                            login_days: days_now,
                                                            house_count: pstate.house.owned.len() as u32,
                                                            dungeon_finishes: &pstate.dungeon.finish_counts,
                                                        };
                                                        if let Some(fr) = newbie_sync_frame(&cfg.data_dir, &account, &ctx) {
                                                            extra.push(fr);
                                                        }
                                                    }
                                                    proto::put_varint_field(&mut b, 1, tid);
                                                    Some((proto::CMD_SC_UNLOCK_TELEPORT, b))
                                                }
                                                proto::CMD_CS_20005 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let v = proto::field_varint(&f, 1).unwrap_or(0);
                                                    if v != 0 {
                                                        let mut ws = load_world_state(&cfg.data_dir, &account);
                                                        if !ws.savepoints.contains(&v) {
                                                            ws.savepoints.push(v);
                                                        }
                                                        ws.current_savepoint = v;
                                                        if !is_instance_savepoint_id(v) {
                                                            ws.host_current_savepoint = v;
                                                        }
                                                        save_world_state(&cfg.data_dir, &account, &ws);
                                                    }
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, v);
                                                    Some((proto::CMD_SC_20006, b))
                                                }
                                                proto::CMD_CS_23003 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let v = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, v);
                                                    Some((proto::CMD_SC_23004, b))
                                                }
                                                proto::CMD_CS_20014 => {
                                                    let now_ms = unix_ms();
                                                    let prev_t = pstate.world_time;
                                                    let cur_t = pstate.world_now(now_ms);
                                                    // Align responses also advance the persisted
                                                    // anchor and evaluate crossing-aware waits.
                                                    pstate.world_sync_now(now_ms);
                                                    if cur_t != prev_t || pstate.world_time_anchor_ms != 0 {
                                                        let _ = pstate.save(&cfg.data_dir, &account);
                                                    }
                                                    let mut tframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                    if cur_t != prev_t {
                                                        if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                            if let Some(st) = task_state.as_mut() {
                                                                let prev_fin = st.finished.len();
                                                                tframes.extend(if clock_advance_allowed(prev_t, cur_t) { engine.on_world_time_advance(st, prev_t, cur_t) } else { Vec::new() });
                                                                if st.finished.len() > prev_fin {
                                                                    let finished_now: Vec<u32> = st.finished[prev_fin..]
                                                                        .iter()
                                                                        .map(|(t, _)| *t)
                                                                        .collect();
                                                                    finalize_finished_tasks(
                                                                        engine,
                                                                        &mut pstate,
                                                                        &mut items,
                                                                        &mut roster,
                                                                        &mut ach,
                                                                        Some(&*st),
                                                                        &finished_now,
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        &mut tframes,
                                                                        &mut pending_awards,
                                                                        n,
                                                                    );
                                                                }
                                                                let mut pf = Vec::new();
                                                                progress_server_waits(engine, st, &pstate, &mut items, &roster, current_map as u64, &cfg.data_dir, &account, &mut pf, false, false);
                                                                tframes.extend(pf);
                                                            }
                                                            let keys: Vec<String> = pstate.side_tasks.keys().cloned().collect();
                                                            for key in keys {
                                                                let Some(saved) = pstate.side_tasks.get(&key).cloned() else { continue };
                                                                let mut ts = saved.to_state();
                                                                let prev_fin = ts.finished.len();
                                                                let sf = if clock_advance_allowed(prev_t, cur_t) { engine.on_world_time_advance_side(&mut ts, prev_t, cur_t) } else { Vec::new() };
                                                                if sf.is_empty() {
                                                                    continue;
                                                                }
                                                                tframes.extend(sf);
                                                                if ts.finished.len() > prev_fin {
                                                                    if let Ok(tid) = key.parse::<u32>() {
                                                                        pstate.side_tasks.remove(&key);
                                                                        pstate.accepted_tasks.retain(|x| *x != tid);
                                                                        if !pstate.completed_tasks.contains(&tid) {
                                                                            pstate.completed_tasks.push(tid);
                                                                        }
                                                                        finalize_finished_tasks(
                                                                            engine,
                                                                            &mut pstate,
                                                                            &mut items,
                                                                            &mut roster,
                                                                            &mut ach,
                                                                            task_state.as_ref(),
                                                                            &[tid],
                                                                            &cfg.data_dir,
                                                                            &account,
                                                                            &mut tframes,
                                                                            &mut pending_awards,
                                                                            n,
                                                                        );
                                                                        if let Some(st) = task_state.as_mut() {
                                                                            tframes.extend(engine.on_server_task_finished(st, tid));
                                                                        }
                                                                    }
                                                                } else {
                                                                    let mut ns = crate::progression::SideTask::from_state(&ts);
                                                                    if let Some(old) = pstate.side_tasks.get(&key) {
                                                                        ns.subquest = old.subquest;
                                                                    }
                                                                    pstate.side_tasks.insert(key, ns);
                                                                }
                                                            }
                                                        }
                                                        if !tframes.is_empty() {
                                                            save_progress(
                                                                &cfg.data_dir,
                                                                &account,
                                                                role_id,
                                                                role_gender,
                                                                &role_name,
                                                                &second_role_name,
                                                                role_named,
                                                                current_map,
                                                                &task_state,
                                                                &items,
                                                            );
                                                            extra.extend(tframes);
                                                        }
                                                    }
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 1, cur_t as u64);
                                                    proto::put_varint_field(&mut b, 2, pstate.world_weather as u64);
                                                    Some((proto::CMD_SC_20015, b))
                                                }
                                                proto::CMD_CS_20012 => {
                                                    let now_ms = std::time::SystemTime::now()
                                                        .duration_since(std::time::UNIX_EPOCH)
                                                        .map(|d| d.as_millis() as u64)
                                                        .unwrap_or(0);
                                                    let f = proto::parse_fields(env.body);
                                                    let slip = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let weather = proto::field_varint(&f, 2).unwrap_or(0);
                                                    let lock = proto::field_varint(&f, 3).unwrap_or(0);
                                                    let unlock = proto::field_varint(&f, 4).unwrap_or(0);
                                                    let prev_t = pstate.world_now(now_ms);
                                                    if lock != 0 {
                                                        // proto3 oneof should not carry both;
                                                        // lock wins deterministically. Freeze at
                                                        // the requested slip when supplied.
                                                        let cur = pstate.world_now(now_ms);
                                                        let frozen = if slip > 0 { (slip % 1440) as u32 } else { cur };
                                                        pstate.world_stamp(now_ms, frozen);
                                                        pstate.world_time_locked = true;
                                                    } else if unlock != 0 {
                                                        let cur = pstate.world_now(now_ms);
                                                        let base = if slip > 0 { (slip % 1440) as u32 } else { cur };
                                                        pstate.world_stamp(now_ms, base);
                                                        pstate.world_time_locked = false;
                                                    } else if slip > 0 {
                                                        pstate.world_stamp(now_ms, (slip % 1440) as u32);
                                                    }
                                                    if weather > 0 {
                                                        pstate.world_weather = weather as u32;
                                                    }
                                                    // Weather derivation when request weather=0 is
                                                    // intentionally not guessed; persisted weather stays.
                                                    let resp_slip = if slip > 0 { slip } else { pstate.world_time as u64 };
                                                    let resp_weather = pstate.world_weather as u64;
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, resp_slip);
                                                    proto::put_varint_field(&mut b, 3, resp_weather);
                                                    if lock != 0 {
                                                        proto::put_varint_field(&mut b, 4, lock);
                                                    }
                                                    if unlock != 0 {
                                                        proto::put_varint_field(&mut b, 5, unlock);
                                                    }
                                                    if let Err(e) = pstate.save(&cfg.data_dir, &account) {
                                                        warn!("#{n} gametime save failed: {e}");
                                                    }
                                                    if slip > 0 || unlock != 0 {
                                                        let wt = pstate.world_time;
                                                        let mut tframes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                        let mut changed = false;
                                                        if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                            if let Some(st) = task_state.as_mut() {
                                                                let prev_fin = st.finished.len();
                                                                let mf = engine.on_world_time_advance(st, prev_t, wt);
                                                                if !mf.is_empty() {
                                                                    tframes.extend(mf);
                                                                    changed = true;
                                                                }
                                                                if st.finished.len() > prev_fin {
                                                                    let finished_now: Vec<u32> = st.finished[prev_fin..]
                                                                        .iter()
                                                                        .map(|(t, _)| *t)
                                                                        .collect();
                                                                    finalize_finished_tasks(
                                                                        engine,
                                                                        &mut pstate,
                                                                        &mut items,
                                                                        &mut roster,
                                                                        &mut ach,
                                                                        Some(&*st),
                                                                        &finished_now,
                                                                        &cfg.data_dir,
                                                                        &account,
                                                                        &mut tframes,
                                                                        &mut pending_awards,
                                                                        n,
                                                                    );
                                                                }
                                                            }
                                                            let keys: Vec<String> = pstate.side_tasks.keys().cloned().collect();
                                                            for key in keys {
                                                                let Some(saved) = pstate.side_tasks.get(&key).cloned() else { continue };
                                                                let mut ts = saved.to_state();
                                                                let prev_fin = ts.finished.len();
                                                                let sf = engine.on_world_time_advance_side(&mut ts, prev_t, wt);
                                                                if sf.is_empty() {
                                                                    continue;
                                                                }
                                                                tframes.extend(sf);
                                                                changed = true;
                                                                if ts.finished.len() > prev_fin {
                                                                    if let Ok(tid) = key.parse::<u32>() {
                                                                        pstate.side_tasks.remove(&key);
                                                                        pstate.accepted_tasks.retain(|x| *x != tid);
                                                                        if !pstate.completed_tasks.contains(&tid) {
                                                                            pstate.completed_tasks.push(tid);
                                                                        }
                                                                        finalize_finished_tasks(
                                                                            engine,
                                                                            &mut pstate,
                                                                            &mut items,
                                                                            &mut roster,
                                                                            &mut ach,
                                                                            task_state.as_ref(),
                                                                            &[tid],
                                                                            &cfg.data_dir,
                                                                            &account,
                                                                            &mut tframes,
                                                                            &mut pending_awards,
                                                                            n,
                                                                        );
                                                                        if let Some(st) = task_state.as_mut() {
                                                                            tframes.extend(engine.on_server_task_finished(st, tid));
                                                                        }
                                                                    }
                                                                } else {
                                                                    let mut next_saved = crate::progression::SideTask::from_state(&ts);
                                                                    next_saved.subquest = saved.subquest;
                                                                    pstate.side_tasks.insert(key, next_saved);
                                                                }
                                                            }
                                                        }
                                                        if changed {
                                                            let _ = pstate.save(&cfg.data_dir, &account);
                                                            save_progress(
                                                                &cfg.data_dir,
                                                                &account,
                                                                role_id,
                                                                role_gender,
                                                                &role_name,
                                                                &second_role_name,
                                                                role_named,
                                                                current_map,
                                                                &task_state,
                                                                &items,
                                                            );
                                                            post_reply.extend(tframes);
                                                        }
                                                        info!("#{n} gametime setup slip={} weather={} lock={} unlock={} task_frames={}", slip, weather, lock, unlock, extra.len());
                                                    } else {
                                                        info!("#{n} gametime setup slip={} weather={} lock={} unlock={}", slip, weather, lock, unlock);
                                                    }
                                                    Some((proto::CMD_SC_20013, b))
                                                }
                                                proto::CMD_CS_22504 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let v = proto::field_bytes(&f, 1).unwrap_or(b"").to_vec();
                                                    if !v.is_empty() {
                                                        let inner = proto::parse_fields(&v);
                                                        let ty = proto::field_varint(&inner, 1).unwrap_or(0) as u32;
                                                        let inst_id = proto::field_varint(&inner, 2).unwrap_or(0);
                                                        let state = proto::field_varint(&inner, 3).unwrap_or(0) as u32;
                                                        if inst_id != 0 {
                                                            interact_state_set(&cfg.data_dir, &account, ty, inst_id, state);
                                                            info!(
                                                                "#{n} interact-state update type={ty} inst={inst_id} state={state}"
                                                            );
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_22505, proto::sc_interact_state_update(&v)))
                                                }
                                                proto::CMD_CS_22506 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let ty = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    let inst_id = proto::field_varint(&f, 2).unwrap_or(0);
                                                    if inst_id != 0 {
                                                        interact_state_remove(&cfg.data_dir, &account, ty, inst_id);
                                                        info!(
                                                            "#{n} interact-state delete type={ty} inst={inst_id}"
                                                        );
                                                    }
                                                    Some((proto::CMD_SC_22507, proto::sc_interact_state_delete()))
                                                }
                                                proto::CMD_CS_24034 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let st = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let mut inner = Vec::new();
                                                    proto::put_varint_field(&mut inner, 1, st);
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &inner);
                                                    Some((proto::CMD_SC_24035, b))
                                                }
                                                proto::CMD_CS_10740 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10741, b))
                                                }
                                                proto::CMD_CS_10742 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mut b = Vec::new();
                                                    for fl in &f {
                                                        if let proto::Field::Bytes(2, x) = fl {
                                                            proto::put_bytes_field_always(&mut b, 3, x);
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_10743, b))
                                                }
                                                proto::CMD_CS_24032 => {
                                                    let mut b = Vec::new();
                                                    for (ty, val) in [(1u64, 1u64), (2, 0), (3, 0), (4, 1), (5, 1), (6, 0), (7, 1), (8, 0)] {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, ty);
                                                        if val != 0 {
                                                            proto::put_varint_field(&mut e, 2, val);
                                                        }
                                                        proto::put_bytes_field_always(&mut b, 2, &e);
                                                    }
                                                    Some((proto::CMD_SC_24033, b))
                                                }
                                                proto::CMD_CS_10313 => {
                                                    let mut b = Vec::new();
                                                    if let Some(st) = task_state.as_ref() {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, st.task_id as u64);
                                                        proto::put_varint_field(&mut e, 2, st.task_type as u64);
                                                        proto::put_bytes_field_always(&mut b, 2, &e);
                                                    }
                                                    Some((proto::CMD_SC_10314, b))
                                                }
                                                proto::CMD_CS_10400 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let shop = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let goods: &[(u64, u64, u64)] = match shop {
                                                        199 => &[(19_901_001, 770_002, 360), (19_901_002, 770_002, 360), (19_901_003, 770_002, 360), (19_901_004, 770_002, 360)],
                                                        _ => &[],
                                                    };
                                                    let mut b = Vec::new();
                                                    // Official 10401 echoes shop_id in field 2 before goods;
                                                    // the client needs it to bind the catalog to the tab.
                                                    proto::put_varint_field(&mut b, 2, shop);
                                                    for &(id, money, num) in goods {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, id);
                                                        proto::put_varint_field(&mut e, 2, money);
                                                        proto::put_varint_field(&mut e, 3, num);
                                                        proto::put_bytes_field_always(&mut b, 3, &e);
                                                    }
                                                    Some((proto::CMD_SC_10401, b))
                                                }
                                                proto::CMD_CS_10500 => {
                                                    let mut b = Vec::new();
                                                    for &cid in roster.iter() {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, proto::owned_inst_id(cid));
                                                        proto::put_bytes_field_always(&mut b, 2, &e);
                                                    }
                                                    Some((proto::CMD_SC_10501, b))
                                                }
                                                proto::CMD_CS_10810 => {
                                                    let mut b = Vec::new();
                                                    let mut e = Vec::new();
                                                    proto::put_varint_field(&mut e, 1, 1001);
                                                    proto::put_bytes_field_always(&mut b, 2, &e);
                                                    Some((proto::CMD_SC_10811, b))
                                                }
                                                proto::CMD_CS_20162 => {
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, 1);
                                                    proto::put_varint_field(&mut b, 3, 1);
                                                    Some((proto::CMD_SC_20163, b))
                                                }
                                                proto::CMD_CS_20305 => {
                                                    let f = proto::parse_fields(env.body);
                                                    let channel = proto::field_bytes(&f, 1).unwrap_or(b"").to_vec();
                                                    let region = proto::field_bytes(&f, 2).unwrap_or(b"").to_vec();
                                                    let mut b = Vec::new();
                                                    let goods: [(u64, u64, &[u8], &[u8]); 2] = [
                                                        (100_001, 1001, b"IDR", b"16000"),
                                                        (100_002, 1002, b"IDR", b"79000"),
                                                    ];
                                                    let _ = (&channel, &region);
                                                    for (id, sub, cur, price) in goods {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, id);
                                                        proto::put_varint_field(&mut e, 2, 2);
                                                        proto::put_varint_field(&mut e, 3, sub);
                                                        proto::put_bytes_field(&mut e, 4, cur);
                                                        proto::put_bytes_field(&mut e, 5, price);
                                                        proto::put_bytes_field_always(&mut b, 2, &e);
                                                    }
                                                    Some((proto::CMD_SC_20306, b))
                                                }
                                                proto::CMD_CS_20550 => {
                                                    let mut b = Vec::new();
                                                    let mut e = Vec::new();
                                                    proto::put_varint_field(&mut e, 1, 2001);
                                                    proto::put_bytes_field_always(&mut b, 2, &e);
                                                    Some((proto::CMD_SC_20551, b))
                                                }
                                                proto::CMD_CS_20703 => {
                                                    let mut common = Vec::new();
                                                    let mut groups = Vec::new();
                                                    let mut data = Vec::new();
                                                    proto::put_bytes_field_always(&mut data, 1, &common);
                                                    proto::put_bytes_field_always(&mut data, 4, &groups);
                                                    let _ = &mut common;
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &data);
                                                    Some((proto::CMD_SC_20704, b))
                                                }
                                                proto::CMD_CS_20850 => {
                                                    let mut rewards = Vec::new();
                                                    let items: [(u32, u32); 2] = [(21_100_001, 1), (12_230_001, 3)];
                                                    for day in 1..=7u32 {
                                                        let mut its = Vec::new();
                                                        for (id, count) in items {
                                                            let mut it = Vec::new();
                                                            proto::put_varint_field(&mut it, 1, id as u64);
                                                            proto::put_varint_field(&mut it, 2, count as u64);
                                                            proto::put_bytes_field_always(&mut its, 2, &it);
                                                        }
                                                        let mut day_msg = Vec::new();
                                                        proto::put_varint_field(&mut day_msg, 1, day as u64);
                                                        proto::put_bytes_field_always(&mut day_msg, 2, &its);
                                                        proto::put_bytes_field_always(&mut rewards, 8, &day_msg);
                                                    }
                                                    let mut gift = Vec::new();
                                                    proto::put_varint_field(&mut gift, 1, 1001);
                                                    proto::put_bytes_field_always(&mut gift, 8, &rewards);
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &gift);
                                                    Some((proto::CMD_SC_20851, b))
                                                }
                                                proto::CMD_CS_21100 => {
                                                    let mut b = Vec::new();
                                                    for id in [1001u64, 1002u64] {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, id);
                                                        proto::put_bytes_field_always(&mut b, 2, &e);
                                                    }
                                                    Some((proto::CMD_SC_21101, b))
                                                }
                                                proto::CMD_CS_21206 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_21207, b))
                                                }
                                                proto::CMD_CS_21503 => {
                                                    let resp = crate::patrol::patrol_monster_pos_res(env.body);
                                                    Some((proto::CMD_SC_21504, resp))
                                                }
                                                proto::CMD_CS_21700 => {
                                                    let mut infos = Vec::new();
                                                    let _ = &mut infos;
                                                    let mut list = Vec::new();
                                                    proto::put_bytes_field_always(&mut list, 1, &infos);
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &list);
                                                    Some((proto::CMD_SC_21701, b))
                                                }
                                                proto::CMD_CS_22000 => {
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, 1);
                                                    proto::put_varint_field(&mut b, 3, 1);
                                                    Some((proto::CMD_SC_22001, b))
                                                }
                                                proto::CMD_CS_22100 => {
                                                    let mut abyss = Vec::new();
                                                    let _ = &mut abyss;
                                                    let mut act = Vec::new();
                                                    proto::put_varint_field(&mut act, 1, 1000);
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &abyss);
                                                    proto::put_bytes_field_always(&mut b, 3, &act);
                                                    Some((proto::CMD_SC_22101, b))
                                                }
                                                proto::CMD_CS_22300 => {
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 3, 12);
                                                    proto::put_varint_field(&mut b, 5, 2);
                                                    Some((proto::CMD_SC_22301, b))
                                                }
                                                proto::CMD_CS_22328 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_22329, b))
                                                }
                                                proto::CMD_CS_22520 => {
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 2, 69);
                                                    proto::put_varint_field(&mut b, 5, 1_792_011_600);
                                                    Some((proto::CMD_SC_22521, b))
                                                }
                                                proto::CMD_CS_22800 => {
                                                    let mut b = Vec::new();
                                                    for &cid in roster.iter() {
                                                        let mut e = Vec::new();
                                                        proto::put_varint_field(&mut e, 1, proto::owned_inst_id(cid));
                                                        proto::put_bytes_field_always(&mut b, 2, &e);
                                                    }
                                                    Some((proto::CMD_SC_22801, b))
                                                }
                                                proto::CMD_CS_22913 => {
                                                    let mut inner = Vec::new();
                                                    let _ = &mut inner;
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &inner);
                                                    Some((proto::CMD_SC_22914, b))
                                                }
                                                proto::CMD_CS_23102 => {
                                                    let mut inner = Vec::new();
                                                    let _ = &mut inner;
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &inner);
                                                    Some((proto::CMD_SC_23103, b))
                                                }
                                                proto::CMD_CS_23200 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_23201, b))
                                                }
                                                proto::CMD_CS_23407 => {
                                                    let level = pstate.intel.level.max(1);
                                                    let total = pstate.intel.total_coin_earned;
                                                    Some((
                                                        proto::CMD_SC_23408,
                                                        crate::encounter_rewards::intel_center_info_bytes(level, total),
                                                    ))
                                                }
                                                proto::CMD_CS_23802 => {
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 1, 1);
                                                    Some((proto::CMD_SC_23803, b))
                                                }
                                                proto::CMD_CS_24161 => {
                                                    let mut p = Vec::new();
                                                    proto::put_varint_field(&mut p, 1, 2);
                                                    proto::put_varint_field(&mut p, 2, 1_790_395_200);
                                                    proto::put_varint_field(&mut p, 3, 1_802_807_999);
                                                    proto::put_varint_field(&mut p, 4, 1_802_804_399);
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &p);
                                                    Some((proto::CMD_SC_24162, b))
                                                }
                                                proto::CMD_CS_24320 => {
                                                    // Default authored vehicle 1001 with skin 201001001; stable
                                                    // per-role UID so owned/equipped stay consistent across reconnects.
                                                    let vuid = 1_000_001_001u64;
                                                    let mut eq = Vec::new();
                                                    proto::put_varint_field(&mut eq, 1, vuid);
                                                    proto::put_varint_field(&mut eq, 2, 1001);
                                                    proto::put_varint_field(&mut eq, 3, 201001001);
                                                    let mut veh = Vec::new();
                                                    proto::put_varint_field(&mut veh, 1, vuid);
                                                    proto::put_varint_field(&mut veh, 2, 1001);
                                                    proto::put_varint_field(&mut veh, 3, 201001001);
                                                    let mut vd = Vec::new();
                                                    // VehicleData.owned is `repeated OneVehicleData`:
                                                    // each entry is the OneVehicleData message itself
                                                    // (uid=1,id=2,skin_ids=3), never an extra wrapper.
                                                    proto::put_bytes_field_always(&mut vd, 1, &veh);
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &eq);
                                                    proto::put_bytes_field_always(&mut b, 3, &vd);
                                                    Some((proto::CMD_SC_24321, b))
                                                }
                                                proto::CMD_CS_24326 => {
                                                    let mut inner = Vec::new();
                                                    let _ = &mut inner;
                                                    let mut b = Vec::new();
                                                    proto::put_bytes_field_always(&mut b, 2, &inner);
                                                    Some((proto::CMD_SC_24327, b))
                                                }
                                                proto::CMD_CS_24480 => {
                                                    // Recorded answer for an activity that is not open.
                                                    let mut b = Vec::new();
                                                    proto::put_varint_field(&mut b, 1, 2206);
                                                    Some((proto::CMD_SC_24481, b))
                                                }
                                                proto::CMD_CS_24520 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_24521, b))
                                                }
                                                proto::CMD_CS_10011 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_10012, b))
                                                }
                                                proto::CMD_CS_24000 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_24001, b))
                                                }
                                                proto::CMD_CS_24002 => {
                                                    let b: Vec<u8> = Vec::new();
                                                    Some((proto::CMD_SC_24003, b))
                                                }
                                                proto::CMD_CS_SAVEPOINT_UNLOCK => {
                                                    let f = proto::parse_fields(env.body);
                                                    let id = proto::field_varint(&f, 1).unwrap_or(0);
                                                    info!("#{n} savepoint unlock {id}");
                                                    if id != 0 {
                                                        let mut ws = load_world_state(&cfg.data_dir, &account);
                                                        if !ws.savepoints.contains(&id) {
                                                            ws.savepoints.push(id);
                                                            save_world_state(&cfg.data_dir, &account, &ws);
                                                        }
                                                    }
                                                    Some((
                                                        proto::CMD_SC_SAVEPOINT_UNLOCK,
                                                        proto::sc_savepoint_unlock(id),
                                                    ))
                                                }
                                                proto::CMD_CS_BATTLE_LOG_REPORT => {
                // Battle events: GES_BattleCastSkill (146), GES_BattleDamageReach (149),
                // GES_CharacterDamageTotal (147). The last arg token is the skill/damage id.
                if let Some(ae) = ACH_ENGINE.get() {
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let mut done: Vec<u32> = Vec::new();
                    done.extend(ach.on_event(ae, 146, Some("6"), 1));
                    done.extend(ach.on_event(ae, 149, Some("100"), 1));
                    done.extend(ach.on_event(ae, 147, Some("0"), 10_000));
                    for aid in done {
                        if !ach.claimed.contains(&aid) {
                            extra.push((
                                proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                                proto::sc_achievement_complete(aid, 1, now_ms),
                            ));
                        }
                    }
                    ach.save(&cfg.data_dir, &account);
                }
                                                    // The battle is client authoritative: the client
                                                    // streams its own event segments and the only thing
                                                    // it needs back is the segment id.
                                                    let f = proto::parse_fields(env.body);
                                                    let uid = proto::field_varint(&f, 1).unwrap_or(0);
                                                    let segment = proto::field_varint(&f, 2).unwrap_or(0) as u32;
                                                    Some((
                                                        proto::CMD_SC_BATTLE_LOG_REPORT,
                                                        proto::sc_battle_log_report(uid, segment),
                                                    ))
                                                }
                                                proto::CMD_CS_ACHIEVEMENT_QUERY => {
                                                    if let Some(ae) = ACH_ENGINE.get() {
                                                        Some((proto::CMD_SC_ACHIEVEMENT_QUERY, ach.query_data(ae)))
                                                    } else {
                                                        Some((proto::CMD_SC_ACHIEVEMENT_QUERY, proto::sc_achievement_query(&proto::PROLOGUE_ACHIEVEMENTS, &proto::ACHIEVEMENT_GROUPS)))
                                                    }
                                                }
                                                proto::CMD_CS_ACHIEVEMENT_CLAIM => {
                                                    let f = proto::parse_fields(env.body);
                                                    let ids = proto::repeated_u32(&f, 1);
                                                    let groups = proto::repeated_u32(&f, 2);
                                                    let mut ok_ids = Vec::new();
                                                    let mut ok_groups = Vec::new();
                                                    if let Some(ae) = ACH_ENGINE.get() {
                                                        let (a, g, rewards) = ach.claim_valid(ae, &ids, &groups);
                                                        ok_ids = a;
                                                        ok_groups = g;
                                                        if !rewards.is_empty() {
                                                            if let Some(pt) = crate::progression::tables() {
                                                                let list: Vec<(u32, u32)> = rewards
                                                                    .into_iter()
                                                                    .map(|(i, c)| (i, c.min(u64::from(u32::MAX)) as u32))
                                                                    .collect();
                                                                crate::progression::grant_items(
                                                                    &pt,
                                                                    &mut pstate,
                                                                    &mut items,
                                                                    &mut roster,
                                                                    &list,
                                                                    16,
                                                                    1,
                                                                    &mut extra,
                                                                );
                                                                let _ = pstate.save(&cfg.data_dir, &account);
                                                                let _ = crate::progression::save_roster_file(&cfg.data_dir, &account, &roster);
                                                                save_progress(
                                                                    &cfg.data_dir,
                                                                    &account,
                                                                    role_id,
                                                                    role_gender,
                                                                    &role_name,
                                                                    &second_role_name,
                                                                    role_named,
                                                                    current_map,
                                                                    &task_state,
                                                                    &items,
                                                                );
                                                            }
                                                        }
                                                        ach.save(&cfg.data_dir, &account);
                                                        if !ach.completed.iter().any(|id| !ach.claimed.contains(id)) {
                                                            extra.extend(crate::systems_extras::redpoint_notify_frames(2, &[2004], &[]));
                                                        }
                                                    }
                                                    info!("#{n} achievement claim: {} ids, {} groups accepted", ok_ids.len(), ok_groups.len());
                                                    Some((
                                                        proto::CMD_SC_ACHIEVEMENT_CLAIM,
                                                        proto::sc_achievement_claim_result(&ok_ids, &ok_groups),
                                                    ))
                                                }
                                                proto::CMD_CS_PROFILE_FULL | proto::CMD_CS_PROFILE_QUERY => {
                                                    let level = account_level(&task_state);
                                                    let profile = proto::profile_data(
                                                        level,
                                                        1,
                                                        &role_name,
                                                        7160,
                                                        proto::PROLOGUE_ACHIEVEMENTS.len() as u32,
                                                    );
                                                    info!("#{n} profile request, level={level}");
                                                    if env.cmd == proto::CMD_CS_PROFILE_FULL {
                                                        Some((
                                                            proto::CMD_SC_PROFILE_FULL,
                                                            proto::sc_profile_full(&profile),
                                                        ))
                                                    } else {
                                                        Some((
                                                            proto::CMD_SC_PROFILE_QUERY,
                                                            proto::sc_profile_query(&profile),
                                                        ))
                                                    }
                                                }
                                                proto::CMD_CS_LEVEL_REWARD_DATA => Some((
                                                    proto::CMD_SC_LEVEL_REWARD_DATA,
                                                    proto::sc_level_reward_data(
                                                        account_level(&task_state),
                                                        80,
                                                        &claimed_levels,
                                                    ),
                                                )),
                                                proto::CMD_CS_LEVEL_REWARD_CLAIM => {
                                                    let level = account_level(&task_state);
                                                    let mut claim: Vec<u32> = Vec::new();
                                                    for lv in 1..=level {
                                                        if !claimed_levels.contains(&lv) {
                                                            claim.push(lv);
                                                        }
                                                    }
                                                    claimed_levels.extend(claim.iter().copied());
                                                    pstate.claimed_levels = claimed_levels.clone();
                                                    if !claim.is_empty() {
                                                        let dyn_ids: Vec<u64> = claim.iter().map(|lv| u64::from(*lv)).collect();
                                                        extra.extend(crate::systems_extras::redpoint_notify_frames(
                                                            2,
                                                            &[],
                                                            &[(28001, dyn_ids)],
                                                        ));
                                                        info!("#{n} level reward claim, levels {claim:?}");
                                                        let mut bag: Vec<(u32, u32)> = Vec::new();
                                                        let mut award: Vec<(u32, u32)> = Vec::new();
                                                        let mut money_pushes: Vec<(u32, Vec<u8>)> = Vec::new();
                                                        for &lv in &claim {
                                                            // P_TeamLevelTable.level_reward_drop = 99011000 + level.
                                                            let drop_id = 99_011_000 + lv;
                                                            if let Some(drops) = DROPS.get() {
                                                                if let Some(list) = drops.get(&drop_id) {
                                                                    for &(item_id, cnt) in list {
                                                                        if item_id == 1 {
                                                                            pstate.add_money(1, u64::from(cnt));
                        wallet = pstate.wallet(1);
                                                                            money_pushes.push((
                                                                                proto::CMD_SC_MONEY_UPDATE,
                                                                                proto::sc_money_update(wallet, 1),
                                                                            ));
                                                                        } else if let Some(slot) = items.iter_mut().find(|(i, _)| *i == item_id) {
                                                                            slot.1 = slot.1.saturating_add(cnt);
                                                                            bag.push((item_id, slot.1));
                                                                        } else {
                                                                            items.push((item_id, cnt));
                                                                            bag.push((item_id, cnt));
                                                                        }
                                                                        award.push((item_id, cnt));
                                                    extra.extend(ach_item_frames(&mut ach, item_id, cnt));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        for (c, b) in money_pushes {
                                                            extra.push((c, b));
                                                        }
                                                        save_wallet(&cfg.data_dir, &account, wallet);
                                                        let _ = pstate.save(&cfg.data_dir, &account);
                                                        if !bag.is_empty() {
                                                            extra.push((
                                                                proto::CMD_SC_ITEM_BAG_CHANGE_NTF,
                                                                proto::sc_item_bag_change_ntf(112, &bag),
                                                            ));
                                                        }
                                                        if !award.is_empty() {
                                                            // reason 112 = the player level reward source
                                                            extra.push((
                                                                proto::CMD_SC_AWARD_SHOW_NTF,
                                                                proto::sc_award_show_ntf(&award, 1, 112),
                                                            ));
                                                        }
                                                    }
                                                    Some((
                                                        proto::CMD_SC_LEVEL_REWARD_CLAIM,
                                                        proto::sc_level_reward_claim(&claim),
                                                    ))
                                                }
                                                proto::CMD_CS_TASK_TRACK_REQ | proto::CMD_CS_TASK_CANCEL_TRACK_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mut task_id = 0u32;
                                                    let mut task_type = 0u32;
                                                    if let Some(b) = proto::field_bytes(&f, 1) {
                                                        let tf = proto::parse_fields(b);
                                                        task_id = proto::field_varint(&tf, 1).unwrap_or(0) as u32;
                                                        task_type = proto::field_varint(&tf, 2).unwrap_or(0) as u32;
                                                    }
                                                    let world_map_id = proto::field_varint(&f, 2).unwrap_or(proto::WORLD_MAP_ID);
                                                    if env.cmd == proto::CMD_CS_TASK_TRACK_REQ && task_id != 0 {
                                                        tracked = Some((task_id, task_type, world_map_id));
                                                        if !pstate.tracked_tasks.iter().any(|t| t.0 == task_id && t.1 == task_type) {
                                                            pstate.tracked_tasks.push((task_id, task_type, world_map_id));
                                                        }
                                                        let _ = pstate.save(&cfg.data_dir, &account);
                                                    } else if env.cmd == proto::CMD_CS_TASK_CANCEL_TRACK_REQ {
                                                        if task_id == 0 {
                                                            tracked = None;
                                                            pstate.tracked_tasks.clear();
                                                        } else {
                                                            pstate.tracked_tasks.retain(|t| t.0 != task_id);
                                                            tracked = None;
                                                        }
                                                        let _ = pstate.save(&cfg.data_dir, &account);
                                                    }
                                                    info!("#{n} task track cmd={} task={task_id}/{task_type} map={world_map_id}", env.cmd);
                                                    Some((env.cmd + 1, proto::sc_task_track_rsp(task_id, task_type, world_map_id)))
                                                }
                                                proto::CMD_CS_OUTSIDE_ATTRIB_QUERY => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mut ids: Vec<u64> = Vec::new();
                                                    for fl in &f {
                                                        match fl {
                                                            proto::Field::Bytes(1, bytes) => {
                                                                let mut i = 0;
                                                                while let Some(v) = proto::get_varint(bytes, &mut i) {
                                                                    ids.push(v);
                                                                }
                                                            }
                                                            proto::Field::Varint(1, v) => ids.push(*v),
                                                            _ => {}
                                                        }
                                                    }
                                                    if roster.is_empty() {
                                                        roster = load_roster(
                                                            &cfg.data_dir,
                                                            &account,
                                                            proto::main_character_id(role_gender),
                                                        );
                                                    }
                                                    // Empty 20800 returns all owned roster characters
                                                    // with real owned inst ids and profiles (never the
                                                    // active temp character); explicit ids resolve temp
                                                    // instances through their stored tmp id.
                                                    let body = tts::sc_outside_attrib_query_body(&pstate, &roster, &ids, &team);
                                                    info!("#{n} outside attrib query req={} ids={ids:?} active_tmp={}", ids.len(), pstate.temp_team.pushed_chars().len());
                                                    Some((proto::CMD_SC_OUTSIDE_ATTRIB_QUERY, body))
                                                }
                                                proto::CMD_CS_OUTSIDE_ATTRIB_DETAILS_QUERY_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let inst = proto::field_varint(&f, 1).unwrap_or(0);
                                                    // 20806 carries one inst_id; owned characters use the
                                                    // table-driven progression profile, team temp instances
                                                    // resolve through their stored tmp_character_id.
                                                    let tmp = pstate.temp_team.member_for_inst(inst).map(|m| m.tmp_char_id);
                                                    let details = if inst == 0 {
                                                        Vec::new()
                                                    } else if let Some(tid) = tmp {
                                                        crate::attributes::temp_detail_attributes(tid).unwrap_or_else(|| {
                                                            crate::attributes::detail_from_totals(&proto::base_attribute_rows())
                                                        })
                                                    } else if let Some(d) = crate::attributes::temp_detail_attributes(inst as u32) {
                                                        d
                                                    } else if let Some(tb) = crate::progression::tables() {
                                                        crate::progression::attrs_detail_for_inst(tb, &pstate, inst)
                                                    } else {
                                                        crate::attributes::detail_from_totals(&proto::base_attribute_rows())
                                                    };
                                                    let sources: usize = details.iter().map(|d| d.sources.len()).sum();
                                                    info!(
                                                        "#{n} outside attrib details req inst={inst} tmp={tmp:?} attrs={} sources={sources}",
                                                        details.len()
                                                    );
                                                    let body = proto::sc_outside_attrib_details_query_rsp(inst, &details);
                                                    Some((proto::CMD_SC_OUTSIDE_ATTRIB_DETAILS_QUERY_RSP, body))
                                                }
                                                proto::CMD_CS_TASK_LIST => {
                                                    let mut body = proto::sc_task_list();
                                                    if let Some(engine) = TASK_ENGINE.get().and_then(|o| o.as_ref()) {
                                                        if task_state.is_none() {
                                                            task_state = TaskState::start(&engine.tables, tasks::FIRST_TASK_ID);
                                                        }
                                                        if let Some(st) = task_state.as_ref() {
                                                            let mut rf: Vec<(u32, Vec<u8>)> = Vec::new();
                                                            if ensure_root_side_tasks(engine, Some(st), &mut pstate, &cfg.data_dir, &account, &mut rf) > 0 {
                                                                extra.extend(rf);
                                                            }
                                                            let pd = encode_player_task_data_with_side(st, &pstate, &engine.tables);
                                                            let mut b = Vec::new();
                                                            proto::put_bytes_field(&mut b, 4, &pd);
                                                            body = b;
                                                            info!("#{n} task list: task={} step={:?} finished={} side={}", st.task_id, st.step_id(&engine.tables), st.finished.len(), pstate.side_tasks.len());
                                                        }
                                                    }
                                                    task_list_sent = true;
                                                    Some((proto::CMD_SC_TASK_LIST, body))
                                                }
                                                proto::CMD_CS_DAILY_MISSION_QUERY => {
                                                    Some((proto::CMD_SC_DAILY_MISSION_QUERY, proto::sc_daily_mission_query()))
                                                }
                                                proto::CMD_CS_INIT_ROLE_GENDER_AND_NAME => {
                                                    let f = proto::parse_fields(env.body);
                                                    let gender = proto::field_varint(&f, 1).unwrap_or(0);
                                                    role_gender = gender;
                                                    let name = proto::field_bytes(&f, 2).unwrap_or(b"").to_vec();
                                                    let second_name = proto::field_bytes(&f, 3).unwrap_or(b"").to_vec();
                                                    role_name = name.clone();
                                                    second_role_name = second_name.clone();
                                                    role_named = true;
                                                    save_progress(&cfg.data_dir, &account, role_id, role_gender, &role_name, &second_role_name, role_named, current_map, &task_state, &items);
                                                    let cid = proto::main_character_id(gender);
                                                    let inst = proto::owned_inst_id(cid);
                                                    char_state.entry(inst).or_insert((1, 0));
                                                    // A fresh role starts with the default protagonist in the roster; once the
                                                    // player names the character, only the chosen detective belongs there.
                                                    roster = vec![cid];
                                                    save_roster(&cfg.data_dir, &account, &roster);
                                                    team = vec![(inst, cid)];
                                                    team_gems.clear();
                                                    save_team(&cfg.data_dir, &account, &team, team_slot, &team_gems);
                                                    extra.push((
                                                        proto::CMD_SC_CHARACTER_NEWCOMER,
                                                        proto::sc_character_newcomer(cid, inst, 1),
                                                    ));
                                                    // The creation gift belongs to the one-time naming
                                                    // flow, not to every later team edit.
                                                    if !pstate.recovered_creation_reward {
                                                        pstate.recovered_creation_reward = true;
                                                        let gift = [(22_210_001u32, 1u32), (22_210_012u32, 1u32)];
                                                        for &(iid, cnt) in &gift {
                                                            if let Some(slot) = items.iter_mut().find(|(i, _)| *i == iid) {
                                                                slot.1 = slot.1.saturating_add(cnt);
                                                            } else {
                                                                items.push((iid, cnt));
                                                            }
                                                        }
                                                        extra.push((
                                                            proto::CMD_SC_ITEM_BAG_CHANGE_NTF,
                                                            proto::sc_item_bag_change_ntf(119, &gift),
                                                        ));
                                                        extra.push((
                                                            proto::CMD_SC_AWARD_SHOW_NTF,
                                                            proto::sc_award_show_ntf(&gift, 1, 119),
                                                        ));
                                                        save_progress(&cfg.data_dir, &account, role_id, role_gender, &role_name, &second_role_name, role_named, current_map, &task_state, &items);
                                                        let _ = pstate.save(&cfg.data_dir, &account);
                                                    }
                                                    Some((
                                                        proto::CMD_SC_INIT_ROLE_GENDER_AND_NAME,
                                                        proto::sc_init_role_gender_and_name(gender, &name, &second_name),
                                                    ))
                                                }
                                                proto::CMD_CS_ITEM_BAG_GET_LIST => {
                                                    Some((proto::CMD_SC_ITEM_BAG_GET_LIST, proto::sc_item_bag_get_list(&items)))
                                                }
                                                proto::CMD_CS_TASK_TRACK_DATA_REQ => {
                                                    let mut list: Vec<(u32, u32, u64)> = pstate.tracked_tasks.clone();
                                                    if list.is_empty() {
                                                        if let Some(st) = task_state.as_ref() {
                                                            list.push((st.task_id, st.task_type, proto::WORLD_MAP_ID));
                                                        }
                                                    }
                                                    info!("#{n} task track data: {} tracked", list.len());
                                                    Some((proto::CMD_SC_TASK_TRACK_DATA_RSP, proto::sc_task_track_data_rsp(&list)))
                                                }
                                                proto::CMD_CS_HOUSE_INFO_REQ => {
                                                    Some((proto::CMD_SC_HOUSE_INFO_RSP, proto::sc_house_info_rsp()))
                                                }
                                                proto::CMD_CS_NPC_POS_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mut maps: Vec<u64> = Vec::new();
                                                    for x in &f {
                                                        match x {
                                                            proto::Field::Varint(1, v) => maps.push(*v),
                                                            proto::Field::Bytes(1, b) => {
                                                                let mut i = 0;
                                                                while let Some(v) = proto::get_varint(b, &mut i) {
                                                                    maps.push(v);
                                                                }
                                                            }
                                                            _ => {}
                                                        }
                                                    }
                                                    let mut list: Vec<(u64, [i32; 3], [i32; 3])> = Vec::new();
                                                    if let Some(all) = NPCS.get() {
                                                        for (id, map_id, pos, rot) in all {
                                                            if maps.is_empty() || maps.contains(map_id) {
                                                                list.push((*id, *pos, *rot));
                                                            }
                                                        }
                                                    }
                                                    info!("#{n} npc pos: maps={:?} -> {} npcs", maps, list.len());
                                                    Some((proto::CMD_SC_NPC_POS_RES, proto::sc_npc_pos_res(&list)))
                                                }
                                                proto::CMD_CS_NPC_POS_BY_ID_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let mut ids: Vec<u64> = Vec::new();
                                                    for x in &f {
                                                        match x {
                                                            proto::Field::Varint(1, v) => ids.push(*v),
                                                            proto::Field::Bytes(1, b) => {
                                                                let mut i = 0;
                                                                while let Some(v) = proto::get_varint(b, &mut i) {
                                                                    ids.push(v);
                                                                }
                                                            }
                                                            _ => {}
                                                        }
                                                    }
                                                    let mut list: Vec<(u64, [i32; 3], [i32; 3])> = Vec::new();
                                                    if let Some(all) = NPCS.get() {
                                                        for (id, _map_id, pos, rot) in all {
                                                            if ids.is_empty() || ids.contains(id) {
                                                                list.push((*id, *pos, *rot));
                                                            }
                                                        }
                                                    }
                                                    info!("#{n} npc pos by id: ids={:?} -> {} npcs", ids, list.len());
                                                    Some((proto::CMD_SC_NPC_POS_BY_ID_RES, proto::sc_npc_pos_res(&list)))
                                                }
                                                proto::CMD_CS_UNLOCK_DATA_GET => {
                                                    let mut conds: Vec<u32> = Vec::new();
                                                    let mut feats: Vec<(u32, bool)> = Vec::new();
                                                    if let (Some(tables), Some(engine)) = (
                                                        UNLOCK_TABLES.get().and_then(|o| o.as_ref()),
                                                        TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    ) {
                                                        let facts = build_unlock_facts(engine, &task_state, &pstate);
                                                        let (c, f) = crate::unlock::evaluate(tables, &facts);
                                                        let read = load_unlock_read(&cfg.data_dir, &account);
                                                        feats = f.into_iter().map(|id| (id, read.contains(&id))).collect();
                                                        conds = c;
                                                        known_conditions = conds.clone();
                                                        known_features = feats.iter().map(|(id, _)| *id).collect();
                                                        info!("#{n} unlock data: {} conditions, {} features ({} read)", conds.len(), feats.len(), read.len());
                                                    }
                                                    Some((proto::CMD_SC_UNLOCK_DATA_GET, proto::sc_unlock_data_get(&conds, &feats)))
                                                }
                                                proto::CMD_CS_UNLOCK_FEATURE_PLAY_ANIMATION_REQ => {
                                                    let f = proto::parse_fields(env.body);
                                                    let fid = proto::field_varint(&f, 1).unwrap_or(0) as u32;
                                                    if fid != 0 {
                                                        let mut read = load_unlock_read(&cfg.data_dir, &account);
                                                        if !read.contains(&fid) {
                                                            read.push(fid);
                                                            save_unlock_read(&cfg.data_dir, &account, &read);
                                                        }
                                                    }
                                                    Some((proto::CMD_SC_UNLOCK_FEATURE_PLAY_ANIMATION_RSP, Vec::new()))
                                                }
                                                _ => {
                                                    // Generic fallback: the response to a CS request is
                                                    // always cmd + 1 (see ProtoMsgId). Reply with an empty
                                                    // body so the client's init waiting list can complete.
                                                    Some((env.cmd + 1, Vec::new()))
                                                }
                                            } };
                                            // General post-command progression evaluation: any
                                            // state-changing authenticated command runs the same
                                            // main/side wait + finalize + affinity sweep. This MUST
                                            // run after the reply match so mutations made inside
                                            // command arms (e.g. 10855 newbie claim crossing the
                                            // Lv16 reputation gate) are visible. Read-only/no-op
                                            // commands keep the digest unchanged and emit nothing;
                                            // frames stay in post_reply so the G3 commit still
                                            // precedes every push in the same burst (official
                                            // 1797997335: 99988 FINISH then NEW 11004/11009).
                                            wallet = pstate.wallet(1);
                                            char_state = pstate
                                                .chars
                                                .iter()
                                                .filter_map(|(k, v)| k.parse::<u64>().ok().map(|inst| (inst, (v.level.max(1), v.exp))))
                                                .collect();
                                            {
                                                let (changed_now, pf) = progression_post_command_sweep(
                                                    TASK_ENGINE.get().and_then(|o| o.as_ref()),
                                                    prog_before,
                                                    &mut pstate,
                                                    &mut items,
                                                    &mut roster,
                                                    &mut wallet,
                                                    &mut char_state,
                                                    &mut ach,
                                                    &mut task_state,
                                                    &cfg.data_dir,
                                                    &account,
                                                    current_map as u64,
                                                    role_id,
                                                    role_gender,
                                                    &role_name,
                                                    &second_role_name,
                                                    role_named,
                                                    &mut pending_awards,
                                                    n,
                                                );
                                                if changed_now {
                                                    progression_changed = true;
                                                    progression_frames.extend(pf);
                                                }
                                            }
                                            if progression_changed {
                                                let ul = unlock_diff_frames(
                                                    &mut known_conditions,
                                                    &mut known_features,
                                                    &task_state,
                                                    &pstate,
                                                );
                                                post_reply.extend(ul);
                                            }
                                            if let Some(before) = rp_before {
                                                if env.cmd != 10740 && env.cmd != 10742 {
                                                    let after = crate::systems_extras::active_redpoints(
                                                        &pstate,
                                                        &cfg.data_dir,
                                                        &account,
                                                        task_state.as_ref(),
                                                    );
                                                    let rf = crate::systems_extras::redpoint_diff_frames(&before, &after);
                                                    if !rf.is_empty() {
                                                        info!("#{n} redpoint diff cmd={} -> {} frames", env.cmd, rf.len());
                                                        post_reply.extend(rf);
                                                    }
                                                }
                                            }
                                            // Task/progression notices follow the red-dot diff in the
                                            // same committed burst (official 1797997335 21154 order:
                                            // reply, 10744, 10302 progress/FINISH/NEW).
                                            post_reply.extend(progression_frames);
                                            // Deferred rewards from an earlier request (usually a
                                            // map enter) go out with this reply, once the client has
                                            // finished loading and can show the reward popup.
                                            if !pending_awards.is_empty() {
                                                info!("#{n} flushing {} deferred award frames", pending_awards.len());
                                                extra.append(&mut pending_awards);
                                            }
                                            // G3 database mode: commit all gameplay/helper state in one
                                            // transaction before any success frame is emitted. A commit
                                            // failure (stale/superseded/expired/inactive/schema/database)
                                            // sends no success frame and closes the connection.
                                            extra.extend(drain_pending_udp_world(&cfg.data_dir, &account));
                                            if let Err(e) = g3_commit_now!() {
                                                warn!(
                                                    "#{n} G3 gameplay commit rejected cmd={} reason={}",
                                                    env.cmd,
                                                    safe_reason(&e)
                                                );
                                                release_lease_now!();
                                                break 'conn;
                                            }
                                            // Pushes first: temp characters must exist on the client
                                            // before the team response references their inst ids.
                                            for (xcmd, xbody) in extra {
                                                let envbytes = proto::build_envelope(xcmd, &xbody);
                                                if let Some(f) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                    tx_seq += 1;
                                                    match socket.write_all(&f).await {
                                                        Ok(()) => info!("#{n} sent app cmd={xcmd} ({} bytes)", f.len()),
                                                        Err(e) => warn!("#{n} app push write failed: {e}"),
                                                    }
                                                }
                                            }
                                            if let Some((rcmd, rbody)) = reply {
                                                let envbytes = proto::build_envelope(rcmd, &rbody);
                                                if let Some(f) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                    tx_seq += 1;
                                                    match socket.write_all(&f).await {
                                                        Ok(()) => info!("#{n} sent app cmd={rcmd} ({} bytes)", f.len()),
                                                        Err(e) => warn!("#{n} app reply write failed: {e}"),
                                                    }
                                                }
                                            }
                                            // Frames the live server sends after its reply, in that order.
                                            for (pcmd, pbody) in post_reply {
                                                let envbytes = proto::build_envelope(pcmd, &pbody);
                                                if let Some(f) = handshake::seal_frame(&sk.s2c_tcp, MT_APP, tx_seq, &envbytes) {
                                                    tx_seq += 1;
                                                    match socket.write_all(&f).await {
                                                        Ok(()) => info!("#{n} sent app cmd={pcmd} ({} bytes)", f.len()),
                                                        Err(e) => warn!("#{n} app push write failed: {e}"),
                                                    }
                                                }
                                            }
                                        }
                                        None => warn!("#{n} app envelope parse failed"),
                                    }
                                }
                                None => warn!("#{n} app DECRYPT FAILED (len={})", frame.payload.len()),
                            }
                        }
                        other => {
                            info!("#{n} unhandled msgType={other}");
                        }
                    }
                }
    }
    if let (Some(db), Some(lease)) = (db.as_ref(), session_lease.take()) {
        match db.release(&lease).await {
            Ok(owned) => info!("#{n} database session lease release: owned={owned}"),
            Err(e) => warn!("#{n} database session lease release failed: reason={}", safe_reason(&e)),
        }
    }
    if let Some(acct) = mail_push_account.take() {
        unregister_mail_push(&acct, n as u32);
    }
    session_reg_remove(n as u32);
    info!("connection #{n} closed after {total} bytes");
}

fn rand_conn_id() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u64(SESSION.load(Ordering::SeqCst));
    let v = h.finish();
    // keep it in the same 56-bit range the live server uses
    (v & 0x00ff_ffff_ffff_ffff) | 0x0100_0000_0000_0000
}

/// Relay a client connection to `target`, recording both directions to disk.
async fn relay(
    inbound: tokio::net::TcpStream,
    peer: std::net::SocketAddr,
    target: String,
    log_dir: Arc<std::path::PathBuf>,
    n: u64,
) {
    let upstream = match tokio::net::TcpStream::connect(&target).await {
        Ok(s) => s,
        Err(e) => {
            warn!("#{n} relay connect {target} failed: {e}");
            return;
        }
    };
    info!("#{n} relaying {peer} <-> {target}");
    let (mut cr, mut cw) = inbound.into_split();
    let (mut sr, mut sw) = upstream.into_split();
    let c2s_path = log_dir.join(format!("relay-{}-{n}-c2s.bin", stamp()));
    let s2c_path = log_dir.join(format!("relay-{}-{n}-s2c.bin", stamp()));
    let mut c2s = File::create(&c2s_path).ok();
    let mut s2c = File::create(&s2c_path).ok();
    let up = tokio::spawn(async move {
        let mut buf = vec![0u8; 65536];
        loop {
            match cr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(k) => {
                    info!("#{n} c->s {k}: {}", hex(&buf[..k.min(512)]));
                    if let Some(f) = c2s.as_mut() {
                        let _ = f.write_all(&buf[..k]);
                        let _ = f.flush();
                    }
                    if sw.write_all(&buf[..k]).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = sw.shutdown().await;
    });
    let down = tokio::spawn(async move {
        let mut buf = vec![0u8; 65536];
        loop {
            match sr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(k) => {
                    info!("#{n} s->c {k}: {}", hex(&buf[..k.min(512)]));
                    if let Some(f) = s2c.as_mut() {
                        let _ = f.write_all(&buf[..k]);
                        let _ = f.flush();
                    }
                    if cw.write_all(&buf[..k]).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = cw.shutdown().await;
    });
    let _ = tokio::join!(up, down);
    info!("#{n} relay closed");
}

/// Log UDP datagrams arriving on the gate UDP port (format TBD).
async fn udp_log(cfg: Config, log_dir: Arc<std::path::PathBuf>) -> std::io::Result<()> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use tokio::net::UdpSocket;
    let sock = UdpSocket::bind((cfg.gate_host.as_str(), cfg.gate_port)).await?;
    info!("udp listening on {}:{}", cfg.gate_host, cfg.gate_port);
    let path = log_dir.join(format!("udp-{}.log", stamp()));
    let mut log = File::create(&path).ok();
    let mut buf = vec![0u8; 65536];
    loop {
        let (n, from) = sock.recv_from(&mut buf).await?;
        info!("udp from {from} {n}: {}", hex(&buf[..n.min(256)]));
        if let Some(f) = log.as_mut() {
            let _ = writeln!(f, "from {from} {n} {}", hex(&buf[..n]));
        }
        if n < 20 + 16 + 1 {
            continue;
        }
        let dg = &buf[..n];
        let mut conn_bytes = [0u8; 8];
        conn_bytes.copy_from_slice(&dg[0..8]);
        let conn_id = u64::from_be_bytes(conn_bytes);
        let counter = u64::from_le_bytes(dg[8..16].try_into().unwrap());
        let blob = &dg[20..];
        let mut nonce = [0u8; 12];
        nonce[0..8].copy_from_slice(&counter.to_le_bytes());
        let key = {
            let mut m = udp_sessions().lock().unwrap();
            match m.get_mut(&conn_id) {
                Some(s) => {
                    s.addr = Some(from);
                    s.rx_counter = Some(counter);
                    Some((s.k_c2s, s.k_s2c, s.tx_counter, s.account.clone()))
                }
                None => None,
            }
        };
        let (k_c2s, k_s2c, tx_counter, udp_account) = match key {
            Some(v) => v,
            None => {
                info!("udp unknown connid {conn_id}");
                continue;
            }
        };
        let cipher = match aes_gcm::Aes256Gcm::new_from_slice(&k_c2s) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let pt = match cipher.decrypt(
            aes_gcm::Nonce::from_slice(&nonce),
            Payload { msg: blob, aad: &dg[0..8] },
        ) {
            Ok(p) => p,
            Err(_) => {
                info!("udp decrypt failed connid={conn_id} counter={counter}");
                continue;
            }
        };
        info!("udp pt connid={conn_id} counter={counter} pt={}", hex(&pt));
        if pt.first() == Some(&1) && !udp_account.is_empty() {
            // Gameplay UDP packet: [1][protobuf CS_Udp_Msg_Pkg]
            // CS_Udp_Msg_Pkg.body (field 2) carries CS_LocationSync (20002):
            // map_id#2 is the current world/sub-region id, location#1 is a
            // Vector3Int (x#1,y#2,z#3). Official discovery unlocks the
            // sub-region on the first visit and persists it. Entering an
            // instance (212...) does not overwrite the host context.
            let outer = proto::parse_fields(&pt[1..]);
            if let Some(body) = proto::field_bytes(&outer, 2) {
                let lf = proto::parse_fields(body);
                let map_id = proto::field_varint(&lf, 2).unwrap_or(0);
                if map_id != 0 {
                    if let Some(loc_b) = proto::field_bytes(&lf, 1) {
                        let loc = proto::parse_fields(loc_b);
                        let x = proto::field_varint(&loc, 1).unwrap_or(0) as i32;
                        let y = proto::field_varint(&loc, 2).unwrap_or(0) as i32;
                        let z = proto::field_varint(&loc, 3).unwrap_or(0) as i32;
                        if crate::g3::process_db_mode() {
                            // The UDP task has no task-local G3 session. Defer
                            // location/discovery to the next authenticated TCP
                            // boundary commit instead of silently reading a
                            // default world doc or writing un-fenced cache/file
                            // state here.
                            if let Some(region) = region_for_subregion(map_id) {
                                record_pending_udp_world(
                                    &udp_account,
                                    map_id,
                                    [x, y, z],
                                    Some(region),
                                );
                            } else if map_id / 1_000_000_000 == 100
                                || map_id / 1_000_000_000 == 101
                                || map_id / 1_000_000_000 == 211
                            {
                                record_pending_udp_world(&udp_account, map_id, [x, y, z], None);
                            }
                        } else {
                            let mut ws = load_world_state(&cfg.data_dir, &udp_account);
                            let mut dirty = false;
                            if let Some(region) = region_for_subregion(map_id) {
                                if ws.active_instance_map == 0 {
                                    ws.host_map_id = map_id;
                                    ws.host_pos = [x, y, z];
                                    dirty = true;
                                }
                                if !ws.discovered_subregions.contains(&map_id) {
                                    ws.discovered_subregions.push(map_id);
                                    queue_subregion_frame(
                                        &udp_account,
                                        21204,
                                        proto::sc_unlock_sub_region_ntf(map_id),
                                    );
                                    queue_subregion_frame(
                                        &udp_account,
                                        21205,
                                        proto::sc_sub_region_update_ntf(region, map_id, 1),
                                    );
                                    info!(
                                        "udp location: new sub-region {map_id} (region {region}) for {udp_account} pos=({x},{y},{z})"
                                    );
                                }
                            } else if (map_id / 1_000_000_000 == 100
                                || map_id / 1_000_000_000 == 101
                                || map_id / 1_000_000_000 == 211)
                                && ws.active_instance_map == 0
                            {
                                ws.host_map_id = map_id;
                                ws.host_pos = [x, y, z];
                                dirty = true;
                            }
                            if dirty {
                                save_world_state(&cfg.data_dir, &udp_account, &ws);
                            }
                        }
                    }
                }
            }
        }
        if pt.len() >= 9 && pt[0] == 2 {
            // heartbeat: [u8 2][u64 BE sentMs][8 bytes]
            let sent = u64::from_be_bytes(pt[1..9].try_into().unwrap());
            let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            let mut variants: Vec<([u8; 32], Vec<u8>)> = Vec::new();
            // ack: [3][sentMs][nowMs] s2c key
            let mut v1 = vec![0u8; 17];
            v1[0] = 3;
            v1[1..9].copy_from_slice(&sent.to_be_bytes());
            v1[9..17].copy_from_slice(&now_ms.to_be_bytes());
            variants.push((k_s2c, v1));
            let mut idx = tx_counter;
            for (k, ack) in variants {
                let cipher = match aes_gcm::Aes256Gcm::new_from_slice(&k) {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                let mut txnonce = [0u8; 12];
                txnonce[0..8].copy_from_slice(&idx.to_le_bytes());
                let ct = match cipher.encrypt(
                    aes_gcm::Nonce::from_slice(&txnonce),
                    Payload { msg: &ack, aad: &dg[0..8] },
                ) {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                let mut out = Vec::with_capacity(20 + ct.len());
                out.extend_from_slice(&dg[0..8]);
                out.extend_from_slice(&idx.to_le_bytes());
                out.extend_from_slice(&[0u8; 4]);
                out.extend_from_slice(&ct);
                let _ = sock.send_to(&out, from).await;
                idx += 1;
            }
            if let Some(s) = udp_sessions().lock().unwrap().get_mut(&conn_id) {
                s.tx_counter = idx;
            }
            info!("udp sent ack variants connid={conn_id} counters={tx_counter}..{idx}");
        }
    }
}

/// Relay UDP datagrams between the client and the upstream gate's UDP port.
async fn udp_relay(cfg: Config, log_dir: Arc<std::path::PathBuf>) -> std::io::Result<()> {
    use tokio::net::UdpSocket;
    let target = match cfg.udp_forward.clone() {
        Some(t) => t,
        None => {
            let gf = cfg.gate_forward.clone().unwrap_or_default();
            let host = gf.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or(gf);
            format!("{host}:{}", cfg.udp_relay_port)
        }
    };
    let local = UdpSocket::bind((cfg.gate_host.as_str(), cfg.udp_relay_port)).await?;
    let upstream = UdpSocket::bind("0.0.0.0:0").await?;
    upstream.connect(&target).await?;
    info!("udp relay listening on {}:{} -> {}", cfg.gate_host, cfg.udp_relay_port, target);
    let mut client: Option<std::net::SocketAddr> = None;
    let mut buf_c2u = vec![0u8; 65536];
    let mut buf_u2c = vec![0u8; 65536];
    let path = log_dir.join(format!("udp-{}.log", stamp()));
    let mut log = File::create(&path).ok();
    loop {
        tokio::select! {
            r = local.recv_from(&mut buf_c2u) => {
                let (n, from) = r?;
                client = Some(from);
                info!("udp c->u {n}: {}", hex(&buf_c2u[..n.min(256)]));
                if let Some(f) = log.as_mut() {
                    let _ = writeln!(f, "c->u {n} {}", hex(&buf_c2u[..n]));
                }
                let _ = upstream.send(&buf_c2u[..n]).await;
            }
            r = upstream.recv(&mut buf_u2c) => {
                let n = r?;
                info!("udp u->c {n}: {}", hex(&buf_u2c[..n.min(256)]));
                if let Some(f) = log.as_mut() {
                    let _ = writeln!(f, "u->c {n} {}", hex(&buf_u2c[..n]));
                }
                if let Some(c) = client {
                    let _ = local.send_to(&buf_u2c[..n], c).await;
                }
            }
        }
    }
}
/// Reconcile side tasks as the successor closure of finished tasks, matching
/// the official 10301 snapshot (228 initial type-2 tasks are all `next`
/// successors of finished tasks; authored roots are never auto-activated).
/// Type-15 started tasks remain in `side_tasks`. Idempotent on reconnect.
fn ensure_root_side_tasks(
    engine: &tasks::TaskEngine,
    main: Option<&TaskState>,
    pstate: &mut crate::progression::State,
    data_dir: &std::path::Path,
    account: &str,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> usize {
    let Some(m) = main else { return 0 };
    // Official fresh-account capture (mitm-1797929621 at t=65819) starts the
    // two authored POI listeners 1001 and 9006 alongside task 10001. The
    // older successor-only closure never seeded them, so fresh and existing
    // accounts never received the authored side-quest graph. Ensure only
    // these two evidence-backed initial listeners; 9006 completion then
    // activates its 19 direct next successors through the normal closure.
    let mut initial_pois: Vec<u32> = Vec::new();
    for tid in [1001u32, 9006u32] {
        if pstate.side_tasks.contains_key(&tid.to_string())
            || pstate.accepted_tasks.contains(&tid)
            || pstate.completed_tasks.contains(&tid)
            || m.task_id == tid
            || m.finished.iter().any(|(t, _)| *t == tid)
        {
            continue;
        }
        let Some(def) = engine.tables.task(tid) else { continue };
        if def.task_type != 2 || def.active == 0 || def.steps.is_empty() {
            continue;
        }
        initial_pois.push(tid);
    }
    let mut finished_ids: Vec<u32> = pstate.completed_tasks.clone();
    for (t, _) in m.finished.iter() {
        if !finished_ids.contains(t) {
            finished_ids.push(*t);
        }
    }
    let mut successors: Vec<u32> = Vec::new();
    for fid in &finished_ids {
        let Some(def) = engine.tables.task(*fid) else { continue };
        for nid in &def.next {
            let Some(nd) = engine.tables.task(*nid) else { continue };
            if nd.task_type == 2
                && nd.active != 0
                && !nd.steps.is_empty()
                && nd.steps.iter().any(|s| {
                    s.parse::<u64>()
                        .map(|sid| engine.tables.step(sid).is_some())
                        .unwrap_or(false)
                })
            {
                successors.push(*nid);
            }
        }
    }
    successors.sort_unstable();
    successors.dedup();
    let mut started = 0usize;
    // Official initial snapshot has 22125 active (accept_conds empty, unlock
    // condition already met). Empty-condition offers are auto-started on
    // login; conditional offers still require the client's 10316 report.
    let mut auto_offers: Vec<(u32, u32)> = Vec::new();
    if let Some(tb) = crate::progression::tables() {
        for (tid, ttype, _unlock, done) in
            crate::progression::available_accept_tasks(tb, pstate, &finished_ids)
        {
            if !done.is_empty() || pstate.accepted_tasks.contains(&tid) {
                continue;
            }
            let empty_conds = tb
                .accept_defs()
                .into_iter()
                .find(|d| d.task_id == tid && d.task_type == ttype)
                .map(|d| d.accept_conds.is_empty())
                .unwrap_or(false);
            if empty_conds {
                auto_offers.push((tid, ttype));
            }
        }
    }
    for (tid, ttype) in auto_offers {
        if pstate.side_tasks.contains_key(&tid.to_string()) || pstate.accepted_tasks.contains(&tid) {
            continue;
        }
        let Some(ts) = TaskState::start(&engine.tables, tid) else { continue };
        pstate.accepted_tasks.push(tid);
        if !pstate.unlock_notified.contains(&tid) {
            pstate.unlock_notified.push(tid);
        }
        pstate.side_tasks.insert(
            tid.to_string(),
            crate::progression::SideTask {
                task_id: tid,
                task_type: ttype,
                step_idx: 0,
                progress: Vec::new(),
                finished: Vec::new(),
                subquest: false,
            },
        );
        let data = ts.encode_task_data(&engine.tables);
        frames.push((
            crate::tasks::CMD_SC_TASK_PROGRESS_NTF,
            crate::tasks::sc_task_progress_ntf(&data, crate::tasks::UPDATE_NEW),
        ));
        frames.push((
            10315,
            crate::progression_net::sc_task_accept_ntf_raw(4, &[], &[(tid, ttype)]),
        ));
        started += 1;
    }
    for tid in initial_pois.into_iter().chain(successors.into_iter()) {
        let key = tid.to_string();
        if pstate.side_tasks.contains_key(&key)
            || pstate.accepted_tasks.contains(&tid)
            || pstate.completed_tasks.contains(&tid)
            || m.task_id == tid
            || m.finished.iter().any(|(t, _)| *t == tid)
        {
            continue;
        }
        let Some(ts) = TaskState::start(&engine.tables, tid) else { continue };
        pstate
            .side_tasks
            .insert(key, crate::progression::SideTask::from_state(&ts));
        let td = ts.encode_task_data(&engine.tables);
        frames.push((
            tasks::CMD_SC_TASK_PROGRESS_NTF,
            tasks::sc_task_progress_ntf(&td, tasks::UPDATE_NEW),
        ));
        started += 1;
    }
    if started > 0 {
        if let Err(e) = pstate.save(data_dir, account) {
            warn!("successor side task save failed: {e}");
        }
        info!("activated {started} successor side tasks");
    }
    started
}

/// Start authored case `task_ids` after a case is published. The current main
/// task is driven by the shared finalizer; the other case tasks become
/// persistent side tasks and immediately evaluate satisfied server waits.
fn start_case_tasks(
    engine: &tasks::TaskEngine,
    case_id: u32,
    main: Option<&TaskState>,
    pstate: &mut crate::progression::State,
    data_dir: &std::path::Path,
    account: &str,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> usize {
    let mut ids: Vec<u32> = std::fs::read(data_dir.join("case_publish_tasks.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("cases").and_then(|c| c.get(case_id.to_string())).and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect::<Vec<u32>>()))
        .or_else(|| crate::cases::case_task_ids(case_id))
        .unwrap_or_default();
    if ids.is_empty() {
        return 0;
    }
    ids.sort_unstable();
    ids.dedup();
    let mut started = 0usize;
    for tid in ids {
        if main
            .map(|m| m.task_id == tid || m.finished.iter().any(|(t, _)| *t == tid))
            .unwrap_or(false)
        {
            continue;
        }
        let key = tid.to_string();
        if pstate.side_tasks.contains_key(&key)
            || pstate.accepted_tasks.contains(&tid)
            || pstate.completed_tasks.contains(&tid)
        {
            continue;
        }
        let Some(def) = engine.tables.task(tid) else { continue };
        if def.steps.is_empty() {
            continue;
        }
        let Some(ts) = TaskState::start(&engine.tables, tid) else { continue };
        pstate
            .side_tasks
            .insert(key, crate::progression::SideTask::from_state(&ts));
        let td = ts.encode_task_data(&engine.tables);
        frames.push((
            tasks::CMD_SC_TASK_PROGRESS_NTF,
            tasks::sc_task_progress_ntf(&td, tasks::UPDATE_NEW),
        ));
        started += 1;
    }
    if started > 0 {
        if let Err(e) = pstate.save(data_dir, account) {
            warn!("case task save failed: {e}");
        }
        info!("case {case_id} publish started {started} tasks");
    }
    started
}

/// Parse a successful 10712 publish reply: (case_id, newly_published).
fn case_publish_reply_info(req_body: &[u8], reply_body: &[u8]) -> Option<(u32, bool)> {
    let rq = proto::parse_fields(req_body);
    let case_id = proto::field_varint(&rq, 1).unwrap_or(0) as u32;
    if case_id == 0 {
        return None;
    }
    let rp = proto::parse_fields(reply_body);
    let result = proto::field_varint(&rp, 1).unwrap_or(0);
    let already = proto::field_varint(&rp, 3).unwrap_or(0) != 0;
    let phase = proto::field_varint(&rp, 4).unwrap_or(0);
    if result == 0 && phase != 0 {
        Some((case_id, !already))
    } else {
        None
    }
}

/// The player level the live service reports. A new account is level 1 during
/// the prologue and level 3 by the time the first chapter opens, and the live
/// server sends no level-up notification, so it is derived from story progress.
/// When a main quest finishes, the task table can list several active
/// successors (e.g. 11001 -> 11002, 41014, 91001, 91003, 99972, 111002). The
/// engine promotes one to the canonical main task; start the rest as persistent
/// side tasks so their objectives (Mind Palace investigation 91001) exist in
/// the 10016/10301 task snapshots and survive relog.
fn start_parallel_successors(
    engine: &tasks::TaskEngine,
    main: Option<&TaskState>,
    pstate: &mut crate::progression::State,
    finished_ids: &[u32],
    data_dir: &std::path::Path,
    account: &str,
    frames: &mut Vec<(u32, Vec<u8>)>,
) {
    let mut changed = false;
    for tid in finished_ids {
        let next = engine
            .tables
            .task(*tid)
            .map(|t| t.next.clone())
            .unwrap_or_default();
        for nid in next {
            if nid == 0 || main.map(|m| m.task_id) == Some(nid) {
                continue;
            }
            if pstate.side_tasks.contains_key(&nid.to_string())
                || pstate.completed_tasks.contains(&nid)
                || pstate.accepted_tasks.contains(&nid)
                || main
                    .map(|m| m.finished.iter().any(|(t, _)| *t == nid))
                    .unwrap_or(false)
            {
                continue;
            }
            let Some(def) = engine.tables.task(nid) else {
                continue;
            };
            if !matches!(def.task_type, tasks::QUEST_MAIN | 2) || def.steps.is_empty() {
                continue;
            }
            let Some(ts) = TaskState::start(&engine.tables, nid) else {
                continue;
            };
            pstate
                .side_tasks
                .insert(nid.to_string(), crate::progression::SideTask::from_state(&ts));
            let td = ts.encode_task_data(&engine.tables);
            frames.push((
                tasks::CMD_SC_TASK_PROGRESS_NTF,
                tasks::sc_task_progress_ntf(&td, tasks::UPDATE_NEW),
            ));
            info!("parallel successor task {nid} started from finished {tid}");
            changed = true;
        }
    }
    if changed {
        if let Err(e) = pstate.save(data_dir, account) {
            warn!("parallel successor save failed: {e}");
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct FinalizeDropEntry {
    item_id: u32,
    count: u32,
    before: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct FinalizeJournalEntry {
    task_id: u32,
    reward_drop: u32,
    drops: Vec<FinalizeDropEntry>,
    successors: Vec<u32>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct FinalizeJournal {
    version: u32,
    entries: Vec<FinalizeJournalEntry>,
}

fn finalize_journal_path(data_dir: &Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let safe = if safe.is_empty() { "account".to_string() } else { safe };
    data_dir.join(format!("txn_{safe}_finalize.json"))
}

fn write_finalize_journal(path: &Path, journal: &FinalizeJournal) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(journal)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, path)
}

/// Shared once-per-task completion effects. Every legitimate completion path
/// (client action, map enter/exit, clock slip, side/subquest finish, login
/// journal recovery) must call this instead of duplicating reward/successor
/// handling. Idempotency is keyed in `pstate.task_finish_claimed`; the journal
/// is written before payload mutations and removed only after payload + ledger
/// are persisted, so an interrupted transaction can be reconciled on login.
fn finalize_finished_tasks(
    engine: &tasks::TaskEngine,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    ach: &mut crate::achievements::State,
    task_state: Option<&TaskState>,
    finished_ids: &[u32],
    data_dir: &Path,
    account: &str,
    frames: &mut Vec<(u32, Vec<u8>)>,
    pending_awards: &mut Vec<(u32, Vec<u8>)>,
    n: u64,
) -> usize {
    let pending: Vec<u32> = finished_ids
        .iter()
        .copied()
        .filter(|t| !pstate.task_finish_claimed.contains(t))
        .collect();
    if pending.is_empty() {
        return 0;
    }
    let journal_path = finalize_journal_path(data_dir, account);
    let mut entries = Vec::new();
    for tid in &pending {
        let task_type = engine.tables.task(*tid).map(|d| d.task_type).unwrap_or(0);
        let reward = engine.tables.task(*tid).map(|d| d.reward).unwrap_or(0);
        let mut drops = Vec::new();
        if reward != 0 {
            if let Some(list) = DROPS.get().and_then(|m| m.get(&reward)) {
                // Apply reward policy to the authored drop list before the
                // journal is written so crash recovery grants the effective
                // (post-policy) counts exactly once and never re-scales them.
                let category = task_type_category(task_type);
                let applied = crate::reward_policy::apply_reward_policy(
                    data_dir,
                    tinsley_policy::SOURCE_QUEST_COMPLETION,
                    category,
                    list,
                );
                if applied.policy_version > 0 {
                    tracing::debug!(
                        "task completion reward {tid} ({account}) policy v{} source={} category={}",
                        applied.policy_version,
                        tinsley_policy::SOURCE_QUEST_COMPLETION,
                        category
                    );
                }
                for (iid, cnt) in &applied.rewards {
                    let before = crate::progression::tables()
                        .map(|tb| {
                            if matches!(tb.item_use_type(*iid), 6 | 7 | 9 | 10 | 13) {
                                0
                            } else {
                                crate::progression::bag_count(items, *iid)
                            }
                        })
                        .unwrap_or(0);
                    drops.push(FinalizeDropEntry {
                        item_id: *iid,
                        count: *cnt,
                        before,
                    });
                }
            }
        }
        let successors = engine
            .tables
            .task(*tid)
            .map(|d| d.next.clone())
            .unwrap_or_default();
        entries.push(FinalizeJournalEntry {
            task_id: *tid,
            reward_drop: reward,
            drops,
            successors,
        });
    }
    let journal = FinalizeJournal { version: 1, entries };
    let db_mode = crate::g3::db_mode_active();
    if !db_mode {
        if let Err(e) = write_finalize_journal(&journal_path, &journal) {
            // Fail closed: without a durable journal the crash-safe recovery
            // contract cannot be honoured, so do not grant/finalize anything.
            warn!("#{n} finalize journal write failed (declining finalization): {e}");
            return 0;
        }
    }
    let mut finalized = 0usize;
    for entry in &journal.entries {
        let tid = entry.task_id;
        if pstate.task_finish_claimed.contains(&tid) {
            continue;
        }
        if let Some(ae) = ACH_ENGINE.get() {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let mut done: Vec<u32> = Vec::new();
            let key = tid.to_string();
            done.extend(ach.on_event(ae, 4, Some(&key), 1));
            done.extend(ach.on_event(ae, 44, Some(&key), 1));
            for aid in done {
                if !ach.claimed.contains(&aid) {
                    pending_awards.push((
                        proto::CMD_SC_ACHIEVEMENT_COMPLETE,
                        proto::sc_achievement_complete(aid, 1, now_ms),
                    ));
                }
            }
            ach.save(data_dir, account);
        }
        if !entry.drops.is_empty() {
            if let Some(tb) = crate::progression::tables() {
                let list: Vec<(u32, u32)> = entry
                    .drops
                    .iter()
                    .map(|d| (d.item_id, d.count))
                    .collect();
                let mut gf = Vec::new();
                crate::progression::grant_items(
                    tb,
                    pstate,
                    items,
                    roster,
                    &list,
                    9,
                    2,
                    &mut gf,
                );
                pending_awards.extend(gf);
            }
        }
        pstate.task_finish_claimed.push(tid);
        prune_tracked_finished(pstate, tid);
        start_parallel_successors(
            engine,
            task_state,
            pstate,
            &[tid],
            data_dir,
            account,
            frames,
        );
        finalized += 1;
        info!(
            "#{n} finalized task {tid}: reward_drop={} drops={} successors={:?}",
            entry.reward_drop,
            entry.drops.len(),
            entry.successors
        );
    }
    if finalized > 0 {
        let bag_ok = match crate::progression::save_bag(data_dir, account, items) {
            Ok(()) => true,
            Err(e) => {
                warn!("#{n} finalize bag save failed: {e}");
                false
            }
        };
        let roster_ok = match crate::progression::save_roster_file(data_dir, account, roster) {
            Ok(()) => true,
            Err(e) => {
                warn!("#{n} finalize roster save failed: {e}");
                false
            }
        };
        let state_ok = match pstate.save(data_dir, account) {
            Ok(()) => true,
            Err(e) => {
                warn!("#{n} finalize progression save failed: {e}");
                false
            }
        };
        if bag_ok && roster_ok && state_ok {
            if !db_mode {
                if let Err(e) = fs::remove_file(&journal_path) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        warn!("#{n} finalize journal cleanup failed: {e}");
                    }
                }
            }
        } else {
            warn!("#{n} finalize journal retained for recovery: bag_ok={bag_ok} roster_ok={roster_ok} state_ok={state_ok}");
        }
    }
    finalized
}

/// Reconcile a task-finalization journal left behind by a crash or restart.
/// Stackable bag drops are compared against the pre-grant count so a retry
/// grants only the missing delta (never a full duplicate); unique storage uses
/// the same presence checks as legacy reward recovery.
fn recover_finalize_journal(
    engine: &tasks::TaskEngine,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    task_state: Option<&TaskState>,
    data_dir: &Path,
    account: &str,
    frames: &mut Vec<(u32, Vec<u8>)>,
    pending_awards: &mut Vec<(u32, Vec<u8>)>,
    n: u64,
) -> usize {
    if crate::g3::db_mode_active() {
        // Database mode commits gameplay atomically at the command boundary;
        // file-backed finalize journals are neither read nor written.
        return 0;
    }
    let path = finalize_journal_path(data_dir, account);
    let Ok(raw) = fs::read_to_string(&path) else {
        return 0;
    };
    let Ok(journal) = serde_json::from_str::<FinalizeJournal>(&raw) else {
        warn!("#{n} finalize journal unreadable for '{account}'");
        return 0;
    };
    let mut recovered = 0usize;
    for entry in &journal.entries {
        let tid = entry.task_id;
        // A claimed entry may still have unpaid payloads from the crash
        // window between ledger and bag/roster saves; reconcile its drops,
        // but never duplicate successors/claims.
        let already_claimed = pstate.task_finish_claimed.contains(&tid);
        let mut grant_list: Vec<(u32, u32)> = Vec::new();
        if let Some(tb) = crate::progression::tables() {
            for d in &entry.drops {
                let ut = tb.item_use_type(d.item_id);
                if matches!(ut, 6 | 7 | 9 | 10 | 13) {
                    if !task_reward_present(tb, pstate, items, roster, d.item_id) {
                        grant_list.push((d.item_id, d.count));
                    }
                } else {
                    let cur = crate::progression::bag_count(items, d.item_id);
                    let target = d.before.saturating_add(d.count);
                    if cur < target {
                        grant_list.push((d.item_id, target - cur));
                    }
                }
            }
            if !grant_list.is_empty() {
                let mut gf = Vec::new();
                crate::progression::grant_items(
                    tb,
                    pstate,
                    items,
                    roster,
                    &grant_list,
                    9,
                    2,
                    &mut gf,
                );
                pending_awards.extend(gf);
            }
        }
        if !already_claimed {
            pstate.task_finish_claimed.push(tid);
            start_parallel_successors(engine, task_state, pstate, &[tid], data_dir, account, frames);
        }
        recovered += 1;
        info!(
            "#{n} finalize journal recovered task {tid} (granted {} entr{}, already_claimed={already_claimed})",
            grant_list.len(),
            if grant_list.len() == 1 { "y" } else { "ies" }
        );
    }
    let bag_ok = crate::progression::save_bag(data_dir, account, items).is_ok();
    let roster_ok = crate::progression::save_roster_file(data_dir, account, roster).is_ok();
    let state_ok = match pstate.save(data_dir, account) {
        Ok(()) => true,
        Err(e) => {
            warn!("#{n} finalize journal progression save failed: {e}");
            false
        }
    };
    if bag_ok && roster_ok && state_ok {
        let _ = fs::remove_file(&path);
    } else {
        warn!("#{n} finalize recovery retained journal: bag_ok={bag_ok} roster_ok={roster_ok} state_ok={state_ok}");
    }
    recovered
}

fn server_action_type_supported(t: u32) -> bool {
    if matches!(t, 7 | 8 | 17 | 34 | 35 | 36) {
        return crate::cases::catalog().is_some();
    }
    matches!(t, 0 | 1 | 4 | 15 | 20 | 26 | 28 | 44 | 46)
        || (t == 18 && crate::cases::catalog().is_some())
        || matches!(t, 2 | 3 | 6 | 31 | 41 | 42 | 50 | 52 | 53 | 54)
}

fn parse_hash_u32s(s: &str) -> Vec<u32> {
    s.split(|c| c == '#' || c == '|' || c == ',')
        .filter_map(|p| p.trim().parse::<u32>().ok())
        .collect()
}

/// Evaluate server-target case/clue/stage effects. Err means the authored
/// prerequisite is not satisfied (or evidence is unrecovered), and the caller
/// keeps the task action pending at the barrier instead of passing it.
fn npc_map_id(data_dir: &Path, npc_id: u32) -> Option<u64> {
    use std::sync::{Mutex, OnceLock};
    static MAPS: OnceLock<Mutex<std::collections::HashMap<std::path::PathBuf, std::collections::HashMap<u32, u64>>>> =
        OnceLock::new();
    let cache = MAPS.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let key = data_dir.to_path_buf();
    if let Ok(guard) = cache.lock() {
        if let Some(map) = guard.get(&key) {
            return map.get(&npc_id).copied();
        }
    }
    let mut out = std::collections::HashMap::new();
    if let Ok(raw) = std::fs::read_to_string(data_dir.join("npcs.json")) {
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(list) = doc.get("npcs").and_then(|v| v.as_array()) {
                for row in list {
                    if let (Some(id), Some(mid)) = (
                        row.get("id").and_then(|v| v.as_u64()),
                        row.get("map_id").and_then(|v| v.as_u64()),
                    ) {
                        out.insert(id as u32, mid);
                    }
                }
            }
        }
    }
    let answer = out.get(&npc_id).copied();
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, out);
    }
    answer
}

fn server_wait_satisfied(
    pstate: &crate::progression::State,
    items: &[(u32, u32)],
    roster: &[u32],
    def: &tasks::ActionDef,
    map_id: u64,
    task_id: u32,
    action_id: u64,
    data_dir: &Path,
    account: &str,
) -> bool {
    match def.server_target_type {
        3 => {
            let Ok(iid) = def.server_param1.trim().parse::<u32>() else { return false };
            let Some(tb) = crate::progression::tables() else { return false };
            task_reward_present(tb, pstate, items, roster, iid)
        }
        6 => {
            let Ok(need) = def.server_param1.trim().parse::<u32>() else { return false };
            pstate.team_level >= need
        }
        18 => {
            let Ok(stage) = def.server_param1.trim().parse::<u32>() else { return false };
            crate::cases::catalog()
                .and_then(|cat| crate::cases::stage_wait_by_id(&pstate.case, cat, stage).ok())
                .unwrap_or(false)
        }
        31 => {
            let want_map = def.server_param1.trim().parse::<u64>().unwrap_or(0);
            let npc = def.server_param2.trim().parse::<u32>().unwrap_or(0);
            if want_map != 0 && want_map != map_id {
                return false;
            }
            if npc != 0 {
                if npc_map_id(data_dir, npc) == Some(map_id) { return true; }
                // Instance-local authored NPC placement: steps such as 11004072
                // place a city NPC inside map zone 213 while the global NPC table
                // lists only the city instance. The action's authored map_id is
                // authoritative when the player is in that zone instance.
                let amap = def.map_id as u64;
                return amap != 0 && map_id / 1_000_000_000 == amap;
            }
            want_map != 0 && want_map == map_id
        }
        46 => {
            // Authored return/map-open wait: complete on the step-entry/map-entry
            // sweep when the player is already on the authored target map.
            let target = def.server_param1.trim().parse::<u64>().unwrap_or(0);
            target != 0 && target == map_id
        }
        41 => {
            let letter = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            let opt = def.server_param2.trim().parse::<u32>().unwrap_or(0);
            // Authored p2=0 row 11100100101 (letter 31150009) resolves only
            // through the letter's ReplyTemp when that template authors exactly
            // one option id (46001). Unknown or multi-option templates stay
            // pending; p2=0 is never "any reply".
            let single = if opt == 0 {
                crate::story_letters::single_reply_option(letter)
            } else {
                None
            };
            crate::story_letters::type41_wait_satisfied(&pstate.letters_replied, letter, opt, single)
        }
        50 => {
            // Letter read wait: state READ or later. letters_read also records
            // replies (letter_reply appends to it), so REPLIED counts as >= READ.
            let letter = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            letter != 0 && pstate.letters_read.contains(&letter)
        }
        42 => {
            let recipient = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            let store = crate::affinity_quest::load(data_dir, account);
            recipient != 0 && crate::affinity_quest::type42_satisfied(&store, task_id, recipient)
        }
        53 => {
            let store = crate::affinity_quest::load(data_dir, account);
            crate::affinity_quest::type53_satisfied(&store, action_id)
        }
        52 => {
            let shop = def.server_param1.trim().to_string();
            pstate.shop_purchases.get(&shop).copied().unwrap_or(0) > 0
        }
        54 => {
            // Official publish capture 1798202407 (7010700200): p1 task id,
            // p2=1, p3=1 waits for that ReferencedTask to finish; newly
            // published 70107 arrives with this action pre-progressed once
            // 70100 FINISH is in completed_tasks. p3=0 rows remain a pending
            // evidence barrier until an official capture clears them.
            let want = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            let state = def.server_param2.trim().parse::<u32>().unwrap_or(0);
            let flag = def.server_param3.trim().parse::<u32>().unwrap_or(0);
            want != 0 && state == 1 && flag == 1 && pstate.completed_tasks.contains(&want)
        }
        20 => {
            // Referenced completed task wait: when the referenced task was
            // already finished before the main task reached this step, the
            // wait still completes on step entry (60001 -> side task 9034).
            let want = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            want != 0 && pstate.completed_tasks.contains(&want)
        }
        36 => {
            let case_id = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            let stage_id = def.server_param2.trim().parse::<u32>().unwrap_or(0);
            case_id != 0
                && stage_id != 0
                && crate::cases::catalog()
                    .and_then(|cat| crate::cases::stage_wait_satisfied(&pstate.case, cat, case_id, stage_id).ok())
                    .unwrap_or(false)
        }
        2 => {
            let cost = crate::item_spend::parse_cost(&def.server_param1);
            crate::item_spend::owns_all(items, &cost)
        }
        _ => false,
    }
}

/// Complete pending server-wait actions on the current step from persisted
/// state. Used for ownership waits (3), team-level gates (6), stage waits (18),
/// map/NPC arrival (31), letter replies (41) and shop purchase waits (52).
fn map_region(map: u64) -> u64 {
    map / 1_000_000_000
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Clock wait evaluation treats a large backwards jump (e.g. 1045 -> 1020
/// unlock correction) as a correction, not a forward midnight wrap, so it
/// cannot falsely satisfy pending waits. Forward spans of 12 hours or less
/// (including midnight crossing) are evaluated.
fn clock_advance_allowed(prev: u32, new: u32) -> bool {
    let prev = prev % 1440;
    let new = new % 1440;
    prev == new || ((new + 1440 - prev) % 1440) <= 720
}

/// Prepare authored type-53 affinity gift quotas when their step becomes
/// active and mark their progress once prepared. Replaying the step or
/// reconnecting never creates another quota (persisted by action id).
fn prepare_affinity_step(
    data_dir: &Path,
    account: &str,
    engine: &tasks::TaskEngine,
    st: &mut tasks::TaskState,
    current_map: u64,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> bool {
    let mut acts: Vec<(u64, u32, u32, u32, u64)> = Vec::new();
    for aid in st.actions(&engine.tables) {
        let Some(def) = engine.tables.action(aid) else { continue };
        if def.server_target_type != 53 {
            continue;
        }
        let recipient = def.server_param1.trim().parse::<u32>().unwrap_or(0);
        let count = def.server_param2.trim().parse::<u32>().unwrap_or(1).max(1);
        acts.push((aid, 53, recipient, count, u64::from(def.map_id)));
    }
    if acts.is_empty() {
        return false;
    }
    let mut store = crate::affinity_quest::load(data_dir, account);
    let before = store.quotas.len();
    let prepared = crate::affinity_quest::prepare_step_at(
        &mut store,
        st.task_id,
        st.step_idx as u32,
        map_region(current_map),
        &acts,
    );
    let _ = crate::affinity_quest::save(data_dir, account, &store);
    let mut changed = prepared.len() != 0 || store.quotas.len() != before;
    for aid in prepared {
        if st.progress.get(&aid).copied().unwrap_or(0) < 1 {
            let out = engine.on_action_update(st, aid, st.task_type, 1);
            if !out.is_empty() {
                frames.extend(out);
                changed = true;
            }
        }
    }
    changed
}

/// Deliver authored Event=3 story letters for every active task and side task
/// exactly once per account.
fn deliver_story_letters_active(
    data_dir: &Path,
    account: &str,
    main_task: Option<u32>,
    pstate: &crate::progression::State,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> bool {
    let mut ids: Vec<u32> = Vec::new();
    if let Some(tid) = main_task {
        ids.push(tid);
    }
    for k in pstate.side_tasks.keys() {
        if let Ok(id) = k.parse::<u32>() {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    let mut changed = false;
    for tid in ids {
        let delivered = crate::story_letters::deliver_for_task(data_dir, account, tid, frames);
        if !delivered.is_empty() {
            changed = true;
        }
    }
    changed
}

/// Client-initiated letter/gift waits (`41` reply, `42` affinity gift,
/// `50` read): the captured server baseline answers these in the same burst as
/// the triggering letter/gift command with a `10304` action echo plus `10302`
/// progress, so `progress_server_waits` must use `on_action_update(_side)`.
/// All other wait types (ownership, reputation gate, map arrival, shop,
/// references, ...) are passive and emit `10302` only via
/// `on_server_wait(_side)`.
fn server_wait_echoes_action_update(server_target_type: u32) -> bool {
    matches!(server_target_type, 41 | 42 | 50)
}

fn progress_server_waits(
    engine: &tasks::TaskEngine,
    st: &mut tasks::TaskState,
    pstate: &crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &[u32],
    map_id: u64,
    data_dir: &Path,
    account: &str,
    frames: &mut Vec<(u32, Vec<u8>)>,
    include_type36: bool,
    side_task: bool,
) -> bool {
    let mut changed = false;
    for _ in 0..8 {
        let acts = st.actions(&engine.tables);
        let mut did = false;
        for aid in acts {
            let Some(def) = engine.tables.action(aid) else { continue };
            if !matches!(def.server_target_type, 3 | 6 | 18 | 20 | 31 | 41 | 42 | 46 | 50 | 52 | 53 | 54)
                && !(include_type36 && def.server_target_type == 36)
            {
                continue;
            }
            if st.progress.get(&aid).copied().unwrap_or(0) >= 1 {
                continue;
            }
            if !server_wait_satisfied(
                pstate,
                items,
                roster,
                def,
                map_id,
                st.task_id,
                aid,
                data_dir,
                account,
            ) {
                continue;
            }
            let out = if server_wait_echoes_action_update(def.server_target_type) {
                // Client-initiated letter/gift waits keep the baseline 10304
                // echo + 10302 progress in the same burst as the triggering
                // command. Side cursors use the `_side` variant so throwaway
                // side states never start main successors.
                if side_task {
                    engine.on_action_update_side(st, aid, st.task_type, 1)
                } else {
                    engine.on_action_update(st, aid, st.task_type, 1)
                }
            } else if side_task {
                engine.on_server_wait_side(st, aid)
            } else {
                engine.on_server_wait(st, aid)
            };
            if !out.is_empty() {
                frames.extend(out);
                changed = true;
                did = true;
                break;
            }
        }
        if !did {
            break;
        }
    }
    changed
}

fn server_authoritative_action(t: u32) -> bool {
    matches!(t, 3 | 6 | 18 | 20 | 26 | 31 | 41 | 42 | 50 | 52 | 53 | 54)
}

/// Authorize a client 10303 report for a server-authoritative action before
/// any task state mutation. Satisfied waits may be acknowledged normally;
/// unsatisfied reports are rejected with 1202 and never complete the action.
fn action_authorized(
    pstate: &crate::progression::State,
    items: &[(u32, u32)],
    roster: &[u32],
    def: &tasks::ActionDef,
    map_id: u64,
    task_id: u32,
    action_id: u64,
    data_dir: &Path,
    account: &str,
) -> bool {
    match def.server_target_type {
        20 => {
            let want = def.server_param1.trim().parse::<u32>().unwrap_or(0);
            want != 0 && pstate.completed_tasks.contains(&want)
        }
        26 => {
            let target = def.server_param1.trim().parse::<u32>().unwrap_or(u32::MAX) % 1440;
            target != 0 && pstate.world_time % 1440 == target
        }
        _ => server_wait_satisfied(
            pstate,
            items,
            roster,
            def,
            map_id,
            task_id,
            action_id,
            data_dir,
            account,
        ),
    }
}

/// Evaluate main-task server waits and run the shared finalizer for every
/// newly finished task, so rewards, successors and achievements are never
/// omitted when a server wait (not a client action) completes a task.
fn progress_main_with_finalize(
    engine: &tasks::TaskEngine,
    st: &mut tasks::TaskState,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    ach: &mut crate::achievements::State,
    data_dir: &Path,
    account: &str,
    map_id: u64,
    frames: &mut Vec<(u32, Vec<u8>)>,
    pending_awards: &mut Vec<(u32, Vec<u8>)>,
    n: u64,
) -> bool {
    let prev_fin = st.finished.len();
    let mut changed = progress_server_waits(
        engine,
        st,
        pstate,
        items,
        roster,
        map_id,
        data_dir,
        account,
        frames,
        false,
        false,
    );
    if st.finished.len() > prev_fin {
        let finished_now: Vec<u32> = st.finished[prev_fin..].iter().map(|(t, _)| *t).collect();
        let mut ff: Vec<(u32, Vec<u8>)> = Vec::new();
        finalize_finished_tasks(
            engine,
            pstate,
            items,
            roster,
            ach,
            Some(&*st),
            &finished_now,
            data_dir,
            account,
            &mut ff,
            pending_awards,
            n,
        );
        if !ff.is_empty() {
            frames.extend(ff);
        }
        changed = true;
    }
    changed
}

/// Evaluate server waits for every persisted side task (e.g. 99988 started as
/// a parallel successor of 11003) and finalize completed ones identically to
/// main tasks. `main_task` is only used to avoid duplicating the active main
/// successor when finalizing.
fn progress_side_waits(
    engine: &tasks::TaskEngine,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    ach: &mut crate::achievements::State,
    main_task: Option<&TaskState>,
    data_dir: &Path,
    account: &str,
    map_id: u64,
    frames: &mut Vec<(u32, Vec<u8>)>,
    pending_awards: &mut Vec<(u32, Vec<u8>)>,
    n: u64,
) -> bool {
    // Fixed-point task lifecycle sweep: completing one side task may satisfy a
    // wait in another side task (nested/chained dependencies). Repeat until no
    // active side task changes, bounded to terminate safely on cycles.
    let mut any = false;
    let max_passes = pstate.side_tasks.len().saturating_add(2).max(2);
    for _pass in 0..max_passes {
        let keys: Vec<String> = pstate.side_tasks.keys().cloned().collect();
        let mut pass_changed = false;
        for key in keys {
            let Some(saved) = pstate.side_tasks.get(&key).cloned() else { continue };
            let mut ts = saved.to_state();
            let prev_fin = ts.finished.len();
            let mut wf: Vec<(u32, Vec<u8>)> = Vec::new();
            if !progress_server_waits(
                engine,
                &mut ts,
                pstate,
                items,
                roster,
                map_id,
                data_dir,
                account,
                &mut wf,
                true,
                true,
            ) {
                continue;
            }
            any = true;
            pass_changed = true;
            frames.extend(wf);
            let Ok(tid) = key.parse::<u32>() else { continue };
            if ts.finished.len() > prev_fin && ts.finished.iter().any(|(t, _)| *t == tid) {
                pstate.side_tasks.remove(&key);
                pstate.accepted_tasks.retain(|x| *x != tid);
                if !pstate.completed_tasks.contains(&tid) {
                    pstate.completed_tasks.push(tid);
                }
                finalize_finished_tasks(
                    engine,
                    pstate,
                    items,
                    roster,
                    ach,
                    main_task,
                    &[tid],
                    data_dir,
                    account,
                    frames,
                    pending_awards,
                    n,
                );
            } else {
                let mut next_saved = crate::progression::SideTask::from_state(&ts);
                next_saved.subquest = saved.subquest;
                pstate.side_tasks.insert(key, next_saved);
                let _ = pstate.save(data_dir, account);
            }
        }
        if !pass_changed { break; }
    }
    any
}

/// Single post-command progression sweep. Call AFTER the command handler has
/// produced its reply so every authenticated state-changing command (including
/// match-arm handlers such as 10855 newbie claims) is evaluated from the same
/// before/after digest. Read-only/no-op commands return (false, []) without
/// touching persistence. Emits frames to the caller's post_reply queue so the
/// commit-before-notification contract is preserved.
#[allow(clippy::too_many_arguments)]
fn progression_post_command_sweep(
    engine: Option<&tasks::TaskEngine>,
    prog_before: Option<u64>,
    pstate: &mut crate::progression::State,
    items: &mut Vec<(u32, u32)>,
    roster: &mut Vec<u32>,
    wallet: &mut u64,
    char_state: &mut HashMap<u64, (u32, u32)>,
    ach: &mut crate::achievements::State,
    task_state: &mut Option<TaskState>,
    data_dir: &Path,
    account: &str,
    map_id: u64,
    role_id: u64,
    role_gender: u64,
    role_name: &[u8],
    second_role_name: &[u8],
    role_named: bool,
    pending_awards: &mut Vec<(u32, Vec<u8>)>,
    n: u64,
) -> (bool, Vec<(u32, Vec<u8>)>) {
    let Some(before) = prog_before else {
        return (false, Vec::new());
    };
    let after = progression_change_digest(
        pstate,
        items,
        roster,
        *wallet,
        char_state,
        task_state.as_ref(),
    );
    if after == before {
        return (false, Vec::new());
    }
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if let Some(engine) = engine {
        if let Some(st) = task_state.as_mut() {
            let mut wf: Vec<(u32, Vec<u8>)> = Vec::new();
            if progress_main_with_finalize(
                engine, st, pstate, items, roster, ach, data_dir, account, map_id, &mut wf,
                pending_awards, n,
            ) {
                frames.extend(wf);
                save_progress(
                    data_dir,
                    account,
                    role_id,
                    role_gender,
                    role_name,
                    second_role_name,
                    role_named,
                    map_id,
                    &Some(st.clone()),
                    items,
                );
            }
            if progress_side_waits(
                engine, pstate, items, roster, ach, Some(&*st), data_dir, account, map_id,
                &mut frames, pending_awards, n,
            ) {
                let _ = pstate.save(data_dir, account);
                save_progress(
                    data_dir,
                    account,
                    role_id,
                    role_gender,
                    role_name,
                    second_role_name,
                    role_named,
                    map_id,
                    &Some(st.clone()),
                    items,
                );
            }
            let mut aframes: Vec<(u32, Vec<u8>)> = Vec::new();
            if prepare_affinity_step(data_dir, account, engine, st, map_id, &mut aframes) {
                frames.extend(aframes);
                save_progress(
                    data_dir,
                    account,
                    role_id,
                    role_gender,
                    role_name,
                    second_role_name,
                    role_named,
                    map_id,
                    &Some(st.clone()),
                    items,
                );
            }
        }
    }
    (true, frames)
}

/// Cheap fingerprint of progression-relevant session state. Used to decide
/// whether an authenticated command actually changed state worth sweeping for
/// server waits/rewards; read-only and failed/no-op commands keep the same
/// digest and emit nothing.
fn progression_change_digest(
    pstate: &crate::progression::State,
    items: &[(u32, u32)],
    roster: &[u32],
    wallet: u64,
    char_state: &HashMap<u64, (u32, u32)>,
    task_state: Option<&TaskState>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(pstate).unwrap_or_default().hash(&mut h);
    items.hash(&mut h);
    roster.hash(&mut h);
    wallet.hash(&mut h);
    let mut cs: Vec<(u64, (u32, u32))> = char_state.iter().map(|(k, v)| (*k, *v)).collect();
    cs.sort_unstable();
    cs.hash(&mut h);
    if let Some(st) = task_state {
        st.task_id.hash(&mut h);
        st.task_type.hash(&mut h);
        st.step_idx.hash(&mut h);
        let mut pg: Vec<(u64, u32)> = st.progress.iter().map(|(k, v)| (*k, *v)).collect();
        pg.sort_unstable();
        pg.hash(&mut h);
        st.finished.hash(&mut h);
    }
    h.finish()
}

fn evaluate_case_action(
    pstate: &mut crate::progression::State,
    def: &tasks::ActionDef,
) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let cat = crate::cases::catalog().ok_or_else(|| "case catalog unavailable".to_string())?;
    match def.server_target_type {
        7 => {
            let case_id = def.server_param1.trim().parse::<u32>().map_err(|_| "invalid case id".to_string())?;
            crate::cases::unlock_case(&mut pstate.case, cat, case_id)
        }
        8 => {
            let ids = parse_hash_u32s(&def.server_param1);
            let mut frames = Vec::new();
            crate::cases::grant_clues_atomic(&mut pstate.case, cat, &ids, &mut frames)?;
            Ok(frames)
        }
        17 => {
            let ids = parse_hash_u32s(&def.server_param1);
            let mode = def.server_param2.trim().parse::<u32>().unwrap_or(0);
            if crate::cases::clues_owned_for_wait(&pstate.case, cat, &ids, mode)? {
                Ok(Vec::new())
            } else {
                Err(format!("clue wait {ids:?} not yet satisfied"))
            }
        }
        34 => {
            let case_id = def.server_param1.trim().parse::<u32>().map_err(|_| "invalid case id".to_string())?;
            let stage_id = def.server_param2.trim().parse::<u32>().map_err(|_| "invalid stage id".to_string())?;
            crate::cases::complete_task_stage(&mut pstate.case, cat, case_id, stage_id)
        }
        35 => {
            let case_id = def.server_param1.trim().parse::<u32>().map_err(|_| "invalid case id".to_string())?;
            crate::cases::hide_case(&mut pstate.case, cat, case_id)
        }
        36 => {
            let case_id = def.server_param1.trim().parse::<u32>().map_err(|_| "invalid case id".to_string())?;
            let stage_id = def.server_param2.trim().parse::<u32>().map_err(|_| "invalid stage id".to_string())?;
            if crate::cases::stage_wait_satisfied(&pstate.case, cat, case_id, stage_id)? {
                Ok(Vec::new())
            } else {
                Err(format!("stage wait {case_id}/{stage_id} not yet satisfied"))
            }
        }
        18 => {
            let stage_id = def.server_param1.trim().parse::<u32>().map_err(|_| "invalid stage id".to_string())?;
            if crate::cases::stage_wait_by_id(&pstate.case, cat, stage_id)? {
                Ok(Vec::new())
            } else {
                Err(format!("stage wait {stage_id} not yet satisfied"))
            }
        }
        _ => Err(format!("unsupported case action type {}", def.server_target_type)),
    }
}

/// Parse every repeated `task` entry (field 1: task_id field 1, task_type
/// field 2) from CS_TASK_GET. An empty request keeps the legacy meaning of
/// asking for the active main task.
fn parse_task_get_requests(body: &[u8]) -> Vec<(u32, u32)> {
    let f = proto::parse_fields(body);
    let mut requests: Vec<(u32, u32)> = Vec::new();
    for fl in &f {
        if let proto::Field::Bytes(1, b) = fl {
            let tf = proto::parse_fields(b);
            let task_id = proto::field_varint(&tf, 1).unwrap_or(0) as u32;
            let task_type = proto::field_varint(&tf, 2).unwrap_or(0) as u32;
            requests.push((task_id, task_type));
        }
    }
    if requests.is_empty() {
        requests.push((0, 0));
    }
    requests
}

/// Resolve each requested task against the active main task or the persisted
/// side tasks, returning encoded TaskData payloads in request order. Unknown
/// ids (or a mismatched explicit task_type) yield no payload; finished or
/// unresolvable tasks are never represented as an empty Task submessage.
fn resolve_task_get_payloads(
    engine: &TaskEngine,
    main: Option<&TaskState>,
    pstate: &crate::progression::State,
    requests: &[(u32, u32)],
) -> Vec<Vec<u8>> {
    let mut payloads: Vec<Vec<u8>> = Vec::new();
    for &(want, want_type) in requests {
        let mut data: Option<Vec<u8>> = None;
        if let Some(st) = main {
            if (want == 0 || st.task_id == want) && (want_type == 0 || st.task_type == want_type) {
                data = Some(st.encode_task_data(&engine.tables));
            }
        }
        if data.is_none() && want != 0 {
            if let Some(saved) = pstate.side_tasks.get(&want.to_string()) {
                if want_type == 0 || saved.task_type == want_type {
                    data = Some(saved.to_state().encode_task_data(&engine.tables));
                }
            }
        }
        if let Some(d) = data {
            if !d.is_empty() {
                payloads.push(d);
            }
        }
    }
    payloads
}

fn task_get_reply(
    engine: &TaskEngine,
    main: Option<&TaskState>,
    pstate: &crate::progression::State,
    requests: &[(u32, u32)],
) -> Vec<u8> {
    proto::sc_task_get_rsp_many(&resolve_task_get_payloads(engine, main, pstate, requests))
}

/// Drop a finished task from persisted tracking so relogin does not restore
/// a stale SC_TASK_TRACK_DATA_RSP entry (e.g. finished 11002).
fn prune_tracked_finished(pstate: &mut crate::progression::State, tid: u32) {
    pstate.tracked_tasks.retain(|t| t.0 != tid);
}

fn encode_player_task_data_with_side(
    main: &TaskState,
    pstate: &crate::progression::State,
    tables: &tasks::Tables,
) -> Vec<u8> {
    let mut pd = Vec::new();
    // A finished task must appear only in finished_tasks, never also in
    // processing_tasks (Session 3 tester5 had stale 41012 in both lists).
    let mut finished = main.finished.clone();
    for tid in &pstate.completed_tasks {
        if !finished.iter().any(|(t, _)| t == tid) {
            finished.push((*tid, 1));
        }
    }
    let is_finished = |tid: u32| finished.iter().any(|(t, _)| *t == tid);
    if !is_finished(main.task_id) {
        proto::put_bytes_field(&mut pd, 2, &main.encode_task_data(tables));
    }
    for side in pstate.side_tasks.values() {
        let ts = side.to_state();
        if is_finished(ts.task_id) {
            continue;
        }
        proto::put_bytes_field(&mut pd, 2, &ts.encode_task_data(tables));
    }
    for (tid, ttype) in finished {
        let mut f = Vec::new();
        proto::put_varint_field(&mut f, 1, tid as u64);
        proto::put_varint_field(&mut f, 2, ttype as u64);
        proto::put_bytes_field(&mut pd, 3, &f);
    }
    pd
}

/// Authored map-entry temp-team context for the active main task step.
/// Resolves override key positions in the task's authored step order (not
/// numeric step id order) so a resumed map entry inside an override interval
/// selects the same team the client's 10132 request would have selected.
fn map_entry_effective_context(
    map_id: u64,
    map_teams: Option<&crate::tmp_teams::MapTmpTeams>,
    engine: Option<&TaskEngine>,
    task_state: Option<&TaskState>,
) -> u64 {
    let (Some(map_teams), Some(engine), Some(st)) = (map_teams, engine, task_state) else {
        return 0;
    };
    let Some(steps) = engine.tables.task(st.task_id).map(|td| td.steps.as_slice()) else {
        return 0;
    };
    let Some(step) = st.step_id(&engine.tables) else {
        return 0;
    };
    map_teams.effective_context(map_id, st.task_id, step, steps, Some(&engine.tables))
}

/// Keep team level/exp, world level breakthrough and task-accept unlock state
/// in sync with story/task progress. Returns the 10117/10315 frames to push.
fn sync_team_world_frames(
    data_dir: &std::path::Path,
    account: &str,
    pstate: &mut crate::progression::State,
    task_state: &Option<TaskState>,
    extra_finished: &[u32],
) -> Vec<(u32, Vec<u8>)> {
    let Some(tb) = crate::progression::tables() else { return Vec::new() };
    let before = (pstate.world_level_max, pstate.world_level, pstate.team_level, pstate.team_exp);
    let (fl, fe) = crate::progression::story_floor(task_state);
    let mut changed = crate::progression::apply_story_floor(pstate, fl, fe);
    let mut finished: Vec<u32> = extra_finished.to_vec();
    if let Some(ts) = task_state {
        for (tid, _) in &ts.finished {
            if !finished.contains(tid) {
                finished.push(*tid);
            }
        }
    }
    for tid in &pstate.completed_tasks {
        if !finished.contains(tid) {
            finished.push(*tid);
        }
    }
    changed |= crate::progression::recompute_world_level(tb, pstate, &finished);
    let _ = crate::progression::add_team_exp(tb, pstate, 0);
    let after = (pstate.world_level_max, pstate.world_level, pstate.team_level, pstate.team_exp);
    let mut frames = Vec::new();
    if before != after {
        changed = true;
        frames.push((
            proto::CMD_SC_PLAYER_LEVEL_DATA,
            proto::sc_player_level_data(before, after),
        ));
    }
    let unlock = crate::progression::newly_unlocked_accept_tasks(tb, pstate, &finished);
    if !unlock.is_empty() {
        let infos: Vec<(u32, u32, Vec<u32>)> = unlock
            .into_iter()
            .map(|(tid, tt, done)| (tid, tt, done))
            .collect();
        frames.push((
            10315,
            crate::progression_net::sc_task_accept_ntf_raw(1, &infos, &[]),
        ));
    }
    if changed || !frames.is_empty() {
        if let Err(e) = pstate.save(data_dir, account) {
            tracing::warn!("team/world sync save failed: {e}");
        }
    }
    frames
}

fn account_level(task_state: &Option<TaskState>) -> u32 {
    let Some(st) = task_state.as_ref() else { return 1 };
    let done = |id: u32| st.finished.iter().any(|(tid, _)| *tid == id);
    if done(11_001) || st.task_id > 11_001 {
        6
    } else if done(tasks::FIRST_TASK_ID) || st.task_id == 11_001 {
        3
    } else {
        1
    }
}

fn build_unlock_facts(
    engine: &tasks::TaskEngine,
    task_state: &Option<TaskState>,
    pstate: &crate::progression::State,
) -> UnlockFacts {
    let mut facts = UnlockFacts::from_task_state(
        &engine.tables,
        task_state.as_ref(),
        pstate.team_level.max(1),
        pstate.world_level_max.max(1),
    );
    facts.extend_parallel(&engine.tables, pstate);
    for id in world_skill_attained_rows(pstate) {
        facts.attained_rows.insert(id);
    }
    facts
}

/// Current unlock state (conditions, features) for the account.
fn unlock_snapshot(
    task_state: &Option<TaskState>,
    pstate: &crate::progression::State,
) -> (Vec<u32>, Vec<u32>) {
    if let (Some(tables), Some(engine)) = (
        UNLOCK_TABLES.get().and_then(|o| o.as_ref()),
        TASK_ENGINE.get().and_then(|o| o.as_ref()),
    ) {
        let facts = build_unlock_facts(engine, task_state, pstate);
        crate::unlock::evaluate(tables, &facts)
    } else {
        (Vec::new(), Vec::new())
    }
}

/// Compare the current unlock snapshot with what this connection has already
/// pushed and return 10912/10913 notifications for newly satisfied conditions
/// and features. This is the single place feature unlock notifications come
/// from, so menus unlock at the exact story step instead of an arbitrary burst.
fn unlock_diff_frames(
    known_conditions: &mut Vec<u32>,
    known_features: &mut Vec<u32>,
    task_state: &Option<TaskState>,
    pstate: &crate::progression::State,
) -> Vec<(u32, Vec<u8>)> {
    let (conds, feats) = unlock_snapshot(task_state, pstate);
    let new_conds: Vec<u32> = conds
        .iter()
        .copied()
        .filter(|c| !known_conditions.contains(c))
        .collect();
    let new_feats: Vec<u32> = feats
        .iter()
        .copied()
        .filter(|f| !known_features.contains(f))
        .collect();
    *known_conditions = conds;
    *known_features = feats;
    let mut out = Vec::new();
    if !new_conds.is_empty() {
        out.push((
            proto::CMD_SC_UNLOCK_CONDITION_UPDATE_NTF,
            proto::sc_unlock_condition_update(&new_conds),
        ));
    }
    if !new_feats.is_empty() {
        out.push((
            proto::CMD_SC_UNLOCK_FEATURE_UPDATE_NTF,
            proto::sc_unlock_feature_update(&new_feats),
        ));
    }
    out
}

/// Rookie guides whose completion awards the 1 Reactor Crystal tutorial
/// reward on the official server (observed in the official recordings as a
/// 10217 source 34 award of item 770002 x1 shortly after completing the guide).
const REWARD_GUIDES: &[u32] = &[
    1002, 1004, 1006, 1008, 1014, 10301, 10502, 10503, 10504, 11501, 11502,
    11504, 11507, 30014, 30018, 40008, 40019,
];

fn guide_rewards_crystal(guide_id: u32) -> bool {
    REWARD_GUIDES.contains(&guide_id)
}

/// Team exp that goes with a team level in the 10117 push. The live server
/// tracks exp separately; the records show 100 at level 6, the first push.
fn account_exp(level: u32) -> u32 {
    if level >= 6 {
        100
    } else {
        0
    }
}

/// 10117 frame for the derived team level.
fn player_level_frame(level: u32, before_level: u32, exp: u32, before_exp: u32) -> (u32, Vec<u8>) {
    (
        proto::CMD_SC_PLAYER_LEVEL_DATA,
        proto::sc_player_level_data((1, 1, before_level, before_exp), (1, 1, level, exp)),
    )
}
/// The first quest hands out a permanent character when one of its steps
/// completes (step 11001001). Returns the character ids whose step is behind
/// the save, so the grant happens once whether the step is reported live or
/// the account logs in already past it.
fn story_newcomers(engine: &TaskEngine, st: &TaskState) -> Vec<u32> {
    const TASK: u32 = 11_001;
    const STEP: &str = "11001001";
    const CHARACTER: u32 = 1006;
    let Some(task) = engine.tables.task(TASK) else { return Vec::new() };
    let Some(pos) = task.steps.iter().position(|s| s == STEP) else { return Vec::new() };
    let done = st.finished.iter().any(|(id, _)| *id == TASK) || (st.task_id == TASK && st.step_idx > pos);
    if done {
        vec![CHARACTER]
    } else {
        Vec::new()
    }
}

fn newcomer_frames(character: u32) -> Vec<(u32, Vec<u8>)> {
    let inst = proto::owned_inst_id(character);
    let mut frames = vec![(
        proto::CMD_SC_CHARACTER_NEWCOMER,
        proto::sc_character_newcomer(character, inst, 1),
    )];
    if character == 1006 {
        // Official 1797929621 #5373-5376: 10107, 23916 head icon 22210007,
        // 10206 precious award, then a two-item is_new 10217.
        frames.push((23916, proto::sc_profile_head_icon_unlock(&[22_210_007])));
        frames.push((proto::CMD_SC_PRECIOUS_AWARD, proto::sc_precious_award(&[11_041_006], 10)));
        frames.push((
            proto::CMD_SC_AWARD_SHOW_NTF,
            proto::sc_award_show_ntf_flags(
                &[(11_041_006, 1, true), (22_210_007, 1, true)],
                1,
                10,
            ),
        ));
    }
    frames
}

fn roster_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let name = if safe.is_empty() { "progress".to_string() } else { format!("progress_{safe}") };
    data_dir.join(format!("{name}_chars.json"))
}

/// Owned characters for an account. The main detective is always first, and a
/// missing file means "only the starting character".
fn load_roster(data_dir: &std::path::Path, account: &str, main_cid: u32) -> Vec<u32> {
    let mut roster: Vec<u32> = if crate::g3::db_mode_active() {
        crate::g3::get_roster_u32().unwrap_or_default()
    } else {
        std::fs::read(roster_file(data_dir, account))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<u32>>(&b).ok())
            .unwrap_or_default()
    };
    if main_cid != 0 && !roster.contains(&main_cid) {
        roster.insert(0, main_cid);
    }
    roster
}

fn save_roster(data_dir: &std::path::Path, account: &str, roster: &[u32]) {
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_roster_u32(roster);
        return;
    }
    if let Ok(b) = serde_json::to_vec(roster) {
        let _ = std::fs::write(roster_file(data_dir, account), b);
    }
}

/// The login mailbox: welcome gifts, compensation, the pre-registration
/// milestone (which carries the character unlock item) and a survey invite.
fn mailbox() -> Vec<(u64, &'static [(u32, u32)], &'static str, &'static str)> {
    vec![
        (1, &[(21_100_005, 10)], "Welcome Gift for Detectives (2/3)", "Thanks for joining. This is part of your starter supply."),
        (2, &[(21_100_002, 10)], "Welcome Gift for Detectives (1/3)", "Thanks for joining. This is part of your starter supply."),
        (3, &[(770_002, 100)], "Issue Fix Compensation", "Compensation for the issues reported during launch week."),
        (4, &[(21_100_002, 10)], "Welcome Gift for Detectives (3/3)", "Thanks for joining. This is part of your starter supply."),
        (
            5,
            &[(11_051_011, 1), (21_100_001, 20), (11_201_003, 10)],
            "Global Pre-Registration Milestone Rewards",
            "The pre-registration milestone was reached. Claim your reward, including a new character.",
        ),
        (6, &[(21_308_001, 10)], "Parcel From Firtho", "A small package arrived for you."),
        (7, &[(1, 1000)], "Survey Invitation", "Complete the survey for a small reward."),
    ]
}

fn mail_side_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let name = if safe.is_empty() { "progress".to_string() } else { format!("progress_{safe}") };
    data_dir.join(format!("{name}_mails.json"))
}

fn load_claimed_mails(data_dir: &std::path::Path, account: &str) -> Vec<u64> {
    if crate::g3::db_mode_active() {
        return crate::g3::get_mail_state()
            .and_then(|v| {
                v.get("claimed")
                    .and_then(|a| a.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
            })
            .unwrap_or_default();
    }
    std::fs::read(mail_side_file(data_dir, account))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<u64>>(&b).ok())
        .unwrap_or_default()
}

fn save_claimed_mails(data_dir: &std::path::Path, account: &str, newly: &[u64]) {
    if crate::g3::db_mode_active() {
        let mut all = load_claimed_mails(data_dir, account);
        for id in newly {
            if !all.contains(id) {
                all.push(*id);
            }
        }
        let st = load_mail_state(data_dir, account);
        let v = serde_json::json!({
            "claimed": all,
            "deleted": st.deleted,
            "delivered": st.delivered,
            "read": st.read,
        });
        let _ = crate::g3::set_mail_state(v);
        return;
    }
    let mut all = load_claimed_mails(data_dir, account);
    for id in newly {
        if !all.contains(id) {
            all.push(*id);
        }
    }
    if let Ok(b) = serde_json::to_vec(&all) {
        let _ = std::fs::write(mail_side_file(data_dir, account), b);
    }
}
/// Load the saved team for this account, drop members the account no longer
/// owns, and fall back to every owned character when there is no saved team.
fn refresh_team(
    team: &mut Vec<(u64, u32)>,
    slot: &mut u32,
    gems: &mut proto::TeamGems,
    roster: &[u32],
    data_dir: &std::path::Path,
    account: &str,
    role_gender: u64,
) {
    if team.is_empty() {
        if let Some((saved, saved_slot, saved_gems)) = load_team(data_dir, account) {
            *team = saved;
            *slot = saved_slot;
            *gems = saved_gems;
        }
    }
    team.retain(|(_, cid)| roster.contains(cid));
    // Gems belong to the member instance; drop any that no longer have a slot.
    gems.retain(|inst, _| team.iter().any(|(i, _)| i == inst));
    if team.is_empty() {
        let main = proto::main_character_id(role_gender);
        let ordered: Vec<u32> = std::iter::once(main)
            .chain(roster.iter().copied().filter(|c| *c != main))
            .collect();
        *team = ordered.into_iter().map(|cid| (proto::owned_inst_id(cid), cid)).collect();
        gems.clear();
    }
}

fn team_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let name = if safe.is_empty() { "progress".to_string() } else { format!("progress_{safe}") };
    data_dir.join(format!("{name}_team.json"))
}

/// Load the team from progress_<account>_team.json. The member array is
/// `[inst_id, character_id]` for older saves and `[inst_id, character_id,
/// [[gem_slot_id, gem_itemid, gem_state], ...]]` once gems are persisted, so
/// missing gem data defaults to no gems.
fn load_team(
    data_dir: &std::path::Path,
    account: &str,
) -> Option<(Vec<(u64, u32)>, u32, proto::TeamGems)> {
    let v: serde_json::Value = if crate::g3::db_mode_active() {
        let v = crate::g3::get_team_json()?;
        if v.is_null() {
            return None;
        }
        v
    } else {
        let raw = std::fs::read(team_file(data_dir, account)).ok()?;
        serde_json::from_slice(&raw).ok()?
    };
    let slot = v.get("slot").and_then(|s| s.as_u64()).unwrap_or(1) as u32;
    let mut gems = proto::TeamGems::new();
    let members = v
        .get("members")?
        .as_array()?
        .iter()
        .filter_map(|m| {
            let inst = m.get(0)?.as_u64()?;
            let cid = m.get(1)?.as_u64()? as u32;
            // Older saves used the character id as the instance id.
            let inst = if inst <= u64::from(u32::MAX) {
                proto::owned_inst_id(inst as u32)
            } else {
                inst
            };
            if let Some(gs) = m.get(2).and_then(|x| x.as_array()) {
                let list: Vec<proto::GemSlot> = gs
                    .iter()
                    .filter_map(|g| {
                        let arr = g.as_array()?;
                        let s = arr.first()?.as_u64()? as u32;
                        let item = arr.get(1)?.as_u64()? as u32;
                        let st = arr.get(2).and_then(|x| x.as_u64()).unwrap_or(1) as u32;
                        if s == 0 || s > proto::MAX_GEM_SLOTS || item == 0 || st > 2 || st == 0 {
                            return None;
                        }
                        Some(proto::GemSlot { slot: s, item_id: item, state: st })
                    })
                    .collect();
                if !list.is_empty() {
                    gems.insert(inst, list);
                }
            }
            Some((inst, cid))
        })
        .collect::<Vec<_>>();
    if members.is_empty() {
        None
    } else {
        Some((members, slot, gems))
    }
}

/// Per account character progress: instance id -> (level, exp), stored next to
/// the team file as `chars_<account>.json`.
/// Finds the map task tied to a thought map: a task whose step actions carry
/// the map id in their params. Actions aimed at the map (target_type 0) win over
/// the story's "enter map" action (target_type 1021), which belongs to questmain.
fn map_task_for(data_dir: &std::path::Path, map_id: u64) -> Option<u32> {
    let raw = std::fs::read(data_dir.join("tasks.json")).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let want = map_id.to_string();
    let actions = v.get("actions")?.as_object()?;
    let steps = v.get("steps")?.as_object()?;
    let tasks = v.get("tasks")?.as_object()?;
    for (_aid, a) in actions {
        // Map tasks start with a server-tracked "enter map" action (type 4)
        // whose server_param1 is the instance map id. Do not match exit /
        // return-host actions (type 44/46), which name the city map and would
        // otherwise re-activate the map task on the way out.
        if a.get("server_target_type").and_then(|x| x.as_u64()) != Some(4) {
            continue;
        }
        if a.get("server_param1").and_then(|x| x.as_str()) != Some(want.as_str()) {
            continue;
        }
        let sid = a.get("step_id").and_then(|x| x.as_str()).unwrap_or("");
        let Some(tid) = steps.get(sid).and_then(|st| st.get("task_id")).and_then(|t| t.as_u64()) else {
            continue;
        };
        if !(91_000..=91_999).contains(&tid) {
            continue;
        }
        let tt = tasks
            .get(&tid.to_string())
            .and_then(|t| t.get("task_type"))
            .and_then(|x| x.as_u64());
        if tt == Some(1) {
            return Some(tid as u32);
        }
    }
    None
}

/// Achievement ids already claimed for this account (data/ach_<account>.json).
fn ach_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    data_dir.join(format!("ach_{safe}.json"))
}

fn load_ach_set(data_dir: &std::path::Path, account: &str, key: &str) -> std::collections::HashSet<u32> {
    let mut out = std::collections::HashSet::new();
    let raw_value = if crate::g3::db_mode_active() {
        crate::g3::get_achievements()
    } else {
        std::fs::read(ach_file(data_dir, account))
            .ok()
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    };
    if let Some(v) = raw_value {
        if let Some(arr) = v.get(key).and_then(|a| a.as_array()) {
            for x in arr {
                if let Some(n) = x.as_u64() {
                    out.insert(n as u32);
                }
            }
        }
    }
    out
}

fn save_ach_sets(
    data_dir: &std::path::Path,
    account: &str,
    completed: &std::collections::HashSet<u32>,
    claimed: &std::collections::HashSet<u32>,
) {
    let mut comp: Vec<u32> = completed.iter().copied().collect();
    comp.sort();
    let mut cl: Vec<u32> = claimed.iter().copied().collect();
    cl.sort();
    if crate::g3::db_mode_active() {
        let mut v = crate::g3::get_achievements()
            .unwrap_or_else(|| serde_json::json!({
                "progress": {}, "completed": [], "claimed": [],
                "claimed_groups": [], "finish_time": {}
            }));
        if let Some(o) = v.as_object_mut() {
            o.insert("completed".into(), serde_json::json!(comp));
            o.insert("claimed".into(), serde_json::json!(cl));
        }
        let _ = crate::g3::set_achievements(v);
        return;
    }
    let body = serde_json::json!({ "completed": comp, "claimed": cl });
    if let Ok(bytes) = serde_json::to_vec_pretty(&body) {
        let _ = std::fs::write(ach_file(data_dir, account), bytes);
    }
}

fn chars_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    data_dir.join(format!("chars_{safe}.json"))
}

fn load_chars(data_dir: &std::path::Path, account: &str) -> HashMap<u64, (u32, u32)> {
    let mut out = HashMap::new();
    let raw_value = if crate::g3::db_mode_active() {
        crate::g3::get_chars_json()
    } else {
        std::fs::read(chars_file(data_dir, account))
            .ok()
            .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    };
    if let Some(v) = raw_value {
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                if let (Ok(inst), Some(arr)) = (k.parse::<u64>(), val.as_array()) {
                    let lvl = arr.first().and_then(|x| x.as_u64()).unwrap_or(1) as u32;
                    let exp = arr.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    out.insert(inst, (lvl, exp));
                }
            }
        }
    }
    out
}

fn save_chars(data_dir: &std::path::Path, account: &str, chars: &HashMap<u64, (u32, u32)>) {
    let mut obj = serde_json::Map::new();
    for (inst, (lvl, exp)) in chars {
        obj.insert(inst.to_string(), serde_json::json!([lvl, exp]));
    }
    let v = serde_json::Value::Object(obj);
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_chars_json(v);
        return;
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&v) {
        let _ = std::fs::write(chars_file(data_dir, account), bytes);
    }
}

fn wallet_file(data_dir: &std::path::Path, account: &str) -> std::path::PathBuf {
    let safe: String = account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    data_dir.join(format!("wallet_{safe}.json"))
}

fn load_wallet(data_dir: &std::path::Path, account: &str) -> u64 {
    if crate::g3::db_mode_active() {
        return crate::g3::get_wallet_u64().unwrap_or(0);
    }
    std::fs::read(wallet_file(data_dir, account))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("money").and_then(|m| m.as_u64()))
        .unwrap_or(0)
}

fn save_wallet(data_dir: &std::path::Path, account: &str, money: u64) {
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_wallet_u64(money);
        return;
    }
    let body = serde_json::json!({ "money": money });
    if let Ok(bytes) = serde_json::to_vec_pretty(&body) {
        let _ = std::fs::write(wallet_file(data_dir, account), bytes);
    }
}

/// Exp a character level needs to reach the next one. The recorded level up
/// (one 10000 exp book taking Munin from 1 to 6 with 1000 exp left) pins the
/// curve to 600 * level per level.
fn char_level_need(level: u32) -> u32 {
    600u32.saturating_mul(level)
}

fn save_team(
    data_dir: &std::path::Path,
    account: &str,
    team: &[(u64, u32)],
    slot: u32,
    gems: &proto::TeamGems,
) {
    // Gem list stays a third per-member array element so older saves
    // ([inst, cid]) load as gemless; gemless members omit it to keep the
    // existing file shape unchanged.
    let members: Vec<serde_json::Value> = team
        .iter()
        .map(|(inst, cid)| {
            match gems.get(inst).filter(|g| !g.is_empty()) {
                Some(list) => serde_json::json!([
                    inst,
                    cid,
                    list.iter()
                        .map(|g| serde_json::json!([g.slot, g.item_id, g.state]))
                        .collect::<Vec<_>>()
                ]),
                None => serde_json::json!([inst, cid]),
            }
        })
        .collect();
    let v = serde_json::json!({
        "slot": slot,
        "members": members,
    });
    if crate::g3::db_mode_active() {
        let _ = crate::g3::set_team_json(v);
        return;
    }
    if let Ok(b) = serde_json::to_vec(&v) {
        let _ = std::fs::write(team_file(data_dir, account), b);
    }
}

// ---------------------------------------------------------------------------
// Team member gems (CS 10108 / SC 10109 / 10121 / 10150)
//
// Wire evidence: cs_character_team.proto TeamMemberData.gem_slots = field 4
// (repeated GemSlotData {1 gem_slot_id, 2 gem_itemid, 3 gem_state}), captured
// request `0a51 0801 1a1a 0801 2209 0801 10e4a8a00a 1801` in
// docs/qa/QA-006-investigation.md. The client's MakeCS_TeamDataMsg
// (s_CSM_PDD_TeamData.lua:807-863) sends the whole team snapshot and only
// emits gem_slots entries with gem_itemid > 0, so a member with no gem_slots
// field in the request carries no equipped gems and clears any stored ones.
// ---------------------------------------------------------------------------

/// Client EnmTextCode values (recon/scripts_src/ProtoCommMacroEnum.lua) used
/// as SC_Character_Update_Team.result on rejected edits. The client's
/// OnTeamUpdateRsp only applies team_data/gem data when result == 0.
const TEAM_ERR_CANNOT_MODIFY: u32 = 1110; // ENM_TEXT_CHARACTER_TEAM_CANNOT_MODIFY_NOW
const TEAM_ERR_GEM_NOT_OWNED: u32 = 1119; // ENM_TEXT_CHARACTER_TEAM_GEM_NOT_OWNED
const TEAM_ERR_GEM_DUPLICATE: u32 = 1120; // ENM_TEXT_CHARACTER_TEAM_GEM_DUPLICATE
const TEAM_ERR_GEM_NOT_EXIST: u32 = 1122; // ENM_TEXT_CHARACTER_TEAM_GEM_NOT_EXIST
const TEAM_ERR_GEM_SIZE: u32 = 1124; // ENM_TEXT_CHARACTER_TEAM_GEM_SIZE_NOT_MATCH
const TEAM_ERR_GEM_STATE: u32 = 1125; // ENM_TEXT_CHARACTER_TEAM_GEM_STATE_INVALID

/// One requested team member from CS_Character_Update_Team: member slot,
/// inst id, character id and the requested gem slots (empty when field 4 is
/// absent).
type TeamUpdateMember = (u32, u64, u32, Vec<proto::GemSlot>);

fn parse_update_team_request(body: &[u8]) -> Vec<TeamUpdateMember> {
    let mut out = Vec::new();
    let f = proto::parse_fields(body);
    let Some(td) = proto::field_bytes(&f, 1) else {
        return out;
    };
    let tf = proto::parse_fields(td);
    for fl in &tf {
        let proto::Field::Bytes(3, mb) = fl else { continue };
        let mf = proto::parse_fields(mb);
        let slot = proto::field_varint(&mf, 1).unwrap_or(0) as u32;
        let inst = proto::field_varint(&mf, 2).unwrap_or(0);
        let cid = proto::field_varint(&mf, 3).unwrap_or(0) as u32;
        let mut gems = Vec::new();
        for gf in &mf {
            let proto::Field::Bytes(4, gb) = gf else { continue };
            let gf = proto::parse_fields(gb);
            gems.push(proto::GemSlot {
                slot: proto::field_varint(&gf, 1).unwrap_or(0) as u32,
                item_id: proto::field_varint(&gf, 2).unwrap_or(0) as u32,
                state: proto::field_varint(&gf, 3).unwrap_or(0) as u32,
            });
        }
        if cid != 0 {
            out.push((slot, inst, cid, gems));
        }
    }
    out
}

/// Validate one CS 10108 team snapshot and return the new team plus gems.
/// Rejects the whole request (Err(EnmTextCode)) on any invalid member or gem;
/// nothing is mutated on failure. Validated from local authored data only:
/// gem slot 1..=3, unique slot per member, no gem equipped twice across the
/// team (client `_findReplaceGem` / hold_limit 1), gem item exists in
/// progression items, bag owns >= 1, gem_state is VALID(1) or INVALID(2).
/// Cost/element limits need P_GemTable/GemGlobalConfig/P_WorldLevelTable which
/// are not extracted, so they stay client-side and are not claimed here.
fn apply_team_update_request(
    requested: &[TeamUpdateMember],
    roster: &[u32],
    temp: &tts::TempTeamState,
    items: &[(u32, u32)],
    tables: Option<&crate::progression::Tables>,
) -> Result<(Vec<(u64, u32)>, proto::TeamGems), u32> {
    let plain: Vec<(u32, u64, u32)> = requested
        .iter()
        .map(|(slot, inst, cid, _)| (*slot, *inst, *cid))
        .collect();
    let new_team = tts::validate_owned_team_edit(&plain, roster, temp)
        .ok_or(TEAM_ERR_CANNOT_MODIFY)?;
    let mut gems = proto::TeamGems::new();
    let mut team_gem_ids = std::collections::HashSet::new();
    for (_slot, inst, _cid, raw) in requested {
        let mut slots = std::collections::HashSet::new();
        let mut member_gems: Vec<proto::GemSlot> = Vec::new();
        for g in raw {
            if g.item_id == 0 {
                // Empty slot marker: nothing equipped.
                continue;
            }
            if g.slot == 0 || g.slot > proto::MAX_GEM_SLOTS || !slots.insert(g.slot) {
                return Err(TEAM_ERR_GEM_SIZE);
            }
            if g.state == 0 || g.state > 2 {
                return Err(TEAM_ERR_GEM_STATE);
            }
            let exists = tables.and_then(|t| t.item(g.item_id)).is_some();
            if !exists {
                return Err(TEAM_ERR_GEM_NOT_EXIST);
            }
            if crate::progression::bag_count(items, g.item_id) == 0 {
                return Err(TEAM_ERR_GEM_NOT_OWNED);
            }
            if !team_gem_ids.insert(g.item_id) {
                return Err(TEAM_ERR_GEM_DUPLICATE);
            }
            member_gems.push(*g);
        }
        if !member_gems.is_empty() {
            member_gems.sort_by_key(|g| g.slot);
            gems.insert(*inst, member_gems);
        }
    }
    Ok((new_team, gems))
}

/// 10121 body with the saved normal team carrying its equipped gems. When a
/// temporary team is active its cur_team block comes from temp_team_state as
/// before (temp-team gem edits are out of this slice); the main `teams` list
/// still echoes the saved normal team's gems.
fn sc_character_teams_body_with_gems(
    pstate: &crate::progression::State,
    team: &[(u64, u32)],
    slot: u32,
    gems: &proto::TeamGems,
) -> Vec<u8> {
    let mut b = Vec::new();
    if pstate.temp_team.current().is_some() {
        let old = tts::sc_character_teams_body(pstate, team, slot);
        let fields = proto::parse_fields(&old);
        let cur = proto::field_bytes(&fields, 3).unwrap_or(&[]).to_vec();
        proto::put_bytes_field_always(&mut b, 2, &proto::team_data_pairs_with_gems(1, team, gems));
        proto::put_bytes_field_always(&mut b, 3, &cur);
        return b;
    }
    proto::put_bytes_field_always(&mut b, 2, &proto::team_data_pairs_with_gems(1, team, gems));
    let cur = cur_team_normal_body_with_gems(pstate, team, slot, gems);
    proto::put_bytes_field_always(&mut b, 3, &cur);
    b
}

/// 10150 body with the saved normal team carrying its equipped gems.
fn sc_character_cur_team_body_with_gems(
    pstate: &crate::progression::State,
    team: &[(u64, u32)],
    slot: u32,
    gems: &proto::TeamGems,
) -> Vec<u8> {
    let mut b = Vec::new();
    let cur = if pstate.temp_team.current().is_some() {
        let old = tts::sc_character_cur_team_body(pstate, team, slot);
        let fields = proto::parse_fields(&old);
        proto::field_bytes(&fields, 2).unwrap_or(&[]).to_vec()
    } else {
        cur_team_normal_body_with_gems(pstate, team, slot, gems)
    };
    proto::put_bytes_field_always(&mut b, 2, &cur);
    b
}

/// Official normal-team CurTeamData (omits team_type/team_src), mirroring
/// temp_team_state::cur_team_normal_body but with gem_slots on team_data.
fn cur_team_normal_body_with_gems(
    pstate: &crate::progression::State,
    team: &[(u64, u32)],
    slot: u32,
    gems: &proto::TeamGems,
) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 3, slot.max(1) as u64);
    proto::put_bytes_field(&mut b, 4, &proto::team_data_pairs_with_gems(1, team, gems));
    for &(inst, _cid) in team {
        let data = tts::attrib_data_wire(pstate, inst, None);
        proto::put_bytes_field(&mut b, 6, &data);
    }
    for &(inst, _cid) in team {
        let value = pstate
            .temp_team
            .saved_liquids
            .get(&inst.to_string())
            .copied()
            .unwrap_or(0);
        let mut l = Vec::new();
        proto::put_varint_field(&mut l, 1, inst);
        proto::put_varint_field(&mut l, 2, value);
        proto::put_bytes_field(&mut b, 7, &l);
    }
    b
}

#[cfg(test)]
mod collection_progress_tests {
    use super::*;
    use std::sync::Once;

    static FIXTURE: Once = Once::new();

    fn init_fixture() {
        FIXTURE.call_once(|| {
            let mut rt = CollectRuntime::default();
            rt.groups
                .insert(9001, vec![(1, 12010, 100), (2, 12020, 100)]);
            rt.scatter.insert(200, 45.0);
            rt.scatter.insert(201, 45.0);
            rt.auto_destroy.insert(12010, true);
            rt.auto_destroy.insert(12020, true);
            // Template 201 is the resettable board; 200 is a plain container.
            rt.reset.insert(201, true);
            let mut world = std::collections::HashMap::new();
            world.insert(
                5000u64,
                CollectWorld {
                    template: 200,
                    block: 777000,
                    drops: vec![9001],
                    pos: [0, 0, 0],
                    dir: 0.0,
                    unlock_type: 0,
                    unlock_param: 0,
                },
            );
            world.insert(
                5001u64,
                CollectWorld {
                    template: 201,
                    block: 777001,
                    drops: vec![9001],
                    pos: [10, 0, 0],
                    dir: 0.0,
                    unlock_type: 0,
                    unlock_param: 0,
                },
            );
            world.insert(
                6000u64,
                CollectWorld {
                    template: 300,
                    block: 888000,
                    drops: vec![],
                    pos: [20, 0, 0],
                    dir: 0.0,
                    unlock_type: 0,
                    unlock_param: 0,
                },
            );
            world.insert(
                6001u64,
                CollectWorld {
                    template: 300,
                    block: 888000,
                    drops: vec![],
                    pos: [30, 0, 0],
                    dir: 0.0,
                    unlock_type: 1,
                    unlock_param: 42,
                },
            );
            rt.world = world;
            let _ = COLLECT_RUNTIME.set(rt);

            let mut cfg_drops = std::collections::HashMap::new();
            cfg_drops.insert(12010u64, vec![999999u32]);
            cfg_drops.insert(12020u64, vec![999999u32]);
            let _ = COLLECT_CFG_DROPS.set(cfg_drops);

            let ae = crate::achievements::Engine {
                defs: vec![
                    crate::achievements::Def {
                        id: 9001,
                        group: 0,
                        subtype: 43,
                        need: 1,
                        args: vec!["777000".to_string()],
                        vis: 1,
                        rewards: vec![],
                    },
                    crate::achievements::Def {
                        id: 9002,
                        group: 0,
                        subtype: 43,
                        need: 1,
                        args: vec!["888000".to_string()],
                        vis: 1,
                        rewards: vec![],
                    },
                    crate::achievements::Def {
                        id: 9003,
                        group: 0,
                        subtype: 43,
                        need: 1,
                        args: vec!["777001".to_string()],
                        vis: 1,
                        rewards: vec![],
                    },
                ],
            };
            let _ = ACH_ENGINE.set(ae);
        });
    }

    fn test_dir(name: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("tinsley_gw_test_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Minimal confirmed P_CollectionTable 20688 + drop 6000001 + IntelCenter
    /// rows in a disposable dir. Deliberately no `encounter_rewards.json` so
    /// the tracked embedded battle mapping is exercised.
    fn encounter_test_dir(name: &str) -> std::path::PathBuf {
        let dir = test_dir(name);
        std::fs::write(
            dir.join("gameplay.json"),
            r#"{"p_collectiontable":{"rows":{"20688":{"ID":20688,"CollectionType":1,"UUID":110102,"DropID":[6000001],"AutoDestroy":true,"AutoCollectTime":120,"StaminaType":2,"StaminaCost":10}}},"p_intelcenterconfig":{"rows":{"1":{"Key":1,"Value":"1440"},"2":{"Key":2,"Value":"300"},"3":{"Key":3,"Value":"300"},"4":{"Key":4,"Value":"1000"},"6":{"Key":6,"Value":"21100009"}}}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("drops.json"),
            r#"{"6000001":{"fixed":[[21100008,10000]]}}"#,
        )
        .unwrap();
        dir
    }

    fn official_expose_leave_fields(uid: u64, field: u64) -> Vec<u8> {
        let mut be = Vec::new();
        let mut v3 = Vec::new();
        proto::put_varint_field(&mut v3, 1, 138_126);
        proto::put_varint_field(&mut v3, 2, 26_263);
        proto::put_varint_field(&mut v3, 3, 32_317);
        proto::put_bytes_field(&mut be, 1, &v3);
        proto::put_varint_field(&mut be, 2, 100_001_001_001);
        let mut body = Vec::new();
        proto::put_varint_field(&mut body, 1, uid);
        proto::put_varint_field(&mut body, 2, 1);
        proto::put_varint_field(&mut body, 3, field);
        proto::put_varint_field(&mut body, 4, 1);
        proto::put_bytes_field(&mut body, 7, &be);
        body
    }

    #[test]
    fn encounter_reward_spawn_claim_duplicate_and_relog_lifecycle() {
        let dir = encounter_test_dir("enc_lifecycle");
        let account = "gw_enc";
        let uid = 73_624_064_726_286_809u64;
        let field = 100_100_102u64;
        let body = official_expose_leave_fields(uid, field);
        let f = proto::parse_fields(&body);

        // 20902 victory -> 20104 from_type=3 spawn (mapping from embedded
        // tracked config because no runtime encounter_rewards.json exists).
        let (cmd, ntf) = expose_encounter_spawn(&dir, account, &f, 1, 1, field, 1)
            .expect("mapped EXPOSE victory spawns reward");
        assert_eq!(cmd, proto::CMD_SC_COLLECTION_DATA_NTF);
        let nf = proto::parse_fields(&ntf);
        let item = proto::parse_fields(proto::field_bytes(&nf, 2).expect("ntf_list item"));
        assert_eq!(proto::field_varint(&item, 2), Some(20688));
        assert_eq!(proto::field_varint(&item, 3), Some(1));
        assert_eq!(proto::field_varint(&item, 5), Some(100_001_001_001));
        assert_eq!(proto::field_varint(&item, 8), Some(3));
        assert_eq!(proto::field_varint(&item, 9), Some(field));
        let uniq = proto::field_varint(&item, 1).expect("uniq");
        assert!(uniq >= crate::encounter_rewards::ENCOUNTER_UNIQ_BASE);

        // Unknown field (evidence-blocked), defeat and non-EXPOSE fail closed.
        assert!(expose_encounter_spawn(&dir, account, &f, 1, 1, 999, 1).is_none());
        assert!(expose_encounter_spawn(&dir, account, &f, 1, 2, field, 1).is_none());
        assert!(expose_encounter_spawn(&dir, account, &f, 2, 1, field, 1).is_none());
        // Duplicate unclaimed spawn for the same battle is refused.
        assert!(expose_encounter_spawn(&dir, account, &f, 1, 1, field, 1).is_none());

        // Relog: store persisted the unclaimed object.
        let store = crate::encounter_rewards::load_store(&dir, account);
        assert_eq!(store.objects.len(), 1);
        assert_eq!(store.objects[0].uniq, uniq);

        // 20102 op=1 through the gateway helper (as an active reward object).
        let now = 1_797_931_054u64;
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut pstate = crate::progression::State::default();
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut post_reply: Vec<(u32, Vec<u8>)> = Vec::new();
        let r = encounter_reward_operate(
            &dir,
            account,
            uniq,
            1,
            now,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            2,
        );
        let (rcmd, rbody) = r.expect("claim applied");
        assert_eq!(rcmd, proto::CMD_SC_COLLECTION_OPERATE);

        // Official t=1433153 frame order: 23402, 10404, 10217, [20802], 20103,
        // 23409. 20802 is emitted only when progression tables are loaded.
        let cmds: Vec<u32> = extra.iter().map(|(c, _)| *c).collect();
        assert!(cmds.len() >= 3);
        assert_eq!(&cmds[..3], &[23402, 10404, 10217]);
        assert!(cmds[3..]
            .iter()
            .all(|c| *c == proto::CMD_SC_OUTSIDE_ATTRIB_NTF));
        assert_eq!(
            post_reply.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            vec![23409]
        );

        let risk = proto::parse_fields(&extra[0].1);
        assert_eq!(proto::field_varint(&risk, 1), Some(290));
        assert_eq!(proto::field_varint(&risk, 2), Some(1_797_945_454));
        assert_eq!(proto::field_varint(&risk, 3), Some(300));
        let money = proto::parse_fields(&extra[1].1);
        assert_eq!(proto::field_varint(&money, 2), Some(17));
        assert_eq!(proto::field_varint(&money, 3), Some(10_000));
        let award = proto::parse_fields(&extra[2].1);
        let ai = proto::parse_fields(proto::field_bytes(&award, 1).unwrap());
        assert_eq!(proto::field_varint(&ai, 1), Some(21100008));
        assert_eq!(proto::field_varint(&ai, 2), Some(10_000));
        assert_eq!(proto::field_varint(&award, 2), Some(1));
        assert_eq!(proto::field_varint(&award, 3), Some(109));
        let earned = proto::parse_fields(&post_reply[0].1);
        assert_eq!(proto::field_varint(&earned, 1), Some(10_000));

        let rf = proto::parse_fields(&rbody);
        let ri = proto::parse_fields(proto::field_bytes(&rf, 2).unwrap());
        assert_eq!(proto::field_varint(&ri, 1), Some(uniq));
        assert_eq!(proto::field_varint(&ri, 3), Some(3));
        assert_eq!(proto::field_varint(&ri, 8), Some(3));
        assert_eq!(proto::field_varint(&ri, 9), Some(field));

        assert_eq!(pstate.wallet(17), 10_000);
        assert_eq!(pstate.intel.total_coin_earned, 10_000);

        // Persisted after relog: 23400 risk snapshot + completed object.
        let reloaded = crate::encounter_rewards::load_store(&dir, account);
        assert_eq!(reloaded.risk.current(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now), 290);
        let snap = reloaded
            .risk
            .snapshot(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now);
        assert_eq!(snap.risk_value, 290);
        assert_eq!(snap.risk_capacity, 300);
        assert_eq!(snap.full_recover_time, 1_797_945_454);
        assert_eq!(reloaded.objects[0].status, 3);
        assert!(reloaded.objects[0].rewarded);

        // Duplicate 20102: completed echo, no second charge/grant.
        extra.clear();
        post_reply.clear();
        let dup = encounter_reward_operate(
            &dir,
            account,
            uniq,
            1,
            now + 5,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            3,
        );
        let (_, dbody) = dup.expect("duplicate returns completed object");
        let df = proto::parse_fields(&dbody);
        let di = proto::parse_fields(proto::field_bytes(&df, 2).unwrap());
        assert_eq!(proto::field_varint(&di, 3), Some(3));
        assert!(extra.is_empty() && post_reply.is_empty());
        assert_eq!(pstate.wallet(17), 10_000);
        assert_eq!(pstate.intel.total_coin_earned, 10_000);
        assert_eq!(
            crate::encounter_rewards::load_store(&dir, account)
                .risk
                .current(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now),
            290
        );

        // Non-encounter uniq returns None so the generic handler runs.
        assert!(encounter_reward_operate(
            &dir,
            account,
            42,
            1,
            now,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            4,
        )
        .is_none());
    }

    #[test]
    fn encounter_reward_insufficient_risk_rejects_without_charge() {
        let dir = encounter_test_dir("enc_insufficient");
        let account = "gw_enc_low";
        let field = 100_100_102u64;
        let body = official_expose_leave_fields(1, field);
        let f = proto::parse_fields(&body);
        let (_, ntf) = expose_encounter_spawn(&dir, account, &f, 1, 1, field, 1)
            .expect("spawn");
        let nf = proto::parse_fields(&ntf);
        let item = proto::parse_fields(proto::field_bytes(&nf, 2).unwrap());
        let uniq = proto::field_varint(&item, 1).unwrap();

        // Deplete intel risk below the configured cost (10) and persist.
        let now = 1_000u64;
        let mut store = crate::encounter_rewards::load_store(&dir, account);
        store.risk.value = 5;
        store.risk.updated_at = now;
        crate::encounter_rewards::save_store(&dir, account, &store);

        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut pstate = crate::progression::State::default();
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut post_reply: Vec<(u32, Vec<u8>)> = Vec::new();
        let (cmd, rbody) = encounter_reward_operate(
            &dir,
            account,
            uniq,
            1,
            now,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            2,
        )
        .expect("rejected claim still replies");
        assert_eq!(cmd, proto::CMD_SC_COLLECTION_OPERATE);
        let rf = proto::parse_fields(&rbody);
        let ri = proto::parse_fields(proto::field_bytes(&rf, 2).expect("collection item"));
        assert_eq!(proto::field_varint(&ri, 1), Some(uniq));
        assert_eq!(proto::field_varint(&ri, 3), Some(1), "stays collectable");
        assert!(extra.is_empty() && post_reply.is_empty());
        assert_eq!(pstate.wallet(17), 0);
        assert_eq!(pstate.intel.total_coin_earned, 0);
        assert!(items.is_empty());

        let after = crate::encounter_rewards::load_store(&dir, account);
        assert_eq!(after.risk.current(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now), 5);
        assert_eq!(after.objects[0].status, 1);
        assert!(!after.objects[0].rewarded);
    }

    #[test]
    fn encounter_reward_save_failure_emits_no_success_and_retries_once() {
        use crate::progression::BundleFault;
        let dir = encounter_test_dir("enc_save_fail");
        let account = "gw_enc_fail";
        let field = 100_100_102u64;
        let body = official_expose_leave_fields(1, field);
        let f = proto::parse_fields(&body);
        let (_, ntf) = expose_encounter_spawn(&dir, account, &f, 1, 1, field, 1)
            .expect("spawn");
        let nf = proto::parse_fields(&ntf);
        let item = proto::parse_fields(proto::field_bytes(&nf, 2).unwrap());
        let uniq = proto::field_varint(&item, 1).unwrap();

        let now = 1_797_931_054u64;
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut pstate = crate::progression::State::default();
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut post_reply: Vec<(u32, Vec<u8>)> = Vec::new();

        // Fail the progression-state write inside the claim bundle: no
        // success frames, no runtime mutation, and clean on-disk state.
        let state_name = crate::progression::state_file(&dir, account)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap()
            .to_string();
        let point = format!("file:{state_name}");
        crate::progression::set_bundle_test_hook(Some(Box::new(move |p| {
            if p == point {
                Some(BundleFault::Fail)
            } else {
                None
            }
        })));
        let (cmd, rbody) = encounter_reward_operate(
            &dir,
            account,
            uniq,
            1,
            now,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            2,
        )
        .expect("failed claim returns a non-success reply");
        crate::progression::set_bundle_test_hook(None);
        assert_eq!(cmd, proto::CMD_SC_COLLECTION_OPERATE);
        let rf = proto::parse_fields(&rbody);
        let ri = proto::parse_fields(proto::field_bytes(&rf, 2).expect("collection item"));
        assert_eq!(proto::field_varint(&ri, 3), Some(1), "still collectable");
        assert!(extra.is_empty(), "failed save must not queue reward frames");
        assert!(post_reply.is_empty(), "failed save must not queue post-reply frames");
        assert_eq!(pstate.wallet(17), 0);
        assert_eq!(pstate.intel.total_coin_earned, 0);
        assert!(items.is_empty());
        assert!(
            !crate::progression::bundle_journal_path(&dir, account).exists(),
            "ordinary failure rolls back and removes journal"
        );
        let still = crate::encounter_rewards::load_store(&dir, account);
        assert_eq!(still.objects[0].status, 1);
        assert!(!still.objects[0].rewarded);
        assert_eq!(
            still.risk.current(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now),
            300
        );
        assert!(
            !crate::progression::state_file(&dir, account).exists(),
            "rollback removed fresh progression file that did not exist before"
        );

        // Retry succeeds exactly once with full frames and persisted effects.
        let (cmd, rbody) = encounter_reward_operate(
            &dir,
            account,
            uniq,
            1,
            now,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            3,
        )
        .expect("retry claim applied");
        assert_eq!(cmd, proto::CMD_SC_COLLECTION_OPERATE);
        let rf = proto::parse_fields(&rbody);
        let ri = proto::parse_fields(proto::field_bytes(&rf, 2).unwrap());
        assert_eq!(proto::field_varint(&ri, 3), Some(3));
        let cmds: Vec<u32> = extra.iter().map(|(c, _)| *c).collect();
        assert_eq!(&cmds[..3], &[23402, 10404, 10217]);
        assert_eq!(
            post_reply.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            vec![23409]
        );
        assert_eq!(pstate.wallet(17), 10_000);
        assert_eq!(pstate.intel.total_coin_earned, 10_000);
        let persisted =
            crate::progression::State::load(&dir, account).expect("progression persisted");
        assert_eq!(persisted.wallet(17), 10_000);
        assert_eq!(persisted.intel.total_coin_earned, 10_000);
        let after = crate::encounter_rewards::load_store(&dir, account);
        assert_eq!(after.objects[0].status, 3);
        assert!(after.objects[0].rewarded);
        assert_eq!(
            after.risk.current(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now),
            290
        );

        // Duplicate 20102 after persistence: completed echo, no extra frames,
        // no second wallet grant or risk charge.
        extra.clear();
        post_reply.clear();
        let (cmd, dbody) = encounter_reward_operate(
            &dir,
            account,
            uniq,
            1,
            now + 5,
            &mut items,
            &mut pstate,
            &mut roster,
            &mut extra,
            &mut post_reply,
            1,
            4,
        )
        .expect("duplicate returns completed object");
        assert_eq!(cmd, proto::CMD_SC_COLLECTION_OPERATE);
        let df = proto::parse_fields(&dbody);
        let di = proto::parse_fields(proto::field_bytes(&df, 2).unwrap());
        assert_eq!(proto::field_varint(&di, 3), Some(3));
        assert!(extra.is_empty() && post_reply.is_empty());
        assert_eq!(pstate.wallet(17), 10_000);
        assert_eq!(pstate.intel.total_coin_earned, 10_000);
        assert_eq!(
            crate::encounter_rewards::load_store(&dir, account)
                .risk
                .current(&crate::encounter_rewards::IntelRiskConfig::load(&dir), now),
            290
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ach_complete_frames(extra: &[(u32, Vec<u8>)]) -> usize {
        extra
            .iter()
            .filter(|(c, _)| *c == proto::CMD_SC_ACHIEVEMENT_COMPLETE)
            .count()
    }

    fn daily_progress(st: &crate::progression::State, subtype: u32) -> u32 {
        if st.activity.daily.day_key != crate::systems::day_key() {
            return 0;
        }
        st.activity
            .daily
            .progress
            .get(&subtype.to_string())
            .copied()
            .unwrap_or(0)
    }

    #[test]
    fn container_child_pickup_counts_once_for_achievement_43_and_daily_25() {
        init_fixture();
        let dir = test_dir("container_child");
        let account = "gw_child";
        let mut items = Vec::new();
        let mut pstate = crate::progression::State::default();
        let mut roster = Vec::new();
        let mut wallet = 0u64;
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut extra = Vec::new();

        // Opening/spawning the container is not a pickup: no counts, no frames.
        let r = collection_operate(
            &dir, account, 5000, 1, 1000, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 1,
        );
        assert!(r.is_some());
        assert_eq!(ach.progress.get(&9001).copied().unwrap_or(0), 0);
        assert!(!ach.completed.contains(&9001));
        assert_eq!(ach_complete_frames(&extra), 0);
        assert_eq!(daily_progress(&pstate, 25), 0);

        let cst = load_collect_state(&dir, account);
        let child = cst
            .items
            .iter()
            .find(|it| it.from_id == 5000 && it.status < 2)
            .cloned()
            .expect("container should spawn an active child");
        assert_eq!(child.block, 777000);

        // Picking up the spawned child advances both achievement 43 and daily 25.
        extra.clear();
        let r = collection_operate(
            &dir, account, child.uniq, 1, 1001, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 2,
        );
        assert_eq!(r.map(|(c, _)| c), Some(proto::CMD_SC_COLLECTION_OPERATE));
        assert_eq!(ach.progress.get(&9001).copied(), Some(1));
        assert!(ach.completed.contains(&9001));
        assert_eq!(ach_complete_frames(&extra), 1);
        assert_eq!(daily_progress(&pstate, 25), 1);
        assert_eq!(pstate.activity.daily.day_key, crate::systems::day_key());

        // The achievement event is persisted for the account.
        let saved = std::fs::read(dir.join(format!("ach_{account}.json"))).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(v["progress"]["9001"], 1);
        assert!(v["completed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x.as_u64() == Some(9001)));

        // Re-operating an already collected child (status >= 2) early-returns and
        // does not double-count or emit another completion frame.
        extra.clear();
        let r = collection_operate(
            &dir, account, child.uniq, 1, 1002, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 3,
        );
        assert!(r.is_some());
        assert_eq!(ach.progress.get(&9001).copied(), Some(1));
        assert_eq!(ach_complete_frames(&extra), 0);
        assert_eq!(daily_progress(&pstate, 25), 1);
        let after = load_collect_state(&dir, account);
        let stored = after.items.iter().find(|it| it.uniq == child.uniq).unwrap();
        assert!(stored.status >= 2);
    }

    #[test]
    fn direct_world_pickup_counts_and_locked_object_does_not() {
        init_fixture();
        let dir = test_dir("direct_locked");

        // Direct-world pickup still counts once for achievement 43.
        let account = "gw_direct";
        let mut items = Vec::new();
        let mut pstate = crate::progression::State::default();
        let mut roster = Vec::new();
        let mut wallet = 0u64;
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut extra = Vec::new();
        let r = collection_operate(
            &dir, account, 6000, 1, 2000, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 1,
        );
        assert_eq!(r.map(|(c, _)| c), Some(proto::CMD_SC_COLLECTION_OPERATE));
        assert_eq!(ach.progress.get(&9002).copied(), Some(1));
        assert!(ach.completed.contains(&9002));
        assert_eq!(ach_complete_frames(&extra), 1);

        extra.clear();
        let _ = collection_operate(
            &dir, account, 6000, 1, 2001, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 2,
        );
        assert_eq!(ach.progress.get(&9002).copied(), Some(1));
        assert_eq!(ach_complete_frames(&extra), 0);

        // A battle-locked world object fails before any collection event.
        let locked_account = "gw_locked";
        let mut locked_items = Vec::new();
        let mut locked_pstate = crate::progression::State::default();
        let mut locked_roster = Vec::new();
        let mut locked_wallet = 0u64;
        let mut locked_ach = crate::achievements::State::load(&dir, locked_account);
        let mut locked_extra = Vec::new();
        let r = collection_operate(
            &dir, locked_account, 6001, 1, 2002, &mut locked_items, &mut locked_pstate,
            &mut locked_roster, &mut locked_wallet, &mut locked_ach, &mut locked_extra, 3,
        );
        assert!(r.is_some());
        assert_eq!(locked_ach.progress.get(&9002).copied().unwrap_or(0), 0);
        assert!(!locked_ach.completed.contains(&9002));
        assert_eq!(ach_complete_frames(&locked_extra), 0);
        assert_eq!(daily_progress(&locked_pstate, 25), 0);
        assert!(!dir.join(format!("ach_{locked_account}.json")).exists());
    }

    #[test]
    fn unfinished_resettable_container_does_not_count() {
        init_fixture();
        let dir = test_dir("resettable");
        let account = "gw_reset";
        let mut items = Vec::new();
        let mut pstate = crate::progression::State::default();
        let mut roster = Vec::new();
        let mut wallet = 0u64;
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut extra = Vec::new();

        let _ = collection_operate(
            &dir, account, 5001, 1, 3000, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 1,
        );
        assert_eq!(ach.progress.get(&9003).copied().unwrap_or(0), 0);
        assert!(!ach.completed.contains(&9003));
        assert_eq!(ach_complete_frames(&extra), 0);
        assert_eq!(daily_progress(&pstate, 25), 0);

        // Operating the parent while children are still active is rejected
        // without counting the container as a pickup.
        extra.clear();
        let r = collection_operate(
            &dir, account, 5001, 1, 3001, &mut items, &mut pstate, &mut roster,
            &mut wallet, &mut ach, &mut extra, 2,
        );
        assert!(r.is_some());
        assert_eq!(ach.progress.get(&9003).copied().unwrap_or(0), 0);
        assert!(!ach.completed.contains(&9003));
        assert_eq!(ach_complete_frames(&extra), 0);
        assert_eq!(daily_progress(&pstate, 25), 0);
    }
}

#[cfg(test)]
mod expose_daily_tests {
    use super::*;

    fn subtype_progress(st: &crate::progression::State, subtype: u32) -> u32 {
        if st.activity.daily.day_key != crate::systems::day_key() {
            return 0;
        }
        st.activity
            .daily
            .progress
            .get(&subtype.to_string())
            .copied()
            .unwrap_or(0)
    }

    #[test]
    fn expose_victory_advances_count_and_daily_33() {
        let mut pstate = crate::progression::State::default();
        assert_eq!(record_expose_victory(&mut pstate, 4242), 1);
        assert_eq!(pstate.expose_counts.get(&4242).copied(), Some(1));
        assert_eq!(subtype_progress(&pstate, 33), 1);
        assert_eq!(pstate.activity.daily.day_key, crate::systems::day_key());

        assert_eq!(record_expose_victory(&mut pstate, 4242), 2);
        assert_eq!(pstate.expose_counts.get(&4242).copied(), Some(2));
        assert_eq!(subtype_progress(&pstate, 33), 2);

        // A different block owns its own expose count but still advances the
        // daily mission once per victory.
        assert_eq!(record_expose_victory(&mut pstate, 5151), 1);
        assert_eq!(pstate.expose_counts.get(&5151).copied(), Some(1));
        assert_eq!(subtype_progress(&pstate, 33), 3);

        // event_add applies daily rollover: stale-day progress is reset before
        // subtype 33 increments for today.
        pstate.activity.daily.day_key = "2000-01-01".to_string();
        pstate.activity.daily.progress.insert("33".to_string(), 7);
        assert_eq!(record_expose_victory(&mut pstate, 4242), 3);
        assert_eq!(pstate.activity.daily.day_key, crate::systems::day_key());
        assert_eq!(subtype_progress(&pstate, 33), 1);
    }
}

#[cfg(test)]
mod achievement_reconcile_tests {
    use super::*;
    use crate::achievements::{Def, Engine, State};
    use std::sync::Once;

    static TABLES: Once = Once::new();

    fn ensure_gameplay_tables() {
        TABLES.call_once(|| {
            if crate::systems::tables().is_none() {
                let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
                assert!(crate::systems::init(&root), "gameplay tables failed to load");
            }
        });
    }

    fn def(id: u32, subtype: u32, need: u32, args: &[&str]) -> Def {
        Def {
            id,
            group: 0,
            subtype,
            need,
            args: args.iter().map(|s| s.to_string()).collect(),
            vis: 1,
            rewards: vec![],
        }
    }

    fn engine() -> Engine {
        Engine {
            defs: vec![
                def(20104, 68, 10, &["1001"]),
                def(20105, 68, 5, &["1002"]),
                def(50115, 129, 1, &["10011"]),
                def(50116, 129, 1, &["10021"]),
                def(50113, 154, 1, &["0"]),
                def(50114, 154, 6, &["0"]),
                def(30306, 137, 1, &["0"]),
                def(30307, 137, 3, &["0"]),
                def(30308, 137, 1, &["9"]),
            ],
        }
    }

    fn progress(ach: &State, id: u32) -> u32 {
        ach.progress.get(&id).copied().unwrap_or(0)
    }

    #[test]
    fn reconciles_68_129_154_137_with_caps_and_done_ids() {
        ensure_gameplay_tables();
        let ae = engine();
        let chars: HashMap<u64, (u32, u32)> = HashMap::new();
        let mut ach = State {
            progress: HashMap::new(),
            completed: std::collections::HashSet::new(),
            claimed: std::collections::HashSet::new(),
            claimed_groups: std::collections::HashSet::new(),
            finish_time: HashMap::new(),
        };
        let mut pstate = crate::progression::State::default();
        pstate.urban_memory_level = 4;
        pstate.house.owned = vec![1001, 1002];
        // Duplicate constellation points count once per constellation.
        pstate.constellation.activated.insert("c1".to_string(), vec![100, 100, 200]);
        // Node 1001 level 1 attains world-skill row 10011.
        pstate.world_skill.node_levels.insert("1001".to_string(), 1);

        let done = reconcile_with(&ae, &mut ach, &chars, &pstate);
        let mut sorted = done.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![30306, 50113, 50115]);
        assert_eq!(progress(&ach, 20104), 4);
        assert_eq!(progress(&ach, 50114), 2);
        assert_eq!(progress(&ach, 30307), 2);
        // Non-attained world-skill row, unmatched args and legacy no-show stay untouched.
        assert_eq!(progress(&ach, 50116), 0);
        assert!(!ach.completed.contains(&50116));
        assert!(!ach.progress.contains_key(&20105));
        assert!(!ach.progress.contains_key(&30308));

        // Re-running with unchanged state is idempotent.
        assert!(reconcile_with(&ae, &mut ach, &chars, &pstate).is_empty());
        assert_eq!(progress(&ach, 50114), 2);

        // Raise all four sources above their targets; progress caps at need.
        pstate.urban_memory_level = 12;
        pstate.house.owned = vec![1001, 1002, 1003, 1004, 1005];
        pstate
            .constellation
            .activated
            .insert("c2".to_string(), vec![300, 400, 400, 500, 600]);
        pstate.world_skill.node_levels.insert("1002".to_string(), 1);

        let done = reconcile_with(&ae, &mut ach, &chars, &pstate);
        let mut sorted = done.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![20104, 30307, 50114, 50116]);
        assert_eq!(progress(&ach, 20104), 10);
        assert_eq!(progress(&ach, 50114), 6);
        assert_eq!(progress(&ach, 30307), 3);
        for id in [20104, 30307, 50114, 50116] {
            assert!(ach.completed.contains(&id), "achievement {id} should complete");
        }
    }
}

#[cfg(test)]
mod task_get_handler_tests {
    use super::*;

    fn engine() -> TaskEngine {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        TaskEngine::load(&root).expect("data/tasks.json must load")
    }

    fn side_state(engine: &TaskEngine) -> crate::progression::State {
        let mut pstate = crate::progression::State::default();
        let ts = TaskState::start(&engine.tables, 31017).expect("side task 31017");
        pstate.side_tasks.insert(
            "31017".to_string(),
            crate::progression::SideTask::from_state(&ts),
        );
        pstate
    }

    fn task_entries(body: &[u8]) -> Vec<Vec<u8>> {
        proto::parse_fields(body)
            .iter()
            .filter_map(|f| match f {
                proto::Field::Bytes(2, entry) => {
                    let ef = proto::parse_fields(entry);
                    Some(proto::field_bytes(&ef, 2).unwrap_or(&[]).to_vec())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn parses_all_repeated_task_get_entries() {
        let mut body = Vec::new();
        for (id, tt) in [(31017u64, 1u64), (31001, 1)] {
            let mut e = Vec::new();
            proto::put_varint_field(&mut e, 1, id);
            proto::put_varint_field(&mut e, 2, tt);
            proto::put_bytes_field(&mut body, 1, &e);
        }
        assert_eq!(
            parse_task_get_requests(&body),
            vec![(31017, 1), (31001, 1)]
        );
        // No requested entry keeps the legacy "active main task" request.
        assert_eq!(parse_task_get_requests(&[]), vec![(0, 0)]);
    }

    #[test]
    fn side_task_31017_returns_real_snapshot_not_empty_entry() {
        let engine = engine();
        let main = TaskState::start(&engine.tables, 31001).expect("main 31001");
        let pstate = side_state(&engine);
        let body = task_get_reply(&engine, Some(&main), &pstate, &[(31017, 1)]);
        let entries = task_entries(&body);
        assert_eq!(entries.len(), 1, "one task entry for the side task");
        let tf = proto::parse_fields(&entries[0]);
        assert_eq!(proto::field_varint(&tf, 1), Some(31017));
        assert_eq!(proto::field_varint(&tf, 2), Some(1));
        let step_b = proto::field_bytes(&tf, 3).expect("current_step");
        let sf = proto::parse_fields(step_b);
        assert_eq!(proto::field_varint(&sf, 1), Some(31017001));
        let acts: Vec<u64> = sf
            .iter()
            .filter_map(|f| match f {
                proto::Field::Bytes(2, b) => proto::field_varint(&proto::parse_fields(b), 1),
                _ => None,
            })
            .collect();
        assert_eq!(acts, vec![3101700100]);
    }

    #[test]
    fn unknown_or_type_mismatched_id_returns_empty_body() {
        let engine = engine();
        let main = TaskState::start(&engine.tables, 31001).expect("main 31001");
        let pstate = side_state(&engine);
        let unknown = task_get_reply(&engine, Some(&main), &pstate, &[(999999, 0)]);
        assert!(unknown.is_empty());
        assert_ne!(unknown, vec![0x12, 0x02, 0x12, 0x00]);
        let wrong_type = task_get_reply(&engine, Some(&main), &pstate, &[(31017, 2)]);
        assert!(wrong_type.is_empty());
        // A main task requested with a mismatched explicit type is not emitted.
        let main_wrong_type = task_get_reply(&engine, Some(&main), &pstate, &[(31001, 2)]);
        assert!(main_wrong_type.is_empty());
    }

    #[test]
    fn mixed_request_returns_only_found_tasks_in_request_order() {
        let engine = engine();
        let main = TaskState::start(&engine.tables, 31001).expect("main 31001");
        let pstate = side_state(&engine);
        let body = task_get_reply(
            &engine,
            Some(&main),
            &pstate,
            &[(31017, 0), (999999, 0), (0, 0)],
        );
        let entries = task_entries(&body);
        assert_eq!(entries.len(), 2);
        assert_eq!(proto::field_varint(&proto::parse_fields(&entries[0]), 1), Some(31017));
        assert_eq!(proto::field_varint(&proto::parse_fields(&entries[1]), 1), Some(31001));
        // Empty request defaults to the active main task when task_state is present.
        let default_body = task_get_reply(&engine, Some(&main), &pstate, &[(0, 0)]);
        let default_entries = task_entries(&default_body);
        assert_eq!(default_entries.len(), 1);
        assert_eq!(
            proto::field_varint(&proto::parse_fields(&default_entries[0]), 1),
            Some(31001)
        );
    }

    #[test]
    fn finished_task_is_pruned_from_tracked_tasks() {
        let mut pstate = crate::progression::State::default();
        pstate.tracked_tasks = vec![
            (11002, 1, proto::WORLD_MAP_ID),
            (31017, 1, proto::WORLD_MAP_ID),
        ];
        prune_tracked_finished(&mut pstate, 11002);
        assert_eq!(pstate.tracked_tasks, vec![(31017, 1, proto::WORLD_MAP_ID)]);
    }
}

#[cfg(test)]
mod map_entry_context_tests {
    use super::*;

    #[test]
    fn map_entry_context_uses_active_task_step_override_positions() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(engine) = TaskEngine::load(&root) else { return };
        let Some(map) = crate::tmp_teams::MapTmpTeams::load(&root) else { return };
        let map_id = 213_001_001_001u64;
        let steps = engine.tables.task(11004).expect("task 11004").steps.clone();
        let state_at = |step_id: u64| {
            let mut st = TaskState::start(&engine.tables, 11004).expect("task 11004");
            st.step_idx = steps
                .iter()
                .position(|s| s == &step_id.to_string())
                .expect("step in task 11004");
            st
        };
        let ctx = |st: &TaskState| {
            map_entry_effective_context(map_id, Some(&map), Some(&engine), Some(st))
        };
        // No task state / no engine falls back to default context 0.
        assert_eq!(
            map_entry_effective_context(map_id, Some(&map), Some(&engine), None),
            0
        );
        assert_eq!(map_entry_effective_context(map_id, Some(&map), None, None), 0);

        assert_eq!(ctx(&state_at(11004001)), 0);
        assert_eq!(ctx(&state_at(11004029)), 11004029);
        assert_eq!(ctx(&state_at(11004041)), 11004029);
        assert_eq!(ctx(&state_at(11004047)), 11004029);
        assert_eq!(ctx(&state_at(11004048)), 11004048);
        assert_eq!(ctx(&state_at(11004073)), 11004048);

        // The QA-001 resume step resolves to authored team 8 (3 members),
        // not the default map team 10 (1 member).
        let resume = state_at(11004041);
        let context = ctx(&resume);
        let (team_id, members, slot) = map.resolve(map_id, context, 1).expect("team 8");
        assert_eq!(team_id, 8);
        assert_eq!(slot, 1);
        assert_eq!(
            members,
            vec![(1008001, 1002), (1008002, 1004), (1008003, 1006)]
        );
    }
}

#[cfg(test)]
mod team_gem_tests {
    use super::*;

    const ROSTER: [u32; 4] = [1001, 1008, 1503, 1016];

    fn roster() -> Vec<u32> {
        ROSTER.to_vec()
    }

    fn base_members() -> Vec<TeamUpdateMember> {
        ROSTER
            .iter()
            .enumerate()
            .map(|(i, &cid)| ((i + 1) as u32, proto::owned_inst_id(cid), cid, Vec::new()))
            .collect()
    }

    fn g(slot: u32, item: u32, state: u32) -> proto::GemSlot {
        proto::GemSlot { slot, item_id: item, state }
    }

    fn build_team_update_body(members: &[TeamUpdateMember]) -> Vec<u8> {
        let mut td = Vec::new();
        proto::put_varint_field(&mut td, 1, 1); // team_id
        for (slot, inst, cid, gems) in members {
            let mut m = Vec::new();
            proto::put_varint_field(&mut m, 1, *slot as u64);
            proto::put_varint_field(&mut m, 2, *inst);
            proto::put_varint_field(&mut m, 3, *cid as u64);
            for gem in gems {
                let mut gm = Vec::new();
                proto::put_varint_field(&mut gm, 1, gem.slot as u64);
                proto::put_varint_field(&mut gm, 2, gem.item_id as u64);
                proto::put_varint_field(&mut gm, 3, gem.state as u64);
                proto::put_bytes_field(&mut m, 4, &gm);
            }
            proto::put_bytes_field(&mut td, 3, &m);
        }
        let mut body = Vec::new();
        proto::put_bytes_field(&mut body, 1, &td);
        body
    }

    fn tables() -> &'static crate::progression::Tables {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let _ = crate::progression::init(&root);
        crate::progression::tables().expect("data/progression.json must load")
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("tinsley-team-gems-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmp dir");
        dir
    }

    /// (member_slot, gem_itemid, gem_slot_id) from field 2 team_data of a
    /// 10109 reply (or field 4 team_data of a cur team by passing that bytes).
    fn team_data_gems(td: &[u8]) -> Vec<(u32, u32, u32)> {
        let tf = proto::parse_fields(td);
        let mut out = Vec::new();
        for f in &tf {
            let proto::Field::Bytes(3, mb) = f else { continue };
            let mf = proto::parse_fields(mb);
            let ms = proto::field_varint(&mf, 1).unwrap_or(0) as u32;
            for gf in &mf {
                let proto::Field::Bytes(4, gb) = gf else { continue };
                let g = proto::parse_fields(gb);
                out.push((
                    ms,
                    proto::field_varint(&g, 2).unwrap_or(0) as u32,
                    proto::field_varint(&g, 1).unwrap_or(0) as u32,
                ));
            }
        }
        out
    }

    fn reply_team_data(body: &[u8]) -> Vec<u8> {
        let outer = proto::parse_fields(body);
        proto::field_bytes(&outer, 2).expect("team_data").to_vec()
    }

    fn expect_gem_reject(gems: Vec<proto::GemSlot>, items: &[(u32, u32)], code: u32) {
        let tb = tables();
        let temp = tts::TempTeamState::default();
        let mut req = base_members();
        req[0].3 = gems;
        let parsed = parse_update_team_request(&build_team_update_body(&req));
        assert_eq!(
            apply_team_update_request(&parsed, &roster(), &temp, items, Some(tb)),
            Err(code)
        );
        let reply = proto::sc_character_update_team_result(code);
        let f = proto::parse_fields(&reply);
        assert_eq!(proto::field_varint(&f, 1), Some(code as u64));
        assert!(proto::field_bytes(&f, 2).is_none());
    }

    #[test]
    fn equip_21501028_persists_echoes_and_survives_reload_and_reconnect() {
        let tb = tables();
        let items = vec![(21_501_028u32, 1u32), (21_501_037, 1)];
        let temp = tts::TempTeamState::default();

        let mut req = base_members();
        req[0].3.push(g(1, 21_501_028, 1)); // member 1 / gem slot 1, state VALID
        let body = build_team_update_body(&req);
        let parsed = parse_update_team_request(&body);
        assert_eq!(parsed.len(), 4);
        let (team, gems) = apply_team_update_request(&parsed, &roster(), &temp, &items, Some(tb))
            .expect("valid equip must be accepted");
        assert_eq!(team.len(), 4);
        assert_eq!(
            gems.get(&proto::owned_inst_id(1001)),
            Some(&vec![proto::GemSlot { slot: 1, item_id: 21_501_028, state: 1 }])
        );
        assert_eq!(gems.len(), 1, "other members carry no gems");

        // 10109 reply echoes gem_slots on member 1 only, result 0.
        let reply = proto::sc_character_update_team_with_gems(&team, 1, &gems);
        let outer = proto::parse_fields(&reply);
        assert_eq!(proto::field_varint(&outer, 1).unwrap_or(0), 0);
        let td = reply_team_data(&reply);
        assert_eq!(team_data_gems(&td), vec![(1, 21_501_028, 1)]);

        // Persisted in progress_<account>_team.json and reloaded with gems.
        let dir = tmp_dir("equip");
        save_team(&dir, "acct", &team, 1, &gems);
        let (lteam, lslot, lgems) = load_team(&dir, "acct").expect("saved team");
        assert_eq!(lteam, team);
        assert_eq!(lslot, 1);
        assert_eq!(lgems, gems);

        // Reconnect starts with empty in-memory team; refresh_team loads gems.
        let mut rteam = Vec::new();
        let mut rslot = 0u32;
        let mut rgems = proto::TeamGems::new();
        refresh_team(&mut rteam, &mut rslot, &mut rgems, &roster(), &dir, "acct", 1);
        assert_eq!(rteam, team);
        assert_eq!(rslot, 1);
        assert_eq!(rgems, gems);

        // 10121 teams list + cur_team and 10150 cur_team echo the gem.
        let pstate = crate::progression::State::default();
        let teams_body = sc_character_teams_body_with_gems(&pstate, &rteam, rslot, &rgems);
        let tf = proto::parse_fields(&teams_body);
        let listed = proto::field_bytes(&tf, 2).expect("10121 teams#2");
        assert_eq!(team_data_gems(listed), vec![(1, 21_501_028, 1)]);
        let cur = proto::field_bytes(&tf, 3).expect("10121 cur#3");
        let cf = proto::parse_fields(cur);
        let ctd = proto::field_bytes(&cf, 4).expect("cur team_data#4");
        assert_eq!(team_data_gems(ctd), vec![(1, 21_501_028, 1)]);

        let cur_body = sc_character_cur_team_body_with_gems(&pstate, &rteam, rslot, &rgems);
        let cbf = proto::parse_fields(&cur_body);
        let cur2 = proto::field_bytes(&cbf, 2).expect("10150 cur#2");
        let c2f = proto::parse_fields(cur2);
        let c2td = proto::field_bytes(&c2f, 4).expect("cur team_data#4");
        assert_eq!(team_data_gems(c2td), vec![(1, 21_501_028, 1)]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn absent_gem_slots_clears_previous_gems() {
        let tb = tables();
        let items = vec![(21_501_028u32, 1u32)];
        let temp = tts::TempTeamState::default();

        let mut req = base_members();
        req[0].3.push(g(1, 21_501_028, 1));
        let (team, gems) =
            apply_team_update_request(&parse_update_team_request(&build_team_update_body(&req)), &roster(), &temp, &items, Some(tb))
                .expect("equip");
        assert!(!gems.is_empty());

        // Client sends a full team snapshot; MakeCS_TeamDataMsg omits gem_slots
        // for members with no gem_itemid > 0 -> stored gems are cleared.
        let req2 = base_members();
        let (team2, gems2) =
            apply_team_update_request(&parse_update_team_request(&build_team_update_body(&req2)), &roster(), &temp, &items, Some(tb))
                .expect("clear");
        assert_eq!(team2, team);
        assert!(gems2.is_empty());
        let reply = proto::sc_character_update_team_with_gems(&team2, 1, &gems2);
        assert!(team_data_gems(&reply_team_data(&reply)).is_empty());
        // Gemless reply is byte-identical to the legacy builder.
        assert_eq!(reply, proto::sc_character_update_team(&team2, 1));
    }

    #[test]
    fn rejects_unowned_gem_duplicate_slot_bad_slot_bad_state_unknown_and_duplicate_gem() {
        // 1119 GEM_NOT_OWNED: item exists in progression but bag has none.
        expect_gem_reject(vec![g(1, 21_501_028, 1)], &[], TEAM_ERR_GEM_NOT_OWNED);
        // 1122 GEM_NOT_EXIST: not an authored item.
        expect_gem_reject(
            vec![g(1, 99_999_999, 1)],
            &[(99_999_999, 1)],
            TEAM_ERR_GEM_NOT_EXIST,
        );
        // 1124 GEM_SIZE: duplicate slot in the same member, slot 0 and slot 4.
        expect_gem_reject(
            vec![g(1, 21_501_028, 1), g(1, 21_501_037, 1)],
            &[(21_501_028, 1), (21_501_037, 1)],
            TEAM_ERR_GEM_SIZE,
        );
        expect_gem_reject(vec![g(0, 21_501_028, 1)], &[(21_501_028, 1)], TEAM_ERR_GEM_SIZE);
        expect_gem_reject(vec![g(4, 21_501_028, 1)], &[(21_501_028, 1)], TEAM_ERR_GEM_SIZE);
        // 1125 GEM_STATE: EMPTY(0) with an item or out of enum range.
        expect_gem_reject(vec![g(1, 21_501_028, 0)], &[(21_501_028, 1)], TEAM_ERR_GEM_STATE);
        expect_gem_reject(vec![g(1, 21_501_028, 3)], &[(21_501_028, 1)], TEAM_ERR_GEM_STATE);

        // 1120 GEM_DUPLICATE: same gem on two members of the team.
        let tb = tables();
        let temp = tts::TempTeamState::default();
        let items = vec![(21_501_028u32, 1u32)];
        let mut req = base_members();
        req[0].3.push(g(1, 21_501_028, 1));
        req[1].3.push(g(1, 21_501_028, 1));
        let parsed = parse_update_team_request(&build_team_update_body(&req));
        assert_eq!(
            apply_team_update_request(&parsed, &roster(), &temp, &items, Some(tb)),
            Err(TEAM_ERR_GEM_DUPLICATE)
        );

        // 1110 CANNOT_MODIFY: member not owned by roster -> team edit rejected.
        let mut bad_team = base_members();
        bad_team[0].2 = 9999;
        let parsed = parse_update_team_request(&build_team_update_body(&bad_team));
        assert_eq!(
            apply_team_update_request(&parsed, &roster(), &temp, &items, Some(tb)),
            Err(TEAM_ERR_CANNOT_MODIFY)
        );
    }

    #[test]
    fn rejected_request_does_not_mutate_existing_team_or_gems() {
        let tb = tables();
        let temp = tts::TempTeamState::default();
        let items = vec![(21_501_028u32, 1u32)];

        let mut req = base_members();
        req[0].3.push(g(1, 21_501_028, 1));
        let (mut team, mut gems) =
            apply_team_update_request(&parse_update_team_request(&build_team_update_body(&req)), &roster(), &temp, &items, Some(tb))
                .expect("equip");
        let team_before = team.clone();
        let gems_before = gems.clone();

        // Rejection returns Err before the handler assigns team/team_gems.
        let mut bad = base_members();
        bad[0].3.push(g(1, 21_501_037, 1)); // unowned
        let res = apply_team_update_request(&parse_update_team_request(&build_team_update_body(&bad)), &roster(), &temp, &items, Some(tb));
        assert_eq!(res, Err(TEAM_ERR_GEM_NOT_OWNED));
        if res.is_ok() {
            // unreachable; keeps the assertion that nothing follows Err
            team.clear();
            gems.clear();
        }
        assert_eq!(team, team_before);
        assert_eq!(gems, gems_before);
    }

    #[test]
    fn legacy_team_file_loads_gemless_and_gemless_save_keeps_old_shape() {
        let dir = tmp_dir("legacy");
        let inst = proto::owned_inst_id(1001);
        let raw = serde_json::json!({"slot": 1, "members": [[inst, 1001], [1008, 1008]]});
        std::fs::write(team_file(&dir, "acct"), serde_json::to_vec(&raw).unwrap()).unwrap();
        let (team, slot, gems) = load_team(&dir, "acct").expect("legacy save");
        assert_eq!(team, vec![(inst, 1001), (proto::owned_inst_id(1008), 1008)]);
        assert_eq!(slot, 1);
        assert!(gems.is_empty(), "legacy members default to no gems");

        // Saving a gemless team keeps the two-element member arrays.
        save_team(&dir, "fresh", &team, 2, &proto::TeamGems::new());
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(team_file(&dir, "fresh")).unwrap()).unwrap();
        assert_eq!(saved["slot"], 2);
        let arr = saved["members"][0].as_array().unwrap();
        assert_eq!(arr.len(), 2, "gemless member array stays [inst, cid]");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod blueprint_integration_tests {
    use super::*;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("tinsley-blueprint-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmp dir");
        dir
    }

    fn tables() -> &'static crate::progression::Tables {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let _ = crate::progression::init(&root);
        crate::progression::tables().expect("data/progression.json must load")
    }

    fn now_ms() -> i64 {
        unix_ms() as i64
    }

    fn write_admin_mail_file(dir: &std::path::Path, v: &serde_json::Value) {
        let bp = dir.join("blueprint");
        std::fs::create_dir_all(&bp).unwrap();
        std::fs::write(bp.join("mail.json"), serde_json::to_vec(v).unwrap()).unwrap();
    }

    fn admin_mail_json(now: i64) -> serde_json::Value {
        serde_json::json!({
            "schema": 1,
            "next_id": 1005,
            "mails": [
                {
                    "mail_id": 1001,
                    "account": "tester5",
                    "subject": "Targeted Hello",
                    "body": "Only for tester5",
                    "sender": "Blueprint",
                    "attachments": [{"item_id": 770002, "count": 100}],
                    "created_at_ms": now - 5000,
                    "expires_at_ms": null,
                    "created_by": "owner",
                    "batch_id": "b1"
                },
                {
                    "mail_id": 1002,
                    "account": "*",
                    "subject": "Broadcast Notice",
                    "body": "Server wide",
                    "sender": "GM Team",
                    "attachments": [{"item_id": 770002, "count": 5}],
                    "created_at_ms": now - 4000,
                    "expires_at_ms": now + 3_600_000,
                    "created_by": "owner",
                    "batch_id": "b1"
                },
                {
                    "mail_id": 1003,
                    "account": "tester5",
                    "subject": "Expired Reward",
                    "body": "Too late",
                    "sender": "Blueprint",
                    "attachments": [{"item_id": 770002, "count": 7}],
                    "created_at_ms": now - 20_000,
                    "expires_at_ms": now - 1000,
                    "created_by": "owner",
                    "batch_id": "b2"
                },
                {
                    "mail_id": 1004,
                    "account": "someone_else",
                    "subject": "Other Player",
                    "body": "Not for tester5",
                    "sender": "Blueprint",
                    "attachments": [{"item_id": 770002, "count": 1}],
                    "created_at_ms": now - 3000,
                    "expires_at_ms": null,
                    "created_by": "owner",
                    "batch_id": "b3"
                }
            ]
        })
    }

    #[test]
    fn admin_mail_accepts_blueprint_string_item_ids() {
        // Blueprint serializes MailAttachment.item_id as a JSON string, while
        // older fixtures use a number; the gateway must accept both.
        let now = now_ms();
        let mut v = admin_mail_json(now);
        v["mails"][0]["attachments"] = serde_json::json!([{"item_id": "770002", "count": 3}]);
        let parsed = parse_admin_mail_json(&serde_json::to_vec(&v).unwrap()).expect("parse");
        let m = parsed
            .mails
            .iter()
            .find(|m| m.mail_id == 1001)
            .expect("mail 1001");
        assert_eq!(m.attachments, vec![(770_002, 3)]);
        let parsed_num = parse_admin_mail_json(&serde_json::to_vec(&admin_mail_json(now)).unwrap()).expect("parse numeric");
        let m_num = parsed_num
            .mails
            .iter()
            .find(|m| m.mail_id == 1001)
            .expect("mail 1001");
        assert_eq!(m_num.attachments, vec![(770_002, 100)]);
    }

    #[test]
    fn admin_mail_list_applies_targeting_expiry_and_deletion() {
        let dir = tmp_dir("mail_list");
        write_admin_mail_file(&dir, &admin_mail_json(now_ms()));
        let account = "tester5";
        // Schema 1 wildcard 1002 is delivered only to accounts that already
        // recorded it in delivered/claimed (established legacy recipients).
        let mut st = MailState::default();
        st.delivered.push(1002);
        save_mail_state(&dir, account, &st);
        let list = mail_available(&dir, account, &st);
        let ids: Vec<u64> = list.iter().map(|m| m.id).collect();
        // static ids 1..7 in order, then targeted 1001 + legacy broadcast 1002
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6, 7, 1001, 1002]);

        // static mailbox content/order is byte-for-byte the legacy mailbox()
        for (item, (id, items, title, body)) in list.iter().take(7).zip(mailbox().into_iter()) {
            assert_eq!(item.id, id);
            assert_eq!(item.items.as_slice(), items);
            assert_eq!(item.title, title);
            assert_eq!(item.body, body);
            assert_eq!(item.sender, "Operations Team");
            assert_eq!(item.sent_at_secs, 1_797_386_400);
            assert_eq!(item.expires_at_secs, 4_102_444_800);
        }

        let targeted = list.iter().find(|m| m.id == 1001).expect("targeted mail");
        assert_eq!(targeted.title, "Targeted Hello");
        assert_eq!(targeted.body, "Only for tester5");
        assert_eq!(targeted.sender, "Blueprint");
        assert_eq!(targeted.items, vec![(770_002, 100)]);
        let bcast = list.iter().find(|m| m.id == 1002).expect("broadcast mail");
        assert_eq!(bcast.title, "Broadcast Notice");
        assert_eq!(bcast.body, "Server wide");
        assert_eq!(bcast.sender, "GM Team");
        assert_eq!(bcast.items, vec![(770_002, 5)]);
        // expired (1003) and other-account (1004) mails are hidden
        assert!(!ids.contains(&1003));
        assert!(!ids.contains(&1004));

        // a fresh account does not receive the schema 1 wildcard row
        let fresh_other: Vec<u64> = mail_available(&dir, "tester6", &MailState::default())
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(fresh_other, vec![1, 2, 3, 4, 5, 6, 7]);
        // an established legacy recipient keeps seeing the broadcast
        let mut other_st = MailState::default();
        other_st.delivered.push(1002);
        let other: Vec<u64> = mail_available(&dir, "tester6", &other_st)
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(other, vec![1, 2, 3, 4, 5, 6, 7, 1002]);

        // deleting hides the mail for that account only
        st.deleted.push(1002);
        save_mail_state(&dir, account, &st);
        let ids_after: Vec<u64> = mail_available(&dir, account, &st).iter().map(|m| m.id).collect();
        assert!(!ids_after.contains(&1002));
        assert!(ids_after.contains(&1001));
        // broadcast mail stays available for another legacy recipient
        let other_after: Vec<u64> = mail_available(&dir, "tester6", &other_st)
            .iter()
            .map(|m| m.id)
            .collect();
        assert!(other_after.contains(&1002));

        // red-dot helpers include active admin mails, not expired ones
        assert!(mail_has_claimable(&dir, account));
        let unclaimed = mail_unclaimed_ids(&dir, account);
        assert!(unclaimed.contains(&1001));
        assert!(!unclaimed.contains(&1002), "deleted broadcast is filtered");
        assert!(!unclaimed.contains(&1003));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn admin_mail_claim_once_persists_and_recv_all_lists_admin_ids() {
        let _tb = tables();
        let dir = tmp_dir("mail_claim");
        write_admin_mail_file(&dir, &admin_mail_json(now_ms()));
        let account = "tester5";
        let mut st = MailState::default();
        // Schema 1 wildcard 1002 is eligible only for accounts that already
        // recorded the id (legacy recipient).
        st.delivered.push(1002);
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut wallet = 0u64;
        let mut pstate = crate::progression::State::default();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();

        // single claim of admin mail 1001 grants its attachment (770002 = money type 3)
        let newly = claim_mail_items(
            &dir,
            account,
            &[1001],
            &mut st,
            &mut items,
            &mut wallet,
            &mut pstate,
            &mut ach,
            &mut roster,
            &mut extra,
        );
        assert_eq!(newly, vec![1001]);
        assert_eq!(pstate.wallet(3), 100);
        assert!(extra.iter().any(|(c, _)| *c == proto::CMD_SC_MONEY_UPDATE));
        assert!(extra.iter().any(|(c, _)| *c == proto::CMD_SC_AWARD_SHOW_NTF));

        // second claim of the same mail is a no-op (claim-once)
        let mut extra2: Vec<(u32, Vec<u8>)> = Vec::new();
        let newly2 = claim_mail_items(
            &dir,
            account,
            &[1001],
            &mut st,
            &mut items,
            &mut wallet,
            &mut pstate,
            &mut ach,
            &mut roster,
            &mut extra2,
        );
        assert!(newly2.is_empty(), "second claim must not re-grant");
        assert_eq!(pstate.wallet(3), 100);
        assert!(extra2.is_empty());

        // claimed state persisted: a restarted session (reloaded MailState) cannot re-claim
        let reloaded = load_mail_state(&dir, account);
        assert!(reloaded.claimed.contains(&1001));
        assert!(reloaded.read.contains(&1001), "claim opens the mail");
        assert!(reloaded.delivered.contains(&1001), "claim marks mail delivered");
        let mut st_restart = reloaded;
        let mut pstate_restart = crate::progression::State::default();
        let mut wallet_restart = 0u64;
        let mut items_restart: Vec<(u32, u32)> = Vec::new();
        let mut ach_restart = crate::achievements::State::load(&dir, account);
        let mut roster_restart: Vec<u32> = Vec::new();
        let mut extra_restart: Vec<(u32, Vec<u8>)> = Vec::new();
        let newly_restart = claim_mail_items(
            &dir,
            account,
            &[1001],
            &mut st_restart,
            &mut items_restart,
            &mut wallet_restart,
            &mut pstate_restart,
            &mut ach_restart,
            &mut roster_restart,
            &mut extra_restart,
        );
        assert!(newly_restart.is_empty());
        assert_eq!(pstate_restart.wallet(3), 0);
        assert!(extra_restart.is_empty());

        // expiry/deletion filters claims: expired 1003 and deleted 1002 never grant
        let mut st_del = MailState::default();
        st_del.deleted.push(1002);
        let mut extra_del = Vec::new();
        let newly_del = claim_mail_items(
            &dir,
            account,
            &[1002, 1003],
            &mut st_del,
            &mut items_restart,
            &mut wallet_restart,
            &mut pstate_restart,
            &mut ach_restart,
            &mut roster_restart,
            &mut extra_del,
        );
        assert!(newly_del.is_empty());
        assert_eq!(pstate_restart.wallet(3), 0);

        // recv-all path: unclaimed ids include admin mails, SC_MAIL_RECV_ALL carries them
        let ids: Vec<u64> = mail_available(&dir, account, &st_restart)
            .iter()
            .map(|m| m.id)
            .filter(|id| !st_restart.claimed.contains(id))
            .collect();
        assert!(ids.contains(&1002));
        assert!(!ids.contains(&1003));
        assert!(!ids.contains(&1001));
        let newly_all = claim_mail_items(
            &dir,
            account,
            &ids,
            &mut st_restart,
            &mut items_restart,
            &mut wallet_restart,
            &mut pstate_restart,
            &mut ach_restart,
            &mut roster_restart,
            &mut extra_restart,
        );
        assert!(newly_all.contains(&1002));
        assert!(!newly_all.contains(&1001));
        assert!(!newly_all.contains(&1003));
        // static mail 3 (770002 x100) + broadcast 1002 (770002 x5) = 105 money type 3
        assert_eq!(pstate_restart.wallet(3), 105);
        let body = proto::sc_mail_recv_all(&newly_all);
        let f = proto::parse_fields(&body);
        let packed = proto::field_bytes(&f, 2).expect("packed mail ids");
        let mut i = 0usize;
        let mut parsed_ids = Vec::new();
        while let Some(id) = proto::get_varint(packed, &mut i) {
            parsed_ids.push(id);
        }
        assert!(parsed_ids.contains(&1002));
        assert!(!parsed_ids.contains(&1001));

        // everything is claimed now: red-dot helpers go quiet
        assert!(!mail_has_claimable(&dir, account));
        assert!(mail_unclaimed_ids(&dir, account).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_character_claim_emits_verified_acquisition_presentation() {
        let _tb = tables();
        let dir = tmp_dir("mail_char_acq");
        let account = "mailchar1";
        let now = now_ms();
        let json = serde_json::json!({
            "schema": 2,
            "next_id": 1004,
            "mails": [
                {
                    "mail_id": 1001,
                    "account": account,
                    "subject": "Character 1011",
                    "body": "Verified head icon mapping",
                    "sender": "Sparrow Post",
                    "attachments": [{"item_id": "11051011", "count": 1}],
                    "created_at_ms": now,
                    "expires_at_ms": null,
                    "created_by": "tester",
                    "batch_id": "b_char_1011"
                },
                {
                    "mail_id": 1002,
                    "account": account,
                    "subject": "Character 1509",
                    "body": "No verified head icon mapping",
                    "sender": "Sparrow Post",
                    "attachments": [{"item_id": "11051509", "count": 1}],
                    "created_at_ms": now,
                    "expires_at_ms": null,
                    "created_by": "tester",
                    "batch_id": "b_char_1509"
                },
                {
                    "mail_id": 1003,
                    "account": account,
                    "subject": "Duplicate Character 1509",
                    "body": "Already owned",
                    "sender": "Sparrow Post",
                    "attachments": [{"item_id": "11051509", "count": 1}],
                    "created_at_ms": now,
                    "expires_at_ms": null,
                    "created_by": "tester",
                    "batch_id": "b_char_1509_dup"
                }
            ]
        });
        write_admin_mail_file(&dir, &json);
        let mut st = MailState::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut wallet = 0u64;
        let mut pstate = crate::progression::State::default();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();

        let newly = claim_mail_items(
            &dir, account, &[1001], &mut st, &mut items, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra,
        );
        assert_eq!(newly, vec![1001]);
        assert!(roster.contains(&1011));
        let codes: Vec<u32> = extra.iter().map(|(c, _)| *c).collect();
        let p10107 = codes.iter().position(|c| *c == proto::CMD_SC_CHARACTER_NEWCOMER).expect("10107");
        let p23916 = codes.iter().position(|c| *c == 23916).expect("23916");
        let p10206 = codes.iter().position(|c| *c == proto::CMD_SC_PRECIOUS_AWARD).expect("10206");
        let p10217 = codes.iter().position(|c| *c == proto::CMD_SC_AWARD_SHOW_NTF).expect("10217");
        assert!(p10107 < p23916 && p23916 < p10206 && p10206 < p10217);
        assert!(extra.iter().any(|(c, b)| *c == 23916
            && *b == proto::sc_profile_head_icon_unlock(&[22_210_018])));
        assert!(extra.iter().any(|(c, b)| *c == proto::CMD_SC_PRECIOUS_AWARD
            && *b == proto::sc_precious_award(&[11_051_011], 23)));
        assert!(extra.iter().any(|(c, b)| *c == proto::CMD_SC_AWARD_SHOW_NTF
            && *b == proto::sc_award_show_ntf_flags(&[(11_051_011, 1, true), (22_210_018, 1, true)], 1, 23)));

        // Character 1509 has no capture-verified head icon: 10107/10206/10217
        // still fire, with no fabricated 23916 frame or head icon award entry.
        let mut extra2: Vec<(u32, Vec<u8>)> = Vec::new();
        let newly2 = claim_mail_items(
            &dir, account, &[1002], &mut st, &mut items, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra2,
        );
        assert_eq!(newly2, vec![1002]);
        assert!(roster.contains(&1509));
        let codes2: Vec<u32> = extra2.iter().map(|(c, _)| *c).collect();
        assert!(codes2.contains(&proto::CMD_SC_CHARACTER_NEWCOMER));
        assert!(codes2.contains(&proto::CMD_SC_PRECIOUS_AWARD));
        assert!(!codes2.contains(&23916));
        assert!(extra2.iter().any(|(c, b)| *c == proto::CMD_SC_AWARD_SHOW_NTF
            && *b == proto::sc_award_show_ntf_flags(&[(11_051_509, 1, true)], 1, 23)));
        // A duplicate character claim keeps the historical entry but reports
        // is_new=false so the client does not replay first-acquisition UI.
        let mut extra3: Vec<(u32, Vec<u8>)> = Vec::new();
        let dup = claim_mail_items(
            &dir, account, &[1003], &mut st, &mut items, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra3,
        );
        assert_eq!(dup, vec![1003]);
        assert!(extra3.iter().any(|(c, b)| *c == proto::CMD_SC_AWARD_SHOW_NTF
            && *b == proto::sc_award_show_ntf_flags(&[(11_051_509, 1, false)], 1, 23)),
            "duplicate acquisition must keep its entry but not set is_new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn mail_entries_field(body: &[u8], field_no: u32) -> Vec<(u64, bool, bool)> {
        proto::parse_fields(body)
            .into_iter()
            .filter_map(|f| match f {
                proto::Field::Bytes(n, b) if n == field_no => {
                    let ef = proto::parse_fields(&b);
                    Some((
                        proto::field_varint(&ef, 1).unwrap_or(0),
                        proto::field_varint(&ef, 7).unwrap_or(0) == 1,
                        proto::field_varint(&ef, 11).unwrap_or(0) == 1,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    fn mail_entries(body: &[u8]) -> Vec<(u64, bool, bool)> {
        mail_entries_field(body, 3)
    }

    fn mail_add_entries(body: &[u8]) -> Vec<(u64, bool, bool)> {
        mail_entries_field(body, 1)
    }

    #[test]
    fn mail_list_pagination_contract_prevents_duplicate_pages() {
        let dir = tmp_dir("mail_page_contract");
        let account = "pager";
        let now = now_ms();
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 1003,
                "mails": [
                    {"mail_id": 1001, "account": account, "subject": "A", "body": "A", "sender": "S",
                     "attachments": [{"item_id": "21100008", "count": 1}],
                     "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "p1"},
                    {"mail_id": 1002, "account": account, "subject": "B", "body": "B", "sender": "S",
                     "attachments": [{"item_id": "21100008", "count": 1}],
                     "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "p2"}
                ]
            }),
        );
        let full = mail_list_action_paged(&dir, account, 0, -1);
        let ff = proto::parse_fields(&full);
        assert_eq!(proto::field_varint(&ff, 2), Some(u64::MAX), "initial sync count=-1");
        let ids: Vec<u64> = mail_entries(&full).iter().map(|e| e.0).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6, 7, 1001, 1002]);
        let st = load_mail_state(&dir, account);
        assert!(ids.iter().all(|id| st.delivered.contains(id)));

        // This is the exact 20600 shape the stock client sends while paging:
        // from oldest id 1, count 20. Must echo count=20 with zero mails so
        // the client sets IsGetAllOldMails and does not append duplicates.
        let empty_page = mail_list_action_paged(&dir, account, 1, 20);
        let ef = proto::parse_fields(&empty_page);
        assert_eq!(proto::field_varint(&ef, 1), Some(1));
        assert_eq!(proto::field_varint(&ef, 2), Some(20));
        assert!(mail_entries(&empty_page).is_empty());

        let page = mail_list_action_paged(&dir, account, 1002, 2);
        let pf = proto::parse_fields(&page);
        assert_eq!(proto::field_varint(&pf, 1), Some(1002));
        assert_eq!(proto::field_varint(&pf, 2), Some(2));
        assert_eq!(
            mail_entries(&page).iter().map(|e| e.0).collect::<Vec<_>>(),
            vec![1001, 7],
            "older page is descending and strictly below from_mail_id"
        );
        let newest = mail_list_action_paged(&dir, account, 0, 3);
        assert_eq!(
            mail_entries(&newest).iter().map(|e| e.0).collect::<Vec<_>>(),
            vec![1002, 1001, 7]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_claim_state_survives_refresh_live_delivery_and_reload() {
        let _tb = tables();
        let dir = tmp_dir("mail_claim_refresh");
        let account = "claimrefresh";
        let now = now_ms();
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 1001,
                "mails": [{
                    "mail_id": 1000, "account": account, "subject": "Claim me", "body": "B",
                    "sender": "S", "attachments": [{"item_id": "21100008", "count": 1}],
                    "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "c1"
                }]
            }),
        );
        let mut st = MailState::default();
        let mut inventory: Vec<(u32, u32)> = Vec::new();
        let mut wallet = 0u64;
        let mut pstate = crate::progression::State::default();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let newly = claim_mail_items(
            &dir, account, &[1000], &mut st, &mut inventory, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra,
        );
        assert_eq!(newly, vec![1000]);

        // Immediate mailbox refresh shows claimed/read and paged refresh is
        // empty positive instead of duplicating the entry.
        let entries = mail_entries(&mail_list_action_paged(&dir, account, 0, -1));
        let e1000 = entries.iter().find(|e| e.0 == 1000).expect("mail 1000 listed");
        assert!(e1000.2, "claimed flag persisted");
        assert!(e1000.1, "claim opens the mail");
        let page = mail_list_action_paged(&dir, account, 1, 20);
        assert_eq!(proto::field_varint(&proto::parse_fields(&page), 2), Some(20));
        assert!(mail_entries(&page).is_empty());

        // New live delivery must announce only the new mail and keep the old
        // claimed mail state untouched.
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 1002,
                "mails": [
                    {"mail_id": 1000, "account": account, "subject": "Claim me", "body": "B", "sender": "S",
                     "attachments": [{"item_id": "21100008", "count": 1}],
                     "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "c1"},
                    {"mail_id": 1001, "account": account, "subject": "New live", "body": "B", "sender": "S",
                     "attachments": [{"item_id": "21100008", "count": 1}],
                     "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "c2"}
                ]
            }),
        );
        let frames = build_mail_push_frames(&dir, account);
        let add_body = frames.iter().find(|(c, _)| *c == proto::CMD_SC_MAIL_ADD_DEL).expect("20612 push");
        let adds = mail_add_entries(&add_body.1);
        assert_eq!(adds.iter().map(|e| e.0).collect::<Vec<_>>(), vec![1001], "only fresh mail announced");
        let reloaded = load_mail_state(&dir, account);
        assert!(reloaded.claimed.contains(&1000));
        assert!(reloaded.read.contains(&1000));
        let entries2 = mail_entries(&mail_list_action_paged(&dir, account, 0, -1));
        assert!(entries2.iter().find(|e| e.0 == 1000).unwrap().2);
        assert!(!entries2.iter().find(|e| e.0 == 1001).unwrap().2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_claim_all_mixed_and_repeat_claim_are_idempotent() {
        let _tb = tables();
        let dir = tmp_dir("mail_claim_all_mixed");
        let account = "mixedclaim";
        let now = now_ms();
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 1002,
                "mails": [{
                    "mail_id": 1001, "account": account, "subject": "Admin", "body": "B", "sender": "S",
                    "attachments": [{"item_id": "21100008", "count": 1}],
                    "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "m1"
                }]
            }),
        );
        let mut st = MailState::default();
        st.claimed.extend([1, 2, 3]);
        st.read.extend([1, 2, 3]);
        st.delivered.extend([1, 2, 3]);
        save_mail_state(&dir, account, &st);
        let mut inventory: Vec<(u32, u32)> = Vec::new();
        let mut wallet = 0u64;
        let mut pstate = crate::progression::State::default();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let avail = mail_available(&dir, account, &st);
        let ids: Vec<u64> = avail.iter().map(|m| m.id).filter(|id| !st.claimed.contains(id)).collect();
        let newly_all = claim_mail_items(
            &dir, account, &ids, &mut st, &mut inventory, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra,
        );
        assert_eq!(newly_all, vec![4, 5, 6, 7, 1001], "already claimed 1..3 excluded");
        let entries = mail_entries(&mail_list_action_paged(&dir, account, 0, -1));
        for id in [1, 2, 3, 4, 5, 6, 7, 1001] {
            let e = entries.iter().find(|x| x.0 == id).unwrap();
            assert!(e.2, "mail {id} claimed after claim-all");
        }
        // Repeat claim-all and repeat single claim grant nothing.
        let wallet_before = wallet;
        let inv_before = inventory.clone();
        extra.clear();
        let all_ids: Vec<u64> = avail.iter().map(|m| m.id).collect();
        let newly_again = claim_mail_items(
            &dir, account, &all_ids, &mut st, &mut inventory, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra,
        );
        assert!(newly_again.is_empty());
        assert_eq!(wallet, wallet_before);
        assert_eq!(inventory, inv_before);
        assert!(extra.is_empty());
        // 3900 classification maps to an idempotent success reply; 3901 stays
        // not-found so real missing-mail errors are unchanged.
        assert_eq!(mail_recv_one_result_code(&st, &avail, 1001), proto::ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV);
        assert_eq!(mail_recv_one_reply_code(proto::ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV), 0);
        assert_eq!(mail_recv_one_reply_code(proto::ENM_TEXT_MAIL_NOT_FOUND), proto::ENM_TEXT_MAIL_NOT_FOUND);
        assert_eq!(mail_recv_one_reply_code(0), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn welcome_mail_claim_refresh_persists_like_regular_mail() {
        let _tb = tables();
        let dir = tmp_dir("welcome_claim_sync");
        let account = "welcomeclaim";
        let bp = dir.join("blueprint");
        std::fs::create_dir_all(&bp).unwrap();
        let ledger = serde_json::json!({
            "schema": 1,
            "next_mail_id": 900000002u64,
            "deliveries": [{
                "mail_id": 900000001u64,
                "account": account,
                "mode": "automatic",
                "entitlement_id": format!("welcome:{account}"),
                "template_revision": 2,
                "sender": "Tinsley Team",
                "subject": "Welcome To Tinsley",
                "body": "Welcome",
                "attachments": [{"item_id": "21100008", "count": 1}],
                "created_at_ms": 1_798_426_000_000i64,
                "delivered_at_ms": 1_798_426_000_000i64,
                "claimed_at_ms": null,
                "expires_at_ms": null,
                "test_batch_id": null
            }]
        });
        std::fs::write(bp.join("welcome_deliveries.json"), serde_json::to_vec(&ledger).unwrap()).unwrap();
        let mut st = MailState::default();
        let mut inventory: Vec<(u32, u32)> = Vec::new();
        let mut wallet = 0u64;
        let mut pstate = crate::progression::State::default();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let newly = claim_mail_items(
            &dir, account, &[900000001], &mut st, &mut inventory, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra,
        );
        assert_eq!(newly, vec![900000001]);
        assert!(crate::welcome_mail::load_ledger(&dir).deliveries[0].claimed_at_ms.is_some());
        let entries = mail_entries(&mail_list_action_paged(&dir, account, 0, -1));
        let e = entries.iter().find(|x| x.0 == 900000001).expect("welcome mail listed");
        assert!(e.1 && e.2, "welcome claim sets open and has_rcv_attach");
        let page = mail_list_action_paged(&dir, account, 1, 20);
        assert!(mail_entries(&page).is_empty());
        assert_eq!(proto::field_varint(&proto::parse_fields(&page), 2), Some(20));
        let reloaded = load_mail_state(&dir, account);
        assert!(reloaded.claimed.contains(&900000001));
        let mut extra2: Vec<(u32, Vec<u8>)> = Vec::new();
        let again = claim_mail_items(
            &dir, account, &[900000001], &mut st, &mut inventory, &mut wallet,
            &mut pstate, &mut ach, &mut roster, &mut extra2,
        );
        assert!(again.is_empty());
        assert!(extra2.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_state_lock_serializes_list_and_live_push_without_losing_flags() {
        let dir = tmp_dir("mail_concurrent");
        let account = "concurrentmail";
        let mut st = MailState::default();
        st.claimed.push(7);
        st.read.push(7);
        st.delivered.extend(1..=7u64);
        save_mail_state(&dir, account, &st);
        let now = now_ms();
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 1011,
                "mails": [{
                    "mail_id": 1010, "account": account, "subject": "Concurrent", "body": "B", "sender": "S",
                    "attachments": [{"item_id": "21100008", "count": 1}],
                    "created_at_ms": now, "expires_at_ms": null, "created_by": "t", "batch_id": "cc1"
                }]
            }),
        );
        let d1 = dir.clone();
        let a1 = account.to_string();
        let t_list = std::thread::spawn(move || {
            for _ in 0..25 {
                let _ = mail_list_action_paged(&d1, &a1, 0, -1);
                let _ = mail_list_action_paged(&d1, &a1, 1, 20);
            }
        });
        let d2 = dir.clone();
        let a2 = account.to_string();
        let t_push = std::thread::spawn(move || build_mail_push_frames(&d2, &a2));
        t_list.join().unwrap();
        let frames = t_push.join().unwrap();
        let after = load_mail_state(&dir, account);
        assert!(after.claimed.contains(&7), "concurrent list/push must not wipe claimed");
        assert!(after.read.contains(&7), "concurrent list/push must not wipe read");
        assert!(after.delivered.contains(&7));
        assert!(after.delivered.contains(&1010));
        let add_frames: Vec<_> = frames.iter().filter(|(c, _)| *c == proto::CMD_SC_MAIL_ADD_DEL).collect();
        assert!(add_frames.len() <= 1, "live push must be one-shot");
        if let Some((_, body)) = add_frames.first() {
            let adds = mail_add_entries(body);
            assert_eq!(adds.iter().map(|e| e.0).collect::<Vec<_>>(), vec![1010]);
        }
        let entries = mail_entries(&mail_list_action_paged(&dir, account, 0, -1));
        assert!(entries.iter().find(|e| e.0 == 7).unwrap().2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn admin_mail_missing_or_corrupt_file_falls_back_to_static_mailbox() {
        let dir = tmp_dir("mail_corrupt");
        let static_ids: Vec<u64> = (1..=7).collect();
        let ids: Vec<u64> = mail_available(&dir, "tester5", &MailState::default())
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, static_ids, "missing mail.json keeps static mailbox");

        let bp = dir.join("blueprint");
        std::fs::create_dir_all(&bp).unwrap();
        std::fs::write(bp.join("mail.json"), b"{not valid json").unwrap();
        let ids: Vec<u64> = mail_available(&dir, "tester5", &MailState::default())
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, static_ids, "corrupt mail.json keeps static mailbox");

        std::fs::write(
            bp.join("mail.json"),
            serde_json::to_vec(&serde_json::json!({"schema": 2, "mails": []})).unwrap(),
        )
        .unwrap();
        let ids: Vec<u64> = mail_available(&dir, "tester5", &MailState::default())
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, static_ids, "schema 2 with no mails keeps static mailbox");

        // a valid file after a corrupt one is picked up (cache invalidates on mtime/size)
        write_admin_mail_file(&dir, &admin_mail_json(now_ms()));
        let ids: Vec<u64> = mail_available(&dir, "tester5", &MailState::default())
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6, 7, 1001]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_read_state_persists_and_old_files_load_empty_read() {
        let dir = tmp_dir("mail_read_state");
        let account = "reader";
        let mut st = MailState::default();
        st.claimed.push(3);
        st.read.push(1);
        st.read.push(3);
        st.delivered.push(1);
        save_mail_state(&dir, account, &st);
        let loaded = load_mail_state(&dir, account);
        assert_eq!(loaded.read, vec![1, 3]);
        assert_eq!(loaded.claimed, vec![3]);
        assert_eq!(loaded.delivered, vec![1]);
        // Backward compatibility: an older file without a `read` key loads it empty.
        std::fs::write(
            mail_state_file(&dir, account),
            serde_json::to_vec(&serde_json::json!({
                "claimed": [2],
                "deleted": [],
                "delivered": [2]
            }))
            .unwrap(),
        )
        .unwrap();
        let legacy = load_mail_state(&dir, account);
        assert!(legacy.read.is_empty());
        assert_eq!(legacy.claimed, vec![2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_list_encodes_claimed_and_read_flags_and_updates_delivered() {
        let dir = tmp_dir("mail_list_flags");
        let account = "flags";
        let mut st = MailState::default();
        st.claimed.push(3);
        st.read.push(1);
        save_mail_state(&dir, account, &st);
        let body = mail_list_action(&dir, account);
        let outer = proto::parse_fields(&body);
        let entries: Vec<Vec<u8>> = outer
            .iter()
            .filter_map(|f| match f {
                proto::Field::Bytes(3, b) => Some(b.to_vec()),
                _ => None,
            })
            .collect();
        assert_eq!(entries.len(), 7);
        let entry_for = |id: u64| -> Vec<u8> {
            entries
                .iter()
                .find(|b| proto::field_varint(&proto::parse_fields(b), 1) == Some(id))
                .cloned()
                .expect("mail entry")
        };
        let m1b = entry_for(1);
        let m1 = proto::parse_fields(&m1b);
        assert_eq!(proto::field_varint(&m1, 7), Some(1), "read mail open=true");
        assert_eq!(proto::field_varint(&m1, 11), None, "unclaimed mail has_rcv_attach absent");
        let m3b = entry_for(3);
        let m3 = proto::parse_fields(&m3b);
        assert_eq!(proto::field_varint(&m3, 11), Some(1), "claimed mail has_rcv_attach=true");
        assert_eq!(proto::field_varint(&m3, 7), None, "claimed but not read stays closed");
        let m2b = entry_for(2);
        let m2 = proto::parse_fields(&m2b);
        assert_eq!(proto::field_varint(&m2, 7), None);
        assert_eq!(proto::field_varint(&m2, 11), None);
        // Listing marks every returned mail delivered so a later push cannot re-announce it.
        let after = load_mail_state(&dir, account);
        for id in 1..=7u64 {
            assert!(after.delivered.contains(&id));
        }
        assert!(build_mail_push_frames(&dir, account).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_push_frame_builder_is_one_shot_and_emits_20612_and_10744() {
        let dir = tmp_dir("mail_push");
        let account = "pusher";
        let frames = build_mail_push_frames(&dir, account);
        assert_eq!(frames.len(), 2, "20612 add + 10744 red-dot update");
        assert_eq!(frames[0].0, proto::CMD_SC_MAIL_ADD_DEL);
        assert_eq!(frames[1].0, crate::systems_extras::CMD_SC_REDPOINT_NTF);
        let addf = proto::parse_fields(&frames[0].1);
        let adds: Vec<&[u8]> = addf
            .iter()
            .filter_map(|f| match f {
                proto::Field::Bytes(1, b) => Some(*b),
                _ => None,
            })
            .collect();
        assert_eq!(adds.len(), 7);
        let first = proto::parse_fields(adds[0]);
        assert_eq!(proto::field_varint(&first, 1), Some(1));
        assert_eq!(proto::field_varint(&first, 7), None);
        assert_eq!(proto::field_varint(&first, 11), None);
        // 10744: notify_type 1 (add), static 2002, dynamic 5001 with mail ids.
        let rpf = proto::parse_fields(&frames[1].1);
        assert_eq!(proto::field_varint(&rpf, 1), Some(1));
        let static_bytes = proto::field_bytes(&rpf, 2).expect("static ids");
        let mut si = 0usize;
        let mut static_ids = Vec::new();
        while let Some(v) = proto::get_varint(static_bytes, &mut si) {
            static_ids.push(v as u32);
        }
        assert!(static_ids.contains(&2002));
        let dyn_entry = proto::field_bytes(&rpf, 3).expect("dynamic entry");
        let df = proto::parse_fields(dyn_entry);
        assert_eq!(proto::field_varint(&df, 1), Some(5001));
        let packed = proto::field_bytes(&df, 2).expect("5001 ids");
        let mut di = 0usize;
        let mut dyn_ids = Vec::new();
        while let Some(v) = proto::get_varint(packed, &mut di) {
            dyn_ids.push(v);
        }
        assert_eq!(dyn_ids, vec![1, 2, 3, 4, 5, 6, 7]);
        let after = load_mail_state(&dir, account);
        for id in 1..=7u64 {
            assert!(after.delivered.contains(&id));
        }
        // One-shot: a repeated notify without new mail yields no frames.
        assert!(build_mail_push_frames(&dir, account).is_empty());
        // A later targeted admin mail produces exactly one new add, then stops.
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 1,
                "mails": [{
                    "mail_id": 1010,
                    "account": account,
                    "subject": "Live",
                    "body": "New mail",
                    "sender": "Blueprint",
                    "attachments": [{"item_id": 770002, "count": 1}],
                    "created_at_ms": now_ms(),
                    "expires_at_ms": null
                }]
            }),
        );
        let frames2 = build_mail_push_frames(&dir, account);
        assert!(!frames2.is_empty());
        assert_eq!(frames2[0].0, proto::CMD_SC_MAIL_ADD_DEL);
        let f2 = proto::parse_fields(&frames2[0].1);
        let add2 = proto::field_bytes(&f2, 1).expect("new add entry");
        assert_eq!(proto::field_varint(&proto::parse_fields(add2), 1), Some(1010));
        assert!(build_mail_push_frames(&dir, account).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notify_mail_accounts_triggers_registered_session_once() {
        let dir = tmp_dir("notify_mail");
        let account = format!("notify_{}", std::process::id());
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 1001,
                "mails": [{
                    "mail_id": 1000,
                    "account": account,
                    "subject": "Live notify test",
                    "body": "Hello",
                    "sender": "Sparrow Post",
                    "attachments": [{"item_id": "21100008", "count": 1}],
                    "created_at_ms": now_ms(),
                    "expires_at_ms": null,
                    "created_by": "tester",
                    "batch_id": "b_live_notify"
                }]
            }),
        );
        let (tx1, mut rx1) = tokio::sync::mpsc::unbounded_channel::<Vec<(u32, Vec<u8>)>>();
        let (tx2, mut rx2) = tokio::sync::mpsc::unbounded_channel::<Vec<(u32, Vec<u8>)>>();
        register_mail_push(&account, 9001, tx1);
        register_mail_push(&account, 9002, tx2);
        let notified = notify_mail_accounts(&dir, &[
            account.clone(),
            account.clone(),
            "missing_account".to_string(),
        ]);
        assert_eq!(notified, 2, "both live sessions receive one broadcast each");
        let frames1 = rx1.try_recv().expect("session 1 frames");
        let frames2 = rx2.try_recv().expect("session 2 frames");
        assert_eq!(frames1.len(), frames2.len());
        assert!(frames1.iter().any(|(c, _)| *c == proto::CMD_SC_MAIL_ADD_DEL));
        assert!(rx1.try_recv().is_err(), "duplicate account must not double-trigger");
        assert!(rx2.try_recv().is_err(), "duplicate account must not double-trigger");
        unregister_mail_push(&account, 9001);
        unregister_mail_push(&account, 9002);
        assert_eq!(notify_mail_accounts(&dir, &[account]), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_recv_one_result_code_uses_verified_already_claimed_code() {
        let dir = tmp_dir("mail_recv_result");
        let avail = mail_available(&dir, "claimer", &MailState::default());
        let mut st = MailState::default();
        st.claimed.push(3);
        assert_eq!(mail_recv_one_result_code(&st, &avail, 3), 3900);
        assert_eq!(mail_recv_one_result_code(&st, &avail, 4), 0);
        assert_eq!(mail_recv_one_result_code(&st, &avail, 999), 3901);
        assert_eq!(mail_recv_one_result_code(&st, &avail, 0), 3901);
        let body = proto::sc_mail_recv_one_result(3900, 3);
        let f = proto::parse_fields(&body);
        assert_eq!(proto::field_varint(&f, 1), Some(3900));
        assert_eq!(proto::field_varint(&f, 2), Some(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_read_uses_tracked_read_state_and_safe_20609_reply() {
        let dir = tmp_dir("mail_del_read");
        let account = "delreader";
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 1,
                "mails": [{
                    "mail_id": 1005,
                    "account": account,
                    "subject": "No attachments",
                    "body": "Read me",
                    "sender": "Blueprint",
                    "attachments": [],
                    "created_at_ms": now_ms(),
                    "expires_at_ms": null
                }]
            }),
        );
        let mut st = MailState::default();
        // 1 and 7 are read but still unclaimed with attachments: client keeps them.
        // 3 is read and claimed: deletable. 1005 is read with no attachments: deletable.
        st.read.extend([1, 3, 7, 1005]);
        st.claimed.push(3);
        st.delivered.extend([1, 3, 7, 1005]);
        save_mail_state(&dir, account, &st);
        let (dels, body) = mail_del_all_read_action(&dir, account);
        assert_eq!(dels, vec![3, 1005]);
        let f = proto::parse_fields(&body);
        assert!(
            matches!(f.first(), Some(proto::Field::Varint(1, 0))),
            "20609 carries explicit result 0, never an empty body"
        );
        let after = load_mail_state(&dir, account);
        assert!(after.deleted.contains(&3));
        assert!(after.deleted.contains(&1005));
        assert!(!after.deleted.contains(&1));
        assert!(!after.deleted.contains(&7));
        let listed: Vec<u64> = mail_available(&dir, account, &after).iter().map(|m| m.id).collect();
        assert!(!listed.contains(&3));
        assert!(!listed.contains(&1005));
        assert!(listed.contains(&1));
        assert!(listed.contains(&7));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema2_snapshot_eligibility_fresh_exclusion_and_offline_recipient() {
        let dir = tmp_dir("mail_schema2_snapshot");
        let now = now_ms();
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "next_id": 2004,
                "mails": [
                    {
                        "mail_id": 2001,
                        "account": "*",
                        "subject": "Snapshot Broadcast",
                        "body": "Snapshot only",
                        "sender": "Blueprint",
                        "attachments": [{"item_id": 770002, "count": 2}],
                        "created_at_ms": now - 5000,
                        "expires_at_ms": null,
                        "recipient_snapshot": {
                            "accounts": ["zeta", "alpha", "alpha", " off1 "],
                            "resolved_at_ms": now - 4000,
                            "source": "all_accounts",
                            "needs_review": true
                        }
                    },
                    {
                        "mail_id": 2002,
                        "account": "beta",
                        "subject": "Targeted v2",
                        "body": "Only beta",
                        "sender": "Blueprint",
                        "attachments": [],
                        "created_at_ms": now - 3000,
                        "expires_at_ms": null,
                        "recipient_snapshot": null
                    }
                ]
            }),
        );
        let parsed = parse_admin_mail_json(&std::fs::read(dir.join("blueprint").join("mail.json")).unwrap())
            .expect("parse schema 2");
        assert_eq!(parsed.schema, 2);
        let bcast = parsed.mails.iter().find(|m| m.mail_id == 2001).expect("broadcast");
        assert_eq!(admin_mail_targets(bcast), vec!["alpha", "off1", "zeta"]);
        let snap = bcast.recipient_snapshot.as_ref().expect("snapshot");
        assert_eq!(snap.accounts, vec!["alpha", "off1", "zeta"]);
        assert_eq!(snap.resolved_at_ms, Some(now - 4000));
        assert_eq!(snap.source.as_deref(), Some("all_accounts"));
        assert!(snap.needs_review);
        let targeted = parsed.mails.iter().find(|m| m.mail_id == 2002).expect("targeted");
        assert!(targeted.recipient_snapshot.is_none());
        assert_eq!(admin_mail_targets(targeted), vec!["beta"]);

        let ids_for = |acct: &str| -> Vec<u64> {
            mail_available(&dir, acct, &MailState::default())
                .iter()
                .map(|m| m.id)
                .filter(|id| *id >= 1000)
                .collect()
        };
        assert_eq!(ids_for("alpha"), vec![2001]);
        assert_eq!(ids_for("zeta"), vec![2001]);
        // Snapshot recipient that is offline still receives the mail on next read/login push.
        assert_eq!(ids_for("off1"), vec![2001]);
        let frames = build_mail_push_frames(&dir, "off1");
        assert_eq!(frames[0].0, proto::CMD_SC_MAIL_ADD_DEL);
        let f = proto::parse_fields(&frames[0].1);
        let add_ids: Vec<u64> = f
            .iter()
            .filter_map(|fl| match fl {
                proto::Field::Bytes(1, b) => proto::field_varint(&proto::parse_fields(b), 1),
                _ => None,
            })
            .collect();
        assert!(add_ids.contains(&2001));
        // Targeted schema 2 row goes only to its account.
        assert_eq!(ids_for("beta"), vec![2002]);
        assert!(ids_for("alpha").iter().all(|id| *id != 2002));
        // Fresh/future accounts outside the snapshot receive neither row.
        assert!(ids_for("fresh_future").is_empty());
        assert!(ids_for("offline_stranger").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema2_wildcard_without_snapshot_is_ignored() {
        let dir = tmp_dir("mail_schema2_nosnap");
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 2,
                "mails": [
                    {
                        "mail_id": 2003,
                        "account": "*",
                        "subject": "No snapshot",
                        "body": "Must be ignored",
                        "sender": "Blueprint",
                        "attachments": [{"item_id": 770002, "count": 9}],
                        "created_at_ms": now_ms(),
                        "expires_at_ms": null
                    },
                    {
                        "mail_id": 2004,
                        "account": "gamma",
                        "subject": "Targeted",
                        "body": "Still delivered",
                        "sender": "Blueprint",
                        "attachments": [],
                        "created_at_ms": now_ms(),
                        "expires_at_ms": null
                    }
                ]
            }),
        );
        let parsed = parse_admin_mail_json(&std::fs::read(dir.join("blueprint").join("mail.json")).unwrap())
            .expect("parse schema 2");
        let bcast = parsed.mails.iter().find(|m| m.mail_id == 2003).expect("row kept for inspection");
        assert!(bcast.recipient_snapshot.is_none());
        assert!(admin_mail_targets(bcast).is_empty());
        for acct in ["gamma", "alpha", "someone"] {
            let ids: Vec<u64> = mail_available(&dir, acct, &MailState::default())
                .iter()
                .map(|m| m.id)
                .filter(|id| *id >= 1000)
                .collect();
            assert!(!ids.contains(&2003), "schema 2 wildcard without snapshot ignored for {acct}");
        }
        let gamma: Vec<u64> = mail_available(&dir, "gamma", &MailState::default())
            .iter()
            .map(|m| m.id)
            .filter(|id| *id >= 1000)
            .collect();
        assert_eq!(gamma, vec![2004]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema1_wildcard_fail_closed_for_fresh_accounts_targeted_still_delivers() {
        let dir = tmp_dir("mail_schema1_legacy");
        write_admin_mail_file(&dir, &admin_mail_json(now_ms()));
        let fresh: Vec<u64> = mail_available(&dir, "fresh_account", &MailState::default())
            .iter()
            .map(|m| m.id)
            .filter(|id| *id >= 1000)
            .collect();
        assert!(fresh.is_empty(), "schema 1 wildcard hidden from fresh accounts");
        // Targeted row still delivers to its exact account.
        let targeted: Vec<u64> = mail_available(&dir, "tester5", &MailState::default())
            .iter()
            .map(|m| m.id)
            .filter(|id| *id >= 1000)
            .collect();
        assert_eq!(targeted, vec![1001]);
        // Existing recipients with delivered or claimed ids keep the legacy wildcard.
        let mut delivered = MailState::default();
        delivered.delivered.push(1002);
        let ids: Vec<u64> = mail_available(&dir, "legacy_delivered", &delivered)
            .iter()
            .map(|m| m.id)
            .filter(|id| *id >= 1000)
            .collect();
        assert_eq!(ids, vec![1002]);
        let mut claimed = MailState::default();
        claimed.claimed.push(1002);
        let ids: Vec<u64> = mail_available(&dir, "legacy_claimed", &claimed)
            .iter()
            .map(|m| m.id)
            .filter(|id| *id >= 1000)
            .collect();
        assert_eq!(ids, vec![1002]);
        // Deleted remains filtered even for legacy recipients.
        let mut deleted = MailState::default();
        deleted.delivered.push(1002);
        deleted.deleted.push(1002);
        let ids: Vec<u64> = mail_available(&dir, "legacy_deleted", &deleted)
            .iter()
            .map(|m| m.id)
            .filter(|id| *id >= 1000)
            .collect();
        assert!(ids.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mail_expiry_keeps_permanent_wire_value_and_converts_finite_ms() {
        let dir = tmp_dir("mail_expiry");
        let now = now_ms();
        write_admin_mail_file(
            &dir,
            &serde_json::json!({
                "schema": 1,
                "mails": [
                    {
                        "mail_id": 3001,
                        "account": "expiry",
                        "subject": "Permanent",
                        "body": "",
                        "sender": "Blueprint",
                        "attachments": [],
                        "created_at_ms": now,
                        "expires_at_ms": null
                    },
                    {
                        "mail_id": 3002,
                        "account": "expiry",
                        "subject": "Finite",
                        "body": "",
                        "sender": "Blueprint",
                        "attachments": [],
                        "created_at_ms": now,
                        "expires_at_ms": 1_900_000_000_999i64
                    },
                    {
                        "mail_id": 3003,
                        "account": "expiry",
                        "subject": "Zero",
                        "body": "",
                        "sender": "Blueprint",
                        "attachments": [],
                        "created_at_ms": now,
                        "expires_at_ms": 0
                    }
                ]
            }),
        );
        let st = MailState::default();
        let items = admin_mails_for(&dir, "expiry", &st, 0);
        let perm = items.iter().find(|m| m.id == 3001).expect("permanent");
        assert_eq!(perm.expires_at_secs, 4_102_444_800);
        assert_eq!(proto::PERMANENT_MAIL_EXPIRES_AT_SECS, 4_102_444_800);
        let finite = items.iter().find(|m| m.id == 3002).expect("finite");
        assert_eq!(finite.expires_at_secs, 1_900_000_000, "ms converted to unix seconds");
        let zero = items.iter().find(|m| m.id == 3003).expect("zero expiry");
        assert_eq!(zero.expires_at_secs, 0, "explicit zero expires the mail");
        // Static mailbox uses the official permanent value.
        for m in static_mail_items() {
            assert_eq!(m.expires_at_secs, 4_102_444_800);
        }
        // Real-time listing drops the zero-expiry row but keeps the permanent row.
        let live = mail_available(&dir, "expiry", &st);
        assert!(live.iter().any(|m| m.id == 3001));
        assert!(live.iter().all(|m| m.id != 3003));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_registry_add_update_remove_writes_contract_json() {
        let dir = tmp_dir("sessions");
        let path = dir.join("blueprint").join("sessions.json");
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&path).expect("sessions.json")).expect("valid json")
        };
        let mut reg = SessionRegistry::new(&dir);

        // startup: empty registry file with schema/pid/timestamp
        reg.write_atomic(true);
        let v = read();
        assert_eq!(v["schema"], 1u64);
        assert_eq!(v["gateway_pid"], std::process::id() as u64);
        assert!(v["updated_at_ms"].as_i64().unwrap() > 0);
        assert_eq!(v["sessions"].as_array().unwrap().len(), 0);

        // account login adds an entry with login_at and null role/map
        reg.login(7, "tester5", None, None);
        let v = read();
        let arr = v["sessions"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["conn"], 7u64);
        assert_eq!(arr[0]["account"], "tester5");
        assert!(arr[0]["role_id"].is_null());
        assert!(arr[0]["map_id"].is_null());
        let login_at = arr[0]["login_at_ms"].as_i64().unwrap();
        assert!(login_at > 0);
        assert_eq!(arr[0]["login_at_ms"], arr[0]["updated_at_ms"]);

        // progress updates role/map and updated_at but keeps login_at
        std::thread::sleep(std::time::Duration::from_millis(5));
        reg.progress(7, "tester5", Some(3_648_667_684), Some(1001), true);
        let v = read();
        let arr = v["sessions"].as_array().unwrap();
        assert_eq!(arr[0]["role_id"], 3_648_667_684u64);
        assert_eq!(arr[0]["map_id"], 1001u64);
        assert_eq!(arr[0]["login_at_ms"].as_i64().unwrap(), login_at);
        assert!(arr[0]["updated_at_ms"].as_i64().unwrap() >= login_at);

        // a second concurrent session is tracked alongside the first
        reg.login(8, "tester6", Some(1234), Some(2002));
        let v = read();
        let arr = v["sessions"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["conn"], 7u64);
        assert_eq!(arr[1]["conn"], 8u64);
        assert_eq!(arr[1]["account"], "tester6");
        assert_eq!(arr[1]["role_id"], 1234u64);
        assert_eq!(arr[1]["map_id"], 2002u64);

        // heartbeat-style touches are throttled: no immediate write within 1s
        let last_write = reg.last_write_ms;
        reg.progress(7, "tester5", None, None, false);
        assert_eq!(reg.last_write_ms, last_write, "throttled touch must not rewrite");

        // disconnect removes only that connection's entry
        reg.remove(7);
        let v = read();
        let arr = v["sessions"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["conn"], 8u64);
        reg.remove(8);
        let v = read();
        assert_eq!(v["sessions"].as_array().unwrap().len(), 0);

        // removing an unknown connection leaves the file valid and empty
        reg.remove(999);
        let v = read();
        assert_eq!(v["sessions"].as_array().unwrap().len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod reward_policy_hook_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Once;

    static INIT: Once = Once::new();
    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn init() {
        INIT.call_once(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            if crate::progression::tables().is_none() {
                let _ = crate::progression::init(&root);
            }
            if crate::systems::tables().is_none() {
                let _ = crate::systems::init(&root);
            }
        });
    }

    fn data_root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!(
            "tinsley_gw_policy_{}_{}_{}",
            name,
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("blueprint")).unwrap();
        dir
    }

    fn write_policy(dir: &Path, version: u64, policy: serde_json::Value) {
        let store = serde_json::json!({
            "schema": 1,
            "current": {
                "version": version,
                "updated_at_ms": 1000,
                "policy": policy,
                "updated_by": "test",
                "reason": "test"
            },
            "history": []
        });
        std::fs::write(
            dir.join("blueprint").join("reward_policy.json"),
            serde_json::to_vec(&store).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn action_task_type_derives_main_and_side_category_from_author_tables() {
        let engine = TaskEngine::load(&data_root()).expect("tasks.json");
        // Action 1100900500 belongs to step 11009005 -> task 11009 (task_type 1).
        assert_eq!(super::action_task_type(&engine, 1_100_900_500), Some(1));
        assert_eq!(
            super::task_type_category(1),
            tinsley_policy::CATEGORY_MAIN_QUEST
        );
        assert_eq!(
            super::task_type_category(2),
            tinsley_policy::CATEGORY_SIDE_QUEST
        );
    }

    #[test]
    fn reward_task_server_action_applies_x2_main_quest_and_ledger_prevents_duplicate() {
        init();
        let engine = TaskEngine::load(&data_root()).expect("tasks.json");
        let dir = temp_dir("task_action");
        write_policy(
            &dir,
            9,
            serde_json::json!({
                "global": {"item_multiplier": 2.0},
                "categories": {},
                "sources": {},
                "protected_item_ids": []
            }),
        );
        let account = "policy_task";
        let mut pstate = crate::progression::State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster: Vec<u32> = Vec::new();
        // Action 1100900500 server_param1 = "22100001#1" (task 11009, type 1).
        let frames = reward_task_server_action(
            &engine,
            1_100_900_500,
            &mut pstate,
            &mut items,
            &mut roster,
            &dir,
            account,
            false,
        );
        assert!(!frames.is_empty());
        assert_eq!(crate::progression::bag_count(&items, 22_100_001), 2);
        assert!(pstate
            .task_rewards_claimed
            .iter()
            .any(|x| x == "1100900500"));

        // A retry is blocked by the ledger: no second multiplication/grant.
        let frames2 = reward_task_server_action(
            &engine,
            1_100_900_500,
            &mut pstate,
            &mut items,
            &mut roster,
            &dir,
            account,
            false,
        );
        assert!(frames2.is_empty());
        assert_eq!(crate::progression::bag_count(&items, 22_100_001), 2);

        // Missing-only recovery is also ledger-guarded and does not re-scale.
        let frames3 = reward_task_server_action(
            &engine,
            1_100_900_500,
            &mut pstate,
            &mut items,
            &mut roster,
            &dir,
            account,
            true,
        );
        assert!(frames3.is_empty());
        assert_eq!(crate::progression::bag_count(&items, 22_100_001), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn collection_grant_list_applies_collection_source_policy() {
        init();
        let dir = temp_dir("collection");
        write_policy(
            &dir,
            5,
            serde_json::json!({
                "global": {"item_multiplier": 1.0},
                "categories": {},
                "sources": {"collection": {"multiplier": 3.0}},
                "protected_item_ids": []
            }),
        );
        let account = "policy_collection";
        let mut pstate = crate::progression::State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster: Vec<u32> = Vec::new();
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let ok = collection_grant_list(
            &[(101, 2)],
            &mut items,
            &mut pstate,
            &mut roster,
            &dir,
            account,
            &mut extra,
        );
        assert!(ok);
        assert_eq!(crate::progression::bag_count(&items, 101), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod account_name_tests {
    use super::*;

    fn login_body(userid: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_bytes_field(&mut b, 1, userid);
        proto::put_bytes_field(&mut b, 2, b"secret-pass");
        b
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("tinsley-account-name-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmp dir");
        dir
    }

    #[test]
    fn safe_and_unsafe_account_name_table() {
        let max96 = "a".repeat(96);
        let long97 = "a".repeat(97);
        for name in [
            "tester1",
            "qa_clone-1",
            "A",
            "_",
            "-",
            "abc_123-XYZ",
            max96.as_str(),
        ] {
            assert!(is_safe_account_name(name), "expected safe: {name:?}");
        }
        for name in [
            String::new(),
            " ".to_string(),
            "a b".to_string(),
            "/".to_string(),
            "\\".to_string(),
            "..".to_string(),
            "a/b".to_string(),
            "../x".to_string(),
            "a\\b".to_string(),
            "tester.1".to_string(),
            "tester1\n".to_string(),
            "用户".to_string(),
            "é".to_string(),
            long97.clone(),
        ] {
            assert!(!is_safe_account_name(&name), "expected unsafe: {name:?}");
        }
    }

    #[test]
    fn login_validation_accepts_only_safe_utf8_names() {
        let max96 = "b".repeat(96);
        for name in ["tester1", "qa_clone-1", max96.as_str()] {
            assert_eq!(validate_login_account(&login_body(name.as_bytes())), Ok(name.to_string()));
        }

        let long97 = "c".repeat(97);
        for name in ["", " ", "a/b", "..", "a\\b", "用户", long97.as_str()] {
            let rej = validate_login_account(&login_body(name.as_bytes()))
                .expect_err("unsafe name must be rejected");
            assert_eq!(rej, LoginAccountRejection::UnsafeName { len: name.len() });
        }

        // Non-UTF-8 field 1 and missing field 1 are rejected too.
        assert_eq!(
            validate_login_account(&login_body(&[0xff, 0xfe])),
            Err(LoginAccountRejection::NonUtf8 { len: 2 })
        );
        assert_eq!(
            validate_login_account(&[]),
            Err(LoginAccountRejection::UnsafeName { len: 0 })
        );
    }

    #[test]
    fn rejection_log_text_never_contains_raw_poison() {
        let poison = "../secret-account";
        let rej = validate_login_account(&login_body(poison.as_bytes())).unwrap_err();
        let text = rej.to_string();
        assert!(!text.contains("secret-account"), "raw name leaked: {text}");
        assert!(!text.contains("../"), "raw path leaked: {text}");
        assert!(text.contains(&format!("len={}", poison.len())));
    }

    #[test]
    fn unsafe_login_is_rejected_before_account_state_and_returns_refusal() {
        let dir = temp_dir("reject");
        // Validation is pure: it runs before account assignment, mail push,
        // UDP session update and progress/welcome/roster/save calls, so an
        // unsafe name cannot create or touch any file.
        let rej = validate_login_account(&login_body(b"../tester1")).unwrap_err();
        assert_eq!(rej, LoginAccountRejection::UnsafeName { len: 10 });
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(entries.is_empty(), "rejected login must not write files");

        // The reply the handler sends on rejection is a non-zero refusal with
        // no success fields (no brief_role/userid/world_id).
        let body = proto::sc_account_login_refusal(proto::LOGIN_RESULT_REFUSED);
        let f = proto::parse_fields(&body);
        assert_eq!(proto::field_varint(&f, 1), Some(1805));
        assert!(proto::field_varint(&f, 1).unwrap_or(0) != 0);
        assert_eq!(proto::field_varint(&f, 3), None);
        assert!(proto::field_bytes(&f, 6).is_none());
        assert!(proto::field_bytes(&f, 8).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn login_plaintext_frames_are_marked_for_log_redaction() {
        let login_pt = proto::build_envelope(proto::CMD_CS_ACCOUNT_LOGIN, &login_body(b"alice"));
        assert!(is_redacted_app_plaintext(&login_pt));
        let other_pt = proto::build_envelope(proto::CMD_CS_ROLE_LOGIN, &login_body(b"alice"));
        assert!(!is_redacted_app_plaintext(&other_pt));
        assert!(!is_redacted_app_plaintext(b"not-an-envelope"));
    }

    #[test]
    fn db_login_password_validation_is_bounded_and_never_echoes_secret() {
        let mut ok = Vec::new();
        proto::put_bytes_field(&mut ok, 1, b"alice");
        proto::put_bytes_field(&mut ok, 2, b"Super-Secret-Pass-123!");
        assert_eq!(
            validate_login_password(&ok).unwrap(),
            "Super-Secret-Pass-123!"
        );

        let mut only_user = Vec::new();
        proto::put_bytes_field(&mut only_user, 1, b"alice");
        assert_eq!(
            validate_login_password(&only_user),
            Err(LoginPasswordRejection::Missing)
        );

        let mut empty = Vec::new();
        proto::put_bytes_field(&mut empty, 1, b"alice");
        proto::put_bytes_field(&mut empty, 2, b"");
        assert_eq!(
            validate_login_password(&empty),
            Err(LoginPasswordRejection::Missing)
        );

        let mut bad = Vec::new();
        proto::put_bytes_field(&mut bad, 1, b"alice");
        proto::put_bytes_field(&mut bad, 2, &[0xff, 0xfe]);
        let rej = validate_login_password(&bad).unwrap_err();
        assert_eq!(rej, LoginPasswordRejection::NonUtf8 { len: 2 });
        assert!(!rej.to_string().contains("255"));

        let long = vec![b'x'; LOGIN_PASSWORD_MAX_BYTES + 1];
        let mut big = Vec::new();
        proto::put_bytes_field(&mut big, 1, b"alice");
        proto::put_bytes_field(&mut big, 2, &long);
        let rej = validate_login_password(&big).unwrap_err();
        assert_eq!(
            rej,
            LoginPasswordRejection::TooLong {
                len: LOGIN_PASSWORD_MAX_BYTES + 1
            }
        );
        assert!(!rej.to_string().contains("xxxx"));
        assert!(!rej.to_string().contains("Super-Secret"));
    }
}

#[cfg(test)]
mod g3_redirection_tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "tinsley-gw-g3-{}-{}-{}",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[tokio::test]
    async fn gateway_helpers_redirect_to_cache_and_write_no_account_files() {
        let dir = temp_dir("helpers");
        let dir_task = dir.clone();
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test(crate::g3::default_test_envelope());
            let acct = "cachetest";

            save_unlock_read(&dir_task, acct, &[3, 4]);
            assert_eq!(load_unlock_read(&dir_task, acct), vec![3, 4]);

            let mut cs = CollectState::default();
            cs.next_id = 1_000_000_009;
            cs.items.push(CollectItem {
                uniq: 11,
                cfg: 2,
                status: 1,
                status_time: 3,
                block: 4,
                loc: [1, 2, 3],
                from_id: 0,
                from_loc: None,
                rewarded: false,
            });
            save_collect_state(&dir_task, acct, &cs);
            let cs2 = load_collect_state(&dir_task, acct);
            assert_eq!(cs2.items.len(), 1);
            assert_eq!(cs2.next_id, 1_000_000_009);

            interact_state_set(&dir_task, acct, 1, 22, 2);
            let is = load_interact_state(&dir_task, acct);
            assert_eq!(is.items.len(), 1);
            assert_eq!(is.items[0].inst_id, 22);

            set_npc_interact_record(&dir_task, acct, 99, 2);
            let ns = load_npc_interact_records(&dir_task, acct);
            assert_eq!(ns.records.len(), 1);
            assert_eq!(ns.records[0].npc_id, 99);

            let mut gs = GuideStore::default();
            gs.guides.insert(5, (2, true, false));
            gs.events.insert(6, "abcd".into());
            gs.rewarded.insert(7);
            save_guide_store(&dir_task, acct, &gs);
            let gs2 = load_guide_store(&dir_task, acct);
            assert_eq!(gs2.guides.get(&5), Some(&(2, true, false)));
            assert_eq!(gs2.events.get(&6).map(|s| s.as_str()), Some("abcd"));
            assert!(gs2.rewarded.contains(&7));

            let mut ws = WorldState::default();
            ws.savepoints.push(8);
            ws.current_savepoint = 8;
            ws.host_map_id = 100_001_001_001;
            ws.host_pos = [1, 2, 3];
            ws.discovered_subregions.push(9);
            save_world_state(&dir_task, acct, &ws);
            let ws2 = load_world_state(&dir_task, acct);
            assert_eq!(ws2.current_savepoint, 8);
            assert_eq!(ws2.discovered_subregions, vec![9]);

            assert_eq!(touch_login_days(&dir_task, acct), 1);
            assert_eq!(touch_login_days(&dir_task, acct), 1, "same-day repeat in one session does not double-increment");
            assert_eq!(load_login_days(&dir_task, acct), 1);

            let mut nst = NewbieState::default();
            nst.newbies.insert(1, (2, true, false));
            nst.stages.insert(1, (true, false));
            save_newbie_state(&dir_task, acct, &nst);
            let nst2 = load_newbie_state(&dir_task, acct);
            assert_eq!(nst2.newbies.get(&1), Some(&(2, true, false)));

            let mut act = HashMap::new();
            act.insert(55, (1, true, false));
            save_acttask_state(&dir_task, acct, &act);
            assert_eq!(load_acttask_state(&dir_task, acct).get(&55), Some(&(1, true, false)));

            let mut mst = MailState::default();
            mst.delivered.push(1);
            mst.read.push(1);
            save_mail_state(&dir_task, acct, &mst);
            let mst2 = load_mail_state(&dir_task, acct);
            assert_eq!(mst2.delivered, vec![1]);
            assert_eq!(mst2.read, vec![1]);
            save_claimed_mails(&dir_task, acct, &[2, 1]);
            let mut claimed_loaded = load_claimed_mails(&dir_task, acct);
            claimed_loaded.sort_unstable();
            assert_eq!(claimed_loaded, vec![1, 2]);

            save_roster(&dir_task, acct, &[1001, 1002]);
            assert_eq!(load_roster(&dir_task, acct, 1001), vec![1001, 1002]);

            let mut team = vec![(proto::owned_inst_id(1001), 1001u32)];
            let mut gems = proto::TeamGems::new();
            gems.insert(proto::owned_inst_id(1001), vec![proto::GemSlot { slot: 1, item_id: 21_501_028, state: 1 }]);
            save_team(&dir_task, acct, &team, 1, &gems);
            let (lt, ls, lg) = load_team(&dir_task, acct).expect("team from cache");
            assert_eq!(lt, team);
            assert_eq!(ls, 1);
            assert_eq!(lg, gems);
            team.clear();

            let mut completed = std::collections::HashSet::new();
            completed.insert(10);
            let mut claimed = std::collections::HashSet::new();
            claimed.insert(11);
            save_ach_sets(&dir_task, acct, &completed, &claimed);
            assert!(load_ach_set(&dir_task, acct, "completed").contains(&10));
            assert!(load_ach_set(&dir_task, acct, "claimed").contains(&11));

            let mut chars = HashMap::new();
            chars.insert(7_362_406_472_674_001_001u64, (4u32, 12u32));
            save_chars(&dir_task, acct, &chars);
            assert_eq!(
                load_chars(&dir_task, acct).get(&7_362_406_472_674_001_001u64),
                Some(&(4, 12))
            );

            save_wallet(&dir_task, acct, 555);
            assert_eq!(load_wallet(&dir_task, acct), 555);

            save_progress(
                &dir_task,
                acct,
                123,
                1,
                b"Role",
                b"",
                true,
                1002,
                &None,
                &[(1001, 2)],
            );
            let p = progress::Progress::load_for(&dir_task, acct).expect("progress from cache");
            assert_eq!(p.role_name, "Role");
            assert_eq!(p.map_id, 1002);
            assert_eq!(p.items, vec![(1001, 2)]);

            let names: Vec<String> = std::fs::read_dir(&dir_task)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert!(names.is_empty(), "unexpected files written: {names:?}");
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn db_mail_available_uses_loaded_store_rows_and_claim_does_not_write_ledger() {
        let dir = temp_dir("mail");
        let dir_task = dir.clone();
        let welcome_rows = vec![serde_json::json!({
            "mail_id": 900000001u64,
            "sender": "Steward",
            "subject": "Welcome Snapshot",
            "body": "Immutable body",
            "attachments": [{"item_id": "11500003", "count": 2}],
            "created_at_ms": 1_700_000_000_000i64,
            "delivered_at_ms": 1_700_000_000_000i64,
            "claimed_at_ms": null,
            "expires_at_ms": null
        })];
        let admin_rows = vec![serde_json::json!({
            "mail_id": 1001u64,
            "sender": "Admin",
            "subject": "Admin Subject",
            "body": "Admin Body",
            "attachments": [{"item_id": 40001, "count": 1}],
            "created_at_ms": 1_700_000_000_000i64,
            "expires_at": 4_000_000_000_000i64,
            "created_by": "test",
            "recipient_account_id": null,
            "account_label": "acct",
            "delivered_at": null,
            "delivered_at_ms": null
        })];
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test_with_mail(
                crate::g3::default_test_envelope(),
                welcome_rows,
                admin_rows,
            );
            let st = MailState::default();
            let avail = mail_available(&dir_task, "acct", &st);
            let ids: Vec<u64> = avail.iter().map(|m| m.id).collect();
            assert!(ids.contains(&1), "static mail remains available");
            assert!(ids.contains(&1001), "db admin mail available");
            assert!(ids.contains(&900000001), "db welcome mail available");
            let w = avail.iter().find(|m| m.id == 900000001).unwrap();
            assert_eq!(w.title, "Welcome Snapshot");
            assert_eq!(w.body, "Immutable body");
            assert_eq!(w.sender, "Steward");
            assert_eq!(w.items, vec![(11_500_003, 2)]);
            let a = avail.iter().find(|m| m.id == 1001).unwrap();
            assert_eq!(a.title, "Admin Subject");
            assert_eq!(a.items, vec![(40001, 1)]);

            let mut mst = MailState::default();
            let mut items: Vec<(u32, u32)> = Vec::new();
            let mut wallet = 0u64;
            let mut pstate = crate::progression::State::default();
            let mut ach = crate::achievements::State {
                progress: HashMap::new(),
                completed: std::collections::HashSet::new(),
                claimed: std::collections::HashSet::new(),
                claimed_groups: std::collections::HashSet::new(),
                finish_time: HashMap::new(),
            };
            let mut roster: Vec<u32> = Vec::new();
            let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
            let newly = claim_mail_items(
                &dir_task,
                "acct",
                &[900000001],
                &mut mst,
                &mut items,
                &mut wallet,
                &mut pstate,
                &mut ach,
                &mut roster,
                &mut out,
            );
            assert_eq!(newly, vec![900000001]);
            assert!(mst.claimed.contains(&900000001));
            assert!(mst.read.contains(&900000001));
            assert!(mst.delivered.contains(&900000001));
            let cached = load_mail_state(&dir_task, "acct");
            assert!(cached.claimed.contains(&900000001));
            // No welcome ledger / account files written.
            let names: Vec<String> = std::fs::read_dir(&dir_task)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert!(names.is_empty(), "unexpected files written: {names:?}");
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn db_url() -> Option<String> {
        for key in ["TINSLEY_TEST_SERVER_URL", "TINSLEY_DATABASE_URL"] {
            if let Ok(v) = std::env::var(key) {
                let v = v.trim();
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
        None
    }

    #[tokio::test]
    async fn real_db_session_commit_reload_mail_welcome_and_superseded_rejection() {
        let Some(url) = db_url() else {
            eprintln!(
                "SKIP: set TINSLEY_TEST_SERVER_URL or TINSLEY_DATABASE_URL to run the G3 server DB persistence test"
            );
            return;
        };
        use tinsley_store::{
            G3WriteOptions, RegisterAccountRequest, RegistrationPolicy, SecondLoginPolicy, Store,
            StoreConfig, StoreError,
        };
        use sqlx::Connection as _;

        let mut lock_conn = sqlx::PgConnection::connect(&url)
            .await
            .expect("connect advisory-lock connection");
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(0x4732_5445_5354_4C4Fi64)
            .execute(&mut lock_conn)
            .await
            .expect("acquire cross-process test lock");

        let store = Store::connect(&url, StoreConfig::default().with_max_connections(4))
            .await
            .expect("connect server store");
        store
            .check_schema_version()
            .await
            .expect("database schema must be current (run tinsley-db migrate)");

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let uname = format!("g3srv{:x}{:x}", nanos & 0xffffff, (nanos >> 24) & 0xffff);
        let password = "G3-Server-Test-Passphrase-2026!";
        let resp = store
            .register_account(&RegisterAccountRequest {
                username: uname.clone(),
                password: password.to_string(),
                display_name: None,
                invite_code: None,
                policy: RegistrationPolicy::OperatorOnly,
                actor: "operator:g3-server-test".to_string(),
                idempotency_key: None,
                existing_account: false,
            })
            .await
            .expect("register disposable g3 test account");
        let instance = store
            .register_server_instance("server", Some(4321), None, serde_json::json!({"gate": 7001}))
            .await
            .expect("register server instance");
        let lease = store
            .login_with_password(&uname, password, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("login lease")
            .lease;
        let lease_old = lease.clone();
        let db = GatewayDb {
            store: Arc::new(store.clone()),
            instance_id: instance,
            second_login_policy: SecondLoginPolicy::Takeover,
            lease_secs: 60,
        };
        let dir = temp_dir("db");
        let dir_task = dir.clone();
        let acct_task = uname.clone();

        // --- session 1: initialize from DB, mutate via helpers, commit ---
        let store_check = store.clone();
        let account_id_pk = resp.account_id.0;
        let handle1 = crate::g3::new_handle();
        let db1 = db.clone();
        crate::g3::run_with_handle(handle1, async move {
            crate::g3::init_session(&db1, lease.clone())
                .await
                .expect("init session from DB");
            assert!(
                progress::Progress::load_for(&dir_task, &acct_task).is_none(),
                "fresh DB account has no progress row"
            );
            let mut p = progress::Progress::default();
            p.role_id = resp.role_id as u64;
            p.gender = 1;
            p.role_name = "DbTester".into();
            p.named = true;
            p.map_id = 1001;
            p.items = vec![(1001, 3)];
            p.save_for(&dir_task, &acct_task);

            let mut pstate = crate::progression::State::load(&dir_task, &acct_task)
                .unwrap_or_default();
            pstate.team_level = 3;
            pstate.set_wallet(1, 777);
            pstate.add_money(2, 9);
            let inst = proto::owned_inst_id(1001);
            pstate.ensure_char(inst);
            if let Some(ch) = pstate.chars.get_mut(&inst.to_string()) {
                ch.level = 4;
                ch.exp = 20;
            }
            pstate.save(&dir_task, &acct_task).unwrap();

            let mut ach = crate::achievements::State {
                progress: HashMap::new(),
                completed: std::collections::HashSet::new(),
                claimed: std::collections::HashSet::new(),
                claimed_groups: std::collections::HashSet::new(),
                finish_time: HashMap::new(),
            };
            ach.progress.insert(10, 1);
            ach.completed.insert(10);
            ach.finish_time.insert(10, 1234);
            ach.save(&dir_task, &acct_task);

            let roster = vec![1001u32];
            save_roster(&dir_task, &acct_task, &roster);
            let team = vec![(inst, 1001u32)];
            let team_slot = 1u32;
            let mut gems = proto::TeamGems::new();
            gems.insert(inst, vec![proto::GemSlot { slot: 1, item_id: 21_501_028, state: 1 }]);
            save_team(&dir_task, &acct_task, &team, team_slot, &gems);
            let mut char_state = HashMap::new();
            char_state.insert(inst, (4u32, 20u32));
            save_chars(&dir_task, &acct_task, &char_state);
            save_wallet(&dir_task, &acct_task, 777);
            save_unlock_read(&dir_task, &acct_task, &[5, 6]);
            let mut cs = CollectState::default();
            cs.next_id = 1_000_000_005;
            cs.items.push(CollectItem {
                uniq: 10,
                cfg: 2,
                status: 1,
                status_time: 3,
                block: 4,
                loc: [1, 2, 3],
                from_id: 0,
                from_loc: None,
                rewarded: false,
            });
            save_collect_state(&dir_task, &acct_task, &cs);
            interact_state_set(&dir_task, &acct_task, 1, 22, 2);
            set_npc_interact_record(&dir_task, &acct_task, 99, 2);
            let mut gs = GuideStore::default();
            gs.guides.insert(5, (2, true, false));
            save_guide_store(&dir_task, &acct_task, &gs);
            let mut ws = WorldState::default();
            ws.savepoints.push(8);
            ws.current_savepoint = 8;
            save_world_state(&dir_task, &acct_task, &ws);
            let days = touch_login_days(&dir_task, &acct_task);
            assert_eq!(days, 1);
            let mut ns = NewbieState::default();
            ns.stages.insert(1, (true, false));
            save_newbie_state(&dir_task, &acct_task, &ns);
            let mut act = HashMap::new();
            act.insert(55, (1, true, false));
            save_acttask_state(&dir_task, &acct_task, &act);
            let mut mst = MailState::default();
            mst.delivered.push(1);
            mst.read.push(1);
            save_mail_state(&dir_task, &acct_task, &mst);
            let mut aq = crate::affinity_quest::Store::default();
            aq.quotas.insert(
                "q1".into(),
                crate::affinity_quest::QuotaEntry {
                    task_id: 1,
                    action_id: 2,
                    recipient: 3,
                    step_idx: 4,
                    original_count: 1,
                    remaining: 1,
                    consumed: 0,
                    prepared: true,
                },
            );
            crate::affinity_quest::save(&dir_task, &acct_task, &aq).unwrap();
            let mut ls = crate::story_letters::LetterStore::default();
            ls.delivered.push(31150007);
            crate::story_letters::save(&dir_task, &acct_task, &ls).unwrap();

            let task_state: Option<TaskState> = None;
            let items: Vec<(u32, u32)> = vec![(1001, 3)];
            let wallet = 777u64;
            let snap = crate::g3::BoundarySnapshot {
                role_id: resp.role_id as u64,
                role_gender: 1,
                role_name: b"DbTester",
                second_role_name: b"",
                role_named: true,
                current_map: 1001,
                task_state: &task_state,
                items: &items,
                pstate: &pstate,
                ach: &ach,
                roster: &roster,
                team: &team,
                team_slot,
                team_gems: &gems,
                chars: &char_state,
                wallet,
            };
            let boundary_env = crate::g3::boundary_envelope(&snap).expect("boundary envelope");
            let env_noop = boundary_env.clone();
            let res = crate::g3::commit_boundary(boundary_env, G3WriteOptions::default())
                .await
                .expect("commit")
                .expect("commit result");
            assert_eq!(res.revision.value(), 1);
            let noop = crate::g3::commit_boundary(env_noop, G3WriteOptions::default())
                .await
                .expect("unchanged commit");
            assert!(noop.is_none(), "unchanged state must not rewrite or bump revision");
            let rev_after_noop: i64 = sqlx::query_scalar(
                "SELECT state_rev FROM game.accounts WHERE account_id = $1",
            )
            .bind(account_id_pk)
            .fetch_one(store_check.pool())
            .await
            .unwrap();
            assert_eq!(rev_after_noop, 1, "read-only/no-op must not bump state_rev");
            let names: Vec<String> = std::fs::read_dir(&dir_task)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                names.is_empty(),
                "DB mode must not write account save files: {names:?}"
            );
        })
        .await;

        // Verify committed state is in PostgreSQL.
        let loaded = store
            .load_account_state(resp.account_id)
            .await
            .expect("load committed account state");
        assert_eq!(loaded["progress"]["role_name"], "DbTester");
        assert_eq!(loaded["progress"]["items"], serde_json::json!([[1001, 3]]));
        assert_eq!(loaded["progression"]["wallet"]["1"], 777);
        assert_eq!(loaded["progression"]["wallet"]["2"], 9);
        assert_eq!(loaded["progression"]["team_level"], 3);
        assert_eq!(loaded["roster"], serde_json::json!([1001]));
        assert_eq!(loaded["wallet"], 777);
        assert_eq!(loaded["documents"]["unlock_read"], serde_json::json!([5, 6]));
        assert_eq!(loaded["documents"]["events"], 1);
        assert_eq!(loaded["mail_state"]["delivered"], serde_json::json!([1]));
        assert_eq!(loaded["documents"]["affinity_quest"]["quotas"]["q1"]["prepared"], true);
        assert_eq!(loaded["documents"]["story_letters"]["delivered"], serde_json::json!([31150007]));
        assert!(loaded["achievements"]["completed"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(10)));

        // Reconnect (new session context) reloads the committed state.
        let lease2 = store
            .login_with_password(&uname, password, instance, 2, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("second login takeover")
            .lease;
        let handle2 = crate::g3::new_handle();
        let dir_task2 = dir.clone();
        let acct_task2 = uname.clone();
        crate::g3::run_with_handle(handle2, async move {
            crate::g3::init_session(&db, lease2.clone())
                .await
                .expect("init session 2");
            let p = progress::Progress::load_for(&dir_task2, &acct_task2)
                .expect("progress reloaded from DB");
            assert_eq!(p.role_name, "DbTester");
            assert_eq!(p.map_id, 1001);
            assert_eq!(p.items, vec![(1001, 3)]);
            let st = crate::progression::State::load(&dir_task2, &acct_task2)
                .expect("progression reloaded from DB");
            assert_eq!(st.wallet(1), 777);
            assert_eq!(st.team_level, 3);
            assert_eq!(
                st.chars.get(&proto::owned_inst_id(1001).to_string()).map(|c| c.level),
                Some(4)
            );
            assert_eq!(load_roster(&dir_task2, &acct_task2, 1001), vec![1001]);
            let (team, slot, gems) = load_team(&dir_task2, &acct_task2).expect("team reloaded");
            assert_eq!(team, vec![(proto::owned_inst_id(1001), 1001)]);
            assert_eq!(slot, 1);
            assert!(gems.get(&proto::owned_inst_id(1001)).is_some());
            assert_eq!(load_chars(&dir_task2, &acct_task2).get(&proto::owned_inst_id(1001)), Some(&(4, 20)));
            assert_eq!(load_wallet(&dir_task2, &acct_task2), 777);
            assert_eq!(load_unlock_read(&dir_task2, &acct_task2), vec![5, 6]);
            assert_eq!(load_collect_state(&dir_task2, &acct_task2).items.len(), 1);
            assert_eq!(load_interact_state(&dir_task2, &acct_task2).items.len(), 1);
            assert_eq!(load_npc_interact_records(&dir_task2, &acct_task2).records.len(), 1);
            assert_eq!(load_guide_store(&dir_task2, &acct_task2).guides.get(&5), Some(&(2, true, false)));
            assert_eq!(load_world_state(&dir_task2, &acct_task2).current_savepoint, 8);
            assert_eq!(load_login_days(&dir_task2, &acct_task2), 1);
            assert_eq!(load_newbie_state(&dir_task2, &acct_task2).stages.get(&1), Some(&(true, false)));
            assert_eq!(load_acttask_state(&dir_task2, &acct_task2).get(&55), Some(&(1, true, false)));
            let ms = load_mail_state(&dir_task2, &acct_task2);
            assert_eq!(ms.delivered, vec![1]);
            assert_eq!(ms.read, vec![1]);
            let ach = crate::achievements::State::load(&dir_task2, &acct_task2);
            assert!(ach.completed.contains(&10));
            assert_eq!(crate::affinity_quest::load(&dir_task2, &acct_task2).quotas.len(), 1);
            assert_eq!(
                crate::story_letters::load(&dir_task2, &acct_task2).delivered,
                vec![31150007]
            );
        })
        .await;

        // Stale/superseded session cannot commit.
        let err = store
            .commit_account_state(&lease_old, &loaded, &G3WriteOptions::default())
            .await
            .expect_err("superseded lease must be rejected");
        assert!(
            matches!(
                err,
                StoreError::SessionSuperseded
                    | StoreError::SessionExpired
                    | StoreError::StaleRevision { .. }
                    | StoreError::AccountInactive
            ),
            "unexpected stale error: {err:?}"
        );

        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(0x4732_5445_5354_4C4Fi64)
            .execute(&mut lock_conn)
            .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn db_mode_udp_world_updates_drain_into_session_once_and_emit_frames() {
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test(crate::g3::default_test_envelope());
            let dir = temp_dir("udpworld");
            let acct = "udpacct";
            record_pending_udp_world(acct, 100_001_001_007, [4, 5, 6], Some(100_001_001));
            let frames = drain_pending_udp_world(&dir, acct);
            assert_eq!(
                frames.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
                vec![21204, 21205],
                "first drain emits unlock/update frames"
            );
            let ws = load_world_state(&dir, acct);
            assert_eq!(ws.host_map_id, 100_001_001_007);
            assert_eq!(ws.host_pos, [4, 5, 6]);
            assert_eq!(ws.discovered_subregions, vec![100_001_001_007]);
            assert!(drain_pending_udp_world(&dir, acct).is_empty());
            let _ = std::fs::remove_dir_all(&dir);
        })
        .await;
    }

    #[tokio::test]
    async fn db_mode_notify_wakes_live_session_without_building_frames() {
        let dir = temp_dir("dbnotify");
        let dir_task = dir.clone();
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test(crate::g3::default_test_envelope());
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            register_mail_push("dbacct", 9101, tx);
            // Blueprint resolves recipients by display name; DB sessions are
            // registered under the normalized (lowercase) account name.
            let n = notify_mail_accounts(&dir_task, &["DBacct".to_string()]);
            assert_eq!(n, 1, "case-insensitive DB session match wakes one connection");
            let wake = rx.try_recv().expect("wake marker queued");
            assert!(wake.is_empty(), "DB mode wake carries no prebuilt frames");
            // Duplicate spellings for one target must not double-wake.
            let n2 = notify_mail_accounts(&dir_task, &["dbacct".to_string(), "DBACCT".to_string()]);
            assert_eq!(n2, 1);
            assert!(rx.try_recv().unwrap().is_empty());
            unregister_mail_push("dbacct", 9101);
            assert_eq!(notify_mail_accounts(&dir_task, &["DBacct".to_string()]), 0);
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn db_mode_mail_delivery_ids_noted_only_on_push_or_list() {
        let dir = temp_dir("mailnote");
        let dir_task = dir.clone();
        let admin_rows = vec![
            serde_json::json!({
                "mail_id": 1001u64,
                "sender": "Admin",
                "subject": "Pushed",
                "body": "Body",
                "attachments": [],
                "created_at_ms": 1_700_000_000_000i64,
                "expires_at": 4_000_000_000_000i64,
                "created_by": "test",
                "recipient_account_id": null,
                "account_label": "acct",
                "delivered_at": null,
                "delivered_at_ms": null
            }),
            serde_json::json!({
                "mail_id": 1002u64,
                "sender": "Admin",
                "subject": "Claimed only",
                "body": "Body",
                "attachments": [],
                "created_at_ms": 1_700_000_000_000i64,
                "expires_at": 4_000_000_000_000i64,
                "created_by": "test",
                "recipient_account_id": null,
                "account_label": "acct",
                "delivered_at": null,
                "delivered_at_ms": null
            }),
        ];
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test_with_mail(
                crate::g3::default_test_envelope(),
                Vec::new(),
                admin_rows,
            );
            // Direct claim of an unseen admin mail marks mail_state.delivered
            // but must not queue a delivery timestamp.
            let mut mst = MailState::default();
            let mut items: Vec<(u32, u32)> = Vec::new();
            let mut wallet = 0u64;
            let mut pstate = crate::progression::State::default();
            let mut ach = crate::achievements::State {
                progress: HashMap::new(),
                completed: std::collections::HashSet::new(),
                claimed: std::collections::HashSet::new(),
                claimed_groups: std::collections::HashSet::new(),
                finish_time: HashMap::new(),
            };
            let mut roster: Vec<u32> = Vec::new();
            let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
            let newly = claim_mail_items(
                &dir_task,
                "acct",
                &[1002],
                &mut mst,
                &mut items,
                &mut wallet,
                &mut pstate,
                &mut ach,
                &mut roster,
                &mut out,
            );
            assert_eq!(newly, vec![1002]);
            assert!(
                crate::g3::take_pending_admin_mail_deliveries_for_test().is_empty(),
                "claim must not queue admin.mail_recipients.delivered_at"
            );
            // Push delivery of 1001 queues 1001 (and static mail ids), not the
            // already-delivered/claimed 1002.
            let frames = build_mail_push_frames(&dir_task, "acct");
            assert!(!frames.is_empty());
            let pending = crate::g3::take_pending_admin_mail_deliveries_for_test();
            assert!(pending.contains(&1001), "push delivery queued: {pending:?}");
            assert!(!pending.contains(&1002), "claimed-only mail not queued: {pending:?}");
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn db_mode_mail_list_queues_displayed_admin_ids() {
        let dir = temp_dir("maillistnote");
        let dir_task = dir.clone();
        let admin_rows = vec![serde_json::json!({
            "mail_id": 1003u64,
            "sender": "Admin",
            "subject": "Listed",
            "body": "Body",
            "attachments": [],
            "created_at_ms": 1_700_000_000_000i64,
            "expires_at": 4_000_000_000_000i64,
            "created_by": "test",
            "recipient_account_id": null,
            "account_label": "acct",
            "delivered_at": null,
            "delivered_at_ms": null
        })];
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test_with_mail(
                crate::g3::default_test_envelope(),
                Vec::new(),
                admin_rows,
            );
            let _ = mail_list_action_paged(&dir_task, "acct", 0, -1);
            let pending = crate::g3::take_pending_admin_mail_deliveries_for_test();
            assert!(pending.contains(&1003), "listed admin mail queued: {pending:?}");
            // Second list is a no-op and queues nothing new.
            let _ = mail_list_action_paged(&dir_task, "acct", 0, -1);
            assert!(crate::g3::take_pending_admin_mail_deliveries_for_test().is_empty());
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn real_db_session_live_policy_and_economy_refresh() {
        let server_url = ["TINSLEY_TEST_SERVER_URL", "TINSLEY_DATABASE_URL"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()));
        let migrator_url = ["TINSLEY_TEST_MIGRATOR_URL", "TINSLEY_MIGRATOR_DATABASE_URL"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()));
        let (Some(server_url), Some(migrator_url)) = (server_url, migrator_url) else {
            eprintln!("SKIP: set server and migrator DB URLs to run live policy/economy refresh test");
            return;
        };
        use sqlx::Connection as _;
        use tinsley_store::{
            RegisterAccountRequest, RegistrationPolicy, SecondLoginPolicy, Store, StoreConfig,
        };
        let mut lock_conn = sqlx::PgConnection::connect(&migrator_url)
            .await
            .expect("connect advisory-lock connection");
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(0x4732_5445_5354_4C4Fi64)
            .execute(&mut lock_conn)
            .await
            .expect("acquire cross-process test lock");
        let store = Store::connect(&server_url, StoreConfig::default().with_max_connections(4))
            .await
            .expect("connect server store");
        store
            .check_schema_version()
            .await
            .expect("schema current");
        let mut mig = sqlx::PgConnection::connect(&migrator_url)
            .await
            .expect("connect migrator connection");
        let prev_version: Option<i64> = sqlx::query_scalar(
            "SELECT active_version FROM admin.reward_policy_active WHERE singleton",
        )
        .fetch_one(&mut mig)
        .await
        .unwrap();
        let prev_profile: Option<String> =
            sqlx::query_scalar("SELECT profile_id FROM admin.economy_active WHERE singleton")
                .fetch_one(&mut mig)
                .await
                .unwrap();
        sqlx::query("UPDATE admin.reward_policy_active SET active_version = NULL WHERE singleton")
            .execute(&mut mig)
            .await
            .unwrap();
        sqlx::query("UPDATE admin.economy_active SET profile_id = NULL WHERE singleton")
            .execute(&mut mig)
            .await
            .unwrap();
        let v1: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version), 0) + 1 FROM admin.reward_policy_versions",
        )
        .fetch_one(&mut mig)
        .await
        .unwrap();
        let v2 = v1 + 1;
        let p1 = format!("srv_policy_{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
        let p2 = format!("{p1}_b");
        sqlx::query(
            "INSERT INTO admin.reward_policy_versions (version, policy, created_by) \
             VALUES ($1, $2, 'server-test'), ($3, $4, 'server-test')",
        )
        .bind(v1)
        .bind(serde_json::json!({"global": {"item_multiplier": 2.0}}))
        .bind(v2)
        .bind(serde_json::json!({"global": {"item_multiplier": 3.0}}))
        .execute(&mut mig)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO admin.economy_profiles (profile_id, profile, created_by) \
             VALUES ($1, $2, 'server-test'), ($3, $4, 'server-test')",
        )
        .bind(&p1)
        .bind(serde_json::json!({"schema": 1, "fields": {"max_stamina": 500, "stamina_regen_max": 240}}))
        .bind(&p2)
        .bind(serde_json::json!({"schema": 1, "fields": {"max_stamina": 640, "stamina_regen_max": 240}}))
        .execute(&mut mig)
        .await
        .unwrap();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let uname = format!("g3cfg{:x}{:x}", nanos & 0xffffff, (nanos >> 24) & 0xffff);
        let password = "G3-Server-Test-Passphrase-2026!";
        let resp = store
            .register_account(&RegisterAccountRequest {
                username: uname.clone(),
                password: password.to_string(),
                display_name: None,
                invite_code: None,
                policy: RegistrationPolicy::OperatorOnly,
                actor: "operator:g3-server-test".to_string(),
                idempotency_key: None,
                existing_account: false,
            })
            .await
            .expect("register");
        let instance = store
            .register_server_instance("server", Some(4322), None, serde_json::json!({"gate": 7002}))
            .await
            .expect("instance");
        let lease = store
            .login_with_password(&uname, password, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("login")
            .lease;
        let db = GatewayDb {
            store: Arc::new(store.clone()),
            instance_id: instance,
            second_login_policy: SecondLoginPolicy::Takeover,
            lease_secs: 60,
        };
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let _ = crate::progression::init(&root);
        let _ = crate::systems::init(&root);
        let dir = temp_dir("livecfg");
        let dir_task = dir.clone();
        let lease_task = lease.clone();
        let db_task = db.clone();
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::init_session(&db_task, lease_task).await.expect("init session");
            // No active rows: identity policy / authored stamina defaults and
            // no fallback to a local blueprint file.
            let r0 = crate::reward_policy::apply_reward_policy(
                &dir_task,
                tinsley_policy::SOURCE_QUEST,
                tinsley_policy::CATEGORY_MAIN_QUEST,
                &[(101, 2)],
            );
            assert_eq!(r0.policy_version, 0);
            assert_eq!(r0.rewards, vec![(101, 2)]);
            assert_eq!(crate::g3::economy_profile_doc(), Some(serde_json::json!({})));

            sqlx::query(
                "UPDATE admin.reward_policy_active SET active_version = $1 WHERE singleton",
            )
            .bind(v1)
            .execute(&mut mig)
            .await
            .unwrap();
            sqlx::query("UPDATE admin.economy_active SET profile_id = $1 WHERE singleton")
                .bind(&p1)
                .execute(&mut mig)
                .await
                .unwrap();
            assert!(crate::g3::refresh_config_from_store().await.unwrap());
            let r1 = crate::reward_policy::apply_reward_policy(
                &dir_task,
                tinsley_policy::SOURCE_QUEST,
                tinsley_policy::CATEGORY_MAIN_QUEST,
                &[(101, 2)],
            );
            assert_eq!(r1.policy_version, v1 as u64);
            assert_eq!(r1.rewards, vec![(101, 4)]);
            assert_eq!(
                crate::g3::economy_profile_doc().unwrap()["fields"]["max_stamina"],
                serde_json::json!(500)
            );
            if let Some(cfg) = crate::progression::stamina_config_for_data_dir(&dir_task) {
                assert_eq!(cfg.max_stamina, 500, "economy refresh applied to stamina config");
            }

            // Activate the next versions and refresh again without relog.
            sqlx::query(
                "UPDATE admin.reward_policy_active SET active_version = $1 WHERE singleton",
            )
            .bind(v2)
            .execute(&mut mig)
            .await
            .unwrap();
            sqlx::query("UPDATE admin.economy_active SET profile_id = $1 WHERE singleton")
                .bind(&p2)
                .execute(&mut mig)
                .await
                .unwrap();
            assert!(crate::g3::refresh_config_from_store().await.unwrap());
            let r2 = crate::reward_policy::apply_reward_policy(
                &dir_task,
                tinsley_policy::SOURCE_QUEST,
                tinsley_policy::CATEGORY_MAIN_QUEST,
                &[(101, 2)],
            );
            assert_eq!(r2.policy_version, v2 as u64);
            assert_eq!(r2.rewards, vec![(101, 6)]);
            if let Some(cfg) = crate::progression::stamina_config_for_data_dir(&dir_task) {
                assert_eq!(cfg.max_stamina, 640);
            }

            sqlx::query(
                "UPDATE admin.reward_policy_active SET active_version = $1 WHERE singleton",
            )
            .bind(prev_version)
            .execute(&mut mig)
            .await
            .unwrap();
            sqlx::query("UPDATE admin.economy_active SET profile_id = $1 WHERE singleton")
                .bind(prev_profile)
                .execute(&mut mig)
                .await
                .unwrap();
            sqlx::query("DELETE FROM admin.reward_policy_versions WHERE version = ANY($1)")
                .bind(vec![v1, v2])
                .execute(&mut mig)
                .await
                .unwrap();
            sqlx::query("DELETE FROM admin.economy_profiles WHERE profile_id = ANY($1)")
                .bind(vec![p1, p2])
                .execute(&mut mig)
                .await
                .unwrap();
            let _ = resp;
        })
        .await;
        let _ = db.release(&lease).await;
        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(0x4732_5445_5354_4C4Fi64)
            .execute(&mut lock_conn)
            .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn db_mode_subregion_queue_fails_closed_and_is_bounded() {
        // File-mode queue stays bounded; DB-mode process flag suppresses it.
        crate::g3::set_process_db_mode(true);
        queue_subregion_frame("acct", 21204, vec![1]);
        assert!(take_pending_subregion_frames("acct").is_empty());
        crate::g3::set_process_db_mode(false);
    }
}

#[cfg(test)]
mod gameplay_remediation_tests {
    use super::*;
    use std::path::PathBuf;

    fn data_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "tinsley_gw_remediation_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn init_tables() {
        let root = data_root();
        let _ = crate::progression::init(&root);
        let _ = crate::systems::init(&root);
    }

    fn engine() -> TaskEngine {
        TaskEngine::load(&data_root()).expect("data/tasks.json must load")
    }

    fn state_at(engine: &TaskEngine, tid: u32, step_id: u32) -> TaskState {
        let steps = engine
            .tables
            .task(tid)
            .expect("task exists")
            .steps
            .clone();
        let mut st = TaskState::start(&engine.tables, tid).expect("task state");
        st.step_idx = steps
            .iter()
            .position(|s| s == &step_id.to_string())
            .expect("step exists");
        st
    }

    fn update_frame(body: &[u8]) -> (u32, u32, u64) {
        let f = proto::parse_fields(body);
        let td = proto::field_bytes(&f, 1).expect("task_data");
        let tf = proto::parse_fields(td);
        let tid = proto::field_varint(&tf, 1).unwrap_or(0) as u32;
        let update = proto::field_varint(&f, 2).unwrap_or(0) as u32;
        let step = proto::field_bytes(&tf, 3)
            .map(|sb| proto::field_varint(&proto::parse_fields(sb), 1).unwrap_or(0))
            .unwrap_or(0);
        (tid, update, step)
    }

    fn advance_frames(engine: &TaskEngine, frames: &[(u32, Vec<u8>)]) -> Vec<(u32, u32)> {
        frames
            .iter()
            .map(|(cmd, body)| {
                assert_eq!(
                    *cmd,
                    tasks::CMD_SC_TASK_PROGRESS_NTF,
                    "server wait must emit only 10302, not 10304"
                );
                let (tid, update, _step) = update_frame(body);
                (tid, update)
            })
            .collect()
    }

    fn action_echoes(frames: &[(u32, Vec<u8>)]) -> Vec<(u64, u32)> {
        frames
            .iter()
            .filter(|(c, _)| *c == tasks::CMD_SC_TASK_ACTION_UPDATE)
            .map(|(_, body)| {
                let f = proto::parse_fields(body);
                (
                    proto::field_varint(&f, 2).unwrap_or(0),
                    proto::field_varint(&f, 4).unwrap_or(0) as u32,
                )
            })
            .collect()
    }

    fn progress_frames(frames: &[(u32, Vec<u8>)]) -> Vec<(u32, u32)> {
        frames
            .iter()
            .filter(|(c, _)| *c == tasks::CMD_SC_TASK_PROGRESS_NTF)
            .map(|(_, body)| {
                let (tid, update, _step) = update_frame(body);
                (tid, update)
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn assert_letter_wait_echo(
        engine: &TaskEngine,
        dir: &Path,
        account: &str,
        items: &mut Vec<(u32, u32)>,
        roster: &[u32],
        pstate: &crate::progression::State,
        tid: u32,
        sid: u32,
        aid: u64,
        companion: Option<u64>,
        next_sid: u32,
        side: bool,
    ) {
        let mut st = state_at(engine, tid, sid);
        if let Some(c) = companion {
            st.progress.insert(c, 1);
        }
        let mut frames = Vec::new();
        assert!(
            progress_server_waits(
                engine,
                &mut st,
                pstate,
                items,
                roster,
                100_001_001_001,
                dir,
                account,
                &mut frames,
                false,
                side,
            ),
            "task {tid} step {sid}: satisfied wait {aid} must progress"
        );
        let echoes = action_echoes(&frames);
        assert!(
            echoes.contains(&(aid, 1)),
            "task {tid} step {sid}: missing 10304 echo/progress for {aid}: {echoes:?}"
        );
        assert!(
            progress_frames(&frames).contains(&(tid, tasks::UPDATE_NORMAL)),
            "task {tid} step {sid}: missing 10302 step advance: {:?}",
            progress_frames(&frames)
        );
        assert_eq!(
            st.step_id(&engine.tables),
            Some(next_sid as u64),
            "task {tid} must advance from step {sid} to {next_sid}"
        );
    }

    #[test]
    fn progression_sweep_after_10855_crosses_lv16_finalizes_99988_starts_successors_once() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("sweep");
        let account = "sweep_acct";
        let tb = crate::progression::tables().expect("progression tables");
        let mut pstate = crate::progression::State::default();
        pstate.world_level_max = 1;
        pstate.world_level = 1;
        pstate.team_level = 15;
        pstate.team_exp = 0;
        let st99988 = state_at(&engine, 99988, 9998801);
        pstate
            .side_tasks
            .insert("99988".into(), crate::progression::SideTask::from_state(&st99988));
        let mut task_state = Some(TaskState::start(&engine.tables, 41005).expect("main 41005"));
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster: Vec<u32> = vec![1001];
        let mut wallet = pstate.wallet(1);
        let mut char_state: HashMap<u64, (u32, u32)> = HashMap::new();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut pending: Vec<(u32, Vec<u8>)> = Vec::new();
        let before = progression_change_digest(
            &pstate,
            &items,
            &roster,
            wallet,
            &char_state,
            task_state.as_ref(),
        );

        // Read-only / no-op command: unchanged digest emits nothing and does
        // not write any account files.
        let (changed, frames) = progression_post_command_sweep(
            Some(&engine),
            Some(before),
            &mut pstate,
            &mut items,
            &mut roster,
            &mut wallet,
            &mut char_state,
            &mut ach,
            &mut task_state,
            &dir,
            account,
            100_001_001_001,
            0,
            1,
            b"",
            b"",
            false,
            &mut pending,
            1,
        );
        assert!(!changed, "no-op digest must not trigger a sweep");
        assert!(frames.is_empty());
        assert!(
            std::fs::read_dir(&dir).unwrap().next().is_none(),
            "read-only sweep must not rewrite persistence"
        );

        // Simulate the 10855 newbie reward grant crossing reputation Lv16.
        let need = tb.require_team_exp(15);
        let mut grant_frames = Vec::new();
        crate::progression::grant_items(
            tb,
            &mut pstate,
            &mut items,
            &mut roster,
            &[(770_004, need as u32)],
            23,
            2,
            &mut grant_frames,
        );
        assert_eq!(pstate.team_level, 16, "claim reward must cross the Lv16 gate");
        assert!(grant_frames
            .iter()
            .any(|(c, _)| *c == proto::CMD_SC_PLAYER_LEVEL_DATA));
        wallet = pstate.wallet(1);

        let (changed, frames) = progression_post_command_sweep(
            Some(&engine),
            Some(before),
            &mut pstate,
            &mut items,
            &mut roster,
            &mut wallet,
            &mut char_state,
            &mut ach,
            &mut task_state,
            &dir,
            account,
            100_001_001_001,
            0,
            1,
            b"",
            b"",
            false,
            &mut pending,
            2,
        );
        assert!(changed);
        // Official order: 10302 progress 999880100, FINISH 99988, NEW 11004,
        // NEW 11009; no 10304 echo.
        assert_eq!(
            advance_frames(&engine, &frames),
            vec![(99988, 0), (99988, 2), (11004, 1), (11009, 1)]
        );
        assert_eq!(
            frames
                .iter()
                .filter(|(_, b)| update_frame(b).0 == 11004 && update_frame(b).1 == tasks::UPDATE_NEW)
                .count(),
            1,
            "successor 11004 must be started exactly once"
        );
        assert!(pstate.completed_tasks.contains(&99988));
        assert!(!pstate.side_tasks.contains_key("99988"));
        assert!(pstate.side_tasks.contains_key("11004"));
        assert!(pstate.side_tasks.contains_key("11009"));

        // Repeat with unchanged digest: nothing emitted.
        wallet = pstate.wallet(1);
        let after = progression_change_digest(
            &pstate,
            &items,
            &roster,
            wallet,
            &char_state,
            task_state.as_ref(),
        );
        let (changed2, frames2) = progression_post_command_sweep(
            Some(&engine),
            Some(after),
            &mut pstate,
            &mut items,
            &mut roster,
            &mut wallet,
            &mut char_state,
            &mut ach,
            &mut task_state,
            &dir,
            account,
            100_001_001_001,
            0,
            1,
            b"",
            b"",
            false,
            &mut pending,
            3,
        );
        assert!(!changed2 && frames2.is_empty());

        // Even a forced changed digest cannot emit a duplicate NEW 11004.
        let (changed3, frames3) = progression_post_command_sweep(
            Some(&engine),
            Some(after.wrapping_add(1)),
            &mut pstate,
            &mut items,
            &mut roster,
            &mut wallet,
            &mut char_state,
            &mut ach,
            &mut task_state,
            &dir,
            account,
            100_001_001_001,
            0,
            1,
            b"",
            b"",
            false,
            &mut pending,
            4,
        );
        assert!(changed3);
        assert!(frames3.is_empty(), "no duplicate NEW frames on repeat sweep");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_tutorial_pull_grants_11041004_and_extra_and_advances_ownership_wait() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("tutorial");
        let account = "tutorial_acct";

        // Step 1100206101 must not pre-grant character 1004: with no pull the
        // ownership wait remains pending and the step does not advance.
        let mut no_pstate = crate::progression::State::default();
        let mut no_items: Vec<(u32, u32)> = Vec::new();
        let mut no_roster: Vec<u32> = vec![1002];
        let mut no_ach = crate::achievements::State::load(&dir, "tutorial_no");
        let mut no_st = state_at(&engine, 11002, 11002061);
        let mut no_frames = Vec::new();
        let mut no_pending = Vec::new();
        assert!(!progress_main_with_finalize(
            &engine,
            &mut no_st,
            &mut no_pstate,
            &mut no_items,
            &mut no_roster,
            &mut no_ach,
            &dir,
            "tutorial_no",
            100_001_001_001,
            &mut no_frames,
            &mut no_pending,
            1,
        ));
        assert_eq!(no_st.step_id(&engine.tables), Some(11002061));
        assert!(!no_roster.contains(&1004), "no early 1004 before a pull");

        // Advance step 11002059 -> 11002061 through the engine: no scripted
        // character grant occurs at step entry.
        let mut walk = state_at(&engine, 11002, 11002059);
        let early = engine.on_action_update(&mut walk, 1100205900, 1, 1);
        assert_eq!(walk.step_id(&engine.tables), Some(11002061));
        assert!(early.iter().all(|(c, _)| *c != proto::CMD_SC_CHARACTER_NEWCOMER));
        assert!(!no_roster.contains(&1004));

        // Fresh-account first single pull on pool 1001.
        let mut state = crate::progression::State::default();
        let mut items: Vec<(u32, u32)> = vec![(21100001, 1)];
        let mut roster: Vec<u32> = vec![1002];
        let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
        let st = state_at(&engine, 11002, 11002061);
        let task_state = Some(st);
        let before = progression_change_digest(
            &state,
            &items,
            &roster,
            0,
            &HashMap::new(),
            task_state.as_ref(),
        );
        let mut body = Vec::new();
        proto::put_varint_field(&mut body, 1, 1001);
        proto::put_varint_field(&mut body, 3, 1);
        let (cmd, _reply) = {
            let mut ctx = crate::progression_net::Ctx {
                data_dir: &dir,
                account,
                state: &mut state,
                items: &mut items,
                roster: &mut roster,
                role_gender: 1,
                role_id: 1,
                role_name: Vec::new(),
                role_named: false,
                task_state: &task_state,
                engine: Some(&engine),
                extra: &mut extra,
            };
            crate::systems_gacha::handle(10720, &body, &mut ctx).expect("gacha handler")
        };
        assert_eq!(cmd, 10721);
        assert!(roster.contains(&1004), "tutorial pull must unlock 1004");
        assert_eq!(crate::progression::bag_count(&items, 21100001), 0);
        assert_eq!(state.wallet(7), 3, "captured extra 21100003 x3");
        let cmds: Vec<u32> = extra.iter().map(|(c, _)| *c).collect();
        assert!(cmds.contains(&proto::CMD_SC_CHARACTER_NEWCOMER));
        assert!(cmds.contains(&proto::CMD_SC_PRECIOUS_AWARD));
        assert!(cmds.contains(&proto::CMD_SC_AWARD_SHOW_NTF));

        // Same-burst post-command sweep advances ownership wait 1100206101 and
        // finalizes task 11002.
        let mut task_state = task_state;
        let mut wallet = state.wallet(1);
        let mut char_state: HashMap<u64, (u32, u32)> = HashMap::new();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut pending = Vec::new();
        let (changed, frames) = progression_post_command_sweep(
            Some(&engine),
            Some(before),
            &mut state,
            &mut items,
            &mut roster,
            &mut wallet,
            &mut char_state,
            &mut ach,
            &mut task_state,
            &dir,
            account,
            100_001_001_001,
            0,
            1,
            b"",
            b"",
            false,
            &mut pending,
            2,
        );
        assert!(changed);
        let decoded = advance_frames(&engine, &frames);
        assert!(decoded.contains(&(11002, tasks::UPDATE_FINISH)));
        assert!(
            task_state
                .as_ref()
                .map(|s| s.finished.iter().any(|(t, _)| *t == 11002))
                .unwrap_or(false),
            "11002 must finish after ownership wait"
        );
        assert!(decoded.iter().any(|(tid, up)| *tid == 11003 && *up == tasks::UPDATE_NEW));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn side_task_11004072_and_11004073_progress_without_10304_on_instance_and_host_entry() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("sidewait");
        let account = "sidewait_acct";
        std::fs::write(
            dir.join("npcs.json"),
            r#"{"npcs":[{"id":12020016,"map_id":100001001001,"pos":[0,0,0],"rot":[0,0,0]}]}"#,
        )
        .unwrap();
        let mut main = Some(TaskState::start(&engine.tables, 41005).expect("main"));
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster: Vec<u32> = vec![1001];

        // Inside the Crime instance, type31 accepts the authored zone placement
        // and advances 11004072 -> 11004073 with 10302 only.
        let mut pstate = crate::progression::State::default();
        let st = state_at(&engine, 11004, 11004072);
        pstate
            .side_tasks
            .insert("11004".into(), crate::progression::SideTask::from_state(&st));
        let mut ts = st.clone();
        let mut frames = Vec::new();
        assert!(progress_server_waits(
            &engine,
            &mut ts,
            &pstate,
            &mut items,
            &roster,
            213_001_001_001,
            &dir,
            account,
            &mut frames,
            true,
            true,
        ));
        assert_eq!(ts.step_id(&engine.tables), Some(11004073));
        assert!(advance_frames(&engine, &frames).contains(&(11004, 0)));

        // Returning to host map 100001001001: unconditional side sweep
        // completes 11004072 (type31 host NPC), 11004073 (type46 return) and
        // finishes 11004 with only 10302 frames.
        let mut pstate = crate::progression::State::default();
        pstate
            .side_tasks
            .insert("11004".into(), crate::progression::SideTask::from_state(&st));
        let mut frames = Vec::new();
        let mut pending = Vec::new();
        let mut ach = crate::achievements::State::load(&dir, account);
        assert!(progress_side_waits(
            &engine,
            &mut pstate,
            &mut items,
            &mut roster,
            &mut ach,
            main.as_ref(),
            &dir,
            account,
            100_001_001_001,
            &mut frames,
            &mut pending,
            3,
        ));
        let decoded = advance_frames(&engine, &frames);
        assert_eq!(
            decoded.last().copied(),
            Some((11004, tasks::UPDATE_FINISH)),
            "11004073 return wait must finish 11004: {decoded:?}"
        );
        assert!(pstate.completed_tasks.contains(&11004));
        assert!(!pstate.side_tasks.contains_key("11004"));
        assert_eq!(
            frames
                .iter()
                .filter(|(_, b)| update_frame(b).0 == 11004 && update_frame(b).1 == tasks::UPDATE_FINISH)
                .count(),
            1
        );
        let _ = main.take();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instance_exit_restores_host_savepoint_and_temp_team_teardown_emits_23303() {
        // World context: host savepoint/position survive instance entry and
        // an in-instance savepoint sync; exiting to host restores them.
        let mut ws = WorldState::default();
        ws.savepoints = vec![12020016, 17020017];
        ws.current_savepoint = 12020016;
        ws.host_current_savepoint = 12020016;
        ws.host_map_id = 100_001_001_001;
        ws.host_pos = [154_971, 40_098, 32_216];
        assert!(apply_map_transition_world(&mut ws, 213_001_001_001, 2));
        assert_eq!(ws.active_instance_map, 213_001_001_001);
        assert_eq!(ws.current_savepoint, 12020016);
        // In-instance CS_20005 17020017 updates displayed current_savepoint
        // but not host_current_savepoint / host position.
        ws.current_savepoint = 17020017;
        assert_eq!(ws.host_current_savepoint, 12020016);
        assert_eq!(ws.host_pos, [154_971, 40_098, 32_216]);
        assert!(apply_map_transition_world(&mut ws, 100_001_001_001, 0));
        assert_eq!(ws.active_instance_map, 0);
        assert_eq!(ws.current_savepoint, 12020016);
        assert_eq!(ws.host_current_savepoint, 12020016);
        assert_eq!(ws.host_pos, [154_971, 40_098, 32_216]);

        // Temp-team teardown on host return emits 23303 for the departed map
        // team's temp character ids and leaves no active map source.
        let saved = vec![(proto::owned_inst_id(1001), 1001u32)];
        let mut pstate = crate::progression::State::default();
        let (enter, changed) = tts::sync_map_entry_ctx(
            &mut pstate,
            3_648_667_684,
            213_001_001_001,
            11004029,
            Some(&(
                8,
                vec![(1008001, 1001), (1008002, 1004), (1008003, 1006)],
                1,
            )),
            &saved,
            1,
        );
        assert!(changed);
        let added: Vec<u32> = enter.iter().map(|(c, _)| *c).collect();
        assert!(added.iter().all(|c| *c == proto::CMD_SC_TMP_CHARACTER_ADD_NTF));
        let temp_ids: Vec<u64> = tts::active_tmp_chars(&pstate)
            .iter()
            .map(|x| x.0)
            .collect();
        assert_eq!(temp_ids.len(), 3);
        let (leave, changed2) = tts::sync_map_entry_ctx(
            &mut pstate,
            3_648_667_684,
            100_001_001_001,
            0,
            None,
            &saved,
            1,
        );
        assert!(changed2);
        assert!(leave.iter().all(|(c, _)| *c == proto::CMD_SC_TMP_CHARACTER_DEL_NTF));
        let mut deleted = Vec::new();
        for (_, body) in &leave {
            let f = proto::parse_fields(body);
            if let Some(packed) = proto::field_bytes(&f, 1) {
                let mut i = 0usize;
                while let Some(v) = proto::get_varint(packed, &mut i) {
                    deleted.push(v);
                }
            }
        }
        assert_eq!(deleted, temp_ids, "23303 deletes the departed map team ids");
        assert!(tts::active_tmp_chars(&pstate).is_empty());
    }

    #[test]
    fn unlock_facts_from_live_gateway_builder_include_owned_characters_for_sub61() {
        init_tables();
        let engine = engine();
        let tables = crate::unlock::UnlockTables::load(&data_root()).expect("unlock tables");
        let mut pstate = crate::progression::State::default();
        pstate.chars.insert(
            proto::owned_inst_id(1004).to_string(),
            crate::progression::CharState::default(),
        );
        // Non-owned/temporary instance ids must not be treated as CharacterIDs.
        pstate
            .chars
            .insert("12345".to_string(), crate::progression::CharState::default());
        let st = state_at(&engine, 11002, 11002061);
        let facts = build_unlock_facts(&engine, &Some(st), &pstate);
        assert!(facts.owned_characters.contains(&1004));
        assert!(!facts.owned_characters.contains(&12345));
        assert_eq!(facts.owned_characters.len(), 1);
        let (conds, _feats) = crate::unlock::evaluate(&tables, &facts);
        assert!(
            conds.contains(&111_003_101),
            "owned 1004 must satisfy sub61 condition 111003101"
        );
        assert!(
            !conds.contains(&111_002_101),
            "unowned 1502 must not emit 111002101"
        );
    }

    #[test]
    fn letter_and_gift_wait_types_echo_10304_while_passive_types_stay_10302_only() {
        for t in [41u32, 42, 50] {
            assert!(
                server_wait_echoes_action_update(t),
                "client-initiated letter/gift wait type {t} must echo 10304"
            );
        }
        for t in [3u32, 6, 18, 20, 31, 36, 46, 52, 53, 54] {
            assert!(
                !server_wait_echoes_action_update(t),
                "passive wait type {t} must stay 10302-only"
            );
        }
    }

    #[test]
    fn letter_wait_sweep_type41_and_type50_echo_10304_with_10302_step_advance() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("letter_echo");
        let account = "letter_echo_acct";
        let mut items: Vec<(u32, u32)> = Vec::new();
        let roster: Vec<u32> = vec![1001];

        // Type 41 reply waits: sweep tasks 41005, 41002, 111001 (p2=0 single
        // authored option 46001), 111005, 111008 and 111014. Steps with a
        // companion client action (`OpenLetterUI`) have that companion already
        // reported, matching the captured companion-then-reply order.
        let mut replied = crate::progression::State::default();
        replied.letters_replied.push((31150007, 5001));
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &replied, 41005, 41005009, 4100500900, None, 41005001, false);

        let mut replied = crate::progression::State::default();
        replied.letters_replied.push((31150008, 6001));
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &replied, 41002, 41002009, 4100200900, None, 41002010, false);

        let mut replied = crate::progression::State::default();
        replied.letters_replied.push((31150009, 46001));
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &replied, 111001, 111001001, 11100100101, Some(11100100100), 111001002, false);

        let mut replied = crate::progression::State::default();
        replied.letters_replied.push((31150058, 20001));
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &replied, 111005, 111005001, 11100500101, Some(11100500100), 111005002, false);

        let mut replied = crate::progression::State::default();
        replied.letters_replied.push((31150066, 24001));
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &replied, 111008, 111008002, 11100800200, Some(11100800201), 111008003, false);

        let mut replied = crate::progression::State::default();
        replied.letters_replied.push((31150074, 28001));
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &replied, 111014, 111014001, 11101400101, Some(11101400100), 111014013, false);

        // Type 50 read waits: 21001 (main), 111004/111017 (same-step
        // companion already reported), 80801 (side cursor; side-successor
        // suppression must not start a main successor).
        let mut read = crate::progression::State::default();
        read.letters_read.push(31150092);
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &read, 21001, 21001002, 2100100200, None, 21001003, false);

        let mut read = crate::progression::State::default();
        read.letters_read.push(31150056);
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &read, 111004, 111004002, 11100400200, Some(11100400201), 111004003, false);

        let mut read = crate::progression::State::default();
        read.letters_read.push(31150078);
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &read, 111017, 111017001, 11101700101, Some(11101700100), 111017002, false);

        let mut read = crate::progression::State::default();
        read.letters_read.push(31150091);
        assert_letter_wait_echo(&engine, &dir, account, &mut items, &roster, &read, 80801, 80801002, 8080100200, None, 80801010, true);

        // Passive type-50 row stays pending (no 10304, no 10302).
        let pending = crate::progression::State::default();
        let mut st = state_at(&engine, 21001, 21001002);
        let mut frames = Vec::new();
        assert!(!progress_server_waits(&engine, &mut st, &pending, &mut items, &roster, 100_001_001_001, &dir, account, &mut frames, false, false));
        assert!(frames.is_empty());
        assert_eq!(st.step_id(&engine.tables), Some(21001002));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn affinity_gift_wait_type42_echoes_10304_with_10302_step_advance() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("gift_echo");
        let account = "gift_echo_acct";
        let mut items: Vec<(u32, u32)> = Vec::new();
        let roster: Vec<u32> = vec![1001];

        let mut store = crate::affinity_quest::Store::default();
        store.quotas.insert(
            "4101200300".into(),
            crate::affinity_quest::QuotaEntry {
                task_id: 41012,
                action_id: 4101200300,
                recipient: 1004,
                step_idx: 2,
                original_count: 1,
                remaining: 0,
                consumed: 1,
                prepared: true,
            },
        );
        crate::affinity_quest::save(&dir, account, &store).unwrap();

        let mut st = state_at(&engine, 41012, 41012003);
        // Type-53 quota preparation already progressed in the same step.
        st.progress.insert(4101200300, 1);
        let pstate = crate::progression::State::default();
        let mut frames = Vec::new();
        assert!(progress_server_waits(&engine, &mut st, &pstate, &mut items, &roster, 100_001_001_001, &dir, account, &mut frames, false, false));
        let echoes = action_echoes(&frames);
        assert!(
            echoes.contains(&(4101200301, 1)),
            "type42 gift wait must echo 10304: {echoes:?}"
        );
        assert!(progress_frames(&frames).contains(&(41012, tasks::UPDATE_NORMAL)));
        assert_eq!(st.step_id(&engine.tables), Some(41012004));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn post_command_sweep_letter_waits_emit_10304_echo_and_10302_progress() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("letter_sweep");
        let account = "letter_sweep_acct";
        let mut pstate = crate::progression::State::default();
        let side_st = state_at(&engine, 80801, 80801002);
        pstate
            .side_tasks
            .insert("80801".into(), crate::progression::SideTask::from_state(&side_st));
        let mut task_state = Some(state_at(&engine, 41005, 41005009));
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster: Vec<u32> = vec![1001];
        let mut wallet = pstate.wallet(1);
        let mut char_state: HashMap<u64, (u32, u32)> = HashMap::new();
        let mut ach = crate::achievements::State::load(&dir, account);
        let mut pending: Vec<(u32, Vec<u8>)> = Vec::new();
        let before = progression_change_digest(
            &pstate,
            &items,
            &roster,
            wallet,
            &char_state,
            task_state.as_ref(),
        );
        // Simulate a 23005 reply (41005) and 23003 read (80801) before the
        // single post-command sweep.
        pstate.letters_replied.push((31150007, 5001));
        pstate.letters_read.push(31150091);
        let (changed, frames) = progression_post_command_sweep(
            Some(&engine),
            Some(before),
            &mut pstate,
            &mut items,
            &mut roster,
            &mut wallet,
            &mut char_state,
            &mut ach,
            &mut task_state,
            &dir,
            account,
            100_001_001_001,
            0,
            1,
            b"",
            b"",
            false,
            &mut pending,
            1,
        );
        assert!(changed);
        let echoes = action_echoes(&frames);
        assert!(
            echoes.contains(&(4100500900, 1)),
            "main type41 wait echo missing: {echoes:?}"
        );
        assert!(
            echoes.contains(&(8080100200, 1)),
            "side type50 wait echo missing: {echoes:?}"
        );
        let prog = progress_frames(&frames);
        assert!(
            prog.iter().any(|(t, up)| *t == 41005 && *up == tasks::UPDATE_NORMAL),
            "main 10302 step advance missing: {prog:?}"
        );
        assert!(
            prog.iter().any(|(t, up)| *t == 80801 && *up == tasks::UPDATE_NORMAL),
            "side 10302 step advance missing: {prog:?}"
        );
        assert_eq!(
            task_state.as_ref().and_then(|s| s.step_id(&engine.tables)),
            Some(41005001)
        );
        let saved = pstate.side_tasks.get("80801").expect("side task persisted");
        assert_eq!(saved.to_state().step_id(&engine.tables), Some(80801010));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn passive_type6_team_level_wait_emits_only_10302_no_10304() {
        init_tables();
        let engine = engine();
        let dir = tmp_dir("passive6");
        let account = "passive6_acct";
        let mut items: Vec<(u32, u32)> = Vec::new();
        let roster: Vec<u32> = vec![1001];
        let mut pstate = crate::progression::State::default();
        pstate.team_level = 15;

        // Below the gate: pending, no frames.
        let mut st = state_at(&engine, 99988, 9998801);
        let mut frames = Vec::new();
        assert!(!progress_server_waits(&engine, &mut st, &pstate, &mut items, &roster, 100_001_001_001, &dir, account, &mut frames, false, true));
        assert!(frames.is_empty());
        assert_eq!(st.step_id(&engine.tables), Some(9998801));

        // At the gate (type 6, side cursor): 10302 progress/FINISH only.
        pstate.team_level = 16;
        let mut frames = Vec::new();
        assert!(progress_server_waits(&engine, &mut st, &pstate, &mut items, &roster, 100_001_001_001, &dir, account, &mut frames, false, true));
        assert!(
            action_echoes(&frames).is_empty(),
            "passive type6 must not emit 10304: {:?}",
            action_echoes(&frames)
        );
        assert!(advance_frames(&engine, &frames).contains(&(99988, tasks::UPDATE_FINISH)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

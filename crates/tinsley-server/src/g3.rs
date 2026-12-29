//! Server-side G3 database gameplay persistence session context.
//!
//! Each gateway connection future is wrapped in a task-local [`SessionHandle`].
//! The handle is activated only after a successful database login (password
//! verified, session lease acquired) and holds the store handle, account id,
//! current [`SessionLease`], the loaded runtime envelope (including the helper
//! documents and mail state cache) and dirty metadata.
//!
//! Account-save helper functions in the server redirect their reads/writes to
//! this cache while a database session is active (or the process-wide database
//! mode flag is set, in which case helpers called outside a gateway session
//! fail closed / no-op instead of touching account files).
//!
//! Before any success frame for an authenticated command is emitted the
//! gateway builds the contract envelope (schema_version 1) from the current
//! runtime state plus this cache and calls `Store::commit_account_state` with
//! the current lease. On success the local lease revision is updated; on any
//! store error the caller logs a safe reason and closes the connection without
//! sending a success frame.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use tinsley_store::{
    AccountId, G3CommitResult, G3WriteOptions, SessionLease, Store, StoreError,
};

use crate::account_db::GatewayDb;
use crate::proto;
use crate::tasks::TaskState;

pub const HELPER_DOC_KEYS: [&str; 11] = [
    "unlock_read",
    "collect",
    "interact",
    "npc_interact",
    "guide",
    "world",
    "events",
    "newbie",
    "acttask",
    "affinity_quest",
    "story_letters",
];

tokio::task_local! {
    static SESSION: SessionHandle;
}

static PROCESS_DB_MODE: AtomicBool = AtomicBool::new(false);

/// Record that this server process is running in gated database mode. Used so
/// helpers invoked outside a gateway connection task (HTTP notify, UDP task)
/// fail closed instead of reading/writing account save files.
pub fn set_process_db_mode(on: bool) {
    PROCESS_DB_MODE.store(on, Ordering::SeqCst);
}

pub fn process_db_mode() -> bool {
    PROCESS_DB_MODE.load(Ordering::SeqCst)
}

#[derive(Clone)]
pub struct SessionHandle {
    inner: Arc<Mutex<Option<SessionData>>>,
}

struct SessionData {
    /// Present for real DB sessions; `None` for cache-only unit test sessions.
    store: Option<Arc<Store>>,
    #[allow(dead_code)]
    account_id: AccountId,
    lease: SessionLease,
    envelope: Value,
    /// Last loaded/committed authoritative envelope (baseline for no-op checks).
    committed_envelope: Value,
    welcome_rows: Vec<Value>,
    admin_rows: Vec<Value>,
    reward_policy: Option<Value>,
    economy_profile: Option<Value>,
    /// Admin mail ids actually delivered to the inbox in this session and not
    /// yet committed to `admin.mail_recipients.delivered_at`. Cleared when the
    /// boundary commit runs; a failed commit closes the connection and the
    /// transaction rolls back both account state and delivery projection.
    pending_admin_mail_deliveries: Vec<u64>,
    dirty: bool,
    /// UTC day number observed in this session for login-day event counting.
    login_day: Option<u64>,
}

impl SessionHandle {
    pub fn new() -> Self {
        SessionHandle {
            inner: Arc::new(Mutex::new(None)),
        }
    }

    pub fn is_active(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
}

impl Default for SessionHandle {
    fn default() -> Self {
        Self::new()
    }
}

pub fn new_handle() -> SessionHandle {
    SessionHandle::new()
}

/// Run a gateway connection future inside the task-local session context.
pub async fn run_with_handle<F: Future>(handle: SessionHandle, fut: F) -> F::Output {
    SESSION.scope(handle, fut).await
}

/// True when the current task carries an active (logged-in) DB session.
pub fn in_session() -> bool {
    SESSION
        .try_with(|h| h.is_active())
        .unwrap_or(false)
}

/// True when either this task has an active DB session or the process is in
/// database mode. Account-file helpers must not touch the filesystem then.
pub fn db_mode_active() -> bool {
    process_db_mode() || in_session()
}

fn active_handle() -> Option<SessionHandle> {
    SESSION.try_with(|h| h.clone()).ok()
}

fn with_data<R>(f: impl FnOnce(&SessionData) -> R) -> Option<R> {
    let handle = active_handle()?;
    let guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    let data = guard.as_ref()?;
    Some(f(data))
}

fn with_data_mut<R>(f: impl FnOnce(&mut SessionData) -> R) -> Option<R> {
    let handle = active_handle()?;
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    let data = guard.as_mut()?;
    Some(f(data))
}

fn default_doc(key: &str) -> Value {
    match key {
        "unlock_read" => json!([]),
        "events" => json!(0),
        _ => json!({}),
    }
}

fn default_mail_state() -> Value {
    json!({"claimed": [], "deleted": [], "delivered": [], "read": []})
}

fn default_achievements() -> Value {
    json!({
        "progress": {},
        "completed": [],
        "claimed": [],
        "claimed_groups": [],
        "finish_time": {}
    })
}

fn ensure_envelope(v: &mut Value) {
    if !v.is_object() {
        *v = json!({});
    }
    {
        let o = v.as_object_mut().expect("object");
        o.insert("schema_version".into(), json!(1));
        o.entry("progress".to_string()).or_insert(Value::Null);
        o.entry("progression".to_string()).or_insert(Value::Null);
        o.entry("achievements".to_string())
            .or_insert_with(default_achievements);
        o.entry("mail_state".to_string())
            .or_insert_with(default_mail_state);
        o.entry("roster".to_string()).or_insert(json!([]));
        o.entry("team".to_string())
            .or_insert(json!({"slot": 1, "members": []}));
        o.entry("chars".to_string()).or_insert(json!({}));
        o.entry("wallet".to_string()).or_insert(json!(0));
        let docs = o.entry("documents".to_string()).or_insert(json!({}));
        if !docs.is_object() {
            *docs = json!({});
        }
        let dm = docs.as_object_mut().expect("documents object");
        for k in HELPER_DOC_KEYS {
            dm.entry(k.to_string()).or_insert_with(|| default_doc(k));
        }
    }
}

/// Initialize the task-local session context after a successful DB login.
/// Loads the account state envelope, delivers due Welcome notices and loads
/// Welcome/admin mail rows for this session. On any error the context remains
/// inactive (login must fail closed with no side effects).
pub async fn init_session(db: &GatewayDb, lease: SessionLease) -> Result<(), StoreError> {
    let store = db.store.clone();
    let account_id = lease.account_id;
    let mut envelope = store.load_account_state(account_id).await?;
    ensure_envelope(&mut envelope);
    let reward_policy = store.load_active_reward_policy_doc().await?;
    let economy_profile = store.load_active_economy_doc().await?;
    // Read all non-mutating mail views first so a load failure has no side
    // effects; deliver due automatic Welcome notices only afterwards.
    let mut welcome_rows = store.load_welcome_notices(account_id).await?;
    let admin_rows = store.load_admin_mail_for_account(account_id).await?;
    let delivered = store.deliver_welcome_notices(account_id).await?;
    // Merge delivered rows (with delivered_at filled) into the cached list.
    for row in &delivered {
        if let Some(id) = row.get("mail_id").and_then(|v| v.as_u64()) {
            if let Some(slot) = welcome_rows
                .iter_mut()
                .find(|r| r.get("mail_id").and_then(|v| v.as_u64()) == Some(id))
            {
                *slot = row.clone();
            } else {
                welcome_rows.push(row.clone());
            }
        }
    }
    if !delivered.is_empty() {
        let ids: Vec<u64> = delivered
            .iter()
            .filter_map(|r| r.get("mail_id").and_then(|v| v.as_u64()))
            .collect();
        if !ids.is_empty() {
            let ms = envelope
                .get_mut("mail_state")
                .and_then(|v| v.as_object_mut());
            if let Some(ms) = ms {
                let delivered_arr = ms
                    .entry("delivered".to_string())
                    .or_insert_with(|| json!([]));
                if let Some(arr) = delivered_arr.as_array_mut() {
                    for id in ids {
                        if !arr.iter().any(|x| x.as_u64() == Some(id)) {
                            arr.push(json!(id));
                        }
                    }
                }
            }
        }
    }
    let handle = active_handle()
        .ok_or_else(|| StoreError::Config("g3 session context is not scoped".into()))?;
    let committed_envelope = envelope.clone();
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(SessionData {
        store: Some(store),
        account_id,
        lease,
        envelope,
        committed_envelope,
        welcome_rows,
        admin_rows,
        reward_policy,
        economy_profile,
        pending_admin_mail_deliveries: Vec::new(),
        dirty: false,
        login_day: None,
    });
    Ok(())
}

/// Update the cached lease after verify/heartbeat or before commit.
pub fn set_lease(lease: SessionLease) {
    let _ = with_data_mut(|d| {
        d.lease = lease;
    });
}

pub fn update_lease_revision(lease: &mut SessionLease, revision: tinsley_store::Revision) {
    lease.revision_seen = revision;
    let _ = with_data_mut(|d| {
        d.lease.revision_seen = revision;
    });
}

// ---------------------------------------------------------------------------
// envelope cache accessors used by account-save helper redirection
// ---------------------------------------------------------------------------

pub fn get_progress() -> Option<Value> {
    with_data(|d| d.envelope.get("progress").cloned().unwrap_or(Value::Null))
}

pub fn set_progress(v: Value) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["progress"] = v;
        d.dirty = true;
    })
    .is_some()
}

pub fn get_progression() -> Option<Value> {
    with_data(|d| {
        d.envelope
            .get("progression")
            .cloned()
            .unwrap_or(Value::Null)
    })
}

pub fn set_progression(v: Value) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["progression"] = v;
        d.dirty = true;
    })
    .is_some()
}

pub fn get_achievements() -> Option<Value> {
    with_data(|d| {
        d.envelope
            .get("achievements")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or_else(default_achievements)
    })
}

pub fn set_achievements(v: Value) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["achievements"] = v;
        d.dirty = true;
    })
    .is_some()
}

fn normalize_mail_state(v: &Value) -> Value {
    let arr = |k: &str| -> Vec<Value> {
        v.get(k)
            .and_then(|x| x.as_array())
            .map(|a| a.to_vec())
            .unwrap_or_default()
    };
    json!({
        "claimed": arr("claimed"),
        "deleted": arr("deleted"),
        "delivered": arr("delivered"),
        "read": arr("read"),
    })
}

pub fn get_mail_state() -> Option<Value> {
    with_data(|d| {
        d.envelope
            .get("mail_state")
            .map(normalize_mail_state)
            .unwrap_or_else(default_mail_state)
    })
}

pub fn set_mail_state(v: Value) -> bool {
    let norm = normalize_mail_state(&v);
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["mail_state"] = norm;
        d.dirty = true;
    })
    .is_some()
}

pub fn get_document(key: &str) -> Option<Value> {
    with_data(|d| {
        d.envelope
            .get("documents")
            .and_then(|docs| docs.get(key))
            .cloned()
            .unwrap_or_else(|| default_doc(key))
    })
}

pub fn set_document(key: &str, v: Value) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        if let Some(docs) = d.envelope.get_mut("documents").and_then(|x| x.as_object_mut()) {
            docs.insert(key.to_string(), v);
            d.dirty = true;
        }
    })
    .is_some()
}

pub fn get_roster_u32() -> Option<Vec<u32>> {
    with_data(|d| {
        d.envelope
            .get("roster")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64())
                    .filter_map(|n| u32::try_from(n).ok())
                    .collect()
            })
            .unwrap_or_default()
    })
}

pub fn set_roster_u32(roster: &[u32]) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["roster"] = json!(roster);
        d.dirty = true;
    })
    .is_some()
}

pub fn get_team_json() -> Option<Value> {
    with_data(|d| d.envelope.get("team").cloned().unwrap_or(Value::Null))
}

pub fn set_team_json(v: Value) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["team"] = v;
        d.dirty = true;
    })
    .is_some()
}

pub fn get_chars_json() -> Option<Value> {
    with_data(|d| {
        d.envelope
            .get("chars")
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}))
    })
}

pub fn set_chars_json(v: Value) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["chars"] = v;
        d.dirty = true;
    })
    .is_some()
}

pub fn get_wallet_u64() -> Option<u64> {
    with_data(|d| {
        d.envelope
            .get("wallet")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
    })
}

pub fn set_wallet_u64(v: u64) -> bool {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        d.envelope["wallet"] = json!(v);
        d.dirty = true;
    })
    .is_some()
}

/// Legacy scalar wallet and legacy `chars` level map from the loaded envelope
/// (used when building a fresh progression::State in DB mode).
pub fn legacy_wallet_and_chars() -> Option<(u64, Vec<(u64, u32, u32)>)> {
    with_data(|d| {
        let wallet = d
            .envelope
            .get("wallet")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let mut chars = Vec::new();
        if let Some(obj) = d.envelope.get("chars").and_then(|v| v.as_object()) {
            for (k, val) in obj {
                if let Ok(inst) = k.parse::<u64>() {
                    if let Some(arr) = val.as_array() {
                        let lvl = arr.first().and_then(|x| x.as_u64()).unwrap_or(1) as u32;
                        let exp = arr.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        chars.push((inst, lvl.max(1), exp));
                    }
                }
            }
        }
        (wallet, chars)
    })
}

pub fn login_days_get() -> Option<u32> {
    with_data(|d| {
        d.envelope
            .get("documents")
            .and_then(|docs| docs.get("events"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32
    })
}

/// Increment the login-day counter (at most once per UTC day within this
/// session; the contract envelope stores only the scalar day count).
pub fn login_days_touch(day_now: u64) -> Option<u32> {
    with_data_mut(|d| {
        ensure_envelope(&mut d.envelope);
        let prev_days = d
            .envelope
            .get("documents")
            .and_then(|docs| docs.get("events"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        if d.login_day == Some(day_now) && prev_days > 0 {
            return prev_days;
        }
        let days = prev_days.saturating_add(1);
        if let Some(docs) = d.envelope.get_mut("documents").and_then(|x| x.as_object_mut()) {
            docs.insert("events".to_string(), json!(days));
        }
        d.login_day = Some(day_now);
        d.dirty = true;
        days
    })
}

pub fn welcome_rows() -> Option<Vec<Value>> {
    with_data(|d| d.welcome_rows.clone())
}

pub fn admin_rows() -> Option<Vec<Value>> {
    with_data(|d| d.admin_rows.clone())
}

/// Active Blueprint reward policy document (with version) for this DB session.
/// In database session mode a missing active row resolves to an explicit
/// identity document (version 0) so policy evaluation never falls back to
/// local `blueprint/reward_policy.json` files. `None` is returned only outside
/// a DB session (file mode).
pub fn reward_policy_doc() -> Option<Value> {
    with_data(|d| match &d.reward_policy {
        Some(v) => Some(v.clone()),
        None => Some(json!({"version": 0, "policy": {}})),
    })
    .flatten()
}

/// Active Blueprint economy profile document for this DB session. In database
/// session mode a missing active profile resolves to an empty object (authored
/// Vitality defaults) so gameplay never reads local `economy_active.json`.
/// `None` is returned only outside a DB session (file mode).
pub fn economy_profile_doc() -> Option<Value> {
    with_data(|d| match &d.economy_profile {
        Some(v) => Some(v.clone()),
        None => Some(json!({})),
    })
    .flatten()
}

/// Record admin mail ids that were actually delivered to the inbox in this
/// session (login/live push or mailbox list). They are projected to
/// `admin.mail_recipients.delivered_at` in the next boundary commit transaction;
/// read/claim/delete side effects must not call this.
pub fn note_admin_mail_deliveries(ids: &[u64]) {
    if ids.is_empty() {
        return;
    }
    let _ = with_data_mut(|d| {
        for id in ids {
            if *id > 0 && !d.pending_admin_mail_deliveries.contains(id) {
                d.pending_admin_mail_deliveries.push(*id);
            }
        }
    });
}

/// Reload active reward-policy and economy configuration from the store into
/// the task-local session cache. The two admin documents are read in one
/// repeatable-read snapshot. Cache-only test sessions and non-DB sessions are
/// a no-op. Used at the authenticated command boundary so live Blueprint
/// config changes take effect on the next operation without relog.
pub async fn refresh_config_from_store() -> Result<bool, StoreError> {
    let Some(handle) = active_handle() else {
        return Ok(false);
    };
    let Some(store) = ({
        let guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().and_then(|d| d.store.clone())
    }) else {
        return Ok(false);
    };
    let (reward_policy, economy_profile) = store.load_active_policy_and_economy_docs().await?;
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = guard.as_mut() {
        d.reward_policy = reward_policy;
        d.economy_profile = economy_profile;
    }
    Ok(true)
}

/// Reload the account's admin mail rows from the store into the task-local
/// session cache (used before live push and mail mailbox commands so newly
/// planted admin mail is visible without relog). Reads only; no revision or
/// lease mutation.
pub async fn refresh_admin_mail_rows() -> Result<bool, StoreError> {
    let Some(handle) = active_handle() else {
        return Ok(false);
    };
    let Some((store, account_id)) = ({
        let guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .and_then(|d| d.store.clone().map(|s| (s, d.account_id)))
    }) else {
        return Ok(false);
    };
    let rows = store.load_admin_mail_for_account(account_id).await?;
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = guard.as_mut() {
        d.admin_rows = rows;
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// boundary envelope construction + commit
// ---------------------------------------------------------------------------

pub struct BoundarySnapshot<'a> {
    pub role_id: u64,
    pub role_gender: u64,
    pub role_name: &'a [u8],
    pub second_role_name: &'a [u8],
    pub role_named: bool,
    pub current_map: u64,
    pub task_state: &'a Option<TaskState>,
    pub items: &'a [(u32, u32)],
    pub pstate: &'a crate::progression::State,
    pub ach: &'a crate::achievements::State,
    pub roster: &'a [u32],
    pub team: &'a [(u64, u32)],
    pub team_slot: u32,
    pub team_gems: &'a proto::TeamGems,
    pub chars: &'a HashMap<u64, (u32, u32)>,
    pub wallet: u64,
}

fn achievements_value(ach: &crate::achievements::State) -> Value {
    let mut prog = Map::new();
    let mut ids: Vec<u32> = ach.progress.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        prog.insert(id.to_string(), json!(ach.progress[&id]));
    }
    let mut comp: Vec<u32> = ach.completed.iter().copied().collect();
    comp.sort_unstable();
    let mut cl: Vec<u32> = ach.claimed.iter().copied().collect();
    cl.sort_unstable();
    let mut cg: Vec<u32> = ach.claimed_groups.iter().copied().collect();
    cg.sort_unstable();
    let mut ft = Map::new();
    let mut ft_ids: Vec<u32> = ach.finish_time.keys().copied().collect();
    ft_ids.sort_unstable();
    for id in ft_ids {
        ft.insert(id.to_string(), json!(ach.finish_time[&id]));
    }
    json!({
        "progress": Value::Object(prog),
        "completed": comp,
        "claimed": cl,
        "claimed_groups": cg,
        "finish_time": Value::Object(ft),
    })
}

fn team_value(team: &[(u64, u32)], slot: u32, gems: &proto::TeamGems) -> Value {
    let members: Vec<Value> = team
        .iter()
        .map(|(inst, cid)| match gems.get(inst).filter(|g| !g.is_empty()) {
            Some(list) => json!([
                inst,
                cid,
                list.iter()
                    .map(|g| json!([g.slot, g.item_id, g.state]))
                    .collect::<Vec<_>>()
            ]),
            None => json!([inst, cid]),
        })
        .collect();
    json!({"slot": slot, "members": members})
}

fn chars_value(chars: &HashMap<u64, (u32, u32)>) -> Value {
    let mut obj = Map::new();
    let mut ids: Vec<u64> = chars.keys().copied().collect();
    ids.sort_unstable();
    for inst in ids {
        let (lvl, exp) = chars[&inst];
        obj.insert(inst.to_string(), json!([lvl.max(1), exp]));
    }
    Value::Object(obj)
}

fn dedupe_id_array(v: Option<&Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(arr) = v.and_then(|x| x.as_array()) {
        for x in arr {
            if let Some(id) = x.as_u64() {
                if id > 0 && seen.insert(id) {
                    out.push(json!(id));
                }
            }
        }
    }
    out
}

fn cache_snapshot() -> Option<(Value, Value)> {
    with_data(|d| {
        let ms = d
            .envelope
            .get("mail_state")
            .cloned()
            .unwrap_or_else(default_mail_state);
        let mail_state = json!({
            "claimed": dedupe_id_array(ms.get("claimed")),
            "deleted": dedupe_id_array(ms.get("deleted")),
            "delivered": dedupe_id_array(ms.get("delivered")),
            "read": dedupe_id_array(ms.get("read")),
        });
        let docs = d
            .envelope
            .get("documents")
            .and_then(|x| x.as_object())
            .cloned()
            .unwrap_or_default();
        let mut documents = Map::new();
        for key in HELPER_DOC_KEYS {
            let val = docs.get(key).cloned().unwrap_or_else(|| default_doc(key));
            documents.insert(key.to_string(), val);
        }
        for (key, val) in docs {
            if key.starts_with("encounter_rewards:") {
                documents.insert(key, val);
            }
        }
        (mail_state, Value::Object(documents))
    })
}

/// Build the contract envelope (schema_version 1) from the current runtime
/// state plus the task-local helper/mail cache. Returns `None` when no DB
/// session is active.
pub fn boundary_envelope(snap: &BoundarySnapshot<'_>) -> Option<Value> {
    let (mail_state, documents) = cache_snapshot()?;
    let task = snap.task_state.as_ref().map(|t| {
        json!({
            "task_id": t.task_id,
            "task_type": t.task_type,
            "step_idx": t.step_idx,
            "progress": t.progress.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "finished": t.finished.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        })
    });
    let progress = json!({
        "role_id": if snap.role_id != 0 { snap.role_id } else { crate::gateway::ROLE_ID },
        "gender": snap.role_gender,
        "role_name": String::from_utf8_lossy(snap.role_name).to_string(),
        "second_role_name": String::from_utf8_lossy(snap.second_role_name).to_string(),
        "named": snap.role_named,
        "map_id": snap.current_map,
        "task": task,
        "items": snap
            .items
            .iter()
            .filter(|(_, c)| *c > 0)
            .map(|(i, c)| json!([i, c]))
            .collect::<Vec<_>>(),
    });
    let progression = serde_json::to_value(snap.pstate).ok()?;
    let achievements = achievements_value(snap.ach);
    let team = team_value(snap.team, snap.team_slot, snap.team_gems);
    let chars = chars_value(snap.chars);
    Some(json!({
        "schema_version": 1,
        "progress": progress,
        "progression": progression,
        "achievements": achievements,
        "mail_state": mail_state,
        "roster": snap.roster,
        "team": team,
        "chars": chars,
        "wallet": snap.wallet,
        "documents": documents,
    }))
}

/// Commit the envelope with the current session lease. Updates the cached and
/// returned lease revision on success. Returns `Ok(None)` when no database
/// session is active.
pub async fn commit_boundary(
    envelope: Value,
    options: G3WriteOptions,
) -> Result<Option<G3CommitResult>, StoreError> {
    let Some(handle) = active_handle() else {
        return Ok(None);
    };
    let (store, lease, unchanged, pending_deliveries) = {
        let guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(d) = guard.as_ref() else {
            return Ok(None);
        };
        let Some(store) = d.store.clone() else {
            return Err(StoreError::Config(
                "g3 session has no store handle".into(),
            ));
        };
        (
            store,
            d.lease.clone(),
            d.committed_envelope == envelope,
            d.pending_admin_mail_deliveries.clone(),
        )
    };
    if unchanged && pending_deliveries.is_empty() {
        // Read-only or net no-op commands must not rewrite the full state or
        // advance the account revision. The in-memory envelope already equals
        // the last loaded/committed authoritative state.
        return Ok(None);
    }
    let delivered_ids: Vec<i64> = pending_deliveries
        .iter()
        .filter_map(|id| i64::try_from(*id).ok())
        .collect();
    {
        // Clear the queued delivery ids before the store call: either they are
        // committed in this transaction or the connection fails closed.
        let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = guard.as_mut() {
            d.pending_admin_mail_deliveries.clear();
        }
    }
    let result = store
        .commit_account_state_with_mail_deliveries(&lease, &envelope, &options, &delivered_ids)
        .await?;
    {
        let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = guard.as_mut() {
            d.lease.revision_seen = result.revision;
            d.committed_envelope = envelope.clone();
            d.envelope = envelope;
            d.dirty = false;
        }
    }
    Ok(Some(result))
}

/// True when `path` looks like a per-account save/recovery file that must never
/// be read or written in database mode.
pub fn is_account_save_path(path: &std::path::Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if parent == "blueprint" && matches!(name, "welcome_deliveries.json" | "mail.json") {
        return true;
    }
    if name == "progress.json" {
        return true;
    }
    let prefixes = [
        "progress_",
        "prog_",
        "ach_",
        "mail_",
        "chars_",
        "wallet_",
        "unlock_read",
        "collect_",
        "interact_",
        "npc_interact_",
        "guide_",
        "world_",
        "events_",
        "newbie_",
        "acttask_",
        "affinity_quest_",
        "story_letters_",
        "txn_",
    ];
    if name.ends_with(".json") && prefixes.iter().any(|p| name.starts_with(p)) {
        return true;
    }
    false
}

/// Test-only: activate a cache-only session (no Store handle; commit is not
/// exercised) with the provided envelope.
/// Test-only: read and clear queued admin mail delivery ids.
#[cfg(test)]
pub fn take_pending_admin_mail_deliveries_for_test() -> Vec<u64> {
    let handle = active_handle().expect("test must run inside a g3 session scope");
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .as_mut()
        .map(|d| std::mem::take(&mut d.pending_admin_mail_deliveries))
        .unwrap_or_default()
}

#[cfg(test)]
pub fn begin_cache_only_for_test(envelope: Value) {
    let handle = active_handle().expect("test must run inside a g3 session scope");
    let mut envelope = envelope;
    ensure_envelope(&mut envelope);
    // Cache-only test session: helpers redirect to the envelope cache and no
    // Store handle is available (commit is not exercised by these tests).
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(SessionData {
        store: None,
        account_id: tinsley_store::AccountId::new_v7(),
        lease: dummy_lease(),
        envelope: envelope.clone(),
        committed_envelope: envelope,
        welcome_rows: Vec::new(),
        admin_rows: Vec::new(),
        reward_policy: None,
        economy_profile: None,
        pending_admin_mail_deliveries: Vec::new(),
        dirty: false,
        login_day: None,
    });
}

#[cfg(test)]
fn dummy_lease() -> SessionLease {
    use chrono::Utc;
    SessionLease {
        account_id: tinsley_store::AccountId::new_v7(),
        session_id: uuid::Uuid::now_v7(),
        instance_id: uuid::Uuid::now_v7(),
        conn_id: 0,
        revision_seen: tinsley_store::Revision::ZERO,
        lease_expires_at: Utc::now(),
        role_id: 0,
        username_norm: String::new(),
        username_display: String::new(),
    }
}

pub fn default_test_envelope() -> Value {
    let mut v = json!({
        "schema_version": 1,
        "progress": null,
        "progression": null,
        "achievements": default_achievements(),
        "mail_state": default_mail_state(),
        "roster": [],
        "team": {"slot": 1, "members": []},
        "chars": {},
        "wallet": 0,
        "documents": {},
    });
    ensure_envelope(&mut v);
    v
}

#[cfg(test)]
pub fn begin_cache_only_for_test_with_mail(
    envelope: Value,
    welcome_rows: Vec<Value>,
    admin_rows: Vec<Value>,
) {
    let handle = active_handle().expect("test must run inside a g3 session scope");
    let mut envelope = envelope;
    ensure_envelope(&mut envelope);
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(SessionData {
        store: None,
        account_id: tinsley_store::AccountId::new_v7(),
        lease: dummy_lease(),
        envelope: envelope.clone(),
        committed_envelope: envelope,
        welcome_rows,
        admin_rows,
        reward_policy: None,
        economy_profile: None,
        pending_admin_mail_deliveries: Vec::new(),
        dirty: false,
        login_day: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "tinsley-g3-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn file_names(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn helper_modules_redirect_to_task_local_cache_without_files() {
        let dir = temp_dir("helpers");
        let mut env = default_test_envelope();
        env["progress"] = json!({
            "role_id": 123,
            "gender": 1,
            "role_name": "Cache",
            "second_role_name": "",
            "named": true,
            "map_id": 1001,
            "task": null,
            "items": [[1001, 2]]
        });
        env["progression"] = json!({
            "wallet": {"1": 25},
            "team_level": 2,
            "chars": {"7362406472674001001": {"level": 3, "exp": 10}}
        });
        env["achievements"] = json!({
            "progress": {"10": 1}, "completed": [10], "claimed": [],
            "claimed_groups": [], "finish_time": {"10": 55}
        });
        env["roster"] = json!([1001]);
        env["team"] = json!({"slot": 1, "members": [[7_362_406_472_674_001_001i64, 1001]]});
        env["chars"] = json!({"7362406472674001001": [3, 10]});
        env["wallet"] = json!(25);
        env["documents"] = json!({
            "unlock_read": [7],
            "collect": {},
            "interact": {},
            "npc_interact": {},
            "guide": {},
            "world": {},
            "events": 4,
            "newbie": {},
            "acttask": {},
            "affinity_quest": {},
            "story_letters": {}
        });
        let dir_for_task = dir.clone();
        let handle = new_handle();
        run_with_handle(handle, async move {
            begin_cache_only_for_test(env);

            // progress::Progress load/save
            let mut p = crate::progress::Progress::load_for(&dir_for_task, "acct")
                .expect("loaded progress from cache");
            assert_eq!(p.role_name, "Cache");
            assert_eq!(p.items, vec![(1001, 2)]);
            p.role_name = "Updated".into();
            p.items = vec![(2002, 5)];
            p.save_for(&dir_for_task, "acct");
            let again = crate::progress::Progress::load_for(&dir_for_task, "acct").unwrap();
            assert_eq!(again.role_name, "Updated");
            assert_eq!(again.items, vec![(2002, 5)]);

            // progression::State load/save
            let mut st = crate::progression::State::load(&dir_for_task, "acct")
                .expect("progression from cache");
            assert_eq!(st.wallet(1), 25);
            st.set_wallet(1, 99);
            st.save(&dir_for_task, "acct").unwrap();
            let st2 = crate::progression::State::load(&dir_for_task, "acct").unwrap();
            assert_eq!(st2.wallet(1), 99);
            crate::progression::save_bag(&dir_for_task, "acct", &[(3003, 1)]).unwrap();
            assert_eq!(
                crate::progress::Progress::load_for(&dir_for_task, "acct")
                    .unwrap()
                    .items,
                vec![(3003, 1)]
            );
            crate::progression::save_roster_file(&dir_for_task, "acct", &[1001, 1002]).unwrap();
            assert_eq!(get_roster_u32().unwrap(), vec![1001, 1002]);

            // achievements::State + gateway ach sets helper share the cache
            let mut ach = crate::achievements::State::load(&dir_for_task, "acct");
            assert!(ach.completed.contains(&10));
            ach.claimed.insert(10);
            ach.progress.insert(20, 2);
            ach.save(&dir_for_task, "acct");
            let ach2 = crate::achievements::State::load(&dir_for_task, "acct");
            assert!(ach2.claimed.contains(&10));
            assert_eq!(ach2.progress.get(&20), Some(&2));
            let claimed = load_ach_set_for_test(&dir_for_task, "acct", "claimed");
            assert!(claimed.contains(&10));

            // affinity_quest + story_letters documents
            let mut aq = crate::affinity_quest::Store::default();
            aq.quotas.insert(
                "k".into(),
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
            crate::affinity_quest::save(&dir_for_task, "acct", &aq).unwrap();
            assert_eq!(crate::affinity_quest::load(&dir_for_task, "acct").quotas.len(), 1);
            let mut ls = crate::story_letters::LetterStore::default();
            ls.delivered.push(31150007);
            crate::story_letters::save(&dir_for_task, "acct", &ls).unwrap();
            assert_eq!(
                crate::story_letters::load(&dir_for_task, "acct").delivered,
                vec![31150007]
            );

            // no account save files were written in the test directory
            let names = file_names(&dir_for_task);
            assert!(names.is_empty(), "unexpected files written: {names:?}");
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn load_ach_set_for_test(
        _dir: &std::path::Path,
        _account: &str,
        key: &str,
    ) -> std::collections::HashSet<u32> {
        let mut out = std::collections::HashSet::new();
        if let Some(v) = get_achievements() {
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

    #[tokio::test]
    async fn boundary_envelope_serializes_runtime_state_and_cache() {
        let mut env = default_test_envelope();
        env["mail_state"] = json!({
            "claimed": [5], "deleted": [6], "delivered": [1, 5], "read": [1]
        });
        env["documents"]["unlock_read"] = json!([11, 12]);
        env["documents"]["events"] = json!(3);
        env["documents"]["encounter_rewards:acct_1"] = json!({"objects": [{"uniq": 5}], "risk": {"value": 9}});
        let handle = new_handle();
        run_with_handle(handle, async move {
            begin_cache_only_for_test(env);
            let mut pstate = crate::progression::State::default();
            pstate.set_wallet(1, 42);
            pstate.chars.insert(
                "7362406472674001001".into(),
                crate::progression::CharState {
                    level: 4,
                    exp: 15,
                    ..Default::default()
                },
            );
            let mut ach = crate::achievements::State {
                progress: std::collections::HashMap::new(),
                completed: std::collections::HashSet::new(),
                claimed: std::collections::HashSet::new(),
                claimed_groups: std::collections::HashSet::new(),
                finish_time: std::collections::HashMap::new(),
            };
            ach.progress.insert(10, 1);
            ach.completed.insert(10);
            ach.finish_time.insert(10, 1234);
            let mut chars = HashMap::new();
            chars.insert(7_362_406_472_674_001_001u64, (4u32, 15u32));
            let gems = proto::TeamGems::new();
            let team = vec![(7_362_406_472_674_001_001u64, 1001u32)];
            let task_state: Option<TaskState> = None;
            let items = vec![(1001u32, 2u32)];
            let snap = BoundarySnapshot {
                role_id: 123,
                role_gender: 1,
                role_name: b"Role",
                second_role_name: b"",
                role_named: true,
                current_map: 1001,
                task_state: &task_state,
                items: &items,
                pstate: &pstate,
                ach: &ach,
                roster: &[1001],
                team: &team,
                team_slot: 1,
                team_gems: &gems,
                chars: &chars,
                wallet: 42,
            };
            let v = boundary_envelope(&snap).expect("envelope");
            assert_eq!(v["schema_version"], 1);
            assert_eq!(v["progress"]["role_id"], 123);
            assert_eq!(v["progress"]["items"], json!([[1001, 2]]));
            assert_eq!(v["progression"]["wallet"]["1"], 42);
            assert_eq!(v["achievements"]["completed"], json!([10]));
            assert_eq!(v["mail_state"]["claimed"], json!([5]));
            assert_eq!(v["roster"], json!([1001]));
            assert_eq!(v["team"]["members"][0], json!([7_362_406_472_674_001_001i64, 1001]));
            assert_eq!(v["chars"]["7362406472674001001"], json!([4, 15]));
            assert_eq!(v["wallet"], 42);
            assert_eq!(v["documents"]["unlock_read"], json!([11, 12]));
            assert_eq!(v["documents"]["events"], 3);
            assert_eq!(v["documents"]["collect"], json!({}));
            assert_eq!(
                v["documents"]["encounter_rewards:acct_1"],
                json!({"objects": [{"uniq": 5}], "risk": {"value": 9}})
            );
        })
        .await;
    }

    #[test]
    fn account_save_path_classifier_matches_all_legacy_account_files() {
        for name in [
            "progress_acct.json",
            "prog_acct.json",
            "progress_acct_chars.json",
            "progress_acct_team.json",
            "progress_acct_mails.json",
            "ach_acct.json",
            "mail_acct.json",
            "chars_acct.json",
            "wallet_acct.json",
            "unlock_read_acct.json",
            "collect_acct.json",
            "interact_acct.json",
            "npc_interact_acct.json",
            "guide_acct.json",
            "world_acct.json",
            "events_acct.json",
            "newbie_acct.json",
            "acttask_acct.json",
            "affinity_quest_acct.json",
            "story_letters_acct.json",
            "txn_acct_finalize.json",
        ] {
            assert!(
                is_account_save_path(std::path::Path::new("data").join(name).as_path()),
                "{name} must classify as account save"
            );
        }
        assert!(is_account_save_path(
            std::path::Path::new("data/blueprint/welcome_deliveries.json")
        ));
        assert!(is_account_save_path(
            std::path::Path::new("data/blueprint/mail.json")
        ));
        assert!(!is_account_save_path(std::path::Path::new("data/tasks.json")));
        assert!(!is_account_save_path(std::path::Path::new("data/progression.json")));
    }
}

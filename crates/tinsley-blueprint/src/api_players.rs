//! Players list/detail and Developer Mode offline player edits.

use crate::auth::AuthUser;
use crate::catalog::load_catalog;
use crate::data;
use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, read_json};
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path as FsPath;
use std::sync::Arc;

/// Explicit account classification used by UI filter chips. Conservative:
/// only well-known tester/harness prefixes are classified; everything else is
/// a player. This is separate from the legacy `synthetic` heuristic.
pub fn classify_account(account: &str) -> (&'static str, &'static str) {
    let a = account.to_ascii_lowercase();
    if let Some(rest) = a.strip_prefix("tester") {
        if rest.is_empty() || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return ("tester", "prefix");
        }
    }
    const SYNTHETIC_PREFIXES: [&str; 13] = [
        "itest",
        "itestwait",
        "qareadinessprobe",
        "probe",
        "conformance",
        "regress",
        "verify-replay",
        "official-replay",
        "sysreplay",
        "sys-",
        "dbg",
        "bpe2e",
        "bp-",
    ];
    if SYNTHETIC_PREFIXES.iter().any(|p| a.starts_with(p)) {
        return ("synthetic", "prefix");
    }
    ("player", "default")
}

/// Authored human-readable name mappings, only when present as explicit
/// `name` fields in local game tables. Missing mappings resolve to `None`
/// so IDs remain the source of truth.
#[derive(Default)]
struct AuthoredNames {
    task_names: HashMap<String, String>,
    map_names: HashMap<String, String>,
}

fn load_authored_names(data_dir: &FsPath) -> AuthoredNames {
    let mut out = AuthoredNames::default();
    if let Some(v) = read_json::<Value>(&data_dir.join("tasks.json")) {
        if let Some(tasks) = v.get("tasks").and_then(|t| t.as_object()) {
            for (id, t) in tasks {
                if let Some(name) = t
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    out.task_names.insert(id.clone(), name.to_string());
                }
            }
        }
    }
    if let Some(v) = read_json::<Value>(&data_dir.join("map_teams.json")) {
        if let Some(maps) = v.get("maps").and_then(|m| m.as_object()) {
            for (id, m) in maps {
                if let Some(name) = m
                    .get("name")
                    .or_else(|| m.get("map_name"))
                    .and_then(|n| n.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    out.map_names.insert(id.clone(), name.to_string());
                }
            }
        }
    }
    out
}

async fn online_accounts(st: &AppState) -> HashSet<String> {
    let mut set = HashSet::new();
    if !crate::services::tcp_open(st.cfg.game_gate_port).await {
        return set;
    }
    if let Ok(Some(file)) = data::load_sessions(&st.cfg) {
        let now = now_ms();
        for s in file.sessions {
            if now - s.updated_at_ms <= 90_000 {
                set.insert(s.account);
            }
        }
    }
    set
}

fn arr_len(v: Option<&Value>) -> usize {
    v.and_then(|x| x.as_array()).map(|a| a.len()).unwrap_or(0)
}

fn resolve_step_id(tasks: Option<&data::TasksTables>, task_id: u64, step_idx: usize) -> Option<String> {
    let t = tasks?;
    let def = t.tasks.get(&task_id.to_string())?;
    def.steps.get(step_idx).cloned()
}

#[derive(Deserialize, Default)]
pub struct ListQuery {
    pub q: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub class: Option<String>,
}

pub async fn list_players(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let accounts = data::discover_accounts(&st.cfg.data_dir);
    let online = online_accounts(&st).await;
    let tasks = data::load_tasks(&st.cfg.data_dir);
    let authored = load_authored_names(&st.cfg.data_dir);
    let class_filter = match q
        .class
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "player" => Some("player"),
            "tester" => Some("tester"),
            "synthetic" => Some("synthetic"),
            _ => {
                return Err(ApiError::bad_request(
                    "class must be one of player, tester, synthetic",
                ))
            }
        },
    };
    let needle = q.q.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    let filtered: Vec<&data::AccountInfo> = accounts
        .iter()
        .filter(|a| needle.is_empty() || a.account.to_ascii_lowercase().contains(&needle))
        .filter(|a| {
            class_filter
                .map(|c| classify_account(&a.account).0 == c)
                .unwrap_or(true)
        })
        .collect();
    let total = filtered.len();
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or(0);
    let mut players = Vec::new();
    for info in filtered.into_iter().skip(offset).take(limit) {
        let account = &info.account;
        let (account_class, account_class_basis) = classify_account(account);
        let progress = data::load_progress(&st.cfg.data_dir, account);
        let prog = data::load_prog(&st.cfg.data_dir, account);
        let roster_count = data::load_roster(&st.cfg.data_dir, account)
            .map(|r| r.len())
            .unwrap_or_else(|| {
                prog.as_ref()
                    .and_then(|p| p.get("chars"))
                    .and_then(|c| c.as_object())
                    .map(|m| m.len())
                    .unwrap_or(0)
            });
        let uid = progress
            .as_ref()
            .and_then(|p| p.get("role_id"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let map_id = progress
            .as_ref()
            .and_then(|p| p.get("map_id"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let map_name = authored.map_names.get(&map_id.to_string()).cloned();
        let mut active_task_id: Option<u64> = None;
        let current_task = progress
            .as_ref()
            .and_then(|p| p.get("task"))
            .and_then(|t| {
                let tid = t.get("task_id").and_then(|v| v.as_u64())?;
                active_task_id = Some(tid);
                let step_idx = t.get("step_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let step_id = resolve_step_id(tasks.as_ref(), tid, step_idx)
                    .or_else(|| t.get("step_id").and_then(|v| v.as_str()).map(|s| s.to_string()));
                Some(json!({"task_id": tid, "step_id": step_id}))
            });
        let active_task_name = active_task_id
            .and_then(|tid| authored.task_names.get(&tid.to_string()).cloned());
        let completed_tasks = prog
            .as_ref()
            .map(|p| arr_len(p.get("completed_tasks")))
            .unwrap_or(0);
        players.push(json!({
            "account": account,
            "account_class": account_class,
            "account_class_basis": account_class_basis,
            "uid": uid,
            "online": online.contains(account),
            "level": prog.as_ref().and_then(|p| p.get("team_level")).and_then(|v| v.as_u64()).unwrap_or(0),
            "world_level": prog.as_ref().and_then(|p| p.get("world_level")).and_then(|v| v.as_u64()).unwrap_or(0),
            "team_exp": prog.as_ref().and_then(|p| p.get("team_exp")).and_then(|v| v.as_i64()).unwrap_or(0),
            "map_id": map_id,
            "map_name": map_name,
            "current_task": current_task,
            "active_task_name": active_task_name,
            "completed_tasks": completed_tasks,
            "roster_count": roster_count,
            "modified_ms": if info.modified_ms > 0 { info.modified_ms } else { data::account_modified_ms(&st.cfg.data_dir, account) },
            "synthetic": info.synthetic,
        }));
    }
    Ok(Json(json!({"total": total, "players": players})))
}

pub async fn get_player(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(account): Path<String>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    if !crate::util::is_safe_account(&account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    let progress = data::load_progress(&st.cfg.data_dir, &account);
    let prog = data::load_prog(&st.cfg.data_dir, &account);
    if progress.is_none() && prog.is_none() {
        return Err(ApiError::not_found(format!("account '{account}' not found")));
    }
    let online = online_accounts(&st).await.contains(&account);
    let catalog = load_catalog(&st.cfg);
    let tasks = data::load_tasks(&st.cfg.data_dir);
    let authored = load_authored_names(&st.cfg.data_dir);

    let uid = progress
        .as_ref()
        .and_then(|p| p.get("role_id"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let map_id = progress
        .as_ref()
        .and_then(|p| p.get("map_id"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let map_name = authored.map_names.get(&map_id.to_string()).cloned();
    let stamina = prog
        .as_ref()
        .and_then(|p| p.get("stamina"))
        .cloned()
        .unwrap_or(Value::Null);

    let roster: Vec<u64> = data::load_roster(&st.cfg.data_dir, &account).unwrap_or_else(|| {
        prog.as_ref()
            .and_then(|p| p.get("chars"))
            .and_then(|c| c.as_object())
            .map(|m| {
                let mut v: Vec<u64> = m.keys().filter_map(|k| k.parse::<u64>().ok()).collect();
                v.sort_unstable();
                v.into_iter().map(|inst| inst % 10000).collect()
            })
            .unwrap_or_default()
    });

    let mut characters = Vec::new();
    if let Some(chars) = prog
        .as_ref()
        .and_then(|p| p.get("chars"))
        .and_then(|c| c.as_object())
    {
        let mut entries: Vec<(u64, &Value)> = chars
            .iter()
            .filter_map(|(k, v)| k.parse::<u64>().ok().map(|k| (k, v)))
            .collect();
        entries.sort_by_key(|(k, _)| *k);
        for (inst_id, v) in entries {
            let character_id = inst_id % 10000;
            characters.push(json!({
                "inst_id": inst_id.to_string(),
                "character_id": character_id,
                "level": v.get("level").and_then(|x| x.as_u64()).unwrap_or(0),
                "break_level": v.get("break_level").and_then(|x| x.as_u64()).unwrap_or(0),
                "motive_uniq_id": v.get("motive_uniq_id").and_then(|x| x.as_u64()).unwrap_or(0),
            }));
        }
    }

    let mut wallet = Vec::new();
    if let Some(w) = prog
        .as_ref()
        .and_then(|p| p.get("wallet"))
        .and_then(|w| w.as_object())
    {
        let mut items: Vec<(u32, u64)> = w
            .iter()
            .filter_map(|(k, v)| {
                Some((k.parse::<u32>().ok()?, v.as_u64().unwrap_or(0)))
            })
            .collect();
        items.sort_by_key(|(k, _)| *k);
        for (money_type, amount) in items {
            wallet.push(json!({"money_type": money_type, "amount": amount}));
        }
    }

    let mut inventory = Vec::new();
    if let Some(items) = progress
        .as_ref()
        .and_then(|p| p.get("items"))
        .and_then(|v| v.as_array())
    {
        for entry in items {
            let Some(arr) = entry.as_array() else { continue };
            let Some(iid) = arr.first().and_then(|v| v.as_u64()) else {
                continue;
            };
            let count = arr.get(1).and_then(|v| v.as_u64()).unwrap_or(0);
            let id = iid.to_string();
            let (name, category) = match catalog.by_id.get(&id).map(|i| &catalog.items[*i]) {
                Some(it) => (it.name.clone(), it.category.clone()),
                None => (format!("Unknown item {id}"), "unknown".to_string()),
            };
            inventory.push(json!({
                "item_id": iid,
                "count": count,
                "name": name,
                "category": category,
            }));
        }
    }

    let mut active_task_id: Option<u64> = None;
    let main_task = progress
        .as_ref()
        .and_then(|p| p.get("task"))
        .and_then(|t| {
            let task_id = t.get("task_id").and_then(|v| v.as_u64())?;
            active_task_id = Some(task_id);
            let step_idx = t.get("step_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let step_id = resolve_step_id(tasks.as_ref(), task_id, step_idx);
            let progress_count: u64 = t
                .get("progress")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.get(1).and_then(|x| x.as_u64()))
                        .sum()
                })
                .unwrap_or(0);
            Some(json!({
                "task_id": task_id,
                "step_idx": step_idx,
                "step_id": step_id,
                "progress_count": progress_count,
            }))
        });
    let active_task_name =
        active_task_id.and_then(|tid| authored.task_names.get(&tid.to_string()).cloned());

    let completed_set: HashSet<u64> = prog
        .as_ref()
        .and_then(|p| p.get("completed_tasks"))
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
        .unwrap_or_default();
    let mut side_tasks_active = Vec::new();
    if let Some(side) = prog
        .as_ref()
        .and_then(|p| p.get("side_tasks"))
        .and_then(|s| s.as_object())
    {
        let mut keys: Vec<&String> = side.keys().collect();
        keys.sort();
        for k in keys {
            let v = &side[k];
            let Some(tid) = v.get("task_id").and_then(|x| x.as_u64()) else {
                continue;
            };
            if completed_set.contains(&tid) {
                continue;
            }
            let step_idx = v.get("step_idx").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let step_id = resolve_step_id(tasks.as_ref(), tid, step_idx);
            side_tasks_active.push(json!({
                "task_id": tid,
                "step_id": step_id,
                "step_idx": step_idx,
            }));
        }
    }

    let quests = json!({
        "main": main_task,
        "accepted_tasks": prog.as_ref().and_then(|p| p.get("accepted_tasks")).cloned().unwrap_or(json!([])),
        "side_tasks_active": side_tasks_active,
        "completed_count": completed_set.len(),
        "tracked_tasks": prog.as_ref().and_then(|p| p.get("tracked_tasks")).cloned().unwrap_or(json!([])),
    });

    let team = data::load_team(&st.cfg.data_dir, &account).map(|t| {
        let slot = t.get("slot").and_then(|v| v.as_u64()).unwrap_or(0);
        let mut members = Vec::new();
        if let Some(arr) = t.get("members").and_then(|m| m.as_array()) {
            for m in arr {
                let Some(parts) = m.as_array() else { continue };
                let inst_id = parts.first().and_then(|v| v.as_u64()).unwrap_or(0);
                let character_id = parts.get(1).and_then(|v| v.as_u64()).unwrap_or(0);
                let mut gems = Vec::new();
                if let Some(gs) = parts.get(2).and_then(|v| v.as_array()) {
                    for g in gs {
                        let Some(gp) = g.as_array() else { continue };
                        gems.push(json!({
                            "slot": gp.first().and_then(|v| v.as_u64()).unwrap_or(0),
                            "item_id": gp.get(1).and_then(|v| v.as_u64()).unwrap_or(0),
                            "state": gp.get(2).and_then(|v| v.as_u64()).unwrap_or(0),
                        }));
                    }
                }
                members.push(json!({
                    "inst_id": inst_id.to_string(),
                    "character_id": character_id,
                    "gems": gems,
                }));
            }
        }
        json!({"slot": slot, "members": members})
    });

    let mail_state = data::load_mail_state(&st.cfg.data_dir, &account);
    let mut admin_mails = Vec::new();
    if let Some(mail_file) = read_json::<Value>(&st.cfg.mail_file()) {
        if let Some(mails) = mail_file.get("mails").and_then(|m| m.as_array()) {
            for m in mails {
                let acct = m.get("account").and_then(|a| a.as_str()).unwrap_or("");
                if acct != account && acct != "*" {
                    continue;
                }
                let mail_id = m.get("mail_id").and_then(|x| x.as_u64()).unwrap_or(0);
                let subject = m.get("subject").and_then(|x| x.as_str()).unwrap_or("");
                let delivered_at = m.get("created_at_ms").and_then(|x| x.as_i64());
                admin_mails.push(json!({
                    "mail_id": mail_id,
                    "subject": subject,
                    "claimed": mail_state.claimed.contains(&mail_id),
                    "delivered_at_ms": delivered_at,
                }));
            }
        }
    }

    let files: Vec<Value> = data::account_files(&st.cfg.data_dir, &account)
        .into_iter()
        .map(|(name, _, size, modified_ms)| {
            json!({"name": name, "size": size, "modified_ms": modified_ms})
        })
        .collect();

    let (account_class, account_class_basis) = classify_account(&account);
    Ok(Json(json!({
        "account": account,
        "account_class": account_class,
        "account_class_basis": account_class_basis,
        "uid": uid,
        "online": online,
        "level": prog.as_ref().and_then(|p| p.get("team_level")).and_then(|v| v.as_u64()).unwrap_or(0),
        "world_level": prog.as_ref().and_then(|p| p.get("world_level")).and_then(|v| v.as_u64()).unwrap_or(0),
        "team_exp": prog.as_ref().and_then(|p| p.get("team_exp")).and_then(|v| v.as_i64()).unwrap_or(0),
        "map_id": map_id,
        "map_name": map_name,
        "active_task_name": active_task_name,
        "stamina": stamina,
        "characters": characters,
        "roster": roster,
        "wallet": wallet,
        "inventory": inventory,
        "quests": quests,
        "team": team,
        "reactor": {"gems": []},
        "mail": {
            "claimed_ids": mail_state.claimed,
            "deleted_ids": mail_state.deleted,
            "admin_mails": admin_mails,
        },
        "files": files,
    })))
}

// ---------------- Developer Mode offline edits ----------------

#[derive(Deserialize)]
pub struct DevItemReq {
    pub op: String,
    #[serde(deserialize_with = "crate::util::de_id")]
    pub item_id: String,
    pub count: u64,
    pub confirm: String,
}

async fn ensure_gateways_off(st: &AppState) -> ApiResult<()> {
    if crate::services::tcp_open(st.cfg.game_gate_port).await
        || crate::services::tcp_open(st.cfg.recorder_gate_port).await
    {
        return Err(ApiError::conflict(
            "game gateway is listening; stop game services before editing player state",
        ));
    }
    Ok(())
}

pub async fn dev_items(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(account): Path<String>,
    Json(body): Json<DevItemReq>,
) -> ApiResult<Json<Value>> {
    auth.require_dev()?;
    if body.confirm != "EDIT PLAYER" {
        return Err(ApiError::bad_request("confirm must be \"EDIT PLAYER\""));
    }
    if !crate::util::is_safe_account(&account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    if body.item_id.parse::<u64>().is_err() {
        return Err(ApiError::bad_request("item_id must be numeric"));
    }
    if body.count == 0 || body.count > 999_999 {
        return Err(ApiError::bad_request("count must be between 1 and 999999"));
    }
    if body.op != "add" && body.op != "remove" {
        return Err(ApiError::bad_request("op must be 'add' or 'remove'"));
    }
    ensure_gateways_off(&st).await?;
    let progress_path = data::progress_path(&st.cfg.data_dir, &account);
    if !progress_path.is_file() {
        return Err(ApiError::not_found(format!(
            "progress_{account}.json not found"
        )));
    }
    // Validate item against authored progression tables.
    let prog_table = read_json::<Value>(&st.cfg.data_dir.join("progression.json"))
        .ok_or_else(|| ApiError::internal("data/progression.json unavailable"))?;
    if prog_table
        .get("items")
        .and_then(|i| i.get(&body.item_id))
        .is_none()
    {
        return Err(ApiError::bad_request(format!(
            "item {} does not exist in data/progression.json",
            body.item_id
        )));
    }
    let item_num: u64 = body.item_id.parse().unwrap();
    let _g = st.store.lock();
    let mut progress: Value = read_json(&progress_path)
        .ok_or_else(|| ApiError::internal("player progress file unreadable"))?;
    let mut items: Vec<(u64, u64)> = progress
        .get("items")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let arr = e.as_array()?;
                    Some((arr.first()?.as_u64()?, arr.get(1)?.as_u64()?))
                })
                .collect()
        })
        .unwrap_or_default();
    let pos = items.iter().position(|(id, _)| *id == item_num);
    let old_count = pos.map(|p| items[p].1).unwrap_or(0);
    let new_count = if body.op == "add" {
        old_count
            .checked_add(body.count)
            .ok_or_else(|| ApiError::bad_request("count overflow"))?
    } else {
        if old_count < body.count {
            return Err(ApiError::bad_request(format!(
                "cannot remove {} of item {}; player has {}",
                body.count, item_num, old_count
            )));
        }
        old_count - body.count
    };
    match pos {
        Some(p) => {
            if new_count == 0 {
                items.remove(p);
            } else {
                items[p].1 = new_count;
            }
        }
        None => items.push((item_num, new_count)),
    }
    let checkpoint = format!("auto_pre_edit_{}_{}", account, now_ms());
    crate::api_archive::create_checkpoint_at(&st.cfg, &checkpoint, &account, "auto_pre_dev_edit")?;
    progress["items"] = Value::Array(
        items
            .iter()
            .map(|(id, c)| json!([id, c]))
            .collect::<Vec<Value>>(),
    );
    st.store.write_json(&progress_path, &progress)?;
    drop(_g);
    let action = if body.op == "add" {
        "players.dev_item_add"
    } else {
        "players.dev_item_remove"
    };
    let entry = st.store.append_audit(
        &auth.username,
        &auth.role_str,
        action,
        &account,
        "ok",
        &format!(
            "item {} count {} -> {} (op {}), checkpoint {}",
            body.item_id, old_count, new_count, body.op, checkpoint
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "account": account,
        "op": body.op,
        "item_id": body.item_id,
        "previous_count": old_count,
        "new_count": new_count,
        "checkpoint": checkpoint,
        "audit_id": entry.id,
    })))
}

#[derive(Deserialize)]
pub struct DevWalletReq {
    #[serde(deserialize_with = "crate::util::de_id")]
    pub money_type: String,
    pub delta: i64,
    pub confirm: String,
}

pub async fn dev_wallet(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(account): Path<String>,
    Json(body): Json<DevWalletReq>,
) -> ApiResult<Json<Value>> {
    auth.require_dev()?;
    if body.confirm != "EDIT PLAYER" {
        return Err(ApiError::bad_request("confirm must be \"EDIT PLAYER\""));
    }
    if !crate::util::is_safe_account(&account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    if body.delta == 0 || body.delta.abs() > 1_000_000_000 {
        return Err(ApiError::bad_request("delta must be non-zero and bounded"));
    }
    ensure_gateways_off(&st).await?;
    let prog_path = data::prog_path(&st.cfg.data_dir, &account);
    if !prog_path.is_file() {
        return Err(ApiError::not_found(format!("prog_{account}.json not found")));
    }
    let prog_table = read_json::<Value>(&st.cfg.data_dir.join("progression.json"))
        .ok_or_else(|| ApiError::internal("data/progression.json unavailable"))?;
    let money = prog_table
        .get("money")
        .and_then(|m| m.as_object())
        .ok_or_else(|| ApiError::internal("progression.json money table unavailable"))?;
    let valid_money = money.contains_key(&body.money_type)
        || money.values().any(|v| {
            v.get("money_type")
                .and_then(|x| x.as_u64())
                .map(|n| n.to_string() == body.money_type)
                .unwrap_or(false)
        });
    if !valid_money {
        return Err(ApiError::bad_request(format!(
            "money_type {} does not exist in data/progression.json",
            body.money_type
        )));
    }
    let _g = st.store.lock();
    let mut prog: Value = read_json(&prog_path)
        .ok_or_else(|| ApiError::internal("player prog file unreadable"))?;
    let old = prog
        .get("wallet")
        .and_then(|w| w.get(&body.money_type))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let new_amount = old
        .checked_add(body.delta)
        .ok_or_else(|| ApiError::bad_request("amount overflow"))?;
    if new_amount < 0 {
        return Err(ApiError::bad_request(format!(
            "wallet adjustment would make money_type {} negative ({} + {})",
            body.money_type, old, body.delta
        )));
    }
    let checkpoint = format!("auto_pre_wallet_{}_{}", account, now_ms());
    crate::api_archive::create_checkpoint_at(&st.cfg, &checkpoint, &account, "auto_pre_dev_edit")?;
    if !prog.get("wallet").map(|w| w.is_object()).unwrap_or(false) {
        prog["wallet"] = json!({});
    }
    prog["wallet"][&body.money_type] = json!(new_amount);
    st.store.write_json(&prog_path, &prog)?;
    drop(_g);
    let entry = st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "players.dev_wallet",
        &account,
        "ok",
        &format!(
            "money_type {} {} -> {} (delta {}), checkpoint {}",
            body.money_type, old, new_amount, body.delta, checkpoint
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "account": account,
        "money_type": body.money_type,
        "previous_amount": old,
        "amount": new_amount,
        "delta": body.delta,
        "checkpoint": checkpoint,
        "audit_id": entry.id,
    })))
}

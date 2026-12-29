//! Players list/detail and Developer Mode offline player edits.

use crate::auth::AuthUser;
use crate::catalog::load_catalog;
use crate::equipment;
use crate::semantic;
use crate::data;
use crate::error::{ApiError, ApiResult};
use crate::util::{
    json_value_id_string, json_value_to_i64, json_value_to_u64, now_ms, read_json, read_json_checked,
};
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// Explicit account classification used by UI filter chips.
///
/// Classification is heuristic (based on account naming conventions) and is
/// always reported with a human-readable basis plus `account_class_confidence`.
/// It never modifies, deletes or resets accounts.
pub fn classify_account(account: &str) -> (&'static str, &'static str) {
    let raw = account.trim();
    let a = raw.to_ascii_lowercase();
    if let Some(rest) = a.strip_prefix("tester") {
        if rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit()) {
            return (
                "tester",
                "Heuristic: account name is tester or tester followed only by digits",
            );
        }
    }
    if raw.chars().count() <= 1 {
        return (
            "unknown",
            "Heuristic: ambiguous single-character account name; not confirmed as a regular player or automated test",
        );
    }
    const SYNTHETIC_PREFIXES: &[(&str, &str)] = &[
        ("itest", "Heuristic: account name matches automated integration-test prefix itest"),
        ("conformance", "Heuristic: account name matches automated conformance-test prefix"),
        ("regress", "Heuristic: account name matches regression-test prefix"),
        ("verify-replay", "Heuristic: account name matches verification replay prefix"),
        ("official-replay", "Heuristic: account name matches replay harness prefix"),
        ("sysreplay", "Heuristic: account name matches system replay prefix"),
        ("sys-", "Heuristic: account name matches system harness prefix sys-"),
        ("dbg", "Heuristic: account name matches debug probe prefix dbg"),
        ("bpe2e", "Heuristic: account name matches Blueprint end-to-end test prefix"),
        ("bp-", "Heuristic: account name matches Blueprint test prefix bp-"),
        ("qareadinessprobe", "Heuristic: account name matches QA readiness probe prefix"),
        ("qaud", "Heuristic: account name matches QA audit prefix qaud"),
        ("probe", "Heuristic: account name matches probe prefix"),
        ("fixture", "Heuristic: account name matches fixture prefix"),
        ("synth", "Heuristic: account name matches synthetic account prefix"),
        ("diag", "Heuristic: account name matches diagnostic probe prefix diag"),
        ("eco-", "Heuristic: account name matches economy-test prefix eco-"),
        ("gametest", "Heuristic: account name matches gameplay-test prefix"),
        ("worldtest", "Heuristic: account name matches world-test prefix"),
        ("motcheck", "Heuristic: account name matches motive-check probe prefix"),
        ("mig", "Heuristic: account name matches migration-test prefix mig"),
        ("test-", "Heuristic: account name matches test- prefix"),
    ];
    for (prefix, label) in SYNTHETIC_PREFIXES {
        if a.starts_with(prefix) {
            return ("synthetic", label);
        }
    }
    if a.starts_with("test") && !a.starts_with("tester") {
        return (
            "synthetic",
            "Heuristic: account name starts with test (but not tester)",
        );
    }
    if a.starts_with("qa") {
        if let Some(c) = a.as_bytes().get(2) {
            if c.is_ascii_digit() || *c == b'-' || *c == b'_' {
                return (
                    "synthetic",
                    "Heuristic: account name matches QA-prefixed account pattern",
                );
            }
        }
    }
    (
        "player",
        "Heuristic: no automated-test naming marker was found; treated as a regular player account",
    )
}

fn account_class_counts(accounts: &[data::AccountInfo]) -> Value {
    let mut counts = serde_json::Map::new();
    for key in ["player", "tester", "synthetic", "unknown"] {
        counts.insert(key.to_string(), json!(0));
    }
    for info in accounts {
        let (class, _) = classify_account(&info.account);
        let cur = counts.get(class).and_then(|v| v.as_u64()).unwrap_or(0);
        counts.insert(class.to_string(), json!(cur + 1));
    }
    counts.insert(
        "classification_method".to_string(),
        json!("heuristic_from_account_name_not_authoritative"),
    );
    Value::Object(counts)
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
    if st.db.is_some() {
        return db_list_players(&st, &q).await;
    }
    let accounts = data::discover_accounts(&st.cfg.data_dir);
    let online = online_accounts(&st).await;
    let tasks = data::load_tasks(&st.cfg.data_dir);
    let meta = &st.metadata;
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
            "unknown" => Some("unknown"),
            "all" | "any" => None,
            _ => {
                return Err(ApiError::bad_request(
                    "class must be one of player, tester, synthetic, unknown, all",
                ))
            }
        },
    };
    let class_counts = account_class_counts(&accounts);
    let needle = q.q.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    let mut rows: Vec<Value> = Vec::new();
    for info in &accounts {
        let account = &info.account;
        let (account_class, account_class_basis) = classify_account(account);
        if let Some(want) = class_filter {
            if account_class != want {
                continue;
            }
        }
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
        let location = semantic::resolve_location(meta, map_id);
        let map_name = location.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
        let map_label = location
            .get("display_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let map_kind = location.get("kind").and_then(|v| v.as_str()).map(|s| s.to_string());
        let map_kind_label = location
            .get("kind_label")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let quest_state = semantic::resolve_player_quests(
            meta,
            tasks.as_ref(),
            progress.as_ref(),
            prog.as_ref(),
        );
        let main = &quest_state.main;
        let main_obj = main.as_object();
        let current_task = if main_obj.is_some() {
            let status = main.get("status").and_then(|v| v.as_str()).unwrap_or("active");
            json!({
                "task_id": main.get("task_id"),
                "step_id": main.get("step_id"),
                "step_idx": main.get("step_idx"),
                "name": main.get("name"),
                "display_name": main.get("display_name"),
                "category": main.get("category"),
                "kind": main.get("kind"),
                "status": status,
                "resolved": main.get("resolved"),
                "objective": main.get("objective"),
                "objectives": main.get("objectives"),
                "progress_count": main.get("progress_count"),
            })
        } else {
            Value::Null
        };
        let current_task_name = if main_obj.is_some() {
            main.get("display_name").and_then(|v| v.as_str()).map(|s| s.to_string())
        } else {
            None
        };
        let current_task_status = if main_obj.is_some() {
            main.get("status").and_then(|v| v.as_str()).map(|s| s.to_string())
        } else {
            None
        };
        let current_task_objective = if main_obj.is_some() {
            main.get("objective").and_then(|v| v.as_str()).map(|s| s.to_string())
        } else {
            None
        };
        let primary_active = quest_state.primary_active.clone();
        let active_task_name = primary_active
            .as_ref()
            .filter(|q| q.get("resolved").and_then(|v| v.as_bool()).unwrap_or(false))
            .and_then(|q| q.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let active_task_id = primary_active
            .as_ref()
            .and_then(|q| q.get("task_id"))
            .and_then(|v| v.as_u64());
        let completed_tasks = quest_state.completed.len();
        let row = json!({
            "account": account,
            "account_class": account_class,
            "account_class_basis": account_class_basis,
            "account_class_confidence": "heuristic",
            "account_class_authoritative": false,
            "uid": uid.to_string(),
            "online": online.contains(account),
            "level": prog.as_ref().and_then(|p| p.get("team_level")).and_then(|v| v.as_u64()).unwrap_or(0),
            "level_label": meta.terminology_label("team_level", "Reputation Level"),
            "world_level": prog.as_ref().and_then(|p| p.get("world_level")).and_then(|v| v.as_u64()).unwrap_or(0),
            "team_exp": prog.as_ref().and_then(|p| p.get("team_exp")).and_then(|v| v.as_i64()).unwrap_or(0),
            "map_id": map_id.to_string(),
            "map_name": map_name,
            "map_label": map_label,
            "map_kind": map_kind,
            "map_kind_label": map_kind_label,
            "current_task": current_task,
            "current_task_name": current_task_name,
            "current_task_status": current_task_status,
            "current_task_objective": current_task_objective,
            "active_task_name": active_task_name,
            "active_task_id": active_task_id,
            "active_quest": primary_active,
            "quests_active_count": quest_state.active_quests.len(),
            "completed_tasks": completed_tasks,
            "roster_count": roster_count,
            "modified_ms": if info.modified_ms > 0 { info.modified_ms } else { data::account_modified_ms(&st.cfg.data_dir, account) },
            "synthetic": info.synthetic,
        });
        if !needle.is_empty() {
            let hay = serde_json::to_string(&row).unwrap_or_default().to_ascii_lowercase();
            if !hay.contains(&needle) {
                continue;
            }
        }
        rows.push(row);
    }
    let total = rows.len();
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or(0);
    let page: Vec<Value> = rows.into_iter().skip(offset).take(limit).collect();
    Ok(Json(json!({
        "total": total,
        "players": page,
        "class_counts": class_counts,
        "account_class_confidence": "heuristic",
        "account_class_authoritative": false
    })))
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
    if st.db.is_some() {
        return db_get_player(&st, &account).await;
    }
    let progress = data::load_progress(&st.cfg.data_dir, &account);
    let prog = data::load_prog(&st.cfg.data_dir, &account);
    if progress.is_none() && prog.is_none() {
        return Err(ApiError::not_found(format!("account '{account}' not found")));
    }
    let online = online_accounts(&st).await.contains(&account);
    let catalog = load_catalog(&st.cfg);
    let unique_items = equipment::unique_items_from_prog(prog.as_ref());
    let tasks = data::load_tasks(&st.cfg.data_dir);
    let meta = &st.metadata;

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
    let mut location = semantic::resolve_location(meta, map_id);
    if let Some(obj) = location.as_object_mut() {
        obj.insert("map_id".into(), json!(map_id.to_string()));
    }
    let map_name = location.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
    let map_label = location.get("display_name").and_then(|v| v.as_str()).map(|s| s.to_string());
    let map_kind = location.get("kind").and_then(|v| v.as_str()).map(|s| s.to_string());
    let map_kind_label = location.get("kind_label").and_then(|v| v.as_str()).map(|s| s.to_string());
    let stamina = prog
        .as_ref()
        .and_then(|p| p.get("stamina"))
        .cloned()
        .unwrap_or(Value::Null);

    let roster: Vec<String> = data::load_roster(&st.cfg.data_dir, &account)
        .unwrap_or_else(|| {
            prog.as_ref()
                .and_then(|p| p.get("chars"))
                .and_then(|c| c.as_object())
                .map(|m| {
                    let mut v: Vec<u64> = m.keys().filter_map(|k| k.parse::<u64>().ok()).collect();
                    v.sort_unstable();
                    v.into_iter().map(|inst| inst % 10000).collect()
                })
                .unwrap_or_default()
        })
        .into_iter()
        .map(|v| v.to_string())
        .collect();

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
            let cid_s = character_id.to_string();
            let inst_s = inst_id.to_string();
            let (char_name, char_icon) = catalog
                .by_id
                .get(&cid_s)
                .map(|i| &catalog.items[*i])
                .map(|c| (Some(c.name.clone()), c.icon_url.clone()))
                .unwrap_or((None, None));
            let motive_uniq_id = v
                .get("motive_uniq_id")
                .and_then(json_value_to_u64)
                .unwrap_or(0);
            let motive_uniq_s = motive_uniq_id.to_string();
            let motive = equipment::resolve_motive_for_character(
                &motive_uniq_s,
                Some(&inst_s),
                &unique_items,
                &catalog,
                equipment::FILE_UNIQUE_ITEM_SOURCE,
            );
            let gear = equipment::resolve_character_equipment(
                &inst_s,
                &unique_items,
                &catalog,
                equipment::FILE_UNIQUE_ITEM_SOURCE,
            );
            let skin_id_s = v
                .get("skin_id")
                .and_then(json_value_id_string)
                .unwrap_or_else(|| "0".to_string());
            characters.push(json!({
                "inst_id": inst_s,
                "character_id": cid_s,
                "name": char_name,
                "icon_url": char_icon,
                "level": v.get("level").and_then(|x| x.as_u64()).unwrap_or(0),
                "break_level": v.get("break_level").and_then(|x| x.as_u64()).unwrap_or(0),
                "motive_uniq_id": motive_uniq_s,
                "motive": motive,
                "equipment": gear,
                "skin_id": skin_id_s,
            }));
        }
    }

    let wallet = semantic::resolve_wallet(meta, prog.as_ref(), progress.as_ref(), Some(&catalog));
    let currency_catalog = semantic::resolve_currency_catalog(meta, &catalog);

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
            let (name, category, icon_url, rarity) =
                match catalog.by_id.get(&id).map(|i| &catalog.items[*i]) {
                    Some(it) => (
                        it.name.clone(),
                        it.category.clone(),
                        it.icon_url.clone(),
                        it.rarity,
                    ),
                    None => (format!("Unknown item {id}"), "unknown".to_string(), None, None),
                };
            inventory.push(json!({
                "item_id": id,
                "count": count,
                "name": name,
                "category": category,
                "icon_url": icon_url,
                "rarity": rarity,
            }));
        }
    }

    let quest_state = semantic::resolve_player_quests(
        meta,
        tasks.as_ref(),
        progress.as_ref(),
        prog.as_ref(),
    );
    let main_task = quest_state.main.clone();
    let main_obj = main_task.as_object();
    let active_task_name = quest_state
        .primary_active
        .as_ref()
        .filter(|q| q.get("resolved").and_then(|v| v.as_bool()).unwrap_or(false))
        .and_then(|q| q.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let current_task_name = if main_obj.is_some() {
        main_task.get("display_name").and_then(|v| v.as_str()).map(|s| s.to_string())
    } else {
        None
    };
    let current_task_status = if main_obj.is_some() {
        main_task.get("status").and_then(|v| v.as_str()).map(|s| s.to_string())
    } else {
        None
    };
    let side_tasks_active = quest_state.active_side_tasks.clone();

    let quests = json!({
        "main": main_task,
        "accepted_tasks": prog.as_ref().and_then(|p| p.get("accepted_tasks")).cloned().unwrap_or(json!([])),
        "accepted_quests": quest_state.accepted,
        "side_tasks_active": side_tasks_active,
        "active_quests": quest_state.active_quests,
        "primary_active": quest_state.primary_active,
        "tracked_quests": quest_state.tracked,
        "completed_count": quest_state.completed.len(),
        "tracked_tasks": prog.as_ref().and_then(|p| p.get("tracked_tasks")).cloned().unwrap_or(json!([])),
    });

    let team = data::load_team(&st.cfg.data_dir, &account).map(|t| {
        let slot = t.get("slot").and_then(|v| v.as_u64()).unwrap_or(0);
        let mut members = Vec::new();
        if let Some(arr) = t.get("members").and_then(|m| m.as_array()) {
            for m in arr {
                let Some(parts) = m.as_array() else { continue };
                let inst_id = parts
                    .first()
                    .and_then(json_value_id_string)
                    .unwrap_or_else(|| "0".to_string());
                let character_id = parts
                    .get(1)
                    .and_then(json_value_id_string)
                    .unwrap_or_else(|| "0".to_string());
                let mut gems = Vec::new();
                if let Some(gs) = parts.get(2).and_then(|v| v.as_array()) {
                    for g in gs {
                        let Some(gp) = g.as_array() else { continue };
                        gems.push(json!({
                            "slot": gp.first().and_then(|v| v.as_u64()).unwrap_or(0),
                            "item_id": gp
                                .get(1)
                                .and_then(json_value_id_string)
                                .unwrap_or_else(|| "0".to_string()),
                            "state": gp.get(2).and_then(|v| v.as_u64()).unwrap_or(0),
                        }));
                    }
                }
                members.push(json!({
                    "inst_id": inst_id,
                    "character_id": character_id,
                    "name": catalog
                        .by_id
                        .get(&character_id)
                        .map(|i| catalog.items[*i].name.clone()),
                    "gems": gems,
                }));
            }
        }
        json!({"slot": slot, "members": members})
    });

    let mail_state = data::load_mail_state(&st.cfg.data_dir, &account);
    let mut admin_mails = Vec::new();
    if let Some(mail_file) = read_json::<crate::api_mail::AdminMailFile>(&st.cfg.mail_file()) {
        for m in &mail_file.mails {
            if !crate::api_mail::admin_mail_visible_to(m, &account) {
                continue;
            }
            let mail_id = m.mail_id;
            admin_mails.push(json!({
                "mail_id": mail_id,
                "subject": m.subject,
                "claimed": mail_state.claimed.contains(&mail_id),
                "delivered_at_ms": m.created_at_ms,
            }));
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
        "account_class_confidence": "heuristic",
        "account_class_authoritative": false,
        "uid": uid.to_string(),
        "online": online,
        "level": prog.as_ref().and_then(|p| p.get("team_level")).and_then(|v| v.as_u64()).unwrap_or(0),
        "level_label": meta.terminology_label("team_level", "Reputation Level"),
        "world_level": prog.as_ref().and_then(|p| p.get("world_level")).and_then(|v| v.as_u64()).unwrap_or(0),
        "world_level_label": meta.terminology_label("world_level", "World Level"),
        "team_exp": prog.as_ref().and_then(|p| p.get("team_exp")).and_then(|v| v.as_i64()).unwrap_or(0),
        "team_exp_label": meta.terminology_label("team_exp", "Reputation EXP"),
        "map_id": map_id.to_string(),
        "map_name": map_name,
        "map_label": map_label,
        "map_kind": map_kind,
        "map_kind_label": map_kind_label,
        "location": location,
        "active_task_name": active_task_name,
        "current_task_name": current_task_name,
        "current_task_status": current_task_status,
        "stamina": stamina,
        "stamina_label": meta.terminology_label("stamina", "Vitality"),
        "characters": characters,
        "roster": roster,
        "wallet": wallet,
        "currency_catalog": currency_catalog,
        "inventory": inventory,
        "quests": quests,
        "terminology": meta.terminology_json(),
        "metadata": {
            "loaded": meta.loaded,
            "schema": meta.schema,
            "coverage": meta.coverage,
        },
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

// ---------------- Database-mode read models ----------------

fn parse_class_filter(raw: Option<&str>) -> ApiResult<Option<&'static str>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "player" => Ok(Some("player")),
            "tester" => Ok(Some("tester")),
            "synthetic" => Ok(Some("synthetic")),
            "unknown" => Ok(Some("unknown")),
            "all" | "any" => Ok(None),
            _ => Err(ApiError::bad_request(
                "class must be one of player, tester, synthetic, unknown, all",
            )),
        },
    }
}

async fn db_list_players(st: &Arc<AppState>, q: &ListQuery) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let class_filter = parse_class_filter(q.class.as_deref())?;
    let rows = crate::db::query_account_summaries(
        rt.pool(),
        q.q.as_deref(),
        None,
        5000,
    )
    .await?;
    let mut class_counts = serde_json::Map::new();
    for key in ["player", "tester", "synthetic", "unknown"] {
        class_counts.insert(key.to_string(), json!(0));
    }
    for row in &rows {
        let account = row.get("account").and_then(|v| v.as_str()).unwrap_or("");
        let (class, _) = classify_account(account);
        let cur = class_counts.get(class).and_then(|v| v.as_u64()).unwrap_or(0);
        class_counts.insert(class.to_string(), json!(cur + 1));
    }
    class_counts.insert(
        "classification_method".to_string(),
        json!("heuristic_from_account_name_not_authoritative"),
    );
    let meta = &st.metadata;
    let gameplay_map = crate::db::gameplay_overview_map(rt.pool()).await?;
    let mut players: Vec<Value> = Vec::new();
    for row in &rows {
        let account = row.get("account").and_then(|v| v.as_str()).unwrap_or("");
        let (account_class, account_class_basis) = classify_account(account);
        if let Some(want) = class_filter {
            if account_class != want {
                continue;
            }
        }
        let account_id = row
            .get("account_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let gp = gameplay_map.get(account_id);
        let map_id = gp
            .and_then(|g| g.get("map_id"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let location = semantic::resolve_location(meta, map_id.max(0) as u64);
        let level = gp
            .and_then(|g| g.get("team_level"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let team_exp = gp
            .and_then(|g| g.get("team_exp"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let roster_count = gp
            .and_then(|g| g.get("roster_count"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let side_quests = gp
            .and_then(|g| g.get("side_quests"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let completed_tasks = gp
            .and_then(|g| g.get("completed_tasks"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let main_task_id = gp
            .and_then(|g| g.get("main_task_id"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let current_task_name = if main_task_id != 0 {
            Some(meta.quest_display(&main_task_id.to_string()))
        } else {
            None
        };
        let role_id_str = row.get("role_id").and_then(json_value_id_string);
        let current_task = if main_task_id != 0 {
            json!({
                "task_id": main_task_id,
                "name": meta.quest_name(&main_task_id.to_string()),
                "display_name": meta.quest_display(&main_task_id.to_string()),
                "status": if completed_tasks > 0 { "active" } else { "active" },
                "resolved": meta.quest_name(&main_task_id.to_string()).is_some(),
            })
        } else {
            Value::Null
        };
        players.push(json!({
            "account": account,
            "account_class": account_class,
            "account_class_basis": account_class_basis,
            "account_class_confidence": "heuristic",
            "account_class_authoritative": false,
            "account_id": row.get("account_id"),
            "status": row.get("status"),
            "role_id": role_id_str,
            "state_rev": row.get("state_rev"),
            "existing_account": row.get("existing_account"),
            "created_at_ms": row.get("created_at_ms"),
            "updated_at_ms": row.get("updated_at_ms"),
            "uid": role_id_str,
            "online": row.get("online"),
            "online_sessions": row.get("online_sessions"),
            "level": level,
            "level_label": meta.terminology_label("team_level", "Reputation Level"),
            "world_level": 0,
            "world_level_label": meta.terminology_label("world_level", "World Level"),
            "team_exp": team_exp,
            "map_id": map_id.to_string(),
            "map_name": location.get("name").cloned().unwrap_or(Value::Null),
            "map_label": location.get("display_name").cloned().unwrap_or(Value::Null),
            "map_kind": location.get("kind").cloned().unwrap_or(Value::Null),
            "map_kind_label": location.get("kind_label").cloned().unwrap_or(Value::Null),
            "current_task": current_task,
            "current_task_name": current_task_name,
            "current_task_status": if main_task_id != 0 { Some("active") } else { None },
            "current_task_objective": Value::Null,
            "active_task_name": if main_task_id != 0 { Some(meta.quest_display(&main_task_id.to_string())) } else { None },
            "active_task_id": if main_task_id != 0 { json!(main_task_id) } else { Value::Null },
            "active_quest": Value::Null,
            "quests_active_count": side_quests + if main_task_id != 0 { 1 } else { 0 },
            "completed_tasks": completed_tasks,
            "roster_count": roster_count,
            "modified_ms": row.get("updated_at_ms"),
            "synthetic": account_class == "synthetic",
            "database_mode": true,
            "source": "game.v_account_summary+ops.v_online_sessions+game.v_player_*",
        }));
    }
    let total = players.len();
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or(0);
    let page: Vec<Value> = players.into_iter().skip(offset).take(limit).collect();
    Ok(Json(json!({
        "total": total,
        "players": page,
        "class_counts": class_counts,
        "account_class_confidence": "heuristic",
        "account_class_authoritative": false,
        "database_mode": true,
        "source": "game.v_account_summary+ops.v_online_sessions+game.v_player_*",
        "note": "Gameplay fields are read from least-privilege views granted by migration 0006; developer edits remain disabled and local save JSON is never read in database mode.",
    })))
}

async fn db_get_player(st: &Arc<AppState>, account: &str) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let Some((account_id, base)) = crate::db::find_account(rt.pool(), account).await? else {
        return Err(ApiError::not_found(format!("account '{account}' not found")));
    };
    let detail = crate::db::account_detail_json(rt.pool(), account_id, base).await?;
    let meta = &st.metadata;
    let catalog = load_catalog(&st.cfg);
    let tasks = data::load_tasks(&st.cfg.data_dir);
    let (account_class, account_class_basis) = classify_account(account);
    let display = detail
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or(account)
        .to_string();
    let role_id = detail.get("role_id").and_then(json_value_to_i64).unwrap_or(0);
    let role_id_str = detail.get("role_id").and_then(json_value_id_string);
    let mail = crate::db::account_mail_summary(rt.pool(), account_id, &display, role_id).await?;
    let gameplay = crate::db::load_account_gameplay(rt.pool(), account_id).await?;
    let snapshots = crate::db::list_account_snapshots(rt.pool(), Some(account_id), 100).await?;
    let unique_items: Vec<Value> = gameplay
        .get("unique_items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let progress_legacy = gameplay
        .get("progress")
        .filter(|v| !v.is_null())
        .cloned();
    let prog_legacy = gameplay.get("prog").filter(|v| !v.is_null()).cloned();
    let progress_row = gameplay.get("progress_row");
    let team_state = gameplay.get("team_state");
    let map_id = progress_row
        .and_then(|r| r.get("map_id"))
        .and_then(json_value_to_u64)
        .unwrap_or(0);
    let mut location = semantic::resolve_location(meta, map_id);
    if let Some(obj) = location.as_object_mut() {
        obj.insert("map_id".into(), json!(map_id.to_string()));
    }
    let level = team_state
        .and_then(|t| t.get("team_level"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let team_exp = team_state
        .and_then(|t| t.get("team_exp"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let pending_team_exp = team_state
        .and_then(|t| t.get("pending_team_exp"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let claimed_levels = team_state
        .and_then(|t| t.get("claimed_levels"))
        .cloned()
        .unwrap_or_else(|| json!([]));

    let mut characters = Vec::new();
    if let Some(rows) = gameplay.get("characters").and_then(|v| v.as_array()) {
        for c in rows {
            let inst_s = c
                .get("inst_id")
                .and_then(json_value_id_string)
                .unwrap_or_else(|| "0".to_string());
            let char_s = c
                .get("char_id")
                .and_then(json_value_id_string)
                .unwrap_or_else(|| "0".to_string());
            let (char_name, char_icon) = catalog
                .by_id
                .get(&char_s)
                .map(|i| &catalog.items[*i])
                .map(|ci| (Some(ci.name.clone()), ci.icon_url.clone()))
                .unwrap_or((None, None));
            let motive_uniq_s = c
                .get("motive_uniq_id")
                .and_then(json_value_id_string)
                .unwrap_or_else(|| "0".to_string());
            let motive = equipment::resolve_motive_for_character(
                &motive_uniq_s,
                Some(&inst_s),
                &unique_items,
                &catalog,
                equipment::DB_UNIQUE_ITEM_SOURCE,
            );
            let gear = equipment::resolve_character_equipment(
                &inst_s,
                &unique_items,
                &catalog,
                equipment::DB_UNIQUE_ITEM_SOURCE,
            );
            let skin_id_s = c
                .get("skin_id")
                .and_then(json_value_id_string)
                .unwrap_or_else(|| "0".to_string());
            characters.push(json!({
                "inst_id": inst_s,
                "character_id": char_s,
                "name": char_name,
                "icon_url": char_icon,
                "level": c.get("level").cloned().unwrap_or(json!(1)),
                "exp": c.get("exp").cloned().unwrap_or(json!(0)),
                "break_level": c.get("break_level").cloned().unwrap_or(json!(0)),
                "claimed_break_levels": c.get("claimed_break_levels").cloned().unwrap_or_else(|| json!([])),
                "motive_uniq_id": motive_uniq_s,
                "motive": motive,
                "equipment": gear,
                "skin_id": skin_id_s,
                "updated_at_ms": c.get("updated_at_ms").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    let roster = gameplay
        .get("roster_ids")
        .cloned()
        .unwrap_or_else(|| json!([]));

    let mut inventory = Vec::new();
    if let Some(rows) = gameplay.get("inventory").and_then(|v| v.as_array()) {
        for entry in rows {
            let Some(id) = entry.get("item_id").and_then(json_value_id_string) else {
                continue;
            };
            let count = entry.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
            let (name, category, icon_url, rarity) =
                match catalog.by_id.get(&id).map(|i| &catalog.items[*i]) {
                    Some(it) => (
                        it.name.clone(),
                        it.category.clone(),
                        it.icon_url.clone(),
                        it.rarity,
                    ),
                    None => (format!("Unknown item {id}"), "unknown".to_string(), None, None),
                };
            inventory.push(json!({
                "item_id": id,
                "count": count,
                "name": name,
                "category": category,
                "icon_url": icon_url,
                "rarity": rarity,
                "position": entry.get("position").cloned().unwrap_or(json!(0)),
                "updated_at_ms": entry.get("updated_at_ms").cloned().unwrap_or(Value::Null),
            }));
        }
    }

    let wallet = semantic::resolve_wallet(
        meta,
        prog_legacy.as_ref(),
        progress_legacy.as_ref(),
        Some(&catalog),
    );
    let currency_catalog = semantic::resolve_currency_catalog(meta, &catalog);

    let quest_state = semantic::resolve_player_quests(
        meta,
        tasks.as_ref(),
        progress_legacy.as_ref(),
        prog_legacy.as_ref(),
    );
    let main_task = quest_state.main.clone();
    let main_obj = main_task.as_object();
    let active_task_name = quest_state
        .primary_active
        .as_ref()
        .filter(|q| q.get("resolved").and_then(|v| v.as_bool()).unwrap_or(false))
        .and_then(|q| q.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let current_task_name = if main_obj.is_some() {
        main_task
            .get("display_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    } else {
        None
    };
    let current_task_status = if main_obj.is_some() {
        main_task
            .get("status")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    } else {
        None
    };
    let side_tasks_active = quest_state.active_side_tasks.clone();
    let quests = json!({
        "main": main_task,
        "accepted_tasks": prog_legacy
            .as_ref()
            .and_then(|p| p.get("accepted_tasks"))
            .cloned()
            .unwrap_or_else(|| json!([])),
        "accepted_quests": quest_state.accepted,
        "side_tasks_active": side_tasks_active,
        "active_quests": quest_state.active_quests,
        "primary_active": quest_state.primary_active,
        "tracked_quests": quest_state.tracked,
        "completed_count": quest_state.completed.len(),
        "tracked_tasks": [],
    });

    let team_members = gameplay
        .get("team")
        .and_then(|t| t.get("members"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    let team = json!({
        "slot": team_state.and_then(|t| t.get("slot")).and_then(|v| v.as_i64()).unwrap_or(1),
        "team_level": level,
        "team_exp": team_exp,
        "pending_team_exp": pending_team_exp,
        "claimed_levels": claimed_levels,
        "members": team_members,
        "members_detail": gameplay.get("team_members").cloned().unwrap_or_else(|| json!([])),
    });

    let mut persistence_obj = detail.get("persistence").cloned().unwrap_or(Value::Null);
    if let Some(obj) = persistence_obj.as_object_mut() {
        obj.insert(
            "read_views".into(),
            json!([
                "game.v_account_summary",
                "ops.v_online_sessions",
                "game.v_mail_claims",
                "game.welcome_deliveries (select columns)",
                "game.account_mail (select columns)",
                "game.v_player_progress",
                "game.v_player_characters",
                "game.v_player_roster",
                "game.v_player_inventory",
                "game.v_player_wallets",
                "game.v_player_wallet_legacy",
                "game.v_player_unique_items",
                "game.v_player_quest_states",
                "game.v_player_quest_completions",
                "game.v_player_quest_accepted",
                "game.v_player_team_state",
                "game.v_player_team_members",
                "game.v_account_snapshots",
                "access.v_invite_codes",
                "access.v_registration_settings",
                "admin.mail_batches/admin.mail_messages/admin.mail_recipients",
                "admin.audit_log"
            ]),
        );
        obj.insert(
            "gameplay_read_models".into(),
            json!("available: read-only security_invoker views granted to tinsley_blueprint by migration 0006"),
        );
    }

    let gameplay_block = json!({
        "available": true,
        "status": "available",
        "read_only": true,
        "source": gameplay.get("source").cloned().unwrap_or_else(|| json!([])),
        "unavailable_surfaces": ["developer_edits", "gameplay_mutations", "snapshot_create_restore"],
        "blockers": [
            "Server admin gameplay command API is not exposed: tinsley-server account API covers account administration only (no item, wallet or snapshot command route).",
            "tinsley_blueprint holds no INSERT/UPDATE/DELETE grant on game/access tables (health game_write_privilege=false)."
        ],
        "note": "Read-only gameplay views granted by migration 0006; gameplay mutations remain server-owned and Developer Mode edits/snapshot mutations fail closed with 503 DB_MODE_UNAVAILABLE.",
        "progress": progress_row,
        "team_state": team_state,
        "team_members": gameplay.get("team_members"),
        "characters": gameplay.get("characters"),
        "roster": gameplay.get("roster"),
        "inventory": gameplay.get("inventory"),
        "wallets": gameplay.get("wallets"),
        "wallet_legacy": gameplay.get("wallet_legacy"),
        "unique_items": gameplay.get("unique_items"),
        "quest_states": gameplay.get("quest_states"),
        "quest_completions": gameplay.get("quest_completions"),
        "accepted_tasks": gameplay.get("accepted_tasks"),
    });

    Ok(Json(json!({
        "account": display,
        "account_id": detail.get("account_id"),
        "status": detail.get("status"),
        "role_id": role_id_str,
        "state_rev": gameplay.get("state_rev").cloned().unwrap_or_else(|| detail.get("state_rev").cloned().unwrap_or(Value::Null)),
        "existing_account": detail.get("existing_account"),
        "created_at_ms": detail.get("created_at_ms"),
        "updated_at_ms": detail.get("updated_at_ms"),
        "online_sessions_detail": detail.get("online_sessions_detail"),
        "recent_admin_audit": detail.get("recent_admin_audit"),
        "account_class": account_class,
        "account_class_basis": account_class_basis,
        "account_class_confidence": "heuristic",
        "account_class_authoritative": false,
        "uid": role_id_str,
        "online": detail.get("online"),
        "level": level,
        "level_label": meta.terminology_label("team_level", "Reputation Level"),
        "world_level": 0,
        "world_level_label": meta.terminology_label("world_level", "World Level"),
        "team_exp": team_exp,
        "team_exp_label": meta.terminology_label("team_exp", "Reputation EXP"),
        "map_id": map_id.to_string(),
        "map_name": location.get("name"),
        "map_label": location.get("display_name"),
        "map_kind": location.get("kind"),
        "map_kind_label": location.get("kind_label"),
        "location": location,
        "active_task_name": active_task_name,
        "current_task_name": current_task_name,
        "current_task_status": current_task_status,
        "stamina": Value::Null,
        "stamina_label": meta.terminology_label("stamina", "Vitality"),
        "characters": characters,
        "roster": roster,
        "wallet": wallet,
        "currency_catalog": currency_catalog,
        "inventory": inventory,
        "unique_items": gameplay.get("unique_items"),
        "wallet_legacy": gameplay.get("wallet_legacy"),
        "quests": quests,
        "terminology": meta.terminology_json(),
        "metadata": {
            "loaded": meta.loaded,
            "schema": meta.schema,
            "coverage": meta.coverage,
        },
        "team": team,
        "reactor": {"gems": []},
        "mail": mail,
        "files": [],
        "database_mode": true,
        "persistence": persistence_obj,
        "gameplay": gameplay_block,
        "account_snapshots": {
            "available": true,
            "status": "metadata_only",
            "read_only": true,
            "metadata_only": true,
            "items": snapshots,
            "reason": "Snapshot metadata is readable through game.v_account_snapshots (payload excluded); create/clone/restore remain server-owned and fail closed in Blueprint.",
            "mutations": "unavailable: server-owned",
        },
        "note": "Database mode reads account identity/status/sessions, mail/welcome, and read-only gameplay/snapshot metadata views granted by migration 0006; local save files are never read or written and gameplay mutations remain server-owned.",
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
    if st.db.is_some() {
        return Err(ApiError::unavailable(
            "direct player save edits are disabled in database mode; exact blockers: (1) the server exposes no admin gameplay command API (account API routes cover account administration only), and (2) tinsley_blueprint holds no INSERT/UPDATE/DELETE grant on game/access tables; no local or database write was attempted",
        ));
    }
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
    let prog_table = read_json_checked::<Value>(&st.cfg.data_dir.join("progression.json"))
        .map_err(|e| ApiError::internal(format!("data/progression.json unreadable: {e}")))?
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
    // Fail closed on an unreadable or structurally corrupt target save; never
    // default `items` and overwrite the player's file.
    let mut progress: Value = read_json_checked::<Value>(&progress_path)
        .map_err(|e| ApiError::internal(format!("progress_{account}.json is corrupt: {e}")))?
        .ok_or_else(|| ApiError::internal("player progress file unreadable"))?;
    if !progress.is_object() {
        return Err(ApiError::internal(format!(
            "progress_{account}.json root is not a JSON object; refusing to edit corrupt save"
        )));
    }
    let mut items: Vec<(u64, u64)> = match progress.get("items") {
        None => Vec::new(),
        Some(Value::Array(a)) => {
            let mut parsed = Vec::with_capacity(a.len());
            for entry in a {
                let arr = entry.as_array().ok_or_else(|| {
                    ApiError::internal(format!(
                        "progress_{account}.json items contains a non-array entry; refusing to edit corrupt save"
                    ))
                })?;
                let id = arr.first().and_then(|v| v.as_u64()).ok_or_else(|| {
                    ApiError::internal(format!(
                        "progress_{account}.json items entry has no numeric item id; refusing to edit corrupt save"
                    ))
                })?;
                let count = arr.get(1).and_then(|v| v.as_u64()).ok_or_else(|| {
                    ApiError::internal(format!(
                        "progress_{account}.json items entry has no numeric count; refusing to edit corrupt save"
                    ))
                })?;
                parsed.push((id, count));
            }
            parsed
        }
        Some(_) => {
            return Err(ApiError::internal(format!(
                "progress_{account}.json items field is not an array; refusing to edit corrupt save"
            )))
        }
    };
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
    if st.db.is_some() {
        return Err(ApiError::unavailable(
            "direct player wallet edits are disabled in database mode; exact blockers: (1) the server exposes no admin gameplay command API (account API routes cover account administration only), and (2) tinsley_blueprint holds no INSERT/UPDATE/DELETE grant on game/access tables; no local or database write was attempted",
        ));
    }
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
    let prog_table = read_json_checked::<Value>(&st.cfg.data_dir.join("progression.json"))
        .map_err(|e| ApiError::internal(format!("data/progression.json unreadable: {e}")))?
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
    let currency_name = st.metadata.currency_display(&body.money_type);
    let _g = st.store.lock();
    // Fail closed on an unreadable or structurally corrupt target save; never
    // default `wallet` and overwrite the player's file.
    let mut prog: Value = read_json_checked::<Value>(&prog_path)
        .map_err(|e| ApiError::internal(format!("prog_{account}.json is corrupt: {e}")))?
        .ok_or_else(|| ApiError::internal("player prog file unreadable"))?;
    if !prog.is_object() {
        return Err(ApiError::internal(format!(
            "prog_{account}.json root is not a JSON object; refusing to edit corrupt save"
        )));
    }
    let old = match prog.get("wallet") {
        None => 0,
        Some(w) => {
            let wallet = w.as_object().ok_or_else(|| {
                ApiError::internal(format!(
                    "prog_{account}.json wallet field is not an object; refusing to edit corrupt save"
                ))
            })?;
            match wallet.get(&body.money_type) {
                None => 0,
                Some(v) => v.as_i64().ok_or_else(|| {
                    ApiError::internal(format!(
                        "prog_{account}.json wallet[{}] is not an integer; refusing to edit corrupt save",
                        body.money_type
                    ))
                })?,
            }
        }
    };
    let new_amount = old
        .checked_add(body.delta)
        .ok_or_else(|| ApiError::bad_request("amount overflow"))?;
    if new_amount < 0 {
        return Err(ApiError::bad_request(format!(
            "wallet adjustment would make {} (money type {}) negative ({} + {})",
            currency_name, body.money_type, old, body.delta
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
            "{} [money type {}] {} -> {} (delta {}), checkpoint {}",
            currency_name, body.money_type, old, new_amount, body.delta, checkpoint
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "account": account,
        "money_type": body.money_type,
        "currency_name": st.metadata.currency_name(&body.money_type),
        "currency_display_name": currency_name,
        "previous_amount": old,
        "amount": new_amount,
        "delta": body.delta,
        "checkpoint": checkpoint,
        "audit_id": entry.id,
    })))
}

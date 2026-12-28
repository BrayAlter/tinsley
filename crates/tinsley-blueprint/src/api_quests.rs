//! Quest inspector (read-only) over tasks.json, player state and the static
//! evidence-blocker predicate set.

use crate::auth::AuthUser;
use crate::data::{self, ActionDef, TasksTables};
use crate::error::{ApiError, ApiResult};
use crate::semantic;
use crate::util::{now_ms, read_json};
use crate::AppState;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Deserialize, Default)]
pub struct InspectQuery {
    pub account: Option<String>,
}

fn blocked_predicate(a: &ActionDef) -> Option<String> {
    let stt = a.server_target_type;
    match stt {
        54 => {
            if a.server_param3 == "0" {
                Some("type54 p3=0 cross-task wait variant is evidence-blocked (docs/EVIDENCE-BLOCKER-REGISTRY.md)".into())
            } else {
                None
            }
        }
        47 | 48 => Some(format!(
            "type{stt} character story buff wait is evidence-blocked"
        )),
        17 => {
            if a.server_param2 == "2" {
                Some("type17 mode2 clue predicate is evidence-blocked".into())
            } else {
                None
            }
        }
        27 => Some("type27 world-collection predicate is evidence-blocked".into()),
        51 => Some("type51 placement/wanted-poster predicate is evidence-blocked".into()),
        23 | 37 | 33 | 43 => Some(format!(
            "type{stt} scene predicate completion event is evidence-blocked"
        )),
        34 => {
            Some("type34/case34 predicate is evidence-blocked (case stage/advance evidence)".into())
        }
        _ => None,
    }
}

fn report_status_map(st: &AppState) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let path = st
        .cfg
        .repo_root
        .join("docs")
        .join("reports")
        .join("quest-compatibility-report.json");
    if let Some(v) = read_json::<Value>(&path) {
        if let Some(map) = v.get("server_target_types").and_then(|m| m.as_object()) {
            for (k, val) in map {
                if let Ok(t) = k.parse::<u32>() {
                    let status = val
                        .get("status")
                        .and_then(|s| s.as_str())
                        .unwrap_or("unknown")
                        .to_string();
                    out.insert(t, status);
                }
            }
        }
    }
    out
}

fn classify_action(
    a: &ActionDef,
    action_id: u64,
    player_progress: &HashMap<u64, u32>,
    task_completed: bool,
    report: &HashMap<u32, String>,
) -> (String, String) {
    if let Some(reason) = blocked_predicate(a) {
        if player_progress.get(&action_id).copied().unwrap_or(0) > 0 {
            return (
                "failed".into(),
                format!(
                    "player progress records this action but the server cannot advance it: {reason}"
                ),
            );
        }
        return ("unsupported".into(), reason);
    }
    if task_completed {
        return (
            "verified".into(),
            "task is marked completed in player save".into(),
        );
    }
    if let Some(c) = player_progress.get(&action_id) {
        if *c > 0 {
            return (
                "verified".into(),
                format!("action progress recorded in player save (count {c})"),
            );
        }
    }
    if a.server_target_type == 54 && a.server_param3 == "1" {
        return (
            "verified".into(),
            "type54 p3=1 referenced-task-finished wait is implemented (official capture proven)"
                .into(),
        );
    }
    if a.server_target_type == 17 && a.server_param2 != "2" {
        return (
            "verified".into(),
            "type17 mode0 clue ownership predicate is implemented".into(),
        );
    }
    if let Some(r) = report.get(&a.server_target_type) {
        return match r.as_str() {
            "implemented_auto_tested" | "not_applicable_client_driven" => (
                "verified".into(),
                format!(
                    "server_target_type {}: report status {}",
                    a.server_target_type, r
                ),
            ),
            "insufficient_evidence" => (
                "unsupported".into(),
                format!(
                    "server_target_type {}: quest compatibility report status insufficient_evidence",
                    a.server_target_type
                ),
            ),
            "partially_implemented" => (
                "unknown".into(),
                format!(
                    "server_target_type {}: partially_implemented in report; this mode is not statically verified",
                    a.server_target_type
                ),
            ),
            other => (
                "unknown".into(),
                format!(
                    "server_target_type {}: report status {}",
                    a.server_target_type, other
                ),
            ),
        };
    }
    if a.server_target_type == 0 {
        (
            "verified".into(),
            "client-driven action; server accepts progress (type 0)".into(),
        )
    } else {
        (
            "unknown".into(),
            format!(
                "server_target_type {} has no static classification (report unavailable)",
                a.server_target_type
            ),
        )
    }
}

fn step_actions(tables: Option<&TasksTables>, step_id: Option<&str>) -> Vec<(u64, ActionDef)> {
    let Some(t) = tables else { return Vec::new() };
    let Some(sid) = step_id else {
        return Vec::new();
    };
    let Some(step) = t.steps.get(sid) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for aid in &step.actions {
        if let Some(def) = t.actions.get(aid) {
            if let Ok(num) = aid.parse::<u64>() {
                out.push((num, def.clone()));
            }
        }
    }
    out
}

fn build_inspect(st: &Arc<AppState>, account: &str) -> ApiResult<Value> {
    let progress_opt = data::load_progress(&st.cfg.data_dir, account);
    let prog = data::load_prog(&st.cfg.data_dir, account);
    let account_exists = data::account_exists(&st.cfg.data_dir, account);
    build_inspect_state(st, account, progress_opt, prog, account_exists)
}

fn build_inspect_state(
    st: &Arc<AppState>,
    account: &str,
    progress_opt: Option<Value>,
    prog: Option<Value>,
    account_exists: bool,
) -> ApiResult<Value> {
    if !crate::util::is_safe_account(account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    if progress_opt.is_none() && prog.is_none() {
        return Err(ApiError::not_found(format!(
            "account '{account}' not found"
        )));
    }
    if !account_exists {
        return Err(ApiError::not_found(format!(
            "account '{account}' not found"
        )));
    }
    let progress = progress_opt
        .clone()
        .unwrap_or_else(|| prog.clone().unwrap_or(Value::Null));
    let tables = data::load_tasks(&st.cfg.data_dir);
    let meta = &st.metadata;
    let report = report_status_map(st);
    let mut blockers: Vec<String> = Vec::new();
    let registry_path = st
        .cfg
        .repo_root
        .join("docs")
        .join("EVIDENCE-BLOCKER-REGISTRY.md");
    if !registry_path.is_file() {
        blockers.push(
            "docs/EVIDENCE-BLOCKER-REGISTRY.md not found; using built-in static predicate set"
                .into(),
        );
    }

    let ptask = progress.get("task");
    let pointer_task_id = ptask
        .and_then(|t| t.get("task_id"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let pointer_step_idx = ptask
        .and_then(|t| t.get("step_idx"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let map_id = progress.get("map_id").and_then(|v| v.as_u64()).unwrap_or(0);

    let completed_set: HashSet<u64> = semantic::completed_set(progress_opt.as_ref(), prog.as_ref());
    let quest_state = semantic::resolve_player_quests(
        meta,
        tables.as_ref(),
        progress_opt.as_ref(),
        prog.as_ref(),
    );
    let pointer_completed = pointer_task_id != 0 && completed_set.contains(&pointer_task_id);
    let active_quest = |q: &&Value| {
        q.get("status").and_then(|s| s.as_str()) == Some("active")
            && q.get("task_id").and_then(|v| v.as_u64()).unwrap_or(0) != 0
    };
    // Priority: active tracked quests > active main progression > active side
    // quests > accepted/relevant progression > completed/historical pointer.
    let (mut task_id, mut step_idx, selection_category, selection_reason) = if let Some(q) =
        quest_state.tracked.iter().find(active_quest)
    {
        (
            q.get("task_id").and_then(|v| v.as_u64()).unwrap_or(0),
            q.get("step_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            "tracked_active",
            "a currently tracked active quest takes priority over the historical persisted task pointer",
        )
    } else if quest_state.main.get("status").and_then(|s| s.as_str()) == Some("active") {
        (
            pointer_task_id,
            pointer_step_idx,
            "active_main",
            "the persisted main quest pointer is active and no active tracked quest is present",
        )
    } else if let Some(q) = quest_state
        .active_side_tasks
        .iter()
        .find(|q| active_quest(q) && q.get("tracked").and_then(|x| x.as_bool()) != Some(true))
    {
        (
            q.get("task_id").and_then(|v| v.as_u64()).unwrap_or(0),
            q.get("step_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            "active_side",
            "an active side quest with recorded progress is prioritized over a completed pointer",
        )
    } else if let Some(q) = quest_state.accepted.iter().find(active_quest) {
        (
            q.get("task_id").and_then(|v| v.as_u64()).unwrap_or(0),
            q.get("step_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            "available_progression",
            "an accepted active quest is the highest-priority relevant progression",
        )
    } else if pointer_task_id != 0 {
        (
            pointer_task_id,
            pointer_step_idx,
            if pointer_completed {
                "completed_history"
            } else {
                "active_main"
            },
            if pointer_completed {
                "no active tracked, main, side or accepted quest exists; showing the last persisted pointer as historical context"
            } else {
                "persisted main quest pointer is the only recorded progression"
            },
        )
    } else {
        (
            0,
            0,
            "none",
            "no persisted task pointer or active quest is recorded",
        )
    };
    if task_id == 0 && pointer_task_id != 0 {
        task_id = pointer_task_id;
        step_idx = pointer_step_idx;
    }

    let mut player_progress: HashMap<u64, u32> = HashMap::new();
    let progress_source: Option<&Vec<Value>> = if selection_category == "tracked_active"
        || selection_category == "active_side"
        || selection_category == "available_progression"
    {
        prog.as_ref()
            .and_then(|p| p.get("side_tasks"))
            .and_then(|s| s.get(&task_id.to_string()))
            .and_then(|t| t.get("progress"))
            .and_then(|v| v.as_array())
    } else {
        ptask
            .and_then(|t| t.get("progress"))
            .and_then(|v| v.as_array())
    };
    if let Some(arr) = progress_source {
        for p in arr {
            if let Some(a) = p.as_array() {
                if let (Some(aid), Some(cnt)) = (
                    a.first().and_then(|v| v.as_u64()),
                    a.get(1).and_then(|v| v.as_u64()),
                ) {
                    player_progress.insert(aid, cnt as u32);
                }
            }
        }
    }
    let task_completed = task_id != 0 && completed_set.contains(&task_id);
    let task_status = if task_completed {
        "completed"
    } else {
        "active"
    };
    let _ = &mut step_idx;

    let task_def = tables
        .as_ref()
        .and_then(|t| t.tasks.get(&task_id.to_string()))
        .cloned();
    let total_steps = task_def.as_ref().map(|d| d.steps.len()).unwrap_or(0);
    let step_id = task_def
        .as_ref()
        .and_then(|d| d.steps.get(step_idx).cloned());
    if task_def.is_none() && task_id != 0 {
        blockers.push(format!(
            "task {} is not present in data/tasks.json",
            task_id
        ));
    }
    if total_steps > 0 && step_idx >= total_steps {
        blockers.push(format!(
            "player step_idx {} is outside task {} step list ({} steps)",
            step_idx, task_id, total_steps
        ));
    }
    let task_name: Option<String> = meta.quest_name(&task_id.to_string()).map(|s| s.to_string());
    let task_display_name = meta.quest_display(&task_id.to_string());
    let (step_objectives, step_unresolved_actions) = step_id
        .as_deref()
        .map(|sid| semantic::step_objective(meta, tables.as_ref(), sid))
        .unwrap_or_default();

    let acts = step_actions(tables.as_ref(), step_id.as_deref());
    let mut conditions = Vec::new();
    let mut action_rows = Vec::new();
    let mut current_action = Value::Null;

    if task_id == 0 || ptask.is_none() {
        conditions.push(json!({
            "kind": "player_task_state",
            "status": "missing_evidence",
            "detail": "no active task recorded in player progress file",
        }));
    }
    if let Some(sid) = &step_id {
        if acts.is_empty() {
            let step_missing_in_tables = tables.as_ref().and_then(|t| t.steps.get(sid)).is_none();
            conditions.push(json!({
                "kind": format!("step:{sid}"),
                "status": if step_missing_in_tables { "missing_evidence" } else { "verified" },
                "detail": if step_missing_in_tables {
                    format!("step {sid} is not present in data/tasks.json")
                } else {
                    "step has no server actions (client-only / auto step)".to_string()
                },
            }));
        }
    } else if total_steps > 0 || task_id != 0 {
        conditions.push(json!({
            "kind": "step_resolution",
            "status": "missing_evidence",
            "detail": format!("unable to resolve step index {step_idx} for task {task_id}"),
        }));
    }

    for (idx, (aid, def)) in acts.iter().enumerate() {
        let (status, detail) =
            classify_action(def, *aid, &player_progress, task_completed, &report);
        if status == "unsupported" || status == "unknown" {
            if status == "unsupported" && !blockers.contains(&detail) {
                blockers.push(detail.clone());
            }
        }
        let action_description = meta
            .actions
            .get(&aid.to_string())
            .and_then(|a| a.description.clone());
        action_rows.push(json!({
            "action_id": aid,
            "description": action_description,
            "resolved": action_description.is_some(),
            "target_type": def.target_type,
            "necessary": def.necessary,
            "status": status,
        }));
        conditions.push(json!({
            "kind": format!("action:{aid}"),
            "status": status,
            "detail": detail,
        }));
        if idx == 0 || (def.necessary && current_action.is_null()) {
            if current_action.is_null() || def.necessary {
                current_action = json!({
                    "action_id": aid,
                    "description": meta.actions.get(&aid.to_string()).and_then(|a| a.description.clone()),
                    "resolved": meta.actions.get(&aid.to_string()).and_then(|a| a.description.as_ref()).is_some(),
                    "target_type": def.target_type,
                    "server_target_type": def.server_target_type,
                    "params": {
                        "client_param1": def.client_param1,
                        "client_param2": def.client_param2,
                        "client_param3": def.client_param3,
                        "client_param4": def.client_param4,
                        "server_param1": def.server_param1,
                        "server_param2": def.server_param2,
                        "server_param3": def.server_param3,
                        "map_id": def.map_id,
                    },
                });
            }
        }
    }

    // Stale progress actions not in the current step are flagged as failed evidence.
    if !acts.is_empty() {
        let current_ids: HashSet<u64> = acts.iter().map(|(a, _)| *a).collect();
        for (aid, cnt) in &player_progress {
            if *cnt > 0 && !current_ids.contains(aid) {
                conditions.push(json!({
                    "kind": format!("action:{aid}"),
                    "status": "failed",
                    "detail": "player progress records an action that is not part of the current step",
                }));
            }
        }
    }

    let dependencies = task_def
        .as_ref()
        .map(|d| serde_json::to_value(&d.next).unwrap_or(json!([])))
        .unwrap_or(json!([]));
    let resolved_quest =
        semantic::resolve_quest(meta, tables.as_ref(), task_id, step_idx, task_status);
    let location = semantic::resolve_location(meta, map_id);
    let quest_meta = meta.quest(&task_id.to_string());

    Ok(json!({
        "account": account,
        "main_task": {
            "task_id": task_id,
            "name": task_name,
            "display_name": task_display_name,
            "resolved": task_name.is_some(),
            "category": quest_meta.and_then(|q| q.category.clone()),
            "category_id": quest_meta.and_then(|q| q.category_id),
            "kind": quest_meta.and_then(|q| q.kind.clone()),
            "description": quest_meta.and_then(|q| q.description.clone()),
            "subtitle": quest_meta.and_then(|q| q.subtitle.clone()),
            "area": quest_meta.and_then(|q| q.area.clone()),
            "set_name": quest_meta.and_then(|q| q.set_name.clone()),
            "set_title": quest_meta.and_then(|q| q.set_title.clone()),
            "hidden": quest_meta.map(|q| q.hidden).unwrap_or(false),
            "source": quest_meta.and_then(|q| q.source.clone()),
            "status": task_status,
            "is_active": !task_completed,
            "step_id": step_id,
            "step_idx": step_idx,
            "step_index": step_idx,
            "total_steps": total_steps,
            "objective": step_objectives.first(),
            "objectives": step_objectives,
            "unresolved_actions": step_unresolved_actions,
            "objective_resolved": step_objectives.first().is_some(),
        },
        "quest": resolved_quest,
        "primary_selection": {
            "category": selection_category,
            "reason": selection_reason,
            "task_id": task_id,
            "step_idx": step_idx,
            "priority_order": [
                "tracked_active",
                "active_main",
                "active_side",
                "available_progression",
                "completed_history"
            ],
        },
        "persisted_pointer": {
            "task_id": pointer_task_id,
            "step_idx": pointer_step_idx,
            "completed": pointer_completed,
        },
        "quests": {
            "main": quest_state.main,
            "tracked": quest_state.tracked,
            "accepted": quest_state.accepted,
            "active": quest_state.active_quests,
            "active_side_tasks": quest_state.active_side_tasks,
            "completed_count": quest_state.completed.len(),
            "primary_active": quest_state.primary_active,
        },
        "action": current_action,
        "conditions": conditions,
        "dependencies": dependencies,
        "map_id": map_id,
        "map_name": location.get("name"),
        "location": location,
        "temp_team": prog.as_ref().and_then(|p| p.get("temp_team")).cloned().unwrap_or(Value::Null),
        "blockers": blockers,
        "actions": action_rows,
        "metadata": {
            "loaded": meta.loaded,
            "schema": meta.schema,
            "coverage": meta.coverage,
        },
        "exported_at_ms": now_ms(),
    }))
}

async fn build_inspect_db(st: &Arc<AppState>, account: &str) -> ApiResult<Value> {
    let rt = st
        .db
        .as_ref()
        .ok_or_else(|| ApiError::unavailable("database mode required"))?;
    let Some((account_id, base)) = crate::db::find_account(rt.pool(), account).await? else {
        return Err(ApiError::not_found(format!(
            "account '{account}' not found"
        )));
    };
    let display = base
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or(account)
        .to_string();
    let gameplay = crate::db::load_account_gameplay(rt.pool(), account_id).await?;
    // In database mode the account exists in game.v_account_summary even when
    // no gameplay rows are present yet; pass an explicit null progress state so
    // the inspector builds a deterministic empty response instead of reading
    // local save files.
    let progress_opt = Some(gameplay.get("progress").cloned().unwrap_or(Value::Null));
    let prog = gameplay.get("prog").cloned().unwrap_or(Value::Null);
    let mut v = build_inspect_state(st, &display, progress_opt, Some(prog), true)?;
    if let Some(obj) = v.as_object_mut() {
        obj.insert("database_mode".into(), json!(true));
        obj.insert(
            "source".into(),
            json!("game.v_player_quest_states+game.v_player_quest_completions+game.v_player_progress"),
        );
    }
    Ok(v)
}

pub async fn inspect(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<InspectQuery>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let account = q
        .account
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ApiError::bad_request("account query parameter is required"))?;
    if st.db.is_some() {
        let v = build_inspect_db(&st, &account).await?;
        return Ok(Json(v));
    }
    let v = build_inspect(&st, &account)?;
    Ok(Json(v))
}

pub async fn export(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<InspectQuery>,
) -> ApiResult<Response> {
    let _ = auth;
    let account = q
        .account
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ApiError::bad_request("account query parameter is required"))?;
    let v = if st.db.is_some() {
        build_inspect_db(&st, &account).await?
    } else {
        build_inspect(&st, &account)?
    };
    let body = serde_json::to_string_pretty(&v).map_err(ApiError::from)?;
    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"quest-inspect-{account}.json\""),
        )
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    Ok(resp)
}

//! Quest inspector (read-only) over tasks.json, player state and the static
//! evidence-blocker predicate set.

use crate::auth::AuthUser;
use crate::data::{self, ActionDef, TasksTables};
use crate::error::{ApiError, ApiResult};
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
        34 => Some("type34/case34 predicate is evidence-blocked (case stage/advance evidence)".into()),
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
        return ("verified".into(), "task is marked completed in player save".into());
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
            "type54 p3=1 referenced-task-finished wait is implemented (official capture proven)".into(),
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
    let Some(sid) = step_id else { return Vec::new() };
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
    if !crate::util::is_safe_account(account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    let progress = data::load_progress(&st.cfg.data_dir, account)
        .or_else(|| data::load_prog(&st.cfg.data_dir, account))
        .ok_or_else(|| ApiError::not_found(format!("account '{account}' not found")))?;
    if !data::account_exists(&st.cfg.data_dir, account) {
        return Err(ApiError::not_found(format!("account '{account}' not found")));
    }
    let prog = data::load_prog(&st.cfg.data_dir, account);
    let tables = data::load_tasks(&st.cfg.data_dir);
    let report = report_status_map(st);
    let mut blockers: Vec<String> = Vec::new();
    let registry_path = st
        .cfg
        .repo_root
        .join("docs")
        .join("EVIDENCE-BLOCKER-REGISTRY.md");
    if !registry_path.is_file() {
        blockers.push("docs/EVIDENCE-BLOCKER-REGISTRY.md not found; using built-in static predicate set".into());
    }

    let ptask = progress.get("task");
    let task_id = ptask
        .and_then(|t| t.get("task_id"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let step_idx = ptask
        .and_then(|t| t.get("step_idx"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let map_id = progress.get("map_id").and_then(|v| v.as_u64()).unwrap_or(0);

    let mut player_progress: HashMap<u64, u32> = HashMap::new();
    if let Some(arr) = ptask.and_then(|t| t.get("progress")).and_then(|v| v.as_array()) {
        for p in arr {
            if let Some(a) = p.as_array() {
                if let (Some(aid), Some(cnt)) = (a.first().and_then(|v| v.as_u64()), a.get(1).and_then(|v| v.as_u64())) {
                    player_progress.insert(aid, cnt as u32);
                }
            }
        }
    }
    let completed_set: HashSet<u64> = prog
        .as_ref()
        .and_then(|p| p.get("completed_tasks"))
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
        .unwrap_or_default();
    let finished_in_task = ptask
        .and_then(|t| t.get("finished"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_array().and_then(|p| p.first()).and_then(|v| v.as_u64()))
                .collect::<HashSet<u64>>()
        })
        .unwrap_or_default();
    let task_completed = (task_id != 0 && completed_set.contains(&task_id))
        || (task_id != 0 && finished_in_task.contains(&task_id));

    let task_def = tables
        .as_ref()
        .and_then(|t| t.tasks.get(&task_id.to_string()))
        .cloned();
    let total_steps = task_def.as_ref().map(|d| d.steps.len()).unwrap_or(0);
    let step_id = task_def
        .as_ref()
        .and_then(|d| d.steps.get(step_idx).cloned());
    if task_def.is_none() && task_id != 0 {
        blockers.push(format!("task {} is not present in data/tasks.json", task_id));
    }
    if total_steps > 0 && step_idx >= total_steps {
        blockers.push(format!(
            "player step_idx {} is outside task {} step list ({} steps)",
            step_idx, task_id, total_steps
        ));
    }
    let task_name: Option<String> = None; // authored task names are not present in local data tables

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
            let step_missing_in_tables = tables
                .as_ref()
                .and_then(|t| t.steps.get(sid))
                .is_none();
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
        action_rows.push(json!({
            "action_id": aid,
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

    Ok(json!({
        "account": account,
        "main_task": {
            "task_id": task_id,
            "name": task_name,
            "step_id": step_id,
            "step_idx": step_idx,
            "step_index": step_idx,
            "total_steps": total_steps,
        },
        "action": current_action,
        "conditions": conditions,
        "dependencies": dependencies,
        "map_id": map_id,
        "temp_team": prog.as_ref().and_then(|p| p.get("temp_team")).cloned().unwrap_or(Value::Null),
        "blockers": blockers,
        "actions": action_rows,
        "exported_at_ms": now_ms(),
    }))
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
    let v = build_inspect(&st, &account)?;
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

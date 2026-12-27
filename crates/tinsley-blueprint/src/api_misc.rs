//! Capabilities, overview, builds and audit endpoints.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::sha256::sha256_file;
use crate::util::{modified_ms, now_ms, read_json, redact};
use crate::AppState;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::sync::Arc;

pub fn capabilities_value() -> Value {
    let features = vec![
        json!({"id":"overview","label":"Overview command center","status":"implemented","note":"Real service/process/dataset status; unavailable metrics are reported as null."}),
        json!({"id":"players","label":"Players list and detail","status":"implemented","note":"Read from real save files in the data directory."}),
        json!({"id":"catalog","label":"Game catalog","status":"implemented","note":"Merged from progression.json/items.json plus optional catalog_enrichment.json and local assets."}),
        json!({"id":"sparrow_post_mail","label":"Sparrow Post mail","status":"implemented","note":"Writes the shared admin mail file read by the game server (mail ids from 1000)."}),
        json!({"id":"reward_policy","label":"Reward policy engine","status":"implemented","note":"Deterministic preview, protected items, versioned immutable history."}),
        json!({"id":"economy_profiles","label":"Economy profiles","status":"partial","note":"Profiles are stored and activated in Blueprint state, but v1 has no server-side field application; unsupported_fields lists every stored field honestly."}),
        json!({"id":"quest_inspector","label":"Quest inspector","status":"partial","note":"Read-only diagnostics over tasks.json and saves with static evidence-blocked predicates; authored task names are not present in local tables."}),
        json!({"id":"monitoring","label":"Clockwork monitoring","status":"implemented","note":"Bounded log tails with secret redaction; CPU/RAM from the running tinsley-server process when available."}),
        json!({"id":"archive_checkpoints","label":"Archive checkpoints","status":"implemented","note":"List/inspect/verify/create/clone/restore; restore/clone require gateways stopped and refuse protected names."}),
        json!({"id":"developer_mode","label":"Developer Mode offline edits","status":"implemented","note":"Owner/admin + password re-entry + confirm token + automatic pre-edit checkpoint; gateway must be stopped."}),
        json!({"id":"foundry","label":"Foundry diagnostics","status":"implemented","note":"Dataset hashes, blocker registry rows, recordings, compat report and redacted diagnostic bundle."}),
        json!({"id":"service_control","label":"Service control","status":"implemented","note":"Start/stop/restart for game_gateway and recorder_gateway with PID ownership verification; Developer Mode required."}),
        json!({"id":"audit_log","label":"Persistent audit history","status":"implemented","note":"Append-only audit.jsonl with secret redaction."}),
        json!({"id":"builds","label":"Build information","status":"partial","note":"Read-only binary hashes; deployment/rollback actions are unavailable (P2)."}),
        json!({"id":"account_creation","label":"Account creation","status":"unavailable","note":"No gateway integration exists for creating game accounts; Blueprint does not fake it."}),
        json!({"id":"password_reset","label":"Player password reset","status":"unavailable","note":"No gateway integration exists for account credential reset."}),
        json!({"id":"kick_player","label":"Kick player","status":"unavailable","note":"Gateway exposes no kick operation to Blueprint."}),
        json!({"id":"ban_player","label":"Ban player","status":"unavailable","note":"Gateway exposes no ban operation to Blueprint."}),
        json!({"id":"unban_player","label":"Unban player","status":"unavailable","note":"Gateway exposes no unban operation to Blueprint."}),
        json!({"id":"economy_scheduling","label":"Economy scheduling","status":"unavailable","note":"Planned for P2/P3; not implemented."}),
        json!({"id":"deployment_rollback","label":"Build deployment/rollback","status":"unavailable","note":"Planned for P2; Blueprint only reports available binaries."}),
    ];
    json!({"features": features})
}

pub async fn capabilities(
    State(_st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    Ok(Json(capabilities_value()))
}

fn dataset_summary(cfg: &crate::config::Config) -> Value {
    let mut files = 0usize;
    for name in crate::api_foundry::DATASET_FILES {
        if cfg.data_dir.join(name).is_file() {
            files += 1;
        }
    }
    let task_count = read_json::<Value>(&cfg.data_dir.join("tasks.json"))
        .and_then(|v| v.get("tasks").and_then(|t| t.as_object()).map(|m| m.len()))
        .unwrap_or(0);
    json!({
        "files": files,
        "task_count": task_count,
        "source": cfg.data_dir.display().to_string(),
    })
}

fn mitm_stats(cfg: &crate::config::Config) -> (usize, Option<String>) {
    let mut count = 0usize;
    let mut newest: Option<(i64, String)> = None;
    if let Ok(rd) = fs::read_dir(cfg.data_dir.join("logs")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("mitm-") && name.ends_with(".log") {
                count += 1;
                let mt = modified_ms(&e.path()).unwrap_or(0);
                if newest.as_ref().map(|(m, _)| mt > *m).unwrap_or(true) {
                    newest = Some((mt, name));
                }
            }
        }
    }
    (count, newest.map(|(_, n)| n))
}

pub async fn overview_value(st: &Arc<AppState>) -> ApiResult<Value> {
    let now = now_ms();
    let services = crate::services::collect_services(&st.cfg).await;
    let sys = crate::services::system_metrics(st.cfg.probe_system).await;
    let gateway_up = crate::services::tcp_open(st.cfg.game_gate_port).await;
    let (online_players, online_source) = if !gateway_up {
        (
            None,
            format!(
                "online players unavailable: game gateway is not listening on port {}",
                st.cfg.game_gate_port
            ),
        )
    } else {
        match crate::data::load_sessions(&st.cfg) {
            Ok(Some(file)) => {
                let count = crate::data::fresh_session_count(&file, now);
                let age = (now - file.updated_at_ms).max(0);
                (
                    Some(count),
                    format!(
                        "sessions.json fresh ({} ms old, gateway_pid={}); {} fresh session(s)",
                        age,
                        file.gateway_pid
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "null".into()),
                        count
                    ),
                )
            }
            Ok(None) => (
                None,
                format!(
                    "online players unavailable: {} not found (written by server session registry)",
                    st.cfg.bp_dir.join("sessions.json").display()
                ),
            ),
            Err(e) => (None, format!("online players unavailable: {e}")),
        }
    };
    let accounts = crate::data::discover_accounts(&st.cfg.data_dir);
    let last_backup = st
        .store
        .last_backup()
        .map(|(name, ts)| json!({"name": name, "created_at_ms": ts}));
    let (capture_files, latest_capture) = mitm_stats(&st.cfg);
    let recorder_healthy = services
        .iter()
        .filter(|s| s.id.starts_with("recorder"))
        .any(|s| s.healthy);
    let maintenance: Value = read_json(&st.store.bp_path("maintenance.json"))
        .unwrap_or_else(|| json!({"enabled": false, "message": ""}));
    let maintenance_enabled = maintenance
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let maintenance_message = maintenance
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut audit = st.store.read_audit();
    audit.reverse();
    let recent_audit: Vec<Value> = audit.iter().take(10).map(|e| json!(e)).collect();
    let recent_activity: Vec<Value> = audit
        .iter()
        .take(10)
        .map(|e| {
            json!({
                "ts_ms": e.ts_ms,
                "kind": e.action,
                "message": format!("{} {} {} ({})", e.actor, e.action, e.target, e.result),
            })
        })
        .collect();

    let blueprint_seconds = ((now - st.started_ms) as f64 / 1000.0).max(0.0);
    let cpu_available = sys.cpu_percent.is_some() || sys.memory_mb.is_some();
    Ok(json!({
        "server_time_ms": now,
        "build": {
            "commit": st.build.commit,
            "branch": st.build.branch,
            "client_version": st.build.client_version,
            "dataset_version": st.build.dataset_version,
            "binary_sha256": st.build.binary_sha256,
            "verified_tag": st.build.verified_tag,
        },
        "services": services,
        "online_players": online_players,
        "online_source": online_source,
        "registered_accounts": accounts.len(),
        "uptime": {
            "blueprint_seconds": blueprint_seconds,
            "gateway_seconds": sys.process_uptime_s,
        },
        "cpu_percent": sys.cpu_percent,
        "memory_mb": sys.memory_mb,
        "dataset": dataset_summary(&st.cfg),
        "last_backup": last_backup,
        "recorder": {
            "healthy": recorder_healthy,
            "capture_files": capture_files,
            "latest_capture": latest_capture,
        },
        "maintenance": {"enabled": maintenance_enabled, "message": maintenance_message},
        "recent_audit": recent_audit,
        "recent_activity": recent_activity,
        "availability": {
            "online_players": online_players.is_some(),
            "cpu_memory": cpu_available,
            "last_backup": st.store.last_backup().is_some(),
        },
    }))
}

pub async fn overview(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    Ok(Json(overview_value(&st).await?))
}

fn scan_binaries(cfg: &crate::config::Config) -> Vec<Value> {
    let mut out = Vec::new();
    let dirs = [
        cfg.repo_root.join("target").join("release"),
        cfg.repo_root.join("target").join("verified-pre-blueprint"),
    ];
    for dir in dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("exe")) != Some(true) {
                continue;
            }
            if !p.is_file() {
                continue;
            }
            let rel = p
                .strip_prefix(&cfg.repo_root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let meta = fs::metadata(&p).ok();
            out.push(json!({
                "path": rel,
                "sha256": sha256_file(&p).ok(),
                "modified_ms": modified_ms(&p).unwrap_or(0),
                "size_bytes": meta.map(|m| m.len()).unwrap_or(0),
            }));
        }
    }
    out
}

pub async fn builds(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let baseline = crate::services::load_verified_baseline(&st.cfg.repo_root);
    let verified_baseline_binary_sha256 = baseline
        .as_ref()
        .map(|(_, sha)| sha.clone())
        .or_else(|| {
            let dir = st.cfg.repo_root.join("target").join("verified-pre-blueprint");
            fs::read_dir(dir).ok().and_then(|rd| {
                rd.flatten().find_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with("tinsley-server") && n.ends_with(".exe") {
                        sha256_file(&e.path()).ok()
                    } else {
                        None
                    }
                })
            })
        });
    Ok(Json(json!({
        "current_binary_sha256": st.build.binary_sha256,
        "verified_baseline_binary_sha256": verified_baseline_binary_sha256,
        "verified_tag": st.build.verified_tag,
        "available_binaries": scan_binaries(&st.cfg),
        "deployment_supported": false,
        "note": "Build deployment/rollback is P2 and unavailable; Blueprint only reports local binaries read-only.",
    })))
}

#[derive(Deserialize, Default)]
pub struct AuditQuery {
    pub limit: Option<usize>,
    pub actor: Option<String>,
    pub action: Option<String>,
    pub q: Option<String>,
}

pub async fn audit(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let actor = q.actor.unwrap_or_default().trim().to_ascii_lowercase();
    let action = q.action.unwrap_or_default().trim().to_ascii_lowercase();
    let needle = q.q.unwrap_or_default().trim().to_ascii_lowercase();
    let limit = q.limit.unwrap_or(100).clamp(1, 1000);
    let mut entries = st.store.read_audit();
    entries.reverse();
    let mut out = Vec::new();
    for e in entries {
        if !actor.is_empty() && e.actor.to_ascii_lowercase() != actor {
            continue;
        }
        if !action.is_empty() && !e.action.to_ascii_lowercase().contains(&action) {
            continue;
        }
        if !needle.is_empty() {
            let hay = format!(
                "{} {} {} {} {}",
                e.actor, e.action, e.target, e.result, e.detail
            )
            .to_ascii_lowercase();
            if !hay.contains(&needle) {
                continue;
            }
        }
        let mut v = json!(e);
        if let Some(obj) = v.as_object_mut() {
            if let Some(d) = obj.get("detail").and_then(|x| x.as_str()) {
                obj.insert("detail".into(), json!(redact(d)));
            }
        }
        out.push(v);
        if out.len() >= limit {
            break;
        }
    }
    Ok(Json(json!({"entries": out})))
}

pub fn _unused() -> ApiError {
    ApiError::bad_request("")
}

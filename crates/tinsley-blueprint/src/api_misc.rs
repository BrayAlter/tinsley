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
    capabilities_value_for_mode(false, false)
}

pub fn capabilities_value_for_mode(db_mode: bool, account_api_configured: bool) -> Value {
    let mut features = vec![
        json!({"id":"overview","label":"Overview command center","status":"implemented","note":"Real service/process/dataset status; unavailable metrics are reported as null."}),
        json!({"id":"players","label":"Players list and detail","status": if db_mode { "implemented" } else { "implemented" }, "note": if db_mode { "Database mode: identity/status from game.v_account_summary, sessions from ops.v_online_sessions, mail/welcome summaries from readable views and admin.mail_*, and gameplay/roster/inventory/characters/quests from read-only views granted by migration 0006. Developer Mode edits fail closed; local save JSON is never read." } else { "Read from real save files in the data directory." }}),
        json!({"id":"catalog","label":"Game catalog","status":"implemented","note":"Merged from progression.json/items.json plus optional catalog_enrichment.json and local assets."}),
        json!({"id":"sparrow_post_mail","label":"Sparrow Post mail","status": if db_mode { "partial" } else { "implemented" }, "note": if db_mode { "Database mode: options/preview/send/list use admin.mail_batches/mail_messages/mail_recipients and readable account/mail views; duplicate-character ownership validation uses game.v_player_roster (migration 0006); local mail.json is never read or written; server mailbox picks up rows at login/session and claim projections remain server-owned." } else { "Writes the shared admin mail file read by the game server (mail ids from 1000)." }}),
        json!({"id":"reward_policy","label":"Reward policy engine","status":"implemented","note": if db_mode { "Database mode: immutable versions in admin.reward_policy_versions with admin.reward_policy_active pointer." } else { "Deterministic preview, protected items, versioned immutable history." }}),
        json!({"id":"economy_profiles","label":"Economy profiles","status":"partial","note": if db_mode { "Database mode: profiles in admin.economy_profiles with admin.economy_active pointer; v1 has no server-side field application and unsupported_fields lists stored fields honestly." } else { "Profiles are stored and activated in Blueprint state, but v1 has no server-side field application; unsupported_fields lists every stored field honestly." }}),
        json!({"id":"quest_inspector","label":"Quest inspector","status": if db_mode { "implemented" } else { "partial" }, "note": if db_mode { "Database mode: read-only diagnostics use authored task predicates plus player quest state from game.v_player_quest_states/game.v_player_quest_completions/quest_accepted views granted by migration 0006; tracked_tasks helper doc is not exposed and local save files are never read." } else { "Read-only diagnostics over tasks.json and saves with static evidence-blocked predicates, resolved quest/objective names and locations from local authored tables where available." }}),
        json!({"id":"monitoring","label":"Clockwork monitoring","status":"implemented","note":"Bounded log tails with secret redaction; native Win32 process/host telemetry without PowerShell or netstat subprocesses."}),
        json!({"id":"archive_checkpoints","label":"Archive checkpoints","status": if db_mode { "partial" } else { "implemented" }, "note": if db_mode { "Database mode: local file checkpoint create/clone/restore fail closed (DB_MODE_UNAVAILABLE); read-only list/inspect/verify of legacy local checkpoints remain. Snapshot metadata inventory is readable through game.v_account_snapshots (payload excluded); snapshot create/restore remain server-owned." } else { "List/inspect/verify/create/clone/restore; restore/clone require gateways stopped and refuse protected names." }}),
        json!({"id":"welcome_mail","label":"Welcome Mail configuration","status": if db_mode { "implemented" } else { "implemented" }, "note": if db_mode { "Database mode: template draft (process-local) + immutable revisions admin.welcome_template_revisions + admin.welcome_active; test mail writes admin.mail_* tables; server owns automatic delivery/claim." } else { "File-backed template/ledger/test history under the canonical Blueprint shared directory." }}),
        json!({"id":"developer_mode","label":"Developer Mode offline edits","status":"implemented","note":"Owner/admin + password re-entry + confirm token + automatic pre-edit checkpoint; gateway must be stopped."}),
        json!({"id":"foundry","label":"Foundry diagnostics","status":"implemented","note":"Dataset hashes, blocker registry rows, recordings, compat report and redacted diagnostic bundle."}),
        json!({"id":"service_control","label":"Service control","status":"implemented","note":"Start/stop/restart for game_gateway and recorder_gateway with exact configured-binary and tracked-child ownership verification; Developer Mode required."}),
        json!({"id":"audit_log","label":"Persistent audit history","status":"implemented","note": if db_mode { "Database mode: merged read of admin.audit_log (durable database trail) and local blueprint audit.jsonl with secret redaction; admin audit log remains append-only." } else { "Append-only audit.jsonl with secret redaction." }}),
        json!({"id":"builds","label":"Build information","status":"partial","note":"Read-only binary hashes; deployment/rollback actions are unavailable (P2)."}),
        json!({"id":"semantic_metadata","label":"Semantic metadata resolution","status":"implemented","note":"Centralized read-only resolution of quest names/objectives, currency names/icons, map locations and gameplay terminology from local authored tables and c_en localization; unresolved values keep technical-ID fallbacks."}),
        json!({"id":"account_creation","label":"Account creation","status":"unavailable","note":"No gateway integration exists for creating game accounts; Blueprint does not fake it."}),
        json!({"id":"password_reset","label":"Player password reset","status": if db_mode && account_api_configured { "implemented" } else { "unavailable" }, "note": if db_mode && account_api_configured { "Database mode: credential-reset enrollment ticket via the loopback server account API (scoped service token)." } else if db_mode { "Database mode requires TINSLEY_SERVER_ACCOUNT_API_URL and TINSLEY_SERVER_SERVICE_TOKEN for credential reset." } else { "No gateway integration exists for account credential reset." }}),
        json!({"id":"kick_player","label":"Kick player","status": if db_mode && account_api_configured { "implemented" } else { "unavailable" }, "note": if db_mode && account_api_configured { "Database mode: active session revoke via the loopback server account API." } else if db_mode { "Database mode requires TINSLEY_SERVER_ACCOUNT_API_URL and TINSLEY_SERVER_SERVICE_TOKEN for session revoke." } else { "Gateway exposes no kick operation to Blueprint." }}),
        json!({"id":"ban_player","label":"Ban player","status":"unavailable","note":"Status moderation is exposed as account status changes (suspend/disable/delete) in database mode; the legacy file-mode ban capability remains unavailable."}),
        json!({"id":"unban_player","label":"Unban player","status":"unavailable","note":"Database mode exposes restore via account status; the legacy file-mode unban capability remains unavailable."}),
        json!({"id":"account_status_management","label":"Account status management (database mode)","status": if db_mode && account_api_configured { "implemented" } else { "unavailable" }, "note": if db_mode && account_api_configured { "Owner/admin can suspend/restore/disable/delete accounts through the server account API with confirm echo; Blueprint never writes game tables." } else if db_mode { "Database mode account API URL/token not configured; status mutations fail closed (503 DB_MODE_UNAVAILABLE)." } else { "Only available in explicit database mode." }}),
        json!({"id":"economy_scheduling","label":"Economy scheduling","status":"unavailable","note":"Planned for P2/P3; not implemented."}),
        json!({"id":"deployment_rollback","label":"Build deployment/rollback","status":"unavailable","note":"Planned for P2; Blueprint only reports available binaries."}),
    ];
    if db_mode {
        features.push(json!({"id":"database_mode","label":"Blueprint database mode","status":"implemented","note":"Explicit TINSLEY_BLUEPRINT_DB_MODE=1 gate; connects as tinsley_blueprint; read views + admin config tables; account mutations via loopback server account API; unsupported file mutations fail closed."}));
        features.push(json!({"id":"database_health","label":"Database health and privilege posture","status":"implemented","note":"GET /api/database/health reports connectivity, schema version, least-privilege role, relation privileges, pool state and documented missing grants without exposing URLs or tokens."}));
        features.push(json!({"id":"gameplay_read_models","label":"Gameplay progression read models (database mode)","status":"implemented","note":"Least-privilege security_invoker views granted to tinsley_blueprint by migration 0006 (progress, characters, roster, inventory, wallets, unique items, quest states/completions/accepted, team state/members). Blueprint reads only; all gameplay mutations remain server-owned and Developer Mode edits fail closed."}));
        features.push(json!({"id":"account_snapshots","label":"Account snapshots and recovery (database mode)","status":"partial","note":"Snapshot metadata inventory is readable through game.v_account_snapshots (payload excluded, migration 0006); create/clone/restore remain server-owned and fail closed in Blueprint. Full recovery requires a scoped server/store snapshot command API."}));
    }
    json!({ "features": features })
}

pub async fn capabilities(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let db_mode = st.db.is_some();
    let account_api_configured = st
        .db
        .as_ref()
        .map(|d| d.account_api_configured())
        .unwrap_or(false);
    Ok(Json(capabilities_value_for_mode(
        db_mode,
        account_api_configured,
    )))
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
        "source": "data",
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
    let (services, sys) = tokio::join!(
        crate::services::collect_services(&st.cfg),
        crate::services::system_metrics(st.cfg.probe_system, st.cfg.game_gate_port)
    );
    let db_stats = match &st.db {
        Some(rt) => Some(crate::db::overview_stats(rt.pool()).await?),
        None => None,
    };
    let gateway_up = services.iter().any(|s| s.id == "game_gateway" && s.healthy);
    let (online_players, online_source) = if let Some((_, _, online)) = &db_stats {
        (
            Some(*online as usize),
            format!(
                "ops.v_online_sessions (database mode; {} active session account(s))",
                online
            ),
        )
    } else if !gateway_up {
        (
            None,
            format!(
                "game gateway is not listening on port {}",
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
                format!("session registry not written yet by the game gateway"),
            ),
            Err(e) => (None, format!("session registry unreadable: {e}")),
        }
    };
    let mut class_counts = serde_json::Map::new();
    for key in ["player", "tester", "synthetic", "unknown"] {
        class_counts.insert(key.to_string(), json!(0));
    }
    let registered_accounts: usize = if let Some((total, names, _)) = &db_stats {
        for name in names {
            let (class, _) = crate::api_players::classify_account(name);
            let cur = class_counts
                .get(class)
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            class_counts.insert(class.to_string(), json!(cur + 1));
        }
        *total as usize
    } else {
        let accounts = crate::data::discover_accounts(&st.cfg.data_dir);
        for info in &accounts {
            let (class, _) = crate::api_players::classify_account(&info.account);
            let cur = class_counts
                .get(class)
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            class_counts.insert(class.to_string(), json!(cur + 1));
        }
        accounts.len()
    };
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
    let telemetry_sampled_at_ms = sys.sampled_at_ms;
    let game_unavailable = sys.game_process.is_none();
    Ok(json!({
        "environment": st.cfg.environment.to_json(),
        "server_time_ms": now,
        "build": {
            "commit": st.build.commit,
            "commit_short": st.build.commit_short,
            "commit_source": st.build.commit_source,
            "branch": st.build.branch,
            "repo_head": st.build.repo_head,
            "working_tree_dirty": st.build.working_tree_dirty,
            "build_time_ms": st.build.build_time_ms,
            "client_version": st.build.client_version,
            "dataset_version": st.build.dataset_version,
            "binary_sha256": st.build.binary_sha256,
            "verified_tag": st.build.verified_tag,
        },
        "services": services,
        "online_players": online_players,
        "online_source": online_source,
        "registered_accounts": registered_accounts,
        "account_class_counts": Value::Object(class_counts),
        "account_class_confidence": "heuristic",
        "account_class_authoritative": false,
        "database_mode": st.db.is_some(),
        "database": if st.db.is_some() {
            json!({
                "mode": "database",
                "accounts_view": "game.v_account_summary",
                "online_view": "ops.v_online_sessions",
                "note": "Registered accounts and online sessions are read from PostgreSQL; local save files are not read in database mode."
            })
        } else {
            Value::Null
        },
        "uptime": {
            "blueprint_seconds": blueprint_seconds,
            "gateway_seconds": sys.process_uptime_s,
        },
        "cpu_percent": sys.cpu_percent,
        "memory_mb": sys.memory_mb,
        "metrics_sampled_at_ms": telemetry_sampled_at_ms,
        "telemetry": {
            "sampled_at_ms": telemetry_sampled_at_ms,
            "game_server_process": sys.game_process,
            "blueprint_process": sys.blueprint_process,
            "host": {
                "cpu_percent": sys.host_cpu_percent,
                "memory_used_mb": sys.host_memory_used_mb,
                "memory_total_mb": sys.host_memory_total_mb,
                "memory_percent": sys.host_memory_percent,
            },
            "definitions": {
                "game_server_process": "tinsley-server.exe process metrics (cpu_percent/memory_mb at top level)",
                "blueprint_process": "Blueprint backend process metrics",
                "host": "host-wide CPU and physical memory",
                "gateway_probe": "loopback TCP connect probe, not player network latency"
            },
            "unavailable": {
                "game_server_process": game_unavailable,
                "blueprint_process": sys.blueprint_process.is_none(),
                "host_cpu": sys.host_cpu_percent.is_none(),
            },
        },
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
            "blueprint_metrics": sys.blueprint_process.is_some(),
            "host_metrics": sys.host_memory_used_mb.is_some(),
            "game_server_metrics": sys.game_process.is_some(),
            "last_backup": st.store.last_backup().is_some(),
        },
    }))
}

pub async fn overview(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    Ok(Json(overview_value(&st).await?))
}

pub async fn metadata_summary(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let meta = &st.metadata;
    let catalog = crate::catalog::load_catalog(&st.cfg);
    let currencies = crate::semantic::resolve_currency_catalog(meta, &catalog);
    Ok(Json(json!({
        "loaded": meta.loaded,
        "loaded_from": meta.loaded_from,
        "schema": meta.schema,
        "generated_by": meta.generated_by,
        "sources": meta.sources,
        "localization": meta.localization,
        "coverage": meta.coverage,
        "terminology": meta.terminology,
        "categories": meta.categories,
        "currencies": currencies,
        "quests_count": meta.quests.len(),
        "maps_count": meta.maps.len(),
    })))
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
            if p.extension()
                .and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case("exe"))
                != Some(true)
            {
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

pub async fn builds(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    let baseline = crate::services::load_verified_baseline(&st.cfg.repo_root);
    let verified_baseline_binary_sha256 =
        baseline.as_ref().map(|(_, sha)| sha.clone()).or_else(|| {
            let dir = st
                .cfg
                .repo_root
                .join("target")
                .join("verified-pre-blueprint");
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
    let mut local_entries = Vec::new();
    let mut local = st.store.read_audit();
    local.reverse();
    for e in local {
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
        local_entries.push(v);
        if local_entries.len() >= limit {
            break;
        }
    }
    if let Some(rt) = &st.db {
        let mut db_entries = crate::db::query_admin_audit(
            rt.pool(),
            &actor,
            &action,
            &needle,
            limit as i64,
        )
        .await?;
        for entry in db_entries.iter_mut() {
            if let Some(detail) = entry.get_mut("detail") {
                redact_value(detail);
            }
        }
        for v in local_entries.iter_mut() {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("source".into(), json!("blueprint_local_audit"));
            }
        }
        // Merge durable admin.audit_log entries with local Blueprint audit
        // entries, dropping near-duplicate mirror rows written to both stores.
        let mut merged: Vec<Value> = Vec::with_capacity(db_entries.len() + local_entries.len());
        for d in db_entries.iter() {
            let d_actor = d.get("actor").and_then(|v| v.as_str()).unwrap_or("");
            let d_action = d.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let d_target = d.get("target").and_then(|v| v.as_str()).unwrap_or("");
            let d_ts = d.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            merged.push(d.clone());
            // remove mirrored local entries within 3 seconds
            local_entries.retain(|l| {
                let l_actor = l.get("actor").and_then(|v| v.as_str()).unwrap_or("");
                let l_action = l.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let l_target = l.get("target").and_then(|v| v.as_str()).unwrap_or("");
                let l_ts = l.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
                !(l_actor.eq_ignore_ascii_case(d_actor)
                    && l_action == d_action
                    && l_target == d_target
                    && (l_ts - d_ts).abs() <= 3000)
            });
        }
        merged.extend(local_entries);
        merged.sort_by(|a, b| {
            let at = a.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            let bt = b.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            bt.cmp(&at)
        });
        merged.truncate(limit);
        return Ok(Json(json!({
            "entries": merged,
            "database_mode": true,
            "sources": ["admin.audit_log", "blueprint_local_audit"],
        })));
    }
    Ok(Json(json!({"entries": local_entries})))
}

fn redact_value(v: &mut Value) {
    match v {
        Value::String(s) => {
            *s = redact(s);
        }
        Value::Array(arr) => {
            for item in arr {
                redact_value(item);
            }
        }
        Value::Object(map) => {
            for (_, item) in map.iter_mut() {
                redact_value(item);
            }
        }
        _ => {}
    }
}

pub fn _unused() -> ApiError {
    ApiError::bad_request("")
}

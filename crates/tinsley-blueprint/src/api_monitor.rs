//! Clockwork monitoring: bounded log tails with secret redaction, process
//! metrics and diagnostic export.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, redact};
use crate::AppState;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_TAIL_BYTES: u64 = 2 * 1024 * 1024;

pub fn read_log_tail(path: &Path, max_bytes: u64) -> (Vec<String>, bool, u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (Vec::new(), false, 0);
    };
    let size = meta.len();
    let start = size.saturating_sub(max_bytes);
    let Ok(mut f) = File::open(path) else {
        return (Vec::new(), false, size);
    };
    if start > 0 {
        let _ = f.seek(SeekFrom::Start(start));
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if start > 0 && !lines.is_empty() {
        // first line may be partial
        lines.remove(0);
    }
    (lines, start > 0, size)
}

pub fn gateway_log_path(data_dir: &Path) -> Option<PathBuf> {
    let logs_dir = data_dir.join("logs");
    let rd = std::fs::read_dir(&logs_dir).ok()?;
    let mut best: Option<(i64, PathBuf)> = None;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("mitm-") && name.ends_with(".log") {
            let mt = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            if best.as_ref().map(|(b, _)| mt > *b).unwrap_or(true) {
                best = Some((mt, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

pub fn log_path_for(st: &AppState, service: &str) -> Option<PathBuf> {
    match service {
        "server" => Some(st.cfg.repo_root.join("recon").join("server_ps.log")),
        "recorder" => Some(st.cfg.data_dir.join("recorder.log")),
        "gateway" => gateway_log_path(&st.cfg.data_dir),
        _ => None,
    }
}

fn detect_severity(line: &str) -> &'static str {
    let upper = line.to_ascii_uppercase();
    if upper.contains(" ERROR ") || upper.starts_with("ERROR") || upper.contains("]ERROR") {
        "error"
    } else if upper.contains(" WARN ") || upper.starts_with("WARN") || upper.contains("WARNING") {
        "warn"
    } else if upper.contains(" DEBUG ") || upper.starts_with("DEBUG") {
        "debug"
    } else if upper.contains(" TRACE ") || upper.starts_with("TRACE") {
        "trace"
    } else {
        "info"
    }
}

fn detect_ts(line: &str) -> Option<String> {
    let first = line.split_whitespace().next()?;
    if first.len() >= 10
        && first.as_bytes().get(4) == Some(&b'-')
        && first.as_bytes().get(7) == Some(&b'-')
    {
        Some(first.to_string())
    } else {
        None
    }
}

pub fn blueprint_log_entries(st: &AppState) -> Vec<(i64, String, String)> {
    let logs = st.bp_logs.lock().unwrap_or_else(|e| e.into_inner());
    logs.iter()
        .map(|e| {
            let sev = if e.status >= 500 {
                "error"
            } else if e.status >= 400 {
                "warn"
            } else {
                "info"
            };
            let line = format!(
                "{} {} {} {} {}ms",
                e.ts_ms, e.method, e.path, e.status, e.elapsed_ms
            );
            (e.ts_ms, sev.to_string(), line)
        })
        .collect()
}

pub async fn status(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let services = crate::services::collect_services(&st.cfg).await;
    let sys = crate::services::system_metrics(st.cfg.probe_system).await;
    let size_of = |p: Option<PathBuf>| -> u64 {
        p.and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0)
    };
    let logs = json!({
        "server": size_of(log_path_for(&st, "server")),
        "recorder": size_of(log_path_for(&st, "recorder")),
        "gateway": size_of(log_path_for(&st, "gateway")),
    });
    Ok(Json(json!({
        "services": services,
        "system": {
            "cpu_percent": sys.cpu_percent,
            "memory_mb": sys.memory_mb,
            "process_uptime_s": sys.process_uptime_s,
        },
        "logs": logs,
        "updated_at_ms": now_ms(),
    })))
}

#[derive(Deserialize, Default)]
pub struct LogsQuery {
    pub service: Option<String>,
    pub severity: Option<String>,
    pub q: Option<String>,
    pub limit: Option<usize>,
}

pub fn query_logs(
    st: &AppState,
    service: &str,
    severity: Option<&str>,
    q: Option<&str>,
    limit: usize,
) -> ApiResult<Value> {
    let limit = limit.clamp(1, 2000);
    let sev_filter = severity.map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty());
    let q_filter = q.map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty());
    let mut truncated = false;
    let mut raw_entries: Vec<(Option<String>, String, String)> = Vec::new();
    match service {
        "server" | "recorder" | "gateway" => {
            let Some(path) = log_path_for(st, service) else {
                return Ok(json!({"entries": [], "total": 0, "truncated": false}));
            };
            if !path.is_file() {
                return Ok(json!({"entries": [], "total": 0, "truncated": false}));
            }
            let (lines, file_trunc, _) = read_log_tail(&path, MAX_TAIL_BYTES);
            truncated = file_trunc;
            for line in lines {
                let sev = detect_severity(&line).to_string();
                if let Some(f) = &sev_filter {
                    if &sev != f {
                        continue;
                    }
                }
                let red = redact(&line);
                if let Some(qf) = &q_filter {
                    if !red.to_ascii_lowercase().contains(qf) {
                        continue;
                    }
                }
                raw_entries.push((detect_ts(&line), sev, red));
            }
        }
        "blueprint" => {
            for (ts, sev, line) in blueprint_log_entries(st) {
                if let Some(f) = &sev_filter {
                    if &sev != f {
                        continue;
                    }
                }
                if let Some(qf) = &q_filter {
                    if !line.to_ascii_lowercase().contains(qf) {
                        continue;
                    }
                }
                raw_entries.push((Some(ts.to_string()), sev, line));
            }
        }
        _ => {
            return Err(ApiError::bad_request(
                "service must be one of gateway, recorder, server, blueprint",
            ));
        }
    }
    let total = raw_entries.len();
    if total > limit {
        truncated = true;
    }
    let start = total.saturating_sub(limit);
    let entries: Vec<Value> = raw_entries
        .into_iter()
        .skip(start)
        .map(|(ts, sev, line)| {
            json!({
                "ts": ts,
                "service": service,
                "severity": sev,
                "line": line,
            })
        })
        .collect();
    Ok(json!({
        "entries": entries,
        "total": total,
        "truncated": truncated,
    }))
}

pub async fn logs(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<LogsQuery>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let service = q.service.unwrap_or_else(|| "server".to_string());
    let v = query_logs(
        &st,
        &service,
        q.severity.as_deref(),
        q.q.as_deref(),
        q.limit.unwrap_or(200),
    )?;
    Ok(Json(v))
}

#[derive(Deserialize, Default)]
pub struct ExportQuery {
    pub limit: Option<usize>,
}

pub async fn export(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<ExportQuery>,
) -> ApiResult<Response> {
    let _ = auth;
    let mut bundle = crate::api_foundry::build_bundle(&st, q.limit.unwrap_or(200)).await?;
    if let Some(obj) = bundle.as_object_mut() {
        obj.insert("kind".into(), json!("monitor-export"));
    }
    let body = serde_json::to_string_pretty(&bundle).map_err(ApiError::from)?;
    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"blueprint-diagnostic-{}.json\"", now_ms()),
        )
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    Ok(resp)
}

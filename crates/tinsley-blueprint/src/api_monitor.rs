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
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Metric history sampling interval (seconds).
pub const SAMPLE_INTERVAL_SECONDS: u64 = 15;
/// In-memory and on-disk tail retention: 2880 samples * 15s = 720 minutes.
pub const RETENTION_MINUTES: u64 = 720;
pub const MAX_HISTORY_SAMPLES: usize = 2880;
pub const METRICS_HISTORY_FILE: &str = "metrics_history.jsonl";
const METRICS_HISTORY_COMPACT_BYTES: u64 = 1_000_000;

/// One real monitoring sample. Any measurement that could not be observed is
/// `None` (serialized as JSON `null`); values are never fabricated.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct MetricSample {
    pub ts_ms: i64,
    /// Game server process (`tinsley-server.exe`) CPU / memory, retained as
    /// the primary fields for existing charts and older history files.
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<f64>,
    pub online_players: Option<u64>,
    /// Loopback TCP connect time to the game gateway port. This is a
    /// control-plane reachability probe, not a player's network latency.
    pub gateway_latency_ms: Option<f64>,
    /// Whether the local gateway port accepted a TCP connection for this sample.
    #[serde(default)]
    pub gateway_listening: Option<bool>,
    #[serde(default)]
    pub game_pid: Option<u32>,
    /// Blueprint backend process metrics, reported separately from the game server.
    #[serde(default)]
    pub blueprint_cpu_percent: Option<f64>,
    #[serde(default)]
    pub blueprint_memory_mb: Option<f64>,
    /// Host-wide metrics, reported separately from both processes.
    #[serde(default)]
    pub host_cpu_percent: Option<f64>,
    #[serde(default)]
    pub host_memory_used_mb: Option<f64>,
    #[serde(default)]
    pub host_memory_total_mb: Option<f64>,
}

pub fn history_path(bp_dir: &Path) -> PathBuf {
    bp_dir.join(METRICS_HISTORY_FILE)
}

/// Load the most recent `max` valid samples from a JSONL history file.
pub fn load_history_tail(path: &Path, max: usize) -> VecDeque<MetricSample> {
    let mut out = VecDeque::new();
    if max == 0 || !path.is_file() {
        return out;
    }
    let (lines, truncated, _) = read_log_tail(path, 2 * 1024 * 1024);
    let mut parsed: Vec<MetricSample> = lines
        .into_iter()
        .filter_map(|l| serde_json::from_str::<MetricSample>(l.trim()).ok())
        .collect();
    if truncated && parsed.is_empty() {
        // The tail window began mid-record or lines were unparseable; fall
        // back to reading the whole file (bounded by the sampler compaction).
        if let Ok(raw) = std::fs::read_to_string(path) {
            parsed = raw
                .lines()
                .filter_map(|l| serde_json::from_str::<MetricSample>(l.trim()).ok())
                .collect();
        }
    }
    let start = parsed.len().saturating_sub(max);
    for sample in parsed.drain(start..) {
        out.push_back(sample);
    }
    out
}

pub fn append_history_line(path: &Path, sample: &MetricSample) -> std::io::Result<()> {
    let line = serde_json::to_string(sample)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    crate::util::append_line_sync(path, &line)
}

/// Keep the JSONL file bounded to the retained tail when it grows large.
pub fn compact_history_if_needed(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() < METRICS_HISTORY_COMPACT_BYTES {
        return;
    }
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    let samples: Vec<MetricSample> = raw
        .lines()
        .filter_map(|l| serde_json::from_str::<MetricSample>(l.trim()).ok())
        .collect();
    let start = samples.len().saturating_sub(MAX_HISTORY_SAMPLES);
    let mut body = String::new();
    for s in &samples[start..] {
        if let Ok(line) = serde_json::to_string(s) {
            body.push_str(&line);
            body.push('\n');
        }
    }
    let _ = crate::util::atomic_write_bytes(path, body.as_bytes(), None);
}

/// Append a sample to the in-memory ring and the JSONL history file.
pub fn push_metric_sample(st: &AppState, sample: MetricSample) {
    {
        let mut hist = st
            .metrics_history
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if hist.len() >= MAX_HISTORY_SAMPLES {
            hist.pop_front();
        }
        hist.push_back(sample.clone());
    }
    let path = history_path(&st.cfg.bp_dir);
    if let Err(e) = append_history_line(&path, &sample) {
        tracing::warn!(error = %e, "failed to append metrics history sample");
        return;
    }
    compact_history_if_needed(&path);
}

/// Collect one real sample from native process/host metrics, the Blueprint
/// session registry and a short TCP connect probe to the game gateway.
pub async fn collect_metric_sample(st: &AppState) -> MetricSample {
    let now = now_ms();
    let sys = crate::services::system_metrics(st.cfg.probe_system, st.cfg.game_gate_port).await;
    let (gateway_latency_ms, online_players, gateway_listening) = sample_gateway(st, now).await;
    MetricSample {
        ts_ms: now,
        cpu_percent: sys.cpu_percent,
        memory_mb: sys.memory_mb,
        online_players,
        gateway_latency_ms,
        gateway_listening,
        game_pid: sys.game_process.as_ref().map(|p| p.pid),
        blueprint_cpu_percent: sys.blueprint_process.as_ref().and_then(|p| p.cpu_percent),
        blueprint_memory_mb: sys.blueprint_process.as_ref().and_then(|p| p.memory_mb),
        host_cpu_percent: sys.host_cpu_percent,
        host_memory_used_mb: sys.host_memory_used_mb,
        host_memory_total_mb: sys.host_memory_total_mb,
    }
}

async fn sample_gateway(st: &AppState, now: i64) -> (Option<f64>, Option<u64>, Option<bool>) {
    let port = st.cfg.game_gate_port;
    if port == 0 {
        return (None, None, None);
    }
    let addr = format!("127.0.0.1:{port}");
    let started = Instant::now();
    let connected = tokio::time::timeout(
        Duration::from_millis(250),
        tokio::net::TcpStream::connect(&addr),
    )
    .await;
    match connected {
        Ok(Ok(_)) => {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            let latency = Some((ms * 1000.0).round() / 1000.0);
            let online = match crate::data::load_sessions(&st.cfg) {
                Ok(Some(file)) => Some(crate::data::fresh_session_count(&file, now) as u64),
                _ => None,
            };
            (latency, online, Some(true))
        }
        _ => (None, None, Some(false)),
    }
}

/// Spawn the single background sampler: one sample immediately, then every
/// 15s. Repeated calls are rejected so restarts cannot duplicate workers, and
/// the watch channel provides graceful cancellation on shutdown.
pub fn spawn_sampler(
    state: Arc<AppState>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    use std::sync::atomic::Ordering;
    tokio::spawn(async move {
        if state
            .sampler_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            tracing::warn!("metric sampler already running; refusing to spawn duplicate worker");
            return;
        }
        tracing::info!(
            interval_seconds = SAMPLE_INTERVAL_SECONDS,
            "metric sampler started (native Win32 probes; no subprocesses)"
        );
        let mut ticker = tokio::time::interval(Duration::from_secs(SAMPLE_INTERVAL_SECONDS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    let sample = collect_metric_sample(&state).await;
                    push_metric_sample(&state, sample);
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
        state.sampler_running.store(false, Ordering::SeqCst);
        tracing::info!("metric sampler stopped");
    })
}

pub fn filter_history(
    samples: &VecDeque<MetricSample>,
    now: i64,
    minutes: u64,
) -> Vec<MetricSample> {
    let window_ms = (minutes as i64).saturating_mul(60_000);
    let cutoff = now.saturating_sub(window_ms);
    samples
        .iter()
        .filter(|s| s.ts_ms >= cutoff)
        .cloned()
        .collect()
}

pub fn history_response(st: &AppState, minutes: u64) -> Value {
    let now = now_ms();
    let minutes = minutes.clamp(1, RETENTION_MINUTES);
    let samples = {
        let hist = st
            .metrics_history
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        filter_history(&hist, now, minutes)
    };
    let mut notes = vec![
        format!(
            "Real samples recorded every {SAMPLE_INTERVAL_SECONDS}s while Blueprint is running."
        ),
        format!(
            "In-memory ring and {} retain the last {MAX_HISTORY_SAMPLES} samples ({RETENTION_MINUTES} minutes); older samples are not returned.",
            METRICS_HISTORY_FILE
        ),
        "Missing or unobservable measurements are null, never fabricated.".to_string(),
        "cpu_percent and memory_mb are the game server process (tinsley-server.exe), not Blueprint itself or the host.".to_string(),
        "blueprint_cpu_percent / blueprint_memory_mb belong to the Blueprint backend process; host_* fields are host-wide.".to_string(),
        "online_players and gateway_latency_ms are null while the game gateway is not listening; gateway_latency_ms is a loopback TCP connect probe, not a player's network latency.".to_string(),
    ];
    if !st.cfg.probe_system {
        notes.push(
            "System probing is disabled (TINSLEY_BLUEPRINT_DISABLE_SYS_PROBE); process and host metrics are null."
                .to_string(),
        );
    }
    // Explicit last-valid timestamps let the UI mark gaps after an offline
    // period instead of presenting old samples as current measurements.
    let last_valid = |f: fn(&MetricSample) -> bool| -> Option<i64> {
        samples
            .iter()
            .rev()
            .find(|s| f(s))
            .map(|s| s.ts_ms)
    };
    let last_valid_json = json!({
        "any_sample_ms": last_valid(|_| true),
        "game_cpu_ms": last_valid(|s| s.cpu_percent.is_some()),
        "game_memory_ms": last_valid(|s| s.memory_mb.is_some()),
        "online_players_ms": last_valid(|s| s.online_players.is_some()),
        "gateway_latency_ms": last_valid(|s| s.gateway_latency_ms.is_some()),
        "gateway_listening_ms": last_valid(|s| s.gateway_listening == Some(true)),
        "blueprint_cpu_ms": last_valid(|s| s.blueprint_cpu_percent.is_some()),
        "blueprint_memory_ms": last_valid(|s| s.blueprint_memory_mb.is_some()),
        "host_cpu_ms": last_valid(|s| s.host_cpu_percent.is_some()),
        "host_memory_ms": last_valid(|s| s.host_memory_used_mb.is_some()),
    });
    json!({
        "samples": samples,
        "interval_seconds": SAMPLE_INTERVAL_SECONDS,
        "retention_minutes": RETENTION_MINUTES,
        "generated_at_ms": now,
        "last_valid": last_valid_json,
        "definitions": {
            "cpu_percent": "game server process (tinsley-server.exe) average CPU since process start",
            "memory_mb": "game server process working set",
            "gateway_latency_ms": "loopback TCP connect probe to the game gateway port, not player network latency",
            "blueprint_cpu_percent": "Blueprint backend process CPU",
            "blueprint_memory_mb": "Blueprint backend process working set",
            "host_cpu_percent": "host-wide CPU utilization between samples",
            "host_memory_used_mb": "host-wide physical memory in use",
        },
        "notes": notes,
    })
}

#[derive(Deserialize, Default)]
pub struct HistoryQuery {
    pub minutes: Option<u64>,
}

pub async fn history(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<HistoryQuery>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let minutes = q.minutes.unwrap_or(60).clamp(1, RETENTION_MINUTES);
    Ok(Json(history_response(&st, minutes)))
}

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
    let (services, sys) = tokio::join!(
        crate::services::collect_services(&st.cfg),
        crate::services::system_metrics(st.cfg.probe_system, st.cfg.game_gate_port)
    );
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
            "sampled_at_ms": sys.sampled_at_ms,
            "game_process": sys.game_process,
            "blueprint_process": sys.blueprint_process,
            "host_cpu_percent": sys.host_cpu_percent,
            "host_memory_used_mb": sys.host_memory_used_mb,
            "host_memory_total_mb": sys.host_memory_total_mb,
            "host_memory_percent": sys.host_memory_percent,
            "notes": {
                "cpu_percent": "game server process (tinsley-server.exe)",
                "blueprint_process": "Blueprint backend process",
                "host_*": "host-wide metrics"
            }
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

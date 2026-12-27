//! Service health probes, PID ownership checks and controlled process control.
//!
//! Native Win32 APIs are used for process metrics, port ownership and
//! termination so polling never spawns PowerShell, netstat or taskkill.

use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::util::now_ms;
use crate::winprobe;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::Mutex as AsyncMutex;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Serialize)]
pub struct ServiceStatus {
    pub id: String,
    pub label: String,
    pub port: u16,
    pub healthy: bool,
    pub pid: Option<u32>,
    pub detail: String,
    /// Whether the process behind `pid` was verified as belonging to Blueprint:
    /// `blueprint_child`, `configured_binary`, `unverified` or `not_running`.
    pub ownership: String,
    pub owned: bool,
    /// Observed runtime state combined with recorded desired-state intent:
    /// `running`, `stopped`, `starting`, `stopping`, `degraded`, `failed` or
    /// `unknown` (insufficient evidence to distinguish intentional stop).
    pub lifecycle_state: String,
    pub desired_state: Option<String>,
    pub last_transition_ms: Option<i64>,
    pub lifecycle_reason: String,
}

fn lifecycle_path(cfg: &Config) -> std::path::PathBuf {
    cfg.bp_dir.join("service_lifecycle.json")
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct LifecycleEntry {
    desired: Option<String>,
    observed_running: bool,
    last_seen_running_ms: Option<i64>,
    last_transition_ms: Option<i64>,
    last_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct LifecycleFile {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    services: HashMap<String, LifecycleEntry>,
}

fn lifecycle_lock() -> &'static StdMutex<()> {
    static LOCK: OnceLock<StdMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| StdMutex::new(()))
}

fn load_lifecycle(cfg: &Config) -> HashMap<String, LifecycleEntry> {
    let raw = std::fs::read(lifecycle_path(cfg)).ok();
    let file: LifecycleFile = raw
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if file.schema != 0 && file.schema != 1 {
        return HashMap::new();
    }
    file.services
}

fn save_lifecycle(cfg: &Config, services: &HashMap<String, LifecycleEntry>) {
    let file = LifecycleFile {
        schema: 1,
        services: services.clone(),
    };
    if let Some(parent) = lifecycle_path(cfg).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&file) {
        let tmp = lifecycle_path(cfg).with_extension(format!("json.tmp.{}", std::process::id()));
        if std::fs::write(&tmp, &bytes).is_ok() {
            if std::fs::rename(&tmp, lifecycle_path(cfg)).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}

/// Record operator-intended desired state after a control action.
pub fn record_desired(cfg: &Config, id: ServiceId, desired: &str, reason: &str) {
    let _g = lifecycle_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load_lifecycle(cfg);
    let entry = map.entry(id.as_str().to_string()).or_default();
    let now = now_ms();
    entry.desired = Some(desired.to_string());
    entry.last_reason = Some(reason.to_string());
    entry.last_transition_ms = Some(now);
    if desired == "stopped" {
        entry.observed_running = false;
    }
    save_lifecycle(cfg, &map);
}

fn control_service_for(service_id: &str) -> &'static str {
    match service_id {
        "recorder_gateway" | "recorder_http" => "recorder_gateway",
        _ => "game_gateway",
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub name: String,
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<f64>,
    pub uptime_s: Option<f64>,
    pub creation_time_ms: Option<i64>,
}

impl ProcessSnapshot {
    fn from_metrics(m: winprobe::ProcessMetrics) -> Self {
        Self {
            pid: m.pid,
            name: m.name,
            cpu_percent: m.cpu_percent,
            memory_mb: m.memory_mb,
            uptime_s: m.uptime_s,
            creation_time_ms: m.creation_time_ms,
        }
    }
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct SystemMetrics {
    /// Game server process metrics (kept as the primary fields for existing
    /// clients and metrics history). Null when no game server process exists.
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<f64>,
    pub process_uptime_s: Option<f64>,
    /// Explicit, separately labelled process groups.
    pub game_process: Option<ProcessSnapshot>,
    pub blueprint_process: Option<ProcessSnapshot>,
    /// Host-wide metrics, separated from both process groups.
    pub host_cpu_percent: Option<f64>,
    pub host_memory_used_mb: Option<f64>,
    pub host_memory_total_mb: Option<f64>,
    pub host_memory_percent: Option<f64>,
    pub sampled_at_ms: i64,
}

#[derive(Clone, Debug)]
struct OwnedChild {
    service: String,
    pid: u32,
    creation_time_ms: Option<i64>,
}

fn owned_children() -> &'static StdMutex<HashMap<u32, OwnedChild>> {
    static OWNED: OnceLock<StdMutex<HashMap<u32, OwnedChild>>> = OnceLock::new();
    OWNED.get_or_init(|| StdMutex::new(HashMap::new()))
}

fn control_lock() -> &'static AsyncMutex<()> {
    static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| AsyncMutex::new(()))
}

fn prune_owned_children() {
    let mut map = owned_children().lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, c| winprobe::alive(c.pid, c.creation_time_ms));
}

fn tracked_child(pid: u32) -> Option<OwnedChild> {
    owned_children()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&pid)
        .cloned()
}

pub async fn tcp_open(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let addr = format!("127.0.0.1:{port}");
    match tokio::time::timeout(Duration::from_millis(200), TcpStream::connect(&addr)).await {
        Ok(Ok(_)) => true,
        _ => false,
    }
}

pub async fn http_server_info_ok(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let addr = format!("127.0.0.1:{port}");
    let fut = async {
        let mut stream = TcpStream::connect(&addr).await.ok()?;
        let req = format!(
            "GET /server_info HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.ok()?;
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        loop {
            let n = stream.read(&mut tmp).await.ok()?;
            if n == 0 || buf.len() > 64 * 1024 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        let text = String::from_utf8_lossy(&buf);
        let ok = text.starts_with("HTTP/1.")
            && (text.contains(" 200 ") || text.contains(" 200\r"))
            && (text.contains("server_info") || text.contains("\"Code\""));
        Some(ok)
    };
    match tokio::time::timeout(Duration::from_millis(450), fut).await {
        Ok(Some(v)) => v,
        _ => false,
    }
}

/// Port -> owning PID for listening TCP sockets, read natively via
/// `GetExtendedTcpTable` (no `netstat.exe` child process).
pub fn ports_pids() -> HashMap<u16, u32> {
    winprobe::ports_pids()
}

pub async fn pid_for_port(port: u16) -> Option<u32> {
    tokio::task::spawn_blocking(move || ports_pids().get(&port).copied())
        .await
        .ok()
        .flatten()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcInfo {
    #[serde(default, alias = "Name")]
    pub name: String,
    #[serde(default, alias = "ExecutablePath")]
    pub executable_path: Option<String>,
    #[serde(default, alias = "CommandLine")]
    pub command_line: Option<String>,
    #[serde(default)]
    pub creation_time_ms: Option<i64>,
}

/// Inspect a process natively (image path + creation time). Command line is not
/// probed because reading the remote PEB is unnecessary for ownership checks.
pub async fn process_info(pid: u32) -> Option<ProcInfo> {
    tokio::task::spawn_blocking(move || {
        let (name, executable_path, creation_time_ms) = winprobe::process_info(pid)?;
        Some(ProcInfo {
            name,
            executable_path,
            command_line: None,
            creation_time_ms,
        })
    })
    .await
    .ok()
    .flatten()
}

pub async fn system_metrics(probe: bool, game_gate_port: u16) -> SystemMetrics {
    if !probe {
        return SystemMetrics {
            sampled_at_ms: now_ms(),
            ..Default::default()
        };
    }
    // Native probes are cheap, but a short cache keeps Overview/Clockwork
    // polling from taking a snapshot per HTTP request.
    static CACHE: OnceLock<StdMutex<Option<(i64, SystemMetrics)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| StdMutex::new(None));
    let now0 = now_ms();
    if let Some((ts, val)) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        if now0 - ts < 5000 {
            return val;
        }
    }
    let metrics = compute_system_metrics(game_gate_port).await;
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((now0, metrics.clone()));
    metrics
}

async fn compute_system_metrics(game_gate_port: u16) -> SystemMetrics {
    tokio::task::spawn_blocking(move || {
        let host = winprobe::host_metrics();
        let blueprint_process = winprobe::process_metrics(std::process::id());

        // Locate the game server process: prefer the process listening on the
        // configured gateway port, otherwise any running `tinsley-server.exe`.
        let ports = winprobe::ports_pids();
        let mut candidate: Option<u32> = ports.get(&game_gate_port).copied();
        if let Some(pid) = candidate {
            let name = winprobe::process_name(pid).unwrap_or_default();
            if !name.eq_ignore_ascii_case("tinsley-server.exe") {
                candidate = None;
            }
        }
        let mut game_metrics: Option<winprobe::ProcessMetrics> = None;
        if let Some(pid) = candidate {
            game_metrics = winprobe::process_metrics(pid);
        }
        if game_metrics.is_none() {
            let mut best: Option<winprobe::ProcessMetrics> = None;
            for pid in winprobe::pids_by_name("tinsley-server.exe") {
                if let Some(m) = winprobe::process_metrics(pid) {
                    let better = best
                        .as_ref()
                        .map(|b| m.memory_mb.unwrap_or(0.0) > b.memory_mb.unwrap_or(0.0))
                        .unwrap_or(true);
                    if better {
                        best = Some(m);
                    }
                }
            }
            game_metrics = best;
        }

        let game_process = game_metrics.map(ProcessSnapshot::from_metrics);
        let blueprint_process = blueprint_process.map(ProcessSnapshot::from_metrics);
        SystemMetrics {
            cpu_percent: game_process.as_ref().and_then(|p| p.cpu_percent),
            memory_mb: game_process.as_ref().and_then(|p| p.memory_mb),
            process_uptime_s: game_process.as_ref().and_then(|p| p.uptime_s),
            game_process,
            blueprint_process,
            host_cpu_percent: host.cpu_percent,
            host_memory_used_mb: host.memory_used_mb,
            host_memory_total_mb: host.memory_total_mb,
            host_memory_percent: host.memory_percent,
            sampled_at_ms: now_ms(),
        }
    })
    .await
    .unwrap_or_default()
}

pub async fn collect_services(cfg: &Config) -> Vec<ServiceStatus> {
    // Probe all four endpoints concurrently. When services are offline a
    // Windows loopback connect can take the full timeout; sequential probes
    // used to add ~1.5 s to every Overview/Clockwork/Services request.
    let (game_gate_ok, game_http_ok, rec_gate_ok, rec_http_ok) = tokio::join!(
        tcp_open(cfg.game_gate_port),
        http_server_info_ok(cfg.game_http_port),
        tcp_open(cfg.recorder_gate_port),
        tcp_open(cfg.recorder_http_port)
    );

    let mut out = Vec::new();
    let mut push =
        |id: &str, label: &str, port: u16, healthy: bool, detail_ok: String, detail_no: String| {
            out.push(ServiceStatus {
                id: id.to_string(),
                label: label.to_string(),
                port,
                healthy,
                pid: None,
                detail: if healthy { detail_ok } else { detail_no },
                ownership: "not_running".to_string(),
                owned: false,
                lifecycle_state: "unknown".to_string(),
                desired_state: None,
                last_transition_ms: None,
                lifecycle_reason: "no listener observed yet; desired state is not recorded"
                    .to_string(),
            });
        };
    push(
        "game_gateway",
        "Game Gateway",
        cfg.game_gate_port,
        game_gate_ok,
        format!("TCP port {} listening", cfg.game_gate_port),
        format!("TCP port {} not listening", cfg.game_gate_port),
    );
    push(
        "game_directory",
        "Game Directory HTTP",
        cfg.game_http_port,
        game_http_ok,
        format!("/server_info OK on port {}", cfg.game_http_port),
        format!(
            "HTTP /server_info unavailable on port {}",
            cfg.game_http_port
        ),
    );
    push(
        "recorder_gateway",
        "Recorder Gateway",
        cfg.recorder_gate_port,
        rec_gate_ok,
        format!("TCP port {} listening", cfg.recorder_gate_port),
        format!("TCP port {} not listening", cfg.recorder_gate_port),
    );
    push(
        "recorder_http",
        "Recorder HTTP",
        cfg.recorder_http_port,
        rec_http_ok,
        format!("TCP port {} listening", cfg.recorder_http_port),
        format!("TCP port {} not listening", cfg.recorder_http_port),
    );

    if cfg.probe_system {
        let pids = tokio::task::spawn_blocking(ports_pids)
            .await
            .unwrap_or_default();
        for svc in out.iter_mut() {
            if !svc.healthy {
                continue;
            }
            if let Some(pid) = pids.get(&svc.port).copied() {
                svc.pid = Some(pid);
                let tracked = tracked_child(pid);
                if let Some(info) = process_info(pid).await {
                    let service_kind = match svc.id.as_str() {
                        "game_gateway" | "game_directory" => Some(ServiceId::GameGateway),
                        "recorder_gateway" | "recorder_http" => Some(ServiceId::RecorderGateway),
                        _ => None,
                    };
                    let verified = service_kind
                        .map(|id| verify_pid_ownership(cfg, id, pid, &info).is_ok())
                        .unwrap_or(false);
                    let tracked_ok = tracked
                        .as_ref()
                        .map(|c| match (c.creation_time_ms, info.creation_time_ms) {
                            (Some(a), Some(b)) => (a - b).abs() <= 2000,
                            _ => true,
                        })
                        .unwrap_or(false);
                    if verified && tracked_ok && tracked.is_some() {
                        svc.ownership = "blueprint_child".into();
                        svc.owned = true;
                    } else if verified {
                        svc.ownership = "configured_binary".into();
                        svc.owned = true;
                    } else {
                        svc.ownership = "unverified".into();
                        svc.owned = false;
                    }
                } else {
                    svc.ownership = "unverified".into();
                    svc.owned = false;
                }
            }
        }
    }
    // Derive meaningful lifecycle states. A missing listener alone is never
    // treated as an intentional stop or a failure: operator intent is recorded
    // on start/stop/restart, and an unexpected disappearance is detected only
    // when the service was previously observed running under desired=running.
    let now = now_ms();
    let mut lifecycle = {
        let _g = lifecycle_lock().lock().unwrap_or_else(|e| e.into_inner());
        load_lifecycle(cfg)
    };
    let mut dirty = false;
    for svc in out.iter_mut() {
        let control_id = control_service_for(&svc.id);
        // Both processes that form one controlled service share desired state,
        // but each endpoint's observation is tracked under its own service id.
        let shared = lifecycle.get(control_id).cloned();
        let entry = lifecycle.entry(svc.id.clone()).or_default();
        let running = svc.healthy && svc.ownership != "unverified";
        if entry.observed_running != running {
            entry.observed_running = running;
            if running {
                entry.last_seen_running_ms = Some(now);
            }
            dirty = true;
        }
        let desired = entry
            .desired
            .clone()
            .or_else(|| shared.as_ref().and_then(|s| s.desired.clone()));
        let last_transition = entry
            .last_transition_ms
            .or_else(|| shared.as_ref().and_then(|s| s.last_transition_ms));
        if entry.desired.is_none() {
            if let Some(d) = &desired {
                entry.desired = Some(d.clone());
                entry.last_transition_ms = last_transition;
                entry.last_reason = shared.as_ref().and_then(|s| s.last_reason.clone());
                dirty = true;
            }
        }
        let (state, reason) = if svc.healthy && svc.ownership == "unverified" {
            (
                "degraded",
                "a listener responded but process ownership could not be verified".to_string(),
            )
        } else if svc.healthy {
            ("running", "bounded port probe is healthy".to_string())
        } else if desired.as_deref() == Some("stopped") {
            (
                "stopped",
                entry
                    .last_reason
                    .clone()
                    .unwrap_or_else(|| "operator requested stop".to_string()),
            )
        } else if desired.as_deref() == Some("running") {
            if entry.observed_running || entry.last_seen_running_ms.is_some() {
                (
                    "failed",
                    "service was previously running and is no longer listening".to_string(),
                )
            } else if last_transition
                .map(|t| now.saturating_sub(t) < 45_000)
                .unwrap_or(false)
            {
                (
                    "starting",
                    "start was requested; waiting for the listener".to_string(),
                )
            } else {
                (
                    "failed",
                    "start was requested but no listener became available".to_string(),
                )
            }
        } else {
            (
                "unknown",
                "no listener observed and no desired state recorded; intentional stop cannot be inferred".to_string(),
            )
        };
        svc.lifecycle_state = state.to_string();
        svc.desired_state = desired;
        svc.last_transition_ms = last_transition;
        svc.lifecycle_reason = reason;
    }
    if dirty {
        let _g = lifecycle_lock().lock().unwrap_or_else(|e| e.into_inner());
        save_lifecycle(cfg, &lifecycle);
    }
    out
}

pub async fn gateway_healthy(cfg: &Config) -> bool {
    tcp_open(cfg.game_gate_port).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceId {
    GameGateway,
    RecorderGateway,
}

impl ServiceId {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "game_gateway" => Some(ServiceId::GameGateway),
            "recorder_gateway" => Some(ServiceId::RecorderGateway),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            ServiceId::GameGateway => "game_gateway",
            ServiceId::RecorderGateway => "recorder_gateway",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            ServiceId::GameGateway => "Game Gateway",
            ServiceId::RecorderGateway => "Recorder Gateway",
        }
    }
    pub fn port(&self, cfg: &Config) -> u16 {
        match self {
            ServiceId::GameGateway => cfg.game_gate_port,
            ServiceId::RecorderGateway => cfg.recorder_gate_port,
        }
    }
    pub fn http_port(&self, cfg: &Config) -> u16 {
        match self {
            ServiceId::GameGateway => cfg.game_http_port,
            ServiceId::RecorderGateway => cfg.recorder_http_port,
        }
    }
    pub fn bin<'a>(&self, cfg: &'a Config) -> &'a Path {
        match self {
            ServiceId::GameGateway => &cfg.gateway_bin,
            ServiceId::RecorderGateway => &cfg.recorder_bin,
        }
    }
}

fn norm_path(s: &str) -> String {
    s.replace('/', "\\").to_ascii_lowercase()
}

/// Verify that a PID belongs to the exact configured service binary before any
/// control operation. No name-only or repository-wide fallback is allowed.
pub fn verify_pid_ownership(
    cfg: &Config,
    id: ServiceId,
    pid: u32,
    info: &ProcInfo,
) -> Result<(), String> {
    let bin = id.bin(cfg);
    let bin_norm = norm_path(&bin.to_string_lossy());
    let bin_canon = std::fs::canonicalize(bin)
        .map(|p| norm_path(&p.to_string_lossy()))
        .unwrap_or_else(|_| bin_norm.clone());
    let exe = info
        .executable_path
        .as_deref()
        .map(norm_path)
        .unwrap_or_default();
    if !exe.is_empty() && (exe == bin_canon || exe == bin_norm) {
        return Ok(());
    }
    Err(format!(
        "refusing to manage PID {pid}: executable '{}' is not the configured service binary ({})",
        info.executable_path.as_deref().unwrap_or("unknown"),
        bin.display()
    ))
}

async fn owned_pid(cfg: &Config, id: ServiceId) -> ApiResult<Option<u32>> {
    let port = id.port(cfg);
    let Some(pid) = pid_for_port(port).await else {
        return Ok(None);
    };
    let info = process_info(pid).await.ok_or_else(|| {
        ApiError::internal(format!(
            "unable to inspect PID {pid} owning port {port}; refusing to manage it"
        ))
    })?;
    verify_pid_ownership(cfg, id, pid, &info).map_err(ApiError::conflict)?;
    if let Some(tracked) = tracked_child(pid) {
        if let (Some(expected), Some(actual)) = (tracked.creation_time_ms, info.creation_time_ms) {
            if (expected - actual).abs() > 2000 {
                return Err(ApiError::conflict(format!(
                    "refusing to manage PID {pid}: process creation time does not match the child Blueprint started"
                )));
            }
        }
    }
    Ok(Some(pid))
}

pub async fn stop_service(cfg: &Config, id: ServiceId) -> ApiResult<String> {
    let _guard = control_lock().lock().await;
    let port = id.port(cfg);
    let Some(pid) = owned_pid(cfg, id).await? else {
        record_desired(
            cfg,
            id,
            "stopped",
            "stop requested; service was already stopped",
        );
        return Ok(format!(
            "{} already stopped (port {} free)",
            id.as_str(),
            port
        ));
    };
    let info = process_info(pid).await;
    let expected_creation = info.as_ref().and_then(|i| i.creation_time_ms);
    tokio::task::spawn_blocking(move || winprobe::terminate(pid, expected_creation))
        .await
        .map_err(|e| ApiError::internal(format!("termination task failed: {e}")))?
        .map_err(|e| {
            ApiError::internal(format!("failed to stop {} PID {pid}: {e}", id.as_str()))
        })?;
    owned_children()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&pid);
    for _ in 0..50 {
        if !tcp_open(port).await {
            record_desired(
                cfg,
                id,
                "stopped",
                &format!("stopped intentionally via Blueprint control (PID {pid})"),
            );
            return Ok(format!("{} stopped (PID {pid})", id.as_str()));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(ApiError::internal(format!(
        "{} PID {pid} did not release port {port}",
        id.as_str()
    )))
}

pub async fn start_service(cfg: &Config, id: ServiceId) -> ApiResult<Option<u32>> {
    let _guard = control_lock().lock().await;
    prune_owned_children();
    let port = id.port(cfg);
    if tcp_open(port).await {
        return Err(ApiError::conflict(format!(
            "{} port {port} is already listening",
            id.as_str()
        )));
    }
    {
        let map = owned_children().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((pid, _child)) = map
            .iter()
            .find(|(_, c)| c.service == id.as_str() && winprobe::alive(c.pid, c.creation_time_ms))
        {
            return Err(ApiError::conflict(format!(
                "{} is already starting or running as Blueprint child PID {pid}; refusing to create a duplicate instance",
                id.as_str()
            )));
        }
        let _ = &map;
    }
    let bin = id.bin(cfg);
    if !bin.is_file() {
        return Err(ApiError::bad_request(format!(
            "service binary not found: {}",
            bin.display()
        )));
    }
    let log_dir = cfg.bp_dir.join("logs");
    std::fs::create_dir_all(&log_dir)?;
    let log_path = log_dir.join(format!("service-{}.log", id.as_str()));
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let log2 = log.try_clone()?;

    let mut cmd = Command::new(bin);
    cmd.current_dir(&cfg.repo_root)
        .env("TINSLEY_DATA_DIR", &cfg.data_dir)
        .env("TINSLEY_GATE_PORT", port.to_string())
        .env("TINSLEY_HTTP_PORT", id.http_port(cfg).to_string())
        .env("TINSLEY_PUBLIC_GATE_PORT", port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log2));
    if let Ok(v) = std::env::var("TINSLEY_SAVED_DIR") {
        if !v.trim().is_empty() {
            cmd.env("TINSLEY_SAVED_DIR", v);
        }
    }
    if let Ok(v) = std::env::var("TINSLEY_MANIFEST") {
        if !v.trim().is_empty() {
            cmd.env("TINSLEY_MANIFEST", v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW keeps the detached child from holding a console.
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd
        .spawn()
        .map_err(|e| ApiError::internal(format!("failed to start {}: {e}", id.as_str())))?;
    let pid = child.id();
    drop(child);
    // Record creation time so later control never touches a recycled PID.
    let mut creation_time_ms = None;
    for _ in 0..20 {
        if let Some((_, _, Some(ct))) = winprobe::process_info(pid) {
            creation_time_ms = Some(ct);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    owned_children()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            pid,
            OwnedChild {
                service: id.as_str().to_string(),
                pid,
                creation_time_ms,
            },
        );
    record_desired(
        cfg,
        id,
        "running",
        &format!("start requested via Blueprint control (PID {pid})"),
    );
    Ok(Some(pid))
}

/// On graceful shutdown, clean up only service children this process started,
/// and only in the isolated environment. Live/staging services keep running
/// independently of Blueprint.
pub fn cleanup_on_shutdown(cfg: &Config) {
    let map = std::mem::take(&mut *owned_children().lock().unwrap_or_else(|e| e.into_inner()));
    if cfg.environment != crate::config::Environment::Isolated {
        return;
    }
    for (pid, child) in map {
        if !winprobe::alive(pid, child.creation_time_ms) {
            continue;
        }
        if let Err(e) = winprobe::terminate(pid, child.creation_time_ms) {
            tracing::warn!(pid, service = %child.service, error = %e, "failed to clean up owned QA service on shutdown");
        } else {
            tracing::info!(pid, service = %child.service, "stopped owned QA service on shutdown");
        }
    }
}

pub fn load_verified_baseline(repo_root: &Path) -> Option<(String, String)> {
    // Returns (binary_file_name, sha256) from target/verified-pre-blueprint.
    let dir = repo_root.join("target").join("verified-pre-blueprint");
    let sums = dir.join("SHA256SUMS.txt");
    let raw = std::fs::read_to_string(sums).ok()?;
    for line in raw.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let hash = parts[0].trim();
            let name = parts[1].trim_start_matches('*');
            if name.contains("tinsley-server") {
                return Some((name.to_string(), hash.to_string()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_probe_reads_current_process() {
        let pid = std::process::id();
        let info =
            winprobe::process_info(pid).expect("current process must be inspectable natively");
        assert!(!info.0.is_empty());
        assert!(info.1.is_some(), "image path should be readable");
        assert!(info.2.unwrap_or(0) > 0, "creation time should be readable");
        let m = winprobe::process_metrics(pid).expect("metrics for current process");
        assert!(m.memory_mb.unwrap_or(0.0) > 0.0);
        assert!(m.uptime_s.unwrap_or(0.0) > 0.0);
    }

    #[test]
    fn native_port_table_matches_echo_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().unwrap().port();
        let table = winprobe::ports_pids();
        let pid = table.get(&port).copied();
        assert_eq!(
            pid,
            Some(std::process::id()),
            "listener port should map to this PID"
        );
    }

    #[test]
    fn native_ownership_rejects_unrelated_binary() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cfg = Config::test(
            &root.join("data"),
            &root.join("data/blueprint-test-tmp"),
            &root.join("crates/tinsley-blueprint/web/dist"),
            &root,
        );
        let pid = std::process::id();
        let info = process_info_sync(pid);
        let res = verify_pid_ownership(&cfg, ServiceId::GameGateway, pid, &info);
        assert!(
            res.is_err(),
            "blueprint binary must not own game service PID"
        );
    }

    fn process_info_sync(pid: u32) -> ProcInfo {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(process_info(pid)).expect("process info")
    }
}

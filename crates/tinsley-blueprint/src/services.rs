//! Service health probes, PID ownership checks and controlled process control.

use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, read_json};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;

#[derive(Clone, Debug, Serialize)]
pub struct ServiceStatus {
    pub id: String,
    pub label: String,
    pub port: u16,
    pub healthy: bool,
    pub pid: Option<u32>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemMetrics {
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<f64>,
    pub process_uptime_s: Option<f64>,
}

pub async fn tcp_open(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let addr = format!("127.0.0.1:{port}");
    match tokio::time::timeout(Duration::from_millis(250), TcpStream::connect(&addr)).await {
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
    match tokio::time::timeout(Duration::from_millis(700), fut).await {
        Ok(Some(v)) => v,
        _ => false,
    }
}

fn run_ps(script: &str) -> Option<String> {
    #[cfg(not(windows))]
    {
        let _ = script;
        None
    }
    #[cfg(windows)]
    {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

pub fn ports_pids() -> std::collections::HashMap<u16, u32> {
    let mut out = std::collections::HashMap::new();
    #[cfg(windows)]
    {
        let Ok(res) = Command::new("netstat").args(["-ano"]).stdin(Stdio::null()).output() else {
            return out;
        };
        let text = String::from_utf8_lossy(&res.stdout);
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 5 || !parts[0].eq_ignore_ascii_case("TCP") {
                continue;
            }
            if !parts[3].eq_ignore_ascii_case("LISTENING") {
                continue;
            }
            let Some((_, port_s)) = parts[1].rsplit_once(':') else {
                continue;
            };
            let (Ok(port), Ok(pid)) = (port_s.parse::<u16>(), parts[4].parse::<u32>()) else {
                continue;
            };
            out.entry(port).or_insert(pid);
        }
    }
    out
}

pub async fn pid_for_port(port: u16) -> Option<u32> {
    // `netstat -ano` is an order of magnitude faster than spawning PowerShell
    // for each port and gives the same owning PID on Windows.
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
}

pub async fn process_info(pid: u32) -> Option<ProcInfo> {
    let script = format!(
        "Get-CimInstance Win32_Process -Filter \"ProcessId={pid}\" | Select-Object Name,ExecutablePath,CommandLine | ConvertTo-Json -Compress"
    );
    let s = tokio::task::spawn_blocking(move || run_ps(&script))
        .await
        .ok()??;
    serde_json::from_str::<ProcInfo>(&s).ok()
}

pub async fn system_metrics(probe: bool) -> SystemMetrics {
    if !probe {
        return SystemMetrics {
            cpu_percent: None,
            memory_mb: None,
            process_uptime_s: None,
        };
    }
    // PowerShell process inspection costs ~1s on this host; cache briefly so
    // Overview and Clockwork polling stay responsive without fabricating data.
    static CACHE: OnceLock<StdMutex<Option<(i64, SystemMetrics)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| StdMutex::new(None));
    let now0 = now_ms();
    if let Some((ts, val)) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        if now0 - ts < 5000 {
            return val;
        }
    }
    let metrics = compute_system_metrics().await;
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((now0, metrics.clone()));
    metrics
}

async fn compute_system_metrics() -> SystemMetrics {
    let script = r#"$ErrorActionPreference='SilentlyContinue'; $p = Get-Process -Name 'tinsley-server' -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1; if ($p) { try { $start=[DateTimeOffset]$p.StartTime; $cpu=[double]$p.CPU; $mem=[int64]$p.WorkingSet64; @{cpu=$cpu; mem=$mem; start_ms=$start.ToUnixTimeMilliseconds()} | ConvertTo-Json -Compress } catch { } }"#;
    let raw = tokio::task::spawn_blocking(move || run_ps(script))
        .await
        .ok()
        .flatten();
    let Some(raw) = raw else {
        return SystemMetrics {
            cpu_percent: None,
            memory_mb: None,
            process_uptime_s: None,
        };
    };
    let v: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => {
            return SystemMetrics {
                cpu_percent: None,
                memory_mb: None,
                process_uptime_s: None,
            }
        }
    };
    let start_ms = v.get("start_ms").and_then(|x| x.as_i64()).unwrap_or(0);
    let now = now_ms();
    let uptime_s = if start_ms > 0 {
        ((now - start_ms) as f64 / 1000.0).max(0.001)
    } else {
        0.0
    };
    let cpu_secs = v.get("cpu").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let cores = std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(1.0)
        .max(1.0);
    let cpu_percent = if uptime_s > 0.0 {
        Some((cpu_secs / uptime_s * 100.0 / cores).clamp(0.0, 100.0))
    } else {
        Some(0.0)
    };
    let memory_mb = v.get("mem").and_then(|x| x.as_f64()).map(|b| b / (1024.0 * 1024.0));
    SystemMetrics {
        cpu_percent,
        memory_mb,
        process_uptime_s: if start_ms > 0 { Some(uptime_s) } else { None },
    }
}

pub async fn collect_services(cfg: &Config) -> Vec<ServiceStatus> {
    let game_gate_ok = tcp_open(cfg.game_gate_port).await;
    let game_http_ok = http_server_info_ok(cfg.game_http_port).await;
    let rec_gate_ok = tcp_open(cfg.recorder_gate_port).await;
    let rec_http_ok = tcp_open(cfg.recorder_http_port).await;

    let mut out = Vec::new();
    let mut push = |id: &str, label: &str, port: u16, healthy: bool, detail_ok: String, detail_no: String| {
        out.push(ServiceStatus {
            id: id.to_string(),
            label: label.to_string(),
            port,
            healthy,
            pid: None,
            detail: if healthy { detail_ok } else { detail_no },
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
        format!("HTTP /server_info unavailable on port {}", cfg.game_http_port),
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
            if svc.healthy {
                svc.pid = pids.get(&svc.port).copied();
            }
        }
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

/// Verify that a PID belongs to the configured service binary before any kill.
pub fn verify_pid_ownership(cfg: &Config, id: ServiceId, pid: u32, info: &ProcInfo) -> Result<(), String> {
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
    let cmd = info
        .command_line
        .as_deref()
        .map(norm_path)
        .unwrap_or_default();
    if exe == bin_canon || exe == bin_norm {
        return Ok(());
    }
    if !cmd.is_empty() && (cmd.contains(&bin_canon) || cmd.contains(&bin_norm)) {
        return Ok(());
    }
    let repo = norm_path(&cfg.repo_root.to_string_lossy());
    let bin_name = bin
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !exe.is_empty() && exe.contains(&repo) && exe.ends_with(&bin_name) {
        return Ok(());
    }
    Err(format!(
        "refusing to manage PID {pid}: executable '{}' is not owned by this repository/binary ({})",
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
    Ok(Some(pid))
}

pub async fn stop_service(cfg: &Config, id: ServiceId) -> ApiResult<String> {
    let port = id.port(cfg);
    let Some(pid) = owned_pid(cfg, id).await? else {
        return Ok(format!("{} already stopped (port {} free)", id.as_str(), port));
    };
    #[cfg(windows)]
    {
        let status = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| ApiError::internal(format!("taskkill failed: {e}")))?;
        if !status.status.success() {
            let msg = String::from_utf8_lossy(&status.stderr);
            return Err(ApiError::internal(format!(
                "failed to stop {} PID {pid}: {}",
                id.as_str(),
                msg.trim()
            )));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        return Err(ApiError::internal("service control is only supported on Windows"));
    }
    for _ in 0..30 {
        if !tcp_open(port).await {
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
    let port = id.port(cfg);
    if tcp_open(port).await {
        return Err(ApiError::conflict(format!(
            "{} port {port} is already listening",
            id.as_str()
        )));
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
        cmd.creation_flags(0x0800_0000);
    }
    let child = cmd
        .spawn()
        .map_err(|e| ApiError::internal(format!("failed to start {}: {e}", id.as_str())))?;
    Ok(Some(child.id()))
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

pub fn _unused_read_json_keep() {
    let _ = read_json::<serde_json::Value>;
}

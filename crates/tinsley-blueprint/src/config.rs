//! Runtime configuration for the Blueprint backend.

use std::env;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    /// Game data directory (read-only by default; archive/dev edits write saves).
    pub data_dir: PathBuf,
    /// Blueprint private state directory.
    pub bp_dir: PathBuf,
    /// Built frontend directory.
    pub web_dist: PathBuf,
    /// Repository root (docs, git metadata, recordings, binaries).
    pub repo_root: PathBuf,
    pub game_gate_port: u16,
    pub game_http_port: u16,
    pub recorder_gate_port: u16,
    pub recorder_http_port: u16,
    pub gateway_bin: PathBuf,
    pub recorder_bin: PathBuf,
    /// Allow spawning PowerShell for CPU/memory/PID lookups.
    pub probe_system: bool,
    /// Test/bootstrap override read from TINSLEY_BLUEPRINT_OWNER_PASSWORD.
    pub bootstrap_password: Option<String>,
}

fn var(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

fn var_opt(name: &str) -> Option<String> {
    match env::var(name) {
        Ok(v) if !v.trim().is_empty() => Some(v),
        _ => None,
    }
}

impl Config {
    pub fn from_env() -> Self {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let data_dir = env::var("TINSLEY_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| cwd.join("data"));
        let bp_dir = env::var("TINSLEY_BLUEPRINT_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| data_dir.join("blueprint"));

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = env::var("TINSLEY_BLUEPRINT_REPO_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let guess = manifest_dir.join("..").join("..");
                guess.canonicalize().unwrap_or_else(|_| cwd.clone())
            });

        let web_dist = env::var("TINSLEY_BLUEPRINT_WEB_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| manifest_dir.join("web").join("dist"));
        let web_dist = if web_dist.exists() {
            web_dist
        } else {
            let alt = cwd.join("crates").join("tinsley-blueprint").join("web").join("dist");
            if alt.exists() {
                alt
            } else {
                web_dist
            }
        };

        let default_bin = repo_root
            .join("target")
            .join("release")
            .join("tinsley-server.exe");
        let gateway_bin = env::var("TINSLEY_BLUEPRINT_GATEWAY_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|_| default_bin.clone());
        let recorder_bin = env::var("TINSLEY_BLUEPRINT_RECORDER_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|_| gateway_bin.clone());

        Self {
            host: var("TINSLEY_BLUEPRINT_HOST", "127.0.0.1"),
            port: var("TINSLEY_BLUEPRINT_PORT", "8787")
                .parse()
                .unwrap_or(8787),
            data_dir,
            bp_dir,
            web_dist,
            repo_root,
            game_gate_port: var("TINSLEY_BLUEPRINT_GATE_PORT", "41000")
                .parse()
                .unwrap_or(41000),
            game_http_port: var("TINSLEY_BLUEPRINT_HTTP_PORT", "8080")
                .parse()
                .unwrap_or(8080),
            recorder_gate_port: var("TINSLEY_BLUEPRINT_RECORDER_GATE_PORT", "40000")
                .parse()
                .unwrap_or(40000),
            recorder_http_port: var("TINSLEY_BLUEPRINT_RECORDER_HTTP_PORT", "18080")
                .parse()
                .unwrap_or(18080),
            gateway_bin,
            recorder_bin,
            probe_system: var_opt("TINSLEY_BLUEPRINT_DISABLE_SYS_PROBE").is_none(),
            bootstrap_password: var_opt("TINSLEY_BLUEPRINT_OWNER_PASSWORD"),
        }
    }

    /// Configuration for tests and embedding: explicit paths, no PowerShell
    /// probes, and caller-supplied ports.
    pub fn test(data_dir: &Path, bp_dir: &Path, web_dist: &Path, repo_root: &Path) -> Self {
        let default_bin = repo_root
            .join("target")
            .join("release")
            .join("tinsley-server.exe");
        Self {
            host: "127.0.0.1".into(),
            port: 0,
            data_dir: data_dir.to_path_buf(),
            bp_dir: bp_dir.to_path_buf(),
            web_dist: web_dist.to_path_buf(),
            repo_root: repo_root.to_path_buf(),
            game_gate_port: 45991,
            game_http_port: 45992,
            recorder_gate_port: 45993,
            recorder_http_port: 45994,
            gateway_bin: default_bin.clone(),
            recorder_bin: default_bin,
            probe_system: false,
            bootstrap_password: var_opt("TINSLEY_BLUEPRINT_OWNER_PASSWORD"),
        }
    }

    pub fn mail_file(&self) -> PathBuf {
        self.data_dir.join("blueprint").join("mail.json")
    }

    pub fn enrichment_file(&self) -> PathBuf {
        self.data_dir.join("blueprint").join("catalog_enrichment.json")
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.data_dir.join("blueprint").join("assets")
    }

    pub fn checkpoints_dir(&self) -> PathBuf {
        self.data_dir.join("checkpoints")
    }
}

//! Runtime configuration, read from `TINSLEY_*` environment variables.

use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub http_host: String,
    pub http_port: u16,
    pub public_host: String,
    pub gate_host: String,
    pub gate_port: u16,
    /// Port advertised to the client in HTTP directory / role-login replies.
    /// Normally the same as gate_port; in the two-process recording setup the
    /// PS server listens on an internal port while the client-facing recorder
    /// owns this public port.
    pub public_gate_port: u16,
    pub world_id: u32,
    pub world_name: String,
    pub region: String,
    pub branch: String,
    pub tag: String,
    pub data_dir: PathBuf,
    /// Client's `Saved` folder. When set, the manifest safety guards are active.
    pub saved_dir: Option<PathBuf>,
    /// Optional file with bytes the gateway sends after the first client data.
    pub probe_file: Option<PathBuf>,
    /// When set ("host:port"), the gateway forwards every connection there and
    /// records both directions (used to observe the live handshake).
    pub gate_forward: Option<String>,
    /// Local UDP port used by the UDP relay in forward mode (the client sends
    /// UDP to the udpPort announced in the relayed server hello).
    pub udp_relay_port: u16,
    /// Target ("host:port") for relayed UDP datagrams.
    pub udp_forward: Option<String>,
    /// Recording profile ("official" or "private") selected by the desktop app.
    pub record_profile: Option<String>,
}

fn var(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

impl Config {
    pub fn from_env() -> Self {
        let saved = env::var("TINSLEY_SAVED_DIR").unwrap_or_default();
        let saved_dir = if saved.is_empty() {
            None
        } else {
            Some(PathBuf::from(saved))
        };
        let gate_port: u16 = var("TINSLEY_GATE_PORT", "40000").parse().unwrap_or(40000);
        let public_gate_port: u16 = var("TINSLEY_PUBLIC_GATE_PORT", &gate_port.to_string())
            .parse()
            .unwrap_or(gate_port);
        Self {
            http_host: var("TINSLEY_HTTP_HOST", "127.0.0.1"),
            http_port: var("TINSLEY_HTTP_PORT", "8080").parse().unwrap_or(8080),
            public_host: var("TINSLEY_PUBLIC_HOST", "127.0.0.1"),
            gate_host: var("TINSLEY_GATE_HOST", "127.0.0.1"),
            gate_port,
            public_gate_port,
            world_id: var("TINSLEY_WORLD_ID", "976").parse().unwrap_or(976),
            world_name: var("TINSLEY_WORLD_NAME", "Tinsley"),
            region: var("TINSLEY_REGION", "ASIA"),
            branch: var("TINSLEY_BRANCH", "1.0"),
            tag: var("TINSLEY_TAG", "Release"),
            data_dir: PathBuf::from(var("TINSLEY_DATA_DIR", "data")),
            saved_dir,
            probe_file: match var("TINSLEY_PROBE_FILE", "") {
                s if s.is_empty() => None,
                s => Some(PathBuf::from(s)),
            },
            gate_forward: match var("TINSLEY_GATE_FORWARD", "") {
                s if s.is_empty() => None,
                s => Some(s),
            },
            udp_relay_port: var("TINSLEY_UDP_RELAY_PORT", "30048").parse().unwrap_or(30048),
            udp_forward: match var("TINSLEY_UDP_FORWARD", "") {
                s if s.is_empty() => None,
                s => Some(s),
            },
            record_profile: match var("TINSLEY_RECORD_PROFILE", "") {
                s if s.is_empty() => None,
                s => Some(s),
            },
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.public_host, self.http_port)
    }
}

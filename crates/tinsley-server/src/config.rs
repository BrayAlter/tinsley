//! Runtime configuration, read from `TINSLEY_*` environment variables.
//!
//! G2 adds an explicitly gated, isolated PostgreSQL account-foundation mode
//! (`TINSLEY_STORAGE_MODE=postgres` AND `TINSLEY_ENABLE_G2_ACCOUNT_DB=1` AND
//! `TINSLEY_DATABASE_URL`). The default remains `StorageMode::File` with the
//! exact previous behavior; a partial or invalid database gate fails startup
//! with a clear error and never falls back to file mode. Database URLs are
//! wrapped in [`SecretUrl`] so `Debug` output can never leak credentials.

use std::env;
use std::fmt;
use std::net::IpAddr;
use std::path::PathBuf;

use tinsley_store::SecondLoginPolicy;

/// Persistence mode for account authentication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageMode {
    /// Legacy behavior: file-backed sessions, no database connection.
    File,
    /// G2 isolated account-foundation mode: PostgreSQL account login/session
    /// leases in addition to the existing file-backed gameplay state.
    Postgres,
}

/// A connection string that must never appear in logs or `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretUrl(String);

impl SecretUrl {
    pub fn new(value: String) -> Self {
        SecretUrl(value)
    }

    /// Access the raw value for connecting to the store. Never log the result.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for SecretUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted>")
    }
}

/// Validated database-mode startup gate.
#[derive(Clone)]
pub struct DatabaseGate {
    pub url: SecretUrl,
    pub second_login_policy: SecondLoginPolicy,
    pub lease_secs: i64,
    pub account_api_host: String,
    pub account_api_port: Option<u16>,
}

impl fmt::Debug for DatabaseGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatabaseGate")
            .field("url", &self.url)
            .field("second_login_policy", &self.second_login_policy)
            .field("lease_secs", &self.lease_secs)
            .field("account_api_host", &self.account_api_host)
            .field("account_api_port", &self.account_api_port)
            .finish()
    }
}

pub const DEFAULT_LEASE_SECS: i64 = 300;
pub const MAX_LEASE_SECS: i64 = 86_400;
pub const DEFAULT_ACCOUNT_API_HOST: &str = "127.0.0.1";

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
    /// Selected storage mode (`TINSLEY_STORAGE_MODE`, default `file`).
    pub storage_mode: StorageMode,
    /// Explicit isolation gate for the G2 account database
    /// (`TINSLEY_ENABLE_G2_ACCOUNT_DB=1`).
    pub enable_g2_account_db: bool,
    /// Server-role database URL (`TINSLEY_DATABASE_URL`). Redacted in Debug.
    pub database_url: Option<SecretUrl>,
    /// Second-login behavior while a lease is active
    /// (`TINSLEY_SECOND_LOGIN_POLICY=takeover|reject`, default `takeover`).
    pub second_login_policy: SecondLoginPolicy,
    /// Session lease duration in seconds (`TINSLEY_LEASE_SECS`, 1..=86400).
    pub lease_secs: i64,
    /// Loopback host for the account HTTP API (default `127.0.0.1`).
    pub account_api_host: String,
    /// Optional port for the account HTTP API (`TINSLEY_ACCOUNT_API_PORT`).
    pub account_api_port: Option<u16>,
}

fn var(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

impl Config {
    /// Read configuration from the process environment. Returns a clear error
    /// for invalid values or an incomplete database gate.
    pub fn from_env() -> Result<Self, String> {
        Self::from_env_source(|name| env::var(name).ok())
    }

    /// Testable configuration parser with an injected variable source.
    pub(crate) fn from_env_source<F>(get: F) -> Result<Self, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let var = |name: &str, default: &str| get(name).unwrap_or_else(|| default.to_string());

        let saved = get("TINSLEY_SAVED_DIR").unwrap_or_default();
        let saved_dir = if saved.is_empty() {
            None
        } else {
            Some(PathBuf::from(saved))
        };
        let gate_port: u16 = var("TINSLEY_GATE_PORT", "40000").parse().unwrap_or(40000);
        let public_gate_port: u16 = var("TINSLEY_PUBLIC_GATE_PORT", &gate_port.to_string())
            .parse()
            .unwrap_or(gate_port);

        let storage_raw = get("TINSLEY_STORAGE_MODE").unwrap_or_default();
        let storage_mode = match storage_raw.trim().to_ascii_lowercase().as_str() {
            "" | "file" => StorageMode::File,
            "postgres" => StorageMode::Postgres,
            other => {
                return Err(format!(
                    "TINSLEY_STORAGE_MODE must be 'file' or 'postgres' (got '{other}')"
                ))
            }
        };

        let enable_raw = get("TINSLEY_ENABLE_G2_ACCOUNT_DB").unwrap_or_default();
        let enable_g2_account_db = match enable_raw.trim() {
            "" | "0" => false,
            "1" => true,
            other => {
                return Err(format!(
                    "TINSLEY_ENABLE_G2_ACCOUNT_DB must be '1' when set (got '{other}')"
                ))
            }
        };

        let database_url = get("TINSLEY_DATABASE_URL")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(SecretUrl::new);

        let policy_raw = get("TINSLEY_SECOND_LOGIN_POLICY").unwrap_or_default();
        let second_login_policy = match policy_raw.trim().to_ascii_lowercase().as_str() {
            "" | "takeover" => SecondLoginPolicy::Takeover,
            "reject" => SecondLoginPolicy::Reject,
            other => {
                return Err(format!(
                    "TINSLEY_SECOND_LOGIN_POLICY must be 'takeover' or 'reject' (got '{other}')"
                ))
            }
        };

        let lease_raw = get("TINSLEY_LEASE_SECS").unwrap_or_default();
        let lease_secs = if lease_raw.trim().is_empty() {
            DEFAULT_LEASE_SECS
        } else {
            let parsed: i64 = lease_raw.trim().parse().map_err(|_| {
                format!(
                    "TINSLEY_LEASE_SECS must be an integer in 1..={MAX_LEASE_SECS} (got '{lease_raw}')"
                )
            })?;
            if !(1..=MAX_LEASE_SECS).contains(&parsed) {
                return Err(format!(
                    "TINSLEY_LEASE_SECS must be in 1..={MAX_LEASE_SECS} (got {parsed})"
                ));
            }
            parsed
        };

        let account_api_port = match get("TINSLEY_ACCOUNT_API_PORT") {
            Some(raw) if !raw.trim().is_empty() => {
                let port: u16 = raw.trim().parse().map_err(|_| {
                    "TINSLEY_ACCOUNT_API_PORT must be an integer in 1..=65535".to_string()
                })?;
                if port == 0 {
                    return Err("TINSLEY_ACCOUNT_API_PORT must be in 1..=65535 (got 0)".into());
                }
                Some(port)
            }
            _ => None,
        };

        let account_api_host = match get("TINSLEY_ACCOUNT_API_HOST") {
            Some(host) if !host.trim().is_empty() => host.trim().to_string(),
            _ => DEFAULT_ACCOUNT_API_HOST.to_string(),
        };

        Ok(Self {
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
            storage_mode,
            enable_g2_account_db,
            database_url,
            second_login_policy,
            lease_secs,
            account_api_host,
            account_api_port,
        })
    }

    /// Validate the database-mode startup gate.
    ///
    /// - `StorageMode::File` returns `Ok(None)` and preserves legacy behavior.
    /// - `StorageMode::Postgres` requires `TINSLEY_ENABLE_G2_ACCOUNT_DB=1` and
    ///   a non-empty `TINSLEY_DATABASE_URL`; a missing gate or URL is an error
    ///   with no file fallback.
    /// - Setting the DB enable flag or the account API port without postgres
    ///   mode is rejected instead of silently ignored.
    /// - The account API host must be loopback when the API is enabled.
    pub fn database_gate(&self) -> Result<Option<DatabaseGate>, String> {
        match self.storage_mode {
            StorageMode::File => {
                if self.enable_g2_account_db {
                    return Err(
                        "TINSLEY_ENABLE_G2_ACCOUNT_DB=1 requires TINSLEY_STORAGE_MODE=postgres \
                         (isolated G2 account DB mode only; refusing to start in file mode)"
                            .into(),
                    );
                }
                if self.account_api_port.is_some() {
                    return Err(
                        "TINSLEY_ACCOUNT_API_PORT requires TINSLEY_STORAGE_MODE=postgres \
                         (account API is only available in the gated G2 database mode)"
                            .into(),
                    );
                }
                Ok(None)
            }
            StorageMode::Postgres => {
                if !self.enable_g2_account_db {
                    return Err(
                        "TINSLEY_STORAGE_MODE=postgres requires TINSLEY_ENABLE_G2_ACCOUNT_DB=1 \
                         (isolated G2 account DB gate; refusing to start, no file fallback)"
                            .into(),
                    );
                }
                let Some(url) = self.database_url.as_ref() else {
                    return Err(
                        "TINSLEY_STORAGE_MODE=postgres requires TINSLEY_DATABASE_URL \
                         (refusing to start, no file fallback)"
                            .into(),
                    );
                };
                if url.is_empty() {
                    return Err(
                        "TINSLEY_STORAGE_MODE=postgres requires a non-empty TINSLEY_DATABASE_URL \
                         (refusing to start, no file fallback)"
                            .into(),
                    );
                }
                if self.account_api_port.is_some() && !is_loopback_host(&self.account_api_host) {
                    return Err(format!(
                        "TINSLEY_ACCOUNT_API_HOST='{}' is not a loopback address; the account API \
                         only binds loopback (127.0.0.1/::1)",
                        self.account_api_host
                    ));
                }
                Ok(Some(DatabaseGate {
                    url: url.clone(),
                    second_login_policy: self.second_login_policy,
                    lease_secs: self.lease_secs,
                    account_api_host: self.account_api_host.clone(),
                    account_api_port: self.account_api_port,
                }))
            }
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.public_host, self.http_port)
    }
}

/// True when `host` is a loopback literal or `localhost`.
pub fn is_loopback_host(host: &str) -> bool {
    let host = host.trim();
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_from(pairs: &[(&str, &str)]) -> Result<Config, String> {
        let map: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_env_source(|name| map.get(name).cloned())
    }

    #[test]
    fn file_mode_is_default_and_unchanged() {
        let cfg = cfg_from(&[]).unwrap();
        assert_eq!(cfg.storage_mode, StorageMode::File);
        assert!(!cfg.enable_g2_account_db);
        assert!(cfg.database_url.is_none());
        assert_eq!(cfg.second_login_policy, SecondLoginPolicy::Takeover);
        assert_eq!(cfg.lease_secs, DEFAULT_LEASE_SECS);
        assert!(cfg.database_gate().unwrap().is_none());
    }

    #[test]
    fn postgres_requires_all_gates_and_url() {
        let missing_gate = cfg_from(&[("TINSLEY_STORAGE_MODE", "postgres")]).unwrap();
        let err = missing_gate.database_gate().unwrap_err();
        assert!(err.contains("TINSLEY_ENABLE_G2_ACCOUNT_DB=1"), "{err}");

        let missing_url = cfg_from(&[
            ("TINSLEY_STORAGE_MODE", "postgres"),
            ("TINSLEY_ENABLE_G2_ACCOUNT_DB", "1"),
        ])
        .unwrap();
        let err = missing_url.database_gate().unwrap_err();
        assert!(err.contains("TINSLEY_DATABASE_URL"), "{err}");

        let ok = cfg_from(&[
            ("TINSLEY_STORAGE_MODE", "postgres"),
            ("TINSLEY_ENABLE_G2_ACCOUNT_DB", "1"),
            ("TINSLEY_DATABASE_URL", "postgresql://user:secret@127.0.0.1:55432/db"),
        ])
        .unwrap();
        let gate = ok.database_gate().unwrap().expect("gate");
        assert_eq!(gate.lease_secs, DEFAULT_LEASE_SECS);
        // Debug output must never contain the URL or password.
        let debug = format!("{:?} {:?}", ok, gate);
        assert!(!debug.contains("secret"), "{debug}");
        assert!(!debug.contains("postgresql://"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");
    }

    #[test]
    fn explicit_gate_without_postgres_mode_is_rejected() {
        let cfg = cfg_from(&[("TINSLEY_ENABLE_G2_ACCOUNT_DB", "1")]).unwrap();
        assert!(cfg.database_gate().is_err());
        let cfg = cfg_from(&[("TINSLEY_ACCOUNT_API_PORT", "18081")]).unwrap();
        assert!(cfg.database_gate().is_err());
    }

    #[test]
    fn lease_secs_bounds_and_policy_parsing() {
        let cfg = cfg_from(&[
            ("TINSLEY_STORAGE_MODE", "postgres"),
            ("TINSLEY_ENABLE_G2_ACCOUNT_DB", "1"),
            ("TINSLEY_DATABASE_URL", "postgresql://x@127.0.0.1/db"),
            ("TINSLEY_LEASE_SECS", "1"),
            ("TINSLEY_SECOND_LOGIN_POLICY", "reject"),
        ])
        .unwrap();
        assert_eq!(cfg.lease_secs, 1);
        assert_eq!(cfg.second_login_policy, SecondLoginPolicy::Reject);

        for bad in ["0", "86401", "abc", "-5"] {
            let r = cfg_from(&[("TINSLEY_LEASE_SECS", bad)]);
            assert!(r.is_err(), "lease {bad} must be rejected");
        }
        let r = cfg_from(&[("TINSLEY_SECOND_LOGIN_POLICY", "steal")]);
        assert!(r.is_err());
        let r = cfg_from(&[("TINSLEY_STORAGE_MODE", "sqlite")]);
        assert!(r.is_err());
    }

    #[test]
    fn account_api_host_must_be_loopback() {
        let base = [
            ("TINSLEY_STORAGE_MODE", "postgres"),
            ("TINSLEY_ENABLE_G2_ACCOUNT_DB", "1"),
            ("TINSLEY_DATABASE_URL", "postgresql://x@127.0.0.1/db"),
            ("TINSLEY_ACCOUNT_API_PORT", "18081"),
        ];
        let mut ok = base.to_vec();
        ok.push(("TINSLEY_ACCOUNT_API_HOST", "127.0.0.1"));
        assert!(cfg_from(&ok).unwrap().database_gate().unwrap().is_some());

        let mut bad = base.to_vec();
        bad.push(("TINSLEY_ACCOUNT_API_HOST", "0.0.0.0"));
        let err = cfg_from(&bad).unwrap().database_gate().unwrap_err();
        assert!(err.contains("loopback"), "{err}");

        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("::1"));
        assert!(!is_loopback_host("192.168.1.10"));
    }
}

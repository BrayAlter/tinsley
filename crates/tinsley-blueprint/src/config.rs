//! Runtime configuration for the Blueprint backend.

use std::env;
use std::path::{Path, PathBuf};

/// Explicit runtime environment. Never inferred from ports; configured only
/// through `TINSLEY_BLUEPRINT_ENVIRONMENT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    Isolated,
    Staging,
    Live,
}

impl Environment {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "isolated" => Some(Self::Isolated),
            "staging" => Some(Self::Staging),
            "live" => Some(Self::Live),
            _ => None,
        }
    }

    /// Resolve a raw value (case-insensitive) to an environment. Missing/empty
    /// values default to isolated; invalid values fall back to isolated and
    /// return the offending raw value so the caller can warn.
    pub fn resolve(raw: Option<&str>) -> (Self, Option<String>) {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None => (Self::Isolated, None),
            Some(value) => match Self::parse(value) {
                Some(env) => (env, None),
                None => (Self::Isolated, Some(value.to_string())),
            },
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            Self::Isolated => "isolated",
            Self::Staging => "staging",
            Self::Live => "live",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Isolated => "Isolated development",
            Self::Staging => "Staging",
            Self::Live => "Live Tinsley",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Isolated => "Staged data and isolated services; no live player impact.",
            Self::Staging => "Pre-release validation environment; not the live Tinsley service.",
            Self::Live => "Live Tinsley service; changes affect live players and data.",
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(self, Self::Live)
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id(),
            "label": self.label(),
            "description": self.description(),
            "is_live": self.is_live(),
        })
    }
}

/// Explicit Blueprint database-mode gate configuration.
///
/// Default (disabled) behavior is unchanged file mode. Database mode requires
/// `TINSLEY_BLUEPRINT_DB_MODE=1` plus a `TINSLEY_BLUEPRINT_DATABASE_URL` that
/// uses the least-privilege `tinsley_blueprint` role. Account UI mutations
/// additionally require a loopback server account API URL and a scoped service
/// token. URLs and tokens are never printed in `Debug` output or logs.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct DbModeConfig {
    pub enabled: bool,
    pub database_url: Option<String>,
    pub account_api_url: Option<String>,
    pub service_token: Option<String>,
}

impl std::fmt::Debug for DbModeConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbModeConfig")
            .field("enabled", &self.enabled)
            .field("database_url", &self.database_url.as_ref().map(|_| "<redacted>"))
            .field("account_api_url", &self.account_api_url)
            .field("service_token", &self.service_token.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl DbModeConfig {
    /// Build and validate the database gate from raw environment values.
    /// Pure function so gate tests do not mutate process environment.
    pub fn from_raw(
        mode: Option<&str>,
        database_url: Option<&str>,
        account_api_url: Option<&str>,
        service_token: Option<&str>,
    ) -> Result<Self, String> {
        let mode = mode.map(str::trim).filter(|s| !s.is_empty());
        let database_url = database_url.map(str::trim).filter(|s| !s.is_empty());
        let account_api_url = account_api_url.map(str::trim).filter(|s| !s.is_empty());
        let service_token = service_token.map(str::trim).filter(|s| !s.is_empty());
        let any_db_setting =
            database_url.is_some() || account_api_url.is_some() || service_token.is_some();
        let Some(mode) = mode else {
            if any_db_setting {
                return Err(
                    "TINSLEY_BLUEPRINT_DB_MODE must be set to 1 when database-mode settings are provided; refusing to start (no silent file-mode fallback)".into(),
                );
            }
            return Ok(Self::default());
        };
        if mode != "1" {
            return Err(
                "invalid TINSLEY_BLUEPRINT_DB_MODE value (only '1' enables database mode; unset/empty keeps default file mode)".into(),
            );
        }
        let Some(database_url) = database_url else {
            return Err(
                "TINSLEY_BLUEPRINT_DB_MODE=1 requires TINSLEY_BLUEPRINT_DATABASE_URL for the tinsley_blueprint role; refusing to start (no silent file-mode fallback)".into(),
            );
        };
        Self::validate_database_url(database_url)?;
        if let Some(url) = account_api_url {
            Self::validate_account_api_url(url)?;
        }
        if let Some(token) = service_token {
            if account_api_url.is_none() {
                return Err(
                    "TINSLEY_SERVER_SERVICE_TOKEN is set without TINSLEY_SERVER_ACCOUNT_API_URL; refusing to start with an unusable account-API gate".into(),
                );
            }
            if token.len() > 512 || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
                return Err("TINSLEY_SERVER_SERVICE_TOKEN is invalid; refusing to start".into());
            }
        }
        Ok(Self {
            enabled: true,
            database_url: Some(database_url.to_string()),
            account_api_url: account_api_url.map(|s| s.trim_end_matches('/').to_string()),
            service_token: service_token.map(|s| s.to_string()),
        })
    }

    /// Validate that a database URL is a shell-free PostgreSQL URL using the
    /// `tinsley_blueprint` role. The URL is never echoed in errors.
    pub fn validate_database_url(url: &str) -> Result<(), String> {
        if url.len() > 4096 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("TINSLEY_BLUEPRINT_DATABASE_URL is malformed; refusing to start".into());
        }
        let rest = url
            .strip_prefix("postgresql://")
            .or_else(|| url.strip_prefix("postgres://"))
            .ok_or_else(|| {
                "TINSLEY_BLUEPRINT_DATABASE_URL must be a postgresql:// URL; refusing to start".to_string()
            })?;
        let authority = rest.split(['/', '?']).next().unwrap_or("");
        let userinfo = authority
            .rsplit_once('@')
            .map(|(u, _)| u)
            .ok_or_else(|| {
                "TINSLEY_BLUEPRINT_DATABASE_URL must include credentials for the tinsley_blueprint role; refusing to start".to_string()
            })?;
        let user = userinfo.split(':').next().unwrap_or("");
        if user != "tinsley_blueprint" {
            return Err(
                "TINSLEY_BLUEPRINT_DATABASE_URL must use the least-privilege tinsley_blueprint role; refusing to start".into(),
            );
        }
        if rest
            .split(['/', '?'])
            .nth(1)
            .map(|p| p.is_empty())
            .unwrap_or(true)
        {
            return Err("TINSLEY_BLUEPRINT_DATABASE_URL must include the database name; refusing to start".into());
        }
        Ok(())
    }

    /// Validate that the optional server account API URL is loopback HTTP(S).
    pub fn validate_account_api_url(url: &str) -> Result<(), String> {
        if url.len() > 512 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("TINSLEY_SERVER_ACCOUNT_API_URL is malformed; refusing to start".into());
        }
        let rest = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("https://"))
            .ok_or_else(|| {
                "TINSLEY_SERVER_ACCOUNT_API_URL must be an http(s):// loopback URL; refusing to start".to_string()
            })?;
        if rest.contains('@') {
            return Err("TINSLEY_SERVER_ACCOUNT_API_URL must not contain credentials; refusing to start".into());
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = if let Some(stripped) = authority.strip_prefix('[') {
            stripped.split(']').next().unwrap_or("")
        } else {
            authority.split(':').next().unwrap_or("")
        };
        let loopback = host.eq_ignore_ascii_case("localhost")
            || host == "127.0.0.1"
            || host == "::1";
        if !loopback || host.is_empty() {
            return Err(
                "TINSLEY_SERVER_ACCOUNT_API_URL must be a loopback address (127.0.0.1, localhost or [::1]); refusing to start".into(),
            );
        }
        if let Some((_, port)) = authority.rsplit_once(':') {
            if !port.is_empty() && port.parse::<u16>().is_err() {
                return Err("TINSLEY_SERVER_ACCOUNT_API_URL has an invalid port; refusing to start".into());
            }
        }
        Ok(())
    }

    /// Test/embedding helper: build an enabled configuration programmatically.
    pub fn enabled_for_test(
        database_url: &str,
        account_api_url: Option<&str>,
        service_token: Option<&str>,
    ) -> Result<Self, String> {
        Self::from_raw(
            Some("1"),
            Some(database_url),
            account_api_url,
            service_token,
        )
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub environment: Environment,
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
    /// Explicit database-mode gate (disabled by default; default file mode unchanged).
    pub db: DbModeConfig,
    /// Account UUIDs that database-mode account mutations must never target.
    /// Always includes the protected owner account; extra UUIDs can be added
    /// through `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS` (comma-separated).
    pub protected_account_ids: Vec<String>,
}

/// Owner account UUID that database-mode account mutations must never modify.
pub const DEFAULT_PROTECTED_ACCOUNT_ID: &str = "<SESSION01_ACCOUNT_UUID>";

fn parse_protected_account_ids(raw: Option<&str>) -> Vec<String> {
    let mut ids = vec![DEFAULT_PROTECTED_ACCOUNT_ID.to_string()];
    for part in raw.unwrap_or("").split(',') {
        let v = part.trim().to_ascii_lowercase();
        if v.is_empty() || v.len() > 64 || v.chars().any(|c| !c.is_ascii_hexdigit() && c != '-') {
            continue;
        }
        if !ids.contains(&v) {
            ids.push(v);
        }
    }
    ids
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
    /// Single canonical directory for files shared with the game server
    /// (`mail.json`, `mail_deliveries.json`, `welcome_mail.json`,
    /// `welcome_deliveries.json`, `welcome_test_history.json`,
    /// `reward_policy.json`, `economy_profiles.json`, `economy_active.json`,
    /// `sessions.json` and shared catalog/enrichment/metadata/assets). This is
    /// always `<data_dir>/blueprint`, the directory the game server reads.
    pub fn shared_dir(&self) -> PathBuf {
        self.data_dir.join("blueprint")
    }

    /// Resolve a shared Blueprint file under the canonical shared directory.
    pub fn shared_path(&self, name: impl AsRef<Path>) -> PathBuf {
        self.shared_dir().join(name)
    }

    /// Resolve `bp_dir` for runtime startup. Shared state must live in
    /// `<data_dir>/blueprint`; an explicit `TINSLEY_BLUEPRINT_DATA_DIR` that
    /// points anywhere else is rejected so the Blueprint private-state paths
    /// and shared game-server paths cannot silently diverge.
    pub fn resolve_bp_dir(data_dir: &Path, configured: Option<&str>) -> Result<PathBuf, String> {
        let canonical = data_dir.join("blueprint");
        if let Some(raw) = configured.map(str::trim).filter(|s| !s.is_empty()) {
            let configured_path = PathBuf::from(raw);
            if !paths_refer_to_same_dir(&configured_path, &canonical) {
                return Err(format!(
                    "TINSLEY_BLUEPRINT_DATA_DIR ({}) must resolve to the shared Blueprint directory {}; refusing to start with mismatched shared/private paths",
                    configured_path.display(),
                    canonical.display()
                ));
            }
        }
        Ok(canonical)
    }

    /// Fallible runtime configuration loader used by startup so a mismatched
    /// shared path configuration fails closed with a clear message.
    pub fn try_from_env() -> Result<Self, String> {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let data_dir = env::var("TINSLEY_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| cwd.join("data"));
        let bp_raw = env::var("TINSLEY_BLUEPRINT_DATA_DIR").ok();
        let bp_dir = Self::resolve_bp_dir(&data_dir, bp_raw.as_deref())?;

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

        let (environment, invalid_environment) = Environment::resolve(
            env::var("TINSLEY_BLUEPRINT_ENVIRONMENT").ok().as_deref(),
        );
        if let Some(raw) = invalid_environment {
            tracing::warn!(
                value = %raw,
                "invalid TINSLEY_BLUEPRINT_ENVIRONMENT (expected isolated|staging|live); falling back to isolated"
            );
        }

        let mode_raw = env::var("TINSLEY_BLUEPRINT_DB_MODE").ok();
        let db_url_raw = env::var("TINSLEY_BLUEPRINT_DATABASE_URL").ok();
        let account_api_raw = env::var("TINSLEY_SERVER_ACCOUNT_API_URL").ok();
        let token_raw = env::var("TINSLEY_SERVER_SERVICE_TOKEN").ok();
        let db = DbModeConfig::from_raw(
            mode_raw.as_deref(),
            db_url_raw.as_deref(),
            account_api_raw.as_deref(),
            token_raw.as_deref(),
        )?;
        if db.enabled && environment == Environment::Live {
            return Err(
                "Blueprint database mode is isolated-development only and refuses TINSLEY_BLUEPRINT_ENVIRONMENT=live".into(),
            );
        }

        Ok(Self {
            environment,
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
            db,
            protected_account_ids: parse_protected_account_ids(
                var_opt("TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS").as_deref(),
            ),
        })
    }

    /// True when database-mode account mutations must refuse this account id.
    pub fn is_protected_account(&self, account_id: &str) -> bool {
        let id = account_id.trim().to_ascii_lowercase();
        !id.is_empty() && self.protected_account_ids.iter().any(|p| p == &id)
    }

    pub fn from_env() -> Self {
        Self::try_from_env().unwrap_or_else(|e| panic!("blueprint configuration error: {e}"))
    }

    /// Configuration for tests and embedding: explicit paths, no PowerShell
    /// probes, and caller-supplied ports.
    pub fn test(data_dir: &Path, bp_dir: &Path, web_dist: &Path, repo_root: &Path) -> Self {
        let default_bin = repo_root
            .join("target")
            .join("release")
            .join("tinsley-server.exe");
        Self {
            environment: Environment::Isolated,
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
            db: DbModeConfig::default(),
            protected_account_ids: vec![DEFAULT_PROTECTED_ACCOUNT_ID.to_string()],
        }
    }

    pub fn mail_file(&self) -> PathBuf {
        self.shared_path("mail.json")
    }

    pub fn enrichment_file(&self) -> PathBuf {
        self.shared_path("catalog_enrichment.json")
    }

    pub fn metadata_file(&self) -> PathBuf {
        self.shared_path("metadata.json")
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.shared_path("assets")
    }

    pub fn brand_dir(&self) -> PathBuf {
        self.shared_path("brand")
    }

    pub fn checkpoints_dir(&self) -> PathBuf {
        self.data_dir.join("checkpoints")
    }
}

fn paths_refer_to_same_dir(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (a.canonicalize(), b.canonicalize()) {
        return ca == cb;
    }
    let norm = |p: &Path| -> PathBuf {
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(p)
        };
        let mut out = PathBuf::new();
        for c in abs.components() {
            use std::path::Component;
            match c {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !out.pop() {
                        out.push("..");
                    }
                }
                other => out.push(other.as_os_str()),
            }
        }
        out
    };
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_parse_is_case_insensitive_with_isolated_default() {
        assert_eq!(Environment::parse("isolated"), Some(Environment::Isolated));
        assert_eq!(Environment::parse("ISOLATED"), Some(Environment::Isolated));
        assert_eq!(Environment::parse(" Staging "), Some(Environment::Staging));
        assert_eq!(Environment::parse("LiVe"), Some(Environment::Live));
        assert_eq!(Environment::parse("prod"), None);
        assert_eq!(Environment::resolve(None), (Environment::Isolated, None));
        assert_eq!(Environment::resolve(Some("")), (Environment::Isolated, None));
        assert_eq!(
            Environment::resolve(Some("nonsense")),
            (Environment::Isolated, Some("nonsense".to_string()))
        );
        assert_eq!(Environment::resolve(Some("LIVE")), (Environment::Live, None));
    }

    #[test]
    fn environment_labels_descriptions_and_json_are_explicit() {
        let isolated = Environment::Isolated;
        assert_eq!(isolated.id(), "isolated");
        assert_eq!(isolated.label(), "Isolated development");
        assert!(!isolated.is_live());
        let v = isolated.to_json();
        assert_eq!(v["id"], "isolated");
        assert_eq!(v["label"], "Isolated development");
        assert_eq!(v["is_live"], false);
        assert!(v["description"].as_str().unwrap().contains("no live player impact"));

        let staging = Environment::Staging;
        assert_eq!(staging.id(), "staging");
        assert_eq!(staging.label(), "Staging");
        assert!(!staging.is_live());

        let live = Environment::Live;
        assert_eq!(live.id(), "live");
        assert_eq!(live.label(), "Live Tinsley");
        assert!(live.is_live());
        assert_eq!(live.to_json()["is_live"], true);
    }

    #[test]
    fn database_mode_gate_is_explicit_and_fails_closed() {
        // Default: no DB vars => file mode unchanged.
        let disabled = DbModeConfig::from_raw(None, None, None, None).unwrap();
        assert!(!disabled.enabled);
        assert_eq!(disabled, DbModeConfig::default());

        // Any DB setting without explicit mode=1 fails closed (no silent fallback).
        let err = DbModeConfig::from_raw(
            None,
            Some("postgresql://tinsley_blueprint:pw@127.0.0.1:55432/tinsley_dev"),
            None,
            None,
        )
        .unwrap_err();
        assert!(err.contains("TINSLEY_BLUEPRINT_DB_MODE"), "{err}");
        let err = DbModeConfig::from_raw(None, None, Some("http://127.0.0.1:18081"), None)
            .unwrap_err();
        assert!(err.contains("no silent file-mode fallback"), "{err}");

        // Invalid mode values fail closed.
        assert!(DbModeConfig::from_raw(Some("0"), None, None, None).is_err());
        assert!(DbModeConfig::from_raw(Some("true"), None, None, None).is_err());

        // Missing URL or wrong role fails closed.
        assert!(DbModeConfig::from_raw(Some("1"), None, None, None).is_err());
        let wrong_role = DbModeConfig::from_raw(
            Some("1"),
            Some("postgresql://tinsley_server:pw@127.0.0.1:55432/tinsley_dev"),
            None,
            None,
        )
        .unwrap_err();
        assert!(wrong_role.contains("tinsley_blueprint"), "{wrong_role}");
        assert!(
            DbModeConfig::from_raw(Some("1"), Some("mysql://tinsley_blueprint:pw@h/db"), None, None)
                .is_err()
        );
        assert!(DbModeConfig::from_raw(
            Some("1"),
            Some("postgresql://tinsley_blueprint:pw@127.0.0.1:55432/"),
            None,
            None
        )
        .is_err());

        // Account API URL must be loopback http(s), token requires URL.
        assert!(DbModeConfig::from_raw(
            Some("1"),
            Some("postgresql://tinsley_blueprint:pw@127.0.0.1:55432/tinsley_dev"),
            Some("http://10.0.0.5:18081"),
            None
        )
        .is_err());
        assert!(DbModeConfig::from_raw(
            Some("1"),
            Some("postgresql://tinsley_blueprint:pw@127.0.0.1:55432/tinsley_dev"),
            Some("http://user:pw@127.0.0.1:18081"),
            None
        )
        .is_err());
        assert!(DbModeConfig::from_raw(
            Some("1"),
            Some("postgresql://tinsley_blueprint:pw@127.0.0.1:55432/tinsley_dev"),
            None,
            Some("tsvc_secret")
        )
        .is_err());

        // Valid explicit gate with loopback account API.
        let valid = DbModeConfig::from_raw(
            Some(" 1 "),
            Some("postgresql://tinsley_blueprint:secretpw@127.0.0.1:55432/tinsley_dev?sslmode=disable"),
            Some("http://localhost:18081/"),
            Some("tsvc_secret_token"),
        )
        .unwrap();
        assert!(valid.enabled);
        assert_eq!(
            valid.account_api_url.as_deref(),
            Some("http://localhost:18081")
        );
        // Debug output never leaks URL credentials or tokens.
        let shown = format!("{valid:?}");
        assert!(!shown.contains("secretpw"), "{shown}");
        assert!(!shown.contains("tinsley_blueprint:secretpw"), "{shown}");
        assert!(!shown.contains("tsvc_secret_token"), "{shown}");
        assert!(shown.contains("<redacted>"));
    }

    #[test]
    fn shared_path_and_bp_dir_resolution_are_canonical_and_fail_closed() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "bp_config_path_test_{}_{}",
            std::process::id(),
            nanos
        ));
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cfg = Config::test(
            &data,
            &root.join("private_bp"),
            &root.join("web"),
            &root,
        );
        assert_eq!(cfg.shared_dir(), data.join("blueprint"));
        assert_eq!(cfg.shared_path("mail_deliveries.json"), data.join("blueprint").join("mail_deliveries.json"));
        assert_eq!(cfg.mail_file(), data.join("blueprint").join("mail.json"));

        let canonical = data.join("blueprint");
        assert_eq!(
            Config::resolve_bp_dir(&data, None).unwrap(),
            canonical
        );
        let same = canonical.to_string_lossy().to_string();
        assert_eq!(
            Config::resolve_bp_dir(&data, Some(&same)).unwrap(),
            canonical
        );
        let other = root.join("other_bp").to_string_lossy().to_string();
        let err = Config::resolve_bp_dir(&data, Some(&other)).unwrap_err();
        assert!(err.contains("TINSLEY_BLUEPRINT_DATA_DIR"), "error: {err}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

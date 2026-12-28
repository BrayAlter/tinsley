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
        })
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

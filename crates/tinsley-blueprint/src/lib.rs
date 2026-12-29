//! Tinsley Blueprint backend: independent Axum service implementing
//! docs/blueprint/API-CONTRACT.md.

#![recursion_limit = "256"]

pub mod api_archive;
pub mod api_accounts;
pub mod api_auth;
pub mod api_brand;
pub mod api_catalog;
pub mod api_economy;
pub mod api_entities;
pub mod api_foundry;
pub mod api_mail;
pub mod api_misc;
pub mod api_database;
pub mod api_monitor;
pub mod api_players;
pub mod api_quests;
pub mod api_rewards;
pub mod api_services;
pub mod api_welcome;
pub mod auth;
pub mod catalog;
pub mod config;
pub mod data;
pub mod db;
pub mod entities;
pub mod equipment;
pub mod error;
pub mod metadata;
pub mod semantic;
pub mod services;
pub mod sha256;
pub mod store;
pub mod util;
pub mod winprobe;

use auth::{RateState, Session};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::Router;
use config::Config;
use error::ApiError;
use sha256::sha256_hex;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use store::Store;
use util::{now_ms, random_hex, read_json};

#[derive(Clone, Debug)]
pub struct BuildMeta {
    /// Commit the binary was compiled from (embedded at build time).
    pub commit: String,
    pub commit_short: String,
    /// Branch checked out at build time.
    pub branch: String,
    /// Current repository HEAD at runtime (for comparison only, never
    /// presented as the binary's build commit).
    pub repo_head: String,
    pub commit_source: String,
    pub working_tree_dirty: Option<bool>,
    pub build_time_ms: u64,
    pub client_version: String,
    pub dataset_version: String,
    pub binary_sha256: String,
    pub verified_tag: String,
}

pub mod build_info {
    include!(concat!(env!("OUT_DIR"), "/build_info.rs"));
}

#[derive(Clone, Debug)]
pub struct BpLogEntry {
    pub ts_ms: i64,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub elapsed_ms: i64,
}

pub struct AppState {
    pub cfg: Config,
    pub store: Store,
    /// Present only when the explicit Blueprint database-mode gate is enabled.
    pub db: Option<Arc<db::DbRuntime>>,
    pub sessions: Mutex<HashMap<String, Session>>,
    pub limiter: Mutex<HashMap<String, RateState>>,
    pub started_ms: i64,
    pub build: BuildMeta,
    pub bp_logs: Mutex<VecDeque<BpLogEntry>>,
    pub metrics_history: Mutex<VecDeque<api_monitor::MetricSample>>,
    /// Resolved Silver Palace names/terminology (read-only).
    pub metadata: metadata::Metadata,
    /// Guards against spawning more than one background metric sampler.
    pub sampler_running: std::sync::atomic::AtomicBool,
}

impl AppState {
    pub async fn new(cfg: Config) -> std::io::Result<Arc<Self>> {
        // Explicit database mode connects and verifies schema before creating
        // any local state; connection/schema failures abort startup with no
        // fallback to file mode.
        let db = if cfg.db.enabled {
            match db::connect(&cfg.db).await {
                Ok(rt) => {
                    tracing::info!(
                        target_tables = "admin.welcome_*|admin.reward_policy_*|admin.economy_*",
                        views = "game.v_account_summary|ops.v_online_sessions",
                        account_api_configured = rt.account_api_configured(),
                        "Blueprint database mode enabled (tinsley_blueprint role; no local game-state JSON writes)"
                    );
                    Some(rt)
                }
                Err(e) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        format!("database mode startup failed: {e}"),
                    ));
                }
            }
        } else {
            None
        };
        let store = Store::new(cfg.clone())?;
        if db.is_none() {
            let migration = api_mail::migrate_mail_file_with_store(&store);
            if migration.migrated {
                tracing::info!(
                    migrated_rows = migration.migrated_rows,
                    delivery_history_rows = migration.delivery_history_rows,
                    state_fallback_rows = migration.state_fallback_rows,
                    needs_review_rows = migration.needs_review_rows,
                    "migrated admin mail.json to schema 2 recipient snapshots"
                );
            }
            for warning in &migration.warnings {
                tracing::warn!(warning = %warning, "admin mail migration warning");
            }
            api_rewards::ensure_policy_file(&store);
            api_economy::ensure_economy_file(&store);
        } else {
            // Local Blueprint admin auth/audit state stays under bp_dir; shared
            // game/admin JSON files are never initialized or written in DB mode.
            tracing::info!(
                "Blueprint database mode: skipping local mail.json migration and reward/economy JSON file initialization"
            );
        }
        let bootstrap = store.ensure_bootstrap_admin()?;
        if let Some(p) = bootstrap {
            tracing::warn!(
                path = %p.display(),
                "created initial owner account; password written to bootstrap file"
            );
        }
        let build = compute_build(&cfg);
        let metadata = metadata::Metadata::load(&cfg);
        let metrics_history = api_monitor::load_history_tail(
            &api_monitor::history_path(&cfg.bp_dir),
            api_monitor::MAX_HISTORY_SAMPLES,
        );
        Ok(Arc::new(Self {
            cfg,
            store,
            db,
            sessions: Mutex::new(HashMap::new()),
            limiter: Mutex::new(HashMap::new()),
            started_ms: now_ms(),
            build,
            bp_logs: Mutex::new(VecDeque::with_capacity(512)),
            metrics_history: Mutex::new(metrics_history),
            metadata,
            sampler_running: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    pub fn push_log(&self, entry: BpLogEntry) {
        let mut logs = self.bp_logs.lock().unwrap_or_else(|e| e.into_inner());
        if logs.len() >= 500 {
            logs.pop_front();
        }
        logs.push_back(entry);
    }
}

fn git_out(repo: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args).current_dir(repo);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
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

fn compute_build(cfg: &Config) -> BuildMeta {
    // Build commit comes from the compile-time embedded value, never from the
    // repository's current HEAD. Runtime git is only recorded separately as
    // repository state for comparison.
    let commit = build_info::BUILD_COMMIT.to_string();
    let branch = build_info::BUILD_BRANCH.to_string();
    let repo_head = git_out(&cfg.repo_root, &["rev-parse", "HEAD"])
        .or_else(|| git_out(&cfg.repo_root, &["rev-parse", "--short", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());
    let tags = git_out(&cfg.repo_root, &["tag", "--list"]).unwrap_or_default();
    // `verified_tag` names the protected pre-Blueprint rollback baseline tag
    // only when it actually exists. Never present a random commit id from
    // `git describe --always` as a verified tag.
    let verified_tag = if tags
        .lines()
        .any(|t| t.trim() == "pre-blueprint-verified-7779935")
    {
        "pre-blueprint-verified-7779935".to_string()
    } else {
        "none".to_string()
    };
    let binary_sha256 = std::env::current_exe()
        .ok()
        .and_then(|p| sha256::sha256_file(&p).ok())
        .unwrap_or_else(|| "unknown".into());
    // Client version: explicit env override, then newest manifest_live_<ver>.json,
    // then the staged manifest.json version so isolated stages report the client
    // build they were prepared from instead of "unknown".
    let client_version = std::env::var("TINSLEY_CLIENT_VERSION")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let mut best: Option<String> = None;
            if let Ok(rd) = std::fs::read_dir(&cfg.data_dir) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if let Some(rest) = n.strip_prefix("manifest_live_") {
                        if let Some(v) = rest.strip_suffix(".json") {
                            if best.as_ref().map(|b| v > b.as_str()).unwrap_or(true) {
                                best = Some(v.to_string());
                            }
                        }
                    }
                }
            }
            best
        })
        .or_else(|| {
            let raw = std::fs::read(cfg.data_dir.join("manifest.json")).ok()?;
            let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
            v.get("ver")
                .or_else(|| v.get("version"))
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "unknown".into());
    let mut concat = Vec::new();
    let mut any = false;
    for name in ["progression.json", "items.json", "tasks.json"] {
        if let Ok(bytes) = std::fs::read(cfg.data_dir.join(name)) {
            concat.extend_from_slice(&bytes);
            any = true;
        }
    }
    let dataset_version = if any {
        sha256_hex(&concat)[..16].to_string()
    } else {
        "unknown".into()
    };
    let commit_source = if commit == "unknown" {
        "unavailable"
    } else {
        "embedded_at_build"
    };
    BuildMeta {
        commit,
        commit_short: build_info::BUILD_COMMIT_SHORT.to_string(),
        branch,
        repo_head,
        commit_source: commit_source.to_string(),
        working_tree_dirty: build_info::BUILD_WORKING_TREE_DIRTY,
        build_time_ms: build_info::BUILD_TIME_MS,
        client_version,
        dataset_version,
        binary_sha256,
        verified_tag,
    }
}

fn security_headers(resp: &mut Response) {
    let h = resp.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; font-src 'self' data:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
        ),
    );
}

async fn security_guard(State(st): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let started = now_ms();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let mutating = matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let skip_csrf = path == "/api/auth/login";
    let mut resp = if path.starts_with("/api/") && mutating && !skip_csrf {
        let token = auth::cookie_value(req.headers(), "bp_session");
        match token {
            None => ApiError::unauthorized("authentication required").into_response(),
            Some(token) => {
                let session = {
                    let sessions = st.sessions.lock().unwrap_or_else(|e| e.into_inner());
                    sessions.get(&token).cloned()
                };
                match session {
                    None => ApiError::new(
                        StatusCode::UNAUTHORIZED,
                        "UNAUTHORIZED",
                        "session expired or invalid",
                    )
                    .into_response(),
                    Some(s) => {
                        let given = req
                            .headers()
                            .get("x-csrf-token")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if given != s.csrf_token {
                            ApiError::new(
                                StatusCode::FORBIDDEN,
                                "CSRF_INVALID",
                                "X-CSRF-Token missing or invalid",
                            )
                            .into_response()
                        } else {
                            next.run(req).await
                        }
                    }
                }
            }
        }
    } else {
        next.run(req).await
    };
    security_headers(&mut resp);
    if path.starts_with("/api/") {
        let elapsed = now_ms() - started;
        st.push_log(BpLogEntry {
            ts_ms: started,
            method: method.to_string(),
            path,
            status: resp.status().as_u16(),
            elapsed_ms: elapsed,
        });
    }
    resp
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let api = Router::new()
        // Auth
        .route("/api/auth/status", get(api_auth::status))
        .route("/api/auth/login", post(api_auth::login))
        .route("/api/auth/me", get(api_auth::me))
        .route("/api/auth/logout", post(api_auth::logout))
        .route("/api/auth/password", post(api_auth::change_password))
        .route("/api/auth/developer-mode", post(api_auth::developer_mode))
        // Public branding artwork (fixed allowlist, local private files only)
        .route("/api/brand/status", get(api_brand::status))
        .route("/api/brand/login-art", get(api_brand::login_art))
        // Admins
        .route(
            "/api/admins",
            get(api_auth::list_admins).post(api_auth::create_admin),
        )
        .route(
            "/api/admins/{username}",
            axum::routing::patch(api_auth::patch_admin).delete(api_auth::delete_admin),
        )
        // Capabilities / overview / builds / audit
        .route("/api/capabilities", get(api_misc::capabilities))
        .route("/api/metadata", get(api_misc::metadata_summary))
        .route("/api/overview", get(api_misc::overview))
        .route("/api/builds", get(api_misc::builds))
        .route("/api/audit", get(api_misc::audit))
        .route("/api/database/health", get(api_database::health))
        // Players
        .route("/api/players", get(api_players::list_players))
        .route("/api/players/{account}", get(api_players::get_player))
        // Database-mode account management (explicitly unavailable in file mode)
        .route(
            "/api/accounts",
            get(api_accounts::list).post(api_accounts::create_account),
        )
        .route(
            "/api/accounts/invites",
            post(api_accounts::create_invite).get(api_accounts::list_invites),
        )
        .route(
            "/api/accounts/registration-policy",
            get(api_accounts::registration_policy),
        )
        .route("/api/accounts/{id}", get(api_accounts::detail))
        .route("/api/accounts/{id}/status", post(api_accounts::set_status))
        .route(
            "/api/accounts/{id}/sessions/revoke",
            post(api_accounts::revoke_sessions),
        )
        .route(
            "/api/accounts/{id}/credential-reset",
            post(api_accounts::credential_reset),
        )
        .route(
            "/api/players/{account}/dev/items",
            post(api_players::dev_items),
        )
        .route(
            "/api/players/{account}/dev/wallet",
            post(api_players::dev_wallet),
        )
        // Catalog
        .route("/api/catalog/meta", get(api_catalog::meta))
        .route("/api/catalog/entities", get(api_entities::list))
        .route("/api/catalog/entities/{id}", get(api_entities::detail))
        .route("/api/catalog/raw", get(api_entities::raw_index))
        .route("/api/catalog/raw/{id}", get(api_entities::raw))
        .route("/api/catalog/sets/resolve", post(api_entities::resolve_set))
        .route("/api/catalog", get(api_catalog::list))
        .route("/api/catalog/assets/{name}", get(api_catalog::asset))
        .route("/api/catalog/{id}", get(api_catalog::detail))
        // Mail
        .route("/api/mail/welcome", get(api_welcome::get_state))
        .route(
            "/api/mail/welcome/draft",
            axum::routing::put(api_welcome::save_draft),
        )
        .route("/api/mail/welcome/activate", post(api_welcome::activate))
        .route("/api/mail/welcome/disable", post(api_welcome::disable))
        .route("/api/mail/welcome/enable", post(api_welcome::enable))
        .route("/api/mail/welcome/test", post(api_welcome::test_send))
        .route("/api/mail/options", get(api_mail::options))
        .route("/api/mail/preview", post(api_mail::preview))
        .route("/api/mail/send", post(api_mail::send))
        .route("/api/mail", get(api_mail::list))
        // Rewards
        .route(
            "/api/rewards/policy",
            get(api_rewards::get_policy).put(api_rewards::put_policy),
        )
        .route("/api/rewards/reset", post(api_rewards::reset_policy))
        .route("/api/rewards/preview", post(api_rewards::preview))
        // Economy
        .route(
            "/api/economy/profiles",
            get(api_economy::list).post(api_economy::create),
        )
        .route("/api/economy/profiles/{id}", put(api_economy::update))
        .route(
            "/api/economy/profiles/{id}/activate",
            post(api_economy::activate),
        )
        .route(
            "/api/economy/profiles/{id}/deactivate",
            post(api_economy::deactivate),
        )
        // Quests
        .route("/api/quests/inspect", get(api_quests::inspect))
        .route("/api/quests/export", get(api_quests::export))
        // Monitor
        .route("/api/monitor/status", get(api_monitor::status))
        .route("/api/monitor/logs", get(api_monitor::logs))
        .route("/api/monitor/history", get(api_monitor::history))
        .route("/api/monitor/export", get(api_monitor::export))
        // Archive
        .route(
            "/api/archive/checkpoints",
            get(api_archive::list).post(api_archive::create),
        )
        .route("/api/archive/checkpoints/{name}", get(api_archive::inspect))
        .route(
            "/api/archive/checkpoints/{name}/verify",
            post(api_archive::verify),
        )
        .route("/api/archive/clone", post(api_archive::clone_checkpoint))
        .route("/api/archive/restore", post(api_archive::restore))
        // Foundry
        .route("/api/foundry/summary", get(api_foundry::summary))
        .route("/api/foundry/blockers", get(api_foundry::blockers))
        .route("/api/foundry/recordings", get(api_foundry::recordings))
        .route(
            "/api/foundry/diagnostic-bundle",
            post(api_foundry::diagnostic_bundle),
        )
        // Services
        .route("/api/services", get(api_services::list))
        .route("/api/services/{id}/start", post(api_services::start))
        .route("/api/services/{id}/stop", post(api_services::stop))
        .route("/api/services/{id}/restart", post(api_services::restart));

    api.fallback(static_fallback)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_guard,
        ))
        .with_state(state)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn content_type_for(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "text/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".woff") {
        "font/woff"
    } else if lower.ends_with(".map") {
        "application/json"
    } else if lower.ends_with(".txt") {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    }
}

fn placeholder_page(dist: &Path) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Blueprint</title><style>body{{font-family:system-ui,sans-serif;background:#0b1220;color:#e8e2d0;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}}main{{max-width:640px;padding:2rem;border:1px solid #b08d3c;border-radius:10px;background:#111a2e}}h1{{color:#d9b45b;margin-top:0}}code{{background:#0b1220;padding:.15rem .35rem;border-radius:4px}}a{{color:#d9b45b}}</style></head><body><main><h1>Blueprint frontend not built</h1><p>The Blueprint backend is running, but no built frontend was found at:</p><p><code>{}</code></p><p>Build the frontend in <code>crates/tinsley-blueprint/web</code> (for example with <code>npm install &amp;&amp; npm run build</code>) and reload this page. API endpoints remain available under <code>/api/*</code>, starting with <a href=\"/api/auth/status\">/api/auth/status</a>.</p></main></body></html>",
        dist.display()
    )
}

fn file_response(bytes: Vec<u8>, content_type: &str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn static_fallback(State(st): State<Arc<AppState>>, req: Request) -> Response {
    let method = req.method().clone();
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let raw_path = req.uri().path().to_string();
    if raw_path.starts_with("/api/") || raw_path == "/api" {
        return ApiError::not_found(format!("unknown API endpoint: {raw_path}")).into_response();
    }
    let dist = st.cfg.web_dist.clone();
    let index = dist.join("index.html");
    let decoded = percent_decode(raw_path.trim_start_matches('/'));
    let rel = if decoded.is_empty() {
        "index.html".to_string()
    } else if decoded.ends_with('/') {
        format!("{decoded}index.html")
    } else {
        decoded.clone()
    };
    // Reject traversal components.
    let safe = !rel
        .split(['/', '\\'])
        .any(|c| c == ".." || c.is_empty() && rel.len() > 1);
    if safe {
        let candidate = dist.join(rel.replace('\\', "/"));
        if candidate.is_file() {
            if let Ok(bytes) = std::fs::read(&candidate) {
                let ct = content_type_for(&rel);
                return file_response(bytes, ct);
            }
        }
    }
    if index.is_file() {
        let has_ext = Path::new(&decoded)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "js" | "css"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "svg"
                        | "ico"
                        | "webp"
                        | "woff"
                        | "woff2"
                        | "map"
                        | "json"
                        | "txt"
                )
            })
            .unwrap_or(false);
        if has_ext && !rel.eq_ignore_ascii_case("index.html") {
            return (StatusCode::NOT_FOUND, "not found").into_response();
        }
        if let Ok(bytes) = std::fs::read(&index) {
            return file_response(bytes, "text/html; charset=utf-8");
        }
    }
    let html = placeholder_page(&dist);
    file_response(html.into_bytes(), "text/html; charset=utf-8")
}

/// Convenience for tests and the binary: generate a stable local id.
pub fn local_id(prefix: &str) -> String {
    format!("{prefix}_{}", random_hex(8))
}

pub fn _keep_imports() {
    let _ = read_json::<serde_json::Value>;
    let _ = PathBuf::new();
}

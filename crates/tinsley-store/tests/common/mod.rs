//! Shared helpers for the PostgreSQL integration tests.
//!
//! Set `TINSLEY_TEST_MIGRATOR_URL`, `TINSLEY_TEST_SERVER_URL` and
//! `TINSLEY_TEST_BLUEPRINT_URL` to run; otherwise every test prints a clear
//! SKIP message and passes without touching any database. Tests are serialized
//! through `TEST_LOCK` because some commands touch global singletons
//! (`access.registration_settings`, `admin.welcome_active`).

#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use tinsley_store::{
    run_migrations, RegisterAccountRequest, RegisterAccountResponse, RegistrationPolicy, Store,
    StoreConfig, StoreError, WelcomeTemplate,
};

pub static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// PostgreSQL session advisory-lock key serializing tests across test binaries.
const TEST_ADVISORY_LOCK: i64 = 0x4732_5445_5354_4C4F;
pub const TEST_PASSWORD: &str = "G2-Verified-Passphrase-2026!";
pub const TEST_PASSWORD_2: &str = "Another-Strong-Phrase-77!";
pub const TEST_ACTOR: &str = "operator:g2-test";
/// Synthetic protected-account UUID configured for ordinary integration tests.
/// Tests that exercise protection replace/clear this through an `EnvVarGuard`.
pub const TEST_PROTECTED_ACCOUNT_ID: &str = "11111111-1111-4111-8111-111111111111";

/// Restores an environment variable when dropped.
pub struct EnvVarGuard {
    key: &'static str,
    previous: Option<String>,
}

impl EnvVarGuard {
    /// Set (or remove, when `value` is `None`) an environment variable and
    /// restore the previous value on drop.
    pub fn set(key: &'static str, value: Option<&str>) -> Self {
        let previous = std::env::var(key).ok();
        match value {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
        Self { key, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(v) => std::env::set_var(self.key, v),
            None => std::env::remove_var(self.key),
        }
    }
}

/// Set `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS` for the duration of a test.
pub fn set_protected_account_ids(raw: Option<&str>) -> EnvVarGuard {
    EnvVarGuard::set(
        tinsley_store::accounts::PROTECTED_ACCOUNT_IDS_ENV,
        raw,
    )
}

pub struct TestEnv {
    pub migrator_url: String,
    pub server_url: String,
    pub blueprint_url: String,
    pub server: Store,
    pub blueprint: Store,
    pub migrator: Store,
}

pub fn env_urls() -> Option<(String, String, String)> {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    match (
        get("TINSLEY_TEST_MIGRATOR_URL"),
        get("TINSLEY_TEST_SERVER_URL"),
        get("TINSLEY_TEST_BLUEPRINT_URL"),
    ) {
        (Some(m), Some(s), Some(b)) => Some((m, s, b)),
        _ => None,
    }
}

/// Run `f` with connections for the migrator, server and Blueprint roles.
/// Skips with a message when the three env URLs are not set.
pub async fn with_env<F, Fut>(f: F)
where
    F: FnOnce(TestEnv) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let Some((migrator_url, server_url, blueprint_url)) = env_urls() else {
        eprintln!(
            "SKIP: set TINSLEY_TEST_MIGRATOR_URL, TINSLEY_TEST_SERVER_URL and \
             TINSLEY_TEST_BLUEPRINT_URL to run PostgreSQL integration tests"
        );
        return;
    };
    let _guard = TEST_LOCK.lock().await;
    // Serialize across test binaries too (each integration test file is its own process).
    let mut lock_conn: sqlx::PgConnection = sqlx::Connection::connect(&migrator_url)
        .await
        .expect("connect advisory-lock connection");
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(TEST_ADVISORY_LOCK)
        .execute(&mut lock_conn)
        .await
        .expect("acquire cross-process test lock");
    let _protected_env = set_protected_account_ids(Some(TEST_PROTECTED_ACCOUNT_ID));
    let report = run_migrations(&migrator_url)
        .await
        .expect("embedded migrations must apply");
    assert_eq!(
        report.to_version, report.expected_version,
        "database schema version must match the crate's embedded migrations"
    );
    let cfg = StoreConfig::default().with_max_connections(8);
    let server = Store::connect(&server_url, cfg.clone())
        .await
        .expect("connect as tinsley_server");
    let blueprint = Store::connect(&blueprint_url, cfg.clone())
        .await
        .expect("connect as tinsley_blueprint");
    let migrator = Store::connect(&migrator_url, cfg)
        .await
        .expect("connect as tinsley_migrator");
    f(TestEnv {
        migrator_url,
        server_url,
        blueprint_url,
        server,
        blueprint,
        migrator,
    })
    .await;
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(TEST_ADVISORY_LOCK)
        .execute(&mut lock_conn)
        .await;
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique lowercase username (valid under the ASCII rule, never reserved).
pub fn unique_name(prefix: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!(
        "{prefix}{:05x}{:04x}{:03x}",
        t & 0xfffff,
        (t >> 20) & 0xffff,
        n & 0xfff
    )
}

/// Reset global singletons to the baseline: invite_only policy, Welcome disabled.
pub async fn baseline(env: &TestEnv) {
    env.server
        .set_registration_policy(RegistrationPolicy::InviteOnly, "g2-test")
        .await
        .expect("reset registration policy");
    env.blueprint
        .disable_welcome("g2-test")
        .await
        .expect("disable welcome template");
}

pub fn operator_req(username: &str) -> RegisterAccountRequest {
    RegisterAccountRequest {
        username: username.to_string(),
        password: TEST_PASSWORD.to_string(),
        display_name: None,
        invite_code: None,
        policy: RegistrationPolicy::OperatorOnly,
        actor: TEST_ACTOR.to_string(),
        idempotency_key: None,
        existing_account: false,
    }
}

pub async fn register_operator(
    env: &TestEnv,
    username: &str,
) -> Result<RegisterAccountResponse, StoreError> {
    env.server.register_account(&operator_req(username)).await
}

pub async fn register_invite(
    env: &TestEnv,
    username: &str,
    code: &str,
) -> Result<RegisterAccountResponse, StoreError> {
    env.server
        .register_account(&RegisterAccountRequest {
            invite_code: Some(code.to_string()),
            policy: RegistrationPolicy::InviteOnly,
            actor: "invite_consumer:g2-test".to_string(),
            ..operator_req(username)
        })
        .await
}

pub fn sample_template(tag: &str) -> WelcomeTemplate {
    WelcomeTemplate {
        sender: format!("Tinsley Team {tag}"),
        subject: format!("Welcome to Tinsley {tag}"),
        body: format!("Welcome body {tag}"),
        attachments: vec![json!({ "item_id": 40001, "count": 1 })],
    }
}

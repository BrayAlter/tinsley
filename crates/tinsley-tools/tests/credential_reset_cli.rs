//! CLI regression tests for `tinsley-tools account credential-reset`.
//!
//! These tests drive the real `tinsley-tools` binary against disposable
//! PostgreSQL when `TINSLEY_TEST_MIGRATOR_URL`, `TINSLEY_TEST_SERVER_URL` and
//! `TINSLEY_TEST_BLUEPRINT_URL` are set, and skip with a clear message
//! otherwise. Forced failures are injected through short-lived triggers
//! created and removed as the migrator role via `psql` (located from
//! `TINSLEY_TEST_PSQL`, the portable dev install, or `PATH`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tinsley_store::accounts::PROTECTED_ACCOUNT_IDS_ENV;
use tinsley_store::{
    run_migrations, verify_audit_chain, AccountId, RegisterAccountRequest, RegistrationPolicy,
    SecondLoginPolicy, Store, StoreConfig,
};

const TEST_PASSWORD: &str = "G2-Verified-Passphrase-2026!";
const TEST_ACTOR: &str = "operator:cli-test";
/// Synthetic non-owner UUID used for the fail-closed protected-account gate.
const TEST_PROTECTED_ACCOUNT_ID: &str = "11111111-1111-4111-8111-111111111111";

fn env_urls() -> Option<(String, String, String)> {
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

fn find_psql() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TINSLEY_TEST_PSQL") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    for key in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(key) {
            let candidate = PathBuf::from(home)
                .join("tinsley-dev")
                .join("postgresql")
                .join("pgsql")
                .join("bin")
                .join("psql.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let ok = Command::new("psql")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if ok {
        return Some(PathBuf::from("psql"));
    }
    None
}

async fn psql_exec(psql: &Path, url: &str, sql: &str) -> Result<String, String> {
    let psql = psql.to_path_buf();
    let url = url.to_string();
    let sql = sql.to_string();
    tokio::task::spawn_blocking(move || {
        let out = Command::new(psql)
            .args([
                "-X",
                "-q",
                "-A",
                "-t",
                "-v",
                "ON_ERROR_STOP=1",
                "-d",
                &url,
                "-c",
                &sql,
            ])
            .output()
            .map_err(|e| format!("spawn psql: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(format!(
                "psql failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    })
    .await
    .map_err(|e| format!("psql task: {e}"))?
}

async fn snapshot(psql: &Path, migrator_url: &str, account_id: AccountId) -> Value {
    let id = account_id.to_string();
    let sql = format!(
        "SELECT json_build_object( \
           'status', (SELECT status FROM game.accounts WHERE account_id = '{id}'::uuid), \
           'state_rev', (SELECT state_rev FROM game.accounts WHERE account_id = '{id}'::uuid), \
           'session_state', (SELECT state FROM ops.account_sessions WHERE account_id = '{id}'::uuid), \
           'session_revision', (SELECT revision_seen FROM ops.account_sessions WHERE account_id = '{id}'::uuid), \
           'lease_expires_at', (SELECT lease_expires_at FROM ops.account_sessions WHERE account_id = '{id}'::uuid), \
           'ticket_count', (SELECT count(*) FROM access.enrollment_tickets WHERE account_id = '{id}'::uuid), \
           'audit_total', (SELECT count(*) FROM admin.audit_log), \
           'reset_audits', (SELECT count(*) FROM admin.audit_log \
             WHERE action = 'account.credential_reset' AND target = '{id}') \
         )::text"
    );
    let raw = psql_exec(psql, migrator_url, &sql)
        .await
        .expect("credential reset snapshot");
    serde_json::from_str(&raw).expect("snapshot json")
}

async fn install_insert_trigger(
    psql: &Path,
    migrator_url: &str,
    schema_table: &str,
    schema: &str,
    tag: &str,
    condition: &str,
) {
    let function = format!("{schema}.trg_fail_cli_{tag}");
    let trigger = format!("trg_fail_cli_{tag}");
    let create_fn = format!(
        "CREATE OR REPLACE FUNCTION {function}() RETURNS trigger LANGUAGE plpgsql AS $fn$ \
         BEGIN {condition} RETURN NEW; END $fn$"
    );
    psql_exec(psql, migrator_url, &create_fn)
        .await
        .expect("create forced-failure trigger function");
    let create_trigger = format!(
        "CREATE TRIGGER {trigger} BEFORE INSERT ON {schema_table} \
         FOR EACH ROW EXECUTE FUNCTION {function}()"
    );
    psql_exec(psql, migrator_url, &create_trigger)
        .await
        .expect("create forced-failure trigger");
}

async fn remove_trigger(
    psql: &Path,
    migrator_url: &str,
    schema_table: &str,
    schema: &str,
    tag: &str,
) {
    let function = format!("{schema}.trg_fail_cli_{tag}");
    let trigger = format!("trg_fail_cli_{tag}");
    let drop_trigger = format!("DROP TRIGGER IF EXISTS {trigger} ON {schema_table}");
    let _ = psql_exec(psql, migrator_url, &drop_trigger).await;
    let drop_fn = format!("DROP FUNCTION IF EXISTS {function}()");
    let _ = psql_exec(psql, migrator_url, &drop_fn).await;
}

fn run_credential_reset(server_url: &str, account_id: AccountId) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_tinsley-tools"))
        .args([
            "account",
            "credential-reset",
            "--account-id",
            &account_id.to_string(),
            "--expires-in-seconds",
            "600",
            "--actor",
            TEST_ACTOR,
        ])
        .env("TINSLEY_DATABASE_URL", server_url)
        .env(PROTECTED_ACCOUNT_IDS_ENV, TEST_PROTECTED_ACCOUNT_ID)
        .output()
        .expect("run tinsley-tools credential-reset")
}

fn unique_tag() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}{:x}", std::process::id(), nanos)
}

#[tokio::test]
async fn cli_credential_reset_failure_rolls_back_and_preserves_output_contract() {
    let Some((migrator_url, server_url, blueprint_url)) = env_urls() else {
        eprintln!(
            "SKIP: set TINSLEY_TEST_MIGRATOR_URL, TINSLEY_TEST_SERVER_URL and \
             TINSLEY_TEST_BLUEPRINT_URL to run CLI credential-reset PostgreSQL tests"
        );
        return;
    };
    let Some(psql) = find_psql() else {
        eprintln!(
            "SKIP: psql not found (set TINSLEY_TEST_PSQL) for CLI credential-reset \
             forced-failure test"
        );
        return;
    };

    let report = run_migrations(&migrator_url)
        .await
        .expect("embedded migrations must apply");
    assert_eq!(
        report.to_version, report.expected_version,
        "database schema version must match embedded migrations"
    );

    let cfg = StoreConfig::default().with_max_connections(2);
    let server = Store::connect(&server_url, cfg.clone())
        .await
        .expect("connect server role");
    let blueprint = Store::connect(&blueprint_url, cfg)
        .await
        .expect("connect blueprint role");

    let tag = unique_tag();
    let username = format!("cli{:05x}{:04x}", std::process::id() & 0xfffff, {
        (SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
            & 0xffff) as u32
    });
    let instance = server
        .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
        .await
        .expect("register server instance");
    let acct = server
        .register_account(&RegisterAccountRequest {
            username: username.clone(),
            password: TEST_PASSWORD.to_string(),
            display_name: None,
            invite_code: None,
            policy: RegistrationPolicy::OperatorOnly,
            actor: TEST_ACTOR.to_string(),
            idempotency_key: None,
            existing_account: false,
        })
        .await
        .expect("register disposable account");
    let login = server
        .login_with_password(
            &username,
            TEST_PASSWORD,
            instance,
            1,
            SecondLoginPolicy::Takeover,
            600,
        )
        .await
        .expect("login disposable account");
    let account_id = acct.account_id;

    let before = snapshot(&psql, &migrator_url, account_id).await;
    assert_eq!(before["status"], "active");
    assert_eq!(before["state_rev"], 0);
    assert_eq!(before["session_state"], "active");
    assert_eq!(before["session_revision"], 0);
    assert_eq!(before["ticket_count"], 0);
    assert_eq!(before["reset_audits"], 0);

    // 1) Forced ticket-insert failure: the CLI must not commit the session
    // revocation, revision bump or audit row separately.
    install_insert_trigger(
        &psql,
        &migrator_url,
        "access.enrollment_tickets",
        "access",
        &format!("t{tag}"),
        &format!(
            "IF NEW.account_id = '{account_id}'::uuid THEN \
             RAISE EXCEPTION 'forced ticket insert failure'; END IF;"
        ),
    )
    .await;
    let failed_ticket = run_credential_reset(&server_url, account_id);
    remove_trigger(
        &psql,
        &migrator_url,
        "access.enrollment_tickets",
        "access",
        &format!("t{tag}"),
    )
    .await;
    assert!(
        !failed_ticket.status.success(),
        "ticket failure must fail the CLI command"
    );
    let stderr = String::from_utf8_lossy(&failed_ticket.stderr);
    assert!(
        stderr.contains("database error"),
        "expected sanitized database error, got: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&failed_ticket.stdout);
    assert!(
        !stdout.contains("tenr_"),
        "failed reset must not print a ticket: {stdout}"
    );
    let after_ticket_failure = snapshot(&psql, &migrator_url, account_id).await;
    assert_eq!(
        before, after_ticket_failure,
        "ticket failure must leave lease, revision, ticket and audit state unchanged"
    );
    assert!(
        server.verify_session(&login.lease).await.is_ok(),
        "session lease must remain valid after failed ticket issue"
    );

    // 2) Forced audit-append failure: ticket insert and revocation must roll back.
    install_insert_trigger(
        &psql,
        &migrator_url,
        "admin.audit_log",
        "admin",
        &format!("a{tag}"),
        &format!(
            "IF NEW.action = 'account.credential_reset' AND NEW.target = '{account_id}' \
             THEN RAISE EXCEPTION 'forced audit append failure'; END IF;"
        ),
    )
    .await;
    let failed_audit = run_credential_reset(&server_url, account_id);
    remove_trigger(
        &psql,
        &migrator_url,
        "admin.audit_log",
        "admin",
        &format!("a{tag}"),
    )
    .await;
    assert!(
        !failed_audit.status.success(),
        "audit failure must fail the CLI command"
    );
    let after_audit_failure = snapshot(&psql, &migrator_url, account_id).await;
    assert_eq!(
        before, after_audit_failure,
        "audit failure must leave lease, revision, ticket and audit state unchanged"
    );
    assert!(
        server.verify_session(&login.lease).await.is_ok(),
        "session lease must remain valid after failed audit append"
    );
    let chain = verify_audit_chain(&blueprint)
        .await
        .expect("verify audit chain");
    assert_eq!(chain.rows, before["audit_total"].as_i64().unwrap());
    assert!(chain.linked && chain.recomputed, "{chain:?}");

    // 3) Clean retry commits atomically and keeps the CLI JSON output contract.
    let ok = run_credential_reset(&server_url, account_id);
    assert!(
        ok.status.success(),
        "clean retry failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let value: Value = serde_json::from_slice(&ok.stdout).expect("CLI JSON output");
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("JSON object output")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "account_id",
            "expires_at",
            "must_change",
            "sessions_revoked",
            "ticket",
            "ticket_id",
            "ticket_shown_once",
        ],
        "CLI credential-reset output contract changed"
    );
    assert_eq!(value["account_id"], account_id.to_string());
    assert_eq!(value["must_change"], true);
    assert_eq!(value["sessions_revoked"], 1);
    assert_eq!(value["ticket_shown_once"], true);
    let ticket = value["ticket"].as_str().expect("ticket string");
    assert!(ticket.starts_with("tenr_"));
    assert_eq!(ticket.len(), 5 + 64);
    assert!(value["ticket_id"].as_str().is_some());
    assert!(value["expires_at"].as_str().is_some());

    let committed = snapshot(&psql, &migrator_url, account_id).await;
    assert_eq!(committed["state_rev"], 1);
    assert_eq!(committed["session_state"], "revoked");
    assert_eq!(committed["ticket_count"], 1);
    assert_eq!(committed["reset_audits"], 1);
    assert_eq!(
        committed["audit_total"].as_i64().unwrap(),
        before["audit_total"].as_i64().unwrap() + 1
    );
    assert!(
        server.verify_session(&login.lease).await.is_err(),
        "session must be revoked after committed reset"
    );
    let chain = verify_audit_chain(&blueprint)
        .await
        .expect("verify audit chain after retry");
    assert_eq!(chain.rows, committed["audit_total"].as_i64().unwrap());
    assert!(chain.linked && chain.recomputed, "{chain:?}");
}

mod common;

use axum::body::Bytes;
use axum::extract::State as AxState;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::any;
use axum::{Json, Router};
use common::{Fixture, TestCtx};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use tinsley_blueprint::config::DbModeConfig;
use tinsley_blueprint::{build_router, AppState};

fn db_url() -> Option<String> {
    for key in [
        "TINSLEY_TEST_BLUEPRINT_URL",
        "TINSLEY_BLUEPRINT_DATABASE_URL",
    ] {
        if let Ok(v) = std::env::var(key) {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    eprintln!(
        "SKIP: real PostgreSQL Blueprint database-mode test skipped; set TINSLEY_TEST_BLUEPRINT_URL (tinsley_blueprint role) to run"
    );
    None
}

fn db_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn start_db(
    fixture: Fixture,
    url: &str,
    api_url: Option<&str>,
    token: Option<&str>,
) -> TestCtx {
    let mut cfg = fixture.config();
    cfg.db = DbModeConfig::enabled_for_test(url, api_url, token).expect("valid DB config");
    let state = AppState::new(cfg)
        .await
        .expect("database-mode AppState::new must connect and pass schema check");
    let router = build_router(state.clone());
    TestCtx {
        fixture,
        state,
        router,
    }
}

// ---------------------------------------------------------------------------
// mock loopback server account API
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct MockApi {
    requests: Arc<Mutex<Vec<Value>>>,
}

async fn mock_handler(
    AxState(st): AxState<MockApi>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let path = uri.path().to_string();
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body_text = String::from_utf8_lossy(&body).to_string();
    let body_json: Value = serde_json::from_str(&body_text).unwrap_or(Value::Null);
    st.requests.lock().unwrap().push(json!({
        "method": method.to_string(),
        "path": path,
        "authorization": auth,
        "body": body_text,
    }));
    let id = path.split('/').nth(4).unwrap_or("").to_string();
    let resp = if path.ends_with("/credential-reset") {
        json!({
            "account_id": id,
            "ticket_id": "tid-mock-1",
            "ticket": "tenr_mock_secret_ticket",
            "expires_at": "2027-01-01T00:00:00Z",
            "must_change": true,
            "sessions_revoked": 1,
            "ticket_shown_once": true,
        })
    } else if path.ends_with("/status") {
        let action = body_json
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let status = match action {
            "suspend" => "suspended",
            "restore" => "active",
            "disable" => "disabled",
            "delete" => "deleted",
            _ => "active",
        };
        json!({
            "account_id": id,
            "username_norm": "mock",
            "username_display": "Mock",
            "role_id": 123,
            "status": status,
            "state_rev": 7,
            "existing_account": false,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z",
            "active_session": false,
        })
    } else if path.ends_with("/sessions/revoke") {
        json!({
            "account_id": body_json
                .get("account_id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "sessions_revoked": 1,
        })
    } else if path.ends_with("/invites") {
        json!({
            "invite_id": "inv-mock-1",
            "code": "tinv_mock_secret_code",
            "max_uses": 1,
            "expires_at": null,
            "created_by": "mock",
            "code_shown_once": true,
        })
    } else {
        json!({ "error": "not_found" })
    };
    (StatusCode::OK, Json(resp))
}

async fn start_mock_api() -> (String, Arc<Mutex<Vec<Value>>>) {
    let state = MockApi::default();
    let requests = state.requests.clone();
    let app = Router::new().fallback(any(mock_handler)).with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), requests)
}

// ---------------------------------------------------------------------------
// config gate / startup (no DB required)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn database_mode_startup_fails_closed_without_explicit_db_or_reachable_db() {
    let fx = Fixture::new();
    let mut cfg = fx.config();
    assert!(!cfg.db.enabled, "default config must keep file mode");
    // Config gate errors are explicit and never include credentials.
    let err = DbModeConfig::enabled_for_test(
        "postgresql://tinsley_server:pw-secret@127.0.0.1:55432/tinsley_dev",
        None,
        None,
    )
    .unwrap_err();
    assert!(err.contains("tinsley_blueprint"));
    assert!(!err.contains("pw-secret"));
    let err = DbModeConfig::enabled_for_test(
        "postgresql://tinsley_blueprint:pw-secret@127.0.0.1:55432/tinsley_dev",
        Some("http://192.168.1.20:18081"),
        None,
    )
    .unwrap_err();
    assert!(err.contains("loopback"));
    assert!(!err.contains("pw-secret"));

    // Enabled database mode with unreachable DB refuses startup; no silent
    // fallback to local file mode.
    cfg.db = DbModeConfig::enabled_for_test(
        "postgresql://tinsley_blueprint:pw-secret@127.0.0.1:1/tinsley_dev?sslmode=disable",
        None,
        None,
    )
    .unwrap();
    let res = AppState::new(cfg).await;
    let err = match res {
        Ok(_) => panic!("unreachable database must fail startup"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("database mode startup failed"), "{err}");
    assert!(!err.contains("pw-secret"), "startup error leaked URL: {err}");
    assert!(!fx.bp.join("welcome_mail.json").exists());
    assert!(!fx.bp.join("reward_policy.json").exists());
    assert!(!fx.bp.join("economy_profiles.json").exists());
}

#[tokio::test]
async fn file_mode_regressions_and_db_endpoints_unavailable() {
    let ctx = Fixture::new().start().await;
    assert!(ctx.state.db.is_none());
    let owner = ctx.owner().await;

    // DB-only account routes are explicitly unavailable in default file mode.
    let list = ctx.get("/api/accounts", &owner).await;
    assert_eq!(list.status, StatusCode::SERVICE_UNAVAILABLE, "{}", list.raw);
    assert_eq!(list.error_code().as_deref(), Some("DB_MODE_UNAVAILABLE"));
    let detail = ctx
        .get("/api/accounts/00000000-0000-0000-0000-000000000000", &owner)
        .await;
    assert_eq!(detail.status, StatusCode::SERVICE_UNAVAILABLE);

    // File-mode player/detail and welcome/reward/economy remain file-backed.
    let players = ctx.get("/api/players", &owner).await;
    assert_eq!(players.status, StatusCode::OK, "{}", players.raw);
    assert_eq!(players.body["total"], 3);
    assert!(players.body.get("database_mode").is_none());
    let alice = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(alice.status, StatusCode::OK, "{}", alice.raw);
    assert_eq!(alice.body["account"], "alice");
    assert_eq!(alice.body["uid"], 12345);

    let welcome = ctx.get("/api/mail/welcome", &owner).await;
    assert_eq!(welcome.status, StatusCode::OK, "{}", welcome.raw);
    assert_eq!(
        welcome.body["persistence"]["template_file"],
        "blueprint/welcome_mail.json"
    );
    assert!(ctx.fixture.bp.join("welcome_mail.json").is_file() || welcome.status.is_success());

    let policy = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(policy.status, StatusCode::OK);
    assert_eq!(policy.body["version"], 1);
    assert!(ctx.fixture.bp.join("reward_policy.json").is_file());

    let eco = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(eco.status, StatusCode::OK);
    assert_eq!(eco.body["active_profile_id"], "default");
    assert!(ctx.fixture.bp.join("economy_profiles.json").is_file());
    assert!(ctx.fixture.bp.join("economy_active.json").is_file());

    let caps = ctx.get("/api/capabilities", &owner).await;
    assert_eq!(caps.status, StatusCode::OK);
    let features = caps.body["features"].as_array().unwrap();
    assert!(features.iter().all(|f| f["id"] != "database_mode"));
    let status_of = |id: &str| -> String {
        features
            .iter()
            .find(|f| f["id"] == id)
            .map(|f| f["status"].as_str().unwrap_or("").to_string())
            .unwrap_or_default()
    };
    assert_eq!(status_of("account_status_management"), "unavailable");
    assert_eq!(status_of("sparrow_post_mail"), "implemented");
}

// ---------------------------------------------------------------------------
// real PostgreSQL: read models + account management via mock account API
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_read_models_and_account_management_with_server_api() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    let (api_url, requests) = start_mock_api().await;
    let ctx = start_db(
        Fixture::new(),
        &url,
        Some(&api_url),
        Some("tsvc_test_token_123"),
    )
    .await;
    let owner = ctx.owner().await;

    // Database mode must not initialize shared local game/admin JSON files.
    for name in [
        "mail.json",
        "mail_deliveries.json",
        "welcome_mail.json",
        "welcome_deliveries.json",
        "welcome_test_history.json",
        "reward_policy.json",
        "economy_profiles.json",
        "economy_active.json",
    ] {
        assert!(
            !ctx.fixture.bp.join(name).exists(),
            "database mode wrote shared local file {name}"
        );
    }

    let list = ctx.get("/api/accounts?limit=5", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    assert_eq!(list.body["database_mode"], true);
    assert_eq!(list.body["source"], "game.v_account_summary");
    assert_eq!(list.body["account_api_configured"], true);
    let accounts = list.body["accounts"].as_array().unwrap();
    assert!(
        list.body["total"].as_i64().unwrap_or(-1) >= accounts.len() as i64,
        "total must cover page: {}",
        list.raw
    );

    let players = ctx.get("/api/players?limit=10", &owner).await;
    assert_eq!(players.status, StatusCode::OK, "{}", players.raw);
    assert_eq!(players.body["database_mode"], true);
    assert!(players.body["players"].is_array());
    assert!(players.body["source"]
        .as_str()
        .unwrap_or("")
        .contains("v_account_summary"));

    if accounts.is_empty() {
        eprintln!("NOTE: database has no accounts; account detail/mutation assertions skipped");
        return;
    }
    let first = &accounts[0];
    let account_id = first["account_id"].as_str().unwrap().to_string();
    let display = first["account"].as_str().unwrap().to_string();
    assert!(first.get("status").is_some());
    assert!(first.get("role_id").is_some());
    assert!(first.get("state_rev").is_some());
    assert!(first.get("online").is_some());
    assert_eq!(first["source"], "game.v_account_summary");

    let detail = ctx.get(&format!("/api/accounts/{account_id}"), &owner).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.raw);
    assert_eq!(detail.body["account_id"], account_id);
    assert_eq!(detail.body["database_mode"], true);
    assert_eq!(detail.body["persistence"]["mode"], "database");
    assert!(detail.body["online_sessions_detail"].is_array());
    assert!(detail.body["recent_admin_audit"].is_array());

    let by_name = ctx
        .get(&format!("/api/accounts/{display}"), &owner)
        .await;
    assert_eq!(by_name.status, StatusCode::OK, "{}", by_name.raw);
    assert_eq!(by_name.body["account_id"], account_id);

    let search = ctx
        .get(
            &format!(
                "/api/accounts?q={}",
                urlencoding(&display)
            ),
            &owner,
        )
        .await;
    assert_eq!(search.status, StatusCode::OK, "{}", search.raw);
    assert!(search.body["total"].as_i64().unwrap_or(0) >= 1);

    let player = ctx
        .get(&format!("/api/players/{display}"), &owner)
        .await;
    assert_eq!(player.status, StatusCode::OK, "{}", player.raw);
    assert_eq!(player.body["account_id"], account_id);
    assert_eq!(player.body["database_mode"], true);
    assert_eq!(player.body["files"], json!([]));
    assert_eq!(player.body["persistence"]["mode"], "database");

    // Status mutation: confirm echo required, then proxied to server API.
    let bad_confirm = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/status"),
            json!({"action":"suspend","reason":"test","confirm":"not-the-id"}),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    assert!(requests.lock().unwrap().is_empty());

    let suspend = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/status"),
            json!({"action":"suspend","reason":"db mode test","confirm":account_id}),
            &owner,
        )
        .await;
    assert_eq!(suspend.status, StatusCode::OK, "{}", suspend.raw);
    assert_eq!(suspend.body["via"], "server_account_api");
    assert_eq!(suspend.body["result"]["status"], "suspended");
    {
        let reqs = requests.lock().unwrap();
        let last = reqs.last().unwrap();
        assert_eq!(last["method"], "POST");
        assert_eq!(
            last["path"],
            format!("/account-api/v1/accounts/{account_id}/status")
        );
        assert_eq!(last["authorization"], "Bearer tsvc_test_token_123");
        assert!(last["body"].as_str().unwrap().contains("\"suspend\""));
    }

    let restore = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/status"),
            json!({"action":"restore","confirm":account_id}),
            &owner,
        )
        .await;
    assert_eq!(restore.status, StatusCode::OK, "{}", restore.raw);
    assert_eq!(restore.body["result"]["status"], "active");

    // Revoke sessions.
    let bad_revoke = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/sessions/revoke"),
            json!({"confirm":"revoke"}),
            &owner,
        )
        .await;
    assert_eq!(bad_revoke.status, StatusCode::BAD_REQUEST);
    let revoke = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/sessions/revoke"),
            json!({"confirm":"REVOKE SESSIONS"}),
            &owner,
        )
        .await;
    assert_eq!(revoke.status, StatusCode::OK, "{}", revoke.raw);
    assert_eq!(revoke.body["result"]["sessions_revoked"], 1);
    {
        let reqs = requests.lock().unwrap();
        let last = reqs.last().unwrap();
        assert_eq!(last["path"], "/account-api/v1/sessions/revoke");
        assert!(last["body"].as_str().unwrap().contains(&account_id));
    }

    // Credential reset ticket is shown once in the response and never logged
    // to the local audit file.
    let bad_reset = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/credential-reset"),
            json!({"confirm":"reset"}),
            &owner,
        )
        .await;
    assert_eq!(bad_reset.status, StatusCode::BAD_REQUEST);
    let reset = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/credential-reset"),
            json!({"confirm":"RESET CREDENTIAL","expires_in_seconds":600,"must_change":true}),
            &owner,
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK, "{}", reset.raw);
    assert_eq!(reset.body["result"]["ticket"], "tenr_mock_secret_ticket");
    assert_eq!(reset.body["result"]["ticket_shown_once"], true);
    {
        let reqs = requests.lock().unwrap();
        let last = reqs.last().unwrap();
        assert_eq!(
            last["path"],
            format!("/account-api/v1/accounts/{account_id}/credential-reset")
        );
        assert!(last["body"].as_str().unwrap().contains("expires_in_seconds"));
    }

    // Invite creation.
    let invite = ctx
        .send(
            "POST",
            "/api/accounts/invites",
            json!({"max_uses":2,"expires_in_seconds":3600,"note":"test","confirm":"CREATE INVITE CODE"}),
            &owner,
        )
        .await;
    assert_eq!(invite.status, StatusCode::OK, "{}", invite.raw);
    assert_eq!(invite.body["result"]["code"], "tinv_mock_secret_code");

    let audit_text = std::fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap_or_default();
    assert!(!audit_text.contains("tenr_mock_secret_ticket"));
    assert!(!audit_text.contains("tinv_mock_secret_code"));
    assert!(!audit_text.contains("tsvc_test_token_123"));

    // GM is not allowed to moderate accounts.
    let gm = ctx
        .create_admin(&owner, "db_gm", "password123", "gm")
        .await;
    let forbidden = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/status"),
            json!({"action":"disable","confirm":account_id}),
            &gm,
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
}

fn urlencoding(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
                c.to_string()
            } else {
                format!("%{:02X}", c as u8)
            }
        })
        .collect()
}

#[tokio::test]
async fn db_account_mutations_fail_closed_when_server_api_not_configured() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let list = ctx.get("/api/accounts?limit=1", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    assert_eq!(list.body["account_api_configured"], false);
    let Some(account) = list.body["accounts"].as_array().and_then(|a| a.first()) else {
        eprintln!("NOTE: database has no accounts; mutation fail-closed assertion skipped");
        return;
    };
    let account_id = account["account_id"].as_str().unwrap();
    let resp = ctx
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/status"),
            json!({"action":"suspend","reason":"test","confirm":account_id}),
            &owner,
        )
        .await;
    assert_eq!(resp.status, StatusCode::SERVICE_UNAVAILABLE, "{}", resp.raw);
    assert_eq!(resp.error_code().as_deref(), Some("DB_MODE_UNAVAILABLE"));
    assert!(resp.raw.to_lowercase().contains("account api"));

    // URL configured without a service token also fails closed.
    let ctx2 = start_db(Fixture::new(), &url, Some("http://127.0.0.1:1"), None).await;
    let owner2 = ctx2.owner().await;
    let resp2 = ctx2
        .send(
            "POST",
            &format!("/api/accounts/{account_id}/status"),
            json!({"action":"suspend","confirm":account_id}),
            &owner2,
        )
        .await;
    assert_eq!(resp2.status, StatusCode::SERVICE_UNAVAILABLE, "{}", resp2.raw);
    assert_eq!(resp2.error_code().as_deref(), Some("DB_MODE_UNAVAILABLE"));
}

// ---------------------------------------------------------------------------
// real PostgreSQL: Welcome Mail admin tables
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_welcome_config_uses_admin_tables_and_never_writes_local_json() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    use sqlx::Row;
    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let rt = ctx.state.db.as_ref().unwrap();

    let active_row = sqlx::query(
        "SELECT enabled, active_revision, updated_by FROM admin.welcome_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    let orig_enabled: bool = active_row.get("enabled");
    let orig_rev: Option<i64> = active_row.get("active_revision");
    let orig_by: Option<String> = active_row.get("updated_by");
    let max_rev: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(revision), 0) FROM admin.welcome_template_revisions",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();

    let state0 = ctx.get("/api/mail/welcome", &owner).await;
    assert_eq!(state0.status, StatusCode::OK, "{}", state0.raw);
    assert_eq!(state0.body["database_mode"], true);
    assert_eq!(state0.body["persistence"]["mode"], "database");
    assert!(state0.body["revisions"].is_array());
    assert!(state0.body["stats"]["ledger_source"]
        .as_str()
        .unwrap_or("")
        .contains("game.welcome_deliveries"));

    let subject = format!(
        "DB Welcome Test {} {}",
        std::process::id(),
        tinsley_blueprint::util::now_ms()
    );
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({
                "sender": "Tinsley Team",
                "subject": subject,
                "body": "Welcome from database mode",
                "attachments": []
            }),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    assert_eq!(draft.body["database_mode"], true);
    assert_eq!(draft.body["state"]["draft"]["subject"], subject);

    let bad_activate = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_activate.status, StatusCode::BAD_REQUEST);

    let activate = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(activate.status, StatusCode::OK, "{}", activate.raw);
    assert_eq!(activate.body["state"]["enabled"], true);
    let created_rev = activate.body["state"]["active"]["revision"]
        .as_i64()
        .expect("active revision");
    assert!(created_rev > max_rev, "new revision must be > baseline {max_rev}");
    assert_eq!(
        activate.body["state"]["active"]["template"]["subject"],
        subject
    );

    let (db_enabled, db_rev, db_subject): (bool, Option<i64>, String) = sqlx::query_as(
        "SELECT a.enabled, a.active_revision, v.template->>'subject' \
         FROM admin.welcome_active a \
         JOIN admin.welcome_template_revisions v ON v.revision = a.active_revision \
         WHERE a.singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    assert!(db_enabled);
    assert_eq!(db_rev, Some(created_rev));
    assert_eq!(db_subject, subject);

    let disable = ctx
        .send(
            "POST",
            "/api/mail/welcome/disable",
            json!({"confirm":"DISABLE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(disable.status, StatusCode::OK, "{}", disable.raw);
    assert_eq!(disable.body["state"]["enabled"], false);
    let enable = ctx
        .send(
            "POST",
            "/api/mail/welcome/enable",
            json!({"confirm":"ENABLE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(enable.status, StatusCode::OK, "{}", enable.raw);
    assert_eq!(enable.body["state"]["enabled"], true);

    // Test send writes admin.mail_* rows for a real DB account and never
    // creates an automatic entitlement or local history file.
    let accounts = ctx.get("/api/accounts?limit=1", &owner).await;
    let display = accounts.body["accounts"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|a| a["account"].as_str())
        .map(|s| s.to_string());
    let mut batch_id: Option<String> = None;
    let mut mail_id: Option<i64> = None;
    if let Some(display) = display {
        let bad_test = ctx
            .send(
                "POST",
                "/api/mail/welcome/test",
                json!({"account": display, "confirm":"WRONG", "source":"draft"}),
                &owner,
            )
            .await;
        assert_eq!(bad_test.status, StatusCode::BAD_REQUEST);
        let test = ctx
            .send(
                "POST",
                "/api/mail/welcome/test",
                json!({"account": display, "confirm":"SEND TEST WELCOME MAIL", "source":"draft"}),
                &owner,
            )
            .await;
        assert_eq!(test.status, StatusCode::OK, "{}", test.raw);
        assert_eq!(test.body["database_mode"], true);
        let b = test.body["batch_id"].as_str().unwrap().to_string();
        assert!(b.starts_with("welcome_test_"), "{b}");
        let id = test.body["mail_id"].as_i64().unwrap();
        assert!(id >= 1000, "admin mail id must be >=1000, got {id}");
        let row = sqlx::query(
            "SELECT m.subject, r.account_id::text AS account_id, r.account_label \
             FROM admin.mail_messages m JOIN admin.mail_recipients r ON r.mail_id = m.mail_id \
             WHERE m.mail_id = $1",
        )
        .bind(id)
        .fetch_one(rt.pool())
        .await
        .unwrap();
        let subj: String = row.get("subject");
        assert!(subj.starts_with("[Test] "), "{subj}");
        assert_eq!(row.get::<String, _>("account_id").len(), 36);
        batch_id = Some(b);
        mail_id = Some(id);
    }

    assert!(!ctx.fixture.bp.join("welcome_mail.json").exists());
    assert!(!ctx.fixture.bp.join("welcome_test_history.json").exists());
    assert!(!ctx.fixture.bp.join("welcome_deliveries.json").exists());

    // Cleanup only this test's disposable rows and restore the earlier active
    // pointer only if it still points at our revision (never clobber concurrent
    // baseline/admin changes).
    let cur_active: Option<i64> = sqlx::query_scalar(
        "SELECT active_revision FROM admin.welcome_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    if cur_active == Some(created_rev) {
        let _ = sqlx::query(
            "UPDATE admin.welcome_active SET enabled = $1, active_revision = $2, \
             updated_by = COALESCE($3, 'migration') WHERE singleton",
        )
        .bind(orig_enabled)
        .bind(orig_rev)
        .bind(orig_by)
        .execute(rt.pool())
        .await;
    }
    if let Some(b) = &batch_id {
        let _ = sqlx::query(
            "DELETE FROM admin.mail_recipients WHERE mail_id IN \
             (SELECT mail_id FROM admin.mail_messages WHERE batch_id = $1)",
        )
        .bind(b)
        .execute(rt.pool())
        .await;
        let _ = sqlx::query("DELETE FROM admin.mail_messages WHERE batch_id = $1")
            .bind(b)
            .execute(rt.pool())
            .await;
        let _ = sqlx::query("DELETE FROM admin.mail_batches WHERE batch_id = $1")
            .bind(b)
            .execute(rt.pool())
            .await;
    }
    let _ = mail_id;
    let _ = sqlx::query(
        "DELETE FROM admin.welcome_template_revisions \
         WHERE revision = $1 AND template->>'subject' = $2 AND created_by = 'owner'",
    )
    .bind(created_rev)
    .bind(&subject)
    .execute(rt.pool())
    .await;
}

// ---------------------------------------------------------------------------
// real PostgreSQL: reward policy + economy admin tables
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_reward_policy_and_economy_use_admin_version_tables() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    use sqlx::Row;
    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let rt = ctx.state.db.as_ref().unwrap();

    // --- snapshot baseline pointers ---
    let rp_active = sqlx::query(
        "SELECT active_version, updated_by FROM admin.reward_policy_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    let orig_rp_version: Option<i64> = rp_active.get("active_version");
    let orig_rp_by: Option<String> = rp_active.get("updated_by");
    let eco_active = sqlx::query(
        "SELECT profile_id, active_version, updated_by FROM admin.economy_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    let orig_eco_profile: Option<String> = eco_active.get("profile_id");
    let orig_eco_version: Option<i64> = eco_active.get("active_version");
    let orig_eco_by: Option<String> = eco_active.get("updated_by");

    // --- reward policy ---
    let p0 = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(p0.status, StatusCode::OK, "{}", p0.raw);
    let base_version = p0.body["version"].as_u64().unwrap();
    let mut policy = json!({
        "global": p0.body["global"],
        "categories": p0.body["categories"],
        "sources": p0.body["sources"],
        "protected_item_ids": p0.body["protected_item_ids"],
        "limits": p0.body["limits"],
    });
    policy["global"]["item_multiplier"] = json!(1.5);

    let bad = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": policy, "reason":"db test", "confirm":"APPLY"}),
            &owner,
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    let put = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": policy, "reason":"db mode test", "confirm":"APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(put.status, StatusCode::OK, "{}", put.raw);
    let put_version = put.body["version"].as_i64().unwrap();
    assert_eq!(put_version, (base_version + 1) as i64);
    assert_eq!(put.body["global"]["item_multiplier"], 1.5);

    let p1 = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(p1.body["version"], base_version + 1);
    assert_eq!(p1.body["global"]["item_multiplier"], 1.5);
    let preview = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({"source":"quest","category":"main_quest","base_rewards":[{"item_id":"5001","count":2}]}),
            &owner,
        )
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.raw);
    assert_eq!(preview.body["evaluated_policy"], "saved");
    assert_eq!(preview.body["saved_policy_version"], base_version + 1);

    let reset = ctx
        .send(
            "POST",
            "/api/rewards/reset",
            json!({"confirm":"RESET POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK, "{}", reset.raw);
    let reset_version = reset.body["version"].as_i64().unwrap();
    assert_eq!(reset_version, (base_version + 2) as i64);
    assert_eq!(reset.body["global"]["item_multiplier"], 1.0);

    let (db_active, db_max): (Option<i64>, i64) = sqlx::query_as(
        "SELECT (SELECT active_version FROM admin.reward_policy_active WHERE singleton), \
                (SELECT COALESCE(MAX(version), 0) FROM admin.reward_policy_versions)",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    assert_eq!(db_active, Some(reset_version));
    assert!(db_max >= reset_version);

    // --- economy profiles ---
    let e0 = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(e0.status, StatusCode::OK, "{}", e0.raw);
    assert_eq!(e0.body["database_mode"], true);
    let default_seen = e0.body["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["is_default"] == true);
    assert!(default_seen, "default profile must remain visible: {}", e0.raw);

    let name = format!("DB Eco Test {} {}", std::process::id(), tinsley_blueprint::util::now_ms());
    let created = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name": name, "description":"db", "fields":{"vitality_cap":100}}),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("eco_"));
    assert_eq!(created.body["version"], 1);
    assert_eq!(created.body["unsupported_fields"].as_array().unwrap().len(), 1);

    let dup = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name": name, "description":"dup", "fields":{}}),
            &owner,
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);

    let updated = ctx
        .send(
            "PUT",
            &format!("/api/economy/profiles/{id}"),
            json!({
                "name": name,
                "description": "db v2",
                "fields": {
                    "stamina_regen_max": 300,
                    "max_stamina": 5000,
                    "stamina_regen_interval_seconds": 120,
                    "vitality_cap": 100
                }
            }),
            &owner,
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.raw);
    assert_eq!(updated.body["version"], 2);
    assert_eq!(updated.body["applied_fields"].as_array().unwrap().len(), 3);

    let bad_act = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/activate"),
            json!({"confirm":"ACTIVATE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_act.status, StatusCode::BAD_REQUEST);
    let act = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/activate"),
            json!({"confirm":"ACTIVATE PROFILE"}),
            &owner,
        )
        .await;
    assert_eq!(act.status, StatusCode::OK, "{}", act.raw);
    assert_eq!(act.body["active_profile_id"], id);
    let list1 = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(list1.body["active_profile_id"], id);
    let db_profile = sqlx::query("SELECT profile->>'version' AS v FROM admin.economy_profiles WHERE profile_id = $1")
        .bind(&id)
        .fetch_one(rt.pool())
        .await
        .unwrap();
    let version_s: String = db_profile.get("v");
    assert_eq!(version_s, "2");

    let deact = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/deactivate"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(deact.status, StatusCode::OK, "{}", deact.raw);
    assert_eq!(deact.body["active_profile_id"], "default");
    let list2 = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(list2.body["active_profile_id"], "default");

    assert!(!ctx.fixture.bp.join("reward_policy.json").exists());
    assert!(!ctx.fixture.bp.join("economy_profiles.json").exists());
    assert!(!ctx.fixture.bp.join("economy_active.json").exists());

    // --- cleanup and restore baseline pointers (only this test's rows) ---
    let cur_rp: Option<i64> = sqlx::query_scalar(
        "SELECT active_version FROM admin.reward_policy_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    if cur_rp == Some(reset_version) {
        let _ = sqlx::query(
            "UPDATE admin.reward_policy_active SET active_version = $1, \
             updated_by = COALESCE($2, 'migration') WHERE singleton",
        )
        .bind(orig_rp_version)
        .bind(orig_rp_by)
        .execute(rt.pool())
        .await;
    }
    let _ = sqlx::query(
        "DELETE FROM admin.reward_policy_versions \
         WHERE version = ANY($1) AND created_by = 'owner'",
    )
    .bind(vec![put_version, reset_version])
    .execute(rt.pool())
    .await;
    let _ = sqlx::query(
        "UPDATE admin.economy_active SET profile_id = $1, active_version = $2, \
         updated_by = COALESCE($3, 'migration') WHERE singleton",
    )
    .bind(orig_eco_profile)
    .bind(orig_eco_version)
    .bind(orig_eco_by)
    .execute(rt.pool())
    .await;
    let _ = sqlx::query("DELETE FROM admin.economy_profiles WHERE profile_id = $1")
        .bind(&id)
        .execute(rt.pool())
        .await;
}

// ---------------------------------------------------------------------------
// real PostgreSQL: fail-closed unsupported operations + capabilities
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_mode_unsupported_file_mutations_fail_closed_without_local_writes() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let owner_dev = ctx.enable_dev(&owner).await;

    let cp = ctx
        .send(
            "POST",
            "/api/archive/checkpoints",
            json!({"name":"db_cp_should_not_exist","account":"alice","kind":"manual"}),
            &owner,
        )
        .await;
    assert_eq!(cp.status, StatusCode::SERVICE_UNAVAILABLE, "{}", cp.raw);
    assert_eq!(cp.error_code().as_deref(), Some("DB_MODE_UNAVAILABLE"));

    let clone = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint":"x","target_account":"qa_x","confirm":"CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(clone.status, StatusCode::SERVICE_UNAVAILABLE);
    let restore = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"x","account":"alice","confirm":"RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(restore.status, StatusCode::SERVICE_UNAVAILABLE);

    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({"recipients":"alice","subject":"x","body":"y","attachments":[],"confirm":"SEND"}),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::SERVICE_UNAVAILABLE, "{}", send.raw);
    assert_eq!(send.error_code().as_deref(), Some("DB_MODE_UNAVAILABLE"));

    let dev_items = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":1,"count":1,"confirm":"EDIT PLAYER"}),
            &owner_dev,
        )
        .await;
    assert_eq!(dev_items.status, StatusCode::SERVICE_UNAVAILABLE, "{}", dev_items.raw);
    let dev_wallet = ctx
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"1","delta":1,"confirm":"EDIT PLAYER"}),
            &owner_dev,
        )
        .await;
    assert_eq!(dev_wallet.status, StatusCode::SERVICE_UNAVAILABLE, "{}", dev_wallet.raw);

    assert!(!ctx
        .fixture
        .data
        .join("checkpoints")
        .join("db_cp_should_not_exist")
        .exists());
    for name in [
        "mail.json",
        "mail_deliveries.json",
        "welcome_mail.json",
        "welcome_test_history.json",
        "reward_policy.json",
        "economy_profiles.json",
        "economy_active.json",
    ] {
        assert!(
            !ctx.fixture.bp.join(name).exists(),
            "unsupported DB-mode operation wrote local file {name}"
        );
    }

    let caps = ctx.get("/api/capabilities", &owner).await;
    assert_eq!(caps.status, StatusCode::OK);
    let features = caps.body["features"].as_array().unwrap();
    let feature = |id: &str| features.iter().find(|f| f["id"] == id).cloned();
    let db = feature("database_mode").expect("database_mode feature");
    assert_eq!(db["status"], "implemented");
    let status_mgmt = feature("account_status_management").unwrap();
    assert_eq!(status_mgmt["status"], "unavailable");
    assert!(status_mgmt["note"].as_str().unwrap().contains("fail closed"));
    assert_eq!(feature("players").unwrap()["note"]
        .as_str()
        .unwrap()
        .contains("Database mode"), true);
    assert_eq!(feature("sparrow_post_mail").unwrap()["status"], "partial");
    assert_eq!(feature("archive_checkpoints").unwrap()["status"], "partial");
    assert_eq!(feature("welcome_mail").unwrap()["status"], "implemented");
}

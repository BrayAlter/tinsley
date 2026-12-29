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
use tinsley_blueprint::config::{DbModeConfig, ProtectedAccountsConfig};
use tinsley_blueprint::{build_router, AppState};

const SYNTHETIC_PROTECTED_A: &str = "00000000-0000-4000-8000-0000000000a1";
const SYNTHETIC_PROTECTED_B: &str = "00000000-0000-4000-8000-0000000000b2";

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
    start_db_with_protected(fixture, url, api_url, token, None).await
}

async fn start_db_with_protected(
    fixture: Fixture,
    url: &str,
    api_url: Option<&str>,
    token: Option<&str>,
    protected_accounts: Option<ProtectedAccountsConfig>,
) -> TestCtx {
    let mut cfg = fixture.config();
    cfg.db = DbModeConfig::enabled_for_test(url, api_url, token).expect("valid DB config");
    cfg.protected_accounts = protected_accounts.unwrap_or_else(|| {
        ProtectedAccountsConfig::from_raw(Some(SYNTHETIC_PROTECTED_A))
    });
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
    let idempotency_key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    st.requests.lock().unwrap().push(json!({
        "method": method.to_string(),
        "path": path,
        "authorization": auth,
        "idempotency_key": idempotency_key,
        "body": body_text,
    }));
    let id = path.split('/').nth(4).unwrap_or("").to_string();
    let resp = if path == "/account-api/v1/accounts" && method == Method::POST {
        let username = body_json
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("mock");
        json!({
            "account_id": "01a2bd2a-0000-7000-8000-000000000001",
            "username_norm": username.to_ascii_lowercase(),
            "username_display": username,
            "role_id": 123,
            "status": "active",
            "state_rev": 0,
            "existing_account": false,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z",
            "active_session": false,
            "idempotent_replay": false,
        })
    } else if path.ends_with("/credential-reset") {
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
    assert_eq!(alice.body["uid"], "12345");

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
    assert_eq!(status_of("account_directory"), "unavailable");
    assert_eq!(status_of("invite_creation"), "unavailable");
    assert_eq!(status_of("sparrow_post_mail"), "implemented");
    assert_eq!(status_of("players"), "implemented");
    let directory = features
        .iter()
        .find(|f| f["id"] == "account_directory")
        .expect("account_directory feature in file mode");
    assert!(directory["technical"]["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "GET /api/accounts"));
    assert!(directory["diagnostics"]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b.as_str().unwrap_or("").contains("explicit database mode")));

    // New G4 database-only endpoints fail closed in default file mode.
    let health = ctx.get("/api/database/health", &owner).await;
    assert_eq!(health.status, StatusCode::SERVICE_UNAVAILABLE, "{}", health.raw);
    assert_eq!(health.error_code().as_deref(), Some("DB_MODE_UNAVAILABLE"));

    // File-mode audit response shape stays local (no database merge keys).
    let audit = ctx.get("/api/audit?limit=5", &owner).await;
    assert_eq!(audit.status, StatusCode::OK, "{}", audit.raw);
    assert!(audit.body.get("database_mode").is_none());
    assert!(audit.body.get("sources").is_none());

    // File-mode mail options still come from the staged data directory.
    let opts = ctx.get("/api/mail/options", &owner).await;
    assert_eq!(opts.status, StatusCode::OK, "{}", opts.raw);
    assert!(opts.body.get("database_mode").is_none());
    let names: Vec<String> = opts.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect();
    assert!(names.contains(&"alice".to_string()), "{names:?}");

    // File-mode quest inspector remains local-save backed.
    let quest = ctx.get("/api/quests/inspect?account=alice", &owner).await;
    assert_eq!(quest.status, StatusCode::OK, "{}", quest.raw);
    assert_eq!(quest.body["account"], "alice");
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
    let first = accounts
        .iter()
        .find(|a| a["protected"] != true)
        .unwrap_or(&accounts[0]);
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

#[tokio::test]
async fn db_protected_account_and_account_creation_and_capability_metadata() {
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
    let protected_id = ctx
        .state
        .cfg
        .protected_accounts
        .ids()
        .first()
        .cloned()
        .expect("TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS must be configured for DB-mode tests");

    // Configured protected account: every mutation is refused before any server
    // API call or audit write (409 PROTECTED_ACCOUNT).
    for (path, body) in [
        (
            format!("/api/accounts/{protected_id}/status"),
            json!({"action": "suspend", "reason": "must be refused", "confirm": protected_id}),
        ),
        (
            format!("/api/accounts/{protected_id}/status"),
            json!({"action": "delete", "confirm": protected_id}),
        ),
        (
            format!("/api/accounts/{protected_id}/sessions/revoke"),
            json!({"confirm": "REVOKE SESSIONS"}),
        ),
        (
            format!("/api/accounts/{protected_id}/credential-reset"),
            json!({"confirm": "RESET CREDENTIAL"}),
        ),
    ] {
        let resp = ctx.send("POST", &path, body, &owner).await;
        assert_eq!(resp.status, StatusCode::CONFLICT, "{}: {}", path, resp.raw);
        assert_eq!(resp.error_code().as_deref(), Some("PROTECTED_ACCOUNT"), "{}", resp.raw);
    }
    assert!(
        requests.lock().unwrap().is_empty(),
        "protected account refusal must not reach the server account API"
    );
    let audit_text = std::fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap_or_default();
    assert!(
        !audit_text.contains(protected_id.as_str()),
        "refused mutation must not audit as success"
    );

    // Account list/detail annotate the protected account.
    let list = ctx.get("/api/accounts?limit=500", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    let protected_accounts = list.body["protected_accounts"].as_array().unwrap();
    assert!(protected_accounts
        .iter()
        .any(|v| v.as_str() == Some(protected_id.as_str())));
    assert_eq!(list.body["protected_account_config"]["valid"], true);
    for account in list.body["accounts"].as_array().unwrap() {
        if let Some(obj) = account.as_object() {
            assert!(obj.get("protected").is_some(), "missing protected flag: {account}");
            if account["account_id"].as_str() == Some(protected_id.as_str()) {
                assert_eq!(account["protected"], true);
                assert!(account.get("mutation_gate").is_some());
            }
        }
    }

    // Account creation proxy: confirm required, password never logged/audited,
    // Idempotency-Key forwarded, owner/admin only.
    let bad_confirm = ctx
        .send(
            "POST",
            "/api/accounts",
            json!({"username": "g4_probe_one", "password": "Disposable-Pass-2026!", "confirm": "wrong"}),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    assert!(requests.lock().unwrap().is_empty());

    let created = ctx
        .send(
            "POST",
            "/api/accounts",
            json!({
                "username": "g4_probe_one",
                "password": "Disposable-Pass-2026!",
                "confirm": "CREATE ACCOUNT",
                "idempotency_key": "g4-idem-1"
            }),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    assert_eq!(created.body["via"], "server_account_api");
    assert_eq!(created.body["result"]["username_norm"], "g4_probe_one");
    {
        let reqs = requests.lock().unwrap();
        let last = reqs.last().unwrap();
        assert_eq!(last["method"], "POST");
        assert_eq!(last["path"], "/account-api/v1/accounts");
        assert_eq!(last["authorization"], "Bearer tsvc_test_token_123");
        assert_eq!(last["idempotency_key"], "g4-idem-1");
        let sent = last["body"].as_str().unwrap();
        assert!(sent.contains("g4_probe_one"));
        assert!(sent.contains("Disposable-Pass-2026!"));
    }
    let audit_text = std::fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap_or_default();
    assert!(audit_text.contains("accounts.create"));
    assert!(!audit_text.contains("Disposable-Pass-2026!"));
    assert!(!audit_text.contains("tsvc_test_token_123"));

    // GM cannot create accounts.
    let gm = ctx.create_admin(&owner, "db_gm_create", "password123", "gm").await;
    let forbidden = ctx
        .send(
            "POST",
            "/api/accounts",
            json!({"username": "g4_probe_gm", "password": "Disposable-Pass-2026!", "confirm": "CREATE ACCOUNT"}),
            &gm,
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    // Capability metadata: user-facing notes carry no implementation internals;
    // technical/diagnostics metadata carries endpoints, storage, migrations and
    // exact blockers. Account creation is implemented only when the API is
    // configured; Developer Mode gameplay edits stay fail-closed.
    let caps = ctx.get("/api/capabilities", &owner).await;
    assert_eq!(caps.status, StatusCode::OK);
    assert_eq!(caps.body["mode"], "database");
    assert_eq!(caps.body["database_mode"], true);
    assert_eq!(caps.body["account_api_configured"], true);
    assert_eq!(caps.body["phase"], "Phase III");
    assert_eq!(caps.body["stage"], "G4");
    let features = caps.body["features"].as_array().unwrap();
    let feature = |id: &str| features.iter().find(|f| f["id"] == id).cloned();
    for f in features {
        let note = f["note"].as_str().unwrap_or("");
        for forbidden in ["game.v_", "ops.v_", "access.v_", "admin.", "migration 000", "0006", "0007"] {
            assert!(
                !note.contains(forbidden),
                "capability {} note leaks technical detail {forbidden}: {note}",
                f["id"]
            );
        }
        assert!(f.get("technical").is_some(), "capability {} missing technical metadata", f["id"]);
        assert!(f.get("diagnostics").is_some(), "capability {} missing diagnostics metadata", f["id"]);
        assert!(f["technical"].get("endpoints").is_some(), "{}", f["id"]);
        assert!(f["technical"].get("storage").is_some(), "{}", f["id"]);
        assert!(f["diagnostics"].get("blockers").is_some(), "{}", f["id"]);
    }
    let creation = feature("account_creation").expect("account_creation feature");
    assert_eq!(creation["status"], "implemented");
    assert!(creation["technical"]["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "POST /api/accounts"));
    let dev = feature("developer_mode").expect("developer_mode feature");
    assert_eq!(dev["status"], "unavailable");
    let blockers = dev["diagnostics"]["blockers"].as_array().unwrap();
    assert!(!blockers.is_empty());
    assert!(blockers.iter().any(|b| b
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .contains("admin gameplay command api")));
    let server_cmds = feature("admin_gameplay_commands").expect("admin_gameplay_commands feature");
    assert_eq!(server_cmds["status"], "unavailable");
    assert!(server_cmds["diagnostics"]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b.as_str().unwrap_or("").contains("No server gameplay/admin command API")));

    // All 14 G4 account/gameplay/archive routes are represented accurately in
    // capability technical metadata.
    let all_endpoints: Vec<String> = features
        .iter()
        .flat_map(|f| {
            f["technical"]["endpoints"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
        .collect();
    let g4_routes = [
        "GET /api/accounts",
        "POST /api/accounts",
        "GET /api/accounts/invites",
        "POST /api/accounts/invites",
        "GET /api/accounts/registration-policy",
        "GET /api/accounts/{id}",
        "POST /api/accounts/{id}/status",
        "POST /api/accounts/{id}/sessions/revoke",
        "POST /api/accounts/{id}/credential-reset",
        "POST /api/players/{account}/dev/items",
        "POST /api/players/{account}/dev/wallet",
        "POST /api/archive/checkpoints",
        "POST /api/archive/clone",
        "POST /api/archive/restore",
    ];
    for route in g4_routes {
        assert!(
            all_endpoints.iter().any(|e| e == route),
            "missing G4 route in capability metadata: {route}"
        );
    }
    let directory = feature("account_directory").expect("account_directory feature");
    assert_eq!(directory["status"], "implemented");
    for route in [
        "GET /api/accounts",
        "GET /api/accounts/{id}",
        "GET /api/accounts/invites",
        "GET /api/accounts/registration-policy",
    ] {
        assert!(directory["technical"]["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == route));
    }
    let invite_create = feature("invite_creation").expect("invite_creation feature");
    assert_eq!(invite_create["status"], "implemented");
    assert!(invite_create["technical"]["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "POST /api/accounts/invites"));
    for id in [
        "account_creation",
        "account_status_management",
        "password_reset",
        "kick_player",
        "invite_creation",
    ] {
        assert_eq!(feature(id).unwrap()["status"], "implemented", "{id}");
    }
    for id in ["developer_mode", "admin_gameplay_commands"] {
        assert_eq!(feature(id).unwrap()["status"], "unavailable", "{id}");
        assert!(!feature(id).unwrap()["diagnostics"]["blockers"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}

#[tokio::test]
async fn db_synthetic_protected_account_refusal_and_normal_admin() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    let (api_url, requests) = start_mock_api().await;
    let protected = ProtectedAccountsConfig::from_raw(Some(&format!(
        "{SYNTHETIC_PROTECTED_A},{SYNTHETIC_PROTECTED_B}"
    )));
    let ctx = start_db_with_protected(
        Fixture::new(),
        &url,
        Some(&api_url),
        Some("tsvc_test_token_123"),
        Some(protected),
    )
    .await;
    let owner = ctx.owner().await;

    let list = ctx.get("/api/accounts?limit=500", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    assert_eq!(
        list.body["protected_accounts"],
        json!([SYNTHETIC_PROTECTED_A, SYNTHETIC_PROTECTED_B])
    );
    assert_eq!(list.body["protected_account_config"]["valid"], true);
    assert_eq!(list.body["protected_account_config"]["count"], 2);
    assert!(list.body["protected_account_config"]["error"].is_null());

    // Every mutation of a configured protected UUID is refused with 409 before
    // any server API request, audit write or state change.
    for (path, body) in [
        (
            format!("/api/accounts/{SYNTHETIC_PROTECTED_A}/status"),
            json!({"action": "suspend", "reason": "synthetic refusal", "confirm": SYNTHETIC_PROTECTED_A}),
        ),
        (
            format!("/api/accounts/{SYNTHETIC_PROTECTED_B}/status"),
            json!({"action": "delete", "confirm": SYNTHETIC_PROTECTED_B}),
        ),
        (
            format!("/api/accounts/{SYNTHETIC_PROTECTED_A}/sessions/revoke"),
            json!({"confirm": "REVOKE SESSIONS"}),
        ),
        (
            format!("/api/accounts/{SYNTHETIC_PROTECTED_B}/credential-reset"),
            json!({"confirm": "RESET CREDENTIAL"}),
        ),
    ] {
        let resp = ctx.send("POST", &path, body, &owner).await;
        assert_eq!(resp.status, StatusCode::CONFLICT, "{}: {}", path, resp.raw);
        assert_eq!(
            resp.error_code().as_deref(),
            Some("PROTECTED_ACCOUNT"),
            "{}",
            resp.raw
        );
    }
    assert!(
        requests.lock().unwrap().is_empty(),
        "synthetic protected refusal must not reach the server account API"
    );
    let audit_text = std::fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap_or_default();
    assert!(!audit_text.contains(SYNTHETIC_PROTECTED_A));
    assert!(!audit_text.contains(SYNTHETIC_PROTECTED_B));

    // Ordinary accounts remain administrable through the server account API.
    let created = ctx
        .send(
            "POST",
            "/api/accounts",
            json!({
                "username": "g4_synthetic_probe",
                "password": "Disposable-Pass-2026!",
                "confirm": "CREATE ACCOUNT"
            }),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let disposable_id = created.body["result"]["account_id"]
        .as_str()
        .expect("mock created account id")
        .to_string();
    let status = ctx
        .send(
            "POST",
            &format!("/api/accounts/{disposable_id}/status"),
            json!({"action": "suspend", "reason": "synthetic admin probe", "confirm": disposable_id}),
            &owner,
        )
        .await;
    assert_eq!(status.status, StatusCode::OK, "{}", status.raw);
    assert_eq!(status.body["via"], "server_account_api");

    let invite = ctx
        .send(
            "POST",
            "/api/accounts/invites",
            json!({"confirm": "CREATE INVITE CODE", "max_uses": 1}),
            &owner,
        )
        .await;
    assert_eq!(invite.status, StatusCode::OK, "{}", invite.raw);
}

#[tokio::test]
async fn db_missing_or_malformed_protected_config_fails_closed() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    let (api_url, requests) = start_mock_api().await;
    let target = "00000000-0000-4000-8000-0000000000c3";

    for (label, protected) in [
        ("missing", ProtectedAccountsConfig::from_raw(None)),
        (
            "malformed",
            ProtectedAccountsConfig::from_raw(Some("not-a-uuid")),
        ),
        ("empty", ProtectedAccountsConfig::from_raw(Some("  "))),
    ] {
        let ctx = start_db_with_protected(
            Fixture::new(),
            &url,
            Some(&api_url),
            Some("tsvc_test_token_123"),
            Some(protected),
        )
        .await;
        let owner = ctx.owner().await;

        let list = ctx.get("/api/accounts?limit=10", &owner).await;
        assert_eq!(list.status, StatusCode::OK, "{label}: {}", list.raw);
        assert_eq!(list.body["protected_account_config"]["valid"], false, "{label}");
        assert_eq!(list.body["protected_account_config"]["count"], 0, "{label}");
        let config_error = list.body["protected_account_config"]["error"]
            .as_str()
            .unwrap_or("");
        assert!(
            config_error.contains("TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS"),
            "{label}: {config_error}"
        );
        assert!(config_error.contains("fail closed"), "{label}: {config_error}");

        for (path, body) in [
            (
                format!("/api/accounts/{target}/status"),
                json!({"action": "suspend", "reason": "must fail closed", "confirm": target}),
            ),
            (
                format!("/api/accounts/{target}/status"),
                json!({"action": "delete", "confirm": target}),
            ),
            (
                format!("/api/accounts/{target}/sessions/revoke"),
                json!({"confirm": "REVOKE SESSIONS"}),
            ),
            (
                format!("/api/accounts/{target}/credential-reset"),
                json!({"confirm": "RESET CREDENTIAL"}),
            ),
            (
                "/api/accounts".to_string(),
                json!({
                    "username": "g4_should_not_exist",
                    "password": "Disposable-Pass-2026!",
                    "confirm": "CREATE ACCOUNT"
                }),
            ),
            (
                "/api/accounts/invites".to_string(),
                json!({"confirm": "CREATE INVITE CODE", "max_uses": 1}),
            ),
        ] {
            let resp = ctx.send("POST", &path, body, &owner).await;
            assert_eq!(
                resp.status,
                StatusCode::SERVICE_UNAVAILABLE,
                "{label} {}: {}",
                path,
                resp.raw
            );
            assert_eq!(
                resp.error_code().as_deref(),
                Some("PROTECTED_ACCOUNT_CONFIG_INVALID"),
                "{label} {}: {}",
                path,
                resp.raw
            );
            let msg = resp.body["error"]["message"].as_str().unwrap_or("");
            assert!(
                msg.contains("TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS"),
                "{label}: {msg}"
            );
            assert!(msg.contains("fail closed"), "{label}: {msg}");
        }
        assert!(
            requests.lock().unwrap().is_empty(),
            "{label}: misconfigured protection must not reach the server account API"
        );
        let audit_text =
            std::fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap_or_default();
        assert!(
            !audit_text.contains("accounts."),
            "{label}: refused mutations must not audit as success"
        );

        let caps = ctx.get("/api/capabilities", &owner).await;
        assert_eq!(caps.status, StatusCode::OK, "{label}: {}", caps.raw);
        assert_eq!(caps.body["protected_account_config"]["valid"], false, "{label}");
        let error = caps.body["protected_account_config"]["error"]
            .as_str()
            .unwrap_or("");
        assert!(error.contains("TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS"), "{label}: {error}");
        let features = caps.body["features"].as_array().unwrap();
        for id in [
            "account_creation",
            "account_status_management",
            "password_reset",
            "kick_player",
            "invite_creation",
        ] {
            let feature = features
                .iter()
                .find(|f| f["id"] == id)
                .unwrap_or_else(|| panic!("{label}: missing capability {id}"));
            assert_eq!(feature["status"], "unavailable", "{label}: {id}");
            let note = feature["note"].as_str().unwrap_or("");
            assert!(
                note.contains("PROTECTED_ACCOUNT_CONFIG_INVALID"),
                "{label}: {id} note: {note}"
            );
        }

        let health = ctx.get("/api/database/health", &owner).await;
        assert_eq!(health.status, StatusCode::OK, "{label}: {}", health.raw);
        assert_eq!(health.body["ok"], false, "{label}");
        assert_ne!(health.body["status"], "ok", "{label}");
        assert_eq!(health.body["protected_account_config"]["valid"], false, "{label}");
        let check = health.body["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "protected_account_config")
            .unwrap_or_else(|| panic!("{label}: missing protected_account_config health check"));
        assert_eq!(check["ok"], false, "{label}");
        assert!(
            check["note"]
                .as_str()
                .unwrap_or("")
                .contains("PROTECTED_ACCOUNT_CONFIG_INVALID"),
            "{label}: {}",
            check["note"]
        );
    }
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
    let list = ctx.get("/api/accounts?limit=500", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    assert_eq!(list.body["account_api_configured"], false);
    // Choose a non-protected account: configured protected accounts are refused
    // with 409 PROTECTED_ACCOUNT before the account-API configuration check,
    // which is covered separately by db_protected_account_and_account_creation*.
    let Some(account) = list.body["accounts"]
        .as_array()
        .and_then(|a| a.iter().find(|account| account["protected"] != true))
    else {
        eprintln!(
            "NOTE: database has no non-protected accounts; mutation fail-closed assertion skipped"
        );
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
// real PostgreSQL: Welcome rev2 5-attachment snapshot + claim-once API flow
// ---------------------------------------------------------------------------

fn stage_welcome_entities(fx: &Fixture) {
    use std::fs;
    use std::path::Path;
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/blueprint/entities.json");
    let dst = fx.data.join("blueprint").join("entities.json");
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::copy(&src, &dst).expect("copy entities.json into fixture");
    fs::create_dir_all(fx.data.join("blueprint").join("assets")).unwrap();
}

fn server_database_url() -> Option<String> {
    for key in ["TINSLEY_TEST_SERVER_URL", "TINSLEY_DATABASE_URL"] {
        if let Ok(v) = std::env::var(key) {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

#[tokio::test]
async fn db_welcome_rev2_five_attachments_fresh_account_claim_once_and_semantics() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    use sqlx::Row;
    let fx = Fixture::new();
    stage_welcome_entities(&fx);
    let ctx = start_db(fx, &url, None, None).await;
    let owner = ctx.owner().await;
    let rt = ctx.state.db.as_ref().unwrap();

    // Preserve previous singleton state for cleanup.
    let active_row = sqlx::query(
        "SELECT enabled, active_revision, updated_by FROM admin.welcome_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    let orig_enabled: bool = active_row.get("enabled");
    let orig_rev: Option<i64> = active_row.get("active_revision");
    let orig_by: Option<String> = active_row.get("updated_by");

    let tag = format!("bpw{}", tinsley_blueprint::util::now_ms());
    let rev1_subject = format!("Blueprint Welcome rev1 {tag}");
    let rev2_subject = format!("Blueprint Welcome rev2 {tag}");

    // rev1: empty attachments, activated first.
    let draft1 = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({
                "sender": "Tinsley Team",
                "subject": rev1_subject,
                "body": "rev1 empty snapshot",
                "attachments": []
            }),
            &owner,
        )
        .await;
    assert_eq!(draft1.status, StatusCode::OK, "{}", draft1.raw);
    let activate1 = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(activate1.status, StatusCode::OK, "{}", activate1.raw);
    let rev1 = activate1.body["state"]["active"]["revision"]
        .as_i64()
        .expect("rev1 revision");
    assert_eq!(activate1.body["state"]["stats"]["active_template_revision"], rev1);
    assert_eq!(activate1.body["state"]["stats"]["active_attachment_count"], 0);
    assert_eq!(activate1.body["state"]["active"]["attachment_count"], 0);

    // Semantics copy is present in the state response.
    let semantics = &activate1.body["state"]["delivery_semantics"];
    assert!(semantics["summary"]
        .as_str()
        .unwrap_or("")
        .contains("immutable snapshot"));
    assert!(semantics["active_changes_scope"]
        .as_str()
        .unwrap_or("")
        .contains("only accounts registered after"));
    assert!(semantics["empty_snapshot_no_backfill"]
        .as_str()
        .unwrap_or("")
        .contains("does NOT backfill"));
    assert!(semantics["claim_semantics"]
        .as_str()
        .unwrap_or("")
        .contains("exactly once"));

    // rev2: five real catalog attachments, including the root-cause set.
    let attachments = json!([
        {"item_id": "11051509", "count": 1},
        {"item_id": "11801509", "count": 6},
        {"item_id": "21100005", "count": 1000},
        {"item_id": "21100002", "count": 1000},
        {"item_id": "12053003", "count": 6}
    ]);
    let draft2 = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({
                "sender": "Tinsley Team",
                "subject": rev2_subject,
                "body": "rev2 five attachments",
                "attachments": attachments
            }),
            &owner,
        )
        .await;
    assert_eq!(draft2.status, StatusCode::OK, "{}", draft2.raw);
    assert_eq!(draft2.body["preview"]["attachments_resolved"].as_array().unwrap().len(), 5);
    let activate2 = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(activate2.status, StatusCode::OK, "{}", activate2.raw);
    let rev2 = activate2.body["state"]["active"]["revision"]
        .as_i64()
        .expect("rev2 revision");
    assert!(rev2 > rev1);
    assert_eq!(activate2.body["state"]["stats"]["active_template_revision"], rev2);
    assert_eq!(activate2.body["state"]["stats"]["active_attachment_count"], 5);
    assert_eq!(activate2.body["state"]["active"]["attachment_count"], 5);
    assert_eq!(
        activate2.body["state"]["active"]["template"]["attachments"],
        attachments
    );
    // Every revision response carries its own attachment_count.
    let rev2_entry = activate2.body["state"]["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["revision"] == rev2)
        .expect("rev2 in revisions");
    assert_eq!(rev2_entry["attachment_count"], 5);
    let rev1_entry = activate2.body["state"]["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["revision"] == rev1)
        .expect("rev1 in revisions");
    assert_eq!(rev1_entry["attachment_count"], 0);

    // Sparrow Post responses carry claim semantics copy too.
    let mail = ctx.get("/api/mail", &owner).await;
    assert_eq!(mail.status, StatusCode::OK, "{}", mail.raw);
    assert!(mail.body["claim_semantics"]["claim_once"]
        .as_str()
        .unwrap_or("")
        .contains("exactly once"));
    assert!(mail.body["claim_semantics"]["delivery_snapshot"]
        .as_str()
        .unwrap_or("")
        .contains("snapshotted at dispatch time"));

    // Fresh disposable DB account registered AFTER rev2 activation.
    let Some(server_url) = server_database_url() else {
        eprintln!(
            "SKIP fresh-account portion: set TINSLEY_TEST_SERVER_URL (tinsley_server role) to run"
        );
        return;
    };
    use tinsley_store::{
        G3WriteOptions, RegisterAccountRequest, RegistrationPolicy, SecondLoginPolicy, Store,
        StoreConfig,
    };
    let server = Store::connect(&server_url, StoreConfig::default())
        .await
        .expect("connect as tinsley_server");
    server
        .set_registration_policy(RegistrationPolicy::OperatorOnly, "welcome-test")
        .await
        .expect("operator policy");
    let uname = format!("bpwacct{}", tinsley_blueprint::util::now_ms());
    let resp = server
        .register_account(&RegisterAccountRequest {
            username: uname.clone(),
            password: "G2-Verified-Passphrase-2026!".to_string(),
            display_name: None,
            invite_code: None,
            policy: RegistrationPolicy::OperatorOnly,
            actor: "operator:welcome-test".to_string(),
            idempotency_key: None,
            existing_account: false,
        })
        .await
        .expect("register fresh disposable account");
    let w = resp.welcome.as_ref().expect("fresh account welcome entitlement");
    assert_eq!(w.template_revision, rev2, "fresh account snapshots rev2");
    assert_eq!(w.attachments, attachments, "all 5 rev2 attachments delivered");
    assert_eq!(w.attachments.as_array().unwrap().len(), 5);
    let mail_id = w.mail_id;

    // Stored delivery row (server role) has rev2 + 5 attachments, unclaimed.
    let row = sqlx::query(
        "SELECT template_revision, attachments, jsonb_array_length(attachments) AS n, \
                entitlement_key, mode, claimed_at IS NOT NULL AS claimed \
         FROM game.welcome_deliveries WHERE account_id = $1",
    )
    .bind(resp.account_id)
    .fetch_one(server.pool())
    .await
    .expect("fresh welcome row");
    assert_eq!(row.get::<i64, _>("template_revision"), rev2);
    assert_eq!(row.get::<serde_json::Value, _>("attachments"), attachments);
    assert_eq!(row.get::<i32, _>("n"), 5);
    assert_eq!(
        row.get::<String, _>("entitlement_key"),
        format!("welcome:automatic:{}", resp.account_id)
    );
    assert_eq!(row.get::<String, _>("mode"), "automatic");
    assert!(!row.get::<bool, _>("claimed"));

    // Blueprint state/stats now lists the fresh delivery row.
    let state_after_register = ctx.get("/api/mail/welcome", &owner).await;
    assert_eq!(state_after_register.status, StatusCode::OK);
    let auto = state_after_register.body["stats"]["automatic"]
        .as_array()
        .unwrap();
    let entry = auto
        .iter()
        .find(|e| e["mail_id"].as_i64() == Some(mail_id))
        .expect("fresh delivery in Blueprint stats");
    assert_eq!(entry["account"], json!(uname));
    assert_eq!(
        entry["entitlement_key"],
        json!(format!("welcome:automatic:{}", resp.account_id))
    );
    assert!(entry["claimed_at_ms"].is_null());
    // Database-mode Blueprint grant cannot read per-delivery snapshot metadata.
    assert!(entry["template_revision"].is_null());
    assert!(entry["attachment_count"].is_null());
    assert_eq!(entry["snapshot_metadata_available"], false);
    assert_eq!(
        state_after_register.body["stats"]["snapshot_metadata_available"],
        false
    );
    assert_eq!(
        state_after_register.body["stats"]["active_template_revision"],
        rev2
    );
    assert_eq!(
        state_after_register.body["stats"]["active_attachment_count"],
        5
    );
    let metadata_note = state_after_register.body["stats"]["snapshot_metadata_note"]
        .as_str()
        .unwrap_or("");
    assert!(metadata_note.contains("game.welcome_deliveries"));
    assert!(metadata_note.contains("least-privilege"));

    // Claim once through a real session commit; repeat claim is a no-op.
    let instance = server
        .register_server_instance(
            "server",
            Some(4242),
            None,
            json!({"gate": 7000}),
        )
        .await
        .expect("server instance");
    let mut lease = server
        .login_with_password(
            &uname,
            "G2-Verified-Passphrase-2026!",
            instance,
            1,
            SecondLoginPolicy::Takeover,
            60,
        )
        .await
        .expect("login fresh account")
        .lease;
    let mut envelope = server.load_account_state(resp.account_id).await.unwrap();
    envelope["mail_state"] = json!({
        "claimed": [mail_id],
        "deleted": [],
        "delivered": [mail_id],
        "read": [mail_id]
    });
    let claim1 = server
        .commit_account_state(&lease, &envelope, &G3WriteOptions::default())
        .await
        .expect("first claim commit");
    assert_eq!(claim1.welcome_claimed, 1, "welcome claimed_at stamped once");
    let claimed_first: bool = sqlx::query_scalar(
        "SELECT claimed_at IS NOT NULL FROM game.welcome_deliveries \
         WHERE account_id = $1 AND mail_id = $2",
    )
    .bind(resp.account_id)
    .bind(mail_id)
    .fetch_one(server.pool())
    .await
    .unwrap();
    assert!(claimed_first);

    let state_after_claim = ctx.get("/api/mail/welcome", &owner).await;
    let entry_claimed = state_after_claim.body["stats"]["automatic"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["mail_id"].as_i64() == Some(mail_id))
        .expect("claimed delivery in Blueprint stats");
    assert!(!entry_claimed["claimed_at_ms"].is_null());

    lease.revision_seen = claim1.revision;
    let claim2 = server
        .commit_account_state(&lease, &envelope, &G3WriteOptions::default())
        .await
        .expect("repeat claim commit");
    assert_eq!(claim2.welcome_claimed, 0, "repeat claim is a no-op");
    let claimed_still: bool = sqlx::query_scalar(
        "SELECT claimed_at IS NOT NULL FROM game.welcome_deliveries \
         WHERE account_id = $1 AND mail_id = $2",
    )
    .bind(resp.account_id)
    .bind(mail_id)
    .fetch_one(server.pool())
    .await
    .unwrap();
    assert!(claimed_still);
    let loaded = server.load_account_state(resp.account_id).await.unwrap();
    assert_eq!(loaded["mail_state"]["claimed"], json!([mail_id]));
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game.welcome_deliveries WHERE account_id = $1",
    )
    .bind(resp.account_id)
    .fetch_one(server.pool())
    .await
    .unwrap();
    assert_eq!(count, 1, "repeat claim never duplicates the entitlement");
    let snapshot: serde_json::Value = sqlx::query_scalar(
        "SELECT attachments FROM game.welcome_deliveries WHERE account_id = $1 AND mail_id = $2",
    )
    .bind(resp.account_id)
    .bind(mail_id)
    .fetch_one(server.pool())
    .await
    .unwrap();
    assert_eq!(snapshot, attachments, "immutable snapshot unchanged after claim");

    // Cleanup the disposable account/server instance created by this test.
    let _ = sqlx::query("DELETE FROM game.accounts WHERE account_id = $1")
        .bind(resp.account_id)
        .execute(server.pool())
        .await;
    let _ = sqlx::query("DELETE FROM ops.server_instances WHERE instance_id = $1")
        .bind(instance)
        .execute(server.pool())
        .await;

    // Restore the previous active pointer and remove this test's admin revisions.
    let cur_active: Option<i64> = sqlx::query_scalar(
        "SELECT active_revision FROM admin.welcome_active WHERE singleton",
    )
    .fetch_one(rt.pool())
    .await
    .unwrap();
    if cur_active == Some(rev2) {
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
    for (rev, subject) in [(rev1, &rev1_subject), (rev2, &rev2_subject)] {
        let _ = sqlx::query(
            "DELETE FROM admin.welcome_template_revisions \
             WHERE revision = $1 AND template->>'subject' = $2 AND created_by = 'owner'",
        )
        .bind(rev)
        .bind(subject)
        .execute(rt.pool())
        .await;
    }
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

    let send_file_guard = ctx.get("/api/mail", &owner).await;
    assert_eq!(send_file_guard.status, StatusCode::OK, "{}", send_file_guard.raw);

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
    assert_eq!(feature("database_health").unwrap()["status"], "implemented");
    assert_eq!(feature("gameplay_read_models").unwrap()["status"], "implemented");
    assert_eq!(feature("account_snapshots").unwrap()["status"], "partial");
}

// ---------------------------------------------------------------------------
// G4: database health, audit read model, Sparrow mail, dossier, overview,
// archive fail-closed representation against real PostgreSQL
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_g4_health_audit_mail_dossier_and_overview() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    use tinsley_blueprint::db;
    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let rt = ctx.state.db.as_ref().unwrap();

    // --- database health / privilege posture ---
    let health = ctx.get("/api/database/health", &owner).await;
    assert_eq!(health.status, StatusCode::OK, "{}", health.raw);
    assert_eq!(health.body["mode"], "database");
    assert_eq!(health.body["database_mode"], true);
    assert_eq!(health.body["connected"], true, "{}", health.raw);
    assert_eq!(health.body["schema_ok"], true, "{}", health.raw);
    assert_eq!(health.body["role"], "tinsley_blueprint");
    assert!(health.body["schema_version"].as_i64().unwrap_or(0) >= 6);
    assert_eq!(health.body["game_write_privilege"], false, "{}", health.raw);
    assert_eq!(health.body["ok"], true, "{}", health.raw);
    let checks = health.body["checks"].as_array().unwrap();
    assert!(checks.iter().all(|c| c["ok"] == true), "{}", health.raw);
    assert!(checks.iter().any(|c| c["id"] == "read_grants" && c["ok"] == true));
    let readable = health.body["readable"].as_array().unwrap();
    assert!(readable.iter().all(|r| r["select"] == true), "{}", health.raw);
    assert!(readable.iter().any(|r| r["relation"] == "game.v_player_progress"));
    assert!(readable.iter().any(|r| r["relation"] == "game.v_account_snapshots"));
    assert!(readable.iter().any(|r| r["relation"] == "access.v_invite_codes"));
    let recommended = health.body["recommended_grants"].as_array().unwrap();
    let rec = |rel: &str| recommended.iter().find(|r| r["relation"] == rel).cloned();
    assert_eq!(rec("game.v_player_progress").unwrap()["granted"], true);
    assert_eq!(rec("game.v_account_snapshots").unwrap()["granted"], true);
    assert_eq!(rec("game.v_player_quest_states").unwrap()["granted"], true);
    assert_eq!(rec("access.v_invite_codes").unwrap()["granted"], true);
    assert_eq!(rec("access.v_registration_settings").unwrap()["granted"], true);
    assert!(recommended.iter().all(|r| r["granted"] == true), "{}", health.raw);
    assert_eq!(health.body["missing_grants"], json!([]));
    let raw_lower = health.raw.to_lowercase();
    assert!(!raw_lower.contains("postgresql://"));
    assert!(!raw_lower.contains("sslmode"));
    assert!(!raw_lower.contains("password"));

    // --- audit read model merges admin.audit_log with local Blueprint audit ---
    let marker = format!(
        "g4.test.audit.{}",
        tinsley_blueprint::util::now_ms()
    );
    db::admin_audit(
        rt.pool(),
        "g4_actor",
        "admin",
        &marker,
        Some("g4_target"),
        json!({"note":"g4 audit read model", "kind":"test"}),
    )
    .await
    .unwrap();
    let audit = ctx
        .get(&format!("/api/audit?action={marker}&limit=10"), &owner)
        .await;
    assert_eq!(audit.status, StatusCode::OK, "{}", audit.raw);
    assert_eq!(audit.body["database_mode"], true);
    assert_eq!(audit.body["sources"], json!(["admin.audit_log", "blueprint_local_audit"]));
    let entries = audit.body["entries"].as_array().unwrap();
    let hit = entries
        .iter()
        .find(|e| e["action"] == marker.as_str())
        .expect("admin.audit_log entry must be returned by /api/audit");
    assert_eq!(hit["actor"], "g4_actor");
    assert_eq!(hit["source"], "admin.audit_log");
    assert_eq!(hit["target"], "g4_target");

    // --- overview reads database account/session stats ---
    let overview = ctx.get("/api/overview", &owner).await;
    assert_eq!(overview.status, StatusCode::OK, "{}", overview.raw);
    assert_eq!(overview.body["database_mode"], true);
    assert_eq!(overview.body["database"]["accounts_view"], "game.v_account_summary");
    assert_eq!(overview.body["database"]["online_view"], "ops.v_online_sessions");
    assert!(overview.body["online_source"]
        .as_str()
        .unwrap_or("")
        .contains("ops.v_online_sessions"));

    // --- archive list exposes database snapshot metadata + fail-closed mutations ---
    let archive = ctx.get("/api/archive/checkpoints", &owner).await;
    assert_eq!(archive.status, StatusCode::OK, "{}", archive.raw);
    assert_eq!(archive.body["database_mode"], true);
    assert_eq!(archive.body["database_snapshots"]["available"], true);
    assert_eq!(archive.body["database_snapshots"]["status"], "metadata_only");
    assert_eq!(archive.body["database_snapshots"]["read_only"], true);
    assert_eq!(archive.body["database_snapshots"]["metadata_only"], true);
    assert!(archive.body["database_snapshots"]["items"].is_array());
    assert!(archive.body["database_snapshots"]["reason"]
        .as_str()
        .unwrap_or("")
        .contains("account_snapshots"));
    assert!(archive.body["checkpoints"].is_array());

    // --- mail options / preview / send / list on admin.mail_* ---
    let opts = ctx.get("/api/mail/options", &owner).await;
    assert_eq!(opts.status, StatusCode::OK, "{}", opts.raw);
    assert_eq!(opts.body["database_mode"], true);
    let option_accounts: Vec<String> = opts.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect();
    assert!(option_accounts.contains(&"all".to_string()));

    let accounts = ctx.get("/api/accounts?limit=1", &owner).await;
    let Some(account) = accounts.body["accounts"].as_array().and_then(|a| a.first()).cloned()
    else {
        eprintln!("NOTE: database has no accounts; mail/dossier assertions skipped");
        return;
    };
    let account_id = account["account_id"].as_str().unwrap().to_string();
    let display = account["account"].as_str().unwrap().to_string();
    assert!(
        option_accounts.contains(&display),
        "DB account {display} missing from /api/mail/options: {option_accounts:?}"
    );

    // preview for a real DB account (no attachments)
    let preview = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({
                "recipients": display,
                "subject": "G4 preview",
                "body": "preview body",
                "attachments": []
            }),
            &owner,
        )
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.raw);
    assert_eq!(preview.body["database_mode"], true);
    assert_eq!(preview.body["recipient_count"], 1);
    assert!(preview.body["errors"].as_array().unwrap().is_empty(), "{}", preview.raw);

    // preview broadcast resolves every non-deleted DB account
    let preview_all = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients":"all","subject":"G4 broadcast preview","body":"x","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(preview_all.status, StatusCode::OK, "{}", preview_all.raw);
    assert!(preview_all.body["recipient_count"].as_i64().unwrap_or(0) >= 1);

    // unknown recipient is rejected before any write
    let bad_recipient = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({"recipients":"g4_missing_account_zz","subject":"x","body":"y","attachments":[],"confirm":"SEND"}),
            &owner,
        )
        .await;
    assert_eq!(bad_recipient.status, StatusCode::BAD_REQUEST, "{}", bad_recipient.raw);

    // bad confirm is rejected
    let bad_confirm = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({"recipients": display, "subject":"G4 mail","body":"body","attachments":[],"confirm":"SEND-NOW"}),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST, "{}", bad_confirm.raw);

    let subject = format!(
        "G4 DB Sparrow {} {}",
        std::process::id(),
        tinsley_blueprint::util::now_ms()
    );
    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": display,
                "subject": subject,
                "body": "database sparrow body",
                "attachments": [],
                "confirm": "SEND",
                "reason": "g4 integration test"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    assert_eq!(send.body["database_mode"], true);
    assert_eq!(send.body["via"], "admin_mail_tables");
    let batch_id = send.body["batch_id"].as_str().unwrap().to_string();
    let mail_id = send.body["mail_ids"][0].as_i64().unwrap();
    assert!(mail_id >= 1000, "admin mail id {mail_id}");
    assert_eq!(send.body["sent_to"], 1);

    // rows were written transactionally to admin.mail_*
    let row: (String, String, String) = sqlx::query_as(
        "SELECT m.subject, m.body, r.account_id::text \
         FROM admin.mail_messages m JOIN admin.mail_recipients r ON r.mail_id = m.mail_id \
         WHERE m.mail_id = $1 AND m.batch_id = $2",
    )
    .bind(mail_id)
    .bind(&batch_id)
    .fetch_one(rt.pool())
    .await
    .expect("admin.mail_messages/mail_recipients rows must exist");
    assert_eq!(row.0, subject);
    assert_eq!(row.1, "database sparrow body");
    assert_eq!(row.2, account_id);

    let batch_mode: String =
        sqlx::query_scalar("SELECT mode FROM admin.mail_batches WHERE batch_id = $1")
            .bind(&batch_id)
            .fetch_one(rt.pool())
            .await
            .unwrap();
    assert_eq!(batch_mode, "targeted");

    // admin audit recorded the send in the durable database trail
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin.audit_log WHERE action = 'mail.send' AND target = $1",
    )
    .bind(&batch_id)
    .fetch_one(rt.pool())
    .await
    .unwrap();
    assert!(audit_count >= 1);

    // GET /api/mail reads the batch back from admin.mail_* and includes claims
    let list = ctx.get("/api/mail", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    assert_eq!(list.body["database_mode"], true);
    let delivery = list.body["deliveries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["batch_id"] == batch_id.as_str())
        .expect("sent batch must appear in /api/mail database mode");
    assert_eq!(delivery["subject"], subject.as_str());
    assert!(delivery["recipients"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r == &json!(display)));
    assert_eq!(delivery["claims"][0]["mail_id"], mail_id);
    assert_eq!(delivery["mail_ids_malformed"], false);

    // --- player dossier exposes readable gameplay/mail/snapshot data (read-only views) ---
    let dossier = ctx.get(&format!("/api/players/{display}"), &owner).await;
    assert_eq!(dossier.status, StatusCode::OK, "{}", dossier.raw);
    assert_eq!(dossier.body["database_mode"], true);
    assert_eq!(dossier.body["gameplay"]["available"], true);
    assert_eq!(dossier.body["gameplay"]["status"], "available");
    assert_eq!(dossier.body["gameplay"]["read_only"], true);
    assert!(dossier.body["characters"].is_array());
    assert!(dossier.body["roster"].is_array());
    assert!(dossier.body["wallet"].is_array());
    assert!(dossier.body["inventory"].is_array());
    assert!(dossier.body["quests"].is_object());
    assert_eq!(dossier.body["account_snapshots"]["available"], true);
    assert_eq!(dossier.body["account_snapshots"]["status"], "metadata_only");
    assert!(dossier.body["account_snapshots"]["items"].is_array());
    assert!(dossier.body["gameplay"]["characters"].is_array());
    assert!(dossier.body["gameplay"]["quest_states"].is_array());
    let mail_obj = &dossier.body["mail"];
    assert!(mail_obj["claimed_ids"].is_array());
    assert!(mail_obj["deleted_ids"].is_array());
    let admin_mails = mail_obj["admin_mails"].as_array().unwrap();
    let dossier_mail = admin_mails
        .iter()
        .find(|m| m["mail_id"] == mail_id)
        .expect("dossier must include sent admin mail");
    assert_eq!(dossier_mail["subject"], subject.as_str());
    assert!(mail_obj["claims"].is_array());
    assert!(mail_obj["welcome_deliveries"].is_array());
    // local save files are never consulted in database mode
    assert_eq!(dossier.body["files"], json!([]));

    // --- quest inspector reads read-only gameplay views in database mode ---
    let quest = ctx
        .get(&format!("/api/quests/inspect?account={display}"), &owner)
        .await;
    assert_eq!(quest.status, StatusCode::OK, "{}", quest.raw);
    assert_eq!(quest.body["database_mode"], true);
    assert_eq!(quest.body["account"], display.as_str());
    assert!(quest.body["source"]
        .as_str()
        .unwrap_or("")
        .contains("v_player_quest_states"));
    let quest_export = ctx
        .get(&format!("/api/quests/export?account={display}"), &owner)
        .await;
    assert_eq!(quest_export.status, StatusCode::OK, "{}", quest_export.raw);

    // --- capabilities report G4 posture honestly ---
    let caps = ctx.get("/api/capabilities", &owner).await;
    let features = caps.body["features"].as_array().unwrap();
    let status_of = |id: &str| -> String {
        features
            .iter()
            .find(|f| f["id"] == id)
            .map(|f| f["status"].as_str().unwrap_or("").to_string())
            .unwrap_or_default()
    };
    assert_eq!(status_of("database_health"), "implemented");
    assert_eq!(status_of("gameplay_read_models"), "implemented");
    assert_eq!(status_of("account_snapshots"), "partial");
    assert_eq!(status_of("quest_inspector"), "implemented");

    // --- invite history + registration policy read views ---
    let invites = ctx.get("/api/accounts/invites", &owner).await;
    assert_eq!(invites.status, StatusCode::OK, "{}", invites.raw);
    assert_eq!(invites.body["database_mode"], true);
    assert_eq!(invites.body["source"], "access.v_invite_codes");
    assert!(invites.body["invites"].is_array());
    assert!(!invites.raw.contains("code_hash"));
    let policy = ctx.get("/api/accounts/registration-policy", &owner).await;
    assert_eq!(policy.status, StatusCode::OK, "{}", policy.raw);
    assert_eq!(policy.body["database_mode"], true);
    assert_eq!(policy.body["source"], "access.v_registration_settings");
    assert!(policy.body["policy"]["policy"].is_string());

    // --- no shared local JSON files were created by G4 flows ---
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

    // --- cleanup only this test's disposable rows ---
    let _ = sqlx::query(
        "DELETE FROM admin.mail_recipients WHERE mail_id IN \
         (SELECT mail_id FROM admin.mail_messages WHERE batch_id = $1)",
    )
    .bind(&batch_id)
    .execute(rt.pool())
    .await;
    let _ = sqlx::query("DELETE FROM admin.mail_messages WHERE batch_id = $1")
        .bind(&batch_id)
        .execute(rt.pool())
        .await;
    let _ = sqlx::query("DELETE FROM admin.mail_batches WHERE batch_id = $1")
        .bind(&batch_id)
        .execute(rt.pool())
        .await;
}

// ---------------------------------------------------------------------------
// G4: role authorization and fail-closed posture in database mode
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_g4_authorization_and_fail_closed_posture() {
    let Some(url) = db_url() else { return };
    let _guard = db_lock().lock().await;
    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let gm = ctx
        .create_admin(&owner, "g4gm", "G4-gm-pass-12345!", "gm")
        .await;
    let readonly = ctx
        .create_admin(&owner, "g4ro", "G4-ro-pass-12345!", "readonly")
        .await;

    // Database health and account reads are available to any authenticated role.
    for who in [&owner, &gm, &readonly] {
        let health = ctx.get("/api/database/health", who).await;
        assert_eq!(health.status, StatusCode::OK, "{}", health.raw);
        let accounts = ctx.get("/api/accounts?limit=1", who).await;
        assert_eq!(accounts.status, StatusCode::OK, "{}", accounts.raw);
        assert_eq!(accounts.body["database_mode"], true, "{}", accounts.raw);
    }

    // Audit is owner/admin only; GM and read-only are rejected.
    for who in [&gm, &readonly] {
        let audit = ctx.get("/api/audit?limit=5", who).await;
        assert_eq!(audit.status, StatusCode::FORBIDDEN, "{}", audit.raw);
    }
    let audit = ctx.get("/api/audit?limit=5", &owner).await;
    assert_eq!(audit.status, StatusCode::OK, "{}", audit.raw);
    assert_eq!(audit.body["database_mode"], true);
    assert_eq!(
        audit.body["sources"],
        json!(["admin.audit_log", "blueprint_local_audit"])
    );

    // Sparrow preview requires GM+; read-only cannot preview, send or list.
    let preview = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients":"all","subject":"g4 auth preview","body":"x","attachments":[]}),
            &gm,
        )
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.raw);
    assert_eq!(preview.body["database_mode"], true);

    let ro_preview = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients":"all","subject":"g4 auth preview","body":"x","attachments":[]}),
            &readonly,
        )
        .await;
    assert_eq!(ro_preview.status, StatusCode::FORBIDDEN, "{}", ro_preview.raw);
    let ro_send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({"recipients":"all","subject":"x","body":"y","attachments":[],"confirm":"SEND"}),
            &readonly,
        )
        .await;
    assert_eq!(ro_send.status, StatusCode::FORBIDDEN, "{}", ro_send.raw);
    let ro_mail = ctx.get("/api/mail", &readonly).await;
    assert_eq!(ro_mail.status, StatusCode::FORBIDDEN, "{}", ro_mail.raw);

    // Account mutations require owner/admin (and fail closed without the API).
    let some_id = "00000000-0000-0000-0000-000000000000";
    for who in [&gm, &readonly] {
        let status = ctx
            .send(
                "POST",
                &format!("/api/accounts/{some_id}/status"),
                json!({"action":"suspend","confirm":some_id}),
                who,
            )
            .await;
        assert_eq!(status.status, StatusCode::FORBIDDEN, "{}", status.raw);
        let invite = ctx
            .send(
                "POST",
                "/api/accounts/invites",
                json!({"confirm":"CREATE INVITE CODE"}),
                who,
            )
            .await;
        assert_eq!(invite.status, StatusCode::FORBIDDEN, "{}", invite.raw);
    }
    let owner_status = ctx
        .send(
            "POST",
            &format!("/api/accounts/{some_id}/status"),
            json!({"action":"suspend","confirm":some_id}),
            &owner,
        )
        .await;
    assert_eq!(
        owner_status.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        owner_status.raw
    );
    assert_eq!(
        owner_status.error_code().as_deref(),
        Some("DB_MODE_UNAVAILABLE")
    );

    // Quest inspection is read-only and available to any authenticated role in
    // database mode when the account exists in game.v_account_summary.
    let accounts = ctx.get("/api/accounts?limit=1", &owner).await;
    if let Some(display) = accounts.body["accounts"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|a| a["account"].as_str())
        .map(|s| s.to_string())
    {
        for who in [&owner, &gm, &readonly] {
            let quest = ctx
                .get(&format!("/api/quests/inspect?account={display}"), who)
                .await;
            assert_eq!(quest.status, StatusCode::OK, "{}", quest.raw);
            assert_eq!(quest.body["database_mode"], true);
        }
        let missing = ctx
            .get("/api/quests/inspect?account=no_such_account_zz", &readonly)
            .await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.raw);
    }

    // Database mode creates no shared game-state/admin-data JSON files. Local
    // Blueprint admins.json/audit.jsonl are the intentional legacy auth store.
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
            "database mode wrote shared local file {name}"
        );
    }
    assert!(ctx.fixture.bp.join("admins.json").is_file());
}

// ---------------------------------------------------------------------------
// G4-S02 follow-up: PostgreSQL dossier precision fixture and concurrent
// character/equipment transfer snapshot consistency
// ---------------------------------------------------------------------------

async fn seed_bp_dossier_account(
    server: &tinsley_store::Store,
    tag: &str,
) -> (sqlx::types::Uuid, String) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let low = (tinsley_blueprint::util::now_ms() as u64)
        .wrapping_mul(4096)
        .wrapping_add(seq)
        & 0xffff_ffff_ffff;
    let account_id = sqlx::types::Uuid::parse_str(&format!(
        "00000000-0000-4000-8000-{low:012x}"
    ))
    .expect("valid disposable account uuid");
    let username = format!(
        "bpfx{tag}{}",
        tinsley_blueprint::util::now_ms() % 1_000_000_000
    );
    let role_id = 1_000_000_000i64 + (low % 900_000_000) as i64;
    sqlx::query(
        "INSERT INTO game.accounts (account_id, username_norm, username_display, role_id) \
         VALUES ($1, $2, $2, $3)",
    )
    .bind(account_id)
    .bind(&username)
    .bind(role_id)
    .execute(server.pool())
    .await
    .expect("insert disposable account");
    sqlx::query(
        "INSERT INTO game.account_progress \
         (account_id, gender, role_name, named, map_id, progress_present, progression_present) \
         VALUES ($1, 1, $2, true, 100, true, true)",
    )
    .bind(account_id)
    .bind(&username)
    .execute(server.pool())
    .await
    .expect("insert disposable account progress");
    (account_id, username)
}

async fn cleanup_bp_dossier_account(server: &tinsley_store::Store, account_id: sqlx::types::Uuid) {
    for sql in [
        "DELETE FROM game.unique_items WHERE account_id = $1",
        "DELETE FROM game.characters WHERE account_id = $1",
        "DELETE FROM game.account_progress WHERE account_id = $1",
        "DELETE FROM game.accounts WHERE account_id = $1",
    ] {
        let _ = sqlx::query(sql)
            .bind(account_id)
            .execute(server.pool())
            .await;
    }
}

#[tokio::test]
async fn db_dossier_true_collision_pair_ids_are_exact_and_unchanged() {
    let Some(url) = db_url() else { return };
    let Some(server_url) = server_database_url() else {
        eprintln!("SKIP: set TINSLEY_TEST_SERVER_URL to run the PostgreSQL dossier precision fixture");
        return;
    };
    let _guard = db_lock().lock().await;
    use sqlx::Row;
    use tinsley_store::{Store, StoreConfig};

    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let server = Store::connect(&server_url, StoreConfig::default())
        .await
        .expect("connect as tinsley_server");
    let (account_id, username) = seed_bp_dossier_account(&server, "p").await;

    // True JavaScript Number collision pair: 9007199254740995 and
    // 9007199254740997 both round to 9007199254740996 in JSON.parse. Both are
    // used cross-kind for two characters, and skin_id uses the same exact ID.
    for (inst_id, char_id, motive_id, skin_id) in [
        (1234001001i64, 1001i64, 9007199254740995i64, 9007199254740997i64),
        (1234001002i64, 1002i64, 9007199254740997i64, 9007199254740995i64),
    ] {
        sqlx::query(
            "INSERT INTO game.characters \
             (account_id, inst_id, char_id, level, exp, break_level, claimed_break_levels, \
              motive_uniq_id, skin_id) \
             VALUES ($1, $2, $3, 10, 50, 2, '[]'::jsonb, $4, $5)",
        )
        .bind(account_id)
        .bind(inst_id)
        .bind(char_id)
        .bind(motive_id)
        .bind(skin_id)
        .execute(server.pool())
        .await
        .expect("insert disposable character");
    }
    for (kind, uniq_id, item_id, owner) in [
        ("motive", 9007199254740995i64, 12053003i64, 1234001001i64),
        ("equipment", 9007199254740995i64, 72205015i64, 1234001002i64),
        ("motive", 9007199254740997i64, 12053003i64, 1234001002i64),
        ("equipment", 9007199254740997i64, 72205015i64, 1234001001i64),
    ] {
        let data = if kind == "motive" {
            json!({"level": 20, "owner": owner})
        } else {
            json!({"owner_uid": owner, "refine": [0, 0, 0]})
        };
        sqlx::query(
            "INSERT INTO game.unique_items (account_id, kind, uniq_id, item_id, data) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(account_id)
        .bind(kind)
        .bind(uniq_id)
        .bind(item_id)
        .bind(data)
        .execute(server.pool())
        .await
        .expect("insert disposable unique item");
    }

    let snapshot_rows = |rows: &[sqlx::postgres::PgRow]| -> Vec<serde_json::Value> {
        rows.iter()
            .map(|r| {
                json!([
                    r.get::<i64, _>("inst_id"),
                    r.get::<i64, _>("motive_uniq_id"),
                    r.get::<i64, _>("skin_id")
                ])
            })
            .collect()
    };
    let chars_before_rows = sqlx::query(
        "SELECT inst_id, motive_uniq_id, skin_id FROM game.characters \
         WHERE account_id = $1 ORDER BY inst_id",
    )
    .bind(account_id)
    .fetch_all(server.pool())
    .await
    .unwrap();
    let chars_before = snapshot_rows(&chars_before_rows);
    let items_before = sqlx::query(
        "SELECT kind, uniq_id, item_id, data FROM game.unique_items \
         WHERE account_id = $1 ORDER BY kind, uniq_id",
    )
    .bind(account_id)
    .fetch_all(server.pool())
    .await
    .unwrap()
    .iter()
    .map(|r| {
        json!([
            r.get::<String, _>("kind"),
            r.get::<i64, _>("uniq_id"),
            r.get::<i64, _>("item_id"),
            r.get::<serde_json::Value, _>("data")
        ])
    })
    .collect::<Vec<_>>();

    let d = ctx.get(&format!("/api/players/{username}"), &owner).await;
    assert_eq!(d.status, StatusCode::OK, "{}", d.raw);
    assert_eq!(d.body["database_mode"], true);
    let chars = d.body["characters"].as_array().expect("characters array");
    assert_eq!(chars.len(), 2);
    let first = chars
        .iter()
        .find(|c| c["inst_id"] == "1234001001")
        .expect("first character");
    let second = chars
        .iter()
        .find(|c| c["inst_id"] == "1234001002")
        .expect("second character");

    assert_eq!(first["motive_uniq_id"], "9007199254740995");
    assert_eq!(first["motive"]["uniq_id"], "9007199254740995");
    assert_eq!(first["motive"]["item_id"], "12053003");
    assert_eq!(first["motive"]["name"], "Test Motive Stone");
    assert_eq!(first["motive"]["verified"], true);
    assert_eq!(first["equipment"][0]["uniq_id"], "9007199254740997");
    assert_eq!(first["equipment"][0]["item_id"], "72205015");
    assert_eq!(first["equipment"][0]["name"], "Test Equipment Blade");
    assert_eq!(first["equipment"][0]["verified"], true);
    assert_eq!(first["skin_id"], "9007199254740997");

    assert_eq!(second["motive_uniq_id"], "9007199254740997");
    assert_eq!(second["motive"]["uniq_id"], "9007199254740997");
    assert_eq!(second["motive"]["name"], "Test Motive Stone");
    assert_eq!(second["motive"]["verified"], true);
    assert_eq!(second["equipment"][0]["uniq_id"], "9007199254740995");
    assert_eq!(second["equipment"][0]["name"], "Test Equipment Blade");
    assert_eq!(second["equipment"][0]["verified"], true);
    assert_eq!(second["skin_id"], "9007199254740995");

    // Every wire identifier must be an exact string, never rounded JSON numbers.
    for ch in [first, second] {
        for ptr in [
            "/motive_uniq_id",
            "/skin_id",
            "/motive/uniq_id",
            "/motive/item_id",
            "/equipment/0/uniq_id",
            "/equipment/0/item_id",
        ] {
            let v = ch.pointer(ptr).unwrap_or(&serde_json::Value::Null);
            assert!(v.is_string(), "{ptr} must be a string, got {v:?}");
        }
    }
    assert_eq!(d.body["gameplay"]["unique_items"].as_array().unwrap().len(), 4);
    assert_eq!(d.body["gameplay"]["characters"].as_array().unwrap().len(), 2);

    // Read-only dossier resolution never mutates persisted assignments.
    let chars_after = snapshot_rows(
        &sqlx::query(
            "SELECT inst_id, motive_uniq_id, skin_id FROM game.characters \
             WHERE account_id = $1 ORDER BY inst_id",
        )
        .bind(account_id)
        .fetch_all(server.pool())
        .await
        .unwrap(),
    );
    let items_after = sqlx::query(
        "SELECT kind, uniq_id, item_id, data FROM game.unique_items \
         WHERE account_id = $1 ORDER BY kind, uniq_id",
    )
    .bind(account_id)
    .fetch_all(server.pool())
    .await
    .unwrap()
    .iter()
    .map(|r| {
        json!([
            r.get::<String, _>("kind"),
            r.get::<i64, _>("uniq_id"),
            r.get::<i64, _>("item_id"),
            r.get::<serde_json::Value, _>("data")
        ])
    })
    .collect::<Vec<_>>();
    assert_eq!(chars_after, chars_before);
    assert_eq!(items_after, items_before);

    cleanup_bp_dossier_account(&server, account_id).await;
}

#[tokio::test]
async fn db_dossier_is_internally_consistent_across_concurrent_transfer() {
    let Some(url) = db_url() else { return };
    let Some(server_url) = server_database_url() else {
        eprintln!("SKIP: set TINSLEY_TEST_SERVER_URL to run the concurrent transfer fixture");
        return;
    };
    let _guard = db_lock().lock().await;
    use tinsley_store::{Store, StoreConfig};

    const INST_A: i64 = 1234001001;
    const INST_B: i64 = 1234001002;
    const MOTIVE_A: i64 = 8000000000000000001;
    const MOTIVE_B: i64 = 8000000000000000002;
    const EQUIP_A: i64 = 8000000000000000011;
    const EQUIP_B: i64 = 8000000000000000012;

    let ctx = start_db(Fixture::new(), &url, None, None).await;
    let owner = ctx.owner().await;
    let server = Store::connect(&server_url, StoreConfig::default())
        .await
        .expect("connect as tinsley_server");
    let (account_id, username) = seed_bp_dossier_account(&server, "t").await;

    for (inst_id, char_id, motive_uniq) in [
        (INST_A, 1001i64, MOTIVE_A),
        (INST_B, 1002i64, MOTIVE_B),
    ] {
        sqlx::query(
            "INSERT INTO game.characters \
             (account_id, inst_id, char_id, level, exp, break_level, claimed_break_levels, \
              motive_uniq_id, skin_id) \
             VALUES ($1, $2, $3, 10, 0, 0, '[]'::jsonb, $4, 0)",
        )
        .bind(account_id)
        .bind(inst_id)
        .bind(char_id)
        .bind(motive_uniq)
        .execute(server.pool())
        .await
        .expect("insert transfer character");
    }
    for (kind, uniq_id, item_id, owner_data) in [
        ("motive", MOTIVE_A, 12053003i64, INST_A),
        ("motive", MOTIVE_B, 12053003i64, INST_B),
        ("equipment", EQUIP_A, 72205015i64, INST_A),
        ("equipment", EQUIP_B, 72205015i64, INST_B),
    ] {
        let data = if kind == "motive" {
            json!({"level": 20, "owner": owner_data})
        } else {
            json!({"owner_uid": owner_data, "refine": [0, 0, 0]})
        };
        sqlx::query(
            "INSERT INTO game.unique_items (account_id, kind, uniq_id, item_id, data) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(account_id)
        .bind(kind)
        .bind(uniq_id)
        .bind(item_id)
        .bind(data)
        .execute(server.pool())
        .await
        .expect("insert transfer unique item");
    }

    let base_rev: i64 = sqlx::query_scalar("SELECT state_rev FROM game.accounts WHERE account_id = $1")
        .bind(account_id)
        .fetch_one(server.pool())
        .await
        .expect("initial state_rev");

    let updater = {
        let pool = server.pool().clone();
        tokio::spawn(async move {
            for i in 0..240usize {
                let swapped = i % 2 == 0;
                let (a_motive, b_motive, m_a_owner, m_b_owner, e_a_owner, e_b_owner) = if swapped {
                    (MOTIVE_B, MOTIVE_A, INST_B, INST_A, INST_B, INST_A)
                } else {
                    (MOTIVE_A, MOTIVE_B, INST_A, INST_B, INST_A, INST_B)
                };
                let mut tx = pool.begin().await.expect("begin transfer tx");
                sqlx::query(
                    "UPDATE game.accounts SET state_rev = state_rev + 1 \
                     WHERE account_id = $1",
                )
                .bind(account_id)
                .execute(&mut *tx)
                .await
                .expect("update account state_rev");
                sqlx::query(
                    "UPDATE game.characters SET motive_uniq_id = \
                     CASE inst_id WHEN $1 THEN $2 WHEN $3 THEN $4 END \
                     WHERE account_id = $5 AND inst_id IN ($1, $3)",
                )
                .bind(INST_A)
                .bind(a_motive)
                .bind(INST_B)
                .bind(b_motive)
                .bind(account_id)
                .execute(&mut *tx)
                .await
                .expect("update character motive refs");
                for (uniq_id, owner) in [(MOTIVE_A, m_a_owner), (MOTIVE_B, m_b_owner)] {
                    sqlx::query(
                        "UPDATE game.unique_items \
                         SET data = data || jsonb_build_object('owner', $1::bigint) \
                         WHERE account_id = $2 AND kind = 'motive' AND uniq_id = $3",
                    )
                    .bind(owner)
                    .bind(account_id)
                    .bind(uniq_id)
                    .execute(&mut *tx)
                    .await
                    .expect("update motive ownership");
                }
                for (uniq_id, owner) in [(EQUIP_A, e_a_owner), (EQUIP_B, e_b_owner)] {
                    sqlx::query(
                        "UPDATE game.unique_items \
                         SET data = data || jsonb_build_object('owner_uid', $1::bigint) \
                         WHERE account_id = $2 AND kind = 'equipment' AND uniq_id = $3",
                    )
                    .bind(owner)
                    .bind(account_id)
                    .bind(uniq_id)
                    .execute(&mut *tx)
                    .await
                    .expect("update equipment ownership");
                }
                tx.commit().await.expect("commit transfer tx");
                tokio::task::yield_now().await;
            }
        })
    };

    for _ in 0..40 {
        let d = ctx.get(&format!("/api/players/{username}"), &owner).await;
        assert_eq!(d.status, StatusCode::OK, "{}", d.raw);
        let chars = d.body["characters"].as_array().expect("characters array");
        assert_eq!(chars.len(), 2, "{}", d.raw);
        let response_rev = d.body["state_rev"].as_i64().expect("state_rev integer");
        let delta = response_rev - base_rev;
        assert!(delta >= 0, "state_rev regressed: {}", d.raw);
        let swapped_snapshot = delta % 2 == 1;
        for ch in chars {
            let inst = ch["inst_id"].as_str().expect("inst_id string");
            let motive = &ch["motive"];
            assert_eq!(
                motive["status"], "equipped",
                "inconsistent dossier motive snapshot: {}",
                d.raw
            );
            assert_eq!(motive["verified"], true, "{}", d.raw);
            assert_eq!(
                motive["metadata"]["owner_uid"], inst,
                "motive owner disagrees with character revision: {}",
                d.raw
            );
            let gear = ch["equipment"].as_array().expect("equipment array");
            assert_eq!(gear.len(), 1, "{}", d.raw);
            assert_eq!(gear[0]["status"], "equipped", "{}", d.raw);
            assert_eq!(gear[0]["verified"], true, "{}", d.raw);
            assert_eq!(
                gear[0]["metadata"]["owner_uid"], inst,
                "equipment owner disagrees with character revision: {}",
                d.raw
            );
            let expected_motive = if (inst == "1234001001") != swapped_snapshot {
                MOTIVE_A.to_string()
            } else {
                MOTIVE_B.to_string()
            };
            assert_eq!(
                ch["motive_uniq_id"], expected_motive,
                "character motive disagrees with emitted state_rev snapshot: {}",
                d.raw
            );
        }
    }
    updater.await.expect("transfer updater task");
    cleanup_bp_dossier_account(&server, account_id).await;
}

mod common;

use common::{Fixture, TestCtx, OWNER_PW};
use axum::http::StatusCode;
use serde_json::json;
use std::fs;
use tinsley_blueprint::{build_router, AppState};

#[tokio::test]
async fn auth_status_login_me_logout_flow() {
    let ctx = Fixture::new().start().await;
    let r = ctx
        .raw_request("GET", "/api/auth/status", None, None, None, None)
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["initialized"], true);
    assert_eq!(r.body["product"], "BLUEPRINT");
    assert_eq!(r.body["tagline"], "Engineer your own world.");
    assert_eq!(r.header("x-content-type-options").as_deref(), Some("nosniff"));
    assert_eq!(r.header("x-frame-options").as_deref(), Some("DENY"));
    assert!(r.header("content-security-policy").unwrap().contains("default-src 'self'"));
    assert!(r.header("content-security-policy").unwrap().contains("script-src 'self'"));

    let bad = ctx.login_raw("owner", "wrong-password", None).await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    assert_eq!(bad.error_code().as_deref(), Some("UNAUTHORIZED"));

    let login = ctx.login_raw("owner", OWNER_PW, None).await;
    assert_eq!(login.status, StatusCode::OK);
    let cookie = login.header("set-cookie").unwrap();
    assert!(cookie.contains("bp_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert_eq!(login.body["user"]["username"], "owner");
    assert_eq!(login.body["user"]["role"], "owner");
    assert_eq!(login.body["user"]["developer_mode"], false);
    let csrf = login.body["csrf_token"].as_str().unwrap().to_string();
    let token = cookie
        .split(';')
        .next()
        .unwrap()
        .trim_start_matches("bp_session=")
        .to_string();

    let me = ctx
        .raw_request("GET", "/api/auth/me", None, Some(&token), None, None)
        .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["csrf_token"], csrf);
    assert_eq!(me.body["user"]["username"], "owner");

    let unauth = ctx
        .raw_request("GET", "/api/auth/me", None, None, None, None)
        .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unauth.body["error"]["code"], "UNAUTHORIZED");

    // Logout requires CSRF.
    let no_csrf = ctx
        .raw_request("POST", "/api/auth/logout", None, Some(&token), None, None)
        .await;
    assert_eq!(no_csrf.status, StatusCode::FORBIDDEN);
    assert_eq!(no_csrf.error_code().as_deref(), Some("CSRF_INVALID"));

    let out = ctx
        .raw_request("POST", "/api/auth/logout", None, Some(&token), Some(&csrf), None)
        .await;
    assert_eq!(out.status, StatusCode::OK);
    assert_eq!(out.body["ok"], true);
    assert!(out.header("set-cookie").unwrap().contains("Max-Age=0"));

    let me2 = ctx
        .raw_request("GET", "/api/auth/me", None, Some(&token), None, None)
        .await;
    assert_eq!(me2.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_rate_limit_per_ip() {
    let ctx = Fixture::new().start().await;
    for i in 0..5 {
        let r = ctx.login_raw("owner", "wrong", Some("10.0.0.9")).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "attempt {i}");
    }
    let blocked = ctx.login_raw("owner", OWNER_PW, Some("10.0.0.9")).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.error_code().as_deref(), Some("RATE_LIMITED"));
    assert!(blocked.header("retry-after").is_some());
    // Another IP is unaffected.
    let other = ctx.login_raw("owner", OWNER_PW, Some("10.0.0.10")).await;
    assert_eq!(other.status, StatusCode::OK);
}

#[tokio::test]
async fn csrf_required_on_mutations() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let r = ctx
        .raw_request(
            "POST",
            "/api/auth/developer-mode",
            Some(json!({"enable": true, "password": OWNER_PW})),
            Some(&owner.cookie),
            None,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.error_code().as_deref(), Some("CSRF_INVALID"));

    let r = ctx
        .raw_request(
            "POST",
            "/api/auth/developer-mode",
            Some(json!({"enable": true, "password": OWNER_PW})),
            Some(&owner.cookie),
            Some("not-the-token"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    let r = ctx
        .raw_request(
            "POST",
            "/api/auth/developer-mode",
            Some(json!({"enable": true, "password": OWNER_PW})),
            Some(&owner.cookie),
            Some(&owner.csrf),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["developer_mode"], true);

    // Mutating without a session is 401.
    let r = ctx
        .raw_request("POST", "/api/auth/logout", None, None, None, None)
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn rbac_matrix_and_developer_mode() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let gm = ctx.create_admin(&owner, "gm_user", "gmpassword1", "gm").await;
    assert_eq!(gm.user["role"], "gm");
    let readonly = ctx
        .create_admin(&owner, "ro_user", "ropassword1", "readonly")
        .await;

    // Read allowed for any authenticated role.
    for s in [&owner, &gm, &readonly] {
        let r = ctx.get("/api/overview", s).await;
        assert_eq!(r.status, StatusCode::OK);
        assert_eq!(r.body["availability"]["online_players"], false);
    }
    // Admins CRUD and audit are owner/admin only.
    for s in [&gm, &readonly] {
        let r = ctx.get("/api/admins", s).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        let r = ctx.get("/api/audit", s).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        let r = ctx
            .send(
                "PUT",
                "/api/rewards/policy",
                json!({"policy": {}, "reason": "x", "confirm": "APPLY POLICY"}),
                s,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        let r = ctx
            .send("POST", "/api/auth/developer-mode", json!({"enable": true, "password": "gmpassword1"}), s)
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        let r = ctx
            .send(
                "POST",
                "/api/players/alice/dev/items",
                json!({"op":"add","item_id":"5001","count":1,"confirm":"EDIT PLAYER"}),
                s,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
    }
    // GM can read mail/players/archive checkpoints but readonly cannot mail/send.
    let r = ctx.get("/api/mail", &gm).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = ctx.get("/api/archive/checkpoints", &gm).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = ctx.get("/api/mail", &readonly).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients":"alice","subject":"hi","body":"b","attachments":[]}),
            &readonly,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // Developer mode requires password re-entry.
    let r = ctx
        .send(
            "POST",
            "/api/auth/developer-mode",
            json!({"enable": true, "password": "wrong"}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let dev_owner = ctx.enable_dev(&owner).await;
    let me = ctx.get("/api/auth/me", &dev_owner).await;
    assert_eq!(me.body["user"]["developer_mode"], true);
}

#[tokio::test]
async fn admins_crud_rules() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let created = ctx
        .send(
            "POST",
            "/api/admins",
            json!({"username":"new_admin","password":"password123","role":"admin"}),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK);
    assert_eq!(created.body["username"], "new_admin");
    assert!(created.body.get("password_hash").is_none());
    assert!(created.body.get("password").is_none());

    let dup = ctx
        .send(
            "POST",
            "/api/admins",
            json!({"username":"new_admin","password":"password123","role":"admin"}),
            &owner,
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);

    let badrole = ctx
        .send(
            "POST",
            "/api/admins",
            json!({"username":"x_role","password":"password123","role":"wizard"}),
            &owner,
        )
        .await;
    assert_eq!(badrole.status, StatusCode::BAD_REQUEST);

    let list = ctx.get("/api/admins", &owner).await;
    assert_eq!(list.status, StatusCode::OK);
    let names: Vec<&str> = list.body["admins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["username"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"owner"));
    assert!(names.contains(&"new_admin"));
    assert!(!list.raw.contains("password_hash"));
    assert!(!list.raw.contains("argon"));

    // Patch role + password, then login with new password.
    let patched = ctx
        .send(
            "PATCH",
            "/api/admins/new_admin",
            json!({"role":"gm","password":"newpassword1"}),
            &owner,
        )
        .await;
    assert_eq!(patched.status, StatusCode::OK);
    assert_eq!(patched.body["role"], "gm");
    let old_login = ctx.login_raw("new_admin", "password123", None).await;
    assert_eq!(old_login.status, StatusCode::UNAUTHORIZED);
    let new_login = ctx.login("new_admin", "newpassword1").await;
    assert_eq!(new_login.user["role"], "gm");

    // Cannot delete self, cannot demote/delete last owner.
    let self_del = ctx
        .send("DELETE", "/api/admins/owner", json!({}), &owner)
        .await;
    assert_eq!(self_del.status, StatusCode::CONFLICT);
    let demote_self = ctx
        .send("PATCH", "/api/admins/owner", json!({"role":"admin"}), &owner)
        .await;
    assert_eq!(demote_self.status, StatusCode::CONFLICT);

    // An admin cannot delete the sole owner either.
    let admin = ctx
        .create_admin(&owner, "second_admin", "password123", "admin")
        .await;
    let del_owner = ctx
        .send("DELETE", "/api/admins/owner", json!({}), &admin)
        .await;
    assert_eq!(del_owner.status, StatusCode::CONFLICT);

    let del = ctx
        .send("DELETE", "/api/admins/new_admin", json!({}), &owner)
        .await;
    assert_eq!(del.status, StatusCode::OK);
    assert_eq!(del.body["ok"], true);
    let gone = ctx.login_raw("new_admin", "newpassword1", None).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn change_password_flow() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let wrong = ctx
        .send(
            "POST",
            "/api/auth/password",
            json!({"current_password":"nope","new_password":"newpassword123"}),
            &owner,
        )
        .await;
    assert_eq!(wrong.status, StatusCode::BAD_REQUEST);
    let short = ctx
        .send(
            "POST",
            "/api/auth/password",
            json!({"current_password":OWNER_PW,"new_password":"short"}),
            &owner,
        )
        .await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    let ok = ctx
        .send(
            "POST",
            "/api/auth/password",
            json!({"current_password":OWNER_PW,"new_password":"newpassword123"}),
            &owner,
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK);
    let old = ctx.login_raw("owner", OWNER_PW, None).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = ctx.login("owner", "newpassword123").await;
    assert_eq!(new.user["role"], "owner");
}

#[tokio::test]
async fn bootstrap_writes_random_password_file_and_hashes() {
    let fx = Fixture::new();
    let mut cfg = fx.config();
    cfg.bootstrap_password = None;
    let state = AppState::new(cfg.clone()).await.unwrap();
    let router = build_router(state.clone());
    let ctx = TestCtx {
        fixture: fx,
        state,
        router,
    };
    let pw_file = ctx.fixture.bp.join("bootstrap-owner-password.txt");
    assert!(pw_file.is_file());
    let text = fs::read_to_string(&pw_file).unwrap();
    let password = text
        .lines()
        .find_map(|l| l.strip_prefix("password: "))
        .expect("password line")
        .trim()
        .to_string();
    assert!(password.len() >= 20);
    // admins.json must not contain the plaintext password.
    let admins_raw = fs::read_to_string(ctx.fixture.bp.join("admins.json")).unwrap();
    assert!(!admins_raw.contains(&password));
    assert!(admins_raw.contains("password_hash"));
    let login = ctx.login_raw("owner", &password, None).await;
    assert_eq!(login.status, StatusCode::OK);
    // A second startup does not overwrite the bootstrap password file.
    let before = fs::read_to_string(&pw_file).unwrap();
    let state2 = AppState::new(cfg).await.unwrap();
    assert!(!state2.store.load_admins().admins.is_empty());
    assert_eq!(fs::read_to_string(&pw_file).unwrap(), before);
}

#[tokio::test]
async fn audit_redacts_secrets_and_filters() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    // Policy reason carries a secret-like token; audit must redact it.
    let r = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({
                "policy": {},
                "reason": "rotation password=supersecret123 token: abcdef",
                "confirm": "APPLY POLICY"
            }),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    let audit = ctx.get("/api/audit?actor=owner&action=rewards.policy_update", &owner).await;
    assert_eq!(audit.status, StatusCode::OK);
    let entries = audit.body["entries"].as_array().unwrap();
    assert!(!entries.is_empty());
    let detail = entries[0]["detail"].as_str().unwrap();
    assert!(!detail.contains("supersecret123"), "detail was: {detail}");
    assert!(detail.contains("[REDACTED]"));
    let raw_file = fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap();
    assert!(!raw_file.contains("supersecret123"));
    assert!(raw_file.contains("[REDACTED]"));

    let all = ctx.get("/api/audit?limit=500", &owner).await;
    let entries = all.body["entries"].as_array().unwrap();
    // newest first
    let first_id = entries[0]["id"].as_u64().unwrap();
    let last_id = entries[entries.len() - 1]["id"].as_u64().unwrap();
    assert!(first_id > last_id);
    let q = ctx.get("/api/audit?q=LOGIN&limit=2", &owner).await;
    assert!(q.body["entries"].as_array().unwrap().len() <= 2);
}

#[tokio::test]
async fn store_atomic_persistence_and_backups() {
    let fx = Fixture::new();
    let cfg = fx.config();
    let state = AppState::new(cfg.clone()).await.unwrap();
    let router = build_router(state.clone());
    let ctx = TestCtx {
        fixture: fx,
        state,
        router,
    };
    let owner = ctx.owner().await;
    // Create a second admin and a non-default policy, then reload from disk.
    ctx.send(
        "POST",
        "/api/admins",
        json!({"username":"persist1","password":"password123","role":"admin"}),
        &owner,
    )
    .await;
    let state2 = AppState::new(cfg.clone()).await.unwrap();
    let admins = state2.store.load_admins();
    assert!(admins.admins.iter().any(|a| a.username == "persist1"));
    // Atomic writes leave no temp files in bp dir and backups exist.
    let backups = fs::read_dir(ctx.fixture.bp.join("backups")).unwrap();
    assert!(backups.count() >= 1);
    let tmp_files: Vec<_> = fs::read_dir(&ctx.fixture.bp)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(tmp_files.is_empty());
    let policy_file = ctx.fixture.bp.join("reward_policy.json");
    assert!(policy_file.is_file());
    let policy_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&policy_file).unwrap()).unwrap();
    assert_eq!(policy_json["current"]["version"], 1);
    // Backup pointer works for overview.
    let overview = ctx.get("/api/overview", &owner).await;
    assert_eq!(overview.status, StatusCode::OK);
}

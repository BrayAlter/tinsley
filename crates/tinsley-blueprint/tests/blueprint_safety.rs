//! G1 Blueprint safety regression tests: shared path canonicalization,
//! fail-closed JSON handling, and administrative audit authorization/redaction.

mod common;

use axum::http::StatusCode;
use common::{Fixture, TestCtx, OWNER_PW};
use serde_json::json;
use std::fs;
use std::path::Path;
use tinsley_blueprint::config::Config;
use tinsley_blueprint::{build_router, AppState};

async fn start_with_cfg(fx: Fixture, cfg: Config) -> TestCtx {
    let state = AppState::new(cfg).await.expect("AppState::new");
    let router = build_router(state.clone());
    TestCtx {
        fixture: fx,
        state,
        router,
    }
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[tokio::test]
async fn shared_files_use_canonical_data_blueprint_dir_even_with_separate_private_bp_dir() {
    let fx = Fixture::new();
    let private_bp = fx.root.join("private_bp");
    let shared = fx.data.join("blueprint");
    let mut cfg = fx.config();
    cfg.bp_dir = private_bp.clone();
    assert_ne!(cfg.bp_dir, cfg.shared_dir());
    let ctx = start_with_cfg(fx, cfg).await;
    let owner = ctx.owner().await;

    // Private admin/audit state stays in bp_dir; shared policy/economy files
    // initialize under data_dir/blueprint.
    assert!(private_bp.join("admins.json").is_file());
    assert!(shared.join("reward_policy.json").is_file());
    assert!(shared.join("economy_profiles.json").is_file());
    assert!(shared.join("economy_active.json").is_file());
    for name in ["mail.json", "reward_policy.json", "economy_profiles.json", "economy_active.json"] {
        assert!(
            !private_bp.join(name).exists(),
            "shared file {name} must not be written under private bp_dir"
        );
    }

    // Reward policy write.
    let r = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {}, "reason": "shared path test", "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert!(shared.join("reward_policy.json").is_file());
    assert!(!private_bp.join("reward_policy.json").exists());

    // Economy profile create + activate.
    let created = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name": "Shared Eco", "description": "path", "fields": {}}),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();
    let activated = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/activate"),
            json!({"confirm": "ACTIVATE PROFILE"}),
            &owner,
        )
        .await;
    assert_eq!(activated.status, StatusCode::OK, "{}", activated.raw);
    assert!(shared.join("economy_profiles.json").is_file());
    assert!(shared.join("economy_active.json").is_file());
    assert!(!private_bp.join("economy_profiles.json").exists());
    assert!(!private_bp.join("economy_active.json").exists());

    // Mail send writes shared mail.json and mail_deliveries.json.
    let sent = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice"],
                "subject": "Shared path",
                "body": "Body",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.raw);
    assert!(shared.join("mail.json").is_file());
    assert!(shared.join("mail_deliveries.json").is_file());
    assert!(!private_bp.join("mail.json").exists());
    assert!(!private_bp.join("mail_deliveries.json").exists());

    // Welcome Mail template and test history write to shared dir, not private.
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    let act = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm": "ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(act.status, StatusCode::OK, "{}", act.raw);
    let test = ctx
        .send(
            "POST",
            "/api/mail/welcome/test",
            json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"active"}),
            &owner,
        )
        .await;
    assert_eq!(test.status, StatusCode::OK, "{}", test.raw);
    assert!(shared.join("welcome_mail.json").is_file());
    assert!(shared.join("welcome_test_history.json").is_file());
    assert!(!private_bp.join("welcome_mail.json").exists());
    assert!(!private_bp.join("welcome_test_history.json").exists());

    // Audit remains private state under bp_dir.
    assert!(private_bp.join("audit.jsonl").is_file());
    assert!(!shared.join("audit.jsonl").exists());
}

#[tokio::test]
async fn corrupt_welcome_template_fails_closed_without_overwrite() {
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let path = ctx.fixture.data.join("blueprint").join("welcome_mail.json");
    let corrupt = b"{\"schema\":1,\"enabled\":";
    write_bytes(&path, corrupt);

    let state = ctx.get("/api/mail/welcome", &owner).await;
    assert_eq!(state.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", state.raw);
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", draft.raw);
    let act = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm": "ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(act.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", act.raw);
    assert_eq!(fs::read(&path).unwrap(), corrupt);
}

#[tokio::test]
async fn corrupt_welcome_ledger_and_history_fail_closed_without_overwrite() {
    // Corrupt server-owned entitlement ledger blocks state and mutations.
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let shared = ctx.fixture.data.join("blueprint");
    let ledger = shared.join("welcome_deliveries.json");
    let corrupt = b"not json at all";
    write_bytes(&ledger, corrupt);

    let state = ctx.get("/api/mail/welcome", &owner).await;
    assert_eq!(state.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", state.raw);
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", draft.raw);
    assert_eq!(fs::read(&ledger).unwrap(), corrupt);
    assert!(
        !shared.join("welcome_mail.json").exists(),
        "corrupt ledger must block mutations before the template is written"
    );

    // Corrupt test history blocks welcome test send before mail.json mutation.
    let fx2 = Fixture::new();
    let ctx2 = fx2.start().await;
    let owner2 = ctx2.owner().await;
    let draft = ctx2
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[]}),
            &owner2,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    let act = ctx2
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm": "ACTIVATE WELCOME MAIL"}),
            &owner2,
        )
        .await;
    assert_eq!(act.status, StatusCode::OK, "{}", act.raw);
    let shared2 = ctx2.fixture.data.join("blueprint");
    let template_before = fs::read(shared2.join("welcome_mail.json")).unwrap();
    let hist = shared2.join("welcome_test_history.json");
    let corrupt_hist = b"{\"schema\":1,\"deliveries\":";
    write_bytes(&hist, corrupt_hist);

    let state = ctx2.get("/api/mail/welcome", &owner2).await;
    assert_eq!(state.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", state.raw);
    let test = ctx2
        .send(
            "POST",
            "/api/mail/welcome/test",
            json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"active"}),
            &owner2,
        )
        .await;
    assert_eq!(test.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", test.raw);
    assert_eq!(fs::read(&hist).unwrap(), corrupt_hist);
    assert_eq!(fs::read(shared2.join("welcome_mail.json")).unwrap(), template_before);
    assert!(!shared2.join("mail.json").exists());
}

#[tokio::test]
async fn corrupt_reward_policy_fails_closed_without_overwrite() {
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let policy_path = ctx.fixture.data.join("blueprint").join("reward_policy.json");
    let corrupt = b"{broken policy json";
    write_bytes(&policy_path, corrupt);

    let get = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(get.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", get.raw);
    let put = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {}, "reason": "repair", "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(put.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", put.raw);
    let reset = ctx
        .send("POST", "/api/rewards/reset", json!({"confirm": "RESET POLICY"}), &owner)
        .await;
    assert_eq!(reset.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", reset.raw);
    let preview = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients":"alice","subject":"hi","body":"b","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(preview.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", preview.raw);
    assert_eq!(fs::read(&policy_path).unwrap(), corrupt);

    // Startup's ensure_policy_file only creates missing files; it must not
    // overwrite the corrupt present file.
    let state2 = AppState::new(ctx.state.cfg.clone()).await;
    assert!(state2.is_ok(), "startup should not fail on corrupt policy read path");
    assert_eq!(fs::read(&policy_path).unwrap(), corrupt);
}

#[tokio::test]
async fn corrupt_economy_profiles_and_active_fail_closed_without_overwrite() {
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let shared = ctx.fixture.data.join("blueprint");
    let profiles_path = shared.join("economy_profiles.json");
    let corrupt_profiles = b"[] not an economy file";
    write_bytes(&profiles_path, corrupt_profiles);

    let list = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(list.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", list.raw);
    let create = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name":"Nope","description":"","fields":{}}),
            &owner,
        )
        .await;
    assert_eq!(create.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", create.raw);
    let update = ctx
        .send(
            "PUT",
            "/api/economy/profiles/default",
            json!({"name":"Changed","description":"","fields":{}}),
            &owner,
        )
        .await;
    assert_eq!(update.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", update.raw);
    let activate = ctx
        .send(
            "POST",
            "/api/economy/profiles/default/activate",
            json!({"confirm":"ACTIVATE PROFILE"}),
            &owner,
        )
        .await;
    assert_eq!(activate.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", activate.raw);
    let deactivate = ctx
        .send("POST", "/api/economy/profiles/default/deactivate", json!({}), &owner)
        .await;
    assert_eq!(deactivate.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", deactivate.raw);
    assert_eq!(fs::read(&profiles_path).unwrap(), corrupt_profiles);

    // Corrupt active file blocks reads and mutations that would overwrite it.
    let fx2 = Fixture::new();
    let ctx2 = fx2.start().await;
    let owner2 = ctx2.owner().await;
    let shared2 = ctx2.fixture.data.join("blueprint");
    let active_path = shared2.join("economy_active.json");
    let profiles_before = fs::read(shared2.join("economy_profiles.json")).unwrap();
    let corrupt_active = b"\"not an object\"";
    write_bytes(&active_path, corrupt_active);

    let list = ctx2.get("/api/economy/profiles", &owner2).await;
    assert_eq!(list.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", list.raw);
    let create = ctx2
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name":"Nope","description":"","fields":{}}),
            &owner2,
        )
        .await;
    assert_eq!(create.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", create.raw);
    let activate = ctx2
        .send(
            "POST",
            "/api/economy/profiles/default/activate",
            json!({"confirm":"ACTIVATE PROFILE"}),
            &owner2,
        )
        .await;
    assert_eq!(activate.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", activate.raw);
    let deactivate = ctx2
        .send("POST", "/api/economy/profiles/default/deactivate", json!({}), &owner2)
        .await;
    assert_eq!(deactivate.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", deactivate.raw);
    assert_eq!(fs::read(&active_path).unwrap(), corrupt_active);
    assert_eq!(fs::read(shared2.join("economy_profiles.json")).unwrap(), profiles_before);
}

#[tokio::test]
async fn corrupt_mail_delivery_file_and_mail_json_fail_closed_without_overwrite() {
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let shared = ctx.fixture.data.join("blueprint");
    let deliv_path = shared.join("mail_deliveries.json");
    let corrupt = b"{\"schema\":1,\"deliveries\":[";
    write_bytes(&deliv_path, corrupt);

    let send_body = json!({
        "recipients": ["alice"],
        "subject": "Hi",
        "body": "Body",
        "attachments": [],
        "confirm": "SEND"
    });
    let send = ctx.send("POST", "/api/mail/send", send_body.clone(), &owner).await;
    assert_eq!(send.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", send.raw);
    assert_eq!(fs::read(&deliv_path).unwrap(), corrupt);
    assert!(
        !shared.join("mail.json").exists(),
        "corrupt delivery file must refuse send before mail.json is written"
    );
    let list = ctx.get("/api/mail", &owner).await;
    assert_eq!(list.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", list.raw);
    assert_eq!(fs::read(&deliv_path).unwrap(), corrupt);

    // Corrupt mail.json is not overwritten by migration/send/startup.
    let fx2 = Fixture::new();
    let ctx2 = fx2.start().await;
    let owner2 = ctx2.owner().await;
    let shared2 = ctx2.fixture.data.join("blueprint");
    let mail_path = shared2.join("mail.json");
    let corrupt_mail = b"{\"schema\":2,\"mails\":[";
    write_bytes(&mail_path, corrupt_mail);
    let send = ctx2.send("POST", "/api/mail/send", send_body, &owner2).await;
    assert_eq!(send.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", send.raw);
    assert_eq!(fs::read(&mail_path).unwrap(), corrupt_mail);
    let list = ctx2.get("/api/mail", &owner2).await;
    assert_eq!(list.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", list.raw);
    assert_eq!(fs::read(&mail_path).unwrap(), corrupt_mail);
    let state2 = AppState::new(ctx2.state.cfg.clone()).await;
    assert!(state2.is_ok());
    assert_eq!(fs::read(&mail_path).unwrap(), corrupt_mail);
}

#[tokio::test]
async fn corrupt_admins_json_fails_startup_auth_and_mutations_closed() {
    // Startup must fail closed and must not bootstrap over corrupt admins.json.
    let fx = Fixture::new();
    let mut cfg = fx.config();
    cfg.bootstrap_password = None;
    let admins_path = fx.bp.join("admins.json");
    let corrupt = b"{\"schema\":1,\"admins\":[{\"username\":\"owner\"";
    write_bytes(&admins_path, corrupt);
    let res = AppState::new(cfg).await;
    assert!(res.is_err(), "AppState::new must fail on corrupt admins.json");
    assert_eq!(fs::read(&admins_path).unwrap(), corrupt);
    assert!(!fx.bp.join("bootstrap-owner-password.txt").exists());

    // Unsupported admins schema also fails closed without overwrite.
    let fx_schema = Fixture::new();
    let schema_path = fx_schema.bp.join("admins.json");
    let unsupported = b"{\"schema\":2,\"admins\":[]}";
    write_bytes(&schema_path, unsupported);
    let res = AppState::new(fx_schema.config()).await;
    assert!(res.is_err(), "unsupported admins.json schema must fail closed");
    assert_eq!(fs::read(&schema_path).unwrap(), unsupported);

    // Once running, corrupting admins.json makes auth and admin mutations fail
    // closed without overwriting the file.
    let fx2 = Fixture::new();
    let ctx = fx2.start().await;
    let owner = ctx.owner().await;
    let admins_path2 = ctx.fixture.bp.join("admins.json");
    let corrupt2 = b"{not json";
    write_bytes(&admins_path2, corrupt2);
    let list = ctx.get("/api/admins", &owner).await;
    assert_eq!(list.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", list.raw);
    let create = ctx
        .send(
            "POST",
            "/api/admins",
            json!({"username":"new_admin","password":"password123","role":"admin"}),
            &owner,
        )
        .await;
    assert_eq!(create.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", create.raw);
    let login = ctx.login_raw("owner", OWNER_PW, None).await;
    assert_eq!(login.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", login.raw);
    assert_eq!(fs::read(&admins_path2).unwrap(), corrupt2);
}

#[tokio::test]
async fn dev_player_edits_refuse_corrupt_target_saves() {
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let dev = ctx.enable_dev(&owner).await;

    // Invalid JSON progress save.
    let progress_path = ctx.fixture.data.join("progress_alice.json");
    let corrupt_progress = b"{\"role_id\": 12345, \"items\": [";
    write_bytes(&progress_path, corrupt_progress);
    let r = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"5002","count":1,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    assert_eq!(fs::read(&progress_path).unwrap(), corrupt_progress);
    assert!(
        !ctx.fixture.data.join("checkpoints").exists(),
        "corrupt save must be refused before checkpoint creation"
    );

    // Invalid JSON prog save.
    let prog_path = ctx.fixture.data.join("prog_alice.json");
    let corrupt_prog = b"{\"wallet\":";
    write_bytes(&prog_path, corrupt_prog);
    let r = ctx
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"1","delta":10,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    assert_eq!(fs::read(&prog_path).unwrap(), corrupt_prog);

    // Structurally corrupt save fields (valid JSON, wrong shape) also refuse.
    let fx2 = Fixture::new();
    let ctx2 = fx2.start().await;
    let owner2 = ctx2.owner().await;
    let dev2 = ctx2.enable_dev(&owner2).await;
    let progress2 = ctx2.fixture.data.join("progress_alice.json");
    let bad_shape_progress = b"{\"role_id\":12345,\"items\":\"not-an-array\"}";
    write_bytes(&progress2, bad_shape_progress);
    let r = ctx2
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"5002","count":1,"confirm":"EDIT PLAYER"}),
            &dev2,
        )
        .await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    assert_eq!(fs::read(&progress2).unwrap(), bad_shape_progress);

    let prog2 = ctx2.fixture.data.join("prog_alice.json");
    let bad_shape_prog = b"{\"wallet\":\"not-an-object\"}";
    write_bytes(&prog2, bad_shape_prog);
    let r = ctx2
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"1","delta":10,"confirm":"EDIT PLAYER"}),
            &dev2,
        )
        .await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    assert_eq!(fs::read(&prog2).unwrap(), bad_shape_prog);

    let bad_wallet_value = b"{\"wallet\":{\"1\":\"not-an-integer\"}}";
    write_bytes(&prog2, bad_wallet_value);
    let r = ctx2
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"1","delta":10,"confirm":"EDIT PLAYER"}),
            &dev2,
        )
        .await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    assert_eq!(fs::read(&prog2).unwrap(), bad_wallet_value);
}

#[tokio::test]
async fn audit_requires_owner_or_admin_and_redacts_sensitive_details() {
    let fx = Fixture::new();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let admin = ctx
        .create_admin(&owner, "audit_admin", "adminpassword1", "admin")
        .await;
    let gm = ctx
        .create_admin(&owner, "audit_gm", "gmpassword1", "gm")
        .await;
    let readonly = ctx
        .create_admin(&owner, "audit_ro", "ropassword1", "readonly")
        .await;

    for denied in [&gm, &readonly] {
        let r = ctx.get("/api/audit?limit=10", denied).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.raw);
    }
    let owner_audit = ctx.get("/api/audit?limit=10", &owner).await;
    assert_eq!(owner_audit.status, StatusCode::OK, "{}", owner_audit.raw);
    let admin_audit = ctx.get("/api/audit?limit=10", &admin).await;
    assert_eq!(admin_audit.status, StatusCode::OK, "{}", admin_audit.raw);

    let secret_reason = "rotation passwd=alpha1 password: beta2 token=gamma3 auth=delta4 auth_token: epsilon5 Authorization: Bearer abc.def.ghi";
    let r = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {}, "reason": secret_reason, "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);

    let audit = ctx
        .get("/api/audit?action=rewards.policy_update&limit=10", &owner)
        .await;
    assert_eq!(audit.status, StatusCode::OK, "{}", audit.raw);
    let entries = audit.body["entries"].as_array().unwrap();
    assert!(!entries.is_empty());
    let detail = entries[0]["detail"].as_str().unwrap();
    for secret in [
        "alpha1", "beta2", "gamma3", "delta4", "epsilon5", "abc.def.ghi",
    ] {
        assert!(!detail.contains(secret), "audit detail leaked {secret}: {detail}");
    }
    assert!(detail.contains("[REDACTED]"), "detail was: {detail}");

    let raw_file = fs::read_to_string(ctx.fixture.bp.join("audit.jsonl")).unwrap();
    for secret in [
        "alpha1", "beta2", "gamma3", "delta4", "epsilon5", "abc.def.ghi",
    ] {
        assert!(!raw_file.contains(secret), "audit.jsonl leaked {secret}");
    }
    assert!(raw_file.contains("[REDACTED]"));
}

#[test]
fn config_shared_dir_and_bp_dir_mismatch_are_enforced() {
    let fx = Fixture::new();
    let cfg = fx.config();
    assert_eq!(cfg.shared_dir(), fx.data.join("blueprint"));
    assert_eq!(cfg.shared_path("mail_deliveries.json"), fx.data.join("blueprint").join("mail_deliveries.json"));
    assert_eq!(Config::resolve_bp_dir(&fx.data, None).unwrap(), cfg.shared_dir());

    let same = cfg.shared_dir().to_string_lossy().to_string();
    assert_eq!(
        Config::resolve_bp_dir(&fx.data, Some(&same)).unwrap(),
        cfg.shared_dir()
    );
    let mismatched = fx.root.join("other_blueprint").to_string_lossy().to_string();
    let err = Config::resolve_bp_dir(&fx.data, Some(&mismatched)).unwrap_err();
    assert!(err.contains("TINSLEY_BLUEPRINT_DATA_DIR"), "error: {err}");

    // A Config::test with a separate private bp_dir still keeps shared paths
    // canonical under data_dir/blueprint.
    let mut split = cfg.clone();
    split.bp_dir = fx.root.join("private_state");
    assert_eq!(split.shared_dir(), fx.data.join("blueprint"));
    assert_eq!(split.mail_file(), fx.data.join("blueprint").join("mail.json"));
}

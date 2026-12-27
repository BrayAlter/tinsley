mod common;

use axum::http::StatusCode;
use common::{Fixture, TestCtx};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tinsley_blueprint::api_monitor::{
    load_history_tail, push_metric_sample, MetricSample, MAX_HISTORY_SAMPLES,
};
use tinsley_blueprint::config::Environment;
use tinsley_blueprint::sha256::sha256_file;
use tinsley_blueprint::util::now_ms;
use tinsley_blueprint::{build_router, AppState};

fn progress_account(fx: &Fixture, account: &str, uid: u64, map_id: u64, task_id: u64) {
    fx.write_json(
        &fx.data.join(format!("progress_{account}.json")),
        &json!({
            "role_id": uid,
            "role_name": account,
            "map_id": map_id,
            "task": {"task_id": task_id, "task_type": 1, "step_idx": 0, "progress": [], "finished": []},
            "items": []
        }),
    );
    fx.write_json(
        &fx.data.join(format!("prog_{account}.json")),
        &json!({
            "wallet": {"1": 10},
            "team_level": 1,
            "world_level": 1,
            "completed_tasks": [],
            "chars": {},
            "side_tasks": {}
        }),
    );
}

fn dir_hashes(dir: &Path) -> BTreeMap<String, String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.is_file() {
                out.insert(rel, sha256_file(&p).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn find_count(v: &Value, id: &str) -> Option<u64> {
    v.as_array()?
        .iter()
        .find(|x| x["item_id"] == id)
        .and_then(|x| x["count"].as_u64())
}

#[tokio::test]
async fn environment_exposed_in_status_and_overview() {
    // Default fixture is isolated.
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let status = ctx
        .raw_request("GET", "/api/auth/status", None, None, None, None)
        .await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.body["environment"]["id"], "isolated");
    assert_eq!(status.body["environment"]["label"], "Isolated development");
    assert_eq!(status.body["environment"]["is_live"], false);
    assert!(status.body["environment"]["description"]
        .as_str()
        .unwrap()
        .contains("isolated"));

    let overview = ctx.get("/api/overview", &owner).await;
    assert_eq!(overview.status, StatusCode::OK);
    assert_eq!(overview.body["environment"]["id"], "isolated");
    assert_eq!(overview.body["environment"]["label"], "Isolated development");
    assert_eq!(overview.body["environment"]["is_live"], false);
}

#[tokio::test]
async fn brand_login_art_is_public_allowlisted_and_falls_back_gracefully() {
    let fx = Fixture::new();
    let ctx = fx.start().await;

    // Unauthenticated status advertises no artwork until a local private file exists.
    let status = ctx
        .raw_request("GET", "/api/brand/status", None, None, None, None)
        .await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(status.body["login_art_url"].is_null());
    let missing = ctx
        .raw_request("GET", "/api/brand/login-art", None, None, None, None)
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.error_code().as_deref(), Some("BRAND_ASSET_NOT_FOUND"));

    // A local private file in the fixed brand directory is served publicly for login.
    let brand_dir = ctx.fixture.bp.join("brand");
    fs::create_dir_all(&brand_dir).unwrap();
    fs::write(brand_dir.join("login-art.webp"), b"RIFF\x00\x00\x00\x00WEBP").unwrap();

    let status = ctx
        .raw_request("GET", "/api/brand/status", None, None, None, None)
        .await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(status.body["login_art_url"]
        .as_str()
        .unwrap()
        .starts_with("/api/brand/login-art"));

    let art = ctx
        .raw_request("GET", "/api/brand/login-art", None, None, None, None)
        .await;
    assert_eq!(art.status, StatusCode::OK);
    assert_eq!(art.header("content-type").as_deref(), Some("image/webp"));
    assert_eq!(art.header("x-content-type-options").as_deref(), Some("nosniff"));
    assert!(art.raw.starts_with("RIFF"));
}

#[tokio::test]
async fn environment_live_and_staging_in_endpoints() {
    for (env, id, label, is_live) in [
        (Environment::Live, "live", "Live Tinsley", true),
        (Environment::Staging, "staging", "Staging", false),
    ] {
        let fx = Fixture::new();
        let mut cfg = fx.config();
        cfg.environment = env;
        let state = AppState::new(cfg).await.unwrap();
        let router = build_router(state.clone());
        let ctx = TestCtx {
            fixture: fx,
            state,
            router,
        };
        let status = ctx
            .raw_request("GET", "/api/auth/status", None, None, None, None)
            .await;
        assert_eq!(status.body["environment"]["id"], id);
        assert_eq!(status.body["environment"]["label"], label);
        assert_eq!(status.body["environment"]["is_live"], is_live);
        let owner = ctx.owner().await;
        let overview = ctx.get("/api/overview", &owner).await;
        assert_eq!(overview.body["environment"]["id"], id);
        assert_eq!(overview.body["environment"]["label"], label);
        assert_eq!(overview.body["environment"]["is_live"], is_live);
    }
}

#[tokio::test]
async fn reward_preview_draft_is_evaluated_without_mutation() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let policy_file = ctx.fixture.bp.join("reward_policy.json");
    let before_policy = fs::read(&policy_file).unwrap();
    let audit_file = ctx.fixture.bp.join("audit.jsonl");
    let before_audit = fs::read(&audit_file).unwrap_or_default();

    let base = json!([
        {"item_id": "5001", "count": 2},
        {"item_id": "1", "count": 5}
    ]);

    // Saved policy preview keeps existing fields and adds evaluated_policy metadata.
    let saved = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({"source": "quest", "category": "equipment", "base_rewards": base}),
            &owner,
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.raw);
    assert_eq!(saved.body["evaluated_policy"], "saved");
    assert_eq!(saved.body["saved_policy_version"], 1);
    assert_eq!(saved.body["policy_version"], 1);
    assert_eq!(saved.body["effective_multiplier"], 1.0);
    assert_eq!(find_count(&saved.body["final"], "5001"), Some(2));
    assert_eq!(find_count(&saved.body["final"], "1"), Some(5));

    // Draft policy with a different multiplier, additions, and attacks on a
    // protected default item (must still be protected).
    let draft_policy = json!({
        "global": {"item_multiplier": 3.0, "currency_multiplier": 1.0, "exp_multiplier": 1.0},
        "categories": {},
        "sources": {
            "quest": {
                "additions": [{"item_id": "6001", "count": 4}],
                "removals": ["1"],
                "replacements": [{"from_item_id": "1", "to_item_id": "6002", "count": 9}]
            }
        },
        "protected_item_ids": [],
        "limits": {"max_multiplier": 10000.0}
    });
    let draft = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({
                "source": "quest",
                "category": "equipment",
                "base_rewards": base,
                "policy": draft_policy
            }),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    assert_eq!(draft.body["evaluated_policy"], "draft");
    assert_eq!(draft.body["saved_policy_version"], 1);
    assert_eq!(draft.body["policy_version"], 0);
    assert_eq!(draft.body["effective_multiplier"], 3.0);
    assert_eq!(find_count(&draft.body["final"], "5001"), Some(6));
    assert_eq!(find_count(&draft.body["final"], "1"), Some(5));
    assert_eq!(find_count(&draft.body["final"], "6001"), Some(4));
    let protected = draft.body["per_item"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["item_id"] == "1")
        .unwrap();
    assert_eq!(protected["protected"], true);
    assert_eq!(protected["action"], "protected");
    assert_eq!(protected["final_count"], 5);
    let warnings = draft.body["warnings"].to_string();
    assert!(warnings.contains("removal of protected item 1 skipped"));
    assert!(warnings.contains("replacement of protected item 1 skipped"));

    // Saved version and file were not mutated by draft previews or audit.
    assert_eq!(fs::read(&policy_file).unwrap(), before_policy);
    let stored: Value = serde_json::from_slice(&before_policy).unwrap();
    assert_eq!(stored["current"]["version"], 1);
    assert_eq!(stored["history"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read(&audit_file).unwrap_or_default(), before_audit);

    // Invalid drafts are rejected with HTTP 400 and never mutate state.
    for bad_policy in [
        json!({"global": {"item_multiplier": 99999.0}}),
        json!({"sources": {"quest": {"additions": [{"item_id": "999999", "count": 1}]}}}),
        json!({"categories": {"bogus": 2.0}}),
        json!({"global": {"item_multiplier": 0.0}}),
    ] {
        let bad = ctx
            .send(
                "POST",
                "/api/rewards/preview",
                json!({
                    "source": "quest",
                    "category": "equipment",
                    "base_rewards": [{"item_id": "5001", "count": 2}],
                    "policy": bad_policy
                }),
                &owner,
            )
            .await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{}", bad.raw);
    }
    assert_eq!(fs::read(&policy_file).unwrap(), before_policy);
    let after_bad = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(after_bad.body["version"], 1);

    // Omitting policy still evaluates the saved identity policy.
    let saved_again = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({"source": "quest", "category": "equipment", "base_rewards": base}),
            &owner,
        )
        .await;
    assert_eq!(saved_again.status, StatusCode::OK);
    assert_eq!(saved_again.body["evaluated_policy"], "saved");
    assert_eq!(saved_again.body["saved_policy_version"], 1);
    assert_eq!(saved_again.body["policy_version"], 1);
    assert_eq!(saved_again.body["effective_multiplier"], 1.0);
    assert_eq!(find_count(&saved_again.body["final"], "5001"), Some(2));
}

#[tokio::test]
async fn monitor_history_empty_loaded_filtered_and_persisted() {
    // Zero samples works and is readable by the readonly role.
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let readonly = ctx
        .create_admin(&owner, "ro_history", "password123", "readonly")
        .await;
    let empty = ctx.get("/api/monitor/history", &readonly).await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.raw);
    assert_eq!(empty.body["samples"], json!([]));
    assert_eq!(empty.body["interval_seconds"], 15);
    assert_eq!(empty.body["retention_minutes"], 720);
    assert!(empty.body["generated_at_ms"].as_i64().unwrap() > 0);
    let notes = empty.body["notes"].as_array().unwrap();
    assert!(!notes.is_empty());
    assert!(notes.iter().any(|n| n.as_str().unwrap().contains("null")));

    // Persist samples to JSONL before startup, then verify tail load and filtering.
    let fx = Fixture::new();
    let now = now_ms();
    let history_file = fx.bp.join("metrics_history.jsonl");
    let samples = vec![
        MetricSample {
            ts_ms: now - 170 * 60_000,
            cpu_percent: Some(12.5),
            memory_mb: Some(256.0),
            online_players: Some(2),
            gateway_latency_ms: Some(1.25),
            ..Default::default()
        },
        MetricSample {
            ts_ms: now - 30 * 60_000,
            cpu_percent: Some(25.0),
            memory_mb: None,
            online_players: None,
            gateway_latency_ms: None,
            ..Default::default()
        },
        MetricSample {
            ts_ms: now - 5 * 60_000,
            cpu_percent: None,
            memory_mb: None,
            online_players: None,
            gateway_latency_ms: None,
            ..Default::default()
        },
    ];
    let mut body = String::new();
    for s in &samples {
        body.push_str(&serde_json::to_string(s).unwrap());
        body.push('\n');
    }
    fs::write(&history_file, body).unwrap();
    assert_eq!(load_history_tail(&history_file, 2).len(), 2);

    let state = AppState::new(fx.config()).await.unwrap();
    let router = build_router(state.clone());
    let ctx = TestCtx {
        fixture: fx,
        state,
        router,
    };
    let owner = ctx.owner().await;

    let h60 = ctx.get("/api/monitor/history?minutes=60", &owner).await;
    assert_eq!(h60.status, StatusCode::OK, "{}", h60.raw);
    let got = h60.body["samples"].as_array().unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0]["ts_ms"], samples[1].ts_ms);
    assert_eq!(got[0]["cpu_percent"], 25.0);
    assert_eq!(got[0]["memory_mb"], Value::Null);
    assert_eq!(got[0]["online_players"], Value::Null);
    assert_eq!(got[0]["gateway_latency_ms"], Value::Null);
    assert_eq!(got[1]["ts_ms"], samples[2].ts_ms);
    assert_eq!(got[1]["cpu_percent"], Value::Null);

    let default_window = ctx.get("/api/monitor/history", &owner).await;
    assert_eq!(default_window.body["samples"].as_array().unwrap().len(), 2);
    let h180 = ctx.get("/api/monitor/history?minutes=180", &owner).await;
    let got180 = h180.body["samples"].as_array().unwrap();
    assert_eq!(got180.len(), 3);
    assert_eq!(got180[0]["ts_ms"], samples[0].ts_ms);
    assert_eq!(got180[0]["gateway_latency_ms"], 1.25);
    let hclamped = ctx.get("/api/monitor/history?minutes=99999", &owner).await;
    assert_eq!(hclamped.body["samples"].as_array().unwrap().len(), 3);

    // New samples append to memory and JSONL; missing values remain null.
    let appended = MetricSample {
        ts_ms: now_ms(),
        cpu_percent: None,
        memory_mb: None,
        online_players: None,
        gateway_latency_ms: None,
        ..Default::default()
    };
    push_metric_sample(&ctx.state, appended.clone());
    let raw = fs::read_to_string(&history_file).unwrap();
    let lines: Vec<&str> = raw.lines().collect();
    assert_eq!(lines.len(), 4);
    let last: MetricSample = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(last, appended);
    assert_eq!(load_history_tail(&history_file, MAX_HISTORY_SAMPLES).len(), 4);
    let after = ctx.get("/api/monitor/history?minutes=60", &owner).await;
    assert_eq!(after.body["samples"].as_array().unwrap().len(), 3);

    // With probe_system disabled and gateway port 0, a real collected sample
    // has null measurements rather than fabricated values.
    let fx2 = Fixture::new();
    let mut cfg2 = fx2.config();
    cfg2.probe_system = false;
    cfg2.game_gate_port = 0;
    cfg2.recorder_gate_port = 0;
    let state2 = AppState::new(cfg2).await.unwrap();
    let router2 = build_router(state2.clone());
    let ctx2 = TestCtx {
        fixture: fx2,
        state: state2,
        router: router2,
    };
    let collected = tinsley_blueprint::api_monitor::collect_metric_sample(&ctx2.state).await;
    assert_eq!(collected.cpu_percent, None);
    assert_eq!(collected.memory_mb, None);
    assert_eq!(collected.online_players, None);
    assert_eq!(collected.gateway_latency_ms, None);
    assert!(collected.ts_ms > 0);
}

#[tokio::test]
async fn archive_protected_checkpoint_is_read_only_clone_source() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let created = ctx
        .send(
            "POST",
            "/api/archive/checkpoints",
            json!({"name": "tester5_protected_snap", "account": "alice", "kind": "manual"}),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    assert_eq!(created.body["protected"], true);
    let cp_dir = ctx.fixture.data.join("checkpoints").join("tester5_protected_snap");
    let before = dir_hashes(&cp_dir);
    assert!(before.contains_key("manifest.json"));

    let list = ctx.get("/api/archive/checkpoints", &owner).await;
    let item = list.body["checkpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "tester5_protected_snap")
        .unwrap();
    assert_eq!(item["protected"], true);
    assert_eq!(item["source_immutable"], true);

    let inspect = ctx
        .get("/api/archive/checkpoints/tester5_protected_snap", &owner)
        .await;
    assert_eq!(inspect.status, StatusCode::OK);
    assert_eq!(inspect.body["protected"], true);
    assert_eq!(inspect.body["source_immutable"], true);

    // Clone the protected checkpoint into a disposable target.
    let clone = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint": "tester5_protected_snap", "target_account": "qa_prot_clone", "confirm": "CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(clone.status, StatusCode::OK, "{}", clone.raw);
    assert_eq!(clone.body["ok"], true);
    assert_eq!(clone.body["source_immutable"], true);
    assert_eq!(clone.body["source_verified"], true);
    assert_eq!(clone.body["protected"], true);
    assert_eq!(clone.body["files_cloned"], 5);
    assert!(ctx.fixture.data.join("progress_qa_prot_clone.json").is_file());
    assert!(ctx.fixture.data.join("prog_qa_prot_clone.json").is_file());

    // Source directory files and hashes are byte-for-byte unchanged.
    let after = dir_hashes(&cp_dir);
    assert_eq!(before, after);
    let manifest: Value = serde_json::from_slice(&fs::read(cp_dir.join("manifest.json")).unwrap())
        .unwrap();
    assert_eq!(manifest["account"], "alice");
    let verify = ctx
        .send(
            "POST",
            "/api/archive/checkpoints/tester5_protected_snap/verify",
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(verify.body["ok"], true);

    // Existing safeguards remain: typed confirmation, protected target,
    // gateway gating and protected restore refusal.
    let bad_confirm = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint": "tester5_protected_snap", "target_account": "qa_nope", "confirm": "NOPE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    let protected_target = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint": "tester5_protected_snap", "target_account": "qa_tester5", "confirm": "CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(protected_target.status, StatusCode::FORBIDDEN);
    let port = ctx.state.cfg.game_gate_port;
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let blocked = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint": "tester5_protected_snap", "target_account": "qa_blocked", "confirm": "CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    drop(listener);
    let restore_protected = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint": "tester5_protected_snap", "account": "alice", "confirm": "RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(restore_protected.status, StatusCode::FORBIDDEN);
    let restore_protected_account = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint": "cp_other", "account": "tester5", "confirm": "RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(restore_protected_account.status, StatusCode::FORBIDDEN);
    let bad_name = ctx.get("/api/archive/checkpoints/..%2Fevil", &owner).await;
    assert!(bad_name.status == StatusCode::BAD_REQUEST || bad_name.status == StatusCode::NOT_FOUND);
    let clone_bad_name = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint": "../evil", "target_account": "qa_evil", "confirm": "CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(clone_bad_name.status, StatusCode::BAD_REQUEST);

    // A tampered source checkpoint is refused before any clone write.
    let cp2 = ctx
        .send(
            "POST",
            "/api/archive/checkpoints",
            json!({"name": "cp_tamper_src", "account": "alice", "kind": "manual"}),
            &owner,
        )
        .await;
    assert_eq!(cp2.status, StatusCode::OK);
    let tamper_path = ctx
        .fixture
        .data
        .join("checkpoints")
        .join("cp_tamper_src")
        .join("files")
        .join("progress_alice.json");
    fs::write(&tamper_path, b"{\"tampered\":true}").unwrap();
    let tampered_clone = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint": "cp_tamper_src", "target_account": "qa_tampered", "confirm": "CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(tampered_clone.status, StatusCode::CONFLICT);
    assert!(!ctx.fixture.data.join("progress_qa_tampered.json").exists());
}

#[tokio::test]
async fn players_classification_filter_and_names() {
    let fx = Fixture::new();
    let accounts: [(&str, u64, u64, u64); 15] = [
        ("tester", 900, 100001001001, 100),
        ("tester5", 901, 100001001001, 100),
        ("itestfoo", 902, 100001001001, 100),
        ("qareadinessprobe1", 903, 100001001001, 100),
        ("probe1", 904, 100001001001, 100),
        ("conformance_7", 905, 100001001001, 100),
        ("regress1", 906, 100001001001, 100),
        ("verify-replay2", 907, 100001001001, 100),
        ("official-replay1", 908, 100001001001, 100),
        ("sysreplay1", 909, 100001001001, 100),
        ("sys-replay1", 910, 100001001001, 100),
        ("dbg1", 911, 100001001001, 100),
        ("bpe2e1", 912, 100001001001, 100),
        ("bp-abc", 913, 100001001001, 100),
        ("ordinary", 914, 100001001001, 100),
    ];
    for (a, uid, map, task) in accounts {
        progress_account(&fx, a, uid, map, task);
    }
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let list = ctx.get("/api/players?limit=500", &owner).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.raw);
    let players = list.body["players"].as_array().unwrap();
    let class_of = |acct: &str| -> (String, String) {
        let p = players.iter().find(|p| p["account"] == acct).unwrap();
        (
            p["account_class"].as_str().unwrap().to_string(),
            p["account_class_basis"].as_str().unwrap().to_string(),
        )
    };
    let player_basis = "Heuristic: no automated-test naming marker was found; treated as a regular player account";
    let tester_basis = "Heuristic: account name is tester or tester followed only by digits";
    assert_eq!(class_of("alice"), ("player".into(), player_basis.into()));
    assert_eq!(class_of("bob"), ("player".into(), player_basis.into()));
    // qa_tester matches the QA account naming pattern (qa + underscore), so it
    // is classified as synthetic with a readable heuristic basis.
    assert_eq!(
        class_of("qa_tester"),
        (
            "synthetic".into(),
            "Heuristic: account name matches QA-prefixed account pattern".into()
        )
    );
    assert_eq!(class_of("ordinary"), ("player".into(), player_basis.into()));
    assert_eq!(class_of("tester"), ("tester".into(), tester_basis.into()));
    assert_eq!(class_of("tester5"), ("tester".into(), tester_basis.into()));
    for acct in [
        "itestfoo",
        "qareadinessprobe1",
        "probe1",
        "conformance_7",
        "regress1",
        "verify-replay2",
        "official-replay1",
        "sysreplay1",
        "sys-replay1",
        "dbg1",
        "bpe2e1",
        "bp-abc",
    ] {
        let (cls, basis) = class_of(acct);
        assert_eq!(cls, "synthetic", "{acct}");
        assert!(basis.starts_with("Heuristic:"), "{acct}: {basis}");
    }
    // Existing fields remain present and unchanged.
    let alice = players.iter().find(|p| p["account"] == "alice").unwrap();
    assert_eq!(alice["uid"], 12345);
    assert_eq!(alice["synthetic"], false);
    assert_eq!(alice["current_task"]["task_id"], 100);
    assert!(alice.get("map_name").is_some());
    assert_eq!(alice["map_name"], Value::Null);
    assert_eq!(alice["active_task_name"], Value::Null);
    let qa = players.iter().find(|p| p["account"] == "qa_tester").unwrap();
    assert_eq!(qa["synthetic"], true);

    let testers = ctx.get("/api/players?class=tester&limit=500", &owner).await;
    assert_eq!(testers.body["total"], 2);
    assert!(testers.body["players"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["account_class"] == "tester"));
    let synthetic = ctx.get("/api/players?class=synthetic&limit=500", &owner).await;
    assert_eq!(synthetic.body["total"], 13);
    assert!(synthetic.body["players"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["account_class"] == "synthetic"));
    // qa_tester is included in the synthetic bucket by the new pattern.
    assert!(synthetic.body["players"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["account"] == "qa_tester"));
    let ordinary_players = ctx.get("/api/players?class=player&limit=500", &owner).await;
    let names: Vec<&str> = ordinary_players.body["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["account"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"alice"));
    assert!(names.contains(&"ordinary"));
    assert!(!names.contains(&"qa_tester"));
    assert!(!names.contains(&"tester5"));
    let bogus = ctx.get("/api/players?class=bogus", &owner).await;
    assert_eq!(bogus.status, StatusCode::BAD_REQUEST);

    // Detail keeps IDs and returns null names when no authored mappings exist.
    let detail = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body["account_class"], "player");
    assert_eq!(detail.body["account_class_basis"], player_basis);
    assert_eq!(detail.body["map_id"], 100001001001u64);
    assert_eq!(detail.body["map_name"], Value::Null);
    assert_eq!(detail.body["active_task_name"], Value::Null);
    assert_eq!(detail.body["quests"]["main"]["task_id"], 100);

    // Authored name fields in local tables are used when present.
    let fx2 = Fixture::new();
    let mut tasks: Value =
        serde_json::from_slice(&fs::read(fx2.data.join("tasks.json")).unwrap()).unwrap();
    tasks["tasks"]["100"]["name"] = json!("First Steps");
    fs::write(
        fx2.data.join("tasks.json"),
        serde_json::to_vec(&tasks).unwrap(),
    )
    .unwrap();
    fx2.write_json(
        &fx2.data.join("map_teams.json"),
        &json!({"maps": {"100001001001": {"name": "Old Quarter", "map_team_id": 1}}}),
    );
    let ctx2 = fx2.start().await;
    let owner2 = ctx2.owner().await;
    let d2 = ctx2.get("/api/players/alice", &owner2).await;
    assert_eq!(d2.body["map_name"], "Old Quarter");
    assert_eq!(d2.body["active_task_name"], "First Steps");
    assert_eq!(d2.body["map_id"], 100001001001u64);
    assert_eq!(d2.body["quests"]["main"]["task_id"], 100);
    let l2 = ctx2.get("/api/players?limit=500", &owner2).await;
    let a2 = l2.body["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["account"] == "alice")
        .unwrap();
    assert_eq!(a2["map_name"], "Old Quarter");
    assert_eq!(a2["active_task_name"], "First Steps");
    let b2 = l2.body["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["account"] == "bob")
        .unwrap();
    assert_eq!(b2["map_name"], Value::Null);
    assert_eq!(b2["active_task_name"], Value::Null);
}

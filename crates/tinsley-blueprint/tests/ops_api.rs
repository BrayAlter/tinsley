mod common;

use axum::http::StatusCode;
use common::Fixture;
use serde_json::{json, Value};
use std::fs;
use tinsley_blueprint::sha256::sha256_hex;
use tinsley_blueprint::util::now_ms;

#[tokio::test]
async fn overview_sessions_online_and_availability() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    // No sessions file and no gateway.
    let o = ctx.get("/api/overview", &owner).await;
    assert_eq!(o.status, StatusCode::OK, "{}", o.raw);
    assert_eq!(o.body["online_players"], Value::Null);
    assert!(o.body["online_source"]
        .as_str()
        .unwrap()
        .contains("not listening"));
    assert_eq!(o.body["registered_accounts"], 3);
    assert_eq!(o.body["dataset"]["task_count"], 2);
    assert_eq!(o.body["availability"]["online_players"], false);
    assert_eq!(o.body["availability"]["cpu_memory"], false);
    assert_eq!(o.body["cpu_percent"], Value::Null);
    assert_eq!(o.body["memory_mb"], Value::Null);
    assert_eq!(o.body["uptime"]["gateway_seconds"], Value::Null);
    assert!(o.body["uptime"]["blueprint_seconds"].as_f64().unwrap() >= 0.0);
    assert_eq!(o.body["maintenance"]["enabled"], false);
    assert_eq!(o.body["services"].as_array().unwrap().len(), 4);
    assert_eq!(o.body["build"]["branch"].is_string(), true);
    // owner login updated last_login_ms, producing a backup before the write.
    assert!(o.body["last_backup"].is_object());
    assert_eq!(o.body["availability"]["last_backup"], true);
    assert!(o.body["recent_audit"].as_array().unwrap().len() >= 1);

    // Gateway simulated by a local TCP listener + fresh sessions.json.
    let port = ctx.state.cfg.game_gate_port;
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let now = now_ms();
    fs::write(
        ctx.fixture.bp.join("sessions.json"),
        serde_json::to_vec(&json!({
            "schema": 1,
            "gateway_pid": 4242,
            "updated_at_ms": now,
            "sessions": [
                {"conn":1,"account":"alice","role_id":12345,"login_at_ms":now,"map_id":100,"updated_at_ms":now},
                {"conn":2,"account":"bob","role_id":67890,"login_at_ms":now,"map_id":100,"updated_at_ms":now},
                {"conn":3,"account":"stale","role_id":1,"login_at_ms":now-200000,"map_id":100,"updated_at_ms":now-200000}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let o = ctx.get("/api/overview", &owner).await;
    assert_eq!(o.body["online_players"], 2);
    assert_eq!(o.body["availability"]["online_players"], true);
    assert!(o.body["online_source"]
        .as_str()
        .unwrap()
        .contains("sessions.json fresh"));
    assert_eq!(o.body["services"][0]["healthy"], true);
    // Player online flags follow fresh sessions only.
    let alice = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(alice.body["online"], true);

    // Stale sessions file -> null with source note.
    fs::write(
        ctx.fixture.bp.join("sessions.json"),
        serde_json::to_vec(&json!({
            "schema": 1,
            "gateway_pid": 4242,
            "updated_at_ms": now - 100_000,
            "sessions": [{"conn":1,"account":"alice","role_id":12345,"login_at_ms":now-100000,"map_id":100,"updated_at_ms":now-100000}]
        }))
        .unwrap(),
    )
    .unwrap();
    let o = ctx.get("/api/overview", &owner).await;
    assert_eq!(o.body["online_players"], Value::Null);
    assert!(o.body["online_source"].as_str().unwrap().contains("stale"));
    drop(listener);

    // Fresh sessions file but gateway stopped -> null with source note.
    fs::write(
        ctx.fixture.bp.join("sessions.json"),
        serde_json::to_vec(&json!({
            "schema": 1, "gateway_pid": 4242, "updated_at_ms": now,
            "sessions": [{"conn":1,"account":"alice","role_id":12345,"login_at_ms":now,"map_id":100,"updated_at_ms":now}]
        }))
        .unwrap(),
    )
    .unwrap();
    let o = ctx.get("/api/overview", &owner).await;
    assert_eq!(o.body["online_players"], Value::Null);
    assert!(o.body["online_source"]
        .as_str()
        .unwrap()
        .contains("gateway is not listening"));
}

#[tokio::test]
async fn monitor_logs_redaction_status_and_export() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    fs::create_dir_all(ctx.fixture.repo.join("recon")).unwrap();
    fs::write(
        ctx.fixture.repo.join("recon").join("server_ps.log"),
        "2026-12-27T10:00:00Z  INFO starting password=hunter2\n2026-12-27T10:00:01Z ERROR boom Authorization: Bearer abc.def\n2026-12-27T10:00:02Z  WARN token=xyz123 near\n",
    )
    .unwrap();
    fs::write(
        ctx.fixture.data.join("recorder.log"),
        "2026-12-27T10:00:03Z  INFO rec line\n",
    )
    .unwrap();
    fs::create_dir_all(ctx.fixture.data.join("logs")).unwrap();
    fs::write(
        ctx.fixture.data.join("logs").join("mitm-123.log"),
        "2026-12-27T10:00:04Z  INFO gateway line cookie=bp_session=zzz\n",
    )
    .unwrap();

    let r = ctx.get("/api/monitor/logs?service=server", &owner).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert_eq!(r.body["total"], 3);
    assert_eq!(r.body["truncated"], false);
    let entries = r.body["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["service"], "server");
    assert_eq!(entries[0]["severity"], "info");
    assert!(!r.raw.contains("hunter2"));
    assert!(!r.raw.contains("xyz123"));
    assert!(!r.raw.contains("abc.def"));
    assert!(r.raw.contains("[REDACTED]"));

    let errors = ctx
        .get("/api/monitor/logs?service=server&severity=error", &owner)
        .await;
    assert_eq!(errors.body["total"], 1);
    assert_eq!(errors.body["entries"][0]["severity"], "error");

    let q = ctx.get("/api/monitor/logs?service=server&q=boom", &owner).await;
    assert_eq!(q.body["total"], 1);

    let limited = ctx
        .get("/api/monitor/logs?service=server&limit=1", &owner)
        .await;
    assert_eq!(limited.body["truncated"], true);
    assert_eq!(limited.body["entries"].as_array().unwrap().len(), 1);
    assert!(limited.body["entries"][0]["line"]
        .as_str()
        .unwrap()
        .contains("WARN"));

    let gw = ctx.get("/api/monitor/logs?service=gateway", &owner).await;
    assert_eq!(gw.body["total"], 1);
    assert!(!gw.raw.contains("zzz"));
    assert!(gw.raw.contains("[REDACTED]"));

    let rec = ctx.get("/api/monitor/logs?service=recorder", &owner).await;
    assert_eq!(rec.body["total"], 1);

    let bp = ctx.get("/api/monitor/logs?service=blueprint", &owner).await;
    assert_eq!(bp.status, StatusCode::OK);
    assert!(bp.body["total"].as_u64().unwrap() >= 1);

    let bad = ctx.get("/api/monitor/logs?service=bogus", &owner).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    let st = ctx.get("/api/monitor/status", &owner).await;
    assert_eq!(st.status, StatusCode::OK);
    assert_eq!(st.body["services"].as_array().unwrap().len(), 4);
    assert!(st.body["logs"]["server"].as_u64().unwrap() > 0);
    assert!(st.body["logs"]["recorder"].as_u64().unwrap() > 0);
    assert!(st.body["logs"]["gateway"].as_u64().unwrap() > 0);
    assert!(st.body["system"].get("cpu_percent").is_some());
    assert!(st.body["updated_at_ms"].as_i64().unwrap() > 0);

    let exp = ctx.get("/api/monitor/export?limit=10", &owner).await;
    assert_eq!(exp.status, StatusCode::OK);
    assert!(exp.header("content-disposition").unwrap().contains("attachment"));
    assert_eq!(exp.body["kind"], "monitor-export");
    assert!(exp.body["overview"].is_object());
    assert!(exp.body["capabilities"].is_object());
    assert!(!exp.raw.contains("hunter2"));
    assert!(!exp.raw.contains("xyz123"));
}

#[tokio::test]
async fn capabilities_builds_and_foundry() {
    let fx = Fixture::new();
    // Add binaries after fixture creation but before start (repo files).
    fs::create_dir_all(fx.repo.join("target").join("release")).unwrap();
    fs::create_dir_all(fx.repo.join("target").join("verified-pre-blueprint")).unwrap();
    let baseline_bytes = b"verified baseline binary";
    let baseline_sha = sha256_hex(baseline_bytes);
    fs::write(
        fx.repo
            .join("target")
            .join("verified-pre-blueprint")
            .join("tinsley-server-7779935.exe"),
        baseline_bytes,
    )
    .unwrap();
    fs::write(
        fx.repo
            .join("target")
            .join("verified-pre-blueprint")
            .join("SHA256SUMS.txt"),
        format!("{baseline_sha} *tinsley-server-7779935.exe\n"),
    )
    .unwrap();
    fs::write(
        fx.repo.join("target").join("release").join("tinsley-server.exe"),
        b"release binary",
    )
    .unwrap();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let caps = ctx.get("/api/capabilities", &owner).await;
    assert_eq!(caps.status, StatusCode::OK);
    let features = caps.body["features"].as_array().unwrap();
    let status_of = |id: &str| -> String {
        features
            .iter()
            .find(|f| f["id"] == id)
            .map(|f| f["status"].as_str().unwrap().to_string())
            .unwrap_or_default()
    };
    for id in ["account_creation", "password_reset", "kick_player", "ban_player", "unban_player"] {
        assert_eq!(status_of(id), "unavailable", "{id}");
    }
    assert_eq!(status_of("overview"), "implemented");
    assert_eq!(status_of("economy_profiles"), "partial");
    assert_eq!(status_of("quest_inspector"), "partial");
    assert_eq!(status_of("sparrow_post_mail"), "implemented");
    assert!(features.iter().all(|f| !f["label"].as_str().unwrap().is_empty()));

    let builds = ctx.get("/api/builds", &owner).await;
    assert_eq!(builds.status, StatusCode::OK);
    assert_eq!(builds.body["deployment_supported"], false);
    assert!(builds.body["note"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("unavailable"));
    assert_eq!(
        builds.body["verified_baseline_binary_sha256"],
        baseline_sha
    );
    assert_eq!(builds.body["current_binary_sha256"].as_str().unwrap().len(), 64);
    let bins = builds.body["available_binaries"].as_array().unwrap();
    assert!(bins.iter().any(|b| b["path"] == "target/release/tinsley-server.exe"));
    assert!(bins
        .iter()
        .any(|b| b["path"] == "target/verified-pre-blueprint/tinsley-server-7779935.exe"));

    // Foundry endpoints.
    let block = ctx.get("/api/foundry/blockers", &owner).await;
    assert_eq!(block.status, StatusCode::OK);
    assert_eq!(block.body["count"], 2);
    let b0 = &block.body["blockers"][0];
    assert_eq!(b0["severity"], "P0");
    assert_eq!(b0["system"], "Cross-task wait variant");
    assert!(b0["affected"].as_str().unwrap().contains("80712"));
    assert!(b0["note"].as_str().unwrap().contains("type54"));
    assert!(b0["missing_mechanism"].is_string());
    assert!(b0["alpha_impact"].is_string());

    let recs = ctx.get("/api/foundry/recordings", &owner).await;
    assert_eq!(recs.status, StatusCode::OK);
    let rec = &recs.body["recordings"][0];
    assert_eq!(rec["name"], "official/rec1.wav");
    assert_eq!(rec["kind"], "official");
    assert_eq!(rec["size_bytes"], 8);

    let summary = ctx.get("/api/foundry/summary", &owner).await;
    assert_eq!(summary.status, StatusCode::OK);
    assert!(summary.body["commit"].is_string());
    assert!(summary.body["branch"].is_string());
    let datasets = summary.body["datasets"].as_array().unwrap();
    let prog = datasets.iter().find(|d| d["name"] == "progression.json").unwrap();
    assert!(prog["size_bytes"].as_u64().unwrap() > 0);
    assert_eq!(prog["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(summary.body["compat"]["counts"]["tasks"], 2);
    assert_eq!(summary.body["blockers"].as_array().unwrap().len(), 2);
    assert!(summary.body["blockers"][0]["note"].is_string());
    let docs: Vec<&str> = summary.body["docs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap())
        .collect();
    assert!(docs.contains(&"docs/blueprint/API-CONTRACT.md"));
    assert!(summary.body["recordings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["name"] == "official/rec1.wav"));

    // Diagnostic bundle POST with empty body, including redacted logs.
    fs::create_dir_all(ctx.fixture.repo.join("recon")).unwrap();
    fs::write(
        ctx.fixture.repo.join("recon").join("server_ps.log"),
        "2026-12-27T10:00:00Z INFO secret password=topsecret99\n",
    )
    .unwrap();
    let bundle = ctx
        .raw_request(
            "POST",
            "/api/foundry/diagnostic-bundle",
            None,
            Some(&owner.cookie),
            Some(&owner.csrf),
            None,
        )
        .await;
    assert_eq!(bundle.status, StatusCode::OK, "{}", bundle.raw);
    assert_eq!(bundle.body["kind"], "foundry-diagnostic-bundle");
    assert!(bundle.body["overview"].is_object());
    assert!(bundle.body["capabilities"]["features"].is_array());
    assert_eq!(bundle.body["services"].as_array().unwrap().len(), 4);
    assert!(bundle.body["recent_audit"].is_array());
    assert!(bundle.body["logs"]["server"]["entries"].is_array());
    assert!(bundle.body["datasets"].is_array());
    assert_eq!(bundle.body["blockers"].as_array().unwrap().len(), 2);
    assert!(!bundle.raw.contains("topsecret99"));
    assert!(bundle.raw.contains("[REDACTED]"));
}

#[tokio::test]
async fn archive_checkpoints_clone_restore_and_protection() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    // Create checkpoint.
    let created = ctx
        .send(
            "POST",
            "/api/archive/checkpoints",
            json!({"name":"cp1","account":"alice","kind":"manual"}),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    assert_eq!(created.body["files"], 5);
    assert_eq!(created.body["protected"], false);
    let cp_dir = ctx.fixture.data.join("checkpoints").join("cp1");
    assert!(cp_dir.join("manifest.json").is_file());
    assert!(cp_dir.join("SHA256SUMS.txt").is_file());
    let sha_text = fs::read_to_string(cp_dir.join("SHA256SUMS.txt")).unwrap();
    assert!(sha_text.contains("progress_alice.json"));
    assert_eq!(sha_text.lines().count(), 5);

    let dup = ctx
        .send(
            "POST",
            "/api/archive/checkpoints",
            json!({"name":"cp1","account":"alice"}),
            &owner,
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);

    let list = ctx.get("/api/archive/checkpoints", &owner).await;
    assert_eq!(list.status, StatusCode::OK);
    let cps = list.body["checkpoints"].as_array().unwrap();
    let c1 = cps.iter().find(|c| c["name"] == "cp1").unwrap();
    assert_eq!(c1["kind"], "manual");
    assert_eq!(c1["protected"], false);
    assert_eq!(c1["files"], 5);
    assert!(c1["size_bytes"].as_u64().unwrap() > 0);
    assert!(c1["created_ms"].as_i64().unwrap() > 0);
    assert_eq!(c1["task_id"], 100);
    assert_eq!(c1["step_idx"], 0);

    let inspect = ctx.get("/api/archive/checkpoints/cp1", &owner).await;
    assert_eq!(inspect.status, StatusCode::OK);
    assert_eq!(inspect.body["name"], "cp1");
    assert_eq!(inspect.body["protected"], false);
    assert_eq!(inspect.body["manifest"]["account"], "alice");
    assert_eq!(inspect.body["files"].as_array().unwrap().len(), 5);
    assert!(inspect.body["files"][0]["sha256"].is_string());
    assert!(inspect.body["files"][0]["size_bytes"].is_number());

    let verify = ctx
        .send("POST", "/api/archive/checkpoints/cp1/verify", json!({}), &owner)
        .await;
    assert_eq!(verify.status, StatusCode::OK);
    assert_eq!(verify.body["ok"], true);
    assert_eq!(verify.body["mismatches"], json!([]));

    // Clone restrictions.
    let bad_target = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint":"cp1","target_account":"alice","confirm":"CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_target.status, StatusCode::BAD_REQUEST);
    let bad_confirm = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint":"cp1","target_account":"qa_clone","confirm":"NOPE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);

    let clone = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint":"cp1","target_account":"qa_clone","confirm":"CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(clone.status, StatusCode::OK, "{}", clone.raw);
    assert_eq!(clone.body["files_cloned"], 5);
    assert_eq!(clone.body["pre_checkpoint"], Value::Null);
    let cloned_progress: Value = serde_json::from_slice(
        &fs::read(ctx.fixture.data.join("progress_qa_clone.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(cloned_progress["role_id"], 12345);
    assert!(ctx.fixture.data.join("progress_qa_clone_chars.json").is_file());

    // Cloning again over an existing disposable target creates a pre-clone checkpoint.
    let clone2 = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint":"cp1","target_account":"qa_clone","confirm":"CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(clone2.status, StatusCode::OK);
    let pre = clone2.body["pre_checkpoint"].as_str().unwrap().to_string();
    assert!(pre.starts_with("auto_pre_clone_qa_clone_"));

    // Gateway listening blocks clone and restore.
    let port = ctx.state.cfg.game_gate_port;
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let blocked_clone = ctx
        .send(
            "POST",
            "/api/archive/clone",
            json!({"checkpoint":"cp1","target_account":"qa_blocked","confirm":"CLONE"}),
            &owner,
        )
        .await;
    assert_eq!(blocked_clone.status, StatusCode::CONFLICT);
    let blocked_restore = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"cp1","account":"alice","confirm":"RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(blocked_restore.status, StatusCode::CONFLICT);
    drop(listener);

    // Restore over modified alice saves with automatic pre-restore checkpoint.
    let mut progress: Value = serde_json::from_slice(
        &fs::read(ctx.fixture.data.join("progress_alice.json")).unwrap(),
    )
    .unwrap();
    progress["items"] = json!([[9999, 1]]);
    fs::write(
        ctx.fixture.data.join("progress_alice.json"),
        serde_json::to_vec(&progress).unwrap(),
    )
    .unwrap();
    let bad_restore_confirm = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"cp1","account":"alice","confirm":"NOPE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_restore_confirm.status, StatusCode::BAD_REQUEST);
    let restore = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"cp1","account":"alice","confirm":"RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(restore.status, StatusCode::OK, "{}", restore.raw);
    assert_eq!(restore.body["restored_files"], 5);
    let pre_restore = restore.body["pre_restore_checkpoint"].as_str().unwrap().to_string();
    assert!(pre_restore.starts_with("pre_restore_alice_"));
    assert!(ctx
        .fixture
        .data
        .join("checkpoints")
        .join(&pre_restore)
        .join("manifest.json")
        .is_file());
    let restored: Value = serde_json::from_slice(
        &fs::read(ctx.fixture.data.join("progress_alice.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(restored["items"], json!([[5001, 2], [1, 100]]));

    // Restore into a new account renames files.
    let restore_new = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"cp1","account":"charlie","confirm":"RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(restore_new.status, StatusCode::OK);
    assert_eq!(restore_new.body["pre_restore_checkpoint"], Value::Null);
    assert!(ctx.fixture.data.join("progress_charlie.json").is_file());

    // Protected names and accounts are refused for restore.
    let prot_create = ctx
        .send(
            "POST",
            "/api/archive/checkpoints",
            json!({"name":"tester5_snap","account":"alice"}),
            &owner,
        )
        .await;
    assert_eq!(prot_create.status, StatusCode::OK);
    assert_eq!(prot_create.body["protected"], true);
    let list = ctx.get("/api/archive/checkpoints", &owner).await;
    let t5 = list.body["checkpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "tester5_snap")
        .unwrap();
    assert_eq!(t5["protected"], true);
    let prot_restore = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"tester5_snap","account":"alice","confirm":"RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(prot_restore.status, StatusCode::FORBIDDEN);
    let t5_account = ctx
        .send(
            "POST",
            "/api/archive/restore",
            json!({"checkpoint":"cp1","account":"tester5","confirm":"RESTORE"}),
            &owner,
        )
        .await;
    assert_eq!(t5_account.status, StatusCode::FORBIDDEN);
    assert!(!ctx.fixture.data.join("progress_tester5.json").exists());

    // Verify detects tampering.
    let tamper_path = cp_dir.join("files").join("progress_alice.json");
    fs::write(&tamper_path, b"{\"tampered\":true}").unwrap();
    let verify = ctx
        .send("POST", "/api/archive/checkpoints/cp1/verify", json!({}), &owner)
        .await;
    assert_eq!(verify.body["ok"], false);
    let mism = verify.body["mismatches"].as_array().unwrap();
    assert_eq!(mism[0]["name"], "progress_alice.json");
    assert_eq!(mism[0]["reason"], "sha256_mismatch");

    // Checkpoint audit trail.
    let audit = ctx.get("/api/audit?action=archive.", &owner).await;
    let actions: Vec<&str> = audit.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert!(actions.contains(&"archive.restore"));
    assert!(actions.contains(&"archive.clone"));
}

#[tokio::test]
async fn services_status_and_gating_never_spawns() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let st = ctx.get("/api/services", &owner).await;
    assert_eq!(st.status, StatusCode::OK);
    let services = st.body["services"].as_array().unwrap();
    assert_eq!(services.len(), 4);
    let ids: Vec<&str> = services.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        vec!["game_gateway", "game_directory", "recorder_gateway", "recorder_http"]
    );
    assert!(services.iter().all(|s| s["healthy"] == false));
    assert!(services.iter().all(|s| s["pid"].is_null()));

    // Without Developer Mode service actions are forbidden.
    let no_dev = ctx
        .send("POST", "/api/services/game_gateway/stop", json!({"confirm":"STOP"}), &owner)
        .await;
    assert_eq!(no_dev.status, StatusCode::FORBIDDEN);

    let dev = ctx.enable_dev(&owner).await;
    let wrong_confirm = ctx
        .send("POST", "/api/services/game_gateway/stop", json!({"confirm":"START"}), &dev)
        .await;
    assert_eq!(wrong_confirm.status, StatusCode::BAD_REQUEST);
    let unknown = ctx
        .send("POST", "/api/services/not_a_service/stop", json!({"confirm":"STOP"}), &dev)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    // Stopping an unused port is a no-op and never kills anything.
    let stop = ctx
        .send("POST", "/api/services/game_gateway/stop", json!({"confirm":"STOP"}), &dev)
        .await;
    assert_eq!(stop.status, StatusCode::OK, "{}", stop.raw);
    assert_eq!(stop.body["ok"], true);
    assert!(stop.body["detail"].as_str().unwrap().contains("already stopped"));

    // Starting with a missing configured binary fails cleanly without spawning.
    let start = ctx
        .send("POST", "/api/services/game_gateway/start", json!({"confirm":"START"}), &dev)
        .await;
    assert_eq!(start.status, StatusCode::BAD_REQUEST);
    assert!(start.body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("binary not found"));

    let audit = ctx.get("/api/audit?action=services.", &owner).await;
    assert!(audit.body["entries"].as_array().unwrap().len() >= 2);
}

#[tokio::test]
async fn static_frontend_serving_placeholder_assets_and_spa_fallback() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    // No dist -> clear placeholder.
    let placeholder = ctx
        .raw_request("GET", "/", None, None, None, None)
        .await;
    assert_eq!(placeholder.status, StatusCode::OK);
    assert!(placeholder.header("content-type").unwrap().contains("text/html"));
    assert!(placeholder.raw.contains("Blueprint frontend not built"));
    assert!(placeholder.header("content-security-policy").is_some());
    assert_eq!(placeholder.header("referrer-policy").as_deref(), Some("no-referrer"));

    // Build a fake dist.
    let dist = ctx.fixture.web.join("dist");
    fs::create_dir_all(dist.join("assets")).unwrap();
    fs::write(
        dist.join("index.html"),
        "<!doctype html><html><body><div id=\"root\">spa-root</div></body></html>",
    )
    .unwrap();
    fs::write(dist.join("assets").join("app.js"), "console.log('bp');").unwrap();
    fs::write(dist.join("style.css"), "body{color:red}").unwrap();

    let index = ctx.raw_request("GET", "/", None, None, None, None).await;
    assert_eq!(index.status, StatusCode::OK);
    assert!(index.raw.contains("spa-root"));
    assert!(index.header("content-type").unwrap().contains("text/html"));
    assert_eq!(index.header("x-content-type-options").as_deref(), Some("nosniff"));

    let js = ctx
        .raw_request("GET", "/assets/app.js", None, None, None, None)
        .await;
    assert_eq!(js.status, StatusCode::OK);
    assert!(js.header("content-type").unwrap().contains("javascript"));
    assert!(js.raw.contains("console.log('bp')"));

    let css = ctx
        .raw_request("GET", "/style.css", None, None, None, None)
        .await;
    assert_eq!(css.status, StatusCode::OK);
    assert!(css.header("content-type").unwrap().contains("text/css"));

    let spa = ctx
        .raw_request("GET", "/players/alice", None, None, None, None)
        .await;
    assert_eq!(spa.status, StatusCode::OK);
    assert!(spa.raw.contains("spa-root"));

    let missing_asset = ctx
        .raw_request("GET", "/assets/nope.js", None, None, None, None)
        .await;
    assert_eq!(missing_asset.status, StatusCode::NOT_FOUND);

    let traversal = ctx
        .raw_request("GET", "/..%2F..%2Fsecret.txt", None, None, None, None)
        .await;
    // Traversal resolves to SPA fallback (index), never a file outside dist.
    assert!(traversal.raw.contains("spa-root") || traversal.status == StatusCode::NOT_FOUND);

    let unknown_api = ctx.get("/api/does-not-exist", &owner).await;
    assert_eq!(unknown_api.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown_api.error_code().as_deref(), Some("NOT_FOUND"));
    assert!(unknown_api.header("content-security-policy").is_some());
}

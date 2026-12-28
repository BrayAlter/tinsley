mod common;

use axum::http::StatusCode;
use common::{Fixture, Resp, Session, TestCtx};
use serde_json::{json, Value};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc as StdArc, Barrier};
use std::time::{Duration, SystemTime};
use tinsley_blueprint::api_archive::{
    acquire_checkpoint_lock, checkpoint_lock_hostname, verify_checkpoint_dir,
    CHECKPOINT_LOCK_DIR_NAME,
};
use tinsley_blueprint::sha256::sha256_hex;

async fn create_cp(ctx: &TestCtx, sess: &Session, name: &str, account: &str) -> Resp {
    ctx.send(
        "POST",
        "/api/archive/checkpoints",
        json!({"name": name, "account": account, "kind": "manual"}),
        sess,
    )
    .await
}

async fn restore_cp(ctx: &TestCtx, sess: &Session, checkpoint: &str, account: &str) -> Resp {
    ctx.send(
        "POST",
        "/api/archive/restore",
        json!({"checkpoint": checkpoint, "account": account, "confirm": "RESTORE"}),
        sess,
    )
    .await
}

async fn clone_cp(ctx: &TestCtx, sess: &Session, checkpoint: &str, target: &str) -> Resp {
    ctx.send(
        "POST",
        "/api/archive/clone",
        json!({"checkpoint": checkpoint, "target_account": target, "confirm": "CLONE"}),
        sess,
    )
    .await
}

fn cp_dir(ctx: &TestCtx, name: &str) -> PathBuf {
    ctx.fixture.data.join("checkpoints").join(name)
}

fn checkpoint_names(ctx: &TestCtx) -> Vec<String> {
    let base = ctx.fixture.data.join("checkpoints");
    let mut names: Vec<String> = fs::read_dir(&base)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn read_manifest(dir: &Path) -> Value {
    serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap()
}

fn write_manifest(dir: &Path, v: &Value) {
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(v).unwrap(),
    )
    .unwrap();
}

fn manifest_file_names(dir: &Path) -> Vec<String> {
    read_manifest(dir)["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_string())
        .collect()
}

fn write_sums_from_manifest(dir: &Path) {
    let manifest = read_manifest(dir);
    let mut sums = String::new();
    for f in manifest["files"].as_array().unwrap() {
        sums.push_str(&format!(
            "{} *{}\n",
            f["sha256"].as_str().unwrap(),
            f["name"].as_str().unwrap()
        ));
    }
    fs::write(dir.join("SHA256SUMS.txt"), sums).unwrap();
}

fn update_manifest_file(dir: &Path, fname: &str, bytes: &[u8]) {
    let mut manifest = read_manifest(dir);
    let sha = sha256_hex(bytes);
    for f in manifest["files"].as_array_mut().unwrap() {
        if f["name"] == fname {
            f["size"] = json!(bytes.len());
            f["sha256"] = json!(sha);
        }
    }
    write_manifest(dir, &manifest);
    write_sums_from_manifest(dir);
}

#[tokio::test]
async fn protected_tester1_to_tester4_names_restore_clone_and_create() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let normal = create_cp(&ctx, &owner, "cp_normal", "alice").await;
    assert_eq!(normal.status, StatusCode::OK, "{}", normal.raw);

    let protected_names = ["tester1", "tester2_snap", "qa_tester3", "x-tester4"];
    for name in protected_names {
        let created = create_cp(&ctx, &owner, name, "alice").await;
        assert_eq!(created.status, StatusCode::OK, "{}: {}", name, created.raw);
        assert_eq!(created.body["protected"], true, "{name}");
        let dir = cp_dir(&ctx, name);
        let manifest = read_manifest(&dir);
        assert_eq!(manifest["protected"], true, "{name}");
        let inspect = ctx
            .get(&format!("/api/archive/checkpoints/{name}"), &owner)
            .await;
        assert_eq!(inspect.body["protected"], true, "{name}");
        let list = ctx.get("/api/archive/checkpoints", &owner).await;
        let item = list.body["checkpoints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap();
        assert_eq!(item["protected"], true, "{name}");

        let restore = restore_cp(&ctx, &owner, name, "alice").await;
        assert_eq!(restore.status, StatusCode::FORBIDDEN, "{name}: {}", restore.raw);
        let msg = restore.body["error"]["message"].as_str().unwrap();
        assert!(msg.contains("tester1..tester4"), "{msg}");
    }

    for i in 1..=4 {
        let account = format!("tester{i}");
        let r = restore_cp(&ctx, &owner, "cp_normal", &account).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{account}: {}", r.raw);
        assert!(!ctx.fixture.data.join(format!("progress_{account}.json")).exists());

        let target = format!("qa_tester{i}");
        let c = clone_cp(&ctx, &owner, "cp_normal", &target).await;
        assert_eq!(c.status, StatusCode::FORBIDDEN, "{target}: {}", c.raw);
        assert!(!ctx
            .fixture
            .data
            .join(format!("progress_{target}.json"))
            .exists());
    }

    // tester10 must not be falsely matched by the tester1..tester4 token rule.
    let t10 = create_cp(&ctx, &owner, "tester10_snap", "alice").await;
    assert_eq!(t10.status, StatusCode::OK, "{}", t10.raw);
    assert_eq!(t10.body["protected"], false);
    let t10_manifest = read_manifest(&cp_dir(&ctx, "tester10_snap"));
    assert_eq!(t10_manifest["protected"], false);
    let t10_restore = restore_cp(&ctx, &owner, "tester10_snap", "tester10").await;
    assert_eq!(t10_restore.status, StatusCode::OK, "{}", t10_restore.raw);
}

#[tokio::test]
async fn manifest_protected_true_blocks_restore_and_false_cannot_clear_name() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let created = create_cp(&ctx, &owner, "cp_manifest_true", "alice").await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let dir = cp_dir(&ctx, "cp_manifest_true");
    let mut manifest = read_manifest(&dir);
    manifest["protected"] = json!(true);
    write_manifest(&dir, &manifest);
    let restore = restore_cp(&ctx, &owner, "cp_manifest_true", "alice").await;
    assert_eq!(restore.status, StatusCode::FORBIDDEN, "{}", restore.raw);
    assert!(restore.body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("tester1..tester4"));

    // A protected name stays protected even if the manifest claims false.
    let created = create_cp(&ctx, &owner, "tester1_clear", "alice").await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let dir = cp_dir(&ctx, "tester1_clear");
    let mut manifest = read_manifest(&dir);
    manifest["protected"] = json!(false);
    write_manifest(&dir, &manifest);
    let inspect = ctx.get("/api/archive/checkpoints/tester1_clear", &owner).await;
    assert_eq!(inspect.body["protected"], true);
    let restore = restore_cp(&ctx, &owner, "tester1_clear", "alice").await;
    assert_eq!(restore.status, StatusCode::FORBIDDEN, "{}", restore.raw);
}

#[tokio::test]
async fn selector_collisions_temp_pre_exclusion_and_bak_inclusion() {
    let fx = Fixture::new();
    // Bob must not capture QA bob files.
    fx.write_json(&fx.data.join("progress_qa_bob.json"), &json!({"role_id": 1}));
    fx.write_json(&fx.data.join("prog_qa_bob.json"), &json!({"wallet": {}}));
    // Ann must not capture progress_ann_extra.json.
    fx.write_json(&fx.data.join("progress_ann.json"), &json!({"role_id": 2}));
    fx.write_json(&fx.data.join("prog_ann.json"), &json!({"wallet": {}}));
    fx.write_json(
        &fx.data.join("progress_ann_extra.json"),
        &json!({"role_id": 99}),
    );
    // Temp/hidden/pre files must be excluded; .json.bak must be included.
    fx.write_json(&fx.data.join("prog_tempy.json"), &json!({"v": 1}));
    fx.write_json(&fx.data.join("progress_tempy.json"), &json!({"v": 2}));
    fx.write_json(&fx.data.join("progress_tempy.json.bak"), &json!({"v": 1}));
    fx.write_json(&fx.data.join("progress_tempy.json.tmp"), &json!({"tmp": true}));
    fx.write_json(
        &fx.data.join("progress_tempy.json.pre_20261228"),
        &json!({"pre": true}),
    );
    fx.write_json(&fx.data.join("progress_tempy.json.bak_123"), &json!({"bak": true}));
    fx.write_json(&fx.data.join(".progress_tempy.json"), &json!({"hidden": true}));
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let bob = create_cp(&ctx, &owner, "cp_bob", "bob").await;
    assert_eq!(bob.status, StatusCode::OK, "{}", bob.raw);
    let bob_files = manifest_file_names(&cp_dir(&ctx, "cp_bob"));
    assert!(bob_files.contains(&"progress_bob.json".to_string()));
    assert!(bob_files.contains(&"prog_bob.json".to_string()));
    assert!(bob_files.contains(&"mail_bob.json".to_string()));
    assert!(!bob_files.contains(&"progress_qa_bob.json".to_string()));
    assert!(!bob_files.contains(&"prog_qa_bob.json".to_string()));

    let ann = create_cp(&ctx, &owner, "cp_ann", "ann").await;
    assert_eq!(ann.status, StatusCode::OK, "{}", ann.raw);
    let ann_files = manifest_file_names(&cp_dir(&ctx, "cp_ann"));
    assert!(ann_files.contains(&"progress_ann.json".to_string()));
    assert!(ann_files.contains(&"prog_ann.json".to_string()));
    assert!(!ann_files.contains(&"progress_ann_extra.json".to_string()));

    let tempy = create_cp(&ctx, &owner, "cp_tempy", "tempy").await;
    assert_eq!(tempy.status, StatusCode::OK, "{}", tempy.raw);
    let tempy_files = manifest_file_names(&cp_dir(&ctx, "cp_tempy"));
    assert_eq!(
        tempy_files,
        vec![
            "prog_tempy.json".to_string(),
            "progress_tempy.json".to_string(),
            "progress_tempy.json.bak".to_string()
        ]
    );
}

#[tokio::test]
async fn pending_txn_journal_refuses_create_clone_restore_before_artifacts() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let journal_alice = ctx.fixture.data.join("txn_alice_finalize.json");
    fs::write(&journal_alice, br#"{"pending":true}"#).unwrap();

    let create = create_cp(&ctx, &owner, "cp_txn", "alice").await;
    assert_eq!(create.status, StatusCode::CONFLICT, "{}", create.raw);
    assert!(!cp_dir(&ctx, "cp_txn").exists());
    fs::remove_file(&journal_alice).unwrap();

    let cp1 = create_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(cp1.status, StatusCode::OK, "{}", cp1.raw);

    // Source account pending journal blocks clone before any target/pre-checkpoint write.
    fs::write(&journal_alice, br#"{"pending":true}"#).unwrap();
    let before = checkpoint_names(&ctx);
    let clone_src = clone_cp(&ctx, &owner, "cp1", "qa_clone").await;
    assert_eq!(clone_src.status, StatusCode::CONFLICT, "{}", clone_src.raw);
    assert!(!ctx.fixture.data.join("progress_qa_clone.json").exists());
    assert_eq!(checkpoint_names(&ctx), before);
    fs::remove_file(&journal_alice).unwrap();

    // Target account pending journal blocks clone.
    let journal_target = ctx.fixture.data.join("txn_qa_clone_finalize.json");
    fs::write(&journal_target, br#"{"pending":true}"#).unwrap();
    let clone_target = clone_cp(&ctx, &owner, "cp1", "qa_clone").await;
    assert_eq!(clone_target.status, StatusCode::CONFLICT, "{}", clone_target.raw);
    assert!(!ctx.fixture.data.join("progress_qa_clone.json").exists());
    assert_eq!(checkpoint_names(&ctx), before);
    fs::remove_file(&journal_target).unwrap();

    // Restore target account pending journal blocks restore before pre-restore checkpoint.
    fs::write(&journal_alice, br#"{"pending":true}"#).unwrap();
    let restore = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(restore.status, StatusCode::CONFLICT, "{}", restore.raw);
    assert_eq!(checkpoint_names(&ctx), before);
    fs::remove_file(&journal_alice).unwrap();

    let journal_charlie = ctx.fixture.data.join("txn_charlie_finalize.json");
    fs::write(&journal_charlie, br#"{"pending":true}"#).unwrap();
    let restore_new = restore_cp(&ctx, &owner, "cp1", "charlie").await;
    assert_eq!(restore_new.status, StatusCode::CONFLICT, "{}", restore_new.raw);
    assert!(!ctx.fixture.data.join("progress_charlie.json").exists());
    assert_eq!(checkpoint_names(&ctx), before);
}

#[tokio::test]
async fn invalid_json_create_refuses_without_checkpoint_artifacts() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    fs::write(ctx.fixture.data.join("progress_alice.json"), b"{not valid json").unwrap();
    let r = create_cp(&ctx, &owner, "cp_badjson", "alice").await;
    assert!(!r.status.is_success(), "{}", r.raw);
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
    assert!(!cp_dir(&ctx, "cp_badjson").exists());
    assert!(!ctx.fixture.data.join("checkpoints").join("cp_badjson").exists());

    // Invalid .json.bak is also refused before any artifact is created.
    let fx = Fixture::new();
    fx.write_json(&fx.data.join("progress_alice.json"), &json!({"ok": true}));
    fs::write(fx.data.join("progress_alice.json.bak"), b"not json").unwrap();
    let ctx2 = fx.start().await;
    let owner2 = ctx2.owner().await;
    let r2 = create_cp(&ctx2, &owner2, "cp_badbak", "alice").await;
    assert_eq!(r2.status, StatusCode::CONFLICT, "{}", r2.raw);
    assert!(!cp_dir(&ctx2, "cp_badbak").exists());
}

#[tokio::test]
async fn restore_refuses_tampered_missing_unlisted_and_bad_sums_snapshots() {
    // Tampered file.
    {
        let ctx = Fixture::new().start().await;
        let owner = ctx.owner().await;
        assert_eq!(create_cp(&ctx, &owner, "cp1", "alice").await.status, StatusCode::OK);
        let target = ctx.fixture.data.join("progress_alice.json");
        let mut progress: Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
        progress["items"] = json!([[7777, 1]]);
        fs::write(&target, serde_json::to_vec(&progress).unwrap()).unwrap();
        let before = fs::read(&target).unwrap();

        let cp1 = cp_dir(&ctx, "cp1");
        fs::write(
            cp1.join("files").join("progress_alice.json"),
            br#"{"tampered":true}"#,
        )
        .unwrap();
        let before_names = checkpoint_names(&ctx);
        let r = restore_cp(&ctx, &owner, "cp1", "alice").await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(checkpoint_names(&ctx), before_names);
        let verify = ctx
            .send("POST", "/api/archive/checkpoints/cp1/verify", json!({}), &owner)
            .await;
        assert_eq!(verify.body["ok"], false);
        assert!(verify.body["mismatches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["reason"] == "sha256_mismatch"));
    }

    // Missing listed file.
    {
        let ctx = Fixture::new().start().await;
        let owner = ctx.owner().await;
        assert_eq!(create_cp(&ctx, &owner, "cp1", "alice").await.status, StatusCode::OK);
        let target = ctx.fixture.data.join("progress_alice.json");
        let before = fs::read(&target).unwrap();
        fs::remove_file(cp_dir(&ctx, "cp1").join("files").join("progress_alice.json")).unwrap();
        let before_names = checkpoint_names(&ctx);
        let r = restore_cp(&ctx, &owner, "cp1", "alice").await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(checkpoint_names(&ctx), before_names);
        let verify = ctx
            .send("POST", "/api/archive/checkpoints/cp1/verify", json!({}), &owner)
            .await;
        assert_eq!(verify.body["ok"], false);
        assert!(verify.body["mismatches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["reason"] == "missing"));
    }

    // Unlisted file in files/.
    {
        let ctx = Fixture::new().start().await;
        let owner = ctx.owner().await;
        assert_eq!(create_cp(&ctx, &owner, "cp1", "alice").await.status, StatusCode::OK);
        let target = ctx.fixture.data.join("progress_alice.json");
        let before = fs::read(&target).unwrap();
        fs::write(
            cp_dir(&ctx, "cp1").join("files").join("extra_alice.json"),
            br#"{"extra":true}"#,
        )
        .unwrap();
        let before_names = checkpoint_names(&ctx);
        let r = restore_cp(&ctx, &owner, "cp1", "alice").await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(checkpoint_names(&ctx), before_names);
        let verify = ctx
            .send("POST", "/api/archive/checkpoints/cp1/verify", json!({}), &owner)
            .await;
        assert_eq!(verify.body["ok"], false);
        assert!(verify.body["mismatches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["reason"] == "unlisted"));
    }

    // Bad SHA256SUMS.txt.
    {
        let ctx = Fixture::new().start().await;
        let owner = ctx.owner().await;
        assert_eq!(create_cp(&ctx, &owner, "cp1", "alice").await.status, StatusCode::OK);
        let target = ctx.fixture.data.join("progress_alice.json");
        let before = fs::read(&target).unwrap();
        let sums_path = cp_dir(&ctx, "cp1").join("SHA256SUMS.txt");
        let text = fs::read_to_string(&sums_path).unwrap();
        let bad = format!("{} *progress_alice.json\n", "0".repeat(64));
        let replaced: String = text
            .lines()
            .map(|line| {
                if line.contains("progress_alice.json") {
                    bad.trim_end().to_string()
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(&sums_path, replaced).unwrap();
        let before_names = checkpoint_names(&ctx);
        let r = restore_cp(&ctx, &owner, "cp1", "alice").await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(checkpoint_names(&ctx), before_names);
        let verify = ctx
            .send("POST", "/api/archive/checkpoints/cp1/verify", json!({}), &owner)
            .await;
        assert_eq!(verify.body["ok"], false);
        assert!(verify.body["mismatches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["reason"].as_str().unwrap().starts_with("sha256sums_")));
    }
}

#[tokio::test]
async fn verify_rejects_invalid_json_duplicate_location_and_invalid_manifest() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    assert_eq!(create_cp(&ctx, &owner, "cp_invalid_json", "alice").await.status, StatusCode::OK);
    let dir = cp_dir(&ctx, "cp_invalid_json");
    let fname = "progress_alice.json";
    let invalid = b"{not valid json";
    fs::write(dir.join("files").join(fname), invalid).unwrap();
    update_manifest_file(&dir, fname, invalid);
    let verify = ctx
        .send(
            "POST",
            "/api/archive/checkpoints/cp_invalid_json/verify",
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(verify.body["ok"], false, "{}", verify.raw);
    assert!(verify.body["mismatches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["reason"] == "invalid_json"));

    assert_eq!(create_cp(&ctx, &owner, "cp_dup_loc", "alice").await.status, StatusCode::OK);
    let dir2 = cp_dir(&ctx, "cp_dup_loc");
    let bytes = fs::read(dir2.join("files").join("progress_alice.json")).unwrap();
    fs::write(dir2.join("progress_alice.json"), bytes).unwrap();
    let verify2 = ctx
        .send(
            "POST",
            "/api/archive/checkpoints/cp_dup_loc/verify",
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(verify2.body["ok"], false, "{}", verify2.raw);
    assert!(verify2.body["mismatches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["reason"] == "duplicate_location"));

    let bad_dir = ctx.fixture.data.join("checkpoints").join("bad_manifest");
    fs::create_dir_all(bad_dir.join("files")).unwrap();
    fs::write(bad_dir.join("manifest.json"), b"{invalid").unwrap();
    let verify_bad = ctx
        .send(
            "POST",
            "/api/archive/checkpoints/bad_manifest/verify",
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(verify_bad.body["ok"], false, "{}", verify_bad.raw);
    assert!(verify_bad.body["mismatches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["reason"] == "manifest invalid"));
}

#[tokio::test]
async fn restore_renames_to_target_and_rejects_invalid_or_foreign_source_account() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    // Add a .bak to exercise rename plus backup capture.
    fs::write(
        ctx.fixture.data.join("progress_alice.json.bak"),
        serde_json::to_vec(&json!({"old": true})).unwrap(),
    )
    .unwrap();
    let created = create_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    assert!(manifest_file_names(&cp_dir(&ctx, "cp1"))
        .contains(&"progress_alice.json.bak".to_string()));

    let r = restore_cp(&ctx, &owner, "cp1", "charlie").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    for name in [
        "progress_charlie.json",
        "prog_charlie.json",
        "progress_charlie_chars.json",
        "progress_charlie_team.json",
        "mail_charlie.json",
        "progress_charlie.json.bak",
    ] {
        assert!(ctx.fixture.data.join(name).is_file(), "{name}");
    }
    let charlie: Value = serde_json::from_slice(
        &fs::read(ctx.fixture.data.join("progress_charlie.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(charlie["role_id"], 12345);
    let bak: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("progress_charlie.json.bak")).unwrap())
            .unwrap();
    assert_eq!(bak["old"], true);
    assert!(ctx.fixture.data.join("progress_alice.json").is_file());

    // Empty manifest source account is refused before any target write.
    let dir = cp_dir(&ctx, "cp1");
    let mut manifest = read_manifest(&dir);
    manifest["account"] = json!("");
    write_manifest(&dir, &manifest);
    let alice_target = ctx.fixture.data.join("progress_alice.json");
    let before = fs::read(&alice_target).unwrap();
    let before_names = checkpoint_names(&ctx);
    let empty = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST, "{}", empty.raw);
    assert_eq!(fs::read(&alice_target).unwrap(), before);
    assert_eq!(checkpoint_names(&ctx), before_names);

    // Foreign manifest source account does not own alice files -> refused.
    manifest["account"] = json!("ghost");
    write_manifest(&dir, &manifest);
    let foreign = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(foreign.status, StatusCode::CONFLICT, "{}", foreign.raw);
    assert_eq!(fs::read(&alice_target).unwrap(), before);
    assert_eq!(checkpoint_names(&ctx), before_names);
}

#[tokio::test]
async fn restore_and_clone_reject_snapshot_file_not_matching_source_account() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let dir = ctx.fixture.data.join("checkpoints").join("cp_foreign_file");
    fs::create_dir_all(dir.join("files")).unwrap();
    let bytes = serde_json::to_vec(&json!({"role_id": 9})).unwrap();
    let fname = "progress_mallory.json";
    fs::write(dir.join("files").join(fname), &bytes).unwrap();
    let sha = sha256_hex(&bytes);
    let manifest = json!({
        "snapshot_version": 1,
        "name": "cp_foreign_file",
        "account": "alice",
        "kind": "manual",
        "protected": false,
        "files": [{"name": fname, "size": bytes.len(), "sha256": sha}],
        "state_summary": {},
    });
    write_manifest(&dir, &manifest);
    fs::write(
        dir.join("SHA256SUMS.txt"),
        format!("{sha} *{fname}\n"),
    )
    .unwrap();
    assert_eq!(verify_checkpoint_dir(&dir)["ok"], true);

    let alice_target = ctx.fixture.data.join("progress_alice.json");
    let before = fs::read(&alice_target).unwrap();
    let before_names = checkpoint_names(&ctx);
    let restore = restore_cp(&ctx, &owner, "cp_foreign_file", "alice").await;
    assert_eq!(restore.status, StatusCode::CONFLICT, "{}", restore.raw);
    assert_eq!(fs::read(&alice_target).unwrap(), before);
    assert_eq!(checkpoint_names(&ctx), before_names);

    let clone = clone_cp(&ctx, &owner, "cp_foreign_file", "qa_foreign").await;
    assert!(!clone.status.is_success(), "{}", clone.raw);
    assert!(!ctx.fixture.data.join("progress_qa_foreign.json").exists());
    assert!(!ctx.fixture.data.join("progress_mallory.json").exists());
}

#[tokio::test]
async fn restore_rollback_on_write_failure_preserves_prior_target_bytes() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    assert_eq!(create_cp(&ctx, &owner, "cp1", "alice").await.status, StatusCode::OK);

    let prior = [
        ("mail_alice.json", json!({"claimed": [77], "deleted": [], "delivered": []})),
        ("prog_alice.json", json!({"wallet": {"1": 777}, "team_level": 99})),
        ("progress_alice.json", json!({"role_id": 424242, "items": [[7777, 1]]})),
        ("progress_alice_chars.json", json!([7777])),
    ];
    let mut prior_bytes: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for (name, value) in prior {
        let p = ctx.fixture.data.join(name);
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(&p, &bytes).unwrap();
        prior_bytes.push((p, bytes));
    }
    // Make one later destination a directory so its write fails. Sorted order:
    // mail, prog, progress, progress_chars, progress_team.
    let dir_target = ctx.fixture.data.join("progress_alice_team.json");
    fs::remove_file(&dir_target).unwrap();
    fs::create_dir_all(&dir_target).unwrap();

    let before_names = checkpoint_names(&ctx);
    let r = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    assert!(r.body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("rolled back"));

    for (path, expected) in &prior_bytes {
        assert_eq!(
            fs::read(path).unwrap(),
            *expected,
            "prior target bytes must be preserved for {}",
            path.display()
        );
    }
    assert!(dir_target.is_dir());
    let after_names = checkpoint_names(&ctx);
    assert_eq!(after_names.len(), before_names.len() + 1);
    let pre = after_names
        .iter()
        .find(|n| n.starts_with("pre_restore_alice_"))
        .unwrap();
    let pre_dir = cp_dir(&ctx, pre);
    assert!(pre_dir.join("manifest.json").is_file());
    let pre_files = manifest_file_names(&pre_dir);
    assert!(pre_files.contains(&"progress_alice.json".to_string()));
    let pre_progress = fs::read(pre_dir.join("files").join("progress_alice.json")).unwrap();
    assert_eq!(
        pre_progress,
        prior_bytes
            .iter()
            .find(|(p, _)| p.ends_with("progress_alice.json"))
            .unwrap()
            .1
    );
}

#[tokio::test]
async fn restore_rollback_removes_newly_created_target_files_on_write_failure() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    assert_eq!(create_cp(&ctx, &owner, "cp1", "alice").await.status, StatusCode::OK);

    let blocker = ctx.fixture.data.join("progress_charlie_chars.json");
    fs::create_dir_all(&blocker).unwrap();
    let r = restore_cp(&ctx, &owner, "cp1", "charlie").await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.raw);
    for name in [
        "mail_charlie.json",
        "prog_charlie.json",
        "progress_charlie.json",
        "progress_charlie_team.json",
    ] {
        assert!(
            !ctx.fixture.data.join(name).exists(),
            "{name} must be removed on rollback"
        );
    }
    assert!(blocker.is_dir());
}

#[tokio::test]
async fn existing_repo_fixture_checkpoint_still_verifies_ok() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("data")
        .join("checkpoints")
        .join("archive_tester1_t11002_s11002006");
    if dir.is_dir() {
        let result = verify_checkpoint_dir(&dir);
        assert_eq!(result["ok"], true, "{}", result);
        assert_eq!(result["mismatches"], json!([]));
    }
}

fn lock_dir(ctx: &TestCtx) -> PathBuf {
    ctx.fixture
        .data
        .join("checkpoints")
        .join(CHECKPOINT_LOCK_DIR_NAME)
}

#[tokio::test]
async fn create_refuses_when_game_or_recorder_gateway_listening_without_artifacts() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let checkpoints_root = ctx.fixture.data.join("checkpoints");

    // Open game gateway port: create is refused before any checkpoint artifact.
    let game_port = ctx.state.cfg.game_gate_port;
    let listener = TcpListener::bind(("127.0.0.1", game_port)).expect("bind game gate port");
    let r = create_cp(&ctx, &owner, "cp_gate_open", "alice").await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
    assert!(
        r.body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("game gateway must not be listening"),
        "{}",
        r.raw
    );
    assert!(!cp_dir(&ctx, "cp_gate_open").exists());
    assert!(
        !checkpoints_root.exists(),
        "port refusal must not create the checkpoints directory"
    );
    drop(listener);

    // Open recorder gateway port also blocks create without artifacts.
    let rec_port = ctx.state.cfg.recorder_gate_port;
    let listener = TcpListener::bind(("127.0.0.1", rec_port)).expect("bind recorder gate port");
    let r = create_cp(&ctx, &owner, "cp_rec_open", "alice").await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.raw);
    assert!(
        r.body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("game gateway must not be listening"),
        "{}",
        r.raw
    );
    assert!(!cp_dir(&ctx, "cp_rec_open").exists());
    assert!(!checkpoints_root.exists());
    drop(listener);

    // Closed ports allow creation and leave no lock behind.
    let ok = create_cp(&ctx, &owner, "cp_gate_closed", "alice").await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.raw);
    assert!(!lock_dir(&ctx).exists(), "lock released after create");

    // Pending journal refusal precedes the port probe (no artifact either way).
    fs::write(
        ctx.fixture.data.join("txn_alice_finalize.json"),
        br#"{"pending":true}"#,
    )
    .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", game_port)).expect("rebind game gate port");
    let pending = create_cp(&ctx, &owner, "cp_pending_and_open", "alice").await;
    assert_eq!(pending.status, StatusCode::CONFLICT, "{}", pending.raw);
    assert!(
        pending.body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("pending transaction journal"),
        "{}",
        pending.raw
    );
    assert!(!cp_dir(&ctx, "cp_pending_and_open").exists());
    drop(listener);
}

#[tokio::test]
async fn clone_and_restore_refuse_when_gateway_listening_without_artifacts() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    assert_eq!(
        create_cp(&ctx, &owner, "cp1", "alice").await.status,
        StatusCode::OK
    );
    // qa_tester already has save files, so a clone would normally create a
    // pre-clone checkpoint; the gateway gate must refuse before that.
    assert!(ctx.fixture.data.join("progress_qa_tester.json").is_file());
    let before_names = checkpoint_names(&ctx);
    let alice_target = ctx.fixture.data.join("progress_alice.json");
    let before_alice = fs::read(&alice_target).unwrap();

    let game_port = ctx.state.cfg.game_gate_port;
    let listener = TcpListener::bind(("127.0.0.1", game_port)).expect("bind game gate port");

    let clone = clone_cp(&ctx, &owner, "cp1", "qa_tester").await;
    assert_eq!(clone.status, StatusCode::CONFLICT, "{}", clone.raw);
    assert!(
        clone.body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("game gateway must not be listening"),
        "{}",
        clone.raw
    );
    assert_eq!(checkpoint_names(&ctx), before_names, "no pre-clone checkpoint");

    let restore = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(restore.status, StatusCode::CONFLICT, "{}", restore.raw);
    assert!(
        restore.body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("game gateway must not be listening"),
        "{}",
        restore.raw
    );
    assert_eq!(fs::read(&alice_target).unwrap(), before_alice);
    assert_eq!(
        checkpoint_names(&ctx),
        before_names,
        "no pre-restore checkpoint"
    );
    drop(listener);

    let restore_ok = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(restore_ok.status, StatusCode::OK, "{}", restore_ok.raw);
    assert!(!lock_dir(&ctx).exists(), "lock released after restore");
}

#[tokio::test]
async fn checkpoint_lock_busy_refuses_archive_mutations_and_releases() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    assert_eq!(
        create_cp(&ctx, &owner, "cp1", "alice").await.status,
        StatusCode::OK
    );
    let cp_root = ctx.fixture.data.join("checkpoints");
    let lock_path = lock_dir(&ctx);
    let guard = acquire_checkpoint_lock(&cp_root).expect("first lock acquisition");
    assert!(lock_path.is_dir(), "lock directory created");
    assert!(lock_path.join("owner.json").is_file());

    // A second acquisition (another Blueprint request/process or Python) is
    // refused as busy instead of interleaving; the holder's lock stays intact.
    let busy = acquire_checkpoint_lock(&cp_root)
        .err()
        .expect("second lock must be refused");
    assert_eq!(busy.status, StatusCode::CONFLICT);
    assert!(busy.message.contains("checkpoint lock busy"), "{}", busy.message);

    let before_names = checkpoint_names(&ctx);
    let alice_target = ctx.fixture.data.join("progress_alice.json");
    let before_alice = fs::read(&alice_target).unwrap();

    let create = create_cp(&ctx, &owner, "cp_locked", "alice").await;
    assert_eq!(create.status, StatusCode::CONFLICT, "{}", create.raw);
    assert!(create.body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("checkpoint lock busy"));
    assert!(!cp_dir(&ctx, "cp_locked").exists());

    let clone = clone_cp(&ctx, &owner, "cp1", "qa_locked").await;
    assert_eq!(clone.status, StatusCode::CONFLICT, "{}", clone.raw);
    assert!(clone.body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("checkpoint lock busy"));
    assert!(!ctx.fixture.data.join("progress_qa_locked.json").exists());

    let restore = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(restore.status, StatusCode::CONFLICT, "{}", restore.raw);
    assert!(restore.body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("checkpoint lock busy"));
    assert_eq!(fs::read(&alice_target).unwrap(), before_alice);
    assert_eq!(
        checkpoint_names(&ctx),
        before_names,
        "no checkpoint artifacts created while the lock is held"
    );
    assert!(lock_path.is_dir(), "busy refusals must not remove the holder's lock");

    drop(guard);
    assert!(!lock_path.exists(), "lock released when the guard drops");

    let after = create_cp(&ctx, &owner, "cp_after_lock", "alice").await;
    assert_eq!(after.status, StatusCode::OK, "{}", after.raw);
    assert!(!lock_path.exists(), "lock released after successful create");
}

#[tokio::test]
async fn stale_lock_reclaimed_and_live_owner_metadata_respected() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let cp_root = ctx.fixture.data.join("checkpoints");
    let lock_path = cp_root.join(CHECKPOINT_LOCK_DIR_NAME);
    fs::create_dir_all(&lock_path).unwrap();
    let owner_path = lock_path.join("owner.json");

    // Live same-host owner (current process) is respected, never stolen.
    fs::write(
        &owner_path,
        serde_json::to_vec(&json!({
            "pid": std::process::id(),
            "host": checkpoint_lock_hostname(),
            "acquired_ms": tinsley_blueprint::util::now_ms(),
            "token": "live-other-holder",
            "tool": "python-checkpoint-manager-sim",
        }))
        .unwrap(),
    )
    .unwrap();
    let err = acquire_checkpoint_lock(&cp_root)
        .err()
        .expect("live lock must be busy");
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(err.message.contains("checkpoint lock busy"), "{}", err.message);
    let create = create_cp(&ctx, &owner, "cp_live_lock", "alice").await;
    assert_eq!(create.status, StatusCode::CONFLICT, "{}", create.raw);
    assert!(owner_path.is_file(), "live owner lock must not be removed");

    // Missing/unreadable metadata is not stolen during the grace period.
    fs::write(&owner_path, b"{broken").unwrap();
    let err = acquire_checkpoint_lock(&cp_root)
        .err()
        .expect("unreadable fresh lock must be busy");
    assert_eq!(err.status, StatusCode::CONFLICT);

    // ...but is reclaimed once the metadata is past the grace period (mtime).
    let f = fs::File::options().write(true).open(&owner_path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
        .unwrap();
    drop(f);
    let reclaimed = acquire_checkpoint_lock(&cp_root).expect("aged unreadable lock reclaimed");
    assert!(lock_path.is_dir());
    drop(reclaimed);
    assert!(!lock_path.exists());

    // Dead same-host PID is stale and reclaimed; create then succeeds.
    fs::create_dir_all(&lock_path).unwrap();
    fs::write(
        &owner_path,
        serde_json::to_vec(&json!({
            "pid": 4_000_000_000u32,
            "host": checkpoint_lock_hostname(),
            "acquired_ms": tinsley_blueprint::util::now_ms(),
            "token": "dead-owner",
            "tool": "python-checkpoint-manager-sim",
        }))
        .unwrap(),
    )
    .unwrap();
    let create = create_cp(&ctx, &owner, "cp_reclaimed", "alice").await;
    assert_eq!(create.status, StatusCode::OK, "{}", create.raw);
    assert!(!lock_path.exists(), "stale lock reclaimed and released");
}

#[test]
fn checkpoint_lock_race_has_one_holder_and_releases_on_panic() {
    let root = std::env::temp_dir().join(format!(
        "tinsley_bp_lock_race_{}_{}",
        std::process::id(),
        tinsley_blueprint::util::now_ms()
    ));
    fs::create_dir_all(&root).unwrap();
    let barrier = StdArc::new(Barrier::new(8));
    let mut winners: Vec<PathBuf> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..8 {
            let b = StdArc::clone(&barrier);
            let r = root.clone();
            handles.push(scope.spawn(move || {
                b.wait();
                acquire_checkpoint_lock(&r)
                    .ok()
                    .map(|g| g.path().to_path_buf())
            }));
        }
        for h in handles {
            if let Some(p) = h.join().unwrap() {
                winners.push(p);
            }
        }
    });
    assert_eq!(winners.len(), 1, "exactly one racing contender may acquire the lock");
    assert!(
        !root.join(CHECKPOINT_LOCK_DIR_NAME).exists(),
        "lock released when the winning guard dropped"
    );

    // Panic/unwind while holding the lock still releases it (RAII Drop).
    let panic_root = root.join("panic");
    let pr = panic_root.clone();
    let result = std::panic::catch_unwind(move || {
        let _g = acquire_checkpoint_lock(&pr).expect("lock");
        panic!("simulated panic while holding checkpoint lock");
    });
    assert!(result.is_err(), "closure should have panicked");
    assert!(
        !panic_root.join(CHECKPOINT_LOCK_DIR_NAME).exists(),
        "lock released during unwinding"
    );
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn recovery_procedure_restores_pre_restore_checkpoint_bytes() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    assert_eq!(
        create_cp(&ctx, &owner, "cp1", "alice").await.status,
        StatusCode::OK
    );
    // Change alice's save so the pre-restore checkpoint captures distinct state.
    let prior = json!({"role_id": 424242, "items": [[7777, 1]]});
    let prior_bytes = serde_json::to_vec(&prior).unwrap();
    let alice_target = ctx.fixture.data.join("progress_alice.json");
    fs::write(&alice_target, &prior_bytes).unwrap();

    let restored = restore_cp(&ctx, &owner, "cp1", "alice").await;
    assert_eq!(restored.status, StatusCode::OK, "{}", restored.raw);
    let pre = restored.body["pre_restore_checkpoint"]
        .as_str()
        .expect("restore response names the pre-restore checkpoint")
        .to_string();
    assert!(pre.starts_with("pre_restore_alice_"), "{pre}");
    let pre_dir = cp_dir(&ctx, &pre);
    assert_eq!(
        verify_checkpoint_dir(&pre_dir)["ok"],
        true,
        "pre-restore checkpoint verifies clean"
    );
    assert_eq!(
        fs::read(pre_dir.join("files").join("progress_alice.json")).unwrap(),
        prior_bytes,
        "pre-restore checkpoint holds the pre-restore bytes"
    );
    assert_eq!(
        fs::read(&alice_target).unwrap(),
        fs::read(cp_dir(&ctx, "cp1").join("files").join("progress_alice.json")).unwrap(),
        "restore applied the checkpoint state"
    );

    // Manual recovery procedure: verify the recovery source, then restore the
    // pre_restore checkpoint back onto alice.
    let pre_verify = ctx
        .send(
            "POST",
            &format!("/api/archive/checkpoints/{pre}/verify"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(pre_verify.body["ok"], true, "{}", pre_verify.raw);
    let recovered = restore_cp(&ctx, &owner, &pre, "alice").await;
    assert_eq!(recovered.status, StatusCode::OK, "{}", recovered.raw);
    assert_eq!(
        fs::read(&alice_target).unwrap(),
        prior_bytes,
        "recovery restored the pre-restore bytes"
    );
    assert_eq!(
        verify_checkpoint_dir(&pre_dir)["ok"],
        true,
        "pre-restore checkpoint remains immutable after recovery"
    );
}

//! Tests for the final owner acceptance corrections: canonical entities,
//! backend reward validation, equipment set resolution, Welcome Mail template
//! workflow and quest-inspector prioritization.

mod common;

use axum::http::StatusCode;
use common::Fixture;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn stage_entities(fx: &Fixture) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/blueprint/entities.json");
    let dst = fx.data.join("blueprint").join("entities.json");
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::copy(&src, &dst).expect("copy entities.json into fixture");
    fs::create_dir_all(fx.data.join("blueprint").join("assets")).unwrap();
}

fn grader_entity(data: &Path, want_character: bool) -> Value {
    let v: Value =
        serde_json::from_slice(&fs::read(data.join("blueprint").join("entities.json")).unwrap())
            .unwrap();
    for e in v["entities"].as_array().unwrap() {
        if want_character && e["kind"] == "character" && e["character_id"] == "1001" {
            return e.clone();
        }
        if !want_character && e["kind"] == "implement_set" {
            if let Some(pieces) = e["pieces"].as_array() {
                if pieces.len() >= 2 {
                    return e.clone();
                }
            }
        }
    }
    panic!("expected entity not found");
}

#[tokio::test]
async fn canonical_entities_search_raw_and_historical_pointer_priority() {
    let fx = Fixture::new();
    stage_entities(&fx);
    // Make the persisted main task pointer point at a completed historical quest
    // while an active tracked quest exists.
    let mut prog: Value =
        serde_json::from_slice(&fs::read(fx.data.join("prog_alice.json")).unwrap()).unwrap();
    prog["completed_tasks"] = json!([999]);
    prog["tracked_tasks"] = json!([[100, 1, 100]]);
    fx.write_json(&fx.data.join("prog_alice.json"), &prog);
    let mut progress: Value =
        serde_json::from_slice(&fs::read(fx.data.join("progress_alice.json")).unwrap()).unwrap();
    progress["task"]["task_id"] = json!(999);
    progress["task"]["step_idx"] = json!(0);
    fx.write_json(&fx.data.join("progress_alice.json"), &progress);
    // active tracked quest 100 should still be selected (not completed).
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let r = ctx.get("/api/catalog/entities?q=11041004", &owner).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert_eq!(r.body["total"], 1);
    assert_eq!(r.body["entities"][0]["display_name"], "Alf");
    assert_eq!(r.body["matched_variant"], "11041004");
    assert!(r.body["raw_record_count"].as_u64().unwrap() >= 3500);

    let r = ctx.get("/api/catalog/raw/72405065", &owner).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    let name = r.body["entity"]["display_name"].as_str().unwrap_or("");
    assert!(
        name.to_lowercase().contains("bloodline feud"),
        "entity was {name}"
    );
    assert_eq!(r.body["raw"]["entity_id"], r.body["entity"]["id"]);

    let r = ctx.get("/api/catalog/raw", &owner).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["corrections"].as_array().unwrap().len(), 22);
    assert!(r.body["corrections"].as_array().unwrap().iter().any(|c| {
        c.get("item_id").and_then(|x| x.as_str()) == Some("72405065")
            || c.to_string().contains("72405065")
    }));

    let inspect = ctx.get("/api/quests/inspect?account=alice", &owner).await;
    assert_eq!(inspect.status, StatusCode::OK, "{}", inspect.raw);
    assert_eq!(
        inspect.body["primary_selection"]["category"],
        "tracked_active"
    );
    assert_eq!(inspect.body["persisted_pointer"]["task_id"], 999);
    assert_eq!(inspect.body["persisted_pointer"]["completed"], true);
    assert_eq!(inspect.body["primary_selection"]["task_id"], 100);
}

#[tokio::test]
async fn equipment_set_resolution_and_welcome_mail_workflow() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let set = grader_entity(&fx.data, false);
    let data = fx.data.clone();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    // Resolve a known authored combination (rarity 1, equipment level 20 is
    // present on the base pieces of every set).
    let r = ctx
        .send(
            "POST",
            "/api/catalog/sets/resolve",
            json!({"entity_id": set["id"], "rarity": 1, "equipment_level": 20}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert_eq!(r.body["ok"], true, "{}", r.raw);
    assert_eq!(
        r.body["attachments"].as_array().unwrap().len(),
        set["pieces"].as_array().unwrap().len()
    );
    // An impossible combination is rejected piece-by-piece, never substituted.
    let r = ctx
        .send(
            "POST",
            "/api/catalog/sets/resolve",
            json!({"entity_id": set["id"], "rarity": 5, "equipment_level": 17}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["ok"], false);
    assert!(!r.body["errors"].as_array().unwrap().is_empty());

    // Welcome Mail: disabled initially.
    let r = ctx.get("/api/mail/welcome", &owner).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert_eq!(r.body["enabled"], false);

    // Invalid attachments (unknown id, zero quantity) are rejected.
    let bad = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[{"item_id":"999999999","count":1}]}),
            &owner,
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let bad = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[{"item_id":"1","count":0}]}),
            &owner,
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // Draft save does not activate.
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome to the Palace","body":"Hello new player.","attachments":[{"item_id":"1","count":2}]}),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    assert_eq!(draft.body["state"]["enabled"], false);
    assert!(draft.body["state"]["active"].is_null());

    // Activation requires exact typed confirmation and creates revision 1.
    let wrong = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE"}),
            &owner,
        )
        .await;
    assert_eq!(wrong.status, StatusCode::BAD_REQUEST);
    let act = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(act.status, StatusCode::OK, "{}", act.raw);
    assert_eq!(act.body["state"]["enabled"], true);
    assert_eq!(act.body["state"]["active"]["revision"], 1);
    assert!(data.join("blueprint").join("welcome_mail.json").is_file());

    // Template document consumed by the server carries the active snapshot.
    let tpl: Value = serde_json::from_slice(
        &fs::read(data.join("blueprint").join("welcome_mail.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(tpl["schema"], 1);
    assert_eq!(tpl["enabled"], true);
    assert_eq!(
        tpl["active"]["template"]["subject"],
        "Welcome to the Palace"
    );

    // Test delivery goes through admin mail with [Test] prefix and test batch.
    let test = ctx
        .send(
            "POST",
            "/api/mail/welcome/test",
            json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"active"}),
            &owner,
        )
        .await;
    assert_eq!(test.status, StatusCode::OK, "{}", test.raw);
    assert_eq!(test.body["test"], true);
    assert!(test.body["subject"]
        .as_str()
        .unwrap()
        .starts_with("[Test] "));
    assert!(test.body["batch_id"]
        .as_str()
        .unwrap()
        .starts_with("welcome_test_"));
    let admin: Value =
        serde_json::from_slice(&fs::read(data.join("blueprint").join("mail.json")).unwrap())
            .unwrap();
    assert_eq!(admin["mails"].as_array().unwrap().len(), 1);
    assert_eq!(admin["mails"][0]["account"], "alice");
    // Test delivery must not create or consume the automatic onboarding entitlement ledger.
    assert!(
        !data.join("blueprint").join("welcome_deliveries.json").is_file(),
        "test delivery must remain separate from automatic onboarding entitlements"
    );

    // Character acquisition ownership check against alice's staged roster [1001].
    let ch = grader_entity(&fx_dummy_data(&data), true);
    let acq = ch["acquisition"]["item_ids"][0].as_str().unwrap_or("");
    if !acq.is_empty() {
        let dup = ctx
            .send(
                "POST",
                "/api/mail/welcome/test",
                json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"draft"}),
                &owner,
            )
            .await;
        let _ = dup; // no character in draft; tested below via direct draft save
        let r = ctx
            .send(
                "PUT",
                "/api/mail/welcome/draft",
                json!({"sender":"Steward","subject":"Grant","body":"x","attachments":[{"item_id":acq,"count":1,"entity_id":ch["id"]}]}),
                &owner,
            )
            .await;
        // Valid draft (no recipient ownership check on template save).
        assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
        let r = ctx
            .send(
                "POST",
                "/api/mail/welcome/test",
                json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"draft"}),
                &owner,
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.raw);
        assert!(r.raw.to_lowercase().contains("already owns character"));
        // Character quantity > 1 is rejected as well.
        let r = ctx
            .send(
                "PUT",
                "/api/mail/welcome/draft",
                json!({"sender":"Steward","subject":"Grant","body":"x","attachments":[{"item_id":acq,"count":2,"entity_id":ch["id"]}]}),
                &owner,
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
    }

    // Disable keeps active/delivered configuration but blocks new automatic entitlements.
    let dis = ctx
        .send(
            "POST",
            "/api/mail/welcome/disable",
            json!({"confirm":"DISABLE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(dis.status, StatusCode::OK, "{}", dis.raw);
    assert_eq!(dis.body["state"]["enabled"], false);
    assert!(dis.body["state"]["active"].is_object());
    let doc: Value = serde_json::from_slice(
        &fs::read(data.join("blueprint").join("welcome_mail.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(doc["enabled"], false);

    let audit = ctx.get("/api/audit?limit=50", &owner).await;
    assert!(audit.raw.contains("mail.welcome_activate"));
    assert!(audit.raw.contains("mail.welcome_test"));
    assert!(audit.raw.contains("mail.welcome_disable"));
}

fn fx_dummy_data(data: &std::path::Path) -> std::path::PathBuf {
    // grader_entity only joins "blueprint/entities.json" and data/blueprint path
    // was passed directly by callers; return parent root so join works.
    data.to_path_buf()
}

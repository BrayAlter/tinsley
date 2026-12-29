mod common;

use axum::http::StatusCode;
use common::Fixture;
use serde_json::{json, Value};
use std::fs;

#[tokio::test]
async fn players_list_and_detail_from_real_files() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let list = ctx.get("/api/players", &owner).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["total"], 3);
    let players = list.body["players"].as_array().unwrap();
    let alice = players.iter().find(|p| p["account"] == "alice").unwrap();
    assert_eq!(alice["synthetic"], false);
    assert_eq!(alice["uid"], "12345");
    assert_eq!(alice["level"], 12);
    assert_eq!(alice["world_level"], 2);
    assert_eq!(alice["team_exp"], 50);
    assert_eq!(alice["roster_count"], 1);
    assert_eq!(alice["completed_tasks"], 1);
    assert_eq!(alice["current_task"]["task_id"], 100);
    assert_eq!(alice["current_task"]["step_id"], "1001");
    assert_eq!(alice["online"], false);
    let qa = players.iter().find(|p| p["account"] == "qa_tester").unwrap();
    assert_eq!(qa["synthetic"], true);

    let search = ctx.get("/api/players?q=ali", &owner).await;
    assert_eq!(search.body["total"], 1);
    assert_eq!(search.body["players"][0]["account"], "alice");

    let page = ctx.get("/api/players?limit=1&offset=1", &owner).await;
    assert_eq!(page.body["total"], 3);
    assert_eq!(page.body["players"].as_array().unwrap().len(), 1);

    let d = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(d.status, StatusCode::OK);
    assert_eq!(d.body["account"], "alice");
    assert_eq!(d.body["uid"], "12345");
    assert_eq!(d.body["stamina"], 42);
    assert_eq!(d.body["map_id"], "100001001001");
    assert_eq!(d.body["characters"][0]["inst_id"], "1234001001");
    assert_eq!(d.body["characters"][0]["character_id"], "1001");
    assert_eq!(d.body["characters"][0]["level"], 10);
    assert_eq!(d.body["characters"][0]["break_level"], 2);
    assert_eq!(d.body["characters"][0]["motive_uniq_id"], "9007199254740993");
    assert_eq!(d.body["roster"], json!(["1001"]));
    assert_eq!(d.body["wallet"][0]["money_type"], 1);
    assert_eq!(d.body["wallet"][0]["amount"], 1000);
    let inv = d.body["inventory"].as_array().unwrap();
    let it = inv.iter().find(|x| x["item_id"] == "5001").unwrap();
    assert_eq!(it["count"], 2);
    assert_eq!(it["category"], "equipment");
    assert_eq!(it["name"], "Item 5001");
    assert_eq!(d.body["quests"]["main"]["task_id"], 100);
    assert_eq!(d.body["quests"]["main"]["step_id"], "1001");
    assert_eq!(d.body["quests"]["main"]["progress_count"], 1);
    assert_eq!(d.body["quests"]["accepted_tasks"], json!([200]));
    assert_eq!(d.body["quests"]["completed_count"], 1);
    assert_eq!(d.body["quests"]["side_tasks_active"][0]["task_id"], 200);
    assert_eq!(d.body["quests"]["side_tasks_active"][0]["step_id"], "2001");
    assert_eq!(d.body["team"]["slot"], 1);
    assert_eq!(d.body["team"]["members"][0]["inst_id"], "1234001001");
    assert_eq!(d.body["team"]["members"][0]["gems"][0]["item_id"], "5001");
    assert_eq!(d.body["reactor"]["gems"], json!([]));
    assert_eq!(d.body["mail"]["claimed_ids"], json!([]));
    let file_names: Vec<&str> = d.body["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert!(file_names.contains(&"progress_alice.json"));
    assert!(file_names.contains(&"prog_alice.json"));
    assert!(file_names.contains(&"mail_alice.json"));
    assert!(!d.raw.contains("password"));

    let missing = ctx.get("/api/players/nobody", &owner).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.error_code().as_deref(), Some("NOT_FOUND"));
}

#[tokio::test]
async fn dev_player_edits_validate_checkpoint_and_gateway() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    // Developer mode is required.
    let r = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"5002","count":3,"confirm":"EDIT PLAYER"}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    let dev = ctx.enable_dev(&owner).await;
    let r = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"5002","count":3,"confirm":"WRONG"}),
            &dev,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    let r = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"999999","count":1,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    let add = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"5002","count":3,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(add.status, StatusCode::OK, "{}", add.raw);
    assert_eq!(add.body["new_count"], 3);
    let ckpt = add.body["checkpoint"].as_str().unwrap().to_string();
    assert!(ckpt.starts_with("auto_pre_edit_alice_"));
    assert!(ctx.fixture.data.join("checkpoints").join(&ckpt).join("manifest.json").is_file());
    let progress: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("progress_alice.json")).unwrap())
            .unwrap();
    assert!(progress["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == &json!([5002, 3])));

    // Removing more than owned is rejected.
    let r = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"remove","item_id":"5002","count":5,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let rem = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"remove","item_id":"5002","count":3,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(rem.status, StatusCode::OK);
    let progress: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("progress_alice.json")).unwrap())
            .unwrap();
    assert!(!progress["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == &json!([5002, 3])));

    // Wallet adjustment with validation.
    let bad_money = ctx
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"9","delta":10,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(bad_money.status, StatusCode::BAD_REQUEST);
    let negative = ctx
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"1","delta":-5000,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(negative.status, StatusCode::BAD_REQUEST);
    let wallet = ctx
        .send(
            "POST",
            "/api/players/alice/dev/wallet",
            json!({"money_type":"1","delta":500,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(wallet.status, StatusCode::OK, "{}", wallet.raw);
    assert_eq!(wallet.body["previous_amount"], 1000);
    assert_eq!(wallet.body["amount"], 1500);
    let prog: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("prog_alice.json")).unwrap())
            .unwrap();
    assert_eq!(prog["wallet"]["1"], 1500);

    // Gateway listening blocks edits.
    let listener = std::net::TcpListener::bind(("127.0.0.1", ctx.fixture.config().game_gate_port));
    // Rebind on the actual configured port.
    drop(listener);
    let port = ctx.state.cfg.game_gate_port;
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let blocked = ctx
        .send(
            "POST",
            "/api/players/alice/dev/items",
            json!({"op":"add","item_id":"5002","count":1,"confirm":"EDIT PLAYER"}),
            &dev,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    drop(listener);

    // Audit recorded the edits.
    let audit = ctx.get("/api/audit?action=players.dev", &owner).await;
    assert!(audit.body["entries"].as_array().unwrap().len() >= 3);
}

#[tokio::test]
async fn catalog_merge_filter_detail_and_provenance() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let meta = ctx.get("/api/catalog/meta", &owner).await;
    assert_eq!(meta.status, StatusCode::OK);
    assert_eq!(meta.body["total"], 9);
    assert_eq!(meta.body["rarities"], json!([1, 2, 3, 4, 5]));
    let cats = meta.body["categories"].as_array().unwrap();
    assert!(cats.iter().any(|c| c["id"] == "equipment" && c["count"] == 3));
    assert!(cats.iter().any(|c| c["id"] == "currencies" && c["count"] == 2));
    assert_eq!(meta.body["provenance"]["assets_extracted"], false);
    assert!(meta.body["provenance"]["source"]
        .as_str()
        .unwrap()
        .contains("progression.json"));

    let list = ctx.get("/api/catalog?q=5001", &owner).await;
    assert_eq!(list.body["total"], 1);
    let item = &list.body["items"][0];
    assert_eq!(item["id"], "5001");
    assert_eq!(item["name"], "Item 5001");
    assert_eq!(item["category"], "equipment");
    assert_eq!(item["rarity"], 4);
    assert_eq!(item["show_type"], 20);
    assert_eq!(item["icon_url"], Value::Null);
    assert_eq!(item["provenance"]["name_source"], "placeholder");
    assert_eq!(item["provenance"]["category_source"], "inferred");
    assert_eq!(item["provenance"]["icon_source"], "missing");

    let eq = ctx.get("/api/catalog?category=equipment", &owner).await;
    assert_eq!(eq.body["total"], 3);
    let r5 = ctx.get("/api/catalog?rarity=5", &owner).await;
    assert_eq!(r5.body["total"], 3);
    let sorted = ctx.get("/api/catalog?sort=rarity&limit=2&offset=0", &owner).await;
    assert_eq!(sorted.body["items"][0]["rarity"], 1);

    let detail = ctx.get("/api/catalog/5001", &owner).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body["id"], "5001");
    assert_eq!(detail.body["fields"]["show_type"], 20);
    assert!(detail.body["related"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "5002"));
    assert!(detail.body["provenance"]["item"].is_object());

    let missing = ctx.get("/api/catalog/does_not_exist", &owner).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn catalog_enrichment_and_assets() {
    let fx = Fixture::new();
    fx.write_json(
        &fx.data.join("blueprint").join("catalog_enrichment.json"),
        &json!({
            "items": {
                "5001": {"name":"Lucky Charm","description":"A charm","category":"implements","rarity":9,"icon":"5001.png"}
            }
        }),
    );
    fs::create_dir_all(fx.data.join("blueprint").join("assets")).unwrap();
    fs::write(fx.data.join("blueprint").join("assets").join("5001.png"), b"\x89PNG\r\n\x1a\nFAKE").unwrap();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let meta = ctx.get("/api/catalog/meta", &owner).await;
    assert_eq!(meta.body["provenance"]["assets_extracted"], true);
    let list = ctx.get("/api/catalog?q=lucky", &owner).await;
    assert_eq!(list.body["total"], 1);
    let it = &list.body["items"][0];
    assert_eq!(it["name"], "Lucky Charm");
    assert_eq!(it["category"], "implements");
    assert_eq!(it["rarity"], 9);
    assert_eq!(it["description"], "A charm");
    assert_eq!(it["icon_url"], "/api/catalog/assets/5001.png");
    assert_eq!(it["provenance"]["enriched"], true);
    assert_eq!(it["provenance"]["name_source"], "enrichment");
    assert_eq!(it["provenance"]["category_source"], "enrichment");
    assert_eq!(it["provenance"]["icon_source"], "enrichment_asset");

    let asset = ctx.get("/api/catalog/assets/5001.png", &owner).await;
    assert_eq!(asset.status, StatusCode::OK);
    assert_eq!(asset.header("content-type").as_deref(), Some("image/png"));

    let missing_asset = ctx.get("/api/catalog/assets/nope.png", &owner).await;
    assert_eq!(missing_asset.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_asset.error_code().as_deref(), Some("ASSET_NOT_FOUND"));
    let traversal = ctx.get("/api/catalog/assets/..%2Fsecret", &owner).await;
    assert_eq!(traversal.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn mail_preview_send_claims_and_broadcast() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let opts = ctx.get("/api/mail/options", &owner).await;
    let accounts: Vec<&str> = opts.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!(accounts[0], "all");
    assert!(accounts.contains(&"alice"));
    assert!(accounts.contains(&"bob"));

    let preview = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({
                "recipients": ["alice","bob"],
                "subject": "Hello",
                "body": "World",
                "attachments": [{"item_id":"5001","count":2},{"item_id":770001,"count":5}]
            }),
            &owner,
        )
        .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.body["recipient_count"], 2);
    assert_eq!(preview.body["errors"], json!([]));
    assert_eq!(preview.body["attachments_resolved"][0]["item_id"], "5001");
    assert_eq!(preview.body["attachments_resolved"][0]["category"], "equipment");
    assert_eq!(preview.body["attachments_resolved"][1]["item_id"], "770001");

    let bad = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({
                "recipients": ["alice"],
                "subject": "",
                "body": "b",
                "attachments": [{"item_id":"999999","count":1},{"item_id":"5001","count":0}]
            }),
            &owner,
        )
        .await;
    assert_eq!(bad.status, StatusCode::OK);
    let errs = bad.body["errors"].as_array().unwrap();
    assert!(errs.iter().any(|e| e.as_str().unwrap().contains("subject")));
    assert!(errs.iter().any(|e| e.as_str().unwrap().contains("999999")));
    assert!(errs.iter().any(|e| e.as_str().unwrap().contains("1..=9999")));

    let bad_confirm = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice"], "subject": "Hello", "body": "World",
                "attachments": [], "confirm": "NOPE"
            }),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);

    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice","bob"],
                "subject": "Hello",
                "body": "World",
                "attachments": [{"item_id":"5001","count":2}],
                "confirm": "SEND",
                "reason": "integration test"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    assert_eq!(send.body["sent_to"], 2);
    assert_eq!(send.body["mail_ids"], json!([1000, 1001]));
    let batch = send.body["batch_id"].as_str().unwrap().to_string();

    let mail_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("blueprint").join("mail.json")).unwrap())
            .unwrap();
    assert_eq!(mail_file["schema"], 2);
    assert_eq!(mail_file["next_id"], 1002);
    let mails = mail_file["mails"].as_array().unwrap();
    assert_eq!(mails.len(), 2);
    assert_eq!(mails[0]["mail_id"], 1000);
    assert_eq!(mails[0]["account"], "alice");
    assert!(mails[0].get("recipient_snapshot").map(|v| v.is_null()).unwrap_or(true));
    assert_eq!(mails[0]["attachments"][0]["item_id"], "5001");
    assert_eq!(mails[0]["attachments"][0]["count"], 2);
    assert_eq!(mails[0]["created_by"], "owner");
    assert_eq!(mails[0]["batch_id"], batch);
    assert_eq!(mails[1]["account"], "bob");
    assert_eq!(mails[1]["mail_id"], 1001);
    assert!(mails[1].get("recipient_snapshot").map(|v| v.is_null()).unwrap_or(true));

    let history = ctx.get("/api/mail", &owner).await;
    assert_eq!(history.status, StatusCode::OK);
    let deliv = &history.body["deliveries"][0];
    assert_eq!(deliv["batch_id"], batch);
    assert_eq!(deliv["recipient_count"], 2);
    assert_eq!(deliv["attachments"][0]["name"], "Item 5001");
    let claims = deliv["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 2);
    assert_eq!(claims[0]["account"], "alice");
    assert_eq!(claims[0]["mail_id"], 1000);
    assert_eq!(claims[0]["claimed"], false);
    assert_eq!(claims[0]["delivered"], false);
    assert_eq!(claims[1]["account"], "bob");
    assert_eq!(claims[1]["claimed"], false);
    assert_eq!(claims[1]["delivered"], false);

    // Simulate alice claiming mail 1000 in her per-account save.
    fs::write(
        ctx.fixture.data.join("mail_alice.json"),
        serde_json::to_vec(&json!({"claimed":[1000],"deleted":[],"delivered":[1000]})).unwrap(),
    )
    .unwrap();
    let history = ctx.get("/api/mail", &owner).await;
    let claims = history.body["deliveries"][0]["claims"].as_array().unwrap();
    assert_eq!(claims[0]["claimed"], true);
    assert_eq!(claims[1]["claimed"], false);

    // Broadcast mail uses account "*" and schema 2 recipient snapshot.
    let bcast = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": "all",
                "subject": "Everyone",
                "body": "News",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(bcast.status, StatusCode::OK, "{}", bcast.raw);
    assert_eq!(bcast.body["sent_to"], 3);
    assert_eq!(bcast.body["mail_ids"], json!([1002]));
    let mail_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("blueprint").join("mail.json")).unwrap())
            .unwrap();
    let last = mail_file["mails"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["account"], "*");
    assert_eq!(last["mail_id"], 1002);
    assert_eq!(last["recipient_snapshot"]["accounts"], json!(["alice", "bob", "qa_tester"]));
    assert_eq!(last["recipient_snapshot"]["source"], "all_accounts_dispatch");
    assert_eq!(last["recipient_snapshot"]["needs_review"], false);
    assert_eq!(last["recipient_snapshot"]["resolved_at_ms"], last["created_at_ms"]);

    fs::write(
        ctx.fixture.data.join("mail_bob.json"),
        serde_json::to_vec(&json!({"claimed":[1002],"deleted":[],"delivered":[1002]})).unwrap(),
    )
    .unwrap();
    let history = ctx.get("/api/mail", &owner).await;
    assert_eq!(history.status, StatusCode::OK);
    let newest = &history.body["deliveries"][0];
    assert_eq!(newest["subject"], "Everyone");
    assert_eq!(newest["needs_review"], false);
    assert_eq!(newest["recipient_snapshot"], true);
    assert_eq!(history.body["migration_warnings"], json!([]));
    let claims = newest["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 3);
    let bob_claim = claims.iter().find(|c| c["account"] == "bob").unwrap();
    assert_eq!(bob_claim["mail_id"], 1002);
    assert_eq!(bob_claim["claimed"], true);
    assert_eq!(bob_claim["delivered"], true);
    let alice_claim = claims.iter().find(|c| c["account"] == "alice").unwrap();
    assert_eq!(alice_claim["mail_id"], 1002);
    assert_eq!(alice_claim["claimed"], false);
    assert_eq!(alice_claim["delivered"], false);
    let qa_claim = claims.iter().find(|c| c["account"] == "qa_tester").unwrap();
    assert_eq!(qa_claim["mail_id"], 1002);
    assert_eq!(qa_claim["claimed"], false);
    assert_eq!(qa_claim["delivered"], false);

    let audit = ctx.get("/api/audit?action=mail.send", &owner).await;
    assert_eq!(audit.body["entries"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn reward_policy_precedence_protected_and_versioning() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let policy = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(policy.status, StatusCode::OK);
    assert_eq!(policy.body["version"], 1);
    assert_eq!(policy.body["global"]["item_multiplier"], 1.0);
    assert_eq!(policy.body["limits"]["max_multiplier"], 10000.0);
    let protected = policy.body["protected_item_ids"].as_array().unwrap();
    assert!(protected.iter().any(|x| x == "1"));

    // Identity preview.
    let id = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({"source":"quest","category":"equipment","base_rewards":[{"item_id":"5001","count":2},{"item_id":"1","count":5}]}),
            &owner,
        )
        .await;
    assert_eq!(id.status, StatusCode::OK);
    assert_eq!(id.body["effective_multiplier"], 1.0);
    assert_eq!(id.body["policy_version"], 1);
    assert_eq!(id.body["per_item"][0]["action"], "unchanged");
    assert_eq!(id.body["per_item"][1]["action"], "protected");
    assert_eq!(id.body["final"], json!([{"item_id":"1","count":5},{"item_id":"5001","count":2}]));
    assert_eq!(id.body["warnings"], json!([]));

    // Apply a non-trivial policy.
    let put = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({
                "policy": {
                    "global": {"item_multiplier": 2.0, "currency_multiplier": 5.0, "exp_multiplier": 3.0},
                    "categories": {"equipment": 1.5},
                    "sources": {
                        "boss": {
                            "multiplier": 4.0,
                            "additions": [{"item_id":"6001","count":7}],
                            "removals": ["5002"],
                            "replacements": [{"from_item_id":"6002","to_item_id":"6001","count":9}]
                        }
                    },
                    "protected_item_ids": ["1"]
                },
                "reason": "scale rewards",
                "confirm": "APPLY POLICY"
            }),
            &owner,
        )
        .await;
    assert_eq!(put.status, StatusCode::OK, "{}", put.raw);
    assert_eq!(put.body["version"], 2);
    let prot = put.body["protected_item_ids"].as_array().unwrap();
    assert!(prot.iter().any(|x| x == "1"));
    assert!(prot.iter().any(|x| x == "770001"));

    // Category override replaces global (does not stack).
    let p1 = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({
                "source":"quest","category":"equipment",
                "base_rewards":[{"item_id":"5001","count":2},{"item_id":"5002","count":3},{"item_id":"1","count":10},{"item_id":"6002","count":1}]
            }),
            &owner,
        )
        .await;
    assert_eq!(p1.status, StatusCode::OK);
    assert_eq!(p1.body["policy_version"], 2);
    assert_eq!(p1.body["effective_multiplier"], 1.5);
    let final_p1 = p1.body["final"].as_array().unwrap();
    let find = |v: &Value, id: &str| -> Option<u64> {
        v.as_array().unwrap().iter().find(|x| x["item_id"] == id).and_then(|x| x["count"].as_u64())
    };
    assert_eq!(find(&p1.body["final"], "5001"), Some(3));
    assert_eq!(find(&p1.body["final"], "5002"), Some(5));
    assert_eq!(find(&p1.body["final"], "1"), Some(10));
    assert_eq!(find(&p1.body["final"], "6002"), Some(2));
    let pi = p1.body["per_item"].as_array().unwrap();
    let p1_prot = pi.iter().find(|x| x["item_id"] == "1").unwrap();
    assert_eq!(p1_prot["protected"], true);
    assert_eq!(p1_prot["action"], "protected");
    assert_eq!(p1_prot["final_count"], 10);
    assert!(!p1.body["warnings"].as_array().unwrap().is_empty());
    let _ = final_p1;

    // No category override falls back to global item multiplier.
    let p2 = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({
                "source":"quest","category":"materials",
                "base_rewards":[{"item_id":"5001","count":2},{"item_id":"5002","count":3},{"item_id":"6002","count":1}]
            }),
            &owner,
        )
        .await;
    assert_eq!(p2.body["effective_multiplier"], 2.0);
    assert_eq!(find(&p2.body["final"], "5001"), Some(4));
    assert_eq!(find(&p2.body["final"], "5002"), Some(6));
    assert_eq!(find(&p2.body["final"], "6002"), Some(2));

    // Source multiplier overrides category/global, then additions/removals/replacements.
    let req_body = json!({
        "source":"boss","category":"equipment",
        "base_rewards":[{"item_id":"5001","count":2},{"item_id":"5002","count":3},{"item_id":"6002","count":1},{"item_id":"1","count":5}]
    });
    let p3 = ctx
        .send("POST", "/api/rewards/preview", req_body.clone(), &owner)
        .await;
    assert_eq!(p3.status, StatusCode::OK);
    assert_eq!(p3.body["effective_multiplier"], 4.0);
    assert_eq!(find(&p3.body["final"], "5001"), Some(8));
    assert_eq!(find(&p3.body["final"], "1"), Some(5));
    assert_eq!(find(&p3.body["final"], "5002"), None);
    assert_eq!(find(&p3.body["final"], "6002"), None);
    assert_eq!(find(&p3.body["final"], "6001"), Some(16));
    let pi = p3.body["per_item"].as_array().unwrap();
    let res = pi.iter().find(|x| x["item_id"] == "5002").unwrap();
    assert_eq!(res["action"], "removed");
    assert_eq!(res["final_count"], 0);
    let rep = pi.iter().find(|x| x["item_id"] == "6002").unwrap();
    assert_eq!(rep["action"], "replaced");
    assert_eq!(p3.body["additions"][0]["item_id"], "6001");
    assert_eq!(p3.body["removals"], json!(["5002"]));
    assert_eq!(p3.body["replacements"][0]["count"], 9);

    // Determinism: identical requests return identical payloads.
    let p3_again = ctx
        .send("POST", "/api/rewards/preview", req_body, &owner)
        .await;
    assert_eq!(p3.body, p3_again.body);

    // Protected item cannot be removed or replaced even with multiplier.
    let put2 = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({
                "policy": {
                    "global": {"item_multiplier": 10.0, "currency_multiplier": 10.0, "exp_multiplier": 1.0},
                    "categories": {},
                    "sources": {"evil": {"removals": ["1"], "replacements": [{"from_item_id":"1","to_item_id":"6001","count":5}]}},
                    "protected_item_ids": []
                },
                "reason": "try to hurt protected",
                "confirm": "APPLY POLICY"
            }),
            &owner,
        )
        .await;
    assert_eq!(put2.status, StatusCode::OK);
    assert_eq!(put2.body["version"], 3);
    let pe = ctx
        .send(
            "POST",
            "/api/rewards/preview",
            json!({"source":"evil","category":"equipment","base_rewards":[{"item_id":"1","count":3}]}),
            &owner,
        )
        .await;
    assert_eq!(pe.body["per_item"][0]["final_count"], 3);
    assert_eq!(pe.body["per_item"][0]["protected"], true);
    assert_eq!(pe.body["final"], json!([{"item_id":"1","count":3}]));
    let warns = pe.body["warnings"].to_string();
    assert!(warns.contains("protected"));
    assert!(warns.contains("removal of protected item 1 skipped"));
    assert!(warns.contains("replacement of protected item 1 skipped"));

    // Validation failures.
    let bad_confirm = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {}, "reason": "r", "confirm": "APPLY"}),
            &owner,
        )
        .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    let empty_reason = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {}, "reason": "  ", "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(empty_reason.status, StatusCode::BAD_REQUEST);
    let too_big = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {"global": {"item_multiplier": 99999.0}}, "reason": "r", "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(too_big.status, StatusCode::BAD_REQUEST);
    let unknown_item = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {"sources": {"s": {"additions": [{"item_id":"999999","count":1}]}}}, "reason": "r", "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(unknown_item.status, StatusCode::BAD_REQUEST);
    let unknown_cat = ctx
        .send(
            "PUT",
            "/api/rewards/policy",
            json!({"policy": {"categories": {"bogus": 2.0}}, "reason": "r", "confirm": "APPLY POLICY"}),
            &owner,
        )
        .await;
    assert_eq!(unknown_cat.status, StatusCode::BAD_REQUEST);
    // Failed PUTs did not bump the version.
    let cur = ctx.get("/api/rewards/policy", &owner).await;
    assert_eq!(cur.body["version"], 3);

    // History is immutable and retained on disk.
    let stored: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.bp.join("reward_policy.json")).unwrap())
            .unwrap();
    assert_eq!(stored["current"]["version"], 3);
    let hist = stored["history"].as_array().unwrap();
    assert_eq!(hist.len(), 3);
    assert_eq!(hist[0]["version"], 1);
    assert_eq!(hist[0]["policy"]["global"]["item_multiplier"], 1.0);
    assert_eq!(hist[1]["version"], 2);

    // Reset.
    let bad_reset = ctx
        .send("POST", "/api/rewards/reset", json!({"confirm":"RESET"}), &owner)
        .await;
    assert_eq!(bad_reset.status, StatusCode::BAD_REQUEST);
    let reset = ctx
        .send("POST", "/api/rewards/reset", json!({"confirm":"RESET POLICY"}), &owner)
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    assert_eq!(reset.body["version"], 4);
    assert_eq!(reset.body["global"]["item_multiplier"], 1.0);
    assert_eq!(reset.body["categories"], json!({}));
    assert_eq!(reset.body["sources"], json!({}));
}

#[tokio::test]
async fn economy_profiles_activation_and_unsupported_fields() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let list = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["active_profile_id"], "default");
    assert_eq!(list.body["profiles"][0]["is_default"], true);
    assert_eq!(list.body["profiles"][0]["unsupported_fields"], json!([]));
    let created = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({
                "name": "Test Eco",
                "description": "tuning",
                "fields": {"vitality_cap": 100, "vitality_regen": 5}
            }),
            &owner,
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("eco_"));
    assert_eq!(created.body["version"], 1);
    assert_eq!(created.body["is_default"], false);
    assert_eq!(created.body["applied_fields"], json!([]));
    let unsupported = created.body["unsupported_fields"].as_array().unwrap();
    assert_eq!(unsupported.len(), 2);
    assert_eq!(unsupported[0]["field"], "vitality_cap");
    assert!(unsupported[0]["reason"].as_str().unwrap().contains("not"));

    let dup = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name":"Test Eco","description":"","fields":{}}),
            &owner,
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);

    let updated = ctx
        .send(
            "PUT",
            &format!("/api/economy/profiles/{id}"),
            json!({"name":"Test Eco 2","description":"v2","fields":{"vitality_cap":120}}),
            &owner,
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK);
    assert_eq!(updated.body["version"], 2);
    assert_eq!(updated.body["name"], "Test Eco 2");
    assert_eq!(updated.body["unsupported_fields"].as_array().unwrap().len(), 1);

    let bad_activate = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/activate"),
            json!({"confirm":"ACTIVATE"}),
            &owner,
        )
        .await;
    assert_eq!(bad_activate.status, StatusCode::BAD_REQUEST);

    let activate = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/activate"),
            json!({"confirm":"ACTIVATE PROFILE"}),
            &owner,
        )
        .await;
    assert_eq!(activate.status, StatusCode::OK);
    assert_eq!(activate.body["active_profile_id"], id);
    let active_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.bp.join("economy_active.json")).unwrap())
            .unwrap();
    assert_eq!(active_file["active_profile_id"], id);
    let list = ctx.get("/api/economy/profiles", &owner).await;
    assert_eq!(list.body["active_profile_id"], id);

    let deactivate = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/deactivate"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(deactivate.status, StatusCode::OK);
    assert_eq!(deactivate.body["active_profile_id"], "default");
    let active_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.bp.join("economy_active.json")).unwrap())
            .unwrap();
    assert_eq!(active_file["active_profile_id"], "default");

    let gm = ctx.create_admin(&owner, "eco_gm", "password123", "gm").await;
    let forbidden = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({"name":"Nope","description":"","fields":{}}),
            &gm,
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn economy_supported_vitality_fields_are_applied_and_written_to_active_file() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let created = ctx
        .send(
            "POST",
            "/api/economy/profiles",
            json!({
                "name": "Vitality Tuning",
                "description": "vitals",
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
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();
    assert_eq!(
        created.body["applied_fields"],
        json!(["stamina_regen_max", "max_stamina", "stamina_regen_interval_seconds"])
    );
    let unsupported = created.body["unsupported_fields"].as_array().unwrap();
    assert_eq!(unsupported.len(), 1);
    assert_eq!(unsupported[0]["field"], "vitality_cap");

    // Invalid supported values are reported as unsupported, never as applied.
    let invalid = ctx
        .send(
            "PUT",
            &format!("/api/economy/profiles/{id}"),
            json!({
                "fields": {
                    "stamina_regen_max": 400,
                    "max_stamina": 100,
                    "stamina_regen_interval_seconds": 0
                }
            }),
            &owner,
        )
        .await;
    assert_eq!(invalid.status, StatusCode::OK);
    assert_eq!(invalid.body["applied_fields"], json!(["stamina_regen_max"]));
    let inv_unsupported = invalid.body["unsupported_fields"].as_array().unwrap();
    assert_eq!(inv_unsupported.len(), 2);
    assert!(inv_unsupported.iter().any(|x| x["field"] == "max_stamina"));
    assert!(inv_unsupported
        .iter()
        .any(|x| x["field"] == "stamina_regen_interval_seconds"));

    // Restore valid fields and activate: the active file carries them for the server.
    let updated = ctx
        .send(
            "PUT",
            &format!("/api/economy/profiles/{id}"),
            json!({
                "fields": {
                    "stamina_regen_max": 300,
                    "max_stamina": 5000,
                    "stamina_regen_interval_seconds": 120
                }
            }),
            &owner,
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK);
    assert_eq!(updated.body["applied_fields"].as_array().unwrap().len(), 3);
    let activate = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/activate"),
            json!({"confirm":"ACTIVATE PROFILE"}),
            &owner,
        )
        .await;
    assert_eq!(activate.status, StatusCode::OK);
    let active_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.bp.join("economy_active.json")).unwrap())
            .unwrap();
    assert_eq!(active_file["active_profile_id"], id);
    assert_eq!(active_file["fields"]["stamina_regen_max"], 300);
    assert_eq!(active_file["fields"]["max_stamina"], 5000);
    assert_eq!(active_file["fields"]["stamina_regen_interval_seconds"], 120);

    // Editing the active profile refreshes the active file fields.
    let edited = ctx
        .send(
            "PUT",
            &format!("/api/economy/profiles/{id}"),
            json!({
                "fields": {
                    "stamina_regen_max": 360,
                    "max_stamina": 6000,
                    "stamina_regen_interval_seconds": 180
                }
            }),
            &owner,
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);
    let active_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.bp.join("economy_active.json")).unwrap())
            .unwrap();
    assert_eq!(active_file["fields"]["stamina_regen_max"], 360);

    // Deactivate returns to default profile with empty active fields.
    let deactivate = ctx
        .send(
            "POST",
            &format!("/api/economy/profiles/{id}/deactivate"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(deactivate.status, StatusCode::OK);
    let active_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.bp.join("economy_active.json")).unwrap())
            .unwrap();
    assert_eq!(active_file["active_profile_id"], "default");
    assert_eq!(active_file["fields"], json!({}));
}

#[tokio::test]
async fn quest_inspector_static_blockers_and_export() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let ins = ctx.get("/api/quests/inspect?account=alice", &owner).await;
    assert_eq!(ins.status, StatusCode::OK, "{}", ins.raw);
    assert_eq!(ins.body["account"], "alice");
    assert_eq!(ins.body["main_task"]["task_id"], 100);
    assert_eq!(ins.body["main_task"]["step_id"], "1001");
    assert_eq!(ins.body["main_task"]["step_idx"], 0);
    assert_eq!(ins.body["main_task"]["step_index"], 0);
    assert_eq!(ins.body["main_task"]["total_steps"], 2);
    assert_eq!(ins.body["action"]["action_id"], 100101);
    assert_eq!(ins.body["action"]["target_type"], 0);
    assert_eq!(ins.body["action"]["server_target_type"], 0);
    assert_eq!(ins.body["action"]["params"]["server_param1"], "5001");
    let conds = ins.body["conditions"].as_array().unwrap();
    let c0 = conds.iter().find(|c| c["kind"] == "action:100101").unwrap();
    assert_eq!(c0["status"], "verified");
    let c2 = conds.iter().find(|c| c["kind"] == "action:100102").unwrap();
    assert_eq!(c2["status"], "unsupported");
    assert!(c2["detail"].as_str().unwrap().contains("type54 p3=0"));
    let c3 = conds.iter().find(|c| c["kind"] == "action:100103").unwrap();
    assert_eq!(c3["status"], "verified");
    assert_eq!(ins.body["dependencies"], json!([200]));
    assert_eq!(ins.body["map_id"], 100001001001u64);
    assert_eq!(ins.body["temp_team"], json!({"allocations": {}}));
    let blockers = ins.body["blockers"].to_string();
    assert!(blockers.contains("type54 p3=0"));
    let acts = ins.body["actions"].as_array().unwrap();
    assert_eq!(acts.len(), 3);
    assert_eq!(acts[0]["action_id"], 100101);
    assert_eq!(acts[0]["necessary"], true);
    assert!(ins.body["exported_at_ms"].as_i64().unwrap() > 0);

    // Bob is on step 2001 with type 20 (report: implemented_auto_tested).
    let bob = ctx.get("/api/quests/inspect?account=bob", &owner).await;
    assert_eq!(bob.status, StatusCode::OK);
    assert_eq!(bob.body["main_task"]["task_id"], 200);
    assert_eq!(bob.body["action"]["action_id"], 200101);
    assert_eq!(bob.body["conditions"][0]["status"], "verified");

    let export = ctx.get("/api/quests/export?account=alice", &owner).await;
    assert_eq!(export.status, StatusCode::OK);
    assert!(export
        .header("content-disposition")
        .unwrap()
        .contains("attachment"));
    assert!(export
        .header("content-disposition")
        .unwrap()
        .contains("quest-inspect-alice.json"));
    assert_eq!(export.body["main_task"]["task_id"], 100);

    let missing = ctx.get("/api/quests/inspect?account=nobody", &owner).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let no_param = ctx.get("/api/quests/inspect", &owner).await;
    assert_eq!(no_param.status, StatusCode::BAD_REQUEST);
}

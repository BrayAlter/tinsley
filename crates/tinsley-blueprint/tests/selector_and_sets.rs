//! SP-005 / SP-006 / SP-009 integration coverage: complete paginated list,
//! deterministic raw-ID lookup, relevance ordering, facet counts, set resolver
//! hardening and expanded four-piece set attachments through Sparrow Post and
//! Welcome Mail.

mod common;

use axum::http::StatusCode;
use common::{Fixture, Session, TestCtx};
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

fn staged_entities(fx: &Fixture) -> Value {
    serde_json::from_slice(&fs::read(fx.data.join("blueprint").join("entities.json")).unwrap())
        .unwrap()
}

fn find_by_id<'a>(entities: &'a Value, id: &str) -> &'a Value {
    entities["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("entity {id} not found"))
}

fn first_set(entities: &Value) -> Value {
    entities["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "implement_set" && e["pieces"].as_array().map(|p| p.len() == 4).unwrap_or(false))
        .cloned()
        .expect("expected a 4-piece implement set")
}

fn first_piece(entities: &Value) -> Value {
    entities["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "implement_piece")
        .cloned()
        .expect("expected an implement piece")
}

fn ids_of(body: &Value) -> Vec<String> {
    body["entities"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| e["id"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

async fn collect_pages(ctx: &TestCtx, owner: &Session, base: &str, limit: u32) -> (Vec<String>, u64) {
    let mut ids: Vec<String> = Vec::new();
    let mut total = 0u64;
    let mut offset = 0u64;
    for page in 0..200 {
        let r = ctx
            .get(&format!("{base}&limit={limit}&offset={offset}"), owner)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
        if page == 0 {
            total = r.body["total"].as_u64().expect("total");
        } else {
            assert_eq!(r.body["total"].as_u64().unwrap_or(u64::MAX), total, "total stable across pages");
        }
        let page_ids = ids_of(&r.body);
        assert!(page_ids.len() <= limit as usize);
        ids.extend(page_ids);
        offset += limit as u64;
        if offset >= total {
            break;
        }
    }
    (ids, total)
}

async fn resolve_set(
    ctx: &TestCtx,
    owner: &Session,
    set_id: &str,
    rarity: u32,
    level: u32,
) -> Value {
    let r = ctx
        .send(
            "POST",
            "/api/catalog/sets/resolve",
            json!({"entity_id": set_id, "rarity": rarity, "equipment_level": level}),
            owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    r.body
}

fn attachment_payload(att: &Value, count: u32) -> Value {
    json!({
        "item_id": att["item_id"],
        "count": count,
        "entity_id": att["piece_entity_id"],
        "rarity": att["rarity"],
        "equipment_level": att["equipment_level"],
        "variant_label": att["display_name"],
    })
}

#[tokio::test]
async fn entities_list_paginates_motives_completely() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    for sort in ["name", "rarity", "id"] {
        let page0 = ctx
            .get(&format!("/api/catalog/entities?category=motives&limit=36&offset=0&sort={sort}"), &owner)
            .await;
        assert_eq!(page0.status, StatusCode::OK, "{}", page0.raw);
        assert_eq!(page0.body["total"], 74, "motives total");
        assert_eq!(page0.body["entities"].as_array().unwrap().len(), 36);
        assert_eq!(page0.body["has_more"], true);
        assert_eq!(page0.body["next_offset"], 36);

        let page1 = ctx
            .get(&format!("/api/catalog/entities?category=motives&limit=36&offset=36&sort={sort}"), &owner)
            .await;
        assert_eq!(page1.status, StatusCode::OK);
        assert_eq!(page1.body["entities"].as_array().unwrap().len(), 36);

        let page2 = ctx
            .get(&format!("/api/catalog/entities?category=motives&limit=36&offset=72&sort={sort}"), &owner)
            .await;
        assert_eq!(page2.status, StatusCode::OK);
        assert_eq!(page2.body["entities"].as_array().unwrap().len(), 2);
        assert_eq!(page2.body["has_more"], false);

        let mut paged: Vec<String> = Vec::new();
        paged.extend(ids_of(&page0.body));
        paged.extend(ids_of(&page1.body));
        paged.extend(ids_of(&page2.body));
        assert_eq!(paged.len(), 74, "union should cover every motive");
        let unique: std::collections::HashSet<&String> = paged.iter().collect();
        assert_eq!(unique.len(), 74, "no duplicate ids across pages");

        let (unpaged, unpaged_total) = collect_pages(
            &ctx,
            &owner,
            &format!("/api/catalog/entities?category=motives&sort={sort}"),
            200,
        )
        .await;
        assert_eq!(unpaged_total, 74);
        assert_eq!(paged, unpaged, "paged order equals unpaged order for sort={sort}");
    }
}

#[tokio::test]
async fn entities_list_search_and_relevance_paginate_deterministically() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let base = "/api/catalog/entities?q=e&sort=relevance";
    let first = ctx.get(&format!("{base}&limit=36&offset=0"), &owner).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.raw);
    let total = first.body["total"].as_u64().unwrap();
    assert!(total > 36, "expected a broad query to match more than one page, got {total}");
    assert_eq!(first.body["has_more"], true);
    let first_ids = ids_of(&first.body);

    let repeat = ctx.get(&format!("{base}&limit=36&offset=0"), &owner).await;
    assert_eq!(ids_of(&repeat.body), first_ids, "relevance ordering is deterministic");

    let (paged, paged_total) = collect_pages(&ctx, &owner, base, 36).await;
    assert_eq!(paged_total, total);
    assert_eq!(paged.len() as u64, total);
    let unique: std::collections::HashSet<&String> = paged.iter().collect();
    assert_eq!(unique.len() as u64, total);

    let (unpaged, _) = collect_pages(&ctx, &owner, base, 200).await;
    assert_eq!(paged, unpaged, "paged relevance order equals full relevance order");

    // Filtered pagination keeps stable totals and ordering.
    let filtered_base = "/api/catalog/entities?q=e&rarity=1&sort=relevance";
    let (filtered, filtered_total) = collect_pages(&ctx, &owner, filtered_base, 36).await;
    assert_eq!(filtered.len() as u64, filtered_total);
    let first_filtered = ctx
        .get(&format!("{filtered_base}&limit=36&offset=0"), &owner)
        .await;
    assert_eq!(first_filtered.body["total"].as_u64().unwrap(), filtered_total);
    assert_eq!(&filtered[..first_filtered.body["entities"].as_array().unwrap().len()], &ids_of(&first_filtered.body)[..]);
}

#[tokio::test]
async fn raw_id_partial_search_is_deterministic() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let mut seen: Option<String> = None;
    for _ in 0..6 {
        let r = ctx
            .get("/api/catalog/entities?q=7240506&limit=50&offset=0", &owner)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
        let mv = r.body["matched_variant"]
            .as_str()
            .unwrap_or_else(|| panic!("expected matched_variant, body: {}", r.raw))
            .to_string();
        if let Some(prev) = &seen {
            assert_eq!(prev, &mv, "partial raw-id resolution must be deterministic");
        } else {
            seen = Some(mv.clone());
        }
        assert_eq!(mv, "72405065", "shortest matching raw id wins");
        let entities = r.body["entities"].as_array().unwrap();
        let found = entities.iter().any(|e| {
            e["variants"]
                .as_array()
                .map(|vs| vs.iter().any(|v| v["item_id"].as_str() == Some(mv.as_str())))
                .unwrap_or(false)
        });
        assert!(found, "matched_variant must exist as a variant item_id in a response entity");
    }
}

#[tokio::test]
async fn raw_id_match_respects_category_and_rarity_filters() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    // 72100006 is an epiphany; asking for motives must not claim a raw match
    // that is absent from the filtered result set.
    let r = ctx
        .get("/api/catalog/entities?q=72100006&category=motives&limit=50&offset=0", &owner)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert_eq!(r.body["total"].as_u64(), Some(0), "body: {}", r.raw);
    assert!(r.body["matched_variant"].is_null(), "filtered-out raw match must not be reported: {}", r.raw);
    assert!(ids_of(&r.body).is_empty());

    // The same raw id without the category filter still resolves.
    let all = ctx
        .get("/api/catalog/entities?q=72100006&limit=50&offset=0", &owner)
        .await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.raw);
    assert_eq!(all.body["matched_variant"].as_str(), Some("72100006"));
    assert!(!ids_of(&all.body).is_empty());
}

#[tokio::test]
async fn entities_list_facets_are_accurate() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let all = ctx.get("/api/catalog/entities?limit=1", &owner).await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.raw);
    let total_all = all.body["total"].as_u64().unwrap();
    assert_eq!(all.body["counts_by_category"]["motives"], 74);
    assert_eq!(all.body["counts_by_category"][""], total_all);
    for r in 1..=5 {
        let key = r.to_string();
        let direct = ctx
            .get(&format!("/api/catalog/entities?rarity={r}&limit=1"), &owner)
            .await;
        assert_eq!(direct.body["total"].as_u64().unwrap(), all.body["counts_by_rarity"][&key].as_u64().unwrap());
    }

    let motives = ctx.get("/api/catalog/entities?category=motives&limit=1", &owner).await;
    assert_eq!(motives.body["total"], 74);
    assert_eq!(motives.body["counts_by_category"]["motives"], 74, "category counts ignore the category filter");

    let q_all = ctx.get("/api/catalog/entities?q=e&limit=1", &owner).await;
    let q_total = q_all.body["total"].as_u64().unwrap();
    assert_eq!(q_all.body["counts_by_category"][""], q_total);
    let q_motives = ctx
        .get("/api/catalog/entities?q=e&category=motives&limit=1", &owner)
        .await;
    let q_motives_total = q_motives.body["total"].as_u64().unwrap();
    assert_eq!(q_motives.body["counts_by_category"]["motives"], q_motives_total);
    assert_eq!(q_motives.body["counts_by_category"][""], q_total, "category facet still reports all matches under q");
    let q_rarity1 = ctx
        .get("/api/catalog/entities?q=e&rarity=1&limit=1", &owner)
        .await;
    assert_eq!(q_rarity1.body["total"].as_u64().unwrap(), q_all.body["counts_by_rarity"]["1"].as_u64().unwrap());
}

#[tokio::test]
async fn equipment_set_resolve_happy_and_rejections() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let data = staged_entities(&fx);
    let set = first_set(&data);
    let set_id = set["id"].as_str().unwrap();
    let piece_ids: Vec<String> = set["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let ok = resolve_set(&ctx, &owner, set_id, 1, 20).await;
    assert_eq!(ok["ok"], true, "{}", ok);
    assert_eq!(ok["complete"], true);
    let atts = ok["attachments"].as_array().unwrap();
    assert_eq!(atts.len(), 4);
    for att in atts {
        let pid = att["piece_entity_id"].as_str().unwrap();
        assert!(piece_ids.contains(&pid.to_string()), "attachment piece {pid} belongs to set");
        let piece = find_by_id(&data, pid);
        let item_id = att["item_id"].as_str().unwrap();
        let variant = piece["variants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["item_id"].as_str() == Some(item_id))
            .unwrap_or_else(|| panic!("item {item_id} is a variant of {pid}"));
        assert_eq!(variant["rarity"].as_u64(), Some(1));
        assert_eq!(variant["equipment_level"].as_u64(), Some(20));
        assert_eq!(variant["grantable"], true);
        assert!(att["display_name"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
        assert!(att.get("slot_label").is_some(), "slot_label key present");
        assert!(att.get("icon_url").is_some(), "icon_url key present");
    }

    let impossible = resolve_set(&ctx, &owner, set_id, 5, 17).await;
    assert_eq!(impossible["ok"], false);
    assert!(!impossible["errors"].as_array().unwrap().is_empty());
    assert_eq!(impossible["attachments"], json!([]));

    let ambiguous = ctx
        .send(
            "POST",
            "/api/catalog/sets/resolve",
            json!({"entity_id": set_id}),
            &owner,
        )
        .await;
    assert_eq!(ambiguous.status, StatusCode::OK);
    assert_eq!(ambiguous.body["ok"], false);
    assert_eq!(ambiguous.body["errors"].as_array().unwrap().len(), 4, "one ambiguity error per piece");
    assert_eq!(ambiguous.body["attachments"], json!([]));

    let piece = first_piece(&data);
    let non_set = resolve_set(&ctx, &owner, piece["id"].as_str().unwrap(), 1, 20).await;
    assert_eq!(non_set["ok"], false);
    assert!(non_set["errors"][0].as_str().unwrap().contains("not an implement set"));

    let unknown = resolve_set(&ctx, &owner, "implement-set:999999", 1, 20).await;
    assert_eq!(unknown["ok"], false);
    assert!(!unknown["errors"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn resolve_set_ignores_non_grantable_variants() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let mut data = staged_entities(&fx);
    let set = first_set(&data);
    let set_id = set["id"].as_str().unwrap().to_string();
    let piece_id = set["pieces"][0].as_str().unwrap().to_string();

    // Make the rarity-1 / level-20 variant of this piece non-grantable.
    {
        let entities = data["entities"].as_array_mut().unwrap();
        let piece = entities
            .iter_mut()
            .find(|e| e["id"].as_str() == Some(piece_id.as_str()))
            .unwrap();
        let mut changed = false;
        for v in piece["variants"].as_array_mut().unwrap() {
            if v["rarity"].as_u64() == Some(1) && v["equipment_level"].as_u64() == Some(20) {
                v["grantable"] = json!(false);
                changed = true;
            }
        }
        assert!(changed, "expected a rarity-1/level-20 variant on {piece_id}");
    }
    fx.write_json(&fx.data.join("blueprint").join("entities.json"), &data);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let rejected = resolve_set(&ctx, &owner, &set_id, 1, 20).await;
    assert_eq!(rejected["ok"], false, "non-grantable variant must not resolve: {}", rejected);
    assert_eq!(rejected["attachments"], json!([]));
    let errors = rejected["errors"].as_array().unwrap();
    assert!(errors.iter().any(|e| e.as_str().unwrap().contains(&piece_id)), "error names the affected piece");

    // A different authored combination for the same piece still resolves.
    let ok = resolve_set(&ctx, &owner, &set_id, 2, 20).await;
    assert_eq!(ok["ok"], true, "{}", ok);
    assert_eq!(ok["attachments"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn expanded_set_attachments_flow_through_sparrow_preview_and_send() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let data = staged_entities(&fx);
    let set = first_set(&data);
    let set_id = set["id"].as_str().unwrap().to_string();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let resolved = resolve_set(&ctx, &owner, &set_id, 1, 20).await;
    assert_eq!(resolved["ok"], true);
    let atts: Vec<Value> = resolved["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| attachment_payload(a, 2))
        .collect();
    assert_eq!(atts.len(), 4);

    let preview = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({
                "recipients": ["alice"],
                "subject": "Equipment set",
                "body": "Four pieces",
                "attachments": atts,
            }),
            &owner,
        )
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.raw);
    assert_eq!(preview.body["errors"], json!([]), "{}", preview.raw);
    let resolved_atts = preview.body["attachments_resolved"].as_array().unwrap();
    assert_eq!(resolved_atts.len(), 4);
    for (a, b) in atts.iter().zip(resolved_atts.iter()) {
        assert_eq!(b["item_id"], a["item_id"]);
        assert_eq!(b["count"], 2);
        assert_eq!(b["rarity"], a["rarity"]);
        assert_eq!(b["equipment_level"], a["equipment_level"]);
        assert_eq!(b["entity_id"], a["entity_id"]);
    }

    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice"],
                "subject": "Equipment set",
                "body": "Four pieces",
                "attachments": atts,
                "confirm": "SEND",
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    let mail_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("blueprint").join("mail.json")).unwrap()).unwrap();
    let mails = mail_file["mails"].as_array().unwrap();
    assert_eq!(mails.len(), 1);
    let stored = mails[0]["attachments"].as_array().unwrap();
    assert_eq!(stored.len(), 4);
    for (a, b) in atts.iter().zip(stored.iter()) {
        assert_eq!(b["item_id"], a["item_id"]);
        assert_eq!(b["count"], 2);
        assert_eq!(b["entity_id"], a["entity_id"]);
        assert_eq!(b["rarity"], a["rarity"]);
        assert_eq!(b["equipment_level"], a["equipment_level"]);
        assert_eq!(b["variant_label"], a["variant_label"]);
    }
    let deliveries: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("blueprint").join("mail_deliveries.json")).unwrap())
            .unwrap();
    let deliv_atts = deliveries["deliveries"][0]["attachments"].as_array().unwrap();
    assert_eq!(deliv_atts.len(), 4);
    for a in deliv_atts {
        assert_eq!(a["count"], 2);
    }
}

#[tokio::test]
async fn expanded_set_attachments_work_in_welcome_mail_and_enforce_limits() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let data = staged_entities(&fx);
    let set = first_set(&data);
    let set_id = set["id"].as_str().unwrap().to_string();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let resolved = resolve_set(&ctx, &owner, &set_id, 1, 20).await;
    assert_eq!(resolved["ok"], true);
    let atts: Vec<Value> = resolved["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| attachment_payload(a, 2))
        .collect();

    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({
                "sender": "Steward",
                "subject": "Welcome set",
                "body": "Four pieces",
                "attachments": atts,
            }),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    let draft_resolved = draft.body["preview"]["attachments_resolved"].as_array().unwrap();
    assert_eq!(draft_resolved.len(), 4);
    for a in draft_resolved {
        assert_eq!(a["count"], 2);
    }

    let activate = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm": "ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(activate.status, StatusCode::OK, "{}", activate.raw);
    assert_eq!(activate.body["state"]["active"]["revision"], 1);

    let test = ctx
        .send(
            "POST",
            "/api/mail/welcome/test",
            json!({"account": "alice", "confirm": "SEND TEST WELCOME MAIL", "source": "active"}),
            &owner,
        )
        .await;
    assert_eq!(test.status, StatusCode::OK, "{}", test.raw);
    let mail_file: Value =
        serde_json::from_slice(&fs::read(ctx.fixture.data.join("blueprint").join("mail.json")).unwrap()).unwrap();
    assert_eq!(mail_file["mails"][0]["attachments"].as_array().unwrap().len(), 4);

    // 21 attachments are rejected before per-item validation.
    let mut too_many: Vec<Value> = Vec::new();
    for _ in 0..5 {
        too_many.extend(atts.iter().cloned());
    }
    too_many.push(json!({"item_id": "1", "count": 1}));
    assert_eq!(too_many.len(), 21);
    let cap = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender": "Steward", "subject": "Too many", "body": "x", "attachments": too_many}),
            &owner,
        )
        .await;
    assert_eq!(cap.status, StatusCode::BAD_REQUEST, "{}", cap.raw);
    assert!(cap.raw.contains("at most 20 attachments"));

    // Duplicate item ids are rejected.
    let mut duplicate = atts.clone();
    duplicate.push(atts[0].clone());
    let dup = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender": "Steward", "subject": "Duplicate", "body": "x", "attachments": duplicate}),
            &owner,
        )
        .await;
    assert_eq!(dup.status, StatusCode::BAD_REQUEST, "{}", dup.raw);
    assert!(dup.raw.contains("duplicate attachment item"));
}

#[tokio::test]
async fn set_attachment_tampering_and_partial_sets_behave_as_documented() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let data = staged_entities(&fx);
    let set = first_set(&data);
    let set_id = set["id"].as_str().unwrap().to_string();
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let resolved = resolve_set(&ctx, &owner, &set_id, 1, 20).await;
    let raw_atts: Vec<Value> = resolved["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| attachment_payload(a, 2))
        .collect();

    // Rarity mismatch on one expanded piece.
    let mut wrong_rarity = raw_atts.clone();
    wrong_rarity[0]["rarity"] = json!(2);
    let r = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients": ["alice"], "subject": "Tamper", "body": "x", "attachments": wrong_rarity}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert!(
        r.body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e.as_str().unwrap().contains("does not match variant")),
        "{}",
        r.raw
    );

    // Entity mismatch on one expanded piece.
    let first_att_entity = raw_atts[0]["entity_id"].as_str().unwrap().to_string();
    let other_piece = data["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "implement_piece" && e["id"].as_str() != Some(first_att_entity.as_str()))
        .cloned()
        .expect("expected another implement piece");
    let mut wrong_entity = raw_atts.clone();
    wrong_entity[0]["entity_id"] = json!(other_piece["id"]);
    let r = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients": ["alice"], "subject": "Tamper", "body": "x", "attachments": wrong_entity}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert!(
        r.body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e.as_str().unwrap().contains("does not belong to selected entity")),
        "{}",
        r.raw
    );

    // Out-of-range quantity.
    let mut bad_count = raw_atts.clone();
    bad_count[0]["count"] = json!(100000);
    let r = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients": ["alice"], "subject": "Tamper", "body": "x", "attachments": bad_count}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert!(
        r.body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e.as_str().unwrap().contains("1..=9999")),
        "{}",
        r.raw
    );

    // Three of four pieces behave as ordinary individual attachments.
    let partial: Vec<Value> = raw_atts.iter().take(3).cloned().collect();
    let r = ctx
        .send(
            "POST",
            "/api/mail/preview",
            json!({"recipients": ["alice"], "subject": "Partial", "body": "x", "attachments": partial}),
            &owner,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    assert_eq!(r.body["errors"], json!([]), "{}", r.raw);
    assert_eq!(r.body["attachments_resolved"].as_array().unwrap().len(), 3);
}

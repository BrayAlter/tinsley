//! Regression coverage for the final bugfix pass: centralized description
//! resolver, equipment set artwork/effect presentation and consistency.

mod common;

use axum::http::StatusCode;
use common::Fixture;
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

#[tokio::test]
async fn cinderella_level60_resolves_consistently_and_rejects_incompatible_fallback() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let lv1 = ctx.get("/api/catalog/raw/72500017", &owner).await;
    assert_eq!(lv1.status, StatusCode::OK, "{}", lv1.raw);
    let lv60 = ctx.get("/api/catalog/raw/72805175", &owner).await;
    assert_eq!(lv60.status, StatusCode::OK, "{}", lv60.raw);

    let t1 = lv1.body["raw"]["description_resolved"].as_str().unwrap_or("");
    let t60 = lv60.body["raw"]["description_resolved"].as_str().unwrap_or("");
    assert!(t1.contains("15s") && t1.contains("24%"), "lv1={t1}");
    assert_eq!(t1, t60, "same epiphany template must resolve identically");
    assert!(!t60.contains("80%s") && !t60.contains("%%"), "malformed unit leaked: {t60}");
    assert_eq!(lv60.body["raw"]["description_status"], "resolved");
    assert_eq!(lv60.body["raw"]["description_params_source"], "sibling_consensus");
    assert_eq!(lv60.body["raw"]["description_params"], serde_json::json!(["15", "24"]));
    assert_eq!(
        lv60.body["raw"]["description_resolution"]["fallback_rejected"]["params"],
        serde_json::json!(["80%", "100%", "1%", "0.8%", "40%", "4"])
    );
    assert!(lv60.body["raw"]["description_template"].is_null());
    assert!(lv60.body["raw"]["description"]
        .as_str()
        .unwrap_or("")
        .contains("Miracle Fade"));

    // Header/detail entity: all variants resolve the same effect text.
    let entity = ctx
        .get("/api/catalog/entities/epiphany:728051751", &owner)
        .await;
    assert_eq!(entity.status, StatusCode::OK, "{}", entity.raw);
    let variants = entity.body["variants"].as_array().unwrap();
    for v in variants {
        let text = v["description_resolved"].as_str().unwrap_or("");
        assert!(text.contains("15s") && text.contains("24%"), "variant {:?} => {text}", v["item_id"]);
        assert!(!text.contains("%s") && !text.contains("%%"), "variant {:?} malformed", v["item_id"]);
    }
}

#[tokio::test]
async fn seance_whispers_effect_and_artwork_stay_consistent() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let set = ctx
        .get("/api/catalog/entities/implement-set:12", &owner)
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.raw);
    assert_eq!(set.body["display_name"], "Séance Whispers");
    let summary = set.body["summary"].as_str().unwrap_or("");
    assert!(summary.contains("125%") && summary.contains("20.2%") && summary.contains("50s"), "{summary}");
    assert!(!summary.contains("28.8"), "set summary must follow equipped member consensus: {summary}");
    let effect = &set.body["set_effect"];
    assert_eq!(effect["status"], "resolved");
    assert_eq!(effect["params"], serde_json::json!(["125", "20.2", "50"]));
    assert_eq!(effect["source"], "member_equipment_variant_consensus");
    let conflicts = effect["conflicts"].as_array().unwrap();
    assert!(conflicts.iter().any(|c| c["item_id"] == "72000012"
        && c["params"] == serde_json::json!(["125", "28.8", "50"])));
    assert!(conflicts.iter().any(|c| c["item_id"] == "72600012"));
    assert!(conflicts.iter().any(|c| c["item_id"] == "72700012"));
    assert!(conflicts.iter().any(|c| c["item_id"] == "72800012"));

    // Artwork representation is composed from verified member equipment, not book showcase art.
    assert_eq!(set.body["icon"], "T_ItemLarge_Equipment_71201121.png");
    assert_ne!(set.body["icon"], "icon_equipment_72605125.png");
    let members = set.body["member_artwork"].as_array().unwrap();
    assert_eq!(members.len(), 4);
    let names: Vec<&str> = members.iter().filter_map(|m| m["name"].as_str()).collect();
    assert_eq!(
        names,
        vec![
            "\"Save Me!\"",
            "\"Where... Am I...?\"",
            "\"Judgement Awaits.\"",
            "\"Forgive Me...\""
        ]
    );
    for m in members {
        let icon = m["icon"].as_str().unwrap_or("");
        assert!(icon.starts_with("T_ItemLarge_Equipment_7120112"), "unexpected member icon {icon}");
        assert_eq!(m["icon_resolution"], "exact");
    }
    assert_eq!(set.body["rarity_range"], serde_json::json!([1, 5]));

    // The exact piece description in Sparrow/selector agrees with the set-level 4-piece bonus.
    let piece = ctx.get("/api/catalog/raw/71705124", &owner).await;
    assert_eq!(piece.status, StatusCode::OK, "{}", piece.raw);
    let pt = piece.body["raw"]["description_resolved"].as_str().unwrap_or("");
    assert!(pt.contains("20.2%") && pt.contains("125%") && pt.contains("50s"), "{pt}");
    assert!(!pt.contains("28.8"), "{pt}");
    let piece_entity = ctx
        .get("/api/catalog/entities/implement-piece:12:4", &owner)
        .await;
    assert_eq!(piece_entity.status, StatusCode::OK, "{}", piece_entity.raw);
    let v = piece_entity.body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["item_id"] == "71705124")
        .unwrap();
    assert_eq!(v["description_resolved"].as_str().unwrap_or(""), pt);
}

#[tokio::test]
async fn localization_pluralization_and_unresolved_labeling() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;

    let elite = ctx.get("/api/catalog/raw/71201081", &owner).await;
    assert_eq!(elite.status, StatusCode::OK, "{}", elite.raw);
    let text = elite.body["raw"]["description_resolved"].as_str().unwrap_or("");
    assert!(text.contains("1 stack of Lightning"), "{text}");
    assert!(!text.contains("plural("), "{text}");

    // A template whose second parameter is >1 must pick the plural form.
    let many = ctx.get("/api/catalog/raw/72000009", &owner).await;
    assert_eq!(many.status, StatusCode::OK, "{}", many.raw);
    let mtext = many.body["raw"]["description_resolved"].as_str().unwrap_or("");
    assert!(!mtext.contains("plural(") && !mtext.contains("|"), "{mtext}");

    // Incompatible authored params are explicitly unresolved, never displayed as malformed prose.
    let bad = ctx.get("/api/catalog/raw/21501011", &owner).await;
    assert_eq!(bad.status, StatusCode::OK, "{}", bad.raw);
    assert_eq!(bad.body["raw"]["description_status"], "invalid_params");
    assert!(bad.body["raw"]["description_resolved"].is_null());
    assert!(bad.body["raw"]["description"].as_str().unwrap_or("").contains("{2}s"));
    assert!(bad.body["raw"]["description_fallback_rejected"].is_null());
}

#[tokio::test]
async fn set_catalog_entities_carry_member_artwork() {
    let fx = Fixture::new();
    stage_entities(&fx);
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let r = ctx
        .get("/api/catalog/entities?category=implements&kind=implement_set&limit=50", &owner)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.raw);
    let sets = r.body["entities"].as_array().unwrap();
    assert_eq!(sets.len(), 16);
    for set in sets {
        let members = set["member_artwork"].as_array().unwrap_or_else(|| panic!("set missing member_artwork: {}", set["id"]));
        assert_eq!(members.len(), 4, "set {}", set["id"]);
        let icon = set["icon"].as_str().unwrap_or("");
        assert!(!icon.starts_with("icon_equipment_"), "set {} still uses unrelated showcase art {icon}", set["id"]);
        assert!(set["rarity_range"].as_array().map(|a| a.len()) == Some(2), "set {} missing rarity range", set["id"]);
    }
    let meta = ctx.get("/api/catalog/raw", &owner).await;
    assert_eq!(meta.status, StatusCode::OK, "{}", meta.raw);
    assert_eq!(meta.body["corrections"].as_array().unwrap().len(), 22);
    assert_eq!(meta.body["set_artwork_corrections"].as_array().unwrap().len(), 16);
    assert_eq!(meta.body["set_artwork_corrections_count"], 16);
}

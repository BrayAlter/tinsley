//! G4-S02-007: motive/equipment resolution and 64-bit identifier precision
//! regression tests (identifiers above JavaScript Number.MAX_SAFE_INTEGER).

mod common;

use axum::http::StatusCode;
use common::Fixture;
use serde_json::json;
use std::fs;

const MOTIVE_ID_A: &str = "9007199254740993";
const EQUIP_ID_A: &str = "9007199254740995";
// True JavaScript Number collision pair: both round to 9007199254740996.
const COLLISION_ID_A: &str = "9007199254740995";
const COLLISION_ID_B: &str = "9007199254740997";

#[tokio::test]
async fn dossier_resolves_motive_and_equipment_without_precision_loss() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;

    let d = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(d.status, StatusCode::OK, "{}", d.raw);

    // Raw opaque IDs are exact decimal strings and remain distinct; the true
    // JavaScript collision pair 9007199254740995/9007199254740997 is also
    // exercised separately below in file and PostgreSQL modes.
    assert_eq!(d.body["uid"], "12345");
    assert_eq!(d.body["map_id"], "100001001001");
    let ch = &d.body["characters"][0];
    assert_eq!(ch["inst_id"], "1234001001");
    assert_eq!(ch["character_id"], "1001");
    assert_eq!(ch["motive_uniq_id"], MOTIVE_ID_A);
    assert_ne!(MOTIVE_ID_A, EQUIP_ID_A);

    // Motive reference resolved through prog.motives + catalog name/rarity/level.
    let motive = &ch["motive"];
    assert_eq!(motive["status"], "equipped");
    assert_eq!(motive["uniq_id"], MOTIVE_ID_A);
    assert_eq!(motive["kind"], "motive");
    assert_eq!(motive["item_id"], "12053003");
    assert_eq!(motive["name"], "Test Motive Stone");
    assert_eq!(motive["level"], 20);
    assert_eq!(motive["rarity"], 5);
    assert_eq!(motive["verified"], true);
    assert_eq!(motive["resolved"], true);
    assert_eq!(motive["source"], "prog_*.json motives/equipment");
    assert_eq!(motive["metadata"]["level_source"], "unique_item.data.level");
    assert_eq!(motive["metadata"]["rarity_source"], "catalog.rarity");
    assert_eq!(motive["metadata"]["catalog_item_found"], true);

    // Equipment owned by this character resolves separately with its own exact ID.
    let equipment = ch["equipment"].as_array().expect("equipment array");
    assert_eq!(equipment.len(), 1);
    let eq = &equipment[0];
    assert_eq!(eq["status"], "equipped");
    assert_eq!(eq["uniq_id"], EQUIP_ID_A);
    assert_eq!(eq["kind"], "equipment");
    assert_eq!(eq["item_id"], "72205015");
    assert_eq!(eq["name"], "Test Equipment Blade");
    assert_eq!(eq["rarity"], 4);
    assert_eq!(eq["verified"], true);
    assert_eq!(eq["metadata"]["owner_uid"], "1234001001");

    // Catalog item and roster references stay exact strings as well.
    assert_eq!(d.body["roster"], json!(["1001"]));
    assert_eq!(d.body["inventory"][0]["item_id"], "5001");
    assert_eq!(d.body["team"]["members"][0]["inst_id"], "1234001001");
    assert_eq!(d.body["team"]["members"][0]["character_id"], "1001");
    assert_eq!(d.body["team"]["members"][0]["gems"][0]["item_id"], "5001");
}

#[tokio::test]
async fn empty_motive_reference_is_not_equipped() {
    let fx = Fixture::new();
    let prog_path = fx.data.join("prog_alice.json");
    let mut prog: serde_json::Value =
        serde_json::from_slice(&fs::read(&prog_path).unwrap()).unwrap();
    prog["chars"]["1234001001"]["motive_uniq_id"] = json!(0);
    fs::write(&prog_path, serde_json::to_vec_pretty(&prog).unwrap()).unwrap();

    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let d = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(d.status, StatusCode::OK, "{}", d.raw);
    let ch = &d.body["characters"][0];
    assert_eq!(ch["motive_uniq_id"], "0");
    assert_eq!(ch["motive"]["status"], "not_equipped");
    assert_eq!(ch["motive"]["resolved"], false);
    assert_eq!(ch["motive"]["verified"], false);
    assert_eq!(ch["motive"]["uniq_id"], serde_json::Value::Null);
    assert_eq!(ch["motive"]["name"], serde_json::Value::Null);
    // Equipment still resolves independently.
    assert_eq!(ch["equipment"][0]["uniq_id"], EQUIP_ID_A);
}

#[tokio::test]
async fn equipment_only_collision_for_motive_reference_is_unresolved_in_dossier() {
    let fx = Fixture::new();
    let prog_path = fx.data.join("prog_alice.json");
    let mut prog: serde_json::Value =
        serde_json::from_slice(&fs::read(&prog_path).unwrap()).unwrap();
    // Point the motive reference at the equipment-only unique ID owned by this
    // character. The resolver must not fall back across kinds or verify it.
    prog["chars"]["1234001001"]["motive_uniq_id"] =
        json!(COLLISION_ID_A.parse::<u64>().unwrap());
    fs::write(&prog_path, serde_json::to_vec_pretty(&prog).unwrap()).unwrap();

    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let d = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(d.status, StatusCode::OK, "{}", d.raw);
    let ch = &d.body["characters"][0];
    assert_eq!(ch["motive_uniq_id"], COLLISION_ID_A);
    assert_eq!(ch["motive"]["status"], "unresolved");
    assert_eq!(ch["motive"]["verified"], false);
    assert_eq!(ch["motive"]["resolved"], false);
    assert_eq!(ch["motive"]["name"], serde_json::Value::Null);
    let reason = ch["motive"]["metadata"]["reason"].as_str().unwrap_or("");
    assert!(reason.contains("kind mismatch"), "reason was {reason:?}");
    assert!(reason.contains("equipment"), "reason was {reason:?}");
    // Equipment listing still resolves the real equipment item.
    assert_eq!(ch["equipment"][0]["uniq_id"], COLLISION_ID_A);
    assert_eq!(ch["equipment"][0]["name"], "Test Equipment Blade");
    assert_eq!(ch["equipment"][0]["verified"], true);
}

#[tokio::test]
async fn conflicting_motive_owner_record_is_unresolved_in_dossier() {
    let fx = Fixture::new();
    let prog_path = fx.data.join("prog_alice.json");
    let mut prog: serde_json::Value =
        serde_json::from_slice(&fs::read(&prog_path).unwrap()).unwrap();
    // The motive instance exists and its catalog row resolves, but it is owned
    // by a different character instance than the referencing character.
    prog["motives"][MOTIVE_ID_A]["owner"] = json!(1234001002u64);
    fs::write(&prog_path, serde_json::to_vec_pretty(&prog).unwrap()).unwrap();

    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let d = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(d.status, StatusCode::OK, "{}", d.raw);
    let ch = &d.body["characters"][0];
    assert_eq!(ch["motive_uniq_id"], MOTIVE_ID_A);
    assert_eq!(ch["motive"]["status"], "unresolved");
    assert_eq!(ch["motive"]["verified"], false);
    assert_eq!(ch["motive"]["resolved"], false);
    assert_eq!(ch["motive"]["name"], serde_json::Value::Null);
    let reason = ch["motive"]["metadata"]["reason"].as_str().unwrap_or("");
    assert!(reason.contains("conflicting ownership"), "reason was {reason:?}");
    // Equipment ownership is independent and still resolves.
    assert_eq!(ch["equipment"][0]["uniq_id"], EQUIP_ID_A);
    assert_eq!(ch["equipment"][0]["verified"], true);
}

#[tokio::test]
async fn distinct_ids_above_max_safe_integer_do_not_collide_across_endpoints() {
    let fx = Fixture::new();
    // Add a second character owning a distinct equipment identifier and point
    // its motive at a distinct equipment/motive ID above MAX_SAFE_INTEGER.
    let prog_path = fx.data.join("prog_alice.json");
    let mut prog: serde_json::Value =
        serde_json::from_slice(&fs::read(&prog_path).unwrap()).unwrap();
    prog["chars"]["1234001002"] = json!({
        "level": 5,
        "exp": 0,
        "break_level": 0,
        "claimed_break_lvs": [],
        "motive_uniq_id": 9007199254740995u64,
        "skin_id": 0
    });
    prog["motives"]["9007199254740995"] = json!({
        "uniq_id": 9007199254740995u64,
        "motive_id": 12053003,
        "level": 9,
        "exp": 0,
        "refine": 1,
        "break_level": 0,
        "lock_state": false,
        "claim_time": 0,
        "skin_id": 0,
        "owner": 1234001002u64
    });
    prog["equipment"]["9007199254740997"] = json!({
        "uid": 9007199254740997u64,
        "tid": 72205015,
        "owner_uid": 1234001002u64,
        "is_lock": false,
        "refine": [0, 0, 0],
        "enchant_slots": [],
        "enchant_candidate": 0,
        "total_enchant": 0
    });
    fs::write(&prog_path, serde_json::to_vec_pretty(&prog).unwrap()).unwrap();

    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let d = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(d.status, StatusCode::OK, "{}", d.raw);

    let chars = d.body["characters"].as_array().unwrap();
    let first = chars.iter().find(|c| c["inst_id"] == "1234001001").unwrap();
    let second = chars.iter().find(|c| c["inst_id"] == "1234001002").unwrap();

    assert_eq!(first["motive"]["uniq_id"], "9007199254740993");
    assert_eq!(first["motive"]["level"], 20);
    assert_eq!(first["equipment"][0]["uniq_id"], "9007199254740995");

    assert_eq!(second["motive"]["uniq_id"], "9007199254740995");
    assert_eq!(second["motive"]["level"], 9);
    assert_eq!(second["equipment"][0]["uniq_id"], "9007199254740997");

    // All identifiers remain exact decimal strings, never JS-rounded numbers.
    assert!(first["motive_uniq_id"].is_string());
    assert!(second["motive_uniq_id"].is_string());
    assert!(first["motive"]["uniq_id"].is_string());
    assert!(second["equipment"][0]["uniq_id"].is_string());
    assert_ne!(first["motive"]["uniq_id"], second["motive"]["uniq_id"]);
    assert_ne!(first["equipment"][0]["uniq_id"], second["equipment"][0]["uniq_id"]);
    // The second character carries a true JS collision pair as exact strings.
    assert_eq!(second["motive"]["uniq_id"], COLLISION_ID_A);
    assert_eq!(second["equipment"][0]["uniq_id"], COLLISION_ID_B);
    assert_ne!(second["motive"]["uniq_id"], second["equipment"][0]["uniq_id"]);
    assert_eq!(second["motive"]["status"], "equipped");
    assert_eq!(second["motive"]["verified"], true);
    assert_eq!(second["equipment"][0]["status"], "equipped");
    assert_eq!(second["equipment"][0]["verified"], true);
}

#[test]
fn stringify_id_fields_converts_nested_64bit_ids_exactly() {
    use tinsley_blueprint::util::{
        json_value_id_string, stringify_id_fields,
    };
    let raw = json!({
        "owner_uid": 9007199254740993u64,
        "uniq_id": 8000000000000000022i64,
        "item_id": 12053003,
        "refine": [1, 2, 0],
        "nested": {"tid": 72205015u64, "label": "kept"},
        "owner": 9007199254740995u64
    });
    let sanitized = stringify_id_fields(&raw);
    assert_eq!(sanitized["owner_uid"], "9007199254740993");
    assert_eq!(sanitized["uniq_id"], "8000000000000000022");
    assert_eq!(sanitized["item_id"], "12053003");
    assert_eq!(sanitized["nested"]["tid"], "72205015");
    assert_eq!(sanitized["nested"]["label"], "kept");
    assert_eq!(sanitized["owner"], "9007199254740995");
    assert_eq!(sanitized["refine"], json!([1, 2, 0]));

    // Round-trip through text preserves both distinct values exactly.
    let text = serde_json::to_string(&sanitized).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        json_value_id_string(&parsed["owner_uid"]).as_deref(),
        Some("9007199254740993")
    );
    assert_eq!(
        json_value_id_string(&parsed["owner"]).as_deref(),
        Some("9007199254740995")
    );
    assert_ne!(parsed["owner_uid"], parsed["owner"]);
}

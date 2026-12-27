//! Semantic metadata resolution tests against the real local authored tables
//! and the tester5 save (read-only; no production save is modified).

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use tinsley_blueprint::catalog::load_catalog;
use tinsley_blueprint::config::Config;
use tinsley_blueprint::data;
use tinsley_blueprint::metadata::Metadata;
use tinsley_blueprint::semantic;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repo root")
}

fn temp_bp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "tinsley-semantic-{tag}-{}-{}",
        std::process::id(),
        tinsley_blueprint::util::now_ms()
    ));
    let _ = fs::create_dir_all(&p);
    p
}

#[test]
fn authored_metadata_resolves_quest_currency_and_location() {
    let root = repo_root();
    let data_dir = root.join("data");
    let bp = temp_bp("resolve");
    let cfg = Config::test(
        &data_dir,
        &bp,
        &root.join("crates/tinsley-blueprint/web/dist"),
        &root,
    );
    let meta = Metadata::load(&cfg);
    assert!(meta.loaded, "metadata.json should load from data/blueprint");
    assert_eq!(meta.schema, 1);

    // Quest names/categories from c_tasktaskuitable + c_tasktypeuitable.
    let q = meta.quest("41012").expect("quest 41012");
    assert_eq!(
        q.name.as_deref(),
        Some("The First Step to Becoming an Acquaintance")
    );
    assert_eq!(q.category.as_deref(), Some("Business Expansion"));
    assert_eq!(meta.quest("31017").and_then(|q| q.name.as_deref()), Some("Doctor's Orders"));
    assert_eq!(
        meta.quest("22125").and_then(|q| q.name.as_deref()),
        Some("Where's Kaboom?")
    );
    assert!(meta.quest("22125").map(|q| q.hidden).unwrap_or(false));
    // POI quest row resolved through c_tasktaskuitable_poi.
    assert_eq!(
        meta.quest("9009").and_then(|q| q.name.as_deref()),
        Some("Grid Shutdown")
    );
    // Unresolved row keeps technical fallback, no fabricated name.
    let unresolved = meta.quest("99971").expect("row exists");
    assert!(unresolved.name.is_none());
    assert_eq!(meta.quest_display("99971"), "Quest #99971");

    // Currency mapping uses c_moneytable + p_moneytable (not ID guessing).
    assert_eq!(meta.currency_name("1"), Some("Ounce"));
    assert_eq!(meta.currency_name("3"), Some("Reactor Crystal"));
    assert_eq!(meta.currency_name("7"), Some("Mind Shard"));
    assert_eq!(meta.currency_name("16"), Some("Mind Grain"));
    assert_eq!(meta.currency_name("17"), Some("Antique Coin"));
    assert_eq!(meta.currency("3").and_then(|c| c.item_id), Some(770002));
    assert_eq!(meta.currency("17").and_then(|c| c.item_id), Some(21100008));
    // Money types whose localization is absent remain explicitly unresolved.
    assert!(meta.currency("8").and_then(|c| c.name.as_deref()).is_none());
    assert_eq!(meta.currency_display("8"), "Money type 8");

    // Map 100001001001 resolves through p_mapdatatable -> region/subregion.
    assert_eq!(meta.map_name("100001001001"), Some("Riverside, Morgue Street"));
    assert_eq!(
        meta.map("100001001001").and_then(|m| m.kind.as_deref()),
        Some("world")
    );
    assert_eq!(
        meta.map("205001001001").and_then(|m| m.kind_label()),
        Some("Dungeon instance")
    );

    // Terminology verified from c_en.
    assert_eq!(meta.terminology_label("team_level", "Level"), "Reputation Level");
    assert_eq!(meta.terminology_label("stamina", "Stamina"), "Vitality");

    // Coverage report records remaining gaps rather than inventing names.
    let cov = &meta.coverage;
    assert_eq!(cov["tasks_json_total"], 910);
    assert_eq!(cov["currencies_total"], 14);
    assert_eq!(cov["currencies_with_name"], 9);
    assert_eq!(cov["maps_total"], 186);
    assert!(cov["quests_with_name"].as_u64().unwrap_or(0) >= 600);
    assert!(cov["steps_with_objective_text"].as_u64().unwrap_or(0) >= 3000);
    let _ = fs::remove_dir_all(&bp);
}

#[test]
fn tester5_progress_is_classified_without_calling_completed_quest_active() {
    let root = repo_root();
    let data_dir = root.join("data");
    let progress: Value = fs::read_to_string(data_dir.join("progress_tester5.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .expect("progress_tester5.json fixture");
    let prog: Value = fs::read_to_string(data_dir.join("prog_tester5.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .expect("prog_tester5.json fixture");
    let bp = temp_bp("tester5");
    let cfg = Config::test(
        &data_dir,
        &bp,
        &root.join("crates/tinsley-blueprint/web/dist"),
        &root,
    );
    let meta = Metadata::load(&cfg);
    let tasks = data::load_tasks(&data_dir);
    let resolved = semantic::resolve_player_quests(&meta, tasks.as_ref(), Some(&progress), Some(&prog));

    // Main cursor 41012 is in `finished`; it must be completed, never active.
    assert_eq!(resolved.main["task_id"], 41012);
    assert_eq!(resolved.main["status"], "completed");
    assert_eq!(
        resolved.main["display_name"],
        "The First Step to Becoming an Acquaintance"
    );
    assert_eq!(resolved.main["category"], "Business Expansion");
    assert!(resolved.completed.contains(&41012));
    assert!(resolved.completed.contains(&99988));

    // Active tracked quest resolves its objective from POI/main action UI.
    let doctor = resolved
        .tracked
        .iter()
        .find(|q| q["task_id"] == 31017)
        .expect("tracked 31017");
    assert_eq!(doctor["status"], "active");
    assert_eq!(doctor["name"], "Doctor's Orders");
    assert_eq!(doctor["objective"], "Go to The Corner Clinic");
    assert_eq!(doctor["category"], "Anecdote Quest");

    let reputation = resolved
        .tracked
        .iter()
        .find(|q| q["task_id"] == 99991)
        .expect("tracked 99991");
    assert_eq!(reputation["status"], "active");
    let objs = reputation["objectives"].as_array().expect("objectives");
    assert!(objs.iter().any(|o| o == "Increase Reputation to Lv. 26"));
    assert!(objs.iter().any(|o| o == "Complete Mental Breakthrough"));

    // Completed tracked tasks stay present with a completed status.
    let done = resolved
        .tracked
        .iter()
        .find(|q| q["task_id"] == 99988)
        .expect("tracked 99988");
    assert_eq!(done["status"], "completed");

    // An active POI side task resolves its authored name and objective.
    let poi = resolved
        .active_side_tasks
        .iter()
        .find(|q| q["task_id"] == 11111803)
        .expect("active POI 11111803");
    assert_eq!(poi["name"], "Lighting Recalibration");
    assert_eq!(poi["kind"], "poi");
    assert!(poi["objective"]
        .as_str()
        .unwrap_or("")
        .contains("Fresnel Reactor"));

    // Active quests never include the completed main cursor.
    assert!(!resolved
        .active_quests
        .iter()
        .any(|q| q["task_id"] == 41012));

    // Wallet resolution uses verified currency names and catalog icons.
    let catalog = load_catalog(&cfg);
    let wallet = semantic::resolve_wallet(&meta, Some(&prog), Some(&progress), Some(&catalog));
    let ounce = wallet.iter().find(|w| w["money_type"] == 1).unwrap();
    assert_eq!(ounce["display_name"], "Ounce");
    assert_eq!(ounce["item_id"], 1);
    assert_eq!(ounce["amount"], 389510);
    assert!(ounce["icon_url"].as_str().unwrap_or("").starts_with("/api/catalog/assets/"));
    let antique = wallet.iter().find(|w| w["money_type"] == 17).unwrap();
    assert_eq!(antique["display_name"], "Antique Coin");
    assert_eq!(antique["amount"], 17480);
    assert_eq!(wallet.len(), 5);

    let loc = semantic::resolve_location(&meta, 100001001001);
    assert_eq!(loc["name"], "Riverside, Morgue Street");
    assert_eq!(loc["kind_label"], "World map");

    // Caller can fall back without fabricating a name for unresolved quests.
    let unknown = semantic::resolve_quest(&meta, tasks.as_ref(), 11415103, 0, "active");
    assert_eq!(unknown["resolved"], false);
    assert_eq!(unknown["display_name"], "Quest #11415103");

    let _ = fs::remove_dir_all(&bp);
}

#[test]
fn account_classification_is_explicit_and_heuristic() {
    use tinsley_blueprint::api_players::classify_account;
    assert_eq!(classify_account("tester5").0, "tester");
    assert_eq!(classify_account("tester").0, "tester");
    assert_eq!(classify_account("qaud042803483265").0, "synthetic");
    assert_eq!(classify_account("itestach100840").0, "synthetic");
    assert_eq!(classify_account("a").0, "unknown");
    assert_eq!(classify_account("brian").0, "player");
    let (_, basis) = classify_account("brian");
    assert!(basis.starts_with("Heuristic:"));
    assert!(!basis.contains("basis prefix"));
}

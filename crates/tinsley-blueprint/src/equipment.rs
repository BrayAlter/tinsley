//! Read-only resolution of character motive/equipment references into readable
//! catalog-backed metadata. This module never mutates persisted saves or
//! database rows; it only joins unique item references with the local catalog.

use crate::catalog::Catalog;
use crate::util::json_value_id_string;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const DB_UNIQUE_ITEM_SOURCE: &str = "game.v_player_unique_items";
pub const FILE_UNIQUE_ITEM_SOURCE: &str = "prog_*.json motives/equipment";

fn data_string(data: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = data.get(*key) {
            if let Some(s) = json_value_id_string(v) {
                if s != "0" {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn entry_id(entry: &Value, key: &str) -> Option<String> {
    entry.get(key).and_then(json_value_id_string)
}

fn entry_owner_id(entry: &Value) -> Option<String> {
    let data = entry.get("data").unwrap_or(&Value::Null);
    data_string(data, &["owner_uid", "owner", "inst_id"])
}

/// Build a unified unique-item list from a file-mode progression document
/// (`motives` / `equipment` maps keyed by exact decimal unique IDs).
pub fn unique_items_from_prog(prog: Option<&Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(prog) = prog else {
        return out;
    };
    for (kind, field) in [("motive", "motives"), ("equipment", "equipment")] {
        let Some(map) = prog.get(field).and_then(|v| v.as_object()) else {
            continue;
        };
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        for key in keys {
            let data = map.get(key).cloned().unwrap_or_else(|| json!({}));
            let item_id = if kind == "motive" {
                data_string(&data, &["motive_id", "item_id", "tid"])
            } else {
                data_string(&data, &["tid", "item_id", "motive_id"])
            };
            let owner = data_string(&data, &["owner_uid", "owner"]);
            out.push(json!({
                "kind": kind,
                "uniq_id": key.trim(),
                "item_id": item_id.unwrap_or_else(|| "0".to_string()),
                "owner_uid": owner,
                "data": data,
            }));
        }
    }
    out
}

fn catalog_item<'a>(catalog: &'a Catalog, item_id: &str) -> Option<&'a crate::catalog::CatalogItem> {
    catalog.by_id.get(item_id).map(|i| &catalog.items[*i])
}

fn expected_catalog_category(kind: &str) -> Option<&'static str> {
    match kind {
        "motive" => Some("motives"),
        "equipment" => Some("equipment"),
        _ => None,
    }
}

fn resolve_entry(
    entry: &Value,
    catalog: &Catalog,
    source: &str,
    status: &str,
    expected_kind: &str,
) -> Value {
    let kind = entry
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let uniq_id = entry_id(entry, "uniq_id").unwrap_or_default();
    let item_id = entry_id(entry, "item_id").unwrap_or_else(|| "0".to_string());
    if kind != expected_kind {
        return unresolved_reference(
            &uniq_id,
            expected_kind,
            Some(item_id.as_str()),
            source,
            &format!("unique item kind mismatch: expected {expected_kind}, found {kind}"),
        );
    }
    let data = entry.get("data").cloned().unwrap_or_else(|| json!({}));
    let Some(cat) = catalog_item(catalog, &item_id) else {
        return unresolved_reference(
            &uniq_id,
            expected_kind,
            Some(item_id.as_str()),
            source,
            &format!("catalog item {item_id} not found"),
        );
    };
    if let Some(expected_category) = expected_catalog_category(expected_kind) {
        if cat.category != expected_category {
            return unresolved_reference(
                &uniq_id,
                expected_kind,
                Some(item_id.as_str()),
                source,
                &format!(
                    "catalog item {item_id} category '{}' does not match expected {expected_kind}",
                    cat.category
                ),
            );
        }
    }
    let name = Some(cat.name.clone());
    let icon_url = cat.icon_url.clone();
    let catalog_rarity = cat.rarity;
    let data_rarity = data.get("rarity").and_then(|v| v.as_u64()).map(|v| v as u32);
    let rarity = catalog_rarity.or(data_rarity);
    let rarity_source = if catalog_rarity.is_some() {
        Some("catalog.rarity")
    } else if data_rarity.is_some() {
        Some("unique_item.data.rarity")
    } else {
        None
    };
    let level = data.get("level").and_then(|v| v.as_u64());
    let level_source = if level.is_some() {
        Some("unique_item.data.level")
    } else {
        None
    };
    let catalog_found = true;
    let owner_uid = entry_owner_id(entry);
    let refine = data.get("refine").cloned().unwrap_or(Value::Null);
    let break_level = data.get("break_level").cloned().unwrap_or(Value::Null);
    json!({
        "status": status,
        "uniq_id": uniq_id,
        "kind": kind,
        "item_id": item_id,
        "name": name,
        "icon_url": icon_url,
        "level": level,
        "rarity": rarity,
        "verified": catalog_found,
        "resolved": catalog_found,
        "source": source,
        "metadata": {
            "source": source,
            "catalog_item_found": catalog_found,
            "catalog_category": Some(cat.category.clone()),
            "catalog_name_source": Some(cat.provenance.name_source.clone()),
            "catalog_icon_source": Some(cat.provenance.icon_source.clone()),
            "catalog_item_source": Some(cat.provenance.source.clone()),
            "catalog_enriched": cat.provenance.enriched,
            "level_source": level_source,
            "rarity_source": rarity_source,
            "unique_item_kind": kind,
            "owner_uid": owner_uid,
            "refine": refine,
            "break_level": break_level,
        },
    })
}

fn unresolved_reference(
    uniq_id: &str,
    kind: &str,
    item_id: Option<&str>,
    source: &str,
    reason: &str,
) -> Value {
    json!({
        "status": "unresolved",
        "uniq_id": uniq_id,
        "kind": kind,
        "item_id": item_id,
        "name": null,
        "icon_url": null,
        "level": null,
        "rarity": null,
        "verified": false,
        "resolved": false,
        "source": source,
        "metadata": {
            "source": source,
            "equipped_reference": true,
            "raw_reference": uniq_id,
            "reason": reason,
        },
    })
}

/// Resolve a character's `motive_uniq_id` reference. Empty/zero references are
/// explicitly reported as `not_equipped` so the UI can render "Not equipped".
pub fn resolve_motive(
    motive_uniq_id: &str,
    unique_items: &[Value],
    catalog: &Catalog,
    source: &str,
) -> Value {
    resolve_motive_for_character(motive_uniq_id, None, unique_items, catalog, source)
}

/// Resolve a character's `motive_uniq_id` against motive-kind unique items
/// only. When a character instance ID is supplied, an entry owned by a
/// different character is reported as unresolved instead of being verified.
pub fn resolve_motive_for_character(
    motive_uniq_id: &str,
    owner_inst_id: Option<&str>,
    unique_items: &[Value],
    catalog: &Catalog,
    source: &str,
) -> Value {
    let id = motive_uniq_id.trim();
    if id.is_empty() || id == "0" {
        return json!({
            "status": "not_equipped",
            "uniq_id": null,
            "kind": "motive",
            "item_id": null,
            "name": null,
            "icon_url": null,
            "level": null,
            "rarity": null,
            "verified": false,
            "resolved": false,
            "source": source,
            "metadata": {
                "source": source,
                "equipped_reference": false,
                "raw_reference": "0",
            },
        });
    }
    let same_id: Vec<&Value> = unique_items
        .iter()
        .filter(|e| entry_id(e, "uniq_id").as_deref() == Some(id))
        .collect();
    let motive_entries: Vec<&Value> = same_id
        .iter()
        .copied()
        .filter(|e| e.get("kind").and_then(|v| v.as_str()) == Some("motive"))
        .collect();
    if motive_entries.is_empty() {
        if let Some(other) = same_id.first() {
            let other_kind = other
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let item_id = entry_id(other, "item_id");
            return unresolved_reference(
                id,
                "motive",
                item_id.as_deref(),
                source,
                &format!("unique item kind mismatch: expected motive, found {other_kind}"),
            );
        }
        return unresolved_reference(id, "motive", None, source, "no matching unique item entry");
    }
    if motive_entries.len() > 1 {
        return unresolved_reference(
            id,
            "motive",
            None,
            source,
            "conflicting duplicate motive entries",
        );
    }
    let entry = motive_entries[0];
    if let Some(expected_owner) = owner_inst_id
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
    {
        if let Some(owner) = entry_owner_id(entry) {
            if owner != expected_owner {
                let item_id = entry_id(entry, "item_id");
                return unresolved_reference(
                    id,
                    "motive",
                    item_id.as_deref(),
                    source,
                    &format!(
                        "conflicting ownership: motive owner {owner} does not match character {expected_owner}"
                    ),
                );
            }
        }
    }
    resolve_entry(entry, catalog, source, "equipped", "motive")
}

/// Resolve every equipment unique item whose `owner_uid` matches this
/// character instance ID. Comparisons are exact decimal string comparisons.
pub fn resolve_character_equipment(
    inst_id: &str,
    unique_items: &[Value],
    catalog: &Catalog,
    source: &str,
) -> Vec<Value> {
    let inst = inst_id.trim();
    if inst.is_empty() || inst == "0" {
        return Vec::new();
    }
    let mut groups: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for entry in unique_items {
        if entry.get("kind").and_then(|v| v.as_str()) != Some("equipment") {
            continue;
        }
        if let Some(uniq_id) = entry_id(entry, "uniq_id") {
            groups.entry(uniq_id).or_default().push(entry);
        }
    }
    let mut out: Vec<Value> = Vec::new();
    for (uniq_id, entries) in groups {
        let matching: Vec<&Value> = entries
            .iter()
            .copied()
            .filter(|e| entry_owner_id(e).as_deref() == Some(inst))
            .collect();
        if matching.is_empty() {
            continue;
        }
        let mut owners = std::collections::BTreeSet::new();
        for entry in &entries {
            if let Some(owner) = entry_owner_id(entry) {
                owners.insert(owner);
            }
        }
        if matching.len() > 1 || owners.len() > 1 {
            let item_id = entry_id(matching[0], "item_id");
            out.push(unresolved_reference(
                &uniq_id,
                "equipment",
                item_id.as_deref(),
                source,
                "conflicting ownership: equipment instance is claimed by multiple owners",
            ));
        } else {
            out.push(resolve_entry(
                matching[0],
                catalog,
                source,
                "equipped",
                "equipment",
            ));
        }
    }
    out.sort_by(|a, b| {
        let ai = a.get("uniq_id").and_then(|v| v.as_str()).unwrap_or("");
        let bi = b.get("uniq_id").and_then(|v| v.as_str()).unwrap_or("");
        ai.cmp(bi)
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_equipped_for_empty_references() {
        let cfg = crate::config::Config::test(
            std::path::Path::new("data"),
            std::path::Path::new("blueprint"),
            std::path::Path::new("web"),
            std::path::Path::new("."),
        );
        let catalog = crate::catalog::load_catalog(&cfg);
        for raw in ["", "0", " 0 "] {
            let resolved = resolve_motive(raw, &[], &catalog, FILE_UNIQUE_ITEM_SOURCE);
            assert_eq!(resolved["status"], "not_equipped", "raw={raw:?}");
            assert_eq!(resolved["resolved"], false);
            assert_eq!(resolved["uniq_id"], Value::Null);
        }
        let unresolved = resolve_motive("9007199254740993", &[], &catalog, FILE_UNIQUE_ITEM_SOURCE);
        assert_eq!(unresolved["status"], "unresolved");
        assert_eq!(unresolved["uniq_id"], "9007199254740993");
    }

    #[test]
    fn resolves_distinct_64bit_equipment_ids_without_owner_collisions() {
        use crate::catalog::{Catalog, CatalogItem, CatalogProvenance, ItemProvenance};
        use std::collections::{BTreeMap, HashMap};

        let mk = |id: &str, name: &str, category: &str, rarity: u32| CatalogItem {
            id: id.to_string(),
            name: name.to_string(),
            category: category.to_string(),
            rarity: Some(rarity),
            show_type: None,
            use_type: None,
            icon_url: Some(format!("/api/catalog/assets/{id}.png")),
            description: None,
            hold_limit: None,
            provenance: ItemProvenance {
                source: "test".to_string(),
                enriched: false,
                name_source: "test".to_string(),
                category_source: "test".to_string(),
                icon_source: "test".to_string(),
            },
        };
        let items = vec![
            mk("12053003", "Motive A", "motives", 5),
            mk("12053004", "Motive B", "motives", 4),
            mk("72205015", "Blade A", "equipment", 4),
            mk("72205016", "Blade B", "equipment", 3),
        ];
        let mut by_id = HashMap::new();
        for (i, it) in items.iter().enumerate() {
            by_id.insert(it.id.clone(), i);
        }
        let catalog = Catalog {
            items,
            by_id,
            raw: HashMap::new(),
            rarities: vec![3, 4, 5],
            category_counts: BTreeMap::new(),
            provenance: CatalogProvenance {
                source: "test".to_string(),
                generated_at_ms: 0,
                assets_extracted: false,
                notes: vec![],
            },
            assets_dirs: vec![],
            enriched_count: 0,
        };
        // Shapes mirror `db.rs` load_account_gameplay after ID stringification.
        let unique_items = vec![
            json!({"kind": "motive", "uniq_id": "9007199254740993", "item_id": "12053003", "data": {"level": 20, "owner": "1234001001"}}),
            json!({"kind": "equipment", "uniq_id": "9007199254740995", "item_id": "72205015", "data": {"owner_uid": "1234001001", "refine": [0,0,0]}}),
            json!({"kind": "motive", "uniq_id": "9007199254740995", "item_id": "12053004", "data": {"level": 9, "owner": "1234001002"}}),
            json!({"kind": "equipment", "uniq_id": "9007199254740997", "item_id": "72205016", "data": {"owner_uid": "1234001002", "refine": [1,1,1]}}),
        ];

        let m1 = resolve_motive("9007199254740993", &unique_items, &catalog, DB_UNIQUE_ITEM_SOURCE);
        let m2 = resolve_motive("9007199254740995", &unique_items, &catalog, DB_UNIQUE_ITEM_SOURCE);
        assert_eq!(m1["uniq_id"], "9007199254740993");
        assert_eq!(m1["name"], "Motive A");
        assert_eq!(m1["level"], 20);
        assert_eq!(m1["verified"], true);
        assert_eq!(m1["source"], DB_UNIQUE_ITEM_SOURCE);
        assert_eq!(m2["uniq_id"], "9007199254740995");
        assert_eq!(m2["name"], "Motive B");
        assert_eq!(m2["level"], 9);
        assert_ne!(m1["uniq_id"], m2["uniq_id"]);
        assert_ne!(m1["item_id"], m2["item_id"]);

        let e1 = resolve_character_equipment("1234001001", &unique_items, &catalog, DB_UNIQUE_ITEM_SOURCE);
        let e2 = resolve_character_equipment("1234001002", &unique_items, &catalog, DB_UNIQUE_ITEM_SOURCE);
        assert_eq!(e1.len(), 1);
        assert_eq!(e1[0]["uniq_id"], "9007199254740995");
        assert_eq!(e1[0]["name"], "Blade A");
        assert_eq!(e1[0]["rarity"], 4);
        assert_eq!(e1[0]["verified"], true);
        assert_eq!(e2.len(), 1);
        assert_eq!(e2[0]["uniq_id"], "9007199254740997");
        assert_eq!(e2[0]["name"], "Blade B");
        assert_ne!(e1[0]["uniq_id"], e2[0]["uniq_id"]);

        let none = resolve_motive("0", &unique_items, &catalog, DB_UNIQUE_ITEM_SOURCE);
        assert_eq!(none["status"], "not_equipped");
    }

    fn test_catalog() -> Catalog {
        use crate::catalog::{Catalog, CatalogItem, CatalogProvenance, ItemProvenance};
        use std::collections::{BTreeMap, HashMap};

        let mk = |id: &str, name: &str, category: &str, rarity: u32| CatalogItem {
            id: id.to_string(),
            name: name.to_string(),
            category: category.to_string(),
            rarity: Some(rarity),
            show_type: None,
            use_type: None,
            icon_url: Some(format!("/api/catalog/assets/{id}.png")),
            description: None,
            hold_limit: None,
            provenance: ItemProvenance {
                source: "test".to_string(),
                enriched: false,
                name_source: "test".to_string(),
                category_source: "test".to_string(),
                icon_source: "test".to_string(),
            },
        };
        let items = vec![
            mk("12053003", "Motive A", "motives", 5),
            mk("12053004", "Motive B", "motives", 4),
            mk("72205015", "Blade A", "equipment", 4),
            mk("72205016", "Blade B", "equipment", 3),
        ];
        let mut by_id = HashMap::new();
        for (i, it) in items.iter().enumerate() {
            by_id.insert(it.id.clone(), i);
        }
        Catalog {
            items,
            by_id,
            raw: HashMap::new(),
            rarities: vec![3, 4, 5],
            category_counts: BTreeMap::new(),
            provenance: CatalogProvenance {
                source: "test".to_string(),
                generated_at_ms: 0,
                assets_extracted: false,
                notes: vec![],
            },
            assets_dirs: vec![],
            enriched_count: 0,
        }
    }

    #[test]
    fn motive_id_colliding_with_equipment_only_is_unresolved_not_verified() {
        let catalog = test_catalog();
        let unique_items = vec![json!({
            "kind": "equipment",
            "uniq_id": "9007199254740995",
            "item_id": "72205015",
            "data": {"owner_uid": "1234001001", "refine": [0, 0, 0]}
        })];
        let resolved = resolve_motive_for_character(
            "9007199254740995",
            Some("1234001001"),
            &unique_items,
            &catalog,
            DB_UNIQUE_ITEM_SOURCE,
        );
        assert_eq!(resolved["status"], "unresolved");
        assert_eq!(resolved["kind"], "motive");
        assert_eq!(resolved["uniq_id"], "9007199254740995");
        assert_eq!(resolved["name"], Value::Null);
        assert_eq!(resolved["verified"], false);
        assert_eq!(resolved["resolved"], false);
        let reason = resolved["metadata"]["reason"].as_str().unwrap_or("");
        assert!(reason.contains("kind mismatch"), "reason was {reason:?}");
        assert!(reason.contains("equipment"), "reason was {reason:?}");
    }

    #[test]
    fn valid_same_id_cross_kind_pair_resolves_by_expected_kind() {
        let catalog = test_catalog();
        let unique_items = vec![
            json!({
                "kind": "motive",
                "uniq_id": "9007199254740995",
                "item_id": "12053003",
                "data": {"level": 12, "owner": "1234001001"}
            }),
            json!({
                "kind": "equipment",
                "uniq_id": "9007199254740995",
                "item_id": "72205015",
                "data": {"owner_uid": "1234001001", "refine": [1, 0, 0]}
            }),
        ];
        let motive = resolve_motive_for_character(
            "9007199254740995",
            Some("1234001001"),
            &unique_items,
            &catalog,
            DB_UNIQUE_ITEM_SOURCE,
        );
        assert_eq!(motive["status"], "equipped");
        assert_eq!(motive["kind"], "motive");
        assert_eq!(motive["name"], "Motive A");
        assert_eq!(motive["item_id"], "12053003");
        assert_eq!(motive["verified"], true);

        let equipment = resolve_character_equipment(
            "1234001001",
            &unique_items,
            &catalog,
            DB_UNIQUE_ITEM_SOURCE,
        );
        assert_eq!(equipment.len(), 1);
        assert_eq!(equipment[0]["status"], "equipped");
        assert_eq!(equipment[0]["kind"], "equipment");
        assert_eq!(equipment[0]["name"], "Blade A");
        assert_eq!(equipment[0]["item_id"], "72205015");
        assert_eq!(equipment[0]["uniq_id"], "9007199254740995");
        assert_eq!(equipment[0]["verified"], true);
    }

    #[test]
    fn conflicting_owner_and_missing_or_mismatched_catalog_rows_are_unresolved() {
        let catalog = test_catalog();
        let unique_items = vec![
            json!({
                "kind": "motive",
                "uniq_id": "9007199254740995",
                "item_id": "12053003",
                "data": {"level": 12, "owner": "1234001002"}
            }),
            json!({
                "kind": "motive",
                "uniq_id": "9007199254740997",
                "item_id": "99999999",
                "data": {"level": 12, "owner": "1234001001"}
            }),
            json!({
                "kind": "motive",
                "uniq_id": "9007199254740999",
                "item_id": "72205015",
                "data": {"level": 12, "owner": "1234001001"}
            }),
        ];

        let owner_conflict = resolve_motive_for_character(
            "9007199254740995",
            Some("1234001001"),
            &unique_items,
            &catalog,
            DB_UNIQUE_ITEM_SOURCE,
        );
        assert_eq!(owner_conflict["status"], "unresolved");
        assert_eq!(owner_conflict["verified"], false);
        assert!(owner_conflict["metadata"]["reason"]
            .as_str()
            .unwrap_or("")
            .contains("conflicting ownership"));

        let missing_catalog = resolve_motive_for_character(
            "9007199254740997",
            Some("1234001001"),
            &unique_items,
            &catalog,
            DB_UNIQUE_ITEM_SOURCE,
        );
        assert_eq!(missing_catalog["status"], "unresolved");
        assert_eq!(missing_catalog["verified"], false);
        assert!(missing_catalog["metadata"]["reason"]
            .as_str()
            .unwrap_or("")
            .contains("not found"));

        let wrong_catalog_kind = resolve_motive_for_character(
            "9007199254740999",
            Some("1234001001"),
            &unique_items,
            &catalog,
            DB_UNIQUE_ITEM_SOURCE,
        );
        assert_eq!(wrong_catalog_kind["status"], "unresolved");
        assert_eq!(wrong_catalog_kind["verified"], false);
        assert!(wrong_catalog_kind["metadata"]["reason"]
            .as_str()
            .unwrap_or("")
            .contains("category"));
    }
}

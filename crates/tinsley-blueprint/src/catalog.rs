//! Game catalog built from authored progression/item tables plus optional local
//! enrichment and extracted icon assets. Never invents names or icons.

use crate::config::Config;
use crate::util::{modified_ms, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

pub const CATEGORY_IDS: [(&str, &str); 11] = [
    ("characters", "Characters"),
    ("motives", "Motives"),
    ("implements", "Implements"),
    ("epiphanies", "Epiphanies"),
    ("catalysts", "Catalysts"),
    ("equipment", "Equipment"),
    ("materials", "Materials"),
    ("consumables", "Consumables"),
    ("currencies", "Currencies"),
    ("quest_items", "Quest Items"),
    ("other", "Other"),
];

pub fn category_ids() -> Vec<&'static str> {
    CATEGORY_IDS.iter().map(|(id, _)| *id).collect()
}

pub fn category_label(id: &str) -> &'static str {
    CATEGORY_IDS
        .iter()
        .find(|(c, _)| *c == id)
        .map(|(_, l)| *l)
        .unwrap_or("Other")
}

pub fn is_category(id: &str) -> bool {
    CATEGORY_IDS.iter().any(|(c, _)| *c == id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnrichmentItem {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub rarity: Option<u32>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Enrichment {
    #[serde(default)]
    pub items: HashMap<String, EnrichmentItem>,
    #[serde(default)]
    pub assets_dir: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemProvenance {
    pub source: String,
    pub enriched: bool,
    pub name_source: String,
    pub category_source: String,
    pub icon_source: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub rarity: Option<u32>,
    pub show_type: Option<u32>,
    pub use_type: Option<u32>,
    pub icon_url: Option<String>,
    pub description: Option<String>,
    pub hold_limit: Option<u64>,
    pub provenance: ItemProvenance,
}

#[derive(Clone, Debug, Serialize)]
pub struct CatalogProvenance {
    pub source: String,
    pub generated_at_ms: i64,
    pub assets_extracted: bool,
    pub notes: Vec<String>,
}

pub struct Catalog {
    pub items: Vec<CatalogItem>,
    pub by_id: HashMap<String, usize>,
    pub raw: HashMap<String, Value>,
    pub rarities: Vec<u32>,
    pub category_counts: BTreeMap<String, usize>,
    pub provenance: CatalogProvenance,
    pub assets_dirs: Vec<PathBuf>,
    pub enriched_count: usize,
}

fn id_num(id: &str) -> (u64, String) {
    (id.parse::<u64>().unwrap_or(u64::MAX), id.to_string())
}

pub fn load_catalog(cfg: &Config) -> Catalog {
    let mut raw: HashMap<String, Value> = HashMap::new();
    let prog_path = cfg.data_dir.join("progression.json");
    let items_path = cfg.data_dir.join("items.json");
    let prog: Value = fs::read(&prog_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let items_json: Value = fs::read(&items_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);

    let mut ids: BTreeSet<(u64, String)> = BTreeSet::new();
    if let Some(obj) = items_json.as_object() {
        for (id, v) in obj {
            ids.insert(id_num(id));
            raw.insert(id.clone(), v.clone());
        }
    }
    if let Some(obj) = prog.get("items").and_then(|v| v.as_object()) {
        for (id, v) in obj {
            ids.insert(id_num(id));
            if let Some(existing) = raw.get_mut(id) {
                if let (Some(eo), Some(no)) = (existing.as_object_mut(), v.as_object()) {
                    for (k, val) in no {
                        eo.insert(k.clone(), val.clone());
                    }
                } else {
                    *existing = v.clone();
                }
            } else {
                raw.insert(id.clone(), v.clone());
            }
        }
    }

    let money_ids: BTreeSet<String> = prog
        .get("money")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.values()
                .filter_map(|x| x.get("item_id"))
                .map(|x| match x {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                })
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let character_ids: BTreeSet<String> = prog
        .get("characters")
        .and_then(|v| v.as_object())
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let motive_ids: BTreeSet<String> = prog
        .get("motives")
        .and_then(|v| v.as_object())
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();

    let enrichment: Enrichment = fs::read(cfg.enrichment_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();

    let mut assets_dirs: Vec<PathBuf> = Vec::new();
    let default_assets = cfg.assets_dir();
    if default_assets.is_dir() {
        assets_dirs.push(default_assets);
    }
    if let Some(ad) = &enrichment.assets_dir {
        let p = Path::new(ad);
        let candidates = if p.is_absolute() {
            vec![p.to_path_buf()]
        } else {
            vec![
                cfg.data_dir.join(p),
                cfg.repo_root.join(p),
                cfg.data_dir.join("blueprint").join(p),
            ]
        };
        for c in candidates {
            if c.is_dir() && !assets_dirs.contains(&c) {
                assets_dirs.push(c);
                break;
            }
        }
    }
    let assets_extracted = assets_dirs
        .iter()
        .any(|d| fs::read_dir(d).map(|mut r| r.next().is_some()).unwrap_or(false));

    let mut items: Vec<CatalogItem> = Vec::new();
    let mut enriched_count = 0usize;
    for (_, id) in ids {
        let v = raw.get(&id).cloned().unwrap_or(Value::Null);
        let e = enrichment.items.get(&id);
        let show_type = v.get("show_type").and_then(|x| x.as_u64()).map(|x| x as u32);
        let use_type = v.get("use_type").and_then(|x| x.as_u64()).map(|x| x as u32);
        let table_rarity = v
            .get("rare")
            .or_else(|| v.get("rarity"))
            .and_then(|x| x.as_u64())
            .map(|x| x as u32);
        let rarity = e.and_then(|e| e.rarity).or(table_rarity);
        let hold_limit = v.get("hold_limit").and_then(|x| x.as_u64());

        let (name, name_source) = if let Some(n) = e.and_then(|e| e.name.as_ref()) {
            (n.clone(), "enrichment")
        } else if let Some(n) = v.get("name").and_then(|x| x.as_str()) {
            (n.to_string(), "item_table")
        } else {
            (format!("Item {id}"), "placeholder")
        };
        let description = e
            .and_then(|e| e.description.clone())
            .or_else(|| v.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()));

        let (category, category_source) = if let Some(c) = e
            .and_then(|e| e.category.as_ref())
            .filter(|c| is_category(c))
        {
            (c.clone(), "enrichment".to_string())
        } else {
            (infer_category(&id, show_type, use_type, &money_ids, &character_ids, &motive_ids), "inferred".to_string())
        };

        let icon_name: Option<String> = e
            .and_then(|e| e.icon.clone())
            .filter(|s| safe_asset_name(s))
            .or_else(|| {
                if find_asset(&assets_dirs, &format!("{id}.png")).is_some() {
                    Some(format!("{id}.png"))
                } else {
                    None
                }
            });
        let icon_url = icon_name
            .as_ref()
            .filter(|n| find_asset(&assets_dirs, n).is_some())
            .map(|n| format!("/api/catalog/assets/{}", url_encode_path(n)));
        let icon_source = if icon_url.is_some() {
            if e.and_then(|e| e.icon.as_ref()).is_some() {
                "enrichment_asset"
            } else {
                "asset_by_id"
            }
        } else {
            "missing"
        };

        let enriched = e.is_some();
        if enriched {
            enriched_count += 1;
        }
        items.push(CatalogItem {
            id: id.clone(),
            name,
            category,
            rarity,
            show_type,
            use_type,
            icon_url,
            description,
            hold_limit,
            provenance: ItemProvenance {
                source: if enriched {
                    "progression.json+items.json+catalog_enrichment.json".to_string()
                } else {
                    "progression.json+items.json".to_string()
                },
                enriched,
                name_source: name_source.to_string(),
                category_source,
                icon_source: icon_source.to_string(),
            },
        });
    }

    // Append authored character entries from progression.characters that are not
    // already catalog items. Names come from enrichment when available; never
    // fabricated. Ids 101-105 remain the item-union rows above (category characters).
    for cid in character_ids.iter() {
        if raw.contains_key(cid) {
            continue;
        }
        let e = enrichment.items.get(cid);
        let (name, name_source) = if let Some(n) = e.and_then(|e| e.name.as_ref()) {
            (n.clone(), "enrichment")
        } else {
            (format!("Character {cid}"), "placeholder")
        };
        let description = e.and_then(|e| e.description.clone());
        let icon_name: Option<String> = e
            .and_then(|e| e.icon.clone())
            .filter(|s| safe_asset_name(s))
            .or_else(|| {
                if find_asset(&assets_dirs, &format!("{cid}.png")).is_some() {
                    Some(format!("{cid}.png"))
                } else {
                    None
                }
            });
        let icon_url = icon_name
            .as_ref()
            .filter(|n| find_asset(&assets_dirs, n).is_some())
            .map(|n| format!("/api/catalog/assets/{}", url_encode_path(n)));
        let icon_source = if icon_url.is_some() {
            "enrichment_asset"
        } else {
            "missing"
        };
        let enriched = e.is_some();
        if enriched {
            enriched_count += 1;
        }
        items.push(CatalogItem {
            id: cid.clone(),
            name,
            category: "characters".to_string(),
            rarity: e.and_then(|e| e.rarity),
            show_type: None,
            use_type: None,
            icon_url,
            description,
            hold_limit: None,
            provenance: ItemProvenance {
                source: if enriched {
                    "progression.characters+catalog_enrichment.json".to_string()
                } else {
                    "progression.characters".to_string()
                },
                enriched,
                name_source: name_source.to_string(),
                category_source: "progression.characters".to_string(),
                icon_source: icon_source.to_string(),
            },
        });
    }

    let mut by_id = HashMap::new();
    let mut category_counts: BTreeMap<String, usize> =
        CATEGORY_IDS.iter().map(|(c, _)| (c.to_string(), 0)).collect();
    let mut rarity_set: BTreeSet<u32> = BTreeSet::new();
    for (i, it) in items.iter().enumerate() {
        by_id.insert(it.id.clone(), i);
        *category_counts.entry(it.category.clone()).or_insert(0) += 1;
        if let Some(r) = it.rarity {
            rarity_set.insert(r);
        }
    }

    let generated_at_ms = [
        prog_path.clone(),
        items_path.clone(),
        cfg.enrichment_file(),
    ]
    .iter()
    .filter_map(|p| modified_ms(p))
    .max()
    .unwrap_or_else(now_ms);

    let notes = vec![
        "Items come from data/progression.json and data/items.json; characters from progression.characters are appended separately; no rows are fabricated."
            .to_string(),
        format!(
            "Enrichment file {}; {} items enriched. Item names without enrichment use an explicit 'Item <id>' placeholder.",
            if cfg.enrichment_file().is_file() {
                "loaded"
            } else {
                "absent"
            },
            enriched_count
        ),
        format!(
            "Icons are served only from local asset directories at /api/catalog/assets/{{name}}; {}.",
            if assets_extracted {
                "extracted assets present; items without a mapped asset report icon_url=null"
            } else {
                "no extracted assets directory present; all icon_url values are null"
            }
        ),
        "Category ids: characters, motives, implements, epiphanies, catalysts, equipment, materials, consumables, currencies, quest_items, other."
            .to_string(),
    ];

    Catalog {
        items,
        by_id,
        raw,
        rarities: rarity_set.into_iter().collect(),
        category_counts,
        provenance: CatalogProvenance {
            source: "data/progression.json, data/items.json, data/blueprint/catalog_enrichment.json"
                .to_string(),
            generated_at_ms,
            assets_extracted,
            notes,
        },
        assets_dirs,
        enriched_count,
    }
}

fn infer_category(
    id: &str,
    show_type: Option<u32>,
    use_type: Option<u32>,
    money_ids: &BTreeSet<String>,
    character_ids: &BTreeSet<String>,
    motive_ids: &BTreeSet<String>,
) -> String {
    if money_ids.contains(id) {
        return "currencies".into();
    }
    if character_ids.contains(id) {
        return "characters".into();
    }
    if motive_ids.contains(id) {
        return "motives".into();
    }
    match show_type {
        Some(1) => "currencies".into(),
        Some(2) => "characters".into(),
        Some(7) => "motives".into(),
        Some(20) | Some(26) => "equipment".into(),
        Some(13) | Some(14) => "catalysts".into(),
        Some(8) => "consumables".into(),
        Some(4) | Some(9) | Some(25) | Some(30) | Some(35) => "materials".into(),
        Some(5) => {
            if id.starts_with("41") {
                "quest_items".into()
            } else if use_type.unwrap_or(0) == 0 {
                "materials".into()
            } else {
                "consumables".into()
            }
        }
        _ => {
            if id.starts_with("41") {
                "quest_items".into()
            } else if use_type.unwrap_or(0) == 8 {
                "characters".into()
            } else {
                "other".into()
            }
        }
    }
}

pub fn safe_asset_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
}

pub fn url_encode_path(name: &str) -> String {
    let mut out = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn find_asset(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    if !safe_asset_name(name) {
        return None;
    }
    for d in dirs {
        let p = d.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn asset_content_type(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

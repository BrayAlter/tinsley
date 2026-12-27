//! Canonical catalog entities, variants and backend reward validation.
//!
//! The authored entity artifact (`data/blueprint/entities.json`) is generated
//! offline by `tools/blueprint/extract_entities.py`. This module only reads it
//! (cached by path + mtime + size), resolves local icon URLs, and validates
//! reward selections independently of the frontend.

use crate::config::Config;
use crate::util::modified_ms;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone)]
pub struct EntityCatalog {
    pub schema: u32,
    pub generated_by: String,
    pub rules: Value,
    pub sources: Value,
    pub counts: Value,
    pub corrections: Vec<Value>,
    pub set_artwork_corrections: Vec<Value>,
    pub entities: Vec<Value>,
    pub by_id: HashMap<String, usize>,
    pub raw_records: HashMap<String, Value>,
    pub raw_to_entity: HashMap<String, String>,
    pub unresolved: Value,
    pub assets_dir: PathBuf,
    pub path: PathBuf,
}

struct CacheEntry {
    key: (String, Option<i64>, u64),
    catalog: Arc<EntityCatalog>,
}

fn cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn local_asset_url(assets_dir: &Path, icon: Option<&str>) -> Option<String> {
    let name = icon?.trim();
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || !assets_dir.join(name).is_file()
    {
        return None;
    }
    Some(format!("/api/catalog/assets/{name}"))
}

fn enrich_icon_urls(mut v: Value, assets_dir: &Path) -> Value {
    if let Some(obj) = v.as_object_mut() {
        let icon = obj
            .get("icon")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        let url = local_asset_url(assets_dir, icon.as_deref());
        obj.insert(
            "icon_url".into(),
            url.map(Value::String).unwrap_or(Value::Null),
        );
    }
    v
}

pub fn entities_path(cfg: &Config) -> PathBuf {
    let staged = cfg.data_dir.join("blueprint").join("entities.json");
    if staged.is_file() {
        staged
    } else {
        cfg.repo_root
            .join("data")
            .join("blueprint")
            .join("entities.json")
    }
}

pub fn load_entities(cfg: &Config) -> Arc<EntityCatalog> {
    let path = entities_path(cfg);
    let assets_dir = cfg.assets_dir();
    let mtime = modified_ms(&path);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let key = (
        format!("{}|{}", path.display(), assets_dir.display()),
        mtime,
        size,
    );
    if let Ok(guard) = cache().lock() {
        if let Some(entry) = guard.get(&key.0) {
            if entry.key == key {
                return entry.catalog.clone();
            }
        }
    }
    let raw: Value = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let mut entities = raw
        .get("entities")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for e in entities.iter_mut() {
        if let Some(obj) = e.as_object_mut() {
            let eicon = obj
                .get("icon")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string());
            let eurl = local_asset_url(&assets_dir, eicon.as_deref());
            obj.insert(
                "icon_url".into(),
                eurl.map(Value::String).unwrap_or(Value::Null),
            );
            if let Some(members) = obj.get_mut("member_artwork").and_then(|v| v.as_array_mut()) {
                for m in members.iter_mut() {
                    let icon = m
                        .get("icon")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string());
                    let url = local_asset_url(&assets_dir, icon.as_deref());
                    if let Some(mo) = m.as_object_mut() {
                        mo.insert(
                            "icon_url".into(),
                            url.map(Value::String).unwrap_or(Value::Null),
                        );
                    }
                }
            }
            if let Some(vars) = obj.get_mut("variants").and_then(|v| v.as_array_mut()) {
                for v in vars.iter_mut() {
                    let icon = v
                        .get("icon")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string());
                    let url = local_asset_url(&assets_dir, icon.as_deref());
                    if let Some(vo) = v.as_object_mut() {
                        vo.insert(
                            "icon_url".into(),
                            url.map(Value::String).unwrap_or(Value::Null),
                        );
                    }
                }
            }
        }
    }
    let mut by_id = HashMap::new();
    for (i, e) in entities.iter().enumerate() {
        if let Some(id) = e.get("id").and_then(|x| x.as_str()) {
            by_id.insert(id.to_string(), i);
        }
    }
    let mut raw_records: HashMap<String, Value> = HashMap::new();
    let mut raw_to_entity: HashMap<String, String> = HashMap::new();
    if let Some(map) = raw.get("raw_records").and_then(|v| v.as_object()) {
        for (id, rec) in map {
            let rec = enrich_icon_urls(rec.clone(), &assets_dir);
            if let Some(eid) = rec.get("entity_id").and_then(|x| x.as_str()) {
                raw_to_entity.insert(id.clone(), eid.to_string());
            }
            raw_records.insert(id.clone(), rec);
        }
    }
    let catalog = Arc::new(EntityCatalog {
        schema: raw.get("schema").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
        generated_by: raw
            .get("generated_by")
            .and_then(|x| x.as_str())
            .unwrap_or("unknown")
            .to_string(),
        rules: raw.get("rules").cloned().unwrap_or(Value::Null),
        sources: raw.get("sources").cloned().unwrap_or(Value::Null),
        counts: raw.get("counts").cloned().unwrap_or(Value::Null),
        corrections: raw
            .get("corrections")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
        set_artwork_corrections: raw
            .get("set_artwork_corrections")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
        entities,
        by_id,
        raw_records,
        raw_to_entity,
        unresolved: raw.get("unresolved").cloned().unwrap_or(Value::Null),
        assets_dir,
        path,
    });
    if let Ok(mut guard) = cache().lock() {
        guard.insert(
            key.0.clone(),
            CacheEntry {
                key,
                catalog: catalog.clone(),
            },
        );
    }
    catalog
}

impl EntityCatalog {
    pub fn entity(&self, id: &str) -> Option<&Value> {
        self.by_id.get(id).and_then(|i| self.entities.get(*i))
    }

    pub fn raw(&self, id: &str) -> Option<&Value> {
        self.raw_records.get(id)
    }

    pub fn entity_for_raw(&self, item_id: &str) -> Option<&Value> {
        let eid = self.raw_to_entity.get(item_id)?;
        self.entity(eid)
    }

    pub fn variant_for_raw<'a>(&'a self, entity: &'a Value, item_id: &str) -> Option<&'a Value> {
        entity
            .get("variants")
            .and_then(|v| v.as_array())?
            .iter()
            .find(|v| v.get("item_id").and_then(|x| x.as_str()) == Some(item_id))
    }

    /// Summary metadata for the catalog meta endpoint.
    pub fn meta(&self) -> Value {
        json!({
            "schema": self.schema,
            "generated_by": self.generated_by,
            "rules": self.rules,
            "counts": self.counts,
            "corrections_count": self.corrections.len(),
            "corrections": self.corrections,
            "set_artwork_corrections_count": self.set_artwork_corrections.len(),
            "set_artwork_corrections": self.set_artwork_corrections,
            "sources": self.sources,
            "entities_file": self.path.file_name().and_then(|s| s.to_str()).unwrap_or("entities.json"),
            "raw_records_indexed": self.raw_records.len(),
            "unresolved_indexed": self.unresolved.as_object().map(|m| m.len()).unwrap_or(0),
        })
    }

    /// Deterministic raw-record id resolution: exact id first, then (for
    /// partial ids of length >= 4) the shortest matching raw id, then the
    /// lexicographically smallest one. Returns `(raw_id, entity_id)`.
    fn raw_match(&self, needle: &str) -> Option<(String, String)> {
        if needle.is_empty() {
            return None;
        }
        if let Some(entity_id) = self
            .raw_records
            .get(needle)
            .and_then(|r| r.get("entity_id"))
            .and_then(|x| x.as_str())
        {
            return Some((needle.to_string(), entity_id.to_string()));
        }
        if needle.len() < 4 {
            return None;
        }
        let mut matches: Vec<(&str, &str)> = self
            .raw_records
            .iter()
            .filter_map(|(id, r)| {
                if id.contains(needle) {
                    r.get("entity_id")
                        .and_then(|x| x.as_str())
                        .map(|eid| (id.as_str(), eid))
                } else {
                    None
                }
            })
            .collect();
        matches.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(b.0)));
        matches
            .first()
            .map(|(id, eid)| (id.to_string(), eid.to_string()))
    }

    /// Shared entity predicate for list queries and facet counts.
    /// Returns `None` when the entity is filtered out, otherwise the matched
    /// variant item id (when the query identified one).
    fn entity_match(
        &self,
        e: &Value,
        needle: &str,
        raw_match: Option<(&str, &str)>,
        category: Option<&str>,
        kind: Option<&str>,
        rarity: Option<u32>,
        include_unresolved: bool,
    ) -> Option<Option<String>> {
        if !include_unresolved
            && e.get("entity_unresolved")
                .and_then(|x| x.as_bool())
                .unwrap_or(false)
        {
            return None;
        }
        if let Some(c) = category {
            if e.get("category").and_then(|x| x.as_str()) != Some(c) {
                return None;
            }
        }
        if let Some(k) = kind {
            if e.get("kind").and_then(|x| x.as_str()) != Some(k) {
                return None;
            }
        }
        if let Some(r) = rarity {
            let matches = e.get("rarity").and_then(|x| x.as_u64()) == Some(r as u64)
                || e.get("variants")
                    .and_then(|v| v.as_array())
                    .map(|vs| {
                        vs.iter().any(|v| {
                            v.get("rarity").and_then(|x| x.as_u64()) == Some(r as u64)
                        })
                    })
                    .unwrap_or(false);
            if !matches {
                return None;
            }
        }
        if needle.is_empty() {
            return Some(None);
        }
        let eid = e.get("id").and_then(|x| x.as_str()).unwrap_or("");
        let raw_variant_match = raw_match.and_then(|(raw_id, raw_eid)| {
            if raw_eid == eid {
                let vid = self
                    .variant_for_raw(e, raw_id)
                    .and_then(|v| v.get("item_id"))
                    .and_then(|x| x.as_str())
                    .unwrap_or(raw_id);
                Some(vid.to_string())
            } else {
                None
            }
        });
        let id_match = eid == needle || raw_variant_match.is_some();
        let text_hay = format!(
            "{} {} {}",
            eid,
            e.get("display_name").and_then(|x| x.as_str()).unwrap_or(""),
            e.get("name").and_then(|x| x.as_str()).unwrap_or("")
        )
        .to_ascii_lowercase();
        let mut text_match = text_hay.contains(needle) || raw_variant_match.is_some();
        let mut matched_variant: Option<String> = raw_variant_match.clone();
        if let Some(vs) = e.get("variants").and_then(|v| v.as_array()) {
            for v in vs {
                let vid = v.get("item_id").and_then(|x| x.as_str()).unwrap_or("");
                if vid == needle || vid.contains(needle) {
                    matched_variant = Some(vid.to_string());
                    text_match = true;
                    break;
                }
                let nm = v
                    .get("display_name")
                    .or_else(|| v.get("name"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if nm.contains(needle) {
                    matched_variant = Some(vid.to_string());
                    text_match = true;
                    break;
                }
            }
        }
        if raw_variant_match.is_some() {
            matched_variant = raw_variant_match;
        }
        if !id_match && !text_match {
            return None;
        }
        Some(matched_variant)
    }

    /// Relevance score used by `sort=relevance`: exact id/name < prefix <
    /// substring < variant-name hit < no direct hit. Tie-breaks happen in the
    /// caller by display name then id.
    fn relevance_score(e: &Value, needle: &str) -> u8 {
        if needle.is_empty() {
            return 4;
        }
        let id = e.get("id").and_then(|x| x.as_str()).unwrap_or("").to_ascii_lowercase();
        let name = e
            .get("display_name")
            .or_else(|| e.get("name"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if id == needle || name == needle {
            0
        } else if id.starts_with(needle) || name.starts_with(needle) {
            1
        } else if id.contains(needle) || name.contains(needle) {
            2
        } else if e
            .get("variants")
            .and_then(|v| v.as_array())
            .map(|vs| {
                vs.iter().any(|v| {
                    let vid = v
                        .get("item_id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let nm = v
                        .get("display_name")
                        .or_else(|| v.get("name"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    vid == needle
                        || vid.starts_with(needle)
                        || vid.contains(needle)
                        || nm.contains(needle)
                })
            })
            .unwrap_or(false)
        {
            3
        } else {
            4
        }
    }

    pub fn query(
        &self,
        q: Option<&str>,
        category: Option<&str>,
        kind: Option<&str>,
        rarity: Option<u32>,
        include_unresolved: bool,
        sort: Option<&str>,
    ) -> (Vec<Value>, Option<String>) {
        let needle = q.unwrap_or("").trim().to_ascii_lowercase();
        let raw_match = self.raw_match(&needle);
        let raw_ref = raw_match
            .as_ref()
            .map(|(raw_id, eid)| (raw_id.as_str(), eid.as_str()));
        let raw_id_owned = raw_match.as_ref().map(|(raw_id, _)| raw_id.clone());
        let mut out: Vec<(Value, Option<String>)> = Vec::new();
        for e in self.entities.iter() {
            if let Some(matched_variant) = self.entity_match(
                e,
                &needle,
                raw_ref,
                category,
                kind,
                rarity,
                include_unresolved,
            ) {
                out.push((e.clone(), matched_variant));
            }
        }
        match sort.unwrap_or("name") {
            "relevance" => out.sort_by(|a, b| {
                Self::relevance_score(&a.0, &needle)
                    .cmp(&Self::relevance_score(&b.0, &needle))
                    .then_with(|| {
                        a.0.get("display_name")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .cmp(
                                &b.0.get("display_name")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_ascii_lowercase(),
                            )
                    })
                    .then_with(|| {
                        a.0.get("id")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .cmp(b.0.get("id").and_then(|x| x.as_str()).unwrap_or(""))
                    })
            }),
            "rarity" => out.sort_by(|a, b| {
                b.0.get("rarity")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0)
                    .cmp(&a.0.get("rarity").and_then(|x| x.as_u64()).unwrap_or(0))
                    .then_with(|| {
                        a.0.get("display_name")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .cmp(
                                &b.0.get("display_name")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_ascii_lowercase(),
                            )
                    })
                    .then_with(|| {
                        a.0.get("id")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .cmp(b.0.get("id").and_then(|x| x.as_str()).unwrap_or(""))
                    })
            }),
            "id" => out.sort_by(|a, b| {
                a.0.get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .cmp(b.0.get("id").and_then(|x| x.as_str()).unwrap_or(""))
            }),
            _ => out.sort_by(|a, b| {
                a.0.get("display_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .cmp(
                        &b.0.get("display_name")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                    )
                    .then_with(|| {
                        a.0.get("id")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .cmp(b.0.get("id").and_then(|x| x.as_str()).unwrap_or(""))
                    })
            }),
        }
        let mut result: Vec<Value> = out
            .into_iter()
            .map(|(mut e, mv)| {
                if let Some(obj) = e.as_object_mut() {
                    if let Some(v) = mv {
                        obj.insert("matched_variant".into(), Value::String(v));
                    }
                }
                e
            })
            .collect();
        let raw_matched_in_result = raw_id_owned.as_ref().map_or(false, |raw_id| {
            result.iter().any(|e| {
                e.get("matched_variant").and_then(|x| x.as_str()) == Some(raw_id.as_str())
            })
        });
        let summary_match = if raw_matched_in_result {
            raw_id_owned.clone()
        } else if !needle.is_empty() {
            result.iter().find_map(|e| {
                e.get("matched_variant")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            })
        } else {
            None
        };
        (result.drain(..).collect(), summary_match)
    }

    /// Facet totals for the selector category rail: `counts_by_category`
    /// ignores the category filter (applying search/kind/rarity) and includes
    /// an empty-string key for the unfiltered total; `counts_by_rarity` counts
    /// entities matching each rarity 1..=5 independent of the rarity filter.
    pub fn facets(
        &self,
        q: Option<&str>,
        category: Option<&str>,
        kind: Option<&str>,
        rarity: Option<u32>,
        include_unresolved: bool,
    ) -> (BTreeMap<String, u64>, BTreeMap<u32, u64>) {
        let needle = q.unwrap_or("").trim().to_ascii_lowercase();
        let raw_match = self.raw_match(&needle);
        let raw_ref = raw_match
            .as_ref()
            .map(|(raw_id, eid)| (raw_id.as_str(), eid.as_str()));
        let mut by_category: BTreeMap<String, u64> = BTreeMap::new();
        let mut by_rarity: BTreeMap<u32, u64> = BTreeMap::new();
        let mut all_categories = 0u64;
        for e in &self.entities {
            if self
                .entity_match(
                    e,
                    &needle,
                    raw_ref,
                    None,
                    kind,
                    rarity,
                    include_unresolved,
                )
                .is_some()
            {
                let c = e
                    .get("category")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                *by_category.entry(c).or_insert(0) += 1;
                all_categories += 1;
            }
        }
        by_category.insert(String::new(), all_categories);
        for r in 1..=5u32 {
            let count = self
                .entities
                .iter()
                .filter(|e| {
                    self.entity_match(
                        e,
                        &needle,
                        raw_ref,
                        category,
                        kind,
                        Some(r),
                        include_unresolved,
                    )
                    .is_some()
                })
                .count() as u64;
            by_rarity.insert(r, count);
        }
        (by_category, by_rarity)
    }
}

#[derive(Clone, Debug)]
pub struct RewardCheck {
    pub item_id: String,
    pub entity_id: Option<String>,
    pub entity_name: Option<String>,
    pub variant_name: Option<String>,
    pub display_name: String,
    pub icon_url: Option<String>,
    pub category: Option<String>,
    pub rarity: Option<u32>,
    pub equipment_level: Option<u32>,
    pub slot_label: Option<String>,
    pub reward_class: String,
    pub count: u64,
    pub grantable: bool,
    pub character_id: Option<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SelectionExpectation<'a> {
    pub entity_id: Option<&'a str>,
    pub rarity: Option<u32>,
    pub equipment_level: Option<u32>,
}

/// Validate one attachment independently of frontend filtering.
pub fn validate_reward_item(
    cat: &EntityCatalog,
    item_id: &str,
    count: u64,
    expectation: &SelectionExpectation<'_>,
    protected_ids: &HashSet<String>,
) -> RewardCheck {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let id = item_id.trim();
    if id.is_empty() || id.parse::<u64>().is_err() {
        errors.push(format!("attachment item_id '{item_id}' is not numeric"));
    }
    if count == 0 || count > 9999 {
        errors.push(format!("attachment {id} count must be 1..=9999"));
    }
    let Some(raw) = cat.raw(id) else {
        errors.push(format!(
            "attachment item {id} does not exist in the authored catalog"
        ));
        return RewardCheck {
            item_id: id.to_string(),
            entity_id: None,
            entity_name: None,
            variant_name: None,
            display_name: format!("Item {id}"),
            icon_url: None,
            category: None,
            rarity: None,
            equipment_level: None,
            slot_label: None,
            reward_class: "unknown".into(),
            count,
            grantable: false,
            character_id: None,
            warnings,
            errors,
        };
    };
    let entity = cat.entity_for_raw(id).cloned();
    let entity_id = raw
        .get("entity_id")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    if entity_id.is_none() {
        errors.push(
            raw.get("unresolved_reason")
                .and_then(|x| x.as_str())
                .unwrap_or("attachment is an unresolved catalog record and is not grantable")
                .to_string(),
        );
    }
    if let Some(eid) = expectation.entity_id {
        if entity_id.as_deref() != Some(eid) {
            errors.push(format!(
                "selected variant {id} does not belong to selected entity {eid}"
            ));
        }
    }
    let variant = entity
        .as_ref()
        .and_then(|e| cat.variant_for_raw(e, id))
        .cloned()
        .unwrap_or(Value::Null);
    let v_rarity = variant
        .get("rarity")
        .and_then(|x| x.as_u64())
        .map(|x| x as u32)
        .or_else(|| raw.get("rarity").and_then(|x| x.as_u64()).map(|x| x as u32));
    let v_level = variant
        .get("equipment_level")
        .and_then(|x| x.as_u64())
        .map(|x| x as u32);
    if let Some(r) = expectation.rarity {
        if v_rarity != Some(r) {
            errors.push(format!(
                "selected rarity {r} does not match variant {id} rarity {:?}",
                v_rarity
            ));
        }
    }
    if let Some(l) = expectation.equipment_level {
        if v_level != Some(l) {
            errors.push(format!(
                "selected equipment level {l} does not match variant {id} level {:?}",
                v_level
            ));
        }
    }
    let grantable = variant
        .get("grantable")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let reward_class = variant
        .get("reward_class")
        .and_then(|x| x.as_str())
        .unwrap_or("unsupported")
        .to_string();
    if entity_id.is_some() && !grantable {
        errors.push(format!(
            "attachment item {id} ({reward_class}) is not a supported direct reward"
        ));
    }
    // Authored hold limit bounds.
    if let Some(limit) = raw
        .get("raw_fields")
        .and_then(|f| f.get("hold_limit"))
        .or_else(|| raw.get("hold_limit"))
        .and_then(|x| x.as_u64())
    {
        if limit > 0 && count > limit {
            errors.push(format!(
                "attachment {id} count {count} exceeds authored hold limit {limit}"
            ));
        }
    }
    let entity_kind = entity
        .as_ref()
        .and_then(|e| e.get("kind"))
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let character_id = if reward_class == "character_acquisition" {
        let param_cid = raw
            .get("param")
            .and_then(|x| x.as_array())
            .and_then(|a| a.first())
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                raw.get("raw_fields")
                    .and_then(|f| f.get("param"))
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.first())
                    .map(|x| x.to_string())
            });
        if entity_kind != "character" {
            errors.push(format!(
                "character acquisition item {id} is not linked to a canonical character entity"
            ));
        }
        if count > 1 {
            errors.push(format!(
                "character acquisition item {id} must be sent with quantity 1"
            ));
        }
        let entity_char = entity
            .as_ref()
            .and_then(|e| e.get("character_id"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        if param_cid.is_some() && entity_char.is_some() && param_cid != entity_char {
            errors.push(format!(
                "character acquisition item {id} param {:?} does not match canonical character {:?}",
                param_cid, entity_char
            ));
        }
        param_cid
    } else {
        None
    };
    if protected_ids.contains(id) {
        warnings.push(format!(
            "Protected progression item: exact quantity is sent without reward-policy multipliers"
        ));
    }
    if raw.get("description_status").and_then(|x| x.as_str()) == Some("unresolved_params") {
        warnings.push(
            "Description has unresolved authoring placeholders; raw description retained".into(),
        );
    }
    if variant.get("icon_resolution").and_then(|x| x.as_str()) == Some("sibling_consensus") {
        warnings.push(format!(
            "Artwork resolved by canonical sibling consensus; raw icon path retained ({})",
            variant
                .get("icon_raw_path")
                .and_then(|x| x.as_str())
                .unwrap_or("unknown")
        ));
    }
    let display_name = variant
        .get("display_name")
        .or_else(|| variant.get("name"))
        .and_then(|x| x.as_str())
        .or_else(|| raw.get("name").and_then(|x| x.as_str()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("Item {id}"));
    RewardCheck {
        item_id: id.to_string(),
        entity_name: entity
            .as_ref()
            .and_then(|e| e.get("display_name"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        entity_id,
        variant_name: variant
            .get("name")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        display_name,
        icon_url: variant
            .get("icon_url")
            .or_else(|| raw.get("icon_url"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        category: raw
            .get("category")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        rarity: v_rarity,
        equipment_level: v_level,
        slot_label: variant
            .get("slot_label")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        reward_class,
        count,
        grantable,
        character_id,
        warnings,
        errors,
    }
}

/// Read the owned character roster for a staged account if present.
pub fn owned_roster(data_dir: &Path, account: &str) -> Vec<u32> {
    let path = data_dir.join(format!("progress_{account}_chars.json"));
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<u32>>(&b).ok())
        .unwrap_or_default()
}

/// Resolve an equipment set selection to one variant per piece; returns one
/// entry per piece or a list of per-piece errors when the combination is not
/// uniformly valid.
pub fn resolve_set_selection(
    cat: &EntityCatalog,
    set_entity_id: &str,
    rarity: Option<u32>,
    level: Option<u32>,
) -> Result<(Value, Vec<Value>), Vec<String>> {
    let Some(set) = cat.entity(set_entity_id) else {
        return Err(vec![format!("unknown implement set '{set_entity_id}'")]);
    };
    if set.get("kind").and_then(|x| x.as_str()) != Some("implement_set") {
        return Err(vec![format!(
            "entity '{set_entity_id}' is not an implement set"
        )]);
    }
    let piece_ids: Vec<String> = set
        .get("pieces")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    if piece_ids.is_empty() {
        return Err(vec!["implement set has no verified pieces".into()]);
    }
    let mut chosen = Vec::new();
    let mut errors = Vec::new();
    for pid in &piece_ids {
        let Some(piece) = cat.entity(pid) else {
            errors.push(format!("missing piece entity {pid}"));
            continue;
        };
        let variants = piece
            .get("variants")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        let valid: Vec<&Value> = variants
            .iter()
            .filter(|v| {
                v.get("grantable").and_then(|x| x.as_bool()) == Some(true)
                    && rarity
                    .map(|r| v.get("rarity").and_then(|x| x.as_u64()) == Some(r as u64))
                    .unwrap_or(true)
                    && level
                        .map(|l| {
                            v.get("equipment_level").and_then(|x| x.as_u64()) == Some(l as u64)
                        })
                        .unwrap_or(true)
            })
            .collect();
        if valid.len() != 1 {
            errors.push(format!(
                "piece {} ({}) has {} valid variant(s) for rarity {:?}, level {:?}",
                piece
                    .get("display_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or(pid),
                pid,
                valid.len(),
                rarity,
                level
            ));
            continue;
        }
        let v = valid[0];
        chosen.push(json!({
            "piece_entity_id": pid,
            "item_id": v.get("item_id"),
            "variant_id": v.get("variant_id"),
            "display_name": v.get("display_name"),
            "rarity": v.get("rarity"),
            "equipment_level": v.get("equipment_level"),
            "slot_label": v.get("slot_label"),
            "icon_url": v.get("icon_url"),
        }));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok((set.clone(), chosen))
}

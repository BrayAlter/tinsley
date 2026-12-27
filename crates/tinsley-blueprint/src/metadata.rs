//! Centralized Silver Palace metadata resolution.
//!
//! Loaded once from `data/blueprint/metadata.json` (generated offline by
//! `tools/blueprint/extract_metadata.py` from local authored tables and the
//! extracted English localization table). Resolution is read-only and never
//! invents names: a missing authored value returns `None` so callers can keep
//! an explicit unresolved technical-ID fallback.

use crate::config::Config;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct QuestMeta {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub area: Option<String>,
    #[serde(default)]
    pub category_id: Option<u32>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub set_id: Option<u32>,
    #[serde(default)]
    pub set_name: Option<String>,
    #[serde(default)]
    pub set_title: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub world_id: Option<u32>,
    #[serde(default)]
    pub subregion_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct StepMeta {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub jump_id: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ActionMeta {
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CurrencyMeta {
    #[serde(default)]
    pub money_type: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub name_id: Option<u64>,
    #[serde(default)]
    pub item_id: Option<u64>,
    #[serde(default)]
    pub premium: bool,
    #[serde(default)]
    pub icon_atlas_path: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct MapMeta {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub world_id: Option<u32>,
    #[serde(default)]
    pub region_name: Option<String>,
    #[serde(default)]
    pub subregion_name: Option<String>,
    #[serde(default)]
    pub module_type: Option<i32>,
    #[serde(default)]
    pub bsubregion: bool,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub level_path: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

impl MapMeta {
    pub fn kind_label(&self) -> Option<&'static str> {
        match self.kind.as_deref()? {
            "world" => Some("World map"),
            "quest" => Some("Quest map"),
            "dungeon" => Some("Dungeon instance"),
            "character_creation" => Some("Character creation"),
            "instance" => Some("Instance map"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CategoryMeta {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct TerminologyMeta {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Metadata {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub generated_by: Option<String>,
    #[serde(default)]
    pub sources: Value,
    #[serde(default)]
    pub localization: Value,
    #[serde(default)]
    pub categories: HashMap<String, CategoryMeta>,
    #[serde(default)]
    pub task_sets: HashMap<String, Value>,
    #[serde(default)]
    pub quests: HashMap<String, QuestMeta>,
    #[serde(default)]
    pub steps: HashMap<String, StepMeta>,
    #[serde(default)]
    pub actions: HashMap<String, ActionMeta>,
    #[serde(default)]
    pub currencies: HashMap<String, CurrencyMeta>,
    #[serde(default)]
    pub regions: HashMap<String, Value>,
    #[serde(default)]
    pub subregions: HashMap<String, Value>,
    #[serde(default)]
    pub maps: HashMap<String, MapMeta>,
    #[serde(default)]
    pub terminology: HashMap<String, TerminologyMeta>,
    #[serde(default)]
    pub coverage: Value,
    /// Runtime-only state (not serialized as part of the authored dataset).
    #[serde(skip)]
    pub loaded: bool,
    #[serde(skip)]
    pub loaded_from: Option<String>,
}

/// Local authored datasets may carry explicit `name` fields (tasks.json,
/// map_teams.json). They are secondary to metadata.json but still authored
/// data, so use them as a fallback when the centralized table has no name.
fn overlay_legacy_authored_names(cfg: &Config, meta: &mut Metadata) {
    if let Ok(raw) = std::fs::read(cfg.data_dir.join("tasks.json")) {
        if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
            if let Some(tasks) = v.get("tasks").and_then(|t| t.as_object()) {
                for (id, t) in tasks {
                    let Some(name) = t
                        .get("name")
                        .and_then(|n| n.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    match meta.quests.get_mut(id) {
                        Some(q) => {
                            if q.name.is_none() {
                                q.name = Some(name.to_string());
                                if q.source.is_none() {
                                    q.source = Some("tasks_json_name".into());
                                }
                            }
                        }
                        None => {
                            meta.quests.insert(
                                id.clone(),
                                QuestMeta {
                                    id: id.parse().unwrap_or(0),
                                    name: Some(name.to_string()),
                                    source: Some("tasks_json_name".into()),
                                    kind: Some("quest".into()),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                }
            }
        }
    }
    if let Ok(raw) = std::fs::read(cfg.data_dir.join("map_teams.json")) {
        if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
            if let Some(maps) = v.get("maps").and_then(|m| m.as_object()) {
                for (id, m) in maps {
                    let Some(name) = m
                        .get("name")
                        .or_else(|| m.get("map_name"))
                        .and_then(|n| n.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    match meta.maps.get_mut(id) {
                        Some(existing) => {
                            if existing.name.is_none() {
                                existing.name = Some(name.to_string());
                                if existing.source.is_none() {
                                    existing.source = Some("map_teams_name".into());
                                }
                            }
                        }
                        None => {
                            meta.maps.insert(
                                id.clone(),
                                MapMeta {
                                    id: id.parse().unwrap_or(0),
                                    name: Some(name.to_string()),
                                    source: Some("map_teams_name".into()),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                }
            }
        }
    }
}

impl Metadata {
    pub fn load(cfg: &Config) -> Self {
        let candidates = [
            cfg.data_dir.join("blueprint").join("metadata.json"),
            cfg.repo_root.join("data").join("blueprint").join("metadata.json"),
        ];
        for path in candidates {
            if !path.is_file() {
                continue;
            }
            match std::fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Metadata>(&b).ok())
            {
                Some(mut m) => {
                    m.loaded = true;
                    m.loaded_from = Some(path.to_string_lossy().into_owned());
                    overlay_legacy_authored_names(cfg, &mut m);
                    tracing::info!(
                        path = %path.display(),
                        quests = m.quests.len(),
                        currencies = m.currencies.len(),
                        maps = m.maps.len(),
                        "loaded semantic metadata"
                    );
                    return m;
                }
                None => {
                    tracing::warn!(path = %path.display(), "semantic metadata file could not be parsed");
                }
            }
        }
        let mut m = Self::default();
        overlay_legacy_authored_names(cfg, &mut m);
        tracing::warn!("semantic metadata unavailable; Blueprint will use authored name fields when present and technical-ID fallbacks otherwise");
        m
    }

    pub fn quest(&self, id: &str) -> Option<&QuestMeta> {
        self.quests.get(id)
    }

    pub fn quest_name(&self, id: &str) -> Option<&str> {
        self.quests
            .get(id)
            .and_then(|q| q.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn quest_display(&self, id: &str) -> String {
        self.quest_name(id)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Quest #{id}"))
    }

    pub fn currency(&self, money_type: &str) -> Option<&CurrencyMeta> {
        self.currencies.get(money_type)
    }

    pub fn currency_name(&self, money_type: &str) -> Option<&str> {
        self.currencies
            .get(money_type)
            .and_then(|c| c.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn currency_display(&self, money_type: &str) -> String {
        self.currency_name(money_type)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Money type {money_type}"))
    }

    pub fn map(&self, map_id: &str) -> Option<&MapMeta> {
        self.maps.get(map_id)
    }

    pub fn map_name(&self, map_id: &str) -> Option<&str> {
        self.maps
            .get(map_id)
            .and_then(|m| m.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn map_display(&self, map_id: &str) -> String {
        self.map_name(map_id)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Location #{map_id}"))
    }

    pub fn terminology_label(&self, key: &str, fallback: &str) -> String {
        self.terminology
            .get(key)
            .map(|t| t.label.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
            .to_string()
    }

    pub fn terminology_json(&self) -> Value {
        serde_json::to_value(&self.terminology).unwrap_or(Value::Null)
    }
}

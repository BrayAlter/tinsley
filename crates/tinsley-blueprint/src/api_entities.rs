//! Canonical catalog entity, raw record and equipment-set resolution endpoints.

use crate::entities::{load_entities, resolve_set_selection};
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

fn require_any(_auth: &crate::auth::AuthUser) -> ApiResult<()> {
    Ok(())
}

#[derive(Deserialize, Default)]
pub struct EntityQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub kind: Option<String>,
    pub rarity: Option<u32>,
    pub sort: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub include_unresolved: Option<bool>,
    pub full: Option<bool>,
}

fn compact_entity(mut e: Value) -> Value {
    if let Some(obj) = e.as_object_mut() {
        obj.remove("technical");
        obj.remove("provenance");
        obj.remove("raw_record_ids");
        let mut variants = Vec::new();
        if let Some(vars) = obj.get("variants").and_then(|v| v.as_array()) {
            for v in vars {
                let keep = [
                    "variant_id",
                    "item_id",
                    "record_type",
                    "name",
                    "display_name",
                    "rarity",
                    "drop_level",
                    "equipment_level",
                    "slot",
                    "slot_label",
                    "subtype",
                    "set_id",
                    "icon",
                    "icon_url",
                    "icon_resolution",
                    "grantable",
                    "reward_class",
                    "description_status",
                    "summary",
                ];
                let mut o = serde_json::Map::new();
                for k in keep {
                    if let Some(val) = v.get(k) {
                        o.insert(k.to_string(), val.clone());
                    }
                }
                if let Some(desc) = v
                    .get("description_resolved")
                    .or_else(|| v.get("description"))
                {
                    o.insert("description_preview".into(), desc.clone());
                }
                variants.push(Value::Object(o));
            }
        }
        if !variants.is_empty() {
            obj.insert("variants".into(), Value::Array(variants));
        }
    }
    e
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Query(q): Query<EntityQuery>,
) -> ApiResult<Json<Value>> {
    require_any(&auth)?;
    let cat = load_entities(&st.cfg);
    let include_unresolved = q.include_unresolved.unwrap_or(false);
    let full = q.full.unwrap_or(false);
    let (entities, matched_variant) = cat.query(
        q.q.as_deref(),
        q.category.as_deref().filter(|s| !s.is_empty()),
        q.kind.as_deref().filter(|s| !s.is_empty()),
        q.rarity,
        include_unresolved,
        q.sort.as_deref(),
    );
    let total = entities.len();
    let limit = q.limit.unwrap_or(60).clamp(1, 200);
    let offset = q.offset.unwrap_or(0);
    let page: Vec<Value> = entities
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|e| if full { e } else { compact_entity(e) })
        .collect();
    let page_len = page.len();
    let next_offset = offset + page_len;
    let (counts_by_category, counts_by_rarity) = cat.facets(
        q.q.as_deref(),
        q.category.as_deref().filter(|s| !s.is_empty()),
        q.kind.as_deref().filter(|s| !s.is_empty()),
        q.rarity,
        include_unresolved,
    );
    Ok(Json(json!({
        "total": total,
        "limit": limit,
        "offset": offset,
        "next_offset": next_offset,
        "has_more": next_offset < total,
        "entities": page,
        "matched_variant": matched_variant,
        "counts_by_category": counts_by_category,
        "counts_by_rarity": counts_by_rarity,
        "counts": cat.counts,
        "raw_record_count": cat.raw_records.len(),
        "canonical_entity_count": cat.entities.len(),
        "schema": cat.schema,
    })))
}

pub async fn detail(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_any(&auth)?;
    let cat = load_entities(&st.cfg);
    let Some(entity) = cat.entity(&id) else {
        return Err(ApiError::not_found(format!(
            "canonical entity '{id}' not found"
        )));
    };
    let mut v = entity.clone();
    if let Some(obj) = v.as_object_mut() {
        obj.insert("catalog".into(), cat.meta());
    }
    Ok(Json(v))
}

pub async fn raw_index(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
) -> ApiResult<Json<Value>> {
    require_any(&auth)?;
    let cat = load_entities(&st.cfg);
    Ok(Json(json!({
        "schema": cat.schema,
        "generated_by": cat.generated_by,
        "counts": cat.counts,
        "rules": cat.rules,
        "sources": cat.sources,
        "raw_record_count": cat.raw_records.len(),
        "corrections": cat.corrections,
        "set_artwork_corrections": cat.set_artwork_corrections,
        "set_artwork_corrections_count": cat.set_artwork_corrections.len(),
        "unresolved": cat.unresolved,
    })))
}

pub async fn raw(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_any(&auth)?;
    let cat = load_entities(&st.cfg);
    let Some(record) = cat.raw(&id) else {
        return Err(ApiError::not_found(format!(
            "raw catalog record '{id}' not found"
        )));
    };
    let entity = record
        .get("entity_id")
        .and_then(|x| x.as_str())
        .and_then(|eid| cat.entity(eid))
        .cloned();
    Ok(Json(json!({
        "raw": record,
        "entity": entity,
        "variant": record.get("entity_id").and_then(|x| x.as_str()).and_then(|eid| cat.entity(eid)).and_then(|e| cat.variant_for_raw(e, &id)).cloned(),
        "catalog": {"schema": cat.schema, "generated_by": cat.generated_by, "counts": cat.counts},
    })))
}

#[derive(Deserialize)]
pub struct SetResolveReq {
    pub entity_id: String,
    #[serde(default)]
    pub rarity: Option<u32>,
    #[serde(default)]
    pub equipment_level: Option<u32>,
}

pub async fn resolve_set(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Json(req): Json<SetResolveReq>,
) -> ApiResult<Json<Value>> {
    require_any(&auth)?;
    let cat = load_entities(&st.cfg);
    match resolve_set_selection(&cat, &req.entity_id, req.rarity, req.equipment_level) {
        Ok((set, chosen)) => Ok(Json(json!({
            "ok": true,
            "set": {
                "id": set.get("id"),
                "name": set.get("display_name"),
                "icon_url": set.get("icon_url"),
            },
            "selection": {"rarity": req.rarity, "equipment_level": req.equipment_level},
            "attachments": chosen,
            "complete": true,
        }))),
        Err(errors) => Ok(Json(json!({
            "ok": false,
            "error": "incompatible or incomplete equipment set selection",
            "errors": errors,
            "attachments": [],
        }))),
    }
}

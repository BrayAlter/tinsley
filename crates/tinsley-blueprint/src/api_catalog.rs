//! Game catalog endpoints.

use crate::catalog::{asset_content_type, category_label, find_asset, load_catalog, CatalogItem};
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

fn require_any(_auth: &crate::auth::AuthUser) -> ApiResult<()> {
    Ok(())
}

pub async fn meta(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    require_any(&auth)?;
    let cat = load_catalog(&st.cfg);
    let canonical = crate::entities::load_entities(&st.cfg);
    let meta = canonical.meta();
    let total = cat.items.len();
    let categories: Vec<serde_json::Value> = crate::catalog::CATEGORY_IDS
        .iter()
        .map(|(id, label)| {
            json!({
                "id": id,
                "label": label,
                "count": cat.category_counts.get(*id).copied().unwrap_or(0),
            })
        })
        .collect();
    Ok(Json(json!({
        "categories": categories,
        "rarities": cat.rarities,
        "total": total,
        "raw_catalog_records": total,
        "canonical_entities": meta.get("counts").and_then(|c| c.get("canonical_entities")),
        "canonical": meta,
        "provenance": cat.provenance,
    })))
}

#[derive(Deserialize, Default)]
pub struct CatalogQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub rarity: Option<u32>,
    pub sort: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Query(q): Query<CatalogQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    require_any(&auth)?;
    let cat = load_catalog(&st.cfg);
    let needle = q.q.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    let category = q.category.as_deref().filter(|c| !c.is_empty());
    let mut items: Vec<&CatalogItem> = cat
        .items
        .iter()
        .filter(|it| {
            if let Some(c) = category {
                if it.category != c {
                    return false;
                }
            }
            if let Some(r) = q.rarity {
                if it.rarity != Some(r) {
                    return false;
                }
            }
            if !needle.is_empty() {
                let hay = format!(
                    "{} {} {}",
                    it.id,
                    it.name,
                    it.description.clone().unwrap_or_default()
                )
                .to_ascii_lowercase();
                if !hay.contains(&needle) {
                    return false;
                }
            }
            true
        })
        .collect();
    match q.sort.as_deref().unwrap_or("id") {
        "name" => items.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        }),
        "rarity" => items.sort_by(|a, b| {
            a.rarity
                .unwrap_or(0)
                .cmp(&b.rarity.unwrap_or(0))
                .then_with(|| a.id.parse::<u64>().ok().cmp(&b.id.parse::<u64>().ok()))
        }),
        _ => items.sort_by(|a, b| {
            a.id.parse::<u64>()
                .ok()
                .cmp(&b.id.parse::<u64>().ok())
                .then_with(|| a.id.cmp(&b.id))
        }),
    }
    let total = items.len();
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or(0);
    let page: Vec<&CatalogItem> = items.into_iter().skip(offset).take(limit).collect();
    Ok(Json(json!({
        "total": total,
        "items": page,
    })))
}

pub async fn detail(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    require_any(&auth)?;
    let cat = load_catalog(&st.cfg);
    let Some(&idx) = cat.by_id.get(&id) else {
        return Err(ApiError::not_found(format!("catalog item {id} not found")));
    };
    let item = &cat.items[idx];
    let raw = cat.raw.get(&id).cloned().unwrap_or(serde_json::Value::Null);
    let related: Vec<serde_json::Value> = cat
        .items
        .iter()
        .filter(|o| o.id != id && o.category == item.category)
        .take(12)
        .map(|o| {
            json!({
                "id": o.id,
                "name": o.name,
                "category": o.category,
            })
        })
        .collect();
    let mut v = serde_json::to_value(item).map_err(ApiError::from)?;
    if let Some(obj) = v.as_object_mut() {
        obj.insert("fields".into(), raw);
        obj.insert("related".into(), json!(related));
        obj.insert(
            "provenance".into(),
            json!({
                "item": item.provenance,
                "catalog": cat.provenance,
                "category_label": category_label(&item.category),
            }),
        );
    }
    Ok(Json(v))
}

pub async fn asset(
    State(st): State<Arc<AppState>>,
    auth: crate::auth::AuthUser,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    require_any(&auth)?;
    let cat = load_catalog(&st.cfg);
    let Some(path) = find_asset(&cat.assets_dirs, &name) else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "ASSET_NOT_FOUND",
            format!(
                "no extracted asset '{name}' exists in the local asset directories; icon_url is null for items without a mapped asset (see /api/catalog/meta provenance)"
            ),
        ));
    };
    let bytes = std::fs::read(&path)?;
    let ct = asset_content_type(&name);
    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ct)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    Ok(resp)
}

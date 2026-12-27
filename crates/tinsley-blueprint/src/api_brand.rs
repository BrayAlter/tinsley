//! Public, read-only branding artwork for the unauthenticated login experience.
//!
//! Only a fixed allowlist of files from the local, gitignored `blueprint/brand`
//! directory can be served. No directory listing, no caller-supplied path, and no
//! fallback to catalog assets, which remain behind authentication.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::AppState;

const LOGIN_ART_CANDIDATES: &[(&str, &str)] = &[
    ("login-art.webp", "image/webp"),
    ("login-art.png", "image/png"),
    ("login-art.jpg", "image/jpeg"),
    ("login-art-fallback.png", "image/png"),
];

pub async fn login_art(State(st): State<Arc<AppState>>) -> ApiResult<Response> {
    let dir = st.cfg.brand_dir();
    for (name, content_type) in LOGIN_ART_CANDIDATES {
        let path = dir.join(name);
        if !path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&path)?;
        if bytes.is_empty() || bytes.len() > 12 * 1024 * 1024 {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "BRAND_ASSET_INVALID",
                "The local login artwork is empty or too large.",
            ));
        }
        let resp = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, *content_type)
            .header(header::CACHE_CONTROL, "private, max-age=300")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        return Ok(resp);
    }
    Err(ApiError::new(
        StatusCode::NOT_FOUND,
        "BRAND_ASSET_NOT_FOUND",
        "No local login artwork is configured. The login page will use its built-in fallback composition.",
    ))
}

/// Advertises which local branding files exist without exposing paths or bytes.
/// This is intentionally tiny and unauthenticated so the shell can choose a
/// graceful fallback before requesting the image.
pub async fn status(State(st): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let dir = st.cfg.brand_dir();
    let login_art = LOGIN_ART_CANDIDATES
        .iter()
        .find(|(name, _)| dir.join(name).is_file())
        .map(|(name, _)| format!("/api/brand/login-art?v={name}"))
        .unwrap_or_default();
    Json(json!({
        "login_art_url": if login_art.is_empty() { serde_json::Value::Null } else { login_art.into() },
        "provenance": "Local private branding asset. Not for redistribution.",
    }))
}

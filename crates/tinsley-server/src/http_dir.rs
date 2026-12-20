//! HTTP directory server.
//!
//! Serves the endpoints the client queries before it connects to the gateway:
//!
//! * `GET /query_client_url` and `GET /1.0/Release/query_client_url` - global URL lookup
//! * `GET /server_info` and `GET /1.0/Release/server_info` - directory record list
//! * `GET /1.0/Release/queryversionres` - hot-update manifest (empty = no update)
//! * `GET /1.0/Release` - in-game notices (empty)

use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tracing::{error, info, warn};

use crate::config::Config;

pub struct AppState {
    pub cfg: Config,
    pub manifest_path: std::path::PathBuf,
}

const REGION_WORLDS: [(&str, u32, &str); 5] = [
    ("CN", 975, "CN"),
    ("NA", 979, "Americas"),
    ("ASIA", 976, "Asia"),
    ("EU", 978, "Europe"),
    ("HMT", 977, "HK,MO,TW"),
];

pub fn router(cfg: Config) -> Router {
    let manifest_path = cfg.data_dir.join("manifest.json");
    let state = Arc::new(AppState { cfg, manifest_path });
    Router::new()
        .route("/query_client_url", get(query_client_url))
        .route("/1.0/Release/query_client_url", get(query_client_url))
        .route("/server_info", get(server_info))
        .route("/1.0/Release/server_info", get(server_info))
        .route("/1.0/Release/queryversionres", get(query_version_res))
        .route("/1.0/Release", get(notices))
        .route("/gacha/redirect", get(|| async { "ok" }))
        .fallback(catch_all)
        .with_state(state)
}

async fn query_client_url(
    State(st): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    info!("query_client_url {:?}", q);
    let cfg = &st.cfg;
    let base = cfg.base_url();
    let urls = json!({
        "AnnouncementUrl": base,
        "GachaRecordUrl": format!("{base}/gacha/redirect"),
        "HotUpdateUrl": base,
        "ServerUrl": format!("{base}/server_info"),
    });
    let mut regions = serde_json::Map::new();
    for (region, default_world, default_name) in REGION_WORLDS {
        let (world, name) = if region == cfg.region {
            (cfg.world_id, cfg.world_name.clone())
        } else {
            (default_world, default_name.to_string())
        };
        regions.insert(
            region.to_string(),
            json!({ "urls": urls, "worlds": [{ "world": world, "name": name }] }),
        );
    }
    Json(json!({
        "ReqResult": "OK",
        "ErrorCode": "",
        "Ext": "",
        "Data": {
            "configured": true,
            "audit": false,
            "area": cfg.region,
            "ea": false,
            "region": "glb_release",
            "urls": regions,
        }
    }))
}

async fn server_info(
    State(st): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    info!("server_info {:?}", q);
    let cfg = &st.cfg;
    let addr = json!({ "ip": cfg.public_host, "port": cfg.gate_port });
    // Shape taken from the live directory service: a top-level `Code`
    // (0 = ok) plus `server_info` records; the C++ NetCommon layer treats any
    // other shape as a failed directory lookup.
    let record = json!({
        "world_id": cfg.world_id,
        "name": cfg.world_name,
        "branch": cfg.branch,
        "tag": cfg.tag,
        "status": 1,
        "private": 0,
        "addr": addr,
        "addrs": [addr],
        "region": cfg.region,
    });
    Json(json!({
        "Code": 0,
        "ErrorMsg": "",
        "server_info": [record],
        "auth_info": { "phone": "", "mail": "" },
    }))
}

/// Refuse to serve a manifest that does not exactly cover the local files.
///
/// The client deletes every local package missing from the manifest ("extra")
/// and every package whose hash mismatches, so a manifest that disagrees with
/// disk is destructive. Only possible when the client's Saved folder is set.
fn manifest_is_safe(st: &AppState, entry: &Value) -> Result<(), String> {
    let saved = match &st.cfg.saved_dir {
        Some(s) => s,
        None => return Ok(()),
    };
    let paks = saved.join("PersistentDownloadDir").join("Paks");
    if !paks.is_dir() {
        return Ok(());
    }
    let mut listed: HashMap<&str, u64> = HashMap::new();
    if let Some(fi) = entry.get("fileinfo").and_then(Value::as_array) {
        for e in fi {
            if let (Some(name), Some(size)) = (
                e.get("filename").and_then(Value::as_str),
                e.get("size").and_then(Value::as_u64),
            ) {
                listed.insert(name, size);
            }
        }
    }
    let mut zipped: HashSet<&str> = HashSet::new();
    if let Some(zi) = entry.get("zipinfo").and_then(Value::as_array) {
        for z in zi {
            if let Some(paks) = z.get("paks").and_then(Value::as_array) {
                for p in paks {
                    if let Some(name) = p.as_str() {
                        zipped.insert(name);
                    }
                }
            }
        }
    }
    let mut seen = 0usize;
    let dirs = fs::read_dir(&paks).map_err(|e| format!("read_dir: {e}"))?;
    for d in dirs.flatten() {
        let dp = d.path();
        if !dp.is_dir() {
            continue;
        }
        let files = fs::read_dir(&dp).map_err(|e| format!("read_dir: {e}"))?;
        for f in files.flatten() {
            let fp = f.path();
            let meta = match fs::metadata(&fp) {
                Ok(m) if m.is_file() => m,
                _ => continue,
            };
            let name = f.file_name().to_string_lossy().into_owned();
            seen += 1;
            match listed.get(name.as_str()) {
                None => {
                    return Err(format!(
                        "local file not listed: {}/{}",
                        d.file_name().to_string_lossy(),
                        name
                    ))
                }
                Some(&size) if size != meta.len() => {
                    return Err(format!(
                        "size mismatch: {}/{}",
                        d.file_name().to_string_lossy(),
                        name
                    ))
                }
                _ => {}
            }
            if !zipped.contains(name.as_str()) {
                return Err(format!("file not in any zipinfo: {name}"));
            }
        }
    }
    if seen != listed.len() {
        return Err(format!(
            "count mismatch: local={seen} manifest={}",
            listed.len()
        ));
    }
    Ok(())
}

async fn query_version_res(
    State(st): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    info!("queryversionres {:?}", q);
    // The C++ startup-update stage sends no uuid and only looks for StartUp
    // urgent patches; it is happy with an empty Data array. The Lua
    // version-update stage (uuid=HotUpdate_User) needs the full manifest.
    let empty = json!({ "ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": [] });
    if !q.contains_key("uuid") || !st.manifest_path.exists() {
        return Json(empty).into_response();
    }
    let raw = match fs::read(&st.manifest_path) {
        Ok(r) => r,
        Err(e) => {
            error!("cannot read manifest: {e}");
            return Json(empty).into_response();
        }
    };
    let payload: Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(e) => {
            error!("manifest is not valid json: {e}");
            return Json(empty).into_response();
        }
    };
    let entry = payload
        .get("Data")
        .and_then(|d| d.get(0))
        .cloned()
        .unwrap_or(Value::Null);
    if let Err(why) = manifest_is_safe(&st, &entry) {
        error!("refusing to serve manifest: {why}");
        return Json(empty).into_response();
    }
    // Force the full-MD5 local check: with a fast-check cache whose
    // completed_version matches the manifest version the client uses a sampled
    // xxh3 hash that does not match full-file hashes and then deletes packages.
    if let Some(saved) = &st.cfg.saved_dir {
        let cache = saved.join("FastCheckCache").join("fast_check_cache.json");
        if cache.exists() {
            match fs::remove_file(&cache) {
                Ok(()) => info!("removed fast_check_cache.json before serving manifest"),
                Err(e) => error!("could not remove fast check cache: {e}"),
            }
        }
    }
    ([(header::CONTENT_TYPE, "application/json")], raw).into_response()
}

async fn notices(Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    info!("notice {:?}", q);
    Json(json!({ "code": 20000, "ret": { "data": [] } }))
}

async fn catch_all(uri: axum::http::Uri) -> Response {
    warn!("unhandled HTTP {uri}");
    (
        StatusCode::OK,
        Json(json!({ "ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": [] })),
    )
        .into_response()
}

pub async fn serve(cfg: Config) -> std::io::Result<()> {
    let host = cfg.http_host.clone();
    let port = cfg.http_port;
    let app = router(cfg);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
    info!("http dir listening on http://{host}:{port}");
    axum::serve(listener, app).await
}

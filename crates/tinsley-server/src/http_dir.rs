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
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tracing::{error, info, warn};

use crate::config::Config;

/// Redact authentication-bearing query values before writing directory query
/// maps to server logs. Never log channel/hei tokens, signatures or passwords.
fn redact_query(q: &HashMap<String, String>) -> HashMap<String, String> {
    q.iter()
        .map(|(k, v)| {
            let lk = k.to_ascii_lowercase();
            let sensitive = [
                "passwd",
                "password",
                "pwd",
                "token",
                "secret",
                "auth",
                "cookie",
                "session",
                "sign",
                "api_key",
                "apikey",
                "access_key",
            ]
            .iter()
            .any(|needle| lk.contains(needle));
            if sensitive {
                (k.clone(), "<redacted>".to_string())
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect()
}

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
    // The manifest has to describe the packages actually installed: serving a
    // manifest built from a different build makes the client fail its local
    // MD5 check and refuse to enter the world. Point TINSLEY_MANIFEST at the
    // matching file when serving more than one install.
    let manifest_path = std::env::var("TINSLEY_MANIFEST")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| cfg.data_dir.join("manifest.json"));
    let state = Arc::new(AppState { cfg, manifest_path });
    Router::new()
        .route("/query_client_url", get(query_client_url))
        .route("/1.0/Release/query_client_url", get(query_client_url))
        .route("/server_info", get(server_info))
        .route("/1.0/Release/server_info", get(server_info))
        .route("/1.0/Release/queryversionres", get(query_version_res))
        .route("/1.0/Release", get(notices))
        .route("/gacha/redirect", get(|| async { "ok" }))
        .route("/internal/mail/notify", post(internal_mail_notify))
        .fallback(catch_all)
        .with_state(state)
}

pub(crate) fn internal_notify_token_path(data_dir: &Path) -> PathBuf {
    data_dir.join("blueprint").join(".internal_notify_token")
}

fn generate_internal_token() -> String {
    // 32 bytes from the OS CSPRNG (same source as the handshake ephemeral key).
    let secret = x25519_dalek::StaticSecret::random();
    crate::handshake::hex(secret.to_bytes().as_ref())
}

/// Create `<data_dir>/blueprint/.internal_notify_token` at startup if absent
/// and return the token. The token is local-only and is never logged.
pub(crate) fn ensure_internal_notify_token(data_dir: &Path) -> std::io::Result<String> {
    let path = internal_notify_token_path(data_dir);
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let token = generate_internal_token();
    match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut f) => {
            use std::io::Write;
            f.write_all(token.as_bytes())?;
            f.flush()?;
            Ok(token)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let existing = fs::read_to_string(&path)?;
            let trimmed = existing.trim();
            if trimmed.is_empty() {
                fs::write(&path, token.as_bytes())?;
                Ok(token)
            } else {
                Ok(trimmed.to_string())
            }
        }
        Err(e) => Err(e),
    }
}

fn read_internal_notify_token(data_dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(internal_notify_token_path(data_dir)).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn token_matches(expected: &str, provided: &str) -> bool {
    let a = expected.as_bytes();
    let b = provided.as_bytes();
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn parse_notify_accounts(body: &[u8]) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_slice(body).map_err(|e| format!("invalid json: {e}"))?;
    let arr = v
        .get("accounts")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "accounts must be an array".to_string())?;
    if arr.is_empty() {
        return Err("accounts must not be empty".to_string());
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for item in arr {
        let Some(s) = item.as_str() else {
            return Err("accounts entries must be strings".to_string());
        };
        let account = s.trim();
        if account.is_empty() {
            return Err("accounts entries must not be empty".to_string());
        }
        if seen.insert(account.to_string()) {
            out.push(account.to_string());
        }
    }
    Ok(out)
}

/// POST /internal/mail/notify
/// Header: X-Tinsley-Internal-Token: <token from <data_dir>/blueprint/.internal_notify_token>
/// Body: {"accounts":["..."]}
/// Returns 200 {"notified":N}, 403 bad token, 400 invalid request.
async fn internal_mail_notify(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let expected = read_internal_notify_token(&st.cfg.data_dir);
    let provided = headers
        .get("x-tinsley-internal-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let authorized = match expected.as_deref() {
        Some(token) => token_matches(token, provided),
        None => false,
    };
    if !authorized {
        warn!("internal mail notify rejected: bad or missing token");
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "forbidden" })),
        )
            .into_response();
    }
    let accounts = match parse_notify_accounts(&body) {
        Ok(a) => a,
        Err(e) => {
            warn!("internal mail notify invalid request: {e}");
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid", "detail": e })),
            )
                .into_response();
        }
    };
    let notified = crate::gateway::notify_mail_accounts(&st.cfg.data_dir, &accounts);
    info!(
        "internal mail notify accounts={} notified={notified}",
        accounts.len()
    );
    (StatusCode::OK, Json(json!({ "notified": notified }))).into_response()
}

async fn query_client_url(
    State(st): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    info!("query_client_url {:?}", redact_query(&q));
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

/// The live directory answer captured for recording, with every gate address
/// pointed at this host. Returns None when there is nothing captured.
fn recorded_directory(cfg: &Config, local: &Value) -> Option<Value> {
    let raw = fs::read(cfg.data_dir.join("server_info_official.json")).ok()?;
    let mut v: Value = serde_json::from_slice(&raw).ok()?;
    let list = v.get_mut("server_info")?.as_array_mut()?;
    for rec in list.iter_mut() {
        rec["addr"] = local.clone();
        rec["addrs"] = json!([local.clone()]);
    }
    if list.is_empty() {
        return None;
    }
    Some(v)
}

/// Gate address placed in directory replies. The public port may differ from
/// the listening port when a client-facing recorder fronts the PS server.
fn local_gate_addr(cfg: &Config) -> Value {
    json!({ "ip": cfg.public_host, "port": cfg.public_gate_port })
}

async fn server_info(
    State(st): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    info!("server_info {:?}", redact_query(&q));
    let cfg = &st.cfg;
    let local = local_gate_addr(cfg);
    // Recording mode serves the directory answer captured from the live
    // service, with every gate address pointed at this host. The world id,
    // name, status and branch then match what the gate expects, so the client
    // enters the world instead of failing on a world it does not know.
    // Official mode must never silently fall back to the local private world
    // if the captured directory snapshot is missing or unreadable.
    let official_profile = cfg.gate_forward.is_some()
        && !matches!(cfg.record_profile.as_deref(), Some("private"));
    if official_profile {
        if let Some(v) = recorded_directory(cfg, &local) {
            return Json(v);
        }
        error!("official recording profile has no usable captured directory snapshot");
        return Json(json!({
            "Code": 503,
            "ErrorMsg": "official directory snapshot missing",
            "server_info": [],
            "auth_info": { "phone": "", "mail": "" },
        }));
    }
    let addr = local;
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
    info!("queryversionres {:?}", redact_query(&q));
    // The C++ startup-update stage sends no account hints and only looks for
    // StartUp urgent patches; it is happy with an empty Data array. Every
    // account-scoped stage needs the full manifest: the password flow sends
    // `uuid=HotUpdate_User`, and the SDK flow (which is what the live gate
    // requires) sends `app_id`/`hei_token` with a `udid` but no `uuid`. Answering
    // that one with an empty Data array makes the client fail the version check
    // with -21007 (VersionDataInvalid).
    let empty = json!({ "ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": [] });
    let account_scoped =
        q.contains_key("uuid") || q.contains_key("app_id") || q.contains_key("hei_token");
    if !account_scoped || !st.manifest_path.exists() {
        return Json(empty).into_response();
    }
    // A manifest served without TINSLEY_SAVED_DIR cannot remove the client's
    // FastCheckCache before the next launch. The client then switches from
    // full MD5 to sampled xxHash3 local checks, deletes packages that fail the
    // sample, and tries to re-download /private/*.zip (Error 103 when no CDN
    // archive is available). Refuse instead of serving an unguarded manifest.
    if st.cfg.saved_dir.is_none() {
        error!(
            "refusing to serve manifest {}: TINSLEY_SAVED_DIR is not configured; \
             local package integrity guard and FastCheckCache removal are unavailable",
            st.manifest_path.display()
        );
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
    let ver = entry.get("ver").and_then(Value::as_str).unwrap_or("");
    let files = entry
        .get("fileinfo")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    info!(
        "serving manifest {} ver={} files={}",
        st.manifest_path.display(),
        ver,
        files
    );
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
    info!("notice {:?}", redact_query(&q));
    Json(json!({ "code": 20000, "ret": { "data": [] } }))
}

async fn catch_all(uri: axum::http::Uri) -> Response {
    // Never log the raw URI query: directory/SDK clients may put tokens there.
    warn!("unhandled HTTP path={}", uri.path());
    // Do not pretend unknown paths (including patch archive downloads and
    // unrelated quality-device queries) succeeded with a fabricated JSON
    // body. A real 404 makes the client fall back or report the missing
    // resource without masking a configuration problem.
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "not found", "path": uri.path() })),
    )
        .into_response()
}

pub async fn serve(cfg: Config) -> std::io::Result<()> {
    // Create the local-only internal notify token file at startup if absent.
    if let Err(e) = ensure_internal_notify_token(&cfg.data_dir) {
        warn!("internal notify token setup failed: {e}");
    }
    let host = cfg.http_host.clone();
    let port = cfg.http_port;
    let app = router(cfg);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
    info!("http dir listening on http://{host}:{port}");
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_cfg(gate_port: u16, public_gate_port: u16) -> Config {
        Config {
            http_host: "127.0.0.1".into(),
            http_port: 8080,
            public_host: "127.0.0.1".into(),
            gate_host: "127.0.0.1".into(),
            gate_port,
            public_gate_port,
            world_id: 976,
            world_name: "Tinsley".into(),
            region: "ASIA".into(),
            branch: "1.0".into(),
            tag: "Release".into(),
            data_dir: PathBuf::from("data"),
            saved_dir: None,
            probe_file: None,
            gate_forward: None,
            udp_relay_port: 30048,
            udp_forward: None,
            record_profile: None,
            storage_mode: crate::config::StorageMode::File,
            enable_g2_account_db: false,
            database_url: None,
            second_login_policy: tinsley_store::SecondLoginPolicy::Takeover,
            lease_secs: crate::config::DEFAULT_LEASE_SECS,
            account_api_host: "127.0.0.1".into(),
            account_api_port: None,
        }
    }

    #[test]
    fn directory_advertises_public_recorder_port() {
        let cfg = test_cfg(41000, 40000);
        let addr = local_gate_addr(&cfg);
        assert_eq!(addr["ip"], "127.0.0.1");
        assert_eq!(addr["port"], 40000, "fresh clients must discover the recorder port, not the internal PS port");
    }

    #[test]
    fn internal_notify_token_created_once_and_validated() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_http_token_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let t1 = ensure_internal_notify_token(&dir).expect("create token");
        assert_eq!(t1.len(), 64, "32 random bytes rendered as hex");
        assert!(t1.chars().all(|c| c.is_ascii_hexdigit()));
        let t2 = ensure_internal_notify_token(&dir).expect("reuse token");
        assert_eq!(t1, t2, "existing token file must be preserved");
        assert_eq!(
            read_internal_notify_token(&dir).as_deref(),
            Some(t1.as_str())
        );
        assert!(token_matches(&t1, &t1));
        assert!(!token_matches(&t1, "wrong"));
        assert!(!token_matches(&t1, ""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notify_request_validation_accepts_dedupes_and_rejects_bad_bodies() {
        assert_eq!(
            parse_notify_accounts(br#"{"accounts":["a"," b ","a"]}"#).unwrap(),
            vec!["a".to_string(), "b".to_string()]
        );
        assert!(parse_notify_accounts(br#"{"accounts":[]}"#).is_err());
        assert!(parse_notify_accounts(br#"{"accounts":[1]}"#).is_err());
        assert!(parse_notify_accounts(br#"{"accounts":[""]}"#).is_err());
        assert!(parse_notify_accounts(br#"{"accounts":"a"}"#).is_err());
        assert!(parse_notify_accounts(br#"{}"#).is_err());
        assert!(parse_notify_accounts(b"not json").is_err());
    }

    async fn http_post_raw(addr: std::net::SocketAddr, headers: &str, body: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "POST /internal/mail/notify HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}\r\n{}",
            body.len(),
            headers,
            body
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        String::from_utf8_lossy(&out).to_string()
    }

    #[tokio::test]
    async fn internal_notify_endpoint_returns_403_400_and_200() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_http_notify_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let token = ensure_internal_notify_token(&dir).expect("token");
        let mut cfg = test_cfg(41000, 41000);
        cfg.data_dir = dir.clone();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = router(cfg);
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let bad = http_post_raw(addr, "X-Tinsley-Internal-Token: nope\r\n", r#"{"accounts":["a"]}"#).await;
        assert!(bad.starts_with("HTTP/1.1 403"), "bad token -> 403: {bad}");
        let missing = http_post_raw(addr, "", r#"{"accounts":["a"]}"#).await;
        assert!(missing.starts_with("HTTP/1.1 403"), "missing token -> 403: {missing}");
        let good_hdr = format!("X-Tinsley-Internal-Token: {token}\r\n");
        let invalid = http_post_raw(addr, &good_hdr, r#"{"accounts":[]}"#).await;
        assert!(invalid.starts_with("HTTP/1.1 400"), "invalid body -> 400: {invalid}");
        let invalid_json = http_post_raw(addr, &good_hdr, "nope").await;
        assert!(invalid_json.starts_with("HTTP/1.1 400"), "bad json -> 400: {invalid_json}");
        let ok = http_post_raw(addr, &good_hdr, r#"{"accounts":["offline_account"]}"#).await;
        assert!(ok.starts_with("HTTP/1.1 200"), "valid request -> 200: {ok}");
        assert!(ok.contains("\"notified\":0"), "offline account notified count 0: {ok}");
        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn directory_defaults_to_listen_port_when_public_not_set() {
        let cfg = test_cfg(40000, 40000);
        let addr = local_gate_addr(&cfg);
        assert_eq!(addr["port"], 40000);
    }

    #[test]
    fn directory_query_logs_redact_tokens_passwords_and_auth_values() {
        let mut q = HashMap::new();
        q.insert("uuid".to_string(), "HotUpdate_User".to_string());
        q.insert("app_id".to_string(), "public-app".to_string());
        q.insert("hei_token".to_string(), "secret-hei-token".to_string());
        q.insert("channel_token".to_string(), "secret-channel-token".to_string());
        q.insert("access_token".to_string(), "secret-access".to_string());
        q.insert("passwd".to_string(), "hunter2".to_string());
        q.insert("sign".to_string(), "sig-abcdef".to_string());
        let redacted = redact_query(&q);
        assert_eq!(redacted["uuid"], "HotUpdate_User");
        assert_eq!(redacted["app_id"], "public-app");
        for key in ["hei_token", "channel_token", "access_token", "passwd", "sign"] {
            assert_eq!(redacted[key], "<redacted>", "key {key} must be redacted");
        }
        let all_values: String = redacted.values().cloned().collect::<Vec<_>>().join(" ");
        for secret in ["secret-hei-token", "secret-channel-token", "secret-access", "hunter2", "sig-abcdef"] {
            assert!(!all_values.contains(secret), "secret leaked: {secret}");
        }
    }
}

//! Auth, session, developer-mode and admin CRUD endpoints.

use crate::auth::{
    clear_cookie, create_session, hash_password, verify_password, AdminFile, AdminRecord,
    AdminSummary, AuthUser, Role, UserView,
};
use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, random_hex};
use crate::AppState;
use axum::extract::{ConnectInfo, FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct LoginReq {
    pub username: String,
    pub password: String,
}

/// Client address without requiring ConnectInfo in tests (one-shot routers have
/// no peer address extension).
pub struct ClientAddr(pub String);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddr {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ip = if let Some(ConnectInfo(addr)) = parts.extensions.get::<ConnectInfo<SocketAddr>>()
        {
            addr.ip().to_string()
        } else if let Some(xff) = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
        {
            xff.split(',')
                .next()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "unknown".to_string())
        } else {
            "unknown".to_string()
        };
        Ok(ClientAddr(ip))
    }
}

fn load_admins_or_err(st: &AppState) -> ApiResult<AdminFile> {
    st.store
        .try_load_admins()
        .map_err(|e| ApiError::internal(format!("admins.json could not be read: {e}")))
}

pub async fn status(State(st): State<Arc<AppState>>) -> ApiResult<Json<serde_json::Value>> {
    let admins = load_admins_or_err(&st)?;
    Ok(Json(json!({
        "initialized": !admins.admins.is_empty(),
        "product": "BLUEPRINT",
        "tagline": "Engineer your own world.",
        "phase": "Phase III",
        "stage": "G4",
        "version": env!("CARGO_PKG_VERSION"),
        "environment": st.cfg.environment.to_json(),
        "release": {
            "phase": "Phase III",
            "stage": "G4",
            "version": env!("CARGO_PKG_VERSION"),
            "mode": if st.db.is_some() { "database" } else { "file" },
            "commit_short": st.build.commit_short,
            "commit_source": st.build.commit_source,
            "branch": st.build.branch,
            "working_tree_dirty": st.build.working_tree_dirty,
            "build_time_ms": st.build.build_time_ms,
            "verified_tag": st.build.verified_tag,
        },
    })))
}

pub async fn login(
    State(st): State<Arc<AppState>>,
    addr: ClientAddr,
    _headers: HeaderMap,
    Json(body): Json<LoginReq>,
) -> ApiResult<Response> {
    let ip = addr.0;
    let now = now_ms();
    {
        let limiter = st.limiter.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rs) = limiter.get(&ip) {
            if rs.locked_until_ms > now {
                let retry = ((rs.locked_until_ms - now) / 1000).max(1);
                let mut resp = ApiError::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    "RATE_LIMITED",
                    format!("too many failed logins; retry in {retry}s"),
                )
                .into_response();
                resp.headers_mut()
                    .insert(header::RETRY_AFTER, retry.to_string().parse().unwrap());
                return Ok(resp);
            }
        }
    }
    let file = load_admins_or_err(&st)?;
    let admin_opt = file
        .admins
        .iter()
        .find(|a| a.username == body.username)
        .cloned();
    let ok = match &admin_opt {
        Some(a) => verify_password(&body.password, &a.password_hash),
        None => false,
    };
    if !ok {
        let mut limiter = st.limiter.lock().unwrap_or_else(|e| e.into_inner());
        let e = limiter.entry(ip.clone()).or_default();
        e.failures += 1;
        if e.failures >= 5 {
            e.failures = 0;
            e.locked_until_ms = now_ms() + 60_000;
        }
        st.store.append_audit(
            &body.username,
            "anonymous",
            "auth.login",
            &body.username,
            "failure",
            &format!("failed login from {ip}"),
        );
        return Err(ApiError::unauthorized("invalid username or password"));
    }
    st.limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&ip);
    let admin = admin_opt.unwrap();
    let role = Role::parse(&admin.role).unwrap_or(Role::Readonly);
    // Persist last login.
    {
        let _g = st.store.lock();
        let mut file = load_admins_or_err(&st)?;
        if let Some(a) = file.admins.iter_mut().find(|a| a.username == admin.username) {
            a.last_login_ms = Some(now_ms());
            st.store.save_admins(&file)?;
        }
    }
    let new = create_session(&st.sessions, &admin.username);
    st.store.append_audit(
        &admin.username,
        role.as_str(),
        "auth.login",
        &admin.username,
        "ok",
        &format!("login from {ip}"),
    );
    let body = json!({
        "user": {
            "username": admin.username,
            "role": role.as_str(),
            "developer_mode": false,
        },
        "csrf_token": new.session.csrf_token,
    });
    let cookie = crate::auth::session_cookie(&new.id, 12 * 3600);
    let mut resp = (StatusCode::OK, Json(body)).into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, cookie.parse().unwrap());
    Ok(resp)
}

pub async fn me(auth: AuthUser) -> Json<serde_json::Value> {
    Json(json!({
        "user": auth.user_view(),
        "csrf_token": auth.csrf_token,
    }))
}

pub async fn logout(State(st): State<Arc<AppState>>, auth: AuthUser) -> Response {
    st.sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&auth.session_id);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "auth.logout",
        &auth.username,
        "ok",
        "",
    );
    let mut resp = Json(json!({"ok": true})).into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, clear_cookie().parse().unwrap());
    resp
}

#[derive(Deserialize)]
pub struct PasswordReq {
    pub current_password: String,
    pub new_password: String,
}

pub async fn change_password(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(body): Json<PasswordReq>,
) -> ApiResult<Json<serde_json::Value>> {
    if body.new_password.chars().count() < 8 {
        return Err(ApiError::bad_request("new password must be at least 8 characters"));
    }
    let _g = st.store.lock();
    let mut file = load_admins_or_err(&st)?;
    let Some(rec) = file.admins.iter_mut().find(|a| a.username == auth.username) else {
        return Err(ApiError::unauthorized("account no longer exists"));
    };
    if !verify_password(&body.current_password, &rec.password_hash) {
        drop(_g);
        st.store.append_audit(
            &auth.username,
            &auth.role_str,
            "auth.password",
            &auth.username,
            "failure",
            "current password incorrect",
        );
        return Err(ApiError::bad_request("current password is incorrect"));
    }
    let (hash, salt) = hash_password(&body.new_password).map_err(ApiError::internal)?;
    rec.password_hash = hash;
    rec.salt = salt;
    st.store.save_admins(&file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "auth.password",
        &auth.username,
        "ok",
        "password changed",
    );
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct DevModeReq {
    pub enable: bool,
    pub password: String,
}

pub async fn developer_mode(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(body): Json<DevModeReq>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require_admin()?;
    let file = load_admins_or_err(&st)?;
    let Some(rec) = file.admins.iter().find(|a| a.username == auth.username) else {
        return Err(ApiError::unauthorized("account no longer exists"));
    };
    if !verify_password(&body.password, &rec.password_hash) {
        st.store.append_audit(
            &auth.username,
            &auth.role_str,
            "auth.developer_mode",
            &auth.username,
            "failure",
            "password re-check failed",
        );
        return Err(ApiError::forbidden("password re-check failed"));
    }
    {
        let mut sessions = st.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = sessions.get_mut(&auth.session_id) {
            s.developer_mode = body.enable;
        }
    }
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "auth.developer_mode",
        &auth.username,
        "ok",
        if body.enable {
            "developer mode enabled"
        } else {
            "developer mode disabled"
        },
    );
    Ok(Json(json!({"developer_mode": body.enable})))
}

// ---------------- Admin CRUD ----------------

pub async fn list_admins(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require_admin()?;
    let file = load_admins_or_err(&st)?;
    let admins: Vec<AdminSummary> = file.admins.iter().map(AdminSummary::from).collect();
    Ok(Json(json!({"admins": admins})))
}

#[derive(Deserialize)]
pub struct CreateAdminReq {
    pub username: String,
    pub password: String,
    pub role: String,
}

fn valid_username(u: &str) -> bool {
    !u.is_empty()
        && u.len() <= 64
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub async fn create_admin(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(body): Json<CreateAdminReq>,
) -> ApiResult<Json<AdminSummary>> {
    auth.require_admin()?;
    if !valid_username(&body.username) {
        return Err(ApiError::bad_request(
            "username must be 1-64 chars of letters, digits, underscore or hyphen",
        ));
    }
    let Some(role) = Role::parse(&body.role) else {
        return Err(ApiError::bad_request(
            "role must be one of owner, admin, gm, readonly",
        ));
    };
    if body.password.chars().count() < 8 {
        return Err(ApiError::bad_request("password must be at least 8 characters"));
    }
    let _g = st.store.lock();
    let mut file = load_admins_or_err(&st)?;
    if file.admins.iter().any(|a| a.username == body.username) {
        return Err(ApiError::conflict("username already exists"));
    }
    let (hash, salt) = hash_password(&body.password).map_err(ApiError::internal)?;
    let rec = AdminRecord {
        username: body.username.clone(),
        role: role.as_str().to_string(),
        password_hash: hash,
        salt,
        created_at_ms: now_ms(),
        last_login_ms: None,
    };
    let summary = AdminSummary::from(&rec);
    file.admins.push(rec);
    st.store.save_admins(&file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "admins.create",
        &body.username,
        "ok",
        &format!("created admin with role {}", role.as_str()),
    );
    Ok(Json(summary))
}

#[derive(Deserialize)]
pub struct PatchAdminReq {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

pub async fn patch_admin(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(username): Path<String>,
    Json(body): Json<PatchAdminReq>,
) -> ApiResult<Json<AdminSummary>> {
    auth.require_admin()?;
    if let Some(pw) = &body.password {
        if pw.chars().count() < 8 {
            return Err(ApiError::bad_request("password must be at least 8 characters"));
        }
    }
    let parsed_role = match &body.role {
        Some(r) => Some(
            Role::parse(r)
                .ok_or_else(|| ApiError::bad_request("role must be one of owner, admin, gm, readonly"))?,
        ),
        None => None,
    };
    let _g = st.store.lock();
    let mut file = load_admins_or_err(&st)?;
    let owners = file.admins.iter().filter(|a| a.role == "owner").count();
    let target_is_owner = file
        .admins
        .iter()
        .find(|a| a.username == username)
        .map(|a| a.role == "owner")
        .ok_or_else(|| ApiError::not_found("admin not found"))?;
    if let Some(r) = parsed_role {
        if target_is_owner && r != Role::Owner && owners <= 1 {
            return Err(ApiError::conflict("cannot demote the last owner"));
        }
    }
    let Some(rec) = file.admins.iter_mut().find(|a| a.username == username) else {
        return Err(ApiError::not_found("admin not found"));
    };
    let mut detail = Vec::new();
    if let Some(r) = parsed_role {
        rec.role = r.as_str().to_string();
        detail.push(format!("role={}", r.as_str()));
    }
    if let Some(pw) = &body.password {
        let (hash, salt) = hash_password(pw).map_err(ApiError::internal)?;
        rec.password_hash = hash;
        rec.salt = salt;
        detail.push("password updated".to_string());
    }
    let summary = AdminSummary::from(&*rec);
    st.store.save_admins(&file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "admins.update",
        &username,
        "ok",
        &detail.join("; "),
    );
    Ok(Json(summary))
}

pub async fn delete_admin(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(username): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require_admin()?;
    if username == auth.username {
        return Err(ApiError::conflict("cannot delete your own account"));
    }
    let _g = st.store.lock();
    let mut file = load_admins_or_err(&st)?;
    let Some(pos) = file.admins.iter().position(|a| a.username == username) else {
        return Err(ApiError::not_found("admin not found"));
    };
    let was_owner = file.admins[pos].role == "owner";
    let owners = file.admins.iter().filter(|a| a.role == "owner").count();
    if was_owner && owners <= 1 {
        return Err(ApiError::conflict("cannot delete the last owner"));
    }
    file.admins.remove(pos);
    st.store.save_admins(&file)?;
    drop(_g);
    st.sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|_, s| s.username != username);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "admins.delete",
        &username,
        "ok",
        "admin removed",
    );
    Ok(Json(json!({"ok": true})))
}

pub fn _unused() -> String {
    let _ = UserView {
        username: String::new(),
        role: String::new(),
        developer_mode: false,
    };
    random_hex(1)
}

//! Database-mode account management endpoints.
//!
//! Reads come from the least-privilege Blueprint read views
//! (`game.v_account_summary`, `ops.v_online_sessions`, `admin.audit_log`).
//! Every account status/session/credential mutation is server-owned: Blueprint
//! calls the loopback server account API with a scoped service token and never
//! writes `game` tables directly.

use crate::auth::AuthUser;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::str::FromStr;
use std::sync::Arc;
use tinsley_store::AccountId;

fn require_db(st: &AppState) -> ApiResult<&Arc<db::DbRuntime>> {
    st.db.as_ref().ok_or_else(|| {
        ApiError::unavailable(
            "account management is only available in database mode (TINSLEY_BLUEPRINT_DB_MODE=1); file mode keeps existing Blueprint behavior",
        )
    })
}

fn parse_account_id(raw: &str) -> ApiResult<String> {
    let id = AccountId::from_str(raw.trim())
        .map_err(|_| ApiError::bad_request("account id must be a UUID"))?;
    Ok(id.to_string())
}

fn require_account_api<'a>(rt: &'a db::DbRuntime) -> ApiResult<&'a db::AccountApi> {
    let api = rt.account_api.as_ref().ok_or_else(|| {
        ApiError::unavailable(
            "server account API is not configured; set TINSLEY_SERVER_ACCOUNT_API_URL (loopback) and TINSLEY_SERVER_SERVICE_TOKEN; account mutations fail closed",
        )
    })?;
    if !api.has_token() {
        return Err(ApiError::unavailable(
            "TINSLEY_SERVER_SERVICE_TOKEN is not configured; account mutations fail closed",
        ));
    }
    Ok(api)
}

/// Fail closed when the installation-specific protected-account configuration
/// is missing or malformed. No account mutation is allowed to proceed in that
/// state, so a misconfigured runtime can never silently run without owner
/// protection.
fn require_protection_config(st: &AppState) -> ApiResult<()> {
    if let Some(error) = st.cfg.protected_account_config_error() {
        return Err(ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "PROTECTED_ACCOUNT_CONFIG_INVALID",
            format!("account mutation protection is misconfigured: {error}; account mutations fail closed"),
        ));
    }
    Ok(())
}

/// Fail closed when a mutation targets a configured protected account. This
/// check runs before any server API request, audit write or state change.
fn require_mutable_account(st: &AppState, account_id: &str) -> ApiResult<()> {
    require_protection_config(st)?;
    if st.cfg.is_protected_account(account_id) {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "PROTECTED_ACCOUNT",
            format!(
                "account '{account_id}' is protected and cannot be modified by Blueprint; no state change was attempted"
            ),
        ));
    }
    Ok(())
}

fn annotate_protected(st: &AppState, value: &mut Value) {
    if let Some(obj) = value.as_object_mut() {
        let id = obj
            .get("account_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let protected = st.cfg.is_protected_account(&id);
        obj.insert("protected".into(), json!(protected));
        if protected {
            obj.insert(
                "mutation_gate".into(),
                json!("protected_account: Blueprint refuses status/session/credential mutations"),
            );
        }
    }
}

#[derive(Deserialize, Default)]
pub struct AccountListQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<AccountListQuery>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let rt = require_db(&st)?;
    let status = q
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(s) = status {
        if !matches!(s, "invited" | "active" | "suspended" | "disabled" | "deleted") {
            return Err(ApiError::bad_request(
                "status must be one of invited, active, suspended, disabled, deleted",
            ));
        }
    }
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or(0).max(0);
    let (total, mut accounts) =
        db::list_accounts_view(rt.pool(), q.q.as_deref(), status, limit, offset).await?;
    for account in accounts.iter_mut() {
        annotate_protected(&st, account);
    }
    Ok(Json(json!({
        "total": total,
        "limit": limit,
        "offset": offset,
        "accounts": accounts,
        "database_mode": true,
        "source": "game.v_account_summary",
        "account_api_configured": rt.account_api_configured(),
        "protected_accounts": st.cfg.protected_accounts.ids(),
        "protected_account_config": st.cfg.protected_accounts.to_diagnostic_json(),
    })))
}

pub async fn detail(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let rt = require_db(&st)?;
    let Some((account_id, base)) = db::find_account(rt.pool(), &id).await? else {
        return Err(ApiError::not_found(format!("account '{id}' not found")));
    };
    let mut out = db::account_detail_json(rt.pool(), account_id, base).await?;
    annotate_protected(&st, &mut out);
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "protected_account_config".into(),
            st.cfg.protected_accounts.to_diagnostic_json(),
        );
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct StatusReq {
    pub action: String,
    #[serde(default)]
    pub reason: Option<String>,
    pub confirm: String,
}

pub async fn set_status(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<StatusReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let rt = require_db(&st)?;
    require_protection_config(&st)?;
    let account_id = parse_account_id(&id)?;
    let action = req.action.trim().to_ascii_lowercase();
    if !matches!(action.as_str(), "suspend" | "restore" | "disable" | "delete") {
        return Err(ApiError::bad_request(
            "action must be one of suspend, restore, disable, delete",
        ));
    }
    require_mutable_account(&st, &account_id)?;
    if req.confirm.trim().to_ascii_lowercase() != account_id.to_ascii_lowercase() {
        return Err(ApiError::bad_request(format!(
            "confirm must echo the account id '{account_id}'"
        )));
    }
    if req.reason.as_deref().map(|r| r.len() > 500).unwrap_or(false) {
        return Err(ApiError::bad_request("reason must be at most 500 characters"));
    }
    let api = require_account_api(rt)?;
    let reason = req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resp = api
        .set_account_status(&account_id, &action, reason, &req.confirm)
        .await?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        &format!("accounts.status.{action}"),
        &account_id,
        "ok",
        &format!(
            "server account API status change via database mode{}",
            reason.map(|r| format!("; reason: {r}")).unwrap_or_default()
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "database_mode": true,
        "via": "server_account_api",
        "result": resp,
    })))
}

#[derive(Deserialize, Default)]
pub struct RevokeReq {
    #[serde(default)]
    pub confirm: Option<String>,
}

pub async fn revoke_sessions(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    body: Option<Json<RevokeReq>>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let rt = require_db(&st)?;
    require_protection_config(&st)?;
    let account_id = parse_account_id(&id)?;
    require_mutable_account(&st, &account_id)?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    if req.confirm.as_deref() != Some("REVOKE SESSIONS") {
        return Err(ApiError::bad_request(
            "confirm must be \"REVOKE SESSIONS\"",
        ));
    }
    let api = require_account_api(rt)?;
    let resp = api.revoke_sessions(&account_id).await?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "accounts.sessions.revoke",
        &account_id,
        "ok",
        "server account API session revoke via database mode",
    );
    Ok(Json(json!({
        "ok": true,
        "database_mode": true,
        "via": "server_account_api",
        "result": resp,
    })))
}

#[derive(Deserialize, Default)]
pub struct CredentialResetReq {
    #[serde(default)]
    pub expires_in_seconds: Option<u64>,
    #[serde(default)]
    pub must_change: Option<bool>,
    #[serde(default)]
    pub confirm: Option<String>,
}

pub async fn credential_reset(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    body: Option<Json<CredentialResetReq>>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let rt = require_db(&st)?;
    require_protection_config(&st)?;
    let account_id = parse_account_id(&id)?;
    require_mutable_account(&st, &account_id)?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    if req.confirm.as_deref() != Some("RESET CREDENTIAL") {
        return Err(ApiError::bad_request(
            "confirm must be \"RESET CREDENTIAL\"",
        ));
    }
    if let Some(secs) = req.expires_in_seconds {
        if !(1..=604_800).contains(&secs) {
            return Err(ApiError::bad_request(
                "expires_in_seconds must be 1..=604800",
            ));
        }
    }
    let api = require_account_api(rt)?;
    // Response contains a one-time enrollment ticket. Never log it; audit only
    // safe identifiers.
    let resp = api
        .credential_reset(&account_id, req.expires_in_seconds, req.must_change)
        .await?;
    let ticket_id = resp
        .get("ticket_id")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let sessions_revoked = resp
        .get("sessions_revoked")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "accounts.credential_reset",
        &account_id,
        "ok",
        &format!(
            "server account API credential reset via database mode ticket_id={ticket_id} sessions_revoked={sessions_revoked}; ticket shown once"
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "database_mode": true,
        "via": "server_account_api",
        "result": resp,
    })))
}

#[derive(Deserialize)]
pub struct CreateAccountReq {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub invite_code: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    pub confirm: String,
}

/// Account creation proxy (`POST /api/accounts`). The password is forwarded to
/// the server account API and never logged or written to audit rows.
pub async fn create_account(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<CreateAccountReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let rt = require_db(&st)?;
    require_protection_config(&st)?;
    if req.confirm != "CREATE ACCOUNT" {
        return Err(ApiError::bad_request("confirm must be \"CREATE ACCOUNT\""));
    }
    let username = req.username.trim();
    if username.is_empty() || username.len() > 128 {
        return Err(ApiError::bad_request("username must be 1..=128 characters"));
    }
    if req.password.is_empty() || req.password.len() > 512 {
        return Err(ApiError::bad_request(
            "password must be 1..=512 characters",
        ));
    }
    if req
        .display_name
        .as_deref()
        .map(|d| d.len() > 128)
        .unwrap_or(false)
    {
        return Err(ApiError::bad_request(
            "display_name must be at most 128 characters",
        ));
    }
    if req
        .invite_code
        .as_deref()
        .map(|c| c.len() > 512)
        .unwrap_or(false)
    {
        return Err(ApiError::bad_request(
            "invite_code must be at most 512 characters",
        ));
    }
    if req
        .idempotency_key
        .as_deref()
        .map(|k| k.trim().len() > 128)
        .unwrap_or(false)
    {
        return Err(ApiError::bad_request(
            "idempotency_key must be at most 128 characters",
        ));
    }
    let api = require_account_api(rt)?;
    let display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let invite_code = req
        .invite_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let idem = req
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resp = api
        .create_account(username, &req.password, display_name, invite_code, idem)
        .await?;
    let account_id = resp
        .get("account_id")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "accounts.create",
        &account_id,
        "ok",
        &format!(
            "server account API account creation via database mode username={username} idempotent_replay={}",
            resp.get("idempotent_replay")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "database_mode": true,
        "via": "server_account_api",
        "result": resp,
    })))
}

#[derive(Deserialize)]
pub struct InviteReq {
    #[serde(default)]
    pub max_uses: Option<i32>,
    #[serde(default)]
    pub expires_in_seconds: Option<u64>,
    #[serde(default)]
    pub note: Option<String>,
    pub confirm: String,
}

pub async fn create_invite(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<InviteReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let rt = require_db(&st)?;
    require_protection_config(&st)?;
    if req.confirm != "CREATE INVITE CODE" {
        return Err(ApiError::bad_request(
            "confirm must be \"CREATE INVITE CODE\"",
        ));
    }
    if let Some(m) = req.max_uses {
        if !(1..=10_000).contains(&m) {
            return Err(ApiError::bad_request("max_uses must be 1..=10000"));
        }
    }
    if let Some(secs) = req.expires_in_seconds {
        if !(1..=31_536_000).contains(&secs) {
            return Err(ApiError::bad_request(
                "expires_in_seconds must be 1..=31536000",
            ));
        }
    }
    if req.note.as_deref().map(|n| n.len() > 500).unwrap_or(false) {
        return Err(ApiError::bad_request("note must be at most 500 characters"));
    }
    let api = require_account_api(rt)?;
    let note = req
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    // Response contains a one-time invite code; never log it.
    let resp = api
        .create_invite(req.max_uses, req.expires_in_seconds, note)
        .await?;
    let invite_id = resp
        .get("invite_id")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "accounts.invite_create",
        &invite_id,
        "ok",
        "server account API invite created via database mode; code shown once",
    );
    Ok(Json(json!({
        "ok": true,
        "database_mode": true,
        "via": "server_account_api",
        "result": resp,
    })))
}

/// Invite history read model from `access.v_invite_codes` (never the code hash).
pub async fn list_invites(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let rt = require_db(&st)?;
    let invites = db::list_invite_codes(rt.pool()).await?;
    let count = invites.len();
    Ok(Json(json!({
        "count": count,
        "invites": invites,
        "database_mode": true,
        "source": "access.v_invite_codes",
        "note": "Invite history comes from access.v_invite_codes (code hashes are never exposed). Invite creation is proxied to the server account API.",
    })))
}

/// Registration policy read model from `access.v_registration_settings`.
pub async fn registration_policy(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let rt = require_db(&st)?;
    let policy = db::registration_policy(rt.pool()).await?;
    Ok(Json(json!({
        "policy": policy,
        "database_mode": true,
        "source": "access.v_registration_settings",
        "note": "Registration policy is read-only in Blueprint; policy changes are server-owned.",
    })))
}

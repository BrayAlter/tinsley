//! G2 loopback-only account HTTP API.
//!
//! Every endpoint requires a service bearer token (`Authorization: Bearer
//! tsvc_...`) verified through `Store::verify_service_token(required_scope)`.
//! Handlers never log passwords, tokens, invite codes or database internals;
//! raw one-time secrets (invite code, enrollment ticket) are only returned in
//! the explicit response body of the endpoint that issues them.

use std::convert::Infallible;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use tinsley_store::{
    AccountId, AccountStatusChange, AccountSummary, RegisterAccountRequest, RegistrationPolicy,
    ServicePrincipal, Store, StoreError,
};
use tracing::{info, warn};

const BODY_LIMIT_BYTES: usize = 64 * 1024;
const INVITE_MAX_TTL_SECS: u64 = 366 * 24 * 3600;
const TICKET_MAX_TTL_SECS: u64 = 7 * 24 * 3600;

#[derive(Clone)]
struct ApiState {
    store: Arc<Store>,
}

/// Build the account API router around a connected store handle (server role).
pub fn router(store: Arc<Store>) -> Router {
    Router::new()
        .route("/account-api/v1/invites", post(create_invite))
        .route("/account-api/v1/accounts", post(create_account))
        .route("/account-api/v1/accounts/{id}", get(get_account))
        .route(
            "/account-api/v1/accounts/{id}/credential-reset",
            post(credential_reset),
        )
        .route(
            "/account-api/v1/accounts/{id}/status",
            post(set_status),
        )
        .route("/account-api/v1/sessions/revoke", post(revoke_sessions))
        .route("/account-api/v1/enrollment/redeem", post(redeem_enrollment))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .with_state(ApiState { store })
}

/// Serve the account API on a loopback address. The caller is responsible for
/// validating that `host` is loopback before calling this function.
pub async fn serve(store: Arc<Store>, host: &str, port: u16) -> std::io::Result<()> {
    let app = router(store);
    let bind_host = if host.eq_ignore_ascii_case("localhost") {
        "127.0.0.1"
    } else {
        host
    };
    let listener = tokio::net::TcpListener::bind((bind_host, port)).await?;
    info!("account API listening on http://{bind_host}:{port} (loopback only)");
    axum::serve(listener, app).await
}

// ---------------------------------------------------------------------------
// responses / error mapping
// ---------------------------------------------------------------------------

fn json_error(status: StatusCode, code: &'static str) -> Response {
    (status, Json(json!({ "error": code }))).into_response()
}

fn bad_request(code: &'static str) -> Response {
    json_error(StatusCode::BAD_REQUEST, code)
}

fn auth_error() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        Json(json!({ "error": "unauthorized" })),
    )
        .into_response()
}

fn internal_error() -> Response {
    json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
}

/// Map store errors to generic HTTP codes without leaking internal messages.
fn store_error_response(err: StoreError) -> Response {
    let (status, code) = match &err {
        StoreError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        StoreError::InvalidUsername => (StatusCode::BAD_REQUEST, "invalid_username"),
        StoreError::WeakPassword => (StatusCode::BAD_REQUEST, "weak_password"),
        StoreError::InvalidCredentials => (StatusCode::UNAUTHORIZED, "invalid_credentials"),
        StoreError::UsernameTaken => (StatusCode::CONFLICT, "username_taken"),
        StoreError::AccountInactive => (StatusCode::FORBIDDEN, "account_inactive"),
        StoreError::SessionActive => (StatusCode::CONFLICT, "session_active"),
        StoreError::SessionSuperseded => (StatusCode::CONFLICT, "session_superseded"),
        StoreError::SessionExpired => (StatusCode::UNAUTHORIZED, "session_expired"),
        StoreError::StaleRevision { .. } => (StatusCode::CONFLICT, "stale_revision"),
        StoreError::InvalidInvite => (StatusCode::BAD_REQUEST, "invalid_invite"),
        StoreError::InviteExpired => (StatusCode::BAD_REQUEST, "invite_expired"),
        StoreError::InviteExhausted => (StatusCode::CONFLICT, "invite_exhausted"),
        StoreError::EnrollmentInvalid => (StatusCode::BAD_REQUEST, "enrollment_invalid"),
        StoreError::EnrollmentExpired => (StatusCode::BAD_REQUEST, "enrollment_expired"),
        StoreError::EnrollmentUsed => (StatusCode::CONFLICT, "enrollment_used"),
        StoreError::Unauthorized(m) if m.starts_with("protected_account:") => {
            (StatusCode::CONFLICT, "protected_account")
        }
        StoreError::Config(m) if m.starts_with("protected_account_config:") => (
            StatusCode::SERVICE_UNAVAILABLE,
            "protected_account_config_invalid",
        ),
        StoreError::Unauthorized(_) => (StatusCode::FORBIDDEN, "forbidden"),
        StoreError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
        StoreError::Config(_) => (StatusCode::BAD_REQUEST, "bad_request"),
        StoreError::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    };
    if matches!(err, StoreError::Database(_)) {
        warn!("account API database error");
    } else {
        info!("account API store error: code={code}");
    }
    json_error(status, code)
}

fn parse_json_optional<T>(body: &Bytes) -> Result<T, Response>
where
    T: DeserializeOwned + Default,
{
    if body.is_empty() || body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice::<T>(body).map_err(|_| bad_request("invalid_request"))
}

fn parse_json_required<T: DeserializeOwned>(body: &Bytes) -> Result<T, Response> {
    if body.is_empty() {
        return Err(bad_request("invalid_request"));
    }
    serde_json::from_slice::<T>(body).map_err(|_| bad_request("invalid_request"))
}

fn parse_account_id(raw: &str) -> Result<AccountId, Response> {
    AccountId::from_str(raw.trim()).map_err(|_| bad_request("invalid_account_id"))
}

fn account_json(account: &AccountSummary) -> Value {
    json!({
        "account_id": account.account_id.to_string(),
        "username_norm": account.username_norm,
        "username_display": account.username_display,
        "role_id": account.role_id,
        "status": account.status,
        "state_rev": account.state_rev,
        "existing_account": account.existing_account,
        "created_at": account.created_at,
        "updated_at": account.updated_at,
        "active_session": account.active_session,
    })
}

// ---------------------------------------------------------------------------
// bearer auth
// ---------------------------------------------------------------------------

async fn authenticate(
    state: &ApiState,
    headers: &HeaderMap,
    required_scopes: &[&str],
) -> Result<ServicePrincipal, Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let Some(token) = token else {
        warn!("account API request rejected: missing bearer token");
        return Err(auth_error());
    };
    if token.len() > 512 {
        warn!("account API request rejected: invalid bearer token");
        return Err(auth_error());
    }
    let mut last_error = StoreError::Unauthorized("invalid service token".into());
    for scope in required_scopes {
        match state.store.verify_service_token(token, scope).await {
            Ok(principal) => return Ok(principal),
            Err(StoreError::Database(_)) => {
                warn!("account API authentication database error");
                return Err(internal_error());
            }
            Err(e) => last_error = e,
        }
    }
    let _ = last_error;
    warn!("account API request rejected: invalid bearer token or insufficient scope");
    Err(auth_error())
}

// ---------------------------------------------------------------------------
// handlers
// ---------------------------------------------------------------------------

/// POST /account-api/v1/invites (scope `accounts:invite`).
async fn create_invite(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let principal = match authenticate(&state, &headers, &["accounts:invite"]).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    #[derive(Deserialize, Default)]
    struct Req {
        #[serde(default)]
        max_uses: Option<i32>,
        #[serde(default)]
        expires_in_seconds: Option<u64>,
        #[serde(default)]
        note: Option<String>,
    }
    let req: Req = match parse_json_optional(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let max_uses = req.max_uses.unwrap_or(1);
    if !(1..=10_000).contains(&max_uses) {
        return bad_request("invalid_request");
    }
    if req.note.as_deref().map(|n| n.len() > 500).unwrap_or(false) {
        return bad_request("invalid_request");
    }
    let expires_at = match req.expires_in_seconds {
        None => None,
        Some(0) => return bad_request("invalid_request"),
        Some(secs) if secs > INVITE_MAX_TTL_SECS => return bad_request("invalid_request"),
        Some(secs) => Some(Utc::now() + chrono::Duration::seconds(secs as i64)),
    };
    let note = req.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    match state
        .store
        .issue_invite(&principal.client_id, max_uses, expires_at, note)
        .await
    {
        Ok(inv) => {
            info!(
                "account API invite issued: actor={} invite_id={} max_uses={}",
                principal.client_id, inv.invite_id, inv.max_uses
            );
            (
                StatusCode::CREATED,
                Json(json!({
                    "invite_id": inv.invite_id,
                    "code": inv.code,
                    "max_uses": inv.max_uses,
                    "expires_at": inv.expires_at,
                    "created_by": inv.created_by,
                    "code_shown_once": true,
                })),
            )
                .into_response()
        }
        Err(e) => store_error_response(e),
    }
}

/// POST /account-api/v1/accounts (scope `accounts:create`).
///
/// The effective registration policy is the database setting:
/// - `operator_only`: allowed for the scoped operator client (`actor` is set);
/// - `invite_only`: requires `invite_code`;
/// - `open`: no invite required;
/// - `closed`: rejected with 403.
async fn create_account(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let principal = match authenticate(&state, &headers, &["accounts:create"]).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    #[derive(Deserialize)]
    struct Req {
        username: String,
        password: String,
        #[serde(default)]
        display_name: Option<String>,
        #[serde(default)]
        invite_code: Option<String>,
    }
    let req: Req = match parse_json_required(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if req.username.is_empty() || req.password.is_empty() || req.username.len() > 128 {
        return bad_request("invalid_request");
    }
    let idempotency_key = match headers.get("idempotency-key") {
        None => None,
        Some(v) => match v.to_str() {
            Ok(s) => {
                let s = s.trim();
                if s.is_empty() {
                    None
                } else if s.len() > 128 {
                    return bad_request("invalid_idempotency_key");
                } else {
                    Some(s.to_string())
                }
            }
            Err(_) => return bad_request("invalid_idempotency_key"),
        },
    };
    let policy = match state.store.get_registration_policy().await {
        Ok(p) => p,
        Err(e) => return store_error_response(e),
    };
    match policy {
        RegistrationPolicy::Closed => {
            return json_error(StatusCode::FORBIDDEN, "registration_closed");
        }
        RegistrationPolicy::InviteOnly
            if req
                .invite_code
                .as_deref()
                .map(|c| c.trim())
                .filter(|c| !c.is_empty())
                .is_none() =>
        {
            return bad_request("invalid_invite");
        }
        _ => {}
    }
    let register_req = RegisterAccountRequest {
        username: req.username,
        password: req.password,
        display_name: req.display_name,
        invite_code: req.invite_code,
        policy,
        actor: principal.client_id.clone(),
        idempotency_key,
        existing_account: false,
    };
    match state.store.register_account(&register_req).await {
        Ok(resp) => {
            info!(
                "account API registration ok: actor={} account_id={} policy={} replay={}",
                principal.client_id, resp.account_id, policy.as_str(), resp.idempotent_replay
            );
            match serde_json::to_value(&resp) {
                Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
                Err(_) => internal_error(),
            }
        }
        Err(e) => store_error_response(e),
    }
}

/// GET /account-api/v1/accounts/{id} (scope `accounts:read`).
async fn get_account(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let _principal = match authenticate(&state, &headers, &["accounts:read"]).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let account_id = match parse_account_id(&id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    match state.store.get_account(account_id).await {
        Ok(acc) => (StatusCode::OK, Json(account_json(&acc))).into_response(),
        Err(e) => store_error_response(e),
    }
}

/// POST /account-api/v1/accounts/{id}/credential-reset (scope `accounts:reset`).
///
/// Revokes active sessions and issues a single-use enrollment ticket. The raw
/// `tenr_...` ticket is returned exactly once in this response.
async fn credential_reset(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let principal = match authenticate(&state, &headers, &["accounts:reset"]).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let account_id = match parse_account_id(&id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    #[derive(Deserialize, Default)]
    struct Req {
        #[serde(default)]
        expires_in_seconds: Option<u64>,
        #[serde(default)]
        must_change: Option<bool>,
    }
    let req: Req = match parse_json_optional(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let ttl_secs = req.expires_in_seconds.unwrap_or(3600);
    if !(1..=TICKET_MAX_TTL_SECS).contains(&ttl_secs) {
        return bad_request("invalid_request");
    }
    let must_change = req.must_change.unwrap_or(true);
    match state
        .store
        .credential_reset(
            &principal.client_id,
            account_id,
            Duration::from_secs(ttl_secs),
            must_change,
        )
        .await
    {
        Ok(outcome) => {
            let ticket = outcome.ticket;
            info!(
                "account API credential reset: actor={} account_id={} ticket_id={} sessions_revoked={} state_rev={}",
                principal.client_id,
                account_id,
                ticket.ticket_id,
                outcome.sessions_revoked,
                outcome.state_rev.0
            );
            (
                StatusCode::OK,
                Json(json!({
                    "account_id": ticket.account_id.to_string(),
                    "ticket_id": ticket.ticket_id,
                    "ticket": ticket.token,
                    "expires_at": ticket.expires_at,
                    "must_change": ticket.must_change,
                    "sessions_revoked": outcome.sessions_revoked,
                    "state_rev": outcome.state_rev.0,
                    "ticket_shown_once": true,
                })),
            )
                .into_response()
        }
        Err(e) => store_error_response(e),
    }
}

/// POST /account-api/v1/accounts/{id}/status (scope `accounts:moderate`).
///
/// The body must echo the account id in `confirm` as a deliberate confirmation.
async fn set_status(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let principal = match authenticate(&state, &headers, &["accounts:moderate"]).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let account_id = match parse_account_id(&id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    #[derive(Deserialize)]
    struct Req {
        action: String,
        #[serde(default)]
        reason: Option<String>,
        confirm: String,
    }
    let req: Req = match parse_json_required(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let expected_confirm = account_id.to_string();
    if req.confirm.trim().to_ascii_lowercase() != expected_confirm.to_ascii_lowercase() {
        return bad_request("invalid_confirmation");
    }
    if req.reason.as_deref().map(|r| r.len() > 500).unwrap_or(false) {
        return bad_request("invalid_request");
    }
    let change = match req.action.trim().to_ascii_lowercase().as_str() {
        "suspend" => AccountStatusChange::Suspend,
        "restore" => AccountStatusChange::Restore,
        "disable" => AccountStatusChange::Disable,
        "delete" => AccountStatusChange::Delete,
        _ => return bad_request("invalid_action"),
    };
    let reason = req.reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
    match state
        .store
        .set_account_status(account_id, change, &principal.client_id, reason)
        .await
    {
        Ok(acc) => {
            info!(
                "account API status change: actor={} account_id={} action={}",
                principal.client_id, account_id, change.as_str()
            );
            (StatusCode::OK, Json(account_json(&acc))).into_response()
        }
        Err(e) => store_error_response(e),
    }
}

/// POST /account-api/v1/sessions/revoke (scope `sessions:revoke`).
async fn revoke_sessions(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let principal = match authenticate(&state, &headers, &["sessions:revoke"]).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    #[derive(Deserialize)]
    struct Req {
        account_id: String,
    }
    let req: Req = match parse_json_required(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let account_id = match parse_account_id(&req.account_id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    match state
        .store
        .revoke_account_sessions(account_id, &principal.client_id)
        .await
    {
        Ok(n) => {
            info!(
                "account API sessions revoked: actor={} account_id={} count={}",
                principal.client_id, account_id, n
            );
            (
                StatusCode::OK,
                Json(json!({
                    "account_id": account_id.to_string(),
                    "sessions_revoked": n,
                })),
            )
                .into_response()
        }
        Err(e) => store_error_response(e),
    }
}

/// POST /account-api/v1/enrollment/redeem (scope `accounts:reset` or
/// `accounts:create`). Redeems a single-use enrollment ticket and stores the
/// caller-chosen Argon2id credential; never logs the ticket or password.
async fn redeem_enrollment(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let _principal = match authenticate(
        &state,
        &headers,
        &["accounts:reset", "accounts:create"],
    )
    .await
    {
        Ok(p) => p,
        Err(r) => return r,
    };
    #[derive(Deserialize)]
    struct Req {
        ticket: String,
        password: String,
    }
    let req: Req = match parse_json_required(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if req.ticket.trim().is_empty() || req.ticket.len() > 512 || req.password.is_empty() {
        return bad_request("invalid_request");
    }
    match state
        .store
        .redeem_enrollment_ticket(&req.ticket, &req.password)
        .await
    {
        Ok(resp) => {
            info!("account API enrollment redeemed: account_id={}", resp.account_id);
            (
                StatusCode::OK,
                Json(json!({
                    "account_id": resp.account_id.to_string(),
                    "username_norm": resp.username_norm,
                    "status": resp.status,
                    "must_change": resp.must_change,
                    "state_rev": resp.state_rev,
                })),
            )
                .into_response()
        }
        Err(e) => store_error_response(e),
    }
}

// Keep `Infallible` referenced in case future middleware needs it.
#[allow(dead_code)]
fn _infallible_marker(_: Infallible) {}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request};
    use http_body_util::BodyExt;
    use serde_json::Value as JsonValue;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    use tinsley_store::StoreConfig;
    use tower::ServiceExt;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct ProtectedEnvGuard {
        previous: Option<String>,
    }

    impl ProtectedEnvGuard {
        fn set(value: Option<&str>) -> Self {
            let key = tinsley_store::accounts::PROTECTED_ACCOUNT_IDS_ENV;
            let previous = std::env::var(key).ok();
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
            Self { previous }
        }
    }

    impl Drop for ProtectedEnvGuard {
        fn drop(&mut self) {
            let key = tinsley_store::accounts::PROTECTED_ACCOUNT_IDS_ENV;
            match &self.previous {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }

    fn unique_suffix() -> String {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        format!(
            "{:05x}{:04x}{:03x}",
            t & 0xfffff,
            (t >> 20) & 0xffff,
            n & 0xfff
        )
    }

    async fn call(
        app: &Router,
        method: Method,
        uri: &str,
        body: Option<JsonValue>,
        bearer: Option<&str>,
        idem: Option<&str>,
    ) -> (StatusCode, JsonValue) {
        let mut b = Request::builder().method(method).uri(uri);
        if let Some(tok) = bearer {
            b = b.header("authorization", format!("Bearer {tok}"));
        }
        if let Some(k) = idem {
            b = b.header("idempotency-key", k);
        }
        let body = match body {
            Some(v) => {
                b = b.header("content-type", "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let req = b.body(body).expect("request");
        let resp = app.clone().oneshot(req).await.expect("response");
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        let val: JsonValue = serde_json::from_slice(&bytes).unwrap_or(JsonValue::Null);
        (status, val)
    }

    #[test]
    fn store_error_mapping_is_generic() {
        let cases = [
            (StoreError::NotFound, StatusCode::NOT_FOUND, "not_found"),
            (
                StoreError::UsernameTaken,
                StatusCode::CONFLICT,
                "username_taken",
            ),
            (
                StoreError::WeakPassword,
                StatusCode::BAD_REQUEST,
                "weak_password",
            ),
            (
                StoreError::EnrollmentUsed,
                StatusCode::CONFLICT,
                "enrollment_used",
            ),
            (
                StoreError::Unauthorized("secret detail".into()),
                StatusCode::FORBIDDEN,
                "forbidden",
            ),
            (
                StoreError::Conflict("constraint accounts_role_id_key".into()),
                StatusCode::CONFLICT,
                "conflict",
            ),
        ];
        for (err, want_status, want_code) in cases {
            let resp = store_error_response(err);
            assert_eq!(resp.status(), want_status);
        }
        let resp = store_error_response(StoreError::Config("internal config".into()));
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn parse_account_id_rejects_garbage() {
        assert!(parse_account_id("not-a-uuid").is_err());
        let id = AccountId::new_v7();
        assert_eq!(parse_account_id(&id.to_string()).unwrap(), id);
    }

    /// Real-database router test. Skips with a clear message when neither
    /// `TINSLEY_TEST_SERVER_URL` nor `TINSLEY_DATABASE_URL` is set.
    #[tokio::test]
    async fn router_auth_scopes_registration_idempotency_and_actions() {
        let url = std::env::var("TINSLEY_TEST_SERVER_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("TINSLEY_DATABASE_URL")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            });
        let Some(url) = url else {
            eprintln!(
                "SKIP: set TINSLEY_TEST_SERVER_URL or TINSLEY_DATABASE_URL to run the account API router test"
            );
            return;
        };

        // Serialize with tinsley-store integration tests through the same
        // PostgreSQL advisory lock (they mutate global policy singletons).
        use sqlx::Connection as _;
        let mut lock_conn = sqlx::PgConnection::connect(&url)
            .await
            .expect("connect advisory-lock connection");
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(0x4732_5445_5354_4C4Fi64)
            .execute(&mut lock_conn)
            .await
            .expect("acquire cross-process test lock");
        let _protected_env =
            ProtectedEnvGuard::set(Some("11111111-1111-4111-8111-111111111111"));

        let store = Store::connect(&url, StoreConfig::default().with_max_connections(4))
            .await
            .expect("connect server store");
        store
            .check_schema_version()
            .await
            .expect("database schema must be current (run tinsley-db migrate)");
        store
            .set_registration_policy(RegistrationPolicy::InviteOnly, "account-api-test")
            .await
            .expect("baseline registration policy");

        let suffix = unique_suffix();
        let full_id = format!("api-full-{suffix}");
        let read_id = format!("api-read-{suffix}");
        let full = store
            .create_service_client(
                &full_id,
                "account API test full",
                &[
                    "accounts:invite",
                    "accounts:create",
                    "accounts:read",
                    "accounts:reset",
                    "accounts:moderate",
                    "sessions:revoke",
                ],
            )
            .await
            .expect("create full service client");
        let read = store
            .create_service_client(&read_id, "account API test read", &["accounts:read"])
            .await
            .expect("create read service client");

        let app = router(Arc::new(store.clone()));

        // --- auth and scopes ---
        let (s, _) = call(
            &app,
            Method::POST,
            "/account-api/v1/invites",
            Some(json!({})),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        let (s, _) = call(
            &app,
            Method::POST,
            "/account-api/v1/invites",
            Some(json!({})),
            Some(&read.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "missing scope is generic 401");
        let (s, body) = call(
            &app,
            Method::POST,
            "/account-api/v1/accounts",
            Some(json!({"username": "x", "password": "y"})),
            Some(&read.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"], "unauthorized");

        // --- invite issue (raw code returned once) ---
        let (s, inv) = call(
            &app,
            Method::POST,
            "/account-api/v1/invites",
            Some(json!({"max_uses": 1, "note": "router test"})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{inv}");
        let invite_code = inv["code"].as_str().expect("invite code").to_string();
        assert!(invite_code.starts_with("tinv_"));

        // --- registration with idempotency ---
        let username = format!("u{suffix}");
        let password = format!("G2Api-{suffix}-Passphrase-2026!");
        let idem = format!("idem-{suffix}");
        let reg_body = json!({
            "username": username,
            "password": password,
            "invite_code": invite_code,
        });
        let (s, reg) = call(
            &app,
            Method::POST,
            "/account-api/v1/accounts",
            Some(reg_body.clone()),
            Some(&full.token),
            Some(&idem),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{reg}");
        assert_eq!(reg["idempotent_replay"], false);
        assert_eq!(reg["username_norm"], username);
        assert_eq!(reg["status"], "active");
        let account_id = reg["account_id"].as_str().expect("account id").to_string();
        assert!(!reg.to_string().contains(&password));

        let (s, replay) = call(
            &app,
            Method::POST,
            "/account-api/v1/accounts",
            Some(reg_body),
            Some(&full.token),
            Some(&idem),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{replay}");
        assert_eq!(replay["idempotent_replay"], true);
        assert_eq!(replay["account_id"], account_id);

        let (s, conflict) = call(
            &app,
            Method::POST,
            "/account-api/v1/accounts",
            Some(json!({
                "username": format!("v{suffix}"),
                "password": format!("G2Api-{suffix}-Other-Passphrase-2026!"),
                "invite_code": invite_code,
            })),
            Some(&full.token),
            Some(&idem),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT, "{conflict}");

        // --- get account ---
        let path = format!("/account-api/v1/accounts/{account_id}");
        let (s, got) = call(&app, Method::GET, &path, None, Some(&read.token), None).await;
        assert_eq!(s, StatusCode::OK, "{got}");
        assert_eq!(got["username_norm"], username);
        let (s, _) = call(
            &app,
            Method::GET,
            "/account-api/v1/accounts/00000000-0000-0000-0000-000000000000",
            None,
            Some(&read.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = call(
            &app,
            Method::GET,
            "/account-api/v1/accounts/not-a-uuid",
            None,
            Some(&read.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // --- credential reset + enrollment redeem ---
        let reset_path = format!("/account-api/v1/accounts/{account_id}/credential-reset");
        let (s, reset) = call(
            &app,
            Method::POST,
            &reset_path,
            Some(json!({"expires_in_seconds": 600})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{reset}");
        let ticket = reset["ticket"].as_str().expect("ticket").to_string();
        assert!(ticket.starts_with("tenr_"));

        let new_password = format!("G2Redeem-{suffix}-Passphrase-2026!");
        let (s, _) = call(
            &app,
            Method::POST,
            "/account-api/v1/enrollment/redeem",
            Some(json!({"ticket": ticket, "password": new_password})),
            Some(&read.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "read scope cannot redeem");
        let (s, redeemed) = call(
            &app,
            Method::POST,
            "/account-api/v1/enrollment/redeem",
            Some(json!({"ticket": ticket, "password": new_password})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{redeemed}");
        assert_eq!(redeemed["account_id"], account_id);
        let (s, again) = call(
            &app,
            Method::POST,
            "/account-api/v1/enrollment/redeem",
            Some(json!({"ticket": ticket, "password": new_password})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT, "{again}");
        assert_eq!(again["error"], "enrollment_used");

        // --- status transitions require confirmation token ---
        let status_path = format!("/account-api/v1/accounts/{account_id}/status");
        let (s, _) = call(
            &app,
            Method::POST,
            &status_path,
            Some(json!({"action": "suspend", "confirm": "wrong"})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, sus) = call(
            &app,
            Method::POST,
            &status_path,
            Some(json!({"action": "suspend", "confirm": account_id, "reason": "router test"})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{sus}");
        assert_eq!(sus["status"], "suspended");
        let (s, restored) = call(
            &app,
            Method::POST,
            &status_path,
            Some(json!({"action": "restore", "confirm": account_id})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{restored}");
        assert_eq!(restored["status"], "active");

        // --- session revoke ---
        let (s, revoked) = call(
            &app,
            Method::POST,
            "/account-api/v1/sessions/revoke",
            Some(json!({"account_id": account_id})),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{revoked}");
        assert_eq!(revoked["sessions_revoked"], 0);

        // --- protected-account enforcement at the server API boundary ---
        let protected_username = format!("p{suffix}");
        let protected_resp = store
            .register_account(&RegisterAccountRequest {
                username: protected_username.clone(),
                password: format!("G2Protected-{suffix}-Passphrase-2026!"),
                display_name: None,
                invite_code: None,
                policy: RegistrationPolicy::OperatorOnly,
                actor: "account_api_test".into(),
                idempotency_key: None,
                existing_account: false,
            })
            .await
            .expect("register synthetic protected account");
        let protected_id = protected_resp.account_id.to_string();
        {
            let _guard = ProtectedEnvGuard::set(Some(&protected_id));
            let p_reset_path = format!("/account-api/v1/accounts/{protected_id}/credential-reset");
            let (s, body) = call(
                &app,
                Method::POST,
                &p_reset_path,
                Some(json!({"expires_in_seconds": 600})),
                Some(&full.token),
                None,
            )
            .await;
            assert_eq!(s, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"], "protected_account");
            let p_status_path = format!("/account-api/v1/accounts/{protected_id}/status");
            let (s, body) = call(
                &app,
                Method::POST,
                &p_status_path,
                Some(json!({"action": "suspend", "confirm": protected_id})),
                Some(&full.token),
                None,
            )
            .await;
            assert_eq!(s, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"], "protected_account");
            let (s, body) = call(
                &app,
                Method::POST,
                "/account-api/v1/sessions/revoke",
                Some(json!({"account_id": protected_id})),
                Some(&full.token),
                None,
            )
            .await;
            assert_eq!(s, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"], "protected_account");

            // Reads and login-backed state stay intact; status/state_rev unchanged.
            let p_get_path = format!("/account-api/v1/accounts/{protected_id}");
            let (s, got) = call(&app, Method::GET, &p_get_path, None, Some(&read.token), None).await;
            assert_eq!(s, StatusCode::OK, "{got}");
            assert_eq!(got["status"], "active");
            assert_eq!(got["state_rev"], 0);

            // Fail closed when the protected-account configuration is malformed.
            let _bad = ProtectedEnvGuard::set(Some("not-a-uuid"));
            let (s, body) = call(
                &app,
                Method::POST,
                &status_path,
                Some(json!({"action": "suspend", "confirm": account_id})),
                Some(&full.token),
                None,
            )
            .await;
            assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["error"], "protected_account_config_invalid");
        }
        // The ordinary account is still active and unchanged after the
        // fail-closed request above.
        let (s, got) = call(&app, Method::GET, &path, None, Some(&read.token), None).await;
        assert_eq!(s, StatusCode::OK, "{got}");
        assert_eq!(got["status"], "active");

        // --- registration policy mapping: operator_only and closed ---
        store
            .set_registration_policy(RegistrationPolicy::OperatorOnly, "account-api-test")
            .await
            .expect("set operator policy");
        let (s, op) = call(
            &app,
            Method::POST,
            "/account-api/v1/accounts",
            Some(json!({
                "username": format!("v{suffix}"),
                "password": format!("G2Operator-{suffix}-Passphrase-2026!"),
            })),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{op}");
        store
            .set_registration_policy(RegistrationPolicy::Closed, "account-api-test")
            .await
            .expect("set closed policy");
        let (s, closed) = call(
            &app,
            Method::POST,
            "/account-api/v1/accounts",
            Some(json!({
                "username": format!("w{suffix}"),
                "password": format!("G2Closed-{suffix}-Passphrase-2026!"),
            })),
            Some(&full.token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{closed}");
        assert_eq!(closed["error"], "registration_closed");

        // Restore baseline and disable the disposable service clients.
        store
            .set_registration_policy(RegistrationPolicy::InviteOnly, "account-api-test")
            .await
            .expect("restore baseline policy");
        store
            .disable_service_client(&full_id)
            .await
            .expect("disable full client");
        store
            .disable_service_client(&read_id)
            .await
            .expect("disable read client");
        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(0x4732_5445_5354_4C4Fi64)
            .execute(&mut lock_conn)
            .await;
    }
}

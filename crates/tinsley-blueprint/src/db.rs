//! G3 Blueprint database mode: explicit gate runtime, least-privilege
//! `tinsley_blueprint` read models, admin configuration helpers and the
//! loopback server account API client.
//!
//! All database access goes through `tinsley-store`'s pool; Blueprint holds no
//! write privilege on `game` tables. URLs/tokens are never logged.

use crate::config::DbModeConfig;
use crate::error::{ApiError, ApiResult};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::sync::Mutex;
use std::time::Duration;
use tinsley_store::{AccountId, Store, StoreConfig, StoreError};

const ADMIN_AUDIT_SQL: &str =
    "SELECT admin.audit_append($1, $2, $3, $4, $5, $6, $7, $8)";

/// In-memory Welcome Mail draft for database mode.
///
/// The G2 schema has immutable template revisions (`admin.welcome_template_revisions`)
/// and an active pointer (`admin.welcome_active`) but no draft table. In
/// database mode the Blueprint draft is kept process-local until activation,
/// which publishes an immutable revision through `tinsley_store`. Drafts do
/// not survive a Blueprint restart; this is documented and never written to a
/// local JSON file.
#[derive(Clone, Debug)]
pub struct WelcomeDraft {
    pub template: Value,
    pub updated_at_ms: i64,
    pub updated_by: String,
}

/// Connected database-mode runtime. Present only when the explicit gate is on.
pub struct DbRuntime {
    pub store: Store,
    pub account_api: Option<AccountApi>,
    welcome_draft: Mutex<Option<WelcomeDraft>>,
}

impl std::fmt::Debug for DbRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbRuntime")
            .field("account_api", &self.account_api)
            .field("welcome_draft", &self.welcome_draft.lock().ok().map(|g| g.is_some()))
            .finish()
    }
}

impl DbRuntime {
    pub fn get_welcome_draft(&self) -> Option<WelcomeDraft> {
        self.welcome_draft
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_welcome_draft(&self, template: Value, by: &str) -> WelcomeDraft {
        let draft = WelcomeDraft {
            template,
            updated_at_ms: crate::util::now_ms(),
            updated_by: by.to_string(),
        };
        *self
            .welcome_draft
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(draft.clone());
        draft
    }

    pub fn clear_welcome_draft(&self) {
        *self
            .welcome_draft
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn account_api_configured(&self) -> bool {
        self.account_api
            .as_ref()
            .map(|a| a.token.is_some())
            .unwrap_or(false)
    }

    pub fn pool(&self) -> &PgPool {
        self.store.pool()
    }
}

/// Safe error category for startup logs; never includes URLs or DB internals.
fn safe_startup_error(err: &StoreError) -> String {
    match err {
        StoreError::Config(msg) => format!("configuration error: {msg}"),
        StoreError::Database(_) => "database connection or query failed".to_string(),
        other => format!("{other}"),
    }
}

/// Connect using the `tinsley_blueprint` role and fail closed on a schema
/// version mismatch. No fallback to file mode.
pub async fn connect(cfg: &DbModeConfig) -> Result<std::sync::Arc<DbRuntime>, String> {
    if !cfg.enabled {
        return Err("database mode is not enabled".into());
    }
    let url = cfg
        .database_url
        .as_deref()
        .ok_or_else(|| "TINSLEY_BLUEPRINT_DATABASE_URL is missing".to_string())?;
    let mut store_cfg = StoreConfig::default();
    store_cfg.application_name = "tinsley-blueprint".to_string();
    store_cfg.max_connections = 8;
    let store = Store::connect(url, store_cfg)
        .await
        .map_err(|e| format!("database connection failed: {}", safe_startup_error(&e)))?;
    store
        .check_schema_version()
        .await
        .map_err(|e| format!("database schema check failed: {}", safe_startup_error(&e)))?;
    let account_api = match cfg.account_api_url.as_deref() {
        Some(base_url) => Some(AccountApi::new(base_url, cfg.service_token.as_deref())?),
        None => None,
    };
    Ok(std::sync::Arc::new(DbRuntime {
        store,
        account_api,
        welcome_draft: Mutex::new(None),
    }))
}

// ---------------------------------------------------------------------------
// admin audit + DB timestamp helpers
// ---------------------------------------------------------------------------

pub fn ts_ms(dt: DateTime<Utc>) -> i64 {
    dt.timestamp_millis()
}

pub fn opt_ts_ms(dt: Option<DateTime<Utc>>) -> Value {
    dt.map(|d| json!(ts_ms(d))).unwrap_or(Value::Null)
}

/// Append a Blueprint admin audit row to `admin.audit_log` through the
/// SECURITY DEFINER function (hash-chained). Never pass secrets/tokens here.
pub async fn admin_audit(
    pool: &PgPool,
    actor: &str,
    role: &str,
    action: &str,
    target: Option<&str>,
    detail: Value,
) -> ApiResult<()> {
    sqlx::query(ADMIN_AUDIT_SQL)
        .bind(actor)
        .bind("admin")
        .bind(role)
        .bind(action)
        .bind(target)
        .bind("ok")
        .bind(detail)
        .bind(None::<&str>)
        .execute(pool)
        .await
        .map_err(|_| ApiError::internal("database audit append failed"))?;
    Ok(())
}

pub async fn admin_audit_in_tx(
    conn: &mut sqlx::PgConnection,
    actor: &str,
    role: &str,
    action: &str,
    target: Option<&str>,
    detail: Value,
) -> ApiResult<()> {
    sqlx::query(ADMIN_AUDIT_SQL)
        .bind(actor)
        .bind("admin")
        .bind(role)
        .bind(action)
        .bind(target)
        .bind("ok")
        .bind(detail)
        .bind(None::<&str>)
        .execute(conn)
        .await
        .map_err(|_| ApiError::internal("database audit append failed"))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// account read models (game.v_account_summary + ops.v_online_sessions + admin.audit_log)
// ---------------------------------------------------------------------------

fn summary_json_from_row(row: &sqlx::postgres::PgRow) -> ApiResult<(AccountId, Value)> {
    let account_id: AccountId = row
        .try_get("account_id")
        .map_err(|_| ApiError::internal("account summary decode failed"))?;
    let username_display: String = row.try_get("username_display").unwrap_or_default();
    let status: String = row.try_get("status").unwrap_or_default();
    let role_id: i64 = row.try_get("role_id").unwrap_or(0);
    let state_rev: i64 = row.try_get("state_rev").unwrap_or(0);
    let existing_account: bool = row.try_get("existing_account").unwrap_or(false);
    let created_at: DateTime<Utc> = row
        .try_get("created_at")
        .map_err(|_| ApiError::internal("account summary decode failed"))?;
    let updated_at: DateTime<Utc> = row
        .try_get("updated_at")
        .map_err(|_| ApiError::internal("account summary decode failed"))?;
    let online_sessions: i64 = row.try_get("online_sessions").unwrap_or(0);
    let (account_class, account_class_basis) = crate::api_players::classify_account(&username_display);
    Ok((
        account_id,
        json!({
            "account_id": account_id.to_string(),
            "account": username_display,
            "username_display": username_display,
            "status": status,
            "role_id": role_id.to_string(),
            "state_rev": state_rev,
            "existing_account": existing_account,
            "created_at_ms": ts_ms(created_at),
            "updated_at_ms": ts_ms(updated_at),
            "online": online_sessions > 0,
            "online_sessions": online_sessions,
            "account_class": account_class,
            "account_class_basis": account_class_basis,
            "account_class_confidence": "heuristic",
            "account_class_authoritative": false,
            "source": "game.v_account_summary",
        }),
    ))
}

const SUMMARY_SELECT: &str = "SELECT a.account_id, a.username_display, a.status, a.role_id, \
    a.state_rev, a.existing_account, a.created_at, a.updated_at, \
    (SELECT count(*) FROM ops.v_online_sessions o WHERE o.account_id = a.account_id) AS online_sessions \
    FROM game.v_account_summary a";

const SUMMARY_FILTER: &str = "($1 = '' OR a.username_display ILIKE '%' || $1 || '%' \
    OR a.account_id::text ILIKE '%' || $1 || '%' \
    OR a.status ILIKE '%' || $1 || '%' \
    OR a.role_id::text ILIKE '%' || $1 || '%') \
    AND ($2 = '' OR a.status = $2)";

/// Bounded list/search over the read view. q matches display name, account id,
/// status or role id; status filters exactly.
pub async fn list_accounts_view(
    pool: &PgPool,
    q: Option<&str>,
    status: Option<&str>,
    limit: i64,
    offset: i64,
) -> ApiResult<(i64, Vec<Value>)> {
    let q = q.unwrap_or("").trim();
    let status = status.unwrap_or("").trim();
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);
    let count_sql = format!("SELECT count(*) FROM game.v_account_summary a WHERE {SUMMARY_FILTER}");
    let total: i64 = sqlx::query_scalar(&count_sql)
        .bind(q)
        .bind(status)
        .fetch_one(pool)
        .await
        .map_err(|_| ApiError::internal("account list query failed"))?;
    let sql = format!(
        "{SUMMARY_SELECT} WHERE {SUMMARY_FILTER} ORDER BY a.created_at ASC, a.account_id ASC LIMIT $3 OFFSET $4"
    );
    let rows = sqlx::query(&sql)
        .bind(q)
        .bind(status)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(|_| ApiError::internal("account list query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let (_id, v) = summary_json_from_row(row)?;
        out.push(v);
    }
    Ok((total, out))
}

/// All matching summaries (bounded) used for the legacy `/api/players` shape
/// where heuristic class filtering/pagination happens in memory.
pub async fn query_account_summaries(
    pool: &PgPool,
    q: Option<&str>,
    status: Option<&str>,
    max_rows: i64,
) -> ApiResult<Vec<Value>> {
    let q = q.unwrap_or("").trim();
    let status = status.unwrap_or("").trim();
    let sql = format!(
        "{SUMMARY_SELECT} WHERE {SUMMARY_FILTER} ORDER BY a.created_at ASC, a.account_id ASC LIMIT $3"
    );
    let rows = sqlx::query(&sql)
        .bind(q)
        .bind(status)
        .bind(max_rows.clamp(1, 5000))
        .fetch_all(pool)
        .await
        .map_err(|_| ApiError::internal("account list query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let (_id, v) = summary_json_from_row(row)?;
        out.push(v);
    }
    Ok(out)
}

/// Find one account by UUID or display name (case-insensitive).
pub async fn find_account(pool: &PgPool, lookup: &str) -> ApiResult<Option<(AccountId, Value)>> {
    let lookup = lookup.trim();
    if lookup.is_empty() || lookup.len() > 128 {
        return Err(ApiError::bad_request("invalid account identifier"));
    }
    let sql = format!(
        "{SUMMARY_SELECT} WHERE a.account_id::text = $1 OR lower(a.username_display) = lower($1) \
         ORDER BY (a.account_id::text = $1) DESC, a.created_at ASC LIMIT 1"
    );
    let row = sqlx::query(&sql)
        .bind(lookup)
        .fetch_optional(pool)
        .await
        .map_err(|_| ApiError::internal("account lookup query failed"))?;
    match row {
        Some(row) => Ok(Some(summary_json_from_row(&row)?)),
        None => Ok(None),
    }
}

/// Active unexpired online sessions from `ops.v_online_sessions`.
pub async fn online_sessions(pool: &PgPool, account_id: AccountId) -> ApiResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT s.account_id, s.username_display, s.session_id::text AS session_id, \
                s.instance_id::text AS instance_id, s.process_kind, \
                s.pid, s.conn_id, s.revision_seen, s.created_at, s.last_seen_at, \
                s.lease_expires_at, s.state \
         FROM ops.v_online_sessions s WHERE s.account_id = $1 \
         ORDER BY s.last_seen_at DESC, s.session_id ASC",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("online session query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let session_id: String = row
            .try_get("session_id")
            .map_err(|_| ApiError::internal("online session decode failed"))?;
        let instance_id: String = row
            .try_get("instance_id")
            .map_err(|_| ApiError::internal("online session decode failed"))?;
        let created_at: DateTime<Utc> = row
            .try_get("created_at")
            .map_err(|_| ApiError::internal("online session decode failed"))?;
        let last_seen_at: DateTime<Utc> = row
            .try_get("last_seen_at")
            .map_err(|_| ApiError::internal("online session decode failed"))?;
        let lease_expires_at: DateTime<Utc> = row
            .try_get("lease_expires_at")
            .map_err(|_| ApiError::internal("online session decode failed"))?;
        out.push(json!({
            "session_id": session_id.to_string(),
            "instance_id": instance_id.to_string(),
            "process_kind": row.try_get::<String, _>("process_kind").unwrap_or_default(),
            "pid": row.try_get::<Option<i32>, _>("pid").ok().flatten(),
            "conn_id": row.try_get::<Option<i64>, _>("conn_id").ok().flatten(),
            "revision_seen": row.try_get::<i64, _>("revision_seen").unwrap_or(0),
            "created_at_ms": ts_ms(created_at),
            "last_seen_at_ms": ts_ms(last_seen_at),
            "lease_expires_at_ms": ts_ms(lease_expires_at),
            "state": row.try_get::<String, _>("state").unwrap_or_default(),
        }));
    }
    Ok(out)
}

/// Recent audit rows for an account from `admin.audit_log`.
pub async fn recent_account_audit(pool: &PgPool, account_id: AccountId) -> ApiResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT id, ts, actor, actor_kind, role, action, target, result, detail, correlation_id \
         FROM admin.audit_log WHERE target = $1 ORDER BY id DESC LIMIT 25",
    )
    .bind(account_id.to_string())
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("account audit query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let ts: DateTime<Utc> = row
            .try_get("ts")
            .map_err(|_| ApiError::internal("account audit decode failed"))?;
        out.push(json!({
            "id": row.try_get::<i64, _>("id").unwrap_or(0),
            "ts_ms": ts_ms(ts),
            "actor": row.try_get::<String, _>("actor").unwrap_or_default(),
            "actor_kind": row.try_get::<String, _>("actor_kind").unwrap_or_default(),
            "role": row.try_get::<String, _>("role").unwrap_or_default(),
            "action": row.try_get::<String, _>("action").unwrap_or_default(),
            "target": row.try_get::<Option<String>, _>("target").ok().flatten(),
            "result": row.try_get::<String, _>("result").unwrap_or_default(),
            "detail": row.try_get::<Value, _>("detail").unwrap_or_else(|_| json!({})),
            "correlation_id": row.try_get::<Option<String>, _>("correlation_id").ok().flatten(),
        }));
    }
    Ok(out)
}

/// Detailed account object including online sessions and recent admin audit.
pub async fn account_detail_json(
    pool: &PgPool,
    account_id: AccountId,
    mut base: Value,
) -> ApiResult<Value> {
    let sessions = online_sessions(pool, account_id).await?;
    let audit = recent_account_audit(pool, account_id).await?;
    if let Some(obj) = base.as_object_mut() {
        obj.insert("online_sessions_detail".into(), json!(sessions));
        obj.insert("online".into(), json!(!sessions.is_empty()));
        obj.insert("recent_admin_audit".into(), json!(audit));
        obj.insert("database_mode".into(), json!(true));
        obj.insert(
            "persistence".into(),
            json!({
                "mode": "database",
                "read_views": ["game.v_account_summary", "ops.v_online_sessions", "admin.audit_log"],
                "game_state_mutations": "server-owned; Blueprint has no write grant on game tables",
            }),
        );
    }
    Ok(base)
}

// ---------------------------------------------------------------------------
// G4 read models: audit, mail/account helpers, dossier, overview
// ---------------------------------------------------------------------------

/// Non-deleted accounts visible to Blueprint for mail recipient pickers and
/// label resolution (`game.v_account_summary`). Bounded.
pub async fn list_accounts_for_mail(pool: &PgPool) -> ApiResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT a.account_id::text AS account_id, a.username_display, a.role_id, a.status \
         FROM game.v_account_summary a WHERE a.status <> 'deleted' \
         ORDER BY a.username_display ASC, a.account_id ASC LIMIT 5000",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("account list query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(json!({
            "account_id": row.try_get::<String, _>("account_id").unwrap_or_default(),
            "account": row.try_get::<String, _>("username_display").unwrap_or_default(),
            "role_id": row.try_get::<i64, _>("role_id").unwrap_or(0),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
        }));
    }
    Ok(out)
}

/// Overview account/online statistics for database mode. Class filtering is
/// still performed by `api_players::classify_account` in the caller.
pub async fn overview_stats(pool: &PgPool) -> ApiResult<(i64, Vec<String>, i64)> {
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game.v_account_summary WHERE status <> 'deleted'",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| ApiError::internal("overview account count query failed"))?;
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT username_display FROM game.v_account_summary WHERE status <> 'deleted' \
         ORDER BY username_display ASC, account_id ASC LIMIT 10000",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("overview account list query failed"))?;
    let online: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT account_id) FROM ops.v_online_sessions",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| ApiError::internal("overview online session query failed"))?;
    Ok((total, names, online))
}

/// Bounded read over `admin.audit_log` mapped to the Blueprint audit entry
/// shape. `q` searches actor, role, action, target, result and detail text.
pub async fn query_admin_audit(
    pool: &PgPool,
    actor: &str,
    action: &str,
    q: &str,
    limit: i64,
) -> ApiResult<Vec<Value>> {
    let limit = limit.clamp(1, 2000);
    let rows = sqlx::query(
        "SELECT id, ts, actor, actor_kind, role, action, target, result, detail, correlation_id \
         FROM admin.audit_log \
         WHERE ($1 = '' OR lower(actor) = lower($1)) \
           AND ($2 = '' OR position($2 in lower(action)) > 0) \
           AND ($3 = '' OR position($3 in lower(concat_ws(' ', actor, role, action, \
                coalesce(target, ''), result, detail::text))) > 0) \
         ORDER BY ts DESC, id DESC LIMIT $4",
    )
    .bind(actor)
    .bind(action)
    .bind(q)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("admin audit query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let ts: DateTime<Utc> = row
            .try_get("ts")
            .map_err(|_| ApiError::internal("admin audit decode failed"))?;
        out.push(json!({
            "id": row.try_get::<i64, _>("id").unwrap_or(0),
            "ts_ms": ts_ms(ts),
            "actor": row.try_get::<String, _>("actor").unwrap_or_default(),
            "actor_kind": row.try_get::<String, _>("actor_kind").unwrap_or_default(),
            "role": row.try_get::<String, _>("role").unwrap_or_default(),
            "action": row.try_get::<String, _>("action").unwrap_or_default(),
            "target": row.try_get::<Option<String>, _>("target").ok().flatten(),
            "result": row.try_get::<String, _>("result").unwrap_or_default(),
            "detail": row.try_get::<Value, _>("detail").unwrap_or_else(|_| json!({})),
            "correlation_id": row.try_get::<Option<String>, _>("correlation_id").ok().flatten(),
            "source": "admin.audit_log",
        }));
    }
    Ok(out)
}

/// Dossier mail/welcome summary using only readable game views/columns and
/// admin.mail_* tables. Local save/mail JSON is never read.
pub async fn account_mail_summary(
    pool: &PgPool,
    account_id: AccountId,
    account_label: &str,
    role_id: i64,
) -> ApiResult<Value> {
    use sqlx::Row;
    let id_text = account_id.to_string();
    let labels = vec![
        id_text.clone(),
        account_label.to_string(),
        role_id.to_string(),
    ];
    // Admin/Blueprint mail rows targeted by account id or a matching label
    // (mirrors the server's account label matching in load_admin_mail_for_account).
    let admin_rows = sqlx::query(
        "SELECT m.mail_id, m.batch_id, m.sender, m.subject, m.created_at_ms, m.expires_at, \
                m.created_by, r.account_id::text AS account_id, r.account_label, r.delivered_at \
         FROM admin.mail_messages m \
         JOIN admin.mail_recipients r ON r.mail_id = m.mail_id \
         WHERE r.account_id = $1 OR (r.account_id IS NULL AND r.account_label = ANY($2::text[])) \
         ORDER BY m.mail_id DESC LIMIT 200",
    )
    .bind(account_id)
    .bind(&labels)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("account admin mail query failed"))?;
    let mail_ids: Vec<i64> = admin_rows
        .iter()
        .filter_map(|r| r.try_get::<i64, _>("mail_id").ok())
        .collect();
    let mut claim_map: std::collections::HashMap<i64, (bool, Option<i64>, Option<i64>)> =
        std::collections::HashMap::new();
    if !mail_ids.is_empty() {
        let claim_rows = sqlx::query(
            "SELECT mail_id, delivered_at, claimed_at, deleted_at FROM game.v_mail_claims \
             WHERE account_id = $1 AND mail_id = ANY($2::bigint[])",
        )
        .bind(account_id)
        .bind(&mail_ids)
        .fetch_all(pool)
        .await
        .map_err(|_| ApiError::internal("account mail claim query failed"))?;
        for row in &claim_rows {
            let mid: i64 = row.try_get("mail_id").unwrap_or(0);
            let delivered: Option<DateTime<Utc>> = row.try_get("delivered_at").ok().flatten();
            let _claimed: Option<DateTime<Utc>> = row.try_get("claimed_at").ok().flatten();
            let deleted: Option<DateTime<Utc>> = row.try_get("deleted_at").ok().flatten();
            claim_map.insert(
                mid,
                (delivered.is_some(), delivered.map(ts_ms), deleted.map(ts_ms)),
            );
        }
    }
    let mut admin_mails = Vec::with_capacity(admin_rows.len());
    for row in &admin_rows {
        let mail_id: i64 = row.try_get("mail_id").unwrap_or(0);
        let expires_at: i64 = row.try_get("expires_at").unwrap_or(i64::MAX);
        let recipient_delivered: Option<DateTime<Utc>> =
            row.try_get("delivered_at").ok().flatten();
        let (claim_delivered, _claim_deliv_ms, claim_deleted_ms) =
            claim_map.get(&mail_id).cloned().unwrap_or((false, None, None));
        admin_mails.push(json!({
            "mail_id": mail_id,
            "batch_id": row.try_get::<Option<String>, _>("batch_id").ok().flatten(),
            "sender": row.try_get::<String, _>("sender").unwrap_or_default(),
            "subject": row.try_get::<String, _>("subject").unwrap_or_default(),
            "created_at_ms": row.try_get::<i64, _>("created_at_ms").unwrap_or(0),
            "expires_at_ms": if expires_at == i64::MAX { Value::Null } else { json!(expires_at) },
            "created_by": row.try_get::<String, _>("created_by").unwrap_or_default(),
            "account_id": row.try_get::<Option<String>, _>("account_id").ok().flatten(),
            "account_label": row.try_get::<Option<String>, _>("account_label").ok().flatten(),
            "delivered_at_ms": recipient_delivered.map(ts_ms),
            "claimed": false,
            "deleted": claim_deleted_ms.is_some(),
            "delivered": recipient_delivered.is_some() || claim_delivered,
        }));
    }
    // Mailbox claim state (includes Welcome deliveries projected into
    // game.account_mail as well as server-projected admin mail state).
    let claim_rows = sqlx::query(
        "SELECT mail_id, delivered_at, read_at, claimed_at, deleted_at, entitlement_key, \
                welcome_mode, welcome_expires_at \
         FROM game.v_mail_claims WHERE account_id = $1 \
         ORDER BY mail_id DESC LIMIT 200",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("account mail claim query failed"))?;
    let mut claimed_ids = Vec::new();
    let mut deleted_ids = Vec::new();
    let mut claims = Vec::with_capacity(claim_rows.len());
    for row in &claim_rows {
        let mail_id: i64 = row.try_get("mail_id").unwrap_or(0);
        let delivered_at: Option<DateTime<Utc>> = row.try_get("delivered_at").ok().flatten();
        let read_at: Option<DateTime<Utc>> = row.try_get("read_at").ok().flatten();
        let claimed_at: Option<DateTime<Utc>> = row.try_get("claimed_at").ok().flatten();
        let deleted_at: Option<DateTime<Utc>> = row.try_get("deleted_at").ok().flatten();
        let welcome_expires: Option<DateTime<Utc>> =
            row.try_get("welcome_expires_at").ok().flatten();
        if claimed_at.is_some() {
            claimed_ids.push(mail_id);
        }
        if deleted_at.is_some() {
            deleted_ids.push(mail_id);
        }
        claims.push(json!({
            "account": account_label,
            "account_id": id_text,
            "mail_id": mail_id,
            "delivered": delivered_at.is_some(),
            "read": read_at.is_some(),
            "claimed": claimed_at.is_some(),
            "deleted": deleted_at.is_some(),
            "delivered_at_ms": delivered_at.map(ts_ms),
            "read_at_ms": read_at.map(ts_ms),
            "claimed_at_ms": claimed_at.map(ts_ms),
            "deleted_at_ms": deleted_at.map(ts_ms),
            "entitlement_key": row.try_get::<Option<String>, _>("entitlement_key").ok().flatten(),
            "welcome_mode": row.try_get::<Option<String>, _>("welcome_mode").ok().flatten(),
            "welcome_expires_at_ms": welcome_expires.map(ts_ms),
        }));
    }
    // Mark admin mail claim flags from the mailbox projection.
    for m in admin_mails.iter_mut() {
        if let Some(mid) = m.get("mail_id").and_then(|v| v.as_i64()) {
            if claimed_ids.contains(&mid) {
                m["claimed"] = json!(true);
            }
        }
    }
    let welcome_rows = sqlx::query(
        "SELECT d.mail_id, d.mode, d.entitlement_key, d.expires_at, \
                m.delivered_at, m.read_at, m.claimed_at, m.deleted_at \
         FROM game.welcome_deliveries d \
         LEFT JOIN game.account_mail m ON m.account_id = d.account_id AND m.mail_id = d.mail_id \
         WHERE d.account_id = $1 ORDER BY d.mail_id DESC LIMIT 50",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("account welcome delivery query failed"))?;
    let mut welcome = Vec::with_capacity(welcome_rows.len());
    for row in &welcome_rows {
        let expires_at: Option<DateTime<Utc>> = row.try_get("expires_at").ok().flatten();
        let delivered_at: Option<DateTime<Utc>> = row.try_get("delivered_at").ok().flatten();
        let read_at: Option<DateTime<Utc>> = row.try_get("read_at").ok().flatten();
        let claimed_at: Option<DateTime<Utc>> = row.try_get("claimed_at").ok().flatten();
        let deleted_at: Option<DateTime<Utc>> = row.try_get("deleted_at").ok().flatten();
        welcome.push(json!({
            "mail_id": row.try_get::<i64, _>("mail_id").unwrap_or(0),
            "mode": row.try_get::<String, _>("mode").unwrap_or_default(),
            "entitlement_key": row.try_get::<String, _>("entitlement_key").unwrap_or_default(),
            "expires_at_ms": expires_at.map(ts_ms),
            "delivered_at_ms": delivered_at.map(ts_ms),
            "read_at_ms": read_at.map(ts_ms),
            "claimed_at_ms": claimed_at.map(ts_ms),
            "deleted_at_ms": deleted_at.map(ts_ms),
        }));
    }
    Ok(json!({
        "claimed_ids": claimed_ids,
        "deleted_ids": deleted_ids,
        "admin_mails": admin_mails,
        "claims": claims,
        "welcome_deliveries": welcome,
    }))
}

// ---------------------------------------------------------------------------
// G4 read models: gameplay views, snapshots metadata, access policy views
// ---------------------------------------------------------------------------

fn row_ts_ms(dt: &DateTime<Utc>) -> i64 {
    dt.timestamp_millis()
}

/// Read all gameplay read-only views (migration 0006) for one account and build
/// both a legacy-compatible `{progress, prog}` pair for the shared semantic
/// resolvers and raw view rows for the dossier. No local save files are read.
pub async fn load_account_gameplay(pool: &PgPool, account_id: AccountId) -> ApiResult<Value> {
    // One read-only REPEATABLE READ snapshot keeps every gameplay view in a
    // dossier response on the same persisted revision, so a concurrent
    // character/equipment transfer cannot mix pre- and post-transfer rows.
    let mut tx = pool
        .begin()
        .await
        .map_err(|_| ApiError::internal("gameplay read transaction failed"))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("gameplay read snapshot setup failed"))?;
    // --- account_progress / v_player_progress ---
    let state_rev: i64 = sqlx::query_scalar(
        "SELECT state_rev FROM game.v_account_summary WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay account revision query failed"))?
    .unwrap_or(0);
    let progress_row = sqlx::query(
        "SELECT gender, role_name, second_role_name, named, map_id, main_task_id, \
                main_task_doc, role_id, progress_present, progression_present, updated_at \
         FROM game.v_player_progress WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay progress query failed"))?;

    let mut progress_json = Value::Null;
    let mut progress_present = false;
    let mut progression_present = false;
    if let Some(r) = &progress_row {
        let updated_at: DateTime<Utc> = r
            .try_get("updated_at")
            .map_err(|_| ApiError::internal("gameplay progress decode failed"))?;
        progress_present = r.try_get::<bool, _>("progress_present").unwrap_or(false);
        progression_present = r
            .try_get::<bool, _>("progression_present")
            .unwrap_or(false);
        progress_json = json!({
            "account_id": account_id.to_string(),
            "gender": r.try_get::<Option<i16>, _>("gender").ok().flatten(),
            "role_name": r.try_get::<Option<String>, _>("role_name").ok().flatten(),
            "second_role_name": r.try_get::<Option<String>, _>("second_role_name").ok().flatten(),
            "named": r.try_get::<bool, _>("named").unwrap_or(false),
            "map_id": r
                .try_get::<Option<i64>, _>("map_id")
                .ok()
                .flatten()
                .map(|v| v.to_string()),
            "main_task_id": r.try_get::<Option<i64>, _>("main_task_id").ok().flatten(),
            "main_task_doc": r.try_get::<Value, _>("main_task_doc").unwrap_or_else(|_| json!({})),
            "role_id": r
                .try_get::<Option<i64>, _>("role_id")
                .ok()
                .flatten()
                .map(|v| v.to_string()),
            "progress_present": progress_present,
            "progression_present": progression_present,
            "updated_at_ms": row_ts_ms(&updated_at),
        });
    }

    // --- quest states ---
    let qs_rows = sqlx::query(
        "SELECT scope, task_key, slot, task_id, task_type, step_idx, progress, finished, \
                subquest, updated_at \
         FROM game.v_player_quest_states WHERE account_id = $1 \
         ORDER BY scope, slot, task_key",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay quest state query failed"))?;
    let mut quest_states = Vec::with_capacity(qs_rows.len());
    let mut main_task = Value::Null;
    let mut side_tasks_map = serde_json::Map::new();
    for r in &qs_rows {
        let scope: String = r.try_get("scope").unwrap_or_default();
        let task_key: String = r.try_get("task_key").unwrap_or_default();
        let slot: i32 = r.try_get("slot").unwrap_or(0);
        let task_id: i64 = r.try_get("task_id").unwrap_or(0);
        let task_type: i32 = r.try_get("task_type").unwrap_or(0);
        let step_idx: i32 = r.try_get("step_idx").unwrap_or(0);
        let progress: Value = r.try_get("progress").unwrap_or_else(|_| json!([]));
        let finished: Value = r.try_get("finished").unwrap_or_else(|_| json!([]));
        let subquest: bool = r.try_get("subquest").unwrap_or(false);
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        let task_value = json!({
            "task_id": task_id,
            "task_type": task_type,
            "step_idx": step_idx,
            "progress": progress,
            "finished": finished,
            "subquest": subquest,
        });
        if scope == "main" && main_task.is_null() {
            main_task = task_value.clone();
        } else if scope == "side" {
            side_tasks_map.insert(task_key.clone(), task_value.clone());
        }
        quest_states.push(json!({
            "scope": scope,
            "task_key": task_key,
            "slot": slot,
            "task_id": task_id,
            "task_type": task_type,
            "step_idx": step_idx,
            "progress": progress,
            "finished": finished,
            "subquest": subquest,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- inventory ---
    let inv_rows = sqlx::query(
        "SELECT position, item_id, count, updated_at FROM game.v_player_inventory \
         WHERE account_id = $1 ORDER BY position, item_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay inventory query failed"))?;
    let mut inventory = Vec::with_capacity(inv_rows.len());
    let mut legacy_items = Vec::with_capacity(inv_rows.len());
    for r in &inv_rows {
        let position: i32 = r.try_get("position").unwrap_or(0);
        let item_id: i64 = r.try_get("item_id").unwrap_or(0);
        let count: i32 = r.try_get("count").unwrap_or(0);
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        let item_id_s = item_id.to_string();
        legacy_items.push(json!([item_id_s, count]));
        inventory.push(json!({
            "position": position,
            "item_id": item_id_s,
            "count": count,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- characters ---
    let ch_rows = sqlx::query(
        "SELECT inst_id, char_id, level, exp, break_level, claimed_break_levels, \
                motive_uniq_id, skin_id, updated_at \
         FROM game.v_player_characters WHERE account_id = $1 ORDER BY inst_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay character query failed"))?;
    let mut characters = Vec::with_capacity(ch_rows.len());
    let mut chars_map = serde_json::Map::new();
    for r in &ch_rows {
        let inst_id: i64 = r.try_get("inst_id").unwrap_or(0);
        let char_id: i64 = r.try_get("char_id").unwrap_or(0);
        let level: i32 = r.try_get("level").unwrap_or(1);
        let exp: i64 = r.try_get("exp").unwrap_or(0);
        let break_level: i32 = r.try_get("break_level").unwrap_or(0);
        let claimed_break_levels: Value = r
            .try_get("claimed_break_levels")
            .unwrap_or_else(|_| json!([]));
        let motive_uniq_id: i64 = r.try_get("motive_uniq_id").unwrap_or(0);
        let skin_id: i64 = r.try_get("skin_id").unwrap_or(0);
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        let inst_id_s = inst_id.to_string();
        let char_id_s = char_id.to_string();
        let motive_uniq_s = motive_uniq_id.to_string();
        // Keep the wire type aligned with the string serializer on both the
        // legacy-compatible map and the dossier row.
        let skin_id_s = skin_id.to_string();
        chars_map.insert(
            inst_id_s.clone(),
            json!({
                "level": level,
                "exp": exp,
                "break_level": break_level,
                "claimed_break_lvs": claimed_break_levels,
                "motive_uniq_id": motive_uniq_s,
                "skin_id": skin_id_s,
            }),
        );
        characters.push(json!({
            "account_id": account_id.to_string(),
            "inst_id": inst_id_s,
            "char_id": char_id_s,
            "level": level,
            "exp": exp,
            "break_level": break_level,
            "claimed_break_levels": claimed_break_levels,
            "motive_uniq_id": motive_uniq_s,
            "skin_id": skin_id_s,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- roster ---
    let roster_rows = sqlx::query(
        "SELECT position, char_id, updated_at FROM game.v_player_roster \
         WHERE account_id = $1 ORDER BY position, char_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay roster query failed"))?;
    let mut roster = Vec::with_capacity(roster_rows.len());
    let mut roster_ids = Vec::with_capacity(roster_rows.len());
    for r in &roster_rows {
        let position: i32 = r.try_get("position").unwrap_or(0);
        let char_id: i64 = r.try_get("char_id").unwrap_or(0);
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        let char_id_s = char_id.to_string();
        roster_ids.push(json!(char_id_s));
        roster.push(json!({
            "position": position,
            "char_id": char_id_s,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- wallets ---
    let wallet_rows = sqlx::query(
        "SELECT money_type, amount, updated_at FROM game.v_player_wallets \
         WHERE account_id = $1 ORDER BY money_type",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay wallet query failed"))?;
    let mut wallets = Vec::with_capacity(wallet_rows.len());
    let mut wallet_map = serde_json::Map::new();
    for r in &wallet_rows {
        let money_type: i32 = r.try_get("money_type").unwrap_or(0);
        let amount: i64 = r.try_get("amount").unwrap_or(0);
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        wallet_map.insert(money_type.to_string(), json!(amount));
        wallets.push(json!({
            "money_type": money_type,
            "amount": amount,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    let wallet_legacy_row = sqlx::query(
        "SELECT amount, updated_at FROM game.v_player_wallet_legacy WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay legacy wallet query failed"))?;
    let wallet_legacy = wallet_legacy_row
        .as_ref()
        .map(|r| {
            let amount: i64 = r.try_get("amount").unwrap_or(0);
            let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
            json!({
                "amount": amount,
                "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
            })
        })
        .unwrap_or(Value::Null);

    // --- unique items ---
    let uniq_rows = sqlx::query(
        "SELECT kind, uniq_id, item_id, data, updated_at FROM game.v_player_unique_items \
         WHERE account_id = $1 ORDER BY kind, uniq_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay unique item query failed"))?;
    let mut unique_items = Vec::with_capacity(uniq_rows.len());
    let mut motives_map = serde_json::Map::new();
    let mut equipment_map = serde_json::Map::new();
    for r in &uniq_rows {
        let kind: String = r.try_get("kind").unwrap_or_default();
        let uniq_id: i64 = r.try_get("uniq_id").unwrap_or(0);
        let item_id: i64 = r.try_get("item_id").unwrap_or(0);
        let data: Value = r.try_get("data").unwrap_or_else(|_| json!({}));
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        let clean_data = crate::util::stringify_id_fields(&data);
        if kind == "motive" {
            motives_map.insert(uniq_id.to_string(), clean_data.clone());
        } else {
            equipment_map.insert(uniq_id.to_string(), clean_data.clone());
        }
        unique_items.push(json!({
            "kind": kind,
            "uniq_id": uniq_id.to_string(),
            "item_id": item_id.to_string(),
            "data": clean_data,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- accepted tasks ---
    let acc_rows = sqlx::query(
        "SELECT task_id, position, accepted_at FROM game.v_player_quest_accepted \
         WHERE account_id = $1 ORDER BY position, task_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay accepted quest query failed"))?;
    let mut accepted_tasks = Vec::with_capacity(acc_rows.len());
    let mut accepted_tasks_json = Vec::with_capacity(acc_rows.len());
    for r in &acc_rows {
        let task_id: i64 = r.try_get("task_id").unwrap_or(0);
        let position: i32 = r.try_get("position").unwrap_or(0);
        let accepted_at: Option<DateTime<Utc>> = r.try_get("accepted_at").ok();
        accepted_tasks.push(json!(task_id));
        accepted_tasks_json.push(json!({
            "task_id": task_id,
            "position": position,
            "accepted_at_ms": accepted_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- quest completions ---
    let comp_rows = sqlx::query(
        "SELECT task_id, completed, completed_pos, finish_claimed, finish_claimed_pos, \
                updated_at \
         FROM game.v_player_quest_completions WHERE account_id = $1 ORDER BY task_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay quest completion query failed"))?;
    let mut quest_completions = Vec::with_capacity(comp_rows.len());
    let mut completed: Vec<(i32, i64)> = Vec::new();
    let mut finish_claimed: Vec<(i32, i64)> = Vec::new();
    for r in &comp_rows {
        let task_id: i64 = r.try_get("task_id").unwrap_or(0);
        let completed_flag: bool = r.try_get("completed").unwrap_or(false);
        let completed_pos: Option<i32> = r.try_get("completed_pos").ok().flatten();
        let finish_flag: bool = r.try_get("finish_claimed").unwrap_or(false);
        let finish_pos: Option<i32> = r.try_get("finish_claimed_pos").ok().flatten();
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        if let Some(pos) = completed_pos {
            completed.push((pos, task_id));
        }
        if let Some(pos) = finish_pos {
            finish_claimed.push((pos, task_id));
        }
        quest_completions.push(json!({
            "task_id": task_id,
            "completed": completed_flag,
            "completed_pos": completed_pos,
            "finish_claimed": finish_flag,
            "finish_claimed_pos": finish_pos,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }
    completed.sort_by_key(|(pos, _)| *pos);
    finish_claimed.sort_by_key(|(pos, _)| *pos);
    let completed_tasks: Vec<Value> = completed.into_iter().map(|(_, id)| json!(id)).collect();
    let task_finish_claimed: Vec<Value> = finish_claimed
        .into_iter()
        .map(|(_, id)| json!(id))
        .collect();

    // --- team state / members ---
    let team_state_row = sqlx::query(
        "SELECT slot, team_level, team_exp, pending_team_exp, claimed_levels, updated_at \
         FROM game.v_player_team_state WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay team state query failed"))?;
    let team_state = team_state_row
        .as_ref()
        .map(|r| {
            let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
            json!({
                "slot": r.try_get::<i32, _>("slot").unwrap_or(1),
                "team_level": r.try_get::<i32, _>("team_level").unwrap_or(1),
                "team_exp": r.try_get::<i64, _>("team_exp").unwrap_or(0),
                "pending_team_exp": r.try_get::<i64, _>("pending_team_exp").unwrap_or(0),
                "claimed_levels": r.try_get::<Value, _>("claimed_levels").unwrap_or_else(|_| json!([])),
                "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
            })
        })
        .unwrap_or(Value::Null);

    let member_rows = sqlx::query(
        "SELECT position, inst_id, char_id, gems, has_gems, updated_at \
         FROM game.v_player_team_members WHERE account_id = $1 ORDER BY position, inst_id",
    )
    .bind(account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("gameplay team member query failed"))?;
    let mut team_members = Vec::with_capacity(member_rows.len());
    let mut legacy_members = Vec::with_capacity(member_rows.len());
    for r in &member_rows {
        let position: i32 = r.try_get("position").unwrap_or(0);
        let inst_id: i64 = r.try_get("inst_id").unwrap_or(0);
        let char_id: i64 = r.try_get("char_id").unwrap_or(0);
        let gems: Value = r.try_get("gems").unwrap_or_else(|_| json!([]));
        let gems = crate::util::normalize_gems_value(&gems);
        let has_gems: bool = r.try_get("has_gems").unwrap_or(false);
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        let inst_id_s = inst_id.to_string();
        let char_id_s = char_id.to_string();
        if has_gems {
            legacy_members.push(json!([inst_id_s, char_id_s, gems.clone()]));
        } else {
            legacy_members.push(json!([inst_id_s, char_id_s]));
        }
        team_members.push(json!({
            "position": position,
            "inst_id": inst_id_s,
            "char_id": char_id_s,
            "gems": gems,
            "has_gems": has_gems,
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        }));
    }

    // --- legacy-compatible state objects for semantic resolvers ---
    let progress_legacy = if progress_present {
        if let Some(r) = &progress_row {
            let role_id = r.try_get::<Option<i64>, _>("role_id").ok().flatten();
            let gender = r.try_get::<Option<i16>, _>("gender").ok().flatten();
            let role_name = r.try_get::<Option<String>, _>("role_name").ok().flatten();
            let second_role_name = r
                .try_get::<Option<String>, _>("second_role_name")
                .ok()
                .flatten();
            let named = r.try_get::<bool, _>("named").unwrap_or(false);
            let map_id = r.try_get::<Option<i64>, _>("map_id").ok().flatten();
            json!({
                "role_id": role_id.unwrap_or(0).to_string(),
                "gender": gender.unwrap_or(1),
                "role_name": role_name.unwrap_or_default(),
                "second_role_name": second_role_name.unwrap_or_default(),
                "named": named,
                "map_id": map_id.unwrap_or(0).to_string(),
                "task": main_task.clone(),
                "items": legacy_items,
            })
        } else {
            Value::Null
        }
    } else {
        Value::Null
    };

    let prog_legacy = if progression_present {
        let team_level = team_state
            .get("team_level")
            .and_then(|v| v.as_i64())
            .unwrap_or(1);
        let team_exp = team_state
            .get("team_exp")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let pending_team_exp = team_state
            .get("pending_team_exp")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let claimed_levels = team_state
            .get("claimed_levels")
            .cloned()
            .unwrap_or_else(|| json!([]));
        // Preserve deterministic key order via BTreeMap-like sorted maps; JSON
        // object ordering is not semantically relevant to the resolvers.
        let mut map = serde_json::Map::new();
        map.insert("wallet".into(), Value::Object(wallet_map));
        map.insert("chars".into(), Value::Object(chars_map));
        map.insert("motives".into(), Value::Object(motives_map));
        map.insert("equipment".into(), Value::Object(equipment_map));
        map.insert("side_tasks".into(), Value::Object(side_tasks_map));
        map.insert("accepted_tasks".into(), Value::Array(accepted_tasks));
        map.insert("completed_tasks".into(), Value::Array(completed_tasks));
        map.insert("task_finish_claimed".into(), Value::Array(task_finish_claimed));
        map.insert("team_level".into(), json!(team_level));
        map.insert("team_exp".into(), json!(team_exp));
        map.insert("pending_team_exp".into(), json!(pending_team_exp));
        map.insert("claimed_levels".into(), claimed_levels);
        // tracked_tasks lives in a free-form account_documents helper document
        // that is intentionally not exposed; leaves an empty list.
        map.insert("tracked_tasks".into(), json!([]));
        Value::Object(map)
    } else {
        Value::Null
    };

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("gameplay read commit failed"))?;

    Ok(json!({
        "state_rev": state_rev,
        "progress": progress_legacy,
        "prog": prog_legacy,
        "progress_row": progress_json,
        "progress_present": progress_present,
        "progression_present": progression_present,
        "characters": characters,
        "roster": roster,
        "roster_ids": roster_ids,
        "inventory": inventory,
        "wallets": wallets,
        "wallet_legacy": wallet_legacy,
        "unique_items": unique_items,
        "quest_states": quest_states,
        "quest_completions": quest_completions,
        "accepted_tasks": accepted_tasks_json,
        "team_state": team_state,
        "team_members": team_members,
        "team": {
            "slot": team_state.get("slot").and_then(|v| v.as_i64()).unwrap_or(1),
            "members": legacy_members,
        },
        "source": [
            "game.v_player_progress",
            "game.v_player_characters",
            "game.v_player_roster",
            "game.v_player_inventory",
            "game.v_player_wallets",
            "game.v_player_wallet_legacy",
            "game.v_player_unique_items",
            "game.v_player_quest_states",
            "game.v_player_quest_completions",
            "game.v_player_quest_accepted",
            "game.v_player_team_state",
            "game.v_player_team_members"
        ],
    }))
}

/// Bounded gameplay overview map keyed by account UUID for the players list.
pub async fn gameplay_overview_map(
    pool: &PgPool,
) -> ApiResult<std::collections::HashMap<String, Value>> {
    let rows = sqlx::query(
        "SELECT a.account_id::text AS account_id, p.map_id, p.role_id, p.main_task_id, \
                ts.team_level, ts.team_exp, \
                (SELECT count(*) FROM game.v_player_roster r WHERE r.account_id = a.account_id) AS roster_count, \
                (SELECT count(*) FROM game.v_player_quest_states q WHERE q.account_id = a.account_id AND q.scope = 'side') AS side_quests, \
                (SELECT count(*) FROM game.v_player_quest_completions c WHERE c.account_id = a.account_id AND c.completed_pos IS NOT NULL) AS completed_tasks \
         FROM game.v_account_summary a \
         LEFT JOIN game.v_player_progress p ON p.account_id = a.account_id \
         LEFT JOIN game.v_player_team_state ts ON ts.account_id = a.account_id \
         LIMIT 10000",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("gameplay overview query failed"))?;
    let mut out = std::collections::HashMap::new();
    for r in &rows {
        let account_id: String = r.try_get("account_id").unwrap_or_default();
        out.insert(
            account_id,
            json!({
                "map_id": r.try_get::<Option<i64>, _>("map_id").ok().flatten(),
                "role_id": r.try_get::<Option<i64>, _>("role_id").ok().flatten(),
                "main_task_id": r.try_get::<Option<i64>, _>("main_task_id").ok().flatten(),
                "team_level": r.try_get::<Option<i32>, _>("team_level").ok().flatten(),
                "team_exp": r.try_get::<Option<i64>, _>("team_exp").ok().flatten(),
                "roster_count": r.try_get::<i64, _>("roster_count").unwrap_or(0),
                "side_quests": r.try_get::<i64, _>("side_quests").unwrap_or(0),
                "completed_tasks": r.try_get::<i64, _>("completed_tasks").unwrap_or(0),
            }),
        );
    }
    Ok(out)
}

/// Metadata-only snapshot inventory from `game.v_account_snapshots` (never the
/// snapshot payload). Optionally filtered by account.
pub async fn list_account_snapshots(
    pool: &PgPool,
    account_id: Option<AccountId>,
    limit: i64,
) -> ApiResult<Vec<Value>> {
    let limit = limit.clamp(1, 1000);
    let rows = sqlx::query(
        "SELECT s.snapshot_id::text AS snapshot_id, s.account_id::text AS account_id, \
                a.username_display, s.name, s.source, s.source_revision, s.created_at, \
                s.sha256, s.payload_ref \
         FROM game.v_account_snapshots s \
         LEFT JOIN game.v_account_summary a ON a.account_id = s.account_id \
         WHERE ($1::uuid IS NULL OR s.account_id = $1) \
         ORDER BY s.created_at DESC, s.snapshot_id LIMIT $2",
    )
    .bind(account_id)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("account snapshot metadata query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let created_at: Option<DateTime<Utc>> = r.try_get("created_at").ok();
        out.push(json!({
            "snapshot_id": r.try_get::<String, _>("snapshot_id").unwrap_or_default(),
            "account_id": r.try_get::<String, _>("account_id").unwrap_or_default(),
            "account": r.try_get::<Option<String>, _>("username_display").ok().flatten(),
            "name": r.try_get::<String, _>("name").unwrap_or_default(),
            "source": r.try_get::<String, _>("source").unwrap_or_default(),
            "source_revision": r.try_get::<Option<i64>, _>("source_revision").ok().flatten(),
            "created_at_ms": created_at.as_ref().map(row_ts_ms),
            "sha256": r.try_get::<String, _>("sha256").unwrap_or_default(),
            "payload_ref": r.try_get::<Option<String>, _>("payload_ref").ok().flatten(),
            "metadata_only": true,
        }));
    }
    Ok(out)
}

/// Roster ownership map (account identifiers -> owned character ids) for
/// duplicate-character validation in database-mode mail/welcome flows.
pub async fn roster_characters(
    pool: &PgPool,
    accounts: &[String],
) -> ApiResult<std::collections::HashMap<String, std::collections::HashSet<u64>>> {
    let mut out: std::collections::HashMap<String, std::collections::HashSet<u64>> =
        std::collections::HashMap::new();
    if accounts.is_empty() {
        return Ok(out);
    }
    let mut keys: Vec<String> = Vec::new();
    for a in accounts {
        keys.push(a.to_ascii_lowercase());
        keys.push(a.clone());
    }
    keys.sort();
    keys.dedup();
    let rows = sqlx::query(
        "SELECT a.account_id::text AS account_id, lower(a.username_display) AS display_lower, \
                r.char_id \
         FROM game.v_player_roster r \
         JOIN game.v_account_summary a ON a.account_id = r.account_id \
         WHERE lower(a.username_display) = ANY($1::text[]) \
            OR a.account_id::text = ANY($1::text[])",
    )
    .bind(&keys)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("roster ownership query failed"))?;
    for r in &rows {
        let account_id: String = r.try_get("account_id").unwrap_or_default();
        let display_lower: String = r.try_get("display_lower").unwrap_or_default();
        let char_id: i64 = r.try_get("char_id").unwrap_or(0);
        if char_id <= 0 {
            continue;
        }
        let cid = char_id as u64;
        if !display_lower.is_empty() {
            out.entry(display_lower).or_default().insert(cid);
        }
        if !account_id.is_empty() {
            out.entry(account_id).or_default().insert(cid);
        }
    }
    Ok(out)
}

/// Invite history view (`access.v_invite_codes`; never the code hash). Bounded.
pub async fn list_invite_codes(pool: &PgPool) -> ApiResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT invite_id::text AS invite_id, max_uses, uses, expires_at, created_by, \
                created_at, disabled_at, note \
         FROM access.v_invite_codes \
         ORDER BY created_at DESC, invite_id LIMIT 500",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("invite code query failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let expires_at: Option<DateTime<Utc>> = r.try_get("expires_at").ok().flatten();
        let created_at: Option<DateTime<Utc>> = r.try_get("created_at").ok();
        let disabled_at: Option<DateTime<Utc>> = r.try_get("disabled_at").ok().flatten();
        out.push(json!({
            "invite_id": r.try_get::<String, _>("invite_id").unwrap_or_default(),
            "max_uses": r.try_get::<i32, _>("max_uses").unwrap_or(0),
            "uses": r.try_get::<i32, _>("uses").unwrap_or(0),
            "expires_at_ms": expires_at.as_ref().map(row_ts_ms),
            "created_by": r.try_get::<String, _>("created_by").unwrap_or_default(),
            "created_at_ms": created_at.as_ref().map(row_ts_ms),
            "disabled_at_ms": disabled_at.as_ref().map(row_ts_ms),
            "note": r.try_get::<Option<String>, _>("note").ok().flatten(),
        }));
    }
    Ok(out)
}

/// Registration policy read view (`access.v_registration_settings`).
pub async fn registration_policy(pool: &PgPool) -> ApiResult<Option<Value>> {
    let row = sqlx::query(
        "SELECT singleton, policy, updated_by, updated_at \
         FROM access.v_registration_settings WHERE singleton",
    )
    .fetch_optional(pool)
    .await
    .map_err(|_| ApiError::internal("registration policy query failed"))?;
    Ok(row.map(|r| {
        let updated_at: Option<DateTime<Utc>> = r.try_get("updated_at").ok();
        json!({
            "singleton": r.try_get::<bool, _>("singleton").unwrap_or(true),
            "policy": r.try_get::<String, _>("policy").unwrap_or_default(),
            "updated_by": r.try_get::<Option<String>, _>("updated_by").ok().flatten(),
            "updated_at_ms": updated_at.as_ref().map(row_ts_ms),
        })
    }))
}

// ---------------------------------------------------------------------------
// server account API client (loopback HTTP only)
// ---------------------------------------------------------------------------

/// Minimal loopback HTTP client for the server-owned account API. No external
/// HTTP dependency is required; bodies are bounded and errors never include
/// the bearer token or raw database errors.
#[derive(Clone)]
pub struct AccountApi {
    host: String,
    port: u16,
    base_path: String,
    token: Option<String>,
}

impl std::fmt::Debug for AccountApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountApi")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("base_path", &self.base_path)
            .field("token_configured", &self.token.is_some())
            .finish()
    }
}

impl AccountApi {
    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    pub fn new(base_url: &str, token: Option<&str>) -> Result<Self, String> {
        let trimmed = base_url.trim().trim_end_matches('/');
        let rest = trimmed
            .strip_prefix("http://")
            .ok_or_else(|| "TINSLEY_SERVER_ACCOUNT_API_URL must use http:// on loopback".to_string())?;
        if rest.contains('@') {
            return Err("TINSLEY_SERVER_ACCOUNT_API_URL must not contain credentials".into());
        }
        let (authority, base_path) = match rest.split_once('/') {
            Some((a, p)) => (a.to_string(), format!("/{}", p.trim_end_matches('/'))),
            None => (rest.to_string(), String::new()),
        };
        let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
            let end = stripped
                .find(']')
                .ok_or_else(|| "TINSLEY_SERVER_ACCOUNT_API_URL has an invalid IPv6 host".to_string())?;
            let host = stripped[..end].to_string();
            let after = &stripped[end + 1..];
            let port = match after.strip_prefix(':') {
                Some(p) if !p.is_empty() => p
                    .parse::<u16>()
                    .map_err(|_| "TINSLEY_SERVER_ACCOUNT_API_URL has an invalid port".to_string())?,
                _ => 80,
            };
            (host, port)
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) if !p.is_empty() => (
                    h.to_string(),
                    p.parse::<u16>()
                        .map_err(|_| "TINSLEY_SERVER_ACCOUNT_API_URL has an invalid port".to_string())?,
                ),
                _ => (authority.clone(), 80),
            }
        };
        let host = if host.eq_ignore_ascii_case("localhost") {
            "127.0.0.1".to_string()
        } else {
            host
        };
        let loopback = host == "127.0.0.1" || host == "::1";
        if !loopback {
            return Err("TINSLEY_SERVER_ACCOUNT_API_URL must be loopback".into());
        }
        Ok(Self {
            host,
            port,
            base_path,
            token: token.map(|s| s.to_string()),
        })
    }

    fn require_token(&self) -> ApiResult<&str> {
        self.token.as_deref().ok_or_else(|| {
            ApiError::unavailable(
                "server account API service token is not configured in database mode; account mutations fail closed",
            )
        })
    }

    async fn request(&self, method: &str, path: &str, body: Option<&Value>) -> ApiResult<Value> {
        self.request_with_headers(method, path, body, &[]).await
    }

    async fn request_with_headers(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
    ) -> ApiResult<Value> {
        let token = self.require_token()?;
        let body_bytes = match body {
            Some(v) => serde_json::to_vec(v)
                .map_err(|_| ApiError::internal("account API request serialization failed"))?,
            None => Vec::new(),
        };
        let full_path = format!("{}{}", self.base_path, path);
        let mut req = format!(
            "{method} {full_path} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Bearer {token}\r\nAccept: application/json\r\nConnection: close\r\n",
            self.host, self.port
        );
        for (k, v) in headers {
            if k.eq_ignore_ascii_case("authorization") || k.eq_ignore_ascii_case("host") {
                continue;
            }
            if k.chars().any(|c| c.is_control() || c == ':' || c == '\r' || c == '\n')
                || v.chars().any(|c| c.is_control())
            {
                return Err(ApiError::bad_request("invalid account API request header"));
            }
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if body.is_some() {
            req.push_str("Content-Type: application/json\r\n");
        }
        req.push_str(&format!("Content-Length: {}\r\n\r\n", body_bytes.len()));
        let mut bytes = req.into_bytes();
        bytes.extend_from_slice(&body_bytes);

        let addr = format!("{}:{}", self.host, self.port);
        let mut stream = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::TcpStream::connect(&addr),
        )
        .await
        .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API connect timed out"))?
        .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API is unreachable"))?;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tokio::time::timeout(Duration::from_secs(5), stream.write_all(&bytes))
            .await
            .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API write timed out"))?
            .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API write failed"))?;
        let mut raw = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut raw))
            .await
            .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API read timed out"))?
            .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API read failed"))?;
        let (status, payload) = parse_http_response(&raw)?;
        if (200..300).contains(&status) {
            return Ok(payload);
        }
        let code = payload
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("request_rejected");
        let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
        let message = if status_code == StatusCode::UNAUTHORIZED {
            "server account API rejected the configured service token".to_string()
        } else {
            format!("server account API rejected request: {code}")
        };
        Err(ApiError::new(status_code, "ACCOUNT_API_REJECTED", message))
    }

    pub async fn set_account_status(
        &self,
        account_id: &str,
        action: &str,
        reason: Option<&str>,
        confirm: &str,
    ) -> ApiResult<Value> {
        let path = format!("/account-api/v1/accounts/{account_id}/status");
        let mut body = json!({ "action": action, "confirm": confirm });
        if let Some(r) = reason {
            body["reason"] = json!(r);
        }
        self.request("POST", &path, Some(&body)).await
    }

    pub async fn revoke_sessions(&self, account_id: &str) -> ApiResult<Value> {
        self.request(
            "POST",
            "/account-api/v1/sessions/revoke",
            Some(&json!({ "account_id": account_id })),
        )
        .await
    }

    pub async fn credential_reset(
        &self,
        account_id: &str,
        expires_in_seconds: Option<u64>,
        must_change: Option<bool>,
    ) -> ApiResult<Value> {
        let path = format!("/account-api/v1/accounts/{account_id}/credential-reset");
        let mut body = serde_json::Map::new();
        if let Some(s) = expires_in_seconds {
            body.insert("expires_in_seconds".into(), json!(s));
        }
        if let Some(m) = must_change {
            body.insert("must_change".into(), json!(m));
        }
        self.request("POST", &path, Some(&Value::Object(body))).await
    }

    pub async fn create_account(
        &self,
        username: &str,
        password: &str,
        display_name: Option<&str>,
        invite_code: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> ApiResult<Value> {
        let mut body = serde_json::Map::new();
        body.insert("username".into(), json!(username));
        body.insert("password".into(), json!(password));
        if let Some(d) = display_name {
            body.insert("display_name".into(), json!(d));
        }
        if let Some(c) = invite_code {
            body.insert("invite_code".into(), json!(c));
        }
        let headers: Vec<(&str, &str)> = idempotency_key
            .map(|k| vec![("Idempotency-Key", k)])
            .unwrap_or_default();
        self.request_with_headers(
            "POST",
            "/account-api/v1/accounts",
            Some(&Value::Object(body)),
            &headers,
        )
        .await
    }

    pub async fn create_invite(
        &self,
        max_uses: Option<i32>,
        expires_in_seconds: Option<u64>,
        note: Option<&str>,
    ) -> ApiResult<Value> {
        let mut body = serde_json::Map::new();
        if let Some(m) = max_uses {
            body.insert("max_uses".into(), json!(m));
        }
        if let Some(s) = expires_in_seconds {
            body.insert("expires_in_seconds".into(), json!(s));
        }
        if let Some(n) = note {
            body.insert("note".into(), json!(n));
        }
        self.request("POST", "/account-api/v1/invites", Some(&Value::Object(body)))
            .await
    }
}

fn parse_http_response(raw: &[u8]) -> ApiResult<(u16, Value)> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API returned a malformed response"))?;
    let head = std::str::from_utf8(&raw[..sep]).map_err(|_| {
        ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API returned a malformed response")
    })?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API returned an invalid status"))?;
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if k == "content-length" {
                content_length = v.parse::<usize>().ok();
            }
        }
    }
    let body = &raw[sep + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else if let Some(len) = content_length {
        body[..body.len().min(len)].to_vec()
    } else {
        body.to_vec()
    };
    let payload = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };
    Ok((status, payload))
}

fn decode_chunked(mut body: &[u8]) -> ApiResult<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = body.windows(2).position(|w| w == b"\r\n") else {
            return Err(ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API returned malformed chunked data"));
        };
        let len_str = std::str::from_utf8(&body[..pos]).unwrap_or("").trim();
        let len = usize::from_str_radix(len_str.split(';').next().unwrap_or(""), 16).map_err(|_| {
            ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API returned malformed chunked data")
        })?;
        body = &body[pos + 2..];
        if len == 0 {
            break;
        }
        if body.len() < len {
            return Err(ApiError::new(StatusCode::BAD_GATEWAY, "ACCOUNT_API_UNAVAILABLE", "server account API returned truncated chunked data"));
        }
        out.extend_from_slice(&body[..len]);
        body = &body[len..];
        if body.starts_with(b"\r\n") {
            body = &body[2..];
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_api_url_parsing_is_loopback_only() {
        let api = AccountApi::new("http://127.0.0.1:18081", Some("tsvc_test")).unwrap();
        assert_eq!(api.host, "127.0.0.1");
        assert_eq!(api.port, 18081);
        assert!(api.token.is_some());
        assert!(AccountApi::new("http://example.com:18081", Some("x")).is_err());
        assert!(AccountApi::new("https://127.0.0.1:18081", Some("x")).is_err());
        let api = AccountApi::new("http://localhost:18081/base/", None).unwrap();
        assert_eq!(api.host, "127.0.0.1");
        assert_eq!(api.base_path, "/base");
        assert!(!api.token.is_some());
    }

    #[test]
    fn redacted_debug_does_not_print_secrets() {
        let api = AccountApi::new("http://127.0.0.1:18081", Some("tsvc_super_secret")).unwrap();
        let shown = format!("{api:?}");
        assert!(!shown.contains("tsvc_super_secret"));
        assert!(shown.contains("token_configured: true"));
    }
}

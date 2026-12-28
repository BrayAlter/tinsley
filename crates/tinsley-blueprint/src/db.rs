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
            "role_id": role_id,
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
        let token = self.require_token()?;
        let body_bytes = match body {
            Some(v) => serde_json::to_vec(v)
                .map_err(|_| ApiError::internal("account API request serialization failed"))?,
            None => Vec::new(),
        };
        let full_path = format!("{}{}", self.base_path, path);
        let mut req = format!(
            "{method} {full_path} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Bearer {}\r\nAccept: application/json\r\nConnection: close\r\n",
            self.host, self.port, token
        );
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

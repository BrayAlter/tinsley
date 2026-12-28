//! Audit append (through the hash-chaining `admin.audit_append` function) and
//! chain verification for the `admin.audit_log` table.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, Row};

use crate::error::StoreError;
use crate::store::Store;
use crate::tokens::sha256_hex;

/// Append one audit row inside an existing transaction/connection.
///
/// `admin.audit_append` is SECURITY DEFINER: `tinsley_server` can append
/// without holding privileges on `admin.audit_log`. The function takes an
/// advisory transaction lock, chains `prev_hash`, and stores
/// `row_hash = sha256(concat_ws('|', prev_hash, ts_utc, actor, actor_kind, role,
/// action, target, result, detail::text, correlation_id))`.
#[allow(clippy::too_many_arguments)]
pub async fn audit_append(
    conn: &mut PgConnection,
    actor: &str,
    actor_kind: &str,
    role: &str,
    action: &str,
    target: Option<&str>,
    result: &str,
    detail: Value,
    correlation_id: Option<&str>,
) -> Result<i64, StoreError> {
    let id: i64 = sqlx::query_scalar("SELECT admin.audit_append($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(actor)
        .bind(actor_kind)
        .bind(role)
        .bind(action)
        .bind(target)
        .bind(result)
        .bind(detail)
        .bind(correlation_id)
        .fetch_one(conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    Ok(id)
}

/// Result of walking the audit hash chain in id order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditChainStatus {
    pub rows: i64,
    /// Every row's `prev_hash` equals the previous row's `row_hash`.
    pub linked: bool,
    /// Every row's `row_hash` recomputes from its fields and `prev_hash`.
    pub recomputed: bool,
    pub first_broken_id: Option<i64>,
}

/// Verify the whole audit chain. Requires SELECT on `admin.audit_log`
/// (Blueprint or migrator role).
pub async fn verify_audit_chain(store: &Store) -> Result<AuditChainStatus, StoreError> {
    let rows = sqlx::query(
        "SELECT id, ts, actor, actor_kind, role, action, COALESCE(target, '') AS target, result, \
                detail::text AS detail_text, COALESCE(correlation_id, '') AS correlation_id, \
                COALESCE(prev_hash, '') AS prev_hash, row_hash \
         FROM admin.audit_log ORDER BY id ASC",
    )
    .fetch_all(store.pool())
    .await
    .map_err(StoreError::from_sqlx)?;

    let mut status = AuditChainStatus {
        rows: rows.len() as i64,
        linked: true,
        recomputed: true,
        first_broken_id: None,
    };
    let mut previous_hash = String::new();
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let ts: DateTime<Utc> = row.try_get("ts")?;
        let actor: String = row.try_get("actor")?;
        let actor_kind: String = row.try_get("actor_kind")?;
        let role: String = row.try_get("role")?;
        let action: String = row.try_get("action")?;
        let target: String = row.try_get("target")?;
        let result: String = row.try_get("result")?;
        let detail_text: String = row.try_get("detail_text")?;
        let correlation_id: String = row.try_get("correlation_id")?;
        let prev_hash: String = row.try_get("prev_hash")?;
        let row_hash: String = row.try_get("row_hash")?;

        let ts_text = ts.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string();
        let hash_input = [
            prev_hash.as_str(),
            ts_text.as_str(),
            actor.as_str(),
            actor_kind.as_str(),
            role.as_str(),
            action.as_str(),
            target.as_str(),
            result.as_str(),
            detail_text.as_str(),
            correlation_id.as_str(),
        ]
        .join("|");
        let recomputed = sha256_hex(hash_input.as_bytes());

        let linked_ok = prev_hash == previous_hash;
        let hash_ok = recomputed == row_hash;
        if (!linked_ok || !hash_ok) && status.first_broken_id.is_none() {
            status.first_broken_id = Some(id);
            status.linked &= linked_ok;
            status.recomputed &= hash_ok;
        }
        if !linked_ok {
            status.linked = false;
        }
        if !hash_ok {
            status.recomputed = false;
        }
        previous_hash = row_hash;
    }
    Ok(status)
}

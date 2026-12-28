//! Database-mode health / privilege posture endpoint (`GET /api/database/health`).
//!
//! Reports only safe metadata: schema version, role name, database name,
//! latency, pool size and relation privileges. It never returns connection
//! URLs, credentials, tokens or raw database error text.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::util::now_ms;
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

const READABLE: &[(&str, &str, &str)] = &[
    ("accounts_view", "game.v_account_summary", "Account list/detail read model"),
    ("player_list_view", "game.v_player_list", "Non-deleted player list view"),
    ("mail_claims_view", "game.v_mail_claims", "Mailbox claim read model"),
    ("online_sessions_view", "ops.v_online_sessions", "Online session read model"),
    ("audit_log", "admin.audit_log", "Admin audit trail"),
    ("mail_batches", "admin.mail_batches", "Sparrow mail batch log"),
    ("mail_messages", "admin.mail_messages", "Sparrow mail messages"),
    ("mail_recipients", "admin.mail_recipients", "Sparrow mail recipients"),
    ("welcome_template_revisions", "admin.welcome_template_revisions", "Welcome immutable revisions"),
    ("welcome_active", "admin.welcome_active", "Welcome active pointer"),
    ("reward_policy_versions", "admin.reward_policy_versions", "Reward policy versions"),
    ("reward_policy_active", "admin.reward_policy_active", "Reward policy active pointer"),
    ("economy_profiles", "admin.economy_profiles", "Economy profiles"),
    ("economy_active", "admin.economy_active", "Economy active pointer"),
];

const RECOMMENDED_GRANTS: &[(&str, &str, &str)] = &[
    ("game.account_progress", "player_dossier", "Level, map, role name and main-task pointer for the read-only player dossier"),
    ("game.bag_items", "player_dossier", "Inventory stack read model"),
    ("game.wallets", "player_dossier", "Wallet balance read model"),
    ("game.characters", "player_dossier", "Owned character level/break read model"),
    ("game.account_roster", "character_admin", "Roster view and duplicate-character ownership validation"),
    ("game.unique_items", "character_admin", "Equipment/motive unique item read model"),
    ("game.quest_states", "quest_inspector", "Quest state read model for the quest inspector"),
    ("game.quest_completions", "quest_inspector", "Quest completion/finish-claim read model"),
    ("game.account_snapshots", "account_snapshots", "Account snapshot inventory/recovery read model (server-owned mutations)"),
    ("access.invite_codes", "account_management", "Invite status/history read model (never the code hash)"),
    ("access.registration_settings", "account_management", "Registration policy read model"),
];

async fn has_privilege(
    pool: &sqlx::PgPool,
    relation: &str,
    privilege: &str,
) -> bool {
    let ok: Option<bool> = sqlx::query_scalar(
        "SELECT has_table_privilege(current_user, to_regclass($1), $2)",
    )
    .bind(relation)
    .bind(privilege)
    .fetch_one(pool)
    .await
    .ok()
    .flatten();
    ok.unwrap_or(false)
}

pub async fn health(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let Some(rt) = &st.db else {
        return Err(ApiError::unavailable(
            "database health is only available in database mode (TINSLEY_BLUEPRINT_DB_MODE=1); file mode reports no database connection",
        ));
    };
    let started = Instant::now();
    let health = rt.store.health().await;
    let latency_ms = started.elapsed().as_millis() as i64;
    let (connected, schema_version, schema_ok, server_version, expected) = match &health {
        Ok(h) => (
            true,
            h.schema_version,
            h.schema_ok,
            h.server_version.clone(),
            h.expected_schema_version,
        ),
        Err(_) => (false, 0, false, String::new(), tinsley_store::expected_schema_version()),
    };
    let pool = rt.pool();
    let mut readable = Vec::with_capacity(READABLE.len());
    let mut all_readable = true;
    for (id, relation, purpose) in READABLE {
        let can_select = if connected {
            has_privilege(pool, relation, "SELECT").await
        } else {
            false
        };
        if !can_select {
            all_readable = false;
        }
        readable.push(json!({
            "id": id,
            "relation": relation,
            "purpose": purpose,
            "select": can_select,
        }));
    }
    let mut recommended = Vec::with_capacity(RECOMMENDED_GRANTS.len());
    for (relation, feature, purpose) in RECOMMENDED_GRANTS {
        let can_select = if connected {
            has_privilege(pool, relation, "SELECT").await
        } else {
            false
        };
        recommended.push(json!({
            "relation": relation,
            "feature": feature,
            "purpose": purpose,
            "granted": can_select,
        }));
    }
    let mut write_privilege = false;
    if connected {
        for relation in [
            "game.accounts",
            "game.account_progress",
            "game.bag_items",
            "game.wallets",
            "game.characters",
            "game.account_roster",
            "game.unique_items",
            "game.quest_states",
            "game.account_snapshots",
        ] {
            for privilege in ["INSERT", "UPDATE", "DELETE"] {
                if has_privilege(pool, relation, privilege).await {
                    write_privilege = true;
                }
            }
        }
    }
    let (role, database, accounts_visible): (String, String, Option<i64>) = if connected {
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT current_user::text, current_database()::text",
        )
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
        let (role, database) = row.unwrap_or_default();
        let count: Option<i64> =
            sqlx::query_scalar("SELECT count(*) FROM game.v_account_summary")
                .fetch_one(pool)
                .await
                .ok();
        (role, database, count)
    } else {
        (String::new(), String::new(), None)
    };
    let role_ok = role == "tinsley_blueprint";
    let ok = connected && schema_ok && role_ok && all_readable && !write_privilege;
    let status = if ok {
        "ok"
    } else if connected {
        "degraded"
    } else {
        "unavailable"
    };
    let checks = vec![
        json!({"id":"connectivity","ok":connected,"label":"PostgreSQL connection","note": if connected { "connected through tinsley-store pool" } else { "health probe failed; database unreachable" }}),
        json!({"id":"schema_version","ok":schema_ok,"label":"Schema version","note": if schema_ok { format!("database schema {schema_version} matches binary expectation") } else { format!("database schema {schema_version} differs from expected {expected}") }}),
        json!({"id":"role","ok":role_ok,"label":"Least-privilege role","note": if role_ok { "connected as tinsley_blueprint".to_string() } else if role.is_empty() { "role unavailable".to_string() } else { format!("expected tinsley_blueprint role, got {role}") }}),
        json!({"id":"read_models","ok":all_readable,"label":"Read views and admin tables","note": if all_readable { "all required Blueprint read relations are selectable" } else { "one or more Blueprint read relations are not selectable" }}),
        json!({"id":"game_write_privileges","ok":!write_privilege,"label":"No game-table write privilege","note": if write_privilege { "Blueprint role unexpectedly holds INSERT/UPDATE/DELETE on a game table" } else { "Blueprint holds no write privilege on game tables" }}),
    ];
    Ok(Json(json!({
        "mode": "database",
        "database_mode": true,
        "status": status,
        "ok": ok,
        "connected": connected,
        "schema_version": schema_version,
        "expected_schema_version": expected,
        "schema_ok": schema_ok,
        "server_version": server_version,
        "role": role,
        "database": database,
        "accounts_visible": accounts_visible,
        "latency_ms": latency_ms,
        "pool": {
            "size": pool.size() as i64,
            "idle": pool.num_idle() as i64,
            "max_connections": 8,
        },
        "account_api_configured": rt.account_api_configured(),
        "game_write_privilege": write_privilege,
        "readable": readable,
        "recommended_grants": recommended,
        "checks": checks,
        "generated_at_ms": now_ms(),
        "note": "Database mode is isolated development only. Missing recommended grants are documented gaps; Blueprint never requests elevated privileges at runtime.",
    })))
}

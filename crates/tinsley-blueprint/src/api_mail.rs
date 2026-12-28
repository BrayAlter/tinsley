//! Sparrow Post (admin mail) endpoints. The admin mail file is shared with the
//! game server at <data_dir>/blueprint/mail.json.

use crate::auth::AuthUser;
use crate::catalog::load_catalog;
use crate::data;
use crate::entities::{load_entities, owned_roster, validate_reward_item, SelectionExpectation};
use crate::error::{ApiError, ApiResult};
use crate::store::Store;
use crate::util::{now_ms, random_hex, read_json_checked};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};
use sqlx::Row;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Admin-facing mail delivery/claim semantics. Kept concise and included in
/// Sparrow Post read/send responses so claim-once behavior is unambiguous.
fn mail_claim_semantics(db_mode: bool) -> Value {
    let boundary = if db_mode {
        "Blueprint writes admin.mail_batches/mail_messages/mail_recipients rows only. Mailbox claim/read/delete state (game.account_mail) and all attachment grants to inventory, wallet or characters are server-owned during the game session commit."
    } else {
        "Blueprint writes mail.json/mail_deliveries.json. The game server owns per-account MailState claim flags, attachment grants to inventory/wallet/characters, and Welcome ledger claim timestamps."
    };
    json!({
        "delivery_snapshot": "Recipients are snapshotted at dispatch time. Accounts created after the send are excluded, and an existing delivery's recipient list never expands.",
        "delivery_projection": "The server stamps delivery time once when the mail is pushed to a live session or listed in the mailbox.",
        "claim_once": "Claiming a mail grants its attachments exactly once. Repeat claims are idempotent no-ops: no additional items, wallet or characters are granted and no new claim timestamp is written.",
        "read_delete": "Reading or deleting mail only changes mailbox flags. Deleted mail is not claimable, and neither read nor delete ever grants attachments.",
        "blueprint_boundary": boundary,
        "welcome_mail": "Automatic Welcome Mail is a separate immutable registration-time entitlement; see /api/mail/welcome delivery_semantics.",
    })
}

/// Admin mail schema version written by this Blueprint build. Schema 2 rows
/// carry a durable recipient snapshot for All Accounts broadcasts.
pub const MAIL_SCHEMA_V2: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecipientSnapshot {
    /// Sorted, deduplicated account names that existed at dispatch time.
    pub accounts: Vec<String>,
    /// Resolution timestamp for this snapshot (dispatch time, or original
    /// created_at_ms when reconstructed by migration).
    pub resolved_at_ms: i64,
    /// "all_accounts_dispatch" | "migration_delivery_history"
    /// | "migration_mail_state_fallback"
    pub source: String,
    /// True when migration could not find an authoritative delivery record
    /// and only recovered accounts proven by their own MailState.
    #[serde(default)]
    pub needs_review: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MailAttachment {
    #[serde(deserialize_with = "crate::util::de_id")]
    pub item_id: String,
    pub count: u64,
    /// Optional canonical selector metadata. Validated independently on the
    /// backend; a mismatch between selected entity/rarity/level and the exact
    /// variant item id is rejected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rarity: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipment_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminMail {
    pub mail_id: u64,
    pub account: String,
    pub subject: String,
    pub body: String,
    pub sender: String,
    pub attachments: Vec<MailAttachment>,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub created_by: String,
    pub batch_id: String,
    /// Present for All Accounts rows. Absent/null for targeted rows.
    #[serde(default)]
    pub recipient_snapshot: Option<RecipientSnapshot>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminMailFile {
    /// Reading accepts legacy schema 1 and schema 2. New files use
    /// MAIL_SCHEMA_V2 via Default.
    #[serde(default = "schema_legacy_one")]
    pub schema: u32,
    #[serde(default = "next_id_default")]
    pub next_id: u64,
    #[serde(default)]
    pub mails: Vec<AdminMail>,
}

fn schema_legacy_one() -> u32 {
    1
}
fn next_id_default() -> u64 {
    1000
}

impl Default for AdminMailFile {
    fn default() -> Self {
        Self {
            schema: MAIL_SCHEMA_V2,
            next_id: 1000,
            mails: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct MigrationReport {
    pub migrated: bool,
    pub schema_before: u32,
    pub schema_after: u32,
    pub migrated_rows: usize,
    pub delivery_history_rows: usize,
    pub state_fallback_rows: usize,
    pub needs_review_rows: usize,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliveryAttachment {
    pub item_id: String,
    pub count: u64,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub batch_id: String,
    pub created_at_ms: i64,
    pub created_by: String,
    pub subject: String,
    pub body: String,
    pub recipients: Vec<String>,
    pub recipient_count: usize,
    pub attachments: Vec<DeliveryAttachment>,
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub mail_ids: Vec<u64>,
    #[serde(default)]
    pub broadcast: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct DeliveryFile {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub deliveries: Vec<Delivery>,
}

/// Read Blueprint's shared delivery history. Missing file => empty bootstrap
/// file; corrupt JSON or an unsupported schema is an error so callers never
/// reset existing history to empty.
fn load_delivery_file_checked(path: &Path) -> Result<DeliveryFile, String> {
    match read_json_checked::<DeliveryFile>(path)? {
        None => Ok(DeliveryFile::default()),
        Some(f) => {
            if f.schema != 0 && f.schema != 1 {
                return Err(format!(
                    "mail_deliveries.json has unsupported schema {}",
                    f.schema
                ));
            }
            Ok(f)
        }
    }
}

/// Capture the All Accounts audience from filesystem discovery at
/// `resolved_at_ms`. Offline accounts with save files are included; accounts
/// with no save files yet are excluded. The returned list is the linearization
/// point for broadcast eligibility.
pub fn snapshot_from_data_dir(data_dir: &Path, resolved_at_ms: i64) -> RecipientSnapshot {
    let mut accounts: Vec<String> = data::discover_accounts(data_dir)
        .into_iter()
        .map(|a| a.account)
        .filter(|a| crate::util::is_safe_account(a))
        .collect();
    accounts.sort();
    accounts.dedup();
    RecipientSnapshot {
        accounts,
        resolved_at_ms,
        source: "all_accounts_dispatch".to_string(),
        needs_review: false,
    }
}

pub fn capture_recipient_snapshot(st: &AppState, resolved_at_ms: i64) -> RecipientSnapshot {
    snapshot_from_data_dir(&st.cfg.data_dir, resolved_at_ms)
}

/// Snapshot-aware admin mail visibility for Blueprint read paths. Mirrors the
/// game server rule: snapshot membership when a snapshot exists; exact
/// account otherwise; legacy wildcard rows never match arbitrary accounts.
pub fn admin_mail_visible_to(m: &AdminMail, account: &str) -> bool {
    if !crate::util::is_safe_account(account) {
        return false;
    }
    if let Some(snap) = &m.recipient_snapshot {
        return snap.accounts.iter().any(|a| a == account);
    }
    if m.account == "*" {
        return false;
    }
    m.account == account
}

fn read_mail_file_raw(path: &Path) -> Result<Option<AdminMailFile>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read(path).map_err(|e| format!("mail.json unreadable: {e}"))?;
    let file: AdminMailFile = serde_json::from_slice(&raw)
        .map_err(|e| format!("mail.json invalid JSON or mail shape: {e}"))?;
    if file.schema != 1 && file.schema != MAIL_SCHEMA_V2 {
        return Err(format!("mail.json has unsupported schema {}", file.schema));
    }
    Ok(Some(file))
}

/// Read mail.json for a write path. Missing file yields an empty schema 2
/// file. Corrupt files and unknown schema versions are rejected so callers do
/// not overwrite unreadable state.
pub(crate) fn load_mail_file_for_write(path: &Path) -> Result<AdminMailFile, String> {
    match read_mail_file_raw(path)? {
        Some(f) => Ok(f),
        None => Ok(AdminMailFile::default()),
    }
}

/// Idempotent schema 1 to schema 2 migration. Callers that already hold the
/// store lock must call this variant.
pub(crate) fn migrate_mail_file_locked(store: &Store, actor: &str, role: &str) -> MigrationReport {
    let mail_path = store.cfg.mail_file();
    let mut report = MigrationReport::default();
    let mut file = match read_mail_file_raw(&mail_path) {
        Ok(Some(f)) => f,
        Ok(None) => {
            report.schema_before = MAIL_SCHEMA_V2;
            report.schema_after = MAIL_SCHEMA_V2;
            return report;
        }
        Err(e) => {
            report.warnings.push(format!("mail.json migration skipped: {e}"));
            report.error = Some(e);
            return report;
        }
    };
    report.schema_before = file.schema;
    report.schema_after = file.schema;
    if file.schema == MAIL_SCHEMA_V2 {
        for m in &file.mails {
            if m.account == "*" && m.recipient_snapshot.is_none() {
                report.warnings.push(format!(
                    "mail {}: schema 2 wildcard row has no recipient_snapshot and will be ignored by the server",
                    m.mail_id
                ));
            }
        }
        return report;
    }

    let deliv_path = store.cfg.shared_path("mail_deliveries.json");
    let deliv_file = match load_delivery_file_checked(&deliv_path) {
        Ok(f) => f,
        Err(e) => {
            report.warnings.push(format!("mail.json migration skipped: {e}"));
            report.error = Some(format!("mail_deliveries.json unreadable: {e}"));
            return report;
        }
    };

    for row in file.mails.iter_mut() {
        if row.account != "*" {
            row.recipient_snapshot = None;
            continue;
        }
        if row.recipient_snapshot.is_some() {
            continue;
        }
        let id = row.mail_id;
        // Priority 1: broadcast delivery with the same batch id and mail id.
        let mut matched: Vec<&Delivery> = deliv_file
            .deliveries
            .iter()
            .filter(|d| {
                d.broadcast
                    && !row.batch_id.is_empty()
                    && d.batch_id == row.batch_id
                    && d.mail_ids.contains(&id)
            })
            .collect();
        // Priority 2: any broadcast delivery carrying this mail id.
        if matched.is_empty() {
            matched = deliv_file
                .deliveries
                .iter()
                .filter(|d| d.broadcast && d.mail_ids.contains(&id))
                .collect();
        }
        let snapshot = if !matched.is_empty() {
            let mut safe = BTreeSet::new();
            let mut unsafe_names = Vec::new();
            for d in &matched {
                for r in &d.recipients {
                    if crate::util::is_safe_account(r) {
                        safe.insert(r.clone());
                    } else {
                        unsafe_names.push(r.clone());
                    }
                }
            }
            if !unsafe_names.is_empty() {
                unsafe_names.sort();
                unsafe_names.dedup();
                report.warnings.push(format!(
                    "mail {}: filtered unsafe recipient name(s) from delivery history: {}",
                    id,
                    unsafe_names
                        .iter()
                        .map(|n| format!("{n:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            let accounts: Vec<String> = safe.into_iter().collect();
            if accounts.is_empty() {
                report.warnings.push(format!(
                    "mail {}: delivery history matched but produced no safe recipients",
                    id
                ));
            }
            let needs_review = !unsafe_names.is_empty() || accounts.is_empty();
            report.delivery_history_rows += 1;
            if needs_review {
                report.needs_review_rows += 1;
            }
            RecipientSnapshot {
                accounts,
                resolved_at_ms: row.created_at_ms,
                source: "migration_delivery_history".to_string(),
                needs_review,
            }
        } else {
            let mut proven = BTreeSet::new();
            if let Ok(rd) = fs::read_dir(&store.cfg.data_dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let acct_opt = if let Some(rest) = name.strip_prefix("mail_") {
                        rest.strip_suffix(".json").map(|s| s.to_string())
                    } else if let Some(rest) = name.strip_prefix("progress_") {
                        rest.strip_suffix("_mails.json").map(|s| s.to_string())
                    } else {
                        None
                    };
                    let Some(acct) = acct_opt else { continue };
                    if !crate::util::is_safe_account(&acct) || proven.contains(&acct) {
                        continue;
                    }
                    let state = data::load_mail_state(&store.cfg.data_dir, &acct);
                    if state.claimed.contains(&id)
                        || state.deleted.contains(&id)
                        || state.delivered.contains(&id)
                    {
                        proven.insert(acct);
                    }
                }
            }
            let accounts: Vec<String> = proven.into_iter().collect();
            report.warnings.push(format!(
                "mail {}: no matching broadcast delivery history; reconstructed snapshot from {} account(s) with local MailState proof; needs review",
                id,
                accounts.len()
            ));
            report.state_fallback_rows += 1;
            report.needs_review_rows += 1;
            RecipientSnapshot {
                accounts,
                resolved_at_ms: row.created_at_ms,
                source: "migration_mail_state_fallback".to_string(),
                needs_review: true,
            }
        };
        row.recipient_snapshot = Some(snapshot);
        report.migrated_rows += 1;
    }

    file.schema = MAIL_SCHEMA_V2;
    report.schema_after = MAIL_SCHEMA_V2;
    match store.write_json(&mail_path, &file) {
        Ok(()) => {
            report.migrated = true;
            let detail = format!(
                "schema {} -> {}: migrated_rows={} delivery_history_rows={} state_fallback_rows={} needs_review_rows={} warnings={}",
                report.schema_before,
                report.schema_after,
                report.migrated_rows,
                report.delivery_history_rows,
                report.state_fallback_rows,
                report.needs_review_rows,
                report.warnings.len()
            );
            store.append_audit(
                actor,
                role,
                "mail.migrate_schema",
                "mail.json",
                "ok",
                &detail,
            );
        }
        Err(e) => {
            report.error = Some(format!("could not persist migrated mail.json: {e}"));
            report.warnings.push(report.error.clone().unwrap_or_default());
        }
    }
    report
}

/// Run schema migration against an AppState, acquiring the store lock.
pub fn migrate_mail_file_if_needed(st: &AppState) -> MigrationReport {
    let _g = st.store.lock();
    migrate_mail_file_locked(&st.store, "system", "system")
}

/// Run schema migration against a Store, acquiring the store lock. Used by
/// AppState::new before AppState exists.
pub fn migrate_mail_file_with_store(store: &Store) -> MigrationReport {
    let _g = store.lock();
    migrate_mail_file_locked(store, "system", "system")
}

/// Best-effort live mail notification to the game server HTTP listener.
/// Reads the internal token file, posts `{"accounts":[...]}` to loopback with
/// short timeouts, and never fails mail persistence when the server is
/// offline or rejects the request.
pub fn notify_game_server_mail(st: &AppState, accounts: &[String]) -> bool {
    let mut list: Vec<String> = accounts
        .iter()
        .filter(|a| crate::util::is_safe_account(a))
        .cloned()
        .collect();
    list.sort();
    list.dedup();
    if list.is_empty() {
        return false;
    }
    let token_path = st.cfg.shared_path(".internal_notify_token");
    let token = match fs::read_to_string(&token_path) {
        Ok(s) => s.trim().to_string(),
        Err(e) => {
            tracing::warn!(
                path = %token_path.display(),
                error = %e,
                "mail notify token file unavailable; skipping live mail notify"
            );
            return false;
        }
    };
    if token.is_empty() || token.contains('\r') || token.contains('\n') {
        tracing::warn!(
            path = %token_path.display(),
            "mail notify token file empty or invalid; skipping live mail notify"
        );
        return false;
    }
    let port = st.cfg.game_http_port;
    if port == 0 {
        return false;
    }
    let body = match serde_json::to_string(&json!({"accounts": list})) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "mail notify payload serialization failed");
            return false;
        }
    };
    let addr: SocketAddr = match format!("127.0.0.1:{port}").parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                port,
                error = %e,
                "game server mail notify listener unavailable; continuing without live notify"
            );
            return false;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let req = format!(
        "POST /internal/mail/notify HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nX-Tinsley-Internal-Token: {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    if let Err(e) = stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.flush())
    {
        tracing::warn!(port, error = %e, "live mail notify request write failed");
        return false;
    }
    let mut resp = [0u8; 512];
    let n = match stream.read(&mut resp) {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(port, error = %e, "live mail notify response read failed");
            return false;
        }
    };
    let text = String::from_utf8_lossy(&resp[..n]);
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    if (200..300).contains(&status) {
        true
    } else {
        tracing::warn!(port, status, "live mail notify rejected by game server");
        false
    }
}

pub async fn options(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    if let Some(rt) = &st.db {
        let rows = crate::db::list_accounts_for_mail(rt.pool()).await?;
        let mut list: Vec<String> = vec!["all".to_string()];
        for row in rows {
            if let Some(name) = row.get("account").and_then(|v| v.as_str()) {
                if !name.is_empty() {
                    list.push(name.to_string());
                }
            }
        }
        return Ok(Json(json!({
            "accounts": list,
            "database_mode": true,
            "source": "game.v_account_summary",
        })));
    }
    let accounts = data::discover_accounts(&st.cfg.data_dir);
    let mut list: Vec<String> = vec!["all".to_string()];
    list.extend(accounts.into_iter().map(|a| a.account));
    Ok(Json(json!({"accounts": list})))
}

#[derive(Deserialize)]
pub struct PreviewReq {
    pub recipients: Value,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<MailAttachment>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
}

struct ResolvedRecipients {
    broadcast: bool,
    accounts: Vec<String>,
    snapshot: RecipientSnapshot,
    errors: Vec<String>,
}

fn resolve_recipients(st: &AppState, v: &Value) -> Result<ResolvedRecipients, ApiError> {
    let snapshot = capture_recipient_snapshot(st, now_ms());
    let all_accounts: Vec<String> = snapshot.accounts.clone();
    let mut errors = Vec::new();
    match v {
        Value::String(s) => {
            if s == "all" {
                return Ok(ResolvedRecipients {
                    broadcast: true,
                    accounts: all_accounts,
                    snapshot,
                    errors,
                });
            }
            if !crate::util::is_safe_account(s) {
                return Err(ApiError::bad_request("invalid recipient account name"));
            }
            if !all_accounts.iter().any(|a| a == s) {
                errors.push(format!("recipient '{s}' has no save files in data dir"));
            }
            Ok(ResolvedRecipients {
                broadcast: false,
                accounts: vec![s.clone()],
                snapshot,
                errors,
            })
        }
        Value::Array(arr) => {
            let mut set = BTreeSet::new();
            let mut broadcast = false;
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(ApiError::bad_request("recipients must be strings"));
                };
                if s == "all" {
                    broadcast = true;
                    continue;
                }
                if !crate::util::is_safe_account(s) {
                    return Err(ApiError::bad_request(format!("invalid account name '{s}'")));
                }
                if !all_accounts.iter().any(|a| a == s) {
                    errors.push(format!("recipient '{s}' has no save files in data dir"));
                }
                set.insert(s.to_string());
            }
            let accounts = if broadcast {
                all_accounts
            } else {
                set.into_iter().collect()
            };
            Ok(ResolvedRecipients {
                broadcast,
                accounts,
                snapshot,
                errors,
            })
        }
        _ => Err(ApiError::bad_request(
            "recipients must be \"all\" or an array of account names",
        )),
    }
}

struct PreviewOutcome {
    resolved: ResolvedRecipients,
    attachments_resolved: Vec<Value>,
    attachment_warnings: Vec<String>,
    resolved_names: Vec<String>,
    errors: Vec<String>,
    subject: String,
    body: String,
    expires_at_ms: Option<i64>,
}

fn legacy_reward_resolution(
    st: &AppState,
    a: &MailAttachment,
) -> Option<crate::entities::RewardCheck> {
    let catalog = load_catalog(&st.cfg);
    let item = catalog.by_id.get(&a.item_id).map(|i| &catalog.items[*i])?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if a.item_id.parse::<u64>().is_err() {
        errors.push(format!("attachment item_id '{}' is not numeric", a.item_id));
    }
    if a.count == 0 || a.count > 9999 {
        errors.push(format!("attachment {} count must be 1..=9999", a.item_id));
    }
    let grantable = match item.show_type {
        Some(30) => false,
        _ => matches!(
            item.use_type,
            None | Some(0) | Some(6) | Some(7) | Some(9) | Some(13)
        ),
    };
    if !grantable {
        errors.push(format!(
            "attachment item {} uses unsupported reward path show_type={:?} use_type={:?}",
            a.item_id, item.show_type, item.use_type
        ));
    }
    if let Some(limit) = item.hold_limit {
        if limit > 0 && a.count > limit {
            errors.push(format!(
                "attachment {} count {} exceeds authored hold limit {}",
                a.item_id, a.count, limit
            ));
        }
    }
    let reward_class = match item.use_type {
        Some(6) => "character_acquisition",
        Some(13) => "equipment",
        Some(9) => "currency",
        Some(7) => "motive",
        Some(0) | None => "normal_inventory",
        _ => "special_use_preview_only",
    }
    .to_string();
    warnings.push("Validated through legacy catalog fallback (no canonical entity record staged for this fixture id)".into());
    Some(crate::entities::RewardCheck {
        item_id: a.item_id.clone(),
        entity_id: None,
        entity_name: None,
        variant_name: Some(item.name.clone()),
        display_name: item.name.clone(),
        icon_url: item.icon_url.clone(),
        category: Some(item.category.clone()),
        rarity: item.rarity,
        equipment_level: None,
        slot_label: None,
        reward_class,
        count: a.count,
        grantable,
        character_id: None,
        warnings,
        errors,
    })
}

fn build_preview(st: &AppState, req: &PreviewReq) -> ApiResult<PreviewOutcome> {
    let resolved = resolve_recipients(st, &req.recipients)?;
    let protected = crate::api_rewards::protected_item_ids(&st.store).map_err(|e| {
        ApiError::internal(format!("reward_policy.json could not be read: {e}"))
    })?;
    build_preview_with(st, req, resolved, protected, false, None)
}

/// Resolve recipients from `game.v_account_summary` for database mode. The
/// canonical display name from the database is used for recipient labels.
async fn db_resolve_recipients(
    st: &AppState,
    v: &Value,
) -> Result<ResolvedRecipients, ApiError> {
    let rt = st.db.as_ref().ok_or_else(|| ApiError::unavailable("database mode required"))?;
    let rows = crate::db::list_accounts_for_mail(rt.pool()).await?;
    let mut by_display: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let mut by_id: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let mut all_pairs: Vec<(String, String)> = Vec::new();
    for row in rows {
        let id = row.get("account_id").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let display = row.get("account").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if id.is_empty() || display.is_empty() {
            continue;
        }
        by_display.insert(display.to_ascii_lowercase(), (id.clone(), display.clone()));
        by_id.insert(id.clone(), (id.clone(), display.clone()));
        all_pairs.push((id, display));
    }
    let all_accounts: Vec<String> = all_pairs.iter().map(|(_, d)| d.clone()).collect();
    let resolved_at = now_ms();
    let snapshot = RecipientSnapshot {
        accounts: all_accounts.clone(),
        resolved_at_ms: resolved_at,
        source: "database_accounts_dispatch".to_string(),
        needs_review: false,
    };
    let lookup = |raw: &str| -> Option<String> {
        if let Some((_, d)) = by_display.get(&raw.to_ascii_lowercase()) {
            return Some(d.clone());
        }
        by_id.get(raw).map(|(_, d)| d.clone())
    };
    let mut errors = Vec::new();
    match v {
        Value::String(s) => {
            if s == "all" {
                return Ok(ResolvedRecipients {
                    broadcast: true,
                    accounts: all_accounts,
                    snapshot,
                    errors,
                });
            }
            if !crate::util::is_safe_account(s) {
                return Err(ApiError::bad_request("invalid recipient account name"));
            }
            let canonical = match lookup(s) {
                Some(d) => d,
                None => {
                    errors.push(format!(
                        "recipient '{s}' was not found in the database accounts"
                    ));
                    s.clone()
                }
            };
            Ok(ResolvedRecipients {
                broadcast: false,
                accounts: vec![canonical],
                snapshot,
                errors,
            })
        }
        Value::Array(arr) => {
            let mut set = BTreeSet::new();
            let mut broadcast = false;
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(ApiError::bad_request("recipients must be strings"));
                };
                if s == "all" {
                    broadcast = true;
                    continue;
                }
                if !crate::util::is_safe_account(s) {
                    return Err(ApiError::bad_request(format!("invalid account name '{s}'")));
                }
                match lookup(s) {
                    Some(d) => {
                        set.insert(d);
                    }
                    None => {
                        errors.push(format!(
                            "recipient '{s}' was not found in the database accounts"
                        ));
                        set.insert(s.to_string());
                    }
                }
            }
            let accounts = if broadcast {
                all_accounts
            } else {
                set.into_iter().collect()
            };
            Ok(ResolvedRecipients {
                broadcast,
                accounts,
                snapshot,
                errors,
            })
        }
        _ => Err(ApiError::bad_request(
            "recipients must be \"all\" or an array of account names",
        )),
    }
}

async fn db_build_preview(st: &AppState, req: &PreviewReq) -> ApiResult<PreviewOutcome> {
    let resolved = db_resolve_recipients(st, &req.recipients).await?;
    let protected = crate::api_rewards::protected_item_ids_for_state(st).await?;
    let owned = if let Some(rt) = &st.db {
        Some(crate::db::roster_characters(rt.pool(), &resolved.accounts).await?)
    } else {
        None
    };
    build_preview_with(st, req, resolved, protected, true, owned.as_ref())
}

fn build_preview_with(
    st: &AppState,
    req: &PreviewReq,
    resolved: ResolvedRecipients,
    protected: std::collections::HashSet<String>,
    db_mode: bool,
    db_owned_chars: Option<&std::collections::HashMap<String, std::collections::HashSet<u64>>>,
) -> ApiResult<PreviewOutcome> {
    let mut resolved = resolved;
    let mut errors = std::mem::take(&mut resolved.errors);
    let mut warnings: Vec<String> = Vec::new();
    let subject = req.subject.trim().to_string();
    if subject.is_empty() {
        errors.push("subject is required".into());
    } else if subject.chars().count() > 200 {
        errors.push("subject must be at most 200 characters".into());
    }
    if req.body.chars().count() > 5000 {
        errors.push("body must be at most 5000 characters".into());
    }
    if resolved.accounts.is_empty() {
        errors.push("no recipients selected".into());
    }
    if let Some(exp) = req.expires_at_ms {
        if exp <= now_ms() {
            errors.push("expires_at_ms must be in the future".into());
        }
    }
    let entities = load_entities(&st.cfg);
    let mut attachments_resolved = Vec::new();
    let mut resolved_names = Vec::new();
    for a in &req.attachments {
        let check = if entities.raw(&a.item_id).is_some() {
            let exp = SelectionExpectation {
                entity_id: a.entity_id.as_deref(),
                rarity: a.rarity,
                equipment_level: a.equipment_level,
            };
            let mut check = validate_reward_item(&entities, &a.item_id, a.count, &exp, &protected);
            if let Some(vl) = a.variant_label.as_deref() {
                let actual = check.display_name.as_str();
                if !vl.trim().is_empty() && !actual.eq_ignore_ascii_case(vl.trim()) {
                    check.warnings.push(format!(
                        "Variant label '{}' normalized to exact authored variant '{}'",
                        vl, actual
                    ));
                }
            }
            check
        } else {
            match legacy_reward_resolution(st, a) {
                Some(check) => check,
                None => {
                    errors.push(format!(
                        "attachment item {} does not exist in progression.json or canonical entities",
                        a.item_id
                    ));
                    continue;
                }
            }
        };
        errors.extend(check.errors.iter().cloned());
        warnings.extend(check.warnings.iter().cloned());
        // Duplicate-owned-character handling across the selected recipients.
        if db_mode {
            // Ownership comes from the read-only game.v_player_roster view
            // granted by migration 0006. Fail closed if an acquisition has no
            // canonical character id or the roster map is unavailable.
            if let Some(cid) = check.character_id.as_deref() {
                let cid_num = cid.parse::<u64>().unwrap_or(0);
                let mut owners = Vec::new();
                if cid_num != 0 && !resolved.accounts.is_empty() {
                    for acct in &resolved.accounts {
                        let key_l = acct.to_ascii_lowercase();
                        let owns = db_owned_chars
                            .and_then(|m| m.get(&key_l).or_else(|| m.get(acct)))
                            .map(|s| s.contains(&cid_num))
                            .unwrap_or(false);
                        if owns {
                            owners.push(acct.clone());
                        }
                    }
                }
                if !owners.is_empty() && !resolved.accounts.is_empty() {
                    if owners.len() == resolved.accounts.len() {
                        errors.push(format!(
                            "recipient(s) already own character {cid} ({}); duplicate character dispatch is refused",
                            check.display_name
                        ));
                    } else {
                        warnings.push(format!(
                            "{} of {} recipient(s) already own character {} ({}); claim is idempotent and will not add duplicate roster entries",
                            owners.len(),
                            resolved.accounts.len(),
                            cid,
                            check.display_name
                        ));
                    }
                }
            } else if check.reward_class == "character_acquisition" && !resolved.accounts.is_empty() {
                errors.push(format!(
                    "attachment item {} is a character acquisition without a canonical character id; character ownership cannot be verified and is refused",
                    a.item_id
                ));
            }
        } else if let Some(cid) = check.character_id.as_deref() {
            let cid_num = cid.parse::<u32>().unwrap_or(0);
            let mut owners = Vec::new();
            if cid_num != 0 {
                for acct in &resolved.accounts {
                    if owned_roster(&st.cfg.data_dir, acct).contains(&cid_num) {
                        owners.push(acct.clone());
                    }
                }
            }
            if !owners.is_empty() && !resolved.accounts.is_empty() {
                if owners.len() == resolved.accounts.len() {
                    errors.push(format!(
                        "recipient(s) already own character {cid} ({}); duplicate character dispatch is refused",
                        check.display_name
                    ));
                } else {
                    warnings.push(format!(
                        "{} of {} recipient(s) already own character {} ({}); claim is idempotent and will not add duplicate roster entries",
                        owners.len(),
                        resolved.accounts.len(),
                        cid,
                        check.display_name
                    ));
                }
            }
        }
        resolved_names.push(check.display_name.clone());
        attachments_resolved.push(json!({
            "item_id": check.item_id,
            "name": check.display_name,
            "entity_id": check.entity_id,
            "entity_name": check.entity_name,
            "variant_name": check.variant_name,
            "category": check.category.clone().unwrap_or_else(|| "other".into()),
            "count": check.count,
            "rarity": check.rarity,
            "equipment_level": check.equipment_level,
            "slot_label": check.slot_label,
            "reward_class": check.reward_class,
            "grantable": check.grantable,
            "icon_url": check.icon_url,
            "character_id": check.character_id,
            "special_acquisition": check.reward_class == "character_acquisition",
            "warnings": check.warnings,
            "errors": check.errors,
        }));
    }
    Ok(PreviewOutcome {
        resolved,
        attachments_resolved,
        attachment_warnings: warnings,
        resolved_names,
        errors,
        subject,
        body: req.body.clone(),
        expires_at_ms: req.expires_at_ms,
    })
}

pub async fn preview(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<PreviewReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    let db_mode = st.db.is_some();
    let out = if db_mode {
        db_build_preview(&st, &req).await?
    } else {
        build_preview(&st, &req)?
    };
    let mut body = json!({
        "recipient_count": out.resolved.accounts.len(),
        "recipients": out.resolved.accounts,
        "attachments_resolved": out.attachments_resolved,
        "warnings": out.attachment_warnings,
        "errors": out.errors,
        "recipient_snapshot_at_ms": out.resolved.snapshot.resolved_at_ms,
        "excludes_future_accounts": true,
    });
    if db_mode {
        body["database_mode"] = json!(true);
        body["source"] = json!("game.v_account_summary+admin.mail_*");
    }
    Ok(Json(body))
}

#[derive(Deserialize)]
pub struct SendReq {
    pub recipients: Value,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<MailAttachment>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    pub confirm: String,
    #[serde(default)]
    pub reason: Option<String>,
}

pub async fn send(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<SendReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    if st.db.is_some() {
        return db_send(&st, &auth, &req).await;
    }
    if req.confirm != "SEND" {
        return Err(ApiError::bad_request("confirm must be \"SEND\""));
    }
    let preview_req = PreviewReq {
        recipients: req.recipients.clone(),
        subject: req.subject.clone(),
        body: req.body.clone(),
        attachments: req.attachments.clone(),
        expires_at_ms: req.expires_at_ms,
    };
    // Resolve recipients, validate, migrate, and write both files inside one
    // locked section so concurrent sends cannot interleave snapshots or ids.
    let _g = st.store.lock();
    let out = build_preview(&st, &preview_req)?;
    if !out.errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "mail validation failed: {}",
            out.errors.join("; ")
        )));
    }
    let migration = migrate_mail_file_locked(&st.store, &auth.username, &auth.role_str);
    if let Some(err) = &migration.error {
        return Err(ApiError::internal(format!(
            "mail.json migration failed before send: {err}"
        )));
    }
    let sent_at_ms = now_ms();
    let batch_id = format!("batch_{}_{}", sent_at_ms, random_hex(4));
    let mail_path = st.cfg.mail_file();
    let mut file = load_mail_file_for_write(&mail_path)
        .map_err(|e| ApiError::internal(format!("mail.json could not be read for send: {e}")))?;
    let deliv_path = st.cfg.shared_path("mail_deliveries.json");
    let mut deliv_file = load_delivery_file_checked(&deliv_path)
        .map_err(|e| ApiError::internal(format!("mail_deliveries.json could not be read for send: {e}")))?;
    file.schema = MAIL_SCHEMA_V2;
    let max_id = file.mails.iter().map(|m| m.mail_id).max().unwrap_or(999);
    let mut next_id = file.next_id.max(1000).max(max_id + 1);
    let sender = "Sparrow Post".to_string();
    let mut mail_ids = Vec::new();
    if out.resolved.broadcast {
        let id = next_id;
        next_id += 1;
        let mut snapshot = out.resolved.snapshot.clone();
        snapshot.accounts = out.resolved.accounts.clone();
        snapshot.resolved_at_ms = sent_at_ms;
        snapshot.source = "all_accounts_dispatch".to_string();
        snapshot.needs_review = false;
        file.mails.push(AdminMail {
            mail_id: id,
            account: "*".to_string(),
            subject: out.subject.clone(),
            body: out.body.clone(),
            sender: sender.clone(),
            attachments: req.attachments.clone(),
            created_at_ms: sent_at_ms,
            expires_at_ms: out.expires_at_ms,
            created_by: auth.username.clone(),
            batch_id: batch_id.clone(),
            recipient_snapshot: Some(snapshot),
        });
        mail_ids.push(id);
    } else {
        for acct in &out.resolved.accounts {
            let id = next_id;
            next_id += 1;
            file.mails.push(AdminMail {
                mail_id: id,
                account: acct.clone(),
                subject: out.subject.clone(),
                body: out.body.clone(),
                sender: sender.clone(),
                attachments: req.attachments.clone(),
                created_at_ms: sent_at_ms,
                expires_at_ms: out.expires_at_ms,
                created_by: auth.username.clone(),
                batch_id: batch_id.clone(),
                recipient_snapshot: None,
            });
            mail_ids.push(id);
        }
    }
    file.next_id = next_id;
    st.store.write_json(&mail_path, &file)?;

    deliv_file.schema = 1;
    let delivery = Delivery {
        batch_id: batch_id.clone(),
        created_at_ms: sent_at_ms,
        created_by: auth.username.clone(),
        subject: out.subject.clone(),
        body: out.body.clone(),
        recipients: out.resolved.accounts.clone(),
        recipient_count: out.resolved.accounts.len(),
        attachments: req
            .attachments
            .iter()
            .enumerate()
            .map(|(idx, a)| {
                let name = out
                    .resolved_names
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| catalog_name(&st, &a.item_id));
                DeliveryAttachment {
                    item_id: a.item_id.clone(),
                    count: a.count,
                    name,
                }
            })
            .collect(),
        expires_at_ms: out.expires_at_ms,
        mail_ids: mail_ids.clone(),
        broadcast: out.resolved.broadcast,
    };
    deliv_file.deliveries.push(delivery);
    st.store.write_json(&deliv_path, &deliv_file)?;
    drop(_g);
    let detail = format!(
        "batch {} sent_to {}{}{}",
        batch_id,
        out.resolved.accounts.len(),
        req.reason
            .as_deref()
            .map(|r| format!("; reason: {r}"))
            .unwrap_or_default(),
        if out.resolved.broadcast {
            "; broadcast account=*"
        } else {
            ""
        }
    );
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.send",
        &batch_id,
        "ok",
        &detail,
    );
    // Best-effort live notify after durable mail persistence. The blocking
    // loopback request runs off the async worker thread so a dead game HTTP
    // port cannot stall unrelated Blueprint requests.
    let notify_st = st.clone();
    let notify_accounts = out.resolved.accounts.clone();
    let _ = tokio::task::spawn_blocking(move || {
        notify_game_server_mail(&notify_st, &notify_accounts);
    })
    .await;
    Ok(Json(json!({
        "batch_id": batch_id,
        "sent_to": out.resolved.accounts.len(),
        "mail_ids": mail_ids,
        "sent_at_ms": sent_at_ms,
        "claim_semantics": mail_claim_semantics(false),
    })))
}

fn catalog_name(st: &AppState, item_id: &str) -> String {
    let catalog = load_catalog(&st.cfg);
    catalog
        .by_id
        .get(item_id)
        .map(|i| catalog.items[*i].name.clone())
        .unwrap_or_else(|| format!("Item {item_id}"))
}

// ---------------------------------------------------------------------------
// Database-mode Sparrow Post: admin.mail_batches/mail_messages/mail_recipients
// ---------------------------------------------------------------------------

async fn db_send(
    st: &Arc<AppState>,
    auth: &AuthUser,
    req: &SendReq,
) -> ApiResult<Json<Value>> {
    if req.confirm != "SEND" {
        return Err(ApiError::bad_request("confirm must be \"SEND\""));
    }
    let preview_req = PreviewReq {
        recipients: req.recipients.clone(),
        subject: req.subject.clone(),
        body: req.body.clone(),
        attachments: req.attachments.clone(),
        expires_at_ms: req.expires_at_ms,
    };
    let out = db_build_preview(st, &preview_req).await?;
    if !out.errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "mail validation failed: {}",
            out.errors.join("; ")
        )));
    }
    let rt = st.db.as_ref().expect("db mode");
    let rows = crate::db::list_accounts_for_mail(rt.pool()).await?;
    let mut by_display: std::collections::HashMap<String, (tinsley_store::AccountId, String)> =
        std::collections::HashMap::new();
    let mut by_id: std::collections::HashMap<String, (tinsley_store::AccountId, String)> =
        std::collections::HashMap::new();
    for row in rows {
        let id = row.get("account_id").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let display = row.get("account").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let Ok(aid) = id.parse::<tinsley_store::AccountId>() else {
            continue;
        };
        if display.is_empty() {
            continue;
        }
        by_display.insert(display.to_ascii_lowercase(), (aid, display.clone()));
        by_id.insert(id, (aid, display));
    }
    let mut recipients: Vec<(tinsley_store::AccountId, String)> = Vec::new();
    for acct in &out.resolved.accounts {
        let pair = by_display
            .get(&acct.to_ascii_lowercase())
            .or_else(|| by_id.get(acct))
            .cloned();
        match pair {
            Some((id, display)) => recipients.push((id, display)),
            None => {
                return Err(ApiError::bad_request(format!(
                    "recipient '{acct}' was not found in the database accounts"
                )))
            }
        }
    }
    if recipients.is_empty() {
        return Err(ApiError::bad_request("mail validation failed: no recipients selected"));
    }
    let sent_at_ms = now_ms();
    let batch_id = format!("batch_{}_{}", sent_at_ms, random_hex(4));
    let sender = "Sparrow Post".to_string();
    let attachments_json = serde_json::to_value(&req.attachments).map_err(ApiError::from)?;
    let expires_at = out.expires_at_ms.unwrap_or(i64::MAX);
    let batch_mode = if out.resolved.broadcast {
        "broadcast"
    } else {
        "targeted"
    };
    let note = req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let mut tx = rt
        .store
        .begin()
        .await
        .map_err(|_| ApiError::internal("mail send transaction failed"))?;
    sqlx::query(
        "INSERT INTO admin.mail_batches (batch_id, created_by, mode, note) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(&batch_id)
    .bind(&auth.username)
    .bind(batch_mode)
    .bind(&note)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("mail batch insert failed"))?;
    let mut mail_ids: Vec<i64> = Vec::new();
    if out.resolved.broadcast {
        let mail_id: i64 = sqlx::query_scalar(
            "INSERT INTO admin.mail_messages \
             (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING mail_id",
        )
        .bind(&batch_id)
        .bind(&sender)
        .bind(&out.subject)
        .bind(&out.body)
        .bind(&attachments_json)
        .bind(sent_at_ms)
        .bind(expires_at)
        .bind(&auth.username)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("mail message insert failed"))?;
        for (account_id, label) in &recipients {
            sqlx::query(
                "INSERT INTO admin.mail_recipients (mail_id, account_id, account_label, delivered_at) \
                 VALUES ($1, $2, $3, NULL)",
            )
            .bind(mail_id)
            .bind(account_id)
            .bind(label)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("mail recipient insert failed"))?;
        }
        mail_ids.push(mail_id);
    } else {
        for (account_id, label) in &recipients {
            let mail_id: i64 = sqlx::query_scalar(
                "INSERT INTO admin.mail_messages \
                 (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING mail_id",
            )
            .bind(&batch_id)
            .bind(&sender)
            .bind(&out.subject)
            .bind(&out.body)
            .bind(&attachments_json)
            .bind(sent_at_ms)
            .bind(expires_at)
            .bind(&auth.username)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("mail message insert failed"))?;
            sqlx::query(
                "INSERT INTO admin.mail_recipients (mail_id, account_id, account_label, delivered_at) \
                 VALUES ($1, $2, $3, NULL)",
            )
            .bind(mail_id)
            .bind(account_id)
            .bind(label)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("mail recipient insert failed"))?;
            mail_ids.push(mail_id);
        }
    }
    let mut audit_detail = json!({
        "batch_id": batch_id,
        "sent_to": recipients.len(),
        "broadcast": out.resolved.broadcast,
        "mail_ids": mail_ids,
        "mode": "database_admin_mail",
    });
    if let Some(r) = &note {
        audit_detail["reason"] = json!(r);
    }
    crate::db::admin_audit_in_tx(
        &mut tx,
        &auth.username,
        &auth.role_str,
        "mail.send",
        Some(&batch_id),
        audit_detail,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("mail send commit failed"))?;
    let detail = format!(
        "batch {} sent_to {} via admin.mail_* tables{}{}",
        batch_id,
        recipients.len(),
        note.as_deref()
            .map(|r| format!("; reason: {r}"))
            .unwrap_or_default(),
        if out.resolved.broadcast {
            "; broadcast"
        } else {
            ""
        }
    );
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.send",
        &batch_id,
        "ok",
        &detail,
    );
    // Best-effort live notify after durable admin.mail_* persistence. The game
    // server wakes each live session and commits delivered_at before sending
    // the 20612 add push; when no listener/token is available the server's 2s
    // admin-mail poll fallback still delivers without relog.
    let notify_st = st.clone();
    let notify_accounts: Vec<String> = recipients.iter().map(|(_, label)| label.clone()).collect();
    let live_notify = tokio::task::spawn_blocking(move || {
        notify_game_server_mail(&notify_st, &notify_accounts)
    })
    .await
    .unwrap_or(false);
    Ok(Json(json!({
        "batch_id": batch_id,
        "sent_to": recipients.len(),
        "mail_ids": mail_ids,
        "sent_at_ms": sent_at_ms,
        "database_mode": true,
        "via": "admin_mail_tables",
        "live_notify": live_notify,
        "note": "Mail rows were written transactionally to admin.mail_batches/mail_messages/mail_recipients; the server reads them on login/session and owns mailbox claim state.",
        "claim_semantics": mail_claim_semantics(true),
    })))
}

async fn db_list_mail(st: &Arc<AppState>) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let pool = rt.pool();
    let batch_rows = sqlx::query(
        "SELECT batch_id, created_by, created_at, mode, note FROM admin.mail_batches \
         ORDER BY created_at DESC, batch_id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("mail batch query failed"))?;
    let batch_ids: Vec<String> = batch_rows
        .iter()
        .filter_map(|r| r.try_get::<String, _>("batch_id").ok())
        .collect();
    if batch_ids.is_empty() {
        return Ok(Json(json!({
            "deliveries": [],
            "migration_warnings": [],
            "database_mode": true,
            "source": "admin.mail_batches/admin.mail_messages/admin.mail_recipients",
            "claim_semantics": mail_claim_semantics(true),
        })));
    }
    let msg_rows = sqlx::query(
        "SELECT mail_id, batch_id, sender, subject, body, attachments, created_at_ms, \
                expires_at, created_by \
         FROM admin.mail_messages WHERE batch_id = ANY($1::text[]) ORDER BY mail_id ASC",
    )
    .bind(&batch_ids)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("mail message query failed"))?;
    let recip_rows = sqlx::query(
        "SELECT r.mail_id, r.account_id::text AS account_id, r.account_label, r.delivered_at \
         FROM admin.mail_recipients r JOIN admin.mail_messages m ON m.mail_id = r.mail_id \
         WHERE m.batch_id = ANY($1::text[]) ORDER BY r.mail_id ASC, r.account_label ASC",
    )
    .bind(&batch_ids)
    .fetch_all(pool)
    .await
    .map_err(|_| ApiError::internal("mail recipient query failed"))?;
    let mail_ids: Vec<i64> = msg_rows
        .iter()
        .filter_map(|r| r.try_get::<i64, _>("mail_id").ok())
        .collect();
    let mut claim_rows = Vec::new();
    if !mail_ids.is_empty() {
        claim_rows = sqlx::query(
            "SELECT account_id::text AS account_id, mail_id, delivered_at, claimed_at, deleted_at \
             FROM game.v_mail_claims WHERE mail_id = ANY($1::bigint[])",
        )
        .bind(&mail_ids)
        .fetch_all(pool)
        .await
        .map_err(|_| ApiError::internal("mail claim query failed"))?;
    }
    let mut claim_map: std::collections::HashMap<(String, i64), (bool, bool, bool)> =
        std::collections::HashMap::new();
    for row in &claim_rows {
        let aid: String = row.try_get::<String, _>("account_id").unwrap_or_default();
        let mid: i64 = row.try_get::<i64, _>("mail_id").unwrap_or(0);
        let delivered: Option<DateTime<Utc>> = row.try_get("delivered_at").ok().flatten();
        let claimed: Option<DateTime<Utc>> = row.try_get("claimed_at").ok().flatten();
        let deleted: Option<DateTime<Utc>> = row.try_get("deleted_at").ok().flatten();
        claim_map.insert(
            (aid, mid),
            (delivered.is_some(), claimed.is_some(), deleted.is_some()),
        );
    }
    let mut account_labels: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for row in crate::db::list_accounts_for_mail(pool).await? {
        if let (Some(id), Some(name)) = (
            row.get("account_id").and_then(|v| v.as_str()),
            row.get("account").and_then(|v| v.as_str()),
        ) {
            account_labels.insert(id.to_string(), name.to_string());
        }
    }
    struct Msg {
        mail_id: i64,
        batch_id: String,
        sender: String,
        subject: String,
        body: String,
        attachments: Value,
        created_at_ms: i64,
        expires_at: i64,
        created_by: String,
    }
    struct Recip {
        mail_id: i64,
        account_id: Option<String>,
        account_label: Option<String>,
        delivered_at: Option<DateTime<Utc>>,
    }
    let mut msgs_by_batch: std::collections::HashMap<String, Vec<Msg>> =
        std::collections::HashMap::new();
    for row in &msg_rows {
        let m = Msg {
            mail_id: row.try_get("mail_id").unwrap_or(0),
            batch_id: row.try_get::<String, _>("batch_id").unwrap_or_default(),
            sender: row.try_get::<String, _>("sender").unwrap_or_default(),
            subject: row.try_get::<String, _>("subject").unwrap_or_default(),
            body: row.try_get::<String, _>("body").unwrap_or_default(),
            attachments: row.try_get::<Value, _>("attachments").unwrap_or_else(|_| json!([])),
            created_at_ms: row.try_get::<i64, _>("created_at_ms").unwrap_or(0),
            expires_at: row.try_get::<i64, _>("expires_at").unwrap_or(i64::MAX),
            created_by: row.try_get::<String, _>("created_by").unwrap_or_default(),
        };
        msgs_by_batch.entry(m.batch_id.clone()).or_default().push(m);
    }
    let mut recips_by_msg: std::collections::HashMap<i64, Vec<Recip>> =
        std::collections::HashMap::new();
    for row in &recip_rows {
        let r = Recip {
            mail_id: row.try_get("mail_id").unwrap_or(0),
            account_id: row.try_get::<Option<String>, _>("account_id").ok().flatten(),
            account_label: row.try_get::<Option<String>, _>("account_label").ok().flatten(),
            delivered_at: row.try_get::<Option<DateTime<Utc>>, _>("delivered_at").ok().flatten(),
        };
        recips_by_msg.entry(r.mail_id).or_default().push(r);
    }
    let mut out = Vec::new();
    for brow in &batch_rows {
        let batch_id: String = brow.try_get::<String, _>("batch_id").unwrap_or_default();
        let batch_mode: String = brow.try_get::<String, _>("mode").unwrap_or_default();
        let Some(msgs) = msgs_by_batch.get(&batch_id) else {
            continue;
        };
        if msgs.is_empty() {
            continue;
        }
        let first = &msgs[0];
        let mut recipients: Vec<String> = Vec::new();
        let mut claims: Vec<Value> = Vec::new();
        let mut mail_ids: Vec<i64> = Vec::new();
        let mut total_recipients = 0usize;
        for m in msgs {
            mail_ids.push(m.mail_id);
            let recips = recips_by_msg.get(&m.mail_id);
            for r in recips.into_iter().flatten() {
                total_recipients += 1;
                let label = r
                    .account_label
                    .clone()
                    .or_else(|| {
                        r.account_id
                            .as_ref()
                            .and_then(|id| account_labels.get(id).cloned())
                    })
                    .or_else(|| r.account_id.clone())
                    .unwrap_or_default();
                let aid = r.account_id.clone().unwrap_or_default();
                let claim = claim_map
                    .get(&(aid.clone(), m.mail_id))
                    .cloned()
                    .unwrap_or((false, false, false));
                if !recipients.contains(&label) {
                    recipients.push(label.clone());
                }
                claims.push(json!({
                    "account": label,
                    "mail_id": m.mail_id,
                    "claimed": claim.1,
                    "deleted": claim.2,
                    "delivered": r.delivered_at.is_some() || claim.0,
                    "mail_id_missing": false,
                }));
            }
        }
        let attachments: Vec<Value> = first
            .attachments
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|a| {
                        let item_id = match a.get("item_id") {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Number(n)) => n.to_string(),
                            _ => String::new(),
                        };
                        let count = a.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
                        let name = catalog_name(st, &item_id);
                        json!({"item_id": item_id, "count": count, "name": name})
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expires_at_ms = if first.expires_at == i64::MAX
            || first.expires_at <= 0
            || first.expires_at > 8_000_000_000_000_000_000
        {
            Value::Null
        } else {
            json!(first.expires_at)
        };
        let broadcast =
            batch_mode == "broadcast" || (msgs.len() == 1 && total_recipients > 1);
        out.push(json!({
            "batch_id": batch_id,
            "created_at_ms": first.created_at_ms,
            "created_by": first.created_by,
            "subject": first.subject,
            "body": first.body,
            "recipients": recipients,
            "recipient_count": recipients.len(),
            "attachments": attachments,
            "expires_at_ms": expires_at_ms,
            "claims": claims,
            "mail_ids": mail_ids,
            "mail_ids_malformed": false,
            "broadcast": broadcast,
            "needs_review": false,
            "recipient_snapshot": broadcast,
            "sender": first.sender,
            "source": "admin.mail_messages",
        }));
    }
    Ok(Json(json!({
        "deliveries": out,
        "migration_warnings": [],
        "database_mode": true,
        "source": "admin.mail_batches/admin.mail_messages/admin.mail_recipients",
        "note": "Sparrow Post history is read from admin.mail_* in database mode; local mail.json/mail_deliveries.json are never read.",
        "claim_semantics": mail_claim_semantics(true),
    })))
}

fn mail_state_lists(data_dir: &std::path::Path, account: &str) -> (Vec<u64>, Vec<u64>, Vec<u64>) {
    let st = data::load_mail_state(data_dir, account);
    (st.claimed, st.deleted, st.delivered)
}

fn delivery_mail_id(d: &Delivery, idx: usize) -> Option<u64> {
    // Single-row deliveries (targeted one recipient or one broadcast row)
    // always map to that row id, even when a snapshot broadcast captured an
    // empty recipient set (0 recipients, 1 mail row).
    if d.mail_ids.len() == 1 {
        Some(d.mail_ids[0])
    } else if d.mail_ids.len() == d.recipients.len() && d.recipients.len() > 1 {
        d.mail_ids.get(idx).copied()
    } else {
        None
    }
}

pub async fn list(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    if st.db.is_some() {
        return db_list_mail(&st).await;
    }
    let deliv_path = st.cfg.shared_path("mail_deliveries.json");
    let deliv_file = load_delivery_file_checked(&deliv_path)
        .map_err(|e| ApiError::internal(format!("mail_deliveries.json could not be read: {e}")))?;
    let mail_path = st.cfg.mail_file();
    let mut migration_warnings: Vec<String> = Vec::new();
    let mail_file = match read_mail_file_raw(&mail_path) {
        Ok(Some(f)) => {
            if f.schema != MAIL_SCHEMA_V2 {
                migration_warnings.push(format!(
                    "mail.json schema {} is not current schema {}; migration has not completed",
                    f.schema, MAIL_SCHEMA_V2
                ));
            }
            for m in &f.mails {
                if m.account != "*" {
                    continue;
                }
                match &m.recipient_snapshot {
                    Some(s) if s.needs_review => migration_warnings.push(format!(
                        "mail {}: recipient snapshot needs review (source={}, accounts={})",
                        m.mail_id,
                        s.source,
                        s.accounts.len()
                    )),
                    Some(_) => {}
                    None => migration_warnings.push(format!(
                        "mail {}: wildcard row has no recipient snapshot",
                        m.mail_id
                    )),
                }
            }
            Some(f)
        }
        Ok(None) => None,
        Err(e) => {
            return Err(ApiError::internal(format!(
                "mail.json could not be read: {e}"
            )));
        }
    };
    let mut out = Vec::new();
    for d in deliv_file.deliveries.iter().rev() {
        let mut claims = Vec::new();
        for (idx, acct) in d.recipients.iter().enumerate() {
            let id_opt = delivery_mail_id(&d, idx);
            let (claimed, deleted, delivered) = mail_state_lists(&st.cfg.data_dir, acct);
            // Never query mail_id 0 for a malformed legacy row; claim flags
            // remain false and the malformed flag explains why.
            claims.push(json!({
                "account": acct,
                "mail_id": id_opt.unwrap_or(0),
                "claimed": id_opt.map_or(false, |id| claimed.contains(&id)),
                "deleted": id_opt.map_or(false, |id| deleted.contains(&id)),
                "delivered": id_opt.map_or(false, |id| delivered.contains(&id)),
                "mail_id_missing": id_opt.is_none(),
            }));
        }
        let malformed_claim_ids = !d.recipients.is_empty()
            && delivery_mail_id(&d, 0).is_none()
            && !d.mail_ids.is_empty();
        let fully_missing_claim_ids = !d.recipients.is_empty() && d.mail_ids.is_empty();
        if malformed_claim_ids || fully_missing_claim_ids {
            migration_warnings.push(format!(
                "delivery {}: mail_ids cannot be mapped to its {} recipients; claim status unavailable",
                d.batch_id,
                d.recipients.len()
            ));
        }
        let mut needs_review = false;
        let mut has_snapshot = false;
        if let Some(mf) = &mail_file {
            for m in &mf.mails {
                if d.mail_ids.iter().any(|id| *id == m.mail_id) {
                    if let Some(s) = &m.recipient_snapshot {
                        has_snapshot = true;
                        if s.needs_review {
                            needs_review = true;
                        }
                    }
                }
            }
        }
        out.push(json!({
            "batch_id": d.batch_id,
            "created_at_ms": d.created_at_ms,
            "created_by": d.created_by,
            "subject": d.subject,
            "body": d.body,
            "recipients": d.recipients,
            "recipient_count": d.recipient_count,
            "attachments": d.attachments.iter().map(|a| json!({
                "item_id": a.item_id,
                "count": a.count,
                "name": a.name,
            })).collect::<Vec<_>>(),
            "expires_at_ms": d.expires_at_ms,
            "claims": claims,
            "mail_ids": d.mail_ids,
            "mail_ids_malformed": malformed_claim_ids || fully_missing_claim_ids,
            "broadcast": d.broadcast,
            "needs_review": needs_review,
            "recipient_snapshot": has_snapshot,
        }));
    }
    Ok(Json(json!({
        "deliveries": out,
        "migration_warnings": migration_warnings,
        "claim_semantics": mail_claim_semantics(false),
    })))
}

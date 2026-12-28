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
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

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
    #[serde(default)]
    pub entity_id: Option<String>,
    #[serde(default)]
    pub rarity: Option<u32>,
    #[serde(default)]
    pub equipment_level: Option<u32>,
    #[serde(default)]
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
    let mut resolved = resolve_recipients(st, &req.recipients)?;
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
    let protected = crate::api_rewards::protected_item_ids(&st.store).map_err(|e| {
        ApiError::internal(format!("reward_policy.json could not be read: {e}"))
    })?;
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
        if let Some(cid) = check.character_id.as_deref() {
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
    let out = build_preview(&st, &req)?;
    Ok(Json(json!({
        "recipient_count": out.resolved.accounts.len(),
        "recipients": out.resolved.accounts,
        "attachments_resolved": out.attachments_resolved,
        "warnings": out.attachment_warnings,
        "errors": out.errors,
        "recipient_snapshot_at_ms": out.resolved.snapshot.resolved_at_ms,
        "excludes_future_accounts": true,
    })))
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
        return Err(ApiError::unavailable(
            "Sparrow Post bulk send writes local mail.json and is unavailable in database mode; use the server-owned mail/admin flow (Welcome test mail uses admin.mail_* tables)",
        ));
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
    })))
}

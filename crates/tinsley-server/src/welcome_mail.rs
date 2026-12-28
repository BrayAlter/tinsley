//! Welcome Mail: automatic new-player onboarding mail configured in Blueprint.
//!
//! Persistence boundary:
//!   - Blueprint writes the versioned template document to
//!     `<data_dir>/blueprint/welcome_mail.json` (enabled flag + active snapshot +
//!     drafts/revisions).
//!   - The game server owns the durable entitlement/delivery ledger in
//!     `<data_dir>/blueprint/welcome_deliveries.json`. A delivery stores a full
//!     immutable snapshot (sender, subject, body, attachments, template revision)
//!     so editing the template never mutates previously delivered mail.
//!   - Delivery is once per account (entitlement id `welcome:<account>`), created
//!     before the login completes and merged into the account's mailbox on every
//!     login. Reconnect/restart cannot duplicate it; concurrent creation is
//!     serialized by a process-wide lock plus the ledger entitlement check.
//!   - Claim-once is enforced by the existing per-account `MailState.claimed`
//!     list; claims are reflected back into the ledger for Blueprint statistics.
//!
//! This is a crash-safe file boundary for the single-process server: a crash
//! between writing the entitlement ledger and saving the login response leaves
//! the entitlement durable and it is delivered on the next login. True
//! multi-file transactionality (template activation + entitlement + mailbox in
//! one database transaction) is a Phase III persistence migration item; no
//! database-level atomicity is claimed here.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const WELCOME_SCHEMA: u32 = 1;
pub const AUTOMATIC_MAIL_ID_BASE: u64 = 900_000_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WelcomeAttachment {
    #[serde(deserialize_with = "de_id")]
    pub item_id: String,
    pub count: u64,
}

fn de_id<'de, D>(d: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Value::deserialize(d)?;
    match v {
        Value::String(s) => Ok(s.trim().to_string()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(serde::de::Error::custom("item_id must be string or number")),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct WelcomeTemplate {
    #[serde(default)]
    pub sender: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<WelcomeAttachment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WelcomeDeliveredMail {
    pub mail_id: u64,
    pub account: String,
    pub mode: String,
    pub entitlement_id: String,
    pub template_revision: Option<u64>,
    pub sender: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<WelcomeAttachment>,
    pub created_at_ms: i64,
    pub delivered_at_ms: i64,
    pub claimed_at_ms: Option<i64>,
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub test_batch_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WelcomeLedger {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default = "default_next_mail_id")]
    pub next_mail_id: u64,
    #[serde(default)]
    pub deliveries: Vec<WelcomeDeliveredMail>,
}

fn default_schema() -> u32 {
    WELCOME_SCHEMA
}
fn default_next_mail_id() -> u64 {
    AUTOMATIC_MAIL_ID_BASE + 1
}

impl Default for WelcomeLedger {
    fn default() -> Self {
        Self {
            schema: WELCOME_SCHEMA,
            next_mail_id: AUTOMATIC_MAIL_ID_BASE + 1,
            deliveries: Vec::new(),
        }
    }
}

fn ledger_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn welcome_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("blueprint")
}

pub fn template_path(data_dir: &Path) -> PathBuf {
    welcome_dir(data_dir).join("welcome_mail.json")
}

pub fn ledger_path(data_dir: &Path) -> PathBuf {
    welcome_dir(data_dir).join("welcome_deliveries.json")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Read the active enabled template from Blueprint's versioned document.
pub fn load_active_template(data_dir: &Path) -> Option<(Option<u64>, WelcomeTemplate)> {
    let raw = std::fs::read(template_path(data_dir)).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    if v.get("schema").and_then(|x| x.as_u64()).unwrap_or(0) != u64::from(WELCOME_SCHEMA) {
        return None;
    }
    if !v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(false) {
        return None;
    }
    let active = v.get("active")?;
    let revision = active.get("revision").and_then(|x| x.as_u64());
    let tpl_val = active.get("template").unwrap_or(active);
    let template: WelcomeTemplate = serde_json::from_value(tpl_val.clone()).ok()?;
    Some((revision, template))
}

/// Validate a template with the server's authored item table when available.
pub fn validate_template(template: &WelcomeTemplate) -> Result<(), String> {
    let subject_len = template.subject.trim().chars().count();
    if subject_len == 0 {
        return Err("subject is required".into());
    }
    if subject_len > 200 {
        return Err("subject must be at most 200 characters".into());
    }
    if template.body.chars().count() > 5000 {
        return Err("body must be at most 5000 characters".into());
    }
    if template.sender.chars().count() > 80 {
        return Err("sender must be at most 80 characters".into());
    }
    if template.attachments.len() > 20 {
        return Err("at most 20 attachments are supported".into());
    }
    let mut seen = std::collections::HashSet::new();
    for a in &template.attachments {
        let id = a.item_id.trim();
        let item_id: u32 = id
            .parse()
            .map_err(|_| format!("attachment item_id '{id}' is not numeric"))?;
        if item_id == 0 {
            return Err("attachment item_id must be non-zero".into());
        }
        if a.count == 0 || a.count > 9999 {
            return Err(format!("attachment {id} count must be 1..=9999"));
        }
        if !seen.insert(item_id) {
            return Err(format!("duplicate attachment item {id} in template"));
        }
        if let Some(tb) = crate::progression::tables() {
            let Some(item) = tb.item(item_id) else {
                return Err(format!(
                    "attachment item {item_id} does not exist in authored tables"
                ));
            };
            let use_type = tb.item_use_type(item_id);
            if !matches!(use_type, 0 | 6 | 7 | 9 | 10 | 13) {
                return Err(format!(
                    "attachment item {item_id} uses unsupported use_type {use_type}"
                ));
            }
            if use_type == 6 {
                let cid = tb.item_param(item_id).first().copied().unwrap_or(0);
                if cid == 0 || tb.character(cid).is_none() {
                    return Err(format!(
                        "attachment item {item_id} is a character acquisition item without a valid character definition"
                    ));
                }
                if a.count > 1 {
                    return Err(format!(
                        "character acquisition attachment {item_id} must use quantity 1"
                    ));
                }
            }
            if let Some(limit) = item.get("hold_limit").and_then(|x| x.as_u64()) {
                if limit > 0 && a.count > limit {
                    return Err(format!(
                        "attachment item {item_id} count {} exceeds authored hold limit {limit}",
                        a.count
                    ));
                }
            }
        }
    }
    Ok(())
}

pub fn load_ledger(data_dir: &Path) -> WelcomeLedger {
    let raw = match std::fs::read(ledger_path(data_dir)) {
        Ok(b) => b,
        Err(_) => return WelcomeLedger::default(),
    };
    let mut ledger: WelcomeLedger = match serde_json::from_slice(&raw) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("welcome mail: ignoring corrupt delivery ledger: {e}");
            return WelcomeLedger::default();
        }
    };
    if ledger.schema != WELCOME_SCHEMA {
        tracing::warn!(
            "welcome mail: unsupported ledger schema {} (expected {})",
            ledger.schema,
            WELCOME_SCHEMA
        );
        return WelcomeLedger::default();
    }
    let max_id = ledger
        .deliveries
        .iter()
        .map(|d| d.mail_id)
        .max()
        .unwrap_or(0);
    ledger.next_mail_id = ledger
        .next_mail_id
        .max(AUTOMATIC_MAIL_ID_BASE + 1)
        .max(max_id + 1);
    ledger
}

fn save_ledger(data_dir: &Path, ledger: &WelcomeLedger) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(ledger)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    write_atomic(&ledger_path(data_dir), &bytes)
}

/// True when the account already has save/progression files and must not
/// receive an automatic new-account Welcome Mail.
pub fn account_has_existing_save(data_dir: &Path, account: &str) -> bool {
    if account.is_empty() {
        return true;
    }
    let names = [
        format!("progress_{account}.json"),
        format!("prog_{account}.json"),
        format!("progress_{account}_chars.json"),
        format!("progress_{account}_team.json"),
        format!("prog_{account}_chars.json"),
    ];
    names.iter().any(|n| data_dir.join(n).is_file())
}

/// Create the durable entitlement + immutable mail snapshot for a newly
/// registered account. Idempotent per account; refuses existing accounts and
/// disabled/invalid templates.
pub fn ensure_entitlement_for_new_account(data_dir: &Path, account: &str) -> Option<u64> {
    if crate::g3::db_mode_active() {
        return None;
    }
    if account.is_empty() {
        return None;
    }
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
    if account_has_existing_save(data_dir, account) {
        return None;
    }
    let mut ledger = load_ledger(data_dir);
    if ledger
        .deliveries
        .iter()
        .any(|d| d.account == account && d.mode == "automatic")
    {
        return None;
    }
    let (revision, template) = match load_active_template(data_dir) {
        Some(v) => v,
        None => return None,
    };
    if let Err(e) = validate_template(&template) {
        tracing::warn!("welcome mail: active template for new account {account} is invalid: {e}");
        return None;
    }
    let now = now_ms();
    let mail_id = ledger.next_mail_id.max(AUTOMATIC_MAIL_ID_BASE + 1).max(
        ledger
            .deliveries
            .iter()
            .map(|d| d.mail_id)
            .max()
            .unwrap_or(0)
            + 1,
    );
    ledger.next_mail_id = mail_id + 1;
    let sender = if template.sender.trim().is_empty() {
        "Operations Team".to_string()
    } else {
        template.sender.trim().to_string()
    };
    let delivery = WelcomeDeliveredMail {
        mail_id,
        account: account.to_string(),
        mode: "automatic".to_string(),
        entitlement_id: format!("welcome:{account}"),
        template_revision: revision,
        sender,
        subject: template.subject.trim().to_string(),
        body: template.body.clone(),
        attachments: template.attachments.clone(),
        created_at_ms: now,
        delivered_at_ms: now,
        claimed_at_ms: None,
        expires_at_ms: None,
        test_batch_id: None,
    };
    ledger.deliveries.push(delivery);
    if let Err(e) = save_ledger(data_dir, &ledger) {
        tracing::warn!("welcome mail: failed to persist entitlement for {account}: {e}");
        return None;
    }
    tracing::info!(
        "welcome mail entitlement created: account={account} mail_id={mail_id} revision={revision:?} attachments={}",
        template.attachments.len()
    );
    Some(mail_id)
}

pub fn deliveries_for(
    data_dir: &Path,
    account: &str,
    deleted_ids: &[u64],
    now_ms: i64,
) -> Vec<WelcomeDeliveredMail> {
    let ledger = load_ledger(data_dir);
    let mut out: Vec<WelcomeDeliveredMail> = ledger
        .deliveries
        .into_iter()
        .filter(|d| {
            d.account == account
                && !deleted_ids.contains(&d.mail_id)
                && d.expires_at_ms.map_or(true, |exp| exp >= now_ms)
        })
        .collect();
    out.sort_by_key(|d| d.mail_id);
    out
}

/// Mark matching welcome deliveries claimed; called after claim_mail_items
/// persists the per-account MailState.
pub fn mark_claimed(data_dir: &Path, ids: &[u64]) {
    if ids.is_empty() || crate::g3::db_mode_active() {
        return;
    }
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut ledger = load_ledger(data_dir);
    let now = now_ms();
    let mut changed = false;
    for d in ledger.deliveries.iter_mut() {
        if ids.contains(&d.mail_id) && d.claimed_at_ms.is_none() {
            d.claimed_at_ms = Some(now);
            changed = true;
        }
    }
    if changed {
        if let Err(e) = save_ledger(data_dir, &ledger) {
            tracing::warn!("welcome mail: failed to persist claim status: {e}");
        }
    }
}

/// Convenience view for mail_available: map ledger deliveries into the
/// gateway's mailbox entry fields.
pub fn mail_items_for(
    data_dir: &Path,
    account: &str,
    deleted_ids: &[u64],
    now_ms: i64,
) -> Vec<(u64, Vec<(u32, u32)>, String, String, String, u64, u64)> {
    if crate::g3::db_mode_active() {
        return Vec::new();
    }
    deliveries_for(data_dir, account, deleted_ids, now_ms)
        .into_iter()
        .map(|d| {
            let items = d
                .attachments
                .iter()
                .filter_map(|a| a.item_id.parse::<u32>().ok().map(|id| (id, a.count as u32)))
                .collect();
            let sent = if d.created_at_ms > 0 {
                (d.created_at_ms / 1000) as u64
            } else {
                1_797_386_400
            };
            let expires = d
                .expires_at_ms
                .map(|ms| (ms.max(0) / 1000) as u64)
                .unwrap_or(crate::proto::PERMANENT_MAIL_EXPIRES_AT_SECS);
            (d.mail_id, items, d.subject, d.body, d.sender, sent, expires)
        })
        .collect()
}

/// Server-side `now_ms` helper kept local to avoid changing call sites.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "tinsley_welcome_test_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(p.join("blueprint")).unwrap();
        p
    }

    fn write_template(dir: &Path, enabled: bool, subject: &str, item_id: &str) {
        let v = serde_json::json!({
            "schema": 1,
            "enabled": enabled,
            "active": {
                "revision": 2,
                "template": {
                    "sender": "Steward",
                    "subject": subject,
                    "body": "Welcome to the Palace.",
                    "attachments": [{"item_id": item_id, "count": 1}]
                }
            }
        });
        std::fs::write(template_path(dir), serde_json::to_vec(&v).unwrap()).unwrap();
    }

    #[test]
    fn disabled_or_missing_template_creates_no_entitlement() {
        let d = tmp("disabled");
        assert!(ensure_entitlement_for_new_account(&d, "newbie").is_none());
        write_template(&d, false, "Hi", "11500003");
        assert!(ensure_entitlement_for_new_account(&d, "newbie").is_none());
        assert!(load_ledger(&d).deliveries.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn entitlement_is_once_per_account_even_concurrently() {
        let d = tmp("once");
        write_template(&d, true, "Welcome", "11500003");
        let mut handles = Vec::new();
        let dir = d.clone();
        for _ in 0..8 {
            let dd = dir.clone();
            handles.push(std::thread::spawn(move || {
                ensure_entitlement_for_new_account(&dd, "newbie")
            }));
        }
        let ids: Vec<Option<u64>> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(ids.iter().filter(|x| x.is_some()).count(), 1);
        let ledger = load_ledger(&d);
        assert_eq!(ledger.deliveries.len(), 1);
        let d0 = &ledger.deliveries[0];
        assert_eq!(d0.account, "newbie");
        assert_eq!(d0.mode, "automatic");
        assert_eq!(d0.template_revision, Some(2));
        assert_eq!(d0.subject, "Welcome");
        // A second call after existing ledger row is a no-op.
        assert!(ensure_entitlement_for_new_account(&d, "newbie").is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn template_edit_does_not_change_delivered_snapshot() {
        let d = tmp("immutable");
        write_template(&d, true, "Original", "11500003");
        let id = ensure_entitlement_for_new_account(&d, "newbie").unwrap();
        write_template(&d, true, "Edited", "11500004");
        let ledger = load_ledger(&d);
        let mail = ledger.deliveries.iter().find(|x| x.mail_id == id).unwrap();
        assert_eq!(mail.subject, "Original");
        assert_eq!(mail.attachments[0].item_id, "11500003");
        let items = mail_items_for(&d, "newbie", &[], 0);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].2, "Original");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn existing_account_is_not_granted_and_deleted_is_filtered() {
        let d = tmp("existing");
        write_template(&d, true, "Welcome", "11500003");
        std::fs::File::create(d.join("progress_old.json"))
            .unwrap()
            .write_all(b"{}")
            .unwrap();
        assert!(ensure_entitlement_for_new_account(&d, "old").is_none());
        let id = ensure_entitlement_for_new_account(&d, "fresh").unwrap();
        assert_eq!(deliveries_for(&d, "fresh", &[], 0).len(), 1);
        assert!(deliveries_for(&d, "fresh", &[id], 0).is_empty());
        assert!(deliveries_for(&d, "other", &[], 0).is_empty());
        mark_claimed(&d, &[id]);
        let ledger = load_ledger(&d);
        assert!(ledger.deliveries[0].claimed_at_ms.is_some());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn invalid_template_is_rejected() {
        let d = tmp("invalid");
        let mut tpl = WelcomeTemplate {
            sender: "X".into(),
            subject: "".into(),
            body: "".into(),
            attachments: vec![],
        };
        write_template(&d, true, "", "11500003");
        // subject empty in active file -> no delivery
        assert!(ensure_entitlement_for_new_account(&d, "newbie").is_none());
        tpl.subject = "Ok".into();
        assert!(validate_template(&tpl).is_ok());
        tpl.attachments = vec![WelcomeAttachment {
            item_id: "not-a-number".into(),
            count: 1,
        }];
        assert!(validate_template(&tpl).is_err());
        tpl.attachments = vec![WelcomeAttachment {
            item_id: "11500003".into(),
            count: 0,
        }];
        assert!(validate_template(&tpl).is_err());
        tpl.attachments = vec![WelcomeAttachment {
            item_id: "11500003".into(),
            count: 1,
        }];
        assert!(validate_template(&tpl).is_ok());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn claimed_state_survives_ledger_reload() {
        let d = tmp("claimed");
        write_template(&d, true, "Welcome", "11500003");
        let id = ensure_entitlement_for_new_account(&d, "fresh").unwrap();
        mark_claimed(&d, &[id]);
        let ledger = load_ledger(&d);
        assert_eq!(ledger.deliveries.len(), 1);
        assert!(ledger.deliveries[0].claimed_at_ms.is_some());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn restart_reconnect_and_repeated_claims_do_not_duplicate() {
        let d = tmp("restart");
        write_template(&d, true, "Welcome", "11500003");
        let id = ensure_entitlement_for_new_account(&d, "fresh").unwrap();
        // Simulate reconnect and process restart: fresh ledger reads must not
        // create a second entitlement for the account.
        let reloaded = load_ledger(&d);
        assert_eq!(reloaded.deliveries.len(), 1);
        assert_eq!(reloaded.deliveries[0].account, "fresh");
        assert!(ensure_entitlement_for_new_account(&d, "fresh").is_none());
        assert_eq!(load_ledger(&d).deliveries.len(), 1);
        // Claim twice: the delivered row remains one and is claim-once.
        mark_claimed(&d, &[id]);
        mark_claimed(&d, &[id]);
        let after = load_ledger(&d);
        assert_eq!(after.deliveries.len(), 1);
        assert!(after.deliveries[0].claimed_at_ms.is_some());
        // A different account created after the template edit receives its own
        // new snapshot without altering the first account's delivered snapshot.
        write_template(&d, true, "Welcome v2", "11500004");
        let id2 = ensure_entitlement_for_new_account(&d, "second").unwrap();
        let after2 = load_ledger(&d);
        assert_eq!(after2.deliveries.len(), 2);
        let first = after2.deliveries.iter().find(|x| x.mail_id == id).unwrap();
        let second = after2.deliveries.iter().find(|x| x.mail_id == id2).unwrap();
        assert_eq!(first.subject, "Welcome");
        assert_eq!(first.attachments[0].item_id, "11500003");
        assert_eq!(second.subject, "Welcome v2");
        assert_eq!(second.attachments[0].item_id, "11500004");
        let _ = std::fs::remove_dir_all(d);
    }
}

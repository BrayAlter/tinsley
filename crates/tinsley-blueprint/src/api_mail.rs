//! Sparrow Post (admin mail) endpoints. The admin mail file is shared with the
//! game server at <data_dir>/blueprint/mail.json.

use crate::auth::AuthUser;
use crate::catalog::load_catalog;
use crate::data;
use crate::entities::{load_entities, owned_roster, validate_reward_item, SelectionExpectation};
use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, random_hex, read_json};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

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
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminMailFile {
    #[serde(default = "schema_one")]
    pub schema: u32,
    #[serde(default = "next_id_default")]
    pub next_id: u64,
    #[serde(default)]
    pub mails: Vec<AdminMail>,
}

fn schema_one() -> u32 {
    1
}
fn next_id_default() -> u64 {
    1000
}

impl Default for AdminMailFile {
    fn default() -> Self {
        Self {
            schema: 1,
            next_id: 1000,
            mails: Vec::new(),
        }
    }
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
    errors: Vec<String>,
}

fn resolve_recipients(st: &AppState, v: &Value) -> Result<ResolvedRecipients, ApiError> {
    let all_accounts: Vec<String> = data::discover_accounts(&st.cfg.data_dir)
        .into_iter()
        .map(|a| a.account)
        .collect();
    let mut errors = Vec::new();
    match v {
        Value::String(s) => {
            if s == "all" {
                return Ok(ResolvedRecipients {
                    broadcast: true,
                    accounts: all_accounts,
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
    let protected = crate::api_rewards::protected_item_ids(&st.store);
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
    let out = build_preview(&st, &preview_req)?;
    if !out.errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "mail validation failed: {}",
            out.errors.join("; ")
        )));
    }
    let sent_at_ms = now_ms();
    let batch_id = format!("batch_{}_{}", sent_at_ms, random_hex(4));
    let _g = st.store.lock();
    let mail_path = st.cfg.mail_file();
    let mut file: AdminMailFile = read_json(&mail_path).unwrap_or_default();
    file.schema = 1;
    let max_id = file.mails.iter().map(|m| m.mail_id).max().unwrap_or(999);
    let mut next_id = file.next_id.max(1000).max(max_id + 1);
    let sender = "Sparrow Post".to_string();
    let mut mail_ids = Vec::new();
    if out.resolved.broadcast {
        let id = next_id;
        next_id += 1;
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
            });
            mail_ids.push(id);
        }
    }
    file.next_id = next_id;
    st.store.write_json(&mail_path, &file)?;

    let deliv_path = st.store.bp_path("mail_deliveries.json");
    let mut deliv_file: DeliveryFile = read_json(&deliv_path).unwrap_or_default();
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

pub async fn list(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    let deliv_file: DeliveryFile =
        read_json(&st.store.bp_path("mail_deliveries.json")).unwrap_or_default();
    let mut out = Vec::new();
    for d in deliv_file.deliveries.iter().rev() {
        let mut claims = Vec::new();
        if d.broadcast {
            let ids = if d.mail_ids.is_empty() {
                vec![0]
            } else {
                d.mail_ids.clone()
            };
            let mut accounts: Vec<String> = Vec::new();
            if let Ok(rd) = fs::read_dir(&st.cfg.data_dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if let Some(acct) = name
                        .strip_prefix("mail_")
                        .and_then(|s| s.strip_suffix(".json"))
                    {
                        accounts.push(acct.to_string());
                    }
                }
            }
            accounts.sort();
            for acct in accounts {
                let (claimed, deleted, delivered) = mail_state_lists(&st.cfg.data_dir, &acct);
                for id in &ids {
                    if *id != 0
                        && (claimed.contains(id) || deleted.contains(id) || delivered.contains(id))
                    {
                        claims.push(json!({
                            "account": acct,
                            "mail_id": id,
                            "claimed": claimed.contains(id),
                            "deleted": deleted.contains(id),
                        }));
                    }
                }
            }
        } else {
            for (idx, acct) in d.recipients.iter().enumerate() {
                let (claimed, deleted, _) = mail_state_lists(&st.cfg.data_dir, acct);
                let id = if d.mail_ids.len() == d.recipients.len() {
                    d.mail_ids[idx]
                } else {
                    d.mail_ids.first().copied().unwrap_or(0)
                };
                claims.push(json!({
                    "account": acct,
                    "mail_id": id,
                    "claimed": claimed.contains(&id),
                    "deleted": deleted.contains(&id),
                }));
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
        }));
    }
    Ok(Json(json!({"deliveries": out})))
}

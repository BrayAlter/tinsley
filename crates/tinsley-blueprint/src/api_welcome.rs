//! Sparrow Post — Welcome Mail master template, revision history, test delivery
//! and delivery/claim statistics.
//!
//! Template document lives at `<data_dir>/blueprint/welcome_mail.json` so the
//! game server can read the active snapshot; test-delivery history lives in the
//! Blueprint state directory. Automatic deliveries are recorded by the server
//! in `<data_dir>/blueprint/welcome_deliveries.json`.

use crate::api_mail::{AdminMail, MailAttachment};
use crate::auth::AuthUser;
use crate::data;
use crate::entities::{load_entities, owned_roster, validate_reward_item, SelectionExpectation};
use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, random_hex, read_json_checked};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct WelcomeTemplateBody {
    #[serde(default)]
    pub sender: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<MailAttachment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WelcomeRevision {
    pub revision: u64,
    pub template: WelcomeTemplateBody,
    pub activated_at_ms: i64,
    pub activated_by: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WelcomeDoc {
    #[serde(default = "schema_one")]
    pub schema: u32,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub active: Option<WelcomeRevision>,
    #[serde(default)]
    pub draft: Option<WelcomeTemplateBody>,
    #[serde(default)]
    pub revisions: Vec<WelcomeRevision>,
    #[serde(default = "next_rev")]
    pub next_revision: u64,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub updated_by: String,
}

fn schema_one() -> u32 {
    SCHEMA
}
fn next_rev() -> u64 {
    1
}

impl Default for WelcomeDoc {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            enabled: false,
            active: None,
            draft: Some(WelcomeTemplateBody::default()),
            revisions: Vec::new(),
            next_revision: 1,
            updated_at_ms: 0,
            updated_by: String::new(),
        }
    }
}

fn template_path(st: &AppState) -> std::path::PathBuf {
    st.cfg.shared_path("welcome_mail.json")
}

fn load_doc(st: &AppState) -> ApiResult<WelcomeDoc> {
    let mut doc: WelcomeDoc = read_json_checked(&template_path(st))
        .map_err(|e| ApiError::internal(format!("welcome_mail.json could not be read: {e}")))?
        .unwrap_or_default();
    if doc.schema != SCHEMA {
        return Err(ApiError::internal(format!(
            "welcome_mail.json has unsupported schema {} (expected {})",
            doc.schema, SCHEMA
        )));
    }
    if doc.next_revision == 0 {
        doc.next_revision = doc.revisions.iter().map(|r| r.revision).max().unwrap_or(0) + 1;
    }
    Ok(doc)
}

fn save_doc(st: &AppState, doc: &WelcomeDoc) -> ApiResult<()> {
    if let Some(parent) = template_path(st).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    st.store
        .write_json(&template_path(st), doc)
        .map_err(|e| ApiError::internal(format!("could not persist welcome template: {e}")))
}

fn validate_subject_body(sender: &str, subject: &str, body: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let sl = subject.trim().chars().count();
    if sl == 0 {
        errors.push("subject is required".into());
    } else if sl > 200 {
        errors.push("subject must be at most 200 characters".into());
    }
    if body.chars().count() > 5000 {
        errors.push("body must be at most 5000 characters".into());
    }
    if sender.chars().count() > 80 {
        errors.push("sender must be at most 80 characters".into());
    }
    errors
}

fn validate_attachments(
    st: &AppState,
    attachments: &[MailAttachment],
    account_for_ownership: Option<&str>,
) -> ApiResult<(Vec<Value>, Vec<String>, Vec<String>)> {
    let mut resolved = Vec::new();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    if attachments.len() > 20 {
        errors.push("at most 20 attachments are supported".into());
        return Ok((resolved, warnings, errors));
    }
    let cat = load_entities(&st.cfg);
    let protected = crate::api_rewards::protected_item_ids(&st.store).map_err(|e| {
        ApiError::internal(format!("reward_policy.json could not be read: {e}"))
    })?;
    let mut seen = std::collections::HashSet::new();
    for a in attachments {
        if !seen.insert(a.item_id.clone()) {
            errors.push(format!("duplicate attachment item {}", a.item_id));
            continue;
        }
        let exp = SelectionExpectation {
            entity_id: a.entity_id.as_deref(),
            rarity: a.rarity,
            equipment_level: a.equipment_level,
        };
        let check = validate_reward_item(&cat, &a.item_id, a.count, &exp, &protected);
        if cat.raw(&a.item_id).is_none() {
            errors.push(format!(
                "attachment item {} does not exist in the canonical catalog",
                a.item_id
            ));
            continue;
        }
        errors.extend(check.errors.iter().cloned());
        warnings.extend(check.warnings.iter().cloned());
        if let (Some(cid), Some(acct)) = (check.character_id.as_deref(), account_for_ownership) {
            if let Ok(cid_num) = cid.parse::<u32>() {
                if owned_roster(&st.cfg.data_dir, acct).contains(&cid_num) {
                    errors.push(format!(
                        "recipient '{acct}' already owns character {cid} ({}); duplicate character dispatch is refused",
                        check.display_name
                    ));
                }
            }
        }
        resolved.push(json!({
            "item_id": check.item_id,
            "name": check.display_name,
            "entity_id": check.entity_id,
            "entity_name": check.entity_name,
            "category": check.category,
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
    Ok((resolved, warnings, errors))
}

fn audit_recent(st: &AppState, limit: usize) -> Vec<Value> {
    let mut entries: Vec<Value> = st
        .store
        .read_audit()
        .into_iter()
        .filter(|e| e.action.starts_with("mail.welcome"))
        .map(|e| {
            json!({
                "id": e.id,
                "ts_ms": e.ts_ms,
                "actor": e.actor,
                "role": e.role,
                "action": e.action,
                "target": e.target,
                "result": e.result,
                "detail": e.detail,
            })
        })
        .collect();
    entries.reverse();
    entries.truncate(limit);
    entries
}

fn load_delivery_doc(path: &std::path::Path, label: &str) -> ApiResult<Option<Value>> {
    let Some(v) = read_json_checked::<Value>(path)
        .map_err(|e| ApiError::internal(format!("{label} could not be read: {e}")))?
    else {
        return Ok(None);
    };
    let Some(obj) = v.as_object() else {
        return Err(ApiError::internal(format!(
            "{label} root must be a JSON object"
        )));
    };
    if let Some(schema) = obj.get("schema") {
        if schema.as_u64() != Some(1) {
            return Err(ApiError::internal(format!(
                "{label} has unsupported schema {schema} (expected 1)"
            )));
        }
    }
    match obj.get("deliveries") {
        None => Ok(Some(json!({"schema": obj.get("schema").cloned().unwrap_or(json!(1)), "deliveries": []}))),
        Some(Value::Array(_)) => Ok(Some(v)),
        Some(_) => Err(ApiError::internal(format!(
            "{label} deliveries field must be an array"
        ))),
    }
}

fn load_test_history(st: &AppState) -> ApiResult<Vec<Value>> {
    let path = st.cfg.shared_path("welcome_test_history.json");
    let Some(v) = load_delivery_doc(&path, "welcome_test_history.json")? else {
        return Ok(Vec::new());
    };
    Ok(v.get("deliveries")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default())
}

fn load_test_history_doc(st: &AppState) -> ApiResult<Value> {
    let path = st.cfg.shared_path("welcome_test_history.json");
    Ok(match load_delivery_doc(&path, "welcome_test_history.json")? {
        Some(v) => v,
        None => json!({"schema": 1, "deliveries": []}),
    })
}

fn load_automatic_deliveries(st: &AppState) -> ApiResult<Vec<Value>> {
    let path = st.cfg.shared_path("welcome_deliveries.json");
    let Some(v) = load_delivery_doc(&path, "welcome_deliveries.json")? else {
        return Ok(Vec::new());
    };
    Ok(v.get("deliveries")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.get("mode").and_then(|x| x.as_str()) == Some("automatic"))
        .collect())
}

fn state_view(st: &AppState) -> ApiResult<Value> {
    let doc = load_doc(st)?;
    let automatic = load_automatic_deliveries(st)?;
    let tests = load_test_history(st)?;
    state_value(st, doc, automatic, tests)
}

/// Validate all shared Welcome Mail state files before any mutation so a
/// corrupt template, ledger or test history refuses writes instead of being
/// overwritten or followed by a failing state view.
fn validate_state_files(st: &AppState) -> ApiResult<()> {
    let _ = load_doc(st)?;
    let _ = load_automatic_deliveries(st)?;
    let _ = load_test_history(st)?;
    Ok(())
}

fn state_value(
    st: &AppState,
    doc: WelcomeDoc,
    automatic: Vec<Value>,
    tests: Vec<Value>,
) -> ApiResult<Value> {
    let auto_delivered = automatic.len();
    let auto_claimed = automatic
        .iter()
        .filter(|d| {
            d.get("claimed_at_ms")
                .map(|x| !x.is_null())
                .unwrap_or(false)
        })
        .count();
    let stats = json!({
        "automatic_delivered": auto_delivered,
        "automatic_claimed": auto_claimed,
        "automatic_unclaimed": auto_delivered.saturating_sub(auto_claimed),
        "test_delivered": tests.len(),
        "automatic": automatic,
        "tests": tests,
    });
    Ok(json!({
        "schema": doc.schema,
        "enabled": doc.enabled,
        "active": doc.active,
        "draft": doc.draft,
        "revisions": doc.revisions,
        "next_revision": doc.next_revision,
        "updated_at_ms": doc.updated_at_ms,
        "updated_by": doc.updated_by,
        "stats": stats,
        "audit": audit_recent(st, 30),
        "persistence": {
            "template_file": "blueprint/welcome_mail.json",
            "ledger_file": "blueprint/welcome_deliveries.json",
            "atomicity": "single-process file boundary; see FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md for Phase III transaction boundary",
        },
    }))
}

pub async fn get_state(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    Ok(Json(state_view(&st)?))
}

#[derive(Deserialize)]
pub struct DraftReq {
    #[serde(default)]
    pub sender: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<MailAttachment>,
}

pub async fn save_draft(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<DraftReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    let mut errors = validate_subject_body(&req.sender, &req.subject, &req.body);
    let (resolved, warnings, aerrors) = validate_attachments(&st, &req.attachments, None)?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "welcome template validation failed: {}",
            errors.join("; ")
        )));
    }
    let _g = st.store.lock();
    validate_state_files(&st)?;
    let mut doc = load_doc(&st)?;
    let tpl = WelcomeTemplateBody {
        sender: req.sender.trim().to_string(),
        subject: req.subject.trim().to_string(),
        body: req.body.clone(),
        attachments: req.attachments.clone(),
    };
    doc.draft = Some(tpl);
    doc.updated_at_ms = now_ms();
    doc.updated_by = auth.username.clone();
    save_doc(&st, &doc)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_draft",
        "welcome-mail",
        "ok",
        &format!("draft saved with {} attachment(s)", req.attachments.len()),
    );
    Ok(Json(json!({
        "ok": true,
        "state": state_view(&st)?,
        "preview": {"attachments_resolved": resolved, "warnings": warnings},
    })))
}

#[derive(Deserialize)]
pub struct ConfirmReq {
    pub confirm: String,
}

pub async fn activate(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<ConfirmReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    if req.confirm != "ACTIVATE WELCOME MAIL" {
        return Err(ApiError::bad_request(
            "confirm must be \"ACTIVATE WELCOME MAIL\"",
        ));
    }
    let _g = st.store.lock();
    validate_state_files(&st)?;
    let mut doc = load_doc(&st)?;
    let Some(draft) = doc.draft.clone() else {
        return Err(ApiError::bad_request("no welcome mail draft to activate"));
    };
    let mut errors = validate_subject_body(&draft.sender, &draft.subject, &draft.body);
    let (_resolved, _warnings, aerrors) = validate_attachments(&st, &draft.attachments, None)?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "welcome template validation failed: {}",
            errors.join("; ")
        )));
    }
    let rev = WelcomeRevision {
        revision: doc.next_revision.max(1),
        template: draft,
        activated_at_ms: now_ms(),
        activated_by: auth.username.clone(),
    };
    doc.next_revision = rev.revision + 1;
    doc.active = Some(rev.clone());
    doc.enabled = true;
    doc.updated_at_ms = now_ms();
    doc.updated_by = auth.username.clone();
    doc.revisions.push(rev);
    save_doc(&st, &doc)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_activate",
        "welcome-mail",
        "ok",
        &format!("revision activated and enabled"),
    );
    Ok(Json(json!({"ok": true, "state": state_view(&st)?})))
}

pub async fn disable(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<ConfirmReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    if req.confirm != "DISABLE WELCOME MAIL" {
        return Err(ApiError::bad_request(
            "confirm must be \"DISABLE WELCOME MAIL\"",
        ));
    }
    let _g = st.store.lock();
    validate_state_files(&st)?;
    let mut doc = load_doc(&st)?;
    if !doc.enabled {
        return Err(ApiError::bad_request("welcome mail is already disabled"));
    }
    doc.enabled = false;
    doc.updated_at_ms = now_ms();
    doc.updated_by = auth.username.clone();
    save_doc(&st, &doc)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_disable",
        "welcome-mail",
        "ok",
        "automatic welcome mail disabled; previously delivered mail preserved",
    );
    Ok(Json(json!({"ok": true, "state": state_view(&st)?})))
}

pub async fn enable(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<ConfirmReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    if req.confirm != "ENABLE WELCOME MAIL" {
        return Err(ApiError::bad_request(
            "confirm must be \"ENABLE WELCOME MAIL\"",
        ));
    }
    let _g = st.store.lock();
    validate_state_files(&st)?;
    let mut doc = load_doc(&st)?;
    let Some(active) = doc.active.clone() else {
        return Err(ApiError::bad_request(
            "activate a welcome mail revision before enabling",
        ));
    };
    let mut errors = validate_subject_body(
        &active.template.sender,
        &active.template.subject,
        &active.template.body,
    );
    let (_resolved, _warnings, aerrors) =
        validate_attachments(&st, &active.template.attachments, None)?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "active welcome template is invalid: {}",
            errors.join("; ")
        )));
    }
    doc.enabled = true;
    doc.updated_at_ms = now_ms();
    doc.updated_by = auth.username.clone();
    save_doc(&st, &doc)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_enable",
        "welcome-mail",
        "ok",
        "automatic welcome mail enabled for active revision",
    );
    Ok(Json(json!({"ok": true, "state": state_view(&st)?})))
}

#[derive(Deserialize)]
pub struct TestReq {
    pub account: String,
    pub confirm: String,
    /// "draft" (default when a draft exists) or "active"
    #[serde(default)]
    pub source: Option<String>,
}

pub async fn test_send(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<TestReq>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    if req.confirm != "SEND TEST WELCOME MAIL" {
        return Err(ApiError::bad_request(
            "confirm must be \"SEND TEST WELCOME MAIL\"",
        ));
    }
    if !crate::util::is_safe_account(&req.account) {
        return Err(ApiError::bad_request("invalid tester account name"));
    }
    let accounts: Vec<String> = data::discover_accounts(&st.cfg.data_dir)
        .into_iter()
        .map(|a| a.account)
        .collect();
    if !accounts.iter().any(|a| a == &req.account) {
        return Err(ApiError::bad_request(format!(
            "tester account '{}' was not found in the staged data directory",
            req.account
        )));
    }
    let doc = load_doc(&st)?;
    let source = req.source.as_deref().unwrap_or("");
    let (source_label, tpl) = if source == "active" {
        let Some(active) = doc.active.clone() else {
            return Err(ApiError::bad_request("no active welcome template to test"));
        };
        (format!("active:r{}", active.revision), active.template)
    } else if let Some(d) = doc.draft.clone() {
        (format!("draft:r{}", doc.next_revision.max(1)), d)
    } else if let Some(active) = doc.active.clone() {
        (format!("active:r{}", active.revision), active.template)
    } else {
        return Err(ApiError::bad_request(
            "no welcome template draft or active revision",
        ));
    };
    let mut errors = validate_subject_body(&tpl.sender, &tpl.subject, &tpl.body);
    let (resolved, warnings, aerrors) =
        validate_attachments(&st, &tpl.attachments, Some(&req.account))?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "test welcome mail validation failed: {}",
            errors.join("; ")
        )));
    }
    let now = now_ms();
    let batch_id = format!("welcome_test_{}_{}", now, random_hex(5));
    let test_subject = format!("[Test] {}", tpl.subject.trim());
    let sender = if tpl.sender.trim().is_empty() {
        "Sparrow Post".to_string()
    } else {
        tpl.sender.trim().to_string()
    };
    let _g = st.store.lock();
    validate_state_files(&st)?;
    let hist_path = st.cfg.shared_path("welcome_test_history.json");
    // Load/validate the shared test history before any mail write so a corrupt
    // history file is never silently reset to empty and blocks the test send.
    let mut hist = load_test_history_doc(&st)?;
    let mail_path = st.cfg.mail_file();
    let migration = crate::api_mail::migrate_mail_file_locked(&st.store, &auth.username, &auth.role_str);
    if let Some(err) = &migration.error {
        return Err(ApiError::internal(format!(
            "mail.json migration failed before welcome test send: {err}"
        )));
    }
    let mut file = crate::api_mail::load_mail_file_for_write(&mail_path)
        .map_err(|e| ApiError::internal(format!("mail.json could not be read for welcome test send: {e}")))?;
    file.schema = crate::api_mail::MAIL_SCHEMA_V2;
    let max_id = file.mails.iter().map(|m| m.mail_id).max().unwrap_or(999);
    let next_id = file.next_id.max(1000).max(max_id + 1);
    let mail_id = next_id;
    file.next_id = next_id + 1;
    file.mails.push(AdminMail {
        mail_id,
        account: req.account.clone(),
        subject: test_subject.clone(),
        body: tpl.body.clone(),
        sender: sender.clone(),
        attachments: tpl.attachments.clone(),
        created_at_ms: now,
        expires_at_ms: None,
        created_by: auth.username.clone(),
        batch_id: batch_id.clone(),
        recipient_snapshot: None,
    });
    st.store.write_json(&mail_path, &file)?;
    if let Some(obj) = hist.as_object_mut() {
        obj.insert("schema".into(), json!(1));
        let arr = obj
            .entry("deliveries".to_string())
            .or_insert_with(|| json!([]));
        if let Some(list) = arr.as_array_mut() {
            list.push(json!({
                "mail_id": mail_id,
                "account": req.account,
                "mode": "test",
                "test": true,
                "batch_id": batch_id,
                "source": source_label,
                "sender": sender,
                "subject": test_subject,
                "original_subject": tpl.subject,
                "body_preview": tpl.body.chars().take(160).collect::<String>(),
                "attachments_resolved": resolved,
                "warnings": warnings,
                "created_at_ms": now,
                "created_by": auth.username,
                "distinguishable_by": "[Test] subject prefix and welcome_test_ batch id",
            }));
        }
    }
    st.store.write_json(&hist_path, &hist)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_test",
        &format!("account:{}", req.account),
        "ok",
        &format!("test welcome mail sent mail_id={mail_id} batch={batch_id} source={source_label}"),
    );
    let notify_st = st.clone();
    let notify_account = req.account.clone();
    let _ = tokio::task::spawn_blocking(move || {
        crate::api_mail::notify_game_server_mail(&notify_st, &[notify_account]);
    })
    .await;
    Ok(Json(json!({
        "ok": true,
        "test": true,
        "mail_id": mail_id,
        "batch_id": batch_id,
        "subject": test_subject,
        "attachments_resolved": resolved,
        "warnings": warnings,
        "note": "Test mail is written through the normal admin mail queue with a [Test] prefix and welcome_test_ batch id; it never creates an automatic registration entitlement.",
    })))
}

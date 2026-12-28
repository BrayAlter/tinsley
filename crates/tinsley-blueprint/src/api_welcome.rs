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
    protected: &std::collections::HashSet<String>,
    db_owned_chars: Option<&std::collections::HashSet<u64>>,
) -> ApiResult<(Vec<Value>, Vec<String>, Vec<String>)> {
    let mut resolved = Vec::new();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    if attachments.len() > 20 {
        errors.push("at most 20 attachments are supported".into());
        return Ok((resolved, warnings, errors));
    }
    let cat = load_entities(&st.cfg);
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
        let check = validate_reward_item(&cat, &a.item_id, a.count, &exp, protected);
        if cat.raw(&a.item_id).is_none() {
            errors.push(format!(
                "attachment item {} does not exist in the canonical catalog",
                a.item_id
            ));
            continue;
        }
        errors.extend(check.errors.iter().cloned());
        warnings.extend(check.warnings.iter().cloned());
        if st.db.is_some() {
            // Database mode verifies ownership through game.v_player_roster
            // (migration 0006) when the caller looked it up; fail closed if the
            // ownership set is unavailable instead of weakening protection.
            if let (Some(cid), Some(acct)) = (check.character_id.as_deref(), account_for_ownership) {
                if let Ok(cid_num) = cid.parse::<u64>() {
                    if let Some(owned) = db_owned_chars {
                        if owned.contains(&cid_num) {
                            errors.push(format!(
                                "recipient '{acct}' already owns character {cid} ({}); duplicate character dispatch is refused",
                                check.display_name
                            ));
                        }
                    } else {
                        errors.push(format!(
                            "attachment item {} is a character acquisition; character ownership could not be verified in database mode and is refused",
                            a.item_id
                        ));
                    }
                }
            }
        } else if let (Some(cid), Some(acct)) = (check.character_id.as_deref(), account_for_ownership) {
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

/// Stable admin-facing explanation of Welcome Mail delivery/claim semantics.
/// Included in every Welcome state response (file and database mode) so the
/// immutable registration-time snapshot behavior is explicit to operators.
fn delivery_semantics() -> Value {
    json!({
        "summary": "Welcome Mail is delivered once when an account is registered, as an immutable snapshot of the template revision active at that moment.",
        "registration_snapshot": "Registration copies the active revision's sender, subject, body and attachments into game.welcome_deliveries (mode='automatic'). That row is the entitlement; later template edits never rewrite it.",
        "active_changes_scope": "Publishing, activating, enabling or disabling a template revision affects only accounts registered after the change. It never edits, re-sends or supplements an existing account's Welcome mail.",
        "empty_snapshot_no_backfill": "A delivery snapshot with zero attachments stays empty forever. If an account registered while the active revision had no attachments, activating a later revision with attachments does NOT backfill that existing entitlement; only newly registered accounts receive the new revision's attachments.",
        "claim_semantics": "The game server owns mailbox state. Claiming a Welcome mail grants its snapshotted attachments exactly once; repeat claims are idempotent no-ops and never grant extra items, wallet or characters. game.welcome_deliveries.claimed_at is stamped once for statistics.",
        "test_delivery": "Test sends create distinguishable [Test] mail rows and never create or modify an automatic registration entitlement.",
        "authority_boundary": "Blueprint configures template revisions and exposes read-only statistics; automatic entitlement creation, attachment grants and mailbox claim/read/delete are server-owned.",
        "immutable_delivery_fields": ["mail_id", "account_id", "entitlement_key", "mode", "template_revision", "sender", "subject", "body", "attachments"],
        "mutable_delivery_fields": ["delivered_at", "claimed_at"],
    })
}

fn revision_with_count(rev: &WelcomeRevision) -> Value {
    json!({
        "revision": rev.revision,
        "template": rev.template,
        "attachment_count": rev.template.attachments.len(),
        "activated_at_ms": rev.activated_at_ms,
        "activated_by": rev.activated_by,
    })
}

/// Attach computed snapshot metadata to a file-ledger delivery entry without
/// altering the stored ledger row.
fn enrich_delivery_entry(d: &Value) -> Value {
    let mut out = d.clone();
    if let Some(obj) = out.as_object_mut() {
        if !obj.contains_key("template_revision") {
            obj.insert("template_revision".into(), Value::Null);
        }
        let count = obj
            .get("attachments")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .or_else(|| {
                obj.get("attachments_resolved")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
            });
        if let Some(c) = count {
            obj.insert("attachment_count".into(), json!(c));
        } else if !obj.contains_key("attachment_count") {
            obj.insert("attachment_count".into(), Value::Null);
        }
    }
    out
}

fn state_value(
    st: &AppState,
    doc: WelcomeDoc,
    automatic: Vec<Value>,
    tests: Vec<Value>,
) -> ApiResult<Value> {
    let automatic: Vec<Value> = automatic.iter().map(enrich_delivery_entry).collect();
    let tests: Vec<Value> = tests.iter().map(enrich_delivery_entry).collect();
    let auto_delivered = automatic.len();
    let auto_claimed = automatic
        .iter()
        .filter(|d| {
            d.get("claimed_at_ms")
                .map(|x| !x.is_null())
                .unwrap_or(false)
        })
        .count();
    let active_revision = doc.active.as_ref().map(|r| r.revision);
    let active_attachment_count = doc
        .active
        .as_ref()
        .map(|r| r.template.attachments.len())
        .unwrap_or(0);
    let revisions: Vec<Value> = doc.revisions.iter().map(revision_with_count).collect();
    let active = doc.active.as_ref().map(revision_with_count);
    let stats = json!({
        "automatic_delivered": auto_delivered,
        "automatic_claimed": auto_claimed,
        "automatic_unclaimed": auto_delivered.saturating_sub(auto_claimed),
        "test_delivered": tests.len(),
        "active_template_revision": active_revision,
        "active_attachment_count": active_attachment_count,
        "snapshot_metadata_available": true,
        "automatic": automatic,
        "tests": tests,
    });
    Ok(json!({
        "schema": doc.schema,
        "enabled": doc.enabled,
        "active": active,
        "draft": doc.draft,
        "revisions": revisions,
        "next_revision": doc.next_revision,
        "updated_at_ms": doc.updated_at_ms,
        "updated_by": doc.updated_by,
        "stats": stats,
        "delivery_semantics": delivery_semantics(),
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
    if st.db.is_some() {
        return Ok(Json(db_welcome_state(&st).await?));
    }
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
    let protected = crate::api_rewards::protected_item_ids_for_state(&st).await?;
    let (resolved, warnings, aerrors) =
        validate_attachments(&st, &req.attachments, None, &protected, None)?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "welcome template validation failed: {}",
            errors.join("; ")
        )));
    }
    if let Some(rt) = &st.db {
        let tpl = WelcomeTemplateBody {
            sender: req.sender.trim().to_string(),
            subject: req.subject.trim().to_string(),
            body: req.body.clone(),
            attachments: req.attachments.clone(),
        };
        rt.set_welcome_draft(json!(tpl), &auth.username);
        st.store.append_audit(
            &auth.username,
            &auth.role_str,
            "mail.welcome_draft",
            "welcome-mail",
            "ok",
            &format!(
                "draft saved in database mode (process-local) with {} attachment(s)",
                req.attachments.len()
            ),
        );
        return Ok(Json(json!({
            "ok": true,
            "state": db_welcome_state(&st).await?,
            "preview": {"attachments_resolved": resolved, "warnings": warnings},
            "database_mode": true,
        })));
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
    if st.db.is_some() {
        return db_activate(&st, &auth).await;
    }
    let protected = crate::api_rewards::protected_item_ids_for_state(&st).await?;
    let _g = st.store.lock();
    validate_state_files(&st)?;
    let mut doc = load_doc(&st)?;
    let Some(draft) = doc.draft.clone() else {
        return Err(ApiError::bad_request("no welcome mail draft to activate"));
    };
    let mut errors = validate_subject_body(&draft.sender, &draft.subject, &draft.body);
    let (_resolved, _warnings, aerrors) =
        validate_attachments(&st, &draft.attachments, None, &protected, None)?;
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
    if st.db.is_some() {
        return db_disable(&st, &auth).await;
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
    if st.db.is_some() {
        return db_enable(&st, &auth).await;
    }
    let protected = crate::api_rewards::protected_item_ids_for_state(&st).await?;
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
    let (_resolved, _warnings, aerrors) = validate_attachments(
        &st,
        &active.template.attachments,
        None,
        &protected,
        None,
    )?;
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

fn map_welcome_store_err(e: tinsley_store::StoreError, action: &str) -> ApiError {
    match e {
        tinsley_store::StoreError::Conflict(m) => {
            ApiError::bad_request(format!("{action}: {m}"))
        }
        tinsley_store::StoreError::NotFound => {
            ApiError::bad_request(format!("{action}: active template revision not found"))
        }
        tinsley_store::StoreError::Unauthorized(_) => {
            ApiError::forbidden(format!("{action}: actor is required"))
        }
        tinsley_store::StoreError::Config(m) => {
            ApiError::bad_request(format!("{action}: {m}"))
        }
        tinsley_store::StoreError::Database(_) => {
            ApiError::internal(format!("{action}: database operation failed"))
        }
        other => ApiError::internal(format!("{action}: {other}")),
    }
}

fn store_template_from_body(body: &WelcomeTemplateBody) -> tinsley_store::WelcomeTemplate {
    let sender = if body.sender.trim().is_empty() {
        "Sparrow Post".to_string()
    } else {
        body.sender.trim().to_string()
    };
    let attachments: Vec<Value> = body
        .attachments
        .iter()
        .filter_map(|a| serde_json::to_value(a).ok())
        .collect();
    tinsley_store::WelcomeTemplate {
        sender,
        subject: body.subject.trim().to_string(),
        body: body.body.clone(),
        attachments,
    }
}

fn body_from_store_template(tpl: &tinsley_store::WelcomeTemplate) -> ApiResult<WelcomeTemplateBody> {
    let attachments_value = serde_json::to_value(&tpl.attachments).unwrap_or_else(|_| json!([]));
    let attachments: Vec<MailAttachment> = serde_json::from_value(attachments_value)
        .map_err(|_| ApiError::internal("welcome template attachments in the database are corrupt"))?;
    Ok(WelcomeTemplateBody {
        sender: tpl.sender.clone(),
        subject: tpl.subject.clone(),
        body: tpl.body.clone(),
        attachments,
    })
}

async fn db_revisions(rt: &crate::db::DbRuntime) -> ApiResult<Vec<WelcomeRevision>> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT revision, template, created_by, created_at \
         FROM admin.welcome_template_revisions ORDER BY revision ASC LIMIT 500",
    )
    .fetch_all(rt.pool())
    .await
    .map_err(|_| ApiError::internal("welcome revision database read failed"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let revision: i64 = row
            .try_get("revision")
            .map_err(|_| ApiError::internal("welcome revision decode failed"))?;
        let template_value: Value = row
            .try_get("template")
            .map_err(|_| ApiError::internal("welcome revision decode failed"))?;
        let created_by: String = row
            .try_get("created_by")
            .map_err(|_| ApiError::internal("welcome revision decode failed"))?;
        let created_at: chrono::DateTime<chrono::Utc> = row
            .try_get("created_at")
            .map_err(|_| ApiError::internal("welcome revision decode failed"))?;
        let stored: tinsley_store::WelcomeTemplate = serde_json::from_value(template_value)
            .map_err(|_| ApiError::internal("welcome template revision is corrupt"))?;
        let body = body_from_store_template(&stored)?;
        out.push(WelcomeRevision {
            revision: revision as u64,
            template: body,
            activated_at_ms: crate::db::ts_ms(created_at),
            activated_by: created_by,
        });
    }
    Ok(out)
}

async fn db_welcome_stats(
    rt: &crate::db::DbRuntime,
    active_revision: Option<i64>,
    active_attachment_count: usize,
) -> ApiResult<Value> {
    use sqlx::Row;
    let automatic_total: i64 = sqlx::query_scalar(
        "SELECT count(d.mail_id) FROM game.welcome_deliveries d WHERE d.mode = 'automatic'",
    )
    .fetch_one(rt.pool())
    .await
    .map_err(|_| ApiError::internal("welcome statistics query failed"))?;
    let test_total: i64 = sqlx::query_scalar(
        "SELECT count(d.mail_id) FROM game.welcome_deliveries d WHERE d.mode = 'test'",
    )
    .fetch_one(rt.pool())
    .await
    .map_err(|_| ApiError::internal("welcome statistics query failed"))?;
    let automatic_claimed: i64 = sqlx::query_scalar(
        "SELECT count(d.mail_id) FROM game.welcome_deliveries d \
         JOIN game.account_mail m ON m.account_id = d.account_id AND m.mail_id = d.mail_id \
         WHERE d.mode = 'automatic' AND m.claimed_at IS NOT NULL",
    )
    .fetch_one(rt.pool())
    .await
    .map_err(|_| ApiError::internal("welcome statistics query failed"))?;
    let rows = sqlx::query(
        "SELECT d.mail_id, d.account_id::text AS account_id, a.username_display, \
                d.entitlement_key, d.mode, d.expires_at, \
                m.delivered_at, m.claimed_at, m.read_at, m.deleted_at \
         FROM game.welcome_deliveries d \
         LEFT JOIN game.v_account_summary a ON a.account_id = d.account_id \
         LEFT JOIN game.account_mail m ON m.account_id = d.account_id AND m.mail_id = d.mail_id \
         ORDER BY d.mail_id DESC LIMIT 500",
    )
    .fetch_all(rt.pool())
    .await
    .map_err(|_| ApiError::internal("welcome ledger query failed"))?;
    let mut automatic = Vec::new();
    let mut tests = Vec::new();
    for row in &rows {
        let mode: String = row.try_get("mode").unwrap_or_default();
        let mail_id: i64 = row.try_get("mail_id").unwrap_or(0);
        let delivered_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("delivered_at").ok().flatten();
        let claimed_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("claimed_at").ok().flatten();
        let expires_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("expires_at").ok().flatten();
        let entry = json!({
            "mail_id": mail_id,
            "account_id": row.try_get::<String, _>("account_id").unwrap_or_default(),
            "account": row.try_get::<Option<String>, _>("username_display").ok().flatten(),
            "entitlement_key": row.try_get::<String, _>("entitlement_key").unwrap_or_default(),
            "mode": mode,
            "template_revision": Value::Null,
            "attachment_count": Value::Null,
            "snapshot_metadata_available": false,
            "delivered_at_ms": delivered_at.map(crate::db::ts_ms),
            "claimed_at_ms": claimed_at.map(crate::db::ts_ms),
            "expires_at_ms": expires_at.map(crate::db::ts_ms),
        });
        if mode == "automatic" {
            automatic.push(entry);
        } else if mode == "test" {
            tests.push(entry);
        }
    }
    Ok(json!({
        "automatic_delivered": automatic_total,
        "automatic_claimed": automatic_claimed,
        "automatic_unclaimed": automatic_total.saturating_sub(automatic_claimed),
        "test_delivered": test_total,
        "active_template_revision": active_revision,
        "active_attachment_count": active_attachment_count,
        "snapshot_metadata_available": false,
        "snapshot_metadata_note": "Blueprint's read-only column grant on game.welcome_deliveries exposes entitlement_key/mode/expires_at and mailbox timestamps only, so per-delivery template_revision/attachment_count are not readable in database mode without a least-privilege view/grant migration (out of scope here); they are returned as null. The immutable values remain authoritative in game.welcome_deliveries, and active revision/attachment_count are shown from admin.welcome_template_revisions.",
        "automatic": automatic,
        "tests": tests,
        "ledger_source": "game.welcome_deliveries LEFT JOIN game.account_mail (latest 500 per list)",
    }))
}

async fn db_welcome_state(st: &Arc<AppState>) -> ApiResult<Value> {
    let rt = st.db.as_ref().expect("db mode");
    let active_state = rt
        .store
        .get_welcome_active()
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome active state read"))?;
    let revisions = db_revisions(rt).await?;
    let active_rev = active_state
        .active_revision
        .and_then(|r| revisions.iter().find(|x| x.revision == r as u64).cloned());
    let active_attachment_count = active_rev
        .as_ref()
        .map(|r| r.template.attachments.len())
        .unwrap_or(0);
    let revisions: Vec<Value> = revisions.iter().map(revision_with_count).collect();
    let active = active_rev.as_ref().map(revision_with_count);
    let max_rev = revisions
        .iter()
        .filter_map(|r| r.get("revision").and_then(|v| v.as_u64()))
        .max()
        .unwrap_or(0);
    let next_revision = max_rev + 1;
    let draft = rt.get_welcome_draft();
    let draft_value = draft
        .as_ref()
        .map(|d| d.template.clone())
        .unwrap_or(Value::Null);
    let updated_at_ms = active_state
        .updated_at
        .map(crate::db::ts_ms)
        .or_else(|| draft.as_ref().map(|d| d.updated_at_ms))
        .unwrap_or(0);
    let updated_by = active_state
        .updated_by
        .clone()
        .or_else(|| draft.as_ref().map(|d| d.updated_by.clone()))
        .unwrap_or_default();
    let stats = db_welcome_stats(
        rt,
        active_state.active_revision,
        active_attachment_count,
    )
    .await?;
    let audit = audit_recent(st, 30);
    Ok(json!({
        "schema": 1,
        "enabled": active_state.enabled,
        "active": active,
        "active_revision": active_state.active_revision,
        "draft": draft_value,
        "revisions": revisions,
        "next_revision": next_revision,
        "updated_at_ms": updated_at_ms,
        "updated_by": updated_by,
        "stats": stats,
        "delivery_semantics": delivery_semantics(),
        "audit": audit,
        "database_mode": true,
        "persistence": {
            "mode": "database",
            "template_table": "admin.welcome_template_revisions",
            "active_table": "admin.welcome_active",
            "ledger_table": "game.welcome_deliveries",
            "draft_boundary": "draft is process-local in database mode until activation publishes an immutable revision; no local welcome_mail.json is written",
            "atomicity": "template publish/activate uses tinsley-store transactions; server registration/reconnect owns automatic delivery and claim timestamps",
            "delivery_claim_boundary": "Blueprint configures the template and can issue distinguishable test mail rows; automatic delivery snapshot/entitlement creation and mailbox claim/read/delete state are server-owned (game.welcome_deliveries/game.account_mail).",
        },
    }))
}

async fn db_activate(st: &Arc<AppState>, auth: &AuthUser) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let Some(draft) = rt.get_welcome_draft() else {
        return Err(ApiError::bad_request("no welcome mail draft to activate"));
    };
    let body: WelcomeTemplateBody = serde_json::from_value(draft.template)
        .map_err(|_| ApiError::internal("welcome draft is corrupt"))?;
    let protected = crate::api_rewards::protected_item_ids_for_state(st).await?;
    let mut errors = validate_subject_body(&body.sender, &body.subject, &body.body);
    let (_resolved, _warnings, aerrors) =
        validate_attachments(st, &body.attachments, None, &protected, None)?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "welcome template validation failed: {}",
            errors.join("; ")
        )));
    }
    let template = store_template_from_body(&body);
    let rev = rt
        .store
        .publish_welcome_template(&template, &auth.username)
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome template publish"))?;
    rt.store
        .set_welcome_active(Some(rev.revision), true, &auth.username)
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome template activate"))?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_activate",
        "welcome-mail",
        "ok",
        &format!(
            "revision {} published and activated in admin.welcome_template_revisions/admin.welcome_active",
            rev.revision
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "state": db_welcome_state(st).await?,
        "database_mode": true,
    })))
}

async fn db_disable(st: &Arc<AppState>, auth: &AuthUser) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let active = rt
        .store
        .get_welcome_active()
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome active state read"))?;
    if !active.enabled {
        return Err(ApiError::bad_request("welcome mail is already disabled"));
    }
    rt.store
        .disable_welcome(&auth.username)
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome disable"))?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_disable",
        "welcome-mail",
        "ok",
        "automatic welcome mail disabled in admin.welcome_active; previously delivered mail preserved",
    );
    Ok(Json(json!({
        "ok": true,
        "state": db_welcome_state(st).await?,
        "database_mode": true,
    })))
}

async fn db_enable(st: &Arc<AppState>, auth: &AuthUser) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let active = rt
        .store
        .get_welcome_active()
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome active state read"))?;
    let Some(rev) = active.active_revision else {
        return Err(ApiError::bad_request(
            "activate a welcome mail revision before enabling",
        ));
    };
    let stored = rt
        .store
        .get_welcome_template(rev)
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome template read"))?;
    let body = body_from_store_template(&stored.template)?;
    let protected = crate::api_rewards::protected_item_ids_for_state(st).await?;
    let mut errors = validate_subject_body(&body.sender, &body.subject, &body.body);
    let (_resolved, _warnings, aerrors) =
        validate_attachments(st, &body.attachments, None, &protected, None)?;
    errors.extend(aerrors);
    if !errors.is_empty() {
        return Err(ApiError::bad_request(format!(
            "active welcome template is invalid: {}",
            errors.join("; ")
        )));
    }
    rt.store
        .set_welcome_active(Some(rev), true, &auth.username)
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome enable"))?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_enable",
        "welcome-mail",
        "ok",
        &format!("automatic welcome mail enabled for active revision {rev}"),
    );
    Ok(Json(json!({
        "ok": true,
        "state": db_welcome_state(st).await?,
        "database_mode": true,
    })))
}

async fn db_test_send(
    st: &Arc<AppState>,
    auth: &AuthUser,
    req: &TestReq,
) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let Some((account_id, account_row)) = crate::db::find_account(rt.pool(), &req.account).await?
    else {
        return Err(ApiError::bad_request(format!(
            "tester account '{}' was not found in the database",
            req.account
        )));
    };
    let account_label = account_row
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or(&req.account)
        .to_string();
    let active_state = rt
        .store
        .get_welcome_active()
        .await
        .map_err(|e| map_welcome_store_err(e, "welcome active state read"))?;
    let revisions = db_revisions(rt).await?;
    let next_revision = revisions.iter().map(|r| r.revision).max().unwrap_or(0) + 1;
    let source = req.source.as_deref().unwrap_or("");
    let (source_label, tpl) = if source == "active" {
        let Some(rev) = active_state.active_revision else {
            return Err(ApiError::bad_request("no active welcome template to test"));
        };
        let stored = rt
            .store
            .get_welcome_template(rev)
            .await
            .map_err(|e| map_welcome_store_err(e, "welcome template read"))?;
        (format!("active:r{rev}"), body_from_store_template(&stored.template)?)
    } else if let Some(draft) = rt.get_welcome_draft() {
        let body: WelcomeTemplateBody = serde_json::from_value(draft.template)
            .map_err(|_| ApiError::internal("welcome draft is corrupt"))?;
        (format!("draft:r{next_revision}"), body)
    } else if let Some(rev) = active_state.active_revision {
        let stored = rt
            .store
            .get_welcome_template(rev)
            .await
            .map_err(|e| map_welcome_store_err(e, "welcome template read"))?;
        (format!("active:r{rev}"), body_from_store_template(&stored.template)?)
    } else {
        return Err(ApiError::bad_request(
            "no welcome template draft or active revision",
        ));
    };
    let protected = crate::api_rewards::protected_item_ids_for_state(st).await?;
    let mut errors = validate_subject_body(&tpl.sender, &tpl.subject, &tpl.body);
    let owned_chars = if let Some(rt) = &st.db {
        let map = crate::db::roster_characters(rt.pool(), &[account_label.clone()]).await?;
        Some(
            map.get(&account_label.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default(),
        )
    } else {
        None
    };
    let (resolved, warnings, aerrors) = validate_attachments(
        st,
        &tpl.attachments,
        Some(&account_label),
        &protected,
        owned_chars.as_ref(),
    )?;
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
    let attachments_json = serde_json::to_value(&tpl.attachments).map_err(ApiError::from)?;
    let mut tx = rt
        .store
        .begin()
        .await
        .map_err(|_| ApiError::internal("welcome test mail transaction failed"))?;
    sqlx::query(
        "INSERT INTO admin.mail_batches (batch_id, created_by, mode, note) \
         VALUES ($1, $2, 'welcome_test', $3)",
    )
    .bind(&batch_id)
    .bind(&auth.username)
    .bind(format!("Welcome test mail source={source_label}"))
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("welcome test batch insert failed"))?;
    // expires_at is NOT NULL bigint in admin.mail_messages; i64::MAX is the
    // database-mode sentinel for "no expiry" (documented).
    let mail_id: i64 = sqlx::query_scalar(
        "INSERT INTO admin.mail_messages \
         (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING mail_id",
    )
    .bind(&batch_id)
    .bind(&sender)
    .bind(&test_subject)
    .bind(&tpl.body)
    .bind(&attachments_json)
    .bind(now)
    .bind(i64::MAX)
    .bind(&auth.username)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("welcome test message insert failed"))?;
    sqlx::query(
        "INSERT INTO admin.mail_recipients (mail_id, account_id, account_label, delivered_at) \
         VALUES ($1, $2, $3, NULL)",
    )
    .bind(mail_id)
    .bind(account_id)
    .bind(&account_label)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("welcome test recipient insert failed"))?;
    crate::db::admin_audit_in_tx(
        &mut tx,
        &auth.username,
        &auth.role_str,
        "mail.welcome_test",
        Some(&format!("account:{account_label}")),
        json!({
            "mail_id": mail_id,
            "batch_id": batch_id,
            "source": source_label,
            "mode": "test",
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("welcome test mail commit failed"))?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "mail.welcome_test",
        &format!("account:{account_label}"),
        "ok",
        &format!(
            "test welcome mail written to admin.mail_* mail_id={mail_id} batch={batch_id} source={source_label}"
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "test": true,
        "database_mode": true,
        "mail_id": mail_id,
        "batch_id": batch_id,
        "subject": test_subject,
        "attachments_resolved": resolved,
        "warnings": warnings,
        "note": "Test mail is written to admin.mail_batches/mail_messages/mail_recipients with a [Test] prefix and welcome_test_ batch id; it never creates an automatic registration entitlement. Server DB-mode delivery/claim remains server-owned.",
    })))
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
    if st.db.is_some() {
        return db_test_send(&st, &auth, &req).await;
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
    let protected = crate::api_rewards::protected_item_ids_for_state(&st).await?;
    let mut errors = validate_subject_body(&tpl.sender, &tpl.subject, &tpl.body);
    let (resolved, warnings, aerrors) =
        validate_attachments(&st, &tpl.attachments, Some(&req.account), &protected, None)?;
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

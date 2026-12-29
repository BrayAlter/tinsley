//! Account, credential, registration, invite, service-client and enrollment
//! commands. Every multi-row operation runs in one explicit transaction; a
//! dropped `Transaction` rolls the whole operation back, leaving no partial
//! account, credential, invitation use or Welcome entitlement.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::postgres::PgRow;
use sqlx::Row;
use uuid::Uuid;

use crate::audit::audit_append;
use crate::error::StoreError;
use crate::id::{AccountId, Revision};
use crate::password::{hash_password, validate_password};
use crate::store::Store;
use crate::tokens::{
    hash_token, random_token, sha256_hex, ENROLLMENT_TOKEN_PREFIX, INVITE_TOKEN_PREFIX,
    SERVICE_TOKEN_PREFIX,
};
use crate::username::{display_name_for, normalize_username};
use crate::welcome::{RegistrationPolicy, WelcomeTemplate};

// ---------------------------------------------------------------------------
// protected-account mutation gate
// ---------------------------------------------------------------------------

/// Installation-specific protected-account configuration.
///
/// Protected owner identity is never hardcoded in source. The list is supplied
/// at runtime through `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS` as a non-empty,
/// comma-separated list of canonical UUIDs. Missing, empty, malformed or
/// duplicate values put the configuration into an error state; every
/// administrative/credential account mutation then fails closed instead of
/// silently running without owner protection.
pub const PROTECTED_ACCOUNT_IDS_ENV: &str = "TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS";
const PROTECTED_ACCOUNT_ERR_PREFIX: &str = "protected_account:";
const PROTECTED_ACCOUNT_CONFIG_ERR_PREFIX: &str = "protected_account_config:";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtectedAccountsConfig {
    ids: Vec<String>,
    error: Option<String>,
}

impl ProtectedAccountsConfig {
    /// Parse and validate raw environment input. Never echoes the raw value in
    /// the error so arbitrary process environment content is not logged.
    pub fn from_raw(raw: Option<&str>) -> Self {
        match parse_protected_account_ids(raw) {
            Ok(ids) => Self { ids, error: None },
            Err(error) => Self {
                ids: Vec::new(),
                error: Some(error),
            },
        }
    }

    /// Read the process environment (`TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS`).
    pub fn from_env() -> Self {
        let raw = std::env::var(PROTECTED_ACCOUNT_IDS_ENV).ok();
        Self::from_raw(raw.as_deref())
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// True only when a valid non-empty protected-account list is configured.
    pub fn is_valid(&self) -> bool {
        self.error.is_none() && !self.ids.is_empty()
    }

    pub fn contains(&self, account_id: AccountId) -> bool {
        if !self.is_valid() {
            return false;
        }
        let id = account_id.to_string().to_ascii_lowercase();
        !id.is_empty() && self.ids.iter().any(|p| p == &id)
    }
}

fn is_canonical_uuid(value: &str) -> bool {
    if value.len() != 36 {
        return false;
    }
    value.char_indices().all(|(idx, ch)| match idx {
        8 | 13 | 18 | 23 => ch == '-',
        _ => ch.is_ascii_hexdigit(),
    })
}

fn parse_protected_account_ids(raw: Option<&str>) -> Result<Vec<String>, String> {
    let raw = raw.ok_or_else(|| {
        format!(
            "{PROTECTED_ACCOUNT_IDS_ENV} is not configured; set it to a comma-separated list of canonical protected account UUIDs; administrative account mutations fail closed"
        )
    })?;
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(format!(
            "{PROTECTED_ACCOUNT_IDS_ENV} is empty; set it to a comma-separated list of canonical protected account UUIDs; administrative account mutations fail closed"
        ));
    }
    if raw.len() > 4096 {
        return Err(format!(
            "{PROTECTED_ACCOUNT_IDS_ENV} is malformed (value too long); administrative account mutations fail closed"
        ));
    }
    let mut ids: Vec<String> = Vec::new();
    for (index, part) in raw.split(',').enumerate() {
        let value = part.trim().to_ascii_lowercase();
        if value.is_empty() {
            return Err(format!(
                "{PROTECTED_ACCOUNT_IDS_ENV} is malformed (entry {} is empty); expected a comma-separated list of canonical UUIDs; administrative account mutations fail closed",
                index + 1
            ));
        }
        if !is_canonical_uuid(&value) {
            return Err(format!(
                "{PROTECTED_ACCOUNT_IDS_ENV} is malformed (entry {} is not a canonical UUID); administrative account mutations fail closed",
                index + 1
            ));
        }
        if ids.contains(&value) {
            return Err(format!(
                "{PROTECTED_ACCOUNT_IDS_ENV} is malformed (entry {} duplicates an earlier UUID); administrative account mutations fail closed",
                index + 1
            ));
        }
        ids.push(value);
    }
    if ids.is_empty() {
        return Err(format!(
            "{PROTECTED_ACCOUNT_IDS_ENV} is empty; administrative account mutations fail closed"
        ));
    }
    Ok(ids)
}

/// Refuse an administrative/credential mutation targeting `account_id` before
/// any state or audit write. Missing/malformed/duplicate configuration fails
/// closed for every account. Ordinary accounts continue to be administrable.
fn protect_account_mutation(account_id: AccountId) -> Result<(), StoreError> {
    let cfg = ProtectedAccountsConfig::from_env();
    if let Some(error) = cfg.error() {
        return Err(StoreError::Config(format!(
            "{PROTECTED_ACCOUNT_CONFIG_ERR_PREFIX} {error}"
        )));
    }
    if !cfg.is_valid() {
        return Err(StoreError::Config(format!(
            "{PROTECTED_ACCOUNT_CONFIG_ERR_PREFIX} {PROTECTED_ACCOUNT_IDS_ENV} is not valid; administrative account mutations fail closed"
        )));
    }
    if cfg.contains(account_id) {
        return Err(StoreError::Unauthorized(format!(
            "{PROTECTED_ACCOUNT_ERR_PREFIX} account is protected from administrative mutation"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// role_id: protocol-compatible deterministic 10-digit id
// ---------------------------------------------------------------------------

/// Reproduce the legacy server's `role_id_for` (FNV-1a 64-bit of the legacy
/// account key, mapped to `1_000_000_000..4_000_000_000`). Existing/imported
/// accounts pass their legacy key; new accounts use `username_norm`.
pub fn role_id_for(legacy_key: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in legacy_key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (1_000_000_000 + (h % 3_000_000_000)) as i64
}

// ---------------------------------------------------------------------------
// shared account types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    Invited,
    Active,
    Suspended,
    Disabled,
    Deleted,
}

impl AccountStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountStatus::Invited => "invited",
            AccountStatus::Active => "active",
            AccountStatus::Suspended => "suspended",
            AccountStatus::Disabled => "disabled",
            AccountStatus::Deleted => "deleted",
        }
    }

    pub fn parse(s: &str) -> Result<Self, StoreError> {
        match s {
            "invited" => Ok(AccountStatus::Invited),
            "active" => Ok(AccountStatus::Active),
            "suspended" => Ok(AccountStatus::Suspended),
            "disabled" => Ok(AccountStatus::Disabled),
            "deleted" => Ok(AccountStatus::Deleted),
            other => Err(StoreError::Config(format!(
                "unknown account status stored: {other}"
            ))),
        }
    }
}

/// Public account summary. Never contains hash material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSummary {
    pub account_id: AccountId,
    pub username_norm: String,
    pub username_display: String,
    pub role_id: i64,
    pub status: AccountStatus,
    pub state_rev: Revision,
    pub existing_account: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// True when an unexpired active lease exists (via `ops.v_online_sessions`).
    pub active_session: bool,
}

const ACCOUNT_SUMMARY_SELECT: &str = "SELECT a.account_id, a.username_norm, a.username_display, \
    a.role_id, a.status, a.state_rev, a.existing_account, a.created_at, a.updated_at, \
    EXISTS (SELECT 1 FROM ops.v_online_sessions o WHERE o.account_id = a.account_id) AS online \
    FROM game.accounts a";

fn account_summary_from_row(row: &PgRow) -> Result<AccountSummary, StoreError> {
    let status: String = row.try_get("status")?;
    Ok(AccountSummary {
        account_id: row.try_get("account_id")?,
        username_norm: row.try_get("username_norm")?,
        username_display: row.try_get("username_display")?,
        role_id: row.try_get("role_id")?,
        status: AccountStatus::parse(&status)?,
        state_rev: row.try_get("state_rev")?,
        existing_account: row.try_get("existing_account")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        active_session: row.try_get("online")?,
    })
}

// ---------------------------------------------------------------------------
// registration
// ---------------------------------------------------------------------------

/// Explicit registration request (registration never happens at login).
#[derive(Debug, Clone)]
pub struct RegisterAccountRequest {
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
    pub invite_code: Option<String>,
    /// Registration policy requested by the caller (validated against
    /// `access.registration_settings` inside the transaction).
    pub policy: RegistrationPolicy,
    /// Actor label, e.g. the operator id or service client id. Required
    /// (non-empty) for `OperatorOnly`.
    pub actor: String,
    pub idempotency_key: Option<String>,
    /// Imported/existing accounts never receive the automatic Welcome.
    pub existing_account: bool,
}

/// Immutable Welcome snapshot created at registration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WelcomeSnapshot {
    pub mail_id: i64,
    pub entitlement_key: String,
    pub template_revision: i64,
    pub sender: String,
    pub subject: String,
    pub body: String,
    pub attachments: Value,
    pub delivered_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegisterAccountResponse {
    pub account_id: AccountId,
    pub role_id: i64,
    pub username_norm: String,
    pub username_display: String,
    pub status: AccountStatus,
    pub state_rev: Revision,
    pub existing_account: bool,
    pub welcome: Option<WelcomeSnapshot>,
    pub idempotent_replay: bool,
}

const REGISTER_IDEM_SCOPE: &str = "account.register";
const REGISTER_IDEM_TTL_HOURS: i32 = 24;

fn register_request_hash(
    username_norm: &str,
    username_display: &str,
    policy: RegistrationPolicy,
    actor: &str,
    invite_hash: Option<&str>,
    existing_account: bool,
    password_digest: &str,
) -> String {
    let canonical = format!(
        "tinsley.register.v1\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        username_norm,
        username_display,
        policy.as_str(),
        actor,
        invite_hash.unwrap_or(""),
        existing_account,
        password_digest
    );
    sha256_hex(canonical.as_bytes())
}

impl Store {
    /// Register a new account with an Argon2id credential, initial progress row,
    /// optional automatic Welcome entitlement, audit row and idempotency record
    /// in one transaction.
    pub async fn register_account(
        &self,
        req: &RegisterAccountRequest,
    ) -> Result<RegisterAccountResponse, StoreError> {
        // --- validation and password hashing happen before the transaction ---
        let username_norm = normalize_username(&req.username)?;
        let username_display = display_name_for(&req.username, req.display_name.as_deref())?;
        validate_password(&req.password, &username_norm)?;
        let actor = req.actor.trim().to_string();
        if req.policy == RegistrationPolicy::OperatorOnly && actor.is_empty() {
            return Err(StoreError::Unauthorized(
                "operator_only registration requires a non-empty actor".into(),
            ));
        }
        if let Some(key) = &req.idempotency_key {
            if key.trim().is_empty() || key.len() > 128 {
                return Err(StoreError::Config(
                    "idempotency_key must be 1..=128 bytes".into(),
                ));
            }
        }
        let invite_code_trimmed = req
            .invite_code
            .as_deref()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty());
        let invite_hash = invite_code_trimmed.map(hash_token);
        let password_digest = sha256_hex(req.password.as_bytes());
        let request_hash = register_request_hash(
            &username_norm,
            &username_display,
            req.policy,
            &actor,
            invite_hash.as_deref(),
            req.existing_account,
            &password_digest,
        );
        let phc = hash_password(&req.password).await?;

        let mut tx = self.begin().await?;

        // --- idempotency claim / replay ---
        if let Some(key) = &req.idempotency_key {
            let key = key.trim();
            let mut claimed = false;
            for _ in 0..4 {
                let inserted: Option<String> = sqlx::query_scalar(
                    "INSERT INTO ops.idempotency_keys (scope, idem_key, request_hash, expires_at) \
                     VALUES ($1, $2, $3, now() + make_interval(hours => $4)) \
                     ON CONFLICT (scope, idem_key) DO NOTHING RETURNING idem_key",
                )
                .bind(REGISTER_IDEM_SCOPE)
                .bind(key)
                .bind(&request_hash)
                .bind(REGISTER_IDEM_TTL_HOURS)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                if inserted.is_some() {
                    claimed = true;
                    break;
                }
                // Another transaction owns the key: wait for it, then inspect.
                let existing: Option<(String, Option<Value>)> = sqlx::query_as(
                    "SELECT request_hash, response FROM ops.idempotency_keys \
                     WHERE scope = $1 AND idem_key = $2 FOR UPDATE",
                )
                .bind(REGISTER_IDEM_SCOPE)
                .bind(key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                match existing {
                    None => continue, // owner rolled back; try to claim again
                    Some((hash, response)) => {
                        if hash != request_hash {
                            return Err(StoreError::Conflict(
                                "idempotency key already used with a different request".into(),
                            ));
                        }
                        let Some(response) = response else {
                            return Err(StoreError::Conflict(
                                "idempotent request is still in progress".into(),
                            ));
                        };
                        let mut out: RegisterAccountResponse = serde_json::from_value(response)
                            .map_err(|e| {
                                StoreError::Config(format!("idempotency response corrupt: {e}"))
                            })?;
                        out.idempotent_replay = true;
                        tx.rollback().await.map_err(StoreError::from_sqlx)?;
                        return Ok(out);
                    }
                }
            }
            if !claimed {
                return Err(StoreError::Conflict(
                    "could not claim idempotency key; retry".into(),
                ));
            }
        }

        // --- policy enforcement against the configured server policy ---
        let settings_policy_s: Option<String> =
            sqlx::query_scalar("SELECT policy FROM access.registration_settings WHERE singleton")
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        let settings_policy =
            RegistrationPolicy::parse(settings_policy_s.as_deref().unwrap_or("invite_only"))?;
        if req.policy == RegistrationPolicy::Closed || settings_policy == RegistrationPolicy::Closed
        {
            return Err(StoreError::Unauthorized("registration is closed".into()));
        }
        let mut invite_used: Option<Uuid> = None;
        match req.policy {
            RegistrationPolicy::OperatorOnly => {
                if actor.is_empty() {
                    return Err(StoreError::Unauthorized(
                        "operator_only registration requires a non-empty actor".into(),
                    ));
                }
            }
            RegistrationPolicy::InviteOnly => {
                if settings_policy == RegistrationPolicy::OperatorOnly {
                    return Err(StoreError::Unauthorized(
                        "invite registration is disabled by server policy".into(),
                    ));
                }
                let Some(code_hash) = invite_hash.as_deref() else {
                    return Err(StoreError::InvalidInvite);
                };
                let row: Option<(Uuid, i32, i32, Option<DateTime<Utc>>, Option<DateTime<Utc>>)> =
                    sqlx::query_as(
                        "SELECT invite_id, max_uses, uses, expires_at, disabled_at \
                         FROM access.invite_codes WHERE code_hash = $1 FOR UPDATE",
                    )
                    .bind(code_hash)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(StoreError::from_sqlx)?;
                let (invite_id, max_uses, uses, expires_at, disabled_at) =
                    row.ok_or(StoreError::InvalidInvite)?;
                if disabled_at.is_some() {
                    return Err(StoreError::InvalidInvite);
                }
                if let Some(expires_at) = expires_at {
                    if expires_at <= Utc::now() {
                        return Err(StoreError::InviteExpired);
                    }
                }
                if uses >= max_uses {
                    return Err(StoreError::InviteExhausted);
                }
                sqlx::query("UPDATE access.invite_codes SET uses = uses + 1 WHERE invite_id = $1")
                    .bind(invite_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(StoreError::from_sqlx)?;
                invite_used = Some(invite_id);
            }
            RegistrationPolicy::Open => {
                if settings_policy != RegistrationPolicy::Open {
                    return Err(StoreError::Unauthorized(
                        "open registration is not enabled by server policy".into(),
                    ));
                }
            }
            RegistrationPolicy::Closed => unreachable!(),
        }

        // --- uniqueness pre-check (the unique constraint is the real guard) ---
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM game.accounts WHERE username_norm = $1)",
        )
        .bind(&username_norm)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if taken {
            return Err(StoreError::UsernameTaken);
        }

        // --- account + Argon2id credential + initial rows ---
        let account_id = AccountId::new_v7();
        let role_id = role_id_for(&username_norm);
        let state_rev: i64 = sqlx::query_scalar(
            "INSERT INTO game.accounts \
             (account_id, username_norm, username_display, role_id, status, existing_account) \
             VALUES ($1, $2, $3, $4, 'active', $5) RETURNING state_rev",
        )
        .bind(account_id)
        .bind(&username_norm)
        .bind(&username_display)
        .bind(role_id)
        .bind(req.existing_account)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            let mapped = StoreError::from_sqlx(e);
            if mapped.is_unique_violation()
                && matches!(&mapped, StoreError::Conflict(m) if m.contains("accounts_role_id_key"))
            {
                StoreError::Conflict("role_id collision; choose another username".into())
            } else {
                mapped
            }
        })?;

        sqlx::query(
            "INSERT INTO game.account_credentials (account_id, algorithm, phc) \
             VALUES ($1, 'argon2id', $2)",
        )
        .bind(account_id)
        .bind(&phc)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        sqlx::query("INSERT INTO game.account_progress (account_id) VALUES ($1)")
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;

        // --- automatic Welcome entitlement (only when enabled + not existing) ---
        let mut welcome: Option<WelcomeSnapshot> = None;
        if !req.existing_account {
            let active: Option<(bool, Option<i64>)> = sqlx::query_as(
                "SELECT enabled, active_revision FROM admin.welcome_active WHERE singleton",
            )
            .fetch_optional(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            if let Some((true, Some(revision))) = active {
                let template_json: Option<Value> = sqlx::query_scalar(
                    "SELECT template FROM admin.welcome_template_revisions WHERE revision = $1",
                )
                .bind(revision)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                if let Some(template_json) = template_json {
                    // Invalid template: no entitlement is created (never fail
                    // registration because of admin content).
                    if let Ok(template) = serde_json::from_value::<WelcomeTemplate>(template_json) {
                        if template.validate().is_ok() {
                            let entitlement_key = format!("welcome:automatic:{account_id}");
                            let attachments = Value::Array(template.attachments.clone());
                            let (mail_id, delivered_at): (i64, Option<DateTime<Utc>>) =
                                sqlx::query_as(
                                    "INSERT INTO game.welcome_deliveries \
                                     (account_id, mode, entitlement_key, template_revision, \
                                      sender, subject, body, attachments, delivered_at) \
                                     VALUES ($1, 'automatic', $2, $3, $4, $5, $6, $7, now()) \
                                     RETURNING mail_id, delivered_at",
                                )
                                .bind(account_id)
                                .bind(&entitlement_key)
                                .bind(revision)
                                .bind(&template.sender)
                                .bind(&template.subject)
                                .bind(&template.body)
                                .bind(&attachments)
                                .fetch_one(&mut *tx)
                                .await
                                .map_err(StoreError::from_sqlx)?;
                            welcome = Some(WelcomeSnapshot {
                                mail_id,
                                entitlement_key,
                                template_revision: revision,
                                sender: template.sender,
                                subject: template.subject,
                                body: template.body,
                                attachments,
                                delivered_at,
                            });
                        }
                    }
                }
            }
        }

        // --- audit (hash-chained, no secrets) ---
        let (audit_actor, audit_kind) = if !actor.is_empty() {
            let kind = match req.policy {
                RegistrationPolicy::OperatorOnly => "operator",
                RegistrationPolicy::InviteOnly => "invite",
                RegistrationPolicy::Open => "self",
                RegistrationPolicy::Closed => "self",
            };
            (actor.as_str(), kind)
        } else {
            ("self_registration", "self")
        };
        audit_append(
            &mut tx,
            audit_actor,
            audit_kind,
            "account_api",
            "account.register",
            Some(&account_id.to_string()),
            "ok",
            json!({
                "username_norm": username_norm,
                "policy": req.policy.as_str(),
                "existing_account": req.existing_account,
                "invite_id": invite_used,
                "welcome_mail_id": welcome.as_ref().map(|w| w.mail_id),
                "welcome_template_revision": welcome.as_ref().map(|w| w.template_revision),
                "idempotency_key_used": req.idempotency_key.is_some(),
            }),
            req.idempotency_key.as_deref().map(str::trim),
        )
        .await?;

        let response = RegisterAccountResponse {
            account_id,
            role_id,
            username_norm,
            username_display,
            status: AccountStatus::Active,
            state_rev: Revision(state_rev),
            existing_account: req.existing_account,
            welcome,
            idempotent_replay: false,
        };

        if let Some(key) = &req.idempotency_key {
            let value = serde_json::to_value(&response)
                .map_err(|e| StoreError::Config(format!("response serialization: {e}")))?;
            sqlx::query(
                "UPDATE ops.idempotency_keys SET response = $3 \
                 WHERE scope = $1 AND idem_key = $2 AND request_hash = $4",
            )
            .bind(REGISTER_IDEM_SCOPE)
            .bind(key.trim())
            .bind(&value)
            .bind(&request_hash)
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
        }

        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(response)
    }

    /// Operator path for pre-creating an `invited` account with no credential.
    /// The account cannot log in until an enrollment ticket is redeemed.
    pub async fn create_invited_account(
        &self,
        username: &str,
        display_name: Option<&str>,
        existing_account: bool,
        actor: &str,
    ) -> Result<AccountSummary, StoreError> {
        let username_norm = normalize_username(username)?;
        let username_display = display_name_for(username, display_name)?;
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let mut tx = self.begin().await?;
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM game.accounts WHERE username_norm = $1)",
        )
        .bind(&username_norm)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if taken {
            return Err(StoreError::UsernameTaken);
        }
        let account_id = AccountId::new_v7();
        sqlx::query(
            "INSERT INTO game.accounts \
             (account_id, username_norm, username_display, role_id, status, existing_account) \
             VALUES ($1, $2, $3, $4, 'invited', $5)",
        )
        .bind(account_id)
        .bind(&username_norm)
        .bind(&username_display)
        .bind(role_id_for(&username_norm))
        .bind(existing_account)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        sqlx::query("INSERT INTO game.account_progress (account_id) VALUES ($1)")
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "account.create_invited",
            Some(&account_id.to_string()),
            "ok",
            json!({ "username_norm": username_norm, "existing_account": existing_account }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        self.get_account(account_id).await
    }

    // -----------------------------------------------------------------------
    // account reads
    // -----------------------------------------------------------------------

    /// Fetch an account summary. Requires the server (or migrator) role because
    /// it exposes `username_norm`; Blueprint uses the read views instead.
    pub async fn get_account(&self, account_id: AccountId) -> Result<AccountSummary, StoreError> {
        let sql = format!("{ACCOUNT_SUMMARY_SELECT} WHERE a.account_id = $1");
        let row = sqlx::query(&sql)
            .bind(account_id)
            .fetch_optional(self.pool())
            .await
            .map_err(StoreError::from_sqlx)?;
        match row {
            Some(row) => account_summary_from_row(&row),
            None => Err(StoreError::NotFound),
        }
    }

    /// Fetch an account summary by login handle (normalized before lookup).
    pub async fn get_account_by_username(
        &self,
        username: &str,
    ) -> Result<AccountSummary, StoreError> {
        let norm = normalize_username(username)?;
        let sql = format!("{ACCOUNT_SUMMARY_SELECT} WHERE a.username_norm = $1");
        let row = sqlx::query(&sql)
            .bind(norm)
            .fetch_optional(self.pool())
            .await
            .map_err(StoreError::from_sqlx)?;
        match row {
            Some(row) => account_summary_from_row(&row),
            None => Err(StoreError::NotFound),
        }
    }

    /// List accounts (bounded page).
    pub async fn list_accounts(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AccountSummary>, StoreError> {
        if !(1..=1000).contains(&limit) || offset < 0 {
            return Err(StoreError::Config(
                "limit must be 1..=1000 and offset >= 0".into(),
            ));
        }
        let sql = format!(
            "{ACCOUNT_SUMMARY_SELECT} ORDER BY a.created_at ASC, a.account_id ASC LIMIT $1 OFFSET $2"
        );
        let rows = sqlx::query(&sql)
            .bind(limit)
            .bind(offset)
            .fetch_all(self.pool())
            .await
            .map_err(StoreError::from_sqlx)?;
        rows.iter().map(account_summary_from_row).collect()
    }

    // -----------------------------------------------------------------------
    // status changes and session revocation
    // -----------------------------------------------------------------------

    /// Suspend/restore/disable/delete transitions. Suspend/disable/delete revoke
    /// any active session lease in the same transaction and bump `state_rev`.
    pub async fn set_account_status(
        &self,
        account_id: AccountId,
        change: AccountStatusChange,
        actor: &str,
        reason: Option<&str>,
    ) -> Result<AccountSummary, StoreError> {
        protect_account_mutation(account_id)?;
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let mut tx = self.begin().await?;
        let current_s: Option<String> =
            sqlx::query_scalar("SELECT status FROM game.accounts WHERE account_id = $1 FOR UPDATE")
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        let current_s = current_s.ok_or(StoreError::NotFound)?;
        let current = AccountStatus::parse(&current_s)?;

        let (target, revoke_sessions) = match change {
            AccountStatusChange::Suspend => {
                if current != AccountStatus::Active {
                    return Err(StoreError::Conflict(format!(
                        "cannot suspend account in status {current_s}"
                    )));
                }
                (AccountStatus::Suspended, true)
            }
            AccountStatusChange::Restore => {
                if current != AccountStatus::Suspended {
                    return Err(StoreError::Conflict(format!(
                        "cannot restore account in status {current_s}"
                    )));
                }
                (AccountStatus::Active, false)
            }
            AccountStatusChange::Disable => {
                if matches!(current, AccountStatus::Disabled | AccountStatus::Deleted) {
                    return Err(StoreError::Conflict(format!(
                        "cannot disable account in status {current_s}"
                    )));
                }
                (AccountStatus::Disabled, true)
            }
            AccountStatusChange::Delete => {
                if current == AccountStatus::Deleted {
                    return Err(StoreError::Conflict("account already deleted".into()));
                }
                (AccountStatus::Deleted, true)
            }
        };

        sqlx::query(
            "UPDATE game.accounts SET status = $2, state_rev = state_rev + 1 \
             WHERE account_id = $1",
        )
        .bind(account_id)
        .bind(target.as_str())
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        let mut revoked = 0u64;
        if revoke_sessions {
            revoked = sqlx::query(
                "UPDATE ops.account_sessions SET state = 'revoked' \
                 WHERE account_id = $1 AND state = 'active'",
            )
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?
            .rows_affected();
        }

        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            change.audit_action(),
            Some(&account_id.to_string()),
            "ok",
            json!({
                "from": current_s,
                "to": target.as_str(),
                "reason": reason,
                "sessions_revoked": revoked,
            }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        self.get_account(account_id).await
    }

    /// Revoke any active session lease for an account and bump its revision.
    /// Returns the number of leases revoked (0 or 1).
    pub async fn revoke_account_sessions(
        &self,
        account_id: AccountId,
        actor: &str,
    ) -> Result<u64, StoreError> {
        protect_account_mutation(account_id)?;
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let mut tx = self.begin().await?;
        let exists: Option<i64> = sqlx::query_scalar(
            "SELECT state_rev FROM game.accounts WHERE account_id = $1 FOR UPDATE",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if exists.is_none() {
            return Err(StoreError::NotFound);
        }
        let revoked = sqlx::query(
            "UPDATE ops.account_sessions SET state = 'revoked' \
             WHERE account_id = $1 AND state = 'active'",
        )
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        sqlx::query("UPDATE game.accounts SET state_rev = state_rev + 1 WHERE account_id = $1")
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "account.sessions.revoke",
            Some(&account_id.to_string()),
            "ok",
            json!({ "sessions_revoked": revoked }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(revoked)
    }

    /// Atomically revoke active session leases, bump `state_rev` and issue a
    /// single-use enrollment ticket for an account in ONE transaction/commit.
    ///
    /// All or nothing: if any step fails (for example the ticket insert or the
    /// audit append), the whole transaction rolls back, leaving session leases,
    /// `state_rev`, audit rows and tickets untouched. Protected accounts are
    /// refused before any write; missing/malformed protected-account
    /// configuration fails closed.
    pub async fn credential_reset(
        &self,
        actor: &str,
        account_id: AccountId,
        ttl: Duration,
        must_change: bool,
    ) -> Result<CredentialResetOutcome, StoreError> {
        protect_account_mutation(account_id)?;
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let secs = ttl.as_secs();
        if secs == 0 || secs > 7 * 24 * 3600 {
            return Err(StoreError::Config(
                "enrollment ticket ttl must be 1s..=7d".into(),
            ));
        }
        let expires_at = Utc::now() + chrono::Duration::seconds(secs as i64);
        let token = random_token(ENROLLMENT_TOKEN_PREFIX);
        let ticket_hash = hash_token(&token);
        let ticket_id = Uuid::now_v7();

        let mut tx = self.begin().await?;
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM game.accounts WHERE account_id = $1 FOR UPDATE")
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        let status = status.ok_or(StoreError::NotFound)?;
        if matches!(status.as_str(), "disabled" | "deleted") {
            return Err(StoreError::AccountInactive);
        }
        let revoked = sqlx::query(
            "UPDATE ops.account_sessions SET state = 'revoked' \
             WHERE account_id = $1 AND state = 'active'",
        )
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        let new_rev: i64 = sqlx::query_scalar(
            "UPDATE game.accounts SET state_rev = state_rev + 1 \
             WHERE account_id = $1 RETURNING state_rev",
        )
        .bind(account_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        sqlx::query(
            "INSERT INTO access.enrollment_tickets \
             (ticket_id, account_id, ticket_hash, expires_at, created_by, must_change) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(ticket_id)
        .bind(account_id)
        .bind(&ticket_hash)
        .bind(expires_at)
        .bind(actor)
        .bind(must_change)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "account.credential_reset",
            Some(&account_id.to_string()),
            "ok",
            json!({
                "ticket_id": ticket_id,
                "expires_at": expires_at,
                "must_change": must_change,
                "sessions_revoked": revoked,
                "state_rev": new_rev,
            }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(CredentialResetOutcome {
            sessions_revoked: revoked,
            state_rev: Revision(new_rev),
            ticket: IssuedEnrollmentTicket {
                ticket_id,
                account_id,
                token,
                expires_at,
                must_change,
            },
        })
    }

    // -----------------------------------------------------------------------
    // invites
    // -----------------------------------------------------------------------

    /// Issue an invite code. The raw code is returned once; only its hash is stored.
    pub async fn issue_invite(
        &self,
        actor: &str,
        max_uses: i32,
        expires_at: Option<DateTime<Utc>>,
        note: Option<&str>,
    ) -> Result<IssuedInvite, StoreError> {
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        if !(1..=10_000).contains(&max_uses) {
            return Err(StoreError::Conflict("max_uses must be 1..=10000".into()));
        }
        if let Some(exp) = expires_at {
            if exp <= Utc::now() {
                return Err(StoreError::Conflict(
                    "invite expiry must be in the future".into(),
                ));
            }
        }
        let code = random_token(INVITE_TOKEN_PREFIX);
        let code_hash = hash_token(&code);
        let invite_id = Uuid::now_v7();
        let mut tx = self.begin().await?;
        sqlx::query(
            "INSERT INTO access.invite_codes \
             (invite_id, code_hash, max_uses, expires_at, created_by, note) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(invite_id)
        .bind(&code_hash)
        .bind(max_uses)
        .bind(expires_at)
        .bind(actor)
        .bind(note)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "access.invite.issue",
            Some(&invite_id.to_string()),
            "ok",
            json!({ "max_uses": max_uses, "expires_at": expires_at }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(IssuedInvite {
            invite_id,
            code,
            max_uses,
            expires_at,
            created_by: actor.to_string(),
        })
    }

    /// Disable an invite code (no new redemptions).
    pub async fn disable_invite(&self, invite_id: Uuid, actor: &str) -> Result<(), StoreError> {
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let mut tx = self.begin().await?;
        let n = sqlx::query(
            "UPDATE access.invite_codes SET disabled_at = now() \
             WHERE invite_id = $1 AND disabled_at IS NULL",
        )
        .bind(invite_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "access.invite.disable",
            Some(&invite_id.to_string()),
            "ok",
            json!({}),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // service clients / tokens
    // -----------------------------------------------------------------------

    /// Create a service client and return its bearer token exactly once. Only
    /// the SHA-256 hash of the token is stored.
    pub async fn create_service_client(
        &self,
        client_id: &str,
        name: &str,
        scopes: &[&str],
    ) -> Result<CreatedServiceClient, StoreError> {
        validate_client_id(client_id)?;
        let name = name.trim();
        if name.is_empty() || name.len() > 128 {
            return Err(StoreError::Conflict(
                "client name must be 1..=128 bytes".into(),
            ));
        }
        let scopes: Vec<String> = scopes.iter().map(|s| s.trim().to_string()).collect();
        if scopes.iter().any(|s| s.is_empty() || s.len() > 64) {
            return Err(StoreError::Conflict(
                "scopes must be non-empty strings up to 64 bytes".into(),
            ));
        }
        let token = random_token(SERVICE_TOKEN_PREFIX);
        let token_hash = hash_token(&token);
        let mut tx = self.begin().await?;
        let res = sqlx::query(
            "INSERT INTO access.service_clients (client_id, name, token_hash, scopes) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(client_id)
        .bind(name)
        .bind(&token_hash)
        .bind(&scopes)
        .execute(&mut *tx)
        .await;
        if let Err(e) = res {
            let mapped = StoreError::from_sqlx(e);
            return Err(if mapped.is_unique_violation() {
                StoreError::Conflict("service client already exists".into())
            } else {
                mapped
            });
        }
        audit_append(
            &mut tx,
            "system",
            "service",
            "access",
            "service_client.create",
            Some(client_id),
            "ok",
            json!({ "client_id": client_id, "scopes": scopes }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(CreatedServiceClient {
            client_id: client_id.to_string(),
            name: name.to_string(),
            token,
            scopes,
        })
    }

    /// Verify a bearer token and required scope. Generic `Unauthorized` on any
    /// failure (unknown, disabled, missing scope).
    pub async fn verify_service_token(
        &self,
        token: &str,
        required_scope: &str,
    ) -> Result<ServicePrincipal, StoreError> {
        if token.is_empty() || token.len() > 512 || required_scope.is_empty() {
            return Err(StoreError::Unauthorized("invalid service token".into()));
        }
        let token_hash = hash_token(token);
        let row: Option<(String, String, Vec<String>)> = sqlx::query_as(
            "SELECT client_id, name, scopes FROM access.service_clients \
             WHERE token_hash = $1 AND disabled_at IS NULL",
        )
        .bind(&token_hash)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        match row {
            Some((client_id, name, scopes)) if scopes.iter().any(|s| s == required_scope) => {
                Ok(ServicePrincipal {
                    client_id,
                    name,
                    scopes,
                })
            }
            _ => Err(StoreError::Unauthorized(
                "invalid service token or insufficient scope".into(),
            )),
        }
    }

    /// Disable a service client so its token no longer verifies.
    pub async fn disable_service_client(&self, client_id: &str) -> Result<(), StoreError> {
        let mut tx = self.begin().await?;
        let n = sqlx::query(
            "UPDATE access.service_clients SET disabled_at = now() \
             WHERE client_id = $1 AND disabled_at IS NULL",
        )
        .bind(client_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        audit_append(
            &mut tx,
            "system",
            "service",
            "access",
            "service_client.disable",
            Some(client_id),
            "ok",
            json!({ "client_id": client_id }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // enrollment tickets (secure expiring single-use credential enrollment)
    // -----------------------------------------------------------------------

    /// Issue a single-use enrollment ticket for an account. The raw token is
    /// returned once and never stored; no password is ever generated.
    pub async fn issue_enrollment_ticket(
        &self,
        actor: &str,
        account_id: AccountId,
        ttl: Duration,
        must_change: bool,
    ) -> Result<IssuedEnrollmentTicket, StoreError> {
        protect_account_mutation(account_id)?;
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let secs = ttl.as_secs();
        if secs == 0 || secs > 7 * 24 * 3600 {
            return Err(StoreError::Config(
                "enrollment ticket ttl must be 1s..=7d".into(),
            ));
        }
        let expires_at = Utc::now() + chrono::Duration::seconds(secs as i64);
        let token = random_token(ENROLLMENT_TOKEN_PREFIX);
        let ticket_hash = hash_token(&token);
        let ticket_id = Uuid::now_v7();
        let mut tx = self.begin().await?;
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM game.accounts WHERE account_id = $1 FOR UPDATE")
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        let status = status.ok_or(StoreError::NotFound)?;
        if matches!(status.as_str(), "disabled" | "deleted") {
            return Err(StoreError::AccountInactive);
        }
        sqlx::query(
            "INSERT INTO access.enrollment_tickets \
             (ticket_id, account_id, ticket_hash, expires_at, created_by, must_change) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(ticket_id)
        .bind(account_id)
        .bind(&ticket_hash)
        .bind(expires_at)
        .bind(actor)
        .bind(must_change)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "account.enrollment_ticket.issue",
            Some(&account_id.to_string()),
            "ok",
            json!({ "ticket_id": ticket_id, "expires_at": expires_at, "must_change": must_change }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(IssuedEnrollmentTicket {
            ticket_id,
            account_id,
            token,
            expires_at,
            must_change,
        })
    }

    /// Redeem an enrollment ticket: sets (or replaces) the Argon2id credential
    /// with the caller-chosen password, marks the ticket used, activates an
    /// `invited` account, revokes active sessions and bumps `state_rev` — all in
    /// one transaction. Expired/used/unknown tickets are rejected.
    pub async fn redeem_enrollment_ticket(
        &self,
        raw_token: &str,
        password: &str,
    ) -> Result<RedeemEnrollmentResponse, StoreError> {
        let token = raw_token.trim();
        if token.is_empty() || token.len() > 512 {
            return Err(StoreError::EnrollmentInvalid);
        }
        let ticket_hash = hash_token(token);
        let mut tx = self.begin().await?;
        let row: Option<(
            Uuid,
            AccountId,
            DateTime<Utc>,
            Option<DateTime<Utc>>,
            bool,
            String,
            String,
        )> = sqlx::query_as(
            "SELECT t.ticket_id, t.account_id, t.expires_at, t.used_at, t.must_change, \
                        a.status, a.username_norm \
                 FROM access.enrollment_tickets t \
                 JOIN game.accounts a ON a.account_id = t.account_id \
                 WHERE t.ticket_hash = $1 FOR UPDATE OF t, a",
        )
        .bind(&ticket_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let (ticket_id, account_id, expires_at, used_at, must_change, status_s, username_norm) =
            row.ok_or(StoreError::EnrollmentInvalid)?;
        protect_account_mutation(account_id)?;
        if used_at.is_some() {
            return Err(StoreError::EnrollmentUsed);
        }
        if expires_at <= Utc::now() {
            return Err(StoreError::EnrollmentExpired);
        }
        if matches!(status_s.as_str(), "disabled" | "deleted") {
            return Err(StoreError::AccountInactive);
        }
        validate_password(password, &username_norm)?;
        let phc = hash_password(password).await?;

        let used = sqlx::query(
            "UPDATE access.enrollment_tickets SET used_at = now() \
             WHERE ticket_id = $1 AND used_at IS NULL",
        )
        .bind(ticket_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        if used != 1 {
            return Err(StoreError::EnrollmentUsed);
        }
        sqlx::query(
            "INSERT INTO game.account_credentials (account_id, algorithm, phc, must_change) \
             VALUES ($1, 'argon2id', $2, $3) \
             ON CONFLICT (account_id) DO UPDATE SET algorithm = 'argon2id', phc = EXCLUDED.phc, \
             must_change = EXCLUDED.must_change, failed_attempts = 0, locked_until = NULL, \
             updated_at = now()",
        )
        .bind(account_id)
        .bind(&phc)
        .bind(must_change)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        let new_status = if status_s == "invited" {
            "active"
        } else {
            status_s.as_str()
        };
        let new_rev: i64 = sqlx::query_scalar(
            "UPDATE game.accounts SET status = $2, state_rev = state_rev + 1 \
             WHERE account_id = $1 RETURNING state_rev",
        )
        .bind(account_id)
        .bind(new_status)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        sqlx::query(
            "UPDATE ops.account_sessions SET state = 'revoked' \
             WHERE account_id = $1 AND state = 'active'",
        )
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        audit_append(
            &mut tx,
            "enrollment_ticket",
            "enrollment_ticket",
            "account_api",
            "account.enroll",
            Some(&account_id.to_string()),
            "ok",
            json!({ "ticket_id": ticket_id, "must_change": must_change }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(RedeemEnrollmentResponse {
            account_id,
            username_norm,
            status: AccountStatus::parse(new_status)?,
            must_change,
            state_rev: Revision(new_rev),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountStatusChange {
    Suspend,
    Restore,
    Disable,
    Delete,
}

impl AccountStatusChange {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountStatusChange::Suspend => "suspend",
            AccountStatusChange::Restore => "restore",
            AccountStatusChange::Disable => "disable",
            AccountStatusChange::Delete => "delete",
        }
    }

    fn audit_action(&self) -> &'static str {
        match self {
            AccountStatusChange::Suspend => "account.status.suspend",
            AccountStatusChange::Restore => "account.status.restore",
            AccountStatusChange::Disable => "account.status.disable",
            AccountStatusChange::Delete => "account.status.delete",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedInvite {
    pub invite_id: Uuid,
    /// Raw invite code, returned exactly once.
    pub code: String,
    pub max_uses: i32,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedServiceClient {
    pub client_id: String,
    pub name: String,
    /// Raw bearer token, returned exactly once.
    pub token: String,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicePrincipal {
    pub client_id: String,
    pub name: String,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedEnrollmentTicket {
    pub ticket_id: Uuid,
    pub account_id: AccountId,
    /// Raw single-use token, returned exactly once.
    pub token: String,
    pub expires_at: DateTime<Utc>,
    pub must_change: bool,
}

/// Result of the atomic credential reset (session revocation + ticket issue).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialResetOutcome {
    pub ticket: IssuedEnrollmentTicket,
    pub sessions_revoked: u64,
    pub state_rev: Revision,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedeemEnrollmentResponse {
    pub account_id: AccountId,
    pub username_norm: String,
    pub status: AccountStatus,
    pub must_change: bool,
    pub state_rev: Revision,
}

fn validate_client_id(client_id: &str) -> Result<(), StoreError> {
    let ok_len = !client_id.is_empty() && client_id.len() <= 64;
    let ok_chars = client_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if !ok_len || !ok_chars {
        return Err(StoreError::Conflict(
            "client_id must be 1..=64 of [A-Za-z0-9_.-]".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_id_is_protocol_compatible_fnv1a() {
        // Vectors computed from the legacy server's role_id_for formula.
        assert_eq!(role_id_for("testuser"), 3_067_321_074);
        assert_eq!(role_id_for("alice"), 2_149_266_183);
        assert_eq!(role_id_for("player_one"), 3_486_486_183);
        assert_eq!(role_id_for("x"), 2_346_347_271);
        for key in ["alice", "ALICE", "player one", "testuser"] {
            let id = role_id_for(key);
            assert!((1_000_000_000..4_000_000_000).contains(&id));
            assert_eq!(id.to_string().len(), 10);
        }
        assert_ne!(role_id_for("alice"), role_id_for("ALICE"));
    }
}

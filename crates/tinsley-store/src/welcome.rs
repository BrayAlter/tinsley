//! Registration policy settings and immutable Welcome Mail template revisions.
//!
//! Template publish/activate helpers write `admin.*` tables and are meant for
//! the Blueprint/admin role. Registration reads them inside the registration
//! transaction as the server role (SELECT only).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::audit::audit_append;
use crate::error::StoreError;
use crate::store::Store;

/// Registration policy stored in `access.registration_settings` (singleton).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationPolicy {
    OperatorOnly,
    InviteOnly,
    Open,
    Closed,
}

impl RegistrationPolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            RegistrationPolicy::OperatorOnly => "operator_only",
            RegistrationPolicy::InviteOnly => "invite_only",
            RegistrationPolicy::Open => "open",
            RegistrationPolicy::Closed => "closed",
        }
    }

    pub fn parse(s: &str) -> Result<Self, StoreError> {
        match s {
            "operator_only" => Ok(RegistrationPolicy::OperatorOnly),
            "invite_only" => Ok(RegistrationPolicy::InviteOnly),
            "open" => Ok(RegistrationPolicy::Open),
            "closed" => Ok(RegistrationPolicy::Closed),
            other => Err(StoreError::Config(format!(
                "unknown registration policy stored: {other}"
            ))),
        }
    }
}

/// Immutable Welcome Mail template content (snapshotted into deliveries).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WelcomeTemplate {
    pub sender: String,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<Value>,
}

impl WelcomeTemplate {
    pub fn validate(&self) -> Result<(), StoreError> {
        if self.sender.trim().is_empty() || self.sender.chars().count() > 128 {
            return Err(StoreError::Conflict(
                "welcome template sender must be 1..=128 characters".into(),
            ));
        }
        if self.subject.trim().is_empty() || self.subject.chars().count() > 200 {
            return Err(StoreError::Conflict(
                "welcome template subject must be 1..=200 characters".into(),
            ));
        }
        if self.body.trim().is_empty() || self.body.len() > 20_000 {
            return Err(StoreError::Conflict(
                "welcome template body must be 1..=20000 bytes".into(),
            ));
        }
        if self.attachments.len() > 100 {
            return Err(StoreError::Conflict(
                "welcome template attachments limited to 100 entries".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WelcomeTemplateRevision {
    pub revision: i64,
    pub template: WelcomeTemplate,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub doc_schema: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WelcomeActiveState {
    pub enabled: bool,
    pub active_revision: Option<i64>,
    pub updated_by: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl Store {
    /// Read the current registration policy.
    pub async fn get_registration_policy(&self) -> Result<RegistrationPolicy, StoreError> {
        let policy: Option<String> =
            sqlx::query_scalar("SELECT policy FROM access.registration_settings WHERE singleton")
                .fetch_optional(self.pool())
                .await
                .map_err(StoreError::from_sqlx)?;
        RegistrationPolicy::parse(policy.as_deref().unwrap_or("invite_only"))
    }

    /// Set the registration policy (server/operator role; audited).
    pub async fn set_registration_policy(
        &self,
        policy: RegistrationPolicy,
        actor: &str,
    ) -> Result<RegistrationPolicy, StoreError> {
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let mut tx = self.begin().await?;
        sqlx::query(
            "UPDATE access.registration_settings SET policy = $1, updated_by = $2 WHERE singleton",
        )
        .bind(policy.as_str())
        .bind(actor)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "account_api",
            "access.registration_policy.set",
            None,
            "ok",
            json!({ "policy": policy.as_str() }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(policy)
    }

    /// Publish a new immutable Welcome template revision. Does not activate it;
    /// call [`Store::set_welcome_active`] afterwards.
    pub async fn publish_welcome_template(
        &self,
        template: &WelcomeTemplate,
        actor: &str,
    ) -> Result<WelcomeTemplateRevision, StoreError> {
        template.validate()?;
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let value = serde_json::to_value(template)
            .map_err(|e| StoreError::Config(format!("welcome template serialization: {e}")))?;
        let mut tx = self.begin().await?;
        // Serialize revision allocation on the singleton row.
        let _locked: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM admin.welcome_active WHERE singleton FOR UPDATE",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let revision: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM admin.welcome_template_revisions",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let created_at: DateTime<Utc> = sqlx::query_scalar(
            "INSERT INTO admin.welcome_template_revisions (revision, template, created_by) \
             VALUES ($1, $2, $3) RETURNING created_at",
        )
        .bind(revision)
        .bind(&value)
        .bind(actor)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "blueprint",
            "welcome.template.publish",
            Some(&revision.to_string()),
            "ok",
            json!({ "revision": revision }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(WelcomeTemplateRevision {
            revision,
            template: template.clone(),
            created_by: actor.to_string(),
            created_at,
            doc_schema: 1,
        })
    }

    /// Set the active Welcome revision and enabled flag. Enabling requires a
    /// revision that exists; disabling never creates an entitlement.
    pub async fn set_welcome_active(
        &self,
        revision: Option<i64>,
        enabled: bool,
        actor: &str,
    ) -> Result<WelcomeActiveState, StoreError> {
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        if enabled && revision.is_none() {
            return Err(StoreError::Conflict(
                "enabling Welcome requires an active template revision".into(),
            ));
        }
        let mut tx = self.begin().await?;
        let _locked: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM admin.welcome_active WHERE singleton FOR UPDATE",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if let Some(rev) = revision {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM admin.welcome_template_revisions WHERE revision = $1)",
            )
            .bind(rev)
            .fetch_one(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            if !exists {
                return Err(StoreError::NotFound);
            }
        }
        sqlx::query(
            "UPDATE admin.welcome_active SET enabled = $1, active_revision = $2, \
             updated_by = $3, updated_at = now() WHERE singleton",
        )
        .bind(enabled)
        .bind(revision)
        .bind(actor)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "blueprint",
            "welcome.active.set",
            revision.map(|r| r.to_string()).as_deref(),
            "ok",
            json!({ "enabled": enabled, "active_revision": revision }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        self.get_welcome_active().await
    }

    /// Disable automatic Welcome delivery, keeping the active revision pointer.
    pub async fn disable_welcome(&self, actor: &str) -> Result<WelcomeActiveState, StoreError> {
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(StoreError::Unauthorized("actor is required".into()));
        }
        let mut tx = self.begin().await?;
        sqlx::query(
            "UPDATE admin.welcome_active SET enabled = false, updated_by = $1, updated_at = now() \
             WHERE singleton",
        )
        .bind(actor)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        audit_append(
            &mut tx,
            actor,
            "operator",
            "blueprint",
            "welcome.active.disable",
            None,
            "ok",
            json!({ "enabled": false }),
            None,
        )
        .await?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        self.get_welcome_active().await
    }

    /// Current Welcome active pointer/enabled state.
    pub async fn get_welcome_active(&self) -> Result<WelcomeActiveState, StoreError> {
        let row: Option<(bool, Option<i64>, Option<String>, DateTime<Utc>)> = sqlx::query_as(
            "SELECT enabled, active_revision, updated_by, updated_at \
             FROM admin.welcome_active WHERE singleton",
        )
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        Ok(match row {
            Some((enabled, active_revision, updated_by, updated_at)) => WelcomeActiveState {
                enabled,
                active_revision,
                updated_by,
                updated_at: Some(updated_at),
            },
            None => WelcomeActiveState::default(),
        })
    }

    /// Read a template revision.
    pub async fn get_welcome_template(
        &self,
        revision: i64,
    ) -> Result<WelcomeTemplateRevision, StoreError> {
        let row: Option<(i64, Value, String, DateTime<Utc>, i32)> = sqlx::query_as(
            "SELECT revision, template, created_by, created_at, doc_schema \
             FROM admin.welcome_template_revisions WHERE revision = $1",
        )
        .bind(revision)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        let (revision, template, created_by, created_at, doc_schema) =
            row.ok_or(StoreError::NotFound)?;
        let template: WelcomeTemplate = serde_json::from_value(template)
            .map_err(|e| StoreError::Config(format!("welcome template corrupt: {e}")))?;
        Ok(WelcomeTemplateRevision {
            revision,
            template,
            created_by,
            created_at,
            doc_schema,
        })
    }
}

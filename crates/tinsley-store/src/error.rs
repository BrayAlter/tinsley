//! Error type for the shared Tinsley persistence crate.

use crate::id::Revision;

/// Every store operation returns this error. Variants are intentionally
/// coarse: callers map them to protocol/API results and must never include
/// password or hash material in messages.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not found")]
    NotFound,
    #[error("invalid username")]
    InvalidUsername,
    #[error("password does not meet the password policy")]
    WeakPassword,
    /// Generic login failure: unknown user, wrong password, locked out.
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("username already taken")]
    UsernameTaken,
    #[error("account is not active")]
    AccountInactive,
    /// A second login was rejected because another lease is active.
    #[error("another session is active for this account")]
    SessionActive,
    #[error("session superseded")]
    SessionSuperseded,
    #[error("session lease expired")]
    SessionExpired,
    #[error("stale revision (expected {expected:?}, actual {actual:?})")]
    StaleRevision {
        expected: Option<Revision>,
        actual: Revision,
    },
    #[error("invalid invite code")]
    InvalidInvite,
    #[error("invite code expired")]
    InviteExpired,
    #[error("invite code exhausted")]
    InviteExhausted,
    #[error("invalid enrollment ticket")]
    EnrollmentInvalid,
    #[error("enrollment ticket expired")]
    EnrollmentExpired,
    #[error("enrollment ticket already used")]
    EnrollmentUsed,
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("configuration error: {0}")]
    Config(String),
    #[error("database error: {0}")]
    Database(sqlx::Error),
}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        StoreError::from_sqlx(e)
    }
}

impl StoreError {
    /// Map SQLx/PostgreSQL errors onto store semantics: row-not-found -> NotFound,
    /// unique violation (23505) -> UsernameTaken for the username key or Conflict
    /// otherwise, FK/check/serialization failures -> Conflict.
    pub fn from_sqlx(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(db) = &e {
            match db.code().as_deref() {
                Some("23505") => {
                    let constraint = db.constraint().unwrap_or("");
                    return match constraint {
                        "accounts_username_norm_key" => StoreError::UsernameTaken,
                        other => StoreError::Conflict(format!("duplicate value ({other})")),
                    };
                }
                Some("23503") => {
                    return StoreError::Conflict(format!(
                        "referenced row missing ({})",
                        db.constraint().unwrap_or("fk")
                    ))
                }
                Some("23514") => {
                    return StoreError::Conflict(format!(
                        "constraint violated ({})",
                        db.constraint().unwrap_or("check")
                    ))
                }
                Some("23502") => return StoreError::Conflict("required value missing".into()),
                Some("40001") | Some("40P01") => {
                    return StoreError::Conflict("transaction conflict; retry".into())
                }
                Some("55P03") => return StoreError::Conflict("lock not available".into()),
                _ => {}
            }
        }
        match e {
            sqlx::Error::RowNotFound => StoreError::NotFound,
            other => StoreError::Database(other),
        }
    }

    pub fn is_unique_violation(&self) -> bool {
        matches!(self, StoreError::UsernameTaken)
            || matches!(self, StoreError::Conflict(m) if m.starts_with("duplicate value"))
    }
}

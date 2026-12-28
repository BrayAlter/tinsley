//! G2 isolated database-mode gateway support: login/session-lease calls and
//! safe error classification. Never logs passwords, tokens, connection strings
//! or raw database error internals.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use tinsley_store::{
    LoginOutcome, SecondLoginPolicy, SessionLease, Store, StoreError,
};
use uuid::Uuid;

/// Shared database handle passed into `gateway::serve`. Present only when the
/// explicit G2 database gate is enabled.
#[derive(Clone)]
pub struct GatewayDb {
    pub store: Arc<Store>,
    pub instance_id: Uuid,
    pub second_login_policy: SecondLoginPolicy,
    pub lease_secs: i64,
}

impl GatewayDb {
    /// Password login through the store (Argon2id and policy checks happen
    /// inside `tinsley-store`). Never creates accounts.
    pub async fn login(
        &self,
        username: &str,
        password: &str,
        conn_id: i64,
    ) -> Result<LoginOutcome, StoreError> {
        self.store
            .login_with_password(
                username,
                password,
                self.instance_id,
                conn_id,
                self.second_login_policy,
                self.lease_secs,
            )
            .await
    }

    pub async fn verify(&self, lease: &SessionLease) -> Result<SessionLease, StoreError> {
        self.store.verify_session(lease).await
    }

    pub async fn heartbeat(&self, lease: &SessionLease) -> Result<DateTime<Utc>, StoreError> {
        self.store.heartbeat_session(lease, self.lease_secs).await
    }

    pub async fn release(&self, lease: &SessionLease) -> Result<bool, StoreError> {
        self.store.release_session(lease).await
    }
}

/// Stable, safe reason code for logs. Never includes passwords, hashes,
/// connection strings or database error text.
pub fn safe_reason(err: &StoreError) -> &'static str {
    match err {
        StoreError::NotFound => "not_found",
        StoreError::InvalidUsername => "invalid_username",
        StoreError::WeakPassword => "weak_password",
        StoreError::InvalidCredentials => "invalid_credentials",
        StoreError::UsernameTaken => "username_taken",
        StoreError::AccountInactive => "account_inactive",
        StoreError::SessionActive => "session_active",
        StoreError::SessionSuperseded => "session_superseded",
        StoreError::SessionExpired => "session_expired",
        StoreError::StaleRevision { .. } => "stale_revision",
        StoreError::InvalidInvite => "invalid_invite",
        StoreError::InviteExpired => "invite_expired",
        StoreError::InviteExhausted => "invite_exhausted",
        StoreError::EnrollmentInvalid => "enrollment_invalid",
        StoreError::EnrollmentExpired => "enrollment_expired",
        StoreError::EnrollmentUsed => "enrollment_used",
        StoreError::Unauthorized(_) => "unauthorized",
        StoreError::Conflict(_) => "conflict",
        StoreError::Config(_) => "config",
        StoreError::Database(_) => "database_error",
    }
}

/// Safe startup error summary for stderr/logs. Connection strings and raw
/// database error text are never included.
pub fn safe_startup_error(err: &StoreError) -> String {
    match err {
        StoreError::Config(msg) => format!("configuration error: {msg}"),
        StoreError::Database(_) => "database error (connection or query failed)".to_string(),
        StoreError::Unauthorized(_) => "unauthorized".to_string(),
        other => safe_reason(other).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tinsley_store::Revision;

    #[test]
    fn safe_reason_codes_are_stable_and_do_not_leak_messages() {
        assert_eq!(safe_reason(&StoreError::InvalidCredentials), "invalid_credentials");
        assert_eq!(safe_reason(&StoreError::AccountInactive), "account_inactive");
        assert_eq!(safe_reason(&StoreError::SessionActive), "session_active");
        assert_eq!(safe_reason(&StoreError::SessionSuperseded), "session_superseded");
        assert_eq!(safe_reason(&StoreError::SessionExpired), "session_expired");
        assert_eq!(
            safe_reason(&StoreError::StaleRevision {
                expected: Some(Revision(1)),
                actual: Revision(2)
            }),
            "stale_revision"
        );
        assert_eq!(
            safe_reason(&StoreError::Conflict("sensitive constraint name".into())),
            "conflict"
        );
        assert_eq!(
            safe_reason(&StoreError::Unauthorized("token detail".into())),
            "unauthorized"
        );
        assert_eq!(safe_reason(&StoreError::NotFound), "not_found");
        assert_eq!(
            safe_startup_error(&StoreError::Config("schema mismatch".into())),
            "configuration error: schema mismatch"
        );
        assert!(!safe_reason(&StoreError::Conflict("sensitive".into())).contains("sensitive"));
        assert!(!safe_startup_error(&StoreError::Unauthorized("secret".into())).contains("secret"));
    }
}

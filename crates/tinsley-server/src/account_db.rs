//! G2 isolated database-mode gateway support: login/session-lease calls and
//! safe error classification. Never logs passwords, tokens, connection strings
//! or raw database error internals.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use tinsley_store::{
    LoginOutcome, SecondLoginPolicy, SessionLease, Store, StoreError,
};
use uuid::Uuid;

/// Upper bound for one gateway password-login attempt (including bounded
/// Argon2 work and store/database calls). Timeouts fail closed with a safe,
/// generic conflict and never create an account or session.
pub(crate) const LOGIN_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(30);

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
    /// inside `tinsley-store`). Never creates accounts. The whole attempt is
    /// bounded by `LOGIN_ATTEMPT_TIMEOUT`; timeout maps to a generic conflict.
    pub async fn login(
        &self,
        username: &str,
        password: &str,
        conn_id: i64,
    ) -> Result<LoginOutcome, StoreError> {
        let attempt = self.store.login_with_password(
            username,
            password,
            self.instance_id,
            conn_id,
            self.second_login_policy,
            self.lease_secs,
        );
        run_login_attempt_with_timeout(LOGIN_ATTEMPT_TIMEOUT, attempt).await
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

/// Run one login attempt with a hard deadline. A timeout maps to a generic,
/// retryable conflict; inner store errors pass through unchanged.
async fn run_login_attempt_with_timeout<F, T>(
    timeout: Duration,
    fut: F,
) -> Result<T, StoreError>
where
    F: std::future::Future<Output = Result<T, StoreError>>,
{
    match tokio::time::timeout(timeout, fut).await {
        Ok(result) => result,
        Err(_) => Err(StoreError::Conflict(
            "authentication attempt timed out".into(),
        )),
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

    #[tokio::test]
    async fn login_timeout_maps_to_safe_generic_conflict() {
        let err = run_login_attempt_with_timeout(
            Duration::from_millis(10),
            std::future::pending::<Result<LoginOutcome, StoreError>>(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)));
        assert_eq!(safe_reason(&err), "conflict");
        let msg = err.to_string();
        assert!(msg.contains("timed out"));
        assert!(!msg.to_lowercase().contains("password"));
        assert!(!msg.to_lowercase().contains("username"));
        assert_eq!(LOGIN_ATTEMPT_TIMEOUT, Duration::from_secs(30));
    }

    #[tokio::test]
    async fn login_timeout_passes_through_inner_result() {
        let ok = run_login_attempt_with_timeout(Duration::from_secs(1), async {
            Ok::<u8, StoreError>(7)
        })
        .await
        .unwrap();
        assert_eq!(ok, 7);

        let err = run_login_attempt_with_timeout(Duration::from_secs(1), async {
            Err::<u8, StoreError>(StoreError::InvalidCredentials)
        })
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::InvalidCredentials));
        assert_eq!(safe_reason(&err), "invalid_credentials");
    }
}

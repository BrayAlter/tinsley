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

/// Upper bound for the earlier work of one gateway password-login attempt
/// (including bounded Argon2 work, credential lookup and transaction start).
/// Timeouts fail closed with a safe error and never create an account.
///
/// This deadline does not cancel the in-flight store attempt: dropping the
/// future while PostgreSQL is acknowledging `COMMIT` cannot establish whether
/// the lease transaction committed. Instead, work still running at this
/// deadline is handed to the separate, bounded commit-acknowledgement window
/// below so a late outcome can be reconciled deterministically.
pub(crate) const LOGIN_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(30);

/// Separate upper bound for resolving an attempt that was still running when
/// `LOGIN_ATTEMPT_TIMEOUT` elapsed. This window exists only to learn whether
/// the store's lease transaction committed (and, if it did, to release the
/// lease using the attempt's own lease identity). It is not extra time to
/// grant a session: the caller still fails closed at the original deadline.
pub(crate) const LOGIN_COMMIT_ACK_TIMEOUT: Duration = Duration::from_secs(5);

/// Upper bound for releasing a lease that the store returned after the login
/// deadline. If reconciliation cannot complete, fail closed with an
/// "outcome uncertain" error instead of claiming rollback or success.
pub(crate) const LOGIN_RECONCILE_TIMEOUT: Duration = Duration::from_secs(2);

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
    /// inside `tinsley-store`). Never creates accounts. Earlier work is bounded
    /// by `LOGIN_ATTEMPT_TIMEOUT`; an attempt still running at that deadline is
    /// not cancelled while `COMMIT` may be in flight, but is resolved through a
    /// separate bounded commit-acknowledgement/reconciliation window and always
    /// fails closed.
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
        let store = Arc::clone(&self.store);
        let identity = AttemptIdentity {
            instance_id: self.instance_id,
            conn_id,
        };
        run_login_attempt_with_timeout(
            LOGIN_ATTEMPT_TIMEOUT,
            LOGIN_COMMIT_ACK_TIMEOUT,
            LOGIN_RECONCILE_TIMEOUT,
            attempt,
            identity,
            move |lease| async move { store.release_session(&lease).await },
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

/// Identity fields of one login attempt. A late `LoginOutcome` is only
/// reconciled (released) when it carries these exact fields, so a mismatched
/// or foreign outcome can never release another connection's lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AttemptIdentity {
    instance_id: Uuid,
    conn_id: i64,
}

impl AttemptIdentity {
    fn matches(&self, lease: &SessionLease) -> bool {
        lease.instance_id == self.instance_id && lease.conn_id == self.conn_id
    }
}

fn login_timed_out_error() -> StoreError {
    StoreError::Conflict("authentication attempt timed out".into())
}

fn login_outcome_uncertain_error() -> StoreError {
    StoreError::Conflict(
        "authentication outcome is uncertain; session state could not be confirmed".into(),
    )
}

/// Run one login attempt with a deadline over earlier work, then a separate
/// bounded window to resolve a possibly in-flight `COMMIT`.
///
/// The attempt future is pinned and never dropped just because the deadline
/// elapsed: cancellation while PostgreSQL is acknowledging `COMMIT` cannot
/// distinguish a committed lease from a rolled-back transaction. Once the
/// deadline elapses:
/// - late `Ok(outcome)`: if its lease matches this attempt's instance/connection
///   identity, release that lease (bounded) and fail closed with the timeout
///   error; inability to reconcile yields the conservative "uncertain" error;
/// - late `Err(e)`: no outcome/lease was returned, pass the store error through;
/// - still pending after the commit-acknowledgement window: report the
///   conservative "uncertain" error without claiming rollback or retry.
async fn reconcile_late_login_ok<R, RFut>(
    outcome: LoginOutcome,
    identity: AttemptIdentity,
    reconcile_timeout: Duration,
    release: R,
) -> Result<LoginOutcome, StoreError>
where
    R: FnOnce(SessionLease) -> RFut,
    RFut: std::future::Future<Output = Result<bool, StoreError>>,
{
    if !identity.matches(&outcome.lease) {
        return Err(login_outcome_uncertain_error());
    }
    let lease = outcome.lease;
    match tokio::time::timeout(reconcile_timeout, release(lease)).await {
        Ok(Ok(_)) => Err(login_timed_out_error()),
        Ok(Err(_)) | Err(_) => Err(login_outcome_uncertain_error()),
    }
}

async fn run_login_attempt_with_timeout<F, R, RFut>(
    timeout: Duration,
    commit_ack_timeout: Duration,
    reconcile_timeout: Duration,
    attempt: F,
    identity: AttemptIdentity,
    release: R,
) -> Result<LoginOutcome, StoreError>
where
    F: std::future::Future<Output = Result<LoginOutcome, StoreError>>,
    R: FnOnce(SessionLease) -> RFut,
    RFut: std::future::Future<Output = Result<bool, StoreError>>,
{
    let mut attempt = Box::pin(attempt);
    let started = tokio::time::Instant::now();
    match tokio::time::timeout(timeout, attempt.as_mut()).await {
        // Tokio polls the future before checking the timer. If both become
        // ready on the same poll after the deadline, the result must still be
        // treated as a late outcome and reconciled, never granted as a session.
        Ok(Ok(outcome)) if started.elapsed() < timeout => Ok(outcome),
        Ok(Ok(outcome)) => {
            reconcile_late_login_ok(outcome, identity, reconcile_timeout, release).await
        }
        Ok(Err(err)) => Err(err),
        Err(_) => match tokio::time::timeout(commit_ack_timeout, attempt.as_mut()).await {
            Ok(Ok(outcome)) => {
                reconcile_late_login_ok(outcome, identity, reconcile_timeout, release).await
            }
            Ok(Err(err)) => Err(err),
            Err(_) => Err(login_outcome_uncertain_error()),
        },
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

    fn test_identity(conn_id: i64) -> AttemptIdentity {
        AttemptIdentity {
            instance_id: Uuid::now_v7(),
            conn_id,
        }
    }

    fn test_lease(identity: AttemptIdentity, session_id: Uuid) -> SessionLease {
        SessionLease {
            account_id: tinsley_store::AccountId::new_v7(),
            session_id,
            instance_id: identity.instance_id,
            conn_id: identity.conn_id,
            revision_seen: Revision(1),
            lease_expires_at: Utc::now() + chrono::Duration::seconds(60),
            role_id: 1_234_567_890,
            username_norm: "player_one".into(),
            username_display: "Player One".into(),
        }
    }

    fn test_outcome(lease: SessionLease) -> LoginOutcome {
        LoginOutcome {
            lease,
            status: tinsley_store::AccountStatus::Active,
            must_change: false,
        }
    }

    async fn delayed_outcome(
        delay: Duration,
        outcome: LoginOutcome,
    ) -> Result<LoginOutcome, StoreError> {
        tokio::time::sleep(delay).await;
        Ok(outcome)
    }

    fn assert_safe_error(err: &StoreError) {
        let msg = err.to_string().to_lowercase();
        assert!(!msg.contains("password"), "{msg}");
        assert!(!msg.contains("username"), "{msg}");
        assert!(!msg.contains("player_one"), "{msg}");
        assert!(!msg.contains("account_id"), "{msg}");
    }

    #[tokio::test]
    async fn unacknowledged_commit_timeout_is_conservative_and_safe() {
        let err = run_login_attempt_with_timeout(
            Duration::from_millis(10),
            Duration::from_millis(10),
            Duration::from_millis(10),
            std::future::pending::<Result<LoginOutcome, StoreError>>(),
            test_identity(7),
            |_lease| async { Ok(true) },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)));
        assert_eq!(safe_reason(&err), "conflict");
        let msg = err.to_string().to_lowercase();
        assert!(msg.contains("uncertain"), "{msg}");
        assert!(!msg.contains("timed out"), "{msg}");
        assert!(!msg.contains("rollback"), "{msg}");
        assert!(!msg.contains("rolled back"), "{msg}");
        assert!(!msg.contains("retry"), "{msg}");
        assert_safe_error(&err);
        assert_eq!(LOGIN_ATTEMPT_TIMEOUT, Duration::from_secs(30));
        assert_eq!(LOGIN_COMMIT_ACK_TIMEOUT, Duration::from_secs(5));
        assert_eq!(LOGIN_RECONCILE_TIMEOUT, Duration::from_secs(2));
    }

    #[tokio::test]
    async fn delayed_commit_ack_after_deadline_releases_lease_and_maps_to_timeout() {
        let identity = test_identity(41);
        let session_id = Uuid::now_v7();
        let outcome = test_outcome(test_lease(identity, session_id));
        let released = Arc::new(std::sync::Mutex::new(Vec::<SessionLease>::new()));
        let released_for_closure = Arc::clone(&released);

        let err = run_login_attempt_with_timeout(
            Duration::from_millis(10),
            Duration::from_secs(1),
            Duration::from_millis(100),
            delayed_outcome(Duration::from_millis(40), outcome),
            identity,
            move |lease| {
                let released = Arc::clone(&released_for_closure);
                async move {
                    released.lock().unwrap().push(lease);
                    Ok(true)
                }
            },
        )
        .await
        .unwrap_err();

        assert!(matches!(err, StoreError::Conflict(_)));
        assert_eq!(err.to_string(), "conflict: authentication attempt timed out");
        assert_safe_error(&err);

        let released = released.lock().unwrap();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].session_id, session_id);
        assert_eq!(released[0].instance_id, identity.instance_id);
        assert_eq!(released[0].conn_id, identity.conn_id);
    }

    #[tokio::test]
    async fn delayed_commit_ack_release_failure_reports_uncertain_without_leaking() {
        let identity = test_identity(42);
        let outcome = test_outcome(test_lease(identity, Uuid::now_v7()));
        let err = run_login_attempt_with_timeout(
            Duration::from_millis(10),
            Duration::from_secs(1),
            Duration::from_millis(100),
            delayed_outcome(Duration::from_millis(40), outcome),
            identity,
            |_lease| async {
                // Raw release error text must never surface to the caller.
                Err(StoreError::Conflict(
                    "release failed for player_one password=secret-value".into(),
                ))
            },
        )
        .await
        .unwrap_err();

        assert!(matches!(err, StoreError::Conflict(_)));
        let msg = err.to_string().to_lowercase();
        assert!(msg.contains("uncertain"), "{msg}");
        assert!(!msg.contains("release failed"), "{msg}");
        assert!(!msg.contains("secret-value"), "{msg}");
        assert!(!msg.contains("timed out"), "{msg}");
        assert!(!msg.contains("rollback"), "{msg}");
        assert!(!msg.contains("retry"), "{msg}");
        assert_safe_error(&err);
    }

    #[tokio::test]
    async fn delayed_commit_with_foreign_lease_identity_is_not_released() {
        let attempt_identity = test_identity(43);
        let foreign_identity = test_identity(999);
        let outcome = test_outcome(test_lease(foreign_identity, Uuid::now_v7()));
        let release_called = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let release_called_for_closure = Arc::clone(&release_called);

        let err = run_login_attempt_with_timeout(
            Duration::from_millis(10),
            Duration::from_secs(1),
            Duration::from_millis(100),
            delayed_outcome(Duration::from_millis(40), outcome),
            attempt_identity,
            move |_lease| {
                let release_called = Arc::clone(&release_called_for_closure);
                async move {
                    release_called.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(true)
                }
            },
        )
        .await
        .unwrap_err();

        assert!(matches!(err, StoreError::Conflict(_)));
        assert!(err.to_string().to_lowercase().contains("uncertain"));
        assert!(!release_called.load(std::sync::atomic::Ordering::SeqCst));
        assert_safe_error(&err);
    }

    #[tokio::test]
    async fn inner_result_passes_through_before_and_after_deadline() {
        let identity = test_identity(44);
        let outcome = test_outcome(test_lease(identity, Uuid::now_v7()));
        let ok = run_login_attempt_with_timeout(
            Duration::from_secs(1),
            Duration::from_millis(10),
            Duration::from_millis(10),
            delayed_outcome(Duration::from_millis(1), outcome.clone()),
            identity,
            |_lease| async { Ok(true) },
        )
        .await
        .unwrap();
        assert_eq!(ok.lease.session_id, outcome.lease.session_id);

        let err = run_login_attempt_with_timeout(
            Duration::from_millis(10),
            Duration::from_secs(1),
            Duration::from_millis(100),
            async {
                tokio::time::sleep(Duration::from_millis(40)).await;
                Err::<LoginOutcome, StoreError>(StoreError::InvalidCredentials)
            },
            identity,
            |_lease| async { Ok(true) },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::InvalidCredentials));
        assert_eq!(safe_reason(&err), "invalid_credentials");
        assert_safe_error(&err);
    }

    #[tokio::test]
    async fn ready_attempt_at_zero_deadline_is_reconciled_not_granted() {
        let identity = test_identity(45);
        let session_id = Uuid::now_v7();
        let outcome = test_outcome(test_lease(identity, session_id));
        let released = Arc::new(std::sync::Mutex::new(Vec::<SessionLease>::new()));
        let released_for_closure = Arc::clone(&released);
        let err = run_login_attempt_with_timeout(
            Duration::ZERO,
            Duration::from_millis(10),
            Duration::from_millis(100),
            async move { Ok(outcome) },
            identity,
            move |lease| {
                let released = Arc::clone(&released_for_closure);
                async move {
                    released.lock().unwrap().push(lease);
                    Ok(true)
                }
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)));
        assert!(err.to_string().contains("timed out"), "{err}");
        assert_eq!(released.lock().unwrap().len(), 1);
    }

    #[derive(Default)]
    struct FakeLeaseTable {
        active: Option<Uuid>,
        superseded: Vec<Uuid>,
        released: Vec<Uuid>,
    }

    impl FakeLeaseTable {
        fn login(
            &mut self,
            policy: SecondLoginPolicy,
            candidate: Uuid,
        ) -> Result<(), StoreError> {
            if self.active.is_some() && policy == SecondLoginPolicy::Reject {
                return Err(StoreError::SessionActive);
            }
            if let Some(old) = self.active.replace(candidate) {
                if old != candidate {
                    self.superseded.push(old);
                }
            }
            Ok(())
        }

        fn release(&mut self, session_id: Uuid) -> bool {
            if self.active == Some(session_id) {
                self.active = None;
                self.released.push(session_id);
                true
            } else {
                false
            }
        }
    }

    fn simulated_delayed_login(
        table: Arc<std::sync::Mutex<FakeLeaseTable>>,
        policy: SecondLoginPolicy,
        identity: AttemptIdentity,
        candidate: Uuid,
        commit_delay: Duration,
        ack_delay: Option<Duration>,
    ) -> impl std::future::Future<Output = Result<LoginOutcome, StoreError>> {
        let lease = test_lease(identity, candidate);
        async move {
            tokio::time::sleep(commit_delay).await;
            table.lock().unwrap().login(policy, candidate)?;
            match ack_delay {
                Some(delay) => {
                    tokio::time::sleep(delay).await;
                    Ok(test_outcome(lease))
                }
                None => std::future::pending().await,
            }
        }
    }

    async fn run_simulated_attempt(
        table: &Arc<std::sync::Mutex<FakeLeaseTable>>,
        policy: SecondLoginPolicy,
        identity: AttemptIdentity,
        candidate: Uuid,
        ack_delay: Option<Duration>,
        grace: Duration,
    ) -> Result<LoginOutcome, StoreError> {
        let release_table = Arc::clone(table);
        run_login_attempt_with_timeout(
            Duration::from_millis(10),
            grace,
            Duration::from_millis(100),
            simulated_delayed_login(
                Arc::clone(table),
                policy,
                identity,
                candidate,
                Duration::from_millis(2),
                ack_delay,
            ),
            identity,
            move |lease| {
                let table = Arc::clone(&release_table);
                async move { Ok(table.lock().unwrap().release(lease.session_id)) }
            },
        )
        .await
    }

    #[tokio::test]
    async fn reject_policy_reconciled_timeout_releases_lease_so_retry_succeeds() {
        let table = Arc::new(std::sync::Mutex::new(FakeLeaseTable::default()));
        let identity = test_identity(1);
        let first = Uuid::now_v7();

        let err = run_simulated_attempt(
            &table,
            SecondLoginPolicy::Reject,
            identity,
            first,
            Some(Duration::from_millis(45)),
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)));
        assert!(err.to_string().contains("timed out"));
        {
            let table = table.lock().unwrap();
            assert_eq!(table.active, None);
            assert_eq!(table.released, vec![first]);
            assert!(table.superseded.is_empty());
        }

        let second = Uuid::now_v7();
        table
            .lock()
            .unwrap()
            .login(SecondLoginPolicy::Reject, second)
            .unwrap();
        assert_eq!(table.lock().unwrap().active, Some(second));
    }

    #[tokio::test]
    async fn reject_policy_existing_session_is_unchanged_by_delayed_refusal() {
        let old = Uuid::now_v7();
        let table = Arc::new(std::sync::Mutex::new(FakeLeaseTable {
            active: Some(old),
            ..FakeLeaseTable::default()
        }));
        let err = run_simulated_attempt(
            &table,
            SecondLoginPolicy::Reject,
            test_identity(2),
            Uuid::now_v7(),
            None,
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, StoreError::SessionActive));
        let table = table.lock().unwrap();
        assert_eq!(table.active, Some(old));
        assert!(table.superseded.is_empty());
        assert!(table.released.is_empty());
    }

    #[tokio::test]
    async fn reject_policy_unacknowledged_commit_keeps_session_active_on_retry() {
        let table = Arc::new(std::sync::Mutex::new(FakeLeaseTable::default()));
        let first = Uuid::now_v7();
        let err = run_simulated_attempt(
            &table,
            SecondLoginPolicy::Reject,
            test_identity(3),
            first,
            None,
            Duration::from_millis(30),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().to_lowercase().contains("uncertain"));
        {
            let table = table.lock().unwrap();
            assert_eq!(table.active, Some(first));
            assert!(table.released.is_empty());
        }
        let retry = table
            .lock()
            .unwrap()
            .login(SecondLoginPolicy::Reject, Uuid::now_v7());
        assert!(matches!(retry, Err(StoreError::SessionActive)));
        assert_eq!(table.lock().unwrap().active, Some(first));
    }

    #[tokio::test]
    async fn takeover_policy_reconciled_timeout_releases_new_lease_and_keeps_old_superseded()
    {
        let old = Uuid::now_v7();
        let table = Arc::new(std::sync::Mutex::new(FakeLeaseTable {
            active: Some(old),
            ..FakeLeaseTable::default()
        }));
        let new = Uuid::now_v7();
        let err = run_simulated_attempt(
            &table,
            SecondLoginPolicy::Takeover,
            test_identity(4),
            new,
            Some(Duration::from_millis(45)),
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("timed out"));
        {
            let table = table.lock().unwrap();
            assert_eq!(table.active, None);
            assert_eq!(table.released, vec![new]);
            assert_eq!(table.superseded, vec![old]);
        }

        let retry = Uuid::now_v7();
        table
            .lock()
            .unwrap()
            .login(SecondLoginPolicy::Takeover, retry)
            .unwrap();
        assert_eq!(table.lock().unwrap().active, Some(retry));
    }

    #[tokio::test]
    async fn takeover_policy_unacknowledged_commit_retry_supersedes_dangling_lease() {
        let old = Uuid::now_v7();
        let table = Arc::new(std::sync::Mutex::new(FakeLeaseTable {
            active: Some(old),
            ..FakeLeaseTable::default()
        }));
        let dangling = Uuid::now_v7();
        let err = run_simulated_attempt(
            &table,
            SecondLoginPolicy::Takeover,
            test_identity(5),
            dangling,
            None,
            Duration::from_millis(30),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().to_lowercase().contains("uncertain"));
        {
            let table = table.lock().unwrap();
            assert_eq!(table.active, Some(dangling));
            assert_eq!(table.superseded, vec![old]);
            assert!(table.released.is_empty());
        }

        let retry = Uuid::now_v7();
        table
            .lock()
            .unwrap()
            .login(SecondLoginPolicy::Takeover, retry)
            .unwrap();
        let table = table.lock().unwrap();
        assert_eq!(table.active, Some(retry));
        assert_eq!(table.superseded, vec![old, dangling]);
    }
}

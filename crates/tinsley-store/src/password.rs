//! Argon2id PHC hashing/verification with off-runtime execution.
//!
//! Parameters (approved): Argon2id v0x13, m=65536 KiB, t=3, p=1, 16-byte random
//! salt, 32-byte output. Passwords are never logged, formatted or returned in
//! errors; only the PHC string is stored.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use tokio::sync::Semaphore;

use crate::error::StoreError;

pub const PASSWORD_MIN_CHARS: usize = 10;
pub const PASSWORD_MAX_BYTES: usize = 128;
pub const ARGON2_M_COST_KIB: u32 = 65_536;
pub const ARGON2_T_COST: u32 = 3;
pub const ARGON2_P_COST: u32 = 1;
pub const ARGON2_SALT_LEN: usize = 16;
pub const ARGON2_OUTPUT_LEN: usize = 32;

/// Process-wide cap on concurrently executing expensive password operations
/// (hash, verify and dummy-verify). Each Argon2id call allocates ~64 MiB, so
/// this bounds both CPU and peak memory during authentication bursts.
pub const PASSWORD_MAX_CONCURRENT_OPS: usize = 4;
/// Maximum time a caller waits for a password-operation permit before the
/// operation fails closed (hash: retryable conflict; verify: false).
pub const PASSWORD_OP_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);

/// Internal failure modes for a bounded password operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasswordOpError {
    /// No permit became available within the gate timeout.
    CapacityTimeout,
    /// The blocking worker failed (e.g. panicked/cancelled).
    WorkerFailed,
}

/// Bounded semaphore + timeout gate around blocking password operations.
/// A permit is held until the blocking closure finishes, so queued work is
/// bounded rather than piling up inside `spawn_blocking`.
pub(crate) struct PasswordGate {
    semaphore: Arc<Semaphore>,
    acquire_timeout: Duration,
    limit: usize,
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    /// Number of callers currently waiting for a permit (observability/tests).
    waiters: Arc<AtomicUsize>,
}

struct InFlightGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

struct WaiterGuard {
    counter: Arc<AtomicUsize>,
}

impl WaiterGuard {
    fn new(counter: Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self { counter }
    }
}

impl Drop for WaiterGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

impl PasswordGate {
    pub(crate) fn new(limit: usize, acquire_timeout: Duration) -> Self {
        let limit = limit.max(1);
        Self {
            semaphore: Arc::new(Semaphore::new(limit)),
            acquire_timeout,
            limit,
            in_flight: Arc::new(AtomicUsize::new(0)),
            max_in_flight: Arc::new(AtomicUsize::new(0)),
            waiters: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub(crate) fn limit(&self) -> usize {
        self.limit
    }

    #[cfg(test)]
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn max_in_flight(&self) -> usize {
        self.max_in_flight.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn waiters(&self) -> usize {
        self.waiters.load(Ordering::SeqCst)
    }

    pub(crate) async fn run<T, F>(&self, op: F) -> Result<T, PasswordOpError>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let waiter = WaiterGuard::new(Arc::clone(&self.waiters));
        let permit = match tokio::time::timeout(
            self.acquire_timeout,
            Arc::clone(&self.semaphore).acquire_owned(),
        )
        .await
        {
            Ok(Ok(permit)) => permit,
            Ok(Err(_)) => return Err(PasswordOpError::WorkerFailed),
            Err(_) => return Err(PasswordOpError::CapacityTimeout),
        };
        drop(waiter);
        let in_flight = Arc::clone(&self.in_flight);
        let max_in_flight = Arc::clone(&self.max_in_flight);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            max_in_flight.fetch_max(now, Ordering::SeqCst);
            let _guard = InFlightGuard {
                counter: Arc::clone(&in_flight),
            };
            op()
        })
        .await
        .map_err(|_| PasswordOpError::WorkerFailed)
    }
}

pub(crate) fn password_gate() -> &'static PasswordGate {
    static GATE: OnceLock<PasswordGate> = OnceLock::new();
    GATE.get_or_init(|| PasswordGate::new(PASSWORD_MAX_CONCURRENT_OPS, PASSWORD_OP_ACQUIRE_TIMEOUT))
}

/// A small deny-list; policy is length-first, not composition rules.
const COMMON_PASSWORDS: &[&str] = &[
    "password",
    "password1",
    "password12",
    "password123",
    "passw0rd123",
    "1234567890",
    "12345678910",
    "123456789012",
    "qwertyuiop",
    "qwerty12345",
    "letmein123",
    "iloveyou123",
    "welcome123",
    "welcome12345",
    "changeme123",
    "admin12345",
    "tinsley123",
    "tinsley1234",
];

fn argon2() -> Argon2<'static> {
    let params = Params::new(
        ARGON2_M_COST_KIB,
        ARGON2_T_COST,
        ARGON2_P_COST,
        Some(ARGON2_OUTPUT_LEN),
    )
    .expect("fixed Argon2id parameters are valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Validate a candidate password against the registration/reset policy.
pub fn validate_password(password: &str, username_norm: &str) -> Result<(), StoreError> {
    let chars = password.chars().count();
    if chars < PASSWORD_MIN_CHARS || password.len() > PASSWORD_MAX_BYTES {
        return Err(StoreError::WeakPassword);
    }
    if password.contains('\0') {
        return Err(StoreError::WeakPassword);
    }
    let lower = password.to_lowercase();
    if !username_norm.is_empty() && lower.contains(username_norm) {
        return Err(StoreError::WeakPassword);
    }
    if COMMON_PASSWORDS.contains(&lower.as_str()) {
        return Err(StoreError::WeakPassword);
    }
    Ok(())
}

/// Synchronous hash (call from `spawn_blocking` or tests).
pub fn hash_password_blocking(password: &str) -> Result<String, StoreError> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|_| StoreError::Config("password hashing failed".into()))?;
    Ok(hash.to_string())
}

/// Hash a password off the async runtime.
pub async fn hash_password(password: &str) -> Result<String, StoreError> {
    hash_password_with_gate(password_gate(), password).await
}

pub(crate) async fn hash_password_with_gate(
    gate: &PasswordGate,
    password: &str,
) -> Result<String, StoreError> {
    let owned = password.to_owned();
    match gate.run(move || hash_password_blocking(&owned)).await {
        Ok(Ok(phc)) => Ok(phc),
        Ok(Err(e)) => Err(e),
        Err(PasswordOpError::CapacityTimeout) => Err(StoreError::Conflict(
            "password operation capacity exhausted; retry".into(),
        )),
        Err(PasswordOpError::WorkerFailed) => {
            Err(StoreError::Config("password hashing task failed".into()))
        }
    }
}

/// Synchronous constant-time verify against a stored PHC string.
pub fn verify_password_blocking(password: &str, phc: &str) -> bool {
    match PasswordHash::new(phc) {
        Ok(parsed) => argon2()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// Verify a password off the async runtime. Capacity timeouts fail closed
/// (`false`, i.e. indistinguishable from invalid credentials).
pub async fn verify_password(password: &str, phc: &str) -> bool {
    verify_password_with_gate(password_gate(), password, phc).await
}

async fn verify_password_with_gate(gate: &PasswordGate, password: &str, phc: &str) -> bool {
    let pw = password.to_owned();
    let phc = phc.to_owned();
    gate.run(move || verify_password_blocking(&pw, &phc))
        .await
        .unwrap_or(false)
}

fn dummy_phc() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        // Random per-process secret with a fixed salt: no caller-supplied password
        // can ever match the dummy hash, while the cost stays identical.
        let mut secret = [0u8; 32];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut secret);
        let secret_hex = hex::encode(secret);
        let salt = SaltString::encode_b64(b"tinsley-dummy-16").expect("16-byte dummy salt");
        argon2()
            .hash_password(secret_hex.as_bytes(), &salt)
            .expect("dummy hash")
            .to_string()
    })
}

/// Verify against the fixed dummy hash with the same parameters and cost, so
/// unknown usernames and wrong passwords have comparable timing. The dummy
/// hash is built lazily inside the bounded blocking worker (never on an async
/// runtime thread) and consumes the same permit as a real verification.
pub async fn verify_dummy_password(password: &str) -> bool {
    verify_dummy_password_with_gate(password_gate(), password).await
}

async fn verify_dummy_password_with_gate(gate: &PasswordGate, password: &str) -> bool {
    let pw = password.to_owned();
    gate.run(move || verify_password_blocking(&pw, dummy_phc()))
        .await
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phc_has_expected_parameters_and_verifies() {
        let phc = hash_password_blocking("correct horse battery staple").unwrap();
        assert!(phc.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"), "{phc}");
        let parsed = PasswordHash::new(&phc).unwrap();
        assert_eq!(parsed.salt.unwrap().as_str().len(), 22); // 16 bytes, base64 (unpadded)
        assert_eq!(parsed.hash.unwrap().len(), 32); // 32-byte output
        assert!(verify_password_blocking(
            "correct horse battery staple",
            &phc
        ));
        assert!(!verify_password_blocking(
            "correct horse battery staple!",
            &phc
        ));
        assert!(!verify_password_blocking("wrong", &phc));
    }

    #[test]
    fn salts_are_unique() {
        let a = hash_password_blocking("same password here").unwrap();
        let b = hash_password_blocking("same password here").unwrap();
        assert_ne!(a, b);
        assert!(verify_password_blocking("same password here", &a));
        assert!(verify_password_blocking("same password here", &b));
    }

    #[test]
    fn password_policy_bounds() {
        assert!(validate_password("short", "alice").is_err());
        assert!(validate_password("9chars123", "alice").is_err());
        assert!(validate_password("10chars123", "alice").is_ok());
        let long_ok = "a".repeat(128);
        assert!(validate_password(&long_ok, "alice").is_ok());
        let too_long = "a".repeat(129);
        assert!(validate_password(&too_long, "alice").is_err());
        assert!(validate_password("alicealice", "alice").is_err());
        assert!(validate_password("password123", "alice").is_err());
        assert!(validate_password("password\u{0000}1234", "alice").is_err());
    }

    #[test]
    fn dummy_hash_is_stable_and_never_verifies_a_random_password() {
        let a = dummy_phc();
        let b = dummy_phc();
        assert_eq!(a, b);
        assert!(a.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"));
        assert!(!verify_password_blocking(
            "tinsley-dummy-password-not-a-real-credential",
            a
        ));
        assert!(!verify_password_blocking("", a));
    }

    #[test]
    fn malformed_phc_fails_closed() {
        assert!(!verify_password_blocking("whatever", "not-a-phc"));
        assert!(!verify_password_blocking("whatever", ""));
    }

    #[test]
    fn password_gate_defaults_and_argon2_parameters_are_fixed() {
        assert_eq!(PASSWORD_MAX_CONCURRENT_OPS, 4);
        assert_eq!(PASSWORD_OP_ACQUIRE_TIMEOUT, Duration::from_secs(10));
        assert_eq!(password_gate().limit(), PASSWORD_MAX_CONCURRENT_OPS);
        assert_eq!(ARGON2_M_COST_KIB, 65_536);
        assert_eq!(ARGON2_T_COST, 3);
        assert_eq!(ARGON2_P_COST, 1);
        assert_eq!(ARGON2_SALT_LEN, 16);
        assert_eq!(ARGON2_OUTPUT_LEN, 32);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn password_gate_bounds_in_flight_ops_without_deadlock() {
        use std::sync::{Condvar, Mutex};

        let gate = Arc::new(PasswordGate::new(2, Duration::from_secs(5)));
        let started = Arc::new((Mutex::new(0usize), Condvar::new()));
        let released = Arc::new((Mutex::new(false), Condvar::new()));
        let mut handles = Vec::new();
        for _ in 0..6 {
            let gate = Arc::clone(&gate);
            let started = Arc::clone(&started);
            let released = Arc::clone(&released);
            handles.push(tokio::spawn(async move {
                gate.run(move || {
                    let (lock, cv) = &*started;
                    {
                        let mut n = lock.lock().unwrap();
                        *n += 1;
                        cv.notify_all();
                    }
                    let (lock, cv) = &*released;
                    let mut done = lock.lock().unwrap();
                    while !*done {
                        done = cv.wait(done).unwrap();
                    }
                    "ok"
                })
                .await
            }));
        }

        // Wait until both permits are demonstrably occupied by blocked work.
        let (lock, cv) = &*started;
        let mut n = lock.lock().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while *n < 2 {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(!remaining.is_zero(), "gate did not start two operations");
            let (guard, _) = cv.wait_timeout(n, remaining).unwrap();
            n = guard;
        }
        drop(n);
        assert_eq!(gate.in_flight(), 2);
        assert_eq!(gate.max_in_flight(), 2);

        // Release the blockers; queued operations must drain and finish.
        {
            let (lock, cv) = &*released;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        for h in handles {
            let res = tokio::time::timeout(Duration::from_secs(5), h)
                .await
                .expect("password gate deadlocked")
                .unwrap();
            assert_eq!(res, Ok("ok"));
        }
        assert_eq!(gate.max_in_flight(), 2);
        assert_eq!(gate.in_flight(), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn saturated_gate_times_out_and_fails_closed_with_safe_errors() {
        let phc = hash_password_blocking("correct horse battery staple").unwrap();
        let gate = Arc::new(PasswordGate::new(1, Duration::from_millis(75)));
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let holder_gate = Arc::clone(&gate);
        let holder = tokio::spawn(async move {
            holder_gate
                .run(move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.blocking_recv();
                    "released"
                })
                .await
        });
        started_rx.await.unwrap();
        assert_eq!(gate.in_flight(), 1);

        let secret = "CAPACITY-TIMEOUT-SECRET-123";
        let err = hash_password_with_gate(&gate, secret)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)));
        assert!(!err.to_string().contains(secret));
        assert!(!format!("{err:?}").contains(secret));

        // Verification fails closed (false), indistinguishable from bad creds.
        assert!(!verify_password_with_gate(&gate, "correct horse battery staple", &phc).await);
        assert!(!verify_dummy_password_with_gate(&gate, secret).await);

        let _ = release_tx.send(());
        assert_eq!(holder.await.unwrap(), Ok("released"));
        assert_eq!(gate.in_flight(), 0);
        // Capacity returns after the permit is released.
        assert!(verify_password_with_gate(&gate, "correct horse battery staple", &phc).await);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn simultaneous_legitimate_password_ops_complete_under_limit() {
        let gate = Arc::new(PasswordGate::new(2, Duration::from_secs(10)));
        let mut handles = Vec::new();
        for i in 0..4 {
            let gate = Arc::clone(&gate);
            handles.push(tokio::spawn(async move {
                let pw = format!("legit-password-{i}-x");
                let phc = hash_password_with_gate(&gate, &pw).await?;
                assert!(phc.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"));
                assert!(verify_password_with_gate(&gate, &pw, &phc).await);
                Ok::<(), StoreError>(())
            }));
        }
        for h in handles {
            tokio::time::timeout(Duration::from_secs(20), h)
                .await
                .expect("simultaneous password op timed out")
                .unwrap()
                .unwrap();
        }
        assert!(gate.max_in_flight() <= 2);
        assert_eq!(gate.in_flight(), 0);
    }
}

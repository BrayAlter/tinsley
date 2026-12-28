//! Argon2id PHC hashing/verification with off-runtime execution.
//!
//! Parameters (approved): Argon2id v0x13, m=65536 KiB, t=3, p=1, 16-byte random
//! salt, 32-byte output. Passwords are never logged, formatted or returned in
//! errors; only the PHC string is stored.

use std::sync::OnceLock;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

use crate::error::StoreError;

pub const PASSWORD_MIN_CHARS: usize = 10;
pub const PASSWORD_MAX_BYTES: usize = 128;
pub const ARGON2_M_COST_KIB: u32 = 65_536;
pub const ARGON2_T_COST: u32 = 3;
pub const ARGON2_P_COST: u32 = 1;
pub const ARGON2_SALT_LEN: usize = 16;
pub const ARGON2_OUTPUT_LEN: usize = 32;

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
    let owned = password.to_owned();
    tokio::task::spawn_blocking(move || hash_password_blocking(&owned))
        .await
        .map_err(|e| StoreError::Config(format!("password hashing task failed: {e}")))?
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

/// Verify a password off the async runtime.
pub async fn verify_password(password: &str, phc: &str) -> bool {
    let pw = password.to_owned();
    let phc = phc.to_owned();
    tokio::task::spawn_blocking(move || verify_password_blocking(&pw, &phc))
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
/// unknown usernames and wrong passwords have comparable timing.
pub async fn verify_dummy_password(password: &str) -> bool {
    let pw = password.to_owned();
    let phc = dummy_phc().to_owned();
    tokio::task::spawn_blocking(move || verify_password_blocking(&pw, &phc))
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
}

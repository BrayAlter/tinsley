//! Random bearer tokens and their storage hashes.
//!
//! Raw tokens (invite codes, enrollment tickets, service tokens) are returned to
//! the caller exactly once; only the SHA-256 hex digest is stored.

use rand::RngCore;
use sha2::{Digest, Sha256};

pub const INVITE_TOKEN_PREFIX: &str = "tinv_";
pub const ENROLLMENT_TOKEN_PREFIX: &str = "tenr_";
pub const SERVICE_TOKEN_PREFIX: &str = "tsvc_";

/// Generate a 256-bit random token with the given prefix.
pub fn random_token(prefix: &str) -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("{prefix}{}", hex::encode(bytes))
}

/// SHA-256 hex digest used for token/code lookup columns.
pub fn hash_token(token: &str) -> String {
    sha256_hex(token.as_bytes())
}

/// SHA-256 hex digest of arbitrary bytes.
pub fn sha256_hex(input: &[u8]) -> String {
    hex::encode(Sha256::digest(input))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_hashed() {
        let a = random_token(INVITE_TOKEN_PREFIX);
        let b = random_token(INVITE_TOKEN_PREFIX);
        assert!(a.starts_with("tinv_"));
        assert_eq!(a.len(), INVITE_TOKEN_PREFIX.len() + 64);
        assert_ne!(a, b);
        let h = hash_token(&a);
        assert_eq!(h.len(), 64);
        assert!(!h.contains(&a[INVITE_TOKEN_PREFIX.len()..]));
        assert_ne!(h, hash_token(&b));
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

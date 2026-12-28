//! Strict ASCII username normalization and display-name validation.
//!
//! Rules (approved G2 account/auth design):
//! - trim leading/trailing whitespace, lowercase ASCII;
//! - `^[a-z0-9][a-z0-9._-]{2,31}$` (3..=32 bytes);
//! - no trailing dot, no consecutive dots;
//! - reserved names/prefixes rejected (`admin`, `administrator`, `gm`, `mod`,
//!   `moderator`, `official`, `support`, `server`, `system`);
//! - non-ASCII input is rejected outright (no Unicode fold/NFKC ambiguity).
//! The display form (original capitalization) is validated separately and must
//! normalize to the same login handle.

use crate::error::StoreError;

pub const USERNAME_MIN_LEN: usize = 3;
pub const USERNAME_MAX_LEN: usize = 32;

/// Reserved names and prefixes (case-insensitive, matched on normalized form).
pub const RESERVED_PREFIXES: &[&str] = &[
    "admin",
    "administrator",
    "gm",
    "mod",
    "moderator",
    "official",
    "support",
    "server",
    "system",
];

/// Normalize a raw login name into `username_norm`.
pub fn normalize_username(raw: &str) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return Err(StoreError::InvalidUsername);
    }
    let lower = trimmed.to_ascii_lowercase();
    validate_username_norm(&lower)?;
    Ok(lower)
}

/// Validate an already-normalized login handle.
pub fn validate_username_norm(norm: &str) -> Result<(), StoreError> {
    let bytes = norm.as_bytes();
    if bytes.len() < USERNAME_MIN_LEN || bytes.len() > USERNAME_MAX_LEN {
        return Err(StoreError::InvalidUsername);
    }
    if !norm.is_ascii() {
        return Err(StoreError::InvalidUsername);
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(StoreError::InvalidUsername);
    }
    for &b in bytes {
        let ok =
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_' || b == b'-';
        if !ok {
            return Err(StoreError::InvalidUsername);
        }
    }
    if bytes[bytes.len() - 1] == b'.' {
        return Err(StoreError::InvalidUsername);
    }
    if norm.contains("..") {
        return Err(StoreError::InvalidUsername);
    }
    if is_reserved(norm) {
        return Err(StoreError::InvalidUsername);
    }
    Ok(())
}

/// True when the normalized name equals or starts with a reserved name/prefix.
pub fn is_reserved(norm: &str) -> bool {
    RESERVED_PREFIXES
        .iter()
        .any(|r| norm == *r || norm.starts_with(r))
}

/// Validate the display form. When `display` is `None`, the trimmed raw input
/// is used. The display form must normalize to the same handle as `raw`.
pub fn display_name_for(raw: &str, display: Option<&str>) -> Result<String, StoreError> {
    let source = match display {
        Some(d) => d.trim(),
        None => raw.trim(),
    };
    if source.is_empty() || !source.is_ascii() {
        return Err(StoreError::InvalidUsername);
    }
    if source.chars().any(|c| c.is_ascii_control()) {
        return Err(StoreError::InvalidUsername);
    }
    if source.chars().count() > USERNAME_MAX_LEN {
        return Err(StoreError::InvalidUsername);
    }
    let norm_display = normalize_username(source)?;
    let norm_raw = normalize_username(raw)?;
    if norm_display != norm_raw {
        return Err(StoreError::InvalidUsername);
    }
    Ok(source.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_and_lowercases() {
        assert_eq!(normalize_username("  Alice_01 ").unwrap(), "alice_01");
        assert_eq!(normalize_username("ALICE").unwrap(), "alice");
        assert_eq!(normalize_username("a.b-c_d").unwrap(), "a.b-c_d");
        assert_eq!(normalize_username("1player").unwrap(), "1player");
    }

    #[test]
    fn rejects_short_long_and_bad_shapes() {
        for bad in [
            "", "  ", "ab", "a", "-abc", ".abc", "_abc", "abc.", "a..b", "a b", "a/b", "a\\b",
            "a:b", "a@b",
        ] {
            assert!(normalize_username(bad).is_err(), "expected reject: {bad:?}");
        }
        assert!(normalize_username(&"a".repeat(33)).is_err());
        assert!(normalize_username(&"a".repeat(32)).is_ok());
        assert!(normalize_username(&"a".repeat(2)).is_err());
    }

    #[test]
    fn rejects_non_ascii() {
        for bad in ["álice", "alíce", "ａlice", "alice\u{200b}", "alicé"] {
            assert!(normalize_username(bad).is_err(), "expected reject: {bad:?}");
        }
    }

    #[test]
    fn rejects_reserved_names_and_prefixes() {
        for bad in [
            "admin",
            "admin1",
            "administrator",
            "administrator_x",
            "admins",
            "gm",
            "gmuser",
            "gman",
            "mod",
            "moderator",
            "moderator1",
            "mods",
            "official",
            "official01",
            "support",
            "support_team",
            "server",
            "server1",
            "system",
            "systemic",
        ] {
            assert!(
                normalize_username(bad).is_err(),
                "expected reserved reject: {bad}"
            );
        }
        // Not reserved: names that merely contain a reserved token.
        assert!(normalize_username("myadmin").is_ok());
        assert!(normalize_username("player1").is_ok());
    }

    #[test]
    fn display_name_preserves_case_and_must_match() {
        assert_eq!(display_name_for("  Alice  ", None).unwrap(), "Alice");
        assert_eq!(display_name_for("alice", Some("ALICE")).unwrap(), "ALICE");
        assert!(display_name_for("alice", Some("bob")).is_err());
        assert!(display_name_for("alice", Some("")).is_err());
        assert!(display_name_for("alice", Some("alice\u{0000}")).is_err());
    }
}

//! `tinsley-store`: shared persistence crate for Tinsley Phase III.
//!
//! Provides the PostgreSQL schema (embedded forward-only migrations under
//! `migrations/`), pool/health/schema-version checks, account + credential
//! commands (registration, invites, service clients, enrollment tickets),
//! Welcome Mail templates and the session lease/fencing commands.
//!
//! This crate depends on no server or Blueprint module.

pub mod accounts;
pub mod audit;
pub mod error;
pub mod g3;
pub mod id;
pub mod password;
pub mod session;
pub mod store;
pub mod tokens;
pub mod username;
pub mod welcome;

pub use accounts::{
    role_id_for, AccountStatus, AccountStatusChange, AccountSummary, CreatedServiceClient,
    IssuedEnrollmentTicket, IssuedInvite, RedeemEnrollmentResponse, RegisterAccountRequest,
    RegisterAccountResponse, ServicePrincipal, WelcomeSnapshot,
};
pub use audit::{audit_append, verify_audit_chain, AuditChainStatus};
pub use error::StoreError;
pub use g3::{
    G3CommitResult, G3WriteOptions, G3_STATE_SCHEMA_VERSION,
};
pub use id::{AccountId, Revision};
pub use password::{
    hash_password, hash_password_blocking, validate_password, verify_dummy_password,
    verify_password, verify_password_blocking, ARGON2_M_COST_KIB, ARGON2_OUTPUT_LEN, ARGON2_P_COST,
    ARGON2_SALT_LEN, ARGON2_T_COST, PASSWORD_MAX_BYTES, PASSWORD_MIN_CHARS,
};
pub use session::{
    CleanupReport, LoginOutcome, SecondLoginPolicy, ServerInstanceInfo, SessionLease,
    LOGIN_MAX_FREE_ATTEMPTS,
};
pub use store::{
    expected_schema_version, migrator, run_migrations, HealthReport, MigrationReport, Store,
    StoreConfig, DEFAULT_ACQUIRE_TIMEOUT, DEFAULT_APPLICATION_NAME,
    DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT_MS, DEFAULT_IDLE_TIMEOUT, DEFAULT_LOCK_TIMEOUT_MS,
    DEFAULT_MAX_LIFETIME, DEFAULT_STATEMENT_TIMEOUT_MS,
};
pub use tokens::{hash_token, random_token, sha256_hex};
pub use username::{
    display_name_for, is_reserved, normalize_username, validate_username_norm, RESERVED_PREFIXES,
    USERNAME_MAX_LEN, USERNAME_MIN_LEN,
};
pub use welcome::{
    RegistrationPolicy, WelcomeActiveState, WelcomeTemplate, WelcomeTemplateRevision,
};

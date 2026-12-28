//! Server instance registration, session leases, login with password and the
//! revision/lease fence used by every mutating player command.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use crate::error::StoreError;
use crate::id::{AccountId, Revision};
use crate::password::{verify_dummy_password, verify_password};
use crate::store::Store;
use crate::username::normalize_username;
use crate::AccountStatus;

/// Second-login behaviour when an active, unexpired lease already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondLoginPolicy {
    /// New login replaces the old lease; the old session id is invalid immediately.
    Takeover,
    /// New login fails with `SessionActive` while the existing lease is valid.
    Reject,
}

/// Session lease returned by login and verified on every command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLease {
    pub account_id: AccountId,
    pub session_id: Uuid,
    pub instance_id: Uuid,
    pub conn_id: i64,
    /// Revision the session has seen/acknowledged (`ops.account_sessions.revision_seen`).
    pub revision_seen: Revision,
    pub lease_expires_at: DateTime<Utc>,
    pub role_id: i64,
    pub username_norm: String,
    pub username_display: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginOutcome {
    pub lease: SessionLease,
    pub status: AccountStatus,
    pub must_change: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CleanupReport {
    pub revoked_sessions: u64,
    pub removed_instances: u64,
}

/// Failed-attempt threshold before `locked_until` is applied (design: 5 free attempts).
pub const LOGIN_MAX_FREE_ATTEMPTS: i32 = 5;
const LEASE_SECS_MAX: i64 = 86_400;

impl Store {
    // -----------------------------------------------------------------------
    // server instances
    // -----------------------------------------------------------------------

    /// Register this process as a server instance and return its id.
    pub async fn register_server_instance(
        &self,
        kind: &str,
        pid: Option<i32>,
        binary_sha256: Option<&str>,
        listen_ports: Value,
    ) -> Result<Uuid, StoreError> {
        if !matches!(kind, "server" | "blueprint" | "tools") {
            return Err(StoreError::Config(format!(
                "process kind must be server|blueprint|tools, got {kind}"
            )));
        }
        if !listen_ports.is_object() {
            return Err(StoreError::Config(
                "listen_ports must be a JSON object".into(),
            ));
        }
        if let Some(sha) = binary_sha256 {
            if !sha.is_empty() && (!sha.is_ascii() || sha.len() > 128) {
                return Err(StoreError::Config("binary_sha256 is invalid".into()));
            }
        }
        let instance_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO ops.server_instances \
             (instance_id, process_kind, pid, binary_sha256, listen_ports) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(instance_id)
        .bind(kind)
        .bind(pid)
        .bind(binary_sha256.filter(|s| !s.is_empty()))
        .bind(listen_ports)
        .execute(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        Ok(instance_id)
    }

    /// Refresh an instance heartbeat. Returns the new `beat_at`.
    pub async fn heartbeat_instance(&self, instance_id: Uuid) -> Result<DateTime<Utc>, StoreError> {
        let beat: Option<DateTime<Utc>> = sqlx::query_scalar(
            "UPDATE ops.server_instances SET beat_at = now() WHERE instance_id = $1 RETURNING beat_at",
        )
        .bind(instance_id)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        beat.ok_or(StoreError::NotFound)
    }

    /// Startup cleanup: revoke active leases that are expired or owned by an
    /// instance whose heartbeat is older than `stale_after`; drop leftover
    /// revoked/released session rows and stale instances that no longer own an
    /// active lease.
    pub async fn cleanup_stale_sessions(
        &self,
        stale_after: Duration,
    ) -> Result<CleanupReport, StoreError> {
        let secs = (stale_after.as_secs_f64()).max(0.001);
        let mut tx = self.begin().await?;
        let revoked_sessions = sqlx::query(
            "UPDATE ops.account_sessions s SET state = 'revoked' \
             WHERE s.state = 'active' AND (s.lease_expires_at <= now() \
               OR EXISTS (SELECT 1 FROM ops.server_instances i \
                          WHERE i.instance_id = s.instance_id \
                            AND i.beat_at < now() - make_interval(secs => $1)))",
        )
        .bind(secs)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        sqlx::query(
            "DELETE FROM ops.account_sessions s USING ops.server_instances i \
             WHERE s.instance_id = i.instance_id AND s.state <> 'active' \
               AND i.beat_at < now() - make_interval(secs => $1)",
        )
        .bind(secs)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let removed_instances = sqlx::query(
            "DELETE FROM ops.server_instances i \
             WHERE i.beat_at < now() - make_interval(secs => $1) \
               AND NOT EXISTS (SELECT 1 FROM ops.account_sessions s WHERE s.instance_id = i.instance_id)",
        )
        .bind(secs)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(CleanupReport {
            revoked_sessions,
            removed_instances,
        })
    }

    /// Look up an instance row.
    pub async fn get_server_instance(
        &self,
        instance_id: Uuid,
    ) -> Result<ServerInstanceInfo, StoreError> {
        let row = sqlx::query(
            "SELECT instance_id, process_kind, pid, binary_sha256, started_at, beat_at \
             FROM ops.server_instances WHERE instance_id = $1",
        )
        .bind(instance_id)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?
        .ok_or(StoreError::NotFound)?;
        Ok(ServerInstanceInfo {
            instance_id: row.try_get("instance_id")?,
            process_kind: row.try_get("process_kind")?,
            pid: row.try_get("pid")?,
            binary_sha256: row.try_get("binary_sha256")?,
            started_at: row.try_get("started_at")?,
            beat_at: row.try_get("beat_at")?,
        })
    }

    // -----------------------------------------------------------------------
    // login
    // -----------------------------------------------------------------------

    /// Password login. Never creates an account. Unknown user, wrong password,
    /// invalid username and lockout all return `InvalidCredentials` with a
    /// dummy-hash verification so timing stays comparable. Suspended/disabled/
    /// deleted/invited accounts return `AccountInactive` only after a correct
    /// password, so status is not disclosed to password guessers.
    pub async fn login_with_password(
        &self,
        username: &str,
        password: &str,
        instance_id: Uuid,
        conn_id: i64,
        policy: SecondLoginPolicy,
        lease_secs: i64,
    ) -> Result<LoginOutcome, StoreError> {
        if !(0..=LEASE_SECS_MAX).contains(&lease_secs) {
            return Err(StoreError::Config(
                "lease_secs must be 0..=86400 (0 creates an immediately expired lease)".into(),
            ));
        }
        if password.is_empty() {
            verify_dummy_password(password).await;
            return Err(StoreError::InvalidCredentials);
        }
        let norm = match normalize_username(username) {
            Ok(n) => n,
            Err(_) => {
                verify_dummy_password(password).await;
                return Err(StoreError::InvalidCredentials);
            }
        };

        // Read-only phase outside any lock: verify the credential off-runtime.
        let row = sqlx::query(
            "SELECT a.account_id, a.username_norm, a.username_display, a.role_id, a.status, \
                    a.state_rev, c.phc, c.locked_until, c.must_change \
             FROM game.accounts a LEFT JOIN game.account_credentials c \
               ON c.account_id = a.account_id \
             WHERE a.username_norm = $1",
        )
        .bind(&norm)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;

        let Some(row) = row else {
            verify_dummy_password(password).await;
            return Err(StoreError::InvalidCredentials);
        };
        let account_id: AccountId = row.try_get("account_id")?;
        let phc: Option<String> = row.try_get("phc")?;
        let locked_until: Option<DateTime<Utc>> = row.try_get("locked_until")?;
        let Some(phc) = phc else {
            // Invited account without credential.
            verify_dummy_password(password).await;
            return Err(StoreError::InvalidCredentials);
        };
        if matches!(locked_until, Some(t) if t > Utc::now()) {
            verify_dummy_password(password).await;
            return Err(StoreError::InvalidCredentials);
        }

        if !verify_password(password, &phc).await {
            // Record the failure with exponential backoff after the free attempts.
            sqlx::query(
                "UPDATE game.account_credentials \
                 SET failed_attempts = failed_attempts + 1, \
                     locked_until = CASE WHEN failed_attempts + 1 >= $2 \
                       THEN now() + make_interval(secs => LEAST(60.0, power(2.0, \
                            (failed_attempts + 1 - $2)::double precision))) \
                       ELSE locked_until END \
                 WHERE account_id = $1",
            )
            .bind(account_id)
            .bind(LOGIN_MAX_FREE_ATTEMPTS)
            .execute(self.pool())
            .await
            .map_err(StoreError::from_sqlx)?;
            return Err(StoreError::InvalidCredentials);
        }

        // Transaction phase: lock the account row (per-account writer gate).
        let mut tx = self.begin().await?;
        let acc = sqlx::query(
            "SELECT status, state_rev, username_norm, username_display, role_id \
             FROM game.accounts WHERE account_id = $1 FOR UPDATE",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .ok_or(StoreError::InvalidCredentials)?;
        let status_s: String = acc.try_get("status")?;
        let state_rev: i64 = acc.try_get("state_rev")?;
        let username_norm: String = acc.try_get("username_norm")?;
        let username_display: String = acc.try_get("username_display")?;
        let role_id: i64 = acc.try_get("role_id")?;
        if status_s != "active" {
            return Err(StoreError::AccountInactive);
        }
        let cred = sqlx::query(
            "SELECT locked_until, must_change FROM game.account_credentials WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let Some(cred) = cred else {
            return Err(StoreError::InvalidCredentials);
        };
        let locked_until: Option<DateTime<Utc>> = cred.try_get("locked_until")?;
        let must_change: bool = cred.try_get("must_change")?;
        if matches!(locked_until, Some(t) if t > Utc::now()) {
            return Err(StoreError::InvalidCredentials);
        }
        // Successful login resets failure counters.
        sqlx::query(
            "UPDATE game.account_credentials SET failed_attempts = 0, locked_until = NULL \
             WHERE account_id = $1",
        )
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        let instance_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM ops.server_instances WHERE instance_id = $1)",
        )
        .bind(instance_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if !instance_exists {
            return Err(StoreError::NotFound);
        }

        let existing = sqlx::query(
            "SELECT state, lease_expires_at FROM ops.account_sessions \
             WHERE account_id = $1 FOR UPDATE",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        let session_id = Uuid::now_v7();
        match existing {
            Some(sess) => {
                let state: String = sess.try_get("state")?;
                let lease_exp: DateTime<Utc> = sess.try_get("lease_expires_at")?;
                let is_live = state == "active" && lease_exp > Utc::now();
                if is_live && policy == SecondLoginPolicy::Reject {
                    return Err(StoreError::SessionActive);
                }
                // Takeover, or replace an expired/revoked/released lease.
                sqlx::query(
                    "UPDATE ops.account_sessions \
                     SET session_id = $2, instance_id = $3, conn_id = $4, revision_seen = $5, \
                         created_at = now(), last_seen_at = now(), \
                         lease_expires_at = now() + make_interval(secs => $6), state = 'active' \
                     WHERE account_id = $1",
                )
                .bind(account_id)
                .bind(session_id)
                .bind(instance_id)
                .bind(conn_id)
                .bind(state_rev)
                .bind(lease_secs as f64)
                .execute(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO ops.account_sessions \
                     (account_id, session_id, instance_id, conn_id, revision_seen, \
                      created_at, last_seen_at, lease_expires_at, state) \
                     VALUES ($1, $2, $3, $4, $5, now(), now(), \
                             now() + make_interval(secs => $6), 'active')",
                )
                .bind(account_id)
                .bind(session_id)
                .bind(instance_id)
                .bind(conn_id)
                .bind(state_rev)
                .bind(lease_secs as f64)
                .execute(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
            }
        }
        let lease_expires_at: DateTime<Utc> = sqlx::query_scalar(
            "SELECT lease_expires_at FROM ops.account_sessions WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;

        Ok(LoginOutcome {
            lease: SessionLease {
                account_id,
                session_id,
                instance_id,
                conn_id,
                revision_seen: Revision(state_rev),
                lease_expires_at,
                role_id,
                username_norm,
                username_display,
            },
            status: AccountStatus::Active,
            must_change,
        })
    }

    // -----------------------------------------------------------------------
    // lease maintenance
    // -----------------------------------------------------------------------

    /// Release a lease on disconnect. Only releases when the lease's session id
    /// still owns the row (old superseded sessions cannot release the new one).
    pub async fn release_session(&self, lease: &SessionLease) -> Result<bool, StoreError> {
        let rows = sqlx::query(
            "UPDATE ops.account_sessions SET state = 'released', last_seen_at = now() \
             WHERE account_id = $1 AND session_id = $2 AND state = 'active'",
        )
        .bind(lease.account_id)
        .bind(lease.session_id)
        .execute(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected();
        Ok(rows == 1)
    }

    /// Extend an active, non-superseded, unexpired lease. Returns the new expiry.
    pub async fn heartbeat_session(
        &self,
        lease: &SessionLease,
        lease_secs: i64,
    ) -> Result<DateTime<Utc>, StoreError> {
        if !(0..=LEASE_SECS_MAX).contains(&lease_secs) {
            return Err(StoreError::Config("lease_secs must be 0..=86400".into()));
        }
        let mut tx = self.begin().await?;
        let row = sqlx::query(
            "SELECT s.session_id, s.state, s.lease_expires_at, a.status \
             FROM ops.account_sessions s JOIN game.accounts a ON a.account_id = s.account_id \
             WHERE s.account_id = $1 FOR UPDATE OF s",
        )
        .bind(lease.account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let Some(row) = row else {
            return Err(StoreError::SessionSuperseded);
        };
        let session_id: Uuid = row.try_get("session_id")?;
        let state: String = row.try_get("state")?;
        let lease_exp: DateTime<Utc> = row.try_get("lease_expires_at")?;
        let status_s: String = row.try_get("status")?;
        if session_id != lease.session_id || state != "active" {
            return Err(StoreError::SessionSuperseded);
        }
        if lease_exp <= Utc::now() {
            return Err(StoreError::SessionExpired);
        }
        if status_s != "active" {
            return Err(StoreError::AccountInactive);
        }
        let new_exp: DateTime<Utc> = sqlx::query_scalar(
            "UPDATE ops.account_sessions \
             SET last_seen_at = now(), lease_expires_at = now() + make_interval(secs => $3) \
             WHERE account_id = $1 AND session_id = $2 AND state = 'active' \
             RETURNING lease_expires_at",
        )
        .bind(lease.account_id)
        .bind(lease.session_id)
        .bind(lease_secs as f64)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(new_exp)
    }

    /// Verify that `lease` still owns the active, unexpired session for an
    /// active account and that its `revision_seen` is current. Returns a
    /// refreshed lease or `SessionSuperseded` / `SessionExpired` /
    /// `AccountInactive` / `StaleRevision`.
    pub async fn verify_session(&self, lease: &SessionLease) -> Result<SessionLease, StoreError> {
        let row = sqlx::query(
            "SELECT s.session_id, s.instance_id, s.conn_id, s.revision_seen, s.lease_expires_at, \
                    s.state, a.status, a.role_id, a.username_norm, a.username_display \
             FROM ops.account_sessions s JOIN game.accounts a ON a.account_id = s.account_id \
             WHERE s.account_id = $1",
        )
        .bind(lease.account_id)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        let Some(row) = row else {
            return Err(StoreError::SessionSuperseded);
        };
        let session_id: Uuid = row.try_get("session_id")?;
        let state: String = row.try_get("state")?;
        let lease_exp: DateTime<Utc> = row.try_get("lease_expires_at")?;
        let revision_seen: i64 = row.try_get("revision_seen")?;
        let status_s: String = row.try_get("status")?;
        if session_id != lease.session_id || state != "active" {
            return Err(StoreError::SessionSuperseded);
        }
        if lease_exp <= Utc::now() {
            return Err(StoreError::SessionExpired);
        }
        if status_s != "active" {
            return Err(StoreError::AccountInactive);
        }
        if revision_seen != lease.revision_seen.0 {
            return Err(StoreError::StaleRevision {
                expected: Some(lease.revision_seen),
                actual: Revision(revision_seen),
            });
        }
        Ok(SessionLease {
            account_id: lease.account_id,
            session_id,
            instance_id: row.try_get("instance_id")?,
            conn_id: row.try_get("conn_id")?,
            revision_seen: Revision(revision_seen),
            lease_expires_at: lease_exp,
            role_id: row.try_get("role_id")?,
            username_norm: row.try_get("username_norm")?,
            username_display: row.try_get("username_display")?,
        })
    }

    // -----------------------------------------------------------------------
    // fencing
    // -----------------------------------------------------------------------

    /// Fence a mutating player command and bump the account's `state_rev`.
    ///
    /// In one transaction: lock the account row, require the lease's
    /// `session_id` to be the current active, unexpired lease for an active
    /// account, require the caller's `revision_seen` to match the session's
    /// recorded revision, require `expected_revision` (when given) to match
    /// `game.accounts.state_rev`, then increment `state_rev` and record it as
    /// the session's `revision_seen`. Superseded/stale sessions fail with
    /// `SessionSuperseded`/`SessionExpired`/`StaleRevision` and cannot mutate.
    /// On success the returned `Revision` is the new revision the caller must
    /// store in its lease.
    pub async fn fence_session_and_bump_revision(
        &self,
        lease: &SessionLease,
        expected_revision: Option<Revision>,
    ) -> Result<Revision, StoreError> {
        let mut tx = self.begin().await?;
        let acc = sqlx::query(
            "SELECT state_rev, status FROM game.accounts WHERE account_id = $1 FOR UPDATE",
        )
        .bind(lease.account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .ok_or(StoreError::NotFound)?;
        let state_rev: i64 = acc.try_get("state_rev")?;
        let status_s: String = acc.try_get("status")?;

        let sess = sqlx::query(
            "SELECT session_id, state, lease_expires_at, revision_seen \
             FROM ops.account_sessions WHERE account_id = $1 FOR UPDATE",
        )
        .bind(lease.account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let Some(sess) = sess else {
            return Err(StoreError::SessionSuperseded);
        };
        let session_id: Uuid = sess.try_get("session_id")?;
        let sstate: String = sess.try_get("state")?;
        let lease_exp: DateTime<Utc> = sess.try_get("lease_expires_at")?;
        let session_revision: i64 = sess.try_get("revision_seen")?;
        if session_id != lease.session_id || sstate != "active" {
            return Err(StoreError::SessionSuperseded);
        }
        if lease_exp <= Utc::now() {
            return Err(StoreError::SessionExpired);
        }
        if status_s != "active" {
            return Err(StoreError::AccountInactive);
        }
        if session_revision != lease.revision_seen.0 {
            return Err(StoreError::StaleRevision {
                expected: Some(lease.revision_seen),
                actual: Revision(session_revision),
            });
        }
        if let Some(expected) = expected_revision {
            if expected.0 != state_rev {
                return Err(StoreError::StaleRevision {
                    expected: Some(expected),
                    actual: Revision(state_rev),
                });
            }
        }

        let new_rev: i64 = sqlx::query_scalar(
            "UPDATE game.accounts SET state_rev = state_rev + 1 WHERE account_id = $1 \
             RETURNING state_rev",
        )
        .bind(lease.account_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        sqlx::query(
            "UPDATE ops.account_sessions SET revision_seen = $2, last_seen_at = now() \
             WHERE account_id = $1 AND session_id = $3 AND state = 'active'",
        )
        .bind(lease.account_id)
        .bind(new_rev)
        .bind(lease.session_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(Revision(new_rev))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInstanceInfo {
    pub instance_id: Uuid,
    pub process_kind: String,
    pub pid: Option<i32>,
    pub binary_sha256: Option<String>,
    pub started_at: DateTime<Utc>,
    pub beat_at: DateTime<Utc>,
}

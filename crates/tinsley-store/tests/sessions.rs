//! Session ownership, lease, takeover/reject, fencing and startup cleanup tests
//! against the real PostgreSQL instance.

mod common;

use chrono::{DateTime, Utc};
use common::*;
use serde_json::json;
use sqlx::Row;
use tinsley_store::*;
use uuid::Uuid;

#[tokio::test]
async fn login_unknown_wrong_password_and_status_failures() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(12345), Some("0123456789abcdef"), json!({"gate": 7000}))
            .await
            .unwrap();

        // Unknown username: generic InvalidCredentials and no account created.
        let unknown = unique_name("t");
        let err = env
            .server
            .login_with_password(&unknown, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::InvalidCredentials), "{err:?}");
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
            .bind(&unknown)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(n, 0, "login must never create an account");

        // Invalid username syntax returns the same generic error.
        let err = env
            .server
            .login_with_password("!!bad!!", TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::InvalidCredentials), "{err:?}");

        let uname = unique_name("t");
        let resp = register_operator(&env, &uname).await.unwrap();

        // Wrong password: same generic variant as unknown user.
        let wrong = env
            .server
            .login_with_password(&uname, "Wrong-Passphrase-2026!", instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(wrong, StoreError::InvalidCredentials), "{wrong:?}");
        let failed: i32 = sqlx::query_scalar("SELECT failed_attempts FROM game.account_credentials WHERE account_id = $1")
            .bind(resp.account_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(failed, 1);

        // Correct login succeeds, returns the stored role id and resets counters.
        let ok = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 7, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("login");
        assert_eq!(ok.lease.account_id, resp.account_id);
        assert_eq!(ok.lease.role_id, resp.role_id);
        assert_eq!(ok.lease.username_norm, uname);
        assert_eq!(ok.lease.username_display, uname);
        assert_eq!(ok.lease.revision_seen, Revision(0));
        assert_eq!(ok.lease.instance_id, instance);
        assert_eq!(ok.lease.conn_id, 7);
        assert_eq!(ok.status, AccountStatus::Active);
        assert!(!ok.must_change);
        assert!(ok.lease.lease_expires_at > Utc::now());
        let failed: i32 = sqlx::query_scalar("SELECT failed_attempts FROM game.account_credentials WHERE account_id = $1")
            .bind(resp.account_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(failed, 0, "successful login resets failed_attempts");

        // Five failures lock the credential; correct password is refused generically.
        for _ in 0..5 {
            let err = env
                .server
                .login_with_password(&uname, "Wrong-Passphrase-2026!", instance, 1, SecondLoginPolicy::Takeover, 60)
                .await
                .unwrap_err();
            assert!(matches!(err, StoreError::InvalidCredentials));
        }
        let (failed, locked): (i32, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT failed_attempts, locked_until FROM game.account_credentials WHERE account_id = $1",
        )
        .bind(resp.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(failed, 5);
        assert!(locked.is_some(), "lockout timestamp set after threshold");
        let locked_out = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(locked_out, StoreError::InvalidCredentials), "locked login is generic: {locked_out:?}");
        // Operator clears the lockout.
        sqlx::query("UPDATE game.account_credentials SET failed_attempts = 0, locked_until = NULL WHERE account_id = $1")
            .bind(resp.account_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        env.server
            .login_with_password(&uname, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("login after lockout cleared");

        // Suspended / disabled / deleted: AccountInactive with correct password,
        // InvalidCredentials with a wrong password (status not disclosed).
        let u2 = unique_name("t");
        let a2 = register_operator(&env, &u2).await.unwrap();
        env.server.set_account_status(a2.account_id, AccountStatusChange::Suspend, TEST_ACTOR, None).await.unwrap();
        let err = env
            .server
            .login_with_password(&u2, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::AccountInactive), "{err:?}");
        let err = env
            .server
            .login_with_password(&u2, "Wrong-Passphrase-2026!", instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::InvalidCredentials), "{err:?}");
        env.server.set_account_status(a2.account_id, AccountStatusChange::Restore, TEST_ACTOR, None).await.unwrap();
        env.server
            .login_with_password(&u2, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("restored account logs in");
        env.server.set_account_status(a2.account_id, AccountStatusChange::Disable, TEST_ACTOR, None).await.unwrap();
        let err = env
            .server
            .login_with_password(&u2, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::AccountInactive), "{err:?}");
        env.server.set_account_status(a2.account_id, AccountStatusChange::Delete, TEST_ACTOR, None).await.unwrap();
        let err = env
            .server
            .login_with_password(&u2, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::AccountInactive), "{err:?}");

        // Missing server instance and invalid lease duration.
        let bogus_instance = Uuid::now_v7();
        let err = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, bogus_instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::NotFound), "{err:?}");
        let err = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, -1)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Config(_)), "{err:?}");

        // lease_secs = 0 creates an immediately expired lease (test hook).
        let expired = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 9, SecondLoginPolicy::Takeover, 0)
            .await
            .unwrap();
        let err = env.server.verify_session(&expired.lease).await.unwrap_err();
        assert!(matches!(err, StoreError::SessionExpired), "{err:?}");
    })
    .await;
}

#[tokio::test]
async fn second_login_takeover_and_reject_policies() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", None, None, json!({}))
            .await
            .unwrap();
        let uname = unique_name("t");
        register_operator(&env, &uname).await.unwrap();

        let first = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                120,
            )
            .await
            .unwrap();
        let lease_a = first.lease.clone();

        // Reject policy while the lease is active.
        let err = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                2,
                SecondLoginPolicy::Reject,
                120,
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::SessionActive), "{err:?}");
        let v = env
            .server
            .verify_session(&lease_a)
            .await
            .expect("lease A still valid");
        assert_eq!(v.session_id, lease_a.session_id);

        // Takeover replaces the old lease immediately.
        let second = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                2,
                SecondLoginPolicy::Takeover,
                120,
            )
            .await
            .unwrap();
        let lease_b = second.lease.clone();
        assert_ne!(lease_b.session_id, lease_a.session_id);
        assert_eq!(lease_b.account_id, lease_a.account_id);
        assert_eq!(lease_b.role_id, lease_a.role_id);

        // Old lease is invalid everywhere and cannot mutate or release the new one.
        assert!(matches!(
            env.server.verify_session(&lease_a).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease_a, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server.heartbeat_session(&lease_a, 120).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(
            !env.server.release_session(&lease_a).await.unwrap(),
            "superseded lease must not release the new lease"
        );
        let v = env.server.verify_session(&lease_b).await.unwrap();
        assert_eq!(
            v.revision_seen,
            Revision(0),
            "superseded session could not bump the revision"
        );
        let rev = env
            .server
            .fence_session_and_bump_revision(&lease_b, Some(Revision(0)))
            .await
            .unwrap();
        assert_eq!(rev, Revision(1));

        // Release -> Reject login allowed; new lease sees the bumped revision.
        assert!(env.server.release_session(&lease_b).await.unwrap());
        assert!(matches!(
            env.server.verify_session(&lease_b).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease_b, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));
        let third = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                3,
                SecondLoginPolicy::Reject,
                120,
            )
            .await
            .expect("released lease permits Reject login");
        assert_eq!(third.lease.revision_seen, Revision(1));
        assert_ne!(third.lease.session_id, lease_b.session_id);

        // Expired lease: Reject login replaces it; old lease cannot fence/heartbeat.
        let exp = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                4,
                SecondLoginPolicy::Takeover,
                0,
            )
            .await
            .unwrap();
        assert!(matches!(
            env.server.verify_session(&exp.lease).await,
            Err(StoreError::SessionExpired)
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&exp.lease, None)
                .await,
            Err(StoreError::SessionExpired)
        ));
        assert!(matches!(
            env.server.heartbeat_session(&exp.lease, 60).await,
            Err(StoreError::SessionExpired)
        ));
        let fresh = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                5,
                SecondLoginPolicy::Reject,
                120,
            )
            .await
            .expect("expired lease is replaced under Reject");
        assert_ne!(fresh.lease.session_id, exp.lease.session_id);
        assert_eq!(fresh.lease.revision_seen, Revision(1));
        // Old expired lease is now superseded as well.
        assert!(matches!(
            env.server.verify_session(&exp.lease).await,
            Err(StoreError::SessionSuperseded)
        ));
    })
    .await;
}

#[tokio::test]
async fn heartbeat_fencing_revisions_and_revocation() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(1), None, json!({"gate": 1}))
            .await
            .unwrap();
        let uname = unique_name("t");
        let acct = register_operator(&env, &uname).await.unwrap();
        let out = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                10,
                SecondLoginPolicy::Takeover,
                60,
            )
            .await
            .unwrap();
        let mut lease = out.lease.clone();
        assert_eq!(lease.revision_seen, Revision(0));

        // Heartbeat extends an active lease.
        let before = lease.lease_expires_at;
        let new_exp = env.server.heartbeat_session(&lease, 180).await.unwrap();
        assert!(new_exp > before);
        assert!(new_exp > Utc::now());
        let db_exp: DateTime<Utc> = sqlx::query_scalar(
            "SELECT lease_expires_at FROM ops.account_sessions WHERE account_id = $1",
        )
        .bind(acct.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(db_exp, new_exp);

        // Fence with no expected revision bumps 0 -> 1.
        let rev1 = env
            .server
            .fence_session_and_bump_revision(&lease, None)
            .await
            .unwrap();
        assert_eq!(rev1, Revision(1));
        // Caller's old lease copy is now stale (session recorded rev 1).
        assert!(matches!(
            env.server.verify_session(&lease).await,
            Err(StoreError::StaleRevision { .. })
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease, None)
                .await,
            Err(StoreError::StaleRevision { .. })
        ));
        lease.revision_seen = rev1;
        let refreshed = env
            .server
            .verify_session(&lease)
            .await
            .expect("refreshed lease valid");
        assert_eq!(refreshed.revision_seen, rev1);

        // Fence with matching expected revision succeeds.
        let rev2 = env
            .server
            .fence_session_and_bump_revision(&lease, Some(Revision(1)))
            .await
            .unwrap();
        assert_eq!(rev2, Revision(2));
        lease.revision_seen = rev2;

        // Mismatched expected revision -> StaleRevision { expected, actual }.
        match env
            .server
            .fence_session_and_bump_revision(&lease, Some(Revision(1)))
            .await
            .unwrap_err()
        {
            StoreError::StaleRevision { expected, actual } => {
                assert_eq!(expected, Some(Revision(1)));
                assert_eq!(actual, Revision(2));
            }
            other => panic!("expected StaleRevision, got {other:?}"),
        }
        let rev3 = env
            .server
            .fence_session_and_bump_revision(&lease, Some(Revision(2)))
            .await
            .unwrap();
        assert_eq!(rev3, Revision(3));
        lease.revision_seen = rev3;

        // DB state: account revision and session revision_seen agree.
        let (state_rev, session_rev): (i64, i64) = sqlx::query_as(
            "SELECT a.state_rev, s.revision_seen FROM game.accounts a \
             JOIN ops.account_sessions s ON s.account_id = a.account_id WHERE a.account_id = $1",
        )
        .bind(acct.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(state_rev, 3);
        assert_eq!(session_rev, 3);

        // Release invalidates the lease.
        assert!(env.server.release_session(&lease).await.unwrap());
        assert!(matches!(
            env.server.verify_session(&lease).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server.heartbeat_session(&lease, 60).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(
            !env.server.release_session(&lease).await.unwrap(),
            "already released"
        );

        // Status change revokes the active session atomically and bumps the revision.
        let lease2 = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                11,
                SecondLoginPolicy::Takeover,
                60,
            )
            .await
            .unwrap()
            .lease;
        assert_eq!(lease2.revision_seen, Revision(3));
        let s = env
            .server
            .set_account_status(
                acct.account_id,
                AccountStatusChange::Suspend,
                TEST_ACTOR,
                Some("revoke"),
            )
            .await
            .unwrap();
        assert_eq!(s.status, AccountStatus::Suspended);
        assert_eq!(s.state_rev, Revision(4));
        let sess_state: String =
            sqlx::query_scalar("SELECT state FROM ops.account_sessions WHERE account_id = $1")
                .bind(acct.account_id)
                .fetch_one(env.server.pool())
                .await
                .unwrap();
        assert_eq!(sess_state, "revoked");
        assert!(matches!(
            env.server.verify_session(&lease2).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease2, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server.heartbeat_session(&lease2, 60).await,
            Err(StoreError::SessionSuperseded)
        ));

        // Restore keeps the old lease invalid; a new login sees the bumped revision.
        env.server
            .set_account_status(
                acct.account_id,
                AccountStatusChange::Restore,
                TEST_ACTOR,
                None,
            )
            .await
            .unwrap();
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease2, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));
        let lease3 = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                12,
                SecondLoginPolicy::Takeover,
                60,
            )
            .await
            .unwrap()
            .lease;
        assert_eq!(lease3.revision_seen, Revision(5));

        // revoke_account_sessions invalidates the active lease and bumps the revision.
        let revoked = env
            .server
            .revoke_account_sessions(acct.account_id, TEST_ACTOR)
            .await
            .unwrap();
        assert_eq!(revoked, 1);
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&lease3, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));
        let lease4 = env
            .server
            .login_with_password(
                &uname,
                TEST_PASSWORD,
                instance,
                13,
                SecondLoginPolicy::Takeover,
                60,
            )
            .await
            .unwrap()
            .lease;
        assert_eq!(lease4.revision_seen, Revision(6));

        // Stale expected revision leaves state_rev untouched.
        match env
            .server
            .fence_session_and_bump_revision(&lease4, Some(Revision(0)))
            .await
            .unwrap_err()
        {
            StoreError::StaleRevision { expected, actual } => {
                assert_eq!(expected, Some(Revision(0)));
                assert_eq!(actual, Revision(6));
            }
            other => panic!("expected StaleRevision, got {other:?}"),
        }
        let summary = env.server.get_account(acct.account_id).await.unwrap();
        assert_eq!(summary.state_rev, Revision(6));
        // Successful fence bumps to 7.
        let rev7 = env
            .server
            .fence_session_and_bump_revision(&lease4, Some(Revision(6)))
            .await
            .unwrap();
        assert_eq!(rev7, Revision(7));
    })
    .await;
}

#[tokio::test]
async fn startup_cleanup_revokes_stale_sessions_and_instances() {
    with_env(|env| async move {
        baseline(&env).await;
        let old_inst = env
            .server
            .register_server_instance("server", Some(11), None, json!({"gate": 1}))
            .await
            .unwrap();
        let u1 = unique_name("t");
        let u2 = unique_name("t");
        register_operator(&env, &u1).await.unwrap();
        register_operator(&env, &u2).await.unwrap();
        let l1 = env
            .server
            .login_with_password(&u1, TEST_PASSWORD, old_inst, 1, SecondLoginPolicy::Takeover, 900)
            .await
            .unwrap()
            .lease;
        let l2 = env
            .server
            .login_with_password(&u2, TEST_PASSWORD, old_inst, 2, SecondLoginPolicy::Takeover, 900)
            .await
            .unwrap()
            .lease;

        // Instance heartbeat and lookup.
        let beat = env.server.heartbeat_instance(old_inst).await.unwrap();
        assert!(beat <= Utc::now());
        assert!(matches!(env.server.heartbeat_instance(Uuid::now_v7()).await, Err(StoreError::NotFound)));
        let info = env.server.get_server_instance(old_inst).await.unwrap();
        assert_eq!(info.instance_id, old_inst);
        assert_eq!(info.process_kind, "server");
        assert_eq!(info.pid, Some(11));
        assert!(matches!(env.server.get_server_instance(Uuid::now_v7()).await, Err(StoreError::NotFound)));
        assert!(matches!(
            env.server.register_server_instance("bogus", None, None, json!({})).await,
            Err(StoreError::Config(_))
        ));
        assert!(matches!(
            env.server.register_server_instance("server", None, None, json!([])).await,
            Err(StoreError::Config(_))
        ));

        // Make the old instance stale.
        sqlx::query("UPDATE ops.server_instances SET beat_at = now() - interval '2 hours' WHERE instance_id = $1")
            .bind(old_inst)
            .execute(env.migrator.pool())
            .await
            .unwrap();

        // Expired lease on a fresh instance is also cleaned up.
        let fresh_inst = env
            .server
            .register_server_instance("server", Some(12), None, json!({"gate": 2}))
            .await
            .unwrap();
        let u3 = unique_name("t");
        register_operator(&env, &u3).await.unwrap();
        let l3 = env
            .server
            .login_with_password(&u3, TEST_PASSWORD, fresh_inst, 3, SecondLoginPolicy::Takeover, 0)
            .await
            .unwrap()
            .lease;

        let report = env.server.cleanup_stale_sessions(std::time::Duration::from_secs(60)).await.unwrap();
        assert!(report.revoked_sessions >= 3, "revoked {} sessions", report.revoked_sessions);
        assert!(report.removed_instances >= 1, "removed {} instances", report.removed_instances);

        // All stale/expired leases are invalid.
        assert!(matches!(env.server.verify_session(&l1).await, Err(StoreError::SessionSuperseded)));
        assert!(matches!(env.server.verify_session(&l2).await, Err(StoreError::SessionSuperseded)));
        assert!(matches!(env.server.fence_session_and_bump_revision(&l1, None).await, Err(StoreError::SessionSuperseded)));
        assert!(matches!(env.server.verify_session(&l3).await, Err(StoreError::SessionSuperseded)));

        // Stale instance removed, fresh instance kept, accounts still active.
        assert!(matches!(env.server.get_server_instance(old_inst).await, Err(StoreError::NotFound)));
        assert!(env.server.get_server_instance(fresh_inst).await.is_ok());
        let summary = env.server.get_account(l1.account_id).await.unwrap();
        assert_eq!(summary.status, AccountStatus::Active);
        let new_inst = env
            .server
            .register_server_instance("server", Some(13), None, json!({"gate": 3}))
            .await
            .unwrap();
        let again = env
            .server
            .login_with_password(&u1, TEST_PASSWORD, new_inst, 4, SecondLoginPolicy::Reject, 60)
            .await
            .expect("login after startup cleanup");
        assert_eq!(again.lease.revision_seen, Revision(0));
        // Cleanup is idempotent.
        let second = env.server.cleanup_stale_sessions(std::time::Duration::from_secs(60)).await.unwrap();
        assert_eq!(second.revoked_sessions, 0);
    })
    .await;
}

#[tokio::test]
async fn audit_chain_links_and_detects_tampering() {
    with_env(|env| async move {
        baseline(&env).await;
        let uname = unique_name("t");
        let resp = register_operator(&env, &uname).await.unwrap();

        let status = verify_audit_chain(&env.blueprint)
            .await
            .expect("verify audit chain");
        assert!(status.rows > 0, "audit rows exist");
        assert!(status.linked, "audit rows linked: {status:?}");
        assert!(status.recomputed, "audit hashes recompute: {status:?}");
        assert_eq!(status.first_broken_id, None);

        // Registration audit row targets the account and contains no secrets.
        let row = sqlx::query(
            "SELECT actor, actor_kind, role, action, result, detail::text AS detail \
             FROM admin.audit_log WHERE action = 'account.register' AND target = $1 \
             ORDER BY id DESC LIMIT 1",
        )
        .bind(resp.account_id.to_string())
        .fetch_optional(env.blueprint.pool())
        .await
        .unwrap()
        .expect("registration audit row");
        assert_eq!(row.get::<String, _>("action"), "account.register");
        assert_eq!(row.get::<String, _>("result"), "ok");
        let detail: String = row.get("detail");
        assert!(detail.contains(&uname));
        assert!(
            !detail.contains(TEST_PASSWORD),
            "audit detail must not contain the password"
        );
        assert!(
            !detail.to_lowercase().contains("$argon2"),
            "audit detail must not contain hash material"
        );

        // A forged row breaks the chain and is located by id.
        let forged_id: i64 = sqlx::query_scalar(
            "INSERT INTO admin.audit_log \
             (actor, actor_kind, role, action, result, prev_hash, row_hash) \
             VALUES ('forger', 'test', 'test', 'test.forged', 'ok', 'deadbeef', repeat('0', 64)) \
             RETURNING id",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        let broken = verify_audit_chain(&env.blueprint).await.unwrap();
        assert!(
            !broken.linked || !broken.recomputed,
            "tampering detected: {broken:?}"
        );
        assert_eq!(broken.first_broken_id, Some(forged_id));

        // Removing the forged row restores a valid chain.
        sqlx::query("DELETE FROM admin.audit_log WHERE id = $1")
            .bind(forged_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        let ok = verify_audit_chain(&env.blueprint).await.unwrap();
        assert!(ok.linked && ok.recomputed, "chain valid again: {ok:?}");
        assert_eq!(ok.first_broken_id, None);
    })
    .await;
}

//! Atomic credential reset tests against the real PostgreSQL instance.
//!
//! Every test uses disposable synthetic accounts. Forced database failures are
//! injected through short-lived triggers created and removed as the migrator
//! role on the shared disposable database.

mod common;

use chrono::{DateTime, Utc};
use common::*;
use serde_json::json;
use sqlx::Row;
use std::time::Duration;
use tinsley_store::*;
use uuid::Uuid;

async fn credential_snapshot(
    env: &TestEnv,
    account_id: AccountId,
) -> (String, i64, String, bool, Option<(Uuid, String, i64, DateTime<Utc>)>, i64, i64, i64) {
    let pool = env.migrator.pool();
    let acc = sqlx::query("SELECT status, state_rev FROM game.accounts WHERE account_id = $1")
        .bind(account_id)
        .fetch_one(pool)
        .await
        .unwrap();
    let cred = sqlx::query(
        "SELECT phc, must_change FROM game.account_credentials WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let sess = sqlx::query(
        "SELECT session_id, state, revision_seen, lease_expires_at \
         FROM ops.account_sessions WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(pool)
    .await
    .unwrap()
    .map(|r| {
        (
            r.get::<Uuid, _>("session_id"),
            r.get::<String, _>("state"),
            r.get::<i64, _>("revision_seen"),
            r.get::<DateTime<Utc>, _>("lease_expires_at"),
        )
    });
    let tickets: i64 =
        sqlx::query_scalar("SELECT count(*) FROM access.enrollment_tickets WHERE account_id = $1")
            .bind(account_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let audit_total: i64 = sqlx::query_scalar("SELECT count(*) FROM admin.audit_log")
        .fetch_one(pool)
        .await
        .unwrap();
    let reset_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin.audit_log \
         WHERE action = 'account.credential_reset' AND target = $1",
    )
    .bind(account_id.to_string())
    .fetch_one(pool)
    .await
    .unwrap();
    (
        acc.get("status"),
        acc.get("state_rev"),
        cred.get("phc"),
        cred.get("must_change"),
        sess,
        tickets,
        audit_total,
        reset_audits,
    )
}

struct TriggerGuard {
    schema_table: &'static str,
    trigger: String,
    function: String,
}

async fn install_insert_trigger(
    env: &TestEnv,
    schema_table: &'static str,
    body_fragment: String,
) -> TriggerGuard {
    let guard = define_function(env, schema_table, body_fragment).await;
    let create_trg = format!(
        "CREATE TRIGGER {} BEFORE INSERT ON {} \
         FOR EACH ROW EXECUTE FUNCTION {}()",
        guard.trigger, guard.schema_table, guard.function
    );
    sqlx::query(&create_trg)
        .execute(env.migrator.pool())
        .await
        .expect("create forced-failure insert trigger");
    guard
}

async fn install_update_trigger(
    env: &TestEnv,
    schema_table: &'static str,
    body_fragment: String,
) -> TriggerGuard {
    let guard = define_function(env, schema_table, body_fragment).await;
    let create_trg = format!(
        "CREATE TRIGGER {} BEFORE UPDATE ON {} \
         FOR EACH ROW EXECUTE FUNCTION {}()",
        guard.trigger, guard.schema_table, guard.function
    );
    sqlx::query(&create_trg)
        .execute(env.migrator.pool())
        .await
        .expect("create forced-failure update trigger");
    guard
}

async fn define_function(
    env: &TestEnv,
    schema_table: &'static str,
    body_fragment: String,
) -> TriggerGuard {
    let suffix = unique_name("f");
    let schema = match schema_table {
        "access.enrollment_tickets" => "access",
        "ops.account_sessions" => "ops",
        "admin.audit_log" => "admin",
        other => panic!("unexpected table {other}"),
    };
    let function = format!("{schema}.trg_fail_{suffix}");
    let trigger = format!("trg_fail_{suffix}");
    let create_fn = format!(
        "CREATE OR REPLACE FUNCTION {function}() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN {body_fragment} RETURN NEW; END $$"
    );
    sqlx::query(&create_fn)
        .execute(env.migrator.pool())
        .await
        .expect("create forced-failure trigger function");
    TriggerGuard {
        schema_table,
        trigger,
        function,
    }
}

async fn remove_trigger(env: &TestEnv, guard: TriggerGuard) {
    let pool = env.migrator.pool();
    let drop_trigger = format!(
        "DROP TRIGGER IF EXISTS {} ON {}",
        guard.trigger, guard.schema_table
    );
    let _ = sqlx::query(&drop_trigger).execute(pool).await;
    let drop_fn = format!("DROP FUNCTION IF EXISTS {}()", guard.function);
    let _ = sqlx::query(&drop_fn).execute(pool).await;
}

#[tokio::test]
async fn credential_reset_commits_revocation_ticket_and_audit_atomically() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
            .await
            .unwrap();
        let name = unique_name("rst");
        let acct = register_operator(&env, &name).await.unwrap();
        let login = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("login");
        let before = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(before.0, "active");
        assert_eq!(before.1, 0);
        assert_eq!(before.4.as_ref().unwrap().1, "active");

        let outcome = env
            .server
            .credential_reset(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await
            .expect("atomic credential reset");
        assert_eq!(outcome.sessions_revoked, 1);
        assert_eq!(outcome.state_rev, Revision(1));
        let ticket = &outcome.ticket;
        assert_eq!(ticket.account_id, acct.account_id);
        assert!(ticket.token.starts_with("tenr_"));
        assert_eq!(ticket.token.len(), 5 + 64);
        assert!(ticket.must_change);
        assert!(ticket.expires_at > Utc::now());

        // Account revision bumped once; credentials untouched until redemption.
        let acc = sqlx::query("SELECT status, state_rev FROM game.accounts WHERE account_id = $1")
            .bind(acct.account_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert_eq!(acc.get::<String, _>("status"), "active");
        assert_eq!(acc.get::<i64, _>("state_rev"), 1);
        let cred = sqlx::query(
            "SELECT phc, must_change FROM game.account_credentials WHERE account_id = $1",
        )
        .bind(acct.account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(cred.get::<String, _>("phc"), before.2);
        assert_eq!(cred.get::<bool, _>("must_change"), before.3);

        // Session revoked; old lease can neither verify nor fence.
        let sess = sqlx::query(
            "SELECT state, revision_seen FROM ops.account_sessions WHERE account_id = $1",
        )
        .bind(acct.account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(sess.get::<String, _>("state"), "revoked");
        assert!(matches!(
            env.server.verify_session(&login.lease).await,
            Err(StoreError::SessionSuperseded)
        ));
        assert!(matches!(
            env.server
                .fence_session_and_bump_revision(&login.lease, None)
                .await,
            Err(StoreError::SessionSuperseded)
        ));

        // Single-use ticket row stores only the token hash.
        let row = sqlx::query(
            "SELECT ticket_hash, expires_at, created_by, must_change, used_at \
             FROM access.enrollment_tickets WHERE ticket_id = $1",
        )
        .bind(ticket.ticket_id)
        .fetch_one(env.migrator.pool())
        .await
        .expect("ticket row");
        assert_eq!(
            row.get::<String, _>("ticket_hash"),
            hash_token(&ticket.token)
        );
        assert_eq!(row.get::<String, _>("created_by"), TEST_ACTOR);
        let stored_expires = row.get::<DateTime<Utc>, _>("expires_at");
        assert!(
            (stored_expires - ticket.expires_at).num_milliseconds().abs() < 1000,
            "stored expiry matches issued ticket expiry"
        );
        assert!(row.get::<bool, _>("must_change"));
        assert!(row.get::<Option<DateTime<Utc>>, _>("used_at").is_none());

        // Audit reflects the committed result in the same transaction.
        let audit = sqlx::query(
            "SELECT result, detail FROM admin.audit_log \
             WHERE action = 'account.credential_reset' AND target = $1 \
             ORDER BY id DESC LIMIT 1",
        )
        .bind(acct.account_id.to_string())
        .fetch_one(env.migrator.pool())
        .await
        .expect("credential reset audit row");
        assert_eq!(audit.get::<String, _>("result"), "ok");
        let detail: serde_json::Value = audit.get("detail");
        assert_eq!(detail["sessions_revoked"], 1);
        assert_eq!(detail["state_rev"], 1);
        assert_eq!(detail["must_change"], true);
        assert_eq!(detail["ticket_id"], ticket.ticket_id.to_string());
        let after = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(after.6, before.6 + 1, "one committed audit row");
        assert_eq!(after.7, 1);
        let chain = verify_audit_chain(&env.blueprint).await.unwrap();
        assert!(chain.linked && chain.recomputed, "{chain:?}");

        // Redeem with the new password; old password rejected.
        let redeemed = env
            .server
            .redeem_enrollment_ticket(&ticket.token, TEST_PASSWORD_2)
            .await
            .expect("redeem reset ticket");
        assert_eq!(redeemed.account_id, acct.account_id);
        assert!(redeemed.must_change);
        let old = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD,
                instance,
                2,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await;
        assert!(matches!(old, Err(StoreError::InvalidCredentials)));
        let fresh = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD_2,
                instance,
                2,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("login with redeemed password");
        assert!(fresh.must_change);

        // Validation / error paths do not mutate state.
        let snap = credential_snapshot(&env, acct.account_id).await;
        assert!(matches!(
            env.server
                .credential_reset(
                    TEST_ACTOR,
                    AccountId::new_v7(),
                    Duration::from_secs(60),
                    true
                )
                .await,
            Err(StoreError::NotFound)
        ));
        assert!(matches!(
            env.server
                .credential_reset(TEST_ACTOR, acct.account_id, Duration::from_secs(0), true)
                .await,
            Err(StoreError::Config(_))
        ));
        assert!(matches!(
            env.server
                .credential_reset("  ", acct.account_id, Duration::from_secs(60), true)
                .await,
            Err(StoreError::Unauthorized(_))
        ));
        assert_eq!(credential_snapshot(&env, acct.account_id).await, snap);

        env.server
            .set_account_status(acct.account_id, AccountStatusChange::Disable, TEST_ACTOR, None)
            .await
            .unwrap();
        let disabled_snap = credential_snapshot(&env, acct.account_id).await;
        assert!(matches!(
            env.server
                .credential_reset(
                    TEST_ACTOR,
                    acct.account_id,
                    Duration::from_secs(60),
                    true
                )
                .await,
            Err(StoreError::AccountInactive)
        ));
        assert_eq!(
            credential_snapshot(&env, acct.account_id).await,
            disabled_snap
        );
    })
    .await;
}

#[tokio::test]
async fn forced_ticket_insert_failure_leaves_no_partial_revocation_or_audit() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
            .await
            .unwrap();
        let name = unique_name("tfail");
        let acct = register_operator(&env, &name).await.unwrap();
        let login = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .unwrap();
        let before = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(before.1, 0);

        let guard = install_insert_trigger(
            &env,
            "access.enrollment_tickets",
            format!(
                "IF NEW.account_id = '{}'::uuid THEN \
                 RAISE EXCEPTION 'forced ticket insert failure'; END IF;",
                acct.account_id
            ),
        )
        .await;
        let result = env
            .server
            .credential_reset(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await;
        remove_trigger(&env, guard).await;

        assert!(
            matches!(result, Err(StoreError::Database(_))),
            "expected forced database failure, got {result:?}"
        );
        let after = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(
            before, after,
            "ticket failure must roll back session revocation, state_rev bump, ticket and audit"
        );
        assert_eq!(after.1, 0, "state_rev untouched");
        assert_eq!(after.4.as_ref().unwrap().1, "active", "session still active");
        assert_eq!(after.4.as_ref().unwrap().2, 0, "session revision untouched");
        assert_eq!(after.5, 0, "no ticket row");
        assert_eq!(after.7, 0, "no credential reset audit row");

        // Existing lease fencing and credentials still work after the failure.
        let verified = env.server.verify_session(&login.lease).await.unwrap();
        assert_eq!(verified.session_id, login.lease.session_id);
        let fenced = env
            .server
            .fence_session_and_bump_revision(&login.lease, Some(Revision(0)))
            .await
            .expect("lease fencing preserved after failed reset");
        assert_eq!(fenced, Revision(1));
        let login_old_pw = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD,
                instance,
                2,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("credential preserved after failed reset");
        assert_eq!(login_old_pw.lease.revision_seen, Revision(1));
    })
    .await;
}

#[tokio::test]
async fn forced_session_update_failure_leaves_no_ticket_and_can_retry() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
            .await
            .unwrap();
        let name = unique_name("sfail");
        let acct = register_operator(&env, &name).await.unwrap();
        let login = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .unwrap();
        let before = credential_snapshot(&env, acct.account_id).await;

        let guard = install_update_trigger(
            &env,
            "ops.account_sessions",
            format!(
                "IF NEW.account_id = '{}'::uuid AND NEW.state = 'revoked' THEN \
                 RAISE EXCEPTION 'forced session revoke failure'; END IF;",
                acct.account_id
            ),
        )
        .await;
        let result = env
            .server
            .credential_reset(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await;
        remove_trigger(&env, guard).await;

        assert!(
            matches!(result, Err(StoreError::Database(_))),
            "expected forced database failure, got {result:?}"
        );
        let after = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(before, after, "failed session revoke must leave no trace");
        assert_eq!(after.5, 0, "no ticket row");
        assert_eq!(after.7, 0, "no audit row");
        assert!(env.server.verify_session(&login.lease).await.is_ok());

        // After the fault is removed the same reset commits cleanly.
        let outcome = env
            .server
            .credential_reset(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await
            .expect("retry succeeds");
        assert_eq!(outcome.sessions_revoked, 1);
        assert_eq!(outcome.state_rev, Revision(1));
        let committed = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(committed.1, 1);
        assert_eq!(committed.4.as_ref().unwrap().1, "revoked");
        assert_eq!(committed.5, 1);
        assert_eq!(committed.7, 1);
    })
    .await;
}

#[tokio::test]
async fn forced_audit_failure_rolls_back_ticket_and_session_revocation() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
            .await
            .unwrap();
        let name = unique_name("afail");
        let acct = register_operator(&env, &name).await.unwrap();
        let login = env
            .server
            .login_with_password(
                &name,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .unwrap();
        let before = credential_snapshot(&env, acct.account_id).await;

        let guard = install_insert_trigger(
            &env,
            "admin.audit_log",
            format!(
                "IF NEW.action = 'account.credential_reset' AND NEW.target = '{}' THEN \
                 RAISE EXCEPTION 'forced audit append failure'; END IF;",
                acct.account_id
            ),
        )
        .await;
        let result = env
            .server
            .credential_reset(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await;
        remove_trigger(&env, guard).await;

        assert!(
            matches!(result, Err(StoreError::Database(_))),
            "expected forced audit failure, got {result:?}"
        );
        let after = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(
            before, after,
            "audit failure must roll back revocation, state_rev, ticket and the audit row"
        );
        assert_eq!(after.1, 0);
        assert_eq!(after.4.as_ref().unwrap().1, "active");
        assert_eq!(after.5, 0);
        assert_eq!(after.6, before.6, "audit count unchanged");
        assert_eq!(after.7, 0);
        assert!(env.server.verify_session(&login.lease).await.is_ok());

        // Clean retry commits everything together and remains audited.
        let outcome = env
            .server
            .credential_reset(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await
            .expect("retry after audit fault");
        assert_eq!(outcome.sessions_revoked, 1);
        let committed = credential_snapshot(&env, acct.account_id).await;
        assert_eq!(committed.1, 1);
        assert_eq!(committed.4.as_ref().unwrap().1, "revoked");
        assert_eq!(committed.5, 1);
        assert_eq!(committed.6, before.6 + 1);
        assert_eq!(committed.7, 1);
    })
    .await;
}

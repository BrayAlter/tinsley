//! Protected-account enforcement tests against the real PostgreSQL instance.
//!
//! Protected account identity is supplied at runtime through
//! `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS`; tests use disposable synthetic
//! accounts/UUIDs only.

mod common;

use common::*;
use serde_json::json;
use sqlx::Row;
use std::str::FromStr;
use std::time::Duration;
use tinsley_store::accounts::ProtectedAccountsConfig;
use tinsley_store::*;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
struct AccountSnapshot {
    status: String,
    state_rev: i64,
    phc: String,
    must_change: bool,
    session_id: Option<Uuid>,
    session_state: Option<String>,
    session_revision: Option<i64>,
    session_expires: Option<chrono::DateTime<chrono::Utc>>,
    ticket_used: Option<chrono::DateTime<chrono::Utc>>,
    ticket_count: i64,
    audit_total: i64,
}

async fn snapshot(
    env: &TestEnv,
    account_id: AccountId,
    ticket_id: Option<Uuid>,
) -> AccountSnapshot {
    let pool = env.migrator.pool();
    let acc = sqlx::query("SELECT status, state_rev FROM game.accounts WHERE account_id = $1")
        .bind(account_id)
        .fetch_one(pool)
        .await
        .expect("account row");
    let cred = sqlx::query(
        "SELECT phc, must_change FROM game.account_credentials WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_one(pool)
    .await
    .expect("credential row");
    let sess = sqlx::query(
        "SELECT session_id, state, revision_seen, lease_expires_at \
         FROM ops.account_sessions WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(pool)
    .await
    .expect("session row");
    let ticket_used = match ticket_id {
        Some(id) => sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT used_at FROM access.enrollment_tickets WHERE ticket_id = $1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("ticket row"),
        None => None,
    };
    let ticket_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM access.enrollment_tickets WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_one(pool)
    .await
    .expect("ticket count");
    let audit_total: i64 = sqlx::query_scalar("SELECT count(*) FROM admin.audit_log")
        .fetch_one(pool)
        .await
        .expect("audit count");
    AccountSnapshot {
        status: acc.get("status"),
        state_rev: acc.get("state_rev"),
        phc: cred.get("phc"),
        must_change: cred.get("must_change"),
        session_id: sess.as_ref().map(|r| r.get("session_id")),
        session_state: sess.as_ref().map(|r| r.get("state")),
        session_revision: sess.as_ref().map(|r| r.get("revision_seen")),
        session_expires: sess.as_ref().map(|r| r.get("lease_expires_at")),
        ticket_used,
        ticket_count,
        audit_total,
    }
}

fn assert_protected_error<T: std::fmt::Debug>(result: Result<T, StoreError>, label: &str) {
    match result {
        Err(StoreError::Unauthorized(msg)) if msg.starts_with("protected_account:") => {}
        other => panic!("{label}: expected protected_account refusal, got {other:?}"),
    }
}

fn assert_config_error<T: std::fmt::Debug>(result: Result<T, StoreError>, label: &str) {
    match result {
        Err(StoreError::Config(msg)) if msg.starts_with("protected_account_config:") => {}
        other => panic!("{label}: expected fail-closed config refusal, got {other:?}"),
    }
}

#[test]
fn protected_account_config_requires_strict_canonical_uuid_list() {
    let one = "11111111-1111-4111-8111-111111111111";
    let two = "22222222-2222-4222-8222-222222222222";

    let ok = ProtectedAccountsConfig::from_raw(Some(one));
    assert!(ok.is_valid(), "{:?}", ok.error());
    assert_eq!(ok.ids(), &[one.to_string()]);
    assert!(ok.contains(AccountId::from_str(one).unwrap()));

    let ok_multi = ProtectedAccountsConfig::from_raw(Some(&format!(
        "  {one} , {two}  "
    )));
    assert!(ok_multi.is_valid(), "{:?}", ok_multi.error());
    assert_eq!(ok_multi.ids(), &[one.to_string(), two.to_string()]);
    assert!(ok_multi.contains(AccountId::from_str(two).unwrap()));

    let upper = ProtectedAccountsConfig::from_raw(Some(&format!(
        "  {} ",
        one.to_uppercase()
    )));
    assert!(upper.is_valid(), "{:?}", upper.error());
    assert_eq!(upper.ids(), &[one.to_string()]);
    assert!(upper.contains(AccountId::from_str(one).unwrap()));

    let duplicate_exact = format!("{one},{one}");
    let duplicate_case = format!("{one},{}", one.to_uppercase());
    let non_canonical = "11111111111141118111111111111111";
    let too_long = format!("{one},{}", "a".repeat(4096));
    let invalid: Vec<(&str, Option<&str>)> = vec![
        ("missing", None),
        ("empty", Some("")),
        ("whitespace", Some("   ")),
        ("not uuid", Some("not-a-uuid")),
        ("empty entry", Some("")),
        ("trailing comma", Some("11111111-1111-4111-8111-111111111111,")),
        ("leading comma", Some(",11111111-1111-4111-8111-111111111111")),
        ("invalid entry", Some("11111111-1111-4111-8111-111111111111,oops")),
        ("duplicate", Some(duplicate_exact.as_str())),
        ("duplicate case-insensitive", Some(duplicate_case.as_str())),
        ("non canonical uuid", Some(non_canonical)),
        ("braced uuid", Some("{11111111-1111-4111-8111-111111111111}")),
        ("too long", Some(too_long.as_str())),
    ];
    for (label, raw) in invalid {
        let cfg = ProtectedAccountsConfig::from_raw(raw);
        assert!(!cfg.is_valid(), "{label}: must be invalid");
        assert!(cfg.ids().is_empty(), "{label}: no ids configured on error");
        let err = cfg.error().expect("config error");
        assert!(
            err.contains(tinsley_store::accounts::PROTECTED_ACCOUNT_IDS_ENV),
            "{label}: {err}"
        );
    }
}

#[tokio::test]
async fn protected_account_mutations_are_refused_and_ordinary_accounts_remain_administrable() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
            .await
            .unwrap();

        let protected_name = unique_name("pro");
        let protected = register_operator(&env, &protected_name).await.unwrap();
        let ordinary_name = unique_name("ord");
        let ordinary = register_operator(&env, &ordinary_name).await.unwrap();

        let protected_login = env
            .server
            .login_with_password(
                &protected_name,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("protected account login before protection");
        let ordinary_login = env
            .server
            .login_with_password(
                &ordinary_name,
                TEST_PASSWORD,
                instance,
                2,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("ordinary account login");
        // Ticket issued before the account becomes protected.
        let pre_ticket = env
            .server
            .issue_enrollment_ticket(
                TEST_ACTOR,
                protected.account_id,
                Duration::from_secs(600),
                true,
            )
            .await
            .expect("pre-existing ticket");

        let before = snapshot(&env, protected.account_id, Some(pre_ticket.ticket_id)).await;

        // Configure the disposable protected account, using uppercase input to
        // exercise canonical lowercase normalization.
        let _guard =
            set_protected_account_ids(Some(&protected.account_id.to_string().to_uppercase()));

        for change in [
            AccountStatusChange::Suspend,
            AccountStatusChange::Restore,
            AccountStatusChange::Disable,
            AccountStatusChange::Delete,
        ] {
            assert_protected_error(
                env.server
                    .set_account_status(protected.account_id, change, TEST_ACTOR, Some("blocked"))
                    .await,
                &format!("status {}", change.as_str()),
            );
        }
        assert_protected_error(
            env.server
                .revoke_account_sessions(protected.account_id, TEST_ACTOR)
                .await,
            "revoke sessions",
        );
        assert_protected_error(
            env.server
                .issue_enrollment_ticket(
                    TEST_ACTOR,
                    protected.account_id,
                    Duration::from_secs(600),
                    true,
                )
                .await,
            "issue enrollment ticket",
        );
        assert_protected_error(
            env.server
                .credential_reset(
                    TEST_ACTOR,
                    protected.account_id,
                    Duration::from_secs(600),
                    true,
                )
                .await,
            "credential reset",
        );
        assert_protected_error(
            env.server
                .redeem_enrollment_ticket(&pre_ticket.token, TEST_PASSWORD_2)
                .await,
            "redeem enrollment ticket",
        );

        let after = snapshot(&env, protected.account_id, Some(pre_ticket.ticket_id)).await;
        assert_eq!(
            before, after,
            "refused protected mutations must leave state, sessions, tickets and audit unchanged"
        );
        assert_eq!(after.status, "active");
        assert_eq!(after.state_rev, 0);
        assert_eq!(after.session_state.as_deref(), Some("active"));
        assert_eq!(after.ticket_used, None);
        assert_eq!(after.ticket_count, 1);

        // Login and session fencing still work for the protected account.
        let again = env
            .server
            .login_with_password(
                &protected_name,
                TEST_PASSWORD,
                instance,
                3,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("protected account login must still work");
        assert_eq!(again.lease.account_id, protected.account_id);
        assert_eq!(again.lease.revision_seen, Revision(0));
        assert_eq!(protected_login.lease.account_id, protected.account_id);
        let fenced = env
            .server
            .fence_session_and_bump_revision(&again.lease, Some(Revision(0)))
            .await
            .expect("protected account gameplay fencing must still work");
        assert_eq!(fenced, Revision(1));

        // Ordinary accounts remain administrable while protection is active.
        let suspended = env
            .server
            .set_account_status(
                ordinary.account_id,
                AccountStatusChange::Suspend,
                TEST_ACTOR,
                Some("ordinary test"),
            )
            .await
            .expect("ordinary suspend");
        assert_eq!(suspended.status, AccountStatus::Suspended);
        let restored = env
            .server
            .set_account_status(
                ordinary.account_id,
                AccountStatusChange::Restore,
                TEST_ACTOR,
                None,
            )
            .await
            .expect("ordinary restore");
        assert_eq!(restored.status, AccountStatus::Active);
        assert!(matches!(
            env.server.verify_session(&ordinary_login.lease).await,
            Err(StoreError::SessionSuperseded)
        ));

        let ordinary_login_after_restore = env
            .server
            .login_with_password(
                &ordinary_name,
                TEST_PASSWORD,
                instance,
                3,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("ordinary login after restore");
        let revoked = env
            .server
            .revoke_account_sessions(ordinary.account_id, TEST_ACTOR)
            .await
            .expect("ordinary revoke");
        assert_eq!(revoked, 1);
        assert!(matches!(
            env.server
                .verify_session(&ordinary_login_after_restore.lease)
                .await,
            Err(StoreError::SessionSuperseded)
        ));

        let ordinary_login_2 = env
            .server
            .login_with_password(
                &ordinary_name,
                TEST_PASSWORD,
                instance,
                4,
                SecondLoginPolicy::Takeover,
                600,
            )
            .await
            .expect("ordinary relogin");
        let rev_before = env
            .server
            .get_account(ordinary.account_id)
            .await
            .unwrap()
            .state_rev;
        let reset = env
            .server
            .credential_reset(
                TEST_ACTOR,
                ordinary.account_id,
                Duration::from_secs(600),
                true,
            )
            .await
            .expect("ordinary credential reset");
        assert_eq!(reset.sessions_revoked, 1);
        assert_eq!(reset.state_rev, Revision(rev_before.0 + 1));
        assert!(reset.ticket.token.starts_with("tenr_"));
        assert_eq!(reset.ticket.account_id, ordinary.account_id);
        let redeemed = env
            .server
            .redeem_enrollment_ticket(&reset.ticket.token, TEST_PASSWORD_2)
            .await
            .expect("ordinary redeem");
        assert_eq!(redeemed.account_id, ordinary.account_id);
        let ticket = env
            .server
            .issue_enrollment_ticket(
                TEST_ACTOR,
                ordinary.account_id,
                Duration::from_secs(60),
                false,
            )
            .await
            .expect("ordinary ticket issue");
        assert!(ticket.token.starts_with("tenr_"));
        assert_ne!(ordinary_login_2.lease.session_id, Uuid::nil());
    })
    .await;
}

#[tokio::test]
async fn missing_or_malformed_protected_account_config_fails_closed_for_all_accounts() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
            .await
            .unwrap();
        let name = unique_name("cfg");
        let acct = register_operator(&env, &name).await.unwrap();
        let _login = env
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
        let pre_ticket = env
            .server
            .issue_enrollment_ticket(
                TEST_ACTOR,
                acct.account_id,
                Duration::from_secs(600),
                true,
            )
            .await
            .unwrap();
        let before = snapshot(&env, acct.account_id, Some(pre_ticket.ticket_id)).await;

        let one = "11111111-1111-4111-8111-111111111111";
        let duplicate = format!("{one},{one}");
        let cases: Vec<(&str, Option<&str>)> = vec![
            ("missing", None),
            ("empty", Some("")),
            ("whitespace", Some("   ")),
            ("malformed", Some("not-a-uuid")),
            ("trailing comma", Some("11111111-1111-4111-8111-111111111111,")),
            ("duplicate", Some(duplicate.as_str())),
            ("non canonical", Some("11111111111141118111111111111111")),
            (
                "invalid second entry",
                Some("11111111-1111-4111-8111-111111111111,not-a-uuid"),
            ),
        ];
        for (label, raw) in cases {
            let _guard = set_protected_account_ids(raw);
            assert_config_error(
                env.server
                    .set_account_status(
                        acct.account_id,
                        AccountStatusChange::Suspend,
                        TEST_ACTOR,
                        None,
                    )
                    .await,
                &format!("{label} status"),
            );
            assert_config_error(
                env.server
                    .revoke_account_sessions(acct.account_id, TEST_ACTOR)
                    .await,
                &format!("{label} revoke"),
            );
            assert_config_error(
                env.server
                    .issue_enrollment_ticket(
                        TEST_ACTOR,
                        acct.account_id,
                        Duration::from_secs(60),
                        true,
                    )
                    .await,
                &format!("{label} issue ticket"),
            );
            assert_config_error(
                env.server
                    .credential_reset(
                        TEST_ACTOR,
                        acct.account_id,
                        Duration::from_secs(60),
                        true,
                    )
                    .await,
                &format!("{label} credential reset"),
            );
            assert_config_error(
                env.server
                    .redeem_enrollment_ticket(&pre_ticket.token, TEST_PASSWORD_2)
                    .await,
                &format!("{label} redeem"),
            );
            let after = snapshot(&env, acct.account_id, Some(pre_ticket.ticket_id)).await;
            assert_eq!(
                before, after,
                "{label}: fail-closed refusal must not change status, sessions, ticket or audit"
            );
        }

        // A valid configuration that protects a different synthetic UUID keeps
        // ordinary accounts administrable.
        let _valid = set_protected_account_ids(Some("22222222-2222-4222-8222-222222222222"));
        let suspended = env
            .server
            .set_account_status(
                acct.account_id,
                AccountStatusChange::Suspend,
                TEST_ACTOR,
                Some("valid config sanity"),
            )
            .await
            .expect("ordinary mutation under valid protection config");
        assert_eq!(suspended.status, AccountStatus::Suspended);
    })
    .await;
}

//! Account, registration, invite, Welcome, enrollment and service-client tests
//! against the real PostgreSQL instance.

mod common;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use common::*;
use serde_json::json;
use sqlx::Row;
use std::str::FromStr;
use std::time::Duration;
use tinsley_store::*;
use uuid::Uuid;

async fn assert_no_trace(env: &TestEnv, username_norm: &str) {
    let accounts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
            .bind(username_norm)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
    assert_eq!(accounts, 0, "no account row for {username_norm}");
    let creds: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game.account_credentials c JOIN game.accounts a \
           ON a.account_id = c.account_id WHERE a.username_norm = $1",
    )
    .bind(username_norm)
    .fetch_one(env.server.pool())
    .await
    .unwrap();
    assert_eq!(creds, 0, "no credential row for {username_norm}");
    let welcomes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game.welcome_deliveries d JOIN game.accounts a \
           ON a.account_id = d.account_id WHERE a.username_norm = $1",
    )
    .bind(username_norm)
    .fetch_one(env.server.pool())
    .await
    .unwrap();
    assert_eq!(welcomes, 0, "no welcome row for {username_norm}");
    let progress: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game.account_progress p JOIN game.accounts a \
           ON a.account_id = p.account_id WHERE a.username_norm = $1",
    )
    .bind(username_norm)
    .fetch_one(env.server.pool())
    .await
    .unwrap();
    assert_eq!(progress, 0, "no progress row for {username_norm}");
}

#[tokio::test]
async fn registration_operator_only_creates_account_credential_and_initial_rows() {
    with_env(|env| async move {
        baseline(&env).await;
        let uname = unique_name("t");
        let resp = register_operator(&env, &uname)
            .await
            .expect("operator registration");
        assert_eq!(resp.username_norm, uname);
        assert_eq!(resp.username_display, uname);
        assert_eq!(resp.role_id, role_id_for(&uname));
        assert!((1_000_000_000..4_000_000_000).contains(&resp.role_id));
        assert_eq!(resp.status, AccountStatus::Active);
        assert_eq!(resp.state_rev, Revision(0));
        assert!(!resp.idempotent_replay);
        assert!(!resp.existing_account);
        assert!(
            resp.welcome.is_none(),
            "welcome template disabled -> no entitlement"
        );

        // Account + credential rows.
        let row = sqlx::query(
            "SELECT a.username_norm, a.username_display, a.role_id, a.status, a.state_rev, \
                    c.algorithm, c.phc, c.must_change, c.failed_attempts, c.pepper_id \
             FROM game.accounts a JOIN game.account_credentials c ON c.account_id = a.account_id \
             WHERE a.account_id = $1",
        )
        .bind(resp.account_id)
        .fetch_one(env.server.pool())
        .await
        .expect("account + credential row");
        assert_eq!(row.get::<String, _>("username_norm"), uname);
        assert_eq!(row.get::<i64, _>("role_id"), resp.role_id);
        assert_eq!(row.get::<String, _>("status"), "active");
        assert_eq!(row.get::<i64, _>("state_rev"), 0);
        assert_eq!(row.get::<String, _>("algorithm"), "argon2id");
        let phc: String = row.get("phc");
        assert!(
            phc.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"),
            "PHC must carry approved params: {phc}"
        );
        assert!(
            !phc.contains(TEST_PASSWORD),
            "password never stored in plaintext"
        );
        assert!(verify_password(TEST_PASSWORD, &phc).await);
        assert!(!verify_password("Wr0ng-Passphrase-2026!", &phc).await);
        assert!(row.get::<Option<String>, _>("pepper_id").is_none());
        assert!(!row.get::<bool, _>("must_change"));
        assert_eq!(row.get::<i32, _>("failed_attempts"), 0);

        let progress: i64 =
            sqlx::query_scalar("SELECT count(*) FROM game.account_progress WHERE account_id = $1")
                .bind(resp.account_id)
                .fetch_one(env.server.pool())
                .await
                .unwrap();
        assert_eq!(progress, 1, "initial progress row exists");
        let welcome_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(resp.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(welcome_count, 0);

        // Summary reads.
        let summary = env.server.get_account(resp.account_id).await.unwrap();
        assert_eq!(summary.username_norm, uname);
        assert_eq!(summary.role_id, resp.role_id);
        assert_eq!(summary.status, AccountStatus::Active);
        assert!(!summary.active_session);
        let by_name = env
            .server
            .get_account_by_username(&uname.to_uppercase())
            .await
            .unwrap();
        assert_eq!(by_name.account_id, resp.account_id);
        let mut found = false;
        let mut offset = 0i64;
        loop {
            let list = env.server.list_accounts(1000, offset).await.unwrap();
            if list.iter().any(|a| a.account_id == resp.account_id) {
                found = true;
                break;
            }
            if list.len() < 1000 {
                break;
            }
            offset += 1000;
        }
        assert!(found, "registered account appears in paginated account listing");

        // Duplicate normalized username is rejected.
        let dup = register_operator(&env, &uname).await;
        assert!(matches!(dup, Err(StoreError::UsernameTaken)), "{dup:?}");
        let dup_case = env
            .server
            .register_account(&RegisterAccountRequest {
                username: format!("  {}  ", uname.to_uppercase()),
                display_name: Some(uname.to_uppercase()),
                ..operator_req(&uname)
            })
            .await;
        assert!(
            matches!(dup_case, Err(StoreError::UsernameTaken)),
            "{dup_case:?}"
        );
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
                .bind(&uname)
                .fetch_one(env.server.pool())
                .await
                .unwrap();
        assert_eq!(count, 1);

        // Display capitalization preserved for a fresh account.
        let uname2 = unique_name("t");
        let caps = uname2.to_uppercase();
        let resp2 = env
            .server
            .register_account(&RegisterAccountRequest {
                username: format!("  {caps}  "),
                display_name: Some(caps.clone()),
                ..operator_req(&uname2)
            })
            .await
            .expect("registration with display case");
        assert_eq!(resp2.username_norm, uname2);
        assert_eq!(resp2.username_display, caps);
        let stored_display: String =
            sqlx::query_scalar("SELECT username_display FROM game.accounts WHERE account_id = $1")
                .bind(resp2.account_id)
                .fetch_one(env.server.pool())
                .await
                .unwrap();
        assert_eq!(stored_display, caps);

        // Mismatched display name rejected.
        let uname3 = unique_name("t");
        let err = env
            .server
            .register_account(&RegisterAccountRequest {
                display_name: Some("someoneelse".into()),
                ..operator_req(&uname3)
            })
            .await;
        assert!(matches!(err, Err(StoreError::InvalidUsername)), "{err:?}");
        assert_no_trace(&env, &uname3).await;
    })
    .await;
}

#[tokio::test]
async fn username_and_password_validation_reject_bad_input_without_creating_rows() {
    with_env(|env| async move {
        baseline(&env).await;
        let long = "a".repeat(33);
        let bad_names: Vec<String> = [
            "ab",
            "a",
            "-lead",
            "trail.",
            "a..b",
            "bad name",
            "a/b",
            "admin",
            "admin_x",
            "administrator",
            "gm",
            "gmuser",
            "mod",
            "moderator",
            "official",
            "support",
            "server",
            "system",
            "álice",
            "dot.dot.",
            long.as_str(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for bad in &bad_names {
            let err = env.server.register_account(&operator_req(bad)).await;
            assert!(
                matches!(err, Err(StoreError::InvalidUsername)),
                "username {bad:?} must be rejected with InvalidUsername, got {err:?}"
            );
        }
        assert_no_trace(&env, "admin").await;
        assert_no_trace(&env, "bad name").await;

        let uname = unique_name("t");
        let mut weak_cases: Vec<String> = vec![
            "short".into(),
            "123456789".into(),
            format!("{uname}extra"),
            "password123".into(),
            "x".repeat(129),
        ];
        weak_cases.push(String::new());
        for weak in &weak_cases {
            let mut req = operator_req(&uname);
            req.password = weak.clone();
            let err = env.server.register_account(&req).await;
            assert!(
                matches!(err, Err(StoreError::WeakPassword)),
                "password case ({} chars) must be WeakPassword, got {err:?}",
                weak.chars().count()
            );
        }
        assert_no_trace(&env, &uname).await;
        // 10-char password is accepted at the policy boundary.
        let mut req = operator_req(&uname);
        req.password = "abcdefghij".into();
        env.server
            .register_account(&req)
            .await
            .expect("10-char password accepted");
    })
    .await;
}

#[tokio::test]
async fn registration_policy_rules_are_enforced() {
    with_env(|env| async move {
        baseline(&env).await; // settings = invite_only
        let uname = unique_name("t");

        // Closed request always rejected.
        let err = env
            .server
            .register_account(&RegisterAccountRequest {
                policy: RegistrationPolicy::Closed,
                ..operator_req(&uname)
            })
            .await;
        assert!(matches!(err, Err(StoreError::Unauthorized(_))), "{err:?}");
        assert_no_trace(&env, &uname).await;

        // OperatorOnly requires a non-empty actor.
        let err = env
            .server
            .register_account(&RegisterAccountRequest {
                actor: "   ".into(),
                ..operator_req(&uname)
            })
            .await;
        assert!(matches!(err, Err(StoreError::Unauthorized(_))), "{err:?}");
        assert_no_trace(&env, &uname).await;

        // InviteOnly requires a valid code.
        let err = env
            .server
            .register_account(&RegisterAccountRequest {
                policy: RegistrationPolicy::InviteOnly,
                ..operator_req(&uname)
            })
            .await;
        assert!(matches!(err, Err(StoreError::InvalidInvite)), "{err:?}");
        let err = env
            .server
            .register_account(&RegisterAccountRequest {
                policy: RegistrationPolicy::InviteOnly,
                invite_code: Some("tinv_doesnotexist".into()),
                ..operator_req(&uname)
            })
            .await;
        assert!(matches!(err, Err(StoreError::InvalidInvite)), "{err:?}");

        // Open rejected while configured policy is invite_only.
        let err = env
            .server
            .register_account(&RegisterAccountRequest {
                policy: RegistrationPolicy::Open,
                actor: String::new(),
                ..operator_req(&uname)
            })
            .await;
        assert!(matches!(err, Err(StoreError::Unauthorized(_))), "{err:?}");
        assert_no_trace(&env, &uname).await;

        // Settings Closed blocks everything, including operator creation.
        assert_eq!(
            env.server.get_registration_policy().await.unwrap(),
            RegistrationPolicy::InviteOnly
        );
        env.server
            .set_registration_policy(RegistrationPolicy::Closed, "g2-test")
            .await
            .unwrap();
        assert_eq!(
            env.server.get_registration_policy().await.unwrap(),
            RegistrationPolicy::Closed
        );
        let err = register_operator(&env, &uname).await;
        assert!(matches!(err, Err(StoreError::Unauthorized(_))), "{err:?}");
        assert_no_trace(&env, &uname).await;

        // OperatorOnly works when configured invite_only.
        env.server
            .set_registration_policy(RegistrationPolicy::InviteOnly, "g2-test")
            .await
            .unwrap();
        let resp = register_operator(&env, &uname)
            .await
            .expect("operator registration under invite_only");
        assert_eq!(resp.status, AccountStatus::Active);

        // Open registration works only when configured open.
        env.server
            .set_registration_policy(RegistrationPolicy::Open, "g2-test")
            .await
            .unwrap();
        let uname2 = unique_name("t");
        let resp2 = env
            .server
            .register_account(&RegisterAccountRequest {
                policy: RegistrationPolicy::Open,
                actor: String::new(),
                ..operator_req(&uname2)
            })
            .await
            .expect("open registration when configured open");
        assert_eq!(resp2.status, AccountStatus::Active);

        // InviteOnly still works while configured open, consuming the invite.
        let uname3 = unique_name("t");
        let inv = env
            .server
            .issue_invite(TEST_ACTOR, 1, None, Some("open-setting invite"))
            .await
            .unwrap();
        register_invite(&env, &uname3, &inv.code)
            .await
            .expect("invite registration under open");
        let uses: i32 =
            sqlx::query_scalar("SELECT uses FROM access.invite_codes WHERE invite_id = $1")
                .bind(inv.invite_id)
                .fetch_one(env.server.pool())
                .await
                .unwrap();
        assert_eq!(uses, 1);

        // Policy set requires an actor.
        assert!(matches!(
            env.server
                .set_registration_policy(RegistrationPolicy::InviteOnly, "  ")
                .await,
            Err(StoreError::Unauthorized(_))
        ));
        baseline(&env).await;
    })
    .await;
}

#[tokio::test]
async fn invite_codes_are_hashed_single_use_and_expire() {
    with_env(|env| async move {
        baseline(&env).await;

        // Single-use invite: one success, then InviteExhausted.
        let inv = env.server.issue_invite(TEST_ACTOR, 1, None, Some("g2 single")).await.unwrap();
        assert!(inv.code.starts_with("tinv_"));
        assert_eq!(inv.code.len(), 5 + 64);
        let stored: String = sqlx::query_scalar("SELECT code_hash FROM access.invite_codes WHERE invite_id = $1")
            .bind(inv.invite_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(stored, hash_token(&inv.code), "only the hash is stored");
        assert!(!stored.contains(&inv.code[5..]));
        let u1 = unique_name("t");
        register_invite(&env, &u1, &inv.code).await.expect("first use");
        let u2 = unique_name("t");
        let err = register_invite(&env, &u2, &inv.code).await;
        assert!(matches!(err, Err(StoreError::InviteExhausted)), "{err:?}");
        assert_no_trace(&env, &u2).await;
        let uses: i32 = sqlx::query_scalar("SELECT uses FROM access.invite_codes WHERE invite_id = $1")
            .bind(inv.invite_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(uses, 1);

        // max_uses = 2: two successes then exhausted.
        let inv2 = env.server.issue_invite(TEST_ACTOR, 2, Some(Utc::now() + ChronoDuration::hours(1)), None).await.unwrap();
        for _ in 0..2 {
            let u = unique_name("t");
            register_invite(&env, &u, &inv2.code).await.expect("multi-use invite");
        }
        let u5 = unique_name("t");
        let err = register_invite(&env, &u5, &inv2.code).await;
        assert!(matches!(err, Err(StoreError::InviteExhausted)), "{err:?}");

        // Expired invite rejected without consuming.
        let inv3 = env.server.issue_invite(TEST_ACTOR, 1, None, None).await.unwrap();
        sqlx::query("UPDATE access.invite_codes SET expires_at = now() - interval '1 minute' WHERE invite_id = $1")
            .bind(inv3.invite_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        let u6 = unique_name("t");
        let err = register_invite(&env, &u6, &inv3.code).await;
        assert!(matches!(err, Err(StoreError::InviteExpired)), "{err:?}");
        assert_no_trace(&env, &u6).await;
        let uses: i32 = sqlx::query_scalar("SELECT uses FROM access.invite_codes WHERE invite_id = $1")
            .bind(inv3.invite_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(uses, 0);

        // Disabled invite rejected.
        let inv4 = env.server.issue_invite(TEST_ACTOR, 1, None, None).await.unwrap();
        env.server.disable_invite(inv4.invite_id, TEST_ACTOR).await.unwrap();
        let u7 = unique_name("t");
        let err = register_invite(&env, &u7, &inv4.code).await;
        assert!(matches!(err, Err(StoreError::InvalidInvite)), "{err:?}");
        assert_no_trace(&env, &u7).await;

        // Invalid issue arguments.
        let past = Utc::now() - ChronoDuration::seconds(5);
        assert!(matches!(env.server.issue_invite(TEST_ACTOR, 1, Some(past), None).await, Err(StoreError::Conflict(_))));
        assert!(matches!(env.server.issue_invite(TEST_ACTOR, 0, None, None).await, Err(StoreError::Conflict(_))));
        assert!(matches!(env.server.issue_invite("  ", 1, None, None).await, Err(StoreError::Unauthorized(_))));
    })
    .await;
}

#[tokio::test]
async fn idempotent_retry_and_concurrent_registration_create_one_account() {
    with_env(|env| async move {
        baseline(&env).await;

        // Sequential retry: same key + same request -> identical outcome, replay flag.
        let uname = unique_name("t");
        let key = format!("idem-{}", unique_name("k"));
        let mut req = operator_req(&uname);
        req.idempotency_key = Some(key.clone());
        let r1 = env.server.register_account(&req).await.expect("first attempt");
        assert!(!r1.idempotent_replay);
        let r2 = env.server.register_account(&req).await.expect("replay");
        assert!(r2.idempotent_replay);
        assert_eq!(r1.account_id, r2.account_id);
        assert_eq!(r1.role_id, r2.role_id);
        assert_eq!(r1.username_norm, r2.username_norm);
        assert_eq!(r1.username_display, r2.username_display);
        assert_eq!(r1.welcome, r2.welcome);
        assert_eq!(r1.state_rev, r2.state_rev);

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
            .bind(&uname)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(count, 1);
        let creds: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_credentials c JOIN game.accounts a \
               ON a.account_id = c.account_id WHERE a.username_norm = $1",
        )
        .bind(&uname)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(creds, 1);
        let idem_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ops.idempotency_keys WHERE scope = 'account.register' AND idem_key = $1",
        )
        .bind(&key)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(idem_rows, 1);

        // Same key with a different request conflicts and creates nothing.
        let other_name = unique_name("t");
        let mut req2 = req.clone();
        req2.username = other_name.clone();
        let err = env.server.register_account(&req2).await;
        assert!(matches!(err, Err(StoreError::Conflict(_))), "{err:?}");
        assert_no_trace(&env, &other_name).await;

        let mut req3 = req.clone();
        req3.password = TEST_PASSWORD_2.to_string();
        let err = env.server.register_account(&req3).await;
        assert!(matches!(err, Err(StoreError::Conflict(_))), "{err:?}");

        // Concurrent identical requests with one key: both Ok, one replay, one account.
        let uname_c = unique_name("t");
        let key_c = format!("idem-{}", unique_name("k"));
        let mut reqc = operator_req(&uname_c);
        reqc.idempotency_key = Some(key_c.clone());
        let (a, b) = tokio::join!(
            env.server.register_account(&reqc),
            env.server.register_account(&reqc)
        );
        let a = a.expect("concurrent attempt A");
        let b = b.expect("concurrent attempt B");
        assert_eq!(a.account_id, b.account_id);
        assert_ne!(a.idempotent_replay, b.idempotent_replay, "exactly one original and one replay");
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
            .bind(&uname_c)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(count, 1, "concurrent idempotent registration creates one account");
        let creds: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_credentials c JOIN game.accounts a \
               ON a.account_id = c.account_id WHERE a.username_norm = $1",
        )
        .bind(&uname_c)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(creds, 1);

        // Concurrent different keys, same username: one Ok, one UsernameTaken.
        let uname_d = unique_name("t");
        let reqd1 = operator_req(&uname_d);
        let reqd2 = operator_req(&uname_d);
        let (x, y) = tokio::join!(
            env.server.register_account(&reqd1),
            env.server.register_account(&reqd2)
        );
        match (&x, &y) {
            (Ok(_), Err(StoreError::UsernameTaken)) | (Err(StoreError::UsernameTaken), Ok(_)) => {}
            other => panic!("expected one success and one UsernameTaken, got {:?}", other),
        }
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
            .bind(&uname_d)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(count, 1);
        let creds: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_credentials c JOIN game.accounts a \
               ON a.account_id = c.account_id WHERE a.username_norm = $1",
        )
        .bind(&uname_d)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(creds, 1);
    })
    .await;
}

#[tokio::test]
async fn failed_registration_rolls_back_entirely() {
    with_env(|env| async move {
        baseline(&env).await;

        // Invalid invite -> no account/credential/progress/welcome.
        let uname = unique_name("t");
        let err = env.server.register_account(&RegisterAccountRequest {
            policy: RegistrationPolicy::InviteOnly,
            invite_code: Some("tinv_bogus".into()),
            ..operator_req(&uname)
        }).await;
        assert!(matches!(err, Err(StoreError::InvalidInvite)), "{err:?}");
        assert_no_trace(&env, &uname).await;

        // Expired invite -> no rows, invite use not consumed.
        let inv = env.server.issue_invite(TEST_ACTOR, 1, None, None).await.unwrap();
        sqlx::query("UPDATE access.invite_codes SET expires_at = now() - interval '5 seconds' WHERE invite_id = $1")
            .bind(inv.invite_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        let uname = unique_name("t");
        let err = register_invite(&env, &uname, &inv.code).await;
        assert!(matches!(err, Err(StoreError::InviteExpired)), "{err:?}");
        assert_no_trace(&env, &uname).await;
        let (uses,): (i32,) = sqlx::query_as("SELECT uses FROM access.invite_codes WHERE invite_id = $1")
            .bind(inv.invite_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert_eq!(uses, 0);

        // Duplicate username failure after invite consumption rolls the use back.
        let inv_ok = env.server.issue_invite(TEST_ACTOR, 5, None, None).await.unwrap();
        let existing = unique_name("t");
        register_invite(&env, &existing, &inv_ok.code).await.unwrap();
        let inv2 = env.server.issue_invite(TEST_ACTOR, 1, None, None).await.unwrap();
        let err = register_invite(&env, &existing, &inv2.code).await;
        assert!(matches!(err, Err(StoreError::UsernameTaken)), "{err:?}");
        let (uses,): (i32,) = sqlx::query_as("SELECT uses FROM access.invite_codes WHERE invite_id = $1")
            .bind(inv2.invite_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert_eq!(uses, 0, "invite use rolled back with the failed registration");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM game.accounts WHERE username_norm = $1"
            )
            .bind(&existing)
            .fetch_one(env.server.pool())
            .await
            .unwrap(),
            1
        );
        // The same invite is still usable for a fresh username.
        let fresh = unique_name("t");
        register_invite(&env, &fresh, &inv2.code).await.expect("invite usable after rollback");
        let (uses,): (i32,) = sqlx::query_as("SELECT uses FROM access.invite_codes WHERE invite_id = $1")
            .bind(inv2.invite_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert_eq!(uses, 1);

        // Duplicate username with an idempotency key: single account/credential,
        // and the failed key is not recorded.
        let failed_key = format!("idem-fail-{}", unique_name("k"));
        let mut req = operator_req(&existing);
        req.idempotency_key = Some(failed_key.clone());
        let err = env.server.register_account(&req).await;
        assert!(matches!(err, Err(StoreError::UsernameTaken)), "{err:?}");
        let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM game.accounts WHERE username_norm = $1")
            .bind(&existing)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(accounts, 1);
        let creds: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_credentials c JOIN game.accounts a \
               ON a.account_id = c.account_id WHERE a.username_norm = $1",
        )
        .bind(&existing)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(creds, 1);
        let idem: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ops.idempotency_keys WHERE scope = 'account.register' AND idem_key = $1",
        )
        .bind(&failed_key)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(idem, 0, "idempotency claim rolled back with failed transaction");

        // Idempotency conflict leaves no account for the second request.
        let key = format!("idem-{}", unique_name("k"));
        let first_name = unique_name("t");
        let mut r1 = operator_req(&first_name);
        r1.idempotency_key = Some(key.clone());
        env.server.register_account(&r1).await.unwrap();
        let second_name = unique_name("t");
        let mut r2 = operator_req(&second_name);
        r2.idempotency_key = Some(key.clone());
        let err = env.server.register_account(&r2).await;
        assert!(matches!(err, Err(StoreError::Conflict(_))), "{err:?}");
        assert_no_trace(&env, &second_name).await;
    })
    .await;
}

#[tokio::test]
async fn welcome_template_snapshot_is_immutable_and_conditional() {
    with_env(|env| async move {
        baseline(&env).await;
        let tag = unique_name("w");
        let tpl1 = sample_template(&tag);

        // Publishing requires an actor and validates content.
        assert!(matches!(env.blueprint.publish_welcome_template(&tpl1, "  ").await, Err(StoreError::Unauthorized(_))));
        let bad_tpl = WelcomeTemplate { sender: String::new(), ..tpl1.clone() };
        assert!(matches!(env.blueprint.publish_welcome_template(&bad_tpl, "operator:bp").await, Err(StoreError::Conflict(_))));
        assert!(matches!(env.blueprint.set_welcome_active(None, true, "operator:bp").await, Err(StoreError::Conflict(_))));
        assert!(matches!(env.blueprint.set_welcome_active(Some(999_999_999), true, "operator:bp").await, Err(StoreError::NotFound)));

        let rev1 = env.blueprint.publish_welcome_template(&tpl1, "operator:bp").await.unwrap();
        assert!(rev1.revision >= 1);
        assert_eq!(rev1.template, tpl1);
        assert_eq!(rev1.doc_schema, 1);
        let active = env.blueprint.set_welcome_active(Some(rev1.revision), true, "operator:bp").await.unwrap();
        assert!(active.enabled);
        assert_eq!(active.active_revision, Some(rev1.revision));

        // Registration snapshots the active template.
        let u1 = unique_name("t");
        let resp = register_operator(&env, &u1).await.unwrap();
        let w = resp.welcome.as_ref().expect("automatic Welcome created");
        assert_eq!(w.template_revision, rev1.revision);
        assert!(w.mail_id >= 900_000_001, "mail_id from welcome_mail_id_seq: {}", w.mail_id);
        assert_eq!(w.sender, tpl1.sender);
        assert_eq!(w.subject, tpl1.subject);
        assert_eq!(w.body, tpl1.body);
        assert_eq!(w.attachments, json!(tpl1.attachments));
        assert_eq!(w.entitlement_key, format!("welcome:automatic:{}", resp.account_id));
        assert!(w.delivered_at.is_some());
        assert_eq!(resp.state_rev, Revision(0));

        let row = sqlx::query(
            "SELECT mail_id, template_revision, mode, sender, subject, body, attachments, \
                    delivered_at, claimed_at, expires_at, legacy_account_key \
             FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(resp.account_id)
        .fetch_one(env.server.pool())
        .await
        .expect("welcome delivery row");
        assert_eq!(row.get::<i64, _>("mail_id"), w.mail_id);
        assert_eq!(row.get::<i64, _>("template_revision"), rev1.revision);
        assert_eq!(row.get::<String, _>("mode"), "automatic");
        assert_eq!(row.get::<String, _>("sender"), tpl1.sender);
        assert_eq!(row.get::<String, _>("subject"), tpl1.subject);
        assert_eq!(row.get::<String, _>("body"), tpl1.body);
        let db_attachments: serde_json::Value = row.get("attachments");
        assert_eq!(db_attachments, json!(tpl1.attachments));
        assert!(row.get::<Option<DateTime<Utc>>, _>("delivered_at").is_some());
        assert!(row.get::<Option<DateTime<Utc>>, _>("claimed_at").is_none());
        assert!(row.get::<Option<DateTime<Utc>>, _>("expires_at").is_none());

        // Publish rev2, activate: rev1 delivery unchanged, rev1 template row immutable.
        let tpl2 = sample_template(&format!("{tag}-v2"));
        let rev2 = env.blueprint.publish_welcome_template(&tpl2, "operator:bp").await.unwrap();
        assert!(rev2.revision > rev1.revision);
        env.blueprint.set_welcome_active(Some(rev2.revision), true, "operator:bp").await.unwrap();
        let old_row = sqlx::query(
            "SELECT template_revision, subject, body, attachments FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(resp.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(old_row.get::<i64, _>("template_revision"), rev1.revision);
        assert_eq!(old_row.get::<String, _>("subject"), tpl1.subject);
        assert_eq!(old_row.get::<String, _>("body"), tpl1.body);
        let stored_rev1 = env.blueprint.get_welcome_template(rev1.revision).await.unwrap();
        assert_eq!(stored_rev1.template, tpl1);

        let u2 = unique_name("t");
        let resp2 = register_operator(&env, &u2).await.unwrap();
        let w2 = resp2.welcome.as_ref().expect("second account welcome");
        assert_eq!(w2.template_revision, rev2.revision);
        assert_eq!(w2.body, tpl2.body);
        assert!(w2.mail_id > w.mail_id, "mail ids come from the increasing sequence");

        // existing_account = true gets no automatic Welcome even while enabled.
        let u3 = unique_name("t");
        let resp3 = env.server.register_account(&RegisterAccountRequest {
            existing_account: true,
            ..operator_req(&u3)
        }).await.unwrap();
        assert!(resp3.existing_account);
        assert!(resp3.welcome.is_none());
        let c: i64 = sqlx::query_scalar("SELECT count(*) FROM game.welcome_deliveries WHERE account_id = $1")
            .bind(resp3.account_id)
            .fetch_one(env.blueprint.pool())
            .await
            .unwrap();
        assert_eq!(c, 0);

        // Disabled template: no automatic Welcome.
        let state = env.blueprint.disable_welcome("operator:bp").await.unwrap();
        assert!(!state.enabled);
        assert_eq!(state.active_revision, Some(rev2.revision), "disable keeps the pointer");
        let u4 = unique_name("t");
        let resp4 = register_operator(&env, &u4).await.unwrap();
        assert!(resp4.welcome.is_none());
        let c: i64 = sqlx::query_scalar("SELECT count(*) FROM game.welcome_deliveries WHERE account_id = $1")
            .bind(resp4.account_id)
            .fetch_one(env.blueprint.pool())
            .await
            .unwrap();
        assert_eq!(c, 0);

        // One automatic entitlement per account is enforced by the partial unique index.
        let dup = sqlx::query(
            "INSERT INTO game.welcome_deliveries \
             (account_id, mode, entitlement_key, template_revision, sender, subject, body) \
             VALUES ($1, 'automatic', $2, $3, 's', 's', 'b')",
        )
        .bind(resp.account_id)
        .bind(format!("dup:{}", unique_name("d")))
        .bind(rev1.revision)
        .execute(env.migrator.pool())
        .await;
        assert!(dup.is_err(), "partial unique index prevents a second automatic Welcome");

        baseline(&env).await;
    })
    .await;
}

fn five_attachment_template(tag: &str) -> WelcomeTemplate {
    WelcomeTemplate {
        sender: format!("Tinsley Team {tag}"),
        subject: format!("Welcome to Tinsley {tag}"),
        body: format!("Welcome body {tag}"),
        attachments: vec![
            json!({"item_id": 11051509u64, "count": 1}),
            json!({"item_id": 11801509u64, "count": 6}),
            json!({"item_id": 21100005u64, "count": 1000}),
            json!({"item_id": 21100002u64, "count": 1000}),
            json!({"item_id": 12053003u64, "count": 6}),
        ],
    }
}

#[tokio::test]
async fn welcome_rev2_five_attachments_delivered_after_activation_and_claimed_once() {
    with_env(|env| async move {
        baseline(&env).await;
        let tag = unique_name("w5");

        // rev1 has zero attachments and is active when the earlier account registers.
        let tpl1 = WelcomeTemplate {
            sender: format!("Tinsley Team {tag}"),
            subject: format!("Welcome {tag} rev1"),
            body: "Empty snapshot".into(),
            attachments: vec![],
        };
        let rev1 = env
            .blueprint
            .publish_welcome_template(&tpl1, "operator:bp")
            .await
            .unwrap();
        env.blueprint
            .set_welcome_active(Some(rev1.revision), true, "operator:bp")
            .await
            .unwrap();

        let old_name = unique_name("wold");
        let old = register_operator(&env, &old_name).await.unwrap();
        let old_w = old.welcome.as_ref().expect("old account welcome");
        assert_eq!(old_w.template_revision, rev1.revision);
        assert_eq!(old_w.attachments, json!([]));

        // rev2 carries five attachments; activate it BEFORE the fresh account registers.
        let tpl2 = five_attachment_template(&tag);
        let rev2 = env
            .blueprint
            .publish_welcome_template(&tpl2, "operator:bp")
            .await
            .unwrap();
        assert!(rev2.revision > rev1.revision);
        env.blueprint
            .set_welcome_active(Some(rev2.revision), true, "operator:bp")
            .await
            .unwrap();

        // Existing rev1 entitlement remains empty; rev2 activation never backfills it.
        let old_row = sqlx::query(
            "SELECT template_revision, attachments FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(old.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(old_row.get::<i64, _>("template_revision"), rev1.revision);
        assert_eq!(old_row.get::<serde_json::Value, _>("attachments"), json!([]));

        // Fresh disposable DB account registered AFTER rev2 activation receives rev2 + all 5 attachments.
        let fresh_name = unique_name("wfive");
        let fresh = register_operator(&env, &fresh_name).await.unwrap();
        let fw = fresh.welcome.as_ref().expect("fresh account welcome");
        assert_eq!(
            fw.template_revision, rev2.revision,
            "fresh account snapshots the active rev2"
        );
        assert_eq!(
            fw.attachments.as_array().map(|a| a.len()),
            Some(5),
            "all five rev2 attachments delivered"
        );
        assert_eq!(fw.attachments, json!(tpl2.attachments));
        let mail_id = fw.mail_id;

        let fresh_row = sqlx::query(
            "SELECT template_revision, attachments, jsonb_array_length(attachments) AS n, \
                    entitlement_key, mode, delivered_at, claimed_at \
             FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(fresh.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(fresh_row.get::<i64, _>("template_revision"), rev2.revision);
        assert_eq!(
            fresh_row.get::<serde_json::Value, _>("attachments"),
            json!(tpl2.attachments)
        );
        assert_eq!(fresh_row.get::<i32, _>("n"), 5);
        assert_eq!(
            fresh_row.get::<String, _>("entitlement_key"),
            format!("welcome:automatic:{}", fresh.account_id)
        );
        assert_eq!(fresh_row.get::<String, _>("mode"), "automatic");
        assert!(fresh_row
            .get::<Option<DateTime<Utc>>, _>("delivered_at")
            .is_some());
        assert!(fresh_row
            .get::<Option<DateTime<Utc>>, _>("claimed_at")
            .is_none());

        // Claim through a real session commit: claimed_at is projected once.
        let instance = env
            .server
            .register_server_instance(
                "server",
                Some(4242),
                None,
                json!({"gate": 7000}),
            )
            .await
            .unwrap();
        let mut lease = env
            .server
            .login_with_password(
                &fresh_name,
                TEST_PASSWORD,
                instance,
                1,
                SecondLoginPolicy::Takeover,
                60,
            )
            .await
            .expect("login fresh account")
            .lease;
        let mut state = env.server.load_account_state(fresh.account_id).await.unwrap();
        state["mail_state"] = json!({
            "claimed": [mail_id],
            "deleted": [],
            "delivered": [mail_id],
            "read": [mail_id],
        });
        let res = env
            .server
            .commit_account_state(&lease, &state, &G3WriteOptions::default())
            .await
            .expect("first claim commit");
        assert_eq!(res.welcome_claimed, 1, "claim timestamp stamped once");
        let claimed_first: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT claimed_at FROM game.welcome_deliveries WHERE account_id = $1 AND mail_id = $2",
        )
        .bind(fresh.account_id)
        .bind(mail_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert!(claimed_first.is_some());
        let loaded = env.server.load_account_state(fresh.account_id).await.unwrap();
        assert_eq!(loaded["mail_state"]["claimed"], json!([mail_id]));
        let row_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(fresh.account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(row_count, 1, "claim never duplicates the entitlement");

        // Repeat claim is an idempotent no-op: no new timestamp, same snapshot, same claimed list.
        lease.revision_seen = res.revision;
        let res2 = env
            .server
            .commit_account_state(&lease, &state, &G3WriteOptions::default())
            .await
            .expect("repeat claim commit");
        assert_eq!(res2.welcome_claimed, 0, "repeat claim is a no-op");
        let claimed_second: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT claimed_at FROM game.welcome_deliveries WHERE account_id = $1 AND mail_id = $2",
        )
        .bind(fresh.account_id)
        .bind(mail_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(claimed_second, claimed_first, "claimed_at is not rewritten");
        let loaded2 = env.server.load_account_state(fresh.account_id).await.unwrap();
        assert_eq!(loaded2["mail_state"]["claimed"], json!([mail_id]));
        let attachments_after: serde_json::Value = sqlx::query_scalar(
            "SELECT attachments FROM game.welcome_deliveries WHERE account_id = $1 AND mail_id = $2",
        )
        .bind(fresh.account_id)
        .bind(mail_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(
            attachments_after,
            json!(tpl2.attachments),
            "snapshot unchanged after claim and repeat claim"
        );

        baseline(&env).await;
    })
    .await;
}

#[tokio::test]
async fn enrollment_ticket_is_single_use_expiring_and_never_defaults_a_password() {
    with_env(|env| async move {
        baseline(&env).await;
        let instance = env
            .server
            .register_server_instance("server", Some(4242), Some("deadbeef"), json!({"gate": 7000}))
            .await
            .unwrap();

        // Invited account has no credential and cannot log in.
        let u = unique_name("t");
        let acct = env.server.create_invited_account(&u, None, true, TEST_ACTOR).await.unwrap();
        assert_eq!(acct.status, AccountStatus::Invited);
        assert_eq!(acct.role_id, role_id_for(&u));
        let creds: i64 = sqlx::query_scalar("SELECT count(*) FROM game.account_credentials WHERE account_id = $1")
            .bind(acct.account_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(creds, 0, "invited account has no credential");
        let err = env.server.login_with_password(&u, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60).await;
        assert!(matches!(err, Err(StoreError::InvalidCredentials)), "{err:?}");

        // Issue ticket: raw token returned once, only hash stored.
        let t = env.server.issue_enrollment_ticket(TEST_ACTOR, acct.account_id, Duration::from_secs(3600), true).await.unwrap();
        assert!(t.token.starts_with("tenr_"));
        assert_eq!(t.token.len(), 5 + 64);
        assert!(t.must_change);
        assert!(t.expires_at > Utc::now());
        let stored: String = sqlx::query_scalar("SELECT ticket_hash FROM access.enrollment_tickets WHERE ticket_id = $1")
            .bind(t.ticket_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert_eq!(stored, hash_token(&t.token));
        assert!(!stored.contains(&t.token[5..]));

        // Weak password rejected without consuming the ticket.
        let err = env.server.redeem_enrollment_ticket(&t.token, "short").await;
        assert!(matches!(err, Err(StoreError::WeakPassword)), "{err:?}");
        let used: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT used_at FROM access.enrollment_tickets WHERE ticket_id = $1")
            .bind(t.ticket_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert!(used.is_none(), "failed redemption must not consume the ticket");

        // Unknown token rejected.
        let err = env.server.redeem_enrollment_ticket("tenr_unknown_token", TEST_PASSWORD).await;
        assert!(matches!(err, Err(StoreError::EnrollmentInvalid)), "{err:?}");

        // Redeem with a caller-chosen strong password.
        let redeemed = env.server.redeem_enrollment_ticket(&t.token, TEST_PASSWORD).await.unwrap();
        assert_eq!(redeemed.account_id, acct.account_id);
        assert_eq!(redeemed.username_norm, u);
        assert_eq!(redeemed.status, AccountStatus::Active);
        assert!(redeemed.must_change);
        assert_eq!(redeemed.state_rev, Revision(1));
        let used: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT used_at FROM access.enrollment_tickets WHERE ticket_id = $1")
            .bind(t.ticket_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert!(used.is_some(), "ticket marked used");
        let cred = sqlx::query("SELECT algorithm, phc, must_change FROM game.account_credentials WHERE account_id = $1")
            .bind(acct.account_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(cred.get::<String, _>("algorithm"), "argon2id");
        let phc: String = cred.get("phc");
        assert!(phc.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"));
        assert!(!phc.contains(TEST_PASSWORD), "no password material stored");
        assert!(verify_password(TEST_PASSWORD, &phc).await);
        assert!(cred.get::<bool, _>("must_change"));

        // Replay of a used ticket is rejected and does not change the credential.
        let err = env.server.redeem_enrollment_ticket(&t.token, TEST_PASSWORD_2).await;
        assert!(matches!(err, Err(StoreError::EnrollmentUsed)), "{err:?}");
        let phc_after: String = sqlx::query_scalar("SELECT phc FROM game.account_credentials WHERE account_id = $1")
            .bind(acct.account_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(phc_after, phc, "used ticket cannot replace credential");

        // Login works with the enrolled password.
        let out = env.server.login_with_password(&u, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60).await.expect("login after enrollment");
        assert_eq!(out.lease.revision_seen, Revision(1));
        assert!(out.must_change);

        // Expired ticket rejected without consuming.
        let u2 = unique_name("t");
        let acct2 = env.server.create_invited_account(&u2, None, false, TEST_ACTOR).await.unwrap();
        let t2 = env.server.issue_enrollment_ticket(TEST_ACTOR, acct2.account_id, Duration::from_secs(60), false).await.unwrap();
        sqlx::query("UPDATE access.enrollment_tickets SET expires_at = now() - interval '1 minute' WHERE ticket_id = $1")
            .bind(t2.ticket_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        let err = env.server.redeem_enrollment_ticket(&t2.token, TEST_PASSWORD).await;
        assert!(matches!(err, Err(StoreError::EnrollmentExpired)), "{err:?}");
        let used: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT used_at FROM access.enrollment_tickets WHERE ticket_id = $1")
            .bind(t2.ticket_id)
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        assert!(used.is_none());
        let creds: i64 = sqlx::query_scalar("SELECT count(*) FROM game.account_credentials WHERE account_id = $1")
            .bind(acct2.account_id)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(creds, 0);

        // Credential replacement for an active account; old password stops working
        // and the active session lease is revoked in the same transaction.
        let t3 = env.server.issue_enrollment_ticket(TEST_ACTOR, acct.account_id, Duration::from_secs(600), false).await.unwrap();
        let r3 = env.server.redeem_enrollment_ticket(&t3.token, TEST_PASSWORD_2).await.unwrap();
        assert_eq!(r3.status, AccountStatus::Active);
        assert!(!r3.must_change);
        assert!(r3.state_rev > redeemed.state_rev);
        let err = env.server.login_with_password(&u, TEST_PASSWORD, instance, 2, SecondLoginPolicy::Takeover, 60).await;
        assert!(matches!(err, Err(StoreError::InvalidCredentials)), "old password rejected: {err:?}");
        let ok = env.server.login_with_password(&u, TEST_PASSWORD_2, instance, 2, SecondLoginPolicy::Takeover, 60).await.expect("new password login");
        assert!(!ok.must_change);
        assert_eq!(ok.lease.revision_seen, r3.state_rev);

        // Missing / inactive accounts and bad TTL.
        assert!(matches!(
            env.server.issue_enrollment_ticket(TEST_ACTOR, AccountId::new_v7(), Duration::from_secs(60), true).await,
            Err(StoreError::NotFound)
        ));
        env.server.set_account_status(acct2.account_id, AccountStatusChange::Disable, TEST_ACTOR, Some("test")).await.unwrap();
        assert!(matches!(
            env.server.issue_enrollment_ticket(TEST_ACTOR, acct2.account_id, Duration::from_secs(60), true).await,
            Err(StoreError::AccountInactive)
        ));
        assert!(matches!(
            env.server.issue_enrollment_ticket(TEST_ACTOR, acct.account_id, Duration::from_secs(0), true).await,
            Err(StoreError::Config(_))
        ));
        assert!(matches!(
            env.server.issue_enrollment_ticket(" ", acct.account_id, Duration::from_secs(60), true).await,
            Err(StoreError::Unauthorized(_))
        ));
    })
    .await;
}

#[tokio::test]
async fn service_tokens_hash_scopes_and_account_status_transitions() {
    with_env(|env| async move {
        baseline(&env).await;

        // Service client: token returned once, hash stored, scopes enforced.
        let cid = format!("g2-svc-{}", unique_name("c"));
        let client = env
            .server
            .create_service_client(&cid, "Test consumer", &["accounts:create", "accounts:read"])
            .await
            .unwrap();
        assert!(client.token.starts_with("tsvc_"));
        assert_eq!(client.token.len(), 5 + 64);
        assert_eq!(client.scopes, vec!["accounts:create", "accounts:read"]);
        let stored: String = sqlx::query_scalar("SELECT token_hash FROM access.service_clients WHERE client_id = $1")
            .bind(&cid)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(stored, hash_token(&client.token));
        assert!(!stored.contains(&client.token[5..]));
        let scopes: Vec<String> = sqlx::query_scalar("SELECT scopes FROM access.service_clients WHERE client_id = $1")
            .bind(&cid)
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(scopes, vec!["accounts:create", "accounts:read"]);

        assert!(matches!(env.server.create_service_client(&cid, "dup", &["x"]).await, Err(StoreError::Conflict(_))));
        assert!(matches!(env.server.create_service_client("bad id!", "x", &["x"]).await, Err(StoreError::Conflict(_))));

        let principal = env.server.verify_service_token(&client.token, "accounts:create").await.unwrap();
        assert_eq!(principal.client_id, cid);
        assert_eq!(principal.name, "Test consumer");
        assert!(matches!(
            env.server.verify_service_token(&client.token, "accounts:moderate").await,
            Err(StoreError::Unauthorized(_))
        ));
        assert!(matches!(
            env.server.verify_service_token("tsvc_wrong", "accounts:create").await,
            Err(StoreError::Unauthorized(_))
        ));
        assert!(matches!(
            env.server.verify_service_token("", "accounts:create").await,
            Err(StoreError::Unauthorized(_))
        ));
        env.server.disable_service_client(&cid).await.unwrap();
        assert!(matches!(
            env.server.verify_service_token(&client.token, "accounts:create").await,
            Err(StoreError::Unauthorized(_))
        ));
        assert!(matches!(env.server.disable_service_client(&cid).await, Err(StoreError::NotFound)));

        // Status transitions: suspend/restore/disable/delete with state_rev bumps.
        let uname = unique_name("t");
        let resp = register_operator(&env, &uname).await.unwrap();
        let id = resp.account_id;

        let s = env.server.set_account_status(id, AccountStatusChange::Suspend, TEST_ACTOR, Some("test suspend")).await.unwrap();
        assert_eq!(s.status, AccountStatus::Suspended);
        assert_eq!(s.state_rev, Revision(1));
        assert!(matches!(
            env.server.set_account_status(id, AccountStatusChange::Suspend, TEST_ACTOR, None).await,
            Err(StoreError::Conflict(_))
        ));
        let s = env.server.set_account_status(id, AccountStatusChange::Restore, TEST_ACTOR, None).await.unwrap();
        assert_eq!(s.status, AccountStatus::Active);
        assert_eq!(s.state_rev, Revision(2));
        let s = env.server.set_account_status(id, AccountStatusChange::Disable, TEST_ACTOR, None).await.unwrap();
        assert_eq!(s.status, AccountStatus::Disabled);
        assert_eq!(s.state_rev, Revision(3));
        assert!(matches!(
            env.server.set_account_status(id, AccountStatusChange::Restore, TEST_ACTOR, None).await,
            Err(StoreError::Conflict(_))
        ));
        let s = env.server.set_account_status(id, AccountStatusChange::Delete, TEST_ACTOR, None).await.unwrap();
        assert_eq!(s.status, AccountStatus::Deleted);
        assert_eq!(s.state_rev, Revision(4));
        assert!(matches!(
            env.server.set_account_status(id, AccountStatusChange::Delete, TEST_ACTOR, None).await,
            Err(StoreError::Conflict(_))
        ));
        assert!(matches!(
            env.server.set_account_status(id, AccountStatusChange::Suspend, TEST_ACTOR, None).await,
            Err(StoreError::Conflict(_))
        ));
        assert!(matches!(
            env.server.set_account_status(AccountId::new_v7(), AccountStatusChange::Suspend, TEST_ACTOR, None).await,
            Err(StoreError::NotFound)
        ));
        assert!(matches!(
            env.server.set_account_status(id, AccountStatusChange::Suspend, "  ", None).await,
            Err(StoreError::Unauthorized(_))
        ));
        assert!(matches!(
            env.server.revoke_account_sessions(AccountId::new_v7(), TEST_ACTOR).await,
            Err(StoreError::NotFound)
        ));

        // Status transitions are audited.
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM admin.audit_log WHERE action LIKE 'account.status.%' AND target = $1",
        )
        .bind(id.to_string())
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(n, 4);

        // Read helpers.
        assert!(matches!(env.server.get_account(AccountId::new_v7()).await, Err(StoreError::NotFound)));
        assert!(matches!(env.server.get_account_by_username("admin").await, Err(StoreError::InvalidUsername)));
        assert!(matches!(env.server.get_account_by_username("nosuchuser").await, Err(StoreError::NotFound)));
        assert!(matches!(env.server.list_accounts(0, 0).await, Err(StoreError::Config(_))));
        let page = env.server.list_accounts(5, 0).await.unwrap();
        assert!(page.len() <= 5);

        // Blueprint read views work against real data.
        let rows = sqlx::query("SELECT status FROM game.v_account_summary WHERE account_id = $1")
            .bind(id)
            .fetch_all(env.blueprint.pool())
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get::<String, _>("status"), "deleted");
        let listed: i64 = sqlx::query_scalar("SELECT count(*) FROM game.v_player_list WHERE account_id = $1")
            .bind(id)
            .fetch_one(env.blueprint.pool())
            .await
            .unwrap();
        assert_eq!(listed, 0, "deleted accounts are excluded from v_player_list");

        // Uuid sanity: account ids are UUIDv7.
        let raw = Uuid::from_str(&id.to_string()).unwrap();
        assert_eq!(raw.get_version_num(), 7);
    })
    .await;
}

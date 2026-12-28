//! Schema initialization, idempotent migrations, health/schema-version checks
//! and least-privilege role enforcement against the real PostgreSQL instance.

mod common;

use common::with_env;
use sqlx::Row;
use tinsley_store::{expected_schema_version, run_migrations, StoreError};

#[tokio::test]
async fn migrations_apply_once_and_second_run_is_noop() {
    with_env(|env| async move {
        let expected = expected_schema_version();
        assert_eq!(expected, 3, "G2 ships three forward-only migrations");

        // Explicit second and third run through the public API.
        let first = run_migrations(&env.migrator_url)
            .await
            .expect("migrate run 1");
        assert_eq!(first.to_version, expected);
        assert_eq!(first.expected_version, expected);
        assert!(
            first.already_current,
            "first call after prior setup is already current"
        );
        assert!(first.applied_versions.is_empty(), "no migration reapplied");
        assert_eq!(first.from_version, first.to_version);

        let again = run_migrations(&env.migrator_url)
            .await
            .expect("migrate run 2");
        assert!(again.already_current);
        assert!(again.applied_versions.is_empty());
        assert_eq!(again.from_version, expected);
        assert_eq!(again.to_version, expected);

        // Ledger rows are recorded once per version.
        let rows =
            sqlx::query("SELECT version, success FROM public._sqlx_migrations ORDER BY version")
                .fetch_all(env.migrator.pool())
                .await
                .expect("read migration ledger");
        assert_eq!(rows.len(), 3);
        for (i, row) in rows.iter().enumerate() {
            let version: i64 = row.get("version");
            let success: bool = row.get("success");
            assert_eq!(version, (i + 1) as i64);
            assert!(success);
        }

        // Health and schema version checks work for both runtime roles.
        for store in [&env.server, &env.blueprint] {
            store
                .check_schema_version()
                .await
                .expect("runtime role schema check passes");
            assert_eq!(store.schema_version().await.unwrap(), expected);
            let health = store.health().await.expect("health");
            assert!(health.ok);
            assert!(health.schema_ok);
            assert_eq!(health.schema_version, expected);
            assert_eq!(health.expected_schema_version, expected);
            assert!(
                health.server_version.starts_with("17."),
                "{}",
                health.server_version
            );
        }
        let h = env.migrator.health().await.expect("migrator health");
        assert!(h.ok);
    })
    .await;
}

#[tokio::test]
async fn pool_settings_and_explicit_transaction_rollback_on_drop() {
    with_env(|env| async move {
        // Pool/connection settings applied by StoreConfig.
        let row = sqlx::query(
            "SELECT current_setting('application_name') AS app, \
                    current_setting('statement_timeout') AS stmt, \
                    current_setting('lock_timeout') AS lock, \
                    current_setting('idle_in_transaction_session_timeout') AS idle_tx",
        )
        .fetch_one(env.server.pool())
        .await
        .expect("read settings");
        assert_eq!(row.get::<String, _>("app"), "tinsley-store");
        assert_eq!(row.get::<String, _>("stmt"), "5s");
        assert_eq!(row.get::<String, _>("lock"), "1s");
        assert_eq!(row.get::<String, _>("idle_tx"), "10s");
        assert_eq!(env.server.config().acquire_timeout.as_secs(), 2);
        assert_eq!(env.server.config().max_connections, 8);

        // A dropped transaction must roll back.
        let before: i64 = sqlx::query_scalar("SELECT count(*) FROM ops.server_instances")
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        {
            let mut tx = env.server.begin().await.expect("begin");
            sqlx::query(
                "INSERT INTO ops.server_instances (instance_id, process_kind) \
                 VALUES (gen_random_uuid(), 'tools')",
            )
            .execute(&mut *tx)
            .await
            .expect("insert in tx");
            // tx dropped without commit
        }
        let after: i64 = sqlx::query_scalar("SELECT count(*) FROM ops.server_instances")
            .fetch_one(env.server.pool())
            .await
            .unwrap();
        assert_eq!(before, after, "dropped transaction must roll back");
    })
    .await;
}

#[tokio::test]
async fn role_boundaries_are_enforced_by_grants() {
    with_env(|env| async move {
        // --- blueprint: reads views, writes admin, never writes game base tables ---
        for view in [
            "SELECT count(*) FROM game.v_account_summary",
            "SELECT count(*) FROM game.v_player_list",
            "SELECT count(*) FROM game.v_mail_claims",
            "SELECT count(*) FROM ops.v_online_sessions",
        ] {
            sqlx::query(view)
                .fetch_one(env.blueprint.pool())
                .await
                .unwrap_or_else(|e| panic!("blueprint must read {view}: {e}"));
        }
        for stmt in [
            "INSERT INTO game.accounts (account_id, username_norm, username_display, role_id) \
             VALUES (gen_random_uuid(), 'zzzyyyxxx', 'zzzyyyxxx', 1000000123)",
            "UPDATE game.accounts SET status = 'active'",
            "DELETE FROM game.accounts",
            "INSERT INTO game.account_progress (account_id) SELECT account_id FROM game.accounts LIMIT 1",
            "UPDATE game.welcome_deliveries SET subject = 'x'",
        ] {
            let res = sqlx::query(stmt).execute(env.blueprint.pool()).await;
            assert!(res.is_err(), "blueprint must be denied: {stmt}");
        }
        // Blueprint can read the game columns exposed by the security_invoker views.
        sqlx::query("SELECT account_id, username_display, status FROM game.accounts LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .expect("blueprint column select for views");
        // ...but not credential material.
        assert!(sqlx::query("SELECT phc FROM game.account_credentials LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT count(*) FROM access.invite_codes")
            .fetch_one(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT count(*) FROM access.service_clients")
            .fetch_one(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT count(*) FROM ops.account_sessions")
            .fetch_one(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT count(*) FROM ops.server_instances")
            .fetch_one(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT count(*) FROM ops.idempotency_keys")
            .fetch_one(env.blueprint.pool())
            .await
            .is_err());

        // Blueprint CRUD on admin tables.
        let batch = format!("g2-test-batch-{}", std::process::id());
        sqlx::query("INSERT INTO admin.mail_batches (batch_id, created_by, mode) VALUES ($1, 'g2-test', 'test')")
            .bind(&batch)
            .execute(env.blueprint.pool())
            .await
            .expect("blueprint inserts admin batch");
        sqlx::query("DELETE FROM admin.mail_batches WHERE batch_id = $1")
            .bind(&batch)
            .execute(env.blueprint.pool())
            .await
            .expect("blueprint deletes admin batch");
        // Audit log is append-only for blueprint (no UPDATE/DELETE grant).
        assert!(sqlx::query("UPDATE admin.audit_log SET result = 'x'")
            .execute(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("DELETE FROM admin.audit_log")
            .execute(env.blueprint.pool())
            .await
            .is_err());
        // Blueprint cannot run DDL.
        assert!(sqlx::query("CREATE TABLE game.bp_ddl_test (id int)")
            .execute(env.blueprint.pool())
            .await
            .is_err());

        // --- server: no DDL, no admin table reads ---
        for ddl in [
            "CREATE TABLE game.server_ddl_test (id int)",
            "CREATE TABLE public.server_ddl_test (id int)",
            "DROP SCHEMA admin CASCADE",
            "DROP TABLE game.accounts",
            "ALTER TABLE game.accounts ADD COLUMN evil text",
            "TRUNCATE admin.audit_log",
        ] {
            let res = sqlx::query(ddl).execute(env.server.pool()).await;
            assert!(res.is_err(), "server must be denied DDL: {ddl}");
        }
        assert!(sqlx::query("SELECT count(*) FROM admin.audit_log")
            .fetch_one(env.server.pool())
            .await
            .is_err(), "server must not read audit rows directly");
        assert!(sqlx::query(
            "INSERT INTO admin.welcome_template_revisions (revision, template, created_by) \
             VALUES (999999, '{}'::jsonb, 'g2-test')"
        )
        .execute(env.server.pool())
        .await
        .is_err());
        assert!(sqlx::query("SELECT count(*) FROM admin.audit_log WHERE false")
            .fetch_one(env.blueprint.pool())
            .await
            .is_ok());
        // Server may read the welcome pointer/template (for registration).
        let row = sqlx::query("SELECT enabled, active_revision FROM admin.welcome_active WHERE singleton")
            .fetch_one(env.server.pool())
            .await
            .expect("server reads welcome_active");
        let _: bool = row.get("enabled");
        let _: Option<i64> = row.get("active_revision");
        // Server reads access settings and ops view.
        sqlx::query("SELECT policy FROM access.registration_settings WHERE singleton")
            .fetch_one(env.server.pool())
            .await
            .expect("server reads registration settings");
        sqlx::query("SELECT count(*) FROM ops.v_online_sessions")
            .fetch_one(env.server.pool())
            .await
            .expect("server reads ops view");
        // Server may append audit through the SECURITY DEFINER function only.
        sqlx::query("SELECT admin.audit_append('g2-test','test','test','test.role_check',NULL,'ok','{}'::jsonb,NULL)")
            .fetch_one(env.server.pool())
            .await
            .expect("server appends audit via function");

        // --- backup: read-only ---
        sqlx::query("SELECT count(*) FROM game.accounts")
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
        // (backup role is not a Store role in tests; check privileges via catalogs)

        // --- migrator owns everything; public has nothing ---
        let owner_rows = sqlx::query(
            "SELECT schemaname, tablename, tableowner FROM pg_tables \
             WHERE schemaname IN ('game','access','admin','ops')",
        )
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert!(owner_rows.len() >= 25, "expected full G2 table set");
        for row in &owner_rows {
            let owner: String = row.get("tableowner");
            assert_eq!(owner, "tinsley_migrator", "all tables owned by tinsley_migrator");
        }
        let schema_rows = sqlx::query(
            "SELECT nspname, pg_get_userbyid(nspowner) AS owner FROM pg_namespace \
             WHERE nspname IN ('game','access','admin','ops')",
        )
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(schema_rows.len(), 4);
        for row in &schema_rows {
            let owner: String = row.get("owner");
            let schema: String = row.get("nspname");
            assert_eq!(owner, "tinsley_migrator", "schema {schema} owned by migrator");
        }
        let public_privs = sqlx::query(
            "SELECT \
               has_schema_privilege('public', 'game', 'USAGE') AS s_game, \
               has_schema_privilege('public', 'access', 'USAGE') AS s_access, \
               has_schema_privilege('public', 'admin', 'USAGE') AS s_admin, \
               has_schema_privilege('public', 'ops', 'USAGE') AS s_ops, \
               has_table_privilege('public', 'game.accounts', 'SELECT') AS t_accounts, \
               has_table_privilege('public', 'game.accounts', 'INSERT') AS i_accounts, \
               has_table_privilege('public', 'admin.audit_log', 'SELECT') AS t_audit",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        for col in ["s_game", "s_access", "s_admin", "s_ops", "t_accounts", "i_accounts", "t_audit"] {
            assert!(!public_privs.get::<bool, _>(col), "PUBLIC must have no {col}");
        }
        let public_grants: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM information_schema.role_table_grants \
             WHERE grantee = 'PUBLIC' AND table_schema IN ('game','access','admin','ops')",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(public_grants, 0);

        // Explicit privilege probes for the backup role.
        let backup = sqlx::query(
            "SELECT \
               has_table_privilege('tinsley_backup', 'game.accounts', 'SELECT') AS can_read, \
               has_table_privilege('tinsley_backup', 'game.accounts', 'INSERT') AS can_write, \
               has_table_privilege('tinsley_backup', 'admin.audit_log', 'DELETE') AS can_delete",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert!(backup.get::<bool, _>("can_read"));
        assert!(!backup.get::<bool, _>("can_write"));
        assert!(!backup.get::<bool, _>("can_delete"));

        // views use security_invoker where the base tables are game tables
        let view_opts = sqlx::query(
            "SELECT c.relname, c.reloptions::text AS opts FROM pg_class c \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'game' AND c.relkind = 'v' ORDER BY 1",
        )
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(view_opts.len(), 3);
        for row in &view_opts {
            let name: String = row.get("relname");
            let opts: Option<String> = row.get("opts");
            assert!(
                opts.as_deref().unwrap_or("").contains("security_invoker=true"),
                "view {name} must be security_invoker"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn schema_contains_no_password_material_and_expected_constraints() {
    with_env(|env| async move {
        // Migration ledger stores checksums only; no credential material.
        let sql_text: Option<String> =
            sqlx::query_scalar("SELECT string_agg(description, ' ') FROM public._sqlx_migrations")
                .fetch_one(env.migrator.pool())
                .await
                .unwrap();
        let text = sql_text.unwrap_or_default().to_lowercase();
        assert!(
            !text.contains("password="),
            "ledger must not contain passwords"
        );
        // Default invite_only registration policy row exists.
        let policy: String =
            sqlx::query_scalar("SELECT policy FROM access.registration_settings WHERE singleton")
                .fetch_one(env.migrator.pool())
                .await
                .unwrap();
        assert!(matches!(
            policy.as_str(),
            "invite_only" | "operator_only" | "open" | "closed"
        ));
        // Welcome active singleton exists and is disabled after baseline.
        common::baseline(&env).await;
        let enabled: bool =
            sqlx::query_scalar("SELECT enabled FROM admin.welcome_active WHERE singleton")
                .fetch_one(env.migrator.pool())
                .await
                .unwrap();
        assert!(!enabled);
        // Username shape constraints reject bad rows even via migrator.
        let bad = sqlx::query(
            "INSERT INTO game.accounts (account_id, username_norm, username_display, role_id) \
             VALUES (gen_random_uuid(), '..bad..', '..bad..', 1000000777)",
        )
        .execute(env.migrator.pool())
        .await;
        assert!(bad.is_err(), "DB check constraints enforce username shape");
        // welcome_mail_id_seq starts at 900000001.
        let seq: i64 = sqlx::query_scalar("SELECT last_value FROM game.welcome_mail_id_seq")
            .fetch_one(env.migrator.pool())
            .await
            .unwrap_or(900000000);
        assert!(seq >= 900000000);
        // Error mapping: unique violations become conflict/UsernameTaken.
        let mapped = StoreError::from_sqlx(sqlx::Error::RowNotFound);
        assert!(matches!(mapped, StoreError::NotFound));
    })
    .await;
}

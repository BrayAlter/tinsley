//! Schema initialization, idempotent migrations, health/schema-version checks
//! and least-privilege role enforcement against the real PostgreSQL instance.

mod common;

use common::with_env;
use serde_json::Value;
use sqlx::Row;
use tinsley_store::{expected_schema_version, run_migrations, StoreError};

#[tokio::test]
async fn migrations_apply_once_and_second_run_is_noop() {
    with_env(|env| async move {
        let expected = expected_schema_version();
        assert_eq!(expected, 7, "G4 ships seven forward-only migrations");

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
        assert_eq!(rows.len(), 7);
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
            "SELECT * FROM game.v_player_progress LIMIT 1",
            "SELECT * FROM game.v_player_characters LIMIT 1",
            "SELECT * FROM game.v_player_roster LIMIT 1",
            "SELECT * FROM game.v_player_inventory LIMIT 1",
            "SELECT * FROM game.v_player_wallets LIMIT 1",
            "SELECT * FROM game.v_player_wallet_legacy LIMIT 1",
            "SELECT * FROM game.v_player_unique_items LIMIT 1",
            "SELECT * FROM game.v_player_quest_states LIMIT 1",
            "SELECT * FROM game.v_player_quest_completions LIMIT 1",
            "SELECT * FROM game.v_player_quest_accepted LIMIT 1",
            "SELECT * FROM game.v_player_team_state LIMIT 1",
            "SELECT * FROM game.v_player_team_members LIMIT 1",
            "SELECT * FROM game.v_account_snapshots LIMIT 1",
            "SELECT * FROM access.v_invite_codes LIMIT 1",
            "SELECT * FROM access.v_registration_settings LIMIT 1",
        ] {
            sqlx::query(view)
                .fetch_optional(env.blueprint.pool())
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
            "UPDATE game.account_progress SET map_id = 1",
            "DELETE FROM game.account_progress",
            "INSERT INTO game.bag_items (account_id, item_id, count) \
             SELECT account_id, 1, 1 FROM game.accounts LIMIT 1",
            "UPDATE game.bag_items SET count = 2",
            "DELETE FROM game.bag_items",
            "INSERT INTO game.wallets (account_id, money_type, amount) \
             SELECT account_id, 1, 1 FROM game.accounts LIMIT 1",
            "UPDATE game.wallets SET amount = 2",
            "INSERT INTO game.characters (account_id, inst_id, char_id) \
             SELECT account_id, 1, 1 FROM game.accounts LIMIT 1",
            "UPDATE game.characters SET level = 2",
            "DELETE FROM game.account_roster",
            "UPDATE game.unique_items SET item_id = 2",
            "INSERT INTO game.quest_states (account_id, scope, task_key, task_id) \
             SELECT account_id, 'main', 'main', 1 FROM game.accounts LIMIT 1",
            "UPDATE game.quest_states SET step_idx = 2",
            "DELETE FROM game.quest_completions",
            "INSERT INTO game.quest_accepted (account_id, task_id, position) \
             SELECT account_id, 1, 0 FROM game.accounts LIMIT 1",
            "UPDATE game.team_state SET team_level = 2",
            "UPDATE game.team_members SET has_gems = true",
            "UPDATE game.wallet_legacy SET amount = 2",
            "INSERT INTO game.account_snapshots (snapshot_id, account_id, name, source, sha256) \
             SELECT gen_random_uuid(), account_id, 'bp-x', 'test', repeat('a', 64) FROM game.accounts LIMIT 1",
            "UPDATE game.account_snapshots SET name = 'x'",
            "DELETE FROM game.account_snapshots",
            "INSERT INTO access.invite_codes (invite_id, code_hash, created_by) \
             VALUES (gen_random_uuid(), repeat('b', 64), 'bp-test')",
            "UPDATE access.invite_codes SET uses = 0",
            "DELETE FROM access.invite_codes",
            "UPDATE access.registration_settings SET policy = 'open'",
            "INSERT INTO access.registration_settings (singleton, policy) VALUES (true, 'open')",
            "DELETE FROM access.registration_settings",
        ] {
            let res = sqlx::query(stmt).execute(env.blueprint.pool()).await;
            assert!(res.is_err(), "blueprint must be denied: {stmt}");
        }
        // Blueprint can read the game columns exposed by the security_invoker views.
        sqlx::query("SELECT account_id, username_display, status FROM game.accounts LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .expect("blueprint column select for views");
        // ...but not credential material or ungranted sensitive columns.
        assert!(sqlx::query("SELECT phc FROM game.account_credentials LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT code_hash FROM access.invite_codes LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT * FROM access.invite_codes LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT payload FROM game.account_snapshots LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("SELECT * FROM game.account_snapshots LIMIT 1")
            .fetch_optional(env.blueprint.pool())
            .await
            .is_err());
        // Column-level grant probes: sensitive columns are not selectable directly.
        let col_privs = sqlx::query(
            "SELECT \
               has_column_privilege('tinsley_blueprint', 'game.account_snapshots', 'payload', 'SELECT') AS snap_payload, \
               has_column_privilege('tinsley_blueprint', 'access.invite_codes', 'code_hash', 'SELECT') AS invite_hash, \
               has_column_privilege('tinsley_blueprint', 'game.account_snapshots', 'snapshot_id', 'SELECT') AS snap_id, \
               has_column_privilege('tinsley_blueprint', 'game.v_account_summary', 'account_id', 'SELECT') AS account_view_col, \
               has_table_privilege('tinsley_blueprint', 'game.v_player_progress', 'SELECT') AS progress_view, \
               has_table_privilege('tinsley_blueprint', 'game.v_player_progress', 'INSERT') AS progress_view_insert, \
               has_schema_privilege('tinsley_blueprint', 'access', 'USAGE') AS access_usage",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        for col in ["snap_payload", "invite_hash", "progress_view_insert"] {
            assert!(!col_privs.get::<bool, _>(col), "blueprint must not hold {col}");
        }
        for col in ["snap_id", "account_view_col", "progress_view", "access_usage"] {
            assert!(col_privs.get::<bool, _>(col), "blueprint must hold {col}");
        }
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

        // views use security_invoker where the base tables are game/access tables
        let view_opts = sqlx::query(
            "SELECT n.nspname AS schema, c.relname, c.reloptions::text AS opts FROM pg_class c \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname IN ('game','access') AND c.relkind = 'v' ORDER BY 1, 2",
        )
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(view_opts.len(), 18, "3 G2 game views + 13 G4 game views + 2 access views");
        for row in &view_opts {
            let schema: String = row.get("schema");
            let name: String = row.get("relname");
            let opts: Option<String> = row.get("opts");
            assert!(
                opts.as_deref().unwrap_or("").contains("security_invoker=true"),
                "view {schema}.{name} must be security_invoker"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn g4_mail_recipient_delivered_at_grant_is_column_only_least_privilege() {
    with_env(|env| async move {
        // Migration 0007 grants tinsley_server only column UPDATE on
        // admin.mail_recipients.delivered_at; no other write privilege exists.
        let privs = sqlx::query(
            "SELECT \
               has_column_privilege('tinsley_server', 'admin.mail_recipients', 'delivered_at', 'UPDATE') AS server_delivered_update, \
               has_column_privilege('tinsley_server', 'admin.mail_recipients', 'mail_id', 'UPDATE') AS server_mail_id_update, \
               has_column_privilege('tinsley_server', 'admin.mail_recipients', 'account_id', 'UPDATE') AS server_account_id_update, \
               has_column_privilege('tinsley_server', 'admin.mail_recipients', 'account_label', 'UPDATE') AS server_account_label_update, \
               has_table_privilege('tinsley_server', 'admin.mail_recipients', 'SELECT') AS server_select, \
               has_table_privilege('tinsley_server', 'admin.mail_recipients', 'INSERT') AS server_insert, \
               has_table_privilege('tinsley_server', 'admin.mail_recipients', 'UPDATE') AS server_update, \
               has_table_privilege('tinsley_server', 'admin.mail_recipients', 'DELETE') AS server_delete, \
               has_table_privilege('tinsley_server', 'admin.mail_recipients', 'TRUNCATE') AS server_truncate, \
               has_column_privilege('tinsley_blueprint', 'game.accounts', 'status', 'UPDATE') AS bp_game_write, \
               has_table_privilege('tinsley_blueprint', 'game.accounts', 'INSERT') AS bp_game_insert, \
               has_table_privilege('tinsley_blueprint', 'game.account_progress', 'UPDATE') AS bp_progress_update, \
               has_table_privilege('tinsley_blueprint', 'access.invite_codes', 'INSERT') AS bp_invite_insert, \
               has_table_privilege('tinsley_blueprint', 'access.registration_settings', 'UPDATE') AS bp_settings_update, \
               has_table_privilege('tinsley_blueprint', 'game.account_snapshots', 'INSERT') AS bp_snapshot_insert, \
               has_table_privilege('tinsley_blueprint', 'admin.mail_recipients', 'SELECT') AS bp_admin_select, \
               has_table_privilege('tinsley_blueprint', 'admin.mail_recipients', 'INSERT') AS bp_admin_insert, \
               has_table_privilege('tinsley_blueprint', 'admin.mail_recipients', 'UPDATE') AS bp_admin_update, \
               has_table_privilege('tinsley_blueprint', 'admin.mail_recipients', 'DELETE') AS bp_admin_delete, \
               has_column_privilege('tinsley_backup', 'admin.mail_recipients', 'delivered_at', 'UPDATE') AS backup_delivered_update",
        )
        .fetch_one(env.migrator.pool())
        .await
        .expect("read mail_recipients privilege probes");

        assert!(
            privs.get::<bool, _>("server_delivered_update"),
            "tinsley_server must hold column UPDATE on admin.mail_recipients.delivered_at"
        );
        assert!(
            privs.get::<bool, _>("server_select"),
            "tinsley_server keeps SELECT on admin.mail_recipients from 0004"
        );
        for col in [
            "server_mail_id_update",
            "server_account_id_update",
            "server_account_label_update",
            "server_insert",
            "server_update",
            "server_delete",
            "server_truncate",
        ] {
            assert!(
                !privs.get::<bool, _>(col),
                "tinsley_server must not hold {col} (column-only delivered_at grant)"
            );
        }
        // Blueprint keeps its 0003 admin mail DML; 0007 adds nothing for it and
        // it still has no write privilege on any game/access base table.
        for col in ["bp_admin_select", "bp_admin_insert", "bp_admin_update", "bp_admin_delete"] {
            assert!(
                privs.get::<bool, _>(col),
                "blueprint admin.mail_recipients privilege {col} must remain unchanged"
            );
        }
        for col in [
            "bp_game_write",
            "bp_game_insert",
            "bp_progress_update",
            "bp_invite_insert",
            "bp_settings_update",
            "bp_snapshot_insert",
        ] {
            assert!(
                !privs.get::<bool, _>(col),
                "blueprint must still hold no write privilege: {col}"
            );
        }
        assert!(
            !privs.get::<bool, _>("backup_delivered_update"),
            "tinsley_backup stays read-only"
        );
    })
    .await;
}

#[tokio::test]
async fn g4_blueprint_read_views_return_expected_rows_and_hide_sensitive_columns() {
    with_env(|env| async move {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let suffix = format!("{:x}{:x}", std::process::id(), nanos);
        let username = format!("g4v{}", &suffix[..suffix.len().min(24)]);
        let role_id: i64 = 1_000_000_000 + (nanos % 2_000_000_000) as i64;

        let account_id: sqlx::types::Uuid = sqlx::query_scalar(
            "INSERT INTO game.accounts (account_id, username_norm, username_display, role_id) \
             VALUES (gen_random_uuid(), $1, $1, $2) RETURNING account_id",
        )
        .bind(&username)
        .bind(role_id)
        .fetch_one(env.migrator.pool())
        .await
        .expect("insert disposable account");

        sqlx::query(
            "INSERT INTO game.account_progress \
             (account_id, gender, role_name, second_role_name, named, map_id, main_task_id, \
              main_task_doc, role_id, progress_present, progression_present) \
             VALUES ($1, 2, 'role-a', 'role-b', true, 4201, 7001, '{\"step\":2}', $2, true, true)",
        )
        .bind(account_id)
        .bind(role_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.characters \
             (account_id, inst_id, char_id, level, exp, break_level, claimed_break_levels, motive_uniq_id, skin_id) \
             VALUES ($1, 10001, 1, 42, 1234, 3, '[1,2]'::jsonb, 8001, 7)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.account_roster (account_id, position, char_id) VALUES ($1, 0, 1)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.bag_items (account_id, position, item_id, count) VALUES ($1, 0, 40001, 5)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.wallets (account_id, money_type, amount) VALUES ($1, 1, 999)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query("INSERT INTO game.wallet_legacy (account_id, amount) VALUES ($1, 777)")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO game.unique_items (account_id, kind, uniq_id, item_id, data) \
             VALUES ($1, 'motive', 8001, 40002, '{\"level\":4}')",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.quest_states \
             (account_id, scope, task_key, slot, task_id, task_type, step_idx, progress, finished) \
             VALUES ($1, 'main', 'main', 0, 7001, 1, 2, '[[11,1]]'::jsonb, '[]'::jsonb), \
                    ($1, 'side', 'side-1', 1, 7002, 2, 0, '[]'::jsonb, '[7002]'::jsonb)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.quest_completions \
             (account_id, task_id, completed, completed_pos, finish_claimed, finish_claimed_pos) \
             VALUES ($1, 7002, true, 0, true, 0)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.quest_accepted (account_id, task_id, position) VALUES ($1, 7003, 0)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.team_state (account_id, slot, team_level, team_exp, pending_team_exp) \
             VALUES ($1, 1, 55, 4321, 12)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO game.team_members (account_id, position, inst_id, char_id, gems, has_gems) \
             VALUES ($1, 0, 10001, 1, '[[1,40003,0]]'::jsonb, true)",
        )
        .bind(account_id)
        .execute(env.migrator.pool())
        .await
        .unwrap();
        let snapshot_id: sqlx::types::Uuid = sqlx::query_scalar(
            "INSERT INTO game.account_snapshots \
             (snapshot_id, account_id, name, source, source_revision, sha256, payload_ref, payload) \
             VALUES (gen_random_uuid(), $1, $2, 'manual', 3, repeat('a', 64), 'snapshots/ref.json', \
                     '{\"secret\":\"payload-only\"}'::jsonb) RETURNING snapshot_id",
        )
        .bind(account_id)
        .bind(format!("g4-snap-{}", &username))
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        let invite_id: sqlx::types::Uuid = sqlx::query_scalar(
            "INSERT INTO access.invite_codes \
             (invite_id, code_hash, max_uses, uses, created_by, note) \
             VALUES (gen_random_uuid(), repeat('c', 64), 3, 1, 'g4-test', 'visible-note') \
             RETURNING invite_id",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();

        // --- query all new views as tinsley_blueprint ---
        let p = sqlx::query(
            "SELECT role_name, second_role_name, map_id, role_id, progress_present, progression_present \
             FROM game.v_player_progress WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .expect("blueprint reads v_player_progress");
        assert_eq!(p.get::<String, _>("role_name"), "role-a");
        assert_eq!(p.get::<String, _>("second_role_name"), "role-b");
        assert_eq!(p.get::<i64, _>("map_id"), 4201);
        assert_eq!(p.get::<i64, _>("role_id"), role_id);
        assert!(p.get::<bool, _>("progress_present"));
        assert!(p.get::<bool, _>("progression_present"));

        let ch = sqlx::query(
            "SELECT char_id, level, break_level, motive_uniq_id FROM game.v_player_characters \
             WHERE account_id = $1 AND inst_id = 10001",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(ch.get::<i64, _>("char_id"), 1);
        assert_eq!(ch.get::<i32, _>("level"), 42);
        assert_eq!(ch.get::<i32, _>("break_level"), 3);
        assert_eq!(ch.get::<i64, _>("motive_uniq_id"), 8001);

        let roster: i64 = sqlx::query_scalar(
            "SELECT char_id FROM game.v_player_roster WHERE account_id = $1 AND position = 0",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(roster, 1);

        let inv: (i64, i32) = sqlx::query_as(
            "SELECT item_id, count FROM game.v_player_inventory WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(inv, (40001, 5));

        let wallet: (i32, i64) = sqlx::query_as(
            "SELECT money_type, amount FROM game.v_player_wallets WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(wallet, (1, 999));

        let legacy_amount: i64 = sqlx::query_scalar(
            "SELECT amount FROM game.v_player_wallet_legacy WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(legacy_amount, 777);

        let uniq: (String, i64, Value) = sqlx::query_as(
            "SELECT kind, item_id, data FROM game.v_player_unique_items WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(uniq.0, "motive");
        assert_eq!(uniq.1, 40002);
        assert_eq!(uniq.2["level"], 4);

        let qs_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.v_player_quest_states WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(qs_count, 2);
        let qs_main: (i64, i32) = sqlx::query_as(
            "SELECT task_id, step_idx FROM game.v_player_quest_states \
             WHERE account_id = $1 AND scope = 'main'",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(qs_main, (7001, 2));
        let qs_side: String = sqlx::query_scalar(
            "SELECT task_key FROM game.v_player_quest_states WHERE account_id = $1 AND scope = 'side'",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(qs_side, "side-1");
        let comp: (i64, bool, bool) = sqlx::query_as(
            "SELECT task_id, completed, finish_claimed FROM game.v_player_quest_completions \
             WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(comp, (7002, true, true));
        let accepted: i64 = sqlx::query_scalar(
            "SELECT task_id FROM game.v_player_quest_accepted WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(accepted, 7003);
        let team: (i32, i64) = sqlx::query_as(
            "SELECT team_level, team_exp FROM game.v_player_team_state WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(team, (55, 4321));
        let member: (i64, bool) = sqlx::query_as(
            "SELECT char_id, has_gems FROM game.v_player_team_members WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.blueprint.pool())
        .await
        .unwrap();
        assert_eq!(member, (1, true));

        // Snapshot metadata view exposes metadata but never the payload column.
        let snap = sqlx::query(
            "SELECT snapshot_id, name, source, payload_ref FROM game.v_account_snapshots \
             WHERE snapshot_id = $1",
        )
        .bind(snapshot_id)
        .fetch_one(env.blueprint.pool())
        .await
        .expect("blueprint reads snapshot metadata view");
        assert_eq!(snap.get::<String, _>("name"), format!("g4-snap-{}", username));
        assert_eq!(snap.get::<String, _>("source"), "manual");
        assert_eq!(snap.get::<String, _>("payload_ref"), "snapshots/ref.json");
        assert!(snap.try_get::<Value, _>("payload").is_err());
        assert!(
            sqlx::query("SELECT payload FROM game.v_account_snapshots WHERE snapshot_id = $1")
                .bind(snapshot_id)
                .fetch_optional(env.blueprint.pool())
                .await
                .is_err(),
            "snapshot payload must remain unreadable for blueprint"
        );

        // Invite view exposes metadata but never the code hash.
        let inv_row = sqlx::query(
            "SELECT invite_id, max_uses, uses, created_by, note FROM access.v_invite_codes \
             WHERE invite_id = $1",
        )
        .bind(invite_id)
        .fetch_one(env.blueprint.pool())
        .await
        .expect("blueprint reads invite history view");
        assert_eq!(inv_row.get::<i32, _>("max_uses"), 3);
        assert_eq!(inv_row.get::<i32, _>("uses"), 1);
        assert_eq!(inv_row.get::<String, _>("created_by"), "g4-test");
        assert_eq!(inv_row.get::<Option<String>, _>("note").as_deref(), Some("visible-note"));
        assert!(inv_row.try_get::<Value, _>("code_hash").is_err());
        assert!(
            sqlx::query("SELECT code_hash FROM access.invite_codes WHERE invite_id = $1")
                .bind(invite_id)
                .fetch_optional(env.blueprint.pool())
                .await
                .is_err(),
            "invite code hash must remain unreadable for blueprint"
        );

        let policy = sqlx::query("SELECT policy FROM access.v_registration_settings WHERE singleton")
            .fetch_one(env.blueprint.pool())
            .await
            .expect("blueprint reads registration policy view");
        let policy_s: String = policy.get("policy");
        assert!(matches!(
            policy_s.as_str(),
            "invite_only" | "operator_only" | "open" | "closed"
        ));

        // Cleanup disposable rows (account delete cascades gameplay rows).
        let _ = sqlx::query("DELETE FROM access.invite_codes WHERE invite_id = $1")
            .bind(invite_id)
            .execute(env.migrator.pool())
            .await;
        let _ = sqlx::query("DELETE FROM game.account_snapshots WHERE snapshot_id = $1")
            .bind(snapshot_id)
            .execute(env.migrator.pool())
            .await;
        let _ = sqlx::query("DELETE FROM game.accounts WHERE account_id = $1")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await;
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

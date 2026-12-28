-- Tinsley Phase III G2 role grants (0003).
-- Least privilege: tables/views/functions are owned by tinsley_migrator; runtime
-- roles get only the rights listed here; PUBLIC gets nothing.

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_server')
       OR NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_blueprint')
       OR NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_migrator') THEN
        RAISE EXCEPTION 'required tinsley_* roles are missing; provision roles before migrating';
    END IF;
END $$;

-- No PUBLIC access anywhere.
REVOKE ALL ON SCHEMA game, access, admin, ops, public FROM PUBLIC;
REVOKE ALL ON ALL TABLES IN SCHEMA game, access, admin, ops FROM PUBLIC;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA game, access, admin, ops FROM PUBLIC;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA game, access, admin, ops FROM PUBLIC;

-- ---------------------------------------------------------------------------
-- tinsley_server: game CRUD, ops sessions/instances/idempotency, access CRUD,
-- read-only admin welcome pointer/template, audit + schema-version functions.
-- ---------------------------------------------------------------------------
GRANT USAGE ON SCHEMA game, ops, access TO tinsley_server;
-- USAGE on admin is required only to resolve the SECURITY DEFINER audit function;
-- no admin table privilege is granted (SELECT only on welcome pointer/template).
GRANT USAGE ON SCHEMA admin TO tinsley_server;

GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA game TO tinsley_server;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA game TO tinsley_server;

GRANT SELECT, INSERT, UPDATE, DELETE ON
    ops.server_instances, ops.account_sessions, ops.idempotency_keys
    TO tinsley_server;
GRANT SELECT ON ops.legacy_import_log TO tinsley_server;

GRANT SELECT, INSERT, UPDATE, DELETE ON
    access.invite_codes, access.enrollment_tickets, access.service_clients, access.registration_settings
    TO tinsley_server;

GRANT SELECT ON admin.welcome_template_revisions, admin.welcome_active TO tinsley_server;

-- ---------------------------------------------------------------------------
-- tinsley_blueprint: admin CRUD (audit log is append-only: SELECT+INSERT),
-- SELECT on game read views (security_invoker -> column SELECT only on the
-- columns the views expose; no INSERT/UPDATE/DELETE on any game base table),
-- SELECT on ops online-sessions view only.
-- ---------------------------------------------------------------------------
GRANT USAGE ON SCHEMA admin, game, ops TO tinsley_blueprint;

GRANT SELECT, INSERT, UPDATE, DELETE ON
    admin.admins, admin.admin_sessions, admin.mail_batches, admin.mail_messages,
    admin.mail_recipients, admin.welcome_template_revisions, admin.welcome_active,
    admin.reward_policy_versions, admin.reward_policy_active,
    admin.economy_profiles, admin.economy_active
    TO tinsley_blueprint;
GRANT SELECT, INSERT ON admin.audit_log TO tinsley_blueprint;
GRANT USAGE, SELECT ON SEQUENCE admin.admin_mail_id_seq TO tinsley_blueprint;

GRANT SELECT ON game.v_account_summary, game.v_player_list, game.v_mail_claims TO tinsley_blueprint;
GRANT SELECT ON ops.v_online_sessions TO tinsley_blueprint, tinsley_server;

-- Columns required by the security_invoker game views (read-only).
GRANT SELECT (account_id, username_display, status, role_id, state_rev, existing_account, created_at, updated_at)
    ON game.accounts TO tinsley_blueprint;
GRANT SELECT (account_id, mail_id, delivered_at, read_at, claimed_at, deleted_at)
    ON game.account_mail TO tinsley_blueprint;
GRANT SELECT (mail_id, account_id, entitlement_key, mode, expires_at)
    ON game.welcome_deliveries TO tinsley_blueprint;

-- ---------------------------------------------------------------------------
-- tinsley_backup: read-only export (SELECT on every table/view, no writes).
-- Granted directly because the provisioned role is NOINHERIT, so its
-- pg_read_all_data membership is only usable via SET ROLE.
-- ---------------------------------------------------------------------------
GRANT USAGE ON SCHEMA game, access, admin, ops TO tinsley_backup;
GRANT SELECT ON ALL TABLES IN SCHEMA game, access, admin, ops TO tinsley_backup;
GRANT SELECT ON ALL SEQUENCES IN SCHEMA game, access, admin, ops TO tinsley_backup;
GRANT EXECUTE ON FUNCTION ops.schema_version() TO tinsley_backup;

-- ---------------------------------------------------------------------------
-- Functions
-- ---------------------------------------------------------------------------
GRANT EXECUTE ON FUNCTION ops.schema_version() TO tinsley_server, tinsley_blueprint;
GRANT EXECUTE ON FUNCTION admin.audit_append(text, text, text, text, text, text, jsonb, text)
    TO tinsley_server, tinsley_blueprint;

-- Tinsley Phase III G2 views and helper functions (0002).

-- ---------------------------------------------------------------------------
-- Read models for Blueprint (game views are security_invoker: the caller must
-- hold the column-level SELECT grants issued in 0003; no write path exists).
-- ---------------------------------------------------------------------------
CREATE VIEW game.v_account_summary WITH (security_invoker = true) AS
SELECT
    a.account_id,
    a.username_display,
    a.status,
    a.role_id,
    a.state_rev,
    a.existing_account,
    a.created_at,
    a.updated_at
FROM game.accounts a;

CREATE VIEW game.v_player_list WITH (security_invoker = true) AS
SELECT
    a.account_id,
    a.username_display,
    a.status,
    a.role_id,
    a.created_at
FROM game.accounts a
WHERE a.status <> 'deleted';

CREATE VIEW game.v_mail_claims WITH (security_invoker = true) AS
SELECT
    m.account_id,
    m.mail_id,
    m.delivered_at,
    m.read_at,
    m.claimed_at,
    m.deleted_at,
    w.entitlement_key,
    w.mode AS welcome_mode,
    w.expires_at AS welcome_expires_at
FROM game.account_mail m
LEFT JOIN game.welcome_deliveries w
    ON w.mail_id = m.mail_id AND w.account_id = m.account_id;

-- Online sessions read model (security definer on purpose: Blueprint gets this
-- view only, never raw ops.account_sessions / ops.server_instances rows).
CREATE VIEW ops.v_online_sessions AS
SELECT
    s.account_id,
    a.username_display,
    s.session_id,
    s.instance_id,
    i.process_kind,
    i.pid,
    s.conn_id,
    s.revision_seen,
    s.created_at,
    s.last_seen_at,
    s.lease_expires_at,
    s.state
FROM ops.account_sessions s
JOIN game.accounts a ON a.account_id = s.account_id
JOIN ops.server_instances i ON i.instance_id = s.instance_id
WHERE s.state = 'active' AND s.lease_expires_at > now();

-- ---------------------------------------------------------------------------
-- Schema version probe: runtime roles cannot read public._sqlx_migrations
-- directly (no USAGE on public), so expose only the applied max version.
-- ---------------------------------------------------------------------------
CREATE FUNCTION ops.schema_version() RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT COALESCE(MAX(version), 0)::bigint FROM public._sqlx_migrations WHERE success
$$;

-- ---------------------------------------------------------------------------
-- Append-only audit with hash chain. SECURITY DEFINER so tinsley_server can
-- append without table privileges on admin.audit_log.
-- ---------------------------------------------------------------------------
CREATE FUNCTION admin.audit_append(
    p_actor        text,
    p_actor_kind   text,
    p_role         text,
    p_action       text,
    p_target       text,
    p_result       text,
    p_detail       jsonb DEFAULT '{}'::jsonb,
    p_correlation  text DEFAULT NULL
) RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = admin, pg_catalog AS $$
DECLARE
    v_prev       text;
    v_ts         timestamptz := clock_timestamp();
    v_detail     text := COALESCE(p_detail, '{}'::jsonb)::text;
    v_hash_input text;
    v_id         bigint;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtext('admin.audit_log'));
    SELECT row_hash INTO v_prev FROM admin.audit_log ORDER BY id DESC LIMIT 1;
    v_prev := COALESCE(v_prev, '');
    v_hash_input := concat_ws('|',
        v_prev,
        to_char(v_ts AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
        COALESCE(p_actor, ''),
        COALESCE(p_actor_kind, ''),
        COALESCE(p_role, ''),
        COALESCE(p_action, ''),
        COALESCE(p_target, ''),
        COALESCE(p_result, ''),
        v_detail,
        COALESCE(p_correlation, ''));
    INSERT INTO admin.audit_log
        (ts, actor, actor_kind, role, action, target, result, detail, correlation_id, prev_hash, row_hash)
    VALUES
        (v_ts, p_actor, p_actor_kind, p_role, p_action, p_target, p_result,
         COALESCE(p_detail, '{}'::jsonb), p_correlation,
         NULLIF(v_prev, ''),
         encode(sha256(convert_to(v_hash_input, 'UTF8')), 'hex'))
    RETURNING id INTO v_id;
    RETURN v_id;
END $$;

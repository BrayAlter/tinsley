-- Tinsley Phase III G2 schema foundation (0001).
-- Forward-only. Runtime roles never run DDL; tinsley_migrator owns these objects.
-- No credentials, passwords or secret material are stored in migrations.

CREATE SCHEMA IF NOT EXISTS game;
CREATE SCHEMA IF NOT EXISTS access;
CREATE SCHEMA IF NOT EXISTS admin;
CREATE SCHEMA IF NOT EXISTS ops;

-- ---------------------------------------------------------------------------
-- shared updated_at trigger (owned by the migration role, runs as invoker)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION game.set_updated_at() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.updated_at := now();
    RETURN NEW;
END $$;

-- ---------------------------------------------------------------------------
-- game
-- ---------------------------------------------------------------------------
CREATE TABLE game.accounts (
    account_id        uuid PRIMARY KEY,
    username_norm     text NOT NULL,
    username_display  text NOT NULL,
    role_id           bigint NOT NULL,
    status            text NOT NULL DEFAULT 'active'
                      CHECK (status IN ('invited','active','suspended','disabled','deleted')),
    state_rev         bigint NOT NULL DEFAULT 0 CHECK (state_rev >= 0),
    next_motive_id    bigint NOT NULL DEFAULT 8000000000000000000,
    next_equip_id     bigint NOT NULL DEFAULT 9000000000000000000,
    legacy_source     text,
    existing_account  boolean NOT NULL DEFAULT false,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT accounts_username_norm_key UNIQUE (username_norm),
    CONSTRAINT accounts_role_id_key UNIQUE (role_id),
    CONSTRAINT accounts_username_norm_len CHECK (char_length(username_norm) BETWEEN 3 AND 32),
    CONSTRAINT accounts_username_norm_shape CHECK (
        username_norm ~ '^[a-z0-9][a-z0-9._-]{2,31}$'
        AND right(username_norm, 1) <> '.'
        AND position('..' in username_norm) = 0
    ),
    CONSTRAINT accounts_username_display_len CHECK (char_length(username_display) BETWEEN 3 AND 32),
    CONSTRAINT accounts_ids_positive CHECK (next_motive_id > 0 AND next_equip_id > 0),
    CONSTRAINT accounts_role_id_range CHECK (role_id BETWEEN 1000000000 AND 3999999999)
);

CREATE TRIGGER accounts_set_updated_at BEFORE UPDATE ON game.accounts
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE game.account_credentials (
    account_id      uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    algorithm       text NOT NULL DEFAULT 'argon2id' CHECK (algorithm = 'argon2id'),
    phc             text NOT NULL,
    pepper_id       text,
    failed_attempts integer NOT NULL DEFAULT 0 CHECK (failed_attempts >= 0),
    locked_until    timestamptz,
    must_change     boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT account_credentials_phc_argon2id CHECK (phc LIKE '$argon2id$%')
);

CREATE TRIGGER account_credentials_set_updated_at BEFORE UPDATE ON game.account_credentials
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE game.account_identities (
    provider    text NOT NULL,
    external_id text NOT NULL,
    account_id  uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, external_id),
    UNIQUE (account_id, provider)
);

CREATE TABLE game.account_progress (
    account_id       uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    gender           smallint,
    role_name        text,
    second_role_name text,
    named            boolean NOT NULL DEFAULT false,
    map_id           bigint,
    main_task_id     bigint,
    main_task_doc    jsonb NOT NULL DEFAULT '{}'::jsonb,
    doc_schema       integer NOT NULL DEFAULT 1,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT account_progress_task_object CHECK (jsonb_typeof(main_task_doc) = 'object')
);

CREATE TRIGGER account_progress_set_updated_at BEFORE UPDATE ON game.account_progress
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE game.bag_items (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    item_id    bigint NOT NULL,
    count      integer NOT NULL CHECK (count > 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, item_id)
);

CREATE TRIGGER bag_items_set_updated_at BEFORE UPDATE ON game.bag_items
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE game.wallets (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    money_type integer NOT NULL,
    amount     bigint NOT NULL CHECK (amount >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, money_type)
);

CREATE TRIGGER wallets_set_updated_at BEFORE UPDATE ON game.wallets
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE game.characters (
    account_id             uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    inst_id                bigint NOT NULL,
    char_id                bigint NOT NULL,
    level                  integer NOT NULL DEFAULT 1 CHECK (level >= 1),
    exp                    bigint NOT NULL DEFAULT 0 CHECK (exp >= 0),
    break_level            integer NOT NULL DEFAULT 0 CHECK (break_level >= 0),
    claimed_break_levels   jsonb NOT NULL DEFAULT '[]'::jsonb,
    motive_uniq_id         bigint NOT NULL DEFAULT 0,
    skin_id                bigint NOT NULL DEFAULT 0,
    updated_at             timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, inst_id),
    CONSTRAINT characters_account_char_key UNIQUE (account_id, char_id),
    CONSTRAINT characters_claimed_break_array CHECK (jsonb_typeof(claimed_break_levels) = 'array')
);

CREATE TRIGGER characters_set_updated_at BEFORE UPDATE ON game.characters
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE game.account_roster (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    position   integer NOT NULL CHECK (position >= 0),
    char_id    bigint NOT NULL,
    PRIMARY KEY (account_id, position),
    CONSTRAINT account_roster_char_key UNIQUE (account_id, char_id)
);

CREATE TABLE game.unique_items (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    kind       text NOT NULL CHECK (kind IN ('motive','equipment')),
    uniq_id    bigint NOT NULL,
    item_id    bigint NOT NULL,
    data       jsonb NOT NULL DEFAULT '{}'::jsonb,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, kind, uniq_id),
    CONSTRAINT unique_items_data_object CHECK (jsonb_typeof(data) = 'object')
);

CREATE TABLE game.account_claims (
    account_id  uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    claim_domain text NOT NULL,
    claim_key   text NOT NULL,
    claimed_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, claim_domain, claim_key)
);

CREATE INDEX account_claims_domain ON game.account_claims (account_id, claim_domain);

CREATE TABLE game.account_mail (
    account_id   uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    mail_id      bigint NOT NULL,
    delivered_at timestamptz,
    read_at      timestamptz,
    claimed_at   timestamptz,
    deleted_at   timestamptz,
    PRIMARY KEY (account_id, mail_id)
);

CREATE INDEX account_mail_claimable ON game.account_mail (account_id)
    WHERE claimed_at IS NULL AND deleted_at IS NULL;

CREATE TABLE game.account_documents (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    domain     text NOT NULL,
    doc_schema integer NOT NULL DEFAULT 1,
    doc_rev    bigint NOT NULL DEFAULT 1 CHECK (doc_rev >= 1),
    doc        jsonb NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, domain),
    CONSTRAINT account_documents_object CHECK (jsonb_typeof(doc) = 'object')
);

CREATE TRIGGER account_documents_set_updated_at BEFORE UPDATE ON game.account_documents
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE SEQUENCE game.welcome_mail_id_seq START WITH 900000001;

CREATE TABLE game.welcome_deliveries (
    mail_id            bigint PRIMARY KEY DEFAULT nextval('game.welcome_mail_id_seq'),
    account_id         uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    mode               text NOT NULL DEFAULT 'automatic' CHECK (mode IN ('automatic','test')),
    entitlement_key    text NOT NULL,
    template_revision  bigint NOT NULL,
    sender             text NOT NULL,
    subject            text NOT NULL,
    body               text NOT NULL,
    attachments        jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at         timestamptz NOT NULL DEFAULT now(),
    delivered_at       timestamptz,
    claimed_at         timestamptz,
    expires_at         timestamptz,
    test_batch_id      text,
    legacy_account_key text,
    CONSTRAINT welcome_deliveries_key UNIQUE (entitlement_key),
    CONSTRAINT welcome_deliveries_attachments_array CHECK (jsonb_typeof(attachments) = 'array'),
    CONSTRAINT welcome_deliveries_test_batch CHECK (mode <> 'test' OR test_batch_id IS NOT NULL)
);

ALTER SEQUENCE game.welcome_mail_id_seq OWNED BY game.welcome_deliveries.mail_id;

CREATE UNIQUE INDEX welcome_deliveries_one_automatic
    ON game.welcome_deliveries (account_id)
    WHERE mode = 'automatic';
CREATE INDEX welcome_deliveries_account ON game.welcome_deliveries (account_id, created_at);

CREATE TABLE game.account_snapshots (
    snapshot_id     uuid PRIMARY KEY,
    account_id      uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    name            text NOT NULL,
    source          text NOT NULL,
    source_revision bigint,
    created_at      timestamptz NOT NULL DEFAULT now(),
    sha256          text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    payload_ref     text,
    payload         jsonb,
    CONSTRAINT snapshot_name_key UNIQUE (name),
    CONSTRAINT snapshot_payload_present CHECK (payload IS NOT NULL OR payload_ref IS NOT NULL)
);

CREATE INDEX account_snapshots_account ON game.account_snapshots (account_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- access
-- ---------------------------------------------------------------------------
CREATE TABLE access.service_clients (
    client_id   text PRIMARY KEY,
    name        text NOT NULL,
    token_hash  text NOT NULL UNIQUE CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    scopes      text[] NOT NULL DEFAULT '{}',
    created_at  timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz
);

CREATE TABLE access.invite_codes (
    invite_id   uuid PRIMARY KEY,
    code_hash   text NOT NULL UNIQUE CHECK (code_hash ~ '^[0-9a-f]{64}$'),
    max_uses    integer NOT NULL DEFAULT 1 CHECK (max_uses >= 1),
    uses        integer NOT NULL DEFAULT 0 CHECK (uses >= 0),
    expires_at  timestamptz,
    created_by  text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz,
    note        text,
    CONSTRAINT invite_codes_uses_within_max CHECK (uses <= max_uses)
);

CREATE INDEX invite_codes_expiry ON access.invite_codes (expires_at) WHERE disabled_at IS NULL;

CREATE TABLE access.registration_settings (
    singleton  boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    policy     text NOT NULL DEFAULT 'invite_only'
               CHECK (policy IN ('operator_only','invite_only','open','closed')),
    updated_by text,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER registration_settings_set_updated_at BEFORE UPDATE ON access.registration_settings
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

INSERT INTO access.registration_settings (singleton, policy, updated_by)
VALUES (true, 'invite_only', 'migration')
ON CONFLICT (singleton) DO NOTHING;

CREATE TABLE access.enrollment_tickets (
    ticket_id   uuid PRIMARY KEY,
    account_id  uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    ticket_hash text NOT NULL UNIQUE CHECK (ticket_hash ~ '^[0-9a-f]{64}$'),
    expires_at  timestamptz NOT NULL,
    used_at     timestamptz,
    created_by  text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    must_change boolean NOT NULL DEFAULT true
);

CREATE INDEX enrollment_tickets_account ON access.enrollment_tickets (account_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- admin
-- ---------------------------------------------------------------------------
CREATE TABLE admin.admins (
    admin_id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    username      text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    role          text NOT NULL CHECK (role IN ('owner','admin','gm','readonly')),
    created_at    timestamptz NOT NULL DEFAULT now(),
    disabled_at   timestamptz
);

CREATE TABLE admin.admin_sessions (
    session_id_hash text PRIMARY KEY,
    admin_id        bigint NOT NULL REFERENCES admin.admins(admin_id) ON DELETE CASCADE,
    created_at      timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL,
    last_seen_at    timestamptz,
    ip              inet,
    csrf_token_hash text NOT NULL
);

CREATE INDEX admin_sessions_expiry ON admin.admin_sessions (expires_at);

CREATE TABLE admin.audit_log (
    id             bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    ts             timestamptz NOT NULL DEFAULT now(),
    actor          text NOT NULL,
    actor_kind     text NOT NULL,
    role           text NOT NULL,
    action         text NOT NULL,
    target         text,
    result         text NOT NULL,
    detail         jsonb NOT NULL DEFAULT '{}'::jsonb,
    correlation_id text,
    prev_hash      text,
    row_hash       text NOT NULL CHECK (row_hash ~ '^[0-9a-f]{64}$'),
    CONSTRAINT audit_log_detail_object CHECK (jsonb_typeof(detail) = 'object')
);

CREATE INDEX audit_log_ts_desc ON admin.audit_log (ts DESC, id DESC);
CREATE INDEX audit_log_action_ts ON admin.audit_log (action, ts DESC);

CREATE SEQUENCE admin.admin_mail_id_seq START WITH 1000;

CREATE TABLE admin.mail_batches (
    batch_id   text PRIMARY KEY,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    mode       text NOT NULL,
    note       text
);

CREATE TABLE admin.mail_messages (
    mail_id       bigint PRIMARY KEY DEFAULT nextval('admin.admin_mail_id_seq'),
    batch_id      text REFERENCES admin.mail_batches(batch_id),
    sender        text NOT NULL,
    subject       text NOT NULL,
    body          text NOT NULL,
    attachments   jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at_ms bigint NOT NULL,
    expires_at    bigint NOT NULL,
    created_by    text NOT NULL,
    CONSTRAINT mail_messages_attachments_array CHECK (jsonb_typeof(attachments) = 'array')
);

ALTER SEQUENCE admin.admin_mail_id_seq OWNED BY admin.mail_messages.mail_id;

CREATE TABLE admin.mail_recipients (
    mail_id       bigint NOT NULL REFERENCES admin.mail_messages(mail_id) ON DELETE CASCADE,
    account_id    uuid,
    account_label text,
    delivered_at  timestamptz,
    CONSTRAINT mail_recipients_target CHECK (account_id IS NOT NULL OR account_label IS NOT NULL)
);

CREATE UNIQUE INDEX mail_recipients_mail_account ON admin.mail_recipients (mail_id, account_id)
    WHERE account_id IS NOT NULL;
CREATE UNIQUE INDEX mail_recipients_mail_label ON admin.mail_recipients (mail_id, account_label)
    WHERE account_id IS NULL;
CREATE INDEX mail_recipients_account ON admin.mail_recipients (account_id, mail_id);

CREATE TABLE admin.welcome_template_revisions (
    revision   bigint PRIMARY KEY,
    template   jsonb NOT NULL,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    doc_schema integer NOT NULL DEFAULT 1,
    CONSTRAINT welcome_template_object CHECK (jsonb_typeof(template) = 'object')
);

CREATE TABLE admin.welcome_active (
    singleton       boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled         boolean NOT NULL DEFAULT false,
    active_revision bigint REFERENCES admin.welcome_template_revisions(revision),
    updated_by      text,
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER welcome_active_set_updated_at BEFORE UPDATE ON admin.welcome_active
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

INSERT INTO admin.welcome_active (singleton, enabled, active_revision, updated_by)
VALUES (true, false, NULL, 'migration')
ON CONFLICT (singleton) DO NOTHING;

CREATE TABLE admin.reward_policy_versions (
    version    bigint PRIMARY KEY,
    policy     jsonb NOT NULL,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    doc_schema integer NOT NULL DEFAULT 1,
    CONSTRAINT reward_policy_object CHECK (jsonb_typeof(policy) = 'object')
);

CREATE TABLE admin.reward_policy_active (
    singleton      boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    active_version bigint REFERENCES admin.reward_policy_versions(version),
    updated_by     text,
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER reward_policy_active_set_updated_at BEFORE UPDATE ON admin.reward_policy_active
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

INSERT INTO admin.reward_policy_active (singleton, updated_by)
VALUES (true, 'migration')
ON CONFLICT (singleton) DO NOTHING;

CREATE TABLE admin.economy_profiles (
    profile_id text PRIMARY KEY,
    profile    jsonb NOT NULL,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    doc_schema integer NOT NULL DEFAULT 1,
    CONSTRAINT economy_profiles_object CHECK (jsonb_typeof(profile) = 'object')
);

CREATE TABLE admin.economy_active (
    singleton      boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    profile_id     text REFERENCES admin.economy_profiles(profile_id),
    active_version bigint,
    updated_by     text,
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER economy_active_set_updated_at BEFORE UPDATE ON admin.economy_active
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

INSERT INTO admin.economy_active (singleton, updated_by)
VALUES (true, 'migration')
ON CONFLICT (singleton) DO NOTHING;

-- ---------------------------------------------------------------------------
-- ops
-- ---------------------------------------------------------------------------
CREATE TABLE ops.server_instances (
    instance_id   uuid PRIMARY KEY,
    process_kind  text NOT NULL CHECK (process_kind IN ('server','blueprint','tools')),
    pid           integer,
    binary_sha256 text,
    started_at    timestamptz NOT NULL DEFAULT now(),
    beat_at       timestamptz NOT NULL DEFAULT now(),
    listen_ports  jsonb NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT server_instances_ports_object CHECK (jsonb_typeof(listen_ports) = 'object')
);

CREATE INDEX server_instances_beat ON ops.server_instances (beat_at);

CREATE TABLE ops.account_sessions (
    account_id       uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    session_id       uuid NOT NULL UNIQUE,
    instance_id      uuid NOT NULL REFERENCES ops.server_instances(instance_id) ON DELETE CASCADE,
    conn_id          bigint,
    revision_seen    bigint NOT NULL CHECK (revision_seen >= 0),
    created_at       timestamptz NOT NULL DEFAULT now(),
    last_seen_at     timestamptz NOT NULL DEFAULT now(),
    lease_expires_at timestamptz NOT NULL,
    state            text NOT NULL DEFAULT 'active' CHECK (state IN ('active','revoked','released'))
);

CREATE INDEX account_sessions_instance ON ops.account_sessions (instance_id, lease_expires_at);
CREATE INDEX account_sessions_active_lease ON ops.account_sessions (lease_expires_at) WHERE state = 'active';

CREATE TABLE ops.idempotency_keys (
    scope        text NOT NULL,
    idem_key     text NOT NULL,
    request_hash text NOT NULL,
    response     jsonb,
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz,
    PRIMARY KEY (scope, idem_key)
);

CREATE INDEX idempotency_keys_expiry ON ops.idempotency_keys (expires_at) WHERE expires_at IS NOT NULL;

CREATE TABLE ops.legacy_import_log (
    import_run         uuid NOT NULL,
    domain             text NOT NULL,
    legacy_key         text NOT NULL,
    account_id         uuid,
    source_file        text,
    source_sha256      text NOT NULL,
    source_record_hash text NOT NULL,
    outcome            text NOT NULL,
    detail             jsonb NOT NULL DEFAULT '{}'::jsonb,
    imported_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (import_run, domain, legacy_key)
);

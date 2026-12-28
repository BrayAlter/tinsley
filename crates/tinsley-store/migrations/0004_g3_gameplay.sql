-- Tinsley Phase III G3 gameplay persistence schema (0004).
-- Forward-only. Owned by tinsley_migrator; runtime roles get DML only.
-- Relational core for migrated gameplay state plus explicit named documents
-- for complex nested legacy domains. No credentials or secret material.

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_server')
       OR NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_blueprint')
       OR NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_migrator')
       OR NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tinsley_backup') THEN
        RAISE EXCEPTION 'required tinsley_* roles are missing; provision roles before migrating';
    END IF;
END $$;

-- ---------------------------------------------------------------------------
-- extend existing G2 gameplay tables
-- ---------------------------------------------------------------------------
ALTER TABLE game.bag_items ADD COLUMN IF NOT EXISTS position integer NOT NULL DEFAULT 0;
ALTER TABLE game.account_roster ADD COLUMN IF NOT EXISTS updated_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE game.account_claims ADD COLUMN IF NOT EXISTS position integer NOT NULL DEFAULT 0;

ALTER TABLE game.account_progress ADD COLUMN IF NOT EXISTS role_id bigint;
ALTER TABLE game.account_progress ADD COLUMN IF NOT EXISTS progress_present boolean NOT NULL DEFAULT false;
ALTER TABLE game.account_progress ADD COLUMN IF NOT EXISTS progression_present boolean NOT NULL DEFAULT false;

ALTER TABLE game.account_progress DROP CONSTRAINT IF EXISTS account_progress_role_id_nonneg;
ALTER TABLE game.account_progress ADD CONSTRAINT account_progress_role_id_nonneg
    CHECK (role_id IS NULL OR role_id >= 0);

ALTER TABLE game.bag_items DROP CONSTRAINT IF EXISTS bag_items_item_id_positive;
ALTER TABLE game.bag_items ADD CONSTRAINT bag_items_item_id_positive CHECK (item_id > 0);
ALTER TABLE game.bag_items DROP CONSTRAINT IF EXISTS bag_items_position_nonneg;
ALTER TABLE game.bag_items ADD CONSTRAINT bag_items_position_nonneg CHECK (position >= 0);

ALTER TABLE game.wallets DROP CONSTRAINT IF EXISTS wallets_money_type_nonneg;
ALTER TABLE game.wallets ADD CONSTRAINT wallets_money_type_nonneg CHECK (money_type >= 0);

ALTER TABLE game.characters DROP CONSTRAINT IF EXISTS characters_char_id_positive;
ALTER TABLE game.characters ADD CONSTRAINT characters_char_id_positive CHECK (char_id > 0);

ALTER TABLE game.account_roster DROP CONSTRAINT IF EXISTS account_roster_char_id_positive;
ALTER TABLE game.account_roster ADD CONSTRAINT account_roster_char_id_positive CHECK (char_id > 0);

ALTER TABLE game.unique_items DROP CONSTRAINT IF EXISTS unique_items_item_id_positive;
ALTER TABLE game.unique_items ADD CONSTRAINT unique_items_item_id_positive CHECK (item_id > 0);
ALTER TABLE game.unique_items DROP CONSTRAINT IF EXISTS unique_items_uniq_id_positive;
ALTER TABLE game.unique_items ADD CONSTRAINT unique_items_uniq_id_positive CHECK (uniq_id > 0);

ALTER TABLE game.account_claims DROP CONSTRAINT IF EXISTS account_claims_key_nonempty;
ALTER TABLE game.account_claims ADD CONSTRAINT account_claims_key_nonempty
    CHECK (char_length(claim_domain) > 0 AND char_length(claim_key) > 0);
ALTER TABLE game.account_claims DROP CONSTRAINT IF EXISTS account_claims_position_nonneg;
ALTER TABLE game.account_claims ADD CONSTRAINT account_claims_position_nonneg CHECK (position >= 0);

DROP TRIGGER IF EXISTS account_roster_set_updated_at ON game.account_roster;
CREATE TRIGGER account_roster_set_updated_at BEFORE UPDATE ON game.account_roster
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();
DROP TRIGGER IF EXISTS unique_items_set_updated_at ON game.unique_items;
CREATE TRIGGER unique_items_set_updated_at BEFORE UPDATE ON game.unique_items
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

-- ---------------------------------------------------------------------------
-- legacy scalar wallet (money type 1 mirror from wallet_<account>.json)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS game.wallet_legacy (
    account_id uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    amount     bigint NOT NULL DEFAULT 0 CHECK (amount >= 0),
    updated_at timestamptz NOT NULL DEFAULT now()
);

DROP TRIGGER IF EXISTS wallet_legacy_set_updated_at ON game.wallet_legacy;
CREATE TRIGGER wallet_legacy_set_updated_at BEFORE UPDATE ON game.wallet_legacy
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

-- ---------------------------------------------------------------------------
-- legacy character level map (chars_<account>.json)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS game.character_levels (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    inst_id    bigint NOT NULL CHECK (inst_id > 0),
    level      integer NOT NULL CHECK (level >= 1),
    exp        bigint NOT NULL DEFAULT 0 CHECK (exp >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, inst_id)
);

DROP TRIGGER IF EXISTS character_levels_set_updated_at ON game.character_levels;
CREATE TRIGGER character_levels_set_updated_at BEFORE UPDATE ON game.character_levels
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

-- ---------------------------------------------------------------------------
-- team state and members (progress_<account>_team.json)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS game.team_state (
    account_id        uuid PRIMARY KEY REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    slot              integer NOT NULL DEFAULT 1 CHECK (slot >= 0),
    team_level        integer NOT NULL DEFAULT 1 CHECK (team_level >= 1),
    team_exp          bigint NOT NULL DEFAULT 0 CHECK (team_exp >= 0),
    pending_team_exp  bigint NOT NULL DEFAULT 0 CHECK (pending_team_exp >= 0),
    claimed_levels    jsonb NOT NULL DEFAULT '[]'::jsonb,
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT team_state_claimed_levels_array CHECK (jsonb_typeof(claimed_levels) = 'array')
);

DROP TRIGGER IF EXISTS team_state_set_updated_at ON game.team_state;
CREATE TRIGGER team_state_set_updated_at BEFORE UPDATE ON game.team_state
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE IF NOT EXISTS game.team_members (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    position   integer NOT NULL CHECK (position >= 0),
    inst_id    bigint NOT NULL CHECK (inst_id > 0),
    char_id    bigint NOT NULL CHECK (char_id > 0),
    gems       jsonb NOT NULL DEFAULT '[]'::jsonb,
    has_gems   boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, position),
    CONSTRAINT team_members_inst_key UNIQUE (account_id, inst_id),
    CONSTRAINT team_members_gems_array CHECK (jsonb_typeof(gems) = 'array')
);

DROP TRIGGER IF EXISTS team_members_set_updated_at ON game.team_members;
CREATE TRIGGER team_members_set_updated_at BEFORE UPDATE ON game.team_members
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

-- ---------------------------------------------------------------------------
-- quest states, accepted tasks, completion/finish-claim tracking
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS game.quest_states (
    account_id uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    scope      text NOT NULL CHECK (scope IN ('main','side')),
    task_key   text NOT NULL CHECK (char_length(task_key) > 0),
    slot       integer NOT NULL DEFAULT 0 CHECK (slot >= 0),
    task_id    bigint NOT NULL CHECK (task_id > 0),
    task_type  integer NOT NULL DEFAULT 0 CHECK (task_type >= 0),
    step_idx   integer NOT NULL DEFAULT 0 CHECK (step_idx >= 0),
    progress   jsonb NOT NULL DEFAULT '[]'::jsonb,
    finished   jsonb NOT NULL DEFAULT '[]'::jsonb,
    subquest   boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, scope, task_key),
    CONSTRAINT quest_states_progress_array CHECK (jsonb_typeof(progress) = 'array'),
    CONSTRAINT quest_states_finished_array CHECK (jsonb_typeof(finished) = 'array')
);

CREATE UNIQUE INDEX IF NOT EXISTS quest_states_one_main
    ON game.quest_states (account_id) WHERE scope = 'main';
CREATE INDEX IF NOT EXISTS quest_states_task
    ON game.quest_states (account_id, task_id);

DROP TRIGGER IF EXISTS quest_states_set_updated_at ON game.quest_states;
CREATE TRIGGER quest_states_set_updated_at BEFORE UPDATE ON game.quest_states
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

CREATE TABLE IF NOT EXISTS game.quest_accepted (
    account_id  uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    task_id     bigint NOT NULL CHECK (task_id > 0),
    position    integer NOT NULL CHECK (position >= 0),
    accepted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, task_id),
    CONSTRAINT quest_accepted_position_key UNIQUE (account_id, position)
);

CREATE TABLE IF NOT EXISTS game.quest_completions (
    account_id        uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    task_id           bigint NOT NULL CHECK (task_id > 0),
    completed         boolean NOT NULL DEFAULT false,
    completed_pos     integer CHECK (completed_pos IS NULL OR completed_pos >= 0),
    finish_claimed    boolean NOT NULL DEFAULT false,
    finish_claimed_pos integer CHECK (finish_claimed_pos IS NULL OR finish_claimed_pos >= 0),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, task_id),
    CONSTRAINT quest_completions_finished_tracks_flag CHECK (
        finish_claimed = (finish_claimed_pos IS NOT NULL)
    )
);

DROP TRIGGER IF EXISTS quest_completions_set_updated_at ON game.quest_completions;
CREATE TRIGGER quest_completions_set_updated_at BEFORE UPDATE ON game.quest_completions
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

-- ---------------------------------------------------------------------------
-- achievements
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS game.achievement_state (
    account_id          uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    achievement_id      bigint NOT NULL CHECK (achievement_id >= 0),
    progress            bigint NOT NULL DEFAULT 0 CHECK (progress >= 0),
    progress_pos        integer CHECK (progress_pos IS NULL OR progress_pos >= 0),
    completed           boolean NOT NULL DEFAULT false,
    completed_pos       integer CHECK (completed_pos IS NULL OR completed_pos >= 0),
    claimed             boolean NOT NULL DEFAULT false,
    claimed_pos         integer CHECK (claimed_pos IS NULL OR claimed_pos >= 0),
    claimed_group       boolean NOT NULL DEFAULT false,
    claimed_group_pos   integer CHECK (claimed_group_pos IS NULL OR claimed_group_pos >= 0),
    finish_time_ms      bigint CHECK (finish_time_ms IS NULL OR finish_time_ms >= 0),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, achievement_id)
);

DROP TRIGGER IF EXISTS achievement_state_set_updated_at ON game.achievement_state;
CREATE TRIGGER achievement_state_set_updated_at BEFORE UPDATE ON game.achievement_state
    FOR EACH ROW EXECUTE FUNCTION game.set_updated_at();

-- ---------------------------------------------------------------------------
-- operation identity / replay support
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS game.account_operations (
    operation_id    uuid PRIMARY KEY,
    account_id      uuid NOT NULL REFERENCES game.accounts(account_id) ON DELETE CASCADE,
    session_id      uuid,
    operation_kind  text NOT NULL CHECK (char_length(operation_kind) > 0),
    operation_key   text CHECK (operation_key IS NULL OR char_length(operation_key) > 0),
    request_hash    text NOT NULL CHECK (char_length(request_hash) > 0),
    result_revision bigint NOT NULL CHECK (result_revision >= 0),
    details         jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT account_operations_details_object CHECK (jsonb_typeof(details) = 'object')
);

CREATE UNIQUE INDEX IF NOT EXISTS account_operations_idem
    ON game.account_operations (account_id, operation_kind, operation_key)
    WHERE operation_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS account_operations_account
    ON game.account_operations (account_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- welcome projection support: due automatic deliveries
-- ---------------------------------------------------------------------------
CREATE INDEX IF NOT EXISTS welcome_deliveries_due
    ON game.welcome_deliveries (account_id, mail_id)
    WHERE mode = 'automatic' AND delivered_at IS NULL;

-- ---------------------------------------------------------------------------
-- grants (least privilege; PUBLIC gets nothing; runtime roles get no DDL)
-- ---------------------------------------------------------------------------
REVOKE ALL ON SCHEMA game, access, admin, ops, public FROM PUBLIC;
REVOKE ALL ON ALL TABLES IN SCHEMA game, access, admin, ops FROM PUBLIC;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA game, access, admin, ops FROM PUBLIC;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA game, access, admin, ops FROM PUBLIC;

GRANT SELECT, INSERT, UPDATE, DELETE ON
    game.wallet_legacy,
    game.character_levels,
    game.team_state,
    game.team_members,
    game.quest_states,
    game.quest_accepted,
    game.quest_completions,
    game.achievement_state,
    game.account_operations
    TO tinsley_server;

-- Server-owned operator import records its summary row; otherwise read-only.
GRANT INSERT ON ops.legacy_import_log TO tinsley_server;

-- Database-mode mailbox needs admin mail read access (no admin writes).
GRANT SELECT ON admin.mail_messages, admin.mail_recipients TO tinsley_server;

-- Backup remains read-only over the expanded game schema.
GRANT SELECT ON ALL TABLES IN SCHEMA game TO tinsley_backup;
GRANT SELECT ON ALL SEQUENCES IN SCHEMA game TO tinsley_backup;

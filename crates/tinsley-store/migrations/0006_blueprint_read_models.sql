-- Tinsley Phase III G4 Blueprint database-mode read models (0006).
-- Forward-only, owned by tinsley_migrator. Least privilege:
--   * Blueprint gets SELECT on explicit read views only (plus the narrow column
--     grants the security_invoker views need; no INSERT/UPDATE/DELETE on any
--     game/access table).
--   * Snapshot payloads, invite code hashes and all credential material are
--     never exposed.
--   * Existing G2/G3/G4 objects and grants are preserved.

-- ---------------------------------------------------------------------------
-- game read views (security_invoker: the caller needs the column SELECT grants
-- issued below; no write path exists)
-- ---------------------------------------------------------------------------
CREATE VIEW game.v_player_progress WITH (security_invoker = true) AS
SELECT
    p.account_id,
    p.gender,
    p.role_name,
    p.second_role_name,
    p.named,
    p.map_id,
    p.main_task_id,
    p.main_task_doc,
    p.role_id,
    p.progress_present,
    p.progression_present,
    p.updated_at
FROM game.account_progress p;

CREATE VIEW game.v_player_characters WITH (security_invoker = true) AS
SELECT
    c.account_id,
    c.inst_id,
    c.char_id,
    c.level,
    c.exp,
    c.break_level,
    c.claimed_break_levels,
    c.motive_uniq_id,
    c.skin_id,
    c.updated_at
FROM game.characters c;

CREATE VIEW game.v_player_roster WITH (security_invoker = true) AS
SELECT
    r.account_id,
    r.position,
    r.char_id,
    r.updated_at
FROM game.account_roster r;

CREATE VIEW game.v_player_inventory WITH (security_invoker = true) AS
SELECT
    b.account_id,
    b.position,
    b.item_id,
    b.count,
    b.updated_at
FROM game.bag_items b;

CREATE VIEW game.v_player_wallets WITH (security_invoker = true) AS
SELECT
    w.account_id,
    w.money_type,
    w.amount,
    w.updated_at
FROM game.wallets w;

CREATE VIEW game.v_player_wallet_legacy WITH (security_invoker = true) AS
SELECT
    w.account_id,
    w.amount,
    w.updated_at
FROM game.wallet_legacy w;

CREATE VIEW game.v_player_unique_items WITH (security_invoker = true) AS
SELECT
    u.account_id,
    u.kind,
    u.uniq_id,
    u.item_id,
    u.data,
    u.updated_at
FROM game.unique_items u;

CREATE VIEW game.v_player_quest_states WITH (security_invoker = true) AS
SELECT
    q.account_id,
    q.scope,
    q.task_key,
    q.slot,
    q.task_id,
    q.task_type,
    q.step_idx,
    q.progress,
    q.finished,
    q.subquest,
    q.updated_at
FROM game.quest_states q;

CREATE VIEW game.v_player_quest_completions WITH (security_invoker = true) AS
SELECT
    q.account_id,
    q.task_id,
    q.completed,
    q.completed_pos,
    q.finish_claimed,
    q.finish_claimed_pos,
    q.updated_at
FROM game.quest_completions q;

CREATE VIEW game.v_player_quest_accepted WITH (security_invoker = true) AS
SELECT
    q.account_id,
    q.task_id,
    q.position,
    q.accepted_at
FROM game.quest_accepted q;

CREATE VIEW game.v_player_team_state WITH (security_invoker = true) AS
SELECT
    t.account_id,
    t.slot,
    t.team_level,
    t.team_exp,
    t.pending_team_exp,
    t.claimed_levels,
    t.updated_at
FROM game.team_state t;

CREATE VIEW game.v_player_team_members WITH (security_invoker = true) AS
SELECT
    m.account_id,
    m.position,
    m.inst_id,
    m.char_id,
    m.gems,
    m.has_gems,
    m.updated_at
FROM game.team_members m;

-- Metadata-only snapshot inventory: payload/payload_ref are metadata pointers,
-- the snapshot payload JSON is deliberately never exposed.
CREATE VIEW game.v_account_snapshots WITH (security_invoker = true) AS
SELECT
    s.snapshot_id,
    s.account_id,
    s.name,
    s.source,
    s.source_revision,
    s.created_at,
    s.sha256,
    s.payload_ref
FROM game.account_snapshots s;

-- ---------------------------------------------------------------------------
-- access read views (invite history without the code hash; registration policy)
-- ---------------------------------------------------------------------------
CREATE VIEW access.v_invite_codes WITH (security_invoker = true) AS
SELECT
    i.invite_id,
    i.max_uses,
    i.uses,
    i.expires_at,
    i.created_by,
    i.created_at,
    i.disabled_at,
    i.note
FROM access.invite_codes i;

CREATE VIEW access.v_registration_settings WITH (security_invoker = true) AS
SELECT
    s.singleton,
    s.policy,
    s.updated_by,
    s.updated_at
FROM access.registration_settings s;

-- ---------------------------------------------------------------------------
-- grants: Blueprint read-only views + the narrow underlying column grants
-- ---------------------------------------------------------------------------
GRANT USAGE ON SCHEMA access TO tinsley_blueprint;

GRANT SELECT ON
    game.v_player_progress,
    game.v_player_characters,
    game.v_player_roster,
    game.v_player_inventory,
    game.v_player_wallets,
    game.v_player_wallet_legacy,
    game.v_player_unique_items,
    game.v_player_quest_states,
    game.v_player_quest_completions,
    game.v_player_quest_accepted,
    game.v_player_team_state,
    game.v_player_team_members,
    game.v_account_snapshots,
    access.v_invite_codes,
    access.v_registration_settings
    TO tinsley_blueprint;

-- security_invoker views require column SELECT on the base columns they expose.
-- Sensitive columns (game.account_snapshots.payload, access.invite_codes.code_hash,
-- credentials) stay ungranted; no write privilege is granted on any base table.
GRANT SELECT (
    account_id, gender, role_name, second_role_name, named, map_id,
    main_task_id, main_task_doc, role_id, progress_present, progression_present,
    updated_at
) ON game.account_progress TO tinsley_blueprint;

GRANT SELECT (
    account_id, inst_id, char_id, level, exp, break_level,
    claimed_break_levels, motive_uniq_id, skin_id, updated_at
) ON game.characters TO tinsley_blueprint;

GRANT SELECT (account_id, position, char_id, updated_at)
    ON game.account_roster TO tinsley_blueprint;

GRANT SELECT (account_id, position, item_id, count, updated_at)
    ON game.bag_items TO tinsley_blueprint;

GRANT SELECT (account_id, money_type, amount, updated_at)
    ON game.wallets TO tinsley_blueprint;

GRANT SELECT (account_id, amount, updated_at)
    ON game.wallet_legacy TO tinsley_blueprint;

GRANT SELECT (account_id, kind, uniq_id, item_id, data, updated_at)
    ON game.unique_items TO tinsley_blueprint;

GRANT SELECT (
    account_id, scope, task_key, slot, task_id, task_type, step_idx,
    progress, finished, subquest, updated_at
) ON game.quest_states TO tinsley_blueprint;

GRANT SELECT (
    account_id, task_id, completed, completed_pos, finish_claimed,
    finish_claimed_pos, updated_at
) ON game.quest_completions TO tinsley_blueprint;

GRANT SELECT (account_id, task_id, position, accepted_at)
    ON game.quest_accepted TO tinsley_blueprint;

GRANT SELECT (
    account_id, slot, team_level, team_exp, pending_team_exp, claimed_levels,
    updated_at
) ON game.team_state TO tinsley_blueprint;

GRANT SELECT (
    account_id, position, inst_id, char_id, gems, has_gems, updated_at
) ON game.team_members TO tinsley_blueprint;

GRANT SELECT (
    snapshot_id, account_id, name, source, source_revision, created_at,
    sha256, payload_ref
) ON game.account_snapshots TO tinsley_blueprint;

GRANT SELECT (
    invite_id, max_uses, uses, expires_at, created_by, created_at,
    disabled_at, note
) ON access.invite_codes TO tinsley_blueprint;

GRANT SELECT (singleton, policy, updated_by, updated_at)
    ON access.registration_settings TO tinsley_blueprint;

-- Backup stays read-only over the full expanded schema.
GRANT SELECT ON
    game.v_player_progress,
    game.v_player_characters,
    game.v_player_roster,
    game.v_player_inventory,
    game.v_player_wallets,
    game.v_player_wallet_legacy,
    game.v_player_unique_items,
    game.v_player_quest_states,
    game.v_player_quest_completions,
    game.v_player_quest_accepted,
    game.v_player_team_state,
    game.v_player_team_members,
    game.v_account_snapshots,
    access.v_invite_codes,
    access.v_registration_settings
    TO tinsley_backup;

-- No PUBLIC access on the new relations.
REVOKE ALL ON
    game.v_player_progress,
    game.v_player_characters,
    game.v_player_roster,
    game.v_player_inventory,
    game.v_player_wallets,
    game.v_player_wallet_legacy,
    game.v_player_unique_items,
    game.v_player_quest_states,
    game.v_player_quest_completions,
    game.v_player_quest_accepted,
    game.v_player_team_state,
    game.v_player_team_members,
    game.v_account_snapshots,
    access.v_invite_codes,
    access.v_registration_settings
    FROM PUBLIC;

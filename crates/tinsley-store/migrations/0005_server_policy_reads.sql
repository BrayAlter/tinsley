-- Tinsley Phase III G3 server policy-configuration read grants (0005).
-- The game server reads the active Blueprint reward policy and economy profile
-- from admin tables in database mode through tinsley-store. Read-only only:
-- Blueprint keeps all admin write authority; no game table runtime DDL.

GRANT SELECT ON
    admin.reward_policy_versions,
    admin.reward_policy_active,
    admin.economy_profiles,
    admin.economy_active
    TO tinsley_server;

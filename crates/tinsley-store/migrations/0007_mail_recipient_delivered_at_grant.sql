-- Tinsley Phase III G4 mail-recipient delivery projection grant (0007).
-- Forward-only, owned by tinsley_migrator. Column-only least privilege:
--   * tinsley_server may stamp admin.mail_recipients.delivered_at once at
--     delivery projection time; it keeps SELECT from 0004 and gets no other
--     INSERT/UPDATE/DELETE privilege on admin.mail_recipients.
--   * tinsley_blueprint grants are unchanged (it owns admin.mail_* rows via
--     0003; 0007 adds nothing for Blueprint and never writes on its behalf).
--   * Existing G2/G3/G4 objects and grants are preserved.

GRANT UPDATE (delivered_at) ON admin.mail_recipients TO tinsley_server;

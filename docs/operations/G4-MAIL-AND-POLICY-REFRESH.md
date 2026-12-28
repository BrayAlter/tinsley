# G4 Admin Mail and Policy/Economy Refresh Closure

Status: implemented and verified live against isolated PostgreSQL schema 7.

## Behavior

- Admin mail inbox delivery happens on the server push/list boundary and stamps
  `admin.mail_recipients.delivered_at` once inside the same account-state commit
  transaction that projects `game.account_mail`. Listing, reading and claiming
  never rewrite `delivered_at`.
- Blueprint DB-mode send commits `admin.mail_*` durably, then calls the game
  server's `/internal/mail/notify` wake endpoint best-effort and returns
  `live_notify`. A connected session verifies the lease, reloads admin recipient
  rows, commits delivery and emits the mail push without relog. The server also
  polls admin mail every 2 seconds as fallback for sends that do not notify, so
  delivery latency is immediate on notify or at most about 2 seconds on poll.
- Failed commits (injected database failure) send no success frame, close the
  connection without a push, leave `delivered_at` NULL, project no
  `game.account_mail` row, and leave active policy/economy rows unchanged. The
  same server recovers on the next fresh session; repeated claims do not pay
  twice.
- Authenticated game commands refresh active reward-policy and economy
  configuration from the store at the command boundary; policy/economy reads
  happen in one repeatable-read read-only snapshot. DB mode uses only the active
  database rows (identity policy / empty economy when none active) and never
  falls back to local policy files. Changes take effect on the next command or
  map snapshot, preserving transactional consistency with the account commit.
- Migration 0007 grants only `UPDATE (delivered_at)` on
  `admin.mail_recipients` to `tinsley_server`; no broader table write grant.

## Live verification

Harness command: `python "$LOCALAPPDATA/hermes/cache/scratch/g4_mp_live.py"`.
Final run `76cb209f`: **8/8 suites, 98/98 checks passed**, evidence under
`$HOME/tinsley-dev/g4-evidence/mail-policy`
(`g4-mail-policy-report-76cb209f.json`, pass/fail matrix, logs, sessions).
Suites: setup schema 7/blueprint activation (10), register Welcome entitlement
(2), live mail delivery via notify + poll fallback + delivered_at +
account_mail projection (23), relogin read/list/claim idempotency and timestamp
stability (22), restart/relogin consistency (8), live reward policy refresh
(11), live economy refresh (7), injected rollback failure and recovery (15).
Secret scan: 234 files, zero secret/URL/token occurrences.

Notes: login/initial list can advance `state_rev` because the task-list command
initializes root side tasks; the failed mail commit itself did not change
`state_rev` or wallet. Tests rerun after Blueprint notify wiring: 114 Blueprint
tests pass, server 341, store suites pass, schema_roles 6 pass.

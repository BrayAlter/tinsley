# G4-MAIL-001: Welcome Mail Rev1 Empty Attachments and Claim Reconciliation

Status: analysis closed. Evidence: preserved G4 manual session 01 bundle
`$HOME/tinsley-dev/g4-evidence/realclient/sessions/g4-fresh-play-01` and
`$HOME/tinsley-dev/g4-evidence/session-01-analysis/session01-db-tables.json`
(account `<session01-account>` / `<session01-account-uuid>`).
Read-only analysis; the owner account/database was not modified.

Sanitization note: private account identifiers are shown as angle-bracket
placeholders (`<session01-account>`, `<session01-account-uuid>`,
`<primary-account>`, `<secondary-account>`, `<disposable-account>`). The
timeline and results below are historical results from the recorded
session-01 data; they are not a verification performed against a sanitized
environment.

## 1. Finding

The Welcome mail (`mail_id=900000004`) received by the session account had an
empty attachment list. This is correct, intended behavior: Welcome Mail is an
immutable registration-time snapshot. The account registered at
`2026-12-28T16:36:58.647625Z`, while template revision 1 (`attachments: []`)
was active. Revision 2, which carries the five attachments, was published and
activated later at `2026-12-28T16:44:53Z`. Later activation never rewrites or
backfills an existing entitlement. There is no delivery, claim or
serialization defect behind the empty Welcome mail.

## 2. Exact registration and activation timeline

All timestamps are UTC from `admin.audit_log`, `admin.welcome_active`,
`admin.welcome_template_revisions`, `game.welcome_deliveries`,
`game.account_mail` and `game.accounts` in the preserved session snapshot.

| Timestamp (UTC) | Event | Source |
|---|---|---|
| `2026-12-28T15:00:34.226303Z` | Revision 1 row created (empty attachments, `created_by=operator:g4-realclient`) | `admin.welcome_template_revisions.created_at` |
| `2026-12-28T15:00:34.231110Z` | `welcome.template.publish` audit for revision 1 | `admin.audit_log` |
| `2026-12-28T15:00:34.239811Z` | `welcome.active.set` audit / active pointer set to revision 1, `enabled=true` | `admin.audit_log`; `admin.welcome_active.updated_at` |
| `2026-12-28T15:00:34.411879Z` | `<primary-account>` registered; Welcome `900000001`, rev 1, `[]` | `game.welcome_deliveries` |
| `2026-12-28T15:00:34.553979Z` | `<secondary-account>` registered; Welcome `900000002`, rev 1, `[]` | `game.welcome_deliveries` |
| `2026-12-28T16:36:49.376199Z` | `<disposable-account>` registered; Welcome `900000003`, rev 1, `[]` | `game.welcome_deliveries` |
| `2026-12-28T16:36:58.647625Z` | Session account `<session01-account>` created; credential and Welcome `900000004` row created with `template_revision=1`, `attachments=[]`, `delivered_at=16:36:58.647625Z` | `game.accounts`, `game.account_credentials`, `game.welcome_deliveries` |
| `2026-12-28T16:36:58.658023Z` | `account.register` audit: `username_norm=<session01-account>`, `welcome_mail_id=900000004`, `welcome_template_revision=1` | `admin.audit_log` |
| `2026-12-28T16:44:53.244438Z` | Revision 2 row created with five attachments (`created_by=owner`) | `admin.welcome_template_revisions.created_at` |
| `2026-12-28T16:44:53.252010Z` | `welcome.template.publish` audit for revision 2 | `admin.audit_log` |
| `2026-12-28T16:44:53.259316Z` | `admin.welcome_active.updated_at` after active pointer moved to revision 2 | `admin.welcome_active` |
| `2026-12-28T16:44:53.263207Z` | `welcome.active.set` audit: `enabled=true`, `active_revision=2` | `admin.audit_log` |
| `2026-12-28T16:45:42.376837Z` | Static mails `1`-`7` and Welcome `900000004` delivered to the session account's mailbox at first role login | `game.account_mail.delivered_at` |
| `2026-12-28T17:05:14.531947Z` | Welcome `900000004` marked read | `game.account_mail.read_at` |
| `2026-12-28T17:09:46.095754Z` | Claim-all (mails `1`-`7`, `1000`, `900000004`) stamps mailbox read/claimed and `game.welcome_deliveries.claimed_at` | `game.account_mail`, `game.welcome_deliveries` |
| `2026-12-28T17:54:07.303475Z` | Admin mail `1001` claimed separately | `game.account_mail.claimed_at` |

Revision 1 row and Welcome `900000004` remained revision 1 / `attachments: []`
through the end of the session, including after revision 2 activation and
after relogin.

## 3. Root cause and intended semantics

- Template revisions are immutable rows in
  `admin.welcome_template_revisions`; `admin.welcome_active` is a pointer.
- Registration creates the automatic entitlement inside the registration
  transaction by reading the active revision once and copying sender, subject,
  body and attachments into `game.welcome_deliveries` with
  `mode='automatic'`, `entitlement_key=welcome:automatic:<account_id>`,
  `template_revision` and `delivered_at`.
- That delivery row is the entitlement. Publishing, activating, enabling or
  disabling a later revision changes only future registrations. It never
  edits, re-sends or supplements an existing account's Welcome mail.
- An empty snapshot stays empty forever; activating a revision with
  attachments does not backfill existing accounts. Only accounts registered
  after `2026-12-28T16:44:53.259316Z` receive revision 2's five attachments.
- The Welcome state response now exposes this contract in
  `delivery_semantics` (including `registration_snapshot`,
  `active_changes_scope`, `empty_snapshot_no_backfill` and `claim_semantics`),
  and `stats`/revision entries expose `active_template_revision`,
  `active_attachment_count` and per-revision `attachment_count`.

A separate serialization polish was applied to Blueprint's `MailAttachment`:
optional selector fields (`entity_id`, `rarity`, `equipment_level`,
`variant_label`) are omitted when absent instead of emitting JSON nulls. This
keeps new Blueprint-written template snapshots as plain
`{item_id, count}` objects when no selector was chosen. It does not change the
existing session snapshot and was not the cause of the empty Welcome mail.

## 4. Session mail / wallet / inventory / character reconciliation

Mailbox state (`game.account_mail`, 10 rows, all for this account):

| Mail | Delivered (UTC) | Read (UTC) | Claimed (UTC) | Role in reconciliation |
|---|---|---|---|---|
| Static `1`-`6` | `16:45:42.376837` | `17:09:46.095754` | `17:09:46.095754` | Mailbox/static onboarding rows |
| Static `7` | `16:45:42.376837` | `17:05:17.555736` | `17:09:46.095754` | Mailbox/static onboarding row |
| Welcome `900000004` | `16:45:42.376837` | `17:05:14.531947` | `17:09:46.095754` | Rev 1 snapshot `attachments: []`; grants nothing |
| Admin `1000` (`test mail`) | `17:09:19.009911` | `17:09:19.126061` | `17:09:46.095754` | Source of the five observed attachments |
| Admin `1001` (`stocks`) | `17:54:01.589537` | `17:54:06.117514` | `17:54:07.303475` | Source of the type-6 wallet grant |

`admin.mail_messages` row `1000` (`batch_1798477758991_6c0fb823`, delivered
`admin.mail_recipients.delivered_at=2026-12-28T17:09:19.009911Z`) carries
exactly the five attachments that triggered the original investigation:

| Item | Count | Entity / label | Final reconciliation |
|---|---:|---|---|
| `11051509` | 1 | `char:1509` / `Tinsley` | Character `1509` present at level 20 in final state |
| `11801509` | 6 | `item:11801509` / `Tinsley's Trait` | Final bag count `2`; 4 consumed later in normal progression |
| `21100005` | 1000 | `item:21100005` / `Deduction Shot` | Final bag count `930`; 70 consumed later |
| `21100002` | 1000 | `item:21100002` / `Judgement Shot` | Final bag count `571`; 429 consumed later |
| `12053003` | 6 | `item:12053003` / `The Unrecognised Gear Mystery` | Final `game.unique_items` has motive `12053003` (`uniq_id=8000000000000000000`, level 20, refine 5, owner character `1509`); six copies were granted and later consolidated/upgraded during session progression |

Attribution conclusion: the five attachments observed in the session belong to
Sparrow Post admin mail `1000`, claimed in the same claim-all batch as Welcome
`900000004`, not to Welcome Mail. Welcome `900000004` contributed no
inventory, wallet or character grant.

`admin.mail_messages` row `1001` (`batch_1798480441566_45b86277`, delivered
`2026-12-28T17:54:01.589537Z`, claimed `17:54:07.303475Z`) carries
`21000000` x `9000` (`Stock`). That is the source of the `+9000` type-6
wallet inflow; later City Property purchases/upgrades spent type-6 funds and
the final type-6 balance is `8500`. Neither Welcome `900000004` nor mail
`1000` contributed a wallet grant.

Final committed account state after `state_rev=1195`:

- `game.wallets` (6 rows): type1=`220920`, type3=`652`, type6=`8500`,
  type7=`219`, type16=`6870`, type17=`40000`.
- `game.bag_items` (41 rows): includes `11801509=2`, `21100005=930`,
  `21100002=571`; all three reconcile to mail `1000` grants plus later
  consumption.
- `game.characters` / `game.account_roster` (19 characters): includes
  `1509` (granted by mail `1000` at `11051509`) and `1001` at level 6. No
  character comes from Welcome Mail.
- `game.unique_items` (460 rows): includes the upgraded/refined motive
  `12053003` tied to character `1509`; no unique item is attributed to Welcome
  Mail because its snapshot has zero attachments.
- Account progress persisted across relog and ended at `state_rev=1195`,
  map `100001001001`, with 213 quest states, 30 quest completions, 41 bag
  items, 19 characters and 6 wallets.

## 5. Tests and results

Changes in scope:

- `crates/tinsley-blueprint/src/api_mail.rs`: added `claim_semantics` to
  Sparrow Post responses and omitted absent optional selector fields from
  `MailAttachment` serialization (`skip_serializing_if = "Option::is_none"`),
  so API/template snapshots with only `{item_id, count}` remain plain objects.
- `crates/tinsley-blueprint/src/api_welcome.rs`: added
  `delivery_semantics`, per-revision and active `attachment_count`,
  active-template statistics and explicit database-mode snapshot metadata
  limitation fields/note.
- `crates/tinsley-blueprint/tests/database_mode.rs`:
  - `db_account_mutations_fail_closed_when_server_api_not_configured` now
    selects a non-protected account (`protected != true`) for the 503
    `DB_MODE_UNAVAILABLE` assertion; the seeded protected owner's 409
    `PROTECTED_ACCOUNT` behavior remains covered by
    `db_protected_owner_account_and_account_creation_and_capability_metadata`.
  - `db_welcome_rev2_five_attachments_fresh_account_claim_once_and_semantics`
    verifies rev1 empty snapshot, rev2 five-attachment snapshot equality,
    fresh post-activation account delivery, claim-once `claimed_at`,
    repeat-claim no-op, immutable attachment snapshot, semantics copy, and
    database-mode stats metadata limitations (`template_revision` and
    `attachment_count` null, `snapshot_metadata_available=false`, explanatory
    note present).
- `crates/tinsley-store/tests/accounts.rs`:
  `welcome_rev2_five_attachments_delivered_after_activation_and_claimed_once`
  verifies rev1 empty entitlement, rev2 five-attachment fresh account,
  no-backfill of the existing rev1 account after rev2 activation, one
  `claimed_at` stamp, repeat claim no-op with unchanged snapshot, and a single
  entitlement row.

Executed against disposable schema-7 database `g4_mail_closure_tmp` on
loopback PostgreSQL (`tinsley_migrator`, `tinsley_server`,
`tinsley_blueprint` roles; no owner database/account touched):

- `TINSLEY_TEST_MIGRATOR_URL=... TINSLEY_TEST_SERVER_URL=... TINSLEY_TEST_BLUEPRINT_URL=... cargo test -p tinsley-store --test accounts`
  -> **10 passed, 0 failed**.
- Same DB environment, `cargo test -p tinsley-blueprint --test database_mode`
  -> **11 passed, 0 failed**.
- No DB environment, `cargo test -p tinsley-blueprint`
  -> **116 passed, 0 failed** (14 unit + 102 integration; doc-tests 0).

## 6. Remaining least-privilege metadata limitation

In database mode, Blueprint intentionally reads `game.welcome_deliveries`
through its least-privilege grant. That grant exposes
`entitlement_key`/`mode`/`expires_at` and mailbox timestamps from
`game.account_mail`, but not the immutable `template_revision` or
`attachments` columns. Therefore per-delivery rows in `GET /api/mail/welcome`
stats return:

- `template_revision: null`
- `attachment_count: null`
- `snapshot_metadata_available: false`

and the stats block sets `snapshot_metadata_available: false` with a
`snapshot_metadata_note` explaining the grant boundary. Totals
(`automatic_delivered`, `automatic_claimed`, `automatic_unclaimed`,
`test_delivered`) and active revision/attachment count from
`admin.welcome_template_revisions`/`admin.welcome_active` are exact. The
immutable snapshot remains authoritative in `game.welcome_deliveries`.

Closing this metadata gap requires a future least-privilege read model (for
example a dedicated view or restricted grant exposing
`template_revision` and `jsonb_array_length(attachments)` without granting
base-table write access), out of scope for this closure so the existing
least-privilege boundary is not weakened.

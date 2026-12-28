# Blueprint Phase II - Mail Claim-State Synchronization Correction

Date: 2026-12-28
Branch: `feature/phase-ii-blueprint`
Targeted correction commit: `8a7bf93` (local only; not pushed, merged, or deployed)
Previous accepted implementation: `b574497` (documentation `246a161`)
Status: HISTORICAL root-cause and correction record; see the closure addendum at the end.
The targeted correction in `8a7bf93` was subsequently verified by the owner in the real
client and accepted on 2026-12-28 (`FINAL-ACCEPTANCE-RECORD.md`, `PHASE-II-CLOSURE.md`).
The statements below about pending claim-state real-client acceptance reflect the state
at the time this correction record was written and are superseded by that addendum.

This document records the complete owner acceptance results for `b574497`,
the evidence-backed root cause of the remaining mail claim-state defect, the
targeted correction in `8a7bf93`, the regression coverage added, and the final
verification handover.

## 1. Owner acceptance results on `b574497`

The owner completed the final real-client acceptance session on `b574497` and
confirmed the following features passed real-client or Blueprint browser
verification:

- Real-time mail delivery without requiring relog.
- Real-time in-game mail red-dot notification.
- Character acquisition animation when claiming a newly acquired character.
- Psyche/constellation red-dot notification after receiving constellation
  materials.
- Constellation activation triggers the corresponding achievement.
- Attachment browsing supports continued scrolling beyond the previous result
  limit. Continued scrolling is accepted; numbered pagination is not required.
- Full equipment set selection directly inside the Sparrow Post attachment
  selector.
- Full equipment set delivery and successful in-game claim.
- Multiple-recipient and all-account broadcast delivery.
- Welcome Mail automatic delivery to newly registered accounts.
- Newly registered accounts exclude broadcasts dispatched before registration.
- Welcome Mail is not duplicated after relog.
- Claimed rewards remain available after relog.
- Service Ledger padding, alignment, spacing, and visual presentation are
  satisfactory.

These approved behaviors and visual decisions were preserved by this pass.
The continued-scroll selector, Service Ledger layout, and all approved
Blueprint and server behavior above were not redesigned or reopened.

## 2. Remaining defect: mail claim-state synchronization (P2)

Observed by the owner in both regular Sparrow Post mail and Welcome Mail:

1. Claiming a mail attachment grants the rewards correctly.
2. During the same connected session an already-claimed mail can appear
   unclaimed again.
3. Attempting to claim that mail again shows the misleading notification
   "Not enough space in Inventory. Free up some space and try again."
4. No duplicate reward was granted.
5. After relogging the mail displays its claimed state and all granted rewards
   remain intact.

The owner's screenshot showed the "Test All Accounts" mail with the Ashley |
Cinderella character attachment, and the same inconsistency appeared during
Welcome Mail testing.

### 2.1 Evidence preserved

The owner's acceptance session was recorded through the isolated recorder and
preserved without modification at:

`...\scratch\tinsley-final-acceptance-20261228\real-client-claimstate-evidence-20261228-1130`

The archive contains 336 manifest-checked files with 0 hash failures:
recorder captures (`mitm-*.log`, gate dumps, app/data logs), game server and
recorder logs, Blueprint state including `mail.json`, `mail_deliveries.json`,
`welcome_mail.json`, `welcome_deliveries.json`, `audit.jsonl`, account state for
`accept_a`, `accept_b`, and `accept_new`, client logs and metadata, and the
previous environment configuration. The game server, resource HTTP service, recorder, and Blueprint from that
session were stopped before the new verification stage was created; the
previous stage is untouched.

### 2.2 Proven root cause

The failure is a server-side pagination contract defect that the stock client
turns into duplicate in-memory mailbox entries, followed by a stock-client
error-message mapping defect on repeat claims.

1. `CS_MAIL_GET_LIST` (`20600`) carries `from_mail_id` (field 1) and signed
   `count` (field 2). The stock client's `s_CSM_M_Mail:OnSCReceiveMailDataList`
   treats `SC_MAIL_GET_LIST` (`20601`) with `count < 0` as an initial full-list
   append. A response with `count >= 0` uses the older-page prepend path and,
   when it contains zero mails, sets `IsGetAllOldMails = true`.
2. The stock mailbox list UI repeatedly asks for an older page with
   `ReqMailData(20)` while `IsGetAllOldMails` is false. Before this correction
   the server ignored both request fields and always replied with the full
   mailbox and `count = -1`. Every paged request therefore appended another
   complete copy of every mail to `s_CSM_M_Mail.MailList`.
3. `OnSCRecvMailAttachments` and `OnSCRecvAllMailAttachments` update only the
   first matching `MailList` entry through `GetMailDataByMailID`, which
   returns the first match. Duplicate copies retained `has_rcv_attach = false`
   after a successful claim.
4. A live `20612` add triggers `s_CSM_MUI_MailUI:OnRealTimeUpdate`, which
   rebuilds the UI mail data from the full `MailList` sorted by mail id
   without deduplicating duplicate ids. The stale unclaimed copies then appear
   in the mailbox, or a mailbox close/reopen can select a stale copy through
   the same list rebuild.
5. Clicking Claim on a stale copy sends `20604` for a mail that the server has
   already recorded as claimed. The server correctly refused to grant rewards
   again and returned the official protocol result `3900`
   (`ENM_TEXT_MAIL_ATTACHMENT_ALREADY_RECV`).
6. The stock client forwards `3900` to
   `s_CSM_MUI_MailUI:OnReceiveAttachment`. That handler special-cases only
   `3901` (`ENM_TEXT_MAIL_NOT_FOUND`) and routes every other error to
   `ShowToastWidgetByID(1010400018)` and `mailInfo.NoEnoughRoom = true`, which
   is the misleading inventory-space notification. This is why the result code
   produced the inventory message and why no duplicate reward appeared.

Authoritative server state was correct throughout. The preserved mailbox files
from the acceptance session show:

- `mail_accept_a.json`: claimed and delivered `1..7, 1000, 1001, 1002`.
- `mail_accept_b.json`: claimed and delivered `1..7, 1002`.
- `mail_accept_new.json`: claimed and delivered `1..7, 900000001`.
- Welcome delivery ledger: `accept_new` mail `900000001` has `claimed_at_ms`
  set.

The relog capture then fetched a fresh list from the server with every mail
marked claimed and open, which is why relogging showed the correct state. The
server was not losing persistence; the live client copy was carrying duplicate
stale entries created by the bad `20601` responses.

### 2.3 Capture evidence

- Capture `mitm-1798426414-16.log` (`accept_a`): after the initial `20600`
  `count = -1` sync, the client sent paged requests `from = 1, count = 20` at
  t=11452 and t=11486. Both received `20601` with `count = -1` and all 7 mails
  again, producing 21 `MailList` entries (3 copies of each id). Claim All at
  t=16810 returned ids `1..7`; only the first copy of each id was marked
  claimed, leaving 14 stale unclaimed copies. Later single-claim requests for
  already-claimed ids `7, 4, 3, 1` at t=254850, 280413, 287213, and 290736 all
  received `20605 result=3900`, matching the owner's report.
- Capture `mitm-1798427157-18.log` (`accept_b`): login push included mail
  `1002` "Test All Accounts". The initial list and paged requests at t=41799
  and t=41862 again received `count = -1` full lists of 8 mails, producing 24
  `MailList` entries (3 copies of each id including `1002`). Claim All at
  t=46244 returned ids `1..7` and `1002`; four subsequent single-claim requests
  for `1002` at t=79582, 105039, 118240, and 132653 all received
  `20605 result=3900`. This is the exact mail and attachment in the owner's
  screenshot.
- Capture `mitm-1798427415-19.log` (`accept_new`): Welcome Mail `900000001`
  "Welcome To Tinsley" arrived in the login push. Full-list responses were
  returned at t=677840 and t=880191 (each with 8 mails, following a client
  `MailList` reset), and the paged requests at t=898410 and t=898474 also
  received full 8-mail lists. The resulting `MailList` held 24 entries
  (3 copies of each id including `900000001`). Claim All at t=905436 returned
  `900000001` together with static ids `1..7`, leaving stale unclaimed copies
  that explain the same inconsistency during Welcome Mail testing.
- Capture `mitm-1798428393-20.log` (`accept_new` relog): the fresh session's
  `20601` list at t=11546 showed every mail as `open` and `has_rcv_attach`
  (`C/O`) from persisted server state. Paged requests still generated duplicate
  client copies because the server bug was still present, but relogging
  cleared the old client `MailList` and exposed the authoritative claimed
  state.

### 2.4 Secondary contributing factor

The stock client can send overlapping paged requests while its first page
response is in flight, and live notify building or mailbox listing could run
concurrently with a claim. The old code had no shared mail-state lock around
load/modify/save for list, read, claim, delete-all-read, claim-all, and push
building. This pass adds a process-wide mail state lock so those operations are
serialized, delivered state cannot be lost, and a live push cannot race with a
claim to enqueue a contradictory update.

## 3. Implemented correction (`8a7bf93`)

All changes are server-side in `crates/tinsley-server/src/proto.rs` and
`crates/tinsley-server/src/gateway.rs`. No Blueprint UI, approved visual
layout, client binary, or protected baseline file was changed.

### 3.1 Mail list pagination contract

- `20600` now parses `from_mail_id` and signed `count` (`int32`, including
  proto3 negative `-1` varint encoding; a missing count keeps the legacy full
  sync behavior).
- `count < 0` returns the full available mailbox with response `count = -1`,
  preserving the official initial sync path.
- `count >= 0` returns at most `count` mails with id strictly below
  `from_mail_id`, sorted descending by id, and echoes `from_mail_id` and the
  positive count. When no older mails exist (for example `from = 1,
  count = 20` with oldest id 1), the response is a valid positive empty page.
  This sets the client's `IsGetAllOldMails = true` and stops duplicate page
  requests.
- `proto::sc_mail_list_wire_paged` builds both full and positive-page
  responses; `proto::sc_mail_list_wire` remains the full-list wrapper for
  existing callers and tests.
- Listing still records delivered ids, and returned mail entries carry the
  persisted `claimed` (`has_rcv_attach`, field 11) and `read` (`open`, field 7)
  flags.

### 3.2 Idempotent repeat claims and truthful errors

- `MailState` remains the single authoritative source for claimed, read,
  deleted, and delivered state for both regular Sparrow Post mail and Welcome
  Mail.
- For `20604`, an available already-claimed mail is classified as
  `3900` internally but answered with idempotent success result `0` and no
  reward frames. The handler persists any missing migrated claimed/read/
  delivered flags and returns the mail id. The stock client then marks the
  entry claimed instead of entering its misleading inventory-error branch.
- Unknown or missing mail still returns `3901`; success, not-found, and all
  other result codes pass through unchanged. Genuine failure semantics are not
  globally suppressed.
- Duplicate claim requests cannot grant rewards twice: `claim_mail_items`
  never processes an id in `MailState.claimed`; tests assert wallet, inventory,
  and extra frames are unchanged on repeat single and Claim All calls.
- Claim All continues to return only newly claimed ids. Mixed claimed and
  unclaimed mail remains consistent, and an all-claimed repeat returns an empty
  successful result without an inventory-capacity error.

### 3.3 Concurrency and persistence

- Added `mail_state_lock()` around every per-account mail state
  load/modify/save path: list, read, single claim, delete, delete-all-read,
  claim-all, and live push building.
- `save_mail_state` already writes a temporary file and renames atomically;
  the lock prevents lost claimed flags and stale one-shot push frames.
- `build_mail_push_frames` still announces only ids not already delivered and
  remains one-shot; live deliveries cannot overwrite claimed flags of existing
  mail.

### 3.4 Regular and Welcome Mail consistency

Regular admin/static mail and Welcome Mail both flow through `mail_available`,
`MailState`, and `claim_mail_items`. The corrected list encoding and
already-claimed idempotent reply therefore apply identically to both. Welcome
claim persistence still updates `welcome_deliveries.json` through
`welcome_mail::mark_claimed`.

## 4. Regression coverage added

New server tests in `crates/tinsley-server/src/gateway.rs`:

- `mail_list_pagination_contract_prevents_duplicate_pages`: initial full
  sync, empty positive page for `from = 1, count = 20`, descending older page,
  and newest page ordering.
- `mail_claim_state_survives_refresh_live_delivery_and_reload`: claim followed
  by immediate refresh, empty paged refresh, new live delivery that only
  announces the new mail, and reload persistence.
- `mail_claim_all_mixed_and_repeat_claim_are_idempotent`: mixed already-claimed
  and unclaimed claim-all, repeat claim-all and single claim with no extra
  rewards, and mapping of `3900` to idempotent success while preserving
  `3901`.
- `welcome_mail_claim_refresh_persists_like_regular_mail`: Welcome Mail claim,
  ledger `claimed_at_ms`, open/claimed wire flags, paged refresh, reload, and
  repeat claim no-op.
- `mail_state_lock_serializes_list_and_live_push_without_losing_flags`:
  concurrent list and live push operations preserve claimed/read/delivered
  flags and one-shot push behavior.

Existing mail, reward acquisition, read/delete, expiry, schema 2 snapshot,
recipient eligibility, red-dot, and notification tests remain in the suite and
pass.

## 5. Verification results

All commands below were executed after commit `8a7bf93` unless noted as
reusing preserved evidence.

- Workspace tests, debug profile: exit `0`; all crate test suites passed
  (`tinsley-server`: 294 passed, 0 failed).
- Workspace tests, release profile: exit `0`; all crate test suites passed
  (`tinsley-server`: 294 passed, 0 failed).
- Acceptance environment unit tests:
  `python -m unittest discover -s tools/capture -p 'test_acceptance_env.py'`:
  29 tests passed, 0 failed.
- Gameplay data validation: `VALIDATION PASS: 16 required datasets`.
- Protected player saves: 2,135 baseline entries checked, 0 missing, 0 changed.
- Catalog drift check: `python tools/blueprint/check_catalog_drift.py` exited
  `0`; no metadata or entity regeneration changes were made by this
  server-only correction.
- Isolated gameplay regression checks: `validate_gameplay_data.py` passed all
  16 required datasets; the isolated quest smoke task `1001` passed against
  commit `8a7bf93` and server SHA-256 `6d97f4f6...` (tested 1 of 910, unrun
  909, status `passed`). The full 910-task sweep was not rerun for this
  mail-only server correction; the previously accepted full sweep baseline
  (807 passed, 45 not drivable, 58 not eligible, 0 failed) remains recorded in
  `VERIFICATION.md` and no quest, progression, or reward dataset changed.
- Isolated stage preparation from repository data and release binaries:
  `PREPARE PASS`, independent read-only copies, no hardlinks, 1,088 files and
  3 binaries, manifest `1.0.1.16`, 1,881 fileinfo, 117 zipinfo, 463 encrypted
  paks, 463 pak keys, content generation `1.0.1.16`, client version `1.0.1.16`,
  live manifest version `1.0.1.21`.
- Live preflight on the new stage: 15 of 15 checks passed, including real
  `10031` to `10032` return of 463 key entries. Report:
  `...\scratch\tinsley-final-acceptance-20261228\env3\preflight-claimstate.json`.
- Resource service check: `RESOURCE CHECK PASS`, manifest `1.0.1.16`, 1,881 of
  1,881 local files, cache removed, missing probe HTTP `404`.
- Recording prestart preflight: `PRESTART PASS`, listeners on 41000, 8080,
  40000, 18080, and 18798, advertised gate endpoints `[40000, 40000]`, no
  direct client bypass, 463 encrypted pak keys loaded.
- Readiness verification: exit `0`; Blueprint login 200, all five ports open,
  all four services healthy, isolated environment, `accept_a`/`accept_b`
  seeded, fresh accounts clean, no probe leftovers, mail preview resolves all
  five attachment categories with no errors and writes no mail or Welcome
  ledger, active Welcome Mail revision 2 (owner-activated, 3 attachments,
  subject "Welcome To Tinsley"), Welcome delivery ledger clean at 0.
- Binary SHA-256 values at the `8a7bf93` tree:
  - `tinsley-server.exe`:
    `6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e`
  - `tinsley-blueprint.exe`:
    `9be67ccd2b8d03bc7fd962f28134844b883baff0b7eca3defb378f5c1064d4ed`
  - `tinsley-tools.exe`:
    `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`
- Blueprint binary embeds commit
  `8a7bf93d0ded90e226d962a6ce01558a0998115a`, as verified by preflight.

## 6. Final isolated verification environment and recording

A new stage was prepared without overwriting the previous stage or its
captures:

- Stage: `...\scratch\tinsley-final-acceptance-20261228\env3`
- Blueprint URL: `http://127.0.0.1:18798/`
- Blueprint user: `owner`
- Password file (password not reproduced here):
  `...\scratch\tinsley-final-acceptance-20261228\env3\data\blueprint\bootstrap-owner-password.txt`
- Game connection: existing private-server client patch pointing at
  `127.0.0.1:8080` with advertised public gate `40000`. Do not use the official
  client, official account, or official services.
- Game server: PID `25480`, ports `41000` and `8080`.
- Recorder: PID `20760`, ports `40000` and `18080`.
- Blueprint: PID `10692`, port `18798`.
- Existing disposable accounts seeded: `accept_a` (Avery), `accept_b` (Blair).
- Fresh unregistered accounts: `accept_new`, `accept_new2`.
- Welcome Mail: owner-authored active revision 2 copied from the accepted
  stage, 3 attachments, clean delivery ledger and clean mail state.
- Recording: recorder running and listening on `40000`; preflight and readiness
  probe captures were archived under
  `env3\preflight-captures-20261228` with `SHA256SUMS.txt`, and the active
  capture directory `env3\data\logs` was reset so the upcoming owner session
  starts a fresh recording session without overwriting previous evidence.
- The previous owner acceptance evidence remains preserved at
  `...\scratch\tinsley-final-acceptance-20261228\real-client-claimstate-evidence-20261228-1130`.

## 7. Scope, limitations, and handover state

- This is a targeted Phase II functional correction. No new features, no
  Blueprint interface redesign, and no reopening of approved visual decisions.
- The correction does not use forced relogging, client-side cosmetic
  suppression, or weakened duplicate-claim protection. Repeat claims are
  rejected by the reward pipeline, and the server returns an idempotent success
  response that prevents the stock client's misleading inventory toast.
- Known non-blocking limitations remain documented: permanent mail expiry uses
  the official sentinel `4102444800` and the client renders it as a finite
  countdown (`26667d`); earlier cosmetic and evidence-limited items recorded in
  `FINAL-REAL-CLIENT-CORRECTIONS.md`, `FINAL-BUG-FIX-AND-POLISH.md`, and
  `VERIFICATION.md` are unchanged and non-blocking for this correction.
- Real-client acceptance of the claim-state correction is NOT claimed in this
  document. Owner verification in the prepared environment is required.
- No push, merge, or deployment was performed. Phase III has not been started.
- The recorder remains running until the owner confirms testing is complete.

## Addendum: gameplay regression checks at `8a7bf93`

- `python tools/capture/validate_gameplay_data.py`: `VALIDATION PASS: 16
  required datasets`.
- Isolated quest smoke (`tools/capture/run_isolated_quest_sweep.py --smoke
  --smoke-tasks 1001`) on commit `8a7bf93`, server SHA-256
  `6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e`, tools
  SHA-256 `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`:
  task `1001` passed (tested 1 of 910, unrun 909). Artifacts are preserved at
  `...\scratch\claimstate-quest-smoke-8a7bf93\smoke-summary.json` and
  `claimstate-smoke-result.json`.
- The full 910-task sweep was not rerun for this targeted server mail
  correction; the accepted protected full sweep baseline (807 passed, 45 not
  drivable, 58 not eligible, 0 failed) remains recorded in this file and was
  not modified. The correction changes only mail list pagination, repeat-claim
  reply handling, and mail state locking; quest, progression, and reward
  datasets were unchanged.
- Acceptance environment unit tests: 29 passed. Protected player save
  baseline: 2,135 entries, 0 missing, 0 changed.

## Addendum: owner real-client verification and Phase II sign-off

Date: 2026-12-28. Supersedes the pending-verification status in the header and section 7.

The owner verified the claim-state correction in the real client on the isolated `env3`
stage using implementation commit `8a7bf93` (server SHA-256
`6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e`). The owner confirmed:

- Claimed mail immediately displays claimed state during the same session.
- Closing/reopening the mailbox does not restore an outdated unclaimed state.
- Subsequent live mail deliveries do not overwrite previously claimed mail states.
- Repeated claim requests remain idempotent, grant no duplicate rewards, and do not
  produce the misleading inventory-space notification.
- Genuine inventory errors retain their existing behavior.
- Individual Claim and Claim All remain consistent.
- Regular Sparrow Post mail and Welcome Mail behave consistently.
- Relog and server restart preserve the correct claimed state and granted rewards.

Final acceptance captures `mitm-1798431329-9.log`, `mitm-1798431626-10.log`,
`mitm-1798446588-11.log` and `mitm-1798448327-12.log` independently confirm corrected
`20601` positive empty pages for `from_mail_id=1, count=20`, live `20612` delivery,
claim-all and single-claim success, Welcome Mail delivery and claim, and claimed/open
state after relog with no duplicate reward frames. The capture analysis and the preserved
evidence archive (1,384 files in the final archive, 1,382 manifest entries, 0 failures;
durable copy verified with 1,734 entries and 0 failures) are recorded in
`FINAL-ACCEPTANCE-RECORD.md`. The previous pre-fix evidence archive remains preserved.

The owner then signed off Phase II on 2026-12-28. The closure record is
`PHASE-II-CLOSURE.md`; the Phase III handover is
`docs/architecture/PHASE-III-HANDOVER.md`. The known non-blocking permanent-expiry rendering
limitation (`4102444800` rendered as `26667d`) remains documented. No push, merge,
deployment, tag, or Phase III work was performed.

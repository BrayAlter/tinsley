# Phase II final acceptance record

Date: 2026-12-28
Branch: `feature/phase-ii-blueprint`
Accepted implementation: `8a7bf93` (server-only claim-state correction on top of accepted
`b574497`; documentation `b038605` and this closure commit)
Status: final owner acceptance recorded. Phase II is accepted by the owner. Phase III has
not been started.

This document is the acceptance evidence index and reconstruction for the final owner
sessions. It records what the preserved recorder captures, server logs, Blueprint audit
and persistence files prove, and clearly separates those observations from visual or
animation behavior that only the owner could confirm in the client.

## 1. Evidence rules and preservation

- The owner used the isolated acceptance stage `env3`, prepared from repository data and
  release binaries at implementation commit `8a7bf93`. No official account, official
  service, or live protected deployment was used.
- Recording ran through the isolated recorder on loopback ports. Raw capture files and
  logs were not edited after the sessions.
- Services were stopped after the owner finished: recorder first (last active capture
  closed cleanly at 16:59:12 local; the last recorder line is an idle health-probe
  handshake failure at 17:00:36), then Blueprint and the game server. All ports were
  released.
- The final evidence archive was copied before any cleanup and manifest-checked. The
  previous claim-state evidence archive from the pre-fix session remains unchanged.
- No passwords, bootstrap secrets, or credentials are reproduced in this document.
  Evidence archives contain runtime state and stay local and gitignored.

## 2. Evidence archive register

Durable local copies are under the gitignored path
`data/checkpoints/phase2-final-acceptance-20261228/` with `SHA256SUMS.txt` and
`DURABLE-MANIFEST.json` (1,734 files, 0 hash failures):

| Archive | Contents | Verification |
|---|---|---|
| `final-owner-acceptance-evidence-20261228-1700` | Final owner sessions: 1,384 files including recorder captures (`mitm-*`, gate dumps), game server/recorder/Blueprint logs, Blueprint state (`mail.json`, `mail_deliveries.json`, `welcome_mail.json`, `welcome_deliveries.json`, `audit.jsonl`, metrics history), account state for `accept_a`, `accept_b`, `accept_new`, `accept_new2`, client logs and version metadata, stage provenance/preflight/readiness configs | 1,382 manifest entries, 0 bad |
| `real-client-claimstate-evidence-20261228-1130` | Pre-correction claim-state session on `b574497`: 338 files, 336 manifest entries | 0 bad |
| `sweep` | Final 910-quest sweep result/report, independent audit JSON/Markdown, provenance, stage provenance, retry artifacts, smoke artifact | Hashes recorded in `PHASE-II-CLOSURE.md` |
| `analysis` | Reconstruction outputs used for this record | Derived from the archives above |

The original scratch copies also remain in the local Hermes cache. The durable copy exists
so acceptance evidence is not lost when cache retention prunes old scratch entries.

## 3. Acceptance session register

All four non-empty `mitm` captures were recorded on `env3` with server binary SHA-256
`6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e` and Blueprint binary
SHA-256 `9be67ccd2b8d03bc7fd962f281344b883baff0b7eca3defb378f5c1064d4ed` (embedded commit
`8a7bf93`). Small 96-byte `mitm` files and zero-byte `gate-*` files are Blueprint health
probes and were excluded from event analysis.

| Local start | Capture | Account | Application events | Purpose and outcome |
|---|---|---|---:|---|
| 12:15:29 | `mitm-1798431329-9.log` | `accept_a` | 385 | Claim-state, pagination, live delivery and reward verification. Passed. |
| 12:20:26 | `mitm-1798431626-10.log` | `accept_a` | 275 | Relog persistence verification. Passed. |
| 16:29:48 | `mitm-1798446588-11.log` | `accept_new` | 2,310 | Fresh-account Welcome Mail, claim-all and gameplay session. Passed. |
| 16:58:47 | `mitm-1798448327-12.log` | `accept_new` | 222 | Relog persistence verification for regular and Welcome Mail. Passed. |

Blueprint audit records in the final archive show owner logins, three successful
`mail.send` batches (`mail_ids` 1000 "Hello" for `accept_a`, 1001 "a", 1002 "b"), a
Welcome Mail draft saved with 5 attachments, and `mail.welcome_activate` enabling revision
3. The mail file contains the three admin mails. The Welcome delivery ledger contains
`accept_new` mail `900000001` with `template_revision` 3, 5 attachments, and
`claimed_at_ms` set.

## 4. Capture-level reconstruction

### 4.1 `accept_a` claim-state and live delivery (`mitm-...-9.log`)

- Login push `20612` delivered static mail ids 1 to 7. Initial full sync at t=8032
  returned `20601 count=-1` with 7 unclaimed mails.
- The client paged older mail with `20600 from_mail_id=1 count=20` at t=10824. The server
  answered `20601 from=1 count=20` with zero mails at t=10825. This is the corrected
  positive empty page that sets `IsGetAllOldMails`; the pre-fix server returned another
  full 7-mail list here and produced duplicate client entries.
- Read `20602/20603` for mail 7 succeeded. Claim All at t=12105 returned
  `20611 result=0 mail_ids=[1,2,3,4,5,6,7]` at t=12129, followed by the normal reward
  sequence (two `10404` money updates, `10212` bag updates, `10217` award frames and
  `10744` red-point frames). Rewards were emitted once for the claim.
- Live push `20612` delivered admin mail 1000 "Hello" at t=101636. Read, then single claim
  `20604` at t=109779 returned `20605 result=0 mail_id=1000` at t=109809, with no error
  and no duplicate grant.
- Live pushes delivered admin mail 1001 "a" at t=206225 and 1002 "b" at t=236311. Both
  were read. Claim All at t=243940 returned only the newly unclaimed ids
  `20611 result=0 mail_ids=[1001,1002]` at t=243969; ids already claimed were excluded.
- No repeat `20604` request for an already-claimed id appears in this capture. Repeat-claim
  idempotency is covered by the server regression tests and the owner's real-client
  confirmation; the capture proves pagination, live delivery, claim-state updates and
  claim-all behavior on real traffic.
- Saved `mail_accept_a.json` after the session: claimed and delivered
  `[1,2,3,4,5,6,7,1000,1001,1002]`; read `[7,1,2,3,4,5,6,1000,1002,1001]`.

### 4.2 `accept_a` relog persistence (`mitm-...-10.log`)

- Initial `20600 count=-1` at t=7321 returned `20601 count=-1` with all 10 mails
  `1:C/O 2:C/O ... 1002:C/O` (claimed and open).
- Paged request `from=1 count=20` at t=9204 returned the positive empty page at t=9207.
- No reward frames were emitted for the persisted mailbox entries, confirming that claim
  state and rewards persisted without re-granting.

### 4.3 `accept_new` Welcome Mail and gameplay (`mitm-...-11.log`)

- Login push `20612` at t=967 contained static ids 1 to 7 plus Welcome Mail
  `900000001` "Welcome To Tinsley" (unclaimed), matching automatic delivery to a newly
  registered account.
- Full list syncs at t=1123200 and t=1446812 returned 8 unclaimed mails. Paged request
  `from=1 count=20` at t=1493778 returned the positive empty page at t=1493781.
- Read actions for Welcome Mail and static mails succeeded. Claim All at t=1509931
  returned `20611 result=0 mail_ids=[1,2,3,4,5,6,7,900000001]` at t=1509961. The
  session then continued with 2,310 application events of normal gameplay, with reward,
  bag, currency, level and red-point frames consistent with claimed mail and gameplay;
  no duplicate claim or error frames were observed.
- Welcome ledger after the session records `accept_new` mail `900000001`
  `claimed_at_ms=1798448098425`; `mail_accept_new.json` records claimed and delivered
  `[1,2,3,4,5,6,7,900000001]`.
- Achievements for `accept_new` progressed through the session (8 completed entries in
  `ach_accept_new.json`), and world/progression files advanced. Client `netsilver` log for
  the day has 0 error or failure hits. Server/recorder logs have no ERROR lines and only
  the expected missing-probe HTTP warnings plus health-probe handshake lines.

### 4.4 `accept_new` relog persistence (`mitm-...-12.log`)

- Initial `20600 count=-1` at t=11310 returned `20601 count=-1` with all 8 mails
  `1:C/O ... 900000001:C/O` at t=11314. Paged request `from=1 count=20` at t=13558
  returned the positive empty page at t=13561. No reward or mail push frames occurred.

## 5. Alignment with owner acceptance

The owner signed off Phase II on 2026-12-28 after real-client testing of the final
implementation. The preserved evidence independently supports the following observed
items:

| Owner-accepted item | Evidence status |
|---|---|
| Mail pagination supports continued browsing beyond the previous limit; numbered pagination not required | Proven in captures 9, 10, 11, 12: every paged `20600 from=1 count=20` receives `20601 count=20` with zero mails; no repeated full-list appends |
| Real-time mail delivery without relog and in-game mail red-dot notification | Captures 9 and 11 show `20612` live pushes and `10744` red-point frames; owner confirmed real-client UI/delivery |
| Claim-state synchronization after claim, live delivery, close/reopen and relog | Captures 9/10 and 11/12 show server state persisted claimed/open; owner confirmed real client showed claimed state without stale unclaimed copies or inventory-space toast |
| Repeated claims are idempotent with no duplicate reward and no misleading inventory-space error | Server regression tests prove result-0 repeat reply and no extra grants; owner confirmed real-client behavior; final captures contain no repeat claim and no error frames |
| Claimed rewards remain after relog | Captures 10 and 12 show claimed/open mailbox entries and no reward re-grants; account bag/wallet/roster state persisted |
| Regular Sparrow Post and Welcome Mail use consistent claim semantics | Both flow through the same `mail_available`/`MailState`/`claim_mail_items` path; captures 9/10 (regular) and 11/12 (Welcome) show the same claimed/open persistence |
| Multiple recipients and all-account broadcast; newly registered accounts exclude earlier broadcasts | Blueprint audit shows three send batches and Welcome activation; `accept_new` received Welcome Mail and did not receive earlier `accept_a`-targeted mails; owner confirmed broadcast and exclusion behavior |
| Welcome Mail automatic delivery, no duplicate after relog | Capture 11 login push contains `900000001`; ledger has one delivery; capture 12 relog shows one claimed entry without duplicate |
| Character acquisition animation, constellation red-point and achievement trigger | Captures contain normal award/level/red-point frames and account achievement state; visual animation and achievement UI confirmation are owner-reported real-client observations |
| Full equipment set selection, delivery and in-game claim; continued-scroll selector | Owner-reported real-client and Blueprint browser acceptance; server reward pipeline and catalog selector tests pass; no frontend or selector code changed in `8a7bf93` |
| Service Ledger padding, alignment, spacing and visual presentation | Owner-reported Blueprint browser acceptance; CSS/UI unchanged in `8a7bf93` |

## 6. What this evidence does not claim

- The protocol captures prove server-side wire and persistence behavior. They do not by
  themselves prove visual layout, animation timing, or client rendering; those are
  recorded as owner real-client observations.
- The 910-quest isolated sweep is protocol-level verification, not real-client
  verification. Its result is recorded separately in `PHASE-II-CLOSURE.md` and
  `VERIFICATION.md`.
- No claim is made that Blueprint was deployed as a live service, that Phase III work has
  started, or that the repository was pushed, merged, or tagged.

## 7. Operational retention note

The scratch cache copies are not the sole copy. The durable gitignored copy at
`data/checkpoints/phase2-final-acceptance-20261228/` was verified against
`SHA256SUMS.txt` with 1,734 entries and 0 failures. Restrict or copy this directory
according to the repository's local-evidence policy; do not commit it. It contains
runtime credentials and private client state, so do not publish or include it in release
archives.

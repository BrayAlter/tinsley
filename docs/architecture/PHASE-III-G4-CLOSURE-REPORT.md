# Phase III G4 Pre-Manual Closure Report

Status: **READY FOR OWNER MANUAL GAMEPLAY TESTING**. Automated defects from the
G4 pre-manual closure directive are fixed and verified; release candidate built
from committed source; isolated environment prepared. Manual real-client
acceptance remains the only pending gate. No push, merge, deployment, production
cutover, protected-save migration or G5 work performed.

- Branch: `feature/phase-iii-persistence`
- Release candidate source commit: `97cc8f4fdd4d06ed321019d9489aab59ca4225c3`
- Feature/defect implementation commit: `4cd1784e7686618cc830607e8620cf29e9b7ede2`
- Candidate tooling fixes: `99fe8440949cedfabe19bb4e355abda71b076e4f`, `97cc8f4fdd4d06ed321019d9489aab59ca4225c3`
- PostgreSQL: isolated 17.12 loopback, schema version **7**
  (`0006_blueprint_read_models.sql`, `0007_mail_recipient_delivered_at_grant.sql`)
- Release binaries built from committed source (clean working tree) and staged:
  - server `5f6696f1866245f63a784fcb0534dd5564aa375d71321753405fe0615318c177`
  - tools `10811d27b549fb47f38dbe29347605198d3ecdf37a8d24e1bca709cc71bcb7e3`
  - db `e4c83d628e83d3bbf03a8d6eec8b79256acd916aed6542d8d8b7653abafa8c72`
  - blueprint `5c82564887a959a32038f2c1c42ed7b18b46bd8bd68b73259eb2f3e216ea4921`
  (authoritative candidate hashes and readiness checks are recorded in
  `$HOME/tinsley-dev/g4-realclient/runtime.json` and
  `$HOME/tinsley-dev/g4-evidence/realclient/readiness-latest.json`)

## 1. Defect resolutions

1. **Shop purchase duplication / idempotency.** Protocol and client source
   prove `CS_Shop_Buy` (10402), store buy (24053) and gacha (10720) carry no
   operation identity; the transport sequence is a per-connection AEAD nonce
   and cannot deduplicate. Implemented reusable `idempotency.rs` module with
   scope/fingerprint/TTL/replay/conflict helpers and tests; only payment order
   field 6 has a real client request id. Payload-hash dedup was deliberately
   not applied because it would reject legitimate repeated purchases. Limitation
   and safe handling strategy are documented in `docs/operations/G4-IDEMPOTENCY.md`;
   claims/mail remain naturally idempotent.
2. **Unknown legacy progression fields.** `progression::State` now captures
   unknown top-level fields in `extra` and round-trips them. Verified live on
   PostgreSQL across import, login, mutation commit, restart and relogin:
   `progression.overflow` and `progression.meta.present_keys` retain
   `side_extension` unchanged. Full migration rehearsal now asserts
   preservation and passes. See `docs/operations/G4-OVERFLOW-PRESERVATION.md`.
3. **Admin mail live delivery and delivered_at.** Blueprint DB send durably
   commits and notifies the server (`live_notify`); connected sessions push
   new admin mail without relog immediately on notify, or within the 2 second
   poll fallback. `admin.mail_recipients.delivered_at` is stamped once in the
   account commit transaction at inbox delivery, never on list/read/claim;
   migration 0007 grants only column-level `UPDATE(delivered_at)` to
   `tinsley_server`. Failed commits roll back projection, leave delivered_at
   NULL, send no push and keep policy/economy intact.
4. **Reward policy and economy refresh.** Authenticated commands refresh active
   policy/economy from one repeatable-read read-only store snapshot; DB mode
   uses only active database rows (identity policy / empty economy when none)
   and never falls back to local policy files. Changes apply on the next
   command/map snapshot with transactional consistency.
5. **Blueprint read views and grants.** Migration 0006 adds 15
   `security_invoker` views (progress, characters, roster, inventory, wallets,
   legacy wallet, unique items, quest states/completions/accepted, team
   state/members, metadata-only account snapshots, invite codes without hash,
   registration settings) with narrow column grants and PUBLIC revoked. Health
   checks report all views/grants; dossier, quest inspector, archive metadata,
   invite/registration endpoints, capability flags and UI are complete;
   write/gameplay mutations remain fail-closed and server-owned.

Live mail/policy verification: `8/8` suites, `98/98` checks passed (run
`76cb209f`), 234 evidence files secret-scan clean, evidence under
`$HOME/tinsley-dev/g4-evidence/mail-policy`.

## 2. Candidate verification

- `prepare_g4_realclient.py --prepare`: **30/30 checks PASS**, `ok=true`,
  `ready_for_client_launch=true`; repository at candidate commit, clean stage
  with release binaries, dedicated DB `tinsley_g4_client` schema 7/7 healthy,
  `operator_only`, active Welcome template rev 1, two disposable accounts
  reused, restricted owner-only credential ACL, ports isolated, recorder
  advertised at 40000, probe login accepted (result 0, role id match), wrong
  password refusal 1805, Welcome entitlement delivered, session lease released,
  log secret scan clean. Only remaining item reported: owner gameplay session.
- Rust workspace with DB env after closure: **518 passed, 0 failed**
  (Blueprint 114, policy 12, server 341, store 48, tools 3). Blueprint also
  114 passed without DB env; schema_roles 6 passed including least-privilege
  column-grant assertions; frontend `tsc --noEmit && vite build` passed and dist
  matches rebuilt asset `index-DHl_jSZv.js`.
- Python re-runs: capture DB helpers 29 + isolated sweep 41, migration 56,
  realclient 52, checkpoint 36, all OK. Earlier preserved snapshots 50 and db
  backup/restore 24 remain unchanged.
- Final gameplay-domain parity against release candidate: **13/13 domains PASS**
  (`tools/parity/g4_domain_parity.py --domains all`, release server/tools,
  evidence `$HOME/tinsley-dev/g4-evidence/parity/reports/latest.json`).
- Migration rehearsal on schema 7: 7/7 accounts reconciled, idempotency 7/7,
  trigger rollback zero partial changes, enrollment ticket flow, backup/restore
  exact equality, restart relational diff empty, unknown overflow preserved
  (evidence `$HOME/tinsley-dev/g4-evidence/migration/rehearsal-report.json`).
- Prior full 910-task DB sweep evidence preserved at
  `$HOME/tinsley-dev/g4-evidence/sweep/full-2` (807 passed / 45 not drivable /
  58 not eligible / 0 failed, identical to baseline). Candidate code changes
  since then are covered by the domain parity, mail/policy and overflow live
  checks plus full workspace suites.
- Live concurrency/crash evidence preserved at
  `$HOME/tinsley-dev/g4-evidence/live` (9/9 tests, 15 matrix rows, 75 checks, 0
  failed).
- Integrity: protected saves 2,135 (0 missing/0 changed), durable evidence
  1,734 (0 bad), deployment binary pins intact, git fsck clean, no Tinsley
  processes left running; protected deployment untouched; no secrets committed.

## 3. Owner gameplay session

Preparation is complete; the owner only needs to start recording, launch the
patched private client, play the concise checklist, stop recording, and return
the bundle. Exact commands and the nine-item checklist are in
`docs/operations/G4-REAL-CLIENT-TESTING.md` §2; recording artifact details are
in `docs/operations/G4-SESSION-RECORDING.md`.

The bundle independently captures decoded protocol requests/responses, DB
committed-state diffs (revisions, operations, documents, quests, bag/wallet,
mail, achievements), Blueprint admin audit diff, server/recorder/Blueprint
logs, and segmented reconstruction across reconnect/relogin/restart. Do not
return credential/bootstrap/secret files.

## 4. Remaining limits

- No wire operation key for non-repeatable purchases; retry after reply loss
  can double-apply (documented safe handling: no auto-retry, refresh state,
  manual reconciliation).
- Only top-level unknown progression fields are preserved; unknown nested
  fields inside known typed sub-objects are outside this fix.
- Snapshots are read-only multi-query observations, not a serializable
  transaction log; periodic checkpoints narrow the window.
- Blueprint local `audit.jsonl` absent; durable `admin.audit_log` captured.
- Gameplay acceptance requires the owner-recorded session; G4 is not declared
  complete before that review. Stop at the G4 gate; do not advance to G5.

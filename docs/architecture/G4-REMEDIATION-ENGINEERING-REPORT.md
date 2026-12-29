# G4 Manual Acceptance Session 01: Remediation and Verification Report

Status: remediation and publication sanitization complete, with refreshed
automated verification against the sanitized candidate passing. The candidate
is ready for the owner's next natural gameplay session from the preserved
Constabulary account and ready for publication. G4 manual acceptance remains
open; no G5 work, push, merge, deployment, protected-save migration or
production cutover has been performed. All work used DeepSeek Official V4.1
Flash via the primary agent and parallel subagents.

Sanitization note: private account identifiers are shown as angle-bracket
placeholders (`<session01-account>`, `<session01-account-uuid>`). Sections A-F
and the first part of G describe historical results from the recorded
session-01 verification; Section H records the newly executed verification
performed after publication sanitization. Do not conflate the historical
candidate hashes in G with the sanitized candidate hashes in H.

## A. Session 01 reconstruction and preservation

- Finalized bundle `g4-fresh-play-01`: 17 capture files (5 handshakes incl. one
  1805 refusal, 4 role sessions; 12 empty aborted probes), 9,193 app frames,
  3 logs, 100 collector checkpoints, `secrets remaining in bundle: none`,
  reconstruction report/snapshot diff present. Immutable copy with SHA-256
  manifest at `$HOME/tinsley-dev/g4-evidence/session-01-preserved/`.
- PostgreSQL `tinsley_g4_client` backed up before remediation to
  `$HOME/tinsley-dev/backups/g4-session01` with restore drill PASS (44/44
  tables, verification_diffs empty). Owner account `<session01-account>` /
  `<session01-account-uuid>` remains untouched, active,
  `state_rev=1195`, main progression Constabulary.
- Reconstructed timeline and findings: `docs/architecture/G4-SESSION-01-ANALYSIS.md`.
  Key observed systems: 30 quest finalizations, 54 gacha pulls, 3 shop buys,
  character/motive leveling and refine, 9 constellation activations, 23
  savepoint unlocks, 20 collection operates, house purchases/upgrades/claims,
  temp-team requests, mail claim-all/single claim, two live admin mail pushes
  (test mail 5 attachments; stocks 9000 type6), Blueprint admin actions.
- Recording completeness limitation: captures cover all role sessions but no
  raw client-side video; Blueprint local audit existed for session 01 (6 lines)
  and DB audit 4 new rows. Official comparison supplied expected sequences for
  Revelation tutorial, letter waits, reputation gate, Crime exit and encounter
  rewards; GAME-002/006 partial gaps are explicitly evidence-blocked, not
  fabricated.

## B. Defect inventory and resolutions

| ID | System | Severity | Classification | Root cause and resolution | Status |
|---|---|---|---|---|---|
| G4-GAME-001 | Revelation tutorial | Med-High | Confirmed implementation defect | `grant_step_scripted_characters` granted char 1004 at 11002 step 11002061 before any pull, causing tutorial preflight to fall through to random gacha. Removed scripted grant; first pool-1001 single now grants authored 11041004 + 21100003x3 and ownership wait advances in same sweep. | Fixed + server tests/live protocol smoke tests |
| G4-GAME-002 | Combat Approaches | Med | Confirmed unlock defect + evidence-blocked data gap | `unlock.rs` event_count lacked subtype 61 (character ownership), so all `111xxx101` Custom Training conditions were never emitted. Added owned-character facts/sub61; progression_net validates authored dungeon/group unlock conditions and full-data group states; Basic Training feature3/11003222 gating preserved honestly. | Fixed for ownership/unlock validation; Basic fresh timing/C-table details evidence-blocked |
| G4-GAME-003 | City Property | High | Confirmed implementation defects | Upgrades ignored authored HouseExp thresholds; target CompareType3 and types 7/8/13 etc missing; purchase unlock/attr checks and price money type incorrect; upgrade cost row wrong. Implemented threshold consumption/max grade11, complete target evaluation, unlock validation, MoneyType6/17, current-level upgrade cost, duplicate guards, evidence-backed capture sequence tests. Income 20509 and attr/acc_income values remain evidence-blocked honest gaps. | Fixed evidence-supported lifecycle; income/attr gap documented |
| G4-GAME-004 | Reputation live progression | High | Confirmed legacy/general defect | Hardcoded live settlement allowlist omitted 10855, so Lv16 gate 99988 waited for login; side cursor also emitted duplicate NEW 11004. Replaced allowlist with post-reply change-digest general sweep (read-only untouched, commit-before-notification), added side-cursor variants/single-owner successors and server-wait method. 10855 now emits 10302 99988->11004/11009 once in same burst. | Fixed + focused tests |
| G4-GAME-005 | Crime to Constabulary exit | High | Confirmed implementation defect | Type31/46 waits not evaluated on entry; host savepoint/return position overwritten by instance values; temp-team 23303 missing on some exits. Added host savepoint/active instance persistence/restoration, type46 evaluation, unconditional map-entry side/main sweeps, 10015 teardown 23303, instance map recognition. | Fixed + focused tests; general transition mechanism |
| G4-GAME-006 | Free Roam encounter rewards | High | Confirmed incomplete implementation | 20902 victory never spawned 20104 from_type3 reward object; 20102 had no encounter claim path; intel risk hardcoded. Implemented tracked config mapping 100100102->20688, spawn/claim/risk consumption/IntelCoin reward/frame order/23409/relog persistence/list merging and fail-closed unknown mappings, with 15 module tests + gateway tests. | Implemented for confirmed encounter; other mappings/StaminaType1/auto-collect evidence-blocked |
| G4-MAIL-001 | Welcome Mail attachments | Info | Intended immutable semantics + env/UI explanation | Account registered 16:36:58 with active rev1 empty; rev2 five attachments activated 16:44:53; entitlement 900000004 kept rev1 empty as designed, then delivered/claimed once. Added Blueprint delivery_semantics/counts and tests proving fresh rev2 account gets all 5 attachments and no backfill. DB-mode per-delivery revision metadata remains least-privilege-limited. | Root cause confirmed intentional; UI/API clarity fixed; tests green |
| G4-MAIL-002 | Sparrow Post live delivery/claim | Info | Confirmed working | Live push notify/poll, delivered_at, account_mail projections, claim-all attribution, 5 attachments, char 1509/motive/bag/items and type6 9000 reconciled exactly once; repeat claims no-op. | Preserved; live 8/8 suites re-verified |
| G4-BP-001..008 | Blueprint visual/technical parity | High | Confirmed parity regression | Restored Phase II Casefile hierarchy/tabs/visual cards/artwork via catalog ItemIcon, Sparrow attachment previews, accurate capability notes/technical disclosures, Phase III labels, technical view details moved to diagnostics, protected-account UI, database read views. | Frontend build verified (95 modules, new dist assets) |
| G4-BP-003 | Account administration unavailable | High | Environment configuration + implementation parity | `g4_realclient blueprint start` never passed account API URL/service token and no service client existed. Added restricted least-privilege `blueprint-g4-admin` provisioning, runtime env wiring, protected owner 409, create proxy/route and UI/audit; live verified create/status/revoke/credential/invite 409/fail-closed on disposable DB while owner unchanged. | Fixed + live verified |
| G4-BP-009 | Developer Mode | Med | Unsupported by design; documented blocker | No safe server-owned admin gameplay command/snapshot API; Blueprint has no game/access write grants. Kept fail-closed 503 with exact blockers; no direct writes introduced. | Evidence-supported blocker documented |
| G4-IDEM-001 | Shop retry duplication | High | Protocol limitation | Shop/store/gacha wire requests carry no operation identity (proved from proto/Lua); payload-hash dedup would reject legitimate repeats. Reusable idempotency helper module/tests added, limitation + safe handling documented; claims naturally idempotent. | Documented safe handling; protocol fix deferred |
| Additional | `today_first_login` repeated true | Low | Suspected legacy | Observed on all four same-day logins; not yet verified against daily reset semantics. | Evidence-blocked follow-up |

## C. Gameplay remediation details

Remediation evidence documents:
`G4-GAMEPLAY-REMEDIATION-001-004-005.md`, `-002.md`, `-003.md`, `-006.md`.
General fixes replaced command-specific patches with a post-command change-set
evaluator, shared server-wait dispatcher (types 41/42/50 echo 10304; passive
waits 10302-only), host-transition world state persistence, unlock ownership
facts, and a config-driven encounter reward module. New focused tests cover
tutorial pull/no early 1004, 10855 gate/successors, side waits and 23303,
house thresholds/milestones/purchases/unlocks, sub61/dungeon eligibility,
encounter lifecycle/idempotency/relog and wait echo types.

## D. Mail, persistence and transactional integrity

Welcome root cause and reconciliation: `G4-MAIL-001-ANALYSIS.md`. Fresh
account after activation receives rev2 five attachments; existing entitlement
is immutable/no backfill; claim once/repeat no-op tested in store + Blueprint
DB tests. Session 01 claim-all attributes all rewards to individual mails;
wallet type6 9000->8500 reconciles with houses; no duplicate mail claim or
operation. Live mail/policy harness rerun: **8/8 suites, 98/98 checks,
overall_pass true**, 293 evidence files secret-scan clean. Live concurrency
rerun: **9/9 tests, overall_pass true** against release binaries; harness
expectations updated only for known post-login root-side-task initialization
revision commit and current log phrasing, while reward/wallet/duplicate/
rollback/fencing checks remain strict. Migration rehearsal rerun: **7/7
accounts reconciled, idempotency 7/7, rollback zero partial, enrollment,
restart relational diff empty, overflow preserved**, restore drill PASS.

## E. Blueprint parity

Frontend: `G4-BLUEPRINT-VISUAL-PARITY.md`; routing/casefile tabs/artwork/
Sparrow/capabilities/admin/technical sections verified; `tsc --noEmit` and
`npm run build` pass (95 modules; dist assets `index-DJCkJGgD.css`,
`index-NzVymSbI.js`; stale assets removed). Backend:
`G4-BLUEPRINT-FUNCTIONAL-PARITY.md` and updated
`docs/operations/BLUEPRINT-DATABASE-MODE.md`; 14 routes represented in
capability metadata, account API configured via restricted token, protected
owner fail-closed, audit/lease/reset/create/invite verified on disposable DB.
Remaining blockers: Developer Mode/server-owned gameplay command API and
snapshot create/clone/restore command API are not configured (503 fail-closed);
gameplay captures remain server-owned; DB dossier reports stamina null /
world_level 0 honestly; no local Blueprint audit file is required because DB
admin audit is captured.

## F. Historical regression results (pre-sanitization candidate)

The results in this section are preserved historical results for the original
session-01 remediation candidate, before publication sanitization. They are
not the current sanitized candidate verification; current results are in
Section H.

- Rust workspace with DB env and without DB env: **566 passed, 0 failed**
  each (Blueprint 116, policy 12, server 386, store 49, tools 3); Blueprint
  database_mode 11 passed against disposable schema-7 DB; schema_roles 6 passed.
- Frontend: `npx tsc --noEmit` exit 0; `npm run build` exit 0.
- Python reruns: capture DB helpers 29 + isolated sweep 41 + lifecycle/type53/
  audit 73 targeted OK, migration 56 OK, realclient 52 OK, checkpoint 36 OK.
- Full 910-task DB-mode sweep: **910 total, 807 passed, 45 not_drivable, 58
  not_eligible, 0 failed**; task IDs and dataset digest match baseline;
  status mismatches 0. Intentional conformance field differences: 163 (161
  progression step_updates/side_actions from general live sweep emitting
  additional live task updates; 2 rewards reward_frames from the real tutorial
  pull in 11002/41012; 11002 seeded_prerequisites now world_time only). No
  classifications or task identities changed; evidence
  `$HOME/tinsley-dev/g4-evidence/sweep/remediation-full-3`.
- Gameplay-domain parity against release binaries: 13/13 PASS
  (`$HOME/tinsley-dev/g4-evidence/parity/reports/latest.json`).
- Mail/policy live 8/8, 98/98; live concurrency 9/9; migration rehearsal 7/7.
- Full sweep driver updated to perform the real tutorial pool-1001 single pull
  after authored cost-grant action 1100205900; no scripted 1004 grant seeded.
- Integrity: protected saves 2,135 (0 missing/0 changed); durable evidence
  1,734 (0 bad); protected deployment pins intact; git fsck 0; owner account
  `state_rev=1195`, status active, all owned tables/revisions unchanged;
  no Tinsley processes left running; secret scans clean.

## G. Historical candidate and readiness (pre-sanitization)

The commits and binary hashes in this section are historical provenance for
the pre-sanitization candidate; superseded by the sanitized candidate in
Section H.

- Branch `feature/phase-iii-persistence`; candidate source commit
  `cd4d66f75c61ec7880bd5e51def32ca2a0e0309a` (report commit follows).
- Schema version 7 on isolated `tinsley_g4_client`; health ok 7/7.
- Release binaries: server `a139e7158f849ba29833fb698c5cd9c8ea0e923641e0832a67677cf8b91f168f`,
  tools `10811d27b549fb47f38dbe29347605198d3ecdf37a8d24e1bca709cc71bcb7e3`,
  db `e4c83d628e83d3bbf03a8d6eec8b79256acd916aed6542d8d8b7653abafa8c72`,
  blueprint `6b0c3ee3665a0e82bec9e42a9a1c0e62c255e6401048da1b4996afdc994000aa`.
  Staged binaries match release.
- `prepare_g4_realclient.py --prepare` with probe label `tertiary` and refusal
  label `secondary`: **31 PASS, 0 FAIL, READY**, `ready_for_client_launch=true`;
  owner account was not used in the login probe and remains `state_rev=1195`.
  Stage isolated, ports isolated, recorder port 40000 advertised, schema 7
  healthy, account API token configured (restricted file), Welcome template
  rev2 active, ownership lease probe clean, log secret scan clean.
- Next session is ready for the owner to resume Constabulary with existing
  account `<session01-account>`. No owner recording session was launched. Manual
  client acceptance of GAME-001/002/003/004/005/006 and Blueprint visuals
  remains required before G4 acceptance; do not advance to G5.

## H. Publication sanitization and refreshed sanitized verification

This section records work performed after the owner's publication-sanitization
directive and supersedes Section G for current candidate provenance.

### Sanitization summary

- Original unpublished history was preserved locally in a verified Git bundle
  outside the repository (full recovery of 15 original unpublished commits
  checked). The existing remote baseline `d90046037dcef90b8165e6eac7cbecb1a2a528c0`
  was preserved exactly and is an ancestor of the rewritten branch.
- All unpublished commits after the baseline were rewritten so sensitive
  content is removed from every reachable blob in the publication range,
  including superseded blobs; final sanitized tree matches the pre-rewrite
  sanitized working tree exactly. Commit boundaries and messages were
  preserved; local original-to-sanitized mapping is kept outside the public
  repository.
- Sanitized content removed: operator home paths and profile names, private
  game install paths, real owner/disposable account usernames/UUIDs, recorded
  account role IDs, protected legacy account hash prefixes, and real account
  identifiers in fixtures. Replacements use environment variables,
  `Path.home()`, untracked trusted local configuration, consistent synthetic
  test IDs, and descriptive placeholders.
- Client Saved directory and install locations are configurable through
  `TINSLEY_PS_SAVED_DIR` / `TINSLEY_OFFICIAL_SAVED_DIR` and the untracked
  trusted `realclient-local.json` outside the repository; missing or malformed
  configuration fails closed with a clear error. The local workflow continues
  through that untracked config without source edits.
- Blueprint protected-account identity is installation-specific through the
  strict `TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS` env var supplied from trusted
  runtime configuration. No real owner UUID is hardcoded in source, tests, or
  docs. Missing/empty/malformed/duplicate values fail closed: account mutations
  return `503 PROTECTED_ACCOUNT_CONFIG_INVALID`, capabilities report the
  protection unavailable, and database health reports a failing
  `protected_account_config` check. Configured protected UUIDs return
  `409 PROTECTED_ACCOUNT` before server API calls, audit writes, or state
  changes; ordinary accounts remain administrable; server-owned authorization
  and no-game-write privileges are unchanged. Tests use synthetic UUIDs only.

### Refreshed candidate verification (executed after sanitization)

- Sanitized candidate source commit (built release binaries and prepared stage):
  `faa5341400079e640bea26ede30e2107aa604427`. This report commit immediately
  follows it.
- Release binaries: server
  `86db7aeaee9084781cd3d320ac7664126ab4123e34e445a568101f11a392ca41`, tools
  `10811d27b549fb47f38dbe29347605198d3ecdf37a8d24e1bca709cc71bcb7e3`, db
  `e4c83d628e83d3bbf03a8d6eec8b79256acd916aed6542d8d8b7653abafa8c72`,
  blueprint
  `d99477884f195950f92d84c5dfd1b71f4e0e5df851580c70e708cd9798e670f0`.
  Staged server, tools, and Blueprint hashes match release; `tinsley-db.exe` is
  invoked from release for migrations.
- Rust workspace with DB env and without DB env: **571 passed, 0 failed** each
  (Blueprint 121, policy 12, server 386, store 49, tools 3). Blueprint
  database-mode suite: **13 passed** against disposable schema-7 DB; schema
  role/least-privilege suite: **6 passed**; protected-account tests cover
  missing/empty/malformed/multiple synthetic UUIDs, 409 refusal without API or
  audit side effects, and normal disposable administration.
- Frontend: `tsc --noEmit` exit 0; `npm run build` exit 0 (dist unchanged:
  `index-DJCkJGgD.css`, `index-NzVymSbI.js`).
- Python: realclient 61 passed; capture affected suites 70 passed; migration 56
  passed; backup/restore 24 passed; snapshots 50 passed. Local prepare dry-run
  and actual prepare both succeeded with the untracked local config.
- Environment preparation: `prepare_g4_realclient.py --prepare` with probe
  `tertiary` / refusal `secondary`: **32 PASS, 0 FAIL, READY**,
  `ready_for_client_launch=true`; schema 7/7; protected account IDs check PASS;
  owner account was not used for probe login and stayed active at
  `state_rev=1195`. Local Blueprint owner protection was additionally exercised
  live: owner mutation returned `409 PROTECTED_ACCOUNT`, protected config valid
  (count 1), no success audit entry, and owner state remained `state_rev=1195`.
- Full 910-task PostgreSQL sweep against sanitized release binaries: **910
  total, 807 passed, 45 not_drivable, 58 not_eligible, 0 failed**; task IDs and
  dataset digest match baseline; status mismatches 0; intentional field
  differences remain 163 (161 live progression updates, 2 tutorial-pull reward
  frames) with no classification or fixture manipulation. Evidence:
  `$HOME/tinsley-dev/g4-evidence/sweep/sanitized-full-1`.
- Gameplay-domain parity: **13/13 PASS** against sanitized release binaries.
- Mail/policy live harness: **8/8 tests, 98/98 checks, overall_pass true**,
  412 evidence files independently secret-scanned with 0 occurrences.
- Live concurrency/session fencing: **9/9 tests, overall_pass true** with no
  failed checks.
- Migration rehearsal: **7/7 accounts reconciled, idempotency 7/7, injected
  rollback 0 partial changes, enrollment/restart checks PASS, overflow
  preserved, restore drill PASS**.
- Integrity: durable accepted evidence **1,734 entries, 0 bad**; protected
  deployment pins intact (`tinsley-server-7779935.exe` and
  `tinsley-tools-7779935.exe` hashes verified); `git fsck` exit 0; no Tinsley
  processes left running; owner account still active with `state_rev=1195`.
  Protected-save baseline integrity was recorded clean (2,135 entries, 0
  missing, 0 changed) before sanitization and no file under `data/` was modified
  during sanitization (newest data file is earlier G4 gameplay config at
  02:54, before sanitization started at 10:40). Original official/private
  recordings and the session-01 immutable evidence/backup remain local-only.
- Publication audit: sanitized unpublished range scanned for live secrets,
  tokens, password hashes, private keys, database URL passwords, personal and
  game install paths, account identifiers, role IDs, protected hash prefixes,
  captures, dumps, saves, and restricted binaries/assets; independent
  subagent audit reviewed sanitization completeness and branch ancestry.
  Original unsanitized commits remain only in local backup refs/bundle outside
  the published branch and are not reachable from the remote branch.

### Publication state

- G4 manual acceptance remains open. No owner gameplay session was started
  during sanitization. No tag, release, deployment, production cutover, merge
  into main, or G5 work was performed. Publication is limited to a normal
  fast-forward push of `feature/phase-iii-persistence` after the final report
  commit.

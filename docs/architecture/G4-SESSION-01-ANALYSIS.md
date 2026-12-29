# G4 Manual Session 01 Reconstruction and Conformance Audit

Status: independent reconstruction from finalized bundle `g4-fresh-play-01`
(account `<session01-account>` / `<session01-account-uuid>`).
Read-only analysis; owner account was not modified. Evidence root:
`$HOME/tinsley-dev/g4-evidence/realclient/sessions/g4-fresh-play-01`,
immutable copy `$HOME/tinsley-dev/g4-evidence/session-01-preserved/g4-fresh-play-01`,
intermediate timeline `$HOME/tinsley-dev/g4-evidence/session-01-analysis/`.

Sanitization note: private account identifiers are shown as angle-bracket
placeholders (`<session01-account>`, `<session01-account-uuid>`). The
reconstruction and verification results below are historical results from
the preserved session-01 bundle; they are not a verification performed
against a sanitized environment.

## 1. Recording, backup and preservation

- 17 MITM capture files: 5 successful handshakes (one failed login result 1805
  at 16:45:37; four role sessions #4/#13/#14/#15) plus 12 empty/aborted
  handshakes (early EOF, monitor/HTTP probes against internal port).
- 9,193 decoded app frames (cap4 2,135; cap13 4,814; cap14 1,686; cap15 554;
  cap3 4). No truncated bodies in reconstructed timeline JSON.
- DB-mode server and recorder logs complete; bundle secret scan clean
  (`secrets remaining in bundle: none`).
- Session timeline: account fresh login 16:45:41 (`has no progress: fresh
  role`, roster [1002]); name init 16:46:09; maps entered: 900001001001,
  205001001001, 211001001001 (x2), 100001001001 (x2), 212001001001,
  207001001001, 213001001001; logouts 17:11:04, 17:57:17, 18:11:38; last
  session ended 18:19:47 without 10011 (lease released on TCP close).
- Final committed state: `state_rev=1195`, progress present, map
  100001001001; 213 quest_states, 2 quest_accepted, 30 quest_completions,
  34 achievement_state rows, 41 bag_items, 6 wallets, 19 characters,
  460 unique_items, 10 account_mail, 4 team_members, team level 17.
- Final wallets: type1=220920, type3=652, type6=8500, type7=219, type16=6870,
  type17=40000. Wallet deltas reconstructed from 10404 sequences; type6
  9000-10500 reconciled to three house purchases and upgrades.
- Backup `tinsley_g4_client_20261228T182237Z_g4-session01.pgdump` sha256 and
  meta under `$HOME/tinsley-dev/backups/g4-session01`; restore drill PASS
  (44 tables / 44 tables, verification_diffs empty); backup made before any
  remediation; owner account not reset or cloned.

## 2. Systems exercised (observed and reconstructed)

- Login/role creation, name initialization, map entries and reconnect sessions.
- Main/side quest acceptance, 30 finalizations (`10302 updateType=2`), 8
  quest_reward account_claims, main task 41012 step 6 progress
  `4101200600=1`; `affinity_quest` quota consumed `4101200300`.
- Gacha/revelation: 54 requests/replies (all processed; pool 2001/3001 pulls
  share client action_id `1798479101000`; no payload dedup applied).
- Shop/store purchases (3 goods across shop 202/101), character level-ups
  (1001 to Lv6, 1509 to Lv20 with 10x11201003), motive equip/refine/level,
  9 constellation activations, 23 savepoint unlocks, 20 collection operates,
  2 player-level reward claims, daily mission and sign-in rewards, story letter
  read/reply, affinity gift/reward, 2 world-skill upgrades, 7 temp-team
  requests, 3 house purchases, 9 house upgrades, house target claims.
- Mail: static mails 1-7 delivered at first role login; admin mail 1000
  ("test mail") pushed live 17:09:18.955 and claimed in claim-all 17:09:46
  together with 1-7 and Welcome mail 900000004; admin mail 1001 ("stocks")
  pushed live 17:54:01.552 and single-claimed 17:54:07.298 (type6 +9000).
  `admin.mail_recipients.delivered_at` stamped 17:09:19.009 /
  17:54:01.589; no duplicate claim observed.

## 3. Mail/entitlement reconciliation

- Welcome template rev 1 (empty attachments) activated 15:00:34.239Z;
  account registered 16:36:58.658Z, creating immutable entitlement mail
  900000004 with rev1/`attachments: []` and delivered_at 16:36:58.648Z.
- Template rev 2 with five attachments (11051509x1, 11801509x6,
  21100005x1000, 21100002x1000, 12053003x6) published/activated
  16:44:53.244/.259Z, before first login but after entitlement creation.
- The received Welcome mail kept rev1 empty attachments; this is consistent
  with the documented immutable registration-time entitlement semantics and
  is not a delivery/serialization defect. See G4-MAIL-001 analysis.
- Sparrow Post mail 1000 carried the same five attachments. Claim-all at
  17:09:46 granted char 1509 (11051509 via use_type6), motive 12053003x6,
  bag 11801509 +6, items 21100005 and 21100002 +1000 each; these are
  attributed to mail 1000, not Welcome mail 900000004. Mail 1001 granted
  type6 +9000 later spent on houses; final wallet type6 8500 reconciles.
- No repeat 20604/20610 claim frames for the same mail; state persisted across
  relog. Administrator resource grant impact: mail 1001 stocks (9000 type6)
  funded City Property workaround; distinguish from natural initialization.

## 4. Confirmed/suspected findings from session 01

- **G4-GAME-001 (confirmed, incomplete implementation):** `10303` action
  `1100205900` emitted step `11002061`, `10107` newcomer 1004, `23916` head
  icon, `10206`/`10217` item `11041004` before any Revelation pull. At
  16:... first pool1001 single pull later granted random character 1007
  (11041007) because tutorial preflight fell through after 1004 was already
  owned. Root cause: `gateway::grant_step_scripted_characters` grants 1004 at
  step 11002061 while `systems_gacha::tutorial_recruitment` falls through when
  roster owns the target. Official first pool1001 single guarantees 11041004
  plus extra 21100003x3 (capture mitm-1797997335-1 at 817393).
- **G4-GAME-004 (confirmed):** reputation/team_level crossing 14->16 via
  `10855` newbie reward claim emitted 10117/10404/10217/10856/10744/10912 but
  not `10302` for 99988/11004/11009 because the live settlement allowlist in
  gateway.rs excludes 10855. On relogin, 99988 finalized and successor 11004
  was emitted twice. Official capture finalizes 99988 and emits 11004/11009 in
  the same reply burst.
- **G4-GAME-005 (confirmed):** Crime `11004` instance `213001001001` exited via
  `10013` to `100001001001`; step `11004072` server_target type31 param
  12020016 and `1100407300` type46 map exit were not auto-progressed on step
  entry (client 10303 got 10304 result 1202); on exit 10017/10016 restored
  instance savepoint 17020017 and instance coordinates 132439,55724,32370
  instead of host savepoint 12020016/host return position; temp-team teardown
  23303 not observed. Root cause spans task server-wait evaluation and
  instance-exit host savepoint/return restoration.
- **G4-GAME-003 (confirmed implementation gaps, provisional):** City Property
  session shows default houses and natural type6 income/funding came from admin
  stocks mail; `systems_world.rs` house upgrade ignores authored `HouseExp`
  thresholds, milestone comparison ignores CompareType 3 and target types
  7/8/13, purchase checks omit unlock/attr fields, and price money type mapping
  is suspect. Full natural initial-resource expectations still evidence-blocked;
  do not hardcode arbitrary resources.
- **G4-GAME-002 (unresolved / evidence-blocked):** session has no 20202 enter
  or 20216/20218; empty Basic/Custom training panel root cause not confirmed.
  Client builds list from P_RepeatableDungeons* tables filtered by unlock
  conditions and owned CharacterID; server emits 20704/10911; need table diff
  before safe correction.
- **G4-GAME-006 (evidence-blocked in this pass):** expose/intel/collection
  commands observed; post-defeat reward object/claim lifecycle not yet
  reconstructed from official capture/authored data. No fabricated auto-grant
  or material/cost implemented.
- **Anomalies requiring follow-up:** `house_upgrade_sys` accepted 9 upgrades
  (L1->10) in ~40s without exp gate; `today_first_login=true` on all 4
  `10008` role-login replies same day (verify daily reset semantics); high
  multi-level motive/character upgrades reconcile to authored costs but
  warrant audit.
- Positive confirmed behavior: live admin mail push and delivery timestamps;
  Sparrow Post attachments/claim persistence; Welcome immutable snapshot;
  banner unlock after real Revelation; temp characters during Crime;
  PostgreSQL relog persistence and no duplicate mail claim.

## 5. Classification and next verification

Confirmed implementation defects: GAME-001, GAME-004, GAME-005, GAME-003
specific house gates/milestones/purchase checks. Intended behavior: Welcome
Mail registration-time snapshot and empty rev1 attachments (add admin
explanation). Legacy/uncertain: today_first_login flag, house income paths
not exercised. Environment: Blueprint account API token absent at session
start (fixed in candidate). Evidence-blocked: GAME-002 root cause and
GAME-006 reward interaction details; must not invent behavior.

Next-session preservation: account remains untouched at Constabulary with
`state_rev=1195`; candidate must verify `account state`/snapshot unchanged
before resuming. Manual acceptance remains open.

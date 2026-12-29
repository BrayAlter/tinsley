# G4 Manual Session 02 Reconstruction and Conformance Audit

Status: independent reconstruction from finalized bundle `g4-manual-02`
(session `20261229T042509Z`, run `20261229T042513Z`). Read-only analysis of
preserved evidence; owner account was not modified.

Sanitization note: private account identifiers are shown as angle-bracket
placeholders (`<session02-account>`, `<session02-account-uuid>`). Evidence paths
are relative to the private local evidence root; private evidence remains
local-only and is not committed to this repository.

## 1. Recording metrics and preservation

- 12 capture segments: 1 initial and 11 reconnect segments; active role
  sessions were `seg-009`, `seg-010`, `seg-011` (remaining segments were
  empty/aborted handshakes).
- 42,804 events total, including 8,831 app events; 397 requests with 397
  matched responses (all matched); 1,272 state transitions; 699 quest events;
  212 reward events; 205 item events; 64 money events; 0 anomalies.
- Preserved immutable bundle copy:
  `$HOME/tinsley-dev/g4-evidence/session-02-preserved/g4-manual-02`.
- Closeout SHA-256 manifest: 85+ entries verified (87 manifest lines), covering
  the preserved bundle and backup artifacts.
- Snapshot `s02-closeout`: sha256 `27bc420c...4f0196`; bundle secret check
  reported `secrets_remaining: []`.

## 2. Owner account state deltas and final counts

- Primary owner account: `state_rev` 1195 -> 2473 (+1278); 20 documents changed.
- Secondary account: `state_rev` 0 unchanged. Tertiary account: `state_rev` 2
  unchanged.
- Quests: quest_states +74 / ~202 / -10; accepted +1 / ~2; completions +16.
- Achievements: 34 -> 39. Bag items: 41 -> 51. Claims: 8 -> 15. Account mail:
  10 -> 12.
- Wallets: type1 220,920 -> 358,780 (+137,860); type17 40,000 -> 30,080
  (-9,920); type3 652 -> 1,030 (+378); type6 8,500 -> 20,138 (+11,638).
- Final counts: 277 quest_states, 3 quest_accepted, 46 quest_completions,
  51 bag_items, 6 wallets, 19 characters, 460 unique_items, 12 mail,
  39 achievements, 0 account_operations.

## 3. Blueprint, admin mail and audit deltas

- Blueprint admin audit: 17 -> 19 entries; both were owner `mail.send` actions
  with result ok and non-broadcast scope: mail `1002` at `04:36:53Z` and mail
  `1003` at `04:37:36Z`.
- Local Blueprint audit: 2 -> 9 entries; 5 `auth.login` and 2 `mail.send`.
- Admin mail count: 2 -> 4.

## 4. Backup, restore and manifest verification

- Backup: `tinsley_g4_client_20261229T064712Z_g4-session02-closeout.pgdump`,
  size 189,875 bytes, sha256
  `a04d69675e5d031f1c1f0a85a8d795ad952581d1c8d3e34ad154a2386a90633d`.
- Dump TOC verified: 450 entries.
- Restore drill: PASS with `verification_diffs: []`.
- Closeout manifest verification passed for 85+ entries; preserved bundle copy
  and snapshot checksums recorded as above.

## 5. Evidence privacy scan

- Scan result: zero live secret values, tokens, private keys or database URLs.
- Private local paths appeared in 12 private evidence files and account IDs in
  7 private evidence files.
- Evidence is local-only and private, not committed; these public documents use
  placeholders and game/content IDs only.
- All verified values above are historical observations from the preserved
  session-02 bundle, not re-verification against a sanitized environment.

## 6. Observed QA findings (observed vs hypotheses)

- **G4-S02-001 City Property:** Observed Jon's Pizza showing Level 2, Old Tower
  still stating Lv2 required, currency 20036 price 15000, persisting across
  relog. House `100100201` upgraded to L2 at `seg-009 t=52676ms`; 5 house
  purchases succeeded; no rejected `20503` was captured (manual UI observed).
  Code analysis found the property list omitted eligible unowned/non-default
  properties, no unlock push, malformed `20519` (flat instead of nested
  `house_sys_info` field 1) and malformed `24421`; the purchase check already
  accepted the authored prerequisite. Fixed in candidate `70715f4`; verification
  recorded in `G4-S02-CLOSEOUT-REPORT.md`.
- **G4-S02-002 delayed reward popup:** Observed reward added immediately but
  popup delayed until leaving the Property menu. Capture: claim `20521` at
  `77715ms` -> `20522`, `10212`, `10217` all at `77816ms` in one burst.
  Hypothesis: server granted and notified together; delay is in client
  presentation/queue. No server-order proof exists.
- **G4-S02-003 disguised enemy:** Observed `100100201` fight won at `152214ms`
  (`20025 expose_count 3`) but zero `20104 from_type=3` frames. Only authored
  mapping is `100100102->20688`, so the fixture fails closed. Requires authored
  evidence; do not invent mappings. Gateway should propagate encounter save
  failures and verify claim commit.
- **G4-S02-004 quest tracking black screen:** Side-task `10319` responses for
  `31001`, `31017`, `70100` were well-formed in session 02; `41004` tracked
  repeatedly with no `10319` request; captured track/cancel replies had the
  expected fields. Timestamped reproduction is still needed; do not assume the
  old root cause.
- **G4-S02-005 Doctor's Orders:** Play `3101703500`; `20908` at `967230ms` ->
  `20909` result 1 empty; entered battle at `987216ms`, left result 4. Missing
  authored exact attribute row `36002`. Server rejected battle data and then
  accepted entry; failed data requests must be carried to entry/start
  validation; spawning requires authored data. Provenance audit: historical
  commit `46da4ca` promoted `36001`, not `36002` (documentation conflation; no
  dataset rollback); see `G4-S02-DATASET-PROVENANCE-AUDIT.md`.
- **G4-S02-006 Combat Approaches:** Basic `320000` missing attr `1106`; dungeon
  `301001`/`301501` missing `1101`/`34001`; `20909` result 1 empty. Menus,
  arena and combo UI pass but no enemy; needs validation and authored data;
  completion unverified.
- **G4-S02-007 Blueprint Players:** Showed raw `motive_uniq_id` and JSON
  numbers greater than `Number.MAX_SAFE_INTEGER`. Committed candidate `70715f4`
  adds
  equipment resolution, `Not equipped`, exact decimal strings, catalog
  artwork/level/rarity/verified metadata, collapsible technical IDs, and tests
  covering `9007199254740993` vs `9007199254740995`; final verification/doc
  update pending.

## 7. Classification and limits

- Positive confirmations: 397/397 requests matched responses, 0 reconstruction
  anomalies, backup/restore/manifest checks passed, and offline evidence scan
  clean.
- Open/blocked items: G4-S02-002, -003, -004 and additional encounter mappings
  need capture/authored evidence; G4-S02-005/-006 need validation hardening and
  authored attribute rows; committed candidate `70715f4` includes fixes for
  -001, -007 and account hardening A-D with automated verification recorded in
  `G4-S02-CLOSEOUT-REPORT.md`.
- Session-02 manual acceptance remains open; no commit/push or account
  modification was performed by this analysis.

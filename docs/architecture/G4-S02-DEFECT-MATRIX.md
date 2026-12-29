# G4 Session 02 Defect Matrix

Baseline: repo HEAD `45da51c`; final verified candidate source commit `fd9bf49`
(hardening commits `6fb797f`, `f5db63b`, `f6c4244`, `4b969a9`, `70715f4`, then
independent-review corrections `27a851d`, `f888378`, `479546e`, `0196975`,
`9eb6ac1`, `11344a9`, `d9f93ff`, `6b90bac`, `4ad84ee`, `8ea6baf`, `c7f7cf8`,
`72413d8`, `fd9bf49`). Evidence bundle: `g4-manual-02` (session
`20261229T042509Z`, run `20261229T042513Z`). Automated verification completed
2026-12-29 at `fd9bf49`: Rust workspace debug and release profiles **622 passed /
0 failed** with and without PostgreSQL env; Blueprint DB **15 passed**;
realclient **83 passed**; affected Python 94; migration 56; frontend typecheck
and build passed; prepare 32 PASS READY; full 910 sweep on `70715f4`
807/45/58/0 with 0 status mismatches (not rerun for later review/auth/file-mode
corrections). Real-client confirmation remains pending for Session 03.

Review correction highlights: atomic CLI credential reset (`27a851d`); login
deadline reconciliation including same-poll races (`f888378`, `6b90bac`);
enrollment prevalidation/hash outside transaction (`479546e`); realclient Saved
overlap/null/4096-byte limits (`0196975`, `c7f7cf8`); Blueprint kind-aware
equipment resolution and snapshot-consistent `state_rev` (`9eb6ac1`,
`8ea6baf`); recoverable file-mode claim bundle, stale/ABA journal safety and
fail-closed recovery before account binding (`11344a9`, `4ad84ee`, `72413d8`,
`fd9bf49`); dynamic G3 encounter documents (`d9f93ff`). Independent review by
Sol confirmed all earlier fixes after remediation; the final `fd9bf49` ABA fix
could not receive a replacement Sol run because the provider returned HTTP 404
for `cx/gpt-6.2-sol`; parent source review and focused regression tests cover it.

Status values: `fixed`, `pending`, `evidence-blocked`, `unverified`.

| ID | System | Observed / classification | Evidence and diagnosis | Resolution or next step | Status |
| --- | --- | --- | --- | --- | --- |
| G4-S02-001 | City Property display, unlock list and house sys frames | Confirmed defect (UI + protocol frames) | Jon's Pizza displayed Level 2; Old Tower still says Lv2 required; currency 20036 price 15000; persisted after relog. House `100100201` upgraded to L2 at `seg-009 t=52676ms`; 5 house purchases succeeded; no rejected `20503` captured. Property list omitted eligible unowned/non-default properties, no unlock push, malformed `20519` (flat instead of nested `house_sys_info` field 1), malformed `24421`; purchase check already accepted authored prerequisite. | Fixed in `70715f4`: persists unlocked properties, includes them in `20500` snapshots, emits `20536` unlock push, nested `20519`, structured `24421`; server tests 390 pass and focused unlock/reload tests pass. Real-client confirmation pending Session 03. | fixed (automated) |
| G4-S02-002 | Reward popup delay after property claim | Observed behavior; server ordering not at fault | Claim `20521` at `77715ms` -> `20522`, `10212`, `10217` all at `77816ms` in one burst. Server granted and notified together; delay is in client presentation/queue; no server-order proof. | Client presentation issue; keep server burst behavior. Do not change server ordering without evidence. | evidence-blocked |
| G4-S02-003 | Disguised enemy encounter reward | Observed missing reward fixture; fail-closed | `100100201` fight won at `152214ms` (`20025 expose_count 3`) but zero `20104 from_type=3` frames; only authored mapping is `100100102->20688`, so the fixture fails closed. | Requires authored mapping evidence; do not invent mappings. Gateway persistence hardened in `70715f4`: spawn/claim now checks encounter-store persistence and aborts spawn/grants on failure. | evidence-blocked (mapping); hardened |
| G4-S02-004 | Quest tracking black screen | Observed symptom; root cause not proven | Side-task `10319` responses for `31001`, `31017`, `70100` were well-formed in session 02; `41004` tracked repeatedly with no `10319` request; captured track/cancel replies contained expected fields. | Timestamped reproduction still needed; do not assume the old root cause. | evidence-blocked |
| G4-S02-005 | Doctor's Orders battle validation | Confirmed server validation gap | Play `3101703500`; `20908` at `967230ms` -> `20909` result 1 empty; entered battle at `987216ms`, left result 4. Missing authored exact attribute row `36002`; server rejected battle data then accepted entry. Provenance audit: `46da4ca` promoted `36001`, not `36002`; documentation conflation, no dataset rollback (`G4-S02-DATASET-PROVENANCE-AUDIT.md`). | Carry failed data request to entry/start validation; spawning requires authored data; add tests. | evidence-blocked / pending validation |
| G4-S02-006 | Combat Approaches battle data | Confirmed validation + authored-data gap | Basic `320000` missing attr `1106`; dungeon `301001`/`301501` missing `1101`/`34001`; `20909` result 1 empty. Menus, arena and combo UI pass but no enemy. | Add validation and authored data; completion remains unverified. | evidence-blocked / pending validation |
| G4-S02-007 | Blueprint Players motive/equipment and large IDs | Verified defect; fixed | Showed raw `motive_uniq_id` and JSON numbers greater than `Number.MAX_SAFE_INTEGER`. `6fb797f` adds equipment resolution (`status: equipped/not_equipped/unresolved`), `Not equipped`, exact decimal strings across API/frontend, catalog artwork/level/rarity/verified metadata, collapsible technical IDs, and tests using `9007199254740993` vs `9007199254740995`. | Blueprint tests and DB tests pass, tsc/build pass; real-client confirmation pending Session 03. | fixed (automated) |
| G4-S02-A | Protected account enforcement (server/store) | Confirmed baseline gap; fixed | Blueprint checks existed; server/store baseline lacked authoritative protection. `f5db63b` adds `ProtectedAccountsConfig` via `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS` strict UUID list, fail-closed, gating status/revoke/ticket/redeem/credential_reset; local realclient passes env (`4b969a9`). | Store/protected tests and server account API tests pass; local owner protection live check 409; ordinary accounts remain administrable. | fixed (automated) |
| G4-S02-B | Credential reset atomicity | Confirmed baseline gap; fixed | Baseline used separate revoke and issue transactions. `f5db63b` adds atomic `Store::credential_reset` in one transaction with forced-failure rollback tests for ticket/session/audit. | Store credential_reset tests pass; session fencing and credentials preserved. | fixed (automated) |
| G4-S02-C | Installation directory safety | Confirmed baseline gap; fixed | `4b969a9` adds canonical realpath/junction/symlink/alias checks, protected roots, workspace conformance, fail-closed server/Blueprint env wiring and tests. | Realclient 74 tests pass and prepare dry-run/actual READY. | fixed (automated) |
| G4-S02-D | Argon2id concurrency bounding | Confirmed baseline risk; fixed with caveats | Baseline used unbounded `spawn_blocking`. `f6c4244` adds process-wide Tokio semaphore `PasswordGate` (4 concurrent ops, wait timeout, 30s login timeout), bounded dummy hash and tests. Caveats: per-process not cluster-wide; no per-IP rate limit; per-account lockout exists; no 500-player claim. | Store/server auth tests pass; document caveats in closeout report. | fixed (automated, bounded) |
| GAME-001 | Revelation tutorial (carryover) | Fixed in session-01 remediation | Scripted character 1004 grant removed; first pool-1001 single grants authored 11041004 + 21100003x3 and advances ownership wait. No session-02 regression reported. | Retain regression tests; fix in prior candidate `0c77d0c` / `45da51c`. | fixed |
| GAME-002 | Combat Approaches unlock (carryover) | Partially fixed; authored data gap remains | Session-01 fixed character ownership/unlock validation; Basic fresh timing/C-table details evidence-blocked. Session-02 G4-S02-006 confirms missing authored attribute rows (`1106`, `1101`, `34001`). | Keep fail-closed; import/verify authored rows before claiming completion. | evidence-blocked |
| GAME-003 | City Property lifecycle (carryover) | Partially fixed; session-02 tracked under G4-S02-001 | Session-01 implemented thresholds, milestones, purchase checks and money-type mapping. Session-02 display/unlock/frame issues fixed in `70715f4`. Income `20509` and attr/acc_income values remain evidence-blocked. | Verify G4-S02-001 fixes in Session 03; keep income/attr gaps explicit. | fixed (automated core) / evidence-blocked income |
| GAME-004 | Reputation live progression (carryover) | Fixed in session-01 remediation | Replaced hardcoded live settlement allowlist with post-reply change-digest sweep; `10855` emits `10302` 99988 -> 11004/11009 once in same burst. | Retain focused tests; fix in prior candidate `0c77d0c` / `45da51c`. | fixed |
| GAME-005 | Crime to Constabulary exit (carryover) | Fixed in session-01 remediation | Host savepoint/return position restoration, type46 evaluation, unconditional map-entry sweeps, `10015` teardown `23303`, instance map recognition. | Retain focused tests; fix in prior candidate `0c77d0c` / `45da51c`. | fixed |
| GAME-006 | Free Roam encounter rewards (carryover) | Partially implemented; additional mappings evidence-blocked | Only authored mapping `100100102->20688`; session-02 disguised enemy (`100100201`) confirms faithful fail-closed with no `20104` frame. Gateway persistence hardened in `70715f4`. | Add only authored mappings after evidence; keep fail-closed. | evidence-blocked |

Notes:
- All automated verification is recorded in `G4-S02-CLOSEOUT-REPORT.md`;
  real-client acceptance remains required for every fixed item.
- `evidence-blocked` rows require capture/authored-data evidence before further
  implementation; no fabricated behavior is permitted.
- G4-S02-002 is a client presentation observation; it does not justify changing
  server reward ordering.
- Broader audit findings (`G4-S02-BROADER-AUDIT.md`) include DB-mode login-day
  accounting vs file mode and `today_first_login` hardcoded behavior; both are
  documented follow-ups, not silently changed without official evidence.

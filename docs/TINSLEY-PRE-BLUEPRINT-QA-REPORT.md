# Tinsley — Pre-Blueprint Real-Client QA Report

Date: 2026-12-27. Scope: reconstruction of the extended natural gameplay session on
the private Tinsley server, diagnosis and locally actionable fixes for reported issues
QA-001…QA-009, regression verification, and the evidence boundary before the planned
architecture refactor and Blueprint dashboard work.

## 1. Tested environment (as found, before any modification)

- Tested account: `tester5`, UID `<ROLE_ID_REDACTED>`, client build 1.0.1.16, savepoint
  17020017, gender/role as persisted.
- Deployed private server binary at session time: `a6efc94` (running on the shared
  local listener). Repository baseline when work started: `0fd4d7f` (clean), with
  `ec6a286` (code `d5a21ea`) the latest fully verified pre-QA pin.
- Datasets: the local `data/` tree used by the running server (gitignored). No dataset
  was promoted or edited for this session.
- Recording: `data/recorder.log` plus three MITM timeline sessions and raw logs:
  - `captures/mitm-1798344016-1.timeline.json` — 12:00:16.603–12:01:06 (+08), 222 events.
  - `captures/mitm-1798344133-2.timeline.json` — 12:02:13.114–12:50:13.873 (+08), 12,027 events.
  - `captures/mitm-1798347086-3.timeline.json` — 12:51:26.995–12:55:07 (+08), 919 events.
  - Raw logs `data/logs/mitm-1798344016-1.log`, `mitm-1798344133-2.log`,
    `mitm-1798347086-3.log`.
- State preservation: no tester5 save was reset or advanced. A protected copy of the
  current saves, timelines and raw logs with SHA-256 sums is at
  `data/checkpoints/tester5_pre_blueprint_20261227/`.
- Existing verification job for `ec6a286` was allowed to finish untouched; no earlier
  results were overwritten.

## 2. Reconstructed session

Full timeline with IDs, action ids, map ids, battle ids, entity ids, t_ms and wall
times: `docs/qa/QA-session-timeline.md`. Headline path:

- Tasks 11004 Crime → 11009 → 11005 Constabulary → 11006 (All Becomes Clear) → 11007
  → 11008 (All Becomes Clear) and side tasks 11214601, 11214502, 9013, 11421201,
  11425101, 9015, 11210901, 11120402, 9005, 31106.
- 5 battle entries (one from the pre-session, closed only in the main session), 6 map
  enters in session 2, temporary-team changes at Crime, Constabulary and 11006, 39
  collection operations (4 containers + 16 children + 19 direct nodes), reactor
  equipment steps 110072600–110073400, lockpicking data queries, savepoint unlocks and
  teleports.
- Reputation 16 → 17 (587,422 ms) → 18 (1,796,693 ms) → 19 (2,744,823 ms), confirmed in
  the reconnect `SC_PROFILE_FULL_DATA_RSP` at 8,488 ms.
- Black screen after untrack/re-track of side task 31017 near 2,830,833 ms, then
  49 s of silence and reconnect at 12:51:26.

## 3. Findings and disposition

| ID | Reported issue | Proven cause | Disposition |
|---|---|---|---|
| QA-001 (P1) | Crime temporary character Alf missing | Map `213001001001` default team 10 (single 1004001) was used because map entry hard-coded task context 0 and the resumed session at step 11004041 never sent `10132` for override `11004029` → team 8 (1008001/1008002/1008003). Official capture shows in-session 10132 activating team 8. | **Fixed** `29dd684`: map-entry context derives from the active main task step in authored order, preserves a persisted valid override source, and keys map allocations by full source. Tests: 6 new; package 231 pass. **Real-client verification pending** (not exercised in the 14:32 acceptance smoke). |
| QA-002 (P1) | Next objective delayed until teleport | The post-battle action `1100404100` is client-reported (type 1013); client sent it 4,077 ms after victory, official shows the same ~4.2 s gap. Final step `11004073` is an authored map-enter wait (type 46, map 100001001001). | **Expected behavior**, no code change. Minor ordering nuance: type 46 acceptance is not map-authenticated, so 11004 finished ~14 ms before `SC_RES_ENTER_MAP`; left unchanged. |
| QA-003 (P1) | Puzzle completed without reward | Two type-0 puzzles completed. 11214601's reward chest 105043 (`unlock_type 2`, `unlock_param 1121460104`) was unlocked on the step's fail_action at 835,279 ms and paid at 846,877 ms. 11421104 (task 9013) maps to no authored reward anywhere in local tables. | **Evidence-blocked** for 11421104 (`p_puzzleinstancetable` not extracted; no official frame). Fail-action unlock ordering documented, left unchanged. No reward invented. |
| QA-004 (P1) | Powerful Adversary dungeon had no enemies | `CS_GET_BATTLE_DATA` key 47 for play 11210901 requested battle attribute 102, absent from `battle_attributes.json` (41 rows). Server correctly refused with result 1 (`gateway.rs` battle-row lookup); client still entered an empty arena. | **Evidence-blocked**: authored attr-102 fight row / wave tables missing; encounter 11210901 added to blocker registry. No sibling row cloned. |
| QA-005 (P2) | Challenger's Lockbox unusable | Two systems separated: Constabulary working lockbox is the client-local Safe/Puzzle (task-persistent row `91004` → PuzzleID `10004502` → instance `910040166`, no Safe packet). The 16 hub lockboxes are `CollectUnlockType=3` LockPicking objects (lock ids 30001–30015); server handles only 23960 with hardcoded 23961, no 23962/23963 handler, no `P_LockInstanceTable`, no unlock path for type 3. "Challenger's Lockbox" text `1831300008` sits in the Safe block but maps to no extracted table. | **Evidence-blocked / partial**: precise object identity and lock/puzzle tables need recording/data (addendum). No passcode or handler invented. |
| QA-006 (P1) | Reactor Catalyst could not be equipped | `CS_REQ_CHARACTER_UPDATE_TEAM` (10108) carried `gem_slots` for 10 attempts (Golden Topaz 21501028, slot 1, member 1) and 1 more (Asphaltnium 21501037, member 3). Handler ignored member field 4, persisted only slot/members, and echoed members without gems; client rebuilt empty gem state and reverted. Occurred during task 11006 step 11006012; the items had been granted at 1,905,574 ms. | **Fixed** `a115068`: parse/validate/persist/echo `gem_slots` (slots 1..3 unique, owned team, gem item exists, bag count ≥ 1, valid state, no duplicate gem across team; error EnmTextCode without mutation); backward-compatible team save; leave cost/element tables (not extracted) client-side. 8 new tests; package 239 pass. **Real-client PASS 2026-12-27** (equip, replace, unequip, persistence; see §9). |
| QA-007 (P2) | Perceived chest interaction delay (~500–1000 ms) | Server reply latency 1,861 request→reply pairs: p50 2.8 ms, p95 47 ms, p99 83 ms, max 92 ms, 0 unanswered. Chest open 2–4 ms; reward-bearing claims 23–43 ms (persistence); child claims/rewards follow client cadence 1.2–5 s later. | **No server fix warranted**; latency breakdown preserved in `docs/qa/QA-007-latency-and-anomalies.md`. |
| QA-008 (P1) | Side-quest waypoints missing (e.g. 31017) | Successor activation emits 10302 updateType=1 only; `CS_TASK_GET_REQ 31017` returned `12 02 12 00` — a `SC_TASK_GET_RSP` with a zero-length Task entry — and side tasks were never resolved. Server never sends placed-object locations (20104/20101 carry only uniq/status); waypoint rendering for type 27/29/32 first steps remains unproven client behavior. | **Server defect fixed** by `a528542`; **Real-client PASS 2026-12-27** for the tested side quests (Doctor's Orders 496 m waypoint, A Thousand Whys 29 m waypoint; see §9). Waypoint visibility for type 27/29/32 first steps without placed-object data stays an observation item. |
| QA-009 (P1) | Black screen after untrack/re-track, reconnect needed | Proven protocol defect immediately before both client failures: malformed `SC_TASK_GET_RSP` (`12021200`) for side tasks; untrack/track echoed; reconnect repeated empty GET reply. Duplicate `31001` updateType-1 frames also observed at 2,744,823 ms. | **Fixed** `a528542`: `CMD_CS_TASK_GET` resolves main and persisted side tasks, returns real `task_data`, never emits a zero-length Task; empty body when none found; finished tasks pruned from tracked list. Duplicate 31001 push traced to stale main snapshot in `start_parallel_successors`; left unchanged as separate follow-up. **Real-client PASS 2026-12-27** (no black screen during tracking/untracking/retracking; see §9). |

## 4. Additional anomalies observed (not user-reported)

- 7 × `SC_TASK_ACTION_UPDATE` result `1202` barrier rejections (1100405400, 1100405700,
  1100901100, 9100403501, 1100502000, 1100700800, 1100701000); client re-sent and
  progressed later.
- 1 × `SC_GET_BATTLE_DATA_RSP` result 1 (QA-004); 3 × `SC_INTERACTSTATE_DEL_RSP` result
  4703 (normal for deletes, also seen in official capture).
- Duplicate updateType-1 pushes: `31001` twice at 2,744,823 ms; duplicate first-step
  pushes for 11005/11006/11007/11008; same-t duplicates of `SC_CLEAR_BATTLE_DATA_RSP`
  and `SC_NTF_REDPOINT_UPDATE_NOTIFY`.
- `112109010400` (fail_action) acknowledged at 995,633 ms but the piece stayed at
  1121090103; task removed later with battle 5 leave.
- Empty payload shapes on interior maps (`SC_TASK_TRACK_DATA_RSP {}`,
  `SC_COLLECTION_GET_LIST {}`, `SC_NPC_POS_RES {}`, `SC_MAP_GET_ALL_TARGETS {}`,
  `{"mail_ids":[""]}`); collection reset on map enter for 1301007/1301006 at 2,710,260 ms;
  battle uid 1 in the pre-session never closed.
- QA-007 latency queueing: five queued 10303 committed in ~11 ms each (max ack 87 ms).

## 5. Verification and provenance

- **Pre-QA baseline `ec6a286`** (code `d5a21ea`) pinned sweep on exact staged inputs:
  release 216 tests; focused 13-task smoke 13/13 at 350 ms; full sweep **807 passed, 45
  not drivable, 58 not eligible, 0 failed** after 41 isolated retries at 700 ms (all 41
  originals failed under concurrent load and are preserved in
  `provenance.override_attempts`); audit 648 natural, 159 fixture-assisted, 103
  evidence-blocked, 0 unverified, 0 real-client, integrity PASS (0 errors, 2 warnings).
  Results SHA-256 `83d3e1427ec9563a06686abc0d56a49a4c5b12002a8bbe100a1d3df79dde7246`,
  audit `2dd23c8e4c65bc1a4ffb93e1a2e6726ee8248c9127d7be683050a238ad5e0f5e`; artifacts
  `alpha-ec6a286904a78331906a73bfb1574abcd7e27bbe-run/full`. This baseline does not
  cover QA fixes.
- **QA fix commits**: `a528542` (QA-009/008), `29dd684` (QA-001), `a115068` (QA-006),
  plus environment `a6efc94` tested previously. Docs checkpoint `7779935` pins these
  fixes for the final sweep.
- **Rust**: `cargo test --workspace` at `a115068` → 239 passed, 0 failed.
- **Loopback regression** on a release build of `a115068`: `test_batchde_gameplay.py`
  (talents, urban memory, coffee, expose, wind roads, business rewards),
  `test_phase_plan_progress.py`, `test_scripted_combat_crime.py` (20909 row 6; 10132
  override team 8) all PASS.
- **Final pinned verification (`7779935`)**: release 239 tests passed; focused 16-task
  smoke 16/16 passed at 350 ms; full sweep 807 passed, 45 not drivable, 58 not eligible,
  0 failed after 40 isolated retries at 700 ms; audit 648 natural, 159 fixture-assisted,
  103 evidence-blocked, 0 unverified, 0 real-client, integrity PASS (0 errors, 2
  warnings). Exact hashes, retry provenance and dataset lock are in section 7.

## 6. Evidence boundary and non-claims

- New evidence needs are consolidated in `docs/qa/OFFICIAL-RECORDING-PLAN-ADDENDUM.md`;
  blocker registry updated (`docs/EVIDENCE-BLOCKER-REGISTRY.md`).
- No official service, account, credentials, proxy, interception, client/launcher edits,
  GM/console commands, or state edits were performed. The verified candidate binary
  (SHA-256 `de527f7a…`, built from pin `7779935` / code `a115068`) was deployed to the
  private gameplay test server on 2026-12-27 14:22 +08 at the user's request, replacing
  `a6efc94` (`704b7c6e…`; old binary kept as `target/release/tinsley-server.exe.a6efc94.bak`);
  no shared-server deployment was performed.
- QA-003 (11421104 reward), QA-004 (attr 102), QA-005 (LockPicking/Safe identity and
  config), QA-006 cost/element rules remain evidence-blocked as described; no rewards,
  stats, passcodes or formulas were fabricated.
- Single-file atomic replacement is unchanged; no multi-file crash consistency is claimed.
- Real-client verification: QA-006, QA-008 (tested side quests), and QA-009 passed the
  targeted tester5 acceptance session on the deployed candidate (§9); QA-001 remains
  pending targeted real-client verification; QA-002 is expected authored behavior;
  QA-003/004/005 remain evidence-blocked as described. Automated sweeps, Rust tests and
  this targeted session are not a claim of full official conformance or shared
  deployment. Combat-effect semantics of reactor catalysts remain unverified/unclaimed
  (client-side only); acceptance checklist: `docs/qa/REAL-CLIENT-ACCEPTANCE-CHECKLIST.md`.

## 7. Final pinned verification (7779935)

Completed 2026-12-27 (pinned job `proc_d37f30d8a01a`; detached worktree with copied
`data/`, loopback ports 49021/16021; artifacts under
`<USER_HOME>/AppData/Local/hermes/cache/scratch/alpha-777993596d9bdf1e4ecab8505f15b014859e396b-run/`).

| Stage | Result |
|---|---|
| Pin | `777993596d9bdf1e4ecab8505f15b014859e396b` (clean; code `a115068`), server SHA-256 `de527f7aaf8a6885dddd0120511e24434d654203951dea9ad0c65f9acbac0dda`, tools SHA-256 `7d807c18d2a9e729fdf1be57b7fdbdb61480bf25efaf0e878000037637d3718e`, framework SHA-256 `3ac0c4f8c12b6f0ab4895f94d4594fd07b73777c6b9d961500de7e1eef761387` |
| Dataset lock | `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d` (25 datasets, 910 tasks; validator `VALIDATION PASS: 16 required datasets`) |
| Release Rust tests | 239 passed, 0 failed |
| Focused smoke (16 tasks: 9013, 11017, 11026, 21001, 21125, 21135, 31015, 31081, 31093, 41012, 80406, 80823, 80901, 80905, 91004, 11214601) | 16/16 passed at 350 ms; `smoke-report.json` SHA-256 `9ff497a98257b7ebb37239f491242b32d8e9d0415397822aa155cf6e3558701b`, smoke `audit.json` SHA-256 `552c31ba3f0d2d07c87b72e39cdf5b2193ee819ad5b440bf7e720df5d30f8895`; smoke audit 6 natural, 10 fixture-assisted, 0 unverified; integrity PASS (0 errors, 4 warnings incl. partial-scope and fixture-model mismatch) |
| Full sweep (910 rows, 3 parallel shards, retry wait 700 ms) | **807 passed, 45 not drivable, 58 not eligible, 0 failed/error**. Initial shard pass had 40 failed rows (all `missing 10304` acknowledgment timing under load: 15/13/12/0); all 40 passed isolated retry at 700 ms and the originals are preserved in `provenance.override_attempts` (retried ids: 1010403, 1020503, 11031, 11035, 11244602, 21001, 25200202, 31031, 31093, 70107, 80107, 80215, 80310, 80351, 80353, 80357, 80401, 80403, 80408, 80468, 80504, 80603, 80607, 80822, 80902, 80913, 81208, 81211, 81212, 81303, 81307, 81311, 81312, 81316, 81403, 81509, 81602, 81604, 81610, 90061). `quest-executable-results.json` SHA-256 `2e832040d8de779d6987287bf2e1b7e9a806e9a3fe12f96b6c9b9bf8199027ac` |
| Full audit (exact staged inputs; compat `dfdfd10f78e14fea764d221cff25d1c5574c0e925f9e4eda27a7e54b6f60276d`) | 648 natural (615 observed clean natural + 33 setup-only), 159 fixture-assisted, 103 evidence-blocked, 0 unverified, 0 real-client; ordered item hand-in 1 / natural 1 / invalid 0 / legacy 0; integrity PASS (0 errors, 2 warnings: fixture-model commit `9b2cdc1` mismatch note, provisional 11002). `audit.json` SHA-256 `7134a783d1d7e20d9f80cf296a1f1357acbc6941b964422c35dbe109995533c0` |

Comparison with the pre-QA baseline `ec6a286`: identical counts (807/45/58, audit
648/159/103/0) and identical dataset set and integrity status; only the pin commit and
row provenance hashes changed (other than the isolated retry IDs, which differ by load).
These automated results do not replace real-client verification; the targeted
real-client acceptance session for `7779935` is recorded in §9.

## 8. Private gameplay test server deployment (2026-12-27 14:22 +08)

- Deployed binary: `target/release/tinsley-server.exe`, SHA-256
  `de527f7aaf8a6885dddd0120511e24434d654203951dea9ad0c65f9acbac0dda`, copied from
  `target/alpha-release/release/tinsley-server.exe` built at pin `7779935`; tools updated
  to `7d807c18…`; previous `a6efc94` binaries retained as `*.a6efc94.bak`.
- `deploy_private.py --check` / `--start`: `CONFIG PASS` (manifest 1.0.1.16, 1881 local /
  1881 backup files, 16 datasets), `RUNTIME PASS` with `RESOURCE CHECK PASS` and
  `PRESTART PASS`, listeners 41000, 40000, 8080, 18080 on loopback.
- Processes after deploy: PS server PID 72620 on gate 41000 / HTTP 8080; recorder PID
  75140 on public gate 40000 / HTTP 18080, forwarding to 127.0.0.1:41000. Startup log
  shows 910 tasks, 5963 steps, 8705 actions loaded, gateway and UDP listeners ready.
- Connectivity and login readiness: HTTP `server_info` 200 on 8080; a fresh disposable
  probe account (`qareadinessprobe1798352735`) logged in through the public recorder
  gate 40000 and received `10002` login response plus normal bootstrap replies
  (10008/10102/10301/10302/10744/10911); probe files were removed after the check.
- Recorder: new capture files were created for that probe session
  (`data/logs/mitm-1798352735-1.log`, app.log, gate/hs files); prestart remains PASS.
  Earlier raw logs remain in `data/logs` and in the protected checkpoint.
- tester5 preservation: 22 of 23 checkpointed tester5 state files are byte-identical to
  the pre-Blueprint checkpoint; `prog_tester5.json` changed at 14:04:06 (before deploy,
  during the 14:04 captured client session) only in `red_points`, `tracked_tasks`
  (+`[31001,1,100]`), `world_time` and `world_time_anchor_ms`. Team level 19 / exp 135,
  world level 1, completed_tasks (45) and all quest progression are unchanged; the live
  newer state and the protected checkpoint are both preserved.
- Residual note: an older scratch test server process (PID 51508, from 03:17, scratch
  data dir, ports 8523/41523) is unrelated to the deployed listeners and was left
  untouched.

## 9. Real-client acceptance result (2026-12-27)

Targeted real-client smoke test on the deployed candidate `7779935` (binary SHA-256
`de527f7a…`, code `a115068`), account `tester5` UID `<ROLE_ID_REDACTED>`, client 1.0.1.16, run
by the user from 14:32:33 +08 onward. Five screenshots on the user's side are the visual
evidence (not committed). Server and recorder logs were reviewed to corroborate:
`data/logs/mitm-1798353153-2.log` (recorder capture, reviewed through 14:43 +08),
`recon/server_ps.log` and `data/recorder.log`. A protected evidence copy is at
`data/checkpoints/tester5_real_client_acceptance_20261227/` (tester5 saves, capture log,
recorder log, server log, SHA-256 manifest).

| Area | User-observed result | Log corroboration | Status |
|---|---|---|---|
| Login and persistence | PASS: Reputation Level 19, EXP 135/1050, Crisis Level 1 and existing progression preserved | Login task list `task=41012 step=41012006 finished=6 side=295` at 06:32:42 UTC; persisted `prog_tester5.json` team_level 19, world_level 1, 45 completed tasks, 5 tracked tasks; no reset | **Real-client PASS** |
| QA-006 Reactor Catalyst equipment | PASS: equip, replacement, unequip, persistence; Asphaltnium on first team member, Heavy Black Lead on third, Equipped status and Power Limit 1/1 | 12 × `10108` → 12 × `10109`; 8 gem-bearing `10108` requests (6 × Asphaltnium `21501037`, 2 × Heavy Black Lead `21501022`); server log shows `team updated: ... gems`; persisted `progress_tester5_team.json` holds member `7362406472674001503` with `[[1, 21501037, 1]]` | **Real-client PASS** (equip/replace/unequip/persistence); combat-effect semantics remain unverified and unclaimed |
| QA-008 Side-quest waypoints | PASS: Doctor's Orders shows "Go to The Corner Clinic" with 496 m waypoint; A Thousand Whys shows "Observe the notebook on the desk" with 29 m waypoint | `10322` tracks for `31001` (06:32:43, re-track 06:35:07) and `31017` (06:33:00); `10318` task-detail GETs all `found=1`; three 29-byte `10319` replies with non-empty task data (task id, type, step, actions, activated flag) | **Real-client PASS** for the tested side quests; type 27/29/32 placed-object waypoint caveat unchanged |
| QA-009 Side-quest tracking | PASS: untracking and retracking no longer reproduces the black screen during the tested session | Three `10322` track requests (`31001` → `31017` → `31001`), three valid `10318`→`10319` exchanges, no zero-length Task reply and no abnormal disconnect; session continued normally | **Real-client PASS**; note: no explicit `10324` cancel-track packet appears in this capture (untrack was UI-side/track switch here), so the packet-level untrack echo is covered by prior protocol tests, not this session |
| QA-001 Temporary character Alf | Not exercised | — | **Pending** targeted real-client verification |
| QA-002 delayed objective | Not re-exercised | — | Expected authored behavior (no code change) |
| QA-003 puzzle reward | Not re-exercised | — | Evidence-blocked unchanged |
| QA-004 Powerful Adversary | Not re-exercised | — | Evidence-blocked unchanged |
| QA-005 Challenger's Lockbox | Not re-exercised | — | Evidence-blocked unchanged |
| QA-007 chest latency | Not re-exercised | — | No server fix (client cadence) |

Notes:
- The merged task-detail fix (`a528542`) is now confirmed by both automated tests and
  real client for waypoints and no black screen; the earlier malformed
  `12 02 12 00` reply was not produced (all three `10319` bodies were full 29-byte
  records).
- Verified gameplay baseline tagged `pre-blueprint-verified-7779935` on commit
  `7779935` (annotated); acceptance documentation is committed separately.
- **Pre-Blueprint stabilization milestone complete.** Architecture refactoring and
  Blueprint dashboard development are not started; waiting for the next master directive.

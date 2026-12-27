# Tinsley — Pre-Blueprint Real-Client QA Report

Date: 2026-12-27. Scope: reconstruction of the extended natural gameplay session on
the private Tinsley server, diagnosis and locally actionable fixes for reported issues
QA-001…QA-009, regression verification, and the evidence boundary before the planned
architecture refactor and Blueprint dashboard work.

## 1. Tested environment (as found, before any modification)

- Tested account: `tester5`, UID `3012015833`, client build 1.0.1.16, savepoint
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
| QA-001 (P1) | Crime temporary character Alf missing | Map `213001001001` default team 10 (single 1004001) was used because map entry hard-coded task context 0 and the resumed session at step 11004041 never sent `10132` for override `11004029` → team 8 (1008001/1008002/1008003). Official capture shows in-session 10132 activating team 8. | **Fixed** `29dd684`: map-entry context derives from the active main task step in authored order, preserves a persisted valid override source, and keys map allocations by full source. Tests: 6 new; package 231 pass. |
| QA-002 (P1) | Next objective delayed until teleport | The post-battle action `1100404100` is client-reported (type 1013); client sent it 4,077 ms after victory, official shows the same ~4.2 s gap. Final step `11004073` is an authored map-enter wait (type 46, map 100001001001). | **Expected behavior**, no code change. Minor ordering nuance: type 46 acceptance is not map-authenticated, so 11004 finished ~14 ms before `SC_RES_ENTER_MAP`; left unchanged. |
| QA-003 (P1) | Puzzle completed without reward | Two type-0 puzzles completed. 11214601's reward chest 105043 (`unlock_type 2`, `unlock_param 1121460104`) was unlocked on the step's fail_action at 835,279 ms and paid at 846,877 ms. 11421104 (task 9013) maps to no authored reward anywhere in local tables. | **Evidence-blocked** for 11421104 (`p_puzzleinstancetable` not extracted; no official frame). Fail-action unlock ordering documented, left unchanged. No reward invented. |
| QA-004 (P1) | Powerful Adversary dungeon had no enemies | `CS_GET_BATTLE_DATA` key 47 for play 11210901 requested battle attribute 102, absent from `battle_attributes.json` (41 rows). Server correctly refused with result 1 (`gateway.rs` battle-row lookup); client still entered an empty arena. | **Evidence-blocked**: authored attr-102 fight row / wave tables missing; encounter 11210901 added to blocker registry. No sibling row cloned. |
| QA-005 (P2) | Challenger's Lockbox unusable | Two systems separated: Constabulary working lockbox is the client-local Safe/Puzzle (task-persistent row `91004` → PuzzleID `10004502` → instance `910040166`, no Safe packet). The 16 hub lockboxes are `CollectUnlockType=3` LockPicking objects (lock ids 30001–30015); server handles only 23960 with hardcoded 23961, no 23962/23963 handler, no `P_LockInstanceTable`, no unlock path for type 3. "Challenger's Lockbox" text `1831300008` sits in the Safe block but maps to no extracted table. | **Evidence-blocked / partial**: precise object identity and lock/puzzle tables need recording/data (addendum). No passcode or handler invented. |
| QA-006 (P1) | Reactor Catalyst could not be equipped | `CS_REQ_CHARACTER_UPDATE_TEAM` (10108) carried `gem_slots` for 10 attempts (Golden Topaz 21501028, slot 1, member 1) and 1 more (Asphaltnium 21501037, member 3). Handler ignored member field 4, persisted only slot/members, and echoed members without gems; client rebuilt empty gem state and reverted. Occurred during task 11006 step 11006012; the items had been granted at 1,905,574 ms. | **Fixed** `a115068`: parse/validate/persist/echo `gem_slots` (slots 1..3 unique, owned team, gem item exists, bag count ≥ 1, valid state, no duplicate gem across team; error EnmTextCode without mutation); backward-compatible team save; leave cost/element tables (not extracted) client-side. 8 new tests; package 239 pass. |
| QA-007 (P2) | Perceived chest interaction delay (~500–1000 ms) | Server reply latency 1,861 request→reply pairs: p50 2.8 ms, p95 47 ms, p99 83 ms, max 92 ms, 0 unanswered. Chest open 2–4 ms; reward-bearing claims 23–43 ms (persistence); child claims/rewards follow client cadence 1.2–5 s later. | **No server fix warranted**; latency breakdown preserved in `docs/qa/QA-007-latency-and-anomalies.md`. |
| QA-008 (P1) | Side-quest waypoints missing (e.g. 31017) | Successor activation emits 10302 updateType=1 only; `CS_TASK_GET_REQ 31017` returned `12 02 12 00` — a `SC_TASK_GET_RSP` with a zero-length Task entry — and side tasks were never resolved. Server never sends placed-object locations (20104/20101 carry only uniq/status); waypoint rendering for type 27/29/32 first steps remains unproven client behavior. | **Server defect fixed** by `a528542`; waypoint visibility for those step types stays an observation item. |
| QA-009 (P1) | Black screen after untrack/re-track, reconnect needed | Proven protocol defect immediately before both client failures: malformed `SC_TASK_GET_RSP` (`12021200`) for side tasks; untrack/track echoed; reconnect repeated empty GET reply. Duplicate `31001` updateType-1 frames also observed at 2,744,823 ms. | **Fixed** `a528542`: `CMD_CS_TASK_GET` resolves main and persisted side tasks, returns real `task_data`, never emits a zero-length Task; empty body when none found; finished tasks pruned from tracked list. Duplicate 31001 push traced to stale main snapshot in `start_parallel_successors`; left unchanged as separate follow-up. |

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
- **Final pinned verification (`7779935`)**: see section 7 for sweep and audit numbers
  (recorded when the pinned run completes).

## 6. Evidence boundary and non-claims

- New evidence needs are consolidated in `docs/qa/OFFICIAL-RECORDING-PLAN-ADDENDUM.md`;
  blocker registry updated (`docs/EVIDENCE-BLOCKER-REGISTRY.md`).
- No official service, account, credentials, proxy, interception, client/launcher edits,
  GM/console commands, state edits, seeded state for this session, or deployment to the
  shared server was performed.
- QA-003 (11421104 reward), QA-004 (attr 102), QA-005 (LockPicking/Safe identity and
  config), QA-006 cost/element rules remain evidence-blocked as described; no rewards,
  stats, passcodes or formulas were fabricated.
- Single-file atomic replacement is unchanged; no multi-file crash consistency is claimed.
- Real-client verification of the new fixes has **not** been performed yet; the
  acceptance checklist is `docs/qa/REAL-CLIENT-ACCEPTANCE-CHECKLIST.md`. Automated
  sweeps and Rust/loopback tests are not a claim of official conformance or shared
  deployment.

## 7. Final pinned verification (7779935)

_Pending completion of the pinned sweep `proc_d37f30d8a01a`; values will be filled in
from its artifacts (`alpha-777993596d9bdf1e4ecab8505f15b014859e396b-run/`)._

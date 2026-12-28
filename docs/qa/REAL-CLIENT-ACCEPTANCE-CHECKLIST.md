# Real-client acceptance checklist — Pre-Blueprint QA fixes

Candidate pin: `777993596d9bdf1e4ecab8505f15b014859e396b` (code `a115068`), deployed
binary SHA-256 `de527f7aaf8a6885dddd0120511e24434d654203951dea9ad0c65f9acbac0dda`,
tagged `pre-blueprint-verified-7779935`.

**Acceptance run: 2026-12-27, account `tester5` UID `<ROLE_ID_REDACTED>`, client 1.0.1.16,
deployed candidate on the private gameplay test server.** Five screenshots on the
user's side are the visual evidence; server/recorder logs were reviewed in
`docs/TINSLEY-PRE-BLUEPRINT-QA-REPORT.md` §9. Protected evidence copy:
`data/checkpoints/tester5_real_client_acceptance_20261227/` (saves, capture log,
recorder log, server log, `SHA256SUMS.txt`); pre-QA state copy remains at
`data/checkpoints/tester5_pre_blueprint_20261227/`.

Private local server only. Do not reset tester5, overwrite saves, use GM/console
commands, edit state, or deploy to the shared server. Destructive checks (relog inside
the Crime override interval, invalid gem cases) use a disposable clone account.

## Acceptance status

| ID | Check | Real-client result | Notes |
|---|---|---|---|
| Login/persistence | Resume tester5; verify Reputation 19, EXP, Crisis Level 1, progression | **PASS** | Reputation Level 19, EXP 135/1050, Crisis Level 1 and existing progression preserved; log task list `task=41012 finished=6 side=295` |
| QA-006 | Equip Golden Topaz (21501028), Asphaltnium (21501037); replace/unequip; relog | **PASS** | 12×`10108`→`10109`; 8 gem-bearing requests (6×21501037, 2×21501022); persisted team file has gem slot `[1,21501037,1]`; screenshots show Equipped and Power Limit 1/1 |
| QA-008 | Track side quests and verify waypoints/map targets | **PASS** (tested side quests) | Doctor's Orders "Go to The Corner Clinic" 496 m; A Thousand Whys "Observe the notebook on the desk" 29 m; logs show tracks for 31001/31017 and full `10319` task records |
| QA-009 | Untrack/retrack side quests, open details | **PASS** | No black screen; three valid `10319` replies, no malformed `12 02 12 00`; capture continued normally (no `10324` cancel-track frame in this session; untrack was UI-side/track switch) |
| QA-001 | Resume Crime mid-override (11004029–11004047) on disposable clone, enter map 213001001001 with no `10132` | **PENDING** | Not exercised in the 14:32 acceptance run; fixed in `29dd684`, unit/loopback tested only. Expected team 8 (1008001/1008002/1008003 incl. Alf); crossing 11004048 returns to single 1004001 |
| QA-002 | Crime battle completion then teleport at 11004073 | Expected behavior | Client-reported win (~4 s report); 11004 finishes and 11009 starts only on entering 100001001001; no code change |
| QA-003 | Complete side puzzle 11421104 (task 9013) / 11214601 | Evidence-blocked | 11421104 has no authored reward locally (`p_puzzleinstancetable` missing); 11214601 chest 105043 unlocks/pays as before; no reward invented |
| QA-004 | Enter Powerful Adversary 11210901 | Evidence-blocked | Still refuses GET_BATTLE_DATA for missing attribute 102; other battles unaffected; no cloned row |
| QA-005 | Challenger's Lockbox | Evidence-blocked | 16 hub lockboxes use unimplemented LockPicking (23962/23963, `P_LockInstanceTable`, unlock_type 3 path); Constabulary safe still works; recording/data plan in addendum |
| QA-007 | Chest open responsiveness | No server fix | Client cadence/animation; server chest open 2–4 ms, reward claim 23–43 ms, p99 83 ms |

Reactor catalyst combat effects remain unverified and unclaimed (client-side `GetGemTagValue` /
team affix logic); only equip/replace/unequip/persistence are accepted.

## Reference scenarios that must keep working

1. Login as tester5 resumes the saved state: Reputation 19, task 11007 finished, tracked
   side tasks present, map entry succeeds.
2. Constabulary safe (task 91004, PuzzleID 10004502, instance 910040166) opens its
   passcode widget and completes client-side; task 91004 finishes with chest 105043 and
   reward.
3. In-session `CS_SET_TMP_TEAM_REQ` overrides still work: `209001001001/91004026` →
   team 5 (1005001/2/4); `91004028` → team 4 (1004001).
4. Crime chain still advances 11004→11009 and awards/chest rewards as recorded.
5. Chest opens stay responsive; containers spawn four children and reward claims arrive.

## Recording and reporting

- Keep the recorder/capture running for the whole pass; do not run a MITM proxy or
  capture official traffic.
- If anything fails, note wall-clock time, task/step, map and action attempted, and keep
  the raw log; do not repair or edit the recording.
- Report results against the candidate pin above; a pass here is real-client feedback,
  not a general protocol claim for other commits.

**Pre-Blueprint stabilization milestone complete (2026-12-27).** Remaining deterministic
checks: QA-001 real-client resume verification; evidence-blocked items stay tracked in
`docs/EVIDENCE-BLOCKER-REGISTRY.md`. Architecture refactoring and Blueprint work had not
started at this pre-Blueprint milestone.

Scope banner: this file records the pre-Blueprint stabilization checklist. Phase II
Blueprint implementation and final owner acceptance are recorded in
`docs/blueprint/PHASE-II-CLOSURE.md` and `docs/blueprint/FINAL-ACCEPTANCE-RECORD.md`.

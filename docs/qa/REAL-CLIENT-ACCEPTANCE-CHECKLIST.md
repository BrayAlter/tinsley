# Real-client acceptance checklist — Pre-Blueprint QA fixes

Candidate pin: `777993596d9bdf1e4ecab8505f15b014859e396b` (code `a115068`; datasets as
locked by the pinned dry-run; compatibility/audit results in the final report).
Private local server only. Do not reset tester5, overwrite saves, use GM/console
commands, edit state, or deploy to the shared server. Protect saves first: the tested
state is copied at `data/checkpoints/tester5_pre_blueprint_20261227/` (includes saves,
timeline JSONs, raw logs, `SHA256SUMS.txt`). Destructive checks (relog inside the Crime
override interval, invalid gem cases) use a disposable clone account, not tester5.

## Reference scenarios that must keep working

1. Login as tester5 resumes the saved state: Reputation 19, task 11007 finished, side
   tasks 31001/31017/41004/70100/99991/99962 active, map entry succeeds.
2. Constabulary safe (task 91004, PuzzleID 10004502, instance 910040166) still opens its
   passcode widget and completes client-side; task 91004 finishes with its chest 105043
   and reward still granted.
3. In-session `CS_SET_TMP_TEAM_REQ` overrides still work: at `209001001001/91004026`
   team 5 (1005001/2/4) and at `91004028` team 4 (1004001) appear as before.
4. Crime chain still advances 11004→11009 and awards/chest rewards as recorded.
5. Chest opens stay responsive; opening a container spawns four children and reward
   claims still arrive (e.g. 105043/105037 pattern).

## Checks per finding

| ID | Severity | Steps | Expected | Status of code |
|---|---|---|---|---|
| QA-001 | P1 | On a disposable clone: reach 11004 step 11004029–11004047 (past override 11004029, before 11004048), disconnect fully, relaunch and enter map 213001001001 without any 10132 sent | Temp team resolves to override team 8 with three characters (1008001/1008002/1008003; Alf present) and the battle runs with all three; crossing step 11004048 switches back to single 1004001 as authored | Fixed (`29dd684`), unit + loopback-tested; needs real-client confirm |
| QA-002 | P1 | Finish the Crime battle at 11004041, wait for the client's own report, then travel to 100001001001 at step 11004073 | Next objective appears after the client's ~4 s win report (not only after teleport); task 11004 finishes and 11009 starts on entering 100001001001 | Expected behavior confirmed against official capture; no code change |
| QA-003 | P1 | Complete side puzzle 11421104 (task 9013) and, separately, 11214601 | 11421104 shows no reward frames (evidence-blocked, unchanged); 11214601 chest 105043 still unlocks/pays as before | No reward invented; 11421104 needs official capture/table |
| QA-004 | P1 | Enter Powerful Adversary at 11210901 | Still refuses GET_BATTLE_DATA for missing attribute 102 (evidence-blocked, unchanged); other battles (21300301, 9100402602, 21420101) still load | Blocked on authored attr-102 row; no clone of sibling rows |
| QA-005 | P2 | Interact with the Challenger's Lockbox (note exact map/uniq and whether Lockpick or Safe UI appears) | Evidence-blocked: 16 hub lockboxes use unimplemented LockPicking (23962/23963, P_LockInstanceTable, unlock_type 3 path); Constabulary safe still works | No guessed passcode/handler; recording/data requirements in addendum |
| QA-006 | P1 | In Reactor/Catalyst UI equip Golden Topaz (21501028) on character 1 slot 1; later equip Asphaltnium (21501037); unequip one; relog | Gem stays equipped after the server reply, survives relog/reconnect (`10121`/`10150` echo `gem_slots`), unequip clears, invalid/duplicate selections are rejected without mutation | Fixed (`a115068`), 8 Rust tests + loopback build; needs real-client confirm |
| QA-007 | P2 | Open a chest and collect a reward child | Server remains responsive; perceived 500–1000 ms is client interaction/cadence, not server (server 2–4 ms chest open, 23–43 ms reward claim) | No change; latency conclusion documented |
| QA-008 | P1 | Advance to side tasks unlocked after 11007 (31001/31017/41004/70100/99991) and observe waypoints on tracked side quests | Side tasks track/list without malformed task detail; waypoints appear on the first step where the client supports them (type 27/29/32 visibility remains a client observation) | Server side fixed (`a528542`); waypoint display needs in-game observation |
| QA-009 | P1 | With task 31017 (and others) active: untrack, re-track, open quest details in world, then reconnect | No black screen; every `CS_TASK_GET_REQ` gets a proper task record (never `12 02 12 00`); reconnect at 12:51:26 pattern keeps tasks usable | Fixed (`a528542`), 8 Rust tests; needs real-client confirm |

## Recording and reporting

- Keep the recorder/capture running for the whole pass; do not run a MITM proxy or
  capture official traffic.
- If anything fails, note the wall-clock time, task/step, map and action attempted, and
  keep the raw log; do not repair or edit the recording.
- Report results against the candidate pin above; a pass here is real-client feedback,
  not a general protocol claim for other commits.

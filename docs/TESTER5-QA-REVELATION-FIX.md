# Tester5 QA — Revelation tutorial progression fix

## Evidence and preservation

Tester5 QA session (deployed build `6e93c1d`) preserved at `recordings/backups/qa/tester5_20261226-0414/` (117 files, manifest with SHA-256): tester5 state, three recorder capture logs (`mitm-1798253986-1.log`, `mitm-1798254435-2.log`, `mitm-1798257134-3.log`), app/data/gate captures, server/recorder logs, PS client logs, and the QA instruction. Protected checkpoint: `data/checkpoints/tester5_post_qa_20261226/` (tester1–4 checkpoints untouched).

Tester5 state at QA end: task 11002 main, step index 72 (`11002061`), progress `[[1100206100, 1]]`; roster `[1001,1006,1011,1503,1016,1009,1010,1008]` (no 1004); gacha pool 1001 total_draws 2, `first_single_done=true`.

## Root cause

Step `11002061` (Revelation tutorial) has two actions:
- `1100206100`: optional client guide event 11201 (completed at 1790451 in capture);
- `1100206101`: necessary server wait type 3, `server_param1=11041004` -> auto-use character 1004 ownership.

Tester5's first single pull on beginner pool 1001 (c2s 10720 at t=1803243, cost item 21100001 x1) was served by local `data/gacha_rules.json` random weights and granted motive 12036003 (20166/10206/10217/10721 at 1803255), not character 1004. Official gacha capture `captures/mitm-1797997335-1.timeline.json` t=817393 first single pull on pool 1001 grants item `11041004` (`is_new=true`) with extra `21100003 x3`; 10206/10217/10721 follow immediately. Therefore the official first single beginner pull is the tutorial guarantee for character 1004. Our gacha implementation was missing that guarantee, so the existing legitimate pull could never satisfy the authored ownership wait and task 11002 never advanced.

The earlier fix `bbd1671` correctly added 10206 presentation and post-pull server-wait evaluation, but could not complete the wait when the pull failed to grant the guaranteed character.

## Fix

1. `systems_gacha.rs`: first single pull on pool 1001 (`!is_mult`, `!first_single_done`, `total_draws == 0`) deterministically grants item 11041004 (character 1004) with the normal character extra rule (21100003 x3).
2. `progression.rs`: one-time reconciliation for legacy accounts whose first single pool-1001 pull was already consumed (`first_single_done && total_draws >= 1`) but did not receive 1004: grants character 1004 and `21100003 x3`, saves roster/bag/state, and sets `tutorial_gacha_reconciled`. It never grants the reward twice and never touches accounts already owning 1004.
3. On next normal login, the existing server-wait finalizer completes `1100206101`, finishes task 11002, grants authored reward 600002 (money 1 +40000 etc.), and activates successor 11003/99971.

## Verification (automated, on isolated checkpoint clone)

`tools/capture/test_tester5_reconciliation.py` uses the protected checkpoint clone in scratch data:
- before: task 11002/72, roster without 1004;
- after first login: roster adds 1004, task 11003/0, `task_finish_claimed` adds 11002, wallet money1 44820 -> 84820 (+40000), frames include 11002 FINISH, `tutorial_gacha_reconciled=true`;
- second login: wallet and finish ledger unchanged (idempotent).

`test_revelation_lifecycle.py` updated to assert the first single pull on pool 1001 grants 1004 and completes tutorial 11002 with finish ledger; PASS.

Real-client verification is still required. The protected tester5 account is prepared through the same normal-login reconciliation after deployment.

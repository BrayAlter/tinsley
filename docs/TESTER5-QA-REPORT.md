# Tester5 full Alpha QA — investigation, fixes and final report

## 1. Session preservation and capture integrity

- Tested build: deployed `6e93c1d` (resource configuration restored; PS/recorder two-process layout).
- Preserved read-only bundle: `recordings/backups/qa/tester5_20261226-0414/` — 117 files with SHA-256 manifest: tester5 state, recorder logs/captures, app/data/gate logs, server/recorder logs, PS client logs, QA instruction.
- Protected checkpoints: `data/checkpoints/tester5_post_qa_20261226/` (pre-reconciliation, 18 files) and `data/checkpoints/tester5_post_reconcile_20261226/` (post-reconciliation, 18 files + manifest). Tester1–4 checkpoints untouched.
- Session attribution correction: `mitm-1798253986-1.log` (02:59:46–03:06:39 UTC) is a tester4 login and is excluded from tester5 QA findings. Tester5 sessions are `mitm-1798254435-2.log` (03:07:15–03:51:43 UTC, fresh role <ROLE_ID_REDACTED>) and `mitm-1798257134-3.log` (03:52:14–04:14:10 UTC, reconnect).
- Tester5 capture totals: 2 connections, 5,482 application events (2,386 c2s, 3,096 s2c), 323 distinct commands. Non-JSON lines are recorder header and UDP annotation lines; no malformed JSON app record was found. The QA checklist file referenced in the instruction was not present in the attachment directory (only the instruction text); failure-by-failure mapping relies on the user's summary counts (229 total, 126 PASS, 22 FAIL, 73 SKIP, 8 PENDING) and the recording analysis.

## 2. Reconstructed tester5 timeline (UTC)

- 03:07:15 fresh login, role <ROLE_ID_REDACTED>, wallet 0, roster `[1002]`, start 900001001001 → prologue/world 205001001001; tutorial/prologue progression, collection/chest interactions, first story progression, several open-world battles with 20025 victory updates.
- 03:37:07 Revelation UI opened; first single pull on pool 1001 at 03:37:18 consumed 21100001 x1 and returned a motive (12036003) instead of tutorial character 1004; later pulls on 4001, 2001, 3001; constellation activation 22802 at 03:48:17; battle type=2 patrol kill 11120305 at 03:56:57 registered 21502 + cooldown.
- 03:51:43 reconnect; 03:52:14 second session resumes task 11002 at step 11002061; chests/collections/puzzles/wind-road requests continue; Partner Debut trial battle type=5 field=250401501 play=310001 attempted at 04:07:19; capture ends 04:14:10.
- Final QA state: team level 6, exp 140, wallet1 44820, roster `[1001,1006,1011,1503,1016,1009,1010,1008]` (no 1004), main task 11002 step_idx 72 (11002061), gacha used 1001/2001/3001/4001; patrol kill persisted.

## 3. QA findings grouped by actual root cause

1. **Revelation tutorial progression blocker (P0, confirmed, fixed).** Step 11002061 requires server wait type 3 for item 11041004 → character 1004; the legitimate first single pool-1001 pull should guarantee 11041004 (official capture 1797997335 t=817393, extra 21100003 x3). Our missing guarantee meant the existing pull could not satisfy the wait. Fixed in `1db1007`; all dependent progress blocked by this is expected to unblock naturally.
2. **Gacha banner availability (P1, confirmed, fixed).** Official 10723 lists only 1001/1002/2001/3001/4001; before first 1001 pull 1001 is open and the other four locked; after it all five unlock; capped 4001 disappears at 50 draws. Our server listed phantom 2002/3002, kept 1002 locked, and lacked tutorial gating. Fixed in `fac6319` and automated-tested.
3. **Open-world battle rewards (P1, confirmed missing path, eligibility unresolved).** `CS_LEAVE_BATTLE` victory only emits 20025, patrol kill 21502/cooldown and collection unlock; no item/EXP/currency grant paths exist for any tested battle. Authored per-monster reward/drop eligibility was not established; do not fabricate drops.
4. **Exploration/expose/region counters (P1, partial/unresolved).** Subregion discovery works (21204/21205, discovered_subregions persisted); 21201 is derived from discovered subregions; 20019→20020 and 20023→20024 were empty in sampled boot; expose increments only on battle victory and no verified link exists for chests/collections/patrols into region progress. Wind-road requests present but unlock parity not completed.
5. **Compose/material conversion (P1, insufficient evidence).** No compose/recipe handler exists; tester5 never sent 22500/22501, 22510/22511 or 20156/20157. Localization suggests player-facing Craft UI, but exact recipe/request/response is absent from this capture; no speculative conversion implemented.
6. **Gacha history and pity (P1, partial).** Pity counters are already present in 10721/10723 fields 10/11/12/17 and localization strings exist; no pull-history request appears in tester5 or official captures. History UI/backing remains unimplemented/unverified; banner display gating is fixed.
7. **Achievement popup timing / constellation red dot (P2, unresolved evidence gap).** Achievement claims and completed state verified; 20454 timing not decoded to a fix. Constellation activation works; red-point 10740/10742/10744 traffic exists; no verified constellation red-dot emission rule was established.
8. **Partner Debut trial (P1, evidence-gated).** Trial UI/name verified; temp-team 23302/23303 and battle type=5 field=250401501 play=310001 recorded; server cloned battle row 42010 from sibling 42001 because exact enemy row is unrecovered. No fabricated enemies.
9. **Wallborne Maze (P1, evidence-gated).** Board reset/normalization ran; `maze_claimed {"102050":[12010]}`; puzzle interactions recorded but exact movable-ball/child initialization and reward lifecycle remains incomplete.
10. **Dependent/blocked/skip items.** Features behind task 11003 and later story progression were not reachable because of the P0 blocker; skipped cases are not failed implementations. Persistence checklist passes for untested systems are not treated as proof.

## 4. Implemented fixes and evidence

- `systems_gacha.rs`: deterministic first single pool-1001 tutorial guarantee (11041004), extra rule; official repertoire banner list/gating/cap behavior; locked-pool rejection.
- `progression.rs`: idempotent legacy reconciliation for accounts with `first_single_done && total_draws >= 1` and without character 1004; grants character 1004 + 21100003 x3 once, saves state/roster/bag, flag `tutorial_gacha_reconciled`.
- `tools/capture/test_revelation_lifecycle.py`: fresh first-single assertion + exact pre/post 10723 pool state assertions.
- `tools/capture/test_tester5_reconciliation.py`: isolated checkpoint clone first-login and reconnect assertions.
- `tools/capture/deploy_private.py`: standardized private deployment config/data/resource/preflight workflow.
- Docs: `TESTER5-QA-REVELATION-FIX.md`, `TESTER5-QA-SECONDARY-ANALYSIS.md`, `TESTER5-GAMEPLAY-TERMINOLOGY.md`.

## 5. Automated verification and deployment

- Rust tests: 112 passed, 0 failed.
- Deployed-build tests: `test_revelation_lifecycle.py` PASS; `test_tester5_reconciliation.py` PASS; `test_patrol_monsters.py` PASS.
- `deploy_private.py --check`: `CONFIG PASS: manifest ver=1.0.1.16 files=1881 local=1881 backup=1881 datasets=16`; `RUNTIME PASS: RESOURCE CHECK PASS ... cache_removed=true missing_probe=404; PRESTART PASS; listeners=41000,40000,8080,18080`.
- Deployed code commit for this report: `fac6319` (includes `1db1007` Revelation guarantee). Resource configuration and private-client package backup preserved; official client installation untouched.
- Existing-account reconciliation applied to live tester5 through a normal login replay after clone validation (no reset, no forced task completion): before task 11002/72, roster without 1004, wallet1 44820; after task 11003/0, roster adds 1004, wallet1 84820 (+40000 reward 600002), `task_finish_claimed` adds 11002, side successor 99971 activated; reconnect unchanged. Real-client verification of the next tester5 session is still required.

## 6. Model usage

- Primary orchestration and implementation: DeepSeek.
- DeepSeek secondary QA worker: 60 API calls, reached iteration cap before writing its own file; findings recovered and verified into `docs/TESTER5-QA-SECONDARY-ANALYSIS.md`.
- Astra delegations used this session: 0 (authorized maximum 1; not needed for the resolved Revelation root cause).
- No official account access or official service interaction.

## 7. Gameplay terminology

See `docs/TESTER5-GAMEPLAY-TERMINOLOGY.md`. Verified examples: Revelation / Revelations, Standard Repertoire, Limited-Time Repertoire, Standard Monologue, Limited-Time Monologue, Urban Recollections, Expose, High Peers, Partner Debut, Wallborne Maze, Motive, Talent, Simulation, Craft (candidate mapping), Mind Shard Exchange. Constellation and Wind Road have no verified localization string yet and must remain labeled unverified in QA.

## 8. Continuation checklist (verified in-game terminology)

1. Log in to tester5 and confirm the current objective is the next story step (task 11003) with task 11002 complete; do not replay the prologue.
2. Open Revelation and confirm the five repertoire banners (1001/1002/2001/3001/4001) are available after the tutorial pull and no phantom locked banners appear.
3. Confirm character 1004 and extra item 21100003 x3 are present, with 600002 reward reflected (money +40000 etc.).
4. Test one battle in the open world using Expose; record whether any rewards/popups appear (eligibility investigation ongoing).
5. Check Urban Recollections, High Peers subregion discovery, Partner Debut and Wallborne Maze interactions; note exact UI text/behavior for still-gated mechanics.
6. Reconnect after each save-sensitive step and confirm no duplicate rewards or lost state.

## 9. Remaining evidence gaps

Battle reward eligibility/drop tables; expose/region percentage formulas; Compose request/recipes (need targeted capture); gacha pull-history interface (no protocol path observed); achievement popup timing; constellation red-dot emission; Partner Debut enemy row 42010; Wallborne movable-ball/child state; real-client verification of tester5 continuation, 90% world-entry fix and Revelation banners.

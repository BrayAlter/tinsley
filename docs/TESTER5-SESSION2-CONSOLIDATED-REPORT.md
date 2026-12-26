# Tester5 QA Sessions 1+2 — consolidated development report

Deployed code commit: `e9abcce` (previous verified fixes `1db1007`, `fac6319`, `6e93c1d`). Branch `feature/official-gameplay-systems`, pushed to origin. Docs: `0f2e904`, this report commit following.

## Evidence and preservation
- Session 1 bundle: `recordings/backups/qa/tester5_20261226-0414/` (117 files, build `6e93c1d`); Session 2 bundle: `recordings/backups/qa/tester5_session2_20261226/` (152 files, build `fac6319`), SHA-256 manifests, client/server/recorder/HTTP logs, state.
- QA reports saved at `docs/TESTER5-QA-REPORTS-SESSIONS-1-2.md`; capture attribution corrected (`mitm-1798253986-1.log` is tester4, excluded). Tester5 Session 1: 5,482 app events over 2 connections; Session 2: 3,586 app events over 2 connections (`1798262129` 05:15:29-05:48:21 UTC; `1798264133` 05:48:53-06:00:21 UTC), no malformed JSON app records.
- Checkpoints: `tester5_post_qa_20261226`, `tester5_post_reconcile_20261226`, `tester5_post_session2_20261226`, `tester5_post_poi_bootstrap_20261226`; tester1–4 untouched.

## QA disposition (raw 41 FAIL not 41 unique bugs)
| ID | Root cause / evidence | Status |
|---|---|---|
| QA-001 Revelation tutorial | missing first single pool-1001 guarantee for 11041004/character 1004 | Resolved, real-client verified Session 2 |
| QA-002 Revelation banners | phantom pools/gating mismatch vs official 10723 | Resolved `fac6319`, real-client verified |
| QA-003 Side quests/reputation | fresh official capture starts POI listeners 1001/9006; successor closure lacked seeds; type-5 accept cond wrongly required task 1; condition reports don't auto-start offers | Partially implemented: POI bootstrap + type5 fixed/tested; auto-start of condition offers remains open; tester5 live has 1001/9006, not force-completed |
| QA-004 Dungeon enemies | missing fight rows 37001 (203031) and 1106 (320000); removed unrelated sibling cloning; added exact rows 31001/31002/31004/42010/37001 | 203031/Partner rows fixed/tested; 1106 remains evidence-gated (no exact row) |
| QA-005 Partner Debut | 3 missing attr rows + 42010 substitution; exact rows recovered from official capture | Fixed/tested; real-client pending |
| QA-006 Grab | client-side physics (`StartGrab/Grab/Throw`) evidence; no Grab packet/object ID found; player hypothesis unconfirmed | Evidence-gated; targeted capture defined |
| QA-007 Wallborne Maze | 102050 is medium chest 5002, not verified Maze board; movable-ball dependency unproven | Evidence-gated; no fabricated ball |
| QA-008 Collection reconnect | reset flag derived from CollectionCategory field 23; gateway category/radar fallback reset 201/202 chests; 108003 reset while reward retained; 408001 reported destroyed but retry visual path separate | Server reset fixed/tested (reset only refresh 1003); existing lost parents/live visuals and 408001 require clone recovery/real-client check |
| QA-009/010 Exploration/Expose | subregion discovery persists; 21201 only discovered subregions; 20020/20024 empty; expose only victory; formulas unverified | Evidence-gated; no fabricated percentages |
| QA-011 Urban Recollections | objects not located/interacted; player-facing name verified | Needs targeted discovery evidence |
| QA-012 Battle rewards | leave-battle victory emits 20025/21502 but no reward grant path; eligibility not established | Confirmed gap, reward rules evidence-gated |
| QA-013 Craft/material conversion | no compose handler; no conversion request in captures | Evidence-gated; targeted capture needed |
| QA-014 Gacha history/pity | pity fields present; no history request observed | History unimplemented; UI unverified |
| QA-015 Achievement popup timing | claims/state work; 20454 timing not decoded | Open |
| QA-016 Constellation red dot | activation works; red-dot emission rule unverified | Open |
| QA-017 Coffee rewards/stages | gameplay verified; rewards/stages pending | Not confirmed broken; evidence-gated |
| QA-018 Reconciliation integrity | one-time grant/flag; Motive 12036003 retained intentionally; no clawback; idempotent on reconnect; crash atomicity not fault-injected | Reviewed; partial (fault-injection open) |

## Implemented fixes this pass
- `gateway.rs` `ensure_root_side_tasks`: ensure only evidence-backed initial POI listeners `1001,9006`; successor closure otherwise unchanged; reconnect idempotent.
- `progression.rs` type-5 `["1",task_id]` condition fix.
- `data/battle_attributes.json`: exact decrypted official rows `31001,31002,31004,42010,37001` appended (23 total); removed sibling clone fallback and refuse partial response. `1106` absent, refuses honestly.
- Collection: `gen_collection_positions.py` reset only refresh config 1003; `gateway.rs` no category/radar fallback; `data/collection.json` reset flags updated (10 meta entries).
- Earlier fixes retained: battle row placeholder 21504, resource saved-dir/cache guard, startup 16-dataset validation, deployment workflow, Revelation guarantee/reconciliation, banner gating.

## Verification
- Rust tests 112/112. Deployed tests: test_poi_bootstrap, test_dungeon_enemy_rows, test_partner_debut, test_wallborne_maze, test_side_tasks, test_revelation_lifecycle, test_integrated_gameplay all PASS.
- Deployment: CONFIG PASS (manifest 1.0.1.16, 1881/1881 files, backup 1881, 16 datasets), RESOURCE CHECK PASS (cache_removed=true, missing_probe=404), PRESTART PASS, listeners 41000/40000/8080/18080. Official client untouched; package backup preserved.
- Live tester5 reconciliation (normal login replay after clone validation): task 41012 unchanged (finished ledger as before), wallet 65210 unchanged, team 14/0 unchanged, side tasks gained exactly `1001` and `9006`; reconnect idempotent. Do not repeat prologue. Tester4 not modified; clone assessment available.

## Model usage
Primary orchestration/implementation DeepSeek. Two Astra High delegations this session: progression specialist (34 API calls, `docs/ASTRA-PROGRESSION-SIDEQUESTS.md`) and dungeon/world-object specialist (45 API calls, `docs/ASTRA-DUNGEON-WORLD-OBJECTS.md`), both used. Earlier DeepSeek secondary worker (60 calls) report recovered in `docs/TESTER5-QA-SECONDARY-ANALYSIS.md`. No official account/service access.

## Player continuation checklist
1. Log in tester5; do not repeat prologue. Confirm current main objective remains task 41012's continuation state and that side quest availability improved: travel to High Peers `100001001001` (Wind-road/savepoint teleport) to trigger the initial POI listener `9006`; completing it should activate authored side quests and allow natural reputation gain toward level 16 (task 99988).
2. Check the next side quest list under verified names; report any missing successor or reputation gate.
3. Re-test Partner Debut trial: legitimate enemies should now receive all seven attribute rows; report entry/battle behavior.
4. Re-test the ordinary dungeon/Simulation encounter; if the 320000 enemy still fails, capture it for missing fight row 1106 (known gap).
5. Open treasure chest `108003` and nearby pickup `408001` before/after reconnect: normal chest should stay completed, not reappear; report pickup visual if still retrying.
6. Test Urban Recollections (High Peers exploration) and note exact location/name; test Expose rewards and Craft conversion with observed menu names and report exact interaction.
7. Log out/reconnect and confirm no duplicate rewards or lost state.

Remaining gaps: missing fight row 1106, Grab/Maze dynamic-object evidence, 408001 visual retry, exploration/expose formulas, Urban Recollections discovery, battle reward eligibility, Craft conversion, gacha history, achievement timing, constellation red dot, reconciliation crash fault-injection, and real-client verification of all new fixes.

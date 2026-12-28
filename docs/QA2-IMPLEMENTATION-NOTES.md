# Tester5 QA Session 2 — implemented fixes and verification

## Implemented in this pass

1. **Initial POI bootstrap (P0 side quests).** `gateway.rs` `ensure_root_side_tasks` now ensures the two evidence-backed initial POI listeners `1001` and `9006` from the fresh official capture (`captures/mitm-1797929621-1.timeline.json` 10301 at t=65819) without activating any other root. Successor closure still activates only direct `next` tasks of finished tasks.
   - Fresh/legacy clone check: `test_poi_bootstrap.py` on tester5_post_session2 clone adds only `1001,9006`; completing `9006` via legitimate `10303` after travel to `100001001001` activates its 19 direct successors (24 total with existing four), leaves `9007` dormant, and is reconnect-idempotent.
   - Live tester5 reconciliation via normal login replay (backup `tester5_post_session2_20261226`): task 41012 unchanged, wallet/team/finish ledger unchanged, side tasks gained exactly `1001` and `9006`; reconnect unchanged. `9006` was not force-completed.
2. **TaskAcceptCond type 5 correction.** Authored `["1","<task id>"]` rows now treat the first value as the task-type marker and require the second task id, not fictional task `1`.
3. **Dungeon/Partner Debut enemy rows.** Extracted and decrypted five exact official `20909` rows (role <ROLE_ID_REDACTED>, world 976): `31001`, `31002`, `31004`, `42010` from official capture `mitm-1797997335-1.timeline.json` t=2568874 and `37001` from recovered official recording t=763737; appended to `data/battle_attributes.json` (23 rows total, backup `.bak_rows`). Removed numeric sibling cloning and refuse incomplete responses.
   - `test_dungeon_enemy_rows.py`: Partner Debut key returns exactly all seven requested attr ids with payloads; 203031 returns 37001; missing 1106 returns error with no fabricated rows.
   - Remaining evidence gap: `1106` (ordinary dungeon 320000 / stage field 25001013) has no exact authorized row in local/official captures; dungeon 320000 remains unresolved without a targeted official capture.
4. **Collection/chest reconnect reset.** `collection_meta.reset` was wrongly derived from `CollectionCategory` field 23; generator now marks only observed refresh config `1003`; `gateway.rs` no longer falls back to category/radar. This stops normal chests 107002 (template 201), 108003 (template 202), 102050 from being reset on reconnect; existing lost-parent data in tester5 still needs separate visual verification/recovery.
   - Updated `test_wallborne_maze.py` from forced-reset assumptions to persistence assertions: completed board 102050 restores status 3, no 20104 reset, no respawn, no duplicate pay.
5. **Earlier verified commits retained:** Revelation first-single guarantee + legacy reconciliation (`1db1007`), official repertoire banner gating (`fac6319`), resource/deployment guard (`6e93c1d`).

## Verification

- Rust tests: 112 passed / 0 failed.
- Deployed-build tests: `test_poi_bootstrap.py` PASS; `test_dungeon_enemy_rows.py` PASS; `test_partner_debut.py` PASS; `test_wallborne_maze.py` PASS; `test_side_tasks.py` PASS; `test_revelation_lifecycle.py` PASS; `test_integrated_gameplay.py` PASS.
- Deployment: `deploy_private.py --start` CONFIG PASS, RESOURCE CHECK PASS, PRESTART PASS; listeners 41000/40000/8080/18080.

## Not implemented / evidence-gated (do not claim resolved)

- Dungeon 320000 missing fight row `1106`; breakthrough encounter rows absent; exact wave lifecycle/dungeon rewards remain evidence-gated.
- Grab mechanism: client-side physics evidence found; no verified server Grab packet/protocol or movable Maze object ID; targeted capture required.
- Wallborne Maze: 102050 is a medium chest, not a verified Maze board; missing movable-ball dependency remains open.
- Collection pickup 408001 visual retry path (server reported destroyed status 3) needs separate client/video capture.
- Exploration/Expose/region formulas, Urban Recollections access, open-world battle reward eligibility, Craft/material conversion recipes, gacha pull history UI, achievement popup timing, constellation red dot remain open or evidence-gated.
- Partner Debut/320000 real-client re-verification pending; tester5 continuation real-client verification pending.

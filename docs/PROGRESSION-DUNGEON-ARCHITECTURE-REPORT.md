# Tinsley build 3d47079 — progression and dungeon architecture report

Deployed code commit: final commit on `feature/official-gameplay-systems` (see git log; code changes are gift daily mission event, house-count Phase Plan event, exact official fight rows in runtime data; docs commit follows). Branch pushed to origin. Official client untouched.

## Evidence and preservation
- Bundle `recordings/backups/qa/tester5_build3d47079_recheck_20261226/` (156 entries, SHA-256 manifest); latest log `logs/mitm-1798274410-1.log`: 4,757 events, 08:40:10–09:01:27 UTC; server log connection #41; client log registered `1_22125` and `1_99988`, panel pause/load evidence, no Lua decode errors. Checkpoint `tester5_post_build3d47079_recheck_20261226`. Tested build `3d47079`; exe SHA-256 `fc1f01c20ad6eadd2bb05cd3f08cf7ade4ff5f27cc436095f450a3eecd14be7f`. QA instruction saved `docs/TESTER5-BUILD3D47079-RECHECK.md`.
- End tester5 state: team level 14, 210 EXP, accepted [22125], 21 unlock notifications, 263 parallel entries + 28 additional completions; map 100001001001.

## Progression architecture
- Astra Specialist 1 launched once; provider returned HTTP 429 after it had written `docs/ASTRA-PROGRESSION-ARCHITECTURE-AUDIT.md`. Findings were preserved and validated; no retry and no Specialist 2 launched.
- All Commissions is built from unfinished **QuestMain (wire type 1)** tasks, filtered by `s_Common_TaskPanel`: requires `C_TaskTaskUITable` row, `hide_inpanel` false, not Hunt task, and `IsTaskInThisMap` for the current world; groups by UI task_type/task_setid. POI tasks are a separate branch using only the active POI task with a step target; raw POI listeners are not displayed.
- Tester5 processing contains five type-1 tasks: `111002`, `22125`, `99971`, `99972`, `99988`. Client C_TaskTaskUITable show only `99988` passes the hidden filter and renders (category 1 Major Cases, set 14 Burned to Cinders). `22125` is hidden by authored client table (`hide_inpanel=1`, UI category 3 Private Requests, name "Where's Kaboom?"); `111002`, `99971`, `99972` also hidden. Therefore activating `22125` cannot and should not produce a visible quest; never unhide or switch wire type. The visible side quests at this state are `31004` Spinotrode-Obsessed Man and `31025` Prey or Predator (unaccepted position offers) plus completed `41014` City Exploration; official O shows them, tester5 never sent `10316` for them. The real missing transition was at offer acceptance: no `10311/10316` occurred; our previous 10316 handler now supports them, but the player must approach the authored position markers or use the task-accept UI; server should not force activation.
- City Roaming, Phase Plan, Detective's Gauntlet are real progression systems, not standalone hidden task names:
  - City Roaming = Daily Activities (`P_DailyMissionTable`, 10 missions; steps thresholds 20/40/60/80/100; each threshold reward includes `770004=300` EXP). Official path reached level 16 via City Roaming thresholds and Phase Plan, not by checking optional 99988 objectives.
  - Phase Plan = `P_NewbieTable` stages; stage 103 requires two property investments (`GES_AddHouseAny`, subtype 29), `10850-10856`; official purchases via 20503 advanced 10852 to 2 and claimed 800 EXP.
  - Detective's Gauntlet = unlocked tab/system (feature 29 system 109) with combat approaches; it is not a task-list category.
- Raise Reputation task 99988: only necessary action is server target 6 param 16 (Reputation Lv16); three optional actions are recommendation objectives (City Roaming, Phase Plan, Detective's Gauntlet), not mandatory. Official O crossed 16 before completing optional objectives.
- Previous fix failures: `22125` hidden; offers need client 10316; daily/gift inputs and Phase Plan house event were missing. Also 10301 finished list typed POIQuest ids as type1; not fixed yet (protocol fidelity).

## Implemented changes
- `systems_world.rs` affinity gift success now records daily event subtype 124 (gift mission). Verified by added assertion in `test_affinity_per_level.py`: DAILY query 21151 shows mission 4 progress 1 after a gift.
- `gateway.rs` EventCtx now carries owned house count; `event_progress` handles subtype 29 (`GES_AddHouseAny`), so Phase Plan stage 103 advances when properties are purchased via existing 20502/house_buy.
- Exact official battle rows `31003`, `31005`, `31010`, `43001` added from recovered official recording (total 28 exact rows); dataset `.bak_s4` preserved.
- Retained earlier acceptance lifecycle, unlock frames, 41012 filter, 10401 shop id echo, collection reset fixes.

## Dungeon architecture
- Latest reported dungeon: 206061, `20202` at 616570, `20908` key 32 type9 attrs `[34003,34002,34001]` returned result 1; client logged ExpectedCount 0, then failed attr lookup for 34003/34002 in wave 1. Also 11410901 key33 attr `[102]` failed. Earlier field preloads 11410704 (43001) and 11410402 (31003/31001/31005/31010) are now covered by the four added exact rows. 33 20908/20909 pairs: 25 success, 8 fail (keys16,19,22,26,27,29,32,33).
- Root cause: exact fight-row snapshots incomplete for 34001/34002/34003 and 102; no authored fight base table in local extraction; 20908 fails closed but client starts empty field on error. Missing authored tables include `c_repeatabledungeonsbattletable` (BattleID 91213902 -> battlefield 200101006), `c_tmpdungeonsmonstertable`, `p_dungeonstypetable`, `c_fixedattributetable`, source repeatable tables. Attribute derivation via scale/growth tables unproven; no formula invented.
- Full report `docs/DEEPSEEK-DUNGEON-ENCOUNTER-ARCHITECTURE-AUDIT.md`. Specialist 2 is NOT required for current fixes; evidence-gated handoff prepared `docs/ASTRA-DUNGEON-SPECIALIST-HANDOFF.md`.

## Regressions / verification
- Rust tests: 112 passed, 0 failed.
- New/updated: `test_dungeon_enemy_rows.py` PASS (Partner/37001/11110403/11410402/11410704 rows; 1106/206061/11410901 refuse without clone); `test_affinity_per_level.py` PASS including daily gift mission 4; deployed suite also `test_accept_lifecycle`, `test_s3_regressions`, `test_poi_bootstrap`, `test_partner_debut`, `test_wallborne_maze`, `test_revelation_lifecycle` all PASS.
- Deployment: `CONFIG PASS` manifest 1.0.1.16 files 1881 local/backup 1881 datasets 16; `RESOURCE CHECK PASS` cache_removed=true missing_probe=404; `PRESTART PASS`; listeners 41000,40000,8080,18080.
- Attribution labels: implemented + automated verified: gift daily event, house Phase Plan event, four exact rows; awaiting real-client verification: all; evidence-gated: 34001-34003/102 rows, authored table extraction, City Roaming remaining missions/Free Time/Vitality, Phase Plan property purchase verification.

## Player continuation checklist
1. Log in tester5 and gift any character once (Inventory/Character gift), then open Agenda > City Roaming and claim the 40-Step reward tier; this should grant EXP toward level 16. Buy two properties if the property system allows and claim Phase Plan stage 103 reward.
2. Approach the world markers for "Spinotrode-Obsessed Man" or "Prey or Predator" (or accept via task marker) so the client sends the accept update; they should appear in All Commissions after acceptance. `Where's Kaboom?` is intentionally hidden by client data and should not be expected in the journal.
3. City/ordinary dungeon `206061` and task battle `11410901` still lack exact fight rows `34001/34002/34003/102` and remain evidence-gated; do not retest as empty-enemy checks expecting a fix. Other field encounters using 31003/31005/31010/43001 should now load.
4. Keep recording; no need to repeat Partner Debut, completed chests, or Revelation.

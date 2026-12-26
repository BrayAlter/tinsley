# Detective Talents, progression, resources and dungeon report — build e2ec9d3 session

Deployed code/docs commit: final commit on `feature/official-gameplay-systems` (see git log following commit message "talents/progression: repair parallel reward/unlock lifecycle, vehicle state, live progression events and daily hooks"). Branch pushed to origin. Official client untouched.

## Evidence and preservation
- Bundle `recordings/backups/qa/tester5_build_e2ec9d3_20261226/` (37 files at preservation, SHA-256 manifest); checkpoint `tester5_post_build_e2ec9d3_20261226`; QA report `docs/TESTER5-QA-BUILD-E2EC9D3.md`. Later checkpoint `tester5_post_talent_reconcile_20261226` after verified recovery.
- Tested build `e2ec9d3`, exe SHA-256 `972a2893983666afda10d17894e659060bbb6929abce623c65f8be23a4db0d9f`. Tester5 not reset. Progression provenance recorded in manifests: level 16 reached via repeated Combat Training claims while Vitality restriction was absent; rewards preserved.
- Recorder sessions B/A: `mitm-1798284071-2.log` (#42, 1,757 events) and `mitm-1798284545-3.log` (#43, 1,542 events); attack/roster/timeline reconstructed in specialist reports.

## Detective Talents
- Actual system is **Exploration Ability / World Skill Tree**, not Character Talents (10500) and not Wanted Poster Membership Privileges (22700). UI `c_UMG_ExplorationAbility_Main` reads C_AbilityDataTable (8 cards) and gates each card with `IsFeatureUnlocked(Config.UnlockID)`.
- Cards/features: 1 Silver-Kinesis=56, 2 Inspect=57, 3 Equestrian Skills=58, 4 Unlocking=59, 5 Stealth Mode=60, 6 Stealth Strike=61, 7 Discernment=62, 8 Revealer Light=63.
- **Equestrian Skills** needs feature 58, authored condition GlobalEvent subtype 5 finish step `11009005` (Crime task 11009 step after action `1100900500`). That action is server type 1 and grants item `22100001` Bridle Set ×1. First divergence: parallel-task branch computed `progressed` *after* `on_action_update` cleared progress, so the reward was skipped; and `UnlockFacts` only inspected the main cursor, never parallel tasks; feature 58 was never emitted.
- Implemented reusable fixes: (1) parallel transition records progress/step/finish change before clear and grants type-1 rewards; (2) `UnlockFacts::extend_parallel` includes active parallel tasks, completed tasks and their step order; (3) unlock facts include attained world-skill level row IDs (subtype 129); (4) login/action/23972 replies dispatch full unlock snapshots via 10912/10913; (5) side wait sweep runs after parallel action advancement; (6) generic parallel reward recovery at login grants missed mandatory type-1 rewards once (e.g. 1100900500).
- Node unlock: World Skill Tree tree 2 / node 1001 — "On The Bit" costs one Bridle Set (`10011` level row). Server handler 23972 already validates prerequisites and item debit; 23973 now triggers feature diff. Feature 50 (Ride) requires subtype 129 row `10011`, unlocked automatically after purchase.
- Vehicle: 24320 stub returned empty; client marks vehicle data not ready without positive equipped UID. Implemented default authored vehicle 1001, skin 201001001, stable per-role UID `1000001001`, owned+equipped consistent, in 24321.
- Remaining: full multi-node cost/relation semantics (Astra report documents relation-any exception for node 1008 and later costs/conditions; our handler still enforces all predecessors and has not implemented NodeUnlockCondition/CostCoin/CostPoints); guide 10605/30018 callbacks and other cards 59-61 remain incomplete. Equestrian skills other than Mounted Flight require their own authored nodes.

## Real-time progression
- On e2ec9d3, live allowlist at gateway line 4251 only covered 23005/22306/10702/10712/10772; 22600 business reward and 21154 daily reward did not invoke main/side wait settlement. Tester5 crossed level 16 during the second of two reward grants in a Combat Training business claim; task 99988 stayed pending until login reconstruction.
- Implemented: expanded live progression evaluation to `21152`, `21154`, `20204`, `22600` (plus existing commands) so main wait finalizer and side waits run in the same reply burst; generic unlock dispatch for all progression replies; side waits after parallel actions.
- Test `test_live_rep_gate.py` PASS: clone at level 15/600 with active 99988, gift + daily 40-step claim crosses level 16 live, completes 99988 and activates 11004/11009 without relog; reconnect idempotent. Test does not require relog.
- Notification consistency: unlock diff now runs after all progress replies and side actions; full snapshot semantics for 10912 still sends only changed condition IDs in our helper (Astra notes client replaces conditions missing from 10912; future fix should send full set).

## Natural side quests
- 22125 remains intentionally hidden by client C_TaskTaskUITable and must stay hidden; prior fixes preserved. Side offers 31004/31025 remain authored world position offers requiring the client's 10316 acceptance condition; acceptance lifecycle handler and 10316 full sequence remain verified. No forced activation or marker synthesis added; no new evidence in this session changes marker availability beyond what is already in `ASTRA-PROGRESSION-ARCHITECTURE-AUDIT.md`.

## Dungeon architecture
- Combat Training I is dungeon `201011`, battle `11411101`, field `100103001`; three runs in QA succeeded. Request attrs `[32001,32003]` (monster template 32002 has authored FightAttribute override 32001). All three claims were double rewards (base + extra) against authored Vitality cost **60 per claim** (type 11/14 base 30, MultiReward 2, Multi option method 1); second grant of claim 3 triggered level 16. This was a resource defect, not proof of correct economy; tester5 state preserved.
- Failing encounters: 206061 (attrs 34001/34002/34003), 11410901 (attr 102), 320000 (attr 1106) remain missing exact rows. 28 rows installed; specialist recovered **13 additional exact official candidates** (40 unique) from official O log with hashes/provenance in `docs/ASTRA-DUNGEON-DATA-EXTRACTION-AUDIT.md`, not yet promoted into `data/battle_attributes.json`. Two locally missing IDs (35007,36004,30001,30003,32003,32004,100011) have IDs in official O; several local rows intentionally omit field 1; any promotion must preserve source version and field presence.
- Specialist recovered missing authored tables (including c_repeatabledungeonsbattletable, c_tmpdungeonsmonstertable, p_dungeonstypetable, c_fixedattributetable, battlefield rewards) and native DataTables (DT_BattleMonster/Instance/SpawnDevice/BattleArea) using a corrected nested-protobuf parser; Combat Training confirmed, 206061/11410901/320000 configs reconstructed. Scaling validated on 51/51 official and 28/28 QA snapshots for known bases; no verified production base-stat generator; sibling cloning remains forbidden.
- Deferred handoff not requested again. Specialist 1 hit iteration cap after writing report; Specialist 2 hit HTTP 429 after writing report; no retry and no further Astra delegation.

## City Roaming / Phase Plan / Gauntlet
- City Roaming = daily missions (10): login subtype21 works (always satisfied); gift subtype124 now recorded on success and verified; gatherables subtype25 recorded on collection child pickup; consumables subtype26 recorded on successful consumable use; stocks subtype113 recorded on business reward claim. Still missing: Vitality spending (22), Ultimate uses (167), Hilbert Hotel clears (28), Free Time spending (114), Expose defeats (10); those remain partial/unsupported.
- Daily rewards thresholds 20/40/60/80/100; claim-once; 21152 mission claim and 21154 tier claim; reset via day_key; verified gift/daily reward path in live gate test.
- Phase Plan: subtype29 house ownership added earlier, persists; property purchases through existing 20502 path advance stage 103; not forced.
- Detective's Gauntlet: tab/system unlocked; standalone encounter content still uses dungeon/row evidence.

## Vitality / Free Time / reward integrity
- Verified identities: Vitality item 770003; Reactor Crystal 770002; Free Time localized only, numeric id still not verified. Authored Vitality cost for Combat Training/Experimentum Albi is 30 per base claim and 60 with Multi option; server still does not enforce Vitality balance/cap/regen because exact capacity/regen/overflow remain unverified. Business rewards method 1 currently pays both base and extra lists; official evidence confirms both fields appear, but cost enforcement is absent. Free Time consumption in coffee_claim remains unimplemented; no invented values.
- Tester5 preserved; no clawback of double rewards or reputation; checkpoint metadata documents anomaly.

## Other backlog
- Puzzle P-key/reset, unfinished-object restoration, Reactor Crystal exchange real-client verification, Exploration/Expose, Urban Recollections, open-world rewards, Craft, gacha history, achievement timing, constellation red dot, Revelation crash safety remain open/evidence-gated as previously documented; no new evidence changed them.

## Architecture
- Added reusable condition facts (`UnlockFacts::extend_parallel`, attained rows), unified live progression settlement triggers, parallel reward recovery/ledger, vehicle response, daily event hooks. Existing wallet/reward transaction helpers reused; no broad rewrite.
- Remaining technical debt: unlock 10912 full snapshot semantics; duplicate 11004 successor NEW observed on relog (needs single owner for parallel successor start); world-tree relation-any/node conditions/CostCoin; reward business/economy shouldn't pay preview lists blindly; daily mission mapping/remaining subsystems.

## Verification and delivery
- Rust tests: 112 passed / 0 failed. New tests: `test_talent_unlock.py` PASS (Crime step grants Bridle Set, feature58 unlocks, node1001 purchase unlocks feature50, vehicle 1001 equipped); `test_live_rep_gate.py` PASS (live level gate without relog); existing `test_accept_lifecycle`, `test_s3_regressions`, `test_dungeon_enemy_rows`, `test_affinity_per_level`, `test_wallborne_maze`, `test_partner_debut`, `test_revelation_lifecycle` retained.
- Deployment: CONFIG PASS manifest 1.0.1.16 files 1881 local/backup 1881 datasets 16; RESOURCE CHECK PASS cache_removed=true missing_probe=404; PRESTART PASS; listeners 41000,40000,8080,18080.
- Live tester5 reconciliation validated on clone first: recovery granted Bridle Set 22100001 ×1, recorded claim 1100900500, emitted feature58; 11009 advanced to next step via side wait. No other reward/level change.
- DeepSeek: primary orchestration, implementation, 2 DeepSeek workers earlier; Astra: 2 authorized specialists, both wrote reports (`ASTRA-DUNGEON-DATA-EXTRACTION-AUDIT.md`, `ASTRA-DETECTIVE-TALENTS-PROGRESSION-AUDIT.md`); Specialist1 truncated at cap, Specialist2 HTTP429 after writing; no automatic retry, no additional quota.

## Player continuation
1. Log in tester5 (do not repeat prologue). Open the Detective Talents / Exploration Ability menu; Equestrian Skills card should now be unlocked because Crime step 11009005 completed, and you should have 1 Bridle Set. Unlock **Equestrian Skills > On The Bit (node 1001)** using the Bridle Set. Horse-riding feature should unlock; reopen the menu if the tutorial pointer does not resume, then continue the Crime quest.
2. City Roaming: gift a character, collect a gatherable, use a consumable, claim a stock reward, then claim the applicable Step tiers; report any mission that still does not progress.
3. Do not test `206061`, `11410901`, or `320000` expecting enemies yet: exact rows 34001-34003, 102 and 1106 remain unavailable. Combat Training works but Vitality enforcement is still not implemented.

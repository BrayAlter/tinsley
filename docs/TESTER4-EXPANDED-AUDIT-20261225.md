# Tester4 Expanded Gameplay Verification and Systemic Compatibility Audit

Date: 2026-12-25. Branch: `feature/official-gameplay-systems`. Reference commits: `587f42f` (P0/P1 evidence board, shops, motives, affinity) and the follow-up Partner Debut / patrol monster commit on this branch. `main` remains untouched. Tester4 progress was not overwritten; checkpoints `pre_cafe_20261224_2330`, `pre_revelation_20261224` and `pre_gameplay_audit_20261225_0110` are preserved read-only.

Status vocabulary used below: Not implemented; Under investigation; Implemented; Automatically tested; Failed real-client verification; Passed real-client verification; Naturally playable. "Implemented" and "Automatically tested" do not claim real-client acceptance.

## 1. Confirmed real-client successes preserved

These tester4 behaviors remain unchanged and are still expected to work:

- Revelation pull animation and result screen.
- Detailed character attributes (`20806`/`20807`) and attribute refresh after upgrades.
- Character upgrades, motive leveling and motive ascension.
- Cafe NPC appearance, interaction and food purchasing.
- Main-story progression through the cafe ordering objective in task `11003`.
- Functional shop NPCs across the city.
- Evidence Board interaction chain reported earlier as reachable, with the P0 defect below now fixed in the server.

## 2. Issue outcomes

| Issue | Classification | Status | Verification |
| --- | --- | --- | --- |
| Evidence Board conclusion and quest progression (P0) | Server defect: `CS_Case_Clue_Put` omitted `on_slot` was treated as removal; Auto stage and task wait never ran | Implemented, automatically tested | `tools/capture/test_evidence_board.py` (clue put/deduce, stage `1002103`, task `11003` wait `1100322000`, conclusion `1002104` -> `1002105`, persistence, atomic rejection); `cargo test -p tinsley-server cases::` (11 tests). Real-client retest pending |
| NPC shop purchase reward and price mismatches (P0) | Server config defect: `P_ShopGoodsTable` and `P_ShopBuffTable` share ids such as `20100001`; hardcoded shop-202 reconciliation swapped products and was applied to shop 201 | Implemented, automatically tested | `tools/capture/test_shop_motive.py`; Rust `shop_purchase_grants_displayed_item_and_charges_authored_price` and `shop_purchase_rejects_goods_from_the_wrong_catalog`; `test_server_waits.py` updated to authored shop-202 item/price. Real-client retest pending |
| Partner Debut / event system (P1) | Missing activity 1008 in hardcoded activity list, missing `feature_lock` field 17 encoding, missing SubType 10 dungeon-count progress | Implemented for Cinderella activity 1008, automatically tested; expanded event catalog partial | Rust `up_character_trial_1008_activity_exposes_feature_lock_and_dungeon_count`; `tools/capture/test_partner_debut.py`. Red Rose 1012 schedule, remaining event subtypes and `23206` reset still open |
| First-time Motive equip failure on newly obtained characters (P1) | Generator omitted `P_MotiveTable.Identity`; server compared character identity to `MotiveType` (Normal=1) | Implemented, automatically tested | Rust new-character identity-3, empty-slot identity-2, mismatch rejection, equip/unequip/replace/transfer persistence tests; `test_shop_motive.py` new char 1008 protocol flow. First-time main/sub equipment wear audited with a new test. Real-client retest pending |
| Acquaintances trust-level rewards cannot be claimed (P1) | `AffinityInfo.claimed_reward_level` field 7 not serialized; level derived from zero-Exp sentinel and cached fallback; off-by-one `lv < level`; claim progress not exposed | Implemented, automatically tested | 7 Rust affinity tests; `tools/capture/test_affinity_trust.py` (eligible, ineligible, repeated, multiple milestones, legacy tester4 state, reconnect, red-point stage separation). Real-client retest pending. No official `22308`/`22309` claim capture exists; claim-all-unlocked semantics inferred |
| Open-world hostile NPCs absent (P1) | Server returned empty `21501` and `21504`; client refused every static cluster with `ClusterWorldTransform is missing`; required client tables were not extracted | Implemented static transforms, automatically tested; cooldown/filter partial | Extracted `p_patrolmonsterclustertable` and related client tables; `data/patrol_monsters.json` has 313 clusters across 22 blocks with exact official 21504 fixed-point transforms; Rust `patrol::tests`; `tools/capture/test_patrol_monsters.py` PASS. `21502` cooldown, kill tracking and per-account 21504 filter remain Unsupported/Under investigation |
| Wallborne Maze physics ball still reported broken (P1) | Under investigation, evidence-gated | No code change; evidence gathered | Latest capture `mitm-1798130571-1` contains no maze visit: no `20102/20104` for `102050`, no `22504` puzzle state, no `LittleGameOrb` log. Earlier failing session `mitm-1798095142-2` shows `20102 102050` spawns children and `20103`, while the client-side `USPPuzzleSystem` enters `LittleGameOrb` and exits. Persisted-Finish puzzle state ruled out. Native puzzle config tables not extracted |
| 20909 combat attributes still appear static (P1) | Under investigation, evidence-gated | No code change; audit partial | `20909` rows are opaque encrypted `P_SyncBattleDataSystem` payloads; server serves recovered rows and sibling clones so battles start. Conversion from progression/equipment to rows is unrecovered; `C_FixedAttributeTable` and growth conversion data are missing. Official capture `mitm-1797997335-1` supplies 60 `20908/20909` exchanges for formula recovery |

## 3. Root causes and implementation details

### 3.1 Evidence Board (P0)

- `CS_Case_Clue_Put` field 2 `on_slot` is a placement status, not a removal flag. The old handler treated an omitted `on_slot` as a removal, so manually placed clues were never stored or deduced.
- The refactor stores put clues in `clue_on_slot`, auto-marks non-multi-ending clues deduced in `clue_deduced`, resolves omitted nodes to authored nodes, syncs Auto stages and emits `10709` before the `10703` reply, and echoes `on_slot`, `node_id`, `gain_time`, `deduced` and `finished_phase`.
- `10702`/`10712`/`10772` re-evaluate pending server waits in the same response burst. Multi-ending cases still require explicit deduction. Duplicate node conflicts and unowned or unknown clues fail atomically.
- Case `1002` chain verified: clues `1002201..3` -> Auto stage `1002103` -> type-18 action `1100322000` (task `11003` step `11003220`) -> conclusion stage `1002104` -> Auto stage `1002105`.
- Type 17 mode 2 waits (8 actions in later side quests, including `80431` and `81607`) remain an honest barrier; the condition is not fabricated.

### 3.2 Shops (P0)

- `P_ShopTable.Type = 1` selects `P_ShopBuffTable`; `Type = 2` selects `P_ShopGoodsTable`. Both catalogs reuse ids such as `20100001` for different products.
- The previous generator contained a hardcoded shop-202 "live balance reconciliation" that invented rows, deleted legitimate rows, swapped `21207012`/`21207001` and forced that catalog onto shop 201.
- `data/progression.json` now keeps `shop_goods` (364 rows) and `shop_buff_goods` (15 rows) separate; `goods_sorted`, `goods_for_shop`, `10400`/`10405` and `10402` resolve the catalog from the shop's `Type`; quotas are keyed by `<shop_id>:<goods_id>` with legacy fallback for saved counts.
- Authored examples verified: shop 201 `20100001 -> 21207007 @ 800`, `20100002 -> 21207008 @ 1600`; shop 202 `20100001 -> 21207001 @ 1000`, `20200003 -> 21207012 @ 3500`. Cross-catalog goods such as `20200003` at shop 201 are rejected atomically.
- Tester4 historical purchases are preserved and not rewritten. Recorded mismatches (`21207012@1000` instead of `21207007@800`, `21207013@1800` instead of `21207008@1600`, shop 202 `20200003/20100001` swapped) remain available for evidence-based reconciliation if desired.

### 3.3 Partner Debut and events (P1)

- Partner Debut is UpCharacterTrial activity `1008` (Cinderella, Type 6, ClientSystemType 318, SortID 85, FeatureLock 17). Official 21701 in `mitm-1797807599-1` and `mitm-1797807700-1` contains the row with start `1790395200`, end `1799035199`, state 4 for the completed account. Activity `1012` (Red Rose) has client table and task rows but no observed official 21701 schedule, so its times are not guessed.
- Added the observed 1008 row to `data/activity_list.json` and `tools/capture/gen_activity_list.py`; added `feature_lock` field 17 encoding; activity state becomes COMPLETED (4) when every authored task is finished and claimed.
- Implemented SubType 10 `GES_DungeonCount` using persisted `dungeon.finish_counts[dungeon_id]`. Trial tasks `10601..10604` use dungeons `310001..310004` (and `1012` uses `310005..310008`); rewards match authored rows.
- Trial dungeon entry `20202` for a `TmpTeamID` now preloads a persistent map temp-team source and pushes `23302`. Entering the authored trial map `203001001001` preserves it; leaving for host map `100001001001` expires it with `23303`, and `23300/23301` returns an empty list. This closes the temp-team leak found in the audit.
- Remaining gaps: trial map `203001001001` battle/map data is minimal but `test_partner_debut.py` verifies the full protocol path; SystemJump table `10410..10417` is not extracted (client resolves jump IDs directly); remaining activity event subtypes and `23206` are not implemented.

### 3.4 Motives and equipment (P1)

- `P_MotiveTable` has separate `MotiveType` (Normal=1, Souvenir=2) and `Identity` (1..6). The generator exported only `motive_type`, so the server compared character identity against Normal=1.
- Generator now exports `identity`; server compares character identity to motive identity (missing/0 stays permissive for old data). Regenerated `data/progression.json`.
- Newly obtained characters with no prior motive record (1008 identity 3, 1006 identity 2) now succeed on first equip; mismatch is rejected without mutation; equip/unequip/replace/transfer persist.
- First-time equipment wear for a newly obtained character was audited for main `72205045` and sub `71201011` and covered by a new Rust test.

### 3.5 Affinity trust rewards (P1)

- `AffinityInfo.claimed_reward_level` (field 7) is now serialized from `read_stage["reward_<cid>"]`; affinity level is derived from persisted exp using positive `Exp` thresholds only; eligibility is `claimed < Level <= level`; claiming grants all newly unlocked rows once and advances the high-water mark; repeat requests are idempotent.
- Red-point read stage key remains separate from the reward key. Legacy tester4 state is read without migration.

### 3.6 Open-world hostiles (P1)

- Client NPCMonsterManager requests `21500` and `21503` with all `P_PatrolMonsterClusterTable.BlockID` values and expects `21504` `{result, monsters[{id,pos,rot}]}` fixed-point x100. The old server returned empty bodies; the tester4 log has 110 `ClusterWorldTransform is missing` errors covering 28 static clusters.
- Extracted `p_patrolmonsterclustertable`, `p_npcmonsterrefreshtable`, `c_npcmonsterconfig`, `c_npcmonstershowinfotable`, `p_newactivitytable` and `c_systemjumptable` from the client BaseTable layer 7 pak. The table has 313 cluster rows and exactly matches the 313 unique ids in official 21504 capture `mitm-1797807700-1`. The table itself stores patrol-centre/box editor vectors, not world transforms; the generated config preserves the official server's fixed-point pos/rot verbatim with table ids/BlockIDs.
- `patrol.rs` parses packed or unpacked `block_list`, filters clusters by requested block, emits `21504` via the shared `put_pos_rot_entries` builder, and returns empty `21501` for fresh accounts. All 28 tester4-logged clusters are present with exact official transforms.
- Evidence gaps: `21502` cooldown notify, killed-cluster persistence and refresh windows from `p_npcmonsterrefreshtable` are not recovered; official `21504` returned 45 clusters for a fresh prologue account and 313 for later accounts on the same block list, so per-account discovery gating is unresolved. No patrol battle kill was captured yet.

### 3.7 Wallborne Maze physics ball (P1, evidence-gated)

- Latest session `mitm-1798130571-1` did not visit the maze: `20101` omitted `102050`; no `20102/20103/20104` for `102050`; `22503` returned only type-1 reset point `205001001001`; client log has no `LittleGameOrb` or `USPPuzzleSystem::ResetPuzzleInstance` for the board. The latest capture therefore cannot confirm or refute the ball fix.
- Earlier session `mitm-1798095142-2` did interact: `20102 uniq_id=102050` spawned four children `12010/12020/12032/12042` and `20103`; client log shows `ResetPuzzleInstance InstanceUID=20000300/400/500`, `SwitchMode LittleGameOrb`, `EWS_LittleGame`, then exit after 10-13 seconds.
- Static object `102050` is built client-side from `p_collectiontable` row 201 (UUID 5002, AutoDestroy 1, drop group 9001); its `StartState` comes from collection status, not puzzle state. Persisted-Finish puzzle state is ruled out.
- Native puzzle tables `c_puzzleinteractingobjecttable`, `p_puzzleinstancetable`, `c_puzzlesystemconfig` are not yet extracted. No fabricated reset or state change was made.

### 3.8 20909 combat attributes (P1, evidence-gated)

- `20908/20909` uses encrypted `P_SyncBattleDataSystem` rows keyed by `(role_id, world_id, attribute_id)`. The server serves 18 recovered rows plus sibling clones so battles start.
- Tester4 observed rows `attr_id=36004` and `42001` as opaque 96/104-byte blobs; payloads are not plaintext protobuf. The conversion from character/equipment progression attributes into these rows is not recovered; `C_FixedAttributeTable` and growth conversion data are absent from the extracted tables. No stat increases or fabricated formulas were applied.
- Official capture `mitm-1797997335-1` holds 60 `20908/20909` exchanges and 56 `20910` exchanges for future formula recovery.

## 4. Minimal targeted recording requests (only where evidence is genuinely missing)

1. Wallborne Maze board visit: one real-client session on tester4 or a clean test account in map `100001001002`. Walk to board `102050`, enter it, wait 3-5 seconds without moving, press any on-screen reset/interact control, then exit. Capture `mitm` timeline + `SilverPalace.log` + a screenshot of the board. Required proof: `20101` handling `102050`, `20102/20103/20104`, `22503/22504/22505`, log lines `ResetPuzzleInstance InstanceUID=20000300/400/500`, `LittleGameOrb`, `EWS_LittleGame`, and any physics/puzzle warnings.
2. 20909 scaling: enter one battle with a known character and gear, open character attributes on the same character before and during battle without changing equipment, and let the battle start. Capture `mitm` timeline and the character attribute screen; this allows matching `20806/20807` stats to `20908/20909` rows.
3. Partner Debut real-client check: open the event center, verify the Cinderella card and trial list, jump into dungeon `310001`, finish the trial and claim task `10601`; this is verification of the implemented path, not new protocol evidence.
4. Patrol monster cooldown: kill one city patrol cluster, note its id from the client log if possible, relog after the observed refresh window, and capture `21500/21501/21502/21503/21504` plus the client log. This recovers cooldown timing and the per-account visibility rule.

## 5. Automated verification run

- `CARGO_TARGET_DIR=<scratch>/tinsley-verify-target cargo test --workspace`: 111 passed, 0 failed.
- Isolated protocol suites against a scratch data copy on gate port 41006 / HTTP 8086:
  - `test_evidence_board.py`: PASS
  - `test_shop_motive.py`: PASS
  - `test_affinity_trust.py`: PASS
  - `test_server_waits.py`: PASS
  - `test_npc_lifecycle.py`: PASS
  - `test_wallborne_maze.py`: PASS
  - `test_revelation_lifecycle.py`: PASS
  - `test_gate4_mechanics.py`: PASS
  - `test_partner_debut.py`: PASS
  - `test_patrol_monsters.py`: PASS
  - `test_integrated_gameplay.py`: PASS across 30 synthetic accounts

## 6. Deployment and synchronization checklist

- Release binaries `tinsley-server` and `tinsley-tools` rebuilt.
- Public server and recorder restarted with production data/saved directories; `recording_preflight.py --mode prestart` PASS.
- `main` untouched; feature branch pushed to origin; local and remote commit hashes verified equal.
- No credentials, tokens, encryption keys, raw private recordings or private account files are included in this report or in Git.

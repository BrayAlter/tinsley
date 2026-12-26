# Tester5 gameplay terminology reference

Derived from authorized local English localization (`recon/tables/c_en.data`, 27,562 rows) and tester5 recording evidence. Names with no verified localization entry are marked unverified; do not use internal protocol names in QA checklists when a player-facing name is listed.

| Internal / technical | Verified in-game English | Location / access | Notes and status |
|---|---|---|---|
| Gacha / gacha pools | **Revelation / Revelations** | Revelation menu | Strings 1970000001, 1030000408, 1511002120. Banners: **Standard Repertoire** (1970000012), **Limited-Time Repertoire** (1970000010), **Standard Monologue** (1970000013), **Limited-Time Monologue** (1970000011). Currency strings include Reactor Crystals; "Remaining pulls until a 5-star Character/Motive" (1970000002/3); "Converted" (1970000014); "Daily Revelation limit reached." (1970000021). Pity counters are exposed; pull history request not observed. |
| Urban Memory | **Urban Recollections** | High Peers progression | Strings 1011701003, 1011701012 ("Urban Recollections: High Peers"), 1011600705, 1964020102. |
| Expose (battle victory counter) | **Expose** | Open-world combat / Expose and defeat enemies | String 1951000074; 1011410010 "Expose and defeat enemies {0} times." Region/expose count sync is under investigation. |
| Wallborne Maze | **Wallborne Maze** | Open-world puzzle board / collection object 102050 | Strings 1862006087, 1820300008, 1820500046/50/55; achievements 1964020109/10. Movable-ball initialization remains evidence-gated. |
| Partner Debut trial | **Partner Debut** | Partner Debut event / Trial | Strings 1030000401, 1030000409, 1970000007; "Start Debut" 1030000411; "Debut complete. Return to claim your rewards." 1030000415; "Debut Complete" 1030000416; "Debut Performance" 1970000037. Enemy configuration remains evidence-gated. |
| Region / area | **High Peers** | World map region 100001001 | Localization verified for region label; related subregion names: Linhe, Furong, Fengtai, Qiaoqian, etc. |
| Character progression item | **Motive** | Character / Motive equipment and upgrades | String 1880000203. |
| Talent | **Talent** | Character talents | String 1880000205; node 6/7 ATK_Multi verified earlier. |
| Simulation | **Simulation** | Activity / dungeon | String 1880000204. |
| Material conversion / Compose | **Craft** (candidate; exact matching to QA "Compose" unverified) | Craft UI, strings 1880000137-155 | "Required Materials", "Select Materials", "Not enough materials to proceed.", "Start Challenge". No conversion request was recorded in tester5 capture; status evidence-gated. |
| Mind shard exchange | **Mind Shard Exchange** | Revelation-related exchange | String 1970000006. |
| Constellation | Unverified (no exact localization string found) | Character constellation UI | Nearest candidates "Psyche", "Trait", "Potential Break" are unverified; use "Constellation (internal)" in QA until confirmed in UI. |
| Wind road | Unverified (no exact localization string found) | World traversal interaction | Use "Wind-road interaction (internal)" until UI name verified. |
| Red dot | UI-only indicator, no localization string | UI notification badge | Do not call it a gameplay system name in QA checklists. |

QA continuation checklist (verified terminology):
1. Log in with tester5. Confirm task 11002 is complete and current objective is the next story step; Revelation should show the five repertoire banners with 1002 unlocked after the first single pull.
2. Open Revelation, confirm available banners match official state (1001/1002/2001/3001/4001 available after tutorial; Standard/Limited labels visible). Do not expect pull history until implemented.
3. Continue the next main-story objective from task 11003. Do not repeat the prologue.
4. Check character 1004 is in the roster with extra item 21100003 x3 and the 600002 reward reflected in inventory/currency.
5. Enter open-world combat, confirm monster defeat and patrol cooldown; report reward popups/inventory changes if any (battle reward eligibility remains under investigation).
6. Check Urban Recollections, High Peers subregion discovery, Expose counters, Partner Debut and Wallborne Maze using the verified names above.

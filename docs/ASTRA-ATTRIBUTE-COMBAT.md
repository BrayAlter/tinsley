# Outside attributes and combat: capture checks at `244bcd1`

**The L20 discrepancy is a break-index error in the prior comparison, not a missing coefficient.** The same character uses scale 1941 before break and 2337 after it. The observed constellation activation belongs to **1003**, not 1001. Battle-start player stats follow outside totals; monster stats have a separate growth path.

Evidence: `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json`. Numbers prefixed `@` and matrix indices are **zero-based JSON array positions**, including non-app entries. `P` = `data/progression.json`, `G` = `data/gameplay.json` (`rows` by ID); named client tables came from read-only BaseTable lookups. This revises the level, buff and affix gaps in `WORKER-BATCHDE-EVIDENCE.md` lines 138-203 and the December 25 reconstruction/audit. No live test or Rust execution.

**Offline check.** Joined `10102/10107/10114` by instance, `20163/20166` by motive UID and `22008` by equipment UID; applied successful changes, matching same-tick updates even when the push precedes the reply. Used `10121/10109/10133`, temporary membership and `10601-10604` for buff eligibility. An independent calculation using the rules below reproduced all **5,393 non-resource attribute triples** in 517 owned and 18 temporary observations, including absence of extra stats. This tests the observed configurations, not all possible builds or the current server. Current HP and liquid were compared separately, not predicted from loadout.

## Comparison matrix

All 19 empty `20800` queries returned the owned roster (`20801`: 8 × 13, then 11 × 14). `20802` contributed 259 owned and 18 temporary single-character pushes. Main transitions below; the folded matrix at the end covers **every** query member and push, including unchanged repeats and resource changes. Values are `base/multi/add` with trailing zeros omitted, not displayed stats. B = break, R = refine.

| Character | Index | State after change | 101 MAXHP | 102 ATK | 103 DEF |
|---:|---:|---|---:|---:|---:|
| 1001 | 90 | L9/B0, 12031001 L1 | 11170176 | 969300/800 | 763400 |
| 1001 | 2430 | motive L20 | 13250496/1600 | 1345599/800 | 763400 |
| 1001 | 2454 | L20/B0 | 17096016/1600 | 1772315/800 | 1335950 |
| 1001 | 7836 | L20/B1 | 19890192/1600 | 2083043/800 | 1752350 |
| 1001 | 7849 | L30/B1 | 23389968/1600 | 2470811/800 | 2272850 |
| 1001 | 9197 | wear slot 1 | 23389968/1600/1764000 | 2470811/800/480000 | 2272850 |
| 1001 | 9201 | slots 1-4 | 23389968/1600/3528000 | 2470811/1250/805500 | 2272850/0/248000 |
| 1001 | 9402 | talent 6 | 23389968/1600/3528000 | 2470811/1410/805500 | 2272850/0/248000 |
| 1001 | 9420 | talent 7 | 23389968/1600/3528000 | 2470811/1570/805500 | 2272850/0/248000 |
| 1001 | 9456 | L30/B2 | 26184144/1600/3528000 | 2781539/1570/805500 | 2828397/0/248000 |
| 1001 | 9932 | skills 1/2/3 learned; off team | 26184144/0/3528000 | 2781539/1570/805500 | 2828397/0/248000 |
| 1001 | 10528 | active again | 26184144/1600/3528000 | 2781539/1570/805500 | 2828397/0/248000 |
| 1505 | 2168 | L1, no motive | 7344000/1600 | 312000 | 334000 |
| 1505 | 2206 | 12036003 L1/R1 | 8664000/1600 | 543000/800 | 334000 |
| 1505 | 2218 | R5 | 8664000/1600 | 543000/1600 | 334000 |
| 1505 | 2249 | L20 | 15574704/1600 | 1080264/1600 | 1285900 |
| 1505 | 2391 | motive L20 | 17655024/1600 | 1456563/1600 | 1285900 |
| 1013 | 2167 | L1, no motive | 7632000/1600 | 216000 | 321000 |
| 1013 | 2278 | L20 | 14813712/1600 | 587952 | 1235850 |
| 1013 | 2310 | 12042009 L1; 1149 +2100 | 16373712/1600 | 860952 | 1235850 |
| 1013 | 2336 | motive L20 | 18832272/1600 | 1305669 | 1235850 |
| 1008 | 1573 | L20, 12043001 L10 | 16349472/1600 | 1470652/1400 | 1362900 |
| 1008 | 2360 | motive L20 | 17743872/1600 | 1722904/1400 | 1362900 |
| 1509 | 13614 | new L1 | 6912000 | 436000 | 354000 |
| 1509 | 13777 | L20 | 13416192 | 1186792 | 1362900 |
| 1509 | 13802 | 12053003 L1; 1207 +2000 | 15816192 | 1606792 | 1362900 |
| 1509 | 13812 | motive L20 | 19598592 | 2290972 | 1362900 |
| 1003 | 13322 | point 1 | 7560000 | 220000 | 324000 |
| 1003 | 13927 | points 1+2 | 7560000 | 220000 | 324000 |

All five `10104` replies (@2250, 2279, 2455, 7850, 13778) are immediately flanked by identical `20802` maps. Both `10106` replies (@7835, 9455) precede the changed map. `22003` @9196 then @9198-9200 yielded only @9197 and @9201: the last three slots are jointly tested, not three isolated measurements.

### Direct source evidence

The **only** `20807` (@2469, `t_ms=607356`, 12:50:14 UTC, 1001, L20/B0) has 10 attributes and 14 source entries. Its column sums equal @2454 and @2456 exactly on those attributes. It omits 1001 HP and 1150 liquid. `cs_attrib.proto:5-40,69-98` defines signed columns; `DataEnumTypeConfig.lua:3105-3114` names the sources.

| Outside ID | 2 Level | 3 Motive | 6 Buff |
|---|---:|---:|---:|
| 101 | 13695696 | 3400320 | 0/1600 |
| 102 | 1165016 | 607299/800 | absent |
| 103 | 1335950 | absent | absent |
| 104 | 500 | absent | 2000 |
| 105, 113, 1164, 1149, 1204, 1205 respectively | 5000, 10000, 1000000, 10000, 500, 5000 | absent | absent |

The 20807 source numbers come from the wire, not the Rust names (`attributes.rs:87-93`). No direct split for Talent 4, Equipment 5, Break 7 or Constellation 8. Correct totals do not prove source allocation after a break.

## Reproduced calculations

- **Fold once per attribute:** sum each column, then `B + floor(B*M/10000) + A` for these nonnegative integers, subject to client limits (`OutsideAttributeData.lua:795-824`). Flat config values use 10,000 wire units per point; percentages and `_Multi` use basis points. Respect `Allow_Permyriad` in `S_BattleAttributeTable` (e.g. 1164 false, 1149 true). @2456 MAXHP is 19,831,378, not 19,831,379; @9201 is 30,660,362 because the 3,528,000 add is **not** multiplied.
- **Level:** `P.characters[c].develop_id → develop[stat] * level_template[actual_break][level][stat]` directly for 101/102/103. `P_LevelUpTemplateTable` IDs 9, 20, 21, 31, 32 give `(HP,ATK,DEF)` scales `(1396,1725,2200)`, `(1941,2722,3850)`, `(2337,3448,5050)`, `(2833,4354,6550)`, `(3229,5080,8151)`. For 1001 use `(7056,428,347)`: `7056*1941=13695696`; `7056*2337+3400320=19890192`. @2455 omits break (=0), @7835 explicitly sets 1 at the same level. `level_cost[5][20]` (10000 EXP, 2400 money) and `break_template[1001]` rows 0/1 (6000/18000 currency) are costs, not multipliers. See `CharacterData.lua:223-264`.
- **Motive:** `P.motives[id].(maxhp,atk) * motive_level_template[break][level]` independently. B0 scales L1 `(1000,1000)`, L10 `(1746,1771)`, L20 `(2576,2629)`. Thus 12031001 `(1320,231)` yields @2469's source 3. Substats use `motive_refine_template[11001]`: `floor(800*scale/10000)` gives 800, 1400, 1600 at R1/4/5 (1505 @2206→2218; 1006/1011 @90). No base change on @2217 refine. No owned motive break observed.
- **Equipment:** @8927-8930 TIDs 71201111-14, groups 11111/12111/13111/14111. Main flats `raw * sub_attr_scale[10101][items[tid].rare][equipment.level]`; here scale 100. Two `17640` HP, `3255` ATK, `2480` DEF. Substats use `main_refine[12010][R0]=10000` (by refine level): flat `48*10000` ATK plus 450 ATK multi, 675 liquid rate and 300 crit damage. Hence ATK add 805500, 1149 = 10675, 105 = 5300. No owned main equip or gear refine action.
- **Talent:** `G.p_talentattributecontenttable` 100101/100102 give nodes 6/7 each `ATK_Multi=160`, exactly `1250→1410→1570`. @9401/9419 `10503` precedes `20802`, then `10504`. Nodes 1/2/3 (`p_talentskillcontenttable` 100111/100121/100131) produced `10503→10504` with no intervening `20802` @9526-28, 9542-44, 9555-57. @9936 confirms all five nodes; @10528 has the same gear/talent stats as @9456.

### Buff scope and mutable resources

`P.items.param → P.buff_effect` (`P_ItemEffectTable`, not the 18-row `G.p_itembufftable`) gives IDs; `P.buff_defs` supplies lifetime/mutex, `G.p_outsidebufftable` the effects. Evidence for active-team `TargetType=1`:

- @122 sync 130001 and 110003. Deleting 130001 @1399 takes 1149 from 11000 to 10000 @1402-05. @1556-73 items 21207006/21207055 → 7006/7055 add 120003 (101 multi 1600), refresh 110003 (104 base +2000) and immediately add/delete 150013 twice. Both persistent effects appear in @2469.
- @2164-68 removes both effects from 1006/1011 and adds them to 1013/1505. @4083 and @9932 owned rows lose both while `10121` @4091/9940 shows temp 1004001; buffs remain synced @4096/9945. They return @5107/10528. @12986-92 transfers them to temps; deletions @13124-25 strip them @13126-28. Item 21206017 → 6017 → 110015 @26758-66 changes only active members' 1205 from 5000 to 7000. Do not infer a universal decrement schedule: @8907-08 still reports 5, @9945 reports 4.
- **Never copy MAXHP columns into HP.** All 535 rows carry base-only resources, including type-only zero entries. HP equals folded MAXHP in 451, one unit less in 32, lower in 52 others. @4914 HP 24858012 vs max 26228012; 1150 zero. @26564/66 → @26621/41: 1505/1008 revive from zero to 7062009/7097548, exactly `floor(max*4000/10000)` (21207050 → 7050 → 140124). @13120→13127 is consistent with rounding HP ratio up to 8013 basis points then flooring against the new max, but one case cannot establish a general policy.

### Temporary characters: independent check on rarity and rounding

`P_TmpCharacterTable.TrainingGroupID → P_TmpTrainingGroupTable.GroupID`, highest configured world level not above current (`s_CSM_PDD_CharacterTempData.lua:627-647`). Use the lowest break supporting the configured level, **not** this rule for owned units. Join `P_TmpMotiveTable`, `P_TmpMainEquipmentTable`, `P_TmpSubEquipmentTable` by ID and `P_TmpTalentTable` by DataID, counting active attribute nodes once. Apply team buffs separately. All 16 `23302` pre-buff maps match on all 175 non-resource entries. Only 1004001 and 1005001 of these eight templates match the static `data/temporary_characters.json` profiles on that comparison.

| Temp IDs in order | Training row IDs | L/B, motive L/B | Evidence |
|---|---|---|---|
| 1004001, 1005001, 1005002, 1005004 | 3,4,5,7 | 20/0 | @4031,4598-4600 → @4602-04,4976 |
| 1003001 | 35 | 30/1 | @20938→20941; world 2 falls back to row for world 1 |
| 10010, 10030, 10040 | 154,166,172 | 40/2 | world 2 after @8980; @12982-84→12986-88 |

- Row 154: `7056*3724 + 2280*7565 = 43524744`. Sub 71403011/13 use rarity 3 L40 scale 300: HP add 10584000. Row 35 rarity 2 L20 scale 150 gives 5292000. This distinguishes rarity from the hardcoded 1.
- Row 166: main 72200028 gives 1149 `floor(288*22000/10000)=633` (`main_refine` 11010 R2), not 634; 71403053 gives `1350*14000/10000=1890` (12010 R2), talent 100306 adds 300, total `10000+633+1890+300=12823`. Row 154 stat 317 likewise sums `422+1260+200=1882`. These establish truncation for positive fractional results, not negative rounding or whether two fractions on one stat pool.

### Constellation: static and triggered effects differ

`22802` @13924 joins by UID to **1003**. Item 11801003 @13925, `22803` @13926 packed points 1,2 (only 1 at @96), then @13927. Its entire map equals @13322 and @14586. `G.p_constellationtable` 100302 has only `AffixID=510032`; only 150502, 150504, 150302, 150306 have explicit attribute arrays. None of those points was observed active.

Found `C_AffixTable → C_AffixAtomTable` in BaseTable `_25_P` (same examined atoms in `_7_P`). These are conditional actions, **not** an unconditional source-8 bonus:

- 100301 → 510031. Temporary 10030 maps owned constellation (`ConstellationType=2`, `DataEnumTypeConfig.lua:4444`, `s_CSM_PDD_CharacterTempData.lua:219-233`). Before point 2, `23800` @13029 accepts atom 51003101, mutation type 108, source kind 3 (affix). Battle slot 28 goes 672→1672 (@13022→13029), matching its heal-rate +1000. Atom 51003102 triggers buff 10522 @13035. Deactivation @13117, slot back to 672 @13133. Point 2 atom 51003201 uses trigger `10008[100309,...]` and buff 10523; its execution was not observed.
- 100101 → 510011: atoms 51001101/02 set a chain-skill counter to 3 and decrement on 10014002; 51001103 gates damage-rate 5800 on damage IDs 1620/1560 and positive count. 100102 → 510012 → 51001201: skill trigger, action 30005 referencing 100103. Table evidence only, not a captured activation of 1001.

## Battle boundary

**Players.** Join `23800.state.characters` by instance to the last preceding outside map, not by character ID. Across 19 segment-1 reports (68 owned + 6 temporary) every following comparison matched 74/74 using folded values: `outside → battle` **101→1, 1001→2, 102→7, 103→29, 104→101, 105→102, 1149→188, 1150→189, 1164→222, 1205→260**. Slot 189 absent in eight zero cases; slot 6 = level × 10000 for all 74. Constant 113 is ambiguous. @3071 1001 has MAXHP/ATK 19831378/1914100; @11195 has 33901607/4023740 and DEF 3076397. Its ATK is `2781539 + floor(2781539*1570/10000) + 805500`.

Later reports can be sparse (@1365 1001 only slot 189) or modified (@4695 temporary 1001 ATK 4020152 vs 3880687 at entry). Do not zero-fill missing updates or treat a last combat segment as fresh outside state: @13133 still has pre-expiry maxima. All 356 `23801` replies acknowledge UID/segment only; `23803` enables reporting. No damage or verification verdict follows from that ACK (`cs_battle_verify.proto:164-201,225-269`).

**Monsters.** All 298 `20908` packed attr lists match ordered `20909` row IDs by battle key and play ID. 469 rows, 35 unique IDs, one distinct opaque payload per ID in this session. `data/battle_attributes.json` has 18 rows, 14 IDs in common, covering 328/469 occurrences. Missing: `5,103,30010,31001,31002,31003,31005,31010,33002,33003,35002,35003,36001,37001,38002,39001,42002,42010,43001,75001,78002`. `20906` supplies a key only 8/19 times. Use that key when present. For the remaining comparisons use `20901` UID → `20900` field/play → latest same-play `20909` by first report, not nearest packet or monster character ID (`cs_battle.proto:35-42,146-171`).

For **48/51 monster entries** at least one requested local row matches all three stats at the reported level. This is a consistency check, not unique row identification. Example @11135 requests 100011 for a list including monster 4200104; @11214 reports character 42001 with the 100011 triple `(700000,100000,525000)`. Use battle slot 6 / 10000 as the observed level:

```text
for MAXHP, ATK, Def (battle slots 1, 7, 29):
  growth = C_MonsterAttributeGrowthTable[AttributeGrowthID, level]
  scale  = C_MonsterAttributeScaleTable[field.AttributeScaleID]   # 10000 if absent here
  wire   = floor(localRow.stat * growth.statRate * scale.stat / 10000)
```

- Same field/play 100100201, same 36004 payload @1345/18097. `C_BattleFieldSystemTable.MonsterLevelID=1010 → C_MonsterLevelTable` world 1/2 = L10/25. Local `(931,26,200)` × growth 101010 `(18453,17486,15000)` → @1359 `(17179743,454636,3000000)`; 101025 `(53714,41832,22500)` → @18114 `(50007734,1087632,4500000)`. Do not pre-scale the shared row.
- @6054→6071 field 1000106 scale 202: 30001 L10 `floor(33*17486*6000/10000)=346222`, not rounding to nearest. Three unmatched entries below have **no corresponding local row**. Conditional on growth family 101 and the stated scales, these are the unique positive integer triples fitting the three slots, not recovered rows or proof of other columns:

| 20909→23800 | Requested ID / reported character | Level / scale ID | Observed slots 1,7,29 | Implied HP,ATK,Def |
|---|---|---|---|---|
| 4538→4671 | 5 / 71001 | 20 / 202 | 171529875,380472,8000000 | 4565,20,400 |
| 6054→6065 | 30010 / 30010 | 14 / 202 | 22787156,347895,3400000 | 931,26,200 |
| 8755→8782 | 75001 / 75001 | 30 / 201 | 142433690,731956,5000000 | 1862,27,200 |

Level selection remains incomplete: field 240111351 points to level row 20 but reports L30; field 110100101 row 11025 gives 39 at world 2 vs L48 @12022. Check encounter overrides and `C_SubRegionData.DistrictLevelCorrectionID → C_DistrictLevelTable` before generalizing. No per-hit damage formula established.

## Implementation order

1. **High confidence:** keep `progression.rs:175,1892` break lookup and `attributes.rs:111-135` positive fold. Replace MAXHP source cloning (`progression.rs:2174-2180`) with independent current HP/liquid state shared across query, team and push encoders. Filter resources from the observed detail shape (`proto.rs:806`, `gateway.rs:6922`). Preserve zero resource rows. Do not clamp signed sources individually without tests.
2. **High confidence:** use item rarity (`progression.rs:2026`), generate world-specific temp builds, scope buffs to eligible teams, and route immediate effects once rather than iterating every effect on every character (`progression.rs:2145`, `temp_team_state.rs:345-363,539`). Compare `progression_net.rs:307` and `systems_world.rs:1943-1950,2128` against actual post-reply timing; skip skill-only stat pushes unless stats change.
3. **Strong for diagnostics, conditional for implementation:** test battle entry against the matrix, track missing rows separately from sibling fallbacks (`gateway.rs:5140,6670`). Keep triggered affixes out of static totals. Never persist a fitted monster triple as an official row.
4. **Unresolved:** capture paired `20806/20807` immediately before/after breaks, each gear/talent change and an explicit-attribute constellation point, plus a 1003 post-point-2 trigger; test wounded HP re-scaling, expired buffs, negative modifiers, and the same enemy across districts. This distinguishes source 7 from 2 and source 8 from battle-only behavior.

<details>
<summary>Complete outside comparison matrix: 535 maps, 157 distinct character/map pairs</summary>

`C` = owned character ID, `T` = temporary template ID. `Q/N` counts query members/pushes. `q` prefixes 20801 indices; bare indices are 20802. Comma-separated indices share the resulting state. Each line **replaces** the specified triples, retaining the rest. Reset at every header to `104=500 105=5000 113=10000 1164=1000000 1149=10000 1204=500 1205=5000 1150=0`, other types absent. Numeric map only, not wire order or instance identifiers. Re-expansion checked against all 6,463 attribute rows.

```text
C1001  Q19 N49
  q90,1185 101=11170176 102=969300/800 103=763400 104=2500 1001=11170176 1149=11000 1150=324178
  1392 1001=11170175 1150=642923
  1402 1149=10000
  1435 1001=11170176
  1570 101=11170176/1600 1001=12957404
  2430 101=13250496/1600 102=1345599/800 1001=15370575
  2454,2456 101=17096016/1600 102=1772315/800 103=1335950 1001=19831378
  3115,3888 1150=950533
  q4083,4605,4977 101=17096016 104=500 1001=17096016
  q5107 101=17096016/1600 104=2500 1001=19831378
  6119,6449 1150=234757
  7476,7513,7607,7652 1150=1200000
  7836 101=19890192/1600 102=2083043/800 103=1752350 1001=23072622
  7849,7851,q8162 101=23389968/1600 102=2470811/800 103=2272850 1001=27132362
  8669,8674,q8720 1150=0
  8968,q9041 1150=1200000
  9197 101=23389968/1600/1764000 102=2470811/800/480000 1001=28896362
  9201 101=23389968/1600/3528000 102=2470811/1250/805500 103=2272850/0/248000 105=5300 1001=30660362 1149=10675
  9402 102=2470811/1410/805500
  9420 102=2470811/1570/805500
  9456 101=26184144/1600/3528000 102=2781539/1570/805500 103=2828397/0/248000 1001=33901607
  q9932 101=26184144/0/3528000 104=500 1001=29712144
  q10528 101=26184144/1600/3528000 104=2500 1001=33901607
  11231 1001=33901606 1150=212010
  12176 1150=554780
  12870 1150=160713
  12989,13202,13313,q14586,q14715 101=26184144/0/3528000 104=500 1001=29712144
  15232 1001=29712143 1150=866896
  15838,q16443,q17932 1001=26242143 1150=59425
  18162 1150=591505
  18196,q20379,20942,q21022,q21208,q21431,21498,q22279,q22500,q22904 1001=26245114
  23754 1001=29712144
  23988 1001=29712143 1150=932518
  24623 1001=26662143 1150=1192304
  24661 1001=29712144
  25858 1001=29712143 1150=123226
  26563 1001=4972142 1150=997440
  26711 1001=29712144
  26764 1205=7000
C1003  Q19 N9
  q90,1194,3898,q4083,q5107,6458,7522,7661,q8162,q8720,q9041,q9932,q10528,13322,13927,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23763,24670 101=7560000 102=220000 103=324000 1001=7560000
C1004  Q19 N8
  q90,1189,3893,q4083,q5107,6453,7517,7656,q8162,q8720,q9041,q9932,q10528,13317,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23758,24665 101=6912000 102=349000 103=354000 1001=6912000
C1006  Q19 N12
  q90 101=11653440 102=896194/1400 103=885000 104=2500 1001=11653439 1149=11000 1150=1061072 1164=3000000
  1186 1001=11653440
  1393 1001=11653439 1150=265377
  1403 1149=10000
  1571 101=11653440/1600 1001=13517990
  2165,3889,q4083,q5107,6450,7514,7653,q8162,q8720,q9041,q9932,q10528,13314,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23755,24662 101=11653440 104=500 1001=11653440
C1007  Q19 N8
  q90,1193,3897,q4083,q5107,6457,7521,7660,q8162,q8720,q9041,q9932,q10528,13321,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23762,24669 101=7488000 102=223000 103=327000 1001=7488000
C1008  Q19 N41
  q90 101=16349472 102=1470652/1400 103=1362900 104=2500 1001=16349471 1149=11000 1150=449460
  1188 1001=16349472
  1395 1001=16349471 1150=1037518
  1405 1149=10000
  1573 101=16349472/1600 1001=18965387
  2360 101=17743872/1600 102=1722904/1400 1001=20582891
  3118 1001=20582890 1150=0
  3892 1001=20582891
  q4083,4606,4978 101=17743872 104=500 1001=17743872
  q5107 101=17743872/1600 104=2500 1001=20582891
  6122 1001=20582890 1150=587172
  6452 1001=20582891
  7479 1001=20582890 1150=67713
  7516 1001=20582891
  7610 1001=20582890 1150=374726
  7655,q8162 1001=20582891
  8672,8675,q8720 1150=0
  8971,q9041 1150=374726
  q9932 101=17743872 104=500 1001=17743872
  q10528 101=17743872/1600 104=2500 1001=20582891
  11234 1001=20582890 1150=610237
  12179 1001=2992890 1150=862925
  12873 1150=593921
  12990,13203 101=17743872 104=500 1001=2581733
  13316,q14586,q14715 1001=17743872
  15235 1150=1200000
  15841,q16443,q17932 1150=317248
  18165,q20379,20943,q21022,q21208,q21431,21499,q22279,q22500,q22904,23757 1150=938009
  23991 1150=89006
  24626,24629 1001=0 1150=77469
  24664,24676 1001=17743872
  25861 1150=613751
  26566,26569 1001=0 1150=641871
  26641 1001=7097548
  26730 1001=17743872
  26765 1205=7000
C1009  Q19 N8
  q90,1191,3895,q4083,q5107,6455,7519,7658,q8162,q8720,q9041,q9932,q10528,13319,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23760,24667 101=7056000 102=342000 103=347000 1001=7056000 1164=3000000
C1010  Q19 N8
  q90,1192,3896,q4083,q5107,6456,7520,7659,q8162,q8720,q9041,q9932,q10528,13320,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23761,24668 101=7344000 102=230000 103=334000 1001=7344000
C1011  Q19 N12
  q90,1187,1394 101=11307840 102=864784/1400 103=831900 104=2500 1001=11307840 1149=11000 1150=1200000 1164=3000000
  1404 1149=10000
  1572 101=11307840/1600 1001=13117094
  2166,3891,q4083,q5107,6451,7515,7654,q8162,q8720,q9041,q9932,q10528,13315,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23756,24663 101=11307840 104=500 1001=11307840
C1013  Q19 N28
  q90,1195 101=7632000 102=216000 103=321000 1001=7632000
  2167 101=7632000/1600 104=2500 1001=8853120
  2278,2280 101=14813712/1600 102=587952 103=1235850 1001=17183905
  2310 101=16373712/1600 102=860952 1001=18993505 1149=12100
  2336 101=18832272/1600 102=1305669 1001=21845435
  3117 1001=21845434 1150=401669
  3899 1001=21845435
  q4083,4607,4979 101=18832272 104=500 1001=18832272
  q5107 101=18832272/1600 104=2500 1001=21845435
  6121 1001=21845434 1150=1000000
  6459 1001=21845435
  7478 1001=21845434
  7523 1001=21845435
  7609 1001=21845434
  7662,q8162 1001=21845435
  8671,8676,q8720 1150=0
  8970,q9041 1150=1000000
  q9932 101=18832272 104=500 1001=18832272
  q10528 101=18832272/1600 104=2500 1001=21845435
  11233 1001=21845434
  12178 1150=410223
  12872 1150=167992
  12991,13204,13323,13884,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23764,24671 101=18832272 104=500 1001=18832272
C1014  Q19 N8
  q90,1190,3894,q4083,q5107,6454,7518,7657,q8162,q8720,q9041,q9932,q10528,13318,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23759,24666 101=7776000 102=210000 103=314000 1001=7776000
C1016  Q19 N8
  q90,1196,3900,q4083,q5107,6460,7524,7663,q8162,q8720,q9041,q9932,q10528,13324,q14586,q14715,q16443,q17932,q20379,q21022,q21208,q21431,q22279,q22500,q22904,23765,24672 101=7560000 102=220000 103=324000 1001=7560000
C1505  Q19 N41
  q90,1197 101=7344000 102=312000 103=334000 1001=7344000
  2168 101=7344000/1600 104=2500 1001=8519040
  2206 101=8664000/1600 102=543000/800 1001=10050240
  2218 102=543000/1600
  2249,2251 101=15574704/1600 102=1080264/1600 103=1285900 1001=18066656
  2391 101=17655024/1600 102=1456563/1600 1001=20479827
  3116 1001=20479826 1150=294104
  3901 1001=20479827
  q4083,4608,4980 101=17655024 104=500 1001=17655024
  q5107 101=17655024/1600 104=2500 1001=20479827
  6120 1001=20479826 1150=806232
  6461 1001=20479827
  7477 1001=20479826 1150=1000000
  7525 1001=20479827
  7608 1001=20479826
  7664,q8162 1001=20479827
  8670,8677,q8720 1150=0
  8969,q9041 1150=1000000
  q9932 101=17655024 104=500 1001=17655024
  q10528 101=17655024/1600 104=2500 1001=20479827
  11232 1001=20479826 1150=276424
  12177 1001=13719825 1150=590577
  12871 1150=490682
  12992,13205 101=17655024 104=500 1001=11828866
  13325,q14586,q14715 1001=17655024
  15233 1150=1000000
  15839,q16443,q17932 1001=16055024 1150=381739
  18163,q20379,20944,q21022,q21208,q21431,21500,q22279,q22500,q22904 1001=14525024 1150=1000000
  23766 1001=17655024
  23989 1150=127341
  24624 1001=10525024 1150=720176
  24673 1001=17655024
  25859 1150=1000000
  26564,26570 1001=0
  26621 1001=7062009
  26720 1001=17655024
  26766 1205=7000
C1509  Q11 N19
  13614 101=6912000 102=436000 103=354000 1001=6912000 1164=3000000
  13777,13779 101=13416192 102=1186792 103=1362900 1001=13416192
  13802 101=15816192 102=1606792 1001=15816192 1207=2000
  13812,13883,q14586,q14715 101=19598592 102=2290972 1001=19598592
  15234 1150=819604
  15840,q16443,q17932 1150=95002
  18164,q20379,20940,q21022,q21208,q21431,21496,q22279,q22500,q22904,23767 1150=915848
  23990 1150=1200000
  24625,24674 1150=288726
  25860 1150=769539
  26565 1001=2848591 1150=613170
  26693 1001=19598592
  26763 1205=7000
T10010  Q0 N4
  12986 101=43524744/1600/10584000 102=5082323/4500/2334500 103=3348897/0/744000 104=2500 105=5840 317=1882 1001=61072703 1150=1200000
  13119 1150=229717
  13126 101=43524744/0/10584000 104=500 1001=54108744
  21497 1150=1200000
T10030  Q0 N3
  12987 101=40862640/5100/10584000 102=2997130/800/2334500 103=3126924/0/744000 104=2500 108=672 1001=72286586 1149=12823 1150=1000000
  13120 1001=57922260 1150=383577
  13127 101=40862640/3500/10584000 104=500 1001=52684324
T10040  Q0 N3
  12988 101=38449488/1600/10584000 102=3769324/5560/2334500 103=3416454/0/744000 104=2500 311=622 1001=55185406 1150=1200000 1205=7016
  13121 1001=55185405 1150=514578
  13128 101=38449488/0/10584000 104=500 1001=49033488
T1003001  Q0 N1
  20941 101=30284520/2910/5292000 102=2184448/800/1364250 103=2122200/0/372000 108=432 1001=44389315 1149=11598 1150=1000000
T1004001  Q0 N1
  4976 101=19568976/1600/3528000 102=2324405/3230/805500 103=1335950/0/248000 104=2500 105=5300 317=610 1001=26228012 1150=1200000
T1005001  Q0 N2
  4602 101=19568976/1600/3528000 102=2324405/3230/805500 103=1335950/0/248000 104=2500 105=5300 317=610 1001=26228012 1150=1200000
  4914 1001=24858012 1150=0
T1005002  Q0 N2
  4603 101=17743872/1600/3528000 102=1722904/3480/805500 103=1362900/0/248000 104=2500 311=160 1001=24110891 1150=1200000 1205=5720
  4915 1001=23690891 1150=301389
T1005004  Q0 N2
  4604 101=18861888/3530/3528000 102=1379932/0/805500 103=1258950/0/248000 104=2500 1001=29048134 1149=13015 1150=1000000
  4916 1001=28088134 1150=807209
```

</details>

# Deferred Astra dungeon specialist handoff (not requested)

Status: Astra Specialist 2 is NOT required for the fixes deployed in this session. This handoff exists only if the player later authorizes specialist work on the evidence-gated encounter gaps. Do not consume quota automatically.

## Exact unresolved questions
1. Exact official `20909` fight rows for AttributeID `34001`, `34002`, `34003` (encounter 206061 / battlefield 200101006) and `102` (play 11410901 / battlefield 108114101). No such row exists in any local official timeline/capture decoded so far.
2. How to extract the missing authored client layers `c_repeatabledungeonsbattletable` (resolve `BattleID 91213902` to wire `battle_field_id 200101006`), `c_tmpdungeonsmonstertable`/summary, `p_dungeonstypetable`, `c_fixedattributetable`, `p_battlefieldreward*`, and source `.data` for `p_repeatabledungeons*`.
3. Whether production fight attributes can be derived from `c_monsterattributescaletable` + `c_monsterattributegrowthtable` (no official row pair at two levels exists to validate; formulas unproven).

## Evidence already reviewed
`recordings/backups/qa/tester5_build3d47079_recheck_20261226/` (`logs/mitm-1798274410-1.log`: 33 20908/20909 pairs, 8 failures; keys 16,19,22,26,27,29,32,33), server_ps.log, client SilverPalace.log; `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json` (official 20909 row recovery; added exact 31003/31005/31010/43001); `data/battle_attributes.json` (28 exact rows), `.bak_s4` (tested 24 rows); `data/gameplay.json` dungeon tables; `recon/tables7` monster/battlefield tables; `data/tasks.json` 11410901; docs/DEEPSEEK-DUNGEON-ENCOUNTER-ARCHITECTURE-AUDIT.md.

## Source/datasets inspected
`gateway.rs:5030-5175` (20908/20900/20906/20902), `proto.rs` 20909 builders, `battle_codec.rs`, `progression_net.rs` 20202/20204 handlers, `patrol.rs` (not fully line-read), `c_monsterinherentattributetable`, `c_monsterleveltable`, `c_monsterattributescaletable`, `c_monsterattributegrowthtable`, `c_battlefieldsystemtable`, `recon/MonsterFightAttributeDataCSV.csv` (only test ids).

## Hypotheses tested / failed approaches
- Sibling cloning rejected (produces wrong monsters/values; removed earlier).
- Scanning all 19 local timelines/captures for exact rows 34001-34003/102 found none.
- Scale/growth tables are basis-point/rules without verified base table or reference rows; formula implementation deferred.
- `20909 result 1` still lets client start empty field (`ExpectedCount:0`); server currently fails closed with no rows, but client proceeds; rollback/refusal context is an open design question.

## Current implementation
Exact 28-row table; `20908` exact lookup/refuse partial; 206061/11410901 return error with no fabricated rows; Partner Debut, 11110403, 11410402, 11410704 rows pass automated checks.

## Narrow specialist mission (if authorized)
Identify/extract the missing authored tables and determine, from authorized local data only, whether 206061/11410901 rows or production fight-attribute base values exist; otherwise specify the shortest legitimate targeted official capture required and a reusable server encounter initialization architecture.

# Client 1.0.1.21 data compatibility audit

## Versioned local table layers

Authorized local persistent-download paks were inspected read-only (no official client modification, no official services touched):
- Base gameplay tables: `BaseSpecial-1.0.0.17-Base1-001/pakchunk1-BaseTable-WindowsClient_7_P.pak` (contains task/talent/coffee/urban/region/observe tables; `p_taskslist_poiquest` exists here).
- `BaseSpecial-1.0.1.17-Base1-001/pakchunk1-BaseTable-WindowsClient_24_P.pak`: updated questmain-only tables: `p_taskslist_questmain.data`, `p_tasksteps_questmain.data`, `p_taskactions_questmain.data`, `c_taskactionsuitable.data`, `c_taskstepuitable.data`, `c_tasktaskuitable.data`, `p_patrolmonsterclustertable.data`, `p_collectiontable.data`, `c_taskpersistenttable_questmain.data`, `p_wantedposterentrytable.data`, plus UI/audio helpers.
- `BaseSpecial-1.0.1.18-Base1-001/pakchunk1-BaseTable-WindowsClient_25_P.pak`: `c_affixtable.data` (2127 rows), `c_affixatomtable.data` (3606 rows), `c_buffdata.data` (1437 rows), `c_guidesteptable.data`, `p_collectiontable.data`, `c_fightguide.data`, `c_b_21025_*` battle-node tables. `BaseSpecial-1.0.1.18-001/pakchunk0-BaseTableData-WindowsClient_25_P.pak` has updated `p_mainequipmenttable.data` and `c_systemgrouptable.data`.
- `BaseSpecial-1.0.1.19/20/21` contain only Project/LogicRes paks with no `.data` gameplay tables; the latest table layer for the audited systems is 1.0.1.18.

## Findings

- The side-task POI tables (`p_taskslist_poiquest`, `p_tasksteps_poiquest`, `p_taskactions_poiquest`, `p_taskaccept*`) were not updated after 1.0.0.17. The official initial 10301 population of 240 tasks (228 type-2) is contained in the local 910-task extraction and is reproduced by successor closure of the 31 finished tasks, not by a newer POI table. The earlier 69-root activation mismatch was an implementation error, fixed in `244bcd1`.
- The 1.0.1.17 patch updates questmain task data; local `data/tasks.json` remains generated from the 1.0.0.17 base layer. This is a version gap for main-story tasks and should be updated only through a validated merge workflow that preserves known-good entries for already-tested main tasks.
- Latest affix/buff tables now available locally in `recon/tables_latest/`:
  - `c_affixtable` maps `AffixID` (e.g. 510011 -> atoms 51001101/51001102/51001103; 510012 -> 51001201) to `c_affixatomtable` rows.
  - Affix atoms are trigger/condition/behavior strings (e.g. `Behavior: 30001[@1,ATK_Add,3,]`, `31036[0,ATK_Damage_Add_Rate,5800]`, `30005[@1,100103,1,0]`); they are conditional battle/skill triggers, not unconditional outside-attribute rows. Therefore constellation source 8 cannot be derived simply from AffixID without simulating trigger conditions; current implementation retains direct `AttributeType` rows only (1505 row has attributes) and documents the remaining gap.
  - `c_buffdata` has `ChangeAttribute_1..3_Type/Value` strings (e.g. MAXHP_Multi, ATK_Multi) and duration/source rules. It includes many MAXHP_Multi rows, but no exact inactive-account match for the observed single 20807 `MAXHP_Multi 1600` was established; the current source-6 implementation reading active `p_outsidebufftable` Temp/Immediate fields remains an approximation and is labeled unverified.
- Banner/patch provenance: these findings give reusable authored tables for future attribute work without inventing values. No raw proprietary tables were committed.

## Reproducible extraction

The latest patch tables were extracted to local `recon/tables_latest/` using `repak.exe -a <mainKey> get <pak> <path>`; the raw files remain local. A curated table list and hashes can be added to `docs/GENERATED-DATA.md` when the merge into `data/gameplay.json` is performed in a future change.

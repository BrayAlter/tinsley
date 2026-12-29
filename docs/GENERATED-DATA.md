# Generated gameplay data reproducibility

The deployed server requires these local datasets under `data/` (gitignored because they are generated from proprietary client assets or sanitized recording evidence):

| File | Source / generation | Notes |
|---|---|---|
| `gameplay.json` | `tools/capture/gen_gameplay_tables.py` + `tools/capture/gen_batchde_tables.py` after extracting authorized local client tables into `recon/tables*` | Contains Batch D/E tables (talent, coffee, urban memory, region, observe collection) in addition to earlier gameplay tables. |
| `progression.json` | `tools/capture/gen_progression_tables.py` from local client table extraction | Authored items, shops, attributes, motives, equipment, repeatable dungeons. |
| `tasks.json` | `recon/extract_tasks.py` / task table extraction from BaseSpecial 1.0.0.17 BaseTable layer | 910 tasks, 5,963 steps, 8,705 actions. Side POI tables unchanged through 1.0.1.18; official 228 initial type-2 tasks are reproducible as successor closure when the 31 finished root tasks are present. |
| `drops.json`, `case_catalog.json`, `collection.json`, `expose.json`, `npcs.json`, `patrol_monsters.json` | Existing local extraction workflows (`recon/` and earlier generation tools) | Required base gameplay datasets. |
| `wind_roads.json` | `python tools/capture/gen_wind_road_catalog.py` | Parsed from official recovered 21207 response: 13 subregions, 186 roads, observed unlockable 11112702 -> 100001001001. |
| `business_rewards.json` | `python tools/capture/gen_business_reward_supplement.py` | Adds only observed extras missing from older drop rows for 203061 and 204051, with provenance strings. |
| `case_publish_tasks.json` | Evidence-pinned local dataset (source string in file) | Case 3001 publish starts `70107, 70113, 70118, 70123, 70125` from official publish frames; avoids over-starting unobserved 701xx tasks. |

## Validation

Run:
```
python tools/capture/validate_gameplay_data.py
python tools/capture/validate_gameplay_data.py <deployment-data-dir>
```
The validator checks 12 required JSON files, JSON syntax, required gameplay tables and key task/progression sections, and prints SHA-256 hashes. The server now runs the same critical-data validation on startup (`validate_critical_data`) and exits with code 2 and a clear error instead of silently serving incomplete gameplay definitions.

Current local deployment hashes (2026-12-26):
```
e102c7c439474cd820c6e45ebbfd55c83b7c2959e73a41414d0233463a6a733d  business_rewards.json
82ca09515eb4314469d7e7fe6f45297e009ee6e90e1ef301c1e0011dd60e644d  case_catalog.json
a003af36f607895cbe56be4b2a46a5139a086a6d0ab8b64b02d16ac200795c0d  case_publish_tasks.json
d67c26f6c5dcd68033aad99d8008d0cf651d4822af5f560bf6d373e8d4c8d0fa  collection.json
5135c3cd54570255473bb160fe9ae237019d4f2f8f1e91d21eec0436aa24609b  drops.json
9321a9a6be21d91a0b2457e4f75e94863f75ccc71ca0c4a87765fa3a0f0e3b1a  expose.json
f6e86ae8cfc0d19a1f8b84d18d4bd4b5f7052cad3eebfcc159419542d5c86797  gameplay.json
dd038f7b7e69df01e85f75d5a9541dfa7087dcb8ecdc47064d2705a904378b31  npcs.json
8e4a0dc68a8b411958a97ad1c787e2ddb451e9e369258a3831b9d231acaf700b  patrol_monsters.json
06928254fcdf8f0fea4ebbb578d7590e5e279341d5380cb5eb4343c109c52d5e  progression.json
2f6b654f415d92c2a39249be8bfd6b0be1c79f7ee0f5416524ecd60696552203  tasks.json
7bdedba3bb9d4ffe165db0d6b98ead086cba2c34f0243ee61e5ebb7f9c86ca08  wind_roads.json
```

Version provenance: base tables come from local authorized `BaseSpecial-1.0.0.17-Base1-001` layer plus targeted 1.0.1.17/1.0.1.18 patch tables; latest patch table extraction notes are in `docs/DATA-COMPATIBILITY-1.0.1.21.md`. Raw proprietary tables and recordings remain uncommitted; only scripts, manifests, docs, and evidence-pinned sanitized JSON datasets/scripts are committed.


## Strengthened validation (post-review)

`validate_gameplay_data.py` and the Rust startup gate now require 16 datasets (adding `tmp_teams.json`, `temporary_characters.json`, `battle_attributes.json`, `unlock.json`), reject empty roots and zero-row required gameplay tables, and check first task `10001` plus nonempty task/progression maps. Replay-utility startup (`TINSLEY_REPLAY_ACTIONS`) is not blocked by gameplay dataset validation. Hashes of the added files:
```
21de4c5a54424287dd4f22ef7400d9221de19ba875b8d5fee405f081f74b17ff  battle_attributes.json  # current 41-row dataset (2026-12-29 provenance audit; historical 18-row hash was 51f8e09e7713dd55...)
c1bab7710ff983fa286579d31e7ed9ff846415111c706c7fd4d6118836e53354  temporary_characters.json
2515adf0a760449b77c94f6e857955511a44ce9809978c2576c6e88bc87c5358  tmp_teams.json
d421787a489e40ae88ed83831c13f72d4cf1ec5eb183c21b4c5987ee40007e30  unlock.json
```

**POI merge caveat:** `recon/extract_tasks.py` and `crates/tinsley-tools/src/tables.rs` are QuestMain-only writers; reproducing the 910-task catalog (including `p_taskslist_poiquest` and side steps/actions) requires running the local `recon/extract_side_tasks.py` merge workflow into a staging file, verifying representative edges (e.g. 25200101 -> 25200103/252002, 70113 final step alternatives, 9006 successor closure), then promoting the merged file. Do not promote a QuestMain-only extraction over `data/tasks.json`. `gen_batchde_tables.py` now refuses partial regeneration when any required input table is missing. Provenance inputs remain local under `recon/`; raw proprietary tables are not committed.

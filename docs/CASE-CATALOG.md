# Case / clue / task-stage configuration catalog

Generated configuration lives in `data/case_catalog.json` (gitignored). Rebuild
with `python3 tools/capture/extract_case_catalog.py`. The extractor is
self-contained and checks source hashes and reference invariants.

## Sources and extraction

- Installed client pak layer 7:
  `D:/Game/SilverPalaceLauncherGlobal/Silver Palace PS/SilverPalace/Saved/PersistentDownloadDir/Paks/BaseSpecial-1.0.0.17-Base1-001/pakchunk1-BaseTable-WindowsClient_7_P.pak`
  (96,480,207 bytes, SHA-256 `d8544e85a5a1170568f26ba3fedc82940c27f1940566910f68b4f5ac6cf7cd4d`).
- Layer audit: layer 7 is the only audited layer carrying case tables; layers
  0, 8, 10, 11, 13, 14, 15, 17, 18, 19 and 21 contain none.
- Extracted with existing `repak` infrastructure and the live main key from
  `recon/pak_keys_live.json`; tables are stored in `recon/tables_case/`.
- Table payloads are decoded from the embedded proto2 `TableData` schemas; all
  20 catalog table hashes match their pak entries.
- Task joins come from `data/tasks.json`; enums from
  `recon/scripts_src/DataEnumTypeConfig.lua`; protocol definitions from
  `recon/project_extract/SilverPalace/Content/Proto/cs/cs_case.proto` and
  `cmd_id.proto`; client handler references from `recon/scripts_src` Lua files.

## Catalog contents

| Section | Count |
| --- | --- |
| Cases (`P_CaseTable`, `C_CaseUITable`) | 28 |
| Clues (`P_CaseClueTable`) | 221 |
| Server stages (`P_CaseStageTable`) | 238 |
| Client stages (`C_CaseStageTable`) | 261 |
| Evidence definitions | 1 (`1003`) |
| Placement overrides | 8 |
| Performances | 31 |
| Conclusions | 189 |
| Add buttons | 126 |
| Task actions linked to case types | 443 (type 7: 25, 8: 179, 17: 140, 34: 60, 35: 1, 36: 38) |
| Tasks referenced | 187 |
| Type 18 stage actions (undocumented in CASES.md) | 31 |

Enums recovered from `DataEnumTypeConfig.lua`:

- `CaseStageAdvanceType`: Auto=1, Task=2, Publish=3.
- `CaseType`: Main, Side, Deduction, Region.
- `CaseEndingType`: Real=1, Fake=2.
- `CaseClueSourceType`: External=1, System=2.
- `CaseCluePutType`: Manual=1, Auto=2.

All action parameter links resolve:

- Type 7 `server_param1` -> case id.
- Type 8 `server_param1` -> `#`-separated clue ids (217 of 221 unique clues).
- Type 17 `server_param1` -> clue ids (142 unique); 8 rows carry unresolved
  explicit mode 2 semantics.
- Type 34 `server_param1` -> case id, `server_param2` -> Task-advance server
  stage id (all 60 rows map one-to-one to the 60 Task stages).
- Type 36 `server_param1` -> case id, `server_param2` -> Publish-advance stage
  id (38 rows, 35 Publish stages).
- Type 35 -> case 1001; type 18 -> a valid `P_CaseStageTable` id in all 31 rows.

## Protocol and client handlers

- Case commands: 10700-10718 and 10770-10773 (23 commands) from
  `cmd_id.proto`.
- Messages: 27 from `cs_case.proto` including `ProcessingCase`, `ClueStatus`,
  `EvidenceStatus`, `SC_Case_Data`, `SC_Case_Receive_Ntf`,
  `SC_Case_NewClue_Ntf`, `SC_Case_Update_Ntf`, `SC_Case_Publish_Rsp`,
  `SC_Case_Back_Rsp`, `SC_Case_Clue_Put`, `SC_Case_Clue_UnPut_Rsp`,
  `SC_Case_Clue_Deduce_Rsp`, `SC_Case_Mark_Video_Played_Rsp`.
- Lua handlers: `s_BW_C_Case.lua`, `s_BW_C_NetWork.lua`, and the UI/board files
  referencing `P_CaseTable`, `P_CaseClueTable`, `P_CaseStageTable`,
  `C_CaseUITable`, `C_CaseStageTable`, `C_CaseConclusionUITable` and related
  tables (41 Lua files in the catalog index).
- `ProcessingCase` carries `case_id`, `finished_phase`, repeated `ClueStatus`
  (`clue_id`, `on_slot`, `node_id`, `gain_time`, `deduced`), evidence status,
  `published_phases`, `reward_claimed`, `ending_phases` and `video_played_ids`.

## Validation and gaps

Invariant checks: 28 passed, 0 failures; 6 authored-gap observations and 13 gaps
recorded in `data/case_catalog.json["gaps"]`. Reproduced gaps:

- Five stages use advance type 4 (1006104-1006108), not in the recovered enum.
- Client stage 20021060 points to a missing server stage 20021060.
- Server stage 200210620 is unreferenced by any client stage.
- Case 1001 has no `start_stage`; no root stage is invented.
- Clue 3001221 has no grant source.
- Clues 3001208, 3001213 and 3001217 are granted only through stage
  `give_clue_ids`.
- Four clues are granted by more than one action (1003207, 4001204, 2018205,
  2018206).
- Nine client stages are absent from `C_CaseUITable.StageIDList`.
- `P_CaseStageTable.AfterTaskID` is empty in all rows; task links are derived
  only from action parameters and stage clue lists.
- Cases 4001-4003 have no type-7 unlock action; their clues carry
  `AutoUnlockCase` (14 clues total across the table).
- `CaseRoute_<CaseID>` pre/post-line tables are absent from the available pak.
- Inspect-clue IDs (1-7) are a separate namespace from board clue IDs.
- Type 17 mode-2 clue conditions remain unrecovered and must not be silently
  treated as ordinary ownership.

## Server integration notes

The server implementation must remain honest about the gaps above. Type 8
grants clues atomically from the catalog; type 17 checks ownership only for the
default form and leaves mode 2 pending; type 34 completes only an authored Task
stage; type 36 waits for an actually completed stage or ending path. Unsupported
or ambiguous cases keep the task action pending at the server barrier.

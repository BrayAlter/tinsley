# QA-004 investigation — Powerful Adversary dungeon with no enemies

Proven from the real-client capture, server log, tracked source and authored data
(`captures/mitm-1798344133-2.timeline.json`, `data/recorder.log`,
`crates/tinsley-server/src/{gateway.rs,proto.rs}`, `data/battle_attributes.json`,
`data/tasks.json`). Read-only investigation note.

## Failing encounter

- Session battle table (all 4 `CS_ENTER_BATTLE`):
  - uid 2: play `21300301`, field `1000105`, type 2, at 29,332 ms, result 1 (Crime)
  - **uid 3: play `11210901`, field `108112101`, type 9, at 984,331 ms, result 4**
  - uid 4: play `9100402602`, field `1000103`, type 4, at 1,448,368 ms, result 1
  - uid 5: play `21420101`, field `1000106`, type 2, at 2,194,850 ms, result 1
- The failing exchange at 984,223 ms:
  `CS_GET_BATTLE_DATA_REQ {battle_key:47, play_data:{type:9, id:11210901,
  monsters:[36001011], attr_ids:[102]}}` → 984,225
  `SC_GET_BATTLE_DATA_RSP {result:1, battle_key:47}` with **zero rows**. Client then
  entered battle anyway: 984,331 `20900` ENTER → 20901 uid 3; 984,423 log with player
  characters only; 985,801 `20906`; 990,486 `20904` pause; 992,917 `20902`; 992,979
  `20903` result 4 (`data/recorder.log` lines 1724–1726 corroborate: `c2s cmd=20908 20B`
  followed by `last s2c cmd=20909 4B`).
- Census across the session: 85 `20908/20909` pairs, 84 exact matches, exactly one
  refusal — key 47. Attribute `102` is the only requested attribute absent from
  `data/battle_attributes.json` (41 rows; includes 103).

## Root cause

- `gateway.rs:5705-5736`: exact lookup of each requested attribute id in `BATTLE_ROWS`;
  missing row logs `battle row {id} missing from recovered table; refusing partial
  response` and returns `sc_get_battle_data_rsp_err(key, 1)` when rows are empty or
  incomplete (`proto::play_data_attr_ids` in `proto.rs:1272-1287`). The design does not
  clone a sibling row. `20900/20906` handlers (`gateway.rs:5593-5610`) are pure echoes
  with no encounter validation.
- Client behaviour (per prior `docs/ASTRA-DUNGEON-WORLD-OBJECTS.md`): on error it sets
  expected count to 0 and still queues a wave pre-spawn → **empty arena**. Client Lua
  line numbers were not re-verified in this pass.
- Task `11210901` exists in `data/tasks.json` (task_type 2, steps 1121090100 target 49 →
  101 move → 102 target_type 32 → 103 target 1001, fail_action 1121090104, rollback
  1121090101, reward 0). Play id `11210901` is not in `p_repeatabledungeontable`.
  Encounter `11210901` is a new failing encounter sharing missing attribute `102` with
  the already-registered `11410901` (`c_customworldbattle[11410901]`, field `108114101`).
  The blocker registry should therefore record `11210901` (attr 102) alongside the
  existing missing rows.

## What is missing (evidence-blocked)

- An authorized plaintext authored fight row for attribute `102` (the encrypted `data`
  blob keyed by role/world/attribute), or an official capture containing a successful
  `20909` for attr `102` / play `11410901`/`11210901`.
- For wave composition, `c_repeatabledungeonsbattletable` / `c_customworldbattle`
  rows and `c_battlefieldsystemtable[108112101]` are not present in `data/gameplay.json`.

## Possible shared-system improvement (not an encounter-data fix)

Because `20909` error does not stop the client from entering, the server could refuse
to start a battle whose encounter data could not be served (e.g. track the refused
`battle_key`/play id and reject `20900/20906` cleanly instead of echoing uid 3), if the
client's response schema for a refused ENTER_BATTLE is evidenced. Until then the
refusal path itself is correct and the empty arena is a client reaction to missing
authored data.

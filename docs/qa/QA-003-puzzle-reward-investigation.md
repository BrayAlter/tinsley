# QA-003 investigation — puzzle completed without reward

Read-only investigation from the real-client capture, authored data and server code.
Evidence: `captures/mitm-1798344133-2.timeline.json`, `data/tasks.json`,
`data/collection.json`, `data/drops.json`, `data/collect_tester5.json`,
`crates/tinsley-server/src/gateway.rs`.

## What the capture shows

Only one world-object puzzle protocol had player activity: `22502–22507` InteractState.
Two `CS_INTERACTSTATE_UPDATE_REQ` (22504) completions occurred, both with
`state:1` and **no `type` field** (`gateway.rs:572-576, 6921-6937`: type 0 = Puzzle,
type 1 = reset point; root UID = inst_id × 100):

| inst_id | root UID | t_ms | task | task reward | result |
|---|---|---|---|---|---|
| 11214601 | 1,121,460,100 | 895,185 | 11214601 (steps 0101–0105) | 0 | reward chest 105043 unlocked earlier at 835,279 and paid 846,877 |
| 11421104 | 1,142,110,400 | 2,124,440 | 9013 (steps 901300–901302) | 0 | **no authored reward anywhere** |

The 22504 handler persists and echoes only (`gateway.rs:6929-6936`); it does not grant
items, advance a step, or unlock a collection.

### Puzzle 11214601 — authored reward existed and was already paid

- `data/collection.json world["105043"]` = template 203, `collect_type 1`, `drops:[9001]`,
  block 100001002001, `unlock_type 2`, `unlock_param 1121460104`; meta 203 = uuid 5002,
  radar_id 2, auto_destroy 1, reset false.
- At 830,408 / 830,545 / 830,649 actions 112146010101/0201/0301 → steps 102/103/104.
- **835,279** s2c `10304 action 112146010402` (the step's `fail_action`) plus s2c `20104
  {uniq_id:105043, status:1}` — `unlock_task_collection_step` (`gateway.rs:388-418`,
  called at `gateway.rs:3847`) keys only on `ad.step_id`, so the fail-action acceptance
  unlocked the chest (note: unlock is called for any accepted action of the step).
- 845,447 `20102 105043` → 845,449 four `20104` children 1000000048–51 + `20103
  {105043,3}`; collected 846,631–846,997 → **846,877 reward burst**: `10212 reason 12`
  (11201002, 12230001), `10217` [(770002,10),(11201002,2),(12230001,2),(1,2000),
  (770004,20)], `10404` +1288/+248510, `10117` team 17 exp 350.
- 895,185 puzzle finish → 895,216 action 112146010401 → step 105 → 895,322 action
  112146010501 → 895,376 `10315 type 4` removes task 11214601 (no reward frames; task
  reward 0; chest already paid).

### Puzzle 11421104 — nothing authored pays it

- 2,073,796 action 90130000 → 2,073,902 action 90130100 → 2,124,440 `22504 state 1` →
  2,124,474 action 90130200 → 2,124,520 `10315 type 4` removes task 9013. No
  10212/10217/10404/10117 frame in 2,123,300–2,125,300; no `20104` unlock; no
  `collection.json` entry references `unlock_param` 9013xx or 11421104 (only 900902,
  901102, 901202, 902002, 902102 exist).
- This is the only completed puzzle in the session whose chain maps to zero authored
  reward anywhere in `tasks.json` / `collection.json` / `drops.json`.

### Scatter board 209011 follow-up (resolved, no defect)

The earlier suspicion that child 1000000060 (cfg 11010) paid nothing was a search-window
miss: at **2,359,359 ms** the same burst carried `SC_MONEY_UPDATE`, `SC_PLAYER_LEVEL_DATA_NTF`,
`SC_ITEM_BAG_CHANGE_NTF` and `SC_AWARD_SHOW_NTF` with [(770002,5),(11201001,2),(12220001,2),
(1,1000),(770004,10)] — rewards were delivered normally.

## Conclusion

There is no universal "puzzle completion reward" in the server model: rewards come only
from task `reward` or `unlock_type 2` collections. For 11214601 the authored reward
(chest 105043) was paid, though its unlock fired on the step's `fail_action` acceptance
at 835,279 ms, before the puzzle finished at 895,185 ms. For 11421104, nothing in the
locally available authored data pays it.

Status:
- **Evidence-blocked** for `inst_id 11421104` / root UID 1,142,110,400, block
  100001004002, task 9013, 2,124,440 ms. Needs either an official capture of a type-0
  puzzle finish showing whether `22504(state 1)` is followed by 10212/10217/10404, or an
  authored puzzle-reward table (`p_puzzleinstancetable` was not extracted; referenced
  by `recon/hotfix_table_list.txt`). Do not invent reward IDs.
- **Observation to confirm officially** (not changed): `unlock_task_collection_step`
  matching on `ad.step_id` unlocks step-tagged collections on the fail_action
  acceptance too. If official unlocks only on the successful action, the fix is to key
  the unlock on the accepted action being the success/necessary action of that step; a
  regression should cover fail_action not unlocking. Left unchanged pending evidence.

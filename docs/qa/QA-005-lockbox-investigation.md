# QA-005 investigation — "Challenger's Lockbox" cannot be accessed

Read-only investigation. Sources: `captures/mitm-1798344133-2.timeline.json`,
`recon/tables*` (binary UE DataTable dumps), `recon/scripts_src/*.lua`,
`data/collection.json`, `data/collect_tester5.json`, `data/interact_tester5.json`,
`crates/tinsley-server/src/{gateway.rs,proto.rs}`.

## Two distinct systems

| System | Where | Server involvement |
|---|---|---|
| **Safe / Puzzle** (passcode widget `UMG_SafeDepositBox_Main`) | client-local (`s_CSM_Safe_SafeSystem.lua`); spawned from task-persistent Puzzle rows (`ETaskObjectSystemType.Puzzle`, instance id `TaskID+TaskType+Index`) or world puzzle instances; password compared client-side to `C_SafeTable.Password`; **no Safe packet on the wire** | only task state and InteractState 22502–22507 (persisted list/echo; deletes always 4703) |
| **LockPicking** (`P_LockInstanceTable` pins) | client UI `UMG_Lockpick_Main`, opened from a collection object with `CollectUnlockType=3` reaching `StartLockPickingStateID`; client sends `23960` data req then `23962` pin actions | server handles only 23960 → hardcoded 23961; no 23962/23963 handler, no `P_LockInstanceTable` data, no unlock path for `unlock_type 3` |

Localization `c_en.data` ids `1831300001..1831300008`: "Find the Passcode to the Silver
Lock", "Collect nearby clues to uncover the safe's passcode.", "An enigmatic noble placed
a safe here and challenged all to try and crack his lock…", "Select a Password", "Swap",
"Cancel", "Safe", **"Challenger's Lockbox"** — a contiguous block bound by the
SafeDepositBox UI (`c_UMG_SafeDepositBox_Main.lua:30-34`). No extracted table other than
`c_en.data` references `1831300008` (full varint scan across `recon/tables*`), so the
name linkage is probable but not proven without the unextracted interaction/name tables.

## What the capture proves

- Three `CS_LOCK_PICKING_DATA_REQ` (23960) at 192,116 / 1,794,246 / 2,710,229 ms (each
  part of a login/map bootstrap burst right after `20100` collection list), each answered
  by the hardcoded 23961 `{level:1, pin_info:{quality:1,count:4,durability:100,
  max_count:5,max_durability:100}}`. **Zero** 23962/23963/23964 in the whole session.
- Constabulary window 1,267,044–1,785,775 ms (map 209001001001, task 11005): zero 2396x,
  zero 20102/20103, zero 22504/22505. The working combination lockbox therefore generated
  **no server traffic** — it is the client-local Safe/Puzzle.
- **Constabulary safe proven:** `c_taskpersistenttable_questmain.data` (identical in
  tables7) has 3 rows for TaskID **91004**, TaskType 1, Index **66**, MapID **209**,
  SystemType **5 (Puzzle)**, TemplateID **10004502**, StartState 1/2/3 over StepID_Start/
  End 91004001–91004039 (ids 910040004/5/6). Instance id `%s%02d%02d` → **910040166**,
  exactly the inst the client deleted via `CS_INTERACTSTATE_DEL_REQ` (22506) at
  1,463,386 ms (server replies 4703 by design, `proto.rs:1761-1766`). Task 91004 runs
  587,422→1,785,848 ms with 42 updates; the safe opens from the client task-persistent
  row with no Safe message. `C_SafeTable` is not extracted (listed in
  `recon/hotfix_table_list.txt:86393`), but the UI opening proves a row exists for
  10004502.
- **The 16 hub lockboxes are LockPicking:** `P_WorldCollectObjTable` has exactly 16 rows
  with `CollectUnlockType=3`, `UnlockParam` 30001–30015, templates 6203/6204, blocks
  100001001001–100001004002 (matches `collection.json` 16 unlock_type-3 entries). None
  appear in the 39 `20102` operations. `CollectUnlockType {BattleWin=1, TaskStepFinish=2,
  LockPicking=3}` (`DataEnumTypeConfig.lua:721-725`); client opens LockPicking when the
  interacting object reaches `StartLockPickingStateID` (`lt_BW_CO_Instance.lua:287-297`),
  reading `P_LockInstanceTable` (`s_CSM_LPUI_FlowSystem.lua:112`); on success it sends
  `20102`. Server `collect_world_unlocked` handles only unlock_type 0/1/2
  (`gateway.rs:540-546, 401-402`) and the collection operate rejects locked type-3
  objects.
- `SC_INTERACTSTATE_ALL_DATA_RSP` (22503) payloads contain only inst_ids 205001001001
  (reset state 20501), 11121007, 11411303, 11411001, 11214601, 11421104 — no hub
  lockbox instance. `22506` deletes (910040166, 114212010201, 110080105) all get 4703.

## Classification of the reported failure

- If the object the user calls "Challenger's Lockbox" is one of the 16 hub
  `unlock_type 3` lockboxes (most consistent with "combination interface could not be
  used" while the Constabulary *safe* worked), the failure is the **LockPicking system
  gap**: the server never opens the pin interface path (hardcoded 23961, no 23962/23963
  handler, no `P_LockInstanceTable` data) and has no unlock path for `unlock_type 3`
  collections; `20102` on the locked object is rejected without state change.
- If it is a Safe puzzle (per localization title), then its failure must come from a
  missing `C_SafeTable` row for its PuzzleID or a missing puzzle-instance spawn
  (task-persistent row/map streaming), both outside the extracted local data.
- Disambiguation needs the object's uniq/uid, map/block, and what UI (Lockpick vs Safe)
  appeared or failed to appear. Precise recording requirement: an official capture or
  screen recording of interacting with this lockbox showing the collection list entry
  (uniq/status), the 2396x request/response sequence and UI outcome; plus an authorized
  data dump of `p_lockinstancetable`, `c_safetable`, `p_puzzleinstancetable`,
  `c_puzzleinteractingobjecttable`.

## Locally actionable vs evidence-blocked

- Evidence-blocked: exact `Challenger's Lockbox` identity and any reward/password config
  (do not invent combinations or rewards).
- Locally actionable if a lockpicking capture exists (none locally): implement 23962
  → 23963 and `SC_LOCK_PICKING_UPDATE_NTF`, stop hardcoding 23961, read
  `P_LockInstanceTable` rows, and add unlock_type 3 handling in collection operate so
  success unlocks the object and allows `20102`. Without pin/durability config data and
  an observed 23962/23963 exchange, implementing it would guess protocol semantics —
  left out of this stabilization batch.

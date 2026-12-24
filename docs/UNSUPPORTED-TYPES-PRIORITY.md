# Unsupported `server_target_type` priority report

Snapshot: `HEAD ff1496f` (`feature/official-gameplay-systems`). This is a read-only
research report. Uncommitted working-tree edits observed while researching were not
counted as implementation or evidence.

Sources used:

- `data/tasks.json` (472 tasks, 4,399 steps, 6,584 actions)
- `tools/capture/quest_support_matrix.json`,
  `tools/capture/quest_compatibility_scan.py`,
  `docs/reports/quest-compatibility-report.{json,md}`
- `data/case_catalog.json`, `docs/CASE-CATALOG.md`
- `data/progression.json`, `data/gameplay.json`, `data/items.json`, `data/npcs.json`,
  `data/collection.json`
- `recon/scripts_src` (notably `s_Common_TS_TaskInfoSystem.lua`, letter/affinity Lua)
- `recon/qyokala/docs/QUEST-ACTIONS.md`, `CASES.md`, `AFFINITY.md`, `GAMEPLAY-SYSTEMS.md`
  (derived predecessor notes; not official server code)
- 14 official captures under `captures/*.timeline.json`; only
  `mitm-1797997335-1` (long official session) contains task frames for these types.

`docs/QUEST-ACTIONS.md` does not exist at the repository root; the referenced
document is `recon/qyokala/docs/QUEST-ACTIONS.md`.

## Method and ranking rules

Counts are computed from `data/tasks.json`:

- **normal actions** are listed in a step's `actions` list;
- **fail actions** are `steps[*].fail_action` targets (currently `rollback_on_abandon`
  only reads the `fail_action`/`rollback_step` fields; it never executes the action id);
- **orphan actions** exist in `actions` but are referenced by neither a step action nor
  a `fail_action`;
- **main** quests are prologue `10001` and 5-digit `110xx` main quests; **gate** quests
  are the `999xx` tasks linked into the main chain; **side** covers character, region,
  affinity, case and other branches.

Priority definitions:

| Tier | Meaning |
| --- | --- |
| P0 | Hard-blocks main-story progression at a necessary step, with official capture evidence or sufficient derived/table evidence to implement and verify now |
| P1 | High-value side/character/affinity chain or high-volume side family; strong evidence, low/medium complexity, or must be investigated before implementation |
| P2 | Side-only, small/optional, or semantics still unrecovered; implement after P0/P1 |
| P3 | Dormant, tiny, or insufficient evidence; defer |

**Softlock risk** means the client treats the non-zero `server_target_type` action as a
server wait; at HEAD an unsupported necessary action stays at the barrier and blocks
that step/quest. "High" = necessary main-story step; "medium" = necessary side/character
chain; "low" = optional, fail-only, or orphan.

## Executive ranking

| Rank | Type | Normal / fail / orphan actions | Quests (main / gate / side) | Meaning & evidence quality | Official capture | Softlock | Complexity |
| ---: | ---: | --- | --- | --- | --- | --- | --- |
| 1 | 3 | 7 / 0 / 0 | 1 / 0 / 6 | Wait for ownership; derived rule (`QUEST-ACTIONS.md`) + official proof | Yes: `1100206101` | High | Low–Medium |
| 2 | 52 | 1 / 0 / 0 | 1 / 0 / 0 | `server_param1=202` resolves to shop 202; official completion coincides with `10403 SC_SHOP_BUY` for shop 202 | Yes: `1100304000` | High | Low |
| 3 | 18 | 31 / 0 / 0 | 7 / 0 / 16 | Wait for case stage; `server_param1` is a `P_CaseStageTable` id in all rows; official proof | Yes: 4 actions | High | Low |
| 4 | 6 | 7 / 0 / 0 | 0 / 7 / 0 | Wait for team level; derived rule + official proof on `99988` | Yes: `999880100` | High | Low |
| 5 | 31 | 5 / 0 / 0 | 4 / 0 / 0 | Map id + NPC id params; official auto-completion on step entry; exact condition unconfirmed | Yes: 3 actions | High | Low–Medium |
| 6 | 41 | 7 / 0 / 0 | 0 / 0 / 7 | Wait for specific letter reply option; derived + official proof (`23005` reply -> `10302`) | Yes: `4100500900` | Medium | Low |
| 7 | 42 | 1 / 0 / 0 | 0 / 0 / 1 | Wait for actual affinity gift; derived (`AFFINITY.md`) + official proof (`22306`) | Yes: `4101200301` | Medium | Medium |
| 8 | 53 | 1 / 0 / 0 | 0 / 0 / 1 | Prepare affinity quest quota; derived + official proof | Yes: `4101200300` | Medium | Medium |
| 9 | 54 | 86 / 0 / 0 | 0 / 0 / 32 | `server_param1` = existing task id, `p2=1`, `p3=0/1`; semantics unrecovered | None | Medium (side, wide) | Unknown–High |
| 10 | 50 | 4 / 0 / 0 | 0 / 0 / 4 | `server_param1` = `P_Letters` id; likely letter received/read state; exact condition unconfirmed | None | Medium | Low |
| 11 | 2 | 3 / 0 / 0 | 0 / 0 / 3 | Spend authored item pairs with rollback; derived rule only | None | Medium | Low–Medium |
| 12 | 17 | 140 total; 8 mode-2 rows | 0 / 0 / 7 for mode 2 | Default ownership implemented (132 rows); 8 explicit mode-2 rows unrecovered | None | Medium (2 quests necessary; 5 rows optional) | Medium (evidence gap) |
| 13 | 49 | 10 / 0 / 0 | 0 / 0 / 10 | `server_param1` = existing task id, `p2=1`; namespaced child semantics unrecovered | None | Medium | Medium–High |
| 14 | 27 | 3 / 0 / 0 | 0 / 0 / 3 | `p1` item id, `p2` `P_CollectionTable` id; semantics unrecovered | None | Medium | Medium |
| 15 | 51 | 3 / 0 / 0 | 0 / 0 / 3 | `server_param1` = `P_CollectionTable` id; semantics unrecovered | None | Medium | Medium |
| 16 | 23 | 2 / 175 / 10 | 0 / 0 / 2 normal; 8 main tasks carry it as fail_action target | `server_param1` equals action `map_id` (100/234/262) in all 187 rows; likely map target; unrecovered | None | Low currently (fail ids not executed) | Unknown–High |
| 17 | 33 | 1 / 0 / 0 | 0 / 0 / 1 | `p1=0,p2=0`; insufficient evidence | None | Medium | Unknown |
| 18 | 37 | 1 / 0 / 0 | 0 / 0 / 1 | `p1=2`; insufficient evidence | None | Medium | Unknown |
| 19 | 43 | 1 / 0 / 0 | 0 / 0 / 1 | `p1=0`; insufficient evidence | None | Medium | Unknown |

## P0 — main-story blockers

### 1. Type 3 — wait for ownership (7 normal actions, 7 quests)

- **Main blocker:** `11002` step `11002061` action `1100206101`
  (`server_param1=11041004`, `server_param2=1`). This is the final step of the
  Mind Palace main quest; `docs/MIND-PALACE-AUDIT.md` already notes that `11002`
  cannot be claimed complete because of this action.
- **Side uses:** `31001`, `31037`, `31116`, `80101`, `80103`, `80107`.
- **Params:** 7 distinct item ids:
  `11041004`, `21700078`, `21700079`, `21700080`, `21700074`, `21206013`, `41030004`.
  `p2` is `1` everywhere.
- **Semantics:** `QUEST-ACTIONS.md` derives type 3 as "wait for actual ownership"
  across stacks, wallets, owned characters, equipment/motive instances and supported
  permanent unlocks; qyokala implemented that rule.
- **Ownership trap:** `11041004` is not a normal bag stack. In
  `data/progression.json["items"]`, it is `show_type: 6`, `use_type: 6`,
  `param: [1004]`, `auto_use: true` — it unlocks character `1004`. A naive
  `bag_count(11041004) > 0` check would never satisfy the `11002` step. The
  implementation must resolve auto-use character unlock items to owned character
  state, and more generally handle the four `show_type 22`, `use_type 14`,
  `param: [2]` items (`21700074/78/79/80`) plus ordinary bag items
  (`21206013`, `41030004`).
- **Official evidence:** `mitm-1797997335-1` at 817598 ms: step `11002061` enters
  with `1100206100` (optional) and `1100206101`; server pushes `10302` progress 1 for
  `1100206101`, immediately finishes `11002` (`updateType 2`) and starts successors
  `11003` and `99971`. The client's lagging `10303` is then acknowledged normally.
- **Impact / softlock:** High. Blocks completion of `11002` and therefore the main
  story chain; six side quests also affected.
- **Complexity:** Low–Medium. Existing bag/roster/progression state is sufficient;
  main work is a shared `owns_item_or_unlock(item_id)` helper and pushing completion
  without waiting for a client `10303`.
- **Verification needed:** official capture for `21700074/78/79/80` ownership shape
  (bag vs equipped instance) before enabling those side actions; `11041004` can be
  tested against the known character-1004 unlock path.

### 2. Type 52 — `server_param1=202` (1 action, main quest `11003`)

- **Main blocker:** `11003` step `11003040` action `1100304000`
  (`server_param1=202`, `p2/p3` empty, `necessary=true`). `11003` is the next main
  quest after `11002`; this step precedes `11003220` (type 18).
- **Param resolution:** shop `202` exists in `data/progression.json["shops"]`
  (`{"id": 202, "type": 1, "groups": [20100, 20200], ...}`) with goods `20100001`
  and `20200003`. `202` is also the shop id the official session queries/buys from.
- **Official evidence (strong circumstantial, semantics not documented):**
  `mitm-1797997335-1` enters step `11003040` at 940790 ms (also `20007` time slip
  to 720 and feature unlocks). At 944163 ms the client requests shop `202` goods;
  at 952395 ms it sends `10402 CS_SHOP_BUY` for shop `202` (`goods 20200003` x1 and
  `20100001` x1); at 952529 ms the server replies `10403 SC_SHOP_BUY`, emits money/
  buff/attribute frames, and in the same batch pushes `10302` progress 1 for
  `1100304000` and advances to step `1100305`. The client's later `10303` gets `1202`
  as a lagging report. No other client task report triggered this completion.
- **Semantics status:** derived hypothesis is "wait for a purchase at shop 202"
  (possibly a specific shop or any purchase in that shop). It must not be treated as
  proven; one targeted verification (buy at a different shop and observe no
  completion; buy again at shop 202 and observe completion) is the shortest path.
- **Impact / softlock:** High. Single action, but it is a hard barrier on main quest
  `11003` before the type-18 step.
- **Complexity:** Low if wired to the existing shop purchase handler (tinsley has
  shop/shop_goods state and purchase replies). Need a server-side purchase event or
  condition persisted across relog; do not complete merely on opening shop 202.

### 3. Type 18 — wait for case stage (31 actions, 23 quests: 7 main, 16 side)

- **Main quests/steps:**
  - `11003` `11003220` -> stage `1002103` (case `1002`, Auto)
  - `11004` `11004012` -> `1003101`, `11004054` -> `1003102`, `11004057` -> `1003103`
  - `11007` `11007008` -> `1003104`
  - `11010` `11010070` -> `1004102`
  - `11020` `11020050` -> `1005103`, `11020059` -> `1006103`
  - `11028` `11028013` -> `1006108`
  - `11031` `11031045` -> `1002106`
- **Side uses:** `30305`, `30310`, `31011`, `31117`, `70100`, `70112`, `80114`,
  `80215`, `80301`, `80438`, `80501`, `80601`, `80701`, `80802`, `80901`, `81301`.
- **Params/table evidence:** `server_param1` resolves to a valid `P_CaseStageTable`
  id in all 31 rows (`data/case_catalog.json` invariant passes). 30 of 31 stages have
  `advance_type_name = Auto` (1); the exception is stage `1006108` used by
  `1102801300`, which has `advance_type = 4`, an enum value not recovered
  (`docs/CASE-CATALOG.md` gap).
- **Semantics:** `docs/CASE-CATALOG.md` labels type 18 "undocumented stage actions";
  `recon/qyokala/docs/CASES.md` documents types 7/8/17/34/35/36 but not 18. Param
  resolution plus official behavior supports "wait for the referenced case stage to
  finish", analogous to type 36's stage wait but with only a stage id.
- **Official evidence:** `mitm-1797997335-1`:
  - 10709 `SC_Case_Update_Ntf` for case `1002` carries `finished_phase 1002103`;
    in the same timestamp the server pushes `10302` progress 1 for `1100322000` and
    advances `11003` from `11003220` to `11003221`. The client's lagging `10303` gets
    `1202`.
  - `1100401200`, `1100405400` and `1100405700` (stages `1003101-1003103` of case
    `1003`) also complete server-side and are acknowledged.
- **Impact / softlock:** High. Seven main quests and 16 side quests; the `11003` and
  `11004` occurrences sit directly on the main path.
- **Complexity:** Low. `cases.rs` already maintains `finished_stages` and
  `ending_phases` and has `stage_wait_satisfied(case_id, stage_id)` for type 36;
  type 18's stage id can resolve its case id from the catalog. Main work is a
  `stage_wait_by_id` check, wiring the type into `evaluate_case_action` and
  `server_action_type_supported`, and pushing completion when the case stage finishes.
- **Shared dependency:** Requires the case/clue/stage engine to actually complete
  Auto stages (clue placement/deduction). Stage `1006108` also needs the unrecovered
  `advance_type 4` semantics before `11028`'s step can complete.

### 4. Type 6 — wait for team level (7 actions, all main gate tasks)

- **Quests/actions:** `99987` (p30), `99988` (p16), `99989` (p20), `99991` (p26),
  `99992` (p27), `99993` (p30), `99994` (p34). All `999xx` tasks are linked into the
  main chain: `99988` next `[11004, 11009]`, `99989` next `[99992]`, `99991` next
  `[11010]`, `99993` next `[11020]`, `99994` next `[11036]`.
- **Semantics:** derived rule `QUEST-ACTIONS.md`: "compare authored threshold with
  persisted team progression." Matches `pstate.team_level` in `progression.rs`.
- **Official evidence:** `mitm-1797997335-1` at 1875518 ms: server pushes `10302`
  progress 1 for `999880100` (p16), then finishes `99988` (`updateType 2`) and starts
  `11004` and `11009`. At that point the official session's team level has reached the
  threshold (session goes from team level 6 toward 17).
- **Impact / softlock:** High. Without type 6, `99988` never finishes and main quests
  `11004`/`11009` never start; the later gate tasks similarly guard `11010`, `11020`,
  `11036` and the `99989 -> 99992` chain.
- **Complexity:** Low. `team_level` is persisted and synced. Evaluate on step entry,
  login, and team-level/exp change; emit `10302` progress + next step server-side
  (official does not wait for a client `10303`). Watch for the gate threshold being
  reached before the step activates; evaluation on step entry/login covers that.

### 5. Type 31 — map + NPC state/arrival (5 actions, 4 main quests)

- **Main uses:**
  - `11004` `1100407200` (`p1=''`, `p2=12020016`)
  - `11009` `1100900600` and `1100901100` (`p1=100001001001`, `p2=12020016`)
  - `11012` `1101200500` (`p1=''`, `p2=13020005`)
  - `11023` `1102301701` (`p1=''`, `p2=12020016`)
- **Param resolution:** `p2` values are `data/npcs.json` ids: `12020016` is on map
  `100001001001`; `13020005` is on map `100001002001`. `p1`, when present, is the
  map id. No `p3` values.
- **Official evidence:** `mitm-1797997335-1`:
  - `1100900600` completes immediately when step `11009006` enters
    (server pushes `10302` progress 1 plus next step `11009016`).
  - `1100901100` completes at `10015 CS_FINISH_ENTER_MAP` for `100001001001`
    (server pushes `10302` updateType 3 progress 1 plus next step `11009012`).
  - `1100407200` completes immediately when step `11004072` enters.
  - `1101200500` and `1102301701` were not observed in the captures.
- **Semantics status:** qyokala groups 31 with "environment/restrictions" derived
  mappings; params and official behavior indicate a server-side map/NPC state or
  arrival predicate that is already satisfied when the step is entered. Exact
  condition (NPC presence, NPC state, map arrival, or always-true at matching map) is
  **not confirmed**. Do not implement as unconditional success; verify with a capture
  where the NPC is absent or on a different map.
- **Impact / softlock:** High. Blocks four main quests (`11004`, `11009`, `11012`,
  `11023`) if left unsupported.
- **Complexity:** Low–Medium once the predicate is confirmed. NPC/map data is in
  `data/npcs.json`; server map state exists; no new protocol is obviously needed.

## P1 — high-value side/character chains and high-volume investigation

### 6. Type 41 — wait for a specific letter reply (7 actions, 7 side quests)

- **Quests:** `41002`, `41004`, `41005`, `111001`, `111005`, `111008`, `111014`
  (all one action each).
- **Params:** `p1` is a `P_Letters` row id (`31150008/14/07/09/66/58/74`). All seven
  letters have `Event=3` (`LetterTriggerType.TaskRecv`) and `TriggerIntArgs` naming
  the owning task. `p2` equals a `p_letter_replycontent` `OptionId` for six rows
  (`6001`, `34001`, `5001`, `24001`, `20001`, `28001`), matching `ReplyTemp * 1000 + 1`.
  The `111001` row has `p2=0` even though letter `31150009` has `ReplyTemp=46` with
  option `46001` — an authored-parameter caveat; do not guess whether `0` means "any
  reply".
- **Semantics:** derived rule: wait for the authored letter reply option.
- **Official evidence:** `mitm-1797997335-1`: letter `31150007` is delivered with
  `23002 SC_LETTER_RECV_NTF` at 1600097 ms when task `41005` starts; client reads it
  (`23003`) at 1748371 ms and replies with `option_id=5001` via `23005` at
  1751705 ms; `23006` reply response arrives at 1751848 ms together with `10302`
  progress 1 for `4100500900` and advance to step `41005001`.
- **Impact / softlock:** Medium. Side/character and affinity tutorial chain:
  `41005` is a successor of main `11003` and leads to `41012` (types 42/53);
  `41002` leads to `41006` (type 33); the `111xxx` tasks are character/affinity
  stories.
- **Complexity:** Low, because tinsley already implements letters
  (`systems_world.rs` 23000-23010, persisted `letters_read`/`letters_replied`).
  Main gaps: (a) story-letter delivery on `Event=3 TaskRecv` (`23002`) is not emitted
  on task receive; (b) action evaluation needs to check
  `letters_replied` contains `(p1, p2)`. Also verify reply option validation and
  notification ordering.
- **Shared dependency:** the letter delivery trigger is shared with type 50.

### 7–8. Types 42 and 53 — affinity gift wait + quest quota (quest `41012`)

- **Rows:** both in `41012` step `41012003`: `4101200300` type 53
  (`p1=1004`, `p2=1`, `target_type 35`, `client_param1=10902`) and `4101200301`
  type 42 (`p1=1004`, `p2=''`). `1004` is the affinity character id used by the
  guide.
- **Semantics:** `recon/qyokala/docs/AFFINITY.md` documents quest `41012` precisely:
  type 53 prepares the authored gift quota once when step `41012003` enters; type 42
  waits for an actual native gift (`22306`) that consumes an allowance from that
  quest; preparing quota must not complete the guide. The client guide completion
  (`10902`) is still required.
- **Official evidence:** `mitm-1797997335-1`:
  - At 1807920 ms step `41012003` enters with `4101200300` already progress 1
    (quota prepared server-side). The client's later `10303` for `4101200300` gets
    `1203`.
  - At 1828971 ms the client sends `22306 CS_REQ_AFFINITY_GIFT` (items `21900006`
    x1, `21900001` x1). At 1829120 ms the server pushes `10302` progress 1 for both
    `4101200300` and `4101200301` and advances to step `41012004`; `10303` for
    `4101200301` is accepted normally.
- **Impact / softlock:** Medium. Only quest `41012`, but it is the authored affinity
  tutorial at the end of the `41005 -> 41012` chain and a prerequisite for later
  affinity/character content.
- **Complexity:** Medium. Tinsley has affinity state and a `22306 affinity_gift`
  handler (`systems_world.rs`). It needs a persisted quest gift-quota record keyed by
  action/task/recipient/count, validation that a real gift consumed a quest quota,
  and `10302` progress pushing at quota prep and gift commit. AFFINITY.md notes
  dedicated quota zeroing/limits and replay protection.
- **Shared dependency:** 42 and 53 should be implemented together; 53 alone only
  prepares quota, 42 alone cannot identify the quest gift allowance.

### 9. Type 54 — task-id/flag actions (86 actions, 32 side quests)

- **Rows:** 86 normal actions, all `p2=1`; `p3=1` on 32 rows and `p3=0` on 54 rows.
  `p1` resolves to existing task ids in `tasks.json` (e.g. `70100`, `70117`,
  `70114`, `70118`, `80601`, `80602`, `80701`, `80713`, `80716`, `910004`,
  `910005`).
- **Quests:** `70106-70108`, `80358/59/97/98`, `80436/37/39/62/63/64`, `80608-80610`,
  `80702/03/26/27/28`, `80808/19`, `80909/10`, `81206/07`, `81308/09`, `81608/09`,
  `910003` — 32 side tasks.
- **Observed pattern:** multiple actions can share one step (e.g. `80608008` has
  `80601 p3=1` plus `80602/80613/80611/80612 p3=0`; `80702001` has `80701 p3=1`,
  `80713 p3=0`). This looks like a task-state predicate with a flag, not a simple
  completion wait, but the exact meaning of `p3` is **not recovered**.
- **Evidence quality:** parameter resolution only. qyokala lists 54 among its ten
  unimplemented/unknown types; no official capture contains any type-54 action.
- **Impact / softlock:** Medium but wide: 32 side region/story tasks, 86 necessary
  actions (all side; no main quest).
- **Complexity:** Investigation first; likely Medium–High because it may require
  cross-task namespace/state semantics and a shared task-linking model. Do not
  implement from parameter shape alone.
- **Shared dependency:** compare with type 15 (`p1` child task id, simple start) and
  type 20 (`p1` child task, `p2` namespace). Type 54's `p3` has no analogue in those
  rows.

### 10. Type 50 — letter state (4 actions, 4 side/character quests)

- **Rows:** `2100100200` -> letter `31150092`; `11100400200` -> `31150056`;
  `11101700101` -> `31150078`; `8080100200` -> `31150091`.
- **Params/table evidence:** all four `p1` values are `P_Letters` rows with
  `Event=3` (`TaskRecv`), no `ReplyTemp`, and `TriggerIntArgs` naming a task:
  `11010` for `31150092`, and the owning task for the other three. `21001`'s letter
  is triggered by `11010` rather than `21001` itself.
- **Semantics status:** letter-related; likely waits for a non-reply letter state
  (received vs read) because these rows have no reply option, while type 41 handles
  reply-option rows. Exact condition (letter received vs read) is **not confirmed**;
  no official capture observed these actions.
- **Impact / softlock:** Medium. `21001` is a large character/region story task;
  `111004`/`111017` are character stories; `80801` is a side quest.
- **Complexity:** Low once story-letter delivery (`23002` on TaskRecv) exists, since
  `letters_read`/letter state is already persisted. Needs a precise condition verified
  against a capture before completion logic is enabled.

## P2 — side-only, small, or evidence-limited

### 11. Type 2 — spend authored item pairs (3 actions, 3 side quests)

- **Rows/quests:** `310152000` (`31015`, four item pairs
  `21400001#1|21400002#1|21400003#1|21400004#1`), `3101704000` (`31017`,
  `21400012#1`), `3104601300` (`31046`, `21400015#1`).
- **Params/items:** all ids exist in `data/progression.json["items"]` (show types
  14/22); `p1` uses `itemId#count` and `|` separators. `target_type` is 32/70
  (client interaction), so the action is paired with an interactive NPC hand-in.
- **Semantics:** `QUEST-ACTIONS.md` derives "spend authored item pairs", validating
  the complete cost and rolling back all deductions if any component is missing;
  paired with type 1 granting the same quest items. No official capture observed.
- **Impact / softlock:** Medium (side character tasks `310xx`), 3 actions.
- **Complexity:** Low–Medium. Requires atomic multi-item deduction with rollback and
  ownership validation; bag/items persistence exists. Edge cases: duplicate client
  reports, insufficient stack, relog after deduction.

### 12. Type 17 — remaining mode 2 only (8 actions, 7 side quests)

- **Already implemented:** default ownership mode covers 132/140 actions; tinsley's
  `clues_owned_for_wait` enforces clue ownership and returns a pending barrier only
  for mode 2.
- **Remaining rows (explicit `server_param2=2`):**
  - necessary: `8043100800`, `8043100801` (quest `80431`, step `80431008`);
    `8160700200` (quest `81607`, step `81607002`)
  - optional: `8070101805`, `8120100906`, `8140100603`, `8081401908`,
    `8150100709`
  - quests: `80431`, `81607`, `80701`, `81201`, `81401`, `80814`, `81501`.
- **Semantics status:** `docs/CASE-CATALOG.md` and `CASES.md` explicitly say the
  mode-2 clue condition is unrecovered; do not treat it as ordinary ownership. No
  official action observation.
- **Impact / softlock:** Medium for two side quests (`80431`, `81607`); optional
  rows affect five others. Default mode 17 is not a blocker elsewhere.
- **Complexity:** Medium because evidence must be recovered (case clue table /
  board condition semantics), not just code.

### 13. Type 49 — task-id actions (10 actions, 10 side quests)

- **Rows:** `p1` = existing task ids `80107` (5 rows in `80101-80105`), `80210`
  (4 rows in `80201/02/04/05`), `1030401` (1 row in `41007`); all `p2=1`.
- **Evidence/status:** parameter resolution only; qyokala groups 49 with
  "namespaced children" but no per-type rule is documented in the repository. No
  official capture observation. It is distinct from type 20 (side-task completion
  wait) because the referenced tasks are standalone tasks not obviously started by
  type 15; whether type 49 starts, waits for, or checks another namespace is unknown.
- **Impact / softlock:** Medium (10 side quests, required actions).
- **Complexity:** Medium–High pending semantic evidence.

### 14. Type 27 — item + collection references (3 actions, 3 side quests)

- **Rows:** `3112201600` (`31122`: `p1=21700063`, `p2=40057`),
  `4100400700` (`41004`: `p1=21800001`, `p2=3002`),
  `8020500100` (`80205`: `p1=21700083`, `p2=40076`).
- **Param resolution:** `p1` is a valid item (`show_type 22/21`, rare 4/5,
  `hold_limit 1` for two rows); `p2` is a valid `P_CollectionTable` id. For
  collection `3002`, `DropCoreCollectionID = 21800001` equals `p1`; for `40057`/
  `40076`, `p2` rows exist but `p1` is not in `data/collection.json` (collection
  data uses template keys, not collection-table ids directly).
- **Semantics status:** qyokala lists 27 as unimplemented/unknown; no official
  capture. Collection object/table system exists in tinsley (`20100-20104`,
  `collect_<account>.json`), but the exact relation between item `p1`, collection
  `p2`, and action completion is unrecovered.
- **Impact / softlock:** Medium (3 side quests).
- **Complexity:** Medium pending semantics/state mapping.

### 15. Type 51 — collection id parameter (3 actions, 3 side quests)

- **Rows:** `8030500200` (`80305`, `p1=20002`), `8070103100` (`80701`,
  `p1=20003`), `8070700500` (`80707`, `p1=20003`).
- **Param resolution:** `20002`/`20003` are valid `P_CollectionTable` rows (both
  `AutoDestroy`, `WantedPosterUsed`, `UUID 101104003/4`, `DropID 311001`,
  `RefreshConfigID 4001`).
- **Semantics status:** qyokala lists 51 as unknown; no official capture. Likely a
  collection/wanted-object predicate, but completion condition is **insufficient
  evidence**.
- **Impact / softlock:** Medium (3 side quests).
- **Complexity:** Medium pending semantics.

## P3 — dormant, tiny, or insufficient evidence

### 16. Type 23 — map-id actions, overwhelmingly fail_action targets

- **Important count breakdown:** 187 action rows are not 187 live blockers:
  - 2 normal step actions: `2112001800` (`21120` step `21120018`, `p1=234`,
    `map_id=234`) and `7010006200` (`70100` step `70100062`, `p1=100`, `map_id=100`);
  - 175 `fail_action` targets across 25 tasks (main tasks `11002`, `11004`,
    `11007`, `11008`, `11012`, `11015`, `11018`, `11034`; side/Mind Palace tasks
    `21120`, `21135`, `21136`, `70107`, `70108`, `70112`, `70114-70118`, `70125`,
    `91001`, `91003`, `111014`, `111019`; one unresolved parent);
  - 10 orphan actions not referenced by any step or fail_action.
- **Param evidence:** `server_param1` equals the action's `map_id` in all 187 rows
  (`100`, `234`, or `262`; one row `7011200950` also has `p2=1`). In `21120`, the
  normal action uses `234` while the fail actions use `262` with rollback to
  `21120027`. Hypothesis: map destination/transfer/reset, but exact semantics are
  unrecovered.
- **Current impact:** Low. `tasks.rs::rollback_on_abandon` only checks that
  `fail_action` and `rollback_step` are non-zero; it does not execute fail_action
  ids. The two normal actions are side-only (`21120`, `70100`). Revisit if generic
  fail_action execution or map-change handling is implemented.
- **Complexity:** Unknown–High (map transition and failure semantics); defer.

### 17. Type 33 — `41006` (1 action)

- `4100600100` in side/affinity-chain quest `41006`, `p1=0`, `p2=0`, `necessary=true`.
- qyokala lists 33 as unknown; no official capture; parameters carry no id.
  **Insufficient evidence** to state a condition. Softlock: medium for `41006`
  only (which follows `41002` and grants reward `601020`).

### 18. Type 37 — `21120` (1 action)

- `2112003000` in side quest `21120` step `21120030`, `p1=2`, `necessary=true`.
  The same step also has a type 44 action to `262001001001`.
- qyokala groups 37 with "environment/restrictions" derived mappings but gives no
  per-type rule; no official capture. **Insufficient evidence**; softlock: medium
  for `21120` only.

### 19. Type 43 — `41008` (1 action)

- `4100800200` in side quest `41008` step `41008002`, `p1=0`, `necessary=true`.
- qyokala lists 43 as unknown; no official capture. **Insufficient evidence**;
  softlock: medium for `41008` only.

## Cross-cutting dependencies and traps

1. **Server-initiated completion, not client-report completion.** In official
   `mitm-1797997335-1`, types 3, 6, 18, 31, 41, 42, 52 and 53 are completed by the
   server pushing `10302` progress 1 and the next step on its own state event; the
   client's `10303` often arrives later and receives `1202`/`1203` (stale or already
   complete). Implementations should evaluate the server condition on the relevant
   event (step entry, map enter, case stage completion, team level change, gift,
   letter reply, shop buy) and push `10302`, rather than waiting for a client report
   or rejecting because the client has not reported yet.
2. **Auto-use item ownership (type 3).** `11041004` (`use_type 6`, `param 1004`) is
   consumed to unlock character `1004`; ownership must resolve to owned-character
   state, not just bag count. The other type-3 item params span ordinary bag items
   and `show_type 22/use_type 14` items; implement a category-aware ownership helper.
3. **Story letter delivery (types 41 and 50).** Letter state/handlers
   (`23000-23010`, `letters_read`, `letters_replied`) exist in `systems_world.rs`, but
   `Event=3 TaskRecv` delivery (`23002 SC_LETTER_RECV_NTF`) on task receive is not
   wired. Type 41 additionally needs reply-option matching; `111001` has `p2=0`
   while its letter's reply option is `46001`, so the `p2=0` row needs a deliberate,
   evidence-backed rule or stays pending.
4. **Affinity quest quota (types 42/53).** Both are required for quest `41012`;
   quota preparation must be persisted once per authored action/task/recipient and
   must not be satisfied by an unrelated gift or client report (AFFINITY.md).
5. **Case gaps (type 18).** Stage `1006108` (used by `11028`/`1102801300`) has
   `advance_type=4`, an unrecovered enum value; even with type 18 wired, that main
   quest step remains blocked until the stage advance type is resolved. Type 18 also
   depends on the case/clue Auto-stage completion path (`sync_auto_stages`) and
   client case operations working end to end.
6. **Type 17 mode 2 is not ordinary ownership.** Only 8 rows remain; 3 are necessary
   (`80431`, `81607`), 5 optional. Do not silently treat mode 2 as ownership; leave
   the pending barrier until evidence is recovered.
7. **Type 23 count inflation.** 175/187 rows are `fail_action` targets and 10 are
   orphans; only 2 are normal step actions. They are dormant at HEAD because
   `fail_action` ids are never executed. Do not size work from the scanner's 187
   action count alone.
8. **Collection/table ids (types 27 and 51).** `P_CollectionTable` ids
   (`3002`, `40057`, `40076`, `20002`, `20003`) and item ids resolve, but
   `data/collection.json` is keyed by template ids; the mapping from collection-table
   row to persisted world-collection state needs to be established before treating
   these as "collection collected" predicates.
9. **Task namespace links (types 49 and 54).** Both reference existing task ids.
   Type 15/20 already model main child start/wait; types 49/54 differ in parameters
   and (for 54) a `p3` flag. Reuse the task state model only after semantics are
   confirmed from an official capture or official server rule.

## Suggested implementation order

1. **Batch A (P0):** type 3 ownership helper (auto-use aware) -> type 52 shop-202
   event (verify hypothesis) -> type 18 case-stage wait (wire catalog stage id;
   handle `1006108` gap) -> type 6 team-level gate -> type 31 NPC/map predicate
   (verify exact condition first).
2. **Batch B (P1):** type 41 + letter delivery trigger -> type 50 letter-state
   condition (confirm received vs read) -> types 42 + 53 affinity quota/gift pair;
   investigate type 54's `p1/p3` task-state semantics with a targeted capture before
   coding.
3. **Batch C (P2):** type 2 atomic item spend; type 17 mode-2 evidence recovery;
   types 49, 27, 51 after capturing one representative action each.
4. **Defer (P3):** type 23 until fail_action execution/generic map transitions exist;
   types 33, 37, 43 until an official capture or recovered server rule provides
   their conditions.

## Unknowns that must not be guessed

- Exact completion predicates for types 23, 27, 31 (NPC state vs arrival),
  33, 37, 43, 49, 51, 54, and type 17 mode 2.
- Whether type 52 requires any purchase in shop 202, a specific good, or a spend
  threshold; only the official shop-202 purchase correlation is evidenced so far.
- Whether type 50 waits for letter receipt or letter read (and how
  `21001`'s letter triggered by task `11010` is evaluated).
- Whether type 41's `111001` row with `p2=0` means "any reply" or is an authored
  parameter gap (letter `31150009` has reply option `46001`).
- Semantics of case stage `advance_type=4` (`1006108`) and of the 8 type-17 mode-2
  clue rows.

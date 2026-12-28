# QA-001 / QA-002 investigation — Crime temporary team and post-combat objective

Read-only investigation from the real-client capture, official reference capture,
authored data and tracked source. Evidence: `captures/mitm-1798344133-2.timeline.json`
(main session), `captures/mitm-1798344016-1.timeline.json` (pre-session),
`captures/mitm-1797997335-1.timeline.json` (official reference), `data/map_teams.json`,
`data/tmp_teams.json`, `data/gameplay.json`, `data/progression.json`, `data/tasks.json`.

## QA-001 — Crime encounter ran with the default single-member team, not override team 8

- Login `CS_REQ_ENTER_MAP 213001001001` at 727 ms → `SC_RES_ENTER_MAP` at 730; no
  `23302/23303` temp-character frames at map entry. `SC_RES_TASK_LIST` 7,903 shows
  task 11004 at step **11004041** (action 1100404100). `SC_TMP_CHARACTER_LIST_RSP`
  7,914 lists only `inst 72230061938209429, tmp_character_id 1004001, source 1`.
- Pre-session capture: map 213 enter at 746, task at step **11004039**; 15,763
  `10303 1100403902` → step 11004040; 16,781 `10303 1100404000` → step 11004041;
  16,821 `CS_ENTER_BATTLE`. No `10132` (SET_TMP_TEAM) in either capture.
- Battle: 29,332 `CS_ENTER_BATTLE {field 1000105, type 2, play 21300301}` → 29,364
  START; battle logs (29,942…68,393) list **only `72230061938209429` (1001)** — the
  single member of default team 10.
- Authored data: `data/map_teams.json` map `213001001001` → `map_team_id 7`, default
  `team_id 10` (1004001/1001), overrides `"11004029"` → `team_id 8`
  (1008001/1001, 1008002/1004, 1008003/1006), `"11004048"` → `team_id 10`.
  `p_tmpteamtable` team 8 = [1008001,1008002,1008003], team 10 = [1004001].
- Official reference: 2,190,756 `10132 {team_type 7, src 213001001001, src_ext 11004029}`
  → 23303 del + 3×23302 add 1008001/2/3 + 10133 `team_id 8`; battle logs list all three;
  2,254,012 `10132 {src_ext 11004048}` → team 10.
- PS session `CS_SET_TMP_TEAM_REQ` only at 1,448,644 (`209001001001/91004026` → team 5
  with 3 chars) and 1,775,311 (`209001001001/91004028` → team 4 with 1004001) —
  Constabulary overrides worked; **none for 213001001001**.
- `prog_tester5.json temp_team.allocations` only has ext-0 map keys, including
  `<ROLE_ID_REDACTED>:7:213001001001:0 → 1004001`; `active` now `[]`.
- Code (HEAD at investigation 0fd4d7f; deployed binary was a6efc94 and the relevant
  `temp_team_state.rs`/`tmp_teams.rs` code is unchanged since):
  - `gateway.rs:3300-3318` `CS_REQ_ENTER_MAP`: `MAP_TEAMS...resolve(map_id, 0, gender)`
    — context hard-coded 0; the step override team 8 is only activated on explicit
    `10132` (`gateway.rs:5543-5548` → `activate_source`).
  - `temp_team_state.rs:963-1022` `sync_map_entry`: a same-map team of different shape
    is dropped and default team allocated/reused.
  - `temp_team_state.rs:694-724`: same-map different `src_ext` allocations use
    `TempSource::new(7, src, 0)` (allocation key ext 0), collapsing team 8/10.
  - No login/step reconciliation: `active_tmp_chars` (`temp_team_state.rs:1075-1077`)
    returns only the persisted top source.
- Root cause (hypothesis backed by above): the client emits `10132` only when crossing
  the authored step in-session. Resuming at step 11004029/11004041 sends none, so map
  entry resolves context 0 → default team 10 (single 1004001), missing team 8's
  companions (1008002/1008003; "Alf" name mapping not verified locally). Data note:
  `data/temporary_characters.json` defines only 4 chars / 3 teams and does not include
  1008001-3, which exist only in `gameplay.json p_tmpcharactertable`.

### Proposed smallest shared-system fixes (QA-001)

1. Resolve the map-entry temp team with the current active task step context (latest
   authored override at or before the active step) and/or preserve an already-persisted
   valid override for the current map instead of replacing it with context 0.
2. Key map-team allocations by full `(team_type, src, src_ext)` (no ext-0 collapse).
3. Reconcile the active temp source on login/step entry against the authored map-team
   override so a resumed session starts with team 8.

Regression ideas: seed 11004 at step 11004041 with team-10 state, replay login/map
213 entry without `10132` → temp list/team resolve to team 8 (1008001/1008002/1008003);
allocation-key isolation for ext 11004029 vs 11004048; reconnect returns team 8.

## QA-002 — post-combat objective timing

- Step 11004041 action `1100404100`: `target_type 1013`, `server_target_type 0`,
  `client_param1 "21300301"` — a **client-reported** battle-win action, not a server
  wait. 66,465 `CS_LEAVE_BATTLE result 1` → 66,477 `SC_EXPOSE_REGION_COUNT_CHANGE` +
  `SC_LEAVE_BATTLE`; no task frames. `CS_LEAVE_BATTLE` handler (`gateway.rs:5611-5703`)
  only updates expose count, patrol kill and collection unlock — same as official.
- 70,554 c2s `CS_TASK_ACTION_UPDATE {1100404100, progress 1}` (4,077 ms after victory)
  → 70,568 `10304` + `10302` step 11004042. Official shows the same ~4.2 s gap and
  identical reply (2,251,751→2,252,891). The 4 s is client victory→report latency.
- Later steps 11004042…11004071 are pushed in lockstep; 11004072 auto-completes a
  type 31 NPC wait at 189,109 and pushes 11004073 same burst (official identical).
- 189,170 `10303 1100407300` + `CS_REQ_ENTER_MAP 100001001001` → 189,236 11004 finishes,
  11009 starts; 189,250 `SC_RES_ENTER_MAP`; 189,251 23303 deletes the temp char.
  Step 11004073 action is `server_target_type 46`, target map `100001001001` — the
  authored map-enter wait; official also finishes only after entry.
- Minor anomaly: PS completed 11004/started 11009 at 189,236, before `SC_RES_ENTER_MAP`
  189,250, because `server_authoritative_action` (`gateway.rs:8980-8982`) excludes type
  46 so the 10303 was accepted without a map check (`gateway.rs:3436-3444`).

Conclusion: QA-002 as reported ("next objective only after teleport") is **expected
authored behavior** for the final step (map-entry wait); the immediate post-combat
objective (step 11004042) does appear right after the client's own 4 s report, matching
official timing. Only the type-46 ordering nuance could be tightened if desired.

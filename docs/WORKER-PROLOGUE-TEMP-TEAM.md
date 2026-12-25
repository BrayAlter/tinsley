# Prologue temp-team test failures (`test_prologue_flow.py`, 19 failures)

Scope: read-only diagnosis of `tools/capture/test_prologue_flow.py --suffix itestprobe01 --port 41100`
(type of failures already recorded in `docs/ALPHA-READINESS.md:79` and
`docs/OVERNIGHT-2026-12-25-REPORT.md:133`). No source, data, accounts, recordings or git state
were changed; only this report was written.

## Verdict

- **All 19 failures are a single cascading cause:** the test sends `10132` story-temp-team
  requests at task step `1000107` (fresh-account initial step), before the authored
  `[step_start, step_end]` intervals for teams 12/13. The hardened gateway classifies both as
  stale, returns `10133 result=1` with the normal team, and pushes no `23303/23302/20802`.
- **Classification:** outdated test expectation / fixture issue (test request sequence omits
  task progression). Not a regression in `81ebae2..244bcd1`, not a temp-team lifecycle defect,
  not an attribute serialization defect, not protocol ordering.
- **Verified downstream correctness:** replaying the exact same test assertions after inserting
  official-like `10303` task-action updates that advance task 10001 to step `1000139` before the
  first `10132` and to step `1000177` before the second makes both genders PASS
  (`PASS prologue-huginitestprobe02 ... temp insts=[... , ...]`, `PASS prologue-muninitestprobe02 ...`).
  That exercises `23303 -> 23302 -> 10133 -> 20802`, 13-row temp attributes, gender-adaptive
  slots and unique opaque inst ids through the real gateway path.

## Root cause evidence

1. **Test request sequence has no task progression:**
   `tools/capture/test_prologue_flow.py:76-96` sends `10001,10007,10020,10101,10015`, then both
   `10132` requests (`:84-85`), then battle requests. No `10303`/task-step request is sent.
   Added in `b07abf1` with this exact sequence; only `wait_ms/--host/--port` changed in `7771bbf`.
2. **Fresh account task state is at the first step:** `10101` initializes
   `TaskState::start(..., tasks::FIRST_TASK_ID=10001)` (`gateway.rs:4015-4019`), whose step 0 is
   `1000107` (`data/tasks.json`). Team 12 source `100010146` has `step_start=1000139,
   step_end=1000177`; team 13 source `100010135` has `step_start=1000177, step_end=1000188`
   (`data/tmp_teams.json`).
3. **Gateway rejects as stale:** `gateway.rs:4899-4933` looks up story meta, checks
   `task_type`/owning task, and calls `TmpTeam::is_active_at` (`tmp_teams.rs:78-98`) requiring
   `cur_step_position` inside `[step_start, step_end]`. Because current step is `1000107`, both
   `10132`s take the stale branch (`gateway.rs:4934-4936`), calling
   `tts::clear_source(requested)` (`temp_team_state.rs:773-806`), which returns `result=1` and the
   current (normal) team. The server log for the test run confirms verbatim:
   - `tmp team src=100010146 is stale for the current step, removing only the requested source`
     then `result=1 active=0 pushed=0`
   - `tmp team src=100010135 is stale for the current step, ... result=1 active=0 pushed=0`
   Decoded `10133` for both requests: `result#1=1, team_type#2=6, team_src={src, src_ext=1},
   cur_team team_data.team_id=1`, single owned member `inst=7362406472674001002, cid=1002`,
   12 attrib rows.
4. **Why this is the correct server behavior, not a lifecycle defect:** official client sends
   `10132` only when the persistent object enables the temp team at the authored step:
   `docs/SESSION-RETURN.md:480-496` shows task 10001 advancing through `10001390 -> 1000139` at
   171.4-171.6s and only then `10132 team_type=6 src=100010146` at 171.7s; prologue capture
   evidence in `docs/TEMP-TEAM-AND-CLOCK-EVIDENCE.md:119-128` shows the same wire shapes.
   The interval check was deliberately added by `915480b` (blame on `gateway.rs:4907-4935` and
   `tmp_teams.rs:78-98`; prior code checked only `step_end <= current`), implementing Astra gate 5
   (`docs/ASTRA-REVIEW-2026-12-24-GATES-RESOLUTION.md:41-47`). The test passed before `915480b`
   because early steps were not stale under the old one-sided check. `docs/GAMEPLAY-COMPATIBILITY.md:807`
   ("both genders pass") is stale documentation from before `915480b`.

## Failure groups (19 total, all `prologue-hugin...`, test exits at first account)

`run_one` raises on the first failing account (`test_prologue_flow.py:306-310`), so only the
gender-1 account is reported; gender-2 would fail identically. Every group below is a direct or
cascading consequence of both `10132`s returning `result=1`.

| Group | Failures | Assertions (`test_prologue_flow.py`) | Observed | Classification / cause |
|---|---:|---|---|---|
| A1. Team 12 activation | 4 | `:192-193` one 23302; `:195` tmp id 1009001; `:196` source=1; `:198` 13 attrs | `add12=[]`, `t12={}` | Outdated expectation + fixture issue: first `10132` rejected stale (`gateway.rs:4907-4936`), no `23302` emitted |
| A2. Team 12 10133 payload | 3 | `:204` team_id=12; `:206-208` member slot/cid; `:209-210` inst matches 23302 | team_id=1, member `{slot1, owned inst, cid 1002}` | Same rejection; response is normal-team `10133` from `clear_source` error path |
| A3. Team 12 20802 | 2 | `:212-215` temp inst and main inst present | `attr12=[]` | Same rejection; stale error path sets `after_reply=[]` (`temp_team_state.rs:799-801`) |
| B1. Team 13 delete old team | 1 | `:238-243` 23303 deletes team12 inst | `deleted13=[]` | Cascade: team12 never activated and team13 `10132` also rejected stale |
| B2. Team 13 pushes | 4 | `:244-255` two 23302 frames/entries; tmps `[1011001,1011002]`; source=1; inst != template | `add13=[]`, `entries13=[]`, `tmps13=[]` | Same stale rejection for src `100010135` (step 1000107 outside `[1000177,1000188]`) |
| B3. Team 13 10133 team/members/attrs | 5 | `:256-273` unique/new insts; team_id=13; members slots/cids; `attrib_data#6` inst order + 13 rows | normal team_id=1, owned member; `attrib_data` has one owned inst with 12 rows | Same rejection; 13-row check fails only because the returned normal-team main row has 12 rows (`attributes.rs` owned profile), not a temp serialization bug |
| B4. Team 13 20802 | 1 | `:274-277` temp rows first + main present | `attr13=[]` | Same rejection |

No assertion in `:162-184` (login role id, gender echo, roster) failed; no order check failed
independently (`insts13[:2] == i13` passed vacuously as `[] == []`).

## Downstream wire path inspection (confirmed correct)

- `10132` handler: `gateway.rs:4879-4986`; ordering `23303/23302` before `10133`, `20802` after
  (`:4976-4978`, `post_reply` flushed at `:7180`).
- `23300/23301`: `gateway.rs:4987-4993` returns top active temp members via
  `temp_team_state.rs:1074-1077`; `23301` builder `proto.rs:1089-1095`, `23302` builder
  `proto.rs:1098-1105`, `23303` packed builder `proto.rs:1107-1123` (one 23302 per member frame;
  packed delete is accepted by test helper `test_prologue_flow.py:222-241`).
- `23304 SC_TmpCharacter_Attr_Changed_Ntf` exists in `ProtoMsgId.lua:2968` and
  `cs_tmp_character.proto:44` but is not implemented/observed in prologue flows; `23305` does not
  exist in `ProtoMsgId.lua`/proto/gateway.
- `10133`/`cur_team`: `temp_team_state.rs:388-414` writes `team_id`, members, `attrib_data[6]`,
  liquids; `set_tmp_team_rsp_body:455-467` always writes `team_src[3]`.
- Temp attributes 13 rows: each prologue profile in `data/temporary_characters.json["profiles"]`
  has 12 rows; `attributes.rs:182-208` appends `1150` permanent liquid if missing → 13 rows for
  1009001/1011001/1011002. `attrib_rows_wire:325-337` serializes `attrib_type/base/multi/add`
  for `23302`, `10133[6]`, `20802`; `20802` set/order in `temp_team_state.rs:486-509` (temp + saved
  owned members, ascending inst id).
- `activate_source` new-source path `temp_team_state.rs:726-752`: deletes previous top via 23303,
  emits one 23302 per member, allocates opaque inst ids not equal to template ids
  (`allocate_members:223-284`), saves allocation keyed by role+source.

## Recent commits `81ebae2..244bcd1`

`git log --oneline 81ebae2..244bcd1` (12 commits) touches no temp-team implementation file:
`temp_team_state.rs` and `tmp_teams.rs` are unchanged. Gateway changes in that range are
`73598c6` (type-36 wait gating / `progress_server_waits`), `7771bbf` (collection unlock,
expose counts on battle leave, side tasks/waits) and `244bcd1` (side-task successor
reconciliation/case publish) — none overlap the `10132` block (`gateway.rs:4879-4993`),
`23300-23303`, or `20800-20802` handlers. `attributes.rs` in `7771bbf` only adds three unused
source enum constants (`attributes.rs:87-93`); `proto.rs` changes are unrelated constant/tests;
`progression.rs` adds new state fields, not `temp_team`. `test_prologue_flow.py` changes in
`7771bbf` are only `wait_ms 15->80` and `--port/--host`. The failure cause was introduced by
`915480b` (2026-12-24), which predates `81ebae2`, and was already documented as open in the
baseline report.

## Minimal recommended fix

**Fix the test fixture (`tools/capture/test_prologue_flow.py:68-97`), not the server.**

1. Before the first `10132` (`:84`), send `10303` `CS_Task_ActionUpdate` (`fv(1, action_id) +
   fv(2, 1) + fv(3, 1)`) for every action of task 10001 steps from index 0 up to (excluding)
   step `1000139` (26 actions for the current table; this drives `1000107 -> ... -> 1000139`).
2. Before the second `10132` (`:85`), send `10303` for every action of steps from `1000139`
   up to (excluding) `1000177` (44 actions; drives current step to `1000177`, matching
   `docs/SESSION-RETURN.md:480-496`).
3. Add an assertion that decoded `10133` `result#1` is absent/0 (the current test does not check
   `result`, so a rejected request looks like a normal-team success). Optionally assert the
   `10302` current step is `1000139` / `1000177` before each `10132`.
4. Update stale docs: `docs/GAMEPLAY-COMPATIBILITY.md:807` and the open-failure notes in
   `docs/ALPHA-READINESS.md:79` / `docs/OVERNIGHT-2026-12-25-REPORT.md:133` after the test passes.

This exact modification was verified out-of-tree: with the 26 + 44 synthetic `10303` updates
inserted, both `prologue-hugin` and `prologue-munin` PASS all 19 previously failing checks with
`rows=4`. Do not relax the gateway stale interval; official client only requests temp teams
inside the authored step window and Astra gate 5 requires interval validation.

**Secondary test-harness nit:** `run_one` cleans only `ROOT/data` (`test_prologue_flow.py:103-110`),
not the server's actual `TINSLEY_DATA_DIR`. When run against the scratch test server (`41100`),
synthetic `prog_/progress_/events_/mail_/newbie_` files for the probe account are written to
`C:/Users/brian/AppData/Local/hermes/cache/scratch/tinsley-test-data` and must be cleaned
manually (probe artifacts from this investigation were removed).

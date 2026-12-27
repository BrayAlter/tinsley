# QA-008 / QA-009 investigation — missing side-quest waypoints and client black screen

Read-only investigation from real-client MITM capture and tracked source
(read-only; no code change in this note). Evidence: `captures/mitm-1798344133-2.timeline.json`
(main session, t_ms 0–2,880,267), `captures/mitm-1798347086-3.timeline.json` (reconnect),
`data/logs/mitm-*.log`; code `crates/tinsley-server/src/{gateway.rs,proto.rs,tasks.rs,progression.rs}`.

## Proven facts

### Newly unlocked side tasks (after 11007 step 11007020)

At 2,744,823 ms `finalize_finished_tasks` (`gateway.rs:8415-8578`) →
`start_parallel_successors` (`gateway.rs:8528`, emit `gateway.rs:8330-8362`) emits six
`SC_NTF_TASK_PROGRESS_UPDATE` (10302) updateType=1 frames for `11007.next`
[31001, 31017, 41004, 70100, 99991]: **31001 twice (byte-identical duplicate),
31017, 41004, 70100, 99991** (capture events #11506–#11511). Same ms:
`SC_TASK_ACCEPT_INFO_NTF` type 4 only removes 11007. No type-1/2 accept-info NTF,
no `CS_REQ_TASK_LIST`/`CS_TASK_ACCEPT_INFO_REQ`/`CS_MAP_GET_ALL_TARGETS`/`CS_NPC_POS_REQ`
followed in session 2. (`data/tasks.json` `11007.next = [31001,31017,41004,70100,99991]`.)

### QA-009 root cause — malformed `SC_TASK_GET_RSP` (10319)

- `gateway.rs:5815-5835`: `CMD_CS_TASK_GET` only returns real data when
  `want == 0 || task_state.task_id == want` (the single **main** task). Any side task
  falls to `proto::sc_task_get_rsp(&[])`.
- `proto.rs:1577-1584`: always writes `put_bytes_field_always(&mut entry, 2, task_data)`,
  producing wire `12 02 12 00` — one `tasks` entry holding a **zero-length Task
  submessage** (task_id 0, no current_step).
- Observed in capture: 2,749,586 `CS_TASK_GET_REQ 31017` → 2,749,588 `12021200`;
  2,830,832 → 2,830,833 `12021200`; after restart 12,673 → 12,673 and 160,486 → 160,488
  still `12021200`. For main tasks (official captures, e.g. mitm-1797929621 934,460)
  the RSP is a full `{task_id, task_type, current_step{step_id, actions}, is_activated}`.
- Black-screen timeline: 2,829,677 `CS_TASK_CANCEL_TRACK 31017` → 2,829,694 echo;
  2,830,240 `CS_TASK_TRACK 31017` → 2,830,254 echo; 2,830,832 TASK_GET → 2,830,833
  empty record. After that until capture end 2,880,267 the client sends only UDP
  keepalive, TCP pings, 5 s `CS_NEWSPAPER_ALL_REQ`, and a settings message; no further
  gameplay request. First-ever track of 31017 (2,749,540 → empty RSP 2,749,588) did
  not crash, so the untrack→retrack with an unresolvable task detail is the trigger
  (hypothesis: nav/world rebuild dereferences the zero-length Task). Server state
  survived full client restart; reconnect capture reproduces the same empty RSP.
- Session 3 reconnect `SC_TASK_TRACK_DATA_RSP` (8,463) lists 11002, 99988, 99991, 31017
  (stale finished 11002 still tracked). `SC_RES_TASK_LIST` (8,461) does contain
  31001, 31017, 41004, 70100, 99962, 99991; `SC_TASK_ACCEPT_INFO_RSP` excludes them
  (no `task_accept` rows authored for these).

### QA-008 contributing facts

- `SC_TASK_TRACK_RSP` is an echo for every task (`gateway.rs:7464-7492`); identical
  bytes for working 11007/11008 and failing 31017. Not the differentiator.
- `CS_MAP_GET_ALL_TARGETS` is **not implemented** — falls to the generic `cmd+1`
  empty fallback (`gateway.rs:7724-7729`); 0 non-empty bodies across all 21 local
  timeline captures, including working tasks ⇒ not the QA-008 differentiator.
- `SC_NPC_POS_RES` empties at 1,270,280 and 2,560,821 are legitimate (`data/npcs.json`
  has no NPC on those map ids).
- First-step action targets in `data/tasks.json`: 31017 step 31017001 `target_type 27`
  (no params; task-spawned collect source), 41004 `type 29` param 51815, 70100 `type 32`
  param 701000101, 99991 `server_target_type 6` + `type 32`×2; only 31001 step 31001001
  is `type 1` with world coordinates. "No waypoint" is therefore partly data-consistent
  for non-positional first steps, and the client's `CS_TASK_GET` detail lookup for
  31017 returns the malformed record instead of the real step. Whether official
  displays a waypoint for type 27/29/32 first steps needs an official observation.

## Proposed shared-system fixes (implemented separately)

1. `gateway.rs` `CMD_CS_TASK_GET`: resolve every requested task id against the main
   task and `pstate.side_tasks` (`SideTask::to_state()` → `encode_task_data`), honour
   requested task_type, reply with only found tasks; never emit a zero-length Task.
2. `proto.rs` `sc_task_get_rsp`: skip empty task payloads; return an empty body when no
   task is found (keep non-empty byte shape unchanged).
3. Deduplicate the double 31001 UPDATE_NEW if a clear emit guard exists; keep ordering
   deterministic.
4. Optional: prune finished tasks from persisted `tracked_tasks`.
5. `CS_MAP_GET_ALL_TARGETS` implementation only if an official non-empty sample exists
   (none locally) — otherwise stays out of scope.

## Regression test ideas

- `sc_task_get_rsp(&[])` must be empty (no `12 02 12 00`).
- Side task 31017 TASK_GET returns task_id 31017, task_type 1, step 31017001, action
  3101700100; unknown id returns no tasks.
- Reconnect/tracking: completed task is not restored as tracked.
- Real-client: after 11007 finishes, track each new side quest, untrack/re-track 31017
  without black screen; capture must show no `12021200`.

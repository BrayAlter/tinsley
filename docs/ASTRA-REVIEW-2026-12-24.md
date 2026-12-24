# Independent architecture review (read-only, 2026-12-24)

Reviewer: GPT-6.3 Astra via Hermes delegation `deleg_d108b0ad`, read-only at commit
`1326cae`. 20 API calls, 481.91s. No files edited by the reviewer. Full conversation trace
remains in local Hermes cache; this document preserves the actionable findings.

## Confirmed findings and disposition

### P0 type 15 child-task lifecycle (implemented in batch 2)

Official `1797929621` events 4609-4614 and 4662-4664 show client `10303 110010600` producing
`10302 NEW` for child `11000` step `1100100` (`110010000`) before the parent `10304`, then
parent step `1100160`; child `10303 110010000` produces `10304` and `10302 FINISH` for `11000`.
All 191 type 15 rows resolve to 188 distinct child task definitions. Disposition: implemented as
persisted subquest side task with official frame order; integrated section 4j. Other variants
(child already active/finished, type 15 -> type 20 pair 7010005200 -> 7010005400) still need tests.

### P0 jump/late-report validation (partially addressed, remains open)

`jump_to_action_step` before progress insertion is correct. Remaining risk: any forward report
with valid task type and step position is accepted, including reports for server-tracked actions
or skipped steps; late-step reports always return success. Lua accepts only an immediate successor
for normal step updates, so multi-step skips can desync. Disposition: zero-progress reward abuse
fixed; general forward-jump validation and late-report reconciliation remain roadmap priority.

### P0 completion side effects inconsistent between triggers (open)

Task `11020` ends at step `11020054` (action `1102005400`, server type 26 target 360, reward
`600011`, successors `[11023, 11024, 11025]`). The `20012` completion path saves progress and
emits task frames but does not grant finished-task drops, start all parallel successors, drain
step achievements or synchronize unlocks the way the `10303`/map paths do. Side completion also
discards successor state created by advance. Disposition: documented; requires a single task
finalization helper shared by all triggers.

### P0 reward atomicity and gating (partially fixed)

Previously reward helper ran on any type 1 action report including zero progress and rejected
side updates; ledger was saved before bag. Batch 2: rewards require `progress > 0` and side
`progressed`, tables must exist, bag/roster persist before receipt. Full cross-file atomicity
remains open.

### P1 legacy recovery provenance (partially addressed, open)

Recovery scans only earlier steps of active main task and skips items already present. Official
`1100205800` adds one `12240001` to an existing stack, proving ownership alone does not settle
entitlement; repeatable rewards (`22100001#2` on nine actions) need receipt-based handling.
Existing tester4 save already owns `11201003` and `12240001`; recovery now avoids duplicating
them and grants the missing Motive/absent items once, but provenance for consumed stacks is
ambiguous. Disposition: documented; ledger is per action id globally, not per task instance.

### P1 newcomer burst regression (fixed in batch 2)

Generic UseType 6 grant through type 1 action `1100100100` added Lorin to roster before
`story_newcomers` could present the official burst. Official `1797929621` #5373-5376: `10107`,
`23916` head icon `22210007`, `10206` precious award `11041006`, two-item `is_new` `10217`
(`11041006`, `22210007`) before `10304`. Disposition: type 1 defers to `story_newcomers` when a
reward is a story newcomer; `newcomer_frames` emits `23916` and marked `10217`; integrated section
3 checks all frames.

### P1 clock model (partially fixed)

Official `20015` advances with wall clock between explicit slips; lock is stateful; weather is
derived from time (`1140 -> 2`, daytime -> `3`). `SC_Enter_Map` now uses persisted clock/weather.
Still open: clock anchor/rate, lock enforcement, midnight/range rules, weather derivation,
predicates vs equality, login evaluation for all side tasks/steps.

### P1 Mind Palace map-event scoping (partially fixed)

Exit step auto-progress matches official. Remaining: main `on_enter_map` matches any nonzero
server type with param map id; exit loop completes any current 44/46 without destination scope
and rolls back any task with fail_action/rollback_step; official natural return interleaves client
`9100101001`/`9100101000` reports before `10015`. Needs destination/task-scoped transition tests.

### P1 temporary team serialization/lifecycle (partially fixed)

Attribute `1150` duplication fixed. Remaining: 20800 lookup casts opaque instance ids to u32;
story-team clear restores single main character rather than saved multi-member team; official
clear restores three members and sends separate 23303 frames; `TmpTeam` drops task/map/step
lifetime fields; source namespaces can collide.

### P1 optional-only steps (open)

`step_done` requires every optional action when no necessary action exists, while advance comment
contradicts this. 117 nonempty optional-only steps exist. Needs per-pattern evidence, not a blanket
rule.

## Recommended reusable architecture (summary)

1. Validated `QuestCatalog` compiled from tables at startup with typed params and reverse waits.
2. One event reducer for main and side tasks returning explicit Pending/Rejected/Duplicate/
   Progressed/Completed outcomes and ordered effects.
3. Typed server-target registry separating trigger, condition and effect; next implement type 15
   variants, then case/clue 7/8/17/35, stage 34/36, inventory/level 2/3/6.
4. Central finalization path for step/task completion: rewards, successors, achievements,
   dependency satisfaction, unlock sync.
5. Transactional account journal with independent action-effect and task-finish receipt keys and
   explicit repeat/epoch; reconcile on login; distinguish unique vs fungible ownership.
6. Protocol projection phases (pre-reply, reply, post-reply, pre-map-snapshot) matching official.
7. Authoritative WorldClock and ActiveTeam services with source-scoped IDs and real saved-team
   restoration.
8. Model-based tests per parameter shape plus official timeline fixtures; keep coverage,
   implementation, fixture tests and real-client verification separate.

## Explicit uncertainties

- Remaining 24 unhandled server types; only predecessor-derived semantics exist for most.
- Reward trigger point (step entry vs client settle); official ack lag makes both fit the capture.
- Clock rate, lock enforcement, weather map, midnight behavior.
- Temp stats world-level row selection and full attribute formula behind derived profiles.
- Only main quest task sheets are extracted (472 tasks); side/case sheets absent.
- The reviewer inspected, not executed, the integrated script; 17 targeted Rust tests passed in
  the existing debug binary.

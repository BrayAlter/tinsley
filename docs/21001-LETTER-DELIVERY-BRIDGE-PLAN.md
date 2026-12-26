# 21001 letter-delivery bridge plan (`31150092` via `11010`)

Date: 2026-12-27. Baseline: `9b2cdc1`. Scope: local authored data and existing
server/driver code only. No framework, server, or shared-runtime changes; no
seeded delivery/completion; no official services; no commit. This file is the
only artifact. The unrelated working-tree edit to
`docs/QUEST-IMPLEMENTATION-CHECKLIST.md` is not part of this note.

## Bottom line

- Letter `31150092` is `P_Letters` `Event=3` with `TriggerIntArgs=[1, 11010]` and
  no `ReplyTemp`. It is delivered only when task `11010` is active. `21001`
  waits on it at step `21001002` (index 1), action `2100100200`,
  `server_target_type=50`. There is no type-65 OpenLetterUI action in `21001`;
  its step 0 action `2100100100` is a guide/client-only action (`target_type=70`,
  `client_param1=3001`, `server_target_type=0`).
- The current general driver is right to defer `21001`: `plan_letter_waits`
  builds `active_tasks = {target} ∪ type20 side prerequisites = {21001}`, and
  `11010` is not in that set, so `_resolve_letter_wait_action` returns the exact
  `not_drivable` reason (`type50 letter 31150092 not delivered ... matches no
  active task ['21001']`). Do not bypass this by trusting `completed_tasks`, the
  letter store, or a result flag.
- The authored predecessor graph exists:
  `11007 -> 99991 -> 11010 -> 11011 -> 11014 -> 11017 -> 21001`
  (plus siblings listed below). Only `99991.next` contains `11010`; only
  `11017.next` contains `21001`; no type-20 or type-15 action references either
  task as a shortcut.
- A full protocol chain from `11010` through `11017` is type-supported and would
  naturally deliver the letter and activate `21001`, but under the current
  `seed()` it is **not** completion-fixture-free: `11010`/`11014`/`11017` own
  non-letter waits (case stage/current stage, finished stage, world time) make
  the run `seeded_prerequisite`. If "do not seed completion" is strict, that
  route is blocked by those non-letter waits, not by the letter predicate.
- The honest minimal bridge that seeds neither delivery nor completion is to add
  the authored Event=3 trigger task (`11010`) as an **active side task at step 0
  only** (setup-only fixture, no action driving, no completion), alongside target
  `21001`. The server's own `deliver_for_task` then emits the real `23002` for
  `31150092` on login; keep the existing observed-frame check for
  `delivered_23002`. Record this as a distinct setup fixture kind so it is never
  confused with natural chain progression or seeded delivery.

## 1. Authored rows

### 1.1 Letter and wait

`data/gameplay.json` `p_letters` row `31150092`:

- `Event=3` (TaskRecv), `TriggerIntArgs=[1, 11010]`, no `ReplyTemp`.

`data/tasks.json` task `21001` (task_type 1, 84 steps, `next=[]`):

| Step index | Step | Action | Server target | Params |
|---:|---|---|---|---|
| 0 | `21001001` | `2100100100` | 0 (`target_type=70`, guide `3001`) | client-only |
| 1 | `21001002` | `2100100200` | 50 | `server_param1=31150092` |
| 2..83 | `21001003`.. | client-only | 0 | — |

`21001` has no type-65/OpenLetterUI action anywhere; opening the letter from the
mailbox is what produces `23003 CS_LETTER_READ_REQ` (same as
`docs/LETTER-PREDICATE-EVIDENCE.md` §1.3). All other type-41/50 wait rows have
their Event=3 trigger on the owning task itself (or on the owning side task,
`111002`'s prerequisite `111001`), so `21001` is the only current delivery-gap
row.

### 1.2 Predecessor/successor graph

Only the following `next` edges matter (from `data/tasks.json`):

| Task | `next` | Server-supported action types present |
|---|---|---|
| `99991` | `[11010]` | 6 (p1=26), plus optional client actions |
| `11010` | `[11011, 11012]` | 35, 7, 34, 8, 18, 1, 26, 0 |
| `11011` | `[11014, 11015, 41002]` | 8, 1, 46, 20 (`11012`), 0 |
| `11014` | `[11017, 11018]` | 26 (`1020`), 46, 20 (`11015`), 8, 1, 0 |
| `11017` | `[99993, 21120, 21122, 31011, 21001]` | 26 (`1260`), 46, 20 (`11018`), 0 |
| `11012` | `[]` | 4, 31, 46, 0 |
| `11015` | `[]` | 44, 46, 0 |
| `11018` | `[]` | 4, 44, 46, 0 |

All of these action types are already in `DRIVER_TYPES | MAP_TYPES` in the
framework. `11010` is also reached from `11007.next` via `99991`
(`11007.next` contains `99991`).

## 2. Server delivery and task-activation mechanics

- `story_letters::deliver_for_task` (`story_letters.rs:178-213`) checks the
  Event=3 `TriggerIntArgs` rows for the supplied task id, appends the id to
  `story_letters_<account>.json` once, and returns `23002` frames.
- `deliver_story_letters_active` (`gateway.rs:8669-8697`) feeds it the current
  main task id plus every key in `pstate.side_tasks`. It does **not** inspect
  `completed_tasks` or `next`, so a persisted completed `11010` does not
  re-deliver; an active `11010` (main or side) does.
- `TaskEngine::advance` (`tasks.rs:294-357`) on finishing a task picks the first
  `next` task with `task_type == 1` and non-empty steps as the new main task
  (`UPDATE_NEW`) and leaves the remaining `next` tasks to
  `start_parallel_successors` (`gateway.rs:8087-8142`), which inserts them into
  `pstate.side_tasks` (also `UPDATE_NEW`). Therefore finishing the chain gives:
  1. finish `11010` -> main `11011`; side `11012`
  2. finish `11011` -> main `11014`; side `11015`, `41002`
  3. finish `11014` -> main `11017`; side `11018`
  4. finish `11017` -> main `99993`; side `21120`, `21122`, `31011`, `21001`

  So in the natural chain `21001` ends up as an active side task (step 0),
  matching the already-tested `80801` side-task type-50 path. `21001`'s type-20
  prereqs are none; `11011`/`11014`/`11017` each have one (`11012`/`11015`/
  `11018`).

## 3. Current driver behavior (`quest_progression_framework.py`)

- `_resolve_letter_wait_action` (lines 414-458) resolves type 41/50 only when
  the authored Event=3 trigger intersects `active_tasks`; otherwise it returns
  the exact deferral problem.
- `plan_letter_waits` (lines 461-482) defines `active_tasks` as the target task
  plus its type-20 prerequisite side tasks. For standalone `21001` that is
  `{'21001'}`; `11010` is absent.
- `test_quest_progression_letter_waits.py:229-241` locks in that exact
  `not_drivable` reason and asserts no letter wait messages are emitted.
- `seed()` (lines 203-334) does not write letters/read/reply state, but it scans
  every target action and writes completion-affecting fixtures for server-wait
  types it cannot drive naturally: type 6 team level, 17 owned clues,
  18/36 finished stages, 26 world time, 34 current stage + stage clues, 54
  completed task. This is why a full chain through `11010`/`11014`/`11017`
  cannot be claimed as `natural_driver`.

## 4. Route options

### 4.1 Full authored chain (legitimate but currently completion-fixture-assisted)

Start main task at `11010` step 0 (or `99991`/`11007` to reach its real entry;
starting at `11010` is just a start-cursor seed like every other framework
target). As soon as login sees `11010` active, `deliver_story_letters_active`
delivers `31150092` (`23002`). Driving the four main tasks with their type-20
side tasks reaches `11017` finish, which starts `21001` as a side task; driving
`21001`'s steps then sends `23003` at `21001002`.

Blockers/limits of this route:

- `seed()` for `11010` would write completion-affecting fixtures:
  - `pre_current_case_stage_type34` for `1006/1006102` and `1004/1004101`
    (including `pre_owned_clue_type17` for those stages' catalog clue ids),
  - `pre_finished_case_stage_type18` for `1004102`,
  - `pre_seeded_world_time_type26` for `1320`.
- `seed()` for `11014` writes `pre_seeded_world_time_type26` (`1020`).
- `seed()` for `11017` writes `pre_seeded_world_time_type26` (`1260`).
- Starting at `99991` adds `pre_seeded_team_level_type6` (`26`), and its upstream
  `11007` chain is longer still.
- If the chain driver passes `11012`/`11015`/`11018` through the normal type-20
  side path it also records `active_side_task_activation` (setup-only); the
  server can also activate those three as parallel successors on its own.
- New orchestration is needed: current framework drives one main task, resolves
  type-20 dependencies only for that task, and assumes fixed `qtype`/step
  sequence in one replay. Multi-task promotion requires following server
  `UPDATE_NEW` transitions and driving newly activated side tasks. All action
  types are supported, so this is engineering work, not a type blocker.

Conclusion: the full route is real and would deliver the letter honestly, but
it is **not** a no-completion-seed route under existing `seed()` and would land
in `seeded_prerequisite`. Under the "do not seed delivery or completion" rule it
is blocked by the intermediate case/world-time waits, not by `31150092`/type 50.

### 4.2 Minimal setup-only trigger activation (recommended for this batch)

Use the server's existing visible lifecycle without seeding delivery state:

1. Planning: when a type-41/50 wait's Event=3 triggers do not intersect the
   target + type-20 active set, instead of failing, attach the authored trigger
   task as a `delivery_trigger_task` (for `21001`: `11010`; pick the first
   trigger id that exists in `data/tasks.json` with non-empty steps and
   task_type 1 or 2; fail closed if none exists). Keep the explicit failure if
   the trigger is malformed/missing.
2. Seed: add that trigger task id to `prog.side_tasks` at `step_idx: 0` only.
   Do **not** add its actions to `seed_actions`, `alltask`, or the request list,
   and do not drive any of its steps. Record a distinct setup-only fixture write
   (e.g. `active_event3_trigger_task`, `completion_affecting: false`,
   detail `{task_id, letter_id, action_id}`) and include it in
   `side_tasks_activated`. Do not write `story_letters_<acct>.json`; do not
   prefill `letters_read`, `letters_replied`, `completed_tasks`, or
   `delivered_23002`.
3. Run target `21001` normally from step 0. On login, the server's
   `deliver_story_letters_active` sees side task `11010` and emits a real `23002`
   for `31150092` (state 1). The existing `delivered_ids` check in
   `quest_progression_framework.py:1318-1322` already requires that observed
   `23002` before the run can pass; keep it and do not derive
   `delivered_23002` from the fixture.
4. Requests: `10303` for step-0 client action `2100100100`, then at step
   `21001002` send `23003 {31150092}`. Expect `23004` (result 0, letter
   `31150092`) plus same-burst `10304` progress echo for `2100100200` and
   `10302` step advance to `21001003`, then drive the remaining client steps to
   finish/reconnect as usual.
5. Honesty: this is a setup-only activation of the trigger task, not proof that
   the `11010 -> 11011 -> 11014 -> 11017 -> 21001` chain was played. Put it in
   `setup_fixture_kinds`/`fixture_notes`; `completion_fixture_kinds` must stay
   `[]` and `seeded_prerequisites` `[]`. Do not add any letter seed or delivery
   write to make it pass.

Why it is honest: delivery is still produced by `story_letters::deliver_for_task`
from the authored `Event=3` row, and the test observes the real `23002` frame.
Nothing about the letter's delivered/read/replied state is fabricated.

### 4.3 Rejected variants

- Seeding `story_letters_<acct>.json` with `31150092` (as
  `test_letter_waits.py` does for its focused server-predicate fixture) is
  explicitly not a general-driver path: it seeds delivery state.
- Seeding `letters_read` or `11010` in `completed_tasks` would also not work for
  delivery (`deliver_story_letters_active` does not inspect either) and would
  seed completion.
- A separate warm-up run with `11010` as main and then a second run for `21001`
  on the same account gains nothing: if `11010`'s actions are passed to
  `seed()`, its completion fixtures are written; if its actions are not passed,
  it is the same setup-only side activation as 4.2.

## 5. Which other quests could benefit

- Exhaustive check of all 11 authored type-41/50 wait actions against
  `active_set(task)` (task plus transitive type-20 side prerequisites):
  **only `21001`** has an Event=3 trigger outside its active set. The other ten
  actions (`111001`, `111004`, `111005`, `111008`, `111014`, `111017`, `41002`,
  `41004`, `41005`, `80801`) already match their target/side task and stay
  unchanged; `111002` reuses the same self-triggered `111001` action through its
  type-20 side task.
- Generic trigger activation therefore has no second immediate win in the
  current authored rows. It would automatically cover future type-41/50 rows
  authored on descendants of other Event=3 triggers that currently have no wait
  row (e.g. `31150088` via `21006`, `31150089` via `21301`, `31150057`/
  `31150081` via `121001`, `31150086`/`31150087` via `88888`, `31150083` via
  `11028`).
- If the full chain driver is built instead, finishing `11017` also activates
  siblings `21120`, `21122`, `31011`, `99993`; `31011` and `99993` already pass
  standalone, `21120` is still blocked by unsupported types 23/37, and `21122`
  is blocked by its type-20 prerequisite `21120`. `41002` is activated when
  `11011` finishes and already passes standalone. So no additional quest is
  immediately unblocked by the chain beyond `21001`; `21120`/`21122` are
  conditional future beneficiaries once types 23/37 are resolved.

## 6. Focused test contract for the parent implementation

- Replace the `21001` `not_drivable` expectation in
  `tools/capture/test_quest_progression_letter_waits.py:229-241` with a passed
  row assertion for action `2100100200`, wait type 50, letter `31150092`,
  option `None`, request `23003`, `delivered_23002=True`.
- Assert setup provenance contains the new trigger-activation kind (detail task
  `11010`), `completion_fixture_kinds == []`, `seeded_prerequisites == []`,
  `fixture_assisted is False`, and no fixture write for any letter delivery/
  reply/read or completed task. Assert no `story_letters_<acct>.json` was
  written by seed and baseline `letters_read`/`letters_replied` were empty
  before the `23003` request.
- Assert the login rows contain an actual `23002` for `31150092`, and that the
  `23003` reply row has `23004` result 0, `10304` progress for `2100100200`, and
  `10302` step advance to `21001003`; then persist/reconnect checks.
- Negative guards: without the trigger activation, `21001` still defers with the
  exact existing reason and sends no letter message; synthetic undelivered row
  still returns `not delivered`; `23003` for another delivered letter does not
  satisfy `2100100200`.
- Static data assertions worth keeping next to the test: `p_letters[31150092]`
  Event=3 `TriggerIntArgs == [1, 11010]`; `21001` action `2100100200` type 50 and
  `11010` not reachable via `21001`'s type-20 prerequisites; `11010` in
  `99991.next`; `21001` in `11017.next`; `11017.next[0] == 99993` and
  `21001` is a parallel successor (side task) when `11017` finishes.

## 7. References

- `data/gameplay.json` `p_letters` rows; `data/tasks.json` tasks/steps/actions.
- `crates/tinsley-server/src/story_letters.rs:178-213`
  (`deliver_for_task`), `gateway.rs:8669-8697`
  (`deliver_story_letters_active`), `gateway.rs:8087-8142`
  (`start_parallel_successors`), `tasks.rs:294-357` (`advance`).
- `tools/capture/quest_progression_framework.py` lines 203-334 (`seed`),
  414-482 (letter-wait resolution), 1316-1322 (observed `23002` check),
  1382-1387 (`letter_waits` result fields).
- `tools/capture/test_quest_progression_letter_waits.py:229-241`;
  `tools/capture/test_letter_waits.py` (server-level type-50 fixture test);
  `docs/LETTER-PREDICATE-EVIDENCE.md` §1.1, §1.3, §5.2.
- `docs/reports/quest-executable-results.json` (historical report, predates
  fixture provenance and letter hooks; do not use its old `natural_driver`
  labels as current evidence).

# Online Vitality tick safety — deferred

Status: **deferred** (2026-12-27). The proactive online 10205 Vitality tick is
not enabled in production. `crates/tinsley-server/src/gateway.rs` is clean
against `HEAD`; lazy Vitality reconciliation at login/10015/22600
remains unchanged, and the gap recorded in `docs/RESOURCE-INTEGRITY-FINDINGS.md`
("No proactive online 10205 regen timer") still applies.

## Decision

The prototype serialized the tick against login and other timers, but not
against ordinary gameplay persistence from another overlapping connection.
There is no narrow common authoritative write boundary in the current server,
so the timer change was removed instead of shipping a last-writer-wins full
`State` overwrite.

## What the prototype did

- Added `STAMINA_TICK_OWNERS: Mutex<HashMap<String, u64>>`.
- Login claimed ownership (`account -> conn`) before loading state.
- Each map-ready session loop raced `socket.read` against a `tokio::time::sleep`
  for `next_stamina_tick_ms(&pstate, ...)`.
- On wake, `apply_stamina_tick` held the owner mutex across ownership check,
  fresh `State::load`, `reconcile_stamina`, and `State::save`, then updated the
  local `pstate` and pushed one 10205 (save-before-notify). A superseded owner
  skipped; the owner map release checked the connection id.

## Why it is not safe

`pstate` is a per-connection in-memory snapshot loaded once at login
(`load_or_migrate`) and kept for the connection lifetime. Gameplay handlers
mutate that snapshot and save the entire `State` as a full-file snapshot. The
owner mutex is only taken by the tick and login; no gameplay path takes it.

Concrete failing order (not covered by the prototype test):

1. Old connection B logs in and loads `State` S0, then stays connected.
2. Newer connection A logs in for the same account (claims tick ownership),
   loads S0, enters a map, and idles.
3. A's timer wakes: locks owner map, fresh-loads S0, reconciles to S1, saves
   S1, unlocks, pushes 10205.
4. B, still connected, sends an ordinary gameplay request (for example 10213
   item use, a reward claim, or a dungeon/character handler). B mutates its
   stale `pstate` S0 and calls `pstate.save`/`progression_net::commit`, which
   does not check the owner map or mutex and writes the full S0' over S1.
   Result: tick lost, stale fields restored, while B reports success.

The reverse interleaving is also possible: B can save between A's fresh load
and A's `save`, and A's stale snapshot then overwrites B's gameplay change.
Locking every `State::save` alone would not fix this because a lock cannot make
stale in-memory snapshots fresh; it would require reload/rebase or per-request
ownership rejection. Separate writes (`bag`, `roster`, `progress`,
`achievements`, `chars`, team files) are outside the owner lock entirely.
`progression_net::commit` writes bag/roster then state with rollback snapshots,
so a concurrent tick save can also interleave with that transaction or be
rolled back by it.

## Why there is no narrow common boundary

- No shared state store/actor, per-account lock, revision/generation field, or
  merge semantics exists. `State::load`/`State::save` are plain JSON snapshot
  read/write; `write_atomic` gives per-write rename atomicity, not isolation
  from another stale snapshot (last writer wins).
- Full-state writers are spread across modules: gateway request handlers call
  `pstate.save` in many branches (43 call sites in the HEAD file) plus
  `ach.save`, `save_progress`, `save_bag`, `save_roster_file`, and chars/team
  helpers; `progression_net.rs` has `commit()` (line 376) and direct
  `st.save` calls (422, 870, 1260); `systems_net.rs` also saves directly.
- `Ctx` carries data dir/account/state pointers but no connection ownership or
  generation; checking an owner would require touching every handler/commit
  path and its responses, not a single persistence function.
- A per-account lock held for the whole session would block or supersede
  overlapping login sessions (broad login/session restriction, explicitly out
  of scope) and still would not unify the separate side files.
- A real fix needs one authoritative per-account persistence boundary (state
  actor or revisioned transactional store covering `State` and side files)
  that serializes tick and every gameplay commit, with reload/rebase or
  optimistic-conflict retry. That is an architectural change, not a timer
  patch.

## Prototype test findings

`tools/capture/test_online_vitality.py` (removed with the deferred patch)
covered isolated loopback scenarios: pre-map silence, one idle tick with
save-before-notify and attr3/attr4 shape, reconnect no duplicate, at-cap
silence, legacy `stamina: None` untouched, and same-account overlap where an
older idle session is superseded by a later login that saves. Its overlap
scenario only covers the safe ordering (old timer superseded by later writer);
it does not cover a newer timer surviving an older still-connected writer, the
tick load/save race, or bag/roster/progress/achievement writers. The Rust
unit tests exercised timer math, fail-closed legacy/cap behavior, and a
single-thread owner check; they did not test a second connection's gameplay
save.

## Resume prerequisites

Before reintroducing online ticking, add the common authoritative boundary and
a regression that has an older still-connected session persist after a newer
session's tick (and during its load/save window), including side-file writes.
Keep lazy reconciliation behavior and no-tick-before-map-ready unless new
evidence requires otherwise.

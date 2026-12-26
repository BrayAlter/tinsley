# Resource integrity findings — Vitality transaction, stamina regen, and atomic commit safety

Branch: `feature/official-gameplay-systems`
Scope: `crates/tinsley-server/src/{progression.rs,proto.rs,progression_net.rs,gateway.rs}`
Evidence checked: 2026-12-27

## Evidence recovered

### Official login/map-enter snapshot (10016)

Source: `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json`
(recovered official capture; first 10016 at `t_ms=6757`) and
`recordings/official/20261225-202145-official/decoded/mitm-1798201404-1.timeline.json`
(first 10016 at `t_ms=7651`).

Both captures show identical initial `role_info.base_info.player_attr#5`:

- attr 2 = 0
- attr 3 = **240**
- attr 4 = **0**

The same 10016 `role_info.global_conf#3` block contains the server constants:

- `satiety_limit#2 = 200`
- `stamina_regen_max#3 = 240`
- `max_stamina#4 = 9999`
- `stamina_regen_interval#5 = 360` (seconds)
- `max_silver_creature_cost#6 = 100`, `max_silver_creature_num#7 = 50`,
  `unlock_collection_range#8 = 3500`, `max_bag_cell#11 = 100`,
  `reward_expire_interval#12 = 300`

The same values are in the generated client-table export
`data/gameplay.json` -> `p_serverglobalconfig` (generated from
`tools/capture/gen_gameplay_tables.py`, which includes `p_serverglobalconfig`):

- `StaminaRegenMax = "240.0"`
- `MaxStamina = "9999.0"`
- `StaminaRegenInterval = "360.0"`

Therefore natural regeneration capacity is **240** (not inferred from the
initial balance alone), the replenished total cap is **9999**, and the natural
interval is **360 seconds** (360000 ms). `max_stamina=9999` is treated as the
total/replenishment ceiling, not the natural-regeneration cap.

### Official 10205 attribute updates and 22600 claims

Source: `recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json`.
Event clock base from `recovery-summary.json`:
`event_clock_base_utc = 2026-12-25T12:40:07.601084+00:00` at `t_ms=493`.

Observed sequence:

| t_ms | Event | Result |
|---|---|---|
| 1994275 | `CS_GET_REWARD` 22600 `{business_type:1, business_param:203061}` (method omitted = base) | — |
| 1994405 | `SC_PLAYER_ATTR_UPDATE_NTF` 10205 | `attr_type 3 = 210`, `attr_type 4 = 1798215202044` |
| 2033370 | `CS_GET_REWARD` 22600 method 1 (Multi) same param | — |
| 2033500 | 10205 | `attr_type 3 = 150`, `attr_type 4 = 1798236802044` |
| 2354549, 2714428, 3074495, 3434419, 3794393, 4154523, 4514456, 4874420, 5234502, 5594414, 5954507, 6314480 | 10205 regen ticks | `attr_type 3` 151..162, `attr_type 4` fixed at `1798236802044` |
| 6616954 | 22600 `{business_param:204051}` base claim | — |
| 6617081 | 10205 | `attr_type 3 = 132`, `attr_type 4 = 1798247602044` (= previous fulltime + 30 * 360000) |
| 6674434, 7034368, 7394441 | 10205 regen ticks | 133..135, fulltime fixed |

Deductions confirm authored costs: 240→210 (30, base) and 210→150 (60, Multi).
Regen interval between successive +1 ticks is ~360000 ms (6 real minutes).
`attr_type 4` is an epoch-ms **fulltime** value: fixed while regenerating and
extended by `cost * 360000ms` on each spend. At full stamina (240) official 10016
sends attr 4 = 0. 10016 snapshots later in the same capture show live reconciled
attr3 values (150, 151, 152, 155..161) with the unchanged fulltime, confirming
reconnect/relogin display uses the current effective balance and fulltime.

### 22601 reward consistency

Same capture:

- Base claim (`method` omitted) at t=1994405: reply `items#4` has
  `770004=150`, `1=1600`, `11406001=17`; bag/money/pending rewards match once.
- Multi claim (`method=1`) at t=2033500: reply has identical `items#4` and
  `extra_items#5` lists; bag delta shows 11406001 +17 then +16 (total +33 from
  previous count 17 → 33 → 49), i.e. base + extra both granted for the doubled
  60 cost.

## Implemented behavior

### Persisted state and legacy compatibility

`State` now persists:

- `stamina: Option<u32>` — existing field, default `None`
- `stamina_fulltime_ms: u64` — attr 4 epoch-ms completion time; default 0

Legacy saves without either field load with `None` / `0`. Effective display for
`stamina == None` is `(240, 0)` via `STAMINA_LEGACY_DEFAULT`; reads, 10016
display, and reconciliation never promote `None` to `Some(240)` (no retroactive
write). A mutation (business reward claim) converts it to `Some(balance)`.

### Configuration and regeneration helper

`progression.rs`:

- `StaminaConfig { regen_cap, max_stamina, regen_interval_ms }`
- `StaminaConfig::from_gameplay()` / `stamina_config()` parses
  `p_serverglobalconfig` (`StaminaRegenMax`, `MaxStamina`,
  `StaminaRegenInterval`). Missing/invalid/non-integral values return `None`
  (fail-closed; no invented cap/interval).
- `reconcile_stamina_state()` uses explicit cap/interval parameters and returns
  whether persisted fields changed. `stamina == None` is always untouched.
- `State::stamina_at(now_ms, cfg)` returns effective `(balance, fulltime)`
  without mutation.
- `State::reconcile_stamina(now_ms, cfg)` persists lazy recovery:
  - `fulltime == 0` and `balance < cap` starts a fresh schedule at `now`
    (no retroactive offline credit for unknown legacy intervals).
  - anchor = `fulltime - (cap - balance) * interval`; recovered points =
    `min(cap - balance, floor((now - anchor) / interval))`; capped at `regen_cap`;
    when full, fulltime resets to 0.
- `State::spend_stamina(now_ms, cost, cfg)` reconciles first, rejects with no
  mutation when insufficient, and updates fulltime as:
  - previously full (`fulltime == 0` or `balance >= cap`): `now + (cap - after) * interval`
  - already regenerating: `fulltime += cost * interval`
  This reproduces the official sequence 240→210 with
  fulltime `time+30*I`, then 210→150 with `fulltime += 60*I`, and regen ticks
  150→162 keeping fulltime fixed.

### business_reward (22600)

`progression_net.rs::business_reward` now:

- Clones state, reconciles and spends via `spend_stamina` using
  `stamina_config()` and current server `now_ms`.
- Rejects insufficient balance with code 5 before any mutation/write/notification
  (code 5 remains provisional; see gaps).
- If `p_serverglobalconfig` is unavailable, falls back fail-closed: validates and
  deducts the persisted balance without inventing regen/fulltime and emits only
  attr 3.
- Emits one `SC_PLAYER_ATTR_UPDATE_NTF` 10205 with attr 3 (uint32 field 3) and
  attr 4 (int64 field 4) when config is available.
- Preserves base+extra reward behavior; claim-once remains via `rewards_claimed`
  and cloned-state validation inside `commit`.
- Records Daily Mission 2 (`GES_StaminaCost`, subtype 22) only after the
  Vitality debit succeeds (`event_add_stamina_cost`), inside the cloned-state
  transaction. Insufficient-balance and commit-failure paths leave both
  `stamina` and subtype 22 untouched (regression-tested).

### 10016 snapshot

`gateway.rs` reconciles `pstate` at `unix_ms()` before building 10016, saves
state only when reconciliation changed persisted fields (legacy `None` stays
untouched), and passes effective `(stamina, stamina_fulltime_ms)` into
`proto::sc_fin_enter_map`. `proto.rs` now takes these two values and emits them
in `player_attr#5` attr 3 (uint32) / attr 4 (int64) instead of hardcoded 240/0.
`sc_player_attr_update_ntf` now accepts `(attr_type, value, is_int64)` so attr 4
encodes wire field 4 (`value_int64`) like official 10205.

### Commit atomicity and write_atomic

`progression_net.rs::commit`:

- Snapshots existing bytes of state, progress-bag, and roster files before
  writing.
- Writes bag and roster first, account state last. State carries
  `rewards_claimed`/`stamina`, so it is the commit record; a failure in any
  earlier write restores already-written bag/roster files and returns false
  without mutating `ctx` or emitting frames. A state write failure restores bag,
  roster, and state.
- Appends frames/commits `ctx` only after all files succeed.

`progression.rs::write_atomic`:

- Uses a process-unique temp filename (`json.tmp.<pid>.<seq>`) rather than a
  fixed `.tmp` path, removes the temp file on write/rename failure.
- `write_all` + `sync_all` on the temp file, syncs the `.bak` copy best-effort,
  renames, and best-effort syncs the parent directory on Unix.
- Preserves previous file as `json.bak`.

### Coffee / daily event producers

- `coffee_finish` records `GES_CoffeeFinishLevel` (106) only on first clear,
  once per distinct stage, on the cloned state before `pn::commit`; it is
  therefore persisted only when the commit succeeds. Failed commits leave no
  best score, active-stage clear, rewards, or 106 progress (tested).
- `coffee_claim` grants `ReplayReward * times` and increments `coffee.claims`
  but does not consume any Free Time resource (identity/balance/debit still
  unverified). It no longer records daily subtype 114
  (`GES_RiskValueCost`): `p_dailymissiontable` row 8 requires 10 spending
  progress, and crediting `ReplayRiskCost * times` without an actual debit was
  phantom progress. Subtype 114 should be wired only alongside an
  evidence-backed Free Time debit.
- `coffee_claim` and `coffee_finish` daily/reward state rolls back on failed
  commit; no phantom 114 progress persists across reconnect.

## Regression tests added (all Rust, run with CARGO_TARGET_DIR=target/alpha-release)

`progression.rs` tests:

- `vitality_cost_resolution_matches_authored_tables` — 203061/204051 base 30,
  Multi 60, unknown None.
- `stamina_config_reads_p_server_global_config` — 240/9999/360000ms and decimal
  string parsing fail-closed.
- `stamina_regen_and_fulltime_match_official_capture_model` — exact official
  240→210→150 fulltime values, 12 regen ticks, offline cap/reset, legacy None.
- `legacy_save_without_stamina_fields_loads_without_retroactive_install` — serde
  legacy defaults and display.
- `write_atomic_keeps_previous_backup_and_leaves_no_temp_file` — bak content and
  temp cleanup.

`proto.rs` tests:

- updated `fin_enter_map_keeps_zero_player_attr_values_on_wire`
- `fin_enter_map_and_attr_update_carry_live_stamina_and_fulltime` — 10016 attr 3/4
  and 10205 field 3/4 encoding.

`progression_net.rs` tests:

- `business_reward_base_deducts_cost_grants_rewards_and_persists`
- `business_reward_multi_method_deducts_60_and_pays_base_plus_extra`
- `business_reward_insufficient_stamina_rejects_without_mutation`
- `business_reward_claim_once_rejects_duplicate_without_second_deduction`
- `existing_account_without_stamina_uses_240_display_and_deducts_on_claim`
- `existing_account_save_without_stamina_keys_loads_unmodified`
- `business_reward_persists_across_reconnect_and_allows_next_clear_claim`
- `commit_failure_rolls_back_bag_and_state_without_emitting_frames`
- `commit_failure_on_state_save_restores_bag_and_skips_daily_progress`

`systems_world.rs` tests:

- `coffee_lifecycle_records_daily_events_and_persists_reconnect` — event 106
  persists once per first clear; subtype 114 stays absent without a debit.
- `coffee_finish_daily_progress_persists_only_on_commit_success`
- `coffee_claim_commit_failure_rolls_back_rewards_claims_and_daily_progress`

Result: `CARGO_TARGET_DIR=target/alpha-release cargo test --workspace` →
134 passed, 0 failed (exit status 0, 2026-12-27 recheck).

## Remaining evidence gaps / not implemented

1. **No proactive online 10205 regen timer.** Official pushes 10205 on each
   ~360000ms tick while idle/online. Our server reconciles lazily on 10016 map
   entry and 22600 claim (and persists on login reconcile/claim); it does not
   run a background per-session timer to emit tick notifications. Evidence
   exists for the schedule, but integration needs a session timer if exact
   real-time push parity is required.
2. **Manual Vitality replenishment is implemented for authored AddStamina (`use_type=3`) items.** The handler checks the authored per-use count limit and total cap, deducts the bag stack and updates Vitality in one transaction, and emits bag and attr 3/4 updates. An isolated loopback regression verifies 770003, 21308001, the exact cap and per-use limit, rejection without mutation, and reconnect persistence. The below-cap attr 4 shift is derived from the existing regeneration anchor; the official use response, auto-use conversion, and Reactor Crystal exchange costs remain unverified.
3. **Insufficient Vitality rejection code/display remains provisional.** Official
   capture contains no insufficient-Vitality 22600 rejection; server continues to
   return code 5 and no official error payload/UI is claimed.
4. **Free Time identity/cost/regeneration is not implemented.** No verified
   numeric attribute id, balance, or authored debit schema; `coffee_claim`
   does not modify stamina/wallet and does not credit subtype 114 without a
   real spend. It still grants replay rewards without a validated Free Time
   debit, which remains an evidence gap; no value was invented.
5. **10016 now sends the authored Vitality subset of `role_info.global_conf#3`.** This supplies fields 3–5 (regen cap, total cap, interval) without fabricating unrelated fields. Wire shape is verified; visual behavior in the real client is not.
6. **Cross-file crash window is narrowed but not journaled.** Rollback handles
   I/O failures; if the process crashes between bag/roster writes and the final
   state write, bag/roster may contain grants for an unclaimed reward (retry
   could duplicate those grants), though the claimed ledger is written last so a
   committed claim cannot lose its ledger entry. No WAL/intent journal or
   automatic `.tmp` recovery exists; `.bak` files are kept but not auto-restored.
7. **Legacy `stamina: None` display is a fixed observed constant (240)** rather
   than linked to `StaminaRegenMax`; this is intentional to avoid retroactive
   writes and matches official initial 10016, but if global config changes in a
   future client build the legacy default would need revisiting.

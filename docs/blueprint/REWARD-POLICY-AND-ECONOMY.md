# Reward policy and economy profiles

The policy model and deterministic evaluator live in `crates/tinsley-policy` and are used
by both Blueprint preview/editing and the game server's reward delivery hooks. There is a
single implementation of normalization, validation, protection and evaluation.

## Policy semantics

Policy fields (serialized in `<data_dir>/blueprint/reward_policy.json`, schema 1):

- `global`: `item_multiplier`, `currency_multiplier`, `exp_multiplier` (default 1.0).
- `categories`: category id -> multiplier override.
- `sources`: source id -> `{multiplier?, additions:[{item_id,count}], removals:[item_id],
  replacements:[{from_item_id,to_item_id,count}]}`.
- `protected_item_ids`: ids that are never multiplied, removed or replaced. Built-in
  progression-critical defaults are always re-added during `normalize()` and cannot be
  unprotected.
- `limits.max_multiplier`: must be finite, > 0 and <= 10000; invalid values reset to 10000.

Validation: multipliers must be > 0 and <= max_multiplier; item ids and counts are
positive; category ids must be one of the 11 catalog categories. Category/source maps are
validated on PUT and rejected with HTTP 400 on invalid input.

Deterministic precedence (no stacking by default):

1. Authored `base_rewards` from the game data.
2. Source override multiplier when present for `source`, else category multiplier when
   present for `category`, else global item/currency multiplier. Currency items use
   `currency_multiplier`, everything else uses `item_multiplier`.
3. Protected items keep their original count and are never removed/replaced.
4. Multiplied counts use `.round()` with a minimum of 1 when the original count is > 0 and
   rounding would reach 0.
5. Removals are applied (skipping protected items), then replacements (remove `from`, add
   `to` honoring target protection/count), then literal `additions`. Additions are not
   multiplied again.
6. Result preserves order of first appearance where possible and reports per-item
   `original_count`, `final_count`, `protected`, `action` and any warnings.

`exp_multiplier` is stored and validated for future use; the current server hooks operate
on item reward lists and do not claim an EXP grant integration.

Versioning: the policy store keeps `current` and immutable `history` entries with
`version`, `updated_at_ms`, `updated_by`, `reason` and `policy`. Saving creates a new
version; reset writes the default identity policy. Changes never retroactively alter
already-claimed rewards, and never change drop probabilities or gacha rates.

## Server-applied reward sources

The server reads the same `<data_dir>/blueprint/reward_policy.json` through
`crates/tinsley-server/src/reward_policy.rs` (cache by path+mtime+size; missing, corrupt or
wrong-schema files fall back to identity with one warning; never panics). Policy is applied
once at grant time, with the existing task-reward ledger and crash journal preserving
exactly-once behavior.

| Source id | Hook | Status |
|---|---|---|
| `quest` | `gateway.rs` `reward_task_server_action` (task `server_target_type 1` rewards), category from authored `task_type` (1 -> `main_quest`, else `side_quest`) | Applied |
| `quest_completion` | `gateway.rs` `finalize_finished_tasks` completion reward drops, applied before journal write so recovery uses post-policy counts | Applied |
| `collection` | `gateway.rs` `collection_grant_list` (world collection/chest grants through that path), category `collection` | Applied |

Preview-only / not yet hooked (must not be assumed active):

- Newbie rewards and tutorial grants.
- Activity and task-activity rewards routed via `grant_reward_list` with reason 23.
- Generic non-task drop grants (`grant_drop` with reason 9 was deliberately not mapped to
  `quest_completion` to avoid altering non-task drops).
- Mail attachments, achievement claims, store/gacha and other `grant_items` callers in
  `systems_*` / `progression_net`.
- Gacha and drop selection/probability tables are never touched by the policy engine.

Blueprint `POST /api/rewards/preview` accepts an optional full draft `policy` object.
When supplied, Blueprint normalizes and validates it with the same
`tinsley_policy::validate_policy` path used by `PUT /api/rewards/policy` (invalid
drafts return HTTP 400) and evaluates it with the shared engine without saving,
bumping the policy version or writing audit. The response sets
`evaluated_policy: "draft"`, `policy_version: 0` (unsaved) and
`saved_policy_version: <active version>`; protected defaults are still enforced by
`normalize()`/evaluation. When `policy` is omitted, the saved active policy is
evaluated as before (`evaluated_policy: "saved"`,
`policy_version == saved_policy_version`). Draft previews never mutate the policy
store or its immutable history. The UI warns when drafts differ from the saved
version.

Server currency classification uses progression tables (`use_type == 9`, money item ids);
Blueprint classifies currency by catalog category `currencies`. Both use the same
evaluator callback.

## Economy profiles and Vitality integration

Blueprint stores versioned profiles in `<bp_dir>/economy_profiles.json` and the active
profile's fields in `<bp_dir>/economy_active.json`.

Supported v1 fields (validated by the shared `tinsley-policy::economy` module):

| Field | Bounds |
|---|---|
| `stamina_regen_max` | 1..=1,000,000 and <= effective `max_stamina` |
| `max_stamina` | 1..=1,000,000 and >= effective `stamina_regen_max` |
| `stamina_regen_interval_seconds` | 1..=86,400 |

All other fields are reported in `unsupported_fields` with reasons and are never presented
as effective. `applied_fields` lists only supported fields present and valid in the active
profile.

Server integration: `progression.rs` `stamina_config()` / `stamina_config_for_data_dir()`
loads `<data_dir>/blueprint/economy_active.json`, validates the same bounds, caches by
mtime+size, and overrides the authored `P_ServerGlobalConfig` Vitality values. Invalid or
out-of-range fields are ignored with a warning and the authored values remain in effect.
With no active profile file, behavior is identical to the verified baseline (defaults:
regen max 240, max stamina 9999, interval 3600 s).

## Verification coverage

- `crates/tinsley-policy`: 12 unit tests (precedence/no stacking, protection, removals,
  replacements, additions, rounding/min-1, validation bounds, store versioning, source
  map, economy override validation).
- `crates/tinsley-blueprint`: reward and economy API integration tests, including
  supported/invalid field reporting, active-file writes, and draft preview
  validation/no-mutation/protected-item coverage.
- `crates/tinsley-server`: 11 new tests covering identity default, multiplication,
  protected items, category vs global precedence, corrupt-file fallback, ledger
  exactly-once behavior and Vitality override/fallback.
- Cross-process file schema check in `tools/blueprint/test_blueprint_integration.py`:
  Blueprint-saved policy store parses with schema 1 and `current.version == 2`,
  `current.policy.global.item_multiplier == 2.0`.

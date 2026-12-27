# Final Alpha actionable triage (read-only survey)

Scope: remaining locally actionable gaps across the Final Alpha directive lanes after
`9f9909f`. Read-only survey of tracked source and authored tables; no code or data change.
Evidence-blocked items in `docs/EVIDENCE-BLOCKER-REGISTRY.md` are excluded. Items marked
"verify" were identified by code reading and need confirmation before any fix.

## Highest-value actionable candidates

| Pri | Area | Finding | Location | Evidence type |
|---|---|---|---|---|
| P1 | Collection container pickup | Container-spawned child pickup records daily subtype 25 but never achievement 43; direct-world pickup does both. | `gateway.rs:2194-2263`, `gateway.rs:2462-2477` | Code parity bug |
| P1 | Urban Recollections | `urban_memory_observe` reads thresholds from `p_urbanmemorylevelegrouptable` (rows for ID 100001, 100..500) instead of the authored `p_urbanmemorylevelgrouptable` for `URBAN_MEMORY_ID=1001` (10 levels, 1..29, with `LevelRewardItem`). LevelRewardItem is never granted; claim schema unknown. | `systems_world.rs:2061-2069`, `data/gameplay.json` | Authored table mismatch |
| P1 | Coffee | `coffee_finish` grants RankReward B/A/S from client-supplied `stars` on every finish; `first_clear` gates only event 106; `ScoreRewardNum` is unread. Possible repeatable rank-reward farm; client-side flow must be checked first. | `systems_world.rs:1695-1768` | Needs client Lua check |
| P1 | Phase Plan stages 2-8 | `event_progress` supports subtypes `{1,2,3,4,5,10,27,29,42,67,138,166}`; stage 2 needs 7 goals and only 201 is supported. 40/44/129/65/37 are derivable from existing state; 94 (Balatro) is not (stage 2 gate). | `gateway.rs:1231-1301`, `data/newbie.json` | Partial; one goal still blocks stage 2 |
| P1 | Achievements | 265 defs over ~55 subtypes; `ach.on_event`/`ensure_at_least` covers only a small set. Many derivable from State (68 UrbanMemoryLv, 154 constellation, 129 skill nodes, 108 dungeon type, 148 monster kills, 107 finish-task tag count). Verify existing state loop at `gateway.rs:2092`. | `gateway.rs:2092`, `achievements.rs` | Partial; large surface |
| P2 | Collection/daily | Daily mission 10 (subtype 33 Expose victory), row 5 (28 WantedPosterFinish), row 3 (167 BattleCastSkillDaily) have no producer. `expose_line_data` returns echoed ids only. | `gateway.rs:5505-5525`, `systems_world.rs:1577-1587` | Needs predicate confirmation |
| P2 | Activity tasks | `ActivityCfg` ignores `ResetDuration`/`UnlockTimeOffset`; task progress never rolls over. `activity_task_claim_all` emits claimed ids before `pn::commit` and ignores failure. | `systems_extras.rs:150-201, 434-471` | Commit ordering is a clear bug |
| P2 | Constellation / world tree | `constellation_active` hardcodes item `11801000+cid-1000` and `point<=6`; `active_redpoints` has no constellation point; `world_tree_upgrade` calls `event_add(&mut st, 1, 1)` while subtype 1 is `GES_RoleLvUp`. | `systems_world.rs:2132-2175, 2293` | Verify table mapping first |
| P2 | Store | 26 authored rows use `Limit_Type=4` (monthly) but `bought_counts` is lifetime; `encode_big_card_data` reads `daily.progress["bigmonth"]` without a day-key check. | `systems_store.rs`, `progression.rs` | Derived-local; needs period rule decision |

## Checked and found implemented (do not redo)

- Collection: per-uniq chest ledger, duplicate-reward guard, AutoDestroy status 2/3,
  resettable maze purge and one-time child payouts, battle/task-step unlock, reset-on-list.
- Daily missions: day-key rollover, stale-day exclusion, active-point/tier claim-once,
  21156 push. Sign-in/sign-gift: real 20751-20853 handlers, invalid-activity error,
  unpurchased rejection, claim-once.
- Coffee: stage gating, best score/star persistence, replay reward with `times`,
  first-clear event 106, daily-clear persistence/rollback tests.
- Talents and world tree: costs, prerequisites, level rows, rollback, feature unlock diff.
- Constellation activation: roster/point/order/item spend/attrib push.
- Affinity gift/reward quotas, per-level claims, letters, urban memory observe idempotence
  and re-entry snapshot, wind roads unlock, Phase Plan stage 1 / 103 / 105.
- Gacha handle chain, daily draw limit, tutorial preflight, shop quota period keys,
  dungeon finish -> newbie metric gating.

## Non-claims

Survey only. No item above is fixed by this document; confidence is medium where it says
"verify". No deployment, real-client result, or official conformance is claimed.

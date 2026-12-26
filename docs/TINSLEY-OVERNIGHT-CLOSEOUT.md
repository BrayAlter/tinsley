# Tinsley overnight closeout

## Verified release candidate

`d38a4360ee8900c5eb0a0ab67c81b306ee48320e` is the tested code checkpoint on `feature/official-gameplay-systems`. The isolated release build and the four-shard 910-quest sweep completed. The runner checked exact unique task coverage and pinned inputs. This is protocol verification, not proof of official behavior or a verified playable Alpha.

| Driver result | Quests |
|---|---:|
| Passed | 807 |
| Not drivable | 45 |
| Not eligible for the driver | 58 |
| Failed | 0 |
| Total | 910 |

| Audited verification category | Quests |
|---|---:|
| Protocol passes without completion-affecting fixtures | 647 |
| Fixture-assisted protocol passes | 160 |
| Evidence blocked | 103 |
| Unclassified/unverified | 0 |
| Real-client verified on this build | 0 |
| Total | 910 |

Of the 647 passes without completion-affecting fixtures, 33 used setup-only fixtures and 614 reported no fixture writes. The gain over the `de48504` audit is reclassification of `31081`: a real world-time request replaced the seeded clock without changing the executable pass count. `21001` remains fixture-assisted because forced activation of `11010` supplies the letter delivery prerequisite. The `41012` affinity chain traverses its predecessors without a task-pointer handoff but uses case-stage setup and provisional Lorin recruitment.

## Implementation and independent checks

- Quests: idempotent terminal completion; authored letter-read/reply waits; focused checks for unsatisfied dependencies, replays, cycles, reconnect, and reward claim-once. Decoding and test fixtures are not official conformance.
- Resources: authored dungeon Vitality costs, atomic manual use of AddStamina items, cap and per-use limits, live 10016 stamina data, and map-entry regeneration reconciliation. Loopback verified item debit, balance, limit rejections, and reconnect. The below-cap restoration timer is derived, not capture-confirmed. Café replay claims no longer count as spending when no resource was debited.
- Recruitment: missing data no longer charges the deterministic tutorial pull; the narrow staged tutorial path passed. The provisional Lorin step-entry grant remains on the current quest path, so end-to-end tutorial recruitment and ordinary gacha are not verified.
- Persistence: atomic standalone `Progress` file replacement tested with concurrent readers/writers. Cross-file transaction rollback covers ordinary save errors, not process crashes or overlapping sessions. The idle regen prototype was withdrawn rather than adding another stale writer.
- Verification: **163 Rust workspace tests and 73 Python audit/runner tests passed**. The pinned two-quest smoke and manual Vitality wire test passed on the same release build as the full sweep. The full audit reported zero errors and two warnings: the historical static model has a different commit basis, and the Lorin behavior is provisional. Complete runtime provenance was used for the observed natural counts.

## Remaining gates and next phase

| Priority | Gate | Evidence or engineering needed |
|---|---|---|
| P0 | Alternate case endings; type54 `p3=0` | Legitimate checkpoint/branch transition with prior ending retained (e.g. Between Meals); one linked-task wait clearing with the referenced task state visible (e.g. The Scarlet Poison). Do not simulate completion with conflicting stage seeds. |
| P1 | Collection and task predicates; exact combat rows | Type27 needs the task-source spawn producer, not merely the already captured pickup; type51 needs wanted-poster collection completion; clue mode 2 and type49 need the exact state/event. Exact battle rows `102`, `1106`, `34001`, `34002`, `34003` remain absent. |
| P1 | Resource, recruitment, and progression conformance | Café Free Time debit/identity, official Vitality replenishment and rejection behavior, tutorial recruitment through the real quest sequence, and ordinary gacha rules are unresolved. Keep local defaults and provisional behavior marked as such. |
| P2 | Outside buffs, Case 1006 and scene waits | Confirm vehicle buff application/removal in the POI sequence, case-stage transitions across `1006104`–`1006108`, and scene wait event boundaries. |
| P2 | Cross-file crash safety and idle Vitality updates | Establish one account-scoped write boundary for all relevant writers and a startup-only recovery contract before adding journaling or idle writers. No independent safe cross-file patch was identified. |
| P3 | Fixture reduction / Alpha validation | Keep the exact fixture inventory; retire individual fixtures only where ordered gameplay can be proven. Use focused, consolidated real-client validation after the evidence prerequisites are met, not per-objective debugging. |

The actionable local fixes above are verified; no remaining unsupported behavior was filled in by guessing. Broader fixture retirement is still possible as separate verification work and is not evidence of feature conformance. The detailed player-action-to-evidence cards are in [ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md](ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md) (historical implementation snapshot; use this closeout for current status). The next phase is a consolidated evidence collection pass for the P0/P1 gates, then private real-client validation. The shared private server was not restarted or updated in this pass. The isolated dataset/listener preflight is not a replacement for deployment/checkpoint preflight on the shared installation.

## Reproduction and artifact integrity

- Generated December 26, 2026 at 20:26:37 UTC (December 27 at 04:26:37 UTC+08:00).
- Dataset set: 25 allowlisted datasets, 16 required validated. SHA-256 `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`.
- Release server SHA-256 `6102290529957be020b42262220f75cf2c2d7140f35a01646117007df65c46fa`; tools SHA-256 `3457dd467532b44896d3f4c4071e9d6397e4a5ab00202995a82df2eaa98852aa`.
- Full result SHA-256 `3de825b5221bb61b313ba20f82cfeba702ce249deb34df52c5730e3467ac8b83`; audit SHA-256 `dad57ff05d70aa83e010755dee0fdeb79e4286fc0bf98b40cf664be3dacf72ad`.
- Local artifacts at `<Hermes scratch>/sweep-d38a4360ee8900c5eb0a0ab67c81b306ee48320e-run/`: `full/quest-executable-results.json`, `full/audit.json`, `smoke/smoke-report.json`, and `dryrun/dataset-lock.json`.

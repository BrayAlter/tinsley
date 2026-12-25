# Tinsley Playable Alpha readiness checklist

Target: December 31, 2026. Status legend: Implemented, Automatically tested,
Real-client verified, Partial, Unsupported, Deferred.

## P0 - crashes, softlocks, blocked progression, lost state

| Item | Status | Evidence / remaining |
| --- | --- | --- |
| Prologue and early main tasks through Mind Palace entry | Implemented, auto tested, partial real-client | tester4 recovered through Mind Palace; no fresh replay requested |
| Shared task finalization and crash journal | Implemented, automatically tested | Rust tests; integrated 4k/4k/4l; task 11020/drop 600011 |
| Forward jump and unsupported-action barriers | Implemented, automatically tested | 1202 barrier; Rust jump test; integrated 4m |
| Mind Palace task/destination scoping | Implemented, automatically tested, real-client pending | task_concerns_map gating; unit test; integrated 4b re-check; login repair for completed side task |
| Mind Palace nine-quest audit | Complete (research) | `docs/MIND-PALACE-AUDIT.md`; 910010-910016 are false positives |
| Temporary-team lifecycle | Implemented, automatically tested, real-client pending | `temp_team_state.rs`; source stack/opaque IDs/restore/map sync/10121/10132/10133/20800/20801/20802/23300-23303/cleanup; 14 Rust tests; caveats: overlap ordering and map src_ext refresh inferred, nonzero liquid restore lacks source, reconnect does not proactively re-push 23302 |
| World clock lifecycle | Implemented core, automatically tested; two evidence gaps | anchored wall clock, lock freeze/resume, midnight wrap, crossing-aware type-26 waits, 20014/login sync, 20007 builder; Rust + integrated 4g; gaps: 20007 trigger source unrecovered, weather derivation tables absent (P_GameTimeTable/P_GameTimeParamConfig), rate inferred |
| Remaining main-story unsupported server actions | Partial | P0 waits 3/6/31/41/52 now automatically tested (`test_server_waits.py`); scanner lists 10 unsupported types (17 mode2, 23, 27, 33, 37, 43, 49, 50, 51, 54); lower-impact types deferred with documented evidence gaps |
| Evidence Board investigation-to-conclusion | Implemented, automatically tested, real-client pending | `CS_Case_Clue_Put` omitted `on_slot` fixed as put + auto-deduce + Auto stage sync + same-burst task wait; `test_evidence_board.py` reproduces tester4 stuck state and stage 1002104 conclusion; Rust tests; real-client retest pending |
| NPC shop transaction integrity | Implemented, automatically tested, real-client retest pending | Separate Item/Buff catalogs by shop Type; authored item/quantity/price; `test_shop_motive.py` + Rust identity/cross-catalog tests; tester4 historical purchases preserved for evidence review |

## P1 - essential gameplay

| System | Status | Evidence / remaining |
| --- | --- | --- |
| Case/clue/stage catalog and types 7/8/17/18/34/35/36 | Implemented: types 7/8/18/34/35/36 auto tested; type 17 partial mode2 | integrated 4n/4o; `test_evidence_board.py` PASS; real-client pending |
| First Motive grant/equip/unequip | Implemented, auto tested, real-client retest pending | `P_MotiveTable.Identity` exported and compared instead of `MotiveType`; new-char/empty-slot/replace/transfer tests; first-time equipment wear audited |
| Acquaintances trust rewards | Implemented, auto tested, real-client retest pending | `claimed_reward_level` field 7; official per-level `P_AffinityLevel.Exp` progression with deterministic legacy migration, 22333 invite +30/limit/counts and 22306 invite-gift letter/memoir push; trust reward source 65; rollback empty 22336; `test_affinity_trust.py` + `test_affinity_per_level.py` PASS |
| Partner Debut / UpCharacterTrial activity 1008 | Implemented, automatically tested, real-client retest pending | Official 21701 row with feature_lock 17; 4 trial tasks; SubType 10 dungeon finish progress; reward claim and idempotence; temp team 23302 on trial entry, preserved on trial map entry, 23303 cleanup on leave; `test_partner_debut.py` PASS; 1012 Red Rose schedule evidence-gated |
| Open-world hostile NPC patrol transforms | Implemented, automatically tested, real-client retest pending | Extracted `p_patrolmonsterclustertable`; `data/patrol_monsters.json` 313 clusters/22 blocks with exact official 21504 transforms and leading empty placeholder; `21503`/`21504` block filtering; victory-only 20902 kill registration, persisted `patrol_kills`, packed 21501 `cd_monsters` and 21502 push; `test_patrol_monsters.py` PASS; exact respawn/cooldown timing evidence-gated |
| Lorin/newcomer presentation | Implemented, auto tested | 10107/23916/10206/10217; pending real client |
| Character/team/motive/inventory reward persistence | Implemented, partial transaction coverage | journal for finalization; additional interruption cases pending |
| Map/instance entry-exit-return | Implemented, partially real-client verified | tester4 early exit/city return; normal full Mind Palace pending |
| World time adjustment and clock lifecycle | Implemented core, automatically tested, real-client pending | 20012/20013/20014/20015, anchored wall clock, lock freeze/resume, crossing-aware waits, midnight wrap, 20007 builder; 20007 trigger and weather derivation remain evidence-gapped |
| Affinity quest quota types 42/53 | Implemented, automatically tested, real-client pending | persisted `affinity_quest` quota; 41012 step entry prepared once; real 22306 gift consumes and advances; Rust + `test_gate4_mechanics.py` |
| Story letter Event=3 delivery (23002) | Implemented, automatically tested, real-client pending | `story_letters.rs`; delivered once on active trigger task, letter list includes unread delivered; Rust + `test_gate4_mechanics.py` |
| Type 2 atomic item-pair hand-in | Implemented, automatically tested, derived (no capture) | `item_spend.rs`; 1202 barrier when missing, atomic deduction on owned hand-in, no login auto-spend; Rust + `test_gate4_mechanics.py` |
| Temporary character attributes | 4 preserved, 2 official-derived, 215 approximation | pending combat verification |
| Remaining unsupported types | 10 unsupported | 17 mode2, 23, 27, 33, 37, 43, 49, 50, 51, 54; see priority report |

## P2 - minor accuracy / non-blocking

- Weather derivation without explicit evidence (P_GameTimeTable/P_GameTimeParamConfig not extracted; request weather=0 keeps persisted weather).
- 20007 scripted slip trigger source unrecovered; protocol builder exists with no automatic trigger.
- Scenario 20027 internal interactions remain client driven.
- Temporary profile numerical accuracy for derived rows.
- Type 17 mode 2 condition unknown; currently honest barrier.
- Type 18 semantics inferred as finished-stage wait; real-client check needed.
- Type 41 row 111001 (p2=0) stays pending barrier; any-reply meaning unconfirmed.
- Type 50 letter received-vs-read condition unconfirmed; stays pending barrier.
- Type 54/49 task-state semantics and 27/51 collection-table mapping unconfirmed; stay pending barriers.
- Wallborne Maze physics ball: latest capture has no maze visit; native puzzle tables (`c_puzzleinteractingobjecttable`, `p_puzzleinstancetable`, `c_puzzlesystemconfig`) not extracted; targeted real-client board visit recording required.
- 20909 combat attribute scaling: opaque encrypted battle rows and missing `C_FixedAttributeTable`/growth conversion; targeted in-battle attribute recording required.
- Activity 1012 Red Rose schedule has no official 21701 row; not guessed.
- Patrol monster 21502 cooldown/kill tracking and per-account 21504 visibility filter unresolved.

## P3 - deferred

- GM dashboard checkpoint exposure.
- Expanded evidence collection infrastructure.
- Advanced patch compatibility infrastructure.
- Full case board rollback/checkpoint (`10710` back returns honest failure).

## Verification summary

- Rust workspace tests: 112 passed, 0 failed.
- New overnight gameplay suites: side tasks `test_side_tasks.py` PASS (75 active root side tasks, 9007 reward +20 EXP via real drop 500001, 9006 unlock wave, case 3001 publish tasks + idempotent republish); patrol `test_patrol_monsters.py` PASS (placeholder, 21501 packed kill list, 21502 victory-only push, persistence, defeat/non-patrol rejection); affinity `test_affinity_per_level.py` PASS (+30 invite, daily limit, invite-gift +400 -> L3 310, letter 31150017, memoir 27, empty rollback).
- Integrated synthetic replay: PASS across 30 synthetic accounts (cases 4n/4o, Mind Palace 4/4b/4f, finalization 4k/4l/4m, clock 4g).
- Evidence Board suite: PASS (`tools/capture/test_evidence_board.py`); shop/motive suite: PASS (`test_shop_motive.py`); affinity trust suite: PASS (`test_affinity_trust.py`); Partner Debut suite: PASS (`test_partner_debut.py`); patrol monsters suite: PASS (`test_patrol_monsters.py`); existing NPC, Wallborne Maze, Revelation, server-wait, Gate4 and integrated suites all PASS.
- Dedicated NPC lifecycle test: PASS (`tools/capture/test_npc_lifecycle.py`): table-derived cafe NPC 17010100, 24461/24462 transform, 24500-24503 interaction record persistence, 10303 cafe action, shop 202 ordering and reconnect.
- Wallborne Maze / collection lifecycle test: PASS (`tools/capture/test_wallborne_maze.py`): official 20104 child fields, block_list and skip_dynamic filtering without mutation, minimal static 20101 rows, 20100 delete_uid + status=1 reset push order, active-child preservation, direct completed reoperate without 20100, 104039 battle-win unlock, field 12/23 metadata mapping, replay no double pay.
- Dedicated server-wait tests: PASS for types 3/6/31/41/52 across 7 `itestwait` accounts (`tools/capture/test_server_waits.py`).
- Gate 4 mechanics tests: PASS for affinity 42/53 quota/gift, Event=3 letter delivery and type 2 atomic item spend (`tools/capture/test_gate4_mechanics.py`).
- Checkpoint selftest PASS; protected tester4 snapshot read-only.
- Real-client: tester4 confirmed Revelation pull animation/result screen, detailed 20806/20807 attributes, character upgrades refreshing displayed attributes, motive leveling to 20 and natural main-story progression into 11003 at the cafe ordering step. Cafe NPC table/transform and interaction-record fixes, motive/character ascension world-level off-by-one fixes and the Wallborne Maze reset/config fixes are implemented and automatically tested (see `docs/TESTER4-CAFE-ASCENSION-MAZE-20261225.md`); real-client retest pending. Checkpoint `pre_cafe_20261224_2330` preserved.


## 2026-12-26 continuation status
- Deployment gate: restored two-process recorder architecture; `recording_preflight.py --mode prestart` PASS; synthetic traffic path verified through public port 40000.
- New automated coverage: `test_batchde_gameplay.py` PASS (talents, urban memory, coffee, expose, wind roads, business rewards); all previously passing gameplay suites remain PASS (112 Rust tests, 14 Python suites); `test_gameplay_systems.py` PASS 86/86; `test_prologue_flow.py` PASS both Hugin and Munin after advancing task 10001 via real 10303 actions before 10132 (outdated fixture, not a server regression).
- Newly implemented: talents, urban memory full observe lifecycle, coffee stage lifecycle, expose queries/counts, wind-road catalog and unlock, business rewards 22600/22601, task-driven collection unlocks, attribute source slots 4/6/8.
- Still not real-client verified: all second-session features. Evidence gaps documented in `docs/PROGRESSION-INTEGRITY-REVIEW.md` and `docs/OVERNIGHT-2026-12-25-REPORT.md`.
- Recorder soak: 10-minute initial soak found and documented handle leak; 3-minute post-fix soak stable (handles 119->121, 0 bad JSON, 37.8 MB WS); details in `docs/RECORDER-SOAK-2026-12-26.md`.

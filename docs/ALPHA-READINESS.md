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
| Temporary-team lifecycle | In progress | awaiting evidence report; verification_pending |
| World clock lifecycle | In progress | awaiting evidence report; current explicit slip/relog path auto tested |
| Remaining main-story unsupported server actions | Partial | P0 waits 3/6/31/41/52 implemented unverified; 13 types still unsupported incl. 17 mode2, 42/53 affinity quota, 54/50/49/27/51/2; priority report `docs/UNSUPPORTED-TYPES-PRIORITY.md` |

## P1 - essential gameplay

| System | Status | Evidence / remaining |
| --- | --- | --- |
| Case/clue/stage catalog and types 7/8/17/18/34/35/36 | Implemented: types 7/8/18/34/35/36 auto tested; type 17 partial mode2 | integrated 4n/4o; real-client pending |
| First Motive grant/equip/unequip | Implemented, auto tested, real-client partial | tester4 had missing Motive before recovery; batch 2 fixes |
| Lorin/newcomer presentation | Implemented, auto tested | 10107/23916/10206/10217; pending real client |
| Character/team/motive/inventory reward persistence | Implemented, partial transaction coverage | journal for finalization; additional interruption cases pending |
| Map/instance entry-exit-return | Implemented, partially real-client verified | tester4 early exit/city return; normal full Mind Palace pending |
| World time adjustment | Implemented, auto tested | 20012/20013/20014/20015; pending real client |
| Temporary character attributes | 4 preserved, 2 official-derived, 215 approximation | pending combat verification |
| Remaining unsupported types | 18 unsupported | see priority report once delivered |

## P2 - minor accuracy / non-blocking

- Weather derivation without explicit evidence.
- Scenario 20027 internal interactions remain client driven.
- Temporary profile numerical accuracy for derived rows.
- Type 17 mode 2 condition unknown; currently honest barrier.
- Type 18 semantics inferred as finished-stage wait; real-client check needed.

## P3 - deferred

- GM dashboard checkpoint exposure.
- Expanded evidence collection infrastructure.
- Advanced patch compatibility infrastructure.
- Full case board rollback/checkpoint (`10710` back returns honest failure).

## Verification summary

- Rust workspace tests: 46 passed, 0 failed.
- Integrated synthetic replay: PASS across 30 synthetic accounts (cases 4n/4o, Mind Palace 4/4b/4f, finalization 4k/4l/4m).
- Checkpoint selftest PASS; protected tester4 snapshot read-only.
- Real-client: tester4 preserved; no tester5/full replay requested.

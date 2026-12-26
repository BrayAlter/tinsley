# Executable quest progression results

Generated 2026-12-26 15:06:52 UTC against port 41000 using isolated seeded accounts (protocol-level simulation; not real-client verification).

Drivers now evaluate parameter modes per action (type54 p3=1 supported, p3=0 barred; type17 mode0 supported, mode2 barred), seed type54 p3=1 referenced-completed prerequisites, and auto-skip type54 server waits. Remaining limitation: side-task map sequencing (4/44/46) still not implemented and kept not_drivable; case34 sequential endings and type53 affinity still not driven.

| Status | Quests |
|---|---:|
| not_drivable | 63 |
| not_eligible_for_client_driver | 62 |
| passed | 785 |

## Not drivable

| Task | Reason |
|---|---|
| 11002 | type20 prerequisite task 91001 needs server target types [4, 44, 46] |
| 11007 | type20 prerequisite task 11008 needs server target types [4, 44, 46] |
| 11009 | type20 prerequisite task 11004 needs server target types [4, 46] |
| 11011 | type20 prerequisite task 11012 needs server target types [4, 46] |
| 11014 | type20 prerequisite task 11015 needs server target types [44, 46] |
| 11017 | type20 prerequisite task 11018 needs server target types [4, 44, 46] |
| 11024 | type20 prerequisite task 11023 needs server target types [4, 46] |
| 11026 | type20 prerequisite task 11024 needs server target types [20] |
| 11036 | type20 prerequisite task 11027 needs server target types [44, 46] |
| 21122 | type20 prerequisite task 21120 needs server target types [23, 37] |
| 21135 | type20 prerequisite task 21136 needs server target types [44, 46] |
| 41012 | action 4101200300 server target 53 needs dedicated driver |
| 70107 | type20 prerequisite task 70125 needs server target types [4, 44, 46] |
| 70108 | type20 prerequisite task 70115 needs server target types [46] |
| 70119 | type20 prerequisite task 70127 needs server target types [20] |
| 80360 | case34 stage conflict case 2011: 2011105 vs 20111032 |
| 80432 | type20 prerequisite task 80436 uses type54 p3=0 (evidence barrier) |
| 80433 | type20 prerequisite task 80431 uses type17 mode2 (evidence barrier) |
| 80434 | type20 prerequisite task 80431 uses type17 mode2 (evidence barrier) |
| 80435 | type20 prerequisite task 80431 uses type17 mode2 (evidence barrier) |
| 80438 | type20 prerequisite task 80436 uses type54 p3=0 (evidence barrier) |
| 80439 | type20 prerequisite task 80436 uses type54 p3=0 (evidence barrier) |
| 80465 | type20 prerequisite task 80462 uses type54 p3=0 (evidence barrier) |
| 80466 | type20 prerequisite task 80462 uses type54 p3=0 (evidence barrier) |
| 80472 | type20 prerequisite task 80462 uses type54 p3=0 (evidence barrier) |
| 80473 | type20 prerequisite task 80462 uses type54 p3=0 (evidence barrier) |
| 80474 | type20 prerequisite task 80462 uses type54 p3=0 (evidence barrier) |
| 80475 | type20 prerequisite task 80462 uses type54 p3=0 (evidence barrier) |
| 80509 | case34 stage conflict case 2006: 20061051 vs 20061052 |
| 80611 | type20 prerequisite task 80608 uses type54 p3=0 (evidence barrier) |
| 80612 | type20 prerequisite task 80608 uses type54 p3=0 (evidence barrier) |
| 80614 | type20 prerequisite task 80608 uses type54 p3=0 (evidence barrier) |
| 80615 | type20 prerequisite task 80608 uses type54 p3=0 (evidence barrier) |
| 80616 | type20 prerequisite task 80608 uses type54 p3=0 (evidence barrier) |
| 80617 | type20 prerequisite task 80608 uses type54 p3=0 (evidence barrier) |
| 80704 | type20 prerequisite task 80702 uses type54 p3=0 (evidence barrier) |
| 80705 | type20 prerequisite task 80701 needs server target types [51] |
| 80706 | type20 prerequisite task 80701 needs server target types [51] |
| 80708 | type20 prerequisite task 80701 needs server target types [51] |
| 80709 | type20 prerequisite task 80701 needs server target types [51] |
| 80711 | type20 prerequisite task 80701 needs server target types [51] |
| 80712 | type20 prerequisite task 80726 needs server target types [20] |
| 80713 | type20 prerequisite task 80702 uses type54 p3=0 (evidence barrier) |
| 80714 | type20 prerequisite task 80701 needs server target types [51] |
| 80715 | type20 prerequisite task 80727 needs server target types [20] |
| 80716 | type20 prerequisite task 80702 uses type54 p3=0 (evidence barrier) |
| 80717 | type20 prerequisite task 80728 needs server target types [20] |
| 80718 | type20 prerequisite task 80703 uses type54 p3=0 (evidence barrier) |
| 80824 | case34 stage conflict case 2010: 2010106 vs 20101042 |
| 80827 | type20 prerequisite task 80819 uses type54 p3=0 (evidence barrier) |
| 80828 | type20 prerequisite task 80819 uses type54 p3=0 (evidence barrier) |
| 80829 | type20 prerequisite task 80808 uses type54 p3=0 (evidence barrier) |
| 80830 | type20 prerequisite task 80808 uses type54 p3=0 (evidence barrier) |
| 81210 | type20 prerequisite task 81206 uses type54 p3=0 (evidence barrier) |
| 81213 | type20 prerequisite task 81206 uses type54 p3=0 (evidence barrier) |
| 81214 | type20 prerequisite task 81206 uses type54 p3=0 (evidence barrier) |
| 81215 | type20 prerequisite task 81207 uses type54 p3=0 (evidence barrier) |
| 81216 | type20 prerequisite task 81207 uses type54 p3=0 (evidence barrier) |
| 81502 | case34 stage conflict case 2012: 2012106 vs 20121032 |
| 111001 | action 11100100101 server target 41_p2_0 needs dedicated driver |
| 111002 | type20 prerequisite task 111001 uses type41 p2=0 (evidence barrier) |
| 111014 | type20 prerequisite task 111019 needs server target types [4, 44, 46] |
| 11233802 | type20 prerequisite task 11233801 needs server target types [20] |

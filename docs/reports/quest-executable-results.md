# Executable quest progression results

Generated 2026-12-26 17:06:20 UTC against port 41000 using isolated seeded accounts (protocol-level simulation; not real-client verification). Tested commit: `16b55b2`. Dataset battle rows: 41 (12 promoted).

Natural driver coverage: type54 p3=1/type17 mode0 granular eligibility, recursive nested type20 prerequisites, fixed-point side lifecycle sweep with side->main finalization, map-entry/exit waits, scripted character unlock (provisional for 11002). Seeded-prerequisite fallback not used.

| Status | Quests |
|---|---:|
| not_drivable | 48 |
| not_eligible_for_client_driver | 62 |
| passed | 800 |

## Not eligible

9036, 9037, 9039, 21001, 21120, 31122, 41004, 41006, 41007, 41008, 70100, 80101, 80102, 80103, 80104, 80105, 80201, 80202, 80204, 80205, 80305, 80431, 80436, 80437, 80462, 80463, 80464, 80608, 80609, 80701, 80702, 80703, 80707, 80726, 80727, 80728, 80801, 80808, 80814, 80819, 81201, 81206, 81207, 81401, 81501, 81607, 111004, 111017, 910003, 11113701, 11123701, 11133701, 11143701, 11213701, 11223702, 11233701, 11243701, 11253701, 11263701, 11413701, 11423701, 61039900

## Not drivable

| Task | Reason |
|---|---|
| 21122 | type20 prerequisite task 21120 needs server target types [23, 37] |
| 41012 | action 4101200300 server target 53 needs dedicated driver |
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
| 80712 | type20 prerequisite task 80726 uses type54 p3=0 (evidence barrier) |
| 80713 | type20 prerequisite task 80702 uses type54 p3=0 (evidence barrier) |
| 80714 | type20 prerequisite task 80701 needs server target types [51] |
| 80715 | type20 prerequisite task 80727 uses type54 p3=0 (evidence barrier) |
| 80716 | type20 prerequisite task 80702 uses type54 p3=0 (evidence barrier) |
| 80717 | type20 prerequisite task 80728 uses type54 p3=0 (evidence barrier) |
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

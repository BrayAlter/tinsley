# Executable quest progression results

Generated 2026-12-26 14:02:48 UTC against deployed port 41000 using isolated seeded accounts (protocol-level simulation; not real-client verification).

Current reusable drivers:
- client action reports (server_target_type 0), reward/start/case actions (1, 7, 8, 15, 35), hand-in spending (2), ownership/level/letter/shop/world-time gates (3, 6, 41, 52, 26),
- case stage waits/clue ownership/task-stage completion/publish-stage waits (17 mode 0, 18, 34, 36) seeded from authored case prerequisites,
- referenced-completed-task waits (20) driven by finishing the referenced task through its own authored actions as an active side task (real side finish event; no completed_tasks forcing),
- map transitions (4 arrival, 46 return/map-open, 44 exit step-entry auto completion), NPC map wait + interaction report (31), and dungeon-clear completion (28, side-task 20204/20205 flow),
- case unlock/clue grant/hide, optional-only step full action reporting, server auto-wait skipping and login-sweep detection.

Quests needing unsupported server types (evidence barriers) remain not_eligible; quests whose prerequisites need unsupported/map-side drivers or conflicting case34 stages remain not_drivable.

| Status | Quests |
|---|---:|
| not_drivable | 72 |
| not_eligible_for_client_driver | 96 |
| passed | 742 |

## Not drivable by current drivers

| Task | Reason |
|---|---|
| 11002 | type20 prerequisite task 91001 needs server target types [4, 44, 46] |
| 11005 | type20 prerequisite task 91004 needs server target types [4, 44, 46] |
| 11007 | type20 prerequisite task 11008 needs server target types [4, 44, 46] |
| 11009 | type20 prerequisite task 11004 needs server target types [4, 46] |
| 11011 | type20 prerequisite task 11012 needs server target types [4, 46] |
| 11014 | type20 prerequisite task 11015 needs server target types [44, 46] |
| 11017 | type20 prerequisite task 11018 needs server target types [4, 44, 46] |
| 11024 | type20 prerequisite task 11023 needs server target types [4, 46] |
| 11026 | type20 prerequisite task 11024 needs server target types [20, 46] |
| 11031 | type20 prerequisite task 11030 needs server target types [46] |
| 11034 | type20 prerequisite task 11033 needs server target types [44, 46] |
| 11036 | type20 prerequisite task 11027 needs server target types [44, 46] |
| 11037 | type20 prerequisite task 11029 needs server target types [46] |
| 11038 | type20 prerequisite task 11030 needs server target types [46] |
| 21122 | type20 prerequisite task 21120 needs server target types [23, 37, 44, 46] |
| 21135 | type20 prerequisite task 21136 needs server target types [44, 46] |
| 41012 | action 4101200300 server target 53 needs dedicated driver |
| 70119 | type20 prerequisite task 70127 needs server target types [20, 44, 46] |
| 80360 | type20 prerequisite task 80358 needs server target types [54] |
| 80432 | type20 prerequisite task 80436 needs server target types [54] |
| 80433 | type20 prerequisite task 80431 uses type17 mode2 (evidence barrier) |
| 80434 | type20 prerequisite task 80431 uses type17 mode2 (evidence barrier) |
| 80435 | type20 prerequisite task 80431 uses type17 mode2 (evidence barrier) |
| 80438 | type20 prerequisite task 80436 needs server target types [54] |
| 80465 | type20 prerequisite task 80462 needs server target types [54] |
| 80466 | type20 prerequisite task 80462 needs server target types [54] |
| 80472 | type20 prerequisite task 80462 needs server target types [54] |
| 80473 | type20 prerequisite task 80462 needs server target types [54] |
| 80474 | type20 prerequisite task 80462 needs server target types [54] |
| 80475 | type20 prerequisite task 80462 needs server target types [54] |
| 80509 | case34 stage conflict case 2006: 20061051 vs 20061052 |
| 80611 | type20 prerequisite task 80608 needs server target types [54] |
| 80612 | type20 prerequisite task 80608 needs server target types [54] |
| 80614 | type20 prerequisite task 80608 needs server target types [54] |
| 80615 | type20 prerequisite task 80608 needs server target types [54] |
| 80616 | type20 prerequisite task 80608 needs server target types [54] |
| 80617 | type20 prerequisite task 80608 needs server target types [54] |
| 80704 | type20 prerequisite task 80702 needs server target types [54] |
| 80705 | type20 prerequisite task 80701 needs server target types [51] |
| 80706 | type20 prerequisite task 80701 needs server target types [51] |
| 80708 | type20 prerequisite task 80701 needs server target types [51] |
| 80711 | type20 prerequisite task 80701 needs server target types [51] |
| 80712 | type20 prerequisite task 80726 needs server target types [20, 54] |
| 80713 | type20 prerequisite task 80702 needs server target types [54] |
| 80714 | type20 prerequisite task 80701 needs server target types [51] |
| 80715 | type20 prerequisite task 80727 needs server target types [20, 54] |
| 80716 | type20 prerequisite task 80702 needs server target types [54] |
| 80717 | type20 prerequisite task 80728 needs server target types [20, 54] |
| 80718 | type20 prerequisite task 80703 needs server target types [54] |
| 80824 | case34 stage conflict case 2010: 2010106 vs 20101042 |
| 80827 | type20 prerequisite task 80819 needs server target types [54] |
| 80828 | type20 prerequisite task 80819 needs server target types [54] |
| 80829 | type20 prerequisite task 80808 needs server target types [54] |
| 80830 | type20 prerequisite task 80808 needs server target types [54] |
| 80914 | type20 prerequisite task 80909 needs server target types [54] |
| 80915 | type20 prerequisite task 80909 needs server target types [54] |
| 80916 | type20 prerequisite task 80910 needs server target types [54] |
| 80917 | type20 prerequisite task 80910 needs server target types [54] |
| 81210 | type20 prerequisite task 81206 needs server target types [54] |
| 81213 | type20 prerequisite task 81206 needs server target types [54] |
| 81214 | type20 prerequisite task 81206 needs server target types [54] |
| 81215 | type20 prerequisite task 81207 needs server target types [54] |
| 81216 | type20 prerequisite task 81207 needs server target types [54] |
| 81313 | type20 prerequisite task 81308 needs server target types [54] |
| 81314 | type20 prerequisite task 81308 needs server target types [54] |
| 81315 | type20 prerequisite task 81309 needs server target types [54] |
| 81316 | type20 prerequisite task 81309 needs server target types [54] |
| 81502 | case34 stage conflict case 2012: 2012106 vs 20121032 |
| 111001 | action 11100100101 server target 41_p2_0 needs dedicated driver |
| 111002 | type20 prerequisite task 111001 uses type41 p2=0 (evidence barrier) |
| 111014 | type20 prerequisite task 111019 needs server target types [4, 44, 46] |
| 11233802 | type20 prerequisite task 11233801 needs server target types [20] |

## Not eligible (scanner unsupported server target types)

| Task | Reason |
|---|---|
| 9036 | unsupported server target types: 27 |
| 9037 | unsupported server target types: 27 |
| 9039 | unsupported server target types: 27 |
| 21001 | unsupported server target types: 50 |
| 21120 | unsupported server target types: 23,37 |
| 30305 | unsupported server target types: 17 |
| 31122 | unsupported server target types: 27 |
| 41004 | unsupported server target types: 27 |
| 41006 | unsupported server target types: 33 |
| 41007 | unsupported server target types: 49 |
| 41008 | unsupported server target types: 43 |
| 70100 | unsupported server target types: 17,23 |
| 70105 | unsupported server target types: 17 |
| 70106 | unsupported server target types: 54 |
| 70107 | unsupported server target types: 54 |
| 70108 | unsupported server target types: 54 |
| 70109 | unsupported server target types: 17 |
| 70111 | unsupported server target types: 17 |
| 70130 | unsupported server target types: 17 |
| 70131 | unsupported server target types: 17 |
| 80101 | unsupported server target types: 49 |
| 80102 | unsupported server target types: 49 |
| 80103 | unsupported server target types: 49 |
| 80104 | unsupported server target types: 49 |
| 80105 | unsupported server target types: 49 |
| 80114 | unsupported server target types: 17 |
| 80201 | unsupported server target types: 49 |
| 80202 | unsupported server target types: 49 |
| 80204 | unsupported server target types: 49 |
| 80205 | unsupported server target types: 27,49 |
| 80215 | unsupported server target types: 17 |
| 80301 | unsupported server target types: 17 |
| 80305 | unsupported server target types: 51 |
| 80351 | unsupported server target types: 17 |
| 80358 | unsupported server target types: 54 |
| 80359 | unsupported server target types: 54 |
| 80397 | unsupported server target types: 54 |
| 80398 | unsupported server target types: 54 |
| 80401 | unsupported server target types: 17 |
| 80431 | unsupported server target types: 17 |
| 80436 | unsupported server target types: 54 |
| 80437 | unsupported server target types: 54 |
| 80439 | unsupported server target types: 54 |
| 80461 | unsupported server target types: 17 |
| 80462 | unsupported server target types: 54 |
| 80463 | unsupported server target types: 54 |
| 80464 | unsupported server target types: 54 |
| 80501 | unsupported server target types: 17 |
| 80601 | unsupported server target types: 17 |
| 80608 | unsupported server target types: 54 |
| 80609 | unsupported server target types: 54 |
| 80610 | unsupported server target types: 54 |
| 80701 | unsupported server target types: 17,51 |
| 80702 | unsupported server target types: 54 |
| 80703 | unsupported server target types: 54 |
| 80707 | unsupported server target types: 51 |
| 80709 | unsupported server target types: 17 |
| 80726 | unsupported server target types: 54 |
| 80727 | unsupported server target types: 54 |
| 80728 | unsupported server target types: 54 |
| 80801 | unsupported server target types: 50 |
| 80802 | unsupported server target types: 17 |
| 80807 | unsupported server target types: 17 |
| 80808 | unsupported server target types: 54 |
| 80814 | unsupported server target types: 17 |
| 80819 | unsupported server target types: 54 |
| 80901 | unsupported server target types: 17 |
| 80909 | unsupported server target types: 54 |
| 80910 | unsupported server target types: 54 |
| 81201 | unsupported server target types: 17 |
| 81206 | unsupported server target types: 54 |
| 81207 | unsupported server target types: 54 |
| 81301 | unsupported server target types: 17 |
| 81308 | unsupported server target types: 54 |
| 81309 | unsupported server target types: 54 |
| 81401 | unsupported server target types: 17 |
| 81501 | unsupported server target types: 17 |
| 81607 | unsupported server target types: 17 |
| 81608 | unsupported server target types: 54 |
| 81609 | unsupported server target types: 54 |
| 111004 | unsupported server target types: 50 |
| 111017 | unsupported server target types: 50 |
| 910003 | unsupported server target types: 54 |
| 11113701 | unsupported server target types: 47,48 |
| 11123701 | unsupported server target types: 47,48 |
| 11133701 | unsupported server target types: 47,48 |
| 11143701 | unsupported server target types: 47,48 |
| 11213701 | unsupported server target types: 47,48 |
| 11223702 | unsupported server target types: 47,48 |
| 11233701 | unsupported server target types: 47,48 |
| 11243701 | unsupported server target types: 47,48 |
| 11253701 | unsupported server target types: 47,48 |
| 11263701 | unsupported server target types: 47,48 |
| 11413701 | unsupported server target types: 47,48 |
| 11423701 | unsupported server target types: 47,48 |
| 61039900 | unsupported server target types: 27 |

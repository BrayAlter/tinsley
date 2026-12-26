# Executable quest progression results

Generated 2026-12-26 13:14:29 UTC against deployed port 41000 using isolated seeded accounts (protocol-level simulation; not real-client verification).

Scope: tasks whose authored normal actions use only protocol-drivable action types (client-driven 0 plus deterministic report drivers 1,7,8,15,35). Each quest is seeded in an isolated account at step 0 with authored prerequisites for referenced-completed-task waits, level/item/letter/shop state where applicable, then walked through its necessary actions (or all actions for optional-only steps). Validation checks 10304 result/order, 10302 step/finish updates, persisted finish, reward-related frames and reconnect idempotence. Quests containing map/scene transitions, case-stage waits, affinity, timers, ownership waits or dungeon-clear hooks are classified `not_drivable` with the exact action/type reason; they are not marked passed.

| Status | Quests |
|---|---:|
| not_drivable | 233 |
| not_eligible_for_client_driver | 96 |
| passed | 581 |

## Not drivable by current action-report driver

| Task | Reason |
|---|---|
| 10001 | action 100010700 server target 4 needs dedicated driver |
| 10002 | action 1000200100 server target 4 needs dedicated driver |
| 11001 | action 110012101 server target 46 needs dedicated driver |
| 11002 | action 1100200801 server target 46 needs dedicated driver |
| 11003 | action 1100304000 server target 52 needs dedicated driver |
| 11004 | action 1100400100 server target 4 needs dedicated driver |
| 11005 | action 1100500301 server target 34 needs dedicated driver |
| 11007 | action 1100700800 server target 18 needs dedicated driver |
| 11008 | action 110077500 server target 4 needs dedicated driver |
| 11009 | action 1100900100 server target 26 needs dedicated driver |
| 11010 | action 1101000600 server target 34 needs dedicated driver |
| 11011 | action 1101102300 server target 46 needs dedicated driver |
| 11012 | action 1101200000 server target 4 needs dedicated driver |
| 11014 | action 1101400100 server target 26 needs dedicated driver |
| 11015 | action 1101503600 server target 44 needs dedicated driver |
| 11017 | action 1101700100 server target 26 needs dedicated driver |
| 11018 | action 1101800100 server target 4 needs dedicated driver |
| 11020 | action 1102005000 server target 18 needs dedicated driver |
| 11023 | action 1102300100 server target 4 needs dedicated driver |
| 11024 | action 1102400200 server target 46 needs dedicated driver |
| 11025 | action 1102505503 server target 46 needs dedicated driver |
| 11026 | action 1102600100 server target 20 needs dedicated driver |
| 11027 | action 1102701000 server target 44 needs dedicated driver |
| 11028 | action 1102801200 server target 34 needs dedicated driver |
| 11029 | action 1102903700 server target 46 needs dedicated driver |
| 11030 | action 1103000802 server target 46 needs dedicated driver |
| 11031 | action 1103100100 server target 20 needs dedicated driver |
| 11033 | action 1103300700 server target 44 needs dedicated driver |
| 11034 | action 1103400100 server target 20 needs dedicated driver |
| 11035 | action 1103500100 server target 20 needs dedicated driver |
| 11036 | action 1103600500 server target 46 needs dedicated driver |
| 11037 | action 1103700100 server target 20 needs dedicated driver |
| 11038 | action 1103800100 server target 20 needs dedicated driver |
| 21122 | action 2112202300 server target 46 needs dedicated driver |
| 21135 | action 2113500400 server target 26 needs dedicated driver |
| 21136 | action 2113602400 server target 44 needs dedicated driver |
| 30301 | action 3030101100 server target 20 needs dedicated driver |
| 30302 | action 3030200600 server target 20 needs dedicated driver |
| 30303 | action 3030300400 server target 20 needs dedicated driver |
| 30304 | action 3030400600 server target 20 needs dedicated driver |
| 30306 | action 3030600600 server target 20 needs dedicated driver |
| 30307 | action 3030700500 server target 20 needs dedicated driver |
| 30308 | action 3030800600 server target 20 needs dedicated driver |
| 30310 | action 3031001400 server target 26 needs dedicated driver |
| 30312 | action 3031200200 server target 20 needs dedicated driver |
| 31001 | action 3100101000 server target 26 needs dedicated driver |
| 31011 | action 3101104100 server target 18 needs dedicated driver |
| 31015 | action 310152000 server target 2 needs dedicated driver |
| 31017 | action 3101704000 server target 2 needs dedicated driver |
| 31037 | action 3103701500 server target 3 needs dedicated driver |
| 31046 | action 3104601300 server target 2 needs dedicated driver |
| 31081 | action 3108102000 server target 26 needs dedicated driver |
| 31093 | action 310930100 server target 20 needs dedicated driver |
| 31100 | action 3110000700 server target 28 needs dedicated driver |
| 31101 | action 3110100500 server target 28 needs dedicated driver |
| 31102 | action 3110200500 server target 28 needs dedicated driver |
| 31103 | action 3110300500 server target 28 needs dedicated driver |
| 31104 | action 3110400500 server target 28 needs dedicated driver |
| 31116 | action 3111600500 server target 26 needs dedicated driver |
| 31117 | action 3111700400 server target 26 needs dedicated driver |
| 31137 | action 3113700500 server target 28 needs dedicated driver |
| 41002 | action 4100200900 server target 41 needs dedicated driver |
| 41005 | action 4100500900 server target 41 needs dedicated driver |
| 41011 | action 4101100100 server target 20 needs dedicated driver |
| 41012 | action 4101200300 server target 53 needs dedicated driver |
| 60001 | action 600010301 server target 20 needs dedicated driver |
| 70112 | action 7011200400 server target 20 needs dedicated driver |
| 70113 | action 7011300500 server target 34 needs dedicated driver |
| 70114 | action 7011400600 server target 44 needs dedicated driver |
| 70115 | action 7011501200 server target 46 needs dedicated driver |
| 70116 | action 7011601000 server target 44 needs dedicated driver |
| 70117 | action 7011700400 server target 44 needs dedicated driver |
| 70118 | action 7011800400 server target 44 needs dedicated driver |
| 70119 | action 7011900100 server target 20 needs dedicated driver |
| 70121 | action 7012100700 server target 44 needs dedicated driver |
| 70125 | action 7012501500 server target 44 needs dedicated driver |
| 70127 | action 7012701100 server target 20 needs dedicated driver |
| 70128 | action 7012800600 server target 44 needs dedicated driver |
| 80107 | action 8010700100 server target 3 needs dedicated driver |
| 80108 | action 8010801000 server target 20 needs dedicated driver |
| 80209 | action 8020900800 server target 20 needs dedicated driver |
| 80210 | action 8021001000 server target 20 needs dedicated driver |
| 80307 | action 8030700400 server target 20 needs dedicated driver |
| 80308 | action 8030800400 server target 20 needs dedicated driver |
| 80309 | action 8030900400 server target 20 needs dedicated driver |
| 80310 | action 8031000400 server target 20 needs dedicated driver |
| 80352 | action 8035200500 server target 20 needs dedicated driver |
| 80353 | action 8035300400 server target 20 needs dedicated driver |
| 80354 | action 8035400500 server target 20 needs dedicated driver |
| 80355 | action 8035500400 server target 20 needs dedicated driver |
| 80356 | action 8035600400 server target 20 needs dedicated driver |
| 80357 | action 8035700400 server target 20 needs dedicated driver |
| 80360 | action 8036000100 server target 20 needs dedicated driver |
| 80361 | action 8036100300 server target 20 needs dedicated driver |
| 80362 | action 8036200300 server target 20 needs dedicated driver |
| 80363 | action 8036300300 server target 20 needs dedicated driver |
| 80403 | action 8040300500 server target 20 needs dedicated driver |
| 80406 | action 8040600900 server target 34 needs dedicated driver |
| 80407 | action 8040700200 server target 34 needs dedicated driver |
| 80408 | action 8040800100 server target 20 needs dedicated driver |
| 80432 | action 8043200400 server target 20 needs dedicated driver |
| 80433 | action 8043300400 server target 20 needs dedicated driver |
| 80434 | action 8043400400 server target 20 needs dedicated driver |
| 80435 | action 8043500600 server target 20 needs dedicated driver |
| 80438 | action 8043800200 server target 20 needs dedicated driver |
| 80465 | action 8046500300 server target 20 needs dedicated driver |
| 80466 | action 8046600300 server target 20 needs dedicated driver |
| 80467 | action 8046700500 server target 20 needs dedicated driver |
| 80468 | action 8046800500 server target 20 needs dedicated driver |
| 80469 | action 8046900500 server target 20 needs dedicated driver |
| 80472 | action 8047200300 server target 20 needs dedicated driver |
| 80473 | action 8047300300 server target 20 needs dedicated driver |
| 80474 | action 8047400300 server target 20 needs dedicated driver |
| 80475 | action 8047500300 server target 20 needs dedicated driver |
| 80505 | action 8050500300 server target 34 needs dedicated driver |
| 80508 | action 8050800300 server target 34 needs dedicated driver |
| 80509 | action 8050900100 server target 20 needs dedicated driver |
| 80603 | action 8060300500 server target 20 needs dedicated driver |
| 80604 | action 8060400600 server target 20 needs dedicated driver |
| 80605 | action 8060500400 server target 20 needs dedicated driver |
| 80606 | action 8060600400 server target 20 needs dedicated driver |
| 80607 | action 8060700400 server target 20 needs dedicated driver |
| 80611 | action 8061100300 server target 20 needs dedicated driver |
| 80612 | action 8061200300 server target 20 needs dedicated driver |
| 80614 | action 8061400300 server target 20 needs dedicated driver |
| 80615 | action 8061500300 server target 20 needs dedicated driver |
| 80616 | action 8061600300 server target 20 needs dedicated driver |
| 80617 | action 8061700300 server target 20 needs dedicated driver |
| 80704 | action 8070400100 server target 20 needs dedicated driver |
| 80705 | action 8070500700 server target 20 needs dedicated driver |
| 80706 | action 8070600400 server target 20 needs dedicated driver |
| 80708 | action 8070800400 server target 20 needs dedicated driver |
| 80711 | action 8071100100 server target 20 needs dedicated driver |
| 80712 | action 8071200300 server target 20 needs dedicated driver |
| 80713 | action 8071300300 server target 20 needs dedicated driver |
| 80714 | action 8071400500 server target 20 needs dedicated driver |
| 80715 | action 8071500300 server target 20 needs dedicated driver |
| 80716 | action 8071600300 server target 20 needs dedicated driver |
| 80717 | action 8071700300 server target 20 needs dedicated driver |
| 80718 | action 8071800300 server target 20 needs dedicated driver |
| 80729 | action 8072900100 server target 20 needs dedicated driver |
| 80817 | action 8081700400 server target 34 needs dedicated driver |
| 80818 | action 8081800300 server target 34 needs dedicated driver |
| 80821 | action 8082100300 server target 20 needs dedicated driver |
| 80822 | action 8082200300 server target 20 needs dedicated driver |
| 80823 | action 8082300200 server target 20 needs dedicated driver |
| 80824 | action 8082400500 server target 20 needs dedicated driver |
| 80827 | action 8082700300 server target 20 needs dedicated driver |
| 80828 | action 8082800300 server target 20 needs dedicated driver |
| 80829 | action 8082900300 server target 20 needs dedicated driver |
| ... | 83 more in JSON |

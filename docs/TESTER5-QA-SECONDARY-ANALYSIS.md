# Tester5 QA — secondary findings (evidence analysis, partial)

Source worker: DeepSeek secondary QA investigator (`deleg_ca90d508`, 60 API calls, hit iteration cap before writing its own file). Findings below are reconstructed from its transcript/artifacts and verified against the preserved evidence where noted. Gaps are explicitly marked.

## Evidence attribution correction

The preserved bundle contains three connection logs:
- `mitm-1798253986-1.log` (02:59:46–03:06:39 UTC) is **tester4**, not tester5 (role <ROLE_ID_REDACTED>, map 100001001001). It must not be counted as tester5 QA evidence.
- `mitm-1798254435-2.log` is tester5 fresh role `<ROLE_ID_REDACTED>` (03:07:15–03:51:43 UTC), start wallet 0, roster `[1002]`, start map 900001001001 then 205001001001.
- `mitm-1798257134-3.log` is tester5 reconnect (03:52:14–04:14:10 UTC), task 11002 step 72, wallet1 61980, roster `[1001,1006,1011,1503,1016,1009,1010,1008]`.

Tester5-only capture totals: 2 connections, 5,482 app events (2,386 c2s, 3,096 s2c), 323 distinct commands. Remaining non-JSON lines are recorder `mitm #` headers and human-readable UDP annotation lines, not malformed JSON app records. The QA report file mentioned in the instruction is absent from the attachment directory; only the instruction text exists.

## Confirmed / investigated findings

### Revelation tutorial (P0)
Root cause and fix are in `docs/TESTER5-QA-REVELATION-FIX.md`: first single pull on pool 1001 must guarantee character 1004 (`11041004` + `21100003 x3`), which satisfies server wait type 3 on step `11002061`. Fixed in `1db1007`; tester5 live reconciliation applied through normal login replay after clone validation.

### Gacha banners, history, pity (P1)
Official `10723` evidence (`captures/mitm-1797997335-1.timeline.json`):
- initial list: 1001 ret=0; 1002/2001/3001/4001 ret=1 locked; top `is_first_gacha=1`, `is_first_mult=1`;
- after first single 1001 pull: all five ret=0, `is_first_mult=1`, `is_first_gacha` absent;
- pool 4001 disappears once its 50-draw cap is reached;
- 2002/3002 never appear in any official `10723`.

Implemented in current source: 10723 shows only open rules pools (removes phantom 2002/3002), hides a pool once its max_draws is reached, locks non-1001 pools until the first draw, rejects premature locked pulls (result 3), and unlocks 1002 after the tutorial pull (`data/gacha_rules.json` 1002 open=true). Automated test asserts exact pre/post pool state.

History/pity: no pull-history request exists in tester5 logs or the official capture; no history command implemented. Pity counters already travel in 10721/10723 fields 10/11/12/17 and localization strings "Remaining pulls until a 5-star Character/Motive" exist; client display wiring remains unverified.

### Open-world battles and rewards (P1)
Confirmed server behavior: `CMD_CS_LEAVE_BATTLE` on victory result=1 updates `expose_counts` (`20025`), persists a patrol kill + pushes `21502` for `battle_type==2` patrol clusters, and unlocks collection worlds; it emits **no reward grant or award/bag frame** for any tested battle. Tester5 recording has 7 battle leave events (6 victories, 1 result=4); the only patrol kill is monster `11120305` at 03:56:57 UTC (20025 + 21502 persisted). No authored per-monster reward/drop verification was completed, so this is a confirmed missing reward path but eligibility/drop tables remain unresolved. Do not fabricate drop amounts.

### Exploration / expose / collections (P1)
Sub-region discovery works (UDP location updates new subregions `100001001002` and `100001001001`, pushes 21204/21205; persisted in `world_tester5.json`). `21200->21201` is built only from discovered subregions. Expose `20019->20020` and `20023->20024` returned zero-length responses in sampled boot; `20024` stayed empty; expose counters only increment on battle victory and no code ties chests/collections/patrols to region/expose totals. Chest/collection lifecycle works and persists. Wind-road `21206/21207/21209/21210` requests appear (7× 21206) but exact unlock/response parity was not completed. Region percentage formulas remain unverified; no fabricated percentages were added.

### Compose / material conversion (P1)
No compose/recipe implementation exists in server source; tester5 never sent `22500/22501` (mini_exchange), `22510/22511`, or `20156/20157`. Localization confirms player-facing "Craft" (`1880000155`) with UI strings for Required Materials / Not enough materials / Start Challenge; exact request/recipe/response evidence is missing from the capture. Marked insufficient evidence; do not publish a claim or implement speculative conversion.

### Partner Debut trial (P1)
Display name "Partner Debut" confirmed; trial UI strings and temp-team notifications `23302/23303` occur; server log at 04:07:11 UTC shows `GET_BATTLE_DATA_REQ` cloning battle row 42010 from sibling 42001 and enters `battle type=5 field=250401501 play=310001` at 04:07:19. The synthetic enemy row is not recovered exact, so enemy initialization/completion remains evidence-gated. No fabricated enemies added.

### Wallborne Maze (P1)
Display name confirmed. Server collection reset ran (`reset 1 completed resettable maze boards, 4 stale children`, 03:34:46 UTC); `maze_claimed {"102050":[12010]}`. Tester5 issued puzzle interactions `22502/22503`, `22504/22505`, `22506/22507`, etc.; `20102` bodies/responses for maze parent operations were not decoded to completion. Movable-ball/object initialization remains evidence-gated.

### Achievements and constellation red dot (P2)
Achievement `20450` queried 13×; claims at 11:41:20 local (6 ids); `ach_tester5.json` completed `[10101,10102,40102,40108,40109,40110,50103]`, first six claimed, `50103` completed unclaimed. Popup timing/triggers not fully decoded. Constellation activation `22802` recorded at 03:48:17 UTC; red-point `10740/10742/10744` traffic present, but whether source 8 constellation red-dot entry should be emitted was not finalized. No speculative changes made.

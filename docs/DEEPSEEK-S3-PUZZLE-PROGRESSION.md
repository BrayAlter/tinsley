# DeepSeek Session 3 puzzle/progression investigation

## Side quests, reputation, 41012
- Corrected post-session tester5 state: 267 `side_tasks` entries (263 type-2 POIQuest + 4 type-1 `111002/99971/99972/99988`); 23 completed tasks (19 type-2: `9006,9003,9030,11251125,11131113,11261126,11141114,6103001,6106001,6104001,6105001,90062,1001,90063,9000,11411141,11111201,11120403,9020`); team level 14 exp 80; `accepted_tasks=[]`.
- Session 3 10301 at t_ms=8439 had processing=7 (`41012` + `1001,9006` + four type-1 tasks), finished=10, with 41012 in both lists. 10314 at t=8466 offered 21 accept tasks (`21135,21136,22125,31002,31009,...80728`).
- `90060100` at t=11467 produced FINISH 9006 + 19 NEW type-2 tasks; further completions produced 280 NEW / 19 FINISH frames in connection 1, matching 282 = 263 active + 19 completed. Client registered `2_9006`, `2_90061..3` in `SilverPalace.log`; no task creation failure.
- Reputation block: most completed POI tasks are authored `reward=0`; only `11111201` and `11120403` paid drop `500001` (+20 EXP each); collection drops added +40; total team exp 80 vs 1,275 needed for level 16. Zero-reward POI chain plus side-quest offer auto-accept gap is the natural blocker.
- Confirmed defects:
  1. Login path discarded `sync_team_world_frames` return at `gateway.rs:4743`, so 10315 type-1 unlock frames were built and `unlock_notified` mutated without sending. Session 3 logs contained zero 10315 type-1 frames (only 19 type-4); client only discovered offers via polling 10314. Implemented: login now appends sync frames to `extra`.
  2. 41012 appeared in both processing and finished tasks. Implemented: `encode_player_task_data_with_side` excludes finished IDs from processing; regression `test_s3_regressions.py` verifies 41012 finished-only.
  3. Offer `22125` has no accept conditions and is unlocked but never auto-started (`accepted_tasks=[]`; official control had it processing). No 10311/10316 occurred in Session 3; 10316 handler only stores condition/replies 10317. Still open; do not activate every root.
  4. 10315 type-4 AcceptSuccess is emitted for auto-completed type-2 POI tasks; client treats type-4 as accept-object destruction, mostly a no-op for type-2. Open hygiene issue.

## Puzzle P reset / disappearing movable object
- `22502/22503` snapshots: log1 t=8416 has static root `inst_id=205001001001, state=20501`; `22504/22505` only client update is `inst_id=11121007, state=1` at t=402159; `22506/22507` delete `111112010201` result 4703 (POI/task interact state, not verified puzzle root).
- Log2 reconnect/map snapshots retain `11121007 state=1` across maps `100001001004 → 801001001001 → 100001001001 → 203001001001`; no reset/delete frame for it.
- Client Lua `s_Common_PuzzleManager.lua:296-312` resets puzzle locally (`PuzzleInstance:ResetPuzzleInstance(true, Manual)`), no network send; `22504` is sent only when a static root completes; `lt_Common_Puzzle_Instance.lua:336-344` skips non-permanent objects if a static puzzle initializes as Finish. This is the best-supported mechanism for missing movable objects if an unfinished puzzle was persisted Finish, but `11121007` is not proven to be the reported unfinished puzzle.
- No P-key input trace/secured reset packet; targeted capture needed: video + logs for one known unfinished movable puzzle (Grab/Throw, leave, return, reconnect, press P) and a separate known-completed puzzle control (`11121007`/`9020`), recording `22502-22507`, `20100-20104`, client `ResetPuzzleInstance`/`Persist`/`StartGrab` lines. Do not add speculative server reset commands.

## Collection / reconnect
- Log2 `20104` creates new children for parent `103013` (`1000000032-35`) on return to High Peers; collecting them grants rewards without duplication. No new chest reset bug established; existing refresh-config fix preserved. `22506` delete result 4703 remains an open server-result code check.

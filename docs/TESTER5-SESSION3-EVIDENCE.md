# Tester5 Session 3 — evidence preservation and capture integrity

- Tested build: `e9abcce`; documentation tip at session start `416f4d4`.
- Bundle: `recordings/backups/qa/tester5_session3_20261226/` — 113 files, SHA-256 manifest (`manifest.json`): tester5 state, recorder logs, server/recorder/HTTP logs, PS client logs, QA report attachment.
- QA report stored at `docs/TESTER5-QA-SESSION3.md` (complete instruction including all additional observations).
- Protected checkpoints: `data/checkpoints/tester5_post_session3_20261226/` (19 tester5 state files + manifest). Earlier checkpoints preserved. Tester1–4 untouched.
- Tested server exe SHA-256: `b9bbad509e26fb404242cce1aeb117dbd6bfc341b829bb81688a070159822bd5`.
- Session 3 recorder connections (same tester5 account, recorder port 40000):
  - `mitm-1798267495-1.log`: connection epoch 1798267495 = 2026-12-26 06:44:55 UTC; 1,031 app events (318 c2s, 713 s2c).
  - `mitm-1798267956-2.log`: connection epoch 1798267956 = 2026-12-26 06:52:36 UTC; 1,589 app events (757 c2s, 832 s2c).
  - Total 2,620 app events; non-JSON lines are recorder headers/UDP text.
- Account attribution: both logs are tester5 (post-poi-bootstrap state continuity; state mtimes 06:58–07:00 UTC; no tester4 session in these files).
- Post-session tester5 state: main task 41012 step 6; side_tasks has 224 authored side tasks active (19 direct successors of completed 9006 plus further direct successors of completed side tasks such as 9003/9030/90063 etc); completed_tasks includes 9006, 9003, 9030, 11251125, 11131113, 11261126, 11141114, 6103001, 6106001, 6104001, 6105001, 90062, 1001, 90063, 9000, 11411141, 11111201, 11120403, 9020; team level 14 exp 80; wallet 68,760 (1).
- Session 3 protocol reconstruction: the client sent 10303 completion actions for 9006 and a chain of successor listener tasks; the server sent 308 `10302` task update frames in connection 1. Ordinary dungeon encounter `play_data` type 2 id `11110403` requested fight rows `[42001, 42002]` and received error result 1 (missing `42002`); Partner Debut and all other encountered attr ids were served. The player's "city dungeon has no enemies" is attributable to this missing flight row. Full reconstruction notes are in the consolidated report.

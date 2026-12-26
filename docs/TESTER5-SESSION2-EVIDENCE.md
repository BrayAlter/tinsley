# Tester5 Session 2 — evidence preservation and capture integrity

- Session 1 tested build: `6e93c1d`; Session 2 tested build: `fac6319`.
- Preserved Session 1 bundle: `recordings/backups/qa/tester5_20261226-0414/` (117 files).
- Preserved Session 2 bundle: `recordings/backups/qa/tester5_session2_20261226/` (152 files, SHA-256 manifest): tester5 state, recorder logs `mitm-1798262129-1.log` and `mitm-1798264133-2.log`, app/data/gate/UDP logs, server/recorder logs, PS client logs, QA instruction.
- QA reports stored at `docs/TESTER5-QA-REPORTS-SESSIONS-1-2.md` (consolidated instruction text with both complete raw QA reports).
- Checkpoints: `data/checkpoints/tester5_post_qa_20261226/` (before Revelation reconciliation), `tester5_post_reconcile_20261226/` (after `1db1007` reconciliation), `tester5_post_session2_20261226/` (after Session 2). Tester1–4 checkpoints untouched.
- Session 2 accounting: `mitm-1798262129-1.log` = 3,078 app events (1,334 c2s, 1,744 s2c), connection epoch 1798262129 (05:15:29 UTC) to 05:48:21 UTC; `mitm-1798264133-2.log` = 508 app events (247 c2s, 261 s2c), 05:48:53–06:00:21 UTC. Total 3,586 app events. Non-JSON lines are recorder headers and UDP annotation lines; no malformed JSON app records.
- Attribution: both Session 2 logs are tester5 (wallet/state continuity with post-reconciliation checkpoint; no tester4 login in the Session 2 files inspected).
- Ending tester5 state: main task 41012 step_idx 6 (`progress [[4101200600,1]]`, finished list includes `[10001,11001,11002,11003,41005,41012]`), team level 14 exp 0, side tasks `[111002,99971,99972,99988]`, completed ledger `[11000,91001,91003,41014]`, case 1002 stages through 1002104 with clues deduced, roster includes 1004, wallet1 65210.
- Deployment configuration remained verified during preservation; no server restart was performed before copying evidence.

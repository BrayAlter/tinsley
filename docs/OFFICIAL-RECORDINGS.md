# Official and verification recordings index

This file indexes the local protocol recordings used as evidence while building tinsley.
Raw recordings under `data/logs/` and generated timelines under `captures/` are gitignored
because they contain account login bodies and SDK tokens. Keep them local; this index is
the tracked pointer to what each recording contains and how to decode it.

## Official service recordings

| Recording | Local path | Evidence / known contents |
| --- | --- | --- |
| Prologue (2026-12-21) | `data/logs/mitm-1797807599-1.log`, `mitm-1797807700-1.log`, `mitm-1797808181-1.log` | Fresh prologue flow, character naming, starter combat and menus |
| Fresh account through The Return (2026-12-22) | `data/logs/mitm-1797929621-1.log` (1.6 MB) | Full official progression from account creation through task `11001` / The Return; used for replay conformance and quest successors |
| **Official Mind Palace and later story (2026-12-22)** | `data/logs/mitm-1797940676-1.log` (605 KB; 1617 decoded events, 240 distinct commands) | Mind Palace entry `212001001001`, map temporary team 6 / temp character `1006001`, investigation `91001002..91001010`, chest/collection `20102` -> `20104` children -> `20103` full item, exit to host city and later `11002027`; also red-dot `10741`/`10742`/`10744` samples |
| Integration and later-content session (2026-12-23) | `data/logs/mitm-1797997335-1.log` (2.7 MB) | Long official session used for collection, activity and shop/progression evidence |

Generated readable timeline for the Mind Palace recording (local, gitignored):

- `captures/mitm-1797940676-1.timeline.txt` (270 KB reading copy)
- `captures/mitm-1797940676-1.timeline.json` (1.7 MB machine-readable)

Regenerate any timeline from the repository root:

```bash
TINSLEY_PROTOS_DIR="recon/project_extract/SilverPalace/Content/Proto" \
TINSLEY_MSGID_FILE="recon/scripts_src/ProtoMsgId.lua" \
python tools/capture/analyze_capture.py data/logs/mitm-1797940676-1.log
```

Key offsets in the official Mind Palace recording (`t_ms` from the raw JSONL log):

- `t=299946`: `23303` / `10121` temporary character `1006001` and current map team `team_type=6`;
  `p_tmpcharactertable[1006001]` resolves to character `1001`, adaptive field `3` = gender-based
  main character; `p_mapdatatable[212001001001]` -> map team `3` -> `p_mapteamtable[3].InitTmpTeam=6`.
- `t=232152` / `t=234064`: `10016` and `10301` snapshots show the parallel investigation task
  `91001` at step `91001002` alongside main task `11002` step `11002009`, proving the map task is a
  persistent side task rather than a replacement for the main task.
- `t=1088870`–`1088873`: chest/collection lifecycle `20102` request -> four `20104` child
  placements -> `20103` parent full item with status 2 and `rotation#7` present, followed by
  bag/reward notifications (`10212` reason 12, `10217` show type 1).
- Later in the recording: `11002027` after returning from the instance to `100001001002`.

## Tester verification sessions (private server, not official)

Archived for regression comparison; never overwrite or delete when starting a new tester:

| Tester | Archive / recordings |
| --- | --- |
| tester1 (direct) | `data/logs/session-20261223-235713-direct/` |
| tester2 | `data/logs/session-20261224-003542-tester2/`, `mitm-1798043742-1.log` |
| tester3 | `data/logs/session-20261224-042326-tester3/`, `mitm-1798084526-1.log`, `mitm-1798085953-2.log` |
| tester4 (real client, all three connections) | `data/logs/session-20261224-1451-tester4/` with `README.txt`, `MANIFEST.sha256`, `server/` (three `mitm` logs, `server_ps.log`, `recorder.log`, gate streams), `client/SilverPalace.log`, and `account-state/`; generated timelines `captures/mitm-1798094084-1.timeline.*`, `captures/mitm-1798095142-2.timeline.*`, `captures/mitm-1798095513-3.timeline.*` |

Tester4 reconstruction notes: the real client sends `10013` to the host map and then `10015`;
`1798095142-2` #1389-1390 shows the missing server side-task advancement on `10015` (task
`91001` remained at `91001001`; official `1797940676-1` #591-596 advances to `91001002` before
`10016`). The early exit at #1553-1557 clears the old instance flag before `10015`, so the
`11002006` rollback was not sent and later `10301`/`10016` snapshots still reported `11002009`.

## Notes for future investigations

- Search the raw log by command with `python tools/capture/analyze_capture.py <file>` or read
  decoded fields in the generated timeline.
- The recording logs contain sensitive account identifiers; do not commit files from
  `data/logs/` or `captures/`.
- Recordings are evidence for rules and ordering, not payloads to replay verbatim.

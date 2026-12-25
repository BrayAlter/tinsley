# Recording Recovery and Integrity Report — `20261225-203913-official`

## Outcome

- The interrupted official recording survived. Original path:
  `recordings/official/20261225-203913-official/`.
- Untouched backup: `recordings/backups/official/20261225-203913-official-untouched/`
  - 63 files, 131,711,556 bytes.
  - SHA-256 tree comparison with original: **identical**.
  - Original `MANIFEST.sha256`: 62 entries, **0 bad**, **0 missing**, **0 unlisted** files.
- Separate recovered evidence directory:
  `recordings/recovery/official/20261225-203913-official/`
  - Raw server/client logs, original metadata copies, decoded timelines, recovered metadata,
    recovery report and verified `MANIFEST.sha256` (69 entries, 0 bad).
- Original session directory and metadata were not modified.

## Usable gameplay duration and timestamps

- Recorder session start: `2026-12-25T12:39:13.170Z`.
- Connection established: approx. `12:40:08Z`.
- First application event: **`2026-12-25T12:40:08.094084Z`** (`t_ms=493`, login request).
- Last application event: **`2026-12-25T14:43:42.283084Z`** (`t_ms=7,414,682`).
- Actual usable gameplay capture span: **7,414,189 ms = 2h 03m 34.189s**.
- Recorded session envelope (session creation to recovery finalization): 7,492,407 ms =
  2h 04m 52.407s.
- Recovered metadata `active_duration_ms` is now **7,414,189**, replacing the incorrect
  zero value from the interrupted recovery metadata.
- The capture covers the full connected gameplay period from first login through the last
  application event. The last ~23 seconds before recovery contain only handshake-only
  reconnects and zero application events.

## Event and raw-file integrity

- Application events: **10,188 total**, **6,234 incoming (s2c)**, **3,954 outgoing (c2s)**.
- Raw main capture independently parsed: **10,188 app events**, direction counts match
  metadata exactly.
- Recorder log `[rec]` lines: **10,188**, matching exactly.
- Main raw capture: `server/mitm-1798202407-1.log`, **7,907,637 bytes**, ends with newline.
  - 39,336 lines: 26,968 JSON records, 12,368 expected plain-text UDP/connection annotation
    lines; JSON parse failures: **0**.
  - JSON kinds: 10,188 app, 13,816 UDP, 2,962 data, 2 handshakes.
- 16 additional small `mitm-*.log` files from approx. `14:43:47Z` to `14:44:03Z` contain
  only handshake records and **0 application events**.
- No truncated JSON record or missing raw segment was found in the main capture.

## Gaps and continuity

- Pause markers: none.
- Application-event gaps >= 30 seconds: 8 natural idle/loading gaps, maximum **59.368 s**
  (`13:59:48.969Z` to `14:00:48.337Z`); others 51.900 s, 48.068 s, 44.780 s, and four gaps
  of 33-39 s.
- No evidence of a capture discontinuity inside the active main connection.
- Post-main period: backend remained alive and wrote 16 handshake-only reconnect logs until
  recovery at `14:44:05.577Z`; no gameplay events were captured after
  `14:43:42.283084Z`.

## Decoding and usability

- Existing analyzer decoded the recovered main capture successfully:
  - 26,969 decoded events, 415 distinct command IDs.
  - Timeline files: `decoded/mitm-1798202407-1.timeline.txt` and `.timeline.json`.
- Evidence is usable for subsequent gameplay reconstruction and compatibility analysis.
- Original raw logs contain authentication material; they remain under ignored
  `recordings/` paths and are not committed to Git. Sanitized documentation omits tokens and
  account identifiers.

## Limitations

- The session remains genuinely `interrupted` with `capture_complete: false`; recovery does
  not falsely mark it complete.
- The last ~23 seconds before recovery contain no gameplay events.

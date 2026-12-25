# Tinsley Gameplay Recorder Force-Close Investigation (2026-12-25)

## Summary

The ~2-hour recording session `20261225-203913-official` was interrupted when
`TinsleyGameplayRecorder.exe` terminated with an unhandled native exception at
`2026-12-25 22:43:37` local time (`14:43:37Z`). The exact failure is confirmed by Windows
Event Viewer and Windows Error Reporting (WER):

- Application Error event ID 1000: faulting module `RichEd20.DLL` version `5.31.23.1231`,
  exception code `0xc0000005` (access violation), fault offset `0x2ae20`.
- .NET Runtime event ID 1026: unhandled `System.AccessViolationException` with managed stack:
  - `System.Windows.Forms.RichTextBox.get_SelectedText()` / `get_SelectionLength()`
  - `System.Windows.Forms.TextBoxBase.set_SelectionStart(Int32)`
  - `TinsleyRecorder.MainForm.AppendEntry(LogEntry)`
  - `TinsleyRecorder.MainForm.RebuildLog()`
  - `TinsleyRecorder.MainForm.DrainNow()`
  - `TinsleyRecorder.MainForm.UiTick()` -> `System.Windows.Forms.Timer.OnTick`
- Windows Error Reporting event ID 1001: APPCRASH report ID `42b4f847-acef-44b5-9a75-45342e26d015`
  at `22:43:42` local; WER report archive contains `Report.wer` with the same signature.

**Confirmed root cause:** the live activity log used a native RichEdit `RichTextBox` and
per-line colored append/rebuild logic. On sustained high-volume log updates over ~2 hours,
the native RichEdit selection/stream path crashed inside `RichEd20.DLL` during
`RebuildLog()` -> `AppendEntry()` -> `SelectionStart`/`SelectionLength`/`SelectedText`.
This was an application-only GUI crash; the capture backend process continued writing raw
events and was later stopped by interrupted-session recovery.

## Crash timeline and evidence continuity

| Time (UTC) | Event |
|---|---|
| 12:39:13.170 | Recorder session started (waiting for game connection). |
| 12:40:08.094 | First application event captured. |
| 14:43:37 | GUI process crashed with RichEdit access violation (local 22:43:37). |
| 14:43:42.283 | Last application event captured by the still-running backend (10,188th app event). |
| 14:43:47 to 14:44:03 | 16 small capture logs written for handshake-only reconnect attempts; 0 application events. |
| 14:44:05.577 | User reopened application; recovery detected unfinished session, copied evidence, preserved it as `interrupted`, wrote manifest, and stopped owned backend. |

The recorded evidence was preserved because the backend is a child process whose raw logs
are persisted continuously. The GUI crash did not corrupt it, but the session was not
finalized normally and its metadata was incomplete until recovery.

## Confirmed defects

1. **Native RichEdit crash (P0, fatal).**
   - Existing code used `RichTextBox` with `SelectionStart`, `SelectionLength`,
     `SelectionColor`, `AppendText`, and `Clear`+re-append rebuild loops on every live-log
     update.
   - At sustained volume, `set_SelectionStart` invoked `get_SelectionLength` ->
     `get_SelectedText` -> `StreamOut` -> native `SendMessage` and crashed in `RichEd20.DLL`.
   - **Fix:** replaced the live log control with a bounded plain-text multiline `TextBox`;
     removed RichEdit selection/color/StreamOut calls from the hot path; added a single
     bounded rebuild for bursts (>64 entries) and capped displayed output to the most recent
     1,500 lines / ~180 KB. Search, severity filters, copy, clear, and auto-scroll behavior
     are preserved via plain-text formatting and severity tags.

2. **Recovered `active_duration_ms` was always zero (P1, evidence quality).**
   - `BuildMeta()` initialized `active_duration_ms = 0`; periodic `SaveMetaStatus()` did not
     update it; `RecoverInterruptedSessions()` copied the existing zero value instead of
     deriving duration from the recovered capture.
   - **Fix:** `LogMonitor` now tracks the first and last application-event `t_ms` and exposes
     `ActiveSpanMs`. Periodic metadata saves now persist `active_duration_ms`,
     `last_app_event_t_ms`, and `last_meta_save_utc`. Recovery now scans preserved
     `server/mitm-*.log` files to derive raw application-event counts, incoming/outgoing
     totals, first/last `t_ms`, capture span, and maximum inter-event gap. It keeps the
     session `interrupted` and `capture_complete = false`; it never marks it complete.
   - For this session, recovery now yields `active_duration_ms = 7,414,189` (2h 03m 34.189s)
     instead of 0. The original historical `session.json` was not modified; the recovered
     values are recorded separately in the recovery directory.

3. **No persistent application crash diagnostics (P2, diagnostics).**
   - No managed crash log existed for the GUI process.
   - **Fix:** `Program.cs` installs `Application.ThreadException` and
     `AppDomain.UnhandledException` handlers that append timestamped exception details to
     `data/recorder_gui/crash.log` (ignored local diagnostics). Native access violations may
     still terminate the process, but managed exceptions and any WER-observable failure are
     now recorded locally.

## Other investigated candidates (not the historical crash cause)

The following were inspected and did not cause this crash; preventive bounds were retained
or verified:

- Bounded engine UI queue (12,000 entries), `MainForm` retained entries (5,000), and bounded
  plain-text display (1,500 lines / 180 KB).
- Incremental capture parsing in `Monitor.cs` already reads bounded chunks per poll
  (512 KB capture / 256 KB recorder log) with partial-line carry-over; no unbounded file
  read or counter overflow was found.
- Background monitor exceptions are contained in `RecoverInterruptedSessions` and monitor
  loops; the historical failure occurred on the WinForms UI thread in native RichEdit code.
- Backend orphan continuation after GUI death preserved raw evidence; recovery stops owned
  backend PIDs and preserves partial files. The behavior was confirmed by the 16
  handshake-only logs and the recovered manifest.
- Disk space, file-access conflicts, process-monitoring failures, and backend termination
  were not indicated by the recovered logs or Windows events.

## Reliability verification performed

- Rebuilt `TinsleyGameplayRecorder.exe` with .NET Framework `csc.exe`.
- Self-test: **169 PASS, 0 FAIL**.
- New regression coverage:
  - Recovery computes active duration, raw incoming/outgoing counts, capture span, max idle
    gap, and preserves `interrupted` / `capture_complete = false`.
  - 12,000-entry live-log UI burst completes without RichEdit crash and keeps display text
    bounded (`<= 185,000` characters).
  - Accelerated 100,000-event recovery workload parses accurately and completed in **52 ms**
    in this run (bounded process/memory path; ~20 hours equivalent event volume at the
    observed 1.4 events/s rate).
- Real observed duration before the fix: backend captured **2h 03m 34.189s** continuously;
  GUI crashed at ~2h 03m 24s due to the RichEdit defect. This is real-duration backend
  evidence, not a post-fix GUI soak.

## Remaining verification limits

- A full 6-10 hour real-duration official gameplay soak with the fixed GUI was **not**
  completed in this development session. The fix is verified by targeted rejection of the
  crashing RichEdit path, bounded queue/UI stress tests, and the accelerated 100k-event
  recovery test, but extended post-fix real-duration stability remains a required
  verification step before claiming 6-10 hour GUI stability.
- The historical crash root cause is confirmed from Windows telemetry. The exact RichEdit
  internal bug at offset `0x2ae20` is a Microsoft native DLL failure; removing the RichEdit
  control from the live log path eliminates the confirmed trigger.
- Do not claim the recorder is stable for extended official gameplay solely from synthetic
  accelerated tests; report the tested duration honestly.

## Related files changed

- `tools/recorder-gui/MainForm.cs`: plain-text bounded live log, burst rebuild, no RichEdit
  selection/color APIs, stress-test helper.
- `tools/recorder-gui/Monitor.cs`: application-event first/last clock and `ActiveSpanMs`.
- `tools/recorder-gui/Engine.cs`: periodic active-duration metadata, recovery raw-capture
  statistics (`RecoverCaptureStats`).
- `tools/recorder-gui/Program.cs`: persistent crash diagnostics handlers.
- `tools/recorder-gui/Tests.cs`: recovery duration/counts/gap test, 12,000-entry UI burst
  test, accelerated 100,000-event recovery workload.
- `TinsleyGameplayRecorder.exe`: rebuilt.

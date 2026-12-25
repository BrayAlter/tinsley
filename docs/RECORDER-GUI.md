# Tinsley Gameplay Recorder (Windows desktop application)

`TinsleyGameplayRecorder.exe` is a standalone, dark-themed Windows desktop application that
controls the existing authorized recording backend so gameplay evidence can be collected without
terminal commands or an active Hermes session. It wraps the existing MITM recorder; it does not
modify gameplay, official server state, security or anti-cheat behaviour.

## First launch

1. Double-click `TinsleyGameplayRecorder.exe` in the repository root.
2. The first launch creates `data/recorder_gui/config.json` with sensible defaults (repository
   paths, client Saved folder, ports, disk and stall thresholds). Nothing needs to be installed:
   the application is a single .NET Framework 4.x WinForms executable built with the built-in
   Windows `csc.exe`.
3. Choose the recording environment in the left panel:
   - **Official Server** (default, official recording priority). Uses the official client's Saved
     folder, the official recording manifest derived from the live manifest, the keep-auth recording
     patch installed in that client, and the captured official directory snapshot
     `data/server_info_official.json` with the official gate target shown in **Settings**. It never
     starts the private game server. The recorder only dials the official gate when the game
     connects; the application itself makes no external network requests.
   - **Tinsley Private Server**. Uses the private client's Saved folder, starts a local private
     server or reuses one already running on the configured private ports, and records through the
     client-facing recorder port.
   Official and private Saved folders are stored separately in `data/recorder_gui/config.json`.
   Old single-folder configurations are migrated: a private Saved path is moved to the private
   profile and never carried into Official Server mode. Explicit stale cross-profile values are
   reported as warnings and rejected by preflight.
4. Click **Settings** only if paths or ports differ on this machine. Settings are saved once and
   apply to the next recording.

## Starting a recording

1. Click **Record**. Preflight runs automatically: repository and backend binary, data folder,
   disk space, client Saved folder, port ownership, and official mode checks (profile isolation,
   installed packages against the official recording manifest, keep-auth recording patch and HTTP
   port, captured directory snapshot, official gate target, and the manifest/directory served over
   local HTTP before any session counts as ready). Existing own Tinsley processes on required ports
   trigger an explicit confirmation before replacement. Official mode never starts the private
   game server, and stale listeners on private ports are stopped only when they belong to this
   repository's backend. A plain listening port is not treated as recording readiness.
2. The status moves through **Preparing** to **Waiting for game connection**. It does not claim
   the capture is healthy yet.
3. Launch or continue the game and log in. If the game was already connected before you clicked
   Record, restart the client/relogin once so it connects through the recorder's local gate.
4. When real bidirectional application traffic is observed, the state becomes **Recording** and
   the capture health indicator reads **Capture healthy**. Incoming/outgoing counters, file size,
   duration, session id and available disk space update live. The right panel shows the live
   activity log with timestamps, direction, severity, connection/state changes, and decoded
   recognized gameplay events from the backend monitor. Raw packet dumps stay out of the ordinary
   log; **Advanced diagnostics** contains recorder paths, PIDs, ports and recent capture
   diagnostics.

## Pausing and resuming

- **Pause Recording** safely stops capture persistence while network forwarding and the game
  connection continue. The backend flushes pending data, writes an explicit `recorder_paused`
  marker into the capture, and the status becomes **Paused** with a warning that gameplay during
  the pause may not be available later. The game is not disconnected.
- **Resume Recording** writes an explicit `recorder_resumed` marker in the same session and
  continues capturing without overwriting earlier data. Chronological ordering is preserved and
  the gap between the two markers is explicit.
- Pause markers require the recorder backend built from this branch (`TINSLEY_RECORDER_CONTROL`
  support). Without a control file the backend runs normally; with it, `PAUSE`/`RUN` suspend and
  resume capture persistence only.
- If the game reconnects or restarts, recording continues in the same session and a new
  connection/capture file is recorded; the state shows **Reconnecting** until traffic returns.

## Stopping and finalizing

1. Click **Stop Recording**. If a game client is connected, a confirmation warns that stopping
   closes the recorder's local gate and may disconnect the game.
2. The recorder process is stopped first, pending data is flushed, new raw capture and logs are
   copied into the session folder, the optional decoder runs, the README and SHA-256 manifest
   are written, and metadata is finalized atomically.
3. The summary appears with session id, duration, active duration, event counts, completeness,
   pause markers, client/server versions, manifest entries and folder path. It distinguishes file
   finalization from actual capture:
   - `finalization_status` (`finalized`, `interrupted`, `failed`): session files and manifest state.
   - `capture_status` (`verified`, `partial`, `empty`, `not_started`): whether real gameplay traffic
     was captured.
   - `gameplay_captured`, `recorder_started`, `preflight_passed`, `recorder_ready_verified` and
     `game_connection_established`: independent readiness stages.
   - `diagnosis`: actionable explanation for empty, partial or interrupted sessions.
   A clean stop with zero events and zero bytes is finalized as `no_gameplay_captured` with the
   status text **No gameplay captured** and a warning, never as a successful gameplay recording.
   A session that captured only one direction is `partial_capture`. Logs, README and manifest are
   still written for empty sessions so they remain useful for diagnostics. The summary offers
   open-folder and `.zip` export actions under `recordings/exports/`; packaging never modifies or
   deletes the original session.
4. Closing the application while recording asks to stop and finalize first. If the application
   or computer crashes, the next launch recovers unfinished sessions from `recordings/`, stops
   owned orphaned backend processes, copies available logs, marks the session **interrupted**, and
   writes its manifest without deleting partial data.

## Locating recordings

Default root: `recordings/` under the repository (ignored by Git).

```
recordings/
  official/
    <session-id>/            e.g. 20261225-104500-official
      session.json           metadata, counts, environment, versions, status
      README.txt             human-readable session summary
      MANIFEST.sha256        SHA-256 of every file in the session
      session-events.log     lifecycle, connection and pause timeline
      client/                the client log and related client log files when configured
      server/                recorder.log, server_ps.log, mitm-*.log and related raw logs
      decoded/               optional decoder.log and *.timeline.* when decoding succeeds
      control.txt            last recorder control value (RUN/PAUSE)
  private/
    <session-id>/            same structure, strictly separate from official evidence
  exports/
    <session-id>.zip         explicit packaged copy; originals stay in the session folder
```

Session ids are timestamp plus environment with collision suffixes; existing sessions are never
overwritten. `session.json` records environment, start/end times, duration, active duration,
incoming/outgoing counts, connection boundaries, pause markers, capture files, capture
completeness, interruption reason, client version, server commit, ports and application version.
The raw `mitm-*.log` files keep the existing JSON-lines format used by `analyze_capture.py` and
the other capture analysis tools; `decoded/` holds the same decoder timelines when decoding
succeeds. Failed or timed-out decoding preserves the raw capture and logs `decoded/decoder.log`.
**Session History** lists sessions with size, counts and status; it can open a folder, view
metadata, copy the path, and package a session. Nothing is deleted automatically and no upload
or telemetry exists.

## Live activity log

- Timestamp, severity tag (`INFO`, `OK`, `WARN`, `ERR`, `IN`, `OUT`, `SYS`), direction where
  applicable, and message with distinct colours.
- Automatic scrolling can be disabled with **Auto-scroll**.
- Severity filter and optional search cover only the displayed log.
- **Copy Selected** copies the current selection; **Clear Display** clears only the visible log.
  Neither touches recording files or underlying data.
- The displayed log is bounded (5000 entries / 300 KB); older displayed lines are dropped while
  the raw capture remains complete within the backend's capabilities.
- Raw protocol bytes are not shown in the normal log; use the session files for analysis.

## Privacy and security

- The application does not upload recordings, contain telemetry, or require an AI service/API
  key. Everything stays local under the configured recordings root.
- Normal UI text and `session-events.log` contain metadata and decoded event summaries, not
  passwords, authentication tokens or session secrets. Raw captures and copied client logs are
  authorized gameplay evidence and may contain account/game identifiers; protect the
  `recordings/` folder and never commit it (`recordings/` is ignored by Git).
- Existing tester accounts, checkpoints, private-server state and previous archives are not
  modified. Private-mode preflight stops only processes whose executable is this repository's
  `tinsley-server.exe`; unknown port owners produce an error instead of being killed. Test and
  recovery tooling never deletes earlier recordings.

## Common errors and recovery

- **Preflight failed / Low disk space**: free space or change the recordings root in Settings.
- **Port already used by another process**: close that program or change ports in Settings; the
  application refuses to kill unknown processes.
- **Replace existing backend?**: an older Tinsley recorder/server from this repository holds the
  ports. Confirm to stop and replace it; a connected game may need to reconnect.
- **Recorder ready but no traffic**: the state stays **Waiting for game connection** and never
  reports **Capture healthy** until bidirectional application events are verified. After the
  configured connection-wait threshold (default 60 seconds) a startup warning explains that no game
  traffic has arrived. Restart the game after starting the recording so it uses the recorder. If
  you stop with no traffic the session is finalized as **No gameplay captured** with logs kept.
- **Official client packages do not match the manifest**: preflight refuses to start and lists the
  missing/extra/size-mismatch count. Repair or update the official client with the normal official
  launcher while the recording patch is moved out of its `Content/Paks` folder, then restore the
  keep-auth recording patch and record again. The recorder never fabricates patch-download
  responses or suppresses a legitimate update requirement; unknown HTTP paths now return a real 404.
- **Official profile is using the private client Saved folder / private manifest / private patch
  (IsAuth=False) / stale gate target**: preflight rejects the stale combination with a specific
  message. Correct the profile in **Settings** or let the legacy migration split the old single
  Saved folder into separate official and private folders.
- **Private profile shares the Official Saved folder**: use two separate client folders.
- **Preflight checks HTTP after starting the recorder**: official mode waits until `/server_info`
  matches the captured snapshot, `/1.0/Release/queryversionres` serves the exact configured official
  manifest with its expected version and file count, the recorder log confirms the served manifest,
  and an unsupported patch-download path returns 404. A failure still finalizes a diagnostic
  `error` session with its logs.
- **Capture stalled**: the client connection exists but capture files stopped growing for the
  configured threshold. Check **Advanced diagnostics**, the session's `server/recorder.log`, and
  whether client logs show a connection drop. Existing data is preserved.
- **Reconnecting**: the client disconnected; reconnect or restart the game, or stop to finalize.
- **Interrupted**: either the recorder/private server process exited unexpectedly or the app
  closed before finalization. The session is finalized as `interrupted` with available files and
  a manifest; inspect `session-events.log` and `server/recorder.log`. If the backend process
  cannot write, the raw capture already flushed up to the failure remains.
- **Do not start multiple application instances**: a single-instance mutex prevents a second
  recorder from fighting over the same session/control file.

## Framework and packaging

- C# WinForms targeting .NET Framework 4.x, compiled with the built-in Windows `csc.exe`. No
  NuGet packages, Python packages, Electron, browser runtime or installer are required. Startup
  is fast and idle resource use is low.
- Rebuild: `tools\recorder-gui\build.cmd` produces `TinsleyGameplayRecorder.exe` in the root.
- The backend binary is `target/release/tinsley-server.exe` (built from this branch so pause
  markers work); `tinsley-tools.exe` is used only by self-tests/replay fixtures. The app locates
  both from the repository root; Settings can point to another repository root.
- Pause control uses a per-session `control.txt` passed through `TINSLEY_RECORDER_CONTROL`; the
  backend polls it every 150 ms. Without that variable the backend ignores pause controls.

## Verification status

Automated self-test command:

```
TinsleyGameplayRecorder.exe --selftest
```

It uses isolated test ports (431xx/432xx), temporary recording roots, synthetic `recselftest*`
accounts and fake private/official client Saved fixtures; it never touches tester progression or the
public recorder ports (40000/41000/18080). Synthetic fixtures verify preflight, waiting, live
bidirectional capture through the real private server and recorder, counters, pause/resume
markers and forwarding, finalization, manifest integrity, multiple consecutive sessions,
connection loss/reconnect, official-mode profile start without contacting the official gate,
official/private profile isolation, stale single-folder migration, explicit stale cross-profile
detection, official manifest/HTTP readiness and 404 for unknown patch paths, official/private
patch and Saved-folder rejection, process ownership (official mode starts no private server),
failed gameplay connection diagnosis, empty-session finalization as **No gameplay captured** with
valid manifest and preserved logs, accurate capture-health reporting, environment switching
persistence, recorder process failure, unfinished-session recovery, a real crashed child process
recovery, session packaging, history, UI startup/controls/log filter/search/clear, settings/history
windows, and graceful shutdown during recording. The self-test passed 108/108 checks on
2026-12-25 against the branch backend.

Real official gameplay recording with an actual game client/account is **not yet verified**;
that requires the user's participation through the official launcher. Do not describe official
real-client capture as verified until the checklist below is completed. In particular, preflight
requires the official client's installed package set to match the official recording manifest
before a session can start, so a client that still offers update downloads is repaired with the
normal launcher first instead of being fed fabricated patch responses.

## Minimal real-client verification checklist

1. Confirm `data/server_info_official.json` exists and Settings shows the correct official gate
   target and client Saved folder.
2. Launch `TinsleyGameplayRecorder.exe`, keep **Official Server** selected, click **Record**, and
   confirm it reaches **Waiting for game connection** with no preflight errors.
3. Start the game through the official launcher and log in with the recording account.
   Confirm the app switches to **Recording**, shows **Capture healthy**, and both event counters
   and file size increase.
4. Play for a couple of minutes including a map transition and one recognizable gameplay action;
   confirm the live log shows connection/state events and observed event summaries.
5. Click **Pause Recording**, confirm the Paused warning and marker; keep playing briefly to
   confirm the game stays connected and playable; click **Resume Recording** and confirm the
   resume marker and counters increasing again.
6. Click **Stop Recording**, accept the disconnect warning, confirm the summary, open the session
   folder, and verify `session.json`, `MANIFEST.sha256`, `server/mitm-*.log`, `client/` logs and
   `decoded/` output. Send that session for analysis.
7. Optional private check: select **Tinsley Private Server**, click Record, connect the launcher's
   private profile, confirm a separate session under `recordings/private/`, then stop.

## Known limitations

- Real-client official capture has not been exercised end to end from this machine; see the
  checklist above. Official mode assumes the existing official directory snapshot and captured
  gate target remain current for this build.
- Official mode cannot repair or bypass client patches. If the official install is missing packages
  or is behind the captured manifest, preflight stops and asks for a normal launcher repair; the
  recorder will not serve update archives or fake patch responses. The recording patch also redirects
  the client's update requests to the local recorder, so any required update must be completed while
  that patch is removed, then the keep-auth recording patch restored for recording.
- The first recording requires the game to connect through the recorder's local gate; a game
  already connected before Record is pressed must be restarted/reconnected once.
- Pausing stops persistence, not forwarding. Gameplay during a pause is intentionally absent
  from the capture and only marked by explicit pause/resume markers; paused traffic still flows
  to the server.
- Stopping the recorder closes the local gate and disconnects an active game client; the UI
  warns before doing so. The application cannot stop recording "independently" of the client
  connection because the backend uses that gate for capture.
- Decoding at finalization is optional and bounded to 60 seconds; if Python, schemas, or the
  decoder fail/timeout, raw capture and `decoder.log` are preserved without decoded timelines.
- The live log display is sampled/bounded for UI performance; complete data lives in the
  session files. Log scrollbars use the system theme rather than a custom dark scrollbar.
- One application instance per desktop session; concurrent recording sessions in the same
  instance are intentionally not supported (use consecutive sessions).
- Private mode reuses an already-running local private server when present and leaves it
  running at stop; only a private server started by the app is stopped on finalize.

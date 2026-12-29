# Pre-Blueprint QA — tested environment and artifact provenance

Captured 2026-12-27 ~12:57–13:05 +08, immediately after the real-client session.
Status: provenance record; no gameplay changes made during capture.

## Running environment (at capture time)

| Item | Value |
|---|---|
| Private gate (client-facing) | `127.0.0.1:41000`, HTTP `127.0.0.1:8080` — PID 50992, started 01:44:49 |
| Local playback server | `127.0.0.1:40000`, HTTP `127.0.0.1:18080` — PID 40456, started 01:44:50 |
| Other server process | ports `8523` / `41523` — PID 51508, started 03:17:41 (untouched; not used for the session analysis) |
| Server executable | `$HOME\silver-palace-ps\target\release\tinsley-server.exe`, size 6,963,200 bytes, mtime Dec 27 01:44; SHA-256 `704b7c6eeeba52fa651bdaab212ea928e192be6e922cb9de91069fe655104345` |
| Tools executable | `target\release\tinsley-tools.exe`, SHA-256 `896438289ca8f20a31a7acbd6eae0f427b5bcb1e6481bb9bedc6e2bb66011e80` |
| Recorder layout | `data/recorder_gui/config.json`: `ps_gate_port=41000`, `ps_http_port=8080`, `recorder_port=40000`, `recorder_http_port=18080`, private Saved at `<patched-client-saved-dir>` |
| Server build provenance | `target/release` mtime 01:44, last commit before the 01:44:50 server start is `a6efc94` (2026-12-27 01:44:13 +08, "resources: evidence-backed stamina config/regen/display and durable commit ordering; wire daily subtype22"); this matches the documented deployed overnight build. Repository HEAD at capture was `0fd4d7f` (code `d5a21ea`) — **the running server was not HEAD**. |
| Client content version | `1.0.1.16` (server startup log: "client content generation 1.0.1.16, derived tables match"; client `10001` login includes version 1.0.1.16) |
| Account | tester5, role/UID `<tester5-role-id>` (capture `role login` / `SC_RES_ENTER_MAP`; role_name hex decodes to `Tester5`) |
| Server log | `data/recorder.log` (startup 2026-12-26T17:44:50Z = 01:44:50 +08; 4,837 `[rec]` lines from 2026-12-27T04:00:16Z to 04:55:07Z) |

## Session recordings (preserved, not modified)

Decoded by `tools/capture/analyze_capture.py` with local proto/msgid tables into
`captures/<session>.timeline.json` and `.timeline.txt`:

| MITM log | Wall window (+08) | Events | Notes |
|---|---|---|---|
| `data/logs/mitm-1798344016-1.log` | 12:00:16.603 – 12:01:06 | 222 | brief pre-session login; 2 task action updates; ends mid-battle |
| `data/logs/mitm-1798344133-2.log` | 12:02:13.114 – 12:50:13.873 | 12,027 | main gameplay session (tasks 11004→11008, 4 battles, 6 map enters, tracking and black screen) |
| `data/logs/mitm-1798347086-3.log` | 12:51:26.995 – 12:55:07 | 919 | post-restart reconnect; state intact |

Raw logs remain in `data/logs/` (gitignored, includes login material; do not copy
into the repo). Other diagnostic files in `data/logs/`: `app.log`, `data.log`,
`udp-1798307089.log`, `gate-*.bin`, `hs-*.txt` (handshake metadata; secret key material
is omitted since the Phase III G1 redaction fix; historical pre-G1 files are not to be
quoted in reports).

## Protected checkpoint (created before any fix)

`data/checkpoints/tester5_pre_blueprint_qa_20261227/` — 18 files, kind
`natural_progression`, task 41012 step 6 (`41012006`), created by
`tools/capture/checkpoint_manager.py create --account tester5 --name
tester5_pre_blueprint_qa_20261227`. `checkpoint_manager.py validate
tester5_pre_blueprint_qa_20261227` returned `OK`. No restore/reset performed;
tester5 saves remain untouched.

## Dataset hashes at capture (data/*.json, SHA-256)

| File | SHA-256 |
|---|---|
| tasks.json | `2f6b654f415d92c2a39249be8bfd6b0be1c79f7ee0f5416524ecd60696552203` |
| gameplay.json | `f6e86ae8cfc0d19a1f8b84d18d4bd4b5f7052cad3eebfcc159419542d5c86797` |
| progression.json | `06928254fcdf8f0fea4ebbb578d7590e5e279341d5380cb5eb4343c109c52d5e` |
| npcs.json | `dd038f7b7e69df01e85f75d5a9541dfa7087dcb8ecdc47064d2705a904378b31` |
| case_catalog.json | `82ca09515eb4314469d7e7fe6f45297e009ee6e90e1ef301c1e0011dd60e644d` |
| collection.json | `82ab893f0b639a46e99068183aed4067d5704e4d4bd17e3f9d439a37d494d718` |
| drops.json | `5135c3cd54570255…` (full map in `scratch/qa_env_provenance.json`) |
| items.json | `bb2275002ef5f924…` |
| achievements.json | `401c429b4a6edeab…` |
| newbie.json | `ad6aae7c7f389c93…` |
| map_teams.json | `6f8b05f501966d05…` |
| tmp_teams.json | `2515adf0a760449b…` |
| temporary_characters.json | `c1bab7710ff983fa…` |
| battle_attributes.json | `21de4c5a54424287…` |
| unlock.json | `d421787a489e40ae…` |
| expose.json | `9321a9a6be21d91a…` |
| gacha_rules.json | `6c0c15097ee12179…` |

## Previously running verification job (preserved)

`proc_08ad78722010` on clean pin `ec6a286904a78331906a73bfb1574abcd7e27bbe`
(code HEAD `d5a21ea`) was still running at capture time: release Rust tests passed
(216), focused 13-task smoke passed 13/13 at 350 ms replay wait, full sweep was
in its isolated retry round (retry wait 700 ms). Its work directory is
`alpha-ec6a286904a78331906a73bfb1574abcd7e27bbe-run` under Hermes scratch. No
restart or modification of that job; results remain valid for that pin only.

## Non-claims

The tested server binary is identified by path, hash, start time and the
documented deployment history; a cryptographic commit stamp inside the binary was
not available. No credentials or login tokens are recorded in this note.

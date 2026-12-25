# Recorder soak verification — 2026-12-26

## Deployment path restored

The gameplay branch was merged with `feature/gameplay-recorder-gui` in a controlled merge commit so the recording profile, official HTTP snapshot guards, pause controls and recorder GUI files exist on the gameplay branch. The verified two-process deployment is:
- PS internal gate: `127.0.0.1:41000`, public advertised gate `40000`, HTTP `8080`, real data directory.
- Recorder MITM: `127.0.0.1:40000` forwarding to `127.0.0.1:41000`, local HTTP `18080`.
- Logs: `recon/server_ps.log` and `data/recorder.log`.

`recording_preflight.py --mode prestart` passed: PS PID on 41000, recorder PID on 40000, both advertised gate endpoints 40000, no direct client bypass. Synthetic replay login through public port 40000 produced a valid capture file under `data/logs/mitm-*.log` and PS responses, confirming the recorder traffic path.

## Initial 10-minute soak (before leak fix)

- Actual duration: 601.4 s; 298 cycles; 0 replay failures.
- 298 capture files, 3,278 app events, 0 malformed JSON lines after treating the human `mitm #` header as metadata (the first scanner run misclassified headers; rescanned result is in `docs/recorder-soak-results.json`).
- Recorder log error/warn lines: 0.
- Working set: ~34.8 MB -> 37.9 MB. PS working set ~35.3 MB -> 38.2 MB; PS handles 123 -> 126.
- **Defect found:** recorder handles grew 122 -> 1,028 over 298 connections. The capture watcher was aborted, but UDP tunnel/reader tasks were detached; each connection left handle-holding tasks alive.

## Leak fix and 3-minute verification soak

Fix: in `crates/tinsley-server/src/mitm.rs`, move the pause/resume watcher spawn after successful handshakes (so early-return handshake failures cannot leak it) and keep handles for all four UDP tasks so they are aborted when the connection closes.

Second soak (isolated scratch data, ports 41100/40100):
- Actual duration: 180.9 s; 90 cycles; 0 failures.
- 90 captures, 990 app events, 0 bad JSON, 0 recorder log error/warn lines.
- Recorder handles: 119 -> 121 (max 121), working set 37,793,792 -> 37,806,080 bytes (max 37,855,232).
- PS handles: 124 -> 126 (max 128), working set 39,714,816 -> 40,579,072 bytes.
- CPU: recorder 0.125 s -> 0.516 s, PS 0.906 s -> 4.984 s over 181 s; no monotonic runaway handles observed.

The first soak result is preserved in `docs/recorder-soak-results.json`; the leak-fix result is in `docs/recorder-soak-leakfix-results.json`. This is a 10-minute initial soak plus a 3-minute fix verification, not a claim of indefinite stability. Recovery behavior was not crash-killed in these runs; recorder GUI selftest/recovery tests remain the mechanism for interrupted-session recovery verification.

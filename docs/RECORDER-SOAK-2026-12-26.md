# Recorder extended soak — 2026-12-26

**Scope:** backend-only synthetic traffic soak. Isolated scratch data directory, PS internal gate 41100, recorder public gate 40100, local recorder HTTP 18180, HTTP 9010/proxy path. This exercises the recorder backend/proxy/capture path and server forwarding; it does **not** include the WinForms GUI live-log rendering path and is not a verification of the GUI RichEdit crash fix.

**Actual duration:** 3,602.1 seconds (60 minutes 2.1 seconds), completed normally (exit 0).
**Pressure:** 1,795 synthetic cycles, 1,795 captures touched, 19,745 application events, 350 resource samples.
**Failures:** 0 cycles failed; 0 captures with malformed JSON; 0 recorder log error/warn lines.

## Resource measurements

| Metric | Start (t=0.6s) | End (t=3594.4s) | Trend |
|---|---|---|---|
| Recorder handles | 121 | 123 | flat (+2; prior leak was 122 -> 1028 over 601s) |
| Server handles | 124 | 124 | flat |
| Recorder working set | 38,076,416 B | 38,227,968 B | ~+148 KB |
| Recorder private memory | 31,256,576 B | 31,256,576 B | flat |
| Server working set | 38,432,768 B | 39,714,816 B | +1.28 MB |
| Server private memory | 31,739,904 B | 33,386,496 B | +1.65 MB |
| Recorder CPU counter | 0.140625 s | 4.984375 s | +4.84 s over 60 min (~0.13% of one core) |
| Server CPU counter | 1.203125 s | 15.875 s | +14.67 s over 60 min (~0.41% of one core) |

Recorder PID stable at 35508; isolated scratch server PID stable at 29248/whichever test PS sample (`final_ps_pid` in JSON). Capture integrity: 1,795/1,795 captures valid, 19,745 app events, zero malformed records.

Raw results: `docs/recorder-soak-60min-results.json`. This is one 60-minute backend soak; it does not claim six-hour stability and does not cover sustained GUI operation.

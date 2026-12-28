# G4 Session Recording and Reconstruction

Detailed reference for the automated real-client recording tooling in
`tools/realclient/`. Owner quick-start instructions are in
`docs/operations/G4-REAL-CLIENT-TESTING.md`.

## 1. What a recorded session collects

`python tools/realclient/g4_realclient.py record start --saved-dir ...` does:

1. Reads the prepared runtime (`$HOME/tinsley-dev/g4-realclient/runtime.json`),
   restricted disposable credentials and local secrets at call time.
2. Writes a **baseline read-only DB snapshot** (`00-before-<session>`).
3. Starts the staged DB-mode PS + MITM recorder (`PRESTART PASS` preflight),
   recording PIDs in `run/current.json` and logs in `logs/run-<run_id>/`.
4. Writes a **post-start DB snapshot** (`01-started-<session>`).
5. Writes `run/session.json` and starts a detached local collector
   (`g4_realclient.py record _watch --session <session>`).

While the owner plays, the collector ticks every `--heartbeat-seconds`
(default 2 s) and updates `run/collector.json`:

- **MITM plaintext captures** in `stage/data/logs/mitm-*.log`: size, mtime,
  event/app-event counts, connection header (monitored, not modified).
- **Server/DB-mode logs**: `ps.log`/`recorder.log` size, line count and the
  `G2 database account mode active` marker; Blueprint log files remain under
  `logs/blueprint/`.
- **Blueprint audit/admin state**: DB `admin.audit_log` (totals + recent
  entries) and admin state are included in every snapshot via
  `snapshot_blueprint_audit()`; the collector also records Blueprint local
  `audit.jsonl` presence/line count.
- **Periodic DB checkpoints** every `--snapshot-interval-seconds` (default
  60 s): full read-only snapshots labelled `chk-<session>-NN`, with per-account
  `state_rev`, capture count, admin audit max id/rows and local audit lines
  recorded in `collector.json`.

`record stop --bundle <name>`:

1. Signals the collector to stop (verified Python image before any forced
   termination), writes the **final DB snapshot** (`99-after-<session>`), and
   stops only the recorded PS/recorder PIDs via `cmd_stop`.
2. Records `active=false`, `stopped_utc`, snapshot labels, bundle path and the
   collector checkpoint summary in `run/session.json`.
3. Calls `analyze` with the before/after labels and the session run id,
   producing a concise, scrubbed bundle in
   `$HOME/tinsley-dev/g4-evidence/realclient/sessions/<bundle>/`.

`record status` shows the session, run id, collector liveness/heartbeat,
captures seen, checkpoint count/latest `state_rev`, snapshot labels and
previous bundle/analyze result. It never prints secrets.

## 2. DB snapshots and committed-state diffs

`snapshot --label <label>` / `record` call `build_snapshot_doc()` and write via
`write_snapshot_doc()`, which JSON-encodes then redacts raw/URL-quoted/hex/
base64 forms of every DB role password, service token and account password.

Per account the snapshot contains:

- `account` (`state_rev`, status, role id, ids, updated_at) and `session`
  (`ops.account_sessions` state, revision_seen, lease timestamps).
- `documents` (`game.account_documents`): domain, `doc_rev`, byte size, md5
  **and** the document JSON content.
- `operations` (`game.account_operations`, up to 1000 most recent rows):
  operation_id, session_id, operation_kind/key, request_hash,
  result_revision, details, created_at.
- `quests`: all rows from `game.quest_states`, `game.quest_accepted`,
  `game.quest_completions`.
- `achievements`: all `game.achievement_state` rows.
- `bag_items` (`item_id`, `count`), `wallets` (`money_type`, `amount`),
  `wallet_legacy` (`amount`).
- `mail`: `game.account_mail` read/claimed/deleted flags;
  `welcome_deliveries`; `admin_mail` (Sparrow Post recipients/messages).
- `revisions`: `state_rev`, per-domain `document_revs`, and
  `account_revisions_table` (`to_regclass('game.account_revisions')`). Schema
  v5 has **no** such table; its `present=false` flag and note are recorded
  instead of inventing a ledger.
- `table_counts` for all captured tables.

Top level `blueprint_audit` (one per snapshot):

- `admin_audit_log`: `total_rows`, `max_id`, up to 1000 recent entries (id,
  UTC timestamp, actor/actor_kind/role, action, target, result, detail,
  correlation_id, prev_hash, row_hash).
- `admin_state`: `admin.welcome_active`, template/reward/economy revision
  counts, admin mail message/recipient counts.
- `local_audit`: Blueprint `stage/data/blueprint/audit.jsonl` (or `audit.log`)
  if present: line count and up to the last 500 entries.
- `digest`: sha256 over admin entries + local audit entries.

`diff --before A --after B` / `analyze` compute committed-state deltas:
`state_rev` delta, document rev/md5/content change records, new/changed
`account_operations`, quest state/accepted/completion added/removed/changed,
achievement added/removed/changed, bag item count deltas, wallet/wallet_legacy
deltas, `account_mail` added/changed, welcome/admin mail before/after, revision
changes, and a Blueprint audit diff (`admin_audit_new` entries with
`id > before.max_id`, `local_audit_new` tail lines, admin state changed).
Snapshots are read-only multi-query reads (no serializable transaction across
tables); the diff is between snapshot times, narrowed by periodic checkpoints.

## 3. Capture analysis and reconstruction

`analyze --bundle <name>` copies captures (scrubbed) and per-run/Blueprint logs
(scrubbed), runs the existing `tools/capture` analyzers
(`analyze_capture.py`, `session_report.py`, `gameplay_report.py`), extracts
Blueprint audit snapshots and DB diff, then builds:

- `reconstruction-summary.json` (`kind: g4-realclient-reconstruction-summary`)
  - `totals`: segment/run counts, phases, events, requests/matched, state
    transitions, quest/reward/item/money events, anomalies.
  - `segments[]`: `segment_id` (`seg-001`...), `phase`, `run_id`, `capture`,
    window/duration, `counts`, `requests` (paired request/response bodies,
    result, matched flag), `state_transitions`, `quest_progression`,
    `rewards` (`events`, `items`, `items_granted`, `items_consumed`,
    `money_changes`, `net_item_delta`), `anomalies`, truncation counts.
- `reconstruction-report.md`: concise human-readable report with segments,
  requests/responses, state transitions, quest progression, rewards/resource
  consumption, anomalies, DB transitions, Blueprint admin audit diff,
  server/DB-mode log summary, collector checkpoints, reconstruction notes.
- `snapshot-diff.json`, `blueprint-audit-{before,after,diff}.json` (when
  snapshots are provided), `context/runtime.json`, `context/run-state.json`,
  `context/collector.json`, `context/record-session.json` (when present),
  `captures/`, `logs/`, and `bundle.json` (sha256 manifest, host context,
  counts, redaction stats, `secrets_remaining_in_bundle`, server logs,
  collection checkpoints, segment summary).
- Every JSON/MD/TXT/log file in the bundle is scrubbed for raw/URL/hex/base64
  secret encodings; exit code is non-zero if any encoding remains or
  `analyze_capture.py` fails. `--allow-no-captures` still builds the bundle
  with logs/diff/report (used by `record stop` if no client connected).

Extraction rules (`g4_session.py`):

- Bodies are decoded when a matching `captures/<stem>.timeline.json` exists
  (written by `analyze_capture.py` using local proto/msgid extraction);
  otherwise raw hex/numeric bodies are kept. A timeline whose app-event count
  differs from the capture is ignored (raw fallback).
- Request/response pairs: known map (login 10001→10002, task accept
  10311→10312, item use 10213→10214, shop, equipment, motive, dungeon,
  attributes, GM, etc.) plus a FIFO `cmd+1` fallback; result codes are taken
  from fields `result/ret/code/err/error/result_code`; rejections and
  recognized requests without a response become anomalies.
- State transitions: recognized notification/state command ids (`10008`,
  `10014`, `10016`, `10017`, `10104`, `10117`, `10211`, `10212`, `10217`,
  `10302`, `10304`, `10315`, `10317`, `10319`, `20453`, `20454`, `20601`,
  `20603`, `20611`, `20612`, `21150`, etc.).
- Quest progression: commands `10302/10304/10311-10317/10319/20453/20454`
  with selected fields (`task_id`, `task_key`, `step_idx`, `progress`,
  `finished`, `state`, `status`, `op`, `task_type`, `result`, ...) and
  compact body fallback.
- Rewards/resources: item id/count records from `10212` (signed: negative =
  consume, positive = grant), grants from `10206/10217/20205/22008/20166`,
  consumption from `10214/22009/20167`; money records
  (`money_type`/`value`) from `10404/21150` etc. reported as observed values
  with `consume` when negative. Net item delta is summed per item id.
- Anomalies: request rejections (`result` not 0/None), expected responses
  missing (login 10001 excepted), plus tool/parse warnings in `bundle.json`.

## 4. Segmentation (restart / reconnect / relogin)

`build_reconstruction()` orders captures by selected run order, then capture
mtime:

- A capture file is one recorder connection. Its first segment is `initial`
  in the first capture of the first run, `reconnect` for later capture files
  in the same run, and `restart` for the first capture of a later run.
- Multiple client login requests (`c2s` cmd `10001`) inside one capture split
  it into `relogin` segments at each subsequent login (pre-login events stay
  with the first login).
- Without login markers, an idle gap ≥ `--segment-gap-seconds` (default 300)
  splits into `idle_gap` segments.

Run selection for `analyze`:

- Default: the recorded/latest run (state `run_id` or newest run dir).
- `--run <id>`: one run; `--runs id1,id2`: explicit chronological list;
  `--all-runs`: every `logs/run-*` directory sorted by run id.
- Multi-run bundles copy logs to `logs/run-<id>/ps.log|recorder.log`; captures
  keep original names (a run id suffix is added only on collision). Captures
  are assigned to run windows using `ps.log` mtime (or state `started_epoch`
  for the recorded run), so a restart's capture starts a `restart` segment.
- For restart persistence: run a second `record start`/`stop` session after the
  first, then `analyze --bundle <combined> --runs <run1>,<run2> --before <l1>
  --after <l2>` (or `--all-runs`). Snapshots are explicit labels from the
  runtime snapshot directory.

## 5. Tests and safe verification

- `python tools/realclient/test_g4_realclient.py` — 52 tests, synthetic
  fixtures only (no DB/network/game client/real secrets):
  existing redaction/path/port/runtime/prepare tests plus reconstruction
  request/quest/reward extraction, timeline fallback, report sections,
  snapshot account fields, Blueprint audit read/failure, snapshot redaction,
  extended diffs, Blueprint audit diff, collector tick/checkpoint, record
  status/start refusal/stop finalize, credential clipboard non-disclosure,
  end-to-end `analyze` with two captures (initial+reconnect), multi-run
  restart segmentation, and `--allow-no-captures`.
- Safe non-launch commands exercised against the prepared runtime:
  `status`, `record status`, `blueprint status`, `credentials` (username only),
  `snapshot`, `diff`, `analyze` with existing capture, `preflight --mode
  prestart` (fails cleanly when the stack is down), and a real
  `record start` → `record status` → `record stop` smoke (collector checkpoint,
  before/start/final snapshots, server logs, DB diff, analyzer bundle with
  `--allow-no-captures`, recorded PS/recorder stopped again). No game client
  launched, no protected Saved writes.
- Evidence samples written outside the repo:
  `$HOME/tinsley-dev/g4-evidence/realclient/sessions/sample-recording-tools/`
  (structure/report/DB diff/Blueprint audit/logs; independent secret scan
  clean) and `.../sessions/sample-record-start-stop/` (live `record`
  smoke bundle with collector checkpoint), plus snapshots
  `02-session-tools-sample`, `03-session-tools-sample-after`,
  `00-before-20261228T155138Z`, `01-started-20261228T155138Z`,
  `99-after-20261228T155138Z`, `chk-20261228T155138Z-01` (current stack/DB,
  read-only).

## 6. Limitations

- No game client was launched by this work; real gameplay evidence depends on
  the owner checklist. The sample bundle capture is a 2-line handshake-failure
  log from preparation, so its reconstruction has no app requests.
- `game.account_revisions` is not present in schema v5; see §2.
- Snapshot diffs are between snapshot times, not a per-SQL transaction/WAL
  log; periodic checkpoints default every 60 s may miss ordering within an
  interval. The collector runs only while `record` session is active.
- Entry caps: `account_operations` 1000 rows/account, `admin.audit_log` 1000
  rows, Blueprint local audit 500 lines; reconstruction lists cap at 200
  events/segment with a `truncated` count and report tables cap 30–60 rows.
- Capture decoding is only as good as local proto/msgid extraction; reward/
  money extraction is heuristic (observed values vs deltas; signed 10212 bag
  changes are the authoritative signed item deltas).
- Blueprint local `audit.jsonl` is absent in the current runtime; only
  durable `admin.audit_log` is captured unless Blueprint creates local audit.
- `credentials --copy-password` uses the OS clipboard (`clip.exe` on Windows);
  it prints no secret, but clear the clipboard after pasting. If clipboard
  access fails, open the restricted file privately.
- `record stop` copies `run/session.json` into the bundle before updating
  `analyze_rc`/`bundle_path`; those two final fields live in the runtime
  `run/session.json`, not the bundle copy.

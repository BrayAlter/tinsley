# G4 Real-Client Testing (Isolated Database-Mode Acceptance)

Status: **READY for owner manual gameplay testing.** Release candidate
binaries built from committed source `97cc8f4fdd4d06ed321019d9489aab59ca4225c3`
(`feature/phase-iii-persistence`), schema version 7, stage prepared with
`target/release` binaries and `prepare_g4_realclient.py --prepare` reporting
`READINESS: READY (environment prepared)`, `ready_for_client_launch=true`
(30/30 checks PASS, probe PASS). Owner real-client session NOT YET RUN (no
gameplay evidence yet).

Related: `docs/operations/G4-SESSION-RECORDING.md` (artifact/reconstruction
details), `docs/operations/BLUEPRINT-DATABASE-MODE.md`,
`docs/operations/SERVER-DATABASE-AUTH-MODE.md`,
`docs/operations/SERVER-G3-DATABASE-MODE.md`,
`docs/architecture/PHASE-III-G4-ENGINEERING-REPORT.md`.

Tooling lives in `tools/realclient/`:

| File | Purpose |
|---|---|
| `g4_common.py` | Shared safety/secrets/port/binary/runtime helpers |
| `prepare_g4_realclient.py` | Dry-run or one-time prepare of stage/DB/accounts + DB-mode gate probe |
| `g4_realclient.py` | `record`, `start`, `stop`, `status`, `snapshot`, `diff`, `preflight`, `blueprint`, `analyze`, `credentials` |
| `g4_session.py` | Restart/reconnect segmentation, request/response, state/quest/reward extraction, reconstruction report |
| `test_g4_realclient.py` | Unit tests (52 tests, synthetic fixtures only) |

## 1. Safety boundary (short)

- Runtime root: `$HOME\tinsley-dev\g4-realclient` (outside repo).
  - `stage/bin` (staged binaries), `stage/data` (isolated read-only copy +
    Blueprint shared dir), `logs/run-<id>/ps.log|recorder.log|collector.log`,
    `logs/blueprint/*.log`, `snapshots/*.json`, `run/current.json`,
    `run/session.json`, `run/collector.json`, `secrets/g4-accounts.json`
    (**restricted disposable credentials**, owner-only ACL, never commit/share).
- Dedicated disposable DB: `tinsley_g4_client` (never `tinsley_dev`; never
  dropped by prepare). Schema v7 on loopback `127.0.0.1:55432`, migration
  0006 Blueprint read views and 0007 mail delivery grant applied.
- Evidence dir: `$HOME\tinsley-dev\g4-evidence\realclient` (`readiness-latest.json`,
  `sessions/<bundle>/`, sample at `sessions/sample-recording-tools/`).
- Never launch the official launcher and never use the official Saved dir
  (`<official-client-saved-dir>`).
  Only the patched private client tree is used:
  `<patched-client-project-dir>/...`.
- Secrets are read at call time; values are never printed/logged/committed.
  Never `cat`/paste `secrets/g4-accounts.json`, `dev-secrets.json`, database
  URLs, or `stage/data/blueprint/bootstrap-owner-password.txt` into chat,
  docs, commits or evidence.
- `prepare_g4_realclient.py` never launches the game. `record start` / `start`
  only launch the staged `tinsley-server.exe` twice (DB-mode PS + MITM
  recorder). The owner launches the game client separately.

## 2. Exact owner commands (Windows git-bash, repo root `~/silver-palace-ps`)

### 2.1 One-time prepare

Run once now (already done for this stage; re-run only after rebuilding
binaries or changing the stage):

```bash
# optional plan only, no side effects
python tools/realclient/prepare_g4_realclient.py --dry-run

# create/refresh stage, migrate tinsley_g4_client, operator_only policy,
# publish/activate Welcome template, register 2 disposable accounts, gate probe
python tools/realclient/prepare_g4_realclient.py --prepare
```

Expect `READINESS: READY (environment prepared)` and
`ready_for_client_launch=true`. Re-running `--prepare` archives/recreates the
stage and refuses while a recorded run is alive (`stop` first). Do not run it
while a recording is active.

### 2.2 Start recording (one command)

```bash
python tools/realclient/g4_realclient.py record start \
  --saved-dir "<patched-client-saved-dir>" \
  --bundle g4-acceptance-01
```

This performs the baseline DB snapshot, starts the DB-mode PS + MITM recorder
(runs `PRESTART PASS` preflight), takes a post-start snapshot, and launches a
detached collector that monitors captures/logs and writes periodic DB
checkpoints (`chk-<session>-01..`, default every 60 s), plus Blueprint audit
state, into `run/collector.json`. Expect `RECORDING STARTED ...`. Check with:

```bash
python tools/realclient/g4_realclient.py record status
```

`record start` refuses foreign port owners and an already active session; it
never kills foreign processes.

### 2.3 Launch the patched private client (owner action)

1. Launch the **patched private client** from the private tree, never the
   official launcher:
   `<patched-client-project-dir>/Binaries/Win64/<client-shipping-exe>`
   (use the same patched launch flow you used for earlier sessions).
2. It reads `http://127.0.0.1:8080/query_client_url` and receives
   `127.0.0.1:40000` as the recorder gate.
3. Retrieve the primary disposable password **without printing it**, then paste
   it into the client login prompt (never paste it into chat/terminal/docs):

```bash
python tools/realclient/g4_realclient.py credentials --label primary --copy-password
# prints only: password copied to clipboard for primary (username=<primary-account>)
```

Paste into the client login as username `<primary-account>`, then clear the
clipboard. `credentials --label secondary --copy-password` works the same for
`<secondary-account>` (e.g. second-instance / refusal checks). Without
`--copy-password` it prints only the username/account id. If the clipboard
helper is unavailable, open
`$HOME\tinsley-dev\g4-realclient\secrets\g4-accounts.json`
in a local editor and read it privately; never share the file.

`<primary-account>` and `<secondary-account>` are placeholders for the
per-run disposable account names reported by the credentials helper; never
type the literal angle-bracket text into the client.

Optional live path check while the client is connected (in another terminal):

```bash
python tools/realclient/g4_realclient.py preflight --mode live \
  --wait-seconds 180 --sample-seconds 15 --require-login
```

Expect `LIVE PASS` with `client -> recorder established` > 0 and
`direct client -> PS: 0`. It is expected to fail before the client connects.

### 2.4 Blueprint admin UI (required for admin-action evidence)

```bash
python tools/realclient/g4_realclient.py blueprint start
python tools/realclient/g4_realclient.py blueprint status
# URL: http://127.0.0.1:8787/  (falls back 8787..8796 if busy)
# login: owner ; retrieve the first-run password without printing it:
python tools/realclient/g4_realclient.py credentials --blueprint-owner --copy-password
```

- The owner bootstrap password is written on first Blueprint start to
  `stage/data/blueprint/bootstrap-owner-password.txt` (outside repo, never
  print/share it). If the owner password was already changed, use that
  password; the file may be stale/removed.
- While recording, perform **at least one Blueprint admin action** against
  `tinsley_g4_client`, e.g. send a Sparrow Post test mail to primary
  (`POST /api/mail/send` in the UI) and/or open Welcome Mail/Sparrow Post
  views. This writes `admin.audit_log` (`mail.send` etc.) and, where enabled,
  local `stage/data/blueprint/audit.jsonl`. The baseline already contains 5
  prepare-time audit rows (`account.policy_set`, welcome publish/activate,
  `account.register`); the stop diff reports only new rows.
- Stop Blueprint when done (optional; `record stop` does not stop Blueprint
  processes it did not start):
  `python tools/realclient/g4_realclient.py blueprint stop`

### 2.5 Gameplay checklist (concise)

Do these in one recorded session; stop/start the stack between sessions to
prove restart persistence. Do not edit saves or the DB by hand. Full
reconstruction detail is automatic; a short note mapping items to snapshot
labels / segment ids is enough.

| # | Do this in the client | Proves |
|---|---|---|
| 1 | Log in as primary; open Mail and claim/read the Welcome Mail from `Tinsley Team`. | DB-mode login, welcome delivery/claim, mail tables |
| 2 | Accept the opening/main task, advance a step, complete/claim a task reward. | Quest progression (`quest_states/accepted/completions`), `task.*` operations, reward grant |
| 3 | Acquire an item and use/consume one. | `bag_items` delta, item grant/consume in capture |
| 4 | Trigger any wallet/currency change (task/shop/claim available at this point). | `wallets`/`wallet_legacy` delta, money notification |
| 5 | Equip/unequip an item or level a character/motive; observe an achievement change if available. | `characters`/`unique_items`/`achievement_state` changes |
| 6 | Log out and log back in as primary (same running stack). | Relogin segment, session release/reacquire, no duplicate mail, state persisted |
| 7 | Optionally attempt a wrong password for primary/secondary. | Generic refusal only, no partial login |
| 8 | In Blueprint (while stack runs), send one Sparrow Post mail to primary; relog to see it. | `admin.audit_log` + `admin.mail_*` + client delivery after relog |
| 9 | `record stop`, then repeat `record start` and log in again as primary (second bundle). | Restart persistence; combine bundles with `analyze --runs` (see §3) |

Avoid GM commands; natural gameplay is what we reconstruct. Captures may
contain usernames/account ids but no passwords after redaction.

### 2.6 Stop recording (one command) and what to return

```bash
python tools/realclient/g4_realclient.py record stop --bundle g4-acceptance-01
```

`record stop` stops the collector, writes the final DB snapshot, stops the
recorded PS/recorder PIDs, runs the DB diff and builds the evidence bundle at
`$HOME/tinsley-dev/g4-evidence/realclient/sessions/g4-acceptance-01/`. Expect
`secrets remaining in bundle: none` and `return this bundle: ...`.

Return (do **not** return credential/bootstrap/secrets files):

1. `$HOME/tinsley-dev/g4-evidence/realclient/readiness-latest.json`
   from the last `prepare --prepare` (`ok=true`, `ready_for_client_launch=true`).
2. The full session bundle folder(s) `sessions/<bundle>/`:
   `bundle.json`, `reconstruction-report.md`, `reconstruction-summary.json`,
   `snapshot-diff.json`, `blueprint-audit-before/after/diff.json`,
   `captures/` (redacted raw + timeline), `logs/` (PS/recorder/Blueprint),
   `context/`, `*.gameplay-report.*`, `*.session-reference.md`.
   `bundle.json` must have `secrets_remaining_in_bundle: []`.
3. A short note mapping checklist rows to snapshot labels/segment ids (e.g.
   `seg-001 initial = login+welcome claim; seg-002 relogin = item use`).
4. Never return `secrets/g4-accounts.json`, `dev-secrets.json`,
   `stage/data/blueprint/bootstrap-owner-password.txt`, or any file containing
   passwords/DB URLs. The bundle is scrubbed; if you add your own note, keep
   secrets out of it.

Restart/reconnect across runs: after a second `record start`/`stop` session,
combine the runs offline without re-recording:

```bash
python tools/realclient/g4_realclient.py analyze \
  --bundle g4-acceptance-combined --runs <run1>,<run2> \
  --before <label> --after <label> --force
# or: --all-runs (all recorded run directories, chronological)
```

See `G4-SESSION-RECORDING.md` §4.

## 3. Manual fallback commands (if `record` is not used)

```bash
python tools/realclient/g4_realclient.py snapshot --label 00-before
python tools/realclient/g4_realclient.py start --saved-dir "<patched-client-saved-dir>"
# ... launch client / play / snapshot --label 01-after-login / ... / 99-after ...
python tools/realclient/g4_realclient.py stop
python tools/realclient/g4_realclient.py diff --before 00-before --after 99-after
python tools/realclient/g4_realclient.py analyze --bundle g4-acceptance-01 --before 00-before --after 99-after
```

`analyze` also accepts `--runs a,b` / `--all-runs`, `--segment-gap-seconds`,
`--allow-no-captures`, `--evidence-dir`, `--force`.

## 4. Independent reconstruction (what is in the bundle)

- `bundle.json`: sha256/size manifest of every bundle file, host context
  (commit, binary hashes, stage provenance, ports, policy, lease), counts,
  redaction count, `secrets_remaining_in_bundle`, tool return codes, server
  log summary, collector checkpoints, segment summary.
- `captures/`: scrubbed raw `mitm-*.log` copies plus `.timeline.json/.txt`
  (decoded when local protos/msgid extraction exists; numeric/hex otherwise).
- `reconstruction-report.md` + `reconstruction-summary.json`: segments
  (`initial`, `reconnect`, `relogin`, `idle_gap`, `restart`), requests with
  paired responses/result, state transitions, quest progression, rewards and
  resource consumption, anomalies, DB deltas, Blueprint audit diff, log and
  checkpoint summaries.
- `snapshot-diff.json`: per account `state_rev`, document `doc_rev`/md5/content
  changes, new `account_operations`, quest state/accepted/completion changes,
  achievement changes, bag/wallet deltas, mail/welcome/admin-mail changes,
  revision summary; plus `blueprint_audit` new admin/local audit entries.
- `blueprint-audit-{before,after,diff}.json`: durable `admin.audit_log`
  entries plus Blueprint local audit tail and admin state.
- `logs/`: redacted `ps.log`, `recorder.log`, `logs/blueprint/*.log`.
- `context/`: non-secret runtime/run state, plus `record-session.json` /
  `collector.json` when produced by `record`.

Independently re-check with `tools/capture/analyze_capture.py`,
`session_report.py`, `gameplay_report.py` against `captures/` (env
`TINSLEY_CAPTURES_DIR`, optional `TINSLEY_PROTOS_DIR`/`TINSLEY_MSGID_FILE`), and
re-scan every file with `g4_common.scan_file_for_secrets`. Full layout,
heuristics and limitations: `docs/operations/G4-SESSION-RECORDING.md`.

## 5. Evidence samples and verification run so far

- Sample bundles (safe, no secrets; prepared stack, no game client launched):
  - `$HOME/tinsley-dev/g4-evidence/realclient/sessions/sample-recording-tools/`
    — existing capture + `02/03` snapshots; `reconstruction-report.md`,
    `snapshot-diff.json`, `blueprint-audit-*.json`, server + Blueprint logs;
    independent secret scan clean.
  - `$HOME/tinsley-dev/g4-evidence/realclient/sessions/sample-record-start-stop/`
    — real `record start` → `record status` → `record stop` smoke (collector
    checkpoint `chk-20261228T155138Z-01`, before/start/final snapshots,
    DB diff, report); independent secret scan clean. No game client launched,
    ports/processes stopped afterwards.
- Snapshot/diff smoke (read-only against `tinsley_g4_client`):
  `02-session-tools-sample`, `03-session-tools-sample-after` in
  `g4-realclient/snapshots/`; both include operations/quests/achievements/
  bag/wallet/mail + `blueprint_audit` (5 durable admin audit rows).
- Safe non-launch commands verified: `record start/stop/status`, `credentials`
  (username only), `snapshot`, `diff`, `analyze`, `blueprint status`, `status`.
  Game client was not launched and no protected Saved dir was written.
- Tests: `python tools/realclient/test_g4_realclient.py` → **52 tests OK**
  (synthetic fixtures: reconstruction, segmentation, snapshot/diff, Blueprint
  audit, redaction, collector tick, record start/stop, credentials clipboard).

## 6. Readiness blockers

**Launch blocker(s):** none for launching the prepared stack/client — the
stage is prepared (`ready_for_client_launch=true` in the existing readiness
report) and recording tooling is ready. The missing deliverable is the
**owner-recorded real-client session** (checklist §2.5, returned per §2.6).

**Final-acceptance blockers / explicit limits:**

1. **Owner gameplay session not yet recorded.** No real-client gameplay,
   quest/reward/bag/wallet/mail/achievement, logout/reconnect/restart or
   Blueprint admin-action evidence exists yet; the prepare probe proved
   DB-mode gate login/refusal and Welcome delivery on the release candidate.
2. **Blueprint admin action during the recorded session.** The prerequisite
   already has 5 prepare-time `admin.audit_log` rows, but a session must add at
   least one owner admin action (e.g. Sparrow Post `mail.send`) for a non-empty
   admin-audit diff. Blueprint local `audit.jsonl` is absent; the DB
   `admin.audit_log` is captured.
3. **No serializable transaction log.** Revision evidence is captured via
   `game.accounts.state_rev`, `game.account_documents` `doc_rev`/md5/content,
   and committed `game.account_operations` rows; snapshots are read queries and
   periodic checkpoints narrow the transaction window.
4. **Live resource-service check** (`tools/capture/check_resource_service.py`)
   is not run by prepare (it writes a Saved sentinel); run only with owner
   consent against the isolated patched Saved dir if required.
5. **Non-idempotent retry limitation.** The wire protocol has no operation key
   for shop/store/gacha purchases (`docs/operations/G4-IDEMPOTENCY.md`);
   claims/mail retries are naturally idempotent. Do not auto-retry an uncertain
   purchase; refresh wallet/bag and report duplicate occurrences for manual
   reconciliation.

## 7. Known limitations (tooling)

- Snapshots are read-only queries across many tables, not one serializable
  transaction; diffs show committed state between snapshot times, not a SQL
  transaction log. Periodic checkpoints (default 60 s) narrow the window.
- `admin.audit_log` snapshot keeps up to 1000 recent rows, `account_operations`
  up to 1000 recent rows/account, Blueprint local audit tail 500 lines.
- Capture decoding depends on local proto/msgid extraction; without it bodies
  stay hex/numeric. Request/response pairing uses a known map plus a `cmd+1`
  FIFO heuristic. Reward/resource extraction is heuristic (signed `10212` bag
  changes are deltas; money values are reported as observed, which may be
  absolute depending on the message).
- **Reward/economy config refresh note:** Blueprint policy/economy changes
  apply to a live session on the next authenticated command (verified 8/8 live
  suites; see `docs/operations/G4-MAIL-AND-POLICY-REFRESH.md`). Admin mail
  sent while connected is pushed immediately via notify (or within the 2 s
  poll fallback) without relog and stamps `admin.mail_recipients.delivered_at`
  at inbox delivery.

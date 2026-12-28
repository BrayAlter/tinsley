# G4 Real-Client Testing (Isolated Database-Mode Acceptance)

Status: **environment READY; owner real-client checklist NOT YET RUN**.
Prepared 2026-12-28 against repo HEAD `ba1a4064cd6f` (branch
`feature/phase-iii-persistence`, schema version 5). Preparation is verified by
tool output only; gameplay acceptance requires the owner/player to drive the
patched private client and return the evidence bundle described below.

Related documents: `docs/operations/SERVER-DATABASE-AUTH-MODE.md`,
`docs/operations/SERVER-G3-DATABASE-MODE.md`,
`docs/operations/BLUEPRINT-DATABASE-MODE.md`,
`docs/architecture/PHASE-III-G4-AUDIT.md`,
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md`.

Tooling lives in `tools/realclient/`:

| File | Purpose |
|---|---|
| `g4_common.py` | Shared safety/secrets/port/binary/runtime helpers |
| `prepare_g4_realclient.py` | Dry-run or prepare the isolated stage/DB/accounts and run the DB-mode gate probe |
| `g4_realclient.py` | Operate the prepared environment: `start`, `stop`, `status`, `snapshot`, `diff`, `preflight`, `blueprint`, `analyze` |
| `test_g4_realclient.py` | Unit tests (35 tests) |

## 1. Isolation and safety boundary

- Runtime root (outside the repo): `$HOME\tinsley-dev\g4-realclient`
  - `stage/bin` — copies of the selected build (`target/debug` today)
  - `stage/data` — independent read-only copy of repo `data/` + patched client compatibility check
  - `stage/data/blueprint` — Blueprint shared dir (owner bootstrap file lives here on first Blueprint start)
  - `logs/run-<id>/ps.log`, `recorder.log`, `logs/blueprint/*.log`
  - `snapshots/*.json` — read-only PostgreSQL snapshots
  - `runtime.json` — non-secret runtime description (paths, ports, commits, hashes)
  - `secrets/g4-accounts.json` — **RESTRICTED** disposable account credentials, owner-only ACL, outside the repository
- Dedicated disposable database: `tinsley_g4_client` (never `tinsley_dev`; never dropped by prepare).
  Schema version 5, PostgreSQL 17.12 on loopback `127.0.0.1:55432`.
- Evidence directory (outside the repo): `$HOME\tinsley-dev\g4-evidence\realclient`
  (`readiness-latest.json`, `history/`, `probe-server-*.log`, `sessions/<bundle>/`).
- Secrets: read at call time from `$HOME\tinsley-dev\secrets\dev-secrets.json`;
  values are never printed, logged or written into evidence. Do not paste the
  credential file, server URL passwords or the Blueprint bootstrap password into
  chat, docs, commits or evidence.
- Never launch the official launcher and never point `--saved-dir` /
  `TINSLEY_SAVED_DIR` at the official Saved directory
  (`<official-client-saved-dir>`). Use only the patched private client
  Saved dir (`<patched-client-saved-dir>`). The official Saved dir
  is never read for account data or written.
- `prepare_g4_realclient.py` never launches the game; it only starts the staged
  DB-mode server for the short gate probe and stops it again.
- `g4_realclient.py start` launches the staged `tinsley-server.exe` twice:
  1. DB-mode PS on the internal gate + HTTP bootstrap + account API,
  2. MITM recorder on the client-facing gate + recorder HTTP mirror.
  The game client is launched separately by the owner.

### Prepared environment (current)

| Item | Value |
|---|---|
| Readiness | `ok=true`, 29 checks PASS, `ready_for_client_launch=true` |
| Registration policy | `operator_only` |
| Welcome template | active revision 1, sender `Tinsley Team`, subject `Welcome to Tinsley (G4 acceptance)` |
| Primary account | `<TEST_ACCOUNT_1>` / `<TEST_ACCOUNT_UUID_1>` (role_id 2126779009) |
| Secondary account | `<TEST_ACCOUNT_2>` / `<TEST_ACCOUNT_UUID_2>` (role_id 3591894376) |
| Ports | `ps_http=8080` (patched client bootstrap, fixed), `recorder=40000` (client-facing gate, advertised), `ps_gate=41000` (internal), `recorder_http=18080`, `account_api=18101` |
| Credentials | `$HOME\tinsley-dev\g4-realclient\secrets\g4-accounts.json` (passwords only there) |
| Evidence | `$HOME\tinsley-dev\g4-evidence\realclient` |
| Gate probe | PASS: server listen, `/server_info` advertises recorder 40000, primary login `accepted=true result=0 role_id_match`, secondary wrong-password refusal `result=1805`, log secret scan clean, DB-mode log line present, `state_rev`, `ops.account_sessions=released`, `welcome_deliveries=1 delivered`, `admin.welcome_active` active |

## 2. Exact commands (Windows git-bash, from the repo root)

All commands run from `$HOME/silver-palace-ps`.

### 2.1 Prepare (idempotent; reuses active accounts, never drops the DB)

```bash
# plan only (no side effects)
python tools/realclient/prepare_g4_realclient.py --dry-run

# create/refresh stage, migrate DB, set policy, publish/activate Welcome template,
# register disposable accounts (reused if still active), run gate probe
python tools/realclient/prepare_g4_realclient.py --prepare

# unit tests
python tools/realclient/test_g4_realclient.py
```

Re-running `--prepare` archives the old stage to
`g4-realclient/archive/stage-<stamp>/` and recreates it fresh; it refuses to run
while a recorded run is still alive — `stop` first. It never creates a new
account if the recorded primary/secondary are still active in the DB.

### 2.2 Start the server + recorder (recording begins here)

```bash
python tools/realclient/g4_realclient.py status
python tools/realclient/g4_realclient.py snapshot --label 01-before-login
python tools/realclient/g4_realclient.py start \
  --saved-dir "<patched-client-saved-dir>"
```

`start` refuses foreign port owners, runs `recording_preflight --mode prestart`
(PRESTART PASS expected), and records PIDs in
`$HOME\tinsley-dev\g4-realclient\run\current.json`. There is no
separate `record` command: capture files are written by the recorder to
`$HOME\tinsley-dev\g4-realclient\stage\data\logs\mitm-*.log` for the
whole run (start → stop).

### 2.3 Launch the patched private client (owner action)

1. Start the staged stack with `start` above.
2. Launch the **patched private client** (never the official launcher), which
   reads `http://127.0.0.1:8080/query_client_url` and receives
   `127.0.0.1:40000` as the gate.
3. Log in as primary with the password from the restricted credential file.
   Do not paste credentials into terminals that record logs/evidence.
4. During login, confirm the recorder path (optional live check):

```bash
python tools/realclient/g4_realclient.py preflight --mode live \
  --wait-seconds 180 --sample-seconds 15 --require-login
```

Expect `LIVE PASS` with `client -> recorder established` > 0 and
`direct client -> PS: 0`. Preflight fails before a client connects, which is
expected when no game is running.

### 2.4 Blueprint DB-mode admin UI (Welcome Mail / Sparrow Post mail checks)

```bash
python tools/realclient/g4_realclient.py blueprint start
python tools/realclient/g4_realclient.py blueprint status
# open http://127.0.0.1:8787/ in a browser, log in as owner
python tools/realclient/g4_realclient.py blueprint stop
```

- Blueprint runs with `TINSLEY_BLUEPRINT_DB_MODE=1` against `tinsley_g4_client`
  via the least-privilege `tinsley_blueprint` role, port 8787 (falls back to
  8787..8796 if busy). It uses the staged shared dir
  `stage/data/blueprint`, never the repo's file-mode wiki state.
- On first start Blueprint self-bootstraps the `owner` account and writes the
  initial password to
  `stage/data/blueprint/bootstrap-owner-password.txt` (outside the repo, never
  printed by the tool; keep it out of evidence).
- Blueprint mail views (`GET /api/mail/welcome`, Sparrow Post admin mail,
  account mail dossier) are documented in `docs/operations/BLUEPRINT-DATABASE-MODE.md`.

### 2.5 Snapshots, stop, diff, analyze

```bash
# while the client session is produced (repeat with meaningful labels)
python tools/realclient/g4_realclient.py snapshot --label 02-after-login
python tools/realclient/g4_realclient.py snapshot --label 03-after-gameplay

# stop servers (only recorded PIDs, executable verified)
python tools/realclient/g4_realclient.py stop

# offline DB diff and evidence bundle
python tools/realclient/g4_realclient.py diff --before 01-before-login --after 03-after-gameplay
python tools/realclient/g4_realclient.py analyze \
  --bundle g4-acceptance-01 \
  --before 01-before-login --after 03-after-gameplay
```

`analyze` writes `$HOME\tinsley-dev\g4-evidence\realclient\sessions\<bundle>\`
with redacted capture copies, timeline/session/gameplay reports, server logs,
safe `context/` files, optional `snapshot-diff.json`, and `bundle.json`
(sha256 manifest, redaction counts, `secrets_remaining_in_bundle`). Exit code is
non-zero if any secret encoding remains or the capture analyzer fails.

## 3. Owner acceptance checklist

For every item record: what you did, what you expected, what you saw, the
snapshot labels before/after, and attach the evidence named in §4. Do not edit
save files or the DB by hand; all state must come through the client.

| # | Check | Steps (patched private client against the staged stack) | Expected evidence |
|---|---|---|---|
| 1 | Registration / enrollment policy | Confirm `account policy-get` shows `operator_only`; in the client try a new account registration (if the login screen offers it). Operator-created disposable accounts are already registered; registration through the client must not create an uninvited account under `operator_only`. | Client refusal shown without leaking account existence; DB `game.accounts` unchanged for unexpected names; only `g4c_*` test accounts present |
| 2 | Login and refusal | (a) Log in as primary with the correct password. (b) Log out, attempt login with a wrong password for primary and for secondary. (c) Optional: attempt login as secondary with primary's password. | (a) enters game, character/roster loads; (b) generic refusal, no crash, no partial login; (c) refused; server log has no secret values; `ops.account_sessions` state transitions recorded |
| 3 | Welcome Mail | Open Mail on primary. Confirm the Welcome Mail from `Tinsley Team` with the G4 acceptance subject/body is present and claimable; claim it if attachments are present. | Mail visible in client; `game.welcome_deliveries.delivered_at` non-null, `claimed_at` set after claim, `game.account_mail`/mail state updated; repeat login does not duplicate the welcome mail |
| 4 | Quest progression | Advance the opening/main quest chain at least to the first map/task transition; accept and complete at least one task with a reward. | Quest tracker advances; rewards granted once; snapshot diff shows `quest_states`/`quest_accepted`/`quest_completions` or named document changes and `state_rev` delta > 0 |
| 5 | Inventory | Acquire an item (quest reward or pickup), use another, split/move a stack if available; confirm counts after relog. | `bag_items` count/value changes in snapshot diff; no duplicate or vanished items after relog |
| 6 | Gacha | Perform one permitted single pull/banner action available to the test account; observe result and currency deduction. | Currency/client state consistent; gacha-related tables/documents change once; no error/crash; result visible after relog |
| 7 | Equipment | Equip/unequip the first Motive or equipment item; verify stats/visual state update. | Equipment/motive state persisted; `characters`/`unique_items` or `progression` doc changes; equip state matches after relog |
| 8 | Achievements | Trigger/observe at least one achievement or progress change in the achievements panel. | `achievement_state` row(s) change or remain consistent with task claims; no reset after relog |
| 9 | Vitality | Spend/regenerate Vitality (as available at this progression point); confirm value and timestamp behavior. | Vitality/wallet document changes persist across relog; no negative or stuck value |
| 10 | Blueprint mail | With Blueprint DB mode running, open Welcome Mail view and Sparrow Post mail. Confirm the active Welcome revision/deliveries are listed for the primary; send a test admin mail to primary (Sparrow Post), then relog the client. | Blueprint lists Welcome template revision 1 and delivered row for primary; admin mail row appears in `admin.mail_*` and is delivered/visible in client after relog (live push is disabled in DB mode) |
| 11 | Relog persistence | Without stopping the servers, close the client, log in again as primary. | All item/quest/mail/equipment/achievement/Vitality state matches pre-logout; `state_rev` does not regress; no duplicate Welcome Mail; session row released then reacquired |
| 12 | Restart persistence | `stop`, then `start` again (same DB and stage), then log in as primary. | State matches pre-restart; snapshots before/after show no loss; `ops.account_sessions` clean; Welcome/admin mail still present |
| 13 | Session ownership | With primary logged in, log in as secondary in a second client instance (policy `takeover` by default; optionally re-run with `start --second-login-policy reject`). Also test closing the client unexpectedly. | `takeover`: only one active owner, first session disconnected/lease updated; `reject`: second login refused with the documented refusal; closing releases/expires the lease; `ops.account_sessions` shows one owner at a time |

## 4. Evidence to return

Return the evidence directory contents produced by the commands above (all
under `$HOME\tinsley-dev\g4-evidence\realclient` unless noted):

1. `readiness-latest.json` from the final `prepare --prepare` (must show
   `ok=true`, no blockers, `ready_for_client_launch=true`).
2. For each client session, the analyze bundle
   `sessions/<bundle>/bundle.json` plus its `captures/`,
   `logs/`, `context/`, `snapshot-diff.json`, `*.timeline.*`,
   `*.session-reference.md`, `*.gameplay-report.md/.json`.
   `bundle.json` must report `secrets_remaining_in_bundle: []`.
3. `$HOME\tinsley-dev\g4-realclient\snapshots\*.json` for every label
   used (01-before-login … final).
4. The `preflight --mode live` terminal output (LIVE PASS) and
   `recording_preflight --mode prestart` output (PRESTART PASS), plus the
   output of `status` before start and after stop.
5. A short checklist note mapping §3 items 1–13 to the snapshot labels and
   bundle files that prove them, including any refusal codes/messages seen and
   the exact time window (run id) of each session.
6. Do **not** return `secrets/g4-accounts.json`, `dev-secrets.json`,
   `stage/data/blueprint/bootstrap-owner-password.txt`, or any file containing
   passwords or database URLs. The analyze bundle scrubs secrets; verify before
   sharing.

## 5. Independent reconstruction

The returned bundle is self-contained enough to be re-derived by a second
party without access to the runtime root:

- `bundle.json` lists every file with sha256 and byte size; verify with
  `sha256sum`/`certutil -hashfile` against the manifest.
- Captures in `captures/` are copies of the raw recorder logs with raw, URL,
  hex and base64 secret encodings replaced (`***`); `redactions_applied` and
  `secret_source_files_redacted` record what was scrubbed. Re-scan with
  `tools/realclient/g4_common.py` `scan_file_for_secrets` using the local
  secrets file.
- Re-run the existing G1+ analyzers against the bundle captures (set env only;
  no network needed):

```bash
TINSLEY_CAPTURES_DIR="$HOME/tinsley-dev/g4-evidence/realclient/sessions/<bundle>/captures" \
python tools/capture/analyze_capture.py "$HOME/tinsley-dev/g4-evidence/realclient/sessions/<bundle>/captures/"mitm-*.log

python tools/capture/session_report.py <capture> --out <report.md>
python tools/capture/gameplay_report.py <capture> --out <report.md> --json <report.json>
```

  If local protos/msgid exist the tools decode command names; otherwise they
  fall back to numeric commands/hex bodies (still reproducible).
- DB truth: snapshots were taken read-only from `tinsley_g4_client` as the
  superuser role; `snapshot-diff.json` holds state revisions, document hashes
  (`md5`), table count deltas, mail/session rows before and after. An
  independent reviewer can re-run the same queries against a restored copy of
  that database (never against shared `tinsley_dev`).
- Host context (`context/runtime.json`, `context/run-state.json`, `bundle.json`
  `host_context`) records repo commit, binary hashes/embedded commits, stage
  provenance, ports, saved-dir, second-login policy and lease seconds.

## 6. Blockers and readiness status

Current status: **READY for owner client launch** (`ok=true`,
`ready_for_client_launch=true`, gate probe PASS, 35 unit tests PASS).
No open preparation blockers remain; fixes applied during this run:

- `restrict_file` now grants the owner by SID (`*S-…:F`) after resetting ACLs,
  instead of a bare git-bash `USERNAME`, which had produced an unusable ACE and
  locked the owner out of `secrets/g4-accounts.json`.
- Prepare probe DB verification uses the real column
  `ops.server_instances.process_kind` (was non-existent `role`).
- `--prepare` now writes `runtime.json` on a first run (previously only rewrote
  it when it already existed, leaving `ready_for_client_launch=false` and
  `g4_realclient.py` unusable).
- `g4_realclient.py blueprint start|status|stop` added to run the DB-mode
  Blueprint admin UI for Welcome/Sparrow Post mail checks.

Remaining before *final* acceptance (not blockers to launching the client):

1. **Owner/player real-client checklist** (§3) through the recorder, returning
   the §4 evidence bundle. The preparation probe only verifies DB-mode gate
   login/refusal and Welcome delivery, not gameplay.
2. **Release binaries are stale** (`target/release` predates the G3 database
   mode gate and lacks `TINSLEY_BLUEPRINT_DB_MODE`). The stage currently uses
   `target/debug`, which is G3/G4-capable. Rebuild release from the accepted
   commit (`cargo build --release`) and re-run `prepare --prepare` before final
   acceptance/sign-off.
3. **Binary provenance**: staged debug binaries embed commit
   `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, not the current HEAD
   `ba1a4064cd6f` (working tree is dirty). Rebuild from the accepted commit and
   re-run `--prepare` so evidence records matching provenance.
4. **Live resource-service check** (`tools/capture/check_resource_service.py`)
   is deliberately not run by prepare because it writes a `Saved` sentinel; run
   it with owner consent only against the isolated patched-client Saved dir if
   the acceptance requires that probe.
5. Working tree has uncommitted changes; evidence records the running HEAD
   `ba1a4064cd6f` plus binary hashes. No commit was made by this preparation.

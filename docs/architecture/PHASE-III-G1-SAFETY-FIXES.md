# Phase III G1 safety fixes

Status: G1 implementation complete and verified locally; awaiting owner G1 acceptance.
Baseline: branch `feature/phase-iii-persistence`, parent commit
`c9e55d5a001a65ec8c5a6f2b5ed7f37326fa8e31` (sanitized Phase III-A planning commit).
Scope: authorized immediate P0/G1 safety fixes only. No PostgreSQL install, schema,
save migration, deployment, service start/restart, push or merge was performed.

Labels: `[Implemented]`, `[Verified]`, `[Proposal]`, `[Unresolved]`.

## 1. Implemented fixes

- **Checkpoint restore integrity (`api_archive.rs`)** `[Implemented]`: restore and clone
  call hardened `verify_checkpoint_dir` before any target write; verify requires a valid
  manifest, safe/non-duplicate file names, complete manifest coverage, exact sizes and
  SHA-256, rejects unlisted `files/` entries and ambiguous files/root duplicates, checks
  `SHA256SUMS.txt` entries when present, and rejects invalid JSON saves.
- **Restore/clone rollback** `[Implemented]`: planned target bytes are captured before
  writing; any write error, post-write byte mismatch or source re-verification failure
  restores previous files or removes newly created ones. Rollback failure returns an
  explicit manual-recovery error naming the pre-restore/pre-clone checkpoint. Pre-write
  checkpoints remain intact.
- **Unified protection rule (`api_archive.rs`, `checkpoint_manager.py`)** `[Implemented]`:
  protection is the union of the naming rule (case-insensitive `pre_blueprint`, `tester5`,
  `protected`; `tester1`..`tester4` as non-alphanumeric-delimited tokens, so `tester10` is
  not matched) and manifest `protected: true`. Manifest `protected: false` cannot clear
  name protection. New manifests write an explicit `protected` boolean. Blueprint restore
  and clone targets and Python clone/restore targets/sources refuse protected names by
  default; Python retains the explicit operator `--allow-protected` override.
- **Account selector collision and temp exclusion (`data.rs`, `checkpoint_manager.py`)**
  `[Implemented]`: selectors match exact known save families for the exact account; for
  example `progress_qa_bob.json` no longer belongs to `bob` and `progress_ann_extra.json`
  no longer belongs to `ann`. Only visible `.json` and `.json.bak` save files are captured;
  hidden files, `.tmp`, `.json.tmp`, `.pre_*` and other backup suffixes are excluded.
  Checkpoints verify snapshot JSON and Python validation now checks `SHA256SUMS.txt` when
  present.
- **Pending finalize journal checks (`api_archive.rs`, `checkpoint_manager.py`)**
  `[Implemented]`: `txn_<account>_finalize.json` blocks Blueprint create/clone/restore and
  Python create/clone/restore before any checkpoint/target artifact is written. Clone also
  checks the source account journal. Python exposes `--allow-pending` for the existing
  operator override path.
- **Fail-closed JSON validation (`api_archive.rs`, `api_*.rs`, `store.rs`, `util.rs`)**
  `[Implemented]`: checkpoint create validates every captured JSON/`.json.bak` before
  creating artifacts; clone/restore validates every listed snapshot file before writing.
  Blueprint shared/admin state (welcome template/ledger/history, reward policy, economy
  profiles/active, mail delivery history and `mail.json`, `admins.json`, Developer Mode
  player-save edits) distinguishes missing files from present-but-invalid files; corrupt
  state is refused and never reset, re-bootstrapped or overwritten. `Store::new` and all
  auth/admin mutation paths fail closed on corrupt `admins.json`.
- **Shared path resolution (`config.rs`, shared-state modules, `data.rs`)** `[Implemented]`:
  server-shared files resolve from the single canonical directory `<data_dir>/blueprint`
  via `Config::shared_dir()`/`shared_path()`: mail, mail deliveries, welcome template/
  ledger/test history, reward policy, economy profiles/active, sessions and shared
  catalog/enrichment/metadata/assets. Runtime startup uses `Config::try_from_env()` and
  rejects a `TINSLEY_BLUEPRINT_DATA_DIR` override that resolves anywhere else. Blueprint
  private state (admins, audit, backups, service lifecycle, logs) remains under `bp_dir`.
- **Recorder and authentication-secret redaction (`mitm.rs`, `gateway.rs`, `handshake.rs`,
  `http_dir.rs`, `util.rs`)** `[Implemented]`:
  - MITM capture redacts `CS_Account_Login` fields 2 (passwd), 8 (channel_token),
    9 (hei_token) and 10 (channel_uid) by same-length masking while preserving protobuf
    framing; malformed login bodies fail closed; unparsed app fallback logs no bytes.
  - Gateway server/app logs and `app.log` never write raw `CS_Account_Login` plaintext;
    login app frames are logged as redacted metadata only.
  - Handshake key material (`server_sk`, RX/TX keys, transcript and derived channel keys)
    is no longer written to `hs-*.txt` or to server logs; only public client/server keys
    and connection id are persisted.
  - Directory HTTP query logs redact token/password/auth/sign values; unknown-URI warnings
    omit query strings.
  - Blueprint audit/log redaction covers `passwd`, `password`, `password_hash`, token/auth
    keys, authorization/Bearer, cookie/session and internal token patterns.
- **Unsafe account-name rejection (`gateway.rs`, `proto.rs`)** `[Implemented]`: login
  requires valid UTF-8 and the shared Blueprint rule (1..=96 ASCII alphanumeric, `_` or
  `-`) before assigning account state, registering mail push, updating UDP session or
  loading/migrating/saving saves. Rejection logs only reason and length and returns
  `SC_Account_Login` with non-zero result `1805` (`ENM_TEXT_SDK_LOGIN_TOKEN_WRONG`, known
  to the stock client as a login failure) and no success fields.
- **Administrative authorization and audit consistency (`api_misc.rs`, docs, tests)**
  `[Implemented]`: `/api/audit`, policy/economy edits, archive mutations, admin CRUD,
  services control and Developer Mode remain owner/admin-only; SECURITY-MODEL and
  API-CONTRACT role tables now match handler enforcement, GM/readonly are denied audit,
  and audit/log redaction is documented and tested.

## 2. Regression verification

`[Verified]` Final workspace regression run on the working changes after all edits:

- `cargo test --workspace` (debug): **415 passed, 0 failed, 0 ignored** (Blueprint 96,
  policy 12, server 307, tools 0).
- `cargo test --workspace --release`: **415 passed, 0 failed, 0 ignored**.
- Baseline 378 tests retained without deletion or weakening; 37 tests added:
  - Blueprint: lib 11 (was 9), `archive_safety` 12, `blueprint_safety` 10; all existing
    suites unchanged (auth_security 9, corrections_api 2, data_api 9, final_polish 4,
    mail_recipient_snapshot 13, ops_api 6, refinements_api 7, selector_and_sets 10,
    semantic_metadata 3).
  - Server: 307 (was 294): mitigation/mitm redaction tests 4, login validation/refusal
    tests 5, proto refusal tests 2, HTTP directory query redaction 1, handshake metadata
    redaction 1.
- Python: `python tools/capture/checkpoint_manager.py selftest` PASS;
  `python -m unittest tools.capture.test_checkpoint_manager` **30 tests OK**.
- Read-only checkpoint validation on `data/checkpoints`: all previously structured
  checkpoints OK; the 12 pre-existing unstructured `tester5_post_*` directories without
  `files/` remain INVALID as before and were not modified. `_rollback` is ignored.

`[Verified]` Protected data and repository integrity after tests:

- Protected saves: 2,135 checked, 0 missing, 0 changed.
- Durable acceptance manifest: 1,734 entries, 0 bad.
- Protected tag `pre-blueprint-verified-7779935` -> `777993596d9bdf1e4ecab8505f15b014859e396b`.
- Deployment binaries unchanged: server
  `de527f7aaf8a6885dddd0120511e24434d654203951dea9ad0c65f9acbac0dda`, tools
  `7d807c18d2a9e729fdf1be57b7fdbdb61480bf25efaf0e878000037637d3718e`.
- Accepted binaries recovered unchanged (server `6d97f4f6...`, Blueprint `9be67ccd...`,
  tools `1bbe1182...`).
- No `tinsley` services running; `git fsck --no-progress` exit 0; working branch
  `feature/phase-iii-persistence`; no remote refs changed.
- Phase II 910-task sweep provenance (result `9cfdfc88...`, provenance `6acc2827...`,
  audit `27c70b51...`) was preserved unchanged. The full sweep was not rerun in G1.

## 3. Remaining security limitations

- `[Unresolved]` Full account authentication is not enabled yet: the stock client still
  sends only username/password over the unauthenticated X25519 handshake, passwords are
  not stored/verified server-side yet (G2), and existing accounts need operator-issued
  activation credentials or secure enrollment tickets. Do not enable real player
  credentials or public exposure yet.
- `[Unresolved]` Client-side password caching and client logging require investigation;
  authenticated reconnect and one-active-session takeover/reject enforcement remain G2
  work. Unsafe-name rejection does not replace session ownership.
- `[Unresolved]` Pre-G1 local captures/logs/checkpoints may contain historical credentials
  or key material; they remain gitignored and must not be copied, published or reused.
  The G1 redaction applies to newly produced logs/captures only.
- `[Proposal]` Blueprint checkpoint create still does not probe live gateway listeners
  (pending-journal and JSON validation are enforced); clone/restore remain offline-gated.
  Revisit in G2/server-owned snapshot commands.
- `[Unresolved]` Blueprint admin sessions are in-memory; audit JSONL has no tamper-evident
  chain; Local PostgreSQL packaging, snapshot v2, migration allowlist/protected-inventory
  definition, rollback/reverse-export limits and 500-CCU verification remain G2/Roadmap
  items.
- `[Unresolved]` A 910-task sweep and real-client smoke on the G1 candidate binary should
  be recorded before Alpha distribution if any server binary is shipped; G1 changed only
  safety/redaction/login-rejection paths for valid accounts.

## 4. Alpha readiness assessment

`[Proposal]` Track A restricted local/closed Alpha is **not yet authorized for public
exposure**. G1 safety blockers are addressed and workspace regressions are green, but
public authentication/transport prerequisites are not complete. A December 31 restricted
local/closed Alpha on the file backend is conditionally viable after owner G1 acceptance,
a candidate build, and the remaining Track A acceptance checks (including real-client
login/refusal smoke and protected-data confirmation). Do not expose insecure
authentication or unverified transport to the public internet.

## 5. PostgreSQL / G2 preparation progress

`[Verified]` Track B remains at Phase III-A planning only for this iteration: no
PostgreSQL installed or configured, no schema/migrations, no `tinsley-store` code, no save
migration. The approved architecture and database/account/auth/migration plans are
committed in the Phase III-A documents; G2 remains gated on G1 owner acceptance.

## 6. Recommended next sequence

1. Owner reviews and accepts G1 (this commit).
2. If a binary will be distributed for Alpha, build the G1 candidate and run the
   preserved 910-task sweep plus real-client login/rejection smoke; do not rebaseline.
3. Begin G2 under a separate authorization: `tinsley-store` crate, PostgreSQL migrations
   and schema boundaries, account/credential/session schema and registration API,
   migration allowlist/quarantine tooling, and snapshot v2 format.
4. Resolve open decisions: Local PostgreSQL packaging, legacy credential enrollment,
   checkpoint snapshot v2 payload storage, protected-save inventory definition, and
   reverse-export scope.

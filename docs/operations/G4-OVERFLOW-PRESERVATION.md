# G4 Unknown Progression Field Preservation (`progression.overflow`)

Date: 2026-12-28
Scope: `crates/tinsley-server/src/progression.rs`,
`tools/migration/rehearse_g4_import.py`,
`tools/migration/tests/test_rehearse_g4.py`, this document and
`docs/operations/G4-MIGRATION-REHEARSAL.md`.

## Defect

The store already round-trips unknown top-level progression keys:

- import (`tinsley-store::g3::parse_progression`) places unrecognized keys in
  the `progression.overflow` document as `{"fields": {...}}`;
- load (`decode_progression_docs`) merges those fields back into the
  `progression` object.

The runtime `progression::State` only had typed fields, so deserializing the
loaded progression object silently discarded unknown keys (for example the
legacy fixture key `side_extension: {"x": 1}`). A login or any mutation
boundary commit re-serialized `State`, rebuilt the envelope without the
unknown key, dropped `progression.overflow`, and rewrote `progression.meta`
without `side_extension`.

## Fix

`progression::State` now has an unknown-field capture map:

```rust
#[serde(flatten)]
pub extra: BTreeMap<String, Value>,
```

- Deserialization collects only unknown top-level progression keys verbatim;
  known gameplay fields remain typed and unchanged.
- Serialization re-emits captured keys at the progression root, so the store
  puts them back into `progression.overflow` and records them in
  `progression.meta.present_keys`.
- `Default` initializes the map empty, so existing file-mode saves and DB
  envelopes are byte-for-byte unchanged when there are no unknown keys.

## Unit and migration tests

Added in `progression.rs`:

- `unknown_progression_fields_roundtrip_through_state_serde`: unknown nested
  progression values (`side_extension`, `legacy_nested`) survive
  deserialize/serialize and are not confused with known fields.
- `unknown_progression_fields_survive_file_save_load_and_known_mutation`:
  file save/load preserves unknown nested progression keys across a known
  gameplay mutation (`wallet` changed) and reload.

Added in `tools/migration/tests/test_rehearse_g4.py`:

- `test_preserved_overflow_fields_are_not_reported_as_loss`: a post-login
  boundary commit that leaves `progression.overflow` fields intact (even with
  a `doc_rev` bump and other document rewrites) is reported as retained with
  `side_extension` present, not as overflow loss.
- `test_changed_overflow_value_is_not_reported_as_preserved`: changing an
  overflow field value is still detected as loss even though the key is
  present.
- `test_progression_meta_present_keys_extracted`: extracts
  `progression.meta.present_keys` for the rehearsal assertion and returns
  `None` when the document is absent.

The migration rehearsal script (`rehearse_g4_import.py`) now expects
preservation instead of the historical loss defect: it asserts the pre-login
`progression.overflow` document is retained exactly and `side_extension`
remains present after the login boundary commit and after server
restart/relogin, and that `progression.meta.present_keys` keeps
`side_extension` and loses no pre-login key. Failure to preserve is a rehearsal
error; the report records `overflow_preservation` and
`restart_persistence.progression_overflow_preserved*` fields. It also verifies
migrations against the binary's `expected_version` (through schema `7`) rather
than hardcoding schema 5.

Verification results:

- `cargo test -p tinsley-server`: `336 passed; 0 failed`.
- `cargo test -p tinsley-server` against a disposable migrated PostgreSQL
  database (`TINSLEY_DATABASE_URL` / `TINSLEY_TEST_SERVER_URL` set): `336
  passed; 0 failed`, including the two DB-gated tests
  `account_api::tests::router_auth_scopes_registration_idempotency_and_actions`
  and
  `gateway::g3_redirection_tests::real_db_session_commit_reload_mail_welcome_and_superseded_rejection`.
- `python -m unittest discover -s tools/migration/tests -p 'test_*.py' -v`:
  `Ran 56 tests ... OK` (36 pre-existing + 20 in `test_rehearse_g4.py`).

## Live PostgreSQL verification

Disposable isolated PostgreSQL database on `127.0.0.1:55432` (created, migrated
with `tinsley-db migrate`, then dropped and verified absent after the run;
database name `tinsley_g4_overflow_9b16d08e`). Current working tree applied
schema migrations through version 6; `health` was OK.

Steps and observed results:

1. Built synthetic `synth_alpha` envelope containing
   `progression.side_extension: {"x": 1}` and imported it with the real
   `tinsley-db g3-import-state` command. Import revision `1`, `state_rev` `1`.
   Pre-login `progression.overflow` document:
   `{"fields":{"side_extension":{"x":1}}}`; `progression.meta.present_keys`
   included `side_extension`.
2. Enrolled credentials through the real `tinsley-tools account
   credential-reset` + `redeem-ticket` flow with an ephemeral in-memory
   passphrase (never written to evidence).
3. Started the gated debug `tinsley-server` in PostgreSQL mode with staged
   authored data. Logged in via `tinsley-tools g4-session` and sent a
   world-clock mutation (`CS_20012`, slip `360`, weather `2`), producing a
   successful mutation and boundary commit.
4. After the login/mutation commit: `state_rev` `5`, `progression.overflow`
   remained exactly `{"fields":{"side_extension":{"x":1}}}`,
   `progression.meta.present_keys` still contained `side_extension` and lost
   no pre-login key, and `progression.world_clock.world_time` persisted as
   `360`.
5. Stopped the server, started a fresh second server process, relogged in,
   and sent a second mutation (`CS_20012`, slip `420`, weather `3`). After the
   restart relogin/mutation commit: `state_rev` `6`, `progression.overflow`
   still exactly `{"fields":{"side_extension":{"x":1}}}`, and
   `progression.meta.present_keys` still contained `side_extension` with no
   pre-login key missing; `world_time` persisted as `420`.

Sanitized evidence: `$HOME/tinsley-dev/g4-evidence/overflow/`

- `overflow-report.json` (full structured checks, `all_checks_passed: true`);
- `state/pre_login.json`, `state/after_login_mutation_a.json`,
  `state/after_restart_mutation_b.json` (sanitized DB state snapshots);
- `logs/server-login-mutation-a.log`, `logs/server-restart-mutation-b.log`,
  `logs/g4-session-a.jsonl`, `logs/g4-session-b.jsonl`;
- `cargo-test-with-db.json` and `cargo-test-with-db.log`;
- `synthetic/` deterministic envelope build used for the import.

Secret scan across the evidence directory found zero matches for secret-file
strings, the ephemeral passphrase, or the enrollment ticket.

## Full migration rehearsal verification

`python tools/migration/rehearse_g4_import.py --recreate-existing --database
tinsley_g4_rehearsal` was rerun against binaries rebuilt from the current tree
(schema migrations `[1, 2, 3, 4, 5, 6, 7]`, `health.ok = true`,
`schema_version = 7`). Exit code `0`; evidence root
`$HOME/tinsley-dev/g4-evidence/migration`.

- All `7` imported accounts reconciled (`7/7`); idempotency `7/7`;
  trigger-injected rollback zero partial changes; enrollment pre-login refusal
  `1805` and post-redemption `active`/`argon2id`; restore drill `PASS` (`44`
  tables, `361` rows) and custom restore exact state equality; restart
  relational diff `[]`.
- `synth_alpha` `state_rev`: `3` before login -> `4` after `login-a` -> `4`
  after restart `login-b`.
- Pre-login `progression.overflow`:
  `{"fields":{"side_extension":{"x":1}}}`. After `login-a`: identical. After
  restart `login-b`: identical. `side_extension_present_after_login_a = true`,
  `side_extension_present_after_restart_b = true`,
  `progression_overflow_document_retained = true`,
  `progression_overflow_preserved = true`.
- `progression.meta.present_keys` contained `side_extension` before login,
  after login, and after restart, with no pre-login key lost.
  `progression.meta_side_extension_preserved = true`.
- Login boundary commit removed no documents (`[]`); it added 11 runtime
  default progression documents and rewrote 6 named documents, but not
  `progression.overflow` (`doc_rev` unchanged, `23 -> 34` documents total).
- Structured evidence: `rehearsal-report.json` (`127282` bytes, schema
  `g4-migration-rehearsal-report-v1`) contains `overflow_preservation` and
  `restart_persistence.progression_overflow_preserved*` checks.

See `docs/operations/G4-MIGRATION-REHEARSAL.md` for the full run detail.

## Limitations

- Direct file-mode `State::save`/`load` round-trip is covered by unit tests;
  live verification used DB mode only.
- Unknown keys nested *inside* known typed sub-objects (for example inside
  `profile`, `activity`, `house`, etc.) are not captured by this change;
  `progression.overflow` only contains unknown top-level progression keys.
- The disposable live-verification database was dropped after checks; the
  report records the database name and cleanup result. The migration rehearsal
  database `tinsley_g4_rehearsal` is intentionally left in place for
  inspection.
- Unrelated concurrent working-tree changes (for example
  `crates/tinsley-server/src/idempotency.rs`, `main.rs`, blueprint files and
  migrations `0006_blueprint_read_models.sql`/`0007_mail_recipient_delivered_at_grant.sql`)
  were present during the runs and are not part of this fix. No commit or push
  was performed.

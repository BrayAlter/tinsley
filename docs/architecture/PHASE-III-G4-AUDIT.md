# Phase III G4 Independent Audit - Database-Mode Completeness

Status: independent source audit at G3 commit `ba1a406`, schema version 5.
This report records findings from reading source and live DB behavior; fixes
applied during G4 are tracked in the G4 engineering report.

## Verdict

The G3 commit path is real and gates success frames, but several integration
gaps were found:

- Read-only authenticated commands unconditionally invoked the full boundary
  commit, rewriting relational tables/documents and bumping `state_rev`.
- The asynchronous UDP location task read/wrote world state outside a
  task-local G3 session, causing silent world-default reads, unpersisted host
  updates and duplicate/unverified 21204/21205 subregion pushes.
- Commit/heartbeat failure paths cleared `session_lease` before connection
  close, so the post-loop release did not run and the lease remained active
  until expiry.
- Server never supplied `G3WriteOptions` operation metadata; operation
  idempotency existed only in store tests.
- Account mail timestamps were re-stamped and every named document's `doc_rev`
  incremented on every commit, even when unchanged.
- Admin mail live push is disabled in DB mode (relog required), and reward
  policy/economy configuration is loaded at session start (no live reload).

## Domain storage map (DB mode)

Envelope keys: `schema_version`, `progress`, `progression`, `achievements`,
`mail_state`, `roster`, `team`, `chars`, `wallet`, `documents` (11 helper keys).
Committed through `Store::commit_account_state` into relational tables:
`bag_items`, `wallets`, `characters`, `character_levels`, `unique_items`,
`account_roster`, `team_members`, `quest_states`, `quest_accepted`,
`quest_completions`, `account_claims`, `achievement_state`, `account_mail`,
plus upserts into `account_progress`, `wallet_legacy`, `team_state`,
`welcome_deliveries`, `accounts.next_motive_id/next_equip_id`. Named documents
store `progression.*` domains and 11 helper documents; unknown progression
keys go to `progression.overflow` and present-key metadata to
`progression.meta`.

Round-trip fidelity in store `parse_progression` / `load_account_state` is
sound including overflow, but runtime `progression::State` has no unknown-field
preservation: a login boundary commit after importing legacy state with
unknown keys can drop `progression.overflow` on the gateway side. This is a
known migration/rehearsal limitation to verify and document.

## Filesystem access audit

Guarded in DB mode (redirect to task-local cache or fail closed):
`progress.rs` load/save/atomic write; `progression.rs` state load/save/roster/
bag/write_atomic; `achievements.rs`; `affinity_quest.rs`; `story_letters.rs`;
gateway helpers for unlock_read, collect, interact, npc_interact, guide, world,
events/login days, newbie, acttask, mail_state, claimed_mails, roster, team/
gems, achievement sets, chars, wallet; `systems_extras.rs` roster read;
`welcome_mail.rs` entitlement/claim/ledger/list helpers; finalize journal;
`progression_net.rs` commit branch. Test-only writes in `systems_gacha.rs` and
`systems_store.rs` are under `#[cfg(test)]`. Operational writes (logs, dumps,
session registry, HTTP notify token) are not account save state.

Gap fixed in G4: UDP task world update path (`udp_log`, previously
`gateway.rs:9732-9764`) called `load_world_state`/`save_world_state` and
`queue_subregion_frame` outside any G3 session; DB mode now records bounded
pending UDP world updates and the next authenticated TCP command drains,
commits and emits post-commit frames; DB-mode queue helpers fail closed/bound.

## Response and commit ordering

Success paths emit frames after the boundary commit (central plus enter-map,
fin side/main task-action early branches). Unauthenticated refusals, pak-key
query, and side-case 1202 rejection frames are not gameplay success frames.
Deferred awards and `extra` pushes are accumulated before commit and written
only after it. Failure path releases the lease and closes without a success
frame.

Gap fixed in G4: failure paths previously left the DB lease unreleased until
expiry; now all heartbeat/verify/commit failure paths call the release macro
before closing. Gap fixed in G4: unchanged/read-only envelopes now skip commit
and revision bump; store updates only changed documents and preserves existing
`account_mail` timestamps on transitions.

## Handler/read-only observations

Central boundary commit was unconditional. Envelope-equality gating now
prevents no-op rewrites, including read-only commands. Some list operations
(`mail_list_action_paged`) intentionally update `delivered`; those are state
mutations and commit once. `account_mail` re-timestamping and unconditional
`doc_rev` increments were corrected in `tinsley-store/src/g3.rs`.

## Operation identity / idempotency

Server still does not pass operation metadata on ordinary commands;
`G3WriteOptions::default()` is used. Repeatable actions cannot be wrongly
deduplicated, but a lost TCP reply after a successful commit can cause a
client retry to re-execute a non-repeatable action. Store-level operation
replay/conflict tests pass; protocol-level operation-key wiring remains a
documented limitation for G4 unless added by the live concurrency workstream.

## Live concurrency/crash test gaps

G4 adds protocol tools (`g4-session`), live concurrency/crash harness and
read-only/mail timestamp tests. Full 910-task DB sweep and domain parity are
tracked separately in the G4 report.

## Prioritized recommendations and status

- P0-1 read-only full rewrite: fixed by envelope equality gate; add live test.
- P0-2 UDP world path: fixed by bounded pending update drain into session.
- P0-3 lease release on failure: fixed with release macro on all failure paths.
- P1-1 operation keys: open/documented limitation (store level covered).
- P1-2 unverified subregion push on keepalive: fixed in DB mode (queue/take
  fail closed; drain emits post-commit).
- P1-3 mail timestamp/doc_rev inflation: fixed in store projection updates.
- P1-4 missing DB-mode tests: read-only, UDP, lease release, timestamp tests
  added during G4; live harness tracked separately.
- P2-1 admin mail push login-only and session-init policy/economy reload:
  documented limitations.

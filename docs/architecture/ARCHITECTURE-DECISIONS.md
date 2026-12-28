# Phase II architecture decisions

Date: 2026-12-27
Branch: `feature/phase-ii-blueprint`
Baseline: `ab2392a` (verified code `7779935`, tag `pre-blueprint-verified-7779935`)
Status: Accepted for Phase II v1 unless a record states otherwise. Phase II was
accepted by the owner on 2026-12-28 after final real-client verification of
implementation commit `8a7bf93` (`docs/blueprint/PHASE-II-CLOSURE.md`). Superseding
decisions must be recorded by appending a new ADR rather than rewriting these.

Related documents: `docs/architecture/PHASE-II-AUDIT.md`,
`docs/architecture/PHASE-III-HANDOVER.md`, `docs/blueprint/API-CONTRACT.md`,
`docs/blueprint/PHASE-II-CHECKLIST.md`, `docs/blueprint/PHASE-II-CLOSURE.md`.

| ADR | Topic | Status |
| --- | --- | --- |
| ADR-001 | Independent Blueprint service lifecycle (port 8787, shared data directory) | Accepted |
| ADR-002 | File-based atomic Blueprint store instead of SQLite (JSONL audit log) | Accepted |
| ADR-003 | Offline-only direct save mutations in v1 with automatic checkpoints | Accepted |
| ADR-004 | Admin mail file protocol for real in-game delivery | Accepted |
| ADR-005 | Reward policy precedence, protected items and versioning | Accepted |
| ADR-006 | No fabricated metrics or features | Accepted |
| ADR-007 | Explicit capability reporting for unavailable moderation | Accepted |
| ADR-008 | Shared reward-policy crate boundary; server application deferred | Accepted |
| ADR-009 | Native Win32 telemetry and service control (final hardening) | Accepted |
| ADR-010 | Centralized read-only semantic metadata artifact | Accepted |
| ADR-011 | Canonical entity catalog and raw-record inspection layer | Accepted |
| ADR-012 | Shared canonical selector across Blueprint workflows | Accepted |
| ADR-013 | Welcome Mail immutable revisions and server-owned entitlement ledger | Accepted |
| ADR-014 | Mail pagination contract, idempotent repeat claim reply and mail state lock | Accepted |

## ADR-001: Independent Blueprint service lifecycle

Context: the verified gameplay path is `tinsley-server` at `7779935` (`a115068`), with the live
private server running that binary. The server has no admin HTTP surface (`http_dir.rs:37-55`), no
account store or authentication (`gateway.rs:4921-4927` accepts a client-supplied account id), no
session registry (session state is per-connection locals at `gateway.rs:3002-3029`), no metrics
endpoint, and all persistence is synchronous inside async request handling. Phase II needs an admin
UI/API with auth, RBAC, CSRF, audit, file writes and process status. The checklist requires an
independent crate and lifecycle (`docs/blueprint/PHASE-II-CHECKLIST.md:13`), and the API contract fixes
the backend at `crates/tinsley-blueprint` on `http://127.0.0.1:8787`
(`docs/blueprint/API-CONTRACT.md:3-5`).

Decision:
- Add `crates/tinsley-blueprint` as a workspace member with its own binary, default bind
  `127.0.0.1:8787`, its own configuration for data directory and port, health endpoint and graceful
  shutdown. It never binds 41000, 40000, 8080 or 18080 and never imports `tinsley-server` internals.
- Blueprint and the game server share only the data directory and documented file protocols: account
  save files (read-only except offline-gated edits), `data/checkpoints`, and
  `<data_dir>/blueprint/mail.json` (ADR-004). Optional server-to-Blueprint status uses a small status
  file or registry contract, not shared memory.
- Blueprint is responsible for its own process lifecycle. Game service start/stop/restart actions in
  Blueprint may only touch processes it owns or that are proven to be this repository's
  `tinsley-server` by executable path and configured port; it must not copy
  `deploy_private.py:41` `kill_port`, which terminates any listener on a port.
- Builds and releases are independent: Blueprint can be rebuilt or restarted without replacing the
  verified server binary. Deployment of server changes remains a separate, explicit workflow.

Consequences:
- Three processes can run at once (game server, recorder, Blueprint) and ports must be configured in
  one shared contract.
- Blueprint tests run on a temporary data directory and an alternate port, leaving live tester
  accounts untouched.
- Cross-process changes require explicit file contracts and versioning; there is no in-memory
  notification path in v1.
- A small amount of duplicated parsing exists (accounts and checkpoints) between Rust Blueprint and
  Python tooling; the manifest and file formats are the shared contract.

Alternatives considered:
- Embed admin routes in `tinsley-server`: rejected. It changes the verified binary, adds web/auth
  dependencies to the gameplay binary (`crates/tinsley-server/Cargo.toml` is deliberately minimal),
  puts admin endpoints beside unauthenticated protocol handlers, and needs invasive gateway changes
  before any UI work can start.
- Separate repository or separate service with RPC: rejected for v1. The workspace already contains
  the shared data formats and tests; a file contract on a shared directory is sufficient and keeps
  the operational footprint small.
- Use the in-game GM command (`progression_net.rs:2769`) as the admin channel: rejected. It is an
  unauthenticated chat command (`cmd 104`) reachable by any logged-in client.

## ADR-002: File-based atomic Blueprint store instead of SQLite

Context: Blueprint state is small (admins, sessions, policy and versions, economy profiles, mail
delivery history, audit entries, UI settings). Writes are human-driven: logins, mail sends, policy
edits, checkpoint actions, capability checks. A single Blueprint process owns its own store. The game
server already uses JSON files with atomic replacement (`progression.rs:1203` `write_atomic`,
`progression.rs:383` three-file `commit`) and the checkpoint tooling reads and writes JSON manifests
with SHA-256 (`tools/capture/checkpoint_manager.py:144-200`, `119-142`). Adding an embedded database
would introduce a second consistency model, migration duties and backup steps beside the existing
file tree. `docs/ROADMAP.md` mentions SQLite, but it describes an older Python server and does not
match the Rust codebase.

Decision:
- Store Blueprint state as versioned JSON files under the Blueprint data directory (default
  `<data_dir>/blueprint/`): `admins.json`, `sessions.json` (or in-memory sessions with a persisted
  secret key), `mail_deliveries.json`, `reward_policy.json`, `reward_policy_versions/<n>.json`,
  `economy_profiles.json`, `economy_active.json`, plus a `backups/` directory. Files fixed by the API
  contract keep those names: `mail.json`, `mail_deliveries.json`, `economy_active.json`,
  `catalog_enrichment.json`, `bootstrap-owner-password.txt`.
- Every write goes through one Blueprint-owned atomic helper modeled on `progression::write_atomic`:
  create parent, write unique temp file in the target directory, `sync_all`, rename over target, keep
  one `.bak` of the previous generation, best-effort parent sync. Writes are serialized by a
  process-wide async mutex keyed per file group; reads retry on transient Windows sharing errors and
  fall back to `.bak` only when the primary is invalid and the backup validates.
- Each stored file carries a `schema` integer. Loaders reject unknown future schemas and treat
  invalid files as errors surfaced in the API and audit, not as empty defaults.
- Audit history is append-only JSONL at `audit.jsonl` (one JSON object per line, with `id`, `ts_ms`,
  `actor`, `role`, `action`, `target`, `result`, `detail`, `correlation_id` per API contract). Lines
  are appended under the store mutex with an explicit flush policy, bounded rotation by size, and
  secret redaction before write. Exports and logs read from the same redaction filter.
- Rotate a timestamped full-store backup before schema changes or bulk operations; keep the last N
  backups.
- Revisit SQLite only when a concrete trigger is met: more than one Blueprint writer process,
  transactional multi-record updates that must be crash-consistent across entities, audit or history
  large enough that bounded tail reads or filtering need indexes (roughly tens of thousands of
  entries or slow list endpoints), concurrent admin write load causing lock contention, or a need for
  schema migrations across many tables. Migration then needs an export from JSON, a compatibility
  test against existing files, and a backup step; do not introduce it speculatively.

Consequences:
- State is inspectable, diffable and backed up with the same tooling as saves and checkpoints.
- Blueprint must implement its own atomic write, backup and locking discipline; it cannot rely on a
  database for those guarantees.
- Queries are in-memory scans over bounded files. This is adequate for a small admin team and a few
  hundred accounts; audit responses must stay bounded.
- Two storage idioms coexist (server save JSON, Blueprint store JSON), but they are separate files
  with separate owners, so no dual-write exists inside one transaction.

Alternatives considered:
- SQLite immediately: rejected for v1. Adds a dependency and migration surface, duplicates backup
  logic, and does not solve the real hazard, which is cross-process writes to server saves (handled
  by ADR-003).
- Store Blueprint state inside server save files or a single shared `state.json`: rejected. Would
  couple ownership, increase corruption blast radius, and create lock contention between processes.
- Put audit in the same JSON document as configuration: rejected. Appending audit would rewrite the
  whole document each time and a corrupt write would take configuration down with it. JSONL separates
  the append-heavy log from small configuration files.

## ADR-003: Offline-only direct save mutations in v1 with automatic checkpoints

Context: every connected gateway session keeps `pstate`, `items`, `roster`, `task_state`, `ach` and
map state in local variables (`gateway.rs:3002-3029`) and writes them back on mutation, often as
separate `State::save`, `save_bag` and `save_roster_file` calls (`gateway.rs:1532-1538`, `1830-1836`,
`1986-1994`, `2235-2241`, `7355-7370`). There is no lock, no account-to-session registry, and
`progression_net::commit` explicitly disclaims overlapping-session safety (`progression_net.rs:376-382`).
A direct file edit while a session is connected can be overwritten by stale in-memory state, or can
make commit rollback compare against unexpected bytes. `checkpoint_manager.py` does not check whether
the gateway is running before create/restore (`cmd_create` 144-200, `install_files` 246-295).

Decision:
- v1 Developer Mode operations that write server account files (item/currency/level adjustments,
  mail state edits if offered, checkpoint restore/clone into an account) require all of:
  1. Role `owner` or `admin`, Developer Mode enabled in the session with password re-entry.
  2. Explicit confirm token matching the API contract verb and an operator reason.
  3. Target account not on the protected list. Protected means any of: exact `tester1` to `tester4`
     (existing tool rule), or names containing `pre_blueprint`, `tester5`, `protected` (API contract
     rule). Protected checkpoints can never be restored or cloned destructively and are never deleted
     by Blueprint.
  4. Gateway offline proof: no listener on any configured gateway port (internal and advertised),
     and no process proven to be a repository `tinsley-server` running a gateway role. Blueprint
     re-checks immediately before the first byte is replaced and stores the probe result in the
     audit entry.
  5. No pending task journal for the account (`txn_<account>_finalize.json` absent, same rule as
     `checkpoint_manager.py:152-155`).
  6. Automatic pre-write checkpoint of the full account file set using manifest schema v1, including
     SHA-256 verification and a `before-edit` provenance note. If checkpoint creation or validation
     fails, the mutation is refused.
- Writes use per-file atomic replacement with rollback backups (reusing the `_rollback` pattern in
  `checkpoint_manager.py:246-295`), verify written bytes parse and match, and snapshot the previous
  files. A failure restores the backup and reports the error; audit records both the attempt and the
  rollback.
- In-game reward delivery for players uses the mail protocol (ADR-004), not direct save edits, so the
  normal login/claim path pays rewards. Direct edits are for test/developer scenarios, never claimed
  as live-ops.
- v1 does not attempt live mutation, hot reload, session locking or push notification of edits.

Consequences:
- Applying a direct edit requires stopping the game gateway first; blocking a running gateway even
  with zero players is accepted as the safe default.
- Residual risk: a time-of-check/time-of-use window exists between the port probe and file replace.
  Mitigations are re-checking just before commit, process path checks, audit logging and the fact
  that Blueprint normally owns service control. Document this in the UI confirmation.
- Checkpoints before each edit grow disk usage; retention and naming (`auto_<account>_before_<op>_<ts>`)
  must be bounded and listed in Archive.
- A gateway running on an unknown port not in Blueprint's configuration would not be detected. The
  configured port set must be one shared contract used by deploy, Blueprint and recorder tooling.

Alternatives considered:
- Live edits with an account lock/file reload protocol: rejected for v1. It requires server changes
  (session registry, lock protocol, reload semantics) and a full protocol regression sweep, and the
  server currently has no such mechanism.
- Wait for server-side admin API before allowing any direct edit: rejected as the only option because
  offline developer operations are needed for Blueprint P1 and are safe with the controls above.
- Edit only via checkpoints (restore whole account) and never field-level edits: safer but too
  limited for Developer Mode diagnostics; retain checkpoints as the automatic guard rather than the
  only tool.

## ADR-004: Admin mail file protocol for real in-game delivery

Context: mail today comes from a static list `mailbox()` (`gateway.rs:9638-9653`) with ids 1-7, is
listed by `CMD_CS_MAIL_GET_LIST` 20600 and claimed by `20604/20610` (`gateway.rs:6069-6130`). Claim
state lives in `mail_<account>.json` (`MailState {claimed, deleted, delivered}`, `gateway.rs:1841-1880`)
with a legacy fallback file `progress_<account>_mails.json` (9664-9681). Red-point checks
`mail_has_claimable` and `mail_unclaimed_ids` (`gateway.rs:1890-1910`) also read that state. There is
no way to inject mail from outside the process. The API contract defines an admin mail file shared
between Blueprint and the game server and fixes its basic shape (`docs/blueprint/API-CONTRACT.md:100-120`).

Decision:
- Blueprint writes `<data_dir>/blueprint/mail.json` atomically with schema:
  `{schema:1, next_id:1000, mails:[{mail_id, account:"<name>"|"*", subject, body, sender,
  attachments:[{item_id,count}], created_at_ms, expires_at_ms|null, created_by, batch_id}]}`.
  `mail_id` allocation starts at 1000 and never reuses ids. Blueprint is the only writer of this file.
- The game server gains a small read-only module that loads the file on demand for mail list/read/claim
  flows. Validation: schema 1; ignore or quarantine malformed entries with a warning; ignore ids below
  1000 (reserved for the static mailbox); recipient matches the account or is `*`; expired entries
  (`expires_at_ms` <= now) are hidden; attachments must reference real item ids from
  `progression.json`, with positive counts and a sane upper bound.
- Static mailbox ids 1-7 remain unchanged and keep precedence. Admin mail merges into the list reply
  and read reply with the same message shape. Claim uses the existing `claim_mail_items` payment path
  and the existing claim ledger, extending `MailState.claimed`/`deleted` to admin ids. Claim-once is
  the ledger entry, so a repeated claim request returns no second grant.
- `delivered` tracking and red points include admin mail: `mail_has_claimable` and
  `mail_unclaimed_ids` must consider both sources, and new admin mail should produce the existing
  red-point update frames when it first becomes visible.
- No session push in v1. Mail appears on the next 20600 list request or relog; if verification shows
  the client expects a push, a follow-up may send `SC_MAIL_ADD_DEL` (20612) at login for newly
  visible admin mail.
- Blueprint persists delivery history and batch metadata in `<blueprint_data>/mail_deliveries.json`.
  Claim status shown in Blueprint is derived by reading the per-account `mail_<account>.json` files
  (contract lines 117-120), and missing files are shown as unclaimed or absent, never invented.
- Rewards from attachments route through the existing reward pipeline. Quantity policy (ADR-005)
  applies only if the server explicitly applies policy in a later phase; v1 mail grants authored
  counts.
- The file protocol is versioned by `schema`. Unknown schema versions are ignored by the server with
  a warning and reported by Blueprint preflight; Blueprint refuses to write a schema the configured
  server does not support.

Consequences:
- Real in-game delivery without touching running sessions or save files, claim-once preserved.
- The server must be updated and tested before mail send is marked `implemented` in capabilities.
  Until that change lands, Blueprint may store drafts/previews but must report delivery unavailable.
- A Blueprint mail send while the game is running is safe for the mail file (single writer), while
  claim writes happen in the server's per-account state as before.
- Testing needs temp data directories with both static mailbox and admin entries, including expiry,
  `*`, invalid item ids, duplicate claims and legacy fallback files.

Alternatives considered:
- Blueprint writes directly into `mail_<account>.json` or `progress_<account>`: rejected. It bypasses
  claim validation, races live sessions and breaks the red-point logic.
- New admin command packet on the game protocol: rejected for v1. Requires protocol design,
  authentication and client support; the file is simpler and matches the contract.
- Push-only via GM chat command: rejected. Not an admin channel, not durable, not audited.
- Shared SQLite table: rejected by ADR-002 and would still need server reader changes.

## ADR-005: Reward policy precedence, protected items and versioning

Context: `progression::grant_items` (`progression.rs:1800`) is the single routing point for item,
currency, character, motive, equipment and team-exp rewards, called from task completion, task
server actions, drops, collection, mail, achievements, store, gacha, activities, world systems and
GM commands (audit section 4). Reward sources are integer `reason` values passed at each call site
(1, 2, 3, 4, 9, 10, 12, 13, 16, 18, 19, 23, 32, 39, 65, 97, 98, 112, 121, 138). Gacha probabilities come
from `data/gacha_rules.json` (`systems_gacha.rs:80-92`) and drop selection from `drops.json`, neither
of which passes through policy. There is no policy file or multiplier code at the baseline. The API
contract fixes the policy shape and precedence intent (`docs/blueprint/API-CONTRACT.md:122-140`).

Decision:

Policy model (Blueprint stores and evaluates; shared pure crate per ADR-008):
- `version` is a monotonically increasing integer, `updated_at_ms`, global multipliers
  (`item_multiplier`, `currency_multiplier`, `exp_multiplier`), category multipliers keyed by item
  category, and per-source entries keyed by a canonical source name with optional multiplier,
  `additions`, `removals` and `replacements`. `protected_item_ids` is a list. `limits.max_multiplier`
  defaults to 10000.

Deterministic evaluation order for one reward list from a named source and category:
1. Start from the authored base list, preserving order; aggregate duplicate ids for arithmetic but
   keep deterministic output order (sorted by item id for final output).
2. Apply the global multiplier by class: `item_multiplier` to ordinary stack items, `currency_multiplier`
   to UseType 9 currency items, `exp_multiplier` to UseType 10 team-exp items. Skip protected items.
3. Apply category multiplier over the global result as an override, not a compound: effective
   multiplier becomes the category multiplier for matching items (the default contract behaviour is
   non-stacking). A future explicit stacking flag may compound, but v1 defaults to override.
4. Apply the source override multiplier, which replaces the effective multiplier for that source if
   present.
5. Apply additions (added after scaling, in listed order), removals (by item id) and replacements
   (`from_item_id -> to_item_id`, count) in that order.
6. Aggregate final counts by item id, saturating at u32 max, dropping zero counts. Return the
   step-by-step per-item breakdown (`original_count`, `final_count`, `protected`, `action`,
   `effective_multiplier`) plus warnings.

Protected items:
- Never multiplied by any multiplier and never removed or replaced away. Protected is the union of:
  default progression-critical item ids derived from UseType 6 (characters), 7 (motives), 13
  (equipment), plus explicit `protected_item_ids`. Currency (UseType 9) and team exp (UseType 10) are
  never removable or replaceable and are scaled only by their dedicated currency/exp multipliers.
  Explicit protected ids override multipliers for any class, including currency and exp.
- Policy validation rejects removals or replacement sources naming a protected item;
  additions and replacement targets must exist in the item table and be non-negative. Replacement
  output retains the authored item's count unless the replacement entry specifies `count`.
- Multipliers are finite non-negative numbers clamped to `limits.max_multiplier`; counts use integer
  arithmetic with floor rounding (no floating-point accumulation drift). Preview and apply must use
  the same function.

Scope and safety:
- Policy changes reward quantities only. They never alter drop selection, drop probability, gacha
  weights, pity counters or the authored reward table. Gacha rules remain in `data/gacha_rules.json`.
- Source names map to server grant `reason` integers through one explicit table owned by the shared
  crate. Unknown reasons use global/category rules only and produce a warning; no policy is silently
  attached to an unmapped source.
- In v1 Blueprint evaluates and previews policy and persists versions. The game server does not call
  policy unless an explicit server integration work package is completed, tested and enabled; until
  then Blueprint and its API must label policy as preview-only and must not claim live economic
  effects.
- Server integration (later) is one call around the authored reward list before `grant_items`, using
  the shared crate. It must never run inside gacha weight selection or drop-table selection.

Versioning:
- `GET /api/rewards/policy` returns the active version. `PUT` validates, writes a new immutable
  snapshot `reward_policy_versions/<version>.json`, updates the active pointer atomically and
  appends an audit entry with reason. `reset` creates a new identity version and does not delete
  history. Versions are never edited or deleted by normal operations.
- Previews and mail/store actions record `policy_version` where relevant. Policy changes never
  retroactively pay, remove or reprice rewards already granted or claimed.
- Capability and UI show whether the server is applying the active version (`applied: false` in v1).

Consequences:
- Previews are reproducible byte-for-byte for a given policy version, base list and source.
- Progression-critical rewards cannot be inflated or removed by a misconfigured multiplier.
- The contract's multiplier and preview fields are implemented in Blueprint while live gameplay
  rewards remain unchanged in v1.
- Category and source names must be normalized and shared with the UI; invalid policies fail
  validation rather than being partially applied.

Alternatives considered:
- Multiply inside `grant_items` immediately: rejected for v1. It changes the verified gameplay binary
  before the policy UX and versioning are validated, and would affect every call site at once.
- Let Blueprint rewrite `drops.json` or `gacha_rules.json`: rejected. Mutating authored data
  tables per policy would change drop/gacha behaviour, is hard to audit, and violates the "no
  probability changes" rule.
- Compound global and category multipliers: rejected as default because it makes precedence hard to
  reason about and differs from the contract's override wording; stacking can be added explicitly.

## ADR-006: No fabricated metrics or features

Context: the server exposes no metrics or status HTTP endpoint. `http_dir.rs` serves only directory
and resource routes. Online state is not tracked (no account-to-session map; only `SESSION` counter
and `UDP_SESS` keyed by connection id). CPU, memory and uptime are not measured. The API contract
already models nullable overview fields and an `availability` object
(`docs/blueprint/API-CONTRACT.md:50-61`) and explicitly says missing saves and assets are reported as
absent, not fabricated (lines 78, 91-93).

Decision:
- Every overview, monitor and detail field reports its real source and freshness, or is `null` with
  an availability flag/reason. No random values, no demo rows, no synthetic "healthy" defaults, no
  placeholder icons or invented item names.
- Field rules:
  - `online_players`: only from a real source (server session registry or status file after WP-0.6).
    Until then `null`, `online_source` states why, `availability.online_players=false`.
  - `registered_accounts`: count distinct accounts from parsed `prog_<account>.json` /
    `progress_<account>.json` index; parse errors are counted and surfaced, not hidden.
  - `cpu_percent` / `memory_mb`: read from OS process APIs for identified server/recorder PIDs and
    labeled `source: "os_process"`; if no owned PID is found, `null` with availability false.
  - `uptime`: Blueprint from its own start time; gateway uptime only when an owned process start time
    is known. Otherwise null.
  - `last_backup`: newest validated checkpoint manifest; null when none exists or manifests are
    unreadable.
  - `recorder`: port/capture-file/log checks with the exact probe result shown; missing capture
    directory is reported, not replaced with zeros.
  - `dataset`: real file count and task count from `data/tasks.json`; parse failures reported.
  - Build info: actual commit, branch, binary SHA-256, verified tag read from repository/binary files;
    unknown values are null, never guessed.
- Logs and diagnostic bundles are bounded tails with redaction; truncated responses say
  `truncated: true` and the total, and never include raw saves, password hashes, session tokens or
  private workstation paths.
- The catalog renders an explicit fallback tile when an icon asset is missing and records the missing
  mapping in provenance; enrichment data is merged only when present, with per-item provenance.
- Frontend controls are generated from `/api/capabilities`; unsupported or unavailable actions are
  disabled or hidden with the reported reason, not wired to fake success.

Consequences:
- Some overview cards are empty or null in v1, which is the correct representation until the
  underlying source exists.
- Blueprint needs small, testable read models for accounts, checkpoints, datasets and OS processes.
- Tests should assert that unavailable fields stay null and that capability/status responses never
  claim a feature without a backing source.

Alternatives considered:
- Seed demo data for visual completeness: rejected. It would mislead operators about server state
  and contradicts the evidence rules used by the rest of the repository.
- Default zeros for missing numbers: rejected. Zero is a real value (for example zero online players)
  and indistinguishable from "unknown".
- Infer online players from recent save mtime: rejected. Save mtime changes on offline developer
  edits and is not a connection signal.

## ADR-007: Explicit capability reporting for unavailable moderation

Context: the only moderation-like ability today is the in-game GM chat command
(`progression_net.rs:2769`), available to any logged-in account, and mail comes from a static list.
There is no account store, password reset, kick/ban channel or session registry
(`gateway.rs:4921-4927`; audit section 5). The checklist explicitly requires unavailable gateway
capabilities to be exposed through `/api/capabilities` as unavailable rather than faked
(`docs/blueprint/PHASE-II-CHECKLIST.md:61-62`), and the API contract lists reward delivery via Sparrow
Post as the only supported moderation action in v1 while account creation, password reset, kick, ban
and unban stay unavailable (`docs/blueprint/API-CONTRACT.md:79-81`).

Decision:
- `/api/capabilities` is the single source of truth, returning features with id, label, status in
  `implemented | partial | unavailable | evidence_blocked`, and a note. Status is derived from
  compiled-in feature flags plus runtime checks where appropriate, not hand-edited per page.
- v1 statuses:
  - Reward delivery via mail: `partial` until the server mail reader (ADR-004) is implemented and
    tested, then `implemented`.
  - Account creation, password reset, kick, ban, unban: `unavailable`, note that the gateway has no
    account store, authentication or session/connection registry and that no server-side moderation
    channel exists.
  - Build deployment/rollback: `unavailable` in v1 with `deployment_supported: false`, as the API
    contract requires (lines 204-206); P2 workflow may change this only after implementation.
  - Direct state mutation: `partial`/`implemented` only for the offline-gated Developer Mode
    operations actually wired and tested.
  - Economy profiles: `partial`; only fields the server actually applies at startup are reported as
    applied, all others are listed in `unsupported_fields`.
  - Reward policy: `partial`; preview and versioning implemented, server application explicitly
    reported as not applied.
- The UI derives buttons and menu items from capabilities. Unavailable moderation actions have no
  route that performs a fake action; if an endpoint is retained for API stability it returns an error
  with code `unavailable` and a 501/409 status, never success. Audit records any attempt to call an
  unavailable action if authentication succeeded.
- A capability may flip to `implemented` only with a test in the repository that proves the effect
  against the real interface (for example a temp-data-dir server mail claim test, not a mock).

Consequences:
- The v1 Blueprint is honestly limited to mail-based reward delivery and offline developer
  operations; kick/ban/account management wait for server work.
- No hidden reliance on GM chat commands; that command remains an in-game dev tool outside Blueprint.
- Operators see exactly what is missing and why, which reduces false expectations during QA.

Alternatives considered:
- Fake kick/ban by editing save files or dropping connections: rejected. It would not disconnect an
  active session reliably, could corrupt state, and misrepresents the action.
- Expose the GM chat command through Blueprint: rejected. It is unauthenticated within the game
  protocol and not a durable admin channel.
- Hide unavailable items entirely: rejected. The checklist and contract require explicit reporting so
  the absence is documented in the product and in QA.

## ADR-008: Shared reward-policy crate boundary, server application deferred

Context: `progression::grant_items` is the single grant routing point
(`progression.rs:1800-1900`) but reward source semantics live as integer reasons scattered across
call sites (`gateway.rs:1517-1650`, `1814-1835`, `1913-2020`, `2216-2245`, `7329-7370`;
`progression_net.rs`; `systems_world.rs`; `systems_store.rs`; `systems_gacha.rs`). Blueprint needs
policy validation and preview (ADR-005) now. Duplicating evaluation rules in Blueprint and later in
the server would drift and break preview fidelity.

Decision:
- Create a pure library crate (proposed name `crates/tinsley-reward-policy`) in the workspace with
  serde types for policy, protected items, preview input and output; validation; deterministic
  evaluation per ADR-005; version snapshot helpers; unit and golden-vector tests. No filesystem, no
  network, no Tokio, no server module imports.
- Blueprint depends on it for policy CRUD validation, preview and the `/api/rewards/preview` response.
- The server does not depend on it in v1. When server application is scheduled, it adopts the same
  crate at one call boundary (around the authored reward list before `grant_items`, with the
  reason-to-source map in the crate), behind an explicit configuration switch and a full protocol
  test sweep. Gacha weight selection and drop-table selection never call it.
- Until that server change is merged and verified, Blueprint labels the active policy as preview-only
  and the capability report says application is not active (ADR-007).

Consequences:
- One executable definition of precedence, rounding, protected items and versioning; preview matches
  any future server application by construction.
- No change to the verified server binary or `Cargo.toml` dependencies in v1.
- The reason-to-source mapping must be reviewed against every grant call site before server adoption;
  the crate should carry the mapping as data with a test that enumerates known reasons.
- The crate is optional for building the server until adoption; workspace tests cover it
  independently.

Alternatives considered:
- Implement policy directly in Blueprint only: rejected. Preview could not be trusted to match a
  future server implementation, and policy edits would need a rewrite later.
- Implement policy inside `tinsley-server` now: rejected. It touches the verified gameplay path before
  the admin UX and versioning are validated, and it is not needed for Blueprint P1 preview.
- Define only a JSON schema in docs without code: rejected. Determinism, rounding and protected-item
  guarantees need executable tests.


## ADR-009: Native Win32 telemetry and service control (final hardening)

Context: recurring visible console windows were traced to Blueprint's monitoring and
service-control paths spawning `powershell.exe`, `netstat.exe`, `taskkill.exe` and `git`
without creation flags on a 5 s cache / 15 s sampler / UI-poll cadence; a detached QA
process kept spawning them after Hermes restarted. Hiding windows alone would not remove
the overhead or the extra processes.

Decision:
- Implement process, port, host and termination probes natively in
  `crates/tinsley-blueprint/src/winprobe.rs` using `windows-sys` and documented Win32 APIs.
- Keep subprocess use only for `git` build metadata and owned service children, all with
  `CREATE_NO_WINDOW`, bounded waits and controlled concurrency. Terminate handles request
  `SYNCHRONIZE` as well as terminate/query rights so waits are truthful.
- Probe the four service endpoints concurrently under bounded timeouts; expose sampler
  cancellation via a shutdown watch channel and guard single-worker startup.
- Verify ownership by exact configured executable path plus tracked creation time; only
  Blueprint children in the isolated environment are cleaned up on shutdown.

Consequences:
- No recurring console windows or shell subprocesses during monitoring; offline
  overview/status/services latency falls from ~1.5–1.8 s to ~0.4–0.5 s.
- Unit/integration tests cover native probes, service refusal paths and sampler lifecycle;
  runtime evidence is recorded in `docs/blueprint/FINAL-HARDENING-AND-ACCEPTANCE.md`.
- Service control remains Windows-native; non-Windows builds keep the safe stub behavior.

## ADR-010: Centralized read-only semantic metadata artifact

Context: Blueprint exposed raw task, step, money-type and map identifiers, forcing
administrators to memorize server internals. Resolving labels ad hoc in each component
would drift and risk fabricating mappings.

Decision:
- Generate one deterministic schema-1 artifact (`data/blueprint/metadata.json`) offline
  from local authored tables and `c_en` localization, recording source file/rows/sha256
  and coverage; missing values stay null.
- Load it read-only once in the backend (`metadata.rs`); resolve quests, objectives,
  currencies, maps and terminology centrally (`semantic.rs`) for all APIs and UI modules.
- Keep authored `tasks.json`/`map_teams.json` names as secondary fallback and retain
  explicit technical-ID fallbacks wherever authored text is absent.
- Commit `metadata.json` explicitly like `catalog_enrichment.json` (no artwork; raw tables
  and asset bytes stay gitignored/local-only).

Consequences:
- Administrative Mode speaks resolved game terminology while Developer Mode/technical
  labels retain IDs; completed quests are classified from finished/completed lists, not
  mistaken for active.
- Coverage is measurable (661/910 quest names, 3,516/5,940 step objectives, 9/14 currency
  names, 12/186 map names) and remaining gaps are explicit rather than guessed.

## ADR-011: Canonical entity catalog and raw-record inspection layer

Context: the Phase II catalog exposed 3,511 heterogeneous raw item and character records;
duplicate variants, equipment pieces and set records made search, artwork and Sparrow Post
attachment selection ambiguous.

Decision:
- Generate a deterministic schema-1 canonical artifact `data/blueprint/entities.json`
  (1,922 canonical entities from 3,511 raw records; 9 unresolved raw records retained),
  with explicit provenance and corrections.
- Keep raw-record inspection behind an authenticated read-only API; do not discard the
  raw catalog records that drive legitimate variant selection.

Consequences:
- Unified search and attachment validation can reference stable canonical ids while
  technical raw ids remain inspectable. Regeneration is checked by
  `tools/blueprint/check_catalog_drift.py`; no artwork is included in the committed
  artifact. See `FINAL-OWNER-ACCEPTANCE-CORRECTIONS.md`.

## ADR-012: Shared canonical selector across Blueprint workflows

Context: Catalog, Sparrow Post, Welcome Mail, Rewards & Economy, Developer Mode and the
Implements Set Explorer each had separate attachment or item browsers, with drifting
validation and presentation.

Decision:
- Use one shared React/TS `EntitySelector` component with server-side canonical search,
  category/rarity filters, continued scrolling, set resolution and explicit validation
  against the canonical catalog and reward rules.
- Keep Set Explorer handoff and full-set selection inside the same selector workflow.

Consequences:
- Approved Gilded Workshop presentation and continued-scroll behavior are shared; the
  Rewards & Economy / Developer picker consolidation remains a documented Phase III
  UI debt item. Browser and real-client acceptance are recorded in
  `FINAL-CLAIM-STATE-CORRECTION.md` and `PHASE-II-CLOSURE.md`.

## ADR-013: Welcome Mail immutable revisions and server-owned entitlement ledger

Context: new-account onboarding mail must not duplicate on relog, must not retroactively
grant old broadcasts, and editing a template must not change already delivered mail.

Decision:
- Blueprint stores enabled/active template revisions in
  `blueprint/welcome_mail.json`; server reads the active template at registration.
- The server owns `blueprint/welcome_deliveries.json`, an entitlement ledger keyed by
  `welcome:<account>` and a full immutable snapshot of sender, subject, body and
  attachments with `claimed_at_ms`. Delivery creation is serialized by a process-wide lock.
- Claim-once remains in per-account `mail_<account>.json`; claims update the ledger entry.

Consequences:
- Relog and restart cannot duplicate Welcome Mail or mutate delivered snapshots. There is
  no cross-file transaction tying template activation, entitlement and mailbox; that is
  explicitly deferred to Phase III persistence work in `PHASE-III-HANDOVER.md`.

## ADR-014: Mail pagination contract, idempotent repeat claim reply and mail state lock

Context: the stock client sends `20600` paged requests and appends full-list
`20601 count=-1` responses to `MailList`; answering paged requests with the full list
created duplicate entries whose stale unclaimed copies resurfaced after live `20612`
updates. Repeat claims returned official `3900`, which the stock client's generic error
branch turns into an inventory-space toast.

Decision:
- `20600/20601` follow the official pagination semantics: `count < 0` full sync;
  `count >= 0` returns at most `count` mails with id below `from_mail_id`, descending,
  including a valid positive empty page that sets `IsGetAllOldMails`.
- An available already-claimed `20604` is classified as `3900` internally but answered
  with idempotent success result `0`, no reward frames, and persisted claim flags; missing
  mail stays `3901`, other codes unchanged. `claim_mail_items` retains claim-once protection.
- A process-wide `mail_state_lock()` serializes list, read, claim, delete, delete-all-read,
  claim-all and live push building for per-account `mail_<account>.json`.

Consequences:
- Duplicate client entries, stale claimed state and the misleading inventory toast are
  prevented without client changes, forced relog or weakened duplicate-grant protection.
- This is a client-visible protocol contract documented in `docs/PROTOCOL.md`; real-client
  acceptance and capture evidence are recorded in `FINAL-CLAIM-STATE-CORRECTION.md` and
  `FINAL-ACCEPTANCE-RECORD.md`.

# Phase III target architecture

Status: Phase III-A planning deliverable, owner-direction aligned. No production architecture
changes, crate creation, dependency installation, database provisioning or deployment are
included.

Baseline: branch `feature/phase-iii-persistence`, commit
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`, accepted source tree
`0771f1d1cb78bc445339fc9c91ebaea271e1e058`. Historical mapping: accepted `8a7bf93` ->
`cb86fa49b35c161b0aa53820e2fb37bc5e1a9cf4`; closure `94cfa45` ->
`d90046037dcef90b8165e6eac7cbecb1a2a528c0`; docs `b038605` ->
`1e0cbcbbb1aa1f57ced9f7f15891603c14dbb10f`.

Labels: `[Verified]` read from baseline source/docs; `[Proposal]` recommended design, not
implemented or accepted; `[Assumption]` planning condition; `[Unresolved]` owner or future
decision.

## 1. Approved direction and boundaries

`[Verified]` The owner-approved direction for this planning phase is:

- Tinsley is an independent, open-source, self-hosted private server platform.
- Long-term design target: 100 to 500 concurrent players per server installation. This is a
  design target, not a verified capacity claim.
- Target architecture is a modular monolith using Rust and Tokio, PostgreSQL and SQLx, shared
  domain/persistence layers where appropriate, independent game server and Blueprint
  processes, server-local account ownership, extensible registration and authentication APIs,
  and Local, Private and Public deployment modes.
- No microservices, Kubernetes, Redis or distributed infrastructure without a demonstrated
  requirement.
- Future compatibility boundaries: Tinsley (core game server), Blueprint (administration
  suite), Tinsley Launcher (server selection/access/local play/installation) and Tinsley
  Directory (optional centralized public server discovery). Each installation owns its own
  accounts, credentials, characters, inventory and progression. Registration may be provided
  through Blueprint, a website, Discord bot integration, invitation codes or another authorized
  API consumer. Centralized discovery must never become a mandatory centralized
  authentication or gameplay dependency. Launcher and Directory implementation are out of
  current scope; only compatible boundaries are planned here.

`[Verified]` Current baseline is a multi-crate Rust workspace with a file-backed game server
and Blueprint (`PHASE-III-ARCHITECTURE-AUDIT.md`). The architecture audit and handover record
blocking correctness gaps: no account ownership or authentication, no single data-directory
owner, no cross-file transaction across multi-file mutations, no per-account writer gate,
Blueprint direct save edits and archive restores behind a TCP port probe, and silent
default-on-corrupt loaders.

## 2. Target architecture

```
                           +--------------------------------------+
                           |      PostgreSQL database             |
                           | schemas: game | admin | access | ops |
                           |  SQLx migrations, roles, views       |
                           +----------------+---------------------+
                                            |
        +-----------------------------------+-----------------------------------+
        |                                   |                                   |
        v                                   v                                   v
+----------------------------+   +----------------------------+   +----------------------------+
| tinsley-server             |   | tinsley-blueprint          |   | tinsley-tools              |
| Rust/Tokio modular monolith|   | Rust/Axum admin API + SPA  |   | CLI: migrate/verify/       |
| - HTTP directory/resource  |   | - admin auth, RBAC, audit  |   | backup/checkpoint/replay   |
| - game gateway TCP/UDP     |   | - authoring transactions   |   | - operator commands        |
| - session ownership leases |   | - read-only game views     |   |                            |
| - gameplay transaction     |   | - server admin commands    |   |                            |
|   commands via tinsley-store|  | - DB health / backup ops   |   |                            |
+-------------+--------------+   +-------------+--------------+   +-------------+--------------+
              |                                |                                |
              +----------------------+---------+--------------------------------+
                                     |
                               tinsley-store (proposed)
                     typed rows, command functions, transactions,
                     migrations, views/read models, no server/blueprint imports
```

`[Proposal]` The deployment remains one game server process, one Blueprint process, one
PostgreSQL database, an optional recorder process (no database connection by default), and
operator/tooling CLI processes. No service mesh, broker, cache cluster or distributed
transaction is introduced.

### 2.1 Design principles

1. `[Proposal]` PostgreSQL is the single system of record for all mutable player and
   administrative state in database mode. Files are not a second authority in database mode.
2. `[Proposal]` Static authored datasets, localization, generated catalog metadata and assets
   remain read-only files loaded at startup or served by Blueprint. They are content, not
   mutable database state.
3. `[Proposal]` Both binaries depend on one shared persistence crate (`tinsley-store`, name
   illustrative) that owns migrations, typed rows, SQL, command transactions and read models.
   They do not import each other's internal modules (preserves ADR-001).
4. `[Proposal]` One writer per account is enforced by a database row lock on the account row
   plus a session lease and `state_rev` fencing token. A transaction is short, touches one
   account where possible, and never holds a database connection across client frame writes or
   network I/O.
5. `[Proposal]` Commands are the unit of atomicity: account registration plus Welcome
   entitlement, mail claim plus rewards, task finalization plus successor/reward updates,
   achievement claim, store/gacha/equipment mutation, and Blueprint admin mutation each have
   one transaction command owned by `tinsley-store`.
6. `[Proposal]` Protocol encoding and frame ordering remain in the game server. A transaction
   commits before any state-dependent frame or reply is sent; frame lists are rendered from
   committed state using the existing `extra` -> reply -> `post_reply` order.
7. `[Proposal]` Fail closed on unknown schema versions, corrupt documents and database
   unavailability. Do not silently fall back to default saves or dual-write files in database
   mode.
8. `[Proposal]` Local, Private and Public modes are configuration, security and operations
   profiles of the same modular monolith, not separate architectures.

## 3. Crate and module boundaries

### 3.1 Proposed workspace shape

```
crates/
  tinsley-server/
    src/main.rs              startup, dataset validation, task spawn
    src/config.rs            environment and deployment mode
    src/storage.rs           [Proposal] file-mode storage seam during transition
    src/tables.rs            [Proposal] read-only dataset caches and loaders
    src/mail.rs              [Proposal] mail domain and claim command boundary
    src/side_store.rs        [Proposal] side-file domain stores
    src/task_txn.rs          [Proposal] finalization/recovery seam for file transition
    src/session_state.rs     [Proposal] per-connection state struct and commit helpers
    src/gateway.rs           socket, handshake, framing, dispatch loop, handler delegates
    src/handlers/            [Proposal] command handlers grouped by domain
    src/progression.rs       State schema and pure domain rules
    ... existing domain modules ...
  tinsley-store/             [Proposal] SQLx persistence crate, migrations and command API
  tinsley-policy/            exists, pure reward-policy model/evaluator
  tinsley-gate-proto/        [Proposal] pure frame codec/handshake/field codec, no workspace deps
  tinsley-account-files/     [Proposal, optional] shared file naming/discovery for file mode
  tinsley-blueprint/         admin API/UI, shared tinsley-store client
  tinsley-tools/             CLI and replay/probe tools
```

Dependency rules `[Proposal]`:

- **D1** `tinsley-gate-proto` depends on no workspace crate; domain-aware message builders stay
  in `tinsley-server`.
- **D2** `tinsley-store` depends on no server or Blueprint module; it owns schema types, SQL,
  migrations and command functions.
- **D3** `tinsley-server` and `tinsley-blueprint` depend on `tinsley-store` and `tinsley-policy`
  as needed; they never import each other's modules.
- **D4** Only storage/command modules call database or file-write APIs. Handlers compute
  domain changes and frame plans; they do not write files or SQL directly.
- **D5** `gateway.rs` is the only module that owns the game socket; `http_dir.rs` remains the
  only game-server Axum router. Blueprint owns its loopback admin API.
- **D6** Every process-global mutable map has one mutex/accessor per concern; no new global
  state is introduced by refactoring. Database row locks replace the global mail and Welcome
  ledger locks in database mode.
- **D7** `tinsley-gate-proto` and `tinsley-account-files` are introduced only when a second
  consumer needs them (tools/recorder protocol, Blueprint file-mode discovery); internal server
  helpers stay in-crate.

### 3.2 Why these boundaries

- `[Proposal]` `tinsley-store` is shared because both game server and Blueprint need
  transaction commands, while Blueprint must stay independently startable and must not import
  server internals. It also gives `tinsley-tools` one migration/reconciliation implementation.
- `[Proposal]` `tinsley-gate-proto` is justified by two consumers: server handshake and recorder
  `mitm.rs` currently duplicate framing cryptography (`mitm.rs:27-101` vs
  `handshake.rs:180-230`), and `.tinsley-tools` replay/probe needs the same framing.
- `[Proposal]` `tinsley-account-files` is optional; it only pays off once the account name
  normalization rule is decided and Blueprint/server share input validation and file-mode
  discovery. It performs no writes.
- `[Proposal]` `progression.rs` stays in the server crate for now; it is the persisted schema
  and is being replaced by typed store tables. Moving it to a crate would freeze the old schema
  boundary before the migration is designed.

### 3.3 Server-side modularization sequence

The detailed work packages are in `PHASE-III-IMPLEMENTATION-PLAN.md`. Summary sequence
`[Proposal]`:

- **W0** Freeze a behavioral reference: workspace tests, replay of a named capture with
  `tinsley-tools replay` and `compare_replay.py`, binary SHA-256.
- **W1** Extract `storage` with one atomic-write primitive and a `PathRule`-preserving account
  path builder; route the seven existing writers through it without changing current path
  rules.
- **W2** Extract read-only `tables` (20 dataset caches) and accessor functions.
- **W3** Extract mail domain (state, cache, push registry, claim path) and remove the
  `systems_extras -> gateway` cycle for mail readers.
- **W4** Extract ten side-file stores with descriptors; convert plain writes one family at a
  time to atomic writes as separate sub-commits.
- **W5** Extract task finalization journal/recovery as `task_txn` (file-mode seam only).
- **W6** Extract session registry and bootstrap helpers.
- **W7** Introduce `SessionState` and move inline match arms into named handlers in domain
  batches, only after the session ownership design is accepted because both touch the same
  state.
- **W8** Introduce `tinsley-gate-proto` after separating pure codec from domain-aware builders;
  introduce `tinsley-account-files` after the account-name rule is fixed.

No step changes the protocol command ids, chain-router priority, `extra`/reply/post order,
file formats, gameplay rules or reward policy call sites.

## 4. Persistence ownership and schemas

`[Proposal]` One PostgreSQL database per installation with four schemas. Names are
illustrative; exact names are fixed by the schema migration.

| Schema | Owner process | Contents | Cross-process access |
|---|---|---|---|
| `game` | `tinsley-server` | accounts and player credentials, player sessions/leases, progression, task state, bag, wallets, characters, roster, unique items, claim/reward ledgers, mail state, Welcome entitlements/deliveries, achievements and side-domain documents, account snapshots | Blueprint: `SELECT` on named views only; game-state mutations via server admin commands |
| `admin` | `tinsley-blueprint` | admin accounts, admin sessions, roles/permissions, admin audit log, admin mail batches/messages/recipients, Welcome template revisions and active pointer, reward policy versions and active pointer, economy profiles and active pointer, checkpoint index, service lifecycle settings | Server: `SELECT` on specific config tables/views; narrow audited append for server-executed admin commands |
| `access` | `tinsley-server` account API | service clients and scoped API tokens, invite codes, external identity provenance, registration idempotency records | Blueprint: no direct access; uses a service credential through the account API |
| `ops` | shared operational ownership by migration-delimited roles | `_sqlx_migrations`/migration ledger, server instance heartbeats, live session lease mirror, backup run ledger, integrity check results, legacy import ledger, request idempotency keys | Blueprint: read views for health/online/backup status; server: runtime lease/heartbeat writes and import/integrity reads |

Rules `[Proposal]`:

- Exactly one process owns writes to each schema. Runtime database roles enforce this with
  grants; Blueprint has no `INSERT`, `UPDATE` or `DELETE` on `game` tables. The game server
  writes `admin` only through a narrow granted append/function for server-executed admin
  actions, not general DML.
- A separate migration role owns DDL and runs SQLx migrations. Application roles never run
  DDL. Both processes verify the applied schema version at startup and fail closed on mismatch.
- Blueprint uses stable read views for list/detail/mail/online/health data and does not
  `SELECT *` from `game` base tables. Every view exposes `row_version` and where relevant
  `data_as_of_ms`; additive fields are allowed, existing API contract fields stay stable.
- The game server continues to work when Blueprint is down; Blueprint config and admin
  data are read from committed database rows, not by calling a live Blueprint endpoint.
- Cross-process mutations from Blueprint (Developer Mode edits, archive clone/restore, account
  registration, moderation) become server admin commands authenticated with a scoped service
  credential and idempotency key. Blueprint never writes `game` rows directly.
- Authored datasets, catalog metadata and assets stay on disk. Static mailbox items 1 to 7 stay
  code constants for now; they are not migration inputs.

## 5. Key data flows in the target

### 5.1 Registration and Welcome Mail

1. An authorized consumer calls the server account API with a service token and idempotency
   key (or an operator creates an account through Blueprint, which calls the same command).
2. One transaction inserts the account (immutable `account_id`, normalized username,
   credential), initial progression/document rows, and at most one automatic Welcome
   entitlement snapshotted from the currently active template revision, plus audit/idempotency
   rows. Commit. No template active or disabled means no automatic entitlement.
3. Login is authentication only. An unknown username or bad password never creates an account.
4. Welcome Mail is delivered by merging the committed entitlement at mailbox query time; claim
   updates per-account mail state and ledger `claimed_at` in one transaction with reward
   grants. Rename does not re-entitle; existing imported accounts carry an existing-account
   marker and never receive an automatic Welcome Mail.

### 5.2 Login and session ownership

1. Client sends `CS_Account_Login` with username and password in the disabled-auth stock mode
   (`docs/PROTOCOL.md:18-20`; client Lua sends field 1 and field 2, server currently ignores
   field 2).
2. Gateway normalizes username, verifies Argon2id credential off the async runtime, applies
   throttling and status policy, and acquires the account session lease (default takeover, or
   reject depending on configured policy) inside an account-row transaction.
3. Lease records `account_id`, `session_id`, gateway instance, `conn_id`, `state_rev`,
   `created_at`, `last_seen_at`, `lease_expires_at`. A superseded session fails its next
   command with a fencing error and is closed; it never writes stale in-memory state.
4. Login loads typed state and builds the same reply/push sequence as today after commit.

### 5.3 Gameplay command transaction

1. Handler validates the client request and computes a domain change from session state or a
   store read.
2. Store command opens a transaction, locks `game.accounts` row `FOR UPDATE`, verifies the
   session lease and `expect` revision, applies typed row mutations/claim inserts, bumps
   `state_rev`, inserts an idempotency/audit row when needed, commits.
3. The gateway updates in-memory session state only after commit and emits frames in the same
   order as today (`extra`, reply, `post_reply`). On rollback, no state-dependent frame is sent.

### 5.4 Mail and admin mail

- Admin mail send is one Blueprint transaction: allocate mail id from sequence, insert batch,
  mail messages and recipient snapshot, append audit, commit. A PostgreSQL `NOTIFY` (or current
  loopback notify endpoint during transition) is a post-commit latency hint only.
- Game mailbox reads merge static ids 1 to 7, committed admin mail rows eligible for the
  account, and Welcome ledger rows. Claim is one transaction across mail state, Welcome ledger
  `claimed_at`, claim rows and reward grants. Repeat claim returns idempotent result 0 with no
  rewards; unknown mail stays error 3901; paged `20600/20601` contract is preserved per ADR-014
  and `docs/PROTOCOL.md`.

### 5.5 Policy and economy

- Blueprint writes immutable policy/economy versions plus an active pointer and audit in one
  transaction. The game server reads the active pointer/version at the grant boundary or
  startup and caches by version number, not file mtime. Reward policy remains applied at the
  three existing server call sites (`gateway.rs:1648,1877,9510`) until a later approved change;
  gacha/drop selection does not pass through policy. A superseding ADR must record the current
  code fact because ADR-005/ADR-008 still describe server application as deferred.

### 5.6 Blueprint and administrative integration

- Blueprint keeps its API routes, roles, typed confirmations, audit action names and accepted
  Gilded Workshop design. Storage changes are additive to payloads and invisible to the SPA.
- Reads use named views in one read-only `REPEATABLE READ` transaction for multi-section player
  detail; online status derives only from fresh server heartbeat plus unexpired session rows;
  missing data stays null/absent with source labels.
- Writes are `admin`-schema transactions for admin state/authoring; game-state writes are
  server admin commands under the account writer gate. Restore verifies manifest,
  `SHA256SUMS.txt` and per-file SHA-256 before writing; protection rules are a single union
  predicate shared with Python tooling; checkpoint selection matches exact account file keys.
- Database-backed health and integrity checks report source and as-of time; never fabricate
  healthy values (ADR-006).

## 6. Deployment modes

| Dimension | Local | Private | Public |
|---|---|---|---|
| Intended use | Single operator/developer or small trusted LAN/local play | Friends/community private server on trusted network | Publicly reachable self-hosted server |
| Processes | One server, Blueprint, local PostgreSQL, optional recorder | Server + Blueprint + PostgreSQL on private host/network | Same modular monolith; database private; reverse proxy/TLS at edge |
| Database access | Loopback/socket or localhost; migration opt-in convenience allowed | PostgreSQL on loopback/private interface; runtime roles, no public port | PostgreSQL loopback/private only; TLS if cross-host; backup/PITR |
| Auth posture | Player password auth still required; registration operator/invite by default | Player password auth; invite/operator registration default, scoped consumers | Player password auth required; restricted registration policy; transport gate before exposure |
| Admin/API exposure | Blueprint loopback HTTP only | Blueprint loopback or private admin network; service tokens scoped | Blueprint not publicly exposed; admin via loopback/VPN; service consumers authenticated |
| Backups | Documented local backup/restore drill | Scheduled logical/base backup with restore verification | Backup/PITR with RPO/RTO targets, integrity checks and drills |
| Observability | Files/logs, Blueprint metrics local | Same plus DB health/integrity views | Same plus retention/monitoring policy; no fabricated metrics |

`[Proposal]` Deployment mode is a configuration profile; it does not create separate code
paths. `TINSLEY_PERSISTENCE_MODE=files|db` is a transition/testing switch, not an invitation
to run both as authoritative writers. File mode remains the accepted Phase II fallback until
dual-mode parity gates pass; database mode is fail-closed when unavailable.

## 7. Future ecosystem boundaries (not implemented)

`[Proposal]` Keep these seams compatible without adding products now:

- **Tinsley core**: owns server-local accounts, credentials, characters, inventory,
  progression and gameplay. `account_id` is the stable internal reference for a player on one
  installation; `role_id` stays a stored account attribute for client compatibility.
- **Blueprint**: admin UI/API on the same installation; separate admin identities, sessions and
  RBAC; consumes server account API or database views; no player credentials.
- **Tinsley Launcher**: future client wrapper/launcher may manage server selection,
  installation and login tokens. The stock client's plaintext password cache and unauthenticated
  handshake bound current security; a future launcher/patched client is required for an
  authenticated transport or short-lived login token. Do not require it for baseline password
  verification.
- **Tinsley Directory**: optional public server discovery publishing only server identity,
  endpoint, version compatibility, population, registration link, region and heartbeat.
  Directory listing must never be a mandatory authentication or gameplay dependency. Server
  owners opt in; `account_id` is server-local and never becomes a central account.
- **Registration APIs**: one server-owned account API with scoped service clients and invite
  codes can serve Blueprint, a website, a Discord bot or invitation flows. No consumer is
  mandatory for login or gameplay.

## 8. Architectural decisions and superseding records required

`[Verified]` ADR-001 to ADR-014 in `docs/architecture/ARCHITECTURE-DECISIONS.md` constrain
this work. `[Proposal]` Accepted ADRs must not be silently rewritten; append superseding ADRs
during implementation approval for:

- ADR-002 file-based Blueprint store: superseded for authoritative admin state in database
  mode; files remain for assets/logs/local telemetry and migration fallback.
- ADR-003 offline-only direct save mutations in v1: replaced by server-owned transaction
  commands under the account writer gate; port probes become UI hints only.
- ADR-004 admin mail file protocol: replaced by admin tables + transactional send; file
  protocol remains only in file-mode fallback.
- ADR-013 Welcome entitlement ledger: ownership/immutability semantics preserved; storage moves
  to `game.welcome_deliveries` with unique automatic entitlement constraint and registration
  transaction.
- ADR-005/ADR-008 reward policy server application status: code already applies policy at
  three sites; append a superseding record rather than changing behavior.
- New ADR for the shared persistence crate boundary, account identity/authentication model,
  single-session/takeover policy, and server admin command surface.

## 9. Risks, assumptions and unresolved architecture decisions

| Item | Classification | Note / needed decision |
|---|---|---|
| Single account/session policy | Unresolved | Takeover default proposed; reject-second-login alternative; client result code for refusal must be verified. |
| `account_id` representation | Unresolved / proposal | Proposal uses opaque UUIDv7 and stored bigint `role_id`; bigint identity alternative affects DDL and future launcher/directory references. |
| Username normalization | Unresolved | Proposal NFKC/casefold ASCII `[a-z0-9._-]`, 3 to 32 chars; must be shared by server, Blueprint and migration before cutover. |
| Blueprint may assert admin actor to server | Unresolved | Need service-scoped auth and audit attribution design; server admin command endpoint ADR required. |
| Database packaging for Local mode | Unresolved | Bundled/managed PostgreSQL vs documented external service; no installation in Phase III-A. |
| Checkpoint payload storage | Unresolved | Account snapshots as normalized rows versus JSONB payload or exported snapshot files; v2 format needed. |
| Legacy file fate after cutover | Unresolved | Keep read-only archive for Alpha; no automatic dual-write; reverse export decision for public deployment. |
| Migration timing | Risk | 31 Dec 2026 Alpha target cannot support a verified public PostgreSQL cutover; see `PHASE-III-MIGRATION-AND-VERIFICATION.md`. |
| Hidden coupling in `gateway.rs` | Risk | Arm extraction and ownership changes touch the same state; sequence W7 after ownership design. |
| Protocol ordering and client result codes | Risk | Must preserve `extra`/reply/post ordering and verify login refusal codes on real client. |
| Auth transport | Assumption / later work | Password verification on stock client is reachable; strong transport requires launcher/patched client or TLS edge, outside current scope. |

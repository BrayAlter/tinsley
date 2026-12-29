# G4 Session 02 Closeout and Hardening Report

Status: Session 02 recording finalized, preserved, backed up and restore-verified;
authorized hardening fixes integrated and automatically verified. G4 manual
acceptance remains open, and the prepared isolated Session 03 candidate waits
for owner authorization. No merge, public deployment, push, release tag,
protected-save migration, or G5 work was performed.

## 1. Evidence and reconstruction

- Bundle `g4-manual-02` (session `20261229T042509Z`, run `20261229T042513Z`)
  was finalized with 12 captures, 12 segments (1 initial, 11 reconnect), 42,804
  events (8,831 app events), 397/397 matched requests, 1,272 state transitions,
  699 quest events, 212 reward events, 205 item events, 64 money events, and 0
  reconstruction anomalies.
- Immutable preserved copy: `$HOME/tinsley-dev/g4-evidence/session-02-preserved/g4-manual-02`.
- Closeout artifacts and scan summary:
  `$HOME/tinsley-dev/g4-evidence/sessions/g4-session02-closeout/`.
- SHA-256 manifest generated and verified (`SHA256SUMS.txt`, 86 entries at final
  closeout; see file for exact current count after closeout verification).
- Backups: `$HOME/tinsley-dev/backups/g4-session02/`, dump SHA-256
  `a04d69675e5d031f1c1f0a85a8d795ad952581d1c8d3e34ad154a2386a90633d`, 189,875
  bytes, 450 TOC objects, `verified=true`; isolated restore drill `PASS` with
  `verification_diffs=[]`.
- Evidence scan: zero live secret values, service tokens, private keys, or
  credential-bearing DB URLs; private operator paths appear only in private
  local evidence (12 files) and account identifiers in private local evidence
  (7 files). Private evidence remains outside Git and local-only.
- Owner state recorded by read-only snapshot `s02-closeout.json`: primary state
  revision `2473` (Session 02 range `1195 -> 2473`, +1278), active; 33 documents;
  bag 51; wallets 6; characters 19; roster 18; unique items 460; claims 15;
  mail 12; welcome 1; quest states 277; accepted 3; completions 46; achievements
  39; characters levels 19; team state 1/members 4. Secondary and tertiary
  accounts were unchanged (`0` and `2`).
- Reconstruction and privacy detail: `G4-SESSION-02-ANALYSIS.md`.

## 2. Defect disposition and root causes

Full disposition matrix: `G4-S02-DEFECT-MATRIX.md`.

- **G4-S02-001 City Property prerequisite/list/frame inconsistency** — confirmed
  server/protocol defect. Property list omitted newly eligible unowned rows and
  never pushed a `20536` unlock update; `20519` encoded flat data instead of
  nested `house_sys_info`, and `24421` layout was malformed. Fixed in `70715f4`:
  persistent `unlocked` property list, inclusion in `20500`, `20536` push,
  nested `20519`, structured `24421`, with regression tests; purchase
  prerequisite remains authoritative.
- **G4-S02-002 delayed property reward notification** — capture shows claim
  request `20521` at 77715 ms and `20522` + `10212` + `10217` together at
  77816 ms. Server granted and notified in one burst; delay is client UI queue
  presentation, not server ordering. No server change made without evidence.
- **G4-S02-003 missing disguised-enemy reward** — battle `100100201` was won,
  but only authored mapping is `100100102 -> 20688`; fail-closed behavior is
  correct. Added gateway persistence checks in `70715f4` so encounter spawn and
  claim abort without publishing success/grants if the encounter store cannot
  persist. Mapping remains evidence-blocked; no content fabricated.
- **G4-S02-004 conditional quest-tracking black screen** — session 02 `10319`
  responses for 31001/31017/70100 were well-formed; 41004 tracked repeatedly
  with no 10319 request; captured track/cancel replies had expected fields.
  Root cause not established; timestamped reproduction required. Not assumed to
  share the prior Phase II cause.
- **G4-S02-005 Doctor's Orders empty encounter** — authored exact attribute row
  `36002` is missing; server rejected `20909` battle data (result 1) then still
  accepted battle entry. Validation gap remains pending; authored content is
  unavailable and must not be invented. Dataset provenance audit clarifies that
  historical commit `46da4ca` promoted `36001`, not `36002` (documentation
  conflation; no dataset rollback). See `G4-S02-DATASET-PROVENANCE-AUDIT.md`.
- **G4-S02-006 Combat Approaches partial functionality** — Basic `320000`
  missing attr `1106`; Custom/dungeon `301001`/`301501` missing `1101`/`34001`;
  menus, arena, and combo UI work but enemy data is absent. Authored content
  unavailable; completion unverified.
- **G4-S02-007 Blueprint equipped motive display and 64-bit IDs** — fixed in
  `6fb797f`: read-only motive/equipment resolution (`equipped`,
  `not_equipped`, `unresolved`), readable name/artwork/level/rarity/verified
  metadata, "Not equipped" for empty references, collapsible technical raw IDs,
  exact decimal string IDs across Rust/JSON/TypeScript for character, equipment,
  inventory, roster, team, gem, and role references, and regression tests using
  IDs above JavaScript `Number.MAX_SAFE_INTEGER`. No persisted equipment or
  ownership changes. Detail: `G4-S02-007-MOTIVE-AND-ID-PRECISION.md`.

## 3. Independent hardening findings A-D

- **A Protected account enforcement** (`f5db63b`, wiring `4b969a9`) —
  authoritative store/server `ProtectedAccountsConfig` via
  `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS`; strict canonical UUID list, duplicates
  and malformed values rejected, missing/invalid fails closed for all
  administrative/credential mutations; configured protected accounts refused
  before mutation with 409-equivalent error; ordinary accounts remain
  administrable; login/session fencing preserved. No hardcoded owner UUID.
  Local realclient passes the same trusted IDs to server and Blueprint.
- **B Credential reset atomicity** (`f5db63b`) — `Store::credential_reset` now
  locks account, revokes sessions, bumps revision, issues ticket, and writes one
  audit row in one transaction; forced ticket/session/audit failures roll back
  all state. Tests cover rollback and preserved credential/session fencing.
- **C Installation directory safety** (`4b969a9`) — canonical realpath/junction/
  symlink/alias resolution, relative/traversal/UNC rejection, overlap protection
  against repo/data/evidence/backups/secrets/official Saved dirs, workspace
  conformance checks, fail-closed protected-account env wiring. 74 realclient
  tests pass; prepare dry-run and actual prepare READY.
- **D Authentication resource protection** (`f6c4244`) — process-wide bounded
  Tokio `PasswordGate` (4 concurrent Argon2id ops, acquire timeout, 30 s login
  attempt timeout), bounded dummy hash worker, generic safe errors; Argon2id
  v0x13 m=65536 KiB t=3 p=1 preserved. Caveats: per-process bound only, no
  per-IP rate limit, per-account lockout remains existing store control, hash
  capacity timeout maps to 409 through account API; no 500-player readiness
  claim.

## 4. Broader audit

`G4-S02-BROADER-AUDIT.md` records findings and recommendations, including DB-mode
login-day accounting differing from file mode and `today_first_login` being
hardcoded in `proto.rs`; these remain documented follow-ups rather than silently
changed semantics. Positive controls noted include single-transaction enrollment
redemption and existing session fencing. No fabricated behavior or weakened
validation was introduced.

## 5. Implementation commits

- `6fb797f` — G4-S02-007 Blueprint motive/equipment display and exact 64-bit ID strings.
- `f5db63b` — G4-S02 hardening: authoritative protected accounts and atomic credential reset.
- `f6c4244` — G4-S02 hardening: bound Argon2id authentication work and login timeouts.
- `4b969a9` — G4-S02 hardening: realclient directory safety and protected-account env wiring.
- `70715f4` — G4-S02 gameplay: City Property unlock frames and persisted encounter claim safety.
- Documentation/report commit follows these commits (this file).

## 6. Verification provenance

Executed against the committed candidate source tree (`70715f4`):

- Rust workspace debug with PostgreSQL environment: **592 passed, 0 failed**.
- Rust workspace debug without PostgreSQL environment: **592 passed, 0 failed**.
- Rust workspace release with PostgreSQL environment: **592 passed, 0 failed**.
- Rust workspace release without PostgreSQL environment: **592 passed, 0 failed**.
- Blueprint database-mode integration suite against isolated PostgreSQL:
  **13 passed, 0 failed**.
- Schema roles/least-privilege and store suites pass (including protected
  account 3 tests, credential reset 4 tests, password concurrency 9 tests).
- Frontend `npx tsc --noEmit`: exit 0; `npm run build`: exit 0 (generated
  assets `index-Br4dccuf.css`, `index-DNwm-Ity.js`).
- Python: realclient **74 passed**; affected capture/DB/backup suites **94
  passed**; migration **56 passed**. Backup/restore suite **24 passed** included.
- Session 03 preparation: **32 PASS, 0 FAIL, READY**, `ready_for_client_launch=true`;
  schema 7/7; probe used disposable tertiary account; owner account preserved at
  `state_rev=2473`; stage artwork assets restored (1,052 files) because prepare
  does not yet copy optional Blueprint assets automatically.
- Backup/restore: backup verified, isolated restore drill PASS, zero diffs.
- Full 910-task PostgreSQL quest sweep against this candidate:
  **910 total, 807 passed, 45 not drivable, 58 not eligible, 0 failed**;
  task IDs/dataset digest match baseline, 0 status mismatches, 163 intentional
  field differences unchanged. Initial shard timeouts under parallel load were
  resolved on the retry pass; original failed shard/retry attempts remain
  preserved in `$HOME/tinsley-dev/g4-evidence/sweep/session02-hardening-1/retries/`.
  Evidence: `$HOME/tinsley-dev/g4-evidence/sweep/session02-hardening-1/`.
- Protected deployment pins and durable accepted evidence were preserved;
  `data/` files were not modified during Session 02 closeout; owner account was
  not reset/cloned/modified.

## 7. Multi-agent contribution and model usage

- DeepSeek V4.1 Flash workers: Blueprint 007 implementation; hardening A+B;
  hardening C; hardening D; gameplay follow-up implementation; docs drafting
  (one initial docs task exhausted iterations before writing and was resumed
  with a bounded writing task); one interrupted initial gameplay duplicate task
  stopped when the Sol route was assigned. DeepSeek handled the majority of
  implementation, tests, and documentation.
- GPT-6.2 Sol senior specialist: Session 02 gameplay/root-cause investigation
  and City Property/encounter findings. Sol hit its iteration cap after
  investigation and before production implementation; findings were handed to a
  DeepSeek implementation worker.
- Claude Opus 5.5 principal specialist was not available through the active
  delegation route schema in this session (only `deepseek`, `sol`, `astra`,
  `astra-high` options were exposed; `astra`/`astra-high` were explicitly
  disallowed). No Opus specialist was therefore run; parent agent performed
  integration and review.
- Reliable token/cost usage data for individual delegated tasks was not
  available; cost measurement is unavailable.

## 8. Remaining blockers and prepared Session 03 candidate

- Unsupported/authored-data blockers: G4-S02-003 missing `100100201` encounter
  reward mapping; G4-S02-005 missing attr row `36002`; G4-S02-006 missing rows
  `1106`, `1101`, `34001`; City Property income/attribute paths lacking
  official evidence; G4-S02-002 client popup queue behavior; G4-S02-004 needs a
  timestamped reproduction; broader login-day/today_first_login follow-ups.
- Candidate source commit `70715f4dda4b...`; release binary hashes:
  - server `89a8e0a75590fe6634867da57dfaf9acdff51616b7da057c9b2b21f80f32dd8a`
  - tools `7d11dfa80c25af5f1072915919f9c32ec5f680f3d202d4e21dc85906d851f135`
  - db `beb1accb3411fde0be078de9105bbe993d3bf1a75cd402827c887f28fe00061c`
  - blueprint `87c6ceda9b94ff464b1cddf4344d8f7ae3d1b4af1a53d8efb64b50b8a2d301de`
- Isolated stage prepared and healthy (schema 7, DB-mode, protected-account env
  configured, artwork assets present, 32/32 prepare checks).
- Updated Session 03 acceptance focus:
  1. Verify City Property Old Tower unlock appears after Jon's Pizza reaches L2,
     survives relog, and shows correct notification behavior.
  2. Verify Blueprint Players dossier shows readable Motive Stone/equipment with
     artwork and "Not equipped" where appropriate; expand Technical IDs and
     confirm large IDs are not rounded.
  3. Recheck protected-account refusal in Blueprint/server with owner account and
     ordinary disposable administration.
  4. Recheck Session 01/02 quest, reputation, Crime exit, mail/Sparrow Post,
     relog/restart persistence, and known evidence-blocked encounters without
     expecting invented content.
  5. Confirm owner progression remains advancing naturally from current state.

G4 manual acceptance remains open. Stop at the G4 gate and wait for owner
authorization before Session 03 or G5.

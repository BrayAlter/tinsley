# G4 Session 02 Architecture Decisions

Status: Session 02 closeout decisions recorded on baseline `45da51c`; the
supporting code and tests are committed in candidate `70715f4`;
verified results are in `G4-S02-CLOSEOUT-REPORT.md`. This record follows the
append-only style of `docs/architecture/ARCHITECTURE-DECISIONS.md`.

## 1. Context and constraints

Session 02 (`g4-manual-02`, session `20261229T042509Z`, run
`20261229T042513Z`) exercised the owner account while independent findings
reviewed account protection, credential reset, installation directory safety
and Argon2id concurrency. Constraints:

- Public documentation must use placeholders and game/content IDs only; no
  account UUIDs, usernames, personal paths or secrets.
- Evidence remains local-only private and out of git.
- No fabricated behavior: missing authored data fails closed and remains
  evidence-blocked.
- No commit or push was performed as part of this documentation task.

## 2. Decision A: authoritative protected-account enforcement

Blueprint-side protected checks existed, but the server/store baseline lacked
authoritative protection. Add a central `ProtectedAccountsConfig` in the store,
configured by `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS` as a strict canonical UUID
list, failing closed when missing or malformed. Apply the gate to administrative
status changes, revocations, ticket issuance, redemption and credential reset,
with server API integration and tests.

Consequence: missing or invalid configuration blocks administrative account
mutations rather than silently allowing them. Operators must configure the
protected list per installation.

## 3. Decision B: atomic credential reset

Baseline credential reset used separate revoke and issue transactions. Replace
this with `Store::credential_reset` executing in a single transaction, with
rollback verification covering audit, session and ticket state, plus tests.

Consequence: a failure cannot leave an account partially revoked or a ticket
partially issued. Behavior remains consistent with transactional enrollment
ticket redemption.

## 4. Decision C: installation directory safety

Add canonical path checks covering real paths, junctions/symlinks and aliases,
protected roots, workspace conformance and environment wiring, with tests.

Consequence: administrative file operations are constrained to the intended
installation layout. Real-install verification is still required beyond unit
tests.

## 5. Decision D: bounded Argon2id concurrency

Baseline Argon2id work used unbounded `spawn_blocking`. Add a process-wide Tokio
semaphore `PasswordGate` limiting password operations to 4 concurrent operations
with a wait timeout and a 30-second login timeout; bound dummy-hash work and add
tests.

Consequence and limits: the gate is per-process, not cluster-wide; there is no
per-IP rate limit; per-account lockout exists; no 500-player capacity claim is
made.

## 6. Consequences and residual risks

- A-D fixes are committed in `70715f4` (protected/credential reset/realclient/
  auth) and automatically verified; remaining runtime caveats are documented.
- Protected-account configuration is fail-closed and operationally required;
  missing values surface as configuration errors.
- Password concurrency protection must be composed with deployment-level
  protections if multi-instance or per-IP limits are required.
- Installation safety depends on correct environment wiring on the real host.
- Session 02 evidence remains private; public artifacts use placeholders.

## 7. Exact decision bullets (A-D)

- A protected account: Blueprint checks existed; server/store baseline lacked
  authoritative protection; worker added central store `ProtectedAccountsConfig`
  via `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS` strict UUID list fail-closed + gate
  on status/revoke/ticket/redeem/credential_reset + tests.
- B credential reset: baseline separate revoke+issue transactions; worker added
  atomic `Store::credential_reset` single transaction + rollback
  audit/session/ticket tests.
- C installation dir safety: worker added canonical realpath/junction/symlink/
  alias checks, protected roots, workspace conformance, env wiring, tests.
- D Argon2id: baseline unbounded `spawn_blocking`; worker added process-wide
  Tokio semaphore `PasswordGate` (4 concurrent ops, wait timeout, 30s login
  timeout), dummy hash bounded, tests; caveats per-process not cluster, no
  per-IP rate limit, per-account lockout exists, no 500-player claim.

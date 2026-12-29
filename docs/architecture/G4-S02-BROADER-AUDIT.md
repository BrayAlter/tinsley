# G4 Session 02 Broader Audit Findings

Scope: broader audit observations made alongside the Session 02 closeout, based
on the verified evidence bundle `g4-manual-02` and committed remediation on
baseline `45da51c` (candidate source commit `70715f4`; report commit follows).
This is a concise findings and recommendations record, not a claim of complete
system audit coverage. Final verification results are recorded in
`G4-S02-CLOSEOUT-REPORT.md`.

## Findings

### F1. DB-mode login day counting differs from file mode

- DB mode `login_days_touch` increments per session, whereas file mode counts
  once per UTC day.
- The observed `documents.events` value `7` reflects cumulative logins, not
  distinct login days.
- Risk: any UI, reward condition or audit interpretation that treats the value
  as a daily-login count can overstate daily activity and diverge between file
  and DB installations.

Recommendation: define one login-day contract (per-UTC-day vs per-session),
implement matching file and DB behavior, and add a parity test. If the
per-session counter is intentional, rename or label it explicitly and keep it
out of daily-login conditions and operator-facing claims.

### F2. `today_first_login` is always true

- `today_first_login` is hardcoded to `1` in `proto.rs:361`, so every login
  reply reports true regardless of prior logins that day.
- Session 01 also observed repeated true values on all same-day role logins;
  Session 02 does not establish a different behavior.
- Risk: clients or tests relying on the flag for daily reset/sign-in semantics
  receive false positives.

Recommendation: either derive the flag from a persisted per-account/per-day
baseline with explicit UTC-day rollover, or document that the server does not
track first-login state and stop presenting it as authoritative. Add tests
covering first login, repeat same-day login and next-day login; validate
against authored client behavior before changing client-visible semantics.

### F3. Positive: enrollment ticket redemption is transactional

- `redeem_enrollment_ticket` performs redemption in a single transaction.
- This is consistent with the Session 02 credential-reset atomicity work
  (G4-S02-B), which replaces separate revoke and issue transactions with one
  `Store::credential_reset` transaction and rollback tests.

Recommendation: keep enrollment redemption, credential reset and related ticket
state changes under the same transactional tests so partial-state regressions
are caught.

## Remaining risks

- **Protected-account configuration is operational:** `TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS`
  is strict, fail-closed and validates UUID syntax; if unset or malformed,
  administrative mutations fail closed. Deployments must set it explicitly and
  record it in the runbook; fail-closed behavior must not be weakened to avoid
  configuration work.
- **Password concurrency gate is per-process:** `PasswordGate` bounds Argon2id
  work to 4 concurrent operations per process with wait and login timeouts, but
  it is not cluster-wide. There is no per-IP rate limit; per-account lockout
  exists. Do not claim 500-player or multi-instance capacity from this change.
- **Installation directory checks depend on environment wiring:** canonical
  realpath, junction/symlink/alias checks and protected-root/workspace
  conformance need verification on the actual install layout, not only unit
  tests.
- **Authored-data gaps still block gameplay completion:** missing battle
  attribute rows (`36002`, `1106`, `1101`, `34001`) and missing encounter
  mappings (beyond `100100102->20688`) leave affected battles/encounters
  fail-closed. Authored rows or captures are required before implementation.
- **Session-02 evidence is local-only private:** zero live secrets were found,
  but private paths remain in 12 private evidence files and account IDs in 7;
  keep evidence out of git and preserve placeholder-only documentation.
- **Pending verification/commit:** fixes for G4-S02-001, G4-S02-007 and A-D are
  committed in candidate `70715f4`; final test runs and results are in
  `G4-S02-CLOSEOUT-REPORT.md` (report commit follows).

## Recommendations summary

1. Align or explicitly rename login-day counters across file and DB modes; test
   UTC-day rollover.
2. Make `today_first_login` truthful or clearly non-authoritative; test repeat
   same-day and next-day logins.
3. Add transactional tests for enrollment redemption and credential reset
   together.
4. Document and monitor fail-closed protected-account configuration and password
   gate limits.
5. Verify installation directory safety checks on the real directory layout.
6. Import only authorized battle/encounter data and add validation that carries
   failed data requests through entry/start checks.
7. Remaining evidence-blocked/authored-data items and broader follow-ups are
   tracked in `G4-S02-DEFECT-MATRIX.md`; candidate `70715f4` is verified for the
   implemented fixes.

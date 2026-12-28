# Blueprint Phase II - Final Real-Client Corrections and Acceptance

Date: 2026-12-28
Branch: `feature/phase-ii-blueprint`
Implementation commit: `b574497` (local only; not pushed, merged, or deployed)
Status: HISTORICAL pass record. This record predates final owner acceptance. Phase II was
accepted by the owner on 2026-12-28; see `PHASE-II-CLOSURE.md`, `FINAL-ACCEPTANCE-RECORD.md`,
and the closure addendum in `FINAL-CLAIM-STATE-CORRECTION.md`. Environment hardening details
are in `ACCEPTANCE-ENVIRONMENT-HARDENING.md`.

This report records the owner-directed SP-001 through SP-010 corrections, the
independent review follow-up fixes, verification evidence, and explicit known
limitations. Every result below was produced by an executed command or a
browser check; unverified behavior is listed as a limitation rather than a
pass.

## 1. Corrections delivered

| Item | Result |
| --- | --- |
| SP-001 live mail delivery | Added an account-to-session push registry, a `tokio::select!` session loop that reads socket frames and push triggers, and one shared `build_mail_push_frames` helper for login `10015` and live delivery. Added `POST /internal/mail/notify` with a startup-generated loopback token in `<data_dir>/.internal_notify_token`. Blueprint calls it best-effort after durable mail send and Welcome test send. Live pushes emit verified `20612` add frames and `10744` red-point updates, update delivered state, never re-announce an already delivered mail, and never require client polling. |
| SP-002 permanent mail expiry | Kept the official permanent wire value `4102444800` and the existing finite millisecond conversion. The client has no permanent-expiry branch and renders the sentinel as a finite countdown (`26667d`). This is a documented protocol limitation; no new sentinel was invented. |
| SP-003 mail claim/open state | Persisted `MailState.read` with backward-compatible loading. Encoded `MailData` field 7 (`open`) from tracked read state and field 11 (`has_rcv_attach`) from claimed state. Marked listings and claims delivered so seen mail is not re-announced. `20602` read updates persist. `20604` returns verified result codes `3900`/`3901`. `20608` Delete Read now uses the tracked read predicate, returns `20609`, and no longer emits malformed or out-of-order state. |
| SP-004 reward acquisition | Reworked mail claims to remove the `11_051_011` special case and route attachments through the shared reward pipeline: `Tables::item_use_type`, money and bag accumulation, achievement frames, character acquisition presentation, and one unified award summary. First-time character acquisition emits `10107`, verified `23916` head icon unlocks where a capture-verified mapping exists, `10206`, and `10217`; duplicate acquisition reports `is_new=false` and remains idempotent. Gacha and non-gacha callers share the presentation builder. |
| SP-005 selector pagination | `EntitySelector` now pages incrementally (36 per page, offset, request epoch and abort, dedupe, Load more button and sentinel, accurate `Showing a-b of N`, scroll reset on filter changes including the mobile workspace). Removed client ranking in favor of server `sort=relevance`. Raw-ID lookup works beyond page one via `/api/catalog/raw/{id}`. Backend list returns `next_offset`, `has_more`, `counts_by_category`, and `counts_by_rarity`, with deterministic partial raw-ID and `matched_variant` resolution. |
| SP-006 stale selection | Selection, detail, rarity, level, variant, prefer ID, matched variant, count, and set state clear when category, search, rarity, or sort changes or when the modal closes/reopens. Async detail effects guard entity identity. Add rejects stale selection. Composer attachments are preserved. |
| SP-007 recipient eligibility | Blueprint mail schema 2 stores an immutable `RecipientSnapshot` on broadcast rows; targeted rows have no snapshot. Snapshot capture happens inside the Blueprint store lock before persistence. Schema 1 migration is idempotent at startup and before mail/Welcome test writes, using broadcast delivery history first, then per-account `MailState` proof with `needs_review=true`, filtering unsafe names and preserving `mail_id`. `GET /api/mail` claims use persisted delivery recipients with `delivery_mail_id`, report delivered state and migration warnings, and never fabricate mail ID 0 claims for malformed rows. Server parser accepts schema 1/2, enforces schema 2 snapshot membership, ignores schema 2 wildcards without snapshots, and fail-closes schema 1 wildcards for fresh accounts. |
| SP-008 Psyche / Constellation red points | `active_redpoints` derives dynamic `11401..11406` from owned roster, authored `Awaken_Item_Id` bag count, and activated constellation state, honoring persisted dynamic read state. Activation `22802` moves or clears the dot through the per-command `10744` diff. Achievement claim now saves the roster after granting so the same-command diff sees the new character. Other surfaces were audited: motives and equipment dots are client-computed from `20166`/`22008`; no fabricated server `10744` frames were added. |
| SP-009 equipment sets | Sets load all four pieces, intersect verified rarity and level options, call authoritative `/api/catalog/sets/resolve`, show member artwork, names, slots, variants, stats, combined stats, and four-piece bonus. Sets expand into four flat attachments with uniform count, quantity 1 to max, and are blocked when incomplete, ambiguous, or partially already attached. Backend resolution requires `grantable == true`. Welcome Mail enforces its 20-attachment cap with an inline alert that clears after list changes. `EntityPickField` consumers see a read-only set note and a truthful disabled label. |
| SP-010 Service Ledger layout | Corrected Service Ledger padding, alignment, pill sizing, identifier line, metadata hierarchy, wrapping, separators, and bottom spacing in `Overview.tsx` and `styles-canonical.css`. Also corrected equivalent containment and alignment defects in the related ledger/list/status panels audited during the pass. Gilded Workshop visual identity preserved. |

### Independent review follow-up fixes

The review batch identified several concrete defects; all code-level findings
were fixed or explicitly documented:

- Acceptance client version now comes from the installed client
  `Saved/Version/Version.txt` (`1.0.1.16`), not the available live manifest
  (`1.0.1.21`). The hardening doc example was corrected to `1.0.1.16`.
- Constellation red points now cover all six authored points `11401..11406`,
  honor dynamic read state, and the achievement claim path persists the roster.
- SP-004 mail claims now preserve per-entry `is_new` flags, so duplicate
  character claims keep their entry with `is_new=false`.
- Live mail pushes are built once per account under a build lock and broadcast
  to every live session of that account, avoiding race-induced duplicate or
  missed delivery. Mail state writes use a temporary file plus rename.
- SP-007 live notify runs on a blocking worker from async handlers so a dead
  game HTTP port cannot stall Blueprint requests. Single-row delivery claim
  mapping no longer returns `None` for an empty-recipient broadcast row, and
  malformed delivery rows are flagged instead of querying mail ID 0.
- The 10031/10032 acceptance probe now snapshots and restores
  `blueprint/welcome_deliveries.json` and `blueprint/sessions.json` so a probe
  against an active Welcome Mail template leaves no ledger or session mutation.
- Frontend follow-ups: search results show a disabled `Sort: Relevance` state;
  mobile scroll reset covers `.esel-workspace`; an out-of-filter raw match no
  longer claims `matched_variant` (covered by a new backend test); initial load
  errors have a Retry button; duplicate live regions were removed; Load more and
  Retry are not shown together; read-only set view shows member load errors;
  disabled set add label is truthful; the transient "Variant unavailable" flash
  on rarity/level change was removed; Welcome Mail cap warning clears after
  attachment removal.

## 2. SP-010 before and after evidence

Screenshots are local-only, restricted artwork, under gitignored
`docs/blueprint/screenshots/`:

- Before desktop 1440x900: `docs/blueprint/screenshots/sp010-before-desktop-1440x900.png`
- After desktop 1440x900: `docs/blueprint/screenshots/sp010-after-desktop-1440x900.png`
- Final after desktop 1440x900: `docs/blueprint/screenshots/sp010-final-after-desktop-1440x900.png`
- Before tablet 768x1024: `docs/blueprint/screenshots/sp010-before-tablet-768x1024.png`
- After tablet 768x1024: `docs/blueprint/screenshots/sp010-after-tablet-768x1024.png`
- Final after tablet 768x1024: `docs/blueprint/screenshots/sp010-final-after-tablet-768x1024.png`
- Before mobile 390x844: `docs/blueprint/screenshots/sp010-before-mobile-390x844.png`
- After mobile 390x844: `docs/blueprint/screenshots/sp010-after-mobile-390x844.png`
- Final after mobile 390x844: `docs/blueprint/screenshots/sp010-final-after-mobile-390x844.png`

Measured geometry from the final browser QA run:

- Desktop: padding `22px 22px 0 20px`, status dot left gap `22px`, pill right
  gap `22px`, pill `84x22px`, final row bottom gap `20px`, row heights
  `69.8/69.8/69.8/56.8`, row and document overflow `0`.
- Tablet: same padding and gaps, ledger width `722px`, overflow `0`.
- Mobile: same padding and gaps, ledger width `356px`, wrapped row heights
  `127.5/127.5/127.5/114.5`, overflow `0`.

## 3. Verification results

- `cargo test --workspace` debug: exit `0`, all suites passed.
- `cargo test --workspace --release`: exit `0`, all suites passed.
- `cargo test -p tinsley-blueprint --test selector_and_sets`: 10 tests passed,
  including the new filtered raw-ID match test.
- `cargo test -p tinsley-server` focused mail/push/constellation/character tests:
  passed (including `notify_mail_accounts_triggers_registered_session_once`,
  `constellation_redpoints_follow_awaken_item_ownership_and_activation`,
  `constellation_activation_moves_and_clears_redpoint_diff`, and
  `mail_character_claim_emits_verified_acquisition_presentation`).
- `python -m unittest discover -s tools/capture -p 'test_acceptance_env.py'`:
  29 tests passed.
- `python tools/capture/validate_gameplay_data.py`: `VALIDATION PASS: 16
  required datasets`.
- Isolated quest sweep: `FULL SWEEP PASS`, 910 passed of 910, dataset set
  SHA-256 `21234c9343c2765f66a78cb443934bcdff6a4a8087b4a58be83ad362a35a8d7a`.
- `prepare_isolated_env.py`: `PREPARE PASS`, independent read-only copies, no
  hardlinks, 36 files and 3 binaries, manifest `1.0.1.16`, 1881 fileinfo, 117
  zipinfo, 463 encrypted paks, `pak_keys` 463.
- `preflight_isolated_env.py` live run: 15 of 15 checks PASS, including real
  `10031` to `10032` probe. Manifest `1.0.1.16`, files 1881, zipinfo 117,
  encrypted paks 463. Report:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-final-acceptance-20261228\preflight-final.json`.
- `check_resource_service.py`: `RESOURCE CHECK PASS`, manifest `1.0.1.16`, local
  files 1881 of 1881, missing probe HTTP `404`.
- `recording_preflight.py --mode prestart`: `PRESTART PASS`, listeners on 41000,
  8080, 40000, 18080, advertised gate `[40000, 40000]`, no direct client bypass.
- Readiness verification: exit `0`; Blueprint login 200, all five ports open,
  account creation capability present, mail preview resolves all five sample
  attachment categories with no errors, catalog counts present, set resolve
  returns 4 attachments, no mail or Welcome ledger files created by preview, no
  probe accounts left. Log:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-final-acceptance-20261228\readiness-final.log`.
- Protected player saves: 2,135 baseline entries, 0 missing, 0 changed.
- Browser QA (`retest_browser_qa_final.js`): 21 checks passed,
  `BROWSER QA FAILURES 0 []`, no page errors. Covers SP-010 desktop/tablet/mobile
  layout, SP-005 pagination (36, 72, 74 of 74), raw-ID search, SP-006 stale
  selection clearing, SP-009 set resolution and four-piece composer, and mobile
  overflow. Results:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\real-client-corrections\final-browser-qa-final\browser-qa-results.json`.

Release binary SHA-256 values at implementation commit `b574497`:

- `tinsley-server.exe`:
  `0a07d20371f1186dc0bfc7e77416648bbe38fdd748b055f7eddbdfa5bfdbc1d8`
- `tinsley-blueprint.exe`:
  `d12fc4c8b6cc4ed4ab2b6d855e732d39030b33f0608b8d399c71e9670ed7a159`
- `tinsley-tools.exe`:
  `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`

## 4. Isolated real-client acceptance environment

Prepared fresh from commit `b574497` using the hardened independent-copy
staging tool. The previous real-client evidence is preserved untouched at
`...\scratch\tinsley-real-client-acceptance-20261228\real-client-acceptance-evidence-20261228-034549`.

- Stage:
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-final-acceptance-20261228\env2`
- Blueprint URL: `http://127.0.0.1:18798/`
- Blueprint user: `owner`
- Password file (credential not reproduced here):
  `C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-final-acceptance-20261228\env2\data\blueprint\bootstrap-owner-password.txt`
- Game connection: use the existing private Silver Palace PS client patch
  pointing at `127.0.0.1:8080` with advertised public gate `40000`. Do not use
  the official client, official account, or official services.
- Blueprint service: PID `43428`, port `18798`.
- Game server: PID `46404`, ports `41000` and `8080`.
- Recorder: PID `36736`, ports `40000` and `18080`.
- Disposable existing accounts: `accept_a` (role Avery), `accept_b` (role Blair);
  seeded progress marker only, fresh wallet and no inherited saves.
- Fresh unregistered accounts: `accept_new`, `accept_new2`; first login
  auto-registers and is eligible for Welcome Mail. Account registration remains
  available.
- Welcome Mail: owner-authored active template copied from the accepted stage;
  clean delivery ledger and clean mail state. The template is active at handover.
- Recording: active. Preflight and readiness probe captures were archived
  under `...\tinsley-final-acceptance-20261228\preflight-evidence-env2\`.
  Periodic Blueprint service-health checks can create empty zero-byte or
  96-byte captures in `env2\data\logs`; the owner login creates the active
  `mitm-*.log` with real traffic. The recorder stays running for the owner
  session.
- Logs: `...\env2\logs\{ps,recorder,blueprint}.log`.
- Service records: `...\env2\service-info.json`; accounts:
  `...\env2\accounts.json`; provenance: `...\env2\provenance.json`.
- Stop/setup helper:
  `python C:\Users\brian\AppData\Local\hermes\cache\scratch\final_acceptance_ops.py stop`
  (or `start`, `setup`, `status`).
- Test account notes: private-server client uses account/password mode
  (`IsAuth=False`); the offline server identifies accounts by username, and any
  non-empty password may be entered in the client dialog.

Recording remains active at handover. Stop the recording gracefully only after
owner confirmation that testing is complete; do not begin Phase III.

## 5. Explicit limitations and residuals

- SP-002: the official permanent expiry sentinel `4102444800` has no client-side
  permanent branch and displays as `26667d`. No alternative sentinel was
  invented.
- SP-004: characters `1501` and `1509` have no capture-verified `23916` head
  icon mapping in the available evidence, so they emit `10107`, `10206`, and
  `10217` without a head icon entry; duplicate acquisition is idempotent.
- SP-004: head icon red point `29103` is server-driven in official captures but
  requires head icon ownership persistence that is not present in the current
  save schema; it was not added to avoid fabricating state.
- SP-007: Blueprint snapshots recipients inside its store lock, but Blueprint and
  the game server are separate processes. An account registration that commits
  across those two processes during the exact send window cannot be locked by
  Blueprint; schema 2 rows intentionally freeze the snapshot at send time.
- SP-007: schema 1 migration fallback scans per-account `mail_<account>.json`
  state files by the existing naming patterns and marks non-history guesses
  `needs_review`; it cannot recover a deleted legacy state file or a recipient
  whose state file never existed.
- SP-008: motives and equipment red points remain client-computed; constellation
  red points cover the six authored points `11401..11406` observed in Lua and
  `10741`; no fabricated dots were added for unverified surfaces.
- SP-010: the Service Ledger correction is a targeted layout pass, not a
  redesign; the Gilded Workshop visual identity is preserved. Existing
  restricted screenshots remain local-only and gitignored.
- Selector accessibility residual: after the final page loads, the Load more
  button unmounts and keyboard focus returns to the document; all other error,
  retry, live-region, and label findings from the review were addressed.
- No push, merge, deploy, or Phase III work was performed. The shared private
  server and the previous verified deployment were not touched.

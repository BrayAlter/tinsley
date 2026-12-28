# Phase II final closure report

Date: 2026-12-28
Branch: `feature/phase-ii-blueprint`
Owner acceptance: granted 2026-12-28 after final real-client verification
Implementation commit: `8a7bf93` (server claim-state correction)
Accepted base: `b574497` with documentation `246a161`
Documentation commit before this closure: `b038605`
Closure documentation commit: the commit containing this file (see `git log -1` on the
branch). No code changed after `8a7bf93`.
Status: Phase II accepted by the owner and closed. Phase III has not been started.
Nothing has been pushed, merged, deployed, or tagged.

Related records: `FINAL-ACCEPTANCE-RECORD.md` (capture evidence and owner acceptance),
`FINAL-CLAIM-STATE-CORRECTION.md` (claim-state root cause and correction), `VERIFICATION.md`
(chronological automated verification), `docs/architecture/PHASE-III-HANDOVER.md` (Phase III
foundation), `docs/blueprint/PHASE-II-CHECKLIST.md` (scope checklist).

## 1. Verification categories and authority

The categories below are kept separate throughout this closure:

| Category | Meaning in this repository | Does not prove |
|---|---|---|
| Automated verification | Rust unit/integration tests (`cargo test --workspace`), Python tests, TypeScript/Vite build, data validation, drift check, cross-process integration | Real-client UI behavior, gameplay completeness |
| Browser verification | Headless Blueprint browser QA, responsive layout audit, runtime soak and console-error checks | In-game client behavior |
| Protocol-level gameplay verification | Isolated 910-quest sweep and independent audit; full runner against a pinned build and dataset lock | Real-client verification; 103 evidence-blocked rows remain |
| Real-client verification | Owner-executed sessions on the isolated private-server stage through the recorder | Unobserved visual details outside recorded protocol evidence |
| Owner acceptance | Owner's explicit signed acceptance of named behaviors on 2026-12-28 | Automated coverage of every path or future regressions |

The 910-quest sweep is protocol-level verification only. The sweep records 0
real-client-verified tasks even though the owner verified specific features in the real
client. Those facts are complementary, not interchangeable.

## 2. Owner acceptance record

The owner accepted Phase II on 2026-12-28. The acceptance covers:

- Real-time mail delivery without requiring relog.
- Real-time in-game mail red-dot notification.
- Character acquisition animation when claiming a newly acquired character.
- Psyche/constellation red-dot notification after receiving constellation materials.
- Constellation activation triggering the corresponding achievement.
- Attachment browsing with continued scrolling beyond the previous result limit
  (numbered pagination not required).
- Full equipment set selection directly inside the Sparrow Post attachment selector.
- Full equipment set delivery and successful in-game claim.
- Multiple-recipient and all-account broadcast delivery.
- Welcome Mail automatic delivery to newly registered accounts.
- Newly registered accounts excluding broadcasts dispatched before their registration.
- Welcome Mail not duplicated after relog.
- Claimed rewards remaining available after relog.
- Service Ledger padding, alignment, spacing and visual presentation.
- Mail claim-state correction: claimed state updates immediately, survives mailbox
  close/reopen, live deliveries and relog, does not produce the misleading
  "Not enough space in Inventory" notification on repeat claim, and grants no duplicate
  rewards.

The final acceptance evidence is preserved locally with a verified manifest in
`data/checkpoints/phase2-final-acceptance-20261228/` (1,734 files, 0 failures). Capture-level
reconstruction is in `FINAL-ACCEPTANCE-RECORD.md`.

## 3. Automated verification at closure

All figures below were executed on the closure tree (code identical to `8a7bf93`; docs only
changed afterward):

- `cargo test --workspace` debug: 378 passed, 0 failed, 0 ignored (Blueprint 72 across lib
  and integration test binaries; policy 12; server 294; tools 0).
- `cargo test --workspace --release`: 378 passed, 0 failed, 0 ignored in the same
  breakdown.
- `python tools/blueprint/test_blueprint_integration.py`: exit 0; isolated cross-process
  Blueprint and server checks all true (SPA, auth, mail send/claim/grant once, session
  registry online count and clear, shared policy schema).
- `npx tsc --noEmit` and `npm run build` in `crates/tinsley-blueprint/web`: clean typecheck
  and successful production build (`dist/index.html`, hashed CSS/JS assets; only the
  standard chunk-size advisory). No frontend source change after the accepted UI.
- `python -m unittest discover -s tools/capture -p 'test_acceptance_env.py'`: 29 tests
  passed.
- `python tools/capture/validate_gameplay_data.py`: `VALIDATION PASS: 16 required
  datasets`.
- `python tools/blueprint/check_catalog_drift.py`: exit 0, `drift_detected=false`;
  canonical entities (1,922 from 3,511 raw records, 9 unresolved) and metadata regenerate
  identically. Entities SHA-256
  `229793986ff1fcbfdf42bf600e2615ecfcba2198836d05ba702daf186f8e0be5`; metadata
  SHA-256 `73714d2a40a09b254cdcb09c28efba4c225366af201e00763e2f41cfedb3de59`;
  catalog enrichment SHA-256
  `2c6a3719e8510f829c3e0071ae1efe5cb16135b2e2b802ccc16d9a235386c7aa`.
- Protected player save baseline: 2,135 entries checked, 0 missing, 0 changed.
- Frontend build produced no working-tree changes; committed `web/dist` remains the
  accepted bundle.

Release binaries:

| Binary | Accepted implementation `8a7bf93` (preserved in durable `binaries/`) | Notes |
|---|---|---|
| `tinsley-server.exe` | SHA-256 `6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e` | Same SHA-256 at closure HEAD; server binary does not embed a changing git commit |
| `tinsley-blueprint.exe` | SHA-256 `9be67ccd2b8d03bc7fd962f28134844b883baff0b7eca3defb378f5c1064d4ed` | Built at `8a7bf93`, embeds `8a7bf93`; a rebuild at docs HEAD `b038605` gives `de012fa8c521208490ca8fee059eba98b71b6dbb34fd955c137ed5ae49f69e40` with identical source and embedded docs commit |
| `tinsley-tools.exe` | SHA-256 `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e` | Same SHA-256 at closure HEAD |

The accepted runtime used the `8a7bf93` binaries above. All code is identical at the
closure commit; only Blueprint's embedded commit string differs if rebuilt from the docs
commit.

## 4. Final 910-quest regression sweep

Command:

```bash
python tools/capture/run_isolated_quest_sweep.py --full \
  --work-dir <isolated-work-dir> --source-data data \
  --server-exe target/release/tinsley-server.exe \
  --tools-exe target/release/tinsley-tools.exe \
  --expect-commit b038605 \
  --expect-server-sha256 6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e \
  --expect-tools-sha256 1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e
```

Provenance: branch `feature/phase-ii-blueprint`, tested commit
`b038605febb17578d5b82366a17f3c540fe6a1be`, source clean for sweep source paths, server
SHA-256 `6d97f4f6...`, tools SHA-256 `1bbe1182...`, framework SHA-256
`3ac0c4f8c12b6f0ab4895f94d4594fd07b73777c6b9d961500de7e1eef761387`, compatibility report
SHA-256 `e637b46982d5ff48e30c821df88c5b79fbc959a694689626be810937f00cdf13`, dataset set
SHA-256 `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d`, 910 exact
unique tasks, 4 shards, 2 parallel shards, 7,200 s budget, default 80 ms initial replay
wait, retry wait 350 ms.

Result: `FULL SWEEP PASS`.

| Metric | Result | Protected baseline | Match |
|---|---:|---:|---|
| Passed | 807 | 807 | yes |
| Not drivable | 45 | 45 | yes |
| Not eligible for client driver | 58 | 58 | yes |
| Failed | 0 | 0 | yes |
| Natural | 648 | 648 | yes |
| Fixture-assisted | 159 | 159 | yes |
| Evidence-blocked | 103 | 103 | yes |
| Real-client verified | 0 | 0 | yes |

Two initial timing retries (tasks `80605` and `80729`) passed isolated retry at 350 ms;
original attempts are preserved in provenance, and no classification was changed to
manufacture a pass. Independent audit (`tools/capture/quest_verification_audit.py`, same
staged tables and compatibility report): integrity PASS, 0 errors, 2 expected warnings
(fixture-model commit mismatch note and provisional task 11002).

Artifact hashes (copied to durable `sweep/`):

- Results JSON: `9cfdfc883f22b7887e723d0bc7697c97a73acf9e4be1ed3cc7e27304724b5714`
- Provenance JSON: `6acc28279a9a004b6786e9e71c28b2b66395ace67a2024f69402f27d3a097513`
- Audit JSON: `27c70b5112c4b5e289375359942130171ebca2b0e80085583bccafb9fae78eb6`
- Audit Markdown: `a627bb3951f05e1f7cb32df51c41c2f8edf7a5faf84f215c487fd0a4f6129fc3`

This is protocol-level verification; it does not replace the owner's real-client
acceptance.

## 5. Feature status matrix

| Area | Automated evidence | Browser evidence | Real-client evidence | Owner acceptance | Residual |
|---|---|---|---|---|---|
| Overview / Service Ledger | Blueprint tests, overview API tests | Element-level responsive audit and owner visual review | Not client-facing UI | Accepted | Metrics beyond probed values remain unavailable/null |
| Players / Dossier | Blueprint data API tests | Browser route audit | Indirect through gameplay sessions | Accepted as part of Blueprint | Account names outside server/Blueprint shared rules remain a Phase III risk |
| Developer Mode | API/security tests, offline-gating tests | Browser verification | Not tested in game client | Accepted scope | Extended operations and Player Time Machine deferred |
| Game Catalog | Catalog/entity tests, drift check | Browser route and responsive audit | Not client-facing UI | Accepted | 492 entries use explicit fallback tiles; catalog coverage documented |
| Canonical selector / Sets | Selector/set tests, server validation tests | Browser QA including continued scroll and sets | Real-client attachment browsing and full set delivery/claim | Accepted | Rewards & Developer picker consolidation deferred |
| Sparrow Post mail | Server mail tests (pagination, claim state, get/add notify, schema 1/2, idempotency), Blueprint mail tests, integration test | Browser QA for composer/selector | Final captures 9 to 12: pagination, live delivery, claims, relog; owner claim-state pass | Accepted | Permanent expiry displays as finite countdown on stock client; admin mail file has no cross-process transaction |
| Welcome Mail | Server Welcome ledger/once-per-account tests, Blueprint tests | Browser QA | Final captures 11/12: automatic delivery, claim, relog no duplicate | Accepted | Template activation and entitlement are separate writes until Phase III |
| Quest Inspector | Server/Blueprint tests, sweep audit | Browser route audit | Not client-facing UI | Accepted | 103 evidence-blocked quest mechanisms remain documented |
| Rewards & Economy | Policy crate tests, preview tests, drift check | Browser draft-preview verification | Reward frames observed in captures | Accepted | Sources beyond quest, quest_completion and collection are preview-only |
| Clockwork / Builds / Foundry / Archive / Services / Audit / Settings | Native probe/API/security tests, sustained runtime soak | Browser route audit | Not client-facing UI | Accepted | TLS, tamper-evident audit, live deployment and advanced workflows deferred |
| Mail claim-state correction | Focused regression tests for pagination, repeat claims, Welcome and concurrency; full sweep | Blueprint browser unaffected | Owner real-client verification on `8a7bf93`; captures show corrected pagination and persistence | Accepted | No known functional defect; stock-client error mapping workaround documented |

## 6. Known limitations (non-blocking, accepted or documented)

- Permanent mail expiry uses official wire sentinel `4102444800`; the stock client renders
  it as `26667d` because it has no permanent-expiry branch.
- Character head icons are missing for characters 1501/1509; client-computed motive and
  equipment red points and unpersisted head-icon red point `29103` remain as documented in
  `FINAL-REAL-CLIENT-CORRECTIONS.md`.
- Catalog artwork covers 3,019 of 3,511 raw entries (86.0%); 492 entries use explicit
  fallback tiles. 718 variants lack authored description text; 8 unresolved atlas paths,
  9 unresolved raw records and 2 epiphany descriptions remain documented. Item effect
  `21501011` remains explicitly unresolved.
- Reward policy applies to `quest`, `quest_completion` and `collection`; other sources are
  preview-only. Economy profiles only apply supported Vitality fields.
- Blueprint is isolated loopback HTTP without TLS in this build; in-process sessions log
  out on restart; JSONL audit is append-only without tamper evidence; Blueprint is not
  deployed against the live protected server.
- 103 quest sweep rows remain evidence-blocked on documented client mechanisms; the sweep
  is not real-client verification.
- Twenty-two earlier `.webp` screenshots remain recoverable from Git history between
  `2d4320a` and `04a837b`; this is an owner decision before public distribution and no
  history rewrite was performed.
- Acceptance evidence contains private runtime state and is local-only/gitignored.

## 7. Technical debt (Phase III and maintenance)

- Server persistence has no shared account writer, no cross-file transaction and no
  single-owner data-directory guard. Overlapping sessions overwrite stale snapshots;
  crash consistency, backup fallback and rollback across progression, bag, roster, mail,
  Welcome ledger and achievements are incomplete.
- Roughly 46 server non-test writes use plain `std::fs::write`; some side stores use fixed
  temporary names; `.bak` files are not read back on load.
- Account names are client-supplied and not validated consistently across every server
  writer and Blueprint; registration, entitlement and initial saves are not one atomic
  unit.
- Blueprint store is file-based JSON with atomic per-file writes; multi-record schema
  migrations, cross-process coordination and audit tamper evidence are not implemented.
- Some validation and picker surfaces remain duplicated; Rewards & Economy and Developer
  Mode pickers are not yet consolidated onto the shared selector.
- Documentation is arranged as milestone records plus closure summaries rather than a
  single changelog; some older addenda repeat baselines.

## 8. Work deferred to Phase III

The comprehensive foundation is `docs/architecture/PHASE-III-HANDOVER.md`. Deferred scope:

- Shared persistence, account ownership, transaction boundaries, crash recovery, startup
  recovery and migration tooling across all account files and Blueprint-owned state.
- Account registration and moderation capabilities currently reported unavailable
  (account creation API, password reset, kick/ban/unban), plus live service deployment of
  Blueprint if desired.
- Economy scheduling, build deployment/rollback automation, live operations
  (announcements, scheduled mail, redeem codes, events), extended Developer Mode and
  Player Time Machine UX, custom item feasibility, and items 1 to 3 in the repository
  roadmap.
- Consolidation of remaining selector surfaces and evidence-limited content gaps tracked
  by existing blocker registries. Phase III has not been implemented or started.

## 9. Repository and release readiness

- Repository integrity: branch `feature/phase-ii-blueprint`; `git fsck` clean in prior
  recovery checks; working tree clean before this documentation commit; protected tag
  `pre-blueprint-verified-7779935` and `target/verified-pre-blueprint/` rollback binaries
  preserved.
- Protected saves and deployment artifacts were not modified (2,135 baseline entries
  unchanged). Acceptance stage `env3` ran on isolated loopback ports with independent
  read-only data copies and disposable accounts. Services were stopped after testing;
  recorder last active session closed cleanly at 16:59:12 local on 2026-12-28.
- Acceptance recording and sweep artifacts are preserved twice locally: scratch archive
  and durable gitignored copy `data/checkpoints/phase2-final-acceptance-20261228/` with
  `SHA256SUMS.txt` (1,734 entries, 0 failures).
- Final Phase II commit: this closure documentation commit on top of `b038605`, with code
  implementation commit `8a7bf93`. Recommended annotated tag:
  `phase-ii-accepted-8a7bf93` on the closure commit once the owner authorizes tagging. No
  tag was created, pushed, merged or deployed in this pass.
- Merge/deployment readiness: Phase II code and documentation are ready for owner review
  and merge; server binary accepted by the owner is `6d97f4f6...`; the protected live
  deployment remains on verified binary `7779935` until an explicit deployment decision.
  Phase III must not begin until the owner explicitly authorizes it.

## 10. Final handover

- Phase II is closed and owner-accepted.
- Real-client acceptance of the final claim-state correction is recorded and supported by
  preserved captures and persistence state.
- Full 910-quest regression matches the protected baseline exactly.
- All local changes are committed; nothing is pushed, merged, deployed, or tagged.
- Next owner decisions: merge/deploy disposition, tag placement/name, history screenshot
  decision, Blueprint live deployment timing, and Phase III scope authorization.

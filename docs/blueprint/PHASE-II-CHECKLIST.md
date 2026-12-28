# TINSLEY Phase II - Blueprint implementation checklist

Branch: `feature/phase-ii-blueprint` (created from verified `ab2392a` / code `a115068`).
Protected baseline: tag `pre-blueprint-verified-7779935`, rollback binaries in
`target/verified-pre-blueprint/` (server sha `de527f7a...`). Live private server remains the
verified `7779935` binary while Blueprint is developed and tested on isolated ports.

## P0 - Architecture, safety foundation

- [x] Verify repository/deployment references and create isolated Phase II branch
- [x] Preserve rollback binaries and pre-Phase-II tester state checkpoint
- [x] Architecture audit (`docs/architecture/PHASE-II-AUDIT.md`) and decisions
      (`docs/architecture/ARCHITECTURE-DECISIONS.md`)
- [x] Independent Blueprint backend crate (`crates/tinsley-blueprint`) with its own lifecycle
- [x] Auth, RBAC (owner/admin/gm/readonly), sessions, CSRF, rate limit, audit log
- [x] Blueprint local state store (atomic writes, backups, no secrets in logs/exports)
- [x] Safe administrative mutation boundary: offline requirement + auto-checkpoint for dev edits
- [x] Server integration: admin mail delivery through real mailbox protocol; session registry
- [x] Regression protection: workspace tests, Blueprint API/security tests, server mail tests

## P1 - Usable Blueprint core

- [x] Design system and polished responsive React/TS frontend (Impeccable refinement pass;
      Navy & Antique Gold palette, self-hosted Manrope/Cormorant Garamond/IBM Plex Mono)
- [x] Overview command center with real status/metrics, historical charts and explicit
      unavailable fields
- [x] Players list/detail from real saves
- [x] Visual Game Catalog from authored data + local asset/name enrichment (3,511 entries;
      real local artwork on 3,019 entries (86.0%); explicit fallback tiles for missing assets;
      optional variant grouping, rarity tiers, wrapping category rail)
- [x] Player dossier with portraits, tabs, unit counts, account classification and
      collapsible Developer Mode operations
- [x] Sparrow Post composer/preview/history with real in-game mail delivery
- [x] Developer Mode (elevated, confirmed, checkpointed offline operations)
- [x] Reward policy engine (multipliers, additions/removals/replacements, protected items,
      deterministic precedence, preview) + policy versioning; shared crate `tinsley-policy`;
      server applies `quest`, `quest_completion`, `collection` (other sources preview-only);
      non-mutating draft policy preview (`evaluated_policy: draft|saved`)
- [x] Economy profiles and supported configuration status (supported Vitality fields applied
      by server `stamina_config()`; all other fields reported unsupported)
- [x] Quest inspector read-only diagnostics + export
- [x] Clockwork monitoring/logs with bounded buffers and redaction; 15-second persisted
      metrics history and real SVG charts with null gaps
- [x] Explicit environment indicator (`TINSLEY_BLUEPRINT_ENVIRONMENT`: isolated/staging/live)
      on auth status, overview and shell
- [x] Archive checkpoint list/inspect/verify/create/clone/restore (offline gated); protected
      checkpoints usable as read-only immutable clone sources, restore blocked
- [x] Foundry diagnostics, blockers, recordings, diagnostic bundle export
- [x] Service status and controlled supervisor actions for owned game services
- [x] Persistent audit history
- [x] UI/UX refinement pass (Impeccable): modern premium shell, pages, charts, responsive
      layouts, accessibility / touch targets, real catalog icons extracted to PNG

## P2/P3 - not implemented in this pass

These items are the documented Phase III deferred capability backlog; see
`docs/architecture/PHASE-III-HANDOVER.md` and `PHASE-II-CLOSURE.md`.

- [ ] Advanced economy scheduling, recorder controls, build deployment/rollback workflows.
      Exposed in `/api/capabilities` as unavailable; no fake controls.
- [ ] Extended Developer Mode operations and Player Time Machine UX
- [ ] Live operations (announcements, scheduled mail, redeem codes, events)
- [ ] Custom item feasibility and future extension

## Final hardening, semantic enrichment and acceptance pass

- [x] Native Win32 process/port/host telemetry (`winprobe.rs`): no PowerShell, netstat or
      taskkill subprocesses; parallel bounded service probes; CREATE_NO_WINDOW for remaining
      subprocesses; reliable sampler cancellation, duplicate-worker guard and graceful
      shutdown; isolated owned-child cleanup.
- [x] Service ownership verified against exact configured binary + tracked creation time;
      start/restart/stop exercised against an isolated owned game server (duplicate start
      refused; restart/stop clean up; no visible console windows; no orphan processes).
- [x] Centralized read-only semantic metadata layer (`metadata.rs`, `semantic.rs`,
      `data/blueprint/metadata.json`) generated deterministically from local authored
      tables + `c_en`; coverage and source SHA-256 recorded.
- [x] Quest names/categories/completion, objectives, active/tracked/accepted quests,
      currency names/icons, map locations, terminology and account-class heuristics
      rendered consistently across Overview, Players, Quest Inspector, Rewards, Clockwork
      and Developer surfaces; unresolved values keep explicit technical fallbacks.
- [x] Completed quests are never labelled active; completed step progression is labelled
      `Last recorded`; `Level`/`Stamina`/`basis prefix` replaced with verified terminology
      or explicit heuristic explanations.
- [x] Sidebar branding overflow fixed without hiding overflow or widening the sidebar;
      measured fit inside 252 px (text right edge 228.5 px) and responsive variants kept.
- [x] Impeccable visual/usability pass against rendered screenshots: typography
      readability, wallet/quest density, portrait loading, mobile drawer opacity and
      footer clearance, scroll lock, mobile tab wrapping, telemetry unavailable styling,
      eight-instrument 4×2 grid, chart detail lines.
- [x] Element-level layout audit on 13 routes × 8 widths (1920/1440/1280/1024/768/390 plus
      1152 and 960 effective zoom widths): 104 checks, 0 document overflow, 0 leaking
      elements, 0 clipped text, 0 runtime JS errors.
- [x] Sustained isolated runtime test (106.7 s): 0 visible console windows, 0
      PowerShell/netstat/taskkill processes, 1 sampler worker, service transitions and
      metrics reflected accurately, clean stop with no remaining children.
- [x] Restart continuity check: history preserved 94 → 95 unique monotonic samples after
      restart, one Blueprint process, one sampler start line.
- [x] Reward policy draft preview verified non-mutating (saved v1 and multiplier 1.0
      remain unchanged; draft preview evaluates ×1.5 → 2 items read-only).
- [x] Full isolated 910-quest gameplay compatibility sweep on `04a837b`: 807 passed,
      45 not drivable, 58 not eligible, 0 failed; audit 648 natural, 159 fixture-assisted,
      103 evidence-blocked, 0 unverified; matches protected baseline exactly (13 timing
      retries all passed at 350 ms, originals preserved in provenance).
- [x] Local-only acceptance screenshots copied to gitignored
      `docs/blueprint/screenshots/`; restricted artwork excluded from commits/distribution.

## Verification

- [x] `cargo test --workspace` and `cargo test --workspace --release` (312 passed, 0 failed
      in both profiles: 9 Blueprint unit + 9 auth + 9 data + 6 ops + 7 refinements + 3
      semantic metadata + 12 policy + 257 server; earlier baseline 305)
- [x] Isolated Blueprint server launch, auth/RBAC/CSRF tests, API tests
- [x] Frontend build (`tsc --noEmit`, `npm run build`) + headless browser visual/responsive
      inspection on 14 desktop routes and 12 mobile routes (390 px, zero horizontal
      overflow, zero console errors), plus functional draft-preview browser test
- [x] Cross-process integration (`tools/blueprint/test_blueprint_integration.py`, release
      binaries, isolated stage): SPA serving, mail delivery/claim/persistence exactly once,
      session registry online count/clear, policy file shared schema
- [x] No changes to official client or live verified server; tester accounts preserved
- [x] Documentation set (`docs/blueprint/README.md`, `SECURITY-MODEL.md`,
      `REWARD-POLICY-AND-ECONOMY.md`, `ASSET-PROVENANCE.md`, `VERIFICATION.md`,
      `API-CONTRACT.md`, this checklist; `docs/architecture/*`)
- [x] Incremental commits with clean tree

## Open notes

- The visual reference site was used only as a structural visual reference; its private
  preview was not required or attempted.
- Unavailable gateway capabilities (kick/ban/password reset/account creation, build
  deployment/rollback, economy scheduling) are exposed through `/api/capabilities` as
  unavailable rather than faked.
- Catalog artwork coverage is 86.0% (3,019 of 3,511 entries; 826 local PNGs + 224 private
  exact-path WebP fills). The remaining 492 entries (8 unresolved atlas paths + 484 with
  no authored icon path) keep the explicit fallback tile; no image is fabricated.
- Reward policy sources beyond `quest`, `quest_completion` and `collection` are preview-only
  and listed as such in `REWARD-POLICY-AND-ECONOMY.md`.
- Blueprint state (`data/blueprint/*` except explicitly committed
  `catalog_enrichment.json` and `metadata.json`), artwork under `assets/`/`brand/`,
  local screenshots and checkpoints remain gitignored runtime state.


## Final owner acceptance corrections & closure (2026-12-27)

- [x] Canonical entities artifact generated deterministically (`entities.json`, schema 1, source client version 1.0.1.21); 3,511 raw records accounted for, 1,922 canonical entities, 9 unresolved raw records.
- [x] Canonical catalog + Technical & raw records UI; Characters/Epiphanies/Implements Pieces+Sets; Epiphany hover/focus/touch details.
- [x] Unified canonical selector integrated in Catalog/Sparrow/Welcome/Implement Set Explorer prefill (Rewards & Developer Mode picker consolidation remains Phase III).
- [x] Sparrow Post backend reward validation, duplicate character ownership handling, idempotent character acquisition claim.
- [x] Welcome Mail master template: draft/revisions/activation/disable/enable/test delivery, server ledger and claim tracking.
- [x] Extended rarity/status design tokens applied consistently; build provenance embedded at compile time; old Foundry discrepancy explained and fixed.
- [x] Quest Inspector prioritization and service lifecycle states.
- [x] Drift tooling and official patch-aware metadata foundation.
- [ ] Git history screenshot exposure decision (22 earlier `.webp` screenshots recoverable from history; owner approval required before any rewrite).
- [ ] Phase III shared persistence/database transaction boundaries.
- [x] Automated tests, frontend build, isolated preview and final owner acceptance handover recorded.


## Visual regression and UX restoration closure

- [x] Restored approved Gilded Workshop art-first catalog cards with category-specific presentation (Characters, Epiphanies, Implements pieces/sets, generic items).
- [x] Restored compact horizontal desktop toolbar and counted category rail.
- [x] Epiphany hover, keyboard-focus and touch-revealed effect/stat overlay verified in browser.
- [x] Implements Pieces | Sets browsing, set detail with per-piece art/stats, rarity/level controls, combined stats and full-set Sparrow handoff verified.
- [x] Unified Sparrow Post attachment workflow (legacy raw catalog browser and separate canonical selector retired).
- [x] Shared canonical selector integrated into Game Catalog, Sparrow Post, Welcome Mail, Rewards & Economy, Developer Mode and Implement Set Explorer.
- [x] Mobile layouts, footer visibility and overflow checked; 321 debug/release tests passing; final sweep results in VISUAL-REGRESSION-AND-UX-RESTORATION.md addendum.
- [ ] Real game-client verification for this pass (protocol/API/browser only at that
      time). Later real-client verification was performed by the owner and accepted on
      2026-12-28; see `FINAL-ACCEPTANCE-RECORD.md` and `PHASE-II-CLOSURE.md`.


## Final bugfix, metadata accuracy and UI polish closure

- [x] Epiphany hover/focus/touch overlay lifecycle corrected; modal open/close, category navigation and filtering clear overlay state.
- [x] Equipment set artwork derived from verified member equipment; 16 showcase-icon corrections retained in technical provenance.
- [x] Set catalog cards rotate member artwork with crossfade, stagger, hover/focus pause, offscreen pause, timer cleanup and reduced-motion static fallback.
- [x] Set detail headers show a 2x2 member composition; set rarity labels show Rarity 1-5 and detail header tracks selected rarity.
- [x] Centralized description resolver validates units/arity, resolves plural localization syntax and rejects incompatible C_MainEquipmentTable fallbacks.
- [x] Cinderella Lv 60 resolves to sibling-consensus 15s/24% with rejected 80%/100% fallback preserved in provenance.
- [x] Séance Whispers set bonus resolves consistently at 20.2% from equipped member consensus; 28.8% conflicting set records are explicitly retained.
- [x] Catalog description audit recorded before/after: 2,784 inspected, 258 malformed -> 0, 219 literal plural -> 0, remaining explicit unresolved 21501011.
- [x] Unified selector collapses technical provenance and simplifies fixed-rarity character configuration.
- [x] Welcome Mail uses themed selects and shared Sparrow Post postcard with draft/not-sent semantics; disposable-account lifecycle tests pass.
- [x] Final Rust debug/release tests, frontend build, Python resolver tests, drift check and 910-quest sweep (see FINAL-BUG-FIX-AND-POLISH.md addendum).
- [ ] Real game-client verification for this pass (protocol/API/browser only at that
      time). Later real-client verification was performed by the owner and accepted on
      2026-12-28; see `FINAL-ACCEPTANCE-RECORD.md` and `PHASE-II-CLOSURE.md`.

## Phase II closure (owner sign-off, 2026-12-28)

- [x] Owner accepted `b574497` behaviors after real-client verification, including mail
      delivery/red-dot, character acquisition, constellation red-point/achievement,
      continued-scroll selector, full sets, broadcasts, Welcome Mail and Service Ledger.
- [x] Owner accepted the `8a7bf93` mail claim-state correction after final real-client
      verification; captures 9 to 12 preserved and reconstructed in
      `FINAL-ACCEPTANCE-RECORD.md`.
- [x] Claim-state root cause proven from capture evidence; server pagination contract,
      idempotent repeat-claim reply and `mail_state_lock()` documented and regression-tested.
- [x] Full 910-quest isolated sweep on closure tree `b038605` with pinned `8a7bf93` server
      binary: 807 passed, 45 not drivable, 58 not eligible, 0 failed; audit 648 natural,
      159 fixture-assisted, 103 evidence-blocked, 0 unverified; exact baseline match.
- [x] Automated workspace verification 378 passed debug and release; Blueprint integration,
      frontend build, acceptance environment tests, data validation, drift check and
      protected-save check passed (`VERIFICATION.md` closure section).
- [x] Final acceptance recording stopped gracefully; evidence preserved with 1,734-file
      durable manifest, 0 hash failures; previous evidence untouched.
- [x] Phase II closure report, acceptance record, PROTOCOL/API/SECURITY/ADR updates and
      Phase III handover (`docs/architecture/PHASE-III-HANDOVER.md`) committed locally.
- [x] Repository clean before closure commit; no push, merge, deploy, tag, or Phase III
      work. Recommended tag recorded in `PHASE-II-CLOSURE.md`.
- [ ] Git history screenshot exposure decision remains owner-pending for public
      distribution only; not a Phase II blocker.
- [ ] Phase III shared persistence/transaction boundaries remain deferred to Phase III.

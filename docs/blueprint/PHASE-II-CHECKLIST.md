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
      real extracted icons on 2,278 entries; explicit fallback tiles for missing assets;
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

- [ ] Advanced economy scheduling, recorder controls, build deployment/rollback workflows.
      Exposed in `/api/capabilities` as unavailable; no fake controls.
- [ ] Extended Developer Mode operations and Player Time Machine UX
- [ ] Live operations (announcements, scheduled mail, redeem codes, events)
- [ ] Custom item feasibility and future extension

## Verification

- [x] `cargo test --workspace` and Blueprint-specific tests (305 passed, 0 failed in
      both debug and release after the UI refinement backend pass; earlier 297 baseline)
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
- Catalog icon coverage is 64.9% (2,278 of 3,511 entries; 824 extracted PNGs). The other
  783 ItemUI rows reference textures missing from the recorded unpacked dump and keep
  explicit fallback tiles; no image is fabricated or downloaded.
- Reward policy sources beyond `quest`, `quest_completion` and `collection` are preview-only
  and listed as such in `REWARD-POLICY-AND-ECONOMY.md`.
- Blueprint state (`data/blueprint/*` except committed `catalog_enrichment.json`) and
  checkpoints remain gitignored runtime state.

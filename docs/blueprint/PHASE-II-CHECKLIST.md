# TINSLEY Phase II — Blueprint implementation checklist

Branch: `feature/phase-ii-blueprint` (created from verified `ab2392a` / code `a115068`).
Protected baseline: tag `pre-blueprint-verified-7779935`, rollback binaries in
`target/verified-pre-blueprint/` (server sha `de527f7a…`). Live private server remains the
verified `7779935` binary while Blueprint is developed and tested on isolated ports.

## P0 — Architecture, safety foundation

- [x] Verify repository/deployment references and create isolated Phase II branch
- [x] Preserve rollback binaries and pre-Phase-II tester state checkpoint
- [ ] Architecture audit (`docs/architecture/PHASE-II-AUDIT.md`) and decisions
- [ ] Independent Blueprint backend crate (`crates/tinsley-blueprint`) with its own lifecycle
- [ ] Auth, RBAC (owner/admin/gm/readonly), sessions, CSRF, rate limit, audit log
- [ ] Blueprint local state store (atomic writes, backups, no secrets in logs/exports)
- [ ] Safe administrative mutation boundary: offline requirement + auto-checkpoint for dev edits
- [ ] Server integration: admin mail delivery through real mailbox protocol; session registry
- [ ] Regression protection: workspace tests, Blueprint API/security tests, server mail tests

## P1 — Usable Blueprint core

- [ ] Design system and polished responsive React/TS frontend (Impeccable skill unavailable;
      equivalent professional UI/UX principles applied; Navy & Antique Gold palette)
- [ ] Overview command center with real status/metrics and explicit unavailable fields
- [ ] Players list/detail from real saves
- [ ] Visual Game Catalog from authored data + local asset/name enrichment
- [ ] Sparrow Post composer/preview/history with real in-game mail delivery
- [ ] Developer Mode (elevated, confirmed, checkpointed offline operations)
- [ ] Reward policy engine (multipliers, additions/removals/replacements, protected items,
      deterministic precedence, preview) + policy versioning
- [ ] Economy profiles and supported configuration status
- [ ] Quest inspector read-only diagnostics + export
- [ ] Clockwork monitoring/logs with bounded buffers and redaction
- [ ] Archive checkpoint list/inspect/verify/create/clone/restore (offline gated)
- [ ] Foundry diagnostics, blockers, recordings, diagnostic bundle export
- [ ] Service status and controlled supervisor actions for owned game services
- [ ] Persistent audit history

## P2/P3 — pending after core verification

- [ ] Advanced economy scheduling, recorder controls, build deployment/rollback workflows
- [ ] Extended Developer Mode operations and Player Time Machine UX
- [ ] Live operations (announcements, scheduled mail, redeem codes, events)
- [ ] Custom item feasibility and future extension

## Verification

- [ ] `cargo test --workspace` and Blueprint-specific tests
- [ ] Isolated Blueprint server launch, auth/RBAC/CSRF tests, API tests
- [ ] Frontend build + browser visual/responsive/accessibility inspection
- [ ] No changes to official client or live verified server; tester accounts preserved
- [ ] Documentation set (`docs/blueprint/*`, `docs/architecture/*`) and startup guide
- [ ] Incremental commits with clean tree

## Open notes

- Impeccable skill is not installed in this environment; reported explicitly and replaced
  with equivalent professional UI/UX design/review practice.
- Silver Palace Build reference site is treated as visual reference only; private preview
  not required and not attempted.
- Unavailable gateway capabilities (kick/ban/password reset/account creation) are exposed
  through `/api/capabilities` as unavailable rather than faked.

# BLUEPRINT — The Gilded Workshop (design contract and module rules)

Approved 2026-12-27. This is a replacement visual world for the Tinsley Administration Suite. Preserve product truth, routes, API contracts, auth/RBAC, Developer Mode safeguards, audit behavior, confirmations and real data. No simulated production metrics or nonfunctional controls.

## The direction

**The Gilded Workshop**: a modern premium game companion and professional control plane built around Tinsley's engineering identity. Victorian mechanical engineering, precision instruments and technical drawings, restrained Art Deco geometry, and efficient infrastructure administration. It must read as a modern, practical tool, not a historical document or fantasy website.

Pinned identity:

- BLUEPRINT
- Tinsley Administration Suite
- Engineer your own world.

Pinned palette:

- Midnight `#101824`
- Steel Navy `#1A2737`
- Antique Gold `#C6AE7D`
- Ivory `#E4EAF2`
- Slate `#91A1B6`

Derived ink/panel tones are defined in `styles-workshop.css` as `--w-*`, `--surface*`, `--line*`, `--w-brass*`. Use the tokens, not new brand hues. Status hues stay muted and semantic.

## Typography

- Display (selective): `var(--font-condensed)` = Barlow Condensed. Page titles, major section/card titles, large verdicts, entity/card names, and large data figures. Never long body copy.
- Interface/body: `var(--font-sans)` = Manrope. Operational labels, tables, forms, paragraphs.
- Data/IDs/timestamps: `var(--font-mono)` = IBM Plex Mono.
- Brand lockup: `var(--font-display)` = Cormorant Garamond, used only by the brand components.

Do not set every label to uppercase. Small tracked labels are fine where they carry hierarchy; card names, buttons, help text and row content should use normal case.

## Brand components (parent-owned; do not edit)

`src/components/Brand.tsx` exports:

- `BrandEmblem` — the owner-commissioned engineering compass emblem. Use it as the standalone mark, favicon source, login watermark, topology core.
- `BrandLogo` — full horizontal lockup for sidebar and login.
- `BrandWordmark` — text-only fallback.

Never replace the emblem with a letter B or another generic lettermark.

## Shared visual language

- Canvas: Midnight with a faint drafting-grid pattern; panels are layered Steel Navy gradients with 1px warm/cool hairlines and 14 to 18px radii.
- Gold is for rules, active markers, key figures, focus, verified states and small accents. Do not flood large surfaces with gold.
- Condensed display type is a signature, not a blanket. Keep operational tables readable at 12 to 13px and headings clearly differentiated.
- Use artwork purposefully: Catalog art-first cards and detail inspector, Players dossier portraits/inventory, Sparrow postcard/attachment preview, Login cinematic hero. Do not put imagery behind operational tables or every surface.
- Avoid decorative overload: no wall of corner brackets, no all-caps paragraphs, no repeated ornamental dividers, no glassmorphism, no neon, no nested cards.
- Motion is restrained: hover art response, gold focus/rule, drawer slide; respect reduced motion.
- Every module must work at 1440px and 390px with no horizontal overflow, and keep loading, empty and error states intact.

## Shared classes already restyled in `styles-workshop.css`

Global overrides apply automatically to legacy classes: `.card`, `.card-head`, `.card-title`, `.card-body`, `.page-head`, `.page-title`, `.page-desc`, `.page-actions`, `.btn*`, `.input`, `.select`, `.textarea`, `.field*`, `.segmented*`, `.tabs`, `.tab`, `.pill*`, `.table*`, `.kv*`, `.disclosure`, `.alert*`, `.modal-*`, `.empty-state`, `.toast`, `.env-badge`, `.dev-chip`, `.sidebar`, `.topbar`, `.nav*`, `.login-*`, `.ws-*`.

Workers may add their own module classes in their assigned `styles-workshop-<module>.css` file. Do not edit `styles-workshop.css`, `styles.css`, `styles-catalog.css`, `styles-workflows.css`, `styles-ops.css`, `styles-records.css`, or another worker's files. Do not edit `ui.tsx`, `Brand.tsx`, `Sidebar.tsx`, `Topbar.tsx`, `Shell.tsx`, `App.tsx`, `Login.tsx`, `Overview.tsx`, `main.tsx`, `router.ts`, or backend code.

## Module assignments

Each worker should read the current page, preserve every working interaction and API call, and replace the visual structure and module CSS for their pages. New DOM is allowed and expected where it produces a more distinctive, usable composition. Preserve all copy that states real limitations, missing gateway capabilities, confirmation requirements, audit effects and role restrictions.

### Catalog
Files: `web/src/pages/Catalog.tsx`, `web/src/components/CatalogBits.tsx`, `web/src/styles-workshop-catalog.css` (plus legacy `styles-catalog.css` only if strictly needed; prefer the new file).

- Art-first Game Catalog: responsive collector-card grid that uses the real `icon_url` from the API and a clear typographic fallback only when absent. Never fabricate artwork. Local assets are served from `/api/catalog/assets/...` by the existing response; do not hotlink external sites.
- Keep category rail, search, sort/pagination, variant grouping toggle (off by default; grouping only folds same-name items on the current page), rarity labels/treatments, selection tray, detail inspector/drawer, provenance and related items.
- Rarity uses Navy/Gold tonal treatment plus explicit label text, not a rainbow of pills.
- Detail inspector should feel like an artifact dossier: large art plate on one side, identity/rarity/category facts and provenance on the other, actions clear, with a close control.
- Compact, efficient browsing: show counts clearly, keep cards selectable, make checkboxes/hover/selected states obvious, avoid excessive card chrome.
- Mobile: 2 readable columns for art cards at 390px, filters in a compact scrollable or collapsible strip, no overflow.

### Players
Files: `web/src/pages/Players.tsx`, `web/src/components/AccountPicker.tsx`, `web/src/components/DevGrantDialog.tsx`, `web/src/styles-workshop-players.css`.

- Player casefile/dossier: roster/account picker; selected player dossier with character portrait where available from the API, real character name/id, account classification, progression summary, wallet, inventory grid with icons, mail/claims and dev actions.
- Visual inventory: show item icons/stacks in a compact visual grid/list with counts and names, not only raw IDs. Keep wallet/summary tiles readable and not orphaned.
- Developer Mode affordances remain locked unless unlocked; disabled panels must be quiet and secondary, not dominant. Keep every confirmation and warning intact.
- Mobile: portrait and dossier stack cleanly; tab strip scrolls or wraps; wallet grid balanced; no overflow.

### Sparrow Post
Files: `web/src/pages/Sparrow.tsx`, `web/src/styles-workshop-sparrow.css`.

- Correspondence workspace: composer plus a letter/postcard preview and delivery history. Use a restrained postcard/envelope treatment (wax-seal style emblem) for the preview; keep compose form serious and readable.
- Visual attachment selection: let operators browse catalog items with their real icons in a picker/drawer or inline grid, search/filter, choose multiple attachments and quantities, and show selected items as compact chips/rows with icons. Preserve manual item ID entry if it exists and all validation limits.
- Keep preview, send confirmation, mail history, claim status, errors, loading/empty states and capability notices. No fabricated mail content.

### Rewards & Economy
Files: `web/src/pages/Rewards.tsx`, `web/src/pages/EconomyPanel.tsx`, `web/src/styles-workshop-rewards.css`.

- Rewards: clean "policy workshop" with a calibrated settings surface for the saved policy and draft preview; show evaluated policy/saved version clearly, preview results as a calculation ledger (inputs to outputs, held/capped notes), draft vs saved state and reset/save actions.
- Economy panel: profiles/versioned config/activation with readable controls and ledger/table surfaces. Preserve all validation, warnings and API behavior.
- Avoid generic form card walls. Mobile no overflow.

### Quests
Files: `web/src/pages/Quests.tsx`, `web/src/styles-workshop-quests.css`.

- Read-only quest inspector as a field plan: account selector, task list with clear status, task detail timeline/steps, condition/blocker evidence, export/copy actions. Keep technical collapse and existing static classification truthful. Preserve all loading/error/empty states.
- Mobile no overflow; keep tables/technical data scrollable inside containers.

### Ops (Clockwork + Services)
Files: `web/src/pages/Clockwork.tsx`, `web/src/pages/Services.tsx`, `web/src/styles-workshop-ops.css`.

- Clockwork: real telemetry, monitor status, log tail/filters, export. Use precise instrument-style panels and readable log viewer; no simulated values.
- Services & Builds: meaningful service topology/status for controlled lifecycle, build posture and unavailable gateway capabilities. Show controls honestly disabled/unavailable with reasons; preserve confirmations and audit messaging. Use compact ledgers and status panels, not three equal cards.
- Mobile no overflow.

### Records (Archive + Foundry)
Files: `web/src/pages/Archive.tsx`, `web/src/pages/Foundry.tsx`, `web/src/styles-workshop-records.css`.

- Archive: vault ledger: checkpoints, protected immutable source badges, clone/restore forms and gated destructive actions, manifest/integrity inspection. Make protected state and verification prominent but not gaudy. Preserve typed confirmation and offline gateway gating.
- Foundry: technical blueprint sheet: datasets, blockers, recordings, diagnostics. Dense readable evidence tables/notes with severity and status, diagnostic bundle button. Preserve all limitations and data.
- Mobile no overflow, scrollable tables.

### Admin (Audit + Settings)
Files: `web/src/pages/Audit.tsx`, `web/src/pages/Settings.tsx`, `web/src/styles-workshop-admin.css`.

- Audit: dense chronological ledger; filters/toolbar; timestamps should be unambiguous (visible date/time, timezone and seconds where data supports it; if changing formatting, keep precise values in title/tooltip). No artwork, minimal decoration.
- Settings: environment strip, admin account management, password change, role-permission matrix and capability filter. Clean register/ledger surfaces; keep all validations and safeguards.
- Mobile no overflow, scrollable admin tables.

## Acceptance for every worker

1. Preserve all existing API calls, state, role checks, ConfirmDialog usage, toasts and disabled semantics.
2. No backend edits, no shared-file edits listed above, no new dependencies unless unavoidable (ask parent).
3. Use only local real data and existing endpoints. Never fabricate item/character art, metrics, rewards, capabilities or account state.
4. Keep copy in English; no game/company names, third-party domains or environment-local paths in tracked source.
5. Run `npx tsc --noEmit` from `crates/tinsley-blueprint/web` and fix errors in your files. Do not start long-lived servers.
6. Report files changed, visual changes, preserved behaviors, and any residual risk.

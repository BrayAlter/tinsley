# BLUEPRINT UI/UX refinement brief

Status: active working brief for the Impeccable refinement pass on branch
`feature/phase-ii-blueprint`. Baseline checkpoint: tag `blueprint-pre-ui-refinement`
(`331250e`). Backend, API integrations, auth/RBAC, safeguards and functionality are
preserved; this pass changes presentation, organisation and approved UX gaps only.

## Product and visual direction

- Product: **BLUEPRINT - Tinsley Administration Suite**. Tagline: **Engineer your own world.**
- Audience: the owner and trusted operators administering a premium game server.
- Direction: modern, premium game developer administration suite, modern first, with
  restrained Victorian and engineering-inspired elegance. Do not copy the reference site.
- Pinned palette:
  - Midnight Navy `#101824` (canvas)
  - Steel Navy `#1A2737` (elevated surface)
  - Antique Gold `#C6AE7D` (accent: primary actions, active selection, state indicators only)
  - Ivory `#E4EAF2` (primary text)
  - Slate `#91A1B6` (secondary text and quiet metadata)
- Allowed derived neutral layers for depth and hierarchy, dark navy/slate family only.
- No excessive gradients, glassmorphism, decorative cards, generic AI dashboard styling,
  or gratuitous animation. No gradients on text. No nested cards.

## Typography

Self-hosted fonts are in `web/src/fonts.css` and `web/public/fonts/`:
- `--font-sans: 'Manrope', ...`: default for all operational content, headings, buttons,
  tables, labels, statistics, item names, navigation.
- `--font-display: 'Cormorant Garamond', ...`: selective branding and editorial accents
  only (wordmark/tagline, login statement, one editorial page title accent at most).
- `--font-mono: 'IBM Plex Mono', ...`: IDs, code, hashes, timestamps and technical values
  only, never as decoration.

Tighter fixed rem scale (1.125 to 1.2 steps), no fluid clamp headings. Remove decorative
eyebrow/kicker labels above headings (for example standalone WORLD / COMMAND CENTER labels).
Keep one-line page purpose copy; move long technical/provenance explanations into
expandable disclosure or tooltips. Body measure 65 to 75ch.

## Surfaces, layout, components

- Use surface layering and spacing for hierarchy instead of repeated same-size bordered
  boxes. Open sections, dividers, quiet inset wells and fewer dominant cards.
- Avoid one-sided accent borders/stripes on rounded boxes (detector finding `side-tab`).
  Use full borders, tinted fills, or icon/label leading marks.
- Clear visual distinction between primary content, secondary controls and technical
  metadata (smaller, lower contrast, mono where appropriate, tooltips for raw IDs).
- Buttons: one gold filled primary action per view; quiet outline/ghost secondary actions;
  destructive actions use danger styling and existing typed confirmation dialogs.
- Inputs/selects: consistent 36 to 40px control height, visible focus ring, clear hover,
  disabled and error states. Maintain accessible contrast (body >=4.5:1).
- Tables: cleaner row rhythm, sticky or clear headers where helpful, calm hover, secondary
  technical columns quieter, horizontal scroll on narrow screens.
- Dialogs/drawers: use existing accessible Modal/ConfirmDialog patterns; keep keyboard
  focus trap and Escape. Tooltips via title attributes or existing patterns where needed.
- Motion: 150 to 250ms state transitions only; respect prefers-reduced-motion.
- Keep existing routes, navigation targets, capability gating and workflow safeguards.

## Environment indicator

Backend derives environment from explicit `TINSLEY_BLUEPRINT_ENVIRONMENT` configuration:
`isolated` (default, label "Isolated development"), `staging` ("Staging"), `live`
("Live Tinsley"). It is exposed in `/api/auth/status` and `/api/overview` as:

```json
"environment": {
  "id": "isolated",
  "label": "Isolated development",
  "description": "Staged data and isolated services; no live player impact.",
  "is_live": false
}
```

Frontend must show a persistent, clearly visible environment indicator in the shell
(top bar and login screen) and in destructive confirmation dialogs. Isolated/staging use a
muted slate/amber treatment; live uses a distinct live badge. Never infer environment from
ports in the frontend.

## Backend API additions for this pass

1. `POST /api/rewards/preview` accepts optional `policy` (the full draft `RewardPolicy`
   object). When present, the backend validates and evaluates that draft with the shared
   `tinsley-policy` engine without saving or auditing it. Response keeps existing fields
   (`original`, `effective_multiplier`, `per_item`, `additions`, `removals`,
   `replacements`, `final`, `policy_version`, `warnings`) and adds:
   - `evaluated_policy`: `"draft"` or `"saved"`
   - `saved_policy_version`: active saved version number
   When `policy` is omitted, behavior is unchanged (evaluates saved policy). Invalid draft
   policy returns HTTP 400 and never mutates state.
2. `GET /api/monitor/history?minutes=60` returns real samples collected while Blueprint
   runs (15s interval, in-memory ring and persisted JSONL). Response:
   `{samples:[{ts_ms, cpu_percent, memory_mb, online_players, gateway_latency_ms}],
   interval_seconds, retention_minutes, generated_at_ms, notes:[...]}`.
   Missing measurements are `null`, never fabricated. Charts show actual points only.
3. `/api/players` list items include `account_class`: `"player" | "tester" | "synthetic"`
   and `account_class_basis` (for example `"prefix"`), used for optional filter chips.
   Player detail may include `map_name` / `active_task_name` where authored mapping exists;
   otherwise IDs remain visible as secondary technical data.
4. Archive checkpoint summaries/detail may include `protected` and `source_immutable`
   metadata. Cloning from a protected checkpoint reads it as an immutable source and never
   writes, replaces or deletes the source. Existing restore safeguards remain.

## File ownership (parallel workers)

Do not edit files owned by another worker. Keep shared interfaces stable.

- Core: `src/fonts.css` (already added, keep), `src/styles.css`, `src/main.tsx`,
  `src/App.tsx`, `src/session.ts`, `src/api.ts`, `src/types.ts`, `src/normalize.ts`,
  `src/components/{Shell,Sidebar,Topbar,Icons,ui,Modal,ConfirmDialog,Toast,CommandPalette,DevModeModal,ErrorBoundary,DataValue,NumberField}.tsx`,
  `src/pages/{Login,Overview,Settings}.tsx`.
- Catalog/Players: `src/pages/{Catalog,Players}.tsx`,
  `src/components/{CatalogBits,AccountPicker,DevGrantDialog}.tsx`, `src/styles-catalog.css`.
- Workflows: `src/pages/{Sparrow,Rewards,EconomyPanel,Quests}.tsx`, `src/styles-workflows.css`.
- Operations: `src/pages/{Clockwork,Archive,Services}.tsx`, `src/styles-ops.css`.
- Records: `src/pages/{Foundry,Audit}.tsx`, `src/styles-records.css`.

All page CSS files are already imported in `main.tsx` after `styles.css`; scope selectors
with page-specific prefixes or `.page-*` scopes to avoid collisions. Use CSS custom
properties defined by Core (`--bg`, `--surface`, `--surface-2`, `--surface-3`, `--gold`,
`--gold-soft`, `--gold-bright`, `--ivory`, `--slate`, `--text`, `--text-2`, `--muted`,
`--faint`, `--line`, `--line-strong`, `--ok`, `--warn`, `--danger`, `--info`, `--font-sans`,
`--font-display`, `--font-mono`, radius and spacing tokens).

## Acceptance checks

- All 12 pages remain functional against the Phase II backend; no mock data or fake
  controls; capability gating preserved.
- `npx tsc --noEmit` and `npm run build` pass.
- Desktop 1440x1000 and mobile 390x844 visually verified; no horizontal overflow,
  clipped controls or unreadable contrast.
- Keyboard focus visible, dialogs escapable, tables scroll on mobile.
- No external network assets at runtime (fonts and icons are same-origin/inline).

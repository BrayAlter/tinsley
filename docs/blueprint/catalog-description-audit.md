# Catalog description audit (before / after)

Before artifact: `3f7e4dfe8b8e4777893aa7ca6c4b66a6b6c0e7bf5cd1ff83abf9dd674a250a1b`
After artifact: `229793986ff1fcbfdf42bf600e2615ecfcba2198836d05ba702daf186f8e0be5`

| Metric | Before | After |
|---|---:|---:|
| Descriptions inspected (raw) | 2784 | 2784 |
| Malformed resolved units/placeholders | 258 | 0 |
| Literal `\|plural(...)` in resolved text | 219 | 0 |
| Unresolved params status (raw) | 2 | 0 |
| Invalid params status (raw) | 0 | 1 |
| Variant-inconsistent entities | 32 | 5 |
| Sibling consensus resolved records | 0 | 29 |
| Set effect conflicts explicitly retained | 0 | 20 |
| Set artwork corrections (showcase -> member) | 0 | 16 |

Raw localized templates containing `plural(...)` constructs: 220 before / 220 after (source templates retained).

Malformed resolved-text breakdown:

| Category | Before | After |
|---|---:|---:|
| double_percent | 22 | 0 |
| percent_seconds | 17 | 0 |
| literal_plural | 219 | 0 |
| residual_placeholder | 0 | 0 |
| unresolved_localization_syntax | 0 | 0 |

Remaining explicitly unresolved descriptions:

- `21501011` Sulfonate: invalid_params — duration_unit_conflict: template supplies seconds, param carries '%': param{2}='11%' next='s'

Explicit regression cases:

| Case | Before | After |
|---|---|---|
| Cinderella Lv 60 (`72805175`) | `Ultimate DMG dealt to an enemy applies Miracle Fade to the target for 80%s. CRITs landed on enemies affected by Miracle Fade increase Ignis DMG by 100%%.` | `Ultimate DMG dealt to an enemy applies Miracle Fade to the target for 15s. CRITs landed on enemies affected by Miracle Fade increase Ignis DMG by 24%.` |
| Cinderella Lv 1 (`72500017`) | `Ultimate DMG dealt to an enemy applies Miracle Fade to the target for 15s. CRITs landed on enemies affected by Miracle Fade increase Ignis DMG by 24%.` | `Ultimate DMG dealt to an enemy applies Miracle Fade to the target for 15s. CRITs landed on enemies affected by Miracle Fade increase Ignis DMG by 24%.` |
| Séance Whispers set (`implement-set:12`) | `If the holder's Ultimate Charge Efficiency is 125% or more, using a Tactical Assault increases the Resonance CRIT Multiplier of all characters in the team by 28.8% for 50s.` | `If the holder's Ultimate Charge Efficiency is 125% or more, using a Tactical Assault increases the Resonance CRIT Multiplier of all characters in the team by 20.2% for 50s.` |
| Forgive Me... (`71705124`) | `Séance Whispers (Accessory) Set of 4: If the holder's Ultimate Charge Efficiency is 125% or more, using a Tactical Assault increases the Resonance CRIT Multiplier of all characters in the team by 20.2% for 50s.` | `Séance Whispers (Accessory) Set of 4: If the holder's Ultimate Charge Efficiency is 125% or more, using a Tactical Assault increases the Resonance CRIT Multiplier of all characters in the team by 20.2% for 50s.` |

Corrected parameter provenance: see `after.sibling_consensus_resolved`, `after.set_effect_sources`, `after.set_artwork_corrections` and `regression_cases.cinderella_lv60.after_resolution` in the JSON report.

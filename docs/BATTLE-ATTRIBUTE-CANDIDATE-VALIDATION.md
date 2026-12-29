# Battle attribute candidate validation (2026-12-26)

## Sources
- Official recording log: `recordings/official/20261225-203913-official/server/mitm-1798202407-1.log`
  - SHA-256 `cc05256a5d2f393aba56c536a9bd531ea8a40d047e0244c0d036206284f0d914`
  - session metadata client version `1.0.1.21`, role `<official-role-id>`, world `976`.
- Extractor: `tools/capture/extract_battle_rows.py` (row decryption/decoding); validation tool `tools/capture/promote_battle_candidates.py`.

## Result
- 469 row occurrences, 35 distinct AttributeIDs, 0 decrypt failures, 0 ID mismatches, 0 conflicting repeats.
- 23 existing rows matched field-for-field and were left unchanged.
- **12 new rows promoted** into local `data/battle_attributes.json`:
  `5, 103, 30010, 33002, 33003, 35002, 35003, 36001, 38002, 39001, 75001, 78002`.
- The 13th previously recovered candidate is `AttributeID 6` (row ID `6101`), which was already installed before this batch; there are **no remaining unpromoted candidates** from the 13. Current dataset has **41 rows**.
- Missing IDs `102, 1106, 34001, 34002, 34003` are absent from the official O log and remain unsupported; no sibling cloning or fabrication was performed.

## 36002 provenance clarification (2026-12-29)
The 12 promoted IDs above include `36001`, not `36002`. A historical handoff
conflated the Session 02 requested/missing ID `36002` with the promoted `36001`;
no dataset revision or runtime staging mismatch was found. All 41-row dataset
copies (repo, runtime stage, 11 archives and evidence copies) contain `36001`
and omit `36002`; current `data/battle_attributes.json` SHA-256 is
`21de4c5a54424287dd4f22ef7400d9221de19ba875b8d5fee405f081f74b17ff`. See
`docs/architecture/G4-S02-DATASET-PROVENANCE-AUDIT.md`. `36002` remains an
evidence-blocked missing authored row and must not be fabricated.

## Conformance checks applied
Each promoted row has `AttributeID` matching the request ID, `AttributeGrowthID=101`, an explicit `ID` field, and the exact 40-key official object shape. Serialization/scaling matches the existing installed rows and official 20909 replay tests. The dataset is local (data/ is gitignored); the promotion tool and regression test are committed. `test_dungeon_enemy_rows.py` passes on the deployed server after promotion.

## Cross-version note
The candidates were decoded from the official 1.0.1.21 session; the private server manifest targets client 1.0.1.16. The row key set, growth ID, and ID conventions are identical to existing installed rows from the same extractor family, so they are compatible with the current server row codec. Full official-client 1.0.1.16 conformance for the new rows still needs real-client verification through the normal battle loading path; it is not claimed here.

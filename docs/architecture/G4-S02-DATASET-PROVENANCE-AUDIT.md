# G4-S02 Dataset Provenance Audit: Attribute ID 36002 vs 36001

Date: 2026-12-29. Scope: read-only dataset versioning, provenance, staging and
documentation integrity audit. No dataset rows were added, removed, modified or
fabricated, and no owner account or database state was changed.

## Question

A historical inconsistency was reported: commit `46da4ca` was described as
including attribute ID `36002` among the 12 validated dataset additions, while
Session 02 reported `36002` as unavailable.

## Result

**Supported conclusion: documentation/handoff conflation of `36001` with
`36002`; not a dataset revision regression or runtime staging mismatch.**

Commit `46da4cacf9917692e82d3d6b42a2bb59eefcea53` ("battle data: promote 12
validated official attribute candidates; add validation tool and regression
test") touches only three documentation/tool files. Its recorded promoted list
is:

`5, 103, 30010, 33002, 33003, 35002, 35003, 36001, 38002, 39001, 75001, 78002`

It does not contain `36002`. The same list is present in:

- `docs/QUEST-IMPLEMENTATION-CHECKLIST.md` (line 132 at `46da4ca`; current line 212)
- `tools/capture/test_battle_candidates.py` at `46da4ca`, where `PROMOTED`
  contains `36001` and `MISSING` contains `102, 1106, 34001, 34002, 34003`
- `docs/BATTLE-ATTRIBUTE-CANDIDATE-VALIDATION.md` lines 12-15 (created in
  `f6e11c3`), which records the 12 promoted IDs including `36001` and describes
  the missing IDs without `36002` as an added row.

The promoted additions are existing 29 rows plus the 12 listed IDs, giving 41
rows. `data/battle_attributes.json` contains `36001` and does not contain
`36002`. Session 02's observation that `36002` was requested and unavailable is
therefore consistent with the dataset, not contradictory to a dataset rollback.

## Exact dataset evidence and hashes

| Artifact | Location / reference | Result | SHA-256 |
|---|---|---|---|
| Battle attribute dataset | local `data/battle_attributes.json` | 41 rows; `36001` present; `36002` absent | `21de4c5a54424287dd4f22ef7400d9221de19ba875b8d5fee405f081f74b17ff` |
| Battle dataset pre-promotion backup | local `data/battle_attributes.json.bak_candidates12` | 29 rows; neither `36001` nor `36002` | `f7f08ede4140a697...` |
| Encounter reward mapping | local `data/encounter_rewards.json` | `{battle_to_cfg:{100100102:20688}}` | `9b1a297183fd1bdfa85f7d26a4ba9046a253cc9a1c16a8b0a6372860c4a1c3e2` |
| Embedded encounter mapping | `crates/tinsley-server/assets/encounter_rewards.json` | byte-identical mapping | `9b1a297183fd1bdfa85f7d26a4ba9046a253cc9a1c16a8b0a6372860c4a1c3e2` |
| Runtime stage dataset | `g4-realclient/stage/data/battle_attributes.json` | 41 rows; `36001` present; `36002` absent; identical hash | `21de4c5a54424287dd4f22ef7400d9221de19ba875b8d5fee405f081f74b17ff` |
| Archived stages | 11 stage archives from 2026-12-28/29 | all 41 rows; `36001` present; `36002` absent | all `21de4c5a54424287...` |
| Evidence stage copies | 36 evidence/live/parity/sweep directories | all 41 rows; `36001` present; `36002` absent | — |
| Historical generated-data note | `docs/GENERATED-DATA.md:47` | stale 18-row-era hash `51f8e09e7713dd55...`; matches `.bak_rows` | `51f8e09e7713dd55...` |
| Historical pre-promotion backups | `.bak`, `.bak_rows`, `.bak_s4`, `.bak_42002`, `.bak_attr6` | 11, 18, 24, 23, 28 rows; none contain `36002` | see local backup files |

Exact historical-source references:

- Commit `46da4cacf9917692e82d3d6b42a2bb59eefcea53` (no `data/` file; data is
  gitignored). Blob hashes reported by the audit: checklist `6abffb91...`,
  promotion tool `613832b2...`, regression test `b3b9630b...`.
- `docs/BATTLE-ATTRIBUTE-CANDIDATE-VALIDATION.md`: source official recording log
  SHA-256 `cc05256a5d2f393aba56c536a9bd531ea8a40d047e0244c0d036206284f0d914`
  (client version `1.0.1.21`, world `976`); 469 occurrences, 35 distinct
  AttributeIDs, 0 decrypt failures, 0 conflicts; 23 existing matched; 12 promoted.
- The 13-candidate provenance (including `AttributeID 6`, row `6101`) does not
  include `36002`; no remaining unpromoted candidates from that set.

## Remaining unknowns

- Session 02's `36002` request is recorded in the Session 02 closeout
  documentation; the preserved Session 02 reconstruction artifacts record
  20908/20909 counts but not decoded request bodies in the inspected copies, and
  raw recordings were not opened during this provenance audit.
- The scratch `official_candidates12.json` is no longer present; the
  pre-promotion backup, promotion test constants, and validation reports remain
  the available bindings.
- The local `s_battleattributetable.data` extraction is binary/opaque and does
  not show either ID as plaintext; whether `36002` exists in a newer proprietary
  table cannot be settled in-repo. It must not be inferred or fabricated.

## Recommendation and documentation correction

1. Record the historical `36002` reference as a transcription/conflation error
   for the promoted `36001`; do not treat it as a dataset rollback or add a row.
2. Keep Session 02 `36002` classified as an evidence-blocked missing authored
   row (no fabricated content).
3. Refresh the stale generated-data hash note to the current 41-row dataset
   hash `21de4c5a54424287dd4f22ef7400d9221de19ba875b8d5fee405f081f74b17ff`
   and cross-reference this audit in the validation document.

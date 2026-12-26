# Isolated quest verification: `de48504`

The four-shard parallel sweep completed and verified exactly 910 unique quests on a clean pinned build. This was isolated loopback protocol testing, not real-client validation or deployment. The build includes the Vitality item/display implementation and the `21001` delivery fixture; the later `919311a` ordered clock change is not part of this sweep.

| Driver result | Tasks |
|---|---:|
| Passed | 807 |
| Not drivable | 45 |
| Not eligible | 58 |
| Failed | 0 |
| Total | 910 |

| Audited category | Tasks |
|---|---:|
| Protocol passes without completion-affecting fixtures | 646 |
| Fixture-assisted protocol passes | 161 |
| Evidence-blocked | 103 |
| Unverified | 0 |
| Real-client verified | 0 |
| Total | 910 |

Of the 646 protocol passes without completion-affecting fixtures, 33 report setup-only fixtures and 613 report no fixture writes. Compared with the corrected `9b2cdc1` baseline, `21001` contributes the additional fixture-assisted pass; forced activation of `11010` supplied the delivery prerequisite, and delivery/read were exercised over the wire. The count of passes without completion-affecting fixtures is unchanged. The re-audit independently accepted the pinned build and runtime provenance; it reported zero errors and warned that its historical static model was pinned to a different commit and that the Lorin compatibility path remains provisional.

## Reproducibility

- Tested commit: `de4850448e0d8cbbe685ea33db8c398e48b8ac77`.
- Generated December 26, 2026 at 20:01:11 UTC (December 27 at 04:01:11 UTC+08:00).
- Dataset set SHA-256: `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d` (25 allowlisted datasets; required-dataset validation passed).
- Server SHA-256: `b89b16cd436d94bc0b79d03034f0d82060101ae9357537187322b68f884d1030`.
- Tools SHA-256: `200aef3b833ce9ceaaf0e568ea1899933e625fd3e05f57022b8e3a33a5ce00bf`.
- Raw merge SHA-256: `665520e6b6656917c150b5b4422f1e6d9ecba7c39ea5c4a8dcdea099dde329c1`.
- Re-audit JSON SHA-256: `eeffd2415023e409e35cc34da88e14f752aedb1ceebe11a66841d21a6db51e24` (`919311a` audit, staged inputs).
- Local artifacts: `<Hermes scratch>/sweep-de4850448e0d8cbbe685ea33db8c398e48b8ac77-run/`; original merge `full/quest-executable-results.json`, re-audit `audit-919311a.json`, dataset lock `dryrun/dataset-lock.json`.

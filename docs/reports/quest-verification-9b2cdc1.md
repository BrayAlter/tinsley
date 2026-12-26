# Isolated quest verification: `9b2cdc1`

The full runner completed and validated exactly 910 unique task IDs against the authored dataset and compatibility index. The run used a clean detached worktree and isolated loopback server, not a real game client or the shared server. This result does not cover later Vitality and `21001` bridge changes.

| Executable result | Tasks |
|---|---:|
| Protocol passed | 806 |
| Not drivable | 46 |
| Not eligible for the driver | 58 |
| Failed | 0 |
| Total | 910 |

| Audited verification category | Tasks |
|---|---:|
| Protocol pass without a completion-affecting fixture | 646 |
| Fixture-assisted protocol pass | 160 |
| Evidence blocked | 103 |
| Unverified | 1 |
| Real-client verified in this run | 0 |
| Total | 910 |

The 646 include 33 runs with setup-only fixtures; 613 had no reported setup-only or completion-affecting writes. The first audit counted six dungeon quests as unknown because they use an authored type28 driver path that starts the main task in a side-task slot. Audit `de48504` independently checks this arrangement and now counts those six as setup-only passes. The remaining unverified result was the `21001` delivery prerequisite, which the later `80b6815` fixture-assisted test covered separately. The provisional Lorin grant appears in the `11002` and `41012` records and is not tutorial recruitment conformance. Corrected audit integrity: zero errors and one warning (provisional compatibility).

## Reproducibility

- Tested commit: `9b2cdc1a919af37425b076c7bd8c58f2d8dbd8cf`.
- Generated December 26, 2026 at 19:36:35 UTC (December 27 at 03:36:35 UTC+08:00).
- Dataset set SHA-256: `fa83ee9ad3336cad77b488640f05914159dd4772b125ef4a9caf6dfaaf7fd11d` (25 allowlisted datasets; required-dataset validation passed).
- Server SHA-256: `e799d515b57dcae6cddb98297f84c10606e1c20acf6b2d718d8f174117d95ba5`.
- Tools SHA-256: `b742b96fbc55ac59b4035b4d3a7eec845378f651d14b85e511137f08f3e21012`.
- Raw merge SHA-256: `e417aed968ba78ee3bc08a213fe54d812b0af0a2cfb453a8fdda0fa8deb714ca`.
- Re-audit JSON SHA-256: `38538d7143be9825b5e3df9c72492c6f9c7dd1f12b8c0a8aa5356bf3f9311f8a` (audit tool from `80b6815`, staged inputs).
- Corrected re-audit JSON SHA-256: `dd413cc9285ddb12c0383ef9295380a64936b2f6b528d2ef892a1fe7fba6f08a` (`audit-de48504.json`, same staged inputs).
- Local artifact root: `<Hermes scratch>/sweep-9b2cdc1a919af37425b076c7bd8c58f2d8dbd8cf-run/`. Original merge: `full/quest-executable-results.json`; re-audit: `audit-80b6815.json`; input lock: `dryrun/dataset-lock.json`.

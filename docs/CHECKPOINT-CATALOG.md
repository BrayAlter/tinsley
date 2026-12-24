# Checkpoint catalog (2026-12-24)

All checkpoints below were copied from existing legitimate account saves. No
quest progress was fabricated or manually advanced. Synthetic test fixtures from
the automated integration harness are not catalogued as natural progression.

## Available legitimate checkpoints

| Checkpoint name | Source account | Game progression | Covers | Status |
| --- | --- | --- | --- | --- |
| `archive_tester1_t11002_s11002006` | tester1 | task 11002 idx 5, step 11002006, city map 100001001001 | Pre-Mind Palace milestone | Validated historical archive |
| `archive_tester3_t11002_s11002008` | tester3 | task 11002 idx 7, step 11002008, city map 101001001001 | Mind Palace entry action | Validated historical archive |
| `archive_tester2_t11002_s11002009` | tester2 | task 11002 idx 8, step 11002009, city map 101001001001 | Mind Palace step after entry action | Validated historical archive |
| `archive_tester4_t11002_s11002009` | tester4 | task 11002 idx 8, step 11002009, map 100001001002 | Before Mind Palace server fixes; early session state | Validated historical archive |
| `archive_tester4_t11002_s11002033` | tester4 | task 11002 idx 36, step 11002033, map 100001001002 | After Mind Palace progression, before Time adjustment tutorial | Validated historical archive |
| `tester4_current_20261224` | tester4 | task 11002 idx 36, step 11002033, map 100001001002 | Current tester4 snapshot, 16 persistent files | Created read-only; tester4 untouched |

All entries validate with `python tools/capture/checkpoint_manager.py validate`.

## Milestones not available as legitimate historical checkpoints

No archived save exists at these exact earlier points. They must not be faked
or labelled natural progression:

- Before first Motive acquisition (step 11002018): only tester4 states at step
  11002009 and step 11002033 are available; the step 11002033 archive already
  passed the Motive step.
- Before temporary-character combat inside Mind Palace: archived states are at
  map entry/step 11002009 and later step 11002033, not inside the instance team
  window.
- Before Lorin newcomer presentation (step 11001001): no archived tester save.
- Before first clue/case or task-stage interactions: no archived save and the
  case/stage catalog extraction is still in progress.

These can be created automatically in future natural play with:

```text
python tools/capture/checkpoint_manager.py auto
```

`auto` skips fixture accounts and protected tester accounts by default and only
creates a new snapshot when the `(account, task, step_idx)` tuple has not already
been captured.

## Targeted testing workflow

1. Validate/inspect a checkpoint:

```text
python tools/capture/checkpoint_manager.py validate archive_tester4_t11002_s11002033
python tools/capture/checkpoint_manager.py inspect archive_tester4_t11002_s11002033
```

2. Clone to a designated test account (never overwrite tester4):

```text
python tools/capture/checkpoint_manager.py clone archive_tester4_t11002_s11002033 --to-account cp_time_tutorial
```

3. Start the client/server and log in as the cloned test account. The clone keeps
   copied role state and is marked by the catalog as a targeted checkpoint copy.

4. For a later retry, restore only the designated clone account:

```text
python tools/capture/checkpoint_manager.py restore archive_tester4_t11002_s11002033 --account cp_time_tutorial
```

Existing target files are backed up under `data/checkpoints/_rollback/` before
restore. Checkpoint creation refuses pending finalize journals, and restore does
not run while the live environment is being written by a client; stop clients
before copying or restoring files to avoid racing account writes.

## Synthetic fixtures

Automated integration tests create accounts prefixed `itest*` and cleanup their
files after the run. If a synthetic checkpoint is deliberately kept, create it
with `--kind synthetic` so its manifest carries `kind=synthetic_fixture` and
`synthetic=true`; it is not evidence of natural progression.

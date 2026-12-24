# Development account checkpoints

Developer-only tooling for reducing repetitive manual playthroughs. It is not a
gameplay feature and is not exposed to players.

## Tool

`tools/capture/checkpoint_manager.py` snapshots and restores complete per-account
persistent state from the tinsley save directory:

- `progress_<account>.json` (role, map, task, bag)
- `prog_<account>.json` (wallet, roster progression, motives, equipment, clock,
  task ledgers, side tasks, unlocks, case state)
- `progress_<account>_chars.json`, `progress_<account>_mails.json`, guides,
  achievements, world savepoints/teleports, collection state, mail, unlock-read
  flags and any other account-specific `*_<account>*.json` files.

Each checkpoint is stored under `data/checkpoints/<name>/` with a manifest
containing SHA-256 hashes, sizes, schema version, kind, provenance note and a
state summary (task, step index, step id when `data/tasks.json` is available,
map, role, item/motive counts). Creation refuses invalid JSON and refuses an
account with a pending finalize journal unless explicitly allowed.

## Commands

```text
python tools/capture/checkpoint_manager.py create --account <account> [--name NAME] [--kind natural|synthetic]
python tools/capture/checkpoint_manager.py list
python tools/capture/checkpoint_manager.py inspect <name>
python tools/capture/checkpoint_manager.py validate [name]
python tools/capture/checkpoint_manager.py clone <name> --to-account <new_test_account> [--replace]
python tools/capture/checkpoint_manager.py restore <name> --account <test_account>
python tools/capture/checkpoint_manager.py delete <name> --yes
python tools/capture/checkpoint_manager.py auto [--include-synthetic] [--include-protected]
python tools/capture/checkpoint_manager.py selftest
```

## Safety rules

- `tester1` through `tester4` are protected by default: restore and clone refuse
  them unless `--allow-protected` is explicitly supplied. `tester4` remains the
  owner's natural ongoing account and must not be reset or advanced by tooling.
- Snapshots record provenance: `kind=natural_progression` means copied from an
  account that was played normally; `synthetic_fixture` means copied from a
  fixture account (for example `itest*`, `cp_*`). Synthetic snapshots are
  labelled as such and are not evidence of legitimate progression.
- Restore first writes existing target files to
  `data/checkpoints/_rollback/<account>_<timestamp>/`, then replaces files via
  temp+rename and verifies bytes. Any failure restores the previous files.
- Checkpoint restore does not modify server binary, tables, recordings or other
  accounts; it only installs the selected account's save files.
- `auto` creates milestone snapshots only when the (account, task, step_idx)
  tuple is not already snapshotted. By default it skips fixture accounts and
  protected natural accounts.

## Validation

`selftest` covers create/list metadata, SHA-256 validation, clone filename
rewriting, restore with rollback backup, invalid-JSON refusal and protected
account refusal. Current result: PASS.

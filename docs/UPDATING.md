# Keeping up with the live client

The server never ships game files. Everything it serves is derived from the installed client,
so a client update is a data refresh plus, when the build changes, a re-applied patch.

## 1. Update the client copy

The private install is a full copy of the game. Point the launcher at that copy and let it
download the delta; the launcher only fetches the packages that changed.

- Keep the patch pak (`pakchunk0-zzPatch-*_P.pak`) in place. The launcher does not touch
  unrelated packages, but an update can restore packages that were quarantined for having no
  key, and those crash the pak mount. Re-quarantine them after an update (section 5).
- Do not accept an update while the private server is running: the client will restart into
  the new content and the server data will be stale until section 3 is done.

## 2. Re-extract the table files

Tables live in the client packages under `.../Content/TableData/Binary/.../<table>.data`.
Extract the ones the server needs into a scratch directory (`$TINSLEY_TABLES_DIR`):

| Table | Used for |
| --- | --- |
| `p_taskslist_questmain`, `p_tasksteps_questmain`, `p_taskactions_questmain` | story task chain |
| `p_taskpersistenttable_questmain`, `p_tmpteamtable`, `p_tmpcharactertable` | story temp teams |
| `p_tmptraininggrouptable`, `p_tmpmainequipmenttable`, `p_tmpsubequipmenttable` | temp character profiles |
| `p_droptable_system`, `p_droptable`, `p_droptable_mono` | fixed drops and quest rewards |
| `p_functionalnpctable` | functional NPC placements |
| `p_globaleventfinish_unlock`, `p_unlockconditiontable`, `p_unlockfeaturetable` | unlock gates |

The package index is encrypted; the main pak key comes from the launcher-side key dump
(`TINSLEY_PAK_KEY`, hex or base64). A pak reader that accepts a key can list and extract the
entries directly.

## 3. Regenerate the derived data

```
tinsley-tools tables --tables-dir "$TINSLEY_TABLES_DIR" --out data --content-generation 1.0.1.16
```

This rewrites `data/tasks.json`, `data/tmp_teams.json`, `data/drops.json`, `data/npcs.json`
and `data/unlock.json`, and records the client generation in `data/.content_generation`. The
server compares that marker with the packages actually installed and logs either
`client content generation X, derived tables match` or a warning naming both versions, so a
client update cannot silently run against stale tables.

The command prints counts for each file; compare them with the server's startup log (`task
tables loaded: N tasks`, `tmp team tables loaded: N story teams`, `drops: N reward drops
loaded`, `npcs: N loaded`, `unlock tables: ...`). A large shift in any count means the client
changed that subsystem and the corresponding server logic needs a look.

Nothing in this step needs the game running, and the input tables are game data: keep both the
extracted tables and `data/` out of the repository.

## 4. Re-apply the client patch when the build changed

If the update replaced the game executable or the config packages, rebuild the patch and copy
it into the private install:

```
tinsley-tools patch --base-url http://127.0.0.1:8080 --out clientpatch/out/tinsley-patch_P.pak
```

The patch only redirects the client at the local server and turns off the launch-account gate;
it carries no game content.

## 5. Restore the safety net before launching

```
tinsley-tools manifest      # refresh data/manifest.json from the updated package set
tinsley-tools guard         # drop the fast-check cache and verify every manifest entry
tinsley-tools backup        # hardlink mirror so a bad delete can be undone
```

`guard` refuses to pass when files are missing, which is the state that makes the client delete
its own download. `restore` puts files back from the mirror.

## 6. What cannot be automated

- New protocol messages: a client update can add commands the server does not answer. The
  generic `cmd + 1` reply keeps the client loading, but new gameplay needs its own handler.
- Changed message fields: the server parses and builds protobuf by field number, so a changed
  schema shows up as a decode error in the client log (`ConnectInfo:OnBroadCastMsg, decode msg
  failed, ... type mismatch for field ...`). Fix the builder in `proto.rs` first.
- Temp character attribute profiles: `data/temporary_characters.json` is a derived snapshot,
  not something `tinsley-tools tables` regenerates. New story characters need their profiles
  computed before their teams look right.
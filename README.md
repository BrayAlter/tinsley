<div align="center">
  <img src="docs/images/icon.png" alt="tinsley" width="140" height="140">
  <h1>tinsley</h1>
  <p><b>A server software reimplementation for <i>a certain anime detective game</i>.</b></p>
  <p><i>Case No. 001. The client left all the clues. We're building the culprit.</i></p>
  <p>
    <a href="docs/PROTOCOL.md">Protocol notes</a>
    &nbsp;·&nbsp;
    <a href="docs/RECORDING.md">Recording notes</a>
    &nbsp;·&nbsp;
    <a href="docs/UPDATING.md">Update runbook</a>
    &nbsp;·&nbsp;
    <a href="docs/ROADMAP.md">Roadmap</a>
    &nbsp;·&nbsp;
    <a href="CONTRIBUTING.md">Contributing</a>
    &nbsp;·&nbsp;
    <a href="LICENSE">License</a>
  </p>
</div>

---

## The Case

The client is an open-world detective ARPG that carries its entire brain around in plain sight: every
menu, quest, clue and conversation is Lua, and every message it can send or receive is a protobuf.
What it does *not* carry is the other half of the conversation. That is the part we are writing.

Think of this repository as the detective's notebook: observations, tools, and the slow reconstruction
of a server that never shipped to the public.

> [!NOTE]
> Research and preservation project. Not affiliated with, endorsed by, or connected to the game's
> developers or publishers. Bring your own legally obtained client.

## Phase II status

The BLUEPRINT administration suite (Phase II) was accepted by the owner on 2026-12-28 after
real-client verification of implementation commit `8a7bf93`, on branch
`feature/phase-ii-blueprint`. The protected private gameplay server remains the verified
`7779935` baseline until an explicit deployment decision. See `docs/blueprint/README.md`,
`docs/blueprint/PHASE-II-CLOSURE.md`, `docs/blueprint/FINAL-ACCEPTANCE-RECORD.md`, and
`docs/architecture/PHASE-III-HANDOVER.md`. Nothing has been pushed, merged, or deployed;
Phase III has not been started.

## Evidence Locker

What the investigation has turned up so far:

| Clue | What we found |
| --- | --- |
| Script layer | ~7,300 Lua 5.4 scripts drive the whole client; all decompiled and readable |
| Rulebook | ~1,050 protobuf messages, fully documented in the client's own `.proto` files |
| Transport | A custom encrypted gateway (TCP + UDP, handshake v2), reversed down to the key schedule |
| Updates | The client validates local packages against a hot-update manifest it fetches over HTTP |
| Login | The client ships an account/password mode alongside its SDK login; a config flag switches it |
| Behaviour | A man-in-the-middle recorder turns any live session into a decoded message timeline |

## The Plan

| # | Goal | Status |
| --- | --- | --- |
| 1 | Own launcher that updates the game from the official patch CDN | Planned |
| 2 | Microtransactions are free | Planned |
| 3 | Custom items and currencies in game (drops or custom commands) | Planned |
| 4 | All levels and mobs work | In progress: story encounters serve real battle rows |
| 5 | Player progress is saved | In progress: per-account story progress, teams, items and rewards |

The milestone list, architecture sketch and risks live in [docs/ROADMAP.md](docs/ROADMAP.md).
The [Alpha checklist](docs/QUEST-IMPLEMENTATION-CHECKLIST.md), [verification closeout](docs/TINSLEY-OVERNIGHT-CLOSEOUT.md), and [gameplay evidence plan](docs/TINSLEY-ALPHA-EVIDENCE-PLAN.md) separate tested local behavior from unresolved evidence and real-client validation.
Run `python tools/capture/check_encounter_coverage.py` against local authored datasets to check known encounter and collection data gaps without connecting to a service.

## Running It

> [!IMPORTANT]
> This is a developer's workshop, not a one-click installer. The gateway handshake, login and the
> story chain work end to end from the prologue through the opening missions; the systems that come
> after the story are still mostly empty replies, so expect missing menus rather than a finished
> game.

**What you need**

- A Windows install of the game client, launched at least once through the official launcher
- The Rust toolchain (stable, edition 2021)
- `repak`, `retoc` and `unluac` placed in `tools/bin` (grab them from their upstream releases; they
  are not committed here)

**Point the tools at your client**

```sh
export TINSLEY_PROJECT_DIR="<client install>/<project folder>"   # holds Content/, Binaries/, Saved/
export TINSLEY_PAK_PREFIX="<project folder name>"                 # prefix of the entries inside the paks
export TINSLEY_PAK_KEY="<pak AES key>"
```

**Build**

```sh
cargo build --release
```

**Start the local directory server and gateway skeleton**

```sh
./target/release/tinsley-server
```

**Build the client patch pak** (sends the client to `127.0.0.1:8080` and turns off SDK auth)

```sh
./target/release/tinsley-tools patch
```

**Other helper commands**

```sh
./target/release/tinsley-tools manifest   # rebuild data/manifest.json from the local packages
./target/release/tinsley-tools guard      # clear the fast-check cache and verify the manifest
./target/release/tinsley-tools backup     # hardlink mirror of the packages (see Field Safety)
./target/release/tinsley-tools restore    # put missing packages back from the mirror
./target/release/tinsley-tools status     # live / backup file counts
./target/release/tinsley-tools tables --tables-dir <dir> --out data
                                          # regenerate the derived content tables
```

## Watching the Live Service

The fastest way to learn how a system behaves is to record it. The server doubles as a gate
man-in-the-middle: with `TINSLEY_GATE_FORWARD=<gate-host:port>` it terminates the client's
handshake, opens its own session to the live gate and rewrites every frame in both directions, so
each application message is logged in cleartext with timings.

```sh
scripts\record-official.cmd <gate-host:port>   # record a session into data/logs
scripts\analyze-recording.cmd                  # decode it into captures/<session>.timeline.txt
```

The analyzer names each command and decodes its body against your own proto extraction (set
`TINSLEY_MSGID_FILE` and `TINSLEY_PROTOS_DIR`), then prints a chronological transcript plus the
messages that moved state: map, task step, temporary team, bag, awards, unlock gates. Details and
the reasoning behind captures are in [docs/RECORDING.md](docs/RECORDING.md).

For standalone desktop recording with profile isolation, capture-health validation and the
client-version compatibility workflow, run `TinsleyGameplayRecorder.exe` (see
[docs/RECORDER-GUI.md](docs/RECORDER-GUI.md)); `TinsleyGameplayRecorder.exe --prepare` runs the
supported read-only preparation workflow and reports installed client version, version-specific
metadata, package inventory differences, validated prepared patch artifacts and manual
requirements without modifying the client.

Recordings are evidence, never data: they contain the account's login body, so they stay out of
the repository.

## Progression and Economy slice

Work on the first complete gameplay slice lives on `feature/progression-economy-slice`. It adds
table-driven rewards, multi-currency wallet, bag item use and buffs, character level up and
breakthrough with calculated attributes, motive growth, equipment wear and refine, shops with
persistent quotas, team EXP and world level progression through the task accept and dungeon
flow, atomic per-account state with migration from older saves, and a GM command for isolated
testing.

Generate the slice tables from the merged client table dumps with:

```sh
python tools/capture/gen_progression_tables.py
```

Send a private-server GM command with `tinsley-tools gm --account <name> "grant 11201003 5"`
(see [docs/PROGRESSION-SLICE.md](docs/PROGRESSION-SLICE.md) for the full command list, expected
numbers and the in-game test checklist).

To review a recorded play session without labelling packets by hand, run:

```sh
python tools/capture/gameplay_report.py data/logs/mitm-<stamp>-<n>.log --out captures/play-report.md
```

The report groups each gameplay action with its response, resource changes, rewards, level
changes and automatic findings. It works on private-server and official recordings alike.

## Keeping Up With Updates

The server ships no game files; everything it serves is derived from the installed client. After a
client update, re-extract the tables and run `tinsley-tools tables` to regenerate `data/` in one
command, and the server warns at startup when its tables are older than the installed packages.
The full loop, including re-applying the patch and the package safety checks, is in
[docs/UPDATING.md](docs/UPDATING.md).

## Field Safety

> [!CAUTION]
> The client checks its local packages against the hot-update manifest and **deletes** anything that
> does not match before re-downloading it. Before any client-side experiment, run
> `./target/release/tinsley-tools backup`. It makes a hardlink mirror (zero extra disk space), so a
> mistake costs seconds to undo instead of a 42 GB download.

The server refuses to hand out a manifest that does not exactly match the files on disk, and the
launch guard clears the client's fast-check cache so it verifies with full MD5. Both guards exist for
the same reason: we learned the hard way.

## Joining the Investigation

All contributions are welcome, as long as you have **done the due diligence of verifying your code**.
There is a difference between "code that works" and "code that *will* work".

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request. The short version:

1. Fork the repository and branch from `main`.
2. Keep the game's real name, its files, its keys and its logs out of the repository. In code, docs
   and issues, call it *a certain anime detective game*.
3. Test against a real client, and never run a client experiment without the backup in place.
4. Explain what you verified in the pull request.

## License

GNU Affero General Public License v3.0. See [LICENSE](LICENSE) for the full text.

## Acknowledgments

- The maintainers of [unluac](https://sourceforge.net/projects/unluac/),
  [repak](https://github.com/trumank/repak), [retoc](https://github.com/trumank/retoc) and
  [Ghidra](https://ghidra-sre.org), whose tools made the digging bearable
- The community members who archived the game's public API responses and package keys
- Every detective who ever said "one more clue"

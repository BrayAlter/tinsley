<div align="center">
  <img src="docs/images/icon.png" alt="tinsley" width="140" height="140">
  <h1>tinsley</h1>
  <p><b>A server software reimplementation for <i>a certain anime detective game</i>.</b></p>
  <p><i>Case No. 001. The client left all the clues. We're building the culprit.</i></p>
  <p>
    <a href="docs/PROTOCOL.md">Protocol notes</a>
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

## Evidence Locker

What the investigation has turned up so far:

| Clue | What we found |
| --- | --- |
| Script layer | ~7,300 Lua 5.4 scripts drive the whole client; all decompiled and readable |
| Rulebook | ~1,050 protobuf messages, fully documented in the client's own `.proto` files |
| Transport | A custom encrypted gateway (TCP + UDP, handshake v2) that we are taking apart by hand |
| Updates | The client validates local packages against a hot-update manifest it fetches over HTTP |
| Login | The client ships an account/password mode alongside its SDK login; a config flag switches it |

## The Plan

| # | Goal | Status |
| --- | --- | --- |
| 1 | Own launcher that updates the game from the official patch CDN | Planned |
| 2 | Microtransactions are free | Planned |
| 3 | Custom items and currencies in game (drops or custom commands) | Planned |
| 4 | All levels and mobs work | Planned |
| 5 | Player progress is saved | Planned |

The milestone list, architecture sketch and risks live in [docs/ROADMAP.md](docs/ROADMAP.md).

## Running It

> [!IMPORTANT]
> This is a developer's workshop, not a one-click installer. The gateway handshake is still being
> reverse engineered, so the server does not let you into the world yet.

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
```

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

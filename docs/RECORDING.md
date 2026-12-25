# Recording a live session

For day-to-day recording without terminal commands, use the standalone Windows application
`TinsleyGameplayRecorder.exe`; see [RECORDER-GUI.md](RECORDER-GUI.md) for the user guide,
session layout, pause semantics and real-client checklist. The manual backend workflow below
remains unchanged and uses the same capture format.

Everything the server answers has to match the live service, and the fastest way to learn a
system is to watch the client talk to it. The recorder is a gate man in the middle: the patched
client connects to the local gate port, the recorder terminates that handshake with its own
keypair, opens a second session to the live gate, and re-seals every frame in both directions.
Because it is the endpoint on both sides it can log the cleartext of every application message.

## Start a recording

```
scripts\record-official.cmd <gate-host:port>
```

The gate address is the one the client itself connects to; it appears in the client log
(`gate` connection line) and in the directory reply for the current build.

Then start the client through the launcher and log in with the account you want recorded. Play
normally. Each session writes one file, `data/logs/mitm-<stamp>-<n>.log`, as JSON lines:

```json
{"t_ms":4120,"dir":"c2s","kind":"app","cmd":10303,"len":16,"body":"0a0c..."}
{"t_ms":4188,"dir":"s2c","kind":"app","cmd":10304,"len":20,"body":"0a12..."}
```

`t_ms` is milliseconds since the session started, `dir` is `c2s` (client to live server) or
`s2c`, `cmd` is the protocol command number and `body` is the raw protobuf body in hex.
Handshake and connection events appear as `kind: "sys"`. The client's UDP heartbeat is answered
locally and the upstream heartbeat is kept alive, so a long session stays connected.

## Analyse

```
scripts\analyze-recording.cmd            (every session in data\logs)
scripts\analyze-recording.cmd <file>     (one session)
```

This decodes every body against the extracted `.proto` files, names each command from the
client's message table, and writes:

- `captures/<session>.timeline.txt` — the reading copy: one line per message with direction,
  command name and decoded fields, followed by a `state changes` section that pulls out the
  messages which move state (login, map enter, task step, temporary team, bag, awards, unlock
  data, region progress).
- `captures/<session>.timeline.json` — the same events, machine readable.

The message table and the schemas are game data, so they are not in this repository. Point the
analyzer at your own extraction with `TINSLEY_MSGID_FILE` (the client's `ProtoMsgId.lua`) and
`TINSLEY_PROTOS_DIR` (the directory of extracted `.proto` files). Without them the transcript
still lists every message in order with its command number, just without names or decoded
fields.

## What to record for a given system

Play the system end to end and note the order of actions; the log gives the request/response
pairs for each step. Useful sessions, in rough priority:

1. Menus and profile: open every panel once (character profile, reputation, constellation,
   talents, equipment, motive, bag, achievements, mail, shop, battle pass).
2. World interaction: open chests, collect plants and books, talk to NPCs, use a savepoint.
3. Case work: accept a commission, track it, complete a step, claim the reward.
4. Town minigames: play one round of each.
5. Unlock gates: note the progress level when each locked feature opens, and what the client
   asked for at that moment.
6. Story combat: one fight with a temporary team, including the character switch.
7. Drop behaviour: a repeatable drop source (a chest or a repeatable enemy) several times, so
   the roll distribution is visible instead of a single sample.

## Reading a session

Work through the `state changes` block first: it is the spine of the session (which map, which
task step, which team, which items). Then read the full timeline around each transition to see
which request produced it. Confirmed observations come from message contents; anything inferred
about player intent (what was clicked, why a message was sent) is a hypothesis.

Rules that keep this honest:

- Captures are evidence for logic, not a replay database. Nothing from a capture is served back
  verbatim: the point is to learn the rule, then implement it from the tables.
- A capture contains the account's login body, including SDK tokens. Keep `data/logs/` local,
  never commit it, and delete sessions you no longer need.
- One capture is one sample. For anything random (drops, spawns) record several runs and compare
  before writing a distribution.
# Hybrid behavior experiment: feasibility research

Branch: `experiment/hybrid-official`. Research note only, no runtime code is changed here.

## The idea being tested

Keep playing on tinsley (the private server), but let the official service supply the
authoritative data, logic or responses for the systems tinsley does not implement yet,
using the player's real official account. The goal is maximum official behavior with the
convenience of a private server.

## What already exists in the workspace

| Piece | Where | What it gives us |
| --- | --- | --- |
| Gate transport (handshake, AES-GCM framing, app envelope) | `crates/tinsley-server/src/handshake.rs`, `proto.rs`, `gateway.rs` | Both server-side and client-side framing are understood and implemented |
| Private server session | `gateway.rs` | One TCP session per client, command dispatch on the app envelope, per-account state files (`progress`, achievements, guides, unlock reads) |
| MITM relay / recorder | `crates/tinsley-server/src/mitm.rs` | Terminates the client's handshake (`handshake_with_client`), opens its own handshake to the live gate (`handshake_with_upstream`), re-seals every frame, logs JSONL, tunnels the UDP channel (`udp_seal` / `udp_open`, upstream `udp_port` from the server hello). Modes: `TINSLEY_GATE_FORWARD`, `TINSLEY_UDP_FORWARD` |
| Headless official gate client | `crates/tinsley-tools/src/probe.rs` | Full client-side handshake, `CS_Account_Login` (10001) with SDK fields 8 (`channel_token`) and 9 (`hei_token`), `CS_Role_Login`, `CS_Enter_Map`, battle data query. The live gate answers `1805` without a valid SDK token |
| Auth model | `docs/PROTOCOL.md` | `IsAuth=True` selects HeSDK token login (tokens from the HeSDK WebGate API), `IsAuth=False` shows the account/password dialog. `tinsley-tools patch --keep-auth` keeps HeSDK auth while pointing the client at our gate |
| PS manifest | `data/manifest.json` | PS directory answer has `enableAuth: False`, so the PS client never performs the HeSDK login today |

In short: the workspace already contains a complete gate server, a complete gate client
and a relay that can sit between the two. A shadow session to the official gate is
plumbing we already have, not new protocol work.

## Feasibility, dimension by dimension

### 1. Transport and protocol bridging: feasible

`mitm.rs` already opens authenticated frames to the live gate, and `probe.rs` already
performs an account login with an SDK token. Nothing about the wire format blocks a
hybrid; the work is in session and state behavior, not framing.

### 2. Authentication: feasible with an open question

Two ways to get the official session:

- **Harvest from the local client.** Run the client with `IsAuth=True` (the keep-auth
  patch) pointed at our gate. The client performs the HeSDK login itself and sends the
  real `hei_token` / `channel_token` in `CS_Account_Login` fields 8 and 9. Today the PS
  gateway only reads field 1 (`userid`) and ignores the tokens. A hybrid gateway could
  keep them in memory (never on disk, never in logs) and open the official session.
- **Do the HeSDK login ourselves.** HeSDK speaks LYS-encrypted JSON to its WebGate
  (`/api/v3/safeLogin`, `/api/v3/fetchCurrentToken`). Doable, but more moving parts than
  harvesting.

Open questions to measure, not assume:

- Token lifetime and whether a token is bound to one device or one app instance.
- Whether the official gate allows a second concurrent login with the same account
  (does it accept both, kick the older one, or reject the new one?).
- Whether a shadow session that only exchanges app messages needs the UDP channel or
  whether the official gate requires the UDP heartbeat to keep the TCP session alive
  for world commands.

### 3. Session management: manageable, but it is real work

A shadow official session needs its own sequence counters per direction, its own
reconnect and token refresh path, handling of server pushes (ntf) that belong to the
official world, and a policy for duplicate sessions. The relay in `mitm.rs` already
shows the shape of this (frame sequences, UDP tunnel keys, keepalive). It is bounded
work, but it is a second live session per player, with its own failure modes.

### 4. Protocol and build compatibility: a hard constraint

The client build must match the live service. The PS directory currently describes the
PS copy's own pak set while the live gate is serving the current official build; the
live manifest and the PS manifest are different file sets. A hybrid path must run the
live-version client (same build the official gate is serving) with the base URL patched
to our gate and HeSDK auth kept. In practice that means the hybrid install is the
official install plus the URL patch, not the older PS copy. Command ids and message
shapes drift between builds (the Lunaria reference is an older build and already uses
different ids and message layouts), so one install must be one build.

### 5. State coherence: the decisive constraint

Every server response is scoped to the role it was produced for. The official account
has its own `role_id`, character instance ids, bag item instance ids, team layout, task
progress, money and mail ids. tinsley has its own: deterministic `role_id_for(account)`,
`owned_inst_id(id) = 7_362_406_472_674_000_000 + id`, its own task state and its own
bag.

Injecting an official response into a PS session therefore mixes two worlds. Concrete
breakage we have already seen from id mismatches: the team menu blackscreen was caused
by the client's Lua comparing `inst_id` with `character_id` and crashing on a field the
server never sends when they are equal. Item bag updates, mail, collection objects,
motivation instances and task progress all carry the same kind of account-scoped ids.

So the hybrid question splits in two:

- **Stateless data** (shop goods lists, banner periods, activity definitions, timers,
  configs): official and PS agree on the answer for the same request, so forwarding to
  the official session is coherent and safe.
- **Stateful systems** (quests, inventory, gacha with pity, characters, achievements,
  mail, collection): the official answer is only correct for the official account's
  state. Using it while the client plays a PS account desynchronizes the two sides, and
  the fix is a full translation layer plus mirroring, which is most of the work of
  implementing the system anyway.

### Systems view

| System | Stateful | Official answer usable on a PS account |
| --- | --- | --- |
| Shop goods list / banners / timers | no | yes, passthrough candidate |
| Gacha pulls, pity, rebates | yes | no, pity and result items belong to the official account |
| Quests and task progression | yes | no, replies carry official task ids and steps |
| Items, inventory, bag changes | yes | no, inst ids differ |
| Characters and levels | yes | no |
| Achievements | derived from events | only if events are mirrored |
| Mail, sign-in, activity claims | yes | no |
| Collection, minigames, mazes | yes | no |
| Battle segments | mostly client authoritative | PS already echoes; official rows already captured with `probe` |
| Config and directory data | no | already local from client tables |

## Architecture options

### A. Transparent relay with local overlays ("official backbone")

Client connects to our relay, the relay forwards the session to the official gate, and
selective commands are intercepted and rewritten for private-server features (free
pulls, custom currency, admin commands, own launcher). Everything else is official.

- Pros: all official systems work with zero reimplementation; one authoritative world,
  so no id translation; the recorder already is this relay with logging enabled.
- Cons: needs the official account and live service; injecting modified responses into
  a live commercial service carries detection and account risk and can break on any
  official change; private features exist only as an overlay ledger on top of official
  state, which has to be replayed consistently on every login (for example a free pull
  must re-grant the item client-side each session, and the overlay must track what it
  has granted against what the official state holds).

### B. PS primary with an official oracle shadow session (the original proposal)

tinsley stays as it is; a background shadow client (probe-style) logs into the
official gate with harvested tokens; a router forwards chosen commands to it and
returns the response to the local client.

- Pros: uses existing plumbing; PS keeps control; good for stateless reads and as a
  data source.
- Cons: the state coherence problem above. For stateful systems each passthrough needs
  an id and state mapper plus PS-side shadow state, and official validation may reject
  requests that do not match the official account's own progress. In practice this
  reduces official coverage to stateless commands, and adds a background session that
  can be kicked or rate limited.

### C. Lockstep mirror (PS drives, official shadow replays)

Every PS state change is replayed on the official account so the two states match and
official answers line up. This is the only way to make B's stateful passthrough
coherent, and it is the highest-complexity option: ordering, retries, partial
failures, validations and drift between two live states. It also mutates the player's
official account along the way. Not recommended.

### D. Offline differential harness (no runtime hybrid)

Use `probe.rs` and the recorder corpus to run the same scripted scenario on the
official gate and on tinsley, decode both with the same protobuf schema, diff the
results and keep failures as regression tests. No second live session during play and
no account risk at runtime. This directly attacks the "I keep finding things that do
not work" problem: missing logic is found before you hit it in game, and the
"record, decode, understand, apply" loop gets a conformance check at each step.

## What is realistic

- **Hybrid in the user's sense (B) is technically bridgeable but semantically
  limited.** The pipe exists; the obstacle is that another account's stateful answers
  belong to another world. Only stateless data can pass through cleanly. Realistic
  hybrid coverage with B is a small slice (goods lists, timers, configs), not quests,
  gacha or inventory.
- **The only hybrid that preserves the full official experience is A**: make the
  official session the gameplay session and layer private features on top as local
  overlays. It gives everything official works on with zero reimplementation, at the
  price of depending on the live service and carrying account and change risk.
- **The safest architecture that needs no live session is D plus the current PS work**:
  treat official as a test oracle, not a runtime dependency.

## Recommendation

1. If the goal is "keep all official functionality with the least reimplementation",
   prototype A in this branch. The relay already forwards; add an overlay intercept
   layer and a local overlay ledger. Accept that this is online and carries account risk.
2. Do not build B as the core architecture. Keep B only as an optional stateless oracle
   and as the login/session test bed for A.
3. Build D regardless of the choice. It improves confidence in the PS path and is
   reusable by the A prototype (same client code, same decoders).

## Experiment plan for this branch (go/no-go steps)

- E0 baseline: run the official-build client against our relay in forward mode and
  confirm the full play path works unchanged. Recorder log format stays as documented in
  `docs/RECORDING.md`.
- E1 auth and sessions: with `IsAuth=True` and keep-auth, confirm the client's 10001
  carries SDK tokens; open a probe-style shadow login with them while the client session
  is connected; record whether the gate accepts both sessions, kicks one, or rejects,
  and observe token expiry. Tokens stay in memory only.
- E2 stateless passthrough: router table `cmd -> local | official`; enable one stateless
  command (for example the shop goods list 10405/10406) and check the client accepts the
  official reply versus the local one.
- E3 overlay prototype: one private feature (single free pull) implemented as an overlay
  with re-grant on login, to measure the overlay ledger cost.
- E4 decision: count how many commands still need PS logic or translation under A,
  compare effort with continuing the PS route plus D.

## Risks and safety rules

- Never write tokens or login bodies into tracked files or new logs; `data/` and
  captures stay gitignored.
- The recorder code path must stay untouched in behavior and log schema; experiment code
  lives in a separate module or crate behind an env flag that defaults to off.
- Intercepting or rewriting official traffic risks the official account. Use a spare
  test account if E1 to E3 are attempted.
- Same build on both sides is a precondition, not a detail: one client version, one
  manifest source.

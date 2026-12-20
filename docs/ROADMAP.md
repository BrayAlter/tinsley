# Roadmap

## Architecture

```
 launcher/            custom launcher
   |- official patch manifest API -> download / verify / apply official packages
   |- installs private patch pak   -> client config override (URLs -> 127.0.0.1, auth off)
   '- starts the game client

 server/              private server (Python)
   |- http_dir   : /query_client_url, /server_info  (points client at our gateway)
   |- gateway    : TCP handshake v2 + encrypted frames + protobuf dispatch
   |- udp        : UDP channel (heartbeat, low-latency messages)
   |- game       : accounts, roles, saves (SQLite), inventory, currency, shop/charge (free),
   |               gacha, dungeons, battle results, GM commands, drop tables
   '- admin      : GM console + HTTP API (give item, set currency, ...)

 clientpatch/         patch paks mounted last (config overrides, optional Lua hotfixes)
```

## Milestones

| # | Milestone | Exit criteria |
| --- | --- | --- |
| M0 | Recon (done) | Scripts, protos, command table, login flow mapped |
| M1 | Gateway transport | Python gateway completes handshake v2 with the real client; connection stays up; ping/pong round-trips |
| M2 | Directory + account login | Client lists our server; `CS_Account_Login` answered with `result=0`; create-role / role-login reached |
| M3 | Enter world | Create role, role login, enter map, map ready answered; open world loads and player can move |
| M4 | Persistence + core data | SQLite save/load of position, savepoint, inventory, currencies, characters, quests; relog restores |
| M5 | Gameplay coverage | Dungeons, levels, mobs, rewards, quests, battle verification handled as client reports |
| M6 | Free microtransactions | Shop / charge / order / gacha flows granted server-side without payment |
| M7 | Custom items & commands | GM command handler, drop-table overrides, admin HTTP API |
| M8 | Launcher | Updates from official manifests, installs patch pak, launches client |

## Risks

- Handshake/frame encryption must be reimplemented from the client binary.
- Anti-cheat driver behaviour with a redirected gateway is unknown (check after M1).
- Client config override mechanism (pak mount order) must be verified in M2.
- The client expects many server pushes; iterate from client logs.

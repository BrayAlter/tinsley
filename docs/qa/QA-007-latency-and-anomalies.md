# QA-007 investigation — chest interaction responsiveness and session latency

Read-only analysis from the real-client capture, aligned server log and tracked source.
Evidence: `captures/mitm-1798344133-2.timeline.json` (session 2, 12,027 events),
`data/recorder.log` (4,366 `[rec]` lines aligned to timeline events), raw
`data/logs/mitm-1798344133-2.log`, `data/collection.json`, `data/gameplay.json`,
`crates/tinsley-server/src/{gateway.rs,progression.rs,systems_extras.rs}`.

## Time base and pair census

- Session 2 `t_ms=0` = 2026-12-27T04:02:13.050648Z (12:02:13 +08); `SC_RES_ACC_LOGIN`
  timestamp 1798344133 agrees. Session spans 04:02:13–04:50:00Z.
- 4,366 app events → **1,861 request→reply pairs** (FIFO request cmd → reply), **0
  unanswered**, 644 unsolicited pushes. Sub-ms latency from recorder.log `[rec]` lines.
- Sessions 1 and 3 contain **zero** `CS_COLLECTION_OPERATE`; all chest use was session 2.

## Latency distribution (all pairs, sub-ms server-log resolution)

min 0.65 ms / p50 2.79 / p90 33.06 / p95 47.05 / p99 83.35 / **max 92.00** / mean 11.47.
**0 >100 ms, 0 >250 ms, 0 >1000 ms.** Buckets: ≤5 ms 1,045; 6–10 196; 11–25 358;
26–50 183; 51–100 79; 101+ 0.

| Request | n | p50 | p95 | max |
|---|---|---|---|---|
| CS_COLLECTION_OPERATE (20102) | 39 | 31 ms | 41.1 | 43 |
| CS_TASK_ACTION_UPDATE (10303) | 269 | 14 | 48.6 | 87 |
| CS_TASK_TRACK_REQ | 15 | 14 | 17.2 | 20 |
| CS_REQ_ENTER_MAP | 6 | 20.5 | 73.2 | 80 |
| CS_FINISH_ENTER_MAP | 6 | 3 | 13.8 | 15 |
| CS_COLLECTION_GET_LIST | 6 | 29.5 | 57.8 | 66 |
| CS_PROGRESS_EVENT_TRIGGER | 18 | 2.5 | 11.3 | 13 |
| CS_INTERACTSTATE_UPDATE_REQ | 2 | 2 | 2 | 2 |

- Sessions 1/3 max pair latency 52 ms / 58 ms.
- Queueing: five 10303 in 1 ms at t=1,796,546 → replies at +24.9/+25.0/+36.3/+47.0/
  +56.0 ms (~11 ms per queued commit); slowest acks 87 ms (t=1,905,487).

## Chest interactions (39 CS_COLLECTION_OPERATE)

Classification by `collection.json` world/drop_groups and `gameplay.json`
`p_collectiontable`/`p_collectiondroptable`: **4 containers** (drops ∈ {9000,9001,9002};
templates 200/201/202/203/301), **16 children** (uniq ≥ 1e9, `from_id` = container),
**19 direct world collectibles**. No other command opens chests; only
`CS_INTERACTSTATE_UPDATE_REQ` for puzzle states 11214601 / 11421104.

| Container | tpl/grp | c2s t_ms (UTC) | reply | Δ | Reply summary |
|---|---|---|---|---|---|
| 105043 | 203/9001 (unlock_type 2, step 1121460104) | 845,447 (04:16:18.497) | 845,449 | **2 ms** | 4×`20104` children 1000000048–51 (cfg 12010/12020/12032/12042), `20103` status 3 |
| 105037 | 200/9000 | 948,088 (04:18:01.138) | 948,090 | **2 ms** | 4×`20104` 1000000052–55 (11010/11020/11030/11040), status 3 |
| 109039 | 200/9000 | 2,103,582 (04:37:16.632) | 2,103,586 | **4 ms** | 4×`20104` 1000000056–59, status 3 |
| 209011 | 301/9000 (AutoDestroy false) | 2,298,601 (04:40:31.651) | 2,298,604 | **3 ms** | 4×`20104` 1000000060–63, status 2 |

- Child claims: 12 empty-drop children **2–7 ms**; 4 paying children (cfg 12010→drop
  500005, cfg 11010→drop 500004) **24–39 ms**, reward frames in the same write burst
  0.1–0.25 ms after `20103`:
  - 1000000048 t=846,847 → 846,877 (30 ms): `20103`, 10404×2, 10117, 10744, **10212**
    (reason 12), **10217**
  - 1000000052 t=953,096 → 953,131 (35 ms; burst with 953132, 953137)
  - 1000000056 t=2,105,988 → 2,106,012 (24 ms)
  - 1000000060 t=2,359,320 → 2,359,359 (39 ms)
- WORLD_DIRECT (19): 28–43 ms, all with 10212/10217/10404/10744.
- Split: paying ops 23–43 ms vs non-paying (containers/empty children) 1–7 ms ⇒ ~25–40 ms
  is the item-grant persistence path, not the chest-open handler.

### Chest→reward cadence (client-driven)

- 105043 open 845,447; child claims 846,631 (+1,184 ms), 846,723 (+1,276), 846,847
  (+1,400; reward frames +1,430), 846,997 (+1,550).
- 105037 open 948,088; claims 953,096 (+5,008), 953,835 (+5,747).
- 109039 open 2,103,582; claims 2,105,988 (+2,406), 2,106,102 (+2,520), 2,106,287
  (+2,705), 2,106,288 (+2,706).
- 209011 open 2,298,601; claims 2,300,363 (+1,762), 2,300,730 (+2,129 ×2), 2,359,320
  (+20,719; reward +20,758).
- Unlock: `SC_COLLECTION_DATA_NTF` (uniq 105043 status 1) at t=835,279 (04:16:08.330;
  server log 04:16:08.341604); chest opened 10.2 s later.
- Position heartbeats (UDP c2s every ~500 ms): …844,610; 845,125; request at 845,447 =
  322 ms after last heartbeat. The capture contains no F-key/render events.

## Server code path

- `gateway.rs:5863-5899` dispatch `CMD_CS_COLLECTION_OPERATE` (20104 child placements
  sent before 20103; reward frames after reply).
- `gateway.rs:2266-2653` `collection_operate`: container branch 2400–2523
  (`save_collect_state` 2494), child branch 2293–2384 (`save_collect_state` 2323,
  `event_add(pstate,25,1)` 2337, `collection_grant_list` 2339, `ach.save` 2367),
  direct branch 2525–2610, fallback 2614–2652.
- `gateway.rs:549-570` `save_collect_state` = plain `std::fs::write` (no fsync).
- `gateway.rs:1814-1838` `collection_grant_list` → `pstate.save` + `save_bag` +
  `save_roster_file` (3 atomic saves).
- `progression.rs:1203-1241` `write_atomic`: tmp write + `sync_all` → `.bak` copy +
  `sync_all` → rename (2 fsyncs per call on Windows); `State::save` 1452–1456;
  `save_roster_file` 1783–1787; `save_bag` 1790–1795.
- `systems_extras.rs:71-77` `event_add` is in-memory only. `progression_net.rs:383-561`
  `commit` transaction is not used by the collection path.
- `gateway.rs:3042-3064` single TCP read loop → handlers run serially per connection.

## Conclusion

The server request→response for a chest open is **2–4 ms**; reward-bearing collection
claims 23–43 ms; whole-session p99 83 ms / max 92 ms. The reported ~500–1,000 ms F→open
delay **is not** server handler, quest/collection processing or fsync cost in this
capture. It falls outside what the capture measures: F press → client emitting
`CS_COLLECTION_OPERATE` (client interaction/animation), or reply → client opening
animation. Child claims and rewards arrive 1.2–5 s later purely at client cadence.
No QA-007 fix is warranted; persistence/reward atomicity must not be traded for latency.
Optional future architecture note only: `write_atomic` fsyncs both tmp and `.bak` per
call, and the collection path makes 3 atomic saves outside `progression_net::commit`;
grouped/async persistence would shave the ~25–40 ms on reward ops.

## Other anomalies observed (see also `QA-session-timeline.md`)

- No reply > 250 ms, none > 1 s, none missing.
- 8 unsolicited `SC_TASK_ACTION_UPDATE` pushes (server acks caused by another request
  advancing the step): 116,804; 128,932; 189,109; 189,236; 195,265; 1,796,694;
  2,534,952; 2,703,283.
- Non-zero results: 7× 1202 on `SC_TASK_ACTION_UPDATE`; 1× `SC_GET_BATTLE_DATA_RSP`
  result 1 (battle key 47); 3× `SC_INTERACTSTATE_DEL_RSP` result 4703.
- Bursts (gap ≤ 60 ms): n=56 login; n=56 after FINISH_ENTER_MAP; n=55, 35, 34, 34.

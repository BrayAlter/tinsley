# Real-client tester4 report: Revelation, attributes, Wallborne Maze (2026-12-24)

Evidence analyzed: latest tester4 capture `captures/mitm-1798120294-1.timeline.txt`
(4893 events), `data/logs/mitm-1798120294-1.log`, client log
`D:/Game/SilverPalaceLauncherGlobal/Silver Palace PS/SilverPalace/Saved/Logs/SilverPalace.log`,
persisted `data/progress_tester4.json` / `data/prog_tester4.json` / `data/collect_tester4.json`,
`data/collect_tester4.json`, screenshots 220542, 220627, 220816, 221209, and official captures
`captures/mitm-1797997335-1.timeline.txt` (gacha), `captures/mitm-1797940676-1.timeline.txt` (maze).
Read-only checkpoint created before analysis/recovery: `pre_revelation_20261224` (tester4 task 11002
step 72 11002061; 16 files).

## 1. Revelation / gacha lifecycle (P0) - fixed

Root cause: the server granted draws (bag/motives/newcomers/10217) and returned `10721`, but never
sent the official `10206 SC_PRECIOUS_AWARD_SHOW_NTF` (source 18). Client code
`s_CSM_PAS_Dispatcher:_Notify_PreciousAwardShowData` + `s_CSM_GR_GachaResult:OnRecvGachaResultItemList`
drives the ceremony/result screen from `10206`; with no `10206` there was no animation/result
screen. Tutorial action `1100206101` (server type 3, item 11041004 -> character 1004) was not
evaluated after the pull grant, so the tutorial objective stayed pending and blocked task 11002.

Implemented from official evidence:
- `systems_gacha.rs`: per-draw presentation entries in `10206` (item_id, is_new,
  repeat_convert, extra_items) before `10217`/`10721`; character duplicates convert via the
  configured constellation base + extra rule; motives always grant and carry the motive extra
  rule; first-acquisition `is_new` tracked per account; gacha cost `10212` uses reason 46.
- `proto.rs`: full `sc_precious_award_entries` builder matching cs_itembag.proto.
- `gateway.rs`: successful `10720`/`10724`/`10726` replies immediately evaluate main and side
  server waits with finalization, so `1100206101` auto-completes in the pull burst (matching the
  official capture where 10302 FINISH/task 11003/99971 follow the pull).
- Existing tester4 state needs no forced repair: the checkpoint clone recovery test shows the next
  login naturally completes task 11002 via the ownership wait, grants reward `600002` once
  (bag 11201003 17->22, 12240001 9->14, 11401001 3->6), records the finish ledger, emits no
  duplicate 10206, and deducts no extra currency.

## 2. Character overview vs detailed attributes (P1) - fixed (automated; real-client pending)

Root cause: the overview uses `20801`/`20802`, while the detailed panel sends
`20806 CS_Outside_Attrib_Details_Query_Req` and expects `20807`. There was no 20806 handler, so
the generic empty `cmd+1` fallback sent `20807 {}`; the client rendered every base and advanced
attribute as 0. Attribute calculation also ignored derived `_Multi`/`_Add` columns and had a
motive main-stat scaling error.

Implemented: table-driven per-source attribute calculation (Level, Motive, Equipment, refine and
main/sub equipment) in `progression.rs`, shared detail conversion in `attributes.rs`, 20807
builder in `proto.rs`, and 20806 handler in `gateway.rs` resolving owned and temporary instances.
Overview and detailed panel now use the same source; combat still consumes the static recovered
`battle_attributes.json` rows, so this fix does not alter per-character combat rows.

## 3. Wallborne Maze missing movable ball (P1) - server fix implemented (real-client pending)

Root cause: `collection_operate` treated every drop-group container as one-shot forever. The
Wallborne board `102050` (template 201, drop group 9001) and its dynamic children were persisted
with status 3 after the earlier session; subsequent `20100/20101` lists replayed the destroyed
children, so the client rendered the board artwork with no movable ball/objective children (latest
tester4 session contains no `20102` because a completed board immediately returned its old status).

Implemented: `p_collectiontable` metadata now records radar/reset identity (`radar_id` from column
23, `reset`), written by `tools/capture/gen_collection_positions.py`; 20100 normalizes persisted
state by dropping completed resettable maze boards and their children while recording already-paid
child reward cfgs; 20102 on a completed resettable board removes stale parent/children and spawns
fresh dynamic children (20104 before 20103), with child reward gating (`rewarded` /
`maze_claimed`) so replaying the maze does not double-pay. Non-reset containers (for example
template 301 chests) retain existing persistence.

## Verification run

- `cargo test --workspace`: 89 passed, 0 failed.
- `test_revelation_lifecycle.py`: PASS (single/multi 10206/10217/10721 ordering, extras/repeat
  conversion, tutorial auto-completion, reconnect dedupe).
- `test_wallborne_maze.py`: PASS (fresh 4 children, reward once, completed board reset, replay
  spawns fresh children, no double pay).
- `test_integrated_gameplay.py`: PASS across 30 synthetic accounts.
- `test_server_waits.py`: PASS types 3/6/31/41/52; `test_gate4_mechanics.py`: PASS.
- Tester4 clone recovery check PASS (task 11002 finished with authored reward, no extra cost).

## Remaining real-client verification

- Open character detail for tester4 after restart and confirm all base/advanced rows match the
  overview and update after level/motive/equipment changes.
- Visit the Wallborne Maze board after restart/20100 normalization and confirm the ball/objective
  children spawn on approach; verify reset/replay interaction and reward behavior in the client.
- Perform one real pull in Revelations to confirm the 10206 ceremony/result screen and tutorial
  completion; checker test already confirms wire ordering and tutorial wait logic.
- Pre-existing evidence-gated mechanics and prior review residuals remain documented in
  `docs/ALPHA-READINESS.md` and `docs/ASTRA-REVIEW-2026-12-24-GATES-RESOLUTION.md`.

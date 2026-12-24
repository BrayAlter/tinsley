# Tester4 recovery and extended session analysis (2026-12-24)

Archive: `data/logs/session-20261224-1535-tester4-recovery/` (README, SHA-256 manifest, recorder/app/server logs, raw gate stream, client log, tester4 account state).
Timeline: `captures/mitm-1798097716-1.timeline.json/.txt` (5581 events, 222 commands).
Official comparison: `captures/mitm-1797940676-1.timeline.json/.txt` (complete official Mind Palace progression through Time adjustment and first Motive).

## What worked

Automatic login repair of tester4, restored NPC interaction, Mind Palace entry/re-entry, initial investigation objectives and interactions, early-exit rollback, city return, main quest through Mind Palace, time tutorial activation and guide, temporary team activation, Motive menu opening, quest progression to step 11002033.

## Issue 1 - incomplete Mind Palace investigation lifecycle

Official 1797940676:
- After client action `9100100800` (#699 at 299511), server sends `10302` for step `91001009` with action `9100100900` **progress 1**, then `10302` for `91001010` (`9100101000`, `9100101001`). Client later reports `10303` `9100100900` and `9100101001`; server acknowledges them.
- Tester4 1798097716: after action `9100100800` (110455), server `10302` step `91001009` has **no progress** on `9100100900`; client lingers 28s, opens menu, exits via `10013`/`10015` (135028/138968). Server then closes `9100100900`/`9100101001` itself during exit and advances main quest to `11002027`.
- Client log 07:37:07-07:37:15 shows no interaction/10303 sent after the objective at step 91001009; `USPPuzzleSystem`/navigation state had already cleared. Official auto-progress of server exit action 44 is missing in our task engine, so the exit step appeared unfinished and exit via menu bypassed it.
- Secondary task-engine defect: `on_action_update` inserts progress before `jump_to_action_step`, but the jump clears progress; jumps therefore never advance inside the same update. This also causes the Time blocker chain of one-step-late `10302` updates.

## Issue 2 - first Motive reward and equipment tutorial

Official 1797940676 event 999-1007 (329479-329712):
- Client `10303` `1100201800`; server sends `20166 SC_MOTIVE_ADD_NTF` reason 10 with motive element (`motive_id 12031001`, uniq id, level 1, refine 1, claim_time), `10217 SC_AWARD_SHOW_NTF` `{item_id:12031001,item_count:1,is_new:true,type:1,source:10}`, then `10304` `1100201800`.
- Official later `20150` equip at 341274 and `10303` `1100201900` at 347152.
- Tester4: task reached `11002018` and advanced to `11002019` (232924) without any `20166`/`10217` reward; subsequent `20162` queries returned empty `20163` (8158, 41248, 141531).
- Table: task 11002018 action `1100201800` has `server_target_type 1`, `server_param1 "12031001#1"`. `server_target_type 1` is a server item reward action; our handler accepts the client EmptyActionFast but never executes the reward. Item 12031001 is UseType 7 (Motive) with motive parameter 12031001. Existing `progression::grant_items` already routes UseType 7 to `create_motive` and emits 20166 then 10217 with the supplied reason/show_type. Existing `progression_net` motive query/equip/unequip/level/refine/lock/break already exist; only acquisition was missing.
- Existing tester4 save is past 11002018 with no motive. Legitimate recovery: on login scan completed steps for server-target reward actions and grant missing unique rewards once, recording claimed action ids.

## Issue 3 - temporary character combat stats

Official 1797940676 event 1060-1068 (363981-364255):
- `10132 CS_SET_TMP_TEAM_REQ team_type 6 src 1100216 ext 1`.
- `23302` for tmp character `100120` (main 1001) has MAXHP 19,568,976, ATK 2,324,405/multi 3230/add 805,500, DEF 1,335,950/add 248,000, HP 23,096,976; `total_add` 3,528,000 HP etc.
- `23302` for tmp character `100620` (Lorin 1006) has MAXHP 17,743,872, ATK 1,722,904, DEF 1,362,900, HP 21,271,872.
- Tester4 1798097716 event 1646-1648: identical request, but server `23302` sends level-1 flat develop base for both: MAXHP 7,056,000, ATK 428,000, DEF 347,000, no `total_add`/`total_multi`. Client log 07:40:21 shows no attribute profile warning? Server docs confirm only four prologue profiles exist in `data/temporary_characters.json`.
- Table chain: P_TmpCharacterTable.TrainingGroupID -> P_TmpTrainingGroupTable row for world level (GroupID 100120 level 20, TalentDataID 1020, MotiveDataID 100105120, MainEquipmentDataID 10010020, SubEquipment 10010120..10010420; GroupID 100620 level 20 with motive 100604120 and equipment 10060020..10060420). The official values are authored training-group profiles, not player inheritance. Need generate profiles for all 221 P_TmpCharacterTable rows from client tables/routines and verify against the official capture.

## Issue 4 - Time adjustment locked (current blocker)

- Tester4 login `20014` -> `20015 cur_time 401 cur_weather 1`; at 13300 and 144710 client sends `20012 {lock#3:1, slip_to_time#1:1020, weather#2:3}`; our `20013` echoes `lock#4:1, slip_to_time:1020, weather:3` but does not persist them.
- At 471517 (after Time tutorial guide 10104 and feature 34 `GameTimeControlUI` unlock) client sends `20012 {slip_to_time#1:1020, unlock#4:1, weather#2:3}`. Our `20013` omits `unlock#5`; `gateway.rs` 20012 handler only parses fields 1-3 and writes field 4 lock. Client `s_BWGBWT_GameBigWorldTimeSystem` keeps `bIsTODLocked=true` unless response `unlock` is true, so Time adjustment remains locked.
- Official 1797940676: 423579 `20012` unlock -> 423721 `20013 {slip_to_time:1020, unlock#5:1, weather:3}`. `20015` returns persisted current time/weather (1026/3, later 1045/3). Then step 11002033 -> 11002034 (action `1100203400` server_target_type 26, server_param1 `1140` = target minutes/time 19:00). At 445435 client sets time 1140 (no weather field); official `20013 {slip_to_time:1140, weather#3:2}`, then `10302` step 11002034 action `1100203400` progress 1, then `10302` step 11002028, then client reports `10303` 1100203400 + 1100202800 and server advances to 11002035.
- Tester4 final progress step_idx 36 = 11002033 (action EmptyActionFast 1100203300); task never advanced to 11002034 due jump bug. Feature 34 was unlocked at 479730; Time menu opened but time adjustment stayed locked.
- Required reusable fixes: echo lock/unlock; persist world time/weather/lock and return on 20014/20015; complete server_target_type 26 actions when world time reaches the target, emitting current-step progress + next step; keep server time state consistent across relog.

## Systemic gaps identified (for architecture review)

- Task server_target_type coverage is partial: 1 (item reward), 2, 3, 6.. etc unimplemented; 26 only new; 44 special on exit; 20 works; 46 via exit.
- Task action progress/jump ordering can lose progress and desynchronize client/server steps.
- Rewards triggered by quest server actions need a shared reward pipeline and claim ledger, plus migration of old saves.
- Time system state must be server-persisted and drive task/time-dependent conditions instead of static 401/1.
- Temp character profiles only cover four prologue characters; every other story team silently falls back to level-1 stats. Need a generated full profile snapshot and a scanner check.
- Existing tester4 progression must be recovered without manual advancement: login repair for missed prizes and time/task state.

## Implementation status after batch 1

- Issue 1: exit step auto-progress and jump progress ordering fixed in `tasks.rs`; integrated tests pass.
- Issue 2: `server_target_type 1` reward handler, `is_new` award flag, claim ledger and legacy recovery implemented; integrated tests cover first reward, equip/unequip and recovery without duplicating existing bag items. Tester4's saved bag already contains `11201003` and `12240001`; recovery skips present items and grants the missing Motive and absent reward items once.
- Issue 3: `tools/capture/gen_temporary_characters.py` regenerated `data/temporary_characters.json` for all 221 `P_TmpCharacterTable` rows (225 profiles). The four prologue profiles are preserved, official 100120/100620 profiles match the recording exactly, and remaining profiles are marked `derived_approximation`. Real-client combat stat validation pending.
- Issue 4: `20012` now persists and echoes lock/unlock (`unlock#5`), `20014` returns persisted time/weather across relog, and `server_target_type 26` actions complete when the persisted clock reaches the target with `20013` before post-reply `10302`. Integrated section 4g covers tester4's exact chain `11002033 -> 11002034 -> 11002028 -> 11002035`. Real-client verification pending tester5.
- Systemic gaps: compatibility scanner, support matrix, JSON/Markdown reports, persistent matrix and roadmap added; 25 unsupported server action types remain prioritized in `docs/DEVELOPMENT-ROADMAP.md`.

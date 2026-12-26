# Alpha evidence closeout (draft)

Date: 2026-12-27. Baseline: main `5ad75a3` on `feature/official-gameplay-systems`.

Scope: consolidate the remaining exact evidence requirements from local, plaintext
repository sources (authored tables, client Lua already in `recon/scripts_src`,
committed server/driver code, and decoded captures already in `recordings/` or
`captures/`). No fresh captures, no official services/network, no protected
extraction, no authentication or crypto analysis, no server/client code changes,
no commit/push. Only this file is added.

No full-sweep totals are claimed. Historical sweep/report counts belong to older
commits and fixture states and must not be quoted as current. Completion-seeding
or other fixture writes are verification aids, not conformance evidence.

## 0. Status vocabulary

Three axes are kept separate throughout:

- **Conformance** - behavior confirmed by an official decoded capture already in
  the repository.
- **Implementation** - server/driver code committed at `5ad75a3`.
- **Verification** - automated tests and/or real-client checks that exercise it.

Evidence states used below:

- **Captured** - official decoded frames in-repo confirm the rule.
- **Derived-local** - authored tables/client Lua imply the rule, but no official
  capture of the specific row exists; falsifiers still apply.
- **Provisional compatibility** - intentionally non-official behavior retained to
  keep content playable.
- **Blocked** - no locally defensible rule; do not implement, seed, or count.

## 1. Closeout summary (priority reconciled)

Remaining evidence gates, after removing work already completed at `5ad75a3`:

| Priority | Gate | Scope | State at `5ad75a3` |
|---|---|---|---|
| P0 | Case Back multi-ending checkpoint (`10710`/`10711`) | 3 quests: 80509, 80824, 81502 (cases 2006, 2010, 2012) | Blocked; `case_back` returns honest failure |
| P0 | Type 54 `p3=0` | 54 actions / 17 direct + 30 indirect = 47-quest union | Blocked; `p3=1` is captured and implemented |
| P1 | Type 17 mode 2 | 8 actions (3 necessary, 5 optional) / 7 direct + 8 indirect = 15-quest union | Blocked; mode 0 implemented |
| P1 | Type 27 collection | 13 actions / 7 quests | One captured completion (41004); dynamic task-source spawn still blocked; no implementation |
| P1 | Type 51 collection | 3 actions / 3 direct quests; 8-quest union with indirect quests | Blocked; no implementation |
| P1 | Type 49 task-state wait | 10 actions / 10 quests | Blocked; no implementation |
| P1 | Missing battle rows | 5 rows (`102`, `1106`, `34001`, `34002`, `34003`); 3 encounters | Blocked; 41 rows installed; no unpromoted candidates remain |
| P1 | Resource rules residual | Free Time identity/cost/regen; `770003`/cap-9999 official use; insufficient rejection code/display | Vitality capacity 240 / max 9999 / 360000 ms regen / fulltime attr 4 captured and implemented; residual blocked |
| P1 | Gacha conformance | Ordinary randomized pools; tutorial edge cases | Tutorial fresh pool-1001 single pull implemented + captured; ordinary weights/pity/duplicate remain local-default/blocked |
| P2 | Types 47/48 character-story buffs | 12 tasks each, same 12-quest union | Blocked; no implementation |
| P2 | Case 1006 `advance_type=4` | 5 stages (1006104-1006108); 1 direct action (task 11028) | Blocked; framework currently seeds finished stage 1006108 (fixture assistance) |
| P2 | Types 23/33/37/43 scene waits | Type 23: 2 normal actions; type 33: 1; type 37: 1; type 43: 1 | Blocked; no implementation |

Already resolved and **not** remaining evidence blockers: type 41 including
`p2=0`, type 50, type 54 `p3=1`, tutorial fresh-account pool-1001 first single
pull, 12 battle candidate promotions, Vitality config/regen/display, and the
lifecycle negative/circular regression suite. See section 3 and section 4.

## 2. Remaining evidence cards (recognizable action -> exact proof)

### 2.1 P0 - Case Back (`10710`/`10711`) and multi-ending access

Quests: 80509 *Between Meals* (case 2006), 80824 *Miracle of the Waterways*
(case 2010), 81502 *The Gutter Wraith* (case 2012).

- **Player action:** finish one ending of a multi-ending side case, open the
  case/board menu and choose the authored "case back"/checkpoint path to the
  saved branch, then complete the alternate ending.
- **Exact proof needed:** one official capture showing `CS_Case_Back` (`10710`)
  request and `SC_Case_Back` (`10711`) response: case id, `back_type`, target
  stage/checkpoint; resulting `10709 SC_Case_Update_Ntf` state (current stage,
  finished stages/phases, use of `server.save_stages`, e.g. 2006103); clue
  state (`10705`/`10709` fields for owned/on-slot/deduced); retention of the
  first ending; reward/unlock notifications. `systems_world::case_back` currently
  returns an honest failure because none of these semantics are known.
- **Unblocks:** completion of both endings for 3 quests; removes a softlock for
  full completion.
- **Do not substitute:** a sequential framework fixture that seeds both ending
  states. It can exercise `cases.rs` logic but does not prove how a player
  reaches the alternate ending, and must not be reported as natural progression.

### 2.2 P0 - Type 54 `p3=0` task-state wait

54 actions, 17 direct quests (`80436`, `80437`, `80462`, `80463`, `80464`,
`80608`, `80609`, `80702`, `80703`, `80726`, `80727`, `80728`, `80808`, `80819`,
`81206`, `81207`, `910003`) + 30 indirect quests. All 54 `p3=0` actions are
`necessary=true`; 11 steps mix `p3=1` and `p3=0`, 16 steps are `p3=0`-only.

- **Player action:** in a linked-case chain such as *The Scarlet Poison* (case
  2007), while task 80608 waits at step `80608008` on `8060800801`
  (`p1=80602`, `p2=1`, `p3=0`), accept/start/finish the referenced task 80602;
  or in *The Macabre Soirée* wait at `8070200101` (`p1=80713`) around task
  80713's lifecycle.
- **Exact proof needed:** one official decoded `10302 SC_Task_ProgressUpdate_Ntf`
  clearing a `p3=0` action (e.g. `8060800801` or `8070200101`), with the
  referenced task's state at that moment: not started / accepted / started /
  finished / failed / optional-ignored. Also whether `p2=1` is a state value or
  count, and (for mixed step `80608008`, which also has `80601 p3=1`) whether
  `p3=1` and `p3=0` conditions are conjunctive.
- **Current state:** `p3=1` (32 actions / 28 quests) is officially captured
  (`1798202407`: task 70100 FINISH -> action 7010700200 progress in publish
  burst, step 70107002 -> 70107003), implemented and unit-tested. General
  framework passes `p3=1` by seeding `completed_tasks` (completion-affecting
  fixture `pre_seeded_completed_task_type54`), not by driving the referenced
  task naturally. `p3=0` remains an explicit 1202 pending barrier.
- **Unblocks:** up to 47-quest union.

### 2.3 P1 - Type 17 mode 2 clue predicate

8 actions: necessary `8043100800`/`8043100801` (task 80431 step 80431008) and
`8160700200` (task 81607 step 81607002); optional `8070101805`,
`8081401908`, `8120100906`, `8140100603`, `8150100709`. 7 direct + 8 indirect =
15-quest union.

- **Player action:** in *The Vanishing Silhouette* (81607), place clues
  `2018205` and `2018206` on the Evidence Board and deduce them; in *The Perfect
  Blend* (80431), do the same for groups `2013201#2013202` and
  `2013204#2013205#2013206` (group semantics probe).
- **Exact proof needed:** official Evidence Board capture completing
  `8160700200` (and ideally `8043100800`/`8043100801` for `#` grouping), showing
  the `ClueStatus` fields before and after the `10302` update: `clue_id`,
  `on_slot`, `node_id`, `gain_time`, `deduced`. Or recovered client Lua that
  implements mode 2 and the `#` combination rule.
- **Why ownership is insufficient:** in 81607 both listed clues are already
  granted before the mode-2 step (`2018205` by `8160702100`/`8160600600`;
  `2018206` by `8160702700`/`8161000400`), so plain ownership (mode 0) is true
  at the wait and cannot distinguish mode 2.
- **Current state:** mode 0 (`clues_owned_for_wait`) implemented; mode 2 returns
  a 1202 pending barrier. Adjacent client Lua
  (`s_BW_C_Case.lua` fake-data stage helper) requires `Deduced` state but is not
  the server wait predicate; equating mode 2 with Auto/deduced is unproven.

### 2.4 P1 - Type 27 collection wait

13 actions / 7 quests. Split by evidence class:

- **Captured completion:** action `4100400700` (task 41004 step 41004007,
  `p1=21800001`, `p2=3002`) in official capture `1798202407` timeline
  (`recordings/recovery/official/20261225-203913-official/decoded/...`
  lines 27376-27416): step entry `10302` at t=4039960 -> `20104` task-source
  object at t=4039961 with `uniq_id=1000000056`, `cfg_id=3002`, `status=1`,
  `block_id=100`, `location={152626,44604,32497}`, `from_type=4`, `from_id=4100401`;
  client `20102 op=1` at t=4042950; `10212` (bag 21800001 x4), `10217` (award
  21800001 x1), `20103` (`status=3`) and `10302` action progress 1 all at
  t=4043093, then next step 41004008. The wait did not clear on spawn, prior bag
  ownership, or client report (`10303` arrived later at 4043124).
- **Blocked questions:** the **dynamic task-source spawn producer**. The current
  server has no producer for `from_type=4` 20104 objects: `CollectItem` lacks
  `from_type`; `proto::collection_item_msg` and `sc_collection_data_ntf`
  hardcode `from_type=2`; existing 20104 producers are container children,
  reset lists, and battle unlock. `from_id=4100401` appears in no local
  `tasks.json`/`gameplay.json` row, and its derivation from task/step is
  unproven. The match discriminator is also unproven (does a static template
  3002 placement or prior `p1` ownership clear an in-scope wait?); template 3002
  exists at 148 static world uniq IDs.
- **Other rows with no capture:** `3112201600` (task 31122, `p1=21700063`,
  `p2=40057`) and `8020500100` (task 80205, `p1=21700083`, `p2=40076`) have the
  same authored fixed-drop relation as 41004 but no spawn sample; `90360200`,
  `90360201`, `90370100`, `90390200` (tasks 9036/9037/9039, `p2` empty) and six
  `610399000100`..`610399000105` actions (task 61039900, `p1=0`, `p2=111661..111666`
  static placements) have no capture.
- **Exact proof needed:** (a) decoded capture of step `31122016`/`80205001`
  entry showing the `20104` for cfg `40057`/`40076` (cfg, `from_type`, `from_id`,
  status, block, location, timing vs `10302`) or a recovered server table/rule
  mapping task/step to spawn cfg/from_id/location; (b) the task-source rule
  defining `4100401` for 41004/41004007; (c) a discriminator capture where an
  in-scope step is active while the player collects a pre-existing static
  same-cfg placement or already owns `p1`; (d) captures for `p2`-empty and
  `p1=0` variants showing whether completion is item ownership, pickup event,
  per-uniq, or all six.
- **Current state:** not implemented. The only bounded contract supported by
  evidence is a post-commit event match for the three `p1+p2` rows keyed on the
  actually operated task-source object and its committed grant (no ownership
  fallback, no cfg-only global match, no spawn-only clear). The spawn producer
  is a prerequisite for real gameplay.

### 2.5 P1 - Type 51 WantedPoster collection wait

**True scope: 3 actions in 3 direct quests** - `8030500200` (task 80305 step
80305002, `p1=20002`), `8070103100` (task 80701 step 80701031, `p1=20003`),
`8070700500` (task 80707 step 80707005, `p1=20003`). The 8-quest figure is only
the union including 5 indirect prerequisite-dependent quests; it is not 8 direct
quests and not task 61004.

- **Player action:** in *Death of a Writer* (80305) or *The Macabre Soirée*
  (80701/80707), enter Wanted Poster collection mode and collect a wanted-poster
  world object of template 20002 (2 authored placements) or 20003 (38 authored
  placements).
- **Exact proof needed:** one official completion capture of
  `8030500200`/`8070103100`/`8070700500` showing `20100`/`20101` list
  request(s) (including whether they follow `InitWantedPosterCollectionList` /
  `InWantedPoster`), the `20102`/`20103`/`20104` frames for cfg 20002/20003, and
  the `10302` clear; a second row with the other cfg to establish whether one
  pickup, per-placement uniq, or all placements are required.
- **Authored facts:** 20002/20003 are `P_CollectionTable` rows with
  `WantedPosterUsed=true`, `AutoDestroy=true`, `DropID [311001]` ->
  `drops[311001].fixed=[[770013,15]]`; client `FilterWantedPoster` only filters
  UI visibility. `WantedPosterUsed` is not proven to be the completion predicate.
- **Matrix drift:** `quest_support_matrix.json` type 51 text saying "all on task
  61004, server_param1=61004, server_param2=61005001/6100600x" is wrong and stale;
  the authored rows and params above are correct.

### 2.6 P1 - Type 49 task-state wait

10 actions / 10 quests: `41007` (waits `p1=1030401`), `80101-80105` (wait
`80107`, *Extraterrestrial Tales*), `80201`, `80202`, `80204`, `80205` (wait
`80210`, *Legend of the Werehound*). All `server_param2=1`.

- **Player action:** reach the final objective of those side cases / 41007 and
  accept, start, or finish the referenced linked task (e.g. 80107 or 80210) as
  the case publishes.
- **Exact proof needed:** official decoded capture of one type 49 action
  clearing (e.g. `80101...` / `80201...` / `41007...`) showing the referenced
  task's state at that moment (accepted vs started vs finished vs published) and
  whether `p2=1` is state/mode; also how case acceptance/publish relates to the
  wait. No capture contains these actions.
- **Note:** 80205 also needs type 27; 80201-80205 are included in the 10-quest
  type 49 scope.

### 2.7 P1 - Missing battle attribute rows

Missing rows: `102`, `1106`, `34001`, `34002`, `34003`; 41 rows installed
(12 promoted in `46da4ca`; the 13th previously recovered candidate, AttributeID
6, was already installed, so no unpromoted candidates remain). Missing rows are
absent from all local logs/packages; sibling cloning/fabrication is invalid.
Three encounters currently refuse partial `20909` row sets:

- **Experimentum Albi I** / dungeon `206061`: requests `34001`, `34002`, `34003`.
- **Encounter `11410901`** (`c_customworldbattle[11410901]`, field `108114101`,
  expert 11 custom battle): requests `102`.
- **Encounter `320000`** (monster instance `4200109` overrides FightAttribute to
  `1106`, level 80): requests `1106`.

- **Player action / proof:** run each named encounter on an official client
  with raw mitm capture and the same role/world context so `20909 SC_Get_Battle_Data_Rsp`
  / request `attr_ids` and the encrypted row payload for the requested AttributeID
  can be decoded; the row must match AttributeID, explicit row ID, growth ID,
  and official row shape/scaling. One capture per encounter.

### 2.8 P1 - Resource rules residual (Vitality/Free Time)

Already captured and implemented: Vitality capacity 240 (StaminaRegenMax),
MaxStamina 9999, regen interval 360 s (360000 ms), fulltime attr 4 model
(240->210 with fulltime +30*interval; 210->150 with +60*interval; ticks hold
fulltime fixed), business reward costs 30 base / 60 Multi, 10205 attr 3/4,
10016 live stamina/fulltime (a6efc94; tests). Remaining **evidence** gaps:

- **Player action / proof:** (a) claim a Vitality-costing reward with base and
  Multi options and capture the debit/10205/10016 transaction ordering, including
  an insufficient-Vitality attempt (the server's error code 5 is provisional;
  official rejection code/UI is uncaptured); (b) use Vitality restoration item
  `770003` and any over-240/replenishment path to establish total-cap
  (`MaxStamina=9999`) and overflow behavior (authored item `use_type=3` gives
  `param[1]=1`; no capture shows item use or above-240 replenishment); (c) spend
  Free Time in the Café/coffee flow to establish its numeric identity, balance,
  authored cost, regeneration, and debit order; `coffee_claim` currently grants
  replay rewards without a validated Free Time debit and intentionally withholds
  daily subtype 114; (d) daily subtype 167/28/10 triggers remain unrecorded.
- **Not evidence gaps:** 10016 `role_info.global_conf#3` emission from
  `P_ServerGlobalConfig` and a proactive online 10205 tick timer are
  implementation work (observed values/schedule already captured); a pending
  worktree version of global_conf and manual AddStamina item use is not part of
  `5ad75a3`.

### 2.9 P1 - Gacha conformance boundary

- **Captured / implemented:** fresh-account first **single** pull on tutorial
  pool `1001`: `10722` -> `10723` `is_first_gacha:true`, `10720 {pool_id:1001,
  action_id:...}` -> `10721`, bag/money changes, `10107` newcomer `1004`,
  `23916`, `10206`, `10217` including `11041004`, `20802`, unlock updates, then step
  `1100206101` progresses and `10304` is sent. `systems_gacha.rs` has an isolated
  `tutorial_recruitment` branch (pool 1001, single, cost `21100001 x1`, reward
  `11041004` resolved via item table `use_type=6`, extra `21100003 x3`) with
  preflight fail-closed and Rust tests; `afbb840`.
- **Blocked / not conformant:** ordinary randomized gacha probabilities, pity,
  featured guarantee, duplicate conversion, rebate/self-select rules are absent
  from client tables; `data/gacha_rules.json` is explicitly
  `local-default-not-official`. Tutorial edge cases are also uncaptured:
  first ten-pull, prior/other-banner first action, duplicate/already-owned
  tutorial item, `action_id` semantics, exact `23916` payload, strict full-burst
  ordering. `11002`'s step-entry scripted Lorin grant remains provisional
  compatibility; the official capture shows Lorin arriving in the tutorial gacha
  result (`10107` after `10720`), not at step entry, and the no-gacha direct
  path has no official timeline.
- **Exact proof needed:** official gacha recording/pool state for an ordinary
  banner draw and the uncaptured tutorial variants; one official capture of the
  ordinary `10206`/`10217`/`10721` sequence with weight/pity/duplicate rules.

### 2.10 P2 - Types 47/48 character-story vehicle buffs

12 tasks each, same 12-quest union: `11113701`, `11123701`, `11133701`,
`11143701`, `11213701`, `11223702`, `11233701`, `11243701`, `11253701`,
`11263701`, `11413701`, `11423701`. All use `p1=160001#160002` (both types);
`P_OutsideBuffTable` TargetType 8 = Vehicle: 160001 stamina recovery speed
+1,000,000 (DurationTime 1, RefreshOnReuse), 160002 stamina cost modifier 2000
(DurationTime 9999).

- **Player action:** in one companion Character Story (e.g. 11233701), perform
  the vehicle/stamina action at the client target-55 step before
  `112337010201` (type 47) and the target-33 step before `112337010400`
  (type 48).
- **Exact proof needed:** one complete official character-story step showing the
  player/vehicle action, outside-buff apply/remove/expiry frames, and
  `10302`/`10304` progress for both waits (does 47 apply both buffs, check both,
  or enter vehicle state; does 48 remove/require removal/observe expiry; server-
  side duration/RefreshOnReuse/battle-expiry behavior). Both types are required
  for any of the 12 tasks.

### 2.11 P2 - Case 1006 `advance_type=4`

Five server stages 1006104-1006108 have `advance_type=4` with all clues
`put_type=2 Auto`; `CaseStageAdvanceType` in client enum defines only Auto=1,
Task=2, Publish=3. Task 11028 step 11028013 action `1102801300` (type 18)
waits on stage 1006108; stage completion also involves `1102800501` granting
clues `1006204#1006211` (type 8) and `1102801200` (type 34) completing stage
10061030. The framework currently passes 11028 by seeding finished stage
1006108; that is fixture assistance, not natural evidence.

- **Player action:** play *Cinderellas Case* (case 1006) through the
  Evidence Board stages 1006104 -> 1006105 -> 1006106 -> 1006107 -> 1006108,
  placing/deducing clues 1006204..1006212 as authored.
- **Exact proof needed:** one official capture showing `10709 SC_Case_Update_Ntf`
  / `finished_phase` progressing through those stages and `10302`/`10304`
  completion for `1102801300`, or a recovered client/server definition naming
  StageAdvanceType 4. Do not equate value 4 with Auto solely because clues are
  Auto-put.

### 2.12 P2 - Types 23, 33, 37, 43 world/scene waits

- **Type 23:** 2 normal step actions only - `2112001800` (task 21120 step
  21120018, `p1=234`, map 234) and `7010006200` (task 70100 step 70100062,
  `p1=100`, map 100). The remaining rows in the matrix (currently reported as
  217 `fail_action` rows) are dormant because `fail_action` ids are not executed;
  do not size work from a row count of 187/219. Proof: official capture of
  either normal action clearing with map state / arrival / transition frames and
  `10302`/`10304`; fail_action sample only if a reachable fail path is intended.
- **Type 33:** `4100600100` (task 41006, `p1=0`). Proof: capture of step
  `41006001` clearing with scenario/scene state at that moment.
- **Type 37:** `2112003000` (task 21120 step 21120030, `p1=2`, map 262; same
  step has type 44 exit to `262001001001`). Proof: capture of the step clearing
  with map/scene state, including interaction with the type 44 exit; task 21120
  also needs type 23, and 21136 depends on 21120.
- **Type 43:** `4100800200` (task 41008, `p1=0`, adjacent type 4 map action).
  Proof: capture of step `41008002` clearing with the scene/map event at that
  moment.
- **Player action:** play 21120 through map 234/262 transitions and companion
  stories 41006/41008 through their scene steps; one capture can cover adjacent
  steps if reachable in the same session.

## 3. Already resolved - do not list as remaining evidence blockers

| Mechanism | Conformance | Implementation at `5ad75a3` | Verification |
|---|---|---|---|
| Type 41 reply waits (7 actions / 7 quests), including `p2=0` row `11100100101` | Exact-option reply captured (`1797997335`, letter 31150007 option 5001 -> 10302 4100500900). `p2=0` is **derived-local**: letter 31150009 ReplyTemp 46 has single option 46001; client cannot send 0; no capture of this row | `451fb1c`: exact match when `p2!=0`; `p2=0` resolves only if ReplyTemp authors exactly one option, else pending; 23002 delivery; 23005 burst hook | Rust `story_letters` tests; `test_letter_waits.py` type41-p2zero; `test_server_waits.py` type41-letter; real-client pending; falsifiers in `LETTER-PREDICATE-EVIDENCE.md` §9 |
| Type 50 read wait (4 actions / 4 quests: 2100100200, 11100400200, 11101700101, 8080100200) | **Derived-local**: all four letters lack ReplyTemp; opening sends 23003 -> 23004; no capture of these rows | `451fb1c`: satisfied by `letters_read` (READ or later); added to progress/authoritative/burst hooks | Rust + `test_letter_waits.py` type50; 21001 general driver still deferred pending bridge (see §5); real-client pending |
| Type 54 `p3=1` (32 actions / 28 quests) | Captured (`1798202407` publish burst) | `gateway.rs` completes when referenced task in `completed_tasks`; matrix mode p3=1 implemented_auto_tested | `test_type54_task_wait.py`; framework general passes use `pre_seeded_completed_task_type54` completion fixture, so those sweep rows are fixture-assisted, not natural |
| Tutorial pool-1001 fresh first single pull | Captured (`1797997335`) narrow case | `systems_gacha.rs tutorial_recruitment` isolated (afbb840); fail-closed; ordinary gacha still local-default | Rust tests in `systems_gacha.rs`; real-client Revelation lifecycle earlier; edge cases blocked (§2.9) |
| Battle candidate promotion | Official O log rows | 12 promoted `46da4ca`; 41 rows installed; 13th attr 6 already installed; no unpromoted candidates | `test_battle_candidates.py`; `test_dungeon_enemy_rows.py`; 5 rows still blocked (§2.7) |
| Vitality config/regen/fulltime | Captured 10016/10205 | `a6efc94`: config 240/9999/360000 ms, lazy reconcile, spend, fulltime attr 4, 10205 attr 3/4, 10016 live values, business reward 30/60 debit, subtype 22 | Rust tests; pending worktree adds 10016 global_conf + manual AddStamina item use (not in 5ad75a3) |
| Lifecycle negative/circular regression suite | Local semantics | tests added by `772ec2a` | `test_quest_lifecycle_edges.py` covers negative type20/type3, duplicate finalization/action/side rewards, bounded cycle sweep, monotonic steps; `test_quest_lifecycle_regressions.py` covers 11002/11026/11009. Registry P2 lifecycle row is superseded |

## 4. Stale priority/claim reconciliation

| Source (baseline) | Stale or misleading claim | Use instead |
|---|---|---|
| `EVIDENCE-BLOCKER-REGISTRY.md` line 3 | Historical sweep totals at `230121f` / tested `16b55b2`; predates `451fb1c`, `772ec2a`, `2c8c944`, `d364368`, `32662ab`, `5ad75a3`, and fixture-provenance categories | Do not quote totals as current; cite per-mechanism status from this draft/matrix. No current sweep total is claimed |
| Registry P1 "Letter predicates" (type41 p2=0, type50, blocks 6 quests) | Listed as unresolved P1 blockers | Both implemented in `451fb1c` and matrix `implemented_auto_tested`; no longer evidence blockers. Conformance caveat: p2=0 and type50 are derived-local, not captured; 21001 general-driver bridge remains pending |
| Registry P1 "World collection predicates" | Rows combine type27 (7), type51 (8 quests), 23/33/37/43 and say "no captures"; omit type49 and the captured 41004 completion | Type51 true count is **3 actions / 3 direct quests** (80305, 80701, 80707); 8 is the union with 5 indirect. Type27 is 13 actions / 7 quests; only `4100400700` is captured; dynamic spawn still blocked. Type49 (10 actions/10 quests) must be added as its own gate. Type23 live scope is 2 normal actions; type33/37/43 one each |
| `quest_support_matrix.json` type 51 | "3 actions all on task 61004 steps ... server_param1=61004 ... server_param2=61005001/6100600x" | False; actual rows are 8030500200 (80305, 20002), 8070103100 (80701, 20003), 8070700500 (80707, 20003). Matrix needs correction by its owner |
| Registry P1 "Tutorial recruitment / gacha" | "no draw handler from earlier audit, worker audit pending"; "pity/guarantee absent" | Draw handler exists (`10720`/`10721`; pool info `10722`/`10723`; rebate/self-select); tutorial deterministic path implemented and tested (`afbb840`). Ordinary probabilities/pity/duplicate/featured remain local-default-not-official; edge cases blocked. Provisional 11002 step-entry grant still compatibility-only |
| Registry P1 "Missing battle rows" | 41 installed (12 promoted), 5 absent - mostly accurate; `QUEST-EVIDENCE-BLOCKER-REPORT` says 13 candidates await promotion | Promotion is resolved: 12 promoted; AttributeID 6 (13th candidate) was already installed; no unpromoted candidates. Only the 5 missing rows remain blocked |
| Registry P1 "Resource constants" | "Unknown capacity/max/fulltime formula/Free Time ID" | Capacity 240, max 9999, interval 360 s, fulltime attr 4 formula are captured and implemented (`a6efc94`). Remaining evidence is narrower: item 770003/overflow above 240, insufficient rejection code/display, Free Time identity/cost/regen, daily subtypes 167/28/10/114 |
| Registry P2 "Lifecycle regression gaps" | Circular dependency, duplicate/reward negative tests, map-entry/exit cases not automated | `test_quest_lifecycle_edges.py` and `test_quest_lifecycle_regressions.py` exist (`772ec2a`); remove from open blockers; only minor map-entry/exit test hardening may remain |
| `QUEST-EVIDENCE-BLOCKER-REPORT.md` (baseline `222f807`) | Historical executable totals (742/72/96 etc.) and upper-bound 807/103; says type54 p3=1 driver missing, type41 p2=0/type50 unimplemented, battle candidates pending, type27 no capture | Historical only. Type54 p3=1, type41 p2=0, type50, battle candidate promotion, and 41004 capture are superseded by later commits/docs; its per-blocker evidence descriptions for 17 mode2, 49, 27 spawn, 51, 47/48, 23/33/37/43, advance_type4 remain useful |
| `docs/reports/quest-compatibility-report.md` | Rows still mark type41 p2=0 and type50 pending/insufficient; unsupported list includes 50 and 54 p3=1; generated before `451fb1c` | Do not follow its status rows; regenerate from current matrix (`quest_support_matrix.json`). Its inventory counts are data counts, not playability proof |
| `UNSUPPORTED-TYPES-PRIORITY.md` (snapshot `ff1496f`) | Type54 "no official capture"; type41 p2=0 "do not guess"; type50 "not confirmed"; type27 listed as only 3 actions; type23 row count 187 | Type54 p3=1 capture/implementation and 41/50 local resolutions are newer; type27 has 13 actions/7 quests and one capture; type23 has 2 live normal actions plus dormant fail_action rows (matrix currently 217). Its priority ordering and "do not guess" rule are superseded by this draft's reconciled list |
| `TUTORIAL-RECRUITMENT-NEXT-SLICE.md` (baseline `772ec2a`) | Verdict "not currently isolated"; tutorial branch still reads local-default rules | Superseded by `afbb840` isolation/fail-closed tutorial branch. Its blocked list for ordinary gacha odds/pity/duplicate and tutorial edge cases is still valid |
| `TARGETED-VERIFICATION-PLAN.md` item 11 and `ALPHA-READINESS.md` P1/P2 lines | Still list "41 p2=0 (111001)", "50 received-vs-read" as evidence-gated; list 10 unsupported types including 50/54; test counts stale | 41 p2=0 and 50 are implemented; remaining gates are those in §1 (17 mode2, 49, 27/51, 54 p3=0, 47/48, 23/33/37/43, advance_type4). `ALPHA-READINESS` summary is historical |
| `QUEST-IMPLEMENTATION-CHECKLIST.md` items 2, 4, 5 | Item 2 case34 as driver-only; item 4 "local predicate research - NOT STARTED"; item 5 battle promotion "NOT STARTED" | Item 2 is EVIDENCE BLOCKED on 10710/10711; item 4 is partly done via LETTER/PREDICATE/WORLD evidence notes with listed blockers; item 5 done (41 rows, no unpromoted candidates). Checklist entries are historical narrative |
| `PREDICATE-LOCAL-TRIAGE.md` (baseline `d364368`) | Says type27/51 were not re-triaged and remain as matrix records | Its four blocker dispositions (advance_type4, 17 mode2, 47/48, 54 p3=0) are current; WORLD-PREDICATE-EVIDENCE supersedes the type27/51 status text |

## 5. Truly independent implementation work (no new evidence required)

These lanes do not require any missing capture or predicate semantics and can
run independently of the evidence blockers, with the caveats noted. They must
still be classified as implementation/verification, not conformance.

| Lane | Why it is independent | Current state at `5ad75a3` | Acceptance / caveat |
|---|---|---|---|
| A. Pending worktree validation and landing: 10016 `global_conf#3` + manual AddStamina item use; 21001 letter-delivery bridge | 10016 values observed in official capture; `P_ServerGlobalConfig` authored; AddStamina item table authored (770003 etc.); 21001 letter 31150092 Event=3 trigger 11010 authored; type50 predicate implemented | **Not in `5ad75a3`**; uncommitted working tree (checklist line 16: 157 Rust tests with manual Vitality/10016; 21001 bridge pending). Loopback not green: unrelated onboarding items in Vitality test, stale binary in first 21001 run | Validate with focused loopback; commit only after green. 21001 trigger activation is labelled completion-affecting (`pre_activated_event3_trigger_task`) in the working tree, so it must stay fixture-assisted/seeded_prerequisite, not natural; earlier setup-only wording in `21001-LETTER-DELIVERY-BRIDGE-PLAN.md` must not be used to claim natural progression. Manual AddStamina above-240/770003 official capture remains conformance evidence gap (§2.8) |
| B. Online 10205 regeneration tick timer | Schedule and values already captured (360000 ms; attr 3 +1 ticks; attr 4 fixed while regenerating); lazy reconcile implemented | Not implemented; server reconciles on login/10016/22600 only | Add session timer; verify tick cadence/persistence; keep evidence-backed anchor model; no new capture needed |
| C. Fixture retirement for already-implemented semantics | Type 54 p3=1 semantics captured; type 17 mode 0 ownership implemented; type 52 shop purchase, type 26 world time, type 17 mode 0 clue grants and type 8 clue actions, type 18/34/36 stages have official/derived implementation | Framework `seed()` still writes completion-affecting fixtures (`pre_seeded_completed_task_type54`, `pre_owned_clue_type17`, `pre_seeded_shop_purchase_type52`, `pre_seeded_world_time_type26`, `pre_seeded_inventory_type2_3`, `pre_finished_case_stage_type18/36`, `pre_current_case_stage_type34`, etc.) | Replace fixtures with authored drivers where feasible (drive referenced task for p3=1; real 10402 purchase; real 20012 time set; authored clue/stage actions); keep p3=0/mode2 barriers; do not call fixture-assisted rows natural until replaced. Scope is verification/implementation, not evidence |
| D. Verification and report regeneration | Current matrix has granular mode data; audit tool and runner exist | Reports are stale (`quest-compatibility-report.md` predates 451fb1c; matrix 51/27 text stale). Pinned sweep re-audit pending | Regenerate compatibility report from current matrix; fix matrix type51 text/type27 evidence text (owner); re-audit pinned sweep with exact staged input; do not publish full totals until merge is validated. Type53 41012 fixture-assisted chain acceptance rerun fits here |

**Type26 fixture-retirement note (focused test, not yet integrated):** `tools/capture/test_type26_world_time_retirement.py` proves task `31081`'s sole non-client wait (`3108102000`, type 26, target `1140`) can be driven without `pre_seeded_world_time_type26`: with only the authored start cursor seeded (clock left at default `401`), real `20012` requests drive the wait (`20013` before the two `10302` frames for step `31081020` action progress 1, then step `31081021`), a wrong target `1020` emits no task frames and a premature `10303` is rejected `1202`, all 42 authored steps finish with one `10302` FINISH, and reconnect is idempotent. Baseline run of current `seed()` on `31081` still reports `seeded_prerequisite` `world_time:1140`; replace that seed write/10303 report with the real `20012` producer during integration before calling the row natural.

Explicitly **not** independent implementation work (do not schedule as
evidence-free unblocks):

- **Type 27 post-commit matcher alone.** The three-row event matcher is bounded
  and reviewable, but it depends on the missing spawn producer/provenance
  contract (`from_type=4`, `from_id`, task/step linkage) and cannot clear any
  real quest until that exists. It is not a standalone unblock and must not
  degrade to ownership or cfg-only matching.
- **Case 34 sequential fixture.** A per-ending test fixture does not prove the
  alternate-ending access path; keep 80509/80824/81502 blocked on 10710/10711.
- **All predicate semantics gates** (17 mode2, 47/48, 54 p3=0, 49, 51, type27
  variants, 23/33/37/43, advance_type4): implementing any guessed rule is
  invalid.
- **Ordinary gacha weights/pity/duplicate/featured rules** and full tutorial
  edge conformance: local defaults are not official; need capture.
- **Missing battle rows and Free Time/770003/inadequate-Vitality official
  evidence**: do not fabricate rows or constants.

## 6. Minimum capture asks (planning only - none performed here)

If official recording is authorized later, the smallest set that closes the
gates above is:

1. One multi-ending side case session (Between Meals / case 2006 preferred)
   switching endings with `10710`/`10711` and resulting stage/clue/ending state
   -> case34/80509/80824/81502.
2. One major-case session (*Scarlet Poison* / *Macabre Soirée* / *Perfect Blend*
   and *Extraterrestrial Tales* / *Legend of the Werehound*) accepting/publishing
   linked tasks while side objectives wait -> type54 p3=0 + type49.
3. Evidence Board capture during *The Vanishing Silhouette* / *Perfect Blend* and
   *Cinderellas Case* 11028 -> type17 mode2 + advance_type4.
4. World/collection session: step entry + pickup for 31122/80205 (type27 spawn),
   a static same-cfg/discovery discriminator, 9036/9037/9039 and 61039900, one
   Wanted Poster completion for 80305/80701/80707 -> type27 + type51.
5. One companion Character Story (e.g. 11233701) with vehicle buff apply/remove
   -> types 47/48.
6. Named encounters with raw capture: Experimentum Albi I (206061), 11410901,
   320000 -> missing battle rows.
7. Simulation/Combat Training/Café session: base/Multi claims, insufficient
   Vitality, item 770003/over-240 replenishment, Free Time spend, coffee claim ->
   resource residual.
8. Ordinary gacha draw (plus tutorial ten-pull/edge if reachable) -> ordinary
   gacha rules/conformance.

Do not record new captures solely to demonstrate behavior already shown by
automated tests; reuse the existing in-repo decoded captures first.

## 7. Non-claims

- This draft is a local documentation consolidation only; it performs no fresh
  captures, no official network access, no protected extraction, no
  authentication or crypto analysis, and no commit/push.
- No full-sweep pass/not-drivable/not-eligible totals are asserted as current.
- Fixture-assisted/seeded results are not natural progression; derived-local
  rules are not official conformance; automated tests are not real-client
  verification.

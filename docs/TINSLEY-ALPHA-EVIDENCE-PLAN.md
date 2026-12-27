# Tinsley alpha evidence plan — manual observations and authorized plaintext asks

Date: 2026-12-27. Baseline: main `090faab` on `feature/official-gameplay-systems` (latest
observed tip `1f4aca9` is the docs-only evidence-registry reconciliation).

Scope: planning only. This file converts the remaining evidence cards in
`ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md` (and the type 27/51 detail in
`WORLD-PREDICATE-EVIDENCE.md`) into one prioritized, minimal set of safe manual
normal-play observations plus authorized plaintext data asks. It performs no
capture, no service contact, no extraction and no code change; only this file is
added. No commit/push.

Inputs reused (read-only):

- `docs/ALPHA-EVIDENCE-CLOSEOUT-DRAFT.md` §1, §2, §6 — every remaining gate and card below.
  Its §3 resolved rows (type 41 including `p2=0`, type 50, type 54 `p3=1`, tutorial
  pool-1001 fresh single pull, 12 promoted battle rows, Vitality config/regen/fulltime,
  lifecycle regressions) are **not** targets.
- `docs/WORLD-PREDICATE-EVIDENCE.md` — type 27/51 capture facts, fixed-drop relations,
  placement counts and open questions.
- `tools/capture/check_encounter_coverage.py` — run at this tip, **PASS**: 41 installed
  battle-attribute rows / 5 missing across 3 named encounters; 13 type 27 + 3 type 51
  actions classified; static placements 3002=148, 20002=2, 20003=38, 202=36,
  40057/40076/40007-40010=0; encounter anchors (stage rows / task action) verified.
- `docs/TINSLEY-OVERNIGHT-CLOSEOUT.md`, `docs/RESOURCE-INTEGRITY-FINDINGS.md` — what is
  already implemented/verified so this plan does not re-ask for it.

## 0. Rules of the road

### 0.1 Allowed evidence

1. **Manual normal-play recording** — screen video, or a before/after screenshot pair,
   of an authorized play session: starting condition → action → visible transition.
   Trim to the deciding window; keep the quest tracker and relevant panel in frame.
2. **Already authorized plaintext gameplay export** — authored tables, rules or
   application records the project is already permitted to read (same class as the
   tracked `data/` sets), used where the missing fact is a definition, constant, row
   or hidden state rather than something displayed on screen.

Nothing else counts as evidence for these gates.

### 0.2 Not allowed

- Packet interception, proxy/mitm logging, raw-frame decoding, replay of packets.
- Credential access, shared logins, 2FA codes, or account identifiers in frame/metadata.
- Modifying the launcher or client, modified clients, injected scripts/DLLs.
- Crypto defeat, key extraction, decryption of protected payloads.
- Extracting protected combat rows (battle attribute rows are plaintext-source only, B1).
- Live official service contact, automation or probing from this project. A session
  runs only in a play environment the project is authorized to use; if that is not
  authorized, leave the gate blocked and wait for an authorized plaintext export.
- Collection setup that bypasses protections: no GM/console/dev commands, no save or
  state edits, no pre-unlocked placements, no forced quest activation, no pre-spawned
  or pre-owned objects. Play to the step; let the objective marker lead.
- Fixture/seeded/checkpoint-edited state presented as natural play.
- Re-recording behavior already shown by an in-repo capture or automated test.

### 0.3 Technical blocker vs verification gap

- **Technical blocker** — at this tip the mechanism or data is absent from the private
  server/build, so normal play on the private build cannot produce the transition. The
  observation must come from an authorized environment that already has the behavior, or
  from an authorized plaintext export. Implementation stays blocked until then.
- **Verification gap** — the rule/mechanism is already implemented and locally tested
  (captured or derived-local). What is missing is a real-client/authorized-observation
  confirmation on the private build, or confirmation of official behavior of an
  already-implemented path. No new predicate semantics are learned.

Each card tags which applies. Do not use an observation to "verify" a mechanism that is
not implemented; do not use tests or fixtures to claim conformance. A local clip of the
private build reproducing a derived-local rule is verification, not new conformance.

### 0.4 What video/screenshots can and cannot prove

- **Can:** on-screen state before/after; order of visible events; which UI state a tick
  coincides with; balances/counts; buff icons; error dialog text; map loads; board
  slot/deduced indicators.
- **Cannot:** protocol ids/opcodes, server-side task states the UI does not display,
  exact numeric rows or constants, probabilities that are never shown. For anything not
  visible, record "not visible" and send that distinction to an authorized plaintext
  export. Never guess a hidden value from a visible proxy.
- A non-clear is evidence too: if the objective stays pending after the action, record
  it exactly; it falsifies the guessed rule.

## 1. Priority summary

| Card | Pri | Gate(s) and rows | Blocker class | Minimum artifact |
|---|---|---|---|---|
| O1 | P0 | Case Back `10710`/`10711`; quests 80509, 80824, 81502 (3 quests) | Technical — `case_back` honest failure | 1 clip: *Between Meals* (case 2006) |
| O2 | P0/P1 | Type 54 `p3=0` (54 actions / 17 direct + 30 indirect = 47-quest union); type 49 (10 actions / 10 quests) | Technical — pending barrier / no arm | 2 clips across linked cases |
| O3 | P1 | Type 17 mode 2 (8 actions / 15-quest union); case 1006 `advance_type=4` (5 stages, task 11028) | Technical — mode 2 pending; enum 4 undefined | 2 clips: board + *Cinderellas Case* |
| O4 | P1 | Type 51 (3 actions / 3 direct quests; 8-quest union) | Technical — predicate unknown, not implemented | 1 clip: poster completion (+ other cfg if reachable) |
| O5 | P1 | Type 27 (13 actions / 7 quests) | Technical (spawn producer) + verification (discriminator) | 1 clip: 31122/80205 step pickup; optional discriminator/variants |
| O6 | P1 | Vitality residual + Free Time | Mixed: technical (Free Time) + verification (Vitality paths) | 1 session, 3–4 short clips |
| O7 | P1 | Ordinary gacha; tutorial edges; natural tutorial entry | Mixed: technical (ordinary rules) + verification (tutorial/11002) | 1 session: ordinary single + ten-pull; tutorial edge if reachable |
| O8 | P2 | Types 47/48 (12 character-story tasks) | Technical — not implemented | 1 clip: Character Story 11233701 |
| O9 | P2 | Types 23 (2 actions), 33 (1), 37 (1), 43 (1) | Technical — not implemented | 1 clip set: 21120 + 41006/41008 |
| B1 | P1 | Battle rows 102, 1106, 34001–34003; 3 encounters | Technical data blocker — **not obtainable from video** | Authorized plaintext export; video optional for encounter entry only |

## 2. Observation cards

Each card gives starting condition, location, action, visible transition to capture,
affected system, and optional corresponding application fields (only if the running
build already displays or records them — add no instrumentation). "Settles" lists the
exact question the card answers.

### O1 — P0 — Case Back and the alternate ending

Case Back `10710`/`10711`; quests 80509 *Between Meals* (case 2006), 80824 *Miracle of
the Waterways* (case 2010), 81502 *The Gutter Wraith* (case 2012). At this tip
`systems_world::case_back` returns an honest failure and no capture has `10710`/`10711`.
**Blocker: technical** — checkpoint semantics are unknown.

| Field | Detail |
|---|---|
| Starting condition | Multi-ending side case with **one ending already completed through normal play**, back at the case/ending menu. Preferred: *Between Meals* (case 2006) before starting the alternate branch. |
| Location | Case 2006 ending/case menu — the screen that offers the "case back"/checkpoint option. |
| Action | Open the case/ending menu → choose the authored case-back/checkpoint option (record its on-screen label) → confirm → play the saved branch to the alternate ending. |
| Visible transition | ① return result: where the game lands (saved branch stage, not a fresh start, not the finished ending) and what the UI says; ② case/board state after return: current stage, finished-stage/phase marks, clue state, whether the first ending is still marked finished; ③ reward/unlock notices on return and on the second ending; ④ case summary and quest 80509 finishing with both endings shown. |
| Affected system | `systems_world::case_back` (CS 10710 / SC 10711), case stage/checkpoint handling (`cases.rs`), clue state, ending retention, reward/unlock delivery. |
| Optional app fields | Case id 2006, quest 80509 objective text, stage/clue list on the board before/after, ending/branch labels shown; private-build state files if already readable by the operator. |

- **Settles:** `back_type` option chosen, target stage/checkpoint returned to, whether
  `save_stages` is consumed, whether clues/stages reset, whether the first ending is
  retained, rewards/unlocks on return.
- **Plaintext alternative:** authored case-stage rows for 2006/2010/2012 showing
  `save_stages`/branch publish stages plus client Lua handling the case-back menu.
- **Do not substitute:** per-ending fixture seeding both endings or stage state; it
  does not show how a player reaches the alternate ending.
- If 80824/81502 use the same flow, one clip each with the same fields.

### O2 — P0/P1 — Linked-task waits: type 54 `p3=0` and type 49

- **Type 54 `p3=0`:** 54 actions, 17 direct quests + 30 indirect quests (47-quest union),
  all `necessary=true`. Named targets: `8060800801` (task 80608, step 80608008,
  `p1=80602`, `p2=1`, `p3=0`) in a mixed step that also carries `80601 p3=1`, and
  `8070200101` (`p1=80713`). `p3=1` (`7010700200`) is already captured and implemented —
  not a target.
- **Type 49:** 10 actions / 10 quests, all `p2=1`: `41007` (waits `p1=1030401`),
  `80101–80105` (wait `80107`, *Extraterrestrial Tales*, case 4002),
  `80201`/`80202`/`80204`/`80205` (wait `80210`, *Legend of the Werehound*, case 4001).

**Blocker: technical** — `p3=0` returns the 1202 pending barrier; type 49 has no arm.

| Field | Detail |
|---|---|
| Starting condition | (A) *The Scarlet Poison* (case 2007) progressed normally until task 80608 sits at step 80608008 waiting on 80602 — or *The Macabre Soirée* (case 2008) with 80702/80703 waiting on 80713. Witness objective visible; referenced task not yet finished. (B) *Extraterrestrial Tales* at the final objective of 80101–80105, or *Legend of the Werehound* at 80201/80202/80204/80205, with referenced task 80107/80210 not yet accepted/finished; or 41007 waiting on 1030401. |
| Location | The cases' own maps and the case/quest tracker; the linked case/task list. |
| Action | Perform the referenced task's lifecycle in normal order (accept → start/advance → finish; for 80608008 also 80601), watching the witness objective. For type 49, reach the final objective and accept/start/finish the referenced linked task as the case publishes. |
| Visible transition | Witness objective ticks at the exact referenced-task state (record which: accepted, in progress, finished, failed, skipped). Mixed step: note whether 80601 and 80602 are both needed and in what order. Type 49: what state 80107/80210/1030401 is in when the final objective ticks; whether case accept/publish coincides. |
| Affected system | Gateway wait engine — type 54 (`p2`, `p3`) and type 49 (`p2=1`); step 80608008 mixed conjunction; task/case publish linkage. |
| Optional app fields | Witness task id/step/objective text; referenced task's tracker state before/after; case publish/accept banner; private-build state if already visible. |

- **Recording tip:** open the referenced task in the tracker before the trigger so its
  state is on screen; keep the witness objective visible through the trigger. If the UI
  cannot distinguish accepted vs started, or does not show the referenced task state,
  record "not visible" and leave that split to plaintext.
- **Settles:** which referenced task state `p3=0` checks; whether `p2=1` is a state or
  count; whether `p3=1` and `p3=0` on a mixed step are conjunctive; the type 49 event.
- **Plaintext alternative:** recovered wait/predicate definition mapping type 54
  `p2`/`p3` and type 49 `p2` to task states.
- **Do not substitute:** the `p3=1` capture; framework `completed_tasks` seeding for
  `p3=0`; assuming `p3=0` means "task finished".

### O3 — P1 — Evidence Board: type 17 mode 2 and Case 1006 `advance_type=4`

- **Type 17 mode 2:** 8 actions — necessary `8043100800`, `8043100801` (task 80431,
  step 80431008) and `8160700200` (task 81607, step 81607002); optional `8070101805`,
  `8081401908`, `8120100906`, `8140100603`, `8150100709`; 7 direct + 8 indirect
  (15-quest union). In 81607 both listed clues (2018205, 2018206) are already owned
  before the wait, so ownership (mode 0) is true and cannot distinguish mode 2.
- **Case 1006 `advance_type=4`:** stages 1006104–1006108, all clues Auto-put; task
  11028 step 11028013 action `1102801300` waits on stage 1006108. The framework
  currently passes 11028 by seeding finished 1006108 — fixture assistance, not evidence.

**Blocker: technical** — mode 2 stays a 1202 pending barrier; enum value 4 has no local
definition.

| Field | Detail |
|---|---|
| Starting condition | (A) *The Vanishing Silhouette* (case 2018), task 81607 at step 81607002 with clues 2018205 and 2018206 already in hand; or *The Perfect Blend* (case 2013), task 80431 at step 80431008 with groups `2013201#2013202` and `2013204#2013205#2013206` available to place. (B) *Cinderellas Case* (case 1006) with task 11028 at step 11028013 and stages 1006104 onward unfinished. |
| Location | Evidence Board / ClueBoard for the case. |
| Action | Place the listed clues on the board (slots) and deduce/combine them as the board UI allows. For 1006, place and deduce clues 1006204–1006212 stage by stage through 1006104 → 1006108. |
| Visible transition | (A) Board state at the instant the objective ticks: merely owned, placed on slot, deduced, or grouped? Capture before/after: slot occupancy and deduced marks. For step 80431008, do the two groups tick separately, and does a group clear when all its clues are placed+deduced or any one? (B) each stage's visible advance (finished/next stage) as evidence appears; `1102801300` completes only once 1006108 is finished — note whether the stage advances on all clues placed, all deduced, or one specific board action. |
| Affected system | `cases.rs clues_owned_for_wait` mode 2; clue status (owned / on-slot / deduced); case stage advance (`advance_type=4`); task 11028. |
| Optional app fields | Clue names/icons on the board, slot-placement markers, deduced badge; case stage label/progress; task objective text. |

- **Settles:** mode 2 = deduced only vs on-slot+deduced vs group/conclusion; `#` group =
  all clues vs any; stage-advance event for 1006104→1006108.
- **Plaintext alternative:** client Lua implementing mode 2/`#` grouping, or a
  client/server definition naming `StageAdvanceType` 4.
- **Do not substitute:** the client fake-data `StageAdvanceType == Auto` helper; seeded
  stage 1006108; equating value 4 with Auto because clues are Auto-put.

### O4 — P1 — Wanted-poster collection (type 51)

3 actions in 3 direct quests: `8030500200` (task 80305 *Death of a Writer*, step
80305002, `p1=20002`), `8070103100` (80701 *The Macabre Soirée*, step 80701031,
`p1=20003`), `8070700500` (80707, step 80707005, `p1=20003`). The 8-quest figure is only
the union with 5 indirect quests. No capture exists for any type 51 action.
**Blocker: technical** — predicate unknown, not implemented.

| Field | Detail |
|---|---|
| Starting condition | One of those tasks at the step that waits on the wanted poster; wanted-poster collection mode available in the UI; poster placements not yet collected (natural state from play). |
| Location | Wanted-poster world placements — template 20002 has 2 authored placements, 20003 has 38, all in block 206001001001, `unlock_type 0`; reached through the UI's Wanted Poster collection mode (the mode that filters the list to `WantedPosterUsed` templates). |
| Action | Enter Wanted Poster collection mode, collect one wanted-poster object (`20002` for 80305; `20003` for 80701/80707). If the first pickup does not clear, continue collecting the remaining placements one at a time and note how many it takes. |
| Visible transition | Poster disappears / collection result shows; wanted-poster list count changes; objective ticks. Record whether it clears on first pickup, on a specific placement, or only after all (2 or 38); whether being in Wanted Poster mode (or opening the list first) was required. |
| Affected system | Type 51 wait, collection ledger/UI wanted-poster mode and list refresh, poster reward (drop 311001 → 770013 x15). |
| Optional app fields | Quest tracker count (if shown), wanted-poster/collection UI count, list refresh before pickup, bag count of 770013. |

- **Settles:** one-pickup vs per-placement uniq vs all-placements; whether
  `WantedPosterUsed` is the predicate or only list-visibility metadata; whether list
  mode matters. A second row with the other cfg (20002 vs 20003) settles it.
- **Plaintext alternative:** authored rule naming the type 51 predicate/count. Ignore
  the stale `quest_support_matrix.json` type 51 text (task 61004 is wrong).
- **Do not substitute:** assuming one pickup equals completion, or that
  `WantedPosterUsed=true` proves the predicate.

### O5 — P1 — Task-source collection wait (type 27)

13 actions / 7 quests in three classes:

- **`p1`+`p2` fixed-drop (3):** `3112201600` (task 31122, step 31122016,
  `p1=21700063`, `p2=40057`); `4100400700` (task 41004, step 41004007, `p1=21800001`,
  `p2=3002`) — **already captured, reuse it, do not re-record**; `8020500100` (task
  80205, step 80205001, `p1=21700083`, `p2=40076`).
- **`p2`-empty (4):** `90360200`, `90360201` (task 9036, step 903602, `p1=21700014/15`),
  `90370100` (task 9037, step 903701, `p1=21700016`), `90390200` (task 9039, step
  903902, `p1=21700017`); templates 40007–40010 have 0 static placements.
- **`p1=0` world placements (6):** `610399000100`–`610399000105` (task 61039900, step
  6103990001); placements 111661–111666, template 202, `collect_type 1`, drops [9002],
  block 100001002006, `unlock_type=1` with battle params 61260502 (111661–111663) and
  61260501 (111664–111666).

**Blocker: technical** for the task-source spawn producer (`from_type=4`, `from_id`
4100401 for 41004, not derivable from local tables; no type 27 wait arm).
**Verification gap** for the discriminator: only the task-source event at 41004007 is
captured; whether a static same-cfg placement or prior `p1` ownership clears is unknown.

| Field | Detail |
|---|---|
| Starting condition | Natural progress to the step: 31122 step 31122016; 80205 step 80205001; 9036 step 903602; 9037 step 903701; 9039 step 903902; 61039900 step 6103990001. Optional discriminator: an in-scope type 27 step active while the player already owns `p1` before step entry, or with a pre-existing static template 3002 placement (148 exist) available to collect. |
| Location | Where the quest marker leads once the step activates. 41004's captured task object was in block 100 at (152626, 44604, 32497) — the only sample, not a rule. 61039900's six placements are in block 100001002006 behind the authored patrol/battle unlocks. |
| Action | Enter the step and see whether a pickup object appears (when, where relative to step activation), then collect it. For 61039900, clear the linked battles normally to unlock placements, then collect placements one at a time. Discriminator: collect a pre-existing static 3002 placement while an in-scope step is active. No GM/console/save edits. |
| Visible transition | ① spawn: object visible/collectable at step start (not before, not on relog), its look/position; ② pickup: object disappears, bag stack +1 of `p1`, objective ticks in the same moment — note order of bag notice vs objective tick; ③ discriminator: whether static-placement pickup or pre-owned `p1` clears the step; ④ variants: for 9036/9037/9039 whether obtaining the item/template clears; for 61039900 whether one, any, or all six placements are needed and whether unlock is per-pair or all. |
| Affected system | Task-source spawn producer (`from_type=4`, `CollectItem` lacks the field, 20104 builders hardcode 2), type 27 wait matcher, template 202 `unlock_type=1` battle unlock. |
| Optional app fields | Pickup name/icon, bag stack of `p1` before/after, tracker step; whether the object appears without the quest marker; private-build `collect_<account>.json` if already readable by the operator. |

- **Settles:** spawn trigger/timing/location/`from_id`; the match discriminator
  (task-provenance vs static cfg vs ownership); p2-empty and p1=0 variants.
- **Plaintext alternative (strongest for the producer):** authorized export of the
  authored task-source/spawn rule mapping task/step → cfg, `from_id`, location, block,
  timing; `4100401` appears in no local tasks/gameplay row.
- **Do not substitute:** bag ownership of `p1`; cfg-only static-template match;
  spawn-only clear; sibling cloning.

### O6 — P1 — Vitality and Free Time

Residual after the captured/implemented Vitality core (capacity 240, max 9999, 360 s
regen, fulltime attr 4, base/Multi costs 30/60, 10016 live values, map-entry reconcile):
(a) official use response / above-240 replenishment for `770003` and the `MaxStamina`
ceiling; (b) insufficient-Vitality rejection code/display (server code 5 is
provisional); (c) Free Time numeric identity, balance, cost, regeneration, debit order —
no verified attribute id, balance or debit schema; `coffee_claim` currently grants
replay rewards without a validated Free Time debit and withholds daily subtype 114;
(d) daily subtypes 167/28/10 unrecorded.

**Blocker: mixed** — technical for Free Time (definition absent); verification for the
already-implemented Vitality paths (loopback-verified, official behavior unconfirmed).

| Field | Detail |
|---|---|
| Starting condition | A natural account with Vitality at/above 240, below 240, and insufficient (record the actual shown value); a Vitality restoration item in the bag from normal play (`770003` is the authored `use_type=3` example — do not obtain by edits); Café/coffee flow where a replay reward can be claimed and Free Time is shown or spent. |
| Location | Simulation / Combat Training reward claim screens (base and Multi), bag/item use, Café/coffee UI, any character panel showing Vitality or Free Time. |
| Action | ① Claim a Vitality-costing reward with the base option, then with Multi (if balance allows), showing balance and cost labels before/after. ② Attempt a claim with insufficient Vitality. ③ Use the restoration item while above 240 (and again near a high balance). ④ In the Café, note the Free Time label/balance, spend it, claim the coffee/replay reward, and check the balance again after waiting. |
| Visible transition | Balances before/after; cost labels; item count −1 and stamina jump; insufficient attempt: exact dialog/message text and whether anything changed; above-240 use: does balance exceed 240 and stop where; Café: Free Time decrease by the displayed cost, coffee reward granted, claim blocked or not when low. |
| Affected system | Vitality transaction path, AddStamina item handler, business reward costs, 10016/10205 display, `coffee_claim` and daily subtypes 167/28/10/114. |
| Optional app fields | Character-panel Vitality/Free Time numbers, displayed cost, item tooltip, error dialog text, coffee counters. |

- **Settles:** official item-use result and overflow/cap behavior; exact shortage
  display; Free Time identity/cost/regen and whether the coffee reward needs a debit.
- **Plaintext alternative:** authorized authored constants/records for Free Time
  (attribute id, cost, regen) and for official item-use/shortage responses.
- **Do not substitute:** server code 5 as the official error code; a coffee reward
  granted without a debit as Free Time evidence.

### O7 — P1 — Ordinary recruitment and tutorial edges

Ordinary randomized pools: probabilities, pity, featured guarantee, duplicate
conversion, rebate/self-select are absent from client tables; `data/gacha_rules.json`
is `local-default-not-official`. Tutorial edges uncaptured: first ten-pull, prior/other
banner first action, duplicate/already-owned tutorial item, `action_id` semantics,
exact `23916` payload, strict burst ordering. Natural tutorial entry: the official
capture has Lorin arriving in the gacha result, while the private build grants Lorin at
step entry (provisional; `11002`).

**Blocker: mixed** — technical for ordinary pool rules; verification for tutorial edge
cases and natural tutorial entry of the implemented deterministic path.

| Field | Detail |
|---|---|
| Starting condition | Tutorial-complete account with free currency on an ordinary recruitment banner; plus, if reachable, a fresh account at the tutorial recruitment point before the first pull. |
| Location | Recruitment/Revelation banner screen; banner detail/rates if the client offers it. |
| Action | Ordinary banner: one single pull, one ten-pull on the same banner, then a pull on a different banner. Note duplicates and any conversion. Fresh tutorial: open tutorial gacha (pool 1001), do the first single, then the first ten-pull if offered. |
| Visible transition | Currency before/after; result list (items/characters, new vs duplicate, conversion/rebate); any rates/pity/guarantee display; for tutorial, whether Lorin/newcomer arrives in the result screen vs was granted earlier at step entry; inventory diff; quest 11002 objective tick after the result. |
| Affected system | `systems_gacha.rs tutorial_recruitment` branch; ordinary pool rules; `11002` scripted Lorin grant; `23916` newcomer/head-icon unlock. |
| Optional app fields | Banner rate display, cost, pity counter, result rarity, bag/roster changes, tracker step for 11002. |

- **Settles:** official ordinary-pool rule set; per-banner/account first-action
  behavior; tutorial ten-pull and duplicate handling; whether Lorin is result-driven.
- **Plaintext alternative:** authorized banner rule data (weights, pity, guarantee,
  duplicate conversion, rebate/self-select) — the primary need for ordinary pools;
  video cannot reveal unshown probabilities.
- **Do not substitute:** local-default `gacha_rules.json` as official; the tutorial
  single for ordinary pools.

### O8 — P2 — Character-story vehicle buffs (types 47/48)

12 tasks, each carrying both waits with identical params `p1=160001#160002` (type 47 in
step 2, type 48 in step 4): 11113701, 11123701, 11133701, 11143701, 11213701, 11223702,
11233701, 11243701, 11253701, 11263701, 11413701, 11423701. `P_OutsideBuffTable`:
160001 vehicle stamina recovery speed +1,000,000 (`DurationTime 1`, `RefreshOnReuse`),
160002 stamina cost modifier 2000 (`DurationTime 9999`), TargetType 8 Vehicle. No
capture has a 47 or 48 action. **Blocker: technical** — apply/check/remove predicate
and trigger action unobserved.

| Field | Detail |
|---|---|
| Starting condition | Any of the 12 character stories from natural progress — e.g. 11233701 — with a vehicle equipped; at the step 112337010102 (client target 55, server wait `112337010201` type 47) and later step 112337010104 (client target 33, server wait `112337010400` type 48). |
| Location | Companion Character Story 11233701 (or another of the 12); the vehicle/stamina segment. |
| Action | Perform the vehicle/stamina action the story prompts at the target-55 step (step 112337010102); later perform the target-33 step (step 112337010104; ride/exit as prompted). |
| Visible transition | Buff icon/effect appears after the action and the 47 objective ticks; whether both 160001 and 160002 are applied; whether the buff persists/refreshes or expires by the 48 step; whether 48 ticks on removal, on reaching the step, or on expiry. Note stamina bar behavior (recovery speed / cost) if visible. |
| Affected system | Outside buff system (160001/160002), types 47/48 waits, character-story step sequence. |
| Optional app fields | Buff icon/name/timer, stamina bar behavior, vehicle state UI, tracker step. |

- **Settles:** does 47 apply both buffs / check both / enter vehicle state; does 48
  remove, require removal, or observe expiry; server-side duration/`RefreshOnReuse`/
  battle-expiry behavior.
- **Plaintext alternative:** recovered client Lua/definition of the 47/48 wait plus
  buff apply/remove rules.
- Both types are required for any of the 12 tasks; one story clip can cover both steps.

### O9 — P2 — Map/scene waits (types 23, 33, 37, 43)

- **Type 23:** 2 normal actions — `2112001800` (task 21120, step 21120018, `p1=234`,
  map 234) and `7010006200` (task 70100, step 70100062, `p1=100`, map 100). Dormant
  `fail_action` rows are not targets; do not size work from row counts.
- **Type 37:** `2112003000` (task 21120, step 21120030, `p1=2`, map 262; same step also
  has a type 44 exit to 262001001001).
- **Type 33:** `4100600100` (task 41006, step 41006001, `p1=0`).
- **Type 43:** `4100800200` (task 41008, step 41008002, `p1=0`, adjacent type 4 map
  action).

**Blocker: technical** — none implemented; the wait event is unestablished.

| Field | Detail |
|---|---|
| Starting condition | Task 21120 at step 21120018 (map 234), later 21120030 (map 262); task 70100 at step 70100062 (map 100); companion-story tasks 41006 at 41006001 and 41008 at 41008002. |
| Location | Maps 234, 262, 100; the scene areas for 41006/41008. |
| Action | Travel to and arrive in the target map; for 21120030 use the type 44 exit. Play 41006/41008 through their scene interactions. |
| Visible transition | Map load/arrival and objective tick — on entry, at loading-screen end, or on exit? For 21120030, whether using the type 44 exit clears it. For 41006/41008, which scene event ticks it (dialogue end, interaction, cutscene skip, map change). |
| Affected system | Types 23/33/37/43 in the gateway wait engine; map-entry handling. |
| Optional app fields | Map name/number shown, objective text, loading screen, tracker step. |

- **Settles:** the exact scene/map event satisfying each wait; 37's interaction with
  the type 44 exit.
- **Plaintext alternative:** recovered map/scene event table or client Lua defining
  the wait event.
- 21136 depends on 21120; one session can cover adjacent steps if reachable.

### B1 — P1 — Missing battle attribute rows — plaintext only, not video

Missing rows: `102`, `1106`, `34001`, `34002`, `34003`; 41 rows installed (12 promoted
in `46da4ca`; AttributeID 6 was already installed; no unpromoted candidates remain).
Three named encounters currently refuse partial row sets:

- **Experimentum Albi I** — repeatable dungeon `206061` (DungeonTypeID 14, group 20606,
  BattleID 91213902, MapID 100001004001, MonsterLevel 10); wave 1 device 204006001
  requests `34003, 34002, 34001`.
- **Encounter `11410901`** — scripted/custom-world battle (`c_customworldbattle[11410901]`,
  field 108114101, device 31006011 → `102`); task 11410901, step 1141090100, action
  114109010000 (target_type 49, client_param1 11410901).
- **Encounter `320000`** — repeatable dungeon `320000` (DungeonTypeID 18, group 30002,
  BattleID 25001013/25001014, MapID 203001001001, MonsterLevel 35); monster instance
  4200109 overrides FightAttribute to `1106`, level 80.

**Blocker: technical data blocker.** The encounter tool already verifies the refusal
offline; this is not a verification gap and no sweep is needed to re-prove it.

| Field | Detail |
|---|---|
| Starting condition | n/a — no gameplay state is collected for the rows themselves. |
| Location | n/a (see optional video use below). |
| Action | n/a. |
| Visible transition | n/a — the rows are exact numeric attribute tables; nothing in normal-play UI displays them. Video of the encounter shows only its name/entry and, on the private build, the safe refusal. |
| Affected system | `data/battle_attributes.json` rows and the battle-data builder; three encounters refuse partial `20909` sets. |
| Optional app fields | none recoverable from play. |

- **Why video cannot recover it:** row values include AttributeID, explicit row ID,
  growth ID and the full official shape/scaling sent in the battle-data response.
  Recording the encounter cannot yield them, and cloning/fabricating from sibling rows
  is invalid.
- **Authorized plaintext ask (only path):** an already-authorized plaintext gameplay
  export / authored row set matching the named encounters, one per encounter, meeting
  the match criteria (AttributeID, explicit row ID, growth ID, official row shape and
  scaling). No packet capture, crypto defeat or protected-row extraction.
- **Optional video use (not evidence for the rows):** one normal-play entry per
  encounter to confirm the stated path/wave is reachable and to record the visible
  refusal/error on the private build, anchoring the request. Do not capture packets.
- **Do not substitute:** sibling cloning, guessed stats, or a capture-based row
  reconstruction.

## 3. Minimum session map

Seven gameplay sessions (A–G) plus one non-gameplay plaintext track (H) cover every card.
One clip/screenshot pair per gate is enough; stop once the deciding transition is
captured. Bundle only when a case is already in hand — do not add playthroughs.

| Session | Play | Cards | Clip budget |
|---|---|---|---|
| A | *Between Meals* (case 2006) multi-ending case | O1 | 1 (plus 1 per extra case if same flow) |
| B | *The Scarlet Poison* (2007) → *The Macabre Soirée* (2008) for `p3=0`; *Extraterrestrial Tales* (4002) / *Legend of the Werehound* (4001) or 41007 for type 49 | O2 | 1–2 per gate; no second case needed once one clears |
| C | *The Vanishing Silhouette* (2018) + *The Perfect Blend* (2013) boards; *Cinderellas Case* (1006) stages | O3 | 2 (best board case + Cinderellas) |
| D | World pickups: 31122 and 80205 steps, optional 41004 discriminator, 9036/9037/9039, 61039900; wanted poster 80305 or 80701/80707 | O5, O4 | 2–4 (one per row class) |
| E | Simulation/Combat Training claims, item `770003`, Café Free Time | O6 | 3–4 short clips |
| F | Ordinary recruitment single + ten-pull; fresh tutorial ten-pull if reachable | O7 | 1–2 |
| G | Character Story 11233701; maps 234/262/100 + 41006/41008 | O8, O9 | 2–3 |
| H (no gameplay) | Authorized plaintext requests for B1 and the plaintext alternatives of O2–O5, O7, O9 | B1 + rows above | — |

Bundle hints: *The Macabre Soirée* can serve session B (`p3=0`) and session D (wanted
poster 80701/80707) in one playthrough; *Legend of the Werehound* covers type 49 (80205
waiting on 80210) and type 27 (80205 pickup) near each other. Never replace a missing
transition with a fixture; if a gate is not reachable in the authorized environment,
mark it blocked.

## 4. Evidence record (fill per clip/screenshot pair)

```
Card/session:        O_ / A–G      Date:
Environment/build:   (as shown on screen)   Private build? Y/N
Starting condition:  (how reached — natural play only; note anything unlocked earlier)
Location:            Action:
Transition time:     (mm:ss in clip)   Outcome: cleared / did-not-clear / not-reachable
Visible transition:  before -> after
Affected system:     App fields observed (values):
Not visible (needs plaintext):
Artifact:            <local path, one folder per session>
Plaintext export ref: (if any)   Evidence class: normal-play observation / authorized plaintext export
```

Hygiene: record ~10 s before the starting state and through ~10 s after the tick (or
30 s after the action if no tick); keep the objective and relevant panel in frame; trim
for review only and keep the raw file; no credentials or account identifiers on screen
or in metadata; keep raw captures local (they are gitignored by policy —
`docs/OFFICIAL-RECORDINGS.md`) and commit only the sanitized record if asked. Do not
label a clip as conformance for behavior the private build only reproduces via derived
rules; mark it verification.

## 5. Not observation targets — verification or implementation only

- **Fixture retirement / natural-driver work** (type 54 `p3=1`, type 17 mode 0, type 52
  shop purchase, type 26 world time, type 17/8 clue grants, type 18/34/36 stages, type
  53 41012 chain): verification. Do not record these to bless a fixture; replace the
  fixture with the authored driver as separate work.
- **Pinned sweep, audit and report regeneration**, matrix type 51 text correction,
  re-audit with exact staged input: verification.
- **Online `10205` regeneration push timer**: implementation; schedule and values are
  already captured (360000 ms, attr 3 +1 ticks, attr 4 fixed while regenerating). No new
  observation.
- **Manual AddStamina / `770003`, `10016 global_conf#3`, map-entry reconcile**: landed
  in `9cfc012` and included in the verified checkpoint `d38a436` (loopback-verified).
  Only the official use response, above-240 outcome and shortage display remain (O6).
- **`21001` activation fixture, `11012` affinity chain, `41012` chain**: verification
  classification (fixture-assisted), not evidence recording.
- **Cross-file crash safety, overlapping sessions, journaling**
  (`docs/ALPHA-PERSISTENCE-BOUNDARY.md`): engineering boundary, not gameplay observation.
- **Already captured — reuse, do not re-record:** `4100400700` (type 27 completion),
  `7010700200` `p3=1`, tutorial pool-1001 fresh single pull, type 41 exact-option reply,
  Vitality 240/9999/360000 ms/fulltime attr 4/30-60 costs, 41 installed battle rows,
  Mind Palace collection lifecycle (20102→20104→20103). Type 50 read waits are
  derived-local and implemented, not captured — also not evidence targets.
- **Local-default gacha weights** are not evidence; do not "verify" them as official.

## 6. Non-claims

- This is a planning document only: no capture, no screenshots, no service contact, no
  extraction, no code or data change, no commit/push. Only this file is added.
- No evidence state is upgraded by being listed here. Conformance, implementation and
  verification remain separate axes; derived-local rules stay derived-local until an
  authorized observation or plaintext export says otherwise.
- Fixture-assisted or seeded results are not natural progression; automated tests are
  not real-client verification; private-build reproduction of a derived rule is
  verification, not official conformance.
- No sweep or coverage totals are asserted as current; the only count check run for
  this plan is the read-only `check_encounter_coverage.py` PASS reported above.

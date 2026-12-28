# G4 Gameplay Remediation 003 - City Property System

Status: implemented in `crates/tinsley-server/src/systems_world.rs`; verified
376 server tests pass after City and GAME-006 changes. Evidence baseline:
manual session 01 (`g4-fresh-play-01`), official capture
`captures/mitm-1797997335-1.timeline.txt`, authored `data/gameplay.json`,
`data/unlock.json`, client Lua sources.

## Root causes corrected

1. **House upgrades were ungated.** `house_upgrade_sys` (20523) accepted any
   number of upgrades based on an invented claimed-target condition and row
   count. Official/client behavior gates on
   `p_housegradetable[currentGrade].HouseExp` (client
   `s_BW_H_HouseGrade.lua:68-77`): thresholds 100,150,200,...,600,0; max grade
   from `p_housecommtable` Key 2 = 11. Upgrade now requires `house_exp >=
   threshold`, subtracts the threshold on success, rejects below-threshold
   (`code 5`) and terminal/max grade (`code 4`), and never allows negative exp.
   This reproduces the official capture: L1->2 exp 100->0, L2->3 exp 200->50
   (timeline lines 10558/10511, 10766/10745).
2. **Target/region milestone semantics were incomplete.** Implementation now
   handles CompareType 1/2/3/4/5 and TargetTypes 14 owned, 15 house level
   (unowned defaults 0), 8 purchase percentage per MapID excluding interior
   (`HouseType == 5`, floor(owned/total*100), client
   `SM_BW_House.lua:1166-1273`), 13/10 dispatch house, 6/12 dispatched
   character, 5 total dispatched, 11 central dispatch, 4 HouseCoins wallet,
   9 task (0 per client), and honest 0 for state not persisted (1/2/3
   property attrs, 7 acc_income). This enables groups beyond the first owned
   house and region/map milestones without fabricated values.
3. **Purchase validation was missing or used wrong money semantics.**
   `house_buy` now validates authored `UnlockCondition` through `unlock.json`
   (house-aware sub9 specific house, sub29 owned count, sub110 completed target
   groups), `UnlockByRange`, `UnlockTaskId`, and `AttrRequired`.
   `PriceMoneyType` is treated as MoneyType (6 HouseCoins, 17 IntelCoin,
   default 6) instead of being passed to `money_type_for_item`; spend/check use
   the same wallet. Duplicate ownership and duplicate claims remain guarded.
4. **Economy/exp evidence alignment.** Purchases and house upgrades no longer
   grant invented manor exp; target-group claims grant `50 * current manor
   grade`, matching captured +50 at grade 1 (groups 1/2) and +100 at grade 2
   (groups 3/4). `house_upgrade` (20506) charges the current level row's
   `UpgradeCost` (capture L1->2 5000), spends type 6, and does not change
   manor exp; it emits `event_add` counters for subtypes 9/29/110/113
   (specific/any house, target group completion, income).
5. **Initial resources not fabricated.** Fresh init continues to expose only
   authored `DefaultUnlock` houses in state 1 with zero wallets/exp. Session
   01's type6 funding came from the administrator "stocks" mail, not from
   natural initialization; no arbitrary starter resources were added.

## Verification

New tests in `systems_world.rs` (9 new house tests; full crate 376 passed at
the time of City verification, 0 failed):

- fresh init has no fake resources and 57 default houses state 1;
- exact official capture sequence groups 1-4: purchases, 20506 cost 5000,
  20523 exp 100->0 and 200->50, wallet/bag/event counters;
- upgrade threshold/max-grade/no-negative-exp;
- CompareType Equal/Greater/GreaterEqual/Less/LessEqual and unknown false;
- TargetType 8 region percent excludes interior per MapID;
- dispatch/owned/level/character/money target types;
- target claim rejects incomplete and duplicate claims;
- purchase eligibility/unlock/range/task/attr and money types 6/17, real
  AttrRequired row `100100105`;
- income/unlock counters (20509, event 113, counters 9/29/110/113/137,
  unlock conditions 501601/30312201).

## Evidence-blocked / remaining

- Income claim 20509 payout formula/currency is inferred (`rate * elapsed
  minutes`, capped 1,000,000, paid in PriceMoneyType, event 113); no official
  20509 capture exists. Do not claim official verification yet.
- Property attributes (Famous/Positive/Passenger) and TargetType 7 acc_income
  are not persisted in `HouseState`; values are honest 0, so AttrRequired row
  `100100105` fails closed with code 8.
- `p_houseleveltable.RequiredLevel` is not enforced; no safe error sample.
- Gateway unlock notifications: `build_unlock_facts`/`unlock_diff_frames` do
  not include house-derived event counts, so official post-upgrade `10912`
  unlock notifications (e.g. house 100100216 condition 30312201 after house
  201 reaches Lv2) and `20536` unlock notice are not emitted by gateway yet.
  Newbie subtype 29 already works through gateway `house_count`; subtype 9/29
  daily progress is recorded locally. This needs a gateway integration pass.

## Deliberate conflict resolution

Earlier task wording suggested exp unchanged and +100 claim exp. Stronger
evidence (official live capture plus client threshold/grade code) shows
threshold consumption on 20523, no purchase exp, and grade-scaled claim exp.
Implementation follows the evidence and documents the discrepancy.

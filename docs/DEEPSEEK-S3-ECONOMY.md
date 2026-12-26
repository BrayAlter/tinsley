# DeepSeek Session 3 economy investigation (Reactor Crystal / Vitality / Free Time)

## Reactor Crystal exchange
- Commands: 10400/10401 Shop_Goods, 10402/10403 Shop_Buy, 10404 Money_Update, 10405/10406 Multi_Shop_Goods.
- Server `gateway.rs:6421-6440` returned hard-coded goods only for shop 199 (`19901001..004`, money 770002 Reactor Crystal ×360) and returned an empty 10401 for every other shop id.
- Session 3 logs show client requested 10400 shop 199 and received four goods every time (`mitm-1798262129` t=12038, 574555, 1665205; `mitm-1798264133` t=8930; `mitm-1798267495` t=10027; `mitm-1798267956` t=8878, 152046, 294546). The empty tab was not caused by missing goods in the body for shop 199.
- Official control (`recordings/recovery/official/20261225-203913-official/decoded/mitm-1798202407-1.timeline.json`) shows 10401 has `shop_id#2: 199` echoed before `goods#3` (4 goods, 770002 ×360). Our 10401 omitted the `shop_id` field; this is the strongest evidence-backed cause for the client failing to bind the catalog to the tab.
- Authored data: shop 199 (`p_shoptable` type 2 group 19901), goods 19901001–004 cost item 770002 (Reactor Crystal) ×360 → 21100001 Simulation Shot, 21100004, 21100002 Judgment Shot, 21100005 Deduction Shot. Shop 197 is the Mind Shard shop (groups 19701/19702, currency 21100003 Mind Shard ×12 etc.). `p_substoretable` row 3 StoreType 3 RelatedTableID 199.
- Implemented fix: `10401` now echoes `shop_id` in field 2; regression `test_s3_regressions.py` checks shop id 199 + 4 goods.
- Remaining: 10405/10406 multi-shop payload schema and official shop ids beyond 199 are not fully mapped; do not fabricate goods for unrequested shops.

## Vitality
- Verified identity: item 770003 "Vitality", `PlayerDataType.Stamina = 770003` (`DataEnumTypeConfig.lua:3180`), ShowType 15 player attribute; related `StaminaRestore=8`, `AddStamina=3`, `StaminaType {Common=1, IntelCenter=2}`, `StaminaExchange=1`, overflow-window fields.
- Localization confirms Vitality is spent to claim dungeon/Gauntlet rewards, recovers over time, and can be replenished with Reactor Crystals ("Spend {0} Reactor Crystals for {1} Vitality?").
- Exact capacity, initial balance, regen rate/interval, overflow, replenish ratio and per-dungeon claim costs are NOT yet verified from local tables.
- Session 3 logs contain zero `10205 SC_PlayerAttr_Update_Ntf`; official recording has 18, and login/map-enter packets carry player_attr. Decoding official 10205 and `p_repeatabledungeonstable` is the next evidence step. No invented values implemented.

## Free Time (café)
- Localization identifies "Free Time" as the café reward-claim resource (`1890000114/133`, insufficient/max strings, "Spend Free Time to claim revenue rewards?"). The numeric resource id/enum is not yet found in extracted scripts/tables.
- Existing server implementation: commands 23500–23509 in `systems_world.rs:1630-1792`; `coffee_claim` checks best score + `p_coffeestage` ReplayReward and increments claims, with no Free Time resource check/consumption currently present.
- Authored café tables exist (`p_coffeestage` 8, `p_coffeeconfig` 10, `p_coffeeingre` 3, `p_coffeeaddins` 7 rows) and are validated at startup; they were not decoded for Free Time fields in this pass.
- Official reconstruction records a café run with stage 33671001 and reward claim 21100008×4000, with no Free Time item movement listed. Do not fabricate costs/reset rules; decode p_coffeestage/config and 23506/23507 official charges next.

## Shared architecture note
Vitality and Free Time are distinct authored resources (Vitality is an account attribute/stamina; Free Time is a café resource) and must not share guessed caps/regeneration. Existing wallet/reward transaction helpers can be reused once authored fields are verified. No speculative resource implementation was added.

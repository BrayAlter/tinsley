# Progression and Economy vertical slice

Branch: `feature/progression-economy-slice` (not merged to `main` until in-game acceptance).

This slice replaces packet-parity work with one complete playable loop: rewards route into real currency and storage, items can be used, characters level and break, motives and equipment can be equipped and upgraded, shops sell table-driven goods with persistent limits, and everything survives a relog.

## Data pipeline

The client tables are binary `.data` files extracted from the game paks. They are not committed. Generate the normalized slice tables with:

```bash
set TINSLEY_TABLES_DIR=C:/path/to/extracted/client/tables
python tools/capture/gen_progression_tables.py
```

The generator reads `TINSLEY_TABLES_DIR` (or `PS_TABLE_DIR`) and writes `data/progression.json`. Several tables only exist in the base pak while hotfix paks override others (for example `p_motiveconstconfig` in the newer `BaseSpecial` version changes duplicate motive exp to 30000 / 12000 / 1600, and `p_shopgoodstable` is newer in a different pak), so extract the merged client tables (newest version of each `.data` file wins) and point the generator at that directory. Required tables include `p_itemtable`, `p_moneytable`, character growth tables, motive tables, main/sub equipment tables, shop tables, buff and item effect tables. The generator lists any missing file and exits non-zero.

The server loads `data/progression.json` at startup. If the file is absent, the slice handlers return explicit errors rather than inventing data.

## Server structure

- `crates/tinsley-server/src/progression.rs`: tables, persistent state (`prog_<account>.json`), atomic save with `.bak`, legacy migration, UseType reward routing, attribute calculation (character level/break scale, motive and equipment contributions).
- `crates/tinsley-server/src/progression_net.rs`: command handlers and proto encoders for characters, items, buffs, shops, motives, equipment and the GM command. Mutating handlers clone the account state, validate the complete transaction, apply it, save both state and bag atomically, and only then emit notifications and the reply.
- `crates/tinsley-server/src/gateway.rs`: existing handlers intercept these commands before the legacy match. Task drops, newbie/activity claims and mail claims route rewards through the new reward service. Team attribute pushes use the dynamic attribute calculation.
- `crates/tinsley-tools/src/probe.rs` and `main.rs`: `tinsley-tools gm` sends a private-server GM command from the command line using the normal gate handshake and login.

### Persistence and migration

- New state file: `data/prog_<account>.json` (currency by money type, team/world level, character level/exp/break/claimed rewards, motive instances, equipment instances, buffs, shop limit counters).
- Legacy files are read once on first login: `wallet_<account>.json` becomes money type 1, `chars_<account>.json` becomes character levels, and old bag entries with non-bag UseTypes are routed to currency, motive, equipment, character or pending team exp and removed from the bag. The old files are left in place as a fallback; state is saved with a `.bak` of the previous version.
- `progress_<account>.json` keeps role identity, task state and normal bag items. Bag-only changes are saved atomically. A commit rolls the state file back if the bag save fails.

## Implemented systems

### Reward routing and currency

- `P_MoneyTable` drives item id to money type mapping. UseType 9 currency items become `10404` updates for the correct type, not bag items.
- UseType 10 (team exp items) are consumed and banked in `pending_team_exp`. Team level/exp from the recorded `10117` frames still does not reconcile with the large `770004` counts in task rewards, so team level remains the story-derived value and no gate is driven from pending exp. This is intentionally isolated instead of guessing a formula.
- UseType 6 grants a roster character (`10107`), UseType 7 creates a motive instance (`20166`), UseType 13 creates an equipment instance (`22008`), and normal items go to the bag (`10212`, `10217`).
- Task rewards (including drop-based rewards), mail attachments, newbie claims and activity claims use this service. Collection and level-reward money paths also update the new wallet.

### Characters (`10101` to `10106`, `10143`/`10144`, `20801`/`20802`)

- `10102` returns full `CharacterData` (inst, character id, level, exp, break level, motive id, claimed break levels, skin).
- `10103` validates the four exp book item ids from `P_CharacterConstConfig`, uses exp from `P_ItemParam`, levels against `P_LevelUpCostTable` for the character's rarity, charges gold per passed level, enforces the break-level max level from `P_LevelUpTemplateTable`, and recycles overflow exp into exp books at the cap. The recorded official case (one 11201003 book from level 1) produces level 6, exp 1000, gold cost 2160.
- `10105` breaks at the max level for the current break tier, checks world level from `P_BreakLimitTable`, deducts item and currency costs from `P_BreakTemplateTable`, and updates the break level. `10143` marks a reached break level as claimed and grants `AwardItemID/Count` rows when present.
- Attribute rows reproduce the recorded official level 6 values exactly: MAXHP 8,798,832, ATK 621,884, DEF 607,250, with MAXHP mirrored to HP and the same 12-row ordering. Motive and worn equipment contribute on top.
- The temporary story character profiles remain in `attributes::temp_attributes` and are returned unchanged for temporary instance ids.

### Items and buffs (`10210`, `10213`, `10600`)

- `10211` returns normal bag items only; currency, motives and equipment are not in the bag.
- `10213` validates bag count and UseType:
  - UseType 1 `AddBuffEffect`: looks up `P_ItemEffectTable` and `P_OutsideBuffTable`, consumes the item, adds/refreshes the buff with mutex handling, sends `10212` reason 3, `10602` per buff, and `10214` success.
  - UseType 28 `SelectAward`: validates selected ids against the allowed candidates in `Param` and grants them through the reward service. The exact `Param` layout should be confirmed against an official capture before relying on it for a selectable chest item.
- `10600` prunes expired timed buffs and returns `10601` with all active `PBBuffData` rows.
- Unsupported use types return a non-zero result instead of a fake success.

### Shops (`10400/10401`, `10405/10406`, `10402/10403`)

- Goods come from the latest `P_ShopTable` / `P_ShopGoodsTable`: cost item, cost number, limit type and number, priority, group membership. Shop 199, 198 and 102 work from real rows.
- Preconditions are evaluated from `P_ShopGoodsPreconditionTable`. Player level and finished task preconditions use real state; kinds that rely on unimplemented systems (intelligence center, gate tokens, house) report unmet with current 0.
- Buying validates shop, group membership, quantity, period limit, precondition, currency balance, deducts all currencies, grants items via the reward service, increments persisted limit counters and returns `10403`. Daily, weekly, monthly and forever period buckets are tracked in state, so limits survive relog.
- `10405` returns multiple `ShopInfo` blocks for the requested shop ids, including packed or unpacked repeated ids.
- Premium store/charge is out of scope (`p_storetable_item` is generated for a later slice).

### Motives (`20150` to `20167`)

- UseType 7 items or GM commands create persisted motive instances with durable 64-bit ids outside the captured official range, claim time in milliseconds, level, exp, refine, break level, lock and owner.
- `20162` pages through instances (20 per page). `20150` equips with ownership and identity checks, clears the old owner/motive, persists the character's motive id, pushes `20166`, `10114` and dynamic attributes. `20160` unequips with the same persistence.
- `20152` levels using the four configured motive exp items and duplicate motives (rarity exp from the latest const config: SSR 30000, SR 12000, R 1600), charges gold per level from `P_MotiveLevelCostTable`, respects the break-tier max level from `P_MotiveLevelTemplateTable`, and returns overflow items using `ExpRecycleRate`.
- `20164` breaks at max level, checks world level from `P_MotiveBreakLimitTable`, charges `P_MotiveBreakTemplateTable` items and currency, unlocks the configured skin at the skin break level, and updates attributes if worn.
- `20154` refines by consuming duplicate same-id unowned unlocked motives, up to the template max; `20156` decomposes unowned unlocked motives into exp books; `20158` locks/unlocks. `20166`/`20167` carry updates and removals.

### Equipment (`22000` to `22013`)

- UseType 13 items or GM commands create equipment instances (`CmdEquipmentData`) for main equipment (slot 5) and sub equipment (slots from `P_SubEquipmentTable`).
- `22000` pages all equipment. `22002` wears with slot conflict replacement (`other_uid`, `other_owner_uid`), `22004` unwears, `22006` locks/unlocks.
- `22012` refines using duplicate same-tid unowned unlocked equipment and/or the configured generic refine item (`13000001`), charges the configured money per operation, caps at `MainEquipmentRefineLevelMax` / `SubEquipmentRefineLevelMax`, removes consumed gear with `22009`, returns the refine level array in `22013`, and pushes dynamic attributes when worn.
- Attribute contribution evaluates main equipment main/sub attributes with `P_MainEquipmentRefineTable` scales, and sub equipment attribute groups with `P_SubEquipmentAttrScaleTable` plus refine levels.
- Enchant and decompose are not implemented in this slice and return the default fallback. `P_EquipmentTable` is a compose-result table and is not used for equipment ownership.

## Known limitations

- Team exp items (`770004`) bank into `pending_team_exp` until the recorded `10117` mismatch is resolved. No team-level gate uses them yet.
- World level stays at 1 in normal play. Character break tier 1 needs world level 2 and motive break tier 1 needs world level 2, so those actions are honestly blocked until world level progression exists or the GM `setworld` command is used for testing.
- Talents, constellations, enchant, decompose, compose, premium store/charge and gacha remain later slices.
- Equipment has no early natural acquisition source in the client tables. It is implemented and testable through the GM command; it is not claimed as naturally obtainable in chapter 1.
- Timed item batches (`expire_time` field in `CS_Item_Use_Count`) are not split into separate stack buckets; normal items and the slice consumables have no expiry.
- SelectAward `Param` interpretation and some wire response details for break, motive upgrades and equipment are derived from protos and Lua, not yet confirmed by an official capture.
- In-game UI verification and relog acceptance by the player are still pending. The flows below are verified with Rust tests and synthetic gate replays so far.

## Automated verification so far

- `cargo test --release`: 10 tests pass, including recorded character level 6 attributes, recorded level-up cost curve, and UseType reward routing.
- Synthetic replay `data/eco_flow_a.jsonl` on a fresh account: GM grant, `10101`, level up with 11201003 to level 6 / exp 1000 / gold -2160, shop 198 and 102 purchases, bag list, 21206001 buff use, motive creation/equip/level up to 20, equipment creation/wear/refine, and `20801` attribute query.
- Replay `data/eco_flow_b.jsonl` and `eco_flow_c.jsonl` on the same account: relog state persisted, character break and break reward claim, motive break, motive refine, equipment unwear and duplicate-based refine, weekly purchase limit enforcement across relog, invalid/over-limit requests rejected.
- Migration replay on a copied legacy save: wallet and non-bag items migrated once, bag cleaned, second login did not duplicate currency.
- Existing prologue capture replay (770 requests) completed without server errors; the recorded official character instance id is not remapped, so the recorded `10103` request itself answers an error in that harness while real clients use the instance ids sent by this server.

## GM commands for isolated testing

Send through the gate with the CLI:

```bash
target/release/tinsley-tools.exe gm --account <account> "grant 11201003 5"
target/release/tinsley-tools.exe gm --account <account> "addmoney 1 88000"
target/release/tinsley-tools.exe gm --account <account> "addequip 71201011 1"
target/release/tinsley-tools.exe gm --account <account> "addmotive 12031001 1"
target/release/tinsley-tools.exe gm --account <account> "setworld 2"
target/release/tinsley-tools.exe gm --account <account> "setlevel 1001 20"
target/release/tinsley-tools.exe gm --account <account> "setbreak 1001 1"
target/release/tinsley-tools.exe gm --account <account> "setteam 20"
```

The same command is accepted in protocol `CS_REQ_GM` (104) with the command text in field 1. Commands: `grant <item_id> <count>`, `addmoney <money_type> <count>`, `addequip <tid> <count>`, `addmotive <id> <count>`, `setlevel <cid> <level>`, `setbreak <cid> <break_level>`, `setworld <level>`, `setteam <level>`.

## Consolidated in-game test checklist

Use an account you can log in with and keep note of its existing saves; nothing in this branch resets account data. A fresh account or an existing chapter 1 account both work.

1. **Login and baseline persistence.**
   - Log in, open the character screen and bag.
   - Expected: character list loads without hanging, bag shows only ordinary items (no currency, motives or equipment as bag entries), and your old gold balance is intact.
   - Log out and back in. Expected: same character level, bag and gold.

2. **Rewards and currency split.**
   - Complete a task with a drop reward (for example a main task that awards free crystals 770002, gold item 1 and exp books), and check newbie or mail rewards.
   - Expected: gold and crystal counters update directly with no currency item in the bag; exp books and materials appear in the bag with an award popup; motive items from tasks (for example task 11002 grants 12031001) create a motive, not a bag item.
   - Relog. Expected: same balances and items. Team exp from 770004 is banked internally and is not expected to move the team level yet (known limitation).

3. **Shop goods and purchase.**
   - Open shop 198 (gold shop) and shop 102 (consumables). Expected: real goods from the tables with costs; no empty list.
   - Buy 11201001 for 850 gold and 21206001 for 1200 gold. Expected: gold decreases by the exact cost, item appears in the bag, goods list refreshes, no negative balance.
   - Buy a limited good (for example shop 198 goods `19999009` with limit 15 per week). Try to exceed its limit. Expected: within-limit purchase succeeds, over-limit request is rejected with no deduction.
   - Relog and repeat the limited purchase. Expected: the used count is retained.
   - Shop 199 should still show its four crystal-priced goods (360 each).

4. **Inventory item use.**
   - Use 21206001 from the bag. Expected: one item is consumed, bag count updates, a buff (140001) appears in buff sync, and a second use behaves according to the item's use limit/stack count.
   - Relog and request buff sync. Expected: the buff still appears while valid.
   - Optionally test a SelectAward item if you have one; note the exact item id and result, since its Param layout still needs official confirmation.

5. **Character level up, break and attributes.**
   - With 11201003 exp books and at least 2160 gold, level character 1001 (or 1002) once from level 1. Expected: 1 book consumed, gold minus 2160, character becomes level 6 with exp 1000, attribute panel updates and matches the known level 6 values (MAXHP 8,798,832, ATK 621,884, DEF 607,250 before motive/equipment bonuses).
   - Spend books to reach level 20. Expected: further books stop at level 20 (break tier 0 cap) and overflow is recycled into books when applicable.
   - Character break (`10105`) at level 20 needs world level 2 and the break materials plus 6000 gold. At normal world level 1 the request must fail with no deduction. After GM `setworld 2` and granting the break materials (11740004 x1, 41030001 x3, 14020001 x3), breaking should set break level 1 and raise the level cap to 30.
   - Claim the break reward for the reached break level. Expected: claim succeeds once, is marked claimed, and a second claim is rejected. Relog and verify break level and claimed state persist.

6. **Motive equip, level up, break and refine.**
   - Obtain motive 12031001 (task 11002 or shop 198 for 50000 gold). Open the motive screen. Expected: the motive appears once, not in the bag.
   - Equip it on a matching character. Expected: motive equips, character motive id is set, attribute values change, persists after relog.
   - Use motive exp items (12220001 to 12250001; 12240001 gives 8000 exp each) to level it. Expected: level increases, exp bar updates, gold is deducted per level, items are consumed, no negative balance. At level 20 the break tier 0 cap applies.
   - At world level 2 with 11401001 x4 and 2000 gold, break it. Expected: break level becomes 1 and costs are deducted. (Without the materials or world level it must fail cleanly.)
   - With a second copy of 12031001, refine the first. Expected: second copy is consumed, refine increases, attribute bonus grows. Attempting to refine with a locked or equipped copy is rejected.

7. **Equipment (GM-assisted testing).**
   - Run `tinsley-tools gm --account <account> "addequip 71201011 1"` (or another sub equipment id). Open equipment data (`22000`). Expected: the item appears with a durable uid.
   - Wear it on the character. Expected: slot ownership set, attribute values change, relog retains wear state.
   - Grant a duplicate and refine the worn item with either the duplicate or `13000001`. Expected: configured money is deducted, refine levels increase, consumed duplicate disappears, and attributes update. Unwear and relog to verify state.
   - This is GM-assisted testing; no early natural equipment source exists yet, so equipment is not claimed as naturally obtainable in chapter 1.

8. **Final integrity check.**
   - After all steps, log out, restart or keep the server running, and log back in.
   - Expected: wallet balances, bag items, character levels/exp/break/claimed rewards, equipped motive, motive levels/refine/break, equipment ownership/refine, active buffs and shop limit counters all match the pre-logout state.
   - Check `data/prog_<account>.json` only for debugging; no account data should be deleted or reset during testing.

## Recordings still needed

These flows are implemented from protos and Lua and pass local replay tests, but one short official session per area would confirm the exact wire shapes and notification ordering:

1. Shop purchase: open shop 198 or 102, buy one item with gold (captures `10402/10403` and notifications).
2. Item use: use one consumable from the bag (captures `10213/10214` and buff frames).
3. Character break and break reward claim at level 20 (captures `10105/10106/10143/10144`).
4. Motive level up, break and refine once with a duplicate (captures `20152-20165`, `20166`, `20802`).
5. Equipment screen, wear one item, refine once, unwear (captures `22000`, `22002`, `22012`, `22004`, `22008`, `20802`).

Recordings of talents, constellations and store/charge belong to the next slices rather than this one.

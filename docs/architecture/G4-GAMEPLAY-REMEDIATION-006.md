# G4-GAMEPLAY-REMEDIATION-006 — Free-roam EXPOSE battle reward lifecycle

Status: **integrated and verified**. Gateway handlers in
`crates/tinsley-server/src/gateway.rs` now drive the GAME-006 Free Roam
encounter reward lifecycle (`20902` spawn, `20102` claim, `20100`/`20101`
list, `23400` risk, `23407` intel info). The confirmed battle->cfg mapping is
tracked in `crates/tinsley-server/assets/encounter_rewards.json` and embedded
as a compile-time fallback, so it is available even though `data/` is
gitignored. No commit, no push, no owner DB access. Disposable test dirs only.

## 1. Confirmed official lifecycle (evidence)

Evidence root: `captures/mitm-1797929621-1.timeline.json` /
`captures/mitm-1797929621-1.timeline.txt`, one complete disguised-enemy fight
and claim. All indices below are from that capture.

### 1.1 Victory spawn (t=1425217 -> t=1425352)

- `t=1425217 c2s 20902 CS_LEAVE_BATTLE`:
  - `battle_uid#1 = 73624064726286809`
  - `battle_type#2 = 1` (EXPOSE)
  - `battle_field_id#3 = 100100102`
  - `battle_result#4 = 1` (victory)
  - `battle_end_info#7`: `block_id#2 = 100001001001`,
    `vector3#1 = {x:138126, y:26263, z:32317}`,
    `monsters#3 = ["91c80291c80291c802"]`, `play_time#4 = 34`
  - `battle_play_id#15 = 100100102`, `battle_key#16 = 18`
- `t=1425352 s2c 20025 SC_EXPOSE_REGION_COUNT_CHANGE`:
  `regions:[{region_id:100001001001, expose_count:1}]`.
- `t=1425352 s2c 20802 SC_OUTSIDE_ATTRIB_NTF` x2, then `10115
  SC_TEMPORARY_LIQUID_POOL_NTF`.
- `t=1425352 s2c 20903 SC_LEAVE_BATTLE`:
  `{battle_uid:73624064726286809, battle_type:1,
  battle_field_id:100100102, battle_result:1}`.
- `t=1425352 s2c 20104 SC_COLLECTION_DATA_NTF`:
  `ntf_list:[{uniq_id:1000000005, cfg_id:20688, status:1,
  status_time:1797931046, block_id:100001001001,
  location:{138126,26263,32317}, rotation:{}, from_type:3,
  from_id:100100102, from_location:{138126,26263,32317}}]`.
- `t=1425352 s2c 21402 SC_LIMIT_GROUP_NTF` follows the 20104.

Key ordering: **20903 reply comes before 20104**. The reward object is a
dynamic battle collection (`from_type=3` = `ECOLLECT_FROM_BATTLE`,
`from_id=battle_field_id`) spawned at the battle end position, status `1`
(`ECS_CAN_COLLECT`). `rotation` field 7 is present as an empty message.

### 1.2 Claim (t=1433007 -> t=1433153)

- `t=1433007 c2s 20102 CS_COLLECTION_OPERATE`:
  `{uniq_id:1000000005, op#3:1}` plus `f5` bytes
  `18fefb0108eeb50810a1cc01` (client position hint; `op#2` is not in the
  extracted proto, field 3 is the op).
- `t=1433153` s2c frames, in this exact order:
  1. `23402 SC_INTEL_RISK_VALUE_NTF`
     `{risk_value#1:290, full_recover_time#2:1797945454, risk_capacity#3:300}`
  2. `10404 SC_MONEY_UPDATE` `{type#2:17 (IntelCoin), amount#3:10000}`
  3. `10217 SC_AWARD_SHOW_NTF`
     `{items:[{item_id:21100008, item_count:10000, is_new:true}], type#2:1,
     source#3:109 (ENM_ITEM_CHANGE_COLLECT_STAMINA)}`
  4. `20802 SC_OUTSIDE_ATTRIB_NTF` (main character refresh)
  5. `20103 SC_COLLECTION_OPERATE`
     `{collection_item:{uniq_id:1000000005, cfg_id:20688, status:3,
     status_time:1797931054, block_id:100001001001,
     location:{138126,26263,32317}, rotation:{}, from_type:3,
     from_id:100100102, from_location:{138126,26263,32317}}}`
  6. `23409 SC_INTEL_UPGRADE_NTF` `{total_intel_coin_earned#1:10000}`

Cost is intel risk ("stamina type 2"): 300 -> 290 (cost 10). Recovery time
matches exactly: `1797931054 + (300 - 290) * 1440 = 1797945454` (1440 s per
point from `p_intelcenterconfig`). Completed status is `3`
(`ECS_DESTROYED`) because collection template 20688 has `AutoDestroy=true`.

### 1.3 Config rows

- `data/gameplay.json` `p_collectiontable.rows["20688"]`:
  `CollectionType=1`, `UUID=110102`, `DropID=[6000001]`,
  `AutoDestroy=true`, `AutoCollectTime=120`, `StaminaType=2`
  (IntelCenter), `StaminaCost=10`.
- `data/drops.json["6000001"]`: fixed `[[21100008, 10000]]`.
- `p_intelcenterconfig`: `RiskRocoverTime=1440` (key 1),
  `RiskCapacity=300` (key 2), `InitialValue=300` (key 3), `RiskLimit=1000`
  (key 4), `AddRiskItemID=21100009` (key 6).
- `21100008` = item for `MoneyType 17` (IntelCoin); `10404 type 17` and
  `10217 item 21100008` are the same currency grant.
- Only confirmed `battle_field_id -> cfg` mapping: `100100102 -> 20688`.
  Authored in `data/encounter_rewards.json`; no other battle rows are guessed.

## 2. Root cause in gateway before this remediation

- `20902` handler (`gateway.rs` ~7668, 20104 currently absent): after a
  winning battle it records `20025` expose count, patrol kills, and
  `P_WorldCollectObjTable` unlock pushes. It never spawns a battle reward
  collection object, so no `20104` (`from_type=3`) is sent.
- `20102` handler (~7917) delegates to `collection_operate` (~3773). That
  function only knows static `COLLECT_RUNTIME` world objects, container child
  objects, and `CollectState`; an unknown battle reward uniq falls into the
  generic fallback (~4060) and returns status 2 with no cost and no reward.
  There is no intel-risk charge, no `from_type=3` read path, no `23402` /
  `10404` / `10217` / `23409` claim sequence.
- `proto::collection_item_msg` / `proto::sc_collection_data_ntf` hardcode
  `from_type=2` (`ECOLLECT_FROM_COLLECTION`), so using them for a battle
  reward would mislabel the object; 20101 list in ~8405 only returns
  `CollectState` rows and would drop spawned battle rewards after relog.
- `23400` (~8088) returns a hardcoded `sc_intel_risk(300,300)` (no
  `full_recover_time`, no persisted depletion); `23407` (~9313) returns a
  hardcoded `{intel_level:1}` response (`23408`) with no `total_coin_earned`.
  Intel risk state is not persisted anywhere and is disconnected from 20102.
- There is no `battle_field_id -> collection cfg` mapping, so any future spawn
  must be driven by an explicit authored map rather than a hardcoded monster
  or cfg id.

## 3. Implemented module status

File: `crates/tinsley-server/src/encounter_rewards.rs` (self-contained; no
edits to gateway/systems/progression).

- Config loaders:
  - `RewardTable::from_json/load`: parses `p_collectiontable` rows and
    `drops.json` fixed items; `reward_items(cfg_id)` merges DropIDs in order.
  - `CollectionCfg::cost()` / `completed_status()`: config-driven stamina
    cost and completion status (`AutoDestroy` -> 3 else 2).
  - `IntelRiskConfig::from_json/load`: parses `p_intelcenterconfig` keys
    1/2/3/4/6 with observed defaults.
  - `BattleRewardMap::from_json/load`: reads `data/encounter_rewards.json`
    (`{"battle_to_cfg":{"100100102":20688}}`); missing/unknown ids return
    `None` so callers never invent a spawn. `BattleRewardMap::load` starts
    from the **tracked** compile-time baseline
    `crates/tinsley-server/assets/encounter_rewards.json`
    (`EMBEDDED_BATTLE_REWARD_MAP_JSON` via `include_str!`) and overlays the
    optional runtime `data/encounter_rewards.json`. The runtime `data/` tree
    is gitignored, so this guarantees the confirmed mapping ship; malformed
    or absent runtime data never removes it.
- Intel-risk model:
  - `RiskState` (`value`, `updated_at`, `capacity`, `initialized`) with
    regeneration `+1 / recover_seconds`, capped at capacity.
  - `snapshot`, `can_afford`, `spend`; `full_recover_time` = 0 at cap, else
    `now + (capacity - current) * recover_seconds`.
  - Wire builders: `intel_risk_rsp_bytes` (23401: fields 2/3/4, field 3
    omitted when full), `intel_risk_ntf_bytes` (23402: fields 1/2/3),
    `intel_coin_earned_bytes` (23409: field 1), `intel_center_info_bytes`
    (23408: field 2 level, field 4 total only when non-zero).
- Spawn / claim:
  - `battle_spawns_reward(battle_type, result)`: only `EXPOSE=1` and
    `SUCCESS=1`.
  - `spawn_battle_reward`: requires known cfg, nonzero uniq/battle id,
    refuses a duplicate active object for the same `battle_field_id`; emits
    status 1, `from_type=3`, `from_id=battle_field_id`, `block`, `loc`,
    `from_loc=Some(loc)`, `status_time=now`.
  - `claim_reward`: validates object exists, rejects completed objects
    (`AlreadyCompleted`, no double pay), op 2 destroys with no cost/reward,
    op 1 charges cfg cost (`StaminaType 2` intel risk or `StaminaType 1`
    vitality), rejects insufficient/unavailable resource untouched, sets
    completed status/time and `rewarded=true`, grants fixed drops (merged),
    and builds effect lists in official order:
    `pre_reply=[RiskValue(23402), MoneyUpdate(10404), AwardShow(10217)]`,
    `post_reply=[IntelCoinEarned(23409)]`. IntelCoin increases wallet type
    17 and cumulative intel coin total.
  - `encode_effect` maps effects to `(cmd, body)` using official field
    layouts; `collection_item_bytes` / `collection_operate_reply_bytes` /
    `collection_data_ntf_bytes` explicitly encode `from_type=3`, rotation
    field 7, and `from_id`.
  - `active_list_item_bytes(store, block_filter, skip_dynamic)`: full
    `from_type=3` entries for unclaimed objects for 20101 merging; omitted
    when `skip_dynamic` or block filter excludes them.
- Persistence / allocation:
  - `EncounterStore { risk, objects, next_uniq }`, `load_store`/`save_store`
    use `encounter_<account>.json` in file mode and G3 documents
    (`encounter_rewards:<account>`) in DB mode; missing risk state is
    initialized from `p_intelcenterconfig`.
  - `EncounterStore::allocate_uniq()` starts at `ENCOUNTER_UNIQ_BASE =
    3_000_000_000` (disjoint from gateway `CollectState` dynamic ids at
    1_000_000_000+) and persists `next_uniq`; first observed official uniq
    `1_000_000_005` remains covered explicitly in tests.
- New tracked config:
  `crates/tinsley-server/assets/encounter_rewards.json` contains only
  `{"battle_to_cfg":{"100100102":20688}}` and is embedded into the binary.
  Runtime `data/encounter_rewards.json` (gitignored) may overlay additional
  confirmed entries but is not required.

## 4. Gateway integration points (applied)

Line numbers in the table are from before final insertion; the integration is
context-based. Current anchors: `expose_encounter_spawn` and
`encounter_reward_operate` sit just before `load_pak_keys` (~4160),
`CMD_CS_LEAVE_BATTLE` ~7937, `CMD_CS_COLLECTION_OPERATE` ~8118,
`CMD_CS_INTEL_RISK` ~8298, `CMD_CS_20100` ~8706, `CMD_CS_23407` ~9544.

| Flow | Gateway location | Before | Applied change |
| --- | --- | --- | --- |
| `20902` victory spawn | `CMD_CS_LEAVE_BATTLE` | only 20025 / patrol / world unlock | New `expose_encounter_spawn` helper: if `battle_spawns_reward(battle_type,result)` and mapped cfg exists, parse `battle_end_info.block_id`/`vector3`, allocate uniq, spawn, save store, push 20104 in `post_reply` (after 20903 reply). |
| `20102` claim | `CMD_CS_COLLECTION_OPERATE` -> `encounter_reward_operate` helper | generic fallback pays nothing / no from_type=3 / no risk | Dispatch tries `encounter_reward_operate` first via `.or_else(collection_operate)`. It applies items to wallet/bag, updates `pstate.intel.total_coin_earned`, saves progression/bag/store, emits 23402/10404/10217 + 20802 in `extra` (before 20103 reply), 20103 reply with full `from_type=3` item, 23409 in `post_reply`. |
| `20100`/`20101` list | `CMD_CS_20100` | only `CollectState` rows, `from_type=2` | Builds `sc_collection_get_list` body, then appends `active_list_item_bytes` rows with `put_bytes_field_always(..., 2, ...)`; respects `requested_blocks`, `skip_dynamic`. |
| `23400`/`23401` risk query | `CMD_CS_INTEL_RISK` | hardcoded 300/300, no recover time | Loads encounter store + risk cfg; returns `intel_risk_rsp_bytes(snapshot)` (23401). |
| `23402` risk push | claim helper | never emitted | Emitted as first pre-reply effect on Applied claim. |
| `23407`/`23408` intel info | `CMD_CS_23407` | hardcoded `{field2:1}` | Uses `intel_center_info_bytes(pstate.intel.level.max(1), pstate.intel.total_coin_earned)`; field 4 appears once cumulative total is non-zero. |
| Persistence | `CollectState` | no risk/battle object persistence | Module owns `encounter_rewards` store (file + G3 document); gateway calls `load_store`/`save_store`. |

Rejection semantics in the integration helper:
- `AlreadyCompleted`: replies 20103 with the completed object, no cost/reward.
- `InsufficientRisk`/`InsufficientVitality`/other rejections: logs warning,
  leaves store/state untouched, replies `20103` with current status.
- Object not in encounter store: helper returns `None`, so the original
  `collection_operate` path is unchanged.

## 5. Gateway integration patch (applied)

Applied to `crates/tinsley-server/src/gateway.rs` against the current working
tree. The prepared hunks below were followed except for these adaptations,
which are the final applied form:

1. **Spawn hook extracted to a testable helper** (`expose_encounter_spawn`).
   The 20902 handler now calls it and pushes the returned 20104 frame into
   `post_reply` (so 20903 reply is sent first). Fails closed (`None`) when the
   battle is not a won EXPOSE battle, `battle_field_id` is unmapped, or
   `battle_end_info`/`block_id` is missing.

```diff
+fn expose_encounter_spawn(
+    data_dir: &std::path::Path,
+    account: &str,
+    f: &[proto::Field<'_>],
+    battle_type: u64,
+    result: u64,
+    battle_field_id: u64,
+    n: u64,
+) -> Option<(u32, Vec<u8>)> {
+    use crate::encounter_rewards as er;
+    if !er::battle_spawns_reward(battle_type as u32, result as u32) || battle_field_id == 0 {
+        return None;
+    }
+    let be = proto::field_bytes(f, 7)?;
+    let bf = proto::parse_fields(be);
+    let block_id = proto::field_varint(&bf, 2).unwrap_or(0);
+    if block_id == 0 {
+        return None;
+    }
+    let loc = proto::field_bytes(&bf, 1).map(|v| { ... }).unwrap_or([0, 0, 0]);
+    let map = er::BattleRewardMap::load(data_dir);
+    let er_cfg = map.reward_cfg(battle_field_id)?;
+    let table = er::RewardTable::load(data_dir);
+    let mut store = er::load_store(data_dir, account);
+    let uniq = store.allocate_uniq();
+    let obj = er::spawn_battle_reward(&mut store, &table, uniq, er_cfg,
+        battle_field_id, block_id, loc, now)?;
+    er::save_store(data_dir, account, &store);
+    Some((proto::CMD_SC_COLLECTION_DATA_NTF, er::collection_data_ntf_bytes(&obj)))
+}
```

   Handler site:

```diff
+if let Some(frame) = expose_encounter_spawn(
+    &cfg.data_dir, &account, &f, battle_type, result, battle_field_id, n,
+) {
+    // Official order: 20903 reply then 20104.
+    post_reply.push(frame);
+}
 Some((proto::CMD_SC_LEAVE_BATTLE, proto::sc_leave_battle(uid, battle_type, battle_field_id, result)))
```

2. **20802 gating + macro spelling in `encounter_reward_operate`.** Uses the
   gateway's imported `info!`/`warn!` instead of `tracing::*`, and emits the
   main-character 20802 refresh only when the claim actually charged/granted
   (`fx.cost.is_some() || !fx.items.is_empty()`), so op=2 destroy does not
   produce an attribute refresh:

```diff
+            // 20802 attribute refresh between 10217 and the 20103 reply; only
+            // when the operation actually charged or granted something.
+            if fx.cost.is_some() || !fx.items.is_empty() {
+                let inst = proto::owned_inst_id(proto::main_character_id(role_gender));
+                extra.extend(crate::progression_net::attrib_ntf_for_state(pstate, &[inst]));
+            }
```

3. **23400 / 23407 / 20101 / 20102 handler hunks applied as written** (with
   `CMD_CS_COLLECTION_OPERATE` trying `encounter_reward_operate` first and
   `.or_else(collection_operate)`; `CMD_CS_20100` merges
   `active_list_item_bytes` into the 20101 list body; `CMD_CS_INTEL_RISK`
   returns the persisted snapshot; `CMD_CS_23407` returns persisted level and
   cumulative intel coin total).

4. **Mapping fallback in `encounter_rewards.rs`** (tracked asset embedded):

```diff
+pub const EMBEDDED_BATTLE_REWARD_MAP_JSON: &str =
+    include_str!("../assets/encounter_rewards.json");
+    pub fn embedded() -> Self { ... }
+    pub fn load(data_dir: &Path) -> Self {
+        let mut out = Self::embedded();
+        if let Ok(b) = std::fs::read(data_dir.join("encounter_rewards.json")) {
+            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) {
+                for (bid, cfg) in Self::from_json(&v).battle_to_cfg {
+                    out.battle_to_cfg.insert(bid, cfg);
+                }
+            }
+        }
+        out
+    }
```

No owner data/DB touched; no auto-grant path added; `data/encounter_rewards.json`
remains a gitignored runtime overlay only.

### Prepared patch reference (applied with adaptations above)


```diff
--- a/crates/tinsley-server/src/gateway.rs
+++ b/crates/tinsley-server/src/gateway.rs
@@ -4159,6 +4159,120 @@
     ))
 }
 
+/// G4-GAME-006: 20102 operation on a battle reward object owned by
+/// `encounter_rewards` (dynamic from_type=3 object, not in CollectState).
+/// Returns None when `uniq` is not an encounter reward object so the caller
+/// falls back to the existing world-collection handler.
+#[allow(clippy::too_many_arguments)]
+fn encounter_reward_operate(
+    data_dir: &std::path::Path,
+    account: &str,
+    uniq: u64,
+    op: u32,
+    now: u64,
+    items: &mut Vec<(u32, u32)>,
+    pstate: &mut crate::progression::State,
+    roster: &mut Vec<u32>,
+    extra: &mut Vec<(u32, Vec<u8>)>,
+    post_reply: &mut Vec<(u32, Vec<u8>)>,
+    role_gender: u64,
+    n: u64,
+) -> Option<(u32, Vec<u8>)> {
+    use crate::encounter_rewards as er;
+    let mut store = er::load_store(data_dir, account);
+    if !store.objects.iter().any(|o| o.uniq == uniq) {
+        return None;
+    }
+    let table = er::RewardTable::load(data_dir);
+    let risk_cfg = er::IntelRiskConfig::load(data_dir);
+    let wallet_before = pstate.wallet(er::MONEY_TYPE_INTEL_COIN);
+    let total_before = pstate.intel.total_coin_earned;
+    let mut vitality = pstate.stamina_persisted_or_default();
+    let out = er::claim_reward(
+        &table,
+        &risk_cfg,
+        Some(&mut vitality),
+        wallet_before,
+        total_before,
+        &mut store,
+        uniq,
+        op,
+        now,
+    );
+    match out {
+        er::ClaimOutcome::Applied(fx) => {
+            if matches!(fx.cost, Some(c) if c.stamina_type == er::STAMINA_COMMON) {
+                pstate.stamina = Some(vitality);
+            }
+            for &(iid, cnt) in &fx.items {
+                if iid == er::ITEM_INTEL_COIN {
+                    pstate.add_money(er::MONEY_TYPE_INTEL_COIN, u64::from(cnt));
+                } else if let Some(mt) = crate::progression::tables()
+                    .and_then(|tb| tb.money_type_for_item(iid))
+                {
+                    pstate.add_money(mt, u64::from(cnt));
+                } else if let Some(slot) = items.iter_mut().find(|(i, _)| *i == iid) {
+                    slot.1 = slot.1.saturating_add(cnt);
+                } else {
+                    items.push((iid, cnt));
+                }
+            }
+            if let Some(total) = fx.intel_coin_total {
+                pstate.intel.total_coin_earned = total;
+            }
+            if let Err(e) = pstate.save(data_dir, account) {
+                tracing::warn!("collection reward: progression save failed: {e}");
+            }
+            let _ = crate::progression::save_bag(data_dir, account, items);
+            let _ = crate::progression::save_roster_file(data_dir, account, roster);
+            er::save_store(data_dir, account, &store);
+            // Official t=1433153 order: 23402, 10404(type 17), 10217,
+            // 20802, 20103 reply, 23409. Pre-reply frames ride `extra`.
+            for e in &fx.pre_reply {
+                let (cmd, body) = er::encode_effect(e);
+                extra.push((cmd, body));
+            }
+            // 20802 attribute refresh between 10217 and the 20103 reply.
+            let inst = proto::owned_inst_id(proto::main_character_id(role_gender));
+            extra.extend(crate::progression_net::attrib_ntf_for_state(pstate, &[inst]));
+            for e in &fx.post_reply {
+                let (cmd, body) = er::encode_effect(e);
+                post_reply.push((cmd, body));
+            }
+            tracing::info!(
+                "#{n} encounter reward collected uniq={uniq} cfg={} cost={:?} items={:?}",
+                fx.object.cfg,
+                fx.cost,
+                fx.items
+            );
+            Some((
+                proto::CMD_SC_COLLECTION_OPERATE,
+                er::collection_operate_reply_bytes(&fx.object),
+            ))
+        }
+        er::ClaimOutcome::Rejected(er::ClaimRejection::AlreadyCompleted(obj)) => {
+            // Idempotent repeat: echo the completed object, no cost/reward.
+            Some((
+                proto::CMD_SC_COLLECTION_OPERATE,
+                er::collection_operate_reply_bytes(&obj),
+            ))
+        }
+        er::ClaimOutcome::Rejected(rej) => {
+            tracing::warn!("#{n} encounter reward rejected uniq={uniq} op={op}: {rej:?}");
+            let status = store
+                .objects
+                .iter()
+                .find(|o| o.uniq == uniq)
+                .map(|o| o.status)
+                .unwrap_or(er::STATUS_LOCK);
+            Some((
+                proto::CMD_SC_COLLECTION_OPERATE,
+                proto::sc_collection_operate(uniq, status),
+            ))
+        }
+    }
+}
+
 fn load_pak_keys(data_dir: &std::path::Path) -> Vec<(i64, Vec<u8>)> {
     use std::collections::HashMap;
     let mut out = Vec::new();
@@ -7813,6 +7927,63 @@
                                                             }
                                                         }
                                                     }
+                                                    // G4-GAME-006: won EXPOSE battles spawn the
+                                                    // disguised-enemy battle reward collection object
+                                                    // (official 20903 reply then 20104 from_type=3).
+                                                    if crate::encounter_rewards::battle_spawns_reward(
+                                                        battle_type as u32,
+                                                        result as u32,
+                                                    ) && battle_field_id != 0
+                                                    {
+                                                        if let Some(be) = proto::field_bytes(&f, 7) {
+                                                            let bf = proto::parse_fields(be);
+                                                            let block_id =
+                                                                proto::field_varint(&bf, 2).unwrap_or(0);
+                                                            if block_id != 0 {
+                                                                let loc = proto::field_bytes(&bf, 1)
+                                                                    .map(|v| {
+                                                                        let vf = proto::parse_fields(v);
+                                                                        [
+                                                                            proto::field_varint(&vf, 1).unwrap_or(0) as i64,
+                                                                            proto::field_varint(&vf, 2).unwrap_or(0) as i64,
+                                                                            proto::field_varint(&vf, 3).unwrap_or(0) as i64,
+                                                                        ]
+                                                                    })
+                                                                    .unwrap_or([0, 0, 0]);
+                                                                let map = crate::encounter_rewards::BattleRewardMap::load(&cfg.data_dir);
+                                                                if let Some(er_cfg) = map.reward_cfg(battle_field_id) {
+                                                                    let table = crate::encounter_rewards::RewardTable::load(&cfg.data_dir);
+                                                                    let mut store = crate::encounter_rewards::load_store(&cfg.data_dir, &account);
+                                                                    let uniq = store.allocate_uniq();
+                                                                    let now = std::time::SystemTime::now()
+                                                                        .duration_since(std::time::UNIX_EPOCH)
+                                                                        .map(|d| d.as_secs())
+                                                                        .unwrap_or(0);
+                                                                    if let Some(obj) = crate::encounter_rewards::spawn_battle_reward(
+                                                                        &mut store,
+                                                                        &table,
+                                                                        uniq,
+                                                                        er_cfg,
+                                                                        battle_field_id,
+                                                                        block_id,
+                                                                        loc,
+                                                                        now,
+                                                                    ) {
+                                                                        crate::encounter_rewards::save_store(&cfg.data_dir, &account, &store);
+                                                                        info!(
+                                                                            "#{n} expose reward spawned uniq={} cfg={er_cfg} field={battle_field_id} block={block_id}",
+                                                                            obj.uniq
+                                                                        );
+                                                                        // Official order: 20903 reply then 20104.
+                                                                        post_reply.push((
+                                                                            proto::CMD_SC_COLLECTION_DATA_NTF,
+                                                                            crate::encounter_rewards::collection_data_ntf_bytes(&obj),
+                                                                        ));
+                                                                    }
+                                                                }
+                                                            }
+                                                        }
+                                                    }
                                                     Some((proto::CMD_SC_LEAVE_BATTLE, proto::sc_leave_battle(uid, battle_type, battle_field_id, result)))
                                                 }
                                                 proto::CMD_CS_GET_BATTLE_DATA_REQ => {
@@ -7979,7 +8150,9 @@
         .map(|d| d.as_secs())
         .unwrap_or(0);
     let mut cextra: Vec<(u32, Vec<u8>)> = Vec::new();
-    let r = collection_operate(
+    // G4-GAME-006: battle reward objects live in encounter_rewards state and
+    // must be handled before the generic world-collection paths.
+    let r = encounter_reward_operate(
         &cfg.data_dir,
         &account,
         uniq,
@@ -7988,11 +8161,27 @@
         &mut items,
         &mut pstate,
         &mut roster,
-        &mut wallet,
-        &mut ach,
-        &mut cextra,
+        &mut extra,
+        &mut post_reply,
+        role_gender,
         n,
-    );
+    )
+    .or_else(|| {
+        collection_operate(
+            &cfg.data_dir,
+            &account,
+            uniq,
+            op,
+            now,
+            &mut items,
+            &mut pstate,
+            &mut roster,
+            &mut wallet,
+            &mut ach,
+            &mut cextra,
+            n,
+        )
+    });
     // Official container spawn order: 20104 child placements arrive before
     // the 20103 parent answer. Official child/direct claim order: the 20103
     // full item arrives first, then the reward frames (10212 bag change,
@@ -8141,10 +8330,19 @@
                                                     }
                                                     Some((proto::CMD_SC_READ_GUIDE, proto::sc_read_guide(&ids)))
                                                 }
-                                                proto::CMD_CS_INTEL_RISK => Some((
-                                                    proto::CMD_SC_INTEL_RISK,
-                                                    proto::sc_intel_risk(300, 300),
-                                                )),
+                                                proto::CMD_CS_INTEL_RISK => {
+                                                    let now = std::time::SystemTime::now()
+                                                        .duration_since(std::time::UNIX_EPOCH)
+                                                        .map(|d| d.as_secs())
+                                                        .unwrap_or(0);
+                                                    let store = crate::encounter_rewards::load_store(&cfg.data_dir, &account);
+                                                    let risk_cfg = crate::encounter_rewards::IntelRiskConfig::load(&cfg.data_dir);
+                                                    let snap = store.risk.snapshot(&risk_cfg, now);
+                                                    Some((
+                                                        proto::CMD_SC_INTEL_RISK,
+                                                        crate::encounter_rewards::intel_risk_rsp_bytes(&snap),
+                                                    ))
+                                                }
                                                 proto::CMD_CS_LOCK_PICKING_DATA => Some((
                                                     proto::CMD_SC_LOCK_PICKING_DATA,
                                                     proto::sc_lock_picking_data(1),
@@ -8540,7 +8738,18 @@
                                                         rows.len(),
                                                         requested_blocks
                                                     );
-                                                    Some((proto::CMD_SC_20101, proto::sc_collection_get_list(&rows)))
+                                                    let mut list_body = proto::sc_collection_get_list(&rows);
+                                                    // G4-GAME-006: merge unclaimed battle reward objects
+                                                    // (from_type=3 full items) into the same 20101 list.
+                                                    let er_store = crate::encounter_rewards::load_store(&cfg.data_dir, &account);
+                                                    for it in crate::encounter_rewards::active_list_item_bytes(
+                                                        &er_store,
+                                                        &requested_blocks,
+                                                        skip_dynamic,
+                                                    ) {
+                                                        proto::put_bytes_field_always(&mut list_body, 2, &it);
+                                                    }
+                                                    Some((proto::CMD_SC_20101, list_body))
                                                 }
                                                 proto::CMD_CS_20310 => {
                                                     let b: Vec<u8> = Vec::new();
@@ -9367,9 +9576,12 @@
                                                     Some((proto::CMD_SC_23201, b))
                                                 }
                                                 proto::CMD_CS_23407 => {
-                                                    let mut b = Vec::new();
-                                                    proto::put_varint_field(&mut b, 2, 1);
-                                                    Some((proto::CMD_SC_23408, b))
+                                                    let level = pstate.intel.level.max(1);
+                                                    let total = pstate.intel.total_coin_earned;
+                                                    Some((
+                                                        proto::CMD_SC_23408,
+                                                        crate::encounter_rewards::intel_center_info_bytes(level, total),
+                                                    ))
                                                 }
                                                 proto::CMD_CS_23802 => {
                                                     let mut b = Vec::new();
```

### Integration behavior after applying the patch

- Winning mapped EXPOSE battle (`100100102`, result 1): 20903 reply then
  20104 push (from `post_reply`) with `uniq >= 3_000_000_000`, `cfg=20688`,
  status 1, from_type 3, block/loc from `battle_end_info`. Unmapped battle
  fields or non-EXPOSE/defeat produce no object (fail closed).
- Claim 20102 op=1 on that uniq: `encounter_reward_operate` runs first;
  `claim_reward` charges 10 intel risk (300->290), grants 10000 IntelCoin to
  wallet type 17, updates `pstate.intel.total_coin_earned` to 10000, saves
  both encounter and progression stores, and emits frame order:
  `extra` 23402, 10404, 10217, 20802 -> reply 20103 (status 3, from_type 3)
  -> `post_reply` 23409. Repeat 20102 returns 20103 with completed object,
  charges nothing, grants nothing.
- Relog: 20101 merges active encounter objects; 23400 returns persisted
  risk snapshot with recover time; 23407 returns persisted intel level/total;
  completed encounter object remains in store and does not re-spawn while
  active; a new win allocates a new uniq.
- Non-encounter uniqs still go through existing `collection_operate`.

## 6. Evidence-blocked items (do not implement / do not guess)

- `battle_field_id -> collection cfg` for any battle field other than
  `100100102 -> 20688`: not confirmed; the tracked embedded baseline and
  `data/encounter_rewards.json` contain only the confirmed pair.
  `BattleRewardMap` returns `None` for everything else (no spawn).
- Runtime `data/gameplay.json` / `data/drops.json` remain gitignored live game
  data. If they are absent, `RewardTable` is empty and spawn/claim fail closed
  (no invented config/cost/reward); only the confirmed battle->cfg mapping is
  embedded.
- `P_CollectionTable` rows with `StaminaType=1` cost 30: no confirmed
  free-roam battle reward lifecycle; the module supports config-driven
  StaminaType 1 via vitality only as a generic guard, not as an authored
  encounter mapping. No battle rows may be added for them.
- `AutoCollectTime=120` auto-collect/auto-destroy server timer: not observed
  over TCP in the captured lifecycle beyond the cfg field; no timer/auto-grant
  is implemented. Manual 20102 remains the only grant path.
- `p_collectiontable` rows other than 20688 / 20601 used in tests: no
  confirmed encounter mapping; no generic reward table hardcoding.
- `23400`/`23408` exact response on a partially spent account is covered by
  the module's existing capture-792 notes and math, but the current capture
  `mitm-1797929621-1` only shows 23402/23409 in the claim window; patched
  23401/23408 shapes follow the module builders and existing proto fields,
  not a new live capture. Do not claim a new capture for them.
- Other EXPOSE battle types (patrol=2, boss/dungeon=4 etc.) spawning reward
  objects: not observed; `battle_spawns_reward` only accepts type 1 result 1.
- `20802` exact attribute values on claim: the integration emits the standard
  attribute refresh for the main character between 10217 and 20103 as in the
  capture; no claim that it changes reward state.
- Owner account DB and any production data: untouched; tests use local
  `data/` fixtures and temp directories only.

## 7. Tests

Commands run (no env overrides; file-mode disposable dirs only):
```
cargo test -p tinsley-server
cargo check --workspace
```
Results:
- `cargo test -p tinsley-server`: **367 passed, 0 failed, 0 ignored** (includes
  all 16 `encounter_rewards` module tests and the 2 new gateway tests).
- `cargo check --workspace`: **passed with 0 errors**.

Module tests (`encounter_rewards`, 16):
- `official_config_rows_reconstruct_reward_and_cost` — 20688/drop/IntelCenter
  config + risk constants.
- `only_won_expose_battles_spawn_rewards` — spawn predicate.
- `spawn_matches_official_20104_fields_and_guards_duplicates` — exact 20104
  wire fields including from_type 3, rotation 7, from_id; duplicate/unknown
  cfg guard.
- `risk_recovery_matches_official_23402_math` — 300->290, recover time
  `1797945454`, +1/1440s, cap/negative guards.
- `claim_applies_official_cost_reward_and_frame_order` — cost, status 3,
  IntelCoin x10000, 23402/10404/10217/23409 frame fields, 20103 reply.
- `repeated_claim_is_idempotent_and_never_double_pays` — duplicate claim.
- `insufficient_risk_rejects_without_charge_or_completion` — insufficient
  risk leaves object status 1 and risk unchanged.
- `destroy_op_completes_without_cost_or_reward` — op 2.
- `generic_cost_and_reward_are_config_driven_not_monster_specific` —
  config-driven type 1 vitality cost, show-only drops, persistent status 2,
  non-intel fixed item paths.
- `risk_and_center_info_frames_match_official_shapes` — 23401/23402/23408
  field presence/omission rules.
- `store_roundtrip_persists_risk_and_objects` — persistence roundtrip.
- `encounter_rewards_json_loads_only_confirmed_mapping` — data file loads
  only `100100102 -> 20688`.
- `unknown_object_is_rejected_without_mutation` — unknown uniq and invalid
  op rejection with no mutation.
- `relog_roundtrip_preserves_claim_state_risk_and_idempotency` — spawn ->
  relog -> 20101 active list -> claim -> relog -> completed/no re-pay,
  duplicate guard, uniq allocation across relogs.
- `mapped_battle_falls_back_to_tracked_embedded_config` — `BattleRewardMap::load`
  resolves `100100102 -> 20688` with no runtime `encounter_rewards.json`;
  runtime entries overlay the embedded baseline and malformed files cannot
  remove it.
- `claim_wire_sequence_matches_official_order` — pre-reply + 20103 +
  post-reply command sequence `[23402, 10404, 10217, 20103, 23409]`.

New gateway tests in `gateway::collection_progress_tests`:
- `encounter_reward_spawn_claim_duplicate_and_relog_lifecycle` — exercises
  `expose_encounter_spawn` (20104 status 1, from_type 3, block/from_id/from
  loc, fail-closed for unmapped field/defeat/non-EXPOSE/duplicate) using the
  embedded tracked mapping; `encounter_reward_operate` claim (20103 status 3,
  frame order 23402/10404/10217/[20802] then 20103 then 23409, risk 300->290
  with `full_recover_time` 1797945454, wallet type 17 +10000, cumulative
  intel total 10000, persisted store), relog reload, duplicate claim (no cost,
  no grant), and non-encounter uniq returning `None` for generic fallback.
- `encounter_reward_insufficient_risk_rejects_without_charge` — risk 5 < cost
  10 rejects with 20103 status 1, empty effect lists, unchanged wallet/intel/
  store.

Verification notes:
- Disposable temp dirs contain explicit confirmed gameplay/drop rows; no
  owner account, owner DB, or production data accessed.
- `cargo test -p tinsley-server` was run with no env overrides (file mode);
  no DB mode env or disposable DB was needed.

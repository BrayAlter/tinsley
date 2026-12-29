//! G4-GAME-006: Free-roam disguised-enemy (EXPOSE) reward lifecycle.
//!
//! Evidence basis (all local, see docs/architecture/G4-GAMEPLAY-REMEDIATION-006.md):
//! - Official capture `captures/mitm-1797929621-1.timeline.txt` lines 8846-8916
//!   (`data/logs/mitm-1797929621-1.log`), one complete disguised-enemy fight:
//!   - `20902 CS_LEAVE_BATTLE` (battle_end_info.block_id=100001001001,
//!     vector3={138126,26263,32317}, battle_field_id=100100102, battle_key...)
//!     -> `20903 SC_LEAVE_BATTLE` {battle_field_id:100100102, battle_result:1,
//!     battle_type:1 (EXPOSE)} at t=1425352.
//!   - Same timestamp `20025 SC_EXPOSE_REGION_COUNT_CHANGE`
//!     {regions:[{region_id:100001001001, expose_count:1}]}.
//!   - `20104 SC_COLLECTION_DATA_NTF` ntf_list item: uniq_id=1000000005,
//!     cfg_id=20688, status=1 (ECS_CAN_COLLECT), status_time=1797931046,
//!     block_id=100001001001, location=from_location={138126,26263,32317},
//!     rotation={}, from_type=3 (ECOLLECT_FROM_BATTLE), from_id=100100102.
//!     So the reward object is spawned at the battle end position and its
//!     from_id is the battle_field_id; it is a dynamic battle collection.
//!   - t=1433007 `20102 CS_COLLECTION_OPERATE` {uniq_id:1000000005, op:1,
//!     f5=<packed location vector>} (field 5 is not in the extracted proto;
//!     decoding the bytes gives {x:119546?..} - a Vector3 near the object, i.e.
//!     client position/anti-cheat hint, not a cost).
//!   - t=1433153 server frames, in this order:
//!     23402 SC_INTEL_RISK_VALUE_NTF {risk_value:290, full_recover_time:1797945454,
//!           risk_capacity:300}
//!     10404 SC_MONEY_UPDATE {type:17 (MoneyType.IntelCoin), amount:10000}
//!     10217 SC_AWARD_SHOW_NTF {items:[{item_id:21100008, item_count:10000,
//!           is_new:true}], type:1, source:109 (ENM_ITEM_CHANGE_COLLECT_STAMINA)}
//!     20802 SC_OUTSIDE_ATTRIB_NTF (attribute refresh, no reward state)
//!     20103 SC_COLLECTION_OPERATE {collection_item:{...status:3 (ECS_DESTROYED),
//!           status_time:1797931054...}} (the command reply)
//!     23409 SC_INTEL_UPGRADE_NTF {total_intel_coin_earned:10000}
//! - Config rows (`data/gameplay.json`): `p_collectiontable` row 20688
//!   {CollectionType:1, UUID:110102, DropID:[6000001], AutoDestroy:true,
//!   AutoCollectTime:120, StaminaType:2 (IntelCenter), StaminaCost:10};
//!   `data/drops.json` 6000001 {fixed:[[21100008,10000]]}; IntelCoin money
//!   type 17 == item 21100008 (`DataEnumTypeConfig.MoneyType.IntelCoin`,
//!   `SMC_BW_House.lua`). `p_intelcenterconfig`: RiskRocoverTime=1440 s,
//!   RiskCapacity=300, InitialValue=300, RiskLimit=1000, AddRiskItemID=21100009.
//!   The 23402 full_recover_time is exact: 1797931054 + (300-290)*1440 =
//!   1797945454.
//! - Client: `s_BW_CO_DynamicCollectionSystem.lua` registers from_type 3 in
//!   DynamicBattleServerItemMap; `s_BW_CO_CollectionUISystem.lua` only offers
//!   the redeem popup for ECOLLECT_FROM_BATTLE with StaminaCost > 0, using
//!   StaminaType; `s_CSM_IC_Stamina.lua` drives 23400/23401/23402 with the
//!   same recover formula (current = capacity - ceil(remaining / recover)).
//!
//! This module is deliberately self-contained (new file, no edits to
//! gateway.rs/systems_world.rs/progression*.rs). It owns:
//! - loading P_CollectionTable / drop fixed items / IntelCenter constants,
//! - the intel-risk ("stamina type 2") resource model and 23401/23402 math,
//! - spawning battle reward collection objects (status 1, from_type 3),
//! - validating and applying a 20102 claim (cost, completion status, effects),
//! - building the official 20103/20104/23402/23409 frames (including the
//!   from_type field that gateway's generic helper hardcodes to 2),
//! - per-account persistence of risk + battle reward objects.
//!
//! Nothing here hardcodes the reward table or a single monster: every
//! collection cfg and drop is read from data, and cost/completion rules are
//! driven by the cfg row (StaminaType 1 = Common/Vitality, 2 = IntelCenter
//! risk, AutoDestroy, AutoCollectTime). The remaining evidence gap is the
//! battle_field_id -> reward cfg mapping; `BattleRewardMap` resolves it only
//! from an explicit authored map and refuses to invent one.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::proto;

// Protocol / config constants proven by the captures and proto extraction.
pub const COLLECTION_FROM_TABLE: u32 = 1;
pub const COLLECTION_FROM_COLLECTION: u32 = 2;
pub const COLLECTION_FROM_BATTLE: u32 = 3;
pub const COLLECTION_FROM_TASK: u32 = 4;

pub const STATUS_LOCK: u32 = 0;
pub const STATUS_CAN_COLLECT: u32 = 1;
pub const STATUS_COLLECTED: u32 = 2;
pub const STATUS_DESTROYED: u32 = 3;

pub const OP_COLLECT: u32 = 1;
pub const OP_DESTROY: u32 = 2;

pub const STAMINA_COMMON: u32 = 1;
pub const STAMINA_INTEL_CENTER: u32 = 2;

pub const BATTLE_TYPE_EXPOSE: u32 = 1;
pub const BATTLE_RESULT_SUCCESS: u32 = 1;

pub const MONEY_TYPE_INTEL_COIN: u32 = 17;
pub const ITEM_INTEL_COIN: u32 = 21100008;
pub const AWARD_SOURCE_COLLECT_STAMINA: u32 = 109;
pub const AWARD_SHOW_TYPE_DEFAULT: u32 = 1;

pub const CMD_SC_INTEL_RISK_RSP: u32 = 23401;
pub const CMD_SC_INTEL_RISK_NTF: u32 = 23402;
pub const CMD_SC_INTEL_UPGRADE_NTF: u32 = 23409;
pub const CMD_SC_MONEY_UPDATE: u32 = 10404;
pub const CMD_SC_AWARD_SHOW_NTF: u32 = 10217;
pub const CMD_SC_COLLECTION_OPERATE: u32 = 20103;
pub const CMD_SC_COLLECTION_DATA_NTF: u32 = 20104;

/// Official observed pair: battle_field_id 100100102 -> P_CollectionTable
/// 20688 (mitm-1797929621-1 t=1425352/1433153). Runtime resolution comes
/// from `BattleRewardMap` (data/encounter_rewards.json), never from this
/// constant.
pub const OFFICIAL_OBSERVED_BATTLE_REWARD: (u64, u32) = (100100102, 20688);

/// Allocator base for battle reward object uniq ids. Kept in a range disjoint
/// from gateway's CollectState dynamic-child ids (1_000_000_000+) so the
/// merged 20101 list can never contain colliding uniq ids.
pub const ENCOUNTER_UNIQ_BASE: u64 = 3_000_000_000;

// ---------------------------------------------------------------------------
// Config tables
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CollectionCfg {
    pub id: u32,
    pub collection_type: u32,
    pub uuid: u32,
    pub drop_ids: Vec<u32>,
    pub collection_drop_id: u32,
    pub stamina_type: u32,
    pub stamina_cost: u32,
    pub auto_destroy: bool,
    pub auto_collect_time: u32,
    pub reward_limit_id: u32,
    pub refresh_config_id: u32,
}

impl CollectionCfg {
    /// Cost charged when this object is collected (20102 op=1). Zero cost
    /// means free (reward pickup without a resource spend).
    pub fn cost(&self) -> Option<Cost> {
        if self.stamina_cost == 0 {
            None
        } else {
            Some(Cost {
                stamina_type: self.stamina_type,
                amount: self.stamina_cost,
            })
        }
    }

    /// Official completed CollectionStatus: AutoDestroy templates finish at
    /// 3 (DESTROYED, as the battle reward 20688 did), persistent at 2.
    pub fn completed_status(&self) -> u32 {
        if self.auto_destroy {
            STATUS_DESTROYED
        } else {
            STATUS_COLLECTED
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RewardTable {
    pub cfg: BTreeMap<u32, CollectionCfg>,
    /// DropID -> fixed granted items [(item_id, count)]. `show`-only drops are
    /// display hints and are not granted by the server.
    pub drops: BTreeMap<u32, Vec<(u32, u32)>>,
}

fn u64v(v: &serde_json::Value, key: &str) -> u64 {
    v.get(key)
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0)
}

fn u32v(v: &serde_json::Value, key: &str) -> u32 {
    u64v(v, key) as u32
}

fn boolv(v: &serde_json::Value, key: &str) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(false)
}

fn u32_list(v: &serde_json::Value) -> Vec<u32> {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect())
        .unwrap_or_default()
}

fn item_pair_list(v: &serde_json::Value) -> Vec<(u32, u32)> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let arr = p.as_array()?;
                    let id = arr.first()?.as_u64()? as u32;
                    let cnt = arr.get(1)?.as_u64()? as u32;
                    if id != 0 && cnt != 0 {
                        Some((id, cnt))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

impl RewardTable {
    pub fn from_json(gameplay: &serde_json::Value, drops: &serde_json::Value) -> Self {
        let mut out = RewardTable::default();
        if let Some(rows) = gameplay
            .get("p_collectiontable")
            .and_then(|t| t.get("rows"))
            .and_then(|r| r.as_object())
        {
            for (k, row) in rows {
                let id = k.parse::<u32>().ok().filter(|x| *x != 0).unwrap_or_else(|| u32v(row, "ID"));
                if id == 0 {
                    continue;
                }
                out.cfg.insert(
                    id,
                    CollectionCfg {
                        id,
                        collection_type: u32v(row, "CollectionType"),
                        uuid: u32v(row, "UUID"),
                        drop_ids: u32_list(row.get("DropID").unwrap_or(&serde_json::Value::Null)),
                        collection_drop_id: u32v(row, "CollectionDropID"),
                        stamina_type: u32v(row, "StaminaType"),
                        stamina_cost: u32v(row, "StaminaCost"),
                        auto_destroy: boolv(row, "AutoDestroy"),
                        auto_collect_time: u32v(row, "AutoCollectTime"),
                        reward_limit_id: u32v(row, "RewardLimitID"),
                        refresh_config_id: u32v(row, "RefreshConfigID"),
                    },
                );
            }
        }
        if let Some(obj) = drops.as_object() {
            for (k, row) in obj {
                let Ok(did) = k.parse::<u32>() else { continue };
                let fixed = item_pair_list(row.get("fixed").unwrap_or(&serde_json::Value::Null));
                if !fixed.is_empty() {
                    out.drops.insert(did, fixed);
                }
            }
        }
        out
    }

    /// Load `gameplay.json` + `drops.json` from a data directory. Missing or
    /// malformed files yield an empty table (callers must refuse to grant).
    pub fn load(data_dir: &Path) -> Self {
        let g: serde_json::Value = std::fs::read(data_dir.join("gameplay.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(serde_json::Value::Null);
        let d: serde_json::Value = std::fs::read(data_dir.join("drops.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(serde_json::Value::Null);
        Self::from_json(&g, &d)
    }

    /// Fixed reward items for a collection cfg (every DropID in order).
    pub fn reward_items(&self, cfg_id: u32) -> Vec<(u32, u32)> {
        let Some(cfg) = self.cfg.get(&cfg_id) else {
            return Vec::new();
        };
        let mut out: Vec<(u32, u32)> = Vec::new();
        for did in &cfg.drop_ids {
            if let Some(items) = self.drops.get(did) {
                for &(id, cnt) in items {
                    if let Some(e) = out.iter_mut().find(|(i, _)| *i == id) {
                        e.1 = e.1.saturating_add(cnt);
                    } else {
                        out.push((id, cnt));
                    }
                }
            }
        }
        out
    }
}

/// P_IntelCenterConfig constants controlling the intel-risk resource
/// (`DataEnumTypeConfig.IntelCommType`: 1 RiskRocoverTime, 2 RiskCapacity,
/// 3 InitialValue, 4 RiskLimit, 6 AddRiskItemID).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct IntelRiskConfig {
    pub recover_seconds: u64,
    pub capacity: u32,
    pub initial_value: u32,
    pub risk_limit: u32,
    pub add_risk_item_id: u32,
}

impl Default for IntelRiskConfig {
    fn default() -> Self {
        IntelRiskConfig {
            recover_seconds: 1440,
            capacity: 300,
            initial_value: 300,
            risk_limit: 1000,
            add_risk_item_id: 21100009,
        }
    }
}

impl IntelRiskConfig {
    pub fn from_json(gameplay: &serde_json::Value) -> Self {
        let mut out = Self::default();
        if let Some(rows) = gameplay
            .get("p_intelcenterconfig")
            .and_then(|t| t.get("rows"))
            .and_then(|r| r.as_object())
        {
            for row in rows.values() {
                let key = u32v(row, "Key");
                let val: u64 = row
                    .get("Value")
                    .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_u64()))
                    .unwrap_or(0);
                match key {
                    1 if val > 0 => out.recover_seconds = val,
                    2 if val > 0 => out.capacity = val as u32,
                    3 if val > 0 => out.initial_value = val as u32,
                    4 if val > 0 => out.risk_limit = val as u32,
                    6 if val > 0 => out.add_risk_item_id = val as u32,
                    _ => {}
                }
            }
        }
        out
    }

    pub fn load(data_dir: &Path) -> Self {
        std::fs::read(data_dir.join("gameplay.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .map(|g| Self::from_json(&g))
            .unwrap_or_default()
    }
}

/// Optional authored mapping `battle_field_id -> p_collectiontable cfg`.
/// File: `data/encounter_rewards.json`, either
/// `{"battle_to_cfg":{"100100102":20688}}` or a flat `{"100100102":20688}`.
/// No mapping is guessed; absent entries return None (caller must not spawn).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BattleRewardMap {
    #[serde(default)]
    pub battle_to_cfg: BTreeMap<u64, u32>,
}

/// Tracked copy of the confirmed mapping, embedded at compile time so the
/// gateway still resolves `100100102 -> 20688` when the gitignored runtime
/// `data/encounter_rewards.json` is absent. Runtime entries are merged on top
/// of this baseline.
pub const EMBEDDED_BATTLE_REWARD_MAP_JSON: &str =
    include_str!("../assets/encounter_rewards.json");

impl BattleRewardMap {
    pub fn from_json(v: &serde_json::Value) -> Self {
        let mut out = BattleRewardMap::default();
        let table = v.get("battle_to_cfg").unwrap_or(v);
        if let Some(obj) = table.as_object() {
            for (k, val) in obj {
                if let (Ok(bid), Some(cfg)) = (k.parse::<u64>(), val.as_u64()) {
                    if bid != 0 && cfg != 0 {
                        out.battle_to_cfg.insert(bid, cfg as u32);
                    }
                }
            }
        }
        out
    }

    /// Built-in confirmed mapping compiled from the tracked asset.
    pub fn embedded() -> Self {
        serde_json::from_str::<serde_json::Value>(EMBEDDED_BATTLE_REWARD_MAP_JSON)
            .map(|v| Self::from_json(&v))
            .unwrap_or_default()
    }

    /// Load the embedded confirmed baseline, then overlay the runtime
    /// `data/encounter_rewards.json` when present and parseable. Missing or
    /// malformed runtime data never removes the confirmed mapping.
    pub fn load(data_dir: &Path) -> Self {
        let mut out = Self::embedded();
        if let Ok(b) = std::fs::read(data_dir.join("encounter_rewards.json")) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) {
                for (bid, cfg) in Self::from_json(&v).battle_to_cfg {
                    out.battle_to_cfg.insert(bid, cfg);
                }
            }
        }
        out
    }

    pub fn reward_cfg(&self, battle_field_id: u64) -> Option<u32> {
        self.battle_to_cfg.get(&battle_field_id).copied()
    }
}

// ---------------------------------------------------------------------------
// Intel risk state (stamina type 2)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskSnapshot {
    pub risk_value: u32,
    pub risk_capacity: u32,
    /// Unix seconds when the resource reaches capacity; 0 when already full.
    pub full_recover_time: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RiskState {
    /// Value at `updated_at` (not continuously regenerated).
    #[serde(default)]
    pub value: u32,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub capacity: u32,
    #[serde(default = "default_true")]
    pub initialized: bool,
}

fn default_true() -> bool {
    true
}

impl RiskState {
    pub fn new(cfg: &IntelRiskConfig) -> Self {
        RiskState {
            value: cfg.initial_value.min(cfg.capacity),
            updated_at: 0,
            capacity: cfg.capacity,
            initialized: true,
        }
    }

    fn capacity(&self, cfg: &IntelRiskConfig) -> u32 {
        if self.capacity == 0 {
            cfg.capacity
        } else {
            self.capacity
        }
    }

    /// Regenerate up to capacity at `now`. Mirrors the client formula
    /// (`s_CSM_IC_Stamina.lua`): current = capacity - ceil((full_time-now)/recover)
    /// which is equivalent to +1 per `recover_seconds` elapsed since `updated_at`.
    pub fn current(&self, cfg: &IntelRiskConfig, now: u64) -> u32 {
        if !self.initialized {
            return cfg.initial_value.min(cfg.capacity);
        }
        let cap = self.capacity(cfg);
        let elapsed = now.saturating_sub(self.updated_at);
        let recovered = if cfg.recover_seconds == 0 {
            cap
        } else {
            (elapsed / cfg.recover_seconds) as u32
        };
        self.value.saturating_add(recovered).min(cap)
    }

    /// Official 23402 `full_recover_time`: 0 when full, otherwise
    /// now + (capacity - current) * recover_seconds.
    pub fn full_recover_time(&self, cfg: &IntelRiskConfig, now: u64) -> u64 {
        let cap = self.capacity(cfg);
        let cur = self.current(cfg, now);
        if cur >= cap {
            0
        } else {
            now.saturating_add(u64::from(cap - cur).saturating_mul(cfg.recover_seconds))
        }
    }

    pub fn snapshot(&self, cfg: &IntelRiskConfig, now: u64) -> RiskSnapshot {
        let cap = self.capacity(cfg);
        let cur = self.current(cfg, now);
        RiskSnapshot {
            risk_value: cur,
            risk_capacity: cap,
            full_recover_time: self.full_recover_time(cfg, now),
        }
    }

    pub fn can_afford(&self, cfg: &IntelRiskConfig, now: u64, cost: u32) -> bool {
        self.current(cfg, now) >= cost
    }

    /// Spend `cost` at `now`; returns false and leaves state untouched when
    /// there is not enough regenerated risk.
    pub fn spend(&mut self, cfg: &IntelRiskConfig, now: u64, cost: u32) -> bool {
        let cur = self.current(cfg, now);
        if cur < cost {
            return false;
        }
        self.value = cur - cost;
        self.updated_at = now;
        self.capacity = self.capacity(cfg);
        self.initialized = true;
        true
    }
}

/// Official 23401 response: `{result=1, risk_value=2, full_recover_time=3,
/// risk_capacity=4}`; full_recover_time omitted while full (capture 792
/// t=684123 shows only fields 4 and 2).
pub fn intel_risk_rsp_bytes(snap: &RiskSnapshot) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 2, u64::from(snap.risk_value));
    if snap.full_recover_time != 0 {
        proto::put_varint_field(&mut b, 3, snap.full_recover_time);
    }
    proto::put_varint_field(&mut b, 4, u64::from(snap.risk_capacity));
    b
}

/// Official 23402 notification: `{risk_value=1, full_recover_time=2,
/// risk_capacity=3}` (all present, capture 792 t=1433153).
pub fn intel_risk_ntf_bytes(snap: &RiskSnapshot) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 1, u64::from(snap.risk_value));
    proto::put_varint_field(&mut b, 2, snap.full_recover_time);
    proto::put_varint_field(&mut b, 3, u64::from(snap.risk_capacity));
    b
}

/// Official 23409 `SC_Intel_Coin_Earned_Ntf`: `{total_intel_coin_earned=1}`.
pub fn intel_coin_earned_bytes(total: u64) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 1, total);
    b
}

/// Official 23408 `SC_Intel_Center_Info_Rsp`: `{result=1 (0 omitted),
/// intel_level=2, pending_income=3, total_intel_coin_earned=4}`.
/// Capture 792 t=684123 returns only intel_level on a fresh account (total 0).
pub fn intel_center_info_bytes(level: u32, total_coin_earned: u64) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 2, u64::from(level.max(1)));
    if total_coin_earned != 0 {
        proto::put_varint_field(&mut b, 4, total_coin_earned);
    }
    b
}

// ---------------------------------------------------------------------------
// Battle reward object + claim lifecycle
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RewardObject {
    pub uniq: u64,
    pub cfg: u32,
    pub status: u32,
    pub status_time: u64,
    pub block: u64,
    pub loc: [i64; 3],
    pub from_type: u32,
    pub from_id: u64,
    #[serde(default)]
    pub from_loc: Option<[i64; 3]>,
    #[serde(default)]
    pub rewarded: bool,
}

impl RewardObject {
    pub fn is_completed(&self) -> bool {
        self.status >= STATUS_COLLECTED || self.rewarded
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub stamina_type: u32,
    pub amount: u32,
}

impl Cost {
    pub fn resource_name(&self) -> &'static str {
        match self.stamina_type {
            STAMINA_COMMON => "vitality",
            STAMINA_INTEL_CENTER => "intel_risk",
            _ => "unknown",
        }
    }
}

/// Frames emitted by a successful claim. `pre_reply` are sent before the
/// 20103 answer, `post_reply` after it: official order t=1433153 is
/// 23402 -> 10404 -> 10217 -> 20103 -> 23409.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    RiskValue {
        risk_value: u32,
        risk_capacity: u32,
        full_recover_time: u64,
    },
    MoneyUpdate {
        money_type: u32,
        amount: u64,
    },
    AwardShow {
        items: Vec<(u32, u32)>,
        show_type: u32,
        source: u32,
    },
    IntelCoinEarned {
        total: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClaimEffects {
    pub object: RewardObject,
    pub pre_reply: Vec<Effect>,
    pub post_reply: Vec<Effect>,
    pub items: Vec<(u32, u32)>,
    pub cost: Option<Cost>,
    pub risk: Option<RiskSnapshot>,
    pub intel_coin_total: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClaimRejection {
    UnknownObject,
    AlreadyCompleted(RewardObject),
    InvalidOp(u32),
    MissingConfig(u32),
    MissingVitality,
    UnsupportedStaminaType(u32),
    InsufficientRisk { needed: u32, available: u32 },
    InsufficientVitality { needed: u32, available: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClaimOutcome {
    Applied(ClaimEffects),
    Rejected(ClaimRejection),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EncounterStore {
    #[serde(default)]
    pub risk: RiskState,
    #[serde(default)]
    pub objects: Vec<RewardObject>,
    /// Next uniq id to allocate for a newly spawned battle reward object.
    #[serde(default)]
    pub next_uniq: u64,
}

impl EncounterStore {
    pub fn active_battle_reward(&self, battle_field_id: u64) -> Option<&RewardObject> {
        self.objects.iter().find(|o| {
            o.from_type == COLLECTION_FROM_BATTLE
                && o.from_id == battle_field_id
                && !o.is_completed()
        })
    }

    /// Allocate a fresh battle reward uniq id, persisted with the store so a
    /// relog cannot reuse an id. Starts at `ENCOUNTER_UNIQ_BASE` and never
    /// goes backwards past any existing object id (forward-compatible with
    /// saves written before `next_uniq` existed).
    pub fn allocate_uniq(&mut self) -> u64 {
        let max_existing = self.objects.iter().map(|o| o.uniq).max().unwrap_or(0);
        let mut u = self.next_uniq.max(ENCOUNTER_UNIQ_BASE);
        if u <= max_existing {
            u = max_existing.saturating_add(1);
        }
        self.next_uniq = u.saturating_add(1);
        u
    }
}

/// Only an EXPOSE battle (battle_type=1) won (result=1) produces the
/// disguised-enemy reward object (official 20903 {battle_type:1,
/// battle_result:1} -> 20104 from_type=3). Patrol (2), boss (4) etc. never do.
pub fn battle_spawns_reward(battle_type: u32, result: u32) -> bool {
    battle_type == BATTLE_TYPE_EXPOSE && result == BATTLE_RESULT_SUCCESS
}

/// Spawn the post-combat reward collection object for a won expose battle:
/// status=1 (ECS_CAN_COLLECT), from_type=3 (ECOLLECT_FROM_BATTLE),
/// from_id=battle_field_id, location=from_location=battle end vector,
/// block=battle_end_info.block_id, status_time=now (official 20104 at
/// t=1425352). Returns None when an identical unclaimed object for the same
/// battle already exists (duplicate-push guard) or the cfg is unknown.
pub fn spawn_battle_reward(
    store: &mut EncounterStore,
    table: &RewardTable,
    uniq: u64,
    cfg: u32,
    battle_field_id: u64,
    block_id: u64,
    loc: [i64; 3],
    now: u64,
) -> Option<RewardObject> {
    if uniq == 0 || battle_field_id == 0 || !table.cfg.contains_key(&cfg) {
        return None;
    }
    if store.active_battle_reward(battle_field_id).is_some() {
        return None;
    }
    let obj = RewardObject {
        uniq,
        cfg,
        status: STATUS_CAN_COLLECT,
        status_time: now,
        block: block_id,
        loc,
        from_type: COLLECTION_FROM_BATTLE,
        from_id: battle_field_id,
        from_loc: Some(loc),
        rewarded: false,
    };
    store.objects.push(obj.clone());
    Some(obj)
}

/// Validate and apply a `20102 CS_Collection_Operate` on a battle reward.
///
/// - op=1 (collect): requires the cfg's StaminaCost resource. IntelCenter
///   (type 2) spends intel risk; Common (type 1) spends `vitality`
///   (`State::stamina`, the player's Vitality). Insufficient resource leaves
///   the object untouched at status 1 and charges nothing.
/// - on success: status becomes 3 when AutoDestroy (official 20688 -> 3),
///   else 2; status_time=now; rewarded=true; fixed drop items are granted.
///   IntelCoin (item 21100008 / MoneyType 17) also updates the IntelCoin
///   wallet and the cumulative intel counter.
/// - op=2 (destroy): status 3, no cost, no reward.
/// - any already-completed object returns AlreadyCompleted without cost or
///   reward (duplicate prevention; repeat 20102 is idempotent).
pub fn claim_reward(
    table: &RewardTable,
    risk_cfg: &IntelRiskConfig,
    vitality: Option<&mut u32>,
    intel_balance_before: u64,
    intel_total_before: u64,
    store: &mut EncounterStore,
    uniq: u64,
    op: u32,
    now: u64,
) -> ClaimOutcome {
    let idx = store.objects.iter().position(|o| o.uniq == uniq);
    let Some(idx) = idx else {
        return ClaimOutcome::Rejected(ClaimRejection::UnknownObject);
    };
    let current = store.objects[idx].clone();
    if current.is_completed() {
        return ClaimOutcome::Rejected(ClaimRejection::AlreadyCompleted(current));
    }
    if op == OP_DESTROY {
        let mut obj = current;
        obj.status = STATUS_DESTROYED;
        obj.status_time = now;
        store.objects[idx] = obj.clone();
        return ClaimOutcome::Applied(ClaimEffects {
            object: obj,
            pre_reply: Vec::new(),
            post_reply: Vec::new(),
            items: Vec::new(),
            cost: None,
            risk: None,
            intel_coin_total: None,
        });
    }
    if op != OP_COLLECT {
        return ClaimOutcome::Rejected(ClaimRejection::InvalidOp(op));
    }
    let Some(cfg) = table.cfg.get(&current.cfg).cloned() else {
        return ClaimOutcome::Rejected(ClaimRejection::MissingConfig(current.cfg));
    };

    // 1) Validate + charge the configured resource cost.
    let mut risk_snapshot: Option<RiskSnapshot> = None;
    let cost = cfg.cost();
    if let Some(c) = cost {
        match c.stamina_type {
            STAMINA_INTEL_CENTER => {
                let available = store.risk.current(risk_cfg, now);
                if available < c.amount {
                    return ClaimOutcome::Rejected(ClaimRejection::InsufficientRisk {
                        needed: c.amount,
                        available,
                    });
                }
                if !store.risk.spend(risk_cfg, now, c.amount) {
                    return ClaimOutcome::Rejected(ClaimRejection::InsufficientRisk {
                        needed: c.amount,
                        available,
                    });
                }
                risk_snapshot = Some(store.risk.snapshot(risk_cfg, now));
            }
            STAMINA_COMMON => {
                let Some(v) = vitality else {
                    return ClaimOutcome::Rejected(ClaimRejection::MissingVitality);
                };
                if *v < c.amount {
                    return ClaimOutcome::Rejected(ClaimRejection::InsufficientVitality {
                        needed: c.amount,
                        available: *v,
                    });
                }
                *v -= c.amount;
            }
            other => {
                return ClaimOutcome::Rejected(ClaimRejection::UnsupportedStaminaType(other));
            }
        }
    }

    // 2) Complete the object and resolve its fixed rewards.
    let items = table.reward_items(current.cfg);
    let mut obj = current;
    obj.status = cfg.completed_status();
    obj.status_time = now;
    obj.rewarded = true;
    store.objects[idx] = obj.clone();

    // 3) Build effects in official frame order.
    let mut pre_reply = Vec::new();
    let mut post_reply = Vec::new();
    if let Some(snap) = risk_snapshot {
        pre_reply.push(Effect::RiskValue {
            risk_value: snap.risk_value,
            risk_capacity: snap.risk_capacity,
            full_recover_time: snap.full_recover_time,
        });
    }
    let intel_gain: u64 = items
        .iter()
        .filter(|(id, _)| *id == ITEM_INTEL_COIN)
        .map(|(_, c)| u64::from(*c))
        .sum();
    if intel_gain > 0 {
        pre_reply.push(Effect::MoneyUpdate {
            money_type: MONEY_TYPE_INTEL_COIN,
            amount: intel_balance_before.saturating_add(intel_gain),
        });
    }
    if !items.is_empty() {
        pre_reply.push(Effect::AwardShow {
            items: items.clone(),
            show_type: AWARD_SHOW_TYPE_DEFAULT,
            source: AWARD_SOURCE_COLLECT_STAMINA,
        });
    }
    let mut intel_coin_total = None;
    if intel_gain > 0 {
        let total = intel_total_before.saturating_add(intel_gain);
        intel_coin_total = Some(total);
        post_reply.push(Effect::IntelCoinEarned { total });
    }

    ClaimOutcome::Applied(ClaimEffects {
        object: obj,
        pre_reply,
        post_reply,
        items,
        cost,
        risk: risk_snapshot,
        intel_coin_total,
    })
}

/// Encode one claim effect into the wireless `(cmd, body)` frame using the
/// official field layout (23402 / 10404 / 10217 / 23409).
pub fn encode_effect(e: &Effect) -> (u32, Vec<u8>) {
    match e {
        Effect::RiskValue {
            risk_value,
            risk_capacity,
            full_recover_time,
        } => (
            CMD_SC_INTEL_RISK_NTF,
            intel_risk_ntf_bytes(&RiskSnapshot {
                risk_value: *risk_value,
                risk_capacity: *risk_capacity,
                full_recover_time: *full_recover_time,
            }),
        ),
        Effect::MoneyUpdate { money_type, amount } => (
            CMD_SC_MONEY_UPDATE,
            proto::sc_money_update(*amount, *money_type),
        ),
        Effect::AwardShow {
            items,
            show_type,
            source,
        } => (
            CMD_SC_AWARD_SHOW_NTF,
            proto::sc_award_show_ntf(items, *show_type, *source),
        ),
        Effect::IntelCoinEarned { total } => (CMD_SC_INTEL_UPGRADE_NTF, intel_coin_earned_bytes(*total)),
    }
}

// ---------------------------------------------------------------------------
// Collection wire frames with explicit from_type
// ---------------------------------------------------------------------------

/// OneCollectionData inner bytes, including `from_type` (field 8). Gateway's
/// `proto::collection_item_msg` hardcodes 2 (ECOLLECT_FROM_COLLECTION); battle
/// rewards need 3 (ECOLLECT_FROM_BATTLE) and carry rotation field 7 always.
pub fn collection_item_bytes(obj: &RewardObject) -> Vec<u8> {
    let mut e = Vec::new();
    proto::put_varint_field(&mut e, 1, obj.uniq);
    proto::put_varint_field(&mut e, 2, u64::from(obj.cfg));
    proto::put_varint_field(&mut e, 3, u64::from(obj.status));
    proto::put_varint_field(&mut e, 4, obj.status_time);
    proto::put_varint_field(&mut e, 5, obj.block);
    let mut l = Vec::new();
    proto::put_varint_field(&mut l, 1, obj.loc[0] as u64);
    proto::put_varint_field(&mut l, 2, obj.loc[1] as u64);
    proto::put_varint_field(&mut l, 3, obj.loc[2] as u64);
    proto::put_bytes_field(&mut e, 6, &l);
    proto::put_bytes_field_always(&mut e, 7, &[]);
    proto::put_varint_field(&mut e, 8, u64::from(obj.from_type));
    if obj.from_id != 0 {
        proto::put_varint_field(&mut e, 9, obj.from_id);
    }
    if let Some(fl) = obj.from_loc {
        let mut l = Vec::new();
        proto::put_varint_field(&mut l, 1, fl[0] as u64);
        proto::put_varint_field(&mut l, 2, fl[1] as u64);
        proto::put_varint_field(&mut l, 3, fl[2] as u64);
        proto::put_bytes_field(&mut e, 10, &l);
    }
    e
}

/// 20103 SC_Collection_Operate with the complete post-operation item.
pub fn collection_operate_reply_bytes(obj: &RewardObject) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_bytes_field(&mut b, 2, &collection_item_bytes(obj));
    b
}

/// 20104 SC_Collection_Data_Ntf carrying one reward object (spawn or update).
pub fn collection_data_ntf_bytes(obj: &RewardObject) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_bytes_field_always(&mut b, 2, &collection_item_bytes(obj));
    b
}

/// 20104 entries for the unclaimed battle reward objects of the requested
/// blocks, for the 20101 list reply (`skip_dynamic` queries omit them).
pub fn active_list_item_bytes(store: &EncounterStore, block_filter: &[u64], skip_dynamic: bool) -> Vec<Vec<u8>> {
    if skip_dynamic {
        return Vec::new();
    }
    store
        .objects
        .iter()
        .filter(|o| {
            o.from_type == COLLECTION_FROM_BATTLE
                && !o.is_completed()
                && (block_filter.is_empty() || block_filter.contains(&o.block))
        })
        .map(collection_item_bytes)
        .collect()
}

// ---------------------------------------------------------------------------
// Per-account persistence
// ---------------------------------------------------------------------------

fn safe_account(account: &str) -> String {
    account
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

fn store_key(account: &str) -> String {
    format!("encounter_rewards:{}", safe_account(account))
}

pub fn store_path(data_dir: &Path, account: &str) -> PathBuf {
    data_dir.join(format!("encounter_{}.json", safe_account(account)))
}

pub fn load_store(data_dir: &Path, account: &str) -> EncounterStore {
    if let Err(e) = crate::progression::recover_pending_transaction(data_dir, account) {
        tracing::warn!("encounter store recovery failed for {account}: {e}");
    }
    let mut st = if crate::g3::db_mode_active() {
        crate::g3::get_document(&store_key(account))
            .and_then(|v| serde_json::from_value::<EncounterStore>(v).ok())
            .unwrap_or_default()
    } else {
        std::fs::read(store_path(data_dir, account))
            .ok()
            .and_then(|b| serde_json::from_slice::<EncounterStore>(&b).ok())
            .unwrap_or_default()
    };
    if !st.risk.initialized || st.risk.capacity == 0 {
        let cfg = IntelRiskConfig::load(data_dir);
        if !st.risk.initialized {
            st.risk = RiskState::new(&cfg);
        } else {
            st.risk.capacity = cfg.capacity;
            st.risk.initialized = true;
            if st.risk.value == 0 && st.risk.updated_at == 0 {
                st.risk.value = cfg.initial_value.min(cfg.capacity);
            }
        }
    }
    st
}

pub fn save_store_checked(data_dir: &Path, account: &str, st: &EncounterStore) -> Result<(), String> {
    if crate::g3::db_mode_active() {
        let v = serde_json::to_value(st).map_err(|e| format!("serialize encounter store: {e}"))?;
        if crate::g3::set_document(&store_key(account), v) {
            Ok(())
        } else {
            Err("encounter store document update failed".to_string())
        }
    } else {
        let path = store_path(data_dir, account);
        let bytes =
            serde_json::to_vec(st).map_err(|e| format!("serialize encounter store: {e}"))?;
        crate::progression::write_atomic(&path, &bytes)
            .map_err(|e| format!("write {}: {e}", path.display()))
    }
}

/// Commit a validated claim together with its gameplay effects (Vitality /
/// wallet / inventory / roster) through one recoverable boundary.
///
/// File mode writes a durable journal containing the encounter completion
/// marker and every gameplay file, then replaces all targets via
/// temp+fsync+rename. On an ordinary write failure everything rolls back and
/// the caller must not emit success frames. A crash leaves the journal and the
/// next load rolls the complete claim forward. Database mode keeps the
/// existing staged G3 behavior: only the task-local cache is updated here and
/// the command-boundary G3 commit is the atomic transaction.
pub fn commit_claim_persisted(
    data_dir: &Path,
    account: &str,
    store: &EncounterStore,
    progression: &crate::progression::State,
    items: &[(u32, u32)],
    roster: &[u32],
) -> Result<(), String> {
    if crate::g3::db_mode_active() {
        // Database mode keeps the staged G3 behavior: touch only the
        // task-local cache; the command-boundary G3 commit is the atomic
        // transaction. Gameplay effects are staged first and the encounter
        // completion marker last.
        crate::progression::save_bag(data_dir, account, items)
            .map_err(|e| format!("bag save failed: {e}"))?;
        crate::progression::save_roster_file(data_dir, account, roster)
            .map_err(|e| format!("roster save failed: {e}"))?;
        progression
            .save(data_dir, account)
            .map_err(|e| format!("progression save failed: {e}"))?;
        save_store_checked(data_dir, account, store)?;
        return Ok(());
    }
    let store_path = store_path(data_dir, account);
    let store_name = store_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("invalid encounter store path {}", store_path.display()))?
        .to_string();
    let store_bytes =
        serde_json::to_vec(store).map_err(|e| format!("serialize encounter store: {e}"))?;
    crate::progression::commit_state_bundle(
        data_dir,
        account,
        progression,
        items,
        roster,
        &[(store_name, store_bytes)],
    )
}

pub fn save_store(data_dir: &Path, account: &str, st: &EncounterStore) {
    if let Err(e) = save_store_checked(data_dir, account, st) {
        tracing::warn!("encounter store save failed for {account}: {e}");
    }
}

/// Atomic claim + persist: validate/apply the claim on a clone of the store,
/// persist it, and only then swap it into `store` (restoring Vitality on save
/// failure). Callers that must not grant rewards unless state persisted should
/// use this instead of `claim_reward` + `save_store` and abort reply/grants on
/// `Err`.
#[allow(clippy::too_many_arguments)]
pub fn claim_reward_persisted(
    table: &RewardTable,
    risk_cfg: &IntelRiskConfig,
    vitality: Option<&mut u32>,
    intel_balance_before: u64,
    intel_total_before: u64,
    store: &mut EncounterStore,
    uniq: u64,
    op: u32,
    now: u64,
    data_dir: &Path,
    account: &str,
) -> Result<ClaimOutcome, String> {
    let vitality_before = vitality.as_deref().copied();
    let mut candidate = store.clone();
    let mut v_tmp = vitality_before;
    let out = claim_reward(
        table,
        risk_cfg,
        v_tmp.as_mut(),
        intel_balance_before,
        intel_total_before,
        &mut candidate,
        uniq,
        op,
        now,
    );
    match &out {
        ClaimOutcome::Applied(_) => {
            if let Err(e) = save_store_checked(data_dir, account, &candidate) {
                // Roll back the in-memory resource spend; `store` was never
                // mutated because the claim ran on a clone.
                if let (Some(v), Some(before)) = (vitality, vitality_before) {
                    *v = before;
                }
                return Err(e);
            }
            *store = candidate;
            if let (Some(v), Some(after)) = (vitality, v_tmp) {
                *v = after;
            }
            Ok(out)
        }
        ClaimOutcome::Rejected(_) => Ok(out),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{field_bytes, field_varint, parse_fields};

    fn data_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn table() -> RewardTable {
        RewardTable::load(&data_dir())
    }

    fn risk_cfg() -> IntelRiskConfig {
        IntelRiskConfig::load(&data_dir())
    }

    fn fresh_store() -> EncounterStore {
        EncounterStore {
            risk: RiskState::new(&risk_cfg()),
            objects: Vec::new(),
            next_uniq: 0,
        }
    }

    fn spawn_official(store: &mut EncounterStore) -> RewardObject {
        spawn_battle_reward(
            store,
            &table(),
            1_000_000_005,
            20688,
            100_100_102,
            100_001_001_001,
            [138_126, 26_263, 32_317],
            1_797_931_046,
        )
        .expect("spawn")
    }

    #[test]
    fn official_config_rows_reconstruct_reward_and_cost() {
        let t = table();
        let c = t.cfg.get(&20688).expect("cfg 20688");
        assert_eq!(c.collection_type, 1);
        assert_eq!(c.uuid, 110102);
        assert_eq!(c.drop_ids, vec![6000001]);
        assert_eq!(c.stamina_type, STAMINA_INTEL_CENTER);
        assert_eq!(c.stamina_cost, 10);
        assert!(c.auto_destroy);
        assert_eq!(c.auto_collect_time, 120);
        assert_eq!(c.completed_status(), STATUS_DESTROYED);
        assert_eq!(t.reward_items(20688), vec![(ITEM_INTEL_COIN, 10_000)]);

        let r = risk_cfg();
        assert_eq!(r.recover_seconds, 1440);
        assert_eq!(r.capacity, 300);
        assert_eq!(r.initial_value, 300);
        assert_eq!(r.risk_limit, 1000);
        assert_eq!(r.add_risk_item_id, 21100009);

        let map = BattleRewardMap::default();
        assert_eq!(map.reward_cfg(OFFICIAL_OBSERVED_BATTLE_REWARD.0), None);
        let parsed = BattleRewardMap::from_json(&serde_json::json!({
            "battle_to_cfg": {"100100102": 20688}
        }));
        assert_eq!(parsed.reward_cfg(100_100_102), Some(20688));
    }

    #[test]
    fn only_won_expose_battles_spawn_rewards() {
        assert!(battle_spawns_reward(BATTLE_TYPE_EXPOSE, BATTLE_RESULT_SUCCESS));
        assert!(!battle_spawns_reward(2, BATTLE_RESULT_SUCCESS)); // patrol
        assert!(!battle_spawns_reward(4, BATTLE_RESULT_SUCCESS)); // boss/dungeon
        assert!(!battle_spawns_reward(BATTLE_TYPE_EXPOSE, 2)); // dead fail
        assert!(!battle_spawns_reward(BATTLE_TYPE_EXPOSE, 4)); // force fail
    }

    #[test]
    fn spawn_matches_official_20104_fields_and_guards_duplicates() {
        let t = table();
        let mut store = fresh_store();
        let obj = spawn_official(&mut store);
        assert_eq!(obj.uniq, 1_000_000_005);
        assert_eq!(obj.cfg, 20688);
        assert_eq!(obj.status, STATUS_CAN_COLLECT);
        assert_eq!(obj.status_time, 1_797_931_046);
        assert_eq!(obj.block, 100_001_001_001);
        assert_eq!(obj.loc, [138_126, 26_263, 32_317]);
        assert_eq!(obj.from_type, COLLECTION_FROM_BATTLE);
        assert_eq!(obj.from_id, 100_100_102);
        assert_eq!(obj.from_loc, Some([138_126, 26_263, 32_317]));

        // Wire check against the official 20104 item.
        let body = collection_data_ntf_bytes(&obj);
        let f = parse_fields(&body);
        let item = field_bytes(&f, 2).expect("ntf_list");
        let it = parse_fields(item);
        assert_eq!(field_varint(&it, 1), Some(1_000_000_005));
        assert_eq!(field_varint(&it, 2), Some(20688));
        assert_eq!(field_varint(&it, 3), Some(1));
        assert_eq!(field_varint(&it, 4), Some(1_797_931_046));
        assert_eq!(field_varint(&it, 5), Some(100_001_001_001));
        assert_eq!(field_varint(&it, 8), Some(3));
        assert_eq!(field_varint(&it, 9), Some(100_100_102));
        assert!(field_bytes(&it, 7).is_some(), "rotation field 7 always sent");

        // Second spawn for the same unclaimed battle is refused.
        let dup = spawn_battle_reward(
            &mut store,
            &t,
            1_000_000_006,
            20688,
            100_100_102,
            100_001_001_001,
            [138_126, 26_263, 32_317],
            1_797_931_047,
        );
        assert!(dup.is_none());
        assert_eq!(store.objects.len(), 1);
        // Unknown cfg is refused rather than invented.
        assert!(spawn_battle_reward(&mut store, &t, 1_000_000_006, 999_999, 42, 1, [0, 0, 0], 1).is_none());
    }

    #[test]
    fn risk_recovery_matches_official_23402_math() {
        let cfg = risk_cfg();
        let mut st = RiskState::new(&cfg);
        let now = 1_797_931_054;
        assert_eq!(st.current(&cfg, now), 300);
        assert_eq!(st.full_recover_time(&cfg, now), 0);
        assert!(st.spend(&cfg, now, 10));
        assert_eq!(st.current(&cfg, now), 290);
        // Official 23402: full_recover_time 1797945454 = now + 10*1440.
        assert_eq!(st.full_recover_time(&cfg, now), 1_797_945_454);
        assert_eq!(st.current(&cfg, now + 1439), 290);
        assert_eq!(st.current(&cfg, now + 1440), 291);
        assert_eq!(st.full_recover_time(&cfg, now + 1440), 1_797_945_454);
        assert_eq!(st.current(&cfg, now + 14_400), 300);
        assert_eq!(st.current(&cfg, now + 999_999), 300, "capped at capacity");
        assert!(st.spend(&cfg, now + 14_400, 300));
        assert_eq!(st.current(&cfg, now + 14_400), 0);
        assert!(!st.spend(&cfg, now + 14_400, 1), "cannot go negative");
        assert_eq!(st.current(&cfg, now + 14_400 + 1440), 1);
    }

    #[test]
    fn claim_applies_official_cost_reward_and_frame_order() {
        let t = table();
        let rc = risk_cfg();
        let mut store = fresh_store();
        spawn_official(&mut store);
        let now = 1_797_931_054;
        let out = claim_reward(&t, &rc,
            None,
            0, // IntelCoin wallet before
            0, // total_intel_coin_earned before
            &mut store,
            1_000_000_005,
            OP_COLLECT,
            now,
        );
        let ClaimOutcome::Applied(fx) = out else {
            panic!("expected applied, got {out:?}");
        };
        assert_eq!(fx.object.status, STATUS_DESTROYED);
        assert_eq!(fx.object.status_time, now);
        assert!(fx.object.rewarded);
        assert_eq!(fx.items, vec![(ITEM_INTEL_COIN, 10_000)]);
        assert_eq!(fx.cost, Some(Cost { stamina_type: 2, amount: 10 }));
        assert_eq!(fx.intel_coin_total, Some(10_000));
        // risk 300 -> 290, exact official full_recover_time
        assert_eq!(
            fx.risk,
            Some(RiskSnapshot {
                risk_value: 290,
                risk_capacity: 300,
                full_recover_time: 1_797_945_454
            })
        );
        assert_eq!(store.risk.current(&rc, now), 290);

        assert_eq!(
            fx.pre_reply,
            vec![
                Effect::RiskValue {
                    risk_value: 290,
                    risk_capacity: 300,
                    full_recover_time: 1_797_945_454
                },
                Effect::MoneyUpdate {
                    money_type: 17,
                    amount: 10_000
                },
                Effect::AwardShow {
                    items: vec![(21100008, 10_000)],
                    show_type: 1,
                    source: 109
                },
            ]
        );
        assert_eq!(fx.post_reply, vec![Effect::IntelCoinEarned { total: 10_000 }]);

        // 23402 frame: fields 1=290, 2=1797945454, 3=300
        let (cmd, body) = encode_effect(&fx.pre_reply[0]);
        assert_eq!(cmd, 23402);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 1), Some(290));
        assert_eq!(field_varint(&f, 2), Some(1_797_945_454));
        assert_eq!(field_varint(&f, 3), Some(300));
        // 10404 frame: fields 2=17, 3=10000
        let (cmd, body) = encode_effect(&fx.pre_reply[1]);
        assert_eq!(cmd, 10404);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 2), Some(17));
        assert_eq!(field_varint(&f, 3), Some(10_000));
        // 10217 frame: item 21100008 x10000, type 1, source 109
        let (cmd, body) = encode_effect(&fx.pre_reply[2]);
        assert_eq!(cmd, 10217);
        let f = parse_fields(&body);
        let item = parse_fields(field_bytes(&f, 1).unwrap());
        assert_eq!(field_varint(&item, 1), Some(21100008));
        assert_eq!(field_varint(&item, 2), Some(10_000));
        assert_eq!(field_varint(&f, 2), Some(1));
        assert_eq!(field_varint(&f, 3), Some(109));
        // 23409 frame: field 1=10000
        let (cmd, body) = encode_effect(&fx.post_reply[0]);
        assert_eq!(cmd, 23409);
        assert_eq!(field_varint(&parse_fields(&body), 1), Some(10_000));
        // 20103 reply carries status 3 and from_type 3
        let reply = collection_operate_reply_bytes(&fx.object);
        let f = parse_fields(&reply);
        let it = parse_fields(field_bytes(&f, 2).unwrap());
        assert_eq!(field_varint(&it, 3), Some(3));
        assert_eq!(field_varint(&it, 8), Some(3));
        assert_eq!(field_varint(&it, 9), Some(100_100_102));
    }

    #[test]
    fn repeated_claim_is_idempotent_and_never_double_pays() {
        let t = table();
        let rc = risk_cfg();
        let mut store = fresh_store();
        spawn_official(&mut store);
        let now = 1_797_931_054;
        assert!(matches!(
            claim_reward(&t, &rc, None, 0, 0, &mut store, 1_000_000_005, OP_COLLECT, now),
            ClaimOutcome::Applied(_)
        ));
        let out = claim_reward(&t, &rc,
            None,
            10_000,
            10_000,
            &mut store,
            1_000_000_005,
            OP_COLLECT,
            now + 5,
        );
        match out {
            ClaimOutcome::Rejected(ClaimRejection::AlreadyCompleted(o)) => {
                assert_eq!(o.status, STATUS_DESTROYED);
                assert_eq!(o.status_time, now);
            }
            other => panic!("expected AlreadyCompleted, got {other:?}"),
        }
        // No second charge: still 290 at `now` (not 280).
        assert_eq!(store.risk.current(&rc, now), 290);
        assert_eq!(store.objects.len(), 1);
    }

    #[test]
    fn insufficient_risk_rejects_without_charge_or_completion() {
        let t = table();
        let rc = risk_cfg();
        let mut store = fresh_store();
        spawn_official(&mut store);
        store.risk.value = 5;
        store.risk.updated_at = 1_000;
        let now = 1_000;
        let out = claim_reward(&t, &rc, None, 0, 0, &mut store, 1_000_000_005, OP_COLLECT, now);
        assert_eq!(
            out,
            ClaimOutcome::Rejected(ClaimRejection::InsufficientRisk { needed: 10, available: 5 })
        );
        assert_eq!(store.objects[0].status, STATUS_CAN_COLLECT);
        assert!(!store.objects[0].rewarded);
        assert_eq!(store.risk.current(&rc, now), 5);
    }

    #[test]
    fn destroy_op_completes_without_cost_or_reward() {
        let t = table();
        let rc = risk_cfg();
        let mut store = fresh_store();
        spawn_official(&mut store);
        let out = claim_reward(&t, &rc, None, 0, 0, &mut store, 1_000_000_005, OP_DESTROY, 2_000);
        let ClaimOutcome::Applied(fx) = out else { panic!("expected applied") };
        assert_eq!(fx.object.status, STATUS_DESTROYED);
        assert_eq!(fx.object.status_time, 2_000);
        assert!(fx.items.is_empty());
        assert!(fx.pre_reply.is_empty() && fx.post_reply.is_empty());
        assert_eq!(fx.cost, None);
        assert_eq!(store.risk.current(&rc, 2_000), 300, "risk untouched");
    }

    #[test]
    fn generic_cost_and_reward_are_config_driven_not_monster_specific() {
        // Crafted non-IntelCenter chest: StaminaType 1 (Vitality) cost 30,
        // drop 320011 is show-only (no fixed items) and a persistent object
        // (AutoDestroy=false) must finish at status 2 (ECS_COLLECTED).
        let t = table();
        let c = t.cfg.get(&20601).expect("cfg 20601");
        assert_eq!(c.stamina_type, STAMINA_COMMON);
        assert_eq!(c.stamina_cost, 30);
        assert!(c.auto_destroy);
        let mut store = fresh_store();
        let obj = spawn_battle_reward(&mut store, &t, 1_000_000_100, 20601, 555, 100_001_001_002, [1, 2, 3], 10).unwrap();
        assert_eq!(obj.from_type, COLLECTION_FROM_BATTLE);
        let rc = risk_cfg();
        let mut vitality = 100u32;
        let out = claim_reward(&t, &rc, Some(&mut vitality), 77, 3, &mut store, 1_000_000_100, OP_COLLECT, 20);
        let ClaimOutcome::Applied(fx) = out else { panic!("expected applied") };
        assert_eq!(fx.object.status, STATUS_DESTROYED);
        assert_eq!(vitality, 70);
        assert_eq!(fx.cost, Some(Cost { stamina_type: 1, amount: 30 }));
        assert_eq!(fx.risk, None, "no intel risk for stamina type 1");
        assert_eq!(fx.items, Vec::new(), "320011 is show-only");
        assert!(fx.post_reply.is_empty());
        assert!(fx.pre_reply.iter().all(|e| !matches!(e, Effect::RiskValue { .. })));

        // Insufficient Vitality fails cleanly.
        let mut store2 = fresh_store();
        spawn_battle_reward(&mut store2, &t, 1_000_000_101, 20601, 556, 100_001_001_002, [1, 2, 3], 10).unwrap();
        let mut v2 = 10u32;
        let out = claim_reward(&t, &rc, Some(&mut v2), 0, 0, &mut store2, 1_000_000_101, OP_COLLECT, 20);
        assert_eq!(
            out,
            ClaimOutcome::Rejected(ClaimRejection::InsufficientVitality { needed: 30, available: 10 })
        );
        assert_eq!(v2, 10);
        assert_eq!(store2.objects[0].status, STATUS_CAN_COLLECT);

        // Non-intel fixed item: AwardShow only, no MoneyUpdate / IntelCoinEarned.
        let mut custom = RewardTable::default();
        custom.cfg.insert(
            9,
            CollectionCfg {
                id: 9,
                collection_type: 1,
                uuid: 1,
                drop_ids: vec![77],
                stamina_type: STAMINA_INTEL_CENTER,
                stamina_cost: 5,
                auto_destroy: false,
                ..Default::default()
            },
        );
        custom.drops.insert(77, vec![(1, 120)]);
        let mut store3 = fresh_store();
        spawn_battle_reward(&mut store3, &custom, 1_000_000_200, 9, 900, 5, [0, 0, 0], 10).unwrap();
        let out = claim_reward(&custom, &rc, None, 0, 0, &mut store3, 1_000_000_200, OP_COLLECT, 30);
        let ClaimOutcome::Applied(fx) = out else { panic!("expected applied") };
        assert_eq!(fx.object.status, STATUS_COLLECTED, "persistent object stays at 2");
        assert_eq!(fx.items, vec![(1, 120)]);
        assert_eq!(fx.pre_reply.len(), 2, "risk ntf + award show");
        assert!(matches!(fx.pre_reply[1], Effect::AwardShow { .. }));
        assert!(fx.post_reply.is_empty());
        assert_eq!(store3.risk.current(&rc, 30), 295);
    }

    #[test]
    fn risk_and_center_info_frames_match_official_shapes() {
        let snap = RiskSnapshot {
            risk_value: 300,
            risk_capacity: 300,
            full_recover_time: 0,
        };
        let body = intel_risk_rsp_bytes(&snap);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 2), Some(300));
        assert_eq!(field_varint(&f, 4), Some(300));
        assert!(field_varint(&f, 3).is_none(), "full_recover_time omitted when full");

        let partial = RiskSnapshot {
            risk_value: 290,
            risk_capacity: 300,
            full_recover_time: 1_797_945_454,
        };
        let body = intel_risk_rsp_bytes(&partial);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 3), Some(1_797_945_454));

        let body = intel_center_info_bytes(1, 0);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 2), Some(1));
        assert!(field_varint(&f, 4).is_none(), "total omitted when zero");
        let body = intel_center_info_bytes(1, 10_000);
        let f = parse_fields(&body);
        assert_eq!(field_varint(&f, 4), Some(10_000));
    }

    #[test]
    fn store_roundtrip_persists_risk_and_objects() {
        let t = table();
        let rc = risk_cfg();
        let dir = std::env::temp_dir().join(format!("tinsley_enc_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let acct = "unit-test-enc";
        let mut store = fresh_store();
        spawn_official(&mut store);
        store.risk.spend(&rc, 1_797_931_054, 10);
        save_store(&dir, acct, &store);
        let loaded = load_store(&dir, acct);
        assert_eq!(loaded.objects.len(), 1);
        assert_eq!(loaded.objects[0].uniq, 1_000_000_005);
        assert_eq!(loaded.objects[0].from_type, COLLECTION_FROM_BATTLE);
        assert_eq!(loaded.risk.current(&rc, 1_797_931_054), 290);
        assert_eq!(loaded.active_battle_reward(100_100_102).map(|o| o.uniq), Some(1_000_000_005));
        // Completing removes it from the active set.
        let _ = claim_reward(&t, &rc, None, 0, 0, &mut store, 1_000_000_005, OP_COLLECT, 1_797_931_054);
        assert!(store.active_battle_reward(100_100_102).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn encounter_rewards_json_loads_only_confirmed_mapping() {
        let map = BattleRewardMap::load(&data_dir());
        assert_eq!(
            map.reward_cfg(OFFICIAL_OBSERVED_BATTLE_REWARD.0),
            Some(OFFICIAL_OBSERVED_BATTLE_REWARD.1)
        );
        assert_eq!(map.battle_to_cfg.len(), 1, "no unconfirmed battle rows");
        // Other battle field ids stay evidence-blocked.
        assert_eq!(map.reward_cfg(100_100_101), None);
        assert_eq!(map.reward_cfg(0), None);
    }

    #[test]
    fn mapped_battle_falls_back_to_tracked_embedded_config() {
        // The runtime `data/` tree is gitignored; the confirmed mapping must
        // still be available from the tracked embedded asset.
        let dir = std::env::temp_dir().join(format!("tinsley_enc_map_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let map = BattleRewardMap::load(&dir);
        assert_eq!(
            map.reward_cfg(OFFICIAL_OBSERVED_BATTLE_REWARD.0),
            Some(OFFICIAL_OBSERVED_BATTLE_REWARD.1),
            "embedded tracked mapping resolves without data/encounter_rewards.json"
        );
        assert_eq!(map.reward_cfg(100_100_101), None);
        assert_eq!(map.battle_to_cfg.len(), 1);

        // Runtime entries overlay the embedded baseline; malformed file
        // cannot remove the confirmed mapping.
        std::fs::write(
            dir.join("encounter_rewards.json"),
            br#"{"battle_to_cfg":{"123456":20601}}"#,
        )
        .unwrap();
        let overlaid = BattleRewardMap::load(&dir);
        assert_eq!(overlaid.reward_cfg(100_100_102), Some(20688));
        assert_eq!(overlaid.reward_cfg(123_456), Some(20601));
        std::fs::write(dir.join("encounter_rewards.json"), b"{not json").unwrap();
        let bad = BattleRewardMap::load(&dir);
        assert_eq!(bad.reward_cfg(100_100_102), Some(20688));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_object_is_rejected_without_mutation() {
        let t = table();
        let rc = risk_cfg();
        let mut store = fresh_store();
        let before = store.clone();
        let out = claim_reward(
            &t,
            &rc,
            None,
            0,
            0,
            &mut store,
            42,
            OP_COLLECT,
            1_797_931_054,
        );
        assert_eq!(out, ClaimOutcome::Rejected(ClaimRejection::UnknownObject));
        assert_eq!(store.risk, before.risk);
        assert!(store.objects.is_empty());
        // Invalid op on a real object is rejected without charge/completion.
        spawn_official(&mut store);
        let out = claim_reward(
            &t,
            &rc,
            None,
            0,
            0,
            &mut store,
            1_000_000_005,
            99,
            1_797_931_054,
        );
        assert_eq!(out, ClaimOutcome::Rejected(ClaimRejection::InvalidOp(99)));
        assert_eq!(store.objects[0].status, STATUS_CAN_COLLECT);
        assert_eq!(store.risk.current(&rc, 1_797_931_054), 300);
    }

    #[test]
    fn relog_roundtrip_preserves_claim_state_risk_and_idempotency() {
        let t = table();
        let rc = risk_cfg();
        let dir = std::env::temp_dir().join(format!("tinsley_enc_relog_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let acct = "unit-test-relog";

        // First session: allocate + spawn + persist the unclaimed object.
        let mut store = load_store(&dir, acct);
        let uniq = store.allocate_uniq();
        assert_eq!(uniq, ENCOUNTER_UNIQ_BASE);
        spawn_battle_reward(
            &mut store,
            &t,
            uniq,
            20688,
            100_100_102,
            100_001_001_001,
            [138_126, 26_263, 32_317],
            1_797_931_046,
        )
        .expect("spawn");
        save_store(&dir, acct, &store);

        // Relog: active object and full risk are restored; 20101 list includes it.
        let mut reloaded = load_store(&dir, acct);
        assert_eq!(reloaded.objects.len(), 1);
        assert_eq!(reloaded.objects[0].uniq, uniq);
        assert_eq!(reloaded.objects[0].from_type, COLLECTION_FROM_BATTLE);
        assert_eq!(reloaded.risk.current(&rc, 1_797_931_054), 300);
        assert_eq!(reloaded.active_battle_reward(100_100_102).map(|o| o.uniq), Some(uniq));
        let items = active_list_item_bytes(&reloaded, &[100_001_001_001], false);
        assert_eq!(items.len(), 1);
        assert_eq!(field_varint(&parse_fields(&items[0]), 8), Some(3));
        assert!(active_list_item_bytes(&reloaded, &[100_001_001_001], true).is_empty());
        assert!(active_list_item_bytes(&reloaded, &[999], false).is_empty());

        // Claim in the reloaded session; save; new id does not reuse uniq.
        let now = 1_797_931_054;
        let out = claim_reward(&t, &rc, None, 0, 0, &mut reloaded, uniq, OP_COLLECT, now);
        let ClaimOutcome::Applied(fx) = out else {
            panic!("expected applied, got {out:?}");
        };
        assert_eq!(fx.object.status, STATUS_DESTROYED);
        save_store(&dir, acct, &reloaded);
        let next_uniq = reloaded.allocate_uniq();
        assert_eq!(next_uniq, uniq + 1);

        // Third session: completed object persists, risk stays spent, no re-pay.
        let mut again = load_store(&dir, acct);
        assert_eq!(again.objects.len(), 1);
        assert_eq!(again.objects[0].status, STATUS_DESTROYED);
        assert!(again.objects[0].rewarded);
        assert_eq!(again.risk.current(&rc, now), 290);
        assert_eq!(again.risk.full_recover_time(&rc, now), 1_797_945_454);
        assert!(again.active_battle_reward(100_100_102).is_none());
        assert!(active_list_item_bytes(&again, &[], false).is_empty());
        let dup = claim_reward(&t, &rc, None, 10_000, 10_000, &mut again, uniq, OP_COLLECT, now + 1);
        assert!(matches!(
            dup,
            ClaimOutcome::Rejected(ClaimRejection::AlreadyCompleted(_))
        ));
        assert_eq!(again.risk.current(&rc, now), 290);
        // Replaying the same battle after completion allocates a new uniq
        // (repeatable encounter); an unclaimed duplicate is still refused.
        let new_uniq = again.allocate_uniq();
        assert!(new_uniq > uniq);
        assert!(spawn_battle_reward(
            &mut again,
            &t,
            new_uniq,
            20688,
            100_100_102,
            100_001_001_001,
            [138_126, 26_263, 32_317],
            now + 2,
        )
        .is_some());
        assert!(spawn_battle_reward(
            &mut again,
            &t,
            new_uniq + 1,
            20688,
            100_100_102,
            100_001_001_001,
            [138_126, 26_263, 32_317],
            now + 3,
        )
        .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claim_wire_sequence_matches_official_order() {
        let t = table();
        let rc = risk_cfg();
        let mut store = fresh_store();
        spawn_official(&mut store);
        let out = claim_reward(&t, &rc, None, 0, 0, &mut store, 1_000_000_005, OP_COLLECT, 1_797_931_054);
        let ClaimOutcome::Applied(fx) = out else {
            panic!("expected applied, got {out:?}");
        };
        let mut cmds: Vec<u32> = fx.pre_reply.iter().map(|e| encode_effect(e).0).collect();
        // 20103 reply sits between pre_reply and post_reply: official t=1433153
        // order is 23402, 10404, 10217, 20802, 20103, 23409.
        cmds.push(CMD_SC_COLLECTION_OPERATE);
        cmds.extend(fx.post_reply.iter().map(|e| encode_effect(e).0));
        assert_eq!(cmds, vec![23402, 10404, 10217, 20103, 23409]);
    }

    fn bundle_fixture(tag: &str) -> (PathBuf, String, EncounterStore, crate::progression::State, Vec<(u32, u32)>, Vec<u32>) {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_enc_bundle_{}_{}_{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let acct = format!("u_bundle_{tag}");
        let mut store = fresh_store();
        spawn_official(&mut store);
        save_store_checked(&dir, &acct, &store).unwrap();
        let state = crate::progression::State::default();
        state.save(&dir, &acct).unwrap();
        let items: Vec<(u32, u32)> = Vec::new();
        crate::progression::save_bag(&dir, &acct, &items).unwrap();
        let roster = vec![1001u32];
        crate::progression::save_roster_file(&dir, &acct, &roster).unwrap();
        (dir, acct, store, state, items, roster)
    }

    fn candidate_claim(
        store: &EncounterStore,
        state: &crate::progression::State,
    ) -> (EncounterStore, crate::progression::State) {
        let t = table();
        let rc = risk_cfg();
        let now = 1_797_931_054;
        let mut candidate_store = store.clone();
        let out = claim_reward(
            &t,
            &rc,
            None,
            0,
            0,
            &mut candidate_store,
            1_000_000_005,
            OP_COLLECT,
            now,
        );
        assert!(matches!(out, ClaimOutcome::Applied(_)), "candidate claim applied");
        let mut candidate_state = state.clone();
        candidate_state.add_money(MONEY_TYPE_INTEL_COIN, 10_000);
        candidate_state.intel.total_coin_earned = 10_000;
        (candidate_store, candidate_state)
    }

    fn file_name_of(path: &Path) -> String {
        path.file_name()
            .and_then(|n| n.to_str())
            .expect("file name")
            .to_string()
    }

    #[test]
    fn claim_bundle_write_failures_roll_back_every_target_and_allow_retry() {
        use crate::progression::BundleFault;
        let (dir, acct, store, state, items, roster) = bundle_fixture("write_fail");
        let (candidate_store, candidate_state) = candidate_claim(&store, &state);
        let state_path = crate::progression::state_file(&dir, &acct);
        let bag_path = dir.join(crate::progress::Progress::file_for(&acct));
        let roster_path = crate::progression::roster_file(&dir, &acct);
        let enc_path = store_path(&dir, &acct);
        let baseline_state = std::fs::read(&state_path).unwrap();
        let baseline_bag = std::fs::read(&bag_path).unwrap();
        let baseline_roster = std::fs::read(&roster_path).unwrap();
        let baseline_enc = std::fs::read(&enc_path).unwrap();

        let targets = [
            file_name_of(&state_path),
            file_name_of(&bag_path),
            file_name_of(&roster_path),
            file_name_of(&enc_path),
        ];
        for fail_name in targets {
            let target = fail_name.clone();
            crate::progression::set_bundle_test_hook(Some(Box::new(move |point| {
                if point == format!("file:{target}") {
                    Some(BundleFault::Fail)
                } else {
                    None
                }
            })));
            let res = commit_claim_persisted(
                &dir,
                &acct,
                &candidate_store,
                &candidate_state,
                &items,
                &roster,
            );
            crate::progression::set_bundle_test_hook(None);
            assert!(res.is_err(), "write failure for {fail_name} must return Err");
            assert!(
                !crate::progression::bundle_journal_path(&dir, &acct).exists(),
                "ordinary failure removes journal"
            );
            assert_eq!(std::fs::read(&state_path).unwrap(), baseline_state, "state restored after {fail_name}");
            assert_eq!(std::fs::read(&bag_path).unwrap(), baseline_bag, "bag restored after {fail_name}");
            assert_eq!(std::fs::read(&roster_path).unwrap(), baseline_roster, "roster restored after {fail_name}");
            assert_eq!(std::fs::read(&enc_path).unwrap(), baseline_enc, "encounter marker restored after {fail_name}");
            let still = load_store(&dir, &acct);
            assert_eq!(still.objects[0].status, STATUS_CAN_COLLECT);
            assert!(!still.objects[0].rewarded);
        }

        // Retry after the failures succeeds atomically and applies both the
        // completion marker and gameplay effects.
        commit_claim_persisted(
            &dir,
            &acct,
            &candidate_store,
            &candidate_state,
            &items,
            &roster,
        )
        .expect("retry commits");
        assert!(!crate::progression::bundle_journal_path(&dir, &acct).exists());
        let now = 1_797_931_054;
        let loaded = load_store(&dir, &acct);
        assert_eq!(loaded.objects[0].status, STATUS_DESTROYED);
        assert!(loaded.objects[0].rewarded);
        assert_eq!(loaded.risk.current(&risk_cfg(), now), 290);
        let loaded_state = crate::progression::State::load(&dir, &acct).expect("state loads");
        assert_eq!(loaded_state.wallet(MONEY_TYPE_INTEL_COIN), 10_000);
        assert_eq!(loaded_state.intel.total_coin_earned, 10_000);

        // Duplicate prevention survives reload: no second completion/charge.
        let mut again = loaded.clone();
        let dup = claim_reward(
            &table(),
            &risk_cfg(),
            None,
            10_000,
            10_000,
            &mut again,
            1_000_000_005,
            OP_COLLECT,
            now + 1,
        );
        assert!(matches!(
            dup,
            ClaimOutcome::Rejected(ClaimRejection::AlreadyCompleted(_))
        ));
        assert_eq!(again.risk.current(&risk_cfg(), now), 290);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claim_bundle_crash_recovers_on_reload_without_duplicate_pay() {
        use crate::progression::BundleFault;
        for (tag, point_kind) in [
            ("crash_after_journal", "after_journal"),
            ("crash_after_state", "after_file:state"),
        ] {
            let (dir, acct, store, state, items, roster) = bundle_fixture(tag);
            let (candidate_store, candidate_state) = candidate_claim(&store, &state);
            let state_name = file_name_of(&crate::progression::state_file(&dir, &acct));
            let enc_path = store_path(&dir, &acct);
            let baseline_enc = std::fs::read(&enc_path).unwrap();
            let point = if point_kind.ends_with(":state") {
                format!("after_file:{state_name}")
            } else {
                point_kind.to_string()
            };
            let target_point = point.clone();
            crate::progression::set_bundle_test_hook(Some(Box::new(move |p| {
                if p == target_point {
                    Some(BundleFault::Crash)
                } else {
                    None
                }
            })));
            let res = commit_claim_persisted(
                &dir,
                &acct,
                &candidate_store,
                &candidate_state,
                &items,
                &roster,
            );
            crate::progression::set_bundle_test_hook(None);
            assert!(res.is_err(), "simulated crash returns Err for {tag}");
            assert!(
                crate::progression::bundle_journal_path(&dir, &acct).exists(),
                "journal survives simulated crash for {tag}"
            );
            if point_kind == "after_journal" {
                assert_eq!(std::fs::read(&enc_path).unwrap(), baseline_enc);
            }

            // Reload recovery completes the whole transaction before reading.
            let reloaded = load_store(&dir, &acct);
            assert!(
                !crate::progression::bundle_journal_path(&dir, &acct).exists(),
                "reload recovery removes journal for {tag}"
            );
            assert_eq!(reloaded.objects[0].status, STATUS_DESTROYED);
            assert!(reloaded.objects[0].rewarded);
            let now = 1_797_931_054;
            assert_eq!(reloaded.risk.current(&risk_cfg(), now), 290);
            let reloaded_state =
                crate::progression::State::load(&dir, &acct).expect("state recovered");
            assert_eq!(reloaded_state.wallet(MONEY_TYPE_INTEL_COIN), 10_000);
            assert_eq!(reloaded_state.intel.total_coin_earned, 10_000);

            // Replaying the claim after recovery is rejected (no double pay).
            let mut again = reloaded.clone();
            let dup = claim_reward(
                &table(),
                &risk_cfg(),
                None,
                10_000,
                10_000,
                &mut again,
                1_000_000_005,
                OP_COLLECT,
                now + 1,
            );
            assert!(matches!(
                dup,
                ClaimOutcome::Rejected(ClaimRejection::AlreadyCompleted(_))
            ));
            assert_eq!(again.risk.current(&risk_cfg(), now), 290);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

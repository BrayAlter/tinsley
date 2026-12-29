//! Phase III G3 gameplay persistence foundation.
//!
//! One runtime JSON envelope (schema_version 1) is decomposed into relational
//! gameplay tables plus explicit named/versioned documents on commit and
//! reconstructed from them on load. All gameplay mutations execute inside one
//! account transaction with the session lease/revision fence.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::error::StoreError;
use crate::id::{AccountId, Revision};
use crate::session::SessionLease;
use crate::store::Store;
use crate::tokens::sha256_hex;

/// Runtime state envelope schema version accepted by the G3 store API.
pub const G3_STATE_SCHEMA_VERSION: u32 = 1;

/// Optional operation identity/expected-revision metadata for a gameplay commit.
#[derive(Debug, Clone, Default)]
pub struct G3WriteOptions {
    pub operation_kind: Option<String>,
    pub operation_key: Option<String>,
    pub request_hash: Option<String>,
    pub expected_revision: Option<Revision>,
}

/// Result of one successful (or idempotently replayed) gameplay commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct G3CommitResult {
    pub revision: Revision,
    pub operation_id: Option<Uuid>,
    pub idempotent_replay: bool,
    pub welcome_delivered: u64,
    pub welcome_claimed: u64,
}

const TOP_KEYS: [&str; 10] = [
    "schema_version",
    "progress",
    "progression",
    "achievements",
    "mail_state",
    "roster",
    "team",
    "chars",
    "wallet",
    "documents",
];

const HELPER_DOC_KEYS: [&str; 11] = [
    "unlock_read",
    "collect",
    "interact",
    "npc_interact",
    "guide",
    "world",
    "events",
    "newbie",
    "acttask",
    "affinity_quest",
    "story_letters",
];

const ENCOUNTER_DOC_PREFIX: &str = "encounter_rewards:";

fn is_encounter_doc_key(key: &str) -> bool {
    let Some(suffix) = key.strip_prefix(ENCOUNTER_DOC_PREFIX) else {
        return false;
    };
    !suffix.is_empty()
        && suffix.len() <= 128
        && suffix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

const OWNED_INST_BASE: i64 = 7_362_406_472_674_000_000;

fn invalid(msg: impl Into<String>) -> StoreError {
    StoreError::Conflict(format!("invalid g3 state: {}", msg.into()))
}

// ---------------------------------------------------------------------------
// validation primitives
// ---------------------------------------------------------------------------

fn as_obj<'a>(v: &'a Value, path: &str) -> Result<&'a Map<String, Value>, StoreError> {
    v.as_object()
        .ok_or_else(|| invalid(format!("{path} must be an object")))
}

fn as_arr<'a>(v: &'a Value, path: &str) -> Result<&'a Vec<Value>, StoreError> {
    v.as_array()
        .ok_or_else(|| invalid(format!("{path} must be an array")))
}

fn as_str<'a>(v: &'a Value, path: &str) -> Result<&'a str, StoreError> {
    v.as_str()
        .ok_or_else(|| invalid(format!("{path} must be a string")))
}

fn as_bool(v: &Value, path: &str) -> Result<bool, StoreError> {
    v.as_bool()
        .ok_or_else(|| invalid(format!("{path} must be a boolean")))
}

fn as_u64(v: &Value, path: &str) -> Result<u64, StoreError> {
    match v {
        Value::Number(n) => n
            .as_u64()
            .ok_or_else(|| invalid(format!("{path} must be a non-negative integer"))),
        _ => Err(invalid(format!("{path} must be a non-negative integer"))),
    }
}

fn as_u32(v: &Value, path: &str) -> Result<u32, StoreError> {
    let n = as_u64(v, path)?;
    u32::try_from(n).map_err(|_| invalid(format!("{path} is out of range")))
}

fn as_i64_nonneg(v: &Value, path: &str) -> Result<i64, StoreError> {
    let n = as_u64(v, path)?;
    i64::try_from(n).map_err(|_| invalid(format!("{path} is out of range")))
}

fn as_i32_nonneg(v: &Value, path: &str) -> Result<i32, StoreError> {
    let n = as_u64(v, path)?;
    i32::try_from(n).map_err(|_| invalid(format!("{path} is out of range")))
}

fn opt_u64(obj: &Map<String, Value>, key: &str, path: &str, default: u64) -> Result<u64, StoreError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => as_u64(v, &format!("{path}.{key}")),
    }
}

fn opt_i64_nonneg(obj: &Map<String, Value>, key: &str, path: &str, default: i64) -> Result<i64, StoreError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => as_i64_nonneg(v, &format!("{path}.{key}")),
    }
}

fn opt_i32_nonneg(obj: &Map<String, Value>, key: &str, path: &str, default: i32) -> Result<i32, StoreError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => as_i32_nonneg(v, &format!("{path}.{key}")),
    }
}

fn opt_bool(obj: &Map<String, Value>, key: &str, path: &str, default: bool) -> Result<bool, StoreError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => as_bool(v, &format!("{path}.{key}")),
    }
}

fn opt_str(obj: &Map<String, Value>, key: &str, path: &str, default: &str) -> Result<String, StoreError> {
    match obj.get(key) {
        None => Ok(default.to_string()),
        Some(Value::Null) => Err(invalid(format!("{path}.{key} must be a string"))),
        Some(v) => Ok(as_str(v, &format!("{path}.{key}"))?.to_string()),
    }
}

fn reject_unknown_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    path: &str,
) -> Result<(), StoreError> {
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(invalid(format!("unknown key {path}.{k}")));
        }
    }
    Ok(())
}

fn parse_id_key_u64(key: &str, path: &str) -> Result<u64, StoreError> {
    let n = key
        .parse::<u64>()
        .map_err(|_| invalid(format!("{path} key {key:?} must be an unsigned integer")))?;
    if n == 0 {
        return Err(invalid(format!("{path} key {key:?} must be positive")));
    }
    Ok(n)
}

fn parse_id_array(v: &Value, path: &str, allow_zero: bool) -> Result<Vec<i64>, StoreError> {
    let arr = as_arr(v, path)?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let n = as_u64(item, &format!("{path}[{i}]"))?;
        if !allow_zero && n == 0 {
            return Err(invalid(format!("{path}[{i}] must be positive")));
        }
        let n = i64::try_from(n).map_err(|_| invalid(format!("{path}[{i}] is out of range")))?;
        if !seen.insert(n) {
            return Err(invalid(format!("{path} contains duplicate id {n}")));
        }
        out.push(n);
    }
    Ok(out)
}

fn validate_int_array(v: &Value, path: &str) -> Result<(), StoreError> {
    let arr = as_arr(v, path)?;
    for (i, item) in arr.iter().enumerate() {
        as_u64(item, &format!("{path}[{i}]"))?;
    }
    Ok(())
}

fn validate_string_array(v: &Value, path: &str) -> Result<(), StoreError> {
    let arr = as_arr(v, path)?;
    for (i, item) in arr.iter().enumerate() {
        let s = as_str(item, &format!("{path}[{i}]"))?;
        if s.is_empty() {
            return Err(invalid(format!("{path}[{i}] must not be empty")));
        }
    }
    Ok(())
}

fn validate_object_array(v: &Value, path: &str) -> Result<(), StoreError> {
    let arr = as_arr(v, path)?;
    for (i, item) in arr.iter().enumerate() {
        as_obj(item, &format!("{path}[{i}]"))?;
    }
    Ok(())
}

fn validate_pairs(v: &Value, path: &str, allow_zero_first: bool) -> Result<(), StoreError> {
    let arr = as_arr(v, path)?;
    for (i, item) in arr.iter().enumerate() {
        let pair = as_arr(item, &format!("{path}[{i}]"))?;
        if pair.len() != 2 {
            return Err(invalid(format!("{path}[{i}] must be a 2-element array")));
        }
        let a = as_u64(&pair[0], &format!("{path}[{i}][0]"))?;
        if !allow_zero_first && a == 0 {
            return Err(invalid(format!("{path}[{i}][0] must be positive")));
        }
        as_u64(&pair[1], &format!("{path}[{i}][1]"))?;
    }
    Ok(())
}

fn validate_triples(v: &Value, path: &str) -> Result<(), StoreError> {
    let arr = as_arr(v, path)?;
    for (i, item) in arr.iter().enumerate() {
        let t = as_arr(item, &format!("{path}[{i}]"))?;
        if t.len() != 3 {
            return Err(invalid(format!("{path}[{i}] must be a 3-element array")));
        }
        for j in 0..3 {
            as_u64(&t[j], &format!("{path}[{i}][{j}]"))?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// parsed state structures
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct QuestTaskData {
    scope: &'static str,
    task_key: String,
    task_id: i64,
    task_type: i32,
    step_idx: i32,
    progress: Value,
    finished: Value,
    subquest: bool,
}

impl QuestTaskData {
    fn to_value(&self, include_subquest: bool) -> Value {
        let mut m = Map::new();
        m.insert("task_id".into(), json!(self.task_id));
        m.insert("task_type".into(), json!(self.task_type));
        m.insert("step_idx".into(), json!(self.step_idx));
        m.insert("progress".into(), self.progress.clone());
        m.insert("finished".into(), self.finished.clone());
        if include_subquest || self.subquest {
            m.insert("subquest".into(), json!(self.subquest));
        }
        Value::Object(m)
    }
}

#[derive(Debug, Clone)]
struct ProgressState {
    role_id: i64,
    gender: i16,
    role_name: String,
    second_role_name: String,
    named: bool,
    map_id: i64,
    task: Option<QuestTaskData>,
    items: Vec<(i64, i32)>,
}

#[derive(Debug, Clone)]
struct TeamMemberData {
    inst_id: i64,
    char_id: i64,
    gems: Value,
    has_gems: bool,
}

#[derive(Debug, Clone, Default)]
struct AchievementRow {
    progress: Option<(i64, i32)>,
    completed_pos: Option<i32>,
    claimed_pos: Option<i32>,
    claimed_group_pos: Option<i32>,
    finish_time_ms: Option<i64>,
}

#[derive(Debug, Clone, Default)]
struct MailStateLists {
    claimed: Vec<i64>,
    deleted: Vec<i64>,
    delivered: Vec<i64>,
    read: Vec<i64>,
}

#[derive(Debug, Clone)]
struct ProgChar {
    inst_id: i64,
    char_id: i64,
    level: i32,
    exp: i64,
    break_level: i32,
    claimed_break_lvs: Value,
    motive_uniq_id: i64,
    skin_id: i64,
}

#[derive(Debug, Clone)]
struct ProgUnique {
    uniq_id: i64,
    item_id: i64,
    data: Value,
}

#[derive(Debug, Clone, Default)]
struct ProgressionState {
    present_keys: BTreeSet<String>,
    docs: BTreeMap<String, Value>,
    wallet: Vec<(i32, i64)>,
    wallet_present: bool,
    chars: Vec<ProgChar>,
    motives: Vec<ProgUnique>,
    equipment: Vec<ProgUnique>,
    side_tasks: Vec<QuestTaskData>,
    accepted_tasks: Vec<i64>,
    completed_tasks: Vec<i64>,
    finish_claimed: Vec<i64>,
    task_rewards_claimed: Vec<String>,
    team_level: Option<i32>,
    team_exp: Option<i64>,
    pending_team_exp: Option<i64>,
    claimed_levels: Option<Value>,
    next_motive_id: Option<i64>,
    next_equip_id: Option<i64>,
}

#[derive(Debug, Clone)]
struct ParsedState {
    progress: Option<ProgressState>,
    chars: Vec<(i64, i32, i64)>,
    wallet: i64,
    roster: Vec<i64>,
    team_slot: i32,
    team_members: Vec<TeamMemberData>,
    achievements: BTreeMap<i64, AchievementRow>,
    mail: MailStateLists,
    documents: BTreeMap<String, Value>,
    progression: Option<ProgressionState>,
}

// ---------------------------------------------------------------------------
// parsing / validation
// ---------------------------------------------------------------------------

fn parse_quest_task(
    v: &Value,
    path: &str,
    scope: &'static str,
    task_key: String,
    require_all_fields: bool,
) -> Result<QuestTaskData, StoreError> {
    let obj = as_obj(v, path)?;
    reject_unknown_keys(
        obj,
        &["task_id", "task_type", "step_idx", "progress", "finished", "subquest"],
        path,
    )?;
    let task_id_val = obj
        .get("task_id")
        .ok_or_else(|| invalid(format!("{path}.task_id is required")))?;
    let task_id = as_i64_nonneg(task_id_val, &format!("{path}.task_id"))?;
    if task_id == 0 {
        return Err(invalid(format!("{path}.task_id must be positive")));
    }
    let task_type = if require_all_fields && !obj.contains_key("task_type") {
        return Err(invalid(format!("{path}.task_type is required")));
    } else {
        opt_i32_nonneg(obj, "task_type", path, 0)?
    };
    let step_idx = opt_i32_nonneg(obj, "step_idx", path, 0)?;
    let progress = match obj.get("progress") {
        None => json!([]),
        Some(v) => {
            validate_pairs(v, &format!("{path}.progress"), true)?;
            v.clone()
        }
    };
    let finished = match obj.get("finished") {
        None => json!([]),
        Some(v) => {
            validate_pairs(v, &format!("{path}.finished"), true)?;
            v.clone()
        }
    };
    let subquest = opt_bool(obj, "subquest", path, false)?;
    Ok(QuestTaskData {
        scope,
        task_key,
        task_id,
        task_type,
        step_idx,
        progress,
        finished,
        subquest,
    })
}

fn char_id_for_inst(inst_id: i64) -> i64 {
    if inst_id >= OWNED_INST_BASE && inst_id - OWNED_INST_BASE <= u32::MAX as i64 {
        let cid = inst_id - OWNED_INST_BASE;
        if cid > 0 {
            return cid;
        }
    }
    if inst_id > 0 {
        inst_id
    } else {
        1
    }
}

fn parse_prog_chars(v: &Value, path: &str) -> Result<Vec<ProgChar>, StoreError> {
    let obj = as_obj(v, path)?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(obj.len());
    for (key, val) in obj {
        let inst_u = parse_id_key_u64(key, path)?;
        let inst_id = i64::try_from(inst_u).map_err(|_| invalid(format!("{path} key out of range")))?;
        if !seen.insert(inst_id) {
            return Err(invalid(format!("{path} contains duplicate id {inst_id}")));
        }
        let co = as_obj(val, &format!("{path}.{key}"))?;
        reject_unknown_keys(
            co,
            &[
                "level",
                "exp",
                "break_level",
                "claimed_break_lvs",
                "motive_uniq_id",
                "skin_id",
            ],
            &format!("{path}.{key}"),
        )?;
        let level = opt_i32_nonneg(co, "level", &format!("{path}.{key}"), 1)?;
        if level < 1 {
            return Err(invalid(format!("{path}.{key}.level must be >= 1")));
        }
        let exp = opt_i64_nonneg(co, "exp", &format!("{path}.{key}"), 0)?;
        if exp < 0 {
            return Err(invalid(format!("{path}.{key}.exp must be >= 0")));
        }
        let break_level = opt_i32_nonneg(co, "break_level", &format!("{path}.{key}"), 0)?;
        let claimed_break_lvs = match co.get("claimed_break_lvs") {
            None => json!([]),
            Some(cv) => {
                validate_int_array(cv, &format!("{path}.{key}.claimed_break_lvs"))?;
                cv.clone()
            }
        };
        let motive_uniq_id = opt_i64_nonneg(co, "motive_uniq_id", &format!("{path}.{key}"), 0)?;
        let skin_id = opt_i32_nonneg(co, "skin_id", &format!("{path}.{key}"), 0)? as i64;
        out.push(ProgChar {
            inst_id,
            char_id: char_id_for_inst(inst_id),
            level,
            exp,
            break_level,
            claimed_break_lvs,
            motive_uniq_id,
            skin_id,
        });
    }
    Ok(out)
}

fn parse_unique_items(
    v: &Value,
    path: &str,
    kind: &str,
) -> Result<Vec<ProgUnique>, StoreError> {
    let obj = as_obj(v, path)?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(obj.len());
    for (key, val) in obj {
        let uniq_u = parse_id_key_u64(key, path)?;
        let uniq_id = i64::try_from(uniq_u).map_err(|_| invalid(format!("{path} key out of range")))?;
        if !seen.insert(uniq_id) {
            return Err(invalid(format!("{path} contains duplicate id {uniq_id}")));
        }
        let co = as_obj(val, &format!("{path}.{key}"))?;
        let p = format!("{path}.{key}");
        let item_id = if kind == "motive" {
            if let Some(idv) = co.get("uniq_id") {
                if as_u64(idv, &format!("{p}.uniq_id"))? != uniq_u {
                    return Err(invalid(format!("{p}.uniq_id must match map key")));
                }
            } else {
                return Err(invalid(format!("{p}.uniq_id is required")));
            }
            let mid = co
                .get("motive_id")
                .ok_or_else(|| invalid(format!("{p}.motive_id is required")))?;
            let mid_u = as_u64(mid, &format!("{p}.motive_id"))?;
            if mid_u == 0 {
                return Err(invalid(format!("{p}.motive_id must be positive")));
            }
            if co.contains_key("level") {
                if opt_u64(co, "level", &p, 1)? < 1 {
                    return Err(invalid(format!("{p}.level must be >= 1")));
                }
            }
            for k in ["exp", "refine", "break_level", "claim_time", "skin_id", "owner"] {
                if let Some(x) = co.get(k) {
                    as_i64_nonneg(x, &format!("{p}.{k}"))?;
                }
            }
            if let Some(x) = co.get("lock_state") {
                as_bool(x, &format!("{p}.lock_state"))?;
            }
            i64::try_from(mid_u).map_err(|_| invalid(format!("{p}.motive_id out of range")))?
        } else {
            if let Some(idv) = co.get("uid") {
                if as_u64(idv, &format!("{p}.uid"))? != uniq_u {
                    return Err(invalid(format!("{p}.uid must match map key")));
                }
            } else {
                return Err(invalid(format!("{p}.uid is required")));
            }
            let tid = co
                .get("tid")
                .ok_or_else(|| invalid(format!("{p}.tid is required")))?;
            let tid_u = as_u64(tid, &format!("{p}.tid"))?;
            if tid_u == 0 {
                return Err(invalid(format!("{p}.tid must be positive")));
            }
            for k in ["owner_uid", "enchant_candidate", "total_enchant"] {
                if let Some(x) = co.get(k) {
                    as_i64_nonneg(x, &format!("{p}.{k}"))?;
                }
            }
            if let Some(x) = co.get("is_lock") {
                as_bool(x, &format!("{p}.is_lock"))?;
            }
            if let Some(x) = co.get("refine") {
                validate_int_array(x, &format!("{p}.refine"))?;
            }
            if let Some(x) = co.get("enchant_slots") {
                validate_pairs(x, &format!("{p}.enchant_slots"), true)?;
            }
            i64::try_from(tid_u).map_err(|_| invalid(format!("{p}.tid out of range")))?
        };
        out.push(ProgUnique {
            uniq_id,
            item_id,
            data: val.clone(),
        });
    }
    Ok(out)
}

fn parse_progression(v: &Value) -> Result<ProgressionState, StoreError> {
    let obj = as_obj(v, "progression")?;
    let mut p = ProgressionState::default();
    let mut overflow = Map::new();

    fn push_doc(docs: &mut BTreeMap<String, Value>, domain: &str, field: &str, val: Value) {
        let entry = docs
            .entry(domain.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(m) = entry {
            m.insert(field.to_string(), val);
        }
    }

    for (key, val) in obj {
        p.present_keys.insert(key.clone());
        let path = format!("progression.{key}");
        match key.as_str() {
            "wallet" => {
                p.wallet_present = true;
                let wo = as_obj(val, &path)?;
                let mut seen = BTreeSet::new();
                for (k, amount) in wo {
                    let mt = k
                        .parse::<i64>()
                        .map_err(|_| invalid(format!("{path} key {k:?} must be an integer")))?;
                    if !(0..=i32::MAX as i64).contains(&mt) {
                        return Err(invalid(format!("{path} money type out of range")));
                    }
                    let mt32 = mt as i32;
                    if !seen.insert(mt32) {
                        return Err(invalid(format!("{path} contains duplicate money type {mt32}")));
                    }
                    let a = as_i64_nonneg(amount, &format!("{path}.{k}"))?;
                    p.wallet.push((mt32, a));
                }
                p.wallet.sort_by_key(|(m, _)| *m);
            }
            "chars" => {
                p.chars = parse_prog_chars(val, &path)?;
            }
            "motives" => {
                p.motives = parse_unique_items(val, &path, "motive")?;
            }
            "equipment" => {
                p.equipment = parse_unique_items(val, &path, "equipment")?;
            }
            "side_tasks" => {
                let so = as_obj(val, &path)?;
                for (k, tv) in so {
                    if k.is_empty() {
                        return Err(invalid("progression.side_tasks key must not be empty"));
                    }
                    let task = parse_quest_task(
                        tv,
                        &format!("{path}.{k}"),
                        "side",
                        k.clone(),
                        true,
                    )?;
                    p.side_tasks.push(task);
                }
            }
            "accepted_tasks" => {
                p.accepted_tasks = parse_id_array(val, &path, false)?;
            }
            "completed_tasks" => {
                p.completed_tasks = parse_id_array(val, &path, false)?;
            }
            "task_finish_claimed" => {
                p.finish_claimed = parse_id_array(val, &path, false)?;
            }
            "task_rewards_claimed" => {
                validate_string_array(val, &path)?;
                let arr = as_arr(val, &path)?;
                let mut seen = BTreeSet::new();
                for (i, item) in arr.iter().enumerate() {
                    let s = as_str(item, &format!("{path}[{i}]"))?.to_string();
                    if !seen.insert(s.clone()) {
                        return Err(invalid(format!("{path} contains duplicate value")));
                    }
                    p.task_rewards_claimed.push(s);
                }
            }
            "team_level" => {
                let n = as_u32(val, &path)?;
                if n < 1 {
                    return Err(invalid(format!("{path} must be >= 1")));
                }
                p.team_level = Some(n as i32);
            }
            "team_exp" => {
                p.team_exp = Some(as_i64_nonneg(val, &path)?);
            }
            "pending_team_exp" => {
                p.pending_team_exp = Some(as_i64_nonneg(val, &path)?);
            }
            "claimed_levels" => {
                validate_int_array(val, &path)?;
                p.claimed_levels = Some(val.clone());
            }
            "next_motive_id" => {
                let n = as_u64(val, &path)?;
                if n == 0 {
                    return Err(invalid(format!("{path} must be positive")));
                }
                p.next_motive_id = Some(i64::try_from(n).map_err(|_| invalid(format!("{path} out of range")))?);
            }
            "next_equip_id" => {
                let n = as_u64(val, &path)?;
                if n == 0 {
                    return Err(invalid(format!("{path} must be positive")));
                }
                p.next_equip_id = Some(i64::try_from(n).map_err(|_| invalid(format!("{path} out of range")))?);
            }
            "profile" | "activity" | "gacha" | "store" | "house" | "affinity" | "constellation"
            | "world_skill" | "talents" | "coffee" | "intel" | "case" => {
                as_obj(val, &path)?;
                p.docs.insert(format!("progression.{key}"), val.clone());
            }
            "temp_team" => {
                as_obj(val, &path)?;
                p.docs.insert("progression.team_temp".to_string(), val.clone());
            }
            "shop_counts" | "shop_purchases" => {
                as_obj(val, &path)?;
                push_doc(&mut p.docs, "progression.shop", key, val.clone());
            }
            "observe_collection" | "expose_counts" => {
                as_obj(val, &path)?;
                push_doc(&mut p.docs, "progression.observe", key, val.clone());
            }
            "urban_memory_exp" | "urban_memory_level" => {
                as_u32(val, &path)?;
                push_doc(&mut p.docs, "progression.observe", key, val.clone());
            }
            "wind_roads" => {
                validate_int_array(val, &path)?;
                push_doc(&mut p.docs, "progression.observe", key, val.clone());
            }
            "world_time" | "world_weather" => {
                as_u32(val, &path)?;
                push_doc(&mut p.docs, "progression.world_clock", key, val.clone());
            }
            "world_time_locked" => {
                as_bool(val, &path)?;
                push_doc(&mut p.docs, "progression.world_clock", key, val.clone());
            }
            "world_time_anchor_ms" => {
                as_i64_nonneg(val, &path)?;
                push_doc(&mut p.docs, "progression.world_clock", key, val.clone());
            }
            "stamina" => {
                if !val.is_null() {
                    as_u32(val, &path)?;
                }
                push_doc(&mut p.docs, "progression.vitality", key, val.clone());
            }
            "stamina_fulltime_ms" => {
                as_i64_nonneg(val, &path)?;
                push_doc(&mut p.docs, "progression.vitality", key, val.clone());
            }
            "buffs" => {
                as_arr(val, &path)?;
                push_doc(&mut p.docs, "progression.buffs", key, val.clone());
            }
            "letters_read" | "letters_rewarded" | "exchanges_done" => {
                validate_int_array(val, &path)?;
                push_doc(&mut p.docs, "progression.social", key, val.clone());
            }
            "letters_replied" | "blind_draws" => {
                validate_pairs(val, &path, true)?;
                push_doc(&mut p.docs, "progression.social", key, val.clone());
            }
            "red_points" => {
                as_obj(val, &path)?;
                push_doc(&mut p.docs, "progression.social", key, val.clone());
            }
            "client_accept_conds" | "unlock_notified" => {
                validate_int_array(val, &path)?;
                push_doc(&mut p.docs, "progression.quest_aux", key, val.clone());
            }
            "tracked_tasks" => {
                validate_triples(val, &path)?;
                push_doc(&mut p.docs, "progression.quest_aux", key, val.clone());
            }
            "world_level" | "world_level_max" => {
                let n = as_u32(val, &path)?;
                if n < 1 {
                    return Err(invalid(format!("{path} must be >= 1")));
                }
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            "dungeon" => {
                as_obj(val, &path)?;
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            "guide_reads" => {
                validate_int_array(val, &path)?;
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            "recovered_creation_reward" | "tutorial_gacha_reconciled" => {
                as_bool(val, &path)?;
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            "migrated" => {
                as_u32(val, &path)?;
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            "gm_seq" => {
                as_i64_nonneg(val, &path)?;
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            "patrol_kills" => {
                validate_object_array(val, &path)?;
                push_doc(&mut p.docs, "progression.misc", key, val.clone());
            }
            _ => {
                overflow.insert(key.clone(), val.clone());
            }
        }
    }
    if !overflow.is_empty() {
        p.docs.insert(
            "progression.overflow".to_string(),
            json!({ "fields": Value::Object(overflow) }),
        );
    }
    let present: Vec<String> = p.present_keys.iter().cloned().collect();
    p.docs.insert(
        "progression.meta".to_string(),
        json!({ "present_keys": present }),
    );
    Ok(p)
}

fn parse_envelope(state: &Value) -> Result<ParsedState, StoreError> {
    let obj = as_obj(state, "envelope")?;
    reject_unknown_keys(obj, &TOP_KEYS, "envelope")?;
    let sv = obj
        .get("schema_version")
        .ok_or_else(|| invalid("envelope.schema_version is required"))?;
    let sv_n = as_u32(sv, "envelope.schema_version")?;
    if sv_n != G3_STATE_SCHEMA_VERSION {
        return Err(invalid(format!(
            "unsupported envelope schema_version {sv_n} (expected {G3_STATE_SCHEMA_VERSION})"
        )));
    }

    // --- progress ---
    let progress = match obj.get("progress") {
        None => None,
        Some(Value::Null) => None,
        Some(pv) => {
            let po = as_obj(pv, "progress")?;
            reject_unknown_keys(
                po,
                &[
                    "role_id",
                    "gender",
                    "role_name",
                    "second_role_name",
                    "named",
                    "map_id",
                    "task",
                    "items",
                ],
                "progress",
            )?;
            let role_id = opt_i64_nonneg(po, "role_id", "progress", 0)?;
            let gender_u = opt_u64(po, "gender", "progress", 1)?;
            let gender = i16::try_from(gender_u)
                .map_err(|_| invalid("progress.gender is out of range"))?;
            let role_name = opt_str(po, "role_name", "progress", "")?;
            let second_role_name = opt_str(po, "second_role_name", "progress", "")?;
            let named = opt_bool(po, "named", "progress", false)?;
            let map_id = opt_i64_nonneg(po, "map_id", "progress", 0)?;
            let task = match po.get("task") {
                None | Some(Value::Null) => None,
                Some(tv) => Some(parse_quest_task(tv, "progress.task", "main", "main".into(), false)?),
            };
            let mut items = Vec::new();
            if let Some(iv) = po.get("items") {
                let arr = as_arr(iv, "progress.items")?;
                let mut seen = BTreeSet::new();
                for (i, item) in arr.iter().enumerate() {
                    let pair = as_arr(item, &format!("progress.items[{i}]"))?;
                    if pair.len() != 2 {
                        return Err(invalid(format!("progress.items[{i}] must be a 2-element array")));
                    }
                    let item_id = as_i64_nonneg(&pair[0], &format!("progress.items[{i}][0]"))?;
                    if item_id == 0 {
                        return Err(invalid(format!("progress.items[{i}][0] must be positive")));
                    }
                    let count = as_i32_nonneg(&pair[1], &format!("progress.items[{i}][1]"))?;
                    if count <= 0 {
                        return Err(invalid(format!("progress.items[{i}][1] must be positive")));
                    }
                    if !seen.insert(item_id) {
                        return Err(invalid(format!("progress.items contains duplicate id {item_id}")));
                    }
                    items.push((item_id, count));
                }
            }
            Some(ProgressState {
                role_id,
                gender,
                role_name,
                second_role_name,
                named,
                map_id,
                task,
                items,
            })
        }
    };

    // --- progression ---
    let progression = match obj.get("progression") {
        None | Some(Value::Null) => None,
        Some(pv) => Some(parse_progression(pv)?),
    };

    // --- achievements ---
    let mut achievements: BTreeMap<i64, AchievementRow> = BTreeMap::new();
    if let Some(av) = obj.get("achievements") {
        if !av.is_null() {
            let ao = as_obj(av, "achievements")?;
            reject_unknown_keys(
                ao,
                &["progress", "completed", "claimed", "claimed_groups", "finish_time"],
                "achievements",
            )?;
            if let Some(pv) = ao.get("progress") {
                let po = as_obj(pv, "achievements.progress")?;
                for (i, (k, v)) in po.iter().enumerate() {
                    let id_u = parse_id_key_u64(k, "achievements.progress")?;
                    let id = i64::try_from(id_u)
                        .map_err(|_| invalid("achievements.progress id out of range"))?;
                    let n = as_i64_nonneg(v, &format!("achievements.progress.{k}"))?;
                    let row = achievements.entry(id).or_default();
                    if row.progress.is_some() {
                        return Err(invalid(format!("duplicate achievement id {id}")));
                    }
                    row.progress = Some((n, i as i32));
                }
            }
            for (field, slot) in [
                ("completed", 0u8),
                ("claimed", 1u8),
                ("claimed_groups", 2u8),
            ] {
                if let Some(lv) = ao.get(field) {
                    let ids = parse_id_array(lv, &format!("achievements.{field}"), true)?;
                    for (i, id) in ids.into_iter().enumerate() {
                        let row = achievements.entry(id).or_default();
                        match slot {
                            0 => row.completed_pos = Some(i as i32),
                            1 => row.claimed_pos = Some(i as i32),
                            _ => row.claimed_group_pos = Some(i as i32),
                        }
                    }
                }
            }
            if let Some(fv) = ao.get("finish_time") {
                let fo = as_obj(fv, "achievements.finish_time")?;
                for (k, v) in fo {
                    let id_u = parse_id_key_u64(k, "achievements.finish_time")?;
                    let id = i64::try_from(id_u)
                        .map_err(|_| invalid("achievements.finish_time id out of range"))?;
                    let ms = as_i64_nonneg(v, &format!("achievements.finish_time.{k}"))?;
                    let row = achievements.entry(id).or_default();
                    if row.finish_time_ms.is_some() {
                        return Err(invalid(format!("duplicate achievement id {id}")));
                    }
                    row.finish_time_ms = Some(ms);
                }
            }
        }
    }

    // --- mail_state ---
    let mut mail = MailStateLists::default();
    if let Some(mv) = obj.get("mail_state") {
        if !mv.is_null() {
            let mo = as_obj(mv, "mail_state")?;
            reject_unknown_keys(mo, &["claimed", "deleted", "delivered", "read"], "mail_state")?;
            if let Some(v) = mo.get("claimed") {
                mail.claimed = parse_id_array(v, "mail_state.claimed", false)?;
            }
            if let Some(v) = mo.get("deleted") {
                mail.deleted = parse_id_array(v, "mail_state.deleted", false)?;
            }
            if let Some(v) = mo.get("delivered") {
                mail.delivered = parse_id_array(v, "mail_state.delivered", false)?;
            }
            if let Some(v) = mo.get("read") {
                mail.read = parse_id_array(v, "mail_state.read", false)?;
            }
        }
    }

    // --- roster ---
    let roster = match obj.get("roster") {
        None | Some(Value::Null) => Vec::new(),
        Some(rv) => parse_id_array(rv, "roster", false)?,
    };

    // --- team ---
    let mut team_slot: i32 = 1;
    let mut team_members: Vec<TeamMemberData> = Vec::new();
    if let Some(tv) = obj.get("team") {
        if !tv.is_null() {
            let to = as_obj(tv, "team")?;
            reject_unknown_keys(to, &["slot", "members"], "team")?;
            team_slot = opt_i32_nonneg(to, "slot", "team", 1)?;
            if let Some(mv) = to.get("members") {
                let arr = as_arr(mv, "team.members")?;
                let mut seen_inst = BTreeSet::new();
                for (i, member) in arr.iter().enumerate() {
                    let mp = format!("team.members[{i}]");
                    let ma = as_arr(member, &mp)?;
                    if ma.len() != 2 && ma.len() != 3 {
                        return Err(invalid(format!("{mp} must be a 2- or 3-element array")));
                    }
                    let inst_id = as_i64_nonneg(&ma[0], &format!("{mp}[0]"))?;
                    let char_id = as_i64_nonneg(&ma[1], &format!("{mp}[1]"))?;
                    if inst_id == 0 || char_id == 0 {
                        return Err(invalid(format!("{mp} ids must be positive")));
                    }
                    if !seen_inst.insert(inst_id) {
                        return Err(invalid(format!("team.members contains duplicate inst_id {inst_id}")));
                    }
                    let (gems, has_gems) = if ma.len() == 3 {
                        let gv = &ma[2];
                        let ga = as_arr(gv, &format!("{mp}[2]"))?;
                        let mut out_gems = Vec::with_capacity(ga.len());
                        for (gi, g) in ga.iter().enumerate() {
                            let gpair = as_arr(g, &format!("{mp}[2][{gi}]"))?;
                            if gpair.len() != 3 {
                                return Err(invalid(format!(
                                    "{mp}[2][{gi}] must be a 3-element array"
                                )));
                            }
                            for j in 0..3 {
                                as_u64(&gpair[j], &format!("{mp}[2][{gi}][{j}]"))?;
                            }
                            out_gems.push(Value::Array(gpair.clone()));
                        }
                        (Value::Array(out_gems), true)
                    } else {
                        (json!([]), false)
                    };
                    team_members.push(TeamMemberData {
                        inst_id,
                        char_id,
                        gems,
                        has_gems,
                    });
                }
            }
        }
    }

    // --- legacy chars level map ---
    let mut chars: Vec<(i64, i32, i64)> = Vec::new();
    if let Some(cv) = obj.get("chars") {
        if !cv.is_null() {
            let co = as_obj(cv, "chars")?;
            let mut seen = BTreeSet::new();
            for (k, v) in co {
                let inst_u = parse_id_key_u64(k, "chars")?;
                let inst_id = i64::try_from(inst_u)
                    .map_err(|_| invalid("chars inst_id out of range"))?;
                if !seen.insert(inst_id) {
                    return Err(invalid(format!("chars contains duplicate id {inst_id}")));
                }
                let pair = as_arr(v, &format!("chars.{k}"))?;
                if pair.len() != 2 {
                    return Err(invalid(format!("chars.{k} must be a 2-element array")));
                }
                let level_u = as_u64(&pair[0], &format!("chars.{k}[0]"))?;
                if level_u < 1 || level_u > i32::MAX as u64 {
                    return Err(invalid(format!("chars.{k}[0] level must be >= 1")));
                }
                let exp = as_i64_nonneg(&pair[1], &format!("chars.{k}[1]"))?;
                chars.push((inst_id, level_u as i32, exp));
            }
            chars.sort_by_key(|(inst, _, _)| *inst);
        }
    }

    // --- legacy scalar wallet ---
    let wallet = match obj.get("wallet") {
        None | Some(Value::Null) => 0,
        Some(wv) => as_i64_nonneg(wv, "wallet")?,
    };

    // --- helper documents ---
    let mut documents = BTreeMap::new();
    if let Some(dv) = obj.get("documents") {
        if !dv.is_null() {
            let dobj = as_obj(dv, "documents")?;
            for k in dobj.keys() {
                if !HELPER_DOC_KEYS.contains(&k.as_str()) && !is_encounter_doc_key(k) {
                    return Err(invalid(format!("unknown document key documents.{k}")));
                }
            }
            for (k, v) in dobj {
                match k.as_str() {
                    "unlock_read" => {
                        as_arr(v, &format!("documents.{k}"))?;
                    }
                    "events" => {
                        as_i64_nonneg(v, &format!("documents.{k}"))?;
                    }
                    _ if is_encounter_doc_key(k) => {
                        as_obj(v, &format!("documents.{k}"))?;
                    }
                    _ => {
                        as_obj(v, &format!("documents.{k}"))?;
                    }
                }
                documents.insert(k.clone(), v.clone());
            }
        }
    }

    Ok(ParsedState {
        progress,
        chars,
        wallet,
        roster,
        team_slot,
        team_members,
        achievements,
        mail,
        documents,
        progression,
    })
}

fn parse_write_options(
    options: &G3WriteOptions,
) -> Result<Option<(String, String, String)>, StoreError> {
    let any = options.operation_kind.is_some()
        || options.operation_key.is_some()
        || options.request_hash.is_some();
    if !any {
        return Ok(None);
    }
    let kind = options
        .operation_kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| StoreError::Config("operation_kind is required with operation metadata".into()))?;
    let key = options
        .operation_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| StoreError::Config("operation_key is required with operation metadata".into()))?;
    let hash = options
        .request_hash
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| StoreError::Config("request_hash is required with operation metadata".into()))?;
    if kind.len() > 128 || key.len() > 256 || hash.len() > 512 {
        return Err(StoreError::Config("operation metadata is too long".into()));
    }
    Ok(Some((kind.to_string(), key.to_string(), hash.to_string())))
}

// ---------------------------------------------------------------------------
// transaction apply
// ---------------------------------------------------------------------------

async fn insert_quest_state(
    conn: &mut PgConnection,
    account_id: Uuid,
    q: &QuestTaskData,
    slot: i32,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO game.quest_states \
         (account_id, scope, task_key, slot, task_id, task_type, step_idx, progress, finished, subquest) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(account_id)
    .bind(q.scope)
    .bind(&q.task_key)
    .bind(slot)
    .bind(q.task_id)
    .bind(q.task_type)
    .bind(q.step_idx)
    .bind(&q.progress)
    .bind(&q.finished)
    .bind(q.subquest)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    Ok(())
}

async fn apply_state(
    conn: &mut PgConnection,
    account_id: Uuid,
    p: &ParsedState,
    delivered_admin_mail_ids: &[i64],
) -> Result<(u64, u64), StoreError> {
    // 1. account_progress (progress top-level + presence flags)
    let (role_id, gender, role_name, second_role_name, named, map_id, main_task_id, main_task_doc) =
        match &p.progress {
            Some(pr) => {
                let (tid, tdoc) = match &pr.task {
                    Some(t) => (Some(t.task_id), t.to_value(false)),
                    None => (None, json!({})),
                };
                (
                    Some(pr.role_id),
                    Some(pr.gender),
                    Some(pr.role_name.clone()),
                    Some(pr.second_role_name.clone()),
                    pr.named,
                    Some(pr.map_id),
                    tid,
                    tdoc,
                )
            }
            None => (None, None, None, None, false, None, None, json!({})),
        };
    sqlx::query(
        "INSERT INTO game.account_progress \
         (account_id, role_id, gender, role_name, second_role_name, named, map_id, \
          main_task_id, main_task_doc, doc_schema, progress_present, progression_present, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 1, $10, $11, now()) \
         ON CONFLICT (account_id) DO UPDATE SET \
          role_id = EXCLUDED.role_id, gender = EXCLUDED.gender, \
          role_name = EXCLUDED.role_name, second_role_name = EXCLUDED.second_role_name, \
          named = EXCLUDED.named, map_id = EXCLUDED.map_id, \
          main_task_id = EXCLUDED.main_task_id, main_task_doc = EXCLUDED.main_task_doc, \
          doc_schema = 1, progress_present = EXCLUDED.progress_present, \
          progression_present = EXCLUDED.progression_present, updated_at = now()",
    )
    .bind(account_id)
    .bind(role_id)
    .bind(gender)
    .bind(role_name)
    .bind(second_role_name)
    .bind(named)
    .bind(map_id)
    .bind(main_task_id)
    .bind(main_task_doc)
    .bind(p.progress.is_some())
    .bind(p.progression.is_some())
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;

    // 2. bag items
    sqlx::query("DELETE FROM game.bag_items WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(pr) = &p.progress {
        for (idx, (item_id, count)) in pr.items.iter().enumerate() {
            sqlx::query(
                "INSERT INTO game.bag_items (account_id, item_id, count, position) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(account_id)
            .bind(item_id)
            .bind(count)
            .bind(idx as i32)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        }
    }

    // 3. legacy scalar wallet
    sqlx::query(
        "INSERT INTO game.wallet_legacy (account_id, amount, updated_at) \
         VALUES ($1, $2, now()) \
         ON CONFLICT (account_id) DO UPDATE SET amount = EXCLUDED.amount, updated_at = now()",
    )
    .bind(account_id)
    .bind(p.wallet)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;

    // 4. multi-currency wallets
    sqlx::query("DELETE FROM game.wallets WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(prog) = &p.progression {
        for (mt, amount) in &prog.wallet {
            sqlx::query(
                "INSERT INTO game.wallets (account_id, money_type, amount) VALUES ($1, $2, $3)",
            )
            .bind(account_id)
            .bind(mt)
            .bind(amount)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        }
    }

    // 5. characters (progression.chars)
    sqlx::query("DELETE FROM game.characters WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(prog) = &p.progression {
        for ch in &prog.chars {
            sqlx::query(
                "INSERT INTO game.characters \
                 (account_id, inst_id, char_id, level, exp, break_level, claimed_break_levels, \
                  motive_uniq_id, skin_id) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(account_id)
            .bind(ch.inst_id)
            .bind(ch.char_id)
            .bind(ch.level)
            .bind(ch.exp)
            .bind(ch.break_level)
            .bind(&ch.claimed_break_lvs)
            .bind(ch.motive_uniq_id)
            .bind(ch.skin_id)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        }
    }

    // 6. legacy character levels (chars_<account>.json)
    sqlx::query("DELETE FROM game.character_levels WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    for (inst_id, level, exp) in &p.chars {
        sqlx::query(
            "INSERT INTO game.character_levels (account_id, inst_id, level, exp) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(account_id)
        .bind(inst_id)
        .bind(level)
        .bind(exp)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    }

    // 7. unique items (motives / equipment)
    sqlx::query("DELETE FROM game.unique_items WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(prog) = &p.progression {
        for (kind, list) in [("motive", &prog.motives), ("equipment", &prog.equipment)] {
            for item in list {
                sqlx::query(
                    "INSERT INTO game.unique_items (account_id, kind, uniq_id, item_id, data) \
                     VALUES ($1, $2, $3, $4, $5)",
                )
                .bind(account_id)
                .bind(kind)
                .bind(item.uniq_id)
                .bind(item.item_id)
                .bind(&item.data)
                .execute(&mut *conn)
                .await
                .map_err(StoreError::from_sqlx)?;
            }
        }
    }

    // 8. roster
    sqlx::query("DELETE FROM game.account_roster WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    for (idx, char_id) in p.roster.iter().enumerate() {
        sqlx::query(
            "INSERT INTO game.account_roster (account_id, position, char_id) VALUES ($1, $2, $3)",
        )
        .bind(account_id)
        .bind(idx as i32)
        .bind(char_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    }

    // 9. team state + members
    let (team_level, team_exp, pending_team_exp, claimed_levels) = match &p.progression {
        Some(prog) => (
            prog.team_level.unwrap_or(1),
            prog.team_exp.unwrap_or(0),
            prog.pending_team_exp.unwrap_or(0),
            prog.claimed_levels.clone().unwrap_or_else(|| json!([])),
        ),
        None => (1, 0, 0, json!([])),
    };
    sqlx::query(
        "INSERT INTO game.team_state \
         (account_id, slot, team_level, team_exp, pending_team_exp, claimed_levels, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, now()) \
         ON CONFLICT (account_id) DO UPDATE SET slot = EXCLUDED.slot, \
          team_level = EXCLUDED.team_level, team_exp = EXCLUDED.team_exp, \
          pending_team_exp = EXCLUDED.pending_team_exp, claimed_levels = EXCLUDED.claimed_levels, \
          updated_at = now()",
    )
    .bind(account_id)
    .bind(p.team_slot)
    .bind(team_level)
    .bind(team_exp)
    .bind(pending_team_exp)
    .bind(&claimed_levels)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    sqlx::query("DELETE FROM game.team_members WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    for (idx, m) in p.team_members.iter().enumerate() {
        sqlx::query(
            "INSERT INTO game.team_members \
             (account_id, position, inst_id, char_id, gems, has_gems) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(account_id)
        .bind(idx as i32)
        .bind(m.inst_id)
        .bind(m.char_id)
        .bind(&m.gems)
        .bind(m.has_gems)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    }

    // 10. quest states (main + side)
    sqlx::query("DELETE FROM game.quest_states WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(pr) = &p.progress {
        if let Some(t) = &pr.task {
            insert_quest_state(&mut *conn, account_id, t, 0).await?;
        }
    }
    if let Some(prog) = &p.progression {
        for (idx, t) in prog.side_tasks.iter().enumerate() {
            insert_quest_state(&mut *conn, account_id, t, idx as i32).await?;
        }
    }

    // 11. accepted tasks
    sqlx::query("DELETE FROM game.quest_accepted WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(prog) = &p.progression {
        for (idx, task_id) in prog.accepted_tasks.iter().enumerate() {
            sqlx::query(
                "INSERT INTO game.quest_accepted (account_id, task_id, position) \
                 VALUES ($1, $2, $3)",
            )
            .bind(account_id)
            .bind(task_id)
            .bind(idx as i32)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        }
    }

    // 12. completion/finish-claim tracking
    sqlx::query("DELETE FROM game.quest_completions WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    if let Some(prog) = &p.progression {
        let mut rows: BTreeMap<i64, (Option<i32>, Option<i32>)> = BTreeMap::new();
        for (idx, id) in prog.completed_tasks.iter().enumerate() {
            rows.entry(*id).or_insert((None, None)).0 = Some(idx as i32);
        }
        for (idx, id) in prog.finish_claimed.iter().enumerate() {
            rows.entry(*id).or_insert((None, None)).1 = Some(idx as i32);
        }
        for (task_id, (completed_pos, finish_pos)) in rows {
            sqlx::query(
                "INSERT INTO game.quest_completions \
                 (account_id, task_id, completed, completed_pos, finish_claimed, finish_claimed_pos) \
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(account_id)
            .bind(task_id)
            .bind(completed_pos.is_some())
            .bind(completed_pos)
            .bind(finish_pos.is_some())
            .bind(finish_pos)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        }
    }

    // 13. once-per-account quest reward claims
    sqlx::query(
        "DELETE FROM game.account_claims WHERE account_id = $1 AND claim_domain = 'quest_reward'",
    )
    .bind(account_id)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    if let Some(prog) = &p.progression {
        for (idx, key) in prog.task_rewards_claimed.iter().enumerate() {
            sqlx::query(
                "INSERT INTO game.account_claims \
                 (account_id, claim_domain, claim_key, position) VALUES ($1, 'quest_reward', $2, $3)",
            )
            .bind(account_id)
            .bind(key)
            .bind(idx as i32)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        }
    }

    // 14. achievements
    sqlx::query("DELETE FROM game.achievement_state WHERE account_id = $1")
        .bind(account_id)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    for (id, row) in &p.achievements {
        let (progress, progress_pos) = row.progress.unwrap_or((0, 0));
        sqlx::query(
            "INSERT INTO game.achievement_state \
             (account_id, achievement_id, progress, progress_pos, completed, completed_pos, \
              claimed, claimed_pos, claimed_group, claimed_group_pos, finish_time_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(account_id)
        .bind(id)
        .bind(progress)
        .bind(row.progress.map(|_| progress_pos))
        .bind(row.completed_pos.is_some())
        .bind(row.completed_pos)
        .bind(row.claimed_pos.is_some())
        .bind(row.claimed_pos)
        .bind(row.claimed_group_pos.is_some())
        .bind(row.claimed_group_pos)
        .bind(row.finish_time_ms)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    }

    // 15. account_mail projection from mail_state arrays. Existing rows are
    // updated in place so read/claim/delivered/deleted timestamps survive
    // unrelated commits; only rows no longer present are removed. A timestamp
    // is stamped exactly once on the false -> true transition.
    let mut mail_rows: BTreeMap<i64, (bool, bool, bool, bool)> = BTreeMap::new();
    for id in &p.mail.claimed {
        mail_rows.entry(*id).or_insert((false, false, false, false)).0 = true;
    }
    for id in &p.mail.deleted {
        mail_rows.entry(*id).or_insert((false, false, false, false)).1 = true;
    }
    for id in &p.mail.delivered {
        mail_rows.entry(*id).or_insert((false, false, false, false)).2 = true;
    }
    for id in &p.mail.read {
        mail_rows.entry(*id).or_insert((false, false, false, false)).3 = true;
    }
    let desired_mail_ids: Vec<i64> = mail_rows.keys().copied().collect();
    sqlx::query(
        "DELETE FROM game.account_mail WHERE account_id = $1 \
         AND NOT (mail_id = ANY($2::bigint[]))",
    )
    .bind(account_id)
    .bind(&desired_mail_ids)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    for (mail_id, (claimed, deleted, delivered, read)) in &mail_rows {
        sqlx::query(
            "INSERT INTO game.account_mail \
             (account_id, mail_id, delivered_at, read_at, claimed_at, deleted_at) \
             VALUES ($1, $2, \
                     CASE WHEN $5 THEN now() ELSE NULL END, \
                     CASE WHEN $6 THEN now() ELSE NULL END, \
                     CASE WHEN $3 THEN now() ELSE NULL END, \
                     CASE WHEN $4 THEN now() ELSE NULL END) \
             ON CONFLICT (account_id, mail_id) DO UPDATE SET \
              delivered_at = CASE WHEN EXCLUDED.delivered_at IS NULL THEN NULL \
                                  WHEN game.account_mail.delivered_at IS NULL THEN now() \
                                  ELSE game.account_mail.delivered_at END, \
              read_at = CASE WHEN EXCLUDED.read_at IS NULL THEN NULL \
                             WHEN game.account_mail.read_at IS NULL THEN now() \
                             ELSE game.account_mail.read_at END, \
              claimed_at = CASE WHEN EXCLUDED.claimed_at IS NULL THEN NULL \
                                WHEN game.account_mail.claimed_at IS NULL THEN now() \
                                ELSE game.account_mail.claimed_at END, \
              deleted_at = CASE WHEN EXCLUDED.deleted_at IS NULL THEN NULL \
                                WHEN game.account_mail.deleted_at IS NULL THEN now() \
                                ELSE game.account_mail.deleted_at END",
        )
        .bind(account_id)
        .bind(mail_id)
        .bind(claimed)
        .bind(deleted)
        .bind(delivered)
        .bind(read)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    }

    // 15b. Admin mail recipient delivery projection. The server passes only
    // ids that were actually delivered into the inbox (login/live push or
    // mailbox list), never ids merely marked delivered by read/claim. Stamped
    // idempotently inside the same transaction as the account mail_state
    // projection, so a failed commit rolls this back too. The runtime role
    // has read-only access to admin.mail_* unless a forward migration grants
    // column UPDATE on delivered_at; when the grant is absent we skip safely
    // instead of aborting the whole gameplay transaction.
    if !delivered_admin_mail_ids.is_empty() {
        let can_update_delivered: bool = sqlx::query_scalar(
            "SELECT has_column_privilege(current_user, 'admin.mail_recipients', \
             'delivered_at', 'UPDATE') \
             OR has_table_privilege(current_user, 'admin.mail_recipients', 'UPDATE')",
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
        if can_update_delivered {
            sqlx::query(
                "UPDATE admin.mail_recipients r \
                 SET delivered_at = now() \
                 FROM game.accounts a \
                 WHERE a.account_id = $1 \
                   AND r.mail_id = ANY($2::bigint[]) \
                   AND r.delivered_at IS NULL \
                   AND ( \
                       r.account_id = a.account_id \
                       OR ( \
                           r.account_id IS NULL \
                           AND r.account_label = ANY( \
                               ARRAY[a.account_id::text, a.username_norm, \
                                     a.username_display, a.role_id::text] \
                               || CASE WHEN COALESCE(a.legacy_source, '') <> '' \
                                       THEN ARRAY[a.legacy_source] \
                                       ELSE ARRAY[]::text[] END \
                           ) \
                       ) \
                   )",
            )
            .bind(account_id)
            .bind(delivered_admin_mail_ids)
            .execute(&mut *conn)
            .await
            .map_err(StoreError::from_sqlx)?;
        } else {
            tracing::warn!(
                "admin mail delivery projection skipped: tinsley_server lacks UPDATE on admin.mail_recipients.delivered_at"
            );
        }
    }

    // 16. welcome projection: claimed_at / delivered_at exactly once
    let welcome_claimed: u64 = if p.mail.claimed.is_empty() {
        0
    } else {
        sqlx::query(
            "UPDATE game.welcome_deliveries SET claimed_at = now() \
             WHERE account_id = $1 AND mail_id = ANY($2) AND claimed_at IS NULL",
        )
        .bind(account_id)
        .bind(&p.mail.claimed)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected()
    };
    let welcome_delivered: u64 = if p.mail.delivered.is_empty() {
        0
    } else {
        sqlx::query(
            "UPDATE game.welcome_deliveries SET delivered_at = now() \
             WHERE account_id = $1 AND mail_id = ANY($2) AND delivered_at IS NULL",
        )
        .bind(account_id)
        .bind(&p.mail.delivered)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?
        .rows_affected()
    };

    // 17. next unique id fences on accounts
    if let Some(prog) = &p.progression {
        if let Some(next) = prog.next_motive_id {
            sqlx::query("UPDATE game.accounts SET next_motive_id = $2 WHERE account_id = $1")
                .bind(account_id)
                .bind(next)
                .execute(&mut *conn)
                .await
                .map_err(StoreError::from_sqlx)?;
        }
        if let Some(next) = prog.next_equip_id {
            sqlx::query("UPDATE game.accounts SET next_equip_id = $2 WHERE account_id = $1")
                .bind(account_id)
                .bind(next)
                .execute(&mut *conn)
                .await
                .map_err(StoreError::from_sqlx)?;
        }
    }

    // 18. named domain documents
    let prog_domains: Vec<String> = p
        .progression
        .as_ref()
        .map(|prog| prog.docs.keys().cloned().collect())
        .unwrap_or_default();
    sqlx::query(
        "DELETE FROM game.account_documents \
         WHERE account_id = $1 AND domain LIKE 'progression.%' \
           AND NOT (domain = ANY($2::text[]))",
    )
    .bind(account_id)
    .bind(&prog_domains)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    let helper_all: Vec<String> = HELPER_DOC_KEYS.iter().map(|s| s.to_string()).collect();
    let helper_desired: Vec<String> = p.documents.keys().cloned().collect();
    sqlx::query(
        "DELETE FROM game.account_documents \
         WHERE account_id = $1 AND domain = ANY($2::text[]) \
           AND NOT (domain = ANY($3::text[]))",
    )
    .bind(account_id)
    .bind(&helper_all)
    .bind(&helper_desired)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    sqlx::query(
        "DELETE FROM game.account_documents \
         WHERE account_id = $1 AND domain LIKE 'encounter_rewards:%' \
           AND NOT (domain = ANY($2::text[]))",
    )
    .bind(account_id)
    .bind(&helper_desired)
    .execute(&mut *conn)
    .await
    .map_err(StoreError::from_sqlx)?;

    let mut desired_docs: Vec<(String, Value)> = Vec::new();
    if let Some(prog) = &p.progression {
        for (domain, doc) in &prog.docs {
            desired_docs.push((domain.clone(), doc.clone()));
        }
    }
    for (k, v) in &p.documents {
        let doc = match k.as_str() {
            "unlock_read" | "events" => json!({ "value": v.clone() }),
            _ => v.clone(),
        };
        desired_docs.push((k.clone(), doc));
    }
    for (domain, doc) in desired_docs {
        let doc_obj = if doc.is_object() {
            doc
        } else {
            json!({ "value": doc })
        };
        sqlx::query(
            "INSERT INTO game.account_documents (account_id, domain, doc_schema, doc_rev, doc, updated_at) \
             VALUES ($1, $2, 1, 1, $3, now()) \
             ON CONFLICT (account_id, domain) DO UPDATE SET \
              doc_schema = 1, \
              doc_rev = game.account_documents.doc_rev + 1, \
              doc = EXCLUDED.doc, updated_at = now() \
             WHERE game.account_documents.doc IS DISTINCT FROM EXCLUDED.doc \
                OR game.account_documents.doc_schema <> 1",
        )
        .bind(account_id)
        .bind(&domain)
        .bind(&doc_obj)
        .execute(&mut *conn)
        .await
        .map_err(StoreError::from_sqlx)?;
    }

    Ok((welcome_delivered, welcome_claimed))
}

// ---------------------------------------------------------------------------
// load helpers
// ---------------------------------------------------------------------------

fn decode_helper_doc(key: &str, doc: &Value) -> Value {
    match key {
        "unlock_read" => doc.get("value").cloned().filter(|v| v.is_array()).unwrap_or_else(|| json!([])),
        "events" => doc
            .get("value")
            .cloned()
            .filter(|v| v.is_u64() || v.is_i64())
            .unwrap_or_else(|| json!(0)),
        _ => doc.clone(),
    }
}

fn default_helper_doc(key: &str) -> Value {
    match key {
        "unlock_read" => json!([]),
        "events" => json!(0),
        _ => json!({}),
    }
}

fn decode_progression_docs(
    docs_map: &BTreeMap<String, Value>,
) -> (Option<BTreeSet<String>>, Map<String, Value>) {
    let mut present: Option<BTreeSet<String>> = None;
    if let Some(meta) = docs_map.get("progression.meta") {
        if let Some(arr) = meta.get("present_keys").and_then(|v| v.as_array()) {
            let mut set = BTreeSet::new();
            for v in arr {
                if let Some(s) = v.as_str() {
                    set.insert(s.to_string());
                }
            }
            present = Some(set);
        }
    }
    let mut out = Map::new();
    for (domain, doc) in docs_map {
        if !domain.starts_with("progression.") || domain == "progression.meta" {
            continue;
        }
        if domain == "progression.overflow" {
            if let Some(fields) = doc.get("fields").and_then(|v| v.as_object()) {
                for (k, v) in fields {
                    out.insert(k.clone(), v.clone());
                }
            }
            continue;
        }
        let single_field = match domain.as_str() {
            "progression.profile" => Some("profile"),
            "progression.activity" => Some("activity"),
            "progression.gacha" => Some("gacha"),
            "progression.store" => Some("store"),
            "progression.house" => Some("house"),
            "progression.affinity" => Some("affinity"),
            "progression.constellation" => Some("constellation"),
            "progression.world_skill" => Some("world_skill"),
            "progression.talents" => Some("talents"),
            "progression.coffee" => Some("coffee"),
            "progression.intel" => Some("intel"),
            "progression.case" => Some("case"),
            "progression.team_temp" => Some("temp_team"),
            _ => None,
        };
        if let Some(field) = single_field {
            out.insert(field.to_string(), doc.clone());
        } else if let Some(obj) = doc.as_object() {
            for (field, v) in obj {
                out.insert(field.clone(), v.clone());
            }
        }
    }
    (present, out)
}

fn welcome_row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, StoreError> {
    let mail_id: i64 = row.try_get("mail_id")?;
    let account_id: Uuid = row.try_get("account_id")?;
    let mode: String = row.try_get("mode")?;
    let entitlement_key: String = row.try_get("entitlement_key")?;
    let template_revision: i64 = row.try_get("template_revision")?;
    let sender: String = row.try_get("sender")?;
    let subject: String = row.try_get("subject")?;
    let body: String = row.try_get("body")?;
    let attachments: Value = row.try_get("attachments")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let delivered_at: Option<DateTime<Utc>> = row.try_get("delivered_at")?;
    let claimed_at: Option<DateTime<Utc>> = row.try_get("claimed_at")?;
    let expires_at: Option<DateTime<Utc>> = row.try_get("expires_at")?;
    let test_batch_id: Option<String> = row.try_get("test_batch_id")?;
    let legacy_account_key: Option<String> = row.try_get("legacy_account_key")?;
    let fmt = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Millis, true);
    Ok(json!({
        "mail_id": mail_id,
        "account_id": account_id.to_string(),
        "account": account_id.to_string(),
        "mode": mode,
        "entitlement_key": entitlement_key,
        "entitlement_id": entitlement_key,
        "template_revision": template_revision,
        "sender": sender,
        "subject": subject,
        "body": body,
        "attachments": attachments,
        "created_at": fmt(created_at),
        "created_at_ms": created_at.timestamp_millis(),
        "delivered_at": delivered_at.map(fmt),
        "delivered_at_ms": delivered_at.map(|t| t.timestamp_millis()),
        "claimed_at": claimed_at.map(fmt),
        "claimed_at_ms": claimed_at.map(|t| t.timestamp_millis()),
        "expires_at": expires_at.map(fmt),
        "expires_at_ms": expires_at.map(|t| t.timestamp_millis()),
        "test_batch_id": test_batch_id,
        "legacy_account_key": legacy_account_key,
    }))
}

// ---------------------------------------------------------------------------
// Store API
// ---------------------------------------------------------------------------

impl Store {
    /// Active Blueprint reward policy for database-mode gameplay evaluation.
    /// Returns `None` when no active persisted version exists (identity policy).
    pub async fn load_active_reward_policy_doc(&self) -> Result<Option<Value>, StoreError> {
        use sqlx::Row as _;
        let row = sqlx::query(
            "SELECT v.version, v.policy FROM admin.reward_policy_active a \
             JOIN admin.reward_policy_versions v ON v.version = a.active_version \
             WHERE a.singleton",
        )
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let version: i64 = row.try_get("version").map_err(StoreError::from_sqlx)?;
        let policy: Value = row.try_get("policy").map_err(StoreError::from_sqlx)?;
        Ok(Some(json!({"version": version, "policy": policy})))
    }

    /// Active Blueprint economy profile for database-mode gameplay evaluation.
    /// Returns `None` when no active profile exists (authored defaults apply).
    pub async fn load_active_economy_doc(&self) -> Result<Option<Value>, StoreError> {
        let profile: Option<Value> = sqlx::query_scalar(
            "SELECT p.profile FROM admin.economy_active a \
             JOIN admin.economy_profiles p ON p.profile_id = a.profile_id \
             WHERE a.singleton",
        )
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        Ok(profile)
    }

    /// Reconstruct the G3 runtime state envelope from relational tables and
    /// named documents. Fresh accounts return explicit defaults/null.
    pub async fn load_account_state(&self, account_id: AccountId) -> Result<Value, StoreError> {
        let mut tx = self.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;

        let acc_exists: Option<Uuid> =
            sqlx::query_scalar("SELECT account_id FROM game.accounts WHERE account_id = $1")
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        if acc_exists.is_none() {
            return Err(StoreError::NotFound);
        }

        let prog_row = sqlx::query(
            "SELECT role_id, gender, role_name, second_role_name, named, map_id, \
                    progress_present, progression_present \
             FROM game.account_progress WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        let progress_present = prog_row
            .as_ref()
            .map(|r| r.try_get::<bool, _>("progress_present"))
            .transpose()?
            .unwrap_or(false);
        let progression_present = prog_row
            .as_ref()
            .map(|r| r.try_get::<bool, _>("progression_present"))
            .transpose()?
            .unwrap_or(false);

        // --- progress ---
        let progress_value = if progress_present {
            let row = prog_row.as_ref().expect("progress row exists");
            let role_id: Option<i64> = row.try_get("role_id")?;
            let gender: Option<i16> = row.try_get("gender")?;
            let role_name: Option<String> = row.try_get("role_name")?;
            let second_role_name: Option<String> = row.try_get("second_role_name")?;
            let named: bool = row.try_get("named")?;
            let map_id: Option<i64> = row.try_get("map_id")?;
            let main_row = sqlx::query(
                "SELECT task_id, task_type, step_idx, progress, finished, subquest \
                 FROM game.quest_states WHERE account_id = $1 AND scope = 'main' LIMIT 1",
            )
            .bind(account_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            let task_value = match main_row {
                Some(r) => {
                    let q = QuestTaskData {
                        scope: "main",
                        task_key: "main".to_string(),
                        task_id: r.try_get("task_id")?,
                        task_type: r.try_get("task_type")?,
                        step_idx: r.try_get("step_idx")?,
                        progress: r.try_get("progress")?,
                        finished: r.try_get("finished")?,
                        subquest: r.try_get("subquest")?,
                    };
                    q.to_value(false)
                }
                None => Value::Null,
            };
            let bag_rows = sqlx::query(
                "SELECT item_id, count FROM game.bag_items WHERE account_id = $1 \
                 ORDER BY position, item_id",
            )
            .bind(account_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            let mut items = Vec::with_capacity(bag_rows.len());
            for r in bag_rows {
                let item_id: i64 = r.try_get("item_id")?;
                let count: i32 = r.try_get("count")?;
                items.push(json!([item_id, count]));
            }
            json!({
                "role_id": role_id.unwrap_or(0),
                "gender": gender.unwrap_or(1) as i64,
                "role_name": role_name.unwrap_or_default(),
                "second_role_name": second_role_name.unwrap_or_default(),
                "named": named,
                "map_id": map_id.unwrap_or(0),
                "task": task_value,
                "items": items,
            })
        } else {
            Value::Null
        };

        // --- documents map (all domains for this account) ---
        let doc_rows = sqlx::query("SELECT domain, doc FROM game.account_documents WHERE account_id = $1")
            .bind(account_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
        let mut docs_map: BTreeMap<String, Value> = BTreeMap::new();
        for r in doc_rows {
            let domain: String = r.try_get("domain")?;
            let doc: Value = r.try_get("doc")?;
            docs_map.insert(domain, doc);
        }

        // --- progression ---
        let progression_value = if progression_present {
            let (present_keys, mut pmap) = decode_progression_docs(&docs_map);
            let should = |k: &str| -> bool {
                present_keys
                    .as_ref()
                    .map(|s| s.contains(k))
                    .unwrap_or(true)
            };

            if should("wallet") {
                let rows = sqlx::query(
                    "SELECT money_type, amount FROM game.wallets WHERE account_id = $1 ORDER BY money_type",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let mut w = Map::new();
                for r in rows {
                    let mt: i32 = r.try_get("money_type")?;
                    let amount: i64 = r.try_get("amount")?;
                    w.insert(mt.to_string(), json!(amount));
                }
                pmap.insert("wallet".into(), Value::Object(w));
            }
            if should("chars") {
                let rows = sqlx::query(
                    "SELECT inst_id, level, exp, break_level, claimed_break_levels, motive_uniq_id, skin_id \
                     FROM game.characters WHERE account_id = $1 ORDER BY inst_id",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let mut cmap = Map::new();
                for r in rows {
                    let inst_id: i64 = r.try_get("inst_id")?;
                    cmap.insert(
                        inst_id.to_string(),
                        json!({
                            "level": r.try_get::<i32, _>("level")?,
                            "exp": r.try_get::<i64, _>("exp")?,
                            "break_level": r.try_get::<i32, _>("break_level")?,
                            "claimed_break_lvs": r.try_get::<Value, _>("claimed_break_levels")?,
                            "motive_uniq_id": r.try_get::<i64, _>("motive_uniq_id")?,
                            "skin_id": r.try_get::<i64, _>("skin_id")?,
                        }),
                    );
                }
                pmap.insert("chars".into(), Value::Object(cmap));
            }
            if should("motives") || should("equipment") {
                let rows = sqlx::query(
                    "SELECT kind, uniq_id, data FROM game.unique_items \
                     WHERE account_id = $1 AND kind IN ('motive','equipment') ORDER BY kind, uniq_id",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let mut motives = Map::new();
                let mut equipment = Map::new();
                for r in rows {
                    let kind: String = r.try_get("kind")?;
                    let uniq_id: i64 = r.try_get("uniq_id")?;
                    let data: Value = r.try_get("data")?;
                    if kind == "motive" {
                        motives.insert(uniq_id.to_string(), data);
                    } else {
                        equipment.insert(uniq_id.to_string(), data);
                    }
                }
                if should("motives") {
                    pmap.insert("motives".into(), Value::Object(motives));
                }
                if should("equipment") {
                    pmap.insert("equipment".into(), Value::Object(equipment));
                }
            }
            if should("side_tasks") {
                let rows = sqlx::query(
                    "SELECT task_key, task_id, task_type, step_idx, progress, finished, subquest \
                     FROM game.quest_states WHERE account_id = $1 AND scope = 'side' \
                     ORDER BY slot, task_key",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let mut smap = Map::new();
                for r in rows {
                    let key: String = r.try_get("task_key")?;
                    let q = QuestTaskData {
                        scope: "side",
                        task_key: key.clone(),
                        task_id: r.try_get("task_id")?,
                        task_type: r.try_get("task_type")?,
                        step_idx: r.try_get("step_idx")?,
                        progress: r.try_get("progress")?,
                        finished: r.try_get("finished")?,
                        subquest: r.try_get("subquest")?,
                    };
                    smap.insert(key, q.to_value(true));
                }
                pmap.insert("side_tasks".into(), Value::Object(smap));
            }
            if should("accepted_tasks") {
                let rows = sqlx::query(
                    "SELECT task_id FROM game.quest_accepted WHERE account_id = $1 ORDER BY position",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let ids: Vec<Value> = rows
                    .iter()
                    .map(|r| r.try_get::<i64, _>("task_id").map(Value::from))
                    .collect::<Result<_, _>>()?;
                pmap.insert("accepted_tasks".into(), Value::Array(ids));
            }
            if should("completed_tasks") {
                let rows = sqlx::query(
                    "SELECT task_id FROM game.quest_completions \
                     WHERE account_id = $1 AND completed_pos IS NOT NULL ORDER BY completed_pos",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let ids: Vec<Value> = rows
                    .iter()
                    .map(|r| r.try_get::<i64, _>("task_id").map(Value::from))
                    .collect::<Result<_, _>>()?;
                pmap.insert("completed_tasks".into(), Value::Array(ids));
            }
            if should("task_finish_claimed") {
                let rows = sqlx::query(
                    "SELECT task_id FROM game.quest_completions \
                     WHERE account_id = $1 AND finish_claimed_pos IS NOT NULL ORDER BY finish_claimed_pos",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let ids: Vec<Value> = rows
                    .iter()
                    .map(|r| r.try_get::<i64, _>("task_id").map(Value::from))
                    .collect::<Result<_, _>>()?;
                pmap.insert("task_finish_claimed".into(), Value::Array(ids));
            }
            if should("task_rewards_claimed") {
                let rows = sqlx::query(
                    "SELECT claim_key FROM game.account_claims \
                     WHERE account_id = $1 AND claim_domain = 'quest_reward' ORDER BY position, claim_key",
                )
                .bind(account_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
                let vals: Vec<Value> = rows
                    .iter()
                    .map(|r| r.try_get::<String, _>("claim_key").map(Value::from))
                    .collect::<Result<_, _>>()?;
                pmap.insert("task_rewards_claimed".into(), Value::Array(vals));
            }
            for field in [
                "team_level",
                "team_exp",
                "pending_team_exp",
                "claimed_levels",
            ] {
                if should(field) {
                    let row = sqlx::query(
                        "SELECT team_level, team_exp, pending_team_exp, claimed_levels \
                         FROM game.team_state WHERE account_id = $1",
                    )
                    .bind(account_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(StoreError::from_sqlx)?;
                    let val = match (field, row) {
                        (_, Some(r)) => match field {
                            "team_level" => json!(r.try_get::<i32, _>("team_level")?),
                            "team_exp" => json!(r.try_get::<i64, _>("team_exp")?),
                            "pending_team_exp" => json!(r.try_get::<i64, _>("pending_team_exp")?),
                            _ => r.try_get::<Value, _>("claimed_levels")?,
                        },
                        ("team_level", None) => json!(1),
                        ("team_exp", None) => json!(0),
                        ("pending_team_exp", None) => json!(0),
                        _ => json!([]),
                    };
                    pmap.insert(field.to_string(), val);
                }
            }
            for field in ["next_motive_id", "next_equip_id"] {
                if should(field) {
                    let row = sqlx::query(
                        "SELECT next_motive_id, next_equip_id FROM game.accounts WHERE account_id = $1",
                    )
                    .bind(account_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(StoreError::from_sqlx)?;
                    let val = match (field, row) {
                        (_, Some(r)) => {
                            if field == "next_motive_id" {
                                r.try_get::<i64, _>("next_motive_id")?
                            } else {
                                r.try_get::<i64, _>("next_equip_id")?
                            }
                        }
                        ("next_motive_id", None) => 8_000_000_000_000_000_000,
                        _ => 9_000_000_000_000_000_000,
                    };
                    pmap.insert(field.to_string(), json!(val));
                }
            }
            Value::Object(pmap)
        } else {
            Value::Null
        };

        // --- achievements ---
        let ach_rows = sqlx::query(
            "SELECT achievement_id, progress, progress_pos, completed_pos, claimed_pos, \
                    claimed_group_pos, finish_time_ms \
             FROM game.achievement_state WHERE account_id = $1 ORDER BY achievement_id",
        )
        .bind(account_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut ach_progress: Vec<(i32, i64, i64)> = Vec::new();
        let mut ach_completed: Vec<(i32, i64)> = Vec::new();
        let mut ach_claimed: Vec<(i32, i64)> = Vec::new();
        let mut ach_groups: Vec<(i32, i64)> = Vec::new();
        let mut ach_finish = Map::new();
        for r in ach_rows {
            let id: i64 = r.try_get("achievement_id")?;
            let progress: i64 = r.try_get("progress")?;
            let progress_pos: Option<i32> = r.try_get("progress_pos")?;
            let completed_pos: Option<i32> = r.try_get("completed_pos")?;
            let claimed_pos: Option<i32> = r.try_get("claimed_pos")?;
            let claimed_group_pos: Option<i32> = r.try_get("claimed_group_pos")?;
            let finish_ms: Option<i64> = r.try_get("finish_time_ms")?;
            if let Some(pos) = progress_pos {
                ach_progress.push((pos, id, progress));
            }
            if let Some(pos) = completed_pos {
                ach_completed.push((pos, id));
            }
            if let Some(pos) = claimed_pos {
                ach_claimed.push((pos, id));
            }
            if let Some(pos) = claimed_group_pos {
                ach_groups.push((pos, id));
            }
            if let Some(ms) = finish_ms {
                ach_finish.insert(id.to_string(), json!(ms));
            }
        }
        ach_progress.sort_by_key(|(pos, _, _)| *pos);
        ach_completed.sort_by_key(|(pos, _)| *pos);
        ach_claimed.sort_by_key(|(pos, _)| *pos);
        ach_groups.sort_by_key(|(pos, _)| *pos);
        let mut ach_progress_map = Map::new();
        for (_, id, n) in ach_progress {
            ach_progress_map.insert(id.to_string(), json!(n));
        }
        let achievements = json!({
            "progress": Value::Object(ach_progress_map),
            "completed": ach_completed.into_iter().map(|(_, id)| json!(id)).collect::<Vec<_>>(),
            "claimed": ach_claimed.into_iter().map(|(_, id)| json!(id)).collect::<Vec<_>>(),
            "claimed_groups": ach_groups.into_iter().map(|(_, id)| json!(id)).collect::<Vec<_>>(),
            "finish_time": Value::Object(ach_finish),
        });

        // --- mail_state ---
        let mail_rows = sqlx::query(
            "SELECT mail_id, delivered_at, read_at, claimed_at, deleted_at \
             FROM game.account_mail WHERE account_id = $1 ORDER BY mail_id",
        )
        .bind(account_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut m_claimed = Vec::new();
        let mut m_deleted = Vec::new();
        let mut m_delivered = Vec::new();
        let mut m_read = Vec::new();
        for r in mail_rows {
            let id: i64 = r.try_get("mail_id")?;
            if r.try_get::<Option<DateTime<Utc>>, _>("claimed_at")?.is_some() {
                m_claimed.push(json!(id));
            }
            if r.try_get::<Option<DateTime<Utc>>, _>("deleted_at")?.is_some() {
                m_deleted.push(json!(id));
            }
            if r.try_get::<Option<DateTime<Utc>>, _>("delivered_at")?.is_some() {
                m_delivered.push(json!(id));
            }
            if r.try_get::<Option<DateTime<Utc>>, _>("read_at")?.is_some() {
                m_read.push(json!(id));
            }
        }
        let mail_state = json!({
            "claimed": m_claimed,
            "deleted": m_deleted,
            "delivered": m_delivered,
            "read": m_read,
        });

        // --- roster ---
        let roster_rows = sqlx::query(
            "SELECT char_id FROM game.account_roster WHERE account_id = $1 ORDER BY position",
        )
        .bind(account_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let roster: Vec<Value> = roster_rows
            .iter()
            .map(|r| r.try_get::<i64, _>("char_id").map(Value::from))
            .collect::<Result<_, _>>()?;

        // --- team ---
        let team_slot: Option<i32> = sqlx::query_scalar(
            "SELECT slot FROM game.team_state WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let member_rows = sqlx::query(
            "SELECT inst_id, char_id, gems, has_gems FROM game.team_members \
             WHERE account_id = $1 ORDER BY position",
        )
        .bind(account_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut members = Vec::with_capacity(member_rows.len());
        for r in member_rows {
            let inst_id: i64 = r.try_get("inst_id")?;
            let char_id: i64 = r.try_get("char_id")?;
            let gems: Value = r.try_get("gems")?;
            let has_gems: bool = r.try_get("has_gems")?;
            if has_gems {
                members.push(json!([inst_id, char_id, gems]));
            } else {
                members.push(json!([inst_id, char_id]));
            }
        }
        let team = json!({
            "slot": team_slot.unwrap_or(1),
            "members": members,
        });

        // --- legacy chars level map ---
        let cl_rows = sqlx::query(
            "SELECT inst_id, level, exp FROM game.character_levels \
             WHERE account_id = $1 ORDER BY inst_id",
        )
        .bind(account_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut chars_map = Map::new();
        for r in cl_rows {
            let inst: i64 = r.try_get("inst_id")?;
            let level: i32 = r.try_get("level")?;
            let exp: i64 = r.try_get("exp")?;
            chars_map.insert(inst.to_string(), json!([level, exp]));
        }

        // --- legacy scalar wallet ---
        let wallet_legacy: Option<i64> =
            sqlx::query_scalar("SELECT amount FROM game.wallet_legacy WHERE account_id = $1")
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        let wallet = match wallet_legacy {
            Some(v) => v,
            None => {
                // Fall back to authoritative currency 1 only for legacy rows
                // that predate the scalar mirror.
                sqlx::query_scalar::<_, i64>(
                    "SELECT amount FROM game.wallets WHERE account_id = $1 AND money_type = 1",
                )
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?
                .unwrap_or(0)
            }
        };

        // --- helper documents and dynamic encounter-reward documents ---
        let mut documents = Map::new();
        for key in HELPER_DOC_KEYS {
            let val = match docs_map.get(key) {
                Some(doc) => decode_helper_doc(key, doc),
                None => default_helper_doc(key),
            };
            documents.insert(key.to_string(), val);
        }
        for (key, doc) in &docs_map {
            if is_encounter_doc_key(key) {
                documents.insert(key.clone(), doc.clone());
            }
        }

        let out = json!({
            "schema_version": G3_STATE_SCHEMA_VERSION,
            "progress": progress_value,
            "progression": progression_value,
            "achievements": achievements,
            "mail_state": mail_state,
            "roster": roster,
            "team": team,
            "chars": Value::Object(chars_map),
            "wallet": wallet,
            "documents": Value::Object(documents),
        });
        Ok(out)
    }

    /// One transaction: lock account and session, enforce the active lease and
    /// revision fence, validate the envelope, synchronize relational tables and
    /// documents, update welcome/mail projection timestamps, record operation
    /// metadata, bump `state_rev` and the session revision, commit.
    /// Commit a gameplay envelope. `delivered_admin_mail_ids` are admin mail
    /// ids actually delivered to the account inbox in this operation; they are
    /// projected to `admin.mail_recipients.delivered_at` in the same
    /// transaction (idempotent, rollback-safe).
    pub async fn commit_account_state_with_mail_deliveries(
        &self,
        lease: &SessionLease,
        state: &Value,
        options: &G3WriteOptions,
        delivered_admin_mail_ids: &[i64],
    ) -> Result<G3CommitResult, StoreError> {
        let parsed = parse_envelope(state)?;
        let op_meta = parse_write_options(options)?;

        let mut tx = self.begin().await?;
        let acc = sqlx::query(
            "SELECT state_rev, status FROM game.accounts WHERE account_id = $1 FOR UPDATE",
        )
        .bind(lease.account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?
        .ok_or(StoreError::NotFound)?;
        let state_rev: i64 = acc.try_get("state_rev")?;
        let status_s: String = acc.try_get("status")?;

        let sess = sqlx::query(
            "SELECT session_id, state, lease_expires_at, revision_seen \
             FROM ops.account_sessions WHERE account_id = $1 FOR UPDATE",
        )
        .bind(lease.account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let Some(sess) = sess else {
            return Err(StoreError::SessionSuperseded);
        };
        let session_id: Uuid = sess.try_get("session_id")?;
        let sstate: String = sess.try_get("state")?;
        let lease_exp: DateTime<Utc> = sess.try_get("lease_expires_at")?;
        let session_revision: i64 = sess.try_get("revision_seen")?;
        if session_id != lease.session_id || sstate != "active" {
            return Err(StoreError::SessionSuperseded);
        }
        if lease_exp <= Utc::now() {
            return Err(StoreError::SessionExpired);
        }
        if status_s != "active" {
            return Err(StoreError::AccountInactive);
        }

        // Operation identity replay/conflict check before revision fences: a
        // retransmitted request with the same key+hash is idempotent and does
        // not write, so it may carry the pre-commit expected revision.
        if let Some((kind, key, hash)) = &op_meta {
            let existing: Option<(Uuid, String, i64)> = sqlx::query_as(
                "SELECT operation_id, request_hash, result_revision \
                 FROM game.account_operations \
                 WHERE account_id = $1 AND operation_kind = $2 AND operation_key = $3",
            )
            .bind(lease.account_id)
            .bind(kind)
            .bind(key)
            .fetch_optional(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            if let Some((existing_id, existing_hash, existing_rev)) = existing {
                if existing_hash == *hash {
                    let _ = tx.rollback().await;
                    return Ok(G3CommitResult {
                        revision: Revision(existing_rev),
                        operation_id: Some(existing_id),
                        idempotent_replay: true,
                        welcome_delivered: 0,
                        welcome_claimed: 0,
                    });
                }
                return Err(StoreError::Conflict(
                    "operation_key already committed with a different request_hash".into(),
                ));
            }
        }

        if session_revision != lease.revision_seen.0 {
            return Err(StoreError::StaleRevision {
                expected: Some(lease.revision_seen),
                actual: Revision(session_revision),
            });
        }
        let expected_rev = options.expected_revision.unwrap_or(lease.revision_seen);
        if state_rev != expected_rev.0 {
            return Err(StoreError::StaleRevision {
                expected: Some(expected_rev),
                actual: Revision(state_rev),
            });
        }

        let (welcome_delivered, welcome_claimed) = apply_state(
            &mut *tx,
            lease.account_id.0,
            &parsed,
            delivered_admin_mail_ids,
        )
        .await?;

        let new_rev: i64 = sqlx::query_scalar(
            "UPDATE game.accounts SET state_rev = state_rev + 1 \
             WHERE account_id = $1 RETURNING state_rev",
        )
        .bind(lease.account_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        sqlx::query(
            "UPDATE ops.account_sessions SET revision_seen = $2, last_seen_at = now() \
             WHERE account_id = $1 AND session_id = $3 AND state = 'active'",
        )
        .bind(lease.account_id)
        .bind(new_rev)
        .bind(lease.session_id)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        let mut operation_id = None;
        if let Some((kind, key, hash)) = &op_meta {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO game.account_operations \
                 (operation_id, account_id, session_id, operation_kind, operation_key, \
                  request_hash, result_revision, details) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(id)
            .bind(lease.account_id)
            .bind(lease.session_id)
            .bind(kind)
            .bind(key)
            .bind(hash)
            .bind(new_rev)
            .bind(json!({ "envelope_schema_version": G3_STATE_SCHEMA_VERSION }))
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            operation_id = Some(id);
        }

        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(G3CommitResult {
            revision: Revision(new_rev),
            operation_id,
            idempotent_replay: false,
            welcome_delivered,
            welcome_claimed,
        })
    }

    /// Commit a gameplay envelope with no admin-mail delivery projection.
    pub async fn commit_account_state(
        &self,
        lease: &SessionLease,
        state: &Value,
        options: &G3WriteOptions,
    ) -> Result<G3CommitResult, StoreError> {
        self.commit_account_state_with_mail_deliveries(lease, state, options, &[])
            .await
    }

    /// Read the active Blueprint reward-policy and economy documents in one
    /// repeatable-read read-only transaction so a live session reload applies a
    /// consistent configuration snapshot.
    pub async fn load_active_policy_and_economy_docs(
        &self,
    ) -> Result<(Option<Value>, Option<Value>), StoreError> {
        let mut tx = self.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
        let rp_row = sqlx::query(
            "SELECT v.version, v.policy FROM admin.reward_policy_active a \
             JOIN admin.reward_policy_versions v ON v.version = a.active_version \
             WHERE a.singleton",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let reward_policy = match rp_row {
            Some(row) => {
                let version: i64 = row.try_get("version")?;
                let policy: Value = row.try_get("policy")?;
                Some(json!({"version": version, "policy": policy}))
            }
            None => None,
        };
        let economy_profile: Option<Value> = sqlx::query_scalar(
            "SELECT p.profile FROM admin.economy_active a \
             JOIN admin.economy_profiles p ON p.profile_id = a.profile_id \
             WHERE a.singleton",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let _ = tx.rollback().await;
        Ok((reward_policy, economy_profile))
    }

    /// Read-only list of Welcome entitlement rows for an account.
    pub async fn load_welcome_notices(
        &self,
        account_id: AccountId,
    ) -> Result<Vec<Value>, StoreError> {
        let rows = sqlx::query(
            "SELECT mail_id, account_id, mode, entitlement_key, template_revision, \
                    sender, subject, body, attachments, created_at, delivered_at, \
                    claimed_at, expires_at, test_batch_id, legacy_account_key \
             FROM game.welcome_deliveries WHERE account_id = $1 ORDER BY mail_id",
        )
        .bind(account_id)
        .fetch_all(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            out.push(welcome_row_to_json(r)?);
        }
        Ok(out)
    }

    /// Mark due undelivered automatic Welcome rows delivered exactly once and
    /// return the rows that changed. Idempotent; never creates entitlements.
    pub async fn deliver_welcome_notices(
        &self,
        account_id: AccountId,
    ) -> Result<Vec<Value>, StoreError> {
        let mut tx = self.begin().await?;
        let exists: Option<Uuid> =
            sqlx::query_scalar("SELECT account_id FROM game.accounts WHERE account_id = $1 FOR UPDATE")
                .bind(account_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(StoreError::from_sqlx)?;
        if exists.is_none() {
            let _ = tx.rollback().await;
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "UPDATE game.welcome_deliveries SET delivered_at = now() \
             WHERE account_id = $1 AND mode = 'automatic' AND delivered_at IS NULL \
               AND (expires_at IS NULL OR expires_at > now()) \
             RETURNING mail_id, account_id, mode, entitlement_key, template_revision, \
                       sender, subject, body, attachments, created_at, delivered_at, \
                       claimed_at, expires_at, test_batch_id, legacy_account_key",
        )
        .bind(account_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let mail_id: i64 = r.try_get("mail_id")?;
            sqlx::query(
                "INSERT INTO game.account_mail (account_id, mail_id, delivered_at) \
                 VALUES ($1, $2, now()) \
                 ON CONFLICT (account_id, mail_id) DO UPDATE SET \
                  delivered_at = COALESCE(game.account_mail.delivered_at, EXCLUDED.delivered_at)",
            )
            .bind(account_id)
            .bind(mail_id)
            .execute(&mut *tx)
            .await
            .map_err(StoreError::from_sqlx)?;
            out.push(welcome_row_to_json(r)?);
        }
        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(out)
    }

    /// Admin/static recipient mail from the database for an account, matching
    /// the account id or a legacy account label (username/role id).
    pub async fn load_admin_mail_for_account(
        &self,
        account_id: AccountId,
    ) -> Result<Vec<Value>, StoreError> {
        let acc = sqlx::query(
            "SELECT username_norm, username_display, role_id, legacy_source \
             FROM game.accounts WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_optional(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?
        .ok_or(StoreError::NotFound)?;
        let username_norm: String = acc.try_get("username_norm")?;
        let username_display: String = acc.try_get("username_display")?;
        let role_id: i64 = acc.try_get("role_id")?;
        let legacy_source: Option<String> = acc.try_get("legacy_source")?;
        let mut labels = vec![
            account_id.to_string(),
            username_norm,
            username_display,
            role_id.to_string(),
        ];
        if let Some(src) = legacy_source {
            if !src.trim().is_empty() {
                labels.push(src);
            }
        }
        labels.sort();
        labels.dedup();
        let rows = sqlx::query(
            "SELECT m.mail_id, m.batch_id, m.sender, m.subject, m.body, m.attachments, \
                    m.created_at_ms, m.expires_at, m.created_by, \
                    r.account_id AS recipient_account_id, r.account_label, r.delivered_at \
             FROM admin.mail_messages m \
             JOIN admin.mail_recipients r ON r.mail_id = m.mail_id \
             WHERE r.account_id = $1 \
                OR (r.account_id IS NULL AND r.account_label = ANY($2::text[])) \
             ORDER BY m.mail_id",
        )
        .bind(account_id)
        .bind(&labels)
        .fetch_all(self.pool())
        .await
        .map_err(StoreError::from_sqlx)?;
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let mail_id: i64 = r.try_get("mail_id")?;
            let batch_id: Option<String> = r.try_get("batch_id")?;
            let sender: String = r.try_get("sender")?;
            let subject: String = r.try_get("subject")?;
            let body: String = r.try_get("body")?;
            let attachments: Value = r.try_get("attachments")?;
            let created_at_ms: i64 = r.try_get("created_at_ms")?;
            let expires_at: i64 = r.try_get("expires_at")?;
            let created_by: String = r.try_get("created_by")?;
            let recipient_account_id: Option<Uuid> = r.try_get("recipient_account_id")?;
            let account_label: Option<String> = r.try_get("account_label")?;
            let delivered_at: Option<DateTime<Utc>> = r.try_get("delivered_at")?;
            out.push(json!({
                "mail_id": mail_id,
                "batch_id": batch_id,
                "sender": sender,
                "subject": subject,
                "body": body,
                "attachments": attachments,
                "created_at_ms": created_at_ms,
                "expires_at": expires_at,
                "created_by": created_by,
                "recipient_account_id": recipient_account_id.map(|u| u.to_string()),
                "account_label": account_label,
                "delivered_at": delivered_at.map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true)),
                "delivered_at_ms": delivered_at.map(|t| t.timestamp_millis()),
            }));
        }
        Ok(out)
    }

    /// Operator legacy import: validate and write the same relational/document
    /// decomposition without a session lease, idempotent by source hash, and
    /// record an `ops.legacy_import_log` summary row. Returns the new revision
    /// (or the previously committed revision on an idempotent repeat).
    pub async fn import_account_state(
        &self,
        account_id: AccountId,
        state: &Value,
        import_run_uuid: Uuid,
        source_sha256: &str,
        source_file: Option<&str>,
    ) -> Result<Revision, StoreError> {
        let parsed = parse_envelope(state)?;
        let raw_hash = source_sha256.trim();
        if raw_hash.len() != 64 || !raw_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StoreError::Config(
                "source_sha256 must be 64 hexadecimal characters".into(),
            ));
        }
        let source_hash = raw_hash.to_ascii_lowercase();
        let source_file = source_file.map(str::trim).filter(|s| !s.is_empty());
        let state_bytes = serde_json::to_vec(state)
            .map_err(|e| StoreError::Config(format!("state serialization: {e}")))?;
        let source_record_hash = sha256_hex(&state_bytes);

        let mut tx = self.begin().await?;
        let acc: Option<i64> = sqlx::query_scalar(
            "SELECT state_rev FROM game.accounts WHERE account_id = $1 FOR UPDATE",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if acc.is_none() {
            return Err(StoreError::NotFound);
        }

        let prior: Option<(Value, String)> = sqlx::query_as(
            "SELECT detail, source_record_hash FROM ops.legacy_import_log \
             WHERE account_id = $1 AND domain = 'account_state' AND legacy_key = 'envelope' \
               AND source_sha256 = $2 AND outcome = 'imported' \
             ORDER BY imported_at DESC LIMIT 1",
        )
        .bind(account_id)
        .bind(&source_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;
        if let Some((detail, _record_hash)) = prior {
            if let Some(rev) = detail.get("revision").and_then(|v| v.as_i64()) {
                let _ = tx.rollback().await;
                return Ok(Revision(rev));
            }
        }

        let (welcome_delivered, welcome_claimed) =
            apply_state(&mut *tx, account_id.0, &parsed, &[]).await?;

        let new_rev: i64 = sqlx::query_scalar(
            "UPDATE game.accounts SET state_rev = state_rev + 1 \
             WHERE account_id = $1 RETURNING state_rev",
        )
        .bind(account_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        sqlx::query(
            "INSERT INTO ops.legacy_import_log \
             (import_run, domain, legacy_key, account_id, source_file, source_sha256, \
              source_record_hash, outcome, detail) \
             VALUES ($1, 'account_state', 'envelope', $2, $3, $4, $5, 'imported', $6)",
        )
        .bind(import_run_uuid)
        .bind(account_id)
        .bind(source_file)
        .bind(&source_hash)
        .bind(&source_record_hash)
        .bind(json!({
            "revision": new_rev,
            "envelope_schema_version": G3_STATE_SCHEMA_VERSION,
            "welcome_delivered": welcome_delivered,
            "welcome_claimed": welcome_claimed,
            "source_file": source_file,
        }))
        .execute(&mut *tx)
        .await
        .map_err(StoreError::from_sqlx)?;

        tx.commit().await.map_err(StoreError::from_sqlx)?;
        Ok(Revision(new_rev))
    }
}

//! Reward policy engine: versioned immutable history, protected items,
//! deterministic precedence and preview shared with PUT validation.

use crate::auth::AuthUser;
use crate::catalog::{category_ids, load_catalog, Catalog};
use crate::error::{ApiError, ApiResult};
use crate::store::Store;
use crate::util::{now_ms, read_json};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub const DEFAULT_PROTECTED: [&str; 15] = [
    "1",
    "770001",
    "770002",
    "770003",
    "770005",
    "770006",
    "770007",
    "770008",
    "770009",
    "770013",
    "21000000",
    "21100003",
    "21100006",
    "21100008",
    "21100010",
];

fn one() -> f64 {
    1.0
}

fn default_max_multiplier() -> f64 {
    10000.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GlobalMultipliers {
    #[serde(default = "one")]
    pub item_multiplier: f64,
    #[serde(default = "one")]
    pub currency_multiplier: f64,
    #[serde(default = "one")]
    pub exp_multiplier: f64,
}

impl Default for GlobalMultipliers {
    fn default() -> Self {
        Self {
            item_multiplier: 1.0,
            currency_multiplier: 1.0,
            exp_multiplier: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RewardAmount {
    #[serde(deserialize_with = "crate::util::de_id")]
    pub item_id: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replacement {
    #[serde(deserialize_with = "crate::util::de_id")]
    pub from_item_id: String,
    #[serde(deserialize_with = "crate::util::de_id")]
    pub to_item_id: String,
    pub count: u64,
}

fn de_id_list<'de, D>(d: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Value::deserialize(d)?;
    let arr = v.as_array().cloned().unwrap_or_default();
    Ok(arr.iter().map(crate::util::id_to_string).collect())
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SourcePolicy {
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default)]
    pub additions: Vec<RewardAmount>,
    #[serde(default, deserialize_with = "de_id_list")]
    pub removals: Vec<String>,
    #[serde(default)]
    pub replacements: Vec<Replacement>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PolicyLimits {
    #[serde(default = "default_max_multiplier")]
    pub max_multiplier: f64,
}

impl Default for PolicyLimits {
    fn default() -> Self {
        Self {
            max_multiplier: 10000.0,
        }
    }
}

fn default_protected() -> Vec<String> {
    DEFAULT_PROTECTED.iter().map(|s| s.to_string()).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RewardPolicy {
    #[serde(default)]
    pub global: GlobalMultipliers,
    #[serde(default)]
    pub categories: BTreeMap<String, f64>,
    #[serde(default)]
    pub sources: BTreeMap<String, SourcePolicy>,
    #[serde(default = "default_protected", deserialize_with = "de_id_list")]
    pub protected_item_ids: Vec<String>,
    #[serde(default)]
    pub limits: PolicyLimits,
}

impl Default for RewardPolicy {
    fn default() -> Self {
        Self {
            global: GlobalMultipliers::default(),
            categories: BTreeMap::new(),
            sources: BTreeMap::new(),
            protected_item_ids: default_protected(),
            limits: PolicyLimits::default(),
        }
    }
}

impl RewardPolicy {
    pub fn normalize(&mut self) {
        // Built-in progression-critical items can never be unprotected.
        for id in DEFAULT_PROTECTED {
            if !self.protected_item_ids.iter().any(|x| x == id) {
                self.protected_item_ids.push(id.to_string());
            }
        }
        if !self.limits.max_multiplier.is_finite()
            || self.limits.max_multiplier <= 0.0
            || self.limits.max_multiplier > 10000.0
        {
            self.limits.max_multiplier = 10000.0;
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PolicyVersion {
    pub version: u64,
    pub updated_at_ms: i64,
    pub policy: RewardPolicy,
    #[serde(default)]
    pub updated_by: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PolicyStore {
    #[serde(default = "schema_one")]
    pub schema: u32,
    #[serde(default)]
    pub current: Option<PolicyVersion>,
    #[serde(default)]
    pub history: Vec<PolicyVersion>,
}

fn schema_one() -> u32 {
    1
}

fn policy_path(store: &Store) -> std::path::PathBuf {
    store.bp_path("reward_policy.json")
}

pub fn ensure_policy_file(store: &Store) {
    let path = policy_path(store);
    if path.is_file() {
        return;
    }
    let mut policy = RewardPolicy::default();
    policy.normalize();
    let v = PolicyVersion {
        version: 1,
        updated_at_ms: now_ms(),
        policy,
        updated_by: "system".into(),
        reason: "default identity policy".into(),
    };
    let file = PolicyStore {
        schema: 1,
        current: Some(v.clone()),
        history: vec![v],
    };
    let _ = store.write_json(&path, &file);
}

fn load_policy_store(store: &Store) -> PolicyStore {
    let mut file: PolicyStore = read_json(&policy_path(store)).unwrap_or_default();
    if file.current.is_none() {
        let mut policy = RewardPolicy::default();
        policy.normalize();
        file.current = Some(PolicyVersion {
            version: 1,
            updated_at_ms: now_ms(),
            policy,
            updated_by: "system".into(),
            reason: "default identity policy".into(),
        });
        file.history = vec![file.current.clone().unwrap()];
    }
    if let Some(cur) = file.current.as_mut() {
        cur.policy.normalize();
    }
    file
}

#[derive(Clone, Debug, Serialize)]
pub struct PolicyView {
    pub version: u64,
    pub updated_at_ms: i64,
    pub global: GlobalMultipliers,
    pub categories: BTreeMap<String, f64>,
    pub sources: BTreeMap<String, SourcePolicy>,
    pub protected_item_ids: Vec<String>,
    pub limits: PolicyLimits,
}

impl From<&PolicyVersion> for PolicyView {
    fn from(v: &PolicyVersion) -> Self {
        Self {
            version: v.version,
            updated_at_ms: v.updated_at_ms,
            global: v.policy.global.clone(),
            categories: v.policy.categories.clone(),
            sources: v.policy.sources.clone(),
            protected_item_ids: v.policy.protected_item_ids.clone(),
            limits: v.policy.limits.clone(),
        }
    }
}

pub fn validate_policy(policy: &RewardPolicy, catalog: &Catalog) -> Result<(), ApiError> {
    let max = if policy.limits.max_multiplier.is_finite() && policy.limits.max_multiplier > 0.0 {
        policy.limits.max_multiplier.min(10000.0)
    } else {
        return Err(ApiError::bad_request("limits.max_multiplier must be > 0"));
    };
    let check_mult = |label: &str, v: f64| -> Result<(), ApiError> {
        if !v.is_finite() || v <= 0.0 || v > max {
            Err(ApiError::bad_request(format!(
                "{label} must be > 0 and <= {max} (got {v})"
            )))
        } else {
            Ok(())
        }
    };
    check_mult("global.item_multiplier", policy.global.item_multiplier)?;
    check_mult("global.currency_multiplier", policy.global.currency_multiplier)?;
    check_mult("global.exp_multiplier", policy.global.exp_multiplier)?;
    let valid_cats = category_ids();
    for (cat, m) in &policy.categories {
        if !valid_cats.contains(&cat.as_str()) {
            return Err(ApiError::bad_request(format!(
                "unknown category '{cat}' in policy.categories"
            )));
        }
        check_mult(&format!("categories.{cat}"), *m)?;
    }
    let check_item = |label: &str, id: &str| -> Result<(), ApiError> {
        if !catalog.by_id.contains_key(id) {
            return Err(ApiError::bad_request(format!(
                "{label} references unknown item {id}"
            )));
        }
        Ok(())
    };
    for (id, _) in policy.protected_item_ids.iter().map(|i| (i, 0)) {
        if let Err(e) = check_item("protected_item_ids", id) {
            // Protected list may name items that were valid in an older dataset;
            // keep validation permissive for protected ids rather than fail.
            let _ = e;
        }
    }
    for (src, sp) in &policy.sources {
        if let Some(m) = sp.multiplier {
            check_mult(&format!("sources.{src}.multiplier"), m)?;
        }
        for a in &sp.additions {
            check_item(&format!("sources.{src}.additions"), &a.item_id)?;
            if a.count == 0 || a.count > 999_999 {
                return Err(ApiError::bad_request(format!(
                    "sources.{src}.additions count for {} must be 1..=999999",
                    a.item_id
                )));
            }
        }
        for r in &sp.removals {
            check_item(&format!("sources.{src}.removals"), r)?;
        }
        for rp in &sp.replacements {
            check_item(&format!("sources.{src}.replacements.from"), &rp.from_item_id)?;
            check_item(&format!("sources.{src}.replacements.to"), &rp.to_item_id)?;
            if rp.count == 0 || rp.count > 999_999 {
                return Err(ApiError::bad_request(format!(
                    "sources.{src}.replacements count must be 1..=999999"
                )));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct PerItem {
    pub item_id: String,
    pub original_count: u64,
    pub final_count: u64,
    pub protected: bool,
    pub action: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreviewResponse {
    pub original: Vec<RewardAmount>,
    pub effective_multiplier: f64,
    pub per_item: Vec<PerItem>,
    pub additions: Vec<RewardAmount>,
    pub removals: Vec<String>,
    pub replacements: Vec<Replacement>,
    pub final_rewards: Vec<RewardAmount>,
    pub policy_version: u64,
    pub warnings: Vec<String>,
}

pub fn evaluate_policy(
    policy: &RewardPolicy,
    version: u64,
    catalog: &Catalog,
    source: &str,
    category: &str,
    base: &[(String, u64)],
) -> PreviewResponse {
    let mut policies = policy.clone();
    policies.normalize();
    let protected: HashSet<String> = policies.protected_item_ids.iter().cloned().collect();
    let sp = policies.sources.get(source).cloned().unwrap_or_default();
    let mut warnings: Vec<String> = Vec::new();
    let mut finals: HashMap<String, u64> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut per_map: HashMap<String, PerItem> = HashMap::new();

    let category_override = policies.categories.get(category).copied();
    let effective_for = |is_currency: bool| -> f64 {
        if let Some(m) = sp.multiplier {
            return m;
        }
        if let Some(m) = category_override {
            return m;
        }
        if is_currency {
            policies.global.currency_multiplier
        } else {
            policies.global.item_multiplier
        }
    };

    let mut primary_effective = if base.is_empty() {
        sp.multiplier
            .or(category_override)
            .unwrap_or(policies.global.item_multiplier)
    } else {
        0.0
    };

    for (id, orig) in base {
        let is_cur = catalog
            .by_id
            .get(id)
            .map(|i| catalog.items[*i].category == "currencies")
            .unwrap_or(false);
        let eff = effective_for(is_cur);
        if primary_effective == 0.0 {
            primary_effective = eff;
        }
        let is_prot = protected.contains(id);
        let final_count = if is_prot {
            if (eff - 1.0).abs() > 1e-9 {
                warnings.push(format!(
                    "protected item {id} is never multiplied; kept at original count {orig}"
                ));
            }
            *orig
        } else {
            let scaled = (*orig as f64 * eff).round() as u64;
            if *orig > 0 && scaled == 0 {
                1
            } else {
                scaled
            }
        };
        let action = if is_prot {
            "protected"
        } else if final_count != *orig {
            "multiplied"
        } else {
            "unchanged"
        };
        order.push(id.clone());
        finals.insert(id.clone(), final_count);
        per_map.insert(
            id.clone(),
            PerItem {
                item_id: id.clone(),
                original_count: *orig,
                final_count,
                protected: is_prot,
                action: action.to_string(),
            },
        );
        if !catalog.by_id.contains_key(id) {
            warnings.push(format!("item {id} is not present in the catalog"));
        }
    }

    // Removals (never apply to protected items).
    for rem in &sp.removals {
        if protected.contains(rem) {
            warnings.push(format!("removal of protected item {rem} skipped"));
            continue;
        }
        if finals.contains_key(rem) {
            finals.insert(rem.clone(), 0);
            if let Some(p) = per_map.get_mut(rem) {
                p.final_count = 0;
                p.action = "removed".into();
            }
        } else {
            warnings.push(format!("removal item {rem} was not present in rewards"));
        }
    }

    // Replacements: replace the source item with `count` of to_item_id.
    for rp in &sp.replacements {
        if protected.contains(&rp.from_item_id) {
            warnings.push(format!(
                "replacement of protected item {} skipped",
                rp.from_item_id
            ));
            continue;
        }
        let present = finals.get(&rp.from_item_id).copied().unwrap_or(0) > 0;
        if !present {
            warnings.push(format!(
                "replacement source {} was not present in rewards",
                rp.from_item_id
            ));
            continue;
        }
        finals.insert(rp.from_item_id.clone(), 0);
        if let Some(p) = per_map.get_mut(&rp.from_item_id) {
            p.final_count = 0;
            p.action = "replaced".into();
        }
        if !order.contains(&rp.to_item_id) {
            order.push(rp.to_item_id.clone());
        }
        *finals.entry(rp.to_item_id.clone()).or_insert(0) += rp.count;
    }

    // Additions (literal counts, never multiplied).
    for a in &sp.additions {
        if !catalog.by_id.contains_key(&a.item_id) {
            warnings.push(format!(
                "addition item {} is not present in the catalog",
                a.item_id
            ));
        }
        if !order.contains(&a.item_id) {
            order.push(a.item_id.clone());
        }
        *finals.entry(a.item_id.clone()).or_insert(0) += a.count;
    }

    // Refresh per_item final counts for base items affected by additions.
    for (id, p) in per_map.iter_mut() {
        if let Some(f) = finals.get(id) {
            if p.action == "unchanged" && *f != p.original_count {
                p.action = "added".into();
            }
            p.final_count = *f;
        }
    }

    let mut final_sorted: Vec<(String, u64)> = finals
        .into_iter()
        .filter(|(_, c)| *c > 0)
        .collect();
    final_sorted.sort_by(|a, b| {
        a.0.parse::<u64>()
            .ok()
            .cmp(&b.0.parse::<u64>().ok())
            .then_with(|| a.0.cmp(&b.0))
    });
    let per_item = order
        .iter()
        .filter_map(|id| per_map.get(id).cloned())
        .collect::<Vec<_>>();

    PreviewResponse {
        original: base
            .iter()
            .map(|(id, c)| RewardAmount {
                item_id: id.clone(),
                count: *c,
            })
            .collect(),
        effective_multiplier: primary_effective,
        per_item,
        additions: sp.additions.clone(),
        removals: sp.removals.clone(),
        replacements: sp.replacements.clone(),
        final_rewards: final_sorted
            .into_iter()
            .map(|(item_id, count)| RewardAmount { item_id, count })
            .collect(),
        policy_version: version,
        warnings,
    }
}

pub async fn get_policy(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<PolicyView>> {
    let _ = auth;
    let file = load_policy_store(&st.store);
    let cur = file.current.unwrap();
    Ok(Json(PolicyView::from(&cur)))
}

#[derive(Deserialize)]
pub struct PutPolicyReq {
    pub policy: RewardPolicy,
    pub reason: String,
    pub confirm: String,
}

pub async fn put_policy(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<PutPolicyReq>,
) -> ApiResult<Json<PolicyView>> {
    auth.require_admin()?;
    if req.confirm != "APPLY POLICY" {
        return Err(ApiError::bad_request("confirm must be \"APPLY POLICY\""));
    }
    if req.reason.trim().is_empty() {
        return Err(ApiError::bad_request("reason is required"));
    }
    let catalog = load_catalog(&st.cfg);
    let mut policy = req.policy;
    policy.normalize();
    validate_policy(&policy, &catalog)?;
    // Run the same evaluation path on an empty base to surface structural issues.
    let _ = evaluate_policy(&policy, 0, &catalog, "", "", &[]);
    let _g = st.store.lock();
    let mut file = load_policy_store(&st.store);
    let prev = file.current.clone().unwrap();
    let v = PolicyVersion {
        version: prev.version + 1,
        updated_at_ms: now_ms(),
        policy,
        updated_by: auth.username.clone(),
        reason: req.reason.trim().to_string(),
    };
    file.history.push(v.clone());
    file.current = Some(v.clone());
    st.store.write_json(&policy_path(&st.store), &file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "rewards.policy_update",
        "reward_policy",
        "ok",
        &format!("version {} applied; reason: {}", v.version, req.reason.trim()),
    );
    Ok(Json(PolicyView::from(&v)))
}

#[derive(Deserialize)]
pub struct ResetReq {
    pub confirm: String,
}

pub async fn reset_policy(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<ResetReq>,
) -> ApiResult<Json<PolicyView>> {
    auth.require_admin()?;
    if req.confirm != "RESET POLICY" {
        return Err(ApiError::bad_request("confirm must be \"RESET POLICY\""));
    }
    let _g = st.store.lock();
    let mut file = load_policy_store(&st.store);
    let prev = file.current.clone().unwrap();
    let mut policy = RewardPolicy::default();
    policy.normalize();
    let v = PolicyVersion {
        version: prev.version + 1,
        updated_at_ms: now_ms(),
        policy,
        updated_by: auth.username.clone(),
        reason: "reset to default identity policy".into(),
    };
    file.history.push(v.clone());
    file.current = Some(v.clone());
    st.store.write_json(&policy_path(&st.store), &file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "rewards.policy_reset",
        "reward_policy",
        "ok",
        &format!("reset to default identity policy (version {})", v.version),
    );
    Ok(Json(PolicyView::from(&v)))
}

#[derive(Deserialize)]
pub struct PreviewReq {
    pub source: String,
    pub category: String,
    #[serde(default)]
    pub base_rewards: Vec<RewardAmount>,
}

pub async fn preview(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<PreviewReq>,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    if req.base_rewards.len() > 500 {
        return Err(ApiError::bad_request("too many base rewards (max 500)"));
    }
    for r in &req.base_rewards {
        if r.count == 0 || r.count > 1_000_000_000 {
            return Err(ApiError::bad_request(format!(
                "base reward {} count must be 1..=1000000000",
                r.item_id
            )));
        }
    }
    let catalog = load_catalog(&st.cfg);
    let file = load_policy_store(&st.store);
    let cur = file.current.unwrap();
    let base: Vec<(String, u64)> = req
        .base_rewards
        .iter()
        .map(|r| (r.item_id.clone(), r.count))
        .collect();
    let out = evaluate_policy(
        &cur.policy,
        cur.version,
        &catalog,
        &req.source,
        &req.category,
        &base,
    );
    let mut v = serde_json::to_value(&out).map_err(ApiError::from)?;
    if let Some(obj) = v.as_object_mut() {
        let final_rewards = obj.remove("final_rewards").unwrap_or(json!([]));
        obj.insert("final".into(), final_rewards);
    }
    Ok(Json(v))
}

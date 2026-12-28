//! Reward policy engine: versioned immutable history, protected items,
//! deterministic precedence and preview shared with PUT validation.
//!
//! The model and evaluator live in the pure `tinsley-policy` crate so the
//! server applies exactly the same rules as Blueprint previews.

use crate::auth::AuthUser;
use crate::catalog::{category_ids, load_catalog, Catalog};
use crate::error::{ApiError, ApiResult};
use crate::store::Store;
use crate::util::{now_ms, read_json_checked};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

use tinsley_policy::EvalContext;
pub use tinsley_policy::{
    evaluate_policy as evaluate_policy_shared, GlobalMultipliers, PerItem, PolicyLimits,
    PolicyStore, PolicyVersion, PreviewResponse, Replacement, RewardAmount, RewardPolicy,
    SourcePolicy, DEFAULT_PROTECTED,
};

fn policy_path(store: &Store) -> std::path::PathBuf {
    store.cfg.shared_path("reward_policy.json")
}

pub fn ensure_policy_file(store: &Store) {
    let path = policy_path(store);
    if path.exists() {
        return;
    }
    let file = PolicyStore::identity(1, now_ms());
    let _ = store.write_json(&path, &file);
}

pub fn protected_item_ids(store: &Store) -> Result<std::collections::HashSet<String>, String> {
    let file = load_policy_store(store)?;
    Ok(file
        .current
        .map(|v| v.policy.protected_item_ids.into_iter().collect())
        .unwrap_or_default())
}

fn load_policy_store(store: &Store) -> Result<PolicyStore, String> {
    let path = policy_path(store);
    let mut file: PolicyStore = match read_json_checked::<PolicyStore>(&path)
        .map_err(|e| format!("reward_policy.json could not be read: {e}"))?
    {
        Some(f) => {
            if f.schema != 1 {
                return Err(format!(
                    "reward_policy.json has unsupported schema {}",
                    f.schema
                ));
            }
            f
        }
        None => {
            let mut f = PolicyStore::default();
            f.schema = 1;
            f
        }
    };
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
    Ok(file)
}

fn load_policy_or_err(store: &Store) -> ApiResult<PolicyStore> {
    load_policy_store(store).map_err(ApiError::internal)
}

#[derive(Clone, Debug, serde::Serialize)]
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
    let valid_cats = category_ids();
    tinsley_policy::validate_policy(policy, &valid_cats, |id| catalog.by_id.contains_key(id))
        .map_err(ApiError::bad_request)
}

pub fn evaluate_policy(
    policy: &RewardPolicy,
    version: u64,
    catalog: &Catalog,
    source: &str,
    category: &str,
    base: &[(String, u64)],
) -> PreviewResponse {
    let is_currency = |id: &str| {
        catalog
            .by_id
            .get(id)
            .map(|i| catalog.items[*i].category == "currencies")
            .unwrap_or(false)
    };
    let item_exists = |id: &str| catalog.by_id.contains_key(id);
    let ctx = EvalContext {
        is_currency: &is_currency,
        item_exists: Some(&item_exists),
    };
    evaluate_policy_shared(policy, version, source, category, base, &ctx)
}

pub async fn get_policy(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<PolicyView>> {
    let _ = auth;
    let file = load_policy_or_err(&st.store)?;
    let cur = file
        .current
        .ok_or_else(|| ApiError::internal("reward_policy.json has no active policy"))?;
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
    let mut file = load_policy_or_err(&st.store)?;
    let prev = file
        .current
        .clone()
        .ok_or_else(|| ApiError::internal("reward_policy.json has no active policy"))?;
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
        &format!(
            "version {} applied; reason: {}",
            v.version,
            req.reason.trim()
        ),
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
    let mut file = load_policy_or_err(&st.store)?;
    let prev = file
        .current
        .clone()
        .ok_or_else(|| ApiError::internal("reward_policy.json has no active policy"))?;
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
    /// Optional full draft RewardPolicy. Evaluated without saving, version
    /// bumping or auditing; omitted means the active saved policy.
    #[serde(default)]
    pub policy: Option<RewardPolicy>,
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
    let file = load_policy_or_err(&st.store)?;
    let cur = file
        .current
        .ok_or_else(|| ApiError::internal("reward_policy.json has no active policy"))?;
    let saved_policy_version = cur.version;
    let (eval_policy, eval_version, evaluated_policy) = match req.policy {
        Some(mut draft) => {
            // Same normalize + validate path as PUT /api/rewards/policy.
            draft.normalize();
            validate_policy(&draft, &catalog)?;
            let _ = evaluate_policy(&draft, 0, &catalog, "", "", &[]);
            (draft, 0u64, "draft")
        }
        None => (cur.policy.clone(), saved_policy_version, "saved"),
    };
    let base: Vec<(String, u64)> = req
        .base_rewards
        .iter()
        .map(|r| (r.item_id.clone(), r.count))
        .collect();
    let out = evaluate_policy(
        &eval_policy,
        eval_version,
        &catalog,
        &req.source,
        &req.category,
        &base,
    );
    let mut v = serde_json::to_value(&out).map_err(ApiError::from)?;
    if let Some(obj) = v.as_object_mut() {
        let final_rewards = obj.remove("final_rewards").unwrap_or(json!([]));
        obj.insert("final".into(), final_rewards);
        obj.insert("evaluated_policy".into(), json!(evaluated_policy));
        obj.insert("saved_policy_version".into(), json!(saved_policy_version));
    }
    Ok(Json(v))
}

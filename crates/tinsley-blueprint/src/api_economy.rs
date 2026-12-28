//! Economy profiles (stored explicitly; unsupported fields never claimed active).

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::store::Store;
use crate::util::{now_ms, random_hex, read_json_checked};
use crate::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EconomyProfile {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub description: String,
    pub is_default: bool,
    pub created_at_ms: i64,
    pub activated_at_ms: Option<i64>,
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct EconomyProfilesFile {
    #[serde(default = "schema_one")]
    pub schema: u32,
    #[serde(default)]
    pub profiles: Vec<EconomyProfile>,
}

fn schema_one() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EconomyActiveFile {
    #[serde(default = "schema_one")]
    pub schema: u32,
    pub active_profile_id: String,
    #[serde(default)]
    pub updated_at_ms: i64,
    /// Active profile fields copied by Blueprint so the game server can apply
    /// the supported subset (`stamina_regen_max`, `max_stamina`,
    /// `stamina_regen_interval_seconds`) without importing Blueprint state.
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

fn profiles_path(store: &Store) -> std::path::PathBuf {
    store.cfg.shared_path("economy_profiles.json")
}

fn active_path(store: &Store) -> std::path::PathBuf {
    store.cfg.shared_path("economy_active.json")
}

fn default_profile() -> EconomyProfile {
    EconomyProfile {
        id: "default".into(),
        name: "Default".into(),
        version: 1,
        description: "Baseline economy with no Blueprint overrides.".into(),
        is_default: true,
        created_at_ms: now_ms(),
        activated_at_ms: Some(now_ms()),
        fields: BTreeMap::new(),
    }
}

pub fn ensure_economy_file(store: &Store) {
    let pp = profiles_path(store);
    let ap = active_path(store);
    if !pp.exists() {
        let file = EconomyProfilesFile {
            schema: 1,
            profiles: vec![default_profile()],
        };
        let _ = store.write_json(&pp, &file);
    }
    if !ap.exists() {
        let active = EconomyActiveFile {
            schema: 1,
            active_profile_id: "default".into(),
            updated_at_ms: now_ms(),
            fields: BTreeMap::new(),
        };
        let _ = store.write_json(&ap, &active);
    }
}

fn load_profiles(store: &Store) -> Result<EconomyProfilesFile, String> {
    let path = profiles_path(store);
    let mut f = match read_json_checked::<EconomyProfilesFile>(&path)
        .map_err(|e| format!("economy_profiles.json could not be read: {e}"))?
    {
        Some(f) => {
            if f.schema != 1 {
                return Err(format!(
                    "economy_profiles.json has unsupported schema {}",
                    f.schema
                ));
            }
            f
        }
        None => {
            let mut f = EconomyProfilesFile::default();
            f.schema = 1;
            f
        }
    };
    if f.profiles.is_empty() {
        f.profiles.push(default_profile());
    }
    Ok(f)
}

fn load_active_file(store: &Store) -> Result<Option<EconomyActiveFile>, String> {
    let path = active_path(store);
    match read_json_checked::<EconomyActiveFile>(&path)
        .map_err(|e| format!("economy_active.json could not be read: {e}"))?
    {
        Some(a) => {
            if a.schema != 1 {
                return Err(format!(
                    "economy_active.json has unsupported schema {} (expected 1)",
                    a.schema
                ));
            }
            Ok(Some(a))
        }
        None => Ok(None),
    }
}

fn load_active(store: &Store) -> Result<String, String> {
    Ok(load_active_file(store)?
        .map(|a| a.active_profile_id)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| "default".to_string()))
}

fn view(p: &EconomyProfile) -> Value {
    let (applied_fields, invalid_supported) = tinsley_policy::profile_stamina_fields(&p.fields);
    let mut applied: Vec<String> = Vec::new();
    let mut unsupported: Vec<Value> = Vec::new();
    for field in &applied_fields {
        applied.push(field.clone());
    }
    for (field, reason) in &invalid_supported {
        unsupported.push(json!({"field": field, "reason": reason}));
    }
    for field in p.fields.keys() {
        if tinsley_policy::SUPPORTED_STAMINA_FIELDS.contains(&field.as_str()) {
            continue;
        }
        unsupported.push(json!({
            "field": field,
            "reason": "stored only: the v1 game server does not read this field from the active profile file",
        }));
    }
    unsupported.sort_by(|a, b| {
        a["field"]
            .as_str()
            .unwrap_or("")
            .cmp(b["field"].as_str().unwrap_or(""))
    });
    json!({
        "id": p.id,
        "name": p.name,
        "version": p.version,
        "description": p.description,
        "is_default": p.is_default,
        "created_at_ms": p.created_at_ms,
        "activated_at_ms": p.activated_at_ms,
        "fields": p.fields,
        "applied_fields": applied,
        "unsupported_fields": unsupported,
    })
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let file = load_profiles(&st.store).map_err(ApiError::internal)?;
    let active = load_active(&st.store).map_err(ApiError::internal)?;
    let profiles: Vec<Value> = file.profiles.iter().map(view).collect();
    Ok(Json(json!({
        "active_profile_id": active,
        "profiles": profiles,
    })))
}

#[derive(Deserialize)]
pub struct CreateProfileReq {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

pub async fn create(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<CreateProfileReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let name = req.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(ApiError::bad_request("name must be 1..=64 characters"));
    }
    let _g = st.store.lock();
    let mut file = load_profiles(&st.store).map_err(ApiError::internal)?;
    let _ = load_active_file(&st.store).map_err(ApiError::internal)?;
    if file.profiles.iter().any(|p| p.name == name) {
        return Err(ApiError::conflict("a profile with that name already exists"));
    }
    let profile = EconomyProfile {
        id: format!("eco_{}", random_hex(6)),
        name,
        version: 1,
        description: req.description,
        is_default: false,
        created_at_ms: now_ms(),
        activated_at_ms: None,
        fields: req.fields,
    };
    let out = view(&profile);
    file.profiles.push(profile.clone());
    st.store.write_json(&profiles_path(&st.store), &file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_create",
        &profile.id,
        "ok",
        &format!("created profile '{}' v{}", profile.name, profile.version),
    );
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct UpdateProfileReq {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

pub async fn update(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateProfileReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let _g = st.store.lock();
    let mut file = load_profiles(&st.store).map_err(ApiError::internal)?;
    if let Some(n) = &req.name {
        let n = n.trim();
        if n.is_empty() || n.chars().count() > 64 {
            return Err(ApiError::bad_request("name must be 1..=64 characters"));
        }
        if file.profiles.iter().any(|p| p.id != id && p.name == n) {
            return Err(ApiError::conflict("a profile with that name already exists"));
        }
    }
    let Some(p) = file.profiles.iter_mut().find(|p| p.id == id) else {
        return Err(ApiError::not_found("profile not found"));
    };
    if let Some(n) = req.name {
        p.name = n.trim().to_string();
    }
    if let Some(d) = req.description {
        p.description = d;
    }
    p.fields = req.fields;
    p.version += 1;
    let out = view(&p);
    let is_active = load_active(&st.store).map_err(ApiError::internal)? == id;
    let active_fields = p.fields.clone();
    st.store.write_json(&profiles_path(&st.store), &file)?;
    if is_active {
        let active = EconomyActiveFile {
            schema: 1,
            active_profile_id: id.clone(),
            updated_at_ms: now_ms(),
            fields: active_fields,
        };
        st.store.write_json(&active_path(&st.store), &active)?;
    }
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_update",
        &id,
        "ok",
        "profile updated",
    );
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct ActivateReq {
    #[serde(default)]
    pub confirm: Option<String>,
}

pub async fn activate(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ActivateReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    if req.confirm.as_deref() != Some("ACTIVATE PROFILE") {
        return Err(ApiError::bad_request("confirm must be \"ACTIVATE PROFILE\""));
    }
    let _g = st.store.lock();
    let mut file = load_profiles(&st.store).map_err(ApiError::internal)?;
    let _ = load_active_file(&st.store).map_err(ApiError::internal)?;
    let Some(p) = file.profiles.iter_mut().find(|p| p.id == id) else {
        return Err(ApiError::not_found("profile not found"));
    };
    p.activated_at_ms = Some(now_ms());
    let now = now_ms();
    let active_fields = p.fields.clone();
    let active = EconomyActiveFile {
        schema: 1,
        active_profile_id: id.clone(),
        updated_at_ms: now,
        fields: active_fields,
    };
    st.store.write_json(&active_path(&st.store), &active)?;
    st.store.write_json(&profiles_path(&st.store), &file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_activate",
        &id,
        "ok",
        "profile activated; unsupported fields are not applied by the server",
    );
    Ok(Json(json!({"active_profile_id": id})))
}

pub async fn deactivate(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let _g = st.store.lock();
    let mut file = load_profiles(&st.store).map_err(ApiError::internal)?;
    let _ = load_active_file(&st.store).map_err(ApiError::internal)?;
    let now = now_ms();
    for p in file.profiles.iter_mut() {
        if p.is_default {
            p.activated_at_ms = Some(now);
        }
    }
    let active_id = file
        .profiles
        .iter()
        .find(|p| p.is_default)
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "default".into());
    let active_fields = file
        .profiles
        .iter()
        .find(|p| p.is_default)
        .map(|p| p.fields.clone())
        .unwrap_or_default();
    let active = EconomyActiveFile {
        schema: 1,
        active_profile_id: active_id.clone(),
        updated_at_ms: now,
        fields: active_fields,
    };
    st.store.write_json(&active_path(&st.store), &active)?;
    st.store.write_json(&profiles_path(&st.store), &file)?;
    drop(_g);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_deactivate",
        &active_id,
        "ok",
        "reverted to default profile",
    );
    Ok(Json(json!({"active_profile_id": active_id})))
}

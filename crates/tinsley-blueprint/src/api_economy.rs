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

fn virtual_default_profile() -> EconomyProfile {
    EconomyProfile {
        id: "default".into(),
        name: "Default".into(),
        version: 1,
        description: "Baseline economy with no Blueprint overrides.".into(),
        is_default: true,
        created_at_ms: 0,
        activated_at_ms: None,
        fields: BTreeMap::new(),
    }
}

async fn db_load_profiles(rt: &crate::db::DbRuntime) -> ApiResult<(String, Vec<EconomyProfile>)> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT profile_id, profile FROM admin.economy_profiles \
         ORDER BY created_at ASC, profile_id ASC",
    )
    .fetch_all(rt.pool())
    .await
    .map_err(|_| ApiError::internal("economy profile database read failed"))?;
    let mut profiles = Vec::with_capacity(rows.len());
    for row in &rows {
        let value: Value = row
            .try_get("profile")
            .map_err(|_| ApiError::internal("economy profile decode failed"))?;
        let p: EconomyProfile = serde_json::from_value(value)
            .map_err(|_| ApiError::internal("economy profile row is corrupt"))?;
        profiles.push(p);
    }
    if !profiles.iter().any(|p| p.id == "default" || p.is_default) {
        profiles.insert(0, virtual_default_profile());
    }
    let active_row: Option<Option<String>> =
        sqlx::query_scalar("SELECT profile_id FROM admin.economy_active WHERE singleton")
            .fetch_optional(rt.pool())
            .await
            .map_err(|_| ApiError::internal("economy active pointer read failed"))?;
    let active = active_row
        .flatten()
        .filter(|id| profiles.iter().any(|p| p.id == *id))
        .unwrap_or_else(|| {
            profiles
                .iter()
                .find(|p| p.is_default)
                .map(|p| p.id.clone())
                .unwrap_or_else(|| "default".to_string())
        });
    Ok((active, profiles))
}

async fn db_lookup_profile(
    tx: &mut sqlx::PgConnection,
    id: &str,
) -> ApiResult<Option<EconomyProfile>> {
    use sqlx::Row;
    let row = sqlx::query("SELECT profile FROM admin.economy_profiles WHERE profile_id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy profile database read failed"))?;
    match row {
        Some(row) => {
            let value: Value = row
                .try_get("profile")
                .map_err(|_| ApiError::internal("economy profile decode failed"))?;
            let p: EconomyProfile = serde_json::from_value(value)
                .map_err(|_| ApiError::internal("economy profile row is corrupt"))?;
            Ok(Some(p))
        }
        None => Ok(None),
    }
}

async fn db_load_profiles_tx(
    tx: &mut sqlx::PgConnection,
) -> ApiResult<(String, Vec<EconomyProfile>)> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT profile_id, profile FROM admin.economy_profiles \
         ORDER BY created_at ASC, profile_id ASC FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("economy profile database read failed"))?;
    let mut profiles = Vec::with_capacity(rows.len());
    for row in &rows {
        let value: Value = row
            .try_get("profile")
            .map_err(|_| ApiError::internal("economy profile decode failed"))?;
        let p: EconomyProfile = serde_json::from_value(value)
            .map_err(|_| ApiError::internal("economy profile row is corrupt"))?;
        profiles.push(p);
    }
    if !profiles.iter().any(|p| p.id == "default" || p.is_default) {
        profiles.insert(0, virtual_default_profile());
    }
    let active_row: Option<Option<String>> =
        sqlx::query_scalar("SELECT profile_id FROM admin.economy_active WHERE singleton FOR UPDATE")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("economy active pointer read failed"))?;
    let active = active_row
        .flatten()
        .unwrap_or_else(|| "default".to_string());
    Ok((active, profiles))
}

async fn db_update_profile(
    st: &Arc<AppState>,
    auth: &AuthUser,
    id: &str,
    req: UpdateProfileReq,
) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let mut tx = rt
        .store
        .begin()
        .await
        .map_err(|_| ApiError::internal("economy profile transaction failed"))?;
    let Some(mut p) = db_lookup_profile(&mut tx, id).await? else {
        return Err(ApiError::not_found("profile not found"));
    };
    // Validate uniqueness against all other DB profiles (and the implicit
    // default profile when no DB default row exists).
    let has_db_default: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM admin.economy_profiles \
         WHERE profile_id = 'default' OR profile->>'is_default' = 'true')",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("economy profile query failed"))?;
    if let Some(n) = &req.name {
        let n = n.trim();
        if n.is_empty() || n.chars().count() > 64 {
            return Err(ApiError::bad_request("name must be 1..=64 characters"));
        }
        let other_rows = sqlx::query(
            "SELECT profile FROM admin.economy_profiles WHERE profile_id <> $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy profile query failed"))?;
        use sqlx::Row;
        let mut duplicate = !has_db_default && n == "Default";
        for row in &other_rows {
            let value: Value = row
                .try_get("profile")
                .map_err(|_| ApiError::internal("economy profile decode failed"))?;
            if let Ok(other) = serde_json::from_value::<EconomyProfile>(value) {
                if other.name == n {
                    duplicate = true;
                    break;
                }
            }
        }
        if duplicate {
            return Err(ApiError::conflict("a profile with that name already exists"));
        }
        p.name = n.to_string();
    }
    if let Some(d) = req.description {
        p.description = d;
    }
    p.fields = req.fields;
    p.version += 1;
    let value = serde_json::to_value(&p).map_err(ApiError::from)?;
    sqlx::query("UPDATE admin.economy_profiles SET profile = $2 WHERE profile_id = $1")
        .bind(id)
        .bind(&value)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy profile update failed"))?;
    let active = db_load_profiles_tx(&mut tx).await?.0;
    if active == id {
        sqlx::query(
            "UPDATE admin.economy_active SET active_version = $1, updated_by = $2 \
             WHERE singleton",
        )
        .bind(p.version as i64)
        .bind(&auth.username)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy active pointer update failed"))?;
    }
    crate::db::admin_audit_in_tx(
        &mut tx,
        &auth.username,
        &auth.role_str,
        "economy.profile_update",
        Some(id),
        json!({ "version": p.version, "active": active == id }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("economy profile commit failed"))?;
    let out = view(&p);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_update",
        id,
        "ok",
        "profile updated in admin.economy_profiles",
    );
    Ok(Json(out))
}

async fn db_activate_profile(
    st: &Arc<AppState>,
    auth: &AuthUser,
    id: &str,
) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let mut tx = rt
        .store
        .begin()
        .await
        .map_err(|_| ApiError::internal("economy profile transaction failed"))?;
    let now = now_ms();
    let active_id: String;
    if id == "default" && db_lookup_profile(&mut tx, "default").await?.is_none() {
        sqlx::query(
            "UPDATE admin.economy_active SET profile_id = NULL, active_version = NULL, \
             updated_by = $1 WHERE singleton",
        )
        .bind(&auth.username)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy active pointer update failed"))?;
        active_id = "default".to_string();
    } else {
        let Some(mut p) = db_lookup_profile(&mut tx, id).await? else {
            return Err(ApiError::not_found("profile not found"));
        };
        p.activated_at_ms = Some(now);
        let value = serde_json::to_value(&p).map_err(ApiError::from)?;
        sqlx::query("UPDATE admin.economy_profiles SET profile = $2 WHERE profile_id = $1")
            .bind(id)
            .bind(&value)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("economy profile update failed"))?;
        sqlx::query(
            "UPDATE admin.economy_active SET profile_id = $1, active_version = $2, \
             updated_by = $3 WHERE singleton",
        )
        .bind(id)
        .bind(p.version as i64)
        .bind(&auth.username)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy active pointer update failed"))?;
        active_id = id.to_string();
    }
    crate::db::admin_audit_in_tx(
        &mut tx,
        &auth.username,
        &auth.role_str,
        "economy.profile_activate",
        Some(&active_id),
        json!({ "active_profile_id": active_id }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("economy profile commit failed"))?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_activate",
        &active_id,
        "ok",
        "profile activated in admin.economy_active; unsupported fields are not applied by the server",
    );
    Ok(Json(json!({
        "active_profile_id": active_id,
        "database_mode": true,
    })))
}

async fn db_deactivate_profile(st: &Arc<AppState>, auth: &AuthUser) -> ApiResult<Json<Value>> {
    let rt = st.db.as_ref().expect("db mode");
    let mut tx = rt
        .store
        .begin()
        .await
        .map_err(|_| ApiError::internal("economy profile transaction failed"))?;
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT profile_id, profile FROM admin.economy_profiles \
         WHERE profile_id = 'default' OR profile->>'is_default' = 'true' \
         ORDER BY (profile_id = 'default') DESC LIMIT 1 FOR UPDATE",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("economy profile query failed"))?;
    let now = now_ms();
    let (active_id, active_version): (Option<String>, Option<i64>) = match row {
        Some(row) => {
            let profile_id: String = row.try_get("profile_id").unwrap_or_default();
            let value: Value = row
                .try_get("profile")
                .map_err(|_| ApiError::internal("economy profile decode failed"))?;
            let mut p: EconomyProfile = serde_json::from_value(value)
                .map_err(|_| ApiError::internal("economy profile row is corrupt"))?;
            p.activated_at_ms = Some(now);
            let updated = serde_json::to_value(&p).map_err(ApiError::from)?;
            sqlx::query("UPDATE admin.economy_profiles SET profile = $2 WHERE profile_id = $1")
                .bind(&profile_id)
                .bind(&updated)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("economy profile update failed"))?;
            (Some(profile_id), Some(p.version as i64))
        }
        None => (None, None),
    };
    sqlx::query(
        "UPDATE admin.economy_active SET profile_id = $1, active_version = $2, \
         updated_by = $3 WHERE singleton",
    )
    .bind(&active_id)
    .bind(active_version)
    .bind(&auth.username)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("economy active pointer update failed"))?;
    let display_id = active_id.clone().unwrap_or_else(|| "default".to_string());
    crate::db::admin_audit_in_tx(
        &mut tx,
        &auth.username,
        &auth.role_str,
        "economy.profile_deactivate",
        Some(&display_id),
        json!({ "active_profile_id": display_id }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("economy profile commit failed"))?;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "economy.profile_deactivate",
        &display_id,
        "ok",
        "reverted to default profile in admin.economy_active",
    );
    Ok(Json(json!({
        "active_profile_id": display_id,
        "database_mode": true,
    })))
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    if let Some(rt) = &st.db {
        let (active, profiles) = db_load_profiles(rt).await?;
        let profile_views: Vec<Value> = profiles.iter().map(view).collect();
        return Ok(Json(json!({
            "active_profile_id": active,
            "profiles": profile_views,
            "database_mode": true,
            "source": "admin.economy_profiles+admin.economy_active",
        })));
    }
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
    if let Some(rt) = &st.db {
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
        let value = serde_json::to_value(&profile).map_err(ApiError::from)?;
        let mut tx = rt
            .store
            .begin()
            .await
            .map_err(|_| ApiError::internal("economy profile transaction failed"))?;
        let (_active, existing) = db_load_profiles_tx(&mut tx).await?;
        if existing.iter().any(|p| p.name == profile.name) {
            return Err(ApiError::conflict("a profile with that name already exists"));
        }
        sqlx::query(
            "INSERT INTO admin.economy_profiles (profile_id, profile, created_by) \
             VALUES ($1, $2, $3)",
        )
        .bind(&profile.id)
        .bind(&value)
        .bind(&auth.username)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("economy profile insert failed"))?;
        crate::db::admin_audit_in_tx(
            &mut tx,
            &auth.username,
            &auth.role_str,
            "economy.profile_create",
            Some(&profile.id),
            json!({ "name": profile.name, "version": profile.version }),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("economy profile commit failed"))?;
        let out = view(&profile);
        st.store.append_audit(
            &auth.username,
            &auth.role_str,
            "economy.profile_create",
            &profile.id,
            "ok",
            &format!(
                "created profile '{}' v{} in admin.economy_profiles",
                profile.name, profile.version
            ),
        );
        return Ok(Json(out));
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
    if st.db.is_some() {
        return db_update_profile(&st, &auth, &id, req).await;
    }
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
    if st.db.is_some() {
        return db_activate_profile(&st, &auth, &id).await;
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
    if st.db.is_some() {
        return db_deactivate_profile(&st, &auth).await;
    }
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

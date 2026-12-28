//! Password hashing (Argon2id), roles, admins and session authentication.

use crate::error::{ApiError, ApiResult};
use crate::util::{now_ms, random_hex};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Gm,
    Readonly,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "owner" => Some(Role::Owner),
            "admin" => Some(Role::Admin),
            "gm" => Some(Role::Gm),
            "readonly" => Some(Role::Readonly),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Gm => "gm",
            Role::Readonly => "readonly",
        }
    }
    pub fn is_owner_or_admin(&self) -> bool {
        matches!(self, Role::Owner | Role::Admin)
    }
    pub fn can_gm(&self) -> bool {
        matches!(self, Role::Owner | Role::Admin | Role::Gm)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminRecord {
    pub username: String,
    pub role: String,
    pub password_hash: String,
    #[serde(default)]
    pub salt: String,
    pub created_at_ms: i64,
    #[serde(default)]
    pub last_login_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AdminSummary {
    pub username: String,
    pub role: String,
    pub created_at_ms: i64,
    pub last_login_ms: Option<i64>,
}

impl From<&AdminRecord> for AdminSummary {
    fn from(a: &AdminRecord) -> Self {
        Self {
            username: a.username.clone(),
            role: a.role.clone(),
            created_at_ms: a.created_at_ms,
            last_login_ms: a.last_login_ms,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminFile {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default)]
    pub admins: Vec<AdminRecord>,
}

fn default_schema() -> u32 {
    1
}

impl Default for AdminFile {
    fn default() -> Self {
        Self {
            schema: 1,
            admins: Vec::new(),
        }
    }
}

pub fn hash_password(password: &str) -> Result<(String, String), String> {
    use rand::RngCore;
    let mut salt_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt_bytes);
    let salt = SaltString::encode_b64(&salt_bytes).map_err(|e| e.to_string())?;
    let argon = Argon2::default();
    let hash = argon
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| e.to_string())?
        .to_string();
    Ok((hash, hex::encode(salt_bytes)))
}

pub fn verify_password(password: &str, phc: &str) -> bool {
    match PasswordHash::new(phc) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Session {
    pub username: String,
    pub csrf_token: String,
    pub developer_mode: bool,
    pub created_at_ms: i64,
    pub last_seen_ms: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct UserView {
    pub username: String,
    pub role: String,
    pub developer_mode: bool,
}

pub struct AuthUser {
    pub username: String,
    pub role: Role,
    pub role_str: String,
    pub csrf_token: String,
    pub developer_mode: bool,
    pub session_id: String,
}

impl AuthUser {
    pub fn require_role(&self, roles: &[Role]) -> ApiResult<()> {
        if roles.contains(&self.role) {
            Ok(())
        } else {
            Err(ApiError::forbidden(format!(
                "role '{}' is not permitted for this operation",
                self.role_str
            )))
        }
    }
    pub fn require_admin(&self) -> ApiResult<()> {
        self.require_role(&[Role::Owner, Role::Admin])
    }
    pub fn require_gm(&self) -> ApiResult<()> {
        self.require_role(&[Role::Owner, Role::Admin, Role::Gm])
    }
    pub fn require_dev(&self) -> ApiResult<()> {
        self.require_admin()?;
        if !self.developer_mode {
            return Err(ApiError::forbidden(
                "Developer Mode is required for this operation",
            ));
        }
        Ok(())
    }
    pub fn user_view(&self) -> UserView {
        UserView {
            username: self.username.clone(),
            role: self.role_str.clone(),
            developer_mode: self.developer_mode,
        }
    }
}

impl FromRequestParts<Arc<crate::AppState>> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<crate::AppState>,
    ) -> Result<Self, Self::Rejection> {
        let token = cookie_value(&parts.headers, "bp_session")
            .ok_or_else(|| ApiError::unauthorized("authentication required"))?;
        let session = {
            let mut sessions = state.sessions.lock().unwrap();
            let s = sessions
                .get_mut(&token)
                .ok_or_else(|| ApiError::unauthorized("session expired or invalid"))?;
            s.last_seen_ms = now_ms();
            s.clone()
        };
        let admin = {
            let file = state.store.try_load_admins().map_err(|e| {
                ApiError::internal(format!("admins.json could not be read: {e}"))
            })?;
            file.admins
                .into_iter()
                .find(|a| a.username == session.username)
                .ok_or_else(|| ApiError::unauthorized("account no longer exists"))?
        };
        let role = Role::parse(&admin.role).unwrap_or(Role::Readonly);
        Ok(AuthUser {
            username: admin.username,
            role,
            role_str: role.as_str().to_string(),
            csrf_token: session.csrf_token,
            developer_mode: session.developer_mode,
            session_id: token,
        })
    }
}

pub fn cookie_value(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn session_cookie(token: &str, max_age_s: i64) -> String {
    format!(
        "bp_session={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age_s}"
    )
}

pub fn clear_cookie() -> String {
    "bp_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0".to_string()
}

#[derive(Default)]
pub struct RateState {
    pub failures: u32,
    pub locked_until_ms: i64,
}

pub struct NewSession {
    pub id: String,
    pub session: Session,
}

pub fn create_session(
    sessions: &Mutex<HashMap<String, Session>>,
    username: &str,
) -> NewSession {
    let id = random_hex(32);
    let session = Session {
        username: username.to_string(),
        csrf_token: random_hex(32),
        developer_mode: false,
        created_at_ms: now_ms(),
        last_seen_ms: now_ms(),
    };
    sessions.lock().unwrap().insert(id.clone(), session.clone());
    NewSession { id, session }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify() {
        let (phc, salt) = hash_password("correct horse").unwrap();
        assert!(!salt.is_empty());
        assert!(!phc.contains("correct horse"));
        assert!(verify_password("correct horse", &phc));
        assert!(!verify_password("wrong", &phc));
    }
}

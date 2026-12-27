//! Service status and gated supervisor control for owned game services.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::services::ServiceId;
use crate::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let services = crate::services::collect_services(&st.cfg).await;
    Ok(Json(json!({"services": services})))
}

#[derive(Deserialize)]
pub struct ActionReq {
    pub confirm: String,
}

async fn handle_action(
    st: &Arc<AppState>,
    auth: &AuthUser,
    id_str: &str,
    action: &str,
    req: ActionReq,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    if !auth.developer_mode {
        return Err(ApiError::forbidden(
            "Developer Mode is required for service control",
        ));
    }
    let Some(id) = ServiceId::parse(id_str) else {
        return Err(ApiError::not_found(format!(
            "unknown service id '{id_str}' (supported: game_gateway, recorder_gateway)"
        )));
    };
    let expected = match action {
        "start" => "START",
        "stop" => "STOP",
        "restart" => "RESTART",
        _ => return Err(ApiError::bad_request("unknown action")),
    };
    if req.confirm != expected {
        return Err(ApiError::bad_request(format!(
            "confirm must be \"{expected}\""
        )));
    }
    let result = match action {
        "start" => match crate::services::start_service(&st.cfg, id).await {
            Ok(pid) => Ok(json!({
                "ok": true,
                "id": id.as_str(),
                "action": "start",
                "pid": pid,
                "detail": format!("{} start requested", id.as_str()),
            })),
            Err(e) => Err(e),
        },
        "stop" => match crate::services::stop_service(&st.cfg, id).await {
            Ok(detail) => Ok(json!({
                "ok": true,
                "id": id.as_str(),
                "action": "stop",
                "pid": null,
                "detail": detail,
            })),
            Err(e) => Err(e),
        },
        "restart" => match crate::services::stop_service(&st.cfg, id).await {
            Ok(stop_detail) => match crate::services::start_service(&st.cfg, id).await {
                Ok(pid) => Ok(json!({
                    "ok": true,
                    "id": id.as_str(),
                    "action": "restart",
                    "pid": pid,
                    "detail": format!("{stop_detail}; start requested"),
                })),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        },
        _ => Err(ApiError::bad_request("unknown action")),
    };
    match result {
        Ok(mut v) => {
            let audit = st.store.append_audit(
                &auth.username,
                &auth.role_str,
                &format!("services.{action}"),
                id.as_str(),
                "ok",
                v.get("detail").and_then(|d| d.as_str()).unwrap_or(""),
            );
            if let Some(obj) = v.as_object_mut() {
                obj.insert("audit_id".into(), json!(audit.id));
            }
            Ok(Json(v))
        }
        Err(e) => {
            st.store.append_audit(
                &auth.username,
                &auth.role_str,
                &format!("services.{action}"),
                id.as_str(),
                "failure",
                &e.message,
            );
            Err(e)
        }
    }
}

pub async fn start(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ActionReq>,
) -> ApiResult<Json<Value>> {
    handle_action(&st, &auth, &id, "start", req).await
}

pub async fn stop(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ActionReq>,
) -> ApiResult<Json<Value>> {
    handle_action(&st, &auth, &id, "stop", req).await
}

pub async fn restart(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ActionReq>,
) -> ApiResult<Json<Value>> {
    handle_action(&st, &auth, &id, "restart", req).await
}

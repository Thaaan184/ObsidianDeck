use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::audit::record_audit;
use crate::auth::middleware::{extract_client_ip, AuthUser};
use crate::auth::rbac::{has_global_permission, GlobalPermission, Role};
use crate::error::{AppError, AppResult};
use crate::settings::{load_panel_settings, save_panel_settings, PanelSettings};
use crate::system::collect_host_telemetry;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/host", get(host_telemetry))
        .route("/audit", get(list_audit_logs))
        .route("/endpoints", get(get_public_endpoints))
        .route("/settings", get(get_panel_settings).put(update_panel_settings))
}

async fn health(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;

    Ok(Json(serde_json::json!({
        "status": "ok",
        "initialized": count.0 > 0,
        "version": env!("CARGO_PKG_VERSION")
    })))
}

async fn host_telemetry(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let is_owner = auth_user.role == Role::Owner;
    let docker_info = if is_owner {
        state.runtime.docker_info().await
    } else {
        crate::runtime::DockerHealthInfo {
            connected: false,
            mode: "restricted".to_string(),
            version: None,
            api_version: None,
            os: None,
            architecture: None,
            containers_running: 0,
            containers_total: 0,
            error_message: None,
        }
    };

    let data_dir = state.config.data_dir.clone();
    let telemetry =
        tokio::task::spawn_blocking(move || collect_host_telemetry(&data_dir, docker_info))
            .await
            .map_err(|err| AppError::Internal(format!("telemetry worker failed: {err}")))?;

    if is_owner {
        Ok(Json(serde_json::json!({
            "host": {
                "detailed": true,
                "hostname": telemetry.hostname,
                "os_name": telemetry.os_name,
                "cpu_brand": telemetry.cpu_brand,
                "cpu_cores": telemetry.cpu_cores,
                "cpu_usage_percent": telemetry.cpu_usage_percent,
                "memory_total_bytes": telemetry.memory_total_bytes,
                "memory_used_bytes": telemetry.memory_used_bytes,
                "memory_available_bytes": telemetry.memory_available_bytes,
                "disk_total_bytes": telemetry.disk_total_bytes,
                "disk_available_bytes": telemetry.disk_available_bytes,
                "panel_rss_bytes": telemetry.panel_rss_bytes,
                "host_uptime_seconds": telemetry.host_uptime_seconds,
                "docker": telemetry.docker
            }
        })))
    } else {
        Ok(Json(serde_json::json!({
            "host": {
                "detailed": false,
                "cpu_usage_percent": telemetry.cpu_usage_percent,
                "memory_total_bytes": telemetry.memory_total_bytes,
                "memory_used_bytes": telemetry.memory_used_bytes,
                "memory_available_bytes": telemetry.memory_available_bytes,
                "disk_total_bytes": telemetry.disk_total_bytes,
                "disk_available_bytes": telemetry.disk_available_bytes
            }
        })))
    }
}

async fn get_public_endpoints(
    State(state): State<AppState>,
    _auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let settings = load_panel_settings(&state.db, &state.config).await;
    Ok(Json(serde_json::json!({
        "endpoints": settings.public_endpoints()
    })))
}

async fn get_panel_settings(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::SettingsManage) {
        return Err(AppError::Forbidden(
            "Missing settings.manage permission.".to_string(),
        ));
    }

    let settings = load_panel_settings(&state.db, &state.config).await;
    Ok(Json(serde_json::json!({
        "settings": {
            "public_panel_url": settings.public_panel_url,
            "public_java_address": settings.public_java_address,
            "public_bedrock_address": settings.public_bedrock_address,
            "session_idle_timeout_minutes": settings.session_idle_timeout_minutes,
            "has_curseforge_api_key": settings.curseforge_api_key.as_ref().is_some_and(|k| !k.is_empty())
        }
    })))
}

#[derive(Deserialize)]
struct UpdatePanelSettingsRequest {
    public_panel_url: String,
    public_java_address: String,
    public_bedrock_address: String,
    session_idle_timeout_minutes: i64,
    curseforge_api_key: Option<String>,
}

async fn update_panel_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Json(payload): Json<UpdatePanelSettingsRequest>,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::SettingsManage) {
        return Err(AppError::Forbidden(
            "Missing settings.manage permission.".to_string(),
        ));
    }

    if !(5..=1440).contains(&payload.session_idle_timeout_minutes) {
        return Err(AppError::BadRequest(
            "Session inactivity timeout must be between 5 and 1440 minutes.".to_string(),
        ));
    }

    let current = load_panel_settings(&state.db, &state.config).await;
    let next_cf_key = match payload.curseforge_api_key {
        Some(raw) => {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
        None => current.curseforge_api_key,
    };

    let updated = PanelSettings {
        public_panel_url: payload.public_panel_url.trim().to_string(),
        public_java_address: payload.public_java_address.trim().to_string(),
        public_bedrock_address: payload.public_bedrock_address.trim().to_string(),
        session_idle_timeout_minutes: payload.session_idle_timeout_minutes,
        curseforge_api_key: next_cf_key,
    };
    save_panel_settings(&state.db, &updated).await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "settings.updated",
        Some("settings"),
        Some("panel_config"),
        Some(serde_json::json!({
            "session_idle_timeout_minutes": updated.session_idle_timeout_minutes,
            "has_public_java_address": !updated.public_java_address.is_empty(),
            "has_public_bedrock_address": !updated.public_bedrock_address.is_empty(),
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "settings": {
            "public_panel_url": updated.public_panel_url,
            "public_java_address": updated.public_java_address,
            "public_bedrock_address": updated.public_bedrock_address,
            "session_idle_timeout_minutes": updated.session_idle_timeout_minutes,
            "has_curseforge_api_key": updated.curseforge_api_key.as_ref().is_some_and(|k| !k.is_empty())
        },
        "endpoints": updated.public_endpoints()
    })))
}

#[derive(Deserialize)]
struct AuditQuery {
    limit: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct AuditLogItem {
    id: i64,
    actor_user_id: Option<String>,
    actor_username: String,
    action: String,
    target_type: Option<String>,
    target_id: Option<String>,
    metadata_json: Option<String>,
    ip_address: Option<String>,
    created_at: String,
}

async fn list_audit_logs(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<AuditQuery>,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::AuditView) {
        return Err(AppError::Forbidden(
            "Missing audit.view permission.".to_string(),
        ));
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let logs = sqlx::query_as::<_, AuditLogItem>(
        "SELECT id, actor_user_id, actor_username, action, target_type, target_id, metadata_json, ip_address, created_at
         FROM audit_logs ORDER BY id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "logs": logs })))
}

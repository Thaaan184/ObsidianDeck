use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::AppState;
use crate::alerts::{AlertLevel, send_discord_alert, validate_discord_webhook_url};
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::{GlobalPermission, Role, has_global_permission};
use crate::error::{AppError, AppResult};
use crate::settings::{PanelSettings, load_panel_settings, parse_timezone, save_panel_settings};
use crate::system::collect_host_telemetry;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/host", get(host_telemetry))
        .route("/audit", get(list_audit_logs))
        .route("/endpoints", get(get_public_endpoints))
        .route(
            "/settings",
            get(get_panel_settings).put(update_panel_settings),
        )
        .route("/alerts/test", post(test_discord_alert))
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

async fn count_server_address_overrides(pool: &SqlitePool) -> (i64, i64) {
    let java_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM servers WHERE public_address IS NOT NULL AND TRIM(public_address) != ''",
    )
    .fetch_one(pool)
    .await
    .unwrap_or((0,));
    let bedrock_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM servers WHERE bedrock_public_address IS NOT NULL AND TRIM(bedrock_public_address) != ''",
    )
    .fetch_one(pool)
    .await
    .unwrap_or((0,));
    (java_count.0, bedrock_count.0)
}

fn serialize_settings_view(
    settings: &PanelSettings,
    overridden_java: i64,
    overridden_bedrock: i64,
) -> serde_json::Value {
    serde_json::json!({
        "public_panel_url": settings.public_panel_url,
        "public_java_address": settings.public_java_address,
        "public_bedrock_address": settings.public_bedrock_address,
        "session_idle_timeout_minutes": settings.session_idle_timeout_minutes,
        "timezone": settings.timezone,
        "overridden_java_server_count": overridden_java,
        "overridden_bedrock_server_count": overridden_bedrock,
        "has_curseforge_api_key": settings.curseforge_api_key.as_ref().is_some_and(|k| !k.is_empty()),
        "has_discord_webhook": settings.discord_webhook_url.as_ref().is_some_and(|k| !k.is_empty()),
        "s3_endpoint": settings.s3_endpoint,
        "s3_bucket": settings.s3_bucket,
        "s3_region": settings.s3_region,
        "s3_access_key": settings.s3_access_key,
        "has_s3_secret_key": settings.s3_secret_key.as_ref().is_some_and(|k| !k.is_empty()),
        "s3_configured": settings.s3_configured(),
    })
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
    let (overridden_java, overridden_bedrock) = count_server_address_overrides(&state.db).await;
    Ok(Json(serde_json::json!({
        "settings": serialize_settings_view(&settings, overridden_java, overridden_bedrock)
    })))
}

#[derive(Deserialize)]
struct UpdatePanelSettingsRequest {
    public_panel_url: String,
    public_java_address: String,
    public_bedrock_address: String,
    session_idle_timeout_minutes: i64,
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    clear_server_overrides: bool,
    curseforge_api_key: Option<String>,
    discord_webhook_url: Option<String>,
    s3_endpoint: Option<String>,
    s3_bucket: Option<String>,
    s3_region: Option<String>,
    s3_access_key: Option<String>,
    s3_secret_key: Option<String>,
}

fn merge_optional_secret(incoming: Option<String>, existing: Option<String>) -> Option<String> {
    match incoming {
        Some(raw) => {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
        None => existing,
    }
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
    let next_timezone = match payload.timezone.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => parse_timezone(raw)?.name().to_string(),
        _ => current.timezone.clone(),
    };
    let next_cf_key = merge_optional_secret(payload.curseforge_api_key, current.curseforge_api_key);
    let next_discord_webhook = match payload.discord_webhook_url {
        Some(raw) if !raw.trim().is_empty() => Some(validate_discord_webhook_url(&raw)?),
        Some(_) => None,
        None => current.discord_webhook_url,
    };
    let next_s3_secret = merge_optional_secret(payload.s3_secret_key, current.s3_secret_key);

    let updated = PanelSettings {
        public_panel_url: payload.public_panel_url.trim().to_string(),
        public_java_address: payload.public_java_address.trim().to_string(),
        public_bedrock_address: payload.public_bedrock_address.trim().to_string(),
        session_idle_timeout_minutes: payload.session_idle_timeout_minutes,
        timezone: next_timezone.clone(),
        curseforge_api_key: next_cf_key,
        discord_webhook_url: next_discord_webhook,
        s3_endpoint: payload.s3_endpoint.unwrap_or(current.s3_endpoint),
        s3_bucket: payload.s3_bucket.unwrap_or(current.s3_bucket),
        s3_region: payload.s3_region.unwrap_or(current.s3_region),
        s3_access_key: payload.s3_access_key.unwrap_or(current.s3_access_key),
        s3_secret_key: next_s3_secret,
    };
    save_panel_settings(&state.db, &updated).await?;

    let cleared_overrides = if payload.clear_server_overrides {
        let res = sqlx::query(
            "UPDATE servers
             SET public_address = NULL, bedrock_public_address = NULL, updated_at = ?
             WHERE (public_address IS NOT NULL AND TRIM(public_address) != '')
                OR (bedrock_public_address IS NOT NULL AND TRIM(bedrock_public_address) != '')",
        )
        .bind(Utc::now().to_rfc3339())
        .execute(&state.db)
        .await?;
        res.rows_affected()
    } else {
        0
    };

    if next_timezone != current.timezone {
        let _ = crate::minecraft::backups::recalculate_daily_schedules_for_timezone(
            &state.db,
            &next_timezone,
        )
        .await;
    }

    let (overridden_java, overridden_bedrock) = count_server_address_overrides(&state.db).await;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "settings.updated",
        Some("settings"),
        Some("panel_config"),
        Some(serde_json::json!({
            "session_idle_timeout_minutes": updated.session_idle_timeout_minutes,
            "timezone": updated.timezone,
            "has_public_java_address": !updated.public_java_address.is_empty(),
            "has_public_bedrock_address": !updated.public_bedrock_address.is_empty(),
            "cleared_server_overrides": cleared_overrides,
            "has_discord_webhook": updated.discord_webhook_url.is_some(),
            "s3_configured": updated.s3_configured(),
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "settings": serialize_settings_view(&updated, overridden_java, overridden_bedrock),
        "endpoints": updated.public_endpoints()
    })))
}

#[derive(Deserialize, Default)]
struct TestAlertRequest {
    webhook_url: Option<String>,
}

async fn test_discord_alert(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    body: Option<Json<TestAlertRequest>>,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::SettingsManage) {
        return Err(AppError::Forbidden(
            "Missing settings.manage permission.".to_string(),
        ));
    }

    let settings = load_panel_settings(&state.db, &state.config).await;
    let url = match body
        .and_then(|Json(b)| b.webhook_url)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(explicit) => explicit,
        None => settings.discord_webhook_url.ok_or_else(|| {
            AppError::BadRequest(
                "No Discord webhook URL configured yet. Save or paste a webhook URL first."
                    .to_string(),
            )
        })?,
    };

    send_discord_alert(
        state.catalog.client(),
        &url,
        AlertLevel::Success,
        "ObsidianDeck Test Alert",
        "Discord webhook delivery verified cleanly from Settings.",
        &[
            ("Triggered by", auth_user.username.clone(), true),
            ("Panel", settings.public_panel_url.clone(), true),
        ],
    )
    .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "alerts.tested",
        Some("settings"),
        Some("discord_webhook"),
        None,
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "ok": true,
        "message": "Test alert delivered to Discord."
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
    let logs = if auth_user.role == Role::Owner {
        sqlx::query_as::<_, AuditLogItem>(
            "SELECT id, actor_user_id, actor_username, action, target_type, target_id, metadata_json, ip_address, created_at
             FROM audit_logs ORDER BY id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, AuditLogItem>(
            "SELECT a.id, a.actor_user_id, a.actor_username, a.action, a.target_type, a.target_id, a.metadata_json, a.ip_address, a.created_at
             FROM audit_logs a
             LEFT JOIN users u ON a.actor_user_id = u.id
             WHERE (u.role IS NULL OR u.role != 'owner')
               AND NOT EXISTS (
                   SELECT 1 FROM users ow
                   WHERE ow.role = 'owner'
                     AND LOWER(ow.username) = LOWER(a.actor_username)
               )
             ORDER BY a.id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    };

    Ok(Json(serde_json::json!({ "logs": logs })))
}

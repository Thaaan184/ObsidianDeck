use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::middleware::AuthUser;
use crate::auth::rbac::{has_global_permission, GlobalPermission};
use crate::error::{AppError, AppResult};
use crate::system::collect_host_telemetry;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/host", get(host_telemetry))
        .route("/audit", get(list_audit_logs))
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
    _auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let docker_info = state.runtime.docker_info().await;
    let data_dir = state.config.data_dir.clone();
    let telemetry =
        tokio::task::spawn_blocking(move || collect_host_telemetry(&data_dir, docker_info))
            .await
            .map_err(|err| AppError::Internal(format!("telemetry worker failed: {err}")))?;

    Ok(Json(serde_json::json!({ "host": telemetry })))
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

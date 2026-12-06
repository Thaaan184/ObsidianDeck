use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::auth::middleware::AuthUser;
use crate::auth::rbac::{has_global_permission, GlobalPermission, Role};
use crate::error::AppResult;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list_servers))
}

#[derive(Serialize, sqlx::FromRow)]
struct ServerSummary {
    id: String,
    name: String,
    slug: String,
    software: String,
    mc_version: String,
    java_version: i64,
    memory_mb: i64,
    container_memory_mb: i64,
    port: i64,
    status: String,
    auto_sleep_enabled: bool,
    created_at: String,
}

async fn list_servers(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let can_see_all = auth_user.role == Role::Owner
        || has_global_permission(&auth_user.as_actor(), GlobalPermission::ServersCreate)
        || has_global_permission(&auth_user.as_actor(), GlobalPermission::ServersDelete);

    let servers = if can_see_all {
        sqlx::query_as::<_, ServerSummary>(
            "SELECT id, name, slug, software, mc_version, java_version, memory_mb, container_memory_mb, port, status, auto_sleep_enabled, created_at
             FROM servers ORDER BY name ASC",
        )
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, ServerSummary>(
            "SELECT s.id, s.name, s.slug, s.software, s.mc_version, s.java_version, s.memory_mb, s.container_memory_mb, s.port, s.status, s.auto_sleep_enabled, s.created_at
             FROM servers s
             INNER JOIN server_permissions sp ON sp.server_id = s.id
             WHERE sp.user_id = ?
             ORDER BY s.name ASC",
        )
        .bind(&auth_user.id)
        .fetch_all(&state.db)
        .await?
    };

    Ok(Json(serde_json::json!({ "servers": servers })))
}

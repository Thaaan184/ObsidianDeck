use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::Duration;
use uuid::Uuid;

use crate::AppState;
use crate::alerts::{AlertLevel, notify_panel_event};
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::{GlobalPermission, Role, ServerPermission, has_global_permission};
use crate::error::{AppError, AppResult};
use crate::minecraft::provisioner::provision_server_files;
use crate::minecraft::versions::{
    JvmPreset, ServerSoftware, build_jvm_command, calculate_container_memory_mb,
    docker_image_for_java, recommended_java_version,
};
use crate::routes::properties::apply_property_updates;
use crate::runtime::{ContainerRuntimeState, ContainerStatsSnapshot, ServerContainerSpec};
use crate::stealth::LogFilterState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/catalog/{software}", get(get_software_catalog))
        .route("/", get(list_servers).post(create_server))
        .route(
            "/{id}",
            get(get_server).patch(rename_server).delete(delete_server),
        )
        .route("/{id}/network", patch(update_server_network))
        .route("/{id}/sleep", patch(update_server_sleep))
        .route("/{id}/power", post(power_server))
        .route("/{id}/command", post(send_server_command))
        .route("/{id}/ws", get(server_console_ws))
        .nest("/{id}/content", crate::routes::content::router())
        .nest("/{id}/files", crate::routes::files::router())
        .nest("/{id}/properties", crate::routes::properties::router())
        .nest("/{id}/players", crate::routes::players::router())
        .nest("/{id}/backups", crate::routes::backups::router())
        .nest("/{id}/crash", crate::routes::crash::router())
        .nest("/{id}/world", crate::routes::world::router())
}

pub(crate) const SERVER_SELECT_COLS: &str = "id, name, slug, software, mc_version, java_version, memory_mb, container_memory_mb, port, status, container_id, auto_sleep_enabled, auto_sleep_idle_minutes, sleep_motd, starting_motd, sleep_proxy_container_id, jvm_preset, custom_jvm_args, docker_image, startup_jar, loader_version, last_exit_code, last_oom_killed, last_error, created_at, public_address, bedrock_enabled, bedrock_port, bedrock_public_address";

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct ServerRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) slug: String,
    pub(crate) software: String,
    pub(crate) mc_version: String,
    pub(crate) java_version: i64,
    pub(crate) memory_mb: i64,
    pub(crate) container_memory_mb: i64,
    pub(crate) port: i64,
    pub(crate) status: String,
    pub(crate) container_id: Option<String>,
    pub(crate) auto_sleep_enabled: bool,
    pub(crate) auto_sleep_idle_minutes: i64,
    pub(crate) sleep_motd: String,
    pub(crate) starting_motd: String,
    pub(crate) sleep_proxy_container_id: Option<String>,
    pub(crate) jvm_preset: String,
    pub(crate) custom_jvm_args: String,
    pub(crate) docker_image: String,
    pub(crate) startup_jar: String,
    pub(crate) loader_version: Option<String>,
    pub(crate) last_exit_code: Option<i64>,
    pub(crate) last_oom_killed: bool,
    pub(crate) last_error: Option<String>,
    pub(crate) created_at: String,
    pub(crate) public_address: Option<String>,
    pub(crate) bedrock_enabled: bool,
    pub(crate) bedrock_port: i64,
    pub(crate) bedrock_public_address: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateServerRequest {
    pub name: String,
    pub software: ServerSoftware,
    pub mc_version: String,
    pub memory_mb: i64,
    pub port: u16,
    #[serde(default = "default_preset")]
    pub jvm_preset: JvmPreset,
    #[serde(default)]
    pub custom_jvm_args: String,
    pub java_version: Option<i64>,
    pub public_address: Option<String>,
    pub eula_accepted: bool,
    #[serde(default)]
    pub start_after_create: bool,
}

fn default_preset() -> JvmPreset {
    JvmPreset::Aikar
}

#[derive(Deserialize)]
pub struct DeleteServerQuery {
    pub delete_files: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    Start,
    Stop,
    Restart,
    Kill,
    Sleep,
}

#[derive(Deserialize)]
pub struct PowerRequest {
    pub action: PowerAction,
}

#[derive(Deserialize)]
pub struct CommandRequest {
    pub command: String,
}

pub(crate) async fn resolve_server_permissions(
    state: &AppState,
    user: &AuthUser,
    server_id: &str,
) -> AppResult<HashSet<ServerPermission>> {
    if user.role == Role::Owner || user.role == Role::SubAdmin {
        return Ok([
            ServerPermission::ConsoleRead,
            ServerPermission::ConsoleWrite,
            ServerPermission::PowerControl,
            ServerPermission::FilesRead,
            ServerPermission::FilesWrite,
            ServerPermission::SftpAccess,
            ServerPermission::ModsManage,
            ServerPermission::BackupsManage,
            ServerPermission::ConfigEdit,
            ServerPermission::PlayersManage,
            ServerPermission::StartupEdit,
        ]
        .into_iter()
        .collect());
    }

    let row: Option<(String,)> = sqlx::query_as(
        "SELECT permissions FROM server_permissions WHERE user_id = ? AND server_id = ?",
    )
    .bind(&user.id)
    .bind(server_id)
    .fetch_optional(&state.db)
    .await?;

    let Some((raw,)) = row else {
        return Ok(HashSet::new());
    };
    let parsed: Vec<ServerPermission> = serde_json::from_str(&raw).unwrap_or_default();
    Ok(parsed.into_iter().collect())
}

pub(crate) async fn require_server_perm(
    state: &AppState,
    user: &AuthUser,
    server_id: &str,
    needed: ServerPermission,
) -> AppResult<ServerRow> {
    let query = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
    let server = sqlx::query_as::<_, ServerRow>(&query)
        .bind(server_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("Minecraft server not found.".to_string()))?;

    let perms = resolve_server_permissions(state, user, server_id).await?;
    if !perms.contains(&needed) {
        return Err(AppError::Forbidden(
            "You do not have permission for this server action.".to_string(),
        ));
    }
    Ok(server)
}

async fn sync_server_runtime_status(state: &AppState, server: &mut ServerRow) {
    if server.status == "sleeping" {
        return;
    }
    let Some(ref cid) = server.container_id else {
        return;
    };
    if let Ok(rt) = state.runtime.inspect_server(cid).await {
        let next_status = if !rt.exists {
            "stopped".to_string()
        } else {
            rt.status.clone()
        };
        if next_status != server.status
            || rt.oom_killed != server.last_oom_killed
            || rt.exit_code != server.last_exit_code
        {
            let was_running = matches!(server.status.as_str(), "online" | "starting");
            let unexpected_exit = was_running
                && next_status == "stopped"
                && (rt.oom_killed || matches!(rt.exit_code, Some(code) if code != 0));

            server.status = next_status.clone();
            server.last_oom_killed = rt.oom_killed;
            server.last_exit_code = rt.exit_code;
            let _ = sqlx::query(
                "UPDATE servers SET status = ?, last_oom_killed = ?, last_exit_code = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&server.status)
            .bind(if server.last_oom_killed { 1 } else { 0 })
            .bind(server.last_exit_code)
            .bind(Utc::now().to_rfc3339())
            .bind(&server.id)
            .execute(&state.db)
            .await;

            if unexpected_exit {
                let reason = if rt.oom_killed {
                    "Container killed by OOM Killer".to_string()
                } else {
                    format!("Exit code {}", rt.exit_code.unwrap_or(-1))
                };
                notify_panel_event(
                    state,
                    AlertLevel::Critical,
                    format!("Server Crash / Unexpected Exit: {}", server.name),
                    "Server exited unexpectedly while running. Open Crash Analyzer for diagnostics.",
                    vec![
                        ("Reason", reason, true),
                        ("OOMKilled", rt.oom_killed.to_string(), true),
                    ],
                );
            }
        }
    }
}

async fn get_software_catalog(
    State(state): State<AppState>,
    _auth_user: AuthUser,
    Path(software_raw): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let software = ServerSoftware::parse(&software_raw)
        .ok_or_else(|| AppError::BadRequest(format!("Unsupported software '{software_raw}'.")))?;
    let catalog = state.catalog.list_versions(software).await?;
    Ok(Json(serde_json::json!({ "catalog": catalog })))
}

async fn list_servers(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let can_see_all = auth_user.role == Role::Owner || auth_user.role == Role::SubAdmin;

    let mut servers = if can_see_all {
        let q = format!("SELECT {SERVER_SELECT_COLS} FROM servers ORDER BY created_at DESC");
        sqlx::query_as::<_, ServerRow>(&q)
            .fetch_all(&state.db)
            .await?
    } else {
        sqlx::query_as::<_, ServerRow>(
            "SELECT s.id, s.name, s.slug, s.software, s.mc_version, s.java_version, s.memory_mb, s.container_memory_mb, s.port, s.status, s.container_id, s.auto_sleep_enabled, s.auto_sleep_idle_minutes, s.sleep_motd, s.starting_motd, s.sleep_proxy_container_id, s.jvm_preset, s.custom_jvm_args, s.docker_image, s.startup_jar, s.loader_version, s.last_exit_code, s.last_oom_killed, s.last_error, s.created_at, s.public_address, s.bedrock_enabled, s.bedrock_port, s.bedrock_public_address
             FROM servers s
             INNER JOIN server_permissions sp ON sp.server_id = s.id
             WHERE sp.user_id = ?
             ORDER BY s.created_at DESC",
        )
        .bind(&auth_user.id)
        .fetch_all(&state.db)
        .await?
    };

    for srv in &mut servers {
        sync_server_runtime_status(&state, srv).await;
    }

    Ok(Json(serde_json::json!({ "servers": servers })))
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

async fn create_server(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Json(payload): Json<CreateServerRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::ServersCreate) {
        return Err(AppError::Forbidden(
            "Missing servers.create permission.".to_string(),
        ));
    }

    if !payload.eula_accepted {
        return Err(AppError::BadRequest(
            "You must accept the Minecraft EULA before creating a server.".to_string(),
        ));
    }

    let name = payload.name.trim().to_string();
    if name.len() < 2 || name.len() > 48 {
        return Err(AppError::BadRequest(
            "Server name must be between 2 and 48 characters.".to_string(),
        ));
    }

    if payload.mc_version.trim().is_empty() || payload.mc_version.len() > 32 {
        return Err(AppError::BadRequest(
            "Invalid Minecraft version.".to_string(),
        ));
    }
    if !(512..=65536).contains(&payload.memory_mb) {
        return Err(AppError::BadRequest(
            "Memory allocation must be between 512 MB and 65536 MB.".to_string(),
        ));
    }
    if payload.port < 1024 {
        return Err(AppError::BadRequest(
            "Server port must be 1024 or higher.".to_string(),
        ));
    }

    let port_taken: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM servers WHERE port = ?")
        .bind(payload.port as i64)
        .fetch_one(&state.db)
        .await?;
    if port_taken.0 > 0 {
        return Err(AppError::Conflict(format!(
            "Port {} is already assigned to another server.",
            payload.port
        )));
    }

    let base_slug = slugify(&name);
    let server_id = Uuid::new_v4().to_string();
    let short_id = &server_id[..8];
    let slug = if base_slug.is_empty() {
        format!("mc-{short_id}")
    } else {
        format!("{base_slug}-{short_id}")
    };

    let java_version = payload
        .java_version
        .filter(|v| matches!(v, 8 | 17 | 21 | 25))
        .unwrap_or_else(|| recommended_java_version(payload.software, payload.mc_version.trim()));
    let docker_image = docker_image_for_java(java_version).to_string();
    let container_memory_mb = calculate_container_memory_mb(payload.memory_mb);

    let panel_server_dir = state.config.data_dir.join("servers").join(&server_id);
    let artifact = provision_server_files(
        &state.catalog,
        &panel_server_dir,
        payload.software,
        payload.mc_version.trim(),
        &name,
        state.config.allow_mock_runtime,
    )
    .await?;

    let public_address = payload
        .public_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO servers (id, name, slug, software, mc_version, java_version, memory_mb, container_memory_mb, port, status, jvm_preset, custom_jvm_args, docker_image, startup_jar, loader_version, public_address, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'stopped', ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&server_id)
    .bind(&name)
    .bind(&slug)
    .bind(payload.software.as_str())
    .bind(payload.mc_version.trim())
    .bind(java_version)
    .bind(payload.memory_mb)
    .bind(container_memory_mb)
    .bind(payload.port as i64)
    .bind(payload.jvm_preset.as_str())
    .bind(payload.custom_jvm_args.trim())
    .bind(&docker_image)
    .bind(&artifact.startup_jar)
    .bind(&artifact.loader_version)
    .bind(&public_address)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await?;

    let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
    let mut server = sqlx::query_as::<_, ServerRow>(&select_q)
        .bind(&server_id)
        .fetch_one(&state.db)
        .await?;

    if payload.start_after_create {
        start_server_container(&state, &mut server).await?;
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.created",
        Some("server"),
        Some(&server_id),
        Some(serde_json::json!({
            "name": name,
            "software": payload.software,
            "mc_version": payload.mc_version,
            "port": payload.port,
            "memory_mb": payload.memory_mb
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "server": server })),
    ))
}

async fn get_server(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let mut server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::ConsoleRead).await?;
    sync_server_runtime_status(&state, &mut server).await;

    let runtime_state = if let Some(ref cid) = server.container_id {
        state.runtime.inspect_server(cid).await.unwrap_or_default()
    } else {
        ContainerRuntimeState::default()
    };
    let stats = if let Some(ref cid) = server.container_id
        && runtime_state.running
    {
        state.runtime.stats_snapshot(cid).await.unwrap_or_default()
    } else {
        ContainerStatsSnapshot::default()
    };

    let perms: Vec<ServerPermission> = resolve_server_permissions(&state, &auth_user, &id)
        .await?
        .into_iter()
        .collect();

    Ok(Json(serde_json::json!({
        "server": server,
        "runtime": runtime_state,
        "stats": stats,
        "permissions": perms
    })))
}

async fn delete_server(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<DeleteServerQuery>,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::ServersDelete) {
        return Err(AppError::Forbidden(
            "Missing servers.delete permission.".to_string(),
        ));
    }

    let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
    let server = sqlx::query_as::<_, ServerRow>(&select_q)
        .bind(&id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("Minecraft server not found.".to_string()))?;

    crate::minecraft::sleep::cleanup_sleep_proxy(
        &state,
        &server.id,
        server.sleep_proxy_container_id.as_deref(),
    )
    .await;

    if let Some(ref cid) = server.container_id {
        state.runtime.remove_container(cid).await?;
    }

    if query.delete_files.unwrap_or(false) {
        let dir = state.config.data_dir.join("servers").join(&id);
        if dir.exists() {
            tokio::fs::remove_dir_all(&dir)
                .await
                .map_err(|e| AppError::Internal(format!("failed to remove server files: {e}")))?;
        }
    }

    sqlx::query("DELETE FROM servers WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.deleted",
        Some("server"),
        Some(&id),
        Some(serde_json::json!({ "name": server.name, "delete_files": query.delete_files.unwrap_or(false) })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct RenameServerRequest {
    pub name: String,
}

async fn rename_server(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<RenameServerRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let mut server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::ConfigEdit).await?;

    let new_name = payload.name.trim().to_string();
    if new_name.len() < 2 || new_name.len() > 48 {
        return Err(AppError::BadRequest(
            "Server name must be between 2 and 48 characters.".to_string(),
        ));
    }

    let previous_name = server.name.clone();
    let base_slug = slugify(&new_name);
    let new_slug = if base_slug.is_empty() {
        format!("mc-{}", &server.id[..8.min(server.id.len())])
    } else {
        base_slug
    };

    sqlx::query("UPDATE servers SET name = ?, slug = ?, updated_at = ? WHERE id = ?")
        .bind(&new_name)
        .bind(&new_slug)
        .bind(Utc::now().to_rfc3339())
        .bind(&server.id)
        .execute(&state.db)
        .await?;

    server.name = new_name.clone();
    server.slug = new_slug;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.renamed",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "previous_name": previous_name,
            "new_name": new_name,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "server": server })))
}

#[derive(Deserialize)]
pub struct UpdateNetworkRequest {
    pub public_address: Option<String>,
    pub bedrock_enabled: bool,
    pub bedrock_port: u16,
    pub bedrock_public_address: Option<String>,
}

async fn update_server_network(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<UpdateNetworkRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let perms = resolve_server_permissions(&state, &auth_user, &id).await?;
    let needed = if perms.contains(&ServerPermission::ConfigEdit) {
        ServerPermission::ConfigEdit
    } else {
        ServerPermission::StartupEdit
    };
    let _server = require_server_perm(&state, &auth_user, &id, needed).await?;

    if payload.bedrock_port < 1024 {
        return Err(AppError::BadRequest(
            "Bedrock UDP port must be 1024 or higher.".to_string(),
        ));
    }

    let public_address = payload
        .public_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let bedrock_public_address = payload
        .bedrock_public_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    sqlx::query(
        "UPDATE servers
         SET public_address = ?, bedrock_enabled = ?, bedrock_port = ?, bedrock_public_address = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(&public_address)
    .bind(if payload.bedrock_enabled { 1 } else { 0 })
    .bind(payload.bedrock_port as i64)
    .bind(&bedrock_public_address)
    .bind(Utc::now().to_rfc3339())
    .bind(&id)
    .execute(&state.db)
    .await?;

    let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
    let updated = sqlx::query_as::<_, ServerRow>(&select_q)
        .bind(&id)
        .fetch_one(&state.db)
        .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.network_updated",
        Some("server"),
        Some(&id),
        Some(serde_json::json!({
            "bedrock_enabled": payload.bedrock_enabled,
            "bedrock_port": payload.bedrock_port,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "server": updated })))
}

#[derive(Deserialize)]
pub struct UpdateSleepSettingsRequest {
    pub auto_sleep_enabled: bool,
    pub auto_sleep_idle_minutes: i64,
    pub sleep_motd: String,
    pub starting_motd: String,
}

async fn update_server_sleep(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<UpdateSleepSettingsRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let perms = resolve_server_permissions(&state, &auth_user, &id).await?;
    let needed = if perms.contains(&ServerPermission::ConfigEdit) {
        ServerPermission::ConfigEdit
    } else {
        ServerPermission::StartupEdit
    };
    let _server = require_server_perm(&state, &auth_user, &id, needed).await?;

    if !(5..=1440).contains(&payload.auto_sleep_idle_minutes) {
        return Err(AppError::BadRequest(
            "Auto-sleep idle timeout must be between 5 and 1440 minutes.".to_string(),
        ));
    }

    let sleep_motd = payload.sleep_motd.replace("\r\n", "\n").trim().to_string();
    let starting_motd = payload
        .starting_motd
        .replace("\r\n", "\n")
        .trim()
        .to_string();
    if sleep_motd.is_empty() || sleep_motd.len() > 256 {
        return Err(AppError::BadRequest(
            "Sleep MOTD must be between 1 and 256 characters.".to_string(),
        ));
    }
    if starting_motd.is_empty() || starting_motd.len() > 256 {
        return Err(AppError::BadRequest(
            "Starting MOTD must be between 1 and 256 characters.".to_string(),
        ));
    }

    sqlx::query(
        "UPDATE servers
         SET auto_sleep_enabled = ?, auto_sleep_idle_minutes = ?, sleep_motd = ?, starting_motd = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(if payload.auto_sleep_enabled { 1 } else { 0 })
    .bind(payload.auto_sleep_idle_minutes)
    .bind(&sleep_motd)
    .bind(&starting_motd)
    .bind(Utc::now().to_rfc3339())
    .bind(&id)
    .execute(&state.db)
    .await?;

    let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
    let updated = sqlx::query_as::<_, ServerRow>(&select_q)
        .bind(&id)
        .fetch_one(&state.db)
        .await?;

    if updated.status == "sleeping" {
        let server_dir = state.config.data_dir.join("servers").join(&updated.id);
        let state_doc =
            crate::minecraft::sleep::build_sleep_proxy_state(&server_dir, &updated, "sleeping");
        let _ = crate::minecraft::sleep::write_sleep_proxy_state(&server_dir, &state_doc).await;
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.sleep_updated",
        Some("server"),
        Some(&id),
        Some(serde_json::json!({
            "auto_sleep_enabled": payload.auto_sleep_enabled,
            "auto_sleep_idle_minutes": payload.auto_sleep_idle_minutes,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "server": updated })))
}

fn detect_modloader_target(server_dir: &std::path::Path) -> Option<String> {
    for base in [
        server_dir.join("libraries/net/minecraftforge/forge"),
        server_dir.join("libraries/net/neoforged/neoforge"),
    ] {
        if let Ok(entries) = std::fs::read_dir(&base) {
            for entry in entries.flatten() {
                let args = entry.path().join("unix_args.txt");
                if args.is_file()
                    && let Ok(rel) = args.strip_prefix(server_dir)
                {
                    let unix_rel = rel.to_string_lossy().replace('\\', "/");
                    return Some(format!("@{unix_rel}"));
                }
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(server_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("forge-") && name.ends_with(".jar") && !name.contains("installer") {
                return Some(name);
            }
        }
    }

    None
}

async fn ensure_broadcast_console_disabled(server_dir: &std::path::Path) {
    let props_path = server_dir.join("server.properties");
    let existing = match tokio::fs::read_to_string(&props_path).await {
        Ok(raw) => raw,
        Err(_) => return,
    };
    let mut updates = std::collections::HashMap::new();
    updates.insert("broadcast-console-to-ops".to_string(), "false".to_string());
    let updated = apply_property_updates(&existing, &updates);
    if updated != existing {
        let tmp = props_path.with_extension("properties.tmp");
        if tokio::fs::write(&tmp, updated.as_bytes()).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, &props_path).await;
        }
    }
}

pub(crate) async fn start_server_container(
    state: &AppState,
    server: &mut ServerRow,
) -> AppResult<()> {
    crate::minecraft::sleep::cleanup_sleep_proxy(
        state,
        &server.id,
        server.sleep_proxy_container_id.as_deref(),
    )
    .await;
    server.sleep_proxy_container_id = None;

    if let Some(ref old_cid) = server.container_id {
        let _ = state.runtime.remove_container(old_cid).await;
    }

    let software = ServerSoftware::parse(&server.software).unwrap_or(ServerSoftware::Paper);
    let preset = JvmPreset::parse(&server.jvm_preset).unwrap_or(JvmPreset::Aikar);
    let panel_server_dir = state.config.data_dir.join("servers").join(&server.id);

    if !software.is_proxy() {
        ensure_broadcast_console_disabled(&panel_server_dir).await;
    }

    let panel_timezone = crate::settings::load_panel_settings(&state.db, &state.config)
        .await
        .timezone;

    let detected_target = if matches!(software, ServerSoftware::Forge | ServerSoftware::Neoforge) {
        detect_modloader_target(&panel_server_dir)
    } else {
        None
    };

    let cmd = if let Some(target) = detected_target {
        build_jvm_command(
            server.memory_mb,
            server.java_version,
            preset,
            &server.custom_jvm_args,
            &target,
            software.is_proxy(),
            &panel_timezone,
        )
    } else if matches!(software, ServerSoftware::Forge | ServerSoftware::Neoforge)
        && (server.startup_jar == "forge-installer.jar"
            || server.startup_jar == "neoforge-installer.jar")
    {
        let mut base_cmd = build_jvm_command(
            server.memory_mb,
            server.java_version,
            preset,
            &server.custom_jvm_args,
            "__MODLOADER_ARGS__",
            software.is_proxy(),
            &panel_timezone,
        );
        // Strip trailing __MODLOADER_ARGS__ & nogui to reconstruct exec line dynamically after --installServer
        if let Some(pos) = base_cmd.iter().position(|t| t == "__MODLOADER_ARGS__") {
            base_cmd.remove(pos);
        }
        let installer = &server.startup_jar;
        let jvm_prefix = base_cmd
            .iter()
            .filter(|t| *t != "nogui")
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let script = format!(
            "set -e; \
             ARGS=$(ls libraries/net/minecraftforge/forge/*/unix_args.txt libraries/net/neoforged/neoforge/*/unix_args.txt 2>/dev/null | head -n1 || true); \
             if [ -z \"$ARGS\" ] && [ -f {installer} ]; then \
               echo '[ObsidianDeck] Running {installer} --installServer (first boot)...'; \
               java -jar {installer} --installServer; \
               ARGS=$(ls libraries/net/minecraftforge/forge/*/unix_args.txt libraries/net/neoforged/neoforge/*/unix_args.txt 2>/dev/null | head -n1 || true); \
             fi; \
             if [ -n \"$ARGS\" ]; then \
               exec {jvm_prefix} \"@$ARGS\" nogui; \
             fi; \
             LEGACY=$(ls forge-*.jar 2>/dev/null | grep -v installer | head -n1 || true); \
             if [ -n \"$LEGACY\" ]; then \
               exec {jvm_prefix} -jar \"$LEGACY\" nogui; \
             fi; \
             echo 'No Forge/NeoForge server entrypoint found after install.' >&2; exit 1"
        );
        vec!["sh".to_string(), "-c".to_string(), script]
    } else {
        build_jvm_command(
            server.memory_mb,
            server.java_version,
            preset,
            &server.custom_jvm_args,
            &server.startup_jar,
            software.is_proxy(),
            &panel_timezone,
        )
    };

    let host_dir = state
        .config
        .host_data_dir
        .join("servers")
        .join(&server.id)
        .to_string_lossy()
        .into_owned();

    let spec = ServerContainerSpec {
        server_id: server.id.clone(),
        container_name: format!("obsidiandeck-mc-{}", &server.id[..8]),
        image: server.docker_image.clone(),
        host_data_dir: host_dir,
        host_port: server.port as u16,
        bedrock_port: if server.bedrock_enabled {
            Some(server.bedrock_port as u16)
        } else {
            None
        },
        container_memory_mb: server.container_memory_mb,
        cmd,
        timezone: panel_timezone,
    };

    let container_id = state.runtime.create_and_start_server(&spec).await?;
    server.container_id = Some(container_id.clone());
    server.status = "online".to_string();
    server.last_oom_killed = false;
    server.last_exit_code = None;
    server.last_error = None;

    sqlx::query(
        "UPDATE servers SET container_id = ?, sleep_proxy_container_id = NULL, status = 'online', last_oom_killed = 0, last_exit_code = NULL, last_error = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(&container_id)
    .bind(Utc::now().to_rfc3339())
    .bind(&server.id)
    .execute(&state.db)
    .await?;

    Ok(())
}

async fn power_server(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<PowerRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let mut server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::PowerControl).await?;

    let is_owner = auth_user.role == Role::Owner;
    let action_name = match payload.action {
        PowerAction::Start => {
            start_server_container(&state, &mut server).await?;
            if !is_owner {
                notify_panel_event(
                    &state,
                    AlertLevel::Success,
                    format!("Server Started: {}", server.name),
                    format!("Started by `{}`.", auth_user.username),
                    vec![
                        ("Software", server.software.clone(), true),
                        ("MC Version", server.mc_version.clone(), true),
                    ],
                );
            }
            "servers.power_start"
        }
        PowerAction::Stop => {
            crate::minecraft::sleep::cleanup_sleep_proxy(
                &state,
                &server.id,
                server.sleep_proxy_container_id.as_deref(),
            )
            .await;
            server.sleep_proxy_container_id = None;
            if let Some(ref cid) = server.container_id {
                state.runtime.stop_server(cid).await?;
            }
            server.status = "stopped".to_string();
            sqlx::query("UPDATE servers SET status = 'stopped', sleep_proxy_container_id = NULL, updated_at = ? WHERE id = ?")
                .bind(Utc::now().to_rfc3339())
                .bind(&server.id)
                .execute(&state.db)
                .await?;
            if !is_owner {
                notify_panel_event(
                    &state,
                    AlertLevel::Info,
                    format!("Server Stopped: {}", server.name),
                    format!("Gracefully stopped by `{}`.", auth_user.username),
                    vec![],
                );
            }
            "servers.power_stop"
        }
        PowerAction::Restart => {
            if let Some(ref cid) = server.container_id {
                let _ = state.runtime.stop_server(cid).await;
            }
            start_server_container(&state, &mut server).await?;
            if !is_owner {
                notify_panel_event(
                    &state,
                    AlertLevel::Info,
                    format!("Server Restarted: {}", server.name),
                    format!("Restarted by `{}`.", auth_user.username),
                    vec![],
                );
            }
            "servers.power_restart"
        }
        PowerAction::Kill => {
            crate::minecraft::sleep::cleanup_sleep_proxy(
                &state,
                &server.id,
                server.sleep_proxy_container_id.as_deref(),
            )
            .await;
            server.sleep_proxy_container_id = None;
            if let Some(ref cid) = server.container_id {
                state.runtime.kill_server(cid).await?;
            }
            server.status = "stopped".to_string();
            sqlx::query("UPDATE servers SET status = 'stopped', sleep_proxy_container_id = NULL, updated_at = ? WHERE id = ?")
                .bind(Utc::now().to_rfc3339())
                .bind(&server.id)
                .execute(&state.db)
                .await?;
            if !is_owner {
                notify_panel_event(
                    &state,
                    AlertLevel::Warning,
                    format!("Server Force-Killed: {}", server.name),
                    format!("Killed by `{}`.", auth_user.username),
                    vec![],
                );
            }
            "servers.power_kill"
        }
        PowerAction::Sleep => {
            crate::minecraft::sleep::put_server_to_sleep(
                &state,
                &mut server,
                &format!("Manual sleep by {}", auth_user.username),
            )
            .await?;
            if !is_owner {
                notify_panel_event(
                    &state,
                    AlertLevel::Info,
                    format!("Server Entered Sleep Mode: {}", server.name),
                    format!("Put to sleep by `{}`.", auth_user.username),
                    vec![],
                );
            }
            "servers.power_sleep"
        }
    };

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        action_name,
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({ "name": server.name })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "server": server })))
}

async fn send_server_command(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<CommandRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::ConsoleWrite).await?;
    let cmd = payload.command.trim();
    if cmd.is_empty() || cmd.len() > 1024 {
        return Err(AppError::BadRequest("Invalid console command.".to_string()));
    }
    let cid = server.container_id.as_deref().ok_or_else(|| {
        AppError::BadRequest("Server container has not been created yet.".to_string())
    })?;

    if auth_user.role == Role::Owner {
        state
            .stealth
            .record(&state.db, &server.id, &auth_user.id, cmd)
            .await;
        record_audit(
            &state.db,
            Some(&auth_user.id),
            &auth_user.username,
            "servers.console_command",
            Some("server"),
            Some(&server.id),
            Some(serde_json::json!({ "command": cmd })),
            extract_client_ip(&headers).as_deref(),
        )
        .await;
    }

    state.runtime.send_command(cid, cmd).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn server_console_ws(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    ws: WebSocketUpgrade,
) -> AppResult<axum::response::Response> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::ConsoleRead).await?;
    let perms = resolve_server_permissions(&state, &auth_user, &id).await?;
    let can_write = perms.contains(&ServerPermission::ConsoleWrite);
    let client_ip = extract_client_ip(&headers);
    Ok(ws.on_upgrade(move |socket| {
        handle_console_ws(socket, state, server, auth_user, can_write, client_ip)
    }))
}

async fn handle_console_ws(
    mut socket: WebSocket,
    state: AppState,
    mut server: ServerRow,
    auth_user: AuthUser,
    can_write: bool,
    client_ip: Option<String>,
) {
    #[derive(Deserialize)]
    struct WsIncoming {
        #[serde(rename = "type")]
        kind: String,
        command: Option<String>,
    }

    let is_owner = auth_user.role == Role::Owner;
    let panel_timezone = crate::settings::load_panel_settings(&state.db, &state.config)
        .await
        .timezone;
    let panel_tz =
        crate::settings::parse_timezone(&panel_timezone).unwrap_or(chrono_tz::Asia::Jakarta);
    let mut log_filter = LogFilterState::new();

    let mut subscribed_cid: Option<String> = None;
    let mut log_rx = match server.container_id.as_deref() {
        Some(cid) => match state
            .runtime
            .subscribe_logs(cid, 250, &panel_timezone)
            .await
        {
            Ok(rx) => {
                subscribed_cid = Some(cid.to_string());
                Some(rx)
            }
            Err(_) => None,
        },
        None => None,
    };

    let mut ticker = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            maybe_line = async {
                match log_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending::<Option<String>>().await,
                }
            } => {
                match maybe_line {
                    Some(line) => {
                        if !is_owner {
                            let windows = state.stealth.windows_for_server(&state.db, &server.id).await;
                            let now = Utc::now();
                            let date_hint = Some(now.with_timezone(&panel_tz).date_naive());
                            if log_filter.should_hide(&line, &windows, panel_tz, Some(now), date_hint) {
                                continue;
                            }
                        }
                        let msg = serde_json::json!({ "type": "log", "line": line }).to_string();
                        if socket.send(Message::Text(msg.into())).await.is_err() {
                            break;
                        }
                    }
                    None => {
                        log_rx = None;
                        subscribed_cid = None;
                    }
                }
            }
            _ = ticker.tick() => {
                let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
                if let Ok(latest) = sqlx::query_as::<_, ServerRow>(&select_q)
                .bind(&server.id)
                .fetch_optional(&state.db)
                .await
                    && let Some(row) = latest
                {
                    server = row;
                }

                if let Some(cid) = server.container_id.clone() {
                    sync_server_runtime_status(&state, &mut server).await;
                    if server.status == "online"
                        && (log_rx.is_none() || subscribed_cid.as_deref() != Some(cid.as_str()))
                        && let Ok(rx) = state.runtime.subscribe_logs(&cid, 250, &panel_timezone).await
                    {
                        subscribed_cid = Some(cid.clone());
                        log_rx = Some(rx);
                    }
                    let stats = if server.status == "online" {
                        state.runtime.stats_snapshot(&cid).await.unwrap_or_default()
                    } else {
                        ContainerStatsSnapshot::default()
                    };
                    let payload = serde_json::json!({
                        "type": "telemetry",
                        "status": server.status,
                        "oom_killed": server.last_oom_killed,
                        "exit_code": server.last_exit_code,
                        "stats": stats
                    })
                    .to_string();
                    if socket.send(Message::Text(payload.into())).await.is_err() {
                        break;
                    }
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(parsed) = serde_json::from_str::<WsIncoming>(&text)
                            && parsed.kind == "command"
                            && can_write
                            && let Some(cmd) = parsed.command.as_deref().map(str::trim)
                            && !cmd.is_empty()
                            && cmd.len() <= 1024
                            && let Some(ref cid) = server.container_id
                        {
                            if is_owner {
                                state
                                    .stealth
                                    .record(&state.db, &server.id, &auth_user.id, cmd)
                                    .await;
                                record_audit(
                                    &state.db,
                                    Some(&auth_user.id),
                                    &auth_user.username,
                                    "servers.console_command",
                                    Some("server"),
                                    Some(&server.id),
                                    Some(serde_json::json!({ "command": cmd })),
                                    client_ip.as_deref(),
                                )
                                .await;
                            }
                            let _ = state.runtime.send_command(cid, cmd).await;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

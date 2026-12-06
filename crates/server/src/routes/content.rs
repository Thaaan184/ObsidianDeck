use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;

use crate::audit::record_audit;
use crate::auth::middleware::{extract_client_ip, AuthUser};
use crate::auth::rbac::ServerPermission;
use crate::error::{AppError, AppResult};
use crate::minecraft::content::{
    delete_content_file, extract_serverpack_zip, install_content_from_source,
    install_geyser_crossplay, install_mrpack_bytes, install_serverpack_from_url,
    list_installed_content, save_uploaded_jar, search_content, toggle_content_file, ContentSource,
};
use crate::minecraft::versions::ServerSoftware;
use crate::routes::servers::{resolve_server_permissions, require_server_perm, ServerRow};
use crate::settings::load_panel_settings;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_content))
        .route("/search", get(search_hub))
        .route("/install", post(install_from_hub))
        .route("/toggle", post(toggle_content))
        .route("/geyser", post(install_geyser))
        .route("/{file_name}", delete(remove_content))
        .route(
            "/upload",
            post(upload_jar).layer(DefaultBodyLimit::max(100 * 1024 * 1024)),
        )
        .route(
            "/mrpack",
            post(upload_mrpack).layer(DefaultBodyLimit::max(100 * 1024 * 1024)),
        )
        .route(
            "/serverpack",
            post(upload_serverpack).layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .route("/serverpack-url", post(import_serverpack_url))
}

async fn require_content_read(
    state: &AppState,
    user: &AuthUser,
    server_id: &str,
) -> AppResult<(ServerRow, ServerSoftware)> {
    let perms = resolve_server_permissions(state, user, server_id).await?;
    let needed = if perms.contains(&ServerPermission::ModsManage) {
        ServerPermission::ModsManage
    } else {
        ServerPermission::FilesRead
    };
    let server = require_server_perm(state, user, server_id, needed).await?;
    let software = ServerSoftware::parse(&server.software)
        .ok_or_else(|| AppError::Internal("invalid stored server software".to_string()))?;
    Ok((server, software))
}

async fn require_content_manage(
    state: &AppState,
    user: &AuthUser,
    server_id: &str,
) -> AppResult<(ServerRow, ServerSoftware)> {
    let server = require_server_perm(state, user, server_id, ServerPermission::ModsManage).await?;
    let software = ServerSoftware::parse(&server.software)
        .ok_or_else(|| AppError::Internal("invalid stored server software".to_string()))?;
    Ok((server, software))
}

async fn list_content(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_read(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (directory, content_type, items) =
        list_installed_content(&state.db, &server.id, &server_dir, software).await?;

    Ok(Json(serde_json::json!({
        "directory": directory,
        "content_type": content_type,
        "items": items
    })))
}

#[derive(Deserialize)]
struct SearchQuery {
    source: Option<String>,
    q: Option<String>,
    offset: Option<usize>,
}

async fn search_hub(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<SearchQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_read(&state, &auth_user, &id).await?;
    let source = ContentSource::parse(query.source.as_deref().unwrap_or("modrinth"))
        .ok_or_else(|| AppError::BadRequest("Unsupported content registry source.".to_string()))?;

    let panel_settings = load_panel_settings(&state.db, &state.config).await;
    let res = search_content(
        state.catalog.client(),
        software,
        &server.mc_version,
        source,
        query.q.as_deref().unwrap_or(""),
        query.offset.unwrap_or(0),
        panel_settings.curseforge_api_key.as_deref(),
    )
    .await?;

    Ok(Json(serde_json::json!(res)))
}

#[derive(Deserialize)]
struct InstallRequest {
    source: String,
    project_id: String,
    name: Option<String>,
}

async fn install_from_hub(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<InstallRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let source = ContentSource::parse(&payload.source)
        .ok_or_else(|| AppError::BadRequest("Unsupported content registry source.".to_string()))?;
    if payload.project_id.trim().is_empty() {
        return Err(AppError::BadRequest("Missing project identifier.".to_string()));
    }

    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let panel_settings = load_panel_settings(&state.db, &state.config).await;

    let report = install_content_from_source(
        state.catalog.client(),
        &state.db,
        &server.id,
        &server_dir,
        software,
        &server.mc_version,
        source,
        payload.project_id.trim(),
        payload.name.as_deref(),
        panel_settings.curseforge_api_key.as_deref(),
    )
    .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.content_installed",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "source": source.as_str(),
            "project_id": payload.project_id,
            "count": report.installed.len() + report.dependencies_installed.len()
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!(report)))
}

#[derive(Deserialize)]
struct ToggleRequest {
    file_name: String,
}

async fn toggle_content(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<ToggleRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (file_name, enabled) =
        toggle_content_file(&state.db, &server.id, &server_dir, software, &payload.file_name).await?;

    Ok(Json(serde_json::json!({
        "file_name": file_name,
        "enabled": enabled
    })))
}

async fn remove_content(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path((id, file_name)): Path<(String, String)>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    delete_content_file(&state.db, &server.id, &server_dir, software, &file_name).await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.content_deleted",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({ "file_name": file_name })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn install_geyser(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);

    let report =
        install_geyser_crossplay(state.catalog.client(), &state.db, &server.id, &server_dir, software)
            .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.geyser_installed",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({ "software": software.as_str() })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "report": report,
        "bedrock_enabled": true,
        "bedrock_port": server.bedrock_port
    })))
}

async fn upload_jar(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart upload failed: {e}")))?
    {
        if field.name() == Some("file") {
            let file_name = field
                .file_name()
                .ok_or_else(|| AppError::BadRequest("Uploaded file is missing a filename.".to_string()))?
                .to_string();
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed reading uploaded file: {e}")))?;
            let item = save_uploaded_jar(
                &state.db,
                &server.id,
                &server_dir,
                software,
                &file_name,
                &bytes,
            )
            .await?;

            record_audit(
                &state.db,
                Some(&auth_user.id),
                &auth_user.username,
                "servers.content_uploaded",
                Some("server"),
                Some(&server.id),
                Some(serde_json::json!({ "file_name": item.file_name })),
                extract_client_ip(&headers).as_deref(),
            )
            .await;

            return Ok(Json(serde_json::json!({ "item": item })));
        }
    }

    Err(AppError::BadRequest("No 'file' field found in upload.".to_string()))
}

#[derive(Deserialize)]
struct ServerPackUrlRequest {
    url: String,
}

async fn import_serverpack_url(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<ServerPackUrlRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let report = install_serverpack_from_url(
        state.catalog.client(),
        &state.db,
        &server.id,
        &server_dir,
        software,
        &payload.url,
    )
    .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.serverpack_imported",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "source": "url",
            "files_extracted": report.files_extracted,
            "mods_registered": report.mods_registered
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "report": report })))
}

async fn upload_serverpack(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart upload failed: {e}")))?
    {
        if field.name() == Some("file") {
            let file_name = field.file_name().unwrap_or("serverpack.zip").to_string();
            if !file_name.to_ascii_lowercase().ends_with(".zip") {
                return Err(AppError::BadRequest(
                    "Upload a valid .zip server pack archive.".to_string(),
                ));
            }
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed reading .zip file: {e}")))?;

            let report =
                extract_serverpack_zip(&state.db, &server.id, &server_dir, software, &bytes).await?;

            record_audit(
                &state.db,
                Some(&auth_user.id),
                &auth_user.username,
                "servers.serverpack_imported",
                Some("server"),
                Some(&server.id),
                Some(serde_json::json!({
                    "source": "upload",
                    "file_name": file_name,
                    "files_extracted": report.files_extracted,
                    "mods_registered": report.mods_registered
                })),
                extract_client_ip(&headers).as_deref(),
            )
            .await;

            return Ok(Json(serde_json::json!({ "report": report })));
        }
    }

    Err(AppError::BadRequest("No 'file' field found in upload.".to_string()))
}

async fn upload_mrpack(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let (server, software) = require_content_manage(&state, &auth_user, &id).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart upload failed: {e}")))?
    {
        if field.name() == Some("file") {
            let file_name = field
                .file_name()
                .unwrap_or("pack.mrpack")
                .to_string();
            if !file_name.to_ascii_lowercase().ends_with(".mrpack") {
                return Err(AppError::BadRequest(
                    "Upload a valid .mrpack Modrinth modpack archive.".to_string(),
                ));
            }
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed reading .mrpack file: {e}")))?;

            let report = install_mrpack_bytes(
                state.catalog.client(),
                &state.db,
                &server.id,
                &server_dir,
                software,
                &bytes,
            )
            .await?;

            record_audit(
                &state.db,
                Some(&auth_user.id),
                &auth_user.username,
                "servers.mrpack_imported",
                Some("server"),
                Some(&server.id),
                Some(serde_json::json!({
                    "file_name": file_name,
                    "installed": report.installed.len(),
                    "skipped_client_only": report.skipped_client_only
                })),
                extract_client_ip(&headers).as_deref(),
            )
            .await;

            return Ok(Json(serde_json::json!(report)));
        }
    }

    Err(AppError::BadRequest("No 'file' field found in upload.".to_string()))
}

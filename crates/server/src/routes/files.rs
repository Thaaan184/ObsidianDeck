use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read};
use std::path::{Path as StdPath, PathBuf};
use zip::ZipArchive;

use crate::AppState;
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::{Role, ServerPermission};
use crate::error::{AppError, AppResult};
use crate::minecraft::content::{safe_join_relative, sanitize_filename};
use crate::routes::servers::require_server_perm;
use crate::settings::{load_panel_settings, parse_timezone};
use crate::stealth::{
    date_hint_from_log_path, filter_log_text_for_non_owner, is_server_log_rel_path,
    sanitize_log_bytes_for_non_owner,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_files).delete(delete_entry))
        .route("/read", get(read_text_file))
        .route("/write", put(write_text_file))
        .route("/mkdir", post(create_dir))
        .route("/rename", post(rename_entry))
        .route("/extract", post(extract_zip_entry))
        .route("/download", get(download_file))
        .route(
            "/upload",
            post(upload_file).layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
}

#[derive(Deserialize)]
struct PathQuery {
    path: Option<String>,
}

#[derive(Serialize)]
struct FileEntryView {
    name: String,
    path: String,
    is_dir: bool,
    size_bytes: u64,
    modified_at: Option<String>,
}

fn resolve_server_path(
    server_dir: &StdPath,
    raw: &str,
    allow_root: bool,
) -> AppResult<(String, PathBuf)> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        if !allow_root {
            return Err(AppError::BadRequest(
                "A target path is required.".to_string(),
            ));
        }
        return Ok((String::new(), server_dir.to_path_buf()));
    }
    let resolved = safe_join_relative(server_dir, trimmed)?;
    if let Ok(canon_root) = std::fs::canonicalize(server_dir) {
        if resolved.exists() {
            let canon_target = std::fs::canonicalize(&resolved)
                .map_err(|_| AppError::BadRequest("Unable to resolve target path.".to_string()))?;
            if !canon_target.starts_with(&canon_root) {
                return Err(AppError::BadRequest(
                    "Path escapes server directory.".to_string(),
                ));
            }
        } else if let Some(parent) = resolved.parent()
            && parent.exists()
        {
            let canon_parent = std::fs::canonicalize(parent)
                .map_err(|_| AppError::BadRequest("Unable to resolve parent path.".to_string()))?;
            if !canon_parent.starts_with(&canon_root) {
                return Err(AppError::BadRequest(
                    "Path escapes server directory.".to_string(),
                ));
            }
        }
    }
    Ok((trimmed.to_string(), resolved))
}

async fn list_files(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesRead).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    tokio::fs::create_dir_all(&server_dir)
        .await
        .map_err(|e| AppError::Internal(format!("unable to inspect server root: {e}")))?;

    let (rel_dir, target) =
        resolve_server_path(&server_dir, query.path.as_deref().unwrap_or(""), true)?;

    if !target.is_dir() {
        return Err(AppError::BadRequest(
            "Target path is not a directory.".to_string(),
        ));
    }

    let mut entries = Vec::new();
    let mut rd = tokio::fs::read_dir(&target)
        .await
        .map_err(|e| AppError::Internal(format!("failed reading directory: {e}")))?;

    while let Some(entry) = rd
        .next_entry()
        .await
        .map_err(|e| AppError::Internal(format!("failed reading entry: {e}")))?
    {
        let meta = match tokio::fs::symlink_metadata(entry.path()).await {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let entry_path = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        let modified_at = meta
            .modified()
            .ok()
            .map(|t| DateTime::<Utc>::from(t).to_rfc3339());

        entries.push(FileEntryView {
            name,
            path: entry_path,
            is_dir: meta.is_dir(),
            size_bytes: if meta.is_dir() { 0 } else { meta.len() },
            modified_at,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(Json(serde_json::json!({
        "path": rel_dir,
        "entries": entries
    })))
}

async fn read_text_file(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesRead).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (rel_path, target) =
        resolve_server_path(&server_dir, query.path.as_deref().unwrap_or(""), false)?;

    let meta = tokio::fs::metadata(&target)
        .await
        .map_err(|_| AppError::NotFound(format!("File '{rel_path}' not found.")))?;
    if !meta.is_file() {
        return Err(AppError::BadRequest(
            "Cannot read a directory as text.".to_string(),
        ));
    }
    if meta.len() > 2 * 1024 * 1024 {
        return Err(AppError::BadRequest(
            "File is larger than 2 MB. Download it instead of opening in the web editor."
                .to_string(),
        ));
    }

    let bytes = tokio::fs::read(&target)
        .await
        .map_err(|e| AppError::Internal(format!("failed reading file: {e}")))?;
    let raw_content = String::from_utf8(bytes).map_err(|_| {
        AppError::BadRequest("Binary file cannot be opened in the text editor.".to_string())
    })?;

    let content = if auth_user.role != Role::Owner && is_server_log_rel_path(&rel_path) {
        let windows = state
            .stealth
            .windows_for_server(&state.db, &server.id)
            .await;
        if windows.is_empty() {
            raw_content
        } else {
            let panel_tz = load_panel_settings(&state.db, &state.config).await.timezone;
            let tz = parse_timezone(&panel_tz).unwrap_or(chrono_tz::Asia::Jakarta);
            let modified_utc = meta.modified().ok().map(DateTime::<Utc>::from);
            let date_hint = date_hint_from_log_path(&rel_path, modified_utc, tz);
            filter_log_text_for_non_owner(&raw_content, &windows, tz, date_hint)
        }
    } else {
        raw_content
    };
    let size_bytes = content.len() as u64;

    Ok(Json(serde_json::json!({
        "path": rel_path,
        "content": content,
        "size_bytes": size_bytes
    })))
}

#[derive(Deserialize)]
struct WriteFileRequest {
    path: String,
    content: String,
}

async fn write_text_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<WriteFileRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesWrite).await?;
    if payload.content.len() > 2 * 1024 * 1024 {
        return Err(AppError::BadRequest(
            "File exceeds 2 MB editor limit.".to_string(),
        ));
    }
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (rel_path, target) = resolve_server_path(&server_dir, &payload.path, false)?;

    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| AppError::Internal(format!("failed creating parent directory: {e}")))?;
    }

    let tmp = target.with_extension("tmp_obsidian");
    tokio::fs::write(&tmp, payload.content.as_bytes())
        .await
        .map_err(|e| AppError::Internal(format!("failed writing file: {e}")))?;
    tokio::fs::rename(&tmp, &target)
        .await
        .map_err(|e| AppError::Internal(format!("failed saving file: {e}")))?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.file_written",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({ "path": rel_path })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "path": rel_path,
        "size_bytes": payload.content.len()
    })))
}

#[derive(Deserialize)]
struct MkdirRequest {
    path: String,
}

async fn create_dir(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<MkdirRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesWrite).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (rel_path, target) = resolve_server_path(&server_dir, &payload.path, false)?;
    tokio::fs::create_dir_all(&target)
        .await
        .map_err(|e| AppError::Internal(format!("failed creating directory: {e}")))?;
    Ok(Json(serde_json::json!({ "path": rel_path })))
}

#[derive(Deserialize)]
struct RenameRequest {
    from: String,
    to: String,
}

async fn rename_entry(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<RenameRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesWrite).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (from_rel, from_abs) = resolve_server_path(&server_dir, &payload.from, false)?;
    let (to_rel, to_abs) = resolve_server_path(&server_dir, &payload.to, false)?;

    if !from_abs.exists() {
        return Err(AppError::NotFound(format!("'{from_rel}' was not found.")));
    }
    if let Some(parent) = to_abs.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| AppError::Internal(format!("failed creating destination folder: {e}")))?;
    }
    tokio::fs::rename(&from_abs, &to_abs)
        .await
        .map_err(|e| AppError::Internal(format!("rename failed: {e}")))?;

    Ok(Json(serde_json::json!({ "from": from_rel, "to": to_rel })))
}

async fn delete_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesWrite).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (rel_path, target) =
        resolve_server_path(&server_dir, query.path.as_deref().unwrap_or(""), false)?;

    let meta = tokio::fs::symlink_metadata(&target)
        .await
        .map_err(|_| AppError::NotFound(format!("'{rel_path}' not found.")))?;
    if meta.is_dir() {
        tokio::fs::remove_dir_all(&target)
            .await
            .map_err(|e| AppError::Internal(format!("failed removing directory: {e}")))?;
    } else {
        tokio::fs::remove_file(&target)
            .await
            .map_err(|e| AppError::Internal(format!("failed removing file: {e}")))?;
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.file_deleted",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({ "path": rel_path })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn upload_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesWrite).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (rel_dir, target_dir) =
        resolve_server_path(&server_dir, query.path.as_deref().unwrap_or(""), true)?;
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed preparing target folder: {e}")))?;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart upload failed: {e}")))?
    {
        if field.name() == Some("file") {
            let raw_name = field.file_name().ok_or_else(|| {
                AppError::BadRequest("Uploaded file missing filename.".to_string())
            })?;
            let file_name = sanitize_filename(raw_name)?;
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed reading uploaded file: {e}")))?;

            let dest = safe_join_relative(&target_dir, &file_name)?;
            tokio::fs::write(&dest, &bytes)
                .await
                .map_err(|e| AppError::Internal(format!("failed saving {file_name}: {e}")))?;

            let stored_path = if rel_dir.is_empty() {
                file_name.clone()
            } else {
                format!("{rel_dir}/{file_name}")
            };

            record_audit(
                &state.db,
                Some(&auth_user.id),
                &auth_user.username,
                "servers.file_uploaded",
                Some("server"),
                Some(&server.id),
                Some(serde_json::json!({ "path": stored_path, "size": bytes.len() })),
                extract_client_ip(&headers).as_deref(),
            )
            .await;

            return Ok(Json(serde_json::json!({
                "path": stored_path,
                "size_bytes": bytes.len()
            })));
        }
    }

    Err(AppError::BadRequest(
        "No 'file' field found in upload.".to_string(),
    ))
}

#[derive(Deserialize)]
struct ExtractRequest {
    path: String,
    target_dir: Option<String>,
}

async fn extract_zip_entry(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<ExtractRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesWrite).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (zip_rel, zip_abs) = resolve_server_path(&server_dir, &payload.path, false)?;
    let (_, dest_root) = resolve_server_path(
        &server_dir,
        payload.target_dir.as_deref().unwrap_or(""),
        true,
    )?;

    if !zip_rel.to_ascii_lowercase().ends_with(".zip") {
        return Err(AppError::BadRequest(
            "Only .zip archives can be extracted.".to_string(),
        ));
    }
    let bytes = tokio::fs::read(&zip_abs)
        .await
        .map_err(|_| AppError::NotFound(format!("'{zip_rel}' was not found.")))?;

    let extracted = {
        let mut archive = ZipArchive::new(Cursor::new(&bytes))
            .map_err(|e| AppError::BadRequest(format!("Invalid .zip archive: {e}")))?;
        let mut items = Vec::new();
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| AppError::BadRequest(format!("Failed reading zip entry: {e}")))?;
            if entry.is_dir() {
                continue;
            }
            let rel = entry.name().trim_start_matches('/').to_string();
            if rel.is_empty() {
                continue;
            }
            let _ = safe_join_relative(&dest_root, &rel)?;
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| AppError::BadRequest(format!("Failed extracting '{rel}': {e}")))?;
            items.push((rel, buf));
        }
        items
    };

    let count = extracted.len();
    for (rel, data) in extracted {
        let dest = safe_join_relative(&dest_root, &rel)?;
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("failed creating folder: {e}")))?;
        }
        tokio::fs::write(&dest, &data)
            .await
            .map_err(|e| AppError::Internal(format!("failed extracting '{rel}': {e}")))?;
    }

    Ok(Json(serde_json::json!({ "extracted_files": count })))
}

async fn download_file(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> AppResult<Response> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::FilesRead).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let (rel_path, target) =
        resolve_server_path(&server_dir, query.path.as_deref().unwrap_or(""), false)?;

    let raw_bytes = tokio::fs::read(&target)
        .await
        .map_err(|_| AppError::NotFound(format!("'{rel_path}' not found.")))?;
    let bytes = if auth_user.role != Role::Owner && is_server_log_rel_path(&rel_path) {
        let windows = state
            .stealth
            .windows_for_server(&state.db, &server.id)
            .await;
        if windows.is_empty() {
            raw_bytes
        } else {
            let panel_tz = load_panel_settings(&state.db, &state.config).await.timezone;
            let tz = parse_timezone(&panel_tz).unwrap_or(chrono_tz::Asia::Jakarta);
            let modified_utc = tokio::fs::metadata(&target)
                .await
                .ok()
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from);
            let date_hint = date_hint_from_log_path(&rel_path, modified_utc, tz);
            sanitize_log_bytes_for_non_owner(&rel_path, raw_bytes, &windows, tz, date_hint)?
        }
    } else {
        raw_bytes
    };
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download.bin")
        .replace('"', "");

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{file_name}\""),
        )
        .body(Body::from(bytes))
        .unwrap_or_else(|_| Response::new(Body::empty())))
}

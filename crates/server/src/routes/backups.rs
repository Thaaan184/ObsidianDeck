use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::stream;
use serde::Deserialize;
use tokio::io::AsyncReadExt;

use crate::AppState;
use crate::alerts::{AlertLevel, notify_panel_event};
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::ServerPermission;
use crate::error::{AppError, AppResult};
use crate::minecraft::backups::{
    BackupRecord, UpdateBackupScheduleRequest, create_server_backup, delete_backup_record,
    ensure_local_backup_file, extract_zstd_archive, get_or_default_schedule, server_data_dir,
    upsert_schedule,
};
use crate::routes::servers::require_server_perm;
use crate::settings::load_panel_settings;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_backups).post(create_backup))
        .route("/schedule", put(update_backup_schedule))
        .route("/{backup_id}/restore", post(restore_backup))
        .route("/{backup_id}/download", get(download_backup))
        .route("/{backup_id}", axum::routing::delete(delete_backup))
}

#[derive(Deserialize)]
struct CreateBackupRequest {
    name: Option<String>,
    #[serde(default)]
    upload_to_s3: bool,
}

async fn list_backups(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::BackupsManage).await?;

    let backups = sqlx::query_as::<_, BackupRecord>(
        "SELECT id, server_id, name, file_name, storage_backend, s3_key, size_bytes, sha256, status, created_by, created_at
         FROM backups WHERE server_id = ? ORDER BY created_at DESC",
    )
    .bind(&server.id)
    .fetch_all(&state.db)
    .await?;

    let schedule = get_or_default_schedule(&state, &server.id).await?;
    let settings = load_panel_settings(&state.db, &state.config).await;

    Ok(Json(serde_json::json!({
        "backups": backups,
        "schedule": schedule,
        "s3_configured": settings.s3_configured(),
    })))
}

async fn create_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<CreateBackupRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::BackupsManage).await?;

    let is_running = matches!(server.status.as_str(), "online" | "running" | "starting");
    if is_running && let Some(ref cid) = server.container_id {
        let _ = state.runtime.send_command(cid, "save-off").await;
        let _ = state.runtime.send_command(cid, "save-all").await;
        tokio::time::sleep(Duration::from_millis(800)).await;
    }

    let backup_res = create_server_backup(
        &state,
        &server.id,
        &server.name,
        payload.name,
        payload.upload_to_s3,
        Some(&auth_user.id),
    )
    .await;

    if is_running && let Some(ref cid) = server.container_id {
        let _ = state.runtime.send_command(cid, "save-on").await;
    }

    let backup = backup_res?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "backups.create",
        Some("backup"),
        Some(&backup.id),
        Some(serde_json::json!({
            "server_id": server.id,
            "file_name": backup.file_name,
            "storage_backend": backup.storage_backend,
            "size_bytes": backup.size_bytes,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "backup": backup })),
    ))
}

async fn update_backup_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<UpdateBackupScheduleRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::BackupsManage).await?;
    let schedule = upsert_schedule(&state, &server.id, payload).await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "backups.schedule_updated",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "enabled": schedule.enabled,
            "interval_minutes": schedule.interval_minutes,
            "retention_count": schedule.retention_count,
            "upload_to_s3": schedule.upload_to_s3,
            "schedule_mode": schedule.schedule_mode,
            "schedule_times": schedule.schedule_times,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "schedule": schedule })))
}

async fn find_backup_for_server(
    state: &AppState,
    server_id: &str,
    backup_id: &str,
) -> AppResult<BackupRecord> {
    sqlx::query_as::<_, BackupRecord>(
        "SELECT id, server_id, name, file_name, storage_backend, s3_key, size_bytes, sha256, status, created_by, created_at
         FROM backups WHERE id = ? AND server_id = ?",
    )
    .bind(backup_id)
    .bind(server_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Backup record not found.".into()))
}

async fn restore_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path((id, backup_id)): Path<(String, String)>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::BackupsManage).await?;
    let backup = find_backup_for_server(&state, &server.id, &backup_id).await?;
    let archive_path = ensure_local_backup_file(&state, &backup).await?;

    crate::minecraft::sleep::cleanup_sleep_proxy(
        &state,
        &server.id,
        server.sleep_proxy_container_id.as_deref(),
    )
    .await;

    if let Some(ref cid) = server.container_id {
        let _ = state.runtime.stop_server(cid).await;
    }
    sqlx::query("UPDATE servers SET status = 'stopped', sleep_proxy_container_id = NULL, updated_at = ? WHERE id = ?")
        .bind(Utc::now().to_rfc3339())
        .bind(&server.id)
        .execute(&state.db)
        .await?;

    let server_dir = server_data_dir(&state.config, &server.id);
    tokio::task::spawn_blocking(move || extract_zstd_archive(&archive_path, &server_dir))
        .await
        .map_err(|e| AppError::Internal(format!("restore task panicked: {e}")))??;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "backups.restore",
        Some("backup"),
        Some(&backup.id),
        Some(serde_json::json!({
            "server_id": server.id,
            "file_name": backup.file_name,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    if auth_user.role != crate::auth::rbac::Role::Owner {
        notify_panel_event(
            &state,
            AlertLevel::Warning,
            format!("Backup Restored: {}", server.name),
            format!(
                "User `{}` restored backup `{}` (`{}`). Start server when ready.",
                auth_user.username, backup.name, backup.file_name
            ),
            vec![("Server ID", server.id.clone(), true)],
        );
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "backup": backup,
        "message": "Backup restored cleanly. World directories were replaced safely."
    })))
}

async fn download_backup(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path((id, backup_id)): Path<(String, String)>,
) -> AppResult<Response> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::BackupsManage).await?;
    let backup = find_backup_for_server(&state, &server.id, &backup_id).await?;
    let archive_path = ensure_local_backup_file(&state, &backup).await?;
    let file = tokio::fs::File::open(&archive_path).await?;
    let size = file.metadata().await?.len();

    let byte_stream = stream::unfold(file, |mut f| async move {
        let mut buf = vec![0u8; 65536];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<_, Infallible>(axum::body::Bytes::from(buf)), f))
            }
            Err(_) => None,
        }
    });

    let safe_disposition = format!("attachment; filename=\"{}\"", backup.file_name);
    let mut response = Response::new(Body::from_stream(byte_stream));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zstd"),
    );
    if let Ok(val) = HeaderValue::from_str(&safe_disposition) {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }
    if let Ok(len_val) = HeaderValue::from_str(&size.to_string()) {
        headers.insert(header::CONTENT_LENGTH, len_val);
    }
    Ok(response)
}

async fn delete_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path((id, backup_id)): Path<(String, String)>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::BackupsManage).await?;
    let backup = find_backup_for_server(&state, &server.id, &backup_id).await?;

    delete_backup_record(&state, &backup).await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "backups.delete",
        Some("backup"),
        Some(&backup.id),
        Some(serde_json::json!({
            "server_id": server.id,
            "file_name": backup.file_name,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}
